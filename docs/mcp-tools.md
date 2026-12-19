# MCP tools

The tools `comparegraph mcp` serves. [`catalog.json`](catalog.json) is the machine-readable source for the tool list and the error codes; `comparegraph catalog --check` fails when it drifts from the code.

`comparegraph mcp` speaks JSON-RPC 2.0 over stdio, one object per line, protocol `2025-06-18`. Every tool returns the same
envelope as the CLI. 67 tools: 66 read-only, one write (`comparegraph_claim`). The list is generated into
[`docs/catalog.json`](catalog.json) and checked in CI by `comparegraph catalog --check`.

| Tool | Answers | Key arguments |
|---|---|---|
| `comparegraph_repos` | Which repos, with licence, lane, role, head and latest run; archived repos are left out unless asked; `no_port` lists the repos whose code must not be ported, each with why; `stale` lists the repos with a `build --ref` run whose ref moved or is gone (`lane study`, `licence AGPL-3.0`, `licence unread`) | `limit`, `cursor`, `archived`, `all`, `no_port` |
| `comparegraph_search` | Which symbols match these words | `query`, `repo`, `kind`, `limit`, `cursor` |
| `comparegraph_show` | One symbol: callers, callees, community, licence lane | `repo`, `qualified_name`, `detail`, `max_callers` |
| `comparegraph_communities` | Module clusters of a repo | `repo`, `limit`, `cursor` |
| `comparegraph_check` | Is the store sound: schema, search index, citation locations, the action log. A true read: it writes no flag; each location is read at the commit its run read (never the working HEAD), so a moved HEAD is not a red; a missing clone or a cited commit absent from the clone is `clone_unavailable` and its locations are not read; runs with no recorded head are counted as `unpinned_runs` | none |
| `comparegraph_relevance` | Per repo: factor counts and, with the user's `relevance-policy/1` file, a score and a class (`unrated` without one); `explain` gives every term of one repo | `policy`, `family`, `explain`, `class`, `as_of`, `limit`, `cursor` |
| `comparegraph_governance_verify` | Does the action log beside the store verify: each hash, a gapless seq, the head kept in the store, each archive flag against its manifest | none |
| `comparegraph_families` | Which families, with feature counts | none |
| `comparegraph_map` | Candidate symbols and communities per feature | `repo`, `family`, `feature`, `limit` |
| `comparegraph_absent_check` | Four-channel absent check for one feature, plus the ranked `read_set` (top 10 candidates) a `none` must read (reads; it cannot record a claim) | `repo`, `family`, `feature`, `searched` (optional) |
| `comparegraph_relate` | Stored relatedness band per clone and family (reads, does not compute) | `repo`, `family` |
| `comparegraph_claims` | Latest claim per clone and feature, with citations | `repo`, `family`, `feature`, `history` |
| `comparegraph_matrix` | Features against clones, prevalence, gaps, differentiators; `relatedness` is `not run` until relate has scored the clone | `family`; optional `layer` (backend, web or phone: each cell is that layer's claim only), `relate` (bool, default false: score unscored comparators first) |
| `comparegraph_parity` | Web against phone per feature for one clone (default the root): each layer's status under the surface rule (only `real` counts as has) and the features where the front ends differ | `family`; optional `repo` |
| `comparegraph_surfaces` | Screens of a clone found in code (expo-router, Next, React Router, React Navigation, SwiftUI, Compose) and in imported accessibility captures: where each exists (web, phone-ios, phone-android), actions on one phone and not the other, shared view models shown on one platform only, and screens that call no route (UI only). |
| `comparegraph_scorecard` | Per product surface of a registry CSV: the latest claims placed on it by their cited paths, counted by surface tag and by the verdict the surface rule gives (only `real` is has), beside the latest scored review of each rubric it names. Reads only. | `registry`; optional `repo`, `surface`, `features`, `reviews_root`, `limit` |
| `comparegraph_ui_products` | UI evidence: products with screens, evidence files, states, flows, menus | optional `ui_root`, `max_nodes` |
| `comparegraph_ui_screens` | UI evidence: the screens of a product with archetype and captures | `product` |
| `comparegraph_ui_show` | UI evidence: one capture with E1..E12 pass/fail, layout, style, image path | `product`, `screen`; optional `state`, `viewport`, `seat` |
| `comparegraph_ui_diff` | UI evidence: two products on the same screen, state and viewport, in words and numbers | `target`, `ours`, `ref`; optional `state`, `viewport`, `seat`, `ref_seat` |
| `comparegraph_ui_matrix` | UI evidence: family rows x products, cell = pass / 12 or `-`; `net` also lists captures with failed network calls | `family`; optional `state`, `viewport`, `net` |
| `comparegraph_ui_system` | UI evidence: a product's design system against the targets | `product` |
| `comparegraph_ui_flow` | UI evidence: one flow's steps and dead ends | `product`, `task` |
| `comparegraph_ui_nav` | UI evidence: a product's menu tree and derived numbers | `product`; optional `viewport`, `seat` |
| `comparegraph_ui_graph` | UI evidence: a product's interaction graph (ui-graph/1): depth, orphans, dead actions, duplicate paths, cycles | `product`; optional `viewport`, `seat` |
| `comparegraph_ui_path` | UI evidence: the shortest click path between two screens, bounded | `product`, `from`, `to`; optional `viewport`, `seat`, `max_len` |
| `comparegraph_ui_graph_diff` | UI evidence: two interaction graphs (or `target`) compared by depth to each screen, orphans, dead actions | `ours`, `ref`; optional `viewport`, `seat`, `ref_seat`, `tree` |
| `comparegraph_ui_structure` | UI evidence: design copies (ui-design/1) read as structure (ui-structure/1): nav placement, columns, master/detail, how details open, tokens, components, desktop-to-phone transitions | `product`; optional `screen`, `viewport` |
| `comparegraph_ui_structure_diff` | UI evidence: two products compared by structure and transitions, in words | `ours`, `ref`; optional `screen` |
| `comparegraph_ui_flow_map` | UI evidence: the recorded walk as screen, action, next screen with design copies attached; `out` writes one HTML page | `product`; optional `viewport`, `seat`, `out` |
| `comparegraph_ui_nav_diff` | UI evidence: two menu trees compared in words | `ours`, `ref`; optional `viewport`, `seat`, `ref_seat` |
| `comparegraph_ui_net_diff` | UI evidence: the requests two products make on the same screen, state and device: added, removed, changed (outcome or response shape). Reads the probe's `net.behaviour` / `net.shapes` / `net.completeness`; a truncated capture is never `unchanged` | `ours`, `ref`; optional `screen`, `state`, `device` |
| `comparegraph_ui_owners` | UI evidence: the files of our web app that draw a registry screen (registry route -> JSX route table of the root repo -> page file -> render/import closure, ranked, with edge kind and route-match confidence); `route_unmapped` when no literal is found | `screen`; optional `product`, `depth`, `src`, `router` |
| `comparegraph_ui_screens_of` | UI evidence: the reverse, which registry screens render a file (page, child, layout), with the screens whose route was not found listed as unmapped | `file`; optional `product`, `depth`, `src`, `router` |
| `comparegraph_ui_journey` | UI evidence: a journey per product (completed / partial / n/a) | `journey`; optional `products` |
| `comparegraph_ui_coverage` | UI evidence: coverage table of a run, blank cells reported | `run` |
| `comparegraph_ui_verify` | UI evidence: the determinism gate between two runs (also `net.failed`) | `run_a` + `run_b`, or `root_a` + `root_b` (one run per ui root); `integrity` re-hashes every evidence file and blob |
| `comparegraph_reviews_rubrics` | Scored reviews: the rubrics on file with kind, item noun, scale, target and each dimension | optional `reviews_root` |
| `comparegraph_reviews_runs` | Scored reviews: the recorded runs with cell counts, below-target count, incomplete and reference counts (confidence inferred: a juror's scores) | optional `rubric`, `repo`, `limit`, `reviews_root` |
| `comparegraph_reviews_show` | Scored reviews: one run with every cell, the juror's note and how each reference resolved | `run`; optional `reviews_root` |
| `comparegraph_reviews_gap` | Scored reviews: the scored cells below target, largest gap first, with the evidence each cites, the missing cells and the reference counts | optional `rubric`, `run`, `item`, `limit`, `reviews_root` |
| `comparegraph_reviews_check` | Scored reviews: every run against its files and the clone (pins, rubric hashes, each reference at the run's commit, fix commits); problems answer `check_failed`; `aged_cells` is the re-score list | optional `against`, `ui_root`, `reviews_root` |
| `comparegraph_reviews_findings` | Scored reviews: findings with their status per run and their trail across rounds | optional `rubric`, `run`, `open`, `limit`, `reviews_root` |
| `comparegraph_reviews_trend` | Scored reviews: scores over time, one series per rubric, repo, item and dimension | optional `rubric`, `item`, `dimension`, `limit`, `reviews_root` |
| `comparegraph_status` | Check runs and reviews: per category and item, the weighted mean against the target, below-target, measured-only and missing cells, top gaps | optional `item`, `category`, `top`, `reviews_root` |
| `comparegraph_overview` | Check runs and reviews: every subject side by side, one row per category and dimension | optional `reviews_root` |
| `comparegraph_diff` | Check runs and reviews: what changed between rounds `a` and `b` (score, value, note, time, evidence id per cell) | `a`, `b`; optional `rubric`, `item`, `all`, `reviews_root` |
| `comparegraph_gaps` | Check runs and reviews: cells below target by weighted gap; with `facets`, fact differences of ours against the references (deliberate ones kept apart) | optional `top`, `item`, `category`, `facets`, `ours`, `refs`, `reviews_root` |
| `comparegraph_history` | Check runs and reviews: an item's points across rubrics, following its former names | `item`; optional `dimension`, `reviews_root` |
| `comparegraph_evidence_show` | Check runs: per cell the description, value, score, verdict and per context the time, selector, crop, snippet and page shot | `run` (a run id or a rubric); optional `item`, `dimension`, `reviews_root` |
| `comparegraph_compare` | Subject facts of two items side by side per facet (nav, tokens, layout, cards, flows, shapes, anatomy, rules), cell by cell, with positions, status and evidence | `a`, `b`; optional `facet`, `key`, `viewport`, `state`, `variant`, `status`, `latest_only`, `reviews_root` |
| `comparegraph_facts_list` | Subject facts: per item and facet the latest set of every source combined, sources listed, disagreeing cells counted | optional `item`, `facet`, `latest_only`, `reviews_root` |
| `comparegraph_facts_query` | Subject facts: one item's facts in reading order with position, viewport, state, variant, status, seen-at and source | `item`; optional `facet`, `key`, `viewport`, `state`, `variant`, `region`, `contains`, `latest_only`, `reviews_root` |
| `comparegraph_facts_changes` | Subject facts: what changed for an item since a date, a round or another item's latest set | `item`, `since`; optional `facet`, `latest_only`, `reviews_root` |
| `comparegraph_facts_register` | Subject facts: the parity register of a pair (element, theirs, ours, status, reason, evidence, seen-at) | `a`, `b`; optional `facet`, `latest_only`, `reviews_root` |
| `comparegraph_snapshot_list` | Replayable web snapshots: each stored page capture (HAR) with its time, request count and completeness | optional `item`, `reviews_root` |
| `comparegraph_snapshot_diff` | Replayable web snapshots: changed, same or unknown between two captures of a page | `a`; optional `b`, `reviews_root` |
| `comparegraph_ui_limits` | UI evidence: every cap the ui tools apply (max_nodes, file size, page size, path length), its unit and what is reported when it is hit | none |
| `comparegraph_claim` | **Write.** Record a claim | `repo`, `feature`, `family`, `verdict`, `author`, `at[]`, `searched`, `read_hits[]` (the `read_set.candidates` names, after opening each), `note`; optional `surface` (real, sample, mockup or missing) and `layer` (backend, web or phone) |
| `comparegraph_traverse` | Reachable nodes, summary first, then one page by path confidence | `repo`, `qualified_name`, `direction`, `depth` (max 10), `max_nodes` (max 2000), `kinds`, `min_confidence`, `limit`, `cursor` |
| `comparegraph_impact` | Blast radius: summary (`by_hop`, `by_kind`, `tests_total`), then one page, plus the tests that reach it (capped at `limit`) | `repo`, `qualified_name` or `files[]`, `depth`, `max_nodes`, `min_confidence`, `limit`, `cursor` |
| `comparegraph_tests_for` | Tests linked to a symbol, summary first, then one page | `repo`, `qualified_name`, `max_nodes`, `min_confidence`, `limit`, `cursor` |
| `comparegraph_entry_points` | Exported, handler or main symbols nothing calls | `repo`, `limit`, `cursor`, `min_confidence` |
| `comparegraph_dead_code` | Dead-code candidates (never proof) | `repo`, `limit`, `cursor`, `min_confidence`, `ref` |
| `comparegraph_delta` | What a branch introduced since the merge base and whether base has it now: added, changed, removed, each `on_base` yes / no / unknown (`via`, `why`), the work outside symbols (`branch.residue`), the exact share (unknown counts against it) and `unknown {count, by_why}` (any unknown, or a null share: a person reads the branch before it is retired); every yes is checked against git's merge (`merge_changes_file`, `merge_conflict`), work base merged and took back is one `merged_into_base_before` item (`shallow_history` when the clone is shallow); a 1.0 means git's merge of the branch into base would change nothing on base, and every change is accounted for; any branch base ever merged before, and joined or shallow histories, always carry one unknown `merged_into_base_before` item; a 1.0 does not prove base never reverted a fast-forwarded branch's work, stale conflicts, features, files base deleted or rewrote among the branch's (facts, no verdict; refs built with `build --ref`, or `build_missing`/`refresh` WRITE them) | `repo`, `base`, `head`, `family`, `max_nodes`, `whole_tree`, `build_missing`, `refresh` |
| `comparegraph_health` | Structural findings with evidence: cycles, dead imports, duplicate bodies, size and coupling outliers, boundary violations, dead-code candidates | `repo`, `limit` |
| `comparegraph_doctor` | Store, provider and evidence-provider status (built-in driver; REA found or not, its version) | none |

There is no `decide` tool: adopting or rejecting a clone is a human act on the CLI. For the same reason the store-safety
writes (`backup`, `restore-store`, `gc`, `archive`, `restore`, `check --mark`, `reviews rubric add`, `reviews import`) have no tool: they are CLI only, dry-run by
default where they change the store, and each appends one entry to the action log. `min_confidence` is `0.5` (default,
includes guessed hops, labelled in `evidence`) or `1.0`. A name-only match is capped at `0.5` and never binds onto a method.
Truncation (`depth`, `max_nodes`) is recorded in `evidence.limitations`. By hand, add this to `.mcp.json`:

```json
{"mcpServers":{"comparegraph":{"command":"comparegraph","args":["--root","/path/to/workspace","mcp"]}}}
```


[Back to README](../README.md)

## Output schemas and structured content

Every tool advertises a compact `outputSchema` next to its `inputSchema` (JSON Schema 2020-12): the envelope (`ok`, `verb`, `schema`, `data`, `evidence`,
`page`, `cost`, `error`) with this tool's `verb` and the `data` keys a caller can rely on (typed; `!` keys are always present in a successful answer;
other keys stay open, so the schema is always a widening of the real answer). `tools/call` returns the same envelope as `structuredContent` and as
the text content. A failed call has `ok: false`, `data: null` and an `error` with `code`, `message`, optional `hint` and a machine-readable `recovery`
(`{kind, operation?, retryable}`; `kind` is `fix_arguments`, `retry`, `run_command`, `inspect`, `choose_candidate` or `none`). The per-tool part is
one line of `crates/comparegraph/src/application/output_schema.rs`; `tests/output_schema.rs` calls every tool on the fixtures and validates the real
answer against the advertised schema. Together the 54 schemas are about 73 KB on the wire (a test holds the total under 75 KB) (the input schemas are about 27 KB).
