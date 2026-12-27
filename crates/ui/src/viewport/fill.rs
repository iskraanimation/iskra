//! The paint bucket: a click or a drag that fills, seen as it goes.

use iskra_drawing::{IndexedSurface, Point, Rect as PixelRect};
use iskra_model::{ArtContent, ArtLayerKind, Layer, LayerId, SwatchId};
use serde_json::{Value, json};

use super::{Art, FillOn, Placement, Tools, Viewport};
use crate::stylus::PenSample;

/// The paint bucket's drag so far, filled on a copy of the art layer it is on.
pub(super) struct FillLive {
    pub(super) layer: LayerId,
    pub(super) frame: u32,
    pub(super) kind: ArtLayerKind,
    pub(super) art: Art,
    /// The line art the fills stop at.
    lines: IndexedSurface,
    swatch: SwatchId,
    /// The colour free colour is filled with: none to take paint away.
    ink: [u8; 4],
    fill: iskra_drawing::Fill,
    /// On vector art, what fills it as the engine will, whose pixels `art` then is.
    vector: Option<VectorLive>,
}

/// The bucket dragged over vector art.
enum VectorLive {
    /// Filling the areas between the lines.
    Areas(iskra_drawing::VectorBucket),
    /// Giving the lines it goes over the swatch, on a copy of the drawing.
    Lines(Box<iskra_model::Drawing>),
}

impl FillLive {
    /// Fill the area at `at`, in the drawing's pixels, unless it has the fill's colour there.
    fn fill(&mut self, place: Point, protected: &[SwatchId]) {
        let at @ (x, y) = (place.x.floor() as i32, place.y.floor() as i32);
        let place = iskra_model::kurbo::Point::new(place.x, place.y);
        match &mut self.vector {
            Some(VectorLive::Areas(bucket)) => {
                if bucket.fill(place) {
                    self.art = Art::Indexed(bucket.art().raster().clone());
                }
                return;
            }
            Some(VectorLive::Lines(drawing)) => {
                if iskra_drawing::recolour_vector_line(drawing, self.kind, place, self.swatch, protected).unwrap_or(false)
                    && let Some(ArtContent::Vector(vector)) = drawing.layer(self.kind).map(|layer| &layer.content)
                {
                    self.art = Art::Indexed(vector.raster().clone());
                }
                return;
            }
            None => {}
        }
        match &mut self.art {
            Art::Indexed(art) if self.kind != ArtLayerKind::ColourArt => {
                if art.pixel(x, y).swatch != self.swatch {
                    _ = iskra_drawing::recolour_line(art, at, self.swatch, protected);
                }
            }
            Art::Indexed(art) => {
                let pixel = art.pixel(x, y);
                let has = if pixel.coverage >= 32768 { pixel.swatch } else { SwatchId::NONE };
                if has != self.swatch {
                    _ = iskra_drawing::fill_protecting(art, &self.lines, at, self.swatch, &self.fill, protected);
                }
            }
            Art::Rgba(art) => {
                let mut here = [[0u8; 4]];
                art.read_rgba8_into(PixelRect::new(x, y, x + 1, y + 1), &mut here);
                if here[0] != self.ink && !(here[0][3] == 0 && self.ink[3] == 0) {
                    _ = iskra_drawing::fill_free(art, &self.lines, at, self.ink, &self.fill);
                }
            }
        }
    }
}

impl Viewport {
    /// What the paint bucket's drag has filled so far, on the art layer it is on.
    #[cfg(test)]
    pub fn fill_shown(&self) -> Option<IndexedSurface> {
        match &self.fill_live.as_ref()?.art {
            Art::Indexed(surface) => Some(surface.clone()),
            Art::Rgba(_) => None,
        }
    }

    /// The paint bucket: a click fills the area under it, and a drag every area it goes
    /// over, in one step, when it is let go.
    pub(super) fn fill_input(
        &mut self,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        pen: Option<PenSample>,
        panning: bool,
    ) -> Option<(&'static str, Value)> {
        let primary = egui::PointerButton::Primary;
        let (Some((layer, place)), false) = (current, panning) else {
            (self.fill_drag, self.fill_live) = (Vec::new(), None);
            return None;
        };
        let to_pixels = place.to_pixels?;
        // The gap is as wide as it is seen, whatever the pegs do; the drawing's pixels can be finer.
        let gap = (f64::from(tools.gap) / place.scale()).round().clamp(0.0, 200.0) as u32;
        // With the overart in hand, its marks are recoloured, as lines are. Plain-colour lines
        // have no swatch to give another: the bucket fills between them.
        let art = match (tools.art, tools.fill_lines && !layer.free_colour.contains(&ArtLayerKind::LineArt)) {
            (ArtLayerKind::Overart, _) => ArtLayerKind::Overart,
            (_, true) => ArtLayerKind::LineArt,
            (_, false) => ArtLayerKind::ColourArt,
        };
        if response.drag_started_by(primary) {
            // The eraser end of the pen takes paint away.
            (self.fill_erasing, self.fill_drag) = (pen.is_some_and(|p| p.eraser), Vec::new());
            // Filled as it goes on a copy of the art layer, to be seen while it is dragged.
            let unpaint = tools.unpaint || self.fill_erasing;
            let drawing = layer.drawing_at(tools.frame).filter(|_| !layer.is_picture(art)).map(|d| &d.drawing);
            // Line art that is vector art bounds a fill as the pixels it is drawn as, and line
            // art of free colour by its alpha.
            let lines = drawing.and_then(|d| d.layer(ArtLayerKind::LineArt)).map(|l| l.content.lines().into_owned()).unwrap_or_default();
            let swatch = if unpaint { SwatchId::NONE } else { tools.swatch };
            // Vector art is filled as the engine fills it, with shapes, and seen as its pixels.
            let (copy, vector) = match (drawing, drawing.and_then(|d| d.layer(art)).map(|l| &l.content)) {
                (_, Some(ArtContent::Indexed(surface))) => (Some(Art::Indexed(surface.clone())), None),
                (_, Some(ArtContent::Rgba(surface))) if art == ArtLayerKind::ColourArt => (Some(Art::Rgba(surface.clone())), None),
                (Some(drawing), Some(ArtContent::Vector(vector))) => {
                    let live = match art {
                        ArtLayerKind::LineArt | ArtLayerKind::Overart => Some(VectorLive::Lines(Box::new(drawing.as_ref().clone()))),
                        _ => iskra_drawing::VectorBucket::new(drawing, art, swatch, f64::from(gap), &self.protect).map(VectorLive::Areas),
                    };
                    (live.as_ref().map(|_| Art::Indexed(vector.raster().clone())), live)
                }
                _ => (None, None),
            };
            self.fill_live = copy.map(|art_copy| FillLive {
                layer: layer.id,
                frame: tools.frame,
                kind: art,
                art: art_copy,
                lines,
                swatch,
                ink: if unpaint { [0; 4] } else { self.ink },
                fill: iskra_drawing::Fill { gap, ..Default::default() },
                vector,
            });
        }
        if !response.dragged_by(primary) && !response.drag_started_by(primary) && !response.drag_stopped_by(primary) {
            self.fill_live = None;
        }
        // Only a press that began with the bucket: not one the Eyedropper handed over.
        let held = response.drag_started_by(primary) || (response.dragged_by(primary) && !self.fill_drag.is_empty());
        // A place every few points of the way: what lies between is of the same areas.
        if let Some(pos) = response.interact_pointer_pos().filter(|pos| held && self.fill_drag.last().is_none_or(|(last, _)| last.distance(*pos) >= 3.0)) {
            let [x, y] = self.view.to_scene(response.rect.center(), pos);
            let at = self.drawn(to_pixels.apply(Point::new(x, y)));
            self.fill_drag.push((pos, [at.x, at.y]));
            let protect = self.protect.clone();
            if let Some(live) = self.fill_live.as_mut() {
                live.fill(at, &protect);
            }
        }
        // Let go, it fills: a pen's tap that slides a little is a drag over one area.
        if !response.drag_stopped_by(primary) {
            return None;
        }
        // What was filled on the copy stays in sight until the engine's fill is in the project.
        self.landed = self.fill_live.take().map(|live| (live.layer, live.frame, live.kind, live.art));
        let places: Vec<[f64; 2]> = std::mem::take(&mut self.fill_drag).into_iter().map(|(_, at)| at).collect();
        if places.is_empty() {
            return None;
        }
        let swatch = if tools.unpaint || self.fill_erasing { 0 } else { tools.swatch.0 };
        let (layer, frame) = (layer.id.0, tools.frame);
        let mut params = json!({ "layer": layer, "frame": frame, "points": places, "swatch": swatch, "gap": gap, "protect": self.protect });
        (params["artLayer"], params["everyDrawing"]) = (json!(art), json!(tools.fill_on == FillOn::Every));
        if let Some(frames) = tools.picked_frames.filter(|_| tools.fill_on == FillOn::Picked) {
            params["frames"] = json!(frames);
        }
        // On free colour, the colour in hand that is no swatch's is what an area is filled with.
        params["color"] = json!(tools.free.filter(|_| swatch != 0));
        Some(("drawing.fill", params))
    }
}
