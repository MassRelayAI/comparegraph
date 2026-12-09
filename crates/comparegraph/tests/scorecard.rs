//! `scorecard`: one row per product surface of a surface registry (id, product, kind, path prefixes, rubrics), with the
//! latest claims placed on it by their cited paths (counted by surface tag and by the verdict the surface rule gives) and
//! the latest scored review of each rubric the registry names. Read only: it never writes a claim, a score or a row.
mod common;
use common::{add_shop, cc, err, ok, shop_csv, shop_import, shop_rubric, Ws};
use serde_json::Value;
use std::path::{Path, PathBuf};

const REGISTRY: &str = "id,product,kind,paths,rubrics,items,note\n\
cart,shop,web,src/cart,shop-review,checkout,the cart screens\n\
ui,shop,native,src/ui,,,\n\
billing,shop,api,src/billing,,,\"no claims yet, no review\"\n";

/// A workspace with repo `shop` built, the shop rubric and one imported run (round 1), and claims on `shop` in three
/// folders: a real web claim and an untagged one in src/cart, a sample and a mockup claim in src/ui.
fn setup() -> (Ws, tempfile::TempDir, PathBuf) {
    let ws = Ws::new();
    let (_dir, sha) = add_shop(&ws);
    ok(ws.root(), &["build", "shop"]);
    let work = tempfile::tempdir().unwrap();
    let csv = shop_csv(work.path(), &sha);
    ok(ws.root(), &["reviews", "rubric", "add", shop_rubric().to_str().unwrap(), "--by", "t"]);
    let c = csv.to_string_lossy().into_owned();
    ok(ws.root(), &shop_import(&c));
    let claim = |f: &str, v: &str, at: &str, extra: &[&str]| {
        let mut a = vec!["claim", "shop", f, v, "--author", "t", "--at", at, "--no-reach"];
        a.extend_from_slice(extra);
        ok(ws.root(), &a);
    };
    claim("routing.retry", "has", "src/cart/checkout.py:3-5", &["--layer", "web", "--surface", "real"]);
    claim("memory.recall", "partial", "src/cart/util.py:1-2", &[]);
    claim("routing.retry", "has", "src/ui/render.py:5-6", &["--layer", "phone", "--surface", "sample"]);
    claim("memory.recall", "has", "src/ui/render.py:1-2", &["--layer", "web", "--surface", "mockup"]);
    let reg = work.path().join("surfaces.csv");
    std::fs::write(&reg, REGISTRY).unwrap();
    (ws, work, reg)
}
fn surface<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["data"]["surfaces"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap_or_else(|| panic!("no surface {id}: {v}"))
}
fn sc(root: &Path, reg: &Path, extra: &[&str]) -> Value {
    let mut a = vec!["scorecard", "--registry", reg.to_str().unwrap(), "--repo", "shop"];
    a.extend_from_slice(extra);
    ok(root, &a)
}

#[test]
fn each_surface_gets_its_claims_by_tag_and_verdict_and_its_latest_review() {
    let (ws, _w, reg) = setup();
    let v = sc(ws.root(), &reg, &[]);
    assert_eq!(v["verb"], "scorecard");
    assert_eq!(v["evidence"]["confidence"], "inferred", "scores are a juror's: {v}");
    let d = &v["data"];
    assert_eq!(d["repo"], "shop");
    assert_eq!(d["summary"]["surfaces"], 3);
    assert_eq!(d["summary"]["claims"], 4);
    assert_eq!(d["summary"]["placed"], 4);
    assert_eq!(d["summary"]["unmapped"], 0);
    assert_eq!(d["summary"]["without_claims"], serde_json::json!(["billing"]));
    assert_eq!(d["summary"]["without_review"], serde_json::json!(["billing", "ui"]));

    let cart = surface(&v, "cart");
    assert_eq!(cart["product"], "shop");
    assert_eq!(cart["kind"], "web");
    assert_eq!(cart["paths"], serde_json::json!(["src/cart"]));
    assert_eq!(cart["claims"]["total"], 2);
    assert_eq!(cart["claims"]["by_tag"]["real"], 1);
    assert_eq!(cart["claims"]["by_tag"]["untagged"], 1);
    assert_eq!(cart["claims"]["by_verdict"]["has"], 1);
    assert_eq!(cart["claims"]["by_verdict"]["partial"], 1);
    assert_eq!(cart["claims"]["families"], serde_json::json!(["fam"]));
    let rv = cart["reviews"].as_array().unwrap();
    assert_eq!(rv.len(), 1, "{cart}");
    assert_eq!(rv[0]["rubric"], "shop-review");
    assert_eq!(rv[0]["run"], "shop-review/shop/2026-12-08-r1-jury-a");
    assert_eq!(rv[0]["round"], 1);
    assert_eq!(rv[0]["date"], "2026-12-08");
    assert_eq!(rv[0]["sha"].as_str().unwrap().len(), 40);
    // only the registry's item (checkout); scores as the juror gave them, targets from the rubric
    let cells = rv[0]["cells"].as_array().unwrap();
    assert!(cells.iter().all(|c| c["item"] == "checkout"), "{cells:?}");
    let cell = |dim: &str| cells.iter().find(|c| c["dimension"] == dim).unwrap().clone();
    assert_eq!(cell("layout")["score"], 6);
    assert_eq!(cell("layout")["target"], 8);
    assert_eq!(cell("layout")["below_target"], true);
    assert_eq!(cell("copy")["score"], 9);
    assert_eq!(cell("copy")["below_target"], false);
    assert_eq!(cell("speed")["status"], "missing");
    assert_eq!(rv[0]["below_target"], 2, "layout 6<8 and a11y 4<7: {rv:?}");

    // the surface rule of matrix: sample reads partial, mockup reads none
    let ui = surface(&v, "ui");
    assert_eq!(ui["kind"], "native");
    assert_eq!(ui["claims"]["total"], 2);
    assert_eq!(ui["claims"]["by_tag"]["sample"], 1);
    assert_eq!(ui["claims"]["by_tag"]["mockup"], 1);
    assert_eq!(ui["claims"]["by_verdict"]["partial"], 1);
    assert_eq!(ui["claims"]["by_verdict"]["none"], 1);
    assert_eq!(ui["claims"]["by_verdict"]["has"], 0);
    assert_eq!(ui["reviews"], serde_json::json!([]));

    let billing = surface(&v, "billing");
    assert_eq!(billing["claims"]["total"], 0);
    assert_eq!(billing["note"], "no claims yet, no review");
}

#[test]
fn features_lists_each_claim_beside_its_surface_and_surface_filters() {
    let (ws, _w, reg) = setup();
    let v = sc(ws.root(), &reg, &["--surface", "ui", "--features"]);
    let s = v["data"]["surfaces"].as_array().unwrap();
    assert_eq!(s.len(), 1);
    let f = s[0]["features"].as_array().unwrap();
    assert_eq!(f.len(), 2, "{f:?}");
    let row = f.iter().find(|r| r["layer"] == "phone").unwrap();
    assert_eq!(row["family"], "fam");
    assert_eq!(row["feature"], "routing.retry");
    assert_eq!(row["surface_tag"], "sample");
    assert_eq!(row["verdict"], "has");
    assert_eq!(row["effective"], "partial");
    assert_eq!(row["paths"], serde_json::json!(["src/ui/render.py"]));
    // without --features no feature rows
    let v = sc(ws.root(), &reg, &[]);
    assert!(surface(&v, "ui").get("features").is_none());
    err(ws.root(), &["scorecard", "--registry", reg.to_str().unwrap(), "--repo", "shop", "--surface", "nope"], "not_found");
}

#[test]
fn a_path_goes_to_the_longest_prefix_and_unplaced_claims_are_listed() {
    let (ws, w, _reg) = setup();
    let reg = w.path().join("two.csv");
    std::fs::write(&reg, "id,product,kind,paths\napp,shop,web,src\ncart,shop,web,src/cart/\n").unwrap();
    let v = sc(ws.root(), &reg, &[]);
    assert_eq!(surface(&v, "cart")["claims"]["total"], 2);
    assert_eq!(surface(&v, "app")["claims"]["total"], 2, "src/ui claims fall to the shorter prefix");
    let reg = w.path().join("one.csv");
    std::fs::write(&reg, "id,product,kind,paths\ncart,shop,web,src/cart\n").unwrap();
    let v = sc(ws.root(), &reg, &[]);
    assert_eq!(v["data"]["summary"]["unmapped"], 2);
    assert_eq!(v["data"]["unmapped"], serde_json::json!(["src/ui/render.py"]));
}

#[test]
fn the_latest_round_wins_and_a_superseded_run_is_not_shown() {
    let (ws, w, reg) = setup();
    let sha = std::fs::read_to_string(w.path().join("scores.csv")).unwrap();
    let r2 = w.path().join("r2");
    std::fs::create_dir_all(&r2).unwrap();
    std::fs::write(r2.join("scores.csv"), sha.replacen("checkout,layout,6", "checkout,layout,8", 1)).unwrap();
    let c = r2.join("scores.csv").to_string_lossy().into_owned();
    let mut a = shop_import(&c);
    a.extend_from_slice(&["--round", "2", "--supersedes", "shop-review/shop/2026-12-08-r1-jury-a"]);
    ok(ws.root(), &a);
    let v = sc(ws.root(), &reg, &[]);
    let rv = surface(&v, "cart")["reviews"].as_array().unwrap().clone();
    assert_eq!(rv.len(), 1);
    assert_eq!(rv[0]["round"], 2);
    let layout = rv[0]["cells"].as_array().unwrap().iter().find(|c| c["dimension"] == "layout").unwrap().clone();
    assert_eq!(layout["score"], 8);
    assert_eq!(layout["below_target"], false);
    // a later round that names no run it supersedes still wins over the earlier ones
    std::fs::write(r2.join("scores.csv"), sha.replacen("checkout,layout,6", "checkout,layout,7", 1)).unwrap();
    let mut a = shop_import(&c);
    a.extend_from_slice(&["--round", "3"]);
    ok(ws.root(), &a);
    let v = sc(ws.root(), &reg, &[]);
    let rv = surface(&v, "cart")["reviews"].as_array().unwrap().clone();
    assert_eq!(rv[0]["round"], 3, "{rv:?}");
}

#[test]
fn a_bad_registry_is_refused_with_the_line() {
    let (ws, w, _reg) = setup();
    for (body, needle) in [
        ("id,product,paths\ncart,shop,src/cart\n", "kind"),
        ("id,product,kind,paths\ncart,shop,tablet,src/cart\n", "kind"),
        ("id,product,kind,paths\ncart,shop,web,src/cart\ncart,shop,web,src/ui\n", "duplicate"),
        ("id,product,kind,paths\nCart!,shop,web,src/cart\n", "id"),
        ("id,product,kind,paths\ncart,shop,web,\n", "paths"),
        ("id,product,kind,paths\ncart,shop,web,../etc\n", "paths"),
    ] {
        let reg = w.path().join("bad.csv");
        std::fs::write(&reg, body).unwrap();
        let v = err(ws.root(), &["scorecard", "--registry", reg.to_str().unwrap(), "--repo", "shop"], "invalid_arguments");
        assert!(v["error"]["message"].as_str().unwrap().contains(needle), "{body}: {v}");
    }
}

#[test]
fn scorecard_writes_nothing_and_leaves_matrix_and_claims_unchanged() {
    let (ws, _w, reg) = setup();
    let m0 = ok(ws.root(), &["matrix", "fam"])["data"].clone();
    let c0 = ok(ws.root(), &["claims", "--repo", "shop"])["data"].clone();
    let before = ws.store_bytes();
    let out = cc(ws.root()).args(["scorecard", "--registry", reg.to_str().unwrap(), "--repo", "shop", "--features"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(ws.store_bytes(), before, "scorecard wrote to the store");
    assert_eq!(ok(ws.root(), &["matrix", "fam"])["data"], m0);
    assert_eq!(ok(ws.root(), &["claims", "--repo", "shop"])["data"], c0);
}
