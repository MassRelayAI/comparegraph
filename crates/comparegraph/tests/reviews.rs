//! Scored reviews, slice 1 (CG-REV-1): rubric add, CSV import, runs, show, gap. Synthetic fixtures only (fixtures/reviews/).
//! Goldens: UPDATE_GOLDEN=1 regenerates tests/golden/reviews/*.json - READ THE DIFF; the hand assertions below pin the numbers
//! so a golden can never bless a wrong answer.
mod common;
use common::*;
use comparegraph::domain::review as rv;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

struct Fx {
    ws: Ws,
    work: tempfile::TempDir,
    sha: String,
    csv: PathBuf,
}
impl Fx {
    fn root(&self) -> &Path {
        self.ws.root()
    }
    fn csv(&self) -> String {
        self.csv.to_string_lossy().into_owned()
    }
    fn import(&self, extra: &[&str]) -> Value {
        let c = self.csv();
        let mut a = shop_import(&c);
        a.extend_from_slice(extra);
        run(self.root(), &a)
    }
}
/// A workspace with the synthetic `shop` clone registered and the rubric added; the CSV is written but not imported.
fn fx() -> Fx {
    let ws = Ws::new();
    let (_dir, sha) = add_shop(&ws);
    ok(
        ws.root(),
        &[
            "reviews",
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "tester",
        ],
    );
    let work = tempfile::tempdir().unwrap();
    let csv = shop_csv(work.path(), &sha);
    Fx { ws, work, sha, csv }
}
const RUN: &str = "shop-review/shop/2026-12-08-r1-jury-a";

fn golden(name: &str, root: &Path, args: &[&str]) -> Value {
    let o = cc(root).args(args).output().unwrap();
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stdout)
    );
    let text = String::from_utf8(o.stdout).unwrap();
    let again = String::from_utf8(cc(root).args(args).output().unwrap().stdout).unwrap();
    assert_eq!(
        text, again,
        "determinism: {args:?} must print byte-identical output twice"
    );
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/reviews")
        .join(format!("{name}.json"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &text).unwrap();
    }
    let want =
        std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("missing golden {}", p.display()));
    assert_eq!(text, want.replace("\r\n", "\n"), "golden {name}");
    serde_json::from_str(&text).unwrap()
}
fn action_log(root: &Path) -> String {
    std::fs::read_to_string(root.join(".comparegraph/actions.jsonl"))
        .or_else(|_| std::fs::read_to_string(comparegraph::application::governance::log_path(root)))
        .unwrap_or_default()
}
fn tree_files(dir: &Path) -> BTreeSet<String> {
    fn walk(d: &Path, base: &Path, out: &mut BTreeSet<String>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), base, out);
                } else {
                    out.insert(
                        e.path()
                            .strip_prefix(base)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
    }
    let mut s = BTreeSet::new();
    walk(dir, dir, &mut s);
    s
}

// ------------------------------------------------------------------ pure parts

#[test]
fn references_in_prose_are_found_and_the_rest_is_left_in_the_note() {
    let known: BTreeSet<String> = ["baseline".to_string()].into();
    let r = rv::extract_refs("rank job_matching.rs:312; top-3 jobs.rs:1568 (see jobs.rs:1464-1474) baseline:1414 and :473, 4/40 0.20 S1-N2 e.g.", &known);
    let t: Vec<String> = r.iter().map(|x| x.text()).collect();
    assert_eq!(
        t,
        [
            "job_matching.rs:312",
            "jobs.rs:1568",
            "jobs.rs:1464-1474",
            "baseline:1414"
        ]
    );
}

#[test]
fn a_bare_file_name_in_prose_stays_in_the_note() {
    let known: BTreeSet<String> = ["baseline".to_string()].into();
    let none = rv::extract_refs("fine in jobs.rs and decision.json, see Cargo.toml", &known);
    assert!(none.is_empty(), "{none:?}");
    let some = rv::extract_refs("jobs.rs:3 and src/a/b.rs and baseline:9", &known);
    let t: Vec<String> = some.iter().map(|x| x.text()).collect();
    assert_eq!(t, ["jobs.rs:3", "src/a/b.rs", "baseline:9"]);
    // the strict forms and the other kinds parse
    for ok in ["test:src/a.rs::it_works", "commit:abc1234", "ui:shop/cart/empty/mobile-guest", "screen:react:Cart", "attach:shot.png"] {
        assert_eq!(rv::parse_ref(ok).unwrap().text(), ok);
    }
}

#[test]
fn strict_references_refuse_what_they_cannot_read() {
    assert_eq!(rv::parse_ref("a/b.rs:3-5").unwrap().lines, Some((3, 5)));
    assert_eq!(rv::parse_ref("a/b.rs").unwrap().lines, None);
    for bad in [
        "a/b.rs:0",
        "a/b.rs:5-3",
        "/etc/passwd",
        "../x.rs",
        "a b.rs",
        "test:x",
        "commit:zz",
        "blob:abc",
        "ui:a/b",
        "C:\\x.rs",
        "",
    ] {
        assert!(rv::parse_ref(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_rubric_parser_reads_the_fixture_and_refuses_a_bad_target() {
    let text = std::fs::read_to_string(shop_rubric())
        .unwrap()
        .replace("\r\n", "\n");
    let r = rv::parse_rubric(&text).unwrap();
    assert_eq!(
        (r.dimensions.len(), r.target, r.aggregate_mean),
        (4, 7.0, true)
    );
    assert_eq!(r.target_of("layout"), 8.0);
    assert_eq!(r.target_of("copy"), 7.0);
    assert!(
        r.applies("a11y", "checkout")
            && !r.applies("a11y", "profile")
            && r.applies("speed", "profile")
    );
    assert!(rv::parse_rubric(&text.replace("target: 7", "target: 11")).is_err());
    assert!(
        rv::parse_rubric(&text.replace("kind: ui", "kind: ui\nweight: 3"))
            .unwrap_err()
            .contains("unknown front matter key")
    );
    assert!(rv::parse_rubric(&text.replace("| copy |", "| layout |"))
        .unwrap_err()
        .contains("twice"));
}

// ------------------------------------------------------------------ rubrics

#[test]
fn a_rubric_is_snapshotted_pinned_logged_and_never_changed_in_place() {
    let f = fx();
    let v = ok(f.root(), &["reviews", "rubrics"]);
    assert_eq!(v["verb"], "reviews-rubrics");
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "shop-review");
    assert_eq!(items[0]["dimensions"].as_array().unwrap().len(), 4);
    assert_eq!(items[0]["dimensions"][0]["target"], 8);
    assert!(f.root().join("reviews/rubrics/shop-review.md").is_file());
    assert!(f.ws.count("SELECT COUNT(*) FROM meta WHERE key='review-rubric:shop-review'") == 1);
    assert!(action_log(f.root()).contains("reviews-rubric-add"));
    // the same bytes again: a no-op, no second log line
    let before = action_log(f.root());
    let again = ok(
        f.root(),
        &[
            "reviews",
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "tester",
        ],
    );
    assert_eq!(again["data"]["status"], "unchanged");
    assert_eq!(action_log(f.root()), before);
    // other bytes under the same name: refused
    let changed = f.work.path().join("changed.md");
    std::fs::write(
        &changed,
        std::fs::read_to_string(shop_rubric())
            .unwrap()
            .replace("target: 7", "target: 6"),
    )
    .unwrap();
    let e = err(
        f.root(),
        &[
            "reviews",
            "rubric",
            "add",
            changed.to_str().unwrap(),
            "--by",
            "tester",
        ],
        "invalid_arguments",
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("never changed in place"),
        "{e}"
    );
    // --by is required
    assert!(!cc(f.root())
        .args(["reviews", "rubric", "add", shop_rubric().to_str().unwrap()])
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn a_rubric_dry_run_writes_nothing_and_needs_no_store() {
    let empty = tempfile::tempdir().unwrap();
    let v = ok(
        empty.path(),
        &[
            "reviews",
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "t",
            "--dry-run",
        ],
    );
    assert_eq!(
        (v["data"]["dry_run"].clone(), v["data"]["status"].clone()),
        (true.into(), "new".into())
    );
    assert!(
        tree_files(empty.path()).is_empty(),
        "{:?}",
        tree_files(empty.path())
    );
}

// ------------------------------------------------------------------ import, runs, show, gap

#[test]
fn import_records_one_run_with_its_pin_and_log_line_and_the_numbers_hold() {
    let f = fx();
    let v = f.import(&[]);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["verb"], "reviews-import");
    assert_eq!(v["evidence"]["confidence"], "inferred");
    assert!(
        v["evidence"]["limitations"]
            .to_string()
            .contains("juror_scores"),
        "{v}"
    );
    let run_v = &v["data"]["runs"][0];
    assert_eq!(
        (
            run_v["id"].as_str().unwrap(),
            run_v["status"].as_str().unwrap()
        ),
        (RUN, "new")
    );
    assert_eq!(
        (
            run_v["cells"].clone(),
            run_v["scored"].clone(),
            run_v["na"].clone(),
            run_v["missing"].clone()
        ),
        (8.into(), 5.into(), 2.into(), 1.into())
    );
    assert_eq!(run_v["incomplete"], true);
    // the references: 5 resolved, 1 unresolved (a line past the end), 1 ambiguous (util.py is in two folders)
    let r = &v["data"]["refs"];
    assert_eq!(
        (
            r["total"].clone(),
            r["resolved"].clone(),
            r["unresolved"].clone(),
            r["ambiguous"].clone()
        ),
        (7.into(), 5.into(), 1.into(), 1.into()),
        "{r}"
    );
    // files, pin and log
    let file = f.root().join(format!("reviews/runs/{RUN}.json"));
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(
        f.ws.count(&format!(
            "SELECT COUNT(*) FROM meta WHERE key='review:{RUN}'"
        )),
        1
    );
    let pin: String =
        f.ws.conn()
            .query_row(
                "SELECT value FROM meta WHERE key=?1",
                [format!("review:{RUN}")],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(pin, comparegraph::domain::actionlog::sha256_hex(&bytes));
    assert!(action_log(f.root()).contains("reviews-import") && action_log(f.root()).contains(RUN));
    assert!(f.root().join("reviews/runs/shop-review/shop").is_dir());
    // the commit in the run is the full sha
    let run: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(run["sha"], f.sha.as_str());
    assert_eq!(run["rubric"]["name"], "shop-review");
    // the same CSV again: unchanged, no second log line
    let lines = action_log(f.root()).lines().count();
    let again = f.import(&[]);
    assert_eq!(again["data"]["runs"][0]["status"], "unchanged", "{again}");
    assert_eq!(action_log(f.root()).lines().count(), lines);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn references_resolve_by_path_evidence_base_alias_and_unique_basename_and_say_which() {
    let f = fx();
    let v = f.import(&["--evidence-base", "src/ui"]);
    assert_eq!(v["ok"], true, "{v}");
    let run: Value = serde_json::from_slice(
        &std::fs::read(f.root().join(format!("reviews/runs/{RUN}.json"))).unwrap(),
    )
    .unwrap();
    let find = |item: &str, dim: &str, r: &str| -> Value {
        let c = run["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["item"] == item && c["dimension"] == dim)
            .unwrap();
        c["refs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["ref"] == r)
            .unwrap_or_else(|| panic!("{item}/{dim} {r}: {c}"))
            .clone()
    };
    assert_eq!(
        find("checkout", "layout", "render.py:2")["resolved_by"],
        "evidence_base"
    );
    assert_eq!(
        find("checkout", "layout", "render.py:2")["path"],
        "src/ui/render.py"
    );
    assert_eq!(
        find("checkout", "layout", "checkout.py:3-5")["resolved_by"],
        "unique_basename"
    );
    assert_eq!(
        find("checkout", "layout", "baseline:1")["resolved_by"],
        "alias"
    );
    assert_eq!(
        find("checkout", "layout", "baseline:1")["path"],
        "src/cart/checkout.py"
    );
    assert_eq!(
        find("checkout", "a11y", "docs/notes.md")["resolved_by"],
        "exact"
    );
    // a span hash is recorded for a line reference, a blob id for a path
    assert_eq!(
        find("checkout", "layout", "checkout.py:3-5")["span_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    assert_eq!(
        find("checkout", "a11y", "docs/notes.md")["blob"]
            .as_str()
            .unwrap()
            .len(),
        40
    );
}

#[test]
fn an_ambiguous_basename_is_unresolved_with_its_candidates_and_never_guessed() {
    let f = fx();
    f.import(&[]);
    let v = ok(f.root(), &["reviews", "show", RUN]);
    let cell = v["data"]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["item"] == "checkout" && c["dimension"] == "a11y")
        .unwrap();
    let r = cell["refs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["ref"] == "util.py:2")
        .unwrap();
    assert_eq!(r["state"], "unresolved");
    assert_eq!(r["reason"], "ambiguous_basename");
    assert_eq!(
        r["candidates"],
        serde_json::json!(["src/billing/util.py", "src/cart/util.py"])
    );
    assert!(
        r.get("path").is_none() && r.get("span_sha256").is_none(),
        "{r}"
    );
    // the other reference of the cell still resolved, so the cell is cited; a cell with only the bad one would be unresolved
    assert_eq!(cell["evidence"], "cited");
    // a line past the end is unresolved too, and says how long the file is
    let copy = v["data"]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["item"] == "profile" && c["dimension"] == "copy")
        .unwrap();
    assert_eq!(copy["evidence"], "unresolved");
    assert!(
        copy["refs"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("the file has 10 lines"),
        "{copy}"
    );
}

#[test]
fn gap_lists_the_cells_below_target_largest_first_with_counts() {
    let f = fx();
    f.import(&[]);
    let v = golden(
        "gap",
        f.root(),
        &["reviews", "gap", "--rubric", "shop-review"],
    );
    assert_eq!(v["verb"], "reviews-gap");
    assert_eq!(v["evidence"]["confidence"], "inferred");
    let rows: Vec<(String, String, i64)> = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["item"].as_str().unwrap().into(),
                r["dimension"].as_str().unwrap().into(),
                r["gap"].as_i64().unwrap(),
            )
        })
        .collect();
    // a11y 4 of 7 (gap 3) first, then the two gaps of 2 by item: checkout layout 6 of 8, profile copy 5 of 7
    assert_eq!(
        rows,
        [
            ("checkout".into(), "a11y".into(), 3),
            ("checkout".into(), "layout".into(), 2),
            ("profile".into(), "copy".into(), 2)
        ]
    );
    let s = &v["data"]["summary"];
    assert_eq!(
        (
            s["cells"].clone(),
            s["scored"].clone(),
            s["na"].clone(),
            s["missing"].clone(),
            s["below_target"].clone(),
            s["met"].clone()
        ),
        (8.into(), 5.into(), 2.into(), 1.into(), 3.into(), 2.into())
    );
    assert_eq!(
        s["refs"],
        serde_json::json!({"total": 7, "resolved": 5, "unresolved": 1, "ambiguous": 1})
    );
    assert_eq!(
        v["data"]["missing"],
        serde_json::json!([{"run": RUN, "item": "checkout", "dimension": "speed"}])
    );
    // the rubric says aggregate: mean, so each item carries one: checkout (6+9+4)/3, profile (8+5)/2
    let by: Vec<(String, f64)> = v["data"]["by_item"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["item"].as_str().unwrap().into(),
                r["mean"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(by, [("checkout".into(), 6.3333), ("profile".into(), 6.5)]);
    // --item narrows
    let one = ok(
        f.root(),
        &[
            "reviews",
            "gap",
            "--rubric",
            "shop-review",
            "--item",
            "profile",
        ],
    );
    assert_eq!(one["data"]["items"].as_array().unwrap().len(), 1);
    // the gap list is read-only: no new log line
    let before = action_log(f.root());
    ok(f.root(), &["reviews", "gap"]);
    assert_eq!(action_log(f.root()), before);
}

#[test]
fn runs_and_show_have_goldens() {
    let f = fx();
    f.import(&[]);
    let v = golden("runs", f.root(), &["reviews", "runs"]);
    let it = &v["data"]["items"][0];
    assert_eq!(
        (
            it["id"].as_str().unwrap(),
            it["juror"].as_str().unwrap(),
            it["below_target"].clone(),
            it["incomplete"].clone()
        ),
        (RUN, "jury-a", 3.into(), true.into())
    );
    let s = golden("show", f.root(), &["reviews", "show", RUN]);
    assert_eq!(s["data"]["pin"], "match");
    assert_eq!(
        s["data"]["summary"]["evidence"],
        serde_json::json!({"cited": 3, "uncited": 4, "unresolved": 1})
    );
    // a run that is not there names the ones that are
    let e = err(
        f.root(),
        &["reviews", "show", "shop-review/shop/none"],
        "not_found",
    );
    assert_eq!(e["error"]["data"]["candidates"][0], RUN);
}

#[test]
fn a_run_edited_after_import_shows_a_pin_mismatch() {
    let f = fx();
    f.import(&[]);
    let p = f.root().join(format!("reviews/runs/{RUN}.json"));
    let t = std::fs::read_to_string(&p)
        .unwrap()
        .replace("\"score\": 6,", "\"score\": 8,");
    std::fs::write(&p, t).unwrap();
    let v = ok(f.root(), &["reviews", "show", RUN]);
    assert_eq!(v["data"]["pin"], "mismatch");
    assert!(
        v["evidence"]["limitations"]
            .to_string()
            .contains("pin_mismatch"),
        "{v}"
    );
}

// ------------------------------------------------------------------ the firewall

fn export_csv(root: &Path, out: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    ok(root, &["export", "csv", "--out", out.to_str().unwrap()]);
    tree_files(out)
        .into_iter()
        .map(|n| (n.clone(), std::fs::read(out.join(&n)).unwrap()))
        .collect()
}

#[test]
fn reviews_never_touch_claims_matrix_or_the_csv_export() {
    let ws = Ws::new();
    let (_d, sha) = add_shop(&ws);
    let work = tempfile::tempdir().unwrap();
    let csv = shop_csv(work.path(), &sha);
    let snap = |tag: &str| {
        let claims = cc(ws.root()).args(["claims"]).output().unwrap().stdout;
        let history = cc(ws.root())
            .args(["claims", "--history"])
            .output()
            .unwrap()
            .stdout;
        let matrix = cc(ws.root())
            .args(["matrix", "fam"])
            .output()
            .unwrap()
            .stdout;
        let out = work.path().join(format!("csv-{tag}"));
        let files = export_csv(ws.root(), &out);
        let rows: Vec<i64> = [
            "claim", "location", "decision", "node", "edge", "repo", "run",
        ]
        .iter()
        .map(|t| ws.count(&format!("SELECT COUNT(*) FROM {t}")))
        .collect();
        (claims, history, matrix, files, rows)
    };
    let before = snap("before");
    assert!(!before.0.is_empty() && !before.2.is_empty() && !before.3.is_empty());
    ok(
        ws.root(),
        &[
            "reviews",
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "tester",
        ],
    );
    let c = csv.to_string_lossy().into_owned();
    let imp = run(ws.root(), &shop_import(&c));
    assert_eq!(imp["ok"], true, "{imp}");
    ok(ws.root(), &["reviews", "gap"]);
    let after = snap("after");
    assert_eq!(before.0, after.0, "claims changed");
    assert_eq!(before.1, after.1, "claims --history changed");
    assert_eq!(before.2, after.2, "matrix changed");
    assert_eq!(before.3, after.3, "export csv changed");
    assert_eq!(
        before.4, after.4,
        "a table that reviews must not write changed"
    );
}

// ------------------------------------------------------------------ refusals

fn nothing_written(f: &Fx, f_before: &(Vec<u8>, Vec<u8>, String, BTreeSet<String>)) {
    assert_eq!(&f.ws.store_bytes().0, &f_before.0, "the store file changed");
    assert_eq!(&f.ws.store_bytes().1, &f_before.1, "the store WAL changed");
    assert_eq!(action_log(f.root()), f_before.2, "the action log changed");
    assert_eq!(
        &tree_files(&f.root().join("reviews")),
        &f_before.3,
        "files appeared or went under reviews/"
    );
}
fn state(f: &Fx) -> (Vec<u8>, Vec<u8>, String, BTreeSet<String>) {
    let (a, b) = f.ws.store_bytes();
    (
        a,
        b,
        action_log(f.root()),
        tree_files(&f.root().join("reviews")),
    )
}
fn rewrite_csv(f: &Fx, from: &str, to: &str) {
    let t = std::fs::read_to_string(&f.csv).unwrap();
    assert!(t.contains(from), "{from}");
    std::fs::write(&f.csv, t.replace(from, to)).unwrap();
}

#[test]
fn an_unknown_dimension_is_refused_with_the_rubric_dimensions_and_writes_nothing() {
    let f = fx();
    rewrite_csv(&f, "checkout,copy,9", "checkout,colour,9");
    let before = state(&f);
    let e = f.import(&[]);
    assert_eq!(
        (e["ok"].clone(), e["error"]["code"].clone()),
        (false.into(), "invalid_arguments".into()),
        "{e}"
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown dimension `colour`"),
        "{e}"
    );
    assert_eq!(
        e["error"]["data"]["candidates"],
        serde_json::json!(["layout", "copy", "a11y", "speed"])
    );
    nothing_written(&f, &before);
}

#[test]
fn an_off_scale_score_is_refused_and_writes_nothing() {
    for bad in ["11", "0", "-3"] {
        let f = fx();
        rewrite_csv(&f, "checkout,copy,9", &format!("checkout,copy,{bad}"));
        let before = state(&f);
        let e = f.import(&[]);
        assert_eq!(e["error"]["code"], "invalid_arguments", "{bad}: {e}");
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("off the scale 1..10"),
            "{e}"
        );
        nothing_written(&f, &before);
    }
}

#[test]
fn a_score_on_a_dimension_that_does_not_apply_and_a_na_without_a_reason_are_refused() {
    let f = fx();
    rewrite_csv(&f, "profile,a11y,,\"N/A\"", "profile,a11y,5,\"fine\"");
    let e = f.import(&[]);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("does not apply"),
        "{e}"
    );
    let g = fx();
    rewrite_csv(&g, "profile,speed,na,\"not measured\"", "profile,speed,na,");
    let e = g.import(&[]);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("needs its reason"),
        "{e}"
    );
}

#[test]
fn rows_at_two_commits_are_refused_as_a_mixed_sha() {
    let f = fx();
    // a second commit in the clone, then one row that names it
    let dir = f.ws.base.path().join("shop");
    std::fs::write(dir.join("docs/notes.md"), "# Notes\n\nChanged.\n").unwrap();
    let second = commit_fixed(&dir, "second");
    assert_ne!(second, f.sha);
    rewrite_csv(
        &f,
        &format!("profile,layout,8,\"fine render.py\",{}", f.sha),
        &format!("profile,layout,8,\"fine render.py\",{second}"),
    );
    let before = state(&f);
    let e = f.import(&[]);
    assert_eq!(e["error"]["code"], "invalid_arguments", "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("2 different commits"),
        "{e}"
    );
    assert_eq!(e["error"]["data"]["commits"].as_array().unwrap().len(), 2);
    nothing_written(&f, &before);
    // a short and a full name of the same commit are one commit, not a mix
    rewrite_csv(
        &f,
        &format!("checkout,copy,9,\"clear labels render.py:4\",{}", f.sha),
        &format!(
            "checkout,copy,9,\"clear labels render.py:4\",{}",
            &f.sha[..10]
        ),
    );
    rewrite_csv(&f, &format!(",{second}\n"), &format!(",{}\n", f.sha));
    assert_eq!(f.import(&[])["ok"], true);
}

#[test]
fn a_commit_the_clone_does_not_hold_is_refused() {
    let f = fx();
    let e = f.import(&["--sha", "0123456789abcdef0123456789abcdef01234567"]);
    assert_eq!(e["error"]["code"], "clone_unavailable", "{e}");
}

#[test]
fn a_reimport_with_changed_bytes_is_refused_and_the_recorded_run_stays() {
    let f = fx();
    f.import(&[]);
    let file = f.root().join(format!("reviews/runs/{RUN}.json"));
    let recorded = std::fs::read(&file).unwrap();
    let before = state(&f);
    rewrite_csv(&f, "checkout,layout,6", "checkout,layout,9");
    let e = f.import(&[]);
    assert_eq!(
        (e["ok"].clone(), e["error"]["code"].clone()),
        (false.into(), "invalid_arguments".into()),
        "{e}"
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already exists with different content"),
        "{e}"
    );
    assert!(
        e["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--round 2 --supersedes"),
        "{e}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), recorded);
    nothing_written(&f, &before);
    // the correction is a new run that names the one it replaces
    let c = f.import(&["--round", "2", "--supersedes", RUN]);
    assert_eq!(c["ok"], true, "{c}");
    let runs = ok(f.root(), &["reviews", "runs"]);
    let items = runs["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0]["superseded_by"],
        "shop-review/shop/2026-12-08-r2-jury-a"
    );
    // gap reads the newest only: checkout layout 9 is met now
    let g = ok(f.root(), &["reviews", "gap"]);
    assert!(
        g["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| !(r["item"] == "checkout" && r["dimension"] == "layout")),
        "{g}"
    );
    assert_eq!(
        g["data"]["runs"],
        serde_json::json!(["shop-review/shop/2026-12-08-r2-jury-a"])
    );
    // a superseded run that does not exist is refused
    let e = f.import(&["--round", "3", "--supersedes", "shop-review/shop/none"]);
    assert_eq!(e["error"]["code"], "invalid_arguments", "{e}");
}

#[test]
fn a_dry_run_resolves_everything_and_writes_nothing() {
    let f = fx();
    let before = state(&f);
    let v = f.import(&["--dry-run"]);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["data"]["dry_run"], true);
    assert_eq!(v["data"]["runs"][0]["status"], "new");
    assert_eq!(v["data"]["refs"]["resolved"], 5);
    assert_eq!(
        v["data"]["runs"][0]["unresolved"].as_array().unwrap().len(),
        2
    );
    nothing_written(&f, &before);
    assert!(!f.root().join("reviews/runs").exists());
    assert_eq!(
        f.ws.count("SELECT COUNT(*) FROM meta WHERE key LIKE 'review:%'"),
        0
    );
    // a dry run refuses what the real one refuses
    rewrite_csv(&f, "checkout,copy,9", "checkout,colour,9");
    assert_eq!(
        f.import(&["--dry-run"])["error"]["code"],
        "invalid_arguments"
    );
}

#[test]
fn a_quoted_newline_and_a_short_row_are_refused_with_the_row() {
    let f = fx();
    rewrite_csv(
        &f,
        "\"clear labels render.py:4\"",
        "\"clear labels\nrender.py:4\"",
    );
    let e = f.import(&[]);
    assert_eq!(e["error"]["code"], "invalid_arguments", "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("row 3"),
        "{e}"
    );
    let g = fx();
    rewrite_csv(
        &g,
        &format!("checkout,speed,,\"\",{}", g.sha),
        "checkout,speed",
    );
    assert!(g.import(&[])["error"]["message"]
        .as_str()
        .unwrap()
        .contains("expected 5 fields, found 2"));
}

#[test]
fn several_jurors_in_one_csv_become_several_runs_and_an_item_column_works_as_well_as_the_noun() {
    let f = fx();
    let t = std::fs::read_to_string(&f.csv).unwrap();
    let mut lines: Vec<String> = t.lines().map(String::from).collect();
    lines[0] = "item,dimension,score,evidence,sha,juror".into();
    for (i, l) in lines.iter_mut().enumerate().skip(1) {
        l.push_str(if i <= 4 { ",ann" } else { ",bob" });
    }
    std::fs::write(&f.csv, lines.join("\n") + "\n").unwrap();
    let v = f.import(&[]);
    assert_eq!(v["ok"], true, "{v}");
    let ids: Vec<&str> = v["data"]["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "shop-review/shop/2026-12-08-r1-ann",
            "shop-review/shop/2026-12-08-r1-bob"
        ]
    );
    // each juror's run is complete for the items it scored: ann scored checkout (one blank is missing), bob profile
    let runs = ok(
        f.root(),
        &[
            "reviews",
            "runs",
            "--rubric",
            "shop-review",
            "--repo",
            "shop",
        ],
    );
    assert_eq!(runs["data"]["items"].as_array().unwrap().len(), 2);
}

#[test]
fn an_unknown_rubric_or_repo_names_what_exists() {
    let f = fx();
    let e = run(
        f.root(),
        &[
            "reviews",
            "import",
            &f.csv(),
            "--rubric",
            "nope",
            "--repo",
            "shop",
            "--by",
            "t",
            "--sha",
            &f.sha,
        ],
    );
    assert_eq!(e["error"]["code"], "not_found");
    assert_eq!(
        e["error"]["data"]["candidates"],
        serde_json::json!(["shop-review"])
    );
    let e = run(
        f.root(),
        &[
            "reviews",
            "import",
            &f.csv(),
            "--rubric",
            "shop-review",
            "--repo",
            "nope",
            "--by",
            "t",
            "--sha",
            &f.sha,
        ],
    );
    assert_eq!(e["error"]["code"], "not_found");
}

#[test]
fn the_reviews_root_flag_moves_the_folder() {
    let f = fx();
    let elsewhere = f.work.path().join("elsewhere");
    let er = elsewhere.to_str().unwrap();
    ok(
        f.root(),
        &[
            "reviews",
            "--reviews-root",
            er,
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "t",
        ],
    );
    let c = f.csv();
    let mut a = shop_import(&c);
    a.extend_from_slice(&["--reviews-root", er]);
    assert_eq!(run(f.root(), &a)["ok"], true);
    assert!(elsewhere.join(format!("runs/{RUN}.json")).is_file());
    let g = ok(f.root(), &["reviews", "gap", "--reviews-root", er]);
    assert_eq!(g["data"]["summary"]["below_target"], 3);
}
