//! The rows the shot under the playhead opens up on the storyboard timeline: its boards' drawings,
//! and the keyframes of what carries and bends them and of its camera.

use egui::{Align2, CursorIcon, FontId, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::Node;
use serde_json::json;

use super::strip::Strip;
use super::{Action, KeyOwner, KeyRow, StoryboardView, keys_of, put_away_keys, row_selected};
use crate::timeline::Row;

impl StoryboardView {
    /// The rows' ground. Every row is lit as on the Animation timeline: the selected one, and
    /// faintly those that are not a layer's or a peg's.
    pub(super) fn paint_rows(&mut self, ui: &egui::Ui, strip: Strip) {
        let Strip { at, open, listed, painter, theme, frame_width, .. } = strip;
        #[cfg(test)]
        self.put_away_marks.clear();
        let Some((shot, clip)) = open else { return };
        let faint = ui.visuals().faint_bg_color;
        let light = |lane: Rect, node: bool, selected: bool| {
            if !node || selected {
                painter.rect_filled(lane, 0.0, if selected { faint } else { faint.gamma_multiply(0.4) });
            }
            painter.hline(lane.x_range(), lane.bottom(), Stroke::new(1.0, theme.border));
        };
        for (at_row, &(row, _)) in listed.iter().enumerate() {
            let lane = strip.lane(&clip, at_row);
            light(lane, matches!(row, Row::Node(_)), row_selected(row, at));
            // A folded row marks where what it puts away has keyframes.
            if !self.folded_keys || !self.folded.contains(&row.key()) || !matches!(row, Row::Node(Node::Peg(_)) | Row::Group(_)) {
                continue;
            }
            for frame in put_away_keys(shot, row).into_iter().filter(|frame| (clip.in_point..clip.out_point).contains(frame)) {
                let middle = strip.column(i64::from(clip.start) + i64::from(frame) - i64::from(clip.in_point)) + frame_width / 2.0;
                let mark = Rect::from_min_max(pos2(middle - 3.0, lane.bottom() - 5.0), pos2(middle + 3.0, lane.bottom() - 2.0));
                painter.rect_filled(mark, 1.0, theme.colour(crate::theme::Role::PutAway));
                #[cfg(test)]
                self.put_away_marks.push((row.key(), frame));
            }
        }
        light(strip.lane(&clip, listed.len()), false, at.camera);
    }

    /// The boards' drawings, each a block where it shows in the film.
    pub(super) fn show_holds(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { at, open, listed, response, painter, theme, frame_width, .. } = strip;
        #[cfg(test)]
        self.hold_handles.clear();
        let Some((shot, clip)) = open else { return };
        let film = |frame: u32| i64::from(clip.start) + i64::from(frame) - i64::from(clip.in_point);
        // As on the Animation timeline: a dragged hold moves the later drawings with Ripple
        // on, and leaves them where they are with it off; Alt held does the other.
        let ripple = self.bar_switches.ripple != ui.input(|i| i.modifiers.alt);
        for (row, &(listed_row, _)) in listed.iter().enumerate() {
            let Row::Node(Node::Layer(layer)) = listed_row else { continue };
            let Some(layer) = shot.layer(layer) else { continue };
            let lane = strip.lane(&clip, row);
            // While a hold of this row is dragged, the row shows what letting go would give.
            let mut exposure = layer.exposure.clone();
            if let Some((_, start, len)) = self.hold_drag.filter(|(of, ..)| *of == layer.id) {
                exposure.set_hold(start, len, ripple);
            }
            // Only the part of each hold that is in the cut.
            for run in exposure.runs().iter().filter(|r| r.start < clip.out_point && r.end() > clip.in_point) {
                let (from, to) = (film(run.start.max(clip.in_point)), film(run.end().min(clip.out_point)));
                let block = Rect::from_min_max(pos2(strip.column(from), lane.top()), pos2(strip.column(to), lane.bottom())).shrink(1.5);
                painter.rect_filled(block, 3.0, crate::timeline::hold_fill(shot, listed_row, row_selected(listed_row, at), &theme));
                let name = layer.drawing(run.drawing).map_or("?", |d| d.name.as_str());
                painter.with_clip_rect(block).text(block.left_center() + vec2(3.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), theme.text);
                // A hold that ends in the cut has a handle on its end: dragged, it holds the
                // drawing longer or shorter.
                let dragged = self.hold_drag.is_some_and(|(of, start, _)| of == layer.id && start == run.start);
                if run.end() > clip.out_point && !dragged {
                    continue;
                }
                let handle = Rect::from_min_max(pos2(block.right() - 5.0, block.top()), block.max);
                #[cfg(test)]
                self.hold_handles.push((layer.id, run.start, handle));
                let grip = ui
                    .interact(handle, response.id.with(("board hold", layer.id.0, run.start)), Sense::drag())
                    .on_hover_cursor(CursorIcon::ResizeHorizontal)
                    .on_hover_text("Drag to hold the drawing longer or shorter. With Ripple the drawings after it move along, without it they stay where they are; Alt does the other");
                if grip.drag_started() {
                    self.hold_drag = Some((layer.id, run.start, run.len));
                }
                let Some(drag) = self.hold_drag.as_mut().filter(|(of, start, _)| *of == layer.id && *start == run.start) else {
                    if grip.hovered() {
                        painter.rect_filled(handle, 2.0, ui.visuals().widgets.hovered.bg_fill);
                    }
                    continue;
                };
                painter.rect_stroke(block, 3.0, Stroke::new(1.5, theme.accent), egui::StrokeKind::Inside);
                if let (Some(pos), Some(press)) = (grip.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
                    // As many frames longer or shorter as the pointer has gone: frames may be
                    // narrower here than the handle, so where it was grabbed doesn't count.
                    let by = ((pos.x - press.x) / frame_width).round() as i64;
                    let held = layer.exposure.run_at(run.start).map_or(run.len, |held| held.len);
                    drag.2 = (i64::from(held) + by).max(1) as u32;
                }
                if grip.drag_stopped() {
                    let (start, len) = (drag.1, drag.2);
                    self.hold_drag = None;
                    if layer.exposure.run_at(start).is_some_and(|before| before.len != len) {
                        actions.push(Action::Run("exposure.setHold", json!({ "layer": layer.id.0, "frame": start, "length": len, "ripple": ripple })));
                    }
                }
            }
        }
    }

    /// The keyframes of the open shot's boards, each on its board's row, of the peg above
    /// it; and under the boards its camera's. At film time: a click goes to one, a drag
    /// moves it to another frame, and its menu eases or removes it.
    pub(super) fn show_keys(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { open, listed, response, painter, frame_width, pulled, shift, .. } = strip;
        #[cfg(test)]
        {
            self.camera_keys.clear();
            self.repeated_marks.clear();
            self.camera_tweens.clear();
            self.breakdown_lines.clear();
            self.board_keys.clear();
            self.bone_keys.clear();
        }
        let Some((shot, clip)) = open else { return };
        let keys = KeyRow { shot, clip, column: &|frame| strip.column(frame), frame_width, pulled, shift, id: response.id };
        for (row, &(listed_row, _)) in listed.iter().enumerate() {
            let Some(owner) = keys_of(listed_row).map(KeyOwner::Of) else { continue };
            let lane = strip.lane(&clip, row);
            self.key_row(ui, painter, &keys, owner, lane, actions);
        }
        let lane = strip.lane(&clip, listed.len());
        self.key_row(ui, painter, &keys, KeyOwner::Camera, lane, actions);
    }
}
