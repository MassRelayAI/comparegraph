//! MCP stdio server: JSON-RPC 2.0, one object per line. Tools run the same verbs as the CLI and return the same envelope.
use crate::adapters::cli::{envelope_for, Cli, Cmd, FamilyCmd, GovernanceCmd, ReviewsCmd, UiCmd};
use crate::adapters::envelope::Envelope;
use crate::application::AppError;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

const PROTOCOL: &str = "2025-06-18";

fn schema(props: Value, required: &[&str]) -> Value {
    json!({ "$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object",
            "properties": props, "required": required, "additionalProperties": false })
}
/// A schema for the `ui_*` tools: the given properties plus the shared `ui_root` and `max_nodes`.
fn ui_schema(props: Value, required: &[&str]) -> Value {
    let mut p = props;
    p.as_object_mut().unwrap().extend(
        json!({ "ui_root": {"type":"string","description":"directory holding ui/ (default: the server root)"},
                "max_nodes": {"type":"integer","minimum":1,"maximum":2000,"description":"files read at most, default 200; truncation is reported in limitations"},
                "allow_input_drift": {"type":"boolean","description":"compare runs/captures made from different inputs (probe version, registry, archetypes, fixture, env); the drift is stated in limitations"},
                "cursor": {"type":"string","description":"the page.next of a previous answer (listing tools)"},
                "page_size": {"type":"integer","minimum":1,"maximum":500,"description":"items per page of a listing, default 50"},
                "locale": {"type":"string","description":"locale of the capture to select, default en-US"},
                "theme": {"type":"string","description":"theme of the capture to select, default light"} })
        .as_object()
        .unwrap()
        .clone(),
    );
    schema(p, required)
}
/// A schema for the `reviews_*` tools: the given properties plus the shared `reviews_root`.
fn reviews_schema(props: Value, required: &[&str]) -> Value {
    let mut p = props;
    p.as_object_mut().unwrap().extend(json!({ "reviews_root": {"type":"string","description":"the folder holding rubrics/ and runs/ (default: <server root>/reviews)"} }).as_object().unwrap().clone());
    schema(p, required)
}
fn tool(name: &str, desc: &str, input: Value) -> Value {
    json!({ "name": name, "description": desc, "inputSchema": input, "outputSchema": crate::application::output_schema::output_schema(name) })
}
fn page_props() -> Value {
    json!({ "limit": {"type":"integer","minimum":1,"maximum":500,"description":"page size, default 50"},
            "cursor": {"type":"string","description":"opaque cursor from a previous page"} })
}

/// The read tools `ref` means something to: they answer from the latest run built from that ref (`build --ref`), default the head run.
const REF_TOOLS: &[&str] = &[
    "comparegraph_show", "comparegraph_communities", "comparegraph_map", "comparegraph_absent_check", "comparegraph_traverse",
    "comparegraph_impact", "comparegraph_tests_for", "comparegraph_entry_points", "comparegraph_dead_code",
];
pub fn tools() -> Vec<Value> {
    let mut v = tools_base();
    for t in v.iter_mut() {
        let name = t["name"].as_str().unwrap_or("").to_string();
        if REF_TOOLS.contains(&name.as_str()) {
            t["inputSchema"]["properties"]["ref"] = json!({"type":"string","description":"answer from the latest run built from this git ref (`build --ref`), default the head run"});
        }
    }
    v
}
fn tools_base() -> Vec<Value> {
    let mut search_props = json!({
        "query": {"type":"string","description":"words to find in symbol names and paths"},
        "repo": {"type":"string"}, "kind": {"type":"string","description":"node kind, e.g. function, class, file"} });
    search_props
        .as_object_mut()
        .unwrap()
        .extend(page_props().as_object().unwrap().clone());
    let mut repos_props = json!({
        "archived": {"type":"boolean","description":"only the archived repos"},
        "all": {"type":"boolean","description":"active and archived repos"},
        "no_port": {"type":"boolean","description":"only the repos whose code must not be ported: lane not take, a never-copy licence (AGPL, GPL, LGPL, SSPL, BUSL, fair-code ...) or no licence read; each row says why"},
        "stale": {"type":"boolean","description":"only the repos with a ref run (build --ref) whose ref moved or is gone, and only those runs in ref_runs"} });
    repos_props.as_object_mut().unwrap().extend(page_props().as_object().unwrap().clone());
    let mut comm_props = json!({ "repo": {"type":"string"} });
    comm_props
        .as_object_mut()
        .unwrap()
        .extend(page_props().as_object().unwrap().clone());
    vec![
        tool("comparegraph_repos", "List registered repos (name, licence, lane, role, head) with the latest run summary (status, nodes, communities, store_hash). Archived repos are left out unless archived or all is true; no_port lists only the repos whose code must not be ported, with why. Returns a compact, paged envelope.", schema(repos_props, &[])),
        tool("comparegraph_search", "Full-text search over symbols of each repo's latest run. Returns a compact, paged envelope of hits with licence-lane labels.", schema(search_props, &["query"])),
        tool("comparegraph_show", "One symbol with callers, callees, community and licence lane. Compact by default; detail=full adds its current source lines.", schema(json!({
            "repo": {"type":"string"}, "qualified_name": {"type":"string"},
            "detail": {"type":"string","enum":["compact","full"]},
            "max_callers": {"type":"integer","minimum":1,"maximum":2000,"description":"cap on callers and callees listed, default 50; a truncated list is reported in limitations"} }), &["repo", "qualified_name"])),
        tool("comparegraph_communities", "Module clusters of a repo's latest run (label, keywords, cohesion, size). Returns a compact, paged envelope.", schema(comm_props, &["repo"])),
        tool("comparegraph_check", "Verify the store: schema, search index, citation locations, the action log. Reads only: it never writes a flag; each location is read at the commit its run read (git objects, never the working HEAD), so a moved HEAD is not a red; a missing clone or a cited commit absent from the clone is reported clone_unavailable and its locations are not read; runs with no recorded head are counted as unpinned_runs. Returns a compact envelope listing problems, if any.", schema(json!({}), &[])),
        tool("comparegraph_relevance", "Per repo: factor counts (live has/partial claims, pull rows, days since cited, best band, UI reference, size) and, with a relevance-policy/1 file, a score and a class (ROOT, KEEP-PRIMARY, KEEP, KEEP-NEW, ARCHIVE, REMOVE-CANDIDATE; `unrated` without a policy). Weights live only in the policy. Reads only; paged; explain gives one repo with every term.", schema(json!({
            "policy": {"type":"string","description":"path of a relevance-policy/1 file (default .comparegraph/policy.json when present)"},
            "family": {"type":"string","description":"restrict every factor to one family"},
            "explain": {"type":"string","description":"one repo with every term of its score"},
            "class": {"type":"string","description":"only this class"},
            "as_of": {"type":"string","description":"YYYY-MM-DD ages are counted to (default: newest timestamp in the store)"},
            "limit": {"type":"integer","minimum":1,"maximum":500,"description":"page size, default 50"}, "cursor": {"type":"string"} }), &[])),
        tool("comparegraph_governance_verify", "Re-walk the action log beside the store (every write of backup, restore-store, gc, archive, restore, check --mark): each hash, a gapless seq, the head kept in the store, and each archive flag against its manifest. Fails (check_failed) naming the first broken line. Reads only.", schema(json!({}), &[])),
        tool("comparegraph_families", "Registered taxonomy families with feature counts. Returns a compact envelope.", schema(json!({}), &[])),
        tool("comparegraph_map", "Candidate symbols and communities per feature of a family in one clone. Candidates are never verdicts; writes nothing.", schema(json!({
            "repo": {"type":"string"}, "family": {"type":"string"}, "feature": {"type":"string","description":"one feature id"},
            "limit": {"type":"integer","minimum":1,"maximum":50,"description":"symbols per feature, default 5"} }), &["repo", "family"])),
        tool("comparegraph_delta", "What a branch introduced since the merge base and whether its base has it now: added, changed and removed symbols (normalised body hash), each answering on_base yes, no or unknown (via on a yes: same_symbol, body_hash, absent_on_base, same_file; why on an unknown), from copy counts of each body over the whole trees of merge base, head and base, credited one to one; the branch's work outside symbols (branch.residue, each an unknown); summary.share_on_base_exact (yes over all items: unknown counts against it) and summary.unknown {count, by_why}; every yes is checked against git's own merge (merge_changes_file, merge_conflict), work base merged and took back is one merged_into_base_before item (shallow_history on a shallow clone). A 1.0 means git's merge of the branch into base would change nothing on base, and every change is accounted for; it does not prove base never reverted earlier branch work (a fast-forward then a revert is undetectable). Any branch base ever merged before, and joined or shallow histories, always carry one unknown merged_into_base_before item for a person. A branch with any unknown, or a null share, is read by a person before it is retired, and a deleted branch is bundled first. Near matches (same name and kind, >= 0.9 token similarity) are unknown, never landed. Also the families and features they map to, and the files the base deleted or rewrote. The refs must be built (`build --ref`, or build_missing). Facts only, no verdict; bounded by max_nodes.", schema(json!({
            "repo": {"type":"string"}, "base": {"type":"string","description":"git ref of the base, built with build --ref"}, "head": {"type":"string","description":"git ref of the branch, built with build --ref"},
            "family": {"type":"string","description":"map head-only symbols to this family only (default: every registered family)"},
            "max_nodes": {"type":"integer","minimum":1,"maximum":2000,"description":"rows listed per section, default 200; truncation is reported in limitations"},
            "whole_tree": {"type":"boolean","description":"also give the whole-tree comparison (everything head holds against everything base holds)"},
            "build_missing": {"type":"boolean","description":"WRITES: build the refs never built (base, head, merge base) instead of refusing"},
            "refresh": {"type":"boolean","description":"WRITES: like build_missing, and rebuild the refs that moved since they were built"} }), &["repo", "base", "head"])),
        tool("comparegraph_absent_check", "Is a feature absent from a clone's graph? Searches the feature's terms over symbols, paths, community labels/keywords and node kinds of the latest run; `absent` is true only when every channel has zero hits, and `reason` says why (`hits`, `family words set aside: <words>`, or `absent`). It also returns `read_set`, the top 10 ranked candidates (with `total`, `score` and `why`) that a `none` must read; pass `searched` (the terms you would record) to include the hits of that search. Reads only: it records nothing, and no MCP tool can record a graph-backed absence (that is `comparegraph claim ... none` on the CLI).", schema(json!({
            "repo": {"type":"string"}, "family": {"type":"string"}, "feature": {"type":"string","description":"one feature id"},
            "searched": {"type":"string","description":"optional: the terms a none would be recorded with; their search hits join the read_set and make absent false when found"},
            "include_non_code": {"type":"boolean","description":"also rank css/scss/html parser nodes in read_set (default false; a none is judged without them)"} }), &["repo", "family", "feature"])),
        tool("comparegraph_relate", "Latest stored relatedness band per (clone, family). Reads only: it does not compute; run `comparegraph relate` to refresh.", schema(json!({
            "repo": {"type":"string"}, "family": {"type":"string"} }), &[])),
        tool("comparegraph_claims", "Latest claim per (clone, feature) with its citations; history=true lists every row with its supersede chain.", schema(json!({
            "repo": {"type":"string"}, "family": {"type":"string"}, "feature": {"type":"string"}, "history": {"type":"boolean"} }), &[])),
        tool("comparegraph_matrix", "Active features of a family against every clone: verdicts, prevalence, gaps and differentiators. A clone whose relatedness shows `not run` has no stored band; relate=true scores those first (writes bands).", schema(json!({
            "family": {"type":"string"}, "relate": {"type":"boolean","description":"score comparators with no stored relatedness band before building the matrix, default false"},
            "reach": {"type":"string","enum":["reached","unreached","unknown"],"description":"only the rows with a cell whose latest claim has this reach"},
            "layer": {"type":"string","enum":["backend","web","phone"],"description":"each cell is this layer's claim only"} }), &["family"])),
        tool("comparegraph_parity", "Web against phone per feature for one clone (default the root): each layer's status under the surface rule (only `real` is has) and the features where the front ends differ.", schema(json!({
            "family": {"type":"string"}, "repo": {"type":"string"} }), &["family"])),
        tool("comparegraph_scorecard", "Per product surface of a registry CSV (id,product,kind,paths[,rubrics,items,note]): the latest claims placed on it by their cited paths (longest path prefix wins), counted by surface tag and by the verdict the surface rule gives (only real is has), beside the latest scored review of each rubric it names. Reads only.", schema(json!({
            "registry": {"type":"string","description":"path of the surface registry CSV"}, "repo": {"type":"string"}, "surface": {"type":"string"},
            "features": {"type":"boolean","description":"list each placed claim"}, "reviews_root": {"type":"string"}, "limit": {"type":"integer"},
            "lifecycle": {"type":"string","description":"path of a lifecycle CSV (paths,surface,status,cap,...): status and cap per surface, and capped verdict counts"} }), &["registry"])),
        tool("comparegraph_surfaces", "Screens of a clone found in code (expo-router, Next, React Router, React Navigation, SwiftUI, Compose) and in imported accessibility captures: where each exists (web, phone-ios, phone-android), actions on one phone and not the other, shared view models shown on one platform only, and screens that call no route (UI only).", schema(json!({
            "repo": {"type":"string"}, "a11y_dir": {"type":"string","description":"directory holding ui-a11y/ (default: the root)"}, "product": {"type":"string"} }), &[])),
        tool("comparegraph_claim", "WRITE: record a claim (has|partial|none|unknown) about a feature in a clone. author is required; has/partial need at least one citation in `at` (path:start-end) that resolves now; none needs `searched` terms that name the feature and find nothing, or find hits that you list in `read_hits` after reading each.", schema(json!({
            "repo": {"type":"string"}, "feature": {"type":"string"}, "family": {"type":"string","description":"disambiguates a feature id that exists in several families"},
            "verdict": {"type":"string","enum":["has","partial","none","unknown"]},
            "surface": {"type":"string","enum":["real","sample","mockup","missing"],"description":"our side's evidence tag; only real counts as has in a matrix"},
            "layer": {"type":"string","enum":["backend","web","phone"],"description":"the layer this claim speaks for; supersedes only that layer's earlier claim"},
            "author": {"type":"string","description":"who makes the claim; required"},
            "at": {"type":"array","items":{"type":"string"},"description":"citations, path:start-end or path:line, relative to the clone"},
            "searched": {"type":"string","description":"terms the absence was checked with (none)"},
            "read_hits": {"type":"array","items":{"type":"string"},"description":"the qualified names of the `read_set.candidates` that `comparegraph_absent_check` (with the same `searched`) returns, after you opened each; the top 10 ranked candidates, not every hit"},
            "note": {"type":"string"} }), &["repo", "feature", "verdict", "author"])),
        tool("comparegraph_traverse", "Nodes reachable from a symbol over calls/extends/implements (kinds), with hop distance, path_confidence and the path to each. Summary first (total, by_hop, by_kind), then items paged by limit/cursor, best path_confidence first. Bounded: depth<=10, max_nodes<=2000; truncation is recorded in evidence.limitations.", schema(json!({
            "repo": {"type":"string"}, "qualified_name": {"type":"string"},
            "direction": {"type":"string","enum":["callers","callees","both"]},
            "depth": {"type":"integer","minimum":1,"maximum":10}, "max_nodes": {"type":"integer","minimum":1,"maximum":2000},
            "kinds": {"type":"string","description":"comma list of calls,extends,implements,imports,tests"},
            "min_confidence": {"type":"number","enum":[0.5,1.0]},
            "limit": {"type":"integer","minimum":1,"maximum":500,"description":"page size of items, default 50"}, "cursor": {"type":"string"} }), &["repo", "qualified_name"])),
        tool("comparegraph_impact", "Blast radius: everything that transitively depends on a symbol or on file(s), summary first (total, by_hop, by_kind) then items paged by limit/cursor (best path_confidence first, each with hop and community), plus the tests that reach it.", schema(json!({
            "repo": {"type":"string"}, "qualified_name": {"type":"string"}, "files": {"type":"array","items":{"type":"string"}},
            "depth": {"type":"integer","minimum":1,"maximum":10}, "max_nodes": {"type":"integer","minimum":1,"maximum":2000},
            "min_confidence": {"type":"number","enum":[0.5,1.0]},
            "limit": {"type":"integer","minimum":1,"maximum":500,"description":"page size of items, default 50"}, "cursor": {"type":"string"} }), &["repo"])),
        tool("comparegraph_tests_for", "Tests linked to a symbol directly or through at most 3 call hops.", schema(json!({
            "repo": {"type":"string"}, "qualified_name": {"type":"string"}, "max_nodes": {"type":"integer","minimum":1,"maximum":2000},
            "min_confidence": {"type":"number","enum":[0.5,1.0]},
            "limit": {"type":"integer","minimum":1,"maximum":500,"description":"page size of items, default 50"}, "cursor": {"type":"string"} }), &["repo", "qualified_name"])),
        tool("comparegraph_entry_points", "Symbols nothing calls that are exported, handler-named or main. Paged.", schema(json!({
            "repo": {"type":"string"}, "limit": {"type":"integer","minimum":1,"maximum":500}, "cursor": {"type":"string"},
            "min_confidence": {"type":"number","enum":[0.5,1.0]} }), &["repo"])),
        tool("comparegraph_dead_code", "Dead-code CANDIDATES (confidence unknown: dynamic dispatch is invisible). Paged.", schema(json!({
            "repo": {"type":"string"}, "limit": {"type":"integer","minimum":1,"maximum":500}, "cursor": {"type":"string"},
            "min_confidence": {"type":"number","enum":[0.5,1.0]} }), &["repo"])),
        tool("comparegraph_health", "Structural findings of a repo's latest run, each with path and line evidence: import and extends cycles, dead imports, duplicate function bodies, size and coupling outliers, boundary-rule violations (comparegraph.toml [[health.boundary]]) and dead-code candidates. Counts per section plus the first `limit` findings of each. Reads only; baselines are written by the CLI (`health --baseline`).", schema(json!({
            "repo": {"type":"string"}, "limit": {"type":"integer","minimum":1,"maximum":500,"description":"findings listed per section, default 50"} }), &["repo"])),
        tool("comparegraph_ui_limits", "UI evidence: every cap the ui tools apply (max_nodes, file size, page size, path length) with its unit, control and what is reported when it is hit. Reads nothing.", ui_schema(json!({}), &[])),
        tool("comparegraph_ui_products", "UI evidence: products with screens, evidence files, states, flows, menu trees. Reads files under ui_root/ui only.", ui_schema(json!({}), &[])),
        tool("comparegraph_ui_screens", "UI evidence: the screens of a product with archetype, states and captures.", ui_schema(json!({"product":{"type":"string"}}), &["product"])),
        tool("comparegraph_ui_show", "UI evidence: one capture (product, screen, state, viewport, seat) with metrics E1..E12 pass/fail against the archetype limits, layout and style summaries and the image path.", ui_schema(json!({
            "product":{"type":"string"}, "screen":{"type":"string"}, "state":{"type":"string","enum":["empty","populated","error","loading-skeleton","long"],"description":"default populated"},
            "viewport":{"type":"string","description":"e.g. 1440x900 (preferred when omitted)"}, "seat":{"type":"string"} }), &["product", "screen"])),
        tool("comparegraph_ui_diff", "UI evidence: two products on the SAME screen, state and viewport (refused otherwise): side-by-side metric table, layout and style differences in words, both image paths. target is a screen id or a map.csv row id.", ui_schema(json!({
            "target":{"type":"string"}, "ours":{"type":"string"}, "ref":{"type":"string"}, "state":{"type":"string","description":"default populated"},
            "viewport":{"type":"string","description":"a device id (desktop-1440, ipad-portrait, iphone, ...) or <w>x<h>; default 1440x900 / desktop-1440"}, "ref_viewport":{"type":"string","description":"the reference's device; a different one is refused (cross-device)"}, "seat":{"type":"string"}, "ref_seat":{"type":"string"} }), &["target", "ours", "ref"])),
        tool("comparegraph_ui_matrix", "UI evidence: the rows of a family by products; each cell is pass count / 12 or `-` (not captured), via map.csv, for one state and viewport.", ui_schema(json!({
            "family":{"type":"string"}, "map":{"type":"string","description":"map.csv to read (default ui/map.csv, else <ui_root>/map.csv)"}, "state":{"type":"string","description":"default populated"}, "viewport":{"type":"string","description":"default 1440x900"}, "devices":{"type":"string","description":"comma list of device ids or `all`: one column per device with the support class (full|degraded|redirect|blocked|absent)"}, "net":{"type":"boolean","description":"also list captures with failed network calls"} }), &["family"])),
        tool("comparegraph_ui_system", "UI evidence: a product's design system (type sizes, colours, spacing) from system.json or derived from its captures, against the targets.", ui_schema(json!({"product":{"type":"string"}}), &["product"])),
        tool("comparegraph_ui_flow", "UI evidence: one flow (ui-flow/1) of a product: steps, clicks, dead ends, step image paths.", ui_schema(json!({"product":{"type":"string"}, "task":{"type":"string"}}), &["product", "task"])),
        tool("comparegraph_ui_nav", "UI evidence: a product's menu tree (ui-nav/1) with derived numbers: places, depth, items per level and group, destinations, duplicates, dead items, overflow-only items.", ui_schema(json!({
            "product":{"type":"string"}, "viewport":{"type":"string","description":"default 1440x900"}, "seat":{"type":"string"} }), &["product"])),
        tool("comparegraph_ui_nav_diff", "UI evidence: two menu trees compared in words (same viewport): places, depth, items per level, duplicates, dead items, items only via overflow, screens only on one side.", ui_schema(json!({
            "ours":{"type":"string"}, "ref":{"type":"string"}, "viewport":{"type":"string"}, "seat":{"type":"string"}, "ref_seat":{"type":"string"} }), &["ours", "ref"])),
        tool("comparegraph_ui_net_diff", "UI evidence: the network behaviour of two products on the same screen, state and device: requests added, removed, changed (status or response shape) by normalised method + path (ids become :n :uuid :hex :token, query dropped). Reads net-behaviour/1 when both captures have it, else the `net` block (failed calls and totals). Omit screen/state/device to compare every shared capture (bounded).", ui_schema(json!({
            "ours":{"type":"string"}, "ref":{"type":"string"}, "screen":{"type":"string"}, "state":{"type":"string"}, "device":{"type":"string","description":"a device id or <w>x<h>"} }), &["ours", "ref"])),
        tool("comparegraph_ui_owners", "UI evidence: the files of our web app that draw a registry screen. Registry route -> JSX route table of the root repo -> page file -> its render/import closure (components only, depth default 3), ranked page first, each with `how` (route-element | renders | imports | layout-element) and the route-match `confidence` (exact literal | pattern). A screen with no route literal is `route_unmapped`, never guessed. Reads registry.json under ui_root and the root repo graph of the store.", ui_schema(json!({
            "screen":{"type":"string"}, "product":{"type":"string","description":"registry product and root repo, default massrelay"}, "depth":{"type":"integer","minimum":1,"maximum":6}, "src":{"type":"string","description":"web app folder inside the root repo, default apps/web/src"}, "router":{"type":"string","description":"file holding the <Route> table, default the app root App.tsx"} }), &["screen"])),
        tool("comparegraph_ui_screens_of", "UI evidence: the reverse of ui_owners: which registry screens render a file (page, child at depth N, or layout), for blast radius across screens. Screens with no route literal are listed as unmapped: their blast radius is unknown.", ui_schema(json!({
            "file":{"type":"string","description":"repo-relative path, e.g. apps/web/src/components/shell/Rail.tsx"}, "product":{"type":"string"}, "depth":{"type":"integer","minimum":1,"maximum":6}, "src":{"type":"string"}, "router":{"type":"string"} }), &["file"])),
        tool("comparegraph_ui_graph", "UI evidence: a product's interaction graph (ui-graph/1): reachable screens, depth from the start, orphans vs the registry, dead actions, duplicate paths, cycles, actions per screen. Read-only crawl evidence.", ui_schema(json!({
            "product":{"type":"string"}, "viewport":{"type":"string","description":"default 1440x900"}, "seat":{"type":"string"} }), &["product"])),
        tool("comparegraph_ui_path", "UI evidence: the shortest click path between two screens (or dialogs) of a product's interaction graph, bounded by max_len (default 8, max 20).", ui_schema(json!({
            "product":{"type":"string"}, "from":{"type":"string"}, "to":{"type":"string"}, "viewport":{"type":"string"}, "seat":{"type":"string"}, "max_len":{"type":"integer","minimum":1,"maximum":20} }), &["product", "from", "to"])),
        tool("comparegraph_ui_graph_diff", "UI evidence: two interaction graphs compared: depth to each comparable screen, orphans, dead actions. ref may be `target` (built from target-nav.json).", ui_schema(json!({
            "ours":{"type":"string"}, "ref":{"type":"string"}, "viewport":{"type":"string"}, "seat":{"type":"string"}, "ref_seat":{"type":"string"}, "tree":{"type":"string","description":"target tree: app | router | console"} }), &["ours", "ref"])),
        tool("comparegraph_ui_structure", "UI evidence: a product's design copies (ui-design/1) read as structure (ui-structure/1): navigation placement (top, bottom, left-rail, left-sidebar, none), columns before and in the content, master/detail, how details open, regions with edge, share, own scroll, design tokens, component inventory, and the transitions from the widest desktop to the narrowest phone capture of each screen.", ui_schema(json!({
            "product":{"type":"string"}, "screen":{"type":"string"}, "viewport":{"type":"string"}, "archetype":{"type":"string"} }), &["product"])),
        tool("comparegraph_ui_structure_diff", "UI evidence: two products' screens compared by structure in plain words: navigation placement, column counts, master/detail, how details open, region widths, and what each region became on the phone. Only screens both sides captured.", ui_schema(json!({
            "ours":{"type":"string"}, "ref":{"type":"string"}, "screen":{"type":"string"}, "pair":{"type":"string","description":"OURS=THEIRS screen names, comma separated, for screens that are named differently"} }), &["ours", "ref"])),
        tool("comparegraph_ui_flow_map", "UI evidence: the recorded walk of a product as a map of screen, action label, next screen, with each screen's design copies attached and a mermaid source; out writes one HTML page.", ui_schema(json!({
            "product":{"type":"string"}, "viewport":{"type":"string"}, "seat":{"type":"string"}, "out":{"type":"string","description":"write a one-page HTML overview here"} }), &["product"])),
        tool("comparegraph_ui_journey", "UI evidence: a journey per product: completed, partial at step N, or n/a with the reason, and screens, clicks, decisions, waits, dead ends, time to first useful thing.", ui_schema(json!({
            "journey":{"type":"string"}, "products":{"type":"string","description":"comma list"} }), &["journey"])),
        tool("comparegraph_ui_coverage", "UI evidence: the coverage table of a run (captured / n/a / failed per product); a blank cell makes the run incomplete and is listed.", ui_schema(json!({"run":{"type":"string"}}), &["run"])),
        tool("comparegraph_ui_verify", "UI evidence: the determinism gate. FAILS (check_failed) on any difference, a partial comparison, a key on one side only, an unstable capture, inputs that differ (unless allow_input_drift) or, with integrity, a changed file. For every capture key present in both runs, domHash and metrics must be equal, the image dHash within 4 bits and net.failed equal; every difference is reported (check_failed with the list in data when any). Give run_a and run_b (two runs of one root; refused when they share evidence files) or root_a and root_b (two ui roots holding one run each, matched without the version).", ui_schema(json!({"run_a":{"type":"string"}, "run_b":{"type":"string"}, "root_a":{"type":"string","description":"ui root holding one run"}, "root_b":{"type":"string","description":"ui root holding one run"}, "integrity":{"type":"boolean","description":"also re-hash every evidence file and image blob of both runs against the digests the probe recorded"}}), &[])),
        tool("comparegraph_reviews_rubrics", "Scored reviews: the rubrics on file (kind, item noun, scale, target, each dimension with its definition, target and which items it applies to). Reads files only.", reviews_schema(json!({}), &[])),
        tool("comparegraph_reviews_runs", "Scored reviews: the recorded runs (rubric, repo, commit, date, juror, round, cell counts, below-target count, incomplete, reference counts). Scores are a juror's judgement (confidence inferred); the engine only checks that cited paths and lines exist at the run's commit.", reviews_schema(json!({
            "rubric":{"type":"string"}, "repo":{"type":"string"}, "limit":{"type":"integer","minimum":1,"maximum":2000,"description":"rows listed, default 200"} }), &[])),
        tool("comparegraph_reviews_show", "Scored reviews: one run with every cell (score or na or missing, the juror's note verbatim, each reference and how it resolved: exact, evidence_base, alias or unique_basename; an ambiguous bare name is unresolved with its candidates).", reviews_schema(json!({ "run":{"type":"string","description":"run id <rubric>/<repo>/<date>-r<round>-<juror>"} }), &["run"])),
        tool("comparegraph_reviews_gap", "Scored reviews: the scored cells below target (target from the rubric, never computed), largest gap first then item and dimension, each with the evidence it cites; counts of missing cells and of references resolved, unresolved and ambiguous. Default: every run not superseded by another.", reviews_schema(json!({
            "rubric":{"type":"string"}, "run":{"type":"string"}, "item":{"type":"string"}, "limit":{"type":"integer","minimum":1,"maximum":2000,"description":"rows listed, default 200"} }), &[])),
        tool("comparegraph_reviews_check", "Scored reviews: every run against its files and the clone: store pins, rubric hashes, each reference at the run's commit (path, line span, test name, commit, ui capture), fix commits that are ancestors of the run's commit. Problems answer check_failed; aged_cells lists the cells whose cited span differs at --against (default HEAD): the re-score worklist, never a problem. A missing clone or commit is reported as unavailable, not as a failure.", reviews_schema(json!({ "against":{"type":"string","description":"ref the cited spans are compared against, default HEAD"}, "ui_root":{"type":"string"} }), &[])),
        tool("comparegraph_reviews_findings", "Scored reviews: findings a juror raised (id, item, dimension, severity, status open|fixed|partly|not, title, references, fix commit) with their status in each run of the same rubric and repo, in date and round order.", reviews_schema(json!({ "rubric":{"type":"string"}, "run":{"type":"string"}, "open":{"type":"boolean","description":"only findings not fixed"}, "limit":{"type":"integer","minimum":1,"maximum":2000} }), &[])),
        tool("comparegraph_reviews_trend", "Scored reviews: the scored cells over time, one series per rubric, repo, item and dimension, points in date and round order with the change from first to last.", reviews_schema(json!({ "rubric":{"type":"string"}, "item":{"type":"string"}, "dimension":{"type":"string"}, "limit":{"type":"integer","minimum":1,"maximum":2000} }), &[])),
        tool("comparegraph_doctor", "Report the store, every provider and the evidence providers (the built-in check driver, and REA when installed: its version and the one tested). Returns a compact envelope.", schema(json!({}), &[])),
        // check runs and evidence (CG2): scoregraph's read verbs, run in process; the same envelope as `comparegraph <verb> --json`
        tool("comparegraph_status", "Check runs and reviews: per category (a rubric's `category:`) and item, the latest weighted mean against the target, cells below target, measured-only and missing cells, and the top gaps. Reads only.", reviews_schema(json!({
            "item":{"type":"string"}, "category":{"type":"string"}, "top":{"type":"integer","minimum":1,"maximum":200,"description":"gaps listed, default 5"} }), &[])),
        tool("comparegraph_overview", "Check runs and reviews: every subject (item) with its description and one row per category and dimension: the latest score or measured value per subject, side by side. Reads only.", reviews_schema(json!({}), &[])),
        tool("comparegraph_diff", "Check runs and reviews: what changed between two rounds of a rubric: per cell the score, value, note, time and evidence id in each round and the change. Reads only.", reviews_schema(json!({
            "a":{"type":"integer","minimum":1}, "b":{"type":"integer","minimum":1}, "rubric":{"type":"string"}, "item":{"type":"string"}, "all":{"type":"boolean","description":"list unchanged cells too"} }), &["a", "b"])),
        tool("comparegraph_gaps", "Check runs and reviews: the cells below target ranked by weighted gap; with facets, also the fact differences of ours against the references (a difference annotated deliberate is kept apart, with its reason). Reads only.", reviews_schema(json!({
            "top":{"type":"integer","minimum":1,"maximum":500,"description":"default 10"}, "item":{"type":"string"}, "category":{"type":"string"},
            "facets":{"type":"boolean","description":"also rank fact differences (ours vs refs)"}, "ours":{"type":"string","description":"default ours"}, "refs":{"type":"string","description":"comma list, default every subject with facts other than ours"} }), &[])),
        tool("comparegraph_history", "Check runs and reviews: an item's points across every rubric it was scored in, following its former names (reviews/items.csv `formerly`), so a move between rubrics keeps its trend. Reads only.", reviews_schema(json!({
            "item":{"type":"string"}, "dimension":{"type":"string"} }), &["item"])),
        tool("comparegraph_evidence_show", "Check runs: per cell the one-line description, value, score and verdict, and per context (page, viewport, theme) the time, selector, citation and the stored crop, HTML snippet and page shot (held or pruned). Reads only.", reviews_schema(json!({
            "run":{"type":"string","description":"a run id, or a rubric (its latest check run)"}, "item":{"type":"string"}, "dimension":{"type":"string"} }), &["run"])),
        tool("comparegraph_compare", "Subject facts (nav, tokens, layout, cards, flows, shapes, anatomy, rules) of two items side by side, cell by cell (key, viewport, state, variant), each side combined across sources: same, differs, only one side, unknown (not observed: never read as absent), deliberate, or the status authored on a fact (match, close, gap, later, ours_extra), with both positions, seen-at and evidence; with anatomy, per page type and viewport the section order of both. Reads only.", reviews_schema(json!({
            "a":{"type":"string","description":"e.g. ours"}, "b":{"type":"string","description":"the reference"}, "facet":{"type":"string","description":"nav|tokens|layout|cards|flows|shapes|anatomy|rules; default all"},
            "key":{"type":"string","description":"key glob, `*` any run"}, "viewport":{"type":"string"}, "state":{"type":"string"}, "variant":{"type":"string"},
            "status":{"type":"string","description":"only rows of this status"}, "latest_only":{"type":"boolean","description":"each subject's latest set alone, no source merge"} }), &["a", "b"])),
        tool("comparegraph_facts_list", "Subject facts: per item and facet the latest set of every source combined, the sources listed and the cells two sources disagree on counted. Reads only.", reviews_schema(json!({
            "item":{"type":"string"}, "facet":{"type":"string"}, "latest_only":{"type":"boolean"} }), &[])),
        tool("comparegraph_facts_query", "Subject facts: one item's facts combined across sources in reading order (facet, viewport, region, column, order, key), each with value, position (region, column, order, fold), state, variant, authored status, seen-at, source and evidence. A viewport/state/variant filter keeps facts that have it or hold in every one. Answers where an element sits, in which state, and what a page, menu or ticket combination shows. Reads only.", reviews_schema(json!({
            "item":{"type":"string"}, "facet":{"type":"string"}, "key":{"type":"string","description":"key glob, `*` any run"}, "viewport":{"type":"string"}, "state":{"type":"string"},
            "variant":{"type":"string"}, "region":{"type":"string","description":"header|nav|main|side|footer|toolbar|sheet|modal|overlay"},
            "contains":{"type":"string","description":"value holds this text (list element or substring)"}, "latest_only":{"type":"boolean"} }), &["item"])),
        tool("comparegraph_facts_changes", "Subject facts: what changed for an item since a date (YYYY-MM-DD or ISO time), a round (r3) or another item's latest set (item:ours = since our last capture): per cell added, gone or changed, before and after with seen-at. Reads only.", reviews_schema(json!({
            "item":{"type":"string"}, "since":{"type":"string"}, "facet":{"type":"string"}, "latest_only":{"type":"boolean"} }), &["item", "since"])),
        tool("comparegraph_facts_register", "Subject facts: the parity register of a pair, one row per cell and per declaration no fact names: element, theirs (position | content), ours, status (match, close, gap, deliberate, ours_extra, later), reason, evidence, seen-at, and counts per status. Reads only (the CLI's --out writes CSV and markdown).", reviews_schema(json!({
            "a":{"type":"string","description":"e.g. ours"}, "b":{"type":"string","description":"the reference"}, "facet":{"type":"string"}, "latest_only":{"type":"boolean"} }), &["a", "b"])),
        tool("comparegraph_snapshot_list", "Replayable web snapshots: each stored page capture (HAR with bodies) by item, page and viewport, its time, request count, completeness and whether the HAR is still held. Reads only.", reviews_schema(json!({
            "item":{"type":"string"} }), &[])),
        tool("comparegraph_snapshot_diff", "Replayable web snapshots: did the page change? Two snapshots compared by request line and body hash: changed, same, or unknown when a side is incomplete (never `same` over a missing body). `a` alone diffs the latest two of its page; `a` = ITEM with `b` = PAGE@VIEWPORT works too. Reads only.", reviews_schema(json!({
            "a":{"type":"string"}, "b":{"type":"string"} }), &["a"])),
    ]
}

/// The CG2 read tools: scoregraph verbs run in process (`comparegraph <verb> ... --json`), the argument list built from the tool's
/// arguments. Unknown arguments are refused as on every tool.
fn score_argv(name: &str, a: &Value) -> Option<Result<Vec<String>, String>> {
    let (verb, known): (&[&str], &[&str]) = match name {
        "comparegraph_status" => (&["status"], &["item", "category", "top"]),
        "comparegraph_overview" => (&["overview"], &[]),
        "comparegraph_diff" => (&["diff"], &["a", "b", "rubric", "item", "all"]),
        "comparegraph_gaps" => (&["gaps"], &["top", "item", "category", "facets", "ours", "refs"]),
        "comparegraph_history" => (&["history"], &["item", "dimension"]),
        "comparegraph_evidence_show" => (&["evidence", "show"], &["run", "item", "dimension"]),
        "comparegraph_compare" => (&["compare"], &["a", "b", "facet", "key", "viewport", "state", "variant", "status", "latest_only"]),
        "comparegraph_facts_list" => (&["facts", "list"], &["item", "facet", "latest_only"]),
        "comparegraph_facts_query" => (&["facts", "query"], &["item", "facet", "key", "viewport", "state", "variant", "region", "contains", "latest_only"]),
        "comparegraph_facts_changes" => (&["facts", "changes"], &["item", "since", "facet", "latest_only"]),
        "comparegraph_facts_register" => (&["facts", "register"], &["a", "b", "facet", "latest_only"]),
        "comparegraph_snapshot_list" => (&["snapshot", "list"], &["item"]),
        "comparegraph_snapshot_diff" => (&["snapshot", "diff"], &["a", "b"]),
        _ => return None,
    };
    Some((|| {
        let obj = a.as_object().ok_or("arguments must be an object")?;
        if let Some(k) = obj.keys().find(|k| !known.contains(&k.as_str()) && k.as_str() != "reviews_root") {
            return Err(format!("unknown argument {k}"));
        }
        let val = |k: &str| -> Result<Option<String>, String> {
            match obj.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(Value::Number(n)) => Ok(Some(n.to_string())),
                Some(Value::Bool(b)) => Ok(Some(b.to_string())),
                Some(_) => Err(format!("{k} must be a string, number or boolean")),
            }
        };
        let mut v: Vec<String> = verb.iter().map(|s| s.to_string()).collect();
        // positionals first, in the verb's order
        let positional: &[&str] = match name {
            "comparegraph_history" => &["item"],
            "comparegraph_evidence_show" => &["run"],
            "comparegraph_compare" | "comparegraph_snapshot_diff" | "comparegraph_facts_register" => &["a", "b"],
            _ => &[],
        };
        for k in positional {
            if let Some(x) = val(k)? {
                v.push(x);
            }
        }
        if name == "comparegraph_diff" {
            let (x, y) = (val("a")?.ok_or("a is required")?, val("b")?.ok_or("b is required")?);
            v.extend(["--round".into(), x, y]);
        }
        for k in known.iter().filter(|k| !positional.contains(k) && !(name == "comparegraph_diff" && matches!(**k, "a" | "b"))) {
            match obj.get(*k) {
                // an argument `latest_only` is the flag `--latest-only`
                Some(Value::Bool(true)) => v.push(format!("--{}", k.replace('_', "-"))),
                Some(Value::Bool(false)) | None | Some(Value::Null) => {}
                _ => {
                    if let Some(x) = val(k)? {
                        v.extend([format!("--{}", k.replace('_', "-")), x]);
                    }
                }
            }
        }
        if let Some(r) = val("reviews_root")? {
            v.extend(["--reviews-root".into(), r]);
        }
        if name != "comparegraph_facts_list" {
            v.push("--json".into()); // `facts list` answers JSON only
        }
        Ok(v)
    })())
}

fn str_arg(a: &Value, k: &str) -> Result<Option<String>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{k} must be a string")),
    }
}
fn req(a: &Value, k: &str) -> Result<String, String> {
    str_arg(a, k)?.ok_or_else(|| format!("missing required argument {k}"))
}
fn limit_arg(a: &Value) -> Result<usize, String> {
    match a.get("limit") {
        None | Some(Value::Null) => Ok(50),
        Some(v) => v
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| "limit must be a non-negative integer".to_string()),
    }
}

fn uint_arg(a: &Value, k: &str, default: usize) -> Result<usize, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| format!("{k} must be a non-negative integer")),
    }
}
fn conf_arg(a: &Value) -> Result<f64, String> {
    match a.get("min_confidence") {
        None | Some(Value::Null) => Ok(0.5),
        Some(v) => v
            .as_f64()
            .ok_or_else(|| "min_confidence must be a number".to_string()),
    }
}

fn command(name: &str, a: &Value) -> Result<Cmd, String> {
    if !a.is_object() {
        return Err("arguments must be an object".into());
    }
    // the arguments every ui tool shares (ui_schema)
    const UI_COMMON: &[&str] = &["allow_input_drift", "cursor", "page_size", "locale", "theme"];
    let known: &[&str] = match name {
        "comparegraph_check" | "comparegraph_doctor" => &[],
        "comparegraph_repos" => &["limit", "cursor", "archived", "all", "no_port", "stale"],
        "comparegraph_relevance" => &["policy", "family", "explain", "class", "as_of", "limit", "cursor"],
        "comparegraph_governance_verify" => &[],
        "comparegraph_search" => &["query", "repo", "kind", "limit", "cursor"],
        "comparegraph_show" => &["repo", "qualified_name", "detail", "max_callers"],
        "comparegraph_communities" => &["repo", "limit", "cursor"],
        "comparegraph_traverse" => &[
            "repo", "qualified_name", "direction", "depth", "max_nodes", "kinds", "min_confidence", "limit", "cursor",
        ],
        "comparegraph_impact" => &[
            "repo", "qualified_name", "files", "depth", "max_nodes", "min_confidence", "limit", "cursor",
        ],
        "comparegraph_tests_for" => &["repo", "qualified_name", "max_nodes", "min_confidence", "limit", "cursor"],
        "comparegraph_entry_points" | "comparegraph_dead_code" => {
            &["repo", "limit", "cursor", "min_confidence"]
        }
        "comparegraph_health" => &["repo", "limit"],
        "comparegraph_families" => &[],
        "comparegraph_map" => &["repo", "family", "feature", "limit"],
        "comparegraph_delta" => &["repo", "base", "head", "family", "max_nodes", "whole_tree", "build_missing", "refresh"],
        "comparegraph_absent_check" => &["repo", "family", "feature", "searched", "include_non_code"],
        "comparegraph_relate" => &["repo", "family"],
        "comparegraph_claims" => &["repo", "family", "feature", "history"],
        "comparegraph_matrix" => &["family", "relate", "reach", "layer"],
        "comparegraph_parity" => &["family", "repo"],
        "comparegraph_surfaces" => &["repo", "a11y_dir", "product"],
        "comparegraph_scorecard" => &["registry", "repo", "surface", "features", "reviews_root", "limit", "lifecycle"],
        "comparegraph_reviews_rubrics" => &["reviews_root"],
        "comparegraph_reviews_runs" => &["rubric", "repo", "limit", "reviews_root"],
        "comparegraph_reviews_show" => &["run", "reviews_root"],
        "comparegraph_reviews_gap" => &["rubric", "run", "item", "limit", "reviews_root"],
        "comparegraph_reviews_check" => &["against", "ui_root", "reviews_root"],
        "comparegraph_reviews_findings" => &["rubric", "run", "open", "limit", "reviews_root"],
        "comparegraph_reviews_trend" => &["rubric", "item", "dimension", "limit", "reviews_root"],
        n if n.starts_with("comparegraph_ui_") => match n {
            "comparegraph_ui_products" => &["ui_root", "max_nodes"],
            "comparegraph_ui_screens" | "comparegraph_ui_system" => &["product", "ui_root", "max_nodes"],
            "comparegraph_ui_show" => &["product", "screen", "state", "viewport", "seat", "ui_root", "max_nodes"],
            "comparegraph_ui_diff" => &["target", "ours", "ref", "state", "viewport", "ref_viewport", "seat", "ref_seat", "ui_root", "max_nodes"],
            "comparegraph_ui_matrix" => &["family", "state", "viewport", "devices", "net", "map", "ui_root", "max_nodes"],
            "comparegraph_ui_flow" => &["product", "task", "ui_root", "max_nodes"],
            "comparegraph_ui_nav" => &["product", "viewport", "seat", "ui_root", "max_nodes"],
            "comparegraph_ui_nav_diff" => &["ours", "ref", "viewport", "seat", "ref_seat", "ui_root", "max_nodes"],
            "comparegraph_ui_owners" => &["screen", "product", "depth", "src", "router", "ui_root", "max_nodes"],
            "comparegraph_ui_screens_of" => &["file", "product", "depth", "src", "router", "ui_root", "max_nodes"],
            "comparegraph_ui_net_diff" => &["ours", "ref", "screen", "state", "device", "ui_root", "max_nodes"],
            "comparegraph_ui_graph" => &["product", "viewport", "seat", "ui_root", "max_nodes"],
            "comparegraph_ui_path" => &["product", "from", "to", "viewport", "seat", "max_len", "ui_root", "max_nodes"],
            "comparegraph_ui_graph_diff" => &["ours", "ref", "viewport", "seat", "ref_seat", "tree", "ui_root", "max_nodes"],
            "comparegraph_ui_journey" => &["journey", "products", "ui_root", "max_nodes"],
            "comparegraph_ui_coverage" => &["run", "ui_root", "max_nodes"],
            "comparegraph_ui_verify" => &["run_a", "run_b", "root_a", "root_b", "integrity", "ui_root", "max_nodes"],
            "comparegraph_ui_limits" => &["ui_root", "max_nodes"],
            "comparegraph_ui_structure" => &["product", "screen", "viewport", "archetype", "ui_root", "max_nodes"],
            "comparegraph_ui_structure_diff" => &["ours", "ref", "screen", "pair", "ui_root", "max_nodes"],
            "comparegraph_ui_flow_map" => &["product", "viewport", "seat", "out", "ui_root", "max_nodes"],
            _ => return Err(format!("unknown tool {name}")),
        },
        "comparegraph_claim" => &[
            "repo", "feature", "family", "verdict", "author", "at", "searched", "read_hits", "note", "ref", "surface", "layer",
        ],
        _ => return Err(format!("unknown tool {name}")),
    };
    if let Some(k) = a
        .as_object()
        .unwrap()
        .keys()
        .find(|k| !known.contains(&k.as_str()) && !(k.as_str() == "ref" && REF_TOOLS.contains(&name)) && !(name.starts_with("comparegraph_ui_") && UI_COMMON.contains(&k.as_str())))
    {
        return Err(format!("unknown argument {k}"));
    }
    Ok(match name {
        "comparegraph_repos" => {
            let flag = |k: &str| -> Result<bool, String> {
                match a.get(k) {
                    None | Some(Value::Null) => Ok(false),
                    Some(Value::Bool(b)) => Ok(*b),
                    Some(_) => Err(format!("{k} must be a boolean")),
                }
            };
            if flag("archived")? && flag("all")? {
                return Err("archived and all exclude each other".into());
            }
            Cmd::Repos {
                limit: limit_arg(a)?,
                cursor: str_arg(a, "cursor")?,
                archived: flag("archived")?,
                all: flag("all")?,
                no_port: flag("no_port")?,
                stale: flag("stale")?,
                policy: None,
            }
        }
        "comparegraph_relevance" => Cmd::Relevance {
            policy: str_arg(a, "policy")?.map(PathBuf::from),
            family: str_arg(a, "family")?,
            explain: str_arg(a, "explain")?,
            class: str_arg(a, "class")?,
            as_of: str_arg(a, "as_of")?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
        "comparegraph_governance_verify" => Cmd::Governance { what: GovernanceCmd::Verify },
        // the MCP check is a true read: never --mark
        "comparegraph_check" => Cmd::Check { mark: false, recompute: false, deep: false, by: None },
        "comparegraph_doctor" => Cmd::Doctor { bin: None, brief: false },
        "comparegraph_search" => Cmd::Search {
            query: req(a, "query")?,
            repo: str_arg(a, "repo")?,
            kind: str_arg(a, "kind")?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
        "comparegraph_show" => Cmd::Show {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            qualified_name: req(a, "qualified_name")?,
            detail: str_arg(a, "detail")?,
            max_callers: uint_arg(a, "max_callers", 50)?,
        },
        "comparegraph_traverse" => Cmd::Traverse {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            qualified_name: req(a, "qualified_name")?,
            direction: str_arg(a, "direction")?.unwrap_or_else(|| "both".into()),
            depth: uint_arg(a, "depth", 3)?,
            max_nodes: uint_arg(a, "max_nodes", 200)?,
            kinds: str_arg(a, "kinds")?.unwrap_or_else(|| "calls,extends,implements".into()),
            min_confidence: conf_arg(a)?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
        "comparegraph_impact" => Cmd::Impact {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            qualified_name: str_arg(a, "qualified_name")?,
            file: match a.get("files") {
                None | Some(Value::Null) => vec![],
                Some(Value::Array(v)) => v
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .map(String::from)
                            .ok_or_else(|| "files must be an array of strings".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err("files must be an array of strings".into()),
            },
            depth: uint_arg(a, "depth", 5)?,
            max_nodes: uint_arg(a, "max_nodes", 500)?,
            min_confidence: conf_arg(a)?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
        "comparegraph_tests_for" => Cmd::TestsFor {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            qualified_name: req(a, "qualified_name")?,
            max_nodes: uint_arg(a, "max_nodes", 200)?,
            min_confidence: conf_arg(a)?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
        "comparegraph_entry_points" => Cmd::EntryPoints {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
            min_confidence: conf_arg(a)?,
        },
        "comparegraph_dead_code" => Cmd::DeadCode {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
            min_confidence: conf_arg(a)?,
        },
        "comparegraph_delta" => Cmd::Delta {
            repo: req(a, "repo")?,
            base: req(a, "base")?,
            head: req(a, "head")?,
            family: str_arg(a, "family")?,
            max_nodes: uint_arg(a, "max_nodes", 200)?,
            whole_tree: a.get("whole_tree").and_then(Value::as_bool).unwrap_or(false),
            build_missing: a.get("build_missing").and_then(Value::as_bool).unwrap_or(false),
            refresh: a.get("refresh").and_then(Value::as_bool).unwrap_or(false),
        },
        "comparegraph_health" => Cmd::Health {
            repo: req(a, "repo")?,
            limit: limit_arg(a)?,
            top: None,
            baseline: None,
            check: None,
            ratchet_dead_code: false,
        },
        "comparegraph_families" => Cmd::Family {
            what: FamilyCmd::List,
        },
        "comparegraph_map" => Cmd::Map {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            family: req(a, "family")?,
            feature: str_arg(a, "feature")?,
            limit: match a.get("limit") {
                None | Some(Value::Null) => 5,
                Some(v) => match v.as_u64() {
                    Some(n @ 1..=50) => n as usize,
                    _ => return Err("limit must be an integer in 1..50".to_string()),
                },
            },
        },
        "comparegraph_absent_check" => Cmd::AbsentCheck {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            family: req(a, "family")?,
            feature: req(a, "feature")?,
            searched: str_arg(a, "searched")?,
            include_non_code: match a.get("include_non_code") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("include_non_code must be a boolean".into()),
            },
        },
        "comparegraph_relate" => Cmd::Relate {
            repo: str_arg(a, "repo")?,
            family: str_arg(a, "family")?,
            stored: true,
        },
        "comparegraph_claims" => Cmd::Claims {
            repo: str_arg(a, "repo")?,
            family: str_arg(a, "family")?,
            feature: str_arg(a, "feature")?,
            history: match a.get("history") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("history must be a boolean".into()),
            },
        },
        n if n.starts_with("comparegraph_ui_") => {
            let s = |k: &str| str_arg(a, k);
            let flag = |k: &str| -> Result<bool, String> { match a.get(k) { None | Some(Value::Null) => Ok(false), Some(Value::Bool(b)) => Ok(*b), Some(_) => Err(format!("{k} must be a boolean")) } };
            let state = || -> Result<String, String> { Ok(s("state")?.unwrap_or_else(|| "populated".into())) };
            let what = match n {
                "comparegraph_ui_products" => UiCmd::Products,
                "comparegraph_ui_screens" => UiCmd::Screens { product: req(a, "product")? },
                "comparegraph_ui_system" => UiCmd::System { product: req(a, "product")? },
                "comparegraph_ui_show" => UiCmd::Show { product: req(a, "product")?, screen: req(a, "screen")?, state: state()?, viewport: s("viewport")?, seat: s("seat")? },
                "comparegraph_ui_diff" => UiCmd::Diff {
                    target: req(a, "target")?, ours: req(a, "ours")?, refp: req(a, "ref")?, state: state()?, viewport: s("viewport")?, ref_viewport: s("ref_viewport")?, seat: s("seat")?, ref_seat: s("ref_seat")?,
                },
                "comparegraph_ui_matrix" => UiCmd::Matrix { map: s("map")?.map(PathBuf::from), family: req(a, "family")?, state: state()?, viewport: s("viewport")?, devices: s("devices")?, net: match a.get("net") { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(_) => return Err("net must be a boolean".into()) } },
                "comparegraph_ui_flow" => UiCmd::Flow { product: req(a, "product")?, task: req(a, "task")? },
                "comparegraph_ui_nav" => UiCmd::Nav { product: req(a, "product")?, viewport: s("viewport")?, seat: s("seat")? },
                "comparegraph_ui_nav_diff" => UiCmd::NavDiff { ours: req(a, "ours")?, refp: req(a, "ref")?, viewport: s("viewport")?, seat: s("seat")?, ref_seat: s("ref_seat")? },
                "comparegraph_ui_net_diff" => UiCmd::NetDiff { ours: req(a, "ours")?, refp: req(a, "ref")?, screen: s("screen")?, state: s("state")?, device: s("device")? },
                "comparegraph_ui_owners" => UiCmd::Owners { screen: req(a, "screen")?, product: s("product")?, depth: match a.get("depth") { None | Some(Value::Null) => None, Some(_) => Some(uint_arg(a, "depth", 3)?) }, src: s("src")?, router: s("router")? },
                "comparegraph_ui_screens_of" => UiCmd::ScreensOf { file: req(a, "file")?, product: s("product")?, depth: match a.get("depth") { None | Some(Value::Null) => None, Some(_) => Some(uint_arg(a, "depth", 3)?) }, src: s("src")?, router: s("router")? },
                "comparegraph_ui_graph" => UiCmd::Graph { product: req(a, "product")?, viewport: s("viewport")?, seat: s("seat")? },
                "comparegraph_ui_path" => UiCmd::Path { product: req(a, "product")?, from: req(a, "from")?, to: req(a, "to")?, viewport: s("viewport")?, seat: s("seat")?, max_len: uint_arg(a, "max_len", 8)? },
                "comparegraph_ui_graph_diff" => UiCmd::GraphDiff { ours: req(a, "ours")?, refp: req(a, "ref")?, viewport: s("viewport")?, seat: s("seat")?, ref_seat: s("ref_seat")?, tree: s("tree")? },
                "comparegraph_ui_journey" => UiCmd::Journey { journey: req(a, "journey")?, products: s("products")? },
                "comparegraph_ui_coverage" => UiCmd::Coverage { run: req(a, "run")? },
                "comparegraph_ui_limits" => UiCmd::Limits,
                "comparegraph_ui_structure" => UiCmd::Structure { product: req(a, "product")?, screen: s("screen")?, viewport: s("viewport")?, archetype: s("archetype")? },
                "comparegraph_ui_structure_diff" => UiCmd::StructureDiff { ours: req(a, "ours")?, refp: req(a, "ref")?, screen: s("screen")?, pair: s("pair")?.map(|p| p.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default() },
                "comparegraph_ui_flow_map" => UiCmd::FlowMap { product: req(a, "product")?, viewport: s("viewport")?, seat: s("seat")?, out: s("out")?.map(std::path::PathBuf::from) },
                _ => UiCmd::Verify { run_a: s("run_a")?, run_b: s("run_b")?, root_a: s("root_a")?.map(PathBuf::from), root_b: s("root_b")?.map(PathBuf::from), integrity: flag("integrity")? },
            };
            Cmd::Ui {
                ui_root: s("ui_root")?.map(PathBuf::from),
                max_nodes: uint_arg(a, "max_nodes", 200)?,
                allow_input_drift: flag("allow_input_drift")?,
                cursor: s("cursor")?,
                page_size: match a.get("page_size") { None | Some(Value::Null) => None, Some(_) => Some(uint_arg(a, "page_size", 50)?) },
                locale: s("locale")?,
                theme: s("theme")?,
                what,
            }
        }
        "comparegraph_matrix" => Cmd::Matrix {
            family: req(a, "family")?,
            relate: match a.get("relate") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("relate must be a boolean".into()),
            },
            reach: str_arg(a, "reach")?,
            layer: str_arg(a, "layer")?,
        },
        n if n.starts_with("comparegraph_reviews_") => {
            let limit = match a.get("limit") {
                None | Some(Value::Null) => None,
                Some(_) => Some(uint_arg(a, "limit", 200)?),
            };
            let what = match n {
                "comparegraph_reviews_rubrics" => ReviewsCmd::Rubrics,
                "comparegraph_reviews_runs" => ReviewsCmd::Runs { rubric: str_arg(a, "rubric")?, repo: str_arg(a, "repo")?, limit },
                "comparegraph_reviews_show" => ReviewsCmd::Show { run: req(a, "run")? },
                "comparegraph_reviews_check" => ReviewsCmd::Check { against: str_arg(a, "against")?, ui_root: str_arg(a, "ui_root")?.map(PathBuf::from) },
                "comparegraph_reviews_findings" => ReviewsCmd::Findings { rubric: str_arg(a, "rubric")?, run: str_arg(a, "run")?, open: matches!(a.get("open"), Some(Value::Bool(true))), limit },
                "comparegraph_reviews_trend" => ReviewsCmd::Trend { rubric: str_arg(a, "rubric")?, item: str_arg(a, "item")?, dimension: str_arg(a, "dimension")?, limit },
                _ => ReviewsCmd::Gap { rubric: str_arg(a, "rubric")?, run: str_arg(a, "run")?, item: str_arg(a, "item")?, limit, gate: None, baseline: None },
            };
            Cmd::Reviews { reviews_root: str_arg(a, "reviews_root")?.map(PathBuf::from), what }
        }
        "comparegraph_scorecard" => Cmd::Scorecard {
            registry: PathBuf::from(req(a, "registry")?),
            repo: str_arg(a, "repo")?,
            surface: str_arg(a, "surface")?,
            features: matches!(a.get("features"), Some(Value::Bool(true))),
            reviews_root: str_arg(a, "reviews_root")?.map(PathBuf::from),
            limit: match a.get("limit") {
                None | Some(Value::Null) => None,
                Some(_) => Some(uint_arg(a, "limit", 200)?),
            },
            lifecycle: str_arg(a, "lifecycle")?.map(PathBuf::from),
        },
        "comparegraph_surfaces" => Cmd::Surfaces { repo: str_arg(a, "repo")?, a11y_dir: str_arg(a, "a11y_dir")?.map(PathBuf::from), product: str_arg(a, "product")? },
        "comparegraph_parity" => Cmd::Parity { family: req(a, "family")?, repo: str_arg(a, "repo")? },
        "comparegraph_claim" => {
            if a.get("ref").is_some_and(|v| !v.is_null()) {
                return Err("claims record a repository's head; a ref run (build --ref) is only for delta".into());
            }
            let author = req(a, "author")?;
            if author.trim().is_empty() {
                return Err("author must not be empty".into());
            }
            let at = match a.get("at") {
                None | Some(Value::Null) => vec![],
                Some(Value::Array(v)) => v
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .map(String::from)
                            .ok_or_else(|| "at must be an array of strings".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err("at must be an array of strings".into()),
            };
            let read_hits = match a.get("read_hits") {
                None | Some(Value::Null) => vec![],
                Some(Value::Array(v)) => v
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .map(String::from)
                            .ok_or_else(|| "read_hits must be an array of strings".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err("read_hits must be an array of strings".into()),
            };
            let searched = str_arg(a, "searched")?;
            if req(a, "verdict")? == "none" && searched.as_deref().is_none_or(|s| s.trim().is_empty()) {
                return Err("a none claim over MCP needs `searched` terms; the graph-backed absence is recorded only from the CLI (`claim ... none` without --searched). Read comparegraph_absent_check first".into());
            }
            Cmd::Claim {
                repo: Some(req(a, "repo")?),
                feature: Some(req(a, "feature")?),
                verdict: Some(req(a, "verdict")?),
                author: Some(author),
                family: str_arg(a, "family")?,
                at,
                searched,
                read_hits,
                note: str_arg(a, "note")?,
                git_ref: None,
                batch: None,
                at_commit: None,
                anchor: vec![],
                expect: vec![],
                allow_comment: false,
                out_of_subset: None,
                no_reach: false,
                surface: str_arg(a, "surface")?,
                layer: str_arg(a, "layer")?,
                expect_literal: false,
                reanchor: false,
                dry_run: false,
            }
        }
        _ => Cmd::Communities {
            git_ref: None, // the MCP adapter carries `ref` on the Cli
            repo: req(a, "repo")?,
            limit: limit_arg(a)?,
            cursor: str_arg(a, "cursor")?,
        },
    })
}

fn call(root: &Path, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let empty = json!({});
    let args = match params.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(v) => v,
    };
    let git_ref = match str_arg(args, "ref") {
        Ok(r) if r.is_none() || REF_TOOLS.contains(&name) => r,
        _ => None,
    };
    if let Some(argv) = score_argv(name, args) {
        let (text, is_error) = match argv {
            Err(m) => (Envelope::err(&crate::application::output_schema::verb_of_tool(name), &AppError::InvalidArguments(m)).to_json(), true),
            Ok(v) => {
                let mut full: Vec<std::ffi::OsString> = vec!["scoregraph".into(), "--root".into(), root.as_os_str().to_os_string()];
                full.extend(v.into_iter().map(Into::into));
                let o = scoregraph::run_args(full);
                match serde_json::from_str::<Value>(o.stdout.trim()) {
                    Ok(mut e) => {
                        // the MCP error contract carries a recovery for every code (the CLI envelope of scoregraph has none)
                        if e["ok"] == false && e["error"].is_object() && e["error"]["recovery"].is_null() {
                            e["error"]["recovery"] = crate::application::catalog::recovery(e["error"]["code"].as_str().unwrap_or(""));
                        }
                        (e.to_string(), e["ok"] != true)
                    }
                    Err(_) => (Envelope::err(&crate::application::output_schema::verb_of_tool(name), &AppError::InvalidArguments(o.stderr.trim().to_string())).to_json(), true),
                }
            }
        };
        let structured = serde_json::from_str::<Value>(&text).ok();
        return json!({ "content": [{"type":"text","text":text}], "structuredContent": structured, "isError": is_error });
    }
    let (text, is_error, structured) = match command(name, args) {
        Err(m) => {
            let verb = name.strip_prefix("comparegraph_").unwrap_or("mcp");
            let text = Envelope::err(verb, &AppError::InvalidArguments(m)).to_json();
            let structured = serde_json::from_str::<Value>(&text).ok();
            (text, true, structured)
        }
        Ok(cmd) => {
            let env = envelope_for(&Cli {
                root: PathBuf::from(root),
                pretty: false,
                allow_unverified: false,
                root_map: vec![],
                wait: None,
                git_ref,
                cmd,
            });
            let text = env.to_json();
            let structured = serde_json::from_str::<Value>(&text).ok();
            (text, !env.ok, structured)
        }
    };
    // structuredContent is the very envelope the text carries (MCP 2025-06-18): the outputSchema describes it
    json!({ "content": [{"type":"text","text":text}], "structuredContent": structured, "isError": is_error })
}

fn err(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc":"2.0", "id": id, "error": {"code":code,"message":message} })
}

/// Handle one line; None means no reply (notification).
fn handle(root: &Path, line: &str) -> Option<Value> {
    let v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return Some(err(Value::Null, -32700, "parse error")),
    };
    let id = v.get("id").cloned();
    let method = v.get("method").and_then(Value::as_str);
    if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0") || method.is_none() || !v.is_object()
    {
        return Some(err(id.unwrap_or(Value::Null), -32600, "invalid request"));
    }
    let id = id?; // notification: no reply
    let method = method.unwrap();
    let params = v.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => json!({ "protocolVersion": PROTOCOL, "capabilities": {"tools": {}},
                                "serverInfo": {"name":"comparegraph","version":env!("CARGO_PKG_VERSION")} }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => call(root, &params),
        _ => return Some(err(id, -32601, "method not found")),
    };
    Some(json!({ "jsonrpc":"2.0", "id": id, "result": result }))
}

pub fn serve<R: BufRead, W: Write>(root: &Path, mut input: R, mut out: W) {
    crate::application::register_engine();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match input.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&buf);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle(root, &line) {
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}
