//! Scored reviews (CG-REV-1, docs/dev/scored-reviews.md): record a juror's scores against a rubric, with the evidence each cell cites
//! checked at the run's commit. Files under the reviews folder, pinned by `meta` rows, one action-log line per write. The engine
//! records and checks; it never produces a score, never writes a claim, and no claim, matrix or relevance verb reads these files.
use comparegraph_core::governance::{self, Action};
use comparegraph_core::error::{AppError, Result};
use comparegraph_core::domain::actionlog::sha256_hex;
use crate::review::{
    self as rv, Cell, CsvRow, Pin, RefRes, RefSpec, Rubric, Run, ScoreText, Source,
};
use comparegraph_core::store::{now_iso, Store};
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

pub fn juror_limit() -> Value {
    json!({"code": "juror_scores", "detail": JUROR_NOTE})
}

/// The folder holding `rubrics/` and `runs/`: `--reviews-root`, else `<root>/reviews`.
pub fn folder(root: &Path, reviews_root: Option<&Path>) -> PathBuf {
    reviews_root
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join("reviews"))
}

pub fn bad(msg: impl Into<String>) -> AppError {
    AppError::InvalidArguments(msg.into())
}
pub fn read_capped(p: &Path) -> Result<Vec<u8>> {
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
pub fn text_of(bytes: &[u8], p: &Path) -> Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| bad(format!("{} is not UTF-8 text", p.display())))
}
pub fn lf(s: &str) -> String {
    s.replace("\r\n", "\n")
}
pub fn limit_of(limit: Option<usize>) -> Result<usize> {
    match limit {
        None => Ok(DEFAULT_LIMIT),
        Some(n) if (1..=MAX_LIMIT).contains(&n) => Ok(n),
        Some(_) => Err(bad(format!("--limit must be 1..={MAX_LIMIT}"))),
    }
}
pub fn num(v: f64) -> Value {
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
pub fn load_rubric(dir: &Path, name: &str) -> Result<(Rubric, String)> {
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
/// A `.comparegraph` workspace exists under `root`.
pub fn has_store(root: &Path) -> bool {
    root.join(".comparegraph").exists()
}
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
    if !has_store(root) {
        // no .comparegraph workspace (scoring capture files alone): the snapshot is written, nothing is pinned or logged
        comparegraph_core::fsio::write_verified(&target, &norm)?;
        let mut plan = plan;
        plan["limitation_items"] = json!([{ "code": "no_store", "detail": "no .comparegraph workspace: the rubric snapshot is written, but not pinned in a store and not in the action log" }]);
        return Ok(plan);
    }
    let store = Store::open_guarded(root)?;
    store.with_write_lock(|s| -> Result<Value> {
        comparegraph_core::fsio::write_verified(&target, &norm)?;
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
                "category": r.category, "sha256": sha,
                "dimensions": r.dimensions.iter().map(|d| json!({ "id": d.id, "definition": d.definition, "target_means": d.target_means,
                    "target": num(d.target.unwrap_or(r.target)), "applies_to": d.applies_to, "weight": num(d.weight.unwrap_or(1.0)) })).collect::<Vec<_>>(),
            })),
            Err(e) => problems.push(json!({ "rubric": n, "problem": e.to_string() })),
        }
    }
    let total = items.len();
    Ok(json!({ "items": items, "problems": problems, "page": { "next": null, "total": total } }))
}

// ---------------------------------------------------------------- git at the run's commit

pub struct Tree {
    pub clone: PathBuf,
    pub sha: String,
    pub blobs: BTreeMap<String, (String, String)>,
    by_base: BTreeMap<String, Vec<String>>,
    cache: HashMap<String, Option<String>>,
}
impl Tree {
    /// No clone: the tree of a run scored from capture files alone (no path resolves in it)
    pub fn empty() -> Tree {
        Tree { clone: PathBuf::new(), sha: String::new(), blobs: BTreeMap::new(), by_base: BTreeMap::new(), cache: HashMap::new() }
    }
    pub fn open(clone: &Path, sha: &str) -> Result<Tree> {
        let idx = comparegraph_core::gitref::tree_index(clone, sha)?;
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
    pub fn text(&mut self, p: &str) -> Option<String> {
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

pub fn norm_rel(p: &str) -> Result<String> {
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
            match comparegraph_core::lines::span_hash(&text, a, b) {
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

/// The node of a design copy a selector names. Grammar (no spaces; a node is one element, never a path):
/// `@N` the node index; `tag`, `#id`, `.class`, `tag#id`, `tag.class`, `tag@role`, `tag[role]`; `[data-testid=x]`, `[id=x]`, `[role=x]`,
/// `[class=x]`, `[aria-label=x]` (alone or after a tag; several parts are all required); `text:WORD` (the node's name or aria-label contains
/// the word). A bare word that is no tag of the capture is tried as a test id, an id, a class and a role, in that order, so `buy-yes` finds
/// `data-testid="buy-yes"`. Several matches are an error that lists them as `@N` (never a guess); none is an empty list.
pub fn select_node<'a>(nodes: &'a [Value], sel: &str) -> std::result::Result<&'a Value, Vec<String>> {
    select_node_how(nodes, sel).map(|(n, _)| n)
}
/// [`select_node`] and how the node was found: `@N`, or the part of the node the selector matched (`testid`, `id`, `class`, `role`, `label`, `text`, `tag`).
pub fn select_node_how<'a>(nodes: &'a [Value], sel: &str) -> std::result::Result<(&'a Value, &'static str), Vec<String>> {
    if let Some(i) = sel.strip_prefix('@').and_then(|n| n.parse::<u64>().ok()) {
        return nodes.iter().find(|n| n["i"] == i).map(|n| (n, "@N")).ok_or_else(Vec::new);
    }
    let cands = |hits: Vec<&'a Value>| -> Vec<String> { hits.iter().take(CANDIDATES_SHOWN).map(|n| format!("@{}", n["i"])).collect() };
    let one = |hits: Vec<&'a Value>, via: &'static str| match hits.as_slice() {
        [one] => Ok((*one, via)),
        many => Err(cands(many.to_vec())),
    };
    if let Some(w) = sel.strip_prefix("text:") {
        let w = w.to_lowercase();
        let hits: Vec<&Value> = nodes.iter().filter(|n| !w.is_empty() && ["name", "label"].iter().any(|k| n[*k].as_str().is_some_and(|t| t.to_lowercase().contains(&w)))).collect();
        return one(hits, "text");
    }
    let q = parse_selector(sel);
    let hits: Vec<&Value> = nodes.iter().filter(|n| q.matches(n)).collect();
    if hits.is_empty() && q.bare_only() {
        let w = q.tag.clone().unwrap_or_default();
        for (key, via) in [("testid", "testid"), ("id", "id"), ("class", "class"), ("role", "role")] {
            let h: Vec<&Value> = nodes.iter().filter(|n| if key == "class" { has_class(n, &w) } else { n[key] == w.as_str() }).collect();
            if !h.is_empty() {
                return one(h, via);
            }
        }
        return Err(vec![]);
    }
    let via = q.via();
    one(hits, via)
}
#[derive(Default)]
struct Selector {
    tag: Option<String>,
    attrs: Vec<(&'static str, String)>,
}
fn has_class(n: &Value, c: &str) -> bool {
    n["class"].as_str().is_some_and(|s| s.split_whitespace().any(|x| x == c))
}
impl Selector {
    fn bare_only(&self) -> bool {
        self.tag.is_some() && self.attrs.is_empty()
    }
    fn matches(&self, n: &Value) -> bool {
        self.tag.as_ref().is_none_or(|t| n["tag"] == t.as_str())
            && self.attrs.iter().all(|(k, v)| match *k {
                "class" => has_class(n, v),
                "label" => n["label"].as_str().is_some_and(|l| l.to_lowercase().contains(&v.to_lowercase())),
                k => n[k] == v.as_str(),
            })
    }
    fn via(&self) -> &'static str {
        for k in ["testid", "id", "class", "role", "label"] {
            if self.attrs.iter().any(|(a, _)| *a == k) {
                return k;
            }
        }
        "tag"
    }
}
fn parse_selector(sel: &str) -> Selector {
    let mut q = Selector::default();
    let end = sel.find(['#', '.', '[', '@']).unwrap_or(sel.len());
    if end > 0 {
        q.tag = Some(sel[..end].to_string());
    }
    let mut rest = &sel[end..];
    while let Some(c) = rest.chars().next() {
        let body = &rest[1..];
        if c == '[' {
            let close = body.find(']').unwrap_or(body.len());
            let inner = body[..close].trim_matches(|c| c == '"' || c == '\'');
            let (k, v) = inner.split_once('=').map_or(("role", inner), |(k, v)| (k.trim(), v.trim_matches(|c| c == '"' || c == '\'')));
            let key = match k {
                "data-testid" | "testid" => "testid",
                "aria-label" | "label" => "label",
                "id" => "id",
                "class" => "class",
                _ => "role",
            };
            q.attrs.push((key, v.to_string()));
            rest = body.get(close + 1..).unwrap_or("");
            continue;
        }
        let stop = body.find(['#', '.', '[', '@']).unwrap_or(body.len());
        let key = match c {
            '#' => "id",
            '.' => "class",
            _ => "role",
        };
        q.attrs.push((key, body[..stop].to_string()));
        rest = &body[stop..];
    }
    q
}
const STOP_WORDS: &[&str] = &["the", "and", "with", "for", "this", "that", "are", "not", "but", "has", "have", "its", "from", "too", "can", "all", "any", "one"];
fn words_of(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).filter(|w| w.chars().count() >= 3 && !STOP_WORDS.contains(&w.as_str())).collect()
}
/// Per cell and cited `capture:` reference: how the reference resolved (`selector` or `@N`, and the part of the node a selector matched),
/// the node it landed on, and whether that node's words (text, label, test id, id, class, role, tag) overlap the words of the cell's note,
/// so a juror who cited the wrong node by index is told. `subject` is `overlap` (with the words), `no_overlap` or `no_note`.
pub fn capture_refs_report(cells: &[Cell], root: Option<&Path>) -> Vec<Value> {
    let mut docs: BTreeMap<String, Option<Vec<Value>>> = BTreeMap::new();
    let mut out = vec![];
    for cell in cells {
        for r in cell.refs.iter().filter(|r| r.text.starts_with("capture:")) {
            let spec = r.text.trim_start_matches("capture:");
            let (file, sel) = spec.split_once('#').unwrap_or((spec, ""));
            let nodes = docs.entry(file.to_string()).or_insert_with(|| {
                let b = read_capped(&root?.join(file)).ok()?;
                serde_json::from_slice::<Value>(&b).ok()?["nodes"].as_array().cloned()
            });
            let mut row = json!({ "item": cell.item, "dimension": cell.dimension, "ref": r.text, "state": r.state, "resolved_by": r.resolved_by });
            if let Some(Ok((node, via))) = nodes.as_ref().map(|n| select_node_how(n, sel)) {
                row["matched"] = json!(via);
                row["node"] = json!({ "i": node["i"], "tag": node["tag"], "role": node["role"], "name": node["name"], "testid": node["testid"], "id": node["id"], "class": node["class"] });
                let hay: BTreeSet<String> = ["name", "label", "testid", "id", "class", "role", "tag"].iter().filter_map(|k| node[*k].as_str()).flat_map(words_of).collect();
                let note = words_of(&cell.note);
                row["subject"] = if note.is_empty() {
                    json!({ "match": "no_note" })
                } else {
                    let both: Vec<&String> = note.intersection(&hay).collect();
                    if both.is_empty() { json!({ "match": "no_overlap" }) } else { json!({ "match": "overlap", "words": both }) }
                };
            }
            out.push(row);
        }
    }
    out
}
/// The `sha` of a run scored from capture files (`captures:<hex>`): the sha256 of the (file, file sha256) pairs it cites, sorted, so the
/// same captures give the same value and a changed capture gives another.
pub const CAPTURE_SHA_PREFIX: &str = "captures:";
pub fn capture_sha(cells: &[Cell], findings: &[rv::Finding]) -> String {
    let mut pairs: BTreeSet<String> = BTreeSet::new();
    let refs = cells.iter().flat_map(|c| c.refs.iter()).chain(findings.iter().flat_map(|f| f.refs.iter()));
    // the files a run outside any clone stands on: capture copies, `file:` paths and evidence blobs
    for r in refs.filter(|r| r.is_resolved() && ["capture:", "file:", "evidence:"].iter().any(|k| r.text.starts_with(k))) {
        pairs.insert(format!("{} {}", r.path.as_deref().unwrap_or(""), r.blob.as_deref().unwrap_or("")));
    }
    if pairs.is_empty() {
        return format!("{CAPTURE_SHA_PREFIX}none");
    }
    format!("{CAPTURE_SHA_PREFIX}{}", &sha256_hex(pairs.into_iter().collect::<Vec<_>>().join("\n").as_bytes())[..40])
}
pub struct Extra<'a> {
    pub ui_root: Option<PathBuf>,
    /// the folder holding `ui/<product>/design/*.json` that `capture:` references are read from
    pub captures: Option<PathBuf>,
    pub attach_dir: Option<PathBuf>,
    /// the evidence store (`<reviews>/evidence`) that `evidence:<sha256>` references are read from
    pub evidence_dir: Option<PathBuf>,
    pub store: Option<&'a Store>,
    pub repo: Option<comparegraph_core::domain::RepoId>,
}

fn ok_ref(spec: &RefSpec, by: &str) -> RefRes {
    RefRes {
        text: spec.text(),
        state: "resolved".into(),
        resolved_by: Some(by.into()),
        path: None,
        line_start: None,
        line_end: None,
        blob: None,
        span_sha256: None,
        reason: None,
        candidates: vec![],
    }
}

/// Resolve a reference of any kind at the run's commit. `test:` finds the name in the file (never runs it), `commit:` an object in the
/// clone, `ui:` and `blob:` files under the ui root, `attach:` a file beside the run (its sha256 kept), `screen:` a screen node of a build at that commit.
pub fn resolve_any(
    spec: &RefSpec,
    t: &mut Tree,
    bases: &[String],
    aliases: &BTreeMap<String, String>,
    x: &Extra,
) -> RefRes {
    let mut r = ok_ref(spec, "exact");
    match spec.kind.as_str() {
        "path" => return resolve_ref(spec, t, bases, aliases),
        "test" => {
            let (p, n) = spec.name.split_once("::").unwrap_or((&spec.name, ""));
            let ps = RefSpec {
                kind: "path".into(),
                name: p.into(),
                lines: None,
            };
            let mut r = resolve_ref(&ps, t, bases, aliases);
            r.text = spec.text();
            if r.is_resolved()
                && !r
                    .path
                    .clone()
                    .and_then(|f| t.text(&f))
                    .is_some_and(|s| s.contains(n))
            {
                r.state = "unresolved".into();
                r.resolved_by = None;
                r.reason = Some("name_not_in_file".into());
            }
            return r;
        }
        "commit" => {
            let full = comparegraph_core::git::git(
                &t.clone,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{}^{{commit}}", spec.name),
                ],
            );
            match full {
                Some(f) => r.blob = Some(f),
                None => return unresolved(spec, "no_such_commit", vec![]),
            }
        }
        "ui" | "blob" => {
            let Some(root) = &x.ui_root else {
                return unresolved(spec, "no_ui_root", vec![]);
            };
            let rel = if spec.kind == "ui" {
                format!("ui/{}.json", spec.name)
            } else {
                format!("ui/blobs/{}.png", spec.name)
            };
            match std::fs::read(root.join(&rel)) {
                Ok(b) => {
                    r.path = Some(rel);
                    r.span_sha256 = Some(sha256_hex(&b));
                }
                Err(_) => return unresolved(spec, "no_such_file", vec![]),
            }
        }
        "capture" => {
            let Some(root) = x.captures.as_ref().or(x.ui_root.as_ref()) else {
                return unresolved(spec, "no_captures_dir", vec![]);
            };
            let (file, sel) = spec.name.split_once('#').unwrap_or((&spec.name, ""));
            let Ok(bytes) = read_capped(&root.join(file)) else {
                return unresolved(spec, "no_such_file", vec![]);
            };
            let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
                return unresolved(spec, "not_json", vec![]);
            };
            if doc["schema"] != "ui-design/1" {
                return unresolved(spec, "not_a_design_copy", vec![]);
            }
            let nodes = doc["nodes"].as_array().cloned().unwrap_or_default();
            match select_node_how(&nodes, sel) {
                Ok((node, via)) => {
                    r.resolved_by = Some(if via == "@N" { "@N" } else { "selector" }.into());
                    // the file's sha256 pins which capture, the node's pins what the juror pointed at
                    r.path = Some(file.to_string());
                    r.blob = Some(sha256_hex(&bytes));
                    r.span_sha256 = Some(sha256_hex(&serde_json::to_vec(node).unwrap_or_default()));
                }
                Err(c) if c.is_empty() => return unresolved(spec, "no_such_selector", vec![]),
                Err(c) => return unresolved(spec, "ambiguous_selector", c),
            }
        }
        "attach" => {
            let Some(dir) = &x.attach_dir else {
                return unresolved(spec, "no_attach_dir", vec![]);
            };
            match std::fs::read(dir.join(&spec.name)) {
                Ok(b) => {
                    r.path = Some(spec.name.clone());
                    r.span_sha256 = Some(sha256_hex(&b));
                }
                Err(_) => return unresolved(spec, "no_such_file", vec![]),
            }
        }
        "screen" => {
            let (Some(store), Some(repo)) = (x.store, x.repo) else {
                return unresolved(spec, "no_build", vec![]);
            };
            let runs = store.done_runs_at_commit(repo, &t.sha).unwrap_or_default();
            if runs.is_empty() {
                return unresolved(spec, "no_build_at_commit", vec![]);
            }
            let hit = runs.iter().filter_map(|u| u.id).find_map(|id| {
                store
                    .nodes_of_run(id)
                    .ok()?
                    .into_iter()
                    .find(|n| n.qualified_name == format!("screen:{}", spec.name))
            });
            match hit {
                Some(n) => {
                    r.path = Some(n.path);
                    r.line_start = Some(n.line_start as usize);
                    r.line_end = Some(n.line_end as usize);
                }
                None => return unresolved(spec, "no_such_screen", vec![]),
            }
        }
        // a public page: recorded as cited, never fetched (the engine makes no network call)
        "url" => r.resolved_by = Some("recorded".into()),
        "file" => {
            let Ok(bytes) = read_capped(Path::new(&spec.name)) else {
                return unresolved(spec, "no_such_file", vec![]);
            };
            r.path = Some(spec.name.clone());
            r.blob = Some(sha256_hex(&bytes));
            if let Some((a, b)) = spec.lines {
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<&str> = text.lines().collect();
                if b > lines.len() {
                    return unresolved(spec, "line_out_of_range", vec![]);
                }
                r.line_start = Some(a);
                r.line_end = Some(b);
                r.span_sha256 = Some(sha256_hex(lines[a - 1..b].join("\n").as_bytes()));
            }
        }
        "evidence" => {
            let Some(dir) = &x.evidence_dir else {
                return unresolved(spec, "no_evidence_dir", vec![]);
            };
            match crate::evidence::blob_path(dir, &spec.name) {
                Some(p) => {
                    r.path = Some(p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().replace('\\', "/"));
                    r.blob = Some(spec.name.clone());
                }
                None => return unresolved(spec, "no_such_blob", vec![]),
            }
        }
        _ => return unresolved(spec, "unknown_kind", vec![]),
    }
    r
}

fn attach_files(
    cells: &[Cell],
    findings: &[rv::Finding],
    dir: Option<&Path>,
) -> Vec<(PathBuf, String)> {
    let Some(dir) = dir else { return vec![] };
    let mut v: Vec<(PathBuf, String)> = cells
        .iter()
        .flat_map(|c| c.refs.iter())
        .chain(findings.iter().flat_map(|f| f.refs.iter()))
        .filter(|r| r.is_resolved() && r.text.starts_with("attach:"))
        .map(|r| {
            (
                dir.join(&r.text["attach:".len()..]),
                r.text["attach:".len()..].to_string(),
            )
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

#[allow(clippy::too_many_arguments)]
fn build_findings(
    r: &Rubric,
    rows: &[rv::FindingRow],
    cells: &[Cell],
    jurors: usize,
    t: &mut Tree,
    bases: &[String],
    aliases: &BTreeMap<String, String>,
    x: &Extra,
) -> Result<Vec<rv::Finding>> {
    if !rows.is_empty() && jurors > 1 {
        return Err(bad(
            "--findings goes with one juror's run; split the scores by juror first",
        ));
    }
    let mut out = vec![];
    for f in rows {
        if r.dimension(&f.dimension).is_none() {
            return Err(bad(format!(
                "findings row {}: unknown dimension `{}`",
                f.line, f.dimension
            )));
        }
        if !cells.iter().any(|c| c.item == f.item) {
            return Err(bad(format!(
                "findings row {}: no item `{}` in this run",
                f.line, f.item
            )));
        }
        let refs = f
            .refs
            .iter()
            .map(|s| resolve_any(s, t, bases, aliases, x))
            .collect();
        out.push(rv::Finding {
            id: f.id.clone(),
            item: f.item.clone(),
            dimension: f.dimension.clone(),
            severity: f.severity.clone(),
            status: f.status.clone(),
            title: f.title.clone(),
            refs,
            commit: f.commit.clone(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// The sidecar `<file>.review.json` (`review-import/1`): run fields kept beside the scores file; a flag beats it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Sidecar {
    schema: String,
    juror: Option<String>,
    model: Option<String>,
    kind: Option<String>,
    round: Option<u32>,
    date: Option<String>,
    sha: Option<String>,
    evidence_base: Option<Vec<String>>,
    aliases: Option<BTreeMap<String, String>>,
    supersedes: Option<String>,
}
fn read_sidecar(file: &Path) -> Result<Option<Sidecar>> {
    let mut p = file.as_os_str().to_owned();
    p.push(".review.json");
    let p = PathBuf::from(p);
    if !p.is_file() {
        return Ok(None);
    }
    let b = read_capped(&p)?;
    let s: Sidecar =
        serde_json::from_slice(&b).map_err(|e| bad(format!("{}: {e}", p.display())))?;
    if s.schema != "review-import/1" {
        return Err(bad(format!(
            "{} must have \"schema\": \"review-import/1\"",
            p.display()
        )));
    }
    Ok(Some(s))
}

/// The effective run fields: a flag, else the sidecar, else the markdown front matter, else the default.
struct Eff {
    juror: String,
    model: String,
    kind: String,
    round: u32,
    date: String,
    sha: Option<String>,
    bases: Vec<String>,
    aliases: BTreeMap<String, String>,
    supersedes: Option<String>,
}
impl Eff {
    fn merge(
        o: &ImportOpts,
        fm: &BTreeMap<String, String>,
        s: Option<&Sidecar>,
        r: &Rubric,
    ) -> Result<Eff> {
        let pick = |flag: Option<&str>, side: Option<&String>, key: &str| -> Option<String> {
            flag.map(String::from)
                .or_else(|| side.cloned())
                .or_else(|| fm.get(key).cloned())
                .filter(|v| !v.is_empty())
        };
        let round = match o.round {
            Some(n) => n,
            None => match s.and_then(|s| s.round) {
                Some(n) => n,
                None => fm
                    .get("round")
                    .map(|v| {
                        v.parse::<u32>()
                            .map_err(|_| bad(format!("front matter round `{v}` is not a number")))
                    })
                    .transpose()?
                    .unwrap_or(1),
            },
        };
        if round == 0 {
            return Err(bad("--round must be 1 or more"));
        }
        let kind =
            pick(o.kind, s.and_then(|s| s.kind.as_ref()), "kind").unwrap_or_else(|| r.kind.clone());
        if !rv::KINDS.contains(&kind.as_str()) {
            return Err(bad(format!(
                "--kind must be one of {}",
                rv::KINDS.join(", ")
            )));
        }
        let date = pick(o.date, s.and_then(|s| s.date.as_ref()), "date")
            .unwrap_or_else(|| now_iso()[..10].to_string());
        if !rv::date_ok(&date) {
            return Err(bad(format!("--date `{date}` must be YYYY-MM-DD")));
        }
        let mut alias_raw: BTreeMap<String, String> =
            s.and_then(|s| s.aliases.clone()).unwrap_or_default();
        for a in o.aliases {
            let (k, v) = a
                .split_once('=')
                .ok_or_else(|| bad(format!("--alias `{a}` must be NAME=repo/relative/path")))?;
            alias_raw.insert(k.trim().to_string(), v.to_string());
        }
        let mut aliases = BTreeMap::new();
        for (k, v) in alias_raw {
            if k.is_empty() || k.contains(char::is_whitespace) {
                return Err(bad(format!("alias name `{k}` must be one word")));
            }
            aliases.insert(k, norm_rel(&v)?);
        }
        let bases_raw: Vec<String> = if o.evidence_base.is_empty() {
            s.and_then(|s| s.evidence_base.clone()).unwrap_or_default()
        } else {
            o.evidence_base.to_vec()
        };
        Ok(Eff {
            juror: pick(o.juror, s.and_then(|s| s.juror.as_ref()), "juror").unwrap_or_else(|| o.by.trim().to_string()),
            model: pick(o.model, s.and_then(|s| s.model.as_ref()), "model").unwrap_or_default(),
            kind,
            round,
            date,
            sha: pick(o.sha, s.and_then(|s| s.sha.as_ref()), "sha"),
            bases: bases_raw
                .iter()
                .map(|b| norm_rel(b))
                .collect::<Result<_>>()?,
            aliases,
            supersedes: pick(
                o.supersedes,
                s.and_then(|s| s.supersedes.as_ref()),
                "supersedes",
            ),
        })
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
    pub round: Option<u32>,
    pub date: Option<&'a str>,
    pub evidence_base: &'a [String],
    pub aliases: &'a [String],
    pub supersedes: Option<&'a str>,
    pub findings: Option<&'a Path>,
    pub ui_root: Option<&'a Path>,
    /// score from capture files alone: no registered repo, no clone, no commit; the evidence is `capture:FILE#selector` under this folder
    pub captures: Option<&'a Path>,
    pub dry_run: bool,
    /// replace personal data in notes, finding titles and the model with hashed placeholders instead of refusing the run
    pub redact: bool,
    /// no registered repo and no captures folder: the evidence is `file:`, `url:` and `evidence:` references only (the run's repo
    /// field is a label, default `files`); no clone, no commit
    pub detached: bool,
    /// a run of the same rubric, repo, date, round and juror already exists with other content: record this one as the next
    /// version (`...-v2`, `-v3`) superseding the latest, instead of refusing
    pub rerun: bool,
    /// the run scores the dimensions its rows name and no others: an applicable dimension it does not list is not a missing cell
    pub only_listed: bool,
}

/// The free-text fields of a run that hold personal data: `(field, classes)`, never the values.
pub fn pii_in(run: &Run) -> Vec<(String, Vec<&'static str>)> {
    let mut fields: Vec<(String, &str)> = vec![("juror".into(), run.juror.as_str()), ("model".into(), run.model.as_str())];
    fields.extend(run.cells.iter().map(|c| (format!("{}/{} note", c.item, c.dimension), c.note.as_str())));
    fields.extend(run.findings.iter().map(|f| (format!("finding {} title", f.id), f.title.as_str())));
    crate::privacy::hits(fields)
}

/// No personal data reaches a run file (privacy.rs): an email, a phone number or a long digit run in a cell's note, a
/// finding's title, the model or the juror refuses the import; with `--redact` the first three become hashed placeholders
/// (the juror never is: it names the run).
fn keep_private(run: &mut Run, red: Option<&mut crate::privacy::Redactor>) -> Result<()> {
    let found = pii_in(run);
    if found.is_empty() {
        return Ok(());
    }
    let juror = found.iter().any(|(f, _)| f == "juror");
    match red {
        Some(r) if !juror => {
            run.model = r.text(&run.model);
            for c in &mut run.cells {
                c.note = r.text(&c.note);
            }
            for f in &mut run.findings {
                f.title = r.text(&f.title);
            }
            Ok(())
        }
        _ => Err(AppError::structured(
            "check_failed",
            crate::privacy::refusal(&format!("run {}", run.id), &found),
            Some(if juror { "name the juror by a handle: the juror is part of the run id" } else { "take it out of the file, or import with --redact (hashed placeholders)" }.into()),
            Some(json!({ "fields": found.iter().map(|(f, c)| json!({ "field": f, "classes": c })).collect::<Vec<_>>() })),
        )),
    }
}

pub fn run_path(dir: &Path, id: &str) -> PathBuf {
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
    only_listed: bool,
    rows: &[&CsvRow],
    t: &mut Tree,
    bases: &[String],
    aliases: &BTreeMap<String, String>,
    x: &Extra,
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
        // the note column, when there is one, is the cell's prose; else the evidence cell is (the older shape)
        let text = if row.note.is_empty() { row.evidence.clone() } else { row.note.clone() };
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
                ("scored", Some(*v), text.clone())
            }
            ScoreText::Na => {
                if applies && text.is_empty() {
                    return Err(bad(format!(
                        "row {}: `na` needs its reason in the note (or evidence) column",
                        row.line
                    )));
                }
                ("na", None, text.clone())
            }
            ScoreText::Blank if applies && row.value.is_some() => ("measured", None, text.clone()),
            ScoreText::Blank if applies => ("missing", None, text.clone()),
            ScoreText::Blank => (
                "na",
                None,
                if text.is_empty() {
                    "the dimension does not apply to this item".to_string()
                } else {
                    text.clone()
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
            .map(|s| resolve_any(s, t, bases, aliases, x))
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
            value: row.value.clone(),
        });
    }
    // an applicable dimension the juror did not list is a missing cell: the run is incomplete, never silently short
    let items: BTreeSet<&str> = rows.iter().map(|x| x.item.as_str()).collect();
    let listed: BTreeSet<&str> = rows.iter().map(|x| x.dimension.as_str()).collect();
    for item in items {
        for d in r.dimensions.iter().filter(|d| !only_listed || listed.contains(d.id.as_str())) {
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
                    value: None,
                });
            }
        }
    }
    cells.sort_by(|a, b| (&a.item, &a.dimension).cmp(&(&b.item, &b.dimension)));
    Ok(cells)
}

pub fn refs_json(c: &rv::Counts) -> Value {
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
    attach: Vec<(PathBuf, String)>,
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
    let dir = folder(root, reviews_root);
    let (rubric, rubric_sha) = load_rubric(&dir, o.rubric)?;
    let bytes = read_capped(o.file)?;
    let text = text_of(&bytes, o.file)?;
    let is_md = o
        .file
        .extension()
        .is_some_and(|e| e == "md" || e == "markdown");
    let (fm, csv_text) = if is_md {
        rv::parse_markdown(&text).map_err(|e| bad(format!("{}: {e}", o.file.display())))?
    } else {
        (BTreeMap::new(), text.clone())
    };
    let side = read_sidecar(o.file)?;
    let eff = Eff::merge(o, &fm, side.as_ref(), &rubric)?;
    let rows = rv::parse_csv(&csv_text, &rubric.item)
        .map_err(|e| bad(format!("{}: {e}", o.file.display())))?;
    let source = Source {
        file: o
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        sha256: sha256_hex(&bytes),
    };
    let (kind, date, bases, aliases) = (
        eff.kind.clone(),
        eff.date.clone(),
        eff.bases.clone(),
        eff.aliases.clone(),
    );
    if !repo_safe(o.repo) {
        return Err(bad(format!("repo name `{}` is not path-safe", o.repo)));
    }
    // planning only reads: a refusal never opens a writer
    // capture mode (--captures): no registered repo and no clone; a store, when there is one, still pins and logs the run
    let detached = o.captures.is_some() || o.detached;
    let (store, repo) = if detached {
        (Store::open_read_only(root).ok(), None)
    } else {
        let store = Store::open_read_only(root)?;
        let repo = store
            .repo_by_name(o.repo)?
            .ok_or_else(|| AppError::NotFound(format!("no repo named {}", o.repo)))?;
        comparegraph_core::fsio::refuse_if_archived(&store, o.repo)?;
        (Some(store), Some(repo))
    };
    let clone: Option<&Path> = repo.as_ref().map(|r| Path::new(&r.path));
    let frows = match o.findings {
        Some(f) => {
            let b = read_capped(f)?;
            rv::parse_findings(&text_of(&b, f)?)
                .map_err(|e| bad(format!("{}: {e}", f.display())))?
        }
        None => vec![],
    };
    // one run per distinct juror
    let mut groups: BTreeMap<String, Vec<&CsvRow>> = BTreeMap::new();
    for row in &rows {
        let j = if row.juror.is_empty() {
            eff.juror.clone()
        } else {
            row.juror.clone()
        };
        if j.trim().is_empty() {
            return Err(bad(format!(
                "row {}: no juror (give --juror, a `juror` column or --by)",
                row.line
            )));
        }
        groups.entry(j).or_default().push(row);
    }
    let mut planned: Vec<Planned> = vec![];
    let mut redactor = o.redact.then(crate::privacy::Redactor::from_env);
    for (juror, grows) in &groups {
        // one commit per run (a capture run has none: it is pinned to the files it cites, below)
        let capture_mode = detached;
        if capture_mode && (eff.sha.is_some() || grows.iter().any(|r| !r.sha.is_empty())) {
            return Err(bad("a run with no repo (--captures, or no --repo) scores files, not a commit: drop --sha and the `sha` column"));
        }
        let mut raw: BTreeSet<String> = grows
            .iter()
            .map(|r| r.sha.clone())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(s) = &eff.sha {
            raw.insert(s.clone());
        }
        let mut full: BTreeSet<String> = BTreeSet::new();
        for s in &raw {
            full.insert(resolve_commit(clone.ok_or_else(|| bad("no clone to resolve a commit in"))?, s)?);
        }
        let mut sha = match full.len() {
            _ if capture_mode => String::new(),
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
        let mut tree = match clone {
            Some(c) if !capture_mode => Tree::open(c, &sha)?,
            _ => Tree::empty(),
        };
        let x = Extra {
            ui_root: o.ui_root.or(o.captures).map(Path::to_path_buf),
            captures: o.captures.map(Path::to_path_buf),
            attach_dir: o.file.parent().map(Path::to_path_buf),
            evidence_dir: Some(dir.join("evidence")),
            store: store.as_ref(),
            repo: repo.as_ref().and_then(|r| r.id),
        };
        let cells = build_cells(&rubric, o.only_listed, grows, &mut tree, &bases, &aliases, &x)?;
        let scope: Vec<String> = if o.only_listed { grows.iter().map(|r| r.dimension.clone()).collect::<BTreeSet<_>>().into_iter().collect() } else { vec![] };
        let findings = build_findings(
            &rubric,
            &frows,
            &cells,
            groups.len(),
            &mut tree,
            &bases,
            &aliases,
            &x,
        )?;
        let attach = attach_files(&cells, &findings, x.attach_dir.as_deref());
        if capture_mode {
            sha = capture_sha(&cells, &findings);
        }
        let mut id = format!(
            "{}/{}/{}-r{}-{}",
            rubric.name,
            o.repo,
            date,
            eff.round,
            rv::slug(juror)
        );
        if rv::slug(juror).is_empty() {
            return Err(bad(format!(
                "juror `{juror}` has no letters or digits to name the run by"
            )));
        }
        if let Some(s) = eff.supersedes.as_deref() {
            let p = run_path(&dir, s);
            if s == id || !p.is_file() || !s.starts_with(&format!("{}/{}/", rubric.name, o.repo)) {
                return Err(bad(format!(
                    "--supersedes `{s}` must name an existing run of {} on {}, other than this one",
                    rubric.name, o.repo
                )));
            }
        }
        let supersedes = eff.supersedes.clone();
        let mut run = Run {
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
            model: eff.model.clone(),
            kind: kind.clone(),
            round: eff.round,
            supersedes: supersedes.clone(),
            source: source.clone(),
            evidence_base: bases.clone(),
            aliases: aliases.clone(),
            cells,
            findings,
            dimensions: scope,
        };
        keep_private(&mut run, redactor.as_mut())?;
        let mut out = format!("{}\n", serde_json::to_string_pretty(&run).unwrap()).into_bytes();
        // --rerun: the same round again is the next version of the run, superseding the latest one; never a rewrite
        if o.rerun && run_path(&dir, &id).is_file() && read_capped(&run_path(&dir, &id))? != out {
            let base = id.clone();
            let mut prev = base.clone();
            for v in 2..1000 {
                let cand = format!("{base}-v{v}");
                run.id = cand.clone();
                run.supersedes = supersedes.clone().or_else(|| Some(prev.clone()));
                out = format!("{}\n", serde_json::to_string_pretty(&run).unwrap()).into_bytes();
                let p = run_path(&dir, &cand);
                if !p.is_file() || read_capped(&p)? == out {
                    break;
                }
                prev = cand;
            }
            id = run.id.clone();
        }
        let path = run_path(&dir, &id);
        let sha256 = sha256_hex(&out);
        let existing = if path.is_file() {
            if read_capped(&path)? != out {
                return Err(AppError::structured(
                    "invalid_arguments",
                    format!("run {id} already exists with different content; a recorded run is never rewritten"),
                    Some(format!("a correction is a new run: import again with --round {} --supersedes {id}, or with --rerun to record it as the next version of this round", eff.round + 1)),
                    Some(json!({ "run": id })),
                ));
            }
            true
        } else {
            false
        };
        planned.push(Planned {
            attach,
            run,
            bytes: out,
            path,
            sha256,
            existing,
        });
    }
    if !o.dry_run && store.is_none() {
        // capture mode with no store: the run files are written and nothing else (no pin, no action-log line)
        for p in planned.iter().filter(|p| !p.existing) {
            comparegraph_core::fsio::write_verified(&p.path, &p.bytes)?;
            for (src, name) in &p.attach {
                let to = dir.join("runs").join(format!("{}.attach", p.run.id)).join(name);
                comparegraph_core::fsio::write_verified(&to, &std::fs::read(src).map_err(|e| AppError::Io(src.clone(), e))?)?;
            }
        }
    } else if !o.dry_run {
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
                comparegraph_core::fsio::write_verified(&p.path, &p.bytes)?;
                for (src, name) in &p.attach {
                    let to = dir.join("runs").join(format!("{}.attach", p.run.id)).join(name);
                    comparegraph_core::fsio::write_verified(&to, &std::fs::read(src).map_err(|e| AppError::Io(src.clone(), e))?)?;
                }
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
                    "cells": c.cells, "scored": c.scored, "measured": c.measured, "na": c.na, "missing": c.missing, "incomplete": c.missing > 0, "refs": refs_json(&c), "unresolved": unres,
                    "capture_refs": capture_refs_report(&p.run.cells, o.captures.or(o.ui_root)) })
        })
        .collect();
    let mut lims = vec![juror_limit()];
    if detached && store.is_none() {
        lims.push(json!({ "code": "no_store", "detail": "scored from capture files without a .comparegraph store: the run files are written, but not pinned in a store and not in the action log; `reviews check --ui-root DIR` still re-reads every cited capture" }));
    }
    let mut answer = json!({
        "dry_run": o.dry_run, "rubric": { "name": rubric.name, "sha256": rubric_sha }, "repo": o.repo, "runs": runs,
        "refs": refs_json(&total), "limitation_items": lims,
    });
    if o.captures.is_some() {
        answer["mode"] = json!("captures");
    } else if o.detached {
        answer["mode"] = json!("files");
    }
    if let Some(r) = &redactor {
        answer["redaction"] = r.report();
    }
    Ok(answer)
}

pub fn resolve_commit(clone: &Path, s: &str) -> Result<String> {
    comparegraph_core::gitref::resolve(clone, s).map_err(|_| {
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

pub struct Loaded {
    pub run: Run,
    pub sha256: String,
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

pub fn list_runs(
    dir: &Path,
    rubric: Option<&str>,
    repo: Option<&str>,
) -> (Vec<Loaded>, Vec<Value>) {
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

pub fn load_by_id(dir: &Path, id: &str) -> Result<Loaded> {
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
pub fn rubric_for(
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

pub fn header(run: &Run) -> Value {
    json!({ "id": run.id, "rubric": run.rubric, "repo": run.repo, "sha": run.sha, "date": run.date, "juror": run.juror, "model": run.model, "kind": run.kind,
            "round": run.round, "supersedes": run.supersedes, "source": run.source, "evidence_base": run.evidence_base, "aliases": run.aliases })
}

pub fn truncated(lims: &mut Vec<Value>, what: &str, n: usize, cap: usize) {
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
#[allow(clippy::too_many_arguments)]
pub fn gap(
    root: &Path,
    reviews_root: Option<&Path>,
    rubric: Option<&str>,
    run: Option<&str>,
    item: Option<&str>,
    limit: Option<usize>,
    gate: Option<&str>,
    baseline: Option<&Path>,
) -> Result<Value> {
    if !matches!(gate, None | Some("advisory") | Some("enforce")) {
        return Err(bad("--gate must be advisory or enforce"));
    }
    if baseline.is_some() && gate.is_none() {
        return Err(bad("--baseline goes with --gate"));
    }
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
    let mut met_uncited = 0usize;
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
        met_uncited += l
            .run
            .cells
            .iter()
            .filter(|c| {
                c.status == "scored"
                    && item.is_none_or(|x| x == c.item)
                    && c.score.is_some_and(|s| s >= rub.target_of(&c.dimension))
                    && c.evidence != "cited"
            })
            .count();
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
            let open: Vec<&rv::Finding> = loaded.iter().filter(|l| l.run.id == g.run).flat_map(|l| l.run.findings.iter()).filter(|f| f.item == g.item && f.dimension == g.dimension && f.status != "fixed").collect();
            let mut v = json!({ "run": g.run, "item": g.item, "dimension": g.dimension, "score": num(g.score), "target": num(g.target), "gap": num_mean(g.gap), "evidence": g.cell.evidence,
                    "refs": g.cell.refs, "note": g.cell.note });
            if !open.is_empty() {
                v["findings"] = json!(open);
            }
            v
        })
        .collect();
    truncated(&mut lims, "below-target cells", n, cap);
    lims.dedup();
    if run_ids.is_empty() {
        lims.push(json!({ "code": "no_runs", "detail": "no review run matched; `reviews import` records one" }));
    }
    let gate_v = match gate {
        Some(mode) => Some(crate::reviews_more::gate(
            mode,
            baseline,
            &rows,
            met_uncited,
        )?),
        None => None,
    };
    let mut out = json!({
        "runs": run_ids,
        "summary": { "runs": run_ids_len(&loaded, rubric), "cells": total.cells, "scored": total.scored, "na": total.na, "missing": total.missing,
                     "below_target": total.below_target, "met": total.met, "incomplete": total.missing > 0, "refs": refs_json(&total) },
        "items": items, "by_item": by_item, "missing": missing, "problems": problems,
        "page": { "next": null, "total": n }, "limitation_items": lims,
    });
    if let Some(g) = gate_v {
        let fail = g["would_fail"] == true && g["mode"] == "enforce";
        out["gate"] = g;
        if fail {
            return Err(AppError::structured(
                "check_failed",
                format!(
                    "the review gate failed: {}",
                    out["gate"]["reason"].as_str().unwrap_or("")
                ),
                Some(
                    "`reviews gap` lists the cells; --gate advisory reports without failing".into(),
                ),
                Some(out),
            ));
        }
    }
    Ok(out)
}

fn run_ids_len(l: &[Loaded], rubric: Option<&str>) -> usize {
    l.iter()
        .filter(|x| rubric.is_none_or(|r| x.run.rubric.name == r))
        .count()
}

/// A mean or gap: whole numbers print as integers, others with up to 4 decimals (no float noise in goldens).
pub fn num_mean(v: f64) -> Value {
    let r = (v * 10_000.0).round() / 10_000.0;
    num(r)
}
