//! Cross-language HTTP route edges. A route registered in a server file (axum `.route("/p", get(h))`, express `app.get('/p', h)`,
//! fastapi `@app.get("/p")`) becomes a `route` node named for its path; a client call that names the path (`fetch('/p')`,
//! `api.get(`/p/${id}`)`, a bare `get<T>('/p')` helper) becomes a `calls_route` edge from the enclosing function (or the file)
//! to that node; a handler named in the registration gets a `routes_to` edge from the route node.
//!
//! Matching is by normalized path only, so every edge is 0.5 (a name match across files, never 1.0): a leading `/api` is
//! dropped on both sides, `:id`, `{id}`, `<id>`, `*rest` and a template `${..}` become `{}`, a query string and a trailing
//! slash go, and a `.nest("/prefix", ..)` literal seen anywhere is tried as a prefix. A route node is one per normalized
//! path, whatever the methods: the method is not compared. Test files neither register nor call.
use super::{is_test_path, resolve, vendor, ParsedFile};
use crate::domain::{content_hash, EdgeKind, Node, NodeKind};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Edge = (EdgeKind, String, String, f64);

pub const ROUTE_CONF: f64 = 0.5;

/// A registered route: normalized path, the first raw spelling, where it was registered, handlers named.
struct Reg {
    norm: String,
    raw: String,
    path: String,
    line: u32,
    lang: String,
    handlers: Vec<String>,
}
struct Call {
    norm: String,
    source_qn: String,
}

pub fn normalize(raw: &str) -> Option<String> {
    let mut s = raw
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if !s.starts_with('/') {
        return None;
    }
    if let Some(r) = s.strip_prefix("/api/") {
        s = format!("/{r}");
    } else if s == "/api" {
        s = "/".into();
    }
    let segs: Vec<String> = s
        .split('/')
        .filter(|x| !x.is_empty())
        .map(|seg| {
            if seg.starts_with(':')
                || seg.starts_with('*')
                || (seg.starts_with('{') && seg.ends_with('}'))
                || (seg.starts_with('<') && seg.ends_with('>'))
                || seg.contains("${")
                || seg == "{}"
            {
                "{}".to_string()
            } else {
                seg.to_string()
            }
        })
        .collect();
    if segs.is_empty() {
        return None; // "/" names nothing
    }
    Some(format!("/{}", segs.join("/")))
}

fn is_js(lang: &str) -> bool {
    matches!(lang, "typescript" | "tsx" | "javascript" | "jsx" | "mjs")
}

/// Index of the `)` closing the `(` at `open`, skipping string literals; None when unbalanced.
pub(super) fn close_paren(text: &str, open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let (mut depth, mut i) = (0i32, open);
    while i < b.len() {
        match b[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) fn line_of(starts: &[usize], off: usize) -> u32 {
    starts.partition_point(|s| *s <= off) as u32
}

pub(super) fn comment_line(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") || t.starts_with('#')
}

/// Registrations in one file.
fn registrations(pf: &ParsedFile, re: &Res, nests: &mut BTreeSet<String>) -> Vec<Reg> {
    let mut out = vec![];
    let text = pf.lines.join("\n");
    let mut starts = vec![0usize];
    for (i, c) in text.char_indices() {
        if c == '\n' {
            starts.push(i + 1);
        }
    }
    let push = |raw: &str, off: usize, handlers: Vec<String>, out: &mut Vec<Reg>| {
        let line = line_of(&starts, off);
        if pf
            .lines
            .get(line as usize - 1)
            .is_some_and(|l| comment_line(l))
        {
            return;
        }
        if let Some(norm) = normalize(raw) {
            out.push(Reg {
                norm,
                raw: raw.to_string(),
                path: pf.rel_path.clone(),
                line,
                lang: pf.language.clone(),
                handlers,
            });
        }
    };
    match pf.language.as_str() {
        "rust" => {
            for m in re.nest.captures_iter(&text) {
                if let Some(p) = normalize(&m[1]) {
                    nests.insert(p);
                }
            }
            for m in re.axum.captures_iter(&text) {
                let whole = m.get(0).unwrap();
                let open = whole.start() + whole.as_str().find('(').unwrap();
                let end = close_paren(&text, open).unwrap_or(text.len().min(whole.end() + 400));
                let body = &text[whole.end().min(end)..end];
                let handlers = re
                    .axum_h
                    .captures_iter(body)
                    .map(|h| h[2].to_string())
                    .collect();
                push(&m[1], whole.start(), handlers, &mut out);
            }
        }
        l if is_js(l) => {
            if text.contains("express") || text.contains("Router(") || text.contains("fastify") {
                for m in re.express.captures_iter(&text) {
                    let handler = m
                        .get(5)
                        .map(|h| vec![h.as_str().to_string()])
                        .unwrap_or_default();
                    push(&m[4], m.get(0).unwrap().start(), handler, &mut out);
                }
            }
        }
        "python" => {
            for (i, l) in pf.lines.iter().enumerate() {
                if let Some(m) = re.fastapi.captures(l) {
                    let handler = pf.lines[i + 1..]
                        .iter()
                        .take(6)
                        .find_map(|n| re.pydef.captures(n).map(|d| d[1].to_string()));
                    let off = starts.get(i).copied().unwrap_or(0);
                    push(&m[2], off, handler.into_iter().collect(), &mut out);
                }
            }
        }
        _ => {}
    }
    out
}

/// A client call: the path literal of a call to a fetch-like name, a template's `${..}` kept for `normalize`.
fn client_paths(text: &str, re: &Res) -> Vec<(usize, String)> {
    let mut out = vec![];
    let b = text.as_bytes();
    for m in re.client_name.find_iter(text) {
        let mut i = m.end();
        let skip_ws = |mut i: usize| {
            while i < b.len() && (b[i] == b' ' || b[i] == b'\t' || b[i] == b'\n' || b[i] == b'\r') {
                i += 1;
            }
            i
        };
        i = skip_ws(i);
        if i < b.len() && b[i] == b'<' {
            // a generic argument list: balanced, `=>` is not a closer
            let mut depth = 0;
            while i < b.len() {
                match b[i] {
                    b'<' => depth += 1,
                    b'>' if i > 0 && b[i - 1] != b'=' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    b'\n' if depth > 0 && i - m.end() > 600 => break,
                    _ => {}
                }
                i += 1;
            }
            i = skip_ws(i);
        }
        if i >= b.len() || b[i] != b'(' {
            continue;
        }
        i = skip_ws(i + 1);
        if i >= b.len() || !matches!(b[i], b'"' | b'\'' | b'`') {
            continue;
        }
        let q = b[i];
        let start = i + 1;
        let mut j = start;
        let mut brace = 0;
        while j < b.len() && (b[j] != q || brace > 0) {
            if b[j] == b'\\' {
                j += 1;
            } else if q == b'`' && b[j] == b'$' && j + 1 < b.len() && b[j + 1] == b'{' {
                brace += 1;
                j += 1;
            } else if brace > 0 && b[j] == b'{' {
                brace += 1;
            } else if brace > 0 && b[j] == b'}' {
                brace -= 1;
            }
            j += 1;
            if b.get(j) == Some(&b'\n') && q != b'`' {
                break;
            }
        }
        if j >= b.len() || b[j] != q {
            continue;
        }
        let lit = &text[start..j];
        // a template's expression becomes `${}`: only its position matters
        let lit = re.interp.replace_all(lit, "$${}").to_string();
        out.push((m.start(), lit));
    }
    out
}

struct Res {
    nest: Regex,
    axum: Regex,
    axum_h: Regex,
    express: Regex,
    fastapi: Regex,
    pydef: Regex,
    client_name: Regex,
    interp: Regex,
}
impl Res {
    fn new() -> Self {
        Res {
            nest: Regex::new(r#"\.nest\(\s*"(/[^"]*)""#).unwrap(),
            axum: Regex::new(r#"\.route(?:_service)?\(\s*"(/[^"]*)"\s*,"#).unwrap(),
            axum_h: Regex::new(r"\b(get|post|put|patch|delete|head|options|any|trace)\(\s*(?:[A-Za-z_]\w*::)*([A-Za-z_]\w*)\s*[,)]").unwrap(),
            express: Regex::new(r#"\b(app|router|server|\w*[Rr]outer)\.(get|post|put|patch|delete|all)\(\s*(['"`])(/[^'"`]*)['"`]\s*,\s*(?:[\w.]+\s*,\s*)*([A-Za-z_]\w*)\s*\)"#).unwrap(),
            fastapi: Regex::new(r#"^\s*@\w+\.(get|post|put|patch|delete)\(\s*["']([^"']+)["']"#).unwrap(),
            pydef: Regex::new(r"^\s*(?:async\s+)?def\s+(\w+)").unwrap(),
            client_name: Regex::new(r"\b(?:fetch|fetchJson|apiFetch|request|get|post|put|patch|del|delete|postRaw|putRaw|patchRaw|getRaw|send)\b").unwrap(),
            interp: Regex::new(r"\$\{[^}]*\}").unwrap(),
        }
    }
}

/// Segment-wise match: equal lengths, a `{}` on either side matches anything. Returns the count of wildcard positions used
/// (fewer is a more specific route).
pub(super) fn matches_path(client: &str, route: &str) -> Option<usize> {
    let (c, r): (Vec<&str>, Vec<&str>) = (client.split('/').collect(), route.split('/').collect());
    if c.len() != r.len() {
        return None;
    }
    let mut wild = 0;
    for (a, b) in c.iter().zip(&r) {
        if a == b {
            continue;
        }
        if *a == "{}" || *b == "{}" {
            wild += 1;
            continue;
        }
        return None;
    }
    Some(wild)
}

/// The nodes (one per distinct normalized path) and edges (`routes_to`, `calls_route`) of every non-test file.
pub fn route_graph(parsed: &[ParsedFile]) -> (Vec<Node>, Vec<Edge>) {
    let re = Res::new();
    let mut nests = BTreeSet::new();
    let mut regs: Vec<Reg> = vec![];
    for pf in parsed.iter().filter(|p| !is_test_path(&p.rel_path)) {
        regs.extend(registrations(pf, &re, &mut nests));
    }
    if regs.is_empty() {
        return (vec![], vec![]);
    }
    // handler name -> function/method qualified names, per language family
    let mut fns: HashMap<(bool, String), Vec<(String, String)>> = HashMap::new();
    let mut spans: HashMap<&str, Vec<(u32, u32, String)>> = HashMap::new();
    for pf in parsed.iter().filter(|p| !is_test_path(&p.rel_path)) {
        let qns = resolve::qualified_names(pf);
        for (s, qn) in pf.symbols.iter().zip(qns) {
            if matches!(
                s.kind,
                vendor::SymbolKind::Function | vendor::SymbolKind::Method
            ) {
                fns.entry((is_js(&pf.language), s.name.clone()))
                    .or_default()
                    .push((pf.rel_path.clone(), qn.clone()));
                spans
                    .entry(pf.rel_path.as_str())
                    .or_default()
                    .push((s.line_start, s.line_end, qn));
            }
        }
    }
    // one node per normalized path, first registration (path order) wins
    regs.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
    let mut edges: Vec<Edge> = vec![];
    let by_path: HashMap<&str, &ParsedFile> =
        parsed.iter().map(|p| (p.rel_path.as_str(), p)).collect();
    for r in &regs {
        let qn = format!("route:{}", r.norm);
        nodes.entry(qn.clone()).or_insert_with(|| {
            let line = by_path
                .get(r.path.as_str())
                .and_then(|p| p.lines.get(r.line as usize - 1))
                .map(String::as_str)
                .unwrap_or("");
            Node {
                id: None,
                kind: NodeKind::Route,
                name: r.raw.clone(),
                qualified_name: qn.clone(),
                path: r.path.clone(),
                line_start: r.line,
                line_end: r.line,
                content_hash: content_hash(&[line]),
                language: r.lang.clone(),
                provider_ref: None,
            }
        });
        for h in &r.handlers {
            let cands = fns
                .get(&(is_js(&r.lang), h.clone()))
                .cloned()
                .unwrap_or_default();
            let same: Vec<&(String, String)> = cands.iter().filter(|c| c.0 == r.path).collect();
            if same.len() == 1 {
                edges.push((EdgeKind::RoutesTo, qn.clone(), same[0].1.clone(), 1.0));
            } else if same.is_empty() && cands.len() == 1 {
                edges.push((
                    EdgeKind::RoutesTo,
                    qn.clone(),
                    cands[0].1.clone(),
                    ROUTE_CONF,
                ));
            }
        }
    }
    let routes: Vec<(String, String)> = nodes
        .keys()
        .map(|q| (q.clone(), q["route:".len()..].to_string()))
        .collect();
    let mut prefixed: Vec<(String, String)> = vec![]; // (route qn, nest + route path)
    for (qn, norm) in &routes {
        for p in &nests {
            prefixed.push((qn.clone(), format!("{p}{norm}")));
        }
    }
    // client calls
    let mut calls: Vec<Call> = vec![];
    for pf in parsed
        .iter()
        .filter(|p| is_js(&p.language) && !is_test_path(&p.rel_path))
    {
        let text = pf.lines.join("\n");
        let mut starts = vec![0usize];
        for (i, c) in text.char_indices() {
            if c == '\n' {
                starts.push(i + 1);
            }
        }
        for (off, lit) in client_paths(&text, &re) {
            let line = line_of(&starts, off);
            if pf
                .lines
                .get(line as usize - 1)
                .is_some_and(|l| comment_line(l))
            {
                continue;
            }
            let Some(norm) = normalize(&lit) else {
                continue;
            };
            let src = spans
                .get(pf.rel_path.as_str())
                .and_then(|v| {
                    v.iter()
                        .filter(|s| s.0 <= line && line <= s.1)
                        .min_by_key(|s| s.1 - s.0)
                })
                .map(|s| s.2.clone())
                .unwrap_or_else(|| pf.rel_path.clone());
            calls.push(Call {
                norm,
                source_qn: src,
            });
        }
    }
    for c in &calls {
        let mut best: Option<usize> = None;
        let mut hit: Vec<&String> = vec![];
        for (qn, rn) in routes.iter().chain(prefixed.iter()) {
            if let Some(w) = matches_path(&c.norm, rn) {
                match best {
                    Some(b) if w > b => {}
                    Some(b) if w == b => hit.push(qn),
                    _ => {
                        best = Some(w);
                        hit.clear();
                        hit.push(qn);
                    }
                }
            }
        }
        hit.sort();
        hit.dedup();
        // a path every route of a wildcard shape could answer is not a link
        if hit.len() > 3 {
            continue;
        }
        for qn in hit {
            edges.push((
                EdgeKind::CallsRoute,
                c.source_qn.clone(),
                qn.clone(),
                ROUTE_CONF,
            ));
        }
    }
    (nodes.into_values().collect(), edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_params_prefix_query_and_slashes() {
        assert_eq!(
            normalize("/api/rooms/:id/runway?x=1").as_deref(),
            Some("/rooms/{}/runway")
        );
        assert_eq!(normalize("/rooms/{room_id}/").as_deref(), Some("/rooms/{}"));
        assert_eq!(
            normalize("/rooms/${}/runway").as_deref(),
            Some("/rooms/{}/runway")
        );
        assert_eq!(normalize("/files/*rest").as_deref(), Some("/files/{}"));
        assert_eq!(normalize("rooms"), None);
        assert_eq!(normalize("/api"), None);
    }

    #[test]
    fn finds_client_paths_through_generics_and_templates() {
        let re = Res::new();
        let src = "const a = get<Room[]>(`/rooms`);\nconst b = get<Runway>(`/rooms/${encodeURIComponent(id)}/runway`);\nfetch(\"/api/x\", { method: \"POST\" });\napi.post<{a: number}>('/y/z', body);\nget(base + '/no');\n";
        let got: Vec<String> = client_paths(src, &re).into_iter().map(|c| c.1).collect();
        assert_eq!(got, vec!["/rooms", "/rooms/${}/runway", "/api/x", "/y/z"]);
    }

    #[test]
    fn wildcard_match_prefers_the_literal_route() {
        assert_eq!(matches_path("/rooms/me", "/rooms/{}"), Some(1));
        assert_eq!(matches_path("/rooms/me", "/rooms/me"), Some(0));
        assert_eq!(matches_path("/rooms/me/x", "/rooms/{}"), None);
    }
}
