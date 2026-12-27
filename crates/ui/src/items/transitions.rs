//! The transitions of the storyboard timeline (plan §7.2b).

use egui::{CursorIcon, Rect, Sense, Stroke, pos2};
use iskra_model::Edge;
use serde_json::json;

use super::strip::Strip;
use super::{Action, StoryboardView, TRANSITIONS};

/// How a command names the edge of a clip that a transition is kept on.
fn edge_name(edge: Edge) -> &'static str {
    if edge == Edge::Start { "start" } else { "end" }
}

impl StoryboardView {
    /// Each a band along the foot of the shot track over the
    /// frames it mixes: across its cut, or inside the clip on a free edge. Dragged, it is
    /// longer or shorter; its menu has its kind and takes it away.
    pub(super) fn show_transitions(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { board, response, painter, theme, frame_width, .. } = strip;
        let rows_top = strip.rows_top();
        for lying in board.lying() {
            let (shot, edge) = (lying.transition.shot, lying.transition.edge);
            let across = lying.outgoing.is_some() && lying.incoming.is_some();
            let dragged = self.transition_drag.filter(|drag| (drag.0, drag.1) == (shot, edge)).map_or(0, |drag| drag.2);
            // One across a cut grows to both sides; a fade from the clip's edge inwards.
            let (mut from, mut to) = (i64::from(lying.start), i64::from(lying.end));
            match (across, lying.incoming.is_some()) {
                (true, _) => (from, to) = (from - dragged, to + dragged),
                (false, true) => to += dragged,
                (false, false) => from -= dragged,
            }
            let (from, to) = (from.max(0), to.max(from.max(0) + 1));
            let band = Rect::from_min_max(pos2(strip.column(from), rows_top - 13.0), pos2(strip.column(to), rows_top - 1.0));
            #[cfg(test)]
            self.transitions.push((shot, edge, band));
            let held =
                ui.interact(band, response.id.with(("transition", shot.0, edge as u8)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
            let color = if held.hovered() || dragged != 0 { theme.accent } else { theme.accent.gamma_multiply(0.6) };
            painter.rect_filled(band, 2.0, color.gamma_multiply(0.45));
            // The line of how much of the incoming shot there is: rising, or for a fade out falling.
            let (low, high) = if lying.incoming.is_some() { (band.left_bottom(), band.right_top()) } else { (band.left_top(), band.right_bottom()) };
            painter.line_segment([low, high], Stroke::new(1.5, color));
            let name = TRANSITIONS
                .iter()
                .find(|(kind, _)| serde_json::to_value(lying.transition.kind).ok().as_ref().and_then(|value| value.as_str()) == Some(kind))
                .map_or("", |(_, label)| label);
            let frames = lying.end - lying.start;
            let held = held.on_hover_text(format!("{name}, {frames} frames\nDrag to make it longer or shorter; right-click for its kind, or to remove it"));
            if held.drag_started() {
                self.transition_drag = Some((shot, edge, 0));
            }
            if let Some(drag) = self.transition_drag.as_mut().filter(|drag| (drag.0, drag.1) == (shot, edge)) {
                if let (Some(now), Some(press)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
                    // The way it grows is longer: away from the cut it lies across, or from
                    // the clip's edge inwards.
                    let grows_right = if across { press.x >= band.center().x } else { lying.incoming.is_some() };
                    let outwards = if grows_right { now.x - press.x } else { press.x - now.x };
                    drag.2 = (outwards / frame_width).round() as i64;
                }
                if held.drag_stopped() {
                    let by = if across { 2 * drag.2 } else { drag.2 };
                    let length = (i64::from(lying.transition.length) + by).max(1);
                    self.transition_drag = None;
                    if length != i64::from(lying.transition.length) {
                        let kind = serde_json::to_value(lying.transition.kind).unwrap_or_default();
                        actions
                            .push(Action::Run("storyboard.setTransition", json!({ "shot": shot.0, "edge": edge_name(edge), "kind": kind, "length": length })));
                    }
                }
            }
            // Closed by a click outside it, not inside: its length is typed in it.
            let menu = egui::Popup::context_menu(&held).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            menu.show(|ui| self.transition_menu(ui, &lying, actions));
        }
    }

    fn transition_menu(&mut self, ui: &mut egui::Ui, lying: &iskra_model::Lying, actions: &mut Vec<Action>) {
        let (shot, edge_name) = (lying.transition.shot, edge_name(lying.transition.edge));
        for (kind, label) in TRANSITIONS {
            let is = serde_json::to_value(lying.transition.kind).ok().as_ref().and_then(|value| value.as_str()) == Some(kind);
            if ui.radio(is, label).clicked() {
                let params = json!({ "shot": shot.0, "edge": edge_name, "kind": kind, "length": lying.transition.length });
                actions.push(Action::Run("storyboard.setTransition", params));
                ui.close();
            }
        }
        ui.separator();
        // Its length, typed as a number of frames.
        ui.horizontal(|ui| {
            ui.label("Length");
            let mut length = lying.transition.length;
            let typed = ui.add(egui::DragValue::new(&mut length).range(1..=9999).speed(0.0).suffix(" frames"));
            #[cfg(test)]
            {
                self.length_field = Some(typed.rect);
            }
            if typed.changed() && length != lying.transition.length {
                let kind = serde_json::to_value(lying.transition.kind).unwrap_or_default();
                actions.push(Action::Run("storyboard.setTransition", json!({ "shot": shot.0, "edge": edge_name, "kind": kind, "length": length })));
            }
        });
        if ui.button("Remove Transition").clicked() {
            actions.push(Action::Run("storyboard.removeTransition", json!({ "shot": shot.0, "edge": edge_name })));
            ui.close();
        }
    }
}
