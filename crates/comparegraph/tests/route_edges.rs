//! Cross-language route edges: a registered route (axum, express, fastapi) is a `route` node, a client call that names its path
//! is a `calls_route` edge, a handler gets `routes_to`. `dead-code`, `entry-points` and `impact` read them. Drives the binary.
use comparegraph::application::{add::add_repo, build::build_repo};
use comparegraph::providers::BuildOptions;
use std::process::Command;

fn commit_all(d: &std::path::Path, msg: &str) {
    for args in [
        vec!["add", "."],
        vec![
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            msg,
        ],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(d)
            .args(&args)
            .status()
            .unwrap()
            .success());
    }
}
fn clone_with(files: &[(&str, &str)]) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for (p, c) in files {
        let f = d.path().join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, c).unwrap();
    }
    std::fs::write(
        d.path().join("LICENSE"),
        "MIT License\n\nCopyright (c) 2026 S\n",
    )
    .unwrap();
    assert!(Command::new("git")
        .arg("-C")
        .arg(d.path())
        .args(["init", "-q"])
        .status()
        .unwrap()
        .success());
    commit_all(d.path(), "x");
    d
}
fn cc(root: &std::path::Path) -> assert_cmd::Command {
    let mut c = assert_cmd::Command::cargo_bin("comparegraph").unwrap();
    c.arg("--root").arg(root);
    c
}
fn json(a: assert_cmd::assert::Assert) -> serde_json::Value {
    serde_json::from_slice(&a.get_output().stdout).unwrap()
}
const AXUM: &str = "use axum::{routing::{get, post}, Router};
fn app() -> Router {
    Router::new()
        .route(\"/api/rooms\", get(list_rooms).post(create_room))
        .route(\"/api/rooms/:id/runway\", get(room_runway))
        .route(\"/health\", get(health))
        .route(\"/m\", get(Api::m_list))
        .nest(\"/v2\", Router::new().route(\"/ping\", get(ping)))
}
async fn list_rooms() {}
async fn create_room() {}
async fn room_runway() {}
async fn health() {}
async fn ping() {}
async fn lonely() {}
struct Api;
impl Api {
    async fn m_list() {}
    async fn m_lonely() {}
}
";
const CLIENT: &str = "const get = <T>(p: string): Promise<T> => fetch(p).then(r => r.json());
export async function loadRooms() { return get<Room[]>(`/rooms`); }
export function runway(id: string) { return get<Runway>(`/rooms/${encodeURIComponent(id)}/runway`); }
export async function createRoom() { return fetch(\"/api/rooms\", { method: \"POST\" }); }
export function ping2() { return fetch(\"/api/v2/ping\"); }
// fetch(\"/api/health\") only in a comment
";
const EXPRESS: &str = "const express = require('express');
const app = express();
function listUsers(req, res) {}
app.get('/users', listUsers);
app.post('/users/:uid/ban', banUser);
function banUser(req, res) {}
";
const FASTAPI: &str = "from fastapi import FastAPI
app = FastAPI()

@app.get(\"/items/{item_id}\")
async def read_item(item_id):
    return 1
";

fn built() -> (tempfile::TempDir, tempfile::TempDir) {
    let ws = tempfile::tempdir().unwrap();
    let r = clone_with(&[
        ("server/src/main.rs", AXUM),
        ("web/src/api.ts", CLIENT),
        ("node/app.js", EXPRESS),
        ("py/main.py", FASTAPI),
        (
            "server/tests/route_test.rs",
            "fn t() { let _ = Router::new().route(\"/only-in-test\", get(x)); }
",
        ),
    ]);
    add_repo(ws.path(), r.path(), Some("r"), true).unwrap();
    build_repo(ws.path(), "r", "reference", &BuildOptions::default()).unwrap();
    (ws, r)
}
fn edges(ws: &std::path::Path, kind: &str) -> Vec<(String, String, f64)> {
    let v = json(
        cc(ws)
            .args(["export", "json", "--repo", "r"])
            .assert()
            .success(),
    );
    let v = if v.get("data").is_some() {
        v["data"].clone()
    } else {
        v
    };
    let mut out: Vec<(String, String, f64)> = v["repos"][0]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| {
            (
                e["source_qn"].as_str().unwrap().to_string(),
                e["target_qn"].as_str().unwrap().to_string(),
                e["confidence"].as_f64().unwrap(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

#[test]
fn client_calls_link_to_routes_with_params_prefix_and_templates() {
    let (ws, _r) = built();
    let e = edges(ws.path(), "calls_route");
    let has = |s: &str, t: &str| e.iter().any(|x| x.0 == s && x.1 == t && x.2 == 0.5);
    assert!(has("web/src/api.ts::loadRooms", "route:/rooms"), "{e:?}");
    assert!(
        has("web/src/api.ts::runway", "route:/rooms/{}/runway"),
        "{e:?}"
    );
    assert!(has("web/src/api.ts::createRoom", "route:/rooms"), "{e:?}");
    assert!(
        has("web/src/api.ts::ping2", "route:/ping"),
        "a /v2 nest prefix is tried: {e:?}"
    );
    assert!(
        !e.iter().any(|x| x.1 == "route:/health"),
        "a commented call is no call: {e:?}"
    );
    assert!(
        e.iter().all(|x| x.2 < 1.0),
        "a path match is a name match across files, never 1.0"
    );
}

#[test]
fn handlers_get_routes_to_and_test_files_register_nothing() {
    let (ws, _r) = built();
    let e = edges(ws.path(), "routes_to");
    let has = |s: &str, t: &str| e.iter().any(|x| x.0 == s && x.1 == t);
    assert!(has("route:/rooms", "server/src/main.rs::list_rooms"));
    assert!(has("route:/rooms", "server/src/main.rs::create_room"));
    assert!(has(
        "route:/rooms/{}/runway",
        "server/src/main.rs::room_runway"
    ));
    assert!(
        has("route:/users", "node/app.js::listUsers"),
        "express: {e:?}"
    );
    assert!(
        has("route:/users/{}/ban", "node/app.js::banUser"),
        "express: {e:?}"
    );
    assert!(
        has("route:/items/{}", "py/main.py::read_item"),
        "fastapi: {e:?}"
    );
    assert!(!e.iter().any(|x| x.0.contains("only-in-test")));
}

#[test]
fn dead_code_keeps_registered_handlers_and_lists_routes_without_a_client() {
    let (ws, _r) = built();
    let v = json(cc(ws.path()).args(["dead-code", "r"]).assert().success());
    let names: Vec<String> = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["qualified_name"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !names.iter().any(|n| n.ends_with("::list_rooms")
            || n.ends_with("::room_runway")
            || n.ends_with("::m_list")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|n| n.ends_with("::m_lonely")),
        "a method no route names stays a candidate: {names:?}"
    );
    let r: Vec<String> = v["data"]["routes_without_client"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["qualified_name"].as_str().unwrap().to_string())
        .collect();
    assert!(r.contains(&"route:/health".to_string()), "{r:?}");
    assert!(!r.contains(&"route:/rooms".to_string()), "{r:?}");
}

#[test]
fn impact_of_a_handler_reaches_the_client_that_calls_its_route() {
    let (ws, _r) = built();
    let v = json(
        cc(ws.path())
            .args(["impact", "r", "server/src/main.rs::room_runway"])
            .assert()
            .success(),
    );
    let items = serde_json::to_string(&v["data"]["items"]).unwrap();
    assert!(items.contains("route:/rooms/{}/runway"), "{items}");
    assert!(items.contains("web/src/api.ts::runway"), "{items}");
}

#[test]
fn entry_points_list_routes() {
    let (ws, _r) = built();
    let v = json(cc(ws.path()).args(["entry-points", "r"]).assert().success());
    let s = serde_json::to_string(&v["data"]["items"]).unwrap();
    assert!(s.contains("route:/health"), "{s}");
}
