// node --test tools/checks/measure.test.mjs - the pure parts of the check-run driver, no browser.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs, portAllowed, storedValue, unionRect, isoNow } from "./measure.mjs";

test("args", () => {
  assert.deepEqual(parseArgs(["--spec", "s.json", "--out", "o", "--keep-html", "--only", "ours"]), { spec: "s.json", out: "o", keepHtml: true, only: ["ours"] });
});
test("reserved review ports are refused", () => {
  assert.equal(portAllowed("http://localhost:5980/learn"), true);
  for (const p of [4025, 4026, 5173, 5174, 5183, 5273, 5274, 4390, 5390]) assert.equal(portAllowed(`http://localhost:${p}/`), false, String(p));
  assert.equal(portAllowed("https://site-b.example/"), true);
});
test("a crop is the padded union of the rectangles, clipped to the page", () => {
  assert.deepEqual(unionRect([{ x: 10, y: 20, width: 30, height: 10 }, { x: 50, y: 5, width: 10, height: 10 }], { width: 100, height: 100 }), { x: 6, y: 1, width: 58, height: 33 });
  assert.equal(unionRect([], { width: 1, height: 1 }), null);
  assert.equal(unionRect([{ x: 0, y: 0, width: 0, height: 5 }]), null);
});
test("a stored reference value is read from its capture file by context and path", () => {
  const d = mkdtempSync(join(tmpdir(), "cgm-"));
  writeFileSync(join(d, "m.json"), JSON.stringify({ "pm-home-390": { fontSizes: 7, a: { b: 2 } } }));
  const s = { stored: { file: "m.json", contexts: { "explore@390x844": "pm-home-390" } } };
  assert.equal(storedValue(s, "explore", "390x844", "fontSizes", d).value, 7);
  assert.equal(storedValue(s, "explore", "390x844", "a.b", d).value, 2);
  assert.ok(storedValue(s, "explore", "390x844", "a.b", d).citation.startsWith("file:"));
  assert.ok(storedValue(s, "explore", "1280x900", "fontSizes", d).error);
  assert.ok(storedValue(s, "explore", "390x844", "nope", d).error);
});
test("timestamps carry their zone", () => {
  assert.match(isoNow(), /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d[+-]\d\d:\d\d$/);
});
import { harEntries, findSnapshot } from "./measure.mjs";
import { mkdirSync } from "node:fs";
test("a HAR's manifest entries cite request lines and body hashes, and say when a body is missing", () => {
  const har = { log: { entries: [
    { request: { method: "GET", url: "https://ex.com/a?x=1" }, response: { status: 200, content: { mimeType: "text/html; charset=utf-8", size: 3, text: "abc" } } },
    { request: { method: "GET", url: "https://ex.com/b.js" }, response: { status: 200, content: { mimeType: "application/javascript", size: 10 } } },
  ] } };
  const r = harEntries(har);
  assert.equal(r.entries[0].url, "https://ex.com/a");
  assert.equal(r.entries[0].mime, "text/html");
  assert.equal(r.entries[0].sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  assert.ok(r.entries[0].query);
  assert.equal(r.entries[1].sha256, null);
  assert.equal(r.complete, false);
  assert.equal(r.missing_bodies, 1);
});
test("the latest snapshot of a page is found by item, page and viewport, and only when its HAR is stored", () => {
  const d = mkdtempSync(join(tmpdir(), "cgs-"));
  mkdirSync(join(d, "snapshots")); mkdirSync(join(d, "blobs", "aa"), { recursive: true });
  const sha = "aa" + "0".repeat(62);
  writeFileSync(join(d, "blobs", "aa", `${sha}.har`), "{}");
  for (const [id, at] of [["s1", "2026-12-18T00:00:00Z"], ["s2", "2026-12-19T00:00:00Z"]])
    writeFileSync(join(d, "snapshots", `${id}.json`), JSON.stringify({ snapshot_id: id, item: "pm", page: "explore", viewport: "390x844", at, har: { sha256: sha } }));
  assert.equal(findSnapshot(d, "pm", "explore", "390x844", true).manifest.snapshot_id, "s2");
  assert.equal(findSnapshot(d, "pm", "explore", "390x844", "s1").manifest.snapshot_id, "s1");
  assert.equal(findSnapshot(d, "pm", "explore", "1280x900", true), null);
  assert.equal(findSnapshot(undefined, "pm", "explore", "390x844", true), null);
});
