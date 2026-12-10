//! The surface registry (`surface-registry/1`): the product surfaces of one repository, each with the path prefixes its code
//! lives under and the review rubrics that score it. A CSV the caller keeps beside its taxonomy; the engine reads it, never
//! writes it. Pure: parsing and path placement only.
use crate::review::token_ok;
use comparegraph_core::domain::csv::csv_fields;

/// The kinds a surface may have.
pub const KINDS: &[&str] = &["web", "native", "site", "console", "api", "desktop", "extension"];
const REQUIRED: &[&str] = &["id", "product", "kind", "paths"];
const OPTIONAL: &[&str] = &["rubrics", "items", "note"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surface {
    pub id: String,
    pub product: String,
    pub kind: String,
    /// Path prefixes relative to the clone root, without a trailing `/`.
    pub paths: Vec<String>,
    pub rubrics: Vec<String>,
    /// Review items this surface takes from its rubrics; empty = every item.
    pub items: Vec<String>,
    pub note: String,
}

fn list(s: &str) -> Vec<String> {
    s.split(';').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()
}

/// Parse a registry. Refusals name the line. Surfaces come back in file order.
pub fn parse_registry(text: &str) -> Result<Vec<Surface>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let (_, head) = lines.next().ok_or("the registry is empty")?;
    let cols: Vec<String> = csv_fields(head.trim()).map_err(|e| format!("line 1: {e}"))?.into_iter().map(|c| c.trim().to_string()).collect();
    for r in REQUIRED {
        if !cols.iter().any(|c| c == r) {
            return Err(format!("line 1: the header needs a `{r}` column (columns: {}; optional: {})", REQUIRED.join(","), OPTIONAL.join(",")));
        }
    }
    if let Some(c) = cols.iter().find(|c| !REQUIRED.contains(&c.as_str()) && !OPTIONAL.contains(&c.as_str())) {
        return Err(format!("line 1: unknown column `{c}`"));
    }
    let at = |name: &str| cols.iter().position(|c| c == name);
    let mut out: Vec<Surface> = vec![];
    for (i, line) in lines {
        let n = i + 1;
        let f = csv_fields(line.trim_end_matches('\r')).map_err(|e| format!("line {n}: {e}"))?;
        if f.len() != cols.len() {
            return Err(format!("line {n}: {} cells, the header has {}", f.len(), cols.len()));
        }
        let get = |name: &str| at(name).map(|k| f[k].trim().to_string()).unwrap_or_default();
        let id = get("id");
        if !token_ok(&id) {
            return Err(format!("line {n}: surface id `{id}` must be lowercase [a-z0-9_-]"));
        }
        if out.iter().any(|s| s.id == id) {
            return Err(format!("line {n}: duplicate surface id `{id}`"));
        }
        let kind = get("kind");
        if !KINDS.contains(&kind.as_str()) {
            return Err(format!("line {n}: kind `{kind}` is not one of {}", KINDS.join("|")));
        }
        let paths: Vec<String> = list(&get("paths")).into_iter().map(|p| p.trim_end_matches('/').to_string()).collect();
        if paths.is_empty() {
            return Err(format!("line {n}: surface `{id}` has no paths"));
        }
        if let Some(p) = paths.iter().find(|p| p.is_empty() || p.starts_with('/') || p.contains('\\') || p.split('/').any(|s| s == ".." || s == "." || s.is_empty())) {
            return Err(format!("line {n}: paths entry `{p}` must be a relative folder or file without `.`, `..` or `\\`"));
        }
        let rubrics = list(&get("rubrics"));
        if let Some(r) = rubrics.iter().find(|r| !token_ok(r)) {
            return Err(format!("line {n}: rubric `{r}` must be lowercase [a-z0-9_-]"));
        }
        out.push(Surface { id, product: get("product"), kind, paths, rubrics, items: list(&get("items")), note: get("note") });
    }
    Ok(out)
}

/// The surface a path belongs to: the longest prefix match (a prefix matches the path itself or a folder above it).
pub fn place<'a>(surfaces: &'a [Surface], path: &str) -> Option<&'a Surface> {
    let mut best: Option<(&Surface, usize)> = None;
    for s in surfaces {
        for p in &s.paths {
            let hit = path == p || (path.len() > p.len() && path.starts_with(p.as_str()) && path.as_bytes()[p.len()] == b'/');
            if hit && best.is_none_or(|(_, l)| p.len() > l) {
                best = Some((s, p.len()));
            }
        }
    }
    best.map(|(s, _)| s)
}

/// The lifecycle file (`surface-lifecycle.csv`, D558 of the caller): per path prefix a status and a claim cap. The longest prefix
/// wins, as in the registry. Columns `paths,surface,status,cap,since,decision,evidence`.
pub const STATUSES: &[&str] = &["active", "legacy", "parked", "retired", "mock"];
/// Caps from highest to lowest.
pub const CAPS: &[&str] = &["real", "sample", "mockup"];
const LC_REQUIRED: &[&str] = &["paths", "surface", "status", "cap"];
const LC_OPTIONAL: &[&str] = &["since", "decision", "evidence"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lifecycle {
    pub paths: Vec<String>,
    pub surface: String,
    pub status: String,
    pub cap: String,
    pub since: String,
    pub decision: String,
}

/// Parse a lifecycle file. Refusals name the line. A status must be one of STATUSES and its cap one of CAPS.
pub fn parse_lifecycle(text: &str) -> Result<Vec<Lifecycle>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let (_, head) = lines.next().ok_or("the lifecycle file is empty")?;
    let cols: Vec<String> = csv_fields(head.trim()).map_err(|e| format!("line 1: {e}"))?.into_iter().map(|c| c.trim().to_string()).collect();
    for r in LC_REQUIRED {
        if !cols.iter().any(|c| c == r) {
            return Err(format!("line 1: the header needs a `{r}` column (columns: {}; optional: {})", LC_REQUIRED.join(","), LC_OPTIONAL.join(",")));
        }
    }
    if let Some(c) = cols.iter().find(|c| !LC_REQUIRED.contains(&c.as_str()) && !LC_OPTIONAL.contains(&c.as_str())) {
        return Err(format!("line 1: unknown column `{c}`"));
    }
    let at = |name: &str| cols.iter().position(|c| c == name);
    let mut out = vec![];
    for (i, line) in lines {
        let n = i + 1;
        let f = csv_fields(line.trim_end_matches('\r')).map_err(|e| format!("line {n}: {e}"))?;
        if f.len() != cols.len() {
            return Err(format!("line {n}: {} cells, the header has {}", f.len(), cols.len()));
        }
        let get = |name: &str| at(name).map(|k| f[k].trim().to_string()).unwrap_or_default();
        let (status, cap) = (get("status"), get("cap"));
        if !STATUSES.contains(&status.as_str()) {
            return Err(format!("line {n}: status `{status}` is not one of {}", STATUSES.join("|")));
        }
        if !CAPS.contains(&cap.as_str()) {
            return Err(format!("line {n}: cap `{cap}` is not one of {}", CAPS.join("|")));
        }
        let paths: Vec<String> = list(&get("paths")).into_iter().map(|p| p.trim_end_matches('/').to_string()).collect();
        if paths.is_empty() || paths.iter().any(|p| p.is_empty() || p.starts_with('/') || p.contains('\\')) {
            return Err(format!("line {n}: paths must be relative folders or files"));
        }
        out.push(Lifecycle { paths, surface: get("surface"), status, cap, since: get("since"), decision: get("decision") });
    }
    Ok(out)
}

fn prefix_hit(path: &str, p: &str) -> bool {
    path == p || (path.len() > p.len() && path.starts_with(p) && path.as_bytes()[p.len()] == b'/')
}

/// The lifecycle row of a path: the longest prefix match; None = no row (no cap).
pub fn lifecycle_of<'a>(rows: &'a [Lifecycle], path: &str) -> Option<&'a Lifecycle> {
    let mut best: Option<(&Lifecycle, usize)> = None;
    for r in rows {
        for p in &r.paths {
            if prefix_hit(path, p) && best.is_none_or(|(_, l)| p.len() > l) {
                best = Some((r, p.len()));
            }
        }
    }
    best.map(|(r, _)| r)
}

/// The cap of a path (`real|sample|mockup`); None = no row covers it.
pub fn cap_of<'a>(rows: &'a [Lifecycle], path: &str) -> Option<&'a str> {
    lifecycle_of(rows, path).map(|r| r.cap.as_str())
}

fn cap_rank(c: &str) -> usize {
    CAPS.iter().position(|x| *x == c).unwrap_or(0)
}

/// The surface kinds of a claim layer: backend = api; web = web, console, site, desktop, extension; phone = native.
pub fn kinds_of_layer(layer: &str) -> &'static [&'static str] {
    match layer {
        "backend" => &["api"],
        "web" => &["web", "console", "site", "desktop", "extension"],
        "phone" => &["native"],
        _ => KINDS,
    }
}

/// The cap of a claim: the LOWEST cap among its cited paths in its own layer (a path counts when the registry places it on a
/// surface of a kind of that layer); a claim with no layer, or none of whose paths is in its layer, uses all its paths.
/// None = no cited path has a lifecycle row.
pub fn claim_cap<'a>(rows: &'a [Lifecycle], reg: &[Surface], paths: &[&str], layer: Option<&str>) -> Option<&'a str> {
    let in_layer: Vec<&str> = match layer {
        Some(l) => paths.iter().copied().filter(|p| place(reg, p).is_some_and(|s| kinds_of_layer(l).contains(&s.kind.as_str()))).collect(),
        None => vec![],
    };
    let use_paths: &[&str] = if in_layer.is_empty() { paths } else { &in_layer };
    use_paths.iter().filter_map(|p| cap_of(rows, p)).max_by_key(|c| cap_rank(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn longest_prefix_wins_and_a_name_prefix_is_not_a_folder() {
        let r = parse_registry("id,product,kind,paths\napp,p,web,apps/web\none,p,web,apps/web/src/surfaces/one/\n").unwrap();
        assert_eq!(place(&r, "apps/web/src/surfaces/one/x.tsx").unwrap().id, "one");
        assert_eq!(place(&r, "apps/web/src/App.tsx").unwrap().id, "app");
        assert!(place(&r, "apps/webby/x.ts").is_none());
        assert_eq!(place(&r, "apps/web").unwrap().id, "app");
    }

    const LC: &str = "paths,surface,status,cap,since,decision,evidence\napps/web,web-shell,active,real,2026-11-30,D512,x\napps/web/src/settings,web-shell,legacy,sample,2026-12-07,D520,x\napps/one,rn-one,retired,mockup,2026-12-04,D528,x\ncrates,backend,active,real,2026-12-01,D518,x\n";
    const REG: &str = "id,product,kind,paths\nweb-shell,p,web,apps/web\nrn-one,p,native,apps/one\nbackend,p,api,crates\n";
    #[test]
    fn lifecycle_longest_prefix_gives_the_cap() {
        let lc = parse_lifecycle(LC).unwrap();
        assert_eq!(cap_of(&lc, "apps/web/src/App.tsx"), Some("real"));
        assert_eq!(cap_of(&lc, "apps/web/src/settings/A.tsx"), Some("sample"));
        assert_eq!(cap_of(&lc, "apps/one/x.tsx"), Some("mockup"));
        assert_eq!(cap_of(&lc, "docs/x.md"), None);
        assert!(parse_lifecycle("paths,surface,status,cap\na,b,frozen,real\n").unwrap_err().contains("status `frozen`"));
        assert!(parse_lifecycle("paths,surface,status,cap\na,b,active,great\n").unwrap_err().contains("cap `great`"));
    }
    #[test]
    fn the_lowest_cap_in_the_claims_own_layer_wins() {
        let (lc, reg) = (parse_lifecycle(LC).unwrap(), parse_registry(REG).unwrap());
        // web layer: an active file and a legacy file -> sample; the backend path is another layer and does not lower it
        assert_eq!(claim_cap(&lc, &reg, &["apps/web/src/App.tsx", "apps/web/src/settings/A.tsx", "crates/x.rs"], Some("web")), Some("sample"));
        // backend layer: a retired phone path cited beside it does not cap the backend claim
        assert_eq!(claim_cap(&lc, &reg, &["crates/x.rs", "apps/one/x.tsx"], Some("backend")), Some("real"));
        // no layer: every path counts, the lowest wins
        assert_eq!(claim_cap(&lc, &reg, &["crates/x.rs", "apps/one/x.tsx"], None), Some("mockup"));
        assert_eq!(claim_cap(&lc, &reg, &["docs/x.md"], Some("web")), None);
    }
}
