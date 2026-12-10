//! A write that is read back, and the archived-repo guard every writing or scoring verb asks first.
use crate::domain::actionlog::sha256_hex;
use crate::error::{AppError, Result};
use crate::governance::ARCHIVED_PREFIX;
use crate::store::Store;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The names of the archived repos of an open store.
pub fn archived_names(store: &Store) -> Result<BTreeSet<String>> {
    Ok(store.meta_with_prefix(ARCHIVED_PREFIX)?.into_iter().map(|(k, _)| k[ARCHIVED_PREFIX.len()..].to_string()).collect())
}

/// `repo_archived` for a verb that would write to or score an archived repo.
pub fn refuse_if_archived(store: &Store, repo: &str) -> Result<()> {
    if store.meta_get(&format!("{ARCHIVED_PREFIX}{repo}"))?.is_some() {
        return Err(AppError::structured(
            "repo_archived",
            format!("{repo} is archived; it is read only through history (`claims --repo`, `decisions --repo`)"),
            Some(format!("`comparegraph restore {repo} --by <who> --apply` brings it back")),
            Some(json!({ "repo": repo })),
        ));
    }
    Ok(())
}

/// Write `bytes` to `path` through a temp file, fsync, rename, then re-read and compare the sha256.
pub fn write_verified(path: &Path, bytes: &[u8]) -> Result<String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| AppError::Io(dir.to_path_buf(), e))?;
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    let mut f = std::fs::File::create(&tmp).map_err(|e| AppError::Io(tmp.clone(), e))?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| AppError::Io(tmp.clone(), e))?;
    std::fs::rename(&tmp, path).map_err(|e| AppError::Io(path.to_path_buf(), e))?;
    let back = std::fs::read(path).map_err(|e| AppError::Io(path.to_path_buf(), e))?;
    let want = sha256_hex(bytes);
    if sha256_hex(&back) != want {
        return Err(AppError::check_failed_hint(format!("{} did not read back as written", path.display()), "nothing was flagged; retry"));
    }
    Ok(want)
}
