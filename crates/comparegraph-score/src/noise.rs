// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818,
// crates/scoregraph-core/src/score.rs: `median`, the band of `score_rule`, the family and product bands of `score`;
// crates/scoregraph-core/src/util.rs: `round6`), Copyright 2026 The scoregraph authors, Apache-2.0.
// Changed here: the maths stands alone, over plain numbers, so a review cell and a rule share it.
//! Noise bands from repeats. Scoring one version twice rarely gives the same number; the spread of the repeats is the
//! noise, and a drop counts only beyond it.
//!
//! ```text
//! score of a unit = mean over contexts of the median over repeats
//! band of a unit  = the largest spread (max - min) within one context, capped
//! band of a sum   = sqrt(sum (w * band)^2) / sum w      over the measured units
//! ```
//! The cap (default [`DEFAULT_CAP`], in the unit of the scores) means no amount of repeat spread hides a unit's drop
//! entirely. One measurement gives a band of 0: without repeats nothing is known about noise, and nothing is assumed.
use std::collections::BTreeMap;

/// The default cap on one unit's band, for scores normalised to 0..1.
pub const DEFAULT_CAP: f64 = 0.5;

/// Round to six decimals so a score prints the same on every platform.
pub fn round6(x: f64) -> f64 {
    (x * 1_000_000.0).round() / 1_000_000.0
}

/// The median; the mean of the two middle values for an even count. `None` for no values.
pub fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// A unit scored over repeats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeated {
    /// `None` when no context has a value.
    pub score: Option<f64>,
    pub band: f64,
    /// Contexts that carry at least one value.
    pub contexts: usize,
    /// The most repeats any context has.
    pub repeats: usize,
}

/// Score and band of one unit from its repeats per context. Contexts are never mixed: the spread is taken inside each.
pub fn of_repeats(by_context: &BTreeMap<String, Vec<f64>>, cap: f64) -> Repeated {
    let (mut scores, mut band, mut repeats) = (vec![], 0.0f64, 0usize);
    for vals in by_context.values() {
        let Some(m) = median(vals.clone()) else { continue };
        let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        band = band.max(hi - lo);
        repeats = repeats.max(vals.len());
        scores.push(m);
    }
    let score = (!scores.is_empty()).then(|| round6(scores.iter().sum::<f64>() / scores.len() as f64));
    Repeated { score, band: round6(band.min(cap.max(0.0))), contexts: scores.len(), repeats }
}

/// The band of a weighted mean of independent parts `(weight, band)`: the root-sum-square of the weighted bands over the
/// sum of the weights. 0 when the weights sum to 0.
pub fn combine(parts: &[(f64, f64)]) -> f64 {
    let w: f64 = parts.iter().map(|(w, _)| w).sum();
    if w <= 0.0 {
        return 0.0;
    }
    round6(parts.iter().map(|(w, b)| (w * b).powi(2)).sum::<f64>().sqrt() / w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(v: &[(&str, &[f64])]) -> BTreeMap<String, Vec<f64>> {
        v.iter().map(|(k, x)| (k.to_string(), x.to_vec())).collect()
    }

    #[test]
    fn median_of_odd_even_and_none() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(vec![]), None);
    }

    #[test]
    fn one_measurement_has_no_band() {
        let r = of_repeats(&ctx(&[("", &[0.7])]), DEFAULT_CAP);
        assert_eq!((r.score, r.band, r.repeats), (Some(0.7), 0.0, 1));
    }

    #[test]
    fn identical_repeats_have_band_zero_an_a_a_run() {
        let r = of_repeats(&ctx(&[("390", &[1.0, 1.0, 1.0]), ("1440", &[0.0, 0.0])]), DEFAULT_CAP);
        assert_eq!((r.score, r.band, r.contexts, r.repeats), (Some(0.5), 0.0, 2, 3));
    }

    #[test]
    fn the_band_is_the_largest_spread_inside_one_context_never_across_contexts() {
        // 390 spreads 0.2, 1440 spreads 0.1; the contexts themselves differ by 0.5, which is not noise
        let r = of_repeats(&ctx(&[("390", &[0.8, 1.0, 0.9]), ("1440", &[0.4, 0.5])]), DEFAULT_CAP);
        assert_eq!(r.band, 0.2);
        assert_eq!(r.score, Some(round6((0.9 + 0.45) / 2.0)));
    }

    #[test]
    fn the_cap_keeps_a_wild_spread_from_hiding_a_drop() {
        let r = of_repeats(&ctx(&[("", &[0.0, 1.0])]), DEFAULT_CAP);
        assert_eq!(r.band, 0.5);
        assert_eq!(of_repeats(&ctx(&[("", &[0.0, 1.0])]), 0.1).band, 0.1);
    }

    #[test]
    fn nothing_measured_is_none_not_zero() {
        let r = of_repeats(&ctx(&[("", &[])]), DEFAULT_CAP);
        assert_eq!((r.score, r.band, r.contexts), (None, 0.0, 0));
    }

    #[test]
    fn bands_combine_as_a_root_sum_square_over_the_weights() {
        assert_eq!(combine(&[(1.0, 0.3), (1.0, 0.4)]), 0.25);
        assert_eq!(combine(&[(3.0, 0.1), (1.0, 0.0)]), 0.075);
        assert_eq!(combine(&[]), 0.0);
        assert_eq!(combine(&[(0.0, 0.4)]), 0.0);
    }
}
