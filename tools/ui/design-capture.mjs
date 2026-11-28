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
// writes DIR/ui/<product>/design/<screen>-<viewport>[-<seat>].json and a PNG next to it (blobs/<sha256>.png, referenced by `image`).
import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const STYLES = [
  "display", "position", "overflow-y", "z-index", "color", "background-color", "font-size", "font-weight", "font-family",
  "line-height", "border-radius", "box-shadow", "padding-top", "padding-right", "padding-bottom", "padding-left", "gap", "max-width", "pointer-events",
];
export const MAX_NODES = 20000;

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
    const pad = ["top", "right", "bottom", "left"].map((s) => st[`padding-${s}`]).filter(Boolean);
    const s = {};
    for (const k of ["color", "background-color", "font-size", "font-weight", "font-family", "line-height", "border-radius", "box-shadow", "gap", "max-width"]) {
      if (st[k] && st[k] !== "normal" && st[k] !== "none") s[k] = st[k];
    }
    if (pad.some((v) => v !== "0px")) s.padding = pad.join(" ");
    const name = (a["aria-label"] || textOf.get(ni) || "").slice(0, 40);
    const node = { i: out.length, p: nearestKept(ni), tag, box: [b[0], b[1], b[2], b[3]].map((x) => Math.round(x * 100) / 100), s };
    if (a.role) node.role = a.role;
    if (a.id) node.id = a.id;
    if (a["aria-controls"]) node.controls = a["aria-controls"];
    if (a["aria-modal"] === "true" || tag === "dialog" && "open" in a) node.modal = a["aria-modal"] === "true";
    if (name) node.name = name;
    if (st.position && st.position !== "static") node.pos = st.position;
    if (scroll) node.scroll = true;
    if ("popover" in a) node.popover = true;
    kept.set(ni, node.i);
    out.push(node);
  }
  return { nodes: out, completeness: { nodesTotal: total, nodesKept: out.length, truncated, missed: ["closed shadow roots", "cross-origin frames", "canvas and video content", "hover-only and not-yet-opened UI"] } };
}

function arg(name, all = false) {
  const v = [];
  for (let i = 2; i < process.argv.length; i++) if (process.argv[i] === `--${name}`) v.push(process.argv[++i]);
  return all ? v : v[0];
}

async function main() {
  const need = (n) => arg(n) ?? (() => { console.error(`missing --${n}`); process.exit(2); })();
  const [url, product, screen, outDir] = [need("url"), need("product"), need("screen"), need("out")];
  const seat = arg("seat") || "ref";
  const viewports = arg("viewport", true);
  if (!viewports.length) viewports.push("1440x900", "390x844");
  const require = createRequire(join(process.env.PLAYWRIGHT_DIR || process.cwd(), "noop.js")); // PLAYWRIGHT_DIR: a directory whose node_modules holds playwright
  const { chromium } = require("playwright");
  const cdp = arg("cdp");
  const browser = cdp ? await chromium.connectOverCDP(cdp) : await chromium.launch({ headless: true });
  const dir = join(outDir, "ui", product, "design");
  mkdirSync(dir, { recursive: true });
  mkdirSync(join(outDir, "ui", "blobs"), { recursive: true });
  for (const vp of viewports) {
    const [w, h] = vp.split("x").map(Number);
    const ctx = cdp ? browser.contexts()[0] : await browser.newContext({ viewport: { width: w, height: h } });
    const page = cdp ? await ctx.newPage() : await ctx.newPage();
    if (cdp) await page.setViewportSize({ width: w, height: h });
    await page.goto(url, { waitUntil: "networkidle" });
    const session = await ctx.newCDPSession(page);
    await session.send("DOMSnapshot.enable");
    const snap = await session.send("DOMSnapshot.captureSnapshot", { computedStyles: STYLES, includeDOMRects: true, includePaintOrder: false });
    const { nodes, completeness } = designNodes(snap);
    const png = await page.screenshot({ type: "png" });
    const sha = createHash("sha256").update(png).digest("hex");
    writeFileSync(join(outDir, "ui", "blobs", `${sha}.png`), png);
    const doc = { schema: "ui-design/1", product, screen, viewport: vp, width: w, height: h, seat, image: { file: `blobs/${sha}.png`, sha256: sha }, completeness, nodes };
    if (arg("archetype")) doc.archetype = arg("archetype");
    writeFileSync(join(dir, `${screen}-${vp}-${seat}.json`), JSON.stringify(doc));
    console.log(`${screen} ${vp}: ${nodes.length} of ${completeness.nodesTotal} elements`);
    await page.close();
    if (!cdp) await ctx.close();
  }
  if (!cdp) await browser.close();
}
if (import.meta.url === `file://${process.argv[1].replace(/\\/g, "/")}` || process.argv[1]?.endsWith("design-capture.mjs")) main().catch((e) => { console.error(e.message); process.exit(1); });
