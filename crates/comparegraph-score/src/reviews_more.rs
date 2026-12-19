//! Scored reviews, slices 2 to 4 (CG-REV-1): `reviews check`, `findings`, `trend`, the gap gate and `export`. Same rules as
//! `reviews.rs`: the engine records and checks, never produces a score, and never writes a claim.
use super::reviews::{
    bad, folder, header, juror_limit, limit_of, list_runs, load_by_id, load_rubric, num, num_mean,
    refs_json, resolve_any, rubric_for, truncated, Extra, Loaded, Tree, CAPTURE_SHA_PREFIX,
};
use comparegraph_core::error::{AppError, Result};
use comparegraph_core::domain::actionlog::sha256_hex;
use crate::review::{self as rv, GapRow, RefRes, RefSpec, Run};
use comparegraph_core::store::Store;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- gate (slice 4)

/// The gate of `reviews gap --gate advisory|enforce [--baseline FILE]`. Always per cell. Without a baseline every cell below target
/// counts; with one (an earlier `reviews gap` answer, as JSON) only a cell that is new in the list or scored lower than it was.
pub fn gate(
    mode: &str,
    baseline: Option<&Path>,
    rows: &[GapRow],
    met_uncited: usize,
) -> Result<Value> {
    let below = rows.len();
    let mut worse: Vec<Value> = vec![];
    if let Some(b) = baseline {
        let bytes = std::fs::read(b).map_err(|e| AppError::Io(b.to_path_buf(), e))?;
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|e| bad(format!("{}: {e}", b.display())))?;
        let items = v["data"]["items"]
            .as_array()
            .or_else(|| v["items"].as_array())
            .ok_or_else(|| {
                bad(format!(
                    "{} is not a `reviews gap` answer (no data.items)",
                    b.display()
                ))
            })?;
        let mut was: HashMap<(String, String), f64> = HashMap::new();
        for i in items {
            if let (Some(a), Some(d), Some(s)) = (
                i["item"].as_str(),
                i["dimension"].as_str(),
                i["score"].as_f64(),
            ) {
                was.insert((a.into(), d.into()), s);
            }
        }
        for r in rows {
            match was.get(&(r.item.clone(), r.dimension.clone())) {
                None => worse.push(json!({ "item": r.item, "dimension": r.dimension, "score": num(r.score), "was": null })),
                Some(w) if r.score < *w => worse.push(json!({ "item": r.item, "dimension": r.dimension, "score": num(r.score), "was": num(*w) })),
                _ => {}
            }
        }
    }
    let would_fail = if baseline.is_some() {
        !worse.is_empty()
    } else {
        below > 0
    };
    let reason = if baseline.is_some() {
        format!(
            "{} cell(s) worse than the baseline or newly below target",
            worse.len()
        )
    } else {
        format!("{below} cell(s) below target")
    };
    let mut g = json!({ "mode": mode, "would_fail": would_fail, "below": below, "met_uncited": met_uncited, "reason": reason });
    if baseline.is_some() {
        g["worse"] = json!(worse);
    }
    Ok(g)
}

// ---------------------------------------------------------------- check (slice 2)

fn all_refs(r: &Run) -> Vec<(&str, &str, &RefRes)> {
    let mut v: Vec<(&str, &str, &RefRes)> = vec![];
    for c in &r.cells {
        for x in &c.refs {
            v.push((c.item.as_str(), c.dimension.as_str(), x));
        }
    }
    for f in &r.findings {
        for x in &f.refs {
            v.push((f.item.as_str(), f.dimension.as_str(), x));
        }
    }
    v
}

/// `reviews check [--against REF]`: every run against the files and the clone. A pin that disagrees with the run file, a rubric that
/// changed, a reference that no longer resolves at the run's commit or whose span hashes differently there, and a fix commit that is not
/// an ancestor of the run's commit are PROBLEMS (answered as `check_failed`, the data in `error.data`). A cited span that hashes
/// differently at `--against` (default HEAD) is an `aged_cells` NOTE: the re-score worklist, never a problem.
pub fn check(
    root: &Path,
    reviews_root: Option<&Path>,
    against: Option<&str>,
    ui_root: Option<&Path>,
) -> Result<Value> {
    let dir = folder(root, reviews_root);
    let (loaded, bad_files) = list_runs(&dir, None, None);
    let store = Store::open_read_only(root).ok();
    let (mut problems, mut aged, mut unavailable, mut notes) = (bad_files, vec![], vec![], vec![]);
    let (mut cells, mut unresolved, mut changed) = (0usize, 0usize, 0usize);
    let mut cache = HashMap::new();
    let mut lims = vec![juror_limit()];
    for l in &loaded {
        let r = &l.run;
        cells += r.cells.len();
        let mut prob = |code: &str, detail: String| {
            problems.push(json!({ "run": r.id, "code": code, "detail": detail }))
        };
        match store
            .as_ref()
            .map(|s| s.meta_get(&format!("review:{}", r.id)))
        {
            Some(Ok(Some(pin))) if pin == l.sha256 => {}
            Some(Ok(Some(_))) => {
                changed += 1;
                prob(
                    "pin_mismatch",
                    "the run file does not have the sha256 pinned in the store".into(),
                );
            }
            // a run scored from capture files without a store was never pinned: not a problem
            Some(Ok(None)) if r.sha.starts_with(CAPTURE_SHA_PREFIX) => {}
            Some(Ok(None)) => prob(
                "unpinned",
                "no `review:` pin in the store for this run file".into(),
            ),
            _ => {}
        }
        match load_rubric(&dir, &r.rubric.name) {
            Ok((_, sha)) if sha == r.rubric.sha256 => {}
            Ok(_) => prob(
                "rubric_changed",
                format!(
                    "rubric {} no longer has the sha256 this run pinned",
                    r.rubric.name
                ),
            ),
            Err(_) => prob(
                "rubric_missing",
                format!("rubric {} is not on file", r.rubric.name),
            ),
        }
        let _ = rubric_for(&dir, r, &mut cache, &mut lims);
        if r.sha.starts_with(CAPTURE_SHA_PREFIX) {
            // scored from capture files: every cited capture is read again from --ui-root and must hash as it did
            // `file:` and `evidence:` references need no folder; `capture:` ones are read from --ui-root
            let cites_captures = all_refs(r).iter().any(|(_, _, x)| x.text.starts_with("capture:"));
            if ui_root.is_none() && cites_captures {
                unavailable.push(json!({ "run": r.id, "reason": "captures_dir_not_given", "hint": "pass --ui-root DIR, the folder the captures were scored from" }));
                continue;
            }
            let mut tree = Tree::empty();
            let x = Extra { ui_root: ui_root.map(Path::to_path_buf), captures: ui_root.map(Path::to_path_buf), attach_dir: None, evidence_dir: Some(dir.join("evidence")), store: None, repo: None };
            for (item, dim, old) in all_refs(r) {
                let Some(spec) = parse_text(&old.text) else { continue };
                let now = resolve_any(&spec, &mut tree, &r.evidence_base, &r.aliases, &x);
                if !old.is_resolved() {
                    unresolved += 1;
                } else if !now.is_resolved() {
                    unresolved += 1;
                    prob("ref_no_longer_resolves", format!("{item}/{dim}: {} ({})", old.text, now.reason.unwrap_or_default()));
                } else if now.span_sha256 != old.span_sha256 || now.blob != old.blob {
                    changed += 1;
                    prob("ref_content_changed", format!("{item}/{dim}: {} hashes differently than when recorded", old.text));
                }
            }
            continue;
        }
        let repo = store
            .as_ref()
            .and_then(|s| s.repo_by_name(&r.repo).ok().flatten());
        let Some(repo) = repo else {
            unavailable.push(json!({ "run": r.id, "reason": "repo_not_registered" }));
            continue;
        };
        let clone = Path::new(&repo.path);
        if comparegraph_core::git::git(clone, &["cat-file", "-t", &format!("{}^{{commit}}", r.sha)]).is_none() {
            unavailable
                .push(json!({ "run": r.id, "reason": "commit_unavailable", "commit": r.sha }));
            continue;
        }
        let Ok(mut tree) = Tree::open(clone, &r.sha) else {
            unavailable.push(json!({ "run": r.id, "reason": "clone_unavailable" }));
            continue;
        };
        let attach = dir.join("runs").join(format!("{}.attach", r.id));
        let x = Extra {
            ui_root: ui_root.map(Path::to_path_buf),
            captures: None,
            attach_dir: Some(attach),
            evidence_dir: Some(dir.join("evidence")),
            store: store.as_ref(),
            repo: repo.id,
        };
        let bases = r.evidence_base.clone();
        let mut against_tree: Option<Tree> = None;
        if let Some(a) = against.or(Some("HEAD")) {
            if let Ok(sha) = comparegraph_core::gitref::resolve(clone, a) {
                if sha != r.sha {
                    against_tree = Tree::open(clone, &sha).ok();
                }
            }
        }
        for (item, dim, old) in all_refs(r) {
            let spec = parse_text(&old.text);
            let Some(spec) = spec else { continue };
            let now = resolve_any(&spec, &mut tree, &bases, &r.aliases, &x);
            if !old.is_resolved() {
                unresolved += 1;
                continue;
            }
            if !now.is_resolved() {
                unresolved += 1;
                prob(
                    "ref_no_longer_resolves",
                    format!(
                        "{item}/{dim}: {} ({})",
                        old.text,
                        now.reason.unwrap_or_default()
                    ),
                );
            } else if now.span_sha256 != old.span_sha256 || now.blob != old.blob {
                changed += 1;
                prob("ref_content_changed", format!("{item}/{dim}: {} hashes differently at the run's commit than when recorded", old.text));
            } else if let (Some(at), Some(p), Some(h)) = (
                against_tree.as_mut(),
                old.path.as_deref(),
                old.span_sha256.as_deref(),
            ) {
                if let (Some(ls), Some(le)) = (old.line_start, old.line_end) {
                    let text = at.text(p);
                    let h2 = text.and_then(|t| comparegraph_core::lines::span_hash(&t, ls, le));
                    if h2.as_deref() != Some(h) {
                        aged.push(json!({ "run": r.id, "item": item, "dimension": dim, "ref": old.text, "against": against.unwrap_or("HEAD") }));
                    }
                }
            }
        }
        for f in &r.findings {
            if f.status == "fixed" {
                if f.commit.is_empty() {
                    notes.push(
                        json!({ "run": r.id, "finding": f.id, "code": "fixed_without_commit" }),
                    );
                } else {
                    let ok = comparegraph_core::git::git(
                        clone,
                        &["cat-file", "-t", &format!("{}^{{commit}}", f.commit)],
                    )
                    .is_some()
                        && std::process::Command::new("git")
                            .arg("-C")
                            .arg(clone)
                            .args(["merge-base", "--is-ancestor", &f.commit, &r.sha])
                            .status()
                            .is_ok_and(|s| s.success());
                    if !ok {
                        prob(
                            "fix_commit_not_in_run",
                            format!(
                                "finding {}: commit {} is not an ancestor of the run's commit",
                                f.id, f.commit
                            ),
                        );
                    }
                }
            }
        }
    }
    let out = json!({
        "runs": loaded.len(), "review_runs": loaded.len(), "review_cells": cells, "review_refs_unresolved": unresolved, "review_files_changed": changed,
        "problems": problems, "aged_cells": aged, "notes": notes, "clone_unavailable": unavailable, "limitation_items": lims,
    });
    if !problems.is_empty() {
        return Err(AppError::structured(
            "check_failed",
            format!("{} review problem(s)", problems.len()),
            Some("`reviews show RUN` names a run's pin; a recorded run is never rewritten, so re-import under a new round".into()),
            Some(out),
        ));
    }
    Ok(out)
}

fn parse_text(text: &str) -> Option<RefSpec> {
    rv::parse_ref(text).ok()
}

// ---------------------------------------------------------------- findings and trend (slice 3)

fn select(
    dir: &Path,
    rubric: Option<&str>,
    run: Option<&str>,
) -> Result<(Vec<Loaded>, Vec<Loaded>)> {
    let (all, _) = list_runs(dir, rubric, None);
    let sup: BTreeSet<String> = all
        .iter()
        .filter_map(|l| l.run.supersedes.clone())
        .collect();
    let picked = match run {
        Some(id) => vec![load_by_id(dir, id)?],
        None => all
            .iter()
            .filter(|l| !sup.contains(&l.run.id))
            .map(|l| Loaded {
                run: l.run.clone(),
                sha256: l.sha256.clone(),
            })
            .collect(),
    };
    Ok((picked, all))
}

fn seq_key(r: &Run) -> (String, u32, String) {
    (r.date.clone(), r.round, r.id.clone())
}

/// `reviews findings [--open] [--run ID] [--rubric R]`: each finding with its status in this run and its trail across the runs of the
/// same rubric and repo (the status per run, in date and round order).
pub fn findings(
    root: &Path,
    reviews_root: Option<&Path>,
    rubric: Option<&str>,
    run: Option<&str>,
    open_only: bool,
    limit: Option<usize>,
) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let (picked, all) = select(&dir, rubric, run)?;
    let mut items = vec![];
    for l in &picked {
        for f in &l.run.findings {
            if open_only && f.status == "fixed" {
                continue;
            }
            let mut seq: Vec<&Run> = all
                .iter()
                .map(|a| &a.run)
                .filter(|r| r.rubric.name == l.run.rubric.name && r.repo == l.run.repo)
                .collect();
            seq.sort_by_key(|r| seq_key(r));
            let trail: Vec<Value> = seq
                .iter()
                .filter_map(|r| r.findings.iter().find(|g| g.id == f.id).map(|g| json!({ "run": r.id, "date": r.date, "round": r.round, "status": g.status })))
                .collect();
            items.push(json!({ "run": l.run.id, "id": f.id, "item": f.item, "dimension": f.dimension, "severity": f.severity, "status": f.status, "title": f.title,
                               "refs": f.refs, "commit": f.commit, "trail": trail }));
        }
    }
    items.sort_by(|a, b| {
        (a["run"].as_str(), a["id"].as_str()).cmp(&(b["run"].as_str(), b["id"].as_str()))
    });
    let total = items.len();
    let mut lims = vec![juror_limit()];
    truncated(&mut lims, "findings", total, cap);
    items.truncate(cap);
    Ok(
        json!({ "items": items, "page": { "next": null, "total": total }, "limitation_items": lims }),
    )
}

/// `reviews trend [--rubric R] [--item I] [--dimension D]`: the scored cells of every run in date and round order, one series per
/// rubric, repo, item and dimension, with the change from the first point to the last.
pub fn trend(
    root: &Path,
    reviews_root: Option<&Path>,
    rubric: Option<&str>,
    item: Option<&str>,
    dimension: Option<&str>,
    limit: Option<usize>,
) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let (all, _) = list_runs(&dir, rubric, None);
    let mut runs: Vec<&Run> = all.iter().map(|l| &l.run).collect();
    runs.sort_by_key(|r| seq_key(r));
    let mut series: BTreeMap<(String, String, String, String), Vec<Value>> = BTreeMap::new();
    for r in runs {
        for c in r.cells.iter().filter(|c| {
            c.status == "scored"
                && item.is_none_or(|i| i == c.item)
                && dimension.is_none_or(|d| d == c.dimension)
        }) {
            series
                .entry((r.rubric.name.clone(), r.repo.clone(), c.item.clone(), c.dimension.clone()))
                .or_default()
                .push(json!({ "run": r.id, "date": r.date, "round": r.round, "juror": r.juror, "score": c.score.map(num) }));
        }
    }
    let total = series.len();
    let items: Vec<Value> = series
        .into_iter()
        .take(cap)
        .map(|((rub, repo, it, dim), pts)| {
            let first = pts.first().and_then(|p| p["score"].as_f64());
            let last = pts.last().and_then(|p| p["score"].as_f64());
            json!({ "rubric": rub, "repo": repo, "item": it, "dimension": dim, "points": pts, "change": first.zip(last).map(|(a, b)| num_mean(b - a)) })
        })
        .collect();
    let mut lims = vec![juror_limit()];
    truncated(&mut lims, "series", total, cap);
    Ok(
        json!({ "items": items, "page": { "next": null, "total": total }, "limitation_items": lims }),
    )
}

// ---------------------------------------------------------------- export (slice 4)

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
fn md_cell(s: &str) -> String {
    s.replace('|', "/").replace('\n', " ")
}
fn file_slug(id: &str) -> String {
    id.replace('/', "__")
}
fn score_text(c: &rv::Cell) -> String {
    match (c.status.as_str(), c.score) {
        ("scored", Some(s)) => num(s).to_string(),
        ("na", _) => "na".into(),
        _ => String::new(),
    }
}
fn refs_text(refs: &[RefRes]) -> String {
    refs.iter()
        .map(|r| r.text.clone())
        .collect::<Vec<_>>()
        .join(";")
}
fn write(p: &Path, bytes: &[u8]) -> Result<()> {
    comparegraph_core::fsio::write_verified(p, bytes).map(|_| ())
}
fn sidecar(r: &Run) -> Value {
    json!({ "schema": "review-import/1", "juror": r.juror, "model": r.model, "kind": r.kind, "round": r.round, "date": r.date, "sha": r.sha,
            "evidence_base": r.evidence_base, "aliases": r.aliases, "supersedes": r.supersedes })
}

/// `reviews export csv|json|md --out DIR [--rubric R] [--run ID]`: the recorded runs written out again. `csv` and `md` write what
/// `reviews import` reads (scores, `findings.csv`, and the sidecar with the run fields), so an export imports back to the same cells
/// and findings; `json` copies the run files. Markdown cannot hold a `|` in a note: it is written as `/`. CLI only.
pub fn export(
    root: &Path,
    reviews_root: Option<&Path>,
    format: &str,
    out: &Path,
    rubric: Option<&str>,
    run: Option<&str>,
) -> Result<Value> {
    if !["csv", "json", "md"].contains(&format) {
        return Err(bad("export format must be csv, json or md"));
    }
    let dir = folder(root, reviews_root);
    let loaded: Vec<Loaded> = match run {
        Some(id) => vec![load_by_id(&dir, id)?],
        None => list_runs(&dir, rubric, None).0,
    };
    // personal data never leaves in an export (privacy.rs): a run recorded before the scan existed refuses the whole export
    let held: Vec<Value> = loaded
        .iter()
        .flat_map(|l| super::reviews::pii_in(&l.run).into_iter().map(move |(f, c)| json!({ "run": l.run.id, "field": f, "classes": c })))
        .collect();
    if !held.is_empty() {
        return Err(AppError::structured(
            "check_failed",
            format!("{} field(s) of the runs hold personal data; nothing was exported", held.len()),
            Some("record a corrected run (`--supersedes`) imported with --redact, then export".into()),
            Some(json!({ "fields": held })),
        ));
    }
    let (mut files, mut cache, mut lims) = (vec![], HashMap::new(), vec![]);
    for l in &loaded {
        let r = &l.run;
        let rub = rubric_for(&dir, r, &mut cache, &mut lims);
        let noun = rub.map(|x| x.item).unwrap_or_else(|| "item".into());
        let base = file_slug(&r.id);
        match format {
            "json" => {
                let to = out.join(format!("{base}.json"));
                write(
                    &to,
                    &std::fs::read(super::reviews::run_path(&dir, &r.id))
                        .map_err(|e| AppError::Io(PathBuf::from(&r.id), e))?,
                )?;
                files.push(to);
            }
            _ => {
                let mut sc = String::new();
                if format == "csv" {
                    // a `value` column only when a cell holds a measured value, so older exports stay byte for byte
                    let valued = r.cells.iter().any(|c| c.value.is_some());
                    sc.push_str(&format!(
                        "{noun},dimension,score,evidence,refs,sha,feature{}\n",
                        if valued { ",value" } else { "" }
                    ));
                    for c in &r.cells {
                        let mut row = vec![
                            csv_cell(&c.item),
                            csv_cell(&c.dimension),
                            score_text(c),
                            csv_cell(&c.note),
                            csv_cell(&refs_text(&c.refs)),
                            r.sha.clone(),
                            csv_cell(&c.feature),
                        ];
                        if valued {
                            row.push(csv_cell(&c.value.as_ref().map(|v| v.to_string()).unwrap_or_default()));
                        }
                        sc.push_str(&row.join(","));
                        sc.push('\n');
                    }
                } else {
                    sc.push_str(&format!(
                        "---\njuror: {}\nmodel: {}\nkind: {}\nround: {}\ndate: {}\nsha: {}\n",
                        r.juror, r.model, r.kind, r.round, r.date, r.sha
                    ));
                    if let Some(s) = &r.supersedes {
                        sc.push_str(&format!("supersedes: {s}\n"));
                    }
                    sc.push_str(&format!("---\n\n| {noun} | dimension | score | evidence | refs | feature |\n|---|---|---|---|---|---|\n"));
                    for c in &r.cells {
                        sc.push_str(&format!(
                            "| {} | {} | {} | {} | {} | {} |\n",
                            md_cell(&c.item),
                            c.dimension,
                            score_text(c),
                            md_cell(&c.note),
                            md_cell(&refs_text(&c.refs)),
                            md_cell(&c.feature)
                        ));
                    }
                }
                let ext = if format == "csv" { "scores.csv" } else { "md" };
                let to = out.join(format!("{base}.{ext}"));
                write(&to, sc.as_bytes())?;
                write(
                    &out.join(format!("{base}.{ext}.review.json")),
                    format!("{}\n", serde_json::to_string_pretty(&sidecar(r)).unwrap()).as_bytes(),
                )?;
                files.push(to);
                if !r.findings.is_empty() {
                    let mut f =
                        String::from("id,item,dimension,severity,status,title,refs,commit\n");
                    for x in &r.findings {
                        f.push_str(
                            &[
                                csv_cell(&x.id),
                                csv_cell(&x.item),
                                csv_cell(&x.dimension),
                                csv_cell(&x.severity),
                                x.status.clone(),
                                csv_cell(&x.title),
                                csv_cell(&refs_text(&x.refs)),
                                csv_cell(&x.commit),
                            ]
                            .join(","),
                        );
                        f.push('\n');
                    }
                    let to = out.join(format!("{base}.findings.csv"));
                    write(&to, f.as_bytes())?;
                    files.push(to);
                }
            }
        }
    }
    let names: Vec<String> = files
        .iter()
        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let _ = (
        refs_json as fn(&rv::Counts) -> Value,
        sha256_hex(b""),
        header as fn(&Run) -> Value,
    );
    Ok(
        json!({ "format": format, "runs": loaded.len(), "files": names, "limitation_items": [juror_limit()] }),
    )
}
