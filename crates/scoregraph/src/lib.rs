//! `scoregraph`: the scoring cut of CompareGraph. A rubric, a scored round, findings, what to fix next, a re-score, the
//! gates, the rule self-test, the index. This file is the command line only: every verb calls `comparegraph-score`, the
//! same code the `comparegraph` binary runs for its `reviews` verbs, so a change to scoring reaches both
//! (docs/dev/score-split.md). No comparing code is linked: no provider, no parser, no claim.
//!
//! The command line is a library so a test can run it in process ([`run_args`]): `comparegraph`'s parity test sends one
//! fixture through `comparegraph reviews ...` and through this, and requires the same `data`. `main.rs` only prints.
use clap::{CommandFactory, Parser, Subcommand};
use comparegraph_core::error::{AppError, Result};
use comparegraph_score::{checks, decision, evidence, facts, feedback, improve, parity, privacy, query, rea, reviews, reviews_more, snapshot};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "scoregraph", version, about = "Score a product against a rubric, round after round: what to fix next, and a gate that refuses a drop. The engine records and checks; it never produces a score.")]
struct Cli {
    /// the workspace: the store (`.comparegraph/`) and the `reviews/` folder live here
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// the folder holding `rubrics/` and `runs/` (default: <root>/reviews)
    #[arg(long, global = true)]
    reviews_root: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)] // a one-shot CLI parse value
enum Cmd {
    /// Register the git clone that is scored, so evidence can be checked at its commits: `repo add NAME PATH --by WHO`
    Repo {
        #[command(subcommand)]
        what: RepoCmd,
    },
    /// The registered clones
    Repos,
    /// Add a rubric: `rubric add FILE --by WHO`. A rubric is never changed in place; a changed one is a new name
    ///
    /// The rubric file starts with a front matter between two `---` lines, one `key: value` per line, and then a pipe table:
    ///   rubric: NAME          lowercase [a-z0-9_-]; a changed rubric is a new name
    ///   kind: ui|engine|flow  what is scored
    ///   item: NOUN            what one row of a scores file is (screen, engine, flow ...); the CSV column may carry this name
    ///   scale_min: N          the lowest score a juror may give (e.g. 1)
    ///   scale_max: N          the highest (e.g. 10); a score outside min..max is refused at import
    ///   target: N             the default target, inside the scale; a dimension's own `target` overrides it
    ///   aggregate: mean       optional
    ///   description: TEXT     optional
    /// Any other key is refused. The table is `| id | definition | target_means | target | applies_to |` (`*` applies to every item).
    Rubric {
        #[command(subcommand)]
        what: RubricCmd,
    },
    /// The rubrics on file, with their dimensions and targets
    Rubrics,
    /// Record a scored round from a CSV (or a markdown table) as one run per juror, each cited path and line checked at the run's commit. A re-score is the next `--round`; a correction names `--supersedes`
    ///
    /// Columns: an item column (`item`, or the rubric's item noun), `dimension`, `score` (a number on the rubric's scale_min..scale_max, `na` or blank), then optionally `evidence` (a `capture:FILE#selector`, `ui:`, `blob:` or path:line token in it is a citation and the cell counts as cited), `note` (the cell's prose; when absent the evidence text is the note), `refs` (`;`-separated), `sha`, `juror`, `feature`. Without a `juror` column and --juror, --by is the juror.
    Score {
        file: PathBuf,
        #[arg(long)]
        rubric: String,
        /// the registered repo the evidence is read from (with --captures: a label for the run, default `captures`). Without --repo and
        /// --captures the run is of files only: `file:ABS/PATH[:line]`, `url:` and `evidence:` references, no clone and no commit
        #[arg(long)]
        repo: Option<String>,
        /// who records it (written to the action log)
        #[arg(long)]
        by: String,
        /// the commit the evidence is checked at (a `sha` column may give it instead; one commit per run)
        #[arg(long)]
        sha: Option<String>,
        #[arg(long)]
        juror: Option<String>,
        /// free text: which model or person produced the scores
        #[arg(long)]
        model: Option<String>,
        /// ui | engine | flow (default: the rubric's)
        #[arg(long)]
        kind: Option<String>,
        /// the round (default 1)
        #[arg(long)]
        round: Option<u32>,
        /// YYYY-MM-DD (default: today, UTC)
        #[arg(long)]
        date: Option<String>,
        /// a directory of the repo a bare file name is tried under (repeatable)
        #[arg(long = "evidence-base")]
        evidence_base: Vec<String>,
        /// NAME=repo/relative/path: what a bare name in the evidence means (repeatable)
        #[arg(long = "alias", value_name = "NAME=PATH")]
        alias: Vec<String>,
        /// the run id this one corrects
        #[arg(long)]
        supersedes: Option<String>,
        /// findings.csv (id,item,dimension,severity,status,title,refs,commit) recorded with this run
        #[arg(long)]
        findings: Option<PathBuf>,
        /// the folder holding ui/ that `ui:` and `blob:` references are read from
        #[arg(long = "ui-root")]
        ui_root: Option<PathBuf>,
        /// score from capture files alone: the folder holding `ui/<product>/design/*.json`; no registered repo, clone, commit or .comparegraph store is needed, and the evidence is `capture:FILE#selector` (the file under this folder; the selector `@N`, `tag#id`, `tag@role` or `tag`)
        #[arg(long, conflicts_with_all = ["sha", "evidence_base"])]
        captures: Option<PathBuf>,
        /// check everything, resolve every reference, write nothing
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// replace emails, phone numbers and long digit runs in notes and finding titles with hashed placeholders (default: refuse the run)
        #[arg(long)]
        redact: bool,
        /// the same rubric, repo, date, round and juror already recorded with other scores: record this as the next version
        /// (`...-v2`) superseding it, instead of refusing. A recorded run is never rewritten
        #[arg(long)]
        rerun: bool,
        /// the run scores the dimensions its rows name and no others (a category rubric holding several studies' dimensions)
        #[arg(long = "only-listed")]
        only_listed: bool,
        /// a run of files with no registered repo, under this label (default `files`): its evidence is `file:`, `url:`, `evidence:`
        #[arg(long, conflicts_with_all = ["repo", "captures", "sha"])]
        label: Option<String>,
    },
    /// Check runs: measure the subjects a spec names with a browser driver, store the evidence, score by the spec's thresholds, record a round: `checks run SPEC --round next --by WHO`
    Checks {
        #[command(subcommand)]
        what: ChecksCmd,
    },
    /// The evidence of a check run: `evidence show RUN|RUBRIC [--item I] [--dimension D]` (descriptions, values, timestamps, crop and HTML files), `evidence prune --keep-rounds N [--apply]`
    Evidence {
        #[command(subcommand)]
        what: EvidenceCmd,
    },
    /// Replayable web snapshots: a captured page kept whole (HAR) to measure again offline, and diffed against a fresh capture
    Snapshot {
        #[command(subcommand)]
        what: SnapshotCmd,
    },
    /// The latest round of every category against its target, weighted, per subject, and the biggest gaps (text; --json for the envelope)
    Status {
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        category: Option<String>,
        /// gaps listed (default 5)
        #[arg(long, default_value_t = 5)]
        top: usize,
        #[arg(long)]
        json: bool,
    },
    /// Categories by subject across every rubric: the weighted mean of each latest round against its target
    Overview {
        #[arg(long)]
        json: bool,
    },
    /// What changed between two rounds, cell by cell: scores, values, what was measured and when (`diff --round 1 2`)
    Diff {
        #[arg(long)]
        rubric: Option<String>,
        /// the two rounds, `--round A B`
        #[arg(long, num_args = 2, required = true)]
        round: Vec<u32>,
        #[arg(long)]
        item: Option<String>,
        /// list unchanged cells too
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// The scored cells below target in the latest rounds, largest weighted gap first; with --facets also where ours differs from the references' facts (deliberate differences left out)
    Gaps {
        #[arg(long, default_value_t = 10)]
        top: usize,
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        category: Option<String>,
        /// add the fact differences of --ours against --refs
        #[arg(long)]
        facets: bool,
        #[arg(long, default_value = "ours")]
        ours: String,
        /// the reference subjects (repeatable; default every subject with facts other than --ours)
        #[arg(long = "refs", value_delimiter = ',')]
        refs: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// An item's points across every rubric it was scored in, following its `formerly` names in reviews/items.csv
    History {
        item: String,
        #[arg(long)]
        dimension: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Subject facts per facet (nav, tokens, layout, cards, flows, shapes), each with its evidence, confidence and authority: `facts import FILE`, `facts list`, `facts deliberate`
    Facts {
        #[command(subcommand)]
        what: FactsCmd,
    },
    /// Two subjects side by side, facet by facet, cell by cell (key, viewport, state, variant), each side's facts combined across
    /// sources: same, differs, only one side, unknown, deliberate, or the status authored on a fact (`compare ours ref --facet nav`)
    Compare {
        a: String,
        b: String,
        /// nav | tokens | layout | cards | flows | shapes | anatomy | rules (default all)
        #[arg(long)]
        facet: Option<String>,
        /// only keys matching this glob (`*` any run): `market-binary.ticket*`
        #[arg(long)]
        key: Option<String>,
        /// only this viewport (facts without a viewport hold in every one)
        #[arg(long)]
        viewport: Option<String>,
        /// only this state (guest, signed_in, empty, ...; facts without a state hold in every one)
        #[arg(long)]
        state: Option<String>,
        /// only this combination (buy+limit, ...)
        #[arg(long)]
        variant: Option<String>,
        /// only rows of this status (same, differs, only_a, only_b, unknown, deliberate, match, close, gap, later, ours_extra)
        #[arg(long)]
        status: Option<String>,
        /// read each subject's latest set alone, as before sources were combined
        #[arg(long = "latest-only")]
        latest_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// Recorded runs
    Runs {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        repo: Option<String>,
        /// rows listed (default 200, max 2000)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// One run: its cells with their notes and references
    Show { run: String },
    /// The scored cells below target, largest gap first (default: every run not superseded)
    Gap {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
        #[arg(long)]
        item: Option<String>,
        /// rows listed (default 200, max 2000)
        #[arg(long)]
        limit: Option<usize>,
        /// advisory (report, exit 0) or enforce (exit 1 when a cell is below target, or worse than --baseline)
        #[arg(long)]
        gate: Option<String>,
        /// an earlier `gap` answer saved as JSON: only cells new below target or scored lower fail the gate
        #[arg(long)]
        baseline: Option<PathBuf>,
    },
    /// The findings with their status and their trail across the rounds
    Findings {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
        /// only findings that are not fixed
        #[arg(long)]
        open: bool,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// What to fix to raise the lowest dimension: the dimension furthest under its target in the latest round, its cells below target with the juror's notes, and its findings that are not fixed
    Next {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// The scored cells of every run in date and round order, with the change from the first point to the last
    Trend {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        dimension: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// The regression gate between rounds: refuses a drop beyond the base's noise (exit 11), a cell fallen under its target (10), a cell no longer scored (12), a loosened rubric no logged decision allows (13). Several runs on a side are repeats; their spread is the noise
    Gate {
        /// a base run id (repeatable: repeats of one scoring)
        #[arg(long, required = true)]
        base: Vec<String>,
        /// a head run id (repeatable)
        #[arg(long, required = true)]
        head: Vec<String>,
        /// the most noise one cell may carry, as a fraction of the scale (default 0.5)
        #[arg(long = "noise-cap")]
        noise_cap: Option<f64>,
        /// report and exit 0 even when the gate would refuse
        #[arg(long)]
        advisory: bool,
    },
    /// Every run against the files and the clone: pins, rubric hashes, references at the run's commit, fix commits; aged cells are the re-score list
    Check {
        /// the commit cited spans are compared at for the re-score list (default HEAD)
        #[arg(long)]
        against: Option<String>,
        #[arg(long = "ui-root")]
        ui_root: Option<PathBuf>,
    },
    /// Every round per rubric and repo: mean, change, cells below target, findings not fixed
    Index {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
        /// print a markdown table instead of the JSON answer
        #[arg(long)]
        markdown: bool,
    },
    /// Write the runs out as csv, json or md (round-trips through `score`)
    Export {
        format: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
    },
    /// Executable rules (`rule/1`): `rules selftest`, `rules eval`, `rules draft`, `rules accept`
    Rules {
        #[command(subcommand)]
        what: RulesCmd,
    },
    /// Record a decision (`decision/1`), the one way to loosen a rubric or a rule: `decision add`
    Decision {
        #[command(subcommand)]
        what: DecisionCmd,
    },
    /// The decisions on file, each with whether the gate honours it (its digest is in the action log)
    Decisions,
    /// Feedback (`feedback/1`) that becomes rules: `feedback add`, `feedback list`
    Feedback {
        #[command(subcommand)]
        what: FeedbackCmd,
    },
    /// Every file of a git repository against the deny-list of hashed words, machine paths and real emails (exit 1 on a hit; never prints the word)
    PrivacyCheck {
        /// the repository (default: --root)
        #[arg(long)]
        path: Option<PathBuf>,
        /// print the sha256 of a word for `.privacy-denylist` and exit
        #[arg(long)]
        hash: Option<String>,
    },
    /// The command reference, generated from this binary
    Commands {
        /// markdown (the page a repository keeps as docs/commands.md)
        #[arg(long)]
        markdown: bool,
    },
}

#[derive(Subcommand)]
enum RepoCmd {
    /// Register a git clone under a name
    Add {
        name: String,
        path: PathBuf,
        /// who records it (written to the action log)
        #[arg(long)]
        by: String,
    },
}

#[derive(Subcommand)]
enum RubricCmd {
    /// Snapshot a rubric file (front matter and a dimension table) under `rubrics/`
    Add {
        file: PathBuf,
        /// who records it (written to the action log)
        #[arg(long)]
        by: String,
        /// read and validate it, report what would be added; write nothing
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum RulesCmd {
    /// Every active rule against its red and its green fixture: a rule that does not fail red and pass green is broken (exit 1)
    Selftest {
        /// the folder holding `rules/` and `fixtures/`
        #[arg(long)]
        rules: PathBuf,
    },
    /// Every active rule over one `{"facts": {...}}` file, after the self-test. Exit 10 when a blocking rule fails
    Eval {
        #[arg(long)]
        rules: PathBuf,
        #[arg(long)]
        facts: PathBuf,
    },
    /// A `rule/1` skeleton for a feedback record (printed, not written), and a `rule-drafted` event on it
    Draft {
        #[arg(long)]
        feedback: String,
        /// the rule id, `<family>.<name>`
        #[arg(long)]
        rule: String,
        /// the screen, module or team that answers for the rule
        #[arg(long)]
        owner: String,
        #[arg(long)]
        by: String,
    },
    /// Accept a rule, red first: its self-test fails red and passes green, it is red on the product's facts today, and a looser new version needs a decision. Writes `rules/<id>.json`
    Accept {
        file: PathBuf,
        /// the folder holding `rules/` and `fixtures/`
        #[arg(long)]
        rules: PathBuf,
        /// `{"facts": {...}}` of the product today
        #[arg(long)]
        facts: PathBuf,
        #[arg(long)]
        by: String,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum ChecksCmd {
    /// Spawn the spec's driver (`"driver": ["node", "measure.mjs"]`) with --spec and --out, then record its bundle as `checks record` does
    Run {
        spec: PathBuf,
        /// N or `next` (one more than the latest round of the spec's rubric and repo)
        #[arg(long, default_value = "next")]
        round: String,
        #[arg(long)]
        by: String,
        #[arg(long)]
        date: Option<String>,
        /// also store each page's raw HTML (prunable)
        #[arg(long = "keep-html")]
        keep_html: bool,
        /// a run of this round exists: record the next version of it
        #[arg(long)]
        rerun: bool,
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// keep the driver's bundle in this folder (default: a temporary folder removed after)
        #[arg(long = "keep-bundle")]
        keep_bundle: Option<PathBuf>,
        /// only these subjects (repeatable)
        #[arg(long)]
        only: Vec<String>,
    },
    /// Record a measured bundle (`check-measured/1`: DIR/measured.json and its files): blobs stored once, values scored by the spec's bands, one run, one evidence manifest, fact sets
    Record {
        spec: PathBuf,
        #[arg(long)]
        measured: PathBuf,
        #[arg(long, default_value = "next")]
        round: String,
        #[arg(long)]
        by: String,
        #[arg(long)]
        date: Option<String>,
        #[arg(long = "keep-html")]
        keep_html: bool,
        #[arg(long)]
        rerun: bool,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// Import a REA evidence bundle (REA's `export_evidence_bundle`, evidence_format 2) as fact sets of one subject: each fact
    /// cites REA's own `ev_` id with REA's authority, confidence and limitations; a manifest records the REA version, the
    /// format and the bundle's sha256. REA is optional: the built-in driver (`checks run`) needs none
    #[command(name = "import-rea")]
    ImportRea {
        bundle: PathBuf,
        /// the subject of every record no --origin rule names (e.g. ours)
        #[arg(long)]
        item: Option<String>,
        /// ORIGIN=ITEM (repeatable): the records of a site belong to that subject, when one REA session captured several
        /// (e.g. --origin https://site-b.example=siteb); a record of an origin no rule names, with no --item, is listed unmapped
        #[arg(long)]
        origin: Vec<String>,
        /// the page name in the fact keys (default: the last path segment of each captured URL)
        #[arg(long)]
        page: Option<String>,
        /// the page type of every record (home, category, event, market-binary, ...): facts keyed `<type>.<fact>`; default the
        /// store's `facts page-type` rules by URL, else `<page>.<viewport>.` keys
        #[arg(long = "page-type")]
        page_type: Option<String>,
        /// the viewport the bundle was captured in (desktop, phone, 1280x900), when the bundle does not say: every fact carries it,
        /// so a phone capture of the same page is compared as a cell of its own
        #[arg(long)]
        viewport: Option<String>,
        /// real | sample | mockup
        #[arg(long, default_value = "real")]
        tag: String,
        #[arg(long)]
        by: String,
        /// N or `next` (default next, per facet)
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        date: Option<String>,
        /// the REA release that exported the bundle (the bundle names none); default: the installed REA, if any
        #[arg(long = "rea-version")]
        rea_version: Option<String>,
        #[arg(long)]
        rerun: bool,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum SnapshotCmd {
    /// The stored snapshots: id, page, viewport, time, request count, complete, whether the HAR is still held
    List {
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Did the page change? `diff A B` (two ids), `diff A` (the latest two of A's page), or `diff ITEM PAGE@VIEWPORT`
    Diff {
        a: String,
        b: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum EvidenceCmd {
    /// Per cell: the description, value, score, verdict, and per context the time, viewport, theme, selector and the crop and HTML files
    Show {
        /// a run id, or a rubric (its latest run with evidence)
        run: String,
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        dimension: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The context blobs (page shots, full-page HTML) of rounds older than the last N per rubric; crops and snippets stay. A plan unless --apply
    Prune {
        #[arg(long = "keep-rounds")]
        keep_rounds: u32,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum FactsCmd {
    /// Record `fact-import/1` sets (one object or an array: item, facet, tag, date, facts [{key, value, evidence, confidence, authority, note}])
    Import {
        file: PathBuf,
        #[arg(long)]
        by: String,
        /// N or `next` (default: the file's round, else next)
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        rerun: bool,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// Per subject and facet: the latest set of every source combined (sources listed, cells two sources disagree on counted)
    List {
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        facet: Option<String>,
        /// the latest set alone, as before sources were combined
        #[arg(long = "latest-only")]
        latest_only: bool,
    },
    /// One subject's facts, combined across sources, in reading order (facet, viewport, region, column, order, key), with
    /// position, state, variant, seen-at and source: `facts query --item ref --facet nav --region header`
    Query {
        #[arg(long)]
        item: String,
        #[arg(long)]
        facet: Option<String>,
        /// a key glob (`*` any run): `portfolio.*`
        #[arg(long)]
        key: Option<String>,
        /// facts of this viewport and facts that hold in every viewport
        #[arg(long)]
        viewport: Option<String>,
        /// facts of this state and facts that hold in every state
        #[arg(long)]
        state: Option<String>,
        /// facts of this combination and facts that hold in every one
        #[arg(long)]
        variant: Option<String>,
        /// only facts placed in this region (header, nav, main, side, footer, toolbar, sheet, modal, overlay)
        #[arg(long)]
        region: Option<String>,
        /// only facts whose value holds this text (a list element equal to it, or a text containing it)
        #[arg(long)]
        contains: Option<String>,
        #[arg(long = "latest-only")]
        latest_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// What changed for a subject since a date (`2026-12-01`), a round (`r3`) or the latest set of another subject
    /// (`item:ours`: their side since our last capture): per cell added, gone or changed, with seen-at
    Changes {
        #[arg(long)]
        item: String,
        #[arg(long)]
        since: String,
        #[arg(long)]
        facet: Option<String>,
        #[arg(long = "latest-only")]
        latest_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// The parity register of a pair: element, theirs (position | content), ours, status (match, close, gap, deliberate,
    /// ours_extra, later), reason, evidence, seen-at; `--out DIR` writes `<a>-vs-<b>.csv` and `.md`, marked GENERATED
    Register {
        a: String,
        b: String,
        #[arg(long)]
        facet: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long = "latest-only")]
        latest_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// Mark a difference from a reference as kept on purpose (`--reason -` withdraws it); compare and gaps then show it as
    /// deliberate. `--from FILE` records every declaration of a `parity-deliberate/1` file instead
    Deliberate {
        #[arg(long, required_unless_present = "from")]
        facet: Option<String>,
        #[arg(long, required_unless_present = "from")]
        key: Option<String>,
        /// the reference it differs from (default every reference)
        #[arg(long)]
        item: Option<String>,
        #[arg(long, required_unless_present = "from")]
        reason: Option<String>,
        /// deliberate (default), later or ours_extra
        #[arg(long)]
        status: Option<String>,
        /// a `parity-deliberate/1` file: `{schema, entries: [{facet, key, status, reason, their_position, their_content, ours_position, ours_content, evidence}]}`
        #[arg(long, conflicts_with_all = ["facet", "key", "reason", "status"])]
        from: Option<PathBuf>,
        #[arg(long)]
        by: String,
    },
    /// Map a URL pattern (`*` = any run) to a page type, for one subject or all: `checks import-rea` then keys that page's facts
    /// `<type>.<fact>` so ours and a reference align by type (`--type -` withdraws)
    #[command(name = "page-type")]
    PageType {
        #[arg(long)]
        pattern: String,
        /// home | category | event | market-binary | market-multi | market-ladder | market-timed | sports-game | search | leaderboard | profile
        #[arg(long = "type")]
        ty: String,
        #[arg(long)]
        item: Option<String>,
        #[arg(long)]
        by: String,
    },
    /// The page-type rules in force
    #[command(name = "page-types")]
    PageTypes,
}

#[derive(Subcommand)]
enum DecisionCmd {
    /// Record a decision: who (--by), why, and what it loosens: a rubric (--rule BASE --to HEAD [--dimension D]..) or a rule (--rule ID --from-version N --to-version M)
    Add {
        #[arg(long)]
        id: String,
        /// the base rubric, or the rule id
        #[arg(long)]
        rule: String,
        /// loosen | retire | promote
        #[arg(long, default_value = "loosen")]
        action: String,
        #[arg(long)]
        why: String,
        /// who decided (written to the decision and the action log)
        #[arg(long)]
        by: String,
        /// the head rubric the loosening is allowed into (pinned by its sha256)
        #[arg(long)]
        to: Option<String>,
        /// only these dimensions (repeatable; `*` = the scale)
        #[arg(long = "dimension")]
        dimension: Vec<String>,
        #[arg(long = "from-version")]
        from_version: Option<u32>,
        #[arg(long = "to-version")]
        to_version: Option<u32>,
        /// YYYY-MM-DD (default: today, UTC)
        #[arg(long)]
        date: Option<String>,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum FeedbackCmd {
    /// Store `feedback/1` records (JSON lines or an array). A record holding an email or a phone number refuses the batch unless --redact
    Add {
        file: PathBuf,
        #[arg(long)]
        by: String,
        #[arg(long)]
        redact: bool,
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// The records with their status now and their trail
    List {
        /// only records not fixed, closed or declined
        #[arg(long)]
        open: bool,
    },
}

fn verb(c: &Cmd) -> &'static str {
    match c {
        Cmd::Repo { .. } => "repo-add",
        Cmd::Repos => "repos",
        Cmd::Rubric { .. } => "rubric-add",
        Cmd::Rubrics => "rubrics",
        Cmd::Score { .. } => "score",
        Cmd::Checks { what: ChecksCmd::Run { .. } } => "checks-run",
        Cmd::Checks { what: ChecksCmd::Record { .. } } => "checks-record",
        Cmd::Checks { what: ChecksCmd::ImportRea { .. } } => "checks-import-rea",
        Cmd::Evidence { what: EvidenceCmd::Show { .. } } => "evidence-show",
        Cmd::Evidence { what: EvidenceCmd::Prune { .. } } => "evidence-prune",
        Cmd::Snapshot { what: SnapshotCmd::List { .. } } => "snapshot-list",
        Cmd::Snapshot { what: SnapshotCmd::Diff { .. } } => "snapshot-diff",
        Cmd::Status { .. } => "status",
        Cmd::Overview { .. } => "overview",
        Cmd::Diff { .. } => "diff",
        Cmd::Gaps { .. } => "gaps",
        Cmd::History { .. } => "history",
        Cmd::Facts { what: FactsCmd::Import { .. } } => "facts-import",
        Cmd::Facts { what: FactsCmd::List { .. } } => "facts-list",
        Cmd::Facts { what: FactsCmd::Query { .. } } => "facts-query",
        Cmd::Facts { what: FactsCmd::Changes { .. } } => "facts-changes",
        Cmd::Facts { what: FactsCmd::Register { .. } } => "facts-register",
        Cmd::Facts { what: FactsCmd::Deliberate { .. } } => "facts-deliberate",
        Cmd::Facts { what: FactsCmd::PageType { .. } } => "facts-page-type",
        Cmd::Facts { what: FactsCmd::PageTypes } => "facts-page-types",
        Cmd::Compare { .. } => "compare",
        Cmd::Runs { .. } => "runs",
        Cmd::Show { .. } => "show",
        Cmd::Gap { .. } => "gap",
        Cmd::Findings { .. } => "findings",
        Cmd::Next { .. } => "next",
        Cmd::Trend { .. } => "trend",
        Cmd::Gate { .. } => "gate",
        Cmd::Check { .. } => "check",
        Cmd::Index { .. } => "index",
        Cmd::Export { .. } => "export",
        Cmd::Rules { what: RulesCmd::Selftest { .. } } => "rules-selftest",
        Cmd::Rules { what: RulesCmd::Eval { .. } } => "rules-eval",
        Cmd::Rules { what: RulesCmd::Draft { .. } } => "rules-draft",
        Cmd::Rules { what: RulesCmd::Accept { .. } } => "rules-accept",
        Cmd::Decision { .. } => "decision-add",
        Cmd::Decisions => "decisions",
        Cmd::Feedback { what: FeedbackCmd::Add { .. } } => "feedback-add",
        Cmd::Feedback { what: FeedbackCmd::List { .. } } => "feedback-list",
        Cmd::PrivacyCheck { .. } => "privacy-check",
        Cmd::Commands { .. } => "commands",
    }
}

/// The answer of a verb and the exit code it asks for (its `exit`, read by `improve::exit_code`; 0 for `gate --advisory`).
fn run(cli: &Cli) -> Result<(Value, i32)> {
    let (root, rr) = (cli.root.as_path(), cli.reviews_root.as_deref());
    let v = answer(cli, root, rr)?;
    let code = if matches!(cli.cmd, Cmd::Gate { advisory: true, .. }) { 0 } else { improve::exit_code(&v) };
    Ok((v, code))
}

fn answer(cli: &Cli, root: &Path, rr: Option<&Path>) -> Result<Value> {
    let plain = Ok;
    match &cli.cmd {
        Cmd::Repo { what: RepoCmd::Add { name, path, by } } => plain(improve::repo_add(root, name, path, by)?),
        Cmd::Repos => plain(improve::repos(root)?),
        Cmd::Rubric { what: RubricCmd::Add { file, by, dry_run } } => plain(reviews::rubric_add(root, rr, file, by, *dry_run)?),
        Cmd::Rubrics => plain(reviews::rubrics(root, rr)?),
        Cmd::Score { file, rubric, repo, by, sha, juror, model, kind, round, date, evidence_base, alias, supersedes, findings, ui_root, captures, dry_run, redact, rerun, only_listed, label } => plain(reviews::import(
            root,
            rr,
            &reviews::ImportOpts {
                file,
                rubric,
                repo: repo.as_deref().or(label.as_deref()).unwrap_or(if captures.is_some() { "captures" } else { "files" }),
                by,
                sha: sha.as_deref(),
                juror: juror.as_deref(),
                model: model.as_deref(),
                kind: kind.as_deref(),
                round: *round,
                date: date.as_deref(),
                evidence_base,
                aliases: alias,
                supersedes: supersedes.as_deref(),
                findings: findings.as_deref(),
                ui_root: ui_root.as_deref(),
                captures: captures.as_deref(),
                dry_run: *dry_run,
                redact: *redact,
                detached: repo.is_none() && captures.is_none(),
                rerun: *rerun,
                only_listed: *only_listed,
            },
        )?),
        Cmd::Checks { what: ChecksCmd::Run { spec, round, by, date, keep_html, rerun, dry_run, keep_bundle, only } } => plain(checks::run(
            root,
            rr,
            &checks::RunOpts {
                record: checks::RecordOpts { spec, measured: Path::new(""), round, by, date: date.as_deref(), keep_html: *keep_html, rerun: *rerun, dry_run: *dry_run },
                keep_bundle: keep_bundle.as_deref(),
                only,
            },
        )?),
        Cmd::Checks { what: ChecksCmd::Record { spec, measured, round, by, date, keep_html, rerun, dry_run } } => {
            plain(checks::record(root, rr, &checks::RecordOpts { spec, measured, round, by, date: date.as_deref(), keep_html: *keep_html, rerun: *rerun, dry_run: *dry_run })?)
        }
        Cmd::Checks { what: ChecksCmd::ImportRea { bundle, item, origin, page, page_type, viewport, tag, by, round, date, rea_version, rerun, dry_run } } => plain(rea::import(
            root,
            rr,
            &rea::ImportOpts {
                bundle,
                item: item.as_deref(),
                origins: origin,
                page: page.as_deref(),
                page_type: page_type.as_deref(),
                viewport: viewport.as_deref(),
                tag,
                by,
                round: round.as_deref(),
                date: date.as_deref(),
                rea_version: rea_version.as_deref(),
                rerun: *rerun,
                dry_run: *dry_run,
            },
        )?),
        Cmd::Evidence { what: EvidenceCmd::Show { run, item, dimension, .. } } => plain(evidence::show(root, rr, run, item.as_deref(), dimension.as_deref())?),
        Cmd::Evidence { what: EvidenceCmd::Prune { keep_rounds, apply, .. } } => plain(evidence::prune(root, rr, *keep_rounds, *apply)?),
        Cmd::Snapshot { what: SnapshotCmd::List { item, .. } } => plain(snapshot::list(root, rr, item.as_deref())?),
        Cmd::Snapshot { what: SnapshotCmd::Diff { a, b, .. } } => plain(snapshot::diff(root, rr, a, b.as_deref())?),
        Cmd::Status { item, category, top, .. } => plain(query::status(root, rr, item.as_deref(), category.as_deref(), *top)?),
        Cmd::Overview { .. } => plain(query::overview(root, rr)?),
        Cmd::Diff { rubric, round, item, all, .. } => plain(query::diff(root, rr, rubric.as_deref(), round[0], round[1], item.as_deref(), *all)?),
        Cmd::Gaps { top, item, category, facets: f, ours, refs, .. } => {
            let refs: Vec<String> = if refs.is_empty() && *f {
                let l = facts::list(root, rr, None, None, false)?;
                let mut v: Vec<String> = l["items"].as_array().into_iter().flatten().filter_map(|x| x["item"].as_str()).filter(|x| x != ours).map(String::from).collect();
                v.dedup();
                v
            } else {
                refs.clone()
            };
            plain(query::gaps(root, rr, *top, item.as_deref(), category.as_deref(), f.then_some((ours.as_str(), refs.as_slice())))?)
        }
        Cmd::History { item, dimension, .. } => plain(query::history(root, rr, item, dimension.as_deref())?),
        Cmd::Facts { what: FactsCmd::Import { file, by, round, rerun, dry_run } } => plain(facts::import(root, rr, file, by, round.as_deref(), *rerun, *dry_run)?),
        Cmd::Facts { what: FactsCmd::List { item, facet, latest_only } } => plain(facts::list(root, rr, item.as_deref(), facet.as_deref(), *latest_only)?),
        Cmd::Facts { what: FactsCmd::Query { item, facet, key, viewport, state, variant, region, contains, latest_only, .. } } => plain(parity::query(
            root,
            rr,
            &parity::QueryOpts {
                item,
                facet: facet.as_deref(),
                key: key.as_deref(),
                viewport: viewport.as_deref(),
                state: state.as_deref(),
                variant: variant.as_deref(),
                region: region.as_deref(),
                contains: contains.as_deref(),
                latest_only: *latest_only,
            },
        )?),
        Cmd::Facts { what: FactsCmd::Changes { item, since, facet, latest_only, .. } } => plain(parity::changes(root, rr, item, facet.as_deref(), since, *latest_only)?),
        Cmd::Facts { what: FactsCmd::Register { a, b, facet, out, latest_only, .. } } => plain(parity::register(root, rr, a, b, facet.as_deref(), out.as_deref(), *latest_only)?),
        Cmd::Facts { what: FactsCmd::Deliberate { from: Some(file), item, by, .. } } => plain(facts::deliberate_from(root, rr, file, item.as_deref(), by)?),
        Cmd::Facts { what: FactsCmd::Deliberate { facet, key, item, reason, status, by, .. } } => plain(facts::deliberate_with(
            root,
            rr,
            facet.as_deref().unwrap_or(""),
            key.as_deref().unwrap_or(""),
            item.as_deref(),
            reason.as_deref().unwrap_or(""),
            by,
            status.as_deref(),
        )?),
        Cmd::Facts { what: FactsCmd::PageType { pattern, ty, item, by } } => plain(comparegraph_score::anatomy::add_type(root, rr, pattern, ty, item.as_deref(), by)?),
        Cmd::Facts { what: FactsCmd::PageTypes } => plain(comparegraph_score::anatomy::list_types(root, rr)),
        Cmd::Compare { a, b, facet, key, viewport, state, variant, status, latest_only, .. } => plain(facts::compare_with(
            root,
            rr,
            a,
            b,
            facet.as_deref(),
            &facts::CmpOpts { latest_only: *latest_only, key: key.clone(), viewport: viewport.clone(), state: state.clone(), variant: variant.clone(), status: status.clone() },
        )?),
        Cmd::Runs { rubric, repo, limit } => plain(reviews::runs(root, rr, rubric.as_deref(), repo.as_deref(), *limit)?),
        Cmd::Show { run } => plain(reviews::show(root, rr, run)?),
        Cmd::Gap { rubric, run, item, limit, gate, baseline } => plain(reviews::gap(root, rr, rubric.as_deref(), run.as_deref(), item.as_deref(), *limit, gate.as_deref(), baseline.as_deref())?),
        Cmd::Findings { rubric, run, open, limit } => plain(reviews_more::findings(root, rr, rubric.as_deref(), run.as_deref(), *open, *limit)?),
        Cmd::Next { rubric, run, limit } => plain(improve::next(root, rr, rubric.as_deref(), run.as_deref(), *limit)?),
        Cmd::Trend { rubric, item, dimension, limit } => plain(reviews_more::trend(root, rr, rubric.as_deref(), item.as_deref(), dimension.as_deref(), *limit)?),
        Cmd::Gate { base, head, noise_cap, .. } => plain(improve::gate(root, rr, base, head, *noise_cap)?),
        Cmd::Check { against, ui_root } => plain(reviews_more::check(root, rr, against.as_deref(), ui_root.as_deref())?),
        Cmd::Index { rubric, limit, .. } => plain(improve::index(root, rr, rubric.as_deref(), *limit)?),
        Cmd::Export { format, out, rubric, run } => plain(reviews_more::export(root, rr, format, out, rubric.as_deref(), run.as_deref())?),
        Cmd::Rules { what: RulesCmd::Selftest { rules } } => plain(improve::rules_selftest(rules)?),
        Cmd::Rules { what: RulesCmd::Eval { rules, facts } } => plain(improve::rules_eval(rules, facts)?),
        Cmd::Rules { what: RulesCmd::Draft { feedback: f, rule, owner, by } } => plain(feedback::draft(root, rr, f, rule, owner, by)?),
        Cmd::Rules { what: RulesCmd::Accept { file, rules, facts, by, dry_run } } => plain(feedback::accept(root, rr, &feedback::AcceptOpts { file, rules, facts, by, dry_run: *dry_run })?),
        Cmd::Decision { what: DecisionCmd::Add { id, rule, action, why, by, to, dimension, from_version, to_version, date, dry_run } } => plain(decision::add(
            root,
            rr,
            &decision::AddOpts { id, rule, action, why, by, to: to.as_deref(), dimensions: dimension, from_version: *from_version, to_version: *to_version, date: date.as_deref(), dry_run: *dry_run },
        )?),
        Cmd::Decisions => plain(decision::list(root, rr)?),
        Cmd::Feedback { what: FeedbackCmd::Add { file, by, redact, dry_run } } => plain(feedback::add(root, rr, file, by, *redact, *dry_run)?),
        Cmd::Feedback { what: FeedbackCmd::List { open } } => plain(feedback::list(root, rr, *open)?),
        Cmd::PrivacyCheck { path, hash } => plain(privacy::check_answer(path.as_deref().unwrap_or(root), hash.as_deref()).map_err(AppError::InvalidArguments)?),
        Cmd::Commands { .. } => plain(Value::Null),
    }
}

/// The command reference as markdown: one section per verb, its help as clap prints it.
fn commands_markdown() -> String {
    fn walk(c: &clap::Command, path: &str, out: &mut String) {
        let subs: Vec<&clap::Command> = c.get_subcommands().filter(|s| s.get_name() != "help").collect();
        if subs.is_empty() {
            let mut c = c.clone().bin_name(path);
            *out += &format!("## `{path}`\n\n```text\n{}\n```\n\n", c.render_long_help().to_string().trim_end());
        }
        for s in subs {
            walk(s, &format!("{path} {}", s.get_name()), out);
        }
    }
    let cmd = Cli::command();
    let mut out = String::from(
        "# scoregraph commands\n\n<!-- Generated by `scoregraph commands --markdown`. Do not edit: change the command line in the code and regenerate. -->\n\n\
         Every verb prints one JSON envelope (`ok`, `verb`, `data`, `evidence`, `error`) on stdout. Global flags: `--root DIR` (the workspace, default `.`) and\n\
         `--reviews-root DIR` (default `<root>/reviews`). Exit codes: 0 ok; 1 an error or a refused `gap --gate enforce` or self-test; `gate` and `rules eval`\n\
         exit 10 (fell under target / a blocking rule fails), 11 (a drop beyond noise), 12 (coverage dropped), 13 (the rubric was loosened with no logged\n\
         decision that allows it); `privacy-check` exits 1 on a hit. Personal data (an email, a phone number, a long digit run) refuses a write unless `--redact`.\n\n",
    );
    walk(&cmd, "scoregraph", &mut out);
    out
}

fn envelope(verb: &str, res: &Result<(Value, i32)>) -> Value {
    match res {
        Ok((v, _)) => {
            let mut v = v.clone();
            let take = |v: &mut Value, k: &str| v.as_object_mut().and_then(|o| o.remove(k));
            let lims = take(&mut v, "limitation_items").unwrap_or_else(|| json!([]));
            let page = take(&mut v, "page");
            let bytes = v.to_string().len();
            let rows = match (&v, v.get("items")) {
                (Value::Array(a), _) => a.len(),
                (_, Some(Value::Array(a))) => a.len(),
                (Value::Null, _) => 0,
                _ => 1,
            };
            // a score is a juror's judgement: every answer that carries one says so
            let conf = if lims.as_array().is_some_and(|a| !a.is_empty()) { "inferred" } else { "observed" };
            let mut e = json!({ "ok": true, "verb": verb, "schema": 1, "data": v, "evidence": { "confidence": conf, "limitations": lims } });
            if let Some(p) = page {
                e["page"] = p;
            }
            e["cost"] = json!({ "rows": rows, "bytes": bytes });
            e
        }
        Err(e) => {
            let mut body = json!({ "code": e.code(), "message": e.to_string() });
            if let Some(h) = e.hint() {
                body["hint"] = json!(h);
            }
            if let Some(d) = e.data() {
                body["data"] = d;
            }
            json!({ "ok": false, "verb": verb, "schema": 1, "data": null, "evidence": { "confidence": "unknown", "limitations": [] }, "cost": { "rows": 0, "bytes": 0 }, "error": body })
        }
    }
}

fn print_plain(cli: &Cli, root: &Path) -> Option<String> {
    match &cli.cmd {
        Cmd::Commands { markdown: true } => Some(commands_markdown()),
        Cmd::Commands { markdown: false } => {
            let cmd = Cli::command();
            Some(cmd.get_subcommands().map(|s| format!("{:<10} {}
", s.get_name(), s.get_about().map(|a| a.to_string()).unwrap_or_default())).collect())
        }
        Cmd::Index { rubric, limit, markdown: true } => improve::index(root, cli.reviews_root.as_deref(), rubric.as_deref(), *limit).ok().map(|v| improve::index_markdown(&v)),
        _ => None,
    }
}

type Render = fn(&Value) -> String;
fn text_renderer(c: &Cmd) -> Option<Render> {
    match c {
        Cmd::Status { json: false, .. } => Some(query::status_text),
        Cmd::Overview { json: false } => Some(query::overview_text),
        Cmd::Diff { json: false, .. } => Some(query::diff_text),
        Cmd::Gaps { json: false, .. } => Some(query::gaps_text),
        Cmd::History { json: false, .. } => Some(query::history_text),
        Cmd::Compare { json: false, .. } => Some(facts::compare_text),
        Cmd::Facts { what: FactsCmd::Query { json: false, .. } } => Some(parity::query_text),
        Cmd::Facts { what: FactsCmd::Changes { json: false, .. } } => Some(parity::changes_text),
        Cmd::Facts { what: FactsCmd::Register { json: false, .. } } => Some(parity::register_text),
        Cmd::Evidence { what: EvidenceCmd::Show { json: false, .. } } => Some(evidence::show_text),
        Cmd::Snapshot { what: SnapshotCmd::List { json: false, .. } } => Some(snapshot::list_text),
        Cmd::Snapshot { what: SnapshotCmd::Diff { json: false, .. } } => Some(snapshot::diff_text),
        Cmd::Evidence { what: EvidenceCmd::Prune { json: false, .. } } => Some(|v: &Value| format!("{}\n", serde_json::to_string_pretty(v).unwrap())),
        _ => None,
    }
}

/// What one run of the binary prints and its exit code.
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// Run the command line on `args` (the first is the program name): the envelope (or the plain page) and the exit code,
/// exactly what `main` prints.
pub fn run_args<I, T>(args: I) -> Outcome
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    // the command line is a large derive: an unoptimised build overflows Windows' 1 MiB main-thread stack while parsing it, so
    // the verb runs on a thread of its own with room to spare
    let args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    match std::thread::Builder::new().name("scoregraph".into()).stack_size(16 << 20).spawn(move || run_parsed(args)) {
        Ok(h) => h.join().unwrap_or_else(|_| Outcome { stdout: String::new(), stderr: "scoregraph: the command panicked\n".into(), code: 101 }),
        Err(e) => Outcome { stdout: String::new(), stderr: format!("scoregraph: cannot start the command thread: {e}\n"), code: 1 },
    }
}

fn run_parsed(args: Vec<std::ffi::OsString>) -> Outcome {
    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(e) => {
            let text = e.render().to_string();
            let (stdout, stderr) = if e.use_stderr() { (String::new(), text) } else { (text, String::new()) };
            return Outcome { stdout, stderr, code: e.exit_code() };
        }
    };
    comparegraph_core::governance::set_engine(concat!("scoregraph ", env!("CARGO_PKG_VERSION")));
    if let Some(page) = print_plain(&cli, &cli.root) {
        return Outcome { stdout: page, stderr: String::new(), code: 0 };
    }
    let res = run(&cli);
    // the reading verbs answer in text for a person unless --json; an error is always the envelope
    if let (Ok((v, code)), Some(render)) = (&res, text_renderer(&cli.cmd)) {
        return Outcome { stdout: render(v), stderr: String::new(), code: *code };
    }
    let stdout = format!("{}
", envelope(verb(&cli.cmd), &res));
    match &res {
        Ok((_, c)) => Outcome { stdout, stderr: String::new(), code: *c },
        Err(e) => Outcome { stdout, stderr: format!("scoregraph: {e}
"), code: 1 },
    }
}
