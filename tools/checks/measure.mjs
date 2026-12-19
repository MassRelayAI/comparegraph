#!/usr/bin/env node
// measure.mjs - the check-run driver (CG2): measures the subjects of a check-spec/1 in a headless browser and writes a
// check-measured/1 bundle (OUT/measured.json and OUT/files/*) for `comparegraph checks record` (or `checks run`, which spawns this).
//
// Lean evidence (decided 2026-12-19): per measured value a one-line description, the value as JSON, a cropped PNG of the element(s)
// measured and the element's outerHTML (trimmed to 2 KB), each with its ISO time; per subject/page/viewport/theme one page shot for
// context; the raw page HTML only with --keep-html. Facts (nav, tokens, layout, cards, flows) come with the evidence they stand on.
//
// The page model follows REA (Reverse Engineer Anything, MIT, morluto/rea, a016743): the page is observed, never changed (no
// script injected beyond the read-only probes below, nothing clicked outside a declared flow); what a probe could not see is
// reported as `error` / `limitations`, never as a zero. Landmarks come from tag names and ARIA roles (header, nav, main, aside,
// footer) as REA's DOM and accessibility captures name them (src/browser/CdpPageCapture.ts). Attribution: docs/THIRD_PARTY_NOTICES.md.
//
// Limits: public pages and our own local app only; no login except a flow's declared quick-login step on our own app; a temporary
// browser profile owned by Playwright and removed on close; never the ports 4025 4026 5173 5174 5183 5273 5274 4390 5390.
//
// usage: node measure.mjs --spec SPEC.json --out DIR [--keep-html] [--only ITEM ...]
//        PLAYWRIGHT_DIR: a folder whose node_modules holds playwright or playwright-core (default: the spec's browser.playwright_dir)
//        CHROME_PATH / the spec's browser.executable: the browser (default: Playwright's own)
import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, extname, isAbsolute, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const VERSION = "1";
const BANNED_PORTS = new Set(["4025", "4026", "5173", "5174", "5183", "5273", "5274", "4390", "5390"]);

export function parseArgs(argv) {
  const o = { keepHtml: false, only: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--spec") o.spec = argv[++i];
    else if (a === "--out") o.out = argv[++i];
    else if (a === "--keep-html") o.keepHtml = true;
    else if (a === "--only") o.only.push(argv[++i]);
    else if (a === "--evidence-dir") o.evidenceDir = argv[++i];
  }
  return o;
}

export const isoNow = () => {
  const d = new Date();
  const off = -d.getTimezoneOffset();
  const p = (n) => String(Math.floor(Math.abs(n))).padStart(2, "0");
  const local = new Date(d.getTime() + off * 60000).toISOString().slice(0, 19);
  return `${local}${off >= 0 ? "+" : "-"}${p(off / 60)}:${p(off % 60)}`;
};

/** Refuse a URL on a reserved review port. */
export function portAllowed(url) {
  try {
    const u = new URL(url);
    return !BANNED_PORTS.has(u.port);
  } catch {
    return false;
  }
}

/** The union of up to 12 rectangles (page coordinates), padded, clipped to the page; null when none. */
export function unionRect(rects, page = { width: 1e6, height: 1e6 }, pad = 4) {
  const rs = (rects || []).filter((r) => r && r.width > 0 && r.height > 0).slice(0, 12);
  if (!rs.length) return null;
  const x0 = Math.max(0, Math.min(...rs.map((r) => r.x)) - pad), y0 = Math.max(0, Math.min(...rs.map((r) => r.y)) - pad);
  const x1 = Math.min(page.width, Math.max(...rs.map((r) => r.x + r.width)) + pad), y1 = Math.min(page.height, Math.max(...rs.map((r) => r.y + r.height)) + pad);
  if (x1 <= x0 || y1 <= y0) return null;
  return { x: Math.round(x0), y: Math.round(y0), width: Math.round(Math.min(x1 - x0, 2000)), height: Math.round(Math.min(y1 - y0, 2400)) };
}

/** A stored reference value: `stored.file` (JSON) at `stored.contexts["page@viewport"]`, then the measure's `stored` path (a.b.c). */
export function storedValue(subject, page, viewport, path, base, measureId) {
  const st = subject.stored || {};
  // a value transcribed from a study, with the line it came from: stored.values[measure]["page@viewport"] = {value, citation}
  const tv = ((st.values || {})[measureId] || {})[`${page}@${viewport}`];
  if (tv !== undefined) return { value: tv.value, citation: tv.citation, key: "study" };
  if (!st.file || !path) return { error: "no stored value for this measure" };
  const key = (st.contexts || {})[`${page}@${viewport}`];
  if (!key) return { error: `no stored context for ${page}@${viewport}` };
  const file = isAbsolute(st.file) ? st.file : resolve(base, st.file);
  const doc = JSON.parse(readFileSync(file, "utf8"));
  let v = doc[key];
  for (const k of String(path).split(".")) v = v == null ? undefined : v[k];
  if (v === undefined) return { error: `${key}.${path} is not in ${file}` };
  return { value: v, citation: `file:${file.replace(/\\/g, "/")}`, key };
}

// ---------------------------------------------------------------- in-page probes (read only)

/** Runs in the page: one probe, by name, with its params. Returns {value, detail, rects, html, selector, error}. */
export function pageProbe([name, p]) {
  const vis = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && +s.opacity !== 0; };
  const rectOf = (e) => { const r = e.getBoundingClientRect(); return { x: r.left + scrollX, y: r.top + scrollY, width: r.width, height: r.height }; };
  const ownText = (e) => [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
  const all = () => [...document.querySelectorAll("body *")].filter(vis);
  const within = (e) => !p.maxY || e.getBoundingClientRect().top + scrollY < p.maxY;
  const html = (e) => (e ? e.outerHTML.replace(/\s+/g, " ").slice(0, 2000) : null);
  const parse = (c) => { const m = c.match(/rgba?\(([^)]+)\)/); if (!m) return null; const v = m[1].split(/[ ,/]+/).filter(Boolean).map(Number); return { r: v[0], g: v[1], b: v[2], a: v[3] ?? 1 }; };
  const lum = ({ r, g, b }) => { const f = (c) => { c /= 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
  const bgOf = (e) => { for (let n = e; n; n = n.parentElement) { const c = parse(getComputedStyle(n).backgroundColor); if (c && c.a > 0.5) return c; } return { r: 255, g: 255, b: 255, a: 1 }; };
  const sel = p.selector;
  const first = sel ? [...document.querySelectorAll(sel)].find(vis) : null;
  switch (name) {
    case "font_sizes": {
      const m = {}, ex = {};
      for (const e of all().filter((e) => ownText(e) && within(e))) { const f = getComputedStyle(e).fontSize; m[f] = (m[f] || 0) + 1; ex[f] ||= e; }
      const sizes = Object.keys(m).sort((a, b) => parseFloat(a) - parseFloat(b));
      return { value: sizes.length, detail: sizes.map((s) => `${s}:${m[s]}`), rects: sizes.map((s) => rectOf(ex[s])), html: html(ex[sizes[sizes.length - 1]]), selector: "body * (own text)" };
    }
    case "distinct_colours": {
      const t = new Set(), b = new Set();
      for (const e of all().filter(within)) { const s = getComputedStyle(e); if (ownText(e)) t.add(s.color); if (parse(s.backgroundColor)?.a > 0) b.add(s.backgroundColor); }
      return { value: new Set([...t, ...b]).size, detail: { text: t.size, fills: b.size }, selector: "body *" };
    }
    case "grid4": {
      let on = 0, n = 0; const off = {};
      for (const e of all().filter(within)) { const s = getComputedStyle(e); for (const k of ["paddingTop", "paddingLeft", "marginTop", "gap"]) { const v = parseFloat(s[k]); if (v > 0) { n++; if (v % 4 === 0) on++; else off[v] = (off[v] || 0) + 1; } } }
      return { value: +(on / Math.max(1, n)).toFixed(2), detail: { values: n, off_grid: Object.entries(off).sort((a, b) => b[1] - a[1]).slice(0, 8) }, selector: "padding/margin/gap" };
    }
    case "radii": case "shadows": {
      const k = name === "radii" ? "borderRadius" : "boxShadow", none = name === "radii" ? "0px" : "none", m = {}, ex = {};
      for (const e of all().filter(within)) { const v = getComputedStyle(e)[k]; if (v && v !== none) { m[v] = (m[v] || 0) + 1; ex[v] ||= e; } }
      const ks = Object.keys(m);
      return { value: ks.length, detail: Object.entries(m).sort((a, b) => b[1] - a[1]).slice(0, 12).map(([a, b]) => `${a.slice(0, 60)}:${b}`), rects: ks.slice(0, 8).map((v) => rectOf(ex[v])), selector: k };
    }
    case "first_px": {
      if (!first) return { error: `nothing matches ${sel}` };
      return { value: Math.round(first.getBoundingClientRect().top + scrollY), rects: [rectOf(first)], html: html(first), selector: sel };
    }
    case "band_count": {
      if (!first) return { error: `nothing matches ${sel}` };
      const top = first.getBoundingClientRect().top + scrollY;
      const bands = [...document.querySelectorAll(p.band || "main > *, main > * > section")].filter(vis).filter((e) => { const r = rectOf(e); return r.y + r.height <= top + 1 && r.height >= (p.minHeight || 24) && !e.contains(first); });
      return { value: bands.length, detail: bands.map((e) => (e.getAttribute("data-testid") || e.className || e.tagName).toString().slice(0, 60)), rects: bands.map(rectOf), html: html(bands[0]), selector: p.band || "main > *" };
    }
    case "in_view": {
      if (!first) return { value: false, detail: `nothing matches ${sel}` };
      const r = first.getBoundingClientRect();
      return { value: p.partial ? r.top >= 0 && r.top < innerHeight : r.top >= 0 && r.bottom <= innerHeight, detail: { top: Math.round(r.top), bottom: Math.round(r.bottom), viewport: innerHeight }, rects: [rectOf(first)], html: html(first), selector: sel };
    }
    case "count": {
      const es = sel ? [...document.querySelectorAll(sel)].filter(vis).filter(within) : [];
      return { value: es.length, rects: es.slice(0, 12).map(rectOf), html: html(es[0]), selector: sel };
    }
    case "targets24": {
      const es = [...document.querySelectorAll(sel || "a,button,[role=button],input,select,[role=tab]")].filter(vis).filter(within).filter((e) => { const r = e.getBoundingClientRect(); return r.height < 24 || r.width < 24; });
      return { value: es.length, detail: es.slice(0, 12).map((e) => `${(e.innerText || e.getAttribute("aria-label") || e.tagName).trim().slice(0, 30)} ${Math.round(e.getBoundingClientRect().width)}x${Math.round(e.getBoundingClientRect().height)}`), rects: es.map(rectOf), html: html(es[0]), selector: sel || "controls" };
    }
    case "contrast_fail": {
      const bad = [];
      let min = 99, n = 0;
      for (const e of all().filter((e) => ownText(e) && within(e))) {
        const s = getComputedStyle(e), c = parse(s.color); if (!c) continue;
        const r = ratio(c, bgOf(e)), large = parseFloat(s.fontSize) >= 24 || (parseFloat(s.fontSize) >= 18.66 && +s.fontWeight >= 700);
        n++; min = Math.min(min, r);
        if (r < (large ? 3 : 4.5)) bad.push(e);
      }
      return { value: bad.length, detail: { texts: n, min_ratio: +min.toFixed(2), failing: bad.slice(0, 8).map((e) => `${e.innerText.trim().slice(0, 30)} ${ratio(parse(getComputedStyle(e).color), bgOf(e)).toFixed(2)}`) }, rects: bad.map(rectOf), html: html(bad[0]), selector: "text vs effective background (WCAG 2 AA)" };
    }
    case "button_contrast": {
      if (!first) return { error: `nothing matches ${sel}` };
      const s = getComputedStyle(first);
      return { value: +ratio(parse(s.color), bgOf(first)).toFixed(2), detail: { color: s.color, background: bgOf(first) }, rects: [rectOf(first)], html: html(first), selector: sel };
    }
    case "bg_saturation": {
      const c = bgOf(document.querySelector(sel || "main") || document.body), mx = Math.max(c.r, c.g, c.b) / 255, mn = Math.min(c.r, c.g, c.b) / 255;
      return { value: +(mx - mn).toFixed(3), detail: `rgb(${c.r}, ${c.g}, ${c.b}) (chroma, max - min of the channels on 0..1)`, selector: sel || "main" };
    }
    case "image_slots": {
      const es = [...document.querySelectorAll(sel || "img, svg[role=img]")].filter(vis).filter(within);
      const m = {}; for (const e of es) { const r = e.getBoundingClientRect(); const k = `${Math.round(r.width)}x${Math.round(r.height)}`; m[k] = (m[k] || 0) + 1; }
      return { value: Object.keys(m).length, detail: Object.entries(m).sort((a, b) => b[1] - a[1]).slice(0, 10).map(([a, b]) => `${a}:${b}`), rects: es.slice(0, 12).map(rectOf), html: html(es[0]), selector: sel || "img" };
    }
    case "max_image": {
      const es = [...document.querySelectorAll(sel || "img, svg[role=img]")].filter(vis).filter(within);
      let best = null, s = 0; for (const e of es) { const r = e.getBoundingClientRect(); const m = Math.max(r.width, r.height); if (m > s) { s = m; best = e; } }
      return { value: Math.round(s), rects: best ? [rectOf(best)] : [], html: html(best), selector: sel || "img" };
    }
    case "text": {
      if (!first) return { error: `nothing matches ${sel}` };
      return { value: first.innerText.replace(/\s+/g, " ").trim().slice(0, 400), rects: [rectOf(first)], html: html(first), selector: sel };
    }
    default:
      return { error: `unknown probe ${name}` };
  }
}

/** Runs in the page: facts of one facet, each {key, value, rects, html, note}. Landmarks by tag and ARIA role (REA's DOM + AX model). */
export function pageFacts([facet, p]) {
  const vis = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none"; };
  const rectOf = (e) => { const r = e.getBoundingClientRect(); return { x: r.left + scrollX, y: r.top + scrollY, width: r.width, height: r.height }; };
  const label = (e) => (e.getAttribute("aria-label") || e.innerText || e.getAttribute("title") || "").replace(/\s+/g, " ").trim().slice(0, 40);
  const html = (e) => (e ? e.outerHTML.replace(/\s+/g, " ").slice(0, 2000) : null);
  const out = [];
  const add = (key, value, els, note) => out.push({ key, value, rects: (els || []).filter(Boolean).slice(0, 12).map(rectOf), html: html((els || [])[0]), note });
  const q = (s) => [...document.querySelectorAll(s)].filter(vis);
  if (facet === "nav") {
    const top = q(p.top || "header nav, header [role=navigation], [role=banner] nav, nav")[0];
    const items = top ? [...top.querySelectorAll("a, button, [role=tab]")].filter(vis).map((e) => [label(e), e]).filter(([t]) => t) : [];
    add("top_bar.items", items.map(([t]) => t), items.map(([, e]) => e), p.top || "first visible nav");
    add("top_bar.count", items.length, top ? [top] : []);
    const tabs = q(p.categories || "[role=tablist] [role=tab], nav[aria-label*=ategor] a");
    add("category_nav.items", tabs.map(label).filter(Boolean).slice(0, 40), tabs);
    add("category_nav.count", tabs.length, tabs.slice(0, 1));
    const navs = q("nav, [role=navigation]");
    add("nav_regions.count", navs.length, navs);
    const bottom = navs.filter((n) => { const r = n.getBoundingClientRect(); return r.bottom >= innerHeight - 4 && r.top > innerHeight / 2; })[0];
    const bItems = bottom ? [...bottom.querySelectorAll("a, button")].filter(vis).map(label).filter(Boolean) : null;
    add("mobile_bar.items", bItems, bottom ? [bottom] : [], bottom ? "a nav fixed at the bottom of the viewport" : "no bottom nav at this viewport");
    const search = q("input[type=search], [role=search] input, input[placeholder*=earch]")[0];
    add("search.present", !!search, search ? [search] : []);
  } else if (facet === "layout") {
    const regions = ["header", "nav", "main", "aside", "footer"].map((t) => [t, q(`${t}, [role=${{ header: "banner", nav: "navigation", main: "main", aside: "complementary", footer: "contentinfo" }[t]}]`)]);
    for (const [t, es] of regions) add(`regions.${t}`, es.length, es);
    const main = q("main, [role=main]")[0] || document.body;
    const secs = [...main.children].filter(vis);
    add("main.sections", secs.map((e) => (e.getAttribute("aria-label") || e.querySelector("h1,h2,h3")?.innerText || e.getAttribute("data-testid") || e.tagName).toString().replace(/\s+/g, " ").trim().slice(0, 40)), secs);
    add("main.columns", new Set(secs.map((e) => Math.round(e.getBoundingClientRect().left / 40))).size, secs.slice(0, 4));
    add("page.height", Math.round(document.documentElement.scrollHeight), []);
  } else if (facet === "cards" && p.card) {
    const cards = q(p.card);
    const c = cards[0];
    add("card.count_first_screen", cards.filter((e) => e.getBoundingClientRect().top < innerHeight).length, cards.slice(0, 6));
    if (c) {
      const r = c.getBoundingClientRect();
      add("card.size", `${Math.round(r.width)}x${Math.round(r.height)}`, [c]);
      const parts = [];
      if (c.querySelector("img, svg[role=img], picture")) parts.push("image");
      if (c.querySelector("h1,h2,h3,h4,[class*=title]")) parts.push("title");
      if (/\d+\s?%|\d+¢|\$\d/.test(c.innerText)) parts.push("price_or_chance");
      const btns = [...c.querySelectorAll("button, [role=button]")].filter(vis).map(label).filter(Boolean);
      if (btns.length) parts.push(`buttons:${btns.slice(0, 4).join("|")}`);
      if (/vol|volume|traded|\$[\d.,]+[mk]/i.test(c.innerText)) parts.push("volume");
      if (/ends|closes|left|resolves|\d{1,2}:\d{2}/i.test(c.innerText)) parts.push("time");
      add("card.parts", parts, [c]);
      add("card.radius", getComputedStyle(c).borderRadius, [c]);
    }
  } else if (facet === "tokens") {
    const m = {}, col = {}, rad = {}; let on = 0, n = 0;
    for (const e of q("body *").slice(0, 6000)) {
      const s = getComputedStyle(e);
      if ([...e.childNodes].some((x) => x.nodeType === 3 && x.textContent.trim())) { m[s.fontSize] = (m[s.fontSize] || 0) + 1; col[s.color] = (col[s.color] || 0) + 1; }
      if (s.borderRadius !== "0px") rad[s.borderRadius] = (rad[s.borderRadius] || 0) + 1;
      for (const k of ["paddingTop", "paddingLeft", "gap"]) { const v = parseFloat(s[k]); if (v > 0) { n++; if (v % 4 === 0) on++; } }
    }
    const top = (o, k) => Object.entries(o).sort((a, b) => b[1] - a[1]).slice(0, k).map(([a]) => a);
    add("type.sizes", Object.keys(m).sort((a, b) => parseFloat(a) - parseFloat(b)), []);
    add("type.family", getComputedStyle(document.body).fontFamily.split(",")[0].replace(/"/g, "").trim(), []);
    add("colour.text_top", top(col, 6), []);
    add("colour.page_bg", getComputedStyle(document.body).backgroundColor, []);
    add("radius.top", top(rad, 6), []);
    add("grid4.share", +(on / Math.max(1, n)).toFixed(2), []);
    add("type.size_count", Object.keys(m).length, []);
    add("colour.text_count", Object.keys(col).length, []);
    add("radius.count", Object.keys(rad).length, []);
    const sh = new Set(q("body *").slice(0, 6000).map((e) => getComputedStyle(e).boxShadow).filter((x) => x && x !== "none"));
    add("shadow.count", sh.size, []);
  }
  return out;
}

// ---------------------------------------------------------------- replayable snapshots
// After REA's environment bundles (docs/agent-environments.md; src/application/environment/environmentBuild.ts): a capture is kept
// whole (here a HAR with the response bodies), and a manifest of it cites the records by request line and body hash, never the
// bodies themselves, and names its parent evidence. A later round opens the page from the HAR offline (Playwright routeFromHAR,
// notFound: abort, so nothing reaches the network) and measures it again; `comparegraph snapshot diff` compares two manifests.

/** The manifest entries of a HAR: request line, status, type, size and the body's sha256; `complete` false when a body is missing. */
export function harEntries(har) {
  const out = [];
  let missing = 0;
  for (const e of har?.log?.entries || []) {
    const c = e.response?.content || {};
    const body = typeof c.text === "string" ? c.text : null;
    if (body === null && (c.size || 0) > 0) missing++;
    let u = e.request?.url || "";
    try { const x = new URL(u); u = x.origin + x.pathname; } catch { /* keep */ }
    out.push({ method: e.request?.method || "GET", url: u, query: e.request?.url?.includes("?") ? createHash("sha256").update(e.request.url.split("?")[1]).digest("hex").slice(0, 16) : null, status: e.response?.status ?? 0, mime: (c.mimeType || "").split(";")[0], size: c.size ?? 0, sha256: body === null ? null : createHash("sha256").update(body).digest("hex") });
  }
  return { entries: out, missing_bodies: missing, complete: missing === 0 };
}

/** The latest snapshot of a subject's page at a viewport in CompareGraph's evidence folder (or the one named). */
export function findSnapshot(evidenceDir, item, page, viewport, id) {
  const dir = join(evidenceDir || "", "snapshots");
  if (!evidenceDir || !existsSync(dir)) return null;
  const all = readdirSync(dir).filter((f) => f.endsWith(".json")).map((f) => JSON.parse(readFileSync(join(dir, f), "utf8")));
  const hit = all.filter((m) => (id && id !== true ? m.snapshot_id === id : m.item === item && m.page === page && m.viewport === viewport)).sort((a, b) => String(a.at).localeCompare(String(b.at)));
  const m = hit[hit.length - 1];
  if (!m) return null;
  const sha = m.har?.sha256;
  const p = sha && join(evidenceDir, "blobs", sha.slice(0, 2), `${sha}.har`);
  return p && existsSync(p) ? { manifest: m, har: p } : null;
}

// ---------------------------------------------------------------- driver

function loadPlaywright(dir) {
  const require = createRequire(join(dir || process.cwd(), "noop.js"));
  for (const name of ["playwright", "playwright-core"]) {
    try { return { ...require(name), name }; } catch { /* next */ }
  }
  throw new Error(`neither playwright nor playwright-core under ${dir || process.cwd()} (set PLAYWRIGHT_DIR or the spec's browser.playwright_dir)`);
}

function gitSha(dir) {
  if (!dir) return null;
  try { return execFileSync("git", ["-C", dir, "rev-parse", "HEAD"], { encoding: "utf8" }).trim(); } catch { return null; }
}

async function main() {
  const o = parseArgs(process.argv.slice(2));
  if (!o.spec || !o.out) { console.error("usage: measure.mjs --spec SPEC --out DIR [--keep-html] [--only ITEM]"); process.exit(2); }
  const spec = JSON.parse(readFileSync(o.spec, "utf8"));
  const base = dirname(resolve(o.spec));
  mkdirSync(join(o.out, "files"), { recursive: true });
  const files = new Map();
  const put = (bytes, ext) => {
    const sha = createHash("sha256").update(bytes).digest("hex");
    const rel = `files/${sha.slice(0, 16)}.${ext}`;
    if (!files.has(rel)) { writeFileSync(join(o.out, rel), bytes); files.set(rel, true); }
    return rel;
  };
  const bundle = { schema: "check-measured/1", driver: { name: "comparegraph measure.mjs", version: VERSION }, started_at: isoNow(), contexts: [], values: [], facts: [], snapshots: [], limitations: [] };
  const subjects = (spec.subjects || []).filter((s) => !o.only.length || o.only.includes(s.item));
  const pages = spec.pages || [];
  const measures = spec.measures || [];
  let pw = null, browser = null;
  const needBrowser = subjects.some((s) => s.kind !== "stored");
  if (needBrowser) {
    pw = loadPlaywright(process.env.PLAYWRIGHT_DIR || spec.browser?.playwright_dir);
    const exe = process.env.CHROME_PATH || spec.browser?.executable;
    browser = await pw.chromium.launch({ headless: true, ...(exe ? { executablePath: exe } : {}) });
  }
  try {
    for (const s of subjects) {
      if (s.kind === "stored") { measureStored(s, pages, measures, bundle, base, o, put); continue; }
      const sha = gitSha(s.git);
      for (const pg of pages.filter((p) => !p.subjects || p.subjects.includes(s.item))) {
        const route = (s.routes || {})[pg.id] ?? pg.route;
        if (route == null) continue;
        const url = /^https?:/.test(route) ? route : (s.base || "") + route;
        if (!portAllowed(url)) { bundle.limitations.push({ code: "port_refused", detail: url }); continue; }
        for (const vp of pg.viewports || ["1280x900"]) {
          const [w, h] = vp.split("x").map(Number);
          for (const theme of pg.themes || ["light"]) {
            const firstTheme = theme === (pg.themes || ["light"])[0];
            const snapPath = (s.snapshot || spec.snapshot) && !s.replay && firstTheme ? join(o.out, "files", `snap-${bundle.snapshots.length}.har`) : null;
            const ctx = await browser.newContext({ viewport: { width: w, height: h }, isMobile: w < 500, hasTouch: w < 500, locale: "en-US", colorScheme: theme === "dark" ? "dark" : "light", ...(snapPath ? { recordHar: { path: snapPath, content: "embed", mode: "full" } } : {}) });
            let replayed = null;
            if (s.replay) {
              replayed = findSnapshot(o.evidenceDir, s.item, pg.id, vp, s.replay);
              if (!replayed) { bundle.limitations.push({ code: "snapshot_missing", detail: `${s.item} ${pg.id} ${vp}: no stored snapshot to replay` }); await ctx.close(); continue; }
              await ctx.routeFromHAR(replayed.har, { notFound: "abort" });
            }
            if (s.theme?.storage) await ctx.addInitScript(([k, v]) => { try { localStorage.setItem(k, v); } catch { /* storage off */ } }, [s.theme.storage, theme]);
            const page = await ctx.newPage();
            const at = isoNow();
            const c = { item: s.item, page: pg.id, route, url, viewport: vp, theme, at, subject_sha: sha, citation: s.own ? null : `url:${url}` };
            if (replayed) { c.replayed_from = replayed.manifest.snapshot_id; c.citation = `evidence:${replayed.manifest.har.sha256}`; c.captured_at = replayed.manifest.at; }
            try {
              await page.goto(url, { waitUntil: pg.wait_until || "domcontentloaded", timeout: 45000 });
              const wait = (s.wait || {})[pg.id] ?? pg.wait;
              if (wait) await page.waitForSelector(wait, { timeout: 20000 }).catch(() => bundle.limitations.push({ code: "wait_timeout", detail: `${s.item} ${pg.id} ${vp}: ${wait}` }));
              await page.waitForTimeout(pg.wait_ms ?? 1500);
              if (s.dismiss) for (const d of s.dismiss) await page.locator(d).first().click({ timeout: 1500 }).catch(() => {});
              c.shot = put(await page.screenshot({ type: "png", fullPage: true }), "png");
              if (o.keepHtml) c.html = put(Buffer.from(await page.content()), "html");
              const dims = await page.evaluate(() => ({ width: document.documentElement.scrollWidth, height: document.documentElement.scrollHeight }));
              for (const m of measures.filter((m) => m.probe !== "flow_taps" && (!m.pages || m.pages.includes(pg.id)))) {
                const params = { ...(m.params || {}), ...((m.subject_params || {})[s.item] || {}) };
                if (params.first_screens) params.maxY = h * params.first_screens;
                const r = await page.evaluate(pageProbe, [m.probe, params]).catch((e) => ({ error: String(e.message).split("\n")[0] }));
                const v = { item: s.item, measure: m.id, page: pg.id, route, viewport: vp, theme, at: isoNow(), description: m.description, selector: r.selector, detail: r.detail, citation: c.citation };
                if (r.error) v.error = r.error; else v.value = r.value;
                const clip = unionRect(r.rects, dims);
                if (clip) v.crop = put(await page.screenshot({ type: "png", clip, fullPage: true }).catch(() => Buffer.from("")), "png");
                if (r.html) v.snippet = put(Buffer.from(r.html), "html");
                bundle.values.push(v);
              }
              // a measured value that is also a layout fact (where the first market starts, what sits above it), with its evidence
              if ((s.facts?.facets || spec.facts?.facets || []).includes("layout") && theme === (pg.themes || ["light"])[0])
                for (const v of bundle.values.filter((v) => v.item === s.item && v.page === pg.id && v.viewport === vp && v.theme === theme && ["first_market_px", "bands_above"].includes(v.measure) && !v.error))
                  bundle.facts.push({ item: s.item, facet: "layout", key: `${pg.id}.${vp}.${v.measure}`, value: v.value, at: v.at, url, evidence: { crop: v.crop, snippet: v.snippet }, note: v.description, confidence: v.crop ? "observed" : "derived" });
              for (const facet of (s.facts?.facets || spec.facts?.facets || []).filter((f) => !s.facts?.pages || s.facts.pages.includes(pg.id))) {
                if (theme !== (pg.themes || ["light"])[0]) continue;
                const params = { ...(spec.facts?.params || {}), ...(s.facts?.params || {}) };
                const fs = await page.evaluate(pageFacts, [facet, params]).catch((e) => [{ key: "error", value: null, note: String(e.message) }]);
                for (const f of fs) {
                  const ev = {};
                  const clip = unionRect(f.rects, dims);
                  if (clip) ev.crop = put(await page.screenshot({ type: "png", clip, fullPage: true }).catch(() => Buffer.from("")), "png");
                  if (f.html) ev.snippet = put(Buffer.from(f.html), "html");
                  bundle.facts.push({ item: s.item, facet, key: `${pg.id}.${vp}.${f.key}`, value: f.value ?? null, at: isoNow(), url, evidence: ev, note: f.note || `${vp} ${theme}`, confidence: Object.keys(ev).length ? "observed" : "derived" });
                }
              }
            } catch (e) {
              c.error = String(e.message).split("\n")[0];
              for (const m of measures.filter((m) => m.probe !== "flow_taps" && (!m.pages || m.pages.includes(pg.id)))) bundle.values.push({ item: s.item, measure: m.id, page: pg.id, viewport: vp, theme, at: isoNow(), error: c.error });
            }
            bundle.contexts.push(c);
            await ctx.close();
            if (snapPath && existsSync(snapPath)) {
              const raw = readFileSync(snapPath);
              const sum = harEntries(JSON.parse(raw.toString("utf8")));
              const rel = put(raw, "har");
              if (join(o.out, rel) !== snapPath) rmSync(snapPath, { force: true });
              bundle.snapshots.push({ item: s.item, page: pg.id, route, url, viewport: vp, theme, at, subject_sha: sha, har: rel, shot: c.shot, ...sum });
            }
          }
        }
      }
      for (const f of (spec.flows || []).filter((f) => !f.subjects || f.subjects.includes(s.item))) await runFlow(browser, s, f, measures, bundle, put, sha);
    }
  } finally {
    if (browser) await browser.close().catch(() => {});
  }
  bundle.finished_at = isoNow();
  writeFileSync(join(o.out, "measured.json"), JSON.stringify(bundle, null, 1));
  console.error(`measured ${bundle.values.length} values, ${bundle.contexts.length} contexts, ${bundle.facts.length} facts; ${bundle.values.filter((v) => v.error).length} errors`);
}

function measureStored(s, pages, measures, bundle, base, o, put) {
  for (const pg of pages) for (const vp of pg.viewports || ["1280x900"]) {
    const theme = (pg.themes || ["light"])[0];
    const shot = (s.stored?.shots || {})[`${pg.id}@${vp}`];
    const hasValues = Object.values(s.stored?.values || {}).some((x) => x[`${pg.id}@${vp}`] !== undefined);
    if (!(s.stored?.contexts || {})[`${pg.id}@${vp}`] && !shot && !hasValues) continue;
    const c = { item: s.item, page: pg.id, viewport: vp, theme, at: s.stored?.captured_at || null, citation: s.url ? `url:${s.url}` : null };
    if (shot) {
      const p = isAbsolute(shot) ? shot : resolve(base, shot);
      if (existsSync(p)) c.shot = put(readFileSync(p), extname(p).slice(1) || "png");
    }
    bundle.contexts.push(c);
    for (const m of measures.filter((m) => (m.stored || (s.stored?.values || {})[m.id]) && (!m.pages || m.pages.includes(pg.id)))) {
      const r = storedValue(s, pg.id, vp, m.stored, base, m.id);
      const v = { item: s.item, measure: m.id, page: pg.id, viewport: vp, theme, at: s.stored?.captured_at || null, description: `${m.description || m.id} (stored capture ${r.key || ""})` };
      if (r.error) continue; // not stored for this context: the record step says "not measured"
      v.value = r.value;
      v.citation = r.citation;
      bundle.values.push(v);
    }
  }
  for (const [k, val] of Object.entries(s.stored?.flows || {})) {
    const m = measures.find((x) => x.id === k);
    if (m) bundle.values.push({ item: s.item, measure: k, page: "flow", viewport: "-", theme: "-", at: s.stored?.captured_at || null, value: val.value, description: `${m.description || k} (stored study)`, citation: val.citation });
  }
}

/** A declared flow: goto / click / fill / press / wait / quick_login steps; taps counted on click and press steps. */
async function runFlow(browser, s, f, measures, bundle, put, sha) {
  const [w, h] = (f.viewport || "390x844").split("x").map(Number);
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, isMobile: w < 500, hasTouch: w < 500, locale: "en-US" });
  const page = await ctx.newPage();
  let taps = 0, n = 0, blocked = null;
  const steps = [];
  const go = (r) => (/^https?:/.test(r) ? r : (s.base || "") + r);
  try {
    for (const st of f.steps || []) {
      n++;
      const t0 = Date.now();
      if (st.do === "goto") { if (!portAllowed(go(st.route))) throw new Error(`port refused ${st.route}`); await page.goto(go(st.route), { waitUntil: "domcontentloaded", timeout: 45000 }); }
      else if (st.do === "quick_login") { await page.goto(go(st.route || "/login"), { waitUntil: "domcontentloaded" }); await page.locator(`[data-persona=${st.persona}]`).first().click({ timeout: 15000 }); if (st.tap !== false) taps++; }
      else if (st.do === "click") { await page.locator(st.selector).first().click({ timeout: st.timeout || 15000 }); if (st.tap !== false) taps++; }
      else if (st.do === "fill") { await page.locator(st.selector).first().fill(String(st.value), { timeout: 15000 }); if (st.tap) taps++; }
      else if (st.do === "press") { await page.keyboard.press(st.key); if (st.tap) taps++; }
      else if (st.do === "wait") await page.waitForSelector(st.selector, { timeout: st.timeout || 15000 });
      // a tap that is counted but not pressed: the last step of a call on a read-only server (the Buy that would write)
      else if (st.do === "count_tap") { if (st.selector) await page.waitForSelector(st.selector, { timeout: 15000 }); taps++; }
      await page.waitForTimeout(st.settle_ms ?? 700);
      const shot = put(await page.screenshot({ type: "png" }), "png");
      steps.push({ n, do: st.do, label: st.label || st.selector || st.route || st.persona, taps, ms: Date.now() - t0, url: page.url(), shot });
    }
    if (f.done) await page.waitForSelector(f.done, { timeout: 15000 });
  } catch (e) {
    blocked = `step ${n}: ${String(e.message).split("\n")[0]}`;
  }
  const at = isoNow();
  bundle.contexts.push({ item: s.item, page: `flow:${f.id}`, viewport: f.viewport || "390x844", theme: "light", at, subject_sha: sha, shot: steps.length ? steps[steps.length - 1].shot : null, error: blocked });
  for (const m of measures.filter((m) => m.probe === "flow_taps" && m.flow === f.id)) {
    const v = { item: s.item, measure: m.id, page: `flow:${f.id}`, viewport: f.viewport || "390x844", theme: "light", at, description: m.description || `taps to finish ${f.id}`, selector: f.done, detail: steps.map((x) => `${x.n}.${x.do} ${x.label}`) };
    if (blocked) { v.value = null; v.error = blocked; } else v.value = taps;
    if (!blocked && steps.length) v.crop = steps[steps.length - 1].shot;
    bundle.values.push(v);
  }
  bundle.facts.push({ item: s.item, facet: "flows", key: `${f.id}.taps`, value: blocked ? null : taps, at, url: page.url(), evidence: steps.length ? { shot: steps[steps.length - 1].shot } : {}, note: blocked || `${steps.length} steps`, confidence: steps.length ? "observed" : "derived", limitations: blocked ? [{ code: "flow_blocked", detail: blocked }] : [] });
  bundle.facts.push({ item: s.item, facet: "flows", key: `${f.id}.steps`, value: steps.map((x) => `${x.do} ${x.label}`), at, url: page.url(), evidence: steps.length ? { shot: steps[0].shot } : {}, confidence: steps.length ? "observed" : "derived" });
  await ctx.close();
}

export function isMain(metaUrl, argv1) {
  if (!argv1) return false;
  try { return metaUrl === pathToFileURL(resolve(argv1)).href; } catch { return false; }
}
if (isMain(import.meta.url, process.argv[1])) main().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
