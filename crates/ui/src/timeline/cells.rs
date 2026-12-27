//! The cells beside the names as one frame of the window has them: where the frames, the rows and
//! the ruler are. And what is done to all of them: scrolled, zoomed, dimmed.

use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use iskra_model::{LayerId, Shot};

use super::{Action, CELL_RANGE, ROW_HEIGHT, RULER_HEIGHT, Row, SOUND_HEIGHT, Timeline, frame_at};
use crate::theme::Theme;

/// The cells of a shot, for what is drawn on them and done to them.
#[derive(Clone, Copy)]
pub(super) struct Cells<'a> {
    pub shot: &'a Shot,
    /// The rows, top first, each with how far in it is.
    pub rows: &'a [(Row, usize)],
    /// The current frame.
    pub frame: u32,
    pub response: &'a egui::Response,
    pub painter: &'a egui::Painter,
    pub theme: Theme,
    /// How wide a frame's cell is, and all that are shown: those of the shot, or up to `reach`
    /// where something lies past its end.
    pub cw: f32,
    pub width: f32,
    pub reach: u32,
    /// How large all of it is, with the room after the last frame and the sound's rows.
    pub size: Vec2,
    /// How far down the rows are scrolled.
    pub scroll: f32,
}

impl Cells<'_> {
    pub(super) fn origin(&self) -> Pos2 {
        self.response.rect.min
    }

    /// The left edge of a frame.
    pub(super) fn column(&self, f: u32) -> f32 {
        self.origin().x + self.cw * f as f32
    }

    /// The frame at `x`.
    pub(super) fn frame_at(&self, x: f32) -> u32 {
        frame_at(x - self.origin().x, self.shot, self.cw)
    }

    pub(super) fn row_top(&self, row: usize) -> f32 {
        self.origin().y + RULER_HEIGHT + ROW_HEIGHT * row as f32
    }

    /// The ruler stays at the top of what is seen while the rows scroll under it.
    pub(super) fn top(&self) -> f32 {
        self.origin().y + self.scroll
    }

    /// Where the rows are drawn and pressed: only below the ruler.
    pub(super) fn below(&self) -> Rect {
        Rect::everything_below(self.top() + RULER_HEIGHT)
    }

    pub(super) fn row_at(&self, pos: Pos2) -> Option<Row> {
        let row = Some(((pos.y - self.row_top(0)) / ROW_HEIGHT).floor()).filter(|row| *row >= 0.0 && self.below().contains(pos));
        row.and_then(|row| self.rows.get(row as usize)).map(|(row, _)| *row)
    }

    /// Whether a layer is a board that is locked here: none of its frames is picked or changed
    /// until it is opened.
    pub(super) fn locked(&self, layer: LayerId) -> bool {
        self.shot.is_board(layer) && !self.shot.unlocked.contains(&layer)
    }
}

impl Timeline {
    /// Where sound from the media pool would be laid.
    pub(super) fn sound_drop_on(&self, ui: &egui::Ui, cells: Cells) -> Option<crate::sound::SoundDrop> {
        let Cells { shot, rows, response, cw, .. } = cells;
        self.film_start.map(|(storyboard, first)| crate::sound::SoundDrop {
            storyboard,
            // Down to the bottom of the panel, where a new track is.
            area: response.rect.with_max_y(response.rect.max.y.max(ui.clip_rect().max.y)).intersect(ui.clip_rect()),
            zero: cells.origin().x,
            frame_width: cw,
            first,
            last: Some(shot.duration.saturating_sub(1)),
            sound_top: cells.row_top(rows.len()),
            row_height: SOUND_HEIGHT,
            tracks: self.sound.iter().map(|sound| sound.track).collect(),
            count: self.sound_tracks,
        })
    }

    /// Dragged near an edge of what is seen, or past it, the cells scroll that way, the
    /// faster the further: so that a box, or what is picked, reaches what is out of sight.
    pub(super) fn scroll_at_edges(&self, ui: &egui::Ui, boxing: bool) {
        if (boxing || self.frames_drag.is_some() || self.span_drag.is_some() || self.key_drag.is_some())
            && let Some(at) = ui.input(|i| i.pointer.latest_pos())
        {
            let seen = ui.clip_rect();
            let (edge, most) = (24.0, 40.0);
            let way = |pointer: f32, low: f32, high: f32| {
                if pointer < low + edge {
                    ((low + edge - pointer) / edge * 12.0).min(most)
                } else if pointer > high - edge {
                    -((pointer - (high - edge)) / edge * 12.0).min(most)
                } else {
                    0.0
                }
            };
            let by = vec2(way(at.x, seen.left(), seen.right()), way(at.y, seen.top() + RULER_HEIGHT, seen.bottom()));
            if by != Vec2::ZERO {
                ui.scroll_with_delta_animation(by, egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }
    }

    /// Ctrl and the wheel over the cells zoom the frames.
    pub(super) fn zoom_by_wheel(&mut self, ui: &egui::Ui, cells: Cells) {
        let Cells { response, cw, .. } = cells;
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && ui.rect_contains_pointer(response.rect.intersect(cells.below())) {
            self.zoom = (cw * zoom).clamp(*CELL_RANGE.start(), *CELL_RANGE.end());
        }
    }

    /// The frames that are picked have the Edit menu's commands for them here too.
    pub(super) fn cells_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let picked = self.frames.is_some();
        for (title, id, needs) in [
            ("Cut Frames", "edit.cut", true),
            ("Copy Frames", "edit.copy", true),
            ("Paste at the Playhead", "edit.paste", false),
            ("Delete Frames", "edit.delete", true),
        ] {
            if ui.add_enabled(picked || !needs, egui::Button::new(title)).clicked() {
                actions.push(Action::Command(id));
                ui.close();
            }
        }
        // Frames and keyframes picked together, as a group's row picks them: Copy takes
        // both; these one of them, whichever is picked.
        let keys = !self.picked_keys.is_empty();
        for (title, id, can) in [("Copy Frames Only", "edit.copyFrames", picked), ("Copy Keyframes Only", "edit.copyKeyframes", keys)] {
            if ui.add_enabled(can, egui::Button::new(title)).clicked() {
                actions.push(Action::Command(id));
                ui.close();
            }
        }
    }

    /// What lies over all the cells: what is outside the stretch that plays is dimmed, what is past
    /// the end of the shot darkened, and the current frame, with the line of the shot's end where
    /// its handle was drawn.
    pub(super) fn paint_over(&mut self, cells: Cells, end_line: (f32, Color32)) {
        let Cells { shot, frame, response, painter: over, theme, width, reach, size, .. } = cells;
        let (origin, top, accent) = (cells.origin(), cells.top(), theme.accent);
        // What is outside the stretch that plays is dimmed.
        if shot.range.is_some() {
            let (first, after) = shot.played();
            let whole = Rect::from_min_size(origin, vec2(width, size.y));
            for outside in
                [Rect::from_min_max(whole.min, pos2(cells.column(first), whole.max.y)), Rect::from_min_max(pos2(cells.column(after), whole.min.y), whole.max)]
            {
                over.rect_filled(outside, 0.0, Color32::from_black_alpha(70));
            }
        }

        // What is past the end of the shot, not played, is darkened.
        #[cfg(test)]
        {
            self.past_end = None;
        }
        if reach > shot.duration {
            let past = Rect::from_min_max(pos2(cells.column(shot.duration), top), pos2(cells.column(reach), response.rect.bottom()));
            over.rect_filled(past, 0.0, Color32::from_black_alpha(110));
            if response.hover_pos().is_some_and(|pos| past.contains(pos)) {
                response
                    .clone()
                    .on_hover_text_at_pointer("Past the end of the shot: not played. Drag the end of the shot out to take it in, or the keys back into it");
            }
            #[cfg(test)]
            {
                self.past_end = Some(past);
            }
        }

        // The current frame, over everything.
        let playhead = Rect::from_min_max(pos2(cells.column(frame), top), pos2(cells.column(frame + 1), response.rect.bottom()));
        over.rect_filled(playhead, 0.0, accent.gamma_multiply(0.2));
        over.vline(playhead.left(), playhead.y_range(), Stroke::new(1.5, accent));
        let (x, lit) = end_line;
        over.vline(x, top + RULER_HEIGHT..=response.rect.bottom(), Stroke::new(1.0, lit.gamma_multiply(0.6)));
    }
}
