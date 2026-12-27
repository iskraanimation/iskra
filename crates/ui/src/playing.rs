//! Playing the shot and the film, with their sound in step. The frames kept for it are in
//! `playback.rs`.

use iskra_model::Shot;

use crate::dock::Page;
use crate::timeline::playback_frame;
use crate::{IskraApp, log, sound, timeline};

/// What is heard, and what is recorded: the player and the recorder, and what the app gave them
/// last. What plays, with sound or without, is `IskraApp::playing`.
pub(crate) struct SoundState {
    /// What is heard: the app's sound output asks it for samples (R7).
    pub(crate) player: std::sync::Arc<iskra_audio::Player>,
    /// A sound output is open, so playing follows the sound's clock.
    pub(crate) open: bool,
    /// The sounds that were read from their files, to be heard and drawn.
    pub(crate) files: sound::Sounds,
    /// The storyboard whose sound the player has, and the project's media as they were then:
    /// when either is another, the player is given the clips again.
    pub(crate) heard: Option<(std::sync::Arc<iskra_model::Storyboard>, Vec<std::sync::Arc<iskra_model::Media>>)>,
    /// The master volume the player's clips were given with.
    pub(crate) heard_volume: f32,
    /// While playing with sound: the time in the film, in seconds, that playing started at.
    /// The picture then follows the sound's clock.
    pub(crate) from: Option<f64>,
    /// The sound was stopped because the picture fell behind it while playing every frame: it
    /// starts again once the picture keeps time.
    waits: bool,
    /// The page and the playhead's frame that were last heard, to hear a moved playhead.
    heard_frame: Option<(Page, u32)>,
    /// The sound item that is being listened to from the media pool.
    pub(crate) listening: Option<iskra_model::MediaId>,
    /// What hears the sound input while a take is recorded, and the frame of the film the
    /// take was started on.
    pub(crate) recorder: std::sync::Arc<iskra_audio::Recorder>,
    pub(crate) recording_from: Option<u32>,
}

impl Default for SoundState {
    fn default() -> Self {
        Self {
            player: iskra_audio::Player::new(),
            open: false,
            files: sound::Sounds::default(),
            heard: None,
            heard_volume: 1.0,
            from: None,
            waits: false,
            heard_frame: None,
            listening: None,
            recorder: iskra_audio::Recorder::new(),
            recording_from: None,
        }
    }
}

impl IskraApp {
    /// Start playing from the current frame, or stop on it.
    pub(crate) fn toggle_play(&mut self, ctx: &egui::Context) {
        // Outside the stretch that plays, the film starts from its in point.
        if self.playing.is_none() && self.on_film() {
            let played = self.storyboard.and_then(|id| self.session.project().storyboard(id).map(|board| self.film_played(board)));
            if let Some((first, after)) = played.filter(|(first, after)| !(*first..*after).contains(&self.film_frame)) {
                self.film_frame = first.min(after.saturating_sub(1));
            }
        } else if self.playing.is_none()
            && let Some((first, after)) = self.shot().map(Shot::played).filter(|(first, after)| !(*first..*after).contains(&self.tools.frame))
        {
            // And so does a shot from its own.
            self.tools.frame = first.min(after.saturating_sub(1));
        }
        self.playing = match self.playing {
            Some(_) => None,
            None => Some((ctx.input(|i| i.time), self.playhead())),
        };
        self.sound.waits = false;
        if self.playing.is_some() {
            self.start_sound(self.playhead());
        }
    }

    /// The storyboard whose sound is heard: the one the Storyboard page shows, or elsewhere
    /// the one the shot that is worked on lies on. While a shot plays in the Preview panel, the
    /// one that lies on.
    fn sounding_board(&self) -> Option<std::sync::Arc<iskra_model::Storyboard>> {
        let project = self.session.project();
        let on = match (self.previewed(), self.on_film()) {
            (Some(shot), _) => project.storyboard_of(shot).map(|board| board.id),
            (None, true) => self.storyboard,
            (None, false) => self.shot.and_then(|shot| project.storyboard_of(shot)).map(|board| board.id),
        };
        project.storyboards.iter().find(|board| Some(board.id) == on).cloned()
    }

    /// When in the film, in seconds, a frame of this page's playhead is: on the Storyboard
    /// page it is a frame of the film; elsewhere a frame of the shot, which the shot's clip
    /// places in the film. `None` for a shot that is on no storyboard, which has no sound.
    fn film_time(&self, frame: u32) -> Option<f64> {
        let project = self.session.project();
        let fps = project.settings.frame_rate.as_f64();
        if self.on_film() {
            return Some(f64::from(frame) / fps);
        }
        let clip = *project.storyboard_of(self.shot?)?.clip(self.shot?)?;
        Some((f64::from(clip.start) + f64::from(frame) - f64::from(clip.in_point)) / fps)
    }

    /// Whether playing goes round again at the end: the Export page has a Loop of its own, the
    /// other pages the timelines'.
    pub(crate) fn looping(&self) -> bool {
        if self.page == Page::Export { self.export_looping } else { self.switches.looping }
    }

    /// The stretch of the film that plays, its first frame and the one after its last: on
    /// the Storyboard page between its in and out points, if it has them; on the Export page
    /// all of it, as it is rendered.
    pub(crate) fn film_played(&self, board: &iskra_model::Storyboard) -> (u32, u32) {
        match self.page {
            Page::Export => (0, board.end().max(1)),
            _ => board.played(),
        }
    }

    /// Put the playhead on the first frame of the shot before or after the one it is on, in
    /// the film's cut; playing, the film plays on from there.
    pub(crate) fn step_shot(&mut self, ctx: &egui::Context, later: bool) {
        let Some(board) = self.storyboard.and_then(|id| self.session.project().storyboard(id).cloned()) else { return };
        let starts: Vec<u32> = board.clips().iter().map(|clip| clip.start).collect();
        let at = self.film_frame;
        let to = if later { starts.iter().copied().find(|start| *start > at) } else { starts.iter().copied().rev().find(|start| *start < at) };
        let Some(to) = to else { return };
        let playing = self.playing.is_some();
        if playing {
            self.toggle_play(ctx);
        }
        self.film_frame = to;
        self.follow_playhead();
        if playing {
            self.toggle_play(ctx);
        }
    }

    /// Start the sound with the picture, from a frame of this page's playhead.
    fn start_sound(&mut self, frame: u32) {
        self.stop_preview();
        self.sound.listening = None;
        self.sync_sound(false);
        match self.film_time(frame).filter(|_| self.sound.open) {
            Some(from) => {
                self.sound.player.play(from);
                self.sound.from = Some(from);
            }
            None => {
                self.sound.player.stop();
                self.sound.from = None;
            }
        }
    }

    /// The sound a shot hears, for its timeline: a row for each sound track of its storyboard
    /// that has sound under the shot, with what a waveform draws on each of the shot's frames.
    pub(crate) fn shot_sound(&mut self, shot: &Shot) -> Vec<timeline::SoundRow> {
        let project = self.session.project().clone();
        let Some((board, clip)) = project.storyboard_of(shot.id).and_then(|board| Some((board, *board.clip(shot.id)?))) else { return Vec::new() };
        let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
        let frame = 1.0 / project.settings.frame_rate.as_f64();
        // The frame of the film that a frame of the shot is, if the film has got that far.
        let film = |at: u32| (i64::from(clip.start) + i64::from(at) - i64::from(clip.in_point)).try_into().ok();
        let mut rows = Vec::new();
        for (index, track) in board.sound.iter().enumerate() {
            let (mut peaks, mut clips) = (vec![None; shot.duration as usize], Vec::new());
            for sound in &track.clips {
                // Under the shot, it is among those whose volume the row's menu sets.
                let (first, after) = (film(0).unwrap_or(0), film(shot.duration).unwrap_or(0));
                if sound.start < after && sound.end() > first {
                    clips.push((sound.id.0, project.media(sound.media).map_or("?".to_string(), |media| media.name.clone()), sound.gain));
                }
                let Some(wave) = project.media(sound.media).and_then(|media| self.sound.files.peaks(media, folder.as_deref(), frame)) else { continue };
                for (at, peak) in peaks.iter_mut().enumerate() {
                    let Some(on): Option<u32> = film(at as u32) else { continue };
                    if on >= sound.start && on < sound.end() {
                        *peak = wave.get((sound.offset + on - sound.start) as usize).map(|[low, high]| [low * sound.gain.min(1.0), high * sound.gain.min(1.0)]);
                    }
                }
            }
            if peaks.iter().any(Option::is_some) {
                rows.push(timeline::SoundRow { name: track.name.clone(), storyboard: board.id.0, track: index, mute: track.mute, clips, peaks });
            }
        }
        rows
    }

    /// Keep the player in step with the app: it has the clips of the storyboard that is
    /// heard here, it is silent when nothing plays, and a playhead that is dragged lets what is
    /// under it be heard for a moment. `dragging` says whether the pointer is held down: a
    /// playhead that jumps, by a click, a key or a change of page, is not heard.
    pub(crate) fn sync_sound(&mut self, dragging: bool) {
        if self.sound.listening.is_some() {
            return;
        }
        let project = self.session.project().clone();
        let board = self.sounding_board();
        // The Export page's Mute is heard on that page alone, the Preview panel's on its shot.
        let previewed = self.previewed().is_some();
        let muted = if previewed { self.preview.bar.muted } else { self.muted && self.page == Page::Export };
        let volume = if muted { 0.0 } else { project.settings.volume };
        let same = volume == self.sound.heard_volume
            && match (&self.sound.heard, &board) {
                (Some((heard, media)), Some(board)) => std::sync::Arc::ptr_eq(heard, board) && *media == project.media,
                (None, None) => true,
                _ => false,
            };
        if !same {
            let (folder, fps) = (self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf), project.settings.frame_rate.as_f64());
            let mut clips = Vec::new();
            for track in board.iter().flat_map(|board| &board.sound).filter(|track| !track.mute) {
                for clip in &track.clips {
                    let Some(sound) = project.media(clip.media).and_then(|media| self.sound.files.get(media, folder.as_deref())) else { continue };
                    let seconds = |frames: u32| f64::from(frames) / fps;
                    clips.push(iskra_audio::Clip {
                        sound,
                        start: seconds(clip.start),
                        offset: seconds(clip.offset),
                        length: seconds(clip.length),
                        gain: clip.gain * volume,
                    });
                }
            }
            self.sound.player.set_clips(clips);
            self.sound.heard = board.map(|board| (board, project.media.clone()));
            self.sound.heard_volume = volume;
        }
        if previewed {
            self.sound.heard_frame = None;
        } else if self.playing.is_none() {
            self.sound.from = None;
            if self.sound.player.position().is_some() {
                self.sound.player.stop();
            }
            // A playhead that is dragged along: what is under it is heard for a moment. Coming
            // to another page, or jumping to a frame, is silent.
            let now = (self.page, self.playhead());
            if dragging
                && self.sound.heard_frame.is_some_and(|heard| heard.0 == now.0 && heard.1 != now.1)
                && self.sound.open
                && let Some(at) = self.film_time(now.1)
            {
                self.sound.player.scrub(at);
            }
            self.sound.heard_frame = Some(now);
        } else {
            self.sound.heard_frame = None;
        }
    }

    /// Hold what the bars and Properties show while the shot plays, or while a press moves the
    /// playhead: at the frame from before, until playing stops and the button is let go.
    pub(crate) fn hold_panels(&mut self, ui: &egui::Ui) {
        let now = (self.playhead(), self.tools.frame);
        let (pressed, down) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.any_down()));
        if pressed {
            self.pressed_at = Some(now);
        }
        if !down {
            self.pressed_at = None;
        }
        // The frame of the shot that is seen has to change: a shot moved or trimmed on the
        // storyboard timeline takes the film's playhead along, on the same frame of the shot,
        // and that holds nothing.
        let dragged = self.pressed_at.filter(|at| at.1 != now.1);
        self.held = match (self.playing.is_some(), dragged) {
            (false, None) => None,
            (true, _) => self.held.or(dragged).or(Some(now)),
            (false, Some(at)) => self.held.or(Some(at)),
        };
        // Let go, the panels show the frame it stopped on, without waiting for another event.
        if self.held.is_none() && self.was_held {
            ui.ctx().request_repaint();
        }
        self.was_held = self.held.is_some();
    }

    /// The shot's frame that Properties and the bars show: the playhead's, but while it plays
    /// or is dragged the one it was on before.
    pub(crate) fn panel_frame(&self) -> u32 {
        self.held.map_or(self.tools.frame, |(_, frame)| frame)
    }

    /// While playing, show the frame the clock says; or, playing every frame, the next one
    /// where the picture is behind, so that none is skipped.
    pub(crate) fn play(&mut self, ui: &egui::Ui) {
        let Some((started, from)) = self.playing else { return };
        let project = self.session.project().clone();
        // On the Storyboard page it is the film that plays, from shot to shot: the stretch
        // between its in and out points, if it has them, else all of it.
        let (first, after) = match self.on_film() {
            true => self.storyboard.and_then(|id| project.storyboard(id)).map_or((0, 1), |board| self.film_played(board)),
            false => self.shot().map_or((0, 1), Shot::played),
        };
        let duration = after - first;
        // With sound playing, the picture follows the sound's clock: what is seen is what is heard.
        let now = ui.input(|i| i.time);
        let elapsed = match (self.sound.from, self.sound.player.position()) {
            (Some(from), Some(heard)) => heard - from,
            _ => now - started,
        };
        // Within the stretch, frames are counted from its first.
        let looping = self.looping();
        let mut within = playback_frame(from.saturating_sub(first), elapsed, project.settings.frame_rate.as_f64(), duration, looping);
        // Playing every frame, a picture that is behind its time goes on to the next frame
        // alone, and the clock starts again from there: the playhead waits for a frame that
        // is slow to make. The sound can't wait: it stops while the picture is behind, and
        // goes on from the frame that is seen once the picture keeps time again.
        let shown = self.playhead().checked_sub(first).filter(|shown| *shown < duration);
        if let (true, Some(target), Some(shown)) = (self.prefs.play_every_frame, within, shown) {
            // With sound heard, its clock goes on in steps as the sound card asks for more: the
            // picture is behind only when it is more than a quarter of a second late.
            let late = if self.sound.from.is_some() { (project.settings.frame_rate.as_f64() / 4.0).ceil() as u32 } else { 1 };
            let behind = (target + duration - shown) % duration > late;
            if behind {
                let next = shown + 1;
                within = if next < duration {
                    Some(next)
                } else if looping {
                    Some(0)
                } else {
                    None
                };
                if let Some(next) = within {
                    self.playing = Some((now, next + first));
                }
                if self.sound.from.is_some() {
                    self.sound.player.stop();
                    (self.sound.from, self.sound.waits) = (None, true);
                }
            } else if std::mem::take(&mut self.sound.waits) {
                self.start_sound(target + first);
            }
        }
        match within.map(|frame| frame + first) {
            Some(frame) => {
                // Round the loop, the sound starts again with the picture.
                if frame < self.playhead() && self.sound.from.is_some() {
                    self.playing = Some((now, frame));
                    self.start_sound(frame);
                }
                self.set_playhead(frame);
                ui.ctx().request_repaint();
            }
            None => {
                self.set_playhead(after.saturating_sub(1));
                self.playing = None;
            }
        }
    }

    /// Keep count of how the playback goes, and say it in the log when it stops.
    pub(crate) fn tally_playback(&mut self, ui: &egui::Ui) {
        let now = ui.input(|i| i.time);
        let playhead = self.playhead();
        match (&mut self.played, self.playing.is_some()) {
            (Some(played), true) => played.frame(now, playhead),
            (None, true) => self.played = Some(log::Playback::new(now, playhead, self.prefs.viewport_on_card)),
            (Some(_), false) => {
                let what = match self.on_film() {
                    true => self.storyboard.and_then(|id| self.session.project().storyboard(id)).map(|board| format!("the storyboard `{}`", board.name)),
                    false => self.shot().map(|shot| format!("`{}`", shot.name)),
                };
                let rate = self.session.project().settings.frame_rate.as_f64();
                if let Some(said) = self.played.take().and_then(|played| played.said(what.as_deref().unwrap_or("the shot"), rate)) {
                    self.log.say(said);
                }
            }
            (None, false) => {}
        }
    }
}
