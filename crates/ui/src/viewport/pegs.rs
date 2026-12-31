//! The Transform tool on pegs, with the box round what a peg carries, its pivot and its motion path;
//! and the Camera tool's frame.

use std::sync::Arc;

use egui::Pos2;
use iskra_drawing::{Affine, Point};
use iskra_model::{Bend, Peg, PegId, Shot, Transform};
use serde_json::{Value, json};

use super::{CLICK_SLOP, HANDLE_REACH, Viewport, controls, facing, peg_space, set_handle_cursor, space, turn_or_skew, warp_of};
use crate::select::Handle;

/// How far from a peg's pivot its rotate handle sits, in screen points.
const PEG_HANDLE_OFFSET: f32 = 56.0;

/// What of a peg the Transform tool has hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grab {
    /// The peg itself, on the frame that is showing.
    Move,
    Rotate,
    /// The peg's pivot, which is moved under what the peg carries: that stays where it is.
    Pivot,
    /// The tool's temporary pivot, which only the tool turns and scales about.
    Spot,
    /// A handle of the box round what the peg carries: where the handle is, in the peg's own
    /// space, and which of the two ways it scales, a corner both and a side one.
    Scale {
        handle: [f64; 2],
        ways: [bool; 2],
    },
    /// A side of the box, clockwise from the top, dragged between its handles: it slides
    /// along itself, about the pivot, which skews what the peg carries. The box is in the
    /// peg's own space.
    Skew {
        side: usize,
        bounds: [f64; 4],
    },
    /// The position keyframe on this frame, by its square on the path.
    Key(u32),
    /// A handle of the path at the keyframe on this frame: the one the path leaves by, or the
    /// one it arrives by.
    Bend {
        frame: u32,
        out: bool,
    },
    /// An in-between's dot on the path, slid along it: the position keyframe the way starts
    /// on, and the in-between's frame. Only the timing changes, by the way's chart.
    Tween {
        key: u32,
        frame: u32,
    },
}

/// A corner of the camera's frame dragged with the Camera tool: the frame is made smaller or
/// larger, which zooms the camera in or out, and with it goes to another place.
#[derive(Clone, Copy)]
pub(super) struct FrameDrag {
    /// Which corner: 0 the top left, then clockwise.
    corner: usize,
    /// How large the frame is against what it was, and where its middle is, in the units of
    /// the frame as it was.
    pub(super) scale: f64,
    pub(super) centre: [f64; 2],
}

/// A drag with the Transform tool. The engine gets one command when it ends.
#[derive(Clone, Copy)]
pub(super) struct PegDrag {
    pub(super) peg: PegId,
    pub(super) grab: Grab,
    /// The frame it changes the peg on.
    pub(super) frame: u32,
    /// Where the press was, on screen, and where the pointer was a frame ago.
    start: Pos2,
    last: Pos2,
    /// The pointer has gone far enough from the press for this to be a drag, not a click.
    moved: bool,
    /// The peg's transform before the drag, and with the drag so far. For a keyframe's square,
    /// the position is that keyframe's.
    from: Transform,
    pub(super) now: Transform,
    /// The path's handles at the keyframe, before the drag and with it so far.
    bend_from: Bend,
    pub(super) bend: Bend,
    /// The keyframe is a corner: a handle pulled out of it leaves the other side straight.
    corner: bool,
    /// The temporary pivot that the peg is turned and scaled about in place of its own, in the
    /// peg's own space, and where it was as the drag began.
    about: Option<[f64; 2]>,
    /// The way a move is held to with Shift, on screen: 0 across, 1 up and down. It is taken
    /// from the way the pointer went first, and kept to the end of the drag.
    axis: Option<usize>,
}

/// The values a drag of a peg sets as it is let go, those it changes.
#[derive(Default)]
pub(super) struct Sent {
    pub(super) position: Option<[f64; 2]>,
    pub(super) rotation: Option<f64>,
    pub(super) scale: Option<[f64; 2]>,
    pub(super) skew: Option<f64>,
    pub(super) pivot: Option<[f64; 2]>,
}

impl Sent {
    pub(super) fn of(drag: &PegDrag) -> Sent {
        let now = drag.now;
        let mut sent = match drag.grab {
            Grab::Rotate => Sent { rotation: Some(now.rotation), ..Sent::default() },
            Grab::Pivot => Sent { pivot: Some(now.pivot), position: Some(now.position), ..Sent::default() },
            Grab::Scale { .. } => Sent { scale: Some(now.scale), ..Sent::default() },
            // A side slid up or down turns and scales the peg too, as its skew is across.
            Grab::Skew { .. } => Sent { rotation: Some(now.rotation), skew: Some(now.skew), scale: Some(now.scale), ..Sent::default() },
            Grab::Move | Grab::Key(_) => Sent { position: Some(now.position), ..Sent::default() },
            Grab::Spot | Grab::Tween { .. } | Grab::Bend { .. } => Sent::default(),
        };
        // About a temporary pivot, the peg is moved as well as turned or scaled.
        if drag.about.is_some() && matches!(drag.grab, Grab::Rotate | Grab::Scale { .. } | Grab::Skew { .. }) {
            sent.position = Some(now.position);
        }
        sent
    }
}

/// The most a peg is skewed by the Transform tool's sides, in degrees, as the engine allows.
const MAX_SKEW: f64 = 85.0;

/// The longest path that is drawn, in frames.
const PATH_FRAMES: u32 = 2000;

impl Viewport {
    /// Where a peg's pivot and its rotate handle are on screen. The handle is out along the
    /// peg's own x axis, so it shows how the peg is turned.
    /// Where a peg's pivot is on `frame`, in the scene.
    pub(crate) fn pivot_in_scene(&self, shot: &Shot, peg: PegId, frame: u32) -> Option<[f64; 2]> {
        let peg = shot.peg(peg)?;
        let [x, y] = peg.transform.pivot;
        let at = space(shot, self.flat, Some(peg.id), Some(peg.id), frame).apply(Point::new(x, y));
        Some([at.x, at.y])
    }

    /// A peg's transform on `frame` with its pivot where `at` is in the scene, and its position
    /// moved by as much as keeps what it carries where it was.
    pub(crate) fn pivot_put(&self, shot: &Shot, peg: PegId, frame: u32, [x, y]: [f64; 2]) -> Option<Transform> {
        let from = shot.peg(peg)?.transform_at(frame);
        let to = space(shot, self.flat, Some(peg), Some(peg), frame).inverse()?.apply(Point::new(x, y));
        Some(pivot_moved(from, [to.x - from.pivot[0], to.y - from.pivot[1]]))
    }

    /// Whether `peg` has the round handle out from its pivot, to turn it by: the Camera tool's
    /// peg, and the Transform tool's where it has no box. A box is turned from just outside its
    /// corners, so its peg has no other handle for it (the user's of 2026-11-29).
    pub(super) fn round_handle(&self, peg: Option<PegId>) -> bool {
        self.scale_box.is_none_or(|(of, _)| Some(of) != peg)
    }

    pub(super) fn peg_handles(&self, center: Pos2, shot: &Shot, peg: PegId, frame: u32) -> Option<(Pos2, Pos2)> {
        let peg = shot.peg(peg)?;
        // The tool's temporary pivot, where it has one, in place of the peg's.
        let pivot = self.temp_pivot.filter(|(of, _)| *of == peg.id).map_or(peg.transform.pivot, |(_, at)| at);
        let (world, [px, py]) = (space(shot, self.flat, Some(peg.id), Some(peg.id), frame), pivot);
        let on_screen = |x: f64, y: f64| {
            let p = world.apply(Point::new(x, y));
            self.view.to_screen(center, [p.x, p.y])
        };
        let pivot = on_screen(px, py);
        let along = on_screen(px + 1.0, py) - pivot;
        let along = if along.length() > 1e-6 { along.normalized() } else { egui::Vec2::X };
        Some((pivot, pivot + along * PEG_HANDLE_OFFSET))
    }

    /// The box round what a peg carries on `frame`, in the peg's own space: its left, top,
    /// right and bottom. It is round the drawings as bones bend them, found through a grid
    /// over what is painted, as the bent drawing's own pixels are.
    /// With other pegs in hand beside it, it is round what they carry too, since all of it
    /// is moved, turned and scaled as one thing. `None` when none of it is painted there.
    pub(super) fn carried_box(&mut self, shot: &Shot, peg: PegId, frame: u32) -> Option<[f64; 4]> {
        let back = shot.world(Some(peg), frame).inverse()?;
        let (mut kept, mut bent, mut bounds) = (Vec::new(), Vec::new(), None::<[f64; 4]>);
        let in_hand: Vec<PegId> = [peg].into_iter().chain(self.input.with_pegs.iter().copied()).collect();
        // The Pose Controls they carry, drawn in the scene, as what they carry is (POSES.md
        // §4.23.13): the box is round each one's shape.
        let mut add = |at: Point| {
            let [x0, y0, x1, y1] = bounds.unwrap_or([at.x, at.y, at.x, at.y]);
            bounds = Some([x0.min(at.x), y0.min(at.y), x1.max(at.x), y1.max(at.y)]);
        };
        for control in shot.controls.iter().filter(|control| !control.hidden) {
            for place in control.places.iter().filter(|place| place.corner.is_none() && in_hand.iter().any(|peg| shot.carried_from(place.peg, peg.0))) {
                let to_peg = back.mul(&shot.world(place.peg, frame)).mul(&Affine::translate(place.at[0], place.at[1]));
                for [x, y] in controls::outline(control, place) {
                    add(to_peg.apply(Point::new(x, y)));
                }
            }
        }
        for layer in shot.layers.iter().filter(|layer| in_hand.iter().any(|peg| shot.carried_from(layer.parent, peg.0))) {
            let Some(shown) = layer.drawing_at(frame) else { continue };
            // A drawing's bounds are found by looking through its pixels: once for a drawing.
            let known = self.box_bounds.iter().find(|(of, _)| Arc::ptr_eq(of, &shown.drawing)).map(|(_, rect)| *rect);
            let rect = known.unwrap_or_else(|| shown.drawing.bounds());
            kept.push((shown.drawing.clone(), rect));
            if rect.is_empty() {
                continue;
            }
            let to_peg = back.mul(&shot.layer_world(layer, frame)).mul(&Affine::scale(1.0 / layer.density));
            // Bent, the box is round where the corners of the drawing's mesh go: once for a
            // drawing and a pose.
            let [x0, y0, x1, y1] = match warp_of(shot, layer, frame, true) {
                Some(warp) => {
                    let key = (warp.key(), rect);
                    let known = self.bent_bounds.iter().find(|(of, _)| *of == key).map(|(_, bounds)| *bounds);
                    let bounds = known.unwrap_or_else(|| {
                        let corners = iskra_render::Mesh::of(rect, &warp).corners;
                        corners.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |[x0, y0, x1, y1], (_, at)| {
                            [x0.min(at.x), y0.min(at.y), x1.max(at.x), y1.max(at.y)]
                        })
                    });
                    bent.push((key, bounds));
                    bounds
                }
                None => [rect.x0, rect.y0, rect.x1, rect.y1].map(f64::from),
            };
            for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                let at = to_peg.apply(Point::new(x, y));
                let [x0, y0, x1, y1] = bounds.unwrap_or([at.x, at.y, at.x, at.y]);
                bounds = Some([x0.min(at.x), y0.min(at.y), x1.max(at.x), y1.max(at.y)]);
            }
        }
        (self.box_bounds, self.bent_bounds) = (kept, bent);
        bounds.filter(|[x0, y0, x1, y1]| x1 - x0 > 1e-6 && y1 - y0 > 1e-6)
    }

    /// Where the handles of that box are on screen: its corners, clockwise from the top left,
    /// then the middles of its sides, from the top's.
    /// What a press at `pos` on the Transform tool's box does that is on none of its handles:
    /// a turn just outside a corner, or a skew along a side, with the box in the peg's own space.
    fn box_edge(&self, center: Pos2, shot: &Shot, peg: PegId, frame: u32, pos: Pos2) -> Option<(Handle, [f64; 4])> {
        let bounds = self.scale_box.filter(|(of, _)| *of == peg)?.1;
        let on_screen = self.box_on_screen(center, shot, peg, frame, bounds)?;
        if on_screen.iter().any(|at| (*at - pos).length() <= HANDLE_REACH) {
            return None;
        }
        let corners = [on_screen[0], on_screen[1], on_screen[2], on_screen[3]];
        Some((turn_or_skew(&corners, pos, false)?, bounds))
    }

    pub(super) fn box_on_screen(&self, center: Pos2, shot: &Shot, peg: PegId, frame: u32, bounds: [f64; 4]) -> Option<[Pos2; 8]> {
        let world = space(shot, self.flat, Some(shot.peg(peg)?.id), Some(peg), frame);
        Some(box_handles(bounds).map(|([x, y], _)| {
            let at = world.apply(Point::new(x, y));
            self.view.to_screen(center, [at.x, at.y])
        }))
    }

    /// The path of an animated peg on screen: where its pivot is on each frame from its first
    /// position keyframe to its last, and whether that frame has one. What is above the peg is
    /// taken as it is on `frame`.
    pub(super) fn peg_path(&self, center: Pos2, shot: &Shot, peg: &Peg, frame: u32) -> Vec<(u32, Pos2, bool)> {
        let track = &peg.animation.position;
        let (Some(first), Some(last)) = (track.keys().first(), track.keys().last()) else { return Vec::new() };
        let (above, [px, py]) = (peg_space(shot, self.flat, peg, frame), peg.transform.pivot);
        let on_screen = |at: u32| {
            let [x, y] = track.at(at, true)?;
            let p = above.apply(Point::new(x + px, y + py));
            Some((at, self.view.to_screen(center, [p.x, p.y]), track.key(at).is_some()))
        };
        (first.frame..=last.frame.min(first.frame.saturating_add(PATH_FRAMES))).filter_map(on_screen).collect()
    }

    /// The position keyframes of `peg` whose path handles are shown and taken: the one on
    /// `frame`, then those picked on the timeline, which a click on a square picks without
    /// going to its frame.
    pub(super) fn bent_keys(&self, peg: &Peg, frame: u32) -> Vec<u32> {
        let picked = self.input.picked_path_keys.iter().filter(|(of, _)| *of == peg.id).map(|(_, key)| *key);
        let mut keys: Vec<u32> = std::iter::once(frame).chain(picked).filter(|key| peg.animation.position.key(*key).is_some()).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// Where the position keyframe on `frame` and the two handles of the path there are on
    /// screen: the key, the handle the path arrives by, the one it leaves by.
    pub(super) fn bend_handles(&self, center: Pos2, shot: &Shot, peg: &Peg, frame: u32) -> Option<(Pos2, Pos2, Pos2)> {
        let (key, bend) = (peg.animation.position.key(frame)?, peg.animation.position.handles(frame)?);
        let (above, [px, py]) = (peg_space(shot, self.flat, peg, frame), peg.transform.pivot);
        let on_screen = |[dx, dy]: [f64; 2]| {
            let p = above.apply(Point::new(key.value[0] + px + dx, key.value[1] + py + dy));
            self.view.to_screen(center, [p.x, p.y])
        };
        Some((on_screen([0.0, 0.0]), on_screen(bend.into), on_screen(bend.out)))
    }

    /// Where a pivot dragged from `from`, in the peg's own space, by `by` on screen, is caught
    /// on the Transform tool's box: on a corner, the middle of a side or the box's middle, when
    /// it is let go near one.
    fn caught_on_box(&self, center: Pos2, shot: &Shot, peg: PegId, frame: u32, from: [f64; 2], by: egui::Vec2) -> Option<[f64; 2]> {
        let (_, bounds) = self.scale_box.filter(|(of, _)| *of == peg)?;
        let world = space(shot, self.flat, Some(peg), Some(peg), frame);
        let on_screen = |[x, y]: [f64; 2]| {
            let at = world.apply(Point::new(x, y));
            self.view.to_screen(center, [at.x, at.y])
        };
        let moved = on_screen(from) + by;
        let middle = [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0];
        let catches = box_handles(bounds).map(|(at, _)| at).into_iter().chain([middle]);
        let caught = catches.map(|at| (at, (on_screen(at) - moved).length())).filter(|(_, off)| *off <= HANDLE_REACH).min_by(|a, b| a.1.total_cmp(&b.1));
        caught.map(|(at, _)| at)
    }

    /// The Transform tool: dragging moves the peg, dragging just outside a corner of its box
    /// turns it about its pivot (or its round handle, where it has no box), and dragging a handle of the box round what it carries scales it about its pivot:
    /// both ways alike if `even`, or else a corner each way by its own and a side one way.
    /// On an animated peg's path, dragging a keyframe's square moves that keyframe,
    /// clicking it goes to its frame, and dragging a handle of the keyframe under the playhead
    /// bends the path: the other handle swings round with it, unless Alt is held.
    /// The peg is changed on `frame`: where the value has keyframes, that makes a key there.
    /// With `spot`, the tool has a temporary pivot of its own: dragged from where the pivot is
    /// shown, or from anywhere while `pivoting`, and turned and scaled about in place of the
    /// peg's. With `squash`, a side handle keeps the area: the other way shrinks as it grows.
    pub(super) fn peg_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: &Shot,
        peg: Option<PegId>,
        frame: u32,
        panning: bool,
        even: bool,
        pivoting: bool,
        spot: bool,
        squash: bool,
    ) -> Option<(&'static str, Value)> {
        let center = response.rect.center();
        let Some(peg) = peg.and_then(|id| shot.peg(id)) else {
            (self.peg_drag, self.hover_handle) = (None, None);
            return None;
        };
        // The pointer says what a press would do: a turn just outside a corner of the box, a
        // skew along a side; and goes on saying it while that is dragged.
        self.hover_handle = match self.peg_drag.map(|drag| drag.grab) {
            Some(Grab::Rotate) => Some(Handle::Rotate),
            Some(Grab::Skew { side, .. }) => Some(Handle::Skew(side)),
            Some(_) => None,
            None => response.hover_pos().filter(|_| !panning && !pivoting).and_then(|pos| {
                let (handle, bounds) = self.box_edge(center, shot, peg.id, frame, pos)?;
                if let (Handle::Rotate, Some(on_screen)) = (handle, self.box_on_screen(center, shot, peg.id, frame, bounds)) {
                    self.turn_facing = facing(&[on_screen[0], on_screen[1], on_screen[2], on_screen[3]], pos, None);
                }
                Some(handle)
            }),
        };
        set_handle_cursor(ui.ctx(), self.hover_handle);
        if !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let pos = response.interact_pointer_pos()?;
            let (pivot, handle) = self.peg_handles(center, &self.posed(shot), peg.id, frame)?;
            if self.peg_drag.is_none() {
                // The press: on a handle of the path, the round handle, a keyframe's square, or
                // anywhere else, which moves the peg.
                let near = |at: Pos2| (at - pos).length() <= HANDLE_REACH;
                let paths = peg.animation.position.keys().len() > 1;
                let bend = self.bent_keys(peg, frame).into_iter().filter(|_| paths).find_map(|at| {
                    let (key, into, out) = self.bend_handles(center, shot, peg, at)?;
                    let on = |end: Pos2| near(end) && (end - key).length() > 1.0;
                    Some((at, on(out).then_some(true).or(on(into).then_some(false))?))
                });
                let key = || self.peg_path(center, shot, peg, frame).into_iter().find(|(_, at, key)| *key && near(*at)).map(|(frame, ..)| frame);
                // An in-between's dot, on a way that moves, where no keyframe's square is.
                let track = &peg.animation.position;
                let tween = || {
                    let (at, ..) = self.peg_path(center, shot, peg, frame).into_iter().find(|(_, at, key)| !*key && near(*at))?;
                    let from = track.keys().iter().rev().find(|key| key.frame < at)?;
                    (from.out != iskra_model::Interp::Hold && track.spacing(from.frame).is_some()).then_some(Grab::Tween { key: from.frame, frame: at })
                };
                // A handle of the box, where no keyframe's square is.
                let scale = || {
                    let bounds = self.scale_box.filter(|(of, _)| *of == peg.id)?.1;
                    // The nearest, where a narrow box has its handles close together.
                    let reach = |at: &Pos2| (*at - pos).length();
                    let on_screen = self.box_on_screen(center, shot, peg.id, frame, bounds)?;
                    let at = (0..8).filter(|at| near(on_screen[*at])).min_by(|a, b| reach(&on_screen[*a]).total_cmp(&reach(&on_screen[*b])))?;
                    let (handle, ways) = box_handles(bounds)[at];
                    Some(Grab::Scale { handle, ways })
                };
                // Just outside a corner of the box, a turn; on a side between its handles, a skew.
                let edge = || match self.box_edge(center, shot, peg.id, frame, pos)? {
                    (Handle::Rotate, _) => Some(Grab::Rotate),
                    (Handle::Skew(side), bounds) => Some(Grab::Skew { side, bounds }),
                    _ => None,
                };
                let grab = match bend {
                    // With a temporary pivot, that is what is moved, from where it is shown.
                    _ if spot && (pivoting || near(pivot)) => Grab::Spot,
                    // Set to move the pivot, the tool does that wherever it is pressed.
                    _ if pivoting => Grab::Pivot,
                    Some((frame, out)) => Grab::Bend { frame, out },
                    None if near(handle) && self.round_handle(Some(peg.id)) => Grab::Rotate,
                    None => key().map(Grab::Key).or_else(tween).or_else(scale).or_else(edge).unwrap_or(Grab::Move),
                };
                if let Grab::Tween { key, .. } = grab {
                    let spacing = track.spacing(key).unwrap_or_default();
                    self.tween = Some((spacing.clone(), spacing));
                }
                // Taken by the round handle, the curved arrow bulges the way the handle is from the pivot.
                if grab == Grab::Rotate && near(handle) {
                    self.turn_facing = (handle - pivot).angle();
                }
                let mut pose = peg.transform_at(frame);
                if let Grab::Key(at) = grab {
                    pose.position = peg.animation.position.key(at).map_or(pose.position, |key| key.value);
                }
                // Of the keyframe whose handle it is, which may be a picked one off this frame.
                let keyed = if let Grab::Bend { frame, .. } = grab { frame } else { frame };
                let mut bend = peg.animation.position.handles(keyed).unwrap_or_default();
                // A corner shows handles to pull it into a curve by, though it has none: the one
                // that is not pulled stays at nothing.
                let corner = peg.animation.position.key(keyed).is_some_and(|key| key.bend == Some(Bend::default()));
                match grab {
                    Grab::Bend { out: true, .. } if corner => bend.into = [0.0, 0.0],
                    Grab::Bend { out: false, .. } if corner => bend.out = [0.0, 0.0],
                    _ => {}
                }
                // The other pegs in hand go along when the peg is moved, turned or scaled.
                let together = matches!(grab, Grab::Move | Grab::Rotate | Grab::Scale { .. });
                let others = self.input.with_pegs.iter().filter(|other| together && **other != peg.id).filter_map(|other| shot.peg(*other));
                self.peg_along = others.map(|other| (other.id, other.transform_at(frame), other.transform_at(frame))).collect();
                let (start, last, moved) = (pos, pos, false);
                let about = self.temp_pivot.filter(|(of, _)| spot && *of == peg.id).map(|(_, at)| at);
                self.peg_drag =
                    Some(PegDrag { peg: peg.id, grab, frame, start, last, moved, from: pose, now: pose, bend_from: bend, bend, corner, about, axis: None });
            }
            let mut drag = self.peg_drag?;
            drag.moved |= (pos - drag.start).length() >= CLICK_SLOP;
            // What is above the peg says which way its own axes point in the scene.
            let keyed = self.peg_drag.as_ref().and_then(|drag| if let Grab::Bend { frame, .. } = drag.grab { Some(frame) } else { None });
            let above = peg_space(shot, self.flat, peg, keyed.unwrap_or(frame));
            let in_peg_space = |at: Pos2| {
                let [x, y] = self.view.to_scene(center, at);
                above.inverse().map(|back| back.apply(Point::new(x, y)))
            };
            match drag.grab {
                Grab::Rotate => {
                    // How far the pointer went round the pivot since the last frame: added up, so
                    // a drag can go round more than once.
                    let (from, to) = (drag.last - pivot, pos - pivot);
                    let turned = f64::from(to.y.atan2(to.x) - from.y.atan2(from.x)).to_degrees();
                    let turned = (turned + 180.0).rem_euclid(360.0) - 180.0;
                    // Under a mirrored peg, clockwise on screen is the other way round for this one.
                    drag.now.rotation += turned * above.determinant().signum();
                }
                Grab::Pivot => {
                    // How far the pointer went in the peg's own space, as it was before the
                    // drag: the pivot goes as far, and the peg is moved back by what that
                    // would move what it carries, which is how far its turn and its scale
                    // take the pivot's step from where the step itself goes.
                    let own = space(shot, self.flat, Some(peg.id), Some(peg.id), frame).inverse();
                    let own = |at: Pos2| {
                        let [x, y] = self.view.to_scene(center, at);
                        own.map(|back| back.apply(Point::new(x, y)))
                    };
                    if let (Some(from), Some(to)) = (own(drag.start), own(pos)) {
                        let mut by = [to.x - from.x, to.y - from.y];
                        // Near a corner of the box, the middle of a side or the box's middle,
                        // the pivot is caught there.
                        if let Some(at) = self.caught_on_box(center, shot, peg.id, frame, drag.from.pivot, pos - drag.start) {
                            by = [at[0] - drag.from.pivot[0], at[1] - drag.from.pivot[1]];
                        }
                        drag.now = pivot_moved(drag.from, by);
                    }
                }
                Grab::Spot => {
                    // As the pivot is moved, and caught as it is, but nothing else changes.
                    let own = space(shot, self.flat, Some(peg.id), Some(peg.id), frame).inverse();
                    let own = |at: Pos2| {
                        let [x, y] = self.view.to_scene(center, at);
                        own.map(|back| back.apply(Point::new(x, y)))
                    };
                    if let (Some(from), Some(to)) = (own(drag.start), own(pos)) {
                        let was = drag.about.unwrap_or(drag.from.pivot);
                        let at = self.caught_on_box(center, shot, peg.id, frame, was, pos - drag.start);
                        self.temp_pivot = Some((peg.id, at.unwrap_or([was[0] + to.x - from.x, was[1] + to.y - from.y])));
                    }
                }
                Grab::Scale { handle, ways } => {
                    // Where the handle was pulled to, in the peg's own space as it was before
                    // the drag: the scale is by as much as that is further from the pivot.
                    let own = space(shot, self.flat, Some(peg.id), Some(peg.id), frame).inverse();
                    let own = |at: Pos2| {
                        let [x, y] = self.view.to_scene(center, at);
                        own.map(|back| back.apply(Point::new(x, y)))
                    };
                    if let (Some(from), Some(to)) = (own(drag.start), own(pos)) {
                        let pivot = drag.about.unwrap_or(drag.from.pivot);
                        let reach = [handle[0] - pivot[0], handle[1] - pivot[1]];
                        let pulled = [reach[0] + to.x - from.x, reach[1] + to.y - from.y];
                        // A way the handle is not out from the pivot in can't be scaled by it.
                        let by = |way: usize| if ways[way] && reach[way].abs() > 1e-6 { pulled[way] / reach[way] } else { 1.0 };
                        let by = match (even, ways) {
                            // Squashed and stretched, the other way goes by as much the other way.
                            _ if squash && ways == [true, false] => [by(0), 1.0 / by(0).abs().max(1e-6)],
                            _ if squash && ways == [false, true] => [1.0 / by(1).abs().max(1e-6), by(1)],
                            (false, _) => [by(0), by(1)],
                            // A corner goes out and in along the line from the pivot to it.
                            (true, [true, true]) => {
                                let along = (pulled[0] * reach[0] + pulled[1] * reach[1]) / (reach[0] * reach[0] + reach[1] * reach[1]).max(1e-12);
                                [along, along]
                            }
                            (true, [true, _]) => [by(0), by(0)],
                            (true, _) => [by(1), by(1)],
                        };
                        // Never to nothing, where there would be no drawing to take hold of.
                        let kept = |scale: f64| scale.abs().clamp(0.01, 100.0).copysign(scale);
                        drag.now.scale = [kept(drag.from.scale[0] * by[0]), kept(drag.from.scale[1] * by[1])];
                    }
                }
                Grab::Skew { side, bounds: [x0, y0, x1, y1] } => {
                    // How far the side was slid along itself, in the peg's own space as it was
                    // before the drag, against how far the side is from the pivot across itself.
                    let own = space(shot, self.flat, Some(peg.id), Some(peg.id), frame).inverse();
                    let own = |at: Pos2| {
                        let [x, y] = self.view.to_scene(center, at);
                        own.map(|back| back.apply(Point::new(x, y)))
                    };
                    if let (Some(from), Some(to)) = (own(drag.start), own(pos)) {
                        let pivot = drag.about.unwrap_or(drag.from.pivot);
                        // The top and the bottom slide across, the right and the left up and down.
                        let (reach, slid) = match side {
                            0 => (y0 - pivot[1], to.x - from.x),
                            2 => (y1 - pivot[1], to.x - from.x),
                            1 => (x1 - pivot[0], to.y - from.y),
                            _ => (x0 - pivot[0], to.y - from.y),
                        };
                        if reach.abs() > 1e-6 {
                            let k = slid / reach;
                            let shear = if side % 2 == 0 { Affine { m: [1.0, 0.0, k, 1.0, 0.0, 0.0] } } else { Affine { m: [1.0, k, 0.0, 1.0, 0.0, 0.0] } };
                            let linear = Transform { position: [0.0, 0.0], pivot: [0.0, 0.0], ..drag.from }.matrix().mul(&shear);
                            (drag.now.rotation, drag.now.skew, drag.now.scale) = turn_skew_scale(&linear, &drag.from);
                        }
                    }
                }
                Grab::Move | Grab::Key(_) => {
                    // With Shift, the move goes only across or only up and down the screen,
                    // the way the pointer went more once the drag began.
                    let mut pos = pos;
                    if ui.input(|i| i.modifiers.shift) && drag.moved {
                        let went = pos - drag.start;
                        let axis = *drag.axis.get_or_insert(usize::from(went.y.abs() > went.x.abs()));
                        pos = if axis == 0 { Pos2::new(pos.x, drag.start.y) } else { Pos2::new(drag.start.x, pos.y) };
                    }
                    if let (Some(from), Some(to)) = (in_peg_space(drag.start), in_peg_space(pos)) {
                        drag.now.position = [drag.from.position[0] + to.x - from.x, drag.from.position[1] + to.y - from.y];
                    }
                }
                Grab::Tween { key, frame: at } => {
                    // How far along the way the point of it nearest the pointer is: the way
                    // as a steady one would go, every frame between the keys at the same part.
                    if let (Some(to), Some((was, now))) = (in_peg_space(pos), self.tween.as_mut()) {
                        let track = &peg.animation.position;
                        let [px, py] = peg.transform.pivot;
                        let place = |part: f64| {
                            let mut steady = track.clone();
                            steady.set_chart(key, &vec![part; was.len()]);
                            steady.at(at, true).map(|[x, y]| [x + px, y + py])
                        };
                        const STEPS: usize = 64;
                        let way: Vec<(f64, [f64; 2])> =
                            (0..=STEPS).filter_map(|step| Some((step as f64 / STEPS as f64, place(step as f64 / STEPS as f64)?))).collect();
                        let nearest = way
                            .windows(2)
                            .map(|pair| {
                                let ((p0, [x0, y0]), (p1, [x1, y1])) = (pair[0], pair[1]);
                                let (dx, dy) = (x1 - x0, y1 - y0);
                                let along = (((to.x - x0) * dx + (to.y - y0) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                                let off = (x0 + along * dx - to.x).hypot(y0 + along * dy - to.y);
                                (off, p0 + along * (p1 - p0))
                            })
                            .min_by(|a, b| a.0.total_cmp(&b.0));
                        if let Some((_, part)) = nearest {
                            let line = (at - key - 1) as usize;
                            *now = iskra_model::squash(was, line, part, self.input.breakdowns.rule_now(ui), self.input.breakdowns.other_side);
                        }
                    }
                }
                Grab::Bend { out, .. } => {
                    if let (Some(from), Some(to)) = (in_peg_space(drag.start), in_peg_space(pos)) {
                        let (held, other) = if out { (drag.bend_from.out, drag.bend_from.into) } else { (drag.bend_from.into, drag.bend_from.out) };
                        let held = [held[0] + to.x - from.x, held[1] + to.y - from.y];
                        // The other handle keeps its length and points the opposite way, so the
                        // path stays smooth through the key. With Alt it stays where it is, which
                        // breaks the path there, and at a corner it stays at nothing.
                        let (length, reach) = (held[0].hypot(held[1]), other[0].hypot(other[1]));
                        let stays = drag.corner || ui.input(|i| i.modifiers.alt) || length < 1e-9;
                        let swung = if stays { other } else { [-held[0] / length * reach, -held[1] / length * reach] };
                        drag.bend = if out { Bend { into: swung, out: held } } else { Bend { into: held, out: swung } };
                    }
                }
            }
            // Turned or scaled about the temporary pivot, the peg is moved by as much as keeps
            // that point where it was.
            if let (Some(about), Grab::Rotate | Grab::Scale { .. } | Grab::Skew { .. }) = (drag.about, drag.grab) {
                let kept = Transform { position: drag.from.position, ..drag.now };
                let (was, is) = (drag.from.matrix().apply(Point::new(about[0], about[1])), kept.matrix().apply(Point::new(about[0], about[1])));
                drag.now.position = [drag.from.position[0] + was.x - is.x, drag.from.position[1] + was.y - is.y];
            }
            drag.last = pos;
            self.peg_drag = Some(drag);
            // The pegs that go along: moved as far in the scene, and turned and scaled about
            // the pivot of the one that is dragged, as one thing with it.
            let (from, now, grab) = (drag.from, drag.now, drag.grab);
            let [cx, cy] = drag.about.unwrap_or(from.pivot);
            let centre = above.apply(from.matrix().apply(Point::new(cx, cy)));
            // Of a step in the scene, what the drag makes: for a move the same step and the
            // move added, for a turn the step turned, for a scale the step scaled along the
            // peg's own axes.
            let turn = ((now.rotation - from.rotation) * above.determinant().signum()).to_radians();
            let by = [0, 1].map(|way| if from.scale[way].abs() > 1e-9 { now.scale[way] / from.scale[way] } else { 1.0 });
            let axes = above.mul(&Transform { position: [0.0, 0.0], pivot: [0.0, 0.0], scale: [1.0, 1.0], ..from }.matrix());
            // A turn or a scale moves the peg only to keep a temporary pivot still: the turn
            // about it takes the others along already.
            let moved = match grab {
                Grab::Rotate | Grab::Scale { .. } | Grab::Skew { .. } => [0.0, 0.0],
                _ => linear(&above, [now.position[0] - from.position[0], now.position[1] - from.position[1]]),
            };
            let carried = |step: [f64; 2]| -> [f64; 2] {
                match grab {
                    Grab::Rotate => [step[0] * turn.cos() - step[1] * turn.sin(), step[0] * turn.sin() + step[1] * turn.cos()],
                    Grab::Scale { .. } => match axes.inverse() {
                        Some(back) => {
                            let own = linear(&back, step);
                            linear(&axes, [own[0] * by[0], own[1] * by[1]])
                        }
                        None => step,
                    },
                    _ => step,
                }
            };
            for (id, was, is) in &mut self.peg_along {
                let Some(other) = shot.peg(*id) else { continue };
                let over = peg_space(shot, self.flat, other, frame);
                let Some(back) = over.inverse() else { continue };
                // Where its pivot is in the scene, and where the drag takes that.
                let pivot = over.apply(Point::new(was.position[0] + was.pivot[0], was.position[1] + was.pivot[1]));
                let step = carried([pivot.x - centre.x, pivot.y - centre.y]);
                let to = back.apply(Point::new(centre.x + step[0] + moved[0], centre.y + step[1] + moved[1]));
                is.position = [to.x - was.pivot[0], to.y - was.pivot[1]];
                match grab {
                    Grab::Rotate => is.rotation = was.rotation + turn.to_degrees() * over.determinant().signum(),
                    Grab::Scale { .. } => is.scale = [was.scale[0] * by[0], was.scale[1] * by[1]],
                    _ => {}
                }
            }
            return None;
        }
        let drag = self.peg_drag.take()?;
        // Shown where it was let go for the one frame until the command is run, with what
        // went along, so that nothing springs back for a moment.
        let along = self.peg_along.clone();
        if drag.grab == Grab::Spot {
            return None;
        }
        if drag.moved {
            self.peg_held = Some(drag);
        } else {
            self.peg_along.clear();
        }
        let at = |frame: u32| json!({ "peg": drag.peg.0, "frame": frame });
        let (command, mut params) = match drag.grab {
            // A click on a keyframe's square picks it, and the playhead stays.
            Grab::Key(key) if !drag.moved => {
                self.output.path_key = Some((drag.peg, key));
                return None;
            }
            _ if !drag.moved => return None,
            Grab::Rotate | Grab::Pivot | Grab::Scale { .. } | Grab::Skew { .. } | Grab::Move | Grab::Spot => ("peg.setTransform", at(frame)),
            // An in-between slid along the path times the way of the position from its key.
            Grab::Tween { key, .. } => {
                let to = peg.animation.position.keys().iter().map(|key| key.frame).find(|at| *at > key)?;
                let spacing = self.tween.as_ref().map(|(_, now)| now.clone())?;
                let owner = json!({ "peg": drag.peg.0 });
                return Some(("keys.chart", json!({ "owner": owner, "value": "position", "from": key, "to": to, "spacing": spacing })));
            }
            // A keyframe's square that is dragged is that key moved, whatever the Animate
            // switch says: saying nothing here keeps the app from adding its say.
            Grab::Key(key) => ("peg.setTransform", json!({ "peg": drag.peg.0, "frame": key, "animate": null })),
            Grab::Bend { frame, .. } => ("peg.setBend", at(frame)),
        };
        let sent = Sent::of(&drag);
        let values = [("position", sent.position.map(|v| json!(v))), ("rotation", sent.rotation.map(|v| json!(v))), ("scale", sent.scale.map(|v| json!(v)))];
        let values = values.into_iter().chain([("skew", sent.skew.map(|v| json!(v))), ("pivot", sent.pivot.map(|v| json!(v)))]);
        for (key, value) in values.filter_map(|(key, value)| Some((key, value?))) {
            params[key] = value;
        }
        if let Grab::Bend { .. } = drag.grab {
            (params["into"], params["out"]) = (json!(drag.bend.into), json!(drag.bend.out));
        }
        // With pegs that went along, it is one step of them all.
        if !along.is_empty() {
            let mut commands = vec![json!({ "id": command, "params": params })];
            for (id, _, now) in along {
                let mut params = json!({ "peg": id.0, "frame": frame, "position": now.position });
                match drag.grab {
                    Grab::Rotate => params["rotation"] = json!(now.rotation),
                    Grab::Scale { .. } => params["scale"] = json!(now.scale),
                    _ => {}
                }
                commands.push(json!({ "id": "peg.setTransform", "params": params }));
            }
            let title = match drag.grab {
                Grab::Rotate => "Turn Pegs",
                Grab::Scale { .. } => "Scale Pegs",
                _ => "Move Pegs",
            };
            return Some(("edit.batch", json!({ "commands": commands, "title": title })));
        }
        Some((command, params))
    }

    /// Where a point of the camera's frame, in the frame's units from its middle, is on the
    /// screen: as the view has it through the camera, and in the flat view where the camera
    /// sees it on the plane at depth 0.
    pub(super) fn frame_point(&self, center: Pos2, shot: &Shot, frame: u32, [x, y]: [f64; 2]) -> Option<Pos2> {
        if !self.flat {
            return Some(self.view.to_screen(center, [x, y]));
        }
        let at = shot.seen(0.0, frame)?.inverse()?.apply(Point::new(x, y));
        Some(self.view.to_screen(center, [at.x, at.y]))
    }

    /// The Camera tool's frame: a corner of the camera's frame dragged makes the frame
    /// smaller or larger, which zooms the camera in or out, and the corner across from it
    /// stays, so the camera moves too, to look at the middle of what the frame holds. With
    /// Alt, or while the camera has no peg to move it, the frame keeps its middle. `None`
    /// when the pen is not on a corner; `Some` while one is dragged, with the command that
    /// zooms and moves the camera, as one step, when it is let go.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: &Shot,
        peg: Option<PegId>,
        frame: u32,
        [w, h]: [f64; 2],
        panning: bool,
    ) -> Option<Option<(&'static str, Value)>> {
        let center = response.rect.center();
        let corners = [[-w, -h], [w, -h], [w, h], [-w, h]];
        let seen = shot.seen(0.0, frame)?;
        if !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let pos = response.interact_pointer_pos()?;
            if self.frame_drag.is_none() {
                // Not while the peg itself is dragged, and only from a corner.
                if self.peg_drag.is_some() {
                    return None;
                }
                let near = |corner: &[f64; 2]| self.frame_point(center, shot, frame, *corner).is_some_and(|at| (at - pos).length() <= HANDLE_REACH);
                self.frame_drag = Some(FrameDrag { corner: corners.iter().position(near)?, scale: 1.0, centre: [0.0, 0.0] });
            }
            // The pointer in the frame's units.
            let [x, y] = self.view.to_scene(center, pos);
            let at = if self.flat { seen.apply(Point::new(x, y)) } else { Point::new(x, y) };
            let centred = peg.is_none() || ui.input(|i| i.modifiers.alt);
            let zoom = shot.camera.zoom_at(frame);
            let drag = self.frame_drag.as_mut()?;
            let grabbed = corners[drag.corner];
            let stays = if centred { [0.0, 0.0] } else { [-grabbed[0], -grabbed[1]] };
            // As far along the frame's diagonal as the pointer is, so the frame keeps its shape.
            let across = [grabbed[0] - stays[0], grabbed[1] - stays[1]];
            let along = ((at.x - stays[0]) * across[0] + (at.y - stays[1]) * across[1]) / (across[0] * across[0] + across[1] * across[1]);
            // Within what the zoom can be.
            drag.scale = along.clamp(zoom / 100.0, zoom / 0.01).clamp(0.02, 50.0);
            drag.centre = [stays[0] + across[0] * drag.scale - grabbed[0] * drag.scale, stays[1] + across[1] * drag.scale - grabbed[1] * drag.scale];
            return Some(None);
        }
        let drag = self.frame_drag.take()?;
        if (drag.scale - 1.0).abs() < 1e-3 {
            return Some(None);
        }
        let zoom = (shot.camera.zoom_at(frame) / drag.scale).clamp(0.01, 100.0);
        let mut commands = vec![json!({ "id": "camera.setLens", "params": { "shot": shot.id.0, "frame": frame, "zoom": zoom } })];
        // The camera goes to look at what the frame's new middle was on: by its peg, in the
        // space of what the peg is under.
        let moved = peg.and_then(|id| shot.peg(id)).filter(|_| drag.centre != [0.0, 0.0]).and_then(|peg| {
            let (back, above) = (seen.inverse()?, shot.above(peg, frame).inverse()?);
            let in_parent = |[x, y]: [f64; 2]| above.apply(back.apply(Point::new(x, y)));
            let (from, to, pose) = (in_parent([0.0, 0.0]), in_parent(drag.centre), peg.transform_at(frame));
            Some((peg.id, [pose.position[0] + to.x - from.x, pose.position[1] + to.y - from.y]))
        });
        if let Some((peg, position)) = moved {
            commands.push(json!({ "id": "peg.setTransform", "params": { "peg": peg.0, "frame": frame, "position": position } }));
        }
        Some(Some(("edit.batch", json!({ "commands": commands }))))
    }
}

/// `value` put into a peg's `track`, or its `still` value where it has no keys, as
/// `peg.setTransform` puts it with the Animate switch `animate` on `frame`: a key there, or
/// every key moved alike. What Adjust would move on other frames is not shown.
pub(super) fn preview<V: iskra_model::Animatable>(
    track: &mut iskra_model::Track<V>,
    still: &mut V,
    frame: u32,
    animate: bool,
    spatial: bool,
    value: Option<V>,
) {
    let Some(value) = value else { return };
    match (track.is_empty(), animate) {
        (true, false) => *still = value,
        (_, true) => track.set_adjusting(frame, value, spatial, &[]),
        (false, false) => track.move_all(frame, value, spatial),
    }
}

/// The values of a peg that `now` has otherwise than `was`, its pose on `frame`, put into it as
/// letting go will put them ([`preview`]): its other values, and its keys on other frames, stay.
pub(super) fn preview_pose(peg: &mut Peg, frame: u32, animate: bool, was: &Transform, now: &Transform) {
    let (still, animation) = (&mut peg.transform, &mut peg.animation);
    let pair = |was: [f64; 2], now: [f64; 2]| (was != now).then_some(now);
    let one = |was: f64, now: f64| (was != now).then_some(now);
    preview(&mut animation.position, &mut still.position, frame, animate, true, pair(was.position, now.position));
    preview(&mut animation.rotation, &mut still.rotation, frame, animate, false, one(was.rotation, now.rotation));
    preview(&mut animation.scale, &mut still.scale, frame, animate, false, pair(was.scale, now.scale));
    preview(&mut animation.skew, &mut still.skew, frame, animate, false, one(was.skew, now.skew));
    preview(&mut animation.depth, &mut still.depth, frame, animate, false, one(was.depth, now.depth));
    preview(&mut animation.tilt, &mut still.tilt, frame, animate, false, pair(was.tilt, now.tilt));
    still.pivot = now.pivot;
}

/// A transform with its pivot moved by `by`, in the peg's own space, and its position moved
/// back by what that would move what it carries, which is how far its turn and its scale
/// take the pivot's step from where the step itself goes.
fn pivot_moved(from: Transform, by: [f64; 2]) -> Transform {
    let turned = Transform { position: [0.0, 0.0], pivot: [0.0, 0.0], ..from }.matrix().apply(Point::new(by[0], by[1]));
    let pivot = [from.pivot[0] + by[0], from.pivot[1] + by[1]];
    Transform { pivot, position: [from.position[0] - by[0] + turned.x, from.position[1] - by[1] + turned.y], ..from }
}

/// A step as a transform takes it: what it does to the step from nowhere to `step`, without
/// what it moves everything by.
pub(super) fn linear(by: &Affine, step: [f64; 2]) -> [f64; 2] {
    let (to, from) = (by.apply(Point::new(step[0], step[1])), by.apply(Point::new(0.0, 0.0)));
    [to.x - from.x, to.y - from.y]
}

/// The handles of the Transform tool's box, of its left, top, right and bottom: where each is,
/// and which of the two ways it scales. The corners, clockwise from the top left, then the
/// middles of the sides, from the top's.
/// A peg's turn, skew and scale that give it `linear`, the part of its matrix with no move in
/// it, kept as close to `was` as they can be: mirrored the way it was, and turned by the
/// nearest number of degrees to its turn, so that a key doesn't go a whole turn round.
fn turn_skew_scale(linear: &Affine, was: &Transform) -> (f64, f64, [f64; 2]) {
    let [a, b, c, d, ..] = linear.m;
    // The peg's matrix is its turn, then its skew, then its scale: its own x axis is only
    // turned and scaled.
    let mirrored = if was.scale[0] < 0.0 { -1.0 } else { 1.0 };
    let turn = (mirrored * b).atan2(mirrored * a);
    let (sin, cos) = turn.sin_cos();
    let across = mirrored * a.hypot(b);
    let down = cos * d - sin * c;
    let lean = if down.abs() > 1e-12 { (cos * c + sin * d) / down } else { 0.0 };
    let degrees = turn.to_degrees();
    let rotation = degrees + 360.0 * ((was.rotation - degrees) / 360.0).round();
    // As the box's handles keep it: never to nothing, nor laid flat on a line.
    let kept = |scale: f64| scale.abs().clamp(0.01, 100.0).copysign(scale);
    (rotation, lean.atan().to_degrees().clamp(-MAX_SKEW, MAX_SKEW), [kept(across), kept(down)])
}

fn box_handles([x0, y0, x1, y1]: [f64; 4]) -> [([f64; 2], [bool; 2]); 8] {
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (corner, across, along) = ([true, true], [true, false], [false, true]);
    [
        ([x0, y0], corner),
        ([x1, y0], corner),
        ([x1, y1], corner),
        ([x0, y1], corner),
        ([mx, y0], along),
        ([x1, my], across),
        ([mx, y1], along),
        ([x0, my], across),
    ]
}
