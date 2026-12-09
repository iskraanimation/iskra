//! The Controls panel (POSES.md §4.23.8 step 11): the shot's Pose Controls alone, each in a
//! cell of its own, laid out in their order, to be dragged as in the viewport: every control
//! of the shot, or those of the rig in hand.

use egui::{Color32, Pos2, Sense, Stroke as Outline, vec2};
use iskra_model::{ControlShape, PoseControl, PoseControlId, Shot};
use serde_json::{Value, json};

/// What was done in the panel, for the app to do.
pub enum Action {
    Run(&'static str, Value),
    /// A point being dragged, where it is now; `None` once it is let go.
    Live(Option<(PoseControlId, [f64; 2])>),
}

#[derive(Default)]
pub struct ControlsView {
    /// Only the controls of the rig in hand, not every control of the shot.
    pub rig_only: bool,
    /// The point being dragged, and where.
    dragging: Option<(PoseControlId, [f64; 2])>,
    /// Where each control's cell was last drawn, and its point.
    #[cfg(test)]
    pub cells: Vec<(PoseControlId, egui::Rect, Pos2)>,
}

/// How wide a cell's control is drawn, and the room round it.
const WIDTH: f32 = 150.0;
const ROOM: f32 = 18.0;
const INK: Color32 = Color32::from_rgb(255, 214, 10);

/// How tall a control is drawn, `WIDTH` wide.
fn height(shape: &ControlShape) -> f32 {
    match shape {
        ControlShape::Slider { across: true, .. } | ControlShape::Switch => 0.0,
        ControlShape::Slider { across: false, .. } | ControlShape::Pad => WIDTH,
        ControlShape::Grid { .. } => {
            let [_, high] = shape.bounds();
            WIDTH * (high[1] / high[0].max(1.0)) as f32
        }
    }
}

impl ControlsView {
    /// The controls of `shot` that `shown` lets through, each in its cell.
    pub fn show(&mut self, ui: &mut egui::Ui, shot: Option<&Shot>, shown: impl Fn(&PoseControl) -> bool, frame: u32, animate: bool) -> Vec<Action> {
        let mut actions = Vec::new();
        #[cfg(test)]
        self.cells.clear();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.rig_only, "Rig in hand only").on_hover_text("Only the controls of the rig the selected peg or layer is in");
        });
        ui.separator();
        let Some(shot) = shot else {
            ui.weak("The playhead is on no shot.");
            return actions;
        };
        let controls: Vec<&PoseControl> = shot.controls.iter().map(|control| &**control).filter(|control| !self.rig_only || shown(control)).collect();
        if controls.is_empty() {
            ui.weak(if self.rig_only { "The rig in hand has no pose controls." } else { "The shot has no pose controls: make them in the Poses panel." });
            return actions;
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for control in controls {
                    self.cell(ui, shot, control, frame, animate, &mut actions);
                }
            });
        });
        actions
    }

    fn cell(&mut self, ui: &mut egui::Ui, shot: &Shot, control: &PoseControl, frame: u32, animate: bool, actions: &mut Vec<Action>) {
        let size = vec2(WIDTH + 2.0 * ROOM, height(&control.shape) + 2.0 * ROOM + 16.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect.shrink(2.0), 4.0, ui.visuals().extreme_bg_color);
        painter.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, &control.name, egui::FontId::proportional(12.0), INK);
        let middle = rect.center() + vec2(0.0, 8.0);
        let to = |at: [f64; 2]| {
            let [x, y] = control.shape.local(at, f64::from(WIDTH));
            middle + vec2(x as f32, y as f32)
        };
        let ink = if control.off { INK.gamma_multiply(0.4) } else { INK };
        let line = |from: Pos2, to: Pos2, width: f32| {
            painter.line_segment([from, to], Outline::new(width, ink));
        };
        let [_, high] = control.shape.bounds();
        match &control.shape {
            ControlShape::Slider { .. } => line(to([0.0, 0.0]), to([high[0], 0.0]), 2.0),
            ControlShape::Switch => line(to([0.0, 0.0]), to([1.0, 0.0]), 10.0),
            ControlShape::Grid { .. } => {
                for column in 0..=high[0] as u32 {
                    line(to([f64::from(column), 0.0]), to([f64::from(column), high[1]]), 1.0);
                }
                for row in 0..=high[1] as u32 {
                    line(to([0.0, f64::from(row)]), to([high[0], f64::from(row)]), 1.0);
                }
            }
            ControlShape::Pad => {
                let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(to);
                for side in 0..4 {
                    line(corners[side], corners[(side + 1) % 4], 1.0);
                }
            }
        }
        for pose in &control.poses {
            painter.circle_filled(to(pose.at), 3.0, ink);
        }
        // The point: where it is dragged to, else where it is on the frame.
        let point = match self.dragging {
            Some((id, at)) if id == control.id => at,
            _ => shot.control_point(control, frame),
        };
        let handle = to(point);
        painter.circle(handle, 6.0, Color32::WHITE, Outline::new(2.0, ink));
        #[cfg(test)]
        self.cells.push((control.id, rect, handle));
        // Dragged anywhere in the cell, the point goes there; let go, it is set as in the
        // viewport, keyed with Animate on or where it has keys.
        let id = control.follows.unwrap_or(control.id);
        if (response.dragged() || response.drag_started() || response.clicked())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let local = pos - middle;
            let at = control.shape.from_local([f64::from(local.x), f64::from(local.y)], f64::from(WIDTH));
            self.dragging = Some((control.id, at));
            actions.push(Action::Live(Some((id, at))));
        }
        if (response.drag_stopped() || response.clicked())
            && let Some((_, at)) = self.dragging.take()
        {
            actions.push(Action::Live(None));
            actions.push(Action::Run("control.set", json!({ "control": id.0, "at": at, "frame": frame, "animate": animate })));
        }
    }
}
