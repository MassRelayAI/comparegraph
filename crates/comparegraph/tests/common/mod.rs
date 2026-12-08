//! Shared fixture for the store-safety tests (lane CG-STORE): a small workspace built from scratch in a temp dir, so no
//! test ever opens a real store. `Ws::new()` = a root clone, two comparators (`a`, `b`), one family, two built runs,
//! claims with citations.
#![allow(dead_code)]
use assert_cmd::Command;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git").arg("-C").arg(dir).args(args).status().unwrap().success();
    assert!(ok, "git {args:?}");
}
pub fn clone_with(dir: &Path, files: &[(&str, &str)], licence: &str) {
    for (p, c) in files {
        let f = dir.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, c).unwrap();
    }
    std::fs::write(dir.join("LICENSE"), licence).unwrap();
    git(dir, &["init", "-q"]);
    git(dir, &["add", "."]);
    git(dir, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "x"]);
}
pub fn commit_all(dir: &Path) {
    git(dir, &["add", "."]);
    git(dir, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "y"]);
}
pub fn cc(root: &Path) -> Command {
    let mut c = Command::cargo_bin("comparegraph").unwrap();
    c.arg("--root").arg(root).env_remove("COMPAREGRAPH_WAIT").env_remove("COMPAREGRAPH_ROOT_MAP");
    c
}
pub fn out(a: assert_cmd::assert::Assert) -> Value {
    let o = a.get_output();
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stdout)))
}
/// Run a verb and parse the envelope, whatever the exit code.
pub fn run(root: &Path, args: &[&str]) -> Value {
    let o = cc(root).args(args).output().unwrap();
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}
pub fn ok(root: &Path, args: &[&str]) -> Value {
    let v = run(root, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v
}
pub fn err(root: &Path, args: &[&str], code: &str) -> Value {
    let v = run(root, args);
    assert_eq!(v["ok"], false, "{args:?} should fail: {v}");
    assert_eq!(v["error"]["code"], code, "{args:?}: {v}");
    v
}

pub const PACK: &str = "---\nfamily: fam\ndescription: d\n---\n| id | group | feature | definition | counts_as_has | tier | weight |\n|---|---|---|---|---|---|---|\n\
| routing.retry | routing | Retry with backoff | Failed calls are retried | a retry loop | basics | 2 |\n\
| memory.recall | memory | Recall | Past turns | a store read | extra | 1 |\n";
const MIT: &str = "MIT License\n\nCopyright (c) 2026 S\n";
const AGPL: &str = "GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3\n";

pub struct Ws {
    pub ws: tempfile::TempDir,
    pub base: tempfile::TempDir,
}
impl Ws {
    pub fn root(&self) -> &Path {
        self.ws.path()
    }
    pub fn clone_dir(&self, name: &str) -> PathBuf {
        self.base.path().join(name)
    }
    pub fn db(&self) -> PathBuf {
        self.ws.path().join(".comparegraph/comparegraph.db")
    }
    /// The bytes of the store file and its WAL (what "nothing was written" compares).
    pub fn store_bytes(&self) -> (Vec<u8>, Vec<u8>) {
        let wal = PathBuf::from(format!("{}-wal", self.db().display()));
        (std::fs::read(self.db()).unwrap(), std::fs::read(wal).unwrap_or_default())
    }
    /// A root, comparators `a` (MIT, two claims) and `b` (AGPL, one claim), family `fam`, all built.
    pub fn new() -> Ws {
        let ws = tempfile::tempdir().unwrap();
        let base = tempfile::tempdir().unwrap();
        let pack = base.path().join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("rows.md"), PACK).unwrap();
        ok(ws.path(), &["family", "add", pack.to_str().unwrap()]);
        let mk = |n: &str, src: &str, lic: &str| {
            let d = base.path().join(n);
            std::fs::create_dir_all(&d).unwrap();
            clone_with(&d, &[("src/net/a.py", src)], lic);
            d
        };
        let root = mk("rootrepo", "def retry_loop():\n    return 0\n\ndef other():\n    return 1\n", MIT);
        let a = mk("a", "def retry_with_backoff():\n    return 1\n\ndef recall_turns():\n    return 2\n", MIT);
        let b = mk("b", "def retry_later():\n    return 3\n\ndef unrelated():\n    return 4\n", AGPL);
        ok(ws.path(), &["add", root.to_str().unwrap(), "--name", "rootrepo", "--as-root"]);
        ok(ws.path(), &["add", a.to_str().unwrap(), "--name", "a"]);
        ok(ws.path(), &["add", b.to_str().unwrap(), "--name", "b"]);
        for n in ["rootrepo", "a", "b"] {
            ok(ws.path(), &["build", n]);
        }
        ok(ws.path(), &["claim", "a", "routing.retry", "has", "--author", "t", "--at", "src/net/a.py:1-2", "--no-reach"]);
        ok(ws.path(), &["claim", "a", "memory.recall", "partial", "--author", "t", "--at", "src/net/a.py:4-5", "--no-reach"]);
        ok(ws.path(), &["claim", "b", "routing.retry", "has", "--author", "t", "--at", "src/net/a.py:1-2", "--no-reach"]);
        ok(ws.path(), &["claim", "rootrepo", "routing.retry", "has", "--author", "t", "--at", "src/net/a.py:1-2", "--no-reach"]);
        Ws { ws, base }
    }
    /// Raw connection to the fixture store (for tests that poison or inspect rows).
    pub fn conn(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.db()).unwrap()
    }
    pub fn count(&self, sql: &str) -> i64 {
        self.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

/// Set the recorded content hash of the locations matching `where_sql` (e.g. `1=1`). The store's append-only trigger has
/// no product path for this (a claim is refused when its lines differ from the commit it cites), so a test that needs a
/// hash that disagrees with the object at the cited commit drops the trigger on its own connection.
pub fn set_location_hash(root: &Path, where_sql: &str, hash: &str) {
    let c = rusqlite::Connection::open(root.join(".comparegraph/comparegraph.db")).unwrap();
    c.execute("DROP TRIGGER IF EXISTS location_no_update", []).unwrap();
    c.execute(&format!("UPDATE location SET content_hash = ?1 WHERE {where_sql}"), [hash]).unwrap();
}

// ---- scored reviews (CG-REV-1): a synthetic clone, a rubric and a scores CSV under fixtures/reviews/
pub fn reviews_fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/reviews")
}
fn copy_tree_lf(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy_tree_lf(&p, &q);
        } else {
            std::fs::write(q, std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")).unwrap();
        }
    }
}
/// Commit the working tree of `dir` with a fixed author, committer and date: the same files always give the same commit id.
pub fn commit_fixed(dir: &Path, msg: &str) -> String {
    let g = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00 +0000")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00 +0000")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    g(&["add", "."]);
    g(&["commit", "-q", "-m", msg]);
    g(&["rev-parse", "HEAD"])
}
/// Register the synthetic app clone as repo `shop` in `ws`; returns its folder and its one commit.
pub fn add_shop(ws: &Ws) -> (PathBuf, String) {
    let dir = ws.base.path().join("shop");
    copy_tree_lf(&reviews_fixtures().join("app"), &dir);
    std::fs::write(dir.join("LICENSE"), MIT).unwrap();
    git(&dir, &["init", "-q"]);
    let sha = commit_fixed(&dir, "shop");
    ok(ws.root(), &["add", dir.to_str().unwrap(), "--name", "shop"]);
    (dir, sha)
}
/// The fixture scores CSV with its commit filled in, written to `into`; returns the file.
pub fn shop_csv(into: &Path, sha: &str) -> PathBuf {
    let text = std::fs::read_to_string(reviews_fixtures().join("scores.csv"))
        .unwrap()
        .replace("\r\n", "\n")
        .replace("{{SHA}}", sha);
    let p = into.join("scores.csv");
    std::fs::write(&p, text).unwrap();
    p
}
pub fn shop_rubric() -> PathBuf {
    reviews_fixtures().join("rubric.md")
}
/// The arguments of the standard import of the fixture CSV.
pub fn shop_import(csv: &str) -> Vec<&str> {
    vec![
        "reviews",
        "import",
        csv,
        "--rubric",
        "shop-review",
        "--repo",
        "shop",
        "--by",
        "tester",
        "--juror",
        "jury-a",
        "--date",
        "2026-12-08",
        "--alias",
        "baseline=src/cart/checkout.py",
    ]
}
