//! The storyboard timeline as one frame of the window has it: where the film's frames, the rows
//! and the tracks are, and what a drag on nothing asks for.

use egui::{Pos2, Rect, Stroke, Vec2, pos2};
use iskra_model::{Clip, LayerId, Node, Project, Shot, ShotId, Storyboard};
use serde_json::{Value, json};

use super::{Action, Grip, Playhead, RULER_HEIGHT, SNAP_REACH, SOUND_HEIGHT, StoryboardView, ZOOM, board_for, playhead_catches};
use crate::theme::Theme;
use crate::timeline::{Frames, ROW_HEIGHT, Row};

/// The film laid along the timeline, for what is drawn on it and done to it.
#[derive(Clone, Copy)]
pub(super) struct Strip<'a> {
    pub project: &'a Project,
    pub board: &'a Storyboard,
    pub at: Playhead,
    /// The shot under the playhead with its clip, and the rows it opens up, but for its camera's,
    /// which is under them.
    pub open: Option<(&'a Shot, Clip)>,
    pub listed: &'a [(Row, usize)],
    /// How many frames there is room for, and how large that is in the window.
    pub frames: u32,
    pub size: Vec2,
    pub response: &'a egui::Response,
    pub painter: &'a egui::Painter,
    pub theme: Theme,
    /// How many points a frame is wide: the zoom.
    pub frame_width: f32,
    pub snapping: bool,
    /// Shift is held.
    pub shift: bool,
    /// The box that picks, on the frame it is let go: what it touches is picked.
    pub pulled: Option<Rect>,
    /// How far all that is picked is being dragged: by one of several picked, by its body.
    pub along: Option<i64>,
}

impl Strip<'_> {
    pub(super) fn origin(&self) -> Pos2 {
        self.response.rect.min
    }

    /// Where the left edge of a frame of the film is.
    pub(super) fn column(&self, frame: i64) -> f32 {
        self.origin().x + self.frame_width * frame as f32
    }

    /// The frame of the film at `x`.
    pub(super) fn frame_at(&self, x: f32) -> u32 {
        ((x - self.origin().x) / self.frame_width).floor().max(0.0) as u32
    }

    /// The top of the rows the open shot opens up, which is the foot of the shot track.
    pub(super) fn rows_top(&self) -> f32 {
        self.origin().y + RULER_HEIGHT + super::CLIP_HEIGHT
    }

    /// The top of the sound tracks, under the open shot's layers and its camera.
    pub(super) fn sound_top(&self) -> f32 {
        self.rows_top() + ROW_HEIGHT * (self.listed.len() + usize::from(self.open.is_some())) as f32
    }

    /// Where a row of the open shot is under its `clip`: the one after those listed is its
    /// camera's.
    pub(super) fn lane(&self, clip: &Clip, row: usize) -> Rect {
        let top = self.rows_top() + ROW_HEIGHT * row as f32;
        Rect::from_min_max(pos2(self.column(i64::from(clip.start)), top), pos2(self.column(i64::from(clip.end())), top + ROW_HEIGHT))
    }

    /// The row of the open shot at `pos`, and the frame of that shot, within its clip.
    pub(super) fn cell_at(&self, pos: Pos2) -> Option<(Row, u32)> {
        let (_, clip) = self.open?;
        let row = Some(((pos.y - self.rows_top()) / ROW_HEIGHT).floor()).filter(|row| *row >= 0.0)?;
        let film = self.frame_at(pos.x);
        (pos.x >= self.origin().x && (clip.start..clip.end()).contains(&film)).then_some(())?;
        Some((self.listed.get(row as usize)?.0, film - clip.start + clip.in_point))
    }

    /// What a dragged clip's ends are caught by: the ends of the others, and the playhead.
    pub(super) fn catches(&self, own: ShotId) -> Vec<i64> {
        let ends = self.board.clips().iter().filter(|other| other.shot != own).flat_map(|other| [i64::from(other.start), i64::from(other.end())]);
        ends.chain([0, i64::from(self.at.frame)]).collect()
    }

    /// Where sound from the media pool would be laid.
    pub(super) fn sound_drop(&self, ui: &egui::Ui) -> crate::sound::SoundDrop {
        let Strip { board, response, frame_width, .. } = *self;
        crate::sound::SoundDrop {
            storyboard: board.id,
            // Down to the bottom of the panel, where a new track is.
            area: response.rect.with_max_y(response.rect.max.y.max(ui.clip_rect().max.y)).intersect(ui.clip_rect()),
            zero: self.origin().x,
            frame_width,
            first: 0,
            last: None,
            sound_top: self.sound_top(),
            row_height: SOUND_HEIGHT,
            tracks: (0..board.sound.len()).collect(),
            count: board.sound.len(),
        }
    }
}

impl StoryboardView {
    /// Let go of all that is picked.
    pub(crate) fn pick_nothing(&mut self) {
        (self.picked_shots, self.picked_sounds, self.picked_keys) = (Vec::new(), Vec::new(), Vec::new());
        (self.picked_frames, self.picked_boards) = (None, Vec::new());
    }

    /// Ctrl and the wheel over the frames zoom them, as on the animation timeline.
    pub(super) fn zoom_by_wheel(&mut self, ui: &egui::Ui, strip: Strip) {
        let Strip { response, frame_width, .. } = strip;
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && ui.rect_contains_pointer(response.rect) {
            self.frame_width = Some((frame_width * zoom).clamp(*ZOOM.start(), *ZOOM.end()));
        }
    }

    /// A drag that starts on the shot track, on the open shot's rows, on its camera's or on the
    /// sound tracks, where there is nothing, pulls out a box that picks what it touches: on the
    /// boards' rows the frames under it, as on the Animation timeline, or with Alt keyframes
    /// alone. One that starts on frames that are picked takes them along. One that starts on the
    /// ruler, or beside the open shot, moves the playhead, as a click does anywhere. Whether
    /// there is such a box now, and in `strip` what it touches once it is let go.
    pub(super) fn pull_box(&mut self, ui: &egui::Ui, strip: &mut Strip, actions: &mut Vec<Action>) -> bool {
        let (response, origin, rows_top) = (strip.response, strip.origin(), strip.rows_top());
        let camera_top = rows_top + ROW_HEIGHT * strip.listed.len() as f32;
        let (press, keys_held) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
        let pressed = press.and_then(|at| strip.cell_at(at));
        if response.drag_started()
            && let Some((row, frame)) = pressed
        {
            let taken =
                |layer: LayerId| self.picked_boards.contains(&layer) && self.picked_frames.is_some_and(|picked| (picked.first..=picked.last).contains(&frame));
            match row {
                Row::Node(Node::Layer(layer)) if taken(layer) && !keys_held.alt => self.frames_drag = Some((strip.frame_at(press.map_or(0.0, |at| at.x)), 0)),
                // The press takes the board in hand, with the playhead where it lands.
                Row::Node(Node::Layer(layer)) => {
                    actions.extend(press.map(|at| Action::Seek(strip.frame_at(at.x))));
                    actions.push(Action::SelectLayer(layer));
                }
                _ => {}
            }
        }
        let on_tracks = press.is_some_and(|press| (press.y >= origin.y + RULER_HEIGHT && press.y < rows_top) || press.y >= camera_top);
        let boxing = response.dragged() && self.frames_drag.is_none() && (on_tracks || pressed.is_some());
        if let (true, Some(from), Some(mut to)) = (boxing, press, response.interact_pointer_pos()) {
            // From the shot's rows it stays on them and the camera's: no shot is picked with
            // the drawings in it.
            if pressed.is_some() {
                to.y = to.y.clamp(rows_top + 1.0, strip.sound_top() - 1.0);
            }
            self.marquee = Some((from, to));
            self.pick_frames_under(*strip, Rect::from_two_pos(from, to), keys_held.alt);
        }
        if response.clicked() {
            let before = self.picked_frames;
            self.pick_nothing();
            // A click on a board's row picks that frame of it, with Shift from the frames
            // picked on that row to it.
            if let Some((Row::Node(Node::Layer(layer)), at)) = response.interact_pointer_pos().and_then(|at| strip.cell_at(at))
                && !self.locked.contains(&layer)
            {
                let (first, last) = match before.filter(|picked| keys_held.shift && picked.layer == layer) {
                    Some(picked) => (picked.first.min(at), picked.last.max(at)),
                    None => (at, at),
                };
                (self.picked_frames, self.picked_boards) = (Some(Frames { layer, first, last }), vec![layer]);
            }
        }
        // What is touched by the box, once it is let go.
        strip.pulled = self.marquee.filter(|_| !boxing).map(|(from, to)| Rect::from_two_pos(from, to));
        if strip.pulled.is_some() {
            self.marquee = None;
            if !keys_held.shift {
                let frames = (self.picked_frames, std::mem::take(&mut self.picked_boards));
                self.pick_nothing();
                (self.picked_frames, self.picked_boards) = frames;
            }
        }
        let several = self.picked_shots.len() + self.picked_sounds.len() > 1;
        let by_shot = self.drag.filter(|drag| several && drag.grip == Grip::Body && self.picked_shots.contains(&drag.shot)).map(|drag| drag.frames);
        let by_sound = self.sound_drag.filter(|drag| several && drag.grip == Grip::Body && self.picked_sounds.contains(&drag.clip)).map(|drag| drag.frames);
        strip.along = by_shot.or(by_sound);
        boxing
    }

    /// Pick the frames of the open shot that `pulled` covers, on each of its boards that is not
    /// locked and whose row it is over; or none, with `keys_only`.
    fn pick_frames_under(&mut self, strip: Strip, pulled: Rect, keys_only: bool) {
        (self.picked_frames, self.picked_boards) = (None, Vec::new());
        let Some((_, clip)) = strip.open.filter(|_| !keys_only) else { return };
        let over = strip.listed.iter().enumerate().filter(|(at, _)| strip.lane(&clip, *at).intersects(pulled));
        self.picked_boards = over.filter_map(|(_, (row, _))| if let Row::Node(Node::Layer(layer)) = row { Some(*layer) } else { None }).collect();
        self.picked_boards.retain(|layer| !self.locked.contains(layer));
        let within = |x: f32| strip.frame_at(x).clamp(clip.start, clip.end() - 1) - clip.start + clip.in_point;
        let (first, last) = (within(pulled.left()), within(pulled.right()));
        self.picked_frames = self.picked_boards.first().map(|layer| Frames { layer: *layer, first, last });
    }

    /// The first of the picked frames, once they are dragged `by` frames: they stay in the cut.
    pub(super) fn frames_to(&self, clip: &Clip, by: i64) -> Option<u32> {
        let picked = self.picked_frames?;
        let furthest = i64::from(clip.out_point) - i64::from(picked.length());
        Some((i64::from(picked.first) + by).min(furthest).max(i64::from(clip.in_point)) as u32)
    }

    /// The commands, for `edit.batch`, that move the picked frames `by` frames; they stay picked
    /// where they go.
    pub(super) fn move_frames(&mut self, clip: &Clip, by: i64) -> Vec<Value> {
        let (Some(picked), Some(to)) = (self.picked_frames, self.frames_to(clip, by)) else { return Vec::new() };
        if to == picked.first {
            return Vec::new();
        }
        self.picked_frames = Some(Frames { first: to, last: to + picked.length() - 1, ..picked });
        let moved =
            |layer: &LayerId| json!({ "id": "exposure.move", "params": { "layer": layer.0, "frame": picked.first, "length": picked.length(), "to": to } });
        self.picked_boards.iter().map(moved).collect()
    }

    /// The picked frames dragged: let go, they are moved, and the keyframes picked with them,
    /// in one step.
    pub(super) fn drag_frames(&mut self, strip: Strip, actions: &mut Vec<Action>) {
        let Some((from, by)) = self.frames_drag else { return };
        let Some((shot, clip)) = strip.open.filter(|_| self.picked_frames.is_some()) else {
            self.frames_drag = None;
            return;
        };
        if strip.response.dragged() {
            let to = strip.response.interact_pointer_pos().map_or(by, |to| i64::from(strip.frame_at(to.x)) - i64::from(from));
            self.frames_drag = Some((from, to));
            return;
        }
        self.frames_drag = None;
        // As far as the frames go, which stay in the cut.
        let by = self.picked_frames.zip(self.frames_to(&clip, by)).map_or(0, |(picked, to)| i64::from(to) - i64::from(picked.first));
        let mut commands = self.move_frames(&clip, by);
        if !commands.is_empty() {
            commands.extend(self.move_keys(shot, &clip, by));
            actions.push(match &commands[..] {
                [one] => Action::Run("exposure.move", one["params"].clone()),
                _ => Action::Run("edit.batch", json!({ "commands": commands, "title": "Move Frames" })),
            });
        }
    }

    /// A click on nothing, and a drag there that picks nothing, moves the playhead.
    pub(super) fn seek_by_pointer(&self, ui: &egui::Ui, strip: Strip, boxing: bool, actions: &mut Vec<Action>) {
        let Strip { project, board, at, open, listed, response, frame_width, snapping, .. } = strip;
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || (response.dragged() && !boxing && self.frames_drag.is_none())) {
            // With snapping, a dragged playhead that comes within a few points of a shot's end,
            // a drawing, a keyframe of the camera or a marker goes to it. A click goes where
            // it is clicked.
            let under = strip.frame_at(pos.x);
            let reach = (SNAP_REACH / frame_width) as u32;
            let to = if snapping && response.dragged() { crate::timeline::caught(under, playhead_catches(project, board, under, reach), reach) } else { under };
            actions.push(Action::Seek(to));
            let pressed = if response.clicked() { Some(pos) } else { ui.input(|i| i.pointer.press_origin()).filter(|_| response.drag_started()) };
            let row = pressed.map(|pos| ((pos.y - strip.rows_top()) / ROW_HEIGHT).floor()).filter(|row| *row >= 0.0);
            if let (Some((listed_row, _)), Some((shot, _))) = (row.and_then(|row| listed.get(row as usize)), open) {
                actions.extend(board_for(shot, *listed_row, at.layer).map(Action::SelectLayer));
            }
        }
    }

    /// The box that picks, while it is pulled out.
    pub(super) fn paint_marquee(&self, strip: Strip) {
        let Strip { painter, theme, .. } = strip;
        if let Some((from, to)) = self.marquee {
            painter.rect(Rect::from_two_pos(from, to), 2.0, theme.accent.gamma_multiply(0.12), Stroke::new(1.0, theme.accent), egui::StrokeKind::Inside);
        }
    }
}

/// The playhead, over everything.
pub(super) fn paint_playhead(strip: Strip) {
    let Strip { at, painter, theme, size, .. } = strip;
    let origin = strip.origin();
    let x = strip.column(i64::from(at.frame));
    painter.vline(x, origin.y..=origin.y + size.y, Stroke::new(1.5, theme.accent));
    painter.add(egui::Shape::convex_polygon(vec![pos2(x - 5.0, origin.y), pos2(x + 5.0, origin.y), pos2(x, origin.y + 8.0)], theme.accent, Stroke::NONE));
}
