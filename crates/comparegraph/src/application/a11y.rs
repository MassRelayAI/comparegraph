//! `a11y-import`: an accessibility-tree dump from a running app, read into a `ui-a11y/1` capture (screen, state, phone, the
//! elements a person can see or press with their bounds). Import only: nothing here starts an emulator or a device.
//! Formats: Maestro `hierarchy` JSON, Android `uiautomator dump` XML, iOS XCUITest `debugDescription` text.
//! Written to `ui-a11y/<product>/<screen>/<state>-<platform>.json`; `surfaces` reads those files back.
use super::{AppError, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const A11Y_SCHEMA: &str = "ui-a11y/1";
pub const ROLES: &[&str] = &["button", "textfield", "label", "tab", "switch", "image"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub role: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct A11yCapture {
    pub schema: String,
    pub product: String,
    pub screen: String,
    pub state: String,
    /// `ios` | `android`
    pub platform: String,
    /// always `phone` for an import
    pub device_class: String,
    /// `maestro` | `uiautomator` | `xctest`
    pub source: String,
    pub elements: Vec<Element>,
}

/// The format of a dump, by its first characters.
pub fn detect(text: &str) -> &'static str {
    let t = text.trim_start();
    if t.starts_with("<?xml") || t.starts_with("<hierarchy") {
        "uiautomator"
    } else if t.starts_with('{') || t.starts_with('[') {
        "maestro"
    } else {
        "xctest"
    }
}

fn unescape(s: &str) -> String {
    s.replace("&#10;", "\n").replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn parse_android_bounds(s: &str) -> Option<Bounds> {
    let re = Regex::new(r"\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]").unwrap();
    let c = re.captures(s)?;
    let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0);
    Some(Bounds { x: n(1), y: n(2), w: n(3) - n(1), h: n(4) - n(2) })
}

fn android_role(class: &str, clickable: bool, label: &str) -> Option<&'static str> {
    let c = class.rsplit('.').next().unwrap_or(class);
    let leaf = c.rsplit('$').next().unwrap_or(c);
    if leaf.starts_with("Tab") && !leaf.starts_with("TabLayout") && !leaf.starts_with("TabHost") && !leaf.starts_with("Table") {
        Some("tab")
    } else if c.contains("EditText") || c.contains("TextField") || c.contains("AutoComplete") || c.contains("SearchView") {
        Some("textfield")
    } else if c.contains("Switch") || c.contains("CheckBox") || c.contains("Toggle") || c.contains("RadioButton") {
        Some("switch")
    } else if c.contains("Button") {
        Some("button")
    } else if c.contains("ImageView") {
        if clickable && !label.is_empty() {
            Some("button")
        } else {
            Some("image")
        }
    } else if c.contains("TextView") {
        Some(if clickable { "button" } else { "label" })
    } else if clickable && !label.is_empty() {
        Some("button")
    } else {
        None
    }
}

/// Android `uiautomator dump`: every `<node ...>` with a label (`text`, else `content-desc`) or an editable role.
pub fn parse_uiautomator(text: &str) -> Vec<Element> {
    let node = Regex::new(r"<node\b([^>]*)>").unwrap();
    let attr = Regex::new(r#"([\w-]+)="([^"]*)""#).unwrap();
    let mut out = vec![];
    for n in node.captures_iter(text) {
        let get = |k: &str| attr.captures_iter(&n[1]).find(|a| &a[1] == k).map(|a| unescape(&a[2])).unwrap_or_default();
        let (t, d) = (get("text"), get("content-desc"));
        let label = if t.is_empty() { d } else { t };
        let id = get("resource-id");
        let Some(role) = android_role(&get("class"), get("clickable") == "true", &label) else { continue };
        if label.is_empty() && role != "textfield" {
            continue;
        }
        out.push(Element { role: role.into(), label, id: (!id.is_empty()).then_some(id), bounds: parse_android_bounds(&get("bounds")) });
    }
    out
}

fn walk_maestro(v: &Value, out: &mut Vec<Element>) {
    if let Some(a) = v.get("attributes").and_then(Value::as_object) {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let label = ["text", "accessibilityText", "title", "label", "value", "hintText"].iter().map(|k| s(k)).find(|x| !x.is_empty()).unwrap_or_default();
        let class = s("class");
        let clickable = s("clickable") == "true";
        let role = if class.is_empty() {
            if s("hintText").is_empty() { clickable.then_some("button") } else { Some("textfield") }
        } else {
            android_role(&class, clickable, &label)
        };
        if let Some(role) = role {
            if !label.is_empty() || role == "textfield" {
                let id = s("resource-id");
                out.push(Element { role: role.into(), label, id: (!id.is_empty()).then_some(id), bounds: parse_android_bounds(&s("bounds")) });
            }
        }
    }
    if let Some(ch) = v.get("children").and_then(Value::as_array) {
        for c in ch {
            walk_maestro(c, out);
        }
    }
}

/// Maestro `hierarchy` JSON: a tree of `{attributes, children}`.
pub fn parse_maestro(text: &str) -> Result<Vec<Element>> {
    let v: Value = serde_json::from_str(text).map_err(|e| AppError::InvalidArguments(format!("not a Maestro hierarchy JSON: {e}")))?;
    let mut out = vec![];
    match &v {
        Value::Array(a) => a.iter().for_each(|x| walk_maestro(x, &mut out)),
        _ => walk_maestro(&v, &mut out),
    }
    Ok(out)
}

/// iOS XCUITest `debugDescription`: one element per line, indentation is depth, `{{x, y}, {w, h}}` its frame.
pub fn parse_xctest(text: &str) -> Vec<Element> {
    let line = Regex::new(r"^(\s*)(?:[→←]\s*)?([A-Za-z]+)(?:\s*\([^)]*\))?,(.*)$").unwrap();
    let frame = Regex::new(r"\{\{(-?[\d.]+), (-?[\d.]+)\}, \{(-?[\d.]+), (-?[\d.]+)\}\}").unwrap();
    let q = |k: &str| Regex::new(&format!(r"\b{k}: '((?:[^'\\]|\\.)*)'")).unwrap();
    let (r_label, r_id, r_ph, r_title, r_value) = (q("label"), q("identifier"), q("placeholderValue"), q("title"), q("value"));
    let mut out = vec![];
    let mut tabbar_indent: Option<usize> = None;
    for l in text.lines() {
        let Some(c) = line.captures(l) else { continue };
        let indent = c[1].chars().count();
        let (kind, rest) = (&c[2], &c[3]);
        if tabbar_indent.is_some_and(|t| indent <= t) {
            tabbar_indent = None;
        }
        if kind == "TabBar" {
            tabbar_indent = Some(indent);
            continue;
        }
        let g = |r: &Regex| r.captures(rest).map(|m| m[1].to_string());
        let id = g(&r_id);
        let label = g(&r_label).or_else(|| g(&r_title)).or_else(|| g(&r_ph)).or_else(|| g(&r_value)).unwrap_or_default();
        let role = match kind {
            "Button" if tabbar_indent.is_some() => "tab",
            "Tab" => "tab",
            "Button" | "Link" => "button",
            "TextField" | "SecureTextField" | "TextView" | "SearchField" => "textfield",
            "StaticText" => "label",
            "Switch" | "Toggle" | "CheckBox" => "switch",
            "Image" | "Icon" => "image",
            _ => continue,
        };
        if label.is_empty() && role != "textfield" {
            continue;
        }
        let bounds = frame.captures(rest).map(|f| {
            let n = |i: usize| f[i].parse::<f64>().unwrap_or(0.0);
            Bounds { x: n(1), y: n(2), w: n(3), h: n(4) }
        });
        out.push(Element { role: role.into(), label, id, bounds });
    }
    out
}

pub struct ImportArgs<'a> {
    pub file: &'a Path,
    pub product: &'a str,
    pub screen: &'a str,
    pub state: &'a str,
    pub platform: Option<&'a str>,
    pub format: Option<&'a str>,
    pub out_dir: &'a Path,
}

fn token(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && !s.starts_with('.')
}

/// Parse the dump and write the capture; returns it with the file it went to.
pub fn import(a: &ImportArgs) -> Result<(A11yCapture, PathBuf)> {
    for (n, v) in [("product", a.product), ("screen", a.screen), ("state", a.state)] {
        if !token(v) {
            return Err(AppError::InvalidArguments(format!("{n} `{v}` must be a path-safe token")));
        }
    }
    let text = std::fs::read_to_string(a.file).map_err(|e| AppError::Io(a.file.to_path_buf(), e))?;
    let format = match a.format {
        None | Some("auto") => detect(&text),
        Some("maestro") => "maestro",
        Some("uiautomator") => "uiautomator",
        Some("xctest") => "xctest",
        Some(o) => return Err(AppError::InvalidArguments(format!("format `{o}` must be auto|maestro|uiautomator|xctest"))),
    };
    let platform = match (a.platform, format) {
        (Some(p @ ("ios" | "android")), _) => p,
        (Some(o), _) => return Err(AppError::InvalidArguments(format!("platform `{o}` must be ios|android"))),
        (None, "uiautomator") => "android",
        (None, "xctest") => "ios",
        (None, _) => return Err(AppError::InvalidArguments("a Maestro dump needs --platform ios|android".into())),
    };
    let elements = match format {
        "uiautomator" => parse_uiautomator(&text),
        "maestro" => parse_maestro(&text)?,
        _ => parse_xctest(&text),
    };
    if elements.is_empty() {
        return Err(AppError::Empty(format!("no labelled elements found in {} read as {format}", a.file.display())));
    }
    let cap = A11yCapture {
        schema: A11Y_SCHEMA.into(),
        product: a.product.into(),
        screen: a.screen.into(),
        state: a.state.into(),
        platform: platform.into(),
        device_class: "phone".into(),
        source: format.into(),
        elements,
    };
    let dir = a.out_dir.join("ui-a11y").join(a.product).join(a.screen);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Io(dir.clone(), e))?;
    let file = dir.join(format!("{}-{platform}.json", a.state));
    let mut s = serde_json::to_string_pretty(&cap).unwrap();
    s.push('\n');
    std::fs::write(&file, s).map_err(|e| AppError::Io(file.clone(), e))?;
    Ok((cap, file))
}

/// Every capture under `<dir>/ui-a11y` (optionally of one product), in path order.
pub fn load_all(dir: &Path, product: Option<&str>) -> Vec<A11yCapture> {
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "json") {
                    out.push(p);
                }
            }
        }
    }
    walk(&dir.join("ui-a11y"), &mut files);
    files.sort();
    files
        .iter()
        .filter_map(|f| serde_json::from_str::<A11yCapture>(&std::fs::read_to_string(f).ok()?).ok())
        .filter(|c| c.schema == A11Y_SCHEMA && product.is_none_or(|p| c.product == p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fx(name: &str) -> String {
        std::fs::read_to_string(format!("{}/../../fixtures/surfaces/a11y/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }
    #[test]
    fn uiautomator_dump_reads_buttons_fields_labels_and_tabs_with_bounds() {
        let e = parse_uiautomator(&fx("rooms-uiautomator.xml"));
        let has = |role: &str, label: &str| e.iter().any(|x| x.role == role && x.label == label);
        assert!(has("label", "Rooms"), "{e:?}");
        assert!(has("button", "Join room"), "{e:?}");
        assert!(has("textfield", "Search rooms"), "{e:?}");
        assert!(has("tab", "Home"), "{e:?}");
        assert!(has("button", "Settings & more"), "entities decode: {e:?}");
        let b = e.iter().find(|x| x.label == "Join room").unwrap().bounds.clone().unwrap();
        assert_eq!((b.x, b.y, b.w, b.h), (100.0, 400.0, 880.0, 120.0));
    }
    #[test]
    fn maestro_hierarchy_reads_the_same_roles() {
        let e = parse_maestro(&fx("rooms-maestro.json")).unwrap();
        let has = |role: &str, label: &str| e.iter().any(|x| x.role == role && x.label == label);
        assert!(has("label", "Rooms"), "{e:?}");
        assert!(has("button", "Join room"), "{e:?}");
        assert!(has("textfield", "Search rooms"), "{e:?}");
        assert!(has("tab", "Home"), "{e:?}");
    }
    #[test]
    fn xctest_debug_description_reads_roles_frames_and_tab_bar_buttons() {
        let e = parse_xctest(&fx("rooms-xctest.txt"));
        let has = |role: &str, label: &str| e.iter().any(|x| x.role == role && x.label == label);
        assert!(has("label", "Rooms"), "{e:?}");
        assert!(has("button", "Join room"), "{e:?}");
        assert!(has("textfield", "Search rooms"), "{e:?}");
        assert!(has("tab", "Home"), "{e:?}");
        assert!(!e.iter().any(|x| x.role == "button" && x.label == "Home"), "a tab-bar button is a tab: {e:?}");
        let b = e.iter().find(|x| x.label == "Join room").unwrap().bounds.clone().unwrap();
        assert_eq!((b.x, b.y, b.w, b.h), (20.0, 400.0, 350.0, 44.0));
    }
    #[test]
    fn format_is_detected_and_import_writes_a_phone_capture() {
        assert_eq!(detect(&fx("rooms-uiautomator.xml")), "uiautomator");
        assert_eq!(detect(&fx("rooms-maestro.json")), "maestro");
        assert_eq!(detect(&fx("rooms-xctest.txt")), "xctest");
        let d = tempfile::tempdir().unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surfaces/a11y/rooms-xctest.txt");
        let (cap, path) = import(&ImportArgs { file: &f, product: "app", screen: "rooms", state: "populated", platform: None, format: None, out_dir: d.path() }).unwrap();
        assert_eq!((cap.platform.as_str(), cap.device_class.as_str()), ("ios", "phone"));
        assert!(path.ends_with("ui-a11y/app/rooms/populated-ios.json"), "{path:?}");
        assert_eq!(load_all(d.path(), Some("app")).len(), 1);
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surfaces/a11y/rooms-maestro.json");
        let err = import(&ImportArgs { file: &f, product: "app", screen: "rooms", state: "populated", platform: None, format: None, out_dir: d.path() });
        assert!(matches!(err, Err(AppError::InvalidArguments(_))), "maestro needs a platform");
    }
}
