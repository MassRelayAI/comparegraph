//! The evidence store of check runs (CG2): what a measurement stood on, kept so an agent reads the description and the value
//! instead of opening a page. Lean by default:
//! - per cell: the measured value (JSON), a one-line description, a cropped screenshot of the element(s) measured and the
//!   element's outerHTML (trimmed), each with its ISO timestamp, the subject's git sha, viewport, theme and round;
//! - per run: one full-page screenshot per subject, page, viewport and theme for context; the raw full-page HTML only when asked
//!   (`--keep-html`), and both prunable by rounds (`evidence prune --keep-rounds N`). Crops and snippets are never pruned: run
//!   files cite them as `evidence:<sha256>`.
//!
//! Blobs are content-addressed (`<reviews>/evidence/blobs/<aa>/<sha256>.<ext>`): an identical image is stored once. One manifest
//! per run (`<reviews>/evidence/runs/<run id>.json`, `evidence-run/1`), never rewritten. The engine reads and writes files only.
use crate::reviews::{bad, folder, list_runs, read_capped};
use comparegraph_core::domain::actionlog::sha256_hex;
use comparegraph_core::error::{AppError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const MANIFEST_SCHEMA: &str = "evidence-run/1";
/// The kinds a prune may delete (context of older rounds). Crops and snippets are evidence of a cell and stay.
pub const PRUNABLE: [&str; 2] = ["shot", "html"];

pub fn evidence_dir(reviews: &Path) -> PathBuf {
    reviews.join("evidence")
}

fn ext_ok(e: &str) -> bool {
    !e.is_empty() && e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The file of a blob, whatever its extension; `None` when the store does not hold it.
pub fn blob_path(evdir: &Path, sha: &str) -> Option<PathBuf> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let d = evdir.join("blobs").join(&sha[..2]);
    let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_stem().is_some_and(|s| s.to_string_lossy() == sha) && p.is_file())
        .collect();
    v.sort();
    v.into_iter().next()
}

/// Store bytes under their sha256; `(sha256, path, new)`. An identical blob already stored is not written again.
pub fn put_blob(evdir: &Path, bytes: &[u8], ext: &str) -> Result<(String, PathBuf, bool)> {
    let sha = sha256_hex(bytes);
    if let Some(p) = blob_path(evdir, &sha) {
        return Ok((sha, p, false));
    }
    let ext = if ext_ok(ext) { ext.to_ascii_lowercase() } else { "bin".into() };
    let p = evdir.join("blobs").join(&sha[..2]).join(format!("{sha}.{ext}"));
    comparegraph_core::fsio::write_verified(&p, bytes)?;
    Ok((sha, p, true))
}

pub fn manifest_path(evdir: &Path, run_id: &str) -> PathBuf {
    evdir.join("runs").join(format!("{run_id}.json"))
}

/// Write a run's manifest once; the same bytes again are a no-op, other bytes are refused (a manifest is never rewritten).
pub fn write_manifest(evdir: &Path, run_id: &str, m: &Value) -> Result<PathBuf> {
    let p = manifest_path(evdir, run_id);
    let out = format!("{}\n", serde_json::to_string_pretty(m).unwrap()).into_bytes();
    if p.is_file() {
        if read_capped(&p)? != out {
            return Err(bad(format!("the evidence manifest of {run_id} exists with other content; a manifest is never rewritten")));
        }
        return Ok(p);
    }
    comparegraph_core::fsio::write_verified(&p, &out)?;
    Ok(p)
}

pub fn read_manifest(evdir: &Path, run_id: &str) -> Option<Value> {
    let b = read_capped(&manifest_path(evdir, run_id)).ok()?;
    serde_json::from_slice(&b).ok()
}

/// Every manifest on disk, `(run id, manifest)`, sorted by run id.
pub fn all_manifests(evdir: &Path) -> Vec<(String, Value)> {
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
    let base = evdir.join("runs");
    let mut files = vec![];
    walk(&base, &mut files);
    let mut v: Vec<(String, Value)> = files
        .into_iter()
        .filter_map(|f| {
            let m: Value = serde_json::from_slice(&read_capped(&f).ok()?).ok()?;
            (m["schema"] == MANIFEST_SCHEMA).then(|| (m["run"].as_str().unwrap_or_default().to_string(), m))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// A blob reference of a manifest with its path on this machine and whether it is still held.
fn located(evdir: &Path, b: &Value) -> Value {
    let Some(sha) = b["sha256"].as_str() else { return Value::Null };
    let mut o = b.clone();
    match blob_path(evdir, sha) {
        Some(p) => {
            o["path"] = json!(p.to_string_lossy().replace('\\', "/"));
            o["held"] = json!(true);
        }
        None => {
            o["held"] = json!(false);
            o["pruned"] = json!(true);
        }
    }
    o
}

fn locate_cell(evdir: &Path, c: &Value) -> Value {
    let mut c = c.clone();
    if let Some(ctx) = c["contexts"].as_array_mut() {
        for x in ctx.iter_mut() {
            for k in ["crop", "snippet"] {
                if !x[k].is_null() {
                    x[k] = located(evdir, &x[k]);
                }
            }
        }
    }
    c
}

/// The run a query names: a run id, or the latest run with a manifest of a rubric.
fn pick_run(evdir: &Path, dir: &Path, which: &str) -> Result<String> {
    if which.matches('/').count() == 2 {
        return Ok(which.to_string());
    }
    let (runs, _) = list_runs(dir, Some(which), None);
    let sup: BTreeSet<String> = runs.iter().filter_map(|l| l.run.supersedes.clone()).collect();
    runs.iter()
        .filter(|l| !sup.contains(&l.run.id) && manifest_path(evdir, &l.run.id).is_file())
        .max_by(|a, b| (&a.run.date, a.run.round, &a.run.id).cmp(&(&b.run.date, b.run.round, &b.run.id)))
        .map(|l| l.run.id.clone())
        .ok_or_else(|| AppError::NotFound(format!("no run of `{which}` has evidence (give a run id or a rubric that a check run recorded)")))
}

/// `evidence show RUN|RUBRIC [--item I] [--dimension D]`: per cell the description, value, score, worst context and, per context,
/// the timestamp, viewport, theme, route and the crop and snippet files; the run's context shots.
pub fn show(root: &Path, rr: Option<&Path>, which: &str, item: Option<&str>, dimension: Option<&str>) -> Result<Value> {
    let dir = folder(root, rr);
    let ev = evidence_dir(&dir);
    let id = pick_run(&ev, &dir, which)?;
    let m = read_manifest(&ev, &id).ok_or_else(|| AppError::NotFound(format!("run {id} has no evidence manifest (it was not recorded by a check run)")))?;
    let cells: Vec<Value> = m["cells"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|c| item.is_none_or(|i| c["item"] == i) && dimension.is_none_or(|d| c["dimension"] == d))
        .map(|c| locate_cell(&ev, c))
        .collect();
    let contexts: Vec<Value> = m["contexts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| item.is_none_or(|i| c["item"] == i))
        .map(|mut c| {
            for k in ["shot", "html"] {
                if !c[k].is_null() {
                    c[k] = located(&ev, &c[k]);
                }
            }
            c
        })
        .collect();
    Ok(json!({ "run": id, "rubric": m["rubric"], "round": m["round"], "date": m["date"], "recorded_at": m["recorded_at"], "tool": m["tool"],
               "driver": m["driver"], "spec": m["spec"], "cells": cells, "contexts": contexts }))
}

pub fn show_text(v: &Value) -> String {
    let mut s = format!(
        "run {}  round {}  recorded {}  tool {}\n",
        v["run"].as_str().unwrap_or(""),
        v["round"],
        v["recorded_at"].as_str().unwrap_or(""),
        v["tool"].as_str().unwrap_or("")
    );
    for c in v["cells"].as_array().into_iter().flatten() {
        s += &format!(
            "\n{} / {}: {}\n  value {}  score {}  {}\n  subject sha {}\n",
            c["item"].as_str().unwrap_or(""),
            c["dimension"].as_str().unwrap_or(""),
            c["description"].as_str().unwrap_or(""),
            c["value"],
            if c["score"].is_null() { "measured, not scored".to_string() } else { c["score"].to_string() },
            c["verdict"].as_str().unwrap_or(""),
            c["subject_sha"].as_str().unwrap_or("-"),
        );
        for x in c["contexts"].as_array().into_iter().flatten() {
            s += &format!(
                "  - {} {} {} at {}: {}{}{}{}\n",
                x["page"].as_str().unwrap_or(""),
                x["viewport"].as_str().unwrap_or(""),
                x["theme"].as_str().unwrap_or(""),
                x["at"].as_str().unwrap_or(""),
                x["value"],
                x["selector"].as_str().map(|q| format!("  selector {q}")).unwrap_or_default(),
                x["crop"]["path"].as_str().map(|q| format!("\n      crop {q}")).unwrap_or_default(),
                x["snippet"]["path"].as_str().map(|q| format!("\n      html {q}")).unwrap_or_default(),
            );
        }
    }
    s
}

/// `evidence prune --keep-rounds N [--apply]`: the context blobs (page shots, full-page HTML) of manifests outside the last N rounds
/// of their rubric and repo, when no kept manifest and no run file still names them. A plan by default; `--apply` deletes and appends
/// one line per blob to `evidence/prune-log.jsonl`. Manifests and run files are never touched: a pruned blob shows `pruned: true`.
pub fn prune(root: &Path, rr: Option<&Path>, keep_rounds: u32, apply: bool) -> Result<Value> {
    if keep_rounds == 0 {
        return Err(bad("--keep-rounds must be at least 1"));
    }
    let dir = folder(root, rr);
    let ev = evidence_dir(&dir);
    let manifests = all_manifests(&ev);
    // the rounds kept per (rubric, repo): the highest N
    let mut rounds: BTreeMap<(String, String), BTreeSet<u64>> = BTreeMap::new();
    let key = |m: &Value| (m["rubric"].as_str().unwrap_or("").to_string(), m["repo"].as_str().unwrap_or("").to_string());
    for (_, m) in &manifests {
        rounds.entry(key(m)).or_default().insert(m["round"].as_u64().unwrap_or(0));
    }
    let kept_round = |m: &Value| {
        let r = m["round"].as_u64().unwrap_or(0);
        rounds.get(&key(m)).is_some_and(|s| s.iter().rev().take(keep_rounds as usize).any(|x| *x == r))
    };
    let blobs_of = |m: &Value, kinds: &[&str]| -> Vec<(String, String)> {
        let mut v = vec![];
        for c in m["contexts"].as_array().into_iter().flatten() {
            for k in kinds.iter().filter(|k| PRUNABLE.contains(k)) {
                if let Some(s) = c[*k]["sha256"].as_str() {
                    v.push((s.to_string(), k.to_string()));
                }
            }
        }
        for c in m["cells"].as_array().into_iter().flatten() {
            for x in c["contexts"].as_array().into_iter().flatten() {
                for k in kinds.iter().filter(|k| ["crop", "snippet"].contains(k)) {
                    if let Some(s) = x[*k]["sha256"].as_str() {
                        v.push((s.to_string(), k.to_string()));
                    }
                }
            }
        }
        v
    };
    let mut keep: BTreeSet<String> = BTreeSet::new();
    for (_, m) in manifests.iter().filter(|(_, m)| kept_round(m)) {
        keep.extend(blobs_of(m, &["shot", "html", "crop", "snippet"]).into_iter().map(|x| x.0));
    }
    for (_, m) in &manifests {
        keep.extend(blobs_of(m, &["crop", "snippet"]).into_iter().map(|x| x.0));
    }
    // a run file citing a blob keeps it
    let (runs, _) = list_runs(&dir, None, None);
    for l in &runs {
        for c in &l.run.cells {
            for r in &c.refs {
                if let Some(s) = r.text.strip_prefix("evidence:") {
                    keep.insert(s.to_string());
                }
            }
        }
    }
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    for (id, m) in manifests.iter().filter(|(_, m)| !kept_round(m)) {
        for (sha, kind) in blobs_of(m, &PRUNABLE) {
            if keep.contains(&sha) {
                continue;
            }
            if let Some(p) = blob_path(&ev, &sha) {
                let bytes = std::fs::metadata(&p).map(|x| x.len()).unwrap_or(0);
                out.entry(sha.clone()).or_insert_with(|| json!({ "sha256": sha, "kind": kind, "run": id, "path": p.to_string_lossy().replace('\\', "/"), "bytes": bytes }));
            }
        }
    }
    let list: Vec<Value> = out.into_values().collect();
    let total: u64 = list.iter().filter_map(|x| x["bytes"].as_u64()).sum();
    if apply {
        let log = ev.join("prune-log.jsonl");
        let mut lines = std::fs::read_to_string(&log).unwrap_or_default();
        for x in &list {
            let p = PathBuf::from(x["path"].as_str().unwrap_or_default());
            std::fs::remove_file(&p).map_err(|e| AppError::Io(p.clone(), e))?;
            lines += &format!("{}\n", json!({ "at": comparegraph_core::store::now_iso(), "sha256": x["sha256"], "kind": x["kind"], "run": x["run"], "keep_rounds": keep_rounds }));
        }
        if !list.is_empty() {
            comparegraph_core::fsio::write_verified(&log, lines.as_bytes())?;
        }
    }
    Ok(json!({ "apply": apply, "keep_rounds": keep_rounds, "bytes": total, if apply { "deleted" } else { "would_delete" }: list }))
}
