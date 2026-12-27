//! The storyboard timeline's ruler: the seconds, the frames that are kept ready, the stretch that
//! plays, the markers and the shots' retake notes.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use serde_json::json;

use super::strip::Strip;
use super::{Action, RULER_HEIGHT, StoryboardView};
use crate::theme;

/// The seconds: a tick and a number every second.
pub(super) fn paint_seconds(strip: Strip) {
    let Strip { project, response, painter, theme, frames, frame_width, .. } = strip;
    let origin = strip.origin();
    let second = (project.settings.frame_rate.as_f64().round() as u32).max(1);
    // Zoomed far out, only every so many seconds have one, so that the numbers can be read.
    let every = (34.0 / (frame_width * second as f32)).ceil().max(1.0) as usize;
    for (count, frame) in (0..frames).step_by(second as usize).enumerate().filter(|(count, _)| count % every == 0) {
        painter.vline(strip.column(i64::from(frame)), origin.y..=origin.y + RULER_HEIGHT, Stroke::new(1.0, theme.border));
        painter.text(pos2(strip.column(i64::from(frame)) + 3.0, origin.y + 2.0), Align2::LEFT_TOP, format!("{count}s"), theme::mono(10.0), theme.text_muted);
    }
    painter.hline(response.rect.x_range(), origin.y + RULER_HEIGHT, Stroke::new(1.0, theme.border));
}

impl StoryboardView {
    /// A thin line along the foot of the ruler over the frames of the shot in hand that are
    /// kept ready on the card, where its clip has them, as the Animation timeline has it.
    pub(super) fn paint_cached(&mut self, strip: Strip) {
        let Strip { board, painter, theme, .. } = strip;
        let origin = strip.origin();
        #[cfg(test)]
        self.cache_marks.clear();
        let (cached_shot, cached) = &self.cached;
        for clip in board.clips().iter().filter(|clip| Some(clip.shot) == *cached_shot) {
            let mut kept = cached.iter().copied().filter(|frame| (clip.in_point..clip.out_point).contains(frame)).peekable();
            while let Some(first) = kept.next() {
                let mut after = first + 1;
                while kept.next_if_eq(&after).is_some() {
                    after += 1;
                }
                let (from, to) = (clip.start + first - clip.in_point, clip.start + after - clip.in_point);
                painter.hline(
                    strip.column(i64::from(from))..=strip.column(i64::from(to)),
                    origin.y + RULER_HEIGHT - 1.5,
                    Stroke::new(2.0, theme.colour(crate::theme::Role::Cached)),
                );
                #[cfg(test)]
                self.cache_marks.push((from, to));
            }
        }
    }

    /// The stretch that plays, if one is set: a bar along the top of the ruler with an end
    /// at its in point and one at its out point, and what is outside it dimmed.
    pub(super) fn paint_range(&mut self, strip: Strip) {
        let Strip { board, response, painter, theme, .. } = strip;
        let origin = strip.origin();
        #[cfg(test)]
        {
            self.range_ends = None;
        }
        if board.range.is_some() {
            let (first, after) = board.played();
            let (from, to) = (strip.column(i64::from(first)), strip.column(i64::from(after)));
            let whole = response.rect;
            for outside in [Rect::from_min_max(whole.min, pos2(from, whole.max.y)), Rect::from_min_max(pos2(to, whole.min.y), whole.max)] {
                painter.rect_filled(outside, 0.0, Color32::from_black_alpha(70));
            }
            painter.rect_filled(Rect::from_min_max(pos2(from, origin.y), pos2(to, origin.y + 3.0)), 0.0, theme.accent);
            for (x, inwards) in [(from, 5.0), (to, -5.0)] {
                painter.add(egui::Shape::convex_polygon(
                    vec![pos2(x, origin.y), pos2(x + inwards, origin.y), pos2(x, origin.y + 9.0)],
                    theme.accent,
                    Stroke::NONE,
                ));
                painter.vline(x, origin.y..=origin.y + RULER_HEIGHT, Stroke::new(1.0, theme.accent));
            }
            #[cfg(test)]
            {
                self.range_ends = Some((from, to));
            }
        }
    }

    /// The markers: each a flag of its colour on the ruler, with its name. A click goes to
    /// it, a drag moves it, its menu names and colours it and takes it away.
    pub(super) fn show_markers(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { board, response, painter, frame_width, .. } = strip;
        let (origin, rows_top) = (strip.origin(), strip.rows_top());
        #[cfg(test)]
        self.markers.clear();
        for marker in &board.markers {
            let dragged = self.marker_drag.filter(|drag| drag.0 == marker.frame).map_or(0, |drag| drag.1);
            let x = strip.column((i64::from(marker.frame) + dragged).max(0)) + frame_width / 2.0;
            let flag = Rect::from_min_max(pos2(x - 4.0, origin.y), pos2(x + 5.0, origin.y + RULER_HEIGHT));
            #[cfg(test)]
            self.markers.push((marker.frame, flag));
            let [r, g, b] = marker.colour;
            let colour = Color32::from_rgb(r, g, b);
            painter.vline(x, origin.y..=rows_top, Stroke::new(1.0, colour));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x - 4.0, origin.y + 1.0),
                    pos2(x + 5.0, origin.y + 1.0),
                    pos2(x + 5.0, origin.y + 8.0),
                    pos2(x, origin.y + 12.0),
                    pos2(x - 4.0, origin.y + 8.0),
                ],
                colour,
                Stroke::NONE,
            ));
            if !marker.name.is_empty() {
                painter.text(pos2(x + 8.0, origin.y + RULER_HEIGHT - 1.0), Align2::LEFT_BOTTOM, &marker.name, FontId::proportional(10.0), colour);
            }
            let held = ui.interact(flag, response.id.with(("marker", marker.frame)), Sense::click_and_drag());
            let said = if marker.name.is_empty() { "A marker".to_string() } else { marker.name.clone() };
            let held = held.on_hover_text(format!("{said}\nDrag to move it; right-click to name or colour it, or to remove it"));
            if held.clicked() {
                actions.push(Action::Seek(marker.frame));
            }
            if held.drag_started() {
                self.marker_drag = Some((marker.frame, 0));
            }
            if let Some(drag) = self.marker_drag.as_mut().filter(|drag| drag.0 == marker.frame) {
                if let (Some(now), Some(from)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
                    drag.1 = ((now.x - from.x) / frame_width).round() as i64;
                }
                if held.drag_stopped() {
                    let to = (i64::from(marker.frame) + drag.1).max(0);
                    self.marker_drag = None;
                    if to != i64::from(marker.frame) {
                        actions.push(Action::Run("storyboard.setMarker", json!({ "storyboard": board.id.0, "frame": marker.frame, "to": to })));
                    }
                }
            }
            // Closed by a click outside it, not inside: the marker's name is typed in it.
            let menu = egui::Popup::context_menu(&held).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let shown = menu.show(|ui| self.marker_menu(ui, strip, marker, actions));
            if shown.is_none() {
                self.marker_name.take_if(|(frame, _)| *frame == marker.frame);
            }
        }
    }

    fn marker_menu(&mut self, ui: &mut egui::Ui, strip: Strip, marker: &iskra_model::Marker, actions: &mut Vec<Action>) {
        let board = strip.board;
        // Its name, written when the field is left, but by Escape.
        if self.marker_name.as_ref().is_none_or(|(frame, _)| *frame != marker.frame) {
            self.marker_name = Some((marker.frame, marker.name.clone()));
        }
        if let Some((_, name)) = self.marker_name.as_mut() {
            let field = ui.add(egui::TextEdit::singleline(name).hint_text("Name").desired_width(120.0));
            if field.lost_focus() && *name != marker.name && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(Action::Run("storyboard.setMarker", json!({ "storyboard": board.id.0, "frame": marker.frame, "name": name })));
            }
        }
        ui.separator();
        for (name, colour) in iskra_model::MARKER_COLOURS {
            ui.horizontal(|ui| {
                let (swatch, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().rect_filled(swatch, 2.0, Color32::from_rgb(colour[0], colour[1], colour[2]));
                if ui.radio(marker.colour == colour, name).clicked() {
                    actions.push(Action::Run("storyboard.setMarker", json!({ "storyboard": board.id.0, "frame": marker.frame, "colour": colour })));
                    ui.close();
                }
            });
        }
        ui.separator();
        if ui.button("Remove Marker").clicked() {
            actions.push(Action::Run("storyboard.removeMarker", json!({ "storyboard": board.id.0, "frame": marker.frame })));
            ui.close();
        }
    }

    /// The shots' retake notes, as far as they are in the cut: each a band at the ruler's foot
    /// over its frames of the film; a click goes to it.
    pub(super) fn show_notes(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { project, board, response, painter, .. } = strip;
        let origin = strip.origin();
        #[cfg(test)]
        self.note_marks.clear();
        for clip in board.clips() {
            let Some(shot) = project.shot(clip.shot) else { continue };
            for note in &shot.notes {
                let (first, after) = (note.frame.max(clip.in_point), note.end().min(clip.out_point));
                if first >= after {
                    continue;
                }
                let film = |frame: u32| i64::from(clip.start + frame - clip.in_point);
                let band = Rect::from_min_max(
                    pos2(strip.column(film(first)) + 1.0, origin.y + RULER_HEIGHT - 4.0),
                    pos2(strip.column(film(after)) - 1.0, origin.y + RULER_HEIGHT - 1.0),
                );
                #[cfg(test)]
                self.note_marks.push((shot.id, note.id, band));
                if crate::notes::mark(ui, painter, band, response.id.with(("note", shot.id, note.id)), note).clicked() {
                    actions.push(Action::Seek(clip.start + first - clip.in_point));
                }
            }
        }
    }
}
