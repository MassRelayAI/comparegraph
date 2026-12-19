<h1 align="center">CompareGraph</h1>

<p align="center">
  <b>Compare products, not only code: feature by feature and screen by screen, which one has what, with the lines or the capture that show it.</b>
</p>

<p align="center">
  <a href="https://github.com/MassRelayAI/comparegraph/actions/workflows/ci.yml"><img src="https://github.com/MassRelayAI/comparegraph/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a> <a href="https://github.com/MassRelayAI/comparegraph/releases/latest"><img src="https://img.shields.io/github/v/release/MassRelayAI/comparegraph?display_name=tag" alt="Release"></a> <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0%2C%20free-blue.svg" alt="License: Apache-2.0, free"></a>
</p>

<p align="center">
  <a href="#get-started">Get started</a> ·
  <a href="docs/usage.md">Usage</a> ·
  <a href="docs/commands.md">Commands</a> ·
  <a href="docs/mcp-tools.md">MCP tools</a> ·
  <a href="docs/faq.md">FAQ</a> ·
  <a href="docs/troubleshooting.md">Troubleshooting</a> ·
  <a href="docs/reports/README.md">Reports</a>
</p>

<!-- sources: Cargo.toml (licence, rust-version); docs/catalog.json (67 tools); walker.rs language_for (29 languages); application/setup.rs (12 clients, the Agents table order); .github/workflows/ci.yml; release.yml (five platform builds, SHA256SUMS); docs/assets/hero.svg (cells from fixtures/gold-map, final rows); docs/reports/2026-10-24-first-result-time.md (times); docs/assets/ui.svg (numbers from the golden tests/golden/ui/diff-room.json: layoutDiff nav columns 3 vs 1, primaries 0 vs 1; styleDiff type sizes 11 vs 6, colours 23 vs 12, onScale4 0.71 vs 0.96) -->

You keep clones of the projects you care about, your own and other people's, and you write down the features you want to compare. CompareGraph reads every clone into one graph and helps you, or your coding agent, fill in a table of features against repositories. Each answer is `has`, `partial` or `none`, and each points at the code, or at the search that found nothing. It also compares screens, not only code: the same page in two products, measured from its structure, with screenshots as context ([below](#compare-screens-not-only-code)). It is free and open source (Apache-2.0), one program on your machine; it reads clones and never runs them, and the engine never calls an AI model or the network.

<p align="center"><img src="docs/assets/hero.svg" alt="A table of four features against four repositories, code-review-graph, srclight, codanna and CodeGraph. All four have full-text search and embedding search; module communities are in code-review-graph and srclight, partly in CodeGraph and not in codanna; diff-aware review is in all but codanna. One has cell cites code_review_graph/communities.py::detect_communities, and one none cell records the search that found nothing. The cells are the agreed verdicts of the mapping gold in fixtures/gold-map." width="100%"></p>

**What you will see in ten minutes:** the same kind of table for a small sample, on your screen, after installing and six commands. On your own clones, add the build: 0.82 s for 85 files to 6.20 s for 797 files on our host ([timing report](docs/reports/2026-10-24-first-result-time.md)).

---

## Get started

One binary, no runtime. Linux x64 and arm64, macOS arm64 and x64, Windows x64; anywhere else, build from source.

### 1. Install the binary

The install script downloads one file, the `comparegraph` binary for your platform, checks it against the release's `SHA256SUMS`, and copies it to `~/.local/bin`. It does not use `sudo` and changes nothing else. Read it first if you like:

```bash
# macOS / Linux: fetch the script from the v0.1.4 tag, read it, then run it
curl -fsSLO https://raw.githubusercontent.com/MassRelayAI/comparegraph/v0.1.4/scripts/install.sh
less install.sh
COMPAREGRAPH_VERSION=v0.1.4 sh install.sh

# the same in one line, script from main, latest release
curl -fsSL https://raw.githubusercontent.com/MassRelayAI/comparegraph/main/scripts/install.sh | sh

# Windows x64 (PowerShell)
irm https://raw.githubusercontent.com/MassRelayAI/comparegraph/main/scripts/install.ps1 | iex
```

<sub>Windows: written to `%LOCALAPPDATA%\Programs\comparegraph` and added to your user `PATH`; open a new terminal. `COMPAREGRAPH_INSTALL_DIR` moves the binary. The scripts check the checksum only. Releases from v0.1.2 also carry a build-provenance attestation, which the scripts do not check; check it yourself with `gh attestation verify <asset> -R MassRelayAI/comparegraph` ([release notes](docs/dev/release.md#attestations)).</sub>

<details>
<summary><b>No pipe to a shell: Homebrew, npm, by hand, from source</b></summary>

**Homebrew**, macOS and Linux: `brew install massrelayai/tap/comparegraph`.

**npm**, any of the five platforms with Node 18 or newer (the package wraps the same release binaries): `npx -y @massrelayai/comparegraph --version`, or `npm i -g @massrelayai/comparegraph`.

**By hand:** `comparegraph-<platform>` and `SHA256SUMS` from the [latest release](https://github.com/MassRelayAI/comparegraph/releases/latest); check with `sha256sum -c --ignore-missing SHA256SUMS`. From source, anywhere Rust 1.85 or newer runs: `cargo install --locked --git https://github.com/MassRelayAI/comparegraph comparegraph` (`--locked` matters: the Perl grammar's newest release on crates.io is yanked, and only `Cargo.lock` resolves).

</details>

### 2. See it work on the sample

The sample repository and the example list of features live in this repository, not in the binary, so the first command downloads a copy of it. Run these in any folder; they make two folders side by side, `comparegraph` and `cg-try`.

```bash
git clone --depth 1 https://github.com/MassRelayAI/comparegraph   # the sample lives here
mkdir cg-try && cd cg-try                                           # your workspace
comparegraph add ../comparegraph/fixtures/typescript --name tsfix   # read, never run
comparegraph build tsfix                                            # parse it
comparegraph family add ../comparegraph/families/example-code-graph-tools
comparegraph map tsfix example-code-graph-tools                     # places to read
comparegraph claim tsfix symbols.extraction has --author me --at src/util.ts:11-11
comparegraph matrix example-code-graph-tools                        # the table
```

The table shows `has` for `symbols.extraction` and `-` (not yet answered) for the other nine features. The commands take under a second in all. [Usage](docs/usage.md#quick-start-on-the-shipped-sample) shows the real output of every step.

### 3. Compare your own repositories

The example pack describes code-graph tools. For your own field you write the list of features yourself, as a small `rows.md`; three rows are enough to start.

```bash
comparegraph add ../your-lib --name mine --as-root   # any clones on your disk
comparegraph add ../their-lib --name theirs
comparegraph build mine && comparegraph build theirs
comparegraph family propose libs --repos mine,theirs # optional draft
```

`family propose` drafts a list of shared words (`name`, `file`, `extract`, ...), not features; keep the ones that matter, define them, and save the file as `families/libs/rows.md`:

```markdown
---
family: libs
description: the three features I want to compare
---
| id | group | feature | definition | counts_as_has | tier | weight |
|---|---|---|---|---|---|---|
| search.fulltext | search | Full-text search | Search over names or text through an index | a query entry point over a full-text index | basics | 2 |
| search.embeddings | search | Embedding search | Search by vector similarity | code that embeds text and ranks by similarity | extra | 1 |
| graph.communities | graph | Module communities | Groups of related code found from the graph | a clustering pass over the graph | extra | 1 |
```

Then `comparegraph family add families/libs`, `map`, `claim` and `matrix libs` as in step 2. `map` gives places to read, not verdicts: you, or your agent, open them and write each claim. The column rules are in [Usage](docs/usage.md#family-packs).

### 4. Wire up your agents (optional)

```bash
comparegraph setup --apply      # omit --apply for the plan; --scope project for an entry you commit
comparegraph doctor             # each client's state: aligned, stale, conflict, missing, plugin
```

<sub>Registers the MCP server with every agent it finds on the machine (twelve: Claude Code, Codex, Cursor, Gemini CLI, OpenCode, Hermes, Windsurf, Antigravity, Kiro, Copilot, Copilot CLI, Qwen Code), writes a short rules block into the workspace's instruction file, and for Claude Code a session-start hook. It only wires agents; it indexes nothing. Already installed? `comparegraph doctor` tells you what is wired.</sub>

<details>
<summary><b>Claude Code as a plugin, or your agent's own command</b></summary>

**Claude Code as a plugin:** the seven skills, the server and the hook in one install (Claude Code 2.1.275 or newer; `claude plugin install …` does the same from a shell):

```text
/plugin install comparegraph --marketplace MassRelayAI/comparegraph
```

With the plugin enabled, `setup --apply` leaves Claude Code's server and hook to the plugin (their rows read `plugin`) and still writes the rules block.

**Your agent's own command**, run in the workspace; each writes the user-scope entry `setup` would (Claude Code's default scope, `local`, is one `doctor` does not read), so `doctor` reads it as aligned:

| Agent | Command |
|---|---|
| Claude Code | `claude mcp add --scope user comparegraph -- comparegraph --root "$PWD" mcp` |
| Codex | `codex mcp add comparegraph -- comparegraph --root "$PWD" mcp` |
| Gemini CLI | `gemini mcp add -s user comparegraph comparegraph -- --root "$PWD" mcp` |

The server is listed in the [MCP Registry](https://registry.modelcontextprotocol.io) as `io.github.MassRelayAI/comparegraph`; the [table](#agents-platforms-uninstall) has every client's file.

</details>

To uninstall, see [Agents, platforms, uninstall](#agents-platforms-uninstall). Free and open source, with no paid tier; questions and bugs go to [GitHub issues](https://github.com/MassRelayAI/comparegraph/issues), security reports to [`SECURITY.md`](SECURITY.md).

---

## Why CompareGraph

<p align="center"><img src="docs/assets/cost.svg" alt="Six projects hold 106.1 MB of source (about 26.5 M tokens, an estimate); the ranked candidates for 30 features on all six are 336 KB (about 84 k tokens) and the matrix is 6 KB; candidates are places to read, not verdicts." width="85%"></p>

Measured on six study copies and 30 features, binary 0.1.1: numbers in [`docs/assets/cost.json`](docs/assets/cost.json), method and caveats in the [answer-size report](docs/reports/2026-10-14-answer-size.md).

You have many repositories and one question: who has what? Reading each by hand does not scale, a summary without a line
number cannot be checked, and notes go stale when the code moves. Five properties, each one you can test:

1. **Deterministic.** The same clone and version give the same `store_hash`. `comparegraph check` rebuilds and compares, and
   an incremental build must equal `build --full` (equal on both large trees in the
   [Plan 6 report](docs/reports/2026-10-13-plan-6-recall-and-scale.md)).
2. **An evidence class on every answer.** Each envelope says `observed`, `derived`, `inferred` or `unknown`, plus a
   `limitations[]` list of what the engine cannot see.
3. **A claim needs a citation that resolves now.** `has` and `partial` need `--at path:start-end` matching a stored node;
   otherwise the engine refuses. A moved citation shows as `unknown*` after `check`.
4. **`none` needs proof of absence.** Either `--searched` terms that find nothing, the same terms with every hit named in
   `--read-hits` as opened and rejected, or the graph check: four channels (symbols, paths, community terms, node kinds)
   all empty. A `none` with `--searched` must name as read the top 10 ranked candidates that
   `absent-check --searched` returns (`read_set`); candidates beyond the cap are recorded as a `read_capped` limitation.
   An unread candidate in the top 10 refuses the claim and names it.
5. **No model in the engine.** Scores, bands, descriptions and candidates are computed from stored facts. An agent may do
   the reading; the engine only stores, checks and refuses.

<details>
<summary><b>Against a single-repo code graph</b></summary>

| Need | Single-repo code graph | CompareGraph |
|---|---|---|
| Compare several repos on one feature list | no, one repo per index | `family`, `relate`, `matrix` |
| Keep the evidence beside the verdict | no | a claim stores `path:start-end` and a content hash |
| Refuse a claim it cannot support | no | `has` and `partial` need a live citation; `none` needs a search the engine ran |
| Show what changed after the code moved | no | `check` marks a moved citation stale; the matrix shows `unknown*` |
| Keep a trail of who said what | no | claims and decisions are append-only |

</details>

For: teams comparing their product with the field, due diligence on a set of projects, a newcomer mapping a field
(`family propose` drafts the taxonomy), and coding agents that need compact facts over MCP.

---

## How it works

<p align="center"><img src="docs/assets/workflow.svg" alt="Workflow: clone repos, one graph, taxonomy, verdicts with citations, decisions, matrix" width="85%"></p>

### The three rules

1. **The engine never calls a model.** Every score, band, description and candidate is computed from stored facts.
2. **A claim needs a citation that resolves now.** `has` and `partial` need `--at path:start-end` matching a stored node.
   `none` needs `--searched` terms that find nothing, or the graph check. Otherwise the engine refuses or writes `unknown`.
3. **Claims and decisions are append-only, enforced by the database.** A change is a new row naming the one it supersedes.
   The latest wins, and the trail stays.

A candidate from `search` or `map` is labelled `candidate`, never `has`. Design:
[`docs/design.md`](docs/design.md).

The flow and the code rings as diagrams: [`docs/design.md`](docs/design.md#16-diagrams).

### A family in the graph

<p align="center"><img src="docs/assets/family.svg" alt="A family in the graph: 30 features in 10 groups, six clones, 121 cells with a verdict both readers agreed on (93 has, 9 partial, 19 none), drawn as edges from feature to clone coloured by verdict" width="100%"></p>

A family is a taxonomy: groups of features, each with a definition and a test for what counts as having it. A cell is one clone against one feature, holding a verdict (`has`, `partial`, `none`) and, for `has` and `partial`, a citation. The picture draws the family `code-graph-tools` with the agreed cells of the mapping gold; `comparegraph export vault` shows the same graph live in Obsidian.

### Plugins and the second engine

An external provider is any executable that speaks JSON lines on stdin and stdout: the host writes one request line, closes
stdin, and reads answer lines until the first `ok` answer. Everything it prints is data, parsed into our own types. Register
one in `comparegraph.toml` (`[providers.mine] command = "tools/my-provider"`) or as `comparegraph-provider-<name>` on `PATH`,
with a `comparegraph-plugin.toml` manifest beside it (`kind`, `name`, `protocol = "1"`, `languages`, `network`). Without a
manifest it runs only with `--allow-unverified`. The manifest is a declaration, not a signature: no hash of the executable
is checked, and a provider runs as its own program with your permissions. Prefer a path in `comparegraph.toml`, which is
looked up first, to a name found on `PATH`. A manifest's `network` value is passed to the provider as
`COMPAREGRAPH_NETWORK`, not enforced.

Full protocol, guards, a 25-line Python provider and the code-review-graph adapter (a second engine behind `build --providers reference,crg`): [`docs/dev/plugin-protocol.md`](docs/dev/plugin-protocol.md).

### Families and the seven skills

A family is a directory with a `rows.md`; two packs ship, [`families/example-code-graph-tools`](families/example-code-graph-tools/rows.md) (10 features, the quick start) and [`families/code-graph-tools`](families/code-graph-tools/rows.md) (30 features, the mapping gold). The column rules, synonyms and `family propose` are in [Usage](docs/usage.md#family-packs).

The method is seven plain-markdown skills in [`skills/`](skills) that any agent can read. Each gives when to use the verb, the
exact commands, what the engine refuses, and how to check. In Claude Code the skills and the MCP server arrive together as
one plugin ([Get started](#get-started)); other agents read the `skills/` directory from the clone.

| Skill | One line |
|---|---|
| [`using-comparegraph`](skills/using-comparegraph/SKILL.md) | Entry point: which skill applies, the order of the workflow, the habits that keep verdicts honest. |
| [`adding-a-clone`](skills/adding-a-clone/SKILL.md) | Register a clone as a comparator or the root, parse it, verify the build. |
| [`defining-a-family`](skills/defining-a-family/SKILL.md) | Write a pack, seed one with `family propose`, reload it safely. |
| [`mapping-features`](skills/mapping-features/SKILL.md) | Find candidate evidence and score relatedness. Candidates are leads, never verdicts. |
| [`writing-a-claim`](skills/writing-a-claim/SKILL.md) | Record has, partial, none or unknown with citations that resolve now. |
| [`recording-a-decision`](skills/recording-a-decision/SKILL.md) | Record a person's adopt, reject or park with their name and reason. |
| [`reading-the-vault`](skills/reading-the-vault/SKILL.md) | Read the matrix, the vault and the JSON export, and read gaps correctly. |

---

## Compare screens, not only code

<p align="center"><img src="docs/assets/ui.svg" alt="One screen in two products, side by side. Ours: three navigation columns, no primary action, 11 type sizes, 23 colours, 0.71 of spacing on the 4 pixel scale. Reference: one navigation column, one primary action, 6 type sizes, 12 colours, 0.96 on the 4 pixel scale." width="100%"></p>

The same idea as the feature table, for what a person sees. A separate probe captures each screen of your product and of the products you compare against into plain files; CompareGraph reads those files and answers in numbers, not adjectives. It reads files only: it never opens a browser or a network connection.

Four layers, from what can be counted to what has to be walked:

1. **Structure.** Twelve clutter metrics, E1 to E12 (navigation columns before the content, primary actions, machine words on screen, and so on), each with a limit per kind of screen and a pass or fail.
2. **Layout grammar.** Which regions the page has (rail, sidebar, list, main, panel, top bar), where the primary action sits, where the content starts.
3. **Style.** The design system as measured: type sizes, weights, colours, spacing steps, radii, shadows, density, low-contrast text. A product's system is the union over its screens, held to a target such as at most 6 type sizes and 12 colours.
4. **Menu tree, flows and journeys.** The navigation as a tree (places, depth, duplicates, dead items), a task as steps and dead ends, and an end-to-end goal as clicks, decisions and time to the first useful thing.

Screenshots are context for people and for a judge, kept by content hash and compared by a 64-bit difference hash. They are never the gate.

**Why two runs agree** (the determinism protocol):

- **Capture key.** A capture is product@version / screen / state / viewport / seat / locale / theme, never a URL; screens come from one versioned registry so products line up.
- **Frozen environment.** Clock, time zone, locale, scale, motion, fonts and a three-read stability check are fixed; a page that will not settle is marked `unstable`, not kept silently.
- **Seeded data.** Every state (empty, populated, error, long) is made from a versioned fixture, not read live.
- **Two hashes.** `domHash` identifies what was shown, exactly; the image hash identifies the picture, within 4 bits.
- **Run twice, each run in its own root.** `ui verify --root-a DIR --root-b DIR` compares two runs and fails on any difference, including a changed list of failed network calls (`net.failed`); timings are shown, never compared. Two runs written into one root share evidence paths, so the one-root form (`ui verify RUN_A RUN_B`) refuses runs that share a file.

Quick start, against a folder that holds a `ui/` tree (`--ui-root`):

```bash
comparegraph ui show ours room --ui-root ./captures                       # the 12 metrics, layout, style, the image
comparegraph ui diff room --ours ours --ref theirs --ui-root ./captures   # layout and style differences in words
comparegraph ui matrix FAMILY --ui-root ./captures                        # one family's rows against every product
comparegraph ui nav-diff --ours ours --ref theirs --ui-root ./captures    # menu tree against menu tree
comparegraph ui graph ours --ui-root ./captures                           # interaction graph: depth, orphans, dead actions, cycles
comparegraph ui path ours room inbox --ui-root ./captures                 # shortest click path between two screens
comparegraph ui graph-diff --ours ours --ref target --ui-root ./captures  # against the intended graph built from target-nav.json
comparegraph ui owners room --ui-root ./captures                      # which files of our web app draw this screen (route table -> page -> closure)
comparegraph ui screens-of apps/web/src/components/shell/Rail.tsx --ui-root ./captures   # the reverse: which screens render this file
comparegraph ui journey j1 --ui-root ./captures                           # who completes the goal, in how many clicks
comparegraph ui matrix FAMILY --net --ui-root ./captures                  # also: captures with failed network calls
comparegraph ui matrix FAMILY --devices desktop-1440,ipad-portrait,iphone,android --ui-root ./captures   # one column per device, each cell with its support class
comparegraph ui verify --root-a ./run1 --root-b ./run2                    # the determinism gate: run twice (own root each), diff
```

The file formats are in [`docs/decisions.md`](docs/decisions.md); `fixtures/ui-contract/` is a real probe output that the tests read with every verb.

## Scored reviews

New in 0.1.6. A juror, a person or a model, scores items (screens, engines, flows) against a rubric, and CompareGraph records those scores with the evidence each one cites, checked at the commit the juror read. The rubric holds every number: scales, targets and which dimensions apply. It records and checks; it never produces a score.

- **Gap to target.** `reviews gap` lists the scored cells below target, largest gap first, with the evidence each cites and the open findings on it.
- **Trend across rounds.** A correction is a new round naming the run it supersedes; `reviews trend` shows each cell's change over time.
- **Findings with fix commits.** A finding keeps its id across rounds; one marked `fixed` must name a commit in the run's history.
- **A gate.** `reviews gap --gate advisory` reports and exits 0; `--gate enforce` exits 1 on a cell below target, or with `--baseline FILE` only on a cell that is new below target or scored lower.
- **A firewall.** Reviews never write a claim, a location or a decision, and `matrix`, `parity` and `relevance` never read them. Scores are `inferred`, and every answer says so (`juror_scores` limitation).

```bash
comparegraph reviews rubric add rubric.md --by me                            # snapshot the rubric: dimensions, scale, target
comparegraph reviews import scores.csv --rubric shop-review --repo app --by me   # one run per juror; every cited path:line is resolved at the run's commit
comparegraph reviews gap --rubric shop-review                                # the cells below target
comparegraph reviews trend --rubric shop-review                              # the same cells across rounds
comparegraph reviews check                                                   # pins, references and fix commits still hold; aged_cells is the re-score list
```

The scores CSV has an item column (`item` or the rubric's item noun), `dimension`, `score`, and optionally `evidence`, `note`, `refs`, `sha`, `juror`, `feature`. `note` is the cell's prose; `evidence` may hold a citation such as `capture:ui/app/design/home-390x844-ref.json#button#buy`, which is stored as a cited reference. Without a `juror` column or `--juror`, `--by` is the juror. A rubric starts with a front matter (`rubric`, `kind`, `item`, `scale_min`, `scale_max`, `target`, optional `aggregate` and `description`; `reviews rubric --help` lists them) and a table of dimensions; a score outside `scale_min..scale_max` is refused.

Add `--dry-run` to `rubric add` or `import` to check without writing. A synthetic rubric and scores file are in `fixtures/reviews/`; flags, file formats and `reviews export` are in [Commands](docs/commands.md#scored-reviews); the design is [`docs/dev/scored-reviews.md`](docs/dev/scored-reviews.md).

## Check runs and evidence

A check run measures pages instead of asking a juror. A **check spec** (`check-spec/1`, JSON) names the subjects, pages, viewports, themes and measures, and per measure the bands that turn a value into a score; the spec's sha256 is the run's model (`threshold_scores`). A measure with no bands, or a subject marked `"scored": false`, gives a **measured** cell: a value, no score. CompareGraph scores, stores the rounds, ranks the gaps and compares; the evidence comes from one of two providers:

- **Built-in (default, no extra install):** `tools/checks/measure.mjs` (Playwright, headless, temporary profile; refuses the ports in its `BANNED_PORTS`). The only provider that measures how a page looks: type sizes, colours, the 4 px grid, radii, shadows, contrast, tap targets, px to the first content, with a cropped screenshot and a trimmed snippet per cell. Its page shots, HAR snapshots (`"snapshot": true`, `"replay": true`, `snapshot list|diff`) and flow runner keep working; it is frozen (bug fixes only).
- **REA (optional):** [REA](https://github.com/morluto/rea) captures and keeps the evidence (page inspections, screenshots, scripted flows, replayable environments, closed-site bundle analysis); `checks import-rea BUNDLE --item I --by W` turns its evidence bundle into fact sets that cite REA's own `ev_` ids, with the REA version and the bundle's sha256 in a manifest. Prefer REA for flows, replay and closed-site analysis. `doctor` says whether REA is installed and which version.

```bash
comparegraph checks run design.json --round next --by me              # built-in: measure, store, score by the bands, record
comparegraph checks import-rea explore.bundle.json --item ours --by me # REA: facts from its evidence bundle, cited by ev_ id
comparegraph status                                                    # per category and item: weighted mean vs target
comparegraph gaps --top 10 --facets                                    # largest weighted gaps, then where ours differs from the references
comparegraph compare ours ref --facet nav                              # facts side by side, each with its evidence
comparegraph evidence show chk-design --item ours                      # per cell: description, value, time, viewport, crop, snippet
```

The queries are MCP tools too (`comparegraph_status`, `_overview`, `_diff`, `_gaps`, `_history`, `_evidence_show`, `_compare`, `_facts_list`, `_snapshot_list`, `_snapshot_diff`). The engine makes no network call: it spawns the driver a spec names, or reads a file. **Subject facts** (`nav`, `tokens`, `layout`, `cards`, `flows`, `shapes`) come from either provider or from `facts import` (`fact-import/1`); `compare A B` says `same`, `differs`, `only_a`, `only_b`, `unknown` (never observed: not absent) or `deliberate` (`facts deliberate --facet F --key K --reason R`). Storage, the providers side by side, what each import derives and how to take a REA upgrade: [`docs/dev/evidence-model.md`](docs/dev/evidence-model.md). What changed since the last release: [`CHANGELOG.md`](CHANGELOG.md#unreleased).

## Keeping the store safe

Claims are the part of a store that cannot be rebuilt from the clones, so the verbs that touch the store are careful by default:
every write verb is a dry run until `--apply --by <who>`, and every write lands in a hash-chained action log.

```bash
comparegraph backup --by me                       # VACUUM INTO a verified full copy, with a manifest (or --claims-only, one JSONL)
comparegraph check                                # read-only: schema, index, citations, the action log; --mark --recompute repairs flags
comparegraph gc --parse-cache                     # what pruning the parse cache would free; --apply --by me to prune and VACUUM
comparegraph relevance --policy policy.json       # rate every repo with YOUR weights (the engine ships none): KEEP, ARCHIVE, ...
comparegraph archive old-repo --why "..." --by me # soft archive: a manifest and a flag, nothing deleted; `restore` undoes it
comparegraph governance verify                    # re-walk the action log: every hash, no gaps, head matches the store
```

Primaries, pinned repos, repos a decision adopts and repos an open port row names are refused by `archive` unless you give
`--force-with-reason`. Every flag is in [Commands](docs/commands.md#store-safety-scope-and-record-lane-cg-store); an example policy is
`docs/examples/relevance-policy.d405.json`.

---

## Using it

Four pages under `docs/` hold the reference; each is a few clicks from here.

### What you get

**Screens.** The same four-layer answer for a page of your product against a reference: metrics, layout, style, menu tree and journeys, from capture files ([above](#compare-screens-not-only-code)).

Four levels, each answering how it knows: the repo surface, module communities, symbols (callers, callees, blast radius, tests, entry points, dead-code candidates) and claims (verdict, citation, author, trail). Every answer is one JSON envelope with an evidence class. [Usage](docs/usage.md#what-you-get) has the table and a real `show` answer.

### CLI reference

Global options `--root` and `--pretty`, then verbs in four groups: build and inspect, graph queries, families and claims, exports and agents. [Commands](docs/commands.md) lists every verb with the flags that matter.

### MCP tools

`comparegraph mcp` serves 67 tools over stdio (66 read-only, one write: `comparegraph_claim`); there is deliberately no `decide` tool. [MCP tools](docs/mcp-tools.md) has the table; `docs/catalog.json` is the machine-readable source and `catalog --check` guards it in CI.

### The vault, configuration, library

`comparegraph export vault --out ./vault` writes an Obsidian-style markdown vault of notes with generated descriptions. Settings are `--root` and `COMPAREGRAPH_*` environment variables, and the crate exposes each verb as a function. All three are in [Usage](docs/usage.md#the-vault).

---

## How good is it

Every number below is copied from a report in this repository; read its caveats before quoting one. All were measured on
2026-10-13 on one shared host.

<p align="center"><img src="docs/assets/accuracy.svg" alt="Call edges, precision and recall per engine on a 750-site hand-labelled gold: CompareGraph 0.995 / 0.834 pooled, code-review-graph via adapter 0.956 / 0.736, codegraph 0.708 / 0.506." width="85%"></p>

<p align="center"><img src="docs/assets/scale.svg" alt="Scale: files parsed against nodes, edges and build seconds on four trees, and query times on the 1.29M-edge openclaw graph." width="85%"></p>

On the hand-labelled gold of call sites, CompareGraph reaches precision 0.995 and recall 0.834 pooled, against 0.956 / 0.736 for code-review-graph through its adapter and 0.708 / 0.506 for codegraph. It builds a 38,258-file repository in 499.6 s, and `impact` on a 1.29M-edge graph answers in 2.5 s; the tables below carry the caveats. Data: [`accuracy.json`](docs/assets/accuracy.json), [`scale.json`](docs/assets/scale.json); parity report: [engine parity](docs/reports/2026-10-12-engine-parity.md).

<details>
<summary><b>Call edges against a hand-labelled gold standard</b></summary>

The gold: 150 call sites per project (750 in all) drawn at random from each project's own source, labelled by two readers
who worked independently under one rubric (both are language-model agents; none was run blind to the engines). `final` keeps
only the rows both agree on. How the gold is made: [`fixtures/gold/README.md`](fixtures/gold/README.md). Precision is over
answered sites, recall over repo-target sites (shown in brackets). Kappa is Cohen's kappa on the call target between the two
readers.

| Project (sites) | Reader kappa | CompareGraph P / R | code-review-graph via adapter P / R | codegraph P / R |
|---|---|---|---|---|
| graphmind (48) | 0.98 | 0.973 / 0.750 | 0.963 / 0.542 | 0.650 / 0.813 |
| srclight (50) | 0.96 | 1.000 / 0.780 | 1.000 / 0.740 | 1.000 / 0.320 |
| code-review-graph (53) | 1.00 | 1.000 / 0.925 | 1.000 / 1.000 | 0.913 / 0.396 |
| hono (36) | 0.89 | 1.000 / 0.667 | 0.880 / 0.611 | none answered / 0.000 |
| caddy (48) | 0.92 | 1.000 / 1.000 | 0.897 / 0.729 | 0.623 / 0.896 |
| **pooled (235)** | **0.95** | **0.995 / 0.834** | 0.956 / 0.736 | 0.708 / 0.506 |

Pooled counts: CompareGraph 196 correct of 197 answered, 196 of 235 sites; codegraph 119 of 168 answered, 119 of 235.
Sources: [`docs/reports/2026-10-12-engine-parity.md`](docs/reports/2026-10-12-engine-parity.md), sections "After Plan 6" and
"codegraph head-to-head"; kappa from "After Plan 5", inter-reader agreement (pooled `is_call` kappa 0.94).
Reproduce: `scripts/gold-score.sh <project-copy> fixtures/gold/<project>/calls.jsonl --binary <comparegraph>`,
`scripts/compare-engines.sh` (all engines), `scripts/h2h-codegraph.sh` (codegraph).

Read it with these limits. Sites per project are 36 to 53, so per-project noise is about 0.1. caddy 1.000 means "every
labelled site" (48 sites drawn before the Go work), and hono precision rests on 24 answered sites. codegraph is run in its
`--graph-only` mode through one `get_callees` call per site; where it lists several same-named targets our scorer counts the
site correct if the true one is among them. On hono none of its sites is answered, because the tightest node it finds there
is an anonymous arrow function with no call edges; a lookup through the nearest named ancestor was not run. The floors in
`fixtures/gold/FLOORS.json` are asserted by `crates/comparegraph/tests/gold.rs` and are only ever raised.

</details>

<details>
<summary><b>Build and query time</b></summary>

The numbers are in [`docs/assets/scale.json`](docs/assets/scale.json), from the [proof report](docs/reports/2026-10-13-proof-on-a-real-product.md) (last section) and the [Plan 6 report](docs/reports/2026-10-13-plan-6-recall-and-scale.md).

| Measure | Result | Source section |
|---|---|---|
| Cold build, five study projects | 0.8 s to 6.4 s each; vs codegraph ours : codegraph time 0.50 to 1.29 on four projects and 5.12 on hono, after excluding codegraph's fixed 12 s embedding-model load | head-to-head |
| Cold build vs code-review-graph | 1.6x to 3.4x faster, ratios only (host load 37 to 73) | After Plan 5 |
| hermes-agent, 10,288 files | full 93.2 s; no-op rebuild 2.0 s; one-file edit 47.5 s; store hash equal to `--full` | After Plan 6, build time and scale |
| openclaw, 38,258 files | full 499.6 s (the 8 minute target was missed by 20 s); no-op 7.5 s; one-file edit 289.7 s; max RSS 3.54 GB | After Plan 6, build time and scale |
| Queries on the 1.29M-edge openclaw graph | `impact` 2.5 s, `traverse` 3.6 s, `dead-code` 1.6 s; 12 to 15 MB RSS | After Plan 6, query bounds |

Caveats from the reports: build times ran at load 6 to 15 on 40 cores, so read the ratios, not the seconds. The hermes-agent
build is 1.40x slower than at the end of Plan 6 lane B1, a regression that was measured and not diagnosed. Query bounds are one
hub symbol (3,156 callers), at defaults, one run each. A 4.4k-file private product monorepo builds in 103 s (53k nodes) and its three
harness comparators in 25 s, 81 s and 436 s ([proof report](docs/reports/2026-10-13-proof-on-a-real-product.md), last
section); the ranked `map` over 12 features takes 1.2 s on the product and 12.1 s on the 454k-node comparator.
Reproduce: `scripts/compare-engines.sh`, `scripts/h2h-codegraph.sh`, and `COMPAREGRAPH_PROFILE=1 comparegraph build <repo>`.

</details>

<details>
<summary><b>Overlap with code-review-graph (symbols and edges)</b></summary>

Jaccard over nodes and resolved edges, on three projects ([parity report](docs/reports/2026-10-12-engine-parity.md), "After the
review fixes"; symbols and extends from "After the precision and recall pass"):

| Measure | graphmind | srclight | code-review-graph |
|---|---|---|---|
| Symbols (function, method, class, type) | 0.946 | 0.988 | 0.939 |
| Calls, resolved | 0.713 | 0.969 | 0.963 |
| Imports, file to file | 0.647 | 0.904 | 0.901 |
| Tests (test to tested symbol) | 0.119 | 0.605 | 0.513 |
| Extends and implements | 0.938 | 0.667 | 0.730 |

Test links are the weak spot on all three projects. Reproduce: `scripts/compare-engines.sh`.

</details>

<details>
<summary><b>Conformance fixtures (reference engine)</b></summary>

`comparegraph conform reference` runs the golden fixtures in `fixtures/`; a provider below the floor (nodes 0.95, edges 0.85,
recall and precision) is refused. Output at this commit:

| Fixture | Node recall / precision | Edge recall / precision |
|---|---|---|
| go | 1.00 / 1.00 | 1.00 / 1.00 |
| java | 1.00 / 1.00 | 1.00 / 1.00 |
| python | 1.00 / 1.00 | 0.952 / 1.00 |
| rust | 1.00 / 1.00 | 1.00 / 1.00 |
| typescript | 1.00 / 1.00 | 0.955 / 1.00 |

Five fixtures are five small repositories: they prove the extractors against a hand-checked graph, not every language
feature.

</details>

<details>
<summary><b>Feature mapping gold</b></summary>

A second gold standard scores `map` (feature to code) and the graph-backed absent check: 30 features of
[`families/code-graph-tools/rows.md`](families/code-graph-tools/rows.md) against six study copies of code-graph tools, 180
pairs read by two independent readers, 121 agreed and 59 disagreements left out of the scores (13 agreed locations have no node in the engine graph) (method and kappa:
[`fixtures/gold-map/README.md`](fixtures/gold-map/README.md)). The ranking was tuned on three of the clones and measured once
on the other three; the held-out column is the honest number for a repository the tool has never seen.

| | precision@5 | recall@5 | note |
|---|---|---|---|
| `map`, held-out clones (CodeGraph, codanna, ripwire) | 0.038 | 0.149 | the number to read |
| `map`, tuning clones (graphmind, srclight, code-review-graph) | 0.161 | 0.523 | fitted |
| `map`, all six pooled | 0.113 | 0.393 | from 0.046 / 0.141 before the ranking |
| plain full-text OR search over the same terms, pooled | 0.046 | 0.141 | our own engine, no ranking |
| codegraph `symbol_search` on the same terms, pooled | 0.036 | 0.118 | scored by the same rules |
| absent check, pooled | 1.00 (1 call) | 0.05 (1 of 19) | never wrong, rarely speaks |

The target (held-out recall@5 at or above 0.50 at precision@5 0.30) is open: a gold location is among the first 200
candidates for only a third of the held-out features, because the store holds symbol names, paths and community keywords
and no doc text; the next lever is in the roadmap. `relate` bands are a known weak signal: repositories outside the family
still score above 0.5 ([`docs/decisions.md`](docs/decisions.md), "Plan 7 IMP"); until `relate` has been run, the matrix
reads `not run` for that clone and says so in `limitations[]` (`matrix --relate` scores the missing ones first). Sources:
[`docs/reports/2026-10-14-mapping-gold-first-measurement.md`](docs/reports/2026-10-14-mapping-gold-first-measurement.md) and
the parity report's "Feature-mapping baselines". Reproduce: `scripts/map-score.sh`, `scripts/map-baselines.sh`.

</details>

<details>
<summary><b>Answer size</b></summary>

For 30 features on six study copies, the `map` answers total 336 KB (about 84 k tokens, an estimate) against 106.1 MB of source
(about 26.5 M tokens): 316 to 1. They are ranked places to read, not verdicts (held-out recall@5 0.149, above), so the reader
still opens files. Method, per-clone numbers and the caveat: [`docs/reports/2026-10-14-answer-size.md`](docs/reports/2026-10-14-answer-size.md).
Reproduce: `scripts/answer-size.sh`, then `node scripts/readme-assets.mjs`.

</details>

## Languages

29 languages are parsed. Five are resolved deeply. Four have a measured gold standard. Read the tiers, not the headline.
Every grammar (32 ids: `tsx`, `jsx` and `mjs` count apart) has a fixture with a committed graph digest in
[`fixtures/languages/`](fixtures/languages/), so a grammar bump that changes any graph fails CI and is re-golded on purpose.

| Tier | Languages | What the engine extracts |
|---|---|---|
| **Parsed** (29) | `typescript` (+`tsx`), `javascript` (+`jsx`, `mjs`), `python`, `rust`, `go`, `java`, `ruby`, `php`, `swift`, `kotlin`, `dart`, `scala`, `c`, `cpp`, `csharp`, `objc`, `perl`, `r`, `bash`, `powershell`, `sql`, `yaml`, `toml`, `hcl`, `dockerfile`, `graphql`, `css`, `scss`, `html` | symbols, files, containment, imports, and the direct calls the extractor reports. Config and markup (`yaml` to `html`) yield symbols only; treat them as noise for comparison. |
| **Resolved** (5) | `typescript`/`javascript`, `python`, `rust`, `go`, `java` | adds imports resolved to files, declared types, typed receivers, barrel re-exports, inheritance (`extends`, `implements`), and test links; `go` has no inheritance edges by design |
| **Measured** | `typescript` (hono, graphmind, code-review-graph), `python` (srclight, code-review-graph), `rust` (graphmind), `go` (caddy) have a call-edge gold; all five resolved languages have a conformance fixture | the [gold table](#how-good-is-it); `java` has the fixture only |

<details>
<summary><b>Limits, known gaps and skipped files</b></summary>

The registry holds 32 identifiers (`tsx`, `jsx`, `mjs` count with their language). Unresolved languages bind a call only by
name, at confidence 0.5, and only inside the same language family. Known gaps: a Java `new T()` has no call site, a Rust trait
method and its impl share one qualified name, and Go calls on a method result, range variables and generics bind nothing yet
([Plan 7 candidates](docs/roadmap.md)). Skipped on every build: the directories
`node_modules`, `target`, `dist`, `build`, `.git`, `vendor`, `__pycache__`, `.venv`, `venv`; files that `.gitignore` or
`.ignore` exclude; minified files. Skips are counted in the run's `limitations`.

<!-- crates/comparegraph/src/providers/reference/walker.rs language_for (29 languages, 32 ids); resolve.rs (ts/js, python, rust, go contexts), module_ctx.rs and decl_types (java); inherit.rs -->

</details>

---

## Agents, platforms, uninstall

`comparegraph setup` writes the entry; `comparegraph doctor` reports each client's state (`aligned`, `stale`, `conflict`,
`missing`, `unverified`, `plugin`). `--client all` acts only on clients that look installed. `plugin`: left to the Claude Code plugin when `comparegraph@comparegraph` is enabled and `--client all` is used; name `--client claude` to write anyway. A bare `comparegraph` command that resolves on `PATH` to the registered binary counts as aligned. `setup --apply` is additive and leaves a
backup named `<file>.bak-<unix-seconds>`; a differing entry is left alone unless you pass `--force`.

`setup` also writes a rules block into the agent's instruction file and, for Claude Code, a `SessionStart` hook; [Usage](docs/usage.md#the-rules-block-and-the-hook) has the details.

<details>
<summary><b>The twelve clients, their files and what to remove</b></summary>

| Agent | `--client` | Config (user / project) | Rules file | Remove on uninstall |
|---|---|---|---|---|
| Claude Code | `claude` | `~/.claude.json` / `.mcp.json` | `CLAUDE.md` | `mcpServers.comparegraph` |
| Codex | `codex` | `~/.codex/config.toml` / `.codex/config.toml` | `AGENTS.md` | the `[mcp_servers.comparegraph]` table |
| Cursor | `cursor --scope project` | `.cursor/mcp.json` (user scope unverified, skipped) | `AGENTS.md` | `mcpServers.comparegraph` |
| Gemini CLI | `gemini` | `~/.gemini/settings.json` / `.gemini/settings.json` | `GEMINI.md` | `mcpServers.comparegraph` |
| OpenCode | `opencode` | `~/.config/opencode/opencode.json` / `opencode.json` | `AGENTS.md` | `mcp.comparegraph` |
| Hermes | `hermes` | `~/.hermes/config.yaml` (no project scope) | `AGENTS.md` | `mcp_servers.comparegraph` |
| Windsurf | `windsurf` | `~/.codeium/windsurf/mcp_config.json` (no project scope) | `AGENTS.md` | `mcpServers.comparegraph` |
| Antigravity | `antigravity` | `~/.gemini/antigravity/mcp_config.json` (no project scope) | `GEMINI.md` | `mcpServers.comparegraph` |
| Kiro | `kiro --scope project` | `.kiro/settings/mcp.json` (no user scope) | `AGENTS.md` | `mcpServers.comparegraph` |
| GitHub Copilot (VS Code) | `copilot --scope project` | `.vscode/mcp.json` (no user scope) | `.github/instructions/comparegraph.instructions.md` | `servers.comparegraph` |
| GitHub Copilot CLI | `copilot-cli` | `~/.copilot/mcp-config.json` (no project scope) | `AGENTS.md` | `mcpServers.comparegraph` |
| Qwen Code | `qwen` | `~/.qwen/settings.json` (no project scope) | `GEMINI.md` | `mcpServers.comparegraph` |

To uninstall the rules block, delete the lines from `<!-- comparegraph -->` to `<!-- /comparegraph -->`; to uninstall the
hook, delete the `SessionStart` entry whose command is `comparegraph doctor --brief`.

</details>

Platforms: every release builds linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64 on their own runners and
ships each as a release asset listed in `SHA256SUMS`; the Homebrew tap follows the release. The test suite runs on
linux-x64 only. Anywhere Rust 1.85+ runs, build from source. Local only: the engine makes no network call (how to check it yourself, and what is not yet
enforced: [FAQ](docs/faq.md#is-my-code-sent-anywhere)), the MCP server speaks over stdio, the store is one SQLite file you own.

Uninstall: remove the entry above (in Claude Code with the plugin, `/plugin uninstall comparegraph`), then delete the
binary (`~/.local/bin/comparegraph`, `brew uninstall comparegraph` or `cargo uninstall comparegraph`), and
`rm -r .comparegraph` in each workspace.

---

## FAQ and troubleshooting

- [FAQ](docs/faq.md): how it differs from code-review-graph and codegraph (and what they have that it does not), whether it uses a model (no), whether it adopts code for you (no), why some call edges are 0.5, whether it is free and who supports it, how to check that it sends nothing, what it does with a repository you do not trust, and what it does not do.
- [Troubleshooting](docs/troubleshooting.md): twelve symptoms with their causes, from `no workspace` and a refused `none` claim to a silent session-start hook.
- Start with `comparegraph doctor`: it reports the store, every provider and each client's registration.

## Roadmap

Nothing below exists yet, and the maintainer decides the order. Full list with the measurement behind each item: [`docs/roadmap.md`](docs/roadmap.md).

- Next measured lever: a text channel in the store (doc-comment and signature tokens) and per-family synonyms, for `map` on unseen clones.
- Port-kit export for an adopted feature; feature stats export; claim import and `family import/export`.
- Graph-parity queries, a C/C++/C# resolver, a per-file analysis cache, more clients (Zed, Continue).

---

## Documentation

| Document | What it is |
|---|---|
| [`docs/reports/README.md`](docs/reports/README.md) | The index of every measurement, with its verdict and status |
| [`docs/dev/scripts.md`](docs/dev/scripts.md) | Which script reproduces which number |
| [`docs/dev/release.md`](docs/dev/release.md) | How a release is cut: the tag, the workflow, the registry entry, the tap, what to check after |
| [`docs/dev/plugin-protocol.md`](docs/dev/plugin-protocol.md) | The JSON-lines protocol for external engines, limits, conformance, a 25-line example |
| [`docs/dev/pid-namespaces.md`](docs/dev/pid-namespaces.md) | Why tests run in a PID namespace and how to enable it |
| [`docs/dev/language-fixtures.md`](docs/dev/language-fixtures.md) | One fixture per grammar, the committed digests, how to re-gold after a grammar bump |
| [`docs/usage.md`](docs/usage.md) | What you get, configuration, the vault, library usage |
| [`docs/commands.md`](docs/commands.md) | The CLI reference |
| [`docs/mcp-tools.md`](docs/mcp-tools.md) | The 67 MCP tools |
| [`docs/faq.md`](docs/faq.md), [`docs/troubleshooting.md`](docs/troubleshooting.md) | Questions and fixes |
| [`docs/catalog.json`](docs/catalog.json) | The 67 MCP tools and 25 error codes, generated and CI-checked |
| [`docs/decisions.md`](docs/decisions.md) | Every provisional choice, the alternative, and what would change it |
| [`docs/design.md`](docs/design.md) | The design |
| [`docs/roadmap.md`](docs/roadmap.md) | What comes next and what each plan left behind, with the measurement behind every item |
| [`docs/THIRD_PARTY_NOTICES.md`](docs/THIRD_PARTY_NOTICES.md) | Origin and licence of adapted code |
| [`skills/`](skills) | The seven method skills |
| [`fixtures/gold/README.md`](fixtures/gold/README.md) | How the call-edge gold is drawn and labelled |
| [`fixtures/gold-map/README.md`](fixtures/gold-map/README.md) | How the feature-mapping gold is made |
| [`families/`](families) | The example pack and the 30-feature code-graph-tools pack |
| [`CHANGELOG.md`](CHANGELOG.md) | Changes by release |
| [`CONTRIBUTING.md`](CONTRIBUTING.md), [`AGENTS.md`](AGENTS.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) | Contributing: rings, invariants, the never-list |

---

## Contributing, licence, third-party code

Security reports go to support@massrelay.ai or a private advisory ([`SECURITY.md`](SECURITY.md)); conduct reports to the
same address ([`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)).

Read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`AGENTS.md`](AGENTS.md) first. A bug fix starts with a failing test, extraction
changes extend a conformance fixture, and no model or network call enters the engine. CI runs clippy, the suites, the
conformance and language digests, and `cargo-deny` (licences, advisories, sources; [`deny.toml`](deny.toml)). The vendored parser layer comes from
graphmind (MIT); see [`docs/THIRD_PARTY_NOTICES.md`](docs/THIRD_PARTY_NOTICES.md). Licence: Apache-2.0, see [`LICENSE`](LICENSE).
