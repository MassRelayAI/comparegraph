//! Parity on every level: the reading verbs over subject facts that answer "where does it sit, in which state, how does it
//! differ, since when" without opening a page.
//!
//! - `facts query --item I [--facet F] [--key GLOB] [--viewport V] [--state S] [--variant X] [--region R] [--contains T]`: one
//!   subject's facts, combined across sources ([`crate::facts::combine`]), in reading order: by facet, viewport, then position
//!   (region, then `order` the row, then `column`) and key. A dimension filter keeps the facts that have the value or do not carry the dimension.
//! - `facts changes --item I --since DATE|rN|item:OTHER`: what changed for a subject since a date, a round, or the latest set of
//!   another subject ("their side changed since our last capture"): per cell added, gone or changed, each with its seen-at.
//! - `facts register A B [--facet F] [--out DIR]`: the parity register of a pair, one row per cell (element, theirs, ours, status,
//!   reason, evidence, seen-at) and one per declaration no fact names; written as CSV and markdown, both marked GENERATED.
use crate::facts::{self, cell, combine, current_sets, facts_dir, position_text, short, CmpOpts, FACETS};
use crate::reviews::{bad, folder};
use comparegraph_core::error::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub struct QueryOpts<'a> {
    pub item: &'a str,
    pub facet: Option<&'a str>,
    pub key: Option<&'a str>,
    pub viewport: Option<&'a str>,
    pub state: Option<&'a str>,
    pub variant: Option<&'a str>,
    pub region: Option<&'a str>,
    pub contains: Option<&'a str>,
    pub latest_only: bool,
}

fn facet_ok(f: Option<&str>) -> Result<()> {
    match f {
        Some(x) if !FACETS.contains(&x) => Err(bad(format!("--facet `{x}` is one of {}", FACETS.join(", ")))),
        _ => Ok(()),
    }
}

/// A value holds the text: a list element equal to it (case ignored), or a text containing it.
fn holds(v: &Value, t: &str) -> bool {
    let t = t.to_lowercase();
    match v {
        Value::Array(a) => a.iter().any(|x| x.as_str().map(|s| s.to_lowercase() == t).unwrap_or_else(|| holds(x, &t))),
        Value::String(s) => s.to_lowercase().contains(&t),
        Value::Object(o) => o.values().any(|x| holds(x, &t)),
        _ => false,
    }
}

fn region_rank(p: &Value) -> usize {
    p["region"].as_str().and_then(|r| facts::REGIONS.iter().position(|x| *x == r)).unwrap_or(facts::REGIONS.len())
}

pub fn query(root: &Path, rr: Option<&Path>, o: &QueryOpts) -> Result<Value> {
    facet_ok(o.facet)?;
    if let Some(r) = o.region.filter(|r| !facts::REGIONS.contains(r)) {
        return Err(bad(format!("--region `{r}` is one of {}", facts::REGIONS.join(", "))));
    }
    let fd = facts_dir(&folder(root, rr));
    let all = current_sets(&fd);
    let cmp = CmpOpts { latest_only: o.latest_only, key: o.key.map(String::from), viewport: o.viewport.map(String::from), state: o.state.map(String::from), variant: o.variant.map(String::from), status: None };
    let mut rows = vec![];
    let mut sources = vec![];
    for facet in FACETS.iter().filter(|f| o.facet.is_none_or(|x| x == **f)) {
        let Some(c) = combine(&all, o.item, facet, o.latest_only) else { continue };
        sources.push(json!({ "facet": facet, "sources": c["sources"], "conflicts": c["conflicts"] }));
        for f in c["facts"].as_array().into_iter().flatten() {
            if !facts::fact_ok(f, &cmp) || o.region.is_some_and(|r| f["position"]["region"] != r) || o.contains.is_some_and(|t| !holds(&f["value"], t)) {
                continue;
            }
            rows.push(json!({ "facet": facet, "key": f["key"], "cell": cell(f), "viewport": f["viewport"], "state": f["state"], "variant": f["variant"],
                              "value": f["value"], "position": f["position"], "status": f["status"], "reason": f["reason"], "note": f["note"],
                              "confidence": f["confidence"], "seen_at": f["seen_at"], "source": f["source"], "set": f["set"], "evidence": f["evidence"],
                              "conflicts": f["conflicts"] }));
        }
    }
    let fac = |r: &Value| FACETS.iter().position(|f| r["facet"] == *f).unwrap_or(99);
    rows.sort_by(|x, y| {
        let k = |r: &Value| {
            let p = &r["position"];
            // reading order: a region's rows (`order`) top to bottom, the columns of one row left to right
            (fac(r), r["viewport"].as_str().unwrap_or("").to_string(), region_rank(p), p["order"].as_u64().unwrap_or(u64::MAX), p["column"].as_u64().unwrap_or(0), r["cell"].as_str().unwrap_or("").to_string())
        };
        k(x).cmp(&k(y))
    });
    let mut lims = vec![];
    if sources.is_empty() {
        lims.push(json!({ "code": "no_fact_set", "detail": format!("no facts for {}{}", o.item, o.facet.map(|f| format!(" in {f}")).unwrap_or_default()) }));
    }
    Ok(json!({ "item": o.item, "items": rows, "sources": sources, "limitations": lims }))
}

fn dims_text(r: &Value) -> String {
    let mut s = String::new();
    for (d, m) in [("viewport", '@'), ("state", '#'), ("variant", '~')] {
        if let Some(v) = r[d].as_str() {
            s.push(m);
            s += v;
        }
    }
    s
}

pub fn query_text(v: &Value) -> String {
    let mut s = format!("{}  ({} facts)\n", v["item"].as_str().unwrap_or(""), v["items"].as_array().map_or(0, Vec::len));
    let mut facet = String::new();
    for r in v["items"].as_array().into_iter().flatten() {
        if r["facet"].as_str() != Some(facet.as_str()) {
            facet = r["facet"].as_str().unwrap_or("").to_string();
            s += &format!("\n## {facet}\n");
        }
        let pos = if r["position"].is_object() { format!(" {{{}}}", position_text(&r["position"])) } else { String::new() };
        let st = r["status"].as_str().map(|x| format!("  [{x}{}]", r["reason"].as_str().map(|y| format!(": {y}")).unwrap_or_default())).unwrap_or_default();
        let conf = r["conflicts"].as_array().map(|c| format!("  ({} other source{} differ)", c.len(), if c.len() == 1 { "" } else { "s" })).unwrap_or_default();
        s += &format!(
            "  {}{}{}: {}{}{}  (seen {}, {})\n",
            r["key"].as_str().unwrap_or(""),
            dims_text(r),
            pos,
            short(&r["value"]),
            st,
            conf,
            r["seen_at"].as_str().unwrap_or("-"),
            r["source"].as_str().unwrap_or("-")
        );
    }
    if v["items"].as_array().is_none_or(|a| a.is_empty()) {
        s += &format!("  no facts ({})\n", v["limitations"]);
    }
    s
}

/// Which sets were recorded before the cut.
enum Cut {
    Date(String),
    Round(u64),
}

pub fn changes(root: &Path, rr: Option<&Path>, item: &str, facet: Option<&str>, since: &str, latest_only: bool) -> Result<Value> {
    facet_ok(facet)?;
    let fd = facts_dir(&folder(root, rr));
    let all = current_sets(&fd);
    let (cut, label) = if let Some(other) = since.strip_prefix("item:") {
        let d = all.iter().filter(|s| s["item"] == other).filter_map(|s| s["date"].as_str()).max().ok_or_else(|| bad(format!("--since item:{other}: no fact set of `{other}`")))?;
        (Cut::Date(d.to_string()), d.to_string())
    } else if let Some(n) = since.strip_prefix('r').and_then(|n| n.parse::<u64>().ok()) {
        (Cut::Round(n), since.to_string())
    } else if crate::review::date_ok(since.get(..10).unwrap_or("")) {
        (Cut::Date(since.to_string()), since.to_string())
    } else {
        return Err(bad(format!("--since `{since}` is a date (YYYY-MM-DD or an ISO time), a round (`r3`) or `item:OTHER` (the date of OTHER's latest set)")));
    };
    let before_cut = |s: &Value| match &cut {
        // a full time compares with the time the set was recorded; a day with the set's date
        Cut::Date(d) if d.len() > 10 => s["recorded_at"].as_str().unwrap_or("") < d.as_str(),
        Cut::Date(d) => s["date"].as_str().unwrap_or("") < d.as_str(),
        Cut::Round(n) => s["round"].as_u64().unwrap_or(0) < *n,
    };
    let old: Vec<Value> = all.iter().filter(|s| before_cut(s)).cloned().collect();
    let mut out = vec![];
    for f in FACETS.iter().filter(|f| facet.is_none_or(|x| x == **f)) {
        let cells = |sets: &[Value]| -> BTreeMap<String, Value> { combine(sets, item, f, latest_only).and_then(|c| c["facts"].as_array().cloned()).unwrap_or_default().into_iter().map(|x| (cell(&x), x)).collect() };
        let (a, b) = (cells(&old), cells(&all));
        let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        for k in keys {
            let (x, y) = (a.get(k), b.get(k));
            let change = match (x, y) {
                (None, Some(_)) => "added",
                (Some(_), None) => "gone",
                (Some(p), Some(q)) if p["value"] != q["value"] => "changed",
                _ => continue,
            };
            let one = y.or(x).unwrap();
            out.push(json!({ "facet": f, "key": one["key"], "cell": k, "viewport": one["viewport"], "state": one["state"], "variant": one["variant"], "change": change,
                             "before": x.map(|v| v["value"].clone()), "after": y.map(|v| v["value"].clone()),
                             "before_seen_at": x.map(|v| v["seen_at"].clone()), "after_seen_at": y.map(|v| v["seen_at"].clone()),
                             "before_set": x.map(|v| v["set"].clone()), "after_set": y.map(|v| v["set"].clone()), "source": one["source"] }));
        }
    }
    Ok(json!({ "item": item, "since": label, "changes": out }))
}

pub fn changes_text(v: &Value) -> String {
    let ch = v["changes"].as_array().cloned().unwrap_or_default();
    let mut s = format!("{} since {}: {} change{}\n", v["item"].as_str().unwrap_or(""), v["since"].as_str().unwrap_or(""), ch.len(), if ch.len() == 1 { "" } else { "s" });
    for c in ch {
        s += &format!(
            "  {:<8} {} {}: {} -> {}  (seen {})\n",
            c["change"].as_str().unwrap_or(""),
            c["facet"].as_str().unwrap_or(""),
            c["cell"].as_str().unwrap_or(""),
            short(&c["before"]),
            short(&c["after"]),
            c["after_seen_at"].as_str().or(c["before_seen_at"].as_str()).unwrap_or("-")
        );
    }
    s
}

fn side(pos: &Value, v: &Value) -> String {
    let val = match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    };
    if pos.is_object() {
        format!("{} | {val}", position_text(pos))
    } else {
        val
    }
}

fn refs(e: &Value) -> Vec<String> {
    e.as_array().into_iter().flatten().filter_map(|x| x["ref"].as_str().map(String::from)).collect()
}

/// The register status of a compare row: the authored or declared one, else the computed one in register words.
fn reg_status(r: &Value) -> &str {
    match r["status"].as_str().unwrap_or("") {
        "deliberate" => r["deliberate"]["status"].as_str().unwrap_or("deliberate"),
        "same" => "match",
        "differs" | "only_b" | "unknown" => "gap",
        "only_a" => "ours_extra",
        other => other,
    }
}

pub fn register(root: &Path, rr: Option<&Path>, a: &str, b: &str, facet: Option<&str>, out: Option<&Path>, latest_only: bool) -> Result<Value> {
    facet_ok(facet)?;
    let fd = facts_dir(&folder(root, rr));
    let all = current_sets(&fd);
    let del = facts::deliberates(&fd);
    let o = CmpOpts { latest_only, ..Default::default() };
    let mut rows = vec![];
    for f in FACETS.iter().filter(|f| facet.is_none_or(|x| x == **f)) {
        let c = facts::compare_facet_opts(&fd, &all, a, b, f, &o);
        let mut named: BTreeSet<String> = BTreeSet::new();
        for r in c["rows"].as_array().into_iter().flatten() {
            named.insert(r["key"].as_str().unwrap_or("").to_string());
            let st = reg_status(r);
            let reason = if r["reason"].is_null() && r["computed"] == "unknown" { json!("not observed on one side") } else { r["reason"].clone() };
            let mut ev = refs(&r["b_evidence"]);
            ev.extend(refs(&r["a_evidence"]));
            rows.push(json!({ "element": r["cell"], "facet": f, "theirs": side(&r["b_position"], &r["b"]), "ours": side(&r["a_position"], &r["a"]), "status": st,
                              "reason": reason, "evidence": ev.join(" ; "), "seen_at": r["b_seen_at"].as_str().or(r["a_seen_at"].as_str()), "computed": r["computed"] }));
        }
        // a declaration names an element no fact of either side holds: it is a row of the register too
        for ((df, key, it), d) in &del {
            if df != f || key.contains('*') || !(it == b || it == "*") || named.contains(key) {
                continue;
            }
            if del.contains_key(&(df.clone(), key.clone(), b.to_string())) && it == "*" {
                continue;
            }
            let pair = |p: &str, c: &str| {
                let (p, c) = (d[p].as_str().unwrap_or(""), d[c].as_str().unwrap_or(""));
                if p.is_empty() { c.to_string() } else { format!("{p} | {c}") }
            };
            rows.push(json!({ "element": key, "facet": f, "theirs": pair("their_position", "their_content"), "ours": pair("ours_position", "ours_content"),
                              "status": d["status"].as_str().unwrap_or("deliberate"), "reason": d["reason"], "evidence": d["evidence"].as_str().unwrap_or(""),
                              "seen_at": d["at"], "computed": "declared" }));
        }
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in &rows {
        *counts.entry(r["status"].as_str().unwrap_or("").to_string()).or_default() += 1;
    }
    let mut files = vec![];
    if let Some(dir) = out {
        let base = dir.join(format!("{a}-vs-{b}"));
        let head = format!("GENERATED by `comparegraph facts register {a} {b}` from the fact store; do not edit: change the facts or the declarations and regenerate");
        let cols = ["element", "facet", "theirs", "ours", "status", "reason", "evidence", "seen_at"];
        let cellv = |r: &Value, c: &str| match &r[c] {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            o => o.to_string(),
        };
        let q = |s: String| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
        let mut csv = format!("# {head}\n{}\n", cols.join(","));
        let mut md = format!("<!-- {head} -->\n\n# Parity register: {a} vs {b}\n\n| {} |\n|{}\n", cols.join(" | "), "---|".repeat(cols.len()));
        for r in &rows {
            csv += &format!("{}\n", cols.iter().map(|c| q(cellv(r, c))).collect::<Vec<_>>().join(","));
            md += &format!("| {} |\n", cols.iter().map(|c| cellv(r, c).replace('|', "\\|").replace('\n', " ")).collect::<Vec<_>>().join(" | "));
        }
        for (ext, body) in [("csv", csv), ("md", md)] {
            let p = base.with_extension(ext);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|e| comparegraph_core::error::AppError::Io(parent.to_path_buf(), e))?;
            }
            comparegraph_core::fsio::write_verified(&p, body.as_bytes())?;
            files.push(p.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(json!({ "a": a, "b": b, "counts": counts, "rows": rows, "files": files }))
}

pub fn register_text(v: &Value) -> String {
    let mut s = format!("parity register {} vs {}  {}\n", v["a"].as_str().unwrap_or(""), v["b"].as_str().unwrap_or(""), v["counts"]);
    for r in v["rows"].as_array().into_iter().flatten() {
        s += &format!(
            "  {:<10} {} {}: theirs {} | ours {}{}\n",
            r["status"].as_str().unwrap_or(""),
            r["facet"].as_str().unwrap_or(""),
            r["element"].as_str().unwrap_or(""),
            short(&r["theirs"]),
            short(&r["ours"]),
            r["reason"].as_str().map(|x| format!("  ({x})")).unwrap_or_default()
        );
    }
    for f in v["files"].as_array().into_iter().flatten() {
        s += &format!("wrote {}\n", f.as_str().unwrap_or(""));
    }
    s
}
