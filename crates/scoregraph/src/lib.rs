//! `scoregraph`: the scoring cut of CompareGraph. A rubric, a scored round, findings, what to fix next, a re-score, the
//! gates, the rule self-test, the index. This file is the command line only: every verb calls `comparegraph-score`, the
//! same code the `comparegraph` binary runs for its `reviews` verbs, so a change to scoring reaches both
//! (docs/dev/score-split.md). No comparing code is linked: no provider, no parser, no claim.
//!
//! The command line is a library so a test can run it in process ([`run_args`]): `comparegraph`'s parity test sends one
//! fixture through `comparegraph reviews ...` and through this, and requires the same `data`. `main.rs` only prints.
use clap::{CommandFactory, Parser, Subcommand};
use comparegraph_core::error::{AppError, Result};
use comparegraph_score::{decision, feedback, improve, privacy, reviews, reviews_more};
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
    Rubric {
        #[command(subcommand)]
        what: RubricCmd,
    },
    /// The rubrics on file, with their dimensions and targets
    Rubrics,
    /// Record a scored round from a CSV (or a markdown table) as one run per juror, each cited path and line checked at the run's commit. A re-score is the next `--round`; a correction names `--supersedes`
    Score {
        file: PathBuf,
        #[arg(long)]
        rubric: String,
        /// the registered repo the evidence is read from
        #[arg(long)]
        repo: String,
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
        Cmd::Score { file, rubric, repo, by, sha, juror, model, kind, round, date, evidence_base, alias, supersedes, findings, ui_root, dry_run, redact } => plain(reviews::import(
            root,
            rr,
            &reviews::ImportOpts {
                file,
                rubric,
                repo,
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
                dry_run: *dry_run,
                redact: *redact,
            },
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
    let stdout = format!("{}
", envelope(verb(&cli.cmd), &res));
    match &res {
        Ok((_, c)) => Outcome { stdout, stderr: String::new(), code: *c },
        Err(e) => Outcome { stdout, stderr: format!("scoregraph: {e}
"), code: 1 },
    }
}
