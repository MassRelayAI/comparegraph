// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818,
// crates/scoregraph-core/src/model.rs: `Decision`, `DecisionAction`, `Decision::from_value`;
// crates/scoregraph-core/src/ruleset.rs: a loosening allowed only by a decision bound to its rule, action and versions;
// crates/scoregraph-core/src/feedback.rs: `add_decision`, decisions are never rewritten), Copyright 2026 The scoregraph
// authors, Apache-2.0.
// Changed here: a decision can also loosen a review rubric (bound to the head rubric's name and sha256, optionally to some
// dimensions); the file is `<reviews>/decisions.jsonl`; a decision counts only when its digest is in the hash-chained
// action log (the log stands in for v0's "already on the base ruleset"); the profile decision is not ported.
//! `decision/1`: the one recorded way to loosen what a score is held to.
//!
//! Every loosening blocks the gate (exit 13) unless a decision allows it. A decision names who (`decided_by`), why, and
//! what (`rule`): a review rubric (`rule` = the base rubric, `to` = the head rubric, pinned by its sha256) or an
//! executable rule (`rule` = the rule id, `from_version` -> `to_version`). `decision add` appends one line to
//! `<reviews>/decisions.jsonl` and one `decision-add` entry with the decision's digest to the action log. The gate honours a
//! line only when that digest is in an intact chain: a line typed into the file by hand, or edited after it was logged,
//! allows nothing. Decisions are never rewritten; one that carries `superseded_by` (a v0 record kept as it was) allows nothing.
use crate::regress::{self, Loosening};
use crate::reviews::{bad, folder, load_rubric};
use comparegraph_core::domain::actionlog::{self, canonical, sha256_hex};
use comparegraph_core::error::{AppError, Result};
use comparegraph_core::governance::{self, Action};
use comparegraph_core::store::{now_iso, Store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

pub const DECISION_SCHEMA: &str = "decision/1";
pub const REQUIRED: [&str; 7] = ["schema", "id", "rule", "action", "why", "decided_by", "decided_at"];
pub const LOG_VERB: &str = "decision-add";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecisionAction {
    /// The rule may be retired.
    Retire,
    /// The rule or rubric may be loosened.
    Loosen,
    /// A judged rule may block.
    Promote,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub schema: String,
    pub id: String,
    /// A rubric name (the base of a rubric loosening) or a rule id.
    pub rule: String,
    pub action: DecisionAction,
    pub why: String,
    pub decided_by: String,
    pub decided_at: String,
    /// A rule loosening: the version it starts from...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<u32>,
    /// ...and the version it allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_version: Option<u32>,
    /// A rubric loosening: the head rubric it allows...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// ...pinned by the sha256 of its snapshot, so a rubric saved again under that name allows nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_sha256: Option<String>,
    /// Only these dimensions (`*` = the scale); empty = every loosening between the two rubrics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
}

fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'/'))
}

impl Decision {
    pub fn from_value(v: &Value) -> std::result::Result<Decision, String> {
        let Some(o) = v.as_object() else { return Err("decision: a JSON object is required".into()) };
        let missing: Vec<&str> = REQUIRED.iter().copied().filter(|f| !o.contains_key(*f)).collect();
        if !missing.is_empty() {
            return Err(format!("decision: missing {}", missing.join(", ")));
        }
        let d: Decision = serde_json::from_value(v.clone()).map_err(|e| format!("decision: {e}"))?;
        d.validate()?;
        Ok(d)
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        let id = &self.id;
        if self.schema != DECISION_SCHEMA {
            return Err(format!("decision {id}: schema must be `{DECISION_SCHEMA}`"));
        }
        if !token(id) || !token(&self.rule) {
            return Err(format!("decision {id}: id and rule are tokens ([A-Za-z0-9._:/-], up to 120)"));
        }
        if self.why.trim().is_empty() || self.decided_by.trim().is_empty() || self.decided_at.trim().is_empty() {
            return Err(format!("decision {id}: why, decided_by and decided_at are required"));
        }
        let rubric = self.to.is_some() || self.to_sha256.is_some() || !self.dimensions.is_empty();
        let versions = self.from_version.is_some() || self.to_version.is_some();
        if rubric && versions {
            return Err(format!("decision {id}: a decision loosens a rubric (`to`) or a rule (`from_version`, `to_version`), not both"));
        }
        if self.action == DecisionAction::Loosen {
            if rubric && (self.to.is_none() || self.to_sha256.is_none()) {
                return Err(format!("decision {id}: a rubric loosening names the head rubric (`to`) and its sha256"));
            }
            if !rubric {
                match (self.from_version, self.to_version) {
                    (Some(a), Some(b)) if b > a => {}
                    _ => return Err(format!("decision {id}: a loosening names the head rubric (`to`), or a rule's from_version and a higher to_version")),
                }
            }
        }
        Ok(())
    }

    /// The digest the action log keeps: sha256 of the canonical record.
    pub fn digest(&self) -> String {
        sha256_hex(canonical(&serde_json::to_value(self).unwrap_or(Value::Null)).as_bytes())
    }

    /// Does this decision allow `l`, a loosening of rubric `base` into rubric `head` whose snapshot has `head_sha`?
    pub fn allows_rubric(&self, base: &str, head: &str, head_sha: &str, l: &Loosening) -> bool {
        self.action == DecisionAction::Loosen
            && self.superseded_by.is_none()
            && self.rule == base
            && self.to.as_deref() == Some(head)
            && self.to_sha256.as_deref() == Some(head_sha)
            && (self.dimensions.is_empty() || self.dimensions.contains(&l.dimension))
    }

    /// Does this decision allow rule `rule` to move from version `from` to `to` although the new one is looser?
    pub fn allows_rule(&self, rule: &str, from: u32, to: u32) -> bool {
        self.action == DecisionAction::Loosen && self.superseded_by.is_none() && self.rule == rule && self.from_version == Some(from) && self.to_version == Some(to)
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("decisions.jsonl")
}

/// Every decision of `<dir>/decisions.jsonl` in file order; an id twice is refused.
pub fn load(dir: &Path) -> Result<Vec<Decision>> {
    let p = path(dir);
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(AppError::Io(p, e)),
    };
    let mut out: Vec<Decision> = vec![];
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| bad(format!("{}:{}: {e}", p.display(), n + 1)))?;
        let d = Decision::from_value(&v).map_err(|e| bad(format!("{}:{}: {e}", p.display(), n + 1)))?;
        if out.iter().any(|x| x.id == d.id) {
            return Err(bad(format!("{}:{}: decision id {} appears twice", p.display(), n + 1, d.id)));
        }
        out.push(d);
    }
    Ok(out)
}

/// The digests of every `decision-add` entry of the action log; `None` when the chain is broken (then nothing is honoured).
fn logged_digests(root: &Path) -> Result<Option<HashSet<String>>> {
    let p = governance::log_path(root);
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(AppError::Io(p, e)),
    };
    let w = actionlog::walk(&text);
    if w.broken.is_some() {
        return Ok(None);
    }
    Ok(Some(w.entries.iter().filter(|e| e["verb"] == LOG_VERB).filter_map(|e| e["inputs"]["digest"].as_str().map(str::to_string)).collect()))
}

/// The decisions the engine honours (their digest is in an intact action log) and the ids of those it does not, with why.
pub fn honoured(root: &Path, dir: &Path) -> Result<(Vec<Decision>, Vec<Value>)> {
    let all = load(dir)?;
    if all.is_empty() {
        return Ok((vec![], vec![]));
    }
    let logged = logged_digests(root)?;
    let (mut ok, mut not) = (vec![], vec![]);
    for d in all {
        match &logged {
            None => not.push(json!({ "id": d.id, "why": "the action log is broken; `governance verify` names the line" })),
            Some(set) if !set.contains(&d.digest()) => not.push(json!({ "id": d.id, "why": "not in the action log as written (added by hand, or edited after `decision add`)" })),
            Some(_) => ok.push(d),
        }
    }
    Ok((ok, not))
}

/// The limitation an answer carries when a decision on file is not honoured.
pub fn unhonoured_limit(not: &[Value]) -> Option<Value> {
    (!not.is_empty()).then(|| json!({ "code": "decision_not_honoured", "detail": format!("{} decision(s) on file allow nothing: {}", not.len(), not.iter().filter_map(|n| n["id"].as_str()).collect::<Vec<_>>().join(", ")) }))
}

/// What `decision add` takes.
pub struct AddOpts<'a> {
    pub id: &'a str,
    pub rule: &'a str,
    pub action: &'a str,
    pub why: &'a str,
    pub by: &'a str,
    pub to: Option<&'a str>,
    pub dimensions: &'a [String],
    pub from_version: Option<u32>,
    pub to_version: Option<u32>,
    pub date: Option<&'a str>,
    pub dry_run: bool,
}

/// `decision add --id ID --rule R --action loosen --why TEXT --by WHO [--to RUBRIC] [--dimension D].. | [--from-version N --to-version M]`.
/// A rubric loosening pins the head rubric's sha256 and reports the loosenings it allows. Appends the line and the
/// action-log entry under the store's write lock; an id already on file is refused (decisions are never rewritten).
pub fn add(root: &Path, reviews_root: Option<&Path>, o: &AddOpts) -> Result<Value> {
    if o.by.trim().is_empty() {
        return Err(bad("--by is required and must not be empty"));
    }
    let action = match o.action {
        "loosen" => DecisionAction::Loosen,
        "retire" => DecisionAction::Retire,
        "promote" => DecisionAction::Promote,
        a => return Err(bad(format!("--action `{a}`: one of loosen, retire, promote"))),
    };
    let dir = folder(root, reviews_root);
    let at = o.date.map(str::to_string).unwrap_or_else(|| now_iso()[..10].to_string());
    let mut allows: Vec<Value> = vec![];
    let to_sha256 = match o.to {
        Some(head) => {
            let (b, _) = load_rubric(&dir, o.rule)?;
            let (h, hsha) = load_rubric(&dir, head)?;
            let dims: BTreeSet<&str> = b.dimensions.iter().map(|d| d.id.as_str()).chain(["*"]).collect();
            if let Some(d) = o.dimensions.iter().find(|d| !dims.contains(d.as_str())) {
                return Err(bad(format!("--dimension `{d}` is not a dimension of rubric {} (or `*` for the scale)", o.rule)));
            }
            let items: BTreeSet<String> = BTreeSet::new();
            allows = regress::rubric_loosenings(&b, &h, &items)
                .into_iter()
                .filter(|l| o.dimensions.is_empty() || o.dimensions.contains(&l.dimension))
                .map(|l| json!({ "dimension": l.dimension, "what": l.what, "detail": l.detail }))
                .collect();
            Some(hsha)
        }
        None => None,
    };
    let d = Decision {
        schema: DECISION_SCHEMA.into(),
        id: o.id.into(),
        rule: o.rule.into(),
        action,
        why: o.why.trim().into(),
        decided_by: o.by.trim().into(),
        decided_at: at,
        from_version: o.from_version,
        to_version: o.to_version,
        to: o.to.map(str::to_string),
        to_sha256,
        dimensions: o.dimensions.to_vec(),
        superseded_by: None,
    };
    d.validate().map_err(bad)?;
    let found = crate::privacy::hits([("why".to_string(), d.why.as_str())]);
    if !found.is_empty() {
        return Err(AppError::check_failed_hint(crate::privacy::refusal("the decision", &found), "name people by role or handle; a decision is kept forever"));
    }
    if load(&dir)?.iter().any(|x| x.id == d.id) {
        return Err(AppError::structured("invalid_arguments", format!("decision {} already exists; decisions are never rewritten", d.id), Some("record a new decision under another id; the old one stays on file".into()), Some(json!({ "decision": d.id }))));
    }
    let digest = d.digest();
    let out = json!({ "decision": d, "digest": digest, "allows": allows, "dry_run": o.dry_run, "path": path(&dir).display().to_string() });
    if o.dry_run {
        return Ok(out);
    }
    let line = canonical(&serde_json::to_value(&d).unwrap_or(Value::Null));
    let store = Store::open_guarded(root)?;
    store.with_write_lock(|s| -> Result<Value> {
        let p = path(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| AppError::Io(dir.clone(), e))?;
        let mut text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(AppError::Io(p.clone(), e)),
        };
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
        text.push('\n');
        comparegraph_core::fsio::write_verified(&p, text.as_bytes())?;
        governance::append(
            s,
            root,
            &Action {
                verb: LOG_VERB.into(),
                by: d.decided_by.clone(),
                why: Some(d.why.clone()),
                inputs: json!({ "decision": d.id, "rule": d.rule, "action": d.action, "to": d.to, "digest": digest }),
                ..Default::default()
            },
        )?;
        Ok(Value::Null)
    })?;
    Ok(out)
}

/// `decisions`: every decision on file, each with whether the engine honours it.
pub fn list(root: &Path, reviews_root: Option<&Path>) -> Result<Value> {
    let dir = folder(root, reviews_root);
    let all = load(&dir)?;
    let (ok, not) = honoured(root, &dir)?;
    let ok_ids: BTreeSet<&str> = ok.iter().map(|d| d.id.as_str()).collect();
    let items: Vec<Value> = all
        .iter()
        .map(|d| {
            let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
            v["honoured"] = json!(ok_ids.contains(d.id.as_str()));
            v
        })
        .collect();
    let mut out = json!({ "items": items, "honoured": ok.len(), "not_honoured": not });
    if let Some(l) = unhonoured_limit(&not) {
        out["limitation_items"] = json!([l]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rubric_decision() -> Value {
        json!({"schema": "decision/1", "id": "d-1", "rule": "shop-review", "action": "loosen", "why": "the target was set before the redesign",
            "decided_by": "maintainer", "decided_at": "2026-12-10", "to": "shop-review-v2", "to_sha256": "ab"})
    }

    #[test]
    fn a_decision_needs_who_why_and_what_it_binds_to() {
        assert!(Decision::from_value(&rubric_decision()).is_ok());
        let with = |k: &str, v: Value| {
            let mut d = rubric_decision();
            d[k] = v;
            Decision::from_value(&d).unwrap_err()
        };
        assert!(with("why", json!(" ")).contains("why"));
        assert!(with("schema", json!("decision/2")).contains("schema"));
        assert!(with("action", json!("bless")).contains("unknown variant"));
        assert!(with("from_version", json!(1)).contains("not both"));
        assert!(with("extra", json!(1)).contains("unknown field"));
        let mut d = rubric_decision();
        d.as_object_mut().unwrap().remove("to_sha256");
        assert!(Decision::from_value(&d).unwrap_err().contains("sha256"));
        let mut d = rubric_decision();
        d.as_object_mut().unwrap().remove("decided_by");
        assert!(Decision::from_value(&d).unwrap_err().contains("missing decided_by"));
        // a rule loosening names a higher to_version
        let r = json!({"schema": "decision/1", "id": "d-2", "rule": "ui.min", "action": "loosen", "why": "w", "decided_by": "m", "decided_at": "2026-12-10", "from_version": 2, "to_version": 2});
        assert!(Decision::from_value(&r).unwrap_err().contains("higher to_version"));
    }

    #[test]
    fn a_rubric_decision_binds_to_the_head_snapshot_and_its_dimensions() {
        let mut d = Decision::from_value(&rubric_decision()).unwrap();
        let l = Loosening { dimension: "copy".into(), what: "target-lowered".into(), detail: String::new(), decision: None, allowed: false };
        assert!(d.allows_rubric("shop-review", "shop-review-v2", "ab", &l));
        assert!(!d.allows_rubric("shop-review", "shop-review-v2", "cd", &l), "another snapshot under the same name");
        assert!(!d.allows_rubric("shop-review", "shop-review-v3", "ab", &l));
        d.dimensions = vec!["layout".into()];
        assert!(!d.allows_rubric("shop-review", "shop-review-v2", "ab", &l), "another dimension");
        d.dimensions = vec![];
        d.superseded_by = Some("d-9".into());
        assert!(!d.allows_rubric("shop-review", "shop-review-v2", "ab", &l), "a superseded decision");
    }

    #[test]
    fn the_digest_ignores_key_order_and_sees_every_value() {
        let d = Decision::from_value(&rubric_decision()).unwrap();
        let mut v = rubric_decision();
        v["why"] = json!("the target was set before the redesign!");
        assert_ne!(d.digest(), Decision::from_value(&v).unwrap().digest());
        assert_eq!(d.digest(), Decision::from_value(&serde_json::from_str(&canonical(&rubric_decision())).unwrap()).unwrap().digest());
    }
}
