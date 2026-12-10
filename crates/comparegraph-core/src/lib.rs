//! The shared kernel of CompareGraph: what the comparing side (`comparegraph`) and the scoring side (`comparegraph-score`) both
//! stand on. No provider, no parser, no claim workflow and no command line live here (docs/dev/score-split.md).
//!
//! - [`domain`]: ids, evidence, graph and run records (the store's row types), the action-log lines, the CSV row splitter. Pure.
//! - [`store`]: the SQLite store (locks, `meta`, runs, and the graph and claim tables of `schema.sql`).
//! - [`error`]: `AppError` and its stable codes.
//! - [`governance`]: the hash-chained action log beside the store.
//! - [`git`], [`gitref`], [`lines`], [`fsio`]: reads of a clone, a ref as a tree, the span hash, a verified write.
pub mod domain;
pub mod error;
pub mod fsio;
pub mod git;
pub mod gitref;
pub mod governance;
pub mod lines;
pub mod store;
