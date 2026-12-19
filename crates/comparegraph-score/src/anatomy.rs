//! Page anatomy (the `anatomy` facet): what sections a page type has, in what order, and how each behaves where the
//! accessibility tree shows it. Not to make two products identical: to put their structure side by side, with the differences
//! kept on purpose marked (`facts deliberate`).
//!
//! Why a facet of its own and not more keys under `layout`: a facet's latest set replaces the previous one as a whole, so
//! anatomy keys under `layout` would tie every layout re-import to an anatomy derivation and back; a separate facet keeps the
//! old layout keys and sets untouched, and its comparison (order, groups, presence) is its own (one entry in `FACETS` and
//! [`summary`]).
//!
//! Page types: `facts page-type --pattern P --type T [--item I]` appends to `facts/page-types.jsonl` (a later line for the
//! same pattern and item wins; `--type -` withdraws). `checks import-rea` keys the facts of a page whose URL matches a pattern
//! `<type>.<fact>`, so a reference's `/event/...` page and our `/item/...` page align; a page no pattern matches keeps its
//! `<page>.<viewport>.` keys.
//!
//! Derivation, from a REA page inspection's accessibility tree (roles, names, states, parents), in document order: a section is
//! found by a marker (a heading, tab, button, disclosure, text or control group with a known name or shape); markers that are
//! tabs of one tab list, or headings wrapping a button under one parent, form one slot (`rules|context`). A section not found
//! is `present: false`, `derived`, with a limitation: it may load later, behind a click, or under another name.
use crate::reviews::{bad, folder};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const PAGE_TYPES: [&str; 11] = ["home", "category", "event", "market-binary", "market-multi", "market-ladder", "market-timed", "sports-game", "search", "leaderboard", "profile"];
/// The sections looked for, in no particular order (the page's order is what is observed).
pub const SECTIONS: [&str; 16] = ["title", "chance", "chart", "outcomes", "markets", "ticket", "order-book", "rules", "context", "comments", "holders", "positions", "activity", "faq", "related", "perps"];

pub fn limitations() -> Vec<Value> {
    vec![
        json!({ "code": "passive_inspection", "detail": "passive inspection: no geometry, no scrolling, no clicks; order is the accessibility tree's document order, not the visual position (a side column such as the ticket appears where it sits in the DOM)" }),
        json!({ "code": "names_only", "detail": "sections are recognised by accessible names and roles; a section under another name, rendered after a click or a scroll, or only to a signed-in user, is not seen" }),
    ]
}

/// `*` matches any run of characters; nothing else is special.
pub fn glob(pat: &str, s: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !s.starts_with(first) || s.len() < first.len() + last.len() || !s.ends_with(last) {
        return false;
    }
    let mut rest = &s[first.len()..s.len() - last.len()];
    for p in &parts[1..parts.len() - 1] {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    true
}

fn types_path(root: &Path, rr: Option<&Path>) -> std::path::PathBuf {
    crate::facts::facts_dir(&folder(root, rr)).join("page-types.jsonl")
}

/// `facts page-type --pattern P --type T [--item I] --by W`: append a URL pattern -> page type rule (`--type -` withdraws).
pub fn add_type(root: &Path, rr: Option<&Path>, pattern: &str, ty: &str, item: Option<&str>, by: &str) -> Result<Value, comparegraph_core::error::AppError> {
    if pattern.trim().is_empty() || pattern.contains(char::is_whitespace) || by.trim().is_empty() {
        return Err(bad("give --pattern (a URL with `*`, no spaces), --type and --by"));
    }
    if ty != "-" && !PAGE_TYPES.contains(&ty) {
        return Err(bad(format!("--type `{ty}` is one of {} (or `-` to withdraw)", PAGE_TYPES.join(", "))));
    }
    if let Some(i) = item.filter(|i| !crate::review::token_ok(i)) {
        return Err(bad(format!("--item `{i}` is [a-z0-9_-]")));
    }
    let p = types_path(root, rr);
    let mut lines = std::fs::read_to_string(&p).unwrap_or_default();
    let row = json!({ "pattern": pattern, "type": if ty == "-" { Value::Null } else { json!(ty) }, "item": item, "by": by, "at": comparegraph_core::store::now_iso() });
    lines += &format!("{row}\n");
    comparegraph_core::fsio::write_verified(&p, lines.as_bytes())?;
    Ok(row)
}

/// The rules in force, in the order first recorded (a later line for the same pattern and item replaces the earlier one).
pub fn types(fd: &Path) -> Vec<Value> {
    let mut order: Vec<(String, String)> = vec![];
    let mut m: BTreeMap<(String, String), Value> = BTreeMap::new();
    for l in std::fs::read_to_string(fd.join("page-types.jsonl")).unwrap_or_default().lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            let k = (v["pattern"].as_str().unwrap_or("").to_string(), v["item"].as_str().unwrap_or("*").to_string());
            if v["type"].is_null() {
                m.remove(&k);
            } else {
                if !order.contains(&k) {
                    order.push(k.clone());
                }
                m.insert(k, v);
            }
        }
    }
    order.into_iter().filter_map(|k| m.remove(&k)).collect()
}

pub fn list_types(root: &Path, rr: Option<&Path>) -> Value {
    json!({ "items": types(&crate::facts::facts_dir(&folder(root, rr))), "types": PAGE_TYPES })
}

/// The page type of a URL for a subject: the first rule of that subject (or of every subject) whose pattern matches the URL
/// without its query and fragment.
pub fn type_of(rules: &[Value], item: &str, url: &str) -> Option<String> {
    let u = url.split(['?', '#']).next().unwrap_or(url);
    rules
        .iter()
        .filter(|r| r["item"].is_null() || r["item"] == item)
        .find(|r| glob(r["pattern"].as_str().unwrap_or(""), u))
        .and_then(|r| r["type"].as_str().map(String::from))
}

struct T<'a> {
    nodes: Vec<&'a Value>,
    /// document order: indices of live nodes (ignored nodes passed through)
    order: Vec<usize>,
    parent: Vec<Option<usize>>,
    kids: Vec<Vec<usize>>,
}

impl<'a> T<'a> {
    fn new(nodes: &'a [Value]) -> Self {
        let nodes: Vec<&Value> = nodes.iter().collect();
        let ix: BTreeMap<&str, usize> = nodes.iter().enumerate().filter_map(|(i, n)| n["node_id"].as_str().map(|s| (s, i))).collect();
        let parent: Vec<Option<usize>> = nodes.iter().map(|n| n["parent_id"].as_str().and_then(|p| ix.get(p).copied())).collect();
        let mut kids = vec![vec![]; nodes.len()];
        let mut roots = vec![];
        for (i, p) in parent.iter().enumerate() {
            match p {
                Some(p) => kids[*p].push(i),
                None => roots.push(i),
            }
        }
        let mut order = vec![];
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        let mut seen = vec![false; nodes.len()];
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            if nodes[i]["ignored"] != true {
                order.push(i);
            }
            stack.extend(kids[i].iter().rev());
        }
        T { nodes, order, parent, kids }
    }
    fn role(&self, i: usize) -> &str {
        self.nodes[i]["role"].as_str().unwrap_or("")
    }
    fn name(&self, i: usize) -> &str {
        self.nodes[i]["name"].as_str().unwrap_or("").trim()
    }
    fn state(&self, i: usize, s: &str) -> bool {
        self.nodes[i]["states"].as_array().into_iter().flatten().any(|x| x["name"] == s && (x["value"] == true || x["value"] == "true"))
    }
    fn under(&self, i: usize, role: &str) -> bool {
        let mut p = self.parent[i];
        while let Some(x) = p {
            if self.role(x) == role && self.nodes[x]["ignored"] != true {
                return true;
            }
            p = self.parent[x];
        }
        false
    }
    /// The live nodes under `i`, in document order.
    fn desc(&self, i: usize) -> Vec<usize> {
        let mut out = vec![];
        let mut stack: Vec<usize> = self.kids[i].iter().rev().copied().collect();
        while let Some(x) = stack.pop() {
            if self.nodes[x]["ignored"] != true {
                out.push(x);
            }
            stack.extend(self.kids[x].iter().rev());
        }
        out
    }
    /// The nearest live ancestor.
    fn live_parent(&self, i: usize) -> Option<usize> {
        let mut p = self.parent[i];
        while let Some(x) = p {
            if self.nodes[x]["ignored"] != true {
                return Some(x);
            }
            p = self.parent[x];
        }
        None
    }
}

const RANGES: [&str; 14] = ["1h", "6h", "12h", "1d", "1w", "1m", "3m", "6m", "1y", "ytd", "all", "max", "5m", "15m"];
const CONTROL: [&str; 7] = ["tab", "button", "radio", "link", "DisclosureTriangle", "menuitem", "checkbox"];

fn lc(s: &str) -> String {
    s.to_lowercase()
}
fn is_pct(s: &str) -> bool {
    let t = s.trim();
    t.ends_with('%') && t.len() > 1 && t[..t.len() - 1].trim_start_matches(['<', '>']).chars().all(|c| c.is_ascii_digit() || c == '.')
}
fn starts_word(name: &str, words: &[&str]) -> bool {
    let n = lc(name);
    words.iter().any(|w| n == *w || n.starts_with(&format!("{w} ")) || n.starts_with(&format!("{w}(")))
}

/// One marker: the node that shows a section, and what kind of control it is.
#[derive(Clone)]
struct Mark {
    section: &'static str,
    node: usize,
    pos: usize,
    control: &'static str,
    /// the slot key: markers with the same key and adjacent are one slot (tabs of one list, tab-like headings of one parent)
    group: Option<usize>,
}

fn control_of(t: &T, i: usize) -> &'static str {
    match t.role(i) {
        "tab" => "tab",
        "DisclosureTriangle" => "disclosure",
        "button" if t.state(i, "expanded") || t.nodes[i]["states"].as_array().into_iter().flatten().any(|s| s["name"] == "expanded") => "disclosure",
        "button" => "button",
        "heading" if t.kids[i].iter().any(|k| t.role(*k) == "button") => "tab-heading",
        "heading" => "heading",
        "region" => "region",
        "link" => "link",
        _ => "text",
    }
}

/// The sections of one page: markers in document order. The first marker of a section wins.
fn marks(t: &T) -> Vec<Mark> {
    let mut out: Vec<Mark> = vec![];
    let mut have: BTreeSet<&str> = BTreeSet::new();
    let mut title_done = false;
    let mut cents = 0usize;
    let mut cents_first: Option<(usize, usize)> = None;
    for (pos, &i) in t.order.iter().enumerate() {
        let role = t.role(i);
        let name = t.name(i);
        let n = lc(name);
        let in_main = t.under(i, "main") || role == "main";
        let in_foot = t.under(i, "contentinfo");
        let in_head = t.under(i, "banner") || t.under(i, "navigation");
        let add = |s: &'static str, node: usize, control: &'static str, group: Option<usize>, out: &mut Vec<Mark>, have: &mut BTreeSet<&'static str>| {
            if have.insert(s) {
                out.push(Mark { section: s, node, pos, control, group });
            }
        };
        if in_foot || in_head {
            continue;
        }
        let tab_group = |t: &T, i: usize| -> Option<usize> {
            match control_of(t, i) {
                "tab" | "tab-heading" => t.live_parent(i),
                _ => None,
            }
        };
        // a heading that only wraps its button is one marker, at the heading
        if role == "button" && t.live_parent(i).is_some_and(|p| t.role(p) == "heading" && lc(t.name(p)) == n) {
            continue;
        }
        if role == "heading" && in_main && !title_done {
            title_done = true;
            add("title", i, "heading", None, &mut out, &mut have);
            continue;
        }
        if role == "StaticText" && in_main && (n == "chance" || n.starts_with("chance ") || n.ends_with("% chance") || n.contains("% chance ")) {
            add("chance", i, "text", None, &mut out, &mut have);
        }
        if ["tablist", "group", "radiogroup"].contains(&role) {
            let ctl: Vec<String> = t.kids[i].iter().filter(|k| CONTROL.contains(&t.role(**k))).map(|k| lc(t.name(*k))).collect();
            if ctl.len() >= 3 && ctl.iter().filter(|c| RANGES.contains(&c.as_str())).count() * 10 >= ctl.len() * 6 {
                add("chart", i, "range-control", None, &mut out, &mut have);
                continue;
            }
        }
        let is_ctl = CONTROL.contains(&role) || role == "heading" || role == "region";
        if is_ctl {
            let g = tab_group(t, i);
            let c = control_of(t, i);
            if n == "order book" {
                add("order-book", i, c, None, &mut out, &mut have);
            } else if starts_word(name, &["rules", "resolution", "rules summary"]) && role != "link" {
                add("rules", i, c, g, &mut out, &mut have);
            } else if ["market context", "context", "analysis", "about", "about this market"].contains(&n.as_str()) && role != "link" {
                add("context", i, c, g, &mut out, &mut have);
            } else if starts_word(name, &["comments", "discussion"]) && role != "link" {
                add("comments", i, c, g, &mut out, &mut have);
            } else if (n == "top holders" || n == "holders") && role != "checkbox" {
                add("holders", i, c, g, &mut out, &mut have);
            } else if n == "positions" {
                add("positions", i, c, g, &mut out, &mut have);
            } else if n == "activity" {
                add("activity", i, c, g, &mut out, &mut have);
            } else if (n == "frequently asked questions" || n == "faq") && role == "heading" {
                add("faq", i, c, None, &mut out, &mut have);
            } else if (role == "heading" || role == "region") && (n == "related" || n.starts_with("related ") || n.starts_with("more ") || n.starts_with("similar") || n == "you may also like") {
                add("related", i, c, None, &mut out, &mut have);
            } else if role == "button" && n == "all" && !in_main && have.contains("ticket") {
                add("related", i, "chips", None, &mut out, &mut have);
            } else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w == "perps") {
                add("perps", i, c, None, &mut out, &mut have);
            } else if role == "button" && n.starts_with("buy yes") && in_main {
                add("outcomes", i, "row", None, &mut out, &mut have);
            } else if (role == "button" || role == "radio") && name.ends_with('¢') && in_main && !have.contains("outcomes") {
                cents += 1;
                cents_first.get_or_insert((i, pos));
                if cents >= 2 {
                    let (f, p) = cents_first.unwrap();
                    if have.insert("outcomes") {
                        out.push(Mark { section: "outcomes", node: f, pos: p, control: "row", group: None });
                    }
                }
            } else if (role == "region" && n == "your call") || (role == "radiogroup" && n == "side") {
                add("ticket", i, if role == "region" { "region" } else { "radiogroup" }, None, &mut out, &mut have);
            }
        }
        if role == "radiogroup" && n == "side" {
            add("ticket", i, "radiogroup", None, &mut out, &mut have);
        }
        if (role == "textbox" || role == "spinbutton") && (n == "amount" || n.contains("to spend") || n == "shares") {
            add("ticket", i, "input", None, &mut out, &mut have);
        }
        if role == "table" && in_main && (n.starts_with("options") || n.starts_with("outcomes")) {
            add("outcomes", i, "table", None, &mut out, &mut have);
        }
        if role == "list" && in_main {
            let qs = t.kids[i].iter().flat_map(|k| std::iter::once(*k).chain(t.desc(*k))).filter(|x| t.role(*x) == "link" && t.name(*x).ends_with('?')).count();
            if qs >= 2 && !have.contains("related") {
                add("markets", i, "list", None, &mut out, &mut have);
            }
        }
    }
    out.sort_by_key(|m| m.pos);
    out
}

/// Slots: adjacent markers of one tab group share a slot (`rules|context`).
fn slots(ms: &[Mark]) -> Vec<Vec<Mark>> {
    let mut out: Vec<Vec<Mark>> = vec![];
    for m in ms {
        match out.last_mut() {
            Some(last) if m.group.is_some() && last.last().is_some_and(|l| l.group == m.group) => last.push(m.clone()),
            _ => out.push(vec![m.clone()]),
        }
    }
    out
}

/// One derived property: key suffix, value, `observed` or `derived`, a note.
pub struct Prop {
    pub key: String,
    pub value: Value,
    pub derived: bool,
    pub note: String,
}

fn p(key: String, value: Value, derived: bool, note: &str) -> Prop {
    Prop { key, value, derived, note: note.into() }
}

/// The anatomy of one page from its accessibility nodes: `sections`, `<section>.present` for every known section, and the
/// properties of the sections found.
pub fn derive(nodes: &[Value]) -> Vec<Prop> {
    let t = T::new(nodes);
    let ms = marks(&t);
    let sl = slots(&ms);
    let mut out = vec![];
    let order: Vec<String> = sl.iter().map(|s| s.iter().map(|m| m.section).collect::<Vec<_>>().join("|")).collect();
    out.push(p("sections".into(), json!(order), true, "the sections found, in document order; `a|b` are tabs of one group"));
    let found: BTreeMap<&str, &Mark> = ms.iter().map(|m| (m.section, m)).collect();
    for s in SECTIONS {
        let note = match found.get(s) {
            Some(m) => format!("found at a {} named \"{}\"", t.role(m.node), crate::facts::short(&json!(t.name(m.node)))),
            None => "not found in the accessibility tree of this capture (absence is derived, not observed)".into(),
        };
        out.push(Prop { key: format!("{s}.present"), value: json!(found.contains_key(s)), derived: !found.contains_key(s), note });
    }
    // a section's region: from its slot's first marker to the next slot's first marker, in document order
    let pos_of: BTreeMap<usize, usize> = t.order.iter().enumerate().map(|(p, i)| (*i, p)).collect();
    let region = |s: &str| -> Vec<usize> {
        let k = match sl.iter().position(|g| g.iter().any(|m| m.section == s)) {
            Some(k) => k,
            None => return vec![],
        };
        let from = sl[k][0].pos;
        let to = sl.get(k + 1).map(|g| g[0].pos).unwrap_or(t.order.len());
        t.order[from..to].iter().copied().filter(|x| !t.under(*x, "contentinfo")).collect()
    };
    let names = |xs: &[usize]| -> Vec<String> { xs.iter().map(|x| t.name(*x).to_string()).filter(|s| !s.is_empty()).collect() };
    for (s, m) in &found {
        out.push(p(format!("{s}.control"), json!(m.control), false, "the kind of control that shows the section (tab, tab-heading, disclosure, button, heading, region, ...)"));
        if m.control == "tab" {
            out.push(p(format!("{s}.selected_by_default"), json!(t.state(m.node, "selected")), false, "the tab is selected when the page opens"));
        }
    }
    if let Some(m) = found.get("chart") {
        let ctl: Vec<usize> = t.kids[m.node].iter().copied().filter(|k| CONTROL.contains(&t.role(*k))).collect();
        out.push(p("chart.ranges".into(), json!(names(&ctl)), false, "the range pills, in order"));
        let sel: Vec<String> = ctl.iter().filter(|k| t.state(**k, "selected") || t.state(**k, "pressed") || t.state(**k, "checked")).map(|k| t.name(*k).to_string()).collect();
        if sel.len() == 1 {
            out.push(p("chart.range_default".into(), json!(sel[0]), false, "the range selected when the page opens"));
        }
        // the chart: an image, SVG root or figure from the title to just after the range control; the one holding the most
        // percentage ticks (the outermost on a tie), else one whose name says "over time"
        let here = pos_of[&m.node];
        let title = found.get("title").map(|x| x.pos).unwrap_or(0).min(here);
        const BOX: [&str; 3] = ["image", "SvgRoot", "figure"];
        let near: Vec<usize> = t.order[title..(here + 20).min(t.order.len())].iter().copied().filter(|x| BOX.contains(&t.role(*x))).collect();
        let texts = |x: usize| -> Vec<String> { t.desc(x).into_iter().filter(|d| t.role(*d) == "StaticText").map(|d| t.name(d).to_string()).filter(|s| !s.is_empty()).collect() };
        let ticks = |x: usize| -> Vec<String> { texts(x).into_iter().filter(|s| is_pct(s)).collect() };
        let in_chart = |x: usize| BOX.iter().any(|b| t.under(x, b));
        let best = near.iter().copied().filter(|x| !ticks(*x).is_empty()).fold(None::<usize>, |acc, x| match acc {
            Some(a) if ticks(a).len() >= ticks(x).len() => Some(a),
            _ => Some(x),
        });
        if let Some(img) = best {
            out.push(p("chart.y_axis".into(), json!(ticks(img)), false, "percentage ticks inside the chart"));
            let xs: Vec<String> = texts(img).into_iter().filter(|s| !is_pct(s)).collect();
            if !xs.is_empty() {
                out.push(p("chart.x_axis".into(), json!(xs), false, "other labels inside the chart (time ticks)"));
            }
        } else if let Some(img) = near.iter().copied().find(|x| lc(t.name(*x)).contains("over time")) {
            out.push(p("chart.label".into(), json!(t.name(img)), false, "the chart's accessible name (no axis ticks in the tree)"));
        }
        // legend: an outcome name followed by a percentage, between the title and the chart control, outside the chart
        let span: Vec<usize> = t.order[title..here].iter().copied().filter(|x| t.role(*x) == "StaticText" && !t.name(*x).is_empty() && !in_chart(*x)).collect();
        let mut legend = vec![];
        for w in span.windows(2) {
            if !is_pct(t.name(w[0])) && is_pct(t.name(w[1])) && !lc(t.name(w[0])).contains("chance") {
                legend.push(t.name(w[0]).to_string());
            }
        }
        // one name-then-percentage pair is as likely an axis label as a legend: two or more are read as one
        if legend.len() >= 2 {
            out.push(p("chart.legend".into(), json!(legend), true, "names each followed by a percentage between the title and the chart: read as the legend"));
        }
    }
    if found.contains_key("title") {
        let r = region("title");
        let acts: Vec<String> = r.iter().copied().filter(|x| t.role(*x) == "button" && !t.name(*x).contains('¢')).map(|x| t.name(x).to_string()).filter(|s| !s.is_empty()).take(8).collect();
        out.push(p("title.actions".into(), json!(acts), false, "the buttons beside the title (share, favourite, embed, notify)"));
    }
    if found.contains_key("chance") {
        out.push(p("chance.label".into(), json!(t.name(found["chance"].node)), false, "the chance text"));
    }
    if found.contains_key("outcomes") {
        let r = region("outcomes");
        let rows = r.iter().filter(|x| t.role(**x) == "button" && lc(t.name(**x)).starts_with("buy yes")).count().max(r.iter().filter(|x| (t.role(**x) == "button" || t.role(**x) == "radio") && t.name(**x).ends_with('¢')).count());
        let rows = if found["outcomes"].control == "table" { r.iter().filter(|x| t.role(**x) == "cell").count() / t.desc(found["outcomes"].node).iter().filter(|x| t.role(**x) == "columnheader").count().max(1) } else { rows };
        out.push(p("outcomes.rows".into(), json!(rows), true, "outcome rows counted (buy buttons, priced buttons or table rows)"));
    }
    if found.contains_key("markets") {
        let m = found["markets"];
        let qs = t.desc(m.node).into_iter().filter(|x| t.role(*x) == "link" && t.name(*x).ends_with('?')).count();
        out.push(p("markets.count".into(), json!(qs), true, "questions listed (links ending in `?`)"));
    }
    if found.contains_key("ticket") {
        let m = found["ticket"];
        // the ticket's region: its container when it is one, else up to the next section
        let r: Vec<usize> = match t.role(m.node) {
            "region" | "complementary" => t.desc(m.node),
            _ => region("ticket"),
        };
        let r: Vec<usize> = if t.role(m.node) == "radiogroup" { region("ticket") } else { r };
        let landmark = if t.under(m.node, "complementary") {
            "complementary"
        } else if t.under(m.node, "main") {
            "main"
        } else {
            "outside main"
        };
        out.push(p("ticket.landmark".into(), json!(landmark), false, "where the ticket sits: in a complementary landmark, in main, or after main (a side column in the DOM)"));
        let first_word = |s: &str| s.split_whitespace().next().unwrap_or("").to_string();
        let side_group: Vec<usize> = r.iter().copied().filter(|x| t.role(*x) == "radiogroup" && lc(t.name(*x)) == "side").flat_map(|g| t.desc(g)).filter(|x| t.role(*x) == "radio").collect();
        if !side_group.is_empty() {
            out.push(p("ticket.sides".into(), json!(names(&side_group)), false, "the side switch (buy, sell)"));
        }
        let outc: Vec<String> = r
            .iter()
            .copied()
            .filter(|x| (t.role(*x) == "radio" && t.live_parent(*x).is_some_and(|g| lc(t.name(g)) == "outcome")) || (t.role(*x) == "button" && ["yes", "no"].contains(&lc(&first_word(t.name(*x))).as_str()) && t.name(*x).split_whitespace().count() > 1))
            .map(|x| first_word(t.name(x)))
            .collect();
        if !outc.is_empty() {
            out.push(p("ticket.outcomes".into(), json!(outc), false, "the outcome choices, prices left out"));
        }
        let presets: Vec<String> = r
            .iter()
            .copied()
            .filter(|x| t.role(*x) == "button")
            .map(|x| t.name(x).to_string())
            .filter(|s| {
                let l = lc(s);
                l == "max" || l.starts_with("+$") || l.starts_with('+') && l[1..].chars().next().is_some_and(|c| c.is_ascii_digit()) || l.split_once(' ').is_some_and(|(n, u)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && !u.is_empty() && u.chars().all(char::is_alphabetic))
            })
            .collect();
        out.push(p("ticket.presets".into(), json!(presets), false, "the amount presets, in order"));
        let input: Vec<String> = r.iter().copied().filter(|x| ["textbox", "spinbutton"].contains(&t.role(*x))).map(|x| t.name(x).to_string()).collect();
        if let Some(i) = input.first() {
            out.push(p("ticket.amount_input".into(), json!(i), false, "the amount field's name"));
        }
        let acts: Vec<String> = r
            .iter()
            .copied()
            .filter(|x| t.role(*x) == "button" && starts_word(t.name(*x), &["trade", "back", "buy", "sell", "place", "predict", "submit", "confirm"]))
            .map(|x| t.name(x).to_string())
            .collect();
        if let Some(a) = acts.last() {
            out.push(p("ticket.action".into(), json!(a), false, "the button that places the call or trade"));
        }
        let ot: Vec<String> = r.iter().copied().filter(|x| t.role(*x) == "button" && t.state(*x, "hasPopup") && ["market", "limit"].contains(&lc(t.name(*x)).as_str())).map(|x| t.name(x).to_string()).collect();
        out.push(p("ticket.order_types".into(), json!(ot), false, "an order-type menu (Market, Limit): limit orders are behind it"));
    }
    if found.contains_key("rules") {
        let r = region("rules");
        out.push(p("rules.resolution_source".into(), json!(r.iter().any(|x| lc(t.name(*x)).contains("resolution source") || (lc(t.name(found["rules"].node)).len() > 6 && found["rules"].control == "disclosure"))), false, "a resolution source is named in the rules (text \"Resolution Source\", or the source in the disclosure's label)"));
        out.push(p("rules.show_more".into(), json!(r.iter().any(|x| t.role(*x) == "button" && lc(t.name(*x)) == "show more")), false, "the rules text is cut with a Show more button"));
    }
    if found.contains_key("comments") {
        let m = found["comments"];
        let digits: String = t.name(m.node).chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(d) = digits.parse::<u64>() {
            out.push(p("comments.count_in_label".into(), json!(d), false, "the comment count shown in the label"));
        }
        let r = region("comments");
        let comp: Option<String> = r.iter().copied().find(|x| t.role(*x) == "textbox" && lc(t.name(*x)).contains("comment")).map(|x| t.name(x).to_string());
        out.push(p("comments.composer".into(), comp.map(|c| json!(c)).unwrap_or(json!(false)), comp_none_derived(&r, &t), "the comment box's placeholder (false when no box was in the tree: signed out, or behind the tab)"));
        if let Some(post) = r.iter().copied().find(|x| t.role(*x) == "button" && lc(t.name(*x)) == "post") {
            out.push(p("comments.post_disabled_when_empty".into(), json!(t.state(post, "disabled")), false, "the Post button is disabled while the box is empty"));
        }
        let sort: Vec<String> = r.iter().copied().filter(|x| t.role(*x) == "button" && ["newest", "oldest", "top", "popular", "most liked"].contains(&lc(t.name(*x)).as_str())).map(|x| t.name(x).to_string()).collect();
        out.push(p("comments.sort".into(), json!(sort), false, "the sort control"));
        if r.iter().any(|x| t.role(*x) == "checkbox" && lc(t.name(*x)) == "holders") {
            out.push(p("comments.holders_filter".into(), json!(true), false, "a Holders-only filter on comments"));
        }
    }
    if found.contains_key("faq") {
        let r = region("faq");
        let qs: Vec<usize> = r.iter().copied().filter(|x| t.role(*x) == "heading" && t.name(*x).ends_with('?')).collect();
        out.push(p("faq.questions".into(), json!(qs.len()), true, "question headings counted"));
        out.push(p("faq.expandable".into(), json!(qs.iter().any(|q| t.kids[*q].iter().any(|k| t.role(*k) == "button"))), false, "each question is a button (opens its answer)"));
    }
    if found.contains_key("related") {
        let m = found["related"];
        let r: Vec<usize> = if t.role(m.node) == "region" { t.desc(m.node) } else { region("related") }.into_iter().filter(|x| !t.under(*x, "contentinfo")).collect();
        out.push(p("related.items".into(), json!(r.iter().filter(|x| t.role(**x) == "link").count()), true, "links in the related section"));
        let chips: Vec<String> = r.iter().copied().filter(|x| t.role(*x) == "button").map(|x| t.name(x).to_string()).take(8).collect();
        if !chips.is_empty() {
            out.push(p("related.filters".into(), json!(chips), false, "filter chips over the related list"));
        }
    }
    out
}

fn comp_none_derived(r: &[usize], t: &T) -> bool {
    !r.iter().any(|x| t.role(*x) == "textbox")
}

fn order_line(v: &Value) -> String {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" → ")).unwrap_or_else(|| "-".into())
}

/// Per page type present on either side: both orders, what only one has, the pairs in another order, the differing
/// properties, and the deliberate notes (from the compared rows).
pub fn summary(all: &[Value]) -> Vec<Value> {
    // one summary per page type and viewport (a `sections` fact may be given per viewport); the state-less rows of a viewport
    let mut types: BTreeSet<(String, Option<String>)> = BTreeSet::new();
    for r in all {
        if let Some(k) = r["key"].as_str().and_then(|k| k.strip_suffix(".sections")) {
            types.insert((k.to_string(), r["viewport"].as_str().map(String::from)));
        }
    }
    let mut out = vec![];
    for (ty, vp) in types {
        let vp = json!(vp);
        let rows: Vec<Value> = all.iter().filter(|r| r["viewport"] == vp || r["viewport"].is_null()).cloned().collect();
        let rows = rows.as_slice();
        let get = |k: &str| rows.iter().find(|r| r["key"] == k && r["viewport"] == vp).or_else(|| rows.iter().find(|r| r["key"] == k));
        let label = match vp.as_str() {
            Some(v) => format!("{ty}@{v}"),
            None => ty.clone(),
        };
        let row = get(&format!("{ty}.sections")).unwrap();
        let (ours, theirs) = (row["a"].clone(), row["b"].clone());
        let flat = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(Value::as_str).flat_map(|s| s.split('|').map(String::from)).collect() };
        let (fo, ft) = (flat(&ours), flat(&theirs));
        let slot_of = |v: &Value, s: &str| v.as_array().and_then(|a| a.iter().position(|x| x.as_str().is_some_and(|x| x.split('|').any(|y| y == s))));
        let mut sections = vec![];
        let mut only_t = BTreeSet::new();
        let mut only_o = BTreeSet::new();
        for s in SECTIONS {
            let pr = get(&format!("{ty}.{s}.present"));
            let (a, b) = (fo.iter().any(|x| x == s), ft.iter().any(|x| x == s));
            if !a && !b {
                continue;
            }
            let status = match pr.and_then(|r| r["status"].as_str()) {
                Some("deliberate") => "deliberate",
                _ if a && b => "both",
                _ if b => "only_theirs",
                _ => "only_ours",
            };
            if b && !a {
                only_t.insert(s);
            }
            if a && !b {
                only_o.insert(s);
            }
            // the properties of a section kept out on purpose are kept out with it
            let kept = (status == "deliberate").then(|| pr.map(|r| r["deliberate"]["reason"].clone())).flatten();
            let props: Vec<Value> = rows
                .iter()
                .filter(|r| r["key"].as_str().is_some_and(|k| k.starts_with(&format!("{ty}.{s}.")) && !k.ends_with(".present")) && r["status"] != "same")
                .map(|r| match &kept {
                    Some(why) if r["status"] != "deliberate" => json!({ "key": r["key"], "status": "deliberate", "ours": r["a"], "theirs": r["b"], "reason": why }),
                    _ => json!({ "key": r["key"], "status": r["status"], "ours": r["a"], "theirs": r["b"], "reason": r["deliberate"]["reason"] }),
                })
                .collect();
            sections.push(json!({ "section": s, "status": status, "theirs_slot": slot_of(&theirs, s).map(|x| x + 1), "ours_slot": slot_of(&ours, s).map(|x| x + 1),
                                  "reason": pr.and_then(|r| r["deliberate"]["reason"].as_str()), "properties": props }));
        }
        // order differences: two sections both sides have, in one order on one side and the other order on the other (or in
        // one slot on one side and apart on the other)
        let both: Vec<&String> = ft.iter().filter(|s| fo.contains(s)).collect();
        let mut diffs = vec![];
        for (i, x) in both.iter().enumerate() {
            for y in &both[i + 1..] {
                let (tx, ty_) = (slot_of(&theirs, x).unwrap(), slot_of(&theirs, y).unwrap());
                let (ox, oy) = (slot_of(&ours, x).unwrap(), slot_of(&ours, y).unwrap());
                let rel = |a: usize, b: usize| a.cmp(&b);
                if rel(tx, ty_) != rel(ox, oy) {
                    let say = |a: usize, b: usize| match a.cmp(&b) {
                        std::cmp::Ordering::Less => format!("{x} before {y}"),
                        std::cmp::Ordering::Greater => format!("{y} before {x}"),
                        std::cmp::Ordering::Equal => format!("{x}|{y} in one group"),
                    };
                    diffs.push(json!(format!("theirs {}; ours {}", say(tx, ty_), say(ox, oy))));
                }
            }
        }
        out.push(json!({ "page_type": label, "viewport": vp, "theirs": theirs, "ours": ours,
                         "order": format!("theirs: {}; ours: {}", order_line(&theirs), order_line(&ours)),
                         "only_theirs": only_t, "only_ours": only_o, "order_differences": diffs, "sections": sections }));
    }
    out
}

pub fn summary_text(a: &[Value]) -> String {
    let mut s = String::new();
    for x in a {
        s += &format!("\n### {}\n  theirs: {}\n  ours:   {}\n", x["page_type"].as_str().unwrap_or(""), order_line(&x["theirs"]), order_line(&x["ours"]));
        for (k, label) in [("only_theirs", "only theirs"), ("only_ours", "only ours")] {
            let v: Vec<&str> = x[k].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !v.is_empty() {
                s += &format!("  {label}: {}\n", v.join(", "));
            }
        }
        for d in x["order_differences"].as_array().into_iter().flatten() {
            s += &format!("  order: {}\n", d.as_str().unwrap_or(""));
        }
        for sec in x["sections"].as_array().into_iter().flatten() {
            if let Some(r) = sec["reason"].as_str() {
                s += &format!("  {}: deliberate (kept: {r})\n", sec["section"].as_str().unwrap_or(""));
            }
            for pr in sec["properties"].as_array().into_iter().flatten() {
                s += &format!(
                    "  {:<10} {}: ours {} | theirs {}{}\n",
                    pr["status"].as_str().unwrap_or(""),
                    pr["key"].as_str().unwrap_or("").split_once('.').map(|x| x.1).unwrap_or(""),
                    crate::facts::short(&pr["ours"]),
                    crate::facts::short(&pr["theirs"]),
                    pr["reason"].as_str().map(|r| format!("  (kept: {r})")).unwrap_or_default()
                );
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glob_matches_stars_only() {
        assert!(glob("*/item/g-*", "http://localhost:8080/item/g-river-7"));
        assert!(glob("https://x.com/event/a-*", "https://x.com/event/a-b"));
        assert!(!glob("https://x.com/event/a-*", "https://x.com/event/b"));
        assert!(glob("exact", "exact") && !glob("exact", "exactly"));
        assert!(glob("*.order-book.present", "market-binary.order-book.present"));
    }
    #[test]
    fn a_rule_for_one_subject_does_not_type_another() {
        let rules = vec![json!({ "pattern": "*/event/*", "type": "event", "item": "ref" }), json!({ "pattern": "*", "type": "home", "item": null })];
        assert_eq!(type_of(&rules, "ref", "https://r/event/x?y=1").as_deref(), Some("event"));
        assert_eq!(type_of(&rules, "ours", "https://r/event/x").as_deref(), Some("home"));
    }
    fn n(id: &str, parent: Option<&str>, role: &str, name: &str) -> Value {
        json!({ "node_id": id, "parent_id": parent, "role": role, "name": name, "ignored": false, "states": [] })
    }
    fn prop(ps: &[Prop], k: &str) -> Option<Value> {
        ps.iter().find(|p| p.key == k).map(|p| p.value.clone())
    }
    /// Seen on a real capture (2026-12-19): a region ran into the footer (48 related links), a one-tick axis was missed, and an
    /// axis month followed by a percentage was read as a legend.
    #[test]
    fn regions_stop_at_the_footer_one_tick_is_an_axis_and_one_pair_is_no_legend() {
        let nodes = vec![
            n("r", None, "RootWebArea", "p"),
            n("m", Some("r"), "main", ""),
            n("h", Some("m"), "heading", "Will it pass?"),
            n("c", Some("m"), "StaticText", "<1% chance"),
            n("d", Some("m"), "StaticText", "Dec"),
            n("dp", Some("m"), "StaticText", "100%"),
            n("i", Some("m"), "image", "Price chart"),
            n("it", Some("i"), "StaticText", "100%"),
            n("tl", Some("m"), "tablist", "Select chart window"),
            n("t1", Some("tl"), "tab", "1D"),
            n("t2", Some("tl"), "tab", "1W"),
            n("t3", Some("tl"), "tab", "ALL"),
            n("rel", Some("m"), "heading", "Related"),
            n("l1", Some("m"), "link", "Another?"),
            n("f", Some("r"), "contentinfo", ""),
            n("l2", Some("f"), "link", "Footer link"),
            n("l3", Some("f"), "link", "Footer link 2"),
        ];
        let ps = derive(&nodes);
        assert_eq!(prop(&ps, "related.items"), Some(json!(1)));
        assert_eq!(prop(&ps, "chart.y_axis"), Some(json!(["100%"])));
        assert_eq!(prop(&ps, "chart.legend"), None);
    }
    /// A real multi-outcome chart (2026-12-19): an SvgRoot with month and percentage ticks, dozens of nodes before the range
    /// tabs; the legend pairs come before it, with an empty text between them.
    #[test]
    fn an_svg_chart_far_from_its_range_tabs_gives_its_axes_and_the_legend() {
        let mut nodes = vec![n("r", None, "RootWebArea", "p"), n("m", Some("r"), "main", ""), n("h", Some("m"), "heading", "Nominee 2028")];
        for (i, (a, b)) in [("Ann", "22.8%"), ("Bo", "13.2%")].iter().enumerate() {
            nodes.push(n(&format!("a{i}"), Some("m"), "StaticText", a));
            nodes.push(n(&format!("e{i}"), Some("m"), "StaticText", " "));
            nodes.push(n(&format!("b{i}"), Some("m"), "StaticText", b));
        }
        nodes.push(n("svg", Some("m"), "SvgRoot", ""));
        for (i, t) in ["Jan", "Feb", "0%", "10%", "20%"].iter().enumerate() {
            nodes.push(n(&format!("g{i}"), Some("svg"), "generic", ""));
            nodes.push(n(&format!("s{i}"), Some(&format!("g{i}")), "StaticText", t));
        }
        for i in 0..80 {
            nodes.push(n(&format!("x{i}"), Some("m"), "InlineTextBox", ""));
        }
        nodes.push(n("tl", Some("m"), "tablist", "Select chart window"));
        for (i, t) in ["1D", "1W", "ALL"].iter().enumerate() {
            nodes.push(n(&format!("t{i}"), Some("tl"), "tab", t));
        }
        let ps = derive(&nodes);
        assert_eq!(prop(&ps, "chart.y_axis"), Some(json!(["0%", "10%", "20%"])));
        assert_eq!(prop(&ps, "chart.x_axis"), Some(json!(["Jan", "Feb"])));
        assert_eq!(prop(&ps, "chart.legend"), Some(json!(["Ann", "Bo"])));
    }
    #[test]
    fn percent_ticks() {
        assert!(is_pct("25%") && is_pct("<1%") && is_pct("0.9%") && !is_pct("%") && !is_pct("up 5%"));
    }
}
