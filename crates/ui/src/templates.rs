//! Templates (plan §4.12): what is asked for in the Library panel, saving one from the shot, and
//! the window that applies one onto the shot's nodes. The panel itself is in `library.rs`.

use iskra_model::{LayerId, Part, ShotId};
use serde_json::{Value, json};

use crate::dock::{Group, Panel};
use crate::theme::Theme;
use crate::{IskraApp, dialogs, drag_label, library, nodes, theme};

/// A template about to be saved to the library: what the window that asks about it holds.
/// A template being applied onto nodes the shot has (plan §4.12): what the window asks.
pub(crate) struct ApplyTemplate {
    pub(crate) path: std::path::PathBuf,
    /// Onto the node that was selected when it was asked for, and not the whole shot.
    pub(crate) onto_selected: bool,
    pub(crate) mirror: bool,
    pub(crate) merge: bool,
    pub(crate) at_playhead: bool,
    pub(crate) replace_drawings: bool,
    pub(crate) make_missing: bool,
    /// Drawings chosen one at a time, by the template's layer and the drawing's name: replaced,
    /// or kept. One not chosen goes by `replace_drawings`.
    pub(crate) drawings: std::collections::BTreeMap<String, std::collections::BTreeMap<String, bool>>,
    /// Names matched by hand: the template's to the shot's.
    pub(crate) map: std::collections::BTreeMap<String, String>,
    /// What applying would do, as the engine says it: asked for again when anything changes.
    pub(crate) would: Option<Value>,
    pub(crate) problem: Option<String>,
}

pub(crate) struct SaveTemplate {
    pub(crate) shot: ShotId,
    /// What is saved: one node, or several that were picked together.
    pub(crate) parts: Vec<Part>,
    /// What goes into it, in words.
    pub(crate) what: String,
    pub(crate) folder: std::path::PathBuf,
    pub(crate) name: String,
    /// As typed: tags with commas between them.
    pub(crate) tags: String,
    pub(crate) notes: String,
    /// Why the last try to save it failed.
    pub(crate) problem: Option<String>,
}

impl IskraApp {
    /// Carry out what was asked for in the Library panel.
    pub(crate) fn library_actions(&mut self, actions: Vec<library::Action>) {
        for action in actions {
            match action {
                library::Action::Run(id, params) => {
                    self.run(id, params);
                    self.library.refresh();
                }
                // Only within the main window: a panel in a window of its own can't hand
                // what is dragged from it to another.
                library::Action::Drag(path) => self.library_drag = (!self.prefs.detached.contains(&Panel::Library)).then_some(path),
                library::Action::Place(path) => self.place_template(&path, None),
                library::Action::Apply(path) => {
                    // Onto a rig's top peg, the matches made by hand the last time are there again.
                    let kept = self.peg.and_then(|peg| self.shot()?.peg(peg).map(|peg| peg.matches.clone())).unwrap_or_default();
                    self.applying_template = Some(ApplyTemplate {
                        path,
                        onto_selected: self.peg.is_some() || self.layer.is_some(),
                        mirror: false,
                        merge: false,
                        at_playhead: false,
                        replace_drawings: false,
                        make_missing: false,
                        drawings: Default::default(),
                        map: kept,
                        would: None,
                        problem: None,
                    });
                }
                library::Action::Delete(path) => {
                    let question = format!(
                        "Delete the template \"{}\"? Its file is deleted from the disk. Shots it was put into keep their copies.",
                        library::name_of(&path)
                    );
                    if dialogs::confirm("Delete Template", &question, "Delete") {
                        self.run("library.delete", json!({ "path": path }));
                        self.library.refresh();
                    }
                }
                library::Action::AddFolder => self.add_library_folder(),
                library::Action::RemoveFolder(folder) => self.prefs.library_folders.retain(|kept| *kept != folder),
            }
        }
    }

    /// Ask for a folder and add it to the library's.
    pub(crate) fn add_library_folder(&mut self) {
        let Some(folder) = dialogs::library_folder() else { return };
        if !self.prefs.library_folders.contains(&folder) {
            self.prefs.library_folders.push(folder.clone());
        }
        self.library.go(folder);
    }

    /// Put a template into the shot that is open, as copies (plan §4.12), and select what was
    /// put in: its topmost peg, or without pegs its first layer. `at` is a place in the node
    /// view to put the nodes around.
    fn place_template(&mut self, path: &std::path::Path, at: Option<[f64; 2]>) {
        let Some(shot) = self.shot else {
            self.error = Some("No shot is open to put the template into.".to_string());
            return;
        };
        let Some(placed) = self.run_for("library.place", json!({ "path": path, "shot": shot.0, "at": at })) else { return };
        let ids = |kind: &str| placed[kind].as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<_>>();
        let (pegs, layers) = (ids("pegs"), ids("layers"));
        let project = self.session.project().clone();
        let top = project
            .shot(shot)
            .into_iter()
            .flat_map(|shot| &shot.pegs)
            .find(|peg| pegs.contains(&peg.id.0) && !peg.parent.is_some_and(|above| pegs.contains(&above.0)));
        match (top, layers.first()) {
            (Some(peg), _) => (self.layer, self.peg) = (None, Some(peg.id)),
            (None, Some(layer)) => (self.layer, self.peg) = (Some(LayerId(*layer)), None),
            (None, None) => {}
        }
        let skipped = placed["skipped"].as_array().map_or(0, Vec::len);
        if skipped > 0 {
            self.error = Some(format!("{skipped} parts of the template's drawings could not be read; the rest was put in"));
        }
    }

    /// A template being dragged out of the Library panel: its name follows the pointer, and
    /// where it is let go on a view of the shot, it is put into the shot.
    pub(crate) fn drop_template(&mut self, ui: &egui::Ui, groups: &[Group]) {
        let Some(path) = self.library_drag.clone() else { return };
        drag_label(ui.ctx(), &library::name_of(&path));
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        if down {
            return;
        }
        self.library_drag = None;
        let Some(pos) = pos else { return };
        match groups.iter().find(|group| group.content.contains(pos)).and_then(Group::showing) {
            // Let go on a peg or a layer, it is applied onto that node: the window that says
            // what would change asks first, as from the template's menu, so a drop that missed
            // changes nothing. Elsewhere in the view, copies are put there.
            Some(Panel::NodeView) => match self.nodes.item_at(pos) {
                Some(nodes::Item::Peg(peg)) => {
                    (self.peg, self.layer) = (Some(peg), None);
                    self.library_actions(vec![library::Action::Apply(path)]);
                }
                Some(nodes::Item::Layer(layer)) => {
                    (self.layer, self.peg) = (Some(layer), None);
                    self.library_actions(vec![library::Action::Apply(path)]);
                }
                _ => self.place_template(&path, self.nodes.graph_pos(pos)),
            },
            Some(Panel::Viewport | Panel::Timeline) => self.place_template(&path, None),
            _ => {}
        }
    }

    /// Save the node that is selected to the library.
    pub(crate) fn save_selected_to_library(&mut self) {
        if let Some(part) = self.peg.map(Part::Peg).or(self.layer.map(Part::Layer)) {
            self.save_to_library(vec![part], None);
        }
    }

    /// Open the window that asks what to call a template of `parts`, nodes of the shot that is
    /// open. It is to go into `folder`, or else into the folder the Library panel shows.
    pub(crate) fn save_to_library(&mut self, parts: Vec<Part>, folder: Option<std::path::PathBuf>) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot.and_then(|id| project.shot(id)) else { return };
        let parts: Vec<Part> = parts.into_iter().filter(|part| shot.has(*part)).collect();
        let Some(&part) = parts.first() else { return };
        let folder = folder.or_else(|| self.library.folder().map(std::path::Path::to_path_buf)).or_else(|| self.prefs.library_folders.first().cloned());
        let Some(folder) = folder else {
            self.error = Some("The library has no folder yet to save into. Animation › Add Library Folder… adds one.".to_string());
            return;
        };
        let named = |name: &str, what: String| (name.to_string(), what);
        let (name, what) = match part {
            Part::Layer(id) => shot.layer(id).map(|layer| named(&layer.name, format!("The layer “{}”, with its drawings and timing.", layer.name))),
            Part::Peg(id) => shot.peg(id).map(|peg| named(&peg.name, format!("The peg “{}” and all it carries, with their drawings and animation.", peg.name))),
            Part::Composite(id) => {
                let said = |name: &str| format!("The composite “{name}”, all it stacks and the pegs over that, with their drawings and animation.");
                shot.composite(id).map(|composite| named(&composite.name, said(&composite.name)))
            }
            Part::Group(id) => {
                let said = |name: &str| format!("The group “{name}” and all that is in it, as a rig: with its drawings, its animation and what bends it.");
                shot.group(id).map(|group| named(&group.name, said(&group.name)))
            }
            Part::Effect(id) => shot.effect(id).map(|effect| named(&effect.name, format!("The node “{}”, as it is set, with its keys.", effect.name))),
            Part::Display(id) => shot.displays.iter().find(|display| display.id == id).map(|display| {
                let kind = if display.pass { "pass" } else { "display" };
                named(&display.name, format!("The {kind} “{}”, and what it shows where that is taken too.", display.name))
            }),
        }
        .unwrap_or_default();
        // Several picked together are one template, named after the first until it is renamed.
        let what = if parts.len() > 1 {
            format!("{} nodes that were picked together, each with what goes with it; the first is “{name}”.", parts.len())
        } else {
            what
        };
        self.saving_template = Some(SaveTemplate { shot: shot.id, parts, what, folder, name, tags: String::new(), notes: String::new(), problem: None });
    }

    /// The little window that asks what to call a template that is about to be saved, and
    /// what to say about it.
    pub(crate) fn template_window(&mut self, ctx: &egui::Context) {
        let Some(saving) = self.saving_template.as_mut() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let file = saving.folder.join(format!("{}.{}", saving.name.trim(), iskra_store::TEMPLATE_EXTENSION));
        let taken = !saving.name.trim().is_empty() && file.exists();
        let window = egui::Window::new("Save to Library").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            ui.label(&saving.what);
            ui.weak(format!("Into the folder “{}”.", library::name_of(&saving.folder))).on_hover_text(saving.folder.display().to_string());
            let name = ui.add(egui::TextEdit::singleline(&mut saving.name).hint_text("Name"));
            let entered = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !name.has_focus() && !ui.memory(|memory| memory.focused().is_some()) {
                name.request_focus();
            }
            ui.add(egui::TextEdit::singleline(&mut saving.tags).hint_text("Tags, with commas between them"));
            ui.add(egui::TextEdit::multiline(&mut saving.notes).hint_text("Notes").desired_rows(2));
            if taken {
                ui.weak("The folder has a template of this name. Saving replaces it.");
            }
            if let Some(problem) = &saving.problem {
                ui.colored_label(ui.visuals().error_fg_color, problem);
            }
            ui.horizontal(|ui| {
                let named = !saving.name.trim().is_empty();
                if ui.add_enabled(named, egui::Button::new(if taken { "Replace" } else { "Save" })).clicked() || (entered && named) {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        let Some(save) = done else { return };
        let Some(saving) = self.saving_template.take().filter(|_| save) else { return };
        let tags: Vec<&str> = saving.tags.split(',').collect();
        let params = json!({
            "folder": saving.folder, "name": saving.name, "nodes": saving.parts, "shot": saving.shot.0,
            "tags": tags, "notes": saving.notes, "replace": taken,
        });
        if self.run_for("library.save", params).is_some() {
            self.library.go(saving.folder);
        } else {
            // The window stays, and says why.
            self.saving_template = Some(SaveTemplate { problem: self.error.clone(), ..saving });
        }
    }

    /// What `library.apply` takes for the template that is being applied, as the window has it.
    pub(crate) fn apply_params(&self, applying: &ApplyTemplate, preview: bool) -> Value {
        let mut params = json!({
            "path": applying.path, "shot": self.shot.map(|shot| shot.0), "preview": preview, "mirror": applying.mirror,
            "merge": applying.merge, "replaceDrawings": applying.replace_drawings,
            "makeMissing": applying.make_missing, "map": applying.map, "drawings": applying.drawings,
        });
        if applying.at_playhead {
            params["frame"] = json!(self.tools.frame);
        }
        match (applying.onto_selected, self.peg, self.layer) {
            // Onto a peg, the matches made by hand are kept with it, when it is applied.
            (true, Some(peg), _) => (params["peg"], params["keepMatches"]) = (json!(peg.0), json!(!preview)),
            (true, None, Some(layer)) => params["layer"] = json!(layer.0),
            _ => {}
        }
        params
    }

    /// The window that shows what applying a template onto the shot's own nodes would do, and
    /// asks how: mirrored, merged, at the playhead, and which names go with which by hand.
    pub(crate) fn apply_window(&mut self, ctx: &egui::Context) {
        let Some(mut applying) = self.applying_template.take() else { return };
        if applying.would.is_none() {
            let params = self.apply_params(&applying, true);
            self.keep_locked();
            match self.session.execute("library.apply", params) {
                Ok(would) => (applying.would, applying.problem) = (Some(would), None),
                Err(why) => (applying.would, applying.problem) = (Some(Value::Null), Some(why.to_string())),
            }
        }
        let selected = match (self.peg, self.layer) {
            (Some(peg), _) => self.shot().and_then(|shot| shot.peg(peg)).map(|peg| peg.name.clone()),
            (None, Some(layer)) => self.shot().and_then(|shot| shot.layer(layer)).map(|layer| layer.name.clone()),
            _ => None,
        };
        let would = applying.would.clone().unwrap_or(Value::Null);
        let names = |of: fn(&iskra_model::Shot) -> Vec<String>| self.shot().map(of).unwrap_or_default();
        let groups = names(|shot| shot.groups.iter().map(|group| group.name.clone()).collect());
        let composites = names(|shot| shot.composites.iter().map(|composite| composite.name.clone()).collect());
        let untouched: Vec<String> = would["untouched"].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(str::to_string)).collect();
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let mut changed = false;
        let title = format!("Apply “{}”", library::name_of(&applying.path));
        let window =
            egui::Window::new(title).id(egui::Id::new("apply template")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            ui.label(if applying.make_missing {
                "Onto nodes the shot already has, found by their names; what it has not got is made."
            } else {
                "Onto nodes the shot already has, found by their names. Nothing is copied."
            });
            ui.horizontal(|ui| {
                if let Some(name) = &selected {
                    changed |= ui.radio_value(&mut applying.onto_selected, true, format!("Onto {name}")).changed();
                }
                changed |= ui.radio_value(&mut applying.onto_selected, false, "Onto the whole shot").changed();
            });
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .checkbox(&mut applying.mirror, "Mirror")
                    .on_hover_text("Left and right change places: what the template has for armL goes onto armR, and the pose is mirrored, moving and turning the other way")
                    .changed();
                let hint = "Where the template's first frame goes: the frame that is showing. Off, its frames are the shot's";
                changed |= ui.checkbox(&mut applying.at_playhead, "At the playhead").on_hover_text(hint).changed();
                let hint =
                    "Keep the keyframes and timing the shot's nodes have, and put the template's over them. Off, a node's animation is the template's alone";
                changed |= ui.checkbox(&mut applying.merge, "Merge").on_hover_text(hint).changed();
                let hint = "A drawing the shot has under the same name is replaced by the template's. Off, the shot's is kept. Each can be chosen in the list too";
                // It sets them all, those chosen one at a time too.
                if ui.checkbox(&mut applying.replace_drawings, "Replace drawings").on_hover_text(hint).changed() {
                    (changed, applying.drawings) = (true, Default::default());
                }
                let hint = "A node of the template that the shot has not got is made, as a copy of the template's, under the node its parent went onto. Off, it is left out";
                changed |= ui.checkbox(&mut applying.make_missing, "Make what is missing").on_hover_text(hint).changed();
            });
            ui.separator();
            let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                egui::Grid::new("apply matches").num_columns(3).striped(true).show(ui, |ui| {
                    for found in would["matches"].as_array().into_iter().flatten() {
                        let (item, applies) = (found["item"].as_str().unwrap_or_default(), found["applies"].as_bool().unwrap_or(false));
                        ui.label(item).on_hover_text(format!("A {} of the template", found["kind"].as_str().unwrap_or("node")));
                        // A group or a composite is matched by hand among the shot's of its kind.
                        let others = match found["kind"].as_str() {
                            Some("group") => &groups,
                            Some("composite") => &composites,
                            _ => &untouched,
                        };
                        match found["rig"].as_str().filter(|_| applies) {
                            Some(rig) => {
                                ui.label(format!("→ {rig}"));
                            }
                            // What is missing can be matched by hand, to one of the shot's
                            // nodes the template says nothing about.
                            None => {
                                let name = item.rsplit('/').next().unwrap_or(item).to_string();
                                let mut to = applying.map.get(&name).cloned();
                                let unmatched = if applying.make_missing { "made new" } else { "left out" };
                                egui::ComboBox::from_id_salt(("apply map", item)).selected_text(to.as_deref().unwrap_or(unmatched)).show_ui(ui, |ui| {
                                    changed |= ui.selectable_value(&mut to, None, unmatched).changed();
                                    for other in others {
                                        let other = other.rsplit('/').next().unwrap_or(other).to_string();
                                        changed |= ui.selectable_value(&mut to, Some(other.clone()), other).changed();
                                    }
                                });
                                match to {
                                    Some(to) => applying.map.insert(name, to),
                                    None => applying.map.remove(&name),
                                };
                            }
                        }
                        let said = found["found"].as_str().unwrap_or_default();
                        ui.colored_label(if applies { ui.visuals().weak_text_color() } else { amber }, said);
                        ui.end_row();
                        // Each drawing the shot has under the same name, drawn otherwise: kept
                        // or replaced, one at a time.
                        for name in found["conflicts"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|_| applies) {
                            ui.label(format!("    drawing {name}")).on_hover_text("The shot's layer has a drawing of this name, drawn otherwise");
                            let chosen = applying.drawings.get(item).and_then(|chosen| chosen.get(name)).copied();
                            let mut replace = chosen.unwrap_or(applying.replace_drawings);
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut replace, false, "Keep the shot's");
                                ui.selectable_value(&mut replace, true, "Replace");
                            });
                            if chosen.unwrap_or(applying.replace_drawings) != replace {
                                applying.drawings.entry(item.to_string()).or_default().insert(name.to_string(), replace);
                            }
                            ui.colored_label(ui.visuals().weak_text_color(), "drawn otherwise");
                            ui.end_row();
                        }
                    }
                });
            });
            if !untouched.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(format!("Left as they are: {}", untouched.join(", "))).weak()).wrap());
            }
            if let Some(problem) = &applying.problem {
                ui.colored_label(ui.visuals().error_fg_color, problem);
            }
            ui.horizontal(|ui| {
                let count = would["applied"].as_u64().unwrap_or(0);
                if ui.add_enabled(count > 0, egui::Button::new(format!("Apply to {count}"))).clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
                let skipped = would["skipped"].as_u64().unwrap_or(0);
                if skipped > 0 {
                    ui.weak(format!("{skipped} left out"));
                }
            });
        });
        if changed {
            applying.would = None;
        }
        match done {
            None => self.applying_template = Some(applying),
            Some(false) => {}
            Some(true) => {
                let params = self.apply_params(&applying, false);
                // If it is turned down, the window stays and says why.
                if self.run_for("library.apply", params).is_none() {
                    self.applying_template = Some(ApplyTemplate { problem: self.error.clone(), would: None, ..applying });
                }
            }
        }
    }
}
