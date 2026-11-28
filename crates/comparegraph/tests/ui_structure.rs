//! CMP-UI-1 structure lane: the design copies of fixtures/ui-structure (three small static pages captured at 1440x900 and 390x844 by
//! tools/ui/design-capture.mjs) read as structure. Classes: classify (each page at both viewports), transitions, diff, flow_map, missing.
use assert_cmd::Command;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn fx() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ui-structure")
}
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy_dir(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}
fn cg(root: &Path, args: &[&str]) -> (i32, Value) {
    let out = Command::cargo_bin("comparegraph")
        .unwrap()
        .current_dir(root)
        .arg("--pretty")
        .arg("ui")
        .args(args)
        .output()
        .unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    (
        out.status.code().unwrap(),
        serde_json::from_str(&s).unwrap_or_else(|e| panic!("not json ({e}): {s}")),
    )
}
fn structure_of(v: &Value, screen: &str, viewport: &str) -> Value {
    let it = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["screen"] == screen)
        .unwrap_or_else(|| panic!("no screen {screen}"));
    it["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["viewport"] == viewport)
        .unwrap_or_else(|| panic!("no capture {viewport}"))["structure"]
        .clone()
}
fn kinds(s: &Value) -> Vec<String> {
    s["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["kind"].as_str().unwrap().to_string())
        .collect()
}

mod classify {
    use super::*;
    #[test]
    fn rail_sidebar_main_collapses_to_a_bottom_bar() {
        let (c, v) = cg(&fx(), &["structure", "fx", "--screen", "rail-sidebar-main"]);
        assert_eq!(c, 0, "{v}");
        let d = structure_of(&v, "rail-sidebar-main", "1440x900");
        assert_eq!(kinds(&d), ["rail", "list-pane", "main"]);
        assert_eq!(
            (
                d["navPlacement"].as_str(),
                d["navColumns"].as_u64(),
                d["contentColumns"].as_u64(),
                d["masterDetail"].as_bool()
            ),
            (Some("left-rail"), Some(1), Some(2), Some(true))
        );
        let rail = &d["regions"][0];
        assert_eq!(
            (rail["edge"].as_str(), rail["w"].as_f64()),
            (Some("left"), Some(56.0))
        );
        assert!(
            d["regions"][1]["scrolls"].as_bool().unwrap(),
            "the thread list scrolls on its own"
        );
        let p = structure_of(&v, "rail-sidebar-main", "390x844");
        assert_eq!(kinds(&p), ["main", "bottombar"]);
        assert_eq!(
            (
                p["navPlacement"].as_str(),
                p["navColumns"].as_u64(),
                p["masterDetail"].as_bool()
            ),
            (Some("bottom"), Some(0), Some(false))
        );
    }
    #[test]
    fn top_bar_layout_has_a_top_nav_and_one_column() {
        let (_, v) = cg(&fx(), &["structure", "fx", "--screen", "topbar"]);
        let d = structure_of(&v, "topbar", "1440x900");
        assert_eq!(kinds(&d), ["topbar", "main"]);
        assert_eq!(
            (
                d["navPlacement"].as_str(),
                d["navColumns"].as_u64(),
                d["contentColumns"].as_u64(),
                d["masterDetail"].as_bool()
            ),
            (Some("top"), Some(0), Some(1), Some(false))
        );
        assert_eq!(d["contentMaxWidth"].as_f64(), Some(960.0));
        let p = structure_of(&v, "topbar", "390x844");
        assert_eq!(
            p["navPlacement"], "none",
            "the links are hidden on the phone: {p}"
        );
    }
    #[test]
    fn master_detail_is_flagged_and_the_phone_shows_the_list_alone() {
        let (_, v) = cg(&fx(), &["structure", "fx", "--screen", "master-detail"]);
        let d = structure_of(&v, "master-detail", "1440x900");
        assert_eq!(kinds(&d), ["list-pane", "main"]);
        assert!(d["masterDetail"].as_bool().unwrap());
        assert_eq!(d["regions"][0]["w"].as_f64(), Some(360.0));
        let p = structure_of(&v, "master-detail", "390x844");
        assert_eq!(
            (
                kinds(&p),
                p["masterDetail"].as_bool(),
                p["contentColumns"].as_u64()
            ),
            (vec!["main".to_string()], Some(false), Some(1))
        );
    }
    #[test]
    fn tokens_and_components_are_derived() {
        let (_, v) = cg(
            &fx(),
            &[
                "structure",
                "fx",
                "--screen",
                "master-detail",
                "--viewport",
                "1440x900",
            ],
        );
        let c = &v["data"]["items"][0]["captures"][0];
        assert!(
            c["tokens"]["typeScale"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
            "{c}"
        );
        assert!(
            c["components"]["top"][0]["count"].as_u64().unwrap() >= 14,
            "the list rows repeat: {}",
            c["components"]
        );
    }
}

mod transitions {
    use super::*;
    fn pairs(v: &Value, screen: &str) -> Vec<(String, String)> {
        let it = v["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["screen"] == screen)
            .unwrap();
        it["transitions"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t["from"].as_str().unwrap().into(),
                    t["to"].as_str().unwrap().into(),
                )
            })
            .collect()
    }
    #[test]
    fn each_region_says_what_it_became() {
        let (_, v) = cg(&fx(), &["structure", "fx"]);
        assert_eq!(
            pairs(&v, "rail-sidebar-main"),
            [
                ("rail".into(), "bottombar".into()),
                ("list-pane".into(), "own screen".into())
            ]
        );
        assert_eq!(
            pairs(&v, "topbar"),
            [("top tabs".to_string(), "hidden".to_string())]
        );
        assert_eq!(
            pairs(&v, "master-detail"),
            [("list-pane".to_string(), "own screen".to_string())]
        );
    }
}

mod diff {
    use super::*;
    /// `ref` is the master-detail page captured under the screen name `rail-sidebar-main`: same screen, a different structure.
    fn two() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx().join("ui"), &d.path().join("ui"));
        let dir = d.path().join("ui/ref/design");
        std::fs::create_dir_all(&dir).unwrap();
        for vp in ["1440x900", "390x844"] {
            let mut s: Value = serde_json::from_str(
                &std::fs::read_to_string(
                    d.path()
                        .join(format!("ui/fx/design/master-detail-{vp}-ref.json")),
                )
                .unwrap(),
            )
            .unwrap();
            s["product"] = json!("ref");
            s["screen"] = json!("rail-sidebar-main");
            std::fs::write(
                dir.join(format!("rail-sidebar-main-{vp}-ref.json")),
                s.to_string(),
            )
            .unwrap();
        }
        d
    }
    #[test]
    fn two_products_differ_in_words() {
        let d = two();
        let (c, v) = cg(
            d.path(),
            &[
                "structure-diff",
                "--ours",
                "fx",
                "--ref",
                "ref",
                "--screen",
                "rail-sidebar-main",
            ],
        );
        assert_eq!(c, 0, "{v}");
        let item = &v["data"]["items"][0];
        let desk: Vec<&str> = item["viewports"][0]["differences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        assert!(
            desk.contains(&"navigation placement: left-rail vs none"),
            "{desk:?}"
        );
        assert!(
            desk.contains(&"navigation columns before content: 1 vs 0"),
            "{desk:?}"
        );
        assert!(desk.contains(&"rail regions: 1 vs 0"), "{desk:?}");
        let tr: Vec<&str> = item["transitions"]["differences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        assert!(
            tr.contains(&"rail on the narrow screen: bottombar vs absent"),
            "{tr:?}"
        );
        assert!(item["differenceCount"].as_u64().unwrap() >= 4);
    }
    #[test]
    fn identical_structures_have_no_differences() {
        let d = two();
        let (_, v) = cg(d.path(), &["structure-diff", "--ours", "fx", "--ref", "fx"]);
        for it in v["data"]["items"].as_array().unwrap() {
            assert_eq!(it["differenceCount"], 0, "{it}");
        }
    }
}

mod flow_map {
    use super::*;
    #[test]
    fn the_walk_is_a_map_with_captures_attached_and_one_page() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx().join("ui"), &d.path().join("ui"));
        let g = json!({
            "schema": "ui-graph/1", "product": "fx", "version": "t", "viewport": "1440x900", "seat": "ref", "start": "topbar",
            "nodes": [
                {"id": "topbar", "state": "populated", "route": "/", "domHash": "a"},
                {"id": "master-detail", "state": "populated", "route": "/inbox", "domHash": "b"}
            ],
            "edges": [
                {"from": "topbar", "action": {"kind": "link", "name": "Open inbox", "region": "topbar"}, "to": "master-detail", "effect": "navigate"},
                {"from": "master-detail", "action": {"kind": "button", "name": "Back", "region": "main"}, "to": "topbar", "effect": "navigate"}
            ]
        });
        std::fs::create_dir_all(d.path().join("ui/fx/graph")).unwrap();
        std::fs::write(
            d.path().join("ui/fx/graph/1440x900-ref.json"),
            g.to_string(),
        )
        .unwrap();
        let page = d.path().join("map.html");
        let (c, v) = cg(
            d.path(),
            &["flow-map", "fx", "--out", page.to_str().unwrap()],
        );
        assert_eq!(c, 0, "{v}");
        let m = v["data"]["mermaid"].as_str().unwrap();
        assert!(
            m.contains("n_topbar -->|\"Open inbox\"| n_master_detail"),
            "{m}"
        );
        assert_eq!(v["data"]["steps"].as_array().unwrap().len(), 2);
        let caps = v["data"]["screens"][1]["captures"].as_array().unwrap();
        assert_eq!(
            caps.len(),
            2,
            "both viewports of master-detail are attached: {caps:?}"
        );
        let html = std::fs::read_to_string(&page).unwrap();
        assert!(
            html.contains("class=\"mermaid\"")
                && html.contains("Open inbox")
                && html.contains("master-detail")
        );
    }
}

mod missing {
    use super::*;
    #[test]
    fn a_product_without_design_copies_is_not_found_and_says_how_to_capture() {
        let (c, v) = cg(&fx(), &["structure", "nope"]);
        assert_ne!(c, 0);
        assert!(v.to_string().contains("design-capture.mjs"), "{v}");
    }
    #[test]
    fn a_broken_design_copy_is_listed_not_read() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx().join("ui"), &d.path().join("ui"));
        std::fs::write(
            d.path().join("ui/fx/design/bad-1440x900-ref.json"),
            "{\"schema\":\"ui-design/9\"}",
        )
        .unwrap();
        let (c, v) = cg(d.path(), &["structure", "fx"]);
        assert_eq!(c, 0, "{v}");
        assert!(
            format!(
                "{} {}",
                v["evidence"]["limitations"], v["data"]["limitation_items"]
            )
            .contains("invalid_evidence"),
            "{v}"
        );
    }
    #[test]
    fn archetype_structure_limits_judge_a_capture() {
        let d = tempfile::tempdir().unwrap();
        copy_dir(&fx().join("ui"), &d.path().join("ui"));
        std::fs::write(d.path().join("ui/archetypes.json"), json!({"archetypes": {"dashboard": {"structure": {"desktop": {"navColumns": "<=0", "navPlacement": ["left-rail"]}, "phone": {"navPlacement": ["bottom"]}}}}}).to_string()).unwrap();
        let (_, v) = cg(
            d.path(),
            &["structure", "fx", "--screen", "rail-sidebar-main"],
        );
        let caps = v["data"]["items"][0]["captures"].as_array().unwrap();
        let by = |vp: &str| {
            caps.iter().find(|c| c["viewport"] == vp).unwrap()["structureChecks"].clone()
        };
        assert_eq!(
            by("1440x900"),
            json!([{"id": "navColumns", "value": 1, "limit": "<=0", "pass": false}, {"id": "navPlacement", "value": "left-rail", "limit": ["left-rail"], "pass": true}])
        );
        assert_eq!(by("390x844")[0]["pass"], true);
    }
}
