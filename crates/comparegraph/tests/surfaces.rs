//! `a11y-import` and `surfaces` end to end on `fixtures/surfaces`: code screens from a built clone, phone captures from dumps.
mod common;
use common::{cc, git, ok, run};
use std::path::Path;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, t) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}
fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surfaces")
}
fn built() -> (tempfile::TempDir, tempfile::TempDir) {
    let (ws, base) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let app = base.path().join("app");
    copy_dir(&fixtures().join("app"), &app);
    std::fs::write(app.join("LICENSE"), "MIT License\n\nCopyright (c) 2026 S\n").unwrap();
    git(&app, &["init", "-q"]);
    git(&app, &["add", "."]);
    git(&app, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "x"]);
    ok(ws.path(), &["add", app.to_str().unwrap(), "--name", "app", "--as-root"]);
    ok(ws.path(), &["build", "app"]);
    (ws, base)
}
fn import(ws: &Path, file: &str, screen: &str, extra: &[&str]) -> serde_json::Value {
    let f = fixtures().join("a11y").join(file);
    let mut a = vec!["a11y-import", f.to_str().unwrap(), "--product", "app", "--screen", screen];
    a.extend_from_slice(extra);
    ok(ws, &a)
}

#[test]
fn a11y_import_writes_phone_captures_and_names_the_platform() {
    let (ws, _b) = built();
    let v = import(ws.path(), "rooms-xctest.txt", "room", &[]);
    assert_eq!(v["data"]["platform"], "ios");
    assert_eq!(v["data"]["roles"]["tab"], 1);
    assert!(ws.path().join("ui-a11y/app/room/populated-ios.json").is_file());
    let v = import(ws.path(), "rooms-maestro.json", "room", &["--platform", "android"]);
    assert_eq!(v["data"]["source"], "maestro");
    let e = run(ws.path(), &["a11y-import", fixtures().join("a11y/rooms-maestro.json").to_str().unwrap(), "--product", "app", "--screen", "room"]);
    assert_eq!(e["error"]["code"], "invalid_arguments", "{e}");
}

#[test]
fn surfaces_lists_where_each_screen_exists_what_differs_and_what_calls_nothing() {
    let (ws, _b) = built();
    import(ws.path(), "rooms-xctest.txt", "room", &[]);
    import(ws.path(), "rooms-uiautomator.xml", "room", &[]);
    let v = ok(ws.path(), &["surfaces"]);
    let d = &v["data"];
    let row = |k: &str| d["screens"].as_array().unwrap().iter().find(|r| r["key"] == k).unwrap_or_else(|| panic!("{k} in {d}")).clone();
    // web, iOS and Android each have a screen named room
    let room = row("room");
    let on: Vec<&str> = room["present_on"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert!(on.contains(&"web") && on.contains(&"phone-ios") && on.contains(&"phone-android"), "{room}");
    // captured buttons that exist on one phone only
    assert_eq!(room["actions"]["ios_only"], serde_json::json!(["Filter"]), "{room}");
    assert_eq!(room["actions"]["android_only"], serde_json::json!(["Settings & more", "Share room"]), "{room}");
    // a screen that calls a route is not UI only; one that calls none is
    assert_eq!(row("inbox")["ui_only"], true);
    assert_eq!(row("room")["calls_route"], true);
    // the shared view model is shown by Home on iOS and Android, by Settings on Android only
    let vms = d["view_models"].as_array().unwrap();
    let s = vms.iter().find(|m| m["name"] == "SettingsViewModel").unwrap();
    assert_eq!(s["android"], serde_json::json!(["SettingsScreen"]));
    assert_eq!(s["missing_on"], serde_json::json!(["web", "ios"]), "{s}");
    let r = vms.iter().find(|m| m["name"] == "RoomsViewModel").unwrap();
    assert_eq!(r["missing_on"], serde_json::json!(["web"]), "{r}");
}

#[test]
fn surfaces_is_deterministic_and_read_only() {
    let (ws, _b) = built();
    let a = ok(ws.path(), &["surfaces"]);
    let b = ok(ws.path(), &["surfaces"]);
    assert_eq!(a["data"], b["data"]);
    let _ = cc(ws.path());
}
