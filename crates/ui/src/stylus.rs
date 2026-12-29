//! Pen input: pressure, and tilt, barrel rotation and the eraser end where the platform reports
//! them. A mouse reads as full pressure with no tilt.
//!
//! Where samples come from:
//!
//! - **macOS and Linux X11**: winit drops tablet data, so the desktop app reads it beside winit
//!   (the vendored `photocraft-tablet` crate) and writes each sample into the [`StylusFeed`].
//! - **Windows**: winit turns `WM_POINTER` pen input into touch events with a force, which egui
//!   forwards as `Event::Touch`; [`Stylus::update`] reads it. Tilt and rotation are not
//!   reported there: the Windows backend is M13's (plan §6).
//! - **Linux Wayland**: no pen input yet (plan §6).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// One pen reading. Tilt is in degrees (-90..90: +x to the right, +y towards the user), rotation
/// in degrees 0..360.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenSample {
    /// Tip or eraser pressure 0..1; 0 while hovering.
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub rotation: f32,
    /// The eraser end of the pen is in use.
    pub eraser: bool,
}

impl PenSample {
    /// A touch of this force, which says nothing else.
    fn pressed(pressure: f32) -> PenSample {
        PenSample { pressure, tilt_x: 0.0, tilt_y: 0.0, rotation: 0.0, eraser: false }
    }

    /// The reading `part` of the way from this one to `to`.
    fn towards(self, to: PenSample, part: f32) -> PenSample {
        let even = |a: f32, b: f32| a + (b - a) * part;
        // The barrel's rotation goes the shorter way round.
        let round = (to.rotation - self.rotation + 540.0).rem_euclid(360.0) - 180.0;
        PenSample {
            pressure: even(self.pressure, to.pressure),
            tilt_x: even(self.tilt_x, to.tilt_x),
            tilt_y: even(self.tilt_y, to.tilt_y),
            rotation: (self.rotation + round * part).rem_euclid(360.0),
            eraser: to.eraser,
        }
    }
}

/// How many samples the feed holds for the next frame; the oldest go first.
const HELD: usize = 4096;

/// What a platform backend writes the pen's samples into as they come (`None` when the pointer
/// is not a pen): the current one, and those since the last frame. Cloning shares it.
#[derive(Clone, Debug, Default)]
pub struct StylusFeed(Arc<Mutex<Fed>>);

#[derive(Debug, Default)]
struct Fed {
    current: Option<PenSample>,
    since: VecDeque<Option<PenSample>>,
}

impl StylusFeed {
    pub fn set(&self, sample: Option<PenSample>) {
        if let Ok(mut slot) = self.0.lock() {
            slot.current = sample;
            if slot.since.len() == HELD {
                slot.since.pop_front();
            }
            slot.since.push_back(sample);
        }
    }

    pub fn get(&self) -> Option<PenSample> {
        self.0.lock().ok().and_then(|slot| slot.current)
    }

    /// The samples that came since this was last asked, in order.
    fn take(&self) -> Vec<Option<PenSample>> {
        self.0.lock().map(|mut slot| slot.since.drain(..).collect()).unwrap_or_default()
    }
}

/// The app's pen state.
#[derive(Clone, Debug, Default)]
pub struct Stylus {
    pub feed: StylusFeed,
    /// Force of the pen or touch contact that is down, from egui's touch events.
    touch: Option<f32>,
    /// Touch events' force is not read: on Windows, when the pen is read through WinTab alone.
    pub ignore_touch: bool,
    /// The pen at each pointer move of this frame, in order.
    moves: Vec<Option<PenSample>>,
    /// The feed's last sample of the frame before.
    before: Option<PenSample>,
}

impl Stylus {
    /// Read this frame's touch events. Call once a frame, before [`Stylus::sample`].
    pub fn update(&mut self, events: &[egui::Event]) {
        let mut touched = Vec::new();
        for event in events {
            if matches!(event, egui::Event::PointerMoved(_)) {
                touched.push(self.touch);
            }
            if let egui::Event::Touch { phase, force, .. } = event
                && !self.ignore_touch
            {
                match phase {
                    egui::TouchPhase::Start | egui::TouchPhase::Move => {
                        if let Some(force) = force.filter(|f| f.is_finite()) {
                            self.touch = Some(force.clamp(0.0, 1.0));
                        }
                    }
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => self.touch = None,
                }
            }
        }
        let fed = self.feed.take();
        self.moves = match self.feed.get() {
            Some(_) => spread(self.before, &fed, self.feed.get(), touched.len()),
            // A mouse; or a touch, whose events have its force with each move.
            None if fed.iter().all(Option::is_none) => touched.into_iter().map(|force| force.map(PenSample::pressed)).collect(),
            // The pen went away in this frame.
            None => spread(self.before, &fed, None, touched.len()),
        };
        self.before = self.feed.get();
    }

    /// The pen at each of this frame's `Event::PointerMoved`, in order; `None` for a mouse.
    pub fn moves(&self) -> &[Option<PenSample>] {
        &self.moves
    }

    /// The current pen sample, or `None` when the pointer is a mouse.
    pub fn sample(&self) -> Option<PenSample> {
        self.feed.get().or_else(|| self.touch.map(PenSample::pressed))
    }
}

/// The pen at each of a frame's `moves`, from the samples `fed` in it. A backend that reads the
/// pen's own events gives one for each move; one that reads it apart gives more or fewer, which
/// are taken evenly over the moves, from the sample `before` them on.
fn spread(before: Option<PenSample>, fed: &[Option<PenSample>], now: Option<PenSample>, moves: usize) -> Vec<Option<PenSample>> {
    if fed.is_empty() {
        return vec![now; moves];
    }
    (1..=moves)
        .map(|at| {
            let along = at as f32 / moves as f32 * fed.len() as f32;
            let next = (along.ceil() as usize).clamp(1, fed.len());
            let part = along - (next - 1) as f32;
            let last = if next == 1 { before } else { fed[next - 2] };
            match (last, fed[next - 1]) {
                (Some(last), Some(next)) if part < 1.0 && last.eraser == next.eraser => Some(last.towards(next, part)),
                (_, next) => next,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(phase: egui::TouchPhase, force: Option<f32>) -> egui::Event {
        egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(0), phase, pos: egui::Pos2::ZERO, force }
    }

    #[test]
    fn the_platform_feed_wins_over_touch_force() {
        let mut stylus = Stylus::default();
        assert_eq!(stylus.sample(), None, "a mouse");
        stylus.update(&[touch(egui::TouchPhase::Start, Some(0.4))]);
        assert_eq!(stylus.sample().map(|s| s.pressure), Some(0.4));
        let pen = PenSample { pressure: 0.7, tilt_x: 20.0, tilt_y: -5.0, rotation: 90.0, eraser: true };
        stylus.feed.clone().set(Some(pen));
        assert_eq!(stylus.sample(), Some(pen));
    }

    #[test]
    fn each_move_of_a_frame_has_its_own_pressure() {
        let pressures = |stylus: &Stylus| stylus.moves().iter().map(|pen| pen.map(|pen| pen.pressure)).collect::<Vec<_>>();
        let moved = egui::Event::PointerMoved(egui::Pos2::ZERO);
        let mut stylus = Stylus::default();
        stylus.update(&[moved.clone(), moved.clone()]);
        assert_eq!(pressures(&stylus), [None, None], "a mouse");
        // One sample a move, as AppKit's events have.
        for pressure in [0.25, 0.5, 0.75] {
            stylus.feed.set(Some(PenSample::pressed(pressure)));
        }
        stylus.update(&[moved.clone(), moved.clone(), moved.clone()]);
        assert_eq!(pressures(&stylus), [Some(0.25), Some(0.5), Some(0.75)]);
        // One a frame: from the last on to it. None: as it was.
        stylus.feed.set(Some(PenSample::pressed(0.25)));
        stylus.update(&[moved.clone(), moved.clone()]);
        assert_eq!(pressures(&stylus), [Some(0.5), Some(0.25)]);
        stylus.update(std::slice::from_ref(&moved));
        assert_eq!(pressures(&stylus), [Some(0.25)]);
        // A touch's force comes with each move.
        let mut stylus = Stylus::default();
        let force = |force| touch(egui::TouchPhase::Move, Some(force));
        stylus.update(&[force(0.2), moved.clone(), force(0.8), moved]);
        assert_eq!(pressures(&stylus), [Some(0.2), Some(0.8)]);
    }

    #[test]
    fn touch_force_is_clamped_and_ends_with_the_contact() {
        let mut stylus = Stylus::default();
        stylus.update(&[touch(egui::TouchPhase::Start, Some(3.0)), touch(egui::TouchPhase::Move, Some(f32::NAN))]);
        assert_eq!(stylus.sample().map(|s| s.pressure), Some(1.0), "clamped; the NaN is ignored");
        stylus.update(&[touch(egui::TouchPhase::Move, None)]);
        assert_eq!(stylus.sample().map(|s| s.pressure), Some(1.0), "a touch without force keeps the last one");
        stylus.update(&[touch(egui::TouchPhase::End, None)]);
        assert_eq!(stylus.sample(), None);
    }

    #[test]
    fn touch_force_is_left_out_when_the_pen_is_read_through_wintab_alone() {
        let mut stylus = Stylus { ignore_touch: true, ..Stylus::default() };
        stylus.update(&[touch(egui::TouchPhase::Start, Some(0.4))]);
        assert_eq!(stylus.sample(), None, "a mouse, as Windows Ink is not read");
        stylus.ignore_touch = false;
        stylus.update(&[touch(egui::TouchPhase::Move, Some(0.4))]);
        assert_eq!(stylus.sample().map(|s| s.pressure), Some(0.4));
    }
}
