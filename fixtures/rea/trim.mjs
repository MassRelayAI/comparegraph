#!/usr/bin/env node
// trim.mjs - shrink a REA evidence bundle (evidence_format 2) to a test fixture: node fixtures/rea/trim.mjs IN OUT
// Kept whole: the bundle's manifests, every record's id, provider, predicate, operation, parameters, confidence, authority,
// limitations and links, and in a page inspection the landmarks, links, buttons, tabs, headings and the summary counts.
// Dropped (each listed in fixtures/rea/README.md): accessibility text leaves (StaticText, InlineTextBox), the DOM node list,
// script inventory past the first 3, and a screenshot's base64 bytes (its sha256 and size stay). The records' `ev_` ids are
// REA's and are NOT recomputed: after trimming they no longer hash to the content, which CompareGraph never checks (REA does).
import { readFileSync, writeFileSync } from "node:fs";

const [inp, out] = process.argv.slice(2);
if (!inp || !out) { console.error("usage: trim.mjs IN OUT"); process.exit(2); }
const b = JSON.parse(readFileSync(inp, "utf8"));
for (const r of b.records) {
  const n = r.normalized_result || {};
  if (r.predicate_type === "rea.web-page-inspection") {
    if (n.accessibility?.nodes) n.accessibility.nodes = n.accessibility.nodes.filter((x) => !["StaticText", "InlineTextBox"].includes(x.role));
    if (n.dom?.nodes) n.dom.nodes = [];
    if (n.scripts?.items) n.scripts.items = n.scripts.items.slice(0, 3);
  }
  if (r.predicate_type === "rea.web-screenshot" && n.artifact) n.artifact.data_base64 = "";
}
writeFileSync(out, JSON.stringify(b) + "\n");
console.error(`${out}: ${JSON.stringify(b).length} bytes, ${b.records.length} records`);
