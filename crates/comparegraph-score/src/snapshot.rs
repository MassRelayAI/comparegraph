//! Replayable web snapshots: a captured reference page kept whole so a later round can measure it again offline, and diffed
//! against a fresh capture to tell when the reference changed.
//!
//! The idea is REA's environment bundle (Reverse Engineer Anything, MIT, Copyright (c) 2026 morluto, github.com/morluto/rea at
//! a016743): the capture is retained whole as evidence, and a manifest projected from it cites its records by request line and
//! carries no bodies or headers, naming the evidence it came from (`parent_evidence_id`), so it can never be served from records
//! it did not cite (docs/agent-environments.md "What a manifest is"; src/application/environment/environmentBuild.ts). The
//! comparison answers `unknown`, never `same`, when a side is incomplete, as REA's network comparison does
//! (src/domain/browserScenarioNetworkComparison.ts). Our own code; no REA line is copied.
//!
//! Store: the HAR (bodies embedded) is a content-addressed blob (`evidence/blobs/<aa>/<sha>.har`); the manifest is
//! `evidence/snapshots/<snapshot id>.json` (`web-snapshot/1`). The driver writes the HAR (Playwright `recordHar`) and replays it
//! (`routeFromHAR`, `notFound: abort`: nothing reaches the network).

use crate::evidence;
use crate::facts::content_id;
use crate::reviews::{bad, folder};
use comparegraph_core::error::{AppError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SCHEMA: &str = "web-snapshot/1";
/// a HAR with its bodies is larger than a review file; still bounded
const MAX_HAR: u64 = 64 * 1024 * 1024;

pub fn snapshots_dir(dir: &Path) -> PathBuf {
    evidence::evidence_dir(dir).join("snapshots")
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect()
}

/// Record the snapshots of a check-run bundle (`snapshots: [{item, page, viewport, url, at, har, entries, complete, ...}]`).
pub fn record_bundle(dir: &Path, m: &Value, bundle: &Path, run_id: &str, round: u32, date: &str, reproduce: &str) -> Result<Vec<Value>> {
    let ev = evidence::evidence_dir(dir);
    let sd = snapshots_dir(dir);
    let mut out = vec![];
    for s in m["snapshots"].as_array().into_iter().flatten() {
        let rel = s["har"].as_str().unwrap_or("");
        if rel.is_empty() || rel.contains("..") || Path::new(rel).is_absolute() {
            return Err(bad(format!("a snapshot names `{rel}`: a bundle file is a relative path inside it")));
        }
        let p = bundle.join(rel);
        let len = std::fs::metadata(&p).map_err(|e| AppError::Io(p.clone(), e))?.len();
        if len > MAX_HAR {
            return Err(bad(format!("{} is {len} bytes; a snapshot is at most {MAX_HAR}", p.display())));
        }
        let bytes = std::fs::read(&p).map_err(|e| AppError::Io(p.clone(), e))?;
        let (sha, _, _) = evidence::put_blob(&ev, &bytes, "har")?;
        let shot = match s["shot"].as_str().filter(|x| !x.is_empty() && !x.contains("..")) {
            Some(r) => match std::fs::read(bundle.join(r)) {
                Ok(b) => Value::String(evidence::put_blob(&ev, &b, "png")?.0),
                Err(_) => Value::Null,
            },
            None => Value::Null,
        };
        let (item, page, vp) = (s["item"].as_str().unwrap_or(""), s["page"].as_str().unwrap_or(""), s["viewport"].as_str().unwrap_or(""));
        let id = format!("{}--{}--{}--{date}-r{round}", safe(item), safe(page), safe(vp));
        let entries = s["entries"].as_array().cloned().unwrap_or_default();
        let mut lim = vec![];
        if s["complete"] == false {
            lim.push(json!({ "code": "bodies_missing", "detail": format!("{} response bodies were not captured; a diff over them is unknown", s["missing_bodies"]) }));
        }
        lim.push(json!({ "code": "rendered_page_only", "detail": "what the browser fetched for this page at this viewport; pages and states not visited are not in it" }));
        let mut man = json!({
            "schema": SCHEMA, "snapshot_id": id, "item": item, "page": page, "viewport": vp, "theme": s["theme"], "url": s["url"], "route": s["route"],
            "at": s["at"], "date": date, "round": round, "subject_sha": s["subject_sha"],
            "parent_evidence_id": crate::facts::evidence_id(&format!("evidence-run:{run_id}")), "run": run_id,
            "har": { "sha256": sha, "bytes": bytes.len() }, "shot": shot,
            "entries": entries, "complete": s["complete"] != false, "provider": "comparegraph measure.mjs (Playwright recordHar)",
            "predicate_type": "cg.web-snapshot", "confidence": "observed", "authority": "external-service", "limitations": lim, "reproduce": reproduce,
            "replay": format!("a subject with \"replay\": \"{id}\" (or true for the latest) in a check spec opens this page from the HAR, offline"),
        });
        man["evidence_id"] = json!(content_id(&man, &["at", "run", "parent_evidence_id", "reproduce"]));
        std::fs::create_dir_all(&sd).map_err(|e| AppError::Io(sd.clone(), e))?;
        let f = sd.join(format!("{id}.json"));
        if f.is_file() {
            let old: Value = serde_json::from_slice(&std::fs::read(&f).map_err(|e| AppError::Io(f.clone(), e))?).unwrap_or(Value::Null);
            if old["evidence_id"] != man["evidence_id"] {
                return Err(bad(format!("snapshot {id} exists with other content; record the next round (--round next) instead of overwriting it")));
            }
        } else {
            std::fs::write(&f, serde_json::to_vec_pretty(&man).unwrap_or_default()).map_err(|e| AppError::Io(f.clone(), e))?;
        }
        out.push(json!({ "snapshot_id": id, "har": sha, "entries": man["entries"].as_array().map_or(0, Vec::len), "complete": man["complete"] }));
    }
    Ok(out)
}

fn all(dir: &Path) -> Vec<Value> {
    let mut v: Vec<Value> = std::fs::read_dir(snapshots_dir(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()))
        .filter(|m| m["schema"] == SCHEMA)
        .collect();
    v.sort_by(|a, b| a["at"].as_str().unwrap_or("").cmp(b["at"].as_str().unwrap_or("")).then(a["snapshot_id"].as_str().cmp(&b["snapshot_id"].as_str())));
    v
}

/// `snapshot list [--item I]`
pub fn list(root: &Path, rr: Option<&Path>, item: Option<&str>) -> Result<Value> {
    let dir = folder(root, rr);
    let rows: Vec<Value> = all(&dir)
        .into_iter()
        .filter(|m| item.is_none_or(|i| m["item"] == i))
        .map(|m| json!({ "snapshot_id": m["snapshot_id"], "item": m["item"], "page": m["page"], "viewport": m["viewport"], "url": m["url"], "at": m["at"], "round": m["round"],
                         "entries": m["entries"].as_array().map_or(0, Vec::len), "complete": m["complete"], "har": m["har"]["sha256"], "har_held": evidence::blob_path(&evidence::evidence_dir(&dir), m["har"]["sha256"].as_str().unwrap_or("")).is_some_and(|p| p.is_file()) }))
        .collect();
    Ok(json!({ "snapshots": rows }))
}

fn key(e: &Value) -> String {
    format!("{} {}", e["method"].as_str().unwrap_or("GET"), e["url"].as_str().unwrap_or(""))
}

/// `snapshot diff A [B]`: A and B are snapshot ids; with one id, or `ITEM PAGE@VIEWPORT`, the latest two of that page.
/// Entries pair by request line (method and URL without its query) as multisets; a pair whose body hash differs is `changed`.
/// The page itself (the first HTML document) is reported apart. Verdict: `changed`, `same`, or `unknown` when a side is incomplete
/// and nothing changed in what both hold.
pub fn diff(root: &Path, rr: Option<&Path>, a: &str, b: Option<&str>) -> Result<Value> {
    let dir = folder(root, rr);
    let snaps = all(&dir);
    let by_id = |id: &str| snaps.iter().find(|m| m["snapshot_id"] == id).cloned();
    let (old, new) = match (by_id(a), b.and_then(by_id)) {
        (Some(x), Some(y)) => (x, y),
        _ => {
            // `ITEM PAGE@VP`, or one snapshot id: the latest two of that page
            let (item, pv) = match (by_id(a), b) {
                (Some(x), None) => (x["item"].as_str().unwrap_or("").to_string(), format!("{}@{}", x["page"].as_str().unwrap_or(""), x["viewport"].as_str().unwrap_or(""))),
                _ => (a.to_string(), b.unwrap_or("").to_string()),
            };
            let (page, vp) = pv.split_once('@').ok_or_else(|| bad("snapshot diff A B (two snapshot ids), A (the latest two of its page), or ITEM PAGE@VIEWPORT"))?;
            let same: Vec<&Value> = snaps.iter().filter(|m| m["item"] == item.as_str() && m["page"] == page && m["viewport"] == vp).collect();
            if same.len() < 2 {
                return Err(AppError::structured("not_found", format!("{item} {page}@{vp} has {} snapshot(s); a diff needs two", same.len()), Some("record another round with a spec whose subject has \"snapshot\": true".into()), None));
            }
            (same[same.len() - 2].clone(), same[same.len() - 1].clone())
        }
    };
    let index = |m: &Value| {
        let mut x: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for e in m["entries"].as_array().into_iter().flatten() {
            x.entry(key(e)).or_default().push(e.clone());
        }
        x
    };
    let (ia, ib) = (index(&old), index(&new));
    let (mut added, mut removed, mut changed, mut same_n, mut unknown_n) = (vec![], vec![], vec![], 0usize, 0usize);
    let keys: std::collections::BTreeSet<&String> = ia.keys().chain(ib.keys()).collect();
    for k in keys {
        let (xa, xb) = (ia.get(k).cloned().unwrap_or_default(), ib.get(k).cloned().unwrap_or_default());
        let n = xa.len().min(xb.len());
        for i in 0..n {
            let (ha, hb) = (&xa[i]["sha256"], &xb[i]["sha256"]);
            if ha.is_null() || hb.is_null() {
                unknown_n += 1;
            } else if ha == hb && xa[i]["status"] == xb[i]["status"] {
                same_n += 1;
            } else {
                changed.push(json!({ "request": k, "mime": xb[i]["mime"], "status": [xa[i]["status"], xb[i]["status"]], "size": [xa[i]["size"], xb[i]["size"]] }));
            }
        }
        for e in xa.iter().skip(n) {
            removed.push(json!({ "request": k, "mime": e["mime"] }));
        }
        for e in xb.iter().skip(n) {
            added.push(json!({ "request": k, "mime": e["mime"] }));
        }
    }
    let doc = |m: &Value| m["entries"].as_array().and_then(|v| v.iter().find(|e| e["mime"] == "text/html").cloned()).unwrap_or(Value::Null);
    let (da, db) = (doc(&old), doc(&new));
    let document = if da.is_null() || db.is_null() || da["sha256"].is_null() || db["sha256"].is_null() {
        "unknown"
    } else if da["sha256"] == db["sha256"] {
        "same"
    } else {
        "changed"
    };
    let complete = old["complete"] != false && new["complete"] != false;
    let verdict = if !changed.is_empty() || !added.is_empty() || !removed.is_empty() || document == "changed" {
        "changed"
    } else if complete && unknown_n == 0 && document != "unknown" {
        "same"
    } else {
        "unknown"
    };
    let mut lim = vec![];
    if !complete || unknown_n > 0 {
        lim.push(json!({ "code": "incomplete_capture", "detail": format!("{unknown_n} paired request(s) lack a body hash; `same` is never claimed over them") }));
    }
    lim.push(json!({ "code": "network_level", "detail": "a byte change in a response is a change; whether it changes what the page shows is for a check run over both snapshots to say" }));
    let cap = |v: &mut Vec<Value>| {
        let n = v.len();
        v.truncate(40);
        n
    };
    let (nc, na, nr) = (cap(&mut changed), cap(&mut added), cap(&mut removed));
    Ok(json!({
        "a": { "snapshot_id": old["snapshot_id"], "at": old["at"], "round": old["round"], "entries": old["entries"].as_array().map_or(0, Vec::len) },
        "b": { "snapshot_id": new["snapshot_id"], "at": new["at"], "round": new["round"], "entries": new["entries"].as_array().map_or(0, Vec::len) },
        "verdict": verdict, "document": document,
        "counts": { "same": same_n, "changed": nc, "added": na, "removed": nr, "unknown": unknown_n },
        "changed": changed, "added": added, "removed": removed, "limitations": lim,
    }))
}

pub fn diff_text(v: &Value) -> String {
    let c = &v["counts"];
    let mut s = format!(
        "{} ({}) -> {} ({}): {} (page document {})\n  same {}  changed {}  added {}  removed {}  unknown {}\n",
        v["a"]["snapshot_id"].as_str().unwrap_or(""), v["a"]["at"].as_str().unwrap_or(""), v["b"]["snapshot_id"].as_str().unwrap_or(""), v["b"]["at"].as_str().unwrap_or(""),
        v["verdict"].as_str().unwrap_or(""), v["document"].as_str().unwrap_or(""), c["same"], c["changed"], c["added"], c["removed"], c["unknown"]
    );
    for (k, label) in [("changed", "~"), ("added", "+"), ("removed", "-")] {
        for e in v[k].as_array().into_iter().flatten().take(12) {
            s.push_str(&format!("  {label} {} ({})\n", e["request"].as_str().unwrap_or(""), e["mime"].as_str().unwrap_or("")));
        }
    }
    s
}

pub fn list_text(v: &Value) -> String {
    let mut s = String::new();
    for r in v["snapshots"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "{}  {}  {} entries{}{}\n",
            r["snapshot_id"].as_str().unwrap_or(""),
            r["at"].as_str().unwrap_or(""),
            r["entries"],
            if r["complete"] == false { ", incomplete" } else { "" },
            if r["har_held"] == false { ", HAR pruned" } else { "" }
        ));
    }
    if s.is_empty() {
        s.push_str("no snapshots: a check spec whose subject has \"snapshot\": true records one per page and viewport\n");
    }
    s
}
