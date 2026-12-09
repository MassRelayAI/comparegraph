//! The surface registry (`surface-registry/1`): the product surfaces of one repository, each with the path prefixes its code
//! lives under and the review rubrics that score it. A CSV the caller keeps beside its taxonomy; the engine reads it, never
//! writes it. Pure: parsing and path placement only.
use super::review::token_ok;
use super::ui::csv_fields;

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
}
