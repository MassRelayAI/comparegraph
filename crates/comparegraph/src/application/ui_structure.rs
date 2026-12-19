//! `ui structure`, `ui structure-diff`, `ui flow-map`: the design copy (ui-design/1, `ui/<product>/design/*.json`) read as structure
//! (ui-structure/1), the same screen compared across viewports, two products compared, and the interaction graph rendered as one page.
//! Everything is derived from the snapshots' landmarks and geometry (domain/ui_design.rs); a capture that is missing is named, never guessed.
#![allow(clippy::result_large_err)] // serde_json::Value is larger with arbitrary_precision
use super::ui::need_token;
use super::{AppError, Result};
use crate::domain::ui_design::*;
use crate::domain::ui_graph::{GraphEdge, UiGraph, GRAPH_SCHEMA};
use crate::domain::Limitation;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// A design snapshot larger than this is not read (listed as invalid): a snapshot is every visible element, so it is far bigger than an evidence file.
pub const MAX_DESIGN_FILE: u64 = 32 << 20;
/// Screens and edges drawn in a flow map; the rest are counted, never silently dropped.
pub const MAX_FLOW_EDGES: usize = 400;

struct Loaded {
    snaps: Vec<(String, DesignSnapshot)>,
    invalid: Vec<String>,
}
fn load(root: &Path, product: &str, max_nodes: usize) -> Result<(Loaded, Vec<Limitation>)> {
    need_token("product", product)?;
    let dir = root.join("ui").join(product).join("design");
    let mut names: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".json")).collect(),
        Err(_) => return Err(AppError::NotFound(format!("`{product}` has no design copies: {} does not exist (capture with tools/ui/design-capture.mjs)", dir.display()))),
    };
    names.sort();
    let mut lim = vec![];
    if names.len() > max_nodes {
        lim.push(Limitation::new(
            "truncated",
            format!(
                "{} design file(s) found, {max_nodes} read (--max-nodes)",
                names.len()
            ),
        ));
        names.truncate(max_nodes);
    }
    let mut l = Loaded {
        snaps: vec![],
        invalid: vec![],
    };
    for n in names {
        let p = dir.join(&n);
        let rel = format!("{product}/design/{n}");
        let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        if size > MAX_DESIGN_FILE {
            l.invalid
                .push(format!("{rel}: larger than {MAX_DESIGN_FILE} bytes"));
            continue;
        }
        let parsed = std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<DesignSnapshot>(&t).map_err(|e| e.to_string()));
        match parsed {
            Ok(s) => {
                let pr = s.problems();
                if pr.is_empty() {
                    l.snaps.push((rel, s));
                } else {
                    l.invalid.push(format!("{rel}: {}", pr.join("; ")));
                }
            }
            Err(e) => l.invalid.push(format!("{rel}: {e}")),
        }
    }
    if !l.invalid.is_empty() {
        lim.push(Limitation::new(
            "invalid_evidence",
            format!(
                "{} design file(s) skipped: {}",
                l.invalid.len(),
                l.invalid
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        ));
    }
    Ok((l, lim))
}
fn lims(l: &[Limitation]) -> Value {
    serde_json::to_value(l).unwrap_or(Value::Null)
}
/// the narrowest and the widest capture of one screen (and seat): the pair whose structures are transitioned
fn pair<'a>(v: &[&'a DesignSnapshot]) -> Option<(&'a DesignSnapshot, &'a DesignSnapshot)> {
    let wide = v.iter().copied().filter(|s| !s.is_phone()).max_by(|a, b| {
        a.width
            .partial_cmp(&b.width)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let narrow = v.iter().copied().filter(|s| s.is_phone()).min_by(|a, b| {
        a.width
            .partial_cmp(&b.width)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    Some((wide, narrow))
}
fn by_screen<'a>(l: &'a Loaded, screen: Option<&str>) -> BTreeMap<String, Vec<&'a DesignSnapshot>> {
    let mut m: BTreeMap<String, Vec<&DesignSnapshot>> = BTreeMap::new();
    for (_, s) in &l.snaps {
        if screen.is_none_or(|x| x == s.screen) {
            m.entry(format!("{}|{}", s.screen, s.seat))
                .or_default()
                .push(s);
        }
    }
    m
}

/// `ui structure <product>`: per screen and viewport the structure, tokens and component inventory; per screen the transitions between the widest and the narrowest.
pub fn structure(
    root: &Path,
    max_nodes: usize,
    product: &str,
    screen: Option<&str>,
    viewport: Option<&str>,
    archetype: Option<&str>,
) -> Result<Value> {
    let (l, lim) = load(root, product, max_nodes)?;
    let groups = by_screen(&l, screen);
    if groups.is_empty() {
        return Err(AppError::NotFound(format!(
            "`{product}` has no design copy{} (copies: {})",
            screen
                .map(|s| format!(" of screen `{s}`"))
                .unwrap_or_default(),
            l.snaps
                .iter()
                .map(|(r, _)| r.as_str())
                .take(20)
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let archetypes: Value = std::fs::read_to_string(root.join("ui").join("archetypes.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let mut items = vec![];
    for (k, v) in &groups {
        let (scr, seat) = k.split_once('|').unwrap_or((k, ""));
        let mut caps = vec![];
        for s in v
            .iter()
            .filter(|s| viewport.is_none_or(|x| x == s.viewport))
        {
            let st = derive_structure(s);
            let comps = components(s);
            let j = judge(s, &st, &archetypes, archetype);
            caps.push(json!({
                "viewport": s.viewport, "archetype": j.archetype, "archetypeSource": j.source, "structureChecks": j.checks, "structureChecksNote": j.note, "structure": st, "tokens": tokens(s),
                "components": { "groups": comps.len(), "top": comps.iter().take(10).collect::<Vec<_>>() },
                "image": s.image, "completeness": s.completeness,
            }));
        }
        let tr = pair(v).map(|(w, n)| json!({ "wide": w.viewport, "narrow": n.viewport, "items": transitions(&derive_structure(w), &derive_structure(n)) }));
        items.push(json!({ "screen": scr, "seat": seat, "captures": caps, "transitions": tr.clone().unwrap_or(Value::Null) }));
        if tr.is_none() {
            // a missing phone or desktop capture is stated, not skipped
        }
    }
    let mut extra = lim;
    for (k, v) in &groups {
        if pair(v).is_none() {
            extra.push(Limitation::new("no_transition_pair", format!("screen `{}` has no desktop and phone capture pair, so no transitions are derived", k.replace('|', " seat "))));
        }
    }
    for (_, s) in &l.snaps {
        capture_limitations(s, &mut extra);
    }
    Ok(
        json!({ "schema": STRUCTURE_SCHEMA, "product": product, "items": items, "limitation_items": lims(&extra) }),
    )
}

/// the widest capture of a width class
fn widest_of_class<'a>(v: &[&'a DesignSnapshot], class: &str) -> Option<&'a DesignSnapshot> {
    v.iter().copied().filter(|s| s.width_class() == class).max_by(|a, b| a.width.partial_cmp(&b.width).unwrap_or(std::cmp::Ordering::Equal))
}
/// `ui structure-diff --ours P --ref Q [--pair OURS=THEIRS ...]`: screens compared per width class (phone, tablet, desktop) and by their
/// desktop-to-phone transitions. A screen is paired with the reference screen of the same name, or of the name `--pair` gives; within a
/// screen the widest capture of each class is paired, and the pairing (both viewports, both widths) is stated on the row.
pub fn structure_diff_verb(
    root: &Path,
    max_nodes: usize,
    ours: &str,
    refp: &str,
    screen: Option<&str>,
    pairs: &[(String, String)],
) -> Result<Value> {
    let (lo, mut lim) = load(root, ours, max_nodes)?;
    let (lr, l2) = load(root, refp, max_nodes)?;
    lim.extend(l2);
    let (go, gr) = (by_screen(&lo, screen), by_screen(&lr, None));
    let ref_name_of = |scr: &str| -> String { pairs.iter().find(|(o, _)| o == scr).map_or_else(|| scr.to_string(), |(_, t)| t.clone()) };
    for (o, t) in pairs {
        if !lo.snaps.iter().any(|(_, s)| &s.screen == o) {
            lim.push(Limitation::new("pair_unknown", format!("--pair {o}={t}: `{ours}` has no design copy of screen `{o}`")));
        }
        if !lr.snaps.iter().any(|(_, s)| &s.screen == t) {
            lim.push(Limitation::new("pair_unknown", format!("--pair {o}={t}: `{refp}` has no design copy of screen `{t}`")));
        }
    }
    let mut items = vec![];
    let mut only_ours = vec![];
    let mut used_ref: Vec<String> = vec![];
    for (k, vo) in &go {
        let scr = k.split('|').next().unwrap_or(k);
        let rname = ref_name_of(scr);
        let found = gr.iter().find(|(kk, _)| kk.split('|').next() == Some(rname.as_str()));
        let Some((_, vr)) = found else {
            only_ours.push(scr.to_string());
            continue;
        };
        used_ref.push(rname.clone());
        let mut rows = vec![];
        for class in ["desktop", "tablet", "phone"] {
            match (widest_of_class(vo, class), widest_of_class(vr, class)) {
                (Some(a), Some(b)) => {
                    let (sa, sb) = (derive_structure(a), derive_structure(b));
                    let delta = (a.width - b.width).abs();
                    let pairing = format!("{class}: ours {} ({} px) paired with ref {} ({} px){}", a.viewport, a.width, b.viewport, b.width, if delta > 0.0 { format!(", {delta} px apart") } else { String::new() });
                    if delta > 0.0 {
                        lim.push(Limitation::new("viewport_width_differs", format!("screen `{scr}`: {pairing}: columns and widths may differ for that reason alone")));
                    }
                    rows.push(json!({ "class": class, "ours": a.viewport, "ref": b.viewport, "pairing": pairing, "widthDelta": delta, "differences": structure_diff(&sa, &sb), "oursStructure": summary(&sa), "refStructure": summary(&sb) }));
                }
                (None, None) => {}
                _ if class == "tablet" => {}
                _ => lim.push(Limitation::new("one_sided", format!("screen `{scr}` has no {class} capture on both sides"))),
            }
        }
        let tdiff = match (pair(vo), pair(vr)) {
            (Some((wa, na)), Some((wb, nb))) => {
                let (ta, tb) = (
                    transitions(&derive_structure(wa), &derive_structure(na)),
                    transitions(&derive_structure(wb), &derive_structure(nb)),
                );
                Some(json!({ "ours": ta, "ref": tb, "differences": transitions_diff(&ta, &tb) }))
            }
            _ => None,
        };
        let total: usize = rows
            .iter()
            .map(|r| r["differences"].as_array().map_or(0, Vec::len))
            .sum::<usize>()
            + tdiff
                .as_ref()
                .map_or(0, |t| t["differences"].as_array().map_or(0, Vec::len));
        items.push(json!({ "screen": scr, "refScreen": rname, "viewports": rows, "transitions": tdiff, "differenceCount": total }));
    }
    let only_ref: Vec<String> = gr
        .keys()
        .map(|k| k.split('|').next().unwrap_or(k).to_string())
        .filter(|s| !used_ref.contains(s))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if items.is_empty() {
        lim.push(Limitation::new(
            "no_shared_screen",
            "the two products share no screen with a design copy (name a pair with --pair OURS=THEIRS)".to_string(),
        ));
    }
    Ok(
        json!({ "schema": STRUCTURE_SCHEMA, "ours": ours, "ref": refp, "items": items, "onlyOurs": only_ours, "onlyRef": only_ref, "limitation_items": lims(&lim) }),
    )
}
/// `ui colour-vision FILE --pair SEL_A SEL_B`: two controls of one design copy told apart under simulated protanopia and deuteranopia.
pub fn colour_vision_verb(file: &Path, a: &str, b: &str) -> Result<Value> {
    let size = std::fs::metadata(file).map(|m| m.len()).map_err(|e| AppError::NotFound(format!("{}: {e}", file.display())))?;
    if size > MAX_DESIGN_FILE {
        return Err(AppError::InvalidArguments(format!("{}: larger than {MAX_DESIGN_FILE} bytes", file.display())));
    }
    let text = std::fs::read_to_string(file).map_err(|e| AppError::NotFound(format!("{}: {e}", file.display())))?;
    let s: DesignSnapshot = serde_json::from_str(&text).map_err(|e| AppError::InvalidArguments(format!("{}: not a design copy: {e}", file.display())))?;
    let pr = s.problems();
    if !pr.is_empty() {
        return Err(AppError::InvalidArguments(format!("{}: {}", file.display(), pr.join("; "))));
    }
    let mut v = crate::domain::ui_checks::colour_vision_pair(&s, a, b).map_err(AppError::InvalidArguments)?;
    let mut extra = vec![];
    capture_limitations(&s, &mut extra);
    v["screen"] = json!(s.screen);
    v["viewport"] = json!(s.viewport);
    v["limitation_items"] = lims(&extra);
    Ok(v)
}
fn summary(s: &Structure) -> Value {
    json!({ "navPlacement": s.nav_placement, "navColumns": s.nav_columns, "contentColumns": s.content_columns, "masterDetail": s.master_detail, "detailsOpen": s.details_open, "contentMaxWidth": s.content_max_width })
}

fn mid(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("n_{t}")
}
fn mlabel(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !matches!(
                c,
                '"' | '[' | ']' | '(' | ')' | '{' | '}' | '|' | '<' | '>' | '\n' | '\r'
            )
        })
        .take(40)
        .collect()
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
/// The mermaid source of a graph: one node per screen, one edge per action (its label), capped at MAX_FLOW_EDGES (the rest counted).
pub fn mermaid(g: &UiGraph) -> (String, usize) {
    let mut out = String::from("flowchart LR\n");
    for n in &g.nodes {
        out.push_str(&format!("  {}[\"{}\"]\n", mid(&n.id), mlabel(&n.id)));
    }
    let edges: Vec<&GraphEdge> = g
        .edges
        .iter()
        .filter(|e| matches!(e.effect.as_str(), "navigate" | "open-dialog" | "open-panel"))
        .collect();
    for e in edges.iter().take(MAX_FLOW_EDGES) {
        out.push_str(&format!(
            "  {} -->|\"{}\"| {}\n",
            mid(&e.from),
            mlabel(&e.action.name),
            mid(&e.to)
        ));
    }
    (out, edges.len().saturating_sub(MAX_FLOW_EDGES))
}

/// `ui flow-map <product>`: the recorded walk as a graph of screen, action, next screen with each screen's design copies attached; with `out` it also
/// writes one self-contained HTML page (a mermaid overview, the edge table, the captures per screen).
pub fn flow_map(
    root: &Path,
    max_nodes: usize,
    product: &str,
    viewport: Option<&str>,
    seat: Option<&str>,
    out: Option<&Path>,
) -> Result<Value> {
    need_token("product", product)?;
    let dir = root.join("ui").join(product).join("graph");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut chosen: Option<UiGraph> = None;
    for f in &files {
        if let Ok(t) = std::fs::read_to_string(dir.join(f)) {
            if let Ok(g) = serde_json::from_str::<UiGraph>(&t) {
                if g.schema == GRAPH_SCHEMA
                    && g.product == product
                    && viewport.is_none_or(|v| v == g.viewport)
                    && seat.is_none_or(|s| s == g.seat)
                {
                    chosen = Some(g);
                    break;
                }
            }
        }
    }
    let g = chosen.ok_or_else(|| {
        AppError::NotFound(format!(
            "`{product}` has no graph{} (graphs: {})",
            viewport
                .map(|v| format!(" for viewport {v}"))
                .unwrap_or_default(),
            files.join(", ")
        ))
    })?;
    let (designs, mut lim) = match load(root, product, max_nodes) {
        Ok(x) => x,
        Err(_) => (
            Loaded {
                snaps: vec![],
                invalid: vec![],
            },
            vec![Limitation::new(
                "no_design_copies",
                format!("`{product}` has no design copies: the map has no captures attached"),
            )],
        ),
    };
    let (src, cut) = mermaid(&g);
    if cut > 0 {
        lim.push(Limitation::new("truncated", format!("{cut} edge(s) beyond the first {MAX_FLOW_EDGES} are not drawn (they are in the edge list of the graph file)")));
    }
    let attached: Vec<Value> = g
        .nodes
        .iter()
        .map(|n| {
            let caps: Vec<Value> = designs.snaps.iter().filter(|(_, s)| s.screen == n.id).map(|(rel, s)| json!({ "file": rel, "viewport": s.viewport, "image": s.image.as_ref().map(|i| i.file.clone()), "structure": summary(&derive_structure(s)) })).collect();
            json!({ "screen": n.id, "route": n.route, "captures": caps })
        })
        .collect();
    let steps: Vec<Value> = g.edges.iter().map(|e| json!({ "from": e.from, "action": e.action.name, "kind": e.action.kind, "region": e.action.region, "effect": e.effect, "to": e.to })).collect();
    let unattached = attached
        .iter()
        .filter(|a| a["captures"].as_array().is_none_or(Vec::is_empty))
        .count();
    if unattached > 0 && !designs.snaps.is_empty() {
        lim.push(Limitation::new(
            "screens_without_design_copy",
            format!(
                "{unattached} of {} screens have no design copy",
                g.nodes.len()
            ),
        ));
    }
    if let Some(o) = out {
        let mut h = String::new();
        h.push_str(&format!("<!doctype html><meta charset=\"utf-8\"><title>{} flow map</title><style>body{{font:15px system-ui;margin:24px;max-width:1100px}}table{{border-collapse:collapse}}td,th{{border:1px solid #ccc;padding:4px 8px;text-align:left}}</style>", esc(product)));
        h.push_str(&format!("<h1>{} flow map</h1><p>viewport {}, seat {}, start <b>{}</b>; {} screens, {} actions{}.</p>", esc(product), esc(&g.viewport), esc(&g.seat), esc(&g.start), g.nodes.len(), g.edges.len(), if g.truncated.any() { "; the crawl was truncated" } else { "" }));
        h.push_str("<pre class=\"mermaid\">");
        h.push_str(&esc(&src));
        h.push_str("</pre><script type=\"module\">import mermaid from 'https://cdn.jsdelivr.net/npm/mermaid@11.4.0/dist/mermaid.esm.min.mjs';mermaid.initialize({startOnLoad:true});</script>");
        h.push_str("<h2>Screen, action, next screen</h2><table><tr><th>from</th><th>action</th><th>effect</th><th>to</th></tr>");
        for e in &g.edges {
            h.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&e.from),
                esc(&e.action.name),
                esc(&e.effect),
                esc(&e.to)
            ));
        }
        h.push_str("</table><h2>Captures per screen</h2><table><tr><th>screen</th><th>viewport</th><th>nav</th><th>columns</th><th>details open</th><th>image</th></tr>");
        for a in &attached {
            for c in a["captures"].as_array().into_iter().flatten() {
                let s = &c["structure"];
                h.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}+{}</td><td>{}</td><td>{}</td></tr>", esc(a["screen"].as_str().unwrap_or("")), esc(c["viewport"].as_str().unwrap_or("")), esc(s["navPlacement"].as_str().unwrap_or("")), s["navColumns"], s["contentColumns"], esc(s["detailsOpen"].as_str().unwrap_or("")), esc(c["image"].as_str().unwrap_or("-"))));
            }
        }
        h.push_str("</table>");
        std::fs::write(o, h).map_err(|e| {
            AppError::InvalidArguments(format!("cannot write {}: {e}", o.display()))
        })?;
    }
    Ok(json!({
        "product": product, "viewport": g.viewport, "seat": g.seat, "start": g.start, "complete": !g.truncated.any(),
        "screens": attached, "steps": steps, "mermaid": src, "page": out.map(|o| o.display().to_string()), "limitation_items": lims(&lim),
    }))
}

/// The checks of one capture and what they were judged by.
pub struct Judged {
    pub archetype: Option<String>,
    /// capture | flag | inferred
    pub source: Option<&'static str>,
    pub checks: Vec<Value>,
    pub note: Option<String>,
}
/// Every structural check of a capture: the archetype's structure limits (archetypes.json, else the built-in ones), the
/// market-screen checks, the phone checks and the colour-vision check. Always an array, never null: a capture nothing
/// judged says so in `note`.
pub fn judge(s: &DesignSnapshot, st: &Structure, archetypes: &Value, flag: Option<&str>) -> Judged {
    use crate::domain::ui_checks::*;
    let class = if s.is_phone() { "phone" } else { "desktop" };
    let (archetype, source) = match (flag, s.archetype.as_deref()) {
        (Some(a), _) => (Some(a.to_string()), Some("flag")),
        (None, Some(a)) => (Some(a.to_string()), Some("capture")),
        (None, None) => match infer_archetype(s, &st.regions) {
            Some(a) => (Some(a.to_string()), Some("inferred")),
            None => (None, None),
        },
    };
    let mut checks: Vec<Value> = vec![];
    let mut note = None;
    if let Some(a) = &archetype {
        let lim = archetypes
            .pointer(&format!("/archetypes/{a}/structure/{class}"))
            .cloned()
            .or_else(|| default_structure_limits(a, class));
        match lim {
            Some(l) => {
                // the archetype limits keep their shape (no group): the other checks name theirs
                // the order ticket's column is not a reading column of a market screen
                let mut eff = st.clone();
                if a == MARKET_ARCHETYPE {
                    eff.content_columns = eff.content_columns.saturating_sub(ticket_columns(s, st));
                }
                checks.extend(check_limits(&eff, &l));
            }
            None => note = Some(format!("archetype `{a}` has no structure limits for {class} (ui/archetypes.json, or built in): not judged by archetype limits")),
        }
        if a == MARKET_ARCHETYPE {
            checks.extend(market_checks(s, &st.regions));
        }
    } else {
        note = Some("no archetype: pass --archetype, set it at capture (--archetype), or give the page price buttons and a chart to have market-screen inferred; the phone and colour-vision checks below still ran".into());
    }
    checks.extend(phone_checks(s, &st.regions));
    checks.extend(colour_vision_checks(s));
    Judged { archetype, source, checks, note }
}
/// What a capture says about itself: truncation with counts, a loading screen, the capture's own warnings, what it missed.
pub fn capture_limitations(s: &DesignSnapshot, out: &mut Vec<Limitation>) {
    use crate::domain::ui_checks::*;
    if let Some(w) = truncation_warning(s) {
        out.push(Limitation::new("capture_truncated", w));
    }
    if !s.completeness.missed.is_empty() {
        out.push(Limitation::new("capture_incomplete", format!("{} {}: missed: {}", s.screen, s.viewport, s.completeness.missed.join(", "))));
    }
    let sig = loading_signals(s);
    if looks_loading(s) {
        let why = if sig.is_empty() { "the capture flagged itself as loading".to_string() } else { sig.join("; ") };
        out.push(Limitation::new("capture_still_loading", format!("{} {}: looks like a loading screen ({why}); capture again with --wait-for", s.screen, s.viewport)));
    }
    for w in &s.warnings {
        out.push(Limitation::new("capture_warning", format!("{} {}: {w}", s.screen, s.viewport)));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ui_graph::{GraphAction, GraphNode};
    #[test]
    fn mermaid_labels_are_safe_and_edges_follow_navigation() {
        let node = |id: &str| GraphNode {
            id: id.into(),
            state: "populated".into(),
            route: "/".into(),
            dom_hash: "h".into(),
        };
        let edge = |f: &str, n: &str, t: &str, eff: &str| GraphEdge {
            from: f.into(),
            action: GraphAction {
                kind: "link".into(),
                name: n.into(),
                region: "rail".into(),
            },
            to: t.into(),
            effect: eff.into(),
        };
        let g = UiGraph {
            schema: GRAPH_SCHEMA.into(),
            product: "p".into(),
            version: "v".into(),
            viewport: "1440x900".into(),
            seat: "ref".into(),
            start: "home".into(),
            registry_screens: vec![],
            caps: Default::default(),
            truncated: Default::default(),
            nodes: vec![node("home"), node("a-b")],
            edges: vec![
                edge("home", "Open \"it\" [x]", "a-b", "navigate"),
                edge("home", "noop", "home", "none"),
            ],
        };
        let (m, cut) = mermaid(&g);
        assert_eq!(cut, 0);
        assert!(m.contains("n_home -->|\"Open it x\"| n_a_b"), "{m}");
        assert!(!m.contains("noop"));
    }
}
