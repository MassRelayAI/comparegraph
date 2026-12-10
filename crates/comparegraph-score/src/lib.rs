//! The scoring side of CompareGraph, on its own: a rubric, a juror's scored round with the evidence each cell cites, findings,
//! the gap to the target, gates. Nothing here reads or writes a claim, a family or a graph; the comparing side is the
//! `comparegraph` crate, which re-exports these modules under their old paths (docs/dev/score-split.md).
//!
//! - [`review`]: rubric, run, cell, finding, the reference grammar, CSV rows, gap maths. Pure.
//! - [`surface`]: the surface registry and the lifecycle cap. Pure.
//! - [`reviews`], [`reviews_more`]: the workflows (`rubric add`, `import`, `runs`, `show`, `gap`, `check`, `findings`,
//!   `trend`, `export`) over the store and the review files.
pub mod review;
pub mod reviews;
pub mod reviews_more;
pub mod surface;
