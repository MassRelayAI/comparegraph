//! REA as an optional evidence provider beside the built-in one (`tools/checks/measure.mjs`). REA (Reverse Engineer Anything,
//! MIT, morluto/rea) captures and stores the evidence: page inspections (DOM, accessibility, network, scripts), screenshots,
//! scripted browser scenarios, replayable environments, bundle and module analysis. It exports them as one evidence bundle
//! (`export_evidence_bundle`, `evidence_format` 2: `records` of Evidence with `ev_` ids, providers, environments, scenarios,
//! captures, unknowns). `checks import-rea BUNDLE --item I --by W` reads that bundle and derives CompareGraph fact sets from it:
//! each fact cites REA's record by its own id (`rea:ev_...`, never recomputed), with REA's authority, confidence and
//! limitations, and a manifest (`rea-import/1`, `evidence/rea/<bundle sha256>-<item>.json`) names the REA version, the bundle
//! format and sha256, and says for every record whether it was mapped and, if not, why. Nothing is dropped silently.
//! With `--page-type T`, or a `facts page-type` rule matching a record's URL, its facts are keyed `<type>.<fact>` (so pages of
//! one type align across sites) and the `anatomy` facet is derived too ([`crate::anatomy`]); the rules used are in the manifest.
//!
//! The engine reads a file; it starts no browser and makes no network call. REA is not needed to build, test or run
//! CompareGraph: the built-in driver stays the default. `doctor` says whether a REA install is found ([`detect`]).
//! Version policy: docs/dev/evidence-model.md, "Taking a REA upgrade". No REA code is copied; the record shape is read from
//! REA's own export (fixtures/rea).
use crate::facts::{self, facts_dir, norm_fact, write_set};
use crate::reviews::{bad, folder};
use comparegraph_core::domain::actionlog::sha256_hex;
use comparegraph_core::error::{AppError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const IMPORT_SCHEMA: &str = "rea-import/1";
/// The bundle formats this importer reads. Another is refused by name until the fixture test passes on it.
pub const EVIDENCE_FORMATS: [u64; 1] = [2];
/// The REA release the fixture (fixtures/rea) was made with; another major version is recorded as untested.
pub const REA_TESTED: &str = "7.2.0";
/// A bundle keeps whole page captures; larger than a review file, still bounded.
const MAX_BUNDLE: u64 = 256 * 1024 * 1024;

pub struct ImportOpts<'a> {
    pub bundle: &'a Path,
    /// the subject of every record no `origins` rule names
    pub item: Option<&'a str>,
    /// `ORIGIN=ITEM`: the records of a URL origin belong to that subject (a REA session can hold several sites)
    pub origins: &'a [String],
    pub page: Option<&'a str>,
    /// the page type of every record (else the store's page-types rules by URL, else none): facts keyed `<type>.<fact>`
    pub page_type: Option<&'a str>,
    /// the viewport every fact of the bundle was seen in (`desktop`, `phone`, `1280x900`), when the bundle does not say: a
    /// `viewport` dimension on each fact, so a phone capture of the same page is a cell of its own
    pub viewport: Option<&'a str>,
    pub tag: &'a str,
    pub by: &'a str,
    pub round: Option<&'a str>,
    pub date: Option<&'a str>,
    pub rea_version: Option<&'a str>,
    pub rerun: bool,
    pub dry_run: bool,
}

fn major(v: &str) -> &str {
    v.trim_start_matches('v').split('.').next().unwrap_or("")
}

/// Is REA installed here, and which version: `COMPAREGRAPH_REA` (a command, or a `.mjs`/`.js` file run with node), else `rea` on
/// PATH, asked `--version` with a 10 s limit. `found: false` is not an error: REA is optional.
pub fn detect() -> Value {
    let mut tried: Vec<String> = vec![];
    let mut candidates: Vec<Vec<String>> = vec![];
    if let Ok(c) = std::env::var("COMPAREGRAPH_REA") {
        if !c.trim().is_empty() {
            if c.ends_with(".mjs") || c.ends_with(".js") {
                candidates.push(vec!["node".into(), c]);
            } else {
                candidates.push(vec![c]);
            }
        }
    }
    candidates.push(vec!["rea".into()]);
    if cfg!(windows) {
        candidates.push(vec!["rea.cmd".into()]);
    }
    for argv in candidates {
        tried.push(argv.join(" "));
        if let Some(v) = version_of(&argv) {
            let mut lim = vec![];
            if major(&v) != major(REA_TESTED) {
                lim.push(json!({ "code": "rea_version_untested", "detail": format!("REA {v} found; the importer was tested with {REA_TESTED} (see docs/dev/evidence-model.md, \"Taking a REA upgrade\")") }));
            }
            return json!({ "found": true, "version": v, "command": argv.join(" "), "tested": REA_TESTED, "evidence_formats": EVIDENCE_FORMATS, "limitations": lim });
        }
    }
    json!({ "found": false, "version": null, "tried": tried, "tested": REA_TESTED, "evidence_formats": EVIDENCE_FORMATS,
            "note": "optional: the built-in driver needs no REA; install rea-agents to capture with REA and `checks import-rea` its bundles" })
}

fn version_of(argv: &[String]) -> Option<String> {
    let mut child = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(10) => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    let first = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().trim_start_matches('v').to_string();
    let ok = out.status.success() && first.split('.').count() >= 2 && first.split('.').all(|p| !p.is_empty() && p.chars().next().is_some_and(|c| c.is_ascii_digit()));
    ok.then_some(first)
}

/// The checks of a bundle's shape before anything is read from it: the format is one we know, every record has REA's fields.
fn check_bundle(b: &Value, path: &Path) -> Result<u64> {
    let known = EVIDENCE_FORMATS.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
    let fmt = match &b["evidence_format"] {
        Value::Null => return Err(bad(format!("{}: no `evidence_format`: not a REA evidence bundle (REA 7 writes evidence_format 2 with `export_evidence_bundle`)", path.display()))),
        v => v.as_u64().ok_or_else(|| bad(format!("{}: `evidence_format` {v} is not a number", path.display())))?,
    };
    if !EVIDENCE_FORMATS.contains(&fmt) {
        return Err(AppError::structured(
            "invalid_arguments",
            format!("{}: REA evidence_format {fmt} is not one this CompareGraph reads (known: {known}); it was tested with REA {REA_TESTED}", path.display()),
            Some("export with a REA that writes a known format, or update the importer: docs/dev/evidence-model.md, \"Taking a REA upgrade\"".into()),
            Some(json!({ "evidence_format": fmt, "known": EVIDENCE_FORMATS })),
        ));
    }
    let records = b["records"].as_array().ok_or_else(|| bad(format!("{}: a REA bundle has a `records` array", path.display())))?;
    for (i, r) in records.iter().enumerate() {
        let id = r["evidence_id"].as_str().unwrap_or("");
        if facts::rea_evidence_id(&format!("rea:{id}")).is_none() {
            return Err(bad(format!("{}: record {} has no REA evidence id (`ev_` and 64 hex): `{id}`", path.display(), i + 1)));
        }
        if let Some(f) = r["evidence_format"].as_u64().filter(|f| *f != fmt) {
            return Err(bad(format!("{}: record {id} is evidence_format {f} in a bundle of format {fmt}", path.display())));
        }
        for k in ["predicate_type", "operation", "confidence", "authority"] {
            if r[k].as_str().is_none_or(str::is_empty) {
                return Err(bad(format!("{}: record {id} has no `{k}`", path.display())));
            }
        }
        if !facts::CONFIDENCE.contains(&r["confidence"].as_str().unwrap_or("")) || !facts::AUTHORITY.contains(&r["authority"].as_str().unwrap_or("")) {
            return Err(bad(format!("{}: record {id}: confidence `{}` or authority `{}` is not REA's vocabulary as this importer knows it", path.display(), r["confidence"], r["authority"])));
        }
    }
    Ok(fmt)
}

fn url_of(r: &Value) -> Option<String> {
    r["subject"]["identity"]["url"].as_str().map(String::from).or_else(|| r["normalized_result"]["target"]["url"].as_str().map(String::from))
}

fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            o.push(c);
        } else if !o.ends_with('-') {
            o.push('-');
        }
    }
    o.trim_matches('-').chars().take(40).collect()
}

/// The page a URL names when `--page` is not given: its last path segment (`/shop/explore` -> `explore`), `home` for `/`.
fn page_of(url: &str) -> String {
    let path = url.split("://").nth(1).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("/");
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let s = slug(last);
    if s.is_empty() {
        "home".into()
    } else {
        s
    }
}

/// The REA limitations of a record as CompareGraph limitation items, its completeness included.
fn limitations_of(r: &Value) -> Vec<Value> {
    let mut v: Vec<Value> = r["limitations"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).map(|l| json!({ "code": "rea", "detail": l })).collect();
    let c = &r["normalized_result"]["completeness"];
    if let Some(st) = c["status"].as_str().filter(|s| !s.starts_with("complete")) {
        let list = |k: &str| c[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        v.push(json!({ "code": "rea_completeness", "detail": format!("REA completeness {st}; policy filtered: [{}]; attach limited: [{}]; truncated: [{}]; unavailable: [{}]", list("policy_filtered_sections"), list("attach_limited_sections"), list("truncated_sections"), list("unavailable_sections")) }));
        if c["truncated_sections"].as_array().is_some_and(|a| a.iter().any(|x| x == "accessibility" || x == "dom")) {
            v.push(json!({ "code": "partial", "detail": "REA truncated the accessibility or DOM capture; counts are lower bounds" }));
        }
    }
    v
}

struct Tree<'a> {
    nodes: Vec<&'a Value>,
    kids: BTreeMap<String, Vec<usize>>,
}
impl<'a> Tree<'a> {
    fn new(n: &'a Value) -> Self {
        let nodes: Vec<&Value> = n["accessibility"]["nodes"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let mut kids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, x) in nodes.iter().enumerate() {
            if let Some(p) = x["parent_id"].as_str() {
                kids.entry(p.to_string()).or_default().push(i);
            }
        }
        Tree { nodes, kids }
    }
    fn live(&self) -> impl Iterator<Item = &'a Value> + '_ {
        self.nodes.iter().copied().filter(|x| x["ignored"] != true)
    }
    fn role(&self, role: &str) -> Vec<&'a Value> {
        self.live().filter(|x| x["role"] == role).collect()
    }
    /// The named controls (links, buttons, tabs, menu items) under a node, in document order, ignored nodes passed through.
    fn controls(&self, root: &Value) -> Vec<String> {
        self.named(root, &["link", "button", "tab", "menuitem"])
    }
    /// The names of the nodes of these roles under a node, in document order.
    fn named(&self, root: &Value, roles: &[&str]) -> Vec<String> {
        let mut out = vec![];
        let mut stack: Vec<usize> = self.kids.get(root["node_id"].as_str().unwrap_or("")).cloned().unwrap_or_default();
        stack.reverse();
        while let Some(i) = stack.pop() {
            let x = self.nodes[i];
            if x["ignored"] != true && roles.contains(&x["role"].as_str().unwrap_or("")) {
                if let Some(n) = x["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
                    out.push(n.to_string());
                }
            }
            let mut k = self.kids.get(x["node_id"].as_str().unwrap_or("")).cloned().unwrap_or_default();
            k.reverse();
            stack.extend(k);
        }
        out
    }
}

/// The facts of one page inspection: `(facet, fact)` pairs, keys under `PAGE.VIEWPORT.` as the built-in driver writes them.
fn page_facts(r: &Value, prefix: &str, shot: Option<&Value>) -> Vec<(&'static str, Value)> {
    let n = &r["normalized_result"];
    let t = Tree::new(n);
    let names = n["accessibility"]["text_capture"]["status"] == "included";
    let at = n["capture_window"]["ended_at"].clone();
    let id = r["evidence_id"].as_str().unwrap_or("");
    let mut ev = vec![json!({ "ref": format!("rea:{id}"), "at": at, "what": r["predicate_type"] })];
    if let Some(s) = shot {
        ev.push(json!({ "ref": format!("rea:{}", s["evidence_id"].as_str().unwrap_or("")), "at": s["normalized_result"]["captured_at"], "what": "rea.web-screenshot (viewport)" }));
    }
    if let Some(u) = url_of(r) {
        ev.push(json!({ "ref": format!("url:{u}"), "at": at, "what": "page" }));
    }
    let lims = limitations_of(r);
    let unnamed = json!({ "code": "not_observed", "detail": "REA ran without accessibility text (include_accessibility_text: false), so names were not captured" });
    let mk = |key: String, value: Value, note: &str, needs_names: bool| {
        let mut l = lims.clone();
        let value = if needs_names && !names {
            l.push(unnamed.clone());
            Value::Null
        } else {
            value
        };
        json!({ "key": format!("{prefix}.{key}"), "value": value, "evidence": ev, "confidence": r["confidence"], "authority": r["authority"], "at": at, "note": note, "limitations": l })
    };
    let count = |role: &str| t.role(role).len();
    let mut out: Vec<(&'static str, Value)> = vec![];
    // layout: landmark regions by ARIA role (header = banner, aside = complementary, footer = contentinfo), as the built-in names them
    for (k, role) in [("header", "banner"), ("nav", "navigation"), ("main", "main"), ("aside", "complementary"), ("footer", "contentinfo")] {
        out.push(("layout", mk(format!("regions.{k}"), json!(count(role)), &format!("accessibility nodes with role {role}"), false)));
    }
    let heads: Vec<String> = t.role("heading").iter().filter_map(|h| h["name"].as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect();
    out.push(("layout", mk("main.headings".into(), json!(heads), "accessible names of the headings", true)));
    out.push(("layout", mk("page.title".into(), n["target"]["title"].clone(), "the page title", false)));
    if let Some(d) = n["dom"]["total_nodes"].as_u64() {
        out.push(("layout", mk("dom.nodes".into(), json!(d), "DOM nodes REA captured", false)));
    }
    // nav: every navigation landmark by its accessible name, the banner's controls, the tab lists, search
    let navs = t.role("navigation");
    out.push(("nav", mk("nav_regions.count".into(), json!(navs.len()), "accessibility nodes with role navigation", false)));
    let mut seen = BTreeSet::new();
    for (i, nv) in navs.iter().enumerate() {
        let mut s = slug(nv["name"].as_str().unwrap_or(""));
        if s.is_empty() || !seen.insert(s.clone()) {
            s = format!("{}{}", if s.is_empty() { "nav" } else { &s }, i + 1);
            seen.insert(s.clone());
        }
        out.push(("nav", mk(format!("nav.{s}.items"), json!(t.controls(nv)), &format!("links, buttons and tabs of the navigation \"{}\"", nv["name"].as_str().unwrap_or("")), true)));
    }
    if let Some(b) = t.role("banner").first() {
        out.push(("nav", mk("banner.items".into(), json!(t.controls(b)), "links and buttons of the banner (header)", true)));
    }
    // the link targets of the page header, in document order, from the DOM (REA keeps each href with its DOM node); paired with
    // the banner's link names when both count the same links
    if let Some(targets) = header_targets(n, url_of(r).as_deref().unwrap_or("")) {
        let names = t.role("banner").first().map(|b| t.named(b, &["link"])).unwrap_or_default();
        let mut f = mk("banner.targets".into(), json!(targets), "hrefs of the links inside the DOM's first <header>, in document order (same-origin as paths)", false);
        f["position"] = json!({ "region": "header" });
        out.push(("nav", f));
        let pairs = pair_links(&names, &targets);
        if !pairs.is_empty() {
            let mut f = mk("banner.links".into(), json!(pairs), "the banner's links in order, by accessible name, each with the href aligned to it (a name word in the path, else the next href in DOM order); hidden anchors the accessibility tree leaves out are skipped", true);
            f["position"] = json!({ "region": "header" });
            f["confidence"] = json!("derived");
            out.push(("nav", f));
        }
    }
    let tabs: Vec<String> = t.role("tablist").iter().filter_map(|x| x["name"].as_str().map(String::from)).collect();
    out.push(("nav", mk("tablists".into(), json!(tabs), "accessible names of the tab lists", true)));
    out.push(("nav", mk("search.present".into(), json!(count("searchbox") + count("search") > 0), "a searchbox or search landmark", false)));
    // anatomy: the ordered sections of the page and their properties (crate::anatomy), from the same accessibility tree
    let nodes = n["accessibility"]["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if names {
        for a in crate::anatomy::derive(nodes) {
            let mut f = mk(a.key, a.value, &a.note, false);
            if a.derived {
                f["confidence"] = json!("derived");
            }
            f["limitations"].as_array_mut().unwrap().extend(crate::anatomy::limitations());
            out.push(("anatomy", f));
        }
    } else {
        out.push(("anatomy", mk("sections".into(), Value::Null, "the sections of the page need the accessibility names", true)));
    }
    out
}

/// The hrefs of the `<a>` elements inside the first `<header>` of the captured DOM, in document order; a same-origin URL as its
/// path. `None` when the capture has no DOM nodes, no header, or no link URLs.
fn header_targets(n: &Value, page: &str) -> Option<Vec<Value>> {
    let nodes = n["dom"]["nodes"].as_array()?;
    let urls: BTreeMap<u64, &str> = n["metadata"]["dom_urls"].as_array()?.iter().filter(|d| d["attribute"] == "href").filter_map(|d| Some((d["node_index"].as_u64()?, d["url"].as_str()?))).collect();
    let parent: BTreeMap<u64, i64> = nodes.iter().filter_map(|x| Some((x["index"].as_u64()?, x["parent_index"].as_i64()?))).collect();
    let header = nodes.iter().find(|x| x["node_name"].as_str().is_some_and(|nm| nm.eq_ignore_ascii_case("header")))?["index"].as_u64()?;
    let inside = |mut i: i64| {
        for _ in 0..512 {
            if i == header as i64 {
                return true;
            }
            match parent.get(&(i as u64)) {
                Some(p) if *p >= 0 => i = *p,
                _ => return false,
            }
        }
        false
    };
    let origin = origin_of(page);
    let mut out = vec![];
    for x in nodes.iter().filter(|x| x["node_name"].as_str().is_some_and(|nm| nm.eq_ignore_ascii_case("a"))) {
        let Some(i) = x["index"].as_u64() else { continue };
        if i != header && inside(i as i64) {
            out.push(match urls.get(&i) {
                Some(u) if !origin.is_empty() && u.starts_with(&origin) => json!(match &u[origin.len()..] { "" => "/", p => p }),
                Some(u) => json!(u),
                None => Value::Null,
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The banner's link names (accessibility order) aligned with the header's hrefs (DOM order). The DOM holds anchors the
/// accessibility tree does not show (a closed menu) and anchors without an href (not links), so the two lists are walked
/// together: an href within the next four whose path holds a word of the name is taken, else the next href.
fn pair_links(names: &[String], targets: &[Value]) -> Vec<Value> {
    let words = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() >= 3).map(String::from).collect() };
    let hrefs: Vec<&str> = targets.iter().filter_map(Value::as_str).collect();
    let (mut out, mut at) = (vec![], 0);
    for (i, n) in names.iter().enumerate() {
        if at >= hrefs.len() {
            break;
        }
        let w = words(n);
        let hit = (at..hrefs.len().min(at + 4)).find(|j| {
            let p = words(hrefs[*j]);
            w.iter().any(|x| p.contains(x))
        });
        let j = hit.unwrap_or(at);
        out.push(json!({ "order": i + 1, "label": n, "target": hrefs[j], "matched": if hit.is_some() { "name in path" } else { "next in order" } }));
        at = j + 1;
    }
    out
}

fn viewport_of(s: &Value) -> Option<String> {
    let v = &s["normalized_result"]["viewport"];
    Some(format!("{}x{}", v["width"].as_u64()?, v["height"].as_u64()?))
}

fn origin_of(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap_or("")),
        None => String::new(),
    }
}

/// `checks import-rea BUNDLE (--item I | --origin ORIGIN=ITEM ...) --by W`: REA's evidence bundle as fact sets per subject, and
/// a manifest of the import.
pub fn import(root: &Path, rr: Option<&Path>, o: &ImportOpts) -> Result<Value> {
    if o.by.trim().is_empty() {
        return Err(bad("--by is required"));
    }
    let mut rules: Vec<(String, String)> = vec![];
    for x in o.origins {
        let (org, item) = x.split_once('=').ok_or_else(|| bad(format!("--origin `{x}` is ORIGIN=ITEM (e.g. https://site-b.example=siteb)")))?;
        rules.push((org.trim_end_matches('/').to_string(), item.to_string()));
    }
    if o.item.is_none() && rules.is_empty() {
        return Err(bad("name the subject: --item ITEM (every record), or --origin ORIGIN=ITEM per site of the bundle"));
    }
    for i in o.item.iter().copied().chain(rules.iter().map(|r| r.1.as_str())) {
        if !crate::review::token_ok(i) {
            return Err(bad(format!("item `{i}` is [a-z0-9_-]")));
        }
    }
    let item_of = |url: &str| -> Option<String> {
        let org = origin_of(url);
        rules.iter().find(|r| r.0 == org).map(|r| r.1.clone()).or_else(|| o.item.map(String::from))
    };
    if let Some(t) = o.page_type.filter(|t| !crate::anatomy::PAGE_TYPES.contains(t)) {
        return Err(bad(format!("--page-type `{t}` is one of {}", crate::anatomy::PAGE_TYPES.join(", "))));
    }
    let type_rules = crate::anatomy::types(&facts_dir(&folder(root, rr)));
    let len = std::fs::metadata(o.bundle).map_err(|e| AppError::Io(o.bundle.to_path_buf(), e))?.len();
    if len > MAX_BUNDLE {
        return Err(bad(format!("{} is {len} bytes; a REA bundle is at most {MAX_BUNDLE}", o.bundle.display())));
    }
    let bytes = std::fs::read(o.bundle).map_err(|e| AppError::Io(o.bundle.to_path_buf(), e))?;
    let b: Value = serde_json::from_slice(&bytes).map_err(|e| bad(format!("{}: {e}", o.bundle.display())))?;
    let fmt = check_bundle(&b, o.bundle)?;
    let sha = sha256_hex(&bytes);
    let date = match o.date {
        Some(d) if crate::review::date_ok(d) => d.to_string(),
        Some(d) => return Err(bad(format!("--date `{d}` is YYYY-MM-DD"))),
        None => comparegraph_core::store::now_iso()[..10].to_string(),
    };
    // the REA version: given, else the installed one (which may not be the one that exported), else unknown
    let (version, vsource) = match o.rea_version {
        Some(v) => (Some(v.trim_start_matches('v').to_string()), "given (--rea-version)"),
        None => match detect()["version"].as_str() {
            Some(v) => (Some(v.to_string()), "installed REA at import time (the bundle names none; pass --rea-version when it was exported by another)"),
            None => (None, "unknown"),
        },
    };
    let mut set_lims = vec![json!({ "code": "rea_import", "detail": format!("facts derived by CompareGraph from REA records (accessibility roles and names, screenshot viewport); each cites REA's evidence id; bundle sha256 {sha}") })];
    match &version {
        None => set_lims.push(json!({ "code": "rea_version_unknown", "detail": "no --rea-version and no REA found here; the bundle itself names no REA release" })),
        Some(v) if major(v) != major(REA_TESTED) => set_lims.push(json!({ "code": "rea_version_untested", "detail": format!("REA {v}; the importer was tested with {REA_TESTED}") })),
        _ => {}
    }
    let records = b["records"].as_array().cloned().unwrap_or_default();
    let shots: Vec<&Value> = records.iter().filter(|r| r["predicate_type"] == "rea.web-screenshot").collect();
    let shot_for = |u: &str| shots.iter().copied().filter(|s| url_of(s).as_deref() == Some(u)).max_by(|a, b| a["normalized_result"]["captured_at"].as_str().cmp(&b["normalized_result"]["captured_at"].as_str()));
    // per (item, page, viewport) the latest inspection is the one read; an earlier one is listed as superseded
    let mut latest: BTreeMap<(String, String, String), (String, String)> = BTreeMap::new();
    // the key prefix: the page type when one is given or a page-types rule matches the URL (`market-binary`), else
    // `<page>.<viewport>` as before; the third part is the viewport, or `typed`
    let place = |r: &Value| -> Option<(String, String, String)> {
        let u = url_of(r)?;
        let item = item_of(&u)?;
        if let Some(t) = o.page_type.map(String::from).or_else(|| crate::anatomy::type_of(&type_rules, &item, &u)) {
            return Some((item, t, "typed".into()));
        }
        let vp = shot_for(&u).and_then(viewport_of).unwrap_or_else(|| "-".into());
        Some((item, o.page.map(slug).unwrap_or_else(|| page_of(&u)), vp))
    };
    let prefix = |k: &(String, String, String)| if k.2 == "typed" { k.1.clone() } else { format!("{}.{}", k.1, k.2) };
    for r in records.iter().filter(|r| r["predicate_type"] == "rea.web-page-inspection") {
        if let Some(k) = place(r) {
            let at = r["normalized_result"]["capture_window"]["ended_at"].as_str().unwrap_or("").to_string();
            let id = r["evidence_id"].as_str().unwrap_or("").to_string();
            if latest.get(&k).is_none_or(|(a, i)| (a.as_str(), i.as_str()) < (at.as_str(), id.as_str())) {
                latest.insert(k, (at, id));
            }
        }
    }
    let mut by_facet: BTreeMap<(String, &'static str), Vec<Value>> = BTreeMap::new();
    let mut rows: Vec<Value> = vec![];
    let mut used_shots: BTreeSet<String> = BTreeSet::new();
    for r in &records {
        let pt = r["predicate_type"].as_str().unwrap_or("");
        let id = r["evidence_id"].as_str().unwrap_or("").to_string();
        let url = url_of(r);
        let (mapped, n, reason) = match pt {
            "rea.web-page-inspection" => match place(r) {
                None => (false, 0, json!(format!("origin {} is not assigned to a subject (--origin ORIGIN=ITEM, or --item for all)", url.as_deref().map(origin_of).unwrap_or_else(|| "(none)".into())))),
                Some(k) if latest.get(&k).is_some_and(|(_, i)| *i != id) => (false, 0, json!(format!("superseded by {} (a later inspection of {} {} {})", latest[&k].1, k.0, k.1, k.2))),
                Some(k) => {
                let (item, pre) = (k.0.clone(), prefix(&k));
                let u = url.clone().unwrap_or_default();
                let shot = shot_for(&u);
                let fs = page_facts(r, &pre, shot);
                if let Some(s) = shot {
                    let sid = s["evidence_id"].as_str().unwrap_or("").to_string();
                    used_shots.insert(sid.clone());
                    let at = s["normalized_result"]["captured_at"].clone();
                    let mut l = limitations_of(s);
                    l.extend(limitations_of(r).into_iter().filter(|x| x["code"] != "rea"));
                    by_facet.entry((item.clone(), "layout")).or_default().push(json!({ "key": format!("{pre}.viewport"), "value": viewport_of(s).unwrap_or_else(|| "-".into()), "confidence": s["confidence"], "authority": s["authority"], "at": at,
                        "evidence": [ { "ref": format!("rea:{sid}"), "at": at, "what": "rea.web-screenshot" } ], "note": "the viewport REA's screenshot captured", "limitations": l }));
                }
                let n = fs.len();
                for (f, x) in fs {
                    by_facet.entry((item.clone(), f)).or_default().push(x);
                }
                (true, n, json!(format!("subject {item}, keys {pre}.*")))
                }
            },
            "rea.web-screenshot" => (true, 0, json!("cited as evidence by the facts of its page (viewport)")),
            "rea.analysis-view" => (false, 0, json!(format!("a view of {}: its facts come from that record", r["normalized_result"]["parent_evidence_id"].as_str().unwrap_or("its parent")))),
            "rea.browser-target-list" => (false, 0, json!("a list of browser targets: no subject facts")),
            other => (false, 0, json!(format!("no mapping for {other} in this CompareGraph version; the record is listed, never dropped"))),
        };
        rows.push(json!({ "evidence_id": id, "predicate_type": pt, "operation": r["operation"], "provider": r["provider"], "confidence": r["confidence"], "authority": r["authority"],
                          "url": url, "evidence_links": r["evidence_links"], "limitations": r["limitations"].as_array().map_or(0, Vec::len), "mapped": mapped, "facts": n, "reason": reason }));
    }
    // a screenshot no inspection of its page used is still evidence, of nothing derived here
    for row in rows.iter_mut().filter(|x| x["predicate_type"] == "rea.web-screenshot") {
        if !used_shots.contains(row["evidence_id"].as_str().unwrap_or("")) {
            row["mapped"] = json!(false);
            row["reason"] = json!("no page inspection of the same URL in the bundle: nothing to attach it to");
        }
    }
    let dir = folder(root, rr);
    let fd = facts_dir(&dir);
    let who = o.item.map(|i| format!(" --item {i}")).unwrap_or_default() + &o.origins.iter().map(|x| format!(" --origin {x}")).collect::<String>() + &o.page_type.map(|t| format!(" --page-type {t}")).unwrap_or_default() + &o.viewport.map(|v| format!(" --viewport {v}")).unwrap_or_default();
    let repro = format!("comparegraph checks import-rea {}{who} --by {}", o.bundle.to_string_lossy().replace('\\', "/"), o.by);
    let source = json!({ "kind": "rea-import", "file": o.bundle.to_string_lossy().replace('\\', "/"), "sha256": sha, "evidence_format": fmt, "rea_version": version, "provider": "rea" });
    let mut sets = vec![];
    let items: Vec<String> = by_facet.keys().map(|k| k.0.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    for ((item, facet), fs) in by_facet {
        let round = match o.round {
            Some("next") | None => facts::next_round(&fd, &item, facet),
            Some(n) => n.parse::<u32>().ok().filter(|n| *n >= 1).ok_or_else(|| bad(format!("--round `{n}` is a number from 1 or `next`")))?,
        };
        let norm: Vec<Value> = fs
            .iter()
            .map(|f| {
                let mut f = f.clone();
                if let Some(v) = o.viewport {
                    f["viewport"] = json!(v);
                }
                norm_fact(&item, facet, &f, &date, "external-service")
            })
            .collect::<Result<_>>()?;
        sets.push(write_set(&fd, &item, facet, o.tag, round, &date, o.by, source.clone(), &repro, norm, set_lims.clone(), o.rerun, o.dry_run)?);
    }
    let mut lims = set_lims.clone();
    if sets.is_empty() {
        lims.push(json!({ "code": "no_mappable_records", "detail": "no record of this bundle maps to a fact (a page inspection is needed); every record is listed in `records`" }));
    }
    let manifest = json!({
        "schema": IMPORT_SCHEMA, "items": items, "item": o.item, "origins": o.origins, "tag": o.tag, "date": date, "imported_at": comparegraph_core::store::now_iso(), "by": o.by,
        "bundle": { "file": o.bundle.to_string_lossy().replace('\\', "/"), "sha256": sha, "bytes": bytes.len() },
        "evidence_format": fmt, "rea_version": version, "rea_version_source": source_label(&version, vsource), "rea_tested": REA_TESTED,
        "providers": b["providers"], "unknowns": b["unknowns"].as_array().map_or(0, Vec::len),
        "records": rows, "sets": sets, "reproduce": repro, "limitations": lims, "page_type": o.page_type, "page_types": type_rules,
    });
    let p = crate::evidence::evidence_dir(&dir).join("rea").join(format!("{sha}-{}.json", if items.is_empty() { "none".to_string() } else { items.join("+") }));
    let status = if p.is_file() { "unchanged" } else { "new" };
    if !o.dry_run && status == "new" {
        comparegraph_core::fsio::write_verified(&p, format!("{}\n", serde_json::to_string_pretty(&manifest).unwrap()).as_bytes())?;
    }
    Ok(json!({ "dry_run": o.dry_run, "manifest_status": status, "manifest_path": p.to_string_lossy().replace('\\', "/"), "manifest": manifest, "sets": manifest["sets"].clone() }))
}

fn source_label(v: &Option<String>, s: &str) -> Value {
    if v.is_some() {
        json!(s)
    } else {
        Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_names_and_slugs() {
        assert_eq!(page_of("http://localhost:8080/shop/explore"), "explore");
        assert_eq!(page_of("http://localhost:5982/"), "home");
        assert_eq!(page_of("https://ex.com/a/b?x=1#y"), "b");
        assert_eq!(slug("Main Menu!"), "main-menu");
        assert_eq!(major("v7.2.0"), "7");
    }
    #[test]
    fn header_links_keep_their_targets_in_dom_order() {
        let n = json!({
            "dom": { "nodes": [
                { "index": 0, "node_name": "#document", "parent_index": -1 },
                { "index": 1, "node_name": "BODY", "parent_index": 0 },
                { "index": 2, "node_name": "HEADER", "parent_index": 1 },
                { "index": 3, "node_name": "A", "parent_index": 2 },
                { "index": 4, "node_name": "NAV", "parent_index": 2 },
                { "index": 5, "node_name": "A", "parent_index": 4 },
                { "index": 6, "node_name": "BUTTON", "parent_index": 4 },
                { "index": 7, "node_name": "A", "parent_index": 4 },
                { "index": 8, "node_name": "A", "parent_index": 1 }
            ] },
            "metadata": { "dom_urls": [
                { "attribute": "href", "node_index": 3, "url": "https://site.example/" },
                { "attribute": "href", "node_index": 5, "url": "https://site.example/markets" },
                { "attribute": "src", "node_index": 6, "url": "https://site.example/x.png" },
                { "attribute": "href", "node_index": 8, "url": "https://site.example/footer" }
            ] }
        });
        let t = header_targets(&n, "https://site.example/page").unwrap();
        assert_eq!(t, vec![json!("/"), json!("/markets"), Value::Null], "the anchor outside <header> is left out; one without a URL is null");
        assert!(header_targets(&json!({}), "https://site.example/").is_none());
        // names align with hrefs past a hidden anchor: a name word in the path wins, else the next href
        let names: Vec<String> = ["Site logo", "Trending", "Combos", "Breaking"].iter().map(|s| s.to_string()).collect();
        let hrefs = vec![json!("/"), Value::Null, json!("/"), json!("/combos"), json!("/hidden-menu"), json!("/breaking")];
        let p = pair_links(&names, &hrefs);
        let t: Vec<&str> = p.iter().map(|x| x["target"].as_str().unwrap()).collect();
        assert_eq!(t, ["/", "/", "/combos", "/breaking"]);
        assert_eq!(p[3]["matched"], "name in path");
    }
    #[test]
    fn an_unknown_format_is_refused_by_name() {
        let e = check_bundle(&json!({ "evidence_format": 9, "records": [] }), Path::new("b.json")).unwrap_err().to_string();
        assert!(e.contains("evidence_format 9") && e.contains("known: 2"), "{e}");
        assert!(check_bundle(&json!({ "records": [] }), Path::new("b.json")).is_err());
        assert!(check_bundle(&json!({ "evidence_format": 2, "records": [ { "evidence_id": "ev_x" } ] }), Path::new("b.json")).is_err());
    }
}
