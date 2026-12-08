//! Scored reviews, slices 2 to 4 (CG-REV-1): check and the other reference kinds, findings, trend, markdown import, the sidecar,
//! the gate and export. Synthetic fixtures only (fixtures/reviews/).
mod common;
use common::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

const RUN: &str = "shop-review/shop/2026-12-08-r1-jury-a";
const RUN2: &str = "shop-review/shop/2026-12-09-r2-jury-a";

struct Fx {
    ws: Ws,
    work: tempfile::TempDir,
    sha: String,
    shop: PathBuf,
    csv: PathBuf,
}
impl Fx {
    fn root(&self) -> &Path {
        self.ws.root()
    }
    fn p(&self, name: &str) -> String {
        self.work.path().join(name).to_string_lossy().into_owned()
    }
    fn import(&self, extra: &[&str]) -> Value {
        let c = self.csv.to_string_lossy().into_owned();
        let mut a = shop_import(&c);
        a.extend_from_slice(extra);
        run(self.root(), &a)
    }
}
fn fx() -> Fx {
    let ws = Ws::new();
    let (shop, sha) = add_shop(&ws);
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
    Fx {
        ws,
        work,
        sha,
        shop,
        csv,
    }
}
fn findings_csv(f: &Fx, status_of_f1: &str, name: &str) -> String {
    let t = format!(
        "id,item,dimension,severity,status,title,refs,commit\n\
         f1,checkout,layout,major,{status_of_f1},Grid breaks,checkout.py:3-5;test:src/cart/checkout.py::checkout;commit:{sha},{fix}\n\
         f2,checkout,a11y,minor,open,\"Names, missing\",src/billing/util.py:2,\n",
        sha = f.sha,
        fix = if status_of_f1 == "fixed" { f.sha.as_str() } else { "" }
    );
    let p = f.p(name);
    std::fs::write(&p, t).unwrap();
    p
}
/// Round 2: the layout cell raised from 6 to 8, one day later.
fn round2(f: &Fx, findings: &str) -> Value {
    let t = std::fs::read_to_string(&f.csv)
        .unwrap()
        .replace("checkout,layout,6,", "checkout,layout,8,");
    let p = f.p("scores2.csv");
    std::fs::write(&p, t).unwrap();
    let mut a = dated(shop_import(&p), "2026-12-09");
    a.extend(["--round", "2", "--findings", findings]);
    run(f.root(), &a)
}
/// The standard import arguments with the date replaced (the standard set already carries one).
fn dated<'a>(mut a: Vec<&'a str>, date: &'a str) -> Vec<&'a str> {
    let i = a.iter().position(|x| *x == "--date").unwrap();
    a[i + 1] = date;
    a
}
fn problems(v: &Value) -> Vec<String> {
    let d = if v["ok"] == true {
        &v["data"]
    } else {
        &v["error"]["data"]
    };
    d["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap().to_string())
        .collect()
}

// ------------------------------------------------------------------ slice 2: check and the other reference kinds

#[test]
fn check_is_clean_after_an_import_and_counts_what_it_read() {
    let f = fx();
    f.import(&[]);
    let v = ok(f.root(), &["reviews", "check"]);
    let d = &v["data"];
    assert_eq!(
        (
            d["runs"].clone(),
            d["review_cells"].clone(),
            d["review_refs_unresolved"].clone()
        ),
        (1.into(), 8.into(), 2.into())
    );
    assert_eq!(d["review_files_changed"], 0);
    assert_eq!(d["problems"].as_array().unwrap().len(), 0, "{v}");
    assert_eq!(d["aged_cells"].as_array().unwrap().len(), 0);
}

#[test]
fn a_run_file_edited_after_import_fails_check() {
    let f = fx();
    f.import(&[]);
    let p = f.root().join(format!("reviews/runs/{RUN}.json"));
    let t = std::fs::read_to_string(&p)
        .unwrap()
        .replace("\"score\": 6,", "\"score\": 8,");
    std::fs::write(&p, t).unwrap();
    let v = err(f.root(), &["reviews", "check"], "check_failed");
    assert_eq!(problems(&v), ["pin_mismatch"], "{v}");
}

#[test]
fn a_changed_span_is_an_aged_cell_not_a_problem_and_against_the_run_commit_is_quiet() {
    let f = fx();
    f.import(&[]);
    // the cited lines 3-5 of checkout.py change in a later commit
    let file = f.shop.join("src/cart/checkout.py");
    let t = std::fs::read_to_string(&file)
        .unwrap()
        .replace("total += line.price", "total += line.price * 2");
    std::fs::write(&file, t).unwrap();
    let head = commit_fixed(&f.shop, "change checkout");
    assert_ne!(head, f.sha);
    let v = ok(f.root(), &["reviews", "check"]);
    let aged = v["data"]["aged_cells"].as_array().unwrap();
    assert!(
        aged.iter()
            .any(|a| a["item"] == "checkout" && a["dimension"] == "layout"),
        "{v}"
    );
    assert_eq!(
        v["data"]["problems"].as_array().unwrap().len(),
        0,
        "an aged cell is a note, never a problem"
    );
    let q = ok(f.root(), &["reviews", "check", "--against", &f.sha]);
    assert_eq!(q["data"]["aged_cells"].as_array().unwrap().len(), 0);
}

#[test]
fn a_clone_that_lost_the_commit_is_reported_unavailable_not_failed() {
    let f = fx();
    f.import(&[]);
    // a second repo of the same name would be wrong; instead rewrite history so the run's commit is gone
    git(&f.shop, &["checkout", "-q", "--orphan", "other"]);
    git(&f.shop, &["rm", "-rfq", "--cached", "."]);
    std::fs::write(f.shop.join("new.txt"), "x\n").unwrap();
    commit_fixed(&f.shop, "other");
    for b in ["master", "main"] {
        let _ = std::process::Command::new("git")
            .arg("-C")
            .arg(&f.shop)
            .args(["branch", "-D", b])
            .output();
    }
    git(&f.shop, &["reflog", "expire", "--expire=now", "--all"]);
    git(&f.shop, &["gc", "-q", "--prune=now"]);
    let v = ok(f.root(), &["reviews", "check"]);
    assert_eq!(
        v["data"]["clone_unavailable"][0]["reason"], "commit_unavailable",
        "{v}"
    );
}

#[test]
fn the_other_reference_kinds_resolve_at_the_run_commit_and_never_run_anything() {
    let f = fx();
    let fc = findings_csv(&f, "open", "findings.csv");
    let v = f.import(&["--findings", &fc]);
    assert_eq!(v["ok"], true, "{v}");
    let s = ok(f.root(), &["reviews", "findings"]);
    let items = s["data"]["items"].as_array().unwrap();
    let f1 = items.iter().find(|i| i["id"] == "f1").unwrap();
    let refs: Vec<(String, String)> = f1["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["ref"].as_str().unwrap().into(),
                r["state"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(refs[0].1, "resolved");
    assert_eq!(
        refs[1],
        (
            "test:src/cart/checkout.py::checkout".to_string(),
            "resolved".to_string()
        )
    );
    assert_eq!(
        refs[2],
        (format!("commit:{}", f.sha), "resolved".to_string())
    );
}

#[test]
fn a_test_name_that_is_not_in_the_file_and_a_commit_that_does_not_exist_are_unresolved() {
    let f = fx();
    let t = "id,item,dimension,severity,status,title,refs,commit\nf1,checkout,layout,major,open,t,test:src/cart/checkout.py::nope_missing;commit:deadbeefdeadbeef,\n";
    let p = f.p("bad.csv");
    std::fs::write(&p, t).unwrap();
    f.import(&["--findings", &p]);
    let s = ok(f.root(), &["reviews", "findings"]);
    let r = s["data"]["items"][0]["refs"].as_array().unwrap().clone();
    assert_eq!(r[0]["state"], "unresolved");
    assert_eq!(r[0]["reason"], "name_not_in_file");
    assert_eq!(r[1]["reason"], "no_such_commit");
}

#[test]
fn ui_and_attach_references_hash_the_file_they_name() {
    let f = fx();
    let ui = f.work.path().join("uiroot");
    std::fs::create_dir_all(ui.join("ui/shop/cart/empty")).unwrap();
    std::fs::write(
        ui.join("ui/shop/cart/empty/mobile-guest.json"),
        "{\"a\":1}\n",
    )
    .unwrap();
    std::fs::write(f.work.path().join("shot.png"), b"png-bytes").unwrap();
    let t = "id,item,dimension,severity,status,title,refs,commit\nf1,checkout,layout,major,open,t,ui:shop/cart/empty/mobile-guest;attach:shot.png;attach:missing.png;ui:shop/cart/empty/desktop-guest,\n";
    let p = f.p("findings.csv");
    std::fs::write(&p, t).unwrap();
    let v = f.import(&["--findings", &p, "--ui-root", ui.to_str().unwrap()]);
    assert_eq!(v["ok"], true, "{v}");
    let s = ok(f.root(), &["reviews", "findings"]);
    let r = s["data"]["items"][0]["refs"].as_array().unwrap().clone();
    assert_eq!(r[0]["state"], "resolved");
    assert!(r[0]["span_sha256"].as_str().unwrap().len() == 64);
    assert_eq!(r[1]["state"], "resolved");
    assert_eq!(r[2]["reason"], "no_such_file");
    assert_eq!(r[3]["reason"], "no_such_file");
    // the attached file is kept beside the run
    assert!(f
        .root()
        .join(format!("reviews/runs/{RUN}.attach/shot.png"))
        .is_file());
}

#[test]
fn a_malformed_other_kind_is_refused_with_the_row() {
    let f = fx();
    let t = "id,item,dimension,severity,status,title,refs,commit\nf1,checkout,layout,major,open,t,commit:zz,\n";
    let p = f.p("bad.csv");
    std::fs::write(&p, t).unwrap();
    let v = f.import(&["--findings", &p]);
    assert_eq!(v["ok"], false);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not a valid `commit:`"),
        "{v}"
    );
    assert_eq!(
        std::fs::read_dir(f.root().join("reviews"))
            .map(|d| d.flatten().filter(|e| e.file_name() == "runs").count())
            .unwrap_or(0),
        0
    );
}

// ------------------------------------------------------------------ the sidecar

#[test]
fn the_sidecar_fills_the_run_fields_and_a_flag_beats_it() {
    let f = fx();
    let side = format!("{}.review.json", f.csv.display());
    std::fs::write(
        &side,
        format!("{{\"schema\":\"review-import/1\",\"juror\":\"jury-s\",\"model\":\"m1\",\"date\":\"2026-12-08\",\"sha\":\"{}\",\"aliases\":{{\"baseline\":\"src/cart/checkout.py\"}}}}", f.sha),
    )
    .unwrap();
    let c = f.csv.to_string_lossy().into_owned();
    let base = [
        "reviews",
        "import",
        &c,
        "--rubric",
        "shop-review",
        "--repo",
        "shop",
        "--by",
        "tester",
    ];
    let v = ok(f.root(), &base);
    assert_eq!(
        v["data"]["runs"][0]["id"], "shop-review/shop/2026-12-08-r1-jury-s",
        "{v}"
    );
    assert_eq!(
        v["data"]["refs"]["resolved"], 5,
        "the alias came from the sidecar"
    );
    // a flag wins
    let mut a = base.to_vec();
    a.extend(["--juror", "jury-f", "--dry-run"]);
    let w = ok(f.root(), &a);
    assert_eq!(
        w["data"]["runs"][0]["id"],
        "shop-review/shop/2026-12-08-r1-jury-f"
    );
}

#[test]
fn a_sidecar_with_the_wrong_schema_or_an_unknown_key_is_refused() {
    let f = fx();
    let side = format!("{}.review.json", f.csv.display());
    let c = f.csv.to_string_lossy().into_owned();
    let a = [
        "reviews",
        "import",
        &c,
        "--rubric",
        "shop-review",
        "--repo",
        "shop",
        "--by",
        "tester",
        "--dry-run",
    ];
    std::fs::write(&side, "{\"schema\":\"nope/9\"}").unwrap();
    assert_eq!(run(f.root(), &a)["ok"], false);
    std::fs::write(&side, "{\"schema\":\"review-import/1\",\"score\":9}").unwrap();
    assert_eq!(run(f.root(), &a)["ok"], false);
}

// ------------------------------------------------------------------ slice 3: findings, trend, markdown

#[test]
fn findings_carry_their_trail_across_rounds_and_open_filters_the_fixed() {
    let f = fx();
    let f1 = findings_csv(&f, "open", "f_r1.csv");
    f.import(&["--findings", &f1]);
    let f2 = findings_csv(&f, "fixed", "f_r2.csv");
    let r2 = round2(&f, &f2);
    assert_eq!(r2["ok"], true, "{r2}");
    let all = ok(f.root(), &["reviews", "findings", "--run", RUN2]);
    let it = all["data"]["items"].as_array().unwrap();
    let a = it.iter().find(|i| i["id"] == "f1").unwrap();
    let trail: Vec<String> = a["trail"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| format!("{}={}", t["round"], t["status"].as_str().unwrap()))
        .collect();
    assert_eq!(trail, ["1=open", "2=fixed"]);
    let open = ok(f.root(), &["reviews", "findings", "--run", RUN2, "--open"]);
    let ids: Vec<&str> = open["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["f2"]);
}

#[test]
fn a_finding_on_an_unknown_dimension_or_item_or_status_is_refused() {
    let f = fx();
    for (row, why) in [
        ("f1,checkout,colour,major,open,t,,", "unknown dimension"),
        ("f1,cart-nope,layout,major,open,t,,", "no item"),
        ("f1,checkout,layout,major,done,t,,", "status"),
        ("f1,checkout,layout,major,open,,,", "must not be empty"),
    ] {
        let p = f.p("bad.csv");
        std::fs::write(
            &p,
            format!("id,item,dimension,severity,status,title,refs,commit\n{row}\n"),
        )
        .unwrap();
        let v = f.import(&["--findings", &p]);
        assert_eq!(v["ok"], false, "{row}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(why),
            "{row}: {v}"
        );
    }
    let p = f.p("dup.csv");
    std::fs::write(&p, "id,item,dimension,severity,status,title\nf1,checkout,layout,major,open,t\nf1,checkout,copy,major,open,t\n").unwrap();
    assert!(f.import(&["--findings", &p])["error"]["message"]
        .as_str()
        .unwrap()
        .contains("listed twice"));
}

#[test]
fn a_fixed_finding_whose_commit_is_not_in_the_run_history_fails_check() {
    let f = fx();
    // a commit made AFTER the run is not an ancestor of the run's commit
    let file = f.shop.join("src/cart/checkout.py");
    std::fs::write(
        &file,
        std::fs::read_to_string(&file).unwrap() + "\n# later\n",
    )
    .unwrap();
    let later = commit_fixed(&f.shop, "later");
    let p = f.p("fx.csv");
    std::fs::write(&p, format!("id,item,dimension,severity,status,title,refs,commit\nf1,checkout,layout,major,fixed,t,,{later}\n")).unwrap();
    f.import(&["--findings", &p]);
    let v = err(f.root(), &["reviews", "check"], "check_failed");
    assert!(
        problems(&v).contains(&"fix_commit_not_in_run".to_string()),
        "{v}"
    );
}

#[test]
fn trend_orders_the_points_by_date_and_round_and_reports_the_change() {
    let f = fx();
    f.import(&[]);
    let fc = findings_csv(&f, "open", "f.csv");
    round2(&f, &fc);
    let v = ok(
        f.root(),
        &[
            "reviews",
            "trend",
            "--item",
            "checkout",
            "--dimension",
            "layout",
        ],
    );
    let s = &v["data"]["items"][0];
    let pts: Vec<(u64, f64)> = s["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["round"].as_u64().unwrap(), p["score"].as_f64().unwrap()))
        .collect();
    assert_eq!(pts, [(1, 6.0), (2, 8.0)]);
    assert_eq!(s["change"], 2.0);
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 1);
}

const MD: &str = "---\njuror: jury-m\nmodel: m2\ndate: 2026-12-08\nsha: {{SHA}}\n---\n\n# Review\n\nprose before the table with jobs.rs\n\n| screen | dimension | score | evidence | refs |\n|---|---|---|---|---|\n| checkout | layout | 6 | grid in checkout.py:3-5, fine jobs.rs | render.py:2 |\n| checkout | copy | 9 | clear labels | |\n| checkout | a11y | 4 | none | src/billing/util.py:2 |\n| checkout | speed | | | |\n| profile | layout | 8 | fine | |\n| profile | copy | 5 | typos | checkout.py:99 |\n| profile | a11y | | N/A | |\n| profile | speed | na | not measured | |\n";

#[test]
fn a_markdown_review_imports_like_the_csv_and_prose_names_stay_in_the_note() {
    let f = fx();
    let p = f.p("review.md");
    std::fs::write(&p, MD.replace("{{SHA}}", &f.sha)).unwrap();
    let v = ok(
        f.root(),
        &[
            "reviews",
            "import",
            &p,
            "--rubric",
            "shop-review",
            "--repo",
            "shop",
            "--by",
            "tester",
        ],
    );
    assert_eq!(
        v["data"]["runs"][0]["id"], "shop-review/shop/2026-12-08-r1-jury-m",
        "{v}"
    );
    let s = ok(
        f.root(),
        &["reviews", "show", "shop-review/shop/2026-12-08-r1-jury-m"],
    );
    let c = s["data"]["cells"].as_array().unwrap();
    let layout = c
        .iter()
        .find(|x| x["item"] == "checkout" && x["dimension"] == "layout")
        .unwrap();
    let texts: Vec<&str> = layout["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["ref"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        ["render.py:2", "checkout.py:3-5"],
        "jobs.rs in prose is not a reference: {layout}"
    );
    assert_eq!(s["data"]["summary"]["scored"], 5);
}

#[test]
fn a_markdown_without_a_table_or_with_an_unknown_front_matter_key_is_refused() {
    let f = fx();
    let p = f.p("a.md");
    std::fs::write(&p, "---\njuror: j\n---\nno table here\n").unwrap();
    let a = [
        "reviews",
        "import",
        &p,
        "--rubric",
        "shop-review",
        "--repo",
        "shop",
        "--by",
        "tester",
        "--dry-run",
    ];
    assert!(run(f.root(), &a)["error"]["message"]
        .as_str()
        .unwrap()
        .contains("no score table"));
    std::fs::write(&p, "---\nmood: sad\n---\n| screen | dimension | score |\n|---|---|---|\n| checkout | layout | 6 |\n").unwrap();
    assert!(run(f.root(), &a)["error"]["message"]
        .as_str()
        .unwrap()
        .contains("unknown front matter key"));
}

// ------------------------------------------------------------------ slice 4: gate and export

#[test]
fn the_gate_is_advisory_or_enforced_and_a_baseline_lets_only_regressions_fail() {
    let f = fx();
    f.import(&[]);
    let adv = ok(f.root(), &["reviews", "gap", "--gate", "advisory"]);
    assert_eq!(adv["data"]["gate"]["would_fail"], true);
    assert_eq!(adv["data"]["gate"]["below"], 3);
    let e = err(
        f.root(),
        &["reviews", "gap", "--gate", "enforce"],
        "check_failed",
    );
    assert_eq!(e["error"]["data"]["gate"]["mode"], "enforce");
    // the baseline is an earlier answer saved as it was printed
    let base = f.p("base.json");
    let o = cc(f.root()).args(["reviews", "gap"]).output().unwrap();
    std::fs::write(&base, &o.stdout).unwrap();
    let same = ok(
        f.root(),
        &["reviews", "gap", "--gate", "enforce", "--baseline", &base],
    );
    assert_eq!(same["data"]["gate"]["would_fail"], false, "{same}");
    // a run that scores the same layout cell LOWER than the baseline fails; raising it does not
    let t = std::fs::read_to_string(&f.csv)
        .unwrap()
        .replace("checkout,layout,6,", "checkout,layout,3,");
    let p = f.p("worse.csv");
    std::fs::write(&p, t).unwrap();
    let mut a = dated(shop_import(&p), "2026-12-09");
    a.extend(["--round", "2", "--supersedes", RUN]);
    assert_eq!(run(f.root(), &a)["ok"], true);
    let w = err(
        f.root(),
        &["reviews", "gap", "--gate", "enforce", "--baseline", &base],
        "check_failed",
    );
    assert_eq!(
        w["error"]["data"]["gate"]["worse"][0]["dimension"], "layout",
        "{w}"
    );
    assert_eq!(w["error"]["data"]["gate"]["worse"][0]["was"], 6);
}

#[test]
fn gate_arguments_are_checked() {
    let f = fx();
    f.import(&[]);
    assert_eq!(
        run(f.root(), &["reviews", "gap", "--gate", "loud"])["ok"],
        false
    );
    assert_eq!(
        run(f.root(), &["reviews", "gap", "--baseline", "x.json"])["ok"],
        false
    );
    let junk = f.p("junk.json");
    std::fs::write(&junk, "{\"hello\":1}").unwrap();
    assert_eq!(
        run(
            f.root(),
            &["reviews", "gap", "--gate", "advisory", "--baseline", &junk]
        )["ok"],
        false
    );
}

fn cells_of(root: &Path, id: &str) -> (Value, Value) {
    let s = ok(root, &["reviews", "show", id]);
    let fnd = ok(root, &["reviews", "findings", "--run", id]);
    let strip = |mut v: Value| {
        // the cell and finding content that a round trip must keep: item, dimension, score, status, note, refs text
        for c in v.as_array_mut().unwrap() {
            let o = c.as_object_mut().unwrap();
            o.retain(|k, _| {
                [
                    "item",
                    "dimension",
                    "score",
                    "status",
                    "note",
                    "id",
                    "severity",
                    "title",
                    "commit",
                ]
                .contains(&k.as_str())
                    || k == "refs"
            });
            if let Some(r) = o.get_mut("refs") {
                *r = Value::Array(
                    r.as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x["ref"].clone())
                        .collect(),
                );
            }
        }
        v
    };
    (
        strip(s["data"]["cells"].clone()),
        strip(fnd["data"]["items"].clone()),
    )
}

fn round_trip(format: &str, ext: &str) {
    let f = fx();
    let fc = findings_csv(&f, "fixed", "f.csv");
    assert_eq!(f.import(&["--findings", &fc])["ok"], true);
    let out = f.work.path().join(format!("out-{format}"));
    let v = ok(
        f.root(),
        &["reviews", "export", format, "--out", out.to_str().unwrap()],
    );
    assert_eq!(v["data"]["runs"], 1, "{v}");
    // a fresh workspace with the same repo at the same commit reads the export back to the same cells and findings
    let g = Ws::new();
    let (_d, sha2) = add_shop(&g);
    assert_eq!(sha2, f.sha);
    ok(
        g.root(),
        &[
            "reviews",
            "rubric",
            "add",
            shop_rubric().to_str().unwrap(),
            "--by",
            "tester",
        ],
    );
    let base = RUN.replace('/', "__");
    let file = out.join(format!("{base}.{ext}"));
    let findings = out.join(format!("{base}.findings.csv"));
    let c = file.to_string_lossy().into_owned();
    let fp = findings.to_string_lossy().into_owned();
    let w = ok(
        g.root(),
        &[
            "reviews",
            "import",
            &c,
            "--rubric",
            "shop-review",
            "--repo",
            "shop",
            "--by",
            "tester",
            "--findings",
            &fp,
        ],
    );
    assert_eq!(w["data"]["runs"][0]["id"], RUN, "{w}");
    assert_eq!(cells_of(f.root(), RUN), cells_of(g.root(), RUN), "{format}");
}

#[test]
fn an_exported_csv_imports_back_to_the_same_cells_and_findings() {
    round_trip("csv", "scores.csv");
}

#[test]
fn an_exported_markdown_imports_back_to_the_same_cells_and_findings() {
    round_trip("md", "md");
}

#[test]
fn export_json_copies_the_run_file_byte_for_byte_and_refuses_an_unknown_format() {
    let f = fx();
    f.import(&[]);
    let out = f.work.path().join("j");
    ok(
        f.root(),
        &["reviews", "export", "json", "--out", out.to_str().unwrap()],
    );
    let want = std::fs::read(f.root().join(format!("reviews/runs/{RUN}.json"))).unwrap();
    assert_eq!(
        std::fs::read(out.join(format!("{}.json", RUN.replace('/', "__")))).unwrap(),
        want
    );
    assert_eq!(
        run(
            f.root(),
            &["reviews", "export", "xml", "--out", out.to_str().unwrap()]
        )["ok"],
        false
    );
}
