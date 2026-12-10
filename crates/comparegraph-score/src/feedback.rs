// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818,
// crates/scoregraph-core/src/feedback.rs: `add`, `states`, `event`, `draft`, `accept`;
// crates/scoregraph-core/src/model.rs: `Feedback`, `Source`, `FeedbackStatus`), Copyright 2026 The scoregraph authors,
// Apache-2.0.
// Changed here: records and status events are lines of `<reviews>/feedback.jsonl`, each write also an entry of the
// hash-chained action log (v0 kept them in its SQLite ledger, not ported); "red on the product today" is judged on a
// facts file handed to `accept` (v0 read stored observations, not ported); `--redact` replaces PII instead of refusing.
//! Feedback becomes a permanent rule, red first.
//!
//! ```text
//! feedback add -> rules draft -> (the check and fixtures written) -> rules accept: self-test red then green, then RED on
//!              the product's facts today, or refused -> fix -> green -> `rules eval` blocks any regression for good
//! ```
//! - `feedback add` refuses a batch when a record still holds an email or a phone number (nothing is written); with
//!   `--redact` they become hashed placeholders and the record carries its `redaction` block.
//! - `rules accept` refuses a rule whose self-test fails (its red fixture must fail, its green one pass), a rule that passes
//!   on the product today (`not-reproduced`, recorded on its feedback: a rule that cannot see the problem proves nothing),
//!   a rule with no measured fact, and a new version that loosens the old one without a decision (decision.rs).
//!
//! Records are never edited: every status change is a `feedback-event/1` line after them.
use crate::decision;
use crate::privacy::{self, Redactor};
use crate::reviews::{bad, folder};
use crate::rule::{self, is_looser, resolve_fixture, self_test_rule, Outcome, Rule, RuleState};
use comparegraph_core::domain::actionlog::{canonical, sha256_hex};
use comparegraph_core::error::{AppError, Result};
use comparegraph_core::governance::{self, Action};
use comparegraph_core::store::{now_iso, Store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FEEDBACK_SCHEMA: &str = "feedback/1";
pub const EVENT_SCHEMA: &str = "feedback-event/1";
pub const REQUIRED: [&str; 7] = ["schema", "id", "product", "source", "received_at", "text", "status"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Founder,
    Review,
    Tester,
    Customer,
    Store,
    Ticket,
    Analytics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    New,
    Covered,
    RuleDrafted,
    RedProven,
    Fixed,
    Closed,
    NotReproduced,
    Declined,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::New => "new",
            Status::Covered => "covered",
            Status::RuleDrafted => "rule-drafted",
            Status::RedProven => "red-proven",
            Status::Fixed => "fixed",
            Status::Closed => "closed",
            Status::NotReproduced => "not-reproduced",
            Status::Declined => "declined",
        }
    }
    /// Done with: nothing more is owed on it.
    pub fn is_closed(self) -> bool {
        matches!(self, Status::Fixed | Status::Closed | Status::Declined)
    }
}

/// `feedback/1`: one complaint or request, redacted before it is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub schema: String,
    /// Opaque; the product maps it back to a person, this store never does.
    pub id: String,
    pub product: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_version: Option<String>,
    pub source: Source,
    pub received_at: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub context: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reporter_class: Option<String>,
    #[serde(default = "one")]
    pub reporter_count: u32,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction: Option<Value>,
}

fn one() -> u32 {
    1
}

impl Feedback {
    pub fn from_value(v: &Value) -> std::result::Result<Feedback, String> {
        let Some(o) = v.as_object() else { return Err("feedback: a JSON object is required".into()) };
        let missing: Vec<&str> = REQUIRED.iter().copied().filter(|f| !o.contains_key(*f)).collect();
        if !missing.is_empty() {
            return Err(format!("feedback: missing {}", missing.join(", ")));
        }
        let f: Feedback = serde_json::from_value(v.clone()).map_err(|e| format!("feedback: {e}"))?;
        if f.schema != FEEDBACK_SCHEMA {
            return Err(format!("feedback: schema must be `{FEEDBACK_SCHEMA}`"));
        }
        let id_ok = !f.id.is_empty() && f.id.len() <= 120 && f.id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'));
        if !id_ok || f.product.trim().is_empty() {
            return Err(format!("feedback {}: id ([A-Za-z0-9._:-]) and product are required", f.id));
        }
        Ok(f)
    }

    /// Every free-text field, named, for the PII scan.
    fn texts(&self) -> Vec<(String, &str)> {
        let mut out: Vec<(String, &str)> = vec![("text".into(), self.text.as_str())];
        out.extend(self.links.iter().enumerate().map(|(i, l)| (format!("links[{i}]"), l.as_str())));
        out.extend(self.surface.iter().map(|s| ("surface".to_string(), s.as_str())));
        out.extend(self.context.iter().map(|(k, v)| (format!("context.{k}"), v.as_str())));
        out.extend(self.reporter_class.iter().map(|s| ("reporter_class".to_string(), s.as_str())));
        out
    }

    fn redact(&mut self, r: &mut Redactor) {
        self.text = r.text(&self.text);
        self.links = self.links.iter().map(|l| r.text(l)).collect();
        self.surface = self.surface.as_ref().map(|s| r.text(s));
        self.context = self.context.iter().map(|(k, v)| (k.clone(), r.text(v))).collect();
        self.reporter_class = self.reporter_class.as_ref().map(|s| r.text(s));
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("feedback.jsonl")
}

fn read_lines(dir: &Path) -> Result<Vec<Value>> {
    let p = path(dir);
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(AppError::Io(p, e)),
    };
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| serde_json::from_str(l).map_err(|e| bad(format!("{}:{}: {e}", p.display(), n + 1))))
        .collect()
}

/// Append lines to `feedback.jsonl` and one action-log entry, under the store's write lock.
fn append(root: &Path, dir: &Path, lines: &[Value], a: Action) -> Result<()> {
    let store = Store::open_guarded(root)?;
    store.with_write_lock(|s| -> Result<Value> {
        let p = path(dir);
        std::fs::create_dir_all(dir).map_err(|e| AppError::Io(dir.to_path_buf(), e))?;
        let mut text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(AppError::Io(p.clone(), e)),
        };
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        for l in lines {
            text.push_str(&canonical(l));
            text.push('\n');
        }
        comparegraph_core::fsio::write_verified(&p, text.as_bytes())?;
        governance::append(s, root, &a)?;
        Ok(Value::Null)
    })?;
    Ok(())
}

/// One feedback record with its status now and its trail.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct State {
    pub id: String,
    pub product: String,
    pub source: Source,
    pub received_at: String,
    pub text: String,
    pub status: Status,
    pub rules: Vec<String>,
    pub history: Vec<Value>,
}

/// Every record with its current status: the record's own, then each event in file order.
pub fn states(dir: &Path) -> Result<BTreeMap<String, State>> {
    let mut out: BTreeMap<String, State> = BTreeMap::new();
    for v in read_lines(dir)? {
        if v["schema"] == EVENT_SCHEMA {
            let Some(s) = v["feedback"].as_str().and_then(|id| out.get_mut(id)) else { continue };
            if let Some(st) = v.get("status").and_then(|x| serde_json::from_value::<Status>(x.clone()).ok()) {
                s.status = st;
            }
            if let Some(r) = v["rule"].as_str() {
                if !s.rules.iter().any(|x| x == r) {
                    s.rules.push(r.into());
                }
            }
            s.history.push(v);
            continue;
        }
        let f = Feedback::from_value(&v).map_err(bad)?;
        out.insert(
            f.id.clone(),
            State { id: f.id.clone(), product: f.product, source: f.source, received_at: f.received_at, text: f.text, status: f.status, rules: f.rules, history: vec![] },
        );
    }
    Ok(out)
}

fn event_line(id: &str, status: Status, rule: Option<&str>, note: &str, by: &str) -> Value {
    let mut e = json!({ "schema": EVENT_SCHEMA, "feedback": id, "status": status.as_str(), "note": note, "by": by, "at": now_iso() });
    if let Some(r) = rule {
        e["rule"] = json!(r);
    }
    e
}

/// The records of a file: JSON lines, or one JSON array.
fn records_of(text: &str, name: &str) -> Result<Vec<Value>> {
    let t = text.trim_start_matches('\u{feff}').trim();
    if t.starts_with('[') {
        let v: Value = serde_json::from_str(t).map_err(|e| bad(format!("{name}: {e}")))?;
        return Ok(v.as_array().cloned().unwrap_or_default());
    }
    t.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| serde_json::from_str(l).map_err(|e| bad(format!("{name}:{}: {e}", n + 1))))
        .collect()
}

/// `feedback add FILE --by WHO [--redact] [--dry-run]`: validate, scan and store `feedback/1` records. A record that holds
/// PII refuses the whole batch (nothing is written) unless `--redact`; an id already stored is skipped, never rewritten.
pub fn add(root: &Path, reviews_root: Option<&Path>, file: &Path, by: &str, redact: bool, dry_run: bool) -> Result<Value> {
    if by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    let text = std::fs::read_to_string(file).map_err(|e| AppError::Io(file.to_path_buf(), e))?;
    let dir = folder(root, reviews_root);
    let mut red = redact.then(Redactor::from_env);
    let mut parsed: Vec<Feedback> = vec![];
    let mut held: Vec<Value> = vec![];
    for v in records_of(&text, &file.display().to_string())? {
        let mut f = Feedback::from_value(&v).map_err(bad)?;
        let found = privacy::hits(f.texts());
        if !found.is_empty() {
            match red.as_mut() {
                Some(r) => {
                    let before = r.removed.clone();
                    f.redact(r);
                    let mut removed: BTreeMap<String, u64> = BTreeMap::new();
                    for (k, n) in &r.removed {
                        let d = n - before.get(k).copied().unwrap_or(0);
                        if d > 0 {
                            removed.insert(k.clone(), d);
                        }
                    }
                    f.redaction = Some(json!({ "scanner": privacy::SCANNER, "salted": r.report()["salted"], "removed": removed }));
                }
                None => held.extend(found.iter().map(|(fl, c)| json!({ "feedback": f.id, "field": fl, "classes": c }))),
            }
        }
        parsed.push(f);
    }
    if !held.is_empty() {
        return Err(AppError::structured(
            "check_failed",
            format!("{} field(s) of the feedback hold personal data; nothing was added", held.len()),
            Some("redact at the source, or add with --redact (hashed placeholders)".into()),
            Some(json!({ "fields": held })),
        ));
    }
    let stored = states(&dir)?;
    let (mut added, mut already, mut lines) = (vec![], vec![], vec![]);
    for f in parsed {
        if stored.contains_key(&f.id) || added.contains(&f.id) {
            already.push(f.id);
            continue;
        }
        added.push(f.id.clone());
        lines.push(serde_json::to_value(&f).unwrap_or(Value::Null));
    }
    if !dry_run && !lines.is_empty() {
        let digests: Vec<String> = lines.iter().map(|l| sha256_hex(canonical(l).as_bytes())).collect();
        append(root, &dir, &lines, Action { verb: "feedback-add".into(), by: by.into(), inputs: json!({ "feedback": added, "digests": digests }), ..Default::default() })?;
    }
    let mut out = json!({ "added": added, "already_stored": already, "dry_run": dry_run });
    if let Some(r) = &red {
        out["redaction"] = r.report();
    }
    Ok(out)
}

/// `feedback list [--open]`: every record with its status now (open = not fixed, closed or declined).
pub fn list(root: &Path, reviews_root: Option<&Path>, open: bool) -> Result<Value> {
    let st = states(&folder(root, reviews_root))?;
    let items: Vec<&State> = st.values().filter(|s| !open || !s.status.is_closed()).collect();
    Ok(json!({ "items": items, "total": st.len() }))
}

/// `rules draft --feedback ID --rule RULE_ID --owner WHO --by WHO`: a `rule/1` skeleton for a feedback record, and a
/// `rule-drafted` event. The check and fixtures are placeholders; `rules accept` refuses the draft until they are real
/// (its self-test fails as written).
pub fn draft(root: &Path, reviews_root: Option<&Path>, feedback_id: &str, rule_id: &str, owner: &str, by: &str) -> Result<Value> {
    let dir = folder(root, reviews_root);
    let st = states(&dir)?;
    let Some(f) = st.get(feedback_id) else {
        return Err(AppError::not_found_with(format!("no feedback {feedback_id}"), feedback_id, st.keys().cloned().collect(), "`feedback list` names the records"));
    };
    let family = rule_id.split('.').next().unwrap_or("");
    let kind = if family == "judged" { "judged" } else { "deterministic" };
    let d = json!({
        "schema": "rule/1", "id": rule_id, "version": 1, "title": format!("from feedback {feedback_id}: {}", f.text.chars().take(80).collect::<String>()),
        "family": family, "kind": kind, "mode": "advisory", "weight": 1,
        "check": {"fact": "todo.fact", "op": "eq", "value": true},
        "red": {"facts": {}}, "green": {"facts": {}},
        "owner": owner, "source_feedback": [feedback_id], "state": "draft",
    });
    Rule::from_value(&d).map_err(bad)?;
    let e = event_line(feedback_id, Status::RuleDrafted, Some(rule_id), "rule drafted", by);
    append(root, &dir, &[e], Action { verb: "feedback-event".into(), by: by.into(), inputs: json!({ "feedback": feedback_id, "status": "rule-drafted", "rule": rule_id }), ..Default::default() })?;
    Ok(json!({ "draft": d, "feedback": feedback_id }))
}

/// What `rules accept` takes.
pub struct AcceptOpts<'a> {
    /// the rule file to accept (a draft or a new version)
    pub file: &'a Path,
    /// the folder holding `rules/` and `fixtures/`; the accepted rule is written to `rules/<id>.json`
    pub rules: &'a Path,
    /// `{"facts": {...}}` of the product today: the rule must be red on them
    pub facts: &'a Path,
    pub by: &'a str,
    pub dry_run: bool,
}

fn refused(msg: String, data: Value) -> AppError {
    AppError::structured("check_failed", msg, Some("a rule is accepted only when its self-test is red then green and it is red on the product today".into()), Some(data))
}

/// `rules accept FILE --rules DIR --facts FILE --by WHO`: a rule enters the rule set only red first. In order: it parses
/// as an active `rule/1`; its self-test shows its red fixture fail and its green one pass; its source feedback exists; a
/// new version is above the old one and not looser on any probe unless a logged decision allows that step; and it fails
/// (or is partial) on the product's facts today. A rule that passes today is `not-reproduced` on its feedback and refused.
pub fn accept(root: &Path, reviews_root: Option<&Path>, o: &AcceptOpts) -> Result<Value> {
    if o.by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    let dir = folder(root, reviews_root);
    let text = std::fs::read_to_string(o.file).map_err(|e| AppError::Io(o.file.to_path_buf(), e))?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| bad(format!("{}: {e}", o.file.display())))?;
    v["state"] = json!("active");
    let r = Rule::from_value(&v).map_err(bad)?;
    let fx = (resolve_fixture(o.rules, &r.red, &r.id).map_err(bad)?, resolve_fixture(o.rules, &r.green, &r.id).map_err(bad)?);
    let t = self_test_rule(&r, &fx);
    if !t.ok {
        return Err(refused(
            format!("rule {}: self-test failed (red fixture gave {}, green gave {}); a rule must fail its red fixture and pass its green one", r.id, t.red.as_str(), t.green.as_str()),
            json!({ "rule": r.id, "red": t.red, "green": t.green }),
        ));
    }
    let fb = states(&dir)?;
    if let Some(f) = r.source_feedback.iter().find(|f| !fb.contains_key(*f)) {
        return Err(bad(format!("rule {}: source feedback {f} is not on file (`feedback add` it first)", r.id)));
    }
    let ftext = std::fs::read_to_string(o.facts).map_err(|e| AppError::Io(o.facts.to_path_buf(), e))?;
    let today = rule::facts_of(&ftext, &o.facts.display().to_string()).map_err(bad)?;
    let target = o.rules.join("rules").join(format!("{}.json", r.id));
    let mut decision_used = None;
    if target.is_file() {
        let old = rule::load_dir(o.rules).map_err(bad)?.into_iter().find(|l| l.rule.id == r.id).ok_or_else(|| bad(format!("{}: not loaded", target.display())))?;
        if r.version <= old.rule.version {
            return Err(bad(format!("rule {}: version {} is not above the rule set's {}", r.id, r.version, old.rule.version)));
        }
        let probes: Vec<&Map<String, Value>> = vec![&old.fixtures.0, &old.fixtures.1, &fx.0, &fx.1, &today];
        if is_looser(&old.rule, &r, &probes) {
            let (honoured, _) = decision::honoured(root, &dir)?;
            match honoured.iter().find(|d| d.allows_rule(&r.id, old.rule.version, r.version)) {
                Some(d) => decision_used = Some(d.id.clone()),
                None => {
                    return Err(refused(
                        format!("rule {}: version {} lets through what version {} held back (a loosening); it needs a loosen decision (`decision add --rule {} --action loosen --from-version {} --to-version {}`)", r.id, r.version, old.rule.version, r.id, old.rule.version, r.version),
                        json!({ "rule": r.id, "from_version": old.rule.version, "to_version": r.version }),
                    ));
                }
            }
        }
    }
    let now = r.eval(&today);
    let red_today = matches!(now, Outcome::Fail | Outcome::Partial);
    if !red_today {
        let not_repro = now == Outcome::Pass;
        if not_repro && !o.dry_run && !r.source_feedback.is_empty() {
            let note = "the rule passes on the product today: sharpen it";
            let lines: Vec<Value> = r.source_feedback.iter().map(|f| event_line(f, Status::NotReproduced, Some(&r.id), note, o.by)).collect();
            append(root, &dir, &lines, Action { verb: "feedback-event".into(), by: o.by.into(), inputs: json!({ "feedback": r.source_feedback, "status": "not-reproduced", "rule": r.id }), ..Default::default() })?;
        }
        let why = if not_repro { "passes on the product today (not-reproduced): a rule is accepted only when it is red now" } else { "cannot be measured on the facts given (a fact it reads is missing)" };
        return Err(refused(format!("rule {}: {why}", r.id), json!({ "rule": r.id, "today": now })));
    }
    let mut rule_out = r.clone();
    rule_out.state = RuleState::Active;
    let body = serde_json::to_string_pretty(&rule_out).unwrap_or_default() + "\n";
    let digest = sha256_hex(canonical(&serde_json::to_value(&rule_out).unwrap_or(Value::Null)).as_bytes());
    let out = json!({ "rule": r.id, "version": r.version, "self_test": t, "today": now, "decision": decision_used, "path": target.display().to_string(),
        "digest": digest, "feedback": r.source_feedback, "dry_run": o.dry_run });
    if o.dry_run {
        return Ok(out);
    }
    std::fs::create_dir_all(o.rules.join("rules")).map_err(|e| AppError::Io(o.rules.to_path_buf(), e))?;
    comparegraph_core::fsio::write_verified(&target, body.as_bytes())?;
    let lines: Vec<Value> = r.source_feedback.iter().map(|f| event_line(f, Status::RedProven, Some(&r.id), &format!("red on the product today ({})", now.as_str()), o.by)).collect();
    let action = Action {
        verb: "rule-accept".into(),
        by: o.by.into(),
        inputs: json!({ "rule": r.id, "version": r.version, "digest": digest, "today": now, "decision": decision_used, "feedback": r.source_feedback }),
        ..Default::default()
    };
    append(root, &dir, &lines, action)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fb(id: &str, text: &str) -> Value {
        json!({"schema": "feedback/1", "id": id, "product": "example-app", "source": "tester", "received_at": "2026-12-01", "text": text, "status": "new"})
    }

    struct Ws {
        _d: tempfile::TempDir,
        root: PathBuf,
    }
    fn ws() -> Ws {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        // a workspace exists before anything is recorded in it (`repo add` makes it)
        Store::open(&root).unwrap();
        Ws { _d: d, root }
    }
    fn write(p: &Path, s: &str) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
        p.to_path_buf()
    }
    fn rule_json(version: u32, min: i64, red: i64, green: i64) -> Value {
        json!({"schema": "rule/1", "id": "ui.min", "version": version, "title": "tap targets", "family": "ui", "kind": "deterministic",
            "mode": "blocking", "weight": 1, "check": {"fact": "x", "op": "ge", "value": min},
            "red": {"facts": {"x": red}}, "green": {"facts": {"x": green}}, "owner": "screens/home", "source_feedback": ["fb-1"]})
    }

    #[test]
    fn feedback_with_an_email_refuses_the_batch_and_redact_stores_a_placeholder() {
        let w = ws();
        let f = write(&w.root.join("in.jsonl"), &format!("{}\n{}\n", fb("fb-1", "buttons too small"), fb("fb-2", "mail me at jane.roe@example.com")));
        let e = add(&w.root, None, &f, "t", false, false).unwrap_err();
        assert_eq!(e.code(), "check_failed");
        assert!(e.data().unwrap()["fields"][0]["feedback"] == "fb-2");
        assert!(states(&folder(&w.root, None)).unwrap().is_empty(), "nothing was written");
        let a = add(&w.root, None, &f, "t", true, false).unwrap();
        assert_eq!(a["added"], json!(["fb-1", "fb-2"]));
        let stored = std::fs::read_to_string(path(&folder(&w.root, None))).unwrap();
        assert!(!stored.contains("jane.roe") && stored.contains("[email:"), "{stored}");
        assert_eq!(add(&w.root, None, &f, "t", true, false).unwrap()["already_stored"], json!(["fb-1", "fb-2"]));
        assert!(std::fs::read_to_string(governance::log_path(&w.root)).unwrap().contains("feedback-add"));
    }

    #[test]
    fn accept_is_red_first_self_test_then_the_product_today() {
        let w = ws();
        add(&w.root, None, &write(&w.root.join("in.jsonl"), &fb("fb-1", "buttons too small").to_string()), "t", false, false).unwrap();
        let rules = w.root.join("rules-set");
        let today = write(&w.root.join("today.json"), r#"{"facts": {"x": 30}}"#);
        let acc = |file: &Path, facts: &Path| accept(&w.root, None, &AcceptOpts { file, rules: &rules, facts, by: "t", dry_run: false });
        // a draft as written: its placeholder check cannot fail its red fixture
        let d = draft(&w.root, None, "fb-1", "ui.min", "screens/home", "t").unwrap();
        let df = write(&w.root.join("draft.json"), &d["draft"].to_string());
        let e = acc(&df, &today).unwrap_err();
        assert!(e.to_string().contains("self-test failed (red fixture gave unmeasured"), "{e}");
        // a hollow check (ge 0) passes its red fixture: refused
        let hollow = write(&w.root.join("hollow.json"), &rule_json(1, 0, 30, 48).to_string());
        assert!(acc(&hollow, &today).unwrap_err().to_string().contains("red fixture gave pass"));
        // a real rule that the product passes today: not-reproduced, refused, recorded
        let good = write(&w.root.join("good.json"), &rule_json(1, 44, 30, 48).to_string());
        let fine = write(&w.root.join("fine.json"), r#"{"facts": {"x": 50}}"#);
        let e = acc(&good, &fine).unwrap_err();
        assert!(e.to_string().contains("not-reproduced"), "{e}");
        assert_eq!(states(&folder(&w.root, None)).unwrap()["fb-1"].status, Status::NotReproduced);
        // red on the product today: accepted, written, the feedback is red-proven
        let a = acc(&good, &today).unwrap();
        assert_eq!((a["today"].as_str(), a["self_test"]["red"].as_str(), a["self_test"]["green"].as_str()), (Some("fail"), Some("fail"), Some("pass")));
        assert!(rules.join("rules/ui.min.json").is_file());
        assert_eq!(states(&folder(&w.root, None)).unwrap()["fb-1"].status, Status::RedProven);
        assert_eq!(rule::require_self_test(&rule::load_dir(&rules).unwrap()).unwrap().len(), 1);
        // a looser version 2 (ge 20) needs a logged decision
        let loose = write(&w.root.join("loose.json"), &rule_json(2, 20, 10, 48).to_string());
        let today10 = write(&w.root.join("today10.json"), r#"{"facts": {"x": 10}}"#);
        assert!(acc(&loose, &today10).unwrap_err().to_string().contains("needs a loosen decision"));
        decision::add(
            &w.root,
            None,
            &decision::AddOpts { id: "d-1", rule: "ui.min", action: "loosen", why: "44 px was the old guideline", by: "m", to: None, dimensions: &[], from_version: Some(1), to_version: Some(2), date: Some("2026-12-10"), dry_run: false },
        )
        .unwrap();
        assert_eq!(acc(&loose, &today10).unwrap()["decision"], "d-1");
    }

    #[test]
    fn a_decision_typed_into_the_file_by_hand_allows_nothing() {
        let w = ws();
        let dir = folder(&w.root, None);
        // the action log must exist for the walk: one logged decision, then one typed in
        decision::add(&w.root, None, &decision::AddOpts { id: "d-1", rule: "ui.min", action: "loosen", why: "w", by: "m", to: None, dimensions: &[], from_version: Some(1), to_version: Some(2), date: Some("2026-12-10"), dry_run: false }).unwrap();
        let mut text = std::fs::read_to_string(decision::path(&dir)).unwrap();
        text.push_str(&text.replace("\"d-1\"", "\"d-2\""));
        std::fs::write(decision::path(&dir), &text).unwrap();
        let (ok, not) = decision::honoured(&w.root, &dir).unwrap();
        assert_eq!(ok.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["d-1"]);
        assert_eq!(not[0]["id"], "d-2");
        // edited after it was logged: no longer honoured either
        std::fs::write(decision::path(&dir), text.replace("\"why\":\"w\"", "\"why\":\"w2\"")).unwrap();
        assert!(decision::honoured(&w.root, &dir).unwrap().0.is_empty());
    }
}
