use draftcraft_engine::Session;
use draftcraft_engine::cmd::plotters::{PlotterStore, set_plotter_store};
use draftcraft_ui_egui::{CadApp, Services, theme};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn plot_dialog_prints_to_a_system_printer_without_a_save_dialog() {
    set_plotter_store(PlotterStore::memory());
    let mut s = Session::new();
    s.execute(
        "pagesetup",
        &json!({
            "layout": "Layout1",
            "device": "None",
            "paper": "A4",
            "landscape": false,
        }),
    )
    .unwrap();
    s.doc_mut().unwrap().layouts.iter_mut().find(|l| l.name == "Layout1").unwrap().page.device = "Brother_DCP_J4110DW".into();
    s.execute("layout.set", &json!({"name": "Layout1"})).unwrap();

    let saved = Rc::new(RefCell::new(None::<String>));
    let saved_c = saved.clone();
    let services = Services {
        pick_save: Some(Box::new(move |name: &str| {
            *saved_c.borrow_mut() = Some(name.to_string());
            Some(format!("/tmp/{name}"))
        })),
        ..Services::default()
    };
    let mut app = CadApp::new(s, services);
    app.ui.dialog = Some("plot".into());
    let mut h = Harness::builder()
        .with_size(egui::vec2(720.0, 620.0))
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

    assert!(h.query_by_label("Plot to file").is_some(), "Plot to file should show for a system printer");
    assert!(h.query_by_label("Print").is_some(), "OK should read Print when sending to a printer");
    assert!(h.query_by_label("OK").is_none(), "OK is Print until Plot to file is ticked");

    h.get_by_label("Print").click();
    h.run_steps(4);
    assert!(saved.borrow().is_none(), "Print must not open a save dialog; got {:?}", saved.borrow());

    // Tick Plot to file: the action becomes a file save.
    h.get_by_label("Plot to file").click();
    h.run_steps(2);
    assert!(h.query_by_label("OK").is_some(), "button is OK when plotting to a file");
    h.get_by_label("OK").click();
    h.run_steps(4);
    let name = saved.borrow().clone().expect("Plot to file should open a save dialog");
    assert!(name.ends_with(".pdf"), "suggested name was {name}");
}
