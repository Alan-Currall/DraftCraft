use draftcraft_ui_egui::{CadApp, Services};
use serde_json::json;

#[test]
fn tearoff_ribbon_panel_floats_and_persists() {
    let mut app = CadApp::new(draftcraft_engine::Session::new(), Services::default());
    // Open and float the Home/Draw panel.
    let id = "ribbon:Home:Draw";
    draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel": id})).unwrap();
    draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"float","panel": id, "rect":[200.0,120.0,280.0,180.0]})).unwrap();
    // Saved and reloaded workspace keeps it.
    let saved = serde_json::to_string(&app.ui).unwrap();
    let restored: draftcraft_ui_egui::UiState = serde_json::from_str(&saved).unwrap();
    assert!(restored
        .docking
        .layout
        .floating
        .iter()
        .any(|w| w
            .panels()
            .any(|p| matches!(p, draftcraft_ui_egui::docking::Panel::Ribbon { tab: t, panel: pn } if (*t == "Home") && (*pn == "Draw")))));
}

#[test]
fn return_ribbon_panels_closes_all_tearoffs() {
    let mut app = CadApp::new(draftcraft_engine::Session::new(), Services::default());
    for (tab, panel) in [("Home", "Draw"), ("Home", "Modify")] {
        let id = format!("ribbon:{tab}:{panel}");
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel": id})).unwrap();
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"float","panel": id, "rect":[160.0,140.0,260.0,160.0]})).unwrap();
    }
    // Close them through the UI command.
    draftcraft_ui_egui::menus::activate(&mut app, "ui.ribbon.returnpanels");
    assert!(!app
        .ui
        .docking
        .layout
        .panels()
        .iter()
        .any(|p| matches!(p, draftcraft_ui_egui::docking::Panel::Ribbon { .. })));
    assert!(app.ui.docking.hidden.iter().all(|(p, _)| !matches!(p, draftcraft_ui_egui::docking::Panel::Ribbon { .. })));
}

#[test]
fn per_panel_return_closes_only_that_panel() {
    let mut app = CadApp::new(draftcraft_engine::Session::new(), Services::default());
    for (tab, panel) in [("Home", "Draw"), ("Home", "Modify")] {
        let id = format!("ribbon:{tab}:{panel}");
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel": id})).unwrap();
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"float","panel": id, "rect":[280.0,180.0,260.0,160.0]})).unwrap();
    }
    // Close only Draw.
    draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"close","panel":"ribbon:Home:Draw"})).unwrap();
    // Modify remains.
    assert!(app.ui.docking.layout.panels().iter().any(|p| matches!(p, draftcraft_ui_egui::docking::Panel::Ribbon { tab, panel } if *tab == "Home" && *panel == "Modify")));
    assert!(!app.ui.docking.layout.panels().iter().any(|p| matches!(p, draftcraft_ui_egui::docking::Panel::Ribbon { tab, panel } if *tab == "Home" && *panel == "Draw")));
}

#[test]
fn unknown_ribbon_id_opens_nothing_special_and_is_dropped() {
    let mut app = CadApp::new(draftcraft_engine::Session::new(), Services::default());
    // Operation with an unknown ribbon id resolves to a safe built-in (Properties) rather than leaking or erroring.
    let _ = draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel":"ribbon:Unknown:Foo"})).unwrap();
    assert!(app.ui.docking.layout.contains(&draftcraft_ui_egui::docking::Panel::Properties));
}

/// A torn-off ribbon panel let go by the left, right or bottom edge of the docking area docks
/// there instead of floating; let go in the middle it keeps floating.
#[test]
fn tearoff_let_go_by_an_edge_docks_there() {
    use draftcraft_ui_egui::docking::{Panel, ribbon_snap_actions};
    let area = egui::Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(1400.0, 800.0));
    let draw = Panel::Ribbon { tab: "Home", panel: "Draw" };
    for (name, rect) in [("left", [4.0, 300.0, 280.0, 160.0]), ("right", [1120.0, 300.0, 280.0, 160.0]), ("bottom", [500.0, 735.0, 280.0, 160.0]), ("middle", [500.0, 300.0, 280.0, 160.0])] {
        let mut app = CadApp::new(draftcraft_engine::Session::new(), Services::default());
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel":"ribbon:Home:Draw"})).unwrap();
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"float","panel":"ribbon:Home:Draw","rect": rect})).unwrap();
        let id = app.ui.docking.layout.floating.iter().find(|w| w.panels().any(|p| *p == draw)).expect("floats").id;
        for action in ribbon_snap_actions(&app.ui.docking.layout, id, area) {
            draftcraft_ui_egui::docking::command(&mut app, false, &json!({"action": action})).unwrap();
        }
        let floating = app.ui.docking.layout.floating.iter().any(|w| w.panels().any(|p| *p == draw));
        assert!(app.ui.docking.layout.contains(&draw), "{name}: still open");
        assert_eq!(floating, name == "middle", "{name}: docked unless let go in the middle");
    }
}

/// Real pointer input: dragging a torn-off ribbon panel's title bar to the left, right or bottom
/// edge and letting go docks it there; let go in the middle it still floats.
#[test]
fn dragging_a_tearoff_title_to_an_edge_docks_it() {
    use draftcraft_ui_egui::docking::Panel;
    use egui::{Event, Modifiers, PointerButton, pos2};
    let draw = Panel::Ribbon { tab: "Home", panel: "Draw" };
    for edge in ["right", "left", "bottom", "middle"] {
        let mut s = draftcraft_engine::Session::new();
        s.open_drawing(draftcraft_engine::doc::Drawing::new_metric(), "T", None);
        let mut app = CadApp::new(s, Services::default());
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"open","panel":"ribbon:Home:Draw"})).unwrap();
        draftcraft_ui_egui::docking::command(&mut app, false, &json!({"operation":"float","panel":"ribbon:Home:Draw","rect":[500.0, 400.0, 280.0, 160.0]})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_accessibility_check(false).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
        h.run();
        let r = h.state().ui.docking.layout.floating.iter().find(|w| w.panels().any(|p| *p == draw)).expect("floats").rect;
        let from = pos2(r[0] + r[2] / 2.0, r[1] + 7.0);
        let to = match edge {
            "right" => pos2(1400.0 - r[2] / 2.0 + 20.0, 400.0),
            "left" => pos2(r[2] / 2.0 - 20.0, 400.0),
            "bottom" => pos2(640.0, 880.0),
            _ => pos2(640.0, 380.0),
        };
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.event(Event::PointerMoved(from));
        h.event(press(from, true));
        h.step();
        for k in 1..=10 {
            h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 10.0)));
            h.step();
        }
        h.event(press(to, false));
        h.run();
        let layout = &h.state().ui.docking.layout;
        let floating = layout.floating.iter().any(|w| w.panels().any(|p| *p == draw));
        assert!(layout.contains(&draw), "{edge}: still open");
        assert_eq!(floating, edge == "middle", "{edge}: {:?}", layout.floating.iter().map(|w| w.rect).collect::<Vec<_>>());
    }
}
