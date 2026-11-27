//! User plot style tables offered from a configurable folder.

use serde_json::json;
use std::sync::Mutex;

/// `PLOTSTYLEPATH` and the current drawing folder are process-wide, so these tests take turns.
static USER_FOLDER_LOCK: Mutex<()> = Mutex::new(());

struct IsolatedFolders {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedFolders {
    fn acquire() -> Self {
        let g = USER_FOLDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        draftcraft_engine::cmd::plotstyles::set_user_folder("");
        draftcraft_engine::cmd::plotstyles::set_current_drawing_dir(None);
        IsolatedFolders { _lock: g }
    }
}

impl Drop for IsolatedFolders {
    fn drop(&mut self) {
        draftcraft_engine::cmd::plotstyles::set_user_folder("");
        draftcraft_engine::cmd::plotstyles::set_current_drawing_dir(None);
    }
}

fn make_ctb_bytes(body: &str) -> Vec<u8> {
    let mut out = Vec::from(b"PIAFILEVERSION_2.0\n"[..].to_vec());
    let mut comp = miniz_oxide::deflate::compress_to_vec_zlib(body.as_bytes(), 6);
    out.append(&mut comp);
    out
}

#[test]
fn user_folder_tables_are_listed_and_persisted_by_name() {
    let _iso = IsolatedFolders::acquire();
    use draftcraft_engine::cmd::plotters::PlotterStore;
    // Use in-memory plotters to avoid filesystem dependencies in tests not related to plotters.
    draftcraft_engine::cmd::plotters::set_plotter_store(PlotterStore::memory());
    let mut s = draftcraft_engine::Session::new();
    // Point the user plot styles folder at a temp directory.
    let dir = tempfile::tempdir().unwrap();
    s.execute("options", &json!({"PLOTSTYLEPATH": dir.path().to_string_lossy()})).unwrap();
    // Write a real CTB plaintext payload (zlib-compressed) and a named STB into the folder.
    let body = r#"
description=Test CTB
plot_style{
 1{ name=Color_1 color_policy=1 screen=70 lineweight=0.70 linetype=Continuous }
}
"#;
    std::fs::write(dir.path().join("map.ctb"), make_ctb_bytes(body)).unwrap();
    let stb = serde_json::to_string(&draftcraft_doc::PlotStyleTable::named(
        "pens.stb",
        "ours",
        vec![draftcraft_doc::PlotStyle { name: "Thick".into(), lineweight: Some(70), ..Default::default() }],
    ))
    .unwrap();
    std::fs::write(dir.path().join("pens.stb"), make_ctb_bytes(&stb)).unwrap();
    // STYLESMANAGER lists them beside built-ins.
    let list = s.execute("stylesmanager", &json!({})).unwrap();
    let tables: Vec<String> =
        list["tables"].as_array().unwrap().iter().filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string)).collect();
    assert!(tables.iter().any(|n| n.eq_ignore_ascii_case("map.ctb")));
    assert!(tables.iter().any(|n| n.eq_ignore_ascii_case("pens.stb")));
    // PAGESETUP without a layout reports the names too.
    let report = s.execute("pagesetup", &json!({})).unwrap();
    let names: Vec<String> = report["plotStyleTables"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    assert!(names.iter().any(|n| n.eq_ignore_ascii_case("map.ctb")));
    // Set the layout's table to the user CTB; saving keeps only the name (no XRECORD with tables).
    s.execute("pagesetup", &json!({"layout": "Layout1", "plotStyleTable": "map.ctb"})).unwrap();
    let dxf = draftcraft_io::write_dxf(&s.doc().unwrap());
    assert!(dxf.contains("map.ctb"));
    assert!(!dxf.contains("DRAFTCRAFT_PLOTSTYLES"));
    let back = draftcraft_io::read_dxf(dxf.as_bytes()).unwrap();
    assert_eq!(back.layout("Layout1").unwrap().page.plot_style_table, "map.ctb");
}

#[test]
fn drawing_folder_tables_take_precedence_over_user_folder() {
    let _iso = IsolatedFolders::acquire();
    use draftcraft_engine::cmd::plotters::PlotterStore;
    draftcraft_engine::cmd::plotters::set_plotter_store(PlotterStore::memory());
    let mut s = draftcraft_engine::Session::new();
    let user = tempfile::tempdir().unwrap();
    let drawdir = tempfile::tempdir().unwrap();
    s.execute("options", &json!({"PLOTSTYLEPATH": user.path().to_string_lossy()})).unwrap();
    // Same name in user folder and drawing folder; drawing folder should win.
    let user_body = r#"
plot_style{
 1{
  color_policy=2
  screen=50
  lineweight=0.13
 }
}
"#;
    let draw_body = r#"
plot_style{
 1{
  color_policy=1
  screen=100
  lineweight=0.70
 }
}
"#;
    std::fs::write(user.path().join("office.ctb"), make_ctb_bytes(user_body)).unwrap();
    std::fs::write(drawdir.path().join("office.ctb"), make_ctb_bytes(draw_body)).unwrap();
    // Make the drawing "come from" drawdir (STYLESMANAGER uses the session path's folder).
    s.state_mut().unwrap().path = Some(drawdir.path().join("plan.dwg").to_string_lossy().to_string());
    // STYLESMANAGER list includes office.ctb and marks the source.
    let list = s.execute("stylesmanager", &json!({})).unwrap();
    let tab = list["tables"].as_array().unwrap().iter().find(|t| t.get("name").and_then(|n| n.as_str()) == Some("office.ctb")).cloned().unwrap();
    assert_eq!(tab.get("source").and_then(|s| s.as_str()), Some("drawingFolder"), "{tab}");
    // Plot table resolves to the drawing-folder file (lineweight 0.70).
    let table = draftcraft_doc::plot_style_table(&s.doc().unwrap(), "office.ctb").unwrap();
    assert_eq!(table.by_color(1).unwrap().lineweight, Some(70));
}

#[test]
fn json_table_is_listed_and_resolved_by_its_table_name() {
    let _iso = IsolatedFolders::acquire();
    use draftcraft_engine::cmd::plotters::PlotterStore;
    draftcraft_engine::cmd::plotters::set_plotter_store(PlotterStore::memory());
    let mut s = draftcraft_engine::Session::new();
    let dir = tempfile::tempdir().unwrap();
    s.execute("options", &json!({"PLOTSTYLEPATH": dir.path().to_string_lossy()})).unwrap();
    let table = draftcraft_doc::PlotStyleTable::color_dependent("Office 2026.ctb", "ours", |_| None);
    // Saved under a .json file name; the list must use the table's name, not the file name.
    std::fs::write(dir.path().join("Office 2026.json"), table.to_file_text()).unwrap();
    let list = s.execute("stylesmanager", &json!({})).unwrap();
    let tables: Vec<String> =
        list["tables"].as_array().unwrap().iter().filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string)).collect();
    assert!(tables.iter().any(|n| n == "Office 2026.ctb"), "{tables:?}");
    assert!(!tables.iter().any(|n| n.ends_with(".json")), "{tables:?}");
    assert!(draftcraft_doc::plot_style_table(&s.doc().unwrap(), "Office 2026.ctb").is_some());
}

#[test]
fn cadcraft_json_marker_is_accepted_in_the_user_folder() {
    let _iso = IsolatedFolders::acquire();
    use draftcraft_engine::cmd::plotters::PlotterStore;
    draftcraft_engine::cmd::plotters::set_plotter_store(PlotterStore::memory());
    let mut s = draftcraft_engine::Session::new();
    let dir = tempfile::tempdir().unwrap();
    s.execute("options", &json!({"PLOTSTYLEPATH": dir.path().to_string_lossy()})).unwrap();
    let mut text = draftcraft_doc::PlotStyleTable::color_dependent("office.ctb", "from CADCraft", |_| None).to_file_text();
    text = text.replace("draftcraftPlotStyleTable", "cadcraftPlotStyleTable");
    std::fs::write(dir.path().join("office.json"), text).unwrap();
    assert!(draftcraft_doc::plot_style_table(&s.doc().unwrap(), "office.ctb").is_some());
    let list = s.execute("stylesmanager", &json!({})).unwrap();
    let tables: Vec<String> =
        list["tables"].as_array().unwrap().iter().filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string)).collect();
    assert!(tables.iter().any(|n| n == "office.ctb"), "{tables:?}");
}
