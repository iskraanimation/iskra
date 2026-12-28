//! The Export page as the app runs it (plan §7.14): its layout, presets, the Game export and the
//! render queue. What the page itself draws and keeps is in `export.rs`.

use egui::Color32;
use iskra_model::ShotId;
use serde_json::{Value, json};

use crate::dock::Panel;
use crate::theme::Theme;
use crate::{IskraApp, dialogs, export, icons, prefs};

impl IskraApp {
    /// The storyboard the Export page renders: the one the Storyboard page shows, or the
    /// project's first.
    pub(crate) fn export_board(&self) -> Option<std::sync::Arc<iskra_model::Storyboard>> {
        let project = self.session.project();
        project.storyboards.iter().find(|board| Some(board.id) == self.storyboard).or(project.storyboards.first()).cloned()
    }

    /// The Export page (plan §7.14): the render settings, the viewer over the storyboard's
    /// shots, and the render queue.
    pub(crate) fn export_page(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let file = self.session.path().map(std::path::Path::to_path_buf);
        let board = self.export_board();
        let mut actions = Vec::new();
        // A file's name made of parts may have the project's in it.
        self.export.project_name = self.name();
        egui::Panel::left("render settings").default_size(290.0).min_size(240.0).show(ui, |ui| {
            actions.extend(self.export.settings_panel(ui, &project, file.as_deref(), board.as_deref(), &self.prefs.render_presets, self.shot));
        });
        egui::Panel::right("render queue").default_size(300.0).min_size(220.0).show(ui, |ui| actions.extend(self.export.queue_panel(ui, &project)));
        let rows = board.as_deref().map_or(0, |board| export::ExportPage::pass_rows(&project, board).len());
        // With room for what a pass can't carry, where the shots have passes.
        let note = if rows > 1 { 32.0 } else { 0.0 };
        egui::Panel::bottom("export shots").exact_size(export::ExportPage::strip_height(rows) + note).show(ui, |ui| {
            actions.extend(self.export.shots_strip(ui, &project, board.as_deref(), self.shot));
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            // Under the viewer, the film as a line, and how it plays.
            egui::Panel::bottom("export transport").show(ui, |ui| self.export_transport(ui, board.as_deref()));
            self.panel(ui, Panel::Viewport);
        });
        for action in actions {
            match action {
                export::Action::Add => drop(self.add_render_job()),
                export::Action::RenderAll => (self.export.only, self.export.rendering) = (None, true),
                export::Action::Render(boxes) => self.render_boxes(&project, &boxes),
                export::Action::Stop => self.stop_rendering(),
                export::Action::Remove(job) => self.export.jobs.retain(|other| other.id != job),
                export::Action::Forget(at) => {
                    self.export.picked.clear();
                    self.session.note(|p| {
                        if at < p.renders.len() {
                            p.renders.remove(at);
                        }
                    });
                }
                export::Action::Reveal(at) => dialogs::reveal(&at),
                export::Action::ChooseFolder => {
                    if let Some(folder) = dialogs::render_folder() {
                        self.export.dest = Some(folder);
                    }
                }
                export::Action::Show(shot) => self.set_shot(shot),
                export::Action::RenamePass(from, to) => self.rename_pass(&from, &to),
                export::Action::EditList(format) => self.write_edit_list(format),
                export::Action::ExportGame => {
                    // What an earlier export wrote is not written over unasked.
                    let there = self.game_file_there();
                    let question = |at: &std::path::Path| format!("{} is there already.\n\nReplace it and its pages?", at.display());
                    if there.is_none_or(|at| dialogs::confirm("Already Exported", &question(&at), "Replace")) {
                        self.export_game();
                    }
                }
                export::Action::SetRig(shot, name) => self.set_shot_role(shot, iskra_model::ShotRole::Rig, Some(name)),
                export::Action::UnshareRig(character) => {
                    if self.run_for("character.unshare", json!({ "character": character.0 })).is_some() {
                        self.export.said = Some("The rig is let go: each shot keeps it as it is".to_string());
                    }
                }
                export::Action::CheckGamePages => self.check_game_pages(),
                export::Action::GoTo { shot, node, frame } => self.go_to(shot, node, frame),
                export::Action::Again(at) => {
                    if let Some(record) = project.renders.get(at) {
                        self.export.job_again(&project, record);
                    }
                }
                export::Action::SavePreset(name) => self.save_render_preset(&name),
                export::Action::RenamePreset(at, name) => {
                    // A name that another preset has is left to that one.
                    let taken = self.prefs.render_presets.iter().enumerate().any(|(other, preset)| other != at && preset.name == name);
                    if let Some(preset) = self.prefs.render_presets.get_mut(at).filter(|_| !taken) {
                        preset.name = name;
                    }
                }
                export::Action::ClearPreset(at) => {
                    let asked =
                        self.prefs.render_presets.get(at).map(|preset| format!("Delete the render preset “{}”? It can't be brought back.", preset.name));
                    if asked.is_some_and(|question| dialogs::confirm("Delete Preset", &question, "Delete")) {
                        self.prefs.render_presets.remove(at);
                    }
                }
                export::Action::ImportPreset => {
                    if let Some(path) = dialogs::import_render_preset() {
                        self.import_render_preset(&path);
                    }
                }
                export::Action::ExportPreset(at) => {
                    if let Some((preset, path)) =
                        self.prefs.render_presets.get(at).and_then(|preset| Some((preset.clone(), dialogs::export_render_preset(&preset.name)?)))
                    {
                        self.export_render_preset(&preset, &path);
                    }
                }
            }
        }
    }

    /// A number of frames of the film as the Export page shows it: as timecode, or frames.
    pub(crate) fn film_length(&self, frames: i64, in_frames: bool) -> String {
        if in_frames { format!("{frames} frames") } else { iskra_model::timecode(frames, self.session.project().settings.frame_rate) }
    }

    /// The bar's *DURATION*: the whole film's length, in timecode or frames, as a right-click
    /// picks.
    pub(crate) fn film_duration(&mut self, ui: &mut egui::Ui) {
        let length = self.export_board().map_or(0, |board| board.end());
        let said = self.film_length(i64::from(length), self.prefs.duration_in_frames);
        let shown = ui
            .label(egui::RichText::new(format!("DURATION  {said}")).monospace())
            .on_hover_text("The whole film's length. A right-click shows it in frames or as timecode");
        shown.context_menu(|ui| {
            ui.radio_value(&mut self.prefs.duration_in_frames, false, "Timecode");
            ui.radio_value(&mut self.prefs.duration_in_frames, true, "Frames");
        });
    }

    /// Under the Export page's viewer: a line of the whole film with its playhead, dragged to
    /// scrub, as an editor's; under it where the playhead is, read as a right-click picks,
    /// the buttons that play the film from shot to shot, and Mute.
    fn export_transport(&mut self, ui: &mut egui::Ui, board: Option<&iskra_model::Storyboard>) {
        let theme = Theme::of(ui.ctx());
        let length = board.map_or(0, |board| board.end()).max(1);
        // The line: the shots' cuts as ticks, and the playhead as a small mark on it.
        let (line, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), 14.0), egui::Sense::click_and_drag());
        let rect = line.rect;
        let x_of = |frame: u32| rect.left() + rect.width() * frame as f32 / length as f32;
        painter.hline(rect.x_range(), rect.center().y, egui::Stroke::new(2.0, theme.border));
        for clip in board.map(|board| board.clips()).unwrap_or_default() {
            painter.vline(x_of(clip.start), egui::Rangef::new(rect.center().y - 3.0, rect.center().y + 3.0), egui::Stroke::new(1.0, theme.text_muted));
        }
        // The storyboard's markers, as small marks under the line.
        for marker in board.map(|board| board.markers.as_slice()).unwrap_or_default() {
            let x = x_of(marker.frame);
            let mark = [egui::pos2(x, rect.bottom() - 4.0), egui::pos2(x - 3.0, rect.bottom()), egui::pos2(x + 3.0, rect.bottom())];
            let [r, g, b] = marker.colour;
            painter.add(egui::Shape::convex_polygon(mark.to_vec(), Color32::from_rgb(r, g, b), egui::Stroke::NONE));
        }
        let head = x_of(self.film_frame.min(length - 1));
        let mark = [egui::pos2(head - 5.0, rect.top()), egui::pos2(head + 5.0, rect.top()), egui::pos2(head, rect.top() + 7.0)];
        painter.add(egui::Shape::convex_polygon(mark.to_vec(), theme.accent, egui::Stroke::NONE));
        painter.vline(head, rect.y_range(), egui::Stroke::new(1.0, theme.accent));
        #[cfg(test)]
        {
            self.export_line = Some(rect);
        }
        if let Some(pos) = line.interact_pointer_pos().filter(|_| line.clicked() || line.dragged()) {
            self.playing = None;
            self.film_frame = (((pos.x - rect.left()) / rect.width() * length as f32).floor().max(0.0) as u32).min(length - 1);
            self.follow_playhead();
        }
        line.on_hover_text("The whole film: click or drag to go to a frame. The ticks are the cuts");
        // Where the playhead is, the transport in the middle, and Mute at the right.
        let row = ui.allocate_space(egui::vec2(ui.available_width(), 28.0)).1;
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let reading = self.time_reading();
        let shown = left.label(egui::RichText::new(&reading).monospace()).on_hover_text("Where the playhead is. A right-click picks how it is read");
        #[cfg(test)]
        {
            self.export_reading = Some((shown.rect, reading.clone()));
        }
        shown.context_menu(|ui| {
            for kind in prefs::TimeReading::ALL {
                if ui.radio(self.prefs.time_reading == kind, kind.label()).clicked() {
                    self.prefs.time_reading = kind;
                    ui.close();
                }
            }
        });
        const BUTTONS: f32 = 4.0 * 30.0;
        let middle = egui::Rect::from_center_size(row.center(), egui::vec2(BUTTONS, row.height()));
        let mut middle = ui.new_child(egui::UiBuilder::new().max_rect(middle).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if icons::button(&mut middle, "shot-previous", false, &self.hint("Previous Shot", "shot.previousCut")).clicked() {
            self.step_shot(ui.ctx(), false);
        }
        let (icon, title) = if self.playing.is_some() { ("square", "Stop") } else { ("play", "Play") };
        if icons::button(&mut middle, icon, false, &self.hint(title, "playback.toggle")).clicked() {
            self.toggle_play(ui.ctx());
        }
        if icons::button(&mut middle, "shot-next", false, &self.hint("Next Shot", "shot.nextCut")).clicked() {
            self.step_shot(ui.ctx(), true);
        }
        if icons::button(&mut middle, "loop", self.export_looping, "Loop: play the film again from its first frame after its last").clicked() {
            self.export_looping = !self.export_looping;
        }
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let (icon, hint) =
            if self.muted { ("sound-off", "Muted: the film plays silently here. Click to hear it") } else { ("sound", "Mute: play the film silently here") };
        if icons::button(&mut right, icon, self.muted, hint).clicked() {
            self.muted = !self.muted;
        }
    }

    /// Where the Export page's playhead is, read as the preferences say. A frame in no shot
    /// has no shot's time.
    pub(crate) fn time_reading(&self) -> String {
        let rate = self.session.project().settings.frame_rate;
        let clip = self.clip().filter(|_| !self.in_gap);
        match self.prefs.time_reading {
            prefs::TimeReading::TimelineTimecode => iskra_model::timecode(i64::from(self.film_frame), rate),
            prefs::TimeReading::ShotTimecode => {
                clip.map_or_else(|| "--:--:--:--".to_string(), |clip| iskra_model::timecode(i64::from(self.tools.frame) - i64::from(clip.in_point), rate))
            }
            prefs::TimeReading::TimelineFrame => format!("Frame {}", self.film_frame + 1),
            prefs::TimeReading::SourceFrame => clip.map_or_else(|| "Frame --".to_string(), |_| format!("Frame {}", self.tools.frame + 1)),
        }
    }

    /// Rename a pass in every shot that has it, with what the Export page has switched of it.
    pub(crate) fn rename_pass(&mut self, from: &str, to: &str) {
        if self.run_for("pass.rename", json!({ "from": from, "to": to })).is_some() {
            self.export.pass_renamed(from, to);
            if self.export_pass.as_deref() == Some(from) {
                self.export_pass = Some(to.to_string());
            }
        }
    }

    /// Keep the Export page's settings as a preset of the user's under `name`; a preset of
    /// that name becomes these settings.
    pub(crate) fn save_render_preset(&mut self, name: &str) {
        let take = self.export.take;
        let preset = iskra_export::Preset {
            name: name.to_string(),
            settings: self.export.settings.fitted(),
            film: take == export::Take::Film,
            this_shot: take == export::Take::Current,
            naming: Some(self.export.file_naming.clone()),
            passes: Some(self.export.passes_switched()),
        };
        match self.prefs.render_presets.iter_mut().find(|other| other.name == name) {
            Some(own) => *own = preset,
            None => self.prefs.render_presets.push(preset),
        }
    }

    /// Bring a render preset in from its file, as one of the user's, and take its settings.
    /// One of its name that is there already is replaced.
    pub(crate) fn import_render_preset(&mut self, path: &std::path::Path) {
        let read = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| iskra_export::Preset::from_json(&text));
        match read {
            Ok(preset) => {
                self.export.take_own(&preset);
                self.save_render_preset(&preset.name);
            }
            Err(why) => self.error = Some(format!("{}: {why}", path.display())),
        }
    }

    /// Write a render preset as a file, to hand to someone else.
    pub(crate) fn export_render_preset(&mut self, preset: &iskra_export::Preset, path: &std::path::Path) {
        if let Err(why) = std::fs::write(path, preset.to_json()) {
            self.error = Some(format!("{} could not be written: {why}", path.display()));
        }
    }

    /// Write the storyboard's cut as an edit list where the Export page renders to, naming the
    /// shots' movies as the page's settings would write them.
    pub(crate) fn write_edit_list(&mut self, format: iskra_export::ListFormat) {
        let (Some(board), Some(dest)) = (self.export_board(), self.export.dest(self.session.path())) else {
            self.error = Some("Choose a folder to render into, or save the project first.".to_string());
            return;
        };
        let movies = if self.export.settings.format.is_movie() { self.export.settings.format } else { iskra_export::Format::Mov };
        match self.run_for("export.editList", json!({ "storyboard": board.id.0, "folder": dest, "format": format, "movies": movies })) {
            Some(made) => self.export.said = made["file"].as_str().map(|file| format!("Edit list written: {file}")),
            None => self.export.said = None,
        }
    }

    /// The file the Game export would write over: the package, or its first page where the
    /// package itself is gone.
    pub(crate) fn game_file_there(&self) -> Option<std::path::PathBuf> {
        let (folder, name) = (self.export.dest(self.session.path())?.join("Game"), self.export.game.name());
        ["iskrt", "png"].into_iter().map(|ending| folder.join(format!("{name}.{ending}"))).find(|file| file.exists())
    }

    /// Export the Game tab's character into the Game folder of the place renders go to
    /// (ISKRA-RUNTIME), by the engine's `export.game`, as the command line does.
    pub(crate) fn export_game(&mut self) {
        let (Some(board), Some(dest)) = (self.export_board(), self.export.dest(self.session.path())) else {
            self.error = Some("Choose a folder to render into, or save the project first.".to_string());
            return;
        };
        let game = &self.export.game;
        let folder = dest.join("Game");
        let params = json!({ "storyboard": board.id.0, "character": game.character, "folder": folder, "name": game.name(), "options": game.options });
        self.export.said = self.run_for("export.game", params).map(|made| {
            let (files, warnings) = (made["files"].as_array().map_or(0, Vec::len), made["warnings"].as_array().map_or(0, Vec::len));
            let warned = match warnings {
                0 => String::new(),
                1 => ", with a warning".to_string(),
                _ => format!(", with {warnings} warnings"),
            };
            format!("{} written into {}{warned}", if files == 1 { "1 file".to_string() } else { format!("{files} files") }, folder.display())
        });
    }

    /// Give `shot` the role `role` for the Game export (ISKRA-RUNTIME §3.1). Made the rig of
    /// `character`, or of the one it is of or its only one, its keys are taken away: where it
    /// has any, the user is asked first. What the other shots had of their own that went into
    /// the rig is said on the Game tab and in the log.
    pub(crate) fn set_shot_role(&mut self, shot: ShotId, role: iskra_model::ShotRole, character: Option<String>) {
        let project = self.session.project();
        let Some(found) = project.shot(shot) else { return };
        if role == iskra_model::ShotRole::Rig {
            let tops = found.character_tops();
            let name = character.clone().or_else(|| project.character_of(shot).map(|held| held.name.clone())).or_else(|| match tops.as_slice() {
                [(_, only)] => Some(only.clone()),
                _ => None,
            });
            if let Some((name, root)) = name.and_then(|name| found.character_named(&name).map(|root| (name, root))) {
                let (keys, changes) = found.character_keys(root);
                if keys + changes > 0 {
                    let counted = |count: usize, one: &str, many: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {many}") };
                    let what = match (keys, changes) {
                        (_, 0) => counted(keys, "key", "keys"),
                        (0, _) => counted(changes, "change of drawing", "changes of drawing"),
                        _ => format!("{} and {}", counted(keys, "key", "keys"), counted(changes, "change of drawing", "changes of drawing")),
                    };
                    let question = format!(
                        "{} has {what} on {name}. They will be taken away, and the pose of its first frame kept as the rig's rest. The rest of the shot keeps its own. Undo brings them back.",
                        found.name
                    );
                    if !dialogs::confirm("Make the Rig", &question, "Make the Rig") {
                        return;
                    }
                }
            }
        }
        let params = json!({ "shot": shot.0, "role": role, "character": character });
        let Some(made) = self.run_for("shot.setRole", params) else { return };
        let project = self.session.project();
        let added: Vec<String> = made["added"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|from| {
                let shot = project.shot(ShotId(from["shot"].as_u64()?))?;
                let names: Vec<&str> = from["names"].as_array()?.iter().filter_map(Value::as_str).collect();
                (!names.is_empty()).then(|| format!("{}: {}", shot.name, names.join(", ")))
            })
            .collect();
        let Some(held) = project.character_of(shot) else { return };
        let rig = project.shot(held.rig).map_or_else(String::new, |rig| rig.name.clone());
        let added = if added.is_empty() { String::new() } else { format!("; taken into it from {}", added.join("; ")) };
        let said = format!("{}'s rig is {rig}{added}", held.name);
        self.log.say(said.clone());
        self.export.said = Some(said);
    }

    /// Check the Game tab's character as its export would, packing its drawings onto pages and
    /// checking its package, writing nothing: what the tab then lists until something changes.
    pub(crate) fn check_game_pages(&mut self) {
        let Some(board) = self.export_board() else { return };
        let game = &self.export.game;
        let params = json!({ "storyboard": board.id.0, "character": game.character, "options": game.options });
        let Some(found) = self.run_for("export.gameCheck", params) else { return };
        let problem = |found: &Value| {
            let (shot, message) = (iskra_model::ShotId(found["shot"].as_u64()?), found["message"].as_str()?);
            let node = found["node"].as_u64();
            let mut problem = match found["severity"].as_str()? {
                "error" => iskra_game_export::Problem::error(shot, node, message),
                _ => iskra_game_export::Problem::warning(shot, node, message),
            };
            problem.frame = found["frame"].as_u64().map(|frame| frame as u32);
            Some(problem)
        };
        let problems = found["problems"].as_array().map(|all| all.iter().filter_map(problem).collect()).unwrap_or_default();
        // Of the project as the check leaves it: the shots it loaded are let go again.
        let project = self.session.project().clone();
        self.export.game.set_pages_checked(&project, board.id, problems);
    }

    /// Make a render job of what is selected on the Export page, with its settings as they are.
    pub(crate) fn add_render_job(&mut self) -> Option<u64> {
        self.burn_what_is_shown();
        let project = self.session.project().clone();
        let board = self.export_board()?;
        let Some(dest) = self.export.dest(self.session.path()) else {
            self.error = Some("Choose a folder to render into, or save the project first.".to_string());
            return None;
        };
        self.export.add_job(&project, &board, dest, self.shot)
    }

    /// Render these boxes of the queue alone (plan §7.14): of a job, the parts that wait, or
    /// where none do all of them again, over what they made; a render the project knows of,
    /// again as it was rendered.
    pub(crate) fn render_boxes(&mut self, project: &iskra_model::Project, boxes: &[export::Boxed]) {
        let mut jobs = Vec::new();
        for of in boxes {
            match *of {
                export::Boxed::Job(id) => {
                    let Some(job) = self.export.jobs.iter_mut().find(|job| job.id == id) else { continue };
                    if !job.parts.iter().any(|part| part.state == export::State::Waiting) {
                        job.if_exists = iskra_export::IfExists::Replace;
                        for part in &mut job.parts {
                            part.state = export::State::Waiting;
                        }
                    }
                    jobs.push(id);
                }
                export::Boxed::Record(at) => jobs.extend(project.renders.get(at).and_then(|record| self.export.job_again(project, record))),
            }
        }
        self.export.picked.clear();
        (self.export.only, self.export.rendering) = (Some(jobs), true);
    }

    /// Stop working through the render queue, after the frames in hand.
    fn stop_rendering(&mut self) {
        self.export.rendering = false;
        self.export.only = None;
        if let Some(running) = &self.export.running {
            running.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Work through the render queue (plan §7.14): take what the part in hand has come to, and
    /// while the queue is being rendered start the next part that waits. A part is rendered
    /// on a thread of its own, from the project as it was when the part was started, so the
    /// app is worked in meanwhile.
    pub(crate) fn render_on(&mut self, ctx: &egui::Context) {
        if let Some(running) = &self.export.running {
            match running.result.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                came => {
                    let running = self.export.running.take().expect("it is running");
                    for shot in &running.loaded {
                        self.session.unload_shot(*shot);
                    }
                    let Some(job) = self.export.jobs.iter_mut().find(|job| job.id == running.job) else { return };
                    let state = match came {
                        Ok(Ok(report)) if report.files.is_empty() => export::State::Skipped,
                        Ok(Ok(report)) => {
                            if let Some(note) = report.notes.first() {
                                self.error = Some(note.clone());
                            }
                            // The project keeps a record of it, as the shot was when the
                            // render began: it may be another by now.
                            let what = match job.parts.get(running.part).map(|part| part.what) {
                                Some(export::What::Shot(shot)) => Some(iskra_model::Rendered::Shot(shot)),
                                Some(export::What::Film(board)) => Some(iskra_model::Rendered::Film(board)),
                                None => None,
                            };
                            let pick = job.parts.get(running.part).and_then(|part| part.pick.as_ref());
                            if let Some(record) =
                                what.zip(running.mark).and_then(|(what, mark)| iskra_export::record_of(what, &job.settings, mark, &report, pick))
                            {
                                self.session.note(|p| p.record_render(record.clone()));
                            }
                            let at = if job.settings.format.is_movie() { report.files[0].clone() } else { report.folder.clone() };
                            export::State::Done { files: report.files.len(), at }
                        }
                        // What is there already: asked about once, and the part waits again
                        // with the answer.
                        Ok(Err(iskra_export::ExportError::Exists(at))) => match dialogs::files_exist(&at) {
                            Some(answer) => {
                                job.if_exists = answer;
                                export::State::Waiting
                            }
                            None => {
                                self.export.rendering = false;
                                export::State::Stopped
                            }
                        },
                        Ok(Err(iskra_export::ExportError::Stopped)) => export::State::Stopped,
                        Ok(Err(problem)) => export::State::Failed(problem.to_string()),
                        Err(_) => export::State::Failed("the render ended without saying how".to_string()),
                    };
                    if let Some(part) = job.parts.get_mut(running.part) {
                        part.state = state;
                    }
                }
            }
        }
        if !self.export.rendering {
            return;
        }
        let Some((at, part)) = self.export.next_waiting() else {
            (self.export.only, self.export.rendering) = (None, false);
            return;
        };
        // The shots it needs are loaded for it, and let go when it is over.
        let (job_id, what, settings, dest, if_exists, pick) = {
            let job = &self.export.jobs[at];
            (job.id, job.parts[part].what, job.settings, job.dest.clone(), job.if_exists, job.parts[part].pick.clone())
        };
        let naming = self.export.jobs[at].parts[part].naming.clone();
        let needed: Vec<ShotId> = match what {
            export::What::Shot(shot) => vec![shot],
            export::What::Film(board) => {
                self.session.project().storyboard(board).map_or(Vec::new(), |board| board.clips().iter().map(|clip| clip.shot).collect())
            }
        };
        let unloaded: Vec<ShotId> = needed.iter().copied().filter(|shot| self.session.project().shot(*shot).is_some_and(|shot| !shot.loaded)).collect();
        if let Some(problem) = needed.iter().find_map(|shot| self.session.load_shot(*shot).err()) {
            self.export.jobs[at].parts[part].state = export::State::Failed(problem.to_string());
            return;
        }
        let project = self.session.project().clone();
        let rendered = match what {
            export::What::Shot(shot) => iskra_model::Rendered::Shot(shot),
            export::What::Film(board) => iskra_model::Rendered::Film(board),
        };
        // A pass's render is recorded under its name, beside the shot's own.
        let mark = iskra_export::mark_of(&project, rendered, &settings);
        let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
        let progress = std::sync::Arc::new((std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0)));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (send, result) = std::sync::mpsc::channel();
        let (told, asked, wake) = (progress.clone(), stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            use std::sync::atomic::Ordering;
            let on_frame = |done: usize, total: usize| {
                told.0.store(done, Ordering::Relaxed);
                told.1.store(total, Ordering::Relaxed);
                !asked.load(Ordering::Relaxed)
            };
            let rendered = match what {
                export::What::Film(board) => {
                    iskra_export::export_storyboard_named(&project, board, &settings, pick.as_ref(), &naming, &dest, if_exists, folder.as_deref(), &on_frame)
                }
                export::What::Shot(shot) if settings.format.is_movie() => {
                    iskra_export::export_movie_picked(&project, shot, &settings, pick.as_ref(), &naming, &dest, if_exists, folder.as_deref(), &on_frame)
                }
                export::What::Shot(shot) => {
                    iskra_export::export_sequence_picked(&project, shot, &settings, pick.as_ref(), &naming, &dest, if_exists, folder.as_deref(), &on_frame)
                }
            };
            let _ = send.send(rendered);
            wake.request_repaint();
        });
        self.export.jobs[at].parts[part].state = export::State::Rendering;
        self.export.running = Some(export::Running { job: job_id, part, progress, stop, result, loaded: unloaded, mark });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
