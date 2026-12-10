// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818,
// crates/scoregraph-core/src/redact.rs: `normalize`, `Redactor`, `scan`, the digit classes;
// crates/scoregraph-core/src/privacy.rs: the deny-list of hashes, machine paths, emails, `check`;
// crates/scoregraph-core/src/util.rs: `letter_hash`), Copyright 2026 The scoregraph authors, Apache-2.0.
// Changed here: errors are `String`; a digit run glued to a letter or a digit on either side (a commit sha, a version)
// is not a phone; the `noreply` mailbox of any domain is not a person; the check returns its hits and the caller decides
// the exit code.
//! PII at the edge, and the repository scan.
//!
//! **Redaction.** Free text that reaches a review (a juror's note, a finding title) or a feedback record passes [`scan`]
//! first: an email, a phone number or a long digit run (card, account, id numbers) refuses the write. With `--redact` the
//! [`Redactor`] replaces each with a hashed placeholder (`[email:abcdefgh]`): the same value maps to the same placeholder
//! within one salt, the value itself is never stored, and the placeholder is letters only so it never trips the scan again.
//! The salt is `SCOREGRAPH_REDACT_SALT` when set (recommended: placeholders then cannot be reversed by guessing).
//!
//! **`privacy-check`.** Every tracked file of a git repository (and every untracked one git does not ignore), contents and
//! paths, against three checks: deny-listed words (`.privacy-denylist` holds sha-256 HASHES of lowercase words, never the
//! words), machine paths (a drive letter, or a home folder that is not a neutral name) and emails outside the reserved
//! example domains. A hit names the file, the line and the check, never the word.
use comparegraph_core::domain::actionlog::sha256_hex;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

pub const SCANNER: &str = "scoregraph-redact/1";
pub const SALT_ENV: &str = "SCOREGRAPH_REDACT_SALT";
pub const DENYLIST: &str = ".privacy-denylist";

type Result<T> = std::result::Result<T, String>;

/// The first `n` hex digits of sha-256, written as letters (0-f -> a-p): a placeholder never holds a digit run.
pub fn letter_hash(bytes: &[u8], n: usize) -> String {
    sha256_hex(bytes).chars().take(n).map(|c| (b'a' + c.to_digit(16).unwrap_or(0) as u8) as char).collect()
}

fn email_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Za-z0-9._%+-]+)@([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,})").unwrap())
}

/// A run of digits with optional `+`, spaces, dots, dashes and parentheses.
fn phone_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\+?\(?\d[\d\s().-]{6,}\d").unwrap())
}

fn date_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\d{4}-\d{2}-\d{2}([ T]\d{2}:\d{2}(:\d{2})?)?$").unwrap())
}

/// The class of a digit run: `phone` for 8 to 15 digits, `number` for more, none below 8, for an ISO date or time, or
/// when the run is glued to a letter or digit on either side (part of a commit sha, a version, an identifier).
fn digit_class(text: &str, start: usize, end: usize) -> Option<&'static str> {
    let m = &text[start..end];
    let glued = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    if glued(text[..start].chars().next_back()) || glued(text[end..].chars().next()) {
        return None;
    }
    let digits = m.chars().filter(char::is_ascii_digit).count();
    if digits < 8 || date_re().is_match(m.trim()) {
        None
    } else if digits <= 15 {
        Some("phone")
    } else {
        Some("number")
    }
}

/// Normalise before matching: fullwidth forms (U+FF01..U+FF5E) become ASCII and percent-encoded printable ASCII (`%40`)
/// is decoded, so neither can carry an email or a number past the patterns.
pub fn normalize(text: &str) -> String {
    let ascii: String = text
        .chars()
        .map(|c| match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            0x3000 => ' ',
            _ => c,
        })
        .collect();
    let b = ascii.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(x) = hex.filter(|x| (0x20..0x7F).contains(x)) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or(ascii)
}

/// What [`scan`] finds in a text (normalised first): the classes found, never the values.
pub fn scan(text: &str) -> Vec<&'static str> {
    let text = &normalize(text);
    let mut out = vec![];
    if email_re().is_match(text) {
        out.push("email");
    }
    for m in phone_re().find_iter(text) {
        if let Some(c) = digit_class(text, m.start(), m.end()) {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

pub struct Redactor {
    salt: String,
    salted: bool,
    pub removed: BTreeMap<String, u64>,
}

impl Redactor {
    pub fn from_env() -> Redactor {
        match std::env::var(SALT_ENV) {
            Ok(s) if !s.is_empty() => Redactor::new(&s, true),
            _ => Redactor::new("scoregraph-unsalted", false),
        }
    }

    pub fn new(salt: &str, salted: bool) -> Redactor {
        Redactor { salt: salt.into(), salted, removed: BTreeMap::new() }
    }

    fn placeholder(&self, class: &str, value: &str) -> String {
        let tag = letter_hash(format!("{}|{class}|{}", self.salt, value.trim().to_lowercase()).as_bytes(), 8);
        format!("[{class}:{tag}]")
    }

    fn bump(&mut self, class: &str) {
        *self.removed.entry(class.into()).or_default() += 1;
    }

    /// Free text (normalised first): emails, phone numbers and long digit runs become placeholders. A text with nothing to
    /// remove comes back unchanged, byte for byte (not normalised).
    pub fn text(&mut self, text: &str) -> String {
        if scan(text).is_empty() {
            return text.to_string();
        }
        let src = normalize(text);
        let mut out = String::new();
        let mut last = 0;
        for m in email_re().find_iter(&src) {
            out.push_str(&src[last..m.start()]);
            out.push_str(&self.placeholder("email", m.as_str()));
            last = m.end();
            self.bump("email");
        }
        out.push_str(&src[last..]);
        let src = out;
        let mut out = String::new();
        let mut last = 0;
        for m in phone_re().find_iter(&src) {
            let Some(class) = digit_class(&src, m.start(), m.end()) else { continue };
            out.push_str(&src[last..m.start()]);
            out.push_str(&self.placeholder(class, m.as_str()));
            last = m.end();
            self.bump(class);
        }
        out.push_str(&src[last..]);
        out
    }

    /// The `redaction` block a record or an answer carries.
    pub fn report(&self) -> Value {
        json!({ "scanner": SCANNER, "salted": self.salted, "removed": self.removed })
    }
}

/// Every free-text field a caller is about to write, scanned: `(field, classes)` of each field that holds PII.
pub fn hits<'a>(fields: impl IntoIterator<Item = (String, &'a str)>) -> Vec<(String, Vec<&'static str>)> {
    fields.into_iter().filter_map(|(f, t)| Some((f, scan(t))).filter(|(_, c)| !c.is_empty())).collect()
}

/// The refusal message of a write that still holds PII (fields and classes, never the values).
pub fn refusal(what: &str, found: &[(String, Vec<&'static str>)]) -> String {
    let list: Vec<String> = found.iter().map(|(f, c)| format!("{f} ({})", c.join(", "))).collect();
    format!("{what} holds personal data and is not written: {}", list.join("; "))
}

// ---------------------------------------------------------------- privacy-check

pub fn sha(word: &str) -> String {
    sha256_hex(word.as_bytes())
}

fn is_hex64(l: &str) -> bool {
    l.len() == 64 && l.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The deny-list of `root/.privacy-denylist`; an absent file is an empty list (the path and email checks still run).
pub fn load_denylist(root: &Path) -> Result<HashSet<String>> {
    let path = root.join(DENYLIST);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut out = HashSet::new();
    for (n, line) in text.lines().map(str::trim).enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !is_hex64(line) {
            return Err(format!("{DENYLIST}:{}: not a sha256 hex line (hashes only; `privacy-check --hash WORD` prints one)", n + 1));
        }
        out.insert(line.to_string());
    }
    Ok(out)
}

fn files(root: &Path) -> Result<Vec<String>> {
    let o = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !o.status.success() {
        return Err(format!("git ls-files failed in {}: {}", root.display(), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

pub fn scan_words(text: &str, deny: &HashSet<String>) -> bool {
    !deny.is_empty()
        && text.to_lowercase().split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|w| !w.is_empty()).any(|w| deny.contains(&sha(w)))
}

fn path_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(^|[^A-Za-z0-9])[A-Za-z]:[\\/][A-Za-z0-9._-]|/(home|Users)/([A-Za-z0-9._-]+)").unwrap())
}

/// A machine path in a line: a drive letter, or a home folder other than the neutral `user`, `you`, `runner`.
pub fn scan_paths(line: &str) -> bool {
    path_re().captures_iter(line).any(|c| match c.get(3) {
        Some(name) => !matches!(name.as_str(), "user" | "you" | "runner"),
        None => true,
    })
}

/// An email outside the reserved example domains (RFC 2606) and the `noreply` mailbox.
pub fn scan_emails(line: &str) -> bool {
    email_re().captures_iter(line).any(|c| {
        let domain = c[2].to_lowercase();
        let reserved = ["example.com", "example.org", "example.net", "example.invalid"].iter().any(|d| domain == *d || domain.ends_with(&format!(".{d}")));
        !(reserved || c[1].eq_ignore_ascii_case("noreply") || c[1].eq_ignore_ascii_case("no-reply"))
    })
}

/// `file:line (check)` or `file (path: ...)` of every hit; no word is ever returned.
pub fn check(root: &Path, deny: &HashSet<String>) -> Result<Vec<String>> {
    let mut hits = vec![];
    for rel in files(root)? {
        if rel == DENYLIST {
            continue;
        }
        if scan_words(&rel, deny) {
            hits.push(format!("{rel} (path: deny-listed word)"));
            continue;
        }
        let p = root.join(&rel);
        if !p.is_file() {
            continue;
        }
        let Ok(data) = std::fs::read(&p) else { continue };
        let text = String::from_utf8_lossy(&data);
        for (n, line) in text.lines().enumerate() {
            let what = if scan_words(line, deny) {
                "deny-listed word"
            } else if scan_paths(line) {
                "machine path"
            } else if scan_emails(line) {
                "email"
            } else {
                continue;
            };
            hits.push(format!("{rel}:{} ({what})", n + 1));
        }
    }
    Ok(hits)
}

/// `privacy-check [--path DIR] [--hash WORD]`: the answer both binaries print. `exit` is 1 when a file holds a hit.
pub fn check_answer(root: &Path, hash: Option<&str>) -> Result<Value> {
    if let Some(w) = hash {
        return Ok(json!({ "hash": sha(&w.trim().to_lowercase()), "exit": 0 }));
    }
    let deny = load_denylist(root)?;
    let h = check(root, &deny)?;
    Ok(json!({ "path": root.display().to_string(), "denylist": deny.len(), "hits": h, "clean": h.is_empty(), "exit": i32::from(!h.is_empty()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn emails_phones_and_long_numbers_become_stable_placeholders() {
        let mut r = Redactor::new("s", true);
        let t = r.text("mail jane.roe@example.com or call +1 (555) 010-2345. Card 4111 1111 1111 1111 11. Build 2026-11-22.");
        assert!(!t.contains("example.com") && !t.contains("555") && !t.contains("4111"), "{t}");
        assert!(t.contains("2026-11-22"), "a date is not a phone: {t}");
        assert_eq!((r.removed["email"], r.removed["phone"], r.removed["number"]), (1, 1, 1));
        assert!(scan(&t).is_empty(), "a placeholder never trips the scan again: {t}");
        let mut r2 = Redactor::new("s", true);
        assert_eq!(r2.text("jane.roe@example.com"), r.placeholder("email", "jane.roe@example.com"));
        assert_ne!(Redactor::new("t", true).text("jane.roe@example.com"), r2.text("jane.roe@example.com"));
    }

    #[test]
    fn clean_text_is_returned_byte_for_byte() {
        let mut r = Redactor::new("s", true);
        let s = "layout fine at 1280x800; see render.py:2-14, fixed at 3f2a1234567890b, v1.2.3, 7 of 10";
        assert!(scan(s).is_empty(), "{:?}", scan(s));
        assert_eq!(r.text(s), s);
        assert!(r.removed.is_empty());
    }

    #[test]
    fn fullwidth_and_percent_encoding_do_not_hide_a_value() {
        assert_eq!(scan("ｊａｎｅ＠ｅｘａｍｐｌｅ．ｃｏｍ"), ["email"]);
        assert_eq!(scan("jane%40example.com"), ["email"]);
        assert_eq!(scan("call ５５５０１０２３４５"), ["phone"]);
    }

    #[test]
    fn a_digit_run_glued_to_letters_is_an_identifier_not_a_phone() {
        assert!(scan("commit a1b2c345678901ef").is_empty());
        assert_eq!(scan("call 5550102345 now"), ["phone"]);
    }

    fn repo_with(files: &[(&str, &str)], words: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().to_path_buf();
        assert!(Command::new("git").args(["init", "-q"]).arg(&root).status().unwrap().success());
        std::fs::write(root.join(DENYLIST), words.iter().map(|w| sha(w) + "\n").collect::<String>()).unwrap();
        for (rel, text) in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        (d, root)
    }

    fn found(root: &Path) -> Vec<String> {
        let mut h = check(root, &load_denylist(root).unwrap()).unwrap();
        h.sort();
        h
    }

    #[test]
    fn a_deny_listed_word_in_a_file_or_a_path_is_found_and_never_printed() {
        let (_d, root) = repo_with(&[("a/b.txt", "fine\nhost SecretName-01 here\n"), ("dir-secretname/x.txt", "clean"), ("c.txt", "secretnames xsecretname\n")], &["secretname"]);
        let h = found(&root);
        assert_eq!(h, ["a/b.txt:2 (deny-listed word)", "dir-secretname/x.txt (path: deny-listed word)"]);
        assert!(!h.concat().contains("SecretName"));
    }

    #[test]
    fn machine_paths_and_real_emails_are_found_and_neutral_ones_are_not() {
        // built at run time, so this source file itself stays clean
        let (q, at, home) = ("Q:", "@", "home");
        let text = format!(
            "build in {q}\\work\\x\nsee https://example.com/a and /{home}/runner/x\ncd /{home}/alice/src\nwrite someone{at}example.com or noreply{at}vendor.io\nor real.person{at}mail-provider.io\n"
        );
        let (_d, root) = repo_with(&[("notes.md", &text)], &[]);
        assert_eq!(found(&root), ["notes.md:1 (machine path)", "notes.md:3 (machine path)", "notes.md:5 (email)"]);
    }

    #[test]
    fn a_denylist_line_that_is_not_a_hash_is_refused() {
        let (_d, root) = repo_with(&[], &[]);
        std::fs::write(root.join(DENYLIST), "# hashes\nplainword\n").unwrap();
        assert!(load_denylist(&root).unwrap_err().contains("not a sha256 hex line"));
        let a = check_answer(&root, Some(" Word ")).unwrap();
        assert_eq!(a["hash"], sha("word"));
    }
}
