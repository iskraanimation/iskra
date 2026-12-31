//! Pose Controls in the viewport (POSES.md §4.23.11 step 3): each shown control drawn over the
//! picture at its places, never rendered, and its point dragged to pose the rig, whose values
//! are keyed on the frame shown as a peg dragged is.

use egui::{Color32, Pos2, Stroke as Outline};
use iskra_drawing::{Affine, Point};
use iskra_model::{ControlPlace, ControlShape, Corner, PoseControl, PoseControlId, Shot};
use serde_json::{Value, json};

use super::{HANDLE_REACH, Viewport, space};

/// The point of a control being dragged: which, by which of its places, and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ControlDrag {
    /// The control whose point it is: the one dragged, or the one that follows.
    pub(super) control: PoseControlId,
    /// The control drawn and grabbed, which takes the point of `control` where it follows it.
    pub(super) drawn: PoseControlId,
    pub(super) place: usize,
    pub(super) at: [f64; 2],
    pub(super) frame: u32,
}

/// A control being moved by its name: which, at which place, where the pen was, and where the
/// place is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ControlMove {
    pub(super) control: PoseControlId,
    pub(super) place: usize,
    from: Pos2,
    pub(super) at: [f64; 2],
}

/// How a control's own units are put on the screen at one of its places.
enum Mapped {
    /// Fixed to the viewport: screen points from this origin.
    Screen(Pos2),
    /// In the scene, or a peg's space: from the place's units to the viewport's scene.
    Scene(Affine),
}

/// The control's colour, and while its poses are edited, another.
const INK: Color32 = Color32::from_rgb(255, 214, 10);
const EDITING: Color32 = Color32::from_rgb(240, 80, 80);
const SHADOW: Color32 = Color32::from_black_alpha(140);

/// The corners of `control`'s shape at `place`, from its middle, in the units of where it is,
/// with room round a slider's line or a switch's bar, so that the box round them has a height
/// to take hold of between its handles.
pub(super) fn outline(control: &PoseControl, place: &ControlPlace) -> [[f64; 2]; 4] {
    let [_, high] = control.shape.bounds();
    let corners = [[0.0, 0.0], [high[0], 0.0], [0.0, high[1]], [high[0], high[1]]].map(|at| control.shape.local(at, place.size));
    let [x0, y0, x1, y1] = corners.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |[x0, y0, x1, y1], [x, y]| {
        [x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y)]
    });
    let margin = place.size * 0.2;
    let ([x0, x1], [y0, y1]) = ([x0.min(x1 - margin), x1.max(x0 + margin)], [y0.min(y1 - margin), y1.max(y0 + margin)]);
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

impl Viewport {
    fn mapped(&self, rect: egui::Rect, shot: &Shot, place: &ControlPlace, frame: u32) -> Mapped {
        match place.corner {
            Some(corner) => {
                let [x, y] = [place.at[0] as f32, place.at[1] as f32];
                Mapped::Screen(match corner {
                    Corner::TopLeft => rect.left_top() + egui::vec2(x, y),
                    Corner::TopRight => rect.right_top() + egui::vec2(-x, y),
                    Corner::BottomLeft => rect.left_bottom() + egui::vec2(x, -y),
                    Corner::BottomRight => rect.right_bottom() + egui::vec2(-x, -y),
                })
            }
            None => Mapped::Scene(space(shot, self.flat, place.peg, place.peg, frame).mul(&Affine::translate(place.at[0], place.at[1]))),
        }
    }

    fn local_to_screen(&self, center: Pos2, mapped: &Mapped, local: [f64; 2]) -> Pos2 {
        match mapped {
            Mapped::Screen(origin) => *origin + egui::vec2(local[0] as f32, local[1] as f32),
            Mapped::Scene(to) => {
                let at = to.apply(Point::new(local[0], local[1]));
                self.view.to_screen(center, [at.x, at.y])
            }
        }
    }

    fn screen_to_local(&self, center: Pos2, mapped: &Mapped, pos: Pos2) -> Option<[f64; 2]> {
        match mapped {
            Mapped::Screen(origin) => Some([f64::from(pos.x - origin.x), f64::from(pos.y - origin.y)]),
            Mapped::Scene(to) => {
                let [x, y] = self.view.to_scene(center, pos);
                let at = to.inverse()?.apply(Point::new(x, y));
                Some([at.x, at.y])
            }
        }
    }

    /// The controls of `shot` that are drawn, each with its places: none on the Storyboard
    /// page.
    fn shown_controls<'a>(&self, shot: &'a Shot) -> impl Iterator<Item = &'a PoseControl> + use<'a> {
        let off = self.input.no_controls;
        shot.controls.iter().map(|control| &**control).filter(move |control| !off && !control.hidden && !control.places.is_empty())
    }

    /// A press on a shown control takes its point there and drags it; letting go keys it on
    /// the frame shown, or sets it on every frame, as the Animate switch has a peg's drag.
    /// `None` while no control has the pen; `Some` while one does, with the command when it
    /// is let go.
    pub(super) fn control_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: &Shot,
        frame: u32,
        panning: bool,
    ) -> Option<Option<(&'static str, Value)>> {
        let (rect, center) = (response.rect, response.rect.center());
        if self.control_drag.is_none() && self.shown_controls(shot).next().is_none() {
            return None;
        }
        let down = !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        if down {
            let pos = response.interact_pointer_pos()?;
            if self.control_drag.is_none() {
                // Only as the press begins, so that a drag that began elsewhere keeps its tool.
                if !ui.input(|i| i.pointer.primary_pressed()) {
                    return None;
                }
                let grabbed = self.control_under(rect, shot, frame, pos, false)?;
                self.control_drag = Some(grabbed);
            }
            let drag = self.control_drag?;
            let drawn = shot.control(drag.drawn)?;
            let place = drawn.places.get(drag.place)?;
            let local = self.screen_to_local(center, &self.mapped(rect, shot, place, frame), pos)?;
            let at = drawn.shape.from_local(local, place.size);
            self.control_drag = Some(ControlDrag { at, frame, ..drag });
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return Some(None);
        }
        let drag = self.control_drag.take()?;
        self.control_held = Some(drag);
        Some(Some(("control.set", json!({ "control": drag.control.0, "at": drag.at, "frame": drag.frame, "animate": self.input.animate }))))
    }

    /// A press on the name of a control fixed to a corner of the viewport takes the control, to
    /// move it from its corner; let go, it is placed there. A control elsewhere is moved by the
    /// peg wired into it. `None` while no name has the pen.
    pub(super) fn control_move_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: &Shot,
        frame: u32,
        panning: bool,
    ) -> Option<Option<(&'static str, Value)>> {
        let center = response.rect.center();
        if let Some(pos) = response.hover_pos()
            && self.control_move.is_none()
            && self.control_labels.iter().any(|(_, _, rect)| rect.contains(pos))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        let down = !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        if down {
            let pos = response.interact_pointer_pos()?;
            if self.control_move.is_none() {
                if !ui.input(|i| i.pointer.primary_pressed()) {
                    return None;
                }
                let (control, place, _) = self.control_labels.iter().rev().find(|(_, _, rect)| rect.contains(pos)).copied()?;
                let at = shot.control(control)?.places.get(place)?.at;
                self.control_move = Some(ControlMove { control, place, from: pos, at });
            }
            let moving = self.control_move?;
            let place = *shot.control(moving.control)?.places.get(moving.place)?;
            let start = shot.control(moving.control)?.places.get(moving.place)?.at;
            // The pen's way, in the units the place is in: the peg's or the scene's, or screen
            // points inward from its corner.
            let by = match place.corner {
                Some(corner) => {
                    let by = pos - moving.from;
                    let x = if matches!(corner, Corner::TopRight | Corner::BottomRight) { -by.x } else { by.x };
                    let y = if matches!(corner, Corner::BottomLeft | Corner::BottomRight) { -by.y } else { by.y };
                    [f64::from(x), f64::from(y)]
                }
                None => {
                    let to = space(shot, self.flat, place.peg, place.peg, frame).inverse()?;
                    let (now, was) = (self.view.to_scene(center, pos), self.view.to_scene(center, moving.from));
                    let (now, was) = (to.apply(Point::new(now[0], now[1])), to.apply(Point::new(was[0], was[1])));
                    [now.x - was.x, now.y - was.y]
                }
            };
            self.control_move = Some(ControlMove { at: [start[0] + by[0], start[1] + by[1]], ..moving });
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return Some(None);
        }
        let moved = self.control_move.take()?;
        self.control_moved = Some(moved);
        Some(Some(("control.place", json!({ "control": moved.control.0, "index": moved.place, "at": moved.at }))))
    }

    /// The control a press at `pos` takes: the last drawn, over the others, whose line, grid
    /// or pad is within reach. Not one the Transform tool's peg carries there, unless it is the
    /// control picked or `all` asks for it: the press is the peg's.
    pub(super) fn control_under(&self, rect: egui::Rect, shot: &Shot, frame: u32, pos: Pos2, all: bool) -> Option<ControlDrag> {
        let center = rect.center();
        let mut found = None;
        for control in self.shown_controls(shot) {
            for (index, place) in control.places.iter().enumerate() {
                let pegs = place.corner.is_none() && self.control_pegs.iter().any(|peg| shot.carried_from(place.peg, peg.0));
                if (pegs && !all && self.input.control_in_hand != Some(control.id)) || shot.locks_node(control.id.0) {
                    continue;
                }
                let mapped = self.mapped(rect, shot, place, frame);
                let Some(local) = self.screen_to_local(center, &mapped, pos) else { continue };
                let at = control.shape.from_local(local, place.size);
                let on = self.local_to_screen(center, &mapped, control.shape.local(at, place.size));
                if (on - pos).length() <= HANDLE_REACH {
                    found = Some(ControlDrag { control: control.follows.unwrap_or(control.id), drawn: control.id, place: index, at, frame });
                }
            }
        }
        found
    }

    /// `shot` with the point being dragged, or just let go of, where the drag has it, and the
    /// rig it holds keyed or set as letting it go will put it.
    pub(super) fn control_posed(&self, shot: &mut Shot) {
        if let Some(moving) = self.control_move.or(self.control_moved)
            && let Some(place) = shot.control_mut(moving.control).and_then(|control| control.places.get_mut(moving.place))
        {
            place.at = moving.at;
        }
        let Some(drag) = self.control_drag.or(self.control_held).or(self.control_live) else { return };
        shot.set_control(drag.control, drag.at, drag.frame, self.input.animate);
    }

    /// Whether a control's point is being dragged, or was just let go of.
    pub(super) fn control_moving(&self, shot: &Shot) -> bool {
        self.control_drag.or(self.control_held).or(self.control_live).is_some_and(|drag| shot.control(drag.control).is_some())
    }

    /// A control's point dragged elsewhere (the Controls panel) on `frame`, to be shown where
    /// it is going; `None` once it is let go.
    pub fn live_control(&mut self, live: Option<(PoseControlId, [f64; 2])>, frame: u32) {
        let was = self.control_live.take();
        self.control_live = live.map(|(control, at)| ControlDrag { control, drawn: control, place: 0, at, frame });
        // The drag let go: shown as it was put until the project has it, as a drag here is.
        if live.is_none() {
            self.control_held = self.control_held.or(was);
        }
    }

    /// Draw every shown control of `shot` at its places, with its point where it is on
    /// `frame`.
    pub(super) fn paint_controls(&mut self, painter: &egui::Painter, rect: egui::Rect, shot: &Shot, frame: u32) {
        let center = rect.center();
        #[cfg(test)]
        self.controls_drawn.clear();
        let mut labels = Vec::new();
        for control in self.shown_controls(shot) {
            let ink = if control.editing.is_some() { EDITING } else { INK };
            let point = shot.control_point(control, frame);
            for (index, place) in control.places.iter().enumerate() {
                let mapped = self.mapped(rect, shot, place, frame);
                let to = |at: [f64; 2]| self.local_to_screen(center, &mapped, control.shape.local(at, place.size));
                let line = |painter: &egui::Painter, from: Pos2, to: Pos2, width: f32, colour: Color32| {
                    painter.line_segment([from, to], Outline::new(width + 2.0, SHADOW));
                    painter.line_segment([from, to], Outline::new(width, colour));
                };
                let [_, high] = control.shape.bounds();
                match &control.shape {
                    ControlShape::Slider { .. } => line(painter, to([0.0, 0.0]), to([high[0], 0.0]), 2.0, ink),
                    ControlShape::Grid { seams, .. } => {
                        for column in 0..=high[0] as u32 {
                            line(painter, to([f64::from(column), 0.0]), to([f64::from(column), high[1]]), 1.0, ink);
                        }
                        for row in 0..=high[1] as u32 {
                            line(painter, to([0.0, f64::from(row)]), to([high[0], f64::from(row)]), 1.0, ink);
                        }
                        // A seam half way between its column and the next, where the poses
                        // change at once.
                        for seam in seams {
                            let x = f64::from(*seam) + 0.5;
                            line(painter, to([x, 0.0]), to([x, high[1]]), 2.0, EDITING);
                        }
                    }
                    // A switch: a bar, lit while on, its point at one end.
                    ControlShape::Switch => {
                        let (from, to) = (to([0.0, 0.0]), to([1.0, 0.0]));
                        let on = point[0] > 0.5;
                        painter.line_segment([from, to], Outline::new(16.0, SHADOW));
                        painter.line_segment([from, to], Outline::new(12.0, if on { ink } else { Color32::from_gray(70) }));
                        let label = if on { "ON" } else { "OFF" };
                        painter.text(to + egui::vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(11.0), ink);
                    }
                    ControlShape::Pad => {
                        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(to);
                        for side in 0..4 {
                            line(painter, corners[side], corners[(side + 1) % 4], 1.0, ink);
                        }
                    }
                }
                // Its places: a dot each, filled where a pose is stored.
                let places: Vec<[f64; 2]> = match control.shape {
                    ControlShape::Pad => control.poses.iter().map(|pose| pose.at).collect(),
                    ControlShape::Switch => Vec::new(),
                    _ => control.shape.places(),
                };
                for at in places {
                    // A drawings control's every stop is one of its group's drawings.
                    let (dot, stored) = (to(at), control.drawings.is_some() || control.pose_at(at).is_some());
                    painter.circle_filled(dot, 4.0, SHADOW);
                    painter.circle(dot, 3.0, if stored { ink } else { Color32::TRANSPARENT }, Outline::new(1.0, ink));
                }
                for pose in control.poses.iter().filter(|pose| !pose.name.is_empty()) {
                    painter.text(to(pose.at) + egui::vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, &pose.name, egui::FontId::proportional(11.0), ink);
                }
                // Its name above it, and its point.
                let top =
                    [[0.0, 0.0], [high[0], 0.0], [0.0, high[1]], [high[0], high[1]]].map(to).into_iter().fold(Pos2::new(f32::MAX, f32::MAX), |a, b| a.min(b));
                let label = painter.text(top - egui::vec2(0.0, 6.0), egui::Align2::LEFT_BOTTOM, &control.name, egui::FontId::proportional(12.0), ink);
                // Fixed to a corner, which no peg moves, it is moved by its name; elsewhere
                // the peg wired into it moves it, as a peg moves any node (POSES.md §4.23.13).
                if place.corner.is_some() {
                    labels.push((control.id, index, label.expand(3.0)));
                }
                let handle = to(point);
                painter.circle_filled(handle, 7.0, SHADOW);
                painter.circle(handle, 6.0, Color32::WHITE, Outline::new(2.0, ink));
                #[cfg(test)]
                self.controls_drawn.push((control.id, handle));
            }
        }
        self.control_labels = labels;
    }
}
