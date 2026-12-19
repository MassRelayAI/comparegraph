//! Scored reviews from capture files alone (2026-12-18): no .comparegraph store, no registered repo, no clone, no commit.
//! The evidence is `capture:FILE#selector` (a design copy and a node of it); the run is pinned to the sha256 of the captures it
//! cites, and `reviews check --ui-root DIR` reads them again. Synthetic captures only.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const FILE: &str = "ui/mk/design/question-390x844-ref.json";

fn rubric() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/reviews/rubric.md")
}
fn write_capture(dir: &Path, tap_h: f64) {
    let nodes = json!([
        { "i": 0, "p": -1, "tag": "html", "box": [0, 0, 390, 844] },
        { "i": 1, "p": 0, "tag": "body", "box": [0, 0, 390, 844] },
        { "i": 2, "p": 1, "tag": "button", "id": "buy", "name": "Buy Yes", "box": [10, 780, 370, tap_h] },
        { "i": 3, "p": 1, "tag": "button", "name": "Share", "box": [10, 20, 40, 40] },
        { "i": 4, "p": 1, "tag": "button", "name": "Save", "box": [60, 20, 40, 40] },
        { "i": 5, "p": 1, "tag": "svg", "role": "img", "box": [10, 120, 370, 240] },
    ]);
    let doc = json!({ "schema": "ui-design/1", "product": "mk", "screen": "question", "viewport": "390x844", "width": 390, "height": 844, "seat": "ref", "nodes": nodes });
    let p = dir.join(FILE);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, serde_json::to_vec(&doc).unwrap()).unwrap();
}
fn scores(dir: &Path) -> PathBuf {
    let csv = format!(
        "screen,dimension,score,evidence,refs\n\
         profile,layout,4,\"the buy bar is only 20px tall\",capture:{FILE}#button#buy\n\
         profile,copy,6,\"the chart has no label\",capture:{FILE}#svg@img\n\
         profile,speed,5,\"two share-like buttons\",capture:{FILE}#button\n"
    );
    let p = dir.join("scores.csv");
    std::fs::write(&p, csv).unwrap();
    p
}
struct W {
    root: tempfile::TempDir,
    caps: tempfile::TempDir,
}
fn w() -> W {
    let (root, caps) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_capture(caps.path(), 20.0);
    W { root, caps }
}
fn rubric_add(w: &W) -> Value {
    ok(w.root.path(), &["reviews", "rubric", "add", rubric().to_str().unwrap(), "--by", "tester"])
}
fn import(w: &W, extra: &[&str]) -> Value {
    let csv = scores(w.root.path());
    let (c, caps) = (csv.to_str().unwrap().to_string(), w.caps.path().to_str().unwrap().to_string());
    let mut a: Vec<&str> = vec!["reviews", "import", &c, "--rubric", "shop-review", "--by", "tester", "--juror", "jury-a", "--date", "2026-12-18", "--captures", &caps];
    a.extend_from_slice(extra);
    run(w.root.path(), &a)
}

#[test]
fn a_rubric_and_a_run_are_recorded_without_any_store() {
    let w = w();
    assert!(!w.root.path().join(".comparegraph").exists());
    let r = rubric_add(&w);
    assert_eq!(r["data"]["status"], "new");
    assert!(r["evidence"]["limitations"].as_array().unwrap().iter().any(|l| l["code"] == "no_store"), "{r}");
    let v = import(&w, &[]);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["data"]["mode"], "captures");
    assert_eq!(v["data"]["repo"], "captures");
    let run = &v["data"]["runs"][0];
    assert_eq!(run["id"], "shop-review/captures/2026-12-18-r1-jury-a");
    assert!(run["commit"].as_str().unwrap().starts_with("captures:"), "{run}");
    assert_eq!(run["cells"], 3, "{run}");
    assert!(v["evidence"]["limitations"].as_array().unwrap().iter().any(|l| l["code"] == "no_store"), "{v}");
    // the store was not conjured, the run file exists, and the run reads back
    assert!(!w.root.path().join(".comparegraph").exists());
    assert!(w.root.path().join("reviews/runs/shop-review/captures/2026-12-18-r1-jury-a.json").is_file());
    let s = ok(w.root.path(), &["reviews", "show", "shop-review/captures/2026-12-18-r1-jury-a"]);
    assert_eq!(s["data"]["cells"].as_array().unwrap().len(), 3, "{s}"); // a11y does not apply to profile
}

#[test]
fn a_selector_resolves_to_one_node_or_names_the_candidates() {
    let w = w();
    rubric_add(&w);
    let v = import(&w, &[]);
    let s = ok(w.root.path(), &["reviews", "show", "shop-review/captures/2026-12-18-r1-jury-a"]);
    let refs = |dim: &str| -> Value { s["data"]["cells"].as_array().unwrap().iter().find(|c| c["dimension"] == dim).unwrap()["refs"].clone() };
    let layout = &refs("layout")[0];
    assert_eq!(layout["state"], "resolved", "{layout}");
    assert_eq!(layout["path"], FILE);
    assert_eq!(layout["span_sha256"].as_str().unwrap().len(), 64, "the node is pinned");
    assert_eq!(layout["blob"].as_str().unwrap().len(), 64, "the file is pinned");
    assert_eq!(refs("copy")[0]["state"], "resolved", "tag@role form");
    let speed = &refs("speed")[0];
    assert_eq!(speed["state"], "unresolved");
    assert_eq!(speed["reason"], "ambiguous_selector");
    assert_eq!(speed["candidates"], json!(["@2", "@3", "@4"]));
    assert_eq!(v["data"]["refs"]["unresolved"], 1, "{v}");
}

#[test]
fn an_index_selector_and_a_missing_one() {
    let w = w();
    rubric_add(&w);
    let csv = w.root.path().join("scores.csv");
    std::fs::write(
        &csv,
        format!(
            "screen,dimension,score,evidence,refs\nprofile,layout,5,\"x\",capture:{FILE}#@3\nprofile,copy,5,\"x\",capture:{FILE}#table\nprofile,speed,5,\"x\",capture:ui/mk/design/none.json#@1\n"
        ),
    )
    .unwrap();
    let (c, caps) = (csv.to_str().unwrap(), w.caps.path().to_str().unwrap());
    let v = ok(w.root.path(), &["reviews", "import", c, "--rubric", "shop-review", "--by", "t", "--juror", "j", "--date", "2026-12-18", "--captures", caps]);
    let un: Vec<String> = v["data"]["runs"][0]["unresolved"].as_array().unwrap().iter().map(|u| format!("{}:{}", u["dimension"].as_str().unwrap(), u["reason"].as_str().unwrap())).collect();
    assert_eq!(un, ["copy:no_such_selector", "speed:no_such_file"], "{v}");
}

#[test]
fn check_rereads_the_captures_and_goes_red_when_one_changed_or_vanished() {
    let w = w();
    rubric_add(&w);
    import(&w, &[]);
    let caps = w.caps.path().to_str().unwrap().to_string();
    let g = ok(w.root.path(), &["reviews", "check", "--ui-root", &caps]);
    assert_eq!(g["data"]["problems"].as_array().unwrap().len(), 0, "{g}");
    assert_eq!(g["data"]["review_runs"], 1);
    // without the folder it cannot read them again, and says so instead of passing
    let n = ok(w.root.path(), &["reviews", "check"]);
    assert_eq!(n["data"]["clone_unavailable"][0]["reason"], "captures_dir_not_given", "{n}");
    // the node the juror pointed at changed
    write_capture(w.caps.path(), 48.0);
    let v = run(w.root.path(), &["reviews", "check", "--ui-root", &caps]);
    assert_eq!(v["ok"], false, "{v}");
    assert!(v["error"]["data"]["problems"].to_string().contains("ref_content_changed"), "{v}");
    // the capture vanished
    std::fs::remove_file(w.caps.path().join(FILE)).unwrap();
    let v = run(w.root.path(), &["reviews", "check", "--ui-root", &caps]);
    assert!(v["error"]["data"]["problems"].to_string().contains("ref_no_longer_resolves"), "{v}");
}

#[test]
fn the_run_sha_follows_the_captures_it_cites() {
    let w = w();
    rubric_add(&w);
    let a = import(&w, &["--dry-run"]);
    let sha_a = a["data"]["runs"][0]["commit"].as_str().unwrap().to_string();
    assert_eq!(a["data"]["dry_run"], true);
    assert!(!w.root.path().join("reviews/runs").exists(), "a dry run writes nothing");
    write_capture(w.caps.path(), 48.0);
    let b = import(&w, &["--dry-run"]);
    assert_ne!(b["data"]["runs"][0]["commit"].as_str().unwrap(), sha_a);
}

#[test]
fn a_commit_flag_is_refused_with_captures() {
    let w = w();
    rubric_add(&w);
    let csv = scores(w.root.path());
    let caps = w.caps.path().to_str().unwrap();
    let o = cc(w.root.path())
        .args(["reviews", "import", csv.to_str().unwrap(), "--rubric", "shop-review", "--by", "t", "--juror", "j", "--captures", caps, "--sha", "HEAD"])
        .output()
        .unwrap();
    assert!(!o.status.success(), "--captures and --sha are two different kinds of evidence");
    assert!(String::from_utf8_lossy(&o.stderr).contains("cannot be used with"), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn without_captures_a_missing_repo_is_still_required() {
    let w = w();
    rubric_add(&w);
    let csv = scores(w.root.path());
    let o = cc(w.root.path()).args(["reviews", "import", csv.to_str().unwrap(), "--rubric", "shop-review", "--by", "t"]).output().unwrap();
    assert!(!o.status.success(), "--repo is required unless --captures is given");
}
fn run_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            run_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "json") {
            out.push(p);
        }
    }
}
#[test]
fn a_note_column_the_by_flag_as_juror_and_a_capture_evidence_cell_are_all_taken() {
    let w = w();
    rubric_add(&w);
    // no --juror, no juror column: the person recording it is the juror; the evidence cell IS the citation; the note is prose
    let csv = format!(
        "screen,dimension,score,evidence,note\n\
         profile,layout,4,capture:{FILE}#button#buy,\"the buy bar is only 20px tall\"\n\
         profile,copy,6,,\"the chart has no label\"\n\
         profile,speed,na,,\"not measured here\"\n"
    );
    let p = w.root.path().join("scores-note.csv");
    std::fs::write(&p, csv).unwrap();
    let (c, caps) = (p.to_str().unwrap().to_string(), w.caps.path().to_str().unwrap().to_string());
    let v = run(w.root.path(), &["reviews", "import", &c, "--rubric", "shop-review", "--by", "tester", "--date", "2026-12-18", "--captures", &caps]);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["data"]["runs"][0]["id"], "shop-review/captures/2026-12-18-r1-tester", "{v}");
    let mut files = vec![];
    run_files(&w.root.path().join("reviews/runs"), &mut files);
    assert_eq!(files.len(), 1, "{files:?}");
    let run: Value = serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap();
    let cell = |d: &str| run["cells"].as_array().unwrap().iter().find(|c| c["dimension"] == d).unwrap().clone();
    let layout = cell("layout");
    assert_eq!(layout["evidence"], "cited", "{layout}");
    assert_eq!(layout["note"], "the buy bar is only 20px tall", "{layout}");
    assert_eq!(layout["refs"][0]["ref"], format!("capture:{FILE}#button#buy"), "{layout}");
    assert_eq!(cell("copy")["note"], "the chart has no label");
    assert_eq!(cell("copy")["evidence"], "uncited");
    // `na` takes its reason from the note column
    assert_eq!(cell("speed")["status"], "na");
    assert_eq!(cell("speed")["note"], "not measured here");
}
#[test]
fn rubric_help_documents_the_front_matter_scale() {
    let o = cc(tempfile::tempdir().unwrap().path()).args(["reviews", "rubric", "--help"]).output().unwrap();
    let h = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(h.contains("scale_min") && h.contains("scale_max") && h.contains("target"), "{h}");
    let o = cc(tempfile::tempdir().unwrap().path()).args(["reviews", "rubric", "add", "--help"]).output().unwrap();
    let h = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(h.contains("scale_min") && h.contains("scale_max"), "{h}");
}
