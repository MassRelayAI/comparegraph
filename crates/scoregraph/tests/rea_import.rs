//! REA as an optional evidence provider: `checks import-rea BUNDLE` reads a REA evidence bundle (fixtures/rea: the record
//! structure of a REA 7.2.0 export, evidence_format 2, with a synthetic demo shop as its page) and derives fact sets whose evidence is
//! REA's own `ev_` ids, with REA's authority, confidence and limitations, and a manifest naming the REA version and the bundle's
//! sha256. A bundle format it does not know is refused by name. No browser, no REA install needed.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const INSPECTION: &str = "ev_98cb8ce26e18e117b985fc56dd7f558e95ba17ba314811c0e0ba7a5003687e17";
const SCREENSHOT: &str = "ev_80df175cb43bbfe124b458ca323ff87c9d2b97c0a2773f827eb37f3f95fb8bdd";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rea/demo-shop.bundle.json")
}
fn run(root: &Path, args: &[&str]) -> (Value, i32) {
    let o = Command::new(env!("CARGO_BIN_EXE_scoregraph")).arg("--root").arg(root).args(args).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: not an envelope ({e}): {text}"));
    (v, o.status.code().unwrap())
}
fn ok(root: &Path, args: &[&str]) -> Value {
    let (v, code) = run(root, args);
    assert!(v["ok"] == true && code == 0, "{args:?}: exit {code}: {v}");
    v["data"].clone()
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn fact<'a>(set: &'a Value, key: &str) -> &'a Value {
    set["facts"].as_array().unwrap().iter().find(|f| f["key"] == key).unwrap_or_else(|| panic!("{key} not in {set}"))
}
fn ids(f: &Value) -> Vec<String> {
    f["evidence"].as_array().unwrap().iter().map(|e| e["evidence_id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_rea_bundle_imports_as_fact_sets_citing_reas_evidence_ids() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let b = fixture();
    let d = ok(&root, &["checks", "import-rea", b.to_str().unwrap(), "--item", "ours", "--by", "t", "--date", "2026-12-19", "--rea-version", "7.2.0"]);
    let sets: Vec<String> = d["sets"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect();
    assert!(sets.contains(&"ours/nav/2026-12-19-r1".to_string()) && sets.contains(&"ours/layout/2026-12-19-r1".to_string()), "{d}");

    // nav: the menus REA's accessibility capture saw, each fact citing the inspection by REA's own id
    let nav = read(&root.join("reviews/facts/ours/nav/2026-12-19-r1.json"));
    let main = fact(&nav, "explore.492x718.nav.main.items");
    assert_eq!(main["value"], json!(["Explore", "Lessons", "Help", "Forum", "Account"]), "{main}");
    assert!(ids(main).contains(&INSPECTION.to_string()), "{main}");
    assert_eq!(main["authority"], "external-service", "REA's authority, not ours: {main}");
    assert_eq!(main["confidence"], "observed");
    assert_eq!(fact(&nav, "explore.492x718.nav_regions.count")["value"], 2);
    assert_eq!(fact(&nav, "explore.492x718.search.present")["value"], true);
    // REA's limitations are carried, as data
    assert!(main["limitations"].to_string().contains("Observation starts when REA attaches"), "{main}");
    assert!(nav["evidence_links"].as_array().unwrap().iter().any(|x| x == INSPECTION), "{nav}");

    // layout: landmarks from the inspection, the viewport from the screenshot record (its own id)
    let lay = read(&root.join("reviews/facts/ours/layout/2026-12-19-r1.json"));
    assert_eq!(fact(&lay, "explore.492x718.regions.main")["value"], 1);
    assert_eq!(fact(&lay, "explore.492x718.regions.nav")["value"], 2);
    let vp = fact(&lay, "explore.492x718.viewport");
    assert_eq!(vp["value"], "492x718");
    assert!(ids(vp).contains(&SCREENSHOT.to_string()), "{vp}");
    assert_eq!(lay["source"]["kind"], "rea-import");

    // the manifest: REA's version and format, the bundle's sha256, every record mapped or said why not
    let sha = comparegraph_core::domain::actionlog::sha256_hex(&std::fs::read(&b).unwrap());
    assert_eq!(d["manifest"]["bundle"]["sha256"], sha, "{d}");
    let m = read(&root.join(format!("reviews/evidence/rea/{sha}-ours.json")));
    assert_eq!(m["schema"], "rea-import/1");
    assert_eq!(m["rea_version"], "7.2.0");
    assert_eq!(m["evidence_format"], 2);
    assert_eq!(m["records"].as_array().unwrap().len(), 4, "{m}");
    let rec = |id_prefix: &str| m["records"].as_array().unwrap().iter().find(|r| r["evidence_id"].as_str().unwrap().starts_with(id_prefix)).unwrap().clone();
    assert_eq!(rec(&INSPECTION[..14])["mapped"], true);
    let list = rec("ev_61a5458b085");
    assert_eq!(list["mapped"], false);
    assert!(list["reason"].as_str().is_some_and(|r| !r.is_empty()), "{list}");

    // the same bundle again: nothing new, nothing rewritten
    let again = ok(&root, &["checks", "import-rea", b.to_str().unwrap(), "--item", "ours", "--by", "t", "--date", "2026-12-19", "--round", "1", "--rea-version", "7.2.0"]);
    assert!(again["sets"].as_array().unwrap().iter().all(|s| s["status"] == "unchanged"), "{again}");

    // compare reads them like any other fact set
    let c = ok(&root, &["compare", "ours", "ours", "--facet", "nav", "--json"]);
    assert!(c["facets"][0]["rows"].as_array().unwrap().iter().all(|r| r["status"] == "same"), "{c}");
}

#[test]
fn a_bundle_format_it_does_not_know_is_refused_by_name() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut v = read(&fixture());
    v["evidence_format"] = json!(3);
    let p = t.path().join("future.json");
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    let (e, code) = run(&root, &["checks", "import-rea", p.to_str().unwrap(), "--item", "ours", "--by", "t"]);
    assert!(e["ok"] == false && code != 0, "{e}");
    let msg = e["error"]["message"].as_str().unwrap();
    assert!(msg.contains("evidence_format 3") && msg.contains('2'), "{msg}");
    // not a REA bundle at all
    let q = t.path().join("other.json");
    std::fs::write(&q, b"{\"records\": []}").unwrap();
    let (e, _) = run(&root, &["checks", "import-rea", q.to_str().unwrap(), "--item", "ours", "--by", "t"]);
    assert_eq!(e["ok"], false, "{e}");
    assert!(!root.join("reviews/facts").exists(), "a refused bundle writes nothing");
}

/// A REA session can hold several sites (an agent captured ours and a reference in one session). `--origin ORIGIN=ITEM` splits
/// the records by subject; a record of an origin no rule names is listed, unmapped, with the reason; two inspections of the
/// same subject, page and viewport keep the later one and say which superseded which.
#[test]
fn a_bundle_of_several_sites_is_split_by_origin_and_never_merged() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut v = read(&fixture());
    let recs = v["records"].as_array().unwrap().clone();
    let insp = recs.iter().find(|r| r["predicate_type"] == "rea.web-page-inspection").unwrap().clone();
    let mut other = insp.clone();
    other["evidence_id"] = json!(format!("ev_{}", "a".repeat(64)));
    other["subject"]["identity"]["url"] = json!("https://ref.example/markets");
    other["subject"]["identity"]["origin"] = json!("https://ref.example");
    other["normalized_result"]["target"]["url"] = json!("https://ref.example/markets");
    let mut stray = other.clone();
    stray["evidence_id"] = json!(format!("ev_{}", "b".repeat(64)));
    stray["subject"]["identity"]["url"] = json!("https://stray.example/");
    stray["normalized_result"]["target"]["url"] = json!("https://stray.example/");
    let mut older = insp.clone();
    older["evidence_id"] = json!(format!("ev_{}", "c".repeat(64)));
    older["normalized_result"]["capture_window"]["ended_at"] = json!("2026-12-19T01:00:00.000Z");
    let r = v["records"].as_array_mut().unwrap();
    r.push(other);
    r.push(stray);
    r.push(older);
    let p = t.path().join("session.json");
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    let d = ok(&root, &["checks", "import-rea", p.to_str().unwrap(), "--origin", "http://localhost:8080=ours", "--origin", "https://ref.example=ref", "--by", "t", "--date", "2026-12-19", "--rea-version", "7.2.0"]);
    let sets: Vec<String> = d["sets"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect();
    assert!(sets.contains(&"ours/nav/2026-12-19-r1".to_string()) && sets.contains(&"ref/nav/2026-12-19-r1".to_string()), "{d}");
    let refnav = read(&root.join("reviews/facts/ref/nav/2026-12-19-r1.json"));
    assert!(ids(fact(&refnav, "markets.-.nav_regions.count")).contains(&format!("ev_{}", "a".repeat(64))), "{refnav}");
    let rows = d["manifest"]["records"].as_array().unwrap();
    let row = |c: &str| rows.iter().find(|x| x["evidence_id"] == format!("ev_{}", c.repeat(64))).unwrap().clone();
    assert_eq!(row("b")["mapped"], false);
    assert!(row("b")["reason"].as_str().unwrap().contains("https://stray.example"), "{}", row("b"));
    assert_eq!(row("c")["mapped"], false);
    assert!(row("c")["reason"].as_str().unwrap().contains(INSPECTION), "superseded by the later capture: {}", row("c"));
    assert_eq!(d["manifest"]["items"], json!(["ours", "ref"]));
    // neither --item nor --origin: refused
    let (e, _) = run(&root, &["checks", "import-rea", p.to_str().unwrap(), "--by", "t"]);
    assert_eq!(e["ok"], false, "{e}");
}
