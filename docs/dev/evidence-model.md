# The evidence model, after REA

Two things follow REA: the model of every record here (ideas, table below), and, since 2026-12-19, REA itself as an optional evidence provider ("Two evidence providers" below).

The store and its trace follow REA, Reverse Engineer Anything (MIT, Copyright (c) 2026 morluto, [github.com/morluto/rea](https://github.com/morluto/rea), read at a016743; the clone is never run). The ideas are ported; no REA file or line is copied. Citations are REA paths at that commit.

| REA concept | REA source | CompareGraph field |
|---|---|---|
| Content-addressed evidence id: `ev_` + sha256 of the canonical JSON | `src/domain/evidence.ts:100`, `:488` | `evidence_id` on every check cell, fact set and snapshot (`facts::content_id`: sorted keys; times and local paths left out) |
| Provenance: provider, operation, parameters, predicate type | `src/domain/evidence.ts:102-106` | manifest `driver`, `spec` (file and sha256), cell `parameters` (page, viewport, theme, selector), `predicate_type` (`cg.check-measure`, `cg.fact-set`, `cg.web-snapshot`) |
| Confidence `observed`, `derived`, `inferred` | `src/domain/evidence.ts:118` | cell and fact `confidence`: a value read off the page is observed, a banded score derived, an imported fact with no evidence inferred |
| Authority vocabulary | `src/domain/evidence.ts:74-76` | `authority`: own app `controlled-replay`, live reference `external-service`, stored capture `historical-reference`, a study's reading `analyst-inference` |
| Limitations as data | `src/domain/evidence.ts:121`; `src/application/SourceLimitations.ts:8` | `limitations[{code, detail}]` per cell, fact and snapshot (`rendered_page_only`, `stored_capture`, `replayed_snapshot`, `partial`, `not_observed`, `bodies_missing`) |
| Evidence links | `src/domain/evidence.ts:125` | `evidence_links` from a cell to its crop, snippet and page shot |
| Presence is classified, absence never inferred from silence | `src/domain/artifactComparison.ts:414` | fact `presence`: `present` or `unknown-coverage`; `compare` answers `unknown` |
| Recording a conclusion with its evidence | `src/server/EvidenceMcpServerCore.ts:551` (`recordEvidence`, calls `src/application/binary/BinarySessionRecords.ts:119`); the ledger `src/application/investigation/EvidenceLedger.ts:74` | `checks record` writes the run, the manifest and the fact sets together; a record with other content under the same id is refused, never overwritten |
| Reproducible command | the CLI each evidence is produced by | `reproduce` on every manifest, fact set and snapshot (`comparegraph checks run SPEC --round next --by W`) |
| Web runtime capture | `src/application/WebRuntimeService.ts:120` (from `observe` `:29` and `inspect` `:62`); `src/browser/CdpPageCapture.ts` | `tools/checks/measure.mjs`: rendered DOM, computed styles, landmark regions by tag and ARIA role, page shots |
| Capture completeness | `src/browser/CdpCaptureCompleteness.ts:32` | snapshot `complete` and `missing_bodies`; a driver error is a `partial` limitation, never a zero |
| Environment bundle: the capture kept whole, a manifest citing its records by request line and naming its parent | `docs/agent-environments.md` ("What a manifest is"); `src/application/environment/environmentBuild.ts:93`; parent check `src/application/environment/environmentSource.ts:468` | `web-snapshot/1`: the HAR blob, `entries[{method, url, status, mime, size, sha256}]`, `parent_evidence_id`; replay with Playwright `routeFromHAR` (`notFound: abort`) |
| Comparison that says `unknown` when coverage cannot support `unchanged` | `src/domain/browserScenarioNetworkComparison.ts`; `src/application/environment/environmentCompare.ts:104` | `snapshot diff`: `unknown` when a side lacks a body hash |

Not taken: REA's native, binary, decompiler, .NET, Android and Electron parts, its TypeScript runtime, and any site's code or assets. Reference pages are read as a logged-out visitor sees them; a flow may declare a quick-login step only for your own app.

## Two evidence providers: built-in and REA

Decided 2026-12-19: REA becomes an optional evidence provider beside the built-in one, the same pattern as the code-engine providers (`docs/dev/plugin-protocol.md`). Public users never need REA.

| | built-in (default) | REA (optional) |
|---|---|---|
| what runs | `tools/checks/measure.mjs`, spawned by `checks run SPEC` (Playwright, headless) | REA 7 (`rea-agents`, MCP or CLI), run by you or an agent |
| what CompareGraph reads | a `check-measured/1` bundle: `checks record SPEC --measured DIR` | a REA evidence bundle (`export_evidence_bundle`, `evidence_format` 2): `checks import-rea BUNDLE --item I --by W` |
| evidence store | CompareGraph's: content-addressed crops, snippets, page shots, HARs (`reviews/evidence/`) | REA's; CompareGraph keeps the fact sets and a manifest (`reviews/evidence/rea/<bundle sha256>-<item>.json`, `rea-import/1`) |
| evidence id | `ev_` + sha256 computed here | REA's own `ev_` id, cited as `rea:ev_...`, never recomputed |
| status | frozen: bug fixes only, no new capture features | grows with REA's releases |

**When to use which.** The built-in driver is the only one that measures how a page *looks*: computed styles, element geometry, type sizes, colours, the 4 px grid, radii, shadows, WCAG contrast, tap targets, px to the first content, element crops and trimmed snippets, all scored by a spec's bands. REA does not: its page capture asks Chrome for no computed styles and no rectangles (`src/browser/CdpPageCapture.ts:316-320`, `computedStyles: []`, `includeDOMRects: false`), and its own records say "REA does not scroll, evaluate JavaScript, or capture beyond the current viewport" (`capture_web_screenshot`, REA 7.2.0). Use REA, and prefer it, for what it does better: scripted flows (`capture_browser_scenario`), replayable captures and their diff (`export_environment_bundle`, `compare_web_captures`), the DOM, accessibility tree, network, scripts and storage of a page (`inspect_web_page`), and closed-site bundle, route and module analysis (`analyze_web_bundle`, `trace_web_module_imports`). The built-in snapshot (`"snapshot": true`), replay and flow runner still work and stay as they are.

**What `checks import-rea` derives.** From each `rea.web-page-inspection` record, under `PAGE.VIEWPORT.` keys as the built-in driver writes them (the page is the URL's last path segment or `--page`; the viewport comes from a `rea.web-screenshot` of the same URL): `layout` regions by ARIA role (header = banner, nav, main, aside = complementary, footer = contentinfo), heading names, title, DOM node count, the viewport; `nav` navigation count, each navigation's links, buttons and tabs by its accessible name, the banner's controls, tab lists, search. Every fact cites the inspection and the screenshot by REA's ids and carries REA's confidence, authority and limitations (strings become `{code: "rea", detail}`; a completeness other than complete becomes `rea_completeness`, a truncated tree `partial`). Without accessibility text, names are `not_observed` (value null), never empty. A REA session can hold several sites: `--origin ORIGIN=ITEM` (repeatable) gives each URL origin its subject, `--item` the rest; a record of an origin no rule names is not mapped, and of two inspections of the same subject, page and viewport the later is read and the earlier listed as superseded. Every record is listed in the manifest with `mapped` and, when not mapped, the reason (an analysis view of another record, a target list, a predicate this version has no mapping for); nothing is dropped silently.

## Page types and page anatomy (built 2026-12-19)

Keys by URL segment never align across sites (their `/event/river-flood-...` and our `/item/g-bridge-7` are both the
binary market page). `facts page-type --pattern P --type T [--item I]` records URL pattern -> page type rules
(`reviews/facts/page-types.jsonl`, append-only, a later line for the same pattern and subject wins, `--type -` withdraws);
`checks import-rea` keys a matching page `<type>.<fact>` (`--page-type T` forces one type for the whole bundle), and lists
the rules it used in its manifest. A page no rule matches keeps `<page>.<viewport>.` keys, so older sets stay readable.

The `anatomy` facet (a facet of its own, not keys under `layout`, because a facet's latest set replaces the previous one
whole: anatomy under `layout` would tie the two derivations together) is derived from the same accessibility tree
(`crates/comparegraph-score/src/anatomy.rs`): the sections in document order, tabs of one tab list or tab-like headings
of one parent as one slot (`rules|context`), `<section>.present` for every known section (absent is `derived`, with the
limitation that it may load later, behind a click, under another name, or only signed in), and the properties a passive
capture shows. What it cannot see: geometry and visual position (document order is not screen order: their ticket sits
after `main` in the DOM, beside it on screen), hover and tooltips, what a click opens (the comments behind a tab, the
answers of the FAQ, the order book's rows), whether comments are locked or need sign-in beyond what the tree says, and
anything a scroll loads. `compare --facet anatomy` and `gaps --facets` print per page type both orders, what only one side
has, the pairs in another order, the differing properties, and the deliberate notes (`facts deliberate` keys may hold `*`).

## Parity on every level: sources, cells, positions, states, rules (built 2026-12-19)

**Sources combine.** A fact set names its source: an import's `source_id` (the capture or tool), else the imported file,
the check spec, or the REA bundle (`facts::source_key`). Reading a subject's facet takes the latest set *of every source*
and combines them cell by cell; per cell the most recent observation wins (its day, then the set's date and round, then the
full time) and another source's different value is kept under `conflicts`. Before this, the latest set of the facet
replaced the others whole, so a taxonomy import hid the capture's nav. `--latest-only` on `facts list|query|changes|register`
and `compare` keeps the old reading. Nothing on disk changes: existing sets combine as they are (sets without `source_id`
fall back to their file, spec or bundle).

**Cells.** A fact may carry `viewport` (`phone`, `desktop`, `390x844`), `state` (`guest`, `signed_in`, `empty`, `locked`,
`hover`, `loading`, `funded` ...) and `variant` (a combination such as `buy+limit`), each a lowercase token. Key and
dimensions make the cell, `key@viewport#state~variant`; one set may hold the same key once per cell; the fact id hashes
the cell (a fact without dimensions keeps its old id). `compare` lines cells up across subjects, so a phone capture, a
signed-in state or a ticket combination is compared on its own. A filter (`--viewport`, `--state`, `--variant`) keeps the
facts that have the value and those that carry no such dimension (they hold in every one). `checks import-rea --viewport V`
stamps the viewport on a bundle that does not record one.

**Position.** `position: {region, column, order, fold}` in `fact-import/1`: region one of header, nav, main, side, footer,
toolbar, sheet, modal, overlay; `order` the row within the region (1 = first), `column` the column of that row, `fold`
above or below the fold of the fact's viewport. Chosen as one optional sub-object on the fact (no new facet, no key
convention), so every facet can place an element. `facts query` reads in that order; `compare` shows both positions and
`position_differs`. The REA importer writes `banner.targets` (the hrefs of the links in the DOM's first `<header>`, from REA's
`dom_urls`) and `banner.links` (each banner link name with its href, aligned past hidden anchors), region header.

**Authored status.** A fact may carry `status` (match, close, gap, deliberate, ours_extra, later) and `reason`; a note
starting `status:<word>; <reason>` is read the same when the fields are absent. `compare` shows the authored status (ours
first) and keeps the computed one as `computed`. `facts deliberate --from FILE` records a `parity-deliberate/1` file
(`entries: [{facet, key, status, reason, their_position, their_content, ours_position, ours_content, evidence}]`), and a
declaration's `status` (deliberate, later, ours_extra) travels into the register.

**Rules.** The facet `rules` holds minimums, limits, fees, settlement and timing; a rule fact needs an evidence item (the
help page, the terms, a capture). A value not observed is recorded `null` with its limitation, never left out.

**Seen-at and changes.** Every fact keeps its observed time (`at`; shown as `seen_at` with its `source` and `set`).
`facts changes --item I --since DATE|ISO|rN|item:OTHER` replays the combine on the sets recorded before the cut and diffs it
with today's: per cell `added`, `gone` (the same source's newer set no longer has it) or `changed`, each with before, after
and seen-at; `item:ours` cuts at the date of our latest set ("their side changed since our last capture").

**Register.** `facts register A B [--facet F] [--out DIR]` is one row per cell and one per declaration no fact names:
element, facet, theirs (`position | content`), ours, status (computed `same` = match, `differs`/`only_b`/`unknown` = gap,
`only_a` = ours_extra; authored and declared statuses as given), reason, evidence, seen-at. `--out` writes
`<a>-vs-<b>.csv` and `.md`, both starting with a GENERATED line. MCP: `comparegraph_facts_query`, `_changes`, `_register`
(read only; the register's files are written by the CLI only).

What still cannot be recorded: a relation between two facts other than by key (`taxonomy.event.<slug>.categories` lists
the categories, `facts query --contains` reads it backwards); geometry in pixels (position is a region and a row, not a
box); a flow's steps as a graph (`flows` facts hold the steps as a value); how a cell moved when only a dimension was added
(it shows as one `gone` and one `added`).

## Taking a REA upgrade

The importer reads `evidence_format` 2 and was tested with REA 7.2.0 (`EVIDENCE_FORMATS` and `REA_TESTED` in `crates/comparegraph-score/src/rea.rs`; the fixture `fixtures/rea/demo-shop.bundle.json` and its README pin both). `doctor` reports the REA found (`COMPAREGRAPH_REA`, else `rea` on PATH, asked `--version`) and the version tested. A bundle names no REA release, so the import records the version given with `--rea-version`, else the installed one (said so in `rea_version_source`), else `rea_version_unknown`.

1. Install the new REA; `comparegraph doctor` shows its version (`rea_version_untested` when the major differs).
2. Export a bundle of a page you own (headless browser, temporary profile), trim it with `fixtures/rea/trim.mjs`, replace its page text, URLs and ids with the demo shop's (fixtures/rea/README.md), and run `cargo test -p scoregraph --test rea_import`.
3. Green and the same `evidence_format`: update the README's version line and `REA_TESTED`; done.
4. A new `evidence_format`: the importer refuses it by name. Read REA's `src/domain/evidenceBundle.ts` and `src/domain/evidence.ts` at the new release, adapt `check_bundle` and the mappings, add the format to `EVIDENCE_FORMATS` (keep the old one while REA still writes it), keep the old fixture beside the new one so both stay tested.
5. A record type the importer does not map yet is listed as `mapped: false` with its reason; add a mapping and a test when a check needs it.

## Planned: a census matrix (sites x taxonomy cells), not built yet

The ask (2026-12-19): one matrix whose rows are taxonomy cells (category x sub-category x market shape), page types and
menu entries, whose columns are the reference sites and ours, and whose cells are has / partial / none with evidence: a REA
`ev_` id or a capture for a closed site, a `path:line` in our repo for ours.

What fits today, and what does not:
- `matrix FAMILY` and `ui matrix FAMILY` take their columns from built repos and their cells from claims, and a claim cites
  code lines of a run. Ours fits (our repo); a closed site has no repo, and a claim cannot cite an `ev_` id. Making it
  fit means a new citation kind on claims, read by `check` and `reach`: a store schema change, out of scope here.
- Fact sets already take both kinds of evidence (`rea:ev_...`, `capture:...`, `file:...`), per item and facet, and
  `compare A B` diffs two items. What is missing is a read over more than two items.

The plan, smallest first:
1. A `census` facet, generated by a script (`tools/census/taxonomy-to-facts.mjs`, input `refs-taxonomy.json` and the
   facet nav of `refs-facts-rea.json`): per site one fact set `census/<date>-rN` with keys `cell.<category>.<sub>.<shape>`,
   `page.<type>`, `menu.<entry>`, value `has` | `partial` | `none`, evidence the row's `ev_` id or capture path. Ours is
   written by the same script from a hand-kept map of our routes and screens, each with a `file:<path>:<line>` the
   script checks against our clone at the cited commit (a missing line refuses the row).
   `none` is written only for a cell a site's census enumerated (its category page was captured); otherwise the key is
   absent and reads `unknown`, never `none`.
2. `facts matrix FACET --items a,b,c` (read-only, red test first in `crates/scoregraph/tests/`): rows are the union of
   keys, columns the items, each cell the value and its first evidence ref, counts per column of has / partial / none /
   unknown. Same rules as `compare`: the latest round per item, limitations carried, no new store table.
3. Docs: this section becomes the design; commands.md and the CHANGELOG name the verb.
Not done in this lane: steps 1 to 3. Measured input (2026-12-19): `refs-taxonomy.json` holds 38 rows (site A 30,
site B 8) over 38 distinct cells.

## The UI map: their menu to our screen to our file (2026-12-19)

What works today, with no new tool: a `ui-registry/1` file whose routes are an app's `<Route>` table
(`src/App.tsx`, patterns relative to its mount) lets `ui owners SCREEN --product app --src src
--router src/App.tsx` answer screen -> page file -> render closure, and `ui screens-of FILE` the reverse. A trial
over all 20 screens of one app mapped 20 of 20 (a fragment element, `q/:id`, needed the fix in `ui_owners.rs`).
The registry tolerates extra keys, so a `theirs` list links each menu entry of the reference (top bar, category bar, event,
footer, phone bar, account menu) to our screen id, or marks it `missing`, `deliberate` or `unknown`; a second reference not captured is `unknown`
throughout, never `none`. An agent walks it in three calls: read the registry entry, `ui owners`, `show`.

Planned, not built: (1) `ui owners` and `ui nav` read `theirs` and print the link beside each screen, so the walk is one
call; (2) joining the region level (built as the `anatomy` facet, above) to our component files by `ui owners`' render
closure; (3) the element level (wording, style) from the built-in
probes, which REA does not capture (computed styles are off in REA, see above). A `ui_tree` tool only if (1) still
leaves a walk of more than three calls.
