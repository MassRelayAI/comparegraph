//! Scoring round 3: `comparegraph score ...` is the scoregraph command line, `ui system` falls back to the widest desktop capture,
//! `ui structure-diff --pair` pairs differently named screens by width class and says so, `ui colour-vision` compares two controls.
//! Synthetic captures only.
use assert_cmd::Command;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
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
fn cg(dir: &Path, args: &[&str]) -> (i32, Value) {
    let o = Command::cargo_bin("comparegraph").unwrap().current_dir(dir).arg("--pretty").args(args).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    (o.status.code().unwrap(), serde_json::from_str(&s).unwrap_or_else(|e| panic!("{args:?}: not json ({e}): {s}")))
}
fn limits(v: &Value) -> Vec<(String, String)> {
    let l = v["evidence"]["limitations"].as_array().cloned().or_else(|| v["data"]["limitation_items"].as_array().cloned()).unwrap_or_default();
    l.iter().map(|x| (x["code"].as_str().unwrap_or("").to_string(), x["detail"].as_str().unwrap_or("").to_string())).collect()
}

#[test]
fn comparegraph_score_is_the_scoregraph_command_line() {
    let (ws, caps) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let rubric = root().join("fixtures/reviews/rubric.md");
    let doc = json!({ "schema": "ui-design/1", "product": "mk", "screen": "q", "viewport": "390x844", "width": 390, "height": 844,
        "nodes": [{ "i": 0, "p": -1, "tag": "html", "box": [0, 0, 390, 844] }, { "i": 1, "p": 0, "tag": "button", "id": "buy", "box": [0, 0, 100, 20] }] });
    let f = caps.path().join("ui/mk/design/q-390x844-ref.json");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, serde_json::to_vec(&doc).unwrap()).unwrap();
    let csv = ws.path().join("s.csv");
    std::fs::write(&csv, "screen,dimension,score,evidence,refs\nprofile,layout,4,\"small tap target\",capture:ui/mk/design/q-390x844-ref.json#button#buy\nprofile,copy,6,\"fine\",\nprofile,speed,6,\"fine\",\n").unwrap();
    let w = ws.path().to_str().unwrap();
    // both spellings reach scoregraph
    for word in ["score", "scoregraph"] {
        let (rc, v) = cg(ws.path(), &[word, "--root", w, "rubric", "add", rubric.to_str().unwrap(), "--by", "t"]);
        assert!(rc == 0 && v["ok"] == true, "{word}: {v}");
        let (rc, v) = cg(ws.path(), &[word, "--root", w, "score", csv.to_str().unwrap(), "--rubric", "shop-review", "--by", "t", "--juror", &format!("j-{word}"), "--date", "2026-12-18", "--captures", caps.path().to_str().unwrap()]);
        assert!(rc == 0 && v["ok"] == true, "{word}: {v}");
        assert_eq!(v["data"]["mode"], "captures", "{v}");
        assert_eq!(v["data"]["refs"]["unresolved"], 0, "{v}");
    }
}

#[test]
fn comparegraph_score_help_is_scoregraphs_and_other_words_are_not_aliases() {
    let o = Command::cargo_bin("comparegraph").unwrap().args(["score", "--help"]).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("scoregraph") && text.contains("rubric"), "{text}");
    let o = Command::cargo_bin("comparegraph").unwrap().args(["scoring", "x"]).output().unwrap();
    assert!(!o.status.success());
}

fn clean_with_viewport(vp: &str) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    copy_dir(&root().join("fixtures/ui/ui/clean"), &d.path().join("ui/clean"));
    let dir = d.path().join("ui/clean/room/populated");
    let old = dir.join("1440x900-ref.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&old).unwrap()).unwrap();
    v["viewport"] = json!(vp);
    std::fs::remove_file(&old).unwrap();
    std::fs::write(dir.join(format!("{vp}-ref.json")), v.to_string()).unwrap();
    d
}

#[test]
fn system_derives_from_the_widest_desktop_capture_and_says_which() {
    let d = clean_with_viewport("1280x800");
    let (rc, v) = cg(d.path(), &["ui", "system", "clean", "--ui-root", "."]);
    assert_eq!(rc, 0, "{v}");
    assert_eq!(v["data"]["source"], "derived", "{v}");
    let l = limits(&v);
    assert!(l.iter().any(|(c, t)| c == "viewport_not_default" && t.contains("1280x800") && t.contains("1280 css px")), "{l:?}");
    assert!(l.iter().any(|(c, t)| c == "system_derived" && t.contains("1280x800")), "{l:?}");
}

#[test]
fn system_does_not_stand_in_a_phone_for_a_desktop() {
    let d = clean_with_viewport("390x844");
    let (rc, v) = cg(d.path(), &["ui", "system", "clean", "--ui-root", "."]);
    assert_ne!(rc, 0, "{v}");
    assert!(v.to_string().contains("no desktop capture"), "{v}");
}

fn design(product: &str, screen: &str, w: u32, h: u32, nodes: Value) -> Value {
    json!({ "schema": "ui-design/1", "product": product, "screen": screen, "viewport": format!("{w}x{h}"), "width": w, "height": h, "seat": "ref", "nodes": nodes })
}
fn put(root: &Path, d: &Value) {
    let (p, s, vp) = (d["product"].as_str().unwrap(), d["screen"].as_str().unwrap(), d["viewport"].as_str().unwrap());
    let dir = root.join("ui").join(p).join("design");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{s}-{vp}-ref.json")), d.to_string()).unwrap();
}

#[test]
fn structure_diff_pairs_named_screens_and_widths_and_states_the_pairing() {
    let d = tempfile::tempdir().unwrap();
    copy_dir(&root().join("fixtures/ui-structure/ui"), &d.path().join("ui"));
    // ref: the master-detail page under another name, the desktop one 1280 wide
    for (vp, w, h) in [("1440x900", 1280, 800), ("390x844", 390, 844)] {
        let mut s: Value = serde_json::from_str(&std::fs::read_to_string(d.path().join(format!("ui/fx/design/master-detail-{vp}-ref.json"))).unwrap()).unwrap();
        s["product"] = json!("ref");
        s["screen"] = json!("detail-page");
        s["viewport"] = json!(format!("{w}x{h}"));
        s["width"] = json!(w);
        s["height"] = json!(h);
        put(d.path(), &s);
    }
    // without --pair the names differ: nothing is paired
    let (rc, v) = cg(d.path(), &["ui", "structure-diff", "--ours", "fx", "--ref", "ref", "--screen", "master-detail"]);
    assert_eq!(rc, 0, "{v}");
    assert!(v["data"]["items"].as_array().unwrap().is_empty(), "{v}");
    assert!(limits(&v).iter().any(|(c, _)| c == "no_shared_screen"));
    // with it they are, and the row says which widths met
    let (rc, v) = cg(d.path(), &["ui", "structure-diff", "--ours", "fx", "--ref", "ref", "--screen", "master-detail", "--pair", "master-detail=detail-page"]);
    assert_eq!(rc, 0, "{v}");
    let item = &v["data"]["items"][0];
    assert_eq!(item["screen"], "master-detail");
    assert_eq!(item["refScreen"], "detail-page");
    let rows = item["viewports"].as_array().unwrap();
    let desk = rows.iter().find(|r| r["class"] == "desktop").unwrap();
    assert_eq!((desk["ours"].as_str(), desk["ref"].as_str()), (Some("1440x900"), Some("1280x800")));
    let p = desk["pairing"].as_str().unwrap();
    assert!(p.contains("1440x900") && p.contains("1280x800") && p.contains("160 px apart"), "{p}");
    assert!(rows.iter().any(|r| r["class"] == "phone" && r["widthDelta"] == 0.0), "{rows:?}");
    assert!(limits(&v).iter().any(|(c, t)| c == "viewport_width_differs" && t.contains("160 px")), "{:?}", limits(&v));
    assert!(v["data"]["onlyRef"].as_array().unwrap().is_empty(), "{v}");
    // a pair that names nothing is said, not ignored
    let (_, v) = cg(d.path(), &["ui", "structure-diff", "--ours", "fx", "--ref", "ref", "--pair", "nope=detail-page"]);
    assert!(limits(&v).iter().any(|(c, t)| c == "pair_unknown" && t.contains("nope")), "{:?}", limits(&v));
    let (rc, _) = cg(d.path(), &["ui", "structure-diff", "--ours", "fx", "--ref", "ref", "--pair", "nonsense"]);
    assert_ne!(rc, 0);
}

fn buttons(yes: &str, no: &str) -> Value {
    json!([
        { "i": 0, "p": -1, "tag": "html", "box": [0, 0, 400, 300], "s": { "background-color": "rgb(255, 255, 255)" } },
        { "i": 1, "p": 0, "tag": "button", "testid": "buy-yes", "class": "btn price yes", "name": "Yes 62c", "box": [0, 0, 120, 44], "s": { "background-color": yes, "color": "rgb(255, 255, 255)" } },
        { "i": 2, "p": 0, "tag": "button", "testid": "buy-no", "class": "btn price no", "name": "No 38c", "box": [130, 0, 120, 44], "s": { "background-color": no, "color": "rgb(255, 255, 255)" } },
    ])
}

#[test]
fn colour_vision_pair_reports_normal_protan_and_deutan_for_two_controls() {
    let d = tempfile::tempdir().unwrap();
    let bad = d.path().join("bad.json");
    std::fs::write(&bad, design("p", "s", 400, 300, buttons("rgb(214, 58, 47)", "rgb(47, 163, 74)")).to_string()).unwrap();
    let (rc, v) = cg(d.path(), &["ui", "colour-vision", bad.to_str().unwrap(), "--pair", "[data-testid=buy-yes]", ".no"]);
    assert_eq!(rc, 0, "{v}");
    let data = &v["data"];
    assert_eq!(data["a"]["matched"], "testid");
    assert_eq!(data["b"]["matched"], "class");
    assert_eq!(data["a"]["fill"], "#d63a2f");
    let views = data["views"].as_array().unwrap();
    let by = |n: &str| views.iter().find(|x| x["vision"] == n).unwrap();
    assert_eq!(by("normal")["pass"], true, "{data}");
    assert_eq!(by("deuteranopia")["pass"], false, "{data}");
    assert_eq!(by("protanopia")["pass"], false, "{data}");
    assert!(by("normal")["a"]["inkContrast"].as_f64().unwrap() > 3.0);
    assert!(by("deuteranopia")["deltaE"].as_f64().unwrap() < by("normal")["deltaE"].as_f64().unwrap());
    // blue and orange survive all three views
    let good = d.path().join("good.json");
    std::fs::write(&good, design("p", "s", 400, 300, buttons("rgb(31, 95, 191)", "rgb(240, 160, 48)")).to_string()).unwrap();
    let (_, v) = cg(d.path(), &["ui", "colour-vision", good.to_str().unwrap(), "--pair", "@1", "@2"]);
    assert!(v["data"]["views"].as_array().unwrap().iter().all(|x| x["pass"] == true), "{v}");
    assert_eq!(v["data"]["a"]["matched"], "@N");
    // a selector that names nothing, or two nodes, is an error that says so
    let (rc, v) = cg(d.path(), &["ui", "colour-vision", good.to_str().unwrap(), "--pair", "#nothing", "@2"]);
    assert_ne!(rc, 0);
    assert!(v.to_string().contains("matches no element"), "{v}");
    let (rc, v) = cg(d.path(), &["ui", "colour-vision", good.to_str().unwrap(), "--pair", "button", "@2"]);
    assert_ne!(rc, 0);
    assert!(v.to_string().contains("matches several"), "{v}");
}
