//! The storyboard timeline as one frame of the window has it: where the film's frames, the rows
//! and the tracks are, and what a drag on nothing asks for.

use egui::{Pos2, Rect, Stroke, Vec2, pos2};
use iskra_model::{Clip, Project, Shot, ShotId, Storyboard};

use super::{Action, Grip, Playhead, RULER_HEIGHT, SNAP_REACH, SOUND_HEIGHT, StoryboardView, ZOOM, board_for, playhead_catches};
use crate::theme::Theme;
use crate::timeline::{ROW_HEIGHT, Row};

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
    pub(super) fn pick_nothing(&mut self) {
        (self.picked_shots, self.picked_sounds, self.picked_keys) = (Vec::new(), Vec::new(), Vec::new());
    }

    /// Ctrl and the wheel over the frames zoom them, as on the animation timeline.
    pub(super) fn zoom_by_wheel(&mut self, ui: &egui::Ui, strip: Strip) {
        let Strip { response, frame_width, .. } = strip;
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && ui.rect_contains_pointer(response.rect) {
            self.frame_width = Some((frame_width * zoom).clamp(*ZOOM.start(), *ZOOM.end()));
        }
    }

    /// A drag that starts on the shot track, on the camera's row or on the sound tracks,
    /// where there is nothing, pulls out a box that picks what it touches. One that starts
    /// on the ruler or on a layer's row moves the playhead, as a click does anywhere. Whether
    /// there is such a box now, and in `strip` what it touches once it is let go.
    pub(super) fn pull_box(&mut self, ui: &egui::Ui, strip: &mut Strip) -> bool {
        let (response, origin, rows_top) = (strip.response, strip.origin(), strip.rows_top());
        let camera_top = rows_top + ROW_HEIGHT * strip.listed.len() as f32;
        let press = ui.input(|i| i.pointer.press_origin());
        let boxing = response.dragged() && press.is_some_and(|press| (press.y >= origin.y + RULER_HEIGHT && press.y < rows_top) || press.y >= camera_top);
        if let (true, Some(from), Some(to)) = (boxing, press, response.interact_pointer_pos()) {
            self.marquee = Some((from, to));
        }
        if response.clicked() {
            self.pick_nothing();
        }
        // What is touched by the box, once it is let go.
        strip.pulled = self.marquee.filter(|_| !boxing).map(|(from, to)| Rect::from_two_pos(from, to));
        if strip.pulled.is_some() {
            self.marquee = None;
            if !ui.input(|i| i.modifiers.shift) {
                self.pick_nothing();
            }
        }
        let several = self.picked_shots.len() + self.picked_sounds.len() > 1;
        let by_shot = self.drag.filter(|drag| several && drag.grip == Grip::Body && self.picked_shots.contains(&drag.shot)).map(|drag| drag.frames);
        let by_sound = self.sound_drag.filter(|drag| several && drag.grip == Grip::Body && self.picked_sounds.contains(&drag.clip)).map(|drag| drag.frames);
        strip.along = by_shot.or(by_sound);
        boxing
    }

    /// A click on nothing, and a drag there that picks nothing, moves the playhead.
    pub(super) fn seek_by_pointer(&self, ui: &egui::Ui, strip: Strip, boxing: bool, actions: &mut Vec<Action>) {
        let Strip { project, board, at, open, listed, response, frame_width, snapping, .. } = strip;
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || (response.dragged() && !boxing)) {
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
