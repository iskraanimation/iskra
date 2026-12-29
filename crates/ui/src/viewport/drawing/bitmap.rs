//! A stroke on a bitmap layer: plain colour, painted by the raster brush or the mixer brush.

use iskra_drawing::{BrushSettings, LiveMixer, LiveRgba, PaintMode, Stroke, StrokePoint, Surface};
use iskra_model::{ArtContent, MixerSettings, MixerState};
use serde_json::{Value, json};

use super::{Asked, Place};

/// Over how much of the pen's time, in ms, the raster engine's smoothing goes one step.
const SMOOTHED_OVER: f64 = 16.0;

/// The raster brush in hand as it draws on a drawing whose pixels are `finer` than the scene's
/// units, which its size is in: as wide on screen as its outline, whatever the pegs do. What
/// chance does to it is by `seed`, the same when the engine paints the stroke again.
pub(super) fn sized(in_hand: &BrushSettings, finer: f32, seed: u64, erase: bool) -> BrushSettings {
    let mut brush = BrushSettings { size: in_hand.size * finer, erase, seed, ..in_hand.clone() };
    brush.dual_brush.size *= finer;
    // The engine smooths over 16 ms, where the vector brush does over its own step: as much for
    // the same number. A pulled string is a length.
    if !brush.smoothing.pulled_string {
        brush.smoothing.amount = brush.smoothing.amount.clamp(0.0, 1.0).powf((SMOOTHED_OVER / iskra_drawing::SMOOTHING_STEP) as f32);
    }
    brush
}

/// The stroke as it is painted while it is drawn.
enum Live {
    Paint(Box<LiveRgba>),
    /// The mixer brush, with its settings and what it carried at the stroke's start.
    Mix(Box<LiveMixer>, MixerSettings, MixerState),
}

pub(super) struct BitmapStroke {
    brush: BrushSettings,
    live: Live,
    /// Laid over what is painted, behind it, or on it alone.
    mode: PaintMode,
    /// The colour of its own it is painted in, that is no swatch's.
    free: Option<[u8; 4]>,
}

impl BitmapStroke {
    /// Start a stroke of `brush` in the colour `ink` on `before`.
    pub(super) fn painting(before: &Surface, brush: BrushSettings, ink: [u8; 4], free: Option<[u8; 4]>, mode: PaintMode) -> Self {
        let live = Live::Paint(Box::new(LiveRgba::new_as(before, &iskra_drawing::brush_in(&brush, ink), mode)));
        Self { brush, live, mode, free }
    }

    /// Start a stroke of the mixer brush: with these `settings`, the brush carrying `carried`.
    pub(super) fn mixing(before: &Surface, brush: BrushSettings, settings: MixerSettings, carried: MixerState) -> Self {
        let live = Live::Mix(Box::new(LiveMixer::new(before, &brush, &settings, &carried)), settings, carried);
        Self { brush, live, mode: PaintMode::Over, free: None }
    }

    pub(super) fn push(&mut self, points: &[StrokePoint]) {
        match &mut self.live {
            Live::Paint(live) => _ = live.push(points),
            Live::Mix(live, ..) => _ = live.push(points),
        }
    }

    pub(super) fn lagging(&self) -> bool {
        match &self.live {
            Live::Paint(live) => live.lagging(),
            Live::Mix(live, ..) => live.lagging(),
        }
    }

    pub(super) fn smooths(&self) -> bool {
        let smoothing = &self.brush.smoothing;
        self.brush.build_up || (smoothing.enabled && smoothing.amount > 0.0 && !smoothing.pulled_string)
    }

    /// The art layer with the stroke so far.
    pub(super) fn layer(&self) -> &Surface {
        match &self.live {
            Live::Paint(live) => live.layer(),
            Live::Mix(live, ..) => live.layer(),
        }
    }

    /// End the stroke along `points`: the command for it, and, but for the mixer brush's, the
    /// stroke as painted, for the engine to take in place of painting it again (see
    /// [`iskra_engine::Painted`]).
    pub(super) fn finish(self, at: Place, points: Vec<StrokePoint>) -> Option<(Asked, Option<iskra_engine::Painted>)> {
        let _timer = crate::timings::timer("viewport: stroke finished");
        let Self { brush, live, mode, free } = self;
        let data = serde_json::to_value(Stroke { brush, points: points.clone() }).ok()?;
        let mut params: Value = json!({ "layer": at.layer.0, "frame": at.frame, "artLayer": at.art, "stroke": data });
        match live {
            Live::Mix(_, settings, carried) => {
                (params["mixer"], params["state"]) = (json!(settings), json!(carried));
                Some((("drawing.mix", params), None))
            }
            Live::Paint(live) => {
                (params["swatch"], params["color"], params["mode"]) = (json!(at.swatch.0), json!(free), json!(mode));
                let (brush, before) = (live.brush().clone(), ArtContent::Rgba(live.before().clone()));
                let painted = iskra_engine::Painted {
                    layer: at.layer.0,
                    frame: at.frame,
                    art_layer: at.art,
                    brush,
                    points,
                    swatch: at.swatch,
                    protect: Vec::new(),
                    mode,
                    before,
                    after: ArtContent::Rgba(live.finish()),
                };
                Some((("drawing.stroke", params), Some(painted)))
            }
        }
    }
}
