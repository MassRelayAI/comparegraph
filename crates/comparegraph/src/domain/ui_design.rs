//! The design copy of one screen at one viewport (ui-design/1) and what is derived from it (ui-structure/1): regions, navigation placement,
//! columns, master/detail, how details open, design tokens and a component inventory. Pure, no I/O: everything here is computed from the
//! snapshot's landmarks and geometry (boxes, positions, scroll containers), never read from a probe's own summary. CMP-UI-1 structure lane.
//!
//! The capture side (`tools/ui/design-capture.mjs`) takes the DOM snapshot with layout rectangles and computed styles through the
//! DevTools `DOMSnapshot.captureSnapshot` call, the technique of REA (MIT; see docs/THIRD_PARTY_NOTICES.md).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DESIGN_SCHEMA: &str = "ui-design/1";
pub const STRUCTURE_SCHEMA: &str = "ui-structure/1";
/// Region kinds a structure names (the older `Layout` kinds `rail`, `sidebar`, `list`, `main` stay valid in ui-evidence/1).
pub const STRUCTURE_KINDS: &[&str] = &[
    "topbar",
    "bottombar",
    "rail",
    "sidebar",
    "list-pane",
    "main",
    "detail-pane",
    "sheet",
    "popover",
    "modal",
];
/// A column is at least this share of the viewport height; a smaller box is a component, not a pane.
const COLUMN_MIN_HEIGHT: f64 = 0.6;
/// A bar is at most this share of the viewport height and at least `BAR_MIN_WIDTH` of its width.
const BAR_MAX_HEIGHT: f64 = 0.2;
const BAR_MIN_WIDTH: f64 = 0.9;
/// A rail is at most this many css px wide.
const RAIL_MAX_WIDTH: f64 = 110.0;
/// Slack in css px when a box "touches" a viewport edge.
const EDGE_SLACK: f64 = 2.0;
/// A bar (a navigation strip) may float this share of the viewport height away from the top or bottom edge (an inset, rounded tab bar).
const BAR_EDGE_SHARE: f64 = 0.05;
/// An overlay covering at least this share of the viewport is a modal (or a full sheet).
const MODAL_MIN_SHARE: f64 = 0.5;
/// Component groups need this many repeats.
pub const COMPONENT_MIN_REPEAT: usize = 3;
/// Token lists keep the most used values, this many per kind.
pub const TOKEN_TOP: usize = 12;

/// The width class of a viewport width in css px: phone up to 767, tablet 768-1023, desktop 1024 and up.
pub fn width_class_of(width: f64) -> &'static str {
    if width <= 767.0 {
        "phone"
    } else if width < 1024.0 {
        "tablet"
    } else {
        "desktop"
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DNode {
    pub i: usize,
    /// parent index, -1 for the root
    pub p: i64,
    pub tag: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    /// the `class` attribute (at most 120 characters), so a reference can name `.price-tag`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// `data-testid`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub testid: Option<String>,
    /// `aria-label`, at most 60 characters
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// the id this element controls (`aria-controls`): a visible toggle of a collapsible region
    #[serde(default)]
    pub controls: Option<String>,
    #[serde(default)]
    pub modal: bool,
    /// a short accessible name or text, at most 40 characters
    #[serde(default)]
    pub name: Option<String>,
    /// x, y, w, h in css px of the page at scroll 0
    pub r#box: [f64; 4],
    /// computed `position`
    #[serde(default)]
    pub pos: Option<String>,
    /// the element scrolls on its own: overflow auto or scroll AND content taller than the box
    #[serde(default)]
    pub scroll: bool,
    /// the element scrolls sideways on its own: overflow-x auto or scroll AND content wider than the box
    #[serde(default, rename = "scrollX")]
    pub scroll_x: bool,
    /// the `[popover]` attribute is present
    #[serde(default)]
    pub popover: bool,
    /// selected computed styles of a visible element: color, background-color, font-size, font-weight, font-family, line-height,
    /// border-radius, box-shadow, padding, gap, max-width
    #[serde(default)]
    pub s: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DImage {
    pub file: String,
    #[serde(default)]
    pub sha256: String,
}
/// What a capture could not see (REA's completeness idea: say what was missed, never imply a full capture).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DCompleteness {
    #[serde(default)]
    pub nodes_total: usize,
    #[serde(default)]
    pub nodes_kept: usize,
    #[serde(default)]
    pub truncated: bool,
    /// states not reached: closed shadow roots, cross-origin frames, canvas content, hover-only UI
    #[serde(default)]
    pub missed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignSnapshot {
    pub schema: String,
    pub product: String,
    pub screen: String,
    /// `<width>x<height>` or a device id such as `desktop-1440`
    pub viewport: String,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub seat: String,
    /// the archetype whose `structure` limits judge this capture (archetypes.json); absent: not judged
    #[serde(default)]
    pub archetype: Option<String>,
    #[serde(default)]
    pub image: Option<DImage>,
    #[serde(default)]
    pub completeness: DCompleteness,
    /// what the capture itself warned about (still loading, truncated, a wait target that never appeared)
    #[serde(default)]
    pub warnings: Vec<String>,
    /// the capture looked like a loading screen when it was taken
    #[serde(default)]
    pub loading: bool,
    pub nodes: Vec<DNode>,
}

impl DesignSnapshot {
    /// the node has an ancestor that scrolls sideways on its own (its overflow is not the page's)
    pub(crate) fn has_scroll_x_ancestor(&self, mut n: usize) -> bool {
        loop {
            let Some(node) = self.nodes.get(n) else { return false };
            if node.p < 0 {
                return false;
            }
            n = node.p as usize;
            if self.nodes.get(n).is_some_and(|a| a.scroll_x) {
                return true;
            }
        }
    }
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        if self.schema != DESIGN_SCHEMA {
            p.push(format!("schema `{}` is not `{DESIGN_SCHEMA}`", self.schema));
        }
        if self.width <= 0.0 || self.height <= 0.0 {
            p.push("width and height must be positive".into());
        }
        for (k, n) in self.nodes.iter().enumerate() {
            if n.i != k {
                p.push(format!(
                    "node {k} carries index {}: nodes are listed in index order",
                    n.i
                ));
                break;
            }
            if n.p >= k as i64 {
                p.push(format!(
                    "node {k} has parent {} that does not come before it",
                    n.p
                ));
                break;
            }
        }
        p
    }
    /// the device class of the viewport: phone below the engine's phone width
    pub fn is_phone(&self) -> bool {
        self.width <= 767.0
    }
    /// `phone` (up to 767 px), `tablet` (768-1023) or `desktop` (1024 and up): the width class two captures are paired by
    pub fn width_class(&self) -> &'static str {
        width_class_of(self.width)
    }
    pub(crate) fn contains(&self, anc: usize, mut n: usize) -> bool {
        while let Some(node) = self.nodes.get(n) {
            if node.p < 0 {
                return false;
            }
            n = node.p as usize;
            if n == anc {
                return true;
            }
        }
        false
    }
    pub(crate) fn descendants(&self, of: usize) -> impl Iterator<Item = &DNode> {
        self.nodes
            .iter()
            .filter(move |n| n.i != of && self.contains(of, n.i))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SRegion {
    pub kind: String,
    /// the viewport edge it is docked to: top, bottom, left, right, center, none
    pub edge: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// share of the viewport area, 0..1, two decimals
    pub share: f64,
    pub scrolls: bool,
    pub collapsible: bool,
    /// the element it was read from (`tag#id` or `tag[role]`) and why it was classified so
    pub node: String,
    pub how: String,
    /// the region holds navigation: a `<nav>`, or at least three links or tabs
    pub has_nav: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Structure {
    pub schema: String,
    pub viewport: String,
    pub width: f64,
    pub height: f64,
    /// top, bottom, left-rail, left-sidebar, none
    pub nav_placement: String,
    /// rail and sidebar columns before the content
    pub nav_columns: usize,
    /// list-pane, main and detail-pane columns side by side
    pub content_columns: usize,
    pub master_detail: bool,
    /// css px: the first max-width of a descendant of main, else the width of main
    pub content_max_width: f64,
    /// pane, popover, sheet, modal or none (none: nothing opened in this capture)
    pub details_open: String,
    pub regions: Vec<SRegion>,
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn px(s: &str) -> Option<f64> {
    let t = s.trim().strip_suffix("px")?;
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}
/// A modal docked to the bottom is a sheet below this share of the viewport height; above it, a full-screen modal.
const SHEET_MAX_HEIGHT: f64 = 0.85;
/// A dimmed backdrop: a fixed or absolute box covering the viewport (at least 95% each way), painted with a translucent
/// colour, that comes before the node in document order (and may hold it).
fn has_backdrop(s: &DesignSnapshot, of: usize) -> bool {
    s.nodes.iter().any(|b| {
        b.i < of
            && b.p >= 0
            && matches!(b.pos.as_deref(), Some("fixed" | "absolute"))
            && b.r#box[2] >= s.width * 0.95
            && b.r#box[3] >= s.height * 0.95
            && b.r#box[1] <= EDGE_SLACK
            && b.s
                .get("background-color")
                .and_then(|c| super::ui_checks::parse_color(c))
                .is_some_and(|c| c.a > 0.0 && c.a < 1.0)
    })
}
pub(crate) fn label(n: &DNode) -> String {
    match (&n.id, &n.role) {
        (Some(i), _) if !i.is_empty() => format!("{}#{i}", n.tag),
        (_, Some(r)) if !r.is_empty() => format!("{}[{r}]", n.tag),
        _ => n.tag.clone(),
    }
}
fn is_role(n: &DNode, tag: &str, role: &str) -> bool {
    n.tag == tag || n.role.as_deref() == Some(role)
}
fn area(b: &[f64; 4]) -> f64 {
    b[2].max(0.0) * b[3].max(0.0)
}
fn overlap_w(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    ((a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0])).max(0.0)
}
fn cmpf(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

fn edge_of(b: &[f64; 4], w: f64, h: f64) -> &'static str {
    let (l, t, r, bt) = (
        b[0] <= EDGE_SLACK,
        b[1] <= EDGE_SLACK,
        b[0] + b[2] >= w - EDGE_SLACK,
        b[1] + b[3] >= h - EDGE_SLACK,
    );
    let full_w = b[2] >= w * BAR_MIN_WIDTH;
    let full_h = b[3] >= h * COLUMN_MIN_HEIGHT;
    if t && full_w && !full_h {
        "top"
    } else if bt && full_w && !full_h {
        "bottom"
    } else if l && full_h && !full_w {
        "left"
    } else if r && full_h && !full_w {
        "right"
    } else if full_h && !full_w {
        "center"
    } else {
        "none"
    }
}

/// Derive the regions of a snapshot from landmarks and geometry. Order: by y then x then kind, so the answer is deterministic.
pub fn derive_regions(s: &DesignSnapshot) -> Vec<SRegion> {
    let (vw, vh) = (s.width, s.height);
    let vp_area = vw * vh;
    let usable = |n: &DNode| {
        n.p >= 0 && n.tag != "html" && n.tag != "body" && n.r#box[2] > 0.0 && n.r#box[3] > 0.0
    };
    let nav_inside = |i: usize| -> bool {
        let me = &s.nodes[i];
        if me.tag == "nav" || me.role.as_deref() == Some("navigation") {
            return true;
        }
        s.descendants(i)
            .any(|d| d.tag == "nav" || d.role.as_deref() == Some("navigation"))
            || s.descendants(i)
                .filter(|d| {
                    d.tag == "a" || matches!(d.role.as_deref(), Some("link" | "tab" | "menuitem"))
                })
                .count()
                >= 3
    };
    let collapsible = |id: &Option<String>| -> bool {
        match id {
            Some(x) if !x.is_empty() => s
                .nodes
                .iter()
                .any(|n| n.controls.as_deref() == Some(x.as_str())),
            _ => false,
        }
    };
    let mk = |i: usize, kind: &str, how: &str, edge: Option<&str>| -> SRegion {
        let n = &s.nodes[i];
        let b = n.r#box;
        SRegion {
            kind: kind.into(),
            edge: edge.unwrap_or_else(|| edge_of(&b, vw, vh)).into(),
            x: r2(b[0]),
            y: r2(b[1]),
            w: r2(b[2]),
            h: r2(b[3]),
            share: r2((area(&b) / vp_area).min(1.0)),
            scrolls: n.scroll,
            collapsible: collapsible(&n.id),
            node: label(n),
            how: how.into(),
            has_nav: nav_inside(i),
        }
    };
    let mut out: Vec<SRegion> = vec![];

    // 1. overlays: dialogs, popovers, sheets, modals
    let mut overlays: Vec<usize> = vec![];
    for n in s.nodes.iter().filter(|n| usable(n)) {
        let dialog =
            matches!(n.role.as_deref(), Some("dialog" | "alertdialog")) || n.tag == "dialog";
        let pop = n.popover || matches!(n.role.as_deref(), Some("menu" | "listbox" | "tooltip"));
        // an unlabelled `position: fixed` box that floats clear of the edges, 150 px or more each way and under 60% of the viewport each way
        let floating = n.pos.as_deref() == Some("fixed")
            && n.r#box[2] >= 150.0
            && n.r#box[3] >= 150.0
            && n.r#box[2] <= vw * 0.6
            && n.r#box[3] <= vh * 0.6
            && n.r#box[0] >= 0.0
            && n.r#box[1] >= 0.0
            && n.r#box[0] + n.r#box[2] <= vw + EDGE_SLACK
            && n.r#box[1] + n.r#box[3] <= vh + EDGE_SLACK;
        // a fixed box docked to the bottom edge that is a modal (aria-modal) or sits over a dimmed backdrop is a sheet,
        // whatever it holds: its links are choices in a dialog, not a navigation (a sign-up sheet is not a tab bar)
        let docked_fixed_bottom = n.pos.as_deref() == Some("fixed")
            && n.r#box[1] + n.r#box[3] >= vh - EDGE_SLACK
            && n.r#box[2] >= vw * BAR_MIN_WIDTH;
        let sheet_like = docked_fixed_bottom && (n.modal || has_backdrop(s, n.i));
        if !(dialog || pop || floating || sheet_like) || overlays.iter().any(|&o| s.contains(o, n.i)) {
            continue;
        }
        let b = n.r#box;
        let share = area(&b) / vp_area;
        let docked_bottom = b[1] + b[3] >= vh - EDGE_SLACK && b[2] >= vw * BAR_MIN_WIDTH;
        let docked_side = (b[0] <= EDGE_SLACK || b[0] + b[2] >= vw - EDGE_SLACK)
            && b[3] >= vh * COLUMN_MIN_HEIGHT
            && b[2] < vw * BAR_MIN_WIDTH;
        let (kind, how) = if floating && !dialog && !pop {
            ("popover", "a fixed box floating clear of the edges")
        } else if pop && !dialog {
            ("popover", "popover or menu role")
        } else if docked_bottom && (!n.modal || b[3] < vh * SHEET_MAX_HEIGHT) {
            ("sheet", "dialog or backdrop box docked to the bottom edge")
        } else if (n.modal || share >= MODAL_MIN_SHARE) && !docked_side {
            ("modal", "dialog covering the viewport or aria-modal")
        } else if docked_side && s.is_phone() {
            ("sheet", "dialog docked to a side edge on a phone")
        } else if docked_side {
            ("detail-pane", "dialog docked to a side edge")
        } else {
            ("popover", "small floating dialog")
        };
        overlays.push(n.i);
        out.push(mk(n.i, kind, how, None));
    }
    let in_overlay = |i: usize| overlays.iter().any(|&c| c == i || s.contains(c, i));

    // 2. columns: tall boxes that sit side by side, outermost first
    let mut cand: Vec<usize> = s
        .nodes
        .iter()
        .filter(|n| {
            usable(n)
                && !in_overlay(n.i)
                && n.r#box[3] >= vh * COLUMN_MIN_HEIGHT
                && n.r#box[2] >= 40.0
                && (n.r#box[2] < vw * 0.98 || n.scroll || is_role(n, "main", "main"))
                && n.r#box[1] <= vh * 0.5
        })
        .map(|n| n.i)
        .collect();
    // a wrapper holds two candidates that sit side by side (no horizontal overlap): it is a row of columns, not a column
    let wrappers: BTreeSet<usize> = cand
        .iter()
        .copied()
        .filter(|&w| {
            let inner: Vec<usize> = cand
                .iter()
                .copied()
                .filter(|&c| c != w && s.contains(w, c))
                .collect();
            inner.iter().any(|&a| {
                inner
                    .iter()
                    .any(|&b| a < b && overlap_w(&s.nodes[a].r#box, &s.nodes[b].r#box) <= 1.0)
            })
        })
        .collect();
    cand.retain(|c| !wrappers.contains(c));
    let mut cols: Vec<usize> = cand
        .iter()
        .copied()
        .filter(|&c| !cand.iter().any(|&o| o != c && s.contains(o, c)))
        .collect();
    cols.sort_by(|&a, &b| cmpf(s.nodes[a].r#box[0], s.nodes[b].r#box[0]).then(a.cmp(&b)));
    // main: the landmark when it is one of the columns (or inside one), else the widest
    let main_idx = cols
        .iter()
        .copied()
        .find(|&c| {
            is_role(&s.nodes[c], "main", "main")
                || s.descendants(c).any(|d| is_role(d, "main", "main"))
        })
        .or_else(|| {
            cols.iter()
                .copied()
                .max_by(|&a, &b| cmpf(s.nodes[a].r#box[2], s.nodes[b].r#box[2]))
        });
    let main_x = main_idx.map(|m| s.nodes[m].r#box[0]);
    for &c in &cols {
        let n = &s.nodes[c];
        // a sidebar holds an explicit navigation landmark (or is one); a scrolling column of links without one is a list
        let landmark_nav = n.tag == "nav"
            || n.role.as_deref() == Some("navigation")
            || s.descendants(c)
                .any(|d| d.tag == "nav" || d.role.as_deref() == Some("navigation"));
        let (kind, how) = if Some(c) == main_idx {
            ("main", "the main landmark or the widest column")
        } else if main_x.is_some_and(|mx| n.r#box[0] > mx) {
            ("detail-pane", "a column after main")
        } else if n.r#box[2] <= RAIL_MAX_WIDTH && n.r#box[0] <= EDGE_SLACK {
            ("rail", "a narrow column docked left")
        } else if landmark_nav {
            ("sidebar", "a navigation column before main")
        } else if n.scroll || n.r#box[2] <= vw * 0.45 {
            ("list-pane", "a scrolling column before main")
        } else {
            ("sidebar", "a column before main")
        };
        out.push(mk(c, kind, how, None));
    }

    // 3. bars: full-width strips at the top or bottom edge, outside every column and overlay
    let bars: Vec<usize> = s
        .nodes
        .iter()
        .filter(|n| {
            usable(n)
                && !in_overlay(n.i)
                && n.r#box[2] >= vw * BAR_MIN_WIDTH
                && n.r#box[3] <= vh * BAR_MAX_HEIGHT
                && (n.r#box[1] <= vh * BAR_EDGE_SHARE
                    || n.r#box[1] + n.r#box[3] >= vh * (1.0 - BAR_EDGE_SHARE))
                && !cols.iter().any(|&c| {
                    (s.contains(c, n.i) && s.nodes[c].r#box[2] < vw * BAR_MIN_WIDTH)
                        || s.contains(n.i, c)
                })
                && !s.nodes.iter().any(|a| a.scroll && s.contains(a.i, n.i))
                && (matches!(n.tag.as_str(), "header" | "footer" | "nav")
                    || matches!(
                        n.role.as_deref(),
                        Some("banner" | "navigation" | "contentinfo" | "tablist" | "toolbar")
                    )
                    || matches!(n.pos.as_deref(), Some("fixed" | "sticky")))
        })
        .map(|n| n.i)
        .collect();
    let bars: Vec<usize> = bars
        .iter()
        .copied()
        .filter(|&b| !bars.iter().any(|&o| o != b && s.contains(o, b)))
        .collect();
    for b in bars {
        let top = s.nodes[b].r#box[1] <= vh * BAR_EDGE_SHARE;
        out.push(mk(
            b,
            if top { "topbar" } else { "bottombar" },
            if top {
                "a full-width strip at the top edge"
            } else {
                "a full-width strip at the bottom edge"
            },
            Some(if top { "top" } else { "bottom" }),
        ));
    }
    // a column-less page with a landmark main still has a main region
    if !out.iter().any(|r| r.kind == "main") {
        if let Some(m) = s
            .nodes
            .iter()
            .find(|n| usable(n) && !in_overlay(n.i) && is_role(n, "main", "main"))
        {
            out.push(mk(m.i, "main", "the main landmark", None));
        } else {
            out.push(SRegion {
                kind: "main".into(),
                edge: "center".into(),
                x: 0.0,
                y: 0.0,
                w: r2(vw),
                h: r2(vh),
                share: 1.0,
                scrolls: false,
                collapsible: false,
                node: "viewport".into(),
                how: "no main landmark and no column: the whole viewport".into(),
                has_nav: false,
            });
        }
    }
    out.sort_by(|a, b| {
        cmpf(a.y, b.y)
            .then(cmpf(a.x, b.x))
            .then(a.kind.cmp(&b.kind))
    });
    out
}

/// The structure summary of a snapshot.
pub fn derive_structure(s: &DesignSnapshot) -> Structure {
    let regions = derive_regions(s);
    let any = |k: &str| regions.iter().any(|r| r.kind == k);
    let count = |k: &[&str]| {
        regions
            .iter()
            .filter(|r| k.contains(&r.kind.as_str()))
            .count()
    };
    let nav_placement = if regions.iter().any(|r| r.kind == "rail" && r.has_nav) {
        "left-rail"
    } else if regions.iter().any(|r| r.kind == "sidebar" && r.has_nav) {
        "left-sidebar"
    } else if regions.iter().any(|r| r.kind == "bottombar" && r.has_nav) {
        "bottom"
    } else if regions.iter().any(|r| r.kind == "topbar" && r.has_nav) {
        "top"
    } else if any("rail") {
        "left-rail"
    } else {
        "none"
    };
    let master_detail = (any("list-pane") && any("main")) || (any("main") && any("detail-pane"));
    let main = regions.iter().find(|r| r.kind == "main");
    let content_max_width = main
        .and_then(|m| {
            let mi = s.nodes.iter().find(|n| {
                label(n) == m.node
                    && (n.r#box[0] - m.x).abs() < 0.01
                    && (n.r#box[1] - m.y).abs() < 0.01
            })?;
            s.descendants(mi.i)
                .find_map(|d| d.s.get("max-width").and_then(|v| px(v)))
        })
        .unwrap_or_else(|| main.map(|m| m.w).unwrap_or(s.width));
    let details_open = if any("modal") {
        "modal"
    } else if any("sheet") {
        "sheet"
    } else if any("popover") {
        "popover"
    } else if any("detail-pane") {
        "pane"
    } else {
        "none"
    };
    Structure {
        schema: STRUCTURE_SCHEMA.into(),
        viewport: s.viewport.clone(),
        width: s.width,
        height: s.height,
        nav_placement: nav_placement.into(),
        nav_columns: count(&["rail", "sidebar"]),
        content_columns: count(&["list-pane", "main", "detail-pane"]),
        master_detail,
        content_max_width: r2(content_max_width),
        details_open: details_open.into(),
        regions,
    }
}

/// Judge a structure against the `structure` limits of an archetype class (archetypes.json `archetypes.<name>.structure.<desktop|phone>`):
/// `navColumns` and `contentColumns` as `<=N`, `>=N` or `=N`; `navPlacement` as a list of allowed placements; `masterDetail` as a bool.
/// A limit that is absent is not judged. The E1..E14 metrics are untouched: these are separate, structural checks.
pub fn check_limits(st: &Structure, limits: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut out = vec![];
    let num = |name: &str, v: usize| {
        let spec = limits.get(name)?.as_str()?;
        let (op, n) = if let Some(r) = spec.strip_prefix("<=") {
            ("<=", r)
        } else if let Some(r) = spec.strip_prefix(">=") {
            (">=", r)
        } else {
            ("=", spec.strip_prefix('=').unwrap_or(spec))
        };
        let n: usize = n.trim().parse().ok()?;
        let pass = match op {
            "<=" => v <= n,
            ">=" => v >= n,
            _ => v == n,
        };
        Some(json!({ "id": name, "value": v, "limit": spec, "pass": pass }))
    };
    out.extend(num("navColumns", st.nav_columns));
    out.extend(num("contentColumns", st.content_columns));
    if let Some(a) = limits.get("navPlacement").and_then(|v| v.as_array()) {
        let allowed: Vec<&str> = a.iter().filter_map(|x| x.as_str()).collect();
        out.push(json!({ "id": "navPlacement", "value": st.nav_placement, "limit": allowed, "pass": allowed.contains(&st.nav_placement.as_str()) }));
    }
    if let Some(b) = limits.get("masterDetail").and_then(|v| v.as_bool()) {
        out.push(json!({ "id": "masterDetail", "value": st.master_detail, "limit": b, "pass": st.master_detail == b }));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transition {
    pub from: String,
    pub to: String,
    pub note: String,
}

/// What each region of the wide structure became in the narrow one. `wide` and `narrow` are two viewports of the same screen.
pub fn transitions(wide: &Structure, narrow: &Structure) -> Vec<Transition> {
    let has = |s: &Structure, k: &str| s.regions.iter().any(|r| r.kind == k);
    let mut t: Vec<Transition> = vec![];
    let mut add = |from: &str, to: &str, note: &str| {
        t.push(Transition {
            from: from.into(),
            to: to.into(),
            note: note.into(),
        })
    };
    if has(wide, "rail") {
        if has(narrow, "bottombar") {
            add("rail", "bottombar", "the left rail became a bottom bar");
        } else if has(narrow, "rail") {
            add("rail", "rail", "kept");
        } else {
            add("rail", "removed", "no rail and no bottom bar: navigation moved elsewhere (menu, drawer or own screen)");
        }
    }
    if has(wide, "sidebar") {
        if has(narrow, "sidebar") {
            add("sidebar", "sidebar", "kept");
        } else if has(narrow, "sheet") {
            add("sidebar", "sheet", "the sidebar became a sheet");
        } else {
            add(
                "sidebar",
                "own screen",
                "the sidebar is not on the phone screen: it is its own screen or hidden",
            );
        }
    }
    if has(wide, "list-pane") {
        if has(narrow, "list-pane") {
            add("list-pane", "list-pane", "kept");
        } else {
            add(
                "list-pane",
                "own screen",
                "the list is not beside the content: it is its own screen",
            );
        }
    }
    if has(wide, "detail-pane") {
        let to = ["sheet", "modal", "popover", "detail-pane"]
            .iter()
            .find(|k| has(narrow, k))
            .copied()
            .unwrap_or("own screen");
        add("detail-pane", to, &format!("the details pane became {to}"));
    }
    if has(wide, "popover") {
        let to = ["sheet", "modal", "popover"]
            .iter()
            .find(|k| has(narrow, k))
            .copied()
            .unwrap_or("removed");
        add("popover", to, &format!("the popover became {to}"));
    }
    if has(wide, "topbar") {
        if wide.nav_placement == "top" && narrow.nav_placement == "bottom" {
            add(
                "top tabs",
                "bottom tabs",
                "the top navigation became bottom tabs",
            );
        } else if wide.nav_placement == "top" && narrow.nav_placement == "none" {
            add("top tabs", "hidden", "the top navigation is not visible on the narrow screen (menu button, drawer or removed)");
        } else if has(narrow, "topbar") {
            add("topbar", "topbar", "kept");
        } else {
            add("topbar", "removed", "no top bar on the narrow screen");
        }
    }
    for k in ["bottombar", "sheet", "modal"] {
        if !has(wide, k) && has(narrow, k) && !t.iter().any(|x| x.to == k) {
            t.push(Transition {
                from: "none".into(),
                to: k.into(),
                note: format!("a {k} appears only on the narrow screen"),
            });
        }
    }
    t
}

fn count_map<I: IntoIterator<Item = String>>(it: I) -> Vec<(String, usize)> {
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    for v in it {
        *m.entry(v).or_insert(0) += 1;
    }
    let mut v: Vec<(String, usize)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(TOKEN_TOP);
    v
}

/// Design tokens in use: colours, type scale, spacing, radii, shadows, most used first.
pub fn tokens(s: &DesignSnapshot) -> serde_json::Value {
    use serde_json::json;
    let get = |k: &'static str| {
        s.nodes
            .iter()
            .filter_map(move |n| n.s.get(k).cloned())
            .filter(|v| {
                !v.is_empty()
                    && v != "none"
                    && v != "normal"
                    && v != "0px"
                    && v != "rgba(0, 0, 0, 0)"
            })
    };
    let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
    for v in s
        .nodes
        .iter()
        .filter_map(|n| n.s.get("font-size").and_then(|v| px(v)))
    {
        *sizes.entry(fmt_px(v)).or_insert(0) += 1;
    }
    let mut scale: Vec<(f64, String, usize)> = sizes
        .iter()
        .map(|(k, n)| (px(k).unwrap_or(0.0), k.clone(), *n))
        .collect();
    scale.sort_by(|a, b| cmpf(a.0, b.0));
    let spacing: Vec<String> = s
        .nodes
        .iter()
        .flat_map(|n| {
            ["padding", "gap"]
                .iter()
                .filter_map(|k| n.s.get(*k).cloned())
                .collect::<Vec<_>>()
        })
        .flat_map(|v| v.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .filter(|v| v.ends_with("px") && v != "0px")
        .collect();
    let list = |c: Vec<(String, usize)>| {
        c.iter()
            .map(|(v, n)| json!({"value": v, "uses": n}))
            .collect::<Vec<_>>()
    };
    json!({
        "colors": list(count_map(get("color").chain(get("background-color")))),
        "typeScale": scale.iter().map(|(_, k, n)| json!({"size": k, "uses": n})).collect::<Vec<_>>(),
        "fontFamilies": list(count_map(get("font-family"))),
        "weights": list(count_map(get("font-weight"))),
        "spacing": list(count_map(spacing)),
        "radius": list(count_map(get("border-radius"))),
        "shadows": list(count_map(get("box-shadow"))),
    })
}
fn fmt_px(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}px", v as i64)
    } else {
        format!("{v}px")
    }
}

/// The component inventory: sibling subtrees that repeat (same tag shape one level deep), grouped by shape.
pub fn components(s: &DesignSnapshot) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut kids: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for n in s.nodes.iter().filter(|n| n.p >= 0) {
        kids.entry(n.p as usize).or_default().push(n.i);
    }
    let sig = |i: usize| -> String {
        let mut inner: Vec<String> = kids
            .get(&i)
            .map(|c| c.iter().map(|&k| s.nodes[k].tag.clone()).collect())
            .unwrap_or_default();
        inner.truncate(6);
        if inner.is_empty() {
            // a leaf repeats as a component only when its box is the same size every time
            let b = s.nodes[i].r#box;
            return format!("{}[{}x{}]", s.nodes[i].tag, r2(b[2]), r2(b[3]));
        }
        format!("{}({})", s.nodes[i].tag, inner.join(","))
    };
    let mut groups: BTreeMap<String, (usize, Vec<usize>)> = BTreeMap::new();
    for (parent, cs) in &kids {
        let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &c in cs {
            if s.nodes[c].r#box[2] > 0.0 && s.nodes[c].r#box[3] > 0.0 {
                by.entry(sig(c)).or_default().push(c);
            }
        }
        for (sg, v) in by {
            if v.len() >= COMPONENT_MIN_REPEAT {
                let e = groups.entry(sg).or_insert((0, vec![]));
                e.0 += v.len();
                e.1.push(*parent);
            }
        }
    }
    let mut out: Vec<(usize, String, serde_json::Value)> = vec![];
    for (sg, (n, parents)) in groups {
        let first = parents[0];
        let sample = kids[&first]
            .iter()
            .copied()
            .find(|&c| sig(c) == sg)
            .unwrap_or(first);
        let b = s.nodes[sample].r#box;
        out.push((n, sg.clone(), json!({ "shape": sg, "count": n, "lists": parents.len(), "sampleSize": [r2(b[2]), r2(b[3])], "sampleName": s.nodes[sample].name })));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    out.into_iter().map(|x| x.2).collect()
}

/// The structure difference of two screens (ours against a reference) in plain words; empty when they match on these terms.
pub fn structure_diff(a: &Structure, b: &Structure) -> Vec<String> {
    let mut o = vec![];
    let mut cmp = |label: &str, x: String, y: String| {
        if x != y {
            o.push(format!("{label}: {x} vs {y}"));
        }
    };
    cmp(
        "navigation placement",
        a.nav_placement.clone(),
        b.nav_placement.clone(),
    );
    cmp(
        "navigation columns before content",
        a.nav_columns.to_string(),
        b.nav_columns.to_string(),
    );
    cmp(
        "content columns",
        a.content_columns.to_string(),
        b.content_columns.to_string(),
    );
    cmp(
        "master/detail",
        a.master_detail.to_string(),
        b.master_detail.to_string(),
    );
    cmp(
        "details open as",
        a.details_open.clone(),
        b.details_open.clone(),
    );
    if (a.content_max_width - b.content_max_width).abs() > 24.0 {
        cmp(
            "content max width",
            format!("{}px", a.content_max_width),
            format!("{}px", b.content_max_width),
        );
    }
    let kinds = |s: &Structure| -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for r in &s.regions {
            *m.entry(r.kind.clone()).or_insert(0) += 1;
        }
        m
    };
    let (ka, kb) = (kinds(a), kinds(b));
    for k in ka.keys().chain(kb.keys()).collect::<BTreeSet<_>>() {
        cmp(
            &format!("{k} regions"),
            ka.get(k).unwrap_or(&0).to_string(),
            kb.get(k).unwrap_or(&0).to_string(),
        );
    }
    for k in ["rail", "sidebar", "list-pane", "detail-pane"] {
        if let (Some(x), Some(y)) = (
            a.regions.iter().find(|r| r.kind == k),
            b.regions.iter().find(|r| r.kind == k),
        ) {
            if (x.w - y.w).abs() > 24.0 {
                o.push(format!("{k} width: {}px vs {}px", x.w, y.w));
            }
        }
    }
    o
}
/// Differences between two transition lists (same wide/narrow pair), keyed by what the wide region became.
pub fn transitions_diff(a: &[Transition], b: &[Transition]) -> Vec<String> {
    let key = |t: &[Transition]| -> BTreeMap<String, String> {
        t.iter().map(|x| (x.from.clone(), x.to.clone())).collect()
    };
    let (ma, mb) = (key(a), key(b));
    let mut o = vec![];
    for k in ma.keys().chain(mb.keys()).collect::<BTreeSet<_>>() {
        let (x, y) = (
            ma.get(k).map(String::as_str).unwrap_or("absent"),
            mb.get(k).map(String::as_str).unwrap_or("absent"),
        );
        if x != y {
            o.push(format!("{k} on the narrow screen: {x} vs {y}"));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(i: usize, p: i64, tag: &str, b: [f64; 4]) -> DNode {
        DNode {
            i,
            p,
            tag: tag.into(),
            r#box: b,
            ..Default::default()
        }
    }
    fn snap(w: f64, h: f64, nodes: Vec<DNode>) -> DesignSnapshot {
        DesignSnapshot {
            schema: DESIGN_SCHEMA.into(),
            product: "p".into(),
            screen: "s".into(),
            viewport: format!("{w}x{h}"),
            width: w,
            height: h,
            seat: String::new(),
            archetype: None,
            image: None,
            completeness: Default::default(),
            warnings: vec![],
            loading: false,
            nodes,
        }
    }
    fn root(w: f64, h: f64) -> Vec<DNode> {
        vec![
            n(0, -1, "html", [0.0, 0.0, w, h]),
            n(1, 0, "body", [0.0, 0.0, w, h]),
        ]
    }
    fn desktop() -> DesignSnapshot {
        let mut nav = n(2, 1, "nav", [0.0, 0.0, 56.0, 900.0]);
        nav.role = Some("navigation".into());
        let mut list = n(3, 1, "div", [56.0, 0.0, 400.0, 900.0]);
        list.scroll = true;
        let mut main = n(4, 1, "main", [456.0, 0.0, 984.0, 900.0]);
        main.scroll = true;
        let mut v = root(1440.0, 900.0);
        v.extend([nav, list, main]);
        snap(1440.0, 900.0, v)
    }
    fn phone() -> DesignSnapshot {
        let mut bar = n(2, 1, "nav", [0.0, 788.0, 390.0, 56.0]);
        bar.role = Some("navigation".into());
        bar.pos = Some("fixed".into());
        let mut v = root(390.0, 844.0);
        v.extend([bar, n(3, 1, "main", [0.0, 0.0, 390.0, 788.0])]);
        snap(390.0, 844.0, v)
    }
    /// a phone page with a dimmed backdrop and a short fixed box docked to the bottom that holds three links
    /// (Google, Apple, e-mail): a sign-up sheet, not a bottom navigation
    fn signup_sheet(role: Option<&str>, modal: bool, backdrop: bool) -> DesignSnapshot {
        let mut v = root(390.0, 844.0);
        v.push(n(2, 1, "main", [0.0, 0.0, 390.0, 844.0]));
        let mut next = 3;
        let mut parent = 1;
        if backdrop {
            let mut b = n(next, 1, "div", [0.0, 0.0, 390.0, 844.0]);
            b.pos = Some("fixed".into());
            b.s.insert("background-color".into(), "rgba(0, 0, 0, 0.5)".into());
            v.push(b);
            parent = next as i64;
            next += 1;
        }
        let mut sheet = n(next, parent, "div", [0.0, 690.0, 390.0, 154.0]);
        sheet.pos = Some("fixed".into());
        sheet.role = role.map(String::from);
        sheet.modal = modal;
        v.push(sheet);
        for (k, name) in ["Continue with Google", "Continue with Apple", "Use e-mail"].iter().enumerate() {
            let mut a = n(next + 1 + k, next as i64, "a", [16.0, 700.0 + 44.0 * k as f64, 358.0, 40.0]);
            a.name = Some((*name).into());
            v.push(a);
        }
        snap(390.0, 844.0, v)
    }
    #[test]
    fn a_fixed_bottom_box_over_a_backdrop_is_a_sheet_not_a_bottom_nav() {
        let st = derive_structure(&signup_sheet(None, false, true));
        let kinds: Vec<&str> = st.regions.iter().map(|r| r.kind.as_str()).collect();
        assert!(kinds.contains(&"sheet"), "{kinds:?}");
        assert!(!kinds.contains(&"bottombar"), "{kinds:?}");
        assert_ne!(st.nav_placement, "bottom");
        assert_eq!(st.details_open, "sheet");
    }
    #[test]
    fn a_fixed_bottom_box_with_aria_modal_is_a_sheet_without_a_backdrop() {
        let st = derive_structure(&signup_sheet(None, true, false));
        let kinds: Vec<&str> = st.regions.iter().map(|r| r.kind.as_str()).collect();
        assert!(kinds.contains(&"sheet") && !kinds.contains(&"bottombar"), "{kinds:?}");
        let st = derive_structure(&signup_sheet(Some("dialog"), false, false));
        assert!(st.regions.iter().any(|r| r.kind == "sheet"));
        assert_ne!(st.nav_placement, "bottom");
    }
    #[test]
    fn the_same_box_without_a_backdrop_or_dialog_semantics_stays_a_bottom_bar() {
        let st = derive_structure(&signup_sheet(None, false, false));
        assert!(st.regions.iter().any(|r| r.kind == "bottombar"), "{:?}", st.regions);
        assert!(!st.regions.iter().any(|r| r.kind == "sheet"));
    }
    #[test]
    fn rail_list_main_desktop() {
        let st = derive_structure(&desktop());
        let kinds: Vec<&str> = st.regions.iter().map(|r| r.kind.as_str()).collect();
        assert_eq!(kinds, ["rail", "list-pane", "main"]);
        assert_eq!(st.nav_placement, "left-rail");
        assert_eq!((st.nav_columns, st.content_columns), (1, 2));
        assert!(st.master_detail);
        assert_eq!(st.details_open, "none");
        assert!(st.regions[1].scrolls);
    }
    #[test]
    fn phone_bottom_bar() {
        let st = derive_structure(&phone());
        assert_eq!(st.nav_placement, "bottom");
        assert_eq!(st.nav_columns, 0);
        assert!(!st.master_detail);
        assert!(st
            .regions
            .iter()
            .any(|r| r.kind == "bottombar" && r.edge == "bottom"));
    }
    #[test]
    fn transitions_rail_to_bottom_and_list_to_screen() {
        let t = transitions(&derive_structure(&desktop()), &derive_structure(&phone()));
        let pairs: Vec<(&str, &str)> = t.iter().map(|x| (x.from.as_str(), x.to.as_str())).collect();
        assert_eq!(pairs, [("rail", "bottombar"), ("list-pane", "own screen")]);
    }
    #[test]
    fn top_bar_layout_has_no_columns() {
        let mut hdr = n(2, 1, "header", [0.0, 0.0, 1440.0, 64.0]);
        hdr.role = Some("banner".into());
        let mut nav = n(3, 2, "nav", [200.0, 10.0, 600.0, 40.0]);
        nav.role = Some("navigation".into());
        let mut main = n(4, 1, "main", [0.0, 64.0, 1440.0, 836.0]);
        main.scroll = true;
        let mut v = root(1440.0, 900.0);
        v.extend([hdr, nav, main]);
        let st = derive_structure(&snap(1440.0, 900.0, v));
        assert_eq!(st.nav_placement, "top");
        assert_eq!((st.nav_columns, st.content_columns), (0, 1));
        assert!(!st.master_detail);
    }
    #[test]
    fn dialog_kinds() {
        let mut pop = n(2, 1, "div", [900.0, 100.0, 320.0, 300.0]);
        pop.role = Some("dialog".into());
        let mut v = root(1440.0, 900.0);
        v.push(pop);
        assert_eq!(
            derive_structure(&snap(1440.0, 900.0, v)).details_open,
            "popover"
        );
        let mut sh = n(2, 1, "div", [0.0, 500.0, 390.0, 344.0]);
        sh.role = Some("dialog".into());
        let mut v = root(390.0, 844.0);
        v.push(sh);
        assert_eq!(
            derive_structure(&snap(390.0, 844.0, v)).details_open,
            "sheet"
        );
        let mut md = n(2, 1, "div", [200.0, 100.0, 900.0, 600.0]);
        md.role = Some("dialog".into());
        md.modal = true;
        let mut v = root(1440.0, 900.0);
        v.push(md);
        assert_eq!(
            derive_structure(&snap(1440.0, 900.0, v)).details_open,
            "modal"
        );
    }
    #[test]
    fn structure_diff_in_words() {
        let a = derive_structure(&desktop());
        let mut b = a.clone();
        b.nav_placement = "top".into();
        b.master_detail = false;
        let d = structure_diff(&a, &b);
        assert!(d.contains(&"navigation placement: left-rail vs top".to_string()));
        assert!(d.contains(&"master/detail: true vs false".to_string()));
        assert!(structure_diff(&a, &a).is_empty());
    }
    #[test]
    fn components_group_repeats() {
        let mut v = vec![
            n(0, -1, "html", [0.0, 0.0, 100.0, 100.0]),
            n(1, 0, "ul", [0.0, 0.0, 100.0, 100.0]),
        ];
        for k in 0..4usize {
            let li = 2 + k * 2;
            v.push(n(li, 1, "li", [0.0, k as f64 * 20.0, 100.0, 20.0]));
            v.push(n(
                li + 1,
                li as i64,
                "span",
                [0.0, k as f64 * 20.0, 50.0, 20.0],
            ));
        }
        let c = components(&snap(100.0, 100.0, v));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0]["count"], 4);
    }
    #[test]
    fn tokens_count_styles() {
        let mut s = desktop();
        s.nodes[2].s.insert("font-size".into(), "14px".into());
        s.nodes[3].s.insert("font-size".into(), "14px".into());
        s.nodes[4].s.insert("font-size".into(), "20px".into());
        let t = tokens(&s);
        assert_eq!(t["typeScale"][0]["size"], "14px");
        assert_eq!(t["typeScale"][0]["uses"], 2);
    }
    #[test]
    fn nested_wrappers_are_not_columns() {
        // html > body > div > main(landmark, full width) > div > [aside rail | div list | div main]
        let mut v = root(1440.0, 900.0);
        v.push(n(2, 1, "div", [0.0, 0.0, 1440.0, 900.0]));
        let mut m = n(3, 2, "main", [0.0, 0.0, 1440.0, 900.0]);
        m.role = Some("main".into());
        v.push(m);
        v.push(n(4, 3, "div", [0.0, 0.0, 1440.0, 900.0]));
        let mut rail = n(5, 4, "aside", [0.0, 0.0, 56.0, 900.0]);
        rail.role = Some("complementary".into());
        v.push(rail);
        let mut nav = n(6, 5, "nav", [0.0, 8.0, 55.0, 892.0]);
        nav.role = Some("navigation".into());
        v.push(nav);
        v.push(n(7, 4, "div", [56.0, 0.0, 1384.0, 900.0]));
        v.push(n(8, 7, "div", [56.0, 0.0, 400.0, 900.0]));
        v.push(n(9, 7, "div", [456.0, 0.0, 984.0, 900.0]));
        let st = derive_structure(&snap(1440.0, 900.0, v));
        let kinds: Vec<&str> = st.regions.iter().map(|r| r.kind.as_str()).collect();
        assert_eq!(kinds, ["rail", "list-pane", "main"], "{:?}", st.regions);
        assert!(st.master_detail);
    }
    #[test]
    fn a_bottom_bar_inside_a_full_width_main_is_still_a_bar() {
        let mut v = root(390.0, 844.0);
        let mut m = n(2, 1, "main", [0.0, 0.0, 390.0, 844.0]);
        m.role = Some("main".into());
        v.push(m);
        let mut bar = n(3, 2, "div", [0.0, 780.0, 390.0, 64.0]);
        bar.pos = Some("fixed".into());
        v.push(bar);
        for k in 0..4usize {
            let mut a = n(4 + k, 3, "a", [k as f64 * 90.0, 790.0, 40.0, 40.0]);
            a.role = Some("link".into());
            v.push(a);
        }
        let st = derive_structure(&snap(390.0, 844.0, v));
        assert_eq!(st.nav_placement, "bottom", "{:?}", st.regions);
    }
    #[test]
    fn an_inset_floating_tab_bar_is_a_bottom_bar() {
        let mut v = root(390.0, 844.0);
        v.push(n(2, 1, "main", [0.0, 0.0, 390.0, 844.0]));
        let mut nav = n(3, 2, "nav", [12.0, 784.0, 366.0, 48.0]);
        nav.role = Some("navigation".into());
        v.push(nav);
        let st = derive_structure(&snap(390.0, 844.0, v));
        assert_eq!(st.nav_placement, "bottom", "{:?}", st.regions);
        assert_eq!(
            st.regions
                .iter()
                .find(|r| r.kind == "bottombar")
                .map(|r| r.edge.as_str()),
            Some("bottom")
        );
    }
    #[test]
    fn an_unlabelled_fixed_floating_box_is_a_popover() {
        let mut v = root(1440.0, 900.0);
        v.push(n(2, 1, "main", [0.0, 0.0, 1440.0, 900.0]));
        let mut f = n(3, 2, "div", [1076.0, 69.0, 352.0, 287.0]);
        f.pos = Some("fixed".into());
        v.push(f);
        let st = derive_structure(&snap(1440.0, 900.0, v));
        assert_eq!(st.details_open, "popover", "{:?}", st.regions);
    }
    #[test]
    fn structure_limits_judge_only_what_is_named() {
        let st = derive_structure(&desktop());
        let r = check_limits(
            &st,
            &serde_json::json!({ "navColumns": "<=2", "contentColumns": "=1", "navPlacement": ["top"] }),
        );
        let pass: Vec<(String, bool)> = r
            .iter()
            .map(|x| {
                (
                    x["id"].as_str().unwrap().to_string(),
                    x["pass"].as_bool().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            pass,
            [
                ("navColumns".to_string(), true),
                ("contentColumns".to_string(), false),
                ("navPlacement".to_string(), false)
            ]
        );
        assert!(check_limits(&st, &serde_json::json!({})).is_empty());
    }
    #[test]
    fn problems_reject_bad_order() {
        let mut s = desktop();
        s.nodes[2].p = 9;
        assert!(!s.problems().is_empty());
        assert!(desktop().problems().is_empty());
    }
}
