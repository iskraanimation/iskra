//! The Rename panel (the user's, 2026-11-30): find and replace in the names of the shot's bones,
//! pegs and drawings, with every name found listed beside the one it would be given.

use egui::text::{CCursor, CCursorRange};
use iskra_engine::{Found, Renaming};
use iskra_model::{LayerId, Shot};
use serde_json::Value;
use std::collections::BTreeSet;

use crate::theme::Theme;

#[derive(Default)]
pub struct RenamePanel {
    pub renaming: Renaming,
    /// The Find field is given the focus when it is next drawn.
    pub focus: bool,
    /// Where the Rename button was last drawn, and whether it could be pressed.
    #[cfg(test)]
    pub button: Option<(egui::Rect, bool)>,
    /// The names listed, the old and the new.
    #[cfg(test)]
    pub listed: Vec<(String, String)>,
}

impl RenamePanel {
    /// The panel over `shot`, but for its `locked` layers. Gives the parameters to rename with.
    pub fn show(&mut self, ui: &mut egui::Ui, shot: &Shot, locked: &BTreeSet<LayerId>) -> Option<Value> {
        self.renaming.except = locked.iter().map(|layer| layer.0).collect();
        let field = |text| egui::TextEdit::singleline(text).desired_width(f32::INFINITY);
        let find_id = ui.id().with("find");
        let find = crate::form::row(ui, "Find", |ui| ui.add(field(&mut self.renaming.find).id(find_id)));
        if std::mem::take(&mut self.focus) {
            find.request_focus();
        }
        crate::form::row(ui, "Replace", |ui| ui.add(field(&mut self.renaming.replace)));
        let edited = &mut self.renaming;
        crate::form::row(ui, "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut edited.match_case, "Match Case");
                ui.checkbox(&mut edited.first, "First Occurrence").on_hover_text("Replace only the first place in each name");
                ui.checkbox(&mut edited.regex, "Regex").on_hover_text("Find is a regular expression; in Replace, $1 is what its first group in ( ) found");
            })
        });
        if edited.regex {
            crate::form::row(ui, "Match", |ui| ui.horizontal_wrapped(|ui| pattern_buttons(ui, &mut edited.find, find_id)));
        }
        crate::form::row(ui, "Types", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut edited.bones, "Bones").on_hover_text("Bones, curves and envelopes");
                ui.checkbox(&mut edited.pegs, "Pegs");
                ui.checkbox(&mut edited.drawings, "Drawings").on_hover_text("The drawing layers");
            })
        });
        let found = self.renaming.found(shot);
        let (all, problem) = match &found {
            Ok(all) => (&all[..], None),
            Err(why) => (&[][..], Some(why.as_str())),
        };
        let changed = all.iter().filter(|found| found.changes()).count();
        let refused = all.iter().any(|found| found.problem.is_some());
        let mut go = false;
        crate::form::row(ui, "", |ui| {
            ui.horizontal_wrapped(|ui| {
                let hint = if refused { "A name in red can't be given" } else { "There is nothing to rename" };
                let button = ui.add_enabled(changed > 0 && !refused, egui::Button::new("Rename")).on_disabled_hover_text(hint);
                #[cfg(test)]
                {
                    self.button = Some((button.rect, button.enabled()));
                }
                go = button.clicked();
                match problem {
                    Some(why) => ui.colored_label(Theme::of(ui.ctx()).danger, why),
                    None if self.renaming.find.is_empty() => ui.weak("Type what to find"),
                    None => ui.weak(format!("{} found, {changed} to rename", all.len())),
                };
            })
        });
        ui.separator();
        #[cfg(test)]
        {
            self.listed = all.iter().map(|found| (found.old.clone(), found.new.clone())).collect();
        }
        if !all.is_empty() {
            list(ui, all);
        }
        go.then(|| {
            let mut params = serde_json::to_value(&self.renaming).unwrap_or_default();
            params["shot"] = shot.id.0.into();
            params
        })
    }
}

/// The names found in two columns, the old and the new, each half of the panel's width.
fn list(ui: &mut egui::Ui, all: &[Found]) {
    let danger = Theme::of(ui.ctx()).danger;
    let height = ui.spacing().interact_size.y;
    let row = |ui: &mut egui::Ui, old: egui::RichText, new: egui::RichText| {
        ui.columns_const(|[left, right]| {
            left.add(egui::Label::new(old).truncate());
            right.add(egui::Label::new(new).truncate())
        })
    };
    row(ui, egui::RichText::new("Old Name").strong(), egui::RichText::new("New Name").strong());
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, all.len(), |ui, shown| {
        for found in &all[shown] {
            let new = egui::RichText::new(&found.new);
            let new = match (&found.problem, found.changes()) {
                (Some(_), _) if found.new.is_empty() => egui::RichText::new("(no name)").color(danger),
                (Some(_), _) => new.color(danger),
                (None, true) => new,
                (None, false) => new.weak(),
            };
            // Each row as high as the scroll area counts on.
            let size = egui::vec2(ui.available_width(), height);
            let label = ui.allocate_ui(size, |ui| {
                ui.set_min_height(height);
                row(ui, egui::RichText::new(&found.old), new)
            });
            if let Some(why) = &found.problem {
                label.inner.on_hover_text(why);
            }
        }
    });
}

/// What a pattern is most often made of, as buttons: the start and the end of a name switch on
/// and off, and any one character is put in at the cursor.
fn pattern_buttons(ui: &mut egui::Ui, find: &mut String, field: egui::Id) {
    let start = find.starts_with('^');
    if ui.selectable_label(start, "^ Start").on_hover_text("Find it only at the start of a name").clicked() {
        match start {
            true => drop(find.remove(0)),
            false => find.insert(0, '^'),
        }
    }
    // An escaped dollar is a dollar in the name.
    let end = find.ends_with('$') && !find.ends_with("\\$");
    if ui.selectable_label(end, "$ End").on_hover_text("Find it only at the end of a name").clicked() {
        match end {
            true => drop(find.pop()),
            false => find.push('$'),
        }
    }
    if ui.button(". Single").on_hover_text("Any one character, put in at the cursor").clicked() {
        let mut state = egui::TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
        let count = find.chars().count();
        let at = state.cursor.char_range().map_or(count, |range| usize::from(range.primary.index).min(count));
        let byte = find.char_indices().nth(at).map_or(find.len(), |(byte, _)| byte);
        find.insert(byte, '.');
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at + 1))));
        state.store(ui.ctx(), field);
        ui.memory_mut(|memory| memory.request_focus(field));
    }
}
