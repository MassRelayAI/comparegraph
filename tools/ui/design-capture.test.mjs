// node --test tools/ui/design-capture.test.mjs  (no browser: the snapshot is built by hand)
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { designNodes, loadingSignals, truncationWarning, loadPlaywright, parseArgs, pageLoadingProbe, markIgnored, shutdown, splitFill, applyActions, isMain, mainContentPresent, IGNORE_ATTR, MAX_NODES } from "./design-capture.mjs";

/** a DOMSnapshot.captureSnapshot result: [{tag, parent, text?, attrs?, box, styles?, scroll?}] */
function snapshot(elements) {
  const strings = [];
  const s = (v) => { let i = strings.indexOf(v); if (i < 0) { strings.push(v); i = strings.length - 1; } return i; };
  const names = ["display", "position", "overflow-y", "z-index", "color", "background-color", "font-size", "font-weight", "font-family", "line-height", "border-radius", "box-shadow", "padding-top", "padding-right", "padding-bottom", "padding-left", "gap", "max-width", "pointer-events", "overflow-x", "border-top-color", "border-top-width"];
  const nodes = { parentIndex: [], nodeType: [], nodeName: [], nodeValue: [], attributes: [] };
  const layout = { nodeIndex: [], bounds: [], styles: [], scrollRects: [], clientRects: [] };
  const push = (type, name, parent, value, attrs) => {
    nodes.nodeType.push(type); nodes.nodeName.push(s(name)); nodes.parentIndex.push(parent); nodes.nodeValue.push(s(value || ""));
    nodes.attributes.push((attrs || []).flatMap(([k, v]) => [s(k), s(v)]));
    return nodes.nodeType.length - 1;
  };
  elements.forEach((e, k) => {
    const ni = push(1, e.tag.toUpperCase(), e.parent, "", e.attrs);
    if (e.text) push(3, "#text", ni, e.text);
    layout.nodeIndex.push(ni); layout.bounds.push(e.box);
    layout.styles.push(names.map((n) => s((e.styles || {})[n] ?? (n === "display" ? "block" : ""))));
    layout.scrollRects.push(e.scroll || [0, 0, e.box[2], e.box[3]]);
    layout.clientRects.push([0, 0, e.box[2], e.box[3]]);
  });
  return { strings, documents: [{ nodes, layout }] };
}

test("a sideways scroller is marked scrollX and a plain box is not", () => {
  const { nodes } = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    { tag: "div", parent: 0, box: [0, 0, 390, 60], styles: { "overflow-x": "auto" }, scroll: [0, 0, 900, 60] },
    { tag: "div", parent: 0, box: [0, 100, 390, 60] },
  ]));
  assert.equal(nodes[1].scrollX, true);
  assert.equal(nodes[2].scrollX, undefined);
});

test("truncation is counted and worded with both numbers", () => {
  const { nodes, completeness } = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    ...Array.from({ length: 5 }, () => ({ tag: "p", parent: 0, box: [0, 0, 100, 20] })),
  ]), 3);
  assert.equal(nodes.length, 3);
  assert.equal(completeness.truncated, true);
  const w = truncationWarning(completeness, "home", "390x844");
  assert.match(w, /3 of 6 elements kept \(3 dropped\)/);
  assert.equal(truncationWarning({ truncated: false, nodesKept: 6, nodesTotal: 6 }, "home", "390x844"), null);
  assert.equal(MAX_NODES, 20000);
});

test("loading screens are detected from the nodes, and a finished page is not", () => {
  const loading = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    { tag: "div", parent: 0, box: [0, 400, 390, 30], text: "Loading…" },
  ])).nodes;
  assert.match(loadingSignals(loading)[0], /says "Loading…"/);
  const done = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    ...["Markets", "Politics", "Sports"].map((t, k) => ({ tag: "a", parent: 0, box: [0, 40 * k, 390, 40], text: t })),
  ])).nodes;
  assert.deepEqual(loadingSignals(done), []);
  const empty = [{ p: -1, tag: "html" }, { p: 0, tag: "body" }, { p: 1, tag: "div" }];
  assert.match(loadingSignals(empty)[0], /only 0 element/);
});

test("playwright-core is used when playwright is not installed, and both names are in the error when neither is", () => {
  const core = (name) => { if (name === "playwright-core") return { chromium: {} }; const e = new Error("nope"); e.code = "MODULE_NOT_FOUND"; throw e; };
  assert.equal(loadPlaywright(core).name, "playwright-core");
  const full = (name) => ({ chromium: {} });
  assert.equal(loadPlaywright(full).name, "playwright");
  const none = () => { const e = new Error("nope"); e.code = "MODULE_NOT_FOUND"; throw e; };
  assert.throws(() => loadPlaywright(none), /playwright: MODULE_NOT_FOUND; playwright-core: MODULE_NOT_FOUND/);
});

test("the wait options parse and default", () => {
  const d = parseArgs(["--url", "http://x", "--product", "p", "--screen", "s", "--out", "o"]);
  assert.deepEqual(d.viewports, ["1440x900", "390x844"]);
  assert.equal(d.waitUntil, "networkidle");
  assert.deepEqual(d.waitFor, []);
  assert.equal(d.loadingTimeoutMs, 10000);
  assert.equal(d.failOnWarning, false);
  const a = parseArgs(["--wait-for", "#feed", "--wait-for", ".row", "--wait-for-text", "Yes", "--wait-ms", "500", "--max-nodes", "50", "--executable-path", "/usr/bin/chrome", "--fail-on-warning", "--viewport", "390x844"]);
  assert.deepEqual(a.waitFor, ["#feed", ".row"]);
  assert.equal(a.waitForText, "Yes");
  assert.equal(a.waitMs, 500);
  assert.equal(a.maxNodes, 50);
  assert.equal(a.executablePath, "/usr/bin/chrome");
  assert.equal(a.failOnWarning, true);
  assert.deepEqual(a.viewports, ["390x844"]);
});

test("the in-page probe finds a loading label, a spinner and a progress bar in a fake DOM", () => {
  const el = (text, cls, attrs = {}) => ({ textContent: text, children: [], getBoundingClientRect: () => ({ width: 10, height: 10 }), cls, attrs });
  const page = [el("Loading...", ""), el("", "spinner")];
  const prev = globalThis.document;
  globalThis.document = { querySelectorAll: (sel) => (sel === "body *" ? page : sel.includes("spinner") ? [page[1]] : []) };
  try {
    const got = pageLoadingProbe();
    assert.ok(got.includes('"Loading..."') && got.includes("a spinner"), JSON.stringify(got));
  } finally { globalThis.document = prev; }
});
const populated = (extra) => [
  { tag: "html", parent: -1, box: [0, 0, 1280, 800] },
  { tag: "h1", parent: 0, box: [0, 0, 300, 30], text: "Today" },
  ...Array.from({ length: 12 }, (_, k) => ({ tag: "p", parent: 0, box: [0, 40 + 20 * k, 300, 20], text: `Row ${k}` })),
  ...extra,
];
test("a populated page with a real progress bar is not loading, and a bare one is", () => {
  const xp = { tag: "div", parent: 0, box: [0, 700, 200, 8], attrs: [["role", "progressbar"]] };
  const full = designNodes(snapshot(populated([xp]))).nodes;
  assert.equal(mainContentPresent(full), true);
  assert.deepEqual(loadingSignals(full), []);
  const bare = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    { tag: "div", parent: 0, box: [0, 0, 200, 8], attrs: [["role", "progressbar"]] },
  ])).nodes;
  assert.match(loadingSignals(bare).join(), /progress bar/);
});
test("--ignore-loading parses, repeats, and its elements and their children never count", () => {
  const a = parseArgs(["--ignore-loading", ".xp", "--ignore-loading", "[data-skel]"]);
  assert.deepEqual(a.ignoreLoading, [".xp", "[data-skel]"]);
  assert.deepEqual(parseArgs([]).ignoreLoading, []);
  const r = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    { tag: "div", parent: 0, box: [0, 0, 200, 8], attrs: [[IGNORE_ATTR, ""]] },
    { tag: "div", parent: 1, box: [0, 0, 100, 8], attrs: [["role", "progressbar"]], text: "Loading..." },
  ]));
  assert.ok(r.ignored.has(1) && r.ignored.has(2));
  const got = loadingSignals(r.nodes, r.ignored).join();
  assert.ok(!got.includes("progress bar") && !got.includes("Loading"), got);
});
test("the in-page probe skips ignored elements and a populated page", () => {
  const mk = (text, attrs = {}, ign = false) => ({ textContent: text, tagName: "DIV", children: [], closest: () => (ign ? {} : null), getAttribute: (k) => attrs[k], getBoundingClientRect: () => ({ width: 10, height: 10 }) });
  const prev = globalThis.document;
  const doc = (els) => ({ querySelectorAll: (sel) => (sel === "body *" ? els : sel === '[role="progressbar"]' ? els.filter((e) => e.getAttribute("role") === "progressbar") : []) });
  try {
    globalThis.document = doc([mk("", { role: "progressbar" }, true)]);
    assert.deepEqual(pageLoadingProbe([".xp"]), []);
    globalThis.document = doc([mk("", { role: "progressbar" }, false)]);
    assert.deepEqual(pageLoadingProbe([".xp"]), ["a progress bar"]);
    globalThis.document = doc([...Array.from({ length: 12 }, (_, k) => mk(`Row ${k}`)), mk("", { role: "progressbar" })]);
    assert.deepEqual(pageLoadingProbe([]), []);
  } finally { globalThis.document = prev; }
});
test("markIgnored sets the attribute on every match and survives a bad selector", () => {
  const set = [];
  const el = { setAttribute: (k, v) => set.push([k, v]) };
  const prev = globalThis.document;
  globalThis.document = { querySelectorAll: (sel) => { if (sel === "??") throw new Error("bad"); return [el, el]; } };
  try { markIgnored([["??", ".xp"], IGNORE_ATTR]); } finally { globalThis.document = prev; }
  assert.equal(set.length, 2);
});
test("shutdown closes the browser (a --cdp one too) and says the exit code, so the process ends", async () => {
  let closed = 0;
  const b = { close: async () => { closed++; } };
  assert.equal(await shutdown(b, false, true), 0);
  assert.equal(await shutdown(b, true, true), 3);
  assert.equal(await shutdown(b, true, false), 0);
  assert.equal(closed, 3);
  assert.equal(await shutdown({ close: async () => { throw new Error("gone"); } }, false, false), 0);
});
test("a border colour on a bordered box is kept, none on an unbordered one", () => {
  const { nodes } = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 390, 844] },
    { tag: "button", parent: 0, box: [0, 0, 100, 40], styles: { "border-top-width": "1px", "border-top-color": "rgb(0, 128, 0)" } },
    { tag: "button", parent: 0, box: [0, 50, 100, 40], styles: { "border-top-width": "0px", "border-top-color": "rgb(0, 0, 0)" } },
  ]));
  assert.equal(nodes[1].s["border-color"], "rgb(0, 128, 0)");
  assert.equal(nodes[2].s["border-color"], undefined);
});

test("a node carries class, test id, id, role and a truncated aria-label so a reference can name it", () => {
  const long = "x".repeat(100);
  const { nodes } = designNodes(snapshot([
    { tag: "html", parent: -1, box: [0, 0, 400, 300] },
    { tag: "button", parent: 0, box: [0, 0, 100, 40], text: "Buy Yes", attrs: [["class", "btn   btn-yes"], ["data-testid", "buy-yes"], ["id", "b1"], ["role", "tab"], ["aria-label", long]] },
  ]));
  const b = nodes[1];
  assert.equal(b.class, "btn btn-yes");
  assert.equal(b.testid, "buy-yes");
  assert.equal(b.id, "b1");
  assert.equal(b.role, "tab");
  assert.equal(b.label.length, 60);
  assert.equal(nodes[0].testid, undefined);
});

test("--fill splits at the first = outside brackets and --fill/--click repeat in order", () => {
  assert.deepEqual(splitFill("#amount=40"), { selector: "#amount", value: "40" });
  assert.deepEqual(splitFill("[data-testid=amount]=4=0"), { selector: "[data-testid=amount]", value: "4=0" });
  assert.deepEqual(splitFill('[aria-label="a=b"]=x'), { selector: '[aria-label="a=b"]', value: "x" });
  assert.throws(() => splitFill("#amount"), /not SELECTOR=VALUE/);
  const o = parseArgs(["--fill", "#a=1", "--fill", "#b=2", "--click", "#x", "--click", "#y"]);
  assert.deepEqual(o.fill, ["#a=1", "#b=2"]);
  assert.deepEqual(o.click, ["#x", "#y"]);
  assert.deepEqual(parseArgs([]).fill, []);
});

test("applyActions fills before it clicks, in the order given, and a missing target is a warning", async () => {
  const log = [];
  const page = {
    fill: async (s, v) => { if (s === "#gone") throw new Error("no"); log.push(`fill ${s}=${v}`); },
    click: async (s) => { if (s === "#nope") throw new Error("no"); log.push(`click ${s}`); },
  };
  const warnings = [];
  const done = await applyActions(page, { fill: ["#a=40", "#gone=1"], click: ["#sheet", "#nope", "#tab"], timeoutMs: 5 }, warnings);
  assert.deepEqual(log, ["fill #a=40", "click #sheet", "click #tab"]);
  assert.deepEqual(done, ["fill #a", "click #sheet", "click #tab"]);
  assert.equal(warnings.length, 2);
  assert.match(warnings[0], /--fill `#gone`/);
  assert.match(warnings[1], /--click `#nope`/);
});

test("a renamed copy of the script still runs main: it says what is missing", () => {
  const dir = mkdtempSync(join(tmpdir(), "dc-"));
  try {
    const copy = join(dir, "renamed-capture.mjs");
    copyFileSync(fileURLToPath(new URL("./design-capture.mjs", import.meta.url)), copy);
    const r = spawnSync(process.execPath, [copy], { encoding: "utf8" });
    assert.equal(r.status, 2, r.stderr);
    assert.match(r.stderr, /missing --url/);
    // imported (as this test does) it prints nothing and exits nothing
    assert.equal(isMain(import.meta.url, "/some/other/runner.mjs"), false);
    assert.equal(isMain(import.meta.url, undefined), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
