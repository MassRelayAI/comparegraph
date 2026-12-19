# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]
### Added
- Parity on every level (docs/dev/evidence-model.md): fact sets combine across sources (latest per source, per cell the most recent observation, conflicts listed; `--latest-only` keeps the old reading; `fact-import/1` takes a `source_id`); a fact may carry `viewport`, `state`, `variant` (one cell each), `position` {region, column, order, fold}, an authored `status` and `reason` (also read from a note `status:<word>; reason`); a facet `rules` whose facts need a source; `facts query` (reading order, filters by key, viewport, state, variant, region, value), `facts changes --since DATE|rN|item:OTHER`, `facts register A B [--out DIR]` (CSV and markdown, GENERATED), `facts deliberate --from FILE` (`parity-deliberate/1`, statuses deliberate, later, ours_extra); `compare` filters by key, viewport, state, variant and status and shows both positions; `checks import-rea --viewport V`, and REA imports write the header's link targets (`banner.targets`, `banner.links`). MCP: `comparegraph_facts_query`, `comparegraph_facts_changes`, `comparegraph_facts_register` (67 tools). Test: `crates/scoregraph/tests/parity.rs`.
### Fixed
- The `scoregraph` and `comparegraph` command lines run on a thread with a 16/32 MiB stack: an unoptimised Windows build overflowed the 1 MiB main thread while parsing the command line or building the MCP tool table.
- Page types and page anatomy: `facts page-type --pattern P --type T [--item I] --by W` (and `facts page-types`) maps URL patterns (`*` = any run) to a page type (home, category, event, market-binary, market-multi, market-ladder, market-timed, sports-game, search, leaderboard, profile) in `reviews/facts/page-types.jsonl`; `checks import-rea` (or `--page-type T`) then keys that page's facts `<type>.<fact>`, so a reference's `/event/...` page and our `/item/...` page align; untyped pages keep `<page>.<viewport>.` keys. A new facet `anatomy` holds, per page type, the ordered sections (title, chance, chart, outcomes, markets, ticket, order-book, rules, context, comments, holders, positions, activity, faq, related, perps; tabs of one group as `rules|context`), each section `present` (absence `derived`, never `observed`) and the properties the accessibility tree shows (range pills and default, axis ticks, legend, ticket sides, outcomes, presets, action, order types and landmark, rules control and default tab, comment composer, sort, count, Post disabled when empty, FAQ questions). `compare --facet anatomy` and `gaps --facets` add a per-type summary: both orders, only theirs / only ours, order differences, differing properties, and deliberate notes; `facts deliberate` keys may hold `*` (`*.order-book.present`), and a deliberate section's properties are kept with it. Module `crates/comparegraph-score/src/anatomy.rs`; test `crates/scoregraph/tests/anatomy.rs`.
- REA as an optional evidence provider beside the built-in driver: `checks import-rea BUNDLE (--item I | --origin ORIGIN=ITEM ...) --by W [--page P] [--round N|next] [--rea-version V] [--rerun] [--dry-run]` reads a REA evidence bundle (`export_evidence_bundle`, `evidence_format` 2) into `nav` and `layout` fact sets whose evidence is REA's own `ev_` id (`rea:ev_...`), with REA's authority, confidence and limitations; a manifest (`rea-import/1`, `reviews/evidence/rea/<sha256>-<item>.json`) records the REA version, the format, the bundle's sha256 and, per record, whether it was mapped and why not. A session that captured several sites is split by `--origin`; a record of an unassigned origin, and an earlier inspection of the same subject, page and viewport, are listed unmapped with the reason. An unknown `evidence_format` is refused by name. Fixture: a synthetic demo-shop bundle in the REA 7.2.0 record structure (`fixtures/rea`; raw exports are trimmed by `fixtures/rea/trim.mjs`); test `crates/scoregraph/tests/rea_import.rs`. The built-in driver stays the default and is frozen (bug fixes only).
- `doctor` answers `evidence_providers`: the built-in driver, and REA found or not (`COMPAREGRAPH_REA`, else `rea` on PATH) with its version and the version tested (7.2.0).
- Check runs (CG2): `checks run SPEC --round N|next --by W` spawns the spec's driver, stores the evidence and records a run of the spec's rubric scored by the spec's bands; `checks record SPEC --measured DIR` records a bundle measured elsewhere. Specs are `check-spec/1`, bundles `check-measured/1`. The driver `tools/checks/measure.mjs` (Playwright, headless) measures type sizes, colours, the 4 px grid, radii, shadows, WCAG contrast, button contrast, background chroma, px to the first market, bands above it, in-view, tap targets under 24 px, image slots and counts, runs scripted flows with tap counts, and reads stored-capture subjects. Tests: `node --test tools/checks/measure.test.mjs`.
- Evidence store: content-addressed blobs (`reviews/evidence/blobs/`), a manifest per run (`evidence-run/1`), per cell a description, value, crop and HTML snippet with time, sha, viewport, theme, round and tool version; per context a page shot; page HTML with `--keep-html`. `evidence show RUN|RUBRIC [--item] [--dimension]`, `evidence prune --keep-rounds N [--apply]`.
- Agent queries: `status`, `overview`, `diff --round A B`, `gaps --top N [--facets]`, `history ITEM`, all with `--json`, and as MCP tools with `compare`, `facts list`, `snapshot list|diff` (64 tools).
- Subject facts (`fact-set/1`, `fact-import/1`): `facts import|list|deliberate`, `compare A B --facet nav|tokens|layout|cards|flows|shapes`; check runs record nav, layout, cards, tokens and flows facts of live pages with their evidence.
- Replayable web snapshots (`web-snapshot/1`): a spec subject with `"snapshot": true` keeps the page as a HAR blob with a manifest; `"replay": true` measures it again offline; `snapshot list`, `snapshot diff` (changed / same / unknown).
- Rubrics: an optional `weight` column and a `category:` front-matter field, kind `mixed`. Runs: a `value` column (a cell with a value and no score is `measured`), `file:`, `url:` and `evidence:` references, `--rerun` (a `-v2` that supersedes, never an overwrite), `--only-listed`, `--label` (a run of files with no repo). `reviews/items.csv` gives item descriptions and former names.
- The evidence model follows REA (MIT, morluto/rea a016743; ideas only): `evidence_id`, provider/operation/parameters, `predicate_type`, confidence, authority, limitations, evidence links, presence, `reproduce`, `parent_evidence_id`. Ports: `checks.rs`, `facts.rs`, `evidence.rs` (`src/domain/evidence.ts`, `src/domain/artifactComparison.ts`, `src/server/EvidenceMcpServerCore.ts`, `src/application/investigation/EvidenceLedger.ts`); `snapshot.rs` (`src/application/environment/environmentBuild.ts`, `environmentSource.ts`, `environmentCompare.ts`, `docs/agent-environments.md`); `tools/checks/measure.mjs` (`src/application/WebRuntimeService.ts`, `src/browser/CdpPageCapture.ts`, `src/browser/CdpCaptureCompleteness.ts`). Table with lines in the README.
- `ui from-design`: turns the design copies of a ui root (`ui/<product>/design/*.json`, from `tools/ui/design-capture.mjs`) into ui-evidence/1 files, so `ui products|screens|show|diff|matrix|system|nav-diff ...` read a capture; metrics E1..E14 are written unmeasured (value null), layout and style are derived, a loading screen is filed as `loading-skeleton`, the screenshots are copied. `--out`, `--product`, `--version`, `--state`, `--dry-run`.
- `ui structure` always answers `structureChecks` as a list (never null), with `structureChecksNote` saying why nothing was judged, and `--archetype A` (also over MCP). New checks: the **market-screen** archetype (outcome price buttons, chart, order ticket, positions; built-in structure limits; inferred when a page shows price buttons and a chart), **phone checks** at 767px and under (`tapTargets` of at least 44px, `chromeShare` of the viewport at most 0.25, `horizontalOverflow`), and a **colour-vision check** (`colourVision:deuteranopia|protanopia:yes/no`, Machado 2009 simulation of paired colours, passes at WCAG non-text contrast 3:1 or CIE76 delta E 30).
- `ui structure` limitations `capture_truncated` (kept of total, dropped), `capture_still_loading` and `capture_warning`, from the capture itself and from the nodes (a "Loading..." label, a progress bar, a page with almost no text).
- `tools/ui/design-capture.mjs`: `--wait-for SELECTOR` (repeatable), `--wait-for-text`, `--wait-ms`, `--wait-until`, `--timeout`, `--loading-timeout` (a "still loading" detector in the page and on the nodes, polled until it clears), `--max-nodes`, `--executable-path`, `--fail-on-warning`; resolves `playwright` or `playwright-core`; warnings go to stderr and into the file (`warnings`, `loading`); sideways scrollers are marked `scrollX`. Tests: `node --test tools/ui/design-capture.test.mjs`.
- `reviews import --captures DIR` / `scoregraph score --captures DIR`: a review from capture files alone (no registered repo, clone, commit or .comparegraph store). Evidence is `capture:FILE#selector` (`@N`, `tag#id`, `tag@role`, `tag`; several matches are listed as candidates, never guessed); the run is pinned to the sha256 of the captures it cites (`captures:<hex>`); `reviews check --ui-root DIR` reads them again. `reviews rubric add` works without a workspace.
- `tools/ui/design-capture.mjs --ignore-loading SELECTOR` (repeatable): an element (an XP bar, a decorative skeleton) that never counts as a loading sign, in the page and on the nodes.
- `reviews import` / `scoregraph score`: a `note` column (the cell's prose; the evidence cell then only cites), `--juror` defaults to `--by`, and an `evidence` cell holding `capture:FILE#selector` (or another `kind:` token) is stored as a cited reference. `reviews rubric --help` documents the front matter (`scale_min`, `scale_max`, `target` ...).
- Colour-vision checks read `lab(...)` colours.
- `comparegraph score ARGS` (also `comparegraph scoregraph ARGS`) is the scoregraph command line run in process, so an install of `comparegraph` alone scores a round: `comparegraph score score FILE --captures DIR --rubric R --by W` (`comparegraph score --help` lists the verbs). `--root` before the word travels with it.
- `ui system` with no 1440x900 capture derives from the widest desktop capture (1024 css px or more) and says which in `viewport_not_default` and `system_derived`; a phone is never stood in for a desktop.
- `ui structure-diff --pair OURS=THEIRS` (repeatable) pairs differently named screens; captures are paired by width class (phone up to 767, tablet 768-1023, desktop 1024 and up), each row carries `pairing` and `widthDelta`, and `viewport_width_differs` says when the widths are not equal (1440 against 1280). `onlyRef` lists what no pair used.
- `ui colour-vision FILE --pair SEL_A SEL_B`: two controls' fills and inks (the effective fill, as in the market-screen check) under normal sight, protanopia and deuteranopia: deltaE, contrast, pass, and each ink's contrast on its fill.
- `tools/ui/design-capture.mjs`: `--fill SELECTOR=VALUE` and `--click SELECTOR` (repeatable; fills, then clicks in order, before the snapshot; the file records `actions`, a target that is missing is a warning); nodes carry `class`, `testid` (`data-testid`) and `label` (`aria-label`, 60 characters) beside `id` and `role`.
- `capture:FILE#selector` resolves by `#id`, `.class`, `[data-testid=x]`, `[role=x]`, `[aria-label=x]`, `text:WORD`, `tag`, `tag#id`, `tag@role`, a bare test id, id, class or role, or `@N`. `reviews import` / `scoregraph score` answer `capture_refs` per run: for each cell and cited capture, `resolved_by` (`selector` or `@N`), what the selector `matched`, the node, and whether its words overlap the note (`subject`: `overlap`, `no_overlap`, `no_note`). `--dry-run` (already there) writes nothing and reports the same.
### Fixed
- `backup` failed on Windows with "Access is denied" on its `.partial` file: it flushed the copy through a read-only handle (`FlushFileBuffers` needs write access). It opens it for writing (`application/backup.rs` `sync_file`); the store_backup and ref_minors tests that were red on Windows pass.
- A fact not observed on one side or both compared as `only_a` or `same`; it is `unknown`.
- `tools/ui/design-capture.mjs` ran `main` only when its own file name ended in `design-capture.mjs`: a renamed copy printed nothing. It compares `import.meta.url` with the real path of `process.argv[1]`.
- `tools/ui/design-capture.mjs --cdp` with several `--viewport` exits when it is done (the browser connection is closed) instead of hanging.
- A populated page was filed as `loading-skeleton` because of a real `role=progressbar` (an XP bar) or a decorative skeleton: a loading sign now counts only when the main content is absent (fewer than a dozen text elements, or fewer than six and no heading), in the capture tool, `ui from-design` and `ui structure`.
- The yes/no (buy/sell ...) colour-vision check read the text colour of a `dt` "Yes"/"No" (white on white, delta E 0). It now reads the paired controls (button, tab, radio): the fill (nearest opaque background hugging the control), else the border, else the label colour (translucent text over its background).
- `outcomePriceButtons` found no `Buy Yes 19c` / `Yes 37c` button whose words sit in child spans, and `orderTicket` needed a region named like one: the button label is read through its children, and a ticket is a box (not a page-wide band) holding an amount input and a Buy/Sell/Trade-like button. The ticket's column is not counted in `contentColumns` of a market screen.
- A fixed box docked to the bottom that is `aria-modal` or sits over a dimmed full-viewport backdrop is a sheet, not the bottom navigation (a sign-up sheet with three links was read as a tab bar).

## [0.1.6] - 2026-12-10

### Added
- One scoring code path for both binaries: `comparegraph reviews next|gate|index|rules selftest|rules eval` give the same answers and exit codes as `scoregraph next|gate|index|rules ...` (`tests/score_parity.rs` holds every verb equal).
- `decision add` / `decisions` (`decision/1`, ported from scoregraph v0): the one recorded way to loosen a rubric or a rule. A decision names who, why and what it binds to (a head rubric by name and sha256, or a rule's versions); the gate honours it only when its digest is in the hash-chained action log, and an allowed loosening warns instead of exiting 13. Both binaries (`comparegraph reviews decision add`).
- PII redaction (ported from scoregraph v0): an email, a phone number or a long digit run in a note, a finding title, the model or a feedback record refuses the write unless `--redact` (hashed placeholders, salted by `SCOREGRAPH_REDACT_SALT`); `export` refuses runs that hold one; `privacy-check` scans a repository for deny-listed words (stored as hashes), machine paths and real emails.
- `feedback add|list` and `rules draft|accept` (ported from scoregraph v0): `feedback/1` intake into `reviews/feedback.jsonl`, and a rule accepted only red first: its self-test fails red and passes green, it fails on the product's facts today, and a looser new version needs a decision.
- `reviews`: record a juror's scored review (rubric, run, score cells with evidence checked at the run's commit) from CSV, and `reviews gap` lists the cells below target. The engine records scores; it never produces one.
- `reviews check` and more reference kinds (slice 2): every run is re-checked against its pins, rubric hash and the clone (`test:`, `commit:`, `ui:`, `blob:`, `screen:`, `attach:` as well as paths), cells whose cited span changed are listed as `aged_cells`, a sidecar `FILE.review.json` fills the run fields, and a bare file name in evidence prose is no longer taken as a reference.
- `reviews findings`, `reviews trend` and markdown import (slice 3): findings with a stable id and their status across rounds, scores over time, and a `.md` review (front matter and a table) read like the CSV. Findings marked fixed must name a commit in the run's history.
- `reviews gap --gate advisory|enforce [--baseline FILE]` and `reviews export csv|json|md` (slice 4): a gate that fails on cells below target or only on new or lower ones, and an export that imports back to the same cells and findings.
- `scorecard --registry FILE`: per product surface of a surface registry (`id,product,kind,paths[,rubrics,items,note]`, kinds web, native, site, console, api, desktop, extension), the latest claims placed on it by their cited paths (the longest path prefix wins), counted by surface tag and by the verdict the surface rule gives (only `real` is `has`), beside the latest scored review of each rubric it names; `--features` lists each placed claim, `--surface` one surface. Reads only; also an MCP tool. Reviews still never change a verdict.
- `scorecard --lifecycle FILE`: a lifecycle CSV (`paths,surface,status,cap[,since,decision,evidence]`; status `active|legacy|parked|retired|mock`, cap `real|sample|mockup`, longest prefix wins) adds `status`, `cap` and `since` per surface and `by_verdict_capped` beside `by_verdict`: a claim takes the lowest cap among its cited paths in its own layer (backend `api`; web `web|console|site|desktop|extension`; phone `native`), and a `sample` cap makes `has` read `partial`, a `mockup` cap reads `none`. Also an MCP argument.

- `scoregraph`, a second binary of this workspace: the scoring verbs alone (`repo add`, `rubric add`, `score`, `runs`, `show`, `gap`, `findings`, `next`, `trend`, `gate`, `check`, `index`, `export`, `rules selftest|eval`), with no comparing code linked. `next` names the dimension furthest under its target and its cells to fix; `gate --base RUN --head RUN` refuses a drop beyond the base's noise (11), a cell fallen under its target (10), a cell no longer scored (12) and a loosened rubric (13); `rules selftest` refuses a `rule/1` that does not fail its red fixture and pass its green one. The rule format, the noise band and the gate are ported from scoregraph v0.

### Changed
- The crate is now a workspace of four packages: `comparegraph-core` (store, action log, git reads, errors), `comparegraph-score` (rubrics, rounds, findings, gates, rules), `scoregraph` and `comparegraph`. The `comparegraph` commands and their output are unchanged; `comparegraph::store`, `::domain::review` and the other moved modules keep their paths.
- `matrix::effective_verdict` takes the cap as a third argument (`None` keeps the old rule); `matrix` and `parity` pass `None` for now.

## [0.1.5] - 2026-12-04

### Added
- `surfaces`: each screen found in code and in imported captures, where it exists (web, phone-ios, phone-android), buttons present on one phone only, shared view models shown on one platform only, and screens that call no route (UI only). Also an MCP tool.
- `a11y-import`: Maestro `hierarchy` JSON, Android `uiautomator dump` XML and iOS XCUITest `debugDescription` text read into a `ui-a11y/1` phone capture (roles, labels, bounds). Import only.
- The reference provider writes `screen` nodes (`screen:<framework>:<name>`) and `navigates_to` edges for expo-router, Next, React Router, React Navigation, SwiftUI and Jetpack Compose, and `renders` edges from a screen to the shared Kotlin view model it names (a class extending `ViewModel`, or `*ViewModel` under `commonMain`). Confidence follows routes: a name or path literal matched across the repo is 0.5; a SwiftUI type resolved in the same file is 1.0.

## [0.1.4] - 2026-12-03

### Changed
- A dry run never creates or migrates the store: `claim --batch --dry-run` and `claim --reanchor --dry-run` refuse a missing or older store naming the step; `family add --dry-run` opens it read-only (CG-2 round 2).
- `--expect` is also refused when every non-blank line of the cited file matches it (CG-2 round 2).
- `--expect` refuses a vacuous pattern (empty, or one that matches every line such as `.*`) (CG-2).
- A closed stdout (`comparegraph claims | head -1`) ends quietly with exit 0 instead of panicking (CG-2).
- `check` verifies each citation location at the git commit its claim's run read (objects, one `git cat-file --batch` per clone), never the clone's working HEAD: a moved HEAD is no longer `clone_unavailable`; a cited commit missing from the clone is `clone_unavailable` with reason `commit_unavailable`. New report fields `cited_commit_differs_from_head`, `unpinned_runs`, `unpinned_locations`. `claim` hashes at that commit too and refuses a file with uncommitted changes (CG-1, D451).
- `ui`: accepts `net.readOnly {mode, blocked[]}` from the probe; `ui show` prints the blocked count. `--version` prints `0.1.3+<short git sha>`.

### Added
- Surface tag and layer on a claim: `claim --surface real|sample|mockup|missing --layer backend|web|phone` (batch: `surface`, `layer`). Each layer is its own series (a claim supersedes only its repo, feature and layer), both fields are stored, shown by `claims`, exported (`claims.csv`, JSON) and read by `matrix`, where only `real` counts as `has` (`sample` reads `partial`, `mockup` and `missing` read `none`). Older claims have neither and read as before.
- `matrix --layer backend|web|phone` and `parity <FAMILY> [--repo R]` (MCP `comparegraph_parity`, 45 tools now): web against phone per feature for one clone, `same` / `web_ahead` / `phone_ahead` with counts.
- Cross-language route edges: axum, express and fastapi route registrations become `route` nodes, client calls (`fetch`, `api.get(..)`, `get<T>(..)` helpers) become `calls_route` edges, and a named handler gets `routes_to`. `impact` and `traverse` follow them; `dead-code` no longer lists a handler a route names and returns `routes_without_client`; `entry-points` lists route nodes. See `docs/commands.md`, "Route edges".
- UI structure (CMP-UI-1, `ui-design/1`, `ui-structure/1`): `ui structure` reads a product's design copies (`ui/<product>/design/*.json`: DOM boxes, computed styles, screenshot reference, completeness) as navigation placement, rail/sidebar/list/main/detail columns, master/detail, how details open, design tokens, a component inventory and the desktop-to-phone transitions of each screen; `ui structure-diff` compares two products' structure and transitions in words; `ui flow-map` renders the recorded walk (screen, action, next screen, captures attached) as mermaid and one HTML page. MCP: `comparegraph_ui_structure`, `_structure_diff`, `_flow_map`. Capture: `tools/ui/design-capture.mjs` (Playwright, DevTools DOM snapshot). Optional `structure` limits per archetype class in `archetypes.json`; E1..E14 are untouched and older captures load as before.
- `claim --reanchor` is one transaction (the located spans must hash the same as written), labels its result `inferred` with a `reanchored` limitation, and refuses a file-level citation (CG-2 round 2).
- `claim <repo> <feature> --reanchor --author X`: carry the live has/partial claim to the latest build by EXACT content hash (never by symbol name), kept only under the symbol it was cited in; writes a superseding claim, never rewrites the old one (CG-2, D452).
- `--expect-literal` (batch: `expect_literal`) matches `--expect` as text, not regex (CG-2).
- `--dry-run` for `claim --batch`, `claim --reanchor` and `family add`: report what would be written, write nothing (CG-2).
- `claim --batch` accepts `read_hits` as the old name of `hits_read`, with a warning and a `deprecated_field` limitation (CG-2).
- `backfill-head [--repo R] [--apply --by W]`: pin finished runs that recorded no git head to a commit, only when every cited location hashes as recorded there (`run.head_source = 'equivalent-by-hash'`, action log); dry run by default.
- `ui owners <screen>` and `ui screens-of <file>` (MCP `comparegraph_ui_owners`, `comparegraph_ui_screens_of`): join a registry screen to the files of the root repo's web app through the JSX route table, the page file and a depth-bounded render/import closure, and back. A screen with no route literal is `route_unmapped`, never guessed.

### Fixed
- The release workflow's MCP registry job waits until npm serves the version `server.json` names, instead of failing when it runs ahead of `publish-npm`.

## [0.1.3] - 2026-10-27
### Changed
- The npm scope is now `@massrelayai` (the wrapper `@massrelayai/comparegraph` and the five `@massrelayai/comparegraph-<platform>` packages), to match the GitHub organisation and the Homebrew tap. The earlier `@massrelay-ai/*` packages were removed from npm.

## [0.1.2] - 2026-10-27

### Fixed
- The npm package tests skip with a reason when no binary is built, instead of failing.

### Added
- `--root-map FROM=TO` (and `COMPAREGRAPH_ROOT_MAP`) re-roots the clone paths of a store copied to another machine; `doctor` lists registered clones missing on this machine as `unmapped_roots`. The stored rows are not changed.
- `add <path> --name <existing> --replace` re-points a registered repo at another checkout (claims and runs stay); the envelope reports `old_path`, `new_path` and the new `head`.
- `check` reports `stale_locations_superseded`: stale locations of superseded claims, counted apart and mentioned in `notes`.
- `claim ... none --searched <terms> --read-hits <qualified_name,…>` (batch `hits_read`, MCP `read_hits`): a none with candidates is accepted, as `observed`, when the top 10 ranked candidates that `absent-check --searched` returns (`read_set`) are named as read; candidates beyond the cap are recorded as a `read_capped` limitation; unread top candidates, names the search does not find and `--read-hits` without `--searched` are refused.
- `absent-check` returns `reason`: `hits`, `family words set aside: <words>` or `absent`.
- `crossbeam-epoch` 0.9.20 in `Cargo.lock` (RUSTSEC-2026-0204; the only lock change), so `cargo-deny` runs with no advisory ignored but the unmaintained Perl grammar.
- cargo-deny in CI (`deny.toml`): licence allowlist, advisories, bans and sources, run as the `deny` job on every push and pull request.
- Build provenance attestations on the release binaries and `SHA256SUMS` (`actions/attest-build-provenance`); verify with `gh attestation verify`.
- `matrix --relate` (MCP `relate: true`) scores the comparators that have no relatedness band before building the matrix; a clone without a band shows `relatedness: "not run"` and the envelope carries a limitation naming how many.
- `check` reports `unbuilt_claim_runs` and one problem per repo when claims cite a run that has no row or never finished building.
- `fixtures/languages/`: a fixture per language id (32) and a committed graph digest per language (`DIGESTS.json`), checked by `tests/languages.rs`; a grammar bump that changes the output is re-golded on purpose.
- `dependabot-automerge.yml`: a Dependabot patch or minor bump merges itself once CI is green on it; majors wait for the maintainer.
- `docs/assets/family.svg`: a family, its groups and features, six clones, 121 agreed cells from the mapping gold; `scripts/family-asset.mjs` derives its JSON.
- `docs/assets/accuracy.svg` and `scale.svg` (gold precision/recall per engine; files → nodes, edges, seconds), rendered from committed JSON by `scripts/readme-assets.mjs`.
- `scripts/answer-size.sh` and `docs/reports/2026-10-14-answer-size.md`: the size of what an agent reads (map answers for 30 features on six study copies) against the source it replaces; `docs/assets/cost.svg` rendered from `docs/assets/cost.json` by `scripts/readme-assets.mjs`, checked by a test.
- npm packaging: `@massrelay-ai/comparegraph` wraps the release binaries (five platform packages); published by `release.yml` once `NPM_PUBLISH` is set; `mcpName` for the MCP Registry.
- `server.json` lists the npm package (`registryType` npm, `runtimeHint` npx, positional `mcp`), so registry-aware clients can install the server; the README has the npm route and badge.
- `setup`/`doctor` state `plugin`: with the Claude Code plugin enabled, `--client all` leaves Claude Code's server and hook to the plugin.
- A bare `comparegraph` command that resolves on `PATH` to the registered binary reads as aligned.
- `setup` writes a CompareGraph rules block (between `<!-- comparegraph -->` markers) into the workspace's agent instruction file (only once `.comparegraph/` exists; otherwise the row is listed and skipped): `CLAUDE.md`, `AGENTS.md`, `GEMINI.md` or `.github/instructions/comparegraph.instructions.md`, one row per file. An older block is refreshed; a hand-edited one is a `conflict` unless `--force`. `--no-rules` skips it.
- `setup` registers a Claude Code `SessionStart` hook (`.claude/settings.json`, or `~/.claude/settings.json` at user scope) that runs `comparegraph doctor --brief`. `--no-hook` skips it.
- `doctor --brief`: plain text for the hook (nothing without a store; else the repo count and each detected client's registration, with a `--force` hint when one is stale or conflicting).
- `setup` and `doctor` know six more clients: Windsurf, Antigravity, Kiro, GitHub Copilot (VS Code), GitHub Copilot CLI and Qwen Code.
- `hooks/hooks.json`: the plugin ships the same session-start hook.

### Changed
- `absent-check` returns `read_set` (ranked, capped at 10, `--searched` optional) and `claim none --read-hits` is judged on that set; the 1000-hit refusal is gone.
- `family add` snapshots the pack under `.comparegraph/families/<name>/rows.md`, records its sha256 and source directory, and `definition_path` is workspace-relative; `check` reports `family_snapshots_missing`. A store imported earlier shows `snapshot_present: false` until `family add` is re-run.
- `build` prints the clone `path` it read and the `head` it found (and as its first `--progress` line).
- `check` counts stale locations of live claims only; those of superseded claims no longer make problems.
- The naming guard of `claim none --searched` also accepts the words of the feature's definition and counts-as-has text (minus stop words and family words); its refusal lists at most 15 words. The graph absent check keeps its term set.
- README in the inline style: centred HTML header with a doc-links row, rules between parts, a picture per part, numbers folded in details; CLI reference, MCP tools, configuration, vault, library usage, FAQ and troubleshooting moved to pages under `docs/` (`usage.md`, `commands.md`, `mcp-tools.md`, `faq.md`, `troubleshooting.md`).
- README front: centred header with platform and agent badges, Get started in four numbered steps with the other routes folded, Install merged into it; the cost illustration opens Why.
- README: Get started (three commands) and the cost illustration before Why; alternative install routes folded; the workflow diagram moved to How it works.
- README Install: A (recommended) / B / C per step; step 2 is `comparegraph setup --apply` for every agent found, the plugin, or the agent's own `mcp add` line.
- The install scripts hint `setup --apply`.
- `claim --batch` skips a row equal to the live claim (same run, verdict, author, note and locations): it writes nothing, reports `skipped: true` with the existing claim, and the summary gains `skipped`. An interrupted batch can be re-run without doubling its rows. `decide --batch` summaries report `skipped: 0`.
- `setup` and `doctor` rows carry `kind` (`config`, `rules` or `hook`; `doctor` also reports the `rules` and `hook` rows of detected clients); a `rules` row's `client` lists the clients that read the file, comma-joined.
- The `using-comparegraph` skill no longer points to npm for the binary.

### Fixed
- `search`, `absent-check --searched` and `claim none` looked up each matched node's community label by scanning the whole membership table (1.2 s for 455 matches on a 56k-node repo, minutes per row on larger clones); the index `community_member(node_id)` makes that a point lookup (3 ms), created on open for existing stores and pinned by a query-plan test.

## [0.1.1] - 2026-10-14

### Added
- `claim --batch <jsonl|->` and `decide --batch <jsonl|->`: many rows in one process, one store open and one transaction (a failing row writes nothing, the rest proceed); one envelope line per input row with its `line`, printed as each row is decided, then a `{rows, ok, failed, committed}` summary (an error envelope as the last line means nothing landed); exit 1 if any row failed. Store connections wait up to 5 s for a lock instead of failing at once.
- `--root` is global: it may follow the verb (`comparegraph repos --root ws`).
- `repos` takes `--limit` (default 50, maximum 500) and `--cursor`, and returns a `page`.
- `impact`, `tests-for` and `traverse` take `--limit` and `--cursor` (and the MCP tools `limit` and `cursor`).
- `build --progress` (or `COMPAREGRAPH_PROGRESS=1`) prints `[progress]` lines to stderr: one per 500 files parsed and one per pass.
- README: the `<group>.<slug>` feature-id rule in the families section.
- Family packs take an optional eighth column `synonyms` (comma-separated). They are terms of `map` and of the absent check, and `claim none --searched` accepts a synonym as naming the feature. Stored in a new `feature.synonyms` column, added to an existing store when it opens (schema version unchanged).
- `absent-check`: `data.common` and a `common=<terms>` note segment list the family words dropped from the check (a term in the term set of at least half of the family's features and of at least 4).

### Changed
- The absent check sets family words aside before deciding (see above): a hit on a remaining term refuses as before; zero hits with a family word set aside refuses too, naming the uncounted words (the absence is then the author's to record with `--searched`); a feature whose every term is a family word is refused ("every term of X is a family word in F (...); pass --searched with specific terms"). A graph-backed absence is recorded only when no term was set aside. The symbol channel counts every node whose name carries a term whatever its kind; a named kind feeds only the kinds channel. (A clone-frequency common-term rule and kinds scoping of the symbol channel were tried and withdrawn after review: both recorded a `none` on clones that have the feature.)
- `map` matches a short token (under 6 characters) only whole, or the longer is the shorter plus `s`, `es`, `ed`, `ing`, `er`, `ers`, `or`, `ors` (with a final `e` dropped before `ed`, `ing`, `er`, `ers`, a final `y` before `ies`, `ied`, `ier`): `multi` no longer matches `multiplier`, `task` still matches `tasks`. Longer tokens keep the prefix rule. Terms that were stop words only because of the old over-matching can now carry weight.
- `--pretty` is global like `--root`: both may come before or after the verb.
- `impact`, `tests-for` and `traverse` answer summary-first: `data.summary` (`total`, `truncated`, `max_nodes`, `by_hop`,
  `by_kind`), then `items` paged and ordered by `path_confidence` (high first), hop, name. `impact` no longer returns
  `by_hop[].nodes`; its `items` is the flat list with `hop` on each, and its `tests` list is capped at the page size with a
  `tests_capped` limitation when cut (`summary.tests_total` is always present). `total` and `truncated` stay at the top of `data`; `truncated` stays in `limitations[]`.

## [0.1.0] - 2026-10-13

The first public release.

### Added
- Core engine (Plan 1): register a clone, parse it with our own tree-sitter engine into the CompareGraph Graph (schema v1) in
  one SQLite file, verify it (locations resolve, deterministic builds, conformance against golden fixtures), export JSON.
- Surfaces (Plan 2): one response envelope for every verb, communities per run, full-text symbol search, `show` with code and
  licence lane, an Obsidian-style vault export, and an MCP stdio server over the read verbs. Deterministic; no LLM.
- Analysis layer (Plan 3): taxonomy packs (family, group, feature), corpus-seeded `family propose`, relatedness per clone and
  family, candidate mapping, claims with resolving citations, append-only adopt/reject/park decisions, and a comparison matrix
  with gaps and differentiators.
- Engine depth (Plan 4): inheritance and test edges, import-aware call resolution, multi-hop traversal, impact, related tests,
  entry points and dead-code candidates, incremental builds, more conformance languages, and a measured parity report
  against code-review-graph (`docs/reports/2026-10-12-engine-parity.md`).
- Plan 5: module-level calls with a file-node caller, declared return and field types, per-case `it:` test nodes, Python
  re-exports through `__init__`, no-op builds reuse the latest run, `setup`/`doctor` for six MCP clients,
  `export csv`, `catalog`, CI and release workflows, a gold standard of 150 labelled call sites per project under
  `fixtures/gold/`, and a proof on a real product.
- Plan 6, recall: a reusable gold scorer (`scripts/gold-score.sh`, `tests/gold.rs` with floors); TypeScript `describe` nodes,
  JSX element calls, class fields bound to functions as methods, class-method resolution through imports and `extends`, barrel
  re-exports followed, shadow-aware receivers; Go receiver methods through declared types, package-qualified calls through
  `go.mod`, same-package calls. Gold recall: TypeScript 0.31 → 0.67, Go 0.25 → 1.00, pooled 0.63 → 0.83 at precision 0.99.
- Plan 6, scale: indexed resolver lookups and a bounded thread pool for per-file analyses (store hash identical); incremental
  edges and communities proven hash-identical to a full build (fallbacks named in a limitation); bounded adjacency loading
  for `impact`, `traverse`, `tests-for`, `entry-points`, `dead-code` (flat memory on 434k nodes), with edge indexes added on
  open (traverse 1.7 s → 0.28 s on 1.3M edges); repeated limitations collapsed with a count; per-pass profiling with
  `COMPAREGRAPH_PROFILE=1`; `COMPAREGRAPH_THREADS`; every test binary runs in its own PID namespace where the host allows
  it (`tools/pidns-run.sh`).
- Plan 6, a second engine: the external plugin host over JSON lines (`docs/dev/plugin-protocol.md`), bounded reads and waits,
  validated plugin paths, process-group kill, a per-language conformance gate; `comparegraph-provider-crg` for
  code-review-graph and `build --providers a,b` with an agreement row per kind.
- Plan 7 lane 1: a feature-mapping gold standard (30 features, six clones, two readers, `fixtures/gold-map/` with floors and
  `scripts/map-score.sh`), feature-mapping baselines (`scripts/map-baselines.sh`), the graph-backed absent check
  (`absent-check`, and `claim ... none` without `--searched` runs it and records the channels), `map` ranking by idf-weighted
  terms with kind and graph priors (held-out precision@5 0.038 / recall@5 0.149, pooled 0.109 / 0.378 from 0.046 / 0.141),
  a `matched` field on map candidates, unit tests for the ranking, and `relate` counting a feature only when its top candidate
  is named for it.
- Documentation for the public repository: `docs/design.md`, `docs/decisions.md`, `docs/roadmap.md`, `docs/reports/README.md`,
  `docs/dev/` (plugin protocol, PID namespaces, scripts); plan files are no longer tracked.
- Claude Code plugin manifest and marketplace listing (`.claude-plugin/`), the `using-comparegraph` entry skill, and the
  contributor files (`AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`).
- Install routes, as the Rust tools in the field do it: `scripts/install.sh` and `install.ps1` fetch the release binary
  (linux-x64, linux-arm64, darwin-arm64, darwin-x64, win32-x64) and check it against `SHA256SUMS`; a Homebrew tap; the
  Claude Code plugin (`/plugin install comparegraph --marketplace massrelay-ai/comparegraph`) carries the skills and the
  MCP server over the installed binary; an MCP Registry manifest (`server.json`) published by the release workflow;
  `cargo install --locked` from source.

### Fixed
- A `kill -KILL -<pid>` shell-out in a test became `kill(-1)` on hosts with 7-digit pids (every process of the user);
  signals now go through `libc::kill` and `tests/no_kill_shellout.rs` forbids any kill shell-out.
- A name-only call target no longer binds at 1.0 through a shadowed import, a class without the method, a type alias or
  interface, a benchmark or example copy, or another file's data binding.

[Unreleased]: https://github.com/MassRelayAI/comparegraph/compare/v0.1.6...HEAD
[0.1.6]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.6
[0.1.5]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.5
[0.1.4]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.4
[0.1.3]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.3
[0.1.2]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.2
[0.1.1]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.1
[0.1.0]: https://github.com/MassRelayAI/comparegraph/releases/tag/v0.1.0
