//! Check runs and evidence (CG2): a declarative check spec, a measured bundle from a browser driver, scores from the spec's
//! thresholds, evidence stored content-addressed, and the queries an agent reads instead of opening pages (`status`,
//! `overview`, `diff`, `gaps`, `history`, `evidence show|prune`). Also the friction fixes: weights, measured cells,
//! citations outside a repo, a re-run that versions instead of overwriting. Synthetic fixtures only, no browser.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn sg(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_scoregraph"));
    c.arg("--root").arg(root);
    c
}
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
fn text(root: &Path, args: &[&str]) -> String {
    let o = sg(root).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stdout));
    String::from_utf8(o.stdout).unwrap()
}
fn write(p: &Path, s: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, s).unwrap();
}
fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

const RUBRIC: &str = "---\nrubric: chk-design\ncategory: design-system\nkind: mixed\nitem: subject\nscale_min: 0\nscale_max: 10\ntarget: 7\n---\n\n\
| id | definition | target_means | target | applies_to | weight |\n|---|---|---|---|---|---|\n\
| type_scale | distinct font sizes | <= 12 | 7 | * | 2 |\n| first_px | px to the first market | <= 150 | 8 | * | |\n| colours | distinct colours | measured only | | * | 1 |\n";

fn ws() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let r = t.path().join("chk-design.md");
    write(&r, RUBRIC.as_bytes());
    ok(&root, &["rubric", "add", r.to_str().unwrap(), "--by", "t"]);
    (t, root)
}

#[test]
fn weights_and_category_are_read_from_the_rubric() {
    let (_t, root) = ws();
    let d = ok(&root, &["rubrics"]);
    let r = d["items"].as_array().unwrap().iter().find(|r| r["name"] == "chk-design").unwrap().clone();
    assert_eq!(r["category"], "design-system", "{r}");
    let ts = r["dimensions"].as_array().unwrap().iter().find(|x| x["id"] == "type_scale").unwrap();
    assert_eq!(ts["weight"], 2, "{ts}");
    let fp = r["dimensions"].as_array().unwrap().iter().find(|x| x["id"] == "first_px").unwrap();
    assert_eq!(fp["weight"], 1, "a dimension with no weight counts 1: {fp}");
}

#[test]
fn a_value_with_no_score_is_a_measured_cell_and_file_refs_resolve_without_a_repo() {
    let (t, root) = ws();
    let src = t.path().join("study").join("comparison.md");
    write(&src, b"line one\nline two\n");
    let csv = t.path().join("s.csv");
    let cite = format!("file:{}:2", fwd(&src));
    write(
        &csv,
        format!(
            "subject,dimension,score,value,note,refs\nours,type_scale,8,10,ten sizes,{cite}\nsiteb,type_scale,,13,thirteen sizes,url:https://site-b.example/\nours,first_px,5,263,263 px,\nours,colours,,19,19 colours,\nsiteb,first_px,,136,,\nsiteb,colours,,40,,\n"
        )
        .as_bytes(),
    );
    // no --repo and no --captures: a run of files only
    let d = ok(&root, &["score", csv.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19"]);
    assert_eq!(d["mode"], "files", "{d}");
    let run = &d["runs"][0];
    assert_eq!(run["measured"], 4, "{run}");
    assert_eq!(run["scored"], 2, "{run}");
    assert_eq!(run["refs"]["unresolved"], 0, "{d}");
    let id = run["id"].as_str().unwrap().to_string();
    assert_eq!(id, "chk-design/files/2026-12-19-r1-t");
    let show = ok(&root, &["show", &id]);
    let cell = show["cells"].as_array().unwrap().iter().find(|c| c["item"] == "siteb" && c["dimension"] == "type_scale").unwrap().clone();
    assert_eq!(cell["status"], "measured", "{cell}");
    assert_eq!(cell["value"], 13, "{cell}");
    // a missing file is unresolved, never silently cited
    let bad = t.path().join("b.csv");
    write(&bad, format!("subject,dimension,score,refs\nours,type_scale,8,file:{}/nope.md:1\n", fwd(t.path())).as_bytes());
    let d = ok(&root, &["score", bad.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19", "--round", "2", "--dry-run"]);
    assert_eq!(d["runs"][0]["refs"]["unresolved"], 1, "{d}");
}

#[test]
fn the_same_round_again_is_refused_or_versioned_never_overwritten() {
    let (t, root) = ws();
    let a = t.path().join("a.csv");
    write(&a, b"subject,dimension,score\nours,type_scale,6\nours,first_px,5\n");
    ok(&root, &["score", a.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19", "--juror", "j"]);
    let b = t.path().join("b.csv");
    write(&b, b"subject,dimension,score\nours,type_scale,7\nours,first_px,5\n");
    let (v, code) = run(&root, &["score", b.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19", "--juror", "j"]);
    assert!(v["ok"] == false && code != 0, "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("--rerun"), "{v}");
    let d = ok(&root, &["score", b.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19", "--juror", "j", "--rerun"]);
    assert_eq!(d["runs"][0]["id"], "chk-design/files/2026-12-19-r1-j-v2", "{d}");
    let show = ok(&root, &["show", "chk-design/files/2026-12-19-r1-j-v2"]);
    assert_eq!(show["run"]["supersedes"], "chk-design/files/2026-12-19-r1-j", "{show}");
    // both versions stay on disk
    assert!(root.join("reviews/runs/chk-design/files/2026-12-19-r1-j.json").is_file());
}

/// A measured bundle as the driver writes it: contexts with a page shot, values with a crop and an HTML snippet.
fn bundle(dir: &Path, round_vals: (i64, i64, i64), shot: &[u8]) {
    let (ts, px, colours) = round_vals;
    write(&dir.join("files/explore-390.png"), shot);
    write(&dir.join("files/crop-ts.png"), format!("crop {ts}").as_bytes());
    write(&dir.join("files/snip-ts.html"), format!("<p style=\"font-size:13px\">{ts}</p>").as_bytes());
    write(&dir.join("files/crop-px.png"), format!("crop {px}").as_bytes());
    write(&dir.join("files/page.html"), b"<html>full page</html>");
    let m = json!({
        "schema": "check-measured/1",
        "driver": { "name": "test-driver", "version": "0" },
        "started_at": "2026-12-19T10:00:00+07:00",
        "contexts": [
            { "item": "ours", "page": "explore", "route": "/shop/explore", "url": "http://localhost:5980/shop/explore", "viewport": "390x844", "theme": "light",
              "at": "2026-12-19T10:00:01+07:00", "subject_sha": "abc1234", "shot": "files/explore-390.png", "html": "files/page.html" },
            { "item": "siteb", "page": "explore", "viewport": "390x844", "theme": "light", "at": "2026-12-18T09:00:00+07:00",
              "citation": "url:https://site-b.example/", "shot": "files/explore-390.png" }
        ],
        "values": [
            { "item": "ours", "measure": "type_scale", "page": "explore", "viewport": "390x844", "theme": "light", "value": ts,
              "description": "distinct font sizes of visible text", "selector": "body *", "at": "2026-12-19T10:00:02+07:00",
              "crop": "files/crop-ts.png", "snippet": "files/snip-ts.html" },
            { "item": "ours", "measure": "first_px", "page": "explore", "viewport": "390x844", "theme": "light", "value": px,
              "description": "px from the top to the first market card", "selector": "a[href*='/item/']", "at": "2026-12-19T10:00:03+07:00",
              "crop": "files/crop-px.png" },
            { "item": "ours", "measure": "colours", "page": "explore", "viewport": "390x844", "theme": "light", "value": colours,
              "description": "distinct text and fill colours", "at": "2026-12-19T10:00:04+07:00" },
            { "item": "siteb", "measure": "type_scale", "page": "explore", "viewport": "390x844", "theme": "light", "value": 13,
              "description": "distinct font sizes (stored capture)", "citation": "url:https://site-b.example/" }
        ]
    });
    write(&dir.join("measured.json"), serde_json::to_string_pretty(&m).unwrap().as_bytes());
}

fn spec(dir: &Path) -> PathBuf {
    let s = json!({
        "schema": "check-spec/1",
        "rubric": "chk-design",
        "repo": "demo",
        "description": "design-system checks",
        "subjects": [
            { "item": "ours", "description": "the demo app, localhost:5980", "kind": "live", "base": "http://localhost:5980" },
            { "item": "siteb", "description": "Site B home, stored capture", "kind": "stored", "scored": false }
        ],
        "pages": [ { "id": "explore", "route": "/shop/explore", "viewports": ["390x844"], "themes": ["light"] } ],
        "measures": [
            { "id": "type_scale", "dimension": "type_scale", "probe": "font_sizes", "description": "distinct font sizes",
              "score": { "bands": [ { "le": 10, "score": 10 }, { "le": 12, "score": 8 }, { "le": 16, "score": 5 } ], "else": 2 } },
            { "id": "first_px", "dimension": "first_px", "probe": "first_px",
              "score": { "bands": [ { "le": 150, "score": 10 }, { "le": 250, "score": 7 } ], "else": 4 } },
            { "id": "colours", "dimension": "colours", "probe": "distinct_colours" }
        ]
    });
    let p = dir.join("design.check.json");
    write(&p, serde_json::to_string_pretty(&s).unwrap().as_bytes());
    p
}

#[test]
fn a_check_record_scores_by_the_spec_stores_evidence_and_answers_queries() {
    let (t, root) = ws();
    let sp = spec(t.path());
    let m1 = t.path().join("m1");
    bundle(&m1, (14, 263, 19), b"PNG-shot-same");
    let d = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m1.to_str().unwrap(), "--round", "next", "--by", "t", "--date", "2026-12-19", "--keep-html"]);
    let id = d["run"].as_str().unwrap().to_string();
    assert_eq!(id, "chk-design/demo/2026-12-19-r1-check", "{d}");
    // the spec's bands give the score; an unscored measure and an unscored subject are measured cells
    let show = ok(&root, &["show", &id]);
    let cell = |item: &str, dim: &str| show["cells"].as_array().unwrap().iter().find(|c| c["item"] == item && c["dimension"] == dim).unwrap().clone();
    assert_eq!(cell("ours", "type_scale")["score"], 5, "{show}");
    assert_eq!(cell("ours", "first_px")["score"], 4);
    assert_eq!(cell("ours", "colours")["status"], "measured");
    assert_eq!(cell("siteb", "type_scale")["status"], "measured");
    assert_eq!(cell("siteb", "type_scale")["value"], 13);
    assert!(cell("ours", "type_scale")["note"].as_str().unwrap().contains("distinct font sizes"), "{show}");
    assert_eq!(cell("ours", "type_scale")["evidence"], "cited");
    // evidence: per cell description, value, timestamp, viewport, theme, subject sha and the crop and snippet blobs on disk
    let e = ok(&root, &["evidence", "show", &id, "--item", "ours", "--dimension", "type_scale", "--json"]);
    let c = &e["cells"][0];
    assert_eq!(c["value"], 14, "{e}");
    assert_eq!(c["contexts"][0]["viewport"], "390x844");
    assert_eq!(c["contexts"][0]["theme"], "light");
    assert_eq!(c["contexts"][0]["at"], "2026-12-19T10:00:02+07:00");
    assert_eq!(c["subject_sha"], "abc1234");
    let crop = c["contexts"][0]["crop"]["path"].as_str().unwrap();
    assert!(Path::new(crop).is_file(), "{crop}");
    assert!(c["contexts"][0]["snippet"]["path"].as_str().is_some(), "{e}");
    assert!(e["recorded_at"].as_str().unwrap().ends_with('Z'), "{e}");
    // the page shot both subjects share is stored once
    let blobs: Vec<PathBuf> = walk(&root.join("reviews/evidence/blobs"));
    let shots = blobs.iter().filter(|p| std::fs::read(p).unwrap() == b"PNG-shot-same").count();
    assert_eq!(shots, 1, "{blobs:?}");
    // the text answer names the description and the value without opening an image
    let txt = text(&root, &["evidence", "show", &id, "--item", "ours", "--dimension", "type_scale"]);
    assert!(txt.contains("distinct font sizes") && txt.contains("14"), "{txt}");

    // round 2: better type scale, same everything else
    let m2 = t.path().join("m2");
    bundle(&m2, (10, 263, 19), b"PNG-shot-same");
    let d2 = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m2.to_str().unwrap(), "--round", "next", "--by", "t", "--date", "2026-12-19"]);
    assert_eq!(d2["run"], "chk-design/demo/2026-12-19-r2-check", "{d2}");
    let diff = ok(&root, &["diff", "--rubric", "chk-design", "--round", "1", "2", "--json"]);
    let ch = diff["changes"].as_array().unwrap();
    assert_eq!(ch.len(), 1, "only the cell that changed: {diff}");
    assert_eq!(ch[0]["dimension"], "type_scale");
    assert_eq!(ch[0]["a"]["score"], 5);
    assert_eq!(ch[0]["b"]["score"], 10);
    assert_eq!(ch[0]["b"]["value"], 10);
    assert_eq!(ch[0]["delta"], 5);
    assert!(ch[0]["b"]["at"].as_str().is_some(), "{diff}");
    // status: the latest round per category, weighted (type_scale counts 2): ours (10*2 + 4*1) / 3 = 8
    let st = ok(&root, &["status", "--json"]);
    let cat = st["categories"].as_array().unwrap().iter().find(|c| c["category"] == "design-system").unwrap().clone();
    let ours = cat["items"].as_array().unwrap().iter().find(|i| i["item"] == "ours").unwrap().clone();
    assert_eq!(ours["weighted_mean"], 8, "{st}");
    assert_eq!(ours["measured"], 1);
    assert_eq!(ours["description"], "the demo app, localhost:5980", "{ours}");
    let gaps = ok(&root, &["gaps", "--top", "1", "--json"]);
    assert_eq!(gaps["items"][0]["dimension"], "first_px", "{gaps}");
    let ov = ok(&root, &["overview", "--json"]);
    assert!(ov["rows"].as_array().unwrap().iter().any(|r| r["category"] == "design-system"), "{ov}");
    // a re-run of round 2 is refused unless --rerun, then versioned
    let (v, code) = run(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m1.to_str().unwrap(), "--round", "2", "--by", "t", "--date", "2026-12-19"]);
    assert!(v["ok"] == false && code != 0, "{v}");
    let d3 = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m1.to_str().unwrap(), "--round", "2", "--by", "t", "--date", "2026-12-19", "--rerun"]);
    assert_eq!(d3["run"], "chk-design/demo/2026-12-19-r2-check-v2", "{d3}");

    // prune keeps the last round's context: round 1's full-page HTML goes, the shared shot and every crop stay
    let html_before = walk(&root.join("reviews/evidence/blobs")).into_iter().filter(|p| std::fs::read(p).unwrap() == b"<html>full page</html>").count();
    assert_eq!(html_before, 1);
    let plan = ok(&root, &["evidence", "prune", "--keep-rounds", "1", "--json"]);
    assert_eq!(plan["apply"], false);
    assert!(walk(&root.join("reviews/evidence/blobs")).iter().any(|p| std::fs::read(p).unwrap() == b"<html>full page</html>"), "a plan deletes nothing");
    let done = ok(&root, &["evidence", "prune", "--keep-rounds", "1", "--apply", "--json"]);
    assert_eq!(done["deleted"].as_array().unwrap().len(), 1, "{done}");
    let after = walk(&root.join("reviews/evidence/blobs"));
    assert!(!after.iter().any(|p| std::fs::read(p).unwrap() == b"<html>full page</html>"));
    assert!(after.iter().any(|p| std::fs::read(p).unwrap() == b"PNG-shot-same"));
    assert!(Path::new(crop).is_file(), "crops are never pruned");
    // `reviews check` still passes: run files cite crops, which stay
    let ck = ok(&root, &["check"]);
    assert_eq!(ck["problems"].as_array().map(|a| a.len()).unwrap_or(0), 0, "{ck}");
}

#[test]
fn checks_run_spawns_the_driver_and_records_what_it_measured() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: no node on PATH");
        return;
    }
    let (t, root) = ws();
    let src = t.path().join("fixture-bundle");
    bundle(&src, (12, 140, 9), b"shot");
    // a fake driver: copies the fixture bundle to --out, as the real driver writes one
    let drv = t.path().join("fake-driver.mjs");
    write(
        &drv,
        format!(
            "import {{ cpSync }} from 'node:fs';\nconst a = process.argv; const out = a[a.indexOf('--out') + 1];\ncpSync({:?}, out, {{ recursive: true }});\n",
            fwd(&src)
        )
        .as_bytes(),
    );
    let sp = spec(t.path());
    let mut s: Value = serde_json::from_slice(&std::fs::read(&sp).unwrap()).unwrap();
    s["driver"] = json!(["node", "fake-driver.mjs"]);
    write(&sp, serde_json::to_string_pretty(&s).unwrap().as_bytes());
    let d = ok(&root, &["checks", "run", sp.to_str().unwrap(), "--round", "next", "--by", "t", "--date", "2026-12-19"]);
    assert_eq!(d["run"], "chk-design/demo/2026-12-19-r1-check", "{d}");
    let show = ok(&root, &["show", "chk-design/demo/2026-12-19-r1-check"]);
    let c = show["cells"].as_array().unwrap().iter().find(|c| c["item"] == "ours" && c["dimension"] == "first_px").unwrap().clone();
    assert_eq!(c["score"], 10, "{c}");
    // the driver's temporary folder is gone
    assert!(!root.join("reviews/evidence/tmp").exists() || walk(&root.join("reviews/evidence/tmp")).is_empty());
}

#[test]
fn history_follows_an_item_moved_between_rubrics() {
    let (t, root) = ws();
    let old = t.path().join("old.md");
    write(&old, b"---\nrubric: exchange\ncategory: cards-display\nkind: ui\nitem: screen\nscale_min: 0\nscale_max: 10\ntarget: 7\n---\n\n| id | definition | target_means | target | applies_to |\n|---|---|---|---|---|\n| visual | polish | calm | | * |\n");
    ok(&root, &["rubric", "add", old.to_str().unwrap(), "--by", "t"]);
    let a = t.path().join("a.csv");
    write(&a, b"screen,dimension,score\nexplore,visual,5\n");
    ok(&root, &["score", a.to_str().unwrap(), "--rubric", "exchange", "--by", "t", "--date", "2026-12-17"]);
    let b = t.path().join("b.csv");
    write(&b, b"subject,dimension,score\nours,type_scale,8\nours,first_px,8\n");
    ok(&root, &["score", b.to_str().unwrap(), "--rubric", "chk-design", "--by", "t", "--date", "2026-12-19"]);
    write(&root.join("reviews/items.csv"), b"item,description,formerly\nours,the demo app,exchange:explore\n");
    let h = ok(&root, &["history", "ours", "--json"]);
    let rubrics: Vec<&str> = h["points"].as_array().unwrap().iter().map(|p| p["rubric"].as_str().unwrap()).collect();
    assert!(rubrics.contains(&"exchange") && rubrics.contains(&"chk-design"), "{h}");
    assert_eq!(h["description"], "the demo app");
}

fn walk(p: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(d) = std::fs::read_dir(p) {
        for e in d.flatten() {
            let q = e.path();
            if q.is_dir() {
                out.extend(walk(&q));
            } else {
                out.push(q);
            }
        }
    }
    out
}

fn facts_file(dir: &Path, name: &str, item: &str, tag: &str, date: &str, facts: Value) -> PathBuf {
    let p = dir.join(name);
    let v = json!({ "schema": "fact-import/1", "item": item, "facet": "nav", "tag": tag, "date": date, "source": "study u2", "facts": facts });
    write(&p, serde_json::to_string_pretty(&v).unwrap().as_bytes());
    p
}

#[test]
fn facts_compare_side_by_side_with_evidence_and_deliberate_differences() {
    let (t, root) = ws();
    let study = t.path().join("u2.md");
    write(&study, b"a\nb\n");
    let ours = facts_file(t.path(), "o.json", "ours", "real", "2026-12-19", json!([
        { "key": "top_bar.items", "value": ["Explore", "Me"], "evidence": [format!("file:{}:2", fwd(&study))] },
        { "key": "top_bar.count", "value": 2, "evidence": [format!("file:{}:2", fwd(&study))] },
        { "key": "mobile_bar.count", "value": 4, "confidence": "derived", "evidence": ["url:http://localhost:5980/shop/explore"] }
    ]));
    let pm = facts_file(t.path(), "p.json", "siteb", "real", "2026-12-18", json!([
        { "key": "top_bar.items", "value": ["Trending", "Politics", "Sports"], "evidence": ["url:https://site-b.example/"] },
        { "key": "top_bar.count", "value": 3, "evidence": ["url:https://site-b.example/"] },
        { "key": "search.position", "value": "top bar", "evidence": ["url:https://site-b.example/"] },
        { "key": "account.menu", "value": null }
    ]));
    let d = ok(&root, &["facts", "import", ours.to_str().unwrap(), "--by", "t"]);
    assert_eq!(d["sets"][0]["id"], "ours/nav/2026-12-19-r1", "{d}");
    ok(&root, &["facts", "import", pm.to_str().unwrap(), "--by", "t"]);
    // a fact with no value is not observed, never absent; `observed` without evidence is refused
    let set: Value = serde_json::from_slice(&std::fs::read(root.join("reviews/facts/siteb/nav/2026-12-18-r1.json")).unwrap()).unwrap();
    let acct = set["facts"].as_array().unwrap().iter().find(|f| f["key"] == "account.menu").unwrap().clone();
    assert_eq!(acct["presence"], "unknown-coverage", "{acct}");
    assert!(acct["limitations"].to_string().contains("not_observed"));
    assert!(set["evidence_id"].as_str().unwrap().starts_with("ev_"), "{set}");
    assert_eq!(set["facts"][0]["authority"], "analyst-inference");
    let bad = t.path().join("bad.json");
    write(&bad, serde_json::to_string(&json!({ "schema": "fact-import/1", "item": "ours", "facet": "nav", "date": "2026-12-19", "facts": [ { "key": "x", "value": 1, "confidence": "observed" } ] })).unwrap().as_bytes());
    let (v, _) = run(&root, &["facts", "import", bad.to_str().unwrap(), "--by", "t"]);
    assert_eq!(v["ok"], false, "{v}");
    // compare: per key, the status, both values and the evidence of each side
    let c = ok(&root, &["compare", "ours", "siteb", "--facet", "nav", "--json"]);
    let rows = c["facets"][0]["rows"].as_array().unwrap().clone();
    let row = |k: &str| rows.iter().find(|r| r["key"] == k).unwrap().clone();
    assert_eq!(row("top_bar.count")["status"], "differs");
    assert_eq!(row("search.position")["status"], "only_b");
    assert_eq!(row("mobile_bar.count")["status"], "only_a");
    assert!(row("top_bar.items")["b_evidence"][0]["ref"].as_str().unwrap().starts_with("url:"), "{c}");
    // a deliberate difference is shown with its reason and leaves the ranked gaps
    let g = ok(&root, &["gaps", "--facets", "--refs", "siteb", "--json"]);
    assert!(g["fact_gaps"].as_array().unwrap().iter().any(|x| x["key"] == "search.position"), "{g}");
    ok(&root, &["facts", "deliberate", "--facet", "nav", "--key", "search.position", "--item", "siteb", "--reason", "search lives in Explore", "--by", "t"]);
    let c = ok(&root, &["compare", "ours", "siteb", "--facet", "nav", "--json"]);
    let r = c["facets"][0]["rows"].as_array().unwrap().iter().find(|r| r["key"] == "search.position").unwrap().clone();
    assert_eq!(r["status"], "deliberate", "{r}");
    assert_eq!(r["deliberate"]["reason"], "search lives in Explore");
    let g = ok(&root, &["gaps", "--facets", "--refs", "siteb", "--json"]);
    assert!(!g["fact_gaps"].as_array().unwrap().iter().any(|x| x["key"] == "search.position"), "{g}");
    let txt = text(&root, &["compare", "ours", "siteb", "--facet", "nav"]);
    assert!(txt.contains("kept: search lives in Explore") && txt.contains("top_bar.count"), "{txt}");
    // a re-import of other facts for the same round is refused, versioned with --rerun
    let ours2 = facts_file(t.path(), "o2.json", "ours", "real", "2026-12-19", json!([ { "key": "top_bar.count", "value": 3, "evidence": ["url:http://localhost:5980/"] } ]));
    let (v, _) = run(&root, &["facts", "import", ours2.to_str().unwrap(), "--by", "t", "--round", "1"]);
    assert_eq!(v["ok"], false, "{v}");
    let d = ok(&root, &["facts", "import", ours2.to_str().unwrap(), "--by", "t", "--round", "1", "--rerun"]);
    assert_eq!(d["sets"][0]["id"], "ours/nav/2026-12-19-r1-v2", "{d}");
}

#[test]
fn a_check_bundle_with_facts_records_fact_sets_with_their_evidence() {
    let (t, root) = ws();
    let sp = spec(t.path());
    let m1 = t.path().join("m1");
    bundle(&m1, (12, 140, 9), b"shot");
    write(&m1.join("files/nav-crop.png"), b"nav crop");
    let mut m: Value = serde_json::from_slice(&std::fs::read(m1.join("measured.json")).unwrap()).unwrap();
    m["facts"] = json!([
        { "item": "ours", "facet": "nav", "key": "top_bar.items", "value": ["Explore", "Me"], "at": "2026-12-19T10:00:05+07:00", "url": "http://localhost:5980/shop/explore",
          "evidence": { "crop": "files/nav-crop.png" } },
        { "item": "ours", "facet": "tokens", "key": "type.sizes", "value": [12, 14, 16], "confidence": "derived", "evidence": { "crop": "files/nav-crop.png" } }
    ]);
    write(&m1.join("measured.json"), serde_json::to_string(&m).unwrap().as_bytes());
    let d = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m1.to_str().unwrap(), "--by", "t", "--date", "2026-12-19"]);
    assert_eq!(d["facts"].as_array().unwrap().len(), 2, "{d}");
    let l = ok(&root, &["facts", "list", "--item", "ours"]);
    let nav = l["items"].as_array().unwrap().iter().find(|s| s["facet"] == "nav").unwrap().clone();
    assert!(nav["reproduce"].as_str().unwrap().contains("checks run"), "{nav}");
    let set: Value = serde_json::from_slice(&std::fs::read(root.join("reviews/facts/ours/nav/2026-12-19-r1.json")).unwrap()).unwrap();
    let f = &set["facts"][0];
    assert_eq!(f["confidence"], "observed");
    let refs: Vec<&str> = f["evidence"].as_array().unwrap().iter().map(|e| e["ref"].as_str().unwrap()).collect();
    assert!(refs.iter().any(|r| r.starts_with("evidence:")) && refs.iter().any(|r| r.starts_with("url:")), "{f}");
    assert_eq!(set["source"]["run"], "chk-design/demo/2026-12-19-r1-check");
}

fn snap_bundle(dir: &Path, page_body: &str, js_sha: Option<&str>, extra: bool) {
    bundle(dir, (12, 140, 18), b"PNG-snap");
    write(&dir.join("files/snap.har"), format!("{{\"log\":{{\"entries\":[],\"body\":\"{page_body}\"}}}}").as_bytes());
    let h = |s: &str| comparegraph_core::domain::actionlog::sha256_hex(s.as_bytes());
    let mut entries = vec![
        json!({ "method": "GET", "url": "https://site-b.example/", "status": 200, "mime": "text/html", "size": page_body.len(), "sha256": h(page_body) }),
        json!({ "method": "GET", "url": "https://site-b.example/app.js", "status": 200, "mime": "application/javascript", "size": 10, "sha256": js_sha }),
    ];
    if extra {
        entries.push(json!({ "method": "GET", "url": "https://site-b.example/api/markets", "status": 200, "mime": "application/json", "size": 5, "sha256": h("[1,2]") }));
    }
    let mut m: Value = serde_json::from_slice(&std::fs::read(dir.join("measured.json")).unwrap()).unwrap();
    m["snapshots"] = json!([{ "item": "siteb", "page": "explore", "viewport": "390x844", "theme": "light", "url": "https://site-b.example/",
        "at": "2026-12-19T10:00:05+07:00", "har": "files/snap.har", "shot": "files/explore-390.png", "entries": entries,
        "complete": js_sha.is_some(), "missing_bodies": if js_sha.is_some() { 0 } else { 1 } }]);
    write(&dir.join("measured.json"), serde_json::to_string_pretty(&m).unwrap().as_bytes());
}

#[test]
fn a_snapshot_is_stored_whole_and_a_diff_says_changed_same_or_unknown() {
    let (t, root) = ws();
    let sp = spec(t.path());
    let js = comparegraph_core::domain::actionlog::sha256_hex(b"js-1");
    // round 1 and round 2: the same page
    for (n, date) in [(1, "2026-12-18"), (2, "2026-12-19")] {
        let m = t.path().join(format!("s{n}"));
        snap_bundle(&m, "<html>home</html>", Some(&js), false);
        let d = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m.to_str().unwrap(), "--round", "next", "--by", "t", "--date", date]);
        assert_eq!(d["snapshots"][0]["snapshot_id"], format!("siteb--explore--390x844--{date}-r{n}"), "{d}");
    }
    let l = ok(&root, &["snapshot", "list", "--json"]);
    assert_eq!(l["snapshots"].as_array().unwrap().len(), 2, "{l}");
    assert_eq!(l["snapshots"][0]["har_held"], true, "the HAR is a blob in the store: {l}");
    let man: Value = serde_json::from_slice(&std::fs::read(root.join("reviews/evidence/snapshots/siteb--explore--390x844--2026-12-19-r2.json")).unwrap()).unwrap();
    assert!(man["parent_evidence_id"].as_str().unwrap().starts_with("ev_"), "{man}");
    assert!(man["evidence_id"].as_str().unwrap().len() >= 64, "{man}");
    assert!(man["reproduce"].as_str().unwrap().contains("checks run"), "{man}");
    let same = ok(&root, &["snapshot", "diff", "siteb", "explore@390x844", "--json"]);
    assert_eq!(same["verdict"], "same", "{same}");
    assert_eq!(same["counts"]["same"], 2);
    // round 3: the page changed and a request was added
    let m3 = t.path().join("s3");
    snap_bundle(&m3, "<html>home, new hero</html>", Some(&js), true);
    ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m3.to_str().unwrap(), "--round", "next", "--by", "t", "--date", "2026-12-20"]);
    let ch = ok(&root, &["snapshot", "diff", "siteb--explore--390x844--2026-12-20-r3", "--json"]);
    assert_eq!(ch["verdict"], "changed", "{ch}");
    assert_eq!(ch["document"], "changed");
    assert_eq!(ch["counts"]["added"], 1);
    assert_eq!(ch["a"]["snapshot_id"], "siteb--explore--390x844--2026-12-19-r2");
    // round 4: the same page as round 3 but the script's body was not captured: never `same`, `unknown`
    let m4 = t.path().join("s4");
    snap_bundle(&m4, "<html>home, new hero</html>", None, true);
    ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m4.to_str().unwrap(), "--round", "next", "--by", "t", "--date", "2026-12-21"]);
    let un = ok(&root, &["snapshot", "diff", "siteb", "explore@390x844", "--json"]);
    assert_eq!(un["verdict"], "unknown", "{un}");
    assert_eq!(un["counts"]["unknown"], 1);
    assert!(text(&root, &["snapshot", "diff", "siteb", "explore@390x844"]).contains("unknown"));
    // fewer than two snapshots of a page: refused, not guessed
    let (v, code) = run(&root, &["snapshot", "diff", "sitec", "explore@390x844"]);
    assert!(v["ok"] == false && code != 0, "{v}");
}

#[test]
fn a_value_measured_from_a_replayed_snapshot_says_so_in_its_limitations() {
    let (t, root) = ws();
    let sp = spec(t.path());
    let m = t.path().join("r");
    bundle(&m, (12, 140, 18), b"PNG-r");
    let mut b: Value = serde_json::from_slice(&std::fs::read(m.join("measured.json")).unwrap()).unwrap();
    b["contexts"][0]["replayed_from"] = json!("ours--explore--390x844--2026-12-18-r1");
    b["contexts"][0]["captured_at"] = json!("2026-12-18T10:00:00+07:00");
    write(&m.join("measured.json"), serde_json::to_string_pretty(&b).unwrap().as_bytes());
    let d = ok(&root, &["checks", "record", sp.to_str().unwrap(), "--measured", m.to_str().unwrap(), "--round", "1", "--by", "t", "--date", "2026-12-19"]);
    let man: Value = serde_json::from_slice(&std::fs::read(root.join(format!("reviews/evidence/runs/{}.json", d["run"].as_str().unwrap()))).unwrap()).unwrap();
    let cell = man["cells"].as_array().unwrap().iter().find(|c| c["item"] == "ours" && c["dimension"] == "first_px").unwrap();
    let lim = cell["limitations"].as_array().unwrap().iter().find(|l| l["code"] == "replayed_snapshot").unwrap_or_else(|| panic!("{cell}"));
    assert!(lim["detail"].as_str().unwrap().contains("ours--explore--390x844--2026-12-18-r1"), "{lim}");
    assert_eq!(man["contexts"][0]["replayed_from"], "ours--explore--390x844--2026-12-18-r1");
    let pm = man["cells"].as_array().unwrap().iter().find(|c| c["item"] == "siteb").unwrap();
    assert!(!pm["limitations"].as_array().unwrap().iter().any(|l| l["code"] == "replayed_snapshot"), "only the replayed subject: {pm}");
}

#[test]
fn a_fact_not_observed_on_either_side_compares_as_unknown_never_same_or_one_sided() {
    let (t, root) = ws();
    let ev = "url:http://localhost:5980/shop/explore";
    let a = facts_file(t.path(), "a.json", "ours", "real", "2026-12-19", json!([
        { "key": "mobile_bar.items", "value": null, "confidence": "derived", "evidence": [ev] },
        { "key": "account_menu.items", "value": null, "confidence": "derived", "evidence": [ev] },
        { "key": "search.present", "value": true, "evidence": [ev] }
    ]));
    let b = facts_file(t.path(), "b.json", "siteb", "real", "2026-12-18", json!([
        { "key": "account_menu.items", "value": null, "confidence": "inferred" },
        { "key": "search.present", "value": true, "evidence": ["url:https://site-b.example/"] }
    ]));
    ok(&root, &["facts", "import", a.to_str().unwrap(), "--by", "t"]);
    ok(&root, &["facts", "import", b.to_str().unwrap(), "--by", "t"]);
    let c = ok(&root, &["compare", "ours", "siteb", "--facet", "nav", "--json"]);
    let row = |k: &str| c["facets"][0]["rows"].as_array().unwrap().iter().find(|r| r["key"] == k).unwrap_or_else(|| panic!("{k}: {c}")).clone();
    assert_eq!(row("mobile_bar.items")["status"], "unknown", "not observed on ours, absent on theirs: {c}");
    assert_eq!(row("account_menu.items")["status"], "unknown", "two unobserved values are not the same: {c}");
    assert_eq!(row("search.present")["status"], "same");
}
