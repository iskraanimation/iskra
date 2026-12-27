//! What is brought in from files: characters, skins, rigs (plan §4.14, §4.17) and media, with the
//! windows that ask about them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use iskra_model::{LayerId, PegId};
use serde_json::{Value, json};

use crate::{IskraApp, dialogs};

/// Pictures being made of a rig's drawings (plan §4.17), before the rig is brought in.
pub(crate) struct RigJob {
    pub(crate) scene: std::path::PathBuf,
    /// The folder they are made in, taken away after.
    pub(crate) out: std::path::PathBuf,
    pub(crate) total: usize,
    pub(crate) done: Arc<AtomicUsize>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) thread: Option<std::thread::JoinHandle<iskra_io::Converted>>,
}

/// The Import Skins window's file, and what is asked of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkinsImport {
    pub path: std::path::PathBuf,
    /// Whether the file has parts with no `[skin …]` tag, which need a skin's name.
    pub untagged: bool,
    /// The skins its tags name.
    pub tagged: Vec<String>,
    /// The skin its untagged parts are of, as typed.
    pub name: String,
}

/// How wide the Import Rig window is.
const RIG_WINDOW_WIDTH: f32 = 520.0;

impl IskraApp {
    /// Ask which pictures and sound to bring in, starting in the project's own folders if it
    /// has them. One picture that starts a run of numbered ones is asked about: the run as one
    /// image sequence, or the picture alone.
    /// Ask for a layered file and bring the character in it into the shot that is open
    /// (plan §4.14).
    pub(crate) fn ask_import_character(&mut self) {
        let folder = self.session.path().and_then(|file| file.parent()).map(|folder| folder.join("Images")).filter(|images| images.is_dir());
        if let Some(path) = dialogs::import_character(folder.as_deref()) {
            self.import_character(&path);
        }
    }

    /// Bring a character in from a layered file, into the shot that is open, and select the
    /// peg that is over all of it. What of the file was left out is said in the status bar.
    pub(crate) fn import_character(&mut self, path: &std::path::Path) {
        // A file all of whose parts are in skins: which is the day one is asked first.
        if let Ok(design) = iskra_io::read_character(path)
            && design.nodes.is_empty()
        {
            self.day_skin = Some((path.to_path_buf(), design.skins.into_iter().map(|(name, _)| name).collect()));
            return;
        }
        self.import_character_with(path, None);
    }

    /// Bring the character in from `path`, with `day` the skin whose parts are the day drawings
    /// where the file has its parts all in skins.
    pub(crate) fn import_character_with(&mut self, path: &std::path::Path, day: Option<&str>) {
        let Some(shot) = self.shot else { return };
        let Some(made) = self.run_for("character.import", json!({ "path": path, "shot": shot.0, "day": day })) else { return };
        if let Some(peg) = made["peg"].as_u64() {
            (self.layer, self.peg, self.picked) = (None, Some(PegId(peg)), [peg].into());
        }
        let skipped: Vec<&str> = made["skipped"].as_array().into_iter().flatten().filter_map(|said| said.as_str()).collect();
        if !skipped.is_empty() {
            self.error = Some(format!("Left out of the import: {}", skipped.join("; ")));
        }
    }

    /// Make a skin of a layer of pictures from `folder`, of the same file names, named after
    /// the folder, and show the shot in it. What files the folder lacks is said in the status
    /// bar.
    pub(crate) fn skin_from_folder(&mut self, layer: LayerId, folder: &std::path::Path) {
        let Some(made) = self.run_for("skin.fromFolder", json!({ "layer": layer.0, "folder": folder })) else { return };
        if let (Some(shot), Some(skin)) = (self.shot, made["skin"].as_u64()) {
            self.run("shot.setSkin", json!({ "shot": shot.0, "skin": skin }));
        }
        let lacks: Vec<&str> = made["lacks"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !lacks.is_empty() {
            self.error = Some(format!("The skin has no picture for {}: those show the day ones", lacks.join(", ")));
        }
    }

    /// Ask for a layered file to bring skins in from, onto the character in the shot, and open
    /// the Import Skins window for it.
    pub(crate) fn ask_import_skins(&mut self) {
        let folder = self.session.path().and_then(|file| file.parent()).map(|folder| folder.join("Images")).filter(|images| images.is_dir());
        let Some(path) = dialogs::import_character(folder.as_deref()) else { return };
        self.open_skins_import(&path);
    }

    /// Open the Import Skins window for the file at `path`: what it holds is read first, to
    /// know whether its parts need a skin's name.
    pub(crate) fn open_skins_import(&mut self, path: &std::path::Path) {
        match iskra_io::read_character(path) {
            Ok(design) => {
                let tagged = design.skins.iter().map(|(name, _)| name.clone()).collect();
                self.importing_skins = Some(SkinsImport { path: path.to_path_buf(), untagged: !design.nodes.is_empty(), tagged, name: String::new() });
            }
            Err(why) => self.error = Some(why),
        }
    }

    /// The Import Skins window (plan §4.8): what the file's parts go onto, the peg in hand's
    /// character or every layer of the shot; the skins its tags name; and for its parts with
    /// no tag, the skin they are, by a name.
    pub(crate) fn skins_window(&mut self, ctx: &egui::Context) {
        let Some(mut import) = self.importing_skins.clone() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let onto = self.peg.and_then(|peg| self.shot()?.peg(peg)).map(|peg| (peg.id, peg.name.clone()));
        let mut go = false;
        let window = egui::Window::new("Import Skins").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.open(&mut open).show(ctx, |ui| {
            ui.label(import.path.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned()));
            match &onto {
                Some((_, name)) => ui.label(format!("Onto the parts under {name}")),
                None => ui.label("Onto every layer of the shot: select the character's peg to bring them onto it alone"),
            };
            ui.weak("Each part becomes the variant of the drawing of its name, in place of one it has. No layer is made");
            if !import.tagged.is_empty() {
                ui.label(format!("Skins tagged in the file: {}", import.tagged.join(", ")));
            }
            if import.untagged {
                ui.horizontal(|ui| {
                    ui.label("Skin");
                    ui.add(egui::TextEdit::singleline(&mut import.name).hint_text("Night"))
                        .on_hover_text("The skin the file's parts with no [skin …] tag are of");
                });
            }
            let ready = !import.untagged || !import.name.trim().is_empty();
            let button = ui.add_enabled(ready, egui::Button::new("Import"));
            #[cfg(test)]
            {
                self.skins_import_button = Some(button.rect);
            }
            go = button.clicked();
        });
        if go {
            self.importing_skins = None;
            let params = json!({ "path": import.path, "shot": self.shot.map(|shot| shot.0), "peg": onto.map(|(peg, _)| peg.0), "name": import.name });
            if let Some(made) = self.run_for("skin.import", params) {
                let said: Vec<&str> = made["said"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if !said.is_empty() {
                    self.error = Some(format!("Skins brought in. {}", said.join("; ")));
                }
            }
        } else if open {
            self.importing_skins = Some(import);
        } else {
            self.importing_skins = None;
        }
    }

    /// The window that asks, of a character file all of whose parts are in skins, which skin's
    /// parts are the day drawings: the others come in as their variants.
    pub(crate) fn day_skin_window(&mut self, ctx: &egui::Context) {
        let Some((path, names)) = self.day_skin.clone() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut picked = None;
        let window = egui::Window::new("Import Character").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.open(&mut open).show(ctx, |ui| {
            ui.label("Every part of this file is in a skin. Which are the day drawings?");
            ui.weak("The parts of the others come in as their variants.");
            ui.horizontal_wrapped(|ui| {
                for name in &names {
                    if ui.button(name).clicked() {
                        picked = Some(name.clone());
                    }
                }
            });
        });
        if let Some(day) = picked {
            self.day_skin = None;
            self.import_character_with(&path, Some(&day));
        } else if !open {
            self.day_skin = None;
        }
    }

    /// Open the Import Rig window (plan §4.17), with the drawing converter it was given last.
    pub(crate) fn ask_import_rig(&mut self) {
        let converter = self.prefs.rig_converter.as_ref().map_or(String::new(), |path| path.display().to_string());
        self.importing_rig = Some((converter, String::new()));
    }

    /// The Import Rig window: where the drawing converter is, and the scene, each typed or
    /// browsed to, with no filter on the kind of file.
    pub(crate) fn rig_window(&mut self, ctx: &egui::Context) {
        let Some((mut converter, mut scene)) = self.importing_rig.clone() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let (mut go, mut cancel) = (false, false);
        // A width of its own, which the fields fill; nothing in it wraps.
        let window = egui::Window::new("Import Rig").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        let shown = window.min_width(RIG_WINDOW_WIDTH).max_width(RIG_WINDOW_WIDTH).open(&mut open).show(ctx, |ui| {
            let hint = "The program that turns the scene's drawings into pictures. With none, the drawings come in empty, named as in the scene";
            let rows = [("Drawing converter", &mut converter, hint), ("Scene", &mut scene, "The scene file the rig is in")];
            // The names in a column as wide as the longest of them, put to its right.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let names = rows.iter().map(|(title, ..)| ui.painter().layout_no_wrap(title.to_string(), font.clone(), egui::Color32::PLACEHOLDER).size().x);
            let names = names.fold(0.0, f32::max);
            for (title, path, hint) in rows {
                ui.horizontal(|ui| {
                    let height = ui.spacing().interact_size.y;
                    ui.allocate_ui_with_layout(egui::vec2(names, height), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.set_min_size(egui::vec2(names, height));
                        ui.label(title);
                    });
                    // The field takes what the Browse button leaves.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Browse…").clicked()
                            && let Some(picked) = dialogs::pick_any(title)
                        {
                            *path = picked.display().to_string();
                        }
                        let field = ui.add(egui::TextEdit::singleline(path).desired_width(ui.available_width())).on_hover_text(hint);
                        #[cfg(test)]
                        if title == "Scene" {
                            self.rig_window_gaps[1] = field.rect.width();
                        }
                        #[cfg(not(test))]
                        let _ = field;
                    });
                });
            }
            ui.separator();
            // At the right edge, Import before Cancel, in a row of a button's height: a layout of
            // its own would take all the height there is, and the window would grow to it.
            let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cancelled = ui.button("Cancel");
                #[cfg(test)]
                {
                    self.rig_window_gaps[0] = ui.max_rect().right() - cancelled.rect.right();
                }
                cancel = cancelled.clicked();
                go = ui.add_enabled(!scene.trim().is_empty(), egui::Button::new("Import")).clicked();
            });
            ui.min_rect()
        });
        #[cfg(test)]
        {
            self.rig_window_size = shown.as_ref().map(|shown| shown.response.rect.size());
            self.rig_window_fits = shown.as_ref().is_some_and(|shown| shown.inner.is_some_and(|inner| shown.response.rect.contains_rect(inner)));
        }
        #[cfg(not(test))]
        let _ = shown;
        self.importing_rig = (open && !cancel).then_some((converter.clone(), scene.clone()));
        if go {
            let converter = converter.trim();
            self.prefs.rig_converter = (!converter.is_empty()).then(|| std::path::PathBuf::from(converter));
            self.importing_rig = None;
            let scene = std::path::PathBuf::from(scene.trim());
            match self.prefs.rig_converter.clone() {
                Some(converter) => self.convert_rig(&scene, converter),
                None => self.import_rig(&scene, None),
            }
        }
    }

    /// Start making pictures of a rig's drawings with the drawing converter, on a thread of its
    /// own; the rig is brought in when they are made (see `rig_progress`).
    pub(crate) fn convert_rig(&mut self, scene: &std::path::Path, converter: std::path::PathBuf) {
        let read = match iskra_io::RigScene::read(scene) {
            Ok(read) => read,
            Err(why) => {
                self.error = Some(why);
                return;
            }
        };
        let project = self.session.project();
        // As many drawing pixels a unit of the grid as the shot's drawings have a scene unit.
        let pixels = read.unit_size(project.settings.height)[0] * project.settings.drawing_density;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let out = std::env::temp_dir().join(format!("iskra-rig-{}-{now}", std::process::id()));
        let (done, cancel) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let total = iskra_io::drawing_count(&read);
        let threads = std::thread::available_parallelism().map_or(4, |count| count.get());
        let (counted, stop, folder) = (done.clone(), cancel.clone(), out.clone());
        let thread = std::thread::spawn(move || {
            iskra_io::convert_drawings(&read, &iskra_io::ConverterProgram::new(converter), &folder, pixels, threads, &counted, &stop)
        });
        self.log.say(format!("rig import: making pictures of {total} drawings of {} in {}", scene.display(), out.display()));
        self.rig_job = Some(RigJob { scene: scene.to_path_buf(), out, total, done, cancel, thread: Some(thread) });
    }

    /// While a rig's drawings are being made pictures of: how far it has got, and Cancel; once
    /// they are made, the rig brought in with them, and the folder they were made in taken away.
    pub(crate) fn rig_progress(&mut self, ctx: &egui::Context) {
        let Some(job) = &mut self.rig_job else { return };
        if job.thread.as_ref().is_some_and(|thread| !thread.is_finished()) {
            let done = job.done.load(Ordering::Relaxed);
            let window = egui::Window::new("Import Rig").id(egui::Id::new("rig progress")).collapsible(false).resizable(false);
            window.anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
                ui.label(format!("Making pictures of the drawings: {done} of {}", job.total));
                ui.add(egui::ProgressBar::new(done as f32 / job.total.max(1) as f32).desired_width(300.0));
                if ui.button("Cancel").clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let Some(mut job) = self.rig_job.take() else { return };
        let converted = job.thread.take().and_then(|thread| thread.join().ok()).unwrap_or_default();
        for line in &converted.log {
            self.log.say(format!("rig import: {line}"));
        }
        if converted.cancelled {
            self.error = Some("The rig import was cancelled".to_string());
        } else if converted.failed {
            self.error = Some(
                "The drawing converter made no picture of the first drawing, and the rig was not brought in: what it said is in the Log panel".to_string(),
            );
        } else {
            self.log.say(format!("rig import: {} pictures made of {} drawings", converted.pictures, converted.drawings));
            self.import_rig(&job.scene, Some(&job.out));
        }
        _ = std::fs::remove_dir_all(&job.out);
    }

    /// Bring a rig in from a scene, into the shot that is open. What was not brought is said in
    /// the log, a line each, and the status bar says how much came in.
    pub(crate) fn import_rig(&mut self, scene: &std::path::Path, pictures: Option<&std::path::Path>) {
        let Some(shot) = self.shot else { return };
        let Some(made) = self.run_for("rig.import", json!({ "path": scene, "shot": shot.0, "pictures": pictures })) else { return };
        let count = |what: &str| made[what].as_array().map_or(0, Vec::len);
        let report: Vec<&str> = made["report"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        self.log.say(format!(
            "rig import of {}: {} pegs, {} layers, {} composites, {} cutters, {} palettes; a unit of its grid is {} by {} of the shot's pixels",
            scene.display(),
            count("pegs"),
            count("layers"),
            count("composites"),
            count("effects"),
            count("palettes"),
            made["units"][0],
            made["units"][1],
        ));
        for line in &report {
            self.log.say(format!("rig import: {line}"));
        }
        let some = |count: usize, one: &str, many: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {many}") };
        let left = match report.len() {
            0 => String::new(),
            count => format!("; {} not brought, listed in the Log panel", some(count, "thing", "things")),
        };
        let (pegs, layers, composites) =
            (some(count("pegs"), "peg", "pegs"), some(count("layers"), "layer", "layers"), some(count("composites"), "composite", "composites"));
        self.error = Some(format!("Rig brought in: {pegs}, {layers}, {composites}{left}"));
    }

    pub(crate) fn ask_import_media(&mut self) {
        let folder = self.session.path().and_then(|file| file.parent()).map(|folder| folder.join("Images")).filter(|images| images.is_dir());
        let Some(paths) = dialogs::import_media(folder.as_deref()) else { return };
        let run = match &paths[..] {
            [one] => iskra_io::sequence_from(one).map(|frames| frames.len()),
            _ => None,
        };
        let sequence = run.is_some_and(|frames| {
            let question = format!(
                "This picture is the first of {frames} numbered ones. Bring them in as one image sequence? Otherwise it comes in as a picture of its own."
            );
            dialogs::confirm("Image Sequence", &question, "As a Sequence")
        });
        self.import_media(paths, sequence);
    }

    /// Bring files into the project as media items, into the bin that is open on the Media
    /// page. What could not be read is said in the status bar.
    pub(crate) fn import_media(&mut self, paths: Vec<std::path::PathBuf>, sequence: bool) {
        let bin = self.session.project().bin_or_master(self.media.bin);
        if let Some(made) = self.run_for("media.import", json!({ "paths": paths, "sequence": sequence, "bin": bin.map(|bin| bin.0) })) {
            let problems: Vec<&str> = made["problems"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            self.error = match &problems[..] {
                [] => None,
                [one] => Some(one.to_string()),
                [first, rest @ ..] => Some(format!("{first}; and {} more could not be read", rest.len())),
            };
        }
    }

    /// Read the files of media items again, with the layers placed from them. What could not
    /// be read is said in the status bar.
    pub(crate) fn refresh_media(&mut self, media: &[iskra_model::MediaId]) {
        let refreshed = self.run_for("media.refresh", json!({ "media": media }));
        self.forget_files(media);
        if let Some(problems) = refreshed.as_ref().and_then(|done| done["problems"].as_array()).filter(|problems| !problems.is_empty()) {
            self.error = Some(problems.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "));
        }
    }

    /// Let go of what the window has read of the files of media items, to read it anew.
    pub(crate) fn forget_files(&mut self, media: &[iskra_model::MediaId]) {
        for id in media {
            self.sound.files.forget(*id);
        }
        // The player is given the sounds again; the one listened to plays on as it was.
        self.sound.heard = None;
        (self.preview.picture, self.preview.files) = (None, None);
    }

    /// Put a picture or an image sequence into the shot that is worked on, as a layer on top,
    /// a sequence from the playhead on, and select the layer.
    pub(crate) fn place_media(&mut self, media: iskra_model::MediaId) {
        let Some(shot) = self.shot else {
            self.error = Some("No shot is open to put the picture into.".to_string());
            return;
        };
        self.load_shot();
        if let Some(layer) =
            self.run_for("media.place", json!({ "media": media.0, "shot": shot.0, "frame": self.tools.frame })).and_then(|made| made["id"].as_u64())
        {
            (self.layer, self.peg) = (Some(LayerId(layer)), None);
        }
    }
}
