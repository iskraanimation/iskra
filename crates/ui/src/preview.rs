//! What the Media page's Preview panel shows a shot and pictures with: the shot that is picked
//! in the pool, a frame at a time or played, and the squares under what is see-through.

use std::sync::Arc;

use egui::{Color32, Rect, TextureHandle, TextureId, TextureOptions, pos2, vec2};
use iskra_model::{Palette, Project, Shot, ShotId, Work};

use crate::IskraApp;
use crate::playback::FrameCache;
use crate::timeline::playback_frame;

/// The whole of a texture.
pub const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// How many bytes of a shot's frames are kept on the card to be played again.
const BUDGET: usize = 256 << 20;

/// The side of a square under what is see-through, in points.
const SQUARE: f32 = 8.0;

/// The place for a picture of `size` in the middle of what room there is: whole, and no larger
/// than it is.
pub fn place(ui: &mut egui::Ui, size: egui::Vec2) -> Rect {
    let (room, _) = ui.allocate_exact_size(ui.available_size().max(vec2(1.0, 1.0)), egui::Sense::hover());
    let scale = (room.width() / size.x).min(room.height() / size.y).clamp(0.01, 1.0);
    Rect::from_center_size(room.center(), size * scale)
}

/// Four squares of grey, which are laid over and over.
pub fn checker(ctx: &egui::Context) -> TextureHandle {
    let [light, dark] = [Color32::from_gray(200), Color32::from_gray(150)];
    ctx.load_texture("checker", egui::ColorImage::new([2, 2], vec![dark, light, light, dark]), TextureOptions::NEAREST_REPEAT)
}

/// A checker over `rect`: one picture however large it is, as it is drawn on every frame a
/// sequence plays.
pub fn paint_checker(painter: &egui::Painter, checker: TextureId, rect: Rect) {
    painter.image(checker, rect, Rect::from_min_size(pos2(0.0, 0.0), rect.size() / (2.0 * SQUARE)), Color32::WHITE);
}

/// How a shot plays: since when, from which frame, and from which time of the film its sound
/// does, if it is heard.
struct Playing {
    since: f64,
    from: u32,
    sound: Option<f64>,
}

/// What the Preview panel's bar asked for.
pub enum Asked {
    /// Play, or stop.
    Toggle,
    /// The slider was moved to another frame.
    Seek,
}

/// The Preview panel's bar, with the Export page's icons: Play or Stop, Loop, the frame, and
/// Mute where there is sound to be heard. Its switches are the panel's own.
pub struct Bar {
    pub looping: bool,
    pub muted: bool,
    /// Where its buttons were drawn: Play or Stop, Loop, Mute.
    #[cfg(test)]
    pub buttons: [Rect; 3],
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            looping: true,
            muted: false,
            #[cfg(test)]
            buttons: [Rect::NOTHING; 3],
        }
    }
}

impl Bar {
    /// Draw the bar of something of `frames` frames, on `frame`, which the slider sets.
    pub fn show(&mut self, ui: &mut egui::Ui, frame: &mut u32, frames: u32, playing: bool, sound: bool) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal(|ui| {
            let (icon, hint) = if playing { ("square", "Stop") } else { ("play", "Play") };
            let play = crate::icons::button(ui, icon, false, hint);
            if play.clicked() {
                asked = Some(Asked::Toggle);
            }
            let looped = crate::icons::button(ui, "loop", self.looping, "Loop: play again from the first frame after the last");
            if looped.clicked() {
                self.looping = !self.looping;
            }
            #[cfg(test)]
            {
                (self.buttons[0], self.buttons[1]) = (play.rect, looped.rect);
            }
            if sound {
                let (icon, hint) =
                    if self.muted { ("sound-off", "Muted: shots play silently here. Click to hear them") } else { ("sound", "Mute: play shots silently here") };
                let mute = crate::icons::button(ui, icon, self.muted, hint);
                if mute.clicked() {
                    self.muted = !self.muted;
                }
                #[cfg(test)]
                {
                    self.buttons[2] = mute.rect;
                }
            }
            let mut shown = *frame + 1;
            if ui.add(egui::Slider::new(&mut shown, 1..=frames).text("Frame")).changed() {
                *frame = shown - 1;
                asked = Some(Asked::Seek);
            }
        });
        asked
    }

    /// The frame that Play starts from: the one shown, or the first where that is out of the
    /// stretch that plays, or is the last and there is no loop to go round.
    pub fn start(&self, frame: u32, first: u32, after: u32) -> u32 {
        let plays = (first..after).contains(&frame) && (self.looping || frame + 1 < after);
        if plays { frame } else { first }
    }
}

/// The shot the Preview panel shows.
pub struct ShotPreview {
    /// The shot of the project this is of, as it was: when it is another, it is read again.
    of: (ShotId, Arc<Shot>),
    /// What is seen of it, with its pixels. `None` if they could not be read.
    shown: Option<Arc<Shot>>,
    pub frame: u32,
    playing: Option<Playing>,
    /// The frames made on the card, where the window has one.
    cache: Option<FrameCache>,
    /// The frame made on the processor, where it has none, and what it is of.
    made: Option<(Made, TextureHandle)>,
    /// The panel was drawn since the app last looked.
    pub seen: bool,
    /// A frame was painted.
    #[cfg(test)]
    pub drawn: bool,
}

/// What a frame made on the processor is of.
struct Made {
    shot: Arc<Shot>,
    palette: Arc<Palette>,
    settings: iskra_model::Settings,
    frame: u32,
    scale: f64,
}

/// What of a shot is seen in the panel: its animation, as a render is, or the boards of one
/// that has nothing animated yet.
fn work(shot: &Shot) -> Work {
    let animated = shot.layers.iter().any(|layer| !shot.is_board(layer.id) && !layer.drawings.is_empty());
    if animated { Work::Animation } else { Work::Boards }
}

#[cfg(test)]
impl ShotPreview {
    pub fn id(&self) -> ShotId {
        self.of.0
    }

    pub fn layers(&self) -> Vec<Arc<iskra_model::Layer>> {
        self.shown.as_ref().map_or(Vec::new(), |shot| shot.layers.clone())
    }

    pub fn on_card(&self) -> bool {
        self.cache.is_some()
    }
}

impl ShotPreview {
    /// The picture of the frame in hand, at `scale` times the shot's size.
    fn picture(&mut self, ctx: &egui::Context, project: &Project, scale: f64) -> Option<TextureId> {
        let (shot, frame) = (self.shown.clone()?, self.frame);
        let (palette, settings) = (&project.palette, &project.settings);
        if let Some(cache) = &mut self.cache {
            return Some(cache.frame(&shot, palette, settings, scale, frame));
        }
        let same = self.made.as_ref().is_some_and(|(made, _)| {
            Arc::ptr_eq(&made.shot, &shot) && Arc::ptr_eq(&made.palette, palette) && (&made.settings, made.frame, made.scale) == (settings, frame, scale)
        });
        if !same {
            let view = iskra_render::View::frame(settings, scale);
            let image = iskra_render::render(&shot, palette, settings.working_space, frame, &view);
            let image = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], image.pixels.as_flattened());
            let texture = ctx.load_texture("shot preview", image, TextureOptions::LINEAR);
            self.made = Some((Made { shot, palette: palette.clone(), settings: settings.clone(), frame, scale }, texture));
        }
        self.made.as_ref().map(|(_, texture)| texture.id())
    }
}

/// What the Preview panel remembers: the shot it shows and plays, or else the item of the pool,
/// a picture, a sequence or a sound, and its bar.
#[derive(Default)]
pub(crate) struct PreviewPanel {
    /// The Preview panel's picture: of which item and frame, from which file, on the card; the
    /// files of the sequence it is of; the frame it shows, and since when it plays.
    pub(crate) picture: Option<((iskra_model::MediaId, u32), egui::TextureHandle)>,
    pub(crate) files: Option<(iskra_model::MediaId, Vec<Option<std::path::PathBuf>>)>,
    pub(crate) frame: (Option<iskra_model::MediaId>, u32),
    pub(crate) playing: Option<f64>,
    /// The shot the Preview panel shows, and the squares it lays under see-through pictures.
    pub(crate) shot: Option<ShotPreview>,
    pub(crate) checker: Option<egui::TextureHandle>,
    /// Its bar: Play, Loop, Mute.
    pub(crate) bar: Bar,
}

impl IskraApp {
    /// A shot in the Preview panel: the frame on its slider, or played from its in to its out
    /// point with its sound. One that is not loaded is read from the file to look at, and not loaded.
    pub(crate) fn preview_of_shot(&mut self, ui: &mut egui::Ui, id: ShotId) {
        let project = self.session.project().clone();
        let Some(now) = project.shots.iter().find(|shot| shot.id == id) else {
            ui.weak("Click an item in the Media Pool to see it here.");
            return;
        };
        if self.preview.shot.as_ref().is_none_or(|shown| shown.of.0 != id || !Arc::ptr_eq(&shown.of.1, now)) {
            let read = if now.loaded { Some(now.clone()) } else { self.session.peeked_shot(id).ok().flatten().map(Arc::new) };
            let shown = read.map(|shot| Arc::new(shot.only(work(&shot))));
            // An edit leaves the same shot on its frame, and playing.
            match self.preview.shot.as_mut().filter(|shown| shown.of.0 == id) {
                Some(before) => (before.of, before.shown) = ((id, now.clone()), shown),
                None => {
                    let cache = self.viewport.cache.as_ref().map(|cache| cache.beside(BUDGET));
                    self.preview.shot = Some(ShotPreview {
                        of: (id, now.clone()),
                        shown,
                        frame: now.played().0,
                        playing: None,
                        cache,
                        made: None,
                        seen: true,
                        #[cfg(test)]
                        drawn: false,
                    });
                }
            }
        }
        let Some(preview) = self.preview.shot.as_mut() else { return };
        preview.seen = true;
        let Some(shot) = preview.shown.clone() else {
            self.stop_preview();
            ui.weak("The shot's drawings could not be read.");
            return;
        };
        let (first, after) = shot.played();
        let time = ui.input(|i| i.time);
        let mut frame = preview.frame;
        let playing = preview.playing.is_some();
        let asked = self.preview.bar.show(ui, &mut frame, shot.duration.max(1), playing, true);
        match asked {
            Some(Asked::Toggle) if playing => self.stop_preview(),
            Some(Asked::Toggle) => self.start_preview(time, self.preview.bar.start(frame, first, after)),
            Some(Asked::Seek) => {
                self.stop_preview();
                if let Some(preview) = &mut self.preview.shot {
                    preview.frame = frame;
                }
            }
            None => {}
        }
        self.play_preview(time, (first, after), project.settings.frame_rate.as_f64());
        let Some(preview) = self.preview.shot.as_mut() else { return };
        if preview.playing.is_some() {
            ui.ctx().request_repaint();
        }
        preview.frame = preview.frame.min(shot.duration.max(1) - 1);
        let size = vec2(project.settings.width.max(1) as f32, project.settings.height.max(1) as f32);
        let rect = place(ui, size);
        let scale = FrameCache::scale_for(rect.width() / size.x * ui.ctx().pixels_per_point());
        // On paper, as in the viewport.
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        if let Some(picture) = preview.picture(ui.ctx(), &project, scale) {
            ui.painter().image(picture, rect, WHOLE, Color32::WHITE);
            #[cfg(test)]
            {
                preview.drawn = true;
            }
        }
    }

    /// Play the Preview panel's shot from `frame`, heard as the Animation page has it: what of
    /// its storyboard's sound lies under it. One on no storyboard is silent. What else plays
    /// stops; while a take is recorded, nothing is played over it.
    fn start_preview(&mut self, time: f64, frame: u32) {
        let Some(preview) = self.preview.shot.as_mut().filter(|_| self.sound.recording_from.is_none()) else { return };
        let project = self.session.project();
        let clip = project.storyboard_of(preview.of.0).and_then(|board| board.clip(preview.of.0).copied());
        let at = clip.filter(|_| self.sound.open).map(|clip| {
            let film = f64::from(clip.start) + f64::from(frame) - f64::from(clip.in_point);
            film / project.settings.frame_rate.as_f64()
        });
        preview.frame = frame;
        preview.playing = Some(Playing { since: time, from: frame, sound: at });
        (self.playing, self.sound.listening, self.sound.from) = (None, None, None);
        // The player is given the sound of this shot's storyboard before it plays.
        self.sync_sound(false);
        match at {
            Some(at) => self.sound.player.play(at),
            None => self.sound.player.stop(),
        }
    }

    /// Stop the Preview panel's shot on the frame it is on.
    pub(crate) fn stop_preview(&mut self) {
        let Some(played) = self.preview.shot.as_mut().and_then(|preview| preview.playing.take()) else { return };
        if played.sound.is_some() {
            self.sound.player.stop();
        }
    }

    /// While the Preview panel's shot plays, put it on the frame the clock says: the sound's,
    /// where it is heard.
    fn play_preview(&mut self, time: f64, (first, after): (u32, u32), rate: f64) {
        let Some(preview) = self.preview.shot.as_mut() else { return };
        let Some(Playing { since, from, sound }) = preview.playing else { return };
        let elapsed = match (sound, self.sound.player.position()) {
            (Some(began), Some(heard)) => heard - began,
            _ => time - since,
        };
        // A hair on, so that a frame started from is not rounded to the one before it.
        match playback_frame(from.saturating_sub(first), elapsed + 1e-6, rate, after.saturating_sub(first).max(1), self.preview.bar.looping) {
            Some(within) => {
                let round = first + within < preview.frame;
                preview.frame = first + within;
                // Round the loop, the sound starts again with the picture.
                if round && sound.is_some() {
                    self.start_preview(time, first + within);
                }
            }
            None => {
                preview.frame = after.saturating_sub(1);
                self.stop_preview();
            }
        }
    }

    /// The shot that plays in the Preview panel, if one does.
    pub(crate) fn previewed(&self) -> Option<ShotId> {
        self.preview.shot.as_ref().filter(|preview| preview.playing.is_some()).map(|preview| preview.of.0)
    }
}
