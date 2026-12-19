// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818,
// crates/scoregraph-core/src/gate.rs: `compare`, `gate`, the exit codes and their order;
// crates/scoregraph-core/src/ruleset.rs: the idea of `loosenings`), Copyright 2026 The scoregraph authors, Apache-2.0.
// Changed here: the gate compares plain units (a review cell, or anything with a score and a band), and the rules it
// guards are a review rubric; a loosening is allowed only by a `decision/1` bound to the head rubric's snapshot
// (decision.rs), and then it warns instead of blocking.
//! The regression gate: does the head score lower than the base beyond the base's measured noise?
//!
//! The head is judged under the BASE rules, and also under its own when they differ, and the gate takes every reason
//! from both, so a head that changes the rules and the product together cannot buy a pass with the rule change. For a
//! scored review the rules are the rubric: a rubric saved under a new name with a lower target, a dropped dimension or
//! a narrower `applies_to` is a loosening and blocks by itself, unless a recorded decision allows it: then it warns, and the
//! head is still judged under the base rubric, so a decision approves the rule change, never a drop in the same round.
//!
//! | code | meaning |
//! |---|---|
//! | 0 | nothing blocks (warnings may be listed) |
//! | 10 | a unit that met its target on the base is below it on the head |
//! | 11 | the score dropped beyond the base's noise band |
//! | 12 | coverage dropped: a unit measured on the base is not measured on the head (a skipped check is not a pass) |
//! | 13 | the rules were loosened without a decision that allows it |
//!
//! When several reasons block, the code is the first of 13, 10, 12, 11 (a skipped check explains a drop, so it is named
//! first). Noise is the base's only: the head is the thing under test and cannot widen its own tolerance. Zero measured
//! units on either side is refused, never green.
use crate::decision::Decision;
use crate::noise;
use crate::review::{Rubric, Run};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const EXIT_OK: i32 = 0;
pub const EXIT_UNIT_FELL: i32 = 10;
pub const EXIT_SCORE_DROP: i32 = 11;
pub const EXIT_COVERAGE_DROP: i32 = 12;
pub const EXIT_LOOSENED: i32 = 13;
// a skipped check explains a score drop, so coverage is named before the drop
const PRIORITY: [i32; 4] = [EXIT_LOOSENED, EXIT_UNIT_FELL, EXIT_COVERAGE_DROP, EXIT_SCORE_DROP];
const EPS: f64 = 1e-9;

/// One scored thing on one side: a review cell (`item/dimension`), a rule, a family.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// `None` = applicable and not measured.
    pub score: Option<f64>,
    /// The noise band of this unit, in the unit of `score`.
    pub band: f64,
    pub weight: f64,
    /// Did it meet its target? `None` when it has none or is not measured.
    pub met: Option<bool>,
    /// A unit that may block by falling below its target; otherwise the fall is a warning.
    pub blocking: bool,
}

/// Every applicable unit of one side, by id.
pub type Side = BTreeMap<String, Unit>;

/// The weighted mean of the measured units, its band and the coverage (measured / applicable).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Total {
    pub score: Option<f64>,
    pub band: f64,
    pub coverage: f64,
    pub measured: usize,
    pub applicable: usize,
}

pub fn total(side: &Side) -> Total {
    let meas: Vec<(&Unit, f64)> = side.values().filter_map(|u| u.score.map(|s| (u, s))).collect();
    let w: f64 = meas.iter().map(|(u, _)| u.weight).sum();
    let score = (w > 0.0).then(|| noise::round6(meas.iter().map(|(u, s)| u.weight * s).sum::<f64>() / w));
    let band = noise::combine(&meas.iter().map(|(u, _)| (u.weight, u.band)).collect::<Vec<_>>());
    let coverage = if side.is_empty() { 0.0 } else { noise::round6(meas.len() as f64 / side.len() as f64) };
    Total { score, band, coverage, measured: meas.len(), applicable: side.len() }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason {
    pub code: i32,
    /// block | warn
    pub level: String,
    /// The rules the comparison ran under (`-` for the rule diff itself).
    pub under: String,
    pub what: String,
}

fn block(code: i32, under: &str, what: String) -> Reason {
    Reason { code, level: "block".into(), under: under.into(), what }
}
fn warn(code: i32, under: &str, what: String) -> Reason {
    Reason { code, level: "warn".into(), under: under.into(), what }
}
fn n(x: f64) -> String {
    let s = format!("{:.4}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Compare a base and a head scored under the same rules.
pub fn compare(under: &str, base: &Side, head: &Side) -> Vec<Reason> {
    let mut out = vec![];
    for (id, b) in base {
        let h = head.get(id);
        if b.score.is_some() && h.is_none_or(|h| h.score.is_none()) {
            out.push(block(EXIT_COVERAGE_DROP, under, format!("{id} was measured on the base and is not on the head")));
            continue;
        }
        let Some(h) = h else { continue };
        if b.met == Some(true) && h.met == Some(false) {
            let msg = format!(
                "{id} met its target on the base ({}) and is below it on the head ({})",
                b.score.map_or("-".into(), n),
                h.score.map_or("-".into(), n)
            );
            out.push(if b.blocking || h.blocking { block(EXIT_UNIT_FELL, under, msg) } else { warn(EXIT_UNIT_FELL, under, msg) });
        }
    }
    let (tb, th) = (total(base), total(head));
    // noise is the BASE's measured band only: the head is the thing under test and cannot widen its own tolerance
    if let (Some(bs), Some(hs)) = (tb.score, th.score) {
        if bs - hs > tb.band + EPS {
            out.push(block(EXIT_SCORE_DROP, under, format!("score {} -> {}, beyond noise ±{}", n(bs), n(hs), n(tb.band))));
        }
    }
    if th.coverage + EPS < tb.coverage {
        out.push(block(
            EXIT_COVERAGE_DROP,
            under,
            format!("coverage {}/{} -> {}/{}", tb.measured, tb.applicable, th.measured, th.applicable),
        ));
    }
    out
}

/// The exit code of a list of reasons: the first blocking code in the order 13, 10, 12, 11, else 0.
pub fn exit_of(reasons: &[Reason]) -> i32 {
    let blocking: Vec<i32> = reasons.iter().filter(|r| r.level == "block").map(|r| r.code).collect();
    PRIORITY.into_iter().find(|c| blocking.contains(c)).unwrap_or(EXIT_OK)
}

// ---------------------------------------------------------------- scored reviews

/// One way a head rubric is easier than its base.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Loosening {
    pub dimension: String,
    /// removed | target-lowered | applies-narrowed | scale-changed
    pub what: String,
    pub detail: String,
    /// The decision that allows it, when one does.
    pub decision: Option<String>,
    pub allowed: bool,
}

/// What the head rubric lets through that the base held back. `items` are the items scored on either side: a dimension
/// that applied to one of them on the base and no longer does is narrowed.
pub fn rubric_loosenings(base: &Rubric, head: &Rubric, items: &BTreeSet<String>) -> Vec<Loosening> {
    let mut out = vec![];
    if (base.scale_min, base.scale_max) != (head.scale_min, head.scale_max) {
        out.push(Loosening {
            dimension: "*".into(),
            what: "scale-changed".into(),
            detail: format!("{}..{} -> {}..{}", n(base.scale_min), n(base.scale_max), n(head.scale_min), n(head.scale_max)),
            decision: None,
            allowed: false,
        });
    }
    for d in &base.dimensions {
        if head.dimension(&d.id).is_none() {
            out.push(Loosening { dimension: d.id.clone(), what: "removed".into(), detail: String::new(), decision: None, allowed: false });
            continue;
        }
        let (tb, th) = (base.target_of(&d.id), head.target_of(&d.id));
        if th < tb {
            out.push(Loosening { dimension: d.id.clone(), what: "target-lowered".into(), detail: format!("{} -> {}", n(tb), n(th)), decision: None, allowed: false });
        }
        let lost: Vec<&str> = items.iter().filter(|i| base.applies(&d.id, i) && !head.applies(&d.id, i)).map(String::as_str).collect();
        if !lost.is_empty() {
            out.push(Loosening { dimension: d.id.clone(), what: "applies-narrowed".into(), detail: lost.join(", "), decision: None, allowed: false });
        }
    }
    out
}

/// The cells of the runs as units under one rubric. Runs of one side are repeats of each other (two jurors of a round,
/// or a round scored twice): a cell's score is the median, its band the spread, capped at `cap` (a fraction of the
/// scale). Scores are normalised to 0..1 over the rubric's scale so the cap and the bands mean the same under every
/// rubric. Every (item, dimension) the rubric applies is a unit; one no run scored is applicable and unmeasured.
pub fn side_of_runs(rubric: &Rubric, runs: &[&Run], cap: f64) -> Side {
    let span = rubric.scale_max - rubric.scale_min;
    let norm = |s: f64| if span > 0.0 { (s - rubric.scale_min) / span } else { 0.0 };
    let items: BTreeSet<&str> = runs.iter().flat_map(|r| r.cells.iter().map(|c| c.item.as_str())).collect();
    let mut side = Side::new();
    for item in items {
        for d in rubric.dimensions.iter().filter(|d| rubric.applies(&d.id, item)) {
            let vals: Vec<f64> = runs
                .iter()
                .flat_map(|r| r.cells.iter())
                .filter(|c| c.item == item && c.dimension == d.id && c.status == "scored")
                .filter_map(|c| c.score)
                .map(norm)
                .collect();
            // a cell every run marks `na` is not applicable here: the juror said the dimension does not apply
            let all_na = vals.is_empty()
                && runs.iter().flat_map(|r| r.cells.iter()).any(|c| c.item == item && c.dimension == d.id && c.status == "na");
            if all_na {
                continue;
            }
            let rep = noise::of_repeats(&BTreeMap::from([(String::new(), vals)]), cap);
            let target = norm(rubric.target_of(&d.id));
            side.insert(
                format!("{item}/{}", d.id),
                Unit { score: rep.score, band: rep.band, weight: 1.0, met: rep.score.map(|s| s + EPS >= target), blocking: true },
            );
        }
    }
    side
}

/// What the gate saw and decided.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub base_rubric: String,
    pub head_rubric: String,
    pub loosenings: Vec<Loosening>,
    /// Under each rubric compared: its name, the base total, the head total.
    pub pairs: Vec<(String, Total, Total)>,
    pub reasons: Vec<Reason>,
    pub exit: i32,
}

/// The gate over scored reviews. `base_runs` and `head_runs` are the repeats of each side. Refuses (Err) when either
/// side has no scored cell under the base rubric. `decisions` are the ones the caller honours (logged in the action log);
/// one allows a loosening when it is bound to the head rubric's name and to the sha256 the head runs pinned.
pub fn gate_runs(base_rubric: &Rubric, head_rubric: &Rubric, base_runs: &[&Run], head_runs: &[&Run], cap: f64, decisions: &[Decision]) -> Result<Report, String> {
    let items: BTreeSet<String> = base_runs.iter().chain(head_runs).flat_map(|r| r.cells.iter().map(|c| c.item.clone())).collect();
    let mut loose = if base_rubric == head_rubric { vec![] } else { rubric_loosenings(base_rubric, head_rubric, &items) };
    let head_sha = head_runs.first().map_or("", |r| r.rubric.sha256.as_str());
    for l in &mut loose {
        if let Some(d) = decisions.iter().find(|d| d.allows_rubric(&base_rubric.name, &head_rubric.name, head_sha, l)) {
            (l.decision, l.allowed) = (Some(d.id.clone()), true);
        }
    }
    let mut reasons: Vec<Reason> = loose
        .iter()
        .map(|l| {
            let d = if l.detail.is_empty() { String::new() } else { format!(" ({})", l.detail) };
            let what = format!("rubric {} -> {}: {} {}{d}", base_rubric.name, head_rubric.name, l.dimension, l.what);
            match &l.decision {
                Some(id) => warn(EXIT_LOOSENED, "-", format!("{what}, allowed by decision {id}")),
                None => block(EXIT_LOOSENED, "-", what),
            }
        })
        .collect();
    let mut pairs = vec![];
    let (b_b, h_b) = (side_of_runs(base_rubric, base_runs, cap), side_of_runs(base_rubric, head_runs, cap));
    let (tb, th) = (total(&b_b), total(&h_b));
    if tb.measured == 0 || th.measured == 0 {
        return Err(format!(
            "nothing to compare under rubric {}: {} scored cell(s) on the base, {} on the head; zero is refused, never green",
            base_rubric.name, tb.measured, th.measured
        ));
    }
    pairs.push((base_rubric.name.clone(), tb, th));
    reasons.extend(compare(&base_rubric.name, &b_b, &h_b));
    if base_rubric != head_rubric {
        let (b_h, h_h) = (side_of_runs(head_rubric, base_runs, cap), side_of_runs(head_rubric, head_runs, cap));
        pairs.push((head_rubric.name.clone(), total(&b_h), total(&h_h)));
        reasons.extend(compare(&head_rubric.name, &b_h, &h_h));
    }
    reasons.dedup();
    let exit = exit_of(&reasons);
    Ok(Report { base_rubric: base_rubric.name.clone(), head_rubric: head_rubric.name.clone(), loosenings: loose, pairs, reasons, exit })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{parse_rubric, Cell, Pin, Source};

    fn rubric(name: &str, target: &str, rows: &str) -> Rubric {
        parse_rubric(&format!(
            "---\nrubric: {name}\nkind: ui\nitem: screen\nscale_min: 0\nscale_max: 10\ntarget: {target}\n---\n\n| id | definition | target_means | target | applies_to |\n|---|---|---|---|---|\n{rows}"
        ))
        .unwrap()
    }
    const ROWS: &str = "| layout | d | t | | * |\n| copy | d | t | | * |\n";
    fn run(cells: &[(&str, &str, Option<f64>)]) -> Run {
        Run {
            schema: "review-run/1".into(),
            id: "r".into(),
            rubric: Pin { name: "r".into(), sha256: String::new() },
            repo: "shop".into(),
            sha: String::new(),
            date: "2026-12-10".into(),
            juror: "j".into(),
            model: String::new(),
            kind: "ui".into(),
            round: 1,
            supersedes: None,
            source: Source { file: String::new(), sha256: String::new() },
            evidence_base: vec![],
            aliases: Default::default(),
            cells: cells
                .iter()
                .map(|(i, d, s)| Cell {
                    item: i.to_string(),
                    dimension: d.to_string(),
                    status: if s.is_some() { "scored".into() } else { "missing".into() },
                    score: *s,
                    note: String::new(),
                    evidence: "uncited".into(),
                    refs: vec![],
                    value: None,
                    feature: String::new(),
                })
                .collect(),
            findings: vec![],
            dimensions: vec![],
        }
    }
    fn codes(r: &Report) -> Vec<(i32, &str)> {
        r.reasons.iter().map(|x| (x.code, x.level.as_str())).collect()
    }

    #[test]
    fn the_same_scores_pass() {
        let r = rubric("r", "5", ROWS);
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(6.0))]);
        let g = gate_runs(&r, &r, &[&a], &[&a], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!((g.exit, g.reasons.len()), (0, 0));
        assert_eq!(g.pairs[0].1.score, Some(0.7));
    }

    #[test]
    fn a_drop_with_no_repeats_blocks_because_no_noise_is_assumed() {
        let r = rubric("r", "5", ROWS);
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(6.0))]);
        let b = run(&[("home", "layout", Some(7.5)), ("home", "copy", Some(6.0))]);
        let g = gate_runs(&r, &r, &[&a], &[&b], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!(g.exit, EXIT_SCORE_DROP);
        assert!(g.reasons[0].what.contains("score 0.7 -> 0.675, beyond noise ±0"), "{:?}", g.reasons);
    }

    #[test]
    fn a_drop_inside_the_bases_noise_passes_and_the_heads_own_repeats_do_not_widen_it() {
        let r = rubric("r", "1", ROWS);
        // two base jurors disagree by 1 point on layout: band 0.1 on that cell, 0.05 on the mean of two cells
        let (a1, a2) = (
            run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(6.0))]),
            run(&[("home", "layout", Some(7.0)), ("home", "copy", Some(6.0))]),
        );
        let small = run(&[("home", "layout", Some(7.0)), ("home", "copy", Some(6.0))]);
        let g = gate_runs(&r, &r, &[&a1, &a2], &[&small], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!(g.pairs[0].1.band, 0.05);
        assert_eq!(g.exit, 0, "{:?}", g.reasons);
        // a head that drops 2 points and brings its own wild repeats is still judged by the base's band
        let (h1, h2) = (
            run(&[("home", "layout", Some(5.5)), ("home", "copy", Some(6.0))]),
            run(&[("home", "layout", Some(9.5)), ("home", "copy", Some(2.0))]),
        );
        let g = gate_runs(&r, &r, &[&a1, &a2], &[&h1, &h2], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!(g.exit, EXIT_SCORE_DROP, "{:?}", g.reasons);
    }

    #[test]
    fn a_cell_that_met_its_target_and_fell_below_it_blocks_first() {
        let r = rubric("r", "7", ROWS);
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(6.0))]);
        let b = run(&[("home", "layout", Some(6.0)), ("home", "copy", Some(9.0))]);
        let g = gate_runs(&r, &r, &[&a], &[&b], noise::DEFAULT_CAP, &[]).unwrap();
        // the mean rose (0.7 -> 0.75), yet layout fell under its target
        assert_eq!(codes(&g), [(EXIT_UNIT_FELL, "block")]);
        assert_eq!(g.exit, EXIT_UNIT_FELL);
    }

    #[test]
    fn a_cell_left_out_on_the_head_is_a_coverage_drop_not_a_pass() {
        let r = rubric("r", "5", ROWS);
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(2.0))]);
        // the weak cell is skipped: the mean of what is left rose
        let b = run(&[("home", "layout", Some(8.0))]);
        let g = gate_runs(&r, &r, &[&a], &[&b], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!(g.exit, EXIT_COVERAGE_DROP);
        assert!(g.reasons.iter().any(|x| x.what == "home/copy was measured on the base and is not on the head"), "{:?}", g.reasons);
        assert!(g.reasons.iter().any(|x| x.what == "coverage 2/2 -> 1/2"), "{:?}", g.reasons);
    }

    #[test]
    fn a_head_rubric_cannot_loosen_the_rule_it_breaks() {
        let base = rubric("r", "7", ROWS);
        // the head lowers the target to 5 and drops the copy dimension, then scores 6 on layout
        let head = rubric("r-v2", "5", "| layout | d | t | | * |\n");
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(8.0))]);
        let b = run(&[("home", "layout", Some(6.0))]);
        let g = gate_runs(&base, &head, &[&a], &[&b], noise::DEFAULT_CAP, &[]).unwrap();
        assert_eq!(g.exit, EXIT_LOOSENED);
        let whats: Vec<String> = g.loosenings.iter().map(|l| format!("{} {}", l.dimension, l.what)).collect();
        assert_eq!(whats, ["layout target-lowered", "copy removed"]);
        // under the base rubric the head is also below target and has lost a cell; under its own it only dropped
        assert!(g.reasons.iter().any(|x| x.under == "r" && x.code == EXIT_UNIT_FELL));
        assert!(g.reasons.iter().any(|x| x.under == "r" && x.code == EXIT_COVERAGE_DROP));
        assert_eq!(g.pairs.len(), 2);
        // judged under the head rubric alone, the fall below target would not be seen
        assert!(!g.reasons.iter().any(|x| x.under == "r-v2" && x.code == EXIT_UNIT_FELL));
    }

    #[test]
    fn a_decision_bound_to_the_head_snapshot_allows_the_loosening_and_never_a_drop() {
        let base = rubric("r", "7", ROWS);
        let head = rubric("r-v2", "5", ROWS);
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(8.0))]);
        let dec = |to_sha: &str| {
            Decision::from_value(&serde_json::json!({"schema": "decision/1", "id": "d-1", "rule": "r", "action": "loosen", "why": "w",
                "decided_by": "m", "decided_at": "2026-12-10", "to": "r-v2", "to_sha256": to_sha}))
            .unwrap()
        };
        // no decision: the lowered targets block by themselves
        assert_eq!(gate_runs(&base, &head, &[&a], &[&a], noise::DEFAULT_CAP, &[]).unwrap().exit, EXIT_LOOSENED);
        // a decision for another snapshot of r-v2 allows nothing
        assert_eq!(gate_runs(&base, &head, &[&a], &[&a], noise::DEFAULT_CAP, &[dec("ff")]).unwrap().exit, EXIT_LOOSENED);
        // bound to the sha256 the head runs pinned (empty in these fixtures): a warning, exit 0
        let g = gate_runs(&base, &head, &[&a], &[&a], noise::DEFAULT_CAP, &[dec("")]).unwrap();
        assert_eq!(g.exit, 0, "{:?}", g.reasons);
        assert!(g.loosenings.iter().all(|l| l.allowed && l.decision.as_deref() == Some("d-1")));
        assert!(g.reasons.iter().all(|r| r.level == "warn" && r.what.ends_with("allowed by decision d-1")), "{:?}", g.reasons);
        // the decision approves the rubric, not a fall under the base rubric's target in the same round
        let b = run(&[("home", "layout", Some(6.0)), ("home", "copy", Some(8.0))]);
        assert_eq!(gate_runs(&base, &head, &[&a], &[&b], noise::DEFAULT_CAP, &[dec("")]).unwrap().exit, EXIT_UNIT_FELL);
    }

    #[test]
    fn a_stricter_head_rubric_is_not_a_loosening() {
        let base = rubric("r", "5", ROWS);
        let head = rubric("r-v2", "6", &format!("{ROWS}| speed | d | t | | * |\n"));
        let a = run(&[("home", "layout", Some(8.0)), ("home", "copy", Some(8.0))]);
        let g = gate_runs(&base, &head, &[&a], &[&a], noise::DEFAULT_CAP, &[]).unwrap();
        assert!(g.loosenings.is_empty());
        assert_eq!(g.exit, 0, "{:?}", g.reasons);
    }

    #[test]
    fn narrowing_applies_to_and_changing_the_scale_are_loosenings() {
        let base = rubric("r", "5", ROWS);
        let head = rubric("r-v2", "5", "| layout | d | t | | checkout |\n| copy | d | t | | * |\n");
        let items = BTreeSet::from(["home".to_string()]);
        let l = rubric_loosenings(&base, &head, &items);
        assert_eq!((l[0].what.as_str(), l[0].detail.as_str()), ("applies-narrowed", "home"));
        let mut wide = base.clone();
        wide.scale_max = 100.0;
        assert_eq!(rubric_loosenings(&base, &wide, &items)[0].what, "scale-changed");
    }

    #[test]
    fn zero_scored_cells_refuse() {
        let r = rubric("r", "5", ROWS);
        let a = run(&[("home", "layout", Some(8.0))]);
        let empty = run(&[("home", "layout", None)]);
        let e = gate_runs(&r, &r, &[&a], &[&empty], noise::DEFAULT_CAP, &[]).unwrap_err();
        assert!(e.contains("zero is refused"), "{e}");
        assert!(gate_runs(&r, &r, &[], &[&a], noise::DEFAULT_CAP, &[]).is_err());
    }

    #[test]
    fn the_exit_code_order_is_loosened_fell_coverage_drop() {
        let r = |c| block(c, "x", String::new());
        assert_eq!(exit_of(&[r(11), r(12)]), 12);
        assert_eq!(exit_of(&[r(11), r(12), r(10)]), 10);
        assert_eq!(exit_of(&[r(10), r(13)]), 13);
        assert_eq!(exit_of(&[warn(10, "x", String::new())]), 0);
    }
}
