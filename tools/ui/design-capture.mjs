#!/usr/bin/env node
// design-capture.mjs - take the design copy (ui-design/1) of one screen at one or more viewports.
//
// The DOM snapshot, with layout rectangles and computed styles, comes from the DevTools `DOMSnapshot.captureSnapshot` call: the technique of
// REA (MIT, https://github.com/morluto/reverse-engineer-anything; src/browser/CdpPageCapture.ts `capturePageDom`, which makes the same call
// with computedStyles and rectangles off because it inspects requests and scripts, not looks). The snapshot index tables (strings, parentIndex,
// layout.nodeIndex) are read the way REA's CdpCaptureDocuments.ts `captureDom` reads them. Here the rectangles and styles are turned on and only
// elements that were laid out (visible) are kept. Attribution: docs/THIRD_PARTY_NOTICES.md. Offline-first: this script opens the given URL
// only, never signs in, never reads credentials; a session that needs a login is the caller's (a shared browser via --cdp).
//
// usage: node tools/ui/design-capture.mjs --url URL --product P --screen S --out DIR [--viewport 1440x900 ...] [--seat ref] [--cdp ws://...] [--archetype A]
//        [--wait-for SELECTOR ...] [--wait-for-text TEXT] [--wait-ms N] [--wait-until networkidle|load|domcontentloaded] [--timeout 15000] [--loading-timeout 10000]
//        [--max-nodes 20000] [--executable-path CHROME] [--fail-on-warning]
//        [--fill SELECTOR=VALUE ...] [--click SELECTOR ...]  type into fields, then click in order, before the snapshot (a state such as "40 entered" or "sheet open")
//        [--ignore-loading SELECTOR ...]  an element (an XP bar, a decorative skeleton) that never counts as a loading sign
// playwright or playwright-core (PLAYWRIGHT_DIR: where it is installed). A page still showing "Loading..." after the waits, a truncated snapshot and a wait target that never appeared
// are warnings on stderr and in the file (`warnings`, `loading`); --fail-on-warning turns them into exit 3.
// writes DIR/ui/<product>/design/<screen>-<viewport>[-<seat>].json and a PNG next to it (blobs/<sha256>.png, referenced by `image`).
import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const STYLES = [
  "display", "position", "overflow-y", "z-index", "color", "background-color", "font-size", "font-weight", "font-family",
  "line-height", "border-radius", "box-shadow", "padding-top", "padding-right", "padding-bottom", "padding-left", "gap", "max-width", "pointer-events", "overflow-x", "border-top-color", "border-top-width",
];
export const MAX_NODES = 20000;
export const IGNORE_ATTR = "data-cg-ignore-loading";

/** Turn a DOMSnapshot.captureSnapshot result into the nodes of ui-design/1. Pure: tested without a browser. */
export function designNodes(snap, maxNodes = MAX_NODES) {
  const doc = snap.documents[0];
  const str = (i) => (i >= 0 ? snap.strings[i] : "");
  const nodes = doc.nodes;
  const layoutOf = new Map();
  doc.layout.nodeIndex.forEach((ni, li) => layoutOf.set(ni, li));
  const attrs = (ni) => {
    const m = {};
    const a = nodes.attributes[ni] || [];
    for (let k = 0; k + 1 < a.length; k += 2) m[str(a[k])] = str(a[k + 1]);
    return m;
  };
  const textOf = new Map();
  nodes.parentIndex.forEach((p, ni) => {
    if (nodes.nodeType[ni] === 3 && p >= 0 && !textOf.has(p)) {
      const t = str(nodes.nodeValue[ni]).replace(/\s+/g, " ").trim();
      if (t) textOf.set(p, t);
    }
  });
  const kept = new Map(); // snapshot node index -> output index
  const ignoredSnap = new Set(); // snapshot indexes under an element the caller marked with --ignore-loading
  const ignored = new Set(); // the same, as output indexes
  const out = [];
  let total = 0;
  let truncated = false;
  const nearestKept = (ni) => {
    let p = nodes.parentIndex[ni];
    while (p >= 0 && !kept.has(p)) p = nodes.parentIndex[p];
    return p >= 0 ? kept.get(p) : -1;
  };
  for (let ni = 0; ni < nodes.nodeType.length; ni++) {
    if (nodes.nodeType[ni] !== 1) continue;
    total++;
    const li = layoutOf.get(ni);
    if (li === undefined) continue;
    const b = doc.layout.bounds[li];
    const st = {};
    (doc.layout.styles[li] || []).forEach((v, k) => (st[STYLES[k]] = str(v)));
    if (st.display === "none" || b[2] <= 0 || b[3] <= 0) continue;
    if (out.length >= maxNodes) { truncated = true; continue; }
    const a = attrs(ni);
    const tag = str(nodes.nodeName[ni]).toLowerCase();
    const sr = doc.layout.scrollRects?.[li];
    const cr = doc.layout.clientRects?.[li];
    const scroll = !!sr && !!cr && /auto|scroll/.test(st["overflow-y"] || "") && sr[3] > cr[3] + 1;
    const scrollX = !!sr && !!cr && /auto|scroll/.test(st["overflow-x"] || "") && sr[2] > cr[2] + 1;
    const pad = ["top", "right", "bottom", "left"].map((s) => st[`padding-${s}`]).filter(Boolean);
    const s = {};
    for (const k of ["color", "background-color", "font-size", "font-weight", "font-family", "line-height", "border-radius", "box-shadow", "gap", "max-width"]) {
      if (st[k] && st[k] !== "normal" && st[k] !== "none") s[k] = st[k];
    }
    if (pad.some((v) => v !== "0px")) s.padding = pad.join(" ");
    if (st["border-top-width"] && st["border-top-width"] !== "0px" && st["border-top-color"]) s["border-color"] = st["border-top-color"];
    const name = (a["aria-label"] || textOf.get(ni) || "").slice(0, 40);
    const node = { i: out.length, p: nearestKept(ni), tag, box: [b[0], b[1], b[2], b[3]].map((x) => Math.round(x * 100) / 100), s };
    if (a.role) node.role = a.role;
    if (IGNORE_ATTR in a || (nodes.parentIndex[ni] >= 0 && ignoredSnap.has(nodes.parentIndex[ni]))) ignoredSnap.add(ni);
    if (a.id) node.id = a.id;
    if (a.class) node.class = a.class.replace(/\s+/g, " ").trim().slice(0, 120); // so a reference can name `.price-tag`, not only `@N`
    if (a["data-testid"]) node.testid = a["data-testid"];
    if (a["aria-label"]) node.label = a["aria-label"].slice(0, 60);
    if (a["aria-controls"]) node.controls = a["aria-controls"];
    if (a["aria-modal"] === "true" || tag === "dialog" && "open" in a) node.modal = a["aria-modal"] === "true";
    if (name) node.name = name;
    if (st.position && st.position !== "static") node.pos = st.position;
    if (scroll) node.scroll = true;
    if (scrollX) node.scrollX = true;
    if ("popover" in a) node.popover = true;
    kept.set(ni, node.i);
    if (ignoredSnap.has(ni)) ignored.add(node.i);
    out.push(node);
  }
  return { ignored, nodes: out, completeness: { nodesTotal: total, nodesKept: out.length, truncated, missed: ["closed shadow roots", "cross-origin frames", "canvas and video content", "hover-only and not-yet-opened UI"] } };
}

// ---- options, warnings and the browser, kept apart from designNodes so they test without one ----
export const LOADING_RE = /^(loading|please wait|fetching|just a moment|connecting)\b[\s.…]*$/i;
/** Why the nodes of a capture look like a loading screen (a "Loading..." label, a progress bar); [] when nothing does. */
export function loadingSignals(nodes, ignored = new Set()) {
  const out = [];
  if (mainContentPresent(nodes)) return out; // a populated page with a progress bar (an XP bar) or a decorative skeleton is not loading
  for (const n of nodes) {
    if (n.p < 0 || ignored.has(n.i)) continue;
    if (n.name && LOADING_RE.test(n.name.trim())) out.push(`${n.tag}${n.id ? "#" + n.id : ""} says "${n.name}"`);
    else if (n.role === "progressbar") out.push(`${n.tag} is a progress bar`);
    if (out.length >= 5) break;
  }
  const named = nodes.filter((n) => n.p >= 0 && n.name).length;
  if (!out.length && nodes.length > 2 && named <= 2) out.push(`only ${named} element(s) carry text: the page may not have rendered its data`);
  return out;
}
/** The main content is there: a dozen text-carrying elements, or half that many and a heading. */
export function mainContentPresent(nodes) {
  const named = nodes.filter((n) => n.p >= 0 && n.name).length;
  const heading = nodes.some((n) => n.p >= 0 && n.name && (/^h[1-6]$/.test(n.tag) || n.role === "heading"));
  return named >= 12 || (heading && named >= 6);
}
/** The explicit truncation warning with counts, or null when nothing was cut. */
export function truncationWarning(c, screen, viewport) {
  if (!c.truncated) return null;
  return `${screen} ${viewport}: truncated, ${c.nodesKept} of ${c.nodesTotal} elements kept (${c.nodesTotal - c.nodesKept} dropped); raise --max-nodes`;
}
/** playwright first, then playwright-core: either one drives the capture (core needs a browser: --executable-path, CHROME_PATH or PLAYWRIGHT_BROWSERS_PATH, or --cdp). */
export function loadPlaywright(req) {
  const tried = [];
  for (const name of ["playwright", "playwright-core"]) {
    try {
      const m = req(name);
      if (m?.chromium) return { chromium: m.chromium, name };
    } catch (e) {
      tried.push(`${name}: ${String(e.code || e.message).split("\n")[0]}`);
    }
  }
  throw new Error(`neither playwright nor playwright-core resolves from PLAYWRIGHT_DIR or the working directory (${tried.join("; ")}); npm i playwright-core and pass --executable-path or --cdp`);
}
export function parseArgs(argv) {
  const one = {};
  const many = { viewport: [], "wait-for": [], "ignore-loading": [], fill: [], click: [] };
  const flags = new Set(["fail-on-warning"]);
  for (let i = 0; i < argv.length; i++) {
    if (!argv[i].startsWith("--")) continue;
    const k = argv[i].slice(2);
    if (flags.has(k)) one[k] = true;
    else if (k in many) many[k].push(argv[++i]);
    else one[k] = argv[++i];
  }
  const num = (k, d) => (one[k] === undefined ? d : Number(one[k]));
  return {
    url: one.url, product: one.product, screen: one.screen, out: one.out, seat: one.seat || "ref", archetype: one.archetype, cdp: one.cdp,
    viewports: many.viewport.length ? many.viewport : ["1440x900", "390x844"],
    waitUntil: one["wait-until"] || "networkidle",
    ignoreLoading: many["ignore-loading"], // selectors whose elements never count as a loading sign (an XP bar, a decorative skeleton)
    fill: many.fill, // SELECTOR=VALUE, typed into the field before the snapshot (a ticket with 40 entered)
    click: many.click, // selectors clicked in order, after the fills (a sheet opened, a tab chosen)
    waitFor: many["wait-for"], // selectors that must be visible before the snapshot
    waitForText: one["wait-for-text"], // text that must be on the page before the snapshot
    waitMs: num("wait-ms", 0), // a fixed settle time after the waits
    timeoutMs: num("timeout", 15000), // for each wait-for
    loadingTimeoutMs: num("loading-timeout", 10000), // how long a loading screen is given to finish
    maxNodes: num("max-nodes", MAX_NODES),
    executablePath: one["executable-path"] || process.env.CHROME_PATH,
    failOnWarning: !!one["fail-on-warning"],
  };
}
/** Runs in the page: the loading signs a person would see. */
export function pageLoadingProbe(ignore = []) {
  const out = [];
  const re = /^(loading|please wait|fetching|just a moment|connecting)\b[\s.…]*$/i;
  const skip = (el) => ignore.some((sel) => { try { return !!el.closest?.(sel); } catch { return false; } });
  const all = [...document.querySelectorAll("body *")];
  let texty = 0;
  let heading = false;
  for (const el of all) {
    if (el.children.length > 0 || !(el.textContent || "").trim()) continue;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    texty++;
  }
  for (const el of all) if (/^h[1-6]$/i.test(el.tagName || "") || el.getAttribute?.("role") === "heading") heading = true;
  if (texty >= 12 || (heading && texty >= 6)) return out; // the main content is there: a progress bar or a skeleton is decoration
  for (const el of all) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || el.children.length > 0 || skip(el)) continue;
    if (re.test((el.textContent || "").trim())) out.push(`"${(el.textContent || "").trim()}"`);
    if (out.length >= 3) break;
  }
  for (const [sel, what] of [['[aria-busy="true"]', "aria-busy"], ['[role="progressbar"]', "a progress bar"], ['[class*="skeleton" i]', "a skeleton"], ['[class*="spinner" i]', "a spinner"]]) {
    for (const el of document.querySelectorAll(sel)) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && !skip(el)) { out.push(what); break; }
    }
  }
  return out;
}
/** Mark what --ignore-loading names so the snapshot can tell the loading check to look away from it. Runs in the page. */
export function markIgnored([sels, attr]) {
  for (const sel of sels) { try { for (const el of document.querySelectorAll(sel)) el.setAttribute(attr, ""); } catch { /* a bad selector marks nothing */ } }
}
/** Close what the capture opened and say the exit code. A --cdp browser is disconnected, never left holding the process open. */
export async function shutdown(browser, warned, failOnWarning) {
  try { await browser.close(); } catch { /* already gone */ }
  return warned && failOnWarning ? 3 : 0;
}
/** `SELECTOR=VALUE` split at the first `=` outside brackets and quotes, so `[data-testid=amount]=40` is the selector `[data-testid=amount]` and the value `40`. */
export function splitFill(spec) {
  let depth = 0;
  let quote = "";
  for (let i = 0; i < spec.length; i++) {
    const c = spec[i];
    if (quote) { if (c === quote) quote = ""; continue; }
    if (c === '"' || c === "'") quote = c;
    else if (c === "[") depth++;
    else if (c === "]") depth = Math.max(0, depth - 1);
    else if (c === "=" && depth === 0) return { selector: spec.slice(0, i), value: spec.slice(i + 1) };
  }
  throw new Error(`--fill \`${spec}\` is not SELECTOR=VALUE`);
}
/** Fill, then click, what the caller named; a target that is missing is a warning, never a silent capture of the wrong state. Returns what was done. */
export async function applyActions(page, o, warnings) {
  const done = [];
  for (const spec of o.fill) {
    const { selector, value } = splitFill(spec);
    try { await page.fill(selector, value, { timeout: o.timeoutMs }); done.push(`fill ${selector}`); }
    catch { warnings.push(`--fill \`${selector}\` found no field in ${o.timeoutMs}ms`); }
  }
  for (const sel of o.click) {
    try { await page.click(sel, { timeout: o.timeoutMs }); done.push(`click ${sel}`); }
    catch { warnings.push(`--click \`${sel}\` found nothing to click in ${o.timeoutMs}ms`); }
  }
  return done;
}
async function settle(page, o, warnings) {
  for (const sel of o.waitFor) {
    try { await page.waitForSelector(sel, { state: "visible", timeout: o.timeoutMs }); }
    catch { warnings.push(`wait-for \`${sel}\` did not appear in ${o.timeoutMs}ms`); }
  }
  if (o.waitForText) {
    try { await page.waitForFunction((t) => document.body && document.body.innerText.includes(t), o.waitForText, { timeout: o.timeoutMs }); }
    catch { warnings.push(`wait-for-text "${o.waitForText}" did not appear in ${o.timeoutMs}ms`); }
  }
  if (o.waitMs > 0) await page.waitForTimeout(o.waitMs);
  // a "still loading" screen is given loadingTimeoutMs to finish; what remains is a warning, never a silent capture of it
  const t0 = Date.now();
  let now = await page.evaluate(pageLoadingProbe, o.ignoreLoading);
  while (now.length && Date.now() - t0 < o.loadingTimeoutMs) {
    await page.waitForTimeout(250);
    now = await page.evaluate(pageLoadingProbe, o.ignoreLoading);
  }
  return now;
}
async function main() {
  const o = parseArgs(process.argv.slice(2));
  for (const k of ["url", "product", "screen", "out"]) if (!o[k]) { console.error(`missing --${k}`); process.exit(2); }
  const require = createRequire(join(process.env.PLAYWRIGHT_DIR || process.cwd(), "noop.js")); // PLAYWRIGHT_DIR: a directory whose node_modules holds playwright or playwright-core
  const { chromium, name } = loadPlaywright(require);
  let browser;
  try {
    browser = o.cdp ? await chromium.connectOverCDP(o.cdp) : await chromium.launch({ headless: true, ...(o.executablePath ? { executablePath: o.executablePath } : {}) });
  } catch (e) {
    console.error(`${name} could not start a browser: ${String(e.message).split("\n")[0]}\n  pass --executable-path /path/to/chrome (or CHROME_PATH), install one with \`npx playwright install chromium\`, or attach with --cdp ws://...`);
    process.exit(1);
  }
  const dir = join(o.out, "ui", o.product, "design");
  mkdirSync(dir, { recursive: true });
  mkdirSync(join(o.out, "ui", "blobs"), { recursive: true });
  let warned = false;
  for (const vp of o.viewports) {
    const [w, h] = vp.split("x").map(Number);
    const ctx = o.cdp ? browser.contexts()[0] : await browser.newContext({ viewport: { width: w, height: h } });
    const page = await ctx.newPage();
    if (o.cdp) await page.setViewportSize({ width: w, height: h });
    await page.goto(o.url, { waitUntil: o.waitUntil });
    const warnings = [];
    let pageSigns = await settle(page, o, warnings);
    const actions = await applyActions(page, o, warnings);
    if (actions.length) pageSigns = await settle(page, o, warnings);
    if (o.ignoreLoading.length) await page.evaluate(markIgnored, [o.ignoreLoading, IGNORE_ATTR]);
    const session = await ctx.newCDPSession(page);
    await session.send("DOMSnapshot.enable");
    const snap = await session.send("DOMSnapshot.captureSnapshot", { computedStyles: STYLES, includeDOMRects: true, includePaintOrder: false });
    const { nodes, completeness, ignored } = designNodes(snap, o.maxNodes);
    const signs = [...pageSigns.map((s) => `the page shows ${s}`), ...loadingSignals(nodes, ignored)];
    const loading = signs.length > 0;
    if (loading) warnings.push(`still loading after ${o.loadingTimeoutMs}ms or empty: ${[...new Set(signs)].join("; ")}; give --wait-for SELECTOR or --wait-for-text TEXT`);
    const tw = truncationWarning(completeness, o.screen, vp);
    if (tw) warnings.push(tw);
    const png = await page.screenshot({ type: "png" });
    const sha = createHash("sha256").update(png).digest("hex");
    writeFileSync(join(o.out, "ui", "blobs", `${sha}.png`), png);
    const doc = { schema: "ui-design/1", product: o.product, screen: o.screen, viewport: vp, width: w, height: h, seat: o.seat, image: { file: `blobs/${sha}.png`, sha256: sha }, completeness, nodes };
    if (o.archetype) doc.archetype = o.archetype;
    if (actions.length) doc.actions = actions;
    if (warnings.length) doc.warnings = warnings;
    if (loading) doc.loading = true;
    writeFileSync(join(dir, `${o.screen}-${vp}-${o.seat}.json`), JSON.stringify(doc));
    console.log(`${o.screen} ${vp}: ${nodes.length} of ${completeness.nodesTotal} elements${loading ? " (STILL LOADING)" : ""}${completeness.truncated ? " (TRUNCATED)" : ""}`);
    for (const m of warnings) console.error(`WARNING ${o.screen} ${vp}: ${m}`);
    warned ||= warnings.length > 0;
    await page.close();
    if (!o.cdp) await ctx.close();
  }
  process.exit(await shutdown(browser, warned, o.failOnWarning));
}
/** True when this file is the script node was started with, however it is named or linked (a renamed copy still runs). */
export function isMain(metaUrl, argv1) {
  if (!argv1) return false;
  try { return metaUrl === pathToFileURL(realpathSync(resolve(argv1))).href; } catch { return metaUrl === pathToFileURL(resolve(argv1)).href; }
}
if (isMain(import.meta.url, process.argv[1])) main().catch((e) => { console.error(e.message); process.exit(1); });
