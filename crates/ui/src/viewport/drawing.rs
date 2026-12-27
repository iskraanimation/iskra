//! Drawing with the brush, the eraser and the shapes: a stroke as it is drawn, what it shows of
//! itself on the way, and the polyline that is clicked out.

use egui::{Key, PointerButton, Pos2};
use iskra_drawing::{BrushSettings, IndexedSurface, LiveRgba, LiveStroke, Point, Stroke, StrokePoint, Surface};
use iskra_model::{ArtContent, ArtLayerKind, Layer, LayerId, Shape as Drawn, SwatchId};
use serde_json::{Value, json};

use super::{HANDLE_REACH, Pixels, Placement, Tool, Tools, Viewport};
use crate::stylus::PenSample;

/// The art layer a stroke is drawn on, as it was or as the stroke has it so far: indexed, or
/// free colour.
#[derive(Clone)]
pub(super) enum Art {
    Indexed(IndexedSurface),
    Rgba(Surface),
}

impl Art {
    pub(super) fn pixels(&self) -> Pixels<'_> {
        match self {
            Art::Indexed(surface) => Pixels::Indexed(surface),
            Art::Rgba(surface) => Pixels::Rgba(surface),
        }
    }

    /// The art layer with `coverage` (0 to 1 for each pixel of `rect`, in rows) painted on
    /// it: with `swatch` on indexed art, leaving the `protected` swatches; in the colour
    /// `ink` on free colour. The inside of a shape that is filled.
    fn painted(&self, rect: iskra_model::Rect, coverage: &[f32], swatch: SwatchId, ink: [u8; 4], protected: &[SwatchId]) -> Art {
        let mut art = self.clone();
        match &mut art {
            Art::Indexed(surface) => surface.paint_protecting(rect, coverage, swatch, protected),
            Art::Rgba(surface) => iskra_drawing::fill_rgba(surface, rect, coverage, ink),
        }
        art
    }
}

/// A stroke in progress on an art layer of either kind.
enum Live {
    Indexed(LiveStroke),
    Rgba(LiveRgba),
    Mixer(LiveMixer),
    /// A vector stroke, seen over the pixels its vector art is drawn as (plan §4.16).
    Vector(iskra_drawing::LiveVector),
    /// Copies of a shape sprayed along the stroke, seen with the art they are laid on.
    Scatter(LiveScatter),
}

/// A stroke of the scatter brush in progress: the copies along the path so far, laid on the
/// art as it was and drawn as pixels anew whenever another is added.
struct LiveScatter {
    /// The art layer's shapes as they were, and the pixels they and the copies are drawn as.
    base: Vec<iskra_model::VectorShape>,
    layer: IndexedSurface,
    source: Vec<iskra_model::VectorShape>,
    scatter: iskra_drawing::Scatter,
    path: Vec<Point>,
    copies: usize,
}

impl LiveScatter {
    fn push(&mut self, points: &[StrokePoint]) {
        self.path.extend(points.iter().filter(|p| p.x.is_finite() && p.y.is_finite()).map(|p| Point::new(p.x, p.y)));
        let first = self.base.iter().map(|shape| shape.id.0 + 1).max().unwrap_or(1);
        let copies = iskra_drawing::scattered(&self.source, &self.path, &self.scatter, first);
        if copies.len() != self.copies {
            self.copies = copies.len();
            let all: Vec<iskra_model::VectorShape> = self.base.iter().cloned().chain(copies).collect();
            self.layer = iskra_model::VectorArt::new(all).raster().clone();
        }
    }
}

/// A stroke of the mixer brush in progress on free colour. What the brush lays depends on
/// all it has gone over, so the stroke so far is painted anew as it grows.
struct LiveMixer {
    before: Surface,
    layer: Surface,
    stroke: Stroke,
    settings: iskra_model::MixerSettings,
    /// What the brush carried when the stroke began.
    carried: iskra_model::MixerState,
}

impl Live {
    /// Start a stroke of `brush` on `before`: with `swatch` on indexed art, leaving the
    /// `protected` swatches; in the colour `ink` on free colour.
    fn start(before: &Art, brush: &BrushSettings, swatch: SwatchId, ink: [u8; 4], protected: &[SwatchId]) -> Live {
        Self::start_as(before, brush, swatch, ink, protected, iskra_drawing::PaintMode::Over)
    }

    /// [`Live::start`], the stroke laid in `mode`: over what is painted, under it or on it alone.
    fn start_as(before: &Art, brush: &BrushSettings, swatch: SwatchId, ink: [u8; 4], protected: &[SwatchId], mode: iskra_drawing::PaintMode) -> Live {
        match before {
            Art::Indexed(surface) => Live::Indexed(LiveStroke::new(surface, brush, swatch).protecting(protected.to_vec()).in_mode(mode)),
            Art::Rgba(surface) => Live::Rgba(LiveRgba::new_as(surface, &iskra_drawing::brush_in(brush, ink), mode)),
        }
    }

    /// Start a stroke of the mixer brush on free colour: with these `settings`, and the
    /// brush carrying what `carried` says.
    fn mixing(before: &Surface, brush: &BrushSettings, settings: iskra_model::MixerSettings, carried: iskra_model::MixerState) -> Live {
        let stroke = Stroke { brush: brush.clone(), points: Vec::new() };
        Live::Mixer(LiveMixer { before: before.clone(), layer: before.clone(), stroke, settings, carried })
    }

    fn push(&mut self, points: &[StrokePoint]) {
        let _timer = crate::timings::timer("viewport: stroke painted so far");
        match self {
            Live::Indexed(live) => _ = live.push(points),
            Live::Rgba(live) => _ = live.push(points),
            Live::Mixer(live) => {
                live.stroke.points.extend_from_slice(points);
                live.layer = live.before.clone();
                iskra_drawing::mix_rgba(&mut live.layer, &live.stroke, &live.settings, &mut live.carried.clone());
            }
            Live::Vector(live) => _ = live.push(points),
            Live::Scatter(live) => live.push(points),
        }
    }

    /// End the stroke as painted, for the engine to take in place of painting it again (see
    /// [`iskra_engine::Painted`]): with the art layer before and after it. The mixer brush and
    /// vector art are painted by the engine.
    fn finish(
        self,
        layer: LayerId,
        frame: u32,
        art_layer: ArtLayerKind,
        protect: &[SwatchId],
        mode: iskra_drawing::PaintMode,
        swatch: SwatchId,
    ) -> Option<iskra_engine::Painted> {
        let _timer = crate::timings::timer("viewport: stroke finished");
        let painted = |brush: &BrushSettings, points: &[StrokePoint], before, after| iskra_engine::Painted {
            layer: layer.0,
            frame,
            art_layer,
            brush: brush.clone(),
            points: points.to_vec(),
            swatch,
            protect: protect.to_vec(),
            mode,
            before,
            after,
        };
        match self {
            Live::Indexed(live) => {
                let (swatch, mode) = live.ink();
                let before = ArtContent::Indexed(live.before().clone());
                let (brush, points, protect) = (live.brush().clone(), live.points().to_vec(), live.protected().to_vec());
                Some(iskra_engine::Painted { swatch, mode, protect, ..painted(&brush, &points, before, ArtContent::Indexed(live.finish())) })
            }
            Live::Rgba(live) => {
                let before = ArtContent::Rgba(live.before().clone());
                let (brush, points) = (live.brush().clone(), live.points().to_vec());
                Some(painted(&brush, &points, before, ArtContent::Rgba(live.finish())))
            }
            Live::Mixer(_) | Live::Vector(_) | Live::Scatter(_) => None,
        }
    }

    /// The art layer with the stroke so far.
    fn art(&self) -> Art {
        match self {
            Live::Indexed(live) => Art::Indexed(live.layer().clone()),
            Live::Rgba(live) => Art::Rgba(live.layer().clone()),
            Live::Mixer(live) => Art::Rgba(live.layer.clone()),
            Live::Vector(live) => Art::Indexed(live.layer().clone()),
            Live::Scatter(live) => Art::Indexed(live.layer.clone()),
        }
    }
}

/// A polyline being clicked out, corner by corner. The engine gets it as one `drawing.shape`
/// command when it is finished.
pub(super) struct Polyline {
    layer: LayerId,
    frame: u32,
    art: ArtLayerKind,
    swatch: SwatchId,
    brush: BrushSettings,
    /// The art layer as it was, to draw the polyline so far on anew.
    before: Art,
    /// The corners that were clicked, in the drawing's pixels.
    corners: Vec<Point>,
    ink: [u8; 4],
    free: Option<[u8; 4]>,
    /// On vector art, what its lines are drawn with (the user's of 2026-11-23).
    vector: Option<iskra_drawing::VectorBrush>,
}

/// A stroke being drawn. The engine gets it as one `drawing.stroke` command when the pen lifts.
pub(super) struct ActiveStroke {
    layer: LayerId,
    frame: u32,
    art: ArtLayerKind,
    swatch: SwatchId,
    brush: BrushSettings,
    points: Vec<StrokePoint>,
    live: Live,
    /// The swatch's colour as the shot shows it, which a stroke on free colour is painted in.
    ink: [u8; 4],
    /// The colour of its own that the stroke is painted in on free colour, if it has one.
    free: Option<[u8; 4]>,
    /// For a stroke of the mixer brush: its settings, and what the brush carried at its start.
    mixer: Option<(iskra_model::MixerSettings, iskra_model::MixerState)>,
    /// For a stroke on vector art: the vector brush it is drawn with.
    vector: Option<iskra_drawing::VectorBrush>,
    /// The guide the stroke is held to, if one is in hand.
    snap: Option<iskra_model::Snap>,
    /// For a shape: which, its two points so far in the drawing's pixels, how it is drawn
    /// between them, and the art layer as it was, to draw the shape on anew as it is dragged.
    shape: Option<(Drawn, [Point; 2], iskra_model::Form, Art)>,
    /// It is drawn with the right button, and erases.
    rubbing: bool,
    /// Laid over what is drawn, behind it, or on it alone.
    mode: iskra_drawing::PaintMode,
    /// On vector art, merged with the shapes of its swatch it overlaps.
    flatten: bool,
    /// On vector art, left as a surface.
    surface: bool,
    /// On vector art, the scatter brush's copies sprayed along it, as these say.
    scatter: Option<iskra_drawing::Scatter>,
}

impl Viewport {
    /// The art layer of `layer` on `frame` that a stroke is being drawn on, as the stroke has
    /// it so far, or as the stroke that was just finished left it.
    pub(super) fn live_art(&self, layer: LayerId, frame: u32) -> Option<(ArtLayerKind, Art)> {
        let drawn = self.stroke.as_ref().filter(|stroke| stroke.layer == layer && stroke.frame == frame).map(|stroke| (stroke.art, stroke.live.art()));
        let filled = || self.fill_live.as_ref().filter(|live| live.layer == layer && live.frame == frame).map(|live| (live.kind, live.art.clone()));
        // A point of vector art being dragged in the point editor.
        let pointed = || self.points.live(layer, frame).map(|(kind, art)| (kind, Art::Indexed(art.raster().clone())));
        let landed = || self.landed.as_ref().filter(|(of, on, ..)| *of == layer && *on == frame).map(|(_, _, kind, art)| (*kind, art.clone()));
        drawn.or_else(filled).or_else(pointed).or_else(landed)
    }

    /// The Shape tool's polyline: each click is a corner, and the line so far is seen with
    /// the stretch to the pointer. A double click or Enter finishes it where it is; a click on
    /// its first corner finishes it closed; Backspace or Delete takes its last corner back;
    /// Escape gives it up.
    pub(super) fn polyline_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        held: &iskra_drawing::InHand,
        panning: bool,
    ) -> Option<(&'static str, Value)> {
        let in_hand = &held.raster.brush;
        let Some((layer, place, to_pixels)) = current.and_then(|(layer, place)| Some((layer, place, place.to_pixels?))) else {
            self.polyline = None;
            return None;
        };
        // One begun on another drawing or art layer, or given up, is no more.
        let elsewhere = self.polyline.as_ref().is_some_and(|line| line.layer != layer.id || line.frame != tools.frame || line.art != tools.art);
        if elsewhere || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.polyline = None;
        }
        let center = response.rect.center();
        // A place on the screen in the drawing's pixels, taken back through what bends the layer.
        let (view, bend) = (self.view, self.bend.clone());
        let in_pixels = |pos: Pos2| {
            let [x, y] = view.to_scene(center, pos);
            let at = to_pixels.apply(Point::new(x, y));
            bend.as_ref().map_or(at, |warp| warp.undo(at))
        };
        let pressed = (!panning && response.drag_started_by(PointerButton::Primary)).then(|| response.interact_pointer_pos()).flatten();
        let mut finished = response.double_clicked() && self.polyline.is_some();
        if let Some(line) = self.polyline.as_mut() {
            finished |= ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            // The last corner taken back; with none left the polyline is given up.
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace) | i.consume_key(egui::Modifiers::NONE, Key::Delete)) {
                line.corners.pop();
                if line.corners.is_empty() {
                    self.polyline = None;
                }
            }
        }
        let mut closed = tools.form.closed;
        if let Some(pos) = pressed {
            let at = in_pixels(pos);
            if self.polyline.is_none() {
                // As a stroke begins: the brush as wide on screen as its outline, and the art as it is.
                let finer = (1.0 / place.scale()) as f32;
                let mut brush = BrushSettings { size: in_hand.size * finer, erase: false, ..in_hand.clone() };
                brush.dual_brush.size *= finer;
                brush.seed = ui.input(|i| i.time).to_bits();
                // On vector art, the vector brush in hand, seen as pixels until it is let go.
                let vector =
                    draws_vector(layer, tools).then(|| iskra_drawing::VectorBrush { size: held.vector.brush.size * finer, ..held.vector.brush.clone() });
                if let Some(vector) = &vector {
                    brush = seen_as_pixels(vector);
                }
                let before = match layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content) {
                    Some(ArtContent::Indexed(surface)) => Art::Indexed(surface.clone()),
                    Some(ArtContent::Rgba(_)) if layer.is_picture(tools.art) => return None,
                    Some(ArtContent::Rgba(surface)) => Art::Rgba(surface.clone()),
                    Some(ArtContent::Vector(art)) => Art::Indexed(art.raster().clone()),
                    None if layer.vector.contains(&tools.art) => Art::Indexed(IndexedSurface::new()),
                    None if layer.free_colour.contains(&tools.art) => Art::Rgba(iskra_drawing::free_colour()),
                    None => Art::Indexed(IndexedSurface::new()),
                };
                let free = tools.free.filter(|_| matches!(before, Art::Rgba(_)));
                let (layer, frame, art, swatch, ink) = (layer.id, tools.frame, tools.art, tools.swatch, self.ink);
                self.polyline = Some(Polyline { layer, frame, art, swatch, brush, before, corners: Vec::new(), ink, free, vector });
            }
            let line = self.polyline.as_mut()?;
            // A click on the first corner closes it; one where the last is adds nothing.
            let first = line.corners.first().map(|first| place.to_scene.apply(self.bend.as_ref().map_or(*first, |warp| warp.apply(*first))));
            let on_first = first.is_some_and(|first| (self.view.to_screen(center, [first.x, first.y]) - pos).length() <= HANDLE_REACH);
            if line.corners.len() >= 3 && on_first {
                (finished, closed) = (true, true);
            } else if line.corners.last().is_none_or(|last| (last.x - at.x).hypot(last.y - at.y) >= 1.0) {
                line.corners.push(at);
            }
        }
        let form = iskra_model::Form { closed, ..tools.form };
        let line = self.polyline.as_ref()?;
        if finished {
            let line = self.polyline.take()?;
            if line.corners.len() < 2 {
                return None;
            }
            self.landed = Some((line.layer, line.frame, line.art, Self::polyline_art(&line, &line.corners, form, &self.protect)));
            let corners: Vec<[f64; 2]> = line.corners.iter().map(|at| [at.x, at.y]).collect();
            let brush = serde_json::to_value(&line.brush).ok()?;
            let mut params = json!({ "layer": line.layer.0, "frame": line.frame, "artLayer": line.art, "swatch": line.swatch.0, "shape": Drawn::Polyline });
            if let (Some(params), Ok(Value::Object(form))) = (params.as_object_mut(), serde_json::to_value(form)) {
                params.extend(form);
            }
            (params["points"], params["color"], params["brush"], params["protect"]) = (json!(corners), json!(line.free), brush, json!(self.protect));
            if let Some(vector) = &line.vector {
                params["vectorBrush"] = serde_json::to_value(vector).ok()?;
            }
            return Some(("drawing.shape", params));
        }
        // The line so far, and on to where the pointer is.
        let mut shown = line.corners.clone();
        shown.extend(response.hover_pos().map(in_pixels));
        self.landed = Some((line.layer, line.frame, line.art, Self::polyline_art(line, &shown, form, &self.protect)));
        None
    }

    /// Whether a polyline is being clicked out: Enter, Backspace and Delete are its own then.
    pub fn polyline_open(&self) -> bool {
        self.polyline.is_some()
    }

    /// The art layer a polyline is clicked out on, with the polyline through `corners` on it.
    fn polyline_art(line: &Polyline, corners: &[Point], form: iskra_model::Form, protected: &[SwatchId]) -> Art {
        let drawn = Drawn::Polyline.stroke_through(&line.brush, corners, form);
        let inside = Drawn::Polyline.inside_through(corners, form);
        let under = inside.map(|(rect, coverage)| line.before.painted(rect, &coverage, line.swatch, line.ink, protected));
        let mut live = Live::start(under.as_ref().unwrap_or(&line.before), &drawn.brush, line.swatch, line.ink, protected);
        // With no line, the inside alone.
        if Drawn::Polyline.lined(form) {
            live.push(&drawn.points);
        }
        live.art()
    }

    /// Start, extend or finish the stroke under the pen.
    pub(super) fn draw_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        held: &iskra_drawing::InHand,
        pen: Option<PenSample>,
        panning: bool,
    ) -> Option<(&'static str, Value)> {
        // The right button, which a pen's side button is too, held with the brush erases with
        // the brush as it is.
        let (primary, secondary) = ui.input(|i| (i.pointer.primary_down(), i.pointer.secondary_down()));
        let rubbing = secondary && !primary && tools.tool == Tool::Brush;
        let down = !panning && response.is_pointer_button_down_on() && (primary || rubbing || self.stroke.as_ref().is_some_and(|s| s.rubbing && secondary));
        // A point of the drawing as it is seen, bent, is taken back to where it was drawn.
        let bend = self.bend.clone();
        let drawn = |at: Point| bend.as_ref().map_or(at, |warp| warp.undo(at));
        let Some((layer, place, to_pixels)) = current.and_then(|(layer, place)| Some((layer, place, place.to_pixels?))) else {
            self.stroke = None;
            return None;
        };
        if down && self.stroke.is_none() {
            // The eraser end of the pen erases whatever tool is chosen.
            let erase = tools.tool == Tool::Eraser || pen.is_some_and(|p| p.eraser) || rubbing;
            // The brush is as wide on screen as its outline, whatever the pegs do to the drawing.
            // Its size is in scene units (shot pixels); the drawing's pixels can be finer.
            let finer = (1.0 / place.scale()) as f32;
            let in_hand = &held.raster.brush;
            let mut brush = BrushSettings { size: in_hand.size * finer, erase, ..in_hand.clone() };
            brush.dual_brush.size *= finer;
            // What chance does to a brush differs from stroke to stroke, and is the same when
            // the engine paints the stroke again.
            brush.seed = ui.input(|i| i.time).to_bits();
            let content = layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content);
            // Vector art is drawn with vector strokes and erased by cutting them (plan §4.16);
            // a shape on it is vector strokes too, seen as pixels while it is drawn.
            let on_vector = draws_vector(layer, tools);
            // The vector brush's size is in scene units, as the raster brush's is, and how far
            // its line may stray is in pixels of the screen.
            let vector = on_vector.then(|| {
                let in_hand = &held.vector.brush;
                let mut brush =
                    iskra_drawing::VectorBrush { size: in_hand.size * finer, simplify: in_hand.simplify * finer / self.view.zoom, ..in_hand.clone() };
                // The second tip's size is in scene units too, and its chance its own a stroke.
                (brush.dual_brush.size, brush.seed) = (in_hand.dual_brush.size * finer, ui.input(|i| i.time).to_bits());
                brush
            });
            let art = match content {
                Some(ArtContent::Indexed(surface)) => Art::Indexed(surface.clone()),
                Some(ArtContent::Vector(art)) => Art::Indexed(art.raster().clone()),
                None if on_vector => Art::Indexed(IndexedSurface::new()),
                // A picture that was placed is not painted on: it is read again from its file.
                Some(ArtContent::Rgba(_)) if layer.is_picture(tools.art) => return None,
                Some(ArtContent::Rgba(surface)) => Art::Rgba(surface.clone()),
                // A drawing the stroke will make is as the layer's drawings are.
                None if layer.free_colour.contains(&tools.art) => Art::Rgba(iskra_drawing::free_colour()),
                None => Art::Indexed(IndexedSurface::new()),
            };
            let ink = self.ink;
            // The mixer brush, on free colour: cleaned and loaded as its settings say. Cleaning
            // empties the brush, so it comes first.
            let mixer = match &art {
                Art::Rgba(_) if tools.mixing.on && tools.tool == Tool::Brush && !erase => {
                    let mut carried = self.carries.clone();
                    if tools.mixing.clean {
                        carried.clean();
                    }
                    if tools.mixing.reload {
                        carried.load(ink.map(|channel| f32::from(channel) / 255.0));
                    }
                    Some((tools.mixing.settings(), carried))
                }
                _ => None,
            };
            crate::timings::stroke_began();
            // The Brush draws behind or repaints, as its bar says; the shapes and erasing don't.
            let mode = if tools.tool == Tool::Brush && !erase { tools.paint_mode } else { iskra_drawing::PaintMode::Over };
            // The scatter brush, on vector art: its copies as large and as far apart on screen as
            // the bar says, and its chance its own a stroke.
            let scattering = on_vector && !erase && tools.tool == Tool::Brush && tools.scatter;
            let scatter = scattering.then(|| {
                let (with, finer) = (tools.scatter_with, f64::from(finer));
                let seed = ui.input(|i| i.time).to_bits();
                iskra_drawing::Scatter { min_size: with.min_size * finer, max_size: with.max_size * finer, spacing: with.spacing * finer, seed, ..with }
            });
            let live = match (&art, &mixer, &vector) {
                // The vector eraser is seen as pixels erased, until the engine cuts the shapes.
                (Art::Indexed(surface), _, Some(vector)) if erase => {
                    let eraser =
                        BrushSettings { size: vector.size, hardness: 1.0, pressure_size: vector.pressure_size, erase: true, ..BrushSettings::default() };
                    Live::start(&Art::Indexed(surface.clone()), &eraser, tools.swatch, ink, &self.protect)
                }
                // The scatter brush's copies, laid on the shapes there.
                (Art::Indexed(surface), _, Some(_)) if scattering => {
                    let base = match content {
                        Some(ArtContent::Vector(art)) => art.shapes().to_vec(),
                        _ => Vec::new(),
                    };
                    let source = match tools.scatter_with.preset {
                        iskra_drawing::ScatterPreset::Clipboard => self.scatter_clipboard.clone(),
                        preset => preset.shapes(tools.swatch),
                    };
                    let scatter = scatter.unwrap_or_default();
                    Live::Scatter(LiveScatter { base, layer: surface.clone(), source, scatter, path: Vec::new(), copies: 0 })
                }
                (Art::Indexed(surface), _, Some(vector)) => {
                    let live = iskra_drawing::LiveVector::new(surface, vector, tools.swatch).protecting(self.protect.clone()).in_mode(mode);
                    Live::Vector(live)
                }
                (Art::Rgba(surface), Some((settings, carried)), _) => Live::mixing(surface, &brush, settings.clone(), carried.clone()),
                _ => Live::start_as(&art, &brush, tools.swatch, ink, &self.protect, mode),
            };
            // A shape starts where the pen came down.
            let shape = response.interact_pointer_pos().filter(|_| tools.tool == Tool::Shape && !erase).map(|pos| {
                let [x, y] = self.view.to_scene(response.rect.center(), pos);
                let at = self.drawn(to_pixels.apply(Point::new(x, y)));
                // The corners are as round on screen as the bar says, as the brush is as wide.
                let finer = f64::from(finer);
                (tools.shape, [at, at], iskra_model::Form { round: tools.form.round * finer, spacing: tools.form.spacing * finer, ..tools.form }, art)
            });
            // With a guide in hand, a stroke by hand goes along a line of it from where it began;
            // its heading is taken once the pen has gone a few points on the screen.
            let began = response.interact_pointer_pos().map(|pos| self.view.to_scene(response.rect.center(), pos));
            let snap = self
                .held_guide
                .clone()
                .zip(began)
                // Of the shapes, a line is held to it: it is a stroke along one line too.
                .filter(|_| shape.as_ref().is_none_or(|(shape, ..)| *shape == Drawn::Line))
                .map(|(guide, from)| iskra_model::Snap::new(guide, from, 4.0 / f64::from(self.view.zoom)));
            let (layer, frame) = (layer.id, tools.frame);
            // A colour of its own is for free colour alone.
            let free = tools.free.filter(|_| matches!(live, Live::Rgba(_)));
            let art = tools.art;
            self.stroke = Some(ActiveStroke {
                layer,
                frame,
                art,
                swatch: tools.swatch,
                brush,
                points: Vec::new(),
                live,
                ink,
                free,
                mixer,
                vector,
                snap,
                shape,
                rubbing,
                mode,
                flatten: tools.auto_flatten && tools.tool == Tool::Brush,
                surface: tools.surface && tools.tool == Tool::Brush,
                scatter,
            });
        }
        let stroke = self.stroke.as_mut()?;
        if let (true, Some((shape, [from, to], form, before))) = (down, &mut stroke.shape) {
            // The shape so far, drawn anew from where it began to where the pen is.
            if let Some(pos) = response.interact_pointer_pos() {
                let seen = self.view.to_scene(response.rect.center(), pos);
                // Held to a guide, a line ends on the guide's line through its start, once
                // the pen has gone far enough to say which.
                let held = match &mut stroke.snap {
                    Some(snap) => snap.at(seen),
                    None => Some(seen),
                };
                if let Some([x, y]) = held {
                    *to = drawn(to_pixels.apply(Point::new(x, y)));
                }
                form.even = ui.input(|i| i.modifiers.shift) && stroke.snap.is_none();
            }
            // On vector art, seen drawn with a solid brush as wide as the vector brush.
            let seen = stroke.vector.as_ref().map_or_else(|| stroke.brush.clone(), seen_as_pixels);
            let drawn = shape.stroke(&seen, *from, *to, *form);
            // A filled shape's inside is painted first, and its line over that, unless it has none.
            let under = shape.inside(*from, *to, *form).map(|(rect, coverage)| before.painted(rect, &coverage, stroke.swatch, stroke.ink, &self.protect));
            stroke.live = Live::start(under.as_ref().unwrap_or(before), &drawn.brush, stroke.swatch, stroke.ink, &self.protect);
            if shape.lined(*form) {
                stroke.live.push(&drawn.points);
            }
            return None;
        }
        if down {
            // Every pointer position of this frame, not only the last, so fast strokes stay smooth.
            let center = response.rect.center();
            let mut positions: Vec<Pos2> =
                ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(pos) = e { Some(*pos) } else { None }).collect());
            if stroke.points.is_empty() && positions.is_empty() {
                positions.extend(response.interact_pointer_pos());
            }
            let time = ui.input(|i| i.time) * 1000.0;
            let view = self.view;
            let snap = &mut stroke.snap;
            let new: Vec<StrokePoint> = positions
                .into_iter()
                .filter_map(|pos| {
                    let seen = view.to_scene(center, pos);
                    // Held to a guide, the point is on the stroke's line, once it has one.
                    let [x, y] = match snap {
                        Some(snap) => snap.at(seen)?,
                        None => seen,
                    };
                    let at = drawn(to_pixels.apply(Point::new(x, y)));
                    let point = StrokePoint { x: at.x, y: at.y, time, ..Default::default() };
                    Some(match pen {
                        Some(p) => StrokePoint { pressure: p.pressure, tilt_x: p.tilt_x, tilt_y: p.tilt_y, rotation: p.rotation, ..point },
                        None => point,
                    })
                })
                .collect();
            if !new.is_empty() {
                stroke.live.push(&new);
                stroke.points.extend(new);
            }
            return None;
        }
        // The pen lifted: hand the stroke to the engine.
        let stroke = self.stroke.take()?;
        self.landed = Some((stroke.layer, stroke.frame, stroke.art, stroke.live.art()));
        let (layer, frame, swatch) = (stroke.layer.0, stroke.frame, stroke.swatch.0);
        if let Some((shape, [from, to], form, _)) = stroke.shape {
            // A press that went nowhere is no shape.
            if (to.x - from.x).hypot(to.y - from.y) < 1.0 {
                return None;
            }
            let (from, to, brush) = ([from.x, from.y], [to.x, to.y], serde_json::to_value(&stroke.brush).ok()?);
            let mut params = json!({ "layer": layer, "frame": frame, "artLayer": stroke.art, "swatch": swatch, "shape": shape, "from": from, "to": to });
            params["color"] = json!(stroke.free);
            if let (Some(params), Ok(Value::Object(form))) = (params.as_object_mut(), serde_json::to_value(form)) {
                params.extend(form);
            }
            (params["brush"], params["protect"]) = (brush, json!(self.protect));
            if let Some(vector) = &stroke.vector {
                params["vectorBrush"] = serde_json::to_value(vector).ok()?;
            }
            return Some(("drawing.shape", params));
        }
        if stroke.points.is_empty() {
            return None;
        }
        if let Some(scatter) = stroke.scatter {
            let points: Vec<[f64; 2]> = stroke.points.iter().map(|p| [p.x, p.y]).collect();
            let params = json!({ "layer": layer, "frame": frame, "artLayer": stroke.art, "swatch": swatch, "points": points, "scatter": scatter, "protect": self.protect });
            return Some(("drawing.scatter", params));
        }
        if let Some(brush) = stroke.vector {
            if stroke.brush.erase {
                let params =
                    json!({ "layer": layer, "frame": frame, "artLayer": stroke.art, "brush": brush, "points": stroke.points, "protect": self.protect });
                return Some(("drawing.vectorErase", params));
            }
            let params = json!({
                "layer": layer, "frame": frame, "artLayer": stroke.art, "swatch": swatch, "brush": brush, "points": stroke.points, "protect": self.protect,
                "mode": stroke.mode, "flatten": stroke.flatten, "surface": stroke.surface,
            });
            return Some(("drawing.vectorStroke", params));
        }
        let data = serde_json::to_value(Stroke { brush: stroke.brush, points: stroke.points }).ok()?;
        if let Some((settings, carried)) = stroke.mixer {
            let params = json!({ "layer": layer, "frame": frame, "artLayer": stroke.art, "stroke": data, "mixer": settings, "state": carried });
            return Some(("drawing.mix", params));
        }
        self.output.painted = stroke.live.finish(stroke.layer, frame, stroke.art, &self.protect, stroke.mode, stroke.swatch);
        // Shown as it is finished, its end where the pen lifted too.
        if let (Some(painted), Some(landed)) = (&self.output.painted, &mut self.landed) {
            match &painted.after {
                ArtContent::Indexed(surface) => landed.3 = Art::Indexed(surface.clone()),
                ArtContent::Rgba(surface) => landed.3 = Art::Rgba(surface.clone()),
                ArtContent::Vector(_) => {}
            }
        }
        let mut params = json!({ "layer": layer, "frame": frame, "artLayer": stroke.art, "swatch": swatch, "stroke": data, "protect": self.protect });
        (params["color"], params["mode"]) = (json!(stroke.free), json!(stroke.mode));
        Some(("drawing.stroke", params))
    }
}

/// The pixel brush a vector shape is seen drawn with while it is drawn: as wide as the vector
/// brush, solid. The engine makes the vector strokes when it is let go.
fn seen_as_pixels(vector: &iskra_drawing::VectorBrush) -> BrushSettings {
    BrushSettings { size: vector.size, hardness: 1.0, pressure_size: false, ..BrushSettings::default() }
}

pub(crate) fn draws_vector(layer: &Layer, tools: &Tools) -> bool {
    let content = layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content);
    content.map_or(layer.vector.contains(&tools.art), ArtContent::is_vector)
}
