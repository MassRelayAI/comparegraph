//! `surfaces`: for one clone (default the root), each screen found in code and in imported accessibility captures, grouped by a
//! name key, with where it exists (web, phone-ios, phone-android), the buttons present on one phone platform and not the other,
//! the screens that show a shared view model on one platform only, and the screens that call no route (UI only: a mockup).
//! Reads only. React Native screens count for both phones. Limits: a screen is matched across platforms by its name key
//! (`HomeScreen`, `HomeView`, `/home` are `home`); buttons come from captures only; a screen "calls a route" when a `calls_route`
//! edge starts in its file, so a native screen that reaches the server through a shared client shows as UI only unless it names a
//! view model.
use super::a11y::{load_all, A11yCapture};
use super::{AppError, Result};
use crate::providers::reference::screens::platform_of;
use crate::store::Store;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The matching key of a screen name: the last static path segment or the identifier, lowercase, without the words that name
/// the platform's kind of screen, one trailing `s` dropped. The root route is `home`.
pub fn screen_key(name: &str) -> String {
    let leaf = name
        .rsplit('/')
        .find(|s| !s.is_empty() && !s.starts_with(':') && !s.starts_with('{') && !s.starts_with('['))
        .unwrap_or(if name.contains('/') { "home" } else { name });
    let mut k: String = leaf.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    for suf in ["viewcontroller", "activity", "fragment", "screen", "view", "page"] {
        if k.len() > suf.len() && k.ends_with(suf) {
            k.truncate(k.len() - suf.len());
            break;
        }
    }
    if k.len() > 3 && k.ends_with('s') && !k.ends_with("ss") {
        k.pop();
    }
    if k.is_empty() || k == "index" {
        "home".into()
    } else {
        k
    }
}

#[derive(Default)]
struct Entry {
    screens: Vec<Value>,
    web: bool,
    ios: bool,
    android: bool,
    cap_ios: bool,
    cap_android: bool,
    calls: bool,
    renders: BTreeSet<String>,
    buttons_ios: BTreeSet<String>,
    buttons_android: BTreeSet<String>,
}

pub fn surfaces(root: &Path, repo: Option<&str>, a11y_dir: Option<&Path>, product: Option<&str>) -> Result<Value> {
    let store = Store::open_existing(root)?;
    let repo_name = match repo {
        Some(r) => r.to_string(),
        None => store.repos()?.into_iter().find(|r| r.role == "root").map(|r| r.name).ok_or_else(|| AppError::NotFound("no root repo; name one with --repo".into()))?,
    };
    let r = store.repo_by_name(&repo_name)?.ok_or_else(|| AppError::NotFound(format!("no repo named {repo_name}")))?;
    super::archive::refuse_if_archived(&store, &repo_name)?;
    let run = store.latest_done_run(r.id.unwrap())?.ok_or_else(|| AppError::NotFound(format!("{repo_name} has no finished run; build it first")))?;
    let run_id = run.id.unwrap().0;
    let conn = store.conn();
    let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
    let mut by_qn: BTreeMap<String, String> = BTreeMap::new(); // screen qn -> key
    let call_paths: BTreeSet<String> = {
        let mut st = conn.prepare("SELECT DISTINCT s.path FROM edge e JOIN node s ON s.id = e.source_node_id WHERE e.run_id = ?1 AND e.kind = 'calls_route'")?;
        let v = st.query_map([run_id], |x| x.get::<_, String>(0))?.collect::<std::result::Result<BTreeSet<_>, _>>()?;
        v
    };
    {
        let mut st = conn.prepare("SELECT qualified_name, name, path FROM node WHERE run_id = ?1 AND kind = 'screen' ORDER BY qualified_name")?;
        let rows = st.query_map([run_id], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, String>(2)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        for (qn, name, path) in rows {
            let key = screen_key(&name);
            let platform = platform_of(&qn);
            let e = entries.entry(key.clone()).or_default();
            match platform {
                "web" => e.web = true,
                "ios" => e.ios = true,
                "android" => e.android = true,
                _ => {
                    e.ios = true;
                    e.android = true;
                }
            }
            e.calls |= call_paths.contains(&path);
            e.screens.push(json!({"qualified_name": qn, "name": name, "platform": platform, "path": path}));
            by_qn.insert(qn, key);
        }
    }
    // view models: which platforms show each
    let mut vms: BTreeMap<String, BTreeMap<&'static str, BTreeSet<String>>> = BTreeMap::new();
    {
        let mut st = conn.prepare("SELECT s.qualified_name, s.name, t.name FROM edge e JOIN node s ON s.id = e.source_node_id JOIN node t ON t.id = e.target_node_id WHERE e.run_id = ?1 AND e.kind = 'renders' ORDER BY 1, 3")?;
        let rows = st.query_map([run_id], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, String>(2)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        for (qn, name, vm) in rows {
            if let Some(k) = by_qn.get(&qn) {
                entries.get_mut(k).unwrap().renders.insert(vm.clone());
            }
            let plats: &[&'static str] = match platform_of(&qn) {
                "web" => &["web"],
                "ios" => &["ios"],
                "android" => &["android"],
                _ => &["ios", "android"],
            };
            for p in plats {
                vms.entry(vm.clone()).or_default().entry(p).or_default().insert(name.clone());
            }
        }
    }
    // captures
    let dir = a11y_dir.unwrap_or(root);
    let caps: Vec<A11yCapture> = load_all(dir, product);
    for c in &caps {
        let e = entries.entry(screen_key(&c.screen)).or_default();
        let set = if c.platform == "ios" {
            e.cap_ios = true;
            e.ios = true;
            &mut e.buttons_ios
        } else {
            e.cap_android = true;
            e.android = true;
            &mut e.buttons_android
        };
        for x in c.elements.iter().filter(|x| x.role == "button" || x.role == "tab") {
            set.insert(x.label.trim().to_string());
        }
    }
    let norm = |s: &BTreeSet<String>| -> BTreeMap<String, String> { s.iter().map(|b| (b.to_lowercase(), b.clone())).collect() };
    let phones_any = entries.values().any(|e| e.ios) || entries.values().any(|e| e.android);
    let (any_web, any_ios, any_android) = (entries.values().any(|e| e.web), entries.values().any(|e| e.ios), entries.values().any(|e| e.android));
    let (mut ui_only_n, mut ios_missing, mut android_missing, mut web_missing, mut diffs) = (0, 0, 0, 0, 0);
    let mut rows = vec![];
    for (key, e) in &entries {
        let present: Vec<&str> = [(e.web, "web"), (e.ios, "phone-ios"), (e.android, "phone-android")].iter().filter(|p| p.0).map(|p| p.1).collect();
        let missing: Vec<&str> = [(any_web && !e.web, "web"), (any_ios && !e.ios, "phone-ios"), (any_android && !e.android, "phone-android")].iter().filter(|p| p.0).map(|p| p.1).collect();
        web_missing += missing.contains(&"web") as usize;
        ios_missing += missing.contains(&"phone-ios") as usize;
        android_missing += missing.contains(&"phone-android") as usize;
        let from_code = !e.screens.is_empty();
        let ui_only = from_code && !e.calls && e.renders.is_empty();
        ui_only_n += ui_only as usize;
        let (bi, ba) = (norm(&e.buttons_ios), norm(&e.buttons_android));
        let mut row = json!({
            "key": key, "screens": e.screens, "present_on": present, "missing_on": missing,
            "captured": {"ios": e.cap_ios, "android": e.cap_android},
            "calls_route": e.calls, "view_models": e.renders, "ui_only": ui_only,
        });
        if e.cap_ios && e.cap_android {
            let ios_only: Vec<&String> = bi.iter().filter(|(k, _)| !ba.contains_key(*k)).map(|(_, v)| v).collect();
            let android_only: Vec<&String> = ba.iter().filter(|(k, _)| !bi.contains_key(*k)).map(|(_, v)| v).collect();
            diffs += (!ios_only.is_empty() || !android_only.is_empty()) as usize;
            row["actions"] = json!({"ios_only": ios_only, "android_only": android_only});
        }
        rows.push(row);
    }
    let vm_rows: Vec<Value> = vms
        .iter()
        .map(|(name, m)| {
            let g = |p: &str| m.get(p).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
            let missing: Vec<&str> = [("web", any_web), ("ios", any_ios), ("android", any_android)].iter().filter(|(p, any)| *any && !m.contains_key(p)).map(|(p, _)| *p).collect();
            json!({"name": name, "web": g("web"), "ios": g("ios"), "android": g("android"), "missing_on": missing})
        })
        .collect();
    let _ = phones_any;
    Ok(json!({
        "repo": repo_name, "run_id": run_id, "captures": caps.len(),
        "summary": {"screens": rows.len(), "ui_only": ui_only_n, "missing_web": web_missing, "missing_phone_ios": ios_missing, "missing_phone_android": android_missing, "action_diffs": diffs},
        "screens": rows, "view_models": vm_rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::screen_key;
    #[test]
    fn keys_match_across_platform_naming() {
        assert_eq!(screen_key("HomeScreen"), "home");
        assert_eq!(screen_key("HomeView"), "home");
        assert_eq!(screen_key("/"), "home");
        assert_eq!(screen_key("/rooms/:id"), "room");
        assert_eq!(screen_key("RoomsViewController"), "room");
        assert_eq!(screen_key("Settings"), "setting");
        assert_eq!(screen_key("detail/{}"), "detail");
    }
}
