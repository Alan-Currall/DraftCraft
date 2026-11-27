//! Torn-off ribbon panels in their own OS windows, as the desktop app shows them (macOS,
//! Windows, X11): the floating panel is a separate egui viewport, its title bar drag moves that
//! window, and the main window never sees the press or the release. A small stand-in for the
//! OS windows runs each viewport's frames with its own pointer events, so a drag here goes
//! through the same code path a user's drag takes: press on the window's real title bar, move in steps,
//! release.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use draftcraft_ui_egui::{CadApp, Services, docking::Panel};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, ViewportCommand, ViewportId, ViewportInfo, pos2, vec2};
use egui_kittest::Harness;
use serde_json::json;

/// Where the main window's content sits on the desktop.
const ORIGIN: Pos2 = Pos2::new(0.0, 40.0);
const SCREEN: egui::Vec2 = egui::Vec2::new(1400.0, 900.0);

#[derive(Default)]
struct Os {
    windows: HashMap<ViewportId, Win>,
}

struct Win {
    /// Desktop rect of the content.
    rect: Rect,
    events: Vec<Event>,
}

impl Os {
    fn infos(&self) -> egui::ViewportIdMap<ViewportInfo> {
        let info = |rect: Rect| ViewportInfo {
            inner_rect: Some(rect),
            outer_rect: Some(rect),
            focused: Some(true),
            native_pixels_per_point: Some(1.0),
            monitor_size: Some(vec2(1600.0, 1000.0)),
            ..Default::default()
        };
        std::iter::once((ViewportId::ROOT, info(Rect::from_min_size(ORIGIN, SCREEN))))
            .chain(self.windows.iter().map(|(id, w)| (*id, info(w.rect))))
            .collect()
    }

    fn apply(&mut self, full: &egui::FullOutput) {
        for (id, out) in &full.viewport_output {
            let Some(w) = self.windows.get_mut(id) else { continue };
            for c in &out.commands {
                match c {
                    ViewportCommand::OuterPosition(p) => w.rect = Rect::from_min_size(*p, w.rect.size()),
                    ViewportCommand::InnerSize(s) => w.rect = Rect::from_min_size(w.rect.min, *s),
                    _ => {}
                }
            }
        }
    }
}

struct Native {
    h: Harness<'static, CadApp>,
    os: Rc<RefCell<Os>>,
    time: f64,
}

impl Native {
    fn new() -> Self {
        let mut s = draftcraft_engine::Session::new();
        s.open_drawing(draftcraft_engine::doc::Drawing::new_metric(), "970-base", None);
        let mut app = CadApp::new(s, Services::default());
        app.ui.in_window_menu = false;
        let os = Rc::new(RefCell::new(Os::default()));
        let shared = os.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            let input = {
                let mut os = shared.borrow_mut();
                let b = &viewport.builder;
                let rect = Rect::from_min_size(b.position.unwrap_or_default(), b.inner_size.unwrap_or(vec2(300.0, 200.0)));
                os.windows.entry(id).or_insert(Win { rect, events: Vec::new() });
                let viewports = os.infos();
                let w = os.windows.get_mut(&id).unwrap();
                egui::RawInput {
                    viewport_id: id,
                    viewports,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.rect.size())),
                    events: std::mem::take(&mut w.events),
                    focused: true,
                    ..Default::default()
                }
            };
            let mut full = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
            full.textures_delta.clear();
            shared.borrow_mut().apply(&full);
        });
        let mut h = Harness::builder().with_size(SCREEN).with_accessibility_check(false).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
        h.ctx.set_embed_viewports(false);
        let mut n = Native { h, os, time: 0.0 };
        n.frames(4);
        n
    }

    fn frame(&mut self) {
        self.time += 1.0 / 60.0;
        let infos = self.os.borrow().infos();
        let input = self.h.input_mut();
        input.viewports = infos;
        input.time = Some(self.time);
        self.h.step();
        let full = self.h.output().clone();
        self.os.borrow_mut().apply(&full);
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// The desktop rect of the OS window showing `panel`.
    fn window_of(&self, panel: &Panel) -> Option<Rect> {
        let layout = &self.h.state().ui.docking.layout;
        let w = layout.floating.iter().find(|w| w.panels().any(|p| p == panel))?;
        let vp = craft_ui::docking::DockArea::<Panel>::window_viewport(egui::Id::unique("draftcraft-docking"), w.id);
        self.os.borrow().windows.get(&vp).map(|w| w.rect)
    }

    fn send(&mut self, panel: &Panel, desktop: Pos2, button: Option<bool>) {
        let layout = &self.h.state().ui.docking.layout;
        let w = layout.floating.iter().find(|w| w.panels().any(|p| p == panel)).expect("floating");
        let vp = craft_ui::docking::DockArea::<Panel>::window_viewport(egui::Id::unique("draftcraft-docking"), w.id);
        let mut os = self.os.borrow_mut();
        let win = os.windows.get_mut(&vp).expect("an OS window");
        let local = desktop - win.rect.min.to_vec2();
        win.events.push(Event::PointerMoved(local));
        if let Some(pressed) = button {
            win.events.push(Event::PointerButton { pos: local, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
    }

    /// Press on the window's title bar at `grab` (from its top-left), drag to the desktop point
    /// `to` in steps, and let go there.
    fn drag_title(&mut self, panel: &Panel, grab: egui::Vec2, to: Pos2) -> Vec<Option<String>> {
        let start = self.window_of(panel).expect("an OS window").min + grab;
        self.send(panel, start, Some(true));
        self.frame();
        let mut previews = Vec::new();
        for k in 1..=12 {
            let at = start + (to - start) * (k as f32 / 12.0);
            self.send(panel, at, None);
            self.frame();
            self.frame();
            previews.push(draftcraft_ui_egui::docking::ribbon_drop_preview(&self.h.ctx));
        }
        self.send(panel, to, Some(false));
        self.frames(6);
        previews
    }
}

fn torn_off_draw() -> (Native, Panel) {
    let draw = Panel::Ribbon { tab: "Home", panel: "Draw" };
    let mut n = Native::new();
    draftcraft_ui_egui::docking::command(&mut n.h.state_mut(), false, &json!({"operation":"open","panel":"ribbon:Home:Draw"})).unwrap();
    draftcraft_ui_egui::docking::command(&mut n.h.state_mut(), false, &json!({"operation":"float","panel":"ribbon:Home:Draw","rect":[520.0, 300.0, 300.0, 180.0]}))
        .unwrap();
    n.frames(6);
    assert!(n.window_of(&draw).is_some(), "the torn-off panel is in its own OS window");
    (n, draw)
}

fn docked(n: &Native, draw: &Panel) -> bool {
    let layout = &n.h.state().ui.docking.layout;
    layout.contains(draw) && !layout.floating.iter().any(|w| w.panels().any(|p| p == draw))
}

#[test]
fn native_tearoff_dragged_to_the_left_edge_docks_there() {
    let (mut n, draw) = torn_off_draw();
    // As in the video: the cursor ends 2 px from the window's left edge.
    let previews = n.drag_title(&draw, vec2(150.0, 8.0), ORIGIN + vec2(2.0, 400.0));
    assert_eq!(previews.last().cloned().flatten().as_deref(), Some("left"), "a drop highlight shows at the left edge: {previews:?}");
    assert!(docked(&n, &draw), "docked at the left: {:?}", n.h.state().ui.docking.layout.floating);
    // Docked, it drags out again by its tab or drag bar, and floats.
    n.frames(3);
    let hits = craft_ui::docking::DockArea::<Panel>::hit_rects(&n.h.ctx, egui::Id::unique("draftcraft-docking"));
    let grip = hits
        .iter()
        .find(|(h, _)| matches!(h, craft_ui::docking::Hit::DragBar(p) | craft_ui::docking::Hit::Tab(p) if *p == draw))
        .map(|(_, r)| r.center())
        .unwrap_or_else(|| panic!("a grip on the docked panel: {hits:?}"));
    let to = pos2(700.0, 450.0);
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    n.h.event(Event::PointerMoved(grip));
    n.h.event(press(grip, true));
    n.frame();
    for k in 1..=10 {
        n.h.event(Event::PointerMoved(grip + (to - grip) * (k as f32 / 10.0)));
        n.frame();
    }
    n.h.event(press(to, false));
    n.frames(6);
    let layout = &n.h.state().ui.docking.layout;
    assert!(layout.floating.iter().any(|w| w.panels().any(|p| *p == draw)), "dragged out, it floats again");
}

#[test]
fn native_tearoff_dragged_to_the_right_edge_docks_there() {
    let (mut n, draw) = torn_off_draw();
    let previews = n.drag_title(&draw, vec2(150.0, 8.0), ORIGIN + vec2(SCREEN.x - 3.0, 400.0));
    assert_eq!(previews.last().cloned().flatten().as_deref(), Some("right"), "{previews:?}");
    assert!(docked(&n, &draw), "docked at the right");
}

#[test]
fn native_tearoff_dragged_over_the_command_line_docks_at_the_bottom() {
    let (mut n, draw) = torn_off_draw();
    // Grabbed by the right end of the title bar, near the ×, as in the video, and let go over
    // the command line and status bar 25 px above the window's bottom.
    let grab = vec2(300.0 - 40.0, 8.0);
    let previews = n.drag_title(&draw, grab, ORIGIN + vec2(640.0, SCREEN.y - 25.0));
    assert_eq!(previews.last().cloned().flatten().as_deref(), Some("bottom"), "{previews:?}");
    assert!(n.h.state().ui.docking.layout.contains(&draw), "never closed back into the ribbon by the drop");
    assert!(docked(&n, &draw), "docked at the bottom");
}

#[test]
fn native_tearoff_let_go_in_the_middle_keeps_floating() {
    let (mut n, draw) = torn_off_draw();
    let previews = n.drag_title(&draw, vec2(300.0 - 40.0, 8.0), ORIGIN + vec2(700.0, 450.0));
    assert!(previews.iter().all(Option::is_none), "{previews:?}");
    assert!(n.h.state().ui.docking.layout.floating.iter().any(|w| w.panels().any(|p| *p == draw)), "still floating, not returned to the ribbon");
}
