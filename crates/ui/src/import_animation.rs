//! The Import Animation window (plan §4.12): what another character does, from a shot of this
//! project or of another file, put onto the rig in hand. It asks which shot, how the two stand
//! at rest, and shows which peg of the rig takes from which, to be matched by hand.
//!
//! With a shot to duplicate, several are imported at once (the user's of 2026-12-18): each
//! animation picked goes into a copy of that shot named as the animation is, or, where a shot
//! of that name is already, into it again. All of it is one undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use iskra_model::{PegId, Project, Shot, ShotId};
use serde_json::{Value, json};

use crate::theme::{self, Theme};
use crate::{IskraApp, dialogs, form, library};

/// An animation about to be imported: what the window holds.
pub struct ImportAnimation {
    /// The shot imported into; with `duplicate`, the shot each animation's copy is made of.
    pub shot: ShotId,
    /// The rig's top peg, and those it could be, as they are listed: from the top down.
    pub peg: PegId,
    pub tops: Vec<PegId>,
    /// The shot, top and list the window was opened with, for when no shot is duplicated.
    home: (ShotId, PegId, Vec<PegId>),
    pub duplicate: bool,
    /// The animations picked to import, by name, when a shot is duplicated, and the one last
    /// clicked, where a range picked with Shift starts.
    pub ticked: BTreeSet<String>,
    anchor: Option<String>,
    /// The file it comes from; without one, this project.
    pub path: Option<PathBuf>,
    /// The shots there, as `animation.list` has them.
    pub shots: Vec<Value>,
    /// The animation seen in the window: the one imported, or of those ticked, the last.
    pub animation: String,
    /// The peg the animation is under, and the shot that character stands at rest in: as the
    /// list guesses them for each animation, unless they were chosen by hand.
    pub from: Option<String>,
    pub rest: Option<String>,
    from_by_hand: bool,
    rest_by_hand: bool,
    /// The shot of this project the rig stands at rest in; without one, as the engine finds it,
    /// or the shot duplicated.
    pub rig_rest: Option<String>,
    pub map: BTreeMap<String, String>,
    pub sizes: BTreeMap<String, f64>,
    pub at_playhead: bool,
    pub merge: bool,
    /// Whether each copy is given its animation's scene and sequence. Of copies alone: a shot
    /// that is imported into as it is has its own place in the film.
    pub scenes: bool,
    /// What importing would do, the project it was asked of, and the frame.
    pub would: Option<Value>,
    asked: Option<(Arc<Project>, u32)>,
    pub problem: Option<String>,
    /// The animations of the last Import that could not be imported, and why: kept until the
    /// next, as the preview's problem is not.
    pub failed: Option<String>,
    /// Where the Import button was last drawn, and whether it could be pressed.
    #[cfg(test)]
    pub button: Option<(egui::Rect, bool)>,
}

/// How wide the column of the window's names is: as *Import animations*.
const NAME_WIDTH: f32 = 132.0;

/// A row of the window: its name in the column, and what is set after it.
fn row<R>(ui: &mut egui::Ui, title: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    form::row_in(ui, NAME_WIDTH, title, add)
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

impl ImportAnimation {
    fn of(&self, name: &str) -> Option<&Value> {
        self.shots.iter().find(|shot| shot["name"].as_str() == Some(name))
    }

    /// The peg and the rest an animation is imported with: those chosen by hand, else those
    /// the list has for it.
    fn guesses(&self, name: &str) -> (Option<String>, Option<String>) {
        let shot = self.of(name);
        let from = if self.from_by_hand { self.from.clone() } else { shot.and_then(|shot| text(&shot["top"])) };
        let rest = if self.rest_by_hand { self.rest.clone() } else { shot.and_then(|shot| text(&shot["rest"])) };
        (from, rest)
    }

    /// Show the animation of a shot, with the peg and the rest it is imported with.
    pub fn choose(&mut self, name: &str) {
        if self.of(name).is_none() {
            return;
        }
        (self.from, self.rest) = self.guesses(name);
        self.animation = name.to_string();
        self.would = None;
    }

    /// Take the shots of a file, or of this project: the first that isn't a rest, and not the
    /// one that is imported into. None is ticked. They are listed alphabetically, capitals or not.
    pub fn list(&mut self, path: Option<PathBuf>, mut shots: Vec<Value>, own: &str) {
        shots.sort_by_cached_key(|shot| text(&shot["name"]).map(|name| (name.to_lowercase(), name)));
        let here = path.is_none();
        let moving = shots.iter().filter(|shot| !here || shot["name"].as_str() != Some(own)).find(|shot| shot["rest"] != shot["name"]);
        let first = moving.or(shots.first()).and_then(|shot| text(&shot["name"])).unwrap_or_default();
        (self.path, self.shots) = (path, shots);
        (self.from_by_hand, self.rest_by_hand) = (false, false);
        (self.ticked, self.anchor) = (BTreeSet::new(), None);
        self.choose(&first);
    }

    /// The animations to import, in the list's order: those ticked, or without a shot to
    /// duplicate, the one seen.
    pub fn chosen(&self) -> Vec<String> {
        let names = self.shots.iter().filter_map(|shot| text(&shot["name"]));
        if self.duplicate { names.filter(|name| self.ticked.contains(name)).collect() } else { names.filter(|name| *name == self.animation).collect() }
    }

    /// What `animation.import` takes, as the window has it, for the animation `name` put onto
    /// `peg`. `duplicated` is the shot copied, the rig's rest unless another is chosen.
    pub fn params(&self, name: &str, peg: PegId, duplicated: Option<&str>, frame: u32, preview: bool) -> Value {
        let mut params = json!({
            "animation": name, "peg": peg.0, "map": self.map, "sizes": self.sizes,
            "merge": self.merge, "scenes": self.duplicate && self.scenes, "preview": preview, "keepMatches": !preview,
        });
        if let Some(path) = &self.path {
            params["path"] = json!(path);
        }
        let (from, rest) = self.guesses(name);
        if let Some(from) = from {
            params["from"] = json!(from);
        }
        if let Some(rest) = rest {
            params["rest"] = json!({ "shot": rest });
        }
        if let Some(rest) = self.rig_rest.as_deref().or(duplicated) {
            params["rigRest"] = json!({ "shot": rest });
        }
        if self.at_playhead {
            params["frame"] = json!(frame);
        }
        params
    }
}

/// Pick `clicked` among `names` as a file list does: alone; with `toggle` (Command) added or
/// taken away; with `range` (Shift) the names from the last clicked to it, beside those picked
/// already where Command is held too.
pub(crate) fn pick(picked: &mut BTreeSet<String>, anchor: &mut Option<String>, names: &[&str], clicked: &str, toggle: bool, range: bool) {
    let at = |name: &str| names.iter().position(|other| *other == name);
    let from = anchor.as_deref().and_then(at);
    match (range, from, at(clicked)) {
        (true, Some(from), Some(to)) => {
            if !toggle {
                picked.clear();
            }
            picked.extend(names[from.min(to)..=from.max(to)].iter().map(|name| name.to_string()));
            return;
        }
        _ if toggle => {
            if !picked.remove(clicked) {
                picked.insert(clicked.to_string());
            }
        }
        _ => *picked = BTreeSet::from([clicked.to_string()]),
    }
    *anchor = Some(clicked.to_string());
}

/// Every peg of a shot but the camera's, each under its parent, those with none first.
fn pegs_in_order(shot: &Shot) -> Vec<PegId> {
    let mut listed = Vec::new();
    let tops = shot.pegs.iter().rev().filter(|peg| peg.parent.is_none() && Some(peg.id) != shot.camera.parent);
    let mut open: Vec<PegId> = tops.map(|peg| peg.id).collect();
    while let Some(id) = open.pop() {
        if listed.len() >= shot.pegs.len() {
            break;
        }
        listed.push(id);
        open.extend(shot.pegs.iter().rev().filter(|peg| peg.parent == Some(id)).map(|peg| peg.id));
    }
    listed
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

    /// Open the window for the rig `peg` is in, with the shots of the file at `path`, or of this
    /// project; duplicating the shot that was duplicated the last time, where it is still there.
    pub(crate) fn open_import_animation(&mut self, peg: PegId, path: Option<PathBuf>) {
        let Some(shot) = self.shot() else { return };
        // The whole rig, unless another of those above the peg is chosen.
        let mut tops: Vec<PegId> = shot.ancestors(Some(peg)).map(|peg| peg.id).collect();
        tops.reverse();
        let Some(&top) = tops.first() else { return };
        let mut importing = ImportAnimation {
            shot: shot.id,
            peg: top,
            tops: tops.clone(),
            home: (shot.id, top, tops),
            duplicate: false,
            ticked: BTreeSet::new(),
            anchor: None,
            path: None,
            shots: Vec::new(),
            animation: String::new(),
            from: None,
            rest: None,
            from_by_hand: false,
            rest_by_hand: false,
            rig_rest: None,
            map: BTreeMap::new(),
            sizes: BTreeMap::new(),
            at_playhead: false,
            merge: false,
            scenes: true,
            would: None,
            asked: None,
            problem: None,
            failed: None,
            #[cfg(test)]
            button: None,
        };
        let project = self.session.project().clone();
        let again = self.import_duplicate.as_deref().and_then(|name| {
            let mut named = project.shots.iter().filter(|other| other.name == name);
            named.next().filter(|_| named.next().is_none()).map(|other| other.id)
        });
        self.duplicate_for_import(&mut importing, again);
        match self.list_animations(&mut importing, path) {
            Ok(()) => (self.importing_animation, self.error) = (Some(importing), None),
            // The file of the last time can't be read now: not asked for again.
            Err(why) => (self.animation_file, self.error) = (None, Some(why)),
        }
    }

    /// Import into copies of the shot `duplicate`, onto the peg there named as the rig's top
    /// is, or else its character's; or without one, into the shot the window was opened in.
    pub(crate) fn duplicate_for_import(&mut self, importing: &mut ImportAnimation, duplicate: Option<ShotId>) {
        let project = self.session.project().clone();
        let home_top = project.shot(importing.home.0).and_then(|shot| shot.peg(importing.home.1)).map(|peg| peg.name.clone());
        let copied = duplicate.and_then(|id| project.shot(id));
        match copied {
            Some(shot) => {
                let tops = pegs_in_order(shot);
                let same = shot.pegs.iter().find(|peg| Some(&peg.name) == home_top.as_ref()).map(|peg| peg.id);
                let Some(peg) = same.or_else(|| shot.character_top().map(|peg| peg.id)).or_else(|| tops.first().copied()) else {
                    importing.problem = Some(format!("`{}` has no peg to import onto", shot.name));
                    return;
                };
                (importing.shot, importing.peg, importing.tops, importing.duplicate) = (shot.id, peg, tops, true);
                if importing.ticked.is_empty() && !importing.animation.is_empty() {
                    importing.ticked.insert(importing.animation.clone());
                }
            }
            None => {
                (importing.shot, importing.peg, importing.tops) = importing.home.clone();
                importing.duplicate = false;
            }
        }
        self.import_duplicate = copied.map(|shot| shot.name.clone());
        self.rig_of_import(importing);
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
        let own = self.session.project().shot(importing.home.0).map(|shot| shot.name.clone()).unwrap_or_default();
        if path.is_some() {
            self.animation_file.clone_from(&path);
        }
        importing.list(path, listed["shots"].as_array().cloned().unwrap_or_default(), &own);
        Ok(())
    }

    /// Import each animation chosen into a copy of the shot duplicated, or into the shot of its
    /// name: all as one step. What can't be imported is taken back alone, and said, by name.
    fn import_each(&mut self, importing: &ImportAnimation, frame: u32) -> Vec<(String, String)> {
        let project = self.session.project().clone();
        let Some(copied) = project.shot(importing.shot) else { return Vec::new() };
        let onto = copied.peg(importing.peg).map(|peg| peg.name.clone()).unwrap_or_default();
        let all = self.session.mark();
        let mut failed = Vec::new();
        for name in importing.chosen() {
            let one = self.session.mark();
            match self.import_one(importing, copied, &onto, &name, frame) {
                Ok(()) => self.log.say(format!("animation.import: {name}")),
                Err(why) => {
                    self.session.fold(one, "", false);
                    self.log.say(format!("animation.import: {name}: {why}"));
                    failed.push((name, why));
                }
            }
        }
        self.session.fold(all, "Import Animations", true);
        failed
    }

    fn import_one(&mut self, importing: &ImportAnimation, copied: &Shot, onto: &str, name: &str, frame: u32) -> Result<(), String> {
        let project = self.session.project().clone();
        let named: Vec<&Arc<Shot>> = project.shots.iter().filter(|shot| shot.name == name).collect();
        let into = match named[..] {
            [] => {
                let made = self.session.execute("shot.duplicate", json!({ "shot": copied.id.0, "name": name })).map_err(|why| why.to_string())?;
                ShotId(made["id"].as_u64().unwrap_or_default())
            }
            [shot] if shot.id == copied.id => return Err("it is the shot duplicated".to_string()),
            [shot] => shot.id,
            _ => return Err(format!("several shots are named `{name}`")),
        };
        let project = self.session.project().clone();
        let peg = project.shot(into).and_then(|shot| shot.pegs.iter().find(|peg| peg.name == onto)).map(|peg| peg.id);
        let peg = peg.ok_or_else(|| format!("`{name}` has no peg `{onto}`"))?;
        let params = importing.params(name, peg, Some(&copied.name), frame, false);
        self.keep_locked();
        self.session.execute("animation.import", params).map(|_| ()).map_err(|why| why.to_string())
    }

    /// The window that asks which animation, and shows what importing it would do.
    pub(crate) fn import_animation_window(&mut self, ctx: &egui::Context) {
        let Some(mut importing) = self.importing_animation.take() else { return };
        let project = self.session.project().clone();
        // Its rig is gone, as after an undo, or another project was opened.
        let Some(shot) = project.shot(importing.shot).filter(|shot| shot.peg(importing.peg).is_some()) else { return };
        let frame = self.tools.frame;
        let duplicated = importing.duplicate.then_some(shot.name.as_str());
        let stale = importing.asked.as_ref().is_none_or(|(of, at)| !Arc::ptr_eq(of, &project) || (importing.at_playhead && *at != frame));
        if importing.would.is_none() || stale {
            let params = importing.params(&importing.animation, importing.peg, duplicated, frame, true);
            self.keep_locked();
            match self.session.execute("animation.import", params) {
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
        let rests_here = !importing.duplicate && project.rest_of(shot.id, &top_name).is_some_and(|rest| rest.id == shot.id);
        let home = project.shot(importing.home.0).map(|home| home.name.clone()).unwrap_or_default();
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let (mut changed, mut choosing, mut source, mut new_top, mut duplicate) = (false, false, None, None, None);
        let window = egui::Window::new("Import Animation")
            .collapsible(false)
            .resizable(true)
            .default_size([560.0, 620.0])
            .min_size([440.0, 360.0])
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
            // The buttons and what would go wrong stay at the foot, however the window is sized.
            egui::Panel::bottom("import animation foot").frame(egui::Frame::NONE).show(ui, |ui| {
                ui.add_space(4.0);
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
                for problem in [&importing.failed, &importing.problem].into_iter().flatten() {
                    ui.add(egui::Label::new(egui::RichText::new(problem).color(ui.visuals().error_fg_color)).wrap());
                }
                ui.horizontal(|ui| {
                    let count = importing.chosen().len();
                    let can = count > 0 && would["applied"].as_u64().unwrap_or(0) > 0;
                    let label = if count > 1 { format!("Import {count}") } else { "Import".to_string() };
                    let button = ui.add_enabled(can, egui::Button::new(label));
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
                ui.add_space(2.0);
            });

            row(ui, "From", |ui| {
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
            row(ui, "Character", |ui| {
                if choose(ui, "import from", &mut importing.from, Some("All in the shot"), &source_tops, "The peg there that carries the character") {
                    (importing.from_by_hand, changed) = (true, true);
                }
            });
            ui.separator();
            row(ui, "Duplicate shot", |ui| {
                let none = format!("None: into {home}");
                let shown = if importing.duplicate { shot.name.as_str() } else { none.as_str() };
                let hint =
                    "Each animation ticked goes into a copy of this shot, named as the animation is; where a shot of that name is already, into it again";
                let list = egui::ComboBox::from_id_salt("import duplicate").width(form::FIELD_WIDTH).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(!importing.duplicate, &none).clicked() && importing.duplicate {
                        duplicate = Some(None);
                    }
                    for other in &project.shots {
                        let picked = importing.duplicate && other.id == shot.id;
                        if ui.selectable_label(picked, &other.name).clicked() && !picked {
                            duplicate = Some(Some(other.id));
                        }
                    }
                });
                list.response.on_hover_text(hint);
            });
            row(ui, "Onto", |ui| {
                egui::ComboBox::from_id_salt("import onto").width(form::FIELD_WIDTH).selected_text(&top_name).show_ui(ui, |ui| {
                    for &top in &importing.tops {
                        let deep = shot.ancestors(Some(top)).count().saturating_sub(1);
                        if ui.selectable_label(top == importing.peg, format!("{}{}", "  ".repeat(deep), peg_name(top))).clicked() && top != importing.peg {
                            new_top = Some(top);
                        }
                    }
                });
                if !importing.duplicate {
                    ui.weak(format!("in {}", shot.name));
                }
            });
            if rests_here {
                ui.colored_label(amber, "This is the shot the rig rests in. Import into a duplicate of it to keep it so.");
            }
            ui.separator();

            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let title = if importing.duplicate { "Import animations" } else { "Import animation" };
                row(ui, title, |ui| {
                    ui.vertical(|ui| {
                        if importing.duplicate {
                            ui.horizontal(|ui| {
                                if ui.small_button("All").clicked() {
                                    importing.ticked = source_shots.iter().filter(|name| **name != shot.name).cloned().collect();
                                }
                                if ui.small_button("None").clicked() {
                                    importing.ticked.clear();
                                }
                                ui.weak(format!("{} picked", importing.ticked.len()));
                                let hint =
                                    "Give each shot the scene and the sequence its animation is in. One that is in none leaves them as the shot has them";
                                ui.checkbox(&mut importing.scenes, "Scene and sequence").on_hover_text(hint);
                            });
                        }
                        // Rows picked as in a file list: a click picks one, with Command it is
                        // added or taken away, with Shift those from the last clicked to it.
                        let mut seen = None;
                        let (theme, mods) = (Theme::of(ui.ctx()), ui.input(|i| i.modifiers));
                        let width = ui.available_width();
                        let height = ui.spacing().interact_size.y + 4.0;
                        for (row, name) in source_shots.iter().enumerate() {
                            let itself = importing.duplicate && *name == shot.name;
                            let picked = if importing.duplicate { importing.ticked.contains(name) } else { *name == importing.animation };
                            let sense = if itself { egui::Sense::hover() } else { egui::Sense::click() };
                            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
                            let fill = if picked {
                                theme.selection
                            } else if response.hovered() && !itself {
                                ui.visuals().widgets.hovered.weak_bg_fill
                            } else if row % 2 == 1 {
                                ui.visuals().faint_bg_color
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, 2.0, fill);
                            let colour = if itself { ui.visuals().weak_text_color() } else { ui.visuals().strong_text_color() };
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            let left = rect.left_center() + egui::vec2(6.0, 0.0);
                            ui.painter().text(left, egui::Align2::LEFT_CENTER, name, font.clone(), colour);
                            let frames = importing.of(name).and_then(|shot| shot["frames"].as_u64()).map(|frames| format!("{frames} frames"));
                            let there = project.shots.iter().any(|other| other.name == *name);
                            let note = match () {
                                _ if !importing.duplicate => None,
                                _ if itself => Some("the shot duplicated"),
                                _ if there => Some("into its shot again"),
                                _ => None,
                            };
                            // The scene and the sequence that would come along.
                            let group =
                                |key: &str| importing.of(name)?[key].as_str().filter(|name| importing.duplicate && importing.scenes && !name.is_empty());
                            let said = [group("sequence"), group("scene"), frames.as_deref(), note].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                            let right = rect.right_center() - egui::vec2(6.0, 0.0);
                            ui.painter().text(right, egui::Align2::RIGHT_CENTER, said, font, ui.visuals().weak_text_color());
                            if response.clicked() {
                                if importing.duplicate {
                                    let names: Vec<&str> = source_shots.iter().map(String::as_str).filter(|other| *other != shot.name).collect();
                                    pick(&mut importing.ticked, &mut importing.anchor, &names, name, mods.command, mods.shift);
                                    if importing.ticked.contains(name) {
                                        seen = Some(name.clone());
                                    }
                                } else {
                                    seen = Some(name.clone());
                                }
                            }
                        }
                        if let Some(name) = seen {
                            importing.choose(&name);
                        } else if importing.duplicate && !importing.ticked.is_empty() && !importing.ticked.contains(&importing.animation) {
                            // The one seen was unticked: another ticked is seen.
                            let first = importing.chosen().into_iter().next().unwrap_or_default();
                            importing.choose(&first);
                        }
                    });
                });
                ui.add_space(6.0);
                let header = format!("Matching, as for {}", importing.animation);
                egui::CollapsingHeader::new(header).id_salt("import matching").default_open(!importing.duplicate).show(ui, |ui| {
                    row(ui, "Its rest", |ui| {
                        let hint = "The shot that character stands at rest in, on its first frame: what it does is how far it goes from there";
                        if choose(ui, "import rest", &mut importing.rest, None, &source_shots, hint) {
                            (importing.rest_by_hand, changed) = (true, true);
                        }
                    });
                    row(ui, "Rig's rest", |ui| {
                        let none = if importing.duplicate { "The shot duplicated" } else { "Its rig, or this shot" };
                        let hint = "The shot this rig stands at rest in, on its first frame: the animation is put over it";
                        changed |= choose(ui, "import rig rest", &mut importing.rig_rest, Some(none), &own_rests, hint)
                    });
                    row(ui, "", |ui| {
                        let hint = "Where the animation's first frame goes: the frame that is showing. Off, the shot's first";
                        changed |= ui.checkbox(&mut importing.at_playhead, "At the playhead").on_hover_text(hint).changed();
                        let hint = "Keep the keyframes the rig has, and put the animation's over them. Off, what is matched has the animation's alone";
                        changed |= ui.checkbox(&mut importing.merge, "Merge").on_hover_text(hint).changed();
                    });
                    ui.add_space(4.0);
                    matching(ui, &mut importing, shot, &matches, &source_pegs, &mut changed);
                });
            });
        });
        if changed {
            importing.would = None;
        }
        if let Some(top) = new_top {
            importing.peg = top;
            self.rig_of_import(&mut importing);
        }
        if let Some(duplicate) = duplicate {
            self.duplicate_for_import(&mut importing, duplicate);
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
            // Into the shot in hand, as before: if it is turned down, the window stays and says why.
            Some(true) if !importing.duplicate => {
                let params = importing.params(&importing.animation, importing.peg, None, frame, false);
                if self.run_for("animation.import", params).is_none() {
                    importing.problem.clone_from(&self.error);
                    self.importing_animation = Some(importing);
                }
            }
            // Into copies: the window stays with those that could not be imported, saying why.
            Some(true) => {
                let failed = self.import_each(&importing, frame);
                if !failed.is_empty() {
                    let said: Vec<String> = failed.iter().map(|(name, why)| format!("{name}: {why}")).collect();
                    importing.failed = Some(format!("Not imported: {}", said.join("; ")));
                    importing.ticked = failed.into_iter().map(|(name, _)| name).collect();
                    importing.would = None;
                    self.importing_animation = Some(importing);
                }
            }
        }
    }
}

/// The rig's pegs, each with what it takes from and its size, to be set by hand.
fn matching(ui: &mut egui::Ui, importing: &mut ImportAnimation, shot: &Shot, matches: &[Value], source_pegs: &[String], changed: &mut bool) {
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
                for peg in source_pegs {
                    ui.selectable_value(&mut to, Some(peg.clone()), peg);
                }
            });
            if to != by_hand {
                *changed = true;
                match to {
                    Some(to) => importing.map.insert(name.clone(), to),
                    None => importing.map.remove(&name),
                };
            }
            match found.and_then(|found| found["size"].as_f64()) {
                Some(size) => {
                    let mut shown = importing.sizes.get(&name).copied().unwrap_or(size);
                    let field = egui::DragValue::new(&mut shown).speed(0.01).range(0.0..=20.0).max_decimals(2);
                    let hint = "How much larger the peg's moves are than those it takes. Measured, unless it is set; right-click to measure it again";
                    let field = ui.add(field).on_hover_text(hint);
                    if field.changed() {
                        importing.sizes.insert(name.clone(), shown);
                    }
                    if field.secondary_clicked() {
                        *changed |= importing.sizes.remove(&name).is_some();
                    }
                }
                None => {
                    ui.label("");
                }
            }
            let how = found.and_then(|found| text(if found["note"].is_null() { &found["found"] } else { &found["note"] }));
            let still = found.is_some_and(|found| found["moves"] == json!(false));
            let how = if still { "does not move".to_string() } else { how.unwrap_or_default() };
            // Its layers that take their timing: said beside, with the drawings they lack.
            let on_peg =
                |layer: &str| shot.layers.iter().any(|own| own.name == layer && own.parent.and_then(|peg| shot.peg(peg)).is_some_and(|peg| peg.name == name));
            let drawings = matches.iter().filter(|found| found["kind"] == "drawings" && found["rig"].as_str().is_some_and(on_peg));
            let drawings = drawings.map(|found| text(&found["note"]).unwrap_or_else(|| "its drawings change".to_string()));
            let mut said: Vec<String> = drawings.collect();
            if said.is_empty() || !still {
                said.insert(0, how);
            }
            ui.weak(said.join("; "));
            ui.end_row();
        }
    });
}
