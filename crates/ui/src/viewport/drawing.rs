//! Drawing with the brush, the eraser and the shapes: what the pen does, from the press to the
//! lift, for whichever is drawn with it. A stroke on a bitmap layer is in `bitmap.rs`, one on a
//! vector layer in `vector.rs`, and the shapes, which go on both, in `shape.rs`.

mod bitmap;
mod shape;
mod vector;

use egui::{PointerButton, Pos2};
use iskra_drawing::{IndexedSurface, PenPath, Point, StrokePoint, Surface};
use iskra_model::{ArtContent, ArtLayerKind, Layer, LayerId, SwatchId};
use serde_json::Value;

use self::bitmap::BitmapStroke;
pub(super) use self::shape::Polyline;
use self::shape::{Ink, ShapeDrag};
use self::vector::VectorLine;
use super::{Pixels, Placement, Tool, Tools, Viewport};
use crate::stylus::PenSample;

/// A command of the engine, with its parameters.
type Asked = (&'static str, Value);

/// The art layer something is drawn on, as it was or as it is so far: the pixels vector art is
/// drawn as, or a bitmap layer's.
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

    /// The art layer in hand of `layer` on the frame, as it is to be drawn on. None where it
    /// can't be: a picture that was placed is read again from its file, and swatch-linked bitmap
    /// is an old project's, which could not be made plain colour.
    fn on(layer: &Layer, tools: &Tools) -> Option<Art> {
        match layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content) {
            Some(ArtContent::Vector(art)) => Some(Art::Indexed(art.raster().clone())),
            Some(ArtContent::Rgba(surface)) => (!layer.is_picture(tools.art)).then(|| Art::Rgba(surface.clone())),
            Some(ArtContent::Indexed(_)) => None,
            // A drawing the stroke will make is as the layer's drawings are.
            None if layer.vector.contains(&tools.art) => Some(Art::Indexed(IndexedSurface::new())),
            None => Some(Art::Rgba(iskra_drawing::free_colour())),
        }
    }
}

/// Where something is drawn, and the swatch in hand.
#[derive(Clone, Copy)]
struct Place {
    layer: LayerId,
    frame: u32,
    art: ArtLayerKind,
    swatch: SwatchId,
}

impl Place {
    fn of(layer: &Layer, tools: &Tools) -> Self {
        Self { layer: layer.id, frame: tools.frame, art: tools.art, swatch: tools.swatch }
    }
}

/// What the pen draws.
enum Kind {
    Bitmap(Box<BitmapStroke>),
    Vector(Box<VectorLine>),
    Shape(Box<ShapeDrag>),
}

impl Kind {
    /// Draw a stroke on to `points`.
    fn push(&mut self, points: &[StrokePoint]) {
        let _timer = crate::timings::timer("viewport: stroke painted so far");
        match self {
            Kind::Bitmap(stroke) => stroke.push(points),
            Kind::Vector(line) => line.push(points),
            Kind::Shape(_) => {}
        }
    }

    /// Whether the line is still catching up with a pen that rests, or paint builds up under it.
    fn lagging(&self) -> bool {
        match self {
            Kind::Bitmap(stroke) => stroke.lagging(),
            Kind::Vector(line) => line.lagging(),
            Kind::Shape(_) => false,
        }
    }

    /// Whether how it is drawn depends on the time the pen takes: its line is smoothed, or its
    /// paint builds up.
    fn smooths(&self) -> bool {
        match self {
            Kind::Bitmap(stroke) => stroke.smooths(),
            Kind::Vector(line) => line.smooths(),
            Kind::Shape(_) => false,
        }
    }

    /// The art layer with it so far.
    fn art(&self) -> Art {
        match self {
            Kind::Bitmap(stroke) => Art::Rgba(stroke.layer().clone()),
            Kind::Vector(line) => Art::Indexed(line.layer().clone()),
            Kind::Shape(shape) => shape.art.clone(),
        }
    }
}

/// A stroke or a shape being drawn. The engine gets it as one command when the pen lifts.
pub(super) struct ActiveStroke {
    at: Place,
    points: Vec<StrokePoint>,
    /// Until when the pen rested at the last of them, with the line where it was to be.
    rested: Option<f64>,
    /// The curve through what the pen said, that `points` are on.
    path: PenPath,
    /// The guide it is held to, if one is in hand.
    snap: Option<iskra_model::Snap>,
    /// It is drawn with the right button, and erases.
    rubbing: bool,
    kind: Kind,
}

impl Viewport {
    /// The art layer of `layer` on `frame` that a stroke is being drawn on, as the stroke has
    /// it so far, or as the stroke that was just finished left it.
    pub(super) fn live_art(&self, layer: LayerId, frame: u32) -> Option<(ArtLayerKind, Art)> {
        let drawn = self.stroke.as_ref().filter(|stroke| (stroke.at.layer, stroke.at.frame) == (layer, frame)).map(|stroke| (stroke.at.art, stroke.kind.art()));
        let filled = || self.fill_live.as_ref().filter(|live| live.layer == layer && live.frame == frame).map(|live| (live.kind, live.art.clone()));
        // A point of vector art being dragged in the point editor.
        let pointed = || self.points.live(layer, frame).map(|(kind, art)| (kind, Art::Indexed(art.raster().clone())));
        let landed = || self.landed.as_ref().filter(|(of, on, ..)| *of == layer && *on == frame).map(|(_, _, kind, art)| (*kind, art.clone()));
        drawn.or_else(filled).or_else(pointed).or_else(landed)
    }

    /// Start, extend or finish the stroke under the pen.
    pub(super) fn draw_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        in_hands: &iskra_drawing::InHand,
        pen: Option<PenSample>,
        panning: bool,
    ) -> Option<Asked> {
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
        // Where the pen was in this frame while it was down: from the press on, and up to the
        // lift. One may come down and lift within a frame.
        let tapped = !panning && !primary && !secondary && self.stroke.is_none() && came_down(ui, response);
        let button = if rubbing || self.stroke.as_ref().is_some_and(|s| s.rubbing) { PointerButton::Secondary } else { PointerButton::Primary };
        let mut held = if down || tapped || self.stroke.is_some() {
            ui.input(|i| held_moves(&i.events, &self.input.pen_moves, pen, button, self.stroke.is_some(), down))
        } else {
            Vec::new()
        };
        if (down || tapped) && self.stroke.is_none() {
            // The eraser end of the pen erases whatever tool is chosen.
            let erase = tools.tool == Tool::Eraser || pen.is_some_and(|p| p.eraser) || rubbing;
            let begun = self.begin(ui, response, layer, place, tools, in_hands, erase, rubbing)?;
            crate::timings::stroke_began();
            self.stroke = Some(begun);
        }
        let stroke = self.stroke.as_mut()?;
        if let Kind::Shape(shape) = &mut stroke.kind {
            if down || !held.is_empty() {
                // The shape so far, drawn anew from where it began to where the pen is.
                let seen = held.last().map(|(pos, _)| *pos).or(response.interact_pointer_pos()).map(|pos| self.view.to_scene(response.rect.center(), pos));
                // Held to a guide, a line ends on the guide's line through its start, once the
                // pen has gone far enough to say which.
                let to = seen.and_then(|seen| stroke.snap.as_mut().map_or(Some(seen), |snap| snap.at(seen)));
                let even = ui.input(|i| i.modifiers.shift) && stroke.snap.is_none();
                shape.drag(to.map(|[x, y]| drawn(to_pixels.apply(Point::new(x, y)))), even, stroke.at.swatch, &self.protect);
            }
        } else {
            // Every pointer position of this frame, not only the last, so fast strokes stay smooth.
            let center = response.rect.center();
            if down && stroke.points.is_empty() && held.is_empty() {
                held.extend(response.interact_pointer_pos().map(|pos| (pos, pen)));
            }
            // The events do not say when they came: evenly over the time since the last point,
            // which is the frame's.
            let (now, moves) = (ui.input(|i| i.time) * 1000.0, held.len() as f64);
            // A pen that rests says nothing, but the line goes on catching up with it as time
            // passes; once it has, or where it is not to, the rest is told when the pen goes on,
            // as the way from there is smoothed over its own time alone.
            let mut rest = None;
            if let (true, Some(last)) = (stroke.kind.smooths(), stroke.points.last().copied()) {
                if !held.is_empty() {
                    rest = stroke.rested.take().map(|time| StrokePoint { time, ..last });
                } else if down {
                    ui.ctx().request_repaint();
                    match stroke.kind.lagging() {
                        true => rest = Some(StrokePoint { time: now, ..last }),
                        false => stroke.rested = Some(now),
                    }
                }
            }
            if let Some(rest) = rest {
                stroke.kind.push(&[rest]);
                stroke.points.push(rest);
            }
            let from = stroke.points.last().map_or_else(|| now - f64::from(ui.input(|i| i.predicted_dt)) * 1000.0, |last| last.time);
            let view = self.view;
            let snap = &mut stroke.snap;
            let said: Vec<StrokePoint> = held
                .into_iter()
                .enumerate()
                .filter_map(|(at, (pos, pen))| {
                    let seen = view.to_scene(center, pos);
                    // Held to a guide, the point is on the stroke's line, once it has one.
                    let [x, y] = match snap {
                        Some(snap) => snap.at(seen)?,
                        None => seen,
                    };
                    let (at, time) = (drawn(to_pixels.apply(Point::new(x, y))), from + (now - from) * (at + 1) as f64 / moves);
                    let point = StrokePoint { x: at.x, y: at.y, time, ..Default::default() };
                    Some(match pen {
                        Some(p) => StrokePoint { pressure: p.pressure, tilt_x: p.tilt_x, tilt_y: p.tilt_y, rotation: p.rotation, ..point },
                        None => point,
                    })
                })
                .collect();
            let new = stroke.path.push(&said);
            if !new.is_empty() {
                stroke.kind.push(&new);
                stroke.points.extend(new);
            }
        }
        if down {
            return None;
        }
        // The pen lifted: hand the stroke to the engine.
        let stroke = self.stroke.take()?;
        let ActiveStroke { at, points, kind, .. } = stroke;
        self.landed = Some((at.layer, at.frame, at.art, kind.art()));
        match kind {
            Kind::Shape(shape) => shape.finish(at, &self.protect),
            _ if points.is_empty() => None,
            Kind::Vector(line) => Some(line.finish(at, &points, &self.protect)),
            Kind::Bitmap(stroke) => {
                let (command, painted) = stroke.finish(at, points)?;
                // Shown as it is finished, its end where the pen lifted too.
                if let (Some(ArtContent::Rgba(after)), Some(landed)) = (painted.as_ref().map(|painted| &painted.after), &mut self.landed) {
                    landed.3 = Art::Rgba(after.clone());
                }
                self.output.painted = painted;
                Some(command)
            }
        }
    }

    /// A stroke begun on `layer` with the tool in hand, or none where it can't be drawn on.
    #[allow(clippy::too_many_arguments)]
    fn begin(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        layer: &Layer,
        place: Placement,
        tools: &Tools,
        in_hands: &iskra_drawing::InHand,
        erase: bool,
        rubbing: bool,
    ) -> Option<ActiveStroke> {
        let before = Art::on(layer, tools)?;
        // The drawing's pixels can be finer than the scene's units, which sizes are in.
        let (finer, seed) = ((1.0 / place.scale()) as f32, ui.input(|i| i.time).to_bits());
        let began = response.interact_pointer_pos().map(|pos| self.view.to_scene(response.rect.center(), pos));
        // The Brush draws behind or repaints, as its bar says; the shapes and erasing don't.
        let brushing = tools.tool == Tool::Brush && !erase;
        let mode = if brushing { tools.paint_mode } else { iskra_drawing::PaintMode::Over };
        let kind = match (&before, began.filter(|_| tools.tool == Tool::Shape && !erase)) {
            // A shape starts where the pen came down; its corners are as round on screen as the
            // bar says, as the brush is as wide.
            (_, Some([x, y])) => {
                let from = self.drawn(place.to_pixels?.apply(Point::new(x, y)));
                let form = iskra_model::Form { round: tools.form.round * f64::from(finer), spacing: tools.form.spacing * f64::from(finer), ..tools.form };
                let ink = Ink::of(layer, tools, in_hands, finer, self.view.zoom, seed, self.ink);
                Kind::Shape(Box::new(ShapeDrag::new(tools.shape, from, form, ink, before)))
            }
            (Art::Indexed(_), None) => {
                let brush = vector::sized(&in_hands.vector.brush, finer, self.view.zoom, seed);
                let art = match layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content) {
                    Some(ArtContent::Vector(art)) => art.clone(),
                    _ => Default::default(),
                };
                Kind::Vector(Box::new(if erase {
                    VectorLine::erasing(&art, brush, &self.protect)
                } else if brushing && tools.scatter {
                    // Its copies as large and as far apart on screen as the bar says.
                    let (with, finer) = (tools.scatter_with, f64::from(finer));
                    let source = match with.preset {
                        iskra_drawing::ScatterPreset::Clipboard => self.scatter_clipboard.clone(),
                        preset => preset.shapes(tools.swatch),
                    };
                    let sizes = (with.min_size * finer, with.max_size * finer, with.spacing * finer);
                    VectorLine::scattering(&art, brush, source, iskra_drawing::Scatter { min_size: sizes.0, max_size: sizes.1, spacing: sizes.2, seed, ..with })
                } else {
                    let mut line = VectorLine::line(&art, brush, tools.swatch, &self.protect, mode);
                    (line.flatten, line.surface) = (tools.auto_flatten && brushing, tools.surface && brushing);
                    line
                }))
            }
            (Art::Rgba(surface), None) => {
                let brush = bitmap::sized(&in_hands.raster.brush, finer, seed, erase);
                Kind::Bitmap(Box::new(if tools.mixing.on && brushing {
                    // The mixer brush, cleaned and loaded as its settings say. Cleaning empties
                    // the brush, so it comes first.
                    let mut carried = self.carries.clone();
                    if tools.mixing.clean {
                        carried.clean();
                    }
                    if tools.mixing.reload {
                        carried.load(self.ink.map(|channel| f32::from(channel) / 255.0));
                    }
                    BitmapStroke::mixing(surface, brush, tools.mixing.settings(), carried)
                } else {
                    BitmapStroke::painting(surface, brush, self.ink, tools.free, mode)
                }))
            }
        };
        // With a guide in hand, a stroke by hand goes along a line of it from where it began;
        // its heading is taken once the pen has gone a few points on the screen. Of the shapes,
        // a line is held to it: it is a stroke along one line too.
        let held = !matches!(&kind, Kind::Shape(shape) if !shape.is_line());
        let snap =
            self.held_guide.clone().zip(began).filter(|_| held).map(|(guide, from)| iskra_model::Snap::new(guide, from, 4.0 / f64::from(self.view.zoom)));
        Some(ActiveStroke { at: Place::of(layer, tools), points: Vec::new(), rested: None, path: PenPath::default(), snap, rubbing, kind })
    }
}

/// Whether the pen came down on the viewport within this frame; with its button up now, it
/// lifted within it too.
fn came_down(ui: &egui::Ui, response: &egui::Response) -> bool {
    let on = |event: &egui::Event| matches!(event, egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if response.rect.contains(*pos));
    response.contains_pointer() && ui.input(|i| i.events.iter().any(on))
}

/// Where the pen was in a frame while its `button` was down, with what it said there: `pens`
/// has the pen at each move, and `now` as it is. What it did before the press and after the
/// lift is no part of the stroke. `drawing` says that a stroke was being drawn already, and
/// `down` that the button is down now: with no press among the events it was all along.
fn held_moves(
    events: &[egui::Event],
    pens: &[Option<PenSample>],
    now: Option<PenSample>,
    button: PointerButton,
    drawing: bool,
    down: bool,
) -> Vec<(Pos2, Option<PenSample>)> {
    let turns = |event: &egui::Event, on: bool| matches!(event, egui::Event::PointerButton { button: of, pressed, .. } if *of == button && *pressed == on);
    let pressed = events.iter().any(|event| turns(event, true));
    let lifted = events.iter().any(|event| turns(event, false));
    let mut held = if drawing { down || lifted } else { down && !pressed };
    let (mut moves, mut at) = (Vec::new(), 0);
    for event in events {
        match event {
            egui::Event::PointerMoved(pos) => {
                at += 1;
                if held {
                    moves.push((*pos, pens.get(at - 1).copied().unwrap_or(now)));
                }
            }
            egui::Event::PointerButton { pos, .. } if !held && turns(event, true) => {
                held = true;
                // The press comes after a move to where it is.
                moves.push((*pos, at.checked_sub(1).and_then(|at| pens.get(at).copied()).unwrap_or(now)));
            }
            _ if held && turns(event, false) => break,
            _ => {}
        }
    }
    moves
}

pub(crate) fn draws_vector(layer: &Layer, tools: &Tools) -> bool {
    let content = layer.drawing_at(tools.frame).and_then(|d| d.drawing.layer(tools.art)).map(|l| &l.content);
    content.map_or(layer.vector.contains(&tools.art), ArtContent::is_vector)
}
