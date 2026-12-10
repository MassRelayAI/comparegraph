//! The scoring loop end to end through the `scoregraph` binary, with no `comparegraph` binary involved: register a clone,
//! add a rubric, score a round, ask what to fix next, re-score, gate, index; then the rule self-test over the example
//! rules scoregraph v0 published. Synthetic fixtures only (fixtures/reviews, fixtures/score/example).
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn sg(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_scoregraph"));
    c.arg("--root").arg(root);
    c
}
/// Run a verb; the envelope and the exit code.
fn run(root: &Path, args: &[&str]) -> (Value, i32) {
    let o = sg(root).args(args).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: not an envelope ({e}): {text}"));
    (v, o.status.code().unwrap())
}
fn ok(root: &Path, args: &[&str]) -> Value {
    let (v, code) = run(root, args);
    assert!(v["ok"] == true && code == 0, "{args:?}: exit {code}: {v}");
    v["data"].clone()
}
fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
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

struct Fx {
    tmp: tempfile::TempDir,
    sha: String,
}
impl Fx {
    fn root(&self) -> PathBuf {
        self.tmp.path().join("ws")
    }
    /// Write a scores CSV and record it as a round; the run id.
    fn score(&self, round: u32, juror: &str, rows: &[(&str, &str, &str)]) -> String {
        let mut text = String::from("screen,dimension,score,evidence,sha\n");
        for (item, dim, score) in rows {
            text += &format!("{item},{dim},{score},\"render.py:2\",{}\n", self.sha);
        }
        let file = self.tmp.path().join(format!("r{round}-{juror}.csv"));
        std::fs::write(&file, text).unwrap();
        let date = format!("2026-12-{:02}", 7 + round);
        let v = ok(
            &self.root(),
            &["score", file.to_str().unwrap(), "--rubric", "shop-review", "--repo", "shop", "--by", "tester", "--juror", juror, "--round", &round.to_string(), "--date", &date],
        );
        v["runs"][0]["id"].as_str().unwrap_or_else(|| panic!("no run id in {v}")).to_string()
    }
}
/// A workspace with the synthetic `shop` clone registered and the fixture rubric added.
fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let (ws, shop) = (tmp.path().join("ws"), tmp.path().join("shop"));
    std::fs::create_dir_all(&ws).unwrap();
    copy_tree(&repo_root().join("fixtures/reviews/app"), &shop);
    git(&shop, &["init", "-q"]);
    git(&shop, &["add", "."]);
    git(&shop, &["commit", "-q", "-m", "shop"]);
    let sha = git(&shop, &["rev-parse", "HEAD"]);
    let added = ok(&ws, &["repo", "add", "shop", shop.to_str().unwrap(), "--by", "tester"]);
    assert_eq!(added["status"], "new");
    ok(&ws, &["rubric", "add", repo_root().join("fixtures/reviews/rubric.md").to_str().unwrap(), "--by", "tester"]);
    Fx { tmp, sha }
}
const ROUND1: &[(&str, &str, &str)] =
    &[("checkout", "layout", "6"), ("checkout", "copy", "9"), ("checkout", "a11y", "4"), ("checkout", "speed", "7"), ("profile", "layout", "8"), ("profile", "copy", "5"), ("profile", "speed", "7")];

#[test]
fn the_loop_scores_a_round_names_what_to_fix_and_passes_a_better_re_score() {
    let f = fx();
    let root = f.root();
    assert_eq!(ok(&root, &["repos"])["items"][0]["repo"], "shop");
    assert_eq!(ok(&root, &["repo", "add", "shop", f.tmp.path().join("shop").to_str().unwrap(), "--by", "tester"])["status"], "unchanged");
    assert_eq!(ok(&root, &["rubrics"])["items"][0]["name"], "shop-review");

    let r1 = f.score(1, "jury-a", ROUND1);
    assert_eq!(r1, "shop-review/shop/2026-12-08-r1-jury-a");
    // a11y: one cell at 4 under a target of 7, the furthest under; then layout (mean 7 under 8), then copy and speed at target
    let next = ok(&root, &["next"]);
    let n = &next["items"][0];
    assert_eq!(n["dimension"], "a11y", "{n}");
    assert_eq!(n["dimensions"].as_array().unwrap().iter().map(|d| d["dimension"].as_str().unwrap()).collect::<Vec<_>>(), ["a11y", "layout", "copy", "speed"]);
    assert_eq!((n["fix"][0]["item"].as_str(), n["fix"][0]["score"].as_f64(), n["fix"][0]["gap"].as_f64()), (Some("checkout"), Some(4.0), Some(3.0)));
    assert_eq!(ok(&root, &["gap"])["items"].as_array().unwrap().len(), 3);

    // the re-score after the fix: a11y 4 -> 8, layout 6 -> 8; nothing else moved
    let mut better = ROUND1.to_vec();
    better[2] = ("checkout", "a11y", "8");
    better[0] = ("checkout", "layout", "8");
    let r2 = f.score(2, "jury-a", &better);
    let (g, code) = run(&root, &["gate", "--base", &r1, "--head", &r2]);
    assert_eq!((code, g["data"]["exit"].as_i64(), g["data"]["would_fail"].as_bool()), (0, Some(0), Some(false)), "{g}");
    // now the lowest dimension is copy (mean 7 at target 7 but profile is under it)
    assert_eq!(ok(&root, &["next"])["items"][0]["dimension"], "copy");

    let idx = ok(&root, &["index"]);
    let rows = idx["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0]["round"].as_u64(), rows[0]["below_target"].as_u64(), rows[0]["change"].is_null()), (Some(1), Some(3), true));
    assert_eq!((rows[1]["round"].as_u64(), rows[1]["below_target"].as_u64()), (Some(2), Some(1)));
    assert!(rows[1]["change"].as_f64().unwrap() > 0.0);
    let md = String::from_utf8(sg(&root).args(["index", "--markdown"]).output().unwrap().stdout).unwrap();
    assert!(md.starts_with("| rubric | repo | date | round |") && md.lines().count() == 4, "{md}");
    assert_eq!(ok(&root, &["check"])["runs"], 2);
    assert_eq!(ok(&root, &["trend", "--dimension", "a11y"])["items"][0]["change"].as_f64(), Some(4.0));
}

#[test]
fn the_gate_refuses_a_drop_a_skipped_cell_and_a_loosened_rubric_with_its_own_exit_code() {
    let f = fx();
    let root = f.root();
    let r1 = f.score(1, "jury-a", ROUND1);
    // copy on checkout falls from 9 to 5: it met its target (7) and no longer does
    let mut worse = ROUND1.to_vec();
    worse[1] = ("checkout", "copy", "5");
    let r2 = f.score(2, "jury-a", &worse);
    let (g, code) = run(&root, &["gate", "--base", &r1, "--head", &r2]);
    assert_eq!(code, 10, "{g}");
    assert!(g["ok"] == true && g["data"]["would_fail"] == true);
    let codes: Vec<i64> = g["data"]["reasons"].as_array().unwrap().iter().map(|r| r["code"].as_i64().unwrap()).collect();
    assert_eq!(codes, [10, 11], "{g}");
    // advisory reports the same and exits 0
    assert_eq!(run(&root, &["gate", "--base", &r1, "--head", &r2, "--advisory"]).1, 0);

    // the weak cells are left out of the next round: coverage, not a pass
    let skipped: Vec<_> = ROUND1.iter().copied().filter(|r| r.1 != "a11y" && r.1 != "copy").collect();
    let r3 = f.score(3, "jury-a", &skipped);
    assert_eq!(run(&root, &["gate", "--base", &r1, "--head", &r3]).1, 12);

    // a rubric saved under a new name with a lower target cannot bless the same scores
    let text = std::fs::read_to_string(repo_root().join("fixtures/reviews/rubric.md")).unwrap().replace("rubric: shop-review", "rubric: shop-review-v2").replace("target: 7", "target: 3");
    let v2 = f.tmp.path().join("rubric-v2.md");
    std::fs::write(&v2, text).unwrap();
    ok(&root, &["rubric", "add", v2.to_str().unwrap(), "--by", "tester"]);
    let file = f.tmp.path().join("v2.csv");
    std::fs::write(&file, format!("screen,dimension,score,evidence,sha\ncheckout,layout,6,\"render.py:2\",{0}\ncheckout,copy,5,\"render.py:2\",{0}\ncheckout,a11y,4,\"render.py:2\",{0}\ncheckout,speed,7,\"render.py:2\",{0}\nprofile,layout,8,\"render.py:2\",{0}\nprofile,copy,5,\"render.py:2\",{0}\nprofile,speed,7,\"render.py:2\",{0}\n", f.sha)).unwrap();
    let v = ok(&root, &["score", file.to_str().unwrap(), "--rubric", "shop-review-v2", "--repo", "shop", "--by", "tester", "--juror", "jury-a", "--date", "2026-12-12"]);
    let r4 = v["runs"][0]["id"].as_str().unwrap().to_string();
    let (g, code) = run(&root, &["gate", "--base", &r1, "--head", &r4]);
    assert_eq!(code, 13, "{g}");
    assert!(g["data"]["loosenings"].as_array().unwrap().iter().any(|l| l["what"] == "target-lowered"));

    // an unknown run is an error envelope, exit 1
    let (e, code) = run(&root, &["gate", "--base", &r1, "--head", "shop-review/shop/nope"]);
    assert_eq!((code, e["ok"].as_bool(), e["error"]["code"].as_str()), (1, Some(false), Some("not_found")));
}

#[test]
fn personal_data_never_reaches_a_run_file_or_an_export() {
    let f = fx();
    let root = f.root();
    let csv = f.tmp.path().join("pii.csv");
    std::fs::write(&csv, format!("screen,dimension,score,evidence,sha\ncheckout,layout,6,\"ask jane.roe@example.com, render.py:2\",{0}\ncheckout,copy,9,\"render.py:2\",{0}\n", f.sha)).unwrap();
    let args = ["score", csv.to_str().unwrap(), "--rubric", "shop-review", "--repo", "shop", "--by", "tester", "--juror", "jury-a", "--date", "2026-12-08"];
    let (e, code) = run(&root, &args);
    assert_eq!((code, e["error"]["code"].as_str()), (1, Some("check_failed")), "{e}");
    assert_eq!(e["error"]["data"]["fields"][0]["field"], "checkout/layout note", "{e}");
    assert!(!e.to_string().contains("jane.roe"), "a refusal never repeats the value: {e}");
    assert!(!root.join("reviews/runs").exists(), "nothing was written");
    let mut red = args.to_vec();
    red.push("--redact");
    let v = ok(&root, &red);
    assert_eq!(v["redaction"]["removed"]["email"], 1, "{v}");
    let id = v["runs"][0]["id"].as_str().unwrap();
    let file = root.join("reviews/runs").join(format!("{id}.json"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("jane.roe") && text.contains("[email:"), "{text}");
    // the evidence reference in the same note still resolved
    assert_eq!(ok(&root, &["show", id])["cells"].as_array().unwrap().iter().find(|c| c["dimension"] == "layout").unwrap()["evidence"], "cited");
    // a run file that holds personal data (written before the scan existed) refuses the whole export
    let out = f.tmp.path().join("out");
    assert_eq!(ok(&root, &["export", "csv", "--out", out.to_str().unwrap()])["runs"], 1);
    std::fs::write(&file, text.replacen("[email:", "jane.roe@example.com [email:", 1)).unwrap();
    let out2 = f.tmp.path().join("out2");
    let (e, code) = run(&root, &["export", "csv", "--out", out2.to_str().unwrap()]);
    assert_eq!((code, e["error"]["code"].as_str()), (1, Some("check_failed")), "{e}");
    assert!(!out2.exists(), "nothing was exported");
}

#[test]
fn the_example_rules_of_scoregraph_v0_pass_their_self_test_and_a_hollow_rule_is_refused() {
    let ex = repo_root().join("fixtures/score/example");
    let tmp = tempfile::tempdir().unwrap();
    let v = ok(tmp.path(), &["rules", "selftest", "--rules", ex.to_str().unwrap()]);
    assert_eq!(v["rules"], 7, "{v}");
    assert!(v["items"].as_array().unwrap().iter().all(|t| t["ok"] == true && t["red"] == "fail" && t["green"] == "pass"));

    // the same rules with one check hollowed out to always pass: the self-test goes red
    let broken = tmp.path().join("broken");
    copy_tree(&ex, &broken);
    let p = broken.join("rules/ui.target.min-size.json");
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains("\"value\": 44"));
    std::fs::write(&p, text.replace("\"value\": 44", "\"value\": 0")).unwrap();
    let (e, code) = run(tmp.path(), &["rules", "selftest", "--rules", broken.to_str().unwrap()]);
    assert_eq!((code, e["error"]["code"].as_str()), (1, Some("check_failed")), "{e}");
    assert!(e["error"]["message"].as_str().unwrap().contains("ui.target.min-size@1 (red fixture gave pass, green gave pass)"));

    // facts over the rules: 30 px fails the blocking tap-target rule (exit 10); 48 px passes it. The advisory header rule
    // (`exists`) fails on both fact sets and never blocks; the other five have no fact here and are unmeasured, not passed
    let facts = tmp.path().join("facts.json");
    std::fs::write(&facts, r#"{"facts": {"target": {"min_px": 30}}}"#).unwrap();
    let (v, code) = run(tmp.path(), &["rules", "eval", "--rules", ex.to_str().unwrap(), "--facts", facts.to_str().unwrap()]);
    assert_eq!((code, v["data"]["fail"].as_u64(), v["data"]["would_fail"].as_bool()), (10, Some(2), Some(true)), "{v}");
    std::fs::write(&facts, r#"{"facts": {"target": {"min_px": 48}}}"#).unwrap();
    let (v, code) = run(tmp.path(), &["rules", "eval", "--rules", ex.to_str().unwrap(), "--facts", facts.to_str().unwrap()]);
    assert_eq!((code, v["data"]["pass"].as_u64(), v["data"]["fail"].as_u64(), v["data"]["unmeasured"].as_u64()), (0, Some(1), Some(1), Some(5)), "{v}");
}

#[test]
fn the_generated_command_reference_is_current() {
    let out = String::from_utf8(Command::new(env!("CARGO_BIN_EXE_scoregraph")).args(["commands", "--markdown"]).output().unwrap().stdout).unwrap().replace("\r\n", "\n");
    let page = repo_root().join("docs/scoregraph-commands.md");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&page, &out).unwrap();
    }
    let on_disk = std::fs::read_to_string(&page).unwrap_or_default().replace("\r\n", "\n");
    assert!(on_disk == out, "docs/scoregraph-commands.md is stale: run `scoregraph commands --markdown > docs/scoregraph-commands.md`");
    for verb in ["repo add", "rubric add", "score", "findings", "next", "gate", "rules selftest", "index"] {
        assert!(out.contains(&format!("## `scoregraph {verb}`")), "{verb}");
    }
}
