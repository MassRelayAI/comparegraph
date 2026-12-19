//! Check runs (CG2): a declarative spec (`check-spec/1`, JSON) names a rubric, the subjects (ours live on a URL; references live
//! or from stored captures), the pages, viewports and themes, and the measurements with the thresholds that turn a value into a
//! score. A driver outside the engine (a headless browser: `tools/checks/measure.mjs`) measures and writes a bundle
//! (`check-measured/1`: values, contexts, crops, snippets, page shots, facts); `checks record` stores the evidence content-addressed,
//! scores each value by the spec's bands, and records one run through the same import every scored round uses. `checks run` spawns
//! the driver the spec names and records what it wrote.
//!
//! The engine never judges: a score here is the spec's threshold applied to a measured number, written down by whoever wrote the
//! spec (its sha256 is the run's `model`), and a measure with no `score` rule, or a subject marked `scored: false`, is a measured
//! cell (value, no score). The engine makes no network call: the driver does, and only when `checks run` is asked to spawn it.
use crate::evidence::{self, put_blob};
use crate::reviews::{self, bad, folder, list_runs, read_capped, ImportOpts};
use comparegraph_core::domain::actionlog::sha256_hex;
use comparegraph_core::error::{AppError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SPEC_SCHEMA: &str = "check-spec/1";
pub const MEASURED_SCHEMA: &str = "check-measured/1";

#[derive(Debug, Clone)]
pub struct Spec {
    pub path: PathBuf,
    pub sha256: String,
    pub raw: Value,
    pub rubric: String,
    pub repo: String,
    pub juror: String,
    pub subjects: Vec<Value>,
    pub measures: Vec<Value>,
}

pub fn load_spec(p: &Path) -> Result<Spec> {
    let bytes = read_capped(p)?;
    let raw: Value = serde_json::from_slice(&bytes).map_err(|e| bad(format!("{}: {e}", p.display())))?;
    if raw["schema"] != SPEC_SCHEMA {
        return Err(bad(format!("{} is not a {SPEC_SCHEMA} spec (\"schema\": \"{SPEC_SCHEMA}\")", p.display())));
    }
    let s = |k: &str, d: &str| raw[k].as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string();
    let rubric = s("rubric", "");
    if rubric.is_empty() {
        return Err(bad(format!("{}: `rubric` names the rubric the checks score", p.display())));
    }
    let subjects = raw["subjects"].as_array().cloned().unwrap_or_default();
    let measures = raw["measures"].as_array().cloned().unwrap_or_default();
    if subjects.is_empty() || measures.is_empty() {
        return Err(bad(format!("{}: a spec needs `subjects` and `measures`", p.display())));
    }
    for (i, x) in subjects.iter().enumerate() {
        if x["item"].as_str().is_none_or(str::is_empty) {
            return Err(bad(format!("{}: subject {} has no `item`", p.display(), i + 1)));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for (i, m) in measures.iter().enumerate() {
        let id = m["id"].as_str().unwrap_or("");
        if id.is_empty() || !seen.insert(id.to_string()) {
            return Err(bad(format!("{}: measure {} needs a unique `id`", p.display(), i + 1)));
        }
        if let Some(r) = m.get("score").filter(|r| !r.is_null()) {
            check_rule(r).map_err(|e| bad(format!("{}: measure `{id}`: {e}", p.display())))?;
        }
    }
    Ok(Spec {
        path: p.to_path_buf(),
        sha256: sha256_hex(&bytes),
        rubric,
        repo: s("repo", "checks"),
        juror: s("juror", "check"),
        raw,
        subjects,
        measures,
    })
}

const OPS: [&str; 5] = ["le", "lt", "ge", "gt", "eq"];

fn check_rule(r: &Value) -> std::result::Result<(), String> {
    let bands = r["bands"].as_array().ok_or("`score` needs `bands`: [{\"le\": N, \"score\": S}, ...]")?;
    for b in bands {
        let ops: Vec<&str> = OPS.iter().copied().filter(|o| b.get(*o).is_some()).collect();
        if ops.len() != 1 || !b["score"].is_number() {
            return Err(format!("a band is one of {} with a `score`: {b}", OPS.join("|")));
        }
    }
    if !r["else"].is_null() && !r["else"].is_number() {
        return Err("`else` is a score".into());
    }
    Ok(())
}

/// The score the spec's bands give a value, and the band in words; `None` when no band matches and there is no `else`, or the
/// value is not a number for a numeric band.
pub fn score_value(rule: &Value, v: &Value) -> Option<(f64, String)> {
    for b in rule["bands"].as_array()? {
        let s = b["score"].as_f64()?;
        for op in OPS {
            let Some(t) = b.get(op) else { continue };
            let hit = if op == "eq" {
                t == v || (t.as_f64().is_some() && t.as_f64() == v.as_f64())
            } else {
                match (v.as_f64(), t.as_f64()) {
                    (Some(x), Some(t)) => match op {
                        "le" => x <= t,
                        "lt" => x < t,
                        "ge" => x >= t,
                        _ => x > t,
                    },
                    _ => false,
                }
            };
            if hit {
                let sym = match op { "le" => "<=", "lt" => "<", "ge" => ">=", "gt" => ">", _ => "=" };
                return Some((s, format!("{sym} {t} -> {}", reviews::num(s))));
            }
        }
    }
    // `else` catches a number or a yes/no no band names; a value in words stays measured, not scored
    if !(v.is_number() || v.is_boolean()) {
        return None;
    }
    rule["else"].as_f64().map(|s| (s, format!("no band -> {}", reviews::num(s))))
}

fn csv_q(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\"").replace(['\n', '\r'], " "))
    } else {
        s.to_string()
    }
}

fn compact(v: &Value) -> String {
    let s = match v {
        Value::String(s) => s.clone(),
        o => o.to_string(),
    };
    if s.chars().count() > 160 {
        format!("{}...", s.chars().take(157).collect::<String>())
    } else {
        s
    }
}

pub enum Round {
    Next,
    N(u32),
}
pub fn parse_round(s: &str) -> Result<Round> {
    if s == "next" {
        return Ok(Round::Next);
    }
    s.parse::<u32>().ok().filter(|n| *n >= 1).map(Round::N).ok_or_else(|| bad(format!("--round `{s}` is a number from 1 or `next`")))
}

pub struct RecordOpts<'a> {
    pub spec: &'a Path,
    pub measured: &'a Path,
    pub round: &'a str,
    pub by: &'a str,
    pub date: Option<&'a str>,
    pub keep_html: bool,
    pub rerun: bool,
    pub dry_run: bool,
}

/// A file the bundle names, under the bundle folder only.
fn bundle_file(dir: &Path, rel: &str) -> Result<Vec<u8>> {
    if rel.is_empty() || rel.contains("..") || Path::new(rel).is_absolute() {
        return Err(bad(format!("the bundle names `{rel}`: a file of the bundle is a relative path inside it")));
    }
    read_capped(&dir.join(rel))
}

fn ext_of(rel: &str) -> String {
    Path::new(rel).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "bin".into())
}

/// Store a bundle file in the evidence store (or only hash it on a dry run); the manifest's blob reference.
fn blob(ev: &Path, dir: &Path, rel: Option<&str>, dry: bool) -> Result<Value> {
    let Some(rel) = rel.filter(|r| !r.is_empty()) else { return Ok(Value::Null) };
    let bytes = bundle_file(dir, rel)?;
    let ext = ext_of(rel);
    let sha = if dry { sha256_hex(&bytes) } else { put_blob(ev, &bytes, &ext)?.0 };
    Ok(json!({ "sha256": sha, "ext": ext, "bytes": bytes.len() }))
}

fn ctx_key(x: &Value) -> String {
    format!("{} {} {}", x["page"].as_str().unwrap_or("-"), x["viewport"].as_str().unwrap_or("-"), x["theme"].as_str().unwrap_or("-"))
}

/// `checks record SPEC --measured DIR --round N|next --by W`: what the driver measured, scored by the spec, stored and recorded.
pub fn record(root: &Path, rr: Option<&Path>, o: &RecordOpts) -> Result<Value> {
    let spec = load_spec(o.spec)?;
    let dir = folder(root, rr);
    let ev = evidence::evidence_dir(&dir);
    let (rubric, _) = reviews::load_rubric(&dir, &spec.rubric)?;
    let mbytes = read_capped(&o.measured.join("measured.json"))?;
    let m: Value = serde_json::from_slice(&mbytes).map_err(|e| bad(format!("{}: {e}", o.measured.join("measured.json").display())))?;
    if m["schema"] != MEASURED_SCHEMA {
        return Err(bad(format!("{} is not a {MEASURED_SCHEMA} bundle", o.measured.display())));
    }
    let round = match parse_round(o.round)? {
        Round::N(n) => n,
        Round::Next => list_runs(&dir, Some(&spec.rubric), Some(&spec.repo)).0.iter().map(|l| l.run.round).max().unwrap_or(0) + 1,
    };
    let values = m["values"].as_array().cloned().unwrap_or_default();
    let contexts = m["contexts"].as_array().cloned().unwrap_or_default();
    // per run: one context shot per subject, page, viewport and theme; the full page only with --keep-html
    let mut mctx: Vec<Value> = vec![];
    let mut sha_of: BTreeMap<String, String> = BTreeMap::new(); // item -> subject git sha
    for c in &contexts {
        let mut x = json!({ "item": c["item"], "page": c["page"], "route": c["route"], "url": c["url"], "viewport": c["viewport"], "theme": c["theme"],
                            "at": c["at"], "subject_sha": c["subject_sha"], "citation": c["citation"], "error": c["error"] });
        if !c["replayed_from"].is_null() {
            x["replayed_from"] = c["replayed_from"].clone();
            x["captured_at"] = c["captured_at"].clone();
        }
        x["shot"] = blob(&ev, o.measured, c["shot"].as_str(), o.dry_run)?;
        x["html"] = if o.keep_html { blob(&ev, o.measured, c["html"].as_str(), o.dry_run)? } else { Value::Null };
        if let (Some(i), Some(s)) = (c["item"].as_str(), c["subject_sha"].as_str()) {
            sha_of.entry(i.to_string()).or_insert_with(|| s.to_string());
        }
        mctx.push(x);
    }
    let mut rows = String::from("item,dimension,score,value,note,refs\n");
    let mut mcells: Vec<Value> = vec![];
    let mut scored_n = 0usize;
    for subj in &spec.subjects {
        let item = subj["item"].as_str().unwrap_or_default();
        let scored_subject = subj["scored"].as_bool().unwrap_or(true);
        for meas in &spec.measures {
            let mid = meas["id"].as_str().unwrap_or_default();
            let dim = meas["dimension"].as_str().unwrap_or(mid);
            if rubric.dimension(dim).is_none() {
                return Err(bad(format!("measure `{mid}`: dimension `{dim}` is not in rubric {}", rubric.name)));
            }
            let got: Vec<&Value> = values.iter().filter(|v| v["item"] == item && v["measure"] == mid && v["error"].is_null()).collect();
            let errors: Vec<String> = values.iter().filter(|v| v["item"] == item && v["measure"] == mid && !v["error"].is_null()).map(|v| format!("{}: {}", ctx_key(v), compact(&v["error"]))).collect();
            let desc = meas["description"].as_str().map(String::from).or_else(|| got.first().and_then(|v| v["description"].as_str().map(String::from))).unwrap_or_else(|| mid.to_string());
            if got.is_empty() {
                let why = if errors.is_empty() { format!("{desc}: not measured for {item}") } else { format!("{desc}: the driver failed ({})", errors.join("; ")) };
                rows += &format!("{},{},na,,{},\n", csv_q(item), csv_q(dim), csv_q(&why));
                mcells.push(json!({ "item": item, "dimension": dim, "measure": mid, "description": desc, "value": null, "score": null, "verdict": "not measured", "contexts": [], "errors": errors }));
                continue;
            }
            let rule = meas.get("score").filter(|r| !r.is_null() && scored_subject);
            let mut cx: Vec<Value> = vec![];
            let mut scores: Vec<(f64, String, usize)> = vec![];
            for (i, v) in got.iter().enumerate() {
                let mut x = json!({ "page": v["page"], "viewport": v["viewport"], "theme": v["theme"], "route": v["route"], "value": v["value"], "at": v["at"],
                                    "selector": v["selector"], "detail": v["detail"], "citation": v["citation"] });
                x["crop"] = blob(&ev, o.measured, v["crop"].as_str(), o.dry_run)?;
                x["snippet"] = blob(&ev, o.measured, v["snippet"].as_str(), o.dry_run)?;
                if let Some(r) = rule {
                    match score_value(r, &v["value"]) {
                        Some((s, w)) => {
                            x["score"] = json!(reviews::num(s));
                            x["band"] = json!(w);
                            scores.push((s, w, i));
                        }
                        None => x["band"] = json!("no band matches the value"),
                    }
                }
                cx.push(x);
            }
            let agg = meas["aggregate"].as_str().unwrap_or("worst");
            let (score, decisive, verdict) = if rule.is_none() || scores.is_empty() {
                (None, 0usize, if rule.is_some() { "no band matches".to_string() } else if scored_subject { "measured, not scored".to_string() } else { "reference: measured, not scored".to_string() })
            } else {
                match agg {
                    "mean" => {
                        let s = scores.iter().map(|x| x.0).sum::<f64>() / scores.len() as f64;
                        let s = (s * 100.0).round() / 100.0;
                        let worst = scores.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                        (Some(s), worst.2, format!("mean of {} contexts", scores.len()))
                    }
                    "best" => {
                        let b = scores.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                        (Some(b.0), b.2, format!("best context: {}", b.1))
                    }
                    _ => {
                        let w = scores.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                        (Some(w.0), w.2, format!("worst context: {}", w.1))
                    }
                }
            };
            let dv = got[decisive];
            let value = if got.len() == 1 || score.is_some() {
                dv["value"].clone()
            } else {
                Value::Object(got.iter().map(|v| (ctx_key(v), v["value"].clone())).collect())
            };
            let target = rubric.target_of(dim);
            let mut note = format!("{desc}: {} at {}", compact(&dv["value"]), ctx_key(dv));
            if got.len() > 1 {
                note += &format!(" ({} contexts)", got.len());
            }
            note += &format!("; {verdict}");
            if let Some(s) = score {
                note += if s >= target { "; meets the target" } else { "; below the target" };
                scored_n += 1;
            }
            let mut refs: Vec<String> = vec![];
            for x in [&cx[decisive]["crop"], &cx[decisive]["snippet"]] {
                if let Some(s) = x["sha256"].as_str() {
                    refs.push(format!("evidence:{s}"));
                }
            }
            for c in [&dv["citation"], &subj["citation"]] {
                if let Some(c) = c.as_str().filter(|c| c.starts_with("url:") || c.starts_with("file:")) {
                    if !refs.iter().any(|r| r == c) {
                        refs.push(c.to_string());
                    }
                }
            }
            if o.dry_run {
                refs.retain(|r| !r.starts_with("evidence:")); // blobs are not written on a dry run
            }
            let score_txt = score.map(|s| reviews::num(s).to_string()).unwrap_or_default();
            rows += &format!(
                "{},{},{},{},{},{}\n",
                csv_q(item),
                csv_q(dim),
                score_txt,
                csv_q(&serde_json::to_string(&value).unwrap()),
                csv_q(&note),
                csv_q(&refs.join(";"))
            );
            // the trace of the cell (REA's evidence model): observed for a measured value, derived when the spec's bands turned
            // it into a score; the authority says who stands behind it; the content id leaves out times and local paths
            let authority = match subj["kind"].as_str() {
                Some("stored") => "historical-reference",
                _ if subj["own"].as_bool().unwrap_or(false) => "controlled-replay",
                _ => "external-service",
            };
            let mut lims: Vec<Value> = vec![json!({ "code": "rendered_page_only", "detail": "measured on the rendered page at the recorded time; server logic is not observed" })];
            if authority == "historical-reference" {
                lims.push(json!({ "code": "stored_capture", "detail": "read from an earlier capture, not measured again in this run" }));
            }
            let replayed: Vec<&str> = contexts.iter().filter(|c| c["item"] == item && !c["replayed_from"].is_null()).filter_map(|c| c["replayed_from"].as_str()).collect();
            if !replayed.is_empty() {
                lims.push(json!({ "code": "replayed_snapshot", "detail": format!("measured offline from the stored snapshot {} (requests it did not record were refused, so live-only parts are missing)", replayed.join(", ")) }));
            }
            if !errors.is_empty() {
                lims.push(json!({ "code": "partial", "detail": format!("{} context(s) failed: {}", errors.len(), errors.join("; ")) }));
            }
            let mut cell = json!({ "item": item, "dimension": dim, "measure": mid, "predicate_type": "cg.check-measure", "description": desc, "value": value, "score": score.map(reviews::num),
                                "confidence": if score.is_some() { "derived" } else { "observed" }, "authority": authority,
                                "target": reviews::num(target), "weight": reviews::num(rubric.weight_of(dim)), "verdict": verdict, "aggregate": agg,
                                "decisive": ctx_key(dv), "subject_sha": sha_of.get(item), "contexts": cx, "errors": errors, "limitations": lims,
                                "parameters": { "spec_sha256": spec.sha256, "measure": meas, "subject": subj["item"] } });
            let links: Vec<String> = refs.iter().filter_map(|r| r.strip_prefix("evidence:")).map(|s| format!("ev_{s}")).collect();
            cell["evidence_links"] = json!(links);
            cell["evidence_id"] = json!(crate::facts::content_id(&cell, &["contexts", "errors"]));
            mcells.push(cell);
        }
    }
    let src_sha = sha256_hex(rows.as_bytes());
    let src = ev.join("sources").join(format!("{src_sha}.csv"));
    let tmp_src;
    let src_path: &Path = if o.dry_run {
        tmp_src = std::env::temp_dir().join(format!("cg-check-{}-{src_sha}.csv", std::process::id()));
        std::fs::write(&tmp_src, rows.as_bytes()).map_err(|e| AppError::Io(tmp_src.clone(), e))?;
        &tmp_src
    } else {
        comparegraph_core::fsio::write_verified(&src, rows.as_bytes())?;
        &src
    };
    let model = format!("check-spec {} sha256:{}", spec.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), &spec.sha256[..12]);
    let imported = reviews::import(
        root,
        rr,
        &ImportOpts {
            file: src_path,
            rubric: &spec.rubric,
            repo: &spec.repo,
            by: o.by,
            sha: None,
            juror: Some(&spec.juror),
            model: Some(&model),
            kind: None,
            round: Some(round),
            date: o.date,
            evidence_base: &[],
            aliases: &[],
            supersedes: None,
            findings: None,
            ui_root: None,
            captures: None,
            dry_run: o.dry_run,
            redact: false,
            detached: true,
            rerun: o.rerun,
            only_listed: true,
        },
    );
    if o.dry_run {
        let _ = std::fs::remove_file(src_path);
    }
    let imported = imported?;
    let run_id = imported["runs"][0]["id"].as_str().unwrap_or_default().to_string();
    let date = run_id.rsplit('/').next().and_then(|s| s.get(..10)).unwrap_or_default().to_string();
    let items: Vec<Value> = spec.subjects.iter().map(|s| json!({ "item": s["item"], "description": s["description"], "kind": s["kind"], "tag": s["tag"], "url": s["base"].as_str().or(s["url"].as_str()) })).collect();
    let manifest = json!({
        "schema": evidence::MANIFEST_SCHEMA, "run": run_id, "rubric": spec.rubric, "repo": spec.repo, "round": round, "date": date,
        "recorded_at": comparegraph_core::store::now_iso(), "tool": format!("comparegraph-score {}", env!("CARGO_PKG_VERSION")),
        "driver": m["driver"], "started_at": m["started_at"], "finished_at": m["finished_at"],
        "spec": { "file": spec.path.to_string_lossy().replace('\\', "/"), "sha256": spec.sha256 }, "keep_html": o.keep_html,
        "subjects": items, "contexts": mctx, "cells": mcells,
    });
    let mut facts_out = Value::Null;
    let mut snaps_out = Value::Null;
    if !o.dry_run {
        evidence::write_manifest(&ev, &run_id, &manifest)?;
        if m["facts"].as_array().is_some_and(|f| !f.is_empty()) {
            facts_out = crate::facts::record_bundle(&dir, &m, o.measured, &spec, round, &date, &run_id, o.by)?;
        }
        if m["snapshots"].as_array().is_some_and(|x| !x.is_empty()) {
            let repro = format!("comparegraph score checks run {} --round next --by {}", spec.path.to_string_lossy().replace('\\', "/"), o.by);
            snaps_out = json!(crate::snapshot::record_bundle(&dir, &m, o.measured, &run_id, round, &date, &repro)?);
        }
    }
    Ok(json!({ "dry_run": o.dry_run, "run": run_id, "round": round, "rubric": spec.rubric, "repo": spec.repo, "cells": mcells.len(), "scored": scored_n,
               "contexts": mctx.len(), "facts": facts_out, "snapshots": snaps_out, "import": imported,
               "limitation_items": [ { "code": "threshold_scores", "detail": "scores are the spec's bands applied to measured values (the spec's sha256 is the run's model); judgement dimensions are not scored by a check run" } ] }))
}

pub struct RunOpts<'a> {
    pub record: RecordOpts<'a>,
    /// keep the driver's bundle here instead of a temporary folder that is removed after
    pub keep_bundle: Option<&'a Path>,
    /// passed to the driver: only these subjects (default all)
    pub only: &'a [String],
}

/// `checks run SPEC --round N|next --by W`: spawn the driver the spec names (`"driver": ["node", "measure.mjs"]`, paths relative to
/// the spec's folder; `COMPAREGRAPH_CHECK_DRIVER` overrides the script) with `--spec SPEC --out DIR`, then record its bundle.
pub fn run(root: &Path, rr: Option<&Path>, o: &RunOpts) -> Result<Value> {
    let spec = load_spec(o.record.spec)?;
    let base = o.record.spec.parent().unwrap_or(Path::new("."));
    let mut argv: Vec<String> = spec.raw["driver"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if let Ok(d) = std::env::var("COMPAREGRAPH_CHECK_DRIVER") {
        argv = vec!["node".into(), d];
    }
    if argv.is_empty() {
        return Err(bad("the spec names no `driver` (e.g. [\"node\", \"measure.mjs\"]); `checks record --measured DIR` records a bundle measured elsewhere"));
    }
    for a in argv.iter_mut().skip(1) {
        let p = base.join(a.as_str());
        if !Path::new(a.as_str()).is_absolute() && p.is_file() {
            *a = p.to_string_lossy().to_string();
        }
    }
    let dir = folder(root, rr);
    let (out, temp) = match o.keep_bundle {
        Some(p) => (p.to_path_buf(), false),
        None => (evidence::evidence_dir(&dir).join("tmp").join(format!("{}-{}", std::process::id(), comparegraph_core::store::now_iso().replace(':', ""))), true),
    };
    std::fs::create_dir_all(&out).map_err(|e| AppError::Io(out.clone(), e))?;
    let mut cmd = std::process::Command::new(&argv[0]);
    cmd.args(&argv[1..]).arg("--spec").arg(o.record.spec).arg("--out").arg(&out);
    // the driver finds stored snapshots to replay here (read only)
    cmd.arg("--evidence-dir").arg(evidence::evidence_dir(&dir));
    if o.record.keep_html {
        cmd.arg("--keep-html");
    }
    for s in o.only {
        cmd.arg("--only").arg(s);
    }
    let res = cmd.output();
    let cleanup = |out: &Path| {
        if temp {
            let _ = std::fs::remove_dir_all(out);
            if let Some(p) = out.parent() {
                let _ = std::fs::remove_dir(p); // only when empty
            }
        }
    };
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            cleanup(&out);
            return Err(AppError::structured("provider_unavailable", format!("the driver `{}` did not start: {e}", argv.join(" ")), Some("check the spec's `driver` and that node is on PATH".into()), None));
        }
    };
    if !res.status.success() || !out.join("measured.json").is_file() {
        let err = String::from_utf8_lossy(&res.stderr).lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        cleanup(&out);
        return Err(AppError::structured("provider_unavailable", format!("the driver exited {:?} without a bundle", res.status.code()), Some("run it by hand with --out DIR to see why".into()), Some(json!({ "stderr": err }))));
    }
    let r = record(root, rr, &RecordOpts { measured: &out, ..clone_opts(&o.record) });
    cleanup(&out);
    let mut v = r?;
    v["driver_log"] = json!(String::from_utf8_lossy(&res.stderr).lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>());
    Ok(v)
}

fn clone_opts<'a>(o: &RecordOpts<'a>) -> RecordOpts<'a> {
    RecordOpts { spec: o.spec, measured: o.measured, round: o.round, by: o.by, date: o.date, keep_html: o.keep_html, rerun: o.rerun, dry_run: o.dry_run }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bands_score_the_first_match_and_else_catches_the_rest() {
        let r = json!({ "bands": [ { "le": 10, "score": 10 }, { "le": 12, "score": 8 } ], "else": 2 });
        assert_eq!(score_value(&r, &json!(9)).unwrap().0, 10.0);
        assert_eq!(score_value(&r, &json!(12)).unwrap().0, 8.0);
        assert_eq!(score_value(&r, &json!(40)).unwrap().0, 2.0);
        let b = json!({ "bands": [ { "eq": true, "score": 10 } ], "else": 0 });
        assert_eq!(score_value(&b, &json!(true)).unwrap().0, 10.0);
        assert_eq!(score_value(&b, &json!(false)).unwrap().0, 0.0);
        let g = json!({ "bands": [ { "ge": 0.9, "score": 10 } ] });
        assert!(score_value(&g, &json!(0.5)).is_none(), "no band and no else: no score");
        assert!(score_value(&r, &json!("3-4 taps + sign-in")).is_none(), "a value in words is measured, never caught by else");
        assert!(score_value(&r, &Value::Null).is_none());
        assert!(check_rule(&json!({ "bands": [ { "le": 1, "ge": 2, "score": 1 } ] })).is_err());
    }
}
