# The score split (CG-SPLIT-1): plan, 2026-12-10

Status: plan, then built on the branch `split/score-crate`. `docs/decisions.md` ("Score split") records what was chosen and wins
where this text and the code disagree.

## Why

The maintainer, 2026-12-10: CompareGraph is the whole product; **scoregraph is its scoring part**, the same code, with no
comparing: a rubric, a scored round, findings, what to fix next, a re-score, a gate, a self-test, a report. "Modularize or
structure it so future improvements apply to both, except scoregraph will have its own md front."

So the rule of the split: **scoring logic exists once.** A change to it lands in one place and both binaries carry it on the next
build. The only things scoregraph owns are its front (README, docs pages) and the list of verbs its binary exposes.

## 1. The map (from module uses, `grep -n '(crate|super)::'` per file, 2026-12-10 at abe4db6)

One crate today, `crates/comparegraph`, 36,066 lines of Rust under `src/`.

**Scoring** (uses nothing of claims, families, matrix, providers):

| module | what | leans on |
|---|---|---|
| `domain/review.rs` | rubric, run, cell, finding, reference grammar, CSV rows, counts, gap maths | `domain::ui::csv_fields` only |
| `domain/surface.rs` | surface registry, lifecycle rows, the lifecycle cap | `review::token_ok`, `csv_fields` |
| `application/reviews.rs` | `rubric add`, `rubrics`, `import`, `runs`, `show`, `gap` | store (lock, `meta` pins, `done_runs_at_commit`), governance (action log), `archive::{write_verified, refuse_if_archived}`, `gitref::{resolve, tree_index}`, `lines::span_hash`, `git`, `AppError` |
| `application/reviews_more.rs` | `check`, `findings`, `trend`, the gap gate, `export` | the same |

**Comparing** (claims across products, the graph, the providers):
`providers/*`, `application/{absent, add, agreement, backfill, build, catalog, check, citation, claim, communities, conform,
decide, delta, export, family, graph, health, map, matrix, parity, propose, reach, refgc, relevance, retain, search, setup, show,
termscore, vault, ui*, a11y, surfaces, backup, archive (the workflow), output_schema}`, `domain/{relevance, retention, licence,
ui*}`, `adapters/*`. `termscore` scores a feature's terms against the graph (relevance), `agreement` scores two providers
against each other, `parity` and `surfaces` read claims and screens: all comparing, despite the names.

**The join**: `application/scorecard.rs` reads claims (`claim::claims_in`, `matrix::effective_verdict`) beside the latest
review of each rubric. It needs both sides, so it stays in the compare crate.

**Shared** (both sides stand on it):

| module | what |
|---|---|
| `domain/{ids, evidence, graph, run}` | ids, confidence and location, node and edge records, run records (the store's row types) |
| `domain/actionlog.rs` | the hash-chained `action/1` log lines, `sha256_hex` |
| `store/` (`mod.rs`, `safety.rs`, `schema.sql`) | the SQLite store: locks, `meta`, runs, and the graph and claim tables |
| `application/governance.rs` | the action log beside the store (append, verify) |
| `application/gitref.rs` | a git ref resolved to a commit, its tree, a materialised tree |
| `application/lines.rs` | the span hash of cited lines |
| `application/mod.rs` | `AppError`, `Result`, `git`, `git_commit_id`, `BlobReader` |
| `application/archive.rs` (three functions) | `write_verified`, `archived_names`, `refuse_if_archived` |
| `domain/ui.rs` (one function) | `csv_fields`, the RFC 4180 row splitter |

## 2. The split: a workspace of four packages

```
crates/comparegraph-core    domain::{ids, evidence, graph, run, actionlog, csv} · store · error · git · gitref · governance · lines · fsio
crates/comparegraph-score   review · surface · reviews · reviews_more · improve · check · rule · noise · regress -> core
crates/scoregraph           the `scoregraph` binary: the scoring verbs only                               -> score, core
crates/comparegraph         everything else, and the `comparegraph` binary and MCP server                 -> score, core
```

- **Files move with `git mv`, bytes unchanged** except the `use` lines that name a neighbour. `comparegraph` re-exports the moved
  modules under their old paths (`comparegraph::store`, `::domain::review`, `::application::reviews`, `AppError`), so no caller
  inside or outside the crate changes and the CLI's output is byte for byte what it was.
- **One error type.** `AppError` moves to core whole. Two variants named compare types: `Provider(ProviderError)` (the
  three-variant enum moves with it; the providers re-export it) and `NoneRefused(Box<NoneRefusal>)`, which becomes
  `NoneRefused(Box<Refusal { message, data }>)` with the same message and the same `error.data`.
- **The engine stamp** of an action-log line (`inputs.engine`) is the reference provider's version, which core cannot know. Core
  holds a registered stamp (`governance::set_engine`); `comparegraph` registers the provider's version when a store-writing entry
  point starts, `scoregraph` registers its own name and version.
- **The store stays whole in core.** Its schema is one file with graph, claim and review-pin (`meta`) tables; cutting it would be a
  schema change, which AGENTS.md forbids without a ruling. "No compare code linked" is therefore: no provider, no tree-sitter
  grammar, no claim, matrix, family or relevance module, no clap command of the compare CLI. The proof is `cargo tree -p
  comparegraph-score` and `cargo tree -p scoregraph` (no `tree-sitter*`, no `comparegraph` package) and `cargo test -p
  comparegraph-score` on its own.
- **`Cargo.lock`** gains the three workspace packages and no third-party crate. `store/schema.sql` moves, unchanged.

Feature flags instead of crates were weighed and dropped: a `score-only` feature would need `#[cfg]` on 40 modules and on the clap
tree, and nothing would stop a later `use` from crossing the line; a crate boundary is checked by the compiler on every build.

## 3. One code base, two fronts (the structure recommendation)

**Where the shared code lives: the comparegraph workspace.** Not a third repository: a shared repo would give three places to
version and two pins to move for every scoring change.

**How scoregraph consumes it: as a package of this workspace (`crates/scoregraph`), not as a dependency from another repo.**
The three ways compared:

| way | a scoring change reaches scoregraph by | standing cost |
|---|---|---|
| scoregraph repo with a git dependency pinned to a comparegraph tag | tag comparegraph, push, bump the pin and the lock in scoregraph, test there, tag again | two locks, two tags, an order of pushes; a pin left behind is silent drift; an unpushed commit cannot be built by anyone else |
| crates published to crates.io | publish core, then score, then bump scoregraph | three publishes in order, a public API promise on crates that are still moving |
| **`scoregraph` binary in this workspace; the scoregraph repo holds its md front and the release mirror** | **nothing: the same commit builds both binaries** | **one lock, one version, one test run; the front is synced by one script** |

The third is the least ongoing work, and it is the only one where "improvements apply to both" is true by construction rather than
by a release step somebody has to remember. Cargo supports it directly: `cargo install --git
https://github.com/MassRelayAI/comparegraph scoregraph` installs only that binary, and the release workflow builds a second asset
from the same tag.

**How a change reaches both.** One version (`workspace.package.version`), one tag `vX.Y.Z`, two binaries. The local check, with no
CI (GitHub Actions are off on our repositories), is `scripts/check-split.sh`:

1. `cargo test -p comparegraph-core -p comparegraph-score -p scoregraph -p comparegraph`
2. `cargo clippy` on each, `-D warnings`
3. `cargo tree -p scoregraph` must name no `tree-sitter` crate and no `comparegraph` package (the boundary)
4. `scoregraph commands --markdown` must equal `docs/scoregraph-commands.md` (the generated reference is current)

Measured on the branch (2026-12-10, Linux, `scripts/check-split.sh`): before the split 1,134 tests passed in 84 binaries (one
package); after it 1,166 pass: core 31, score 31, scoregraph 4, comparegraph 1,100, the 1,134 unchanged plus 32 new. `cargo tree
-e normal`: `comparegraph-score` 44 crates, `scoregraph` 60, neither with a tree-sitter grammar or the `comparegraph` package; the
check was seen red with a parser dependency added to the score crate.

Not done here: the release workflow still builds one asset (`comparegraph`); a second asset for `scoregraph` and the npm and
installer paths for it are a release decision.

**How the md front stays scoregraph's own.** The scoregraph repository keeps `README.md`, `docs/`, `NOTICE`, `LICENSE`,
`CHANGELOG.md` and its example files: prose written for someone who only wants scores, never generated. One page is generated:
`docs/commands.md` there is the output of `scoregraph commands --markdown`, copied by `scripts/sync-front.sh` of that repository,
which reads `COMPAREGRAPH_REF` (the tag the front describes), builds the binary at that tag and refuses when the page on disk
differs. So the verbs, flags and help text come from clap in the shared code, and everything around them is scoregraph's voice.

## 4. Ported from scoregraph v0 (only what CompareGraph lacked)

| idea | from (scoregraph at bbfc818) | to | CompareGraph before |
|---|---|---|---|
| the check language (a JSON predicate over facts, three-valued) | `crates/scoregraph-core/src/check.rs` | `comparegraph-score/src/check.rs` | none |
| a rule with a red and a green fixture; the self-test every run starts with; "looser" measured on probes | `model.rs` (`Rule`, `Outcome`, `FixtureRef`), `ruleset.rs` (`resolve_fixture`, `self_test_rule`, `require_self_test`, `is_looser`) | `rule.rs` | none (a rubric is prose and targets; nothing executable) |
| the noise band from repeats, capped; root-sum-square over weighted parts; median over repeats | `score.rs` (`score_rule`, family and product bands) | `noise.rs` | none (`reviews gap --baseline` compares exactly) |
| the gate: a drop beyond the base's noise, a coverage drop, the head judged under the base rules too | `gate.rs` (`compare`, `gate`), `ruleset.rs` (`loosenings`) | `regress.rs` | the per-cell gap gate only; a rubric saved under a new name could lower a target unseen |
| `decision/1`: the one recorded way to loosen; bound to its rule, action and versions | `model.rs` (`Decision`), `ruleset.rs` (allowed-by), `feedback.rs` (`add_decision`) | `decision.rs` (0.1.6) | none: every loosening blocked with no way through |
| PII redaction at the edge and the ingest scan; `privacy-check` over a repository | `redact.rs`, `privacy.rs`, `util.rs` (`letter_hash`) | `privacy.rs` (0.1.6) | none |
| `feedback/1` intake, `rules draft`, red-first `rules accept` | `feedback.rs`, `model.rs` (`Feedback`) | `feedback.rs` (0.1.6) | none |

Already here, so not ported: the append-only hash-chained log (`domain/actionlog.rs`, `governance verify`), pins of every run and
rubric (`meta`), findings with a stable id and a status trail (`review.rs`), the evidence check at the run's commit.

How the 0.1.6 ports differ from v0, each named in its file header: a decision can also loosen a review rubric (bound to the head
rubric's name and sha256, optionally to some dimensions), and it counts only when its digest is in the hash-chained action log
(v0's "already on the base ruleset" has no equivalent in a workspace; the log is the trust boundary of the store). Feedback
records and their status events are lines of `reviews/feedback.jsonl`, each write also an action-log entry. "Red on the product
today" is judged on a facts file handed to `rules accept` (v0 read stored observations). A digit run glued to a letter or digit
(a commit sha) is not a phone number.

**Left in scoregraph v0 and not ported, and why.** The six input adapters (app-store and Play reviews, PostHog, tickets, intake,
gatetrain stamps, the CompareGraph CSV export: about 900 lines) each parse one vendor's export into observations; nothing in this
workspace reads observations, and each would add a format to keep current with a vendor, so they wait for a user who needs one.
The SQLite score ledger and its anchor: the action log already chains every write, and a second chained store would be a schema
change with two heads to keep in step. `observation/1`, `score/1` with family weights and the product score: they need the
ledger and the adapters. The JSON Schemas: the formats here are checked by their Rust types (`deny_unknown_fields`).

**One code path, two binaries (0.1.6).** `comparegraph reviews next|gate|index|rules ...|decision add|decisions|feedback ...|
privacy-check` and the `scoregraph` verbs of the same names call the same `comparegraph-score` functions; neither command line
holds logic beyond parsing and printing, and both take the exit code from the answer's `exit` (`improve::exit_code`).
`crates/comparegraph/tests/score_parity.rs` sends one fixture through both and requires the same `data`, `ok`, error code and
exit code, verb by verb. The `scoregraph` command line is a library (`scoregraph::run_args`) so the test runs it in process.
Measured 2026-12-10 on Linux (`scripts/check-split.sh`): 1,166 tests before, 1,182 after (core 31, score 45, scoregraph 5,
comparegraph 1,101); the review goldens unchanged; `comparegraph-score` 49 crates and `scoregraph` 65 in `cargo tree -e normal`,
neither with a tree-sitter grammar. Each new guard was broken once and its test seen red (13 mutations), then restored.

## 5. Order of work, each step red first where it adds behaviour

1. Baseline: `cargo test -p comparegraph` counted on `main`.
2. Workspace and `comparegraph-core`; `comparegraph` re-exports; all tests as before.
3. `comparegraph-score` with the four review modules; all tests as before; `cargo tree` proof.
4. The ports (`check`, `rule`, `noise`, `regress`), each with its tests written first.
5. `crates/scoregraph`, the scoring verbs, the example rules as an end-to-end test.
6. `docs/decisions.md`, AGENTS.md layout, the check script.

Rollback: the branch is not merged; `main` is untouched.
