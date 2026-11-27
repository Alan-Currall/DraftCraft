use draftcraft_doc::PlotStyleTable;
use draftcraft_engine::Session;
use draftcraft_engine::cmd::plotters::{PlotterStore, set_plotter_store};
use draftcraft_ui_egui::{CadApp, Services, theme};
use egui_kittest::{Harness, kittest::{NodeT, Queryable}};
use egui::accesskit::Role;
use serde_json::json;

#[test]
#[ignore = "Apply to Layout saving the device and plot style comes from the page-setup PR (#2)"]
fn plot_dialog_marks_missing_style_and_applies_to_layout() {
    set_plotter_store(PlotterStore::memory());
    let mut s = Session::new();
    let dir = std::env::temp_dir().join(format!("dc-plot-dlg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let table = PlotStyleTable::color_dependent("office.ctb", "Test user CTB", |_| None);
    std::fs::write(dir.join("office.json"), table.to_file_text()).unwrap();
    s.execute("options", &json!({"PLOTSTYLEPATH": dir.to_string_lossy()})).unwrap();
    s.execute(
        "pagesetup",
        &json!({
            "layout": "Layout1",
            "device": "None",
            "paper": "A4",
            "landscape": false,
            "lineweights": true,
            "plotStyleTable": "Office 2015.ctb"
        }),
    )
    .unwrap();
    s.doc_mut().unwrap().layouts.iter_mut().find(|l| l.name == "Layout1").unwrap().page.device =
        "Brother_DCP_J4110DW".into();
    s.execute("layout.set", &json!({"name": "Layout1"})).unwrap();

    let mut app = CadApp::new(s, Services::default());
    app.ui.dialog = Some("plot".into());
    let mut h = Harness::builder()
        .with_size(egui::vec2(720.0, 560.0))
        // The Plot dialog combo boxes get accessible names in the page-setup PR (#2).
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            theme::install_fonts(ctx, "en");
            theme::apply(ctx, egui::Theme::Dark, false);
        })
        .build_ui_state(
            |ui, app: &mut CadApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                draftcraft_ui_egui::dialogs::show(app, &ctx);
            },
            app,
        );
    h.run_steps(4);
    if let Ok(path) = std::env::var("SAVE_PLOT_SHOT") {
        h.render().unwrap().save(path).unwrap();
    }

    fn combo_values(h: &Harness<'_, CadApp>) -> Vec<String> {
        h.get_all_by_role(Role::ComboBox)
            .map(|n| n.accesskit_node().value().unwrap_or_default().to_string())
            .collect()
    }
    let vals = combo_values(&h);
    assert!(
        vals.iter().any(|v| v == "Office 2015.ctb (missing)"),
        "Plot dialog must label unresolvable plot style table as missing; got {vals:?}"
    );
    assert!(vals.iter().any(|v| v == "Layout"), "Plot area should display Layout; got {vals:?}");
    assert!(h.query_by_label("Apply to Layout").is_some(), "Apply to Layout button should be present");

    // Switch Printer/plotter from Brother_DCP_J4110DW to DraftCraft PDF, pick office.ctb, then Apply to Layout.
    h.get_all_by_role(Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Brother_DCP_J4110DW"))
        .unwrap()
        .click();
    h.run_steps(2);
    h.get_by_label("DraftCraft PDF").click();
    h.run_steps(2);

    h.get_all_by_role(Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Office 2015.ctb (missing)"))
        .unwrap()
        .click();
    h.run_steps(2);
    h.get_by_label("office.ctb").click();
    h.run_steps(2);
    h.get_by_label("Apply to Layout").click();
    h.run_steps(4);

    let page = &h.state().session.doc().unwrap().layout("Layout1").unwrap().page;
    assert_eq!(page.plot_style_table, "office.ctb");
    let vals_after = combo_values(&h);
    assert!(vals_after.iter().any(|v| v == "office.ctb"), "got {vals_after:?}");
    assert!(!vals_after.iter().any(|v| v.contains("(missing)")), "got {vals_after:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
