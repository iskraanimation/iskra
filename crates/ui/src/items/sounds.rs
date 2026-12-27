//! The sound tracks of the storyboard timeline, under the shots and the open shot's layers.

use egui::{Align2, CursorIcon, FontId, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{SoundClip, SoundTrack};
use serde_json::json;

use super::clips::grips;
use super::strip::Strip;
use super::{Action, Grip, SOUND_HEIGHT, SoundDrag, StoryboardView, Waves};

/// A sound clip as it is drawn: while it is dragged, where letting go would put it.
#[derive(Clone, Copy)]
struct Placed<'a> {
    clip: &'a SoundClip,
    /// The track it is on, and the one it is drawn on.
    index: usize,
    row: usize,
    /// Its first frame of the film and the one after its last, and how far into the sound it
    /// starts.
    start: i64,
    end: i64,
    offset: i64,
    block: Rect,
    /// It is lit: picked, or dragged.
    lit: bool,
    is_picked: bool,
}

impl StoryboardView {
    /// Each clip a block with its waveform, dragged to move it, by an end to trim it.
    pub(super) fn show_sound(&mut self, ui: &egui::Ui, strip: Strip, waves: Waves, actions: &mut Vec<Action>) {
        let Strip { board, response, painter, theme, size, .. } = strip;
        let (origin, sound_top) = (strip.origin(), strip.sound_top());
        #[cfg(test)]
        self.sound_clips.clear();
        for (index, track) in board.sound.iter().enumerate() {
            let top = sound_top + SOUND_HEIGHT * index as f32;
            let lane = Rect::from_min_max(pos2(origin.x, top), pos2(origin.x + size.x, top + SOUND_HEIGHT));
            painter.hline(lane.x_range(), lane.bottom(), Stroke::new(1.0, theme.border));
            let on_lane = ui.interact(lane, response.id.with(("sound track", index)), Sense::click());
            if let Some(pos) = on_lane.interact_pointer_pos().filter(|_| on_lane.clicked()) {
                actions.push(Action::Seek(strip.frame_at(pos.x)));
            }
            on_lane.context_menu(|ui| {
                if ui.button(if track.mute { "Unmute the Track" } else { "Mute the Track" }).clicked() {
                    actions.push(Action::Run("sound.setTrack", json!({ "storyboard": board.id.0, "track": index, "mute": !track.mute })));
                    ui.close();
                }
                if ui.button("Remove the Track").on_hover_text("With the clips on it. The sound items stay in the project").clicked() {
                    actions.push(Action::Run("sound.setTrack", json!({ "storyboard": board.id.0, "track": index, "remove": true })));
                    ui.close();
                }
            });
            for clip in &track.clips {
                let placed = self.place_sound(strip, clip, index);
                #[cfg(test)]
                self.sound_clips.push((clip.id, placed.block));
                if strip.pulled.is_some_and(|pulled| pulled.intersects(placed.block)) && !placed.is_picked {
                    self.picked_sounds.push(clip.id);
                }
                paint_sound(strip, track, placed, waves);
                for (grip, rect, cursor) in grips(placed.block) {
                    self.hold_sound(ui, strip, placed, (grip, rect, cursor), actions);
                }
            }
        }
    }

    /// Where a clip is drawn.
    fn place_sound<'a>(&self, strip: Strip, clip: &'a SoundClip, index: usize) -> Placed<'a> {
        let Strip { project, along, .. } = strip;
        // While this clip is dragged it shows where letting go would put it.
        let dragged = self.sound_drag.filter(|drag| drag.clip == clip.id);
        let is_picked = self.picked_sounds.contains(&clip.id);
        let (mut start, mut end, mut offset) = (i64::from(clip.start), i64::from(clip.end()), i64::from(clip.offset));
        let whole = project.media(clip.media).map_or(i64::from(clip.length), |media| i64::from(media.kind.length(project.settings.frame_rate)));
        match dragged.map_or((Grip::Body, along.filter(|_| is_picked).unwrap_or(0)), |drag| (drag.grip, drag.frames)) {
            (Grip::Body, frames) => (start, end) = ((start + frames).max(0), (start + frames).max(0) + end - start),
            // An end is dragged no further than the sound goes.
            (Grip::In, frames) => {
                let by = frames.clamp(-offset.min(start), end - start - 1);
                (start, offset) = (start + by, offset + by);
            }
            (Grip::Out, frames) => end = (end + frames).clamp(start + 1, start + whole - offset),
        }
        let row = dragged.filter(|drag| drag.grip == Grip::Body).map_or(index, |drag| drag.track);
        let block_top = strip.sound_top() + SOUND_HEIGHT * row as f32;
        let block = Rect::from_min_max(pos2(strip.column(start), block_top), pos2(strip.column(end), block_top + SOUND_HEIGHT)).shrink(1.5);
        Placed { clip, index, row, start, end, offset, block, lit: dragged.is_some() || is_picked, is_picked }
    }

    /// A clip taken by one of its grips: clicked or dragged, and its menu.
    fn hold_sound(&mut self, ui: &egui::Ui, strip: Strip, placed: Placed, (grip, rect, cursor): (Grip, Rect, CursorIcon), actions: &mut Vec<Action>) {
        let Strip { board, response, frame_width, shift, .. } = strip;
        let Placed { clip, index, row, start, end, offset, is_picked, .. } = placed;
        let held = ui.interact(rect, response.id.with(("sound", clip.id.0, grip as u8)), Sense::click_and_drag()).on_hover_cursor(cursor);
        if held.clicked() && shift {
            match self.picked_sounds.iter().position(|picked| *picked == clip.id) {
                Some(at) => drop(self.picked_sounds.remove(at)),
                None => self.picked_sounds.push(clip.id),
            }
        } else if let Some(pos) = held.interact_pointer_pos().filter(|_| held.clicked()) {
            (self.picked_shots, self.picked_sounds, self.picked_keys) = (Vec::new(), vec![clip.id], Vec::new());
            actions.push(Action::Seek(strip.frame_at(pos.x)));
        }
        held.context_menu(|ui| {
            // How loud the clip is: 100% is as it was recorded.
            ui.horizontal(|ui| {
                ui.weak("Volume");
                if let Some(gain) = crate::sound::volume_slider(ui, &mut self.volume_edit, clip.id.0, clip.gain) {
                    actions.push(Action::Run("sound.setClip", json!({ "clip": clip.id.0, "gain": gain })));
                }
            });
            if ui.button("Delete").on_hover_text("Takes the clip off the track. The sound item stays in the project").clicked() {
                actions.push(Action::Run("sound.delete", json!({ "clip": clip.id.0 })));
                ui.close();
            }
        });
        if held.drag_started() && !self.sound_locked.contains(&index) {
            self.sound_drag = Some(SoundDrag { clip: clip.id, grip, frames: 0, track: index });
            if !is_picked {
                (self.picked_shots, self.picked_sounds, self.picked_keys) = (Vec::new(), vec![clip.id], Vec::new());
            }
        }
        let Some(drag) = self.sound_drag.as_mut().filter(|drag| drag.clip == clip.id && drag.grip == grip) else { return };
        if let (Some(now), Some(from)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
            drag.frames = ((now.x - from.x) / frame_width).round() as i64;
            // One row past the last makes a new track.
            drag.track = (((now.y - strip.sound_top()) / SOUND_HEIGHT).floor().max(0.0) as usize).min(board.sound.len());
        }
        if held.drag_stopped() {
            let moved = (start != i64::from(clip.start), end != i64::from(clip.end()), row != index);
            let frames = self.sound_drag.map_or(0, |drag| drag.frames);
            self.sound_drag = None;
            // One of several that are picked, dragged by its body, takes them all.
            if grip == Grip::Body && self.picked_shots.len() + self.picked_sounds.len() > 1 {
                if frames != 0 || row != index {
                    actions.push(Action::Run("edit.batch", self.move_picked(board, frames, Some((clip.id, row)))));
                }
                return;
            }
            let params = match (grip, moved) {
                (_, (false, false, false)) => return,
                (Grip::Body, _) => json!({ "clip": clip.id.0, "start": start, "track": row }),
                (Grip::In, _) => json!({ "clip": clip.id.0, "start": start, "offset": offset, "length": end - start }),
                (Grip::Out, _) => json!({ "clip": clip.id.0, "length": end - start }),
            };
            actions.push(Action::Run("sound.setClip", params));
        }
    }
}

/// The clip, with its waveform and its name.
fn paint_sound(strip: Strip, track: &SoundTrack, placed: Placed, waves: &mut dyn FnMut(iskra_model::MediaId) -> Option<std::sync::Arc<Vec<[f32; 2]>>>) {
    let Strip { project, painter, theme, frame_width, .. } = strip;
    let Placed { clip, start, end, offset, block, lit, .. } = placed;
    let fill = if track.mute { theme.surface_raised } else { theme.selection };
    painter.rect(block, 3.0, fill, Stroke::new(1.0, if lit { theme.accent } else { theme.border }), egui::StrokeKind::Inside);
    // The waveform: a line a frame, from the lowest to the highest value in it.
    let inside = painter.with_clip_rect(block);
    if let Some(peaks) = waves(clip.media) {
        let (middle, half) = (block.center().y, block.height() / 2.0 - 2.0);
        for frame in 0..(end - start).max(0) {
            let Some([low, high]) = peaks.get((offset + frame) as usize) else { break };
            let x = strip.column(start + frame) + frame_width / 2.0;
            let (from, to) = (middle - high.clamp(-1.0, 1.0) * half * clip.gain.min(1.0), middle - low.clamp(-1.0, 1.0) * half * clip.gain.min(1.0));
            inside.vline(x, from.min(to - 1.0)..=to, Stroke::new(frame_width - 1.0, theme.text_muted));
        }
    }
    let name = project.media(clip.media).map_or("?", |media| media.name.as_str());
    inside.text(block.left_top() + vec2(4.0, 1.0), Align2::LEFT_TOP, name, FontId::proportional(10.0), theme.text);
}
