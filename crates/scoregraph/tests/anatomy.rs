//! Page anatomy: the ordered sections of a page type, theirs and ours side by side. A page-types file in the store
//! (`facts page-type`) maps URL patterns to a type (market-binary, sports-game, ...), so `checks import-rea` keys facts
//! `<type>.<fact>` and `compare` aligns a reference's market page with ours although their URLs differ. The `anatomy` facet
//! holds the section order, each section present or not, and the properties the accessibility tree shows (tabs, range pills,
//! ticket buttons and presets, comment composer). `compare --facet anatomy` reports, per page type, the order of both, what
//! only one has, the order differences, and the deliberate notes. The bundle is the REA fixture with two synthetic page
//! inspections added: a reference market page (site B) and ours.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// An accessibility tree from a compact outline: `(depth, role, name, states)`; depth 0 is under the root.
fn tree(rows: &[(usize, &str, &str, &[&str])]) -> Value {
    let mut nodes = vec![json!({ "node_id": "0", "parent_id": null, "role": "RootWebArea", "name": "page", "ignored": false, "states": [] })];
    let mut stack: Vec<String> = vec!["0".into()];
    for (i, (d, role, name, states)) in rows.iter().enumerate() {
        let id = format!("n{i}");
        stack.truncate(d + 1);
        let st: Vec<Value> = states.iter().map(|s| json!({ "name": s, "value": true })).collect();
        nodes.push(json!({ "node_id": id, "parent_id": stack[*d], "role": role, "name": name, "ignored": false, "states": st }));
        stack.push(id);
    }
    json!(nodes)
}

fn theirs() -> Value {
    tree(&[
        (0, "main", "", &[]),
        (1, "heading", "Will the river flood by June?", &[]),
        (1, "button", "Share", &[]),
        (1, "StaticText", "<1% chance", &[]),
        (1, "image", "Price chart", &[]),
        (2, "StaticText", "0%", &[]),
        (2, "StaticText", "50%", &[]),
        (2, "StaticText", "100%", &[]),
        (1, "tablist", "Select chart window", &[]),
        (2, "tab", "1H", &[]),
        (2, "tab", "1D", &[]),
        (2, "tab", "1W", &[]),
        (2, "tab", "ALL", &["selected"]),
        (1, "button", "Order Book", &[]),
        (2, "heading", "Order Book", &[]),
        (1, "tablist", "Market information", &[]),
        (2, "tab", "Rules", &["selected"]),
        (2, "tab", "Market Context", &[]),
        (1, "tabpanel", "Rules", &[]),
        (2, "StaticText", "Resolution Source", &[]),
        (1, "generic", "", &[]),
        (2, "heading", "Comments(414)", &[]),
        (3, "button", "Comments(414)", &[]),
        (2, "heading", "Top Holders", &[]),
        (3, "button", "Top Holders", &[]),
        (2, "heading", "Positions", &[]),
        (3, "button", "Positions", &[]),
        (2, "heading", "Activity", &[]),
        (3, "button", "Activity", &[]),
        (1, "textbox", "Add a comment...", &[]),
        (1, "button", "Post", &["disabled"]),
        (1, "button", "Newest", &[]),
        (1, "heading", "Frequently Asked Questions", &[]),
        (1, "heading", "What is this market?", &[]),
        (2, "button", "What is this market?", &[]),
        (1, "heading", "How is it resolved?", &[]),
        (2, "button", "How is it resolved?", &[]),
        (0, "radiogroup", "Side", &[]),
        (1, "radio", "Buy", &["checked"]),
        (1, "radio", "Sell", &[]),
        (0, "button", "Market", &["hasPopup"]),
        (0, "radiogroup", "Outcome", &[]),
        (1, "radio", "Yes 0.3¢", &[]),
        (1, "radio", "No 99.8¢", &[]),
        (0, "textbox", "Amount", &[]),
        (0, "button", "+$1", &[]),
        (0, "button", "+$10", &[]),
        (0, "button", "Trade", &[]),
        (0, "link", "Index perps", &[]),
        (0, "button", "All", &[]),
        (0, "link", "Another market?", &[]),
    ])
}

fn ours() -> Value {
    tree(&[
        (0, "main", "", &[]),
        (1, "heading", "Will the new bridge open by May?", &[]),
        (1, "button", "Share this question", &[]),
        (1, "StaticText", "80", &[]),
        (1, "StaticText", "chance", &[]),
        (1, "group", "Time range", &[]),
        (2, "button", "1D", &["pressed"]),
        (2, "button", "1W", &[]),
        (2, "button", "All", &[]),
        (1, "image", "Price of Yes over time: from 50 to 80", &[]),
        (1, "group", "", &[]),
        (2, "DisclosureTriangle", "Rules City transport office", &[]),
        (1, "tablist", "", &[]),
        (2, "tab", "Analysis", &["selected"]),
        (2, "tab", "Comments", &[]),
        (2, "tab", "Activity", &[]),
        (1, "complementary", "", &[]),
        (2, "region", "Your call", &[]),
        (3, "heading", "Your call", &[]),
        (3, "button", "Yes 80 +8 today", &[]),
        (3, "button", "No 20 -8 today", &[]),
        (3, "spinbutton", "Points to spend", &[]),
        (3, "button", "10 points", &[]),
        (3, "button", "25 points", &[]),
        (3, "button", "Max", &[]),
        (3, "button", "Back Yes", &[]),
        (2, "region", "Related", &[]),
        (3, "heading", "Related", &[]),
        (3, "link", "Will the ferry run in winter?", &[]),
    ])
}

/// The fixture's page inspection, re-aimed at another URL and given another accessibility tree.
fn inspection(base: &Value, id: char, url: &str, nodes: Value) -> Value {
    let mut r = base.clone();
    let origin = url.split('/').take(3).collect::<Vec<_>>().join("/");
    r["evidence_id"] = json!(format!("ev_{}", id.to_string().repeat(64)));
    r["subject"]["identity"]["url"] = json!(url);
    r["subject"]["identity"]["origin"] = json!(origin);
    r["normalized_result"]["target"]["url"] = json!(url);
    r["normalized_result"]["accessibility"]["nodes"] = nodes;
    r["normalized_result"]["accessibility"]["text_capture"]["status"] = json!("included");
    r
}

fn bundle(dir: &Path) -> PathBuf {
    let mut v: Value = serde_json::from_slice(&std::fs::read(fixture()).unwrap()).unwrap();
    let insp = v["records"].as_array().unwrap().iter().find(|r| r["predicate_type"] == "rea.web-page-inspection").unwrap().clone();
    let r = v["records"].as_array_mut().unwrap();
    r.retain(|x| x["predicate_type"] != "rea.web-page-inspection" && x["predicate_type"] != "rea.web-screenshot");
    r.push(inspection(&insp, 'a', "https://ref.example/event/river-flood-by-june", theirs()));
    r.push(inspection(&insp, 'b', "http://localhost:5980/item/g-bridge-7", ours()));
    let p = dir.join("session.json");
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    p
}

fn setup() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let b = bundle(t.path());
    ok(&root, &["facts", "page-type", "--item", "ref", "--pattern", "https://ref.example/event/river-*", "--type", "market-binary", "--by", "t"]);
    ok(&root, &["facts", "page-type", "--item", "ours", "--pattern", "*/item/g-*", "--type", "market-binary", "--by", "t"]);
    ok(&root, &["checks", "import-rea", b.to_str().unwrap(), "--origin", "https://ref.example=ref", "--origin", "http://localhost:5980=ours", "--by", "t", "--date", "2026-12-19", "--rea-version", "7.2.0"]);
    (t, root)
}

#[test]
fn page_types_align_ours_and_theirs_by_type_and_keep_old_keys_readable() {
    let (_t, root) = setup();
    let c = ok(&root, &["compare", "ours", "ref", "--facet", "layout", "--json"]);
    let rows = c["facets"][0]["rows"].as_array().unwrap();
    let row = rows.iter().find(|r| r["key"] == "market-binary.regions.main").unwrap_or_else(|| panic!("typed key missing: {c}"));
    assert_eq!(row["status"], "same", "both sides have one main landmark: {row}");
    assert!(!rows.iter().any(|r| r["status"] == "only_a" && r["key"].as_str().unwrap().starts_with("market-binary.")), "the market page aligns: {c}");
    // a bad type is refused by name; a page no pattern matches keeps its `<page>.<viewport>.` key
    let (e, _) = run(&root, &["facts", "page-type", "--pattern", "*/x", "--type", "casino", "--by", "t"]);
    assert_eq!(e["ok"], false, "{e}");
    let list = ok(&root, &["facts", "page-types"]);
    assert_eq!(list["items"].as_array().unwrap().len(), 2, "{list}");
}

#[test]
fn anatomy_compares_section_order_presence_properties_and_deliberate_notes() {
    let (_t, root) = setup();
    ok(&root, &["facts", "deliberate", "--facet", "anatomy", "--key", "*.order-book.present", "--reason", "kept on purpose: no real money", "--by", "t"]);
    let c = ok(&root, &["compare", "ours", "ref", "--facet", "anatomy", "--json"]);
    let a = c["anatomy"].as_array().unwrap_or_else(|| panic!("no anatomy summary: {c}"));
    let mb = a.iter().find(|x| x["page_type"] == "market-binary").unwrap_or_else(|| panic!("{c}"));
    assert_eq!(mb["theirs"], json!(["title", "chance", "chart", "order-book", "rules|context", "comments|holders|positions|activity", "faq", "ticket", "perps", "related"]), "{mb}");
    assert_eq!(mb["ours"], json!(["title", "chance", "chart", "rules", "context|comments|activity", "ticket", "related"]), "{mb}");
    assert_eq!(mb["only_theirs"], json!(["faq", "holders", "order-book", "perps", "positions"]), "{mb}");
    assert_eq!(mb["only_ours"], json!([]), "{mb}");
    assert!(mb["order"].as_str().unwrap().starts_with("theirs: title → chance → chart → order-book → rules|context"), "{mb}");
    // order: ours puts context in the comments group, theirs beside rules
    assert!(mb["order_differences"].as_array().unwrap().iter().any(|d| d.as_str().unwrap().contains("context")), "{mb}");
    // deliberate, by a key pattern that holds for every page type
    let ob = mb["sections"].as_array().unwrap().iter().find(|s| s["section"] == "order-book").unwrap();
    assert_eq!(ob["status"], "deliberate", "{ob}");
    assert!(ob["reason"].as_str().unwrap().contains("no real money"), "{ob}");
    // the properties of a section kept out on purpose are not gaps either
    assert!(ob["properties"].as_array().unwrap().iter().all(|x| x["status"] == "deliberate"), "{ob}");
    // properties: theirs' rules are a tab open by default, ours a closed disclosure; range pills; ticket presets
    let rows = c["facets"][0]["rows"].as_array().unwrap();
    let r = |k: &str| rows.iter().find(|x| x["key"] == k).unwrap_or_else(|| panic!("{k} not in {c}")).clone();
    assert_eq!(r("market-binary.rules.control")["a"], "disclosure");
    assert_eq!(r("market-binary.rules.control")["b"], "tab");
    assert_eq!(r("market-binary.rules.selected_by_default")["b"], true);
    assert_eq!(r("market-binary.chart.ranges")["b"], json!(["1H", "1D", "1W", "ALL"]));
    assert_eq!(r("market-binary.chart.ranges")["a"], json!(["1D", "1W", "All"]));
    assert_eq!(r("market-binary.chart.y_axis")["b"], json!(["0%", "50%", "100%"]));
    assert_eq!(r("market-binary.ticket.presets")["b"], json!(["+$1", "+$10"]));
    assert_eq!(r("market-binary.ticket.presets")["a"], json!(["10 points", "25 points", "Max"]));
    assert_eq!(r("market-binary.ticket.sides")["b"], json!(["Buy", "Sell"]));
    assert_eq!(r("market-binary.comments.composer")["b"], "Add a comment...");
    assert_eq!(r("market-binary.comments.post_disabled_when_empty")["b"], true);
    assert_eq!(r("market-binary.comments.count_in_label")["b"], 414);
    assert_eq!(r("market-binary.faq.questions")["b"], 2);
    assert_eq!(r("market-binary.faq.present")["a"], false);
    assert_eq!(r("market-binary.faq.present")["a_confidence"], "derived", "absence is derived, never observed");
    // every anatomy fact says what passive inspection cannot see
    let set = ok(&root, &["facts", "list", "--item", "ref", "--facet", "anatomy"]);
    assert_eq!(set["items"].as_array().unwrap().len(), 1, "{set}");
    // the text report names the order of both sides
    let o = Command::new(env!("CARGO_BIN_EXE_scoregraph")).arg("--root").arg(&root).args(["compare", "ours", "ref", "--facet", "anatomy"]).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("market-binary") && text.contains("theirs: title → chance") && text.contains("ours:   title → chance"), "{text}");
    assert!(text.contains("kept: kept on purpose"), "{text}");
    // gaps --facets carries the same per-type summary
    let g = ok(&root, &["gaps", "--facets", "--ours", "ours", "--refs", "ref", "--json"]);
    assert!(g["anatomy"].as_array().unwrap().iter().any(|x| x["page_type"] == "market-binary"), "{g}");
}
