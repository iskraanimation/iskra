//! Panels that show the project's items (plan §7.2): the storyboard timeline, a film editor's
//! timeline with the shots as clips and one playhead; and the layers panel, which lists the
//! layers of the shot under the playhead. The bins and the media pool are in `media`.

mod clips;
mod rows;
mod ruler;
mod sounds;
mod strip;
mod transitions;

use egui::{Color32, CursorIcon, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{Interp, LayerId, MediaId, MediaKind, Node, PegId, Project, Shot, ShotId, SoundClipId, Status, Storyboard, StoryboardId};
use serde_json::{Value, json};

use self::strip::Strip;
use crate::theme::{self, Theme};
use crate::timeline::{Keyed, ROW_HEIGHT, Row};

/// What the user asked for in one of these panels. The app carries it out.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Run(&'static str, Value),
    /// Make this the shot the viewer and the timeline show.
    SelectShot(ShotId),
    /// Put the storyboard's playhead on this frame of the film.
    Seek(u32),
    /// Make this the layer that is drawn on.
    SelectLayer(LayerId),
    /// Put the open shot's camera in hand: the peg that moves it, with the Camera tool.
    SelectCamera,
    /// Run one of the app's commands, by its id, as the menus and the keys do.
    Command(&'static str),
    /// What a part of the bar shared with the other bars asked for (see `bar::Asked`).
    Bar(crate::bar::Asked),
    /// Split this shot on this frame of its own: the razor's click on its clip.
    Split(ShotId, u32),
    /// Show this shot on the Animation page.
    OpenShot(ShotId),
    /// Put this shot at this place among the storyboard's shots (0 is the first).
    Reorder(ShotId, usize),
    /// Show this storyboard on the Storyboard page.
    OpenStoryboard(StoryboardId),
    /// Send these shots out as files of their own, once the user has said where to.
    SendOut(Vec<ShotId>),
    /// Open the Rename Shots window on these shots.
    RenameShots(Vec<ShotId>),
    /// Give a shot its role for the Game export; made the rig of the character of this name,
    /// or of the one it is of or its only one, once the user agrees to its keys going.
    SetRole(ShotId, iskra_model::ShotRole, Option<String>),
    /// Bring a shot back from a file the user picks: this one, or the one the file is of.
    BringBack(Option<ShotId>),
    /// Items of the media pool are being dragged, to be put into a bin.
    Drag(Vec<iskra_model::Item>),
    /// Delete these items of the media pool, in one step, once the user has said yes.
    Delete(Vec<iskra_model::Item>),
    /// Point a media item at another file, which the user picks.
    Relink(iskra_model::MediaId),
    /// Read the files of these media items again.
    Refresh(Vec<iskra_model::MediaId>),
    /// Ask for a file with what is spoken in this sound, and give the sound that transcript.
    Transcript(iskra_model::MediaId),
    /// Put a picture or an image sequence into the shot that is worked on, as a layer.
    Place(iskra_model::MediaId),
    /// Listen to a sound item, or stop listening to it.
    Listen(iskra_model::MediaId),
    /// Start recording sound from the playhead on; with `true` the film plays meanwhile.
    Record(bool),
    /// End the take, and lay it under the shots where it was started.
    StopRecording,
}

/// The colour of a shot's status, the same in both themes: as the user set it, or its own.
pub fn status_color(ctx: &egui::Context, status: Status) -> egui::Color32 {
    let role = match status {
        Status::Board => theme::Role::StatusBoard,
        Status::Out => theme::Role::StatusOut,
        Status::Animation => theme::Role::StatusAnimation,
        Status::Post => theme::Role::StatusPost,
        Status::Final => theme::Role::StatusFinal,
    };
    Theme::of(ctx).colour(role)
}

/// A shot's status in words, with whom it is while it is out.
pub fn status_text(shot: &Shot) -> String {
    match (&shot.out_to, shot.status) {
        (Some(to), Status::Out) => format!("Out with {to}"),
        (_, status) => status.label().to_string(),
    }
}

/// Points per frame on the storyboard timeline.
/// What Delete does to a shot on the storyboard timeline (the user's, 2026-12-09).
const REMOVE_HINT: &str = "Take the shot off the storyboard. It stays in the project, in the media pool, where it is deleted";

const FRAME_WIDTH: f32 = 3.0;
/// The fewest and the most points a frame can be zoomed to: at its widest, a frame as wide
/// as the animation timeline's widest cell.
pub(crate) const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=64.0;
/// How near, in points, a dragged clip's end comes to another's before it is caught by it.
const SNAP_REACH: f32 = 8.0;
const CLIP_HEIGHT: f32 = 40.0;
const RULER_HEIGHT: f32 = 18.0;
/// How much of each end of a clip is its trim handle.
const EDGE_WIDTH: f32 = 6.0;
/// How wide the column of names is: as on the Animation page's timeline.
const NAMES_WIDTH: f32 = 150.0;
/// The narrowest and the widest the column of names is dragged to.
const NAMES_RANGE: std::ops::RangeInclusive<f32> = 90.0..=600.0;

/// A row of the column of names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameRow {
    /// The one track of shots.
    Shots,
    /// One of the open shot's boards, or of what carries or bends them.
    Of(Row),
    /// The open shot's camera.
    Camera,
    /// A sound track, counted from the top.
    Sound(usize),
}

/// How a row of the column of names is drawn.
struct Named<'a> {
    row: NameRow,
    high: f32,
    name: &'a str,
    text: egui::RichText,
    selected: bool,
    /// How far in it is, under what it hangs on.
    depth: usize,
    /// Every row of a node keeps a place for the arrow that folds it, so that the names stay
    /// in line; and whether it is folded, where there is something to fold.
    arrow: Option<Option<bool>>,
    icon: Option<(&'static str, &'static str)>,
    /// How much of its right end is for its switches.
    switches: f32,
}

impl<'a> Named<'a> {
    /// A track's row, which is of no node of the shot.
    fn track(row: NameRow, high: f32, name: &'a str) -> Named<'a> {
        let text = egui::RichText::new(name).size(12.0);
        Named { row, high, name, text, selected: false, depth: 0, arrow: None, icon: None, switches: 48.0 }
    }
}

/// How high a sound track's row is.
const SOUND_HEIGHT: f32 = 30.0;

/// What a waveform draws of a sound item: the lowest and the highest value of each frame of
/// the film it lasts. `None` for a sound whose file can't be read.
pub type Waves<'a> = &'a mut dyn FnMut(MediaId) -> Option<std::sync::Arc<Vec<[f32; 2]>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// The whole clip, to move it.
    Body,
    /// Its start: the in point.
    In,
    /// Its end: the out point.
    Out,
}

/// A clip being dragged, and by how many frames so far.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ClipDrag {
    shot: ShotId,
    grip: Grip,
    frames: i64,
}

/// A sound clip being dragged, by how many frames so far, and the track the pointer is over.
/// The kinds of transition, as commands name them and as menus do.
const TRANSITIONS: [(&str, &str); 3] = [("crossDissolve", "Cross Dissolve"), ("dipToBlack", "Dip to Black"), ("dipToWhite", "Dip to White")];

/// A panel's mark being dragged along its shot's clip: whose, the frame the panel starts on,
/// and by how many frames so far.
#[derive(Clone, Copy)]
struct PanelDrag {
    shot: ShotId,
    frame: u32,
    frames: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SoundDrag {
    clip: SoundClipId,
    grip: Grip,
    frames: i64,
    track: usize,
}

/// What the storyboard timeline is showing.
#[derive(Clone, Copy)]
pub struct Playhead {
    /// The frame of the film the playhead is on.
    pub frame: u32,
    /// The shot under it, if it is on one, and the layer that is drawn on.
    pub shot: Option<ShotId>,
    pub layer: Option<LayerId>,
    /// Whether the camera is in hand, in place of the layer: its row is lit, and the keyframe
    /// commands key it.
    pub camera: bool,
    /// What the Animate part shows of what the keyframe commands work on, the layer in hand's
    /// peg or the camera.
    pub keying: crate::bar::Keying,
    /// Extend has a hold to take on to the playhead.
    pub extendable: bool,
    pub playing: bool,
    /// A take of sound is being recorded: how long it is so far, in seconds, and how loud
    /// what the input heard last was, from 0 to 1.
    pub recording: Option<(f64, f32)>,
}

/// The storyboard timeline (plan §7.2b): a film editor's timeline. One shot track with free
/// placement and one playhead, which runs along the film; the shot under it is the one the
/// viewer shows, and its layers open up under its clip as rows of drawings, at film time.
#[derive(Default)]
pub struct StoryboardView {
    /// Which parts of the bar are shown, and in what order: the app's preferences keep it,
    /// and hand it over before the timeline is shown.
    pub bar: crate::bar::BarLayout,
    /// Snap, Ripple, the Razor and Loop, the app's: handed over before the timeline is shown,
    /// and taken back as it is left (see `bar::Switches`). With Ripple the later shots move
    /// along to make room; off, they stay and what would run into them is refused.
    pub bar_switches: crate::bar::Switches,
    /// The frames of a shot that the playback cache has made and keeps ready, for the line on
    /// the ruler over its clip: the app hands them over before the timeline is shown.
    pub cached: (Option<ShotId>, Vec<u32>),
    /// Where that line was drawn: the first frame of the film of each run, and the one after.
    #[cfg(test)]
    pub cache_marks: Vec<(u32, u32)>,
    /// The start or the end of a board drawing's hold being dragged.
    hold_drag: Option<crate::timeline::HoldDrag>,
    /// Where each board drawing's hold handle was drawn: layer, the hold's first frame, the handle.
    #[cfg(test)]
    pub hold_handles: Vec<(LayerId, u32, Rect)>,
    /// And the handle on its start.
    #[cfg(test)]
    pub start_handles: Vec<(LayerId, u32, Rect)>,
    /// What the clips are coloured by, and the colours: the preferences', handed over before
    /// the timeline is shown and taken back after.
    pub clip_colours: crate::scenes::ClipColours,
    /// The colour each clip was drawn in, where it was its scene's or sequence's.
    #[cfg(test)]
    pub clip_fills: Vec<(ShotId, Color32)>,
    /// The Animate switch, the preferences': handed over before the storyboard is shown, and
    /// taken back as it is left.
    pub animate: bool,
    /// The Adjust switch beside it, handed over and taken back as `animate` is.
    pub adjust: bool,
    /// How long a new drawing holds, the preferences': handed over and taken back as `animate` is.
    pub hold: crate::prefs::NewDrawingHold,
    /// How the timing charts' lines are shown and dragged, handed over and taken back as
    /// `animate` is, the same on the Animation timeline.
    pub breakdowns: crate::breakdown::Breakdowns,
    /// A line of a timing chart being dragged.
    chart_drag: Option<crate::breakdown::ChartDrag>,
    /// Where each timing chart's line was drawn: whose row, the way's first frame, the line.
    #[cfg(test)]
    pub breakdown_lines: Vec<(KeyOwner, u32, Rect)>,
    /// The layers that are not to be drawn on: switched on their rows. They are the window's, not
    /// the project's. What is hidden is the shot's own (`Shot::hidden`), the same on the
    /// Animation timeline.
    pub locked: std::collections::BTreeSet<LayerId>,
    /// The pegs and groups whose rows are folded here, and the nodes opened by their `+` to a
    /// row for each of their values, by their ids. The window's too, and this page's own: the
    /// storyboard's group is folded on the Animation page to put the boards away there, which
    /// is not to put them away here.
    pub folded: std::collections::BTreeSet<u64>,
    pub opened: std::collections::BTreeSet<u64>,
    /// A folded row marks where what it puts away has keyframes, the preferences': handed over
    /// before the timeline is shown.
    pub folded_keys: bool,
    /// The shot track is locked: its clips are not moved or trimmed. And the sound tracks
    /// that are, by their places.
    pub shots_locked: bool,
    pub sound_locked: std::collections::BTreeSet<usize>,
    /// Where the switches of the rows were drawn: the row's name, what the switch is, its place.
    #[cfg(test)]
    pub switches: Vec<(String, &'static str, Rect)>,
    /// A marker being dragged along the ruler: the frame it is on, and by how many frames so far.
    marker_drag: Option<(u32, i64)>,
    /// The marker whose name is being typed in its menu, with the text so far.
    marker_name: Option<(u32, String)>,
    /// Where the markers were drawn, by their frames, and where the ends of the stretch that
    /// plays were, if one is set.
    #[cfg(test)]
    pub markers: Vec<(u32, Rect)>,
    /// Where the shots' retake notes were marked, by their shots and ids.
    #[cfg(test)]
    pub note_marks: Vec<(ShotId, u64, Rect)>,
    #[cfg(test)]
    pub range_ends: Option<(f32, f32)>,
    /// A take is recorded without the film playing meanwhile.
    pub record_still: bool,
    /// How many points a frame is wide, if the timeline was zoomed.
    pub frame_width: Option<f32>,
    /// The bar's Fit was clicked: the frames are made as wide as fits the whole film in.
    fitting: bool,
    /// Where the bar's Fit was drawn.
    #[cfg(test)]
    pub fit_button: Option<Rect>,
    /// How wide the column of names is, if its edge was dragged.
    pub names_wide: Option<f32>,
    /// The column's edge, where it is dragged.
    #[cfg(test)]
    pub names_edge: Option<Rect>,
    /// Where the bar's Add Key button was drawn.
    #[cfg(test)]
    pub key_button: Option<Rect>,
    /// The name that is being edited was opened just now: it is selected whole, once.
    rename_fresh: bool,
    /// How wide a frame was when the timeline was last shown, and how far it was scrolled
    /// sideways: zoomed, the playhead's frame stays where it is in the window.
    shown_width: f32,
    scrolled: f32,
    drag: Option<ClipDrag>,
    sound_drag: Option<SoundDrag>,
    /// Where sound from the media pool would be laid, as the timeline was last drawn.
    pub(crate) sound_drop: Option<crate::sound::SoundDrop>,
    panel_drag: Option<PanelDrag>,
    /// A transition being dragged longer or shorter: the edge it is kept on, and by how many
    /// frames so far.
    transition_drag: Option<(ShotId, iskra_model::Edge, i64)>,
    /// Where the transitions were drawn: the edge each is kept on, and its band.
    #[cfg(test)]
    pub transitions: Vec<(ShotId, iskra_model::Edge, Rect)>,
    /// Where the marks of the panels were drawn on their shots' clips: the shot, the frame of
    /// it the panel starts on, the mark.
    #[cfg(test)]
    pub panel_marks: Vec<(ShotId, u32, Rect)>,
    /// What is picked together on the timeline: shots, sound clips, and keyframes of the open
    /// shot's camera by their frames. Picked by a click with Shift held or by a box dragged
    /// out round them; one of them that is dragged takes the others along.
    pub(crate) picked_shots: Vec<ShotId>,
    /// Where the length of a transition was last offered to be typed, in its menu.
    #[cfg(test)]
    pub length_field: Option<Rect>,
    pub(crate) picked_sounds: Vec<SoundClipId>,
    pub(crate) picked_keys: Vec<(KeyOwner, u32)>,
    /// The frames of the open shot that are picked on its boards' rows, the same on each of the
    /// boards, the first the one they are of: by a click, by one with Shift from there on, or by
    /// a box over the rows. The Edit menu works on them, as on the Animation page.
    pub(crate) picked_frames: Option<crate::timeline::Frames>,
    pub(crate) picked_boards: Vec<LayerId>,
    /// The picked frames being dragged: the frame they were taken by, and how far they are.
    frames_drag: Option<(u32, i64)>,
    /// Where the picked frames were marked.
    #[cfg(test)]
    pub frame_marks: Vec<(LayerId, Rect)>,
    /// A volume that is being dragged: whose, a clip's by its id or the master's by 0, and
    /// what it is so far.
    volume_edit: Option<(u64, f32)>,
    /// The box that is being dragged out to pick with: where it was pressed, and where the
    /// pointer is.
    marquee: Option<(egui::Pos2, egui::Pos2)>,
    /// A keyframe being dragged: the shot, whose it is, the frame it is on, and the frame it
    /// would land on.
    key_drag: Option<(ShotId, KeyOwner, u32, u32)>,
    /// Where each of the camera's keyframes was drawn, by its frame of the shot.
    #[cfg(test)]
    pub camera_keys: Vec<(u32, Rect)>,
    /// Each keyframe a cycle repeats that was drawn, by its row and frame.
    #[cfg(test)]
    pub repeated_marks: Vec<(KeyOwner, u32)>,
    /// Where each of the keyframes of the boards' pegs was drawn, by the peg and its frame.
    #[cfg(test)]
    pub board_keys: Vec<(PegId, u32, Rect)>,
    /// And of the boards' bones.
    #[cfg(test)]
    pub bone_keys: Vec<(iskra_model::DeformerId, u32, Rect)>,
    /// The lines between the camera's keyframes that were drawn: from which frame of the
    /// shot to which.
    #[cfg(test)]
    pub camera_tweens: Vec<(u32, u32)>,
    /// The row whose name is being edited, with the text so far.
    renaming: Option<(NameRow, String)>,
    /// Where the arrows that fold were drawn, and the `+`s, by the ids of their nodes; and the
    /// marks on folded rows, by their frames.
    #[cfg(test)]
    pub arrows: Vec<(u64, Rect)>,
    #[cfg(test)]
    pub openers: Vec<(u64, Rect)>,
    #[cfg(test)]
    pub put_away_marks: Vec<(u64, u32)>,
    /// Where each row's name was drawn.
    #[cfg(test)]
    pub names: Vec<(String, Rect)>,
    /// Where each sound clip was drawn.
    #[cfg(test)]
    pub sound_clips: Vec<(SoundClipId, Rect)>,
    /// Where each clip was drawn, and where frame 0 of the film is.
    #[cfg(test)]
    pub clips: Vec<(ShotId, Rect)>,
    /// What each clip said of the styles its shot is shown in.
    #[cfg(test)]
    pub clip_styles: Vec<(ShotId, String)>,
    /// The character each clip said its shot is an animation of.
    #[cfg(test)]
    pub clip_characters: Vec<(ShotId, String)>,
    /// The shots whose clips were drawn lighter: every second one of the film.
    #[cfg(test)]
    pub lighter: Vec<ShotId>,
    #[cfg(test)]
    pub origin: egui::Pos2,
}

impl StoryboardView {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: &Project,
        board: &Storyboard,
        at: Playhead,
        waves: Waves,
        elsewhere: &mut dyn FnMut(&mut egui::Ui, &'static str),
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        // The bar's parts, each shown, hidden and put elsewhere by the bar itself.
        let mut bar = std::mem::take(&mut self.bar);
        let parts = bar.parts(crate::dock::Panel::Storyboard);
        let left = bar.show(ui, "storyboard bar", &parts, true, egui::Frame::NONE, |ui, part| match part {
            "play" => actions.extend(crate::bar::playback(ui, &mut self.bar_switches, at.playing, true).map(Action::Command)),
            "frame" => {
                // As the playhead goes, while it plays and is dragged too.
                ui.label(egui::RichText::new(format!("{:>5} / {:<5}", at.frame + 1, board.end())).font(theme::mono(12.0)))
                    .on_hover_text("The playhead's frame of the film, and the film's length");
            }
            "animate" => {
                let drawn = crate::bar::animate(ui, &mut self.animate, &mut self.adjust, at.keying);
                #[cfg(test)]
                {
                    self.key_button = Some(drawn.key);
                }
                actions.extend(drawn.asked.map(Action::Bar));
            }
            "breakdown" => {
                let shot = at.shot.and_then(|shot| project.shot(shot));
                if crate::breakdown::menu(ui, &mut self.breakdowns, shot.is_some() && !self.picked_keys.is_empty())
                    && let Some(shot) = shot
                {
                    let commands: Vec<Value> = self.picked_keys.iter().flat_map(|(owner, frame)| owner.charted(shot, *frame, &[])).collect();
                    if !commands.is_empty() {
                        actions.push(Action::Run("edit.batch", json!({ "commands": commands })));
                    }
                }
            }
            "drawings" => {
                actions.extend(crate::bar::drawings(ui, &mut self.hold, at.shot.map(|shot| shot.0), at.layer.is_some(), at.extendable).map(Action::Bar))
            }
            "shots" => {
                let hint = "A new shot right after this one, as long as it, with a layer to draw on. With Ripple the later shots make room";
                if ui.button("Insert Shot").on_hover_text(hint).clicked() {
                    actions.push(Action::Run(
                        "shot.new",
                        match at.shot {
                            Some(shot) => json!({ "after": shot.0, "boards": true, "ripple": self.bar_switches.ripple }),
                            None => json!({ "storyboard": board.id.0, "boards": true }),
                        },
                    ));
                }
                if let Some(shot) = at.shot {
                    if ui.button("Duplicate").on_hover_text("Copy the shot with its drawings, for a continuing action").clicked() {
                        actions.push(Action::Run("shot.duplicate", json!({ "shot": shot.0, "ripple": self.bar_switches.ripple })));
                    }
                    if ui.button("Delete").on_hover_text(REMOVE_HINT).clicked() {
                        actions.push(Action::Run("storyboard.remove", json!({ "shot": shot.0 })));
                    }
                }
            }
            "sound" => {
                // Sound is laid under the shots from the playhead on.
                let sounds: Vec<&iskra_model::Media> =
                    project.media.iter().map(|media| &**media).filter(|media| matches!(media.kind, MediaKind::Sound { .. })).collect();
                ui.menu_button("Add Sound", |ui| {
                    if sounds.is_empty() {
                        ui.weak("The project has no sound yet.\nFile › Import › Media… brings it in.");
                    }
                    for media in sounds {
                        if ui.button(&media.name).on_hover_text("Lay it on a sound track, starting at the playhead").clicked() {
                            actions.push(Action::Run("sound.place", json!({ "storyboard": board.id.0, "media": media.id.0, "start": at.frame })));
                            ui.close();
                        }
                    }
                });
                // Sound is recorded from the playhead on, and laid there when the take ends.
                match at.recording {
                    Some((seconds, level)) => {
                        let said = format!("Stop  {}:{:04.1}", (seconds / 60.0) as u32, seconds % 60.0);
                        let stop = ui.add(egui::Button::new(egui::RichText::new(said).color(Color32::WHITE)).fill(Color32::from_rgb(190, 50, 45)));
                        if stop.on_hover_text("End the take: it is kept in the project's Audio folder and laid under the shots where it was started").clicked()
                        {
                            actions.push(Action::StopRecording);
                        }
                        // How loud the input is.
                        let (meter, _) = ui.allocate_exact_size(vec2(40.0, 8.0), Sense::hover());
                        ui.painter().rect_filled(meter, 2.0, Theme::of(ui.ctx()).surface_raised);
                        let heard = Rect::from_min_size(meter.min, vec2(meter.width() * level.clamp(0.0, 1.0), meter.height()));
                        ui.painter().rect_filled(heard, 2.0, if level > 0.95 { Color32::from_rgb(219, 68, 55) } else { Color32::from_rgb(15, 157, 88) });
                    }
                    None => {
                        ui.menu_button("Record", |ui| {
                            let hint =
                                "Record from the system's sound input, from the playhead on. The take is kept as a WAV file in the project's Audio folder";
                            if ui.button("Record from the Playhead").on_hover_text(hint).clicked() {
                                actions.push(Action::Record(!self.record_still));
                                ui.close();
                            }
                            let mut plays = !self.record_still;
                            ui.checkbox(&mut plays, "Play the film meanwhile")
                                .on_hover_text("To speak a line to the picture. With headphones, or the input hears the film too");
                            self.record_still = !plays;
                        });
                    }
                }
            }
            "edit" => crate::bar::edit(ui, &mut self.bar_switches, true),
            "marks" | "range" => {
                let here = board.markers.iter().find(|marker| marker.frame == at.frame).map(|marker| marker.colour);
                let marks = crate::bar::Marks { of: ("storyboard", board.id.0), frame: at.frame, here, ranged: board.range.is_some() };
                let asked = if part == "marks" { crate::bar::markers(ui, Some(&marks)) } else { crate::bar::range(ui, Some(&marks)) };
                actions.extend(asked.map(Action::Bar));
            }
            "zoom" => {
                // 100% is a frame as wide as it starts.
                let range = ZOOM.start() / FRAME_WIDTH * 100.0..=ZOOM.end() / FRAME_WIDTH * 100.0;
                let percent = self.frame_width.unwrap_or(FRAME_WIDTH) / FRAME_WIDTH * 100.0;
                let zoomed = crate::bar::zoom(
                    ui,
                    percent,
                    range,
                    "How wide a frame is: at 100%, as it starts. Ctrl and the wheel over the frames zoom too",
                    "Fit the whole film in the timeline's width",
                );
                if let Some(percent) = zoomed.to {
                    self.frame_width = Some(percent / 100.0 * FRAME_WIDTH);
                }
                self.fitting |= zoomed.fit;
                #[cfg(test)]
                {
                    self.fit_button = Some(zoomed.fit_button);
                }
            }
            "volume" => {
                // The master volume, the project's: all of its sound, played and in a movie.
                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = 60.0;
                    ui.add(crate::icons::image("sound", crate::icons::BAR, crate::theme::Theme::of(ui.ctx()).text_muted))
                        .on_hover_text("Master Volume\nLoudness of all project sound, in playback and export.");
                    if let Some(volume) = crate::sound::volume_slider(ui, &mut self.volume_edit, 0, project.settings.volume) {
                        actions.push(Action::Run("project.setVolume", json!({ "volume": volume })));
                    }
                });
            }
            "name" => {
                ui.weak(&board.name);
            }
            // A part added to the bar that acts on the app: the app draws it.
            other => elsewhere(ui, other),
        });
        self.bar = bar;
        // What is left of the panel by its bars is the rows'.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(left.rest).id_salt("storyboard rows"));
        inside.set_clip_rect(left.rest.intersect(ui.clip_rect()));
        let ui = &mut inside;
        ui.separator();
        // The names stay on the left while the frames scroll sideways; up and down, both go
        // together.
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let column = self.names(ui, project, board, at, &mut actions);
                // Zoomed, the frames go apart from the playhead, which stays where it is in
                // the window: the timeline is scrolled by as much as its frame moved.
                let fitting = std::mem::take(&mut self.fitting);
                if fitting {
                    self.frame_width = Some((ui.available_width() / board.end().max(1) as f32).clamp(*ZOOM.start(), *ZOOM.end()));
                }
                let width = self.frame_width.unwrap_or(FRAME_WIDTH);
                let mut frames = egui::ScrollArea::horizontal().auto_shrink(false);
                if fitting {
                    frames = frames.horizontal_scroll_offset(0.0);
                } else if self.shown_width > 0.0 && width != self.shown_width {
                    frames = frames.scroll_offset(vec2((self.scrolled + at.frame as f32 * (width - self.shown_width)).max(0.0), 0.0));
                }
                let shown = frames.show(ui, |ui| self.track(ui, project, board, at, waves, &mut actions));
                (self.shown_width, self.scrolled) = (width, shown.state.offset.x);
                // The column's right edge, the line between the names and the frames, is
                // dragged to make it wider or narrower; a double click puts it back as it starts.
                let (theme, wide) = (Theme::of(ui.ctx()), column.width());
                let edge = Rect::from_x_y_ranges(column.right() - 3.0..=column.right() + 3.0, column.y_range());
                let held = ui.interact(edge, ui.id().with("names edge"), Sense::click_and_drag());
                let held = held
                    .on_hover_cursor(CursorIcon::ResizeHorizontal)
                    .on_hover_text("Drag to make the names wider or narrower. A double click puts the column back");
                if held.dragged() {
                    self.names_wide = Some((wide + held.drag_delta().x).clamp(*NAMES_RANGE.start(), *NAMES_RANGE.end()));
                }
                if held.double_clicked() {
                    self.names_wide = None;
                }
                let line = if held.dragged() || held.hovered() { Stroke::new(2.0, theme.accent) } else { Stroke::new(1.0, theme.border) };
                ui.painter().vline(column.right(), column.y_range(), line);
                #[cfg(test)]
                {
                    self.names_edge = Some(edge);
                }
            });
        });
        actions
    }

    /// The column of names (plan §7.13): a row for each row of the timeline, in its order.
    /// The shot track, the layers of the shot under the playhead, the sound tracks.
    fn names(&mut self, ui: &mut egui::Ui, project: &Project, board: &Storyboard, at: Playhead, actions: &mut Vec<Action>) -> Rect {
        let theme = Theme::of(ui.ctx());
        let open = at.shot.and_then(|id| Some((project.shot(id)?, *board.clip(id)?)));
        let listed = open.map(|(shot, _)| self.board_rows(shot)).unwrap_or_default();
        // The open shot has a row for its camera under its layers.
        let rows = listed.len() + usize::from(open.is_some());
        let height = RULER_HEIGHT + CLIP_HEIGHT + ROW_HEIGHT * rows as f32 + SOUND_HEIGHT * board.sound.len() as f32 + 4.0;
        #[cfg(test)]
        {
            self.names.clear();
            self.arrows.clear();
            self.openers.clear();
        }
        let wide = self.names_wide.unwrap_or(NAMES_WIDTH).clamp(*NAMES_RANGE.start(), *NAMES_RANGE.end());
        // The frame of the open shot that the playhead is on, for its keyframes.
        let shot_frame = |shot: &Shot, clip: &iskra_model::Clip| (clip.in_point + at.frame.saturating_sub(clip.start)).min(shot.duration.saturating_sub(1));
        let column = ui.allocate_ui_with_layout(vec2(wide, height), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (ruler, _) = ui.allocate_exact_size(vec2(wide, RULER_HEIGHT), Sense::hover());
            // A row dragged by its name: which, where the pointer is, and whether it is let go.
            let mut row_drag = None;
            // The tracks whose mute switch was clicked.
            let mut switched = Vec::new();
            let muted = theme.text_muted;
            let folded = self.folded.clone();
            // One row: its name, to click and to rename. What it gives is the room at its
            // right end for its switches.
            let mut named = |ui: &mut egui::Ui, of: Named| -> Option<egui::Ui> {
                let Named { row, high, name, text, selected, depth, arrow, icon, switches } = of;
                let (rect, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
                // A line under each track; the shot's rows have none, as on the Animation timeline.
                if !matches!(row, NameRow::Of(_)) {
                    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme.border));
                }
                #[cfg(test)]
                self.names.push((name.to_string(), rect));
                // A node the user gave a colour in the node view has a band of it at the left.
                if let (NameRow::Of(of), Some((shot, _))) = (row, open)
                    && let Some(colour) = of.colour(shot)
                {
                    ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(4.0, rect.height() - 2.0)), 1.0, colour);
                }
                let (mut space, mut slot) = rect.with_min_x(rect.left() + 4.0).shrink2(vec2(0.0, 1.0)).split_left_right_at_x(rect.right() - switches);
                if !matches!(row, NameRow::Of(_)) {
                    slot.max.x -= 6.0;
                }
                space.min.x += crate::timeline::INDENT * depth as f32;
                let across = egui::Layout::left_to_right(egui::Align::Center);
                let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(space).layout(across));
                // A name that is longer than its room is cut off there, clear of the switches.
                inside.set_clip_rect(space.intersect(ui.clip_rect()));
                if let Some(folds) = arrow {
                    let (slot, _) = inside.allocate_exact_size(vec2(12.0, high - 2.0), Sense::hover());
                    if let (Some(folded), NameRow::Of(of)) = (folds, row) {
                        let hint = if folded { "Show the rows of what is in it or under it" } else { "Put the rows of what is in it or under it away" };
                        let arrow = inside.put(slot, egui::Button::new(if folded { "›" } else { "⌄" }).frame(false).small()).on_hover_text(hint);
                        #[cfg(test)]
                        self.arrows.push((of.key(), arrow.rect));
                        if arrow.clicked() && !self.folded.remove(&of.key()) {
                            self.folded.insert(of.key());
                        }
                    }
                }
                if matches!(row, NameRow::Of(Row::Value(_))) {
                    inside.add_space(3.0);
                }
                if let Some((icon, hint)) = icon {
                    inside.add(crate::icons::image(icon, 12.0, muted)).on_hover_text(hint);
                    inside.add_space(3.0);
                }
                if let Some((_, text)) = self.renaming.as_mut().filter(|(renamed, _)| *renamed == row) {
                    let edit = inside.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if std::mem::take(&mut self.rename_fresh) {
                        // It opens selected whole, to be typed over.
                        edit.request_focus();
                        let mut state = egui::TextEdit::load_state(inside.ctx(), edit.id).unwrap_or_default();
                        let whole = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                        state.cursor.set_char_range(Some(whole));
                        state.store(inside.ctx(), edit.id);
                    } else if edit.lost_focus() {
                        // Enter keeps the new name; Escape, or the same name, changes nothing.
                        let keep = !inside.input(|i| i.key_pressed(egui::Key::Escape)) && text != name && !text.trim().is_empty();
                        if let Some((_, text)) = self.renaming.take().filter(|_| keep) {
                            actions.push(match row {
                                NameRow::Of(Row::Node(Node::Layer(layer))) => Action::Run("layer.rename", json!({ "layer": layer.0, "name": text })),
                                NameRow::Of(Row::Node(Node::Peg(peg))) => Action::Run("peg.rename", json!({ "peg": peg.0, "name": text })),
                                NameRow::Of(Row::Bones(bones, _)) => Action::Run("deformer.rename", json!({ "deformer": bones.0, "name": text })),
                                NameRow::Of(Row::Group(group)) => Action::Run("group.rename", json!({ "group": group.0, "name": text })),
                                NameRow::Sound(track) => Action::Run("sound.setTrack", json!({ "storyboard": board.id.0, "track": track, "name": text })),
                                NameRow::Shots | NameRow::Camera | NameRow::Of(_) => return None,
                            });
                        }
                    } else {
                        crate::form::keep_focus(&edit);
                    }
                    return None;
                }
                let label = inside.add(egui::Button::selectable(selected, text).truncate());
                match (row, open) {
                    (NameRow::Of(of), Some((shot, _))) if label.clicked() => actions.extend(board_for(shot, of, at.layer).map(Action::SelectLayer)),
                    (NameRow::Camera, _) if label.clicked() => actions.push(Action::SelectCamera),
                    _ => {}
                }
                // Dragged by its name onto another row, it goes over or under it, as on the
                // Animation timeline.
                if let NameRow::Of(of @ (Row::Node(_) | Row::Group(_))) = row {
                    let grip = label.interact(Sense::drag());
                    if grip.dragged() {
                        crate::drag_label(&grip.ctx, name);
                    }
                    if let Some(at) = grip.interact_pointer_pos().filter(|_| grip.dragged() || grip.drag_stopped()) {
                        row_drag = Some((std::collections::BTreeSet::from([of.key()]), at, grip.drag_stopped()));
                    }
                }
                // A board's menu: what is done to the layer, and a drawing on it.
                if let NameRow::Of(Row::Node(Node::Layer(layer))) = row {
                    let (index, count) = open.and_then(|(shot, _)| shot.place(layer)).unwrap_or((0, 0));
                    label.context_menu(|ui| {
                        if ui.button("Add New Layer").on_hover_text("A new board on top of the others").clicked() {
                            actions.push(Action::Command("layer.new"));
                            ui.close();
                        }
                        if ui.button("Add New Text Layer").on_hover_text("A new board of texts on top of the others").clicked() {
                            actions.push(Action::Command("layer.newText"));
                            ui.close();
                        }
                        if ui.button("Add New Drawing").on_hover_text("A new, empty drawing on this layer at the playhead").clicked() {
                            actions.push(Action::SelectLayer(layer));
                            actions.push(Action::Command("drawing.newDrawing"));
                            ui.close();
                        }
                        if ui.add_enabled(index + 1 < count, egui::Button::new("Move Down")).on_hover_text("Under the layer below it").clicked() {
                            actions.push(Action::Run("layer.move", json!({ "layer": layer.0, "index": index + 1 })));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Delete").on_hover_text("Delete the layer with its drawings").clicked() {
                            actions.push(Action::Run("layer.delete", json!({ "layer": layer.0 })));
                            ui.close();
                        }
                    });
                }
                // That of a row of keyframes: one on the playhead's frame, added or taken away.
                if let (NameRow::Of(of), Some((shot, clip))) = (row, open)
                    && let Some(keyed) = keys_of(of)
                {
                    let frame = shot_frame(shot, &clip);
                    label.context_menu(|ui| {
                        let there = keyed.frames(shot).contains(&frame);
                        // A value of a pose is keyed with the pose, and taken away alone.
                        let (title, command, params) = match (there, keyed) {
                            (true, Keyed::Peg(..)) => ("Remove Keyframe", "peg.removeKey", keyed.params(json!({ "frame": frame }))),
                            (true, _) => ("Remove Keyframe", "deformer.removeKey", keyed.params(json!({ "frame": frame }))),
                            (false, Keyed::Peg(..)) => ("Add Keyframe", "peg.setKey", keyed.params(json!({ "frame": frame }))),
                            (false, _) => ("Add Keyframe of the Pose", "deformer.setKey", json!({ "deformer": keyed.id(), "frame": frame })),
                        };
                        if ui.button(title).clicked() {
                            actions.push(Action::Run(command, params));
                            ui.close();
                        }
                    });
                }
                let renamed = matches!(row, NameRow::Of(Row::Node(_) | Row::Bones(..) | Row::Group(_)) | NameRow::Sound(_));
                if label.double_clicked() && renamed {
                    self.renaming = Some((row, name.to_string()));
                    self.rename_fresh = true;
                }
                if renamed {
                    label.on_hover_text("Double-click to rename");
                }
                Some(ui.new_child(egui::UiBuilder::new().id_salt(("switches", name, rect.top() as i32)).max_rect(slot).layout(across)))
            };
            // A small switch at the right of a row: an icon that is one of two, and whether
            // it was clicked.
            let mut flips: Vec<(String, &'static str, Rect)> = Vec::new();
            let mut switch = |ui: &mut egui::Ui, row: &str, what: &'static str, on: bool, icons: [&str; 2], hint: &str| -> bool {
                let tint = if on { theme.accent } else { muted };
                let button = ui.add(egui::Button::image(crate::icons::image(icons[usize::from(on)], 12.0, tint)).frame(false)).on_hover_text(hint);
                flips.push((row.to_string(), what, button.rect));
                button.clicked()
            };
            if let Some(mut row) = named(ui, Named::track(NameRow::Shots, CLIP_HEIGHT, "Shots")) {
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hint = if self.shots_locked { "The shots are locked: not moved or trimmed. Click to unlock" } else { "Lock the shots where they are" };
                    if switch(ui, "Shots", "lock", self.shots_locked, ["lock-open", "lock"], hint) {
                        self.shots_locked = !self.shots_locked;
                    }
                });
            }
            for &(listed_row, depth) in &listed {
                let Some((shot, _)) = open else { break };
                let under = boards_under(shot, listed_row);
                // The row's own eye, as on the Animation timeline; and whether what is on it is
                // hidden, by that or by the row of what carries it.
                let hidden = shot.hidden.contains(&listed_row.key());
                let gone = hidden || (!under.is_empty() && under.iter().all(|layer| shot.hides(*layer)));
                let locked = !under.is_empty() && under.iter().all(|layer| self.locked.contains(layer));
                let selected = row_selected(listed_row, at) && matches!(listed_row, Row::Node(_));
                let faint = |name: &str| egui::RichText::new(name).color(muted);
                // Written as on the Animation timeline: a value small and faint, a group
                // strong, and what is hidden or locked faint.
                let (name, text, icon) = match listed_row {
                    Row::Node(node) => {
                        let name = match node {
                            Node::Peg(peg) => shot.peg(peg).map(|peg| peg.name.clone()),
                            Node::Layer(layer) => shot.layer(layer).map(|layer| layer.name.clone()),
                        };
                        let name = name.unwrap_or_default();
                        let text = if gone || locked { faint(&name) } else { egui::RichText::new(&name) };
                        (name, text, Some(crate::timeline::node_icon(shot, node)))
                    }
                    Row::Bones(bones, _) => {
                        let name = shot.deformer(bones).map(|bones| bones.name.clone()).unwrap_or_default();
                        let text = egui::RichText::new(&name);
                        (name, text, Some(("bones", "What bends the board. Lay it and pose it with the Bones tool")))
                    }
                    Row::Group(group) => {
                        let name = shot.group(group).map(|group| group.name.clone()).unwrap_or_default();
                        let text = egui::RichText::new(&name).strong();
                        (name, text, None)
                    }
                    Row::Value(of) => {
                        let name = of.value_label(shot).unwrap_or_default();
                        let text = faint(&name).size(11.0);
                        (name, text, None)
                    }
                    _ => continue,
                };
                let (is_node, opens) = (matches!(listed_row, Row::Node(_) | Row::Group(_)), matches!(listed_row, Row::Node(Node::Peg(_)) | Row::Bones(..)));
                let arrow = match listed_row {
                    Row::Node(Node::Peg(_)) | Row::Group(_) => Some(Some(folded.contains(&listed_row.key()))),
                    Row::Node(_) | Row::Value(_) => Some(None),
                    _ => None,
                };
                let switches = if is_node { 40.0 } else { 0.0 } + if opens { 16.0 } else { 0.0 };
                let of = Named { row: NameRow::Of(listed_row), high: ROW_HEIGHT, name: &name, text, selected, depth, arrow, icon, switches };
                let Some(mut row) = named(ui, of) else { continue };
                // Each in a place of its own, as wide as on the Animation timeline: the `+`, the
                // lock and the eye.
                let slot = row.max_rect();
                let place = |ui: &mut egui::Ui, from_right: f32, wide: f32| {
                    let at = Rect::from_x_y_ranges(slot.right() - from_right..=slot.right() - from_right + wide, slot.y_range());
                    ui.new_child(egui::UiBuilder::new().id_salt(from_right as i32).max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)))
                };
                if is_node {
                    let hint = if locked { "Locked: not drawn on. Click to unlock" } else { "Lock it, so that it is not drawn on" };
                    if switch(&mut place(&mut row, 40.0, 20.0), &name, "lock", locked, ["lock-open", "lock"], hint) {
                        for layer in &under {
                            if locked {
                                self.locked.remove(layer)
                            } else {
                                self.locked.insert(*layer)
                            };
                        }
                    }
                    let hint = match (hidden, gone) {
                        (true, _) => "Hidden: not in what the shot shows, nor in a render. Click to show it again",
                        (false, true) => "Hidden with the peg or the group it is under: show that one to see it",
                        (false, false) => "Hide it: a board, or all that a peg carries or a group has in it. What is hidden is not rendered either",
                    };
                    if switch(&mut place(&mut row, 20.0, 20.0), &name, "hide", hidden, ["eye", "eye-off"], hint) {
                        switched.push(Action::Run("shot.setHidden", json!({ "node": listed_row.key(), "hidden": !hidden })));
                    }
                }
                if opens {
                    let open = self.opened.contains(&listed_row.key());
                    let hint = if open { "Put the rows of its values away" } else { "Show a row for each of its values, with its own keyframes" };
                    let at = Rect::from_x_y_ranges(slot.right() - switches..=slot.right() - switches + 16.0, slot.y_range());
                    let button = row.put(at, egui::Button::new(if open { "−" } else { "+" }).frame(false).small()).on_hover_text(hint);
                    #[cfg(test)]
                    self.openers.push((listed_row.key(), button.rect));
                    if button.clicked() && !self.opened.remove(&listed_row.key()) {
                        self.opened.insert(listed_row.key());
                    }
                }
            }
            // The camera: keyed on the playhead's frame from here, once it has the peg that moves it.
            if let Some((shot, clip)) = open
                && let Some(mut row) = named(
                    ui,
                    Named {
                        text: egui::RichText::new("Camera"),
                        selected: at.camera,
                        arrow: Some(None),
                        icon: Some(("camera", "The shot's camera, with the peg that moves it")),
                        switches: 56.0,
                        ..Named::track(NameRow::Camera, ROW_HEIGHT, "Camera")
                    },
                )
            {
                let frame = shot_frame(shot, &clip);
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if shot.camera.parent.is_none() {
                        let hint = "A peg above the camera, to move it with the Camera tool and to key where it is";
                        if ui.add(egui::Button::new(egui::RichText::new("Add Peg").size(10.0)).small()).on_hover_text(hint).clicked() {
                            switched.push(Action::Run("peg.new", json!({ "shot": shot.id.0, "aboveCamera": true })));
                        }
                        return;
                    }
                    let keyed = shot.camera_keys().contains(&frame);
                    let hint = if keyed {
                        "The camera has a keyframe on this frame. Click to remove it"
                    } else {
                        "Key where the camera is on this frame, and its zoom. Once keyed, moving the camera on another frame keys it there"
                    };
                    if ui.add(egui::Button::selectable(keyed, egui::RichText::new("Key").size(10.0))).on_hover_text(hint).clicked() {
                        switched.push(Action::Run("camera.setKey", json!({ "shot": shot.id.0, "frame": frame, "withPeg": true, "remove": keyed })));
                    }
                });
            }
            for (index, track) in board.sound.iter().enumerate() {
                if let Some(mut row) =
                    named(ui, Named { text: egui::RichText::new(&track.name).size(11.0), ..Named::track(NameRow::Sound(index), SOUND_HEIGHT, &track.name) })
                {
                    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let hint = if track.mute { "Muted: not heard. Click to hear it again" } else { "Mute the track" };
                        if ui.add(egui::Button::selectable(track.mute, egui::RichText::new("M").size(10.0))).on_hover_text(hint).clicked() {
                            switched.push(Action::Run("sound.setTrack", json!({ "storyboard": board.id.0, "track": index, "mute": !track.mute })));
                        }
                        let locked = self.sound_locked.contains(&index);
                        let hint = if locked { "Locked: its clips are not moved or trimmed. Click to unlock" } else { "Lock the track's clips where they are" };
                        if switch(ui, &track.name, "lock", locked, ["lock-open", "lock"], hint) && !self.sound_locked.remove(&index) {
                            self.sound_locked.insert(index);
                        }
                    });
                }
            }
            if let (Some((dragged, at, let_go)), Some((shot, _))) = (row_drag, open) {
                // The rows as they are here, folded apart from the Animation timeline's.
                let own = self.folded_here(shot);
                let top = ruler.bottom() + CLIP_HEIGHT;
                if let Some(drop) = crate::timeline::RowDrop::at(&own, &listed, top, ruler.x_range(), &dragged, at) {
                    match let_go {
                        true => switched.extend(drop.command(&dragged).map(|(id, params)| Action::Run(id, params))),
                        false => drop.paint(ui, ruler.x_range()),
                    }
                }
                if !let_go {
                    crate::timeline::scroll_rows(ui);
                }
            }
            actions.extend(switched);
            #[cfg(test)]
            {
                self.switches = flips;
            }
            #[cfg(not(test))]
            let _ = flips;
        });
        column.response.rect
    }

    /// The frames beside the names, from the ruler down to the sound tracks: the order of what is
    /// drawn and asked for, and no more.
    fn track(&mut self, ui: &mut egui::Ui, project: &Project, board: &Storyboard, at: Playhead, waves: Waves, actions: &mut Vec<Action>) {
        let frame_width = self.frame_width.unwrap_or(FRAME_WIDTH);
        let open = at.shot.and_then(|id| Some((project.shot(id)?, *board.clip(id)?)));
        let listed = &open.map(|(shot, _)| self.board_rows(shot)).unwrap_or_default();
        // The open shot's layers, and under them its camera.
        let rows = listed.len() + usize::from(open.is_some());
        // Room after the last shot, or the last sound, to drag one into.
        let frames = board.end().max(board.sound_end()) + 240;
        let size = vec2(frame_width * frames as f32, RULER_HEIGHT + CLIP_HEIGHT + ROW_HEIGHT * rows as f32 + SOUND_HEIGHT * board.sound.len() as f32 + 4.0);
        let (response, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let (response, painter, theme) = (&response, &painter, Theme::of(ui.ctx()));
        let (snapping, shift) = (self.bar_switches.snap, ui.input(|i| i.modifiers.shift));
        // What is picked and dragged is known once the box that picks was looked at.
        let (pulled, along) = (None, None);
        let mut strip = Strip { project, board, at, open, listed, frames, size, response, painter, theme, frame_width, snapping, shift, pulled, along };
        self.zoom_by_wheel(ui, strip);
        self.sound_drop = Some(strip.sound_drop(ui));
        #[cfg(test)]
        {
            self.origin = strip.origin();
            self.clips.clear();
            self.clip_styles.clear();
            self.clip_characters.clear();
            self.panel_marks.clear();
            self.length_field = None;
            self.transitions.clear();
        }
        let boxing = self.pull_box(ui, &mut strip, actions);
        self.drag_frames(strip, actions);
        self.seek_by_pointer(ui, strip, boxing, actions);
        ruler::paint_seconds(strip);
        self.paint_cached(strip);
        self.paint_range(strip);
        self.show_markers(ui, strip, actions);
        self.show_notes(ui, strip, actions);
        self.show_clips(ui, strip, actions);
        self.show_transitions(ui, strip, actions);
        // The shot under the playhead opens up under its clip.
        self.paint_rows(ui, strip);
        self.show_holds(ui, strip, actions);
        self.show_keys(ui, strip, actions);
        self.show_sound(ui, strip, waves, actions);
        self.paint_marquee(strip);
        // The frames that are picked have the Edit menu's commands for them here too.
        response.context_menu(|ui| {
            let asked = crate::timeline::frames_menu(ui, self.picked_frames.is_some(), !self.picked_keys.is_empty());
            actions.extend(asked.map(Action::Command));
        });
        strip::paint_playhead(strip);
    }
}

/// Whose keyframes a row of the Storyboard timeline shows: the open shot's camera, with its
/// peg's, or a peg that carries boards or what bends one, whole or one value of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyOwner {
    Camera,
    Of(Keyed),
}

impl KeyOwner {
    /// The frames it has keys on.
    fn frames(self, shot: &Shot) -> Vec<u32> {
        match self {
            KeyOwner::Camera => shot.camera_keys().into_iter().collect(),
            KeyOwner::Of(of) => of.frames(shot),
        }
    }

    fn moves_after(self, shot: &Shot, frame: u32) -> bool {
        match self {
            KeyOwner::Camera => shot.camera_moves_after(frame),
            KeyOwner::Of(of) => of.moves_after(shot, frame),
        }
    }

    fn interp(self, shot: &Shot, frame: u32) -> Option<(Interp, Interp)> {
        match self {
            KeyOwner::Camera => shot.camera_interp(frame),
            KeyOwner::Of(of) => of.eases(shot, frame),
        }
    }

    /// One of its key commands, `moveKey` or `setEase`, with what it takes with `more`.
    fn command(self, shot: ShotId, what: &str, mut more: Value) -> (&'static str, Value) {
        match (self, what) {
            (KeyOwner::Camera, _) => {
                more["shot"] = json!(shot.0);
                (if what == "moveKey" { "camera.moveKey" } else { "camera.setEase" }, more)
            }
            (KeyOwner::Of(of @ Keyed::Peg(..)), "moveKey") => ("peg.moveKey", of.params(more)),
            (KeyOwner::Of(of @ Keyed::Peg(..)), _) => ("peg.setEase", of.params(more)),
            (KeyOwner::Of(of), "moveKey") => ("deformer.moveKey", of.params(more)),
            (KeyOwner::Of(of), _) => ("deformer.setEase", of.params(more)),
        }
    }

    /// The command that takes its key on `frame` away: the camera's with its peg's.
    pub(crate) fn removal(self, shot: ShotId, frame: u32) -> (&'static str, Value) {
        match self {
            KeyOwner::Camera => ("camera.setKey", json!({ "shot": shot.0, "frame": frame, "withPeg": true, "remove": true })),
            KeyOwner::Of(of @ Keyed::Peg(..)) => ("peg.removeKey", of.params(json!({ "frame": frame }))),
            KeyOwner::Of(of) => ("deformer.removeKey", of.params(json!({ "frame": frame }))),
        }
    }

    /// Whose keys it is, as `keys.chart` names it, and of which values: all of them, or the
    /// one its row is of.
    fn chart_owner(self, shot: ShotId) -> (iskra_model::KeyOwner, Option<Vec<String>>) {
        match self {
            KeyOwner::Camera => (iskra_model::KeyOwner::Camera(shot), None),
            KeyOwner::Of(of) => of.chart_owner(),
        }
    }

    /// The commands, for `edit.batch`, that time its way from its key on `from` to the next
    /// by `spacing`; empty takes the chart away. None where it has no later key.
    pub(crate) fn charted(self, shot: &Shot, from: u32, spacing: &[f64]) -> Vec<Value> {
        let Some(to) = self.frames(shot).into_iter().find(|frame| *frame > from) else { return Vec::new() };
        let (owner, values) = self.chart_owner(shot.id);
        let params = |value: Option<String>| json!({ "id": "keys.chart", "params": { "shot": shot.id.0, "owner": owner, "value": value, "from": from, "to": to, "spacing": spacing } });
        match values {
            Some(values) => values.into_iter().map(|value| params(Some(value))).collect(),
            None => vec![params(None)],
        }
    }

    /// A key of it on `frame`, as `keys.copy` takes it: on a value's own row, that value alone.
    pub(crate) fn copied(self, shot: ShotId, frame: u32) -> Value {
        match self {
            KeyOwner::Camera => json!({ "owner": { "camera": shot.0 }, "frame": frame }),
            KeyOwner::Of(of) => {
                let mut key = json!({ "owner": { of.kind(): of.id() }, "frame": frame });
                if let Some(name) = of.clip_name() {
                    key["value"] = json!(name);
                }
                key
            }
        }
    }
}

/// Picked keyframes, each named once, as the Animation timeline's are for the commands that
/// move and remove them.
pub(crate) fn distinct_keys(picked: &[(KeyOwner, u32)]) -> Vec<(KeyOwner, u32)> {
    let of: Vec<(Keyed, u32)> = picked.iter().filter_map(|(owner, frame)| if let KeyOwner::Of(of) = owner { Some((*of, *frame)) } else { None }).collect();
    let camera = picked.iter().copied().filter(|(owner, _)| *owner == KeyOwner::Camera);
    camera.chain(crate::timeline::distinct_keys(&of).into_iter().map(|(of, frame)| (KeyOwner::Of(of), frame))).collect()
}

/// What every row of keys of the open shot is drawn with.
struct KeyRow<'a> {
    shot: &'a Shot,
    clip: iskra_model::Clip,
    column: &'a dyn Fn(i64) -> f32,
    frame_width: f32,
    /// The box let go of this frame, which picks the keys it touches.
    pulled: Option<Rect>,
    shift: bool,
    id: egui::Id,
}

impl StoryboardView {
    /// A row of keyframes, of `owner`, in `lane`: a mark for each in the cut, as the Animation
    /// timeline draws them, and a line between two where it moves on.
    fn key_row(&mut self, ui: &egui::Ui, painter: &egui::Painter, row: &KeyRow, owner: KeyOwner, lane: Rect, actions: &mut Vec<Action>) {
        let KeyRow { shot, clip, column, frame_width, pulled, shift, id } = *row;
        let theme = Theme::of(ui.ctx());
        let film = |frame: u32| i64::from(clip.start) + i64::from(frame) - i64::from(clip.in_point);
        // Where each key is shown, with whether it moves on from it, and its frame.
        let mut placed: Vec<(u32, bool, u32)> = Vec::new();
        // Only the keys in the cut, as for the drawings.
        for frame in owner.frames(shot).into_iter().filter(|frame| (clip.in_point..clip.out_point).contains(frame)) {
            let dragged = self.key_drag.filter(|drag| drag.0 == shot.id && drag.1 == owner && drag.2 == frame);
            let is_picked = self.picked_keys.contains(&(owner, frame));
            let within = |frame: i64| frame.clamp(i64::from(clip.in_point), i64::from(clip.out_point) - 1) as u32;
            // While it is dragged, the key shows on the frame it would land on; and so do
            // the others that are picked with the one that is dragged.
            let with = self
                .key_drag
                .filter(|drag| is_picked && drag.0 == shot.id && self.picked_keys.contains(&(drag.1, drag.2)))
                .map(|drag| i64::from(drag.3) - i64::from(drag.2));
            let shown = dragged.map_or(with.map_or(frame, |by| within(i64::from(frame) + by)), |drag| drag.3);
            placed.push((shown, owner.moves_after(shot, frame), frame));
            let center = pos2(column(film(shown)) + frame_width / 2.0, lane.center().y);
            let mark = Rect::from_center_size(pos2(column(film(frame)) + frame_width / 2.0, lane.center().y), vec2(11.0, ROW_HEIGHT));
            #[cfg(test)]
            match owner {
                KeyOwner::Camera => self.camera_keys.push((frame, mark)),
                KeyOwner::Of(Keyed::Peg(peg, None)) => self.board_keys.push((peg, frame, mark)),
                KeyOwner::Of(Keyed::Bones(bones, _, None)) => self.bone_keys.push((bones, frame, mark)),
                KeyOwner::Of(_) => {}
            }
            if pulled.is_some_and(|pulled| pulled.intersects(mark)) && !is_picked {
                self.picked_keys.push((owner, frame));
            }
            let grip = ui.interact(mark, id.with(("key", format!("{owner:?}"), shot.id.0, frame)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
            if grip.clicked() && shift {
                match self.picked_keys.iter().position(|key| *key == (owner, frame)) {
                    Some(at) => drop(self.picked_keys.remove(at)),
                    None => self.picked_keys.push((owner, frame)),
                }
            } else if grip.clicked() {
                self.pick_nothing();
                self.picked_keys = vec![(owner, frame)];
                actions.push(Action::Seek(film(frame).max(0) as u32));
            }
            if grip.drag_started() {
                self.key_drag = Some((shot.id, owner, frame, frame));
                if !is_picked {
                    self.pick_nothing();
                    self.picked_keys = vec![(owner, frame)];
                }
            }
            if let (Some(drag), Some(now), Some(from)) =
                (self.key_drag.as_mut().filter(|_| dragged.is_some()), grip.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin()))
            {
                let by = ((now.x - from.x) / frame_width).round() as i64;
                drag.3 = within(i64::from(frame) + by);
            }
            if let (Some(drag), true) = (self.key_drag.filter(|_| dragged.is_some()), grip.drag_stopped()) {
                self.key_drag = None;
                let by = i64::from(drag.3) - i64::from(frame);
                if by != 0 && (self.picked_keys.len() > 1 || self.picked_frames.is_some()) {
                    // All that are picked go by as many frames, as one step, and the frames
                    // picked with them.
                    let mut moves = self.move_frames(&clip, by);
                    moves.extend(self.move_keys(shot, &clip, by));
                    actions.push(Action::Run("edit.batch", json!({ "commands": moves })));
                } else if by != 0 {
                    let (id, params) = owner.command(shot.id, "moveKey", json!({ "from": frame, "to": drag.3 }));
                    actions.push(Action::Run(id, params));
                    self.picked_keys = vec![(owner, drag.3)];
                }
            }
            let (into, out) = owner.interp(shot, frame).unwrap_or_default();
            grip.context_menu(|ui| {
                let eases = [
                    ("Linear", Some(Interp::Linear), Interp::Linear),
                    ("Slow In", Some(Interp::Ease), Interp::Linear),
                    ("Slow Out", Some(Interp::Linear), Interp::Ease),
                    ("Slow In and Out", Some(Interp::Ease), Interp::Ease),
                    ("Hold", None, Interp::Hold),
                ];
                for (name, to_into, to_out) in eases {
                    let is = to_out == out && to_into.is_none_or(|to_into| to_into == into);
                    if ui.radio(is, name).clicked() {
                        let mut params = json!({ "frame": frame, "out": to_out });
                        if let Some(to_into) = to_into {
                            params["into"] = json!(to_into);
                        }
                        let (id, params) = owner.command(shot.id, "setEase", params);
                        actions.push(Action::Run(id, params));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Remove Keyframe").clicked() {
                    let (id, params) = owner.removal(shot.id, frame);
                    actions.push(Action::Run(id, params));
                    ui.close();
                }
            });
            // The marks the Animation page's timeline has: a square for a held key, a
            // circle for an eased one, a diamond otherwise.
            let (color, r) = (if dragged.is_some() || grip.hovered() || is_picked { theme.accent } else { theme.text }, 4.5);
            match (into, out) {
                (_, Interp::Hold) => painter.rect_filled(Rect::from_center_size(center, vec2(2.0 * r - 1.0, 2.0 * r - 1.0)), 0.0, color),
                (Interp::Ease | Interp::Curve(_), _) | (_, Interp::Ease | Interp::Curve(_)) => painter.circle_filled(center, r - 0.5, color),
                _ => {
                    let corners = vec![center - vec2(0.0, r), center + vec2(r, 0.0), center + vec2(0.0, r), center - vec2(r, 0.0)];
                    painter.add(egui::Shape::convex_polygon(corners, color, Stroke::NONE))
                }
            };
        }
        // The keys a cycle repeats, in the cut: darker, and not picked nor dragged.
        let (chart_owner, values) = owner.chart_owner(shot.id);
        let values: Option<Vec<&str>> = values.as_ref().map(|values| values.iter().map(String::as_str).collect());
        let mut repeated = shot.repeated_keys_of(chart_owner, values.as_deref(), clip.out_point);
        repeated.retain(|frame| *frame >= clip.in_point && !placed.iter().any(|(.., key)| key == frame));
        let shade = theme.repeated_key();
        for frame in &repeated {
            let (center, r) = (pos2(column(film(*frame)) + frame_width / 2.0, lane.center().y), 4.0);
            let corners = vec![center - vec2(0.0, r), center + vec2(r, 0.0), center + vec2(0.0, r), center - vec2(r, 0.0)];
            painter.add(egui::Shape::convex_polygon(corners, shade, Stroke::NONE));
        }
        #[cfg(test)]
        self.repeated_marks.extend(repeated.iter().map(|frame| (owner, *frame)));
        // A line from a key to the next where it moves between them, as on the Animation
        // page's timeline, following a key that is dragged; from the last key of a cycle, a
        // darker one as far as it repeats.
        placed.sort_by_key(|(shown, ..)| *shown);
        let ends_cycle = |key: u32| shot.cycle_of(chart_owner, values.as_deref(), key + 1).is_some_and(|(_, to, _)| to == key);
        for (at, &(from, _, key)) in placed.iter().enumerate() {
            if self.key_drag.is_some() || !ends_cycle(key) {
                continue;
            }
            let next = placed.get(at + 1).map_or(clip.out_point, |(to, ..)| *to);
            if let Some(last) = repeated.range(from + 1..next).next_back() {
                let (start, end) = (column(film(from)) + frame_width / 2.0 + 5.0, column(film(*last)) + frame_width / 2.0 - 5.0);
                painter.hline(start..=end, lane.center().y, Stroke::new(1.5, shade));
            }
        }
        for pair in placed.windows(2) {
            let ((from, moving, key), (to, _, next)) = (pair[0], pair[1]);
            let (start, end) = (column(film(from)) + frame_width / 2.0 + 5.0, column(film(to)) + frame_width / 2.0 - 5.0);
            if moving && end > start && !(self.key_drag.is_none() && ends_cycle(key)) {
                painter.hline(start..=end, lane.center().y, Stroke::new(1.5, theme.text_muted));
                // The timing chart's lines, while no key is on its way elsewhere.
                if self.key_drag.is_none() {
                    let spacings = shot.spacings_of(chart_owner, values.as_deref(), key, next);
                    let (middles, row) = ((start - 5.0, end + 5.0), id.with(("chart", format!("{owner:?}"), shot.id.0)));
                    let made = crate::breakdown::way(
                        ui,
                        painter,
                        self.breakdowns,
                        &mut self.chart_drag,
                        row,
                        key,
                        middles,
                        lane.center().y,
                        ROW_HEIGHT,
                        &spacings,
                        None,
                    );
                    #[cfg(test)]
                    self.breakdown_lines.extend(made.lines.iter().map(|line| (owner, key, *line)));
                    if let Some(spacing) = made.let_go {
                        actions.push(Action::Run("edit.batch", json!({ "commands": owner.charted(shot, key, &spacing) })));
                    }
                }
            }
            #[cfg(test)]
            if moving && to > from && owner == KeyOwner::Camera {
                self.camera_tweens.push((from, to));
            }
        }
    }
}

impl StoryboardView {
    /// The commands, for `edit.batch`, that move the picked keyframes `by` frames, kept in the
    /// cut: those ahead first, so that none lands on one that has yet to move. They stay picked
    /// where they go.
    fn move_keys(&mut self, shot: &Shot, clip: &iskra_model::Clip, by: i64) -> Vec<Value> {
        let moved = |frame: u32| (i64::from(frame) + by).clamp(i64::from(clip.in_point), i64::from(clip.out_point) - 1) as u32;
        let mut keys = distinct_keys(&self.picked_keys);
        keys.sort_unstable_by_key(|(_, frame)| *frame);
        if by > 0 {
            keys.reverse();
        }
        for (_, frame) in &mut self.picked_keys {
            *frame = moved(*frame);
        }
        let commands = keys.iter().map(|(of, key)| of.command(shot.id, "moveKey", json!({ "from": key, "to": moved(*key) })));
        commands.map(|(id, params)| json!({ "id": id, "params": params })).collect()
    }

    /// The commands that move all the shots and sound clips that are picked by `frames`, for
    /// `edit.batch` to run as one step: those ahead first, so that none runs into one that
    /// has yet to move. `sound` is the sound clip that was dragged, with the track it was
    /// let go on, which it alone changes to.
    fn move_picked(&self, board: &Storyboard, frames: i64, sound: Option<(SoundClipId, usize)>) -> serde_json::Value {
        let mut shots: Vec<&iskra_model::Clip> = board.clips().iter().filter(|clip| self.picked_shots.contains(&clip.shot)).collect();
        let mut sounds: Vec<(usize, &iskra_model::SoundClip)> = Vec::new();
        for (index, track) in board.sound.iter().enumerate() {
            sounds.extend(track.clips.iter().filter(|clip| self.picked_sounds.contains(&clip.id)).map(|clip| (index, clip)));
        }
        shots.sort_by_key(|clip| if frames > 0 { std::cmp::Reverse(i64::from(clip.start)) } else { std::cmp::Reverse(-i64::from(clip.start)) });
        sounds.sort_by_key(|(_, clip)| if frames > 0 { std::cmp::Reverse(i64::from(clip.start)) } else { std::cmp::Reverse(-i64::from(clip.start)) });
        let to = |start: u32| (i64::from(start) + frames).max(0);
        let moved = shots
            .iter()
            .map(|clip| json!({ "id": "storyboard.moveClip", "params": { "shot": clip.shot.0, "start": to(clip.start), "ripple": self.bar_switches.ripple } }));
        let heard = sounds.iter().map(|(index, clip)| {
            let track = sound.filter(|(dragged, _)| *dragged == clip.id).map_or(*index, |(_, track)| track);
            json!({ "id": "sound.setClip", "params": { "clip": clip.id.0, "start": to(clip.start), "track": track } })
        });
        json!({ "commands": moved.chain(heard).collect::<Vec<_>>() })
    }
}

/// What joins a clip to the shot beside it by a transition, when it is let go starting on
/// `start` of the film a little way inside that shot's clip, not as far as half of either:
/// the commands, to run as one step. The frames where the two overlap become the transition.
/// For that each shot is shortened in the cut by half of them, the outgoing one at its out
/// point and the incoming one at its in point, so that what was cut off is the handles the
/// transition shows; the cut is in the middle of the overlap, and the shots' far ends stay
/// where they were let go.
fn dissolve_into(board: &Storyboard, clip: &iskra_model::Clip, start: i64) -> Option<serde_json::Value> {
    let (length, end) = (i64::from(clip.length()), start + i64::from(clip.length()));
    board.clips().iter().filter(|other| other.shot != clip.shot).find_map(|other| {
        let (from, to) = (i64::from(other.start), i64::from(other.end()));
        let most = length.min(to - from) / 2;
        // Into the other's end, this clip comes in after it; into its start, it leads into it.
        let (outgoing, incoming, by) = match (to - start, end - from) {
            (by, _) if start >= 0 && by > 0 && by <= most => (other, clip, by),
            (_, by) if start >= 0 && by > 0 && by <= most => (clip, other, by),
            _ => return None,
        };
        // An even number of frames, half of them from each shot.
        let half = (by / 2).max(1) as u32;
        let trim = |shot: ShotId, key: &str, to: u32| json!({ "id": "storyboard.trimClip", "params": { "shot": shot.0, key: to } });
        let place = |shot: ShotId, at: i64| json!({ "id": "storyboard.moveClip", "params": { "shot": shot.0, "start": at } });
        // Where the cut is: where the shot that stays ends, or starts, once it is shorter.
        let cut = if outgoing.shot == clip.shot { from + i64::from(half) } else { to - i64::from(half) };
        let shorter = [trim(outgoing.shot, "out", outgoing.out_point - half), trim(incoming.shot, "in", incoming.in_point + half)];
        // The one that was dragged goes to the cut once it is shorter; the other is there already.
        let moved = if outgoing.shot == clip.shot { place(clip.shot, cut - (length - i64::from(half))) } else { place(clip.shot, cut) };
        let dissolve = json!({ "shot": outgoing.shot.0, "edge": "end", "kind": "crossDissolve", "length": 2 * half });
        let [out, into] = shorter;
        // The shot that stays is shortened first, to make the room the other is moved into.
        let commands = if outgoing.shot == clip.shot { vec![into, out, moved] } else { vec![out, into, moved] };
        let all: Vec<serde_json::Value> = commands.into_iter().chain([json!({ "id": "storyboard.setTransition", "params": dissolve })]).collect();
        Some(json!({ "commands": all, "title": "Add Transition" }))
    })
}

/// What a dragged playhead is caught by near `frame` of the film, with snapping: the ends of
/// the shots, the markers and the ends of the stretch that plays; and of the shots within
/// `reach` frames, where the boards' drawings start, and the keyframes of the boards' pegs and
/// of the camera, in the cut.
fn playhead_catches(project: &Project, board: &Storyboard, frame: u32, reach: u32) -> Vec<u32> {
    let mut catches: Vec<u32> = board.clips().iter().flat_map(|clip| [clip.start, clip.end()]).collect();
    catches.extend(board.markers.iter().map(|marker| marker.frame));
    catches.extend(board.range.into_iter().flat_map(|(first, after)| [first, after]));
    for clip in board.clips().iter().filter(|clip| clip.start <= frame + reach && clip.end() + reach >= frame) {
        let Some(shot) = project.shot(clip.shot) else { continue };
        let starts = boards(shot).into_iter().flat_map(|layer| layer.exposure.runs().iter().map(|run| run.start.max(clip.in_point)).collect::<Vec<_>>());
        let keyed = boards(shot).into_iter().filter_map(|layer| layer.parent).flat_map(|peg| Keyed::Peg(peg, None).frames(shot));
        let within = starts.chain(keyed).chain(shot.camera_keys()).filter(|at| (clip.in_point..clip.out_point).contains(at));
        catches.extend(within.map(|at| clip.start + at - clip.in_point));
    }
    catches
}

/// The layers of a shot that the Storyboard page shows (plan §7.2c): its boards, as the shot
/// lists them. What was animated is the Animation page's.
pub fn boards(shot: &Shot) -> Vec<&iskra_model::Layer> {
    shot.listed().into_iter().filter(|layer| shot.is_board(layer.id)).collect()
}

/// Whether a peg carries a board, through others or by itself.
fn carries_board(shot: &Shot, peg: PegId) -> bool {
    boards(shot).into_iter().any(|layer| shot.ancestors(layer.parent).any(|above| above.id == peg))
}

/// The boards that a row of the Storyboard timeline stands for: its own, those a peg carries,
/// or those that are in a group, by themselves or by a peg over them.
fn boards_under(shot: &Shot, row: Row) -> Vec<LayerId> {
    let under = |layer: &&iskra_model::Layer| match (row, row.node()) {
        (Row::Group(group), _) => std::iter::once(layer.id.0)
            .chain(shot.ancestors(layer.parent).map(|peg| peg.id.0))
            .any(|node| shot.groups_above(node).any(|above| above.id == group)),
        (_, Some(Node::Layer(id))) => layer.id == id,
        (_, Some(Node::Peg(peg))) => shot.ancestors(layer.parent).any(|above| above.id == peg),
        (_, None) => false,
    };
    boards(shot).into_iter().filter(under).map(|layer| layer.id).collect()
}

/// The board that a press on a row takes in hand: of several under it, the one that is in hand
/// already, or else the first. A group's row takes none.
fn board_for(shot: &Shot, row: Row, in_hand: Option<LayerId>) -> Option<LayerId> {
    if matches!(row, Row::Group(_)) {
        return None;
    }
    let under = boards_under(shot, row);
    in_hand.filter(|layer| under.contains(layer)).or(under.first().copied())
}

/// Whether a row is of the board in hand: its own, or that of what bends it.
fn row_selected(row: Row, at: Playhead) -> bool {
    !at.camera && at.layer.is_some_and(|layer| row.node() == Some(Node::Layer(layer)))
}

/// The keys that a row of the Storyboard timeline has of its own.
fn keys_of(row: Row) -> Option<Keyed> {
    match row {
        Row::Node(Node::Peg(peg)) => Some(Keyed::Peg(peg, None)),
        Row::Bones(bones, layer) => Some(Keyed::Bones(bones, layer, None)),
        Row::Value(of) => Some(of),
        _ => None,
    }
}

/// The frames on which the rows that a folded one puts away have keyframes, of those this
/// timeline shows: the pegs that carry boards, and what bends the boards.
fn put_away_keys(shot: &Shot, row: Row) -> std::collections::BTreeSet<u32> {
    let inside = |node: u64, parent: Option<PegId>| match row {
        Row::Group(group) => shot.groups_above(node).any(|above| above.id == group),
        _ => shot.ancestors(parent).any(|above| above.id.0 == row.key()),
    };
    let pegs = shot.pegs.iter().filter(|peg| inside(peg.id.0, peg.parent) && carries_board(shot, peg.id)).map(|peg| Keyed::Peg(peg.id, None));
    let layers = boards(shot).into_iter().filter(|layer| inside(layer.id.0, layer.parent));
    let bones = layers.flat_map(|layer| shot.deformer_stack(layer.deformer).into_iter().map(|bones| Keyed::Bones(bones, layer.id, None)));
    pegs.chain(bones).flat_map(|of| of.frames(shot)).collect()
}

impl StoryboardView {
    /// The rows of the open shot, top first, each with how far in it is: those the Animation
    /// timeline has, as they are folded and opened here, of the boards alone, with the pegs
    /// that carry them, the groups they are in and what bends them (the user's of 2026-12-21).
    /// Effects, drivers, events and Pose Controls are the Animation page's.
    pub(crate) fn board_rows(&self, shot: &Shot) -> Vec<(Row, usize)> {
        let own = self.folded_here(shot);
        let of_boards = |row: Row| match row {
            Row::Group(_) => !boards_under(shot, row).is_empty(),
            Row::Node(Node::Peg(peg)) | Row::Value(Keyed::Peg(peg, _)) => carries_board(shot, peg),
            Row::Node(Node::Layer(layer)) | Row::Bones(_, layer) | Row::Value(Keyed::Bones(_, layer, _)) => shot.is_board(layer),
            _ => false,
        };
        crate::timeline::rows(&own, false, &self.opened).into_iter().filter(|(row, _)| of_boards(*row)).collect()
    }

    /// The shot with its pegs and groups folded as they are on this timeline.
    fn folded_here(&self, shot: &Shot) -> Shot {
        let mut own = shot.clone();
        own.folded = shot.pegs.iter().map(|peg| peg.id).filter(|peg| self.folded.contains(&peg.0)).collect();
        for group in &mut own.groups {
            let folded = self.folded.contains(&group.id.0);
            if group.rows_folded != folded {
                std::sync::Arc::make_mut(group).rows_folded = folded;
            }
        }
        own
    }

    /// The frames of the open shot where the Storyboard timeline shows a keyframe: on the rows
    /// of its boards and of its camera, in the cut alone. What a folded row puts away is passed
    /// over, as on the Animation timeline.
    pub(crate) fn frames_with_keys(&self, shot: &Shot, clip: &iskra_model::Clip) -> std::collections::BTreeSet<u32> {
        let owners = self.board_rows(shot).into_iter().filter_map(|(row, _)| keys_of(row)).map(KeyOwner::Of);
        let frames = owners.chain([KeyOwner::Camera]).flat_map(|owner| owner.frames(shot));
        frames.filter(|frame| (clip.in_point..clip.out_point).contains(frame)).collect()
    }
}

/// The layers panel: the boards of the shot being worked on, top first. Layers and drawings
/// are added, ordered and removed here.
#[derive(Default)]
pub struct LayersView {
    /// The layer whose name is being edited, with the text so far.
    renaming: Option<(LayerId, String)>,
}

impl LayersView {
    /// `frame` is the frame of the shot that is showing; `board` says new layers are boards.
    pub fn show(&mut self, ui: &mut egui::Ui, shot: &Shot, current: Option<LayerId>, frame: u32) -> Vec<Action> {
        let mut actions = Vec::new();
        let (layers, seen) = (boards(shot), shot.stack());
        let selected = current.and_then(|id| layers.iter().position(|e| e.id == id));
        // What acts on the selected layer sits under the list.
        egui::Panel::bottom(ui.id().with("layer-buttons")).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                // A layer holds one kind of art: pixels, vector art, or texts.
                ui.menu_button("+ Layer", |ui| {
                    for (title, kind) in [("Bitmap Layer", "bitmap"), ("Vector Layer", "vector"), ("Text Layer", "text")] {
                        if ui.button(title).clicked() {
                            actions.push(Action::Run("layer.new", json!({ "shot": shot.id.0, "kind": kind })));
                        }
                    }
                })
                .response
                .on_hover_text("A new layer on top of the others, of pixels, of vector art or of texts");
                let Some(index) = selected else { return };
                let layer = layers[index];
                // Over or under the others its composite stacks.
                let (index, count) = shot.place(layer.id).unwrap_or((0, 0));
                let cell = json!({ "layer": layer.id.0, "frame": frame });
                if ui.button("+ Drawing").on_hover_text("A new, empty drawing on this layer at the playhead").clicked() {
                    actions.push(Action::Run("drawing.newDrawing", cell.clone()));
                }
                if ui
                    .add_enabled(layer.drawing_at(frame).is_some(), egui::Button::new("Duplicate"))
                    .on_hover_text("Copy the drawing at the playhead so it can change on its own")
                    .clicked()
                {
                    actions.push(Action::Run("drawing.duplicate", cell));
                }
                for (label, hint, to) in
                    [("↑", "Move the layer up", index.checked_sub(1)), ("↓", "Move the layer down", Some(index + 1).filter(|&i| i < count))]
                {
                    if ui.add_enabled(to.is_some(), egui::Button::new(label)).on_hover_text(hint).clicked() {
                        actions.push(Action::Run("layer.move", json!({ "layer": layer.id.0, "index": to })));
                    }
                }
                if ui.button("Delete").on_hover_text("Delete the layer with its drawings").clicked() {
                    actions.push(Action::Run("layer.delete", json!({ "layer": layer.id.0 })));
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if layers.is_empty() {
                ui.weak("This shot has no boards yet. Add a layer to draw them on.");
            }
            for layer in &layers {
                ui.horizontal(|ui| {
                    // What it holds: vector art or pixels.
                    let (icon, hint) = match layer {
                        layer if layer.text => ("text", "A text layer"),
                        layer if layer.is_vector() => ("layer-vector", "A vector layer"),
                        _ => ("layer-bitmap", "A bitmap layer"),
                    };
                    ui.add(crate::icons::image(icon, 12.0, ui.visuals().weak_text_color())).on_hover_text(hint);
                    if let Some((_, name)) = self.renaming.as_mut().filter(|(id, _)| *id == layer.id) {
                        let edit = ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
                        if edit.lost_focus() {
                            // Enter keeps the new name; Escape, or the same name, changes nothing.
                            let keep = !ui.input(|i| i.key_pressed(egui::Key::Escape)) && *name != layer.name;
                            if let Some((_, name)) = self.renaming.take().filter(|_| keep) {
                                actions.push(Action::Run("layer.rename", json!({ "layer": layer.id.0, "name": name })));
                            }
                        } else {
                            crate::form::keep_focus(&edit);
                        }
                    } else {
                        let row = ui.selectable_label(current == Some(layer.id), &layer.name).on_hover_text("Click to draw on it, double-click to rename");
                        if row.clicked() {
                            actions.push(Action::SelectLayer(layer.id));
                        }
                        if row.double_clicked() {
                            self.renaming = Some((layer.id, layer.name.clone()));
                        }
                        // The same menu as the layer's name on the storyboard timeline.
                        let (index, count) = shot.place(layer.id).unwrap_or((0, 0));
                        row.context_menu(|ui| {
                            if ui.button("Add New Layer").clicked() {
                                actions.push(Action::Command("layer.new"));
                                ui.close();
                            }
                            if ui.button("Add New Text Layer").clicked() {
                                actions.push(Action::Command("layer.newText"));
                                ui.close();
                            }
                            if ui.button("Add New Drawing").clicked() {
                                actions.push(Action::SelectLayer(layer.id));
                                actions.push(Action::Command("drawing.newDrawing"));
                                ui.close();
                            }
                            if ui.add_enabled(index + 1 < count, egui::Button::new("Move Down")).clicked() {
                                actions.push(Action::Run("layer.move", json!({ "layer": layer.id.0, "index": index + 1 })));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Delete").on_hover_text("Delete the layer with its drawings").clicked() {
                                actions.push(Action::Run("layer.delete", json!({ "layer": layer.id.0 })));
                                ui.close();
                            }
                        });
                    }
                    let showing = layer.drawing_at(frame).map_or("no drawing here".to_string(), |d| format!("drawing {}", d.name));
                    // A layer that nothing the display shows is connected to is not in the picture.
                    let unseen = if seen.contains(&layer.id) { "" } else { " · not connected, so not seen" };
                    ui.weak(format!("{showing}{unseen}"));
                });
            }
        });
        actions
    }
}
