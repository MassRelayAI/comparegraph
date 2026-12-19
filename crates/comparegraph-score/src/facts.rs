//! Subject facts (CG2): what a product IS, as structured, evidence-backed records, so ours and a reference site
//! can be compared facet by facet instead of by reading pages: `nav` (menus and their items), `tokens` (colours, type sizes,
//! grid, radii, shadows, image slots), `layout` (page regions per surface), `cards` (card anatomy), `flows` (steps and taps of a
//! task), `shapes` (market shapes and counts), `anatomy` (the ordered sections of a page type, see [`crate::anatomy`]). A fact set is one subject, one facet, one round, never rewritten; a later round is a
//! new file, so `compare` and `facts history` show when a reference changed.
//!
//! The trace model follows REA's (Reverse Engineer Anything, MIT, morluto/rea; see docs/THIRD_PARTY_NOTICES.md): every fact has a
//! stable id, a confidence (`observed` when an evidence item backs it, `inferred` when it is derived, `unknown` when not
//! observed), its evidence items (each an id, a reference and a timestamp), and limitations; every set names its source (the
//! check run or the imported file with its sha256) and the command that reproduces it. "Not observed" is never "absent": a
//! fact a run could not see is recorded with `confidence: unknown` and a limitation, never left out.
//!
//! Deliberate differences: `facts deliberate` appends `{facet, key, item, reason, by, at}` to `facts/deliberate.jsonl`; `compare`
//! and `gaps --facets` show such a difference as `deliberate` with its reason instead of ranking it as a gap. A key may hold `*`
//! (`*.order-book.present`: every page type); an exact key wins over a pattern.
use crate::reviews::{bad, folder, read_capped};
use comparegraph_core::domain::actionlog::sha256_hex;
use comparegraph_core::error::{AppError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const SET_SCHEMA: &str = "fact-set/1";
pub const IMPORT_SCHEMA: &str = "fact-import/1";
pub const FACETS: [&str; 8] = ["nav", "tokens", "layout", "cards", "flows", "shapes", "anatomy", "rules"];
/// Where an element sits (`position.region`): the page's landmarks and the layers that open over it.
pub const REGIONS: [&str; 9] = ["header", "nav", "main", "side", "footer", "toolbar", "sheet", "modal", "overlay"];
/// `position.fold`: seen without scrolling in its viewport, or not.
pub const FOLDS: [&str; 2] = ["above", "below"];
/// A parity status: authored on a fact (`status`, ours usually) or a deliberate declaration; `compare` computes the rest.
pub const STATUSES: [&str; 6] = ["match", "close", "gap", "deliberate", "ours_extra", "later"];
/// The dimensions a fact may carry besides its key: one element seen per viewport, per state, per combination is one cell each.
pub const DIMS: [&str; 3] = ["viewport", "state", "variant"];
pub const TAGS: [&str; 3] = ["real", "sample", "mockup"];
/// REA's confidence tiers (src/domain/evidence.ts): `observed` when an evidence item shows it, `derived` when computed from observed
/// facts (a count, a ratio), `inferred` when a person or a heuristic concluded it (an imported study).
pub const CONFIDENCE: [&str; 3] = ["observed", "derived", "inferred"];
/// REA's authority (src/domain/evidence.ts): what stands behind the fact.
pub const AUTHORITY: [&str; 5] = ["shipped-artifact", "controlled-replay", "historical-reference", "external-service", "analyst-inference"];

fn token(s: &str) -> bool {
    crate::review::token_ok(s)
}

pub fn facts_dir(reviews: &Path) -> PathBuf {
    reviews.join("facts")
}

/// `fact_` and the first 16 hex of sha256(item, facet, key): the same fact keeps its id across rounds, so a trail can be followed
/// (REA's digest-based stable keys, src/domain/webInventory.ts).
pub fn fact_id(item: &str, facet: &str, key: &str) -> String {
    format!("fact_{}", &sha256_hex(format!("{item}\n{facet}\n{key}").as_bytes())[..16])
}
/// `ev_` and the sha256 of the reference: one evidence item, whatever fact cites it. Content-addressed like REA's `evidence_id`
/// (src/domain/evidence.ts `computeEvidenceId`): no timestamp and no local path goes into it, so the same evidence has the same id
/// on every machine.
pub fn evidence_id(reference: &str) -> String {
    format!("ev_{}", sha256_hex(reference.as_bytes()))
}

/// REA's `computeEvidenceId` for a record: `ev_` + sha256 of its canonical JSON (keys sorted: serde_json's map keeps insertion
/// order here, so the value is rebuilt sorted) with the display-only fields left out.
pub fn content_id(v: &Value, leave_out: &[&str]) -> String {
    fn canon(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                Value::Object(keys.into_iter().map(|k| (k.clone(), canon(&o[k]))).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
            x => x.clone(),
        }
    }
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        for k in leave_out {
            o.remove(*k);
        }
    }
    format!("ev_{}", sha256_hex(canon(&v).to_string().as_bytes()))
}

fn evidence_ref_ok(r: &str) -> bool {
    ["evidence:", "url:", "file:", "capture:", "ui:", "blob:"].iter().any(|k| r.starts_with(k)) && !r.contains(char::is_whitespace)
        || r.starts_with("file:") // a `file:` path may hold spaces
        || rea_evidence_id(r).is_some()
}

/// `rea:ev_<64 hex>`: a record of a REA evidence bundle, cited by REA's own id (the id is REA's, never recomputed here).
pub fn rea_evidence_id(r: &str) -> Option<&str> {
    let id = r.strip_prefix("rea:")?;
    let hex = id.strip_prefix("ev_")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then_some(id)
}

/// Normalise one fact of an import or a bundle: key, value, confidence, evidence items with ids, limitations.
pub(crate) fn norm_fact(item: &str, facet: &str, f: &Value, default_at: &str, default_authority: &str) -> Result<Value> {
    let key = f["key"].as_str().unwrap_or("").trim();
    if key.is_empty() || key.len() > 200 || key.contains(char::is_whitespace) {
        return Err(bad(format!("{item}/{facet}: a fact needs a `key` without spaces (e.g. `top_bar.items`): {f}")));
    }
    let mut ev: Vec<Value> = vec![];
    let list: Vec<Value> = match &f["evidence"] {
        Value::Array(a) => a.clone(),
        Value::Null => vec![],
        o => vec![o.clone()],
    };
    for e in list {
        let (r, at, what) = match &e {
            Value::String(s) => (s.clone(), Value::Null, Value::Null),
            o => (o["ref"].as_str().unwrap_or("").to_string(), o["at"].clone(), o["what"].clone()),
        };
        if !evidence_ref_ok(&r) {
            return Err(bad(format!("{item}/{facet}/{key}: evidence `{r}` is not an `evidence:`, `url:`, `file:`, `capture:`, `ui:`, `blob:` or `rea:ev_...` reference")));
        }
        let id = rea_evidence_id(&r).map(String::from).unwrap_or_else(|| evidence_id(&r));
        ev.push(json!({ "evidence_id": id, "ref": r, "at": if at.is_null() { json!(default_at) } else { at }, "what": what }));
    }
    let conf = f["confidence"].as_str().unwrap_or(if ev.is_empty() { "inferred" } else { "observed" });
    if !CONFIDENCE.contains(&conf) {
        return Err(bad(format!("{item}/{facet}/{key}: confidence `{conf}` is one of {}", CONFIDENCE.join(", "))));
    }
    if conf == "observed" && ev.is_empty() {
        return Err(bad(format!("{item}/{facet}/{key}: `observed` needs an evidence item; without one the fact is `inferred`")));
    }
    if facet == "rules" && ev.is_empty() {
        return Err(bad(format!("{item}/rules/{key}: a rule needs its source: an evidence item (`url:` of the help page or terms, `file:` of a capture)")));
    }
    let auth = f["authority"].as_str().unwrap_or(default_authority);
    if !AUTHORITY.contains(&auth) {
        return Err(bad(format!("{item}/{facet}/{key}: authority `{auth}` is one of {}", AUTHORITY.join(", "))));
    }
    let mut lim: Vec<Value> = f["limitations"].as_array().cloned().unwrap_or_default();
    // REA: absence is never inferred from silence; a value not seen is `unknown-coverage`, never `absent`
    let presence = if f["value"].is_null() { "unknown-coverage" } else { "present" };
    if f["value"].is_null() && !lim.iter().any(|l| l["code"] == "not_observed") {
        lim.push(json!({ "code": "not_observed", "detail": "no value was observed; this is not a claim that it is absent" }));
    }
    let extra = dims(item, facet, key, f)?;
    let mut out = json!({ "fact_id": "", "key": key, "value": f["value"], "presence": presence, "confidence": conf, "authority": auth,
               "evidence": ev, "at": f["at"].as_str().unwrap_or(default_at), "note": f["note"].as_str().unwrap_or(""), "limitations": lim });
    // the optional fields are written only when given, so a set recorded before they existed imports to the same bytes
    let o = out.as_object_mut().unwrap();
    for (k, v) in extra {
        o.insert(k, v);
    }
    out["fact_id"] = json!(fact_id(item, facet, &cell(&out)));
    Ok(out)
}

fn dim_token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 60 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '+' | '.'))
}

/// The optional parts of a fact: `viewport`, `state`, `variant` (tokens), `position` {region, column, order, fold}, an authored
/// `status` with its `reason`. A note that starts `status:<word>` (`status:close; three rows, not two`) gives the status and the
/// reason when the fields are absent: registers written before the fields existed carry it so.
fn dims(item: &str, facet: &str, key: &str, f: &Value) -> Result<Vec<(String, Value)>> {
    let mut out = vec![];
    let at = format!("{item}/{facet}/{key}");
    for d in DIMS {
        match &f[d] {
            Value::Null => {}
            Value::String(s) if dim_token(s) => out.push((d.to_string(), json!(s))),
            o => return Err(bad(format!("{at}: `{d}` is a lowercase token [a-z0-9_+.-] (e.g. phone, desktop, 390x844, signed_in, buy+limit): got {o}"))),
        }
    }
    match &f["position"] {
        Value::Null => {}
        Value::Object(o) => {
            let mut p = serde_json::Map::new();
            for k in o.keys() {
                if !["region", "column", "order", "fold"].contains(&k.as_str()) {
                    return Err(bad(format!("{at}: `position.{k}` is not one of region, column, order, fold")));
                }
            }
            match &o.get("region") {
                None | Some(Value::Null) => {}
                Some(Value::String(r)) if REGIONS.contains(&r.as_str()) => {
                    p.insert("region".into(), json!(r));
                }
                Some(r) => return Err(bad(format!("{at}: position region {r} is one of {}", REGIONS.join(", ")))),
            }
            for k in ["column", "order"] {
                match o.get(k) {
                    None | Some(Value::Null) => {}
                    Some(v) if v.as_u64().is_some() => {
                        p.insert(k.into(), json!(v.as_u64()));
                    }
                    Some(v) => return Err(bad(format!("{at}: position {k} is a whole number from 0 (1 = first): got {v}"))),
                }
            }
            match &o.get("fold") {
                None | Some(Value::Null) => {}
                Some(Value::String(r)) if FOLDS.contains(&r.as_str()) => {
                    p.insert("fold".into(), json!(r));
                }
                Some(r) => return Err(bad(format!("{at}: position fold {r} is above or below"))),
            }
            if !p.is_empty() {
                out.push(("position".into(), Value::Object(p)));
            }
        }
        o => return Err(bad(format!("{at}: `position` is an object {{region, column, order, fold}}: got {o}"))),
    }
    let (mut status, mut reason) = (f["status"].clone(), f["reason"].clone());
    if status.is_null() {
        if let Some(rest) = f["note"].as_str().and_then(|n| n.trim().strip_prefix("status:")) {
            let (w, r) = rest.split_once(';').unwrap_or((rest, ""));
            if STATUSES.contains(&w.trim()) {
                status = json!(w.trim());
                if reason.is_null() && !r.trim().is_empty() {
                    reason = json!(r.trim());
                }
            }
        }
    }
    match &status {
        Value::Null => {}
        Value::String(s) if STATUSES.contains(&s.as_str()) => out.push(("status".into(), status.clone())),
        o => return Err(bad(format!("{at}: status {o} is one of {}", STATUSES.join(", ")))),
    }
    match &reason {
        Value::Null => {}
        Value::String(_) => out.push(("reason".into(), reason.clone())),
        o => return Err(bad(format!("{at}: reason is text: got {o}"))),
    }
    Ok(out)
}

/// A fact's cell: its key and its dimensions, `key@viewport#state~variant` (each part only when given). One cell is one
/// element as seen once: the unit facts are combined, compared and registered by.
pub fn cell(f: &Value) -> String {
    let mut s = f["key"].as_str().unwrap_or("").to_string();
    for (d, mark) in [("viewport", '@'), ("state", '#'), ("variant", '~')] {
        if let Some(v) = f[d].as_str() {
            s.push(mark);
            s += v;
        }
    }
    s
}

/// Where an element sits, in words: `side col 2 #1 above the fold`.
pub fn position_text(p: &Value) -> String {
    let mut v = vec![];
    if let Some(r) = p["region"].as_str() {
        v.push(r.to_string());
    }
    if let Some(c) = p["column"].as_u64() {
        v.push(format!("col {c}"));
    }
    if let Some(o) = p["order"].as_u64() {
        v.push(format!("#{o}"));
    }
    if let Some(f) = p["fold"].as_str() {
        v.push(format!("{f} the fold"));
    }
    v.join(" ")
}

fn set_path(fd: &Path, id: &str) -> PathBuf {
    fd.join(format!("{id}.json"))
}

pub(crate) fn next_round(fd: &Path, item: &str, facet: &str) -> u32 {
    sets(fd).iter().filter(|s| s["item"] == item && s["facet"] == facet).filter_map(|s| s["round"].as_u64()).max().unwrap_or(0) as u32 + 1
}

/// Write one fact set; a set of the same id with other content is refused, or versioned (`-v2`) with `rerun`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_set(fd: &Path, item: &str, facet: &str, tag: &str, round: u32, date: &str, by: &str, source: Value, reproduce: &str, facts: Vec<Value>, limitations: Vec<Value>, rerun: bool, dry: bool) -> Result<Value> {
    if !token(item) || !FACETS.contains(&facet) || !TAGS.contains(&tag) {
        return Err(bad(format!("a fact set is item [a-z0-9_-], facet one of {}, tag one of {}: got `{item}`, `{facet}`, `{tag}`", FACETS.join("|"), TAGS.join("|"))));
    }
    let mut seen = BTreeSet::new();
    for f in &facts {
        if !seen.insert(cell(f)) {
            return Err(bad(format!("{item}/{facet}: fact `{}` is given twice in one set (same key, viewport, state and variant)", cell(f))));
        }
    }
    let base = format!("{item}/{facet}/{date}-r{round}");
    let mut id = base.clone();
    let mut supersedes = Value::Null;
    let mk = |id: &str, sup: &Value| {
        // REA's provenance fields: what produced it (provider, operation, parameters, predicate type), what it links to
        // (evidence_links: every evidence id its facts cite), and a content id that leaves out the time and the local display fields
        let links: BTreeSet<String> = facts.iter().flat_map(|f| f["evidence"].as_array().cloned().unwrap_or_default()).filter_map(|e| e["evidence_id"].as_str().map(String::from)).collect();
        let mut s = json!({ "schema": SET_SCHEMA, "id": id, "item": item, "facet": facet, "tag": tag, "round": round, "date": date,
                        "recorded_at": comparegraph_core::store::now_iso(), "by": by, "predicate_type": "cg.fact-set",
                        "provider": { "id": "comparegraph-score", "name": "CompareGraph", "version": env!("CARGO_PKG_VERSION") },
                        "operation": source["kind"], "parameters": source, "source": source, "reproduce": reproduce, "supersedes": sup,
                        "evidence_links": links, "facts": facts, "limitations": limitations });
        s["evidence_id"] = json!(content_id(&s, &["recorded_at", "by", "id", "supersedes", "reproduce", "provider"]));
        s
    };
    // the recorded time is not part of what makes two sets the same
    let same = |p: &Path, s: &Value| -> bool {
        read_capped(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|mut old| {
            let mut s = s.clone();
            old["recorded_at"] = Value::Null;
            s["recorded_at"] = Value::Null;
            old == s
        })
    };
    let mut set = mk(&id, &supersedes);
    if set_path(fd, &id).is_file() && !same(&set_path(fd, &id), &set) {
        if !rerun {
            return Err(AppError::structured(
                "invalid_arguments",
                format!("fact set {id} exists with other facts; a recorded set is never rewritten"),
                Some("record the next round, or pass --rerun to record it as the next version of this round".into()),
                Some(json!({ "set": id })),
            ));
        }
        let mut prev = base.clone();
        for v in 2..1000 {
            id = format!("{base}-v{v}");
            supersedes = json!(prev);
            set = mk(&id, &supersedes);
            if !set_path(fd, &id).is_file() || same(&set_path(fd, &id), &set) {
                break;
            }
            prev = id.clone();
        }
    }
    let p = set_path(fd, &id);
    let status = if p.is_file() { "unchanged" } else { "new" };
    if !dry && status == "new" {
        comparegraph_core::fsio::write_verified(&p, format!("{}\n", serde_json::to_string_pretty(&set).unwrap()).as_bytes())?;
    }
    Ok(json!({ "id": id, "status": status, "item": item, "facet": facet, "round": round, "facts": facts.len(),
               "observed": facts.iter().filter(|f| f["confidence"] == "observed").count(), "unknown_coverage": facts.iter().filter(|f| f["presence"] == "unknown-coverage").count() }))
}

/// Every fact set on disk.
pub fn sets(fd: &Path) -> Vec<Value> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(d) = std::fs::read_dir(p) {
            for e in d.flatten() {
                let q = e.path();
                if q.is_dir() {
                    walk(&q, out);
                } else if q.extension().is_some_and(|x| x == "json") {
                    out.push(q);
                }
            }
        }
    }
    let mut files = vec![];
    walk(fd, &mut files);
    files.sort();
    files.into_iter().filter_map(|f| serde_json::from_slice::<Value>(&read_capped(&f).ok()?).ok()).filter(|v| v["schema"] == SET_SCHEMA).collect()
}

fn order_key(s: &Value) -> (String, u64, String) {
    (s["date"].as_str().unwrap_or("").into(), s["round"].as_u64().unwrap_or(0), s["id"].as_str().unwrap_or("").into())
}

/// The latest set per (item, facet), superseded ones left out.
pub fn latest(fd: &Path) -> BTreeMap<(String, String), Value> {
    let all = sets(fd);
    let sup: BTreeSet<String> = all.iter().filter_map(|s| s["supersedes"].as_str().map(String::from)).collect();
    let mut out: BTreeMap<(String, String), Value> = BTreeMap::new();
    for s in all.into_iter().filter(|s| !sup.contains(s["id"].as_str().unwrap_or(""))) {
        let k = (s["item"].as_str().unwrap_or("").to_string(), s["facet"].as_str().unwrap_or("").to_string());
        if out.get(&k).is_none_or(|o| order_key(o) < order_key(&s)) {
            out.insert(k, s);
        }
    }
    out
}

/// The source a set comes from: an import's `source_id`, else the imported file, the check spec or the REA bundle. Sets of one
/// source replace each other (the latest round wins); sets of different sources combine.
pub fn source_key(s: &Value) -> String {
    let src = &s["source"];
    if let Some(id) = src["id"].as_str() {
        return id.to_string();
    }
    let f = |k: &str| src[k].as_str().unwrap_or("").to_string();
    match src["kind"].as_str().unwrap_or("") {
        "import" => format!("import:{}", f("file")),
        "check-run" => format!("check:{}", f("spec")),
        "rea-import" => format!("rea:{}", f("file")),
        k => k.to_string(),
    }
}

/// The sets on disk that no later version supersedes.
pub fn current_sets(fd: &Path) -> Vec<Value> {
    let all = sets(fd);
    let sup: BTreeSet<String> = all.iter().filter_map(|s| s["supersedes"].as_str().map(String::from)).collect();
    all.into_iter().filter(|s| !sup.contains(s["id"].as_str().unwrap_or(""))).collect()
}

/// When one observation of a cell is more recent than another: its day, then its set (date, round, id), then its full time.
type ObsKey = (String, (String, u64, String), String);
fn obs_key(f: &Value, s: &Value) -> ObsKey {
    let at = f["at"].as_str().unwrap_or("").to_string();
    (at.get(..10).unwrap_or(&at).to_string(), order_key(s), at)
}

/// One subject's facts of one facet, from the sets given: the latest set of every source (or, `latest_only`, the latest set
/// alone, the behaviour before sources), combined cell by cell. Per cell the most recent observation wins; another source's
/// different value is kept under `conflicts`. Each fact names its `set`, `source`, `round` and `seen_at`.
pub fn combine(all: &[Value], item: &str, facet: &str, latest_only: bool) -> Option<Value> {
    let mine: Vec<&Value> = all.iter().filter(|s| s["item"] == item && s["facet"] == facet).collect();
    let mut per: BTreeMap<String, &Value> = BTreeMap::new();
    for s in mine {
        let k = if latest_only { String::new() } else { source_key(s) };
        if per.get(&k).is_none_or(|o| order_key(o) < order_key(s)) {
            per.insert(k, s);
        }
    }
    if per.is_empty() {
        return None;
    }
    let mut chosen: Vec<&Value> = per.into_values().collect();
    chosen.sort_by_key(|s| order_key(s));
    // per cell: the winning fact, when it was observed, the other sources' different values
    let mut cells: BTreeMap<String, (Value, ObsKey, Vec<Value>)> = BTreeMap::new();
    for s in &chosen {
        for f in s["facts"].as_array().into_iter().flatten() {
            let mut g = f.clone();
            g["set"] = s["id"].clone();
            g["source"] = json!(source_key(s));
            g["round"] = s["round"].clone();
            g["seen_at"] = f["at"].clone();
            let k = obs_key(f, s);
            let c = cell(f);
            let side = |x: &Value| json!({ "value": x["value"], "source": x["source"], "set": x["set"], "seen_at": x["seen_at"] });
            match cells.get_mut(&c) {
                None => {
                    cells.insert(c, (g, k, vec![]));
                }
                Some((old, ok, conf)) => {
                    let differs = old["value"] != g["value"];
                    if k > *ok {
                        if differs {
                            conf.push(side(old));
                        }
                        *old = g;
                        *ok = k;
                    } else if differs {
                        conf.push(side(&g));
                    }
                }
            }
        }
    }
    let mut n_conf = 0;
    let facts: Vec<Value> = cells
        .into_values()
        .map(|(mut f, _, c)| {
            if !c.is_empty() {
                n_conf += 1;
                f["conflicts"] = json!(c);
            }
            f
        })
        .collect();
    let newest = chosen.last().unwrap();
    let heads: Vec<Value> = chosen.iter().map(|s| json!({ "source": source_key(s), "set": s["id"], "tag": s["tag"], "round": s["round"], "date": s["date"], "recorded_at": s["recorded_at"],
                                                         "facts": s["facts"].as_array().map(Vec::len), "kind": s["source"]["kind"], "reproduce": s["reproduce"] })).collect();
    Some(json!({ "item": item, "facet": facet, "id": newest["id"], "tag": newest["tag"], "round": newest["round"], "date": newest["date"], "recorded_at": newest["recorded_at"],
                 "reproduce": newest["reproduce"], "sources": heads, "facts": facts, "conflicts": n_conf }))
}

/// `facts import FILE --by W [--round N|next] [--rerun] [--dry-run]`: one `fact-import/1` object or an array of them
/// (`item, facet, tag, date, source, facts: [{key, value, evidence, confidence, note, limitations}]`).
pub fn import(root: &Path, rr: Option<&Path>, file: &Path, by: &str, round: Option<&str>, rerun: bool, dry: bool) -> Result<Value> {
    if by.trim().is_empty() {
        return Err(bad("--by is required"));
    }
    let dir = folder(root, rr);
    let fd = facts_dir(&dir);
    let bytes = read_capped(file)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|e| bad(format!("{}: {e}", file.display())))?;
    let list = match v {
        Value::Array(a) => a,
        o => vec![o],
    };
    let src_sha = sha256_hex(&bytes);
    let mut out = vec![];
    for (i, s) in list.iter().enumerate() {
        if s["schema"] != IMPORT_SCHEMA {
            return Err(bad(format!("{} entry {}: not {IMPORT_SCHEMA}", file.display(), i + 1)));
        }
        let (item, facet) = (s["item"].as_str().unwrap_or(""), s["facet"].as_str().unwrap_or(""));
        let tag = s["tag"].as_str().unwrap_or("real");
        let date = s["date"].as_str().unwrap_or("");
        if !crate::review::date_ok(date) {
            return Err(bad(format!("{} entry {}: `date` YYYY-MM-DD", file.display(), i + 1)));
        }
        let r = match round.or(s["round"].as_str()) {
            Some("next") | None if s["round"].as_u64().is_none() => next_round(&fd, item, facet),
            Some(n) => n.parse::<u32>().map_err(|_| bad(format!("round `{n}`")))?,
            None => s["round"].as_u64().unwrap_or(1) as u32,
        };
        let facts: Vec<Value> = s["facts"].as_array().cloned().unwrap_or_default().iter().map(|f| norm_fact(item, facet, f, date, "analyst-inference")).collect::<Result<_>>()?;
        let mut source = json!({ "kind": "import", "file": file.to_string_lossy().replace('\\', "/"), "sha256": src_sha, "entry": i + 1, "from": s["source"] });
        // `source_id`: the capture or tool the set comes from, so a re-run of it replaces its earlier set (default: the file)
        match &s["source_id"] {
            Value::Null => {}
            Value::String(id) if !id.trim().is_empty() && id.len() <= 200 => source["id"] = json!(id.trim()),
            o => return Err(bad(format!("{} entry {}: `source_id` is a short text naming the capture or tool: got {o}", file.display(), i + 1))),
        }
        let repro = format!("comparegraph facts import {} --by {by}", file.to_string_lossy().replace('\\', "/"));
        out.push(write_set(&fd, item, facet, tag, r, date, by, source, &repro, facts, s["limitations"].as_array().cloned().unwrap_or_default(), rerun, dry)?);
    }
    Ok(json!({ "dry_run": dry, "sets": out }))
}

/// The facts of a check-run bundle (`facts: [{item, facet, key, value, evidence: {crop, snippet, shot} | [refs], at, url}]`),
/// their files stored in the evidence store, one set per (item, facet) at the run's round.
#[allow(clippy::too_many_arguments)]
pub fn record_bundle(dir: &Path, m: &Value, bundle: &Path, spec: &crate::checks::Spec, round: u32, date: &str, run_id: &str, by: &str) -> Result<Value> {
    let ev = crate::evidence::evidence_dir(dir);
    let fd = facts_dir(dir);
    let mut groups: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for f in m["facts"].as_array().into_iter().flatten() {
        let (i, fa) = (f["item"].as_str().unwrap_or("").to_string(), f["facet"].as_str().unwrap_or("").to_string());
        let mut refs: Vec<Value> = vec![];
        if let Some(o) = f["evidence"].as_object() {
            for k in ["crop", "snippet", "shot"] {
                if let Some(rel) = o.get(k).and_then(Value::as_str) {
                    if rel.contains("..") || Path::new(rel).is_absolute() {
                        return Err(bad(format!("fact {i}/{fa}: evidence `{rel}` is a path inside the bundle")));
                    }
                    let b = read_capped(&bundle.join(rel))?;
                    let ext = Path::new(rel).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
                    let (sha, _, _) = crate::evidence::put_blob(&ev, &b, &ext)?;
                    refs.push(json!({ "ref": format!("evidence:{sha}"), "at": f["at"], "what": k }));
                }
            }
        } else if let Some(a) = f["evidence"].as_array() {
            refs.extend(a.iter().cloned());
        }
        if let Some(u) = f["url"].as_str().filter(|u| u.starts_with("http")) {
            refs.push(json!({ "ref": format!("url:{u}"), "at": f["at"], "what": "page" }));
        }
        let mut g = f.clone();
        g["evidence"] = json!(refs);
        groups.entry((i, fa)).or_default().push(g);
    }
    let mut out = vec![];
    for ((item, facet), fs) in groups {
        let tag = spec.subjects.iter().find(|s| s["item"] == item.as_str()).and_then(|s| s["tag"].as_str()).unwrap_or("real").to_string();
        // a public page observed by the driver is `external-service`; our own app under a scripted flow is `controlled-replay`
        let auth = if spec.subjects.iter().find(|s| s["item"] == item.as_str()).and_then(|s| s["own"].as_bool()).unwrap_or(false) { "controlled-replay" } else { "external-service" };
        let facts: Vec<Value> = fs.iter().map(|f| norm_fact(&item, &facet, f, date, auth)).collect::<Result<_>>()?;
        let source = json!({ "kind": "check-run", "run": run_id, "spec": spec.path.to_string_lossy().replace('\\', "/"), "spec_sha256": spec.sha256, "driver": m["driver"] });
        let repro = format!("comparegraph checks run {} --round next --by {by}", spec.path.to_string_lossy().replace('\\', "/"));
        let lim = if m["driver"].is_null() { vec![] } else { vec![json!({ "code": "rendered_dom_only", "detail": "facts come from the rendered page at the recorded time (DOM, computed styles, requests); server logic is not observed" })] };
        out.push(write_set(&fd, &item, &facet, &tag, round, date, by, source, &repro, facts, lim, true, false)?);
    }
    Ok(json!(out))
}

/// `facts list [--item I] [--facet F] [--latest-only]`: per item and facet the facts combined from the latest set of every
/// source (each source listed), the number of cells and of cells two sources disagree on; `--latest-only`: the latest set alone.
pub fn list(root: &Path, rr: Option<&Path>, item: Option<&str>, facet: Option<&str>, latest_only: bool) -> Result<Value> {
    let fd = facts_dir(&folder(root, rr));
    let all = current_sets(&fd);
    let pairs: BTreeSet<(String, String)> = all.iter().map(|s| (s["item"].as_str().unwrap_or("").to_string(), s["facet"].as_str().unwrap_or("").to_string())).collect();
    let items: Vec<Value> = pairs
        .into_iter()
        .filter(|(i, f)| item.is_none_or(|x| x == i) && facet.is_none_or(|x| x == f))
        .filter_map(|(i, f)| combine(&all, &i, &f, latest_only))
        .map(|c| {
            let kind = c["sources"].as_array().and_then(|a| a.last()).map(|h| h["kind"].clone()).unwrap_or(Value::Null);
            json!({ "id": c["id"], "item": c["item"], "facet": c["facet"], "tag": c["tag"], "round": c["round"], "date": c["date"], "recorded_at": c["recorded_at"],
                    "facts": c["facts"].as_array().map(Vec::len), "source": kind, "reproduce": c["reproduce"], "sources": c["sources"], "conflicts": c["conflicts"] })
        })
        .collect();
    Ok(json!({ "items": items }))
}

/// `facts deliberate --facet F --key K --reason R --by W [--item B]`: a difference from reference B (every reference when absent)
/// we keep on purpose. Append-only: a later line for the same (facet, key, item) wins; `--reason -` withdraws it.
pub fn deliberate(root: &Path, rr: Option<&Path>, facet: &str, key: &str, item: Option<&str>, reason: &str, by: &str) -> Result<Value> {
    deliberate_with(root, rr, facet, key, item, reason, by, None)
}

/// `facts deliberate ... --status deliberate|later|ours_extra`: what kind of kept difference it is (default deliberate).
#[allow(clippy::too_many_arguments)]
pub fn deliberate_with(root: &Path, rr: Option<&Path>, facet: &str, key: &str, item: Option<&str>, reason: &str, by: &str, status: Option<&str>) -> Result<Value> {
    if !FACETS.contains(&facet) || key.trim().is_empty() || reason.trim().is_empty() || by.trim().is_empty() {
        return Err(bad(format!("give --facet ({}), --key, --reason (or `-` to withdraw) and --by", FACETS.join("|"))));
    }
    let row = declaration(facet, key, item, reason, by, status, &Value::Null)?;
    append_declarations(&facts_dir(&folder(root, rr)), std::slice::from_ref(&row))?;
    Ok(row)
}

const KEPT: [&str; 3] = ["deliberate", "later", "ours_extra"];

fn declaration(facet: &str, key: &str, item: Option<&str>, reason: &str, by: &str, status: Option<&str>, more: &Value) -> Result<Value> {
    let st = status.unwrap_or("deliberate");
    if !KEPT.contains(&st) {
        return Err(bad(format!("{facet}/{key}: a kept difference is {}: got `{st}`", KEPT.join(", "))));
    }
    let mut row = json!({ "facet": facet, "key": key, "item": item, "reason": if reason == "-" { Value::Null } else { json!(reason) }, "status": st, "by": by, "at": comparegraph_core::store::now_iso() });
    for k in ["their_position", "their_content", "ours_position", "ours_content", "our_file", "evidence"] {
        if let Some(v) = more[k].as_str().filter(|v| !v.is_empty()) {
            row[k] = json!(v);
        }
    }
    Ok(row)
}

fn append_declarations(fd: &Path, rows: &[Value]) -> Result<()> {
    let p = fd.join("deliberate.jsonl");
    let mut lines = std::fs::read_to_string(&p).unwrap_or_default();
    for r in rows {
        lines += &format!("{r}\n");
    }
    comparegraph_core::fsio::write_verified(&p, lines.as_bytes())?;
    Ok(())
}

pub const DELIBERATE_SCHEMA: &str = "parity-deliberate/1";

/// `facts deliberate --from FILE [--item B] --by W`: every declaration of a `parity-deliberate/1` file (`entries: [{facet, key,
/// status, reason, their_position, their_content, ours_position, ours_content, our_file, evidence}]`), all checked before any is
/// written. `--item` (or an entry's `item`) names the reference; without it a declaration holds against every reference.
pub fn deliberate_from(root: &Path, rr: Option<&Path>, file: &Path, item: Option<&str>, by: &str) -> Result<Value> {
    if by.trim().is_empty() {
        return Err(bad("--by is required"));
    }
    let v: Value = serde_json::from_slice(&read_capped(file)?).map_err(|e| bad(format!("{}: {e}", file.display())))?;
    if v["schema"] != DELIBERATE_SCHEMA {
        return Err(bad(format!("{}: not {DELIBERATE_SCHEMA} (`schema`, `entries: [{{facet, key, status, reason, ...}}]`)", file.display())));
    }
    let mut rows = vec![];
    for (i, e) in v["entries"].as_array().into_iter().flatten().enumerate() {
        let (facet, key, reason) = (e["facet"].as_str().unwrap_or(""), e["key"].as_str().unwrap_or(""), e["reason"].as_str().unwrap_or(""));
        if !FACETS.contains(&facet) || key.trim().is_empty() || reason.trim().is_empty() {
            return Err(bad(format!("{} entry {}: a declaration has `facet` ({}), `key` and `reason`", file.display(), i + 1, FACETS.join("|"))));
        }
        let it = e["item"].as_str().or(item);
        rows.push(declaration(facet, key, it, reason, by, e["status"].as_str(), e).map_err(|x| bad(format!("{} entry {}: {x}", file.display(), i + 1)))?);
    }
    append_declarations(&facts_dir(&folder(root, rr)), &rows)?;
    Ok(json!({ "recorded": rows.len(), "file": file.to_string_lossy().replace('\\', "/") }))
}

pub(crate) fn deliberates(fd: &Path) -> BTreeMap<(String, String, String), Value> {
    let mut m = BTreeMap::new();
    for l in std::fs::read_to_string(fd.join("deliberate.jsonl")).unwrap_or_default().lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            let k = (v["facet"].as_str().unwrap_or("").to_string(), v["key"].as_str().unwrap_or("").to_string(), v["item"].as_str().unwrap_or("*").to_string());
            if v["reason"].is_null() {
                m.remove(&k);
            } else {
                m.insert(k, v);
            }
        }
    }
    m
}

fn rel_delta(a: &Value, b: &Value) -> Option<f64> {
    let (x, y) = (a.as_f64()?, b.as_f64()?);
    let d = (x - y).abs();
    Some(if y.abs() > 0.0 { d / y.abs() } else { d })
}

/// How far apart two values are, 0..1, for ranking: numbers by relative difference, lists by the share not in common.
fn distance(a: &Value, b: &Value) -> f64 {
    if a == b {
        return 0.0;
    }
    if let Some(d) = rel_delta(a, b) {
        return d.min(1.0);
    }
    if let (Some(x), Some(y)) = (a.as_array(), b.as_array()) {
        let sx: BTreeSet<String> = x.iter().map(|v| v.to_string().to_lowercase()).collect();
        let sy: BTreeSet<String> = y.iter().map(|v| v.to_string().to_lowercase()).collect();
        let u = sx.union(&sy).count().max(1);
        return 1.0 - sx.intersection(&sy).count() as f64 / u as f64;
    }
    1.0
}

/// What `compare` shows: every cell, or those a filter keeps; `latest_only` reads the latest set alone (no source merge).
#[derive(Default, Clone)]
pub struct CmpOpts {
    pub latest_only: bool,
    /// a key glob (`*` any run): `market-binary.ticket*`
    pub key: Option<String>,
    pub viewport: Option<String>,
    pub state: Option<String>,
    pub variant: Option<String>,
    /// keep rows of this status (same, differs, only_a, only_b, unknown, deliberate, or an authored one)
    pub status: Option<String>,
}

/// The deliberate declaration that holds for a key against reference `b`: exact key for `b`, exact for every reference, then a
/// pattern for `b` or every reference.
pub(crate) fn declared<'a>(del: &'a BTreeMap<(String, String, String), Value>, facet: &str, key: &str, b: &str) -> Option<&'a Value> {
    del.get(&(facet.to_string(), key.to_string(), b.to_string())).or_else(|| del.get(&(facet.to_string(), key.to_string(), "*".to_string()))).or_else(|| {
        del.iter().find(|((f, pat, it), _)| f == facet && pat.contains('*') && (it == b || it == "*") && crate::anatomy::glob(pat, key)).map(|x| x.1)
    })
}

/// A dimension filter keeps a fact that has the value, or that does not carry the dimension at all (it holds in every one).
fn dim_ok(f: &Value, d: &str, want: Option<&str>) -> bool {
    want.is_none_or(|w| f[d].as_str().is_none_or(|v| v == w))
}

pub(crate) fn fact_ok(f: &Value, o: &CmpOpts) -> bool {
    o.key.as_deref().is_none_or(|k| crate::anatomy::glob(k, f["key"].as_str().unwrap_or(""))) && dim_ok(f, "viewport", o.viewport.as_deref()) && dim_ok(f, "state", o.state.as_deref()) && dim_ok(f, "variant", o.variant.as_deref())
}

pub fn compare_facet(fd: &Path, a: &str, b: &str, facet: &str) -> Value {
    compare_facet_opts(fd, &current_sets(fd), a, b, facet, &CmpOpts::default())
}

/// One facet of two subjects, side by side, cell by cell (key, viewport, state, variant): `same`, `differs`, `only_a`, `only_b`,
/// `unknown`, `deliberate` (with its reason and kind), or the status authored on a fact (ours first), the computed one kept as
/// `computed`. Each side's position, source and seen-at come along; `position_differs` when both sides place it and differently.
pub fn compare_facet_opts(fd: &Path, all: &[Value], a: &str, b: &str, facet: &str, o: &CmpOpts) -> Value {
    let del = deliberates(fd);
    let sa = combine(all, a, facet, o.latest_only);
    let sb = combine(all, b, facet, o.latest_only);
    let facts_of = |s: &Option<Value>| -> BTreeMap<String, Value> {
        s.as_ref().and_then(|s| s["facts"].as_array()).into_iter().flatten().filter(|f| fact_ok(f, o)).map(|f| (cell(f), f.clone())).collect()
    };
    let (fa, fb) = (facts_of(&sa), facts_of(&sb));
    let keys: BTreeSet<&String> = fa.keys().chain(fb.keys()).collect();
    let mut rows = vec![];
    for c in keys {
        let (x, y) = (fa.get(c), fb.get(c));
        let one = x.or(y).unwrap();
        let k = one["key"].as_str().unwrap_or("").to_string();
        let (va, vb) = (x.map(|f| f["value"].clone()).unwrap_or(Value::Null), y.map(|f| f["value"].clone()).unwrap_or(Value::Null));
        // REA: a value not observed is unknown coverage; it is never `same` as another unobserved value, and one side's
        // unobserved key is not a one-sided fact
        let unobserved = |f: Option<&Value>| f.is_some_and(|f| f["value"].is_null());
        let computed = match (x, y) {
            _ if unobserved(x) || unobserved(y) => "unknown",
            (Some(_), None) => "only_a",
            (None, Some(_)) => "only_b",
            _ if va == vb => "same",
            _ => "differs",
        };
        let d = declared(&del, facet, &k, b);
        let authored = x.and_then(|f| f["status"].as_str()).or_else(|| y.and_then(|f| f["status"].as_str()));
        let status = if d.is_some() && computed != "same" { "deliberate" } else { authored.unwrap_or(computed) };
        let reason = d.filter(|_| status == "deliberate").map(|d| d["reason"].clone()).or_else(|| x.map(|f| f["reason"].clone()).filter(|r| !r.is_null())).or_else(|| y.map(|f| f["reason"].clone()).filter(|r| !r.is_null())).unwrap_or(Value::Null);
        let ev = |f: Option<&Value>| f.map(|f| f["evidence"].clone()).unwrap_or(json!([]));
        let pos = |f: Option<&Value>| f.map(|f| f["position"].clone()).unwrap_or(Value::Null);
        let (pa, pb) = (pos(x), pos(y));
        rows.push(json!({ "key": k, "cell": c, "viewport": one["viewport"], "state": one["state"], "variant": one["variant"],
                          "status": status, "computed": computed, "reason": reason, "a": va, "b": vb,
                          "distance": if computed == "same" { 0.0 } else if va.is_null() || vb.is_null() { 1.0 } else { (distance(&va, &vb) * 1000.0).round() / 1000.0 },
                          "a_position": pa, "b_position": pb, "position_differs": !pa.is_null() && !pb.is_null() && pa != pb,
                          "a_confidence": x.map(|f| f["confidence"].clone()), "b_confidence": y.map(|f| f["confidence"].clone()),
                          "a_seen_at": x.map(|f| f["seen_at"].clone()), "b_seen_at": y.map(|f| f["seen_at"].clone()),
                          "a_source": x.map(|f| f["source"].clone()), "b_source": y.map(|f| f["source"].clone()),
                          "a_evidence": ev(x), "b_evidence": ev(y),
                          "deliberate": d.map(|d| json!({ "reason": d["reason"], "status": d["status"].as_str().unwrap_or("deliberate"), "by": d["by"], "at": d["at"] })) }));
    }
    if let Some(st) = o.status.as_deref() {
        rows.retain(|r| r["status"] == st || r["computed"] == st);
    }
    let head = |s: &Option<Value>| s.as_ref().map(|s| json!({ "set": s["id"], "tag": s["tag"], "round": s["round"], "date": s["date"], "recorded_at": s["recorded_at"], "reproduce": s["reproduce"], "sources": s["sources"] }));
    let mut lims = vec![];
    if sa.is_none() || sb.is_none() {
        lims.push(json!({ "code": "no_fact_set", "detail": format!("no {facet} facts for {}", if sa.is_none() { a } else { b }) }));
    }
    json!({ "facet": facet, "a": a, "b": b, "a_set": head(&sa), "b_set": head(&sb), "rows": rows, "limitations": lims })
}

/// `compare A B [--facet F] [--key GLOB] [--viewport V] [--state S] [--variant X] [--status S] [--latest-only]`: every facet (or
/// one) of two subjects side by side.
pub fn compare(root: &Path, rr: Option<&Path>, a: &str, b: &str, facet: Option<&str>) -> Result<Value> {
    compare_with(root, rr, a, b, facet, &CmpOpts::default())
}

pub fn compare_with(root: &Path, rr: Option<&Path>, a: &str, b: &str, facet: Option<&str>, o: &CmpOpts) -> Result<Value> {
    if let Some(f) = facet.filter(|f| !FACETS.contains(f)) {
        return Err(bad(format!("--facet `{f}` is one of {}", FACETS.join(", "))));
    }
    let fd = facts_dir(&folder(root, rr));
    let all = current_sets(&fd);
    let facets: Vec<Value> = FACETS.iter().filter(|f| facet.is_none_or(|x| x == **f)).map(|f| compare_facet_opts(&fd, &all, a, b, f, o)).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for f in &facets {
        for r in f["rows"].as_array().into_iter().flatten() {
            *counts.entry(r["status"].as_str().unwrap_or("").to_string()).or_default() += 1;
        }
    }
    let mut out = json!({ "a": a, "b": b, "counts": counts, "facets": facets });
    if let Some(an) = facets.iter().find(|f| f["facet"] == "anatomy") {
        out["anatomy"] = json!(crate::anatomy::summary(an["rows"].as_array().map(Vec::as_slice).unwrap_or(&[])));
    }
    Ok(out)
}

/// Where A differs from each reference, ranked: not deliberate, largest distance first (a fact only the reference has counts 1).
pub fn fact_gaps(fd: &Path, ours: &str, refs: &[String]) -> Vec<Value> {
    let mut v = vec![];
    for b in refs {
        for f in FACETS {
            let c = compare_facet(fd, ours, b, f);
            for r in c["rows"].as_array().into_iter().flatten() {
                if ["differs", "only_b", "unknown", "gap", "close"].contains(&r["status"].as_str().unwrap_or("")) {
                    v.push(json!({ "kind": "fact", "facet": f, "key": r["cell"], "reference": b, "status": r["status"], "reason": r["reason"], "ours": r["a"], "theirs": r["b"], "distance": r["distance"],
                                   "evidence": r["b_evidence"], "our_evidence": r["a_evidence"] }));
                }
            }
        }
    }
    v.sort_by(|x, y| y["distance"].as_f64().unwrap_or(0.0).total_cmp(&x["distance"].as_f64().unwrap_or(0.0)).then_with(|| x["facet"].as_str().cmp(&y["facet"].as_str())).then_with(|| x["key"].as_str().cmp(&y["key"].as_str())));
    v
}

pub fn deliberate_count(fd: &Path) -> usize {
    deliberates(fd).len()
}

pub fn compare_text(v: &Value) -> String {
    let mut s = format!("{} vs {}  {}\n", v["a"].as_str().unwrap_or(""), v["b"].as_str().unwrap_or(""), v["counts"]);
    if let Some(a) = v["anatomy"].as_array() {
        s += &format!("\n## anatomy by page type ({} = ours, {} = theirs; document order)\n", v["a"].as_str().unwrap_or(""), v["b"].as_str().unwrap_or(""));
        s += &crate::anatomy::summary_text(a);
    }
    for f in v["facets"].as_array().into_iter().flatten() {
        let rows = f["rows"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            s += &format!("\n## {}: no facts ({})\n", f["facet"].as_str().unwrap_or(""), f["limitations"]);
            continue;
        }
        s += &format!(
            "\n## {}  ({} round {} {} | {} round {} {})\n",
            f["facet"].as_str().unwrap_or(""),
            f["a"].as_str().unwrap_or(""),
            f["a_set"]["round"],
            f["a_set"]["date"].as_str().unwrap_or("-"),
            f["b"].as_str().unwrap_or(""),
            f["b_set"]["round"],
            f["b_set"]["date"].as_str().unwrap_or("-")
        );
        for r in rows {
            let ev = |k: &str| r[k].as_array().and_then(|a| a.first()).and_then(|e| e["ref"].as_str()).map(|x| format!(" [{x}]")).unwrap_or_default();
            let pos = |k: &str| if r[k].is_object() { format!("{{{}}} ", position_text(&r[k])) } else { String::new() };
            let why = match (r["deliberate"]["reason"].as_str().filter(|_| r["status"] == "deliberate"), r["reason"].as_str()) {
                (Some(x), _) => format!("  (kept: {x})"),
                (None, Some(x)) => format!("  ({x})"),
                _ => String::new(),
            };
            s += &format!(
                "  {:<10} {}: {}{} | {}{}{}{}{}\n",
                r["status"].as_str().unwrap_or(""),
                r["cell"].as_str().or(r["key"].as_str()).unwrap_or(""),
                pos("a_position"),
                short(&r["a"]),
                pos("b_position"),
                short(&r["b"]),
                ev("a_evidence"),
                ev("b_evidence"),
                why
            );
        }
    }
    s
}

pub fn short(v: &Value) -> String {
    let s = match v {
        Value::Null => "-".to_string(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    };
    if s.chars().count() > 70 {
        format!("{}...", s.chars().take(67).collect::<String>())
    } else {
        s
    }
}
