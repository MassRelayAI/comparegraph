//! `matrix <family>`: active features x repos. A cell is the latest claim's verdict; a claim with a stale location
//! displays `unknown*` and counts as unknown. Prevalence counts comparators only. `reach` is the latest claim's reach per
//! cell (field-run ask 5); `--reach <status>` keeps the rows with at least one cell of that reach, where a stale cell's
//! reach counts as unknown (its stored reach is still shown).
use super::claim::claims;
use super::decide::decisions;
use super::{AppError, Result};
use crate::store::Store;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct Column {
    pub repo: String,
    pub role: String,
    /// the stored band, or `not run` when `relate` has not scored this clone against the family
    pub relatedness: String,
    pub decision: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Row {
    pub group: String,
    pub id: String,
    pub tier: String,
    pub weight: i64,
    pub cells: Vec<String>,
    /// parallel to `cells`: the latest claim's reach (reached|unreached|unknown), null when it has none; omitted when
    /// no cell of the row has one
    #[serde(skip_serializing_if = "no_reach")]
    pub reach: Vec<Option<String>>,
    pub prevalence: Option<f64>,
    pub gap: Option<bool>,
    pub differentiator: Option<bool>,
}
#[derive(Debug, Serialize)]
pub struct Matrix {
    pub family: String,
    pub comparators: usize,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// comparators with no stored band (not in the data; the CLI lifts it into a limitation)
    #[serde(skip)]
    pub not_run: usize,
    /// archived repos left out of the columns (the CLI lifts it into an `archived_skipped` limitation)
    #[serde(skip)]
    pub archived_skipped: usize,
}

fn no_reach(r: &[Option<String>]) -> bool {
    r.iter().all(Option::is_none)
}

fn present(c: &str) -> bool {
    c == "has" || c == "partial"
}

pub fn matrix(root: &Path, family: &str) -> Result<Matrix> {
    matrix_with(root, family, false)
}

/// As `matrix`; with `relate`, first scores the family's built comparators that have no stored band.
pub fn matrix_with(root: &Path, family: &str, relate: bool) -> Result<Matrix> {
    matrix_reach(root, family, relate, None)
}

/// As `matrix_with`; with `reach`, only the rows where some cell's latest claim has that reach.
pub fn matrix_reach(
    root: &Path,
    family: &str,
    relate: bool,
    reach: Option<&str>,
) -> Result<Matrix> {
    matrix_layer(root, family, relate, reach, None)
}

/// The verdict a matrix cell shows for a claim with a surface tag: only `real` keeps `has`; `sample` reads `partial` at best;
/// `mockup` and `missing` read `none`. A claim with no tag (every comparator's, and older claims) keeps its verdict.
pub fn effective_verdict(verdict: &str, surface: Option<&str>, cap: Option<&str>) -> String {
    let v: String = match surface {
        Some("sample") if verdict == "has" => "partial".into(),
        Some("mockup") | Some("missing") => "none".into(),
        _ => verdict.into(),
    };
    // the lifecycle cap of the cited paths (D558): sample makes has read partial, mockup reads none; real changes nothing
    match cap {
        Some("sample") if v == "has" => "partial".into(),
        Some("mockup") => "none".into(),
        _ => v,
    }
}

/// Which of a feature's latest claims (one per layer) fills a cell: the named layer's, else the layerless one, else the
/// first of backend, web, phone.
fn pick_claim<'a>(cands: &'a [super::claim::ClaimOut], layer: Option<&str>) -> Option<&'a super::claim::ClaimOut> {
    if let Some(l) = layer {
        return cands.iter().find(|c| c.layer.as_deref() == Some(l));
    }
    ["", "backend", "web", "phone"]
        .iter()
        .find_map(|l| cands.iter().find(|c| c.layer.as_deref().unwrap_or("") == *l))
}

/// As `matrix_reach`; with `layer` (backend|web|phone), each cell is that layer's claim only, a feature with none shows `-`.
pub fn matrix_layer(
    root: &Path,
    family: &str,
    relate: bool,
    reach: Option<&str>,
    layer: Option<&str>,
) -> Result<Matrix> {
    if let Some(l) = layer {
        if !super::claim::LAYERS.contains(&l) {
            return Err(AppError::InvalidArguments(format!("unknown layer {l} (backend|web|phone)")));
        }
    }
    let reach = reach.map(super::reach::parse_status).transpose()?;
    let store = Store::open_existing(root)?;
    let c = store.conn();
    let fam_id: i64 = c
        .query_row(
            "SELECT id FROM family WHERE name = ?1",
            params![family],
            |r| r.get(0),
        )
        .map_err(|_| AppError::NotFound(format!("no family {family}")))?;
    let mut repos: Vec<(i64, String, String)> = c
        .prepare("SELECT id, name, role FROM repo")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let archived = super::archive::archived_names(&store)?;
    let before = repos.len();
    repos.retain(|r| !archived.contains(&r.1));
    let archived_skipped = before - repos.len();
    repos.sort_by(|a, b| ((a.2 != "root"), &a.1).cmp(&((b.2 != "root"), &b.1)));
    let has_root = repos.iter().any(|r| r.2 == "root");
    let comparators = repos.iter().filter(|r| r.2 != "root").count();

    let mut cl: HashMap<(String, String), String> = HashMap::new();
    // (stored reach, stale): a stale cell shows its stored reach but filters as unknown, as its verdict displays `unknown*`
    let mut rch: HashMap<(String, String), (String, bool)> = HashMap::new();
    let mut by_cell: HashMap<(String, String), Vec<super::claim::ClaimOut>> = HashMap::new();
    for x in claims(root, None, Some(family), None, false)? {
        by_cell.entry((x.repo.clone(), x.feature.clone())).or_default().push(x);
    }
    for (key, cands) in by_cell {
        let Some(x) = pick_claim(&cands, layer) else { continue };
        let stale = x.locations.iter().any(|l| l.stale);
        if let Some(r) = &x.reach {
            rch.insert(key.clone(), (r.status.clone(), stale));
        }
        cl.insert(
            key,
            if stale { "unknown*".into() } else { effective_verdict(&x.verdict, x.surface.as_deref(), None) },
        );
    }
    let mut dec: HashMap<String, String> = HashMap::new();
    for d in decisions(root, None, false)? {
        if d.scope == "repo" {
            dec.insert(d.repo, d.disposition);
        }
    }
    let mut columns = vec![];
    let mut not_run = 0;
    for (_, name, role) in &repos {
        let stored = |name: &str| -> Result<Option<String>> {
            Ok(
                super::map::latest_relatedness(root, Some(name), Some(family))?
                    .into_iter()
                    .next()
                    .map(|r| r.band),
            )
        };
        let mut band = stored(name)?;
        if band.is_none() && relate && role != "root" {
            let built = {
                let store = Store::open_existing(root)?;
                let id = store.repos()?.into_iter().find(|r| &r.name == name).and_then(|r| r.id);
                id.is_some_and(|id| store.latest_done_run(id).ok().flatten().is_some())
            };
            if built {
                band = super::map::relate(root, Some(name), Some(family))?
                    .into_iter()
                    .next()
                    .map(|r| r.band);
            }
        }
        if band.is_none() && role != "root" {
            not_run += 1;
        }
        columns.push(Column {
            repo: name.clone(),
            role: role.clone(),
            relatedness: band.unwrap_or_else(|| "not run".into()),
            decision: dec.get(name).cloned(),
        });
    }
    let mut st = c.prepare("SELECT slug, tier, weight, grp FROM feature WHERE family_id = ?1 AND tier != 'retired' ORDER BY grp, slug")?;
    let feats: Vec<(String, String, i64, String)> = st
        .query_map(params![fam_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut rows = vec![];
    for (slug, tier, weight, group) in feats {
        let cells: Vec<String> = repos
            .iter()
            .map(|r| {
                cl.get(&(r.1.clone(), slug.clone()))
                    .cloned()
                    .unwrap_or_else(|| "-".into())
            })
            .collect();
        let stored: Vec<Option<&(String, bool)>> = repos
            .iter()
            .map(|r| rch.get(&(r.1.clone(), slug.clone())))
            .collect();
        if let Some(want) = reach {
            let hit = stored
                .iter()
                .flatten()
                .any(|(status, stale)| if *stale { want == "unknown" } else { status == want });
            if !hit {
                continue;
            }
        }
        let cell_reach: Vec<Option<String>> = stored.iter().map(|c| c.map(|(s, _)| s.clone())).collect();
        let comp: Vec<&String> = repos
            .iter()
            .zip(&cells)
            .filter(|(r, _)| r.2 != "root")
            .map(|(_, c)| c)
            .collect();
        let n_present = comp.iter().filter(|c| present(c)).count();
        let prevalence = (comparators > 0).then(|| n_present as f64 / comparators as f64);
        let (mut gap, mut diff) = (None, None);
        if has_root {
            let root_cell = repos
                .iter()
                .zip(&cells)
                .find(|(r, _)| r.2 == "root")
                .map(|(_, c)| c.as_str())
                .unwrap();
            gap = Some(n_present > 0 && !present(root_cell));
            diff = Some(present(root_cell) && n_present == 0);
        }
        rows.push(Row {
            group,
            id: slug,
            tier,
            weight,
            cells,
            reach: cell_reach,
            prevalence,
            gap,
            differentiator: diff,
        });
    }
    Ok(Matrix {
        family: family.into(),
        comparators,
        columns,
        rows,
        not_run,
        archived_skipped,
    })
}

#[cfg(test)]
mod cap_tests {
    use super::effective_verdict;
    #[test]
    fn the_lifecycle_cap_lowers_the_verdict() {
        assert_eq!(effective_verdict("has", Some("real"), Some("sample")), "partial"); // legacy: has reads partial
        assert_eq!(effective_verdict("has", Some("real"), Some("mockup")), "none"); // retired or parked: none
        assert_eq!(effective_verdict("partial", None, Some("mockup")), "none");
        assert_eq!(effective_verdict("has", Some("real"), Some("real")), "has");
        assert_eq!(effective_verdict("has", Some("real"), None), "has");
        assert_eq!(effective_verdict("unknown", Some("real"), Some("sample")), "unknown");
    }
}
