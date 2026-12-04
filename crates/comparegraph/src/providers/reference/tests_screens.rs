//! Screens, navigation and native client calls on `fixtures/surfaces/app` (expo-router, React Navigation, Next, SwiftUI, Compose).
use super::*;
use crate::domain::{EdgeKind, NodeKind};
use std::sync::OnceLock;

fn fixture() -> &'static BuildOutput {
    static OUT: OnceLock<BuildOutput> = OnceLock::new();
    OUT.get_or_init(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surfaces/app");
        ReferenceProvider.build(&root, &BuildOptions::default()).unwrap()
    })
}
fn screens() -> Vec<String> {
    let mut v: Vec<String> = fixture().nodes.iter().filter(|n| n.kind == NodeKind::Screen).map(|n| n.qualified_name.clone()).collect();
    v.sort();
    v
}
fn nav(a: &str, b: &str) -> Option<f64> {
    fixture().edges_by_qn.iter().find(|e| e.0 == EdgeKind::NavigatesTo && e.1 == a && e.2 == b).map(|e| e.3)
}
#[test]
fn expo_router_files_are_screens_and_layouts_are_not() {
    let s = screens();
    for want in ["screen:expo:/", "screen:expo:/settings", "screen:expo:/profile/:id", "screen:expo:/+not-found"] {
        assert!(s.contains(&want.to_string()), "{want} in {s:?}");
    }
    assert!(!s.iter().any(|x| x.contains("_layout") || x.contains("+api") || x.contains("users")), "{s:?}");
}
#[test]
fn expo_links_and_router_push_navigate_at_half_confidence() {
    assert_eq!(nav("screen:expo:/", "screen:expo:/settings"), Some(0.5));
    assert_eq!(nav("screen:expo:/", "screen:expo:/profile/:id"), Some(0.5));
}
#[test]
fn next_app_router_pages_are_screens_and_push_navigates() {
    let s = screens();
    for want in ["screen:next:/", "screen:next:/rooms", "screen:next:/rooms/:id"] {
        assert!(s.contains(&want.to_string()), "{want} in {s:?}");
    }
    assert_eq!(nav("screen:next:/", "screen:next:/rooms"), Some(0.5));
    assert_eq!(nav("screen:next:/rooms", "screen:next:/rooms/:id"), Some(0.5));
}
#[test]
fn react_navigation_screens_resolve_their_component_file_and_navigate_by_name() {
    let s = screens();
    for want in ["screen:rn:Home", "screen:rn:Details", "screen:rn:Inbox"] {
        assert!(s.contains(&want.to_string()), "{want} in {s:?}");
    }
    let home = fixture().nodes.iter().find(|n| n.qualified_name == "screen:rn:Home").unwrap();
    assert_eq!(home.path, "rn/src/HomeScreen.tsx");
    assert_eq!(nav("screen:rn:Home", "screen:rn:Details"), Some(0.5));
    assert_eq!(nav("screen:rn:Details", "screen:rn:Home"), Some(0.5));
}
#[test]
fn swiftui_destinations_tabs_and_links_are_screens_but_unused_views_are_not() {
    let s = screens();
    for want in ["screen:swiftui:HomeView", "screen:swiftui:DetailView", "screen:swiftui:SettingsView", "screen:swiftui:RoomView", "screen:swiftui:RootView"] {
        assert!(s.contains(&want.to_string()), "{want} in {s:?}");
    }
    assert!(!s.contains(&"screen:swiftui:Badge".to_string()), "{s:?}");
    assert_eq!(nav("screen:swiftui:HomeView", "screen:swiftui:DetailView"), Some(1.0));
    assert_eq!(nav("screen:swiftui:HomeView", "screen:swiftui:RoomView"), Some(1.0));
    assert_eq!(nav("screen:swiftui:RootView", "screen:swiftui:HomeView"), Some(1.0));
    assert_eq!(nav("screen:swiftui:RootView", "screen:swiftui:SettingsView"), Some(1.0));
}
#[test]
fn compose_routes_name_their_screen_function_and_navigate_by_route_literal() {
    let s = screens();
    for want in ["screen:compose:HomeScreen", "screen:compose:DetailScreen", "screen:compose:SettingsScreen"] {
        assert!(s.contains(&want.to_string()), "{want} in {s:?}");
    }
    assert_eq!(nav("screen:compose:HomeScreen", "screen:compose:DetailScreen"), Some(0.5));
    assert_eq!(nav("screen:compose:HomeScreen", "screen:compose:SettingsScreen"), Some(0.5));
}
#[test]
fn shared_view_models_render_in_swiftui_and_compose_screens() {
    let r = |a: &str, b: &str| fixture().edges_by_qn.iter().find(|e| e.0 == EdgeKind::Renders && e.1 == a && e.2 == b).map(|e| e.3);
    assert_eq!(r("screen:compose:HomeScreen", "viewmodel:RoomsViewModel"), Some(0.5));
    assert_eq!(r("screen:swiftui:HomeView", "viewmodel:RoomsViewModel"), Some(0.5));
    assert_eq!(r("screen:compose:SettingsScreen", "viewmodel:SettingsViewModel"), Some(0.5));
    assert!(fixture().nodes.iter().any(|n| n.qualified_name == "viewmodel:RoomsViewModel" && n.path.contains("commonMain")));
}

#[test]
fn screen_graph_is_deterministic() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surfaces/app");
    let again = ReferenceProvider.build(&root, &BuildOptions::default()).unwrap();
    let key = |o: &BuildOutput| {
        let mut v: Vec<String> = o.edges_by_qn.iter().filter(|e| e.0 == EdgeKind::NavigatesTo).map(|e| format!("{}>{}", e.1, e.2)).collect();
        v.sort();
        v
    };
    assert_eq!(key(fixture()), key(&again));
}
