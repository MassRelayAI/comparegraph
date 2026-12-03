//! Surface tag and layer on a claim: stored, one claim per layer, shown by `claims`, read by `matrix` and `parity`.
//! Only `real` counts as `has`. Every test drives the binary.
use comparegraph::application::{add::add_repo, build::build_repo};
use comparegraph::providers::BuildOptions;
use std::process::Command;

fn commit_all(d: &std::path::Path, msg: &str) {
    for args in [
        vec!["add", "."],
        vec![
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            msg,
        ],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(d)
            .args(&args)
            .status()
            .unwrap()
            .success());
    }
}
fn clone_with(files: &[(&str, &str)]) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for (p, c) in files {
        let f = d.path().join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, c).unwrap();
    }
    std::fs::write(
        d.path().join("LICENSE"),
        "MIT License\n\nCopyright (c) 2026 S\n",
    )
    .unwrap();
    assert!(Command::new("git")
        .arg("-C")
        .arg(d.path())
        .args(["init", "-q"])
        .status()
        .unwrap()
        .success());
    commit_all(d.path(), "x");
    d
}
fn cc(root: &std::path::Path) -> assert_cmd::Command {
    let mut c = assert_cmd::Command::cargo_bin("comparegraph").unwrap();
    c.arg("--root").arg(root);
    c
}
fn json(a: assert_cmd::assert::Assert) -> serde_json::Value {
    serde_json::from_slice(&a.get_output().stdout).unwrap()
}
const PACK: &str = "---\nfamily: fam\ndescription: d\n---\n| id | group | feature | definition | counts_as_has | tier | weight |\n|---|---|---|---|---|---|---|\n\
| routing.retry | routing | Retry with backoff | Failed calls are retried | a retry loop | basics | 2 |\n\
| memory.recall | memory | Recall | Past turns | a store read | extra | 1 |\n";

fn setup() -> (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir) {
    let ws = tempfile::tempdir().unwrap();
    let pack = tempfile::tempdir().unwrap();
    std::fs::write(pack.path().join("rows.md"), PACK).unwrap();
    cc(ws.path())
        .args(["family", "add"])
        .arg(pack.path())
        .assert()
        .success();
    let a = clone_with(&[(
        "src/net/a.py",
        "def retry_with_backoff():
    return 1

def recall_turns():
    return 2
",
    )]);
    add_repo(ws.path(), a.path(), Some("a"), true).unwrap();
    build_repo(ws.path(), "a", "reference", &BuildOptions::default()).unwrap();
    (ws, a, pack)
}
fn claim(
    ws: &std::path::Path,
    feature: &str,
    verdict: &str,
    extra: &[&str],
) -> assert_cmd::assert::Assert {
    let mut c = cc(ws);
    c.args([
        "claim",
        "a",
        feature,
        verdict,
        "--author",
        "t",
        "--at",
        "src/net/a.py:1-2",
    ]);
    c.args(extra);
    c.assert()
}
fn cell(m: &serde_json::Value, feature: &str) -> String {
    let row = m["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == feature)
        .unwrap();
    row["cells"][0].as_str().unwrap().to_string()
}

#[test]
fn layer_claims_supersede_only_their_own_layer_and_claims_shows_the_fields() {
    let (ws, _a, _p) = setup();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "web", "--surface", "real"],
    )
    .success();
    claim(
        ws.path(),
        "routing.retry",
        "partial",
        &["--layer", "phone", "--surface", "sample"],
    )
    .success();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "web", "--surface", "real", "--note", "again"],
    )
    .success();
    let v = json(
        cc(ws.path())
            .args(["claims", "--repo", "a"])
            .assert()
            .success(),
    );
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "one live claim per layer: {items:?}");
    let web = items.iter().find(|c| c["layer"] == "web").unwrap();
    assert_eq!(web["surface"], "real");
    assert!(
        web["supersedes_id"].is_number(),
        "the second web claim supersedes the first"
    );
    let phone = items.iter().find(|c| c["layer"] == "phone").unwrap();
    assert_eq!(phone["surface"], "sample");
    assert!(
        phone["supersedes_id"].is_null(),
        "a phone claim never supersedes a web one"
    );
    let h = json(
        cc(ws.path())
            .args(["claims", "--repo", "a", "--history"])
            .assert()
            .success(),
    );
    assert_eq!(h["data"]["items"].as_array().unwrap().len(), 3);
}

#[test]
fn matrix_counts_only_a_real_surface_as_has_and_filters_by_layer() {
    let (ws, _a, _p) = setup();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "backend", "--surface", "real"],
    )
    .success();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "web", "--surface", "sample"],
    )
    .success();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "phone", "--surface", "mockup"],
    )
    .success();
    claim(ws.path(), "memory.recall", "has", &[]).success(); // no tag: the verdict stands
    let m = |l: Option<&str>| {
        let mut c = cc(ws.path());
        c.args(["matrix", "fam"]);
        if let Some(l) = l {
            c.args(["--layer", l]);
        }
        json(c.assert().success())
    };
    assert_eq!(cell(&m(Some("backend")), "routing.retry"), "has");
    assert_eq!(
        cell(&m(Some("web")), "routing.retry"),
        "partial",
        "sample reads partial"
    );
    assert_eq!(
        cell(&m(Some("phone")), "routing.retry"),
        "none",
        "mockup reads none"
    );
    assert_eq!(
        cell(&m(None), "routing.retry"),
        "has",
        "no layer: backend first"
    );
    assert_eq!(cell(&m(None), "memory.recall"), "has");
    assert_eq!(cell(&m(Some("web")), "memory.recall"), "-", "no web claim");
    cc(ws.path())
        .args(["matrix", "fam", "--layer", "tablet"])
        .assert()
        .failure();
}

#[test]
fn parity_lists_where_web_and_phone_differ() {
    let (ws, _a, _p) = setup();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "web", "--surface", "real"],
    )
    .success();
    claim(
        ws.path(),
        "routing.retry",
        "has",
        &["--layer", "phone", "--surface", "mockup"],
    )
    .success();
    claim(
        ws.path(),
        "memory.recall",
        "has",
        &["--layer", "web", "--surface", "real"],
    )
    .success();
    claim(
        ws.path(),
        "memory.recall",
        "has",
        &["--layer", "phone", "--surface", "real"],
    )
    .success();
    let v = json(cc(ws.path()).args(["parity", "fam"]).assert().success());
    let rows = v["data"]["rows"].as_array().unwrap();
    let same = rows
        .iter()
        .find(|r| r["feature"] == "memory.recall")
        .unwrap();
    assert_eq!(same["parity"], "same");
    let d = rows
        .iter()
        .find(|r| r["feature"] == "routing.retry")
        .unwrap();
    assert_eq!(d["web"], "has");
    assert_eq!(d["phone"], "none");
    assert_eq!(d["parity"], "web_ahead");
    assert_eq!(v["data"]["web_ahead"], 1);
    assert_eq!(v["data"]["features"], 2);
}

#[test]
fn a_bad_surface_or_layer_is_refused() {
    let (ws, _a, _p) = setup();
    claim(ws.path(), "routing.retry", "has", &["--surface", "pretty"]).failure();
    claim(ws.path(), "routing.retry", "has", &["--layer", "tablet"]).failure();
}

#[test]
fn a_batch_row_carries_surface_and_layer() {
    let (ws, _a, _p) = setup();
    let row = r#"{"repo":"a","feature":"routing.retry","verdict":"has","author":"t","at":["src/net/a.py:1-2"],"surface":"real","layer":"phone"}"#;
    let f = ws.path().join("rows.jsonl");
    std::fs::write(
        &f,
        format!(
            "{row}
"
        ),
    )
    .unwrap();
    cc(ws.path())
        .args(["claim", "--batch"])
        .arg(&f)
        .assert()
        .success();
    let v = json(
        cc(ws.path())
            .args(["claims", "--repo", "a"])
            .assert()
            .success(),
    );
    assert_eq!(v["data"]["items"][0]["layer"], "phone");
    assert_eq!(v["data"]["items"][0]["surface"], "real");
}
