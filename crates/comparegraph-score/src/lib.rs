//! The scoring side of CompareGraph, on its own: a rubric, a juror's scored round with the evidence each cell cites, findings,
//! the gap to the target, gates. Nothing here reads or writes a claim, a family or a graph; the comparing side is the
//! `comparegraph` crate, which re-exports these modules under their old paths (docs/dev/score-split.md).
//!
//! - [`review`]: rubric, run, cell, finding, the reference grammar, CSV rows, gap maths. Pure.
//! - [`surface`]: the surface registry and the lifecycle cap. Pure.
//! - [`reviews`], [`reviews_more`]: the workflows (`rubric add`, `import`, `runs`, `show`, `gap`, `check`, `findings`,
//!   `trend`, `export`) over the store and the review files.
//! - [`improve`]: the loop over the review files: register a clone, what to fix next, the gate between rounds, the index.
//! - [`check`], [`rule`]: executable rules (`rule/1`), each self-tested against a red and a green fixture.
//! - [`noise`]: the noise band from repeats.
//! - [`regress`]: the regression gate: a drop beyond the base's noise, a coverage drop, a loosened rubric.
//! - [`decision`]: `decision/1`, the one recorded way to loosen a rubric or a rule, honoured only when logged.
//! - [`privacy`]: PII scan and redaction before a review or a feedback record is written or exported; `privacy-check`.
//! - [`feedback`]: `feedback/1` intake, and `rules accept`: a rule enters the rule set only red first.
pub mod check;
pub mod decision;
pub mod feedback;
pub mod improve;
pub mod noise;
pub mod privacy;
pub mod regress;
pub mod review;
pub mod reviews;
pub mod reviews_more;
pub mod rule;
pub mod surface;
