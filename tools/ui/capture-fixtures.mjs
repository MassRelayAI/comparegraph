#!/usr/bin/env node
// Regenerates the committed design copies of fixtures/ui-structure/pages (product `fx`) with tools/ui/design-capture.mjs.
// Needs `playwright` (resolvable from the working directory) and a Chromium; run from the repo root: node tools/ui/capture-fixtures.mjs
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
const pages = { "rail-sidebar-main": "dashboard", topbar: "landing", "master-detail": "inbox" };
for (const [screen, archetype] of Object.entries(pages)) {
  const url = pathToFileURL(resolve("fixtures/ui-structure/pages", `${screen}.html`)).href;
  const r = spawnSync(process.execPath, ["tools/ui/design-capture.mjs", "--url", url, "--product", "fx", "--screen", screen, "--archetype", archetype, "--out", "fixtures/ui-structure", "--viewport", "1440x900", "--viewport", "390x844"], { stdio: "inherit" });
  if (r.status !== 0) process.exit(r.status ?? 1);
}
