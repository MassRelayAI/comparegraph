//! CMP-UI-1 design-copy lane, second round (2026-12-18): the structure checks are never null (market-screen, phone,
//! colour-vision), a sign-up sheet is not a bottom nav, a capture says it was still loading or truncated, and every ui verb
//! reads a design copy through `ui from-design`. Classes: checks, sheet, honesty, convert.
use assert_cmd::Command;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn fx() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ui-structure")
}
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy_dir(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}
fn cg(root: &Path, args: &[&str]) -> (i32, Value) {
    let out = Command::cargo_bin("comparegraph").unwrap().current_dir(root).arg("--pretty").arg("ui").args(args).output().unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    (out.status.code().unwrap(), serde_json::from_str(&s).unwrap_or_else(|e| panic!("not json ({e}): {s}")))
}
fn node(i: usize, p: i64, tag: &str, b: [f64; 4], extra: Value) -> Value {
    let mut n = json!({ "i": i, "p": p, "tag": tag, "box": b });
    for (k, v) in extra.as_object().unwrap() {
        n[k] = v.clone();
    }
    n
}
/// Write one design copy (and its screenshot) under `<root>/ui/<product>/design/`.
fn design(root: &Path, product: &str, screen: &str, w: u32, h: u32, nodes: Vec<Value>, extra: Value) {
    let png = format!("fake png of {product} {screen} {w}x{h}").into_bytes();
    let sha: String = Sha256::digest(&png).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all(root.join("ui/blobs")).unwrap();
    std::fs::write(root.join(format!("ui/blobs/{sha}.png")), &png).unwrap();
    let dir = root.join("ui").join(product).join("design");
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = json!({
        "schema": "ui-design/1", "product": product, "screen": screen, "viewport": format!("{w}x{h}"), "width": w, "height": h,
        "seat": "ref", "image": { "file": format!("blobs/{sha}.png"), "sha256": sha },
        "completeness": { "nodesTotal": nodes.len(), "nodesKept": nodes.len(), "truncated": false, "missed": [] },
        "nodes": nodes,
    });
    for (k, v) in extra.as_object().unwrap() {
        doc[k] = v.clone();
    }
    std::fs::write(dir.join(format!("{screen}-{w}x{h}-ref.json")), serde_json::to_vec(&doc).unwrap()).unwrap();
}
fn root_nodes(w: f64, h: f64) -> Vec<Value> {
    vec![node(0, -1, "html", [0.0, 0.0, w, h], json!({})), node(1, 0, "body", [0.0, 0.0, w, h], json!({}))]
}
fn capture_of<'a>(v: &'a Value, screen: &str, viewport: &str) -> &'a Value {
    v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["screen"] == screen)
        .unwrap_or_else(|| panic!("no screen {screen}: {v}"))["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["viewport"] == viewport)
        .unwrap_or_else(|| panic!("no capture {viewport}"))
}
fn check<'a>(c: &'a Value, id: &str) -> &'a Value {
    c["structureChecks"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap_or_else(|| panic!("no check {id} in {}", c["structureChecks"]))
}
fn limitation_codes(v: &Value) -> Vec<String> {
    v["evidence"]["limitations"].as_array().map(|a| a.iter().map(|l| l["code"].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

/// a market question page: price buttons (yes green, no red), a chart, an order ticket and positions
fn market_phone(root: &Path, yes: &str, no: &str) {
    let mut n = root_nodes(390.0, 844.0);
    n.push(node(2, 1, "main", [0.0, 0.0, 390.0, 790.0], json!({ "role": "main" })));
    n.push(node(3, 2, "h1", [10.0, 10.0, 360.0, 30.0], json!({ "name": "Will it rain tomorrow?" })));
    n.push(node(4, 2, "button", [10.0, 60.0, 170.0, 30.0], json!({ "name": "Yes 62c", "s": { "background-color": yes } })));
    n.push(node(5, 2, "button", [200.0, 60.0, 170.0, 48.0], json!({ "name": "No 38c", "s": { "background-color": no } })));
    n.push(node(6, 2, "svg", [10.0, 120.0, 360.0, 240.0], json!({})));
    n.push(node(7, 2, "section", [10.0, 380.0, 360.0, 100.0], json!({ "name": "Your positions" })));
    n.push(node(8, 1, "div", [0.0, 780.0, 390.0, 64.0], json!({ "pos": "fixed", "id": "buybar" })));
    n.push(node(9, 8, "button", [10.0, 786.0, 370.0, 48.0], json!({ "name": "Buy Yes" })));
    n.push(node(10, 2, "div", [300.0, 500.0, 200.0, 40.0], json!({})));
    design(root, "mk", "question", 390, 844, n, json!({}));
}

mod checks {
    use super::*;
    #[test]
    fn structure_checks_are_an_array_even_without_limits_and_say_why() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx(), d.path());
        // the fixture's archetype (landing) has no limits anywhere: an empty list and the reason, never null
        let (rc, v) = cg(d.path(), &["structure", "fx", "--screen", "topbar"]);
        assert_eq!(rc, 0, "{v}");
        let c = capture_of(&v, "topbar", "1440x900");
        assert!(c["structureChecks"].is_array(), "{c}");
        assert!(c["structureChecksNote"].as_str().unwrap().contains("no structure limits"), "{c}");
        // no archetype at all: the same, and it says how to give one
        let e = tempfile::tempdir().unwrap();
        let mut n = root_nodes(1440.0, 900.0);
        n.push(node(2, 1, "main", [0.0, 0.0, 1440.0, 900.0], json!({ "role": "main", "name": "Home" })));
        design(e.path(), "na", "home", 1440, 900, n, json!({}));
        let (_, v) = cg(e.path(), &["structure", "na"]);
        let c = capture_of(&v, "home", "1440x900");
        assert!(c["structureChecks"].is_array() && c["archetype"].is_null(), "{c}");
        assert!(c["structureChecksNote"].as_str().unwrap().contains("no archetype"), "{c}");
    }
    #[test]
    fn a_market_screen_is_inferred_and_judged_with_phone_and_colour_checks() {
        let d = tempfile::tempdir().unwrap();
        market_phone(d.path(), "rgb(214, 58, 47)", "rgb(47, 163, 74)");
        let (rc, v) = cg(d.path(), &["structure", "mk"]);
        assert_eq!(rc, 0, "{v}");
        let c = capture_of(&v, "question", "390x844");
        assert_eq!(c["archetype"], "market-screen");
        assert_eq!(c["archetypeSource"], "inferred");
        for id in ["outcomePriceButtons", "chart", "orderTicket", "positions"] {
            assert_eq!(check(c, id)["pass"], true, "{id}: {}", check(c, id));
            assert_eq!(check(c, id)["group"], "market");
        }
        // phone: the Yes button is 30px tall, the 200px box ends at 500px on a 390px screen
        assert_eq!(check(c, "tapTargets")["pass"], false);
        assert_eq!(check(c, "tapTargets")["value"], 1);
        assert_eq!(check(c, "horizontalOverflow")["pass"], false);
        assert_eq!(check(c, "chromeShare")["pass"], true);
        // yes green / no red are not told apart by a dichromat
        assert_eq!(check(c, "colourVision:deuteranopia:yes/no")["pass"], false);
        assert_eq!(check(c, "colourVision:protanopia:yes/no")["pass"], false);
        // the archetype's own structure limits (built in) judged it too
        assert!(check(c, "navPlacement").get("group").is_none(), "archetype limits keep their shape");
    }
    #[test]
    fn a_colour_blind_safe_pair_passes_and_an_explicit_flag_overrides_the_archetype() {
        let d = tempfile::tempdir().unwrap();
        market_phone(d.path(), "rgb(31, 95, 191)", "rgb(240, 160, 48)");
        let (_, v) = cg(d.path(), &["structure", "mk", "--archetype", "settings"]);
        let c = capture_of(&v, "question", "390x844");
        assert_eq!(c["archetype"], "settings");
        assert_eq!(c["archetypeSource"], "flag");
        assert_eq!(check(c, "colourVision:deuteranopia:yes/no")["pass"], true);
        assert!(c["structureChecks"].as_array().unwrap().iter().all(|x| x["group"] != "market"));
        assert!(c["structureChecksNote"].as_str().unwrap().contains("no structure limits"), "{c}");
    }
}

mod sheet {
    use super::*;
    fn signup(root: &Path, backdrop: bool) {
        let mut n = root_nodes(390.0, 844.0);
        n.push(node(2, 1, "main", [0.0, 0.0, 390.0, 844.0], json!({ "role": "main" })));
        let mut parent = 1;
        let mut next = 3;
        if backdrop {
            n.push(node(3, 1, "div", [0.0, 0.0, 390.0, 844.0], json!({ "pos": "fixed", "s": { "background-color": "rgba(0, 0, 0, 0.5)" } })));
            parent = 3;
            next = 4;
        }
        n.push(node(next, parent, "div", [0.0, 690.0, 390.0, 154.0], json!({ "pos": "fixed" })));
        for (k, name) in ["Continue with Google", "Continue with Apple", "Use e-mail"].iter().enumerate() {
            n.push(node(next + 1 + k, next as i64, "a", [16.0, 700.0 + 44.0 * k as f64, 358.0, 40.0], json!({ "name": name })));
        }
        design(root, "su", "signup", 390, 844, n, json!({}));
    }
    #[test]
    fn a_sign_up_sheet_over_a_backdrop_is_a_sheet_and_not_the_navigation() {
        let d = tempfile::tempdir().unwrap();
        signup(d.path(), true);
        let (_, v) = cg(d.path(), &["structure", "su"]);
        let s = &capture_of(&v, "signup", "390x844")["structure"];
        assert_eq!(s["detailsOpen"], "sheet", "{s}");
        assert_ne!(s["navPlacement"], "bottom", "{s}");
    }
    #[test]
    fn the_same_box_with_no_backdrop_stays_a_bottom_bar() {
        let d = tempfile::tempdir().unwrap();
        signup(d.path(), false);
        let (_, v) = cg(d.path(), &["structure", "su"]);
        let s = &capture_of(&v, "signup", "390x844")["structure"];
        assert_eq!(s["navPlacement"], "bottom", "{s}");
    }
}

mod honesty {
    use super::*;
    #[test]
    fn a_loading_screen_is_named_in_the_limitations() {
        let d = tempfile::tempdir().unwrap();
        let mut n = root_nodes(390.0, 844.0);
        n.push(node(2, 1, "div", [100.0, 400.0, 190.0, 30.0], json!({ "name": "Loading…" })));
        design(d.path(), "ld", "home", 390, 844, n, json!({}));
        let (_, v) = cg(d.path(), &["structure", "ld"]);
        assert!(limitation_codes(&v).contains(&"capture_still_loading".to_string()), "{v}");
    }
    #[test]
    fn a_capture_that_flagged_itself_as_loading_or_warned_is_repeated_back() {
        let d = tempfile::tempdir().unwrap();
        let mut n = root_nodes(390.0, 844.0);
        for k in 0..4 {
            n.push(node(2 + k, 1, "p", [0.0, 40.0 * k as f64, 390.0, 30.0], json!({ "name": format!("Row {k}") })));
        }
        design(d.path(), "wn", "home", 390, 844, n, json!({ "loading": true, "warnings": ["wait-for `#feed` did not appear in 8000ms"] }));
        let (_, v) = cg(d.path(), &["structure", "wn"]);
        let codes = limitation_codes(&v);
        assert!(codes.contains(&"capture_still_loading".to_string()) && codes.contains(&"capture_warning".to_string()), "{v}");
    }
    #[test]
    fn truncation_is_stated_with_counts() {
        let d = tempfile::tempdir().unwrap();
        let mut n = root_nodes(390.0, 844.0);
        for k in 0..4 {
            n.push(node(2 + k, 1, "p", [0.0, 40.0 * k as f64, 390.0, 30.0], json!({ "name": format!("Row {k}") })));
        }
        design(d.path(), "tr", "home", 390, 844, n, json!({ "completeness": { "nodesTotal": 31000, "nodesKept": 20000, "truncated": true, "missed": [] } }));
        let (_, v) = cg(d.path(), &["structure", "tr"]);
        let l = v["evidence"]["limitations"].as_array().unwrap().iter().find(|l| l["code"] == "capture_truncated").unwrap_or_else(|| panic!("{v}"));
        let m = l["detail"].as_str().unwrap_or("");
        assert!(m.contains("20000 of 31000") && m.contains("11000 dropped"), "{l}");
    }
}

mod convert {
    use super::*;
    fn all_verbs_read(root: &Path) {
        let (rc, v) = cg(root, &["products"]);
        assert_eq!(rc, 0, "{v}");
        assert!(v["data"]["items"].as_array().unwrap().iter().any(|p| p["product"] == "fx" && p["evidenceFiles"] == 6), "{v}");
        let (rc, v) = cg(root, &["screens", "fx"]);
        assert_eq!(rc, 0, "{v}");
        assert_eq!(v["data"]["items"].as_array().unwrap().len(), 3, "{v}");
        let (rc, v) = cg(root, &["show", "fx", "topbar", "--viewport", "390x844", "--seat", "ref"]);
        assert_eq!(rc, 0, "{v}");
        assert_eq!(v["data"]["metrics"][0]["pass"], Value::Null, "unmeasured, not a verdict: {v}");
        assert!(v["data"]["layout"]["regions"].as_array().is_some_and(|r| !r.is_empty()), "{v}");
        let (rc, v) = cg(root, &["system", "fx"]);
        assert_eq!(rc, 0, "{v}");
        let (rc, v) = cg(root, &["diff", "topbar", "--ours", "fx", "--ref", "fx", "--viewport", "390x844", "--seat", "ref", "--ref-seat", "ref"]);
        assert_eq!(rc, 0, "{v}");
        for verb in [&["nav", "fx"][..], &["graph", "fx"], &["limits"], &["structure", "fx"]] {
            let (rc, v) = cg(root, verb);
            // nav and graph need their own files: an honest "none", never a crash on the converted tree
            assert!(rc == 0 || v["error"].is_object(), "{verb:?}: {v}");
        }
    }
    #[test]
    fn every_ui_verb_reads_the_design_copies_after_from_design() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx(), d.path());
        let (rc, v) = cg(d.path(), &["from-design"]);
        assert_eq!(rc, 0, "{v}");
        assert_eq!(v["data"]["written"], 6, "{v}");
        assert_eq!(v["data"]["skipped"].as_array().unwrap().len(), 0, "{v}");
        all_verbs_read(d.path());
    }
    #[test]
    fn from_design_can_write_to_another_folder_and_a_dry_run_writes_nothing() {
        let (src, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        copy_dir(&fx(), src.path());
        let (rc, v) = cg(src.path(), &["from-design", "--dry-run"]);
        assert_eq!(rc, 0, "{v}");
        assert_eq!(v["data"]["written"], 6);
        assert!(!src.path().join("ui/fx/topbar").exists());
        let o = out.path().to_str().unwrap();
        let (rc, v) = cg(src.path(), &["from-design", "--out", o]);
        assert_eq!(rc, 0, "{v}");
        assert!(out.path().join("ui/fx/topbar/populated/390x844-ref.json").is_file());
        assert!(std::fs::read_dir(out.path().join("ui/blobs")).unwrap().count() >= 6, "the screenshots travel with the evidence");
        let (rc, v) = cg(out.path(), &["screens", "fx"]);
        assert_eq!(rc, 0, "{v}");
    }
    #[test]
    fn a_loading_capture_is_filed_as_loading_skeleton_and_a_missing_screenshot_is_skipped_with_a_reason() {
        let d = tempfile::tempdir().unwrap();
        let mut n = root_nodes(390.0, 844.0);
        n.push(node(2, 1, "div", [100.0, 400.0, 190.0, 30.0], json!({ "name": "Loading..." })));
        design(d.path(), "ld", "home", 390, 844, n, json!({}));
        let mut n = root_nodes(390.0, 844.0);
        n.push(node(2, 1, "p", [0.0, 0.0, 390.0, 30.0], json!({ "name": "x" })));
        design(d.path(), "ld", "gone", 390, 844, n, json!({ "image": null }));
        let (rc, v) = cg(d.path(), &["from-design", "--product", "ld"]);
        assert_eq!(rc, 0, "{v}");
        assert!(d.path().join("ui/ld/home/loading-skeleton/390x844-ref.json").is_file(), "{v}");
        let skipped = v["data"]["skipped"].to_string();
        assert!(skipped.contains("no image"), "{skipped}");
    }
    #[test]
    fn latest_is_refused_as_a_version() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx(), d.path());
        let (rc, _) = cg(d.path(), &["from-design", "--version", "latest"]);
        assert_ne!(rc, 0);
    }
}
