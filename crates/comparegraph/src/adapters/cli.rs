#![allow(clippy::result_large_err)] // serde_json::Value is larger with arbitrary_precision
use crate::adapters::envelope::Envelope;
use crate::application::graph as g;
use crate::application::{
    build::build_repo,
    export::{export_csv, export_json},
    setup,
    search::{search, SearchQuery},
    AppError,
};
use crate::providers::{by_name, BuildOptions};
use crate::store::Store;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "comparegraph",
    version = concat!(env!("CARGO_PKG_VERSION"), "+", env!("COMPAREGRAPH_GIT_SHA")),
    about = "Many clones, one taxonomy, evidence on every cell",
    after_help = "Scoring: `comparegraph score <scoregraph command>` runs the scoregraph command line from this binary (`comparegraph score score FILE --captures DIR`, `comparegraph score --help`).\nCheck runs and evidence: `comparegraph checks run SPEC --by WHO`, `status`, `overview`, `diff --round A B`, `gaps --top N [--facets]`, `history ITEM`, `evidence show|prune`, `facts import|list|deliberate`, `compare A B --facet F` (the scoregraph verbs of the same name)."
)]
pub struct Cli {
    #[arg(long, global = true, default_value = ".")]
    pub root: PathBuf,
    #[arg(long, global = true)]
    pub pretty: bool,
    /// use an external provider that has no comparegraph-plugin.toml beside it
    #[arg(long, global = true)]
    pub allow_unverified: bool,
    /// re-root the clone paths a copied store holds, as `FROM=TO` (repeatable): `--root-map /data/repos=D:/repos`
    #[arg(long, global = true, value_name = "FROM=TO")]
    pub root_map: Vec<String>,
    /// seconds a writer waits for another writer's store lock before failing (default 30, at most 3600; env COMPAREGRAPH_WAIT)
    #[arg(long, global = true, value_name = "SECS")]
    pub wait: Option<u64>,
    /// Set by the MCP adapter; on the command line `--ref` is an option of each verb that takes it (a global flag would clash with `ui diff --ref`)
    #[arg(skip)]
    pub git_ref: Option<String>,
    #[command(subcommand)]
    pub cmd: Cmd,
}
#[derive(Subcommand)]
pub enum UiCmd {
    /// Products with evidence, and what each has
    Products,
    /// The screens of a product with archetype and captures
    Screens { product: String },
    /// One capture: metrics with pass/fail, layout, style, image path
    Show {
        product: String,
        screen: String,
        #[arg(long, default_value = "populated")]
        state: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
    },
    /// Two products on the same screen, state and viewport: metrics, layout and style in words, both image paths
    Diff {
        /// a screen id or a map.csv row id
        target: String,
        #[arg(long)]
        ours: String,
        #[arg(long = "ref")]
        refp: String,
        #[arg(long, default_value = "populated")]
        state: String,
        #[arg(long)]
        viewport: Option<String>,
        /// the reference's device; a different one than --viewport is refused (cross-device)
        #[arg(long)]
        ref_viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
        #[arg(long)]
        ref_seat: Option<String>,
    },
    /// Rows of a family by products, each cell pass count / 12 or `-`, via map.csv
    Matrix {
        family: String,
        #[arg(long, default_value = "populated")]
        state: String,
        #[arg(long)]
        viewport: Option<String>,
        /// one column per device (`desktop-1440,iphone` or `all`): each cell is `pass/12 <support class>`, `-` or `n/a (absent)`; plus support-class counts per product and device
        #[arg(long)]
        devices: Option<String>,
        /// also list the captures with failed network calls (4xx/5xx/network error), from `net.failed`
        #[arg(long)]
        net: bool,
        /// the map.csv to read (default: ui/map.csv, else <ui-root>/map.csv where the sweep keeps it)
        #[arg(long)]
        map: Option<PathBuf>,
    },
    /// A product's design system (system.json, else derived) against the targets
    System { product: String },
    /// One flow (ui-flow/1) of a product
    Flow { product: String, task: String },
    /// The menu tree of a product and its derived numbers
    Nav {
        product: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
    },
    /// Two menu trees compared: places, depth, items per level, duplicates, dead items, overflow-only items
    NavDiff {
        #[arg(long)]
        ours: String,
        #[arg(long = "ref")]
        refp: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
        #[arg(long)]
        ref_seat: Option<String>,
    },
    /// Two products' network behaviour on the same screen, state and device: requests added, removed, changed by normalised method + path + response shape
    NetDiff {
        #[arg(long)]
        ours: String,
        #[arg(long = "ref")]
        refp: String,
        #[arg(long)]
        screen: Option<String>,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        device: Option<String>,
    },
    /// Which files of our web app draw a registry screen: registry route -> route table -> page file -> its render/import closure (depth-bounded), ranked, each with the edge kind and the route-match confidence
    Owners {
        screen: String,
        #[arg(long)]
        product: Option<String>,
        /// closure depth, default 3, at most 6
        #[arg(long)]
        depth: Option<usize>,
        /// the web app folder inside the root repo, default apps/web/src
        #[arg(long)]
        src: Option<String>,
        /// the file holding the <Route> table, default the app root App.tsx
        #[arg(long)]
        router: Option<String>,
    },
    /// The reverse: which registry screens render this file (through the same closure), for a lane's blast radius across screens
    ScreensOf {
        file: String,
        #[arg(long)]
        product: Option<String>,
        #[arg(long)]
        depth: Option<usize>,
        #[arg(long)]
        src: Option<String>,
        #[arg(long)]
        router: Option<String>,
    },
    /// The interaction graph of a product (ui-graph/1): reachable screens, depth, orphans, dead actions, cycles, actions per screen
    Graph {
        product: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
    },
    /// The shortest click path between two screens of a product's graph (bounded by --max-len)
    Path {
        product: String,
        from: String,
        to: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
        /// most clicks looked at, 1..=20
        #[arg(long, default_value_t = 8)]
        max_len: usize,
    },
    /// Two interaction graphs compared: depth to each comparable screen, orphans, dead actions; `--ref target` builds the intended graph from target-nav.json
    GraphDiff {
        #[arg(long)]
        ours: String,
        #[arg(long = "ref")]
        refp: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
        #[arg(long)]
        ref_seat: Option<String>,
        /// which tree of target-nav.json (app | router | console); default by product
        #[arg(long)]
        tree: Option<String>,
    },
    /// The design copy of a product read as structure (ui-structure/1): navigation placement, columns, master/detail, how details open, tokens, components, and the desktop-to-phone transitions
    Structure {
        product: String,
        #[arg(long)]
        screen: Option<String>,
        #[arg(long)]
        viewport: Option<String>,
        /// judge every capture as this archetype (default: the capture's own, else market-screen when the page shows price buttons and a chart)
        #[arg(long)]
        archetype: Option<String>,
    },
    /// Turn the design copies of a ui root (ui/<product>/design/*.json, from tools/ui/design-capture.mjs) into ui-evidence/1 files every other ui verb reads; metrics are written unmeasured, a loading screen is filed as loading-skeleton
    FromDesign {
        /// only this product (default: every product with design copies)
        #[arg(long)]
        product: Option<String>,
        /// write the evidence under this folder instead of the ui root (the screenshots are copied)
        #[arg(long)]
        out: Option<PathBuf>,
        /// the evidence version: a digest or git sha, never `latest`
        #[arg(long, default_value = "design-capture")]
        version: String,
        /// the state of a capture that is not a loading screen
        #[arg(long, default_value = "populated")]
        state: String,
        /// list what would be written, write nothing
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// Two products' structure compared per screen: placement, columns, master/detail, details, and what each region became on the phone
    StructureDiff {
        #[arg(long)]
        ours: String,
        #[arg(long = "ref")]
        refp: String,
        #[arg(long)]
        screen: Option<String>,
        /// pair a screen of ours with a reference screen of another name, `OURS=THEIRS` (repeatable); the same names pair themselves
        #[arg(long = "pair", value_name = "OURS=THEIRS")]
        pair: Vec<String>,
    },
    /// Two controls of one design copy told apart as normal sight, protanopia and deuteranopia see them: fill and ink deltaE and contrast
    ColourVision {
        /// a design copy (`ui/<product>/design/<screen>-<viewport>.json`)
        file: PathBuf,
        /// the two controls: `@N`, `#id`, `.class`, `[data-testid=x]`, `text:Yes` ... (the `capture:` selector grammar)
        #[arg(long, num_args = 2, value_names = ["SEL_A", "SEL_B"], required = true)]
        pair: Vec<String>,
    },
    /// The recorded walk as a map (screen, action, next screen) with the design copies attached; `--out FILE.html` writes one page with a mermaid overview
    FlowMap {
        product: String,
        #[arg(long)]
        viewport: Option<String>,
        #[arg(long)]
        seat: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// A journey per product: completed / partial at step N / n/a, and its numbers
    Journey {
        journey: String,
        /// comma list of products
        #[arg(long)]
        products: Option<String>,
    },
    /// The coverage table of a run; a blank cell makes it incomplete
    Coverage { run: String },
    /// The determinism gate: two runs must agree on domHash, metrics, image dHash (<= 4 bits) and failed network calls for every shared key.
    /// Give each run its own ui root and compare with --root-a/--root-b; the two-run-id form only works when the runs wrote different evidence files.
    Verify {
        run_a: Option<String>,
        run_b: Option<String>,
        /// ui root holding one run (instead of run ids)
        #[arg(long, requires = "root_b", conflicts_with_all = ["run_a", "run_b"])]
        root_a: Option<PathBuf>,
        /// ui root holding one run (instead of run ids)
        #[arg(long, requires = "root_a")]
        root_b: Option<PathBuf>,
        /// also re-hash every evidence file and image blob of both runs against the digests the probe recorded (integrity_mismatch when one changed)
        #[arg(long)]
        integrity: bool,
    },
    /// Every cap the UI verbs apply (max-nodes, file size, page size, path length ...) with its unit and what is reported when it is hit
    Limits,
}
#[derive(Subcommand)]
pub enum Cmd {
    /// Register a clone (read, never run); with --name and no path, amend a registered repo's notes
    Add {
        path: Option<PathBuf>,
        #[arg(long)]
        name: Option<String>,
        /// register this clone as the workspace's root (spec §2b product/baseline modes)
        #[arg(long)]
        as_root: bool,
        /// re-point the registered repo `--name` at this path (claims and runs stay)
        #[arg(long, requires = "name")]
        replace: bool,
        /// record this SPDX licence instead of reading the clone's LICENSE file (a partial export has none)
        #[arg(long, value_name = "SPDX", conflicts_with = "licence_from")]
        licence: Option<String>,
        /// record this lane (take or study) instead of the one the licence gives
        #[arg(long)]
        lane: Option<String>,
        /// read the licence from another clone (the full source of a partial export)
        #[arg(long, value_name = "SOURCE_CLONE")]
        licence_from: Option<PathBuf>,
        /// the upstream commit this clone was exported from (a fresh `git init` has no head); '' clears it
        #[arg(long, value_name = "SHA")]
        source_commit: Option<String>,
        /// where this project's core now lives (a registered repo name or a URL); '' clears it
        #[arg(long, value_name = "REPO_OR_URL")]
        moved_to: Option<String>,
        /// default subset for `build`: read only files matching these gitignore-style globs (repeat; '' clears)
        #[arg(long, value_name = "GLOB")]
        include: Vec<String>,
        /// default subset for `build`: never read files matching these globs (repeat; '' clears); wins over --include
        #[arg(long, value_name = "GLOB")]
        exclude: Vec<String>,
    },
    /// Parse a registered clone into the graph (one run)
    Build {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        #[arg(long, default_value = "reference")]
        provider: String,
        /// build with several providers in turn (comma-separated, e.g. reference,crg) and score their agreement against the first
        #[arg(long, value_delimiter = ',')]
        providers: Vec<String>,
        #[arg(long, default_value_t = 1_048_576)]
        max_file_bytes: u64,
        #[arg(long, default_value_t = 50_000)]
        max_files: usize,
        /// bypass the per-file parse cache
        #[arg(long)]
        full: bool,
        /// print progress lines to stderr while building (also COMPAREGRAPH_PROGRESS=1); stdout stays one envelope
        #[arg(long)]
        progress: bool,
        /// read only files matching these gitignore-style globs (repeat); with --exclude, replaces the repo's `add` subset
        #[arg(long, value_name = "GLOB")]
        include: Vec<String>,
        /// never read files matching these globs (repeat); wins over --include; recorded on the run
        #[arg(long, value_name = "GLOB")]
        exclude: Vec<String>,
    },
    /// What a branch holds that its base does not: symbols added, removed and changed, how many the base already has under
    /// another name or path, the features they map to, and the files the base deleted or rewrote since the merge base. Both
    /// refs must be built (`build <REPO> --ref <ref>`); reports facts, no verdict
    Delta {
        repo: String,
        #[arg(long)]
        base: String,
        #[arg(long)]
        head: String,
        /// map head-only symbols to this family's features only (default: every registered family)
        #[arg(long)]
        family: Option<String>,
        /// rows listed per section (1..=2000); the summary counts are never truncated
        #[arg(long, default_value_t = 200)]
        max_nodes: usize,
        /// also give the whole-tree comparison (everything head holds against everything base holds)
        #[arg(long)]
        whole_tree: bool,
        /// build the refs that were never built (base, head and their merge base) instead of refusing
        #[arg(long)]
        build_missing: bool,
        /// like --build-missing, and also rebuild only the refs that moved since they were built
        #[arg(long)]
        refresh: bool,
    },
    /// Verify: schema, search index, citation locations, the action log. Writes nothing unless --mark
    Check {
        /// write `stale = 1` on the locations found stale (CLI only; logged)
        #[arg(long)]
        mark: bool,
        /// with --mark: also clear `stale` on locations whose cited lines hash as recorded again
        #[arg(long, requires = "mark")]
        recompute: bool,
        /// also recompute every latest run's store_hash (reads every node and edge)
        #[arg(long)]
        deep: bool,
        /// who asked (required with --mark; recorded in the action log)
        #[arg(long)]
        by: Option<String>,
    },
    /// Copy the store out: a consistent full copy (VACUUM INTO) or the non-rebuildable rows only; verified, with a manifest
    Backup {
        /// the folder the backup goes into (default .comparegraph/backups)
        #[arg(long)]
        out: Option<PathBuf>,
        /// only the rows that cannot be rebuilt (repos, families, features, runs without graph, claims, locations,
        /// decisions, relatedness, meta) and the action log, as one JSONL
        #[arg(long)]
        claims_only: bool,
        /// then remove the oldest backups of the same kind in --out beyond this many
        #[arg(long)]
        keep: Option<usize>,
        /// who takes it (recorded in the action log)
        #[arg(long)]
        by: String,
    },
    /// Replace the store with a backup: a plan by default; --apply verifies it, refuses while the store is in use,
    /// takes a pre-restore backup and moves the current store aside (never deleted)
    RestoreStore {
        backup: PathBuf,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        by: Option<String>,
    },
    /// Store retention: prune the parse cache (--parse-cache) or mark stuck runs abandoned (--stale-runs); dry-run by default
    Gc {
        /// drop parse-cache rows of other provider versions, then VACUUM
        #[arg(long, required_unless_present_any = ["stale_runs", "refs"], conflicts_with_all = ["stale_runs", "refs"])]
        parse_cache: bool,
        /// remove ref runs (`build --ref`) and their extracted trees when the ref is gone, a newer run of the same ref supersedes
        /// them (--keep), or they are older than --older-than-days; never a head run; refused while a claim cites one
        #[arg(long, conflicts_with = "stale_runs")]
        refs: bool,
        /// with --refs: keep the latest N runs of each ref (default 1)
        #[arg(long, default_value_t = 1, requires = "refs")]
        keep: usize,
        /// with --refs: also remove ref runs older than this many days
        #[arg(long, requires = "refs")]
        older_than_days: Option<u64>,
        /// runs still `running` past --older-than-hours become `abandoned`
        #[arg(long)]
        stale_runs: bool,
        /// keep this many provider versions (the running binary's first); default 1, or the policy's retention
        #[arg(long, requires = "parse_cache")]
        keep_versions: Option<usize>,
        /// drop every cache row (the next build of each clone parses every file)
        #[arg(long, requires = "parse_cache", conflicts_with = "keep_versions")]
        all_cache: bool,
        /// with --stale-runs: the age past which a `running` run is abandoned
        #[arg(long, default_value_t = 24)]
        older_than_hours: u64,
        /// a relevance-policy/1 file whose retention.parse_cache_versions is the default keep
        #[arg(long)]
        policy: Option<PathBuf>,
        #[arg(long)]
        apply: bool,
        /// who runs it (required with --apply; recorded in the action log)
        #[arg(long)]
        by: Option<String>,
    },
    /// Per repo: the factor counts and, with a relevance-policy/1 file, a score and a class; reads only
    Relevance {
        /// the policy (default .comparegraph/policy.json when present; none: every repo `unrated`)
        #[arg(long)]
        policy: Option<PathBuf>,
        /// restrict every factor to one family
        #[arg(long)]
        family: Option<String>,
        /// one repo with every term of its score
        #[arg(long)]
        explain: Option<String>,
        /// only this class (ROOT, KEEP-PRIMARY, KEEP, KEEP-NEW, ARCHIVE, REMOVE-CANDIDATE, unrated)
        #[arg(long)]
        class: Option<String>,
        /// the day ages are counted to (default: the newest timestamp in the store, not the clock)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
        /// page size (1..=500)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Pin finished runs that recorded no git head to a commit, only when every cited location hashes as recorded there (dry run by default)
    BackfillHead {
        /// only this repo's runs
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        by: Option<String>,
    },
    /// Soft-archive a repo: a manifest first, then a flag; its rows stay, it leaves the default views and `check`
    Archive {
        repo: String,
        #[arg(long)]
        why: String,
        #[arg(long)]
        by: String,
        #[arg(long)]
        policy: Option<PathBuf>,
        #[arg(long)]
        apply: bool,
        /// archive a primary, a pinned, an adopted or a port-source repo anyway; the reason is recorded
        #[arg(long, value_name = "REASON")]
        force_with_reason: Option<String>,
    },
    /// Bring an archived repo back (by its manifest or its name)
    Restore {
        target: String,
        #[arg(long)]
        by: String,
        /// the clone's folder now (default: the path at archive time)
        #[arg(long)]
        path: Option<PathBuf>,
        /// the clone is at another head: build it as it is now
        #[arg(long)]
        rebuild: bool,
        #[arg(long)]
        apply: bool,
    },
    /// The action log: `governance verify` re-walks its hash chain against the store
    Governance {
        #[command(subcommand)]
        what: GovernanceCmd,
    },
    /// Export the graph
    Export {
        #[command(subcommand)]
        what: ExportWhat,
    },
    /// Full-text search over symbols of each repo's latest run
    Search {
        query: String,
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// A symbol with callers, callees, community, licence lane; --detail full adds its current lines
    Show {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        qualified_name: String,
        #[arg(long)]
        detail: Option<String>,
        /// cap on the callers and on the callees listed (1..=2000); a truncated list says so in the limitations
        #[arg(long, default_value_t = 50)]
        max_callers: usize,
    },
    /// Nodes reachable from a symbol over calls/extends/implements, with hop distance and the path to each
    Traverse {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        qualified_name: String,
        #[arg(long, default_value = "both")]
        direction: String,
        #[arg(long, default_value_t = 3)]
        depth: usize,
        #[arg(long, default_value_t = 200)]
        max_nodes: usize,
        #[arg(long, default_value = "calls,extends,implements")]
        kinds: String,
        #[arg(long, default_value_t = 0.5)]
        min_confidence: f64,
        /// page size of the items (1..=500)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Everything that transitively depends on a symbol or file(s), by hop, plus the tests that reach it
    Impact {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        qualified_name: Option<String>,
        #[arg(long = "file")]
        file: Vec<String>,
        #[arg(long, default_value_t = 5)]
        depth: usize,
        #[arg(long, default_value_t = 500)]
        max_nodes: usize,
        #[arg(long, default_value_t = 0.5)]
        min_confidence: f64,
        /// page size of the items (1..=500)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Tests linked to a symbol directly or through at most 3 call hops
    TestsFor {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        qualified_name: String,
        #[arg(long, default_value_t = 200)]
        max_nodes: usize,
        #[arg(long, default_value_t = 0.5)]
        min_confidence: f64,
        /// page size of the items (1..=500)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Symbols nothing calls that are exported, handlers or main
    EntryPoints {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long, default_value_t = 0.5)]
        min_confidence: f64,
    },
    /// Candidates nothing references (dynamic dispatch is invisible)
    DeadCode {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long, default_value_t = 0.5)]
        min_confidence: f64,
    },
    /// Structural findings of a repo: import and extends cycles, dead imports, duplicate bodies, size and coupling
    /// outliers, boundary rules, dead-code candidates. --baseline writes the finding keys; --check exits 1 on a new one
    Health {
        repo: String,
        /// findings listed per section (the counts, the baseline and the check cover all of them)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// a short report: only the N highest-impact findings of each section (overrides --limit)
        #[arg(long)]
        top: Option<usize>,
        /// write the sorted finding keys to FILE
        #[arg(long, conflicts_with = "check")]
        baseline: Option<PathBuf>,
        /// exit 1 only when a finding is not in the baseline FILE
        #[arg(long)]
        check: Option<PathBuf>,
        /// include the dead-code candidates in the baseline and the check
        #[arg(long)]
        ratchet_dead_code: bool,
    },
    /// Report the store, every provider and each agent client's registration of the MCP server
    Doctor {
        /// compare registrations against this command instead of the running executable
        #[arg(long)]
        bin: Option<String>,
        /// one or two plain-text lines for a session-start hook (the one output that is not an envelope; --pretty is ignored): nothing without a store, else the repo count and the server registration of each detected client
        #[arg(long)]
        brief: bool,
    },
    /// Register the MCP server with agent clients: a plan by default, `--apply` writes (additive, backed up)
    Setup {
        /// claude, codex, cursor, gemini, opencode, hermes, windsurf, antigravity, kiro, copilot, copilot-cli, qwen, or all (installed clients only)
        #[arg(long, default_value = "all")]
        client: String,
        /// user (the client's own config) or project (the current directory)
        #[arg(long, default_value = "user")]
        scope: String,
        #[arg(long)]
        apply: bool,
        /// replace a `comparegraph` entry that differs: another workspace or shape (conflict) or a moved binary (stale); both are left untouched without it
        #[arg(long)]
        force: bool,
        /// the command to register (default: this binary)
        #[arg(long)]
        bin: Option<String>,
        /// do not write the CompareGraph block into the project's agent instruction file (CLAUDE.md, AGENTS.md, GEMINI.md, ...)
        #[arg(long)]
        no_rules: bool,
        /// do not register Claude Code's SessionStart hook
        #[arg(long)]
        no_hook: bool,
    },
    /// Print the MCP tool catalog as JSON (redirect to docs/catalog.json); --check compares it with the committed file
    Catalog {
        /// exit 1 (error catalog_stale) when the file differs byte-for-byte from the live catalog
        #[arg(long)]
        check: bool,
        /// the file --check compares against (default docs/catalog.json, relative to the current directory)
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Registered repos with their latest run summary (archived repos only with --archived or --all)
    Repos {
        /// page size (1..=500)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
        /// only the archived repos
        #[arg(long, conflicts_with = "all")]
        archived: bool,
        /// active and archived repos
        #[arg(long)]
        all: bool,
        /// only the repos whose code must not be ported (lane not take, a never-copy licence, or no licence read), with why
        #[arg(long)]
        no_port: bool,
        /// a relevance-policy/1 file whose licences.never_copy_extra extends the never-copy set
        #[arg(long)]
        policy: Option<PathBuf>,
        /// only the repos with a ref run whose ref moved or is gone, and only those runs in `ref_runs`
        #[arg(long)]
        stale: bool,
    },
    /// Module clusters of a repo's latest run
    Communities {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Serve the read verbs as an MCP stdio server (JSON-RPC, one object per line)
    Mcp,
    /// Candidate symbols and communities per feature of a family in one clone; writes nothing
    Map {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        family: String,
        #[arg(long)]
        feature: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
    /// Is a feature absent from a clone's graph? Four channels (symbols, paths, communities, kinds) plus the ranked
    /// `read_set` a `none` must read; reads, writes nothing
    AbsentCheck {
        /// `build`: read this git ref's tree (raw git blobs, nothing checked out, no clone filter runs) and record `ref` and `ref_commit` on the run. Graph read verbs: answer from the latest run built from this ref (default: the clone's head run)
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        repo: String,
        family: String,
        feature: String,
        /// also search these terms (the ones a `claim none --searched` would carry); they join the read set
        #[arg(long)]
        searched: Option<String>,
        /// also rank css/scss/html parser nodes in the read set (left out by default; a `none` is judged without them)
        #[arg(long)]
        include_non_code: bool,
    },
    /// Score each clone against each family (related|adjacent|unrelated) and record the band
    Relate {
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        family: Option<String>,
        /// read the latest stored rows; compute and record nothing
        #[arg(long)]
        stored: bool,
    },
    /// Record a claim (has|partial|none|unknown) about a feature in a clone, with citations that resolve now
    Claim {
        #[arg(required_unless_present = "batch")]
        repo: Option<String>,
        #[arg(required_unless_present = "batch")]
        feature: Option<String>,
        #[arg(required_unless_present_any = ["batch", "reanchor"], conflicts_with = "reanchor")]
        verdict: Option<String>,
        #[arg(long, required_unless_present = "batch")]
        author: Option<String>,
        /// carry the live has/partial claim of REPO FEATURE to the latest build: each cited block that moved is found again by
        /// its exact content hash (never by symbol name), kept only under the symbol it was cited in; a changed block is refused.
        /// Writes a new superseding claim; the old one is untouched. Takes no verdict
        #[arg(long, conflicts_with_all = ["batch", "at", "searched", "read_hits", "anchor", "expect", "at_commit", "out_of_subset"])]
        reanchor: bool,
        /// with --batch or --reanchor: decide and report every row as it would be written, and write nothing
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// each --expect is literal text, not a regex
        #[arg(long = "expect-literal", requires = "expect")]
        expect_literal: bool,
        /// JSON lines, one claim per line (fields as the flags; `at` is an array), `-` for stdin; one store open, one
        /// transaction, one envelope line out per row in, then a summary line
        #[arg(long, value_name = "JSONL|-")]
        batch: Option<String>,
        #[arg(long)]
        family: Option<String>,
        #[arg(long = "at")]
        at: Vec<String>,
        #[arg(long)]
        searched: Option<String>,
        /// with --searched on a none: the qualified name of a candidate a reader opened and rejected; repeat the flag,
        /// one name each (a name may hold a comma, a space or a newline). A value that is no candidate's name is split
        /// on commas and spaces (the older `a,b` form). A none whose top candidates are all named is recorded `observed`
        #[arg(long = "read-hits")]
        read_hits: Vec<String>,
        /// refused: a claim records the repository's head; a ref run (`build --ref`) is only for `delta`
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
        #[arg(long)]
        note: Option<String>,
        /// the upstream commit the citations were read at (7-40 hex); must agree with the head the build read
        #[arg(long = "at-commit", value_name = "SHA")]
        at_commit: Option<String>,
        /// 'path::regex': cite the one code line of path the regex matches (stored as path:N); zero or several refuse
        #[arg(long = "anchor", value_name = "PATH::REGEX")]
        anchor: Vec<String>,
        /// a symbol or regex the cited lines must match: one for every --at, or one per --at in order
        #[arg(long = "expect", value_name = "SYMBOL|REGEX")]
        expect: Vec<String>,
        /// accept a citation that is only blank, comment or docstring lines (the comment is the evidence)
        #[arg(long = "allow-comment")]
        allow_comment: bool,
        /// has/partial evidence present upstream at this path[:lines] but absent from the exported tree
        #[arg(long = "out-of-subset", value_name = "PATH[:LINES]")]
        out_of_subset: Option<String>,
        /// skip the reach walk: the has/partial claim records no reach
        #[arg(long = "no-reach")]
        no_reach: bool,
        /// the surface tag of our side's evidence: real | sample | mockup | missing (only `real` counts as `has` in a matrix)
        #[arg(long)]
        surface: Option<String>,
        /// the layer this claim speaks for: backend | web | phone (one claim per layer; each supersedes only its own layer)
        #[arg(long)]
        layer: Option<String>,
    },
    /// Latest claim per (clone, feature); --history lists every row with its supersede chain
    Claims {
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        family: Option<String>,
        #[arg(long)]
        feature: Option<String>,
        #[arg(long)]
        history: bool,
    },
    /// Record a decision (adopt|reject|park) about a clone, or one feature of it; append-only
    Decide {
        #[arg(required_unless_present = "batch")]
        repo: Option<String>,
        #[arg(required_unless_present = "batch")]
        disposition: Option<String>,
        #[arg(long, required_unless_present = "batch")]
        why: Option<String>,
        #[arg(long, required_unless_present = "batch")]
        by: Option<String>,
        /// JSON lines, one decision per line (fields as the flags), `-` for stdin; one store open, one transaction,
        /// one envelope line out per row in, then a summary line
        #[arg(long, value_name = "JSONL|-")]
        batch: Option<String>,
        #[arg(long)]
        feature: Option<String>,
        /// disambiguates --feature when its id exists in several families
        #[arg(long)]
        family: Option<String>,
        /// a verdict on a BRANCH: the ref it is about (needs --commit); kept by value, so it outlives `gc --refs` of the ref's data
        #[arg(long = "ref", value_name = "REF", conflicts_with = "feature")]
        git_ref: Option<String>,
        /// the commit of that branch the verdict is about
        #[arg(long, requires = "git_ref")]
        commit: Option<String>,
        /// store the numbers of the last `delta` computed for --commit in the decision (needs --base)
        #[arg(long, requires = "git_ref")]
        summary_from_delta: bool,
        /// with --summary-from-delta: the base that delta must have used (`delta --base`)
        #[arg(long, value_name = "REF", requires = "summary_from_delta")]
        base: Option<String>,
        /// where the branch's git bundle was written (a string: nothing reads it)
        #[arg(long, requires = "git_ref")]
        bundle: Option<String>,
    },
    /// Latest decision per scope; --history lists every row
    Decisions {
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        history: bool,
        /// only the verdicts on this branch
        #[arg(long = "ref", value_name = "REF")]
        git_ref: Option<String>,
    },
    /// Active features of a family against every clone: verdicts, prevalence, gaps and differentiators
    Matrix {
        family: String,
        /// score the family's comparators that have no stored relatedness band first
        #[arg(long)]
        relate: bool,
        /// only the rows with a cell whose latest claim has this reach: reached | unreached | unknown
        #[arg(long)]
        reach: Option<String>,
        /// each cell is this layer's claim only: backend | web | phone (default: the layerless claim, else backend, web, phone)
        #[arg(long)]
        layer: Option<String>,
    },
    /// Web against phone, per feature, for one clone (default the root): where the two front ends differ
    Parity {
        family: String,
        #[arg(long)]
        repo: Option<String>,
    },
    /// Per product surface of a registry (`id,product,kind,paths[,rubrics,items,note]`): the latest claims placed on it by their cited paths, counted by surface tag and by the verdict the surface rule gives, beside the latest scored review of each rubric it names. Reads only
    Scorecard {
        /// the surface registry CSV (surface-registry/1)
        #[arg(long)]
        registry: PathBuf,
        /// the clone (default the root)
        #[arg(long)]
        repo: Option<String>,
        /// one surface only
        #[arg(long)]
        surface: Option<String>,
        /// list each placed claim (family, feature, layer, tag, verdict, effective verdict, paths)
        #[arg(long)]
        features: bool,
        /// the folder holding `rubrics/` and `runs/` (default: <root>/reviews)
        #[arg(long)]
        reviews_root: Option<PathBuf>,
        /// feature rows and unmapped paths listed per surface (default 200, at most 2000)
        #[arg(long)]
        limit: Option<usize>,
        /// a lifecycle CSV (paths,surface,status,cap,...): status and cap per surface, and the capped verdict counts beside the uncapped ones
        #[arg(long)]
        lifecycle: Option<PathBuf>,
    },
    /// Surfaces of a clone: each screen found in code (expo-router, Next, React Router, React Navigation, SwiftUI, Compose) and in imported accessibility captures, where it exists (web, phone-ios, phone-android), actions on one phone and not the other, shared view models shown on one platform only, and screens that call no route
    Surfaces {
        #[arg(long)]
        repo: Option<String>,
        /// the directory holding `ui-a11y/` (default: --root)
        #[arg(long)]
        a11y_dir: Option<PathBuf>,
        #[arg(long)]
        product: Option<String>,
    },
    /// Import an accessibility-tree dump (Maestro hierarchy JSON, Android uiautomator XML, iOS XCUITest debugDescription) as a phone capture under `ui-a11y/`. Import only: no emulator is driven
    A11yImport {
        file: PathBuf,
        #[arg(long)]
        product: String,
        #[arg(long)]
        screen: String,
        #[arg(long, default_value = "populated")]
        state: String,
        /// ios | android (implied by uiautomator and xctest; a Maestro dump needs it)
        #[arg(long)]
        platform: Option<String>,
        /// auto | maestro | uiautomator | xctest (default auto: by the dump's first characters)
        #[arg(long)]
        format: Option<String>,
        /// the directory to hold `ui-a11y/` (default: --root)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Read and compare UI evidence files (screens, menus, journeys, runs): `ui products|screens|show|diff|matrix|system|flow|nav|nav-diff|net-diff|owners|screens-of|journey|coverage|verify`
    Ui {
        /// the directory holding `ui/` (default: --root)
        #[arg(long, global = true)]
        ui_root: Option<PathBuf>,
        /// files read at most (default 200, max 2000); a truncated answer says so in evidence.limitations
        #[arg(long, global = true, default_value_t = 200)]
        max_nodes: usize,
        /// compare runs/captures made from different inputs (probe version, registry, archetypes, fixture, env); the drift is then stated in limitations
        #[arg(long, global = true)]
        allow_input_drift: bool,
        /// the cursor of the next page (the `page.next` of a previous answer) for the listing verbs
        #[arg(long, global = true)]
        cursor: Option<String>,
        /// items per page of a listing (default 50, max 500)
        #[arg(long, global = true)]
        page_size: Option<usize>,
        /// the locale of the capture to select (default en-US)
        #[arg(long, global = true)]
        locale: Option<String>,
        /// the theme of the capture to select (default light)
        #[arg(long, global = true)]
        theme: Option<String>,
        #[command(subcommand)]
        what: UiCmd,
    },
    /// Scored reviews: record a juror's scores of items against a rubric with the evidence each cites, checked at the run's commit. The engine records and checks; it never produces a score: `reviews rubric add|rubrics|import|runs|show|gap`
    Reviews {
        /// the folder holding `rubrics/` and `runs/` (default: <root>/reviews)
        #[arg(long, global = true)]
        reviews_root: Option<PathBuf>,
        #[command(subcommand)]
        what: ReviewsCmd,
    },
    /// Taxonomy packs: add, list, show
    Family {
        #[command(subcommand)]
        what: FamilyCmd,
    },
    /// Run the golden fixtures against a provider
    Conform {
        provider: String,
        #[arg(long, default_value = "fixtures")]
        fixtures: PathBuf,
    },
}
#[derive(Subcommand)]
pub enum RubricCmd {
    /// Snapshot a rubric file (front matter and a dimension table) under `rubrics/`; a rubric is never changed in place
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
#[allow(clippy::large_enum_variant)] // a one-shot CLI parse value: the import verb carries every flag
pub enum ReviewsCmd {
    /// Add a rubric: `reviews rubric add FILE --by WHO`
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
    /// Record scores from a CSV as one run per juror, with each cited path and line checked at the run's commit. Never rewrites a recorded run
    ///
    /// Columns: an item column (`item`, or the rubric's item noun), `dimension`, `score` (a number on the rubric's scale_min..scale_max, `na` or blank), then optionally `evidence` (a `capture:FILE#selector`, `ui:`, `blob:` or path:line token in it is a citation and the cell counts as cited), `note` (the cell's prose; when absent the evidence text is the note), `refs` (`;`-separated), `sha`, `juror`, `feature`. Without a `juror` column and --juror, --by is the juror.
    Import {
        file: PathBuf,
        #[arg(long)]
        rubric: String,
        /// the registered repo the evidence is read from (with --captures: a label for the run, default `captures`)
        #[arg(long, required_unless_present = "captures")]
        repo: Option<String>,
        /// who records it (written to the action log)
        #[arg(long)]
        by: String,
        /// the commit the evidence is checked at (a `sha` column may give it instead; one commit per run)
        #[arg(long)]
        sha: Option<String>,
        /// who scored (default: --by, or the `juror` column of a row); one run per juror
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
        /// an earlier `reviews gap` answer saved as JSON: only cells new below target or scored lower fail the gate
        #[arg(long)]
        baseline: Option<PathBuf>,
    },
    /// Every run against the files and the clone: pins, rubric hashes, references at the run's commit, fix commits; aged cells are the re-score list
    Check {
        /// the ref the cited spans are compared against for aged_cells (default HEAD)
        #[arg(long)]
        against: Option<String>,
        /// the folder holding ui/ for `ui:` and `blob:` references
        #[arg(long = "ui-root")]
        ui_root: Option<PathBuf>,
    },
    /// Findings with their status in the run and their trail across rounds
    Findings {
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
        /// only findings not fixed
        #[arg(long)]
        open: bool,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Scores over time: one series per rubric, repo, item and dimension, in date and round order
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
    /// Write the recorded runs out as csv, json or md (what import reads) into a folder
    Export {
        /// csv | json | md
        format: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        rubric: Option<String>,
        #[arg(long)]
        run: Option<String>,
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
    /// Executable rules (`rule/1`): `rules selftest`, `rules eval`, `rules draft`, `rules accept`
    Rules {
        #[command(subcommand)]
        what: ReviewRulesCmd,
    },
    /// Record a decision (`decision/1`), the one way to loosen a rubric or a rule: `decision add`
    Decision {
        #[command(subcommand)]
        what: ReviewDecisionCmd,
    },
    /// The decisions on file, each with whether the gate honours it (its digest is in the action log)
    Decisions,
    /// Feedback (`feedback/1`) that becomes rules: `feedback add`, `feedback list`
    Feedback {
        #[command(subcommand)]
        what: ReviewFeedbackCmd,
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
}
#[derive(Subcommand)]
pub enum ReviewRulesCmd {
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
pub enum ReviewDecisionCmd {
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
pub enum ReviewFeedbackCmd {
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
#[derive(Subcommand)]
pub enum GovernanceCmd {
    /// Re-walk the action log: every hash, a gapless seq, the head in the store, archive flags against their manifests
    Verify,
}
#[derive(Subcommand)]
pub enum FamilyCmd {
    /// Read a pack directory (rows.md) into the store; features it no longer lists become retired
    Add {
        dir: PathBuf,
        /// add a pack whose front matter says `draft: true` (it would retire every row it does not list)
        #[arg(long)]
        accept_draft: bool,
        /// read and validate the pack and report what it would add and retire; write nothing
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// Registered families
    List,
    /// One family with its features by group
    Show { name: String },
    /// Write a draft taxonomy (rows.draft.md) from the terms the given repos share; or, with --from-claims, draft the
    /// feature ids a standard repo's scored rows name and the family lacks (rows.from-claims.draft.md); no model
    Propose {
        name: String,
        #[arg(long, value_delimiter = ',', required_unless_present = "from_claims", conflicts_with = "from_claims")]
        repos: Vec<String>,
        /// the standard repo whose scored rows (--rows) are checked against family NAME
        #[arg(long, requires = "rows")]
        from_claims: Option<String>,
        /// JSON lines in the `claim --batch` shape (`feature` required; `repo`, `title`, `group`, `verdict`, `note`,
        /// `at` used), `-` for stdin
        #[arg(long, requires = "from_claims")]
        rows: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 2)]
        min_repos: usize,
        #[arg(long, default_value_t = 60)]
        max: usize,
    },
}
#[derive(Subcommand)]
pub enum ExportWhat {
    Json {
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// RFC 4180 CSV files (LF line endings): nodes, edges, claims, decisions, one matrix per family
    Csv {
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// An Obsidian-style markdown vault, regenerated whole
    Vault {
        #[arg(long)]
        out: PathBuf,
    },
}

fn verb_of(c: &Cmd) -> &'static str {
    match c {
        Cmd::Add { .. } => "add",
        Cmd::Build { .. } => "build",
        Cmd::Delta { .. } => "delta",
        Cmd::Check { .. } => "check",
        Cmd::Backup { .. } => "backup",
        Cmd::RestoreStore { .. } => "restore-store",
        Cmd::Gc { .. } => "gc",
        Cmd::Relevance { .. } => "relevance",
        Cmd::BackfillHead { .. } => "backfill-head",
        Cmd::Archive { .. } => "archive",
        Cmd::Restore { .. } => "restore",
        Cmd::Governance { .. } => "governance-verify",
        Cmd::Export { .. } => "export",
        Cmd::Search { .. } => "search",
        Cmd::Show { .. } => "show",
        Cmd::Traverse { .. } => "traverse",
        Cmd::Impact { .. } => "impact",
        Cmd::TestsFor { .. } => "tests-for",
        Cmd::EntryPoints { .. } => "entry-points",
        Cmd::DeadCode { .. } => "dead-code",
        Cmd::Health { .. } => "health",
        Cmd::Doctor { .. } => "doctor",
        Cmd::Setup { .. } => "setup",
        Cmd::Catalog { .. } => "catalog",
        Cmd::Repos { .. } => "repos",
        Cmd::Mcp => "mcp",
        Cmd::Communities { .. } => "communities",
        Cmd::Conform { .. } => "conform",
        Cmd::Family { .. } => "family",
        Cmd::Map { .. } => "map",
        Cmd::AbsentCheck { .. } => "absent-check",
        Cmd::Relate { .. } => "relate",
        Cmd::Claim { .. } => "claim",
        Cmd::Claims { .. } => "claims",
        Cmd::Decide { .. } => "decide",
        Cmd::Decisions { .. } => "decisions",
        Cmd::Matrix { .. } => "matrix",
        Cmd::Parity { .. } => "parity",
        Cmd::Surfaces { .. } => "surfaces",
        Cmd::Scorecard { .. } => "scorecard",
        Cmd::A11yImport { .. } => "a11y-import",
        Cmd::Reviews { what, .. } => match what {
            ReviewsCmd::Rubric { what: RubricCmd::Add { .. } } => "reviews-rubric-add",
            ReviewsCmd::Rubrics => "reviews-rubrics",
            ReviewsCmd::Import { .. } => "reviews-import",
            ReviewsCmd::Runs { .. } => "reviews-runs",
            ReviewsCmd::Show { .. } => "reviews-show",
            ReviewsCmd::Gap { .. } => "reviews-gap",
            ReviewsCmd::Check { .. } => "reviews-check",
            ReviewsCmd::Findings { .. } => "reviews-findings",
            ReviewsCmd::Trend { .. } => "reviews-trend",
            ReviewsCmd::Export { .. } => "reviews-export",
            ReviewsCmd::Next { .. } => "reviews-next",
            ReviewsCmd::Gate { .. } => "reviews-gate",
            ReviewsCmd::Index { .. } => "reviews-index",
            ReviewsCmd::Rules { what: ReviewRulesCmd::Selftest { .. } } => "reviews-rules-selftest",
            ReviewsCmd::Rules { what: ReviewRulesCmd::Eval { .. } } => "reviews-rules-eval",
            ReviewsCmd::Rules { what: ReviewRulesCmd::Draft { .. } } => "reviews-rules-draft",
            ReviewsCmd::Rules { what: ReviewRulesCmd::Accept { .. } } => "reviews-rules-accept",
            ReviewsCmd::Decision { .. } => "reviews-decision-add",
            ReviewsCmd::Decisions => "reviews-decisions",
            ReviewsCmd::Feedback { what: ReviewFeedbackCmd::Add { .. } } => "reviews-feedback-add",
            ReviewsCmd::Feedback { what: ReviewFeedbackCmd::List { .. } } => "reviews-feedback-list",
            ReviewsCmd::PrivacyCheck { .. } => "reviews-privacy-check",
        },
        Cmd::Ui { what, .. } => match what {
            UiCmd::Products => "ui-products",
            UiCmd::Screens { .. } => "ui-screens",
            UiCmd::Show { .. } => "ui-show",
            UiCmd::Diff { .. } => "ui-diff",
            UiCmd::Matrix { .. } => "ui-matrix",
            UiCmd::System { .. } => "ui-system",
            UiCmd::Flow { .. } => "ui-flow",
            UiCmd::Nav { .. } => "ui-nav",
            UiCmd::NavDiff { .. } => "ui-nav-diff",
            UiCmd::NetDiff { .. } => "ui-net-diff",
            UiCmd::Owners { .. } => "ui-owners",
            UiCmd::ScreensOf { .. } => "ui-screens-of",
            UiCmd::Graph { .. } => "ui-graph",
            UiCmd::Path { .. } => "ui-path",
            UiCmd::GraphDiff { .. } => "ui-graph-diff",
            UiCmd::Structure { .. } => "ui-structure",
            UiCmd::FromDesign { .. } => "ui-from-design",
            UiCmd::StructureDiff { .. } => "ui-structure-diff",
            UiCmd::ColourVision { .. } => "ui-colour-vision",
            UiCmd::FlowMap { .. } => "ui-flow-map",
            UiCmd::Journey { .. } => "ui-journey",
            UiCmd::Coverage { .. } => "ui-coverage",
            UiCmd::Verify { .. } => "ui-verify",
            UiCmd::Limits => "ui-limits",
        },
    }
}

/// The scoregraph verbs `comparegraph` answers under their own name (none of them is a comparegraph verb).
pub const SCORE_VERBS: [&str; 10] = ["checks", "evidence", "status", "overview", "diff", "gaps", "history", "facts", "compare", "snapshot"];

/// `comparegraph score ARGS...` and `comparegraph scoregraph ARGS...` are `scoregraph ARGS...`: the same scoring command line, in process, so a
/// machine with only this binary installed scores a round (`comparegraph score score FILE --captures DIR ...`). Anything else is not an alias.
pub fn score_alias(args: &[std::ffi::OsString]) -> Option<Vec<std::ffi::OsString>> {
    // comparegraph's own global flags may come first; `--root` is shared with scoregraph and travels, the rest is dropped
    let (mut i, mut kept) = (1, vec![]);
    while let Some(a) = args.get(i).and_then(|a| a.to_str()).filter(|a| a.starts_with("--")) {
        let takes_value = !a.contains('=') && !matches!(a, "--pretty" | "--allow-unverified");
        if a == "--root" || a.starts_with("--root=") {
            kept.extend(args[i..(i + 1 + usize::from(takes_value)).min(args.len())].iter().cloned());
        }
        i += 1 + usize::from(takes_value);
    }
    match args.get(i).and_then(|a| a.to_str()) {
        Some("score" | "scoregraph") => Some(std::iter::once("scoregraph".into()).chain(kept).chain(args[i + 1..].iter().cloned()).collect()),
        // the check-run and query verbs (CG2) are scoregraph's too, under their own names: `comparegraph checks run SPEC`, `comparegraph status`
        Some(v) if SCORE_VERBS.contains(&v) => Some(std::iter::once("scoregraph".into()).chain(kept).chain(args[i..].iter().cloned()).collect()),
        _ => None,
    }
}

pub fn run() -> i32 {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some(rest) = score_alias(&args) {
        use std::io::Write;
        let o = scoregraph::run_args(rest);
        let _ = std::io::stdout().lock().write_all(o.stdout.as_bytes());
        let _ = std::io::stderr().lock().write_all(o.stderr.as_bytes());
        return o.code;
    }
    crate::application::register_engine();
    let cli = Cli::parse();
    if cli.allow_unverified {
        std::env::set_var("COMPAREGRAPH_ALLOW_UNVERIFIED", "1");
    }
    if !cli.root_map.is_empty() {
        std::env::set_var("COMPAREGRAPH_ROOT_MAP", cli.root_map.join(";"));
    }
    // `--wait` past the maximum is refused; a malformed COMPAREGRAPH_WAIT is refused, a huge one is clamped with a note
    let max = crate::store::MAX_WAIT_SECS;
    let wait_err = match cli.wait {
        Some(w) if w > max => Some(format!("--wait {w} is above the maximum of {max} s")),
        Some(w) => {
            std::env::set_var("COMPAREGRAPH_WAIT", w.to_string());
            None
        }
        None => match crate::store::wait_env() {
            Err(e) => Some(e),
            Ok(Some(w)) if w > max => {
                eprintln!("comparegraph: COMPAREGRAPH_WAIT={w} is above the maximum; waiting {max} s");
                None
            }
            Ok(_) => None,
        },
    };
    if let Some(msg) = wait_err {
        let e = AppError::InvalidArguments(msg);
        eprintln!("comparegraph: {e}");
        print_line(&serde_json::from_str(&Envelope::err(verb_of(&cli.cmd), &e).to_json()).unwrap(), cli.pretty);
        return 1;
    }
    // the store's holder note names this verb when another writer times out on the lock
    std::env::set_var("COMPAREGRAPH_VERB", verb_of(&cli.cmd));
    if matches!(cli.cmd, Cmd::Mcp) {
        crate::adapters::mcp::serve(&cli.root, std::io::stdin().lock(), std::io::stdout().lock());
        return 0;
    }
    if let Cmd::Catalog { check: false, .. } = cli.cmd {
        emit(&crate::application::catalog::render(crate::adapters::mcp::tools()), false);
        return 0;
    }
    if let Cmd::Claim { batch: Some(b), .. } | Cmd::Decide { batch: Some(b), .. } = &cli.cmd {
        return run_batch_cli(&cli, b);
    }
    if let Cmd::Doctor { bin, brief: true } = &cli.cmd {
        emit(&doctor_brief(&cli.root, bin.as_deref()), false);
        return 0;
    }
    if let Cmd::Reviews { reviews_root, what: ReviewsCmd::Index { rubric, limit, markdown: true } } = &cli.cmd {
        if let Ok(v) = comparegraph_score::improve::index(&cli.root, reviews_root.as_deref(), rubric.as_deref(), *limit) {
            emit(&comparegraph_score::improve::index_markdown(&v), false);
            return 0;
        }
    }
    let env = envelope_for(&cli);
    if cli.pretty {
        let v: serde_json::Value = serde_json::from_str(&env.to_json()).unwrap();
        emit(&serde_json::to_string_pretty(&v).unwrap(), true);
    } else {
        emit(&env.to_json(), true);
    }
    if !env.ok {
        return 1;
    }
    // the scoring gates exit with the code their answer names (comparegraph-score decides it for both binaries)
    match &cli.cmd {
        Cmd::Reviews { what: ReviewsCmd::Gate { advisory: true, .. }, .. } => 0,
        Cmd::Reviews { what: ReviewsCmd::Gate { .. } | ReviewsCmd::Rules { .. } | ReviewsCmd::PrivacyCheck { .. }, .. } => comparegraph_score::improve::exit_code(&env.data),
        _ => 0,
    }
}

/// Check-run evidence for `doctor`: the built-in driver (always) and REA, optional, with the version found and the one tested.
fn evidence_providers() -> serde_json::Value {
    serde_json::json!([
        { "name": "built-in", "driver": "tools/checks/measure.mjs", "status": "default (frozen: bug fixes only)" },
        { "name": "rea", "import": "checks import-rea BUNDLE --item I --by W", "detected": comparegraph_score::rea::detect() },
    ])
}

/// `doctor --brief`: empty without a store; otherwise the repo count and the server registration of each detected client.
fn doctor_brief(root: &std::path::Path, bin: Option<&str>) -> String {
    // a zero-byte file is no store: opening it would migrate it into one
    if std::fs::metadata(root.join(".comparegraph").join("comparegraph.db")).map_or(true, |m| !m.is_file() || m.len() == 0) {
        return String::new();
    }
    let Ok(store) = Store::open_existing(root) else { return String::new() };
    let Ok(repos) = store.repos() else { return String::new() };
    let ctx = setup::Ctx::from_env(root, bin);
    let found = setup::detected_states(&ctx);
    let off: Vec<_> = found.iter().filter(|(_, s)| !matches!(s, setup::State::Aligned | setup::State::Plugin)).collect();
    let server = if found.is_empty() {
        "no agent client detected".to_string()
    } else if off.is_empty() {
        let names: Vec<_> = found.iter().map(|(c, _)| c.name()).collect();
        format!("server aligned for {}", names.join(", "))
    } else {
        let all: Vec<_> = found.iter().map(|(c, s)| format!("{} {}", c.name(), s.name())).collect();
        format!("server: {}", all.join(", "))
    };
    let mut out = format!("CompareGraph: {} repos, store {}; {server}\n", repos.len(), store.path().display());
    if !off.is_empty() {
        let list: Vec<_> = off.iter().map(|(c, s)| format!("{} {}", c.name(), s.name())).collect();
        // `--apply` alone only adds what is missing; a stale or conflicting entry needs `--force`
        let force = if off.iter().all(|(_, s)| *s == setup::State::Missing) { "" } else { " --force" };
        out.push_str(&format!("Run `comparegraph setup --apply{force}` (state: {}).\n", list.join(", ")));
    }
    out
}

/// Write to stdout; a closed reader (`comparegraph claims | head -1`) ends the process quietly with 0, as a Unix filter does,
/// where `println!` would panic on the broken pipe.
fn emit(s: &str, newline: bool) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let r = out.write_all(s.as_bytes()).and_then(|_| if newline { out.write_all(b"\n") } else { Ok(()) }).and_then(|_| out.flush());
    if let Err(e) = r {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("comparegraph: writing output: {e}");
        std::process::exit(1);
    }
}

fn print_line(v: &serde_json::Value, pretty: bool) {
    if pretty {
        emit(&serde_json::to_string_pretty(v).unwrap(), true);
    } else {
        emit(&v.to_string(), true);
    }
}

/// `claim --batch` / `decide --batch`: one envelope per input row in input order (with its `line`), printed as each
/// row is decided, then a summary envelope `{rows, ok, skipped, failed, committed}`; an error envelope as the last line means the
/// transaction did not commit and no row landed. Exit 0 only when every row is ok.
fn run_batch_cli(cli: &Cli, path: &str) -> i32 {
    use std::io::BufRead;
    let verb = verb_of(&cli.cmd);
    let stray = match &cli.cmd {
        Cmd::Claim { repo, feature, verdict, author, family, at, searched, read_hits, note, at_commit, anchor, expect, allow_comment, out_of_subset, no_reach, expect_literal, surface, layer, .. } => {
            !(repo.is_none() && feature.is_none() && verdict.is_none() && author.is_none()
                && family.is_none() && at.is_empty() && searched.is_none() && read_hits.is_empty() && note.is_none())
                || at_commit.is_some() || !anchor.is_empty() || !expect.is_empty() || *allow_comment || out_of_subset.is_some() || *no_reach || *expect_literal || surface.is_some() || layer.is_some()
        }
        Cmd::Decide { repo, disposition, why, by, feature, family, git_ref, commit, bundle, summary_from_delta, base, .. } => {
            !(repo.is_none() && disposition.is_none() && why.is_none() && by.is_none()
                && feature.is_none() && family.is_none() && git_ref.is_none() && commit.is_none() && bundle.is_none() && !*summary_from_delta
                && base.is_none())
        }
        _ => false,
    };
    let fail = |e: AppError| -> i32 {
        eprintln!("comparegraph: {e}");
        print_line(&serde_json::from_str(&Envelope::err(verb, &e).to_json()).unwrap(), cli.pretty);
        1
    };
    if stray {
        return fail(AppError::InvalidArguments(
            "--batch takes its rows from the input; do not also pass positionals or row flags".into(),
        ));
    }
    let reader: Box<dyn BufRead> = if path == "-" {
        Box::new(std::io::BufReader::new(std::io::stdin().lock()))
    } else {
        match std::fs::File::open(path) {
            Ok(f) => Box::new(std::io::BufReader::new(f)),
            Err(e) => return fail(AppError::Io(PathBuf::from(path), e)),
        }
    };
    let pretty = cli.pretty;
    let dry_run = matches!(&cli.cmd, Cmd::Claim { dry_run: true, .. });
    let print_row = |line: usize, res: Result<serde_json::Value, BatchErr>, conf: &'static str| {
        let env = match res {
            Ok(mut v) => {
                // as `envelope_for` does for a single claim: the row's qualifiers go to evidence.limitations
                let lims: Vec<crate::domain::Limitation> = v
                    .as_object_mut()
                    .and_then(|o| o.remove("limitation_items"))
                    .and_then(|x| serde_json::from_value(x).ok())
                    .unwrap_or_default();
                Envelope::ok(verb, v, conf, lims, None)
            }
            Err((code, msg, data)) => {
                if msg.starts_with("line ") {
                    eprintln!("comparegraph: {msg}");
                } else {
                    eprintln!("comparegraph: line {line}: {msg}");
                }
                let mut e = Envelope::err(verb, &AppError::InvalidArguments(msg));
                if let Some(b) = e.error.as_mut() {
                    b.code = code;
                    b.data = data;
                }
                e
            }
        };
        let mut v: serde_json::Value = serde_json::from_str(&env.to_json()).unwrap();
        v["line"] = serde_json::json!(line);
        print_line(&v, pretty);
    };
    let summary = match &cli.cmd {
        Cmd::Claim { dry_run, .. } => crate::application::claim::claim_batch_dry(&cli.root, reader, true, *dry_run, |r| {
            let conf = match r.data.as_ref().map(|d| d.confidence.as_str()) {
                Some("observed") => "observed",
                Some("derived") => "derived",
                Some("inferred") => "inferred",
                _ => "unknown",
            };
            print_row(r.line, batch_value(r.data, r.error), conf)
        }),
        _ => if dry_run {
            return fail(AppError::InvalidArguments("--dry-run applies to claim --batch".into()));
        } else { crate::application::decide::decide_batch(&cli.root, reader, |r| {
            print_row(r.line, batch_value(r.data, r.error), "observed")
        }) },
    };
    // the last line is the summary: rows are durable only when it says committed
    let sum = match summary {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    let mut body = serde_json::json!({ "rows": sum.rows, "ok": sum.ok, "skipped": sum.skipped, "failed": sum.failed, "committed": !dry_run });
    if dry_run {
        body["dry_run"] = serde_json::json!(true);
    }
    let mut summary = Envelope::ok(
        verb,
        body,
        "observed",
        vec![],
        None,
    );
    summary.ok = sum.failed == 0;
    print_line(&serde_json::from_str(&summary.to_json()).unwrap(), cli.pretty);
    if sum.failed == 0 {
        0
    } else {
        1
    }
}

/// A failed batch row: code, message, structured detail (`error.data`).
type BatchErr = (&'static str, String, Option<serde_json::Value>);

fn batch_value<T: serde::Serialize>(
    data: Option<T>,
    error: Option<crate::application::claim::BatchError>,
) -> Result<serde_json::Value, BatchErr> {
    match (data, error) {
        (Some(d), _) => Ok(serde_json::to_value(d).unwrap()),
        (None, Some(e)) => Err((e.code, e.message, e.data)),
        (None, None) => Err(("internal", "row has neither data nor error".into(), None)),
    }
}

/// Run one verb and wrap the outcome in the envelope; shared by the CLI and the MCP adapter.
pub fn envelope_for(cli: &Cli) -> Envelope {
    let verb = verb_of(&cli.cmd);
    match dispatch(cli) {
        Ok(v) => {
            let conf = if matches!(
                cli.cmd,
                Cmd::Check { .. } | Cmd::Claims { .. } | Cmd::Matrix { .. } | Cmd::Parity { .. } | Cmd::Surfaces { .. } | Cmd::Governance { .. } | Cmd::Delta { .. } | Cmd::Health { .. }
                    | Cmd::Ui { what: UiCmd::ColourVision { .. } | UiCmd::Diff { .. } | UiCmd::Matrix { .. } | UiCmd::NavDiff { .. } | UiCmd::NetDiff { .. } | UiCmd::GraphDiff { .. } | UiCmd::Verify { .. } | UiCmd::StructureDiff { .. }, .. }
            ) {
                "derived"
            } else if matches!(cli.cmd, Cmd::Scorecard { .. }) || matches!(cli.cmd, Cmd::Reviews { what: ReviewsCmd::Import { .. } | ReviewsCmd::Runs { .. } | ReviewsCmd::Show { .. } | ReviewsCmd::Gap { .. } | ReviewsCmd::Check { .. } | ReviewsCmd::Findings { .. } | ReviewsCmd::Trend { .. } | ReviewsCmd::Next { .. } | ReviewsCmd::Gate { .. } | ReviewsCmd::Index { .. }, .. }) {
                "inferred"
            } else if matches!(cli.cmd, Cmd::Claim { .. }) {
                match v["confidence"].as_str() {
                    Some("observed") => "observed",
                    Some("derived") => "derived",
                    Some("inferred") => "inferred",
                    _ => "unknown",
                }
            } else if let Some(c) = v["evidence_confidence"].as_str() {
                match c {
                    "derived" => "derived",
                    "inferred" => "inferred",
                    "unknown" => "unknown",
                    _ => "observed",
                }
            } else if matches!(cli.cmd, Cmd::Show { .. }) {
                if v["stale"] == serde_json::Value::Bool(true) {
                    "unknown"
                } else {
                    "observed"
                }
            } else {
                "observed"
            };
            let mut v = v;
            if let Some(o) = v.as_object_mut() {
                o.remove("evidence_confidence");
            }
            let lims: Vec<crate::domain::Limitation> = v
                .as_object_mut()
                .and_then(|o| o.remove("limitation_items"))
                .and_then(|x| serde_json::from_value(x).ok())
                .unwrap_or_default();
            let page = v
                .as_object_mut()
                .and_then(|o| o.remove("page"))
                .and_then(|x| serde_json::from_value::<crate::adapters::envelope::Page>(x).ok());
            Envelope::ok(verb, v, conf, lims, page)
        }
        Err((e, data)) => {
            eprintln!("comparegraph: {e}");
            let mut env = Envelope::err(verb, &e);
            if matches!(cli.cmd, Cmd::Catalog { .. }) && matches!(e, AppError::CheckFailed(_)) {
                if let Some(b) = env.error.as_mut() {
                    b.code = "catalog_stale";
                    b.hint = Some("run `comparegraph catalog > docs/catalog.json`".into());
                    b.recovery = Some(crate::application::catalog::recovery("catalog_stale"));
                }
            }
            if let Some(d) = data {
                env.data = d;
            }
            env
        }
    }
}

fn progress_on(flag: bool) -> bool {
    flag || std::env::var_os("COMPAREGRAPH_PROGRESS").is_some_and(|v| v != "0" && !v.is_empty())
}

type Failure = (AppError, Option<serde_json::Value>);

/// The `--ref` the verb was given: `build` names the tree to read, the graph read verbs name the run to answer from.
fn cmd_ref(c: &Cmd) -> Option<&str> {
    match c {
        Cmd::Build { git_ref, .. }
        | Cmd::Show { git_ref, .. }
        | Cmd::Traverse { git_ref, .. }
        | Cmd::Impact { git_ref, .. }
        | Cmd::TestsFor { git_ref, .. }
        | Cmd::EntryPoints { git_ref, .. }
        | Cmd::DeadCode { git_ref, .. }
        | Cmd::Communities { git_ref, .. }
        | Cmd::Map { git_ref, .. }
        | Cmd::AbsentCheck { git_ref, .. } => git_ref.as_deref(),
        _ => None,
    }
}

fn dispatch(cli: &Cli) -> Result<serde_json::Value, Failure> {
    if let Cmd::Claim { git_ref: Some(r), .. } = &cli.cmd {
        return Err((crate::application::refgc::claim_on_ref_refused(r), None));
    }
    // `build --ref` names the tree to read; every other verb names the run to answer from
    let pin = if matches!(cli.cmd, Cmd::Build { .. }) { None } else { cmd_ref(&cli.cmd).or(cli.git_ref.as_deref()) };
    let mut out = crate::store::with_run_ref(pin, || dispatch_inner(cli).map_err(|e| (e, None)).and_then(|r| r));
    // a query answered from a ref's run says so when that ref has moved or is gone
    if let (Ok(v), Some(r), Some(repo)) = (out.as_mut(), pin, cmd_repo(&cli.cmd)) {
        if let Ok(store) = Store::open_existing(&cli.root) {
            if let Some(l) = crate::application::refgc::stale_limitation(&store, repo, r) {
                if let Some(o) = v.as_object_mut() {
                    if let Some(a) = o.entry("limitation_items").or_insert_with(|| serde_json::json!([])).as_array_mut() {
                        a.push(l);
                    }
                }
            }
        }
    }
    out
}

fn cmd_repo(c: &Cmd) -> Option<&str> {
    match c {
        Cmd::Show { repo, .. }
        | Cmd::Traverse { repo, .. }
        | Cmd::Impact { repo, .. }
        | Cmd::TestsFor { repo, .. }
        | Cmd::EntryPoints { repo, .. }
        | Cmd::DeadCode { repo, .. }
        | Cmd::Communities { repo, .. }
        | Cmd::Map { repo, .. }
        | Cmd::AbsentCheck { repo, .. } => Some(repo),
        _ => None,
    }
}

fn dispatch_inner(cli: &Cli) -> Result<Result<serde_json::Value, Failure>, AppError> {
    Ok(Ok(match &cli.cmd {
        Cmd::Add {
            path,
            name,
            as_root,
            replace,
            licence,
            lane,
            licence_from,
            source_commit,
            moved_to,
            include,
            exclude,
        } => {
            use crate::application::add::{add_repo_with, amend_repo, replace_repo_with, LicenceOverride};
            let over = LicenceOverride {
                licence: licence.clone(),
                lane: lane.clone(),
                licence_from: licence_from.clone(),
                source_commit: source_commit.clone(),
                moved_to: moved_to.clone(),
                include: include.clone(),
                exclude: exclude.clone(),
            };
            let Some(path) = path else {
                let Some(name) = name else {
                    return Err(AppError::InvalidArguments("add needs a path, or --name of a registered repo to amend".into()));
                };
                if *replace || *as_root {
                    return Err(AppError::InvalidArguments("--replace and --as-root need a path".into()));
                }
                return Ok(Ok(serde_json::to_value(amend_repo(&cli.root, name, &over)?).unwrap()));
            };
            if *replace {
                serde_json::to_value(replace_repo_with(&cli.root, path, name.as_deref().unwrap_or_default(), *as_root, &over)?).unwrap()
            } else {
                serde_json::to_value(add_repo_with(&cli.root, path, name.as_deref(), *as_root, &over)?).unwrap()
            }
        }
        Cmd::Build {
            repo,
            provider,
            providers,
            max_file_bytes,
            max_files,
            full,
            progress,
            include,
            exclude,
            ..
        } if !providers.is_empty() => {
            if cmd_ref(&cli.cmd).is_some() {
                return Err(AppError::InvalidArguments("--ref reads one provider's run; drop --providers".into()));
            }
            let rep = crate::application::build::build_many(
                &cli.root,
                repo,
                providers,
                &BuildOptions {
                    max_file_bytes: *max_file_bytes,
                    max_files: *max_files,
                    full: *full,
                    progress: progress_on(*progress),
                    include: include.clone(),
                    exclude: exclude.clone(),
                    git_ref: cmd_ref(&cli.cmd).map(String::from),
                    ..BuildOptions::default()
                },
            )?;
            eprint!("{}", crate::application::agreement::table(&rep.agreement));
            serde_json::to_value(rep).unwrap()
        }
        Cmd::Build {
            repo,
            provider,
            max_file_bytes,
            max_files,
            full,
            progress,
            include,
            exclude,
            ..
        } => serde_json::to_value(build_repo(
            &cli.root,
            repo,
            provider,
            &BuildOptions {
                max_file_bytes: *max_file_bytes,
                max_files: *max_files,
                full: *full,
                progress: progress_on(*progress),
                include: include.clone(),
                exclude: exclude.clone(),
                git_ref: cmd_ref(&cli.cmd).map(String::from),
                ..BuildOptions::default()
            },
        )?)
        .unwrap(),
        Cmd::Delta { repo, base, head, family, max_nodes, whole_tree, build_missing, refresh } => crate::application::delta::delta(
            &cli.root,
            repo,
            &crate::application::delta::DeltaOpts { base, head, family: family.as_deref(), max_nodes: *max_nodes, whole_tree: *whole_tree, build_missing: *build_missing, refresh: *refresh },
        )?,
        Cmd::Check { mark, recompute, deep, by } => {
            let r = crate::application::check::check_with(
                &cli.root,
                &crate::application::check::CheckOptions { mark: *mark, recompute: *recompute, deep: *deep, by: by.clone() },
            )?;
            let v = serde_json::to_value(&r).unwrap();
            if !r.ok() {
                let e = if r.only_unavailable() {
                    AppError::structured(
                        "clone_unavailable",
                        format!("{} clone(s) could not be read as their runs read them; nothing was written for them", r.clone_unavailable.len()),
                        Some("`commit_unavailable`: the cited commit is not in the clone (a shallow or pruned clone): `git fetch --unshallow`, or fetch that commit; `missing`/`head_moved`: put the clone back (data.clone_unavailable), or `archive` the repo".into()),
                        None,
                    )
                } else {
                    AppError::CheckFailed(format!("{} problem(s)", r.problems.len()))
                };
                return Ok(Err((e, Some(v))));
            }
            v
        }
        Cmd::Backup { out, claims_only, keep, by } => {
            let kind = if *claims_only { crate::application::backup::Kind::ClaimsOnly } else { crate::application::backup::Kind::Full };
            crate::application::backup::backup(&cli.root, out.as_deref(), kind, *keep, by)?
        }
        Cmd::RestoreStore { backup, apply, by } => {
            crate::application::backup::restore_store(&cli.root, backup, *apply, by.as_deref().unwrap_or(""))?
        }
        Cmd::Gc { parse_cache, refs, keep, older_than_days, stale_runs: _, keep_versions, all_cache, older_than_hours, policy, apply, by } => {
            let by = by.as_deref().unwrap_or("");
            if *refs {
                crate::application::refgc::gc_refs(&cli.root, *keep, *older_than_days, *apply, by)?
            } else if *parse_cache {
                let policy_keep = crate::application::relevance::load_policy(&cli.root, policy.as_deref())?
                    .and_then(|p| p.policy.retention.map(|r| r.parse_cache_versions));
                crate::application::retain::gc_parse_cache(
                    &cli.root,
                    &crate::application::retain::CacheOpts { keep_versions: *keep_versions, all: *all_cache, apply: *apply, by, policy_keep },
                )?
            } else {
                crate::application::retain::gc_stale_runs(&cli.root, *older_than_hours, *apply, by)?
            }
        }
        Cmd::Relevance { policy, family, explain, class, as_of, limit, cursor } => crate::application::relevance::relevance(
            &cli.root,
            &crate::application::relevance::Opts {
                policy: policy.as_deref(),
                family: family.as_deref(),
                explain: explain.as_deref(),
                class: class.as_deref(),
                as_of: as_of.as_deref(),
                limit: *limit,
                cursor: cursor.as_deref(),
            },
        )?,
        Cmd::BackfillHead { repo, apply, by } => crate::application::backfill::backfill_head(&cli.root, repo.as_deref(), *apply, by.as_deref().unwrap_or(""))?,
        Cmd::Archive { repo, why, by, policy, apply, force_with_reason } => crate::application::archive::archive(
            &cli.root,
            repo,
            &crate::application::archive::ArchiveOpts { why, by, policy: policy.as_deref(), apply: *apply, force_with_reason: force_with_reason.as_deref() },
        )?,
        Cmd::Restore { target, by, path, rebuild, apply } => crate::application::archive::restore(
            &cli.root,
            target,
            &crate::application::archive::RestoreOpts { by, path: path.as_deref(), rebuild: *rebuild, apply: *apply },
        )?,
        Cmd::Governance { what: GovernanceCmd::Verify } => {
            let r = crate::application::governance::verify(&cli.root)?;
            let v = serde_json::to_value(&r).unwrap();
            if !r.ok() {
                let at = r.broken_at.as_ref().map(|b| format!(" at line {}", b.line)).unwrap_or_default();
                return Ok(Err((AppError::CheckFailed(format!("the action log does not verify{at}: {}", r.problems.join("; "))), Some(v))));
            }
            v
        }
        Cmd::Export {
            what: ExportWhat::Json { repo, out },
        } => {
            let v = export_json(&cli.root, repo.as_deref())?;
            if let Some(p) = out {
                std::fs::write(p, serde_json::to_string_pretty(&v).unwrap())
                    .map_err(|e| AppError::Io(p.clone(), e))?;
                serde_json::json!({ "written": p, "repos": v["repos"].as_array().map(|a| a.len()).unwrap_or(0) })
            } else {
                v
            }
        }
        Cmd::Export {
            what: ExportWhat::Csv { repo, out },
        } => export_csv(&cli.root, repo.as_deref(), out)?,
        Cmd::Export {
            what: ExportWhat::Vault { out },
        } => {
            let r = crate::application::vault::export_vault(&cli.root, out)?;
            serde_json::json!({ "written": out, "repos": r.repos, "files": r.files, "communities": r.communities, "symbols": r.symbols })
        }
        Cmd::Search {
            query,
            repo,
            kind,
            limit,
            cursor,
        } => {
            let kind = match kind {
                Some(k) => Some(
                    crate::domain::NodeKind::parse(k)
                        .ok_or_else(|| AppError::Empty(format!("unknown kind {k}")))?,
                ),
                None => None,
            };
            let offset = match cursor {
                Some(c) => c
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidArguments(format!("bad cursor {c}")))?,
                None => 0,
            };
            let p = search(
                &cli.root,
                &SearchQuery {
                    text: query.clone(),
                    repo: repo.clone(),
                    kind,
                    limit: (*limit).clamp(1, 500),
                    offset,
                },
            )?;
            serde_json::json!({ "items": p.items, "page": { "next": p.next, "total": p.total } })
        }
        Cmd::Show {
            repo,
            qualified_name,
            detail,
            max_callers,
            ..
        } => {
            let full = match detail.as_deref() {
                None | Some("compact") => false,
                Some("full") => true,
                Some(d) => {
                    return Err(AppError::Empty(format!(
                        "unknown detail {d} (compact|full)"
                    )))
                }
            };
            serde_json::to_value(crate::application::show::show_with(&cli.root, repo, qualified_name, full, *max_callers)?).unwrap()
        }
        Cmd::Traverse {
            repo,
            qualified_name,
            direction,
            depth,
            max_nodes,
            kinds,
            min_confidence,
            limit,
            cursor,
            ..
        } => g::traverse(
            &cli.root,
            repo,
            &g::TraverseOpts {
                qualified_name,
                direction: g::Direction::parse(direction)?,
                depth: *depth,
                max_nodes: *max_nodes,
                kinds: g::parse_kinds(kinds)?,
                min_conf: *min_confidence,
                limit: *limit,
                cursor: cursor.as_deref(),
            },
        )?,
        Cmd::Impact {
            repo,
            qualified_name,
            file,
            depth,
            max_nodes,
            min_confidence,
            limit,
            cursor,
            ..
        } => g::impact(
            &cli.root,
            repo,
            &g::ImpactOpts {
                qualified_name: qualified_name.as_deref(),
                files: file,
                depth: *depth,
                max_nodes: *max_nodes,
                min_conf: *min_confidence,
                limit: *limit,
                cursor: cursor.as_deref(),
            },
        )?,
        Cmd::TestsFor {
            repo,
            qualified_name,
            max_nodes,
            min_confidence,
            limit,
            cursor,
            ..
        } => g::tests_for(&cli.root, repo, qualified_name, *max_nodes, *min_confidence, *limit, cursor.as_deref())?,
        Cmd::EntryPoints {
            repo,
            limit,
            cursor,
            min_confidence,
            ..
        } => g::entry_points(&cli.root, repo, *limit, cursor.as_deref(), *min_confidence)?,
        Cmd::DeadCode {
            repo,
            limit,
            cursor,
            min_confidence,
            ..
        } => g::dead_code(&cli.root, repo, *limit, cursor.as_deref(), *min_confidence)?,
        Cmd::Health { repo, limit, top, baseline, check, ratchet_dead_code } => {
            let o = crate::application::health::health(
                &cli.root,
                repo,
                &crate::application::health::Options {
                    limit: top.unwrap_or(*limit),
                    disable: vec![],
                    baseline: baseline.clone(),
                    check: check.clone(),
                    ratchet_dead_code: *ratchet_dead_code,
                },
            )?;
            if let Some(m) = o.failed {
                return Ok(Err((AppError::CheckFailed(m), Some(o.data))));
            }
            o.data
        }
        Cmd::Map {
            repo,
            family,
            feature,
            limit,
            ..
        } => serde_json::to_value(crate::application::map::map(
            &cli.root,
            repo,
            family,
            feature.as_deref(),
            (*limit).clamp(1, 50),
        )?)
        .unwrap(),
        Cmd::Relate {
            repo,
            family,
            stored,
        } => {
            let items = if *stored {
                crate::application::map::latest_relatedness(
                    &cli.root,
                    repo.as_deref(),
                    family.as_deref(),
                )?
            } else {
                crate::application::map::relate(&cli.root, repo.as_deref(), family.as_deref())?
            };
            let total = items.len();
            serde_json::json!({ "items": items, "page": { "next": null, "total": total } })
        }
        Cmd::AbsentCheck {
            repo,
            family,
            feature,
            searched,
            include_non_code,
            ..
        } => serde_json::to_value(crate::application::absent::absent_check(
            &cli.root, repo, family, feature, searched.as_deref(), *include_non_code,
        )?)
        .unwrap(),
        Cmd::Claim {
            repo,
            feature,
            verdict,
            author,
            family,
            at,
            searched,
            read_hits,
            note,
            git_ref: _,
            batch: _,
            at_commit,
            anchor,
            expect,
            allow_comment,
            out_of_subset,
            no_reach,
            expect_literal,
            reanchor,
            dry_run,
            surface: _,
            layer: _,
        } if *reanchor => {
            let _ = (verdict, at, searched, read_hits, note, at_commit, anchor, expect, allow_comment, out_of_subset, expect_literal);
            serde_json::to_value(crate::application::claim::reanchor(
                &cli.root,
                repo.as_deref().unwrap_or_default(),
                feature.as_deref().unwrap_or_default(),
                family.as_deref(),
                author.as_deref().unwrap_or_default(),
                *no_reach,
                *dry_run,
            )?)
            .unwrap()
        }
        Cmd::Claim {
            repo,
            feature,
            verdict,
            author,
            family,
            at,
            searched,
            read_hits,
            note,
            git_ref: _,
            batch: _,
            at_commit,
            anchor,
            expect,
            allow_comment,
            out_of_subset,
            no_reach,
            expect_literal,
            reanchor: _,
            dry_run,
            surface,
            layer,
        } => {
            if *dry_run {
                return Err(AppError::InvalidArguments("--dry-run applies to claim --batch and claim --reanchor".into()));
            }
            serde_json::to_value(crate::application::claim::claim(
            &cli.root,
            &crate::application::claim::ClaimInput {
                repo: repo.as_deref().unwrap_or_default(),
                feature: feature.as_deref().unwrap_or_default(),
                family: family.as_deref(),
                verdict: verdict.as_deref().unwrap_or_default(),
                author: author.as_deref().unwrap_or_default(),
                at,
                searched: searched.as_deref(),
                read_hits,
                note: note.as_deref(),
                skip_equal: false,
                evidence: crate::application::claim::Evidence {
                    at_commit: at_commit.as_deref(),
                    anchors: anchor,
                    expect,
                    expect_literal: *expect_literal,
                    reanchored_from: None,
                    allow_comment: *allow_comment,
                    out_of_subset: out_of_subset.as_deref(),
                    no_reach: *no_reach,
                    surface: surface.as_deref(),
                    layer: layer.as_deref(),
                },
            },
        )?)
        .unwrap()
        }
        Cmd::Claims {
            repo,
            family,
            feature,
            history,
        } => {
            let items = crate::application::claim::claims(
                &cli.root,
                repo.as_deref(),
                family.as_deref(),
                feature.as_deref(),
                *history,
            )?;
            let total = items.len();
            serde_json::json!({ "items": items, "page": { "next": null, "total": total } })
        }
        Cmd::Decide {
            repo,
            disposition,
            why,
            by,
            feature,
            family,
            git_ref,
            commit,
            summary_from_delta,
            base,
            bundle,
            batch: _,
        } => serde_json::to_value(crate::application::decide::decide(
            &cli.root,
            repo.as_deref().unwrap_or_default(),
            disposition.as_deref().unwrap_or_default(),
            why.as_deref().unwrap_or_default(),
            by.as_deref().unwrap_or_default(),
            feature.as_deref(),
            family.as_deref(),
            git_ref
                .as_ref()
                .map(|r| crate::application::decide::RefVerdict {
                    git_ref: r.clone(),
                    commit: commit.clone().unwrap_or_default(),
                    bundle: bundle.clone(),
                    summary_from_delta: *summary_from_delta,
                    base: base.clone(),
                })
                .as_ref(),
        )?)
        .unwrap(),
        Cmd::Decisions { repo, history, git_ref } => {
            let items =
                crate::application::decide::decisions_with(&cli.root, repo.as_deref(), *history, git_ref.as_deref(), true)?;
            let total = items.len();
            serde_json::json!({ "items": items, "page": { "next": null, "total": total } })
        }
        Cmd::Ui { ui_root, max_nodes, allow_input_drift, cursor, page_size, locale, theme, what } => {
            use crate::application::ui as u;
            let o = u::Opts::from_flags(*allow_input_drift, cursor.as_deref(), *page_size, locale.as_deref(), theme.as_deref())?;
            let o = &o;
            let ur = ui_root.clone().unwrap_or_else(|| cli.root.clone());
            let (ur, m) = (ur.as_path(), *max_nodes);
            fn vp(o: &Option<String>) -> Option<&str> {
                o.as_deref()
            }
            fn st(s: &str) -> &str {
                s
            }
            match what {
                UiCmd::Products => u::products(ur, m, o)?,
                UiCmd::Limits => crate::application::ui_limits::limits(),
                UiCmd::Screens { product } => u::screens(ur, m, product, o)?,
                UiCmd::Show { product, screen, state, viewport, seat } => u::show(ur, m, product, screen, st(state), vp(viewport), vp(seat), o)?,
                UiCmd::Diff { target, ours, refp, state, viewport, ref_viewport, seat, ref_seat } => {
                    u::diff(ur, m, target, ours, refp, st(state), vp(viewport), vp(ref_viewport), vp(seat), vp(ref_seat), o)?
                }
                UiCmd::Matrix { family, state, viewport, devices, net, map } => u::matrix(&cli.root, ur, m, family, st(state), vp(viewport), vp(devices), *net, map.as_deref(), o)?,
                UiCmd::System { product } => u::system(ur, m, product)?,
                UiCmd::Flow { product, task } => u::flow(ur, m, product, task)?,
                UiCmd::Nav { product, viewport, seat } => u::nav(ur, m, product, vp(viewport), vp(seat))?,
                UiCmd::NavDiff { ours, refp, viewport, seat, ref_seat } => u::nav_diff_verb(ur, m, ours, refp, vp(viewport), vp(seat), vp(ref_seat))?,
                UiCmd::NetDiff { ours, refp, screen, state, device } => crate::application::ui_net::net_diff(ur, m, ours, refp, vp(screen), vp(state), vp(device), o)?,
                UiCmd::Owners { screen, product, depth, src, router } => crate::application::ui_owners::owners(&cli.root, ur, screen, product.as_deref(), *depth, src.as_deref(), router.as_deref())?,
                UiCmd::ScreensOf { file, product, depth, src, router } => crate::application::ui_owners::screens_of(&cli.root, ur, file, product.as_deref(), *depth, src.as_deref(), router.as_deref())?,
                UiCmd::Graph { product, viewport, seat } => crate::application::ui_graph::graph(ur, m, product, vp(viewport), vp(seat))?,
                UiCmd::Path { product, from, to, viewport, seat, max_len } => crate::application::ui_graph::path(ur, m, product, from, to, vp(viewport), vp(seat), *max_len)?,
                UiCmd::GraphDiff { ours, refp, viewport, seat, ref_seat, tree } => crate::application::ui_graph::graph_diff(ur, m, ours, refp, vp(viewport), vp(seat), vp(ref_seat), vp(tree))?,
                UiCmd::Structure { product, screen, viewport, archetype } => crate::application::ui_structure::structure(ur, m, product, vp(screen), vp(viewport), vp(archetype))?,
                UiCmd::FromDesign { product, out, version, state, dry_run } => crate::application::ui_from_design::from_design(
                    ur,
                    out.as_deref().unwrap_or(ur.as_ref()),
                    m,
                    &crate::application::ui_from_design::ConvertOpts { product: product.as_deref(), version, state, dry_run: *dry_run },
                )?,
                UiCmd::StructureDiff { ours, refp, screen, pair } => {
                    let pairs = pair
                        .iter()
                        .map(|p| p.split_once('=').filter(|(a, b)| !a.is_empty() && !b.is_empty()).map(|(a, b)| (a.to_string(), b.to_string())).ok_or_else(|| AppError::InvalidArguments(format!("--pair `{p}` is not OURS=THEIRS")))
                        )
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    crate::application::ui_structure::structure_diff_verb(ur, m, ours, refp, vp(screen), &pairs)?
                }
                UiCmd::ColourVision { file, pair } => crate::application::ui_structure::colour_vision_verb(file, &pair[0], &pair[1])?,
                UiCmd::FlowMap { product, viewport, seat, out } => crate::application::ui_structure::flow_map(ur, m, product, vp(viewport), vp(seat), out.as_deref())?,
                UiCmd::Journey { journey, products } => {
                    let ps: Vec<String> = products.as_deref().map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
                    u::journey(ur, journey, &ps, o)?
                }
                UiCmd::Coverage { run } => u::coverage(ur, run)?,
                UiCmd::Verify { run_a, run_b, root_a, root_b, integrity } => {
                    let r = match (run_a, run_b, root_a, root_b) {
                        (None, None, Some(a), Some(b)) => u::verify_roots(a, b, m, o, *integrity),
                        (Some(a), Some(b), None, None) => u::verify(ur, m, a, b, o, *integrity),
                        _ => return Err(AppError::InvalidArguments("ui verify takes two run ids (RUN_A RUN_B) or --root-a DIR --root-b DIR, not a mix".into())),
                    };
                    match r {
                        Ok(v) => v,
                        Err(f) => return Ok(Err(f)),
                    }
                }
            }
        }
        Cmd::Reviews { reviews_root, what } => {
            use crate::application::reviews as rw;
            use comparegraph_score as sc;
            let rr = reviews_root.as_deref();
            match what {
                ReviewsCmd::Rubric { what: RubricCmd::Add { file, by, dry_run } } => rw::rubric_add(&cli.root, rr, file, by, *dry_run)?,
                ReviewsCmd::Rubrics => rw::rubrics(&cli.root, rr)?,
                ReviewsCmd::Import { file, rubric, repo, by, sha, juror, model, kind, round, date, evidence_base, alias, supersedes, findings, ui_root, captures, dry_run, redact } => rw::import(
                    &cli.root,
                    rr,
                    &rw::ImportOpts {
                        file,
                        rubric,
                        repo: repo.as_deref().unwrap_or("captures"),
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
                        detached: false,
                        rerun: false,
                        only_listed: false,
                    },
                )?,
                ReviewsCmd::Runs { rubric, repo, limit } => rw::runs(&cli.root, rr, rubric.as_deref(), repo.as_deref(), *limit)?,
                ReviewsCmd::Show { run } => rw::show(&cli.root, rr, run)?,
                ReviewsCmd::Gap { rubric, run, item, limit, gate, baseline } => rw::gap(&cli.root, rr, rubric.as_deref(), run.as_deref(), item.as_deref(), *limit, gate.as_deref(), baseline.as_deref())?,
                ReviewsCmd::Check { against, ui_root } => crate::application::reviews_more::check(&cli.root, rr, against.as_deref(), ui_root.as_deref())?,
                ReviewsCmd::Findings { rubric, run, open, limit } => crate::application::reviews_more::findings(&cli.root, rr, rubric.as_deref(), run.as_deref(), *open, *limit)?,
                ReviewsCmd::Trend { rubric, item, dimension, limit } => crate::application::reviews_more::trend(&cli.root, rr, rubric.as_deref(), item.as_deref(), dimension.as_deref(), *limit)?,
                ReviewsCmd::Export { format, out, rubric, run } => crate::application::reviews_more::export(&cli.root, rr, format, out, rubric.as_deref(), run.as_deref())?,
                // the scoring verbs scoregraph also exposes: the same comparegraph-score calls, argument for argument
                ReviewsCmd::Next { rubric, run, limit } => sc::improve::next(&cli.root, rr, rubric.as_deref(), run.as_deref(), *limit)?,
                ReviewsCmd::Gate { base, head, noise_cap, .. } => sc::improve::gate(&cli.root, rr, base, head, *noise_cap)?,
                ReviewsCmd::Index { rubric, limit, .. } => sc::improve::index(&cli.root, rr, rubric.as_deref(), *limit)?,
                ReviewsCmd::Rules { what: ReviewRulesCmd::Selftest { rules } } => sc::improve::rules_selftest(rules)?,
                ReviewsCmd::Rules { what: ReviewRulesCmd::Eval { rules, facts } } => sc::improve::rules_eval(rules, facts)?,
                ReviewsCmd::Rules { what: ReviewRulesCmd::Draft { feedback, rule, owner, by } } => sc::feedback::draft(&cli.root, rr, feedback, rule, owner, by)?,
                ReviewsCmd::Rules { what: ReviewRulesCmd::Accept { file, rules, facts, by, dry_run } } => {
                    sc::feedback::accept(&cli.root, rr, &sc::feedback::AcceptOpts { file, rules, facts, by, dry_run: *dry_run })?
                }
                ReviewsCmd::Decision { what: ReviewDecisionCmd::Add { id, rule, action, why, by, to, dimension, from_version, to_version, date, dry_run } } => sc::decision::add(
                    &cli.root,
                    rr,
                    &sc::decision::AddOpts { id, rule, action, why, by, to: to.as_deref(), dimensions: dimension, from_version: *from_version, to_version: *to_version, date: date.as_deref(), dry_run: *dry_run },
                )?,
                ReviewsCmd::Decisions => sc::decision::list(&cli.root, rr)?,
                ReviewsCmd::Feedback { what: ReviewFeedbackCmd::Add { file, by, redact, dry_run } } => sc::feedback::add(&cli.root, rr, file, by, *redact, *dry_run)?,
                ReviewsCmd::Feedback { what: ReviewFeedbackCmd::List { open } } => sc::feedback::list(&cli.root, rr, *open)?,
                ReviewsCmd::PrivacyCheck { path, hash } => sc::privacy::check_answer(path.as_deref().unwrap_or(&cli.root), hash.as_deref()).map_err(AppError::InvalidArguments)?,
            }
        }
        Cmd::Scorecard { registry, repo, surface, features, reviews_root, limit, lifecycle } => crate::application::scorecard::scorecard(
            &cli.root,
            &crate::application::scorecard::Opts { registry, repo: repo.as_deref(), surface: surface.as_deref(), features: *features, reviews_root: reviews_root.as_deref(), limit: *limit, lifecycle: lifecycle.as_deref() },
        )?,
        Cmd::Surfaces { repo, a11y_dir, product } => crate::application::surfaces::surfaces(&cli.root, repo.as_deref(), a11y_dir.as_deref(), product.as_deref())?,
        Cmd::A11yImport { file, product, screen, state, platform, format, out } => {
            let out_dir = out.clone().unwrap_or_else(|| cli.root.clone());
            let (cap, path) = crate::application::a11y::import(&crate::application::a11y::ImportArgs { file, product, screen, state, platform: platform.as_deref(), format: format.as_deref(), out_dir: &out_dir })?;
            let mut roles = serde_json::Map::new();
            for r in crate::application::a11y::ROLES {
                roles.insert((*r).into(), serde_json::json!(cap.elements.iter().filter(|e| e.role == *r).count()));
            }
            serde_json::json!({"file": path.display().to_string(), "product": cap.product, "screen": cap.screen, "state": cap.state, "platform": cap.platform, "source": cap.source, "elements": cap.elements.len(), "roles": roles})
        }
        Cmd::Parity { family, repo } => serde_json::to_value(crate::application::parity::parity(&cli.root, family, repo.as_deref())?).unwrap(),
        Cmd::Matrix { family, relate, reach, layer } => {
            let m = crate::application::matrix::matrix_layer(&cli.root, family, *relate, reach.as_deref(), layer.as_deref())?;
            let mut v = serde_json::to_value(&m).unwrap();
            let mut lims = vec![];
            if m.not_run > 0 {
                lims.push(serde_json::json!({
                    "code": "relate_not_run",
                    "detail": format!(
                        "relate has not been run for {} of {} comparators; run `comparegraph relate` (or `matrix --relate`)",
                        m.not_run, m.comparators
                    ),
                }));
            }
            if m.archived_skipped > 0 {
                lims.push(serde_json::json!({"code": "archived_skipped", "detail": format!("{} archived repo(s) are not columns", m.archived_skipped)}));
            }
            if !lims.is_empty() {
                v["limitation_items"] = serde_json::json!(lims);
            }
            v
        }
        Cmd::Family { what } => {
            use crate::application::family as fam;
            match what {
                FamilyCmd::Add { dir, accept_draft, dry_run } => {
                    serde_json::to_value(fam::add_family_opts(&cli.root, dir, *accept_draft, *dry_run)?).unwrap()
                }
                FamilyCmd::List => {
                    let items = fam::list_families(&cli.root)?;
                    let total = items.len();
                    serde_json::json!({ "items": items, "page": { "next": null, "total": total } })
                }
                FamilyCmd::Propose {
                    name,
                    from_claims: Some(repo),
                    rows: Some(rows),
                    out,
                    ..
                } => {
                    let reader: Box<dyn std::io::BufRead> = if rows == "-" {
                        Box::new(std::io::BufReader::new(std::io::stdin().lock()))
                    } else {
                        let f = std::fs::File::open(rows)
                            .map_err(|e| AppError::Io(PathBuf::from(rows), e))?;
                        Box::new(std::io::BufReader::new(f))
                    };
                    serde_json::to_value(crate::application::propose::from_claims(
                        &cli.root,
                        name,
                        repo,
                        reader,
                        rows,
                        out.as_deref(),
                    )?)
                    .unwrap()
                }
                FamilyCmd::Propose {
                    name,
                    repos,
                    out,
                    min_repos,
                    max,
                    ..
                } => serde_json::to_value(crate::application::propose::propose(
                    &cli.root,
                    name,
                    repos,
                    out.as_deref(),
                    *min_repos,
                    *max,
                )?)
                .unwrap(),
                FamilyCmd::Show { name } => {
                    serde_json::to_value(fam::show_family(&cli.root, name)?).unwrap()
                }
            }
        }
        Cmd::Doctor { bin, .. } => {
            let providers: Vec<_> = ["reference"].iter().map(|n| { let p = by_name(n).unwrap(); serde_json::json!({ "name": n, "status": p.detect(), "capabilities": p.capabilities() }) }).collect();
            let external = crate::providers::external::ExternalProvider::list(&cli.root);
            let ctx = setup::Ctx::from_env(&cli.root, bin.as_deref());
            let mut limitations = Vec::new();
            if !ctx.explicit_bin && ctx.dev_build {
                limitations.push(serde_json::json!({ "code": "dev_build", "detail": "compared against a binary in a build directory; pass --bin <installed path>" }));
            }
            let evidence_providers = evidence_providers();
            let clients: Vec<_> = setup::registrations(&ctx).iter().chain(setup::extra_registrations(&ctx).iter()).map(|r| r.to_json(false)).collect();
            if !cli.root.join(".comparegraph").join("comparegraph.db").is_file() {
                return Ok(Ok(
                    serde_json::json!({ "store": null, "schema_version": null, "repos": 0, "unmapped_roots": [], "providers": providers, "external_providers": external, "evidence_providers": evidence_providers, "clients": clients, "limitation_items": limitations }),
                ));
            }
            let store = Store::open_existing(&cli.root)?;
            let repos = store.repos()?;
            // a registered clone that is not on this machine (a store copied from another one): `--root-map` re-roots it
            let unmapped: Vec<_> = repos.iter().filter(|r| !std::path::Path::new(&r.path).is_dir()).map(|r| serde_json::json!({ "name": r.name, "path": r.path })).collect();
            if !unmapped.is_empty() {
                limitations.push(serde_json::json!({ "code": "unmapped_roots", "detail": format!("{} registered clone path(s) do not exist here; pass --root-map FROM=TO", unmapped.len()) }));
            }
            // the action log and the archive count (governance verify, summarised)
            let governance = match crate::application::governance::verify_with(&store, &cli.root) {
                Ok(g) => serde_json::json!({ "actions": g.actions, "chain_ok": g.ok(), "broken_at": g.broken_at.map(|b| b.line), "archived": g.archived }),
                Err(e) => serde_json::json!({ "error": e.to_string() }),
            };
            serde_json::json!({ "store": store.path(), "schema_version": store.schema_version()?, "repos": repos.len(), "unmapped_roots": unmapped, "providers": providers, "external_providers": external, "evidence_providers": evidence_providers, "clients": clients, "governance": governance, "limitation_items": limitations })
        }
        Cmd::Setup { client, scope, apply, force, bin, no_rules, no_hook } => {
            let scope = match scope.as_str() {
                "user" => setup::Scope::User,
                "project" => setup::Scope::Project,
                o => return Err(AppError::InvalidArguments(format!("unknown scope {o} (user|project)"))),
            };
            let (clients, detect) = if client == "all" {
                (setup::ALL.to_vec(), true)
            } else {
                match setup::Client::parse(client) {
                    Some(c) => (vec![c], false),
                    None => {
                        let names: Vec<_> = setup::ALL.iter().map(|c| c.name()).collect();
                        return Err(AppError::InvalidArguments(format!("unknown client {client} ({}|all)", names.join("|"))));
                    }
                }
            };
            let ctx = setup::Ctx::from_env(&cli.root, bin.as_deref());
            if !ctx.explicit_bin && ctx.dev_build {
                return Err(AppError::InvalidArguments("running from a build directory; pass --bin <installed path>".into()));
            }
            if ctx.home.is_none() {
                return Err(AppError::InvalidArguments("HOME is not set".into()));
            }
            let rows = setup::run(&ctx, &setup::Options { clients, detect, scope, apply: *apply, force: *force, no_rules: *no_rules, no_hook: *no_hook })?;
            let limitations: Vec<_> = rows
                .iter()
                .filter(|r| matches!(r.state, setup::State::Conflict | setup::State::Stale) && !r.written)
                .map(|r| serde_json::json!({ "code": r.state.name(), "detail": format!("{} {} ({}): {}", r.client, r.kind, r.path.display(), r.note.as_deref().unwrap_or("")) }))
                .collect();
            serde_json::json!({
                "apply": apply, "force": force, "scope": scope.name(), "bin": ctx.bin, "workspace": ctx.workspace,
                "dry_run": !apply,
                "clients": rows.iter().map(|r| r.to_json(true)).collect::<Vec<_>>(),
                "limitation_items": limitations,
            })
        }
        Cmd::Catalog { check, file } => {
            let live = crate::application::catalog::render(crate::adapters::mcp::tools());
            if !*check {
                return Ok(Ok(serde_json::json!({ "catalog": serde_json::from_str::<serde_json::Value>(&live).unwrap() })));
            }
            let p = file.clone().unwrap_or_else(|| PathBuf::from("docs/catalog.json"));
            let disk = std::fs::read_to_string(&p).map_err(|e| AppError::Io(p.clone(), e))?;
            if disk != live {
                return Ok(Err((
                    AppError::CheckFailed(format!("{} differs from the live catalog", p.display())),
                    Some(serde_json::json!({ "file": p, "stale": true })),
                )));
            }
            serde_json::json!({ "file": p, "stale": false })
        }
        Cmd::Mcp => unreachable!("mcp is served by run()"),
        Cmd::Repos { limit, cursor, archived, all, no_port, policy, stale } => {
            let offset = match cursor {
                Some(c) => c
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidArguments(format!("bad cursor {c}")))?,
                None => 0,
            };
            let limit = (*limit).clamp(1, 500);
            let extra: Vec<String> = match crate::application::relevance::load_policy(&cli.root, policy.as_deref())? {
                Some(p) => p.policy.licences.map(|l| l.never_copy_extra).unwrap_or_default(),
                None => vec![],
            };
            let store = Store::open_existing(&cli.root)?;
            let arch = crate::application::archive::archived_names(&store)?;
            let mut out = Vec::new();
            let every = store.repos()?;
            let skipped = if *archived || *all { 0 } else { every.iter().filter(|r| arch.contains(&r.name)).count() };
            let all_rows: Vec<_> = every
                .into_iter()
                .filter(|r| if *archived { arch.contains(&r.name) } else { *all || !arch.contains(&r.name) })
                .filter(|r| !*no_port || !crate::domain::licence::no_port_reasons(r.licence.as_deref(), &r.lane, &extra).is_empty())
                .collect();
            // ref runs per repo, each ref asked once; with --stale the repos are filtered BEFORE paging (so pages and the total
            // count stale repos), and the probing stops after MAX_STALE_PROBED ref runs (said in a `truncated` limitation)
            const MAX_STALE_PROBED: usize = 5_000;
            const MAX_REF_RUNS_LISTED: usize = 100;
            let mut ref_lims: Vec<serde_json::Value> = vec![];
            let mut ref_runs_of: std::collections::HashMap<String, (Vec<serde_json::Value>, usize)> = Default::default();
            let mut probed = 0usize;
            let mut unjudged = 0usize;
            let mut all_rows = all_rows;
            if *stale {
                let mut keep = vec![];
                for r in all_rows {
                    let Some(id) = r.id else { continue };
                    let rows = store.ref_run_rows(id)?;
                    if probed + rows.len() > MAX_STALE_PROBED {
                        unjudged += 1;
                        continue;
                    }
                    probed += rows.len();
                    let st = crate::application::refgc::statuses_of(std::path::Path::new(&r.path), &rows);
                    let listed: Vec<serde_json::Value> = rows
                        .iter()
                        .zip(st)
                        .filter(|(_, s)| *s != "current")
                        .map(|(x, s)| serde_json::json!({ "run": x.id, "ref": x.git_ref, "ref_commit": x.commit, "status": s }))
                        .collect();
                    if !listed.is_empty() {
                        let n = listed.len();
                        ref_runs_of.insert(r.name.clone(), (listed, n));
                        keep.push(r);
                    }
                }
                all_rows = keep;
                if unjudged > 0 {
                    ref_lims.push(serde_json::json!({"code": "truncated", "detail": format!("--stale probes at most {MAX_STALE_PROBED} ref runs per call; {unjudged} repo(s) past that were not judged and are not listed")}));
                }
            }
            let total = all_rows.len();
            for r in all_rows.into_iter().skip(offset).take(limit) {
                let run = match r.id {
                    Some(id) => store.latest_run(id)?,
                    None => None,
                };
                let latest = match run {
                    Some(run) => {
                        let rid = run.id.expect("stored run has id");
                        let (inc, exc) = store.run_subset(rid)?;
                        serde_json::json!({
                            "status": run.status, "include": inc, "exclude": exc,
                            "nodes": store.nodes_of_run(rid)?.len(),
                            "communities": store.communities_of_run(rid)?.len(),
                            "store_hash": run.store_hash,
                        })
                    }
                    None => serde_json::Value::Null,
                };
                let mut row = serde_json::json!({
                    "name": r.name, "licence": r.licence, "lane": r.lane, "role": r.role,
                    "head": r.head, "source_commit": r.source_commit, "moved_to": r.moved_to,
                    "include": r.include, "exclude": r.exclude, "latest_run": latest,
                });
                let (mut ref_runs, n): (Vec<serde_json::Value>, usize) = match (ref_runs_of.remove(&r.name), r.id) {
                    (Some(x), _) => x,
                    (None, Some(id)) => {
                        let rows = store.ref_run_rows(id)?;
                        let st = crate::application::refgc::statuses_of(std::path::Path::new(&r.path), &rows);
                        let v: Vec<serde_json::Value> = rows.iter().zip(st).map(|(x, s)| serde_json::json!({ "run": x.id, "ref": x.git_ref, "ref_commit": x.commit, "status": s })).collect();
                        let n = v.len();
                        (v, n)
                    }
                    (None, None) => (vec![], 0),
                };
                if n > MAX_REF_RUNS_LISTED {
                    ref_runs.truncate(MAX_REF_RUNS_LISTED);
                    ref_lims.push(serde_json::json!({"code": "truncated", "detail": format!("{}: {n} ref runs, the first {MAX_REF_RUNS_LISTED} listed (by ref, newest first); `gc --refs` lists them all", r.name)}));
                }
                row["ref_runs"] = serde_json::json!(ref_runs);
                if *archived || *all {
                    row["archived"] = serde_json::json!(arch.contains(&r.name));
                }
                if *no_port {
                    row["no_port"] = serde_json::json!(crate::domain::licence::no_port_reasons(r.licence.as_deref(), &r.lane, &extra));
                }
                out.push(row);
            }
            let next = (offset + out.len() < total).then(|| (offset + out.len()).to_string());
            let mut lims = vec![];
            if skipped > 0 {
                lims.push(serde_json::json!({"code": "archived_skipped", "detail": format!("{skipped} archived repo(s) not listed; --archived or --all lists them")}));
            }
            lims.extend(ref_lims);
            serde_json::json!({ "items": out, "page": { "next": next, "total": total }, "limitation_items": lims })
        }
        Cmd::Communities {
            repo,
            limit,
            cursor,
            ..
        } => {
            let offset = match cursor {
                Some(c) => c
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidArguments(format!("bad cursor {c}")))?,
                None => 0,
            };
            let limit = (*limit).clamp(1, 500);
            let store = Store::open_existing(&cli.root)?;
            let r = store
                .repo_by_name(repo)?
                .ok_or_else(|| AppError::NotFound(format!("no repo {repo}")))?;
            let run = store
                .latest_done_run(r.id.expect("stored repo has id"))?
                .ok_or_else(|| AppError::Empty(format!("{repo} has no finished run")))?;
            let mut rows = store.communities_of_run(run.id.expect("stored run has id"))?;
            rows.sort_by(|a, b| {
                b.members
                    .len()
                    .cmp(&a.members.len())
                    .then(a.label.cmp(&b.label))
            });
            let total = rows.len();
            let items: Vec<_> = rows
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|c| serde_json::json!({ "label": c.label, "keywords": c.keywords, "cohesion": c.cohesion, "size": c.members.len() }))
                .collect();
            let next = if offset + items.len() < total {
                Some((offset + items.len()).to_string())
            } else {
                None
            };
            serde_json::json!({ "items": items, "page": { "next": next, "total": total } })
        }
        Cmd::Conform { provider, fixtures } => {
            let rep = crate::application::conform::conform_in(&cli.root, provider, fixtures)?;
            let v = serde_json::to_value(&rep).unwrap();
            if crate::providers::external::ExternalProvider::discover(&cli.root, provider).is_some() && provider != "reference" {
                let f = crate::providers::external::conform_path(&cli.root, provider);
                if let Some(d) = f.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap());
            }
            if !rep.passed {
                let msg = rep
                    .fixtures
                    .iter()
                    .filter(|f| !f.passed)
                    .map(|f| {
                        format!(
                            "{}: nodes {:.2}/{:.2} edges {:.2}/{:.2}",
                            f.name,
                            f.nodes.precision,
                            f.nodes.recall,
                            f.edges.precision,
                            f.edges.recall
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                return Ok(Err((AppError::BelowFloor(msg), Some(v))));
            }
            v
        }
    }))
}
