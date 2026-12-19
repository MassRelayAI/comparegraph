//! The questions an agent asks of a scoring workspace instead of opening pages (CG2): `status` (the latest round per category
//! against its target, weighted), `overview` (categories by subject, across rubrics), `diff --round A B` (what changed, with the
//! description, value and time of each side), `gaps --top N` (scored cells below target, weighted, and with `--facets` the fact
//! differences from the references), `history ITEM` (an item's points across every rubric it was scored in, following
//! `reviews/items.csv`'s `formerly` names). Reads files only; every number is the jurors' or the spec's, the engine adds means.
use crate::evidence;
use crate::review::{Rubric, Run};
use crate::reviews::{bad, folder, list_runs, load_rubric, num, num_mean, read_capped, Loaded};
use comparegraph_core::error::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// `reviews/items.csv`: `item,description[,formerly]`; `formerly` is `;`-separated `rubric:item` names the item had before.
pub fn items(dir: &Path) -> BTreeMap<String, (String, Vec<(String, String)>)> {
    let mut m = BTreeMap::new();
    let Ok(b) = read_capped(&dir.join("items.csv")) else { return m };
    let text = String::from_utf8_lossy(&b).to_string();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return m };
    let cols: Vec<String> = comparegraph_core::domain::csv::csv_fields(head).unwrap_or_default().iter().map(|c| c.trim().to_string()).collect();
    let at = |n: &str| cols.iter().position(|c| c == n);
    for l in lines {
        let Ok(f) = comparegraph_core::domain::csv::csv_fields(l) else { continue };
        let get = |n: &str| at(n).and_then(|i| f.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
        let item = get("item");
        if item.is_empty() {
            continue;
        }
        let former = get("formerly").split(';').filter_map(|x| x.trim().split_once(':').map(|(r, i)| (r.to_string(), i.to_string()))).collect();
        m.insert(item, (get("description"), former));
    }
    m
}

/// Item descriptions: items.csv first, then the subjects of the latest evidence manifests.
fn descriptions(dir: &Path) -> BTreeMap<String, String> {
    let mut d: BTreeMap<String, String> = BTreeMap::new();
    for (_, m) in evidence::all_manifests(&evidence::evidence_dir(dir)) {
        for s in m["subjects"].as_array().into_iter().flatten() {
            if let (Some(i), Some(t)) = (s["item"].as_str(), s["description"].as_str()) {
                d.insert(i.to_string(), t.to_string());
            }
        }
    }
    for (i, (t, _)) in items(dir) {
        if !t.is_empty() {
            d.insert(i, t);
        }
    }
    d
}

fn current(dir: &Path) -> Vec<Loaded> {
    let (all, _) = list_runs(dir, None, None);
    let sup: BTreeSet<String> = all.iter().filter_map(|l| l.run.supersedes.clone()).collect();
    all.into_iter().filter(|l| !sup.contains(&l.run.id)).collect()
}

fn key(r: &Run) -> (String, u32, String) {
    (r.date.clone(), r.round, r.id.clone())
}

/// The latest current run per series: (rubric, repo, juror). One rubric per category holds several studies; each study (juror)
/// is its own series, so the latest of one never hides another's.
fn latest(dir: &Path) -> Vec<Loaded> {
    let mut m: BTreeMap<(String, String, String), Loaded> = BTreeMap::new();
    for l in current(dir) {
        let k = (l.run.rubric.name.clone(), l.run.repo.clone(), l.run.juror.clone());
        if m.get(&k).is_none_or(|o| key(&o.run) < key(&l.run)) {
            m.insert(k, l);
        }
    }
    m.into_values().collect()
}

fn rubrics(dir: &Path, runs: &[Loaded]) -> HashMap<String, Rubric> {
    let mut m = HashMap::new();
    for l in runs {
        if !m.contains_key(&l.run.rubric.name) {
            if let Ok((r, _)) = load_rubric(dir, &l.run.rubric.name) {
                m.insert(l.run.rubric.name.clone(), r);
            }
        }
    }
    m
}

/// per category: its rubrics, an accumulator per item, the latest date
type Cat = (BTreeSet<String>, BTreeMap<String, Acc>, String);
#[derive(Default)]
struct Acc {
    wsum: f64,
    w: f64,
    sum: f64,
    n: usize,
    tsum: f64,
    below: usize,
    measured: usize,
    missing: usize,
}
impl Acc {
    fn add_run(&mut self, r: &Rubric, run: &Run, item: &str) {
        for c in run.cells.iter().filter(|c| c.item == item) {
            match (c.status.as_str(), c.score) {
                ("scored", Some(s)) => {
                    let (w, t) = (r.weight_of(&c.dimension), r.target_of(&c.dimension));
                    self.wsum += s * w;
                    self.w += w;
                    self.sum += s;
                    self.n += 1;
                    self.tsum += t * w;
                    if s < t {
                        self.below += 1;
                    }
                }
                ("measured", _) => self.measured += 1,
                ("missing", _) => self.missing += 1,
                _ => {}
            }
        }
    }
    fn json(&self) -> Value {
        let wm = (self.w > 0.0).then(|| num_mean(self.wsum / self.w));
        json!({ "weighted_mean": wm, "mean": (self.n > 0).then(|| num_mean(self.sum / self.n as f64)), "target": (self.w > 0.0).then(|| num_mean(self.tsum / self.w)),
                "scored": self.n, "below_target": self.below, "measured": self.measured, "missing": self.missing })
    }
}

/// `status [--item I] [--category C] [--top N]`: per category, per subject, the weighted mean of the latest round of every rubric in
/// it against the weighted target, and the biggest weighted gaps.
pub fn status(root: &Path, rr: Option<&Path>, item: Option<&str>, category: Option<&str>, top: usize) -> Result<Value> {
    let dir = folder(root, rr);
    let runs = latest(&dir);
    let rub = rubrics(&dir, &runs);
    let desc = descriptions(&dir);
    let mut cats: BTreeMap<String, Cat> = BTreeMap::new();
    for l in &runs {
        let Some(r) = rub.get(&l.run.rubric.name) else { continue };
        if category.is_some_and(|c| c != r.category) {
            continue;
        }
        let e = cats.entry(r.category.clone()).or_default();
        e.0.insert(format!("{} r{} {}", l.run.id, l.run.round, l.run.date));
        if l.run.date > e.2 {
            e.2 = l.run.date.clone();
        }
        let its: BTreeSet<&str> = l.run.cells.iter().map(|c| c.item.as_str()).collect();
        for it in its.into_iter().filter(|i| item.is_none_or(|x| x == *i)) {
            e.1.entry(it.to_string()).or_default().add_run(r, &l.run, it);
        }
    }
    let categories: Vec<Value> = cats
        .into_iter()
        .map(|(c, (runs, items, last))| {
            let items: Vec<Value> = items.iter().map(|(i, a)| {
                let mut v = a.json();
                v["item"] = json!(i);
                v["description"] = json!(desc.get(i));
                v
            }).collect();
            json!({ "category": c, "last_date": last, "runs": runs, "items": items })
        })
        .collect();
    let g = gap_rows(&dir, &runs, &rub, item, category);
    Ok(json!({ "categories": categories, "top_gaps": g.into_iter().take(top).collect::<Vec<_>>() }))
}

fn gap_rows(dir: &Path, runs: &[Loaded], rub: &HashMap<String, Rubric>, item: Option<&str>, category: Option<&str>) -> Vec<Value> {
    let ev = evidence::evidence_dir(dir);
    let mut v: Vec<Value> = vec![];
    for l in runs {
        let Some(r) = rub.get(&l.run.rubric.name) else { continue };
        if category.is_some_and(|c| c != r.category) {
            continue;
        }
        let man = evidence::read_manifest(&ev, &l.run.id);
        for c in l.run.cells.iter().filter(|c| c.status == "scored" && item.is_none_or(|i| i == c.item)) {
            let (Some(s), t, w) = (c.score, r.target_of(&c.dimension), r.weight_of(&c.dimension)) else { continue };
            if s >= t {
                continue;
            }
            let mc = man.as_ref().and_then(|m| m["cells"].as_array().and_then(|a| a.iter().find(|x| x["item"] == c.item.as_str() && x["dimension"] == c.dimension.as_str())).cloned());
            v.push(json!({ "kind": "score", "category": r.category, "rubric": r.name, "run": l.run.id, "round": l.run.round, "date": l.run.date, "item": c.item, "dimension": c.dimension,
                           "definition": r.dimension(&c.dimension).map(|d| d.definition.clone()), "score": num(s), "target": num(t), "gap": num_mean(t - s), "weight": num(w),
                           "weighted_gap": num_mean((t - s) * w), "value": c.value, "note": c.note, "refs": c.refs.iter().map(|x| x.text.clone()).collect::<Vec<_>>(),
                           "evidence_id": mc.as_ref().map(|m| m["evidence_id"].clone()) }));
        }
    }
    v.sort_by(|a, b| {
        b["weighted_gap"].as_f64().unwrap_or(0.0).total_cmp(&a["weighted_gap"].as_f64().unwrap_or(0.0))
            .then_with(|| a["category"].as_str().cmp(&b["category"].as_str()))
            .then_with(|| a["item"].as_str().cmp(&b["item"].as_str()))
            .then_with(|| a["dimension"].as_str().cmp(&b["dimension"].as_str()))
    });
    v
}

/// `gaps [--top N] [--item I] [--category C] [--facets --ours O --refs A,B]`
pub fn gaps(root: &Path, rr: Option<&Path>, top: usize, item: Option<&str>, category: Option<&str>, facets: Option<(&str, &[String])>) -> Result<Value> {
    let dir = folder(root, rr);
    let runs = latest(&dir);
    let rub = rubrics(&dir, &runs);
    let mut all = gap_rows(&dir, &runs, &rub, item, category);
    let total_scores = all.len();
    all.truncate(top);
    let mut out = json!({ "items": all, "total": total_scores });
    if let Some((ours, refs)) = facets {
        let fd = crate::facts::facts_dir(&dir);
        let mut f = crate::facts::fact_gaps(&fd, ours, refs);
        out["fact_total"] = json!(f.len());
        out["deliberate_kept"] = json!(crate::facts::deliberate_count(&fd));
        f.truncate(top);
        out["fact_gaps"] = json!(f);
        let mut an = vec![];
        for b in refs {
            let c = crate::facts::compare_facet(&fd, ours, b, "anatomy");
            for mut x in crate::anatomy::summary(c["rows"].as_array().map(Vec::as_slice).unwrap_or(&[])) {
                x["reference"] = json!(b);
                an.push(x);
            }
        }
        out["anatomy"] = json!(an);
    }
    Ok(out)
}

/// `overview`: categories by subject, the weighted mean of the latest round of every rubric of the category.
pub fn overview(root: &Path, rr: Option<&Path>) -> Result<Value> {
    let s = status(root, rr, None, None, 0)?;
    let mut subjects: BTreeSet<String> = BTreeSet::new();
    let rows: Vec<Value> = s["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let mut cells = serde_json::Map::new();
            for i in c["items"].as_array().into_iter().flatten() {
                let it = i["item"].as_str().unwrap_or("").to_string();
                subjects.insert(it.clone());
                cells.insert(it, json!({ "weighted_mean": i["weighted_mean"], "target": i["target"], "below": i["below_target"], "measured": i["measured"] }));
            }
            json!({ "category": c["category"], "last_date": c["last_date"], "rubrics": c["runs"].as_array().map(Vec::len), "cells": cells })
        })
        .collect();
    Ok(json!({ "subjects": subjects, "rows": rows }))
}

/// `diff --round A B [--rubric R] [--item I] [--all]`: per rubric and repo, the run of round A against the run of round B, cell by
/// cell: scores, values, the note (what was measured and why it passes or fails) and the time of each side.
pub fn diff(root: &Path, rr: Option<&Path>, rubric: Option<&str>, a: u32, b: u32, item: Option<&str>, all: bool) -> Result<Value> {
    let dir = folder(root, rr);
    let ev = evidence::evidence_dir(&dir);
    let mut by: BTreeMap<(String, String, u32), Loaded> = BTreeMap::new();
    for l in current(&dir).into_iter().filter(|l| rubric.is_none_or(|r| r == l.run.rubric.name) && (l.run.round == a || l.run.round == b)) {
        // the series is (rubric, repo, juror); its label here is `repo` + `/` + juror
        let k = (l.run.rubric.name.clone(), format!("{}/{}", l.run.repo, l.run.juror), l.run.round);
        if by.get(&k).is_none_or(|o| key(&o.run) < key(&l.run)) {
            by.insert(k, l);
        }
    }
    let pairs: BTreeSet<(String, String)> = by.keys().map(|(r, p, _)| (r.clone(), p.clone())).collect();
    let mut changes = vec![];
    let mut compared = vec![];
    for (r, p) in pairs {
        let (Some(la), Some(lb)) = (by.get(&(r.clone(), p.clone(), a)), by.get(&(r.clone(), p.clone(), b))) else { continue };
        compared.push(json!({ "rubric": r, "repo": p, "a": la.run.id, "b": lb.run.id }));
        let (ma, mb) = (evidence::read_manifest(&ev, &la.run.id), evidence::read_manifest(&ev, &lb.run.id));
        let side = |run: &Run, m: &Option<Value>, it: &str, d: &str| -> Value {
            let Some(c) = run.cells.iter().find(|c| c.item == it && c.dimension == d) else { return Value::Null };
            let mc = m.as_ref().and_then(|m| m["cells"].as_array().and_then(|x| x.iter().find(|x| x["item"] == it && x["dimension"] == d)).cloned());
            let at = mc.as_ref().and_then(|x| x["contexts"].as_array().and_then(|c| c.iter().filter_map(|c| c["at"].as_str()).max().map(String::from)));
            json!({ "run": run.id, "status": c.status, "score": c.score.map(num), "value": c.value, "note": c.note, "date": run.date,
                    "at": at.or_else(|| m.as_ref().and_then(|m| m["recorded_at"].as_str().map(String::from))), "evidence_id": mc.map(|x| x["evidence_id"].clone()) })
        };
        let keys: BTreeSet<(String, String)> = la.run.cells.iter().chain(lb.run.cells.iter()).filter(|c| item.is_none_or(|i| i == c.item)).map(|c| (c.item.clone(), c.dimension.clone())).collect();
        for (it, d) in keys {
            let (x, y) = (side(&la.run, &ma, &it, &d), side(&lb.run, &mb, &it, &d));
            let changed = x["score"] != y["score"] || x["value"] != y["value"] || x["status"] != y["status"];
            if !changed && !all {
                continue;
            }
            let delta = match (x["score"].as_f64(), y["score"].as_f64()) {
                (Some(p), Some(q)) => json!(num_mean(q - p)),
                _ => Value::Null,
            };
            changes.push(json!({ "rubric": r, "repo": p, "item": it, "dimension": d, "changed": changed, "delta": delta, "a": x, "b": y }));
        }
    }
    if compared.is_empty() {
        return Err(bad(format!("no rubric has a run in both round {a} and round {b}{}", rubric.map(|r| format!(" ({r})")).unwrap_or_default())));
    }
    Ok(json!({ "rounds": [a, b], "compared": compared, "changes": changes }))
}

/// `history ITEM [--dimension D]`: every scored or measured point of an item across all rubrics, under its current name and every
/// `formerly` name of items.csv, in date and round order.
pub fn history(root: &Path, rr: Option<&Path>, item: &str, dimension: Option<&str>) -> Result<Value> {
    let dir = folder(root, rr);
    let reg = items(&dir);
    let (desc, former) = reg.get(item).cloned().unwrap_or_default();
    let mut pts: Vec<Value> = vec![];
    for l in current(&dir) {
        for c in &l.run.cells {
            let named = c.item == item || former.iter().any(|(r, i)| *r == l.run.rubric.name && *i == c.item);
            if !named || dimension.is_some_and(|d| d != c.dimension) || !(c.status == "scored" || c.status == "measured") {
                continue;
            }
            pts.push(json!({ "date": l.run.date, "round": l.run.round, "rubric": l.run.rubric.name, "run": l.run.id, "as": c.item, "dimension": c.dimension,
                             "status": c.status, "score": c.score.map(num), "value": c.value }));
        }
    }
    pts.sort_by(|a, b| (a["date"].as_str(), a["round"].as_u64(), a["rubric"].as_str(), a["dimension"].as_str()).cmp(&(b["date"].as_str(), b["round"].as_u64(), b["rubric"].as_str(), b["dimension"].as_str())));
    let desc = if desc.is_empty() { descriptions(&dir).get(item).cloned().unwrap_or_default() } else { desc };
    Ok(json!({ "item": item, "description": desc, "formerly": former.iter().map(|(r, i)| format!("{r}:{i}")).collect::<Vec<_>>(), "points": pts }))
}

// ---------------------------------------------------------------- text answers

fn n(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

pub fn status_text(v: &Value) -> String {
    let mut s = String::new();
    for c in v["categories"].as_array().into_iter().flatten() {
        s += &format!("{}  (latest {})\n", n(&c["category"]), n(&c["last_date"]));
        for i in c["items"].as_array().into_iter().flatten() {
            s += &format!(
                "  {:<14} {:>5} / target {:<5} below {:<3} measured {:<3} missing {}{}\n",
                n(&i["item"]),
                n(&i["weighted_mean"]),
                n(&i["target"]),
                n(&i["below_target"]),
                n(&i["measured"]),
                n(&i["missing"]),
                i["description"].as_str().map(|d| format!("  ({d})")).unwrap_or_default()
            );
        }
    }
    if let Some(g) = v["top_gaps"].as_array().filter(|g| !g.is_empty()) {
        s += "\nbiggest gaps (weighted):\n";
        for x in g {
            s += &gap_line(x);
        }
    }
    s
}

fn gap_line(x: &Value) -> String {
    format!(
        "  {}/{} {} {}: {} < {} (w {})  {}\n",
        n(&x["category"]),
        n(&x["rubric"]),
        n(&x["item"]),
        n(&x["dimension"]),
        n(&x["score"]),
        n(&x["target"]),
        n(&x["weight"]),
        crate::facts::short(&x["note"])
    )
}

pub fn gaps_text(v: &Value) -> String {
    let mut s = format!("score gaps ({} in all):\n", n(&v["total"]));
    for x in v["items"].as_array().into_iter().flatten() {
        s += &gap_line(x);
    }
    if let Some(f) = v["fact_gaps"].as_array() {
        s += &format!("\nfact differences ({} in all, {} kept on purpose):\n", n(&v["fact_total"]), n(&v["deliberate_kept"]));
        for x in f {
            s += &format!("  {} {} vs {}: ours {} | theirs {}  ({})\n", n(&x["facet"]), n(&x["key"]), n(&x["reference"]), crate::facts::short(&x["ours"]), crate::facts::short(&x["theirs"]), n(&x["status"]));
        }
    }
    if let Some(a) = v["anatomy"].as_array().filter(|a| !a.is_empty()) {
        s += "\npage anatomy by type (document order):\n";
        for x in a {
            s += &format!("  vs {}:", n(&x["reference"]));
            s += &crate::anatomy::summary_text(std::slice::from_ref(x));
        }
    }
    s
}

pub fn overview_text(v: &Value) -> String {
    let subs: Vec<String> = v["subjects"].as_array().into_iter().flatten().map(n).collect();
    let mut s = format!("{:<18}{}\n", "category", subs.iter().map(|x| format!("{x:>14}")).collect::<String>());
    for r in v["rows"].as_array().into_iter().flatten() {
        s += &format!("{:<18}", n(&r["category"]));
        for x in &subs {
            let c = &r["cells"][x];
            let t = if c.is_null() { "".into() } else if c["weighted_mean"].is_null() { format!("m{}", n(&c["measured"])) } else { format!("{}/{}", n(&c["weighted_mean"]), n(&c["target"])) };
            s += &format!("{t:>14}");
        }
        s += "\n";
    }
    s
}

pub fn diff_text(v: &Value) -> String {
    let mut s = format!("round {} -> {}\n", n(&v["rounds"][0]), n(&v["rounds"][1]));
    for c in v["changes"].as_array().into_iter().flatten() {
        s += &format!(
            "{} {} {}: {} -> {} ({})\n  was: {} [{}]\n  now: {} [{}]\n",
            n(&c["rubric"]),
            n(&c["item"]),
            n(&c["dimension"]),
            n(&c["a"]["score"]),
            n(&c["b"]["score"]),
            n(&c["delta"]),
            crate::facts::short(&c["a"]["note"]),
            n(&c["a"]["at"]),
            crate::facts::short(&c["b"]["note"]),
            n(&c["b"]["at"])
        );
    }
    s
}

pub fn history_text(v: &Value) -> String {
    let mut s = format!("{}  {}\n", n(&v["item"]), n(&v["description"]));
    for p in v["points"].as_array().into_iter().flatten() {
        s += &format!("  {} r{} {:<20} {:<18} {} {}\n", n(&p["date"]), n(&p["round"]), n(&p["rubric"]), n(&p["dimension"]), n(&p["score"]), if p["value"].is_null() { String::new() } else { format!("value {}", n(&p["value"])) });
    }
    s
}
