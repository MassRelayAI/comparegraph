//! Screens and navigation, read from code. A `screen` node is one destination of an app, named `screen:<framework>:<name>`:
//! expo-router and Next (file-based: the route is the path under `app/` or `pages/`), React Router (`<Route path element>`),
//! React Navigation (`<Stack.Screen name component>`), SwiftUI (a `View` struct that is a link, destination, sheet or tab target,
//! or the screen that holds them) and Jetpack Compose (`composable("route") { Screen() }`). A `navigates_to` edge runs from the
//! screen that holds the link, push, navigate call, tab or destination to the screen it names.
//!
//! Confidence follows `routes.rs`: a path or name literal matched across the repo is 0.5; a SwiftUI type name that resolves to a
//! declaration in the same file is 1.0. A shared view model (a Kotlin class extending `ViewModel`, or named `*ViewModel` under a
//! `commonMain` source set) becomes a `viewmodel:<Name>` class node; a screen whose code names it gets a `renders` edge (0.5).
//! Limits: literals only (a route built from a constant or `Screen.Home.route` binds nothing), no UIKit, no deep links, test files
//! neither declare nor navigate, and a screen's platform is read from its framework (`platform_of`).
use super::routes::{close_paren, comment_line, line_of, matches_path};
use super::{is_test_path, vendor, ParsedFile};
use crate::domain::{content_hash, EdgeKind, Node, NodeKind};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Edge = (EdgeKind, String, String, f64);

pub const SCREEN_CONF: f64 = 0.5;

/// `web`, `ios`, `android` or `rn` (React Native: both phones) for a `screen:<framework>:<name>` qualified name.
pub fn platform_of(qn: &str) -> &'static str {
    match qn.split(':').nth(1).unwrap_or("") {
        "next" | "router" => "web",
        "swiftui" => "ios",
        "compose" => "android",
        _ => "rn",
    }
}

struct Scr {
    fw: &'static str,
    name: String,
    path: String,
    line: u32,
    lang: String,
    func: Option<String>,
    /// normalized route (path-like frameworks and Compose string routes)
    route: Option<String>,
    /// Compose type-safe route type name
    typed: Option<String>,
    /// byte span of the code that belongs to the screen, per file (declaration, and the composable block)
    spans: Vec<(String, usize, usize)>,
}
impl Scr {
    fn qn(&self) -> String {
        format!("screen:{}:{}", self.fw, self.name)
    }
}

fn is_js(l: &str) -> bool {
    matches!(l, "typescript" | "tsx" | "javascript" | "jsx" | "mjs")
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut v = vec![0usize];
    for (i, c) in text.char_indices() {
        if c == '\n' {
            v.push(i + 1);
        }
    }
    v
}

/// Index of the `}` closing the `{` at `open`, skipping string literals and line comments.
fn close_brace(text: &str, open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let (mut depth, mut i) = (0i32, open);
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// A route or path literal as comparable segments: params (`:id`, `[id]`, `{id}`, `$id`, `${x}`) are `{}`, query and trailing
/// slash go, the leading slash is added. The root is `/`.
fn norm_path(raw: &str) -> String {
    let s = raw.split(['?', '#']).next().unwrap_or("");
    let segs: Vec<String> = s
        .split('/')
        .filter(|x| !x.is_empty())
        .map(|g| {
            if g.starts_with(':') || g.starts_with('[') || g.starts_with('{') || g.starts_with('*') || g.contains('$') {
                "{}".to_string()
            } else {
                g.to_string()
            }
        })
        .collect();
    format!("/{}", segs.join("/"))
}

/// The display route of a file-based screen: `[id]` becomes `:id`, groups and `index` go.
fn display_route(segs: &[&str]) -> String {
    let v: Vec<String> = segs
        .iter()
        .filter(|s| !s.is_empty() && !(s.starts_with('(') && s.ends_with(')')) && !s.starts_with('@') && **s != "index")
        .map(|s| {
            if let Some(inner) = s.strip_prefix("[...").and_then(|x| x.strip_suffix(']')) {
                format!(":{inner}*")
            } else if let Some(inner) = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
                format!(":{inner}")
            } else {
                s.to_string()
            }
        })
        .collect();
    format!("/{}", v.join("/"))
}

struct Res {
    swift_struct: Regex,
    swift_link: Regex,
    swift_link_closure: Regex,
    swift_dest: Regex,
    swift_tab: Regex,
    swift_tab_new: Regex,
    kt_composable: Regex,
    kt_typed: Regex,
    kt_navigate: Regex,
    kt_navigate_typed: Regex,
    kt_class: Regex,
    capcall: Regex,
    view_word: Regex,
    vm_word: Regex,
    rr_route: Regex,
    rn_screen: Regex,
    rn_navigate: Regex,
    path_nav: Vec<Regex>,
}
impl Res {
    fn new() -> Self {
        let args = r"(?:[^()]|\([^()]*\))*";
        Res {
            swift_struct: Regex::new(r"(?m)^[ \t]*(?:(?:public|private|fileprivate|internal|final)\s+)*struct\s+(\w+)\s*(?:<[^>{]*>)?\s*:\s*([^{\n]*)\{").unwrap(),
            swift_link: Regex::new(&format!(r"NavigationLink\s*\({args}?\bdestination\s*:\s*([A-Z]\w*)\s*\(")).unwrap(),
            swift_link_closure: Regex::new(r"NavigationLink\s*\{\s*([A-Z]\w*)\s*\(").unwrap(),
            swift_dest: Regex::new(&format!(r"\.(?:navigationDestination|sheet|fullScreenCover|popover)\s*\({args}\)\s*\{{\s*(?:\w+\s+in\s+)?([A-Z]\w*)\s*\(")).unwrap(),
            swift_tab: Regex::new(&format!(r"([A-Z]\w*)\s*\({args}\)\s*\.tabItem")).unwrap(),
            swift_tab_new: Regex::new(&format!(r"\bTab\s*\({args}\)\s*\{{\s*([A-Z]\w*)\s*\(")).unwrap(),
            kt_composable: Regex::new(r#"\bcomposable\s*\(\s*(?:route\s*=\s*)?"([^"]*)""#).unwrap(),
            kt_typed: Regex::new(r"\bcomposable\s*<\s*([A-Z][\w.]*)\s*>").unwrap(),
            kt_navigate: Regex::new(r#"\b\w*[Nn]av\w*\.navigate\(\s*"([^"]*)""#).unwrap(),
            kt_navigate_typed: Regex::new(r"\b\w*[Nn]av\w*\.navigate\(\s*([A-Z]\w*)\s*[(),]").unwrap(),
            kt_class: Regex::new(r"(?m)^[ \t]*(?:(?:open|abstract|internal|public|data)\s+)*class\s+(\w+)\s*(?:\([^)]*\))?\s*:?\s*([^{\n]*)").unwrap(),
            view_word: Regex::new(r"\bView\b").unwrap(),
            vm_word: Regex::new(r"\bViewModel\b").unwrap(),
            capcall: Regex::new(r"\b([A-Z]\w*)\s*\(").unwrap(),
            rr_route: Regex::new(r#"(?s)<Route\b[^>]*?\bpath\s*=\s*\{?\s*["']([^"']+)["'][^>]*?(?:\belement\s*=\s*\{\s*<\s*(\w+)|\b[Cc]omponent\s*=\s*\{\s*(\w+))"#).unwrap(),
            rn_screen: Regex::new(r#"(?s)<\s*\w+\.Screen\b[^>]*?\bname\s*=\s*\{?\s*["']([A-Za-z_]\w*)["']\s*\}?[^>]*?\b(?:component|getComponent)\s*=\s*\{\s*(?:\(\)\s*=>\s*)?(\w+)"#).unwrap(),
            rn_navigate: Regex::new(r#"\b(?:navigation|navigator|nav|navigationRef)\.(?:navigate|push|replace|jumpTo)\(\s*['"]([A-Za-z_]\w*)['"]"#).unwrap(),
            path_nav: [
                r#"\b(?:router|navigation|navigator)\.(?:push|replace|navigate)\(\s*[`'"](/[^`'"]*)"#,
                r#"\bhref\s*=\s*\{?\s*[`'"](/[^`'"]*)"#,
                r#"\bto\s*=\s*\{?\s*[`'"](/[^`'"]*)"#,
                r#"\b(?:navigate|redirect|Redirect)\(\s*[`'"](/[^`'"]*)"#,
            ]
            .iter()
            .map(|p| Regex::new(p).unwrap())
            .collect(),
        }
    }
}

/// File-based screens (expo-router, Next app and pages routers) of the files in `files`.
fn file_based(files: &[&ParsedFile], texts: &HashMap<&str, String>, out: &mut Vec<Scr>) {
    // an app root is the directory prefix up to and including the first `app` or `pages` segment
    let root_of = |p: &str| -> Option<(String, &'static str, Vec<String>)> {
        let segs: Vec<&str> = p.split('/').collect();
        let i = segs.iter().take(segs.len().saturating_sub(1)).position(|s| *s == "app" || *s == "pages")?;
        let root = segs[..=i].join("/");
        Some((root, if segs[i] == "app" { "app" } else { "pages" }, segs[i + 1..].iter().map(|s| s.to_string()).collect()))
    };
    let mut expo_roots: BTreeSet<String> = BTreeSet::new();
    for f in files.iter().filter(|f| is_js(&f.language)) {
        if let Some((root, "app", rest)) = root_of(&f.rel_path) {
            let stem = rest.last().map(|s| s.rsplit_once('.').map_or(s.as_str(), |x| x.0)).unwrap_or("");
            if stem == "_layout" || texts.get(f.rel_path.as_str()).is_some_and(|t| t.contains("expo-router")) {
                expo_roots.insert(root);
            }
        }
    }
    for f in files.iter().filter(|f| is_js(&f.language)) {
        let Some((root, kind, rest)) = root_of(&f.rel_path) else { continue };
        let Some(text) = texts.get(f.rel_path.as_str()) else { continue };
        if !text.contains("export default") {
            continue;
        }
        let file = rest.last().cloned().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(file.as_str(), |x| x.0).to_string();
        let mut dirs: Vec<&str> = rest[..rest.len() - 1].iter().map(String::as_str).collect();
        let (fw, route) = if kind == "app" && expo_roots.contains(&root) {
            if stem.starts_with('_') || stem == "+html" || stem.ends_with("+api") || stem == "+native-intent" {
                continue;
            }
            dirs.push(&stem);
            ("expo", display_route(&dirs))
        } else if kind == "app" {
            if stem != "page" {
                continue;
            }
            ("next", display_route(&dirs))
        } else {
            if stem.starts_with('_') || rest.first().is_some_and(|d| d == "api") {
                continue;
            }
            dirs.push(&stem);
            ("next", display_route(&dirs))
        };
        out.push(Scr {
            fw,
            name: route.clone(),
            path: f.rel_path.clone(),
            line: 1,
            lang: f.language.clone(),
            func: None,
            route: Some(norm_path(&route)),
            typed: None,
            spans: vec![],
        });
    }
}

/// The function symbol named `name`: the one in `prefer` when it has it, else the first in path order.
fn find_fn<'a>(files: &[&'a ParsedFile], name: &str, prefer: &str, js: bool) -> Option<(&'a ParsedFile, u32)> {
    let mut hit: Option<(&ParsedFile, u32)> = None;
    for f in files.iter().filter(|f| is_js(&f.language) == js) {
        for s in &f.symbols {
            if s.name == name && matches!(s.kind, vendor::SymbolKind::Function | vendor::SymbolKind::Method) {
                if f.rel_path == prefer {
                    return Some((f, s.line_start));
                }
                if hit.is_none() {
                    hit = Some((f, s.line_start));
                }
            }
        }
    }
    hit
}

pub fn screen_graph(parsed: &[ParsedFile]) -> (Vec<Node>, Vec<Edge>) {
    let mut files: Vec<&ParsedFile> = parsed.iter().filter(|p| !is_test_path(&p.rel_path)).collect();
    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    let texts: HashMap<&str, String> = files.iter().map(|f| (f.rel_path.as_str(), f.lines.join("\n"))).collect();
    let re = Res::new();
    let mut scr: Vec<Scr> = vec![];
    let mut edges: BTreeMap<(&'static str, String, String), f64> = BTreeMap::new();
    let mut add_edge = |k: EdgeKind, a: String, b: String, c: f64| {
        if a != b {
            let e = edges.entry((k.as_str(), a, b)).or_insert(c);
            if c > *e {
                *e = c;
            }
        }
    };
    file_based(&files, &texts, &mut scr);

    // React Router and React Navigation declarations
    for f in files.iter().filter(|f| is_js(&f.language)) {
        let text = &texts[f.rel_path.as_str()];
        let stem = f.rel_path.rsplit('/').next().unwrap_or("");
        if stem.starts_with("_layout") {
            continue; // an expo-router layout's `<Stack.Screen name>` names a file segment, not a screen
        }
        let starts = line_starts(text);
        for m in re.rr_route.captures_iter(text) {
            let line = line_of(&starts, m.get(0).unwrap().start());
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let raw = &m[1];
            let route = norm_path(raw);
            let func = m.get(2).or_else(|| m.get(3)).map(|x| x.as_str().to_string());
            let (path, l) = func.as_deref().and_then(|n| find_fn(&files, n, &f.rel_path, true)).map_or((f.rel_path.clone(), line), |(pf, l)| (pf.rel_path.clone(), l));
            scr.push(Scr { fw: "router", name: route.clone(), path, line: l, lang: f.language.clone(), func, route: Some(route), typed: None, spans: vec![] });
        }
        for m in re.rn_screen.captures_iter(text) {
            let line = line_of(&starts, m.get(0).unwrap().start());
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let func = m[2].to_string();
            let (path, l) = find_fn(&files, &func, &f.rel_path, true).map_or((f.rel_path.clone(), line), |(pf, l)| (pf.rel_path.clone(), l));
            scr.push(Scr { fw: "rn", name: m[1].to_string(), path, line: l, lang: f.language.clone(), func: Some(func), route: None, typed: None, spans: vec![] });
        }
    }

    // SwiftUI
    struct SwiftStruct {
        name: String,
        path: String,
        line: u32,
        span: (usize, usize),
    }
    let mut swift: Vec<SwiftStruct> = vec![];
    for f in files.iter().filter(|f| f.language == "swift") {
        let text = &texts[f.rel_path.as_str()];
        let starts = line_starts(text);
        for m in re.swift_struct.captures_iter(text) {
            if !re.view_word.is_match(&m[2]) {
                continue;
            }
            let open = m.get(0).unwrap().end() - 1;
            let Some(end) = close_brace(text, open) else { continue };
            swift.push(SwiftStruct { name: m[1].to_string(), path: f.rel_path.clone(), line: line_of(&starts, m.get(0).unwrap().start()), span: (m.get(0).unwrap().start(), end) });
        }
    }
    let mut swift_used: BTreeSet<String> = BTreeSet::new();
    let mut swift_edges: Vec<(String, String, f64)> = vec![];
    for s in &swift {
        let text = &texts[s.path.as_str()][s.span.0..=s.span.1];
        let mut targets: BTreeSet<String> = BTreeSet::new();
        for r in [&re.swift_link, &re.swift_link_closure, &re.swift_dest, &re.swift_tab, &re.swift_tab_new] {
            for m in r.captures_iter(text) {
                targets.insert(m[1].to_string());
            }
        }
        for t in targets {
            let decls: Vec<&SwiftStruct> = swift.iter().filter(|d| d.name == t).collect();
            let Some(d) = decls.iter().find(|d| d.path == s.path).or(decls.first()) else { continue };
            if d.name == s.name {
                continue;
            }
            let conf = if d.path == s.path { 1.0 } else { SCREEN_CONF };
            swift_used.insert(s.name.clone());
            swift_used.insert(t.clone());
            swift_edges.push((s.name.clone(), t, conf));
        }
    }
    for s in &swift {
        if swift_used.contains(&s.name) && !scr.iter().any(|x| x.fw == "swiftui" && x.name == s.name) {
            scr.push(Scr { fw: "swiftui", name: s.name.clone(), path: s.path.clone(), line: s.line, lang: "swift".into(), func: Some(s.name.clone()), route: None, typed: None, spans: vec![(s.path.clone(), s.span.0, s.span.1)] });
        }
    }
    for (a, b, c) in swift_edges {
        add_edge(EdgeKind::NavigatesTo, format!("screen:swiftui:{a}"), format!("screen:swiftui:{b}"), c);
    }

    // Jetpack Compose
    let kt_fns: BTreeSet<String> = files
        .iter()
        .filter(|f| f.language == "kotlin")
        .flat_map(|f| f.symbols.iter().filter(|s| matches!(s.kind, vendor::SymbolKind::Function)).map(|s| s.name.clone()))
        .collect();
    for f in files.iter().filter(|f| f.language == "kotlin") {
        let text = &texts[f.rel_path.as_str()];
        let starts = line_starts(text);
        let mut found: Vec<(usize, Option<String>, Option<String>, usize)> = vec![]; // (match end, route, typed, search from)
        for m in re.kt_composable.captures_iter(text) {
            found.push((m.get(0).unwrap().start(), Some(m[1].to_string()), None, m.get(0).unwrap().end()));
        }
        for m in re.kt_typed.captures_iter(text) {
            found.push((m.get(0).unwrap().start(), None, Some(m[1].to_string()), m.get(0).unwrap().end()));
        }
        for (start, route, typed, from) in found {
            // the call's arguments (when any) close, then the block opens
            let mut i = from;
            let b = text.as_bytes();
            let skip = |mut i: usize| {
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                i
            };
            if route.is_some() {
                // `from` is inside the argument list: find its `(`
                let open = text[start..from].find('(').map(|o| start + o);
                match open.and_then(|o| close_paren(text, o)) {
                    Some(c) => i = c + 1,
                    None => continue,
                }
            } else {
                i = skip(i);
                if b.get(i) == Some(&b'(') {
                    match close_paren(text, i) {
                        Some(c) => i = c + 1,
                        None => continue,
                    }
                }
            }
            i = skip(i);
            if b.get(i) != Some(&b'{') {
                continue;
            }
            let Some(end) = close_brace(text, i) else { continue };
            let body = &text[i..=end];
            let line = line_of(&starts, start);
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let func = re.capcall.captures_iter(body).map(|c| c[1].to_string()).find(|n| kt_fns.contains(n));
            let name = func.clone().or_else(|| typed.clone()).or_else(|| route.clone()).unwrap_or_default();
            let (path, l) = func.as_deref().and_then(|n| find_fn(&files, n, &f.rel_path, false)).map_or((f.rel_path.clone(), line), |(pf, l)| (pf.rel_path.clone(), l));
            let site = (f.rel_path.clone(), i, end);
            if let Some(ex) = scr.iter_mut().find(|x| x.fw == "compose" && x.name == name) {
                ex.spans.push(site);
                continue;
            }
            scr.push(Scr { fw: "compose", name, path, line: l, lang: "kotlin".into(), func, route: route.as_deref().map(norm_path), typed, spans: vec![site] });
        }
    }
    // a Compose screen function's own body is part of the screen
    for s in scr.iter_mut().filter(|s| s.fw == "compose") {
        let Some(func) = s.func.clone() else { continue };
        let re_fn = Regex::new(&format!(r"\bfun\s+{}\s*\(", regex::escape(&func))).unwrap();
        for f in files.iter().filter(|f| f.language == "kotlin" && f.rel_path == s.path) {
            let text = &texts[f.rel_path.as_str()];
            if let Some(m) = re_fn.find(text) {
                let open = m.end() - 1;
                if let Some(c) = close_paren(text, open) {
                    if let Some(bo) = text[c..].find('{').map(|o| c + o) {
                        if let Some(end) = close_brace(text, bo) {
                            s.spans.push((f.rel_path.clone(), m.start(), end));
                        }
                    }
                }
            }
        }
    }

    // dedupe by qualified name; the first declaration in path order wins
    let mut by_qn: BTreeMap<String, Scr> = BTreeMap::new();
    for s in scr {
        match by_qn.get_mut(&s.qn()) {
            Some(ex) => ex.spans.extend(s.spans),
            None => {
                by_qn.insert(s.qn(), s);
            }
        }
    }
    let screens: Vec<&Scr> = by_qn.values().collect();

    // the screen a navigation call at `off`/`line` of `f` belongs to: a span that holds it, a file-based screen, the screen of the
    // enclosing function, the one screen function the file declares, else the file
    let source_of = |f: &ParsedFile, off: usize, line: u32| -> String {
        let mut best: Option<(&Scr, usize)> = None;
        for s in &screens {
            for (p, a, b) in &s.spans {
                if *p == f.rel_path && *a <= off && off <= *b && best.is_none_or(|(_, w)| b - a < w) {
                    best = Some((s, b - a));
                }
            }
        }
        if let Some((s, _)) = best {
            return s.qn();
        }
        let here: Vec<&&Scr> = screens.iter().filter(|s| s.path == f.rel_path).collect();
        if let Some(s) = here.iter().find(|s| s.route.is_some() && s.func.is_none() && matches!(s.fw, "expo" | "next")) {
            return s.qn();
        }
        let enclosing = f
            .symbols
            .iter()
            .filter(|s| matches!(s.kind, vendor::SymbolKind::Function | vendor::SymbolKind::Method) && s.line_start <= line && line <= s.line_end)
            .min_by_key(|s| s.line_end - s.line_start);
        if let Some(e) = enclosing {
            if let Some(s) = here.iter().find(|s| s.func.as_deref() == Some(e.name.as_str())) {
                return s.qn();
            }
        }
        let with_fn: Vec<&&&Scr> = here.iter().filter(|s| s.func.is_some()).collect();
        if with_fn.len() == 1 {
            return with_fn[0].qn();
        }
        f.rel_path.clone()
    };

    // path-like navigation (links, push, navigate) to expo, next and react-router screens
    let path_screens: Vec<(&Scr, &String)> = screens.iter().filter_map(|s| s.route.as_ref().filter(|_| matches!(s.fw, "expo" | "next" | "router")).map(|r| (*s, r))).collect();
    for f in files.iter().filter(|f| is_js(&f.language)) {
        let text = &texts[f.rel_path.as_str()];
        let starts = line_starts(text);
        let mut hits: Vec<(usize, String)> = vec![];
        for r in &re.path_nav {
            for m in r.captures_iter(text) {
                hits.push((m.get(0).unwrap().start(), norm_path(&m[1])));
            }
        }
        for m in re.rn_navigate.captures_iter(text) {
            let off = m.get(0).unwrap().start();
            let line = line_of(&starts, off);
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let qn = format!("screen:rn:{}", &m[1]);
            if by_qn.contains_key(&qn) {
                add_edge(EdgeKind::NavigatesTo, source_of(f, off, line), qn, SCREEN_CONF);
            }
        }
        for (off, norm) in hits {
            let line = line_of(&starts, off);
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let mut best: Option<usize> = None;
            let mut hit: Vec<String> = vec![];
            for (s, r) in &path_screens {
                if let Some(w) = matches_path(&norm, r) {
                    match best {
                        Some(b) if w > b => {}
                        Some(b) if w == b => hit.push(s.qn()),
                        _ => {
                            best = Some(w);
                            hit.clear();
                            hit.push(s.qn());
                        }
                    }
                }
            }
            if hit.len() > 3 {
                continue;
            }
            let src = source_of(f, off, line);
            for t in hit {
                add_edge(EdgeKind::NavigatesTo, src.clone(), t, SCREEN_CONF);
            }
        }
    }
    // Compose navigate("route") and navigate(TypedRoute(..))
    let compose: Vec<&Scr> = screens.iter().copied().filter(|s| s.fw == "compose").collect();
    for f in files.iter().filter(|f| f.language == "kotlin") {
        let text = &texts[f.rel_path.as_str()];
        let starts = line_starts(text);
        for m in re.kt_navigate.captures_iter(text) {
            let off = m.get(0).unwrap().start();
            let line = line_of(&starts, off);
            if f.lines.get(line as usize - 1).is_some_and(|l| comment_line(l)) {
                continue;
            }
            let norm = norm_path(&m[1]);
            let mut hit: Vec<(usize, String)> = compose.iter().filter_map(|s| s.route.as_ref().and_then(|r| matches_path(&norm, r)).map(|w| (w, s.qn()))).collect();
            hit.sort();
            let best = hit.first().map(|h| h.0);
            let src = source_of(f, off, line);
            for (w, t) in hit {
                if Some(w) == best {
                    add_edge(EdgeKind::NavigatesTo, src.clone(), t, SCREEN_CONF);
                }
            }
        }
        for m in re.kt_navigate_typed.captures_iter(text) {
            let off = m.get(0).unwrap().start();
            let line = line_of(&starts, off);
            if let Some(t) = compose.iter().find(|s| s.typed.as_deref() == Some(&m[1])) {
                add_edge(EdgeKind::NavigatesTo, source_of(f, off, line), t.qn(), SCREEN_CONF);
            }
        }
    }

    // shared view models
    let mut vms: BTreeMap<String, (String, u32, String)> = BTreeMap::new();
    for f in files.iter().filter(|f| f.language == "kotlin") {
        let text = &texts[f.rel_path.as_str()];
        let starts = line_starts(text);
        let common = f.rel_path.contains("commonMain/");
        for m in re.kt_class.captures_iter(text) {
            let name = &m[1];
            let extends = re.vm_word.is_match(m.get(2).map_or("", |x| x.as_str()));
            if extends || (name.ends_with("ViewModel") && common) {
                vms.entry(name.to_string()).or_insert((f.rel_path.clone(), line_of(&starts, m.get(0).unwrap().start()), text.lines().nth(line_of(&starts, m.get(0).unwrap().start()) as usize - 1).unwrap_or("").to_string()));
            }
        }
    }
    for (name, (_, _, _)) in &vms {
        let word = Regex::new(&format!(r"\b{}\b", regex::escape(name))).unwrap();
        for s in &screens {
            if s.spans.iter().any(|(p, a, b)| texts.get(p.as_str()).is_some_and(|t| word.is_match(&t[*a..=*b]))) {
                add_edge(EdgeKind::Renders, s.qn(), format!("viewmodel:{name}"), SCREEN_CONF);
            }
        }
    }

    // nodes: every screen, and the view models that some screen renders
    let line_text = |path: &str, line: u32| -> String { files.iter().find(|f| f.rel_path == path).and_then(|f| f.lines.get(line as usize - 1)).cloned().unwrap_or_default() };
    let mut nodes: Vec<Node> = screens
        .iter()
        .map(|s| Node {
            id: None,
            kind: NodeKind::Screen,
            name: s.name.clone(),
            qualified_name: s.qn(),
            path: s.path.clone(),
            line_start: s.line,
            line_end: s.line,
            content_hash: content_hash(&[&line_text(&s.path, s.line)]),
            language: s.lang.clone(),
            provider_ref: None,
        })
        .collect();
    let rendered: BTreeSet<&String> = edges.iter().filter(|(k, _)| k.0 == "renders").map(|(k, _)| &k.2).collect();
    for (name, (path, line, text)) in &vms {
        if rendered.contains(&format!("viewmodel:{name}")) {
            nodes.push(Node {
                id: None,
                kind: NodeKind::Class,
                name: name.clone(),
                qualified_name: format!("viewmodel:{name}"),
                path: path.clone(),
                line_start: *line,
                line_end: *line,
                content_hash: content_hash(&[text]),
                language: "kotlin".into(),
                provider_ref: None,
            });
        }
    }
    // a screen kept only if it is a destination or holds a link, or is file/route-declared; edges whose source is a file are kept
    let out_edges: Vec<Edge> = edges.into_iter().map(|((k, a, b), c)| (EdgeKind::parse(k).unwrap(), a, b, c)).collect();
    (nodes, out_edges)
}
