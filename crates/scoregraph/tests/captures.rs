//! `scoregraph score --captures`: the same capture-only scoring as `comparegraph reviews import --captures`, through the
//! scoregraph binary alone: no workspace, no repo, no commit. Synthetic capture only.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn sg(root: &Path, args: &[&str]) -> (Value, i32) {
    let o = Command::new(env!("CARGO_BIN_EXE_scoregraph")).arg("--root").arg(root).args(args).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    (serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}: {text}")), o.status.code().unwrap())
}
#[test]
fn a_run_is_scored_from_a_capture_with_no_workspace() {
    let (root, caps) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let rubric = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/reviews/rubric.md");
    let doc = json!({ "schema": "ui-design/1", "product": "mk", "screen": "q", "viewport": "390x844", "width": 390, "height": 844,
        "nodes": [{ "i": 0, "p": -1, "tag": "html", "box": [0, 0, 390, 844] }, { "i": 1, "p": 0, "tag": "button", "id": "buy", "box": [0, 0, 100, 20] }] });
    let f = caps.path().join("ui/mk/design/q-390x844-ref.json");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, serde_json::to_vec(&doc).unwrap()).unwrap();
    let csv = root.path().join("s.csv");
    std::fs::write(&csv, "screen,dimension,score,evidence,refs\nprofile,layout,4,\"small tap target\",capture:ui/mk/design/q-390x844-ref.json#button#buy\nprofile,copy,6,\"fine\",\nprofile,speed,6,\"fine\",\n").unwrap();
    let (v, rc) = sg(root.path(), &["rubric", "add", rubric.to_str().unwrap(), "--by", "t"]);
    assert!(rc == 0 && v["ok"] == true, "{v}");
    let (v, rc) = sg(root.path(), &["score", csv.to_str().unwrap(), "--rubric", "shop-review", "--by", "t", "--juror", "j", "--date", "2026-12-18", "--captures", caps.path().to_str().unwrap()]);
    assert!(rc == 0 && v["ok"] == true, "{v}");
    assert_eq!(v["data"]["mode"], "captures");
    assert_eq!(v["data"]["refs"]["unresolved"], 0, "{v}");
    assert!(!root.path().join(".comparegraph").exists());
    let (v, rc) = sg(root.path(), &["check", "--ui-root", caps.path().to_str().unwrap()]);
    assert!(rc == 0, "{v}");
    std::fs::write(&f, b"{}").unwrap();
    let (v, rc) = sg(root.path(), &["check", "--ui-root", caps.path().to_str().unwrap()]);
    assert!(rc != 0 && v["error"]["data"]["problems"].to_string().contains("ref_no_longer_resolves"), "{v}");
}

#[test]
fn a_capture_ref_resolves_by_test_id_class_or_index_and_the_report_says_which_and_whether_the_node_fits_the_note() {
    let (root, caps) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let rubric = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/reviews/rubric.md");
    let doc = json!({ "schema": "ui-design/1", "product": "mk", "screen": "q", "viewport": "390x844", "width": 390, "height": 844,
        "nodes": [
            { "i": 0, "p": -1, "tag": "html", "box": [0, 0, 390, 844] },
            { "i": 1, "p": 0, "tag": "button", "testid": "buy-yes", "class": "btn price-tag", "name": "Buy Yes 62c", "box": [0, 0, 100, 20] },
            { "i": 2, "p": 0, "tag": "button", "testid": "buy-no", "class": "btn", "label": "Buy No", "box": [0, 30, 100, 20] },
            { "i": 3, "p": 0, "tag": "nav", "role": "navigation", "id": "main-nav", "box": [0, 60, 100, 20] }
        ] });
    let f = caps.path().join("ui/mk/design/q-390x844-ref.json");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, serde_json::to_vec(&doc).unwrap()).unwrap();
    let c = "capture:ui/mk/design/q-390x844-ref.json";
    let csv = root.path().join("s.csv");
    // layout: the test id, the buy button; copy: a class (price-tag is on one node); speed: an index that is the nav, not what the note talks about
    std::fs::write(&csv, format!("screen,dimension,score,note,refs\nprofile,layout,4,\"the buy button is small\",{c}#buy-yes;{c}#[data-testid=buy-no]\nprofile,copy,6,\"price tag reads well\",{c}#.price-tag\nprofile,speed,6,\"the buy button is quick\",{c}#@3;{c}#nope-not-there\n")).unwrap();
    let (v, rc) = sg(root.path(), &["rubric", "add", rubric.to_str().unwrap(), "--by", "t"]);
    assert!(rc == 0 && v["ok"] == true, "{v}");
    let args = ["score", csv.to_str().unwrap(), "--rubric", "shop-review", "--by", "t", "--juror", "j", "--date", "2026-12-18", "--captures", caps.path().to_str().unwrap(), "--dry-run"];
    let (v, rc) = sg(root.path(), &args);
    assert_eq!(rc, 0, "{v}");
    assert_eq!(v["data"]["dry_run"], true);
    assert!(!root.path().join("reviews/runs").exists(), "a dry run writes nothing");
    assert!(!root.path().join(".comparegraph").exists());
    let refs = v["data"]["runs"][0]["capture_refs"].as_array().unwrap().clone();
    let row = |d: &str, needle: &str| refs.iter().find(|r| r["dimension"] == d && r["ref"].as_str().unwrap().contains(needle)).unwrap_or_else(|| panic!("no {d} {needle}: {refs:?}")).clone();
    let a = row("layout", "buy-yes");
    assert_eq!((a["resolved_by"].as_str(), a["matched"].as_str()), (Some("selector"), Some("testid")), "{a}");
    assert_eq!(a["node"]["i"], 1);
    assert_eq!(a["subject"]["match"], "overlap", "{a}");
    let b = row("layout", "buy-no");
    assert_eq!(b["matched"], "testid");
    assert_eq!(b["node"]["i"], 2);
    let k = row("copy", ".price-tag");
    assert_eq!(k["matched"], "class", "{k}");
    assert_eq!(k["node"]["i"], 1);
    let n = row("speed", "@3");
    assert_eq!((n["resolved_by"].as_str(), n["matched"].as_str()), (Some("@N"), Some("@N")), "{n}");
    assert_eq!(n["subject"]["match"], "no_overlap", "the nav is not what the note says: {n}");
    let miss = row("speed", "nope-not-there");
    assert_eq!(miss["state"], "unresolved", "{miss}");
    assert!(miss.get("node").is_none());
    assert_eq!(v["data"]["refs"]["unresolved"], 1, "{v}");
}
