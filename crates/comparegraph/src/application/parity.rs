//! `parity <family>`: for one clone (default the root), each feature's status on the web and the phone layers, computed from
//! the latest claim of each layer with the surface rule of `matrix` (only `real` is `has`). Lists the features where the
//! two front ends differ, so neither falls behind silently. Reads only.
use super::claim::claims;
use super::matrix::effective_verdict;
use super::{AppError, Result};
use crate::store::Store;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct ParityRow {
    pub feature: String,
    pub backend: String,
    pub web: String,
    pub phone: String,
    /// `same` | `web_ahead` | `phone_ahead`
    pub parity: String,
}
#[derive(Debug, Serialize)]
pub struct Parity {
    pub family: String,
    pub repo: String,
    pub features: usize,
    pub same: usize,
    pub web_ahead: usize,
    pub phone_ahead: usize,
    pub rows: Vec<ParityRow>,
}

fn rank(v: &str) -> i32 {
    match v {
        "has" => 3,
        "partial" => 2,
        "unknown" | "unknown*" => 1,
        _ => 0, // none, missing, no claim
    }
}

pub fn parity(root: &Path, family: &str, repo: Option<&str>) -> Result<Parity> {
    let store = Store::open_existing(root)?;
    let repo_name = match repo {
        Some(r) => r.to_string(),
        None => store
            .repos()?
            .into_iter()
            .find(|r| r.role == "root")
            .map(|r| r.name)
            .ok_or_else(|| AppError::NotFound("no root repo; name one with --repo".into()))?,
    };
    let known: i64 = store.conn().query_row(
        "SELECT COUNT(*) FROM family WHERE name = ?1",
        [family],
        |r| r.get(0),
    )?;
    if known == 0 {
        return Err(AppError::NotFound(format!("no family {family}")));
    }
    drop(store);
    let all = claims(root, Some(&repo_name), Some(family), None, false)?;
    // feature -> layer -> status (a stale claim reads unknown*)
    let mut by: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for c in &all {
        let Some(l) = c.layer.as_deref() else {
            continue;
        };
        let stale = c.locations.iter().any(|x| x.stale);
        let v = if stale {
            "unknown*".into()
        } else {
            effective_verdict(&c.verdict, c.surface.as_deref(), None)
        };
        by.entry(c.feature.clone())
            .or_default()
            .insert(l.to_string(), v);
    }
    let mut rows = vec![];
    let (mut same, mut wa, mut pa) = (0, 0, 0);
    for (feature, m) in by {
        let g = |l: &str| m.get(l).cloned().unwrap_or_else(|| "-".into());
        let (web, phone) = (g("web"), g("phone"));
        let (rw, rp) = (rank(&web), rank(&phone));
        let parity = if rw == rp {
            same += 1;
            "same"
        } else if rw > rp {
            wa += 1;
            "web_ahead"
        } else {
            pa += 1;
            "phone_ahead"
        };
        rows.push(ParityRow {
            feature,
            backend: g("backend"),
            web,
            phone,
            parity: parity.into(),
        });
    }
    Ok(Parity {
        family: family.into(),
        repo: repo_name,
        features: rows.len(),
        same,
        web_ahead: wa,
        phone_ahead: pa,
        rows,
    })
}
