# Design notes for review

Every provisional (P) choice in the analysis layer (Plan 3), one row each. Nothing here is validated against a real
taxonomy author yet; each row says what would make us change it.

| choice | alternative | why provisional | what would change it |
|---|---|---|---|
| tiers basics / common / extra / candidate (plus `retired`) | a numeric priority | names chosen ad hoc | a real taxonomy author's needs |
| `family propose` group = most common community-label last segment, else `misc` | cluster terms by co-occurrence | cheap first cut | groups judged wrong on real corpora |
| `family propose` occurrence counts double-count keywords that are also symbol tokens | count each source once | affects ranking only | a ranking that visibly misleads |
| feature terms = tokens of group, slug and title; the definition is not used | include definition words | definitions are noisy prose | recall measured too low |
| a feature is touched by a symbol OR a community candidate | require a symbol | communities give recall on module-level features | false `related` bands |
| bands: related at or above 0.5, adjacent at or above 0.2 | calibrated thresholds | arbitrary | thresholds measured on labelled clones |
| a `none` backed by the engine's own search is `derived` | `observed` or `inferred` | the search is the engine's, the judgement is the author's | a reviewer who reads it differently |
| no MCP decide tool; a decision is a CLI act | an MCP tool requiring `by` | keeps adopt/reject a human act | the maintainer's call |
| `relate` over MCP reads stored rows only and does not compute | compute on call | keeps MCP read-only except `claim` | agents needing fresh scores in one call |
| matrix: a stale location shows `unknown*`; prevalence counts comparators only, root excluded | count the root; show the old verdict | a stale cell must not read as evidence | users who want the last verdict visible |
| communities: connected components over import and call file edges, split by directory above 30% of files (minimum 8) | label propagation or Leiden | deterministic and cheap | flat packages (srclight 50%) need a graph split |
| relatedness rows keyed by pack hash (sha256 of the active `<id>\t<title>` lines); reads prefer the current pack | one row per run | a pack edit must re-score without a rebuild | a pack content change that the hash misses (definitions are not hashed) |
| a `none` claim's `--searched` matches whole identifier tokens by prefix (`retry` finds `retry_with_backoff`, `backoff` does not); text with no token is refused | substring search | cheap, FTS-backed, deterministic | an absence claim passes because the stem was wrong; search several stems |
| a location becomes stale only when `comparegraph check` runs | verify on every read | reads stay cheap and side-effect free | a vault or matrix read before `check` shows a stale claim as current |
| relatedness `pack_hash` covers id and title only | hash definitions too | hashing definitions would re-score on every wording tweak | a definition-only edit does not re-score the stored relatedness |
| `add` accepts a non-git folder (lane study, null head and licence) | require git | lets a local folder be studied | no provenance for the clone |
| `propose` hit its `--max` cap on the proof corpus | raise the default | bounded output | candidates beyond the cap are not shown |
| vault descriptions are template-built from stored facts, not summaries | a model-written summary per note | keeps the vault deterministic and model-free | triage by template may prove too thin; revisit then |
| history notes render claim and decision trails as documents (full history also in the JSON export) | trails only in JSON | a reader of the vault sees what was superseded and when | history notes grow with every claim row |
| the method skills are not yet installed for users (no plugin manifest, no entry skill); the vault's AGENTS.md carries only the short workflow | ship skills with the vault | the skills are not packaged yet | agents outside this repo never see the full method |
| superpowers parity gaps for the repo itself: no .claude-plugin manifest, no skills/ folder with an entry skill, no AGENTS.md or CLAUDE.md for contributors, no CHANGELOG or CONTRIBUTING, no CI, no hooks | adopt them now | out of scope for the vault task | contributors and agents get no guidance from the repo |
| the core code graph is NOT on par with mature engines (measured on code-review-graph's source: 3 edge kinds, contains/imports/calls; 24% of call edges are name-only guesses at confidence 0.5; relative imports only; one-hop queries; no incremental build) | claim parity | an honest measurement | parity path: the code-review-graph adapter plus multi-hop traversal and impact tools |

## Open items carried from Plans 1 and 2

- srclight-style flat packages: one directory holds the whole package, so the directory split cannot divide it; communities
  there need a graph split.
- The Perl grammar resolves only via Cargo.lock (the upstream version was yanked).
- `parse().unwrap_or` fallbacks in the store hide malformed stored values instead of reporting them.
- The repo head is not refreshed on each run.
- git calls could set `GIT_OPTIONAL_LOCKS=0` and disable fsmonitor.
- `check` does not report leftover `running` runs.
- History was squashed into one clean root commit on 2026-10-12; the old history branch was deleted the same day.
- Non-code files become symbols: the taken parser layer records a Dockerfile `FROM python:3.12-slim` as a `class` (seen on the srclight proof vault, 2026-10-12). Decide whether config/infra languages (Dockerfile, YAML, TOML, HCL, CSS, HTML) should produce symbols at all, or only file nodes, so communities, search and `map` are not polluted.
- Wording in generated descriptions is not pluralised ("1 claims", "1 files"); cosmetic, template-level.

Task 6 (2026-10-12): `typed_receiver_method` resolves `r.m()` from a type declared in the caller (`Square r`, `r: Square`), not inferred. The vendored Java extractor reports no call site for `new T()`; Rust integration tests that name the package crate (`use demo::util::x`) get no `imports` edge (needs Cargo.toml crate-name resolution). Both are recorded in fixtures/{java,rust}/NOTES.md.

## Plan 4 (engine depth)

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| module-level calls (Plan 5 A1: now attributed to the file node, or to an `it:` case node in JS/TS; an entry-file heuristic decides whether they rescue dead-code candidates) | a describe-block node for TS test bodies (Plan 6 A1) | calls in `describe()` bodies still have no enclosing node | TS test-body calls are missed (hono gold recall 0.31) |
| return-typed and tuple-unpacked locals (Plan 5 A2: typed from DECLARED return annotations and class fields only; `a, b = f()` only with `-> tuple[A, B]`) | inference from bodies | declarations only, by rule | a factory without an annotation types nothing |
| TS/JSX field types (Plan 5 A2: `decl_types.rs` reads class fields, constructor parameter properties and `new T()` initialisers; field access detected from the AST) | — | done | Go receiver types are the remaining gap (caddy gold recall 0.25; Plan 6 A2) |
| a re-exported function can bind a same-named method at 0.5 | follow re-exports through `__init__` | not built | rare false 0.5 edges |
| an imported name used as an object binds any same-named symbol in the module file | require a class | cheap rule | a function and an object of one name in a module |
| `class_method` picks the first same-named method when a file has two | pick by receiver type | the span rule has no type | edges to the wrong class in a file with two |
| naming-convention test links are not restricted to the same language family | restrict | not done | a `test_x.py` can link a same-named non-Python file |
| Java `new T()` has no call site (vendored extractor) | patch the vendored file | vendored files stay byte-identical | constructors in Java are missing |
| TOML emits `Cargo.toml::package` nodes | skip config keys | taken parser layer | config noise in search |
| a trait method and its impl method share one qualified name | disambiguate by owner | qualified names are path plus name | one node stands for both |
| interface-extends-interface is not covered; Go has no inheritance edges | extend the extractor | not built | thinner `extends` in TypeScript interfaces and Go |
| an incremental build rewrites the whole graph each run | reuse the run when nothing changed | simple and correct | a no-op build is slower than it could be |
| entry-point exported-ness is a heuristic | read export syntax per language | cheap | some exported symbols look unexported and the reverse |
| dead-code confidence is `unknown` (dynamic dispatch is invisible) | a graded confidence | honest | candidates, never proof |
| MCP default `min_confidence` 0.5 includes guessed hops (labelled in evidence) | default 1.0 | recall first, the label says so | an agent that ignores the label |
| name-only binds (a bare call with no import, a unique-name base class) are capped at 0.5 and never bind a method; a base imported from outside the repo binds nothing | bind at 1.0 | a name match is not a proof | none beyond the lost recall |

| a JS/TS test case node keeps its `calls` edge beside the `tests` edge (as Python `test_*` does) | tests edge only | one rule for every language; `calls` shows what the case runs | callers/impact of a function list test cases (they are test-path nodes) |

## Plan 5 (recall and distribution) — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| a bare module-level reference binds only an imported or same-file top-level FUNCTION at 1.0, never a method, never at 0.5 | bind methods too | a method name collides with any class | module tables pointing at methods are missed |
| `if __name__` guard matched by prefix (`!= "__main__"` also matches); class spans by line range; nested functions bindable as table targets | AST conditions | cheap | rare false entry marks |
| two same-named methods in one file: the caller lookup by name picks the FIRST as the source of both edges (targets correct) | caller by span | pre-dates A2 | source-side precision on such files — Plan 6 |
| `it:` case nodes keyed by name+line; same-title cases on one line share a key; `test.describe.serial/only` lose the title prefix; Playwright `test.*` members other than skip/only/todo/concurrent/fails are not cases | — | measured on hono | cosmetic |
| a duplicate alias from conditional imports in `__init__` binds the first at 1.0; star/external/own-definition re-export guards untested; the cycle test is vacuous | drop duplicate aliases | small | rare |
| a reused (no-op) run keeps its old limitations even when a new unparseable file appeared; rename/binary/cap/version cases untested | compare walk counters | the graph is identical | stale limitation text |
| `setup`: a bare `--bin` name relies on the client's PATH; dangling symlinks are not followed; `COMPAREGRAPH_NOW` is a test hook in production; serde_json `preserve_order` + `arbitrary_precision` are crate-global (envelope keys now in insertion order; `1e5` round-trips as `1e+5`); the `result_large_err` clippy allow should become a boxed variant | — | shipped | none observed |
| `catalog` prints raw JSON (not an envelope) so it can be redirected; ERROR_CODES is a hand-kept list with no cross-check test; matrix CSVs ignore `--repo` | — | documented | drift risk on a new error code |
| the vault's description lines are template-built from stored facts, never summaries | model-written summaries | deterministic, model-free | thin triage text |
| crash fix: the only unsafe byte-index site was resolve.rs:269; a panic in resolution now fails the run as `Panicked(file)`; pre-loop passes are not file-marked; `show` caps callers/callees at 50 (`--max-callers` 1..2000) and reports totals | — | measured on hermes-agent and openclaw | a panic in a pre-loop pass names "an unknown file" |
| scale: openclaw (38k files) took 1,866 s with every parse a cache hit — resolution is super-linear | indexed lookups, incremental edges | measured in the proof | large monorepos — Plan 6 B1–B3 |
| measured after Plan 5 (five projects, two readers, gold): precision on par or ahead; recall on par Python, ahead Rust, BEHIND TypeScript (0.31 vs 0.56) and Go (0.25 vs 0.65); speed ahead (ratios, loaded host) | — | `docs/reports/2026-10-12-engine-parity.md` | Plan 6 targets |

## Plan 6 (TypeScript/Go recall and scale) — A1, 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| a `describe`/`suite`/`context`/`test.describe` block IS a node (kind `function`, `describe: outer > inner`, title cut at 80 chars, repeats numbered `#2`); it reverses Plan 5 A3's "describe blocks are not nodes". Calls in its body (and its hooks) belong to it; nested describes and `it:` cases are contained by their parent describe, not the file | titles only | gold scores a site by its smallest enclosing node; 18 of 44 hono sites sat in describe bodies | two describes opening on one line parent each other wrongly; `describe.each/for(...)(…)` is no node and its body's calls stay unattributed; a describe written inside a plain function gets no node |
| a JSX element `<Foo />` / `<Foo>` is treated as a RENDERING CALL (kind `calls`, 1.0) from the smallest enclosing function, case or describe (else the file) to `Foo` when `Foo` is imported or defined in the same file; lower-case and member tags (`<div>`, `<A.B>`) and type-only imports (`import type`, `{ type A }`) bind nothing; no name-only fallback. The two readers marked a JSX element ambiguous (a call? a reference?) | a `refs` kind; no edge | a component that is rendered is used; dead-code and impact need it | an arrow component bound to a const is no function node in the vendored extractor, so its elements belong to the file |
| hooks (`useX()`) get no special case: they resolve as any call | — | verified by a test | — |
| a test file's own scope and a describe body do not rescue a dead-code candidate (`callers_of` ignores `test`-kind and `describe: ` sources — the `test`-kind rule covers the file node of EVERY language's test file, not only TypeScript, and is wanted); an `it:` case still does. This tightens Plan 5 A1: a call at test-file scope used to count because the file node is kind `test`, not `file` | count them | load-time code is not a test | a helper called only from a describe body is listed as a dead-code candidate |
| class fields bound to a function (`request = (…) => {}`) become `method` nodes (own pass; the vendored extractor misses them; `#private` fields are skipped) | edit the vendored file (forbidden) | hono's `request`/`fire` were invisible, 7 gold sites | calls made inside such a body are still unattributed |
| `Foo.bar()` / `foo.bar()` with `foo: Foo`: the class this file defines or imports decides (two `Node` classes no longer collide), its method or its base's via 1.0 `extends` edges. A class that is resolved and, with every base it has, lacks the method binds NOTHING (the name rule no longer lands on another file's class). A local, parameter, catch binding or destructured name that hides the class binds nothing. Only a chain that breaks (a written base that did not resolve: alias re-export, external base) falls back to the old name-unique rule | name-unique only | precision | an aliased re-export (`export { A as B }`) still resolves by the old rule; shadowing is by line range of the scope, not by column |
| the gold scorer falls back to the file node (kind `file` or `test`) when no function or method holds the line; the head-to-head gives crg the same rule (its File node, whose module-level CALLS edges have the file as source) | functions only | module-level test code is the file's | a file-level edge answers any site not inside a function |
| measured (gold): hono precision 0.846→0.920, recall 0.306→0.639; pooled 0.980→0.982 / 0.626→0.677; the other four unchanged | — | `fixtures/gold/FLOORS.json` raised | — |

## Plan 6 A2 (Go: receivers, packages, qualified calls) — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| in Go the PACKAGE (a directory plus its package clause; `foo_test` is its own package) is the unit of "same module". The invariant "a module-table reference binds only an imported or same-file function" is read as: for Go, an unqualified call binds to a function of the same package, 1.0, because the package table is the evidence (the language gives every file of the package the same scope). Table references (`refs`) are unchanged: same file or import only | same file only | the gold shows unqualified calls into sibling files (`unsyncedConfigAccess` in `caddy.go` → `admin.go`) | a name defined twice in a package (build-tag variants `x_unix.go`/`x_windows.go`) binds NOTHING |
| a Go call is decided by `go_ctx.rs` and never falls back to a name guess: bound at 1.0 through the package table or a DECLARED type (`var x T`, `x := T{}`, `x := &T{}`, `x := NewT()` with a declared result, `new(T)`, `x.(T)`, parameters, the method receiver itself, struct fields along a path `a.b.m()`, embedded types up to 3 deep), else no edge. The old 0.5 name-only edge no longer exists for Go (caddy: 0 Go calls below 1.0) | keep the 0.5 guess | the guess was the only way an unknown receiver bound; Review Focus 2 forbids it | a call on a value of a type we cannot read (a result of a method, a range variable, a generic instantiation `F[int](x)`, a function literal call) binds nothing |
| an INTERFACE-typed receiver (a parameter typed by an `interface` declaration, or an embedded interface that could also supply the method) binds nothing; so does a receiver whose type is declared twice | bind the sole implementation | interface vs implementation ambiguity (Review Focus 2) | calls through an interface are never edges |
| a type conversion `T(x)` is not a call (a name that is a type of the package, or a local variable, binds nothing); a struct literal `T{}` is not a call; `defer f()` and `go f()` ARE calls (the vendored `spawns` site is matched to the real call expression by line and callee) | an edge to the type | the readers marked conversions ambiguous | `pkg.T(x)` conversions of imported types also bind nothing |
| imports resolve with the `go.mod` module path (`github.com/x/y/v2/sub` → `sub`; the root package is the module path itself): a path under a module of this repo names a directory, a path under none is external. No `go.mod` read → the old suffix heuristics. A name an import binds is its explicit alias, else the package clause of the target (`.../v2` is `caddy`). Imports of `foo` never see `foo`'s `_test.go` functions | heuristics only | the old heuristics could not resolve a module root or a `/vN` path | a `replace` directive or a vendored copy is not followed |
| the caller of a Go call is the symbol whose lines hold it, not the first symbol of that name: two methods called `MatchWithError` in one file (different receiver types) no longer pool their calls onto the first. This closes the pre-A2 row "two same-named methods in one file" for Go; Python/TS still pick the first | name only | measured: it moved caddy gold sites from missed to found | other languages |
| measured (gold): caddy precision 1.0→1.0, recall 0.25→1.0 (48 repo-target sites; 36 misses → 0); pooled 0.9815/0.6766→0.9848/0.8298 (on main with A1); the other four unchanged. The caddy gold is small and its labels were drawn before this change: treat 1.0 as "all labelled sites", not as a rate on caddy | — | `fixtures/gold/FLOORS.json` raised | — |
| precision sample (the gold has 48 caddy sites; the build has 5,311 Go call edges, all 1.0): 40 edges drawn with `random.seed(20261013)` from the caddy build sorted by (source path, source name, target path, target name), each read against the source (the call line, the receiver's declaration, the target's signature). Result: 40 correct, 0 wrong; the sample mixed qualified `pkg.F`, unqualified same-package calls, methods through parameter, receiver and local types, a field path (`h.metrics.m()`) and a package-level var (`hosts.Delete`). 0 of 40 wrong bounds the wrong-edge rate at under about 7% with 95% confidence (rule of three), not at zero | a larger sample | the scorer's sites are 0.9% of the edges | the unread edges |
| Go fix round: a type parameter (`func F[T any](x T)`, a method on `Stack[T]`, a field of `Box[T]`) is no package type even when a package type has its name: it types nothing. An embedded type we cannot resolve (`sync.Mutex`, a type parameter) makes every PROMOTED method or field of that struct ambiguous (the type's own methods still bind). An import is known by its explicit alias and, when it has none, by its last path segment and by its package clause; two imports claiming one name bind it to neither | pick the first | the vendored import keeps one name, so an explicit alias equal to the last segment cannot be told from a plain import | a plain import of `x/util` with `package utils` also answers to `util.F()` (invalid Go, so harmless) |
| Go call sites are matched to the tree by (start line of the call, callee): a chained call whose selector starts on another line than the call expression (`a.\n  B().\n  C()`, a receiver broken across lines) is not found and binds nothing | match by byte span (the vendored site has no column) | the vendored site carries only a line | multi-line builder chains lose their edges |


## Plan 6 (TypeScript/Go recall and scale) — A3, 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| the JS/TS name-only fallback (0.5) binds only when EXACTLY ONE candidate remains: a same-named function in several files, with no resolving import, binds nothing (before, the first one in file order won). Candidates under a directory named `benchmarks`, `examples`, `example`, `bench`, `__tests__`, `fixtures` or starting with `test` are dropped, unless the caller itself sits in such a directory | prefer the nearest path | a benchmark copy was chosen over the real function (hono-gold-065) | a repo whose only definition lives under `examples/` is not guessed from `src/`; a name defined twice in `src/` is never guessed (no tie-break) |
| `export { a, b as c } from './m'`, `export type {…} from` and `export * from './m'` are followed (three rounds, a name the barrel defines itself wins): an import of the barrel reaches the real function at 1.0. This is the actual cause of hono-gold-065 (`render` imported from `'.'`); the fallback rule is the second line of defence | fallback rule only | resolution at 1.0 beats a guess | `export * as ns` and `export default` re-exports are not followed; the parse is textual (line-start `export`), a re-export inside a block comment would count |
| `new X()` (call kind `instantiates`) in the name-only fallback binds only a class; a name that is only a type alias or interface in the repo binds nothing (the global `Response` stays external). A bare call never lands on a type alias or interface either. Rust/Python/Go unchanged | — | hono-gold-108 | a repo class and a global of one name, with no import, is still guessed at 0.5 |
| a bare name never binds to a variable in another file: the extractor's kind decides. A `const`/`let`/`var` arrow is kind function and keeps the unimported 0.5 guess; the plan's "variable" rule is satisfied because data bindings (`const limit = 10`) have no symbol. No textual special case | read the keyword from the line | one rule | an arrow bound to a variable and called without an import is still guessed at 0.5 |
| re-export limits: two `export *` statements supplying one name from different targets exclude that name from the barrel (ES rule; blocked for good, later rounds cannot add it); chains of 4+ barrel hops fall to the name guess (three rounds); `export { default } from` binds nothing; `export *` re-exports every symbol name of the target, including non-exported ones (the parse is textual) | full module-graph export tables | cheap and bounded | a non-exported helper can be reached through a barrel |
| measured (gold): hono precision 0.920→1.000, recall 0.639 unchanged; pooled 0.9815→0.9938 / 0.677 unchanged; the other four unchanged; `FLOORS.json` hono precision 0.99, pooled 0.984 | — | — | — |


## Plan 7 ABS (graph-backed absent verdict) — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| `claim ... none` without `--searched` runs `absent-check` over the latest done run: symbols (FTS prefix OR exact lowercase name), paths (lowercase SUBSTRING of a node path for each term and slug-tail form `a-b`, `a_b`, `ab`), communities (label tokens or keywords equal a term, as `map`), kinds. Absent only when all four are zero: recorded `derived`, note `graph-absent: terms=...; channels=symbols:N,paths:N,communities:N,kinds:N`. Any hit refuses and lists the counts and first hits. `--searched` keeps the manual path | a score threshold | the verdict must not be computable from a model: terms, channels and counts are all in the note | the path channel is a substring match, so a 3-letter term (`add`) hits `address`: refusal errs toward "read it" |
| the kinds a feature names come from words of its group, slug tail and title (never the definition): route/routes/endpoint(s) -> `route`; test/tests/testing -> `test`; `mcp` + `tool(s)` -> `route` plus any function/method/class whose name or path carries `mcp` (the graph has no MCP-tool kind). Features naming no kind have an empty kinds channel | a `kinds` column in the pack | the pack carries no kinds today | a feature that names its kind in other words (`handler`, `command`) is not covered |
| no `--force-none`; the MCP server exposes `absent_check` (read) and the existing `comparegraph_claim` refuses `none` without `searched`, so no MCP call records a graph-backed absence | a force flag | a person who disagrees records the manual path with terms | an agent over MCP cannot use the derived path |
| a community keyword equal to a term is a hit although the community's symbols may not match (keywords are camelCase parts, `loginUser` -> `user`) | symbols only | that is the point of the channel | none known |

### Plan 7 ABS fix round — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| a graph-absent claim is recorded `inferred`, not `derived`, and its note says what the check cannot see: `graph-absent (names, paths, community terms, kinds; not strings, flags or config keys): terms=…; stems=…; channels=…; run=<id> provider=<name>`. It is promoted to `derived` only by a measured ruling once the mapping gold (lane G) shows absent precision >= 0.95 | keep `derived` | review probes: `cfg.py`/`load_cfg` for "configuration", a `"--verbose"` string for "cli.verbose" and `memoize` for "perf.caching" were all recorded absent in a repo that implements them | a reader sees `inferred` and must treat it as "the names say no", never "the feature is not there" |
| symbols and paths match by STEM: a term, or its suffix-stripped stem (`-ations -ation -ments -ment -ions -ion -ing -ers -er -ed -s`, kept when >= 4 chars), matches a token (camelCase and snake_case parts of a name; parts of a path) when either is a prefix of the other and the shorter has >= 4 chars (`extract`~`extraction`, `config`~`configuration`, `cach`~`cache`). Exact name, FTS prefix and the path substring stay. Abbreviations (`cfg`), strings and synonyms stay out of reach | edit distance, embeddings | cheap, deterministic, explainable in the note | short terms (< 4 chars) get no stem match; a 4-char stem over-matches (`load`~`loader`) |
| the communities channel is now mostly subsumed by symbols (keywords are name tokens, which the stem match sees); it still reports label/keyword hits | drop it | the plan names it; it costs nothing | none |
| the check and the claim pin the latest done run of provider `reference` (an external provider may have seen fewer files); provider and run id are in the note | the latest done run of any provider | a thinner run would read as absence | a clone built only by an external provider cannot be checked |
| `--searched` terms must include at least one of the feature's terms or stems, else "searched terms do not name the feature"; the note reads `searched (author-supplied): …` and the class is as before (`derived`). This closes the hole where `searched="qqqq"` recorded an absence (over MCP too) | trust the author | an absence of an unrelated word proves nothing | an author whose synonym is not among the feature's terms must name one of the terms as well |
| path-channel over-refusal: a directory name that holds a term refuses every feature naming that term (`src/graph/` refuses all `graph.*` features, `pkg/cli.py` refuses `cli.verbose`); the stem match widens it (`graph`~`graphs`). Use `--searched` with the terms you checked by hand | match file names only | a directory named for the topic is evidence the clone has the topic | features whose group word is a directory name of the clone are never graph-absent |
| symbol hits name the matching term(s) in `matched` | none | lets the reader see why a hit counts | — |

### Plan 7 IMP — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| `map` ranks every node of the run by `score = (sum over distinct terms of idf x source weight x channel) x name coverage x kind prior x (1 + 0.3 ln(1 + callers))`; channel = 1 for a name-token match, 0.35 for a path token, 0.2 for a community label/keyword; top 5, ties by qualified name. Code: `application/termscore.rs` | FTS5 OR + bm25 (before) | bm25 over a name column counted `code`/`graph`/`file` words and put tests and CLI entries first; recall@5 0.14 to 0.38 pooled | a feature whose implementer shares no word with the feature text is still missed |
| terms: tokens of group, slug tail and title (weight 1), definition tokens minus a short English stop list and the `[kinds:]` suffix (0.5), the slug's compound (`callgraph`); `idf = max(ln(1/share), 0.1)` where share = the sum of the document frequencies of the vocabulary tokens that match the term (`tok_match`), over the run's node count, capped at 1, taking the larger of the name and path channels (so it is not a fraction of distinct nodes: two matching tokens on the same node count twice); share > 0.10 with at least 8 nodes weighs 0, and a term no token matches is not informative | a fixed stop list per word | the weight comes from the run being searched, nothing is hard-coded per word or tool; the 8-node floor keeps a 3-node graph usable | a feature named only by common words (`graph`) matches by its other tokens or nothing |
| tokens match by equality or a shared prefix of >= 4 chars that is the whole shorter token or leaves at most 2 of its chars (`extract`~`extraction`, `resolution`~`resolve`) | exact tokens | fixes the inflection gap the FTS prefix match had | `call` matches `callback`; idf damps it |
| kind prior from the feature's `[kinds: ...]`: function/method 1; class/type 1 if `class` is wanted else 0.8; route 1 for `mcp-tool`/`cli` else 0.7; file/module 0.9 if `file`/`config` wanted else 0.5; any other kind 0.5; test kind 0.15 unless the feature is about tests; a node under a test path is multiplied by 0.15 unless the feature is about tests | no prior | tests and file nodes filled the page before | a gold location that is a test or a file node ranks low |
| graph prior: number of `calls` edges into the node (within the run) | none | hubs are more often the implementer | a rarely called entry point loses a little |
| held-out protocol: clones split TUNE = graphmind, srclight, code-review-graph and HOLD-OUT = CodeGraph, codanna, ripwire; every parameter chosen on TUNE; HOLD-OUT measured once per kept round and never read per feature; a change that helped TUNE and hurt HOLD-OUT would be reverted | tune on all six | six clones from one gold, three of them small, is the only estimate of transfer we have | TUNE is small (about 90 gold locations); parameters sit on a plateau but that is not proof |
| tried and reverted: one-hop callee expansion (TUNE -0.011 p5, HOLD-OUT flat), slug/group weights, same-file discount, class-container tokens, IDF-filtered terms in `absent-check` (no recall gain at no precision loss; stricter cutoffs added wrong calls). The absent check is unchanged | keep them | a change that does not pay for itself is a liability | — |
| `relate` counts a feature only when its TOP candidate (limit 1) carries, in its NAME, an informative term of source weight 1 (group, slug-tail or title token, or the compound): "the implementer is named for the feature". A path-only, community-only or definition-word-only hit does not count, and a community candidate no longer counts at all. Community candidates match terms with `tok_match` like the ranking channel (they matched by exact token before). The `terms` field of the `map` JSON lists the informative terms only; each symbol candidate carries `matched`, the informative terms its name carries | main's rule (any symbol or community candidate), which made every feature with an informative term count: score 1.000 for hono, a web framework | the old `relate` could not say no: hono scored 0.867 (26/30) with main's binary and 1.000 with this branch before the rule | KNOWN LIMIT, measured 2026-10-13: the rule lowers the controls but does not separate them: hono 0.933 and caddy 0.900 (both `related`) against the six gold clones 0.967 to 1.000. A single common word of a feature (`code`, `file`, `info`, `update`, `search`) names a function in any code base. A stricter variant (the matched term must also have a name-channel share <= 0.1) gave the same eight scores, so the simpler rule is kept. A usable `relate` needs a second signal, for example two distinct named terms or a community; it is not in this lane |
| cost: `RunIndex` keeps an inverted token index (name, path), community member lists, interned tokens and a per-term memo shared by all features; `rank` scores only the union of the active terms' hit lists (every other node scored 0 before, so output is byte-identical), and `relate` loads one index per repo. Measured on the 454,166-node openclaw store, `map --limit 20`: 58.8 s / 678 MB before, 13.3 s / 283 MB after (main's FTS version: 12.1 s / 27 MB); `relate --repo --family`: 58.1 s before, 12.7 s after (main 4.7 s) | rank every node per feature | a full scan per feature was 2.6 to 2.8 us per node per feature | memory is the whole node table in RAM (about 0.6 KB per node), against 27 MB for the FTS query |
| `map` and `absent-check` read only; `relate` writes one `relatedness` row per (repo, family, run, pack_hash) and touches no graph table and no `store_hash`; `store_hash` of `fixtures/typescript` is unchanged (8a64f321...); two `map` runs are byte-identical | — | — | — |
| result: HOLD-OUT p5 0.038 / r5 0.149 against the target 0.30 / 0.50 — not met, floors not lowered; see the "After IMP" section of the first-measurement report | — | — | — |

### Full-text join order — 2026-10-13

| decision or known limit | alternative | why | who it hurts |
|---|---|---|---|
| Every query that joins `node_fts` to `node` writes `node_fts CROSS JOIN node`, so SQLite scans the full-text index once and looks nodes up by rowid. Found on the real-product check: one `absent-check` on a 19k-node repo in a four-repo workspace took 136 s with the planner's order (node index outer, the MATCH re-run per node) and 0.8 s with the full-text scan outer. `search` used the same shape. A unit test asserts the first step of `EXPLAIN QUERY PLAN` is `SCAN node_fts` for both queries | `ANALYZE` after each build, or `INDEXED BY` | the planner's choice depends on table statistics, which change with every build; `CROSS JOIN` fixes the order in SQLite by definition | none measured: the gold clones (one repo per workspace) never showed it, which is why the real-product step exists |

## Plan 8 lane C (2026-10-14): absent check and short tokens

| choice | alternative | why | who it hurts |
|---|---|---|---|
| WITHDRAWN (review, 2026-10-14): the clone-frequency rule, "a feature term matching more than `max(200, 2% of the run's nodes)` symbol-channel nodes is common" | keep it | the reviewer's clone `c2f` (300 functions `cron_job_<n>`, feature `scheduling.cron-tasks`) dropped `cron` and recorded an absence on a clone that visibly has the feature; a word carried by 300 names is evidence of presence, not of nothing. It also rescanned every node once per term and did not move absent recall on the gold (1/19 before and after) | nobody now; the cost is that no rule drops a word that is common only in one big clone |
| a FAMILY WORD is a term in the term set (synonyms included, via `feature_terms`) of at least half of the family's live features and of at least 4 of them (`agents` where every row is `agents.*`, `graph` in `code-graph-tools`); it is dropped from all four channels, listed as `common=<terms>` (note and `data.common`), and a feature with no term left is refused ("every term of X is a family word in F (...); pass --searched with specific terms"); zero hits for the remaining terms with a family word set aside also refuses, naming the uncounted words (review 2026-10-14: dropping `agents` would have let `agents.subagents` be recorded absent on a clone whose `child_agent_*` functions carry only the family word), so a graph-backed absence is recorded only when no term was set aside | the clone-frequency rule above; no rule (main: the group word refuses every row) | the word names the family, not the feature, so it says nothing about this feature; needs no scan of the run and never looks at the clone, so it cannot remove a hit the clone has | a feature whose only specific word the clone spells differently (`cfg` for `config`) is decided on the rest or refused; the author passes `--searched` |
| WITHDRAWN (review, 2026-10-14): scoping the symbol channel to the kinds a feature names | count every node whose name carries a term (as before the lane); `kinds_named` feeds only the kinds channel | the reference provider emits no `route` nodes and `test` nodes are only test-path file nodes, so for any row naming such a kind the symbol channel was always 0 and the check recorded an absence on a clone with `handle_http_api_request` / `detect_test_functions` (review clone `c1`). A named kind must never remove a symbol hit | a feature naming a kind blocks on any function named for it, as before the lane |
| `map` and the absent check match a token shorter than 6 characters only whole, or when the longer is the shorter plus `s`, `es`, `ed`, `ing`, `er`, `ers`, `or`, `ors`; or the shorter ends in `e` and the longer is it minus `e` plus `ed`, `ing`, `er`, `ers` (`serve`~`serving`, `parse`~`parser`); or it ends in `y` and the longer is it minus `y` plus `ies`, `ied`, `ier` (`query`~`queries`); longer tokens keep the shared-prefix rule. (The first version appended the suffix to the bare token only and lost 24 pairs that matched before; fixed after review) | prefix rule for all lengths (`multi` matched `multiplier`) | short prefixes are mostly accidents (`multi`~`multiplier`, `code`~`codegraph`, `graph`~`graphmind` stay false); the `synonyms` column covers the rest | `call`/`callback`, `data`/`database` no longer match |
| pack synonyms are an optional eighth `rows.md` column stored in `feature.synonyms`; the store gains the column by `ALTER TABLE` on open, schema version stays 1 | a new schema version; a separate synonyms file | additive, old stores keep opening | an older binary opening a new store ignores the column |
| MIXED-VERSION HAZARD (review, 2026-10-14): an older binary opening a store already migrated to the `synonyms` column ignores synonyms, so it can record a `none` that the new rules refuse. Mitigation: rebuild from the same version in every process that writes (`claim`, `decide`, `map-score`), never mix `main` and lane binaries on one workspace | a store version bump (rejected: additive column, old stores keep opening) | the invariant is "a `none` is never recorded while the clone has the feature"; the old binary cannot see a synonym the pack declares | any workspace shared by two builds |

## `map` by graph position (2026-11-08, field-run item 1)

| choice | alternative | why | who it hurts |
|---|---|---|---|
| reach factor: a function, method or route that code outside test paths calls, but that no root reaches over `calls` edges within `graph::MAX_DEPTH` hops, scores x0.5 (`unreached`). Roots: the `entry-points` rule (`graph::entry_roots`, shared code, not a copy) with test callers not counted, plus the entry files (`is_entry_file`). A callable nothing outside tests calls is `uncalled` and keeps its score | penalise every unreached callable | measured on the mapping gold (code-graph-tools, 5 clones resolved; CodeGraph's local copy resolves 0 gold rows): penalising every unreached node (roots = `entry-points` only) dropped pooled r5 0.451 -> 0.389, because `main` called from `if __name__` was not a root, tests made MCP handlers "called", and decorator/trait dispatch (rmcp `#[tool]`, `@mcp.tool`) is invisible. With entry files as roots, test callers ignored and `uncalled` left alone, every clone equals main (pooled p5 0.1325, r5 0.4513); x0.3 gives the same numbers | a real implementer whose only callers are dead or test-only helpers outside a test path ranks lower |
| community peers are reported per candidate (`community_peers`), not scored | `1 + 0.3 ln(1 + peers)` or `1 + K x peers / community size` | both lowered the gold (log form pooled r5 0.416, codanna p5 0.05 -> 0.017; density form codanna 0.05 -> 0.033): communities are connected components, one giant component holds most names, so the factor favoured hubs | a reader still has to judge the community by eye |
| boilerplate: a parenthesised note naming a row (`(pair row)`) is cut and `row`, `rows`, `specific`, `specifically`, `etc` are dropped from every term source (`termscore::feature_tokens`, also used by `feature_terms`, hence by `absent-check`) | strip only the definition | the field run's words came from titles; neutral on the gold | a feature genuinely about table rows loses that word (none in the shipped packs) |
| protocol note: parameters were read on TUNE and HOLD-OUT together in this lane (HOLD-OUT was read several times), so the HOLD-OUT numbers here are not a clean held-out estimate | — | the change was gated on "no clone below main", not tuned for a gain | — |

## Review of `claim` (2026-11-08, main at d8c40af)

| choice or known limit | alternative | why | who it hurts |
|---|---|---|---|
| `--at-commit` agrees with `repo.source_commit` when set, else the head the latest done run read (new nullable `run.head`, added by `ALTER TABLE` on open, schema version stays 1; a reused run takes the reusing build's head), else `repo.head` | the run's head first, `source_commit` only as a fallback | an export's local head is not upstream's commit, and `source_commit` is the caller's statement of upstream; a run-head-first order would refuse every upstream sha on an export | a caller who rebuilds an export at a new upstream commit without updating `source_commit` (re-`add` with the new one) |
| `--anchor` and `--expect` patterns use the `regex` crate (added as a direct dependency, 2026-11-08; the decision was delegated to the assistant by the founder: "just decide by yourself") | keep the hand-written Pike VM subset | `regex` was already in `Cargo.lock` (a transitive dev dependency), so no new code is fetched; it is audited, linear-time and recursion-free, and removes about 450 lines of custom matcher that had already produced a stack overflow and a hang found in review; it also accepts real-world patterns the subset refused (inline flags, Unicode classes) | its error text replaces ours; `a**` is now accepted; a pattern past the 1 MiB program limit is refused at parse |
| `.md`, `.markdown`, `.txt`, `.text`, `.rst` lines are prose, refused like comments unless `--allow-comment`; `.ipynb` and other unknown extensions refuse only blank lines | classify notebooks too | a notebook's JSON lines hold its code cells; telling prose from code there needs a JSON read | a claim citing a markdown cell of a notebook passes as code |
| a Python one-quote string literal is a docstring only on the line after a one-line `def`/`class` header (comments and blanks between allowed) | parse the body | cheap and covers the common case | a signature split over several lines, and a module docstring in one-quote form, still pass as code |
| KNOWN GAP (finding 8, not fixed): `none --searched` whose search has zero code hits records the none without regard to `--read-hits` (names given are not checked against anything) | refuse `--read-hits` when there is nothing to read | out of this lane's scope | a caller who passes stale `--read-hits` learns nothing from the answer |

## UI to code join (2026-11-12, CMP-UI-LOOP round 3)
| Decision | Rejected | Why | Revisit when |
|---|---|---|---|
| owning files of a screen are derived from route literals (JSX `<Route>`), the page's imports and a depth-bounded render/import closure; a screen with no literal is `route_unmapped` | matching a screen id to a file name; asking a worker to grep | a name match is a guess that reads as a fact; the route table is the app's own statement of which component serves a path | a router that is not JSX (object routes, file-system routes) is in use: add its reader, keep `route_unmapped` for the rest |
| import lines are read from the clone's text, not from the graph's `imports` edges | graph edges only | the stored `imports` edges do not resolve the `~/` alias (App.tsx has 2 stored import edges for 40 import lines), so a graph-only closure would be near empty; the verb says how many edges the graph lacks | the graph resolves path aliases |
| the default route table is the app root `App.tsx`; other router files are named in a limitation and picked with `--router` | merging every router | the web app mounts three surfaces (control, relay, partners) whose routes overlap on `/` | the registry names the surface per route |

## UI evidence as files (2026-11-12, lane CMP-UI-1b) - provisional

| choice or known limit | alternative | why | who it hurts |
|---|---|---|---|
| evidence is files under a root (`ui/...`), read on each call; no table, no `schema.sql` change, no dependency | store the captures in SQLite | the probe is another lane and writes files; files are content-addressed and append-only already; a schema change needs a ruling and a migration for data that is only read | a very large tree is re-read per call (bounded by `--max-nodes`, default 200) |
| comparison is refused across screen, state or viewport | fall back to the nearest capture | the determinism protocol says "comparison ONLY across the same screen + state"; a silent fallback would compare a mobile page with a desktop one | a product missing one state shows `not_found` listing what it has |
| metrics are read as written, not recomputed from `snapshots/<domHash>.json.gz` | recompute offline for a new probe version | needs a gzip reader and `flate2` is not in `Cargo.lock`; stated as `snapshot_recompute_pending` on every comparing answer | a probe-version change cannot be re-scored here until the dependency is ruled on |
| formats the lanes file leaves open are fixed here: `ui-registry/1` (`screens[{id,archetype,states}]`, `archetypes{<name>{E<n>:limit}}`), `ui-run/1` (`captures{key:file under ui/}`), `ui-coverage/1` (`ui/coverage/<runId>.json`, cells + journeyCells; blank = status not captured/n/a/failed, or n/a/failed without a reason), `ui-journey/1` (results per product in the journey file), `system.json` (`style` block, same shape as evidence) | wait for the probe lane | the verbs need a shape to be testable; the fixtures and goldens pin it | if the probe lane writes a different shape these readers refuse the file (named in `invalid_evidence`) until aligned |
| the probe lane agreed (CMP-UI-1c, lanes file sections 10 and 11): evidence carries the full key at the top level (`version`, `locale`, `theme`, `archetype`, `key` = the joined string, `fixture`, `masks`, `unstable`) and the file is `<viewport>-<seat>.json`, or `<viewport>-<seat>-<locale>-<theme>.json` unless both are en-US and light; unknown top-level fields are refused; `map.csv` may carry a seventh column `note`; seat `client` is accepted; `ui/archetypes.json` (ui-archetypes/1) fills archetype limits the registry lacks | refuse both | one contract, proven by `fixtures/ui-contract/` (the probe output, byte-for-byte) and `tests/ui_contract.rs` | the new top-level fields are optional so older files still read; `key`, when present, must equal the fields it joins |
| "nav columns" = rail + sidebar + list regions; "places" = level-1 nodes; duplicate destinations = extra nodes that point at an already-pointed screen; items-per-group = direct children | other definitions | the lanes file names the numbers, not their formula | a tree with level-1 groups counts them as places |
| time to first useful thing in `ui journey` is the stored `firstUseful`, not derived from steps | derive from the archetype of each step's screen | a journey result carries no per-step screens in the format | it is as good as the probe lane makes it |
| `ui matrix` takes the best pass count over seats at one state and viewport (default populated, 1440x900) | one cell per seat | one number per product keeps the table readable | a seat that fails hides behind a better one; use `ui show` for the seat |
| `ui system` without `system.json` unions the product's 1440x900 captures (counts summed, distinct counts from the union, onScale4 recomputed) | refuse | the lanes file defines the system as the union over screens | states of one screen count more than once in the sums, not in the distinct counts |
| `net` (CMP-UI-1e, lanes file section 13): optional in ui-evidence/1 `{requests, bytes, byType, failed[{status,path}], slowest{path,ms}, thirdPartyHosts, timing{...Ms}}`, paths only (a `?` or `#` in a path is invalid evidence); `verify` gates `net.failed` and never compares timings or bytes; `show`/`diff` print `netLine`; `ui matrix --net` adds `failedCalls` | gate timings too | timings vary run to run, a failed call on a page is a finding | a slow regression is not caught by verify (it is visible in `show`) |
| `ui verify --root-a DIR --root-b DIR`: each root holds exactly one run, captures are matched on the key WITHOUT the version, the same folder twice is refused; the two-run-id form is refused when the runs share an evidence file | keep comparing two runs inside one root | the probe writes one evidence path per capture (no version in the path), so two runs of one root are one set of files and the old form compared a run with itself | none: the old form still works for roots whose runs wrote different files |
| CMP-UI-1h/1h2 hardening (REA lessons 1-12): `ui verify` FAILS on a partial comparison (`incomplete_comparison`), a key on one side only, an unstable capture, inputs that differ (`--allow-input-drift` overrides and is stated in limitations) and, with `--integrity`, a changed evidence file or blob; the engine owns pass/fail (the registry's archetype limit for the device class, `limitSource` says where the limit came from; reference seats and prose rules keep the probe's verdict); `select` takes locale/theme (default en-US/light); listings page with `--cursor`/`--page-size`; every cap is in `application/ui_limits.rs` (`ui limits`); errors carry `hint` and `data.candidates`; evidence is append-only, so the contract fixture is two roots (`ui-contract`, `ui-contract-b`) | keep `identical: true` on a truncated verify; compare across probe versions silently; recompute from snapshots (needs flate2) | a gate that can pass while checking a fraction of the keys, or two runs made from different inputs, is the failure the lanes file warns against; one owner of pass/fail means a registry edit changes the matrix | the snapshot-recompute ruling (flate2) stays deferred; tablet column when devices.json lands (CMP-UI-1i) |

## Store safety, scope and record (2026-11-12, lane CG-STORE; founder approved phases A and B of CG-CLEANUP-PLAN.md)

No `store/schema.sql`, `Cargo.toml` or `Cargo.lock` change in this lane; each row says what would change it.

| choice | alternative | why | what would change it |
|---|---|---|---|
| the engine computes relevance FACTORS only; weights, thresholds, primaries and pins come from the user's `relevance-policy/1` file; with no policy every repo is `unrated`; no weights are compiled in | ship default weights | keeps the maintainer's ruling of 2026-10-13 (roadmap.md: "a prioritization formula does NOT go in the tool - the weights belong to the user's own judging process"): the formula's shape is code, every number in it is the user's | the maintainer reversing that ruling |
| relevance `as-of` defaults to the newest claim `created_at` / run `started_at` in the store, not the clock | wall clock | determinism: same store + same policy = same bytes | users who expect "days ago" to move by itself |
| a `none`/`unknown` live claim does not count as use (`other_claims`, reported, not scored) | count every live claim | "read and found nothing" is not a reason to keep a clone | a clone kept only as the proof of an absence the gap register relies on |
| policy file paths are relative to the policy file | relative to `--root` | the policy lives in the consumer's repo next to the files it names (`massrelay/docs/references/compare/_engine/`) | a policy shared across repositories |
| the never-copy licence set is a constant (AGPL, GPL, LGPL, SSPL, BUSL, EUPL, OSL prefixes; fair-code ids) a policy may only extend (`licences.never_copy_extra`) | fully configurable | a config typo must not turn AGPL into `take`; an unknown key is refused | - |
| SOFT archive: a `meta` row `archived:<repo>` (= the manifest sha256) + a manifest file; every graph, claim, location, decision and band row stays | a `repo.archived_at` column; dropping the graph | no `schema.sql` edit without a ruling; 0.29-0.70 GB is not worth a mechanism that defeats the append-only triggers | the phase C schema ruling |
| the action log is a JSONL file beside the store with its head in `meta.actions_head` | a table with no-update/no-delete triggers | same: no schema edit | the phase C schema ruling |
| store-safety writes (`backup`, `restore-store`, `gc`, `archive`, `restore`, `check --mark`) are CLI only; `--by` is required | MCP write tools | the precedent of `decide`: a human act | agents that must archive unattended |
| (moved-head part superseded by CG-1 / D451) `check` is read-only by default and opened SQLITE_OPEN_READ_ONLY; a missing clone or a moved head is `clone_unavailable` and writes nothing; flags are written only by `check --mark` and cleared only by `--mark --recompute` | keep check writing | it recorded an environment failure as permanent drift (1,129 sticky flags on the live store, review item 1) and wrote while exposed as an MCP read | - |
| the per-run `store_hash` recomputation moved behind `check --deep` | every call | it re-reads every node and edge and proves only that the file is not corrupt | a reader who needs the re-hash in the chain gate: pass `--deep` |
| (superseded by CG-1 / D451) a clone at another HEAD than its latest run read is `clone_unavailable` (prefix match either way of the short head) | check its lines anyway | the lines of another commit are not the cited lines; the answer is "rebuild", not "stale" | a workspace whose root advances without rebuilds (rebuild it) |
| **CG-1 / D451**: `check` verifies each location at the commit its claim's run read (`git cat-file --batch`, `<commit>:./<path>`, so a subfolder clone resolves), not the clone's working HEAD; the cited commit is `run.head`, else `run.ref_commit`, because `location` stores no commit; a cited commit missing from the clone is `commit_unavailable`; `claim` hashes at the same commit and refuses uncommitted text; a run with NULL `head` (83% of the live store at 2026-11-20: 143 of 205 runs, 4961 of 5952 locations; they predate the column) keeps the working-tree check and is counted `unpinned_runs`; `backfill-head` pins such a run only when every location hashes as recorded at the repo's recorded head (equivalent, not proven read) (`head_source = 'equivalent-by-hash'`) | a commit per location (schema change); pin the clone's HEAD; guess `repo.head` | the run head is the only commit a location can reach today; a hash match shows only that the cited spans are byte-identical at that commit (equivalent), not that the run read it, which is all `check` needs; runs whose spans already mismatch stay unpinned until re-claimed or rebuilt | a claim made at a commit other than its run's head; a decision to record a commit on `location` |
| the store-safety verbs never migrate a store an older binary wrote (`open_read_only` / `open_guarded`, temp views for missing columns; writes name `main.<table>`) | migrate on open as every older verb does | the chain's 0.1.1 binary keeps reading the live store; plan 12.4 item 14: the upgrade is one deliberate step, never a side effect of a backup | the binary upgrade lane |
| full backup by `VACUUM INTO` | the SQLite online backup API (`sqlite3_backup_*`) | `VACUUM INTO` is one statement on a read transaction (consistent under WAL, readers and writers continue) and compacts; rusqlite's backup wrapper needs its `backup` feature, a `Cargo.toml` change | a store too large to copy compacted in one pass (the backup API's incremental steps) |
| backup verification: `PRAGMA quick_check` of the copy and its row counts within the source's counts taken before and after the copy; refused (nothing kept) otherwise | `integrity_check`; a byte compare | `quick_check` is linear; a byte compare cannot hold for a compacted copy | a corruption `quick_check` misses |
| claims-only backup carries `meta`, `repo`, `family`, `feature`, `run` (rows, no graph), `claim`, `location`, `decision`, `relatedness` and the action log as JSONL; a restore inserts them with their ids, foreign keys off, runs `restored` | carry the graph | a few MB instead of GB; the graph is rebuildable | a clone that can no longer be fetched (keep a full backup too) |
| `restore-store` moves the replaced files aside (`comparegraph.db.replaced-<UTC>`) AND takes a pre-restore backup | either alone | the brief asks for a pre-restore backup; the move is free and is the instant rollback | disk too small for both (delete the pre-restore copy by hand) |
| `gc --parse-cache` keeps the running provider version (+ the n-1 others that sort last with `--keep-versions n`); `--all-cache` keeps none | keep by recency of use | the cache has no timestamp column; a schema edit would be needed | the phase C `cache.db` ruling |
| prune-on-build: a finished build deletes, for the file hashes it asked the cache for, their rows of other provider versions | prune every other version on build | two binaries sharing one store (chain 0.1.1, lane 0.1.3) would wipe each other's whole cache | - |
| `gc --stale-runs` marks `running` rows older than `--older-than-hours` (default 24) `abandoned` (a new run status; `status` is free text, older binaries read an unknown status as `failed`); nothing while a `build` holder note is live | judge by the writer's pid | the run row records no pid; no schema edit | the phase C migration (a `writer_pid` column) |
| `synchronous = NORMAL` under WAL, `cache_size = -65536` (64 MiB) per connection, `PRAGMA optimize` with `analysis_limit = 400` when a write verb's store closes (never for a read verb, never waiting for a lock) | SQLite defaults (FULL, 2 MiB, no optimize) | review item 8; NORMAL under WAL loses at most the last commits on power loss, never the store; measured on the fixture in the lane report | a lost commit that matters (FULL again), a plan change `sqlite_stat1` causes |
| a dev build is a path component `target`, or `deps/` + `.fingerprint/` beside the executable (or beside `deps/`), or a cargo `CACHEDIR.TAG` up to four levels above | the name `target` only | onyx builds into `~/ssd-build/target-*` and `.build/target-*`; `setup::dev_builds_are_never_registered` failed there | an installed binary that sits in such a tree |
| output schemas are hand-kept one-liners per tool (`DATA` in `output_schema.rs`) built into one shared envelope definition, validated against the real answer of every tool on the fixtures | derive them from the domain types (`schemars`) | the answers are built as `serde_json::Value`, not typed structs, and `schemars` is a new dependency and a `Cargo.lock` change that needs a ruling; the conformance test is what keeps a line from drifting | a ruling for `schemars` and typed answers |
| the advertised schema is a widening: typed keys, `!` for always-present ones, other keys open, no `additionalProperties: false` on `data`; the code and kind lists are not repeated as enums on the wire | strict schemas with enums | 37 schemas ride every `tools/list`; a strict schema breaks the first time a verb adds a key | a client that needs closed schemas |
| `tools/call` returns `structuredContent` (the envelope) AND the text content | structured content only | MCP 2025-06-18 asks for the text for older clients; the cost is the bytes twice | clients that all read structured content |
| every error code has one machine-readable `recovery` row (`kind`, `operation`, `retryable`) beside the prose `hint` | recovery only in the hint | a caller branches on a kind, not on prose; shape after REA's `AnalysisErrorRecovery` | a code whose recovery depends on the call |
| `ui net-diff` reads the probe's `net.behaviour` (`net-behaviour/1`), `net.shapes` and `net.completeness` exactly (typed, `deny_unknown_fields`); fingerprints are trusted as stored, never recomputed; the probe's committed normalisation (compared by its sha256) is the only normalisation | normalise paths here (ids to `:n`) | two normalisations would disagree; the probe owns the rule set | a third-party producer of the record |
| a capture whose `net.completeness` is truncated (or dropped events > 0) makes `ui verify` fail (`netIncomplete`) and `ui net-diff` answer `unknown`, never `identical` / `unchanged` | warn only | an `identical` over a capped capture is a plausible-looking wrong number | none |
| CMP-UI-LOOP-1 unmeasured: a metric whose `value` is null is `status: unmeasured` (`pass: null`, `unmeasuredReason` = its detail) in `ui show` / `ui diff`, never a fail and never in the pass count; `show` carries `unmeasured: n`, `diff` `unmeasured: {ours, ref}`, a matrix cell `5/14 (2 unmeasured)` only when some are. E1 null with `no <main>` on a page whose layout shows navigation columns also emits `structuralFindings: [{id: no_main_landmark}]` | keep the probe's `pass: false` as a fail | a null is not a measurement; counting it a fail reported a defect that was never measured, and hid the real one (no landmark) | the probe stops writing null |
| CMP-UI-LOOP-1 archetype: the registry's screen -> archetype map wins; without a registry the engine uses the `archetype` each capture names (the probe records only the registry's digest in `runs/*.json`, it writes no `registry.json` / `archetypes.json` into a slice run). `limitSource` names it: `registry:<archetype>`, `tablet-default:<archetype>`, `probe-default:<archetype>` (named, no limits file), `reference-seat` / `state-rule` / `seat-rule` unchanged | print `archetype: null` and `probe-default` | the capture already says what it is; the limits file is the only thing missing, and the source now says so | the probe copies registry.json and archetypes.json into the run root |
| CMP-UI-LOOP-1 nav: `places` counts level-1 items that are not a `group` header or a `tab`; `deadItems` counts non-group items with target `unknown`; when no item has a resolved target the answer carries limitation `nav_targets_unresolved`. `ui nav-diff` without `--viewport` uses the default viewport if both products have it, else the one both share, else refuses listing the choices; without a seat it uses the side's only seat, else the other side's seat, else refuses listing them | count every level-1 node a place and every `unknown` a dead item | the probe's own summary said 14 places / 24 dead where the engine said 25 / 25: a group header has no destination and a tab is not a place. The probe writes `target: "unknown"` on every node (it resolves no href to a screen id) so deadItems stays an upper bound, said in the limitation | the probe resolves nav hrefs to registry screen ids |
| CMP-UI-LOOP-1 coverage: `ui-coverage/1` may carry `plan: {na: [{states, why, products?, screens?, seats?, viewports?}]}`; a BLANK cell matching a rule is counted `n/a` with the rule's `why` (`plannedNa`, `plannedNaReasons` in the answer); a rule without `why` or `states` is refused; a captured, failed or already explained cell is never changed | write each n/a cell by hand in the run | the run plan knows a whole state is out of scope (no seeded workspace); one rule states it once, and a blank that nothing explains stays blank and keeps the run incomplete | the probe emits the n/a cells itself |
| CMP-UI-LOOP-1 probe contract: metrics E1..E14 (E13 repeated same-label actions, E14 equal-weight buttons with no primary; a capture carries 12 or 14 keys and its pass count is over the keys it has: `of` is per capture); `support.class: redirect` is shown `redirect -> target`, is refused by `ui diff` and left out of `ui matrix` scoring; `ui graph` adds `complete` and reads `truncated.actions`, `truncated.screenActions[]`, `caps.actions`, `caps.screenActions`, `caps.clickTimeoutMs`, each a `graph_truncated` limitation. `detail` strings (E6 `offscreen-right:` / `tab-cut:` / `panel-cut:`, E10 `nav-dup`) are never parsed | keep METRIC_COUNT 12 and `/12` | the probe now writes 14 keys; older 12-key runs still read and score over 12 | a third metric batch |
| CMP-UI-LOOP-2 run-root inputs: the probe writes `registry.json` / `archetypes.json` beside `ui/` (and `ui/runs/`), with sha256 equal to the `inputs.registryDigest` / `archetypesDigest` of the runs | the engine reads `ui/<file>` first, else `<root>/<file>` when no run contradicts it; a mismatch uses none and adds `registry_digest_mismatch` / `archetypes_digest_mismatch`; `limitSource` becomes `registry:<archetype>` and the archetype limits apply | trusting a root file without the digest check | a run that records no digest (the file is then accepted, nothing contradicts it) |
| CMP-UI-LOOP-2 blocking: a capture-level `blocking` object (`label` read, other keys pass through) means a dialog covers the page | `ui show` says `blockedLine: blocked by dialog <label>` with no metrics and `pass: null`; `ui diff` refuses; matrix cells say `blocked by dialog <label>` (devices view: class `blocked`) | scoring the dialog as the page | the probe worker confirms the field name |
| CMP-UI-LOOP-2 matrix map and nav source: `ui matrix --map <file>`, else `ui/map.csv`, else `<ui-root>/map.csv`; an unknown family lists the map.csv family names; `navSource: heuristic` on a nav carries limitation `nav_inferred` into `ui nav` / `nav-diff` (`navSource` shown only when set) | a sweep keeps map.csv in the run root; a fallback sidebar is a guess | silent proven-looking navs | a probe nav source other than `heuristic` |
| CMP-UI-LOOP-3 read-only net: `net.readOnly {mode, blocked: [{method, host, path}]}` (probe `--read-only-net`) is accepted; `ui show` prints `read-only net (<mode>): N blocked` in `netLine` and echoes `net.readOnly`; it is a record of what the guard refused and is never compared by `verify` (an unknown field inside it is still `invalid_evidence`) | the engine rejected the whole capture with `unknown field readOnly`, so every read-only capture verified as unreadable | ignore the block | - |
| CMP-UI-LOOP-3 version: `--version` prints `<crate version>+<short git sha>` (build.rs embeds the commit; `unknown` without git) | every commit printed the same 0.1.3, so a run could not say which engine read it | crate version only | - |
| CG-REFGC append-only exception: the four delete triggers on `node`, `edge`, `community`, `community_member` carry a `WHEN` clause that refuses a delete unless the row's run is a ref run (`run.ref IS NOT NULL`); head runs stay append-only exactly as before; `gc --refs --apply` is the only code that deletes them and drops or recreates no trigger; a store with the old unconditional triggers is upgraded once, on a writer's open. Ruling (the maintainer's orchestrator, 2026-11-18), quoted: "do NOT drop and restore the append-only triggers. Keep them permanent and make the exception explicit in the trigger itself: ... a delete is refused unless the row's run is a ref run (`run.ref IS NOT NULL`); head runs stay append-only exactly as now. Ref runs are a prunable cache, like `parse_cache`." | drop the triggers for the span of one transaction (built first, refused); a `removed` status with the rows kept (storage grows with every branch) | ref runs hold a full graph each (about 90,000 nodes on a large repo) and branches come and go, so keeping them forever is a leak | a need to keep a ref run as evidence: cite it from a claim, which `gc --refs` refuses to remove |

## Health verb (2026-11-18, lane CG-HEALTH) - provisional
- `health` is one query over the latest run plus the clone's files; baselines are files, never store tables.
- A cycle is reported as the shortest cycle through each edge inside a strongly connected component (not every elementary cycle):
  a new edge that closes a cycle then always yields a new key, which is what the ratchet needs, and the listing stays bounded.
- Dead imports are statement-level, read from the file text (edges carry no names). Rust trait imports used only through methods
  are skipped by name (`Write`, `Read`, `*Ext`, ...); the JSX `React` default import is skipped. Files changed since the build are
  skipped and said so. Duplicate bodies drop the signature line, so renamed copies match.
- Keys never include a measured value. Dead-code candidates are in the report but join the ratchet only with `--ratchet-dead-code`
  (confidence unknown; a new unreferenced helper should not fail a gate by default).
- No dependency added: the toml subset is parsed by hand like the provider table, globs become `regex`.

## Plan 14 review fixes (2026-11-18, branch feat/plan-14)
- **B1** a branch's `changed` row is on base only when base holds the head body (`same_symbol`, `body_hash`) or a same-name copy
  strictly nearer to head than to the merge-base body (Jaccard(base, head) > Jaccard(base, merge base), on top of the 0.9 floor).
  `base_removed` resolves only a `removed` row; a changed symbol base removed or moved without the change is a `stale_conflicts`
  row, and `base_moved_to` names where base keeps the merge-base body. Why: a moved copy of the old body is near head too, and a
  wrong "already on base" retires real work. What would change it: a rename-aware identity (base symbol -> merge-base symbol).
- **M3** trivial bodies: `body_hash` and `name_and_tokens` need at least `MIN_BODY_TOKENS` = 8 tokens after the signature line
  (a token minimum, not health's `min_lines`: lines would make every two-statement fixture and real helper trivial, and a
  one-line stub is the case that matched at 1.0). Below it the row answers `already_on_base: null`, `note: trivial_body`;
  `same_symbol` (identity) still applies. What would change it: a measured false match above 8 tokens.
- **M2** one delta, one set of options: base, head and merge base are read from runs of the running engine's provider version and
  the repo's `add` subset (what `build --ref` uses when given none). A run of the commit read otherwise is refused, naming the
  difference; `--build-missing` / `--refresh` build the side with the delta's options. Why: a `--include src/**` base and a whole
  head made everything outside `src/` look added. What would change it: `delta --include/--exclude` (the wanted subset given).
- **M1** a ref's tree is read as raw blobs (`git ls-tree -r -z`, `git cat-file --batch`) and written by the engine, replacing
  `git archive | tar -x`, which ran the clone's smudge filters (git-lfs fetches and writes `.git/lfs/objects`), converted eol and
  honoured export-ignore. Symlinks become regular files holding the target (git's `core.symlinks=false` form; never followed, never
  a failed build on Windows); submodules are skipped; an unsafe path (absolute, `..`, `.git`, a Windows drive colon) refuses the
  tree. Still a process call, no new dependency. MINOR (same lane): `<commit>.lock` (create-new, stale after 10 min) serialises the
  extraction, which goes to `<commit>.tmp-<pid>` and is renamed into place before `<commit>.complete` is written.
- **MAJOR (gc)** a resolve that cannot ask the clone (missing or unmounted folder, not a repository, git not runnable) is
  `unknown`, never `gone` (`gitref::probe`). `gc --refs` skips every run of such a ref, whatever else would remove it, lists them
  in `unknown` and says so; `repos --stale` and the query `stale` limitation show `unknown`. Why: an unmounted disk made every ref
  `gone` and an apply deleted every ref run. What would change it: none.
- **M5** `run.ref` / `run.ref_commit` decide whether a run's graph rows may be deleted, so a `run_ref_fixed` trigger
  (`BEFORE UPDATE OF ref, ref_commit ON run`) refuses a change once the run is not a fresh `running` row without nodes (build.rs
  sets both on that row right after inserting it). Schema ruling: within the plan 14 schema ruling (`runs.ref`), it only freezes
  the column CG-REFGC's delete exception reads. `claim_on_with` refuses a chosen run whose `ref` is set, whatever pinned it.
- **MINORs** (one test commit, one fix commit; each test red on the code before):
  - `gc --refs`: a cited run is skipped (kept with its tree, listed in `cited`, a `partial` limitation), not a refusal of the whole apply.
  - ids never reused: `gc --refs` records `meta id_hwm:run` / `id_hwm:node` (the largest id before it deletes); `insert_run` and the
    first node of `insert_nodes` take the id after it when the table's max is below. A meta row, not AUTOINCREMENT (which would
    rebuild `run` and `node`); edge and community ids are not referenced outside their run and are left as they are.
  - `--ref <prefix>`: compared with `substr(ref_commit, 1, n) = prefix`, never `LIKE` (a `_` or `%` matched every commit).
  - `newest_timestamp` (relevance's deterministic now) reads head runs only.
  - `COMPAREGRAPH_PREV_RUN` is honoured only for ref builds and documented as a test hook.
  - `decide --ref --summary-from-delta` with a commit prefix that names two recorded deltas is refused (`invalid_arguments`);
    `delta`'s summary record (a meta row) is an action-log line (`delta-record`, by `engine`).
  - `health`: a duplicate group's key is `duplicate-body:<body hash>:<member-set hash>`, so a third copy of a baselined pair is new
    (and the pair's key reads as fixed). A rename of a member changes the key too: the group is then a different finding.
  - `ADDED_COLUMNS` listed the four decision columns twice; once now, with a unit test.
  - Skipped as asked: `show --ref --detail full` is documented as head-only.

## Plan 14 review round 2 (2026-11-18, branch feat/plan-14)
- **Ruling: one rule for "already on base"** (replaces B1's per-row logic; code: `delta.rs::Judge::rule`, one function, one doc
  comment). Two review rounds found "already on base" wrong in different row types (changed, then added and removed), each
  patched on its own; the rule is now stated once and applied to every row:

  > A branch change is on base only if base holds the branch's version of it, and that version was not already on the merge base.
  > - **added / changed** (head body H, merge-base body M; M is absent for a pure add): resolved iff some base symbol B (the
  >   same qualified name, or another name or path) has the same normalised hash as H, or near-matches H with J(B,H) >= 0.9 AND
  >   J(B,H) > J(B,M); AND that B's (kind, qualified name) did not have the same hash on the merge base (B is new or changed on
  >   base since the fork; old code never shows the branch's work). For an added symbol, M is the merge-base body of the same
  >   name and kind if one exists (one the branch removed first), else its `removed` partner from a move (the removed
  >   merge-base symbol of its kind nearest to it at J >= 0.9).
  > - **removed** (merge-base body M): resolved iff base holds no symbol with hash M and no near copy of M (J >= 0.9) under any
  >   qualified name or path, and does not hold the symbol under its own (kind, qualified name). If base holds a copy,
  >   `base_moved_to` names it and the row stays unresolved.
  > - Everything else is not on base. `base_moved_to` names where base keeps the old body when relevant, and a changed or
  >   removed symbol that base changed, removed or moved its own way is a stale conflict (`stale_conflicts` counts both).

  Read this way where the brief left it open, each stated so a reader can overturn it:
  - near candidates are base symbols of H's (or M's) name and kind, under any path (the same qualified name included); a symbol
    base renamed AND edited is found only by an exact hash. Comparing every base symbol is quadratic on a 90,000-node repo.
  - a copy of M under another name counts only when that base symbol is fresh (new or changed since the fork): a symbol that
    already held M's body on the merge base is a duplicate there, not a place base moved the deletion's target to.
  - a near copy of M counts only when it is not nearer the branch's own new version (the head partner of a move) than M:
    otherwise base took the branch's moved change and the old half of the move is gone from base (R2-5 is then wholly on base).
  - `trivial_body` (below `MIN_BODY_TOKENS`) still blocks `body_hash` and `name_and_tokens`, never `same_symbol`.
  - the whole-tree comparison has no merge base: every base symbol counts as fresh and the same key is not a near candidate.
  - a branch that made two edits of which base took the first is read as near (`name_and_tokens`, confidence < 1, never in
    `already_on_base_exact`): base is nearer the branch than the merge base. The review probe wanted 0; the brief's rule gives
    near, and the confidence says it is not exact.

  Why: a wrong "already on base" retires real work, and the per-row patches disagreed with each other. What would change it: a
  rename-aware identity (base symbol -> merge-base symbol), or a measured false match.
- **Trivial-body floor (amends M3)**: `MIN_BODY_TOKENS` = 8 counts the tokens after the END of the signature, not after its
  first line: decorator lines (`@...` with their bracketed continuation) are skipped, then from the symbol's name the first
  depth-0 `:` (Python) or `{` (`=>` for an arrow function), brackets and string literals skipped; else the depth-0 `)` closing
  the parameters; else the first line. A leading Python docstring is not body. The provider records no body start, so there is
  none to prefer. Why: a `pass` stub with a multi-line signature and a docstring + `pass` matched at 1.0. Pinned by a boundary
  test (7 tokens `trivial_body`, 8 a match). What would change it: a provider body-start column.
- **Tree path safety (security, amends M1)**: every path of a ref's tree passes git's `verify_path` rules with core.protectNTFS
  and core.protectHFS on, on EVERY platform (one tree, one answer; git itself defaults protectNTFS on everywhere since 2.24):
  `.git` in any case, after HFS-ignorable code points are dropped (`hfs_dotgit`), with trailing dots or spaces (`ntfs_dotgit`),
  its 8.3 alias `git~1` (`ntfs_8dot3_dotgit`), any `:` (an NTFS stream or a drive, `ntfs_stream`), any component ending in a dot
  or space (`trailing_dot_or_space`), plus absolute, `..`, backslash and NUL. One such path refuses the whole tree with the new
  code `unsafe_tree` (`data.path`, `data.rule`; recovery `none`) and nothing is written. Case-folded duplicates (`A.txt` and
  `a.txt`, or folders `Dir/` and `dir/`) are SKIPPED, all of them, with a `case_collision_skipped` limitation (chosen over a
  refusal: real trees carry them, the Linux kernel among them, and skipping both writes nothing ambiguous). A path that is not
  UTF-8 is skipped with `non_utf8_path`, never renamed lossily. Tree limitations live in the `.complete` marker (JSON) so every
  build of the commit reports them. Not covered: Unicode normalisation collisions (NFC vs NFD) and Windows reserved device names
  (`aux.c`), which git refuses only on Windows itself. What would change it: a tree that must be read despite one of these paths.
- **MINORs, round 2** (one test commit, one fix commit; each test red on the code before):
  - blobs are streamed into the tree (`io::copy` over `take(size)`), and a blob over the build's `--max-file-bytes` is never read
    from git (`skipped_oversize`, "not extracted from the ref's tree"). The `.complete` marker records the limit it was
    extracted with; a read with a larger limit extracts the tree again (marker first, under the lock).
  - submodule entries are counted: `submodule_skipped` with the count.
  - a `.complete` marker whose folder is gone is not a tree: it is extracted again (never read as an empty tree).
  - `gc --refs` removes a tree under its `<commit>.lock`, the marker before the folder; a run whose tree lock is live is kept,
    listed in `busy`, and said in a `partial` limitation.
  - the tree lock holds the holder's pid and a heartbeat (mtime every 2 s while held); it is taken over only when the heartbeat
    stopped 120 s ago AND the holder is not known to run (`/proc/<pid>` on Linux; elsewhere the heartbeat alone). A recycled pid
    can hold a dead lock until the 30-minute wait refuses (`store_busy`); remove the file by hand then.
  - a ref run records the file limits it read with (`meta run_limits:<run>` = `{max_files, max_file_bytes}`; a meta row, no schema
    change; removed by `gc --refs` with the run). `delta` refuses sides whose recorded limits differ (`invalid_arguments`, the
    limits per side in `data`), says `partial` when a side has none recorded, and carries each side's run limitations
    (`truncated_files`, `skipped_oversize`, `skipped_file`, `case_collision_skipped`, `non_utf8_path`, `submodule_skipped`) into its
    own, naming the side, ref and run. A build does not reuse a ref run of other recorded limits.
  - the `gc-refs` action-log line carries `inputs.id_hwm {run, node}`; `adopt_file_head` (restore-store) raises the store's marks
    to the highest the log carries, and restore-store raises them to the replaced store's largest ids too.
  - `delta` appends a `delta-record` line only when the kept value changes.
  - a failed `git diff` is a `partial` limitation and the three file counts are null (not known), not zero.
  - `repos --stale` filters BEFORE paging (pages and `total` count stale repos), asks the clone once per ref name, probes at most
    5,000 ref runs per call (a `truncated` limitation names the repos left unjudged), and lists at most 100 ref runs per repo.
  - `health --check` over a partial read (`files_skipped`, `cycles_truncated`) answers `check.partial: true` with
    `partial_reasons` and a message starting `partial:`; the exit code stays the ratchet's (chosen over failing: a file edited since
    the build would otherwise fail every gate, and the flag is machine-readable).
  - `decide --ref R --commit C` refuses a C that names no single commit of the clone, or that R (while it resolves) does not reach
    (`git merge-base --is-ancestor`); a gone R is judged by C alone; an unreadable clone refuses (`clone_unavailable`).
    `an_ambiguous_short_commit_for_a_branch_verdict_is_refused` now keys its two recorded deltas on feat's real sha prefix (its
    fake commits are refused before the ambiguity is reached).
  - bigrams are cached per side and symbol (`delta::Grams`; unit test only, no behaviour to turn red).
- **Round 3: near matches are never landed work** (the coordinator, 2026-11-18): `share_on_base_exact` counts exact rows only
  (`same_symbol`, `body_hash`, and removed rows base holds nowhere); `share_already_on_base` is KEPT and equals it (older readers
  and `decide` records keep working, none of them silently reads near rows as landed); `already_on_base` equals
  `already_on_base_exact`. Near matches are `summary.near_on_base {count, rows}`, each row with `j_head` = J(B,H) and
  `j_merge_base` = J(B,M) (null for a pure add), rows capped at `--max-nodes` (a `truncated` limitation). A near row sorts with the
  rows not on base and a changed near row base changed or moved counts as a stale conflict. `decide --summary-from-delta` stores
  both. The verdict reads the exact share; near rows are for a person (`docs/usage.md`). The whole-tree share is exact-only too.
- **Round 3: Windows reserved device names** (`con`, `prn`, `aux`, `nul`, `com1`-`com9`, `lpt1`-`lpt9`, any case, with or
  without an extension: `aux.c`, `NUL.txt`), amended the same day by the coordinator: they are not an attack (unlike a `.git`
  alias, which stays `unsafe_tree`), and refusing the whole tree blocked real repositories (the Linux kernel holds `aux.c`). Such a
  path is SKIPPED on every platform, never written, with a `windows_reserved_skipped` limitation (the count and the first 10
  paths), the same treatment as case-folded duplicates; the build goes on and one tree extracts the same everywhere
  (`gitref::reserved_component`). This supersedes the "not covered" note on reserved names above. **Known and unhandled:**
  Unicode normalisation collisions (an NFC and an NFD spelling of one name, which HFS+ and some macOS file systems fold to one
  file) are neither refused nor skipped.

## Plan 14: the delta model (2026-11-19, branch feat/plan-14)
- **Ruling: the delta "already on base" model** (the maintainer's design read of 2026-11-19, kept in the maintainer's private notes; code: `delta.rs::Judge::judge_heads`, `Judge::removed`, and the backing checks in
  `delta`). It **supersedes** the round-2 ruling "one rule for already on base" and the round-3 ruling "near matches are never
  landed work" as rules of judgement (the round-3 field names `share_on_base_exact`, `share_already_on_base` and
  `near_on_base` stay). Why: three rounds of patching `Judge::rule` each leaked a false exact in a new shape; its one provenance
  test (`fresh`, the base symbol's own key on the merge base) broke on any base file move, one base copy vouched for many branch
  rows, a removed row resolved when base merely did not read the file, and limitations were display-only. A false exact retires
  real work. What would change it: a rename-aware identity, or a measured false unknown rate that blocks real retirements.

  > **Copy counts.** Count copies per `(kind, body hash)` over the whole tree, in three trees: `m(x)` the merge base, `h(x)`
  > head, `b(x)` base. Count every symbol (stop dropping duplicate keys in `load_side`).
  >
  > **The unread set.** `U(T)` is the set of blob oids from `git ls-tree -r` at T's commit: inside the repo's subset; in a
  > parsed language; with no `file` node in T's run. This one mechanism covers oversize files, non-UTF-8 content and paths,
  > reserved names, case collisions, truncation and minified files.
  >
  > Each row answers `on_base: yes | no | unknown`, with `via` and `why`.
  >
  > **Added or changed row (head hash x):**
  >
  > | step | rule | answer |
  > |---|---|---|
  > | A1 | base holds the row's `(kind, qn)` with hash x, and no `#n` duplicate name exists in that file on either side | yes, `same_symbol` |
  > | A2 | fewer than 8 body tokens, and not A1 | unknown, `trivial_body` |
  > | A3 | `h(x) - m(x) <= 0` (a copy, move or swap of merge-base code) | unknown, `body_on_merge_base` |
  > | A4 | `credits = min(h-m, b-m)`, less x's A1 rows; r rows remain | `credits >= r`: yes, `body_hash`; `credits <= 0`: no; otherwise all r rows unknown, `shared_credit` |
  > | A5 | an A4 yes also needs `U(mb) ⊆ U(base)` and `U(mb) ⊆ U(head)` (as multisets) | otherwise unknown, `merge_base_unread` |
  > | A6 | a `name_and_tokens` hit | never yes; turns a no into unknown, `near` |
  >
  > **Removed row (merge-base hash y):**
  >
  > | step | rule | answer |
  > |---|---|---|
  > | R1 | base still holds the key | no (a stale conflict if base changed it) |
  > | R2 | `b(y) >= m(y)` | no; `base_moved_to` lists every base symbol with hash y |
  > | R3 | `0 < b(y) < m(y)`, or a near copy exists, or `h(y) >= m(y)` (the branch only moved it) | unknown |
  > | R4 | `b(y) = 0`, and `U(base) ⊆ U(mb)`, and base added or changed no gitlink since the fork | yes |
  > | R5 | `b(y) = 0`, but base gained an unread blob or a gitlink | unknown, `base_unread` |
  >
  > **The summary.** `share_on_base_exact = yes rows / all rows`. Unknown counts against the share and is reported as
  > `unknown {count, by_why}`. A branch with any unknown row is read by a person before it is retired.
  >
  > **Backing checks (git, coarser).** Blob equality: a branch-touched path with the same blob oid on head and base makes every
  > row in it yes (`same_file`). Residue outside symbols: for each path in `git diff mb..head` whose head and base blobs differ,
  > every `-U0` hunk outside the judged symbol spans becomes one unknown item in the denominator. So does every touched file with
  > no rows (top-level code, SQL, config).
  >
  > **Delete:** `fresh`, and its use in `body_hash` and `copies_of`; `removal_resolved` as "no copies found"; the three-way
  > `already_on_base` encoding; `CARRIED` as a code list (carry every limitation of every side); the dropping of duplicate keys
  > in `load_side`. **Keep:** the near machinery, as evidence for unknown only.

  Read this way where the design left it open, each stated so a reader can overturn it:
  - A1's "no `#n` duplicate name": the row's name is defined at most once in that file on base and on head (the provider names a
    redefinition `name#2`, ...; the numbering shifts when a copy is added or removed). Excluded rows go on to A2-A4.
  - A4's "less x's A1 rows" counts A1 rows of added and changed rows together (one body's copies are credited across both
    sections). The whole-tree comparison has no merge base: m = 0, U(mb) is empty, and the head symbols base holds as they are
    play A1's part (base's copy of such a body is that symbol's own).
  - R3's whys: `base_copies` (0 < b < m), `near` (a base symbol of the removed one's name and kind, under another key, with
    J >= 0.9 to its merge-base body), `branch_moved` (h >= m). R4's via: `absent_on_base`. Checked in that order.
  - "base added or changed no gitlink": every (path, commit) gitlink of base is on the merge base as it is.
  - A side whose tree git cannot list has an unknown unread set: it is never within another (no A5 or R4 yes) and the delta says
    `partial`; it is not a refusal. A side with unread files says how many.
  - `base_moved_to` lists every base copy (sorted by path), bounded by `--max-nodes` with a `truncated` line.
  - `same_file` applies after the symbol rules (a row already yes keeps its `via`); a path absent on both head and base is not
    the same blob (base may have moved it). A yes by `same_file` drops the row's near evidence.
  - Residue: a hunk is outside the symbol spans when one of its non-blank lines (removed lines against the merge base's spans,
    added lines against head's) lies in no symbol of that side (unchanged symbols included: a reformat inside a symbol is judged
    by its tokens, not its lines). A touched file in which neither side has a symbol is ONE item (`file_without_symbols`), not
    one per hunk; others give `outside_symbols` items with the hunk header. A touched rowless file that holds the same blob on
    both sides adds nothing (the design gives no yes item for it). A failed diff is an item (`diff_failed`).
  - The summary's `on_base {yes, no, unknown}`, `unknown {count, by_why}` and the share's denominator `branch_items` count rows
    and residue items; `branch_symbols` stays the row count.
  - Every limitation of every side is carried, naming the side; the first `--max-nodes` per side, then one `truncated` line
    counting the rest by code.
- **Changed tests** (each with its reason in the test): `r2_base_took_a_moved_change_under_another_path_exactly_and_nearly`
  (the removal half of a move base also took reads unknown, `near`: shares 0.5 and 0.0, were 1.0 and 0.5, as the design's
  "moves the branch made that base also took read unknown" says); every `branch_delta.rs` assertion on `already_on_base` /
  `note` reads `on_base`, `via`, `why`, `matches`, `near`; `decide --summary-from-delta` callers pass `--base`.
- **Probe answers** (round 1-3 review probes, `tests/delta_model.rs` and `tests/branch_delta.rs`; none is a yes):
  P1 changed f `no` (credits 0), share 0.0; P2 and P2b both rows `unknown, body_on_merge_base`, 0.0; P3 `no`, 0.0; P4 removed
  `unknown, base_unread`, 0.0; P4b not yes, 0.0; P5 `unknown, base_unread` with `windows_reserved_skipped` carried, 0.0; P6 and
  P6c the changed definition not yes, 0.5; P7 `no`, 0.0; P8 `whole_tree.summary.share_on_base_exact` present; P9 f `no`, k
  `yes, same_symbol`, 0.5; the round-2 probes as the `r2_*` tests state.
- **MINORs, round 3** (one test commit, one fix commit):
  - tree locks hold `<pid> <token>`; a stale one is taken over by an atomic rename aside and a check that the moved file is the
    one seen stale (a live one is put back); a holder removes its file only after reading its own token back; the heartbeat
    keeps only its own file fresh; the extraction temp folder is unique per process and per call.
  - readers: `materialise` registers a heartbeated reader file under the lock; a build and each side of a delta hold it while
    reading. A re-extraction waits (lock held, bounded by the 30-minute wait) for the old tree's readers; `remove_tree` never
    waits: a live lock (held, or being created) or a live reader means not now (`gc --refs` lists the run as busy).
  - the near rows' cap at `--max-nodes` has a test.
  - the duplicate-key limitation says what the code keeps (every copy counts; the first by path and line is the row).
  - `decide --summary-from-delta` needs `--base <ref>` (batch rows `base`): the kept delta must have used that base (the same
    name, and the commit it names now when it resolves), else `invalid_arguments` naming the base it used.

## Plan 14 round 4 (2026-11-19, branch feat/plan-14)
- **Invariant (the coordinator's round-4 ruling): every line the branch changed (merge base -> head) is accounted for by a
  judged row; any change not accounted for is an unknown item.** Judged rows are the added, changed and removed rows; their
  spans are head's lines for added and changed rows, the merge base's for removed rows and for the merge-base symbol of a
  changed row. An unchanged symbol accounts for nothing (a re-indent, whitespace in a string or a reordering inside it is an
  item). Why: round 4 found 11 false yeses in 6 causes, each a change no row and no item saw. What would change it: none.
- **B1 identity is not tokens alone.** A1 and `body_hash` also need equal raw text: the body's lines without their CR, the
  indentation common to all of them removed, the symbol's own name masked (`Sym::raw`); counted one to one like the tokens.
  Tokens equal and text not: unknown, `text_differs`. A hunk is accounted for when every non-blank line of it lies in a judged
  span on its side and it touches one; a hunk of blank lines alone is an item (whitespace inside a line is never blank).
  Read so: blank lines inside a hunk that touches a judged row are its separators.
- **B2 never trust porcelain diff.** A modified file's hunks come from `git diff -U0` of its two blob ids (no path, so no
  attribute, textconv or diff driver applies), with `--text --no-textconv --no-ext-diff --no-color --ignore-submodules=none
  --src-prefix=a/ --dst-prefix=b/` and `diff.noprefix`/`diff.mnemonicPrefix` overridden; an added or deleted file is one hunk of
  its blob's lines (`git cat-file`). Headers are read only between hunks and each hunk takes exactly the lines its header
  counts (a removed `-- ` line is a line); output that does not add up, or no hunk, is an item (`diff_failed`).
- **B3** the touched set, `same` and `base_files` come from the TreeIndexes ((mode, oid) of every blob and gitlink): a gitlink
  change is an item (`gitlink_changed`, whatever `.gitmodules` says), a mode-only change too (`mode_changed`); same_file
  compares (mode, oid).
- **B4** A5 also needs the merge base's gitlinks on base and head as they are.
- **B5** with a subset, every blob in a parsed language outside it counts as unread for A5 and R4 (a symbol base moved out of
  the subset, or a credit from an excluded copy, is not seen by the counts).
- **B6** a file of a side's run missing from its cached tree re-extracts the tree once (`rebuilt` says `tree: re-extracted`);
  a symbol still unreadable on any side blocks A4/A5 (merge base, base or head) and R4 (base).
- **M1** lock and reader tokens are `<pid> <start>_<pid>-<n>`: on Linux `<start>` is field 22 of `/proc/<pid>/stat` and
  liveness compares it (a recycled pid is a dead holder); elsewhere a nonce, and on Windows the heartbeat alone decides (no
  start time without a system call this crate does not make).
- **M2** the kept delta records `engine`, `provider_version` and `model` (`delta::DELTA_MODEL` = `plan14-r4`); `decide
  --summary-from-delta` refuses another one, and refuses a `--base` that no longer resolves.
- **Minors**: same_file compares (mode, oid); a null share (no item at all) is for a person to read too (docs/usage.md).
- **Changed tests** (reason in each): `a_lane_merged_into_base_with_a_rename_is_entirely_already_on_base` (base's bar2 indents
  otherwise: `text_differs`, share 0.5, was 1.0); `a_failed_git_diff_is_a_limitation_not_empty_lists` (the failure named is the
  tree listing); `an_ambiguous_short_commit_for_a_branch_verdict_is_refused` (a real delta under the full sha);
  `r4_crlf_conversion_only` (also asserts an item).
- **Guards pinned** (each test fails under its mutation, run one by one): R3 `branch_moved` off, R3 `base_copies` off, `sub()`
  true for an unknown set, A5's U(mb) within U(head) half removed, the residue's removed-lines side off, the whole-tree
  `identical` subtraction off, a failing diff made silent, the M2 model check off, a gone base accepted.

## Plan 14 round 5 (2026-11-19, branch feat/plan-14)
- **Ruling: the backstop** (the coordinator's round-5 ruling). A yes is checked against git's own merge, the thing it predicts:
  `git merge-tree --write-tree --no-messages <base> <head>` (git >= 2.38), read-only for the clone (its objects go to a
  temporary object directory under the store; the clone's own objects are an alternate; removed after). For each yes row: if
  the merged tree's (mode, oid) at the row's path is not base's, or the path conflicts, the row is unknown,
  `why: merge_changes_file`, and `model_via` keeps how the model had it. If git cannot merge (too old, an error), every yes is
  unknown, `merge_check_unavailable`, with a `partial` line. A share of exactly 1.0 also needs the merged tree to be base's
  tree; otherwise one unknown item `merge_changes_tree` names the first path that differs (the share is then below 1, and the
  item says which). The backstop only turns a yes unknown, never the reverse. Why: five rounds found false yeses in shapes
  the model did not foresee (modes, CRs, string whitespace, parse errors, path encodings); the merge is the ground truth the
  share predicts. What would change it: none.

  Consequence, stated so a reader can overturn it: a yes for a copy of the branch's work that base holds under another path
  (`body_hash` across files) or in a file base otherwise differs from is now unknown (`merge_changes_file`, `model_via:
  body_hash`): merging would still add or change that file. A yes survives where the merge leaves base's file as it is.
- **Defence in depth** (each with its own test, read on its own under the backstop): B-1 a `mode_changed` item whenever
  head's mode is not the merge base's and base's is not head's, whatever the content did; B-2 the raw text's common
  indentation is the exact leading bytes every non-blank line shares, and a whitespace-only line is kept as it is; B-3 a CR
  is text (the cached files keep it); B-4 TreeIndex keys a non-UTF-8 path by git's C-quoted form, a key two paths share is
  counted and `partial`; B-5 a file base changed since the fork (or only the merge base holds) whose grammar reports a parse
  error (tree-sitter `has_error`, `providers::reference::has_parse_error`; vendor/ untouched) counts as unread.
- **Minors**: hunks_of sets `diff.interHunkContext=0` and `diff.context=0`; parse_hunks refuses a line after a hunk that is
  neither a hunk header nor its `\ No newline` marker; `whole_tree.summary.share_identical` replaces its
  `share_on_base_exact` / `share_already_on_base` (how much of head base holds as it is: no residue, unread or merge check,
  so never a retirement signal).
- **Proof**: at 451f025 (the backstop, none of B-1..B-5) all 18 round-5 probes read below 1.0; with B-1..B-5 reverted on the
  final code the probes still do (mutation `fixes_off_backstop_on`). Each B fix reverted alone turns its own test red, and so
  does each pinned guard (the `touches` half, the unreadable block for A4/A5 and R4 via `Judge::new`, the parse_hunks cases).
- **Changed tests** (reason in each): rows_list_what_is_not_on_base_first, r2_the_trivial_floor..., r2_base_took_a_moved_change...
  (0.0, was 0.5), a_lane_merged_into_base_with_a_rename... (0.0), s1_two_base_copies (0.0), s3 gitlink, s4 top-level (0.0),
  g4 diff-failed and unlanded-deletion, p8_whole_tree... (share_identical); r5_lossy_path_collision... (its `git branch -f main`
  on main itself, which git refuses, removed).
- **The TSX grammar for `.tsx`** (the coordinator's ruling, option 3, 2026-11-19): 377 of the 428 base files the round-5
  parse-error rule counted unread on massrelay were `.tsx`, read with the TypeScript grammar the vendored parser maps `tsx` to
  (JSX is an error there). The provider now reads `tsx` with `LANGUAGE_TSX` outside `vendor/` (`parse_file`; the vendored files
  are byte-identical, docs/THIRD_PARTY_NOTICES.md) and `has_parse_error` uses the same choice; `jsx` keeps the vendored
  JavaScript grammar, which reads JSX (pinned by `tests/tsx_grammar.rs`). The provider version gains `+tsx`, so runs built
  before are rebuilt by `--build-missing`. The `tsx` language digest was re-golded on purpose: the fixture's call inside JSX
  is now found (calls 1 -> 2), and an arrow component bound to a const is a function node (`tests_cases.rs`, reason there).
- **`NO_SYMBOL_LANGUAGES` = `sql`**: the vendored SQL extractor yields no symbol (its node names do not match the SQL grammar it
  is given; the fixture's CREATE TABLE and VIEW give none), so a `.sql` file cannot hide one and its parse errors do not count
  as unread (43 of the 428). `html`'s fixture has no symbol either, but its extractor can yield one, so it stays under the rule.

## Plan 14 round 6 (2026-11-19, branch feat/plan-14)
- **B1** the backstop reads `git merge-tree -z`: conflicted paths come raw from the NUL-separated output and are keyed like the
  tree listing (`path_key`), so a path with a `"`, a tab, a newline or a non-UTF-8 byte is matched; and a share of 1.0 needs no
  conflict at all (`merge_conflict` item), since a modify/delete conflict keeps base's side and the tree check alone passes.
  The share-level item backs a per-row key that misses: a conflict path is always one the branch touched, so on a plain path
  the per-row check (`merge_changes_file`) answers first.
- **B2** work base merged and then took back lies before the merge base. F is the newest commit of base's first-parent chain
  that head reaches. When F is not the merge base, git merges head into base with F as the merge base
  (`merge-tree --merge-base=F <base> <merge base>`, git >= 2.40, the same hardened options): the branch's work before the
  merge base is F -> merge base, and an item `merged_into_base_before` is made where merging that work into base changes
  base's entry or conflicts, and head differs from base there, unless an item names it already. Work base merged and kept
  merges to base's own entry; the branch's ordinary work after the merge base is not in F -> merge base at all; base's revert
  of earlier work is undone by that merge. (The approved "the F merge of head and the regular merge disagree" read as a
  conflict on the very work both sides hold, so it flagged ordinary post-merge-base work; this form keeps every fixture the
  coordinator named. Earlier forms: the broad rule, 374 items on massrelay's loop-remind delta; "the F merge of head differs
  from base", 337.)
  **Ruling (the coordinator, 2026-11-19): ONE item per delta.** The detection stays as built (2692e98), but whenever it flags
  any path it is reported as one unknown item `merged_into_base_before` (the first path, sorted), plus a limitation
  `merged_into_base_before_paths` with the count and the first 20 paths (sorted). Why: on a repository whose lanes reach main
  as second parents of merge commits (massrelay), F lies far back and the per-path form floods every stacked lane with hundreds
  of items that drown the real rows; the guarantee needed is only that such a branch never reads 1.0 and is read by a person,
  which one item gives. If that merge cannot be had, the broad rule stands in: every path whose
  entry differs between F and head and between head and base. A listing git cannot give is one `diff_failed` item.
- **The merge is not the clone's to shape**: `--attr-source=<the empty tree>` (git >= 2.42; with an older git the backstop is
  unavailable, every yes unknown), `core.attributesFile=/dev/null`, `merge.renormalize=false`, `merge.renames=true`,
  `merge.directoryRenames=conflict`, `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`: no attribute applies, so no
  merge driver, textconv or renormalisation.
- **Minors**: the temporary object folder is a Drop guard and stale `tmp-merge-*` folders are swept (a dead holder by pid and
  start time on Linux, else older than an hour); `inherit.rs` reads `tsx` with the TSX grammar (a JSX class's `extends` is
  found); the SQL pin also checks the grammar has none of the four node kinds the vendored SQL extractor matches
  (`id_for_node_kind` 0); a test pins the provider version's `+tsx`.
- **Pinned** (each removed alone turns a test red; `mut7.json`): the per-row conflict check, the entry comparison, the 1.0
  tree rule (base renames the changed file away and holds the new body elsewhere), `-z` with raw-path keys, the
  `merged_into_base_before` items, `--attr-source`, the sweep, the tsx inheritance grammar.

## Plan 14 round 7 (2026-11-19, branch feat/plan-14)
- **B2, back-merges**: walking base's first-parent chain for F, a merge whose non-first parent head reaches is stepped past
  (head's work entered base there; a back-merge carries that merge into head). F is the first commit of the chain head reaches
  that is not such a merge (P1, P1b).
- **B2, joined histories and shallow clones**: when F is None but a merge base exists (unrelated histories joined by a merge),
  one unknown item `merged_into_base_before` and a limitation saying why (P3); when `git rev-parse --is-shallow-repository`
  says true, B2 is unknown: one item and a `shallow_history` limitation (P4).
- **Any conflict**: every yes row turns unknown, `merge_conflict` (a conflict on the row's own path stays
  `merge_changes_file`), the share-level item kept, and a `merge_conflicts` limitation lists the conflicted paths as keyed from
  `merge-tree -z` (P10; the non-UTF-8 modify/delete pins the C-quoted key). With this rule the share-level `merge_conflict`
  item is reached only when every row and item is a yes, which a conflict now never leaves: it stays as a second guard.
- **A known limit (P2)**: base fast-forwarded to the branch and then reverted its work, the branch going on: the merge base and
  F are the branch's first tip, on base's own first-parent chain, and the graph cannot tell it from base reverting its own
  commit from before the fork. The delta reads 1.0; `known_limit_fast_forward_then_revert_reads_one` asserts it so a change is
  seen. A 1.0 means git considers the branch fully merged and every change is accounted for, not that base never reverted
  earlier branch work: a person confirms before a branch is deleted, and a deleted branch is always bundled first.
- **The B2 fallback** is pinned through a test hook, `COMPAREGRAPH_TEST_NO_MERGE_BASE` (a git without `--merge-base`).

## Plan 14 round 8 (2026-11-19, branch feat/plan-14)
- **Ruling: B2 holds by construction.** If ANY commit on base's first-parent chain is a merge whose non-first parent head
  reaches (head was ever merged into base), OR no commit of that chain is reachable from head while a merge base exists, OR the
  repository is shallow, the delta carries ONE unknown item `merged_into_base_before`, its `reason` `merged_before`,
  `no_first_parent_fork` or `shallow_history`. The guarantee "such a branch never reads 1.0" does not depend on F being computed
  precisely: round 7's step-past walk stopped too early on two back-merges with a base commit between, a back-merge with a
  conflict resolution, a base commit on top of a back-merge, and histories joined twice (Q1, Q2, Q3, Q5, `tests/delta_round8.rs`).
- **The path list, for the person**: from F = the first commit of base's first-parent chain head reaches older than the oldest
  merge that took head's work, git merges F -> merge base into base; a path that merge changes on base (or conflicts on), where
  head differs from base, is listed in `merged_into_base_before_paths` (count, the first 20). Skipped, and said in the
  limitation (`skipped`), when the chain is longer than 50,000 commits (raised from 5,000 on review: massrelay main has 8,154) or that merge cannot be had; the item stays. The broad
  fallback rule of round 6 is gone: the item no longer needs it.
- **Consequence**: work base merged and kept now also carries the item (with an empty path list); round 6's
  `r6_merged_and_kept_is_no_item` and the post-merge-base test assert that, and round 7's P3 reads `merged_before` (the join is
  such a merge).
- **The seam** `COMPAREGRAPH_TEST_NO_MERGE_BASE` compiles into debug builds only (`cfg(debug_assertions)`); the verification
  greps the release binary for it.
- **Docs**: a 1.0 means git's merge of the branch into base would change nothing on base, and every change is accounted for;
  any branch base ever merged before, and joined or shallow histories, always carry one unknown item for a person; the
  fast-forward-then-revert known limit stands.
- **Last review of round 8**: a merge base off base's first-parent chain while head reaches some commit of it can only
  have entered base through a merge's non-first parent, at any depth (a side branch merged the lane, then base merged the side
  branch): that is `merged_before` too (`git merge-base --all`), so the item does not wait on the path list. Pinned with the
  list switched off by a debug-only seam, `COMPAREGRAPH_TEST_SKIP_B2_PATHS` (absent from the release binary).
- **The known limit, widened**: a fast-forward of base to the branch, or a merge that keeps the branch as its first parent (a
  foxtrot merge, e.g. `git pull` on the branch then a push to base), followed by a revert reads 1.0
  (`known_limit_foxtrot_merge_then_revert_reads_one` asserts it). A squash or a cherry-pick then a revert is not a limit: it
  reads below 1.0 (`squash_or_cherry_pick_then_revert_reads_below_one`).
- **A flaky test made robust**: in the criss-cross fixture git picks one of two merge bases by commit time; from one of them F
  is the merge base and no path is listed. The test asserts the item, and `src/a.py` when a path is listed.

## CG-2 claim ergonomics (2026-11-21, branch feat/claim-ergonomics)

Provisional choices, each open to a later round:

- **Re-anchor is a new superseding claim, not a new location on the old claim** (`claim <repo> <feature> --reanchor --author X`).
  A location is checked against the commit of its claim's run, so a location appended to the old claim would be read at the
  wrong commit. The superseding claim is written through the ordinary `claim` path (same commit read, same reach computation),
  and the old claim and its locations are never touched (append-only, D452).
- **Exact hash only.** Each cited span is looked up in the same file at the latest run's commit by the stored content hash. No
  match: refused, "the block changed", and the author re-claims. Never by symbol name (D452).
- **The reach check** keeps a hash match only where a node of the latest run that encloses it is the node the old location
  cited (every enclosing node counts, not the innermost: a block that is a whole function body is also the whole file when the
  file holds nothing else). Where the old location cited the file or a class as its narrowest node, that node is the symbol. A
  hash found at several places under the cited symbol is refused as ambiguous. The file standing in for "its container" was tried
  and dropped: the file contains every symbol, so a move to another function passed.
- **Only has/partial claims with in-tree locations** are re-anchored; a none, unknown or out-of-subset claim is refused.
  `allow_comment` is on for the new claim, because the identical hash means the old citation's own checks already passed.
- **A vacuous `--expect` is refused at parse time**: a pattern that matches the empty line, or every one of a fixed set of probe
  lines (`.*`, `^`, `.+`, `(?s).*`). A pattern that is merely broad (`\S+`) is not refused. `--expect-literal` (batch
  `expect_literal`) escapes the text, so `a.b(c)[0]` means that text.
- **`read_hits` is accepted as the old name of `hits_read`** in a `claim --batch` row, with a stderr line and a
  `deprecated_field` limitation on the row; both names in one row is refused.
- **`--dry-run`** on `claim --batch` rolls the transaction back (the summary says `committed: false, dry_run: true`), on
  `claim --reanchor` rolls back the one claim, and on `family add` computes added and retired from the store as it is and writes
  neither rows nor the snapshot (and creates no store). A single plain `claim --dry-run` is refused.
- **A closed pipe** (`comparegraph claims | head -1`) ends with exit 0 and no output: one writer for stdout handles
  `BrokenPipe`; any other write error exits 1.

### CG-2 round 2 (2026-11-21)

- **Re-anchor is one write transaction**: `BEGIN IMMEDIATE` before the spans are located, the claim is written inside it, and every
  written location's hash must equal the old one, else "the cited code changed during re-anchor" and nothing lands. A debug-only
  seam, `COMPAREGRAPH_TEST_REANCHOR_HOOK`, runs a script between locate and write so the test can rebuild at that moment.
- **A dry run writes nothing, ever.** `claim --batch --dry-run` and `claim --reanchor --dry-run` use `Store::open_for_dry_run`: a
  missing store is refused ("store missing"), a store that predates this binary's columns is refused ("store needs migration:
  run any writing verb once"). `family add --dry-run` opens the store `SQLITE_OPEN_READ_ONLY` (no checkpoint on close).
- **A re-anchored claim is labelled as a machine carry**: confidence `inferred` (never `derived`/`observed`) and a `reanchored`
  limitation naming the source claim and commit. Exact hashing cannot see a line that moved past a `return`; the label says so.
- **A file-level citation is not re-anchored**: the narrowest symbol (file and module nodes set aside, since a file that is one
  function ties with its own file node) must exist in the claim's run; otherwise a person re-claims.
- **A vacuous `--expect` is also one that every non-blank line of the cited file satisfies** (two or more such lines), so `..`,
  `\S+`, `\w` are refused; a failed `--expect-literal` reports the text as written.

## Scored reviews, slice 1 (2026-12-08, CG-REV-1) - provisional

Design: `docs/dev/scored-reviews.md`. Slice 1 records a juror's scores and lists the cells below target; it checks `path` and
`path:line` references only. The engine records and checks; it never produces a score, and no claim, matrix or relevance verb
reads a review (`tests/reviews.rs`: claims, matrix and the CSV export are byte-identical before and after an import).

- **Files plus `meta` pins, no schema change.** Rubrics are `<reviews>/rubrics/<name>.md`, runs are
  `<reviews>/runs/<rubric>/<repo>/<date>-r<round>-<juror>.json`; the run id is that path without `.json`. `meta` rows
  `review:<run-id>` (the run file's sha256) and `review-rubric:<name>`; one action-log line per rubric add and per imported run.
  `<reviews>` is `<root>/reviews`, or the folder `--reviews-root` names (it holds `rubrics/` and `runs/` itself).
- **Immutable.** A run id that exists with other bytes is refused (`invalid_arguments`; the hint names `--round N+1 --supersedes
  ID`); the same bytes again are `unchanged` and log nothing. A rubric name that exists with other bytes is refused: a changed
  rubric is a new name, so the sha256 a run pins always names the rubric it was scored against. The run file holds no timestamp
  and only the source file's base name, so an identical re-import is byte-identical.
- **One run per juror and per commit.** `juror` comes from the CSV column, else `--juror`; each distinct juror is one run. All
  rows of a run name one commit (`sha` column and `--sha`, short names resolved in the clone); two commits are refused, none is
  refused. A commit the clone lacks is `clone_unavailable`.
- **Cells.** A score outside the rubric's scale, an unknown dimension, a dimension scored twice and a number on a dimension that
  does not apply to the item are refused with the CSV row. Blank where the dimension applies is `missing` (the run is
  `incomplete`; an applicable dimension the juror left out is a missing cell too). `na` needs its reason in `evidence`; blank where
  the dimension does not apply is `na`.
- **References come from two places**: the strict `refs` column (`;`-separated, a malformed one refuses the import) and, leniently,
  the prose of `evidence`: a word is a reference when it is `name[:N[-M]]` and `name` has one of 22 source extensions, or is an
  `--alias` key followed by a line. Prose that only looks like a reference becomes an `unresolved` ref, never a refusal. Provisional:
  the extension list and the prose rule; what would change them is a real corpus whose notes lose or invent references.
- **Resolution at the run's commit**: the path as written (`exact`), then each `--evidence-base` directory, then `--alias`, then a
  UNIQUE basename in the tree (`unique_basename`). A basename that two files carry is `unresolved`, reason `ambiguous_basename`,
  with up to 10 candidates; it is never guessed. A line span outside the file is `unresolved`, reason `line_out_of_range`. A
  resolved line reference records the span's content hash and a path reference the blob id.
- **Evidence state of a cell**: `cited` (at least one reference resolved), `unresolved` (references, none resolved), `uncited` (none).
  A cell with one good and one bad reference is `cited`; the bad one is still listed and counted. Provisional.
- **`reviews gap`** lists scored cells below their target (the dimension's own target, else the rubric's), largest gap first, then item,
  dimension, run. With no `--run` it reads every run no other run supersedes. Items carry a mean only when the rubric says
  `aggregate: mean`; gaps and means are rounded to 4 decimals. Nothing is computed beyond target minus score; no weight exists.
  There is no gate in slice 1 (slice 4).
- **Envelope.** `reviews import|runs|show|gap` answer with confidence `inferred` and a `juror_scores` limitation; `reviews rubrics`
  is `observed`. Reads (`rubrics`, `runs`, `show`, `gap`) are MCP tools; `rubric add` and `import` are CLI only and need `--by`.
- **Planning reads, writing locks.** `import --dry-run` runs every check and every resolution on a read-only store and writes nothing.
  A real import plans on a read-only store too, so a refusal never opens a writer; the files, pins and log lines are written under
  the store's write lock.
- **Schema budget 65 to 70 KB.** The four review tools add about 5.6 KB of advertised output schemas (the shared $defs are repeated per tool),
  which took the total over the 65 KB cap in `tests/output_schema.rs`; the cap is now 70 KB. The per-tool cap (1700 bytes) is unchanged.
- **Schema budget 70 to 75 KB (slices 2 to 4).** Three more review tools (about 3.3 KB); the total is about 73 KB, the per-tool cap is unchanged.
- **Slice 2 (2026-12-08)**: bare file names in evidence prose are never references (the 9 "ambiguous" refs of the first smoke were prose); only
  `path:line`, `alias:line`, a path with a folder, or the `refs` column become references. `reviews check` reports problems as `check_failed`
  (pins, rubric hashes, references that no longer resolve or hash differently at the run's commit, fix commits); a cited span that differs at
  `--against` is an `aged_cells` note, never a problem; a missing clone or commit is `clone_unavailable`. `test:` finds the name in the file
  and never runs it; `commit:` must exist in the clone; `ui:`/`blob:` read `--ui-root`; `attach:` hashes a file beside the import and copies it
  to `runs/<id>.attach/`; `screen:` needs a build at the run's commit. The sidecar `<file>.review.json` (`review-import/1`) fills run fields; a flag wins.
- **Slice 3**: findings are part of the run (`--findings FILE`, one juror per run), keyed by a stable id; the trail is the same id across the
  runs of a rubric and repo. A `fixed` finding must name a commit that is an ancestor of the run's commit. Markdown import reads front matter and
  the first pipe table into the same CSV reader.
- **Slice 4**: `reviews gap --gate advisory|enforce [--baseline FILE]` (CLI only) judges per cell; the baseline is a saved `reviews gap` answer and only
  new or lower cells fail. `reviews export csv|json|md` is CLI only and round-trips through import.

## Surface scorecard (2026-12-10) - provisional

- **A registry file, no schema change.** A surface (id, product, kind, path prefixes, rubrics) is a row of a CSV the caller keeps
  (`surface-registry/1`, read by `scorecard --registry`), not a store table: surfaces are a product decision that changes with the
  product, and the store's schema stays as ruled. A claim is placed on a surface by its cited paths, the longest prefix winning,
  so a claim needs no new field; a claim whose paths match no prefix is counted `unmapped` and its paths are listed.
- **Side by side, not into.** `scorecard` opens the store read only and reads the review files; it never writes. The reviews
  firewall of slice 1 stands: `matrix`, `parity` and `relevance` still never read a review, and a score never changes a verdict.
  The verdict counts use the surface rule of `matrix` (`effective_verdict`); a stale citation counts as `stale`.
- **The latest run of a rubric** is the one no other run supersedes, then the latest date, round and id. A surface takes only the
  items it names (`items`), else every item of the run. Confidence `inferred` with the `juror_scores` limitation, as for reviews.

## Score split (2026-12-10) - provisional

- **A ruling for the workspace.** The maintainer asked for scoring that stands without comparing, and for scoregraph to be that part
  of this code, "so future improvements apply to both". `Cargo.lock` gains three workspace packages (`comparegraph-core`,
  `comparegraph-score`, `scoregraph`) and no third-party crate; `store/schema.sql` moved to `comparegraph-core`, unchanged. The plan,
  the map and the comparison of the three ways to share the code are in `docs/dev/score-split.md`.
- **`scoregraph` is a package of this workspace, not a dependency from another repository.** One commit builds both binaries, so no
  pin can fall behind. The scoregraph repository keeps its own README and docs; its command page is generated from this binary
  (`scoregraph commands --markdown`, kept here as `docs/scoregraph-commands.md` and checked by `scripts/check-split.sh`).
- **The store stays whole in core.** Its one schema holds graph, claim and `meta` tables; scoring uses the lock, `meta` and the repo
  rows. "No comparing code" means no provider, parser, claim, family or matrix module and no tree-sitter grammar, proved by
  `cargo tree -p comparegraph-score` and `-p scoregraph`.
- **One error type.** `AppError` is in core; `NoneRefused` carries the refusal as JSON its maker serialises (the same `error.data`).
- **The engine stamp is registered.** `governance::set_engine` is called by the binary: `comparegraph` gives the reference provider's
  version as before; `scoregraph` gives `scoregraph <version>`. A library caller that registers nothing gets `comparegraph-core <version>`.
- **`scoregraph` has its own command line and a plain envelope** (`ok`, `verb`, `schema`, `data`, `evidence`, `cost`, `error`; no
  `recovery`, which is the compare catalog's). The verbs call the same functions as `comparegraph reviews ...`; sharing the clap
  definitions and the envelope type is left for a later slice (`adapters/cli.rs` is one 2,600-line file).
- **Ported from scoregraph v0**: the check language, `rule/1` with the red and green self-test, the noise band, the regression gate.
  **Not ported**: decision records (so every rubric loosening blocks; there is no approved loosening yet), `observation/1` and the
  product score with family weights, the SQLite score ledger and its anchor (the action log already chains every write), feedback
  intake with red-first `rule accept`, redaction, the input adapters. `repo add` of `scoregraph` writes the same `repo` row as `add`.
- **The gate between rounds normalises scores to the rubric's scale** (0..1), so the noise cap means the same under every rubric;
  several runs on one side are repeats, and only the base's spread is the tolerance.

## Score parity and the v0 ports (2026-12-10, 0.1.6)

- **Both binaries expose the same scoring verbs from one code path.** The maintainer: "make it best for both comparegraph and
  scoregraph". `comparegraph reviews` gains `next`, `gate`, `index`, `rules selftest|eval|draft|accept`, `decision add`,
  `decisions`, `feedback add|list` and `privacy-check`; scoregraph gains the new ones. Exit codes come from the answer
  (`improve::exit_code`), so a gate exits 10 to 13 under either binary. A parity test holds the answers equal.
- **A loosening needs a logged decision.** `decision/1` names who, why and what it binds to: a rubric loosening is bound to the head
  rubric's name and the sha256 its runs pinned; a rule loosening to its from and to versions. The gate honours a decision only
  when its digest is a `decision-add` entry of an intact action log, so a line typed into `decisions.jsonl` or edited later allows
  nothing. An allowed loosening warns (still code 13, level `warn`); the head is still judged under the base rubric, so a decision
  approves the rubric change, never a drop in the same round.
- **No personal data is written.** `reviews import` / `scoregraph score` and `feedback add` refuse an email, a phone number or a
  long digit run in free text unless `--redact`; `export` refuses runs that hold one. A hit names fields and classes, never values.
- **A rule is accepted red first.** `rules accept` takes a rule only when its self-test fails red and passes green and it fails on
  the product's facts today; a rule that passes today marks its feedback `not-reproduced` and is refused.
- **Not ported**: the input adapters and the SQLite score ledger (reasons in `docs/dev/score-split.md` §4).

## Design-copy checks and capture-only reviews (2026-12-18) - provisional
Found comparing an app with two reference sites. Every choice below is a default a caller can override.
- **A converter, not a second reader.** `ui from-design` writes ui-evidence/1 rather than teaching each ui verb a second file format; the metrics stay unmeasured (null) because a design copy has no probe counts, and a verdict invented from geometry would look like a probe result.
- **Sheet over nav.** A fixed bottom box is a sheet when it is aria-modal (and under 85% of the viewport height) or a translucent full-viewport fixed or absolute box comes before it. Without either it stays a bottom bar.
- **Phone checks** judge viewports of 767px or less: tap target short side 44px (WCAG 2.5.5), fixed chrome at most 25% of the height, no box past the right edge unless inside its own sideways scroller. The 25% is a house limit, not a standard.
- **Colour vision** compares the colours of paired labels (yes/no, buy/sell, up/down, long/short, over/under, win/lose, bull/bear, gain/loss) after Machado 2009 simulation at severity 1.0; a pair passes at contrast 3:1 (WCAG 1.4.11) or CIE76 delta E 30. Only RGB colours are read.
- **market-screen** is judged from names, not classes: price buttons are interactive boxes whose first word is an outcome word and that carry a digit. A page that words them otherwise needs `--archetype market-screen` and will fail `outcomePriceButtons`, which says what it looked for.
- **Capture-only reviews** pin a run to the sha256 of the capture files it cites instead of a commit; with no store the run files are written and nothing is pinned in a store or logged (stated in `limitation_items`).
- **`comparegraph score` is the scoregraph command line (2026-12-18, provisional).** `scoregraph` moved from a dev-dependency to a dependency of the
  `comparegraph` package (a path crate of this workspace: no new third-party crate, the lock lists the same packages), and `comparegraph score ...` /
  `comparegraph scoregraph ...` call `scoregraph::run_args` in process. One `cargo install --path crates/comparegraph` then gives both; the separate
  `scoregraph` binary stays for installs that want scoring alone, and the boundary check (the scoring side links no comparing code) is unchanged.
- **Capture pairing is by width class, and it is said (2026-12-18, provisional).** `ui structure-diff` pairs the widest capture of each class (phone up to
  767, tablet 768-1023, desktop 1024 and up) and states both viewports; `ui system` falls back to the widest desktop capture when 1440x900 is absent.

## Check runs, evidence and snapshots (2026-12-19) - provisional
Found turning an app's design, flow and engine studies into re-runnable checks (lane CG2).
- **The engine spawns a driver; it does not browse.** `checks run` starts the command the spec names (`"driver": ["node", "measure.mjs"]`, or `COMPAREGRAPH_CHECK_DRIVER`) and reads the bundle it writes (`check-measured/1`). The engine keeps its rule of no network call and no new dependency; the browser, Playwright and the page are the driver's, and a failed driver is `provider_unavailable` with its stderr.
- **Scores come from the spec, not the engine.** A measure's bands (`le|lt|ge|gt|eq` + `score`, then `else`) turn a value into a score; the spec's sha256 is the run's model. `else` catches a number or a yes/no only: a value in words stays measured. Several contexts (viewports, themes) aggregate as the worst unless the measure says `mean` or `best`.
- **Lean evidence by default.** Per cell a crop and a 2 KB `outerHTML`; per context one page shot; page HTML only with `--keep-html`; content-addressed blobs; `evidence prune --keep-rounds N` drops only page shots and page HTML of older rounds.
- **A run of a category rubric scores what it lists.** A category rubric (cg2-*, chk-*) holds the dimensions of several studies; `--only-listed` (and every check run) makes a run complete for the dimensions it names, and each study is its own series (rubric, repo, juror) in `status`, `gaps` and `diff`.
- **Snapshots are HAR files with a manifest.** The HAR keeps the bodies (needed to replay); the manifest cites request lines and body hashes only, names its parent evidence and says whether every body was captured. A diff over a missing body is `unknown`, never `same`. A HAR over 64 MiB is refused. Snapshots are not pruned by `evidence prune`.
- **Unobserved is unknown.** A fact whose value was not observed has presence `unknown-coverage`; `compare` answers `unknown` for it on either side, never `same`, `only_a` or `only_b`.
