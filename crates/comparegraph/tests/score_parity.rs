//! One scoring code path, two binaries: the same fixture through `comparegraph reviews <verb>` and through the `scoregraph`
//! command line (`scoregraph::run_args`, exactly what its `main` prints) gives the same `data` and the same exit code, verb
//! for verb. The envelopes differ by design (comparegraph's carries `recovery`); the answers may not. Synthetic fixtures only
//! (fixtures/reviews, fixtures/score/example).
mod common;
use common::cc;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn git(dir: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, t) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy_tree(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}

/// `scoregraph --root ROOT <args>`: the envelope and the exit code.
fn sg(root: &Path, args: &[&str]) -> (Value, i32) {
    let mut a: Vec<String> = vec!["scoregraph".into(), "--root".into(), root.display().to_string()];
    a.extend(args.iter().map(|s| s.to_string()));
    let o = scoregraph::run_args(a);
    let v: Value = serde_json::from_str(&o.stdout).unwrap_or_else(|e| panic!("scoregraph {args:?}: not an envelope ({e}): {}{}", o.stdout, o.stderr));
    (v, o.code)
}
/// `comparegraph --root ROOT reviews <args>`: the envelope and the exit code.
fn cg(root: &Path, args: &[&str]) -> (Value, i32) {
    let o = cc(root).arg("reviews").args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("comparegraph reviews {args:?}: not an envelope ({e}): {}", String::from_utf8_lossy(&o.stdout)));
    (v, o.status.code().unwrap())
}
/// The verb through both; their `data`, `ok`, error code and exit code must be the same. The answer.
fn same(root: &Path, args: &[&str]) -> (Value, i32) {
    let ((a, ac), (b, bc)) = (sg(root, args), cg(root, args));
    assert_eq!(a["data"], b["data"], "{args:?}: scoregraph and comparegraph disagree\nscoregraph: {a}\ncomparegraph: {b}");
    assert_eq!((a["ok"].clone(), a["error"]["code"].clone(), a["error"]["data"].clone(), ac), (b["ok"].clone(), b["error"]["code"].clone(), b["error"]["data"].clone(), bc), "{args:?}\nscoregraph: {a}\ncomparegraph: {b}");
    (a, ac)
}
fn data(root: &Path, args: &[&str]) -> Value {
    let (v, code) = sg(root, args);
    assert!(v["ok"] == true && code == 0, "{args:?}: exit {code}: {v}");
    v["data"].clone()
}

#[test]
fn every_scoring_verb_answers_the_same_through_both_binaries() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, shop) = (tmp.path().join("ws"), tmp.path().join("shop"));
    std::fs::create_dir_all(&root).unwrap();
    copy_tree(&repo_root().join("fixtures/reviews/app"), &shop);
    git(&shop, &["init", "-q"]);
    git(&shop, &["add", "."]);
    git(&shop, &["commit", "-q", "-m", "shop"]);
    let sha = git(&shop, &["rev-parse", "HEAD"]);
    data(&root, &["repo", "add", "shop", shop.to_str().unwrap(), "--by", "t"]);
    data(&root, &["rubric", "add", repo_root().join("fixtures/reviews/rubric.md").to_str().unwrap(), "--by", "t"]);
    let score = |round: u32, rubric: &str, rows: &[(&str, &str, &str)]| -> String {
        let mut text = String::from("screen,dimension,score,evidence,sha\n");
        for (item, dim, s) in rows {
            text += &format!("{item},{dim},{s},\"render.py:2\",{sha}\n");
        }
        let f = tmp.path().join(format!("{rubric}-r{round}.csv"));
        std::fs::write(&f, text).unwrap();
        let v = data(&root, &["score", f.to_str().unwrap(), "--rubric", rubric, "--repo", "shop", "--by", "t", "--juror", "jury-a", "--round", &round.to_string(), "--date", &format!("2026-12-{:02}", 7 + round)]);
        v["runs"][0]["id"].as_str().unwrap().to_string()
    };
    let round1 = [("checkout", "layout", "6"), ("checkout", "copy", "9"), ("checkout", "a11y", "4"), ("checkout", "speed", "7"), ("profile", "layout", "8"), ("profile", "copy", "5"), ("profile", "speed", "7")];
    let r1 = score(1, "shop-review", &round1);
    let mut worse = round1;
    worse[1] = ("checkout", "copy", "5");
    let r2 = score(2, "shop-review", &worse);

    // the read verbs and the gates: the same answer and the same exit code
    for args in [
        vec!["next"],
        vec!["index"],
        vec!["trend", "--dimension", "copy"],
        vec!["findings"],
        vec!["runs"],
        vec!["show", r1.as_str()],
        vec!["rubrics"],
        vec!["decisions"],
        vec!["feedback", "list"],
    ] {
        let (_, code) = same(&root, &args);
        assert_eq!(code, 0, "{args:?}");
    }
    let (g, code) = same(&root, &["gate", "--base", &r1, "--head", &r2]);
    assert_eq!((code, g["data"]["exit"].as_i64()), (10, Some(10)), "{g}");
    assert_eq!(same(&root, &["gate", "--base", &r1, "--head", &r2, "--advisory"]).1, 0);
    assert_eq!(same(&root, &["gate", "--base", &r1, "--head", "shop-review/shop/nope"]).0["error"]["code"], "not_found");
    assert_eq!(same(&root, &["gap", "--gate", "enforce"]).1, 1);

    // the rule self-test and evaluation over scoregraph v0's example rules
    let ex = repo_root().join("fixtures/score/example");
    let ex = ex.to_str().unwrap();
    assert_eq!(same(&root, &["rules", "selftest", "--rules", ex]).0["data"]["rules"], 7);
    let facts = tmp.path().join("facts.json");
    std::fs::write(&facts, r#"{"facts": {"target": {"min_px": 30}}}"#).unwrap();
    assert_eq!(same(&root, &["rules", "eval", "--rules", ex, "--facts", facts.to_str().unwrap()]).1, 10);

    // a loosened rubric: 13 through both; a decision recorded by one binary is honoured by both
    let text = std::fs::read_to_string(repo_root().join("fixtures/reviews/rubric.md")).unwrap().replace("rubric: shop-review", "rubric: shop-review-v2").replace("target: 7", "target: 3");
    let v2 = tmp.path().join("rubric-v2.md");
    std::fs::write(&v2, text).unwrap();
    data(&root, &["rubric", "add", v2.to_str().unwrap(), "--by", "t"]);
    let r3 = score(3, "shop-review-v2", &round1);
    assert_eq!(same(&root, &["gate", "--base", &r1, "--head", &r3]).1, 13);
    let dec = ["decision", "add", "--id", "d-1", "--rule", "shop-review", "--to", "shop-review-v2", "--why", "targets set before the redesign", "--by", "maintainer", "--date", "2026-12-10"];
    let mut dry = dec.to_vec();
    dry.push("--dry-run");
    same(&root, &dry);
    let (d, code) = cg(&root, &dec);
    assert!(d["ok"] == true && code == 0, "{d}");
    let (g, code) = same(&root, &["gate", "--base", &r1, "--head", &r3]);
    assert_eq!(code, 0, "{g}");
    assert!(g["data"]["loosenings"].as_array().unwrap().iter().all(|l| l["allowed"] == true && l["decision"] == "d-1"), "{g}");
    assert_eq!(same(&root, &["decisions"]).0["data"]["honoured"], 1);

    // privacy: the same refusal through both, nothing written
    let fb = tmp.path().join("fb.jsonl");
    std::fs::write(&fb, r#"{"schema":"feedback/1","id":"fb-1","product":"shop","source":"tester","received_at":"2026-12-01","text":"call me on +1 555 010 2345","status":"new"}"#).unwrap();
    assert_eq!(same(&root, &["feedback", "add", fb.to_str().unwrap(), "--by", "t"]).0["error"]["code"], "check_failed");
    assert_eq!(same(&root, &["feedback", "add", fb.to_str().unwrap(), "--by", "t", "--redact", "--dry-run"]).0["data"]["added"], serde_json::json!(["fb-1"]));
    assert_eq!(same(&root, &["privacy-check", "--hash", "Word"]).1, 0);
}
