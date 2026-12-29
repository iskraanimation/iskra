//! The window tested without a window: the harness runs frames by hand with made-up pointer and
//! key input, and each area has its tests in a file of its own. What several areas use is here.

mod bones_tests;
mod brushes_tests;
mod curves_tests;
mod drawing_tests;
mod export_tests;
mod library_tests;
mod media_tests;
mod nodes_tests;
mod onion_tests;
mod palette_tests;
mod pegs_tests;
mod playback_tests;
mod poses_tests;
pub(crate) mod recorder;
mod scripts_tests;
mod select_tests;
mod shell_tests;
mod storyboard_tests;
mod text_tests;
mod timeline_tests;
mod viewport_tests;

use super::*;
use crate::stylus::PenSample;
use crate::tool_options::PLAIN_COLOUR;
use crate::viewport::Lays;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use iskra_model::{ArtContent, Interp, Part, Transform};

/// A window-less app: frames are run by hand with made-up input.
/// The box of the shot's main display.
fn main_display(h: &Harness) -> iskra_model::DisplayId {
    h.app.shot().expect("a shot").main_display()
}

struct Harness {
    ctx: egui::Context,
    app: IskraApp,
    time: f64,
    /// The pointer the last frame asked for.
    cursor: egui::CursorIcon,
    /// How large the window is.
    size: egui::Vec2,
}

impl Harness {
    fn new() -> Self {
        Self::with(Session::new())
    }

    /// The window over a shot whose layer is vector art: what is drawn follows the palette.
    fn vector() -> Self {
        let mut session = Session::new();
        let layer = session.project().shots[0].layers[0].id.0;
        session.execute("layer.setArtMode", json!({ "layer": layer, "mode": "vector" })).unwrap();
        Self::with(session)
    }

    fn with(session: Session) -> Self {
        let mut harness =
            Self { ctx: egui::Context::default(), app: IskraApp::new(session), time: 0.0, cursor: egui::CursorIcon::Default, size: egui::vec2(1000.0, 700.0) };
        // The tests click on what the tool's bar has, which the app hides.
        assert!(!harness.app.options_bar);
        harness.app.options_bar = true;
        // The app starts with the Select tool; the tests draw with the brush unless they say.
        assert_eq!(harness.app.tools.tool, Tool::Select);
        harness.app.tools.tool = Tool::Brush;
        // Two frames to lay out the panels and fit the view.
        harness.frame(vec![]);
        harness.frame(vec![]);
        // The app selects no layer by itself; the tests draw on the first one.
        assert_eq!((harness.app.layer, harness.app.peg), (None, None));
        harness.select_layer();
        harness
    }

    /// Select the first of the shot's layers that the page draws on, as a click on its row does:
    /// a board on the Storyboard page, else an animation layer. None where it has none.
    fn select_layer(&mut self) {
        let boards = self.app.page == Page::Storyboard;
        let layer = self.app.shot().and_then(|shot| shot.listed().iter().find(|layer| shot.is_board(layer.id) == boards).map(|layer| layer.id));
        (self.app.layer, self.app.peg) = (layer, None);
        self.frame(vec![]);
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.painted_by(events);
    }

    /// A frame, and all that it painted.
    fn painted_by(&mut self, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
        self.time += 1.0 / 60.0;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        let input = RawInput { screen_rect, time: Some(self.time), events, ..Default::default() };
        // No renderer takes the textures; say so, or dropping them unapplied panics.
        let mut output = self.ctx.run_ui(input, |ui| self.app.ui(ui));
        self.cursor = output.platform_output.cursor_icon;
        recorder::frame(&output);
        recorder::record("state", |to| write!(to, "{:?} {:?}", self.app.viewport.view, self.app.session.history().undo_label()));
        output.textures_delta.clear();
        output.shapes
    }

    /// Where `text` is written in the window, and nothing beside it: the uppermost, where it is
    /// in several places.
    fn written(&mut self, text: &str) -> Option<Rect> {
        fn find(shape: &egui::Shape, text: &str) -> Option<Rect> {
            match shape {
                egui::Shape::Text(written) if written.galley.text() == text => Some(written.visual_bounding_rect()),
                egui::Shape::Vec(shapes) => shapes.iter().rev().find_map(|shape| find(shape, text)),
                _ => None,
            }
        }
        self.painted_by(vec![]).iter().rev().find_map(|painted| find(&painted.shape, text))
    }

    /// Open the menu of what is at `at` with a right-click, and click through it: the titles of
    /// the menus in it, and of what is chosen in the last.
    fn choose(&mut self, at: Pos2, titles: &[&str]) {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
        for title in titles {
            let row = self.written(title).unwrap_or_else(|| panic!("the menu has {title}"));
            click(self, row.center());
            self.frame(vec![]);
        }
    }

    /// Press at (300, 350), drag 400 points to the right and let go.
    fn drag(&mut self) {
        self.drag_between(Pos2::new(300.0, 350.0), Pos2::new(700.0, 350.0));
    }

    /// Press at `from`, drag to `to` in twenty steps and let go.
    fn drag_between(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![button(from, true)]);
        for step in 1..=20 {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 20.0))]);
        }
        self.frame(vec![button(to, false)]);
        self.frame(vec![]);
    }

    /// The size in pixels of what is painted on the line art exposed at frame 0.
    fn painted(&self) -> Option<(u32, u32)> {
        let drawing = &self.app.session.project().shots[0].layers[0].drawing_at(0)?.drawing;
        let bounds = drawing.layer(ArtLayerKind::LineArt)?.content.bounds();
        Some((bounds.width(), bounds.height()))
    }
}

/// How many pixels across a round brush `size` pixels wide paints, its soft edge included.
fn across(size: f32, hardness: f32) -> f32 {
    2.0 * iskra_drawing::tip_reach(size / 2.0, hardness)
}

/// The pixels of an art layer as they are seen, plain colour as the swatch that has the colour.
fn as_swatches(h: &Harness, art: &ArtContent) -> iskra_drawing::IndexedSurface {
    let palette = &h.app.session.project().palette;
    art.to_indexed(|colour| palette.nearest(colour).unwrap_or_default()).indexed().expect("pixels").clone()
}

/// The swatches the drawing on frame 0 is painted with.
fn drawing_swatches(h: &Harness) -> Vec<u16> {
    let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).expect("a drawing").drawing;
    drawing.swatches().into_iter().map(|swatch| swatch.0).collect()
}

/// A drag from `from` to `to` with Alt held.
fn alt_drag(h: &mut Harness, from: Pos2, to: Pos2) {
    held_drag(h, Modifiers { alt: true, ..Modifiers::NONE }, from, to);
}

/// A drag from `from` to `to` with `held` held.
fn held_drag(h: &mut Harness, held: Modifiers, from: Pos2, to: Pos2) {
    h.frame(vec![Event::ModifiersChanged(held), Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: held }]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    h.frame(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: held }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

/// A click at `at` with Alt held.
fn alt_click(h: &mut Harness, at: Pos2) {
    held_click(h, Modifiers::ALT, at);
}

/// A click at `at` with `held` held.
fn held_click(h: &mut Harness, held: Modifiers, at: Pos2) {
    h.frame(vec![Event::ModifiersChanged(held), Event::PointerMoved(at)]);
    h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: held }]);
    h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: held }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
}

fn layer_density(h: &Harness, layer: LayerId) -> f64 {
    h.app.session.project().shots[0].layer(layer).unwrap().density
}

/// The names of the drawings on the first frames of the shot's first layer.
fn cells(h: &Harness, frames: u32) -> String {
    let layer = &h.app.session.project().shots[0].layers[0];
    (0..frames).map(|f| layer.drawing_at(f).map_or("-", |d| d.name.as_str())).collect::<Vec<_>>().join(" ")
}

/// One frame of a window of `inner` size whose outer corner is at `corner`, on a display
/// of the size `display`; and the commands it sent the window.
fn window_frame(ctx: &egui::Context, app: &mut IskraApp, corner: Pos2, display: egui::Vec2) -> Vec<egui::ViewportCommand> {
    let inner = Rect::from_min_size(corner + egui::vec2(0.0, 28.0), egui::vec2(1000.0, 700.0));
    let info = egui::ViewportInfo {
        inner_rect: Some(inner),
        outer_rect: Some(Rect::from_min_max(corner, inner.max)),
        monitor_size: Some(display),
        ..Default::default()
    };
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, inner.size())),
        viewports: std::iter::once((egui::ViewportId::ROOT, info)).collect(),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.ui(ui));
    output.textures_delta.clear();
    output.viewport_output.remove(&egui::ViewportId::ROOT).map(|out| out.commands).unwrap_or_default()
}

fn press(h: &mut Harness, modifiers: Modifiers, key: Key) {
    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    h.frame(vec![Event::ModifiersChanged(modifiers), event(true)]);
    h.frame(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
}

/// The dock's layout, written out as `dock::tests::shape` writes it.
fn layout(h: &Harness) -> String {
    fn shape(node: &dock::DockNode) -> String {
        match node {
            dock::DockNode::Split { vertical, a, b, .. } => format!("({} {} {})", shape(a), if *vertical { "/" } else { "|" }, shape(b)),
            dock::DockNode::Tabs { panels, active } => {
                let names: Vec<String> = panels.iter().enumerate().map(|(i, p)| format!("{p:?}{}", if i == *active { "*" } else { "" })).collect();
                format!("[{}]", names.join(" "))
            }
        }
    }
    shape(&h.app.prefs.layouts.animation)
}

fn tab(h: &Harness, panel: Panel) -> Rect {
    h.app.dock_drawn.0.iter().find(|(p, _)| *p == panel).expect("the panel has a tab").1
}

/// Scrolls the Properties panel down by `by`, to what is below what it shows.
fn scroll_properties(h: &mut Harness, by: f32) {
    let over = Pos2::new(h.app.properties.drawn.fields[0].center().x, 600.0);
    h.frame(vec![Event::PointerMoved(over)]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -by));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
}

/// Scroll the timeline's rows up by some rows' worth, with the wheel over them: the last
/// rows of a small window are below what it shows.
fn scroll_rows(h: &mut Harness) {
    let seen = h.app.timeline.rows_seen.expect("the timeline's rows are shown");
    h.frame(vec![Event::PointerMoved(seen.center())]);
    let delta = egui::vec2(0.0, -120.0);
    h.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
}

/// Set Always Visible on every deformer of the first shot, as its switch in Properties does.
fn always_visible(h: &mut Harness, on: bool) {
    let deformers: Vec<u64> = h.app.session.project().shots[0].deformers.iter().map(|bones| bones.id.0).collect();
    for deformer in deformers {
        h.app.run("deformer.setAlwaysVisible", json!({ "deformer": deformer, "visible": on }));
    }
}

/// Pick the deformer `layer` is given to, as a click on its node does: the one the Bones
/// tool works on.
fn pick_bones(h: &mut Harness, layer: LayerId) {
    let bones = h.app.session.project().layer(layer).and_then(|layer| layer.deformer);
    h.app.bones_in_hand = bones.map(|bones| (bones, layer));
}

/// Type a name for the marker at `flag` in its menu, on either timeline: Enter keeps it, and so
/// does a click elsewhere; Escape does not, and the menu forgets what was typed.
fn name_a_marker(h: &mut Harness, flag: Pos2, name: &dyn Fn(&Harness) -> String) {
    h.choose(flag, &["Name"]);
    assert!(h.ctx.text_edit_focused(), "the menu stays open for its field");
    h.frame(vec![Event::Text("Door".to_string())]);
    assert_eq!(name(h), "", "not yet: it is still being written");
    press(h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    assert_eq!((name(h).as_str(), &h.app.error), ("Door", &None));
    press(h, Modifiers::NONE, Key::Escape);
    h.frame(vec![]);
    assert!(h.written("Remove Marker").is_none());

    // The field is at the top of the menu, over the first of the colours.
    let field = |h: &mut Harness| {
        h.choose(flag, &[]);
        h.written(iskra_model::MARKER_COLOURS[0].0).expect("the menu is open").center() - egui::vec2(0.0, 26.0)
    };
    let at = field(h);
    click(h, at);
    assert!(h.ctx.text_edit_focused());
    h.frame(vec![Event::Text("way ".to_string())]);
    press(h, Modifiers::NONE, Key::Escape);
    h.frame(vec![]);
    assert_eq!(name(h), "Door");
    let at = field(h);
    click(h, at);
    press(h, Modifiers::NONE, Key::End);
    h.frame(vec![Event::Text(" 2".to_string())]);
    click(h, Pos2::new(500.0, 200.0));
    h.frame(vec![]);
    assert_eq!((name(h).as_str(), &h.app.error), ("Door 2", &None));
    assert!(h.written("Remove Marker").is_none());
}

fn click(h: &mut Harness, pos: Pos2) {
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frame(vec![]);
}

/// The first storyboard's clips as "name start-end".
fn cut(h: &Harness) -> String {
    let project = h.app.session.project();
    let clip = |c: &iskra_model::Clip| format!("{} {}-{}", project.shot(c.shot).map_or("?", |s| s.name.as_str()), c.start, c.end());
    project.storyboards[0].clips().iter().map(clip).collect::<Vec<_>>().join(", ")
}

fn clip(h: &Harness, shot: ShotId) -> Rect {
    h.app.storyboard_view.clips.iter().find(|(id, _)| *id == shot).expect("the shot has a clip on screen").1
}

/// A shot added after the one in hand, and made one second long.
fn second_shot(h: &mut Harness) -> ShotId {
    run(h, "shot.new");
    let shot = h.app.shot.unwrap();
    h.app.run("shot.setDuration", json!({ "shot": shot.0, "frames": 24 }));
    h.frame(vec![]);
    shot
}

fn run(h: &mut Harness, id: &str) {
    (commands::command(id).unwrap().run)(&mut h.app, &h.ctx.clone());
    h.frame(vec![]);
}

/// The shot without the peg that every shot's camera has from the start: for what is
/// about a camera at home, or counts the pegs and the rows of a shot.
fn bare_camera(h: &mut Harness) {
    let peg = h.app.session.project().shots[0].camera.parent.expect("a shot's camera has its peg");
    h.app.run("peg.delete", json!({ "peg": peg.0 }));
    h.frame(vec![]);
}

/// The centre of the viewport panel, which is where the view is centred.
fn viewport_center(h: &Harness) -> Pos2 {
    // Where it was drawn: under its bar, in the panel the dock gave it.
    h.app.viewport.shown_in.expect("the viewport is open").center()
}

/// A peg's pose on the frame in hand, where a move with the Animate switch on keys it.
fn peg_transform(h: &Harness, peg: PegId) -> Transform {
    h.app.session.project().shots[0].peg(peg).expect("the peg is in the shot").transform_at(h.app.tools.frame)
}

/// A layer of two drawings, on frames 0 and 4, the layer in hand on frame 4.
fn two_drawings(h: &mut Harness) -> LayerId {
    h.app.tools.frame = 0;
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 1, "ripple": false }));
    h.app.tools.frame = 4;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    assert_eq!(h.app.error, None);
    layer
}

/// The viewer's bar with its Art Layers part alone, which in the harness's narrow window is
/// otherwise past its end.
fn art_layers_alone(h: &mut Harness) {
    let hidden = ["display", "zoom", "follow", "onion", "guides", "clip", "mask"].map(str::to_string).into();
    h.app.prefs.viewport_bars.insert(h.app.page, bar::BarLayout { hidden, ..Default::default() });
    h.frame(vec![]);
    h.frame(vec![]);
}

fn peg_transform_at(h: &Harness, peg: PegId, frame: u32) -> Transform {
    h.app.session.project().shots[0].peg(peg).expect("the peg is in the shot").transform_at(frame)
}
