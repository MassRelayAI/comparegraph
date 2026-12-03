use crate::domain::{
    content_hash, Edge, EdgeKind, Limitation, Node, NodeId, NodeKind, RepoId, Run, RunId, RunStatus,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

mod safety;
pub use safety::{file_row_counts, quick_check, CacheVersion, LocationCheckRow, COUNTED, NON_REBUILDABLE};

const SCHEMA: &str = include_str!("schema.sql");
pub const SCHEMA_VERSION: i64 = 1;
/// The page cache of every connection, in KiB (`PRAGMA cache_size = -N`): 64 MiB instead of SQLite's 2 MiB default,
/// for a store of several GB (stack review item 8). Per connection; nothing is stored in the file.
pub const CACHE_SIZE_KIB: i64 = -65_536;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot use {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot open {path}: {source}")]
    Open {
        path: PathBuf,
        #[source]
        source: rusqlite::Error,
    },
    #[error("sqlite: {0}")]
    Sqlite(rusqlite::Error),
    /// SQLite's busy timeout (`--wait` / `COMPAREGRAPH_WAIT`) ran out while another connection held the write lock.
    #[error("{}", locked_message(*.waited_secs, .holders))]
    Locked { waited_secs: u64, holders: String },
    /// SQLITE_BUSY_SNAPSHOT: a transaction that read, then wrote, found the store changed under it. SQLite fails at
    /// once here (no wait can help), so the message must not claim a timeout.
    #[error("the store changed under this read-then-write transaction (snapshot conflict, no wait was possible); retry the command")]
    LockedSnapshot,
    #[error("schema: {0}")]
    Schema(String),
    #[error("{0}")]
    NotFound(String),
}
pub type Result<T> = std::result::Result<T, StoreError>;
impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        if is_snapshot_conflict(&e) {
            StoreError::LockedSnapshot
        } else if is_busy(&e) {
            locked()
        } else {
            StoreError::Sqlite(e)
        }
    }
}

/// The busy timeout when neither `--wait` (which sets the env) nor `COMPAREGRAPH_WAIT` is given. Long enough for a
/// concurrent claim batch or build to commit; the old fixed 5 s made writers fail under 3-5 concurrent agents.
pub const DEFAULT_WAIT_SECS: u64 = 30;
/// Seconds a writer waits for the store lock: `COMPAREGRAPH_WAIT` (set by `--wait`), else [`DEFAULT_WAIT_SECS`].
/// Clamped to [`MAX_WAIT_SECS`] (rusqlite panics on a busy timeout past i32 milliseconds); a malformed value falls back
/// to the default here, and the CLI refuses it before any store is opened ([`wait_env`]).
pub fn wait_secs() -> u64 {
    wait_env().ok().flatten().unwrap_or(DEFAULT_WAIT_SECS).min(MAX_WAIT_SECS)
}
/// The longest `--wait` / `COMPAREGRAPH_WAIT` accepted: an hour.
pub const MAX_WAIT_SECS: u64 = 3600;
/// `COMPAREGRAPH_WAIT` as given: `Ok(None)` when unset, `Err` naming the value when it is not a whole number of seconds.
pub fn wait_env() -> std::result::Result<Option<u64>, String> {
    match std::env::var("COMPAREGRAPH_WAIT") {
        Err(_) => Ok(None),
        Ok(v) => v.trim().parse().map(Some).map_err(|_| {
            format!("COMPAREGRAPH_WAIT={v:?} is not a whole number of seconds (0..={MAX_WAIT_SECS})")
        }),
    }
}
fn locked_message(waited_secs: u64, holders: &str) -> String {
    if waited_secs == 0 {
        format!("the store lock is held and --wait is 0, so this did not wait ({holders}); retry, or raise --wait / COMPAREGRAPH_WAIT")
    } else {
        format!("timed out after {waited_secs} s waiting for the store lock ({holders}); retry, or raise --wait / COMPAREGRAPH_WAIT")
    }
}
/// SQLITE_BUSY_SNAPSHOT (extended code 517): returned immediately, never after a wait.
fn is_snapshot_conflict(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.extended_code == 517)
}
fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}
/// The `.comparegraph` dir of the store this process opened last: the lock error names who else has it open.
static LAST_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
static OPEN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn locked() -> StoreError {
    let dir = LAST_DIR.lock().ok().and_then(|d| d.clone());
    StoreError::Locked {
        waited_secs: wait_secs(),
        holders: dir.map_or_else(|| "holder unknown".into(), |d| describe_holders(&d)),
    }
}
/// The other comparegraph processes that have this store open, from their `holders/` notes; a dead pid's note is
/// removed. SQLite does not record which connection holds the write lock, so this lists candidates, never a guess.
fn describe_holders(dir: &Path) -> String {
    let found = live_holders(dir);
    if found.is_empty() {
        "holder unknown: no other comparegraph process has the store open, so another program holds it".into()
    } else {
        format!("store open in: {}; sqlite does not say which of them holds the lock", found.join(", "))
    }
}
/// The other live comparegraph processes with a holder note in `dir/holders` (`<verb> (pid N)`), sorted; a dead pid's
/// note is removed.
fn live_holders(dir: &Path) -> Vec<String> {
    let me = std::process::id();
    let mut found: Vec<String> = std::fs::read_dir(dir.join("holders"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_string_lossy().split('-').next()?.parse().ok()?;
            if pid == me {
                return None;
            }
            if !pid_alive(pid) {
                let _ = std::fs::remove_file(e.path());
                return None;
            }
            let verb = std::fs::read_to_string(e.path()).ok()?;
            Some(format!("{} (pid {pid})", verb.trim()))
        })
        .collect();
    found.sort();
    found.dedup();
    found
}
/// Leave a note naming this process and verb in `dir/holders`, so a writer that times out can say who has the store open.
fn holder_note(dir: &Path) -> Option<PathBuf> {
    let verb = std::env::var("COMPAREGRAPH_VERB").unwrap_or_else(|_| "comparegraph".into());
    let seq = OPEN_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let h = dir.join("holders").join(format!("{}-{seq}", std::process::id()));
    (std::fs::create_dir_all(h.parent().unwrap()).is_ok() && std::fs::write(&h, verb).is_ok()).then_some(h)
}
#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    // signal 0 probes existence only; EPERM still means the process exists
    // SAFETY: kill with signal 0 sends nothing and touches no memory
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}
#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}

/// Columns added after a table first shipped (SCHEMA_VERSION stays 1): (table, column, declaration, the value a store
/// that cannot be migrated reads). They are not in schema.sql, so a fresh store gains them here too.
const ADDED_COLUMNS: &[(&str, &str, &str, &str)] = &[
    // Plan 8 lane C
    ("feature", "synonyms", "TEXT NOT NULL DEFAULT ''", "''"),
    // family snapshot
    ("family", "definition_hash", "TEXT NOT NULL DEFAULT ''", "''"),
    ("family", "source_path", "TEXT NOT NULL DEFAULT ''", "''"),
    // field run 2026-11-07 items 6 and 7: a repo's notes and default subset, a run's subset
    ("repo", "source_commit", "TEXT", "NULL"),
    ("repo", "moved_to", "TEXT", "NULL"),
    ("repo", "include_json", "TEXT NOT NULL DEFAULT '[]'", "'[]'"),
    ("repo", "exclude_json", "TEXT NOT NULL DEFAULT '[]'", "'[]'"),
    ("run", "include_json", "TEXT NOT NULL DEFAULT '[]'", "'[]'"),
    ("run", "exclude_json", "TEXT NOT NULL DEFAULT '[]'", "'[]'"),
    // the git head (short) of the clone the run read; `claim --at-commit` is checked against it
    ("run", "head", "TEXT", "NULL"),
    // CG-1 (D451): how a head that the build did not record came to be (`equivalent-by-hash`, by `backfill-head`); NULL when the build recorded it
    ("run", "head_source", "TEXT", "NULL"),
    // CG-BR1: a run built from a git ref (`build --ref`): the ref as given and the commit it named; NULL on a head run
    ("run", "ref", "TEXT", "NULL"),
    ("run", "ref_commit", "TEXT", "NULL"),
    // the run an incremental build took its previous graph from (None: a full build)
    ("run", "incremental_from", "INTEGER", "NULL"),
    // why an incremental build resolved everything again (the `incremental_fallback` limitation's detail), if it did
    ("run", "incremental_fallback", "TEXT", "NULL"),
    // CG-REFGC: a branch verdict (`decide --ref`) names its ref and commit by value, never a run id, so it outlives `gc --refs`
    ("decision", "ref", "TEXT", "NULL"),
    ("decision", "ref_commit", "TEXT", "NULL"),
    ("decision", "bundle", "TEXT", "NULL"),
    ("decision", "summary_json", "TEXT", "NULL"),
    // field-run asks 7, 15 and 5: `claim --at-commit`, `out_of_subset`, and `reach` with its path and note
    // surface tag and layer (founder 2026-12-03): real|sample|mockup|missing, backend|web|phone; NULL on every older claim
    ("claim", "surface", "TEXT", "NULL"),
    ("claim", "layer", "TEXT", "NULL"),
    ("claim", "at_commit", "TEXT", "NULL"),
    ("claim", "out_of_subset", "TEXT", "NULL"),
    ("claim", "reach", "TEXT", "NULL"),
    ("claim", "reach_path", "TEXT", "NULL"),
    ("claim", "reach_note", "TEXT", "NULL"),
];
fn table_columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(&format!("PRAGMA main.table_info({table})"))?;
    let names = st.query_map([], |r| r.get::<_, String>(1))?.collect();
    names
}
/// The `IF NOT EXISTS` objects schema.sql declares (tables, indexes, triggers).
fn schema_objects() -> Vec<&'static str> {
    SCHEMA
        .split("IF NOT EXISTS")
        .skip(1)
        .filter_map(|rest| rest.split(|c: char| !(c.is_alphanumeric() || c == '_')).find(|w| !w.is_empty()))
        .collect()
}
/// True when this store lacks an object of schema.sql, an added column, or its schema_version row. Checked without a
/// lock, so an up-to-date store (every open after the first) never takes the write lock here.
fn needs_migration(conn: &Connection) -> rusqlite::Result<bool> {
    let mut st = conn.prepare("SELECT name FROM main.sqlite_master")?;
    let present: std::collections::HashSet<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    if schema_objects().iter().any(|o| !present.contains(*o)) {
        return Ok(true);
    }
    for (table, col, _, _) in ADDED_COLUMNS {
        if !table_columns(conn, table)?.iter().any(|n| n == col) {
            return Ok(true);
        }
    }
    if !old_delete_triggers(conn)?.is_empty() {
        return Ok(true);
    }
    let v: Option<String> = conn
        .query_row("SELECT value FROM main.meta WHERE key = 'schema_version'", [], |r| r.get(0))
        .optional()?;
    Ok(v.is_none())
}
/// The delete triggers an older binary created without the ref-run exception (CG-REFGC ruling): replaced once, on a writer's open.
fn old_delete_triggers(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT name FROM main.sqlite_master WHERE type='trigger' AND name IN ('node_no_delete','edge_no_delete','community_no_delete','community_member_no_delete') AND sql NOT LIKE '%ref IS NOT NULL%'",
    )?;
    let v = st.query_map([], |r| r.get(0))?.collect();
    v
}
/// The schema.sql objects, the added columns and the schema_version row, under BEGIN IMMEDIATE: concurrent openers
/// of an old store wait on the busy timeout, then find the columns present. A `duplicate column name` (another
/// opener added it between the check and the ALTER) counts as already migrated.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| {
        for t in old_delete_triggers(conn)? {
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS {t};"))?;
        }
        conn.execute_batch(SCHEMA)?;
        for (table, col, ty, _) in ADDED_COLUMNS {
            if table_columns(conn, table)?.iter().any(|n| n == col) {
                continue;
            }
            match conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {ty}")) {
                Err(e) if e.to_string().contains("duplicate column name") => {}
                other => other?,
            }
        }
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_version', ?1)",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    })();
    match res {
        Ok(()) => conn.execute_batch("COMMIT"),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}
/// A read-only store that predates an added column: a temp view per such table, named as the table (SQLite resolves
/// `temp` before `main`), adds each missing column with its default. Nothing in the store file is written.
fn shadow_missing_columns(conn: &Connection) -> rusqlite::Result<()> {
    let mut tables: Vec<&str> = ADDED_COLUMNS.iter().map(|c| c.0).collect();
    tables.dedup();
    for table in tables {
        let have = table_columns(conn, table)?;
        if have.is_empty() {
            continue;
        }
        let extra: Vec<String> = ADDED_COLUMNS
            .iter()
            .filter(|(t, c, _, _)| *t == table && !have.iter().any(|n| n == c))
            .map(|(_, c, _, d)| format!(", {d} AS {c}"))
            .collect();
        if !extra.is_empty() {
            conn.execute_batch(&format!("CREATE TEMP VIEW {table} AS SELECT *{} FROM main.{table}", extra.concat()))?;
        }
    }
    Ok(())
}
/// Refuses a store whose schema_version this binary does not know; a store without one (fresh) passes.
fn check_schema_version(conn: &Connection, path: &Path) -> Result<()> {
    let has_meta = conn
        .query_row("SELECT 1 FROM main.sqlite_master WHERE type = 'table' AND name = 'meta'", [], |_| Ok(()))
        .optional()?
        .is_some();
    if !has_meta {
        return Ok(());
    }
    let existing: Option<String> = conn
        .query_row("SELECT value FROM main.meta WHERE key = 'schema_version'", [], |r| r.get(0))
        .optional()?;
    match existing.as_deref().map(|v| v.parse::<i64>()) {
        None => Ok(()),
        Some(Ok(v)) if v == SCHEMA_VERSION => Ok(()),
        Some(other) => Err(StoreError::Schema(format!(
            "{} has schema_version {:?}, this binary needs {}",
            path.display(),
            other,
            SCHEMA_VERSION
        ))),
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct CommunityRow {
    /// 0 until stored
    pub id: i64,
    pub label: String,
    pub keywords: Vec<String>,
    pub cohesion: Option<f64>,
    pub members: Vec<NodeId>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RepoRow {
    pub id: Option<RepoId>,
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
    pub head: Option<String>,
    pub licence: Option<String>,
    pub lane: String,
    pub role: String,
    pub category: Option<String>,
    pub stars: Option<i64>,
    pub added_at: String,
    /// `add --source-commit`: the upstream commit an export was taken from (a fresh `git init` of it has no head)
    #[serde(default)]
    pub source_commit: Option<String>,
    /// `add --moved-to`: where this project's core now lives (a registered repo name or a URL); a note, never followed
    #[serde(default)]
    pub moved_to: Option<String>,
    /// `add --include/--exclude`: the default subset `build` reads when it is given none of its own
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}
impl RepoRow {
    pub fn new(name: &str, path: &str) -> Self {
        Self {
            id: None,
            name: name.into(),
            path: path.into(),
            remote: None,
            head: None,
            licence: None,
            lane: "study".into(),
            role: "comparator".into(),
            category: None,
            stars: None,
            added_at: now_iso(),
            source_commit: None,
            moved_to: None,
            include: vec![],
            exclude: vec![],
        }
    }
}
pub fn now_iso() -> String {
    // seconds since epoch rendered as an RFC 3339 UTC string without a chrono dependency
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // civil-from-days (Howard Hinnant), valid for the years we care about
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[derive(Debug)]
pub struct Store {
    conn: Connection,
    path: PathBuf,
    /// this open's note in `.comparegraph/holders/` (`<pid>-<seq>`, content = the verb); removed on drop
    holder: Option<PathBuf>,
    /// opened by a write verb (`Store::open`): `PRAGMA optimize` runs on close (never for a read verb, whose bytes stay)
    writer: bool,
}
impl Drop for Store {
    fn drop(&mut self) {
        if self.writer {
            // bounded (analysis_limit) and never waiting for a lock another connection holds
            let _ = self.conn.busy_timeout(std::time::Duration::ZERO);
            let _ = self.conn.execute_batch("PRAGMA analysis_limit = 400; PRAGMA optimize;");
        }
        if let Some(h) = &self.holder {
            let _ = std::fs::remove_file(h);
        }
    }
}

impl Store {
    /// A cache read failure is a miss, never an error: the cache is an optimisation.
    pub fn parse_cache_get(&self, hash: &str, language: &str, version: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT payload FROM parse_cache WHERE file_hash = ?1 AND language = ?2 AND provider_version = ?3",
                params![hash, language, version],
                |r| r.get(0),
            )
            .ok()
    }
    pub fn parse_cache_put_many(&self, entries: &[(String, String, String, Vec<u8>)]) {
        let Ok(tx) = self.conn.unchecked_transaction() else {
            return;
        };
        for (h, l, v, b) in entries {
            let _ = tx.execute(
                "INSERT OR REPLACE INTO parse_cache(file_hash, language, provider_version, payload) VALUES (?1, ?2, ?3, ?4)",
                params![h, l, v, b],
            );
        }
        let _ = tx.commit();
    }
    /// Open a store that must already exist; never creates `.comparegraph`. Read verbs use this.
    pub fn open_existing(root: &Path) -> Result<Store> {
        if !root.join(".comparegraph").join("comparegraph.db").is_file() {
            return Err(StoreError::NotFound(format!(
                "no workspace at {} — run `comparegraph add` first",
                root.join(".comparegraph").display()
            )));
        }
        Store::open_as(root, true)
    }
    pub fn open(root: &Path) -> Result<Store> {
        Store::open_as(root, false)
    }
    /// The store for a dry run: never created, never migrated. A missing store, or one that predates this binary's columns,
    /// is refused naming the step, so a dry run writes nothing (the rollback covers only rows, not a migration).
    pub fn open_for_dry_run(root: &Path) -> Result<Store> {
        let path = root.join(".comparegraph").join("comparegraph.db");
        if !path.is_file() {
            return Err(StoreError::NotFound(format!(
                "store missing: no workspace at {}; a dry run does not create one, run `comparegraph add` first",
                root.join(".comparegraph").display()
            )));
        }
        {
            let open_err = |source| StoreError::Open { path: path.clone(), source };
            let c = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(open_err)?;
            if needs_migration(&c).map_err(open_err)? {
                return Err(StoreError::Schema(format!(
                    "store needs migration: {} predates columns this binary adds, and a dry run does not migrate; run any writing verb once (a claim, a build) first",
                    path.display()
                )));
            }
        }
        Store::open(root)
    }
    /// `reader`: a read verb, which still opens a read-only store that would need migrating (see `shadow_missing_columns`).
    fn open_as(root: &Path, reader: bool) -> Result<Store> {
        let dir = root.join(".comparegraph");
        std::fs::create_dir_all(&dir).map_err(|e| StoreError::Io {
            path: dir.clone(),
            source: e,
        })?;
        let path = dir.join("comparegraph.db");
        if let Ok(mut d) = LAST_DIR.lock() {
            *d = Some(dir.clone());
        }
        let open_err = |source: rusqlite::Error| {
            if is_busy(&source) {
                locked()
            } else {
                StoreError::Open {
                    path: path.clone(),
                    source,
                }
            }
        };
        let conn = Connection::open(&path).map_err(open_err)?;
        // the busy timeout first, so every statement below (and every write after) waits for a held lock
        conn.busy_timeout(std::time::Duration::from_secs(wait_secs()))
            .map_err(open_err)?;
        let read_only = conn.is_readonly(rusqlite::MAIN_DB).map_err(open_err)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;").map_err(open_err)?;
        if !read_only {
            // NORMAL is the standard pairing with WAL: a commit may be lost on power loss, never the store (review item 8)
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;").map_err(open_err)?;
        }
        conn.execute_batch(&format!("PRAGMA cache_size = {CACHE_SIZE_KIB};")).map_err(open_err)?;
        // a store this binary cannot read is refused before anything in it is changed
        check_schema_version(&conn, &path)?;
        if needs_migration(&conn).map_err(open_err)? {
            if read_only {
                if !reader {
                    return Err(StoreError::Schema(format!(
                        "{} is read-only and predates columns this binary adds, so a writer cannot use it; \
                         make it writable (a read verb still answers from it)",
                        path.display()
                    )));
                }
                // read verbs still answer: the missing columns read as their defaults through temp views
                shadow_missing_columns(&conn).map_err(open_err)?;
            } else {
                migrate(&conn).map_err(open_err)?;
                check_schema_version(&conn, &path)?;
            }
        }
        let holder = holder_note(&dir);
        Ok(Store { conn, path, holder, writer: !reader && !read_only })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn conn(&self) -> &Connection {
        &self.conn
    }
    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get::<_, String>(0),
            )?
            .parse()
            .unwrap_or(0))
    }

    // ---- repo ----
    pub fn insert_repo(&self, r: &RepoRow) -> Result<RepoId> {
        self.conn.execute("INSERT INTO repo(name, path, remote, head, licence, lane, role, category, stars, added_at, source_commit, moved_to, include_json, exclude_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![r.name, r.path, r.remote, r.head, r.licence, r.lane, r.role, r.category, r.stars, r.added_at, r.source_commit, r.moved_to,
                serde_json::to_string(&r.include).unwrap(), serde_json::to_string(&r.exclude).unwrap()])?;
        Ok(RepoId(self.conn.last_insert_rowid()))
    }
    pub fn repo_by_name(&self, name: &str) -> Result<Option<RepoRow>> {
        Ok(self.conn.query_row("SELECT id,name,path,remote,head,licence,lane,role,category,stars,added_at,source_commit,moved_to,include_json,exclude_json FROM repo WHERE name=?1", params![name], row_to_repo).optional()?)
    }
    /// Re-point a registered repo at another checkout (path and head only; claims, runs and the rest of the row stay).
    pub fn set_repo_path(&self, id: RepoId, path: &str, head: Option<&str>, role: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE repo SET path=?2, head=?3, role=COALESCE(?4, role) WHERE id=?1", params![id.0, path, head, role])?;
        Ok(())
    }
    /// Set a registered repo's licence and lane (`add --replace --licence/--lane/--licence-from`).
    pub fn set_repo_licence_lane(&self, id: RepoId, licence: Option<&str>, lane: &str) -> Result<()> {
        self.conn.execute("UPDATE repo SET licence=?2, lane=?3 WHERE id=?1", params![id.0, licence, lane])?;
        Ok(())
    }
    /// Set a registered repo's notes and default subset (`add` with `--source-commit/--moved-to/--include/--exclude`).
    pub fn set_repo_notes(&self, id: RepoId, source_commit: Option<&str>, moved_to: Option<&str>, include: &[String], exclude: &[String]) -> Result<()> {
        self.conn.execute(
            "UPDATE repo SET source_commit=?2, moved_to=?3, include_json=?4, exclude_json=?5 WHERE id=?1",
            params![id.0, source_commit, moved_to, serde_json::to_string(include).unwrap(), serde_json::to_string(exclude).unwrap()],
        )?;
        Ok(())
    }
    pub fn repos(&self) -> Result<Vec<RepoRow>> {
        let mut st = self.conn.prepare("SELECT id,name,path,remote,head,licence,lane,role,category,stars,added_at,source_commit,moved_to,include_json,exclude_json FROM repo ORDER BY name")?;
        let rows = st
            .query_map([], row_to_repo)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---- run ----
    pub fn insert_run(&self, run: &Run) -> Result<RunId> {
        let id = self.next_id_past_hwm("run")?;
        self.conn.execute("INSERT INTO run(id, repo_id, provider, provider_version, started_at, seconds, status, limitations_json, store_hash) VALUES (?9,?1,?2,?3,?4,?5,?6,?7,?8)",
            params![run.repo.0, run.provider, run.provider_version, run.started_at, run.seconds, run.status.as_str(), serde_json::to_string(&run.limitations).unwrap(), run.store_hash, id])?;
        Ok(RunId(self.conn.last_insert_rowid()))
    }
    /// `gc --refs` removes the newest rows of `run` and `node`, and SQLite (`INTEGER PRIMARY KEY`, no AUTOINCREMENT) would hand
    /// their ids out again. It records the highest id it removed (`meta id_hwm:<table>`); the next insert takes the id after it
    /// (None: the usual next rowid). A meta row, not a schema change (AUTOINCREMENT would rebuild both tables).
    pub fn next_id_past_hwm(&self, table: &str) -> Result<Option<i64>> {
        let Some(hwm) = self.meta_get(&format!("id_hwm:{table}"))?.and_then(|v| v.parse::<i64>().ok()) else {
            return Ok(None);
        };
        let max: i64 = self.conn.query_row(&format!("SELECT COALESCE(MAX(id), 0) FROM {table}"), [], |r| r.get(0))?;
        Ok((max < hwm).then_some(hwm + 1))
    }
    /// Raise the high-water mark of `table` to `to` when it is lower (a restored store takes back the marks of ids handed out
    /// after its backup: `governance::adopt_file_head`, `restore-store`).
    pub fn raise_id_hwm(&self, table: &str, to: i64) -> Result<()> {
        let key = format!("id_hwm:{table}");
        let old = self.meta_get(&key)?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if to > old {
            self.meta_set(&key, &to.to_string())?;
        }
        Ok(())
    }
    /// Raise the high-water mark of `table` to its current largest id (before rows are removed).
    pub fn record_id_hwm(&self, table: &str) -> Result<()> {
        let max: i64 = self.conn.query_row(&format!("SELECT COALESCE(MAX(id), 0) FROM {table}"), [], |r| r.get(0))?;
        let key = format!("id_hwm:{table}");
        let old = self.meta_get(&key)?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if max > old {
            self.meta_set(&key, &max.to_string())?;
        }
        Ok(())
    }
    pub fn finish_run(
        &self,
        id: RunId,
        status: RunStatus,
        seconds: f64,
        limitations: &[Limitation],
        store_hash: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE run SET status=?2, seconds=?3, limitations_json=?4, store_hash=?5 WHERE id=?1",
            params![
                id.0,
                status.as_str(),
                seconds,
                serde_json::to_string(limitations).unwrap(),
                store_hash
            ],
        )?;
        Ok(())
    }
    /// Replace a finished run's limitations (the multi-provider build adds its agreement rows this way); nothing else changes.
    pub fn set_run_limitations(&self, id: RunId, limitations: &[Limitation]) -> Result<()> {
        self.conn.execute(
            "UPDATE run SET limitations_json=?2 WHERE id=?1",
            params![id.0, serde_json::to_string(limitations).unwrap()],
        )?;
        Ok(())
    }
    /// Record the file subset (`--include/--exclude` globs) a run read; written once, before the run is parsed.
    pub fn set_run_subset(&self, id: RunId, include: &[String], exclude: &[String]) -> Result<()> {
        self.conn.execute(
            "UPDATE run SET include_json=?2, exclude_json=?3 WHERE id=?1",
            params![id.0, serde_json::to_string(include).unwrap(), serde_json::to_string(exclude).unwrap()],
        )?;
        Ok(())
    }
    /// Record the git head (short) of the clone a run read; a reused run takes the head of the build that reused it.
    pub fn set_run_head(&self, id: RunId, head: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE run SET head=?2 WHERE id=?1", params![id.0, head])?;
        Ok(())
    }
    /// The git head a run read; None for a clone with no git head and for every run before the column.
    pub fn run_head(&self, id: RunId) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT head FROM run WHERE id=?1", params![id.0], |r| r.get(0))?)
    }
    /// The (include, exclude) globs a run read; both empty for a run of the whole clone (and for every run before the columns).
    pub fn run_subset(&self, id: RunId) -> Result<(Vec<String>, Vec<String>)> {
        let (i, e): (String, String) = self.conn.query_row(
            "SELECT include_json, exclude_json FROM run WHERE id=?1",
            params![id.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((serde_json::from_str(&i).unwrap_or_default(), serde_json::from_str(&e).unwrap_or_default()))
    }
    pub fn run(&self, id: RunId) -> Result<Option<Run>> {
        Ok(self.conn.query_row("SELECT id,repo_id,provider,provider_version,started_at,seconds,status,limitations_json,store_hash FROM run WHERE id=?1", params![id.0], row_to_run).optional()?)
    }
    /// The latest run of a repo at its head (a run built from a ref, `build --ref`, is never this one).
    pub fn latest_run(&self, repo: RepoId) -> Result<Option<Run>> {
        Ok(self.conn.query_row(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND ref IS NULL ORDER BY id DESC LIMIT 1"), params![repo.0], row_to_run).optional()?)
    }
    /// The latest done run the read verbs answer from: the head run, or, when `--ref` is set for this call (`with_run_ref`),
    /// the latest done run built from that ref (its name as given to `build --ref`, or a commit prefix).
    pub fn latest_done_run(&self, repo: RepoId) -> Result<Option<Run>> {
        match run_ref() {
            None => Ok(self.conn.query_row(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND ref IS NULL ORDER BY id DESC LIMIT 1"), params![repo.0], row_to_run).optional()?),
            Some(r) => Ok(self
                .conn
                .query_row(
                    &format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND ref IS NOT NULL AND (ref=?2 OR (length(?2) >= 7 AND substr(ref_commit, 1, length(?2)) = ?2)) ORDER BY id DESC LIMIT 1"),
                    params![repo.0, r],
                    row_to_run,
                )
                .optional()?),
        }
    }
    /// The latest done head run of one provider at any version.
    pub fn latest_done_run_by_provider(&self, repo: RepoId, provider: &str) -> Result<Option<Run>> {
        Ok(self.conn.query_row(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND provider=?2 AND ref IS NULL ORDER BY id DESC LIMIT 1"), params![repo.0, provider], row_to_run).optional()?)
    }
    /// The latest done run of one provider at one version (a run of another provider in between does not hide it), among the
    /// runs of one ref (`None`: the head runs); `commit` narrows it to the runs that read exactly that commit.
    pub fn latest_done_run_of(&self, repo: RepoId, provider: &str, version: &str, git_ref: Option<&str>, commit: Option<&str>) -> Result<Option<Run>> {
        Ok(self.conn.query_row(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND provider=?2 AND provider_version=?3 AND ref IS ?4 AND (?5 IS NULL OR ref_commit=?5) ORDER BY id DESC LIMIT 1"), params![repo.0, provider, version, git_ref, commit], row_to_run).optional()?)
    }
    /// The latest `limit` done runs of one provider at one version, head and ref runs alike, newest first.
    pub fn done_runs_of(&self, repo: RepoId, provider: &str, version: &str, limit: usize) -> Result<Vec<Run>> {
        let mut st = self.conn.prepare(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND provider=?2 AND provider_version=?3 ORDER BY id DESC LIMIT ?4"))?;
        let rows = st.query_map(params![repo.0, provider, version, limit as i64], row_to_run)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    /// Every done reference run that read exactly this commit (any name it was built under, any options), newest first.
    pub fn done_runs_at_commit(&self, repo: RepoId, commit: &str) -> Result<Vec<Run>> {
        let mut st = self.conn.prepare(&format!("SELECT {RUN_COLS} FROM run WHERE repo_id=?1 AND status='done' AND ref_commit=?2 AND provider='reference' ORDER BY id DESC"))?;
        let rows = st.query_map(params![repo.0, commit], row_to_run)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    /// Record the ref a run was built from and the commit it named.
    pub fn set_run_ref(&self, id: RunId, git_ref: Option<&str>, commit: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE run SET ref=?2, ref_commit=?3 WHERE id=?1", params![id.0, git_ref, commit])?;
        Ok(())
    }
    /// `(ref, ref_commit)` of a run; both None for a head run.
    pub fn run_ref(&self, id: RunId) -> Result<(Option<String>, Option<String>)> {
        Ok(self.conn.query_row("SELECT ref, ref_commit FROM run WHERE id=?1", params![id.0], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }
    /// Every done ref run with the time it started, newest first within a ref.
    pub fn ref_run_rows(&self, repo: RepoId) -> Result<Vec<RefRunRow>> {
        let mut st = self.conn.prepare("SELECT id, ref, COALESCE(ref_commit,''), started_at FROM run WHERE repo_id=?1 AND status='done' AND ref IS NOT NULL ORDER BY ref, id DESC")?;
        let rows = st.query_map(params![repo.0], |r| Ok(RefRunRow { id: r.get(0)?, git_ref: r.get(1)?, commit: r.get(2)?, started_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn set_run_incremental_fallback(&self, id: RunId, why: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE run SET incremental_fallback=?2 WHERE id=?1", params![id.0, why])?;
        Ok(())
    }
    pub fn set_run_incremental_from(&self, id: RunId, from: Option<i64>) -> Result<()> {
        self.conn.execute("UPDATE run SET incremental_from=?2 WHERE id=?1", params![id.0, from])?;
        Ok(())
    }
    pub fn run_incremental_from(&self, id: RunId) -> Result<Option<i64>> {
        Ok(self.conn.query_row("SELECT incremental_from FROM run WHERE id=?1", params![id.0], |r| r.get(0))?)
    }
    /// Every done run built from a ref: `(run id, ref, commit)`, sorted by ref then newest first.
    pub fn ref_runs(&self, repo: RepoId) -> Result<Vec<(i64, String, String)>> {
        let mut st = self.conn.prepare("SELECT id, ref, ref_commit FROM run WHERE repo_id=?1 AND status='done' AND ref IS NOT NULL ORDER BY ref, id DESC")?;
        let rows = st.query_map(params![repo.0], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<String>>(2)?.unwrap_or_default())))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // ---- nodes / edges ----
    pub fn insert_nodes(&self, repo: RepoId, run: RunId, nodes: &mut [Node]) -> Result<()> {
        let mut first_id = self.next_id_past_hwm("node")?;
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut st = tx.prepare("INSERT INTO node(id, repo_id, run_id, kind, name, qualified_name, path, line_start, line_end, content_hash, language, provider_ref) VALUES (?12,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?;
            let mut fts = tx.prepare(
                "INSERT INTO node_fts(rowid, name, qualified_name, path) VALUES (?1,?2,?3,?4)",
            )?;
            for n in nodes.iter_mut() {
                st.execute(params![
                    repo.0,
                    run.0,
                    n.kind.as_str(),
                    n.name,
                    n.qualified_name,
                    n.path,
                    n.line_start,
                    n.line_end,
                    n.content_hash,
                    n.language,
                    n.provider_ref,
                    first_id.take()
                ])?;
                let id = tx.last_insert_rowid();
                n.id = Some(NodeId(id));
                fts.execute(params![id, n.name, n.qualified_name, n.path])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn insert_edges(&self, repo: RepoId, run: RunId, edges: &[Edge]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut st = tx.prepare("INSERT INTO edge(repo_id, run_id, kind, source_node_id, target_node_id, confidence) VALUES (?1,?2,?3,?4,?5,?6)")?;
            for e in edges {
                st.execute(params![
                    repo.0,
                    run.0,
                    e.kind.as_str(),
                    e.source.0,
                    e.target.0,
                    e.confidence
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn nodes_of_run(&self, run: RunId) -> Result<Vec<Node>> {
        let mut st = self.conn.prepare("SELECT id,kind,name,qualified_name,path,line_start,line_end,content_hash,language,provider_ref FROM node WHERE run_id=?1 ORDER BY path, line_start, kind, qualified_name")?;
        let rows = st
            .query_map(params![run.0], |r| {
                Ok(Node {
                    id: Some(NodeId(r.get(0)?)),
                    kind: NodeKind::parse(&r.get::<_, String>(1)?).unwrap_or(NodeKind::Function),
                    name: r.get(2)?,
                    qualified_name: r.get(3)?,
                    path: r.get(4)?,
                    line_start: r.get(5)?,
                    line_end: r.get(6)?,
                    content_hash: r.get(7)?,
                    language: r.get(8)?,
                    provider_ref: r.get(9)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn edges_of_run(&self, run: RunId) -> Result<Vec<Edge>> {
        let mut st = self.conn.prepare("SELECT kind, source_node_id, target_node_id, confidence FROM edge WHERE run_id=?1 ORDER BY kind, source_node_id, target_node_id")?;
        let rows = st
            .query_map(params![run.0], |r| {
                Ok(Edge {
                    kind: EdgeKind::parse(&r.get::<_, String>(0)?).unwrap_or(EdgeKind::Calls),
                    source: NodeId(r.get(1)?),
                    target: NodeId(r.get(2)?),
                    confidence: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    // ---- communities ----
    pub fn insert_communities(
        &self,
        repo: RepoId,
        run: RunId,
        rows: &[CommunityRow],
    ) -> Result<Vec<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut ids = vec![];
        {
            let mut c = tx.prepare("INSERT INTO community(repo_id, run_id, label, keywords_json, cohesion, size) VALUES (?1,?2,?3,?4,?5,?6)")?;
            let mut m =
                tx.prepare("INSERT INTO community_member(community_id, node_id) VALUES (?1,?2)")?;
            for r in rows {
                c.execute(params![
                    repo.0,
                    run.0,
                    r.label,
                    serde_json::to_string(&r.keywords).unwrap_or_else(|_| "[]".into()),
                    r.cohesion,
                    r.members.len() as i64
                ])?;
                let id = tx.last_insert_rowid();
                for n in &r.members {
                    m.execute(params![id, n.0])?;
                }
                ids.push(id);
            }
        }
        tx.commit()?;
        Ok(ids)
    }
    pub fn communities_of_run(&self, run: RunId) -> Result<Vec<CommunityRow>> {
        let mut st = self.conn.prepare("SELECT id, label, keywords_json, cohesion FROM community WHERE run_id=?1 ORDER BY label, id")?;
        let mut rows = st
            .query_map(params![run.0], |r| {
                Ok(CommunityRow {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    keywords: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
                    cohesion: r.get(3)?,
                    members: vec![],
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut ms = self.conn.prepare(
            "SELECT node_id FROM community_member WHERE community_id=?1 ORDER BY node_id",
        )?;
        for r in rows.iter_mut() {
            r.members = ms
                .query_map(params![r.id], |x| Ok(NodeId(x.get(0)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
        }
        Ok(rows)
    }
    /// Deterministic digest of a run's graph: nodes by (path, line_start, kind, qualified_name, content_hash), edges by (kind, source qn, target qn).
    pub fn store_hash(&self, run: RunId) -> Result<String> {
        let nodes = self.nodes_of_run(run)?;
        let qn: std::collections::HashMap<NodeId, &str> = nodes
            .iter()
            .map(|n| (n.id.unwrap(), n.qualified_name.as_str()))
            .collect();
        let mut lines: Vec<String> = nodes
            .iter()
            .map(|n| {
                format!(
                    "N\t{}\t{}\t{}\t{}\t{}\t{}",
                    n.path,
                    n.line_start,
                    n.line_end,
                    n.kind.as_str(),
                    n.qualified_name,
                    n.content_hash
                )
            })
            .collect();
        lines.sort();
        let mut e: Vec<String> = self
            .edges_of_run(run)?
            .iter()
            .map(|e| {
                format!(
                    "E\t{}\t{}\t{}\t{:.3}",
                    e.kind.as_str(),
                    qn.get(&e.source).unwrap_or(&"?"),
                    qn.get(&e.target).unwrap_or(&"?"),
                    e.confidence
                )
            })
            .collect();
        e.sort();
        lines.extend(e);
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        Ok(content_hash(&refs))
    }
}

/// Re-root a stored clone path with `FROM=TO` pairs separated by `;` (`--root-map`, env `COMPAREGRAPH_ROOT_MAP`). A pair
/// applies only at a path boundary (`/a/b` maps `/a/b/c`, not `/a/bc`); the first pair that fits wins; the store is not written.
pub fn map_root(path: &str, map: &str) -> String {
    for pair in map.split(';').filter(|p| !p.is_empty()) {
        let Some((from, to)) = pair.split_once('=') else { continue };
        let from = from.trim_end_matches(['/', '\\']);
        if from.is_empty() {
            continue;
        }
        if let Some(rest) = path.strip_prefix(from) {
            if rest.is_empty() || rest.starts_with(['/', '\\']) {
                return format!("{}{rest}", to.trim_end_matches(['/', '\\']));
            }
        }
    }
    path.to_string()
}

fn row_to_repo(r: &rusqlite::Row<'_>) -> rusqlite::Result<RepoRow> {
    let path: String = r.get(2)?;
    let path = match std::env::var("COMPAREGRAPH_ROOT_MAP") {
        Ok(m) if !m.is_empty() => map_root(&path, &m),
        _ => path,
    };
    Ok(RepoRow {
        id: Some(RepoId(r.get(0)?)),
        name: r.get(1)?,
        path,
        remote: r.get(3)?,
        head: r.get(4)?,
        licence: r.get(5)?,
        lane: r.get(6)?,
        role: r.get(7)?,
        category: r.get(8)?,
        stars: r.get(9)?,
        added_at: r.get(10)?,
        source_commit: r.get(11)?,
        moved_to: r.get(12)?,
        include: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
        exclude: serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default(),
    })
}
#[derive(Debug, Clone)]
pub struct RefRunRow {
    pub id: i64,
    pub git_ref: String,
    pub commit: String,
    pub started_at: String,
}
const RUN_COLS: &str = "id,repo_id,provider,provider_version,started_at,seconds,status,limitations_json,store_hash";

thread_local! {
    static RUN_REF: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
/// The `--ref` of the call in flight on this thread, if any.
pub fn run_ref() -> Option<String> {
    RUN_REF.with(|c| c.borrow().clone())
}
/// Run `f` with the read verbs' run choice pinned to a ref (`None`: the head run, today's behaviour); restored after.
pub fn with_run_ref<T>(git_ref: Option<&str>, f: impl FnOnce() -> T) -> T {
    let prev = RUN_REF.with(|c| c.replace(git_ref.map(String::from)));
    let out = f();
    RUN_REF.with(|c| *c.borrow_mut() = prev);
    out
}

fn row_to_run(r: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let lim: String = r.get(7)?;
    Ok(Run {
        id: Some(RunId(r.get(0)?)),
        repo: RepoId(r.get(1)?),
        provider: r.get(2)?,
        provider_version: r.get(3)?,
        started_at: r.get(4)?,
        seconds: r.get(5)?,
        status: RunStatus::parse(&r.get::<_, String>(6)?).unwrap_or(RunStatus::Failed),
        limitations: serde_json::from_str(&lim).unwrap_or_default(),
        store_hash: r.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_added_column_is_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for (t, c, _, _) in super::ADDED_COLUMNS {
            assert!(seen.insert((t, c)), "{t}.{c} is listed twice in ADDED_COLUMNS");
        }
    }

    use super::*;
    use crate::domain::*;
    fn tmp() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        (d, s)
    }
    fn node(path: &str, qn: &str, ls: u32) -> Node {
        Node {
            id: None,
            kind: NodeKind::Function,
            name: qn.rsplit('.').next().unwrap().to_string(),
            qualified_name: qn.to_string(),
            path: path.to_string(),
            line_start: ls,
            line_end: ls + 2,
            content_hash: content_hash(&["a", "b", "c"]),
            language: "python".into(),
            provider_ref: None,
        }
    }
    #[test]
    fn open_creates_db_and_schema_version() {
        let (d, s) = tmp();
        assert!(d.path().join(".comparegraph/comparegraph.db").exists());
        assert_eq!(s.schema_version().unwrap(), 1);
        let again = Store::open(d.path()).unwrap();
        assert_eq!(again.schema_version().unwrap(), 1);
    }
    #[test]
    fn open_adds_the_edge_indexes_to_a_store_created_without_them() {
        let d = tempfile::tempdir().unwrap();
        // a v1 store as the earlier binary made it: the schema minus the two edge indexes
        let dir = d.path().join(".comparegraph");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let conn = Connection::open(dir.join("comparegraph.db")).unwrap();
            let old: String = SCHEMA.lines().filter(|l| !l.contains("idx_edge_src") && !l.contains("idx_edge_tgt")).collect::<Vec<_>>().join("\n");
            conn.execute_batch(&old).unwrap();
            conn.execute("INSERT INTO meta(key, value) VALUES ('schema_version', '1')", []).unwrap();
        }
        let names = |s: &Store| -> Vec<String> {
            let mut st = s.conn.prepare("SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_edge_%' ORDER BY name").unwrap();
            st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
        };
        {
            let raw = Connection::open(dir.join("comparegraph.db")).unwrap();
            let n: i64 = raw.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('idx_edge_src','idx_edge_tgt')", [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0, "the old store has neither index");
        }
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.schema_version().unwrap(), 1);
        assert_eq!(names(&s), vec!["idx_edge_run", "idx_edge_src", "idx_edge_tgt"]);
    }
    #[test]
    fn indexes_do_not_change_store_hash() {
        let (_d, s) = tmp();
        let repo = s.insert_repo(&RepoRow::new("r", "/abs/r")).unwrap();
        let run = s
            .insert_run(&Run { id: None, repo, provider: "reference".into(), provider_version: "0.1.0".into(), started_at: "2026-10-12T00:00:00Z".into(), seconds: 0.0, status: RunStatus::Running, limitations: vec![], store_hash: None })
            .unwrap();
        let mut a = vec![node("a.py", "a.f", 1), node("a.py", "a.g", 10)];
        s.insert_nodes(repo, run, &mut a).unwrap();
        s.insert_edges(repo, run, &[Edge { kind: EdgeKind::Calls, source: a[0].id.unwrap(), target: a[1].id.unwrap(), confidence: 1.0 }]).unwrap();
        let with = s.store_hash(run).unwrap();
        s.conn.execute_batch("DROP INDEX IF EXISTS idx_edge_src; DROP INDEX IF EXISTS idx_edge_tgt;").unwrap();
        assert_eq!(s.store_hash(run).unwrap(), with);
    }
    #[test]
    fn open_refuses_unwritable_root_with_path_in_error() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let err = Store::open(&file).unwrap_err().to_string();
        assert!(err.contains("not-a-dir"), "{err}");
    }
    #[test]
    fn repo_run_nodes_edges_round_trip_and_hash_is_order_independent() {
        let (_d, s) = tmp();
        let repo = s.insert_repo(&RepoRow::new("r", "/abs/r")).unwrap();
        let run = s
            .insert_run(&Run {
                id: None,
                repo,
                provider: "reference".into(),
                provider_version: "0.1.0".into(),
                started_at: "2026-10-12T00:00:00Z".into(),
                seconds: 0.0,
                status: RunStatus::Running,
                limitations: vec![],
                store_hash: None,
            })
            .unwrap();
        let mut a = vec![node("a.py", "a.f", 1), node("a.py", "a.g", 10)];
        s.insert_nodes(repo, run, &mut a).unwrap();
        assert!(a.iter().all(|n| n.id.is_some()));
        s.insert_edges(
            repo,
            run,
            &[Edge {
                kind: EdgeKind::Calls,
                source: a[0].id.unwrap(),
                target: a[1].id.unwrap(),
                confidence: 1.0,
            }],
        )
        .unwrap();
        let h1 = s.store_hash(run).unwrap();
        // a second run with the same content inserted in reverse order hashes the same
        let run2 = s
            .insert_run(&Run {
                id: None,
                repo,
                provider: "reference".into(),
                provider_version: "0.1.0".into(),
                started_at: "2026-10-12T00:00:01Z".into(),
                seconds: 0.0,
                status: RunStatus::Running,
                limitations: vec![],
                store_hash: None,
            })
            .unwrap();
        let mut b = vec![node("a.py", "a.g", 10), node("a.py", "a.f", 1)];
        s.insert_nodes(repo, run2, &mut b).unwrap();
        s.insert_edges(
            repo,
            run2,
            &[Edge {
                kind: EdgeKind::Calls,
                source: b[1].id.unwrap(),
                target: b[0].id.unwrap(),
                confidence: 1.0,
            }],
        )
        .unwrap();
        assert_eq!(h1, s.store_hash(run2).unwrap());
        s.finish_run(
            run2,
            RunStatus::Done,
            1.5,
            &[Limitation::new("x", "y")],
            Some(&h1),
        )
        .unwrap();
        let latest = s.latest_run(repo).unwrap().unwrap();
        assert_eq!(latest.id, Some(run2));
        assert_eq!(latest.status, RunStatus::Done);
        assert_eq!(latest.limitations[0].code, "x");
        assert_eq!(s.nodes_of_run(run2).unwrap().len(), 2);
        assert_eq!(s.edges_of_run(run2).unwrap().len(), 1);
    }
    #[test]
    fn open_error_in_a_read_only_dot_comparegraph_names_the_path() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(".comparegraph");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        // permission bits do not bind root: skip when a write still succeeds
        if std::fs::write(dir.join("probe"), b"x").is_ok() {
            return;
        }
        let err = Store::open(d.path()).unwrap_err().to_string();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            err.contains(".comparegraph") && err.contains("cannot open"),
            "{err}"
        );
    }
    #[test]
    fn evidence_tables_are_append_only_in_the_database() {
        let (_d, s) = tmp();
        let c = s.conn();
        c.execute_batch(
            "INSERT INTO repo(id,name,path,added_at) VALUES (1,'r','/x','t');
             INSERT INTO run(id,repo_id,provider,provider_version,started_at,status) VALUES (1,1,'p','1','t','done');
             INSERT INTO family(id,name,definition_path) VALUES (1,'f','/f');
             INSERT INTO feature(id,family_id,grp,slug,definition,counts_as_has,tier) VALUES (1,1,'g','s','d','c','basics');
             INSERT INTO claim(id,repo_id,feature_id,run_id,verdict,confidence,author,created_at) VALUES (1,1,1,1,'has','derived','me','t');
             INSERT INTO location(id,claim_id,path,line_start,line_end,content_hash,resolved_at) VALUES (1,1,'p',1,2,'h','t');",
        )
        .unwrap();
        for sql in [
            "UPDATE claim SET verdict='none'",
            "DELETE FROM claim",
            "DELETE FROM location",
            "UPDATE location SET line_end = 9",
        ] {
            let e = c.execute(sql, []).unwrap_err().to_string();
            assert!(e.contains("append-only"), "{sql}: {e}");
        }
        // the one permitted flip
        c.execute("UPDATE location SET stale = 1", []).unwrap();
        // run / feature stay writable
        c.execute("UPDATE run SET status='done'", []).unwrap();
        c.execute("UPDATE feature SET tier='retired'", []).unwrap();
    }
    #[test]
    fn schema_version_mismatch_is_refused() {
        let (d, s) = tmp();
        s.conn()
            .execute("UPDATE meta SET value='2' WHERE key='schema_version'", [])
            .unwrap();
        drop(s);
        let err = Store::open(d.path()).unwrap_err().to_string();
        assert!(err.contains("schema_version"), "{err}");
    }
    #[test]
    fn hash_changes_when_a_nodes_content_hash_changes() {
        let (_d, s) = tmp();
        let repo = s.insert_repo(&RepoRow::new("r", "/abs/r")).unwrap();
        let mk = || {
            s.insert_run(&Run {
                id: None,
                repo,
                provider: "reference".into(),
                provider_version: "0.1.0".into(),
                started_at: "2026-10-12T00:00:00Z".into(),
                seconds: 0.0,
                status: RunStatus::Running,
                limitations: vec![],
                store_hash: None,
            })
            .unwrap()
        };
        let (r1, r2) = (mk(), mk());
        let mut a = vec![node("a.py", "a.f", 1)];
        let mut b = vec![node("a.py", "a.f", 1)];
        b[0].content_hash = content_hash(&["different"]);
        s.insert_nodes(repo, r1, &mut a).unwrap();
        s.insert_nodes(repo, r2, &mut b).unwrap();
        assert_ne!(s.store_hash(r1).unwrap(), s.store_hash(r2).unwrap());
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FamilyRow {
    pub id: i64,
    pub name: String,
    pub definition_path: String,
    pub description: String,
    /// lowercase hex sha256 of the imported `rows.md` text (empty for a store imported before snapshots)
    pub definition_hash: String,
    /// the directory the pack was imported from (informational)
    pub source_path: String,
}
/// A feature row; `slug` holds the full pack id `<group>.<slug>`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FeatureRow {
    pub id: i64,
    pub family: String,
    pub grp: String,
    pub slug: String,
    pub title: String,
    pub definition: String,
    pub counts_as_has: String,
    pub tier: String,
    pub weight: i64,
    /// comma-separated words the pack author says also name the feature (empty when none)
    pub synonyms: String,
}
impl FeatureRow {
    /// The pack id, `<group>.<slug>`.
    pub fn key(&self) -> String {
        self.slug.clone()
    }
}
/// What a pack row contributes to the `feature` table (`id` is the full `<group>.<slug>`).
pub struct FeatureInput<'a> {
    pub id: &'a str,
    pub grp: &'a str,
    pub title: &'a str,
    pub definition: &'a str,
    pub counts_as_has: &'a str,
    pub tier: &'a str,
    pub weight: i64,
    pub synonyms: &'a str,
}

fn family_row(r: &rusqlite::Row) -> rusqlite::Result<FamilyRow> {
    Ok(FamilyRow {
        id: r.get(0)?,
        name: r.get(1)?,
        definition_path: r.get(2)?,
        description: r.get(3)?,
        definition_hash: r.get(4)?,
        source_path: r.get(5)?,
    })
}

impl Store {
    pub fn upsert_family(
        &self,
        name: &str,
        definition_path: &str,
        description: &str,
        definition_hash: &str,
        source_path: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO family(name, definition_path, description, definition_hash, source_path) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(name) DO UPDATE SET definition_path = excluded.definition_path, description = excluded.description, \
             definition_hash = excluded.definition_hash, source_path = excluded.source_path",
            params![name, definition_path, description, definition_hash, source_path],
        )?;
        Ok(self.conn.query_row(
            "SELECT id FROM family WHERE name = ?1",
            params![name],
            |r| r.get(0),
        )?)
    }
    pub fn family_by_name(&self, name: &str) -> Result<Option<FamilyRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, definition_path, description, definition_hash, source_path FROM family WHERE name = ?1",
                params![name],
                family_row,
            )
            .optional()?)
    }
    pub fn families(&self) -> Result<Vec<FamilyRow>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, definition_path, description, definition_hash, source_path FROM family ORDER BY name")?;
        let rows = st
            .query_map([], family_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// Insert or update one feature by (family, full id); the feature id and so its claims' key survive an update.
    pub fn upsert_feature(&self, family_id: i64, f: &FeatureInput) -> Result<()> {
        self.conn.execute(
            "INSERT INTO feature(family_id, grp, slug, title, definition, counts_as_has, tier, weight, synonyms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT(family_id, slug) DO UPDATE SET grp = excluded.grp, title = excluded.title, definition = excluded.definition, \
             counts_as_has = excluded.counts_as_has, tier = excluded.tier, weight = excluded.weight, synonyms = excluded.synonyms",
            params![family_id, f.grp, f.id, f.title, f.definition, f.counts_as_has, f.tier, f.weight, f.synonyms],
        )?;
        Ok(())
    }
    /// All features of a family (retired included), sorted by group then id.
    pub fn features_of(&self, family: &str) -> Result<Vec<FeatureRow>> {
        let mut st = self.conn.prepare(
            "SELECT f.id, fa.name, f.grp, f.slug, f.title, f.definition, f.counts_as_has, f.tier, f.weight, f.synonyms \
             FROM feature f JOIN family fa ON fa.id = f.family_id WHERE fa.name = ?1 ORDER BY f.grp, f.slug",
        )?;
        let rows = st
            .query_map(params![family], |r| {
                Ok(FeatureRow {
                    id: r.get(0)?,
                    family: r.get(1)?,
                    grp: r.get(2)?,
                    slug: r.get(3)?,
                    title: r.get(4)?,
                    definition: r.get(5)?,
                    counts_as_has: r.get(6)?,
                    tier: r.get(7)?,
                    weight: r.get(8)?,
                    synonyms: r.get(9)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// Mark every feature of the family whose `<group>.<slug>` is not in `keep_ids` as `retired`; returns the newly retired ids.
    pub fn retire_missing(&self, family: &str, keep_ids: &[String]) -> Result<Vec<String>> {
        let mut retired = Vec::new();
        for f in self.features_of(family)? {
            if f.tier != "retired" && !keep_ids.contains(&f.key()) {
                self.conn.execute(
                    "UPDATE feature SET tier = 'retired' WHERE id = ?1",
                    params![f.id],
                )?;
                retired.push(f.key());
            }
        }
        Ok(retired)
    }
}

#[cfg(test)]
mod snapshot_conflict_tests {
    use super::*;
    fn failure(code: i32) -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None)
    }
    #[test]
    fn a_snapshot_conflict_does_not_claim_a_timeout() {
        let m = StoreError::from(failure(517)).to_string();
        assert!(m.contains("snapshot conflict") && !m.contains("timed out"), "{m}");
    }
    #[test]
    fn a_plain_busy_still_says_it_waited() {
        assert!(StoreError::from(failure(5)).to_string().contains("timed out after"));
    }
}
