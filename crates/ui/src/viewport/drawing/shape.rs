//! Shapes: one dragged out from corner to corner, and the polyline that is clicked out. Both go
//! on either kind of layer, and are seen as pixels until the engine draws them.

use egui::{Key, PointerButton, Pos2};
use iskra_drawing::{BrushSettings, InHand, Point, Stroke, VectorBrush};
use iskra_model::{Form, Layer, Rect, Shape as Drawn, SwatchId};
use serde_json::{Value, json};

use super::super::{HANDLE_REACH, Placement, Tools, Viewport};
use super::{Art, Asked, Place, bitmap, draws_vector, vector};

/// What a shape is drawn with.
pub(super) struct Ink {
    brush: BrushSettings,
    /// On vector art, the vector brush its lines are drawn with.
    vector: Option<VectorBrush>,
    /// The swatch's colour as the shot shows it, which a bitmap layer is painted in, and the
    /// colour of its own that it is painted in instead, if it is one.
    colour: [u8; 4],
    free: Option<[u8; 4]>,
}

impl Ink {
    /// The brushes in hand, as they draw on `layer`.
    pub(super) fn of(layer: &Layer, tools: &Tools, in_hands: &InHand, finer: f32, zoom: f32, seed: u64, colour: [u8; 4]) -> Self {
        let on_vector = draws_vector(layer, tools);
        Self {
            brush: bitmap::sized(&in_hands.raster.brush, finer, seed, false),
            vector: on_vector.then(|| vector::sized(&in_hands.vector.brush, finer, zoom, seed)),
            colour,
            free: tools.free.filter(|_| !on_vector),
        }
    }

    /// The pixel brush the shape is seen drawn with: on vector art a solid one, as wide as the
    /// vector brush.
    fn seen(&self) -> BrushSettings {
        match &self.vector {
            Some(vector) => BrushSettings { size: vector.size, hardness: 1.0, pressure_size: false, ..BrushSettings::default() },
            None => self.brush.clone(),
        }
    }

    /// The parameters of `drawing.shape` for the shape `drawn` in this, but for its points.
    fn command(&self, at: Place, drawn: Drawn, form: Form, protect: &[SwatchId]) -> Value {
        let mut params = json!({ "layer": at.layer.0, "frame": at.frame, "artLayer": at.art, "swatch": at.swatch.0, "shape": drawn });
        if let (Some(params), Ok(Value::Object(form))) = (params.as_object_mut(), serde_json::to_value(form)) {
            params.extend(form);
        }
        (params["color"], params["brush"], params["protect"]) = (json!(self.free), json!(self.brush), json!(protect));
        if let Some(vector) = &self.vector {
            params["vectorBrush"] = json!(vector);
        }
        params
    }
}

impl Art {
    /// The art with a shape on it: its `inside`, if it is filled, and its `line` over that, if
    /// it has one.
    fn with_shape(&self, inside: Option<(Rect, Vec<f32>)>, line: Option<Stroke>, ink: &Ink, swatch: SwatchId, protect: &[SwatchId]) -> Art {
        let mut art = self.clone();
        match &mut art {
            Art::Indexed(surface) => {
                if let Some((rect, coverage)) = inside {
                    surface.paint_protecting(rect, &coverage, swatch, protect);
                }
                if let Some(line) = line {
                    iskra_drawing::paint_stroke_protecting(surface, &line, swatch, protect);
                }
            }
            Art::Rgba(surface) => {
                if let Some((rect, coverage)) = inside {
                    iskra_drawing::fill_rgba(surface, rect, &coverage, ink.colour);
                }
                if let Some(line) = line {
                    let brush = iskra_drawing::brush_in(&line.brush, ink.colour);
                    iskra_drawing::paint_rgba(surface, &Stroke { brush, points: line.points });
                }
            }
        }
        art
    }
}

/// A shape being dragged out.
pub(super) struct ShapeDrag {
    drawn: Drawn,
    /// Its two points so far, in the drawing's pixels, and how it is drawn between them.
    pub(super) from: Point,
    to: Point,
    form: Form,
    ink: Ink,
    /// The art layer as it was, to draw the shape on anew as it is dragged, and with it.
    before: Art,
    pub(super) art: Art,
}

impl ShapeDrag {
    pub(super) fn new(drawn: Drawn, from: Point, form: Form, ink: Ink, before: Art) -> Self {
        Self { drawn, from, to: from, form, ink, art: before.clone(), before }
    }

    /// Whether it is held to a guide in hand: a line is a stroke along one line too.
    pub(super) fn is_line(&self) -> bool {
        self.drawn == Drawn::Line
    }

    /// Draw it to `to`, if the pen is there now, and `even` on both sides or not.
    pub(super) fn drag(&mut self, to: Option<Point>, even: bool, swatch: SwatchId, protect: &[SwatchId]) {
        (self.to, self.form.even) = (to.unwrap_or(self.to), even);
        let line = self.drawn.lined(self.form).then(|| self.drawn.stroke(&self.ink.seen(), self.from, self.to, self.form));
        self.art = self.before.with_shape(self.drawn.inside(self.from, self.to, self.form), line, &self.ink, swatch, protect);
    }

    /// The command for it, or none where the press went nowhere.
    pub(super) fn finish(self, at: Place, protect: &[SwatchId]) -> Option<Asked> {
        if (self.to.x - self.from.x).hypot(self.to.y - self.from.y) < 1.0 {
            return None;
        }
        let mut params = self.ink.command(at, self.drawn, self.form, protect);
        (params["from"], params["to"]) = (json!([self.from.x, self.from.y]), json!([self.to.x, self.to.y]));
        Some(("drawing.shape", params))
    }
}

/// A polyline being clicked out, corner by corner. The engine gets it as one `drawing.shape`
/// command when it is finished.
pub(in super::super) struct Polyline {
    at: Place,
    /// The art layer as it was, to draw the polyline so far on anew.
    before: Art,
    /// The corners that were clicked, in the drawing's pixels.
    corners: Vec<Point>,
    ink: Ink,
}

impl Viewport {
    /// The Shape tool's polyline: each click is a corner, and the line so far is seen with
    /// the stretch to the pointer. A double click or Enter finishes it where it is; a click on
    /// its first corner finishes it closed; Backspace or Delete takes its last corner back;
    /// Escape gives it up.
    pub(in super::super) fn polyline_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        held: &InHand,
        panning: bool,
    ) -> Option<Asked> {
        let Some((layer, place, to_pixels)) = current.and_then(|(layer, place)| Some((layer, place, place.to_pixels?))) else {
            self.polyline = None;
            return None;
        };
        // One begun on another drawing or art layer, or given up, is no more.
        let elsewhere = self.polyline.as_ref().is_some_and(|line| (line.at.layer, line.at.frame, line.at.art) != (layer.id, tools.frame, tools.art));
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
                let before = Art::on(layer, tools)?;
                let (finer, seed) = ((1.0 / place.scale()) as f32, ui.input(|i| i.time).to_bits());
                let ink = Ink::of(layer, tools, held, finer, self.view.zoom, seed, self.ink);
                self.polyline = Some(Polyline { at: Place::of(layer, tools), before, corners: Vec::new(), ink });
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
        let form = Form { closed, ..tools.form };
        let line = self.polyline.as_ref()?;
        if finished {
            let line = self.polyline.take()?;
            if line.corners.len() < 2 {
                return None;
            }
            self.landed = Some((line.at.layer, line.at.frame, line.at.art, Self::polyline_art(&line, &line.corners, form, &self.protect)));
            let corners: Vec<[f64; 2]> = line.corners.iter().map(|at| [at.x, at.y]).collect();
            let mut params = line.ink.command(line.at, Drawn::Polyline, form, &self.protect);
            params["points"] = json!(corners);
            return Some(("drawing.shape", params));
        }
        // The line so far, and on to where the pointer is.
        let mut shown = line.corners.clone();
        shown.extend(response.hover_pos().map(in_pixels));
        self.landed = Some((line.at.layer, line.at.frame, line.at.art, Self::polyline_art(line, &shown, form, &self.protect)));
        None
    }

    /// Whether a polyline is being clicked out: Enter, Backspace and Delete are its own then.
    pub fn polyline_open(&self) -> bool {
        self.polyline.is_some()
    }

    /// The art layer a polyline is clicked out on, with the polyline through `corners` on it.
    fn polyline_art(line: &Polyline, corners: &[Point], form: Form, protected: &[SwatchId]) -> Art {
        let line_drawn = Drawn::Polyline.lined(form).then(|| Drawn::Polyline.stroke_through(&line.ink.seen(), corners, form));
        line.before.with_shape(Drawn::Polyline.inside_through(corners, form), line_drawn, &line.ink, line.at.swatch, protected)
    }
}
