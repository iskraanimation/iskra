//! What the pointer does on the timeline's cells: frames and keyframes picked by a click or a box,
//! dragged to other frames, and the playhead moved.

use egui::{Rect, Stroke};
use iskra_model::{LayerId, Node};
use serde_json::{Value, json};

use super::cells::Cells;
use super::{
    Action, Frames, Keyed, ROW_HEIGHT, Row, Timeline, caught, distinct_keys, in_moving_order, key_moved, keys_between, moved_to, own_keys, parts_under,
    row_keyed,
};

impl Timeline {
    /// A drag that starts on a row of a layer or of keyframes pulls out a box over the rows,
    /// as the node view's: it picks the frames it covers of every layer whose row it is
    /// over, and the keyframes it touches. One that starts on frames that are picked takes
    /// them along, with the keyframes picked, as one step. Anywhere else, a drag moves the
    /// playhead. A layer that is locked here has none of its frames picked, which are not
    /// changed until it is unlocked. Whether a box is being pulled out.
    pub(super) fn start_drag(&mut self, ui: &egui::Ui, cells: Cells, actions: &mut Vec<Action>) -> bool {
        let Cells { shot, frame, response, .. } = cells;
        let origin = cells.origin();
        let press = ui.input(|i| i.pointer.press_origin());
        let pressed_on = press.and_then(|at| cells.row_at(at));
        let picked_layers = self.picked_layers();
        // On frames picked: of a layer's row, or of a group's or a peg's whose layers are all
        // picked.
        let on_picked = press.is_some_and(|at| {
            let under = cells.frame_at(at.x);
            let within = self.frames.is_some_and(|picked| (picked.first..=picked.last).contains(&under));
            within
                && match cells.row_at(at) {
                    Some(Row::Node(Node::Layer(layer))) => picked_layers.contains(&layer),
                    Some(row @ (Row::Group(_) | Row::Node(Node::Peg(_)))) => {
                        let layers = parts_under(shot, row).0;
                        !layers.is_empty() && layers.iter().all(|layer| picked_layers.contains(layer))
                    }
                    _ => false,
                }
        });
        let boxes = matches!(
            pressed_on,
            Some(
                Row::Node(Node::Peg(_) | Node::Layer(_))
                    | Row::Group(_)
                    | Row::Bones(..)
                    | Row::Effect(..)
                    | Row::Driver(_)
                    | Row::Event(_)
                    | Row::Control(_)
                    | Row::Value(_)
            )
        );
        let alt = ui.input(|i| i.modifiers.alt);
        // On frames picked by a plain click on a row of keys, a drag keys where they are let go.
        let on_span = press.is_some_and(|at| {
            let under = cells.frame_at(at.x);
            let picked = self.group_picked.filter(|_| self.group_plain && self.frames.is_none());
            picked.is_some_and(|(row, first, last)| cells.row_at(at) == Some(row) && (first..=last).contains(&under))
        });
        if response.drag_started() {
            if on_span && !alt {
                self.span_drag = Some(0);
                self.frames_drag_from = press.map_or(0, |at| cells.frame_at(at.x));
            } else if on_picked && !alt {
                self.frames_drag = Some(0);
                self.frames_drag_from = press.map_or(0, |at| cells.frame_at(at.x));
            } else if boxes && let Some(from) = press {
                // With Alt, the box picks keyframes alone; with it or Cmd, of all under the
                // pegs' and the groups' rows.
                self.keys_only = alt;
                self.box_under = alt || ui.input(|i| i.modifiers.command);
                self.key_marquee = Some((from - origin, from - origin));
                // The press selects the row it lands on; on a layer's it puts the playhead
                // where it lands, unless that is held.
                let at = cells.frame_at(from.x);
                let to = match pressed_on {
                    Some(Row::Node(Node::Layer(_))) if !self.hold_playhead => at,
                    _ => frame,
                };
                if let Some(node) = pressed_on.and_then(Row::node) {
                    actions.push(Action::Select { node: Some(node), frame: to });
                }
            }
        }
        response.dragged() && self.key_marquee.is_some()
    }

    /// What the box covers as it is pulled out: the frames under it, on each unlocked layer's row
    /// it is over.
    pub(super) fn pull_box(&mut self, cells: Cells, boxing: bool) {
        let Cells { shot, rows, response, .. } = cells;
        let origin = cells.origin();
        if let (true, Some((from, _)), Some(to)) = (boxing, self.key_marquee, response.interact_pointer_pos()) {
            self.key_marquee = Some((from, to - origin));
            let (from, to) = (origin + from, to);
            let (top, bottom) = (from.y.min(to.y), from.y.max(to.y));
            let over = rows.iter().enumerate().filter(|(at, _)| cells.row_top(*at) < bottom.max(top + 1.0) && cells.row_top(*at) + ROW_HEIGHT > top);
            // With Alt or Cmd, a group's row stands for all its layers, and a peg's for those
            // under it, folded away or not; else each row is its own track alone, and a
            // group's has none.
            let (mut layers, mut groups): (Vec<LayerId>, Vec<Row>) = (Vec::new(), Vec::new());
            for (_, (row, _)) in over {
                let more = match row {
                    Row::Node(Node::Layer(layer)) if !cells.locked(*layer) => vec![*layer],
                    Row::Group(_) | Row::Node(Node::Peg(_)) if self.box_under => {
                        groups.push(*row);
                        parts_under(shot, *row).0
                    }
                    _ => Vec::new(),
                };
                for layer in more {
                    if !layers.contains(&layer) {
                        layers.push(layer);
                    }
                }
            }
            let (a, b) = (cells.frame_at(from.x), cells.frame_at(to.x));
            self.box_groups = (groups, a.min(b), a.max(b));
            let picked = layers.first().map(|layer| Frames { layer: *layer, first: a.min(b), last: a.max(b) });
            match self.keys_only {
                true => self.pick_frames(None, Vec::new()),
                false => self.pick_frames(picked, layers.into_iter().skip(1).collect()),
            }
        }
    }

    /// The box that picks keyframes: drawn while it is pulled out, and when it is let go
    /// the keyframes it touches are picked, beside the others with Shift held.
    pub(super) fn paint_box(&mut self, ui: &egui::Ui, cells: Cells, boxing: bool) {
        let Cells { shot, painter, theme, .. } = cells;
        let (origin, below, accent) = (cells.origin(), cells.below(), theme.accent);
        if let Some((from, to)) = self.key_marquee {
            // On the cells, wherever they have scrolled to; drawn where it is seen, and
            // picking what it covers out of sight too.
            let pulled = Rect::from_two_pos(origin + from, origin + to);
            if boxing {
                painter.rect(pulled.intersect(below), 2.0, accent.gamma_multiply(0.12), Stroke::new(1.0, accent), egui::StrokeKind::Inside);
            } else {
                self.key_marquee = None;
                if !ui.input(|i| i.modifiers.shift) {
                    self.picked_keys.clear();
                }
                let (groups, first, last) = std::mem::take(&mut self.box_groups);
                let in_groups = groups.iter().flat_map(|group| keys_between(shot, &parts_under(shot, *group).1, first, last));
                let touched = self.shown_keys.iter().filter(|(of, _, mark)| mark.intersects(pulled) && !of.locked(shot)).map(|(of, frame, _)| (*of, *frame));
                for key in touched.collect::<Vec<_>>().into_iter().chain(in_groups) {
                    if !self.picked_keys.contains(&key) {
                        self.picked_keys.push(key);
                    }
                }
            }
        }
    }

    /// The frames picked by a plain click on a row of keys, dragged: let go, they are keyed where
    /// they went with the values of those picked, of all the row stands for that is animated; and
    /// they are the frames picked then.
    pub(super) fn drag_span(&mut self, cells: Cells, actions: &mut Vec<Action>) {
        let Cells { shot, response, .. } = cells;
        if let (true, Some(by), Some(to), Some((_, first, _))) =
            (response.dragged(), self.span_drag.as_mut(), response.interact_pointer_pos(), self.group_picked)
        {
            // Never before the first frame.
            *by = (i64::from(cells.frame_at(to.x)) - i64::from(self.frames_drag_from)).max(-i64::from(first));
        }
        if !response.dragged()
            && let Some(by) = self.span_drag.take()
            && let Some((row, first, last)) = self.group_picked
            && by != 0
        {
            let owners: Vec<Value> = row_keyed(shot, row)
                .into_iter()
                .filter(|of| !matches!(of, Keyed::Event(_)) && !of.frames(shot).is_empty())
                .map(|of| json!({ "owner": { of.kind(): of.id() }, "value": of.clip_name() }))
                .collect();
            let moved = |frame: u32| (i64::from(frame) + by) as u32;
            if !owners.is_empty() {
                let pairs: Vec<[u32; 2]> = (first..=last).map(|frame| [frame, moved(frame)]).collect();
                actions.push(Action::Run("keys.keyFrom", json!({ "shot": shot.id.0, "owners": owners, "pairs": pairs })));
            }
            self.group_picked = Some((row, moved(first), moved(last)));
        }
    }

    /// The frames of layers that are picked, dragged: let go, they are moved, and the keyframes
    /// picked with them, and stay picked where they went.
    pub(super) fn drag_frames(&mut self, cells: Cells, actions: &mut Vec<Action>) {
        let Cells { shot, response, .. } = cells;
        if let (true, Some(by), Some(to)) = (response.dragged(), self.frames_drag.as_mut(), response.interact_pointer_pos()) {
            *by = i64::from(cells.frame_at(to.x)) - i64::from(self.frames_drag_from);
        }
        // How far what is picked would go: the frames by their drag; the keyframes with them.
        let with_key = self.key_drag.filter(|drag| self.picked_keys.contains(&(drag.of, drag.from))).map(|drag| i64::from(drag.to) - i64::from(drag.from));
        let by = self.frames_drag.or(with_key);
        self.block_by = self.frames.zip(by).map(|(picked, by)| i64::from(moved_to(picked, by, shot)) - i64::from(picked.first));
        if !response.dragged()
            && let Some(by) = self.frames_drag.take()
            && let Some(picked) = self.frames
        {
            let by = i64::from(moved_to(picked, by, shot)) - i64::from(picked.first);
            let mut commands = self.move_frames(by, shot);
            if !commands.is_empty() {
                let mut keys = distinct_keys(&self.picked_keys);
                in_moving_order(&mut keys, by);
                commands.extend(keys.iter().map(|key| key_moved(*key, by, shot)));
                self.key_landing = Some((self.picked_keys.clone(), by));
                let last = i64::from(shot.duration.saturating_sub(1));
                for (_, frame) in &mut self.picked_keys {
                    *frame = (i64::from(*frame) + by).clamp(0, last) as u32;
                }
                match &commands[..] {
                    [one] => actions.push(Action::Run("exposure.move", one["params"].clone())),
                    _ => actions.push(Action::Run("edit.batch", json!({ "commands": commands, "title": "Move Frames" }))),
                }
            }
        }
    }

    /// A click on a layer's cell picks that frame, with Shift from the frame picked on its
    /// row to it; elsewhere it lets the picked frames go. Where the click was, if there was one.
    pub(super) fn click_cells(&mut self, ui: &egui::Ui, cells: Cells) -> Option<egui::Pos2> {
        let Cells { shot, response, .. } = cells;
        // A click on a line of a way's timing chart is one on its cell: the line takes drags.
        let grip_click = self.grip_click.take();
        let (click_at, keys_held) = match response.clicked() {
            true => (response.interact_pointer_pos(), ui.input(|i| i.modifiers)),
            false => (grip_click.map(|(at, _)| at), grip_click.map_or(egui::Modifiers::NONE, |(_, held)| held)),
        };
        if click_at.is_some() {
            self.picked_keys.clear();
            let clicked = click_at.and_then(|at| match cells.row_at(at) {
                Some(Row::Node(Node::Layer(layer))) if !cells.locked(layer) => Some((layer, cells.frame_at(at.x))),
                _ => None,
            });
            let shift = keys_held.shift;
            let frames = clicked.map(|(layer, at)| match self.frames.filter(|picked| shift && picked.layer == layer) {
                Some(picked) => Frames { layer, first: picked.first.min(at), last: picked.last.max(at) },
                None => Frames { layer, first: at, last: at },
            });
            self.pick_frames(frames, Vec::new());
            // On a peg's row, its own keyframe on that frame; a group's row has no track of its
            // own. With Cmd (Ctrl elsewhere), that frame of all the layers in it or under it
            // and the keyframes there of what is; with Alt, those keyframes and no frames. With
            // Shift, from the frames picked to it.
            let (alt, command) = (keys_held.alt, keys_held.command);
            let on_group = click_at.and_then(|at| match cells.row_at(at) {
                Some(Row::Node(Node::Layer(_))) | None => None,
                Some(row) => Some((row, cells.frame_at(at.x))),
            });
            if let Some((group, at)) = on_group {
                if let Row::Group(id) = group {
                    self.group_in_hand = Some(id);
                }
                // A row of keys of its own picks its frames and its keys there; a group's or a
                // peg's with Cmd or Alt, what is in or under it.
                let under = matches!(group, Row::Group(_) | Row::Node(Node::Peg(_)));
                let (layers, keyed) = match (command, alt, under) {
                    (true, _, true) => parts_under(shot, group),
                    (false, true, true) => (Vec::new(), parts_under(shot, group).1),
                    _ => (Vec::new(), own_keys(group)),
                };
                let (first, last) = match self.group_picked.filter(|(of, ..)| shift && *of == group) {
                    Some((_, first, last)) => (first.min(at), last.max(at)),
                    None => (at, at),
                };
                let picked = layers.first().map(|layer| Frames { layer: *layer, first, last });
                self.pick_frames(picked, layers.into_iter().skip(1).collect());
                let keyed: Vec<Keyed> = keyed.into_iter().filter(|of| !of.locked(shot)).collect();
                // Nor is a frame picked on a row that is locked.
                let shut = !under && keyed.is_empty() && !own_keys(group).is_empty() || shot.locks_node(group.key());
                self.picked_keys = keys_between(shot, &keyed, first, last);
                self.group_picked = (!shut).then_some((group, first, last));
                self.group_plain = !command && !alt;
            } else {
                self.group_picked = None;
            }
        }
        click_at
    }

    /// A click, and a drag that takes nothing along, move the playhead and select the row they
    /// land on.
    pub(super) fn seek_by_pointer(&mut self, ui: &egui::Ui, cells: Cells, boxing: bool, click_at: Option<egui::Pos2>, actions: &mut Vec<Action>) {
        let Cells { shot, frame, response, .. } = cells;
        // What a dragged playhead is caught by, with snapping: where a drawing starts, a
        // keyframe, a marker, an end of the stretch that plays.
        let catches = |keys: &[(Keyed, u32, Rect)]| -> Vec<u32> {
            let drawings = shot.layers.iter().flat_map(|layer| layer.exposure.runs().iter().map(|run| run.start));
            let marked = shot.markers.iter().map(|marker| marker.frame).chain(shot.range.into_iter().flat_map(|(first, after)| [first, after]));
            drawings.chain(keys.iter().map(|(_, frame, _)| *frame)).chain(marked).filter(|frame| *frame < shot.duration).collect()
        };
        let catches = (self.bar_switches.snap && response.dragged()).then(|| catches(&self.shown_keys));
        self.shown_keys.clear();
        let dragged_at = response.interact_pointer_pos().filter(|_| response.dragged() && !boxing && self.frames_drag.is_none() && self.span_drag.is_none());
        if let Some(pos) = click_at.or(dragged_at) {
            // A row is selected by the press, on the row it lands on. After that a drag only
            // moves the playhead, whichever rows the pointer passes over.
            let pressed = if click_at.is_some() { Some(pos) } else { ui.input(|i| i.pointer.press_origin()).filter(|_| response.drag_started()) };
            let node = pressed.and_then(|at| cells.row_at(at)).and_then(Row::node);
            let under = cells.frame_at(pos.x);
            let held = self.hold_playhead && click_at.is_some() && cells.below().contains(pos);
            let to = if held { frame } else { catches.map_or(under, |catches| caught(under, catches, 1)) };
            actions.push(Action::Select { node, frame: to });
        }
    }
}
