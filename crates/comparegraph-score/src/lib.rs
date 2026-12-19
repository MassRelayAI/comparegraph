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
//! - [`checks`], [`evidence`], [`facts`], [`query`] (CG2): declarative check runs scored by a spec's thresholds, their evidence
//!   stored content-addressed, subject facts per facet (nav, tokens, layout, cards, flows, shapes) with REA's trace model, and the
//!   queries an agent reads (`status`, `overview`, `diff`, `gaps`, `history`, `compare`, `evidence show`).
//! - [`anatomy`]: page types (URL pattern -> type) and the `anatomy` facet: the ordered sections of a page and their properties.
//! - [`parity`]: the reading verbs over facts combined across sources: `facts query` (one subject's facts by position, viewport,
//!   state, variant), `facts changes` (what changed since a date, a round or another subject's latest capture), `facts register`
//!   (the parity register of a pair as CSV and markdown).
//! - [`rea`]: REA as an optional evidence provider: `checks import-rea` reads a REA evidence bundle into fact sets citing REA's ids.
//! - [`feedback`]: `feedback/1` intake, and `rules accept`: a rule enters the rule set only red first.
pub mod anatomy;
pub mod check;
pub mod checks;
pub mod decision;
pub mod evidence;
pub mod facts;
pub mod feedback;
pub mod improve;
pub mod noise;
pub mod parity;
pub mod privacy;
pub mod query;
pub mod rea;
pub mod regress;
pub mod review;
pub mod reviews;
pub mod reviews_more;
pub mod rule;
pub mod snapshot;
pub mod surface;
