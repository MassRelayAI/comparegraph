//! Parity on every level: ten questions a team asks when it matches a reference product screen by screen, each answered from
//! stored facts by one command (`facts query`, `compare`, `facts changes`, `facts register`). The subjects are synthetic: `ours`
//! and a made-up reference site `refsite`. What the questions need beyond plain key/value facts:
//! - facts of one subject and facet from several sources combine (a taxonomy import does not hide the capture's nav);
//! - a fact may carry a `viewport`, a `state` and a `variant` (a combination such as `buy+limit`), so the same element is one fact
//!   per phone/desktop, per guest/signed-in, per ticket combination, compared cell by cell;
//! - a `position` (region, column, order, fold) says where an element sits;
//! - the `rules` facet holds minimums, limits, fees and settlement, each with its source;
//! - an authored `status` and `reason` on our fact, and deliberate declarations, say where we differ on purpose;
//! - every fact keeps its observed time, so `facts changes` shows what changed since a date or since our last capture.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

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
fn text(root: &Path, args: &[&str]) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_scoregraph")).arg("--root").arg(root).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stdout));
    String::from_utf8(o.stdout).unwrap()
}
fn ws() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    (t, root)
}
/// Write a `fact-import/1` file and import it.
fn import(root: &Path, name: &str, v: Value) -> Value {
    let p = root.join(format!("{name}.json"));
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    ok(root, &["facts", "import", p.to_str().unwrap(), "--by", "t"])
}
fn with_source(mut v: Value, id: &str) -> Value {
    v["source_id"] = json!(id);
    v
}
fn set(item: &str, facet: &str, date: &str, facts: Value) -> Value {
    json!({ "schema": "fact-import/1", "item": item, "facet": facet, "tag": "real", "date": date, "source": "synthetic", "facts": facts })
}
fn items(v: &Value) -> Vec<Value> {
    v["items"].as_array().unwrap_or_else(|| panic!("no items: {v}")).clone()
}
const SHOT: &str = "file:shots/market-desktop.png";

fn header_nav(root: &Path) {
    import(root, "ref-nav", set("refsite", "nav", "2026-12-10", json!([
        { "key": "top_bar.search", "value": { "label": "Search", "target": null }, "position": { "region": "header", "order": 3 }, "evidence": [SHOT] },
        { "key": "top_bar.logo", "value": { "label": "Logo", "target": "/" }, "position": { "region": "header", "order": 1 }, "evidence": [SHOT] },
        { "key": "top_bar.markets", "value": { "label": "Markets", "target": "/markets" }, "position": { "region": "header", "order": 2 }, "evidence": [SHOT] },
        { "key": "top_bar.login", "value": { "label": "Log in", "target": "/login" }, "position": { "region": "header", "order": 4 }, "state": "guest", "evidence": [SHOT] },
        { "key": "top_bar.balance", "value": { "label": "Balance", "target": "/portfolio" }, "position": { "region": "header", "order": 4 }, "state": "signed_in", "evidence": [SHOT] },
        { "key": "footer.links", "value": ["About", "Terms"], "position": { "region": "footer", "order": 1 }, "evidence": [SHOT] }
    ])));
}

#[test]
fn q1_their_top_bar_items_in_order_with_targets() {
    let (_t, root) = ws();
    header_nav(&root);
    // a taxonomy study of the same subject and facet, from another source, recorded later
    import(&root, "ref-tax", set("refsite", "nav", "2026-12-11", json!([
        { "key": "taxonomy.event.e1.categories", "value": ["Politics", "Elections"], "evidence": ["url:https://refsite.example/api/events/e1"] }
    ])));
    let d = ok(&root, &["facts", "query", "--item", "refsite", "--facet", "nav", "--region", "header", "--state", "guest", "--json"]);
    let rows = items(&d);
    let labels: Vec<&str> = rows.iter().map(|r| r["value"]["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Logo", "Markets", "Search", "Log in"], "in position order, state-less facts included: {d}");
    let targets: Vec<&Value> = rows.iter().map(|r| &r["value"]["target"]).collect();
    assert_eq!(targets, [&json!("/"), &json!("/markets"), &Value::Null, &json!("/login")]);
    assert_eq!(rows[0]["position"]["region"], "header");
    assert!(rows.iter().all(|r| r["seen_at"].is_string() && r["source"].is_string()), "{d}");
    // the text answer reads in order too
    let t = text(&root, &["facts", "query", "--item", "refsite", "--facet", "nav", "--region", "header"]);
    let (a, b) = (t.find("top_bar.logo").unwrap(), t.find("top_bar.markets").unwrap());
    assert!(a < b, "{t}");
}

#[test]
fn a_second_source_combines_with_the_first_instead_of_replacing_it() {
    let (_t, root) = ws();
    header_nav(&root);
    import(&root, "ref-tax", set("refsite", "nav", "2026-12-11", json!([
        { "key": "taxonomy.event.e1.categories", "value": ["Politics", "Elections"], "evidence": ["url:https://refsite.example/api/events/e1"] },
        { "key": "top_bar.logo", "value": { "label": "Logo", "target": "/home" }, "position": { "region": "header", "order": 1 }, "evidence": ["url:https://refsite.example/"] }
    ])));
    let all = items(&ok(&root, &["facts", "query", "--item", "refsite", "--facet", "nav", "--json"]));
    let keys: Vec<&str> = all.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert!(keys.contains(&"top_bar.markets") && keys.contains(&"taxonomy.event.e1.categories"), "both sources kept: {keys:?}");
    // per key the most recent observation wins, the other source's value is listed as a conflict
    let logo = all.iter().find(|r| r["key"] == "top_bar.logo").unwrap();
    assert_eq!(logo["value"]["target"], "/home", "{logo}");
    assert_eq!(logo["conflicts"][0]["value"]["target"], "/", "{logo}");
    let l = ok(&root, &["facts", "list", "--item", "refsite", "--facet", "nav"]);
    assert_eq!(l["items"][0]["sources"].as_array().unwrap().len(), 2, "{l}");
    assert_eq!(l["items"][0]["conflicts"], 1, "{l}");
    // the old behaviour stays available: the latest set alone
    let old = items(&ok(&root, &["facts", "query", "--item", "refsite", "--facet", "nav", "--latest-only", "--json"]));
    assert!(!old.iter().any(|r| r["key"] == "top_bar.markets"), "{old:?}");
    let ol = ok(&root, &["facts", "list", "--item", "refsite", "--facet", "nav", "--latest-only"]);
    assert_eq!(ol["items"][0]["facts"], 2, "{ol}");
    // compare sees the combined set
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "nav", "--json"]);
    assert!(c["facets"][0]["rows"].as_array().unwrap().iter().any(|r| r["key"] == "top_bar.markets"), "{c}");
}

fn sections(root: &Path) {
    import(root, "ref-anatomy", set("refsite", "anatomy", "2026-12-10", json!([
        { "key": "market-binary.sections", "viewport": "desktop", "value": ["title", "chart", "rules", "comments", "ticket"], "evidence": [SHOT] },
        { "key": "market-binary.sections", "viewport": "phone", "value": ["title", "chart", "ticket", "rules", "comments"], "evidence": ["file:shots/market-phone.png"] },
        { "key": "market-binary.ticket", "viewport": "desktop", "state": "guest", "value": "Buy/Sell, Yes/No, amount, Trade",
          "position": { "region": "side", "column": 2, "order": 1, "fold": "above" }, "evidence": [SHOT] },
        { "key": "market-binary.ticket", "viewport": "desktop", "state": "signed_in", "value": "Buy/Sell, Yes/No, amount, balance line, Trade",
          "position": { "region": "side", "column": 2, "order": 1, "fold": "above" }, "evidence": ["file:shots/market-desktop-signed-in.png"] },
        { "key": "market-binary.ticket", "viewport": "phone", "state": "guest", "value": "sticky Yes/No bar; the ticket opens as a sheet",
          "position": { "region": "sheet", "order": 1, "fold": "above" }, "evidence": ["file:shots/market-phone.png"] }
    ])));
    import(root, "ours-anatomy", set("ours", "anatomy", "2026-12-12", json!([
        { "key": "market-binary.sections", "viewport": "desktop", "value": ["title", "chart", "rules", "comments", "ticket"], "evidence": ["file:ours/market-desktop.png"] },
        { "key": "market-binary.sections", "viewport": "phone", "value": ["title", "chart", "rules", "ticket", "comments"], "evidence": ["file:ours/market-phone.png"] },
        { "key": "market-binary.ticket", "viewport": "desktop", "state": "guest", "value": "Buy/Sell, Yes/No, amount, Trade",
          "position": { "region": "side", "column": 2, "order": 1, "fold": "above" }, "evidence": ["file:ours/market-desktop.png"] },
        { "key": "market-binary.ticket", "viewport": "desktop", "state": "signed_in", "value": "Buy/Sell, Yes/No, amount, Trade",
          "position": { "region": "main", "column": 1, "order": 6, "fold": "below" }, "evidence": ["file:ours/market-desktop-signed-in.png"] }
    ])));
}

#[test]
fn q2_market_page_sections_in_order_on_phone_and_desktop() {
    let (_t, root) = ws();
    sections(&root);
    let rows = items(&ok(&root, &["facts", "query", "--item", "refsite", "--facet", "anatomy", "--key", "market-binary.sections", "--json"]));
    assert_eq!(rows.len(), 2, "{rows:?}");
    let by = |vp: &str| rows.iter().find(|r| r["viewport"] == vp).unwrap()["value"].clone();
    assert_eq!(by("phone"), json!(["title", "chart", "ticket", "rules", "comments"]));
    assert_eq!(by("desktop"), json!(["title", "chart", "rules", "comments", "ticket"]));
    // compared viewport by viewport
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "anatomy", "--key", "market-binary.sections", "--json"]);
    let r = c["facets"][0]["rows"].as_array().unwrap().clone();
    let st = |vp: &str| r.iter().find(|x| x["viewport"] == vp).unwrap()["status"].clone();
    assert_eq!(st("desktop"), "same", "{c}");
    assert_eq!(st("phone"), "differs", "{c}");
}

#[test]
fn q3_where_the_ticket_sits_and_what_changes_signed_in() {
    let (_t, root) = ws();
    sections(&root);
    let rows = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "market-binary.ticket", "--json"]));
    assert_eq!(rows.len(), 3, "{rows:?}");
    let g = rows.iter().find(|r| r["viewport"] == "desktop" && r["state"] == "guest").unwrap();
    assert_eq!(g["position"], json!({ "region": "side", "column": 2, "order": 1, "fold": "above" }));
    let p = rows.iter().find(|r| r["viewport"] == "phone").unwrap();
    assert_eq!(p["position"]["region"], "sheet");
    // compared state by state: signed in, ours moved the ticket below the fold
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "anatomy", "--key", "market-binary.ticket", "--json"]);
    let r = c["facets"][0]["rows"].as_array().unwrap().clone();
    let si = r.iter().find(|x| x["state"] == "signed_in").unwrap();
    assert_eq!(si["status"], "differs", "{si}");
    assert_eq!(si["a_position"]["fold"], "below");
    assert_eq!(si["b_position"]["fold"], "above");
    assert!(si["position_differs"] == true, "{si}");
    let gu = r.iter().find(|x| x["state"] == "guest" && x["viewport"] == "desktop").unwrap();
    assert_eq!(gu["status"], "same", "{gu}");
    let only = r.iter().find(|x| x["viewport"] == "phone").unwrap();
    assert_eq!(only["status"], "only_b", "{only}");
    // `--state` narrows to one state
    let s = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "market-binary.ticket", "--state", "signed_in", "--json"]));
    assert_eq!(s.len(), 1);
}

#[test]
fn q4_what_tapping_yes_on_a_card_opens_and_how_it_closes() {
    let (_t, root) = ws();
    import(&root, "ref-flows", set("refsite", "flows", "2026-12-10", json!([
        { "key": "card.tap_yes", "viewport": "phone", "state": "guest",
          "value": { "opens": "ticket sheet", "preselected": "Yes", "closes": ["X button", "swipe down", "tap outside"] },
          "position": { "region": "sheet" }, "evidence": ["file:shots/card-tap-yes-phone.png"] },
        { "key": "card.tap_yes", "viewport": "desktop", "state": "guest",
          "value": { "opens": "ticket modal", "preselected": "Yes", "closes": ["X button", "Escape"] },
          "position": { "region": "modal" }, "evidence": ["file:shots/card-tap-yes-desktop.png"] }
    ])));
    let rows = items(&ok(&root, &["facts", "query", "--item", "refsite", "--facet", "flows", "--key", "card.tap_*", "--viewport", "phone", "--json"]));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["value"]["opens"], "ticket sheet");
    assert_eq!(rows[0]["value"]["closes"], json!(["X button", "swipe down", "tap outside"]));
}

#[test]
fn q5_card_pattern_per_market_type_and_whether_ours_matches() {
    let (_t, root) = ws();
    import(&root, "ref-cards", set("refsite", "cards", "2026-12-10", json!([
        { "key": "card.binary", "value": "title, chance gauge, wide Yes/No", "evidence": [SHOT] },
        { "key": "card.multi", "value": "title, two option rows with % and Yes/No", "evidence": [SHOT] },
        { "key": "card.up_down", "value": "gauge, Up/Down, live", "evidence": [SHOT] }
    ])));
    import(&root, "ours-cards", set("ours", "cards", "2026-12-12", json!([
        { "key": "card.binary", "value": "title, chance gauge, wide Yes/No", "evidence": ["file:ours/cards.png"] },
        { "key": "card.multi", "value": "title, three option rows with %", "evidence": ["file:ours/cards.png"], "status": "close", "reason": "three rows, not two" },
        { "key": "card.lesson", "value": "lesson card", "evidence": ["file:ours/cards.png"] }
    ])));
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "cards", "--json"]);
    let r = c["facets"][0]["rows"].as_array().unwrap().clone();
    let st = |k: &str| r.iter().find(|x| x["key"] == k).unwrap().clone();
    assert_eq!(st("card.binary")["status"], "same");
    assert_eq!(st("card.multi")["status"], "close", "the authored status wins: {r:?}");
    assert_eq!(st("card.multi")["computed"], "differs");
    assert_eq!(st("card.multi")["reason"], "three rows, not two");
    assert_eq!(st("card.up_down")["status"], "only_b");
    assert_eq!(st("card.lesson")["status"], "only_a");
    // a note `status:<word>; reason` is read as the authored status too (registers written before the field existed)
    import(&root, "ours-cards-2", set("ours", "cards", "2026-12-13", json!([
        { "key": "card.up_down", "value": "none", "evidence": ["file:ours/cards.png"], "note": "status:gap; no live cards yet" }
    ])));
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "cards", "--key", "card.up_down", "--json"]);
    let row = &c["facets"][0]["rows"][0];
    assert_eq!(row["status"], "gap", "{row}");
    assert_eq!(row["reason"], "no live cards yet", "{row}");
}

#[test]
fn q6_the_fields_of_each_ticket_combination() {
    let (_t, root) = ws();
    let mut fs = vec![];
    for (v, fields) in [
        ("buy+market", json!(["outcome", "amount", "presets", "avg price", "to win", "Trade"])),
        ("buy+limit", json!(["outcome", "limit price", "shares", "expires", "total", "to win", "Trade"])),
        ("sell+market", json!(["outcome", "shares", "presets", "you receive", "Trade"])),
        ("sell+limit", json!(["outcome", "limit price", "shares", "expires", "you receive", "Trade"])),
    ] {
        fs.push(json!({ "key": "ticket.fields", "variant": v, "state": "signed_in", "value": fields, "evidence": [format!("file:shots/ticket-{}.png", v.replace('+', "-"))] }));
    }
    import(&root, "ref-ticket", set("refsite", "anatomy", "2026-12-10", json!(fs)));
    let rows = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "ticket.fields", "--json"]));
    let vs: Vec<&str> = rows.iter().map(|r| r["variant"].as_str().unwrap()).collect();
    assert_eq!(vs.len(), 4, "{rows:?}");
    let one = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "ticket.fields", "--variant", "sell+limit", "--json"]));
    assert_eq!(one.len(), 1);
    assert_eq!(one[0]["value"][1], "limit price");
    // a variant is a cell of its own: the same key twice in one set is fine when the variant differs, refused when it does not
    let p = root.join("dup.json");
    std::fs::write(&p, serde_json::to_vec(&set("refsite", "anatomy", "2026-12-11", json!([
        { "key": "ticket.fields", "variant": "buy+market", "value": [], "evidence": [SHOT] },
        { "key": "ticket.fields", "variant": "buy+market", "value": ["x"], "evidence": [SHOT] }
    ]))).unwrap()).unwrap();
    let (v, code) = run(&root, &["facts", "import", p.to_str().unwrap(), "--by", "t"]);
    assert!(code != 0 && v["error"]["message"].as_str().unwrap().contains("twice"), "{v}");
}

#[test]
fn q7_portfolio_tabs_and_columns_in_order() {
    let (_t, root) = ws();
    import(&root, "ref-portfolio", set("refsite", "anatomy", "2026-12-10", json!([
        { "key": "portfolio.tabs", "state": "signed_in", "value": ["Positions", "Open orders", "History"], "position": { "region": "main", "order": 2 }, "evidence": ["file:shots/portfolio.png"] },
        { "key": "portfolio.positions.columns", "state": "signed_in", "value": ["Market", "Avg", "Current", "Value"], "position": { "region": "main", "order": 3 }, "evidence": ["file:shots/portfolio.png"] },
        { "key": "portfolio.positions.columns", "state": "empty", "value": [], "note": "no positions: an empty message instead of the table", "evidence": ["file:shots/portfolio-empty.png"] },
        { "key": "portfolio.summary", "state": "signed_in", "value": ["Portfolio", "Cash", "P&L"], "position": { "region": "main", "order": 1 }, "evidence": ["file:shots/portfolio.png"] }
    ])));
    let rows = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "portfolio.*", "--state", "signed_in", "--json"]));
    let keys: Vec<&str> = rows.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["portfolio.summary", "portfolio.tabs", "portfolio.positions.columns"], "position order: {rows:?}");
    assert_eq!(rows[1]["value"], json!(["Positions", "Open orders", "History"]));
}

#[test]
fn q8_which_categories_one_market_appears_under() {
    let (_t, root) = ws();
    import(&root, "ref-tax", set("refsite", "nav", "2026-12-11", json!([
        { "key": "taxonomy.event.e1.categories", "value": ["Politics", "Elections"], "evidence": ["url:https://refsite.example/api/events/e1"] },
        { "key": "taxonomy.event.e2.categories", "value": ["Finance", "Tech", "AI"], "evidence": ["url:https://refsite.example/api/events/e2"] }
    ])));
    let r = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "taxonomy.event.e2.categories", "--json"]));
    assert_eq!(r[0]["value"], json!(["Finance", "Tech", "AI"]));
    // and the other way round: which events list a category
    let r = items(&ok(&root, &["facts", "query", "--item", "refsite", "--key", "taxonomy.event.*", "--contains", "Tech", "--json"]));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["key"], "taxonomy.event.e2.categories");
}

#[test]
fn q9_the_rule_behind_a_screen() {
    let (_t, root) = ws();
    import(&root, "ref-rules", set("refsite", "rules", "2026-12-10", json!([
        { "key": "trade.min_amount", "value": { "amount": 1, "unit": "USD" }, "evidence": ["url:https://refsite.example/help/trading-rules"], "note": "an order under the minimum is refused" },
        { "key": "trade.fee", "value": { "taker_bps": 0, "maker_bps": 0 }, "evidence": ["url:https://refsite.example/help/fees"] },
        { "key": "settle.timing", "value": "after the resolution source reports; disputes add a window", "evidence": ["url:https://refsite.example/help/resolution"] }
    ])));
    let r = items(&ok(&root, &["facts", "query", "--item", "refsite", "--facet", "rules", "--json"]));
    assert_eq!(r.len(), 3);
    let min = r.iter().find(|x| x["key"] == "trade.min_amount").unwrap();
    assert_eq!(min["value"]["amount"], 1);
    assert_eq!(min["evidence"][0]["ref"], "url:https://refsite.example/help/trading-rules");
    // a rule needs its source
    let p = root.join("bad-rule.json");
    std::fs::write(&p, serde_json::to_vec(&set("refsite", "rules", "2026-12-10", json!([{ "key": "trade.max", "value": 10 }]))).unwrap()).unwrap();
    let (v, code) = run(&root, &["facts", "import", p.to_str().unwrap(), "--by", "t"]);
    assert!(code != 0 && v["error"]["message"].as_str().unwrap().contains("rule"), "{v}");
}

#[test]
fn q10_where_we_differ_on_purpose_and_why() {
    let (_t, root) = ws();
    header_nav(&root);
    import(&root, "ours-nav", set("ours", "nav", "2026-12-12", json!([
        { "key": "top_bar.logo", "value": { "label": "Logo", "target": "/" }, "position": { "region": "header", "order": 1 }, "evidence": ["file:ours/top.png"] },
        { "key": "top_bar.markets", "value": { "label": "Explore", "target": "/explore" }, "position": { "region": "header", "order": 2 }, "evidence": ["file:ours/top.png"] }
    ])));
    // declarations from a register file (`parity-deliberate/1`), one of them for an element no fact names
    let p = root.join("deliberate.json");
    std::fs::write(&p, serde_json::to_vec(&json!({ "schema": "parity-deliberate/1", "by": "register", "date": "2026-12-12", "entries": [
        { "facet": "nav", "key": "top_bar.balance", "status": "deliberate", "reason": "no real money: play coins", "their_position": "top bar, right", "their_content": "Balance", "ours_position": "top bar, right", "ours_content": "coins chip", "evidence": "file:shots/top-signed-in.png" },
        { "facet": "nav", "key": "top_bar.deposit", "status": "later", "reason": "after the payments entity exists", "their_position": "top bar, right", "their_content": "Deposit", "ours_position": "none", "ours_content": "" },
        { "facet": "nav", "key": "top_bar.markets", "status": "deliberate", "reason": "our five sections replace the market menu" }
    ] })).unwrap()).unwrap();
    let d = ok(&root, &["facts", "deliberate", "--from", p.to_str().unwrap(), "--item", "refsite", "--by", "t"]);
    assert_eq!(d["recorded"], 3, "{d}");
    let c = ok(&root, &["compare", "ours", "refsite", "--facet", "nav", "--status", "deliberate", "--json"]);
    let r = c["facets"][0]["rows"].as_array().unwrap().clone();
    let m = r.iter().find(|x| x["key"] == "top_bar.markets").unwrap();
    assert_eq!(m["deliberate"]["reason"], "our five sections replace the market menu", "{m}");
    // the register: every element of the pair with its status, reason, evidence and seen-at; CSV and markdown, marked GENERATED
    let out = root.join("register");
    let g = ok(&root, &["facts", "register", "ours", "refsite", "--out", out.to_str().unwrap(), "--json"]);
    let rows = g["rows"].as_array().unwrap().clone();
    let row = |k: &str| rows.iter().find(|x| x["element"].as_str().unwrap().starts_with(k)).unwrap_or_else(|| panic!("{k} not in {rows:?}")).clone();
    assert_eq!(row("top_bar.logo")["status"], "match");
    assert_eq!(row("top_bar.markets")["status"], "deliberate");
    assert_eq!(row("top_bar.markets")["reason"], "our five sections replace the market menu");
    assert_eq!(row("top_bar.search")["status"], "gap");
    assert_eq!(row("top_bar.deposit")["status"], "later", "a declaration with no fact is still a row");
    assert_eq!(row("top_bar.deposit")["theirs"], "top bar, right | Deposit");
    assert_eq!(row("top_bar.balance")["status"], "deliberate");
    assert!(row("top_bar.logo")["seen_at"].as_str().unwrap().starts_with("2026-12-1"), "{rows:?}");
    assert!(row("top_bar.logo")["theirs"].as_str().unwrap().contains("header #1"), "{rows:?}");
    let csv = std::fs::read_to_string(out.join("ours-vs-refsite.csv")).unwrap();
    let md = std::fs::read_to_string(out.join("ours-vs-refsite.md")).unwrap();
    assert!(csv.starts_with("# GENERATED") && csv.contains("element,facet,theirs,ours,status,reason,evidence,seen_at"), "{csv}");
    assert!(md.contains("GENERATED") && md.contains("| top_bar.deposit"), "{md}");
    let deliberate: Vec<&Value> = rows.iter().filter(|x| x["status"] == "deliberate").collect();
    assert_eq!(deliberate.len(), 2, "{rows:?}");
}

#[test]
fn changes_since_a_date_and_since_our_last_capture() {
    let (_t, root) = ws();
    // one capture source re-run: the second round replaces the first for that source
    import(&root, "r1", with_source(set("refsite", "nav", "2026-12-01", json!([
        { "key": "top_bar.items", "value": ["Logo", "Markets"], "evidence": [SHOT] },
        { "key": "top_bar.help", "value": "How it works", "evidence": [SHOT] }
    ])), "capture-nav"));
    import(&root, "ours", set("ours", "nav", "2026-12-05", json!([{ "key": "top_bar.items", "value": ["Logo", "Explore"], "evidence": ["file:ours/top.png"] }])));
    import(&root, "r2", with_source(set("refsite", "nav", "2026-12-10", json!([
        { "key": "top_bar.items", "value": ["Logo", "Markets", "Live"], "evidence": [SHOT] },
        { "key": "top_bar.rewards", "value": "Rewards", "evidence": [SHOT] }
    ])), "capture-nav"));
    let d = ok(&root, &["facts", "changes", "--item", "refsite", "--since", "2026-12-05", "--json"]);
    let ch = d["changes"].as_array().unwrap().clone();
    let c = |k: &str| ch.iter().find(|x| x["key"] == k).unwrap_or_else(|| panic!("{k} not in {ch:?}")).clone();
    assert_eq!(c("top_bar.items")["change"], "changed");
    assert_eq!(c("top_bar.items")["before"], json!(["Logo", "Markets"]));
    assert_eq!(c("top_bar.items")["after"], json!(["Logo", "Markets", "Live"]));
    assert_eq!(c("top_bar.rewards")["change"], "added");
    assert_eq!(c("top_bar.help")["change"], "gone", "the same source's newer set no longer has it");
    assert!(c("top_bar.items")["after_seen_at"].as_str().unwrap().starts_with("2026-12-10"));
    // since our last capture: the date of ours' latest set
    let d2 = ok(&root, &["facts", "changes", "--item", "refsite", "--since", "item:ours", "--json"]);
    assert_eq!(d2["since"], "2026-12-05", "{d2}");
    assert_eq!(d2["changes"].as_array().unwrap().len(), 3);
    // by round
    let d3 = ok(&root, &["facts", "changes", "--item", "refsite", "--facet", "nav", "--since", "r2", "--json"]);
    assert_eq!(d3["changes"].as_array().unwrap().len(), 3, "{d3}");
}

#[test]
fn bad_dimensions_are_refused_by_name() {
    let (_t, root) = ws();
    for (f, needle) in [
        (json!({ "key": "a", "value": 1, "evidence": [SHOT], "position": { "region": "attic" } }), "region"),
        (json!({ "key": "a", "value": 1, "evidence": [SHOT], "position": { "fold": "middle" } }), "fold"),
        (json!({ "key": "a", "value": 1, "evidence": [SHOT], "state": "Signed In" }), "state"),
        (json!({ "key": "a", "value": 1, "evidence": [SHOT], "status": "maybe" }), "status"),
    ] {
        let p = root.join("bad.json");
        std::fs::write(&p, serde_json::to_vec(&set("refsite", "nav", "2026-12-10", json!([f]))).unwrap()).unwrap();
        let (v, code) = run(&root, &["facts", "import", p.to_str().unwrap(), "--by", "t"]);
        assert!(code != 0 && v["error"]["message"].as_str().unwrap().contains(needle), "{needle}: {v}");
    }
}
