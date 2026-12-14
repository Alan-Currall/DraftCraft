//! A split ribbon button (Circle, Arc, Rectangle ...) shows the tool last picked from its list,
//! and clicking its main part runs that tool again; the pick is kept with the preferences.

use draftcraft_ui_egui::{CadApp, Services};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder().with_size(vec2(1400.0, 900.0)).with_accessibility_check(false).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run();
    h
}

fn new_app() -> CadApp {
    let mut s = draftcraft_engine::Session::new();
    s.open_drawing(draftcraft_engine::doc::Drawing::new_metric(), "T", None);
    CadApp::new(s, Services::default())
}

/// Whether a ribbon button (or two, for a split one) carries `label`.
fn has(h: &Harness<'static, CadApp>, label: &str) -> bool {
    h.query_all_by_label_contains(label).next().is_some()
}

/// The prompt a started command shows, once any earlier command is cancelled.
fn running(h: &Harness<'static, CadApp>) -> String {
    h.state().session.running.as_ref().map(|r| r.id.to_string()).unwrap_or_default()
}

#[test]
fn a_split_button_shows_and_runs_the_tool_last_picked() {
    let mut h = harness(new_app());
    // Before any pick: the button's own name.
    assert!(has(&h, "Circle"));
    assert!(!has(&h, "2-Point"));

    // Open the Circle list (the lower part of the button) and pick 2-Point.
    let lower = h.get_all_by_label_contains("Circle").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    lower.click();
    h.run_steps(4);
    h.get_by_label_contains("2-Point").click();
    h.run_steps(4);
    assert_eq!(running(&h), "circle.2p", "the picked tool runs");
    assert_eq!(h.state().ui.ribbon_picks.get("circle").map(String::as_str), Some("circle.2p"));

    // The button is now called 2-Point, and its main part runs that tool again.
    h.state_mut().session.cancel();
    h.run();
    assert!(has(&h, "2-Point"), "the button names the picked tool");
    assert!(!has(&h, "Circle"), "its own name is gone");
    assert_eq!(running(&h), "");
    let main = h.get_all_by_label_contains("2-Point").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    main.click();
    h.run();
    assert_eq!(running(&h), "circle.2p", "the main part repeats the pick");
}

#[test]
fn the_pick_is_kept_with_the_preferences_and_each_button_has_its_own() {
    let mut a = new_app();
    a.ui.ribbon_picks.insert("circle".into(), "circle.3p".into());
    a.ui.ribbon_picks.insert("rectang".into(), "polygon".into());
    let mut b = new_app();
    b.load_prefs(&a.prefs_json());
    assert_eq!(b.ui.ribbon_picks, a.ui.ribbon_picks);
    // A restarted app shows them.
    let h = harness(b);
    assert!(has(&h, "3-Point"));
    assert!(!has(&h, "Circle"));
    // Nothing picked: nothing saved, and bad entries are ignored.
    assert!(!new_app().prefs_json().contains("ribbonPicks"));
    let mut c = new_app();
    c.load_prefs(r#"{"ribbonPicks": {"circle": "nosuchtool", "line": "circle", "arc": 5}}"#);
    let h = harness(c);
    assert!(has(&h, "Circle"), "a pick the list doesn't offer is ignored");
}
