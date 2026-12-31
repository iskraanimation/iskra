//! The drawing viewport: shows the current frame of the shot and turns pen input into strokes.
//!
//! What is shown is what the shot's graph evaluates to on the frame (`iskra-eval`): the layers
//! that reach the display, each where its pegs put it.
//!
//! Drawings are shown tile by tile as egui textures, coloured from the palette on the CPU. A
//! texture is made once per tile and palette, so a stroke re-uploads only the tiles it touches.
//! Textures are kept after the frame they were drawn on, up to a budget, so that playing a
//! shot round doesn't make them again each time; and while it plays, those of the frames just
//! ahead are made a few at a time before the playhead gets there.
//! The GPU compositor (plan §4.8: id + coverage textures with the palette lookup in the
//! shader) replaces this later.
//!
//! A layer under pegs is shown where they put it, and the pen is taken back through them, so
//! a stroke lands on the drawing where it is seen. With several pegs in hand, the others go
//! along with the one that is dragged: moved as far, and turned and scaled about its pivot.
//! The Transform tool moves and turns a peg,
//! scales it by the handles of a box round what it carries, and shows the path an animated peg takes: a dot a frame, a square a keyframe. A square drags
//! to move that keyframe, and the handles of the keyframe under the playhead bend the path.

mod controls;
mod dispatch;
mod drawing;
mod fill;
mod guides;
mod input;
mod navigation;
mod output;
mod overlays;
mod pegs;
mod picture;
mod selection;

pub use input::ViewportInput;
pub use output::{Click, Found, ViewportOutput};

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::Vertex;
use egui::{Color32, PointerButton, Pos2, Sense, Shape, Stroke as Outline, TextureHandle, TextureOptions};
use iskra_drawing::{Affine, IndexedSurface, Point, Rect as PixelRect, Surface};
use iskra_engine::Session;
use iskra_model::{
    ArtContent, ArtLayerKind, GuideId, GuideKind, Layer, LayerId, Palette, Peg, PegId, Projection, Shape as Drawn, Shot, StyleId, SwatchId, Transform, Warp,
    Work,
};

use crate::onion::{Display, GhostPlace, LIGHT_TABLE_OPACITY, Motion, Shift, ghosts};
use crate::select::{Drag, Handle, Selection};
use crate::stylus::PenSample;
use crate::theme::{Role, Theme};
use crate::view::View;
use dispatch::Given;
pub(crate) use drawing::draws_vector;
use drawing::{ActiveStroke, Art, Polyline};
use fill::FillLive;
use guides::{guide_lines, mask_bands, outside, own_guide_lines};
use navigation::Zooming;
pub(crate) use navigation::{scrolled, wheeled};
use overlays::Shown;
use pegs::{FrameDrag, Grab, PegDrag, Sent, preview};
use picture::Picture;
pub(crate) use selection::ROTATE_HANDLE_OFFSET;

/// A drawing tile's side in pixels.
const TILE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Eraser,
    /// The paint bucket: fills an area of the colour art, out to the lines (plan §4.8).
    Fill,
    /// Takes the swatch that the drawing is painted with under the pointer.
    Eyedropper,
    /// Draws a line, a rectangle or an ellipse with the brush in hand.
    Shape,
    Select,
    /// Cuts lines along the edge of an outline or a box, and takes away what is inside.
    Cutter,
    /// Moves and turns a peg, with what is under it.
    Transform,
    /// Moves and turns the peg that moves the shot's camera: the Transform tool, on the camera.
    Camera,
    /// Lays a chain of bones on a layer's drawing, and poses it (plan §4.5).
    Bones,
    /// Drags the points and handles of vector art's shapes (plan §4.16).
    Points,
    /// Puts boxes of text on a text layer and types in them (plan §4.19).
    Text,
    /// Shows where a gradient or a picture lies on a filled area, and moves it (plan §4.20).
    Gradient,
    /// Zooms the view: a drag right or down zooms in, a click steps in and with Alt out, and a
    /// box drawn with Shift is zoomed to fill the viewport.
    Zoom,
}

/// How close to a selection handle a press counts as on it, in screen points.
pub(crate) const HANDLE_REACH: f32 = 9.0;

/// A press that moves less than this on screen, in points, is a click, not a drag.
pub(crate) const CLICK_SLOP: f32 = 3.0;

/// How far out from a corner of a selection the pointer turns it, in screen points.
const TURN_REACH: f32 = 26.0;
/// How near a side of a selection, between its handles, the pointer skews it.
const SKEW_REACH: f32 = 4.0;

/// What the pen does and where, as chosen in the toolbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tools {
    pub tool: Tool,
    pub swatch: SwatchId,
    /// A colour of its own to paint free colour with, where it is not the swatch's (sRGB,
    /// straight alpha).
    pub free: Option<[u8; 4]>,
    /// Which art layer of a drawing the brush and the eraser work on (plan §4.2).
    pub art: ArtLayerKind,
    /// The paint bucket closes gaps in the lines up to this wide, in scene units.
    pub gap: f32,
    /// The paint bucket takes paint away.
    pub unpaint: bool,
    /// The Select tool takes what it selects from the art layer in hand alone, and not from
    /// those under it too.
    pub select_one: bool,
    /// The Select tool draws a lasso around what it selects, and drags out no rectangle.
    pub lasso: bool,
    /// What the Select tool does to a selection, and the Cutter's cut, is done to every drawing
    /// of the layer.
    pub all_drawings: bool,
    /// The Cutter tool cuts along a box it drags out, and draws no outline.
    pub cut_box: bool,
    /// How the Cutter tool finishes the ends of vector lines it cuts.
    pub cut_cap: iskra_model::Cap,
    /// How the Brush lays its strokes: over what is drawn, behind it, or on it alone.
    pub paint_mode: iskra_drawing::PaintMode,
    /// On vector art, a stroke of the Brush is merged with the shapes of its swatch it overlaps.
    pub auto_flatten: bool,
    /// On vector art, the Brush leaves surfaces, areas with no middle line merged with those of
    /// their swatch, as paint does, rather than lines with a width.
    pub surface: bool,
    /// On vector art, the Brush sprays copies of a shape along the stroke (Moho's Scatter
    /// Brush, the user's of 2026-11-23), as `scatter_with` says.
    pub scatter: bool,
    pub scatter_with: iskra_drawing::Scatter,
    /// The Select tool's box or outline, and the Cutter's, takes what is under it on every
    /// layer that is seen and can be drawn on, not only the one in hand.
    pub all_layers: bool,
    /// The Select tool's click on vector art takes the piece of a line between the crossings
    /// either side of it, not the whole drawing.
    pub pieces: bool,
    /// The Select tool's click on vector art takes the one line or fill under it whole, not the
    /// whole drawing. Not with `pieces`.
    pub shapes: bool,
    /// The brush is the mixer brush, on free colour, and how it mixes.
    pub mixing: Mixing,
    /// The paint bucket gives the line under it the swatch, on the line art, and fills no area.
    pub fill_lines: bool,
    /// Which drawings of the layer the paint bucket fills the same place on.
    pub fill_on: FillOn,
    /// The frames picked on the timeline row of the layer in hand, first and last: what the
    /// paint bucket fills on with [`FillOn::Picked`].
    pub picked_frames: Option<[u32; 2]>,
    /// What the Shape tool draws.
    pub shape: Drawn,
    /// How it draws it: from the middle, filled, a rectangle's corners rounded (in scene
    /// units). Whether it is evened is Shift's, while it is dragged out.
    pub form: iskra_model::Form,
    pub frame: u32,
    /// What the Bones tool lays on a layer that has no deformer.
    pub lays: Lays,
    /// The Bones tool adds to a chain or a curve the layer has already: a drag off it pulls a
    /// new bone, or point, out of its end. Off, a press off it is a click, which selects the
    /// drawing under it. Until it is switched off.
    pub add_bones: bool,
    /// The Transform tool's box scales both ways alike, whichever handle is dragged. Shift,
    /// while one is dragged, is the other way about.
    pub uniform: bool,
    /// The Transform tool moves the peg's pivot, and leaves what the peg carries where it is.
    pub pivot: bool,
    /// The Transform tool turns and scales about a pivot of its own, dragged where it is
    /// wanted, and leaves the peg's pivot as it is.
    pub temp_pivot: bool,
    /// A click of the Transform tool on a drawing selects the nearest peg above it, and not
    /// its layer; a second click there goes one peg up.
    pub peg_select: bool,
    /// The Transform tool's side handles keep the area: one way grows as the other shrinks.
    pub squash: bool,
}

/// The mixer brush (plan §4.8): whether the brush is one, on free colour, and its settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mixing {
    pub on: bool,
    /// How much of what is painted under the brush it picks up, 0 to 1.
    pub wet: f32,
    /// How much paint a stroke has to lay down before the brush runs dry, 0 to 1: 1 never does.
    pub load: f32,
    /// How much of what it lays is what it picked up and not what it was loaded with, 0 to 1.
    pub mix: f32,
    pub flow: f32,
    /// Each stroke begins with the brush loaded anew with the colour in hand.
    pub reload: bool,
    /// Each stroke begins with nothing picked up.
    pub clean: bool,
}

impl Default for Mixing {
    fn default() -> Self {
        Self { on: false, wet: 0.5, load: 0.5, mix: 0.5, flow: 1.0, reload: true, clean: true }
    }
}

impl Mixing {
    fn settings(&self) -> iskra_model::MixerSettings {
        iskra_model::MixerSettings { wet: self.wet, load: self.load, mix: self.mix, flow: self.flow, ..Default::default() }
    }
}

impl Tools {
    /// Whether bones are laid and edited at rest, the drawings shown as drawn: with the Bones
    /// tool. The Transform tool poses them.
    pub fn rest(&self) -> bool {
        self.tool == Tool::Bones
    }

    /// The art layers the Select tool works on: the one in hand, alone or with those under it,
    /// or all of them where it takes what is on every layer seen.
    pub fn selected_art(&self) -> iskra_model::ArtReach {
        use iskra_model::ArtReach;
        match (self.all_layers, self.select_one) {
            (true, _) => ArtReach::All,
            (false, true) => ArtReach::Only(self.art),
            (false, false) => ArtReach::Down(self.art),
        }
    }
}

/// Which drawings of the layer the paint bucket fills the same place on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillOn {
    /// The drawing that is shown.
    #[default]
    Drawing,
    /// The drawings exposed on the frames picked on the layer's timeline row.
    Picked,
    /// Every drawing of the layer.
    Every,
}

impl FillOn {
    pub const ALL: [FillOn; 3] = [FillOn::Drawing, FillOn::Picked, FillOn::Every];

    pub fn name(self) -> &'static str {
        match self {
            FillOn::Drawing => "This Drawing",
            FillOn::Picked => "Picked Frames",
            FillOn::Every => "Every Drawing",
        }
    }
}

/// The kinds of deformer the Bones tool lays (plan §4.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lays {
    #[default]
    Bones,
    Curve,
    Envelope,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            // The app starts with the Select tool, so that a first click picks and paints nothing.
            tool: Tool::Select,
            swatch: SwatchId(1),
            free: None,
            art: ArtLayerKind::LineArt,
            gap: 0.0,
            unpaint: false,
            select_one: true,
            lasso: false,
            all_drawings: false,
            cut_box: false,
            cut_cap: iskra_model::Cap::Round,
            paint_mode: iskra_drawing::PaintMode::Over,
            auto_flatten: false,
            surface: false,
            scatter: false,
            scatter_with: iskra_drawing::Scatter::default(),
            all_layers: false,
            pieces: false,
            shapes: false,
            mixing: Mixing::default(),
            fill_lines: false,
            fill_on: FillOn::Drawing,
            picked_frames: None,
            shape: Drawn::Line,
            form: iskra_model::Form::default(),
            frame: 0,
            lays: Lays::Bones,
            add_bones: false,
            uniform: true,
            pivot: false,
            temp_pivot: false,
            peg_select: false,
            squash: false,
        }
    }
}

/// The palette in the colours of one of its styles (plan §4.8). It is kept for as long as the
/// palette and the style stay the same, so that what is made from it is made once.
#[derive(Default)]
pub(crate) struct Styled {
    of: Option<(Arc<Palette>, Vec<StyleId>, Arc<Palette>)>,
    /// A palette with one swatch in a colour that is being picked: which and what colour,
    /// the palette it was made from, and the one made.
    picking: Option<((SwatchId, [u8; 4]), Arc<Palette>, Arc<Palette>)>,
}

impl Styled {
    /// `palette` as `styles` show it; the palette itself where it has none of them.
    pub(crate) fn of(&mut self, palette: &Arc<Palette>, styles: &[StyleId]) -> Arc<Palette> {
        if !styles.iter().any(|style| palette.style(*style).is_some()) {
            return palette.clone();
        }
        match &self.of {
            Some((of, shown, made)) if Arc::ptr_eq(of, palette) && shown == styles => made.clone(),
            _ => {
                let made = Arc::new(palette.styled(styles));
                self.of = Some((palette.clone(), styles.to_vec(), made.clone()));
                made
            }
        }
    }

    /// `shown`, the palette as a shot shows it, with the swatch that is being `picked` in
    /// the colour it has so far; made anew only when that colour changes.
    pub(crate) fn picking(&mut self, shown: Arc<Palette>, picked: Option<(SwatchId, [u8; 4])>) -> Arc<Palette> {
        let Some(picked) = picked.filter(|(id, color)| shown.swatch(*id).is_some_and(|swatch| swatch.color != *color)) else {
            self.picking = None;
            return shown;
        };
        match &self.picking {
            Some((was, of, made)) if *was == picked && Arc::ptr_eq(of, &shown) => made.clone(),
            _ => {
                let mut made = Palette::clone(&shown);
                for swatch in made.swatches.iter_mut().filter(|swatch| swatch.id == picked.0) {
                    swatch.color = picked.1;
                }
                let made = Arc::new(made);
                self.picking = Some((picked, shown, made.clone()));
                made
            }
        }
    }
}

/// From a layer's drawing to the screen and back: through the pegs that place it, the bend its
/// deformer gives it, and the view.
pub(crate) struct DrawingSpace {
    bend: Option<Warp>,
    to_scene: Affine,
    to_pixels: Affine,
    view: View,
    center: Pos2,
}

impl DrawingSpace {
    pub(crate) fn to_screen(&self, at: iskra_model::kurbo::Point) -> Pos2 {
        let at = Point::new(at.x, at.y);
        let bent = self.bend.as_ref().map_or(at, |warp| warp.apply(at));
        let seen = self.to_scene.apply(bent);
        self.view.to_screen(self.center, [seen.x, seen.y])
    }

    pub(crate) fn to_drawing(&self, pos: Pos2) -> iskra_model::kurbo::Point {
        let [x, y] = self.view.to_scene(self.center, pos);
        let at = self.to_pixels.apply(Point::new(x, y));
        let at = self.bend.as_ref().map_or(at, |warp| warp.undo(at));
        iskra_model::kurbo::Point::new(at.x, at.y)
    }
}

/// Whether what is drawn on `layer` with the tools in hand is vector art: the art layer in hand
/// of the drawing on the frame is, or with no drawing there, the layer makes it so.
/// What bends `layer`'s drawings on `frame`: its own bones, with `own`, and a chain above that
/// bends it through its peg. `None` where nothing moves them.
fn warp_of(shot: &Shot, layer: &Layer, frame: u32, own: bool) -> Option<Warp> {
    let warp = match (own, layer.deformer) {
        (false, Some(_)) => shot.warp_of(&Layer { deformer: None, ..layer.clone() }, frame),
        _ => shot.warp_of(layer, frame),
    };
    warp.filter(|warp| !warp.is_still())
}

/// How many frames ahead of the playhead are made for the cache on each frame of the screen,
/// at most.
const CACHED_A_FRAME: usize = 2;
/// How long making frames for the cache may take of one frame of the screen, in seconds:
/// once one that is made has taken this long, no other is made until the next. The window is
/// drawn on the same thread, and waits while a frame is made.
const CACHE_TIME: f64 = 0.008;
/// How long the shot and the window have to be left alone, in seconds, before the shot's
/// frames are made ahead of playing: not while it is drawn on, when every stroke would have
/// them all made again, and not while the pointer moves or a key is pressed, when the window
/// would answer late.
const SETTLE: f64 = 0.5;
/// How long after the playhead last moved the frames that are kept are still shown, in
/// seconds: while it is dragged along, and not once it rests.
const SCRUB: f64 = 0.15;

/// From the space that `parent` gives what it carries, to what the viewport shows: the
/// scene, or with `flat` unset what the shot's camera sees of it on `frame`. `at` says at
/// which depth that space is seen: the one of the peg `at` and the pegs above it.
///
/// What moves the camera is shown flat whatever the view: seen through the camera it moves,
/// it would run from the pointer that drags it. So is what is behind the camera, which
/// the camera sees nowhere.
/// The onion skin of `layer` on `frame`, its ghosts placed and bent as the viewport has them:
/// what the Onion Skin panel lists.
pub(crate) fn ghosts_of(shot: &Shot, layer: &Layer, frame: u32, display: &Display) -> Vec<crate::onion::Ghost> {
    let placed = |frame: u32| space(shot, false, layer.parent, layer.parent, frame).m;
    let bent = |frame: u32| warp_of(shot, layer, frame, true);
    ghosts(layer, frame, display, &Motion { keys: Motion::keys_of(shot, layer), placed: &placed, bent: &bent })
}

pub(crate) fn space(shot: &Shot, flat: bool, parent: Option<PegId>, at: Option<PegId>, frame: u32) -> Affine {
    let world = shot.world(parent, frame);
    let carries_camera = at.is_some_and(|at| shot.ancestors(shot.camera.parent).any(|peg| peg.id == at));
    if flat || carries_camera {
        return world;
    }
    shot.seen(shot.depth(at, frame), frame).map_or(world, |seen| seen.mul(&world))
}

impl Viewport {
    /// `project` as its shots' skins show it ([`iskra_model::Project::as_skins_show`]), kept
    /// until the project changes.
    pub fn skins_show(&mut self, project: &Arc<iskra_model::Project>) -> Arc<iskra_model::Project> {
        match &self.skins_show {
            Some((of, shown)) if Arc::ptr_eq(of, project) => shown.clone(),
            _ => {
                let shown = project.as_skins_show();
                self.skins_show = Some((project.clone(), shown.clone()));
                shown
            }
        }
    }

    /// The emitter of the Particles node picked, which its rain, snow or wind come out of: a
    /// dashed orange outline, as the drawing being rigged has, where the camera sees it at the
    /// node's depth. An area is a box, a line a line and a point a cross. With a number of it
    /// being dragged in Properties, as it is dragged.
    fn paint_emitter(&mut self, painter: &egui::Painter, shot: &Shot, frame: u32) {
        #[cfg(test)]
        self.emitter_outline.clear();
        let Some(effect) = self.input.emitter.and_then(|id| shot.effect(id)).filter(|effect| effect.kind == iskra_model::PARTICLES) else { return };
        let number = |id: &str| match &self.input.live_effect {
            Some((of, param, iskra_model::Value::Number(value))) if *of == effect.id && param == id => *value,
            _ => effect.number(id, frame),
        };
        if !matches!(effect.choice("kind", frame).as_str(), "Rain" | "Snow" | "Wind") {
            return;
        }
        let (half_width, half_height) = match effect.choice("emitter", frame).as_str() {
            "Area" => (number("emitterWidth") / 2.0, number("emitterHeight") / 2.0),
            "Line" => (number("emitterWidth") / 2.0, 0.0),
            "Point" => (0.0, 0.0),
            _ => return,
        };
        // Placed on the frame at the node's depth as the camera saw it on the first frame, and
        // seen now as the viewport shows that depth.
        let depth = number(iskra_model::DEPTH);
        let Some(home) = shot.seen(depth, 0).and_then(|seen| seen.inverse()) else { return };
        let now = if self.flat { Some(Affine::IDENTITY) } else { shot.seen(depth, frame) };
        let Some(now) = now else { return };
        let center = painter.clip_rect().center();
        let (x, y) = (number("emitterX"), number("emitterY"));
        let screen = |dx: f64, dy: f64| {
            let seen = now.apply(home.apply(Point::new(x + dx, y + dy)));
            self.view.to_screen(center, [seen.x, seen.y])
        };
        let colour = crate::theme::Theme::of(painter.ctx()).colour(crate::theme::Role::Rigged);
        // Mutable for the tests, which keep where it was drawn.
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut draw = |line: Vec<Pos2>| {
            painter.extend(Shape::dashed_line(&line, Outline::new(1.8, colour), 8.0, 5.0));
            #[cfg(test)]
            self.emitter_outline.extend(line);
        };
        match (half_width > 0.0, half_height > 0.0) {
            (_, true) => {
                let corners =
                    [screen(-half_width, -half_height), screen(half_width, -half_height), screen(half_width, half_height), screen(-half_width, half_height)];
                draw(vec![corners[0], corners[1], corners[2], corners[3], corners[0]]);
            }
            (true, false) => draw(vec![screen(-half_width, 0.0), screen(half_width, 0.0)]),
            (false, false) => {
                let at = screen(0.0, 0.0);
                draw(vec![at - egui::vec2(8.0, 0.0), at + egui::vec2(8.0, 0.0)]);
                draw(vec![at - egui::vec2(0.0, 8.0), at + egui::vec2(0.0, 8.0)]);
            }
        }
    }
}

/// The space a peg's own values are in, as the viewport shows it: its parent's, carried by
/// the bones it follows, and less what it does not inherit.
fn peg_space(shot: &Shot, flat: bool, peg: &Peg, frame: u32) -> Affine {
    let above = shot.above(peg, frame);
    let carries_camera = shot.ancestors(shot.camera.parent).any(|above| above.id == peg.id);
    if flat || carries_camera {
        return above;
    }
    shot.seen(shot.depth(Some(peg.id), frame), frame).map_or(above, |seen| seen.mul(&above))
}

/// Where a layer's drawings are in what the viewport shows: at the layer's resolution, under
/// its pegs, and unless the view is flat as the camera sees them. "Scene" below is that.
#[derive(Clone, Copy)]
pub(crate) struct Placement {
    /// From drawing pixels to scene units.
    pub(crate) to_scene: Affine,
    /// From scene units to drawing pixels. `None` where the pegs flatten the drawing to a line
    /// or a point (a scale of nothing): it can be seen, barely, and not drawn on.
    pub(crate) to_pixels: Option<Affine>,
}

impl Placement {
    pub(crate) fn of(shot: &Shot, layer: &Layer, frame: u32, flat: bool) -> Self {
        // Under a peg that bends it, a chain above carries it by bending it, not the peg.
        let world = match shot.bending(layer) {
            Some(_) => {
                let world = shot.layer_world(layer, frame);
                let seen = (!flat).then(|| shot.seen(shot.depth(layer.parent, frame), frame)).flatten();
                seen.map_or(world, |seen| seen.mul(&world))
            }
            None => space(shot, flat, layer.parent, layer.parent, frame),
        };
        let to_scene = world.mul(&Affine::scale(1.0 / layer.density));
        // Through the camera a tilted layer is seen in perspective, which no flat transform
        // takes the pen back through: it is drawn on in the flat view.
        let leant = !flat && shot.tilted(layer.parent, frame);
        Self { to_scene, to_pixels: to_scene.inverse().filter(|_| !leant) }
    }

    /// Scene units per drawing pixel, evened out over the directions.
    fn scale(&self) -> f64 {
        self.to_scene.determinant().abs().sqrt()
    }
}

/// How many squares a side a tile of a layer seen in perspective is drawn in.
const TILTED_CELLS: usize = 8;

/// How many squares a side a tile of a layer that a deformer bends is drawn in.
const BENT_CELLS: usize = 16;

/// How many tile textures are kept: about 200 MB of them at four bytes a pixel. Past it, those
/// that were drawn longest ago go first.
const TEXTURE_BUDGET: usize = 768;
/// How many textures of the frames ahead are made on one frame of the screen while playing:
/// few enough not to hold up the frame that is showing.
const WARMED_A_FRAME: usize = 6;

/// How much of a board shows where it is reference under the animation (plan §7.2c).
const BOARD_OPACITY: f32 = 0.4;

/// How a layer is drawn.
#[derive(Clone, Copy)]
struct Look {
    /// What the tile's texture is multiplied by: white for the drawing as it is, white with
    /// less alpha to fade it, or an onion skin tint.
    color: Color32,
    /// Draw the layer's coverage in `color` alone, ignoring its swatches (onion skin).
    silhouette: bool,
    /// Of a silhouette, only its edges: what the layer covers as an outline.
    outline: bool,
    shift: Shift,
}

impl Look {
    const PLAIN: Look = Look { color: Color32::WHITE, silhouette: false, outline: false, shift: Shift { offset: [0.0, 0.0], rotation: 0.0 } };

    fn faded(opacity: f32) -> Look {
        Look { color: Color32::from_white_alpha((opacity * 255.0) as u8), ..Look::PLAIN }
    }
}

/// A picture of what goes through an effect node: made on the graphics card and kept there
/// by the frame cache, or made by the reference compositor and sent as a picture of the
/// window's, where there is no card to make it on.
enum Made {
    Card(egui::TextureId),
    Window(TextureHandle),
}

impl Made {
    fn id(&self) -> egui::TextureId {
        match self {
            Made::Card(id) => *id,
            Made::Window(texture) => texture.id(),
        }
    }
}

/// The picture of what goes through one effect node (plan §8).
struct ThroughPicture {
    /// What it is a picture of. `None` for one of a shot that was being posed, which is made
    /// again every time.
    of: Option<ThroughOf>,
    texture: Made,
    /// The count of the frame of the screen it was last drawn on.
    used: u64,
}

/// What a picture of an effect is of: the shot and the palette as they were, held so that
/// their addresses can't be reused, the frame, and the size it was made at.
struct ThroughOf {
    shot: Arc<Shot>,
    palette: Arc<Palette>,
    frame: u32,
    size: (u32, u32),
    space: iskra_model::WorkingSpace,
}

impl PartialEq for ThroughOf {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shot, &other.shot)
            && Arc::ptr_eq(&self.palette, &other.palette)
            && (self.frame, self.size, self.space) == (other.frame, other.size, other.space)
    }
}

/// The texture of one tile under one palette. It holds the tile and the palette so their
/// addresses, which are the cache key, can't be reused while the entry lives.
struct TileTexture {
    texture: TextureHandle,
    /// The count of the frame of the screen it was last drawn on.
    used: u64,
    _tile: Arc<photocraft_raster::Tile>,
    _palette: Arc<Palette>,
    _areas: Option<Arc<iskra_model::Areas>>,
}

#[derive(Default)]
pub struct Viewport {
    /// What the app says each frame, as [`Viewport::show`] was last given it.
    pub input: ViewportInput,
    /// What has come of the frame so far, given back at the end of [`Viewport::show`].
    output: ViewportOutput,
    pub view: View,
    /// The vector shapes last cut or copied, which the scatter brush sprays from the clipboard.
    scatter_clipboard: Vec<iskra_model::VectorShape>,
    /// The point editor's shape and picked points.
    pub points: crate::points::PointEditor,
    /// The Text tool's box being typed in, and the press it is making.
    pub text: crate::text_tool::TextTool,
    /// The Gradient/Texture tool's area shown, and the handle being dragged.
    pub placing: crate::placing::Placing,
    /// What the viewer said last of the display it looks through.
    #[cfg(test)]
    pub viewing_said: Option<String>,
    /// The display of the shot the viewer looks through, where it is not the main one (plan
    /// §8.6): the window's own, not the project's, and let go when another shot is shown. The
    /// Storyboard page shows the main one whatever this says.
    pub viewing: Option<iskra_model::DisplayId>,
    /// The shot as the display it looks through shows it: of which shot of the project's,
    /// through which display, and what was made.
    seen: Option<(Arc<Shot>, iskra_model::DisplayId, Arc<Shot>)>,
    /// The project as its shots' skins show it, made from the one it is of, which it is kept
    /// with until that changes.
    skins_show: Option<(Arc<iskra_model::Project>, Arc<iskra_model::Project>)>,
    /// With *Select All Drawings*, what the selection takes of the drawings of the other
    /// layers: each the same box or outline, in that drawing's pixels, with the drawing's
    /// pixels' place in the scene when it was made.
    pub(crate) also: Vec<(Selection, Affine)>,
    /// Whether the mixed picture was what was drawn.
    #[cfg(test)]
    pub mixed_shown: bool,
    /// The shot as only `work` of it, kept while the shot is the same: of which shot, which
    /// work, and what was made.
    worked: Option<(Arc<Shot>, Work, Arc<Shot>)>,
    /// Show the scene flat, as if nothing had a depth and the camera were at home, with the
    /// frame the camera sees drawn over it. Unset, the viewport looks through the camera.
    pub flat: bool,
    /// The shot was last drawn so. And while it is, nothing is painted from tiles.
    pub from_card: bool,
    /// Where in the window the viewport was last shown.
    #[cfg(test)]
    pub shown_in: Option<egui::Rect>,
    /// The art layers of the drawings that were painted, in the order they were.
    #[cfg(test)]
    pub painted_art: Vec<ArtLayerKind>,
    /// The view has been fitted to the camera frame once.
    fitted: bool,
    /// The palette in the style the shot is shown in.
    styled: Styled,
    /// The colour of the swatch in hand, as the shot shows it.
    ink: [u8; 4],
    /// The swatches that are protected (plan §4.8): what is painted with them is not painted
    /// over, erased or filled.
    pub protect: Vec<SwatchId>,
    /// What the mixer brush carries from one stroke to the next: the paint it is loaded with,
    /// and what it picked up. It is the window's, as the brush in hand is, and no undo
    /// changes it.
    pub carries: iskra_model::MixerState,
    /// Where the paint bucket has been dragged since it came down: on the screen, and in the
    /// drawing's pixels. Every place of it is filled when it is let go.
    fill_drag: Vec<(Pos2, [f64; 2])>,
    /// The bucket's drag is by the eraser end of the pen, and takes paint away.
    fill_erasing: bool,
    /// What the bucket's drag has filled so far, as the engine will when it is let go: shown
    /// in place of the art layer while it is dragged.
    fill_live: Option<FillLive>,
    stroke: Option<ActiveStroke>,
    /// How a deformer bends the layer in hand on the frame that is showing, if one does: the
    /// pen is taken back through it, so that a stroke lands on the drawing where it is seen.
    bend: Option<Warp>,
    /// The stroke that was finished on this frame of the screen: its layer, frame and art
    /// layer, with the art layer as the stroke left it. The project has the stroke only once
    /// the frame is drawn, so for that one frame it is shown from here, and does not go and
    /// come back.
    landed: Option<(LayerId, u32, ArtLayerKind, Art)>,
    /// The selection's drag that was let go on this frame of the screen: the project has its
    /// move only once the frame is drawn, so for that one frame the drawing is shown from its
    /// preview, and does not go back to where it was and come again.
    dropped: Option<Drag>,
    /// A flip or a turn of the selection asked for by its buttons, in the drawing's pixels: done
    /// as a drag of it is, on the next frame of the screen.
    pub(crate) operation: Option<Affine>,
    /// The Select tool's selection, on the current layer and frame.
    pub selection: Option<Selection>,
    /// The drawing guide in hand (plan §5, M7): strokes are held to it.
    pub guide: Option<GuideId>,
    /// It is switched off: in hand still, but neither shown nor held to.
    pub guide_off: bool,
    /// The guide in hand as the shot has it, or as a drag of one of its handles has it so far.
    pub(crate) held_guide: Option<GuideKind>,
    /// A handle of the guide in hand being dragged: which, and the guide as it is so far.
    guide_drag: Option<(GuideId, usize, GuideKind)>,
    /// A selection rectangle being dragged out, from and to, in drawing pixels.
    marquee: Option<(Point, Point)>,
    /// Where on screen a drag that zooms began: it zooms about there.
    zoom_from: Option<Pos2>,
    /// The Zoom tool's press, while the pointer is down.
    zooming: Option<Zooming>,
    /// A polyline whose corners are being clicked, until it is finished.
    polyline: Option<Polyline>,
    /// The outline of a lasso so far, while it is drawn, in the drawing's pixels.
    lassoing: Option<Vec<Point>>,
    /// Where the pointer is over the viewport, if it is.
    pub(crate) pointer: Option<Pos2>,
    /// The handle of the selection under the pointer, or the one being dragged: a turn shows
    /// a curved arrow for the pointer.
    pub(crate) hover_handle: Option<Handle>,
    /// Which way the curved arrow of a turn bulges, as an angle on screen: out from the box
    /// at the corner it was taken by.
    pub(crate) turn_facing: f32,
    /// The icon drawn as the pointer in the last frame.
    #[cfg(test)]
    pub(crate) pointer_icon: Option<&'static str>,
    /// The lasso and the swatch of a selection that a command is moving: they are the
    /// selection's again where it lands, the lasso moved as what it holds was.
    carried: Option<(Vec<iskra_model::LassoPart>, Option<SwatchId>)>,
    /// What is being dragged out or drawn is added to the selection (`false`) or taken from
    /// it (`true`), where it does not take its place: Shift or Alt was held at the press.
    combining: Option<bool>,
    /// A selection handle being dragged.
    drag: Option<Drag>,
    /// Where on screen the press that moves the selection was, and the way Shift holds the
    /// move to once it is pressed: 0 across, 1 up and down, kept to the end of the drag.
    drag_axis: (Pos2, Option<usize>),
    peg_drag: Option<PegDrag>,
    /// Those pegs while the one is dragged: each with its transform before the drag, and with
    /// the drag so far.
    peg_along: Vec<(PegId, Transform, Transform)>,
    /// The Transform tool's drag that has just ended: shown for the one frame until the
    /// project has what it asked for.
    peg_held: Option<PegDrag>,
    /// A Pose Control's point being dragged (POSES.md §4.23.11 step 3), and the drag that has
    /// just ended, until the project has what it asked for.
    control_drag: Option<controls::ControlDrag>,
    control_held: Option<controls::ControlDrag>,
    /// A control being moved by its name, and the move that has just ended.
    control_move: Option<controls::ControlMove>,
    /// A control's point dragged in the Controls panel, shown here as it goes.
    control_live: Option<controls::ControlDrag>,
    control_moved: Option<controls::ControlMove>,
    /// The pegs the Transform tool has in hand: a press on a control one of them carries is
    /// theirs, as a press on a drawing they carry is, unless the control is the one picked.
    control_pegs: Vec<PegId>,
    /// Where each control's name was drawn at each of its places: what is grabbed to move it.
    pub(crate) control_labels: Vec<(iskra_model::PoseControlId, usize, egui::Rect)>,
    /// Where each control's point was drawn, by the control.
    #[cfg(test)]
    pub(crate) controls_drawn: Vec<(iskra_model::PoseControlId, Pos2)>,
    /// The layer the Select tool's click took in hand, whose drawing it selects whole once
    /// the layer is the one in hand.
    whole_pending: Option<LayerId>,
    /// Where the selection's handles on its sides were drawn, the top's first.
    #[cfg(test)]
    pub side_handles: std::cell::RefCell<Vec<Pos2>>,
    /// The box round what the Transform tool's peg carries on the frame that is showing, in
    /// the peg's own space: its left, top, right and bottom. And the bounds of the drawings
    /// it was worked out from, kept for as long as they are the same drawings.
    pub(crate) scale_box: Option<(PegId, [f64; 4])>,
    box_bounds: Vec<(Arc<iskra_drawing::Drawing>, PixelRect)>,
    /// And where bones bend those bounds to, in the drawing's pixels, kept under the warp's
    /// key and the bounds.
    bent_bounds: Vec<((u64, PixelRect), [f64; 4])>,
    /// Where the handles of the box were: its corners, clockwise from the top left, then the
    /// middles of its sides, from the top's.
    #[cfg(test)]
    pub scale_handles: Vec<Pos2>,
    /// Where the pivot of the peg in hand was drawn.
    #[cfg(test)]
    pub pivot_on_screen: Option<Pos2>,
    /// The Transform tool's temporary pivot, in the peg's own space: which peg's, and where.
    /// It is kept across frames while the same layer and peg are in hand.
    pub(crate) temp_pivot: Option<(PegId, [f64; 2])>,
    /// The layer and the peg in hand that the temporary pivot was set with.
    temp_for: (Option<LayerId>, Option<PegId>),
    /// A corner of the camera's frame being dragged with the Camera tool, which zooms the
    /// camera and moves it at once.
    frame_drag: Option<FrameDrag>,
    /// Where the corners of the camera's frame were, as the Camera tool's handles; and the
    /// frame as the drag of one has it so far.
    #[cfg(test)]
    pub frame_handles: Vec<Pos2>,
    #[cfg(test)]
    pub frame_preview: Option<[Pos2; 4]>,
    /// A drag of the Bones tool.
    pub(crate) bone_drag: Option<crate::bones::BoneDrag>,
    /// The Bones tool's press is on something of the chain, or has become a drag: it is not
    /// a click that selects the drawing under it.
    pub(crate) bone_hit: bool,
    /// What the pointer is over, or drags, is a bone, a point or a handle of the layer in hand.
    pub(crate) bone_hover: bool,
    /// The deformer whose rest the Bones tool lays: the layer in hand's. Its drawing is shown
    /// as drawn, and what follows those bones where it is at rest; other layers stay posed.
    resting: Option<iskra_model::DeformerId>,
    /// The painted bounds of the drawing the Bones tool lays a rest on, kept for as long as
    /// it is the same drawing; and, for the tests, where its outline was drawn.
    pub(crate) rigged_bounds: Option<(Arc<iskra_drawing::Drawing>, PixelRect)>,
    #[cfg(test)]
    pub rigged_outline: Vec<Pos2>,
    /// Where the emitter that is drawn was.
    #[cfg(test)]
    pub emitter_outline: Vec<Pos2>,
    /// The drag of the Bones tool that has just ended: shown for the one frame until the
    /// project has what it asked for, so that the chain does not spring back for a moment.
    pub(crate) bone_held: Option<crate::bones::BoneDrag>,
    /// The joint of the chain that is selected with the Bones tool, by the place of the bone
    /// that starts at it: its circles are dragged in the viewport.
    pub(crate) bone_joint: Option<usize>,
    /// With the Bones tool, show each bone's reach: which bone has most of each place of the
    /// drawing, as dots in the bones' colours.
    pub show_reach: bool,
    /// Where that outline was drawn.
    #[cfg(test)]
    pub animating_outline: Option<egui::Rect>,
    /// The peg and the frame the view was last panned to follow, with the follow mode on.
    followed: Option<(PegId, u32)>,
    /// The bone that was last taken hold of to pose it, filled in the accent's orange until a
    /// press on nothing lets it go.
    pub bone_picked: Option<usize>,
    /// For *Reach*'s dots, the grid in the deformer's space and what each of its cells has
    /// painted in it: kept by what it was made of, as it takes a look at every pixel.
    pub(crate) reach_grid: Option<(u64, crate::bones::ReachGrid)>,
    /// The dots of the reach that were drawn: whose, by the bone's place, and where.
    #[cfg(test)]
    pub reach_dots: Vec<(usize, Pos2)>,
    /// Of the drawings the bones in hand bend, where they turn them over themselves; and the
    /// rings over what they only carry: on screen.
    #[cfg(test)]
    pub fold_dots: Vec<Pos2>,
    #[cfg(test)]
    pub carried_dots: Vec<(LayerId, Pos2)>,
    /// The layers whose reach dots were drawn.
    #[cfg(test)]
    pub reach_layers: Vec<LayerId>,
    /// The chains drawn faint with *Always Visible*: whose, and their joints on screen. A click
    /// with the Transform tool on one selects it.
    pub faint_chains: Vec<(LayerId, iskra_model::DeformerId, Vec<Pos2>)>,
    /// Where the joints of the chain the Bones tool works on were drawn.
    #[cfg(test)]
    pub bone_joints: Vec<Pos2>,
    /// The bone that was drawn in the accent's orange, as the selected one.
    #[cfg(test)]
    pub bone_lit: Option<usize>,
    /// The ends of the handles of the selected point of a curve as they were drawn: whether
    /// it is the one the line leaves by, and where.
    #[cfg(test)]
    pub bone_handles: Vec<(bool, Pos2)>,
    /// The points of a curve whose handles were drawn, once for each handle: every point's.
    #[cfg(test)]
    pub handles_shown: Vec<usize>,
    /// The handles of a curve's two stiff ends as they were drawn: of its first end, then of
    /// its last.
    #[cfg(test)]
    pub stiff_handles: Vec<Pos2>,
    /// The circles of the chain's joints as they were drawn: the joint, and the two radii.
    #[cfg(test)]
    pub bone_circles: Vec<(usize, f32, f32)>,
    /// Where the goal of the chain's IK was drawn, where it is on.
    #[cfg(test)]
    pub bone_goal: Option<Pos2>,
    /// The frames of the squares drawn so.
    #[cfg(test)]
    pub path_picked: Vec<u32>,
    /// Where the Transform tool was pressed, and whether the pointer has gone far enough from
    /// there since for it to be a drag, not a click.
    press: Option<(Pos2, bool)>,
    /// The Unity grid's lines as drawn, from and to on screen, for the tests.
    #[cfg(test)]
    pub unity_lines: Vec<(Pos2, Pos2)>,
    /// The frame that was cut to, for the tests.
    #[cfg(test)]
    pub clipped: Option<[Pos2; 4]>,
    /// Where each was drawn, and what it said.
    #[cfg(test)]
    pub burned_drawn: Vec<(String, egui::Rect)>,
    /// The bands the mask darkened when the viewport was last drawn.
    #[cfg(test)]
    pub masked: Vec<[Pos2; 4]>,
    /// The layers that the camera shows larger than their pixels allow on the frame that is
    /// showing, each with how many pixels of the picture one of its pixels is across.
    pub coarse: Vec<(LayerId, f64)>,
    /// In the flat view: the corners on screen of what the camera sees at depth 0, to draw
    /// over the drawings.
    camera_outline: Option<[Pos2; 4]>,
    #[cfg(test)]
    pub camera_frame: Option<[Pos2; 4]>,
    /// Where the path's keyframes were drawn, and the handles of the one under the playhead
    /// (arriving, leaving).
    #[cfg(test)]
    pub path_keys: Vec<(u32, Pos2)>,
    #[cfg(test)]
    pub bend_dots: Option<(Pos2, Pos2)>,
    /// Where the path's in-betweens were drawn, by their frames.
    #[cfg(test)]
    pub path_dots: Vec<(u32, Pos2)>,
    /// An in-between's dot being slid along the path: the way's spacing before the drag, and
    /// as the drag has it now.
    tween: Option<(Vec<f64>, Vec<f64>)>,
    textures: HashMap<(usize, usize, usize), TileTexture>,
    /// The filled areas of drawings that a palette paints with gradients and pictures (plan
    /// §4.20), by the addresses of the drawing and the palette: what their tiles are painted
    /// by. Held with both, and the frame of the screen they were last drawn on.
    areas: HashMap<(usize, usize), (Arc<iskra_model::Drawing>, Arc<Palette>, Arc<iskra_model::Areas>, u64)>,
    /// What goes through each effect node that is seen (plan §8), as a picture made by the
    /// reference compositor: kept while what it is of stays the same.
    through: HashMap<crate::playback::CardKey, ThroughPicture>,
    /// What the compositor made of what went through effect nodes, kept by what it was made
    /// of: a frame that is come back to, or an edit elsewhere in the shot, finds it again.
    made: iskra_render::Cache,
    /// How many of those the last frame of the screen showed, and how many it had to make.
    #[cfg(test)]
    pub through_shown: (usize, usize),
    /// The count of frames of the screen drawn so far.
    drawn: u64,
    /// What the shot shows on each frame, kept while the shot is the same.
    frames: iskra_eval::Cache,
    /// The frames of the shot that are made and kept on the card, in their order, for the
    /// timeline to mark: those that will play without being made first.
    pub cached_frames: Vec<u32>,
    /// How long the slowest frame took that was made for the cache since this was last
    /// taken, in seconds: the window stood still for that long.
    pub cache_took: Option<f64>,
    /// What the frames kept are of, as three numbers, and since when it has been that and
    /// been left alone.
    settled: Option<((usize, usize, u64), f64)>,
    /// The frame that was last shown, and when it became that: while the playhead is moved,
    /// the frames that are kept are shown, as when the shot plays.
    scrubbed: Option<(u32, f64)>,
    /// Whole frames made on the graphics card, which the shot is shown from while it plays.
    /// `None` where there is no card to make them on: the shot then plays from its tiles.
    pub cache: Option<crate::playback::FrameCache>,
    /// The last frame of the screen showed the shot from the cache.
    #[cfg(test)]
    pub from_cache: bool,
    /// How many tiles were last drawn through a deformer's mesh.
    #[cfg(test)]
    pub bent_tiles: usize,
    /// How many onion skin ghosts were last laid on merged, under or over all.
    #[cfg(test)]
    pub ghosts_merged: usize,
    /// How many onion skin ghosts were last drawn from tiles.
    #[cfg(test)]
    pub ghosts_drawn: usize,
}

impl Viewport {
    /// How many drawing tiles the last frame drew, and how many textures are kept.
    #[cfg(test)]
    pub fn tiles_shown(&self) -> usize {
        self.textures.values().filter(|texture| texture.used == self.drawn).count()
    }

    /// The widths, in the drawing's pixels, of the onion skin's outlines on screen.
    #[cfg(test)]
    pub fn outlines_shown(&self) -> std::collections::BTreeSet<usize> {
        // Of what is shown, the silhouettes' keys below the palettes' addresses are outlines.
        self.textures.iter().filter(|(key, texture)| texture.used == self.drawn && (1..=64).contains(&key.1)).map(|(key, _)| key.1).collect()
    }

    /// How many drawing tiles the last frame drew painted with gradients or pictures.
    #[cfg(test)]
    pub fn shaded_tiles_shown(&self) -> usize {
        self.textures.iter().filter(|(key, texture)| texture.used == self.drawn && key.2 != 0).count()
    }

    pub fn tiles_kept(&self) -> usize {
        self.textures.len()
    }

    /// How many frames have been evaluated, as against found already evaluated.
    #[cfg(test)]
    pub fn frames_evaluated(&self) -> u64 {
        self.frames.evaluated
    }

    /// Fit the camera frame in the viewport the next time it is shown.
    pub fn fit(&mut self) {
        self.fitted = false;
    }

    /// The shot worked on is `shot`: another than before is looked at through its main display.
    pub(crate) fn look_at(&mut self, shot: Option<iskra_model::ShotId>) {
        if self.input.shot != shot {
            self.viewing = None;
        }
        self.input.shot = shot;
    }

    /// The shot with the peg that is being edited as the edit has it so far.
    /// `shot` as only `work` of it, made once for as long as the shot is the same, so that
    /// what keeps frames of a shot by its address keeps them.
    fn worked(&mut self, shot: &Arc<Shot>, work: Work) -> Arc<Shot> {
        if work == Work::Whole {
            return shot.clone();
        }
        if let Some((_, _, made)) = self.worked.as_ref().filter(|(of, kept, _)| Arc::ptr_eq(of, shot) && *kept == work) {
            return made.clone();
        }
        let made = Arc::new(shot.only(work));
        self.worked = Some((shot.clone(), work, made.clone()));
        made
    }

    /// The point of the drawing in hand that is seen at `at`, which is in the drawing's
    /// pixels as its pegs place it: taken back through the bend of its bones, if they bend it.
    fn drawn(&self, at: Point) -> Point {
        self.bend.as_ref().map_or(at, |warp| warp.undo(at))
    }

    /// The shot as the window shows it standing still, for the compositor to draw: with the
    /// stroke that is being drawn and the selection that is being dragged in place of the
    /// drawing they are on, without the layers that are hidden or not of the work in hand,
    /// and unbent while the Bones tool lays a chain at rest. With it, what no shot says: the
    /// layers that are faded, and the onion skin's ghosts.
    /// Whether the light table fades `layer`: one that is not among the onion skin's layers,
    /// the layer in hand or all under the peg or the bones in hand; with nothing of them, any
    /// that is not the layer in hand, where there is one.
    pub(crate) fn faded(&self, current: Option<LayerId>, layer: LayerId) -> bool {
        match self.input.onioned.is_empty() {
            false => !self.input.onioned.contains(&layer),
            true => current.is_some_and(|current| current != layer),
        }
    }

    /// Whether the onion skin's ghosts are drawn merged, under or over all, as the compositor
    /// makes them: as the Onion Skin panel says, but not with Outlines Only, which only
    /// layer by layer shows, nor in the flat view, nor without the graphics card.
    fn merged(&self, display: &Display) -> bool {
        display.place != GhostPlace::WithLayer && !display.outline && !self.flat && !self.input.black && self.cache.is_some()
    }

    /// The onion skin's ghosts of the layer in hand and of those picked with it, in `own`'s
    /// order, `shot` placing them: each where the pegs had the layer on its own frame, as
    /// its deformer bent it there. Not of a layer seen in perspective.
    fn ghosts_for(&self, own: &Shot, shot: &Shot, current: Option<LayerId>, tools: &Tools, display: &Display, onion: [Color32; 2]) -> Vec<iskra_gpu::Ghost> {
        let (frame, at_rest) = (tools.frame, tools.rest());
        let mut found = Vec::new();
        for layer in own.layers.iter().filter(|layer| self.input.onioned.contains(&layer.id) && !shot.tilted(layer.parent, frame)) {
            let is_current = current == Some(layer.id);
            let bent = |frame: u32| warp_of(shot, layer, frame, !(at_rest && is_current));
            let placed = |frame: u32| space(shot, false, layer.parent, layer.parent, frame).m;
            let keys = Motion::keys_of(shot, layer);
            for ghost in ghosts(layer, frame, display, &Motion { keys, placed: &placed, bent: &bent }) {
                let Some(pool) = layer.drawing(shot.shown(layer, ghost.drawing)) else { continue };
                // Each is moved by its own move and then by the move of all.
                let shift = display.shift_of(ghost.drawing);
                let ([dx, dy], [ax, ay], [bx, by]) = (shift.apply([0.0, 0.0]), shift.apply([1.0, 0.0]), shift.apply([0.0, 1.0]));
                let shifted = Affine { m: [ax - dx, ay - dy, bx - dx, by - dy, dx, dy] };
                let [r, g, b, a] = ghost.color(onion).to_srgba_unmultiplied().map(|channel| f32::from(channel) / 255.0);
                found.push(iskra_gpu::Ghost {
                    under: layer.id,
                    drawing: pool.drawing.clone(),
                    to_frame: Projection::flat(&shifted.mul(&Placement::of(shot, layer, ghost.frame, false).to_scene)),
                    warp: bent(ghost.frame),
                    look: iskra_gpu::Look { opacity: a, tint: Some([r, g, b]) },
                    lines_only: display.line_art_only,
                    step: ghost.distance,
                });
            }
        }
        found
    }

    /// The compositor's view of the part of the viewport that is seen, at the screen's own
    /// pixels: `None` where it is too small or too large to make.
    fn card_view(&self, ui: &egui::Ui, rect: egui::Rect, center: Pos2, settings: &iskra_model::Settings) -> Option<iskra_render::View> {
        let points = ui.ctx().pixels_per_point();
        let (wide, high) = ((rect.width() * points).round(), (rect.height() * points).round());
        if !(1.0..=8192.0).contains(&wide) || !(1.0..=8192.0).contains(&high) {
            return None;
        }
        // From the frame's units to the picture's pixels, as the view has them.
        let (zoom, (sin, cos)) = (f64::from(self.view.zoom * points), f64::from(self.view.rotation).sin_cos());
        let origin = (center + self.view.pan - rect.min) * points;
        let from_frame = Affine { m: [zoom * cos, zoom * sin, -zoom * sin, zoom * cos, f64::from(origin.x), f64::from(origin.y)] };
        let frame = [f64::from(settings.width), f64::from(settings.height)];
        Some(iskra_render::View { width: wide as u32, height: high as u32, from_frame, frame })
    }

    /// Lay a picture the compositor made over all of the viewport's rect.
    fn lay_picture(painter: &egui::Painter, rect: egui::Rect, picture: egui::TextureId) {
        let mut mesh = egui::Mesh::with_texture(picture);
        let places = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        mesh.vertices.extend(places.iter().zip(uvs).map(|(&pos, [u, v])| Vertex { pos, uv: Pos2::new(u, v), color: Color32::WHITE }));
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(Shape::mesh(mesh));
    }

    /// The onion skin's ghosts merged, laid under or over all as `place` is the one asked
    /// for (the user's word, 2026-12-23).
    #[allow(clippy::too_many_arguments)]
    fn lay_merged_ghosts(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        (rect, center): (egui::Rect, Pos2),
        settings: &iskra_model::Settings,
        (shot, palette): (&Shot, &Arc<iskra_model::Palette>),
        (current, tools, display): (Option<LayerId>, &Tools, &Display),
        place: GhostPlace,
    ) {
        if display.place != place || !self.merged(display) {
            return;
        }
        let Some(view) = self.card_view(ui, rect, center, settings) else { return };
        let theme = Theme::of(ui.ctx());
        let onion = [theme.colour(Role::OnionBefore), theme.colour(Role::OnionAfter)];
        let found = self.ghosts_for(shot, shot, current, tools, display, onion);
        if found.is_empty() {
            return;
        }
        #[cfg(test)]
        {
            self.ghosts_merged = found.len();
        }
        if let Some(cache) = self.cache.as_mut() {
            let picture = cache.ghosts(shot, palette, settings.working_space, tools.frame, &view, &found);
            Self::lay_picture(painter, rect, picture);
        }
    }

    fn windowed(&self, shot: &Shot, current: Option<LayerId>, tools: &Tools, display: &Display, onion: [Color32; 2]) -> (Shot, iskra_gpu::Looks) {
        use iskra_gpu::{Look, Looks};
        let frame = tools.frame;
        let fading = self.input.work == Work::Whole && self.input.fade_boards;
        let mut own = if self.input.work == Work::Whole { shot.clone() } else { shot.only(self.input.work) };
        let at_rest = tools.rest();
        let mut looks = Looks::default();
        for at in 0..own.layers.len() {
            let is_current = current == Some(own.layers[at].id);
            // One art layer shown alone, of the drawing in hand or of all: the others are off,
            // for the card as for a layer that has them switched off.
            if let Some(shown) = display.shown_art.filter(|_| is_current || display.shown_art_all) {
                let off = &mut Arc::make_mut(&mut own.layers[at]).art_off;
                for other in ArtLayerKind::ALL.into_iter().filter(|kind| *kind != shown) {
                    if !off.contains(&other) {
                        off.push(other);
                    }
                }
            }
            let layer = own.layers[at].clone();
            // A board under the animation is reference, unless it is the layer in hand and
            // may be drawn on; on the light table the layers that are not in hand are faint.
            let reference = fading && shot.is_board(layer.id) && (!is_current || self.input.locked.is_some());
            if reference {
                looks.layers.insert(layer.id, Look { opacity: BOARD_OPACITY, tint: None });
            } else if display.light_table && self.faded(current, layer.id) {
                looks.layers.insert(layer.id, Look { opacity: LIGHT_TABLE_OPACITY, tint: None });
            }
            let live = self.live_art(layer.id, frame);
            let dragged = self.dragging().filter(|_| is_current);
            let unbend = at_rest && is_current && layer.deformer.is_some();
            if live.is_none() && dragged.is_none() && !unbend {
                continue;
            }
            let mut changed = Layer::clone(&layer);
            if unbend {
                changed.deformer = None;
            }
            if live.is_some() || dragged.is_some() {
                // The drawing on the frame, with what is being done to it. A stroke in an
                // empty cell has a drawing only once it is committed: here, one of its own.
                let exposed = changed.exposure.at(frame);
                let mut drawing = exposed.and_then(|id| changed.drawing(id)).map(|pool| iskra_drawing::Drawing::clone(&pool.drawing)).unwrap_or_default();
                for (art, preview) in drawing.art_layers.iter_mut().zip(dragged.iter().flat_map(|drag| &drag.preview)) {
                    if let Some(preview) = preview {
                        art.content = preview.clone();
                    }
                }
                if let Some((pixels, art)) = live.and_then(|(kind, pixels)| Some((pixels, drawing.art_layers.iter_mut().find(|art| art.kind == kind)?))) {
                    art.content = match pixels {
                        Art::Indexed(surface) => ArtContent::Indexed(surface),
                        Art::Rgba(surface) => ArtContent::Rgba(surface),
                    };
                }
                let drawing = Arc::new(drawing);
                match exposed.and_then(|id| changed.drawings.iter_mut().find(|pool| pool.id == id)) {
                    Some(pool) => pool.drawing = drawing,
                    None => {
                        let id = iskra_model::DrawingId(u64::MAX);
                        changed.drawings.push(iskra_model::PoolDrawing { id, name: String::new(), drawing });
                        changed.exposure.set(frame, 1, Some(id));
                    }
                }
            }
            own.layers[at] = Arc::new(changed);
        }
        // The onion skin, each layer's under it; merged, laid on apart under or over all.
        if !self.merged(display) {
            looks.ghosts = self.ghosts_for(&own, shot, current, tools, display, onion);
        }
        (own, looks)
    }

    pub(crate) fn posed<'a>(&self, shot: &'a Shot) -> Cow<'a, Shot> {
        let posed = self.posed_as_edited(shot);
        // Seen through another display than the main one: as if that one were.
        match self.looking_through(&posed).and_then(|display| posed.seen_through(display)) {
            Some(seen) => Cow::Owned(seen),
            None => posed,
        }
    }

    /// How many frames the viewport has evaluated, as against found kept.
    #[cfg(test)]
    pub(crate) fn evaluated(&self) -> u64 {
        self.frames.evaluated
    }

    /// The display other than the main one that the viewer looks through, if it does and the
    /// shot has it.
    pub(crate) fn looking_through(&self, shot: &Shot) -> Option<iskra_model::DisplayId> {
        self.viewing.filter(|display| self.input.work != Work::Boards && *display != shot.main_display() && shot.has_display(*display))
    }

    /// The shot with what is being edited as the edit has it.
    fn posed_as_edited<'a>(&self, shot: &'a Shot) -> Cow<'a, Shot> {
        let mut posed = self.posed_pegs(shot);
        // With a Pose Control's point where its drag has it, and one moved where it goes.
        if self.control_moving(&posed) || self.control_move.or(self.control_moved).is_some() {
            self.control_posed(posed.to_mut());
        }
        // While the Bones tool lays a rest its drawing is as it was drawn, and a peg that
        // follows those bones is where it is at rest too: as if it followed none.
        let rests = |peg: &Arc<Peg>| peg.follows.is_some_and(|follow| Some(follow.deformer) == self.resting);
        if posed.pegs.iter().any(rests) {
            for peg in posed.to_mut().pegs.iter_mut().filter(|peg| rests(peg)) {
                Arc::make_mut(peg).follows = None;
            }
        }
        // With an effect's parameter as it is being edited.
        let posed = match &self.input.live_effect {
            Some((id, param, value)) if posed.effect(*id).is_some() => {
                let mut changed = posed.into_owned();
                if let Some(held) = changed.effects.iter_mut().find(|effect| effect.id == *id).and_then(|effect| Arc::make_mut(effect).param_mut(param)) {
                    (held.value, held.keys) = (value.clone(), Default::default());
                }
                Cow::Owned(changed)
            }
            _ => posed,
        };
        // And with the chain the Bones tool has hold of as its drag has it.
        // Or, while a value of a chain is dragged in Properties, with the chain as it is there.
        let dragged = self.bone_drag.as_ref().or(self.bone_held.as_ref()).and_then(|drag| Some((drag.deformer?, &drag.now)));
        let Some((id, now)) = dragged.or(self.input.live_bones.as_ref().map(|bones| (bones.id, bones))) else { return posed };
        let mut posed = posed.into_owned();
        if let Some(deformer) = posed.deformer_mut(id) {
            *deformer = now.clone();
        }
        Cow::Owned(posed)
    }

    fn posed_pegs<'a>(&self, shot: &'a Shot) -> Cow<'a, Shot> {
        // The drag, or the one that has just ended until the project has what it asked for.
        let dragging = self.peg_drag.or(self.peg_held);
        let editing = dragging.map(|drag| drag.peg).or(self.input.live.map(|(peg, ..)| peg));
        let Some(at) = editing.and_then(|peg| shot.pegs.iter().position(|p| p.id == peg)) else { return Cow::Borrowed(shot) };
        let mut posed = shot.clone();
        // The pegs that go along with the one that is dragged, as the drag has them.
        if let Some(drag) = dragging {
            for (id, was, now) in &self.peg_along {
                if let Some(along) = posed.pegs.iter_mut().find(|peg| peg.id == *id) {
                    pegs::preview_pose(Arc::make_mut(along), drag.frame, self.input.animate, was, now);
                }
            }
        }
        let tween = self.tween.as_ref().map(|(_, now)| now.clone());
        let peg = Arc::make_mut(&mut posed.pegs[at]);
        match (dragging, self.input.live) {
            // The values it changes as letting it go will put them: where they are animated as
            // keys, so that the motion path stays, and shows how it will be.
            (Some(drag @ PegDrag { grab: Grab::Move | Grab::Rotate | Grab::Pivot | Grab::Scale { .. } | Grab::Skew { .. }, .. }), _) => {
                let sent = Sent::of(&drag);
                let (frame, animate) = (drag.frame, self.input.animate);
                let (still, animation) = (&mut peg.transform, &mut peg.animation);
                preview(&mut animation.position, &mut still.position, frame, animate, true, sent.position);
                preview(&mut animation.rotation, &mut still.rotation, frame, animate, false, sent.rotation);
                preview(&mut animation.scale, &mut still.scale, frame, animate, false, sent.scale);
                preview(&mut animation.skew, &mut still.skew, frame, animate, false, sent.skew);
                still.pivot = sent.pivot.unwrap_or(still.pivot);
            }
            (Some(PegDrag { grab: Grab::Spot, .. }), _) => {}
            (Some(PegDrag { grab: Grab::Key(frame), now, .. }), _) => peg.animation.position.set(frame, now.position),
            (Some(PegDrag { grab: Grab::Bend { frame, .. }, bend, .. }), _) => {
                if let Some(key) = peg.animation.position.key_mut(frame) {
                    key.bend = Some(bend);
                }
            }
            (Some(PegDrag { grab: Grab::Tween { key, .. }, .. }), _) => {
                if let Some(spacing) = tween {
                    peg.animation.position.set_chart(key, &spacing);
                }
            }
            // The onion skin shows the peg on other frames, which stay as they are.
            (None, Some((_, now, frame))) => {
                let was = peg.transform_at(frame);
                pegs::preview_pose(peg, frame, self.input.animate, &was, &now);
            }
            (None, None) => {}
        }
        Cow::Owned(posed)
    }

    /// Draw the viewport and handle its input. Returns the command a finished stroke or drag
    /// asks for. `peg` is the peg the Transform tool works on.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        input: ViewportInput,
        session: &Session,
        layer: Option<LayerId>,
        peg: Option<PegId>,
        tools: &Tools,
        brush: &iskra_drawing::InHand,
        display: &mut Display,
        pen: Option<PenSample>,
    ) -> ViewportOutput {
        self.input = input;
        if let Some(cache) = &mut self.cache {
            cache.divide = self.input.divide;
        }
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::drag());
        // What the scatter brush sprays from the clipboard, taken as a stroke begins.
        if tools.scatter && tools.scatter_with.preset == iskra_drawing::ScatterPreset::Clipboard && self.stroke.is_none() {
            self.scatter_clipboard = session.clipboard_shapes();
        }
        // What the last frame's stroke or drag left is in the project by now.
        (self.landed, self.dropped) = (None, None);
        let rect = response.rect;
        #[cfg(test)]
        {
            self.shown_in = Some(rect);
        }
        let center = rect.center();
        // As the shots' skins show them: what is drawn on is what is seen.
        let project = self.skins_show(session.project());
        let settings = &project.settings;
        if !self.fitted {
            self.view.fit(rect, settings.width as f32, settings.height as f32);
            self.fitted = true;
        }

        // The shot as it is in the project.
        let shot = self.input.shot.and_then(|id| project.shot(id));
        // While the view has the pen, no tool does.
        let panning = self.navigate(ui, &response, shot, layer, peg, tools, display);
        self.put_away(layer, peg, tools);
        // With bones selected, the Transform tool poses them and nothing else: a press that
        // misses a joint or a handle would move the peg.
        let peg = peg.filter(|_| !(tools.tool == Tool::Transform && self.input.bones_picked));
        // Drawings are coloured as the palette style the shot is shown in has them.
        let colours = self.styled.of(&project.palette, shot.map_or(&[], |shot| &shot.styles));
        // A colour being picked for a swatch is seen on the drawings before it is let go.
        let colours = self.styled.picking(colours, self.input.recolouring);
        self.ink = tools.free.unwrap_or_else(|| colours.color(tools.swatch));
        let given = Given { response: &response, shot, layer, peg, tools, brush, pen, display, settings, colours: &colours, panning };
        let command = self.ask_tools(ui, given);
        // The shot, or as the display that is looked through shows it.
        let project_shot = self.input.shot.and_then(|id| project.shots.iter().find(|shot| shot.id == id));
        let seen = self.seen_through(project_shot, shot);
        let shot = match &seen {
            Some(seen) => Some(Cow::Borrowed(&**seen)),
            None => shot.map(|shot| self.posed(shot)),
        };
        self.drawn += 1;
        let kept = seen.as_ref().or(project_shot).filter(|_| matches!(shot, Some(Cow::Borrowed(_))));
        let shot = shot.as_deref();
        let shown = self.evaluate(shot, kept, tools.frame);
        let (w, h) = (f64::from(settings.width) / 2.0, f64::from(settings.height) / 2.0);
        let corners = [[-w, -h], [w, -h], [w, h], [-w, h]].map(|p| self.view.to_screen(center, p));
        let colours = &colours;
        self.paint_picture(Picture { ui, painter: &painter, rect, project: &project, colours, shot, kept, shown: &shown, layer, tools, display, corners });

        // While the film plays, what a tool draws over it is put away: the handles, the bones,
        // the selection and the motion path. The guides and the mask are the view's, and stay.
        // Where the view is only looked at, the Export page's player, they are never drawn.
        let tooling = !self.input.playing && !self.input.look_only;
        let shown = Shown { ui, response: &response, painter: &painter, shot, layer, peg, tools, settings, corners, tooling, panning };
        self.paint_overlays(shown, brush);
        self.output.command = command;
        std::mem::take(&mut self.output)
    }

    /// The Eyedropper: a press, or a drag, finds what the drawing in hand is painted with
    /// under the pointer, the line's or the fill's where there is no line: the swatch, or on
    /// free colour, which has none, the colour seen there, its art layers over each other and
    /// whole however thin the paint is. An art layer that is not seen, switched off or with
    /// the other shown alone, is not looked at.
    fn pick_input(
        &self,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        display: &Display,
        panning: bool,
    ) -> Option<std::result::Result<SwatchId, [u8; 4]>> {
        let (layer, place) = current?;
        let to_pixels = place.to_pixels?;
        if panning || !(response.drag_started_by(egui::PointerButton::Primary) || response.dragged_by(egui::PointerButton::Primary)) {
            return None;
        }
        let [x, y] = self.view.to_scene(response.rect.center(), response.interact_pointer_pos()?);
        let at = self.drawn(to_pixels.apply(Point::new(x, y)));
        let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
        let drawing = &layer.drawing_at(tools.frame)?.drawing;
        let seen = |kind: &ArtLayerKind| !layer.art_off.contains(kind) && display.shown_art.is_none_or(|shown| shown == *kind);
        // The top art layer first: what is seen there.
        ArtLayerKind::ALL.into_iter().rev().filter(seen).find_map(|kind| match &drawing.layer(kind)?.content {
            ArtContent::Rgba(surface) => {
                let mut found = [[0u8; 4]];
                surface.read_rgba8_into(iskra_model::Rect::new(x, y, x + 1, y + 1), &mut found);
                // The colour seen: of this art layer over the free colour under it.
                let under = |other: ArtLayerKind| {
                    seen(&other) && ArtLayerKind::ALL.iter().position(|k| *k == other) <= ArtLayerKind::ALL.iter().position(|k| *k == kind)
                };
                (found[0][3] > 0).then(|| drawing.free_colour_at(x, y, under)).flatten().map(Err)
            }
            // Indexed pixels, or those vector art is drawn as.
            content => content.indexed().map(|surface| surface.pixel(x, y)).filter(|pixel| pixel.coverage > 0).map(|pixel| Ok(pixel.swatch)),
        })
    }

    /// The way from a drawing placed as `place` to the screen and back, if it can be drawn on.
    fn drawing_space(&self, place: &Placement, center: Pos2) -> Option<DrawingSpace> {
        Some(DrawingSpace { bend: self.bend.clone(), to_scene: place.to_scene, to_pixels: place.to_pixels?, view: self.view, center })
    }

    /// Where a click was, as it is let go: a press that did not go far enough to be a drag.
    fn click(&mut self, response: &egui::Response, panning: bool) -> Option<Pos2> {
        if panning {
            self.press = None;
            return None;
        }
        if response.drag_started_by(PointerButton::Primary) {
            self.press = response.interact_pointer_pos().map(|at| (at, false));
        }
        if let (Some((from, moved)), Some(now)) = (self.press.as_mut(), response.interact_pointer_pos()) {
            *moved |= (now - *from).length() >= CLICK_SLOP;
        }
        if response.is_pointer_button_down_on() {
            return None;
        }
        match self.press.take()? {
            (at, false) => Some(at),
            _ => None,
        }
    }

    /// The chain drawn faint with *Always Visible* at `at` on screen, on a joint or along a
    /// bone, and its layer: the one drawn last where several are; not `whole`, the one that is
    /// drawn whole as well, nor one whose layer is locked.
    fn faint_under(&self, shot: &Shot, whole: Option<iskra_model::DeformerId>, at: Pos2) -> Option<(LayerId, iskra_model::DeformerId)> {
        let along = |a: Pos2, b: Pos2| {
            let way = b - a;
            let part = if way.length_sq() > 0.0 { ((at - a).dot(way) / way.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (a + way * part - at).length()
        };
        let locked = |id: LayerId| self.input.work != Work::Boards && shot.locks(id);
        let on = |joints: &[Pos2]| {
            joints.iter().any(|joint| (*joint - at).length() <= HANDLE_REACH) || joints.windows(2).any(|ends| along(ends[0], ends[1]) <= HANDLE_REACH * 0.6)
        };
        let mut seen = self.faint_chains.iter().rev();
        seen.find(|(layer, bones, joints)| Some(*bones) != whole && !locked(*layer) && on(joints)).map(|(layer, bones, _)| (*layer, *bones))
    }

    /// The layer whose drawing is under a point of the screen on `frame`: the first of those
    /// that are seen, the top one first, that has paint there, as its bones bend it. One that
    /// is hidden or switched off is not seen, and is passed over, as is one locked on its row
    /// of the Animation timeline.
    fn layer_under(&self, shot: &Shot, center: Pos2, at: Pos2, frame: u32) -> Option<LayerId> {
        let [x, y] = self.view.to_scene(center, at);
        // Only what is seen: not a layer hidden on its row, nor one of the work that is not
        // shown here, the animation on the Storyboard page or the boards where they are hidden.
        let work = self.input.work;
        let shown = |id: LayerId| match work {
            Work::Boards => shot.is_board(id),
            Work::Animation => !shot.is_board(id),
            Work::Whole => true,
        };
        let locked = |id: LayerId| work != Work::Boards && shot.locks(id);
        let mut seen = shot.stack().into_iter().filter(|id| !shot.hides(*id) && shown(*id) && !locked(*id));
        seen.find(|id| {
            let painted = || {
                let layer = shot.layer(*id)?;
                let pixel = Placement::of(shot, layer, frame, self.flat).to_pixels?.apply(Point::new(x, y));
                // On a layer that bones bend, the pixel that is seen there is where the bend
                // takes it from.
                let pixel = warp_of(shot, layer, frame, true).map_or(pixel, |warp| warp.undo(pixel));
                let (x, y) = (pixel.x.floor() as i32, pixel.y.floor() as i32);
                let drawing = &layer.drawing_at(frame)?.drawing;
                // Nor an art layer that is switched off.
                let there = drawing.art_layers.iter().filter(|art| !layer.art_off.contains(&art.kind)).any(|art| match &art.content {
                    ArtContent::Rgba(surface) => {
                        let mut found = [[0u8; 4]];
                        surface.read_rgba8_into(iskra_model::Rect::new(x, y, x + 1, y + 1), &mut found);
                        found[0][3] > 0
                    }
                    content => content.indexed().is_some_and(|surface| surface.pixel(x, y).coverage > 0),
                });
                Some(there)
            };
            painted() == Some(true)
        })
    }

    /// Draw an indexed layer's tiles through the view.
    #[allow(clippy::too_many_arguments)]
    /// The areas of `drawing` that `palette` paints with gradients and pictures, found once for
    /// each, or `None` where it paints none.
    fn areas_of(&mut self, drawing: &Arc<iskra_model::Drawing>, palette: &Arc<Palette>) -> Option<Arc<iskra_model::Areas>> {
        if !palette.is_shaded() {
            return None;
        }
        let now = self.drawn;
        let key = (Arc::as_ptr(drawing) as usize, Arc::as_ptr(palette) as usize);
        let found = self.areas.entry(key).or_insert_with(|| (drawing.clone(), palette.clone(), Arc::new(palette.areas_of(drawing)), now));
        found.3 = now;
        let areas = found.2.clone();
        if self.areas.len() > 64 {
            self.areas.retain(|_, (.., used)| *used + 2 > now);
        }
        (!areas.is_empty()).then_some(areas)
    }

    fn paint_layer(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        layer: Pixels,
        palette: &Arc<Palette>,
        to_scene: &Projection,
        warp: Option<&Warp>,
        look: Look,
    ) {
        // On the card, the drawings are in the compositor's picture.
        if self.from_card {
            return;
        }
        let center = painter.clip_rect().center();
        // A layer seen in perspective is drawn in small squares: across each, the picture is
        // stretched evenly, which over a small one is near enough to how it recedes. So is a
        // layer that a deformer bends (plan §4.5): the corners of the squares go where the
        // deformer puts them.
        let cells: usize = match (warp, to_scene.as_flat()) {
            (Some(_), _) => BENT_CELLS,
            (None, Some(_)) => 1,
            (None, None) => TILTED_CELLS,
        };
        // Of a bent layer, its squares from every tile, to be drawn in the warp's order: where
        // the drawing folds over itself, the one on top last, as the compositors have it.
        let mut bent: Vec<(f64, egui::TextureId, [Vertex; 4])> = Vec::new();
        for (coord, tile) in layer.tiles().tiles() {
            let bounds = coord.rect();
            // Where the corners of the tile's squares are on screen; `None` behind the camera.
            let at = |i: usize, j: usize| {
                let part = |from: i32, to: i32, step: usize| f64::from(from) + f64::from(to - from) * step as f64 / cells as f64;
                let drawn = Point::new(part(bounds.x0, bounds.x1, i), part(bounds.y0, bounds.y1, j));
                let p = to_scene.apply(warp.map_or(drawn, |warp| warp.apply(drawn)))?;
                Some(self.view.to_screen(center, look.shift.apply([p.x, p.y])))
            };
            let grid: Vec<Option<Pos2>> = (0..=cells).flat_map(|j| (0..=cells).map(move |i| (i, j))).map(|(i, j)| at(i, j)).collect();
            let seen: Vec<Pos2> = grid.iter().flatten().copied().collect();
            if seen.is_empty() || !egui::Rect::from_points(&seen).intersects(painter.clip_rect()) {
                continue;
            }
            // An outline is as wide on screen at every zoom: so many of the drawing's pixels
            // as the tile's top and left sides show it.
            let outline = (look.silhouette && look.outline).then(|| {
                let side = |a: Option<Pos2>, b: Option<Pos2>| a.zip(b).map_or(0.0, |(a, b)| a.distance(b));
                let across = side(grid[0], grid[cells]).max(side(grid[0], grid[cells * (cells + 1)]));
                crate::onion::outline_reach(across / TILE as f32)
            });
            // A silhouette doesn't depend on the palette, nor does its outline, which is kept
            // for each width; numbers this small are no palette's address.
            // A tile of a drawing painted with gradients is of its areas too.
            let areas = match layer {
                Pixels::Shaded { areas, .. } if !look.silhouette => Some(areas.clone()),
                _ => None,
            };
            let key = (
                Arc::as_ptr(tile) as usize,
                if look.silhouette { outline.unwrap_or(0) } else { Arc::as_ptr(palette) as usize },
                areas.as_ref().map_or(0, |areas| Arc::as_ptr(areas) as usize),
            );
            let now = self.drawn;
            let entry = self.textures.entry(key).or_insert_with(|| TileTexture {
                texture: {
                    crate::timings::count("tile textures made", 1);
                    ui.ctx().load_texture("tile", layer.tile_image(bounds, palette, look.silhouette, outline), TextureOptions::LINEAR)
                },
                used: now,
                _tile: tile.clone(),
                _palette: palette.clone(),
                _areas: areas,
            });
            entry.used = now;
            #[cfg(test)]
            {
                self.bent_tiles += usize::from(warp.is_some());
            }
            let mut mesh = egui::Mesh::with_texture(entry.texture.id());
            for j in 0..cells {
                for i in 0..cells {
                    // A square with a corner behind the camera is left out.
                    let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                    let Some(places) = corners.iter().map(|(i, j)| grid[j * (cells + 1) + i]).collect::<Option<Vec<Pos2>>>() else { continue };
                    let uv = |(i, j): (usize, usize)| Pos2::new(i as f32 / cells as f32, j as f32 / cells as f32);
                    let vertices = [0, 1, 2, 3].map(|at| Vertex { pos: places[at], uv: uv(corners[at]), color: look.color });
                    if let Some(warp) = warp {
                        let middle = |from: i32, to: i32, step: usize| f64::from(from) + f64::from(to - from) * (step as f64 + 0.5) / cells as f64;
                        bent.push((warp.order(Point::new(middle(bounds.x0, bounds.x1, i), middle(bounds.y0, bounds.y1, j))), entry.texture.id(), vertices));
                        continue;
                    }
                    let first = mesh.vertices.len() as u32;
                    mesh.vertices.extend(vertices);
                    mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
                }
            }
            if !mesh.vertices.is_empty() {
                painter.add(Shape::mesh(mesh));
            }
        }
        // The one on top last; a run of squares of one tile in one mesh.
        bent.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut mesh: Option<egui::Mesh> = None;
        for (_, texture, vertices) in bent {
            if mesh.as_ref().is_some_and(|mesh| mesh.texture_id != texture) {
                painter.add(Shape::mesh(mesh.take().expect("a mesh")));
            }
            let mesh = mesh.get_or_insert_with(|| egui::Mesh::with_texture(texture));
            let first = mesh.vertices.len() as u32;
            mesh.vertices.extend(vertices);
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
        }
        if let Some(mesh) = mesh {
            painter.add(Shape::mesh(mesh));
        }
    }
}

impl Viewport {
    /// While the shot plays: make some of the textures the frames just ahead will need, so
    /// that they are there when the playhead is.
    fn warm(&mut self, ui: &egui::Ui, shot: &Arc<Shot>, palette: &Arc<Palette>) {
        let mut made = 0;
        for frame in self.input.ahead.clone() {
            let coming = self.frames.frame(shot, frame);
            let drawings = coming.layers.iter().filter_map(|placed| shot.layer(placed.layer)?.drawing(placed.drawing?));
            for art in drawings.flat_map(|entry| &entry.drawing.art_layers) {
                let surface = Pixels::of(&art.content);
                for (coord, tile) in surface.tiles().tiles() {
                    let key = (Arc::as_ptr(tile) as usize, Arc::as_ptr(palette) as usize, 0);
                    if self.textures.contains_key(&key) {
                        continue;
                    }
                    if made == WARMED_A_FRAME {
                        return;
                    }
                    made += 1;
                    crate::timings::count("tile textures made ahead", 1);
                    let texture = ui.ctx().load_texture("tile", surface.tile_image(coord.rect(), palette, false, None), TextureOptions::LINEAR);
                    // As if drawn a frame ago: kept as long as what is on screen, but not
                    // counted as on it.
                    self.textures
                        .insert(key, TileTexture { texture, used: self.drawn.saturating_sub(1), _tile: tile.clone(), _palette: palette.clone(), _areas: None });
                }
            }
        }
    }
}

/// One tile of an indexed layer as an image: coloured from the palette, or as a white
/// silhouette of its coverage to be tinted.
/// An art layer's pixels, of either kind, for the tiles the viewport draws them from.
#[derive(Clone, Copy)]
enum Pixels<'a> {
    /// Swatches and coverage, coloured from the palette.
    Indexed(&'a IndexedSurface),
    /// The same, of art layer `art` of a drawing whose `areas` some of its swatches paint with
    /// gradients and pictures, blended in linear light when `linear`.
    Shaded { surface: &'a IndexedSurface, art: ArtLayerKind, areas: &'a Arc<iskra_model::Areas>, linear: bool },
    /// Colours of their own: a picture that was brought in.
    Rgba(&'a Surface),
}

impl<'a> Pixels<'a> {
    fn of(content: &'a ArtContent) -> Self {
        match content {
            ArtContent::Indexed(surface) => Pixels::Indexed(surface),
            ArtContent::Vector(art) => Pixels::Indexed(art.raster()),
            ArtContent::Rgba(surface) => Pixels::Rgba(surface),
        }
    }

    fn tiles(self) -> &'a Surface {
        match self {
            Pixels::Indexed(surface) | Pixels::Shaded { surface, .. } => surface.tiles(),
            Pixels::Rgba(surface) => surface,
        }
    }

    /// One tile as an image: in its colours, or as a white silhouette of what it covers, to
    /// be tinted; or with `outline` the edges of that silhouette alone, so many pixels wide.
    fn tile_image(self, bounds: PixelRect, palette: &Palette, silhouette: bool, outline: Option<usize>) -> egui::ColorImage {
        if let Some(reach) = outline.filter(|_| silhouette) {
            // What is covered a little way round the tile says where the tile's own edges are.
            let around = bounds.inflate(reach as i32);
            let covered: Vec<u8> = match self {
                Pixels::Indexed(surface) | Pixels::Shaded { surface, .. } => surface.to_rgba8(around, |_| [255; 4]).iter().map(|pixel| pixel[3]).collect(),
                Pixels::Rgba(surface) => {
                    let mut pixels = vec![[0u8; 4]; around.width() as usize * around.height() as usize];
                    surface.read_rgba8_into(around, &mut pixels);
                    pixels.iter().map(|pixel| pixel[3]).collect()
                }
            };
            let side = TILE + 2 * reach;
            let edge = crate::onion::edges(&covered, side, side, reach);
            let pixels: Vec<[u8; 4]> = (0..TILE * TILE).map(|at| [255, 255, 255, edge[(at / TILE + reach) * side + at % TILE + reach]]).collect();
            return egui::ColorImage::from_rgba_unmultiplied([TILE, TILE], pixels.as_flattened());
        }
        let pixels = match self {
            Pixels::Indexed(surface) | Pixels::Shaded { surface, .. } if silhouette => surface.to_rgba8(bounds, |_| [255; 4]),
            Pixels::Indexed(surface) => surface.to_rgba8(bounds, |swatch| palette.color(swatch)),
            Pixels::Shaded { surface, art, areas, linear } => iskra_drawing::shaded(surface, art, bounds, areas, |swatch| palette.shade(swatch), linear),
            Pixels::Rgba(surface) => {
                let mut pixels = vec![[0u8; 4]; TILE * TILE];
                surface.read_rgba8_into(bounds, &mut pixels);
                if silhouette {
                    pixels.iter_mut().for_each(|pixel| *pixel = [255, 255, 255, pixel[3]]);
                }
                pixels
            }
        };
        egui::ColorImage::from_rgba_unmultiplied([TILE, TILE], pixels.as_flattened())
    }
}

/// A curved arrow at `at`, a gentle arc with a head at each end, bulging the way `facing` (an
/// angle on screen) says: the pointer where a press turns a selection or a peg. Facing up and
/// to the right, it goes from the top left round to the bottom right.
pub(crate) fn paint_turn_cursor(painter: &egui::Painter, at: Pos2, facing: f32) {
    // A little more than a quarter of a ring, its chord's middle on the pointer.
    let turned = facing + std::f32::consts::FRAC_PI_4;
    let (radius, from, to) = (12.0_f32, -1.66_f32 + turned, 0.09_f32 + turned);
    let middle = (from + to) / 2.0;
    let centre = at - egui::vec2(middle.cos(), middle.sin()) * radius * ((to - from) / 2.0).cos();
    let on = |angle: f32| centre + egui::vec2(angle.cos(), angle.sin()) * radius;
    let arc: Vec<Pos2> = (0..=12).map(|step| on(from + (to - from) * step as f32 / 12.0)).collect();
    // A head at each end, pointing on along the ring.
    let head = |angle: f32, way: f32| {
        let tip = on(angle);
        let along = egui::vec2(-angle.sin(), angle.cos()) * way;
        let out = egui::vec2(angle.cos(), angle.sin());
        vec![tip + along * 4.0, tip - along * 1.0 + out * 3.5, tip - along * 1.0 - out * 3.5]
    };
    let colour = Color32::from_gray(20);
    painter.add(Shape::line(arc, Outline::new(1.5, colour)));
    for (angle, way) in [(to, 1.0), (from, -1.0)] {
        painter.add(Shape::convex_polygon(head(angle, way), colour, Outline::NONE));
    }
}

/// The pointer for a handle of a box: none for a turn, which the viewport draws as a curved
/// arrow, a two-way arrow along a side for a skew, and the cross for a move.
pub(crate) fn set_handle_cursor(ctx: &egui::Context, handle: Option<Handle>) {
    match handle {
        Some(Handle::Rotate) => ctx.set_cursor_icon(egui::CursorIcon::None),
        Some(Handle::Skew(side)) if side % 2 == 0 => ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
        Some(Handle::Skew(_)) => ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical),
        Some(Handle::Move) => ctx.set_cursor_icon(egui::CursorIcon::Move),
        _ => {}
    }
}

/// Which way the curved arrow of a turn at `pos` bulges: out from the middle of the box whose
/// `corners` are on screen, through the round `handle` if the pointer is on it, else through
/// the corner nearest the pointer.
pub(crate) fn facing(corners: &[Pos2; 4], pos: Pos2, handle: Option<Pos2>) -> f32 {
    let middle = corners.iter().fold(egui::Vec2::ZERO, |sum, corner| sum + corner.to_vec2()) / 4.0;
    let nearest = corners.iter().min_by(|a, b| (**a - pos).length().total_cmp(&(**b - pos).length())).copied().unwrap_or(pos);
    let through = handle.filter(|handle| (*handle - pos).length() <= HANDLE_REACH).unwrap_or(nearest);
    (through.to_vec2() - middle).angle()
}

/// Of a box whose `corners` are on screen in order round it, what a press at `pos` that is on
/// none of its handles does: just outside a corner it turns the box, and on a side it skews
/// along that side (clockwise from the top). `None` elsewhere. Unless `inside_skews`, only
/// the side's line and just outside it skew, so that a press anywhere inside a thin box moves.
pub(crate) fn turn_or_skew(corners: &[Pos2; 4], pos: Pos2, inside_skews: bool) -> Option<Handle> {
    // Inside, the pointer is on the same side of all four sides, whichever way round the box
    // is on screen.
    let crosses: Vec<f32> = (0..4)
        .map(|side| {
            let (a, b) = (corners[side], corners[(side + 1) % 4]);
            let (along, to) = (b - a, pos - a);
            along.x * to.y - along.y * to.x
        })
        .collect();
    let outside = !(crosses.iter().all(|c| *c >= 0.0) || crosses.iter().all(|c| *c <= 0.0));
    if outside && corners.iter().any(|&c| (c - pos).length() <= TURN_REACH) {
        return Some(Handle::Rotate);
    }
    // On a side's line itself, the pointer is inside as much as out.
    let on_a_line = crosses.iter().any(|c| c.abs() < 1e-3);
    if !(inside_skews || outside || on_a_line) {
        return None;
    }
    (0..4)
        .find(|side| {
            let (a, b) = (corners[*side], corners[(side + 1) % 4]);
            let along = b - a;
            let t = ((pos - a).dot(along) / along.length_sq().max(1e-6)).clamp(0.0, 1.0);
            (a + along * t - pos).length() <= SKEW_REACH
        })
        .map(Handle::Skew)
}

pub(crate) fn sides(corners: &[Pos2; 4]) -> [Pos2; 4] {
    [0, 1, 2, 3].map(|side| corners[side] + (corners[(side + 1) % 4] - corners[side]) / 2.0)
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::selection::is_flick;
    use super::*;

    #[test]
    fn a_flick_is_told_from_an_outline_round_something() {
        let arc = |turn: f64, steps: usize| -> Vec<Point> {
            (0..=steps).map(|step| step as f64 / steps as f64 * turn).map(|angle| Point::new(100.0 * angle.cos(), 100.0 * angle.sin())).collect()
        };
        // Straight, and bent as a hand flicks, a quarter round: flicks.
        assert!(is_flick(&[Point::new(0.0, 0.0), Point::new(40.0, 5.0)]));
        assert!(is_flick(&arc(std::f64::consts::FRAC_PI_2, 12)));
        // Round something, closed or nearly, or a C round it: outlines.
        assert!(!is_flick(&arc(std::f64::consts::TAU, 24)));
        assert!(!is_flick(&arc(std::f64::consts::TAU * 0.85, 24)));
        assert!(!is_flick(&arc(std::f64::consts::PI * 1.5, 24)));
    }
    use crate::prefs::Guide;

    #[test]
    fn guides_are_laid_over_the_frame_wherever_its_corners_are() {
        // A frame of 200 by 100 from (100, 50), and the same frame turned a quarter.
        let frame = [pos2(100.0, 50.0), pos2(300.0, 50.0), pos2(300.0, 150.0), pos2(100.0, 150.0)];
        let safe = &guide_lines(Guide::ActionSafe, frame)[0];
        assert_eq!((safe[0], safe[2], safe.len()), (pos2(110.0, 55.0), pos2(290.0, 145.0), 5), "a closed line a twentieth in from each side");
        assert_eq!(guide_lines(Guide::TitleSafe, frame)[0][0], pos2(120.0, 60.0));
        let thirds = guide_lines(Guide::Thirds, frame);
        assert_eq!(thirds.len(), 4);
        assert!((thirds[0][0].x - 166.666).abs() < 0.01 && thirds[0][0].y == 50.0 && thirds[0][1].y == 150.0, "{:?}", thirds[0]);
        let cross = guide_lines(Guide::Centre, frame);
        assert_eq!((cross[0][0], cross[1][1]), (pos2(200.0, 95.0), pos2(210.0, 100.0)));
        let turned = [frame[1], frame[2], frame[3], frame[0]];
        assert_eq!(guide_lines(Guide::Centre, turned)[0][0], pos2(210.0, 100.0), "it turns with the frame");
        // Twelve fields about the middle, the twelfth the frame itself, and four lines through it.
        let fields = guide_lines(Guide::Fields, frame);
        assert_eq!(fields.len(), 16);
        assert_eq!((fields[11][0], fields[11][2]), (pos2(100.0, 50.0), pos2(300.0, 150.0)));
        assert!((fields[5][0].x - 150.0).abs() < 0.01 && (fields[5][0].y - 75.0).abs() < 0.01, "field 6 is half the frame: {:?}", fields[5][0]);
    }

    #[test]
    fn a_mask_dims_what_is_outside_its_shape_and_own_guides_are_frames_margins_and_grids() {
        use crate::prefs::GuideKind;
        // A frame of 200 by 100, which is 2:1.
        let frame = [pos2(100.0, 50.0), pos2(300.0, 150.0)];
        let frame = [frame[0], pos2(frame[1].x, frame[0].y), frame[1], pos2(frame[0].x, frame[1].y)];
        // Wider than the frame: a band above and one below. 4:1 is half as high.
        let wide = mask_bands(4.0, frame, 2.0);
        assert_eq!(
            wide,
            [
                [pos2(100.0, 50.0), pos2(300.0, 50.0), pos2(300.0, 75.0), pos2(100.0, 75.0)],
                [pos2(100.0, 125.0), pos2(300.0, 125.0), pos2(300.0, 150.0), pos2(100.0, 150.0)]
            ]
        );
        // Narrower: a band on each side. A square is half as wide.
        let square = mask_bands(1.0, frame, 2.0);
        assert_eq!((square.len(), square[0][1], square[1][0]), (2, pos2(150.0, 50.0), pos2(250.0, 50.0)));
        assert!(mask_bands(2.0, frame, 2.0).is_empty() && mask_bands(0.0, frame, 2.0).is_empty());

        let outline = &own_guide_lines(GuideKind::Aspect(1.0), frame, 2.0)[0];
        assert_eq!((outline[0], outline[2], outline.len()), (pos2(150.0, 50.0), pos2(250.0, 150.0), 5));
        assert_eq!(own_guide_lines(GuideKind::Margin(25.0), frame, 2.0)[0][0], pos2(150.0, 75.0));
        let grid = own_guide_lines(GuideKind::Grid { columns: 4, rows: 2 }, frame, 2.0);
        assert_eq!(grid.len(), 4, "three lines down and one across");
        assert_eq!((grid[0][0], grid[3][0], grid[3][1]), (pos2(150.0, 50.0), pos2(100.0, 100.0), pos2(300.0, 100.0)));
        assert!(own_guide_lines(GuideKind::Grid { columns: 0, rows: 1 }, frame, 2.0).is_empty());
    }
}
