//! `scorecard --registry FILE`: per product surface of a surface registry (domain/surface.rs), the latest claims placed on it by
//! their cited paths, counted by surface tag and by the verdict the surface rule of `matrix` gives (only `real` is `has`), beside
//! the latest scored review of each rubric the registry names. A read-only join: it opens the store read only, never writes a
//! claim, a score or a row, and `matrix`, `parity` and `relevance` still never read reviews (the reviews firewall stands; this
//! verb only shows both side by side).
use super::claim::claims_in;
use super::matrix::effective_verdict;
use super::reviews::{folder, juror_limit, limit_of, list_runs, num, rubric_for, truncated};
use super::{AppError, Result};
use crate::domain::surface::{claim_cap, lifecycle_of, parse_lifecycle, parse_registry, place, Lifecycle, Surface};
use crate::store::Store;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

const TAGS: &[&str] = &["real", "sample", "mockup", "missing", "untagged"];
const VERDICTS: &[&str] = &["has", "partial", "none", "unknown", "stale"];

pub struct Opts<'a> {
    pub registry: &'a Path,
    pub repo: Option<&'a str>,
    pub surface: Option<&'a str>,
    pub features: bool,
    pub reviews_root: Option<&'a Path>,
    pub limit: Option<usize>,
    /// The lifecycle file (D558 of the caller): status and cap per surface, and capped verdict counts beside the uncapped ones.
    pub lifecycle: Option<&'a Path>,
}

fn zero(keys: &[&str]) -> BTreeMap<String, usize> {
    keys.iter().map(|k| (k.to_string(), 0)).collect()
}

pub fn scorecard(root: &Path, o: &Opts) -> Result<Value> {
    let cap = limit_of(o.limit)?;
    let bytes = super::reviews::read_capped(o.registry)?;
    let text = super::reviews::text_of(&bytes, o.registry)?;
    let reg = parse_registry(&text).map_err(|e| AppError::InvalidArguments(format!("{}: {e}", o.registry.display())))?;
    if let Some(id) = o.surface {
        if !reg.iter().any(|s| s.id == id) {
            return Err(AppError::structured(
                "not_found",
                format!("no surface `{id}` in {}", o.registry.display()),
                None,
                Some(json!({ "candidates": reg.iter().map(|s| s.id.clone()).collect::<Vec<_>>() })),
            ));
        }
    }
    let lc: Option<Vec<Lifecycle>> = match o.lifecycle {
        Some(p) => {
            let b = super::reviews::read_capped(p)?;
            let t = super::reviews::text_of(&b, p)?;
            Some(parse_lifecycle(&t).map_err(|e| AppError::InvalidArguments(format!("{}: {e}", p.display())))?)
        }
        None => None,
    };
    let store = Store::open_read_only(root)?;
    let repo = match o.repo {
        Some(r) => r.to_string(),
        None => store
            .repos()?
            .into_iter()
            .find(|r| r.role == "root")
            .map(|r| r.name)
            .ok_or_else(|| AppError::NotFound("no root repo; name one with --repo".into()))?,
    };
    if store.repo_by_name(&repo)?.is_none() {
        return Err(AppError::NotFound(format!("no repo named {repo}")));
    }
    let all = claims_in(&store, Some(&repo), None, None, false)?;
    drop(store);

    // place every claim on the surfaces of its cited paths
    #[derive(Default)]
    struct Acc {
        by_tag: BTreeMap<String, usize>,
        by_verdict: BTreeMap<String, usize>,
        by_verdict_capped: BTreeMap<String, usize>,
        families: BTreeSet<String>,
        total: usize,
        rows: Vec<Value>,
    }
    let mut acc: BTreeMap<&str, Acc> = reg.iter().map(|s| (s.id.as_str(), Acc { by_tag: zero(TAGS), by_verdict: zero(VERDICTS), by_verdict_capped: zero(VERDICTS), ..Default::default() })).collect();
    let (mut placed, mut unmapped, mut unmapped_paths) = (0usize, 0usize, BTreeSet::new());
    let mut no_location = 0usize;
    for c in &all {
        if c.locations.is_empty() {
            no_location += 1;
            continue;
        }
        let mut on: BTreeSet<&str> = BTreeSet::new();
        for l in &c.locations {
            match place(&reg, &l.path) {
                Some(s) => {
                    on.insert(s.id.as_str());
                }
                None => {
                    unmapped_paths.insert(l.path.clone());
                }
            }
        }
        if on.is_empty() {
            unmapped += 1;
            continue;
        }
        placed += 1;
        let stale = c.locations.iter().any(|x| x.stale);
        let eff = if stale { "stale".to_string() } else { effective_verdict(&c.verdict, c.surface.as_deref(), None) };
        let ccap = lc.as_ref().and_then(|rows| {
            let paths: Vec<&str> = c.locations.iter().map(|l| l.path.as_str()).collect();
            claim_cap(rows, &reg, &paths, c.layer.as_deref())
        });
        let capped = if stale { "stale".to_string() } else { effective_verdict(&c.verdict, c.surface.as_deref(), ccap) };
        let tag = c.surface.clone().unwrap_or_else(|| "untagged".into());
        for id in on {
            let a = acc.get_mut(id).unwrap();
            a.total += 1;
            *a.by_tag.entry(tag.clone()).or_default() += 1;
            *a.by_verdict.entry(eff.clone()).or_default() += 1;
            *a.by_verdict_capped.entry(capped.clone()).or_default() += 1;
            a.families.insert(c.family.clone());
            if o.features {
                let paths: BTreeSet<&str> = c.locations.iter().filter(|l| place(&reg, &l.path).is_some_and(|s| s.id == id)).map(|l| l.path.as_str()).collect();
                a.rows.push(json!({ "family": c.family, "feature": c.feature, "layer": c.layer, "surface_tag": c.surface, "verdict": c.verdict,
                                    "effective": eff, "cap": ccap, "capped": capped, "claim": c.id, "paths": paths }));
            }
        }
    }

    // the latest run of each rubric on this repo: no other run supersedes it, then the latest date, round and id
    let dir = folder(root, o.reviews_root);
    let (runs, problems) = list_runs(&dir, None, Some(&repo));
    let superseded: BTreeSet<String> = runs.iter().filter_map(|l| l.run.supersedes.clone()).collect();
    let mut latest: BTreeMap<String, &super::reviews::Loaded> = BTreeMap::new();
    for l in runs.iter().filter(|l| !superseded.contains(&l.run.id)) {
        let k = l.run.rubric.name.clone();
        let newer = latest.get(&k).is_none_or(|b| (&l.run.date, l.run.round, &l.run.id) > (&b.run.date, b.run.round, &b.run.id));
        if newer {
            latest.insert(k, l);
        }
    }
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let review_of = |s: &Surface, cache: &mut HashMap<String, Option<crate::domain::review::Rubric>>, lims: &mut Vec<Value>| -> Vec<Value> {
        let mut out = vec![];
        for name in &s.rubrics {
            let Some(l) = latest.get(name) else { continue };
            let rub = rubric_for(&dir, &l.run, cache, lims);
            let mut below = 0usize;
            let cells: Vec<Value> = l
                .run
                .cells
                .iter()
                .filter(|c| s.items.is_empty() || s.items.contains(&c.item))
                .map(|c| {
                    let target = rub.as_ref().map(|r| r.target_of(&c.dimension));
                    let b = c.status == "scored" && matches!((c.score, target), (Some(x), Some(t)) if x < t);
                    below += b as usize;
                    json!({ "item": c.item, "dimension": c.dimension, "status": c.status, "score": c.score.map(num),
                            "target": target.map(num), "below_target": b, "evidence": c.evidence })
                })
                .collect();
            out.push(json!({ "rubric": name, "run": l.run.id, "round": l.run.round, "date": l.run.date, "sha": l.run.sha, "juror": l.run.juror,
                             "kind": l.run.kind, "below_target": below, "cells": cells }));
        }
        out
    };
    let mut surfaces = vec![];
    let (mut without_claims, mut without_review) = (vec![], vec![]);
    for s in reg.iter().filter(|s| o.surface.is_none_or(|x| x == s.id)) {
        let a = acc.remove(s.id.as_str()).unwrap();
        let reviews = review_of(s, &mut cache, &mut lims);
        if a.total == 0 {
            without_claims.push(s.id.clone());
        }
        if reviews.is_empty() {
            without_review.push(s.id.clone());
        }
        let mut v = json!({ "id": s.id, "product": s.product, "kind": s.kind, "paths": s.paths, "rubrics": s.rubrics, "note": s.note,
            "claims": { "total": a.total, "by_tag": a.by_tag, "by_verdict": a.by_verdict, "families": a.families }, "reviews": reviews });
        if let Some(rows) = lc.as_ref() {
            // the surface's own row: the lifecycle row of its first path (a path row below it may differ; the capped counts use each claim's paths)
            let own = s.paths.iter().find_map(|p| lifecycle_of(rows, p));
            v["status"] = json!(own.map(|r| r.status.as_str()));
            v["cap"] = json!(own.map(|r| r.cap.as_str()));
            v["since"] = json!(own.map(|r| r.since.as_str()));
            v["claims"]["by_verdict_capped"] = json!(a.by_verdict_capped);
        }
        if o.features {
            let mut rows = a.rows;
            rows.sort_by(|x, y| (x["family"].as_str(), x["feature"].as_str(), x["layer"].as_str()).cmp(&(y["family"].as_str(), y["feature"].as_str(), y["layer"].as_str())));
            if rows.len() > cap {
                truncated(&mut lims, &format!("features of surface {}", s.id), rows.len(), cap);
                rows.truncate(cap);
            }
            v["features"] = json!(rows);
        }
        surfaces.push(v);
    }
    without_claims.sort();
    without_review.sort();
    let named: BTreeSet<&str> = reg.iter().flat_map(|s| s.rubrics.iter().map(String::as_str)).collect();
    let unnamed: Vec<&String> = latest.keys().filter(|k| !named.contains(k.as_str())).collect();
    if !unnamed.is_empty() {
        lims.push(json!({ "code": "rubric_not_in_registry", "detail": format!("runs of rubric(s) {} exist for {repo} but no surface names them", unnamed.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) }));
    }
    let up: Vec<String> = unmapped_paths.into_iter().collect();
    let unmapped_list: Vec<&String> = up.iter().take(cap).collect();
    truncated(&mut lims, "unmapped paths", up.len(), cap);
    lims.dedup();
    Ok(json!({
        "repo": repo, "registry": o.registry.display().to_string(),
        "summary": { "surfaces": surfaces.len(), "claims": all.len(), "placed": placed, "unmapped": unmapped, "no_location": no_location,
                     "without_claims": without_claims, "without_review": without_review, "rule": "only a real claim reads has; sample reads partial at best; mockup and missing read none; an untagged claim keeps its verdict",
                     "lifecycle": o.lifecycle.map(|p| p.display().to_string()),
                     "cap_rule": "with --lifecycle: a claim takes the lowest cap among its cited paths in its own layer; real changes nothing, sample makes has read partial, mockup reads none (by_verdict_capped)" },
        "surfaces": surfaces, "unmapped": unmapped_list, "problems": problems, "limitation_items": lims,
    }))
}
