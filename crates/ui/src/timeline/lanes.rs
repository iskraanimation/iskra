//! The rows of the timeline's cells: a layer's drawings, each hold a block with its handle, the
//! keyframes of what has them, and the shot's sound under them.

use egui::{Align2, CursorIcon, FontId, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{Layer, LayerId, Node};

use super::cells::Cells;
use super::start_handle;
use super::{Action, Frames, HANDLE_WIDTH, HoldDrag, Keyed, ROW_HEIGHT, Row, SOUND_HEIGHT, Timeline, hold_fill, moved_to, put_away_by};
use crate::theme::Role;

impl Timeline {
    /// Every row: its ground, the frames picked on it, and what is on it.
    pub(super) fn show_rows(&mut self, ui: &egui::Ui, cells: Cells, selected: &dyn Fn(Node) -> bool, actions: &mut Vec<Action>) {
        let Cells { shot, rows, painter, theme, width, .. } = cells;
        let (origin, accent, visuals) = (cells.origin(), theme.accent, ui.visuals());
        #[cfg(test)]
        {
            self.hold_handles.clear();
            self.start_handles.clear();
            self.key_marks.clear();
            self.bone_key_marks.clear();
            self.effect_key_marks.clear();
            self.value_key_marks.clear();
            self.keys_drawn.clear();
            self.repeated_marks.clear();
            self.coarse_marks.clear();
            self.tweens.clear();
            self.breakdown_lines.clear();
            self.put_away_marks.clear();
            self.group_marks.clear();
            self.frames_mark = None;
            self.block_fills.clear();
        }
        let picked_layers = self.picked_layers();
        for (at, &(row, _)) in rows.iter().enumerate() {
            let lane = Rect::from_min_size(pos2(origin.x, cells.row_top(at)), vec2(width, ROW_HEIGHT));
            let is_selected = row.node().is_some_and(selected) || matches!(row, Row::Group(group) if self.group_in_hand == Some(group));
            if !matches!(row, Row::Node(_)) || is_selected {
                // The row of a layer's bones is of the layer: lit with it, or faintly; a
                // group's row is faint too.
                let lit = if is_selected { visuals.faint_bg_color } else { visuals.faint_bg_color.gamma_multiply(0.4) };
                painter.rect_filled(lane, 0.0, lit);
            }
            painter.hline(lane.x_range(), lane.bottom(), Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color));
            // The frames picked on a row of keys, or a group's, by a click on it: marked as a
            // layer's are, where no layers' frames are picked with them, which mark it so.
            if let Some((_, first, last)) = self.group_picked.filter(|(of, ..)| *of == row && self.frames.is_none()) {
                // Where they would go, while they are dragged.
                let by = self.span_drag.unwrap_or(0);
                let (first, last) = ((i64::from(first) + by) as u32, (i64::from(last) + by) as u32);
                let mark = Rect::from_min_max(pos2(cells.column(first), lane.top()), pos2(cells.column(last + 1), lane.bottom())).shrink(0.5);
                painter.rect(mark, 2.0, accent.gamma_multiply(0.25), Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                #[cfg(test)]
                self.group_marks.push((row.key(), mark));
            }
            self.inert = self
                .group_picked
                .filter(|(of, ..)| self.group_plain && *of == row && self.frames.is_none())
                .map(|(_, first, last)| cells.column(first)..=cells.column(last + 1));
            match row {
                Row::Node(Node::Layer(layer)) => {
                    if let Some(layer) = shot.layer(layer) {
                        self.show_layer(ui, cells, layer, lane, is_selected, &picked_layers, actions);
                    }
                }
                _ => self.show_keys(ui, cells, row, lane, &picked_layers, actions),
            }
        }
    }

    /// What is on a row that is not a layer's: its keyframes, or for a group's and a folded
    /// peg's, where there is something on the rows it puts away.
    fn show_keys(&mut self, ui: &egui::Ui, cells: Cells, row: Row, lane: Rect, picked_layers: &[LayerId], actions: &mut Vec<Action>) {
        let Cells { shot, response, painter, .. } = cells;
        match row {
            Row::Node(Node::Layer(_)) => {}
            Row::Node(Node::Peg(peg)) => {
                if let Some(peg) = shot.peg(peg) {
                    self.keys(ui, painter, response, shot, Keyed::Peg(peg.id, None), lane, actions);
                    // Folded, it shows where there is something on the rows it puts away.
                    self.under_marks(painter, shot, row, put_away_by(shot, row), lane, picked_layers);
                }
            }
            Row::Group(_) => {
                self.under_marks(painter, shot, row, put_away_by(shot, row), lane, picked_layers);
            }
            Row::Effect(effect, _) => {
                self.keys(ui, painter, response, shot, Keyed::Effect(effect, None), lane, actions);
            }
            Row::Driver(driver) => {
                self.keys(ui, painter, response, shot, Keyed::Driver(driver, None), lane, actions);
            }
            Row::Event(event) => {
                self.keys(ui, painter, response, shot, Keyed::Event(event), lane, actions);
                self.event_double_click(response, shot, event, lane, actions);
            }
            Row::Control(control) => {
                self.keys(ui, painter, response, shot, Keyed::Control(control), lane, actions);
            }
            Row::Bones(bones, layer) => {
                self.keys(ui, painter, response, shot, Keyed::Bones(bones, layer, None), lane, actions);
            }
            Row::Value(of) => {
                self.keys(ui, painter, response, shot, of, lane, actions);
            }
        }
    }

    /// A layer's row: its drawings, and the frames of it that are picked.
    fn show_layer(&mut self, ui: &egui::Ui, cells: Cells, layer: &Layer, lane: Rect, is_selected: bool, picked_layers: &[LayerId], actions: &mut Vec<Action>) {
        let Cells { shot, painter, theme, .. } = cells;
        let accent = theme.accent;
        self.mark_coarse(cells, layer, lane);
        // A dragged hold moves the later drawings with Ripple on, and with Alt held it does
        // the other.
        let ripple = self.bar_switches.ripple != ui.input(|i| i.modifiers.alt);
        // While a hold of this row is dragged, the row shows what letting go would give.
        let mut exposure = layer.exposure.clone();
        if let Some(drag) = self.hold_drag.filter(|d| d.layer == layer.id) {
            drag.lay(&mut exposure, ripple);
        }
        // And so while its picked frames are dragged: where they would land.
        let picked = self.frames.filter(|picked| picked_layers.contains(&layer.id) && picked.last < shot.duration);
        let picked = picked.map(|picked| Frames { layer: layer.id, ..picked });
        let picked_at = picked.map(|picked| moved_to(picked, self.block_by.unwrap_or(0), shot));
        if let Some((picked, to)) = picked.zip(picked_at) {
            exposure.move_frames(picked.first, picked.length(), to);
        }
        let fill = hold_fill(shot, Row::Node(Node::Layer(layer.id)), is_selected, &theme);
        for run in exposure.runs().iter().filter(|r| r.start < cells.reach) {
            self.show_hold(ui, cells, layer, *run, (lane, fill), ripple, actions);
        }
        // The frames that are picked, marked over the blocks.
        if let Some((picked, at)) = picked.zip(picked_at) {
            let mark = Rect::from_min_max(pos2(cells.column(at), lane.top()), pos2(cells.column(at + picked.length()), lane.bottom())).shrink(0.5);
            painter.rect(mark, 2.0, accent.gamma_multiply(0.25), Stroke::new(1.5, accent), egui::StrokeKind::Inside);
            #[cfg(test)]
            {
                self.frames_mark = Some(mark);
            }
        }
    }

    /// Where the camera shows the layer too large for its pixels: an amber line under
    /// those frames.
    fn mark_coarse(&mut self, cells: Cells, layer: &Layer, lane: Rect) {
        let Cells { shot, response, painter, theme, .. } = cells;
        let below = cells.below();
        for &(start, end) in self.coarse.get(&layer.id).into_iter().flatten() {
            let mark =
                Rect::from_min_max(pos2(cells.column(start) + 1.5, lane.bottom() - 3.0), pos2(cells.column(end.min(shot.duration)) - 1.5, lane.bottom() - 1.0));
            painter.rect_filled(mark, 1.0, theme.colour(Role::Coarse));
            #[cfg(test)]
            self.coarse_marks.push((layer.id, start, mark));
            if response.hover_pos().is_some_and(|pos| below.contains(pos) && mark.expand(2.0).contains(pos)) {
                response.clone().on_hover_text_at_pointer(
                    "On these frames the camera shows this layer larger than its pixels allow: it will look soft. Draw it at a higher resolution, or keep it smaller",
                );
            }
        }
    }

    /// A hold: a block named after its drawing, with a handle on its end that holds the drawing
    /// longer or shorter, and one on its start that starts it earlier or later.
    fn show_hold(
        &mut self,
        ui: &egui::Ui,
        cells: Cells,
        layer: &Layer,
        run: iskra_model::Run,
        (lane, fill): (Rect, egui::Color32),
        ripple: bool,
        actions: &mut Vec<Action>,
    ) {
        let Cells { response, painter, theme, cw, reach, .. } = cells;
        let (origin, below, accent, text) = (cells.origin(), cells.below(), theme.accent, theme.text);
        let end = run.end().min(reach);
        let block = Rect::from_min_max(pos2(cells.column(run.start), lane.top()), pos2(cells.column(end), lane.bottom())).shrink(1.5);
        #[cfg(test)]
        self.block_fills.push((layer.id, fill));
        painter.rect_filled(block, 3.0, fill);
        let name = layer.drawing(run.drawing).map_or("?", |d| d.name.as_str());
        painter.with_clip_rect(block.intersect(below)).text(block.left_center() + vec2(3.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), text);

        // A board that is locked here has no handles to drag its holds by.
        if cells.locked(layer.id) {
            return;
        }
        // The hold as it was taken, while it is dragged: it keeps its handles, wherever it is
        // shown to start.
        let start = self.hold_drag.filter(|drag| drag.is(layer.id, run)).map_or(run.start, |drag| drag.run.start);
        let ends = [(true, start_handle(block, HANDLE_WIDTH)), (false, Some(Rect::from_min_max(pos2(block.right() - HANDLE_WIDTH, block.top()), block.max)))];
        for (by_start, handle) in ends {
            let Some(handle) = handle else { continue };
            #[cfg(test)]
            match by_start {
                true => self.start_handles.push((layer.id, start, handle)),
                false => self.hold_handles.push((layer.id, start, handle)),
            }
            let which = if by_start { "hold start" } else { "hold" };
            let grip = ui.interact(handle, response.id.with((which, layer.id.0, start)), Sense::drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
            if grip.drag_started() {
                self.hold_drag = Some(HoldDrag::of(layer.id, run, by_start));
            }
            let Some(drag) = self.hold_drag.as_mut().filter(|drag| drag.by_start == by_start && drag.is(layer.id, run)) else {
                if grip.hovered() {
                    painter.rect_filled(handle, 2.0, ui.visuals().widgets.hovered.bg_fill);
                }
                continue;
            };
            painter.rect_stroke(block, 3.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
            if let Some(pos) = grip.interact_pointer_pos() {
                // The hold starts or ends on the frame boundary nearest the pointer.
                drag.drag_to(((pos.x - origin.x) / cw).round() as i64, 0);
            }
            if grip.drag_stopped() {
                let done = drag.command(ripple);
                self.hold_drag = None;
                actions.extend(done.map(|(id, params)| Action::Run(id, params)));
            }
        }
    }

    /// The shot's sound, under its rows: for each frame a bar from the lowest to the highest
    /// value in it, so a word's start and a beat are seen on the frame they fall on.
    pub(super) fn paint_sound(&mut self, ui: &egui::Ui, cells: Cells) {
        let Cells { shot, rows, painter, theme, width, .. } = cells;
        let (origin, faint, visuals) = (cells.origin(), theme.text_muted, ui.visuals());
        #[cfg(test)]
        self.sound_rows.clear();
        for (index, sound) in self.sound.iter().enumerate() {
            let top = cells.row_top(rows.len()) + SOUND_HEIGHT * index as f32;
            let lane = Rect::from_min_size(pos2(origin.x, top), vec2(width, SOUND_HEIGHT));
            #[cfg(test)]
            self.sound_rows.push(lane);
            painter.rect_filled(lane, 0.0, visuals.faint_bg_color);
            painter.hline(lane.x_range(), lane.bottom(), Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color));
            if self.sound_hidden.contains(&sound.track) {
                continue;
            }
            let (middle, half) = (lane.center().y, SOUND_HEIGHT / 2.0 - 2.0);
            for (at, peak) in sound.peaks.iter().enumerate().take(shot.duration as usize) {
                let Some([low, high]) = peak else { continue };
                let bar = Rect::from_min_max(
                    pos2(cells.column(at as u32) + 1.0, middle - high.clamp(-1.0, 1.0) * half - 0.5),
                    pos2(cells.column(at as u32 + 1) - 1.0, middle - low.clamp(-1.0, 1.0) * half + 0.5),
                );
                painter.rect_filled(bar, 1.0, faint);
            }
        }
    }
}
