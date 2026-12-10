//! The loop that raises a score, over the review files: register what is scored (`repo`), what to fix next (`next`), the
//! regression gate between rounds (`regress`), and the index of every round (`index`). Same rules as `reviews.rs`: the
//! engine records and checks, it never produces a score. Used by the `scoregraph` binary; nothing here reads a claim.
use crate::{decision, regress, rule};
use crate::review::{self as rv, Rubric, Run};
use crate::reviews::{bad, folder, juror_limit, limit_of, list_runs, load_by_id, load_rubric, num, num_mean, rubric_for, truncated, Loaded};
use comparegraph_core::error::{AppError, Result};
use comparegraph_core::governance::{self, Action};
use comparegraph_core::store::{RepoRow, Store};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// `repo add NAME PATH --by WHO`: register the clone a review cites, so `import` can check evidence at its commits. The
/// path must be a git clone. The same name and path again is `unchanged`; the same name with another path is refused.
/// (CompareGraph's own `add` registers a clone for comparing as well; a repo added by either is the same row.)
pub fn repo_add(root: &Path, name: &str, path: &Path, by: &str) -> Result<Value> {
    if by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    let safe = !name.is_empty() && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !safe {
        return Err(bad(format!("repo name `{name}` is not path-safe")));
    }
    let abs = std::fs::canonicalize(path).map_err(|e| AppError::Io(path.to_path_buf(), e))?;
    let Some(head) = comparegraph_core::git::git(&abs, &["rev-parse", "HEAD"]) else {
        return Err(bad(format!("{} is not a git clone with a commit (evidence is checked at a commit)", abs.display())));
    };
    let shown = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let store = Store::open(root)?;
    if let Some(r) = store.repo_by_name(name)? {
        let same = std::fs::canonicalize(&r.path).is_ok_and(|p| p == abs);
        if same {
            return Ok(json!({ "repo": name, "path": r.path, "status": "unchanged" }));
        }
        return Err(AppError::structured(
            "invalid_arguments",
            format!("repo {name} is already registered at {}", r.path),
            Some("register the other clone under another name".into()),
            Some(json!({ "repo": name, "path": r.path })),
        ));
    }
    store.with_write_lock(|s| -> Result<Value> {
        let mut row = RepoRow::new(name, &shown);
        row.head = Some(head.chars().take(7).collect());
        s.insert_repo(&row)?;
        governance::append(s, root, &Action { verb: "repo-add".into(), repo: Some(name.into()), by: by.into(), inputs: json!({ "path": shown }), ..Default::default() })?;
        Ok(Value::Null)
    })?;
    Ok(json!({ "repo": name, "path": shown, "status": "new", "head": head }))
}

/// `repos`: the registered clones.
pub fn repos(root: &Path) -> Result<Value> {
    let store = Store::open_read_only(root)?;
    let items: Vec<Value> = store.repos()?.iter().map(|r| json!({ "repo": r.name, "path": r.path, "head": r.head })).collect();
    Ok(json!({ "items": items }))
}

/// The runs that count now: of one rubric when named, not superseded by another run.
fn current(dir: &Path, rubric: Option<&str>, run: Option<&str>) -> Result<Vec<Loaded>> {
    if let Some(id) = run {
        return Ok(vec![load_by_id(dir, id)?]);
    }
    let (all, _) = list_runs(dir, rubric, None);
    let sup: BTreeSet<String> = all.iter().filter_map(|l| l.run.supersedes.clone()).collect();
    Ok(all.into_iter().filter(|l| !sup.contains(&l.run.id)).collect())
}

fn seq_key(r: &Run) -> (String, u32, String) {
    (r.date.clone(), r.round, r.id.clone())
}

/// `next [--rubric R] [--run ID]`: what to fix to raise the lowest dimension. Per rubric and repo, the latest run; its
/// dimensions by how far their mean is under the target (the furthest first); for the first one, the cells below target
/// with the juror's note, largest gap first, and the findings of that dimension that are not fixed. Nothing is computed
/// beyond means and target minus score; the order is the juror's numbers, not a judgement of the engine.
pub fn next(root: &Path, reviews_root: Option<&Path>, rubric: Option<&str>, run: Option<&str>, limit: Option<usize>) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let mut latest: BTreeMap<(String, String), Loaded> = BTreeMap::new();
    for l in current(&dir, rubric, run)? {
        let k = (l.run.rubric.name.clone(), l.run.repo.clone());
        if latest.get(&k).is_none_or(|o| seq_key(&o.run) < seq_key(&l.run)) {
            latest.insert(k, l);
        }
    }
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let mut items = vec![];
    for l in latest.values() {
        let Some(rub) = rubric_for(&dir, &l.run, &mut cache, &mut lims) else { continue };
        let mut dims: Vec<(f64, &str, f64, f64, usize, usize)> = vec![];
        for d in &rub.dimensions {
            let s: Vec<f64> = l.run.cells.iter().filter(|c| c.dimension == d.id && c.status == "scored").filter_map(|c| c.score).collect();
            if s.is_empty() {
                continue;
            }
            let (mean, target) = (s.iter().sum::<f64>() / s.len() as f64, rub.target_of(&d.id));
            dims.push((target - mean, d.id.as_str(), mean, target, s.iter().filter(|x| **x < target).count(), s.len()));
        }
        dims.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let order: Vec<Value> = dims
            .iter()
            .map(|(gap, id, mean, target, below, scored)| json!({ "dimension": id, "mean": num_mean(*mean), "target": num(*target), "gap": num_mean(*gap), "below_target": below, "scored": scored }))
            .collect();
        let Some(first) = dims.first().filter(|d| d.4 > 0) else {
            items.push(json!({ "run": l.run.id, "rubric": l.run.rubric.name, "repo": l.run.repo, "round": l.run.round, "dimension": null, "dimensions": order, "fix": [], "findings": [],
                "note": "every scored cell meets its target" }));
            continue;
        };
        let rows: Vec<rv::GapRow> = rv::gap_rows(&rub, &l.run, None).into_iter().filter(|r| r.dimension == first.1).collect();
        let total = rows.len();
        let fix: Vec<Value> = rows
            .iter()
            .take(cap)
            .map(|r| json!({ "item": r.item, "score": num(r.score), "target": num(r.target), "gap": num_mean(r.gap), "note": r.cell.note, "evidence": r.cell.evidence }))
            .collect();
        truncated(&mut lims, "cells", total, cap);
        let findings: Vec<Value> = l
            .run
            .findings
            .iter()
            .filter(|f| f.dimension == first.1 && f.status != "fixed")
            .map(|f| json!({ "id": f.id, "item": f.item, "severity": f.severity, "status": f.status, "title": f.title }))
            .collect();
        items.push(json!({ "run": l.run.id, "rubric": l.run.rubric.name, "repo": l.run.repo, "round": l.run.round, "dimension": first.1, "dimensions": order, "fix": fix, "findings": findings }));
    }
    Ok(json!({ "items": items, "limitation_items": lims }))
}

fn pinned_rubric(dir: &Path, run: &Run) -> Result<Rubric> {
    let (r, sha) = load_rubric(dir, &run.rubric.name)?;
    if sha != run.rubric.sha256 {
        return Err(AppError::check_failed_hint(
            format!("rubric {} no longer has the sha256 run {} pinned", run.rubric.name, run.id),
            "`reviews check` lists what changed; a gate needs the rubric the run was scored against",
        ));
    }
    Ok(r)
}

/// `gate --base RUN.. --head RUN.. [--noise-cap N]`: the regression gate between rounds (`regress.rs`). Several runs on a
/// side are repeats of each other (two jurors, or a round scored twice): their spread is that side's noise, and only the
/// base's counts. The head is judged under the base's rubric and under its own. `exit` is 0 or one of 10, 11, 12, 13.
pub fn gate(root: &Path, reviews_root: Option<&Path>, base: &[String], head: &[String], cap: Option<f64>) -> Result<Value> {
    if base.is_empty() || head.is_empty() {
        return Err(bad("the gate needs at least one --base run and one --head run"));
    }
    let cap = cap.unwrap_or(crate::noise::DEFAULT_CAP);
    if !(0.0..=1.0).contains(&cap) {
        return Err(bad("--noise-cap is a fraction of the scale, 0 to 1"));
    }
    let dir = folder(root, reviews_root);
    let side = |ids: &[String], what: &str| -> Result<(Vec<Loaded>, Rubric)> {
        let runs: Vec<Loaded> = ids.iter().map(|id| load_by_id(&dir, id)).collect::<Result<_>>()?;
        let names: BTreeSet<(&str, &str)> = runs.iter().map(|l| (l.run.rubric.name.as_str(), l.run.repo.as_str())).collect();
        if names.len() != 1 {
            return Err(bad(format!("the {what} runs must share one rubric and one repo (repeats of one scoring); found {}", names.len())));
        }
        let rub = pinned_rubric(&dir, &runs[0].run)?;
        Ok((runs, rub))
    };
    let ((b, br), (h, hr)) = (side(base, "base")?, side(head, "head")?);
    if b[0].run.repo != h[0].run.repo {
        return Err(bad(format!("base scores {} and head scores {}; a gate compares one repo with itself", b[0].run.repo, h[0].run.repo)));
    }
    let (bruns, hruns): (Vec<&Run>, Vec<&Run>) = (b.iter().map(|l| &l.run).collect(), h.iter().map(|l| &l.run).collect());
    // only a decision whose digest is in the action log can allow a loosening (decision.rs)
    let (decisions, unhonoured) = if br == hr { (vec![], vec![]) } else { decision::honoured(root, &dir)? };
    let rep = regress::gate_runs(&br, &hr, &bruns, &hruns, cap, &decisions).map_err(AppError::CheckFailed)?;
    let pairs: Vec<Value> = rep.pairs.iter().map(|(under, tb, th)| json!({ "under": under, "base": tb, "head": th })).collect();
    let mut lims = vec![juror_limit()];
    lims.extend(decision::unhonoured_limit(&unhonoured));
    Ok(json!({
        "base": base, "head": head, "base_rubric": rep.base_rubric, "head_rubric": rep.head_rubric, "noise_cap": cap,
        "pairs": pairs, "loosenings": rep.loosenings, "reasons": rep.reasons, "exit": rep.exit, "would_fail": rep.exit != 0,
        "limitation_items": lims,
    }))
}

/// The exit code an answer asks for: its `exit` field (the gates, `rules eval`, `privacy-check`), else 0. Both binaries
/// read it here, so a verb exits the same way under either.
pub fn exit_code(v: &Value) -> i32 {
    v["exit"].as_i64().map_or(0, |e| e as i32)
}

/// `rules selftest --rules DIR`: every active rule against its red and its green fixture; a broken rule refuses.
pub fn rules_selftest(rules: &Path) -> Result<Value> {
    let loaded = rule::load_dir(rules).map_err(AppError::InvalidArguments)?;
    let tests = rule::self_test(&loaded);
    rule::require_self_test(&loaded).map_err(AppError::CheckFailed)?;
    Ok(json!({ "rules": tests.len(), "items": tests }))
}

/// `rules eval --rules DIR --facts FILE`: every active rule over one fact set, after the self-test. `exit` 10 when a
/// blocking rule fails or is partial.
pub fn rules_eval(rules: &Path, facts: &Path) -> Result<Value> {
    let loaded = rule::load_dir(rules).map_err(AppError::InvalidArguments)?;
    let text = std::fs::read_to_string(facts).map_err(|e| AppError::Io(facts.to_path_buf(), e))?;
    let f = rule::facts_of(&text, &facts.display().to_string()).map_err(AppError::InvalidArguments)?;
    let out = rule::evaluate(&loaded, &f).map_err(AppError::CheckFailed)?;
    let blocked = out.iter().any(|e| e.mode == rule::Mode::Blocking && matches!(e.outcome, rule::Outcome::Fail | rule::Outcome::Partial));
    let count = |o: rule::Outcome| out.iter().filter(|e| e.outcome == o).count();
    Ok(json!({ "items": out, "pass": count(rule::Outcome::Pass), "partial": count(rule::Outcome::Partial), "fail": count(rule::Outcome::Fail),
        "unmeasured": count(rule::Outcome::Unmeasured), "would_fail": blocked, "exit": if blocked { regress::EXIT_UNIT_FELL } else { 0 } }))
}

/// `index [--rubric R]`: every run in date and round order per rubric and repo, with its mean, the cells below target,
/// the findings not fixed, and the change of the mean from the round before.
pub fn index(root: &Path, reviews_root: Option<&Path>, rubric: Option<&str>, limit: Option<usize>) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let (all, problems) = list_runs(&dir, rubric, None);
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let mut groups: BTreeMap<(String, String), Vec<&Loaded>> = BTreeMap::new();
    for l in &all {
        groups.entry((l.run.rubric.name.clone(), l.run.repo.clone())).or_default().push(l);
    }
    let total = all.len();
    let mut items = vec![];
    for ((rub_name, repo), mut runs) in groups {
        runs.sort_by_key(|l| seq_key(&l.run));
        let mut before: Option<f64> = None;
        for l in runs {
            let rub = rubric_for(&dir, &l.run, &mut cache, &mut lims);
            let c = rv::counts(&l.run, rub.as_ref());
            let s: Vec<f64> = l.run.cells.iter().filter(|c| c.status == "scored").filter_map(|c| c.score).collect();
            let mean = (!s.is_empty()).then(|| s.iter().sum::<f64>() / s.len() as f64);
            let open = l.run.findings.iter().filter(|f| f.status != "fixed").count();
            if items.len() < cap {
                items.push(json!({
                    "rubric": rub_name, "repo": repo, "run": l.run.id, "date": l.run.date, "round": l.run.round, "juror": l.run.juror,
                    "sha": l.run.sha, "mean": mean.map(num_mean), "change": mean.zip(before).map(|(a, b)| num_mean(a - b)),
                    "scored": c.scored, "below_target": rub.as_ref().map(|_| c.below_target), "findings_open": open, "supersedes": l.run.supersedes,
                }));
            }
            before = mean.or(before);
        }
    }
    truncated(&mut lims, "runs", total, cap);
    let mut out = json!({ "items": items, "page": { "next": null, "total": total }, "limitation_items": lims });
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    Ok(out)
}

/// The index as a markdown table (the page a repository keeps beside its rounds).
pub fn index_markdown(v: &Value) -> String {
    let mut out = String::from("| rubric | repo | date | round | juror | mean | change | below target | open findings | run |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let cell = |x: &Value| match x {
        Value::Null => "-".to_string(),
        Value::String(s) => s.replace('|', "\\|"),
        o => o.to_string(),
    };
    for i in v["items"].as_array().into_iter().flatten() {
        let row: Vec<String> = ["rubric", "repo", "date", "round", "juror", "mean", "change", "below_target", "findings_open", "run"].iter().map(|k| cell(&i[*k])).collect();
        out += &format!("| {} |\n", row.join(" | "));
    }
    out
}
