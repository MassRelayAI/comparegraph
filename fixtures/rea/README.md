# REA evidence bundle fixture

`demo-shop.bundle.json` is a synthetic REA evidence bundle. It pins the format `checks import-rea` reads.

| | |
|---|---|
| Format | the record structure of a `rea-agents` 7.2.0 export (MCP server), `evidence_format` 2 |
| Records | 4: `list_browser_targets`, `inspect_web_page` (with `include_accessibility_text`), `capture_web_screenshot`, an analysis view |
| Subject | a made-up demo shop at `http://localhost:8080/shop/explore`: every page string, URL, title and id is synthetic |
| Trimmed | as `node fixtures/rea/trim.mjs RAW OUT` trims a raw export |

What `trim.mjs` drops from a raw export: accessibility text leaves (`StaticText`, `InlineTextBox`), the DOM node list (its
`total_nodes` stays), the script inventory past the first 3, and the screenshot's base64 bytes (its sha256 and size stay).
Every record keeps its id, provider, predicate, operation, parameters, confidence, authority, limitations and links. The `ev_`
ids do not hash to the content; CompareGraph never checks them (REA does).

To make a new fixture after a REA upgrade, see "Taking a REA upgrade" in `docs/dev/evidence-model.md`; replace any real page
text before committing it.
