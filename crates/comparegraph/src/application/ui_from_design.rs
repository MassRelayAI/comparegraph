//! `ui from-design`: turn the design copies of a ui root (ui-design/1, `ui/<product>/design/*.json`, what
//! `tools/ui/design-capture.mjs` writes) into ui-evidence/1 files (`ui/<product>/<screen>/<state>/<viewport>-<seat>.json`)
//! that every other `ui` verb reads (products, screens, show, diff, matrix, system ...). The design copy carries geometry
//! and computed styles, not the probe's counts, so the fourteen metrics are written as unmeasured (value null), never as
//! a pass or a fail; layout and style are derived from the nodes. A capture that looked like a loading screen is written
//! in the state `loading-skeleton`, so no verb scores it as the finished page.
#![allow(clippy::result_large_err)] // serde_json::Value is larger with arbitrary_precision
use super::ui::need_token;
use super::{AppError, Result};
use crate::domain::ui::*;
use crate::domain::ui_checks::{hex_of, looks_loading, parse_color};
use crate::domain::ui_design::*;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub struct ConvertOpts<'a> {
    pub product: Option<&'a str>,
    /// the evidence `version` (a digest or sha, never `latest`)
    pub version: &'a str,
    /// the state of a capture that is not a loading screen (default populated)
    pub state: &'a str,
    pub dry_run: bool,
}
fn sha_hex(b: &[u8]) -> String {
    comparegraph_core::domain::actionlog::sha256_hex(b)
}
fn io(p: &Path) -> impl FnOnce(std::io::Error) -> AppError + '_ {
    move |e| AppError::Io(p.to_path_buf(), e)
}
fn bad(msg: String) -> AppError {
    AppError::InvalidArguments(msg)
}
fn kind_of(k: &str) -> &'static str {
    match k {
        "rail" => "rail",
        "sidebar" => "sidebar",
        "list-pane" => "list",
        "main" => "main",
        "topbar" => "topbar",
        "bottombar" => "bottombar",
        _ => "panel", // detail-pane, sheet, modal, popover
    }
}
fn counted(it: impl Iterator<Item = String>) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    for k in it {
        *m.entry(k).or_insert(0u64) += 1;
    }
    m
}
fn num(v: f64) -> Value {
    serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}
fn style_of(s: &DesignSnapshot) -> Value {
    let get = |k: &'static str| s.nodes.iter().filter_map(move |n| n.s.get(k).cloned());
    let hex = |v: String| parse_color(&v).filter(|c| c.a > 0.0).map(|c| hex_of(&c));
    let sizes = counted(get("font-size").filter(|v| v.ends_with("px")));
    let weights = counted(get("font-weight"));
    let mut families: Vec<String> = counted(get("font-family").map(|f| f.split(',').next().unwrap_or("").trim().trim_matches('"').to_string()))
        .into_keys()
        .filter(|f| !f.is_empty())
        .collect();
    families.sort();
    let text = counted(get("color").filter_map(hex));
    let background = counted(get("background-color").filter_map(hex));
    let mut distinct: Vec<&String> = text.keys().chain(background.keys()).collect();
    distinct.sort();
    distinct.dedup();
    let space = counted(
        s.nodes
            .iter()
            .flat_map(|n| ["padding", "gap"].iter().filter_map(|k| n.s.get(*k).cloned()).collect::<Vec<_>>())
            .flat_map(|v| v.split_whitespace().map(str::to_string).collect::<Vec<_>>())
            .filter(|v| v.ends_with("px") && v != "0px"),
    );
    let on4 = space.iter().filter(|(k, _)| k.trim_end_matches("px").parse::<f64>().is_ok_and(|x| (x / 4.0).fract() == 0.0)).map(|(_, n)| *n).sum::<u64>();
    let total: u64 = space.values().sum();
    let radius = counted(get("border-radius").filter(|v| v != "0px"));
    let shadows = get("box-shadow").filter(|v| v != "none").count() as u64;
    let vp = s.width * s.height;
    let elems = s.nodes.len() as f64;
    let texts = s.nodes.iter().filter(|n| n.name.as_deref().is_some_and(|x| !x.is_empty())).count() as f64;
    let covered: f64 = s.nodes.iter().filter(|n| n.p == 1).map(|n| n.r#box[2] * n.r#box[3]).sum::<f64>().min(vp);
    json!({
        "type": { "sizes": sizes, "distinctSizes": sizes.len(), "weights": weights, "families": families, "lineHeights": counted(get("line-height")) },
        "color": { "text": text, "background": background, "border": {}, "distinctColors": distinct.len(), "accent": null, "lowContrast": [] },
        "space": { "values": space, "distinctValues": space.len(), "onScale4": if total == 0 { 1.0 } else { (on4 as f64 / total as f64 * 100.0).round() / 100.0 } },
        "shape": { "radius": radius, "shadows": shadows, "borders": 0 },
        "density": {
            "textPerKpx": (texts / (vp / 1000.0) * 100.0).round() / 100.0,
            "elementsPerKpx": (elems / (vp / 1000.0) * 100.0).round() / 100.0,
            "whitespaceRatio": if vp > 0.0 { ((1.0 - covered / vp).max(0.0) * 100.0).round() / 100.0 } else { 0.0 },
        },
        "motion": { "transitions": 0 },
    })
}
/// One design copy as one evidence file, validated against the evidence rules before it is returned.
pub fn evidence_of(s: &DesignSnapshot, version: &str, state: &str) -> std::result::Result<UiEvidence, String> {
    let img = s.image.as_ref().ok_or("no image: the design copy has no screenshot, so there is no blob to cite")?;
    let state = if looks_loading(s) { "loading-skeleton" } else { state };
    let regions: Vec<Value> = derive_regions(s)
        .iter()
        .map(|r| json!({ "kind": kind_of(&r.kind), "x": num(r.x), "y": num(r.y), "w": num(r.w), "h": num(r.h) }))
        .collect();
    let dom = sha_hex(&serde_json::to_vec(&s.nodes).map_err(|e| e.to_string())?);
    let seat = if SEATS.contains(&s.seat.as_str()) { s.seat.as_str() } else { "ref" };
    let mut metrics = Map::new();
    for k in 1..=METRIC_COUNT {
        metrics.insert(
            format!("E{k}"),
            json!({ "value": null, "limit": null, "pass": false, "detail": ["unmeasured: converted from a design copy, which has geometry and styles but not the probe's counts"] }),
        );
    }
    let archetype = s.archetype.as_deref().filter(|a| ARCHETYPES.contains(a));
    let v = json!({
        "schema": EVIDENCE_SCHEMA, "product": s.product, "version": version, "screen": s.screen, "state": state,
        "route": format!("/{}", s.screen), "viewport": s.viewport, "seat": seat, "locale": DEFAULT_LOCALE, "theme": DEFAULT_THEME,
        "domHash": dom, "archetype": archetype, "fixture": null, "masks": [], "unstable": false,
        "image": { "sha256": img.sha256, "file": format!("blobs/{}.png", img.sha256), "dhash": null },
        "metrics": metrics,
        "layout": { "regions": regions, "primary": null, "contentStart": null },
        "flow": null,
        "probe": { "source": "design-capture", "warnings": s.warnings },
        "meta": { "convertedFrom": "ui-design/1", "nodes": s.nodes.len(), "loading": s.loading },
        "style": style_of(s),
    });
    let ev: UiEvidence = serde_json::from_value(v).map_err(|e| e.to_string())?;
    let p = ev.problems();
    if p.is_empty() {
        Ok(ev)
    } else {
        Err(p.join("; "))
    }
}
pub fn from_design(from: &Path, out: &Path, max_nodes: usize, o: &ConvertOpts) -> Result<Value> {
    if o.version.is_empty() || o.version == "latest" {
        return Err(bad("--version must be a digest or sha, never empty or `latest`".into()));
    }
    if !STATES.contains(&o.state) {
        return Err(bad(format!("--state `{}` must be one of {}", o.state, STATES.join("|"))));
    }
    let ui = from.join("ui");
    let mut products: Vec<String> = match o.product {
        Some(p) => {
            need_token("product", p)?;
            vec![p.to_string()]
        }
        None => std::fs::read_dir(&ui)
            .map_err(|_| AppError::NotFound(format!("{} does not exist: pass --ui-root, or capture with tools/ui/design-capture.mjs", ui.display())))?
            .flatten()
            .filter(|e| e.path().join("design").is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect(),
    };
    products.sort();
    let (mut written, mut skipped, mut files) = (0usize, vec![], vec![]);
    let mut read = 0usize;
    for product in &products {
        let dir = ui.join(product).join("design");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .map_err(|_| AppError::NotFound(format!("`{product}` has no design copies: {} does not exist", dir.display())))?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        for n in names {
            read += 1;
            if read > max_nodes {
                skipped.push(format!("{product}/design/{n}: over --max-nodes {max_nodes}"));
                continue;
            }
            let rel = format!("{product}/design/{n}");
            let parsed = std::fs::read_to_string(dir.join(&n))
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<DesignSnapshot>(&t).map_err(|e| e.to_string()));
            let s = match parsed {
                Ok(s) if s.problems().is_empty() => s,
                Ok(s) => {
                    skipped.push(format!("{rel}: {}", s.problems().join("; ")));
                    continue;
                }
                Err(e) => {
                    skipped.push(format!("{rel}: {e}"));
                    continue;
                }
            };
            if s.product != *product || !token_ok(&s.screen) {
                skipped.push(format!("{rel}: product or screen does not match the path"));
                continue;
            }
            let ev = match evidence_of(&s, o.version, o.state) {
                Ok(e) => e,
                Err(e) => {
                    skipped.push(format!("{rel}: {e}"));
                    continue;
                }
            };
            let dest = format!("ui/{}/{}/{}/{}.json", ev.product, ev.screen, ev.state, ev.stem());
            if !o.dry_run {
                let blob_from = ui.join(&ev.image.file);
                let blob_to = out.join("ui").join(&ev.image.file);
                if blob_from != blob_to {
                    match std::fs::read(&blob_from) {
                        Ok(b) if sha_hex(&b) == ev.image.sha256 => {
                            std::fs::create_dir_all(blob_to.parent().unwrap()).map_err(io(&blob_to))?;
                            std::fs::write(&blob_to, b).map_err(io(&blob_to))?;
                        }
                        Ok(_) => {
                            skipped.push(format!("{rel}: the screenshot {} does not match its sha256", ev.image.file));
                            continue;
                        }
                        Err(_) => {
                            skipped.push(format!("{rel}: the screenshot {} is missing", ev.image.file));
                            continue;
                        }
                    }
                } else if !blob_from.is_file() {
                    skipped.push(format!("{rel}: the screenshot {} is missing", ev.image.file));
                    continue;
                }
                let target = out.join(&dest);
                std::fs::create_dir_all(target.parent().unwrap()).map_err(io(&target))?;
                let text = format!("{}\n", serde_json::to_string_pretty(&ev).map_err(|e| bad(e.to_string()))?);
                std::fs::write(&target, text).map_err(io(&target))?;
            }
            written += 1;
            files.push(json!({ "from": rel, "to": dest, "state": ev.state, "unmeasuredMetrics": METRIC_COUNT }));
        }
    }
    Ok(json!({
        "schema": "ui-from-design/1", "written": written, "dryRun": o.dry_run, "files": files, "skipped": skipped,
        "note": "metrics E1..E14 are unmeasured (value null): a design copy has no probe counts; layout and style are derived from its nodes",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snap(loading: bool) -> DesignSnapshot {
        let mut nodes = vec![
            DNode { i: 0, p: -1, tag: "html".into(), r#box: [0.0, 0.0, 390.0, 844.0], ..Default::default() },
            DNode { i: 1, p: 0, tag: "body".into(), r#box: [0.0, 0.0, 390.0, 844.0], ..Default::default() },
        ];
        for k in 0..4 {
            nodes.push(DNode {
                i: 2 + k,
                p: 1,
                tag: "p".into(),
                name: Some(if loading { "Loading...".into() } else { format!("Row {k}") }),
                r#box: [0.0, 40.0 * k as f64, 390.0, 40.0],
                ..Default::default()
            });
        }
        DesignSnapshot {
            schema: DESIGN_SCHEMA.into(),
            product: "p".into(),
            screen: "home".into(),
            viewport: "390x844".into(),
            width: 390.0,
            height: 844.0,
            seat: "ref".into(),
            archetype: None,
            image: Some(DImage { file: format!("blobs/{}.png", "a".repeat(64)), sha256: "a".repeat(64) }),
            completeness: Default::default(),
            warnings: vec![],
            loading: false,
            nodes,
        }
    }
    #[test]
    fn a_design_copy_becomes_valid_evidence_with_unmeasured_metrics() {
        let ev = evidence_of(&snap(false), "design-capture", "populated").unwrap();
        assert!(ev.problems().is_empty());
        assert_eq!(ev.state, "populated");
        assert_eq!(ev.metrics.len(), METRIC_COUNT);
        assert!(ev.metrics.values().all(|m| m.value.is_null() && !m.pass));
        assert_eq!(ev.stem(), "390x844-ref");
    }
    #[test]
    fn a_loading_capture_is_not_filed_as_the_finished_page() {
        let ev = evidence_of(&snap(true), "design-capture", "populated").unwrap();
        assert_eq!(ev.state, "loading-skeleton");
    }
    #[test]
    fn no_screenshot_no_evidence() {
        let mut s = snap(false);
        s.image = None;
        assert!(evidence_of(&s, "v", "populated").unwrap_err().contains("no image"));
    }
}
