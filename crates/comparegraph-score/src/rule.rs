// Ported from scoregraph v0 (https://github.com/MassRelayAI/scoregraph, commit bbfc818), Copyright 2026 The scoregraph
// authors, Apache-2.0: `Rule`, `Outcome`, `Mode`, `RuleState`, `FixtureRef` and `Rule::validate`/`eval` from
// crates/scoregraph-core/src/model.rs; `resolve_fixture`, the rules folder, `self_test_rule`, `require_self_test` and
// `is_looser` from crates/scoregraph-core/src/ruleset.rs.
// Changed here: errors are `String`; `family` is a token, not a closed enum (a rubric kind or any family name); the id is
// checked by hand (no regex); decisions, profiles and the ruleset digest are not ported.
//! Executable rules (`rule/1`): a versioned check over facts with a red and a green fixture.
//!
//! ```text
//! <dir>/rules/<rule id>.json     one rule/1 per file
//! <dir>/fixtures/...             fixture files a rule names by relative path
//! ```
//! Every use of a rule starts with the self-test: each active rule must FAIL its red fixture and PASS its green one. A rule
//! that does not is `broken` and the run refuses: a guard never seen to fail is not known to work, and a check hollowed out
//! to always pass is caught here. The engine evaluates a rule over facts it is handed; it never produces a fact.
use crate::check;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const RULE_SCHEMA: &str = "rule/1";
pub const RULE_REQUIRED: [&str; 12] =
    ["schema", "id", "version", "title", "family", "kind", "mode", "weight", "check", "red", "green", "owner"];
pub const KINDS: [&str; 2] = ["deterministic", "judged"];

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Pass,
    Partial,
    Fail,
    Unmeasured,
    Blocked,
}

impl Outcome {
    /// pass 1, partial 0.5, fail 0; unmeasured and blocked are not measured.
    pub fn value(self) -> Option<f64> {
        match self {
            Outcome::Pass => Some(1.0),
            Outcome::Partial => Some(0.5),
            Outcome::Fail => Some(0.0),
            Outcome::Unmeasured | Outcome::Blocked => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Partial => "partial",
            Outcome::Fail => "fail",
            Outcome::Unmeasured => "unmeasured",
            Outcome::Blocked => "blocked",
        }
    }
}

/// How much a rule may decide. Ordered: advisory < warn < blocking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Advisory,
    Warn,
    Blocking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RuleState {
    #[default]
    Active,
    Draft,
    Retired,
}

/// A fixture: inline facts (`{"facts": {...}}`) or a path to such a file, relative to the rules directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FixtureRef {
    Path(String),
    Inline { facts: Map<String, Value> },
}

/// `rule/1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub schema: String,
    /// `<family>.<name>[.<name>...]`, lowercase.
    pub id: String,
    /// Starts at 1; any change to the check, weight, mode or fixtures is a new version.
    pub version: u32,
    pub title: String,
    /// The first part of the id: a rubric kind (`ui`, `engine`, `flow`) or any other family name.
    pub family: String,
    /// `deterministic` or `judged`.
    pub kind: String,
    pub mode: Mode,
    pub weight: f64,
    pub check: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<Value>,
    pub red: FixtureRef,
    pub green: FixtureRef,
    /// A screen, module or team that answers for the rule.
    pub owner: String,
    /// The findings or feedback ids this rule keeps closed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_feedback: Vec<String>,
    /// Feature ids this rule proves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    #[serde(default)]
    pub state: RuleState,
    /// The decision that allowed a retirement, a loosening or a judged rule to block (free text here: an id the caller keeps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// For a judged rule: digest of prompt, model id, reference set and rubric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge_digest: Option<String>,
}

fn id_ok(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    let chars = |s: &str| s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    parts.len() >= 2
        && parts[0].bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && parts.iter().all(|p| !p.is_empty() && chars(p) && !p.starts_with('-'))
}

impl Rule {
    pub fn from_value(v: &Value) -> Result<Rule> {
        let Some(o) = v.as_object() else { return Err("rule: not a JSON object".into()) };
        if let Some(missing) = RULE_REQUIRED.iter().find(|k| !o.contains_key(**k)) {
            return Err(format!("rule: required field `{missing}` is missing"));
        }
        let r: Rule = serde_json::from_value(v.clone()).map_err(|e| format!("rule: {e}"))?;
        r.validate()?;
        Ok(r)
    }

    pub fn validate(&self) -> Result<()> {
        let id = &self.id;
        if self.schema != RULE_SCHEMA {
            return Err(format!("rule {id}: schema must be `{RULE_SCHEMA}`"));
        }
        if !id_ok(id) {
            return Err(format!("rule {id}: id must be `<family>.<name>`, lowercase, dot separated"));
        }
        if id.split('.').next() != Some(self.family.as_str()) {
            return Err(format!("rule {id}: id must start with its family `{}.`", self.family));
        }
        if self.version == 0 {
            return Err(format!("rule {id}: version starts at 1"));
        }
        if !(self.weight.is_finite() && self.weight > 0.0) {
            return Err(format!("rule {id}: weight must be a positive number"));
        }
        if !KINDS.contains(&self.kind.as_str()) {
            return Err(format!("rule {id}: kind must be one of {}", KINDS.join(", ")));
        }
        if self.kind == "judged" && self.mode == Mode::Blocking && self.decision.is_none() {
            return Err(format!("rule {id}: a judged rule blocks nothing until a decision promotes it (set `decision`)"));
        }
        if self.title.trim().is_empty() || self.owner.trim().is_empty() {
            return Err(format!("rule {id}: title and owner are required"));
        }
        if self.state == RuleState::Retired && self.decision.is_none() {
            return Err(format!("rule {id}: a retired rule names the decision that retired it"));
        }
        check::validate(&self.check).map_err(|e| format!("rule {id}: check: {e}"))?;
        if let Some(p) = &self.partial {
            check::validate(p).map_err(|e| format!("rule {id}: partial: {e}"))?;
        }
        Ok(())
    }

    /// The outcome of this rule over facts: check true = pass; false = partial when `partial` holds, else fail; unknown = unmeasured.
    pub fn eval(&self, facts: &Map<String, Value>) -> Outcome {
        match check::eval(&self.check, facts) {
            check::Tri::True => Outcome::Pass,
            check::Tri::Unknown => Outcome::Unmeasured,
            check::Tri::False => match self.partial.as_ref().map(|p| check::eval(p, facts)) {
                Some(check::Tri::True) => Outcome::Partial,
                _ => Outcome::Fail,
            },
        }
    }
}

/// A rule's resolved (red facts, green facts).
pub type Fixtures = (Map<String, Value>, Map<String, Value>);

/// The facts of a fixture file or of any `{"facts": {...}}` document.
pub fn facts_of(text: &str, name: &str) -> Result<Map<String, Value>> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("{name}: {e}"))?;
    match v.get("facts").and_then(Value::as_object) {
        Some(m) => Ok(m.clone()),
        None => Err(format!("{name} needs a `facts` object")),
    }
}

pub fn resolve_fixture(dir: &Path, f: &FixtureRef, rule: &str) -> Result<Map<String, Value>> {
    match f {
        FixtureRef::Inline { facts } => Ok(facts.clone()),
        FixtureRef::Path(p) => {
            if p.contains("..") || Path::new(p).is_absolute() {
                return Err(format!("rule {rule}: fixture path `{p}` must stay inside the rules directory"));
            }
            let text = std::fs::read_to_string(dir.join(p)).map_err(|e| format!("rule {rule}: fixture {p}: {e}"))?;
            facts_of(&text, &format!("rule {rule}: fixture {p}"))
        }
    }
}

/// One rule with its resolved fixtures.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub rule: Rule,
    pub fixtures: Fixtures,
}

/// Every rule of `<dir>/rules/*.json`, sorted by file name, each with its fixtures read.
pub fn load_dir(dir: &Path) -> Result<Vec<Loaded>> {
    let rdir = dir.join("rules");
    if !rdir.is_dir() {
        return Err(format!("{}: no rules/ folder", dir.display()));
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&rdir)
        .map_err(|e| format!("{}: {e}", rdir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    let mut out = vec![];
    for p in paths {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        let rule = Rule::from_value(&v).map_err(|e| format!("{}: {e}", p.display()))?;
        if p.file_stem().and_then(|s| s.to_str()) != Some(rule.id.as_str()) {
            return Err(format!("{}: file name must be `{}.json`", p.display(), rule.id));
        }
        let red = resolve_fixture(dir, &rule.red, &rule.id)?;
        let green = resolve_fixture(dir, &rule.green, &rule.id)?;
        out.push(Loaded { rule, fixtures: (red, green) });
    }
    Ok(out)
}

/// One rule's self-test.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelfTest {
    pub rule: String,
    pub version: u32,
    pub red: Outcome,
    pub green: Outcome,
    pub ok: bool,
}

pub fn self_test_rule(r: &Rule, fx: &Fixtures) -> SelfTest {
    let red = r.eval(&fx.0);
    let green = r.eval(&fx.1);
    SelfTest { rule: r.id.clone(), version: r.version, red, green, ok: red == Outcome::Fail && green == Outcome::Pass }
}

/// The self-test of every active rule.
pub fn self_test(rules: &[Loaded]) -> Vec<SelfTest> {
    rules.iter().filter(|l| l.rule.state == RuleState::Active).map(|l| self_test_rule(&l.rule, &l.fixtures)).collect()
}

/// Run the self-test and refuse when any rule is broken or when there is no active rule at all.
pub fn require_self_test(rules: &[Loaded]) -> Result<Vec<SelfTest>> {
    let t = self_test(rules);
    if t.is_empty() {
        return Err("no active rule; a suite of zero rules proves nothing".into());
    }
    let broken: Vec<String> = t
        .iter()
        .filter(|x| !x.ok)
        .map(|x| format!("{}@{} (red fixture gave {}, green gave {})", x.rule, x.version, x.red.as_str(), x.green.as_str()))
        .collect();
    if broken.is_empty() {
        Ok(t)
    } else {
        Err(format!("self-test: broken rule(s), a rule must fail its red fixture and pass its green one: {}", broken.join("; ")))
    }
}

/// True when `new` lets through something `old` held back, measured on probes: a fact set where `old` fails and `new` passes or
/// is partial, or `old` is partial and `new` passes. Measured, not proven: it sees only the fact sets it is handed.
pub fn is_looser(old: &Rule, new: &Rule, probes: &[&Map<String, Value>]) -> bool {
    probes
        .iter()
        .any(|f| matches!((old.eval(f), new.eval(f)), (Outcome::Fail, Outcome::Pass | Outcome::Partial) | (Outcome::Partial, Outcome::Pass)))
}

/// One active rule evaluated over one fact set.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evaluated {
    pub rule: String,
    pub version: u32,
    pub mode: Mode,
    pub outcome: Outcome,
}

/// Every active rule over `facts`, after the self-test (a broken rule refuses the whole evaluation).
pub fn evaluate(rules: &[Loaded], facts: &Map<String, Value>) -> Result<Vec<Evaluated>> {
    require_self_test(rules)?;
    Ok(rules
        .iter()
        .filter(|l| l.rule.state == RuleState::Active)
        .map(|l| Evaluated { rule: l.rule.id.clone(), version: l.rule.version, mode: l.rule.mode, outcome: l.rule.eval(facts) })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(id: &str, check: Value, red: Value, green: Value) -> Value {
        json!({"schema": "rule/1", "id": id, "version": 1, "title": "t", "family": id.split('.').next().unwrap(),
            "kind": "deterministic", "mode": "blocking", "weight": 1, "check": check,
            "red": {"facts": red}, "green": {"facts": green}, "owner": "o"})
    }
    fn loaded(v: &Value) -> Loaded {
        let rule = Rule::from_value(v).unwrap();
        let fx = (resolve_fixture(Path::new("."), &rule.red, &rule.id).unwrap(), resolve_fixture(Path::new("."), &rule.green, &rule.id).unwrap());
        Loaded { rule, fixtures: fx }
    }
    fn ge(n: i64) -> Value {
        json!({"fact": "x", "op": "ge", "value": n})
    }

    #[test]
    fn a_rule_that_fails_red_and_passes_green_is_ok() {
        let l = loaded(&rule("ui.min", ge(44), json!({"x": 30}), json!({"x": 48})));
        let t = require_self_test(&[l]).unwrap();
        assert_eq!((t[0].red, t[0].green, t[0].ok), (Outcome::Fail, Outcome::Pass, true));
    }

    #[test]
    fn a_hollow_check_that_passes_its_red_fixture_is_broken_and_refuses() {
        // the check was hollowed out to always pass: red must still fail, so the self-test goes red
        let l = loaded(&rule("ui.min", ge(0), json!({"x": 30}), json!({"x": 48})));
        assert!(!self_test(std::slice::from_ref(&l))[0].ok);
        let e = require_self_test(&[l]).unwrap_err();
        assert!(e.contains("ui.min@1 (red fixture gave pass, green gave pass)"), "{e}");
    }

    #[test]
    fn a_rule_that_fails_its_green_fixture_or_cannot_measure_it_is_broken() {
        let l = loaded(&rule("ui.min", ge(100), json!({"x": 30}), json!({"x": 48})));
        assert!(require_self_test(&[l]).is_err());
        // a fixture without the fact is unmeasured, never a silent pass
        let l = loaded(&rule("ui.min", ge(44), json!({"x": 30}), json!({"y": 48})));
        assert_eq!(self_test(&[l])[0].green, Outcome::Unmeasured);
    }

    #[test]
    fn zero_active_rules_refuse() {
        assert!(require_self_test(&[]).unwrap_err().contains("zero rules"));
        let mut v = rule("ui.min", ge(44), json!({"x": 30}), json!({"x": 48}));
        v["state"] = json!("draft");
        assert!(require_self_test(&[loaded(&v)]).is_err());
    }

    #[test]
    fn partial_and_missing_facts() {
        let mut v = rule("ui.min", ge(44), json!({"x": 30}), json!({"x": 48}));
        v["partial"] = ge(40);
        let r = loaded(&v).rule;
        let f = |x: Value| x.as_object().unwrap().clone();
        assert_eq!(r.eval(&f(json!({"x": 42}))), Outcome::Partial);
        assert_eq!(r.eval(&f(json!({"x": 10}))), Outcome::Fail);
        assert_eq!(r.eval(&f(json!({}))), Outcome::Unmeasured);
    }

    #[test]
    fn bad_rules_are_refused_with_the_reason() {
        let base = rule("ui.min", ge(44), json!({"x": 30}), json!({"x": 48}));
        let with = |k: &str, val: Value| {
            let mut v = base.clone();
            v[k] = val;
            Rule::from_value(&v).unwrap_err()
        };
        assert!(with("schema", json!("rule/2")).contains("schema"));
        assert!(with("id", json!("Ui.Min")).contains("lowercase"));
        assert!(with("id", json!("nav.min")).contains("start with its family"));
        assert!(with("version", json!(0)).contains("version starts at 1"));
        assert!(with("weight", json!(0)).contains("weight"));
        assert!(with("kind", json!("guess")).contains("kind"));
        assert!(with("check", json!({"fact": "x", "op": "zz", "value": 1})).contains("unknown op"));
        assert!(with("extra", json!(1)).contains("unknown field"));
        let mut judged = base.clone();
        judged["kind"] = json!("judged");
        assert!(Rule::from_value(&judged).unwrap_err().contains("judged rule blocks nothing"));
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove("owner");
        assert!(Rule::from_value(&missing).unwrap_err().contains("`owner` is missing"));
    }

    #[test]
    fn looser_is_measured_on_the_probes() {
        let old = loaded(&rule("ui.min", ge(44), json!({"x": 30}), json!({"x": 48})));
        let new = loaded(&rule("ui.min", ge(20), json!({"x": 10}), json!({"x": 48})));
        // the old red fixture (30) fails under the old rule and passes under the new one
        assert!(is_looser(&old.rule, &new.rule, &[&old.fixtures.0, &old.fixtures.1]));
        assert!(!is_looser(&new.rule, &old.rule, &[&old.fixtures.0, &old.fixtures.1, &new.fixtures.0]));
    }

    #[test]
    fn a_folder_of_rules_loads_sorted_with_file_fixtures_and_refuses_an_escape() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("rules")).unwrap();
        std::fs::create_dir_all(d.path().join("fixtures")).unwrap();
        let mut v = rule("ui.min", ge(44), json!({}), json!({}));
        v["red"] = json!("fixtures/red.json");
        v["green"] = json!("fixtures/green.json");
        std::fs::write(d.path().join("rules/ui.min.json"), v.to_string()).unwrap();
        std::fs::write(d.path().join("rules/flow.a.json"), rule("flow.a", ge(1), json!({"x": 0}), json!({"x": 1})).to_string()).unwrap();
        std::fs::write(d.path().join("fixtures/red.json"), r#"{"facts": {"x": 30}}"#).unwrap();
        std::fs::write(d.path().join("fixtures/green.json"), r#"{"facts": {"x": 48}}"#).unwrap();
        let rules = load_dir(d.path()).unwrap();
        assert_eq!(rules.iter().map(|l| l.rule.id.as_str()).collect::<Vec<_>>(), ["flow.a", "ui.min"]);
        assert_eq!(require_self_test(&rules).unwrap().len(), 2);
        let out = evaluate(&rules, json!({"x": 45}).as_object().unwrap()).unwrap();
        assert_eq!(out.iter().map(|e| e.outcome).collect::<Vec<_>>(), [Outcome::Pass, Outcome::Pass]);
        // a wrong file name and a path that leaves the folder are refused
        v["red"] = json!("../red.json");
        std::fs::write(d.path().join("rules/ui.min.json"), v.to_string()).unwrap();
        assert!(load_dir(d.path()).unwrap_err().contains("must stay inside"));
        std::fs::remove_file(d.path().join("rules/ui.min.json")).unwrap();
        std::fs::write(d.path().join("rules/other.json"), rule("flow.b", ge(1), json!({"x": 0}), json!({"x": 1})).to_string()).unwrap();
        assert!(load_dir(d.path()).unwrap_err().contains("file name must be"));
    }
}
