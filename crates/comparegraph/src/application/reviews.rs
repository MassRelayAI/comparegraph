//! Scored reviews (CG-REV-1, docs/dev/scored-reviews.md): record a juror's scores against a rubric, with the evidence each cell cites
//! checked at the run's commit. Files under the reviews folder, pinned by `meta` rows, one action-log line per write. The engine
//! records and checks; it never produces a score, never writes a claim, and no claim, matrix or relevance verb reads these files.
use super::governance::{self, Action};
use super::{AppError, Result};
use crate::domain::actionlog::sha256_hex;
use crate::domain::review::{
    self as rv, Cell, CsvRow, Pin, RefRes, RefSpec, Rubric, Run, ScoreText, Source,
};
use crate::store::{now_iso, Store};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 200;
const MAX_LIMIT: usize = 2000;
const CANDIDATES_SHOWN: usize = 10;
const UNRESOLVED_SHOWN: usize = 50;

pub const JUROR_NOTE: &str = "scores are a juror's judgement recorded as given (author = juror, never the engine); only the evidence references are checked, and only that the cited path and lines exist at the run's commit";

fn juror_limit() -> Value {
    json!({"code": "juror_scores", "detail": JUROR_NOTE})
}

/// The folder holding `rubrics/` and `runs/`: `--reviews-root`, else `<root>/reviews`.
pub fn folder(root: &Path, reviews_root: Option<&Path>) -> PathBuf {
    reviews_root
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join("reviews"))
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::InvalidArguments(msg.into())
}
fn read_capped(p: &Path) -> Result<Vec<u8>> {
    let len = std::fs::metadata(p)
        .map_err(|e| AppError::Io(p.to_path_buf(), e))?
        .len();
    if len > MAX_BYTES {
        return Err(bad(format!(
            "{} is {len} bytes; the limit is {MAX_BYTES}",
            p.display()
        )));
    }
    std::fs::read(p).map_err(|e| AppError::Io(p.to_path_buf(), e))
}
fn text_of(bytes: &[u8], p: &Path) -> Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| bad(format!("{} is not UTF-8 text", p.display())))
}
fn lf(s: &str) -> String {
    s.replace("\r\n", "\n")
}
fn limit_of(limit: Option<usize>) -> Result<usize> {
    match limit {
        None => Ok(DEFAULT_LIMIT),
        Some(n) if (1..=MAX_LIMIT).contains(&n) => Ok(n),
        Some(_) => Err(bad(format!("--limit must be 1..={MAX_LIMIT}"))),
    }
}
fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

// ---------------------------------------------------------------- rubrics

fn rubric_path(dir: &Path, name: &str) -> PathBuf {
    dir.join("rubrics").join(format!("{name}.md"))
}

fn rubric_names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir.join("rubrics"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    e.file_name()
                        .to_str()
                        .and_then(|n| n.strip_suffix(".md"))
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The rubric `name` with its file bytes' sha256.
fn load_rubric(dir: &Path, name: &str) -> Result<(Rubric, String)> {
    if !rv::token_ok(name) {
        return Err(bad(format!(
            "rubric name `{name}` must be lowercase [a-z0-9_-]"
        )));
    }
    let p = rubric_path(dir, name);
    if !p.is_file() {
        let names = rubric_names(dir);
        return Err(AppError::structured(
            "not_found",
            format!("no rubric named {name}"),
            Some("add it with `comparegraph reviews rubric add <file> --by <who>`".into()),
            Some(json!({ "candidates": names })),
        ));
    }
    let bytes = read_capped(&p)?;
    let r = rv::parse_rubric(&lf(&text_of(&bytes, &p)?))
        .map_err(|e| bad(format!("{}: {e}", p.display())))?;
    if r.name != name {
        return Err(bad(format!("{} names rubric `{}`", p.display(), r.name)));
    }
    Ok((r, sha256_hex(&bytes)))
}

/// `reviews rubric add FILE --by WHO [--dry-run]`: parse, snapshot as `rubrics/<name>.md` (LF line ends), pin its sha256 in `meta`
/// (`review-rubric:<name>`), log it. A rubric is immutable: the same bytes again are a no-op, other bytes under the same name are
/// refused (a changed rubric is a new name, so a run's pinned sha256 always names the rubric it was scored against).
pub fn rubric_add(
    root: &Path,
    reviews_root: Option<&Path>,
    file: &Path,
    by: &str,
    dry_run: bool,
) -> Result<Value> {
    if by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    let bytes = read_capped(file)?;
    let text = lf(&text_of(&bytes, file)?);
    let r = rv::parse_rubric(&text).map_err(|e| bad(format!("{}: {e}", file.display())))?;
    let norm = text.as_bytes().to_vec();
    let sha = sha256_hex(&norm);
    let dir = folder(root, reviews_root);
    let target = rubric_path(&dir, &r.name);
    let status = if target.is_file() {
        if sha256_hex(&read_capped(&target)?) == sha {
            "unchanged"
        } else {
            return Err(AppError::structured(
                "invalid_arguments",
                format!("rubric {} already exists with different content; a rubric is never changed in place", r.name),
                Some(format!("save the changed rubric under a new name (`rubric: {}-v2`)", r.name)),
                Some(json!({ "rubric": r.name })),
            ));
        }
    } else {
        "new"
    };
    let plan = json!({ "dry_run": dry_run, "rubric": r.name, "status": status, "sha256": sha, "kind": r.kind, "item": r.item, "dimensions": r.dimensions.len() });
    if dry_run || status == "unchanged" {
        return Ok(plan);
    }
    let store = Store::open_guarded(root)?;
    store.with_write_lock(|s| -> Result<Value> {
        super::archive::write_verified(&target, &norm)?;
        s.meta_set(&format!("review-rubric:{}", r.name), &sha)?;
        governance::append(
            s,
            root,
            &Action { verb: "reviews-rubric-add".into(), by: by.into(), inputs: json!({ "rubric": r.name, "sha256": sha, "dimensions": r.dimensions.len() }), ..Default::default() },
        )?;
        Ok(Value::Null)
    })?;
    Ok(plan)
}

/// `reviews rubrics`: every rubric snapshot with its dimensions.
pub fn rubrics(root: &Path, reviews_root: Option<&Path>) -> Result<Value> {
    let dir = folder(root, reviews_root);
    let (mut items, mut problems) = (vec![], vec![]);
    for n in rubric_names(&dir) {
        match load_rubric(&dir, &n) {
            Ok((r, sha)) => items.push(json!({
                "name": r.name, "kind": r.kind, "item": r.item, "scale": { "min": num(r.scale_min), "max": num(r.scale_max) },
                "target": num(r.target), "aggregate": if r.aggregate_mean { json!("mean") } else { Value::Null }, "description": r.description,
                "sha256": sha,
                "dimensions": r.dimensions.iter().map(|d| json!({ "id": d.id, "definition": d.definition, "target_means": d.target_means,
                    "target": num(d.target.unwrap_or(r.target)), "applies_to": d.applies_to })).collect::<Vec<_>>(),
            })),
            Err(e) => problems.push(json!({ "rubric": n, "problem": e.to_string() })),
        }
    }
    let total = items.len();
    Ok(json!({ "items": items, "problems": problems, "page": { "next": null, "total": total } }))
}

// ---------------------------------------------------------------- git at the run's commit

struct Tree {
    clone: PathBuf,
    sha: String,
    blobs: BTreeMap<String, (String, String)>,
    by_base: BTreeMap<String, Vec<String>>,
    cache: HashMap<String, Option<String>>,
}
impl Tree {
    fn open(clone: &Path, sha: &str) -> Result<Tree> {
        let idx = super::gitref::tree_index(clone, sha)?;
        let mut by_base: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for p in idx.blobs.keys() {
            by_base
                .entry(p.rsplit('/').next().unwrap_or(p).to_string())
                .or_default()
                .push(p.clone());
        }
        Ok(Tree {
            clone: clone.to_path_buf(),
            sha: sha.to_string(),
            blobs: idx.blobs,
            by_base,
            cache: HashMap::new(),
        })
    }
    fn has(&self, p: &str) -> bool {
        self.blobs.contains_key(p)
    }
    /// The file as text at the commit (lossy for non-UTF-8 bytes); read once.
    fn text(&mut self, p: &str) -> Option<String> {
        if let Some(c) = self.cache.get(p) {
            return c.clone();
        }
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.clone)
            .args(["cat-file", "blob"])
            .arg(format!("{}:{p}", self.sha))
            .output()
            .ok()
            .filter(|o| o.status.success());
        let t = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        self.cache.insert(p.to_string(), t.clone());
        t
    }
}

fn norm_rel(p: &str) -> Result<String> {
    let t = p.trim().trim_start_matches("./").trim_end_matches('/');
    if t.is_empty()
        || t.contains('\\')
        || t.starts_with('/')
        || t.split('/').any(|c| c == ".." || c.is_empty())
    {
        return Err(bad(format!("`{p}` is not a repo-relative path")));
    }
    Ok(t.to_string())
}

fn unresolved(spec: &RefSpec, reason: &str, candidates: Vec<String>) -> RefRes {
    RefRes {
        text: spec.text(),
        state: "unresolved".into(),
        resolved_by: None,
        path: None,
        line_start: spec.lines.map(|l| l.0),
        line_end: spec.lines.map(|l| l.1),
        blob: None,
        span_sha256: None,
        reason: Some(reason.into()),
        candidates,
    }
}

/// Resolve one reference at the run's commit: the path as written, then `evidence_base`, then the aliases, then a UNIQUE basename.
/// A basename that several files carry is `unresolved` with its candidates, never guessed.
fn resolve_ref(
    spec: &RefSpec,
    t: &mut Tree,
    bases: &[String],
    aliases: &BTreeMap<String, String>,
) -> RefRes {
    let name = spec.name.as_str();
    let mut found: Option<(String, &str)> = None;
    if t.has(name) {
        found = Some((name.to_string(), "exact"));
    }
    if found.is_none() {
        found = bases
            .iter()
            .map(|b| format!("{b}/{name}"))
            .find(|p| t.has(p))
            .map(|p| (p, "evidence_base"));
    }
    if found.is_none() {
        if let Some(a) = aliases.get(name) {
            if t.has(a) {
                found = Some((a.clone(), "alias"));
            } else {
                return unresolved(spec, "alias_target_missing", vec![a.clone()]);
            }
        }
    }
    if found.is_none() && !name.contains('/') {
        match t.by_base.get(name).map(Vec::as_slice) {
            Some([one]) => found = Some((one.clone(), "unique_basename")),
            Some(many) if many.len() > 1 => {
                let mut c: Vec<String> = many.iter().take(CANDIDATES_SHOWN).cloned().collect();
                c.sort();
                return unresolved(spec, "ambiguous_basename", c);
            }
            _ => {}
        }
    }
    let Some((path, by)) = found else {
        return unresolved(spec, "no_such_file", vec![]);
    };
    let blob = t.blobs.get(&path).map(|b| b.1.clone());
    let (span, ls, le) = match spec.lines {
        None => (None, None, None),
        Some((a, b)) => {
            let text = t.text(&path).unwrap_or_default();
            match crate::application::lines::span_hash(&text, a, b) {
                Some(h) => (Some(h), Some(a), Some(b)),
                None => {
                    let mut r = unresolved(spec, "line_out_of_range", vec![]);
                    r.path = Some(path);
                    r.reason = Some(format!(
                        "line_out_of_range (the file has {} lines)",
                        text.lines().count()
                    ));
                    return r;
                }
            }
        }
    };
    RefRes {
        text: spec.text(),
        state: "resolved".into(),
        resolved_by: Some(by.into()),
        path: Some(path),
        line_start: ls,
        line_end: le,
        blob,
        span_sha256: span,
        reason: None,
        candidates: vec![],
    }
}

// ---------------------------------------------------------------- import

pub struct ImportOpts<'a> {
    pub file: &'a Path,
    pub rubric: &'a str,
    pub repo: &'a str,
    pub by: &'a str,
    pub sha: Option<&'a str>,
    pub juror: Option<&'a str>,
    pub model: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub round: u32,
    pub date: Option<&'a str>,
    pub evidence_base: &'a [String],
    pub aliases: &'a [String],
    pub supersedes: Option<&'a str>,
    pub dry_run: bool,
}

fn run_path(dir: &Path, id: &str) -> PathBuf {
    dir.join("runs").join(format!("{id}.json"))
}

fn dimension_error(row: &CsvRow, r: &Rubric) -> AppError {
    let ids: Vec<&str> = r.dimensions.iter().map(|d| d.id.as_str()).collect();
    AppError::structured(
        "invalid_arguments",
        format!(
            "row {}: unknown dimension `{}` (rubric {} has: {})",
            row.line,
            row.dimension,
            r.name,
            ids.join(", ")
        ),
        Some("fix the dimension name, or add the dimension to a new rubric".into()),
        Some(json!({ "row": row.line, "dimension": row.dimension, "candidates": ids })),
    )
}

fn build_cells(
    r: &Rubric,
    rows: &[&CsvRow],
    t: &mut Tree,
    bases: &[String],
    aliases: &BTreeMap<String, String>,
) -> Result<Vec<Cell>> {
    let known: BTreeSet<String> = aliases.keys().cloned().collect();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cells: Vec<Cell> = vec![];
    for row in rows {
        if r.dimension(&row.dimension).is_none() {
            return Err(dimension_error(row, r));
        }
        if !seen.insert((row.item.clone(), row.dimension.clone())) {
            return Err(bad(format!(
                "row {}: {} / {} is scored twice",
                row.line, row.item, row.dimension
            )));
        }
        let applies = r.applies(&row.dimension, &row.item);
        let (status, score, note) = match &row.score {
            ScoreText::Value(v) => {
                if !applies {
                    return Err(bad(format!("row {}: dimension `{}` does not apply to {} `{}`; leave the score blank or `na`", row.line, row.dimension, r.item, row.item)));
                }
                if *v < r.scale_min || *v > r.scale_max {
                    return Err(bad(format!(
                        "row {}: score {} is off the scale {}..{}",
                        row.line, v, r.scale_min, r.scale_max
                    )));
                }
                ("scored", Some(*v), row.evidence.clone())
            }
            ScoreText::Na => {
                if applies && row.evidence.is_empty() {
                    return Err(bad(format!(
                        "row {}: `na` needs its reason in the evidence column",
                        row.line
                    )));
                }
                ("na", None, row.evidence.clone())
            }
            ScoreText::Blank if applies => ("missing", None, row.evidence.clone()),
            ScoreText::Blank => (
                "na",
                None,
                if row.evidence.is_empty() {
                    "the dimension does not apply to this item".to_string()
                } else {
                    row.evidence.clone()
                },
            ),
        };
        let mut specs: Vec<RefSpec> = row.refs.clone();
        for s in rv::extract_refs(&row.evidence, &known) {
            if !specs.contains(&s) {
                specs.push(s);
            }
        }
        let refs: Vec<RefRes> = specs
            .iter()
            .map(|s| resolve_ref(s, t, bases, aliases))
            .collect();
        cells.push(Cell {
            item: row.item.clone(),
            dimension: row.dimension.clone(),
            status: status.into(),
            score,
            note,
            evidence: rv::evidence_state(&refs).into(),
            refs,
            feature: row.feature.clone(),
        });
    }
    // an applicable dimension the juror did not list is a missing cell: the run is incomplete, never silently short
    let items: BTreeSet<&str> = rows.iter().map(|x| x.item.as_str()).collect();
    for item in items {
        for d in &r.dimensions {
            if r.applies(&d.id, item) && !seen.contains(&(item.to_string(), d.id.clone())) {
                cells.push(Cell {
                    item: item.into(),
                    dimension: d.id.clone(),
                    status: "missing".into(),
                    score: None,
                    note: String::new(),
                    evidence: "uncited".into(),
                    refs: vec![],
                    feature: String::new(),
                });
            }
        }
    }
    cells.sort_by(|a, b| (&a.item, &a.dimension).cmp(&(&b.item, &b.dimension)));
    Ok(cells)
}

fn refs_json(c: &rv::Counts) -> Value {
    json!({ "total": c.refs_total, "resolved": c.refs_resolved, "unresolved": c.refs_unresolved, "ambiguous": c.refs_ambiguous })
}

fn repo_safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

struct Planned {
    run: Run,
    bytes: Vec<u8>,
    path: PathBuf,
    sha256: String,
    existing: bool,
}

/// `reviews import FILE --rubric R --repo X --by W ...`: one scores CSV becomes one run per distinct juror. Every refusal is checked
/// before anything is written; `--dry-run` runs the same checks and the same reference resolution and writes nothing (no file, no
/// meta row, no log line, no store change).
pub fn import(root: &Path, reviews_root: Option<&Path>, o: &ImportOpts) -> Result<Value> {
    if o.by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    if o.round == 0 {
        return Err(bad("--round must be 1 or more"));
    }
    let dir = folder(root, reviews_root);
    let (rubric, rubric_sha) = load_rubric(&dir, o.rubric)?;
    let kind = o.kind.unwrap_or(&rubric.kind).to_string();
    if !rv::KINDS.contains(&kind.as_str()) {
        return Err(bad(format!(
            "--kind must be one of {}",
            rv::KINDS.join(", ")
        )));
    }
    let date = match o.date {
        Some(d) if rv::date_ok(d) => d.to_string(),
        Some(d) => return Err(bad(format!("--date `{d}` must be YYYY-MM-DD"))),
        None => now_iso()[..10].to_string(),
    };
    let bytes = read_capped(o.file)?;
    let text = text_of(&bytes, o.file)?;
    let rows = rv::parse_csv(&text, &rubric.item)
        .map_err(|e| bad(format!("{}: {e}", o.file.display())))?;
    let source = Source {
        file: o
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        sha256: sha256_hex(&bytes),
    };
    let bases: Vec<String> = o
        .evidence_base
        .iter()
        .map(|b| norm_rel(b))
        .collect::<Result<_>>()?;
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    for a in o.aliases {
        let (k, v) = a
            .split_once('=')
            .ok_or_else(|| bad(format!("--alias `{a}` must be NAME=repo/relative/path")))?;
        let k = k.trim();
        if k.is_empty()
            || k.contains(char::is_whitespace)
            || aliases.insert(k.to_string(), norm_rel(v)?).is_some()
        {
            return Err(bad(format!(
                "--alias `{a}`: the name must be one word and given once"
            )));
        }
    }
    if !repo_safe(o.repo) {
        return Err(bad(format!("repo name `{}` is not path-safe", o.repo)));
    }
    // planning only reads: a refusal never opens a writer
    let store = Store::open_read_only(root)?;
    let repo = store
        .repo_by_name(o.repo)?
        .ok_or_else(|| AppError::NotFound(format!("no repo named {}", o.repo)))?;
    super::archive::refuse_if_archived(&store, o.repo)?;
    let clone = Path::new(&repo.path);
    // one run per distinct juror
    let mut groups: BTreeMap<String, Vec<&CsvRow>> = BTreeMap::new();
    for row in &rows {
        let j = if row.juror.is_empty() {
            o.juror.unwrap_or("").to_string()
        } else {
            row.juror.clone()
        };
        if j.trim().is_empty() {
            return Err(bad(format!(
                "row {}: no juror (give --juror or a `juror` column)",
                row.line
            )));
        }
        groups.entry(j).or_default().push(row);
    }
    let mut planned: Vec<Planned> = vec![];
    for (juror, grows) in &groups {
        // one commit per run
        let mut raw: BTreeSet<String> = grows
            .iter()
            .map(|r| r.sha.clone())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(s) = o.sha {
            raw.insert(s.to_string());
        }
        let mut full: BTreeSet<String> = BTreeSet::new();
        for s in &raw {
            full.insert(resolve_commit(clone, s)?);
        }
        let sha = match full.len() {
            0 => return Err(bad(
                "no commit: give --sha or a `sha` column (the evidence is checked at one commit)",
            )),
            1 => full.into_iter().next().unwrap(),
            _ => {
                return Err(AppError::structured(
                    "invalid_arguments",
                    format!("juror {juror}: the rows name {} different commits ({}); a run is scored at one commit", full.len(), full.iter().map(|s| &s[..12]).collect::<Vec<_>>().join(", ")),
                    Some("split the CSV by commit, one import each".into()),
                    Some(json!({ "juror": juror, "commits": full })),
                ));
            }
        };
        let mut tree = Tree::open(clone, &sha)?;
        let cells = build_cells(&rubric, grows, &mut tree, &bases, &aliases)?;
        let id = format!(
            "{}/{}/{}-r{}-{}",
            rubric.name,
            o.repo,
            date,
            o.round,
            rv::slug(juror)
        );
        if rv::slug(juror).is_empty() {
            return Err(bad(format!(
                "juror `{juror}` has no letters or digits to name the run by"
            )));
        }
        if let Some(s) = o.supersedes {
            let p = run_path(&dir, s);
            if s == id || !p.is_file() || !s.starts_with(&format!("{}/{}/", rubric.name, o.repo)) {
                return Err(bad(format!(
                    "--supersedes `{s}` must name an existing run of {} on {}, other than this one",
                    rubric.name, o.repo
                )));
            }
        }
        let run = Run {
            schema: rv::RUN_SCHEMA.into(),
            id: id.clone(),
            rubric: Pin {
                name: rubric.name.clone(),
                sha256: rubric_sha.clone(),
            },
            repo: o.repo.into(),
            sha,
            date: date.clone(),
            juror: juror.clone(),
            model: o.model.unwrap_or("").to_string(),
            kind: kind.clone(),
            round: o.round,
            supersedes: o.supersedes.map(String::from),
            source: source.clone(),
            evidence_base: bases.clone(),
            aliases: aliases.clone(),
            cells,
        };
        let out = format!("{}\n", serde_json::to_string_pretty(&run).unwrap()).into_bytes();
        let path = run_path(&dir, &id);
        let sha256 = sha256_hex(&out);
        let existing = if path.is_file() {
            if read_capped(&path)? != out {
                return Err(AppError::structured(
                    "invalid_arguments",
                    format!("run {id} already exists with different content; a recorded run is never rewritten"),
                    Some(format!("a correction is a new run: import again with --round {} --supersedes {id}", o.round + 1)),
                    Some(json!({ "run": id })),
                ));
            }
            true
        } else {
            false
        };
        planned.push(Planned {
            run,
            bytes: out,
            path,
            sha256,
            existing,
        });
    }
    if !o.dry_run {
        let writer = Store::open_guarded(root)?;
        writer.with_write_lock(|s| -> Result<Value> {
            for p in &planned {
                // the pin must agree with the file before anything is added beside it
                let pin = s.meta_get(&format!("review:{}", p.run.id))?;
                if let Some(pin) = pin.filter(|x| *x != p.sha256) {
                    return Err(AppError::structured("check_failed", format!("run {} is pinned to {pin} but would be {}", p.run.id, p.sha256), Some("`reviews show` names the pin; a pinned run is never rewritten".into()), None));
                }
            }
            for p in planned.iter().filter(|p| !p.existing) {
                super::archive::write_verified(&p.path, &p.bytes)?;
                s.meta_set(&format!("review:{}", p.run.id), &p.sha256)?;
                let c = rv::counts(&p.run, Some(&rubric));
                governance::append(
                    s,
                    root,
                    &Action {
                        verb: "reviews-import".into(),
                        repo: Some(o.repo.into()),
                        by: o.by.into(),
                        inputs: json!({ "run": p.run.id, "run_sha256": p.sha256, "rubric_sha256": rubric_sha, "source_sha256": source.sha256, "commit": p.run.sha,
                                        "juror": p.run.juror, "cells": c.cells, "refs": refs_json(&c) }),
                        ..Default::default()
                    },
                )?;
            }
            Ok(Value::Null)
        })?;
    }
    let mut total = rv::Counts::default();
    let runs: Vec<Value> = planned
        .iter()
        .map(|p| {
            let c = rv::counts(&p.run, Some(&rubric));
            total.add(&c);
            let unres: Vec<Value> = p
                .run
                .cells
                .iter()
                .flat_map(|cell| cell.refs.iter().filter(|r| !r.is_resolved()).map(move |r| json!({ "item": cell.item, "dimension": cell.dimension, "ref": r.text, "reason": r.reason, "candidates": r.candidates })))
                .take(UNRESOLVED_SHOWN)
                .collect();
            json!({ "id": p.run.id, "status": if p.existing { "unchanged" } else { "new" }, "sha256": p.sha256, "juror": p.run.juror, "round": p.run.round, "commit": p.run.sha,
                    "cells": c.cells, "scored": c.scored, "na": c.na, "missing": c.missing, "incomplete": c.missing > 0, "refs": refs_json(&c), "unresolved": unres })
        })
        .collect();
    Ok(json!({
        "dry_run": o.dry_run, "rubric": { "name": rubric.name, "sha256": rubric_sha }, "repo": o.repo, "runs": runs,
        "refs": refs_json(&total), "limitation_items": [juror_limit()],
    }))
}

fn resolve_commit(clone: &Path, s: &str) -> Result<String> {
    super::gitref::resolve(clone, s).map_err(|_| {
        AppError::structured(
            "clone_unavailable",
            format!(
                "the commit `{s}` is not in the clone at {}",
                clone.display()
            ),
            Some("fetch it into the clone, or name a commit the clone holds".into()),
            Some(json!({ "commit": s })),
        )
    })
}

// ---------------------------------------------------------------- reading runs

struct Loaded {
    run: Run,
    sha256: String,
}

fn load_run_file(p: &Path) -> Result<Loaded> {
    let bytes = read_capped(p)?;
    let run: Run =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("{}: {e}", p.display())))?;
    if run.schema != rv::RUN_SCHEMA {
        return Err(bad(format!(
            "{} is `{}`, not {}",
            p.display(),
            run.schema,
            rv::RUN_SCHEMA
        )));
    }
    Ok(Loaded {
        sha256: sha256_hex(&bytes),
        run,
    })
}

fn list_runs(dir: &Path, rubric: Option<&str>, repo: Option<&str>) -> (Vec<Loaded>, Vec<Value>) {
    let (mut out, mut problems) = (vec![], vec![]);
    let sub = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    for rd in sub(&dir.join("runs")).into_iter().filter(|p| p.is_dir()) {
        if rubric.is_some_and(|r| rd.file_name().is_none_or(|n| n.to_string_lossy() != r)) {
            continue;
        }
        for pd in sub(&rd).into_iter().filter(|p| p.is_dir()) {
            if repo.is_some_and(|r| pd.file_name().is_none_or(|n| n.to_string_lossy() != r)) {
                continue;
            }
            for f in sub(&pd)
                .into_iter()
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
            {
                match load_run_file(&f) {
                    Ok(l) => out.push(l),
                    Err(e) => problems.push(json!({ "file": format!("{}/{}/{}", rd.file_name().unwrap().to_string_lossy(), pd.file_name().unwrap().to_string_lossy(), f.file_name().unwrap().to_string_lossy()), "problem": e.to_string() })),
                }
            }
        }
    }
    out.sort_by(|a, b| a.run.id.cmp(&b.run.id));
    (out, problems)
}

fn load_by_id(dir: &Path, id: &str) -> Result<Loaded> {
    let parts: Vec<&str> = id.split('/').collect();
    let p = run_path(dir, id);
    if parts.len() != 3 || parts.iter().any(|x| x.is_empty() || *x == "..") || !p.is_file() {
        let (all, _) = list_runs(dir, None, None);
        let c: Vec<String> = all.iter().map(|l| l.run.id.clone()).take(20).collect();
        return Err(AppError::structured(
            "not_found",
            format!("no review run `{id}`"),
            Some("`comparegraph reviews runs` lists the run ids".into()),
            Some(json!({ "candidates": c })),
        ));
    }
    load_run_file(&p)
}

/// The rubric a run was scored against, when the file there still has the sha256 the run pinned.
fn rubric_for(
    dir: &Path,
    run: &Run,
    cache: &mut HashMap<String, Option<Rubric>>,
    lims: &mut Vec<Value>,
) -> Option<Rubric> {
    cache
        .entry(run.rubric.name.clone())
        .or_insert_with(|| match load_rubric(dir, &run.rubric.name) {
            Ok((r, sha)) if sha == run.rubric.sha256 => Some(r),
            Ok(_) => {
                lims.push(json!({ "code": "rubric_changed", "detail": format!("rubric {} no longer has the sha256 run(s) pinned; target and below-target counts are not computed for it", run.rubric.name) }));
                None
            }
            Err(_) => {
                lims.push(json!({ "code": "rubric_missing", "detail": format!("rubric {} is not in the reviews folder; target and below-target counts are not computed for it", run.rubric.name) }));
                None
            }
        })
        .clone()
}

fn header(run: &Run) -> Value {
    json!({ "id": run.id, "rubric": run.rubric, "repo": run.repo, "sha": run.sha, "date": run.date, "juror": run.juror, "model": run.model, "kind": run.kind,
            "round": run.round, "supersedes": run.supersedes, "source": run.source, "evidence_base": run.evidence_base, "aliases": run.aliases })
}

fn truncated(lims: &mut Vec<Value>, what: &str, n: usize, cap: usize) {
    if n > cap {
        lims.push(json!({ "code": "truncated", "detail": format!("{what}: {n} rows, the first {cap} listed; raise --limit, up to {MAX_LIMIT}") }));
    }
}

/// `reviews runs [--rubric R] [--repo X]`
pub fn runs(
    root: &Path,
    reviews_root: Option<&Path>,
    rubric: Option<&str>,
    repo: Option<&str>,
    limit: Option<usize>,
) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let (all, problems) = list_runs(&dir, rubric, repo);
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let superseded: BTreeMap<&str, &str> = all
        .iter()
        .filter_map(|l| l.run.supersedes.as_deref().map(|s| (s, l.run.id.as_str())))
        .collect();
    let total = all.len();
    let mut items = vec![];
    for l in all.iter().take(cap) {
        let r = &l.run;
        let rub = rubric_for(&dir, r, &mut cache, &mut lims);
        let c = rv::counts(r, rub.as_ref());
        items.push(json!({
            "id": r.id, "rubric": r.rubric.name, "repo": r.repo, "sha": r.sha, "date": r.date, "juror": r.juror, "model": r.model, "kind": r.kind, "round": r.round,
            "supersedes": r.supersedes, "superseded_by": superseded.get(r.id.as_str()), "cells": c.cells, "scored": c.scored, "na": c.na, "missing": c.missing,
            "incomplete": c.missing > 0, "below_target": if rub.is_some() { json!(c.below_target) } else { Value::Null }, "refs": refs_json(&c),
        }));
    }
    truncated(&mut lims, "runs", total, cap);
    lims.dedup();
    Ok(
        json!({ "items": items, "problems": problems, "page": { "next": null, "total": total }, "limitation_items": lims }),
    )
}

/// `reviews show RUN`: the run, its counts and every cell with its references.
pub fn show(root: &Path, reviews_root: Option<&Path>, id: &str) -> Result<Value> {
    let dir = folder(root, reviews_root);
    let l = load_by_id(&dir, id)?;
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let rub = rubric_for(&dir, &l.run, &mut cache, &mut lims);
    let c = rv::counts(&l.run, rub.as_ref());
    let ev = |s: &str| l.run.cells.iter().filter(|x| x.evidence == s).count();
    let pin = match Store::open_read_only(root).and_then(|s| s.meta_get(&format!("review:{id}"))) {
        Ok(Some(p)) if p == l.sha256 => "match",
        Ok(Some(_)) => "mismatch",
        Ok(None) => "absent",
        Err(_) => "no_store",
    };
    if pin == "mismatch" {
        lims.push(json!({ "code": "pin_mismatch", "detail": "the run file does not have the sha256 pinned in the store; it was changed after import" }));
    }
    Ok(json!({
        "run": header(&l.run), "sha256": l.sha256, "pin": pin,
        "summary": { "cells": c.cells, "scored": c.scored, "na": c.na, "missing": c.missing, "incomplete": c.missing > 0,
                     "below_target": if rub.is_some() { json!(c.below_target) } else { Value::Null }, "refs": refs_json(&c),
                     "evidence": { "cited": ev("cited"), "uncited": ev("uncited"), "unresolved": ev("unresolved") } },
        "cells": l.run.cells, "limitation_items": lims,
    }))
}

/// `reviews gap [--rubric R] [--run ID] [--item I]`: the scored cells below target, largest gap first, with the evidence each cites.
/// With no `--run`, every run not superseded by another counts. Targets come from the rubric; nothing is computed beyond target minus score.
pub fn gap(
    root: &Path,
    reviews_root: Option<&Path>,
    rubric: Option<&str>,
    run: Option<&str>,
    item: Option<&str>,
    limit: Option<usize>,
) -> Result<Value> {
    let (cap, dir) = (limit_of(limit)?, folder(root, reviews_root));
    let (loaded, problems) = match run {
        Some(id) => (vec![load_by_id(&dir, id)?], vec![]),
        None => {
            let (all, problems) = list_runs(&dir, rubric, None);
            let sup: BTreeSet<String> = all
                .iter()
                .filter_map(|l| l.run.supersedes.clone())
                .collect();
            (
                all.into_iter()
                    .filter(|l| !sup.contains(&l.run.id))
                    .collect(),
                problems,
            )
        }
    };
    let (mut cache, mut lims) = (HashMap::new(), vec![juror_limit()]);
    let (mut rows, mut by_item, mut missing, mut total) =
        (vec![], vec![], vec![], rv::Counts::default());
    let mut run_ids = vec![];
    for l in &loaded {
        if rubric.is_some_and(|r| l.run.rubric.name != r) {
            continue;
        }
        let Some(rub) = rubric_for(&dir, &l.run, &mut cache, &mut lims) else {
            continue;
        };
        run_ids.push(l.run.id.clone());
        total.add(&rv::counts(&l.run, Some(&rub)));
        rows.extend(rv::gap_rows(&rub, &l.run, item));
        let items: BTreeSet<&str> = l
            .run
            .cells
            .iter()
            .map(|c| c.item.as_str())
            .filter(|i| item.is_none_or(|x| x == *i))
            .collect();
        for it in items {
            let cs: Vec<&Cell> = l.run.cells.iter().filter(|c| c.item == it).collect();
            let below = cs
                .iter()
                .filter(|c| {
                    c.status == "scored" && c.score.is_some_and(|s| s < rub.target_of(&c.dimension))
                })
                .count();
            let mut v = json!({ "run": l.run.id, "item": it, "scored": cs.iter().filter(|c| c.status == "scored").count(), "below_target": below,
                                "na": cs.iter().filter(|c| c.status == "na").count(), "missing": cs.iter().filter(|c| c.status == "missing").count() });
            if rub.aggregate_mean {
                v["mean"] = rv::item_mean(&l.run, it).map_or(Value::Null, num_mean);
            }
            by_item.push(v);
        }
        missing.extend(
            l.run
                .cells
                .iter()
                .filter(|c| c.status == "missing" && item.is_none_or(|x| x == c.item))
                .map(|c| json!({ "run": l.run.id, "item": c.item, "dimension": c.dimension })),
        );
    }
    rv::sort_gaps(&mut rows);
    let n = rows.len();
    let items: Vec<Value> = rows
        .iter()
        .take(cap)
        .map(|g| {
            json!({ "run": g.run, "item": g.item, "dimension": g.dimension, "score": num(g.score), "target": num(g.target), "gap": num_mean(g.gap), "evidence": g.cell.evidence,
                    "refs": g.cell.refs, "note": g.cell.note })
        })
        .collect();
    truncated(&mut lims, "below-target cells", n, cap);
    lims.dedup();
    if run_ids.is_empty() {
        lims.push(json!({ "code": "no_runs", "detail": "no review run matched; `reviews import` records one" }));
    }
    Ok(json!({
        "runs": run_ids,
        "summary": { "runs": run_ids_len(&loaded, rubric), "cells": total.cells, "scored": total.scored, "na": total.na, "missing": total.missing,
                     "below_target": total.below_target, "met": total.met, "incomplete": total.missing > 0, "refs": refs_json(&total) },
        "items": items, "by_item": by_item, "missing": missing, "problems": problems,
        "page": { "next": null, "total": n }, "limitation_items": lims,
    }))
}

fn run_ids_len(l: &[Loaded], rubric: Option<&str>) -> usize {
    l.iter()
        .filter(|x| rubric.is_none_or(|r| x.run.rubric.name == r))
        .count()
}

/// A mean or gap: whole numbers print as integers, others with up to 4 decimals (no float noise in goldens).
fn num_mean(v: f64) -> Value {
    let r = (v * 10_000.0).round() / 10_000.0;
    num(r)
}
