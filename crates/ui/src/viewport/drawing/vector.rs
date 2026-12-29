//! A stroke on a vector layer: a line of the vector brush, copies sprayed by the scatter brush,
//! or the eraser. It is seen as pixels while it is drawn; the engine makes the shapes.

use iskra_drawing::{BrushSettings, IndexedSurface, LiveStroke, LiveVector, PaintMode, Point, Scatter, StrokePoint, VectorBrush};
use iskra_model::{SwatchId, VectorArt, VectorShape};
use serde_json::json;

use super::{Asked, Place};

/// The vector brush in hand as it draws on a drawing whose pixels are `finer` than the scene's
/// units, which its sizes are in; how far its line may stray is in pixels of the screen, `zoom`
/// to a unit.
pub(super) fn sized(in_hand: &VectorBrush, finer: f32, zoom: f32, seed: u64) -> VectorBrush {
    let mut brush = VectorBrush { size: in_hand.size * finer, simplify: in_hand.simplify * finer / zoom, seed, ..in_hand.clone() };
    brush.dual_brush.size *= finer;
    brush
}

/// The stroke as it is seen while it is drawn.
enum Live {
    Line(Box<LiveVector>),
    /// Seen as pixels erased, until the engine cuts the shapes.
    Erase(Box<LiveStroke>),
    Scatter(Box<LiveScatter>),
}

/// A stroke of the scatter brush in progress: the copies along the path so far, laid on the
/// art as it was and drawn as pixels anew whenever another is added.
struct LiveScatter {
    /// The art layer as it was, and with the copies so far.
    base: VectorArt,
    art: VectorArt,
    source: Vec<VectorShape>,
    scatter: Scatter,
    path: Vec<Point>,
    copies: usize,
}

impl LiveScatter {
    fn push(&mut self, points: &[StrokePoint]) {
        self.path.extend(points.iter().filter(|p| p.x.is_finite() && p.y.is_finite()).map(|p| Point::new(p.x, p.y)));
        let copies = iskra_drawing::scattered(&self.source, &self.path, &self.scatter, self.base.next_id().0);
        if copies.len() != self.copies {
            self.copies = copies.len();
            self.art = self.art.with_shapes(self.base.shapes().iter().cloned().chain(copies).collect());
        }
    }
}

pub(super) struct VectorLine {
    brush: VectorBrush,
    live: Live,
    /// Laid over what is drawn, behind it, or repainting it.
    mode: PaintMode,
    /// Merged with the shapes of its swatch it overlaps.
    pub(super) flatten: bool,
    /// Left as a surface.
    pub(super) surface: bool,
}

impl VectorLine {
    fn new(brush: VectorBrush, live: Live, mode: PaintMode) -> Self {
        Self { brush, live, mode, flatten: false, surface: false }
    }

    /// Start a line of `brush` with `swatch` on `before`, seen leaving the `protect`ed swatches.
    pub(super) fn line(before: &VectorArt, brush: VectorBrush, swatch: SwatchId, protect: &[SwatchId], mode: PaintMode) -> Self {
        let live = LiveVector::new(before.raster(), &brush, swatch).protecting(protect.to_vec()).in_mode(mode);
        Self::new(brush, Live::Line(Box::new(live)), mode)
    }

    /// Start erasing `before` with `brush`.
    pub(super) fn erasing(before: &VectorArt, brush: VectorBrush, protect: &[SwatchId]) -> Self {
        let eraser = BrushSettings { size: brush.size, hardness: 1.0, pressure_size: brush.pressure_size, erase: true, ..BrushSettings::default() };
        let live = LiveStroke::new(before.raster(), &eraser, SwatchId::NONE).protecting(protect.to_vec());
        Self::new(brush, Live::Erase(Box::new(live)), PaintMode::Over)
    }

    /// Start spraying copies of `source` on `before`.
    pub(super) fn scattering(before: &VectorArt, brush: VectorBrush, source: Vec<VectorShape>, scatter: Scatter) -> Self {
        let live = LiveScatter { base: before.clone(), art: before.clone(), source, scatter, path: Vec::new(), copies: 0 };
        Self::new(brush, Live::Scatter(Box::new(live)), PaintMode::Over)
    }

    pub(super) fn push(&mut self, points: &[StrokePoint]) {
        match &mut self.live {
            Live::Line(live) => _ = live.push(points),
            Live::Erase(live) => _ = live.push(points),
            Live::Scatter(live) => live.push(points),
        }
    }

    pub(super) fn lagging(&self) -> bool {
        matches!(&self.live, Live::Line(live) if live.lagging())
    }

    pub(super) fn smooths(&self) -> bool {
        matches!(self.live, Live::Line(_)) && self.brush.smoothing > 0.0
    }

    /// The pixels the art layer is drawn as with the stroke so far.
    pub(super) fn layer(&self) -> &IndexedSurface {
        match &self.live {
            Live::Line(live) => live.layer(),
            Live::Erase(live) => live.layer(),
            Live::Scatter(live) => live.art.raster(),
        }
    }

    /// End the stroke along `points`: the command for it.
    pub(super) fn finish(self, at: Place, points: &[StrokePoint], protect: &[SwatchId]) -> Asked {
        let mut params = json!({ "layer": at.layer.0, "frame": at.frame, "artLayer": at.art, "protect": protect });
        let id = match self.live {
            Live::Scatter(live) => {
                params["points"] = json!(points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>());
                (params["swatch"], params["scatter"]) = (json!(at.swatch.0), json!(live.scatter));
                return ("drawing.scatter", params);
            }
            Live::Erase(_) => "drawing.vectorErase",
            Live::Line(_) => {
                (params["swatch"], params["mode"]) = (json!(at.swatch.0), json!(self.mode));
                (params["flatten"], params["surface"]) = (json!(self.flatten), json!(self.surface));
                "drawing.vectorStroke"
            }
        };
        (params["brush"], params["points"]) = (json!(self.brush), json!(points));
        (id, params)
    }
}
