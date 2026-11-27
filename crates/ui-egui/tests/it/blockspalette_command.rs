use draftcraft_engine::Session;
use draftcraft_ui_egui::docking::Panel;
use draftcraft_ui_egui::palettes::DRAFTING;
use draftcraft_ui_egui::{CadApp, Services};
use serde_json::json;

#[test]
fn typing_blockspalette_opens_the_palette() {
    let mut app = CadApp::new(Session::new(), Services::default());
    // Ensure palettes are visible and have a right dock to host Blocks.
    app.run("ui.toggle.palettes", json!({"on": true})).unwrap();
    assert!(app.cmdline("BLOCKSPALETTE").is_none());
    assert!(app.ui.docking.layout.contains(&Panel::Blocks), "BLOCKSPALETTE must add the palette to the layout");
    assert!(
        !app.ui.docking.layout.floating.iter().any(|w| w.contains(&Panel::Blocks)),
        "with Properties docked, Blocks should appear as a docked palette, not a floating OS window"
    );
    assert!(
        app.session.log.iter().any(|l| l.eq_ignore_ascii_case("Command: BLOCKSPALETTE")),
        "typed BLOCKSPALETTE should echo in the command history, got {:?}",
        app.session.log
    );
    // A second time brings the open palette forward; it must not toggle closed.
    assert!(app.cmdline("BLOCKSPALETTE").is_none());
    assert!(app.ui.docking.layout.contains(&Panel::Blocks));

    // The ui.panel.blocks id also works, including with an empty JSON object.
    app.run("ui.dock", json!({"operation":"close","panel":"blocks"})).unwrap();
    assert!(!app.ui.docking.layout.contains(&Panel::Blocks));
    app.run("ui.panel.blocks", json!({})).unwrap();
    assert!(app.ui.docking.layout.contains(&Panel::Blocks));
}

#[test]
fn the_insert_block_tool_set_button_opens_the_blocks_palette() {
    let block = DRAFTING.iter().find(|(name, _, _)| *name == "Block").expect("the Drafting Tool Sets have a Block group");
    assert!(
        block.1.iter().any(|(_, cmd, label)| *cmd == "blockspalette" && *label == "Insert Block"),
        "Tool Sets Insert Block must open the Blocks palette, got {:?}",
        block.1
    );
    // Typed INSERT stays the command-line command; it is not this button.
    assert!(block.1.iter().all(|(_, cmd, label)| *label != "Insert Block" || *cmd != "insert"));
}
