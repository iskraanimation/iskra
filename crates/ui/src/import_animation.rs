//! The Import Animation window (plan §4.12): what another character does, from a shot of this
//! project or of another file, put onto the rig in hand. It asks which shot, how the two stand
//! at rest, and shows which peg of the rig takes from which, to be matched by hand.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use iskra_model::{PegId, Project, Shot, ShotId};
use serde_json::{Value, json};

use crate::theme::{self, Theme};
use crate::{IskraApp, dialogs, form, library};

/// An animation about to be imported: what the window holds.
pub struct ImportAnimation {
    pub shot: ShotId,
    /// The rig's top peg, and those it could be: from the one that was selected up.
    pub peg: PegId,
    pub tops: Vec<PegId>,
    /// The file it comes from; without one, this project.
    pub path: Option<PathBuf>,
    /// The shots there, as `animation.list` has them.
    pub shots: Vec<Value>,
    pub animation: String,
    /// The peg the animation is under, and the shot that character stands at rest in.
    pub from: Option<String>,
    pub rest: Option<String>,
    /// The shot of this project the rig stands at rest in; without one, as the engine finds it.
    pub rig_rest: Option<String>,
    pub map: BTreeMap<String, String>,
    pub sizes: BTreeMap<String, f64>,
    pub at_playhead: bool,
    pub merge: bool,
    /// What importing would do, the project it was asked of, and the frame.
    pub would: Option<Value>,
    asked: Option<(Arc<Project>, u32)>,
    pub problem: Option<String>,
    /// Where the Import button was last drawn, and whether it could be pressed.
    #[cfg(test)]
    pub button: Option<(egui::Rect, bool)>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

impl ImportAnimation {
    fn of(&self, name: &str) -> Option<&Value> {
        self.shots.iter().find(|shot| shot["name"].as_str() == Some(name))
    }

    /// Take the animation of a shot, with the peg and the rest the list has for it.
    pub fn choose(&mut self, name: &str) {
        let Some(shot) = self.of(name) else { return };
        let (from, rest) = (text(&shot["top"]), text(&shot["rest"]));
        (self.animation, self.from, self.rest) = (name.to_string(), from, rest);
        self.would = None;
    }

    /// Take the shots of a file, or of this project: the first that isn't a rest, and not the
    /// one that is imported into.
    pub fn list(&mut self, path: Option<PathBuf>, shots: Vec<Value>, own: &str) {
        let here = path.is_none();
        let moving = shots.iter().filter(|shot| !here || shot["name"].as_str() != Some(own)).find(|shot| shot["rest"] != shot["name"]);
        let first = moving.or(shots.first()).and_then(|shot| text(&shot["name"])).unwrap_or_default();
        (self.path, self.shots) = (path, shots);
        self.choose(&first);
    }

    /// What `animation.import` takes, as the window has it.
    pub fn params(&self, frame: u32, preview: bool) -> Value {
        let mut params = json!({
            "animation": self.animation, "peg": self.peg.0, "map": self.map, "sizes": self.sizes,
            "merge": self.merge, "preview": preview, "keepMatches": !preview,
        });
        if let Some(path) = &self.path {
            params["path"] = json!(path);
        }
        if let Some(from) = &self.from {
            params["from"] = json!(from);
        }
        if let Some(rest) = &self.rest {
            params["rest"] = json!({ "shot": rest });
        }
        if let Some(rest) = &self.rig_rest {
            params["rigRest"] = json!({ "shot": rest });
        }
        if self.at_playhead {
            params["frame"] = json!(frame);
        }
        params
    }
}

/// The pegs of a rig, its top first, each under its parent: with how deep it is.
fn tree(shot: &Shot, top: PegId) -> Vec<(String, usize)> {
    let mut listed = Vec::new();
    let mut open = vec![(top, 0)];
    while let Some((id, deep)) = open.pop() {
        let Some(peg) = shot.peg(id).filter(|_| listed.len() < shot.pegs.len()) else { continue };
        listed.push((peg.name.clone(), deep));
        open.extend(shot.pegs.iter().rev().filter(|peg| peg.parent == Some(id)).map(|peg| (peg.id, deep + 1)));
    }
    listed
}

/// A list to choose one name of, or none where `none` says what that is.
fn choose(ui: &mut egui::Ui, id: &str, chosen: &mut Option<String>, none: Option<&str>, names: &[String], hint: &str) -> bool {
    let before = chosen.clone();
    let shown = chosen.as_deref().or(none).unwrap_or("Choose…");
    let list = egui::ComboBox::from_id_salt(id).width(form::FIELD_WIDTH).selected_text(shown).show_ui(ui, |ui| {
        if let Some(none) = none {
            ui.selectable_value(chosen, None, none);
        }
        for name in names {
            ui.selectable_value(chosen, Some(name.clone()), name);
        }
    });
    list.response.on_hover_text(hint);
    *chosen != before
}

impl IskraApp {
    /// The peg a rig is imported onto from: the selected one, or the selected layer's.
    fn rig_in_hand(&self) -> Option<PegId> {
        let shot = self.shot()?;
        self.peg.or_else(|| shot.layer(self.layer?)?.parent).filter(|peg| shot.peg(*peg).is_some())
    }

    pub(crate) fn on_a_rig(&self) -> bool {
        self.rig_in_hand().is_some()
    }

    /// Ask for an animation to import: from the file of the last time, or this project, until another is chosen.
    pub(crate) fn ask_import_animation(&mut self) {
        let Some(peg) = self.rig_in_hand() else { return };
        self.import_animation_onto(peg);
    }

    pub(crate) fn import_animation_onto(&mut self, peg: PegId) {
        let file = self.animation_file.clone().filter(|path| path.is_file());
        self.open_import_animation(peg, file);
    }

    /// Open the window for the rig `peg` is in, with the shots of the file at `path`, or of this project.
    pub(crate) fn open_import_animation(&mut self, peg: PegId, path: Option<PathBuf>) {
        let Some(shot) = self.shot() else { return };
        // The whole rig, unless another of those above the peg is chosen.
        let tops: Vec<PegId> = shot.ancestors(Some(peg)).map(|peg| peg.id).collect();
        let Some(&top) = tops.last() else { return };
        let mut importing = ImportAnimation {
            shot: shot.id,
            peg: top,
            tops,
            path: None,
            shots: Vec::new(),
            animation: String::new(),
            from: None,
            rest: None,
            rig_rest: None,
            map: BTreeMap::new(),
            sizes: BTreeMap::new(),
            at_playhead: false,
            merge: false,
            would: None,
            asked: None,
            problem: None,
            #[cfg(test)]
            button: None,
        };
        self.rig_of_import(&mut importing);
        match self.list_animations(&mut importing, path) {
            Ok(()) => (self.importing_animation, self.error) = (Some(importing), None),
            // The file of the last time can't be read now: not asked for again.
            Err(why) => (self.animation_file, self.error) = (None, Some(why)),
        }
    }

    /// What goes with the rig's top: its rest, and the matches by hand it has kept.
    fn rig_of_import(&self, importing: &mut ImportAnimation) {
        let project = self.session.project();
        importing.map = project.taken_from(importing.shot, importing.peg);
        importing.sizes.clear();
        let name = project.shot(importing.shot).and_then(|shot| shot.peg(importing.peg)).map(|peg| peg.name.clone()).unwrap_or_default();
        // Its own shot is not said to be its rest, but found to be while nothing moves in it.
        let rest = project.rest_of(importing.shot, &name).filter(|rest| rest.id != importing.shot);
        importing.rig_rest = rest.map(|rest| rest.name.clone());
        importing.would = None;
    }

    fn list_animations(&mut self, importing: &mut ImportAnimation, path: Option<PathBuf>) -> Result<(), String> {
        let params = path.as_ref().map_or(json!({}), |path| json!({ "path": path }));
        let listed = self.session.execute("animation.list", params).map_err(|why| why.to_string())?;
        let own = self.session.project().shot(importing.shot).map(|shot| shot.name.clone()).unwrap_or_default();
        if path.is_some() {
            self.animation_file.clone_from(&path);
        }
        importing.list(path, listed["shots"].as_array().cloned().unwrap_or_default(), &own);
        Ok(())
    }

    /// The window that asks which animation, and shows what importing it would do.
    pub(crate) fn import_animation_window(&mut self, ctx: &egui::Context) {
        let Some(mut importing) = self.importing_animation.take() else { return };
        let project = self.session.project().clone();
        // Its rig is gone, as after an undo, or another project was opened.
        let Some(shot) = project.shot(importing.shot).filter(|shot| shot.peg(importing.peg).is_some()) else { return };
        let frame = self.tools.frame;
        let stale = importing.asked.as_ref().is_none_or(|(of, at)| !Arc::ptr_eq(of, &project) || (importing.at_playhead && *at != frame));
        if importing.would.is_none() || stale {
            match self.session.execute("animation.import", importing.params(frame, true)) {
                Ok(would) => (importing.would, importing.problem) = (Some(would), None),
                Err(why) => (importing.would, importing.problem) = (Some(Value::Null), Some(why.to_string())),
            }
            importing.asked = Some((project.clone(), frame));
        }
        let would = importing.would.clone().unwrap_or(Value::Null);
        let matches = would["matches"].as_array().cloned().unwrap_or_default();
        let peg_name = |peg: PegId| shot.peg(peg).map(|peg| peg.name.clone()).unwrap_or_default();
        let top_name = peg_name(importing.peg);
        let names = |key: &str| -> Vec<String> {
            let listed = importing.of(&importing.animation).and_then(|shot| shot[key].as_array().cloned());
            listed.into_iter().flatten().filter_map(|name| text(&name)).collect()
        };
        let (source_tops, source_pegs) = (names("tops"), names("pegs"));
        let source_shots: Vec<String> = importing.shots.iter().filter_map(|shot| text(&shot["name"])).collect();
        let own_rests: Vec<String> =
            project.shots.iter().filter(|other| other.pegs.iter().any(|peg| peg.name == top_name)).map(|other| other.name.clone()).collect();
        let rests_here = project.rest_of(shot.id, &top_name).is_some_and(|rest| rest.id == shot.id);
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let (mut changed, mut choosing, mut source, mut new_top) = (false, false, None, None);
        let window = egui::Window::new("Import Animation").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
            form::row(ui, "From", |ui| {
                let name = importing.path.as_deref().map_or("This project".to_string(), library::name_of);
                let hover = importing.path.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
                ui.label(name).on_hover_text(hover);
                if ui.button("Choose File…").clicked() {
                    choosing = true;
                }
                if importing.path.is_some() && ui.button("This Project").on_hover_text("From another shot of this project").clicked() {
                    source = Some(None);
                }
            });
            form::row(ui, "Animation", |ui| {
                let mut animation = Some(importing.animation.clone());
                if choose(ui, "import animation", &mut animation, None, &source_shots, "The shot the animation is in") {
                    importing.choose(&animation.unwrap_or_default());
                }
                if let Some(frames) = importing.of(&importing.animation).and_then(|shot| shot["frames"].as_u64()) {
                    ui.weak(format!("{frames} frames"));
                }
            });
            form::row(ui, "Character", |ui| {
                changed |= choose(ui, "import from", &mut importing.from, Some("All in the shot"), &source_tops, "The peg there that carries the character")
            });
            form::row(ui, "At rest in", |ui| {
                changed |= choose(
                    ui,
                    "import rest",
                    &mut importing.rest,
                    None,
                    &source_shots,
                    "The shot that character stands at rest in, on its first frame: what it does is how far it goes from there",
                )
            });
            ui.separator();
            form::row(ui, "Onto", |ui| {
                egui::ComboBox::from_id_salt("import onto").width(form::FIELD_WIDTH).selected_text(&top_name).show_ui(ui, |ui| {
                    for &top in importing.tops.iter().rev() {
                        if ui.selectable_label(top == importing.peg, peg_name(top)).clicked() && top != importing.peg {
                            new_top = Some(top);
                        }
                    }
                });
                ui.weak(format!("in {}", shot.name));
            });
            form::row(ui, "At rest in", |ui| {
                changed |= choose(
                    ui,
                    "import rig rest",
                    &mut importing.rig_rest,
                    Some("Its rig, or this shot"),
                    &own_rests,
                    "The shot this rig stands at rest in, on its first frame: the animation is put over it",
                )
            });
            if rests_here {
                ui.colored_label(amber, "This is the shot the rig rests in. Import into a duplicate of it to keep it so.");
            }
            form::row(ui, "", |ui| {
                let hint = "Where the animation's first frame goes: the frame that is showing. Off, the shot's first";
                changed |= ui.checkbox(&mut importing.at_playhead, "At the playhead").on_hover_text(hint).changed();
                let hint = "Keep the keyframes the rig has, and put the animation's over them. Off, what is matched has the animation's alone";
                changed |= ui.checkbox(&mut importing.merge, "Merge").on_hover_text(hint).changed();
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                egui::Grid::new("import matches").num_columns(4).striped(true).show(ui, |ui| {
                    ui.weak("Rig");
                    ui.weak("Takes from");
                    ui.weak("Size");
                    ui.end_row();
                    for (name, deep) in tree(shot, importing.peg) {
                        let found = matches.iter().find(|found| found["kind"] == "peg" && found["rig"].as_str() == Some(name.as_str()));
                        let from = found.and_then(|found| found["item"].as_str());
                        ui.label(format!("{}{name}", "  ".repeat(deep)));
                        // By hand: one of the animation's pegs, or none of them.
                        let by_hand = importing.map.get(&name).filter(|from| from.is_empty() || source_pegs.contains(from)).cloned();
                        let left = "Left as it is";
                        let shown = match &by_hand {
                            Some(from) if from.is_empty() => left,
                            Some(from) => from,
                            None => from.unwrap_or("–"),
                        };
                        let mut to = by_hand.clone();
                        egui::ComboBox::from_id_salt(("import map", &name)).width(form::FIELD_WIDTH).selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(&mut to, None, "By its name");
                            ui.selectable_value(&mut to, Some(String::new()), left);
                            for peg in &source_pegs {
                                ui.selectable_value(&mut to, Some(peg.clone()), peg);
                            }
                        });
                        if to != by_hand {
                            changed = true;
                            match to {
                                Some(to) => importing.map.insert(name.clone(), to),
                                None => importing.map.remove(&name),
                            };
                        }
                        match found.and_then(|found| found["size"].as_f64()) {
                            Some(size) => {
                                let mut shown = importing.sizes.get(&name).copied().unwrap_or(size);
                                let field = egui::DragValue::new(&mut shown).speed(0.01).range(0.0..=20.0).max_decimals(2);
                                let hint =
                                    "How much larger the peg's moves are than those it takes. Measured, unless it is set; right-click to measure it again";
                                let field = ui.add(field).on_hover_text(hint);
                                if field.changed() {
                                    importing.sizes.insert(name.clone(), shown);
                                }
                                if field.secondary_clicked() {
                                    changed |= importing.sizes.remove(&name).is_some();
                                }
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        let how = found.and_then(|found| text(if found["note"].is_null() { &found["found"] } else { &found["note"] }));
                        let still = found.is_some_and(|found| found["moves"] == json!(false));
                        ui.weak(if still { "does not move".to_string() } else { how.unwrap_or_default() });
                        ui.end_row();
                    }
                });
            });
            // What of the animation goes nowhere: first what would be seen to be missing.
            let lost: Vec<&Value> = matches.iter().filter(|found| found["applies"] == json!(false)).collect();
            let listed = |moving: bool| {
                let names = lost.iter().filter(|found| found["moves"] == json!(moving)).filter_map(|found| {
                    let name = found["item"].as_str()?;
                    Some(found["note"].as_str().map_or(name.to_string(), |note| format!("{name} ({note})")))
                });
                names.collect::<Vec<_>>().join(", ")
            };
            let (moving, still) = (listed(true), listed(false));
            if !moving.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(format!("Moves, and nothing takes it: {moving}")).color(amber)).wrap());
            }
            if !still.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(format!("Does not move, and nothing takes it: {still}")).weak()).wrap());
            }
            if let Some(problem) = &importing.problem {
                ui.add(egui::Label::new(egui::RichText::new(problem).color(ui.visuals().error_fg_color)).wrap());
            }
            ui.horizontal(|ui| {
                let can = would["applied"].as_u64().unwrap_or(0) > 0;
                let button = ui.add_enabled(can, egui::Button::new("Import"));
                #[cfg(test)]
                {
                    importing.button = Some((button.rect, can));
                }
                if button.clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        if changed {
            importing.would = None;
        }
        if let Some(top) = new_top {
            importing.peg = top;
            self.rig_of_import(&mut importing);
        }
        if choosing {
            source = dialogs::animation_source().map(Some);
        }
        if let Some(path) = source
            && let Err(why) = self.list_animations(&mut importing, path)
        {
            // What was chosen before stays.
            importing.problem = Some(why);
        }
        match done {
            None => self.importing_animation = Some(importing),
            Some(false) => {}
            Some(true) => {
                // If it is turned down, the window stays and says why.
                if self.run_for("animation.import", importing.params(frame, false)).is_none() {
                    importing.problem.clone_from(&self.error);
                    self.importing_animation = Some(importing);
                }
            }
        }
    }
}
