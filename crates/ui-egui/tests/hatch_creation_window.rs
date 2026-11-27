//! While HATCH picks boundaries, the Hatch Creation window shows the pattern picker together with
//! every creation setting, so they can be set before the hatch is placed (as in AutoCAD LT's Hatch
//! Creation tab), not only afterwards in Properties.

use draftcraft_engine::Session;
use draftcraft_engine::doc::Drawing;
use draftcraft_ui_egui::{CadApp, Services};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

fn labels(h: &Harness<'_, CadApp>) -> Vec<String> {
    h.root()
        .children_recursive()
        .filter_map(|n| {
            let a = n.accesskit_node();
            let l = a.label().unwrap_or_default().to_string();
            let v = a.value().unwrap_or_default().to_string();
            let s = if l.is_empty() { v } else { l };
            (!s.is_empty()).then_some(s)
        })
        .collect()
}

#[test]
fn typed_hatch_shows_pattern_and_all_creation_settings() {
    let mut s = Session::new();
    s.open_drawing(Drawing::new_metric(), "Hatch", None);
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [100, 50] })).unwrap();
    let mut app = CadApp::new(s, Services::default());
    app.cmdline("hatch");
    assert!(app.session.running.is_some(), "HATCH is picking boundaries");
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run();
    let all = labels(&h);
    let has = |want: &str| all.iter().any(|l| l == want || l.starts_with(want));
    for want in [
        "Hatch Creation",
        "Pick Points",
        "Select",
        "Search for pattern",
        "ANSI31",
        "Colour",
        "Scale",
        "Angle",
        "Origin",
        "Island detection",
        "Transparency",
        "Background",
        "Associative",
        "Annotative",
        "Create separate hatches",
        "Close",
        "Cancel",
    ] {
        assert!(has(want), "{want} missing from the Hatch Creation window: {all:?}");
    }
    // One window only: the pattern-only picker does not open beside it.
    assert!(!all.iter().any(|l| l == "Hatch Pattern"), "separate pattern-only window still shown: {all:?}");
}
