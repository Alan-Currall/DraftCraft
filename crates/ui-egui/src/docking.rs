//! Application panel identities and persistence around the shared docking renderer.
//! Document contents remain owned by their existing view implementations.

use craft_ui::docking::{
    Action, Column, DockArea, DockCommand, DockContent, DockHeights, DockOperation, DockStyle, FloatSpace, Group, Layout, Location, Node,
    PanelLimits, Permissions, Placement, Side, Sides, Target, UiDock, Zone,
};
use craft_ui::layout::{SplitAxis, SplitSize};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Canvas,
    ToolSets,
    QuickCalc,
    Layers,
    Properties,
    ExternalRefs,
    DesignCenter,
    ToolPalettes,
    SheetSet,
    /// A tear-off ribbon panel identified by its ribbon tab and panel title.
    Ribbon { tab: &'static str, panel: &'static str },
}

impl Serialize for Panel {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let s: Cow<'_, str> = match self {
            Panel::Canvas => Cow::Borrowed("canvas"),
            Panel::ToolSets => Cow::Borrowed("toolSets"),
            Panel::QuickCalc => Cow::Borrowed("quickCalc"),
            Panel::Layers => Cow::Borrowed("layers"),
            Panel::Properties => Cow::Borrowed("properties"),
            Panel::ExternalRefs => Cow::Borrowed("externalReferences"),
            Panel::DesignCenter => Cow::Borrowed("designCenter"),
            Panel::ToolPalettes => Cow::Borrowed("toolPalettes"),
            Panel::SheetSet => Cow::Borrowed("sheetSet"),
            Panel::Ribbon { tab, panel } => Cow::Owned(format!("ribbon:{tab}:{panel}")),
        };
        serializer.serialize_str(&s)
    }
}

impl<'de> Deserialize<'de> for Panel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Ok(match s.as_str() {
            "canvas" => Panel::Canvas,
            "toolSets" => Panel::ToolSets,
            "quickCalc" => Panel::QuickCalc,
            "layers" => Panel::Layers,
            "properties" => Panel::Properties,
            "externalReferences" => Panel::ExternalRefs,
            "designCenter" => Panel::DesignCenter,
            "toolPalettes" => Panel::ToolPalettes,
            "sheetSet" => Panel::SheetSet,
            _ => {
                if let Some(rest) = s.strip_prefix("ribbon:") {
                    let mut parts = rest.splitn(2, ':');
                    let want_tab = parts.next().unwrap_or_default();
                    let want_panel = parts.next().unwrap_or_default();
                    // Resolve to the static TABS table; drop unknown gracefully (map to Properties).
                    if let Some(tab) = crate::ribbon::TABS.iter().find(|t| t.name.eq_ignore_ascii_case(want_tab)) {
                        if let Some(p) = tab.panels.iter().find(|p| p.title.eq_ignore_ascii_case(want_panel)) {
                            Panel::Ribbon { tab: tab.name, panel: p.title }
                        } else {
                            Panel::Properties
                        }
                    } else {
                        Panel::Properties
                    }
                } else {
                    return Err(serde::de::Error::custom(format!("unknown panel id \"{s}\"")));
                }
            }
        })
    }
}

impl Panel {
    pub fn id(&self) -> String {
        match self {
            Self::Canvas => "canvas".into(),
            Self::ToolSets => "toolSets".into(),
            Self::QuickCalc => "quickCalc".into(),
            Self::Layers => "layers".into(),
            Self::Properties => "properties".into(),
            Self::ExternalRefs => "externalReferences".into(),
            Self::DesignCenter => "designCenter".into(),
            Self::ToolPalettes => "toolPalettes".into(),
            Self::SheetSet => "sheetSet".into(),
            Self::Ribbon { tab, panel } => format!("ribbon:{tab}:{panel}"),
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Self::Canvas => "Drawing",
            Self::ToolSets => "Tool Sets",
            Self::QuickCalc => "QuickCalc",
            Self::Layers => "Layers",
            Self::Properties => "Properties",
            Self::ExternalRefs => "External References",
            Self::DesignCenter => "DesignCenter",
            Self::ToolPalettes => "Tool Palettes",
            Self::SheetSet => "Sheet Set Manager",
            Self::Ribbon { .. } => "Ribbon Panel",
        }
    }
    /// The icon a palette shows in a column collapsed to icons.
    pub fn icon(&self) -> Option<crate::icons::Icon> {
        use crate::icons::Icon;
        match self {
            Self::Canvas => None,
            Self::ToolSets => Some(Icon::Switcher),
            Self::QuickCalc => Some(Icon::Table),
            Self::Layers => Some(Icon::Layers),
            Self::Properties => Some(Icon::Properties),
            Self::ExternalRefs => Some(Icon::Attach),
            Self::DesignCenter => Some(Icon::DesignCenter),
            Self::ToolPalettes => Some(Icon::ToolPalette),
            Self::SheetSet => Some(Icon::SheetSet),
            Self::Ribbon { tab, panel } => crate::ribbon::panel_icon(tab, panel),
        }
    }
    /// Palettes outside the default arrangement, opened on request (QUICKCALC).
    pub const ON_DEMAND: &[Self] = &[Self::QuickCalc, Self::DesignCenter, Self::ToolPalettes, Self::SheetSet];
}

/// The drawing view never moves, floats, closes or takes tabs; palettes dock beside it.
pub fn permissions(panel: &Panel) -> Permissions {
    if *panel == Panel::Canvas { Permissions { accepts_splits: true, ..Permissions::PROTECTED } } else { Permissions::default() }
}

fn tabs(panel: Panel) -> Node<Panel> {
    Node::Tabs { panels: vec![panel], active: 0 }
}

fn split(axis: SplitAxis, size: SplitSize, first: Node<Panel>, second: Node<Panel>) -> Node<Panel> {
    Node::Split { axis, size, first: Box::new(first), second: Box::new(second) }
}

/// The saved panel arrangement: craft-ui's workspace over DraftCraft's panels.
pub type Workspace = craft_ui::docking::Workspace<Panel>;

/// The panel layout's shape version, saved beside it. Layouts saved without it, or with an
/// older one, are the split frames from before the dock columns and give way to the default.
pub const LAYOUT_VERSION: u32 = 2;

/// Width of the left dock's Tool Sets column.
pub const TOOL_SETS_WIDTH: f32 = 220.0;
/// Width of the right dock's palettes column.
pub const PALETTES_WIDTH: f32 = 300.0;
/// Layers' body height above Properties in a dock column.
const LAYERS_HEIGHT: f32 = 280.0;

fn dock(side: Side, width: f32, groups: &[Panel]) -> Node<Panel> {
    let groups = groups.iter().cloned().map(|panel| Group::new(vec![panel], 0)).collect();
    Node::Dock { side, columns: vec![Column::new(groups, width)] }
}

/// Tool Sets in the left dock, the drawing, and Layers above Properties in the right dock.
pub fn default_workspace() -> Workspace {
    Workspace::new(Layout {
        root: Some(split(
            SplitAxis::Horizontal,
            SplitSize::FixedFirst(TOOL_SETS_WIDTH),
            dock(Side::Start, TOOL_SETS_WIDTH, &[Panel::ToolSets]),
            split(
                SplitAxis::Horizontal,
                SplitSize::FixedSecond(PALETTES_WIDTH),
                tabs(Panel::Canvas),
                dock(Side::End, PALETTES_WIDTH, &[Panel::Layers, Panel::Properties]),
            ),
        )),
        floating: Vec::new(),
    })
}

/// The dock a panel belongs in: Tool Sets on the left, the palettes on the right.
fn home_side(panel: &Panel) -> (Side, f32) {
    if matches!(panel, Panel::ToolSets) { (Side::Start, TOOL_SETS_WIDTH) } else { (Side::End, PALETTES_WIDTH) }
}

/// The panels of every dock group on `side`: columns from the window edge inwards, groups from
/// top to bottom.
fn dock_groups(layout: &Layout<Panel>, side: Side) -> Vec<Vec<Vec<Panel>>> {
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    let mut seen = 0usize;
    while let Some(node) = nodes.pop() {
        seen = seen.saturating_add(1);
        if seen > 4 * craft_ui::docking::MAX_PANELS {
            break;
        }
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { side: s, columns } if *s == side => {
                return columns.iter().map(|column| column.groups.iter().map(|group| group.panels.clone()).collect()).collect();
            }
            _ => {}
        }
    }
    Vec::new()
}

fn docked(layout: &Layout<Panel>, panel: Panel) -> bool {
    [Side::Start, Side::End].into_iter().any(|side| dock_groups(layout, side).iter().flatten().flatten().any(|p| *p == panel))
}

/// The docked neighbour a panel with no recorded place opens beside, as a new group above
/// (`false`) or below (`true`) it: Layers above Properties, External References and QuickCalc
/// below them, Tool Sets at the top of the left dock.
fn home_anchor(layout: &Layout<Panel>, panel: &Panel) -> Option<(Panel, bool)> {
    let neighbours: Vec<(Panel, bool)> = match panel {
        Panel::Canvas | Panel::ToolSets => Vec::new(),
        Panel::Layers => vec![(Panel::Properties, false), (Panel::ExternalRefs, false)],
        Panel::Properties => vec![(Panel::Layers, true), (Panel::ExternalRefs, false)],
        Panel::ExternalRefs => vec![(Panel::Properties, true), (Panel::Layers, true)],
        Panel::QuickCalc | Panel::DesignCenter | Panel::ToolPalettes | Panel::SheetSet | Panel::Ribbon { .. } => {
            vec![(Panel::ExternalRefs, true), (Panel::Properties, true), (Panel::Layers, true)]
        }
    };
    if let Some(found) = neighbours.into_iter().find(|(neighbour, _)| docked(layout, neighbour.clone())) {
        return Some(found);
    }
    let (side, _) = home_side(panel);
    let columns = dock_groups(layout, side);
    let column = columns.first()?;
    if matches!(panel, Panel::ToolSets) {
        column.first().and_then(|group| group.first()).map(|anchor| (anchor.clone(), false))
    } else {
        column.last().and_then(|group| group.first()).map(|anchor| (anchor.clone(), true))
    }
}

/// The actions that open a panel with no recorded place in its dock: a new group beside its
/// docked neighbour, else a new dock on its side at its default width.
fn home(layout: &Layout<Panel>, panel: Panel) -> Vec<Action<Panel>> {
    if let Some((anchor, below)) = home_anchor(layout, &panel) {
        return vec![Action::OpenAt { panel, anchor, placement: Placement::Group { below, height: None } }];
    }
    let (side, width) = home_side(&panel);
    vec![
        Action::Open { panel: panel.clone(), anchor: None },
        Action::MovePanel { panel: panel.clone(), to: Target::NewDock { side } },
        Action::ResizeColumn { panel, width },
    ]
}

/// craft-ui's checks plus the drawing view's: a saved or hand-edited file cannot hide, float,
/// group, collapse or dock it, or restore a palette over it.
pub fn validate(workspace: &Workspace) -> Result<(), String> {
    workspace.validate().map_err(|error| error.to_string())?;
    if !workspace.layout.contains(&Panel::Canvas) {
        return Err("The panel layout must contain its document view".into());
    }
    if workspace.layout.floating.iter().any(|window| window.contains(&Panel::Canvas)) {
        return Err("The document view cannot float".into());
    }
    let mut nodes: Vec<_> = workspace.layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => {
                nodes.push(first);
                nodes.push(second);
            }
            Node::Tabs { panels, .. } if panels.contains(&Panel::Canvas) && panels.len() != 1 => {
                return Err("The document view cannot share a tab group".into());
            }
            Node::Stack { entries } if entries.iter().any(|entry| entry.panel == Panel::Canvas) => {
                return Err("The document view cannot be collapsed".into());
            }
            Node::Dock { columns, .. } if columns.iter().flat_map(|column| &column.groups).any(|group| group.panels.contains(&Panel::Canvas)) => {
                return Err("The document view cannot be in a dock".into());
            }
            _ => {}
        }
    }
    let over_canvas = |location: &Location<Panel>| {
        location.anchor == Some(Panel::Canvas) && matches!(location.placement, Placement::Tab { .. } | Placement::Split(Zone::Center))
    };
    if workspace.hidden.iter().any(|(_, location)| over_canvas(location)) {
        return Err("A hidden panel cannot restore over the document view".into());
    }
    Ok(())
}

/// Show a panel and select it at its recorded place, keeping the drawing view's rules. A panel
/// with no recorded place opens in its dock ([`home`]); one whose recorded place is gone joins
/// its docked neighbour's group.
pub fn reveal_panel(workspace: &mut Workspace, panel: Panel) -> Result<(), String> {
    let mut next = workspace.clone();
    if next.layout.contains(&panel) || next.hidden.iter().any(|(id, _)| *id == panel) {
        let fallback = home_anchor(&next.layout, &panel).map(|(anchor, _)| anchor);
        next.set_visible(panel, true, fallback, permissions).map_err(|error| error.to_string())?;
    } else {
        next.apply_all(home(&next.layout, panel.clone()).into_iter().chain([Action::Activate { panel }]), permissions).map_err(|error| error.to_string())?;
    }
    validate(&next)?;
    *workspace = next;
    Ok(())
}

/// Show or hide a panel for the Tool Sets and palette switches. Showing a panel whose recorded
/// anchor is shown restores it there without changing which tab is selected or which accordion
/// entries are open. Otherwise it goes through [`reveal_panel`], which regroups it with hidden
/// panels it was beside, and selects it.
fn set_visible(workspace: &mut Workspace, panel: Panel, visible: bool) -> Result<(), String> {
    if workspace.layout.contains(&panel) == visible {
        return Ok(());
    }
    if !visible {
        return workspace.set_visible(panel, false, None, permissions).map_err(|error| error.to_string());
    }
    let mut next = workspace.clone();
    let location = next.hidden.iter().find(|(id, _)| *id == panel).map(|(_, location)| location.clone());
    // A direct restore against a hidden anchor would open a window of its own.
    let direct = location.filter(|location| location.anchor.as_ref().is_none_or(|anchor| next.layout.contains(anchor)));
    if direct.is_some_and(|location| next.layout.restore(panel.clone(), &location).is_ok()) {
        next.hidden.retain(|(id, _)| *id != panel);
        validate(&next)?;
        *workspace = next;
        return Ok(());
    }
    reveal_panel(workspace, panel)
}

/// `ui.dock` params: `{action}` or `{operation, …}` in craft-ui's shared grammar.
fn apply_command(workspace: &mut Workspace, params: &Value) -> Result<(), String> {
    validate(workspace)?;
    let operation = if let Some(action) = params.get("action") {
        UiDock::Action { action: serde_json::from_value(action.clone()).map_err(|error| error.to_string())? }
    } else {
        UiDock::Operation(serde_json::from_value(params.clone()).map_err(|error| error.to_string())?)
    };
    let mut next = workspace.clone();
    match operation {
        UiDock::Operation(DockOperation::Open { panel } | DockOperation::Activate { panel }) if !next.layout.contains(&panel) => {
            reveal_panel(&mut next, panel)?;
        }
        operation => {
            // Every ui.dock operation carries its own rect, so the float space is never consulted.
            let space = FloatSpace::new(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
            DockCommand::UiDock(operation).apply(&mut next, false, &space, permissions).map_err(|error| error.to_string())?;
        }
    }
    validate(&next)?;
    *workspace = next;
    Ok(())
}

fn sync(workspace: &mut Workspace, app: &crate::CadApp) -> Result<(), String> {
    set_visible(workspace, Panel::ToolSets, app.ui.show_toolsets)?;
    if !app.ui.show_palettes {
        set_visible(workspace, Panel::Layers, false)?;
        set_visible(workspace, Panel::Properties, false)?;
    } else if !workspace.layout.contains(&Panel::Layers) && !workspace.layout.contains(&Panel::Properties) {
        // Reopen the palette that closed last before the one recorded beside it.
        set_visible(workspace, Panel::Properties, true)?;
        set_visible(workspace, Panel::Layers, true)?;
    }
    Ok(())
}

fn publish_visibility(app: &mut crate::CadApp, workspace: &Workspace) {
    app.ui.show_toolsets = workspace.layout.contains(&Panel::ToolSets);
    app.ui.show_palettes = workspace.layout.contains(&Panel::Layers) || workspace.layout.contains(&Panel::Properties);
}

pub fn command(app: &mut crate::CadApp, reset: bool, params: &Value) -> Result<Value, String> {
    let mut workspace = app.ui.docking.clone();
    if reset {
        workspace = default_workspace();
    } else {
        sync(&mut workspace, app)?;
        apply_command(&mut workspace, params)?;
        // An opened panel's floating window comes to the front, in its own OS window too.
        if matches!(params.get("operation").and_then(Value::as_str), Some("open" | "activate")) {
            app.raise_panel = params.get("panel").and_then(|panel| serde_json::from_value(panel.clone()).ok());
        }
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    Ok(json!({"docking": app.ui.docking}))
}

/// Validate and repair the stored workspace, sync it with the app, and render the dock panels; a failed restore falls back to the default layout with a status message.
pub fn show(app: &mut crate::CadApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get();
    let mut workspace = app.ui.docking.clone();
    if let Err(error) = validate(&workspace).and_then(|()| sync(&mut workspace, app)) {
        app.set_status(format!("Panel layout could not be restored: {error}"));
        workspace = default_workspace();
        let _ = sync(&mut workspace, app);
    }
    // Bodies can dispatch commands (including the drawing's typed command line).
    // Keep the canonical workspace accessible while rendering an immutable snapshot.
    app.ui.docking = workspace.clone();
    let mut style = DockStyle::from_ui(ui);
    style.min_pane = 96.0;
    style.background = t.panel;
    style.tab_background = t.chrome;
    style.active_background = t.tab_active;
    style.text = t.text;
    style.inactive_text = t.text_dim;
    style.border = egui::Stroke::new(1.0, t.border);
    style.accent = t.accent;
    style.font = crate::theme::body();
    // AutoCAD's palettes dock only in the left and right dock columns: a window edge without a
    // dock makes one, and neither the drawing nor the top and bottom edges take a drop.
    // Floating title bars only move windows.
    style.side_edge_zones = false;
    style.new_dock_zones = true;
    // Keep palette behaviour: do not expose top/bottom edge zones globally. Ribbon tear‑offs
    // reach bottom docking explicitly from their drag start.
    style.drop_edges = Sides::NONE;
    style.title_bar_docks = false;
    // A torn-off ribbon panel's window being dragged: where it would dock, shown now.
    let dock_area = ui.max_rect();
    let ribbon_drag = track_ribbon_drag(ui.ctx(), &workspace.layout, dock_area);
    if let Some(drag) = &ribbon_drag {
        paint_ribbon_drop_preview(ui.ctx(), dock_area, drag.edge);
        if let Some(target) = drag.join.and_then(|id| workspace.layout.floating.iter().find(|w| w.id == id)) {
            let [x, y, w, h] = target.rect;
            paint_ribbon_join_preview(ui.ctx(), egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)));
        }
    }
    let mut area = DockArea::new(egui::Id::unique("draftcraft-docking")).input_blocked(native_input_blocked(app, ui.ctx()));
    if let Some(panel) = app.raise_panel.take() {
        area = area.raise_panel(panel);
    }
    let mut output = area.show_content(ui, &workspace.layout, &style, &mut Panels { app });
    // Keys typed in a floating panel's own OS window run the main window's shortcuts and
    // command line; files dropped on one open like files dropped on the main window.
    app.forward_native_input(ui.ctx(), std::mem::take(&mut output.forwarded_events), output.forwarded_modifiers);
    #[cfg(not(target_arch = "wasm32"))]
    for files in std::mem::take(&mut output.window_files) {
        for file in files.dropped {
            let path = file.path();
            if !path.as_os_str().is_empty() {
                app.open_path(path);
            }
        }
    }
    // Existing panel close buttons and commands still own their visibility switches.
    let rendered = workspace;
    // Where each floating window was drawn this frame: its panels measured themselves there,
    // before this frame's moves (a title-bar drag moves the window from next frame on).
    let drawn: Vec<(u64, [f32; 4], Vec<Panel>)> = rendered.layout.floating.iter().map(|w| (w.id, w.rect, w.panels().cloned().collect())).collect();
    let mut workspace = app.ui.docking.clone();
    let _ = sync(&mut workspace, app);
    let stale = workspace != rendered;
    if stale {
        craft_ui::docking::cancel_drag::<Panel>(ui.ctx(), egui::Id::unique("draftcraft-docking"));
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    if stale {
        return;
    }
    // The drop that ends a ribbon window drag must not close it: on macOS the window system
    // moves the window under the pointer, so egui sees the press and the release at the same
    // spot of the window and counts a click on the title bar's × when the grab was by it.
    let dragged = ribbon_drag.as_ref().map(|d| d.window).or_else(|| ui.ctx().data(|d| d.get_temp::<RibbonDrag>(ribbon_drag_id())).map(|d| d.window));
    if let Some(window) = dragged.and_then(|id| app.ui.docking.layout.floating.iter().find(|w| w.id == id)) {
        output.actions.retain(|a| !matches!(a, Action::CloseWindow { panel } if window.contains(panel)));
    }
    let ended = finish_ribbon_drag(ui.ctx(), ribbon_drag);
    for mut action in output.actions {
        // Preserve palette behaviour: block bottom-edge splits for non-ribbon panels by converting to a float.
        if let Action::Move { panel, anchor: _, ref placement } = action {
            let to_float = match placement {
                Placement::Split(Zone::Bottom) => !matches!(panel, Panel::Ribbon { .. }),
                Placement::Split(Zone::Top) => true, // never accept top as a dock; always float
                _ => false,
            };
            if to_float {
                let area = app.canvas.rect.unwrap_or(egui::Rect::from_min_size(egui::pos2(220.0, 80.0), egui::vec2(1000.0, 800.0)));
                let w = 300.0;
                let h = 200.0;
                let rect = [area.center().x - w / 2.0, area.bottom() - h - 16.0, w, h];
                action = Action::Float { panel, rect };
            }
        }
        if let Err(error) = serde_json::to_value(action)
            .map_err(|error| error.to_string())
            .and_then(|action| command(app, false, &json!({"action": action})))
        {
            app.set_status(format!("Panel move was not applied: {error}"));
        }
    }
    // Let go by an edge: dock there.
    match ended {
        Some(RibbonDrag { window, join: Some(target), .. }) => join_ribbon_window(app, window, target),
        Some(RibbonDrag { window, edge: Some(edge), .. }) => snap_ribbon_window(app, window, edge),
        _ => {}
    }
    fit_ribbon_windows(app, ui.ctx(), dock_area, &drawn);
}

/// Make each floating torn-off ribbon panel's window big enough for its tools, so nothing is cut
/// off or scrolls: as tall as they need at the window's width (it shrinks back when they need
/// less) and wide enough for the widest column. Where that would pass the bottom or right edge of
/// the window area, the window moves up or left instead; only a window bigger than the whole
/// area is cut to it. A window of several joined panels grows by what each is short of. These
/// windows are never OS windows (`allow_native` is false for them), so the layout rectangle is the
/// whole story. The panels of docked cards get their room from `DockContent::limits` and
/// `DockContent::dock_heights`.
fn fit_ribbon_windows(app: &mut crate::CadApp, ctx: &egui::Context, area: egui::Rect, drawn: &[(u64, [f32; 4], Vec<Panel>)]) {
    let fits: Vec<_> = app.ribbon_fit.iter().map(|(key, fit)| (*key, *fit)).collect();
    app.ribbon_fit.retain(|_, fit| std::mem::take(&mut fit.seen));
    let mut done: Vec<u64> = Vec::new();
    for ((tab, panel), fit) in &fits {
        if !fit.seen || fit.body < 20.0 {
            continue;
        }
        let panel = Panel::Ribbon { tab, panel };
        let Some(window) = app.ui.docking.layout.floating.iter().find(|w| w.panels().any(|p| *p == panel)) else { continue };
        if window.minimized || done.contains(&window.id) {
            continue;
        }
        done.push(window.id);
        let measured: Vec<crate::ribbon::Fit> = window
            .panels()
            .filter_map(|p| match p {
                Panel::Ribbon { tab, panel } => fits.iter().find(|(key, _)| *key == (*tab, *panel)).map(|(_, f)| *f),
                _ => None,
            })
            .filter(|f| f.seen)
            .collect();
        // The bodies measured themselves where the window was drawn; a window that was not drawn
        // as it is now (just made or joined) is fitted next frame, once they have.
        let members: Vec<Panel> = window.panels().cloned().collect();
        let Some((_, at, _)) = drawn.iter().find(|(id, _, panels)| *id == window.id && *panels == members) else { continue };
        let single = members.len() == 1;
        let Some(rect) = fitted_ribbon_rect(*at, window.rect, &measured, single, area) else { continue };
        let action = Action::MoveFloating { panel, rect };
        match serde_json::to_value(action).map_err(|error| error.to_string()).and_then(|action| command(app, false, &json!({"action": action}))) {
            Ok(_) => {}
            Err(error) => app.set_status(format!("Panel size was not applied: {error}")),
        }
        // The new size is drawn next frame, whether or not anything else asks for one.
        ctx.request_repaint();
    }
}

/// The rect a floating torn-off ribbon window needs so its panels show whole, or None when it
/// has it already. measured is what its panels measured of themselves while the window was
/// drawn at drawn; now is the window's rect after this frame's moves and resizes. What shows of
/// each body is what the drawn window held of it (the docking layer may draw a body larger than
/// its window, and the rest is cut off), so the shortfall is taken there and added to the size
/// the window has now: a window dragged by its title bar keeps its size wherever it goes.
/// Comparing the bodies with the moved rect instead counted every step of a drag to the left (or
/// up) as missing width (or height), so the window grew by the drag with its right edge fixed.
/// Where the fitted window would pass the bottom or right edge of area it moves up or left; only
/// a window bigger than the whole area is cut to it.
fn fitted_ribbon_rect(drawn: [f32; 4], now: [f32; 4], measured: &[crate::ribbon::Fit], single: bool, area: egui::Rect) -> Option<[f32; 4]> {
    let [dx, dy, dw, dh] = drawn;
    let (right, bottom) = (dx + dw, dy + dh);
    let short = |f: &crate::ribbon::Fit| f.needed - (f.rect.bottom().min(bottom) - f.rect.top()).max(0.0);
    let taller: f32 = measured.iter().map(|f| if single { short(f) } else { short(f).max(0.0) }).sum();
    let wider = measured.iter().map(|f| f.min_w.max(f.rect.width()) - (f.rect.right().min(right) - f.rect.left()).max(0.0)).fold(0.0, f32::max).max(0.0);
    let [x, y, w, h] = now;
    let width = (w + wider).min(area.width());
    let height = (h + taller).max(70.0).min(area.height());
    let left = x.min(area.right() - width).max(area.left());
    let top = y.min(area.bottom() - height).max(area.top());
    if [left - x, top - y, width - w, height - h].iter().all(|d| d.abs() < 1.0) {
        return None;
    }
    Some([left, top, width, height])
}

/// How near (points) to the main window's left, right or bottom edge the pointer dragging a
/// torn-off ribbon panel's window must be for the panel to dock there.
pub const RIBBON_SNAP: f32 = 56.0;

/// How near (points) to another torn-off ribbon panel the pointer must be to join it.
pub const RIBBON_JOIN: f32 = 24.0;

/// An edge of the main window a torn-off ribbon panel docks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonEdge {
    Left,
    Right,
    Bottom,
}

impl RibbonEdge {
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Bottom => "bottom",
        }
    }
}

/// Where a torn-off ribbon panel dragged with the pointer at `pointer` (main window points)
/// docks: within [`RIBBON_SNAP`] of the docking area's left or right edge, or of its bottom
/// edge or anywhere below it (the command line and the status bar). Above the docking area
/// (the ribbon) and elsewhere, nowhere: it floats.
pub fn ribbon_drop_edge(pointer: egui::Pos2, area: egui::Rect) -> Option<RibbonEdge> {
    if !pointer.is_finite() || pointer.y < area.top() {
        return None;
    }
    if pointer.x <= area.left() + RIBBON_SNAP {
        Some(RibbonEdge::Left)
    } else if pointer.x >= area.right() - RIBBON_SNAP {
        Some(RibbonEdge::Right)
    } else if pointer.y >= area.bottom() - RIBBON_SNAP {
        Some(RibbonEdge::Bottom)
    } else {
        None
    }
}

/// A torn-off ribbon panel's window being dragged, as last seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RibbonDrag {
    window: u64,
    edge: Option<RibbonEdge>,
    /// Another torn-off ribbon window under the pointer, which the dragged one joins.
    join: Option<u64>,
}

fn ribbon_drag_id() -> egui::Id {
    egui::Id::unique("draftcraft-ribbon-window-drag")
}

/// Where the in-window floating windows were while nothing was dragged.
fn ribbon_rest_id() -> egui::Id {
    egui::Id::unique("draftcraft-ribbon-window-rest")
}

/// The edge the current ribbon window drag would dock at, for tests and the preview.
pub fn ribbon_drop_preview(ctx: &egui::Context) -> Option<String> {
    let drag = ctx.data(|d| d.get_temp::<RibbonDrag>(ribbon_drag_id()))?;
    if drag.join.is_some() {
        return Some("join".into());
    }
    drag.edge.map(|e| e.name().to_string())
}

/// Find a torn-off ribbon panel's window that the user is dragging by its title bar, and where
/// the pointer is: one the dock area's drag has moved since nothing was dragged. Torn-off
/// ribbon panels always float inside the main window ([`Panels::allow_native`]), so the main
/// window gets every pointer event of the drag.
fn track_ribbon_drag(ctx: &egui::Context, layout: &Layout<Panel>, area: egui::Rect) -> Option<RibbonDrag> {
    let area_id = egui::Id::unique("draftcraft-docking");
    let ribbon_only = |w: &craft_ui::docking::Floating<Panel>| w.panels().count() > 0 && w.panels().all(|p| matches!(p, Panel::Ribbon { .. }));
    let dragging = craft_ui::docking::is_dragging::<Panel>(ctx, area_id);
    let mut rest: Vec<(u64, [f32; 4])> = ctx.data(|d| d.get_temp(ribbon_rest_id())).unwrap_or_default();
    let mut found = None;
    for w in layout.floating.iter().filter(|w| ribbon_only(w)) {
        // Moved by the dock area's title bar drag since it was last at rest.
        let before = rest.iter().find(|(id, _)| *id == w.id).map(|(_, r)| *r);
        if !dragging || before.is_none_or(|r| r == w.rect) {
            continue;
        }
        let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else { continue };
        // Over (or within a few points of) another torn-off ribbon panel: join it there.
        let join = layout
            .floating
            .iter()
            .filter(|o| o.id != w.id && ribbon_only(o))
            .find(|o| egui::Rect::from_min_size(egui::pos2(o.rect[0], o.rect[1]), egui::vec2(o.rect[2], o.rect[3])).expand(RIBBON_JOIN).contains(pointer))
            .map(|o| o.id);
        let edge = if join.is_some() { None } else { ribbon_drop_edge(pointer, area) };
        found = Some(RibbonDrag { window: w.id, edge, join });
        break;
    }
    if !dragging {
        rest = layout.floating.iter().map(|w| (w.id, w.rect)).collect();
        ctx.data_mut(|d| d.insert_temp(ribbon_rest_id(), rest));
    }
    if found.is_some() {
        // The main window redraws while another window moves over it.
        ctx.request_repaint();
    }
    found
}

/// Remember this frame's ribbon window drag, and return the one that ended: seen last frame,
/// not now.
fn finish_ribbon_drag(ctx: &egui::Context, now: Option<RibbonDrag>) -> Option<RibbonDrag> {
    let before = ctx.data(|d| d.get_temp::<RibbonDrag>(ribbon_drag_id()));
    ctx.data_mut(|d| match now {
        Some(drag) => {
            d.insert_temp(ribbon_drag_id(), drag);
        }
        None => {
            d.remove::<RibbonDrag>(ribbon_drag_id());
        }
    });
    before.filter(|b| now.is_none_or(|n| n.window != b.window))
}

/// Highlight the band of the main window the dragged panel docks into on release.
fn paint_ribbon_drop_preview(ctx: &egui::Context, area: egui::Rect, edge: Option<RibbonEdge>) {
    let Some(edge) = edge else { return };
    let t = crate::theme::Tokens::get();
    let band = match edge {
        RibbonEdge::Left => egui::Rect::from_min_max(area.min, egui::pos2(area.left() + 240.0, area.bottom())),
        RibbonEdge::Right => egui::Rect::from_min_max(egui::pos2(area.right() - 240.0, area.top()), area.max),
        RibbonEdge::Bottom => egui::Rect::from_min_max(egui::pos2(area.left(), area.bottom() - 140.0), area.max),
    };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("draftcraft-ribbon-drop-preview")));
    painter.rect_filled(band, 4.0, t.accent.gamma_multiply(0.28));
    painter.rect_stroke(band.shrink(1.0), 4.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
}

/// Outline the torn-off panel the dragged one joins on release.
fn paint_ribbon_join_preview(ctx: &egui::Context, target: egui::Rect) {
    let t = crate::theme::Tokens::get();
    let band = egui::Rect::from_min_max(egui::pos2(target.left(), target.bottom() - 6.0), egui::pos2(target.right(), target.bottom() + 60.0));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("draftcraft-ribbon-join-preview")));
    painter.rect_stroke(target.expand(2.0), 4.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
    painter.rect_filled(band, 4.0, t.accent.gamma_multiply(0.28));
}

/// The moves that put the torn-off ribbon panels of floating window `id` under those of the
/// torn-off window `target`, so the two float as one window.
pub fn ribbon_join_actions(layout: &Layout<Panel>, id: u64, target: u64) -> Vec<Action<Panel>> {
    let ribbon_only = |w: &craft_ui::docking::Floating<Panel>| w.panels().count() > 0 && w.panels().all(|p| matches!(p, Panel::Ribbon { .. }));
    let (Some(w), Some(t)) = (layout.floating.iter().find(|w| w.id == id), layout.floating.iter().find(|w| w.id == target)) else { return Vec::new() };
    if id == target || !ribbon_only(w) || !ribbon_only(t) {
        return Vec::new();
    }
    let mut anchor = t.panels().last().cloned().expect("a panel");
    let mut out = Vec::new();
    for p in w.panels().cloned().collect::<Vec<_>>() {
        out.push(Action::Move { panel: p.clone(), anchor: anchor.clone(), placement: Placement::Split(Zone::Bottom) });
        anchor = p;
    }
    out
}

fn join_ribbon_window(app: &mut crate::CadApp, id: u64, target: u64) {
    for action in ribbon_join_actions(&app.ui.docking.layout, id, target) {
        if let Err(error) = serde_json::to_value(action)
            .map_err(|error| error.to_string())
            .and_then(|action| command(app, false, &json!({"action": action})))
        {
            app.set_status(format!("Panels could not be joined: {error}"));
            return;
        }
    }
}

/// The moves that dock the torn-off ribbon panels of floating window `id` at `edge`: left or
/// right joins that dock column (making one when there is none), the bottom makes a row under
/// the drawing. Nothing when the window holds other panels.
pub fn ribbon_snap_actions(layout: &Layout<Panel>, id: u64, edge: RibbonEdge) -> Vec<Action<Panel>> {
    let Some(w) = layout.floating.iter().find(|w| w.id == id) else { return Vec::new() };
    let panels: Vec<Panel> = w.panels().cloned().collect();
    if panels.is_empty() || !panels.iter().all(|p| matches!(p, Panel::Ribbon { .. })) {
        return Vec::new();
    }
    let first = panels[0].clone();
    let mut out = Vec::new();
    match edge {
        RibbonEdge::Left | RibbonEdge::Right => {
            let side = if edge == RibbonEdge::Left { Side::Start } else { Side::End };
            let columns = dock_groups(layout, side);
            match columns.first().and_then(|column| column.last()).and_then(|group| group.first()) {
                Some(anchor) => out.push(Action::Move { panel: first.clone(), anchor: anchor.clone(), placement: Placement::Group { below: true, height: None } }),
                None => out.push(Action::MovePanel { panel: first.clone(), to: Target::NewDock { side } }),
            }
        }
        RibbonEdge::Bottom => out.push(Action::Move { panel: first.clone(), anchor: Panel::Canvas, placement: Placement::Split(Zone::Bottom) }),
    }
    // The window's other panels follow as tabs.
    for p in panels.into_iter().skip(1) {
        out.push(Action::Move { panel: p, anchor: first.clone(), placement: Placement::Split(Zone::Center) });
    }
    out
}

fn snap_ribbon_window(app: &mut crate::CadApp, id: u64, edge: RibbonEdge) {
    for action in ribbon_snap_actions(&app.ui.docking.layout, id, edge) {
        if let Err(error) = serde_json::to_value(action)
            .map_err(|error| error.to_string())
            .and_then(|action| command(app, false, &json!({"action": action})))
        {
            app.set_status(format!("Panel could not be docked: {error}"));
            return;
        }
    }
}

/// Whether the floating panels' own OS windows ignore input: while a modal dialog is up, since
/// egui's `Modal` blocks only the main window. egui's modal layer is last frame's; the app's
/// state covers the frame a modal opens in.
pub fn native_input_blocked(app: &crate::CadApp, ctx: &egui::Context) -> bool {
    app.shows_modal() || ctx.memory(|memory| memory.top_modal_layer()).is_some()
}

/// The panels' contents, names, size limits and icons for the dock area.
pub struct Panels<'a> {
    pub app: &'a mut crate::CadApp,
}

impl DockContent<Panel> for Panels<'_> {
    fn body(&mut self, ui: &mut egui::Ui, panel: &Panel) {
        let app = &mut *self.app;
        match panel {
            Panel::Canvas => {
                ui.painter().rect_filled(ui.max_rect(), 0.0, crate::theme::Tokens::get().canvas);
                crate::canvas::show(app, ui);
            }
            Panel::ToolSets => crate::palettes::toolsets(app, ui),
            Panel::QuickCalc => crate::palettes::quickcalc::show(app, ui),
            Panel::Layers => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-layers")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::palettes::layers_section(app, ui));
            }
            Panel::Properties => {
                egui::ScrollArea::vertical().id_salt("dock-properties").auto_shrink([false, false]).show(ui, |ui| {
                    crate::shortcut_menus::palette(app, ui, crate::palettes::properties_section, crate::shortcut_menus::properties_entries)
                });
            }
            Panel::ExternalRefs => {
                egui::ScrollArea::both().id_salt("dock-xrefs").auto_shrink([false, false]).show(ui, |ui| crate::xrefs::section(app, ui));
            }
            Panel::DesignCenter => crate::palettes::designcenter::show(app, ui),
            Panel::ToolPalettes => crate::palettes::toolpalettes::show(app, ui),
            Panel::SheetSet => crate::palettes::sheetset::show(app, ui),
            Panel::Ribbon { tab, panel } => {
                crate::ribbon::tearoff_panel_body(app, ui, tab, panel);
            }
        }
    }
    fn logical_label(&self, panel: &Panel) -> String {
        match panel {
            Panel::Ribbon { tab, panel } => format!("{} — {}", crate::i18n::t(panel), crate::i18n::t(tab)),
            _ => crate::i18n::t(panel.label()).into(),
        }
    }
    /// Torn-off ribbon panels float inside the main window, never in OS windows of their own:
    /// macOS runs its own move loop while an OS window is dragged by its title bar, in which the
    /// app gets no pointer events and draws no frames, so it could neither show where the panel
    /// docks nor dock it. Inside the main window the app runs the whole drag.
    fn allow_native(&self, panel: &Panel) -> bool {
        !matches!(panel, Panel::Ribbon { .. })
    }
    fn permissions(&self, panel: &Panel) -> Permissions {
        permissions(panel)
    }
    fn limits(&self, panel: &Panel) -> PanelLimits {
        let mut limits = panel_limits(panel);
        // A torn-off ribbon panel is never smaller than its tools: a docked card or a window
        // resized by hand keeps room for them all, and the widest column shows whole.
        if let Panel::Ribbon { tab, panel } = panel
            && let Some(fit) = self.app.ribbon_fit.get(&(*tab, *panel))
        {
            limits.min = egui::vec2(fit.min_w.clamp(limits.min.x.min(120.0), limits.max.x), fit.needed.clamp(60.0, 100_000.0));
        }
        limits
    }
    fn dock_heights(&self, panel: &Panel) -> Option<DockHeights> {
        match panel {
            // Layers keeps its list's height above Properties, which takes the rest of the column.
            Panel::Layers => Some(DockHeights::new(LAYERS_HEIGHT)),
            // A torn-off ribbon panel's card is as tall as its tools need.
            Panel::Ribbon { tab, panel } => self.app.ribbon_fit.get(&(*tab, *panel)).filter(|f| f.needed > 0.0).map(|f| DockHeights::new(f.needed)),
            _ => None,
        }
    }
    fn paint_icon(&mut self, painter: &egui::Painter, rect: egui::Rect, panel: &Panel, _color: egui::Color32) -> bool {
        let Some(icon) = panel.icon() else { return false };
        crate::icons::paint(painter, rect, icon, false);
        true
    }
}

fn panel_limits(panel: &Panel) -> PanelLimits {
    let (min, max_width) = match panel {
        Panel::Canvas => (egui::vec2(300.0, 180.0), 1_000_000.0),
        Panel::QuickCalc => (egui::vec2(240.0, 160.0), 600.0),
        Panel::ToolSets => (egui::vec2(220.0, 150.0), 480.0),
        Panel::Layers | Panel::Properties | Panel::ExternalRefs => (egui::vec2(220.0, 100.0), 720.0),
        Panel::DesignCenter | Panel::ToolPalettes | Panel::SheetSet => (egui::vec2(220.0, 160.0), 900.0),
        Panel::Ribbon { .. } => (egui::vec2(220.0, 120.0), 1_000.0),
    };
    PanelLimits { min, max: egui::vec2(max_width, 1_000_000.0) }
}

/// Open an on-demand palette (QuickCalc, DesignCenter, Tool Palettes, Sheet Set Manager). The
/// first time it floats by the right edge of the drawing, `width` wide; afterwards it returns
/// where it was closed.
pub(crate) fn open_on_demand(app: &mut crate::CadApp, panel: Panel, width: f32) -> Result<Value, String> {
    let first = !app.ui.docking.layout.contains(&panel) && !app.ui.docking.hidden.iter().any(|(p, _)| *p == panel);
    let r = command(app, false, &json!({ "operation": "open", "panel": panel.id() }))?;
    if !first {
        return Ok(r);
    }
    let area = app.canvas.rect.unwrap_or(egui::Rect::from_min_size(egui::pos2(220.0, 80.0), egui::vec2(1000.0, 800.0)));
    let h = (area.height() - 40.0).clamp(200.0, 560.0);
    let rect = [area.right() - width - 16.0, area.top() + 24.0, width, h];
    command(app, false, &json!({ "operation": "float", "panel": panel.id(), "rect": rect }))
}

/// Close an open palette, or open it.
pub(crate) fn toggle_on_demand(app: &mut crate::CadApp, panel: Panel, width: f32) -> Result<Value, String> {
    if app.ui.docking.layout.contains(&panel) {
        command(app, false, &json!({ "operation": "close", "panel": panel.id() }))
    } else {
        open_on_demand(app, panel, width)
    }
}

/// Close every torn-off ribbon panel (return them to the ribbon).
pub fn close_ribbon_panels(app: &mut crate::CadApp) {
    let panels: Vec<Panel> = app
        .ui
        .docking
        .layout
        .panels()
        .into_iter()
        .filter(|p| matches!(p, Panel::Ribbon { .. }))
        .cloned()
        .collect();
    if panels.is_empty() {
        return;
    }
    let mut ws = app.ui.docking.clone();
    for p in panels {
        let _ = ws.set_visible(p, false, None, permissions);
    }
    // Also drop any hidden Ribbon panels.
    ws.hidden.retain(|(p, _)| !matches!(p, Panel::Ribbon { .. }));
    if validate(&ws).is_ok() {
        app.ui.docking = ws;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A torn-off panel's body as drawn in a window at rect: inset by a border, under a title bar.
    fn body_fit(rect: [f32; 4], needed: f32, min_w: f32) -> crate::ribbon::Fit {
        let [x, y, w, h] = rect;
        let body = egui::Rect::from_min_max(egui::pos2(x + 1.0, y + 30.0), egui::pos2(x + w - 1.0, y + h - 1.0));
        crate::ribbon::Fit { needed, body: body.height(), rect: body, min_w, seen: true }
    }

    /// Dragging a torn-off panel's window by its title bar moves it at the same size, left and up
    /// as well as right and down. It used to grow by every step of a drag to the left, its right
    /// edge staying put, and to keep that width (joined panels then took it on too).
    #[test]
    fn a_torn_off_panel_dragged_left_keeps_its_width() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 200.0), egui::vec2(1800.0, 900.0));
        let start = [900.0, 400.0, 260.0, 120.0];
        let fit = body_fit(start, 89.0, 200.0);
        assert_eq!(fitted_ribbon_rect(start, start, &[fit], true, area), None, "it fits as it is");
        for (dx, dy) in [(-40.0, 0.0), (-300.0, 0.0), (40.0, 0.0), (0.0, -50.0), (-25.0, -25.0), (0.0, 30.0)] {
            let moved = [start[0] + dx, start[1] + dy, start[2], start[3]];
            assert_eq!(fitted_ribbon_rect(start, moved, &[fit], true, area), None, "moved by ({dx}, {dy}): no resize");
        }
        // A stack of three joined panels dragged left keeps its size too.
        let stack = [900.0, 400.0, 300.0, 400.0];
        let bodies: Vec<_> = (0..3)
            .map(|i| {
                let mut f = body_fit(stack, 89.0, 220.0);
                f.rect = egui::Rect::from_min_size(egui::pos2(901.0, 430.0 + 125.0 * i as f32), egui::vec2(298.0, 95.0));
                f
            })
            .collect();
        let moved = [700.0, 380.0, 300.0, 400.0];
        assert_eq!(fitted_ribbon_rect(stack, moved, &bodies, false, area), None);
    }

    /// A window too narrow for its widest column, or too short for its tools, still grows to fit,
    /// wherever it has just been moved.
    #[test]
    fn a_torn_off_panel_still_grows_to_fit_its_tools() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 200.0), egui::vec2(1800.0, 900.0));
        let drawn = [900.0, 400.0, 150.0, 120.0];
        let fit = body_fit(drawn, 150.0, 200.0);
        let moved = [800.0, 400.0, 150.0, 120.0];
        let r = fitted_ribbon_rect(drawn, moved, &[fit], true, area).expect("a bigger window");
        assert_eq!((r[0], r[1]), (800.0, 400.0), "where it was moved to");
        assert!((r[2] - (200.0 + 2.0)).abs() < 1.0, "as wide as its widest column: {r:?}");
        assert!((r[3] - (120.0 + 150.0 - 89.0)).abs() < 1.0, "as tall as its tools: {r:?}");
    }
}
