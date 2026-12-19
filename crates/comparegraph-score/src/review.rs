//! Scored reviews (CG-REV-1): a juror's scores of items against a rubric, each cell with the evidence it cites. Pure: no I/O.
//! The engine records and checks; it never produces a score (docs/dev/scored-reviews.md). Nothing here reads or writes a claim.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const RUBRIC_SCHEMA: &str = "review-rubric/1";
pub const RUN_SCHEMA: &str = "review-run/1";
/// `mixed`: a category rubric whose items are screens, flows and engine dimensions together (one rubric per category, not per item kind).
pub const KINDS: &[&str] = &["ui", "engine", "flow", "mixed"];

/// A path-safe lowercase token (rubric, dimension and juror slugs).
pub fn token_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// A cell of a pipe table (the line without its outer pipes, split on `|`, trimmed).
fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

// ---------------------------------------------------------------- rubric

#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub id: String,
    pub definition: String,
    pub target_means: String,
    pub target: Option<f64>,
    /// `None` = every item
    pub applies_to: Option<Vec<String>>,
    /// the optional sixth column: how much the dimension counts in a weighted mean (default 1)
    pub weight: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rubric {
    pub name: String,
    pub kind: String,
    /// the noun of what is scored (`screen`, `engine`): the CSV may name its item column by it
    pub item: String,
    pub scale_min: f64,
    pub scale_max: f64,
    pub target: f64,
    pub aggregate_mean: bool,
    pub description: String,
    /// optional front matter `category:`: the overview groups the rubrics of one category (default: the rubric's name)
    pub category: String,
    pub dimensions: Vec<Dimension>,
}

const RUBRIC_COLS: [&str; 5] = ["id", "definition", "target_means", "target", "applies_to"];

fn num(v: &str, what: &str) -> Result<f64, String> {
    v.trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("{what} `{v}` is not a number"))
}

/// Parse a rubric pack: front matter (`rubric`, `kind`, `item`, `scale_min`, `scale_max`, `target`, optional `aggregate: mean`,
/// `description`; any other key is refused) and the first pipe table `id | definition | target_means | target | applies_to`.
/// No target or weight is compiled in: every number comes from this file.
pub fn parse_rubric(text: &str) -> Result<Rubric, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Err("a rubric must start with a `---` front matter".into());
    }
    let mut kv: BTreeMap<String, String> = BTreeMap::new();
    let mut closed = false;
    for l in lines.by_ref() {
        if l.trim() == "---" {
            closed = true;
            break;
        }
        if l.trim().is_empty() {
            continue;
        }
        let (k, v) = l
            .split_once(':')
            .ok_or_else(|| format!("front matter line `{l}` is not `key: value`"))?;
        if kv
            .insert(k.trim().to_string(), v.trim().to_string())
            .is_some()
        {
            return Err(format!("front matter key `{}` is given twice", k.trim()));
        }
    }
    if !closed {
        return Err("front matter is not closed with `---`".into());
    }
    const KNOWN: [&str; 9] = [
        "category",
        "rubric",
        "kind",
        "item",
        "scale_min",
        "scale_max",
        "target",
        "aggregate",
        "description",
    ];
    if let Some(k) = kv.keys().find(|k| !KNOWN.contains(&k.as_str())) {
        return Err(format!(
            "unknown front matter key `{k}` (allowed: {})",
            KNOWN.join(", ")
        ));
    }
    let get = |k: &str| {
        kv.get(k)
            .cloned()
            .ok_or_else(|| format!("front matter needs `{k}:`"))
    };
    let name = get("rubric")?;
    if !token_ok(&name) {
        return Err(format!("`rubric: {name}` must be lowercase [a-z0-9_-]"));
    }
    let kind = get("kind")?;
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!(
            "`kind: {kind}` must be one of {}",
            KINDS.join(", ")
        ));
    }
    let item = get("item")?;
    if !token_ok(&item) {
        return Err(format!("`item: {item}` must be lowercase [a-z0-9_-]"));
    }
    let (scale_min, scale_max, target) = (
        num(&get("scale_min")?, "scale_min")?,
        num(&get("scale_max")?, "scale_max")?,
        num(&get("target")?, "target")?,
    );
    if scale_min >= scale_max {
        return Err("scale_min must be below scale_max".into());
    }
    if !(scale_min..=scale_max).contains(&target) {
        return Err(format!(
            "target {target} is outside the scale {scale_min}..{scale_max}"
        ));
    }
    let aggregate_mean = match kv.get("aggregate").map(String::as_str) {
        None | Some("") => false,
        Some("mean") => true,
        Some(o) => return Err(format!("`aggregate: {o}` is not supported (only `mean`)")),
    };
    let table: Vec<&str> = lines
        .skip_while(|l| !l.trim_start().starts_with('|'))
        .take_while(|l| l.trim_start().starts_with('|'))
        .collect();
    if table.len() < 3 {
        return Err("the rubric has no dimension table".into());
    }
    let head = cells(table[0]);
    let weighted = head.len() == RUBRIC_COLS.len() + 1 && head[RUBRIC_COLS.len()] == "weight";
    if head[..head.len().min(RUBRIC_COLS.len())] != RUBRIC_COLS || !(head.len() == RUBRIC_COLS.len() || weighted) {
        return Err(format!(
            "the dimension table header must be: {} (optionally `| weight`)",
            RUBRIC_COLS.join(" | ")
        ));
    }
    let ncols = head.len();
    let mut dimensions: Vec<Dimension> = vec![];
    for (i, l) in table.iter().skip(2).enumerate() {
        let (n, c) = (i + 1, cells(l));
        if c.len() != ncols {
            return Err(format!(
                "dimension row {n}: expected {} cells, found {}",
                ncols,
                c.len()
            ));
        }
        if !token_ok(&c[0]) {
            return Err(format!(
                "dimension row {n}: id `{}` must be lowercase [a-z0-9_-]",
                c[0]
            ));
        }
        if dimensions.iter().any(|d| d.id == c[0]) {
            return Err(format!("dimension row {n}: id `{}` is listed twice", c[0]));
        }
        if c[1].is_empty() {
            return Err(format!("dimension row {n}: definition is empty"));
        }
        let t = if c[3].is_empty() {
            None
        } else {
            Some(num(&c[3], &format!("dimension row {n}: target"))?)
        };
        if let Some(t) = t {
            if !(scale_min..=scale_max).contains(&t) {
                return Err(format!(
                    "dimension row {n}: target {t} is outside the scale"
                ));
            }
        }
        let applies_to = match c[4].as_str() {
            "" | "*" => None,
            s => {
                let v: Vec<String> = s
                    .split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
                if v.is_empty() {
                    return Err(format!("dimension row {n}: applies_to `{s}` names no item"));
                }
                Some(v)
            }
        };
        let weight = match c.get(5).map(String::as_str) {
            None | Some("") => None,
            Some(w) => {
                let w = num(w, &format!("dimension row {n}: weight"))?;
                if w <= 0.0 {
                    return Err(format!("dimension row {n}: weight {w} must be above 0"));
                }
                Some(w)
            }
        };
        dimensions.push(Dimension {
            id: c[0].clone(),
            definition: c[1].clone(),
            target_means: c[2].clone(),
            target: t,
            applies_to,
            weight,
        });
    }
    Ok(Rubric {
        name,
        kind,
        item,
        scale_min,
        scale_max,
        target,
        aggregate_mean,
        description: kv.get("description").cloned().unwrap_or_default(),
        category: kv.get("category").cloned().filter(|c| !c.is_empty()).unwrap_or_else(|| kv["rubric"].clone()),
        dimensions,
    })
}

impl Rubric {
    pub fn dimension(&self, id: &str) -> Option<&Dimension> {
        self.dimensions.iter().find(|d| d.id == id)
    }
    /// Does the dimension apply to the item? (An unknown dimension applies to nothing.)
    pub fn applies(&self, dim: &str, item: &str) -> bool {
        self.dimension(dim).is_some_and(|d| {
            d.applies_to
                .as_ref()
                .is_none_or(|v| v.iter().any(|x| x == item))
        })
    }
    /// The weight of a dimension (1 when the rubric gives none).
    pub fn weight_of(&self, dim: &str) -> f64 {
        self.dimension(dim).and_then(|d| d.weight).unwrap_or(1.0)
    }
    pub fn target_of(&self, dim: &str) -> f64 {
        self.dimension(dim)
            .and_then(|d| d.target)
            .unwrap_or(self.target)
    }
}

// ---------------------------------------------------------------- evidence refs

/// A reference to code: `path` or `path:line[-line]`, as written. Slice 1 knows these two kinds only.
#[derive(Debug, Clone, PartialEq)]
pub struct RefSpec {
    /// path | test | commit | ui | blob | screen | attach | capture| test | commit | ui | blob | screen | attach
    pub kind: String,
    /// the path for `path`; `<path>::<name>` for `test`; the rest of the reference for the other kinds
    pub name: String,
    pub lines: Option<(usize, usize)>,
}
impl RefSpec {
    pub fn text(&self) -> String {
        if self.kind != "path" {
            return match (self.kind.as_str(), self.lines) {
                ("file", Some((a, b))) if a == b => format!("file:{}:{a}", self.name),
                ("file", Some((a, b))) => format!("file:{}:{a}-{b}", self.name),
                _ => format!("{}:{}", self.kind, self.name),
            };
        }
        match self.lines {
            None => self.name.clone(),
            Some((a, b)) if a == b => format!("{}:{a}", self.name),
            Some((a, b)) => format!("{}:{a}-{b}", self.name),
        }
    }
}

/// `url:`, `file:` and `evidence:` cite outside any registered clone: a public page, an absolute file path, a blob of the evidence store.
const LATER_KINDS: [&str; 10] = ["test", "commit", "ui", "blob", "screen", "attach", "capture", "url", "file", "evidence"];
/// Extensions a bare file name must carry to be read as a reference inside prose.
const PROSE_EXT: [&str; 22] = [
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "swift", "sql", "md",
    "json", "toml", "yaml", "yml", "csv", "sh", "css", "html",
];

fn split_lines(tail: &str) -> Option<(usize, usize)> {
    let (a, b) = match tail.split_once('-') {
        Some((a, b)) => (a, b),
        None => (tail, tail),
    };
    let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
    (a >= 1 && b >= a).then_some((a, b))
}

/// Strict: one ref token (the `refs` column). `path` or `path:line[-line]`; anything else is an error naming why.
pub fn parse_ref(tok: &str) -> Result<RefSpec, String> {
    let t = tok.trim();
    if t.is_empty() {
        return Err("empty reference".into());
    }
    if let Some((kind, rest)) = t.split_once(':') {
        if LATER_KINDS.contains(&kind) {
            return parse_kind(kind, rest, t);
        }
    }
    let (name, lines) = match t.rsplit_once(':') {
        Some((n, tail)) if tail.bytes().next().is_some_and(|b| b.is_ascii_digit()) => (
            n,
            Some(split_lines(tail).ok_or_else(|| {
                format!("`{t}`: the line span `{tail}` must be N or N-M with 1 <= N <= M")
            })?),
        ),
        _ => (t, None),
    };
    if name.contains(':') || !safe_path(name) {
        return Err(format!(
            "`{t}`: not a repo-relative path (no spaces, backslashes, `..` or a leading `/`)"
        ));
    }
    Ok(RefSpec {
        kind: "path".into(),
        name: name.to_string(),
        lines,
    })
}

fn safe_path(p: &str) -> bool {
    !(p.is_empty()
        || p.contains(char::is_whitespace)
        || p.contains('\\')
        || p.starts_with('/')
        || p.split('/').any(|c| c == ".." || c.is_empty()))
}

fn hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The kinds beyond a path: `test:<path>::<name>`, `commit:<sha>`, `ui:<product>/<screen>/<state>/<viewport>-<seat>`,
/// `blob:<sha256>`, `screen:<framework>:<name>`, `attach:<file>`, `capture:<file>#<selector>`.
fn parse_kind(kind: &str, rest: &str, t: &str) -> Result<RefSpec, String> {
    if kind == "file" {
        return parse_file_ref(rest, t);
    }
    let ok = match kind {
        "test" => rest.split_once("::").is_some_and(|(p, n)| {
            safe_path(p) && !n.is_empty() && !n.contains(char::is_whitespace)
        }),
        "commit" => hex(rest) && (7..=40).contains(&rest.len()),
        "blob" => hex(rest) && rest.len() == 64,
        "ui" => safe_path(rest) && rest.split('/').count() == 4,
        "screen" => {
            !rest.contains(char::is_whitespace)
                && rest
                    .split_once(':')
                    .is_some_and(|(f, n)| !f.is_empty() && !n.is_empty())
        }
        "attach" => safe_path(rest),
        // a public page, recorded as cited and never fetched (the engine is offline)
        "url" => (rest.starts_with("https://") || rest.starts_with("http://")) && rest.len() > 8 && !rest.contains(char::is_whitespace) && !rest.contains(';'),
        // a blob of the evidence store (`reviews/evidence/blobs`), by its sha256
        "evidence" => hex(rest) && rest.len() == 64,
        // a design copy of a capture folder and a selector inside it: `capture:ui/mk/design/question-390x844-ref.json#button#buy`
        "capture" => rest.split_once('#').is_some_and(|(f, sel)| {
            safe_path(f) && f.ends_with(".json") && !sel.is_empty() && !sel.contains(char::is_whitespace) && !sel.contains(';')
        }),
        _ => false,
    };
    if !ok {
        return Err(format!("`{t}`: not a valid `{kind}:` reference"));
    }
    Ok(RefSpec {
        kind: kind.into(),
        name: rest.to_string(),
        lines: None,
    })
}

/// `file:<absolute path>[:line[-line]]`: a file outside any registered clone (`/data/studies/comparison.md:12`, a drive path on Windows).
/// Forward slashes only, no `..`; spaces are allowed (the refs column is `;`-separated).
fn parse_file_ref(rest: &str, t: &str) -> Result<RefSpec, String> {
    let (name, lines) = match rest.rsplit_once(':') {
        Some((n, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit() || b == b'-') && n.len() > 2 => (
            n,
            Some(split_lines(tail).ok_or_else(|| format!("`{t}`: the line span `{tail}` must be N or N-M with 1 <= N <= M"))?),
        ),
        _ => (rest, None),
    };
    let b = name.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
    let abs = drive || name.starts_with('/');
    if !abs || name.contains('\\') || name.contains(';') || name.split('/').any(|c| c == "..") || name.ends_with('/') {
        return Err(format!("`{t}`: a `file:` reference is an absolute path with forward slashes (`/data/file.md:12`), no `..`"));
    }
    Ok(RefSpec { kind: "file".into(), name: name.to_string(), lines })
}

/// Lenient: the references a juror's prose names. A word is a reference when it is `name[:line[-line]]` and `name` has a known
/// source extension, or is a key of `known` (an alias) followed by a line. Everything else stays in the note. Order kept, deduped.
pub fn extract_refs(text: &str, known: &BTreeSet<String>) -> Vec<RefSpec> {
    let mut out: Vec<RefSpec> = vec![];
    // a `kind:` token (`capture:FILE#selector`, `ui:...`, `blob:...`) runs to the next space or `;`: a selector may hold commas and brackets
    for tok in text.split(|c: char| c.is_whitespace() || c == ';') {
        let tok = tok.trim_start_matches(['(', '[', '"', '\'', '`']).trim_end_matches(['.', ',', ')', '"', '\'', '`']);
        if let Some((kind, _)) = tok.split_once(':') {
            if LATER_KINDS.contains(&kind) {
                if let Ok(s) = parse_ref(tok) {
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
    }
    for raw in text.split(|c: char| c.is_whitespace() || ",;()[]{}\"'`<>".contains(c)) {
        let w = raw
            .trim_end_matches(['.', ':', '!', '?'])
            .trim_start_matches(['.', ':']);
        if w.is_empty() || w.contains("://") {
            continue;
        }
        let (name, lines) = match w.rsplit_once(':') {
            Some((n, tail)) if tail.bytes().next().is_some_and(|b| b.is_ascii_digit()) => {
                match split_lines(tail) {
                    Some(l) => (n, Some(l)),
                    None => continue,
                }
            }
            _ => (w, None),
        };
        let ext_ok = name
            .rsplit_once('.')
            .is_some_and(|(stem, e)| !stem.is_empty() && PROSE_EXT.contains(&e));
        let alias_ok = lines.is_some() && known.contains(name);
        // a bare file name with no line stays in the note: only `path:line`, an alias with a line, or a path with a folder is a reference
        if !((ext_ok && (lines.is_some() || name.contains('/'))) || alias_ok) {
            continue;
        }
        let Ok(s) = parse_ref(&match lines {
            Some((a, b)) => format!("{name}:{a}-{b}"),
            None => name.to_string(),
        }) else {
            continue;
        };
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

// ---------------------------------------------------------------- run

fn ser_score<S: serde::Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(x) if x.fract() == 0.0 && x.abs() < 1e15 => s.serialize_i64(*x as i64),
        Some(x) => s.serialize_f64(*x),
        None => s.serialize_none(),
    }
}

/// How one reference came out at the run's commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefRes {
    #[serde(rename = "ref")]
    pub text: String,
    pub state: String, // resolved | unresolved
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>, // exact | evidence_base | alias | unique_basename
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_start: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_end: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>, // no_such_file | ambiguous_basename | line_out_of_range | alias_target_missing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
}
impl RefRes {
    pub fn is_resolved(&self) -> bool {
        self.state == "resolved"
    }
    pub fn is_ambiguous(&self) -> bool {
        self.reason.as_deref() == Some("ambiguous_basename")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub item: String,
    pub dimension: String,
    pub status: String, // scored | na | missing
    #[serde(serialize_with = "ser_score")]
    pub score: Option<f64>,
    pub note: String,
    pub evidence: String, // cited | uncited | unresolved
    pub refs: Vec<RefRes>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub feature: String,
    /// what was measured (a number, a list, an object), kept beside the score or instead of it: status `measured` is a value with no score
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub name: String,
    pub sha256: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema: String,
    pub id: String,
    pub rubric: Pin,
    pub repo: String,
    pub sha: String,
    pub date: String,
    pub juror: String,
    pub model: String,
    pub kind: String,
    pub round: u32,
    pub supersedes: Option<String>,
    pub source: Source,
    pub evidence_base: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub cells: Vec<Cell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    /// the dimensions this run scores (`--only-listed`, and every check run): a category rubric holds judgement and measured
    /// dimensions of several studies, and a run that scores some of them is complete for those; empty = every applicable one
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<String>,
}

/// The evidence state of a cell from its references.
pub fn evidence_state(refs: &[RefRes]) -> &'static str {
    if refs.is_empty() {
        "uncited"
    } else if refs.iter().any(RefRes::is_resolved) {
        "cited"
    } else {
        "unresolved"
    }
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('-').to_string()
}

/// `YYYY-MM-DD` with a plausible month and day.
pub fn date_ok(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && matches!(d[5..7].parse::<u32>(), Ok(1..=12))
        && matches!(d[8..10].parse::<u32>(), Ok(1..=31))
}

// ---------------------------------------------------------------- csv

#[derive(Debug, Clone, PartialEq)]
pub enum ScoreText {
    Blank,
    Na,
    Value(f64),
}

#[derive(Debug, Clone)]
pub struct CsvRow {
    pub line: usize,
    pub item: String,
    pub dimension: String,
    pub score: ScoreText,
    pub evidence: String,
    /// the juror's prose for the cell; when given it is the cell's note and `evidence` is where the citations are
    pub note: String,
    pub sha: String,
    pub juror: String,
    pub refs: Vec<RefSpec>,
    pub feature: String,
    /// the measured value (JSON when it parses as JSON, else the text); with a blank score the cell is `measured`, not scored
    pub value: Option<serde_json::Value>,
}

const CSV_OPTIONAL: [&str; 7] = ["evidence", "note", "sha", "juror", "refs", "feature", "value"];

/// Parse a scores CSV: required `dimension`, `score` and an item column (`item`, or the rubric's item noun); optional
/// `evidence` (prose; a `capture:FILE#selector` or other `kind:` token in it is a citation), `note` (the cell's prose, kept as its note), `sha`, `juror`, `refs` (strict, `;`-separated), `feature`. One record per line: a quoted newline is refused with
/// its row. Row numbers in errors are file lines.
pub fn parse_csv(text: &str, item_noun: &str) -> Result<Vec<CsvRow>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let (_, head) = lines.next().ok_or("the CSV is empty")?;
    let cols = comparegraph_core::domain::csv::csv_fields(head).map_err(|e| format!("row 1: {e}"))?;
    let cols: Vec<String> = cols.iter().map(|c| c.trim().to_string()).collect();
    for (i, c) in cols.iter().enumerate() {
        if cols[..i].contains(c) {
            return Err(format!("the CSV header names `{c}` twice"));
        }
        if !(c == "item"
            || c == item_noun
            || c == "dimension"
            || c == "score"
            || CSV_OPTIONAL.contains(&c.as_str()))
        {
            return Err(format!(
                "unknown CSV column `{c}` (allowed: item or {item_noun}, dimension, score, {})",
                CSV_OPTIONAL.join(", ")
            ));
        }
    }
    let idx = |n: &str| cols.iter().position(|c| c == n);
    let item_col = match (idx("item"), idx(item_noun)) {
        (Some(_), Some(_)) if item_noun != "item" => {
            return Err(format!(
                "the CSV has both `item` and `{item_noun}` columns; keep one"
            ))
        }
        (Some(i), _) | (None, Some(i)) => i,
        _ => return Err(format!("the CSV needs an `item` or `{item_noun}` column")),
    };
    let dim_col = idx("dimension").ok_or("the CSV needs a `dimension` column")?;
    let score_col = idx("score").ok_or("the CSV needs a `score` column")?;
    let mut rows = vec![];
    for (i, l) in lines {
        let n = i + 1;
        let f = comparegraph_core::domain::csv::csv_fields(l).map_err(|e| {
            format!("row {n}: {e} (a quoted newline is not read: keep each record on one line)")
        })?;
        if f.len() != cols.len() {
            return Err(format!(
                "row {n}: expected {} fields, found {}",
                cols.len(),
                f.len()
            ));
        }
        let get = |name: &str| {
            idx(name)
                .map(|c| f[c].trim().to_string())
                .unwrap_or_default()
        };
        let st = f[score_col].trim();
        let score = if st.is_empty() {
            ScoreText::Blank
        } else if st.eq_ignore_ascii_case("na") || st.eq_ignore_ascii_case("n/a") {
            ScoreText::Na
        } else {
            ScoreText::Value(
                st.parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| {
                        format!("row {n}: score `{st}` is not a number, `na` or blank")
                    })?,
            )
        };
        let item = f[item_col].trim().to_string();
        let dimension = f[dim_col].trim().to_string();
        if item.is_empty() || dimension.is_empty() {
            return Err(format!("row {n}: item and dimension must not be empty"));
        }
        let mut refs = vec![];
        for t in get("refs")
            .split(';')
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            refs.push(parse_ref(t).map_err(|e| format!("row {n}: {e}"))?);
        }
        rows.push(CsvRow {
            line: n,
            item,
            dimension,
            score,
            evidence: get("evidence"),
            note: get("note"),
            sha: get("sha"),
            juror: get("juror"),
            refs,
            feature: get("feature"),
            value: {
                let v = get("value");
                (!v.is_empty()).then(|| serde_json::from_str(&v).unwrap_or(serde_json::Value::String(v)))
            },
        });
    }
    if rows.is_empty() {
        return Err("the CSV has a header and no rows".into());
    }
    Ok(rows)
}

// ---------------------------------------------------------------- gap maths

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counts {
    pub cells: usize,
    pub scored: usize,
    pub na: usize,
    pub missing: usize,
    /// cells with a measured value and no score
    pub measured: usize,
    pub below_target: usize,
    pub met: usize,
    pub refs_total: usize,
    pub refs_resolved: usize,
    pub refs_unresolved: usize,
    pub refs_ambiguous: usize,
}

impl Counts {
    pub fn add(&mut self, o: &Counts) {
        self.cells += o.cells;
        self.scored += o.scored;
        self.na += o.na;
        self.missing += o.missing;
        self.measured += o.measured;
        self.below_target += o.below_target;
        self.met += o.met;
        self.refs_total += o.refs_total;
        self.refs_resolved += o.refs_resolved;
        self.refs_unresolved += o.refs_unresolved;
        self.refs_ambiguous += o.refs_ambiguous;
    }
}

/// Counts of one run; `below_target`/`met` need the rubric (without it they stay 0).
pub fn counts(run: &Run, rubric: Option<&Rubric>) -> Counts {
    let mut c = Counts {
        cells: run.cells.len(),
        ..Default::default()
    };
    for cell in &run.cells {
        match cell.status.as_str() {
            "scored" => {
                c.scored += 1;
                if let (Some(r), Some(s)) = (rubric, cell.score) {
                    if s < r.target_of(&cell.dimension) {
                        c.below_target += 1;
                    } else {
                        c.met += 1;
                    }
                }
            }
            "na" => c.na += 1,
            "measured" => c.measured += 1,
            _ => c.missing += 1,
        }
        for r in &cell.refs {
            c.refs_total += 1;
            if r.is_resolved() {
                c.refs_resolved += 1;
            } else if r.is_ambiguous() {
                c.refs_ambiguous += 1;
            } else {
                c.refs_unresolved += 1;
            }
        }
    }
    c
}

#[derive(Debug, Clone, PartialEq)]
pub struct GapRow {
    pub run: String,
    pub item: String,
    pub dimension: String,
    pub score: f64,
    pub target: f64,
    pub gap: f64,
    pub cell: Cell,
}

/// The scored cells below their target, largest gap first, then item, then dimension.
pub fn gap_rows(rubric: &Rubric, run: &Run, item: Option<&str>) -> Vec<GapRow> {
    let mut v: Vec<GapRow> = run
        .cells
        .iter()
        .filter(|c| c.status == "scored" && item.is_none_or(|i| i == c.item))
        .filter_map(|c| {
            let (s, t) = (c.score?, rubric.target_of(&c.dimension));
            (s < t).then(|| GapRow {
                run: run.id.clone(),
                item: c.item.clone(),
                dimension: c.dimension.clone(),
                score: s,
                target: t,
                gap: t - s,
                cell: c.clone(),
            })
        })
        .collect();
    sort_gaps(&mut v);
    v
}

pub fn sort_gaps(v: &mut [GapRow]) {
    v.sort_by(|a, b| {
        b.gap
            .total_cmp(&a.gap)
            .then_with(|| a.item.cmp(&b.item))
            .then_with(|| a.dimension.cmp(&b.dimension))
            .then_with(|| a.run.cmp(&b.run))
    });
}

/// Mean of the scored cells of an item (`aggregate: mean` rubrics only); `None` when nothing is scored.
pub fn item_mean(run: &Run, item: &str) -> Option<f64> {
    let s: Vec<f64> = run
        .cells
        .iter()
        .filter(|c| c.item == item && c.status == "scored")
        .filter_map(|c| c.score)
        .collect();
    (!s.is_empty()).then(|| s.iter().sum::<f64>() / s.len() as f64)
}

// ---------------------------------------------------------------- findings and markdown

/// A finding the juror raised: stable id across rounds, its status in this run (the trail is the run sequence).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub id: String,
    pub item: String,
    pub dimension: String,
    pub severity: String,
    pub status: String, // open | fixed | partly | not
    pub title: String,
    pub refs: Vec<RefRes>,
    pub commit: String,
}

pub const FINDING_STATUS: [&str; 4] = ["open", "fixed", "partly", "not"];

#[derive(Debug, Clone)]
pub struct FindingRow {
    pub line: usize,
    pub id: String,
    pub item: String,
    pub dimension: String,
    pub severity: String,
    pub status: String,
    pub title: String,
    pub refs: Vec<RefSpec>,
    pub commit: String,
}

/// `findings.csv`: required `id,item,dimension,severity,status,title`; optional `refs` (strict, `;`-separated) and `commit`.
pub fn parse_findings(text: &str) -> Result<Vec<FindingRow>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let (_, head) = lines.next().ok_or("the findings CSV is empty")?;
    let cols: Vec<String> = comparegraph_core::domain::csv::csv_fields(head)
        .map_err(|e| format!("row 1: {e}"))?
        .iter()
        .map(|c| c.trim().to_string())
        .collect();
    for c in ["id", "item", "dimension", "severity", "status", "title"] {
        if !cols.iter().any(|x| x == c) {
            return Err(format!("the findings CSV needs a `{c}` column"));
        }
    }
    if let Some(c) = cols.iter().find(|c| {
        ![
            "id",
            "item",
            "dimension",
            "severity",
            "status",
            "title",
            "refs",
            "commit",
        ]
        .contains(&c.as_str())
    }) {
        return Err(format!("unknown findings column `{c}`"));
    }
    let idx = |n: &str| cols.iter().position(|c| c == n);
    let mut rows: Vec<FindingRow> = vec![];
    for (i, l) in lines {
        let n = i + 1;
        let f = comparegraph_core::domain::csv::csv_fields(l).map_err(|e| format!("row {n}: {e}"))?;
        if f.len() != cols.len() {
            return Err(format!(
                "row {n}: expected {} fields, found {}",
                cols.len(),
                f.len()
            ));
        }
        let get = |name: &str| {
            idx(name)
                .map(|c| f[c].trim().to_string())
                .unwrap_or_default()
        };
        let status = get("status");
        if !FINDING_STATUS.contains(&status.as_str()) {
            return Err(format!(
                "row {n}: status `{status}` must be one of {}",
                FINDING_STATUS.join(", ")
            ));
        }
        let id = get("id");
        if !token_ok(&id.to_lowercase()) {
            return Err(format!(
                "row {n}: finding id `{id}` must be letters, digits, `-` or `_`"
            ));
        }
        if rows.iter().any(|r| r.id == id) {
            return Err(format!("row {n}: finding `{id}` is listed twice"));
        }
        let (item, dimension, severity, title) =
            (get("item"), get("dimension"), get("severity"), get("title"));
        if item.is_empty() || dimension.is_empty() || severity.is_empty() || title.is_empty() {
            return Err(format!(
                "row {n}: item, dimension, severity and title must not be empty"
            ));
        }
        let mut refs = vec![];
        for t in get("refs")
            .split(';')
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            refs.push(parse_ref(t).map_err(|e| format!("row {n}: {e}"))?);
        }
        rows.push(FindingRow {
            line: n,
            id,
            item,
            dimension,
            severity,
            status,
            title,
            refs,
            commit: get("commit"),
        });
    }
    if rows.is_empty() {
        return Err("the findings CSV has a header and no rows".into());
    }
    Ok(rows)
}

/// A markdown review: front matter (`juror, model, kind, round, date, sha, supersedes`) and the first pipe table, whose header
/// names the item column (`item` or the rubric's noun), `dimension`, `score` and optionally `evidence`, `refs`, `feature`. Returns
/// the front matter and the table as CSV text, so one reader serves both.
pub fn parse_markdown(text: &str) -> Result<(BTreeMap<String, String>, String), String> {
    let mut lines = text.lines();
    let mut fm = BTreeMap::new();
    if lines.next().map(str::trim) == Some("---") {
        let mut closed = false;
        for l in lines.by_ref() {
            if l.trim() == "---" {
                closed = true;
                break;
            }
            if let Some((k, v)) = l.split_once(':') {
                if ![
                    "juror",
                    "model",
                    "kind",
                    "round",
                    "date",
                    "sha",
                    "supersedes",
                ]
                .contains(&k.trim())
                {
                    return Err(format!("unknown front matter key `{}`", k.trim()));
                }
                fm.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        if !closed {
            return Err("front matter is not closed with `---`".into());
        }
    } else {
        lines = text.lines();
    }
    let table: Vec<&str> = lines
        .skip_while(|l| !l.trim_start().starts_with('|'))
        .take_while(|l| l.trim_start().starts_with('|'))
        .collect();
    if table.len() < 3 {
        return Err("the markdown has no score table".into());
    }
    let q = |c: &str| format!("\"{}\"", c.replace('"', "\"\""));
    let mut csv = String::new();
    for (i, l) in table.iter().enumerate() {
        if i == 1 {
            continue;
        }
        csv.push_str(&cells(l).iter().map(|c| q(c)).collect::<Vec<_>>().join(","));
        csv.push('\n');
    }
    Ok((fm, csv))
}
