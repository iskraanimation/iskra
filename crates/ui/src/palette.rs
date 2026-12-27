//! The palettes and their swatches (plan §4.8, §4.20): the Palette panel with its styles and
//! skins, the swatch window, and what is done to a swatch from them and by the Eyedropper.

use std::sync::Arc;

use egui::Color32;
use iskra_model::{Shot, SwatchId};
use serde_json::{Value, json};

use crate::viewport::Tool;
use crate::{IskraApp, commands, dialogs, harmony, icons, picker};

/// Which of the five colours of a harmony in the swatch window are picked at first: all but
/// the swatch's own.
const HARMONY_PICKED: [bool; 5] = [false, true, true, true, true];

/// How wide the swatch window is, in points.
const SWATCH_WINDOW_WIDTH: f32 = 250.0;

/// How a palette file is brought in: as a palette of its own, into the palette in hand
/// where that lacks a swatch of a name, or so too with the colours of the swatches it has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteImport {
    New,
    Into,
    Update,
}

/// What the Palette panel and the swatch window remember from one frame to the next.
pub(crate) struct PalettePanel {
    /// A swatch's colour while it is being picked in the Palette panel.
    pub(crate) swatch_edit: Option<(SwatchId, [u8; 4])>,
    /// The drift of a swatch being changed in its window, until the pointer is let go.
    swatch_drift_edit: Option<(SwatchId, [i16; 3])>,
    /// The swatch window's eyedropper is on: a click anywhere in the window takes the colour
    /// under it. And where a click was, while the picture of the window it is read from is
    /// on its way.
    pub(crate) screen_pick: bool,
    pub(crate) screen_pick_at: Option<egui::Pos2>,
    /// A swatch's name while it is being typed in the Palette panel.
    swatch_name: Option<(SwatchId, String)>,
    /// The window in which a swatch's colour and name are changed: whose it is, where it
    /// lies, and whether it was opened on this frame, by a click that is not one beside it.
    pub(crate) swatch_popup: Option<(SwatchId, egui::Pos2, bool)>,
    /// A swatch's gradient or picture while it is being changed in that window (plan §4.20),
    /// put in the project when the pointer is let go.
    swatch_kind_edit: Option<(SwatchId, iskra_model::SwatchKind)>,
    /// The stop of a swatch's gradient the window's picker is of, and the one being dragged
    /// along the bar, if one is.
    pub(crate) swatch_stop: (SwatchId, usize),
    swatch_stop_drag: Option<usize>,
    /// A swatch being made a texture in that window, whose picture is not chosen yet.
    pub(crate) swatch_texturing: Option<SwatchId>,
    /// The swatch window's rule for the colours that go with the swatch's, and which of the
    /// five are picked to be added as swatches.
    pub(crate) harmony: harmony::Harmony,
    pub(crate) harmony_picked: [bool; 5],
    /// A swatch's name being typed in the panel's list of names, where a click on the name of
    /// the swatch in hand opens it; and whether it was opened on this frame, to be given the
    /// keyboard.
    pub(crate) swatch_rename: Option<(SwatchId, String, bool)>,
    /// The named palette in hand: the one a new swatch goes into, and that is named, exported
    /// and removed. Taking a swatch takes its palette.
    pub(crate) palette_set: iskra_model::SetId,
    /// The swatch that is being dragged in the Palette panel to another's place.
    pub(crate) swatch_drag: Option<SwatchId>,
    /// The named palette that is being dragged by its name in the Palette panel to another's
    /// place in the list.
    pub(crate) palette_drag: Option<iskra_model::SetId>,
    /// A named palette's name while it is being typed in the Palette panel.
    set_name: Option<(iskra_model::SetId, String)>,
    /// A palette style's name while it is being typed in the Palette panel.
    style_name: Option<(iskra_model::StyleId, String)>,
    /// A skin's name as it is typed, before it is given.
    skin_name: Option<(iskra_model::SkinId, String)>,
    /// What the Palette panel's *Recolour* would give the swatch in hand's paint, and where:
    /// on the drawing, the layer, the shot or every shot.
    recolour: (Option<SwatchId>, usize),
    /// What `palette.usage` last said, shown in the Palette panel until the project changes.
    swatch_use: Option<(Arc<iskra_model::Project>, Value)>,
    /// Where things were drawn, for the tests.
    #[cfg(test)]
    pub(crate) drawn: Drawn,
}

impl Default for PalettePanel {
    fn default() -> Self {
        Self {
            swatch_edit: None,
            swatch_drift_edit: None,
            screen_pick: false,
            screen_pick_at: None,
            swatch_name: None,
            swatch_popup: None,
            swatch_kind_edit: None,
            swatch_stop: (SwatchId(0), 0),
            swatch_stop_drag: None,
            swatch_texturing: None,
            harmony: harmony::Harmony::default(),
            harmony_picked: HARMONY_PICKED,
            swatch_rename: None,
            palette_set: iskra_model::SetId::DEFAULT,
            swatch_drag: None,
            palette_drag: None,
            set_name: None,
            style_name: None,
            skin_name: None,
            recolour: (None, 0),
            swatch_use: None,
            #[cfg(test)]
            drawn: Drawn::default(),
        }
    }
}

/// Where the Palette panel and the swatch window drew what the tests click on.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Drawn {
    /// Where the swatch window drew the five colours and its Add to Swatches.
    pub(crate) harmony: Option<([egui::Rect; 5], egui::Rect)>,
    /// Where the swatch window drew Solid, Gradient and Texture, and the bar of the stops.
    pub(crate) kind: Option<([egui::Rect; 3], Option<egui::Rect>)>,
    /// Where the swatch window drew Place in Viewport.
    pub(crate) place: Option<egui::Rect>,
    /// Where the Palette panel's swatches were drawn, and their names in the list of names.
    pub(crate) chips: Vec<(SwatchId, egui::Rect)>,
    pub(crate) names: Vec<(SwatchId, egui::Rect)>,
    /// Where the palettes' names were drawn in the Palette panel, for the tests.
    pub(crate) palettes: Vec<(iskra_model::SetId, egui::Rect)>,
}

impl IskraApp {
    /// What the Eyedropper found is the swatch in hand, its palette is the one shown, and
    /// the tool is the one that was in hand before, if it paints, or else the brush.
    pub(crate) fn pick_swatch(&mut self, swatch: SwatchId) {
        // A drifted colour is its swatch's.
        let swatch = swatch.base();
        let palette = self.session.project().palette.clone();
        // What is painted with a colour the palette lacks has no swatch to take.
        let Some(found) = palette.swatch(swatch) else {
            self.error = Some("That is painted with a colour the palette has no swatch for.".to_string());
            return;
        };
        (self.tools.swatch, self.tools.free, self.palettes.palette_set) = (swatch, None, palette.set_of(found));
        let before = self.picking_from.take().filter(|tool| matches!(tool, Tool::Brush | Tool::Fill | Tool::Shape));
        self.tools.tool = before.unwrap_or(Tool::Brush);
    }

    /// Take `swatch` to paint with: by the bucket if it is in hand, or else by the brush.
    pub(crate) fn take_swatch(&mut self, swatch: SwatchId) {
        // A swatch that is taken is what is painted with, on free colour too.
        (self.tools.swatch, self.tools.free) = (swatch, None);
        if !matches!(self.tools.tool, Tool::Fill | Tool::Shape) {
            self.tools.tool = Tool::Brush;
        }
    }

    /// The named palette in hand, which is one the project has.
    pub(crate) fn palette_in_hand(&self) -> iskra_model::SetId {
        let palette = &self.session.project().palette;
        palette.set(self.palettes.palette_set).or(palette.sets.first()).map_or(iskra_model::SetId::DEFAULT, |set| set.id)
    }

    /// Add a swatch to the palette in hand and take it: after the swatch in hand and like
    /// it, if that is in the palette, or else at its end.
    pub(crate) fn add_swatch(&mut self) {
        let (palette, set) = (self.session.project().palette.clone(), self.palette_in_hand());
        let after = palette.swatch(self.tools.swatch).filter(|swatch| palette.set_of(swatch) == set).map(|swatch| swatch.id.0);
        if let Some(added) = self.run_for("palette.add", json!({ "after": after, "palette": set.0 })) {
            self.tools.swatch = SwatchId(added["swatch"].as_u64().unwrap_or(0) as u16);
        }
    }

    /// Add a named palette to the project and take it in hand.
    pub(crate) fn add_palette(&mut self) {
        if let Some(added) = self.run_for("palette.new", json!({})) {
            self.palettes.palette_set = iskra_model::SetId(added["palette"].as_u64().unwrap_or(0) as u16);
        }
    }

    /// Put a swatch into another named palette, which is then the one in hand.
    pub(crate) fn move_swatch(&mut self, swatch: SwatchId, to: iskra_model::SetId) {
        if self.run_for("palette.set", json!({ "swatch": swatch.0, "palette": to.0 })).is_some() {
            self.palettes.palette_set = to;
        }
    }

    /// Remove every swatch nothing is painted with, of every palette, and say how many went.
    pub(crate) fn remove_unused_swatches(&mut self) {
        if let Some(done) = self.run_for("palette.removeUnused", json!({})) {
            let gone = done["removed"].as_array().map_or(0, Vec::len);
            self.error = Some(if gone == 1 { "Removed 1 swatch.".to_string() } else { format!("Removed {gone} swatches.") });
        }
    }

    /// Take the swatch `by` places after the one in hand, among those of the palette in
    /// hand and around its ends; its first, when the one in hand is of another palette.
    pub(crate) fn step_swatch(&mut self, by: i64) {
        let (palette, set) = (self.session.project().palette.clone(), self.palette_in_hand());
        let own: Vec<SwatchId> = palette.swatches_of(set).map(|swatch| swatch.id).collect();
        let next = match own.iter().position(|id| *id == self.tools.swatch) {
            Some(at) => own.get((at as i64 + by).rem_euclid(own.len() as i64) as usize),
            None => own.first(),
        };
        if let Some(next) = next {
            self.take_swatch(*next);
        }
    }

    /// The window of a swatch's colour is open, or its eyedropper is out: Escape is theirs.
    pub(crate) fn swatch_window_open(&self) -> bool {
        self.palettes.swatch_popup.is_some() || self.palettes.screen_pick
    }

    /// Select what the swatch in hand painted on the drawing that is shown, with the Select
    /// tool: on the art layer in hand alone, if the tool is set so.
    pub(crate) fn select_swatch(&mut self) {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer).cloned());
        let Some(layer) = layer else {
            self.error = Some("Select a layer, to select on its drawing.".to_string());
            return;
        };
        self.tools.tool = Tool::Select;
        if !self.viewport.select_swatch(&layer, self.tools.frame, self.tools.swatch, self.tools.selected_art()) {
            self.error = Some("Nothing on this drawing is painted with the swatch in hand.".to_string());
        }
    }

    /// Protect the swatch in hand, or stop protecting it.
    pub(crate) fn protect_swatch(&mut self) {
        let swatch = self.tools.swatch;
        match self.viewport.protect.iter().position(|id| *id == swatch) {
            Some(at) => _ = self.viewport.protect.remove(at),
            None => self.viewport.protect.push(swatch),
        }
    }

    /// Remove the swatch in hand, and take the one that was before it.
    pub(crate) fn remove_swatch(&mut self) {
        let palette = self.session.project().palette.clone();
        let Some(at) = palette.swatches.iter().position(|swatch| swatch.id == self.tools.swatch) else { return };
        if self.run_for("palette.remove", json!({ "swatch": self.tools.swatch.0 })).is_some() {
            let next = palette.swatches.get(at.wrapping_sub(1)).or(palette.swatches.get(at + 1));
            self.tools.swatch = next.map_or(SwatchId::NONE, |swatch| swatch.id);
        }
    }

    /// The project's folder of palettes, where it has one.
    pub(crate) fn palettes_folder(&self) -> Option<std::path::PathBuf> {
        self.session.path().and_then(|file| file.parent()).map(|folder| folder.join("Palettes")).filter(|palettes| palettes.is_dir())
    }

    /// The palette files in the project's folder of palettes, by their names.
    pub(crate) fn palette_files(&self) -> Vec<std::path::PathBuf> {
        let listed = self.palettes_folder().and_then(|folder| std::fs::read_dir(folder).ok());
        let mut files: Vec<_> = listed.into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| iskra_io::is_palette_file(path)).collect();
        files.sort();
        files
    }

    /// Bring a palette file's swatches and styles in, and say what came: as a palette of its
    /// own, named after the file and then in hand, or into the palette in hand, where only
    /// what it lacks by name is added, or where with `Update` its swatches of the file's
    /// names get the file's colours too.
    pub(crate) fn import_palette(&mut self, path: &std::path::Path, how: PaletteImport) {
        self.import_palettes(std::slice::from_ref(&path.to_path_buf()), how);
    }

    /// Bring several palette files in, and say what came of all of them together.
    pub(crate) fn import_palettes(&mut self, paths: &[std::path::PathBuf], how: PaletteImport) {
        let (mut added, mut updated, mut styles, mut read) = (0, 0, 0, 0);
        let mut failed = None;
        for path in paths {
            let params =
                json!({ "path": path, "asNew": how == PaletteImport::New, "update": how == PaletteImport::Update, "palette": self.palette_in_hand().0 });
            let Some(came) = self.run_for("palette.import", params) else {
                failed = self.error.take();
                continue;
            };
            if how == PaletteImport::New {
                self.palettes.palette_set = iskra_model::SetId(came["palette"].as_u64().unwrap_or(0) as u16);
            }
            let count = |of: &str| came[of].as_u64().unwrap_or(0);
            (added, updated, styles, read) = (added + count("added"), updated + count("updated"), styles + count("styles"), read + 1);
        }
        // A file that could not be read is what is said, whatever came of the others.
        if failed.is_some() || read == 0 {
            self.error = failed;
            return;
        }
        // Nothing went wrong; the status bar is where the app says things.
        let count = |count: u64, of: &str| if count == 1 { format!("1 {of}") } else { format!("{count} {of}s").replace("swatchs", "swatches") };
        let mut came: Vec<String> = Vec::new();
        came.extend((added > 0).then(|| count(added, "swatch")));
        came.extend((styles > 0).then(|| count(styles, "style")));
        let mut said = match (came.is_empty(), updated) {
            (true, 0) if read > 1 => "The palette has every swatch of those files already, by its name.".to_string(),
            (true, 0) => "The palette has every swatch of that file already, by its name.".to_string(),
            (true, _) => String::new(),
            (false, _) => format!("Added to the palette: {}.", came.join(", ")),
        };
        if updated > 0 {
            said = format!("{said} Given the file's colour: {}.", count(updated, "swatch")).trim().to_string();
        }
        self.error = Some(said);
    }

    /// Add a style to the palette in hand, like the one of it the shot is shown in, and show
    /// the shot in it.
    pub(crate) fn add_style(&mut self) {
        let Some(shot) = self.shot().map(|shot| (shot.id, shot.styles.clone())) else { return };
        let (palette, set) = (self.session.project().palette.clone(), self.palette_in_hand());
        let from = palette.style_among(&shot.1, set).map(|style| style.id.0);
        self.run("palette.addStyle", json!({ "from": from, "palette": set.0, "shot": shot.0.0 }));
    }

    /// The styles of the palette in hand (plan §4.8), as a list under its name: the one the
    /// shot is shown in is picked by a click, and can be named and removed; a new one is
    /// added.
    fn style_list(&mut self, ui: &mut egui::Ui, palette: &iskra_model::Palette, set: iskra_model::SetId, style: Option<iskra_model::StyleId>) {
        ui.strong(palette.set(set).map_or("", |set| set.name.as_str()));
        let Some(shot) = self.shot().map(|shot| shot.id) else { return };
        let mut chosen = None;
        if ui.selectable_label(style.is_none(), "The palette's own").on_hover_text("Show the shot in the palette's own colours").clicked() {
            chosen = Some(None);
        }
        for other in palette.styles_of(set) {
            if ui.selectable_label(style == Some(other.id), &other.name).on_hover_text("Show the shot in this style of the palette").clicked() {
                chosen = Some(Some(other.id.0));
            }
        }
        if let Some(style) = chosen {
            self.run("shot.setStyle", json!({ "shot": shot.0, "style": style, "palette": set.0 }));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("New Style").on_hover_text("The same swatches, to give other colours: Night to this Day. The shot is then shown in it").clicked() {
                self.add_style();
            }
            // The other palettes follow the one in hand: each to its style of the same name.
            let name = style.and_then(|style| palette.style(style)).map(|style| style.name.clone());
            let hint = match &name {
                Some(name) => format!("Show the shot in {name} in every palette that has a style of that name, and the others in their own colours"),
                None => "Show the shot in every palette's own colours".to_string(),
            };
            if palette.sets.len() > 1 && ui.button("In Every Palette").on_hover_text(hint).clicked() {
                self.run("shot.setStyle", json!({ "shot": shot.0, "name": name }));
            }
            let Some(style) = style.and_then(|style| palette.style(style)) else { return };
            if ui
                .button("Remove Style")
                .on_hover_text("Remove the style the shot is shown in. The shots shown in it go back to the palette's own colours")
                .clicked()
            {
                self.run("palette.removeStyle", json!({ "style": style.id.0 }));
            }
            let mut name = self.palettes.style_name.clone().filter(|(id, _)| *id == style.id).map_or(style.name.clone(), |(_, name)| name);
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).on_hover_text("The style's name");
            if field.changed() {
                self.palettes.style_name = Some((style.id, name));
            }
            if field.lost_focus()
                && let Some((id, name)) = self.palettes.style_name.take()
                && name.trim() != style.name
                && !name.trim().is_empty()
            {
                self.run("palette.renameStyle", json!({ "style": id.0, "name": name }));
            }
        });
    }

    /// The skins (plan §4.8), whose names they share with the styles, in one row: the one the
    /// shot is shown in is picked from a list, by its name, so the styles of that name come
    /// with it; it can be named and removed, and a new one is added. Under it, of the drawing
    /// in hand, whether the skin has a variant of it.
    fn skin_list(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot().cloned() else { return };
        let shown = shot.skin.and_then(|skin| project.skin(skin));
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            let hint = "The drawings shown: the day ones, or a skin's variants of them, as Night is to Day, and the day ones it has none of";
            let combo = egui::ComboBox::from_id_salt("skin shown").selected_text(shown.map_or("Day drawings", |skin| skin.name.as_str()));
            combo
                .show_ui(ui, |ui| {
                    if ui.selectable_label(shown.is_none(), "Day drawings").on_hover_text("Show the drawings themselves").clicked() {
                        chosen = Some(None);
                    }
                    for skin in project.skins() {
                        let hint = "Show each drawing's variant in this skin, and the palettes in their styles of this name";
                        if ui.selectable_label(shown.is_some_and(|shown| shown.id == skin.id), &skin.name).on_hover_text(hint).clicked() {
                            chosen = Some(Some(skin.name.clone()));
                        }
                    }
                })
                .response
                .on_hover_text(hint);
            let hint = "A set of drawings shown in place of the day ones, as Night is to Day. The shot is then shown in it; a drawing it has no variant of shows as it is";
            if ui.button("New Skin").on_hover_text(hint).clicked() {
                self.run("skin.add", json!({ "shot": shot.id.0 }));
            }
            let Some(skin) = shown else { return };
            if ui.button("Remove Skin").on_hover_text("Remove the skin the shot is shown in, with its variants of the drawings").clicked() {
                self.run("skin.remove", json!({ "skin": skin.id.0 }));
            }
            let mut name = self.palettes.skin_name.clone().filter(|(id, _)| *id == skin.id).map_or(skin.name.clone(), |(_, name)| name);
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).on_hover_text("The skin's name");
            if field.changed() {
                self.palettes.skin_name = Some((skin.id, name));
            }
            if field.lost_focus()
                && let Some((id, name)) = self.palettes.skin_name.take()
                && name.trim() != skin.name
                && !name.trim().is_empty()
            {
                self.run("skin.rename", json!({ "skin": id.0, "name": name }));
            }
        });
        match chosen {
            Some(None) => self.run("shot.setSkin", json!({ "shot": shot.id.0 })),
            Some(Some(name)) => self.run("shot.setStyle", json!({ "shot": shot.id.0, "name": name })),
            None => {}
        }
        // Of the layer in hand: how many of its drawings the skin has a variant of, and of the
        // drawing on the frame whether it is one.
        let Some((skin, layer)) = shown.zip(self.layer.and_then(|id| shot.layer(id))) else { return };
        let count = layer.drawings.iter().filter(|day| layer.variant(skin.id, day.id).is_some()).count();
        ui.weak(format!("{}: {count} of {} drawings have a variant in {}", layer.name, layer.drawings.len(), skin.name));
        let Some(day) = layer.exposure.at(self.tools.frame) else { return };
        let (has, layer, skin) = (layer.variant(skin.id, day).is_some(), layer.id.0, skin.id.0);
        if has {
            let hint = "Take this drawing's variant away: the day drawing shows in this skin";
            if ui.button("Remove Variant").on_hover_text(hint).clicked() {
                self.run("skin.removeVariant", json!({ "layer": layer, "drawing": day.0, "skin": skin }));
            }
        } else if ui.button("Make Variant").on_hover_text("A copy of this drawing for the skin, to draw over").clicked() {
            self.run("skin.addVariant", json!({ "layer": layer, "drawing": day.0, "skin": skin }));
        }
    }

    /// The Palette panel (plan §4.8): the project's swatches, and the one in hand with its
    /// name and colour. Picking one takes it to paint with.
    pub(crate) fn palette_panel(&mut self, ui: &mut egui::Ui) {
        let palette = self.session.project().palette.clone();
        let set = self.palette_in_hand();
        // The style of the palette in hand that the shot is shown in: its colours are what the
        // panel shows and changes.
        let styles = self.shot().map_or(Vec::new(), |shot| shot.styles.clone());
        let style = palette.style_among(&styles, set).map(|style| style.id);
        // The swatch in hand is one the palette has.
        if palette.swatch(self.tools.swatch).is_none() {
            self.tools.swatch = palette.swatches.first().map_or(SwatchId::NONE, |swatch| swatch.id);
        }
        let in_hand = self.tools.swatch;
        self.viewport.protect.retain(|id| palette.swatch(*id).is_some());
        let protected = self.viewport.protect.clone();
        // The swatches the style shown gives a colour of its own.
        let styled: Vec<SwatchId> = style.and_then(|style| palette.style(style)).map_or(Vec::new(), |style| style.colors.keys().copied().collect());
        // Where the swatch in hand is among those of its palette, and where those are in all.
        let own: Vec<usize> = (0..palette.swatches.len())
            .filter(|&i| palette.swatch(in_hand).is_some_and(|held| palette.set_of(&palette.swatches[i]) == palette.set_of(held)))
            .collect();
        // The buttons act on the swatch in hand where it is one of the palette that is shown.
        let at = own.iter().position(|&i| palette.swatches[i].id == in_hand && palette.set_of(&palette.swatches[i]) == set);
        // The palettes, by their names: a click takes one in hand, and what is under the list
        // is that palette's.
        // A name is dragged to another's place in the list; a swatch let go on one goes into
        // that palette.
        let mut picked = None;
        let mut names: Vec<(iskra_model::SetId, egui::Rect)> = Vec::new();
        for listed in &palette.sets {
            let hint = "Take this palette in hand: its styles and swatches are shown below. Drag it to another place in the list; let a swatch go on it to put the swatch into it";
            let name = ui.add(egui::Button::selectable(listed.id == set, &listed.name).sense(egui::Sense::click_and_drag())).on_hover_text(hint);
            if name.clicked() {
                picked = Some(listed.id);
            }
            if name.drag_started() && palette.sets.len() > 1 {
                self.palettes.palette_drag = Some(listed.id);
            }
            names.push((listed.id, name.rect));
        }
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let under = pointer.and_then(|at| names.iter().find(|(_, rect)| rect.contains(at)).copied());
        let takes = |target: iskra_model::SetId| self.palettes.swatch_drag.is_some() || self.palettes.palette_drag.is_some_and(|dragged| dragged != target);
        if let Some((_, rect)) = under.filter(|(target, _)| takes(*target)) {
            ui.painter().rect_stroke(rect.expand(1.0), 3.0, egui::Stroke::new(2.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
        }
        if self.palettes.palette_drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
            let dragged = self.palettes.palette_drag.take();
            let to = under.and_then(|(target, _)| palette.sets.iter().position(|listed| listed.id == target));
            if let (Some(dragged), Some(to)) = (dragged, to)
                && palette.sets.get(to).is_some_and(|listed| listed.id != dragged)
            {
                self.run("palette.reorder", json!({ "palette": dragged.0, "to": to }));
            }
        }
        // The swatch dragged out of its squares, onto another palette's name.
        if let (Some(swatch), Some((target, _)), false) = (self.palettes.swatch_drag, under, ui.input(|i| i.pointer.any_down())) {
            self.palettes.swatch_drag = None;
            if palette.swatch(swatch).is_some_and(|held| palette.set_of(held) != target) {
                self.run("palette.set", json!({ "swatch": swatch.0, "palette": target.0 }));
            }
        }
        #[cfg(test)]
        {
            self.palettes.drawn.palettes = names;
        }
        self.palette_row(ui, &palette, set);
        ui.separator();
        // Styles recolour what follows the palette; a shot of plain colour alone has none.
        let styles_work = self.follows_palette();
        let why = "Everything in this shot is plain colour, which keeps the colours it was painted in: styles recolour swatch-linked and vector art alone";
        ui.add_enabled_ui(styles_work, |ui| self.style_list(ui, &palette, set, style)).response.on_disabled_hover_text(why);
        ui.separator();
        // The swatches' own row: a new one, the one in hand removed or moved, and their files.
        ui.horizontal(|ui| {
            if ui.button("New").on_hover_text(self.hint("A new swatch in the palette in hand, like the swatch in hand and after it", "palette.add")).clicked() {
                self.add_swatch();
            }
            if ui
                .add_enabled(palette.swatches.len() > 1 && at.is_some(), egui::Button::new("Remove"))
                .on_hover_text("Remove the swatch in hand. What is painted with it shows as a missing colour")
                .clicked()
            {
                self.remove_swatch();
            }
            for (title, hint, by) in [("↑", "Move the swatch in hand earlier in the palette", -1), ("↓", "Move the swatch in hand later in the palette", 1)]
            {
                let to = at.and_then(|at| at.checked_add_signed(by)).and_then(|to| own.get(to).copied());
                if ui.add_enabled(to.is_some(), egui::Button::new(title)).on_hover_text(hint).clicked() {
                    self.run("palette.move", json!({ "swatch": in_hand.0, "to": to }));
                }
            }
            ui.checkbox(&mut self.prefs.palette_names, "Names").on_hover_text("List the swatches with their names");
            ui.menu_button("File", |ui| {
                for id in ["palette.import", "palette.importInto", "palette.update", "palette.export", "palette.exportAll"] {
                    if let Some(command) = commands::command(id).filter(|command| ui.button(command.title()).clicked()) {
                        (command.run)(self, ui.ctx());
                    }
                }
                // The files of the project's own folder of palettes, each to bring in.
                let files = self.palette_files();
                if !files.is_empty() {
                    ui.separator();
                    ui.label("In the project's Palettes folder");
                }
                for file in files {
                    let name = file.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned());
                    if ui.button(name).on_hover_text("Bring this file in as a palette of its own").clicked() {
                        self.import_palette(&file, PaletteImport::New);
                    }
                }
            });
        });
        // The colour that is being picked shows on its swatch before it is in the project.
        let shown = |swatch: &iskra_model::Swatch| {
            let [r, g, b, a] = self.palettes.swatch_edit.filter(|(id, _)| *id == swatch.id).map_or(palette.color_in(&styles, swatch.id), |(_, color)| color);
            Color32::from_rgba_unmultiplied(r, g, b, a)
        };
        // A click on a swatch's square takes the swatch; a double click opens its colour under it.
        let (mut taken, mut opened, mut chips, mut names) = (None, None, Vec::new(), Vec::new());
        // The swatch whose square a drag began on, to be carried to another's place.
        let mut grabbed = None;
        // The name that is being typed in the list of names, and the one that was typed.
        let (mut rename, mut named) = (self.palettes.swatch_rename.take(), None);
        let chip = |ui: &mut egui::Ui, swatch: &iskra_model::Swatch| {
            let button = egui::Button::new("").fill(shown(swatch)).min_size(egui::vec2(22.0, 22.0)).selected(swatch.id == in_hand);
            // A click takes the swatch; a drag carries it to another's place.
            let chip = ui.add(button.sense(egui::Sense::click_and_drag()));
            // A gradient or a picture shows on it.
            paint_kind(ui.painter(), chip.rect.shrink(3.0), &palette.kind_in(&styles, swatch.id), &palette);
            // A protected swatch has a dot in its corner.
            if protected.contains(&swatch.id) {
                let at = chip.rect.right_top() + egui::vec2(-5.0, 5.0);
                ui.painter().circle(at, 3.0, Color32::WHITE, egui::Stroke::new(1.0, Color32::BLACK));
            }
            // One the style shown gives its own colour has a corner turned down.
            if styled.contains(&swatch.id) {
                let corner = chip.rect.left_bottom();
                let turned = vec![corner, corner + egui::vec2(0.0, -8.0), corner + egui::vec2(8.0, 0.0)];
                ui.painter().add(egui::Shape::convex_polygon(turned, Color32::WHITE, egui::Stroke::new(1.0, Color32::BLACK)));
            }
            let mut said = swatch.name.clone();
            if styled.contains(&swatch.id) {
                said.push_str(", the style's own colour");
            }
            if protected.contains(&swatch.id) {
                said.push_str(", protected");
            }
            chip.on_hover_text(said)
        };
        egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((ui.available_height() - 110.0).max(60.0)).show(ui, |ui| {
            // The swatches of the palette in hand.
            if self.prefs.palette_names {
                for swatch in palette.swatches_of(set) {
                    ui.horizontal(|ui| {
                        let square = chip(ui, swatch);
                        chips.push((swatch.id, square.rect));
                        if square.drag_started() {
                            grabbed = Some(swatch.id);
                        }
                        if square.clicked() {
                            taken = Some(swatch.id);
                        }
                        if square.double_clicked() {
                            opened = Some((swatch.id, square.rect.left_bottom()));
                        }
                        // The name: a click takes the swatch, and a click on the name of the
                        // swatch in hand opens the name to be typed over.
                        match &mut rename {
                            Some((renamed, typed, fresh)) if *renamed == swatch.id => {
                                let field = ui.add(egui::TextEdit::singleline(typed).desired_width(f32::INFINITY));
                                names.push((swatch.id, field.rect));
                                if std::mem::take(fresh) {
                                    // It opens selected whole, to be typed over.
                                    field.request_focus();
                                    let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
                                    let whole = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(typed.chars().count()));
                                    state.cursor.set_char_range(Some(whole));
                                    state.store(ui.ctx(), field.id);
                                } else if field.lost_focus() {
                                    // Enter or a click elsewhere keeps what was typed; Escape does not.
                                    let kept = !ui.input(|i| i.key_pressed(egui::Key::Escape)) && typed.trim() != swatch.name && !typed.trim().is_empty();
                                    named = kept.then(|| (swatch.id, typed.clone()));
                                    rename = None;
                                }
                            }
                            _ => {
                                let name = ui.selectable_label(swatch.id == in_hand, &swatch.name);
                                names.push((swatch.id, name.rect));
                                if name.clicked() && swatch.id == in_hand {
                                    rename = Some((swatch.id, swatch.name.clone(), true));
                                } else if name.clicked() {
                                    taken = Some(swatch.id);
                                }
                            }
                        }
                    });
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    for swatch in palette.swatches_of(set) {
                        let square = chip(ui, swatch);
                        chips.push((swatch.id, square.rect));
                        if square.drag_started() {
                            grabbed = Some(swatch.id);
                        }
                        if square.clicked() {
                            taken = Some(swatch.id);
                        }
                        if square.double_clicked() {
                            opened = Some((swatch.id, square.rect.left_bottom()));
                        }
                    }
                });
            }
        });
        if let Some(swatch) = taken {
            self.take_swatch(swatch);
        }
        // A name is typed for a swatch that is listed: not when the list is put away.
        self.palettes.swatch_rename = rename.filter(|(id, ..)| self.prefs.palette_names && names.iter().any(|(listed, _)| listed == id));
        if let Some((swatch, name)) = named {
            self.run("palette.set", json!({ "swatch": swatch.0, "name": name }));
        }
        #[cfg(test)]
        {
            self.palettes.drawn.names = names;
        }
        if let Some(set) = picked {
            self.palettes.palette_set = set;
        }
        if let Some((swatch, at)) = opened {
            self.palettes.swatch_popup = Some((swatch, at + egui::vec2(0.0, 4.0), true));
        }
        self.palettes.swatch_drag = grabbed.or(self.palettes.swatch_drag);
        if let Some(carried) = self.palettes.swatch_drag {
            // The square under the pointer is where it goes: it is marked, and when the
            // pointer is let go the swatch takes that place and the rest move along.
            let pointer = ui.input(|i| i.pointer.latest_pos());
            let over = pointer.and_then(|at| chips.iter().find(|(id, rect)| *id != carried && rect.contains(at)).copied());
            if let Some((_, rect)) = over {
                ui.painter().rect_stroke(rect.expand(2.0), 3.0, egui::Stroke::new(2.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.palettes.swatch_drag = None;
                let to = over.and_then(|(target, _)| palette.swatches.iter().position(|swatch| swatch.id == target));
                if let Some(to) = to {
                    self.run("palette.move", json!({ "swatch": carried.0, "to": to }));
                }
            }
        }
        #[cfg(test)]
        {
            self.palettes.drawn.chips = chips;
        }
        ui.separator();
        if let Some(swatch) = palette.swatch(in_hand) {
            // The swatch in hand is not among those shown when it is of another palette.
            let of = palette.set_of(swatch);
            if let Some(other) = palette.set(of).filter(|other| other.id != set) {
                ui.horizontal(|ui| {
                    let [r, g, b, a] = palette.color_in(&styles, swatch.id);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(r, g, b, a));
                    let said = format!("In hand: {}, of {}", swatch.name, other.name);
                    if ui.link(said).on_hover_text("The swatch in hand is of another palette than the one shown. A click shows its palette").clicked() {
                        self.palettes.palette_set = of;
                    }
                });
            }
            self.swatch_paint(ui, &palette, swatch);
        }
        self.swatch_use(ui, &palette);
        // The skins, which share the styles' names, at the foot.
        ui.separator();
        self.skin_list(ui);
        self.swatch_window(ui.ctx(), &palette, &styles);
    }

    /// The named palettes' own row, under their list: a new one, and the one in hand removed
    /// or named.
    fn palette_row(&mut self, ui: &mut egui::Ui, palette: &iskra_model::Palette, set: iskra_model::SetId) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("New Palette").on_hover_text(self.hint("A palette of its own beside the others: a character's, a location's", "palette.new")).clicked()
            {
                self.add_palette();
            }
            let Some(found) = palette.set(set) else { return };
            let hint = "Remove the palette in hand with its swatches. What is painted with them shows as missing colours";
            if ui.add_enabled(palette.sets.len() > 1, egui::Button::new("Remove Palette")).on_hover_text(hint).clicked() {
                self.run("palette.delete", json!({ "palette": set.0 }));
            }
            // Their order, where there is more than one.
            let at = palette.sets.iter().position(|listed| listed.id == set).filter(|_| palette.sets.len() > 1);
            let moves = [("↑", "Move the palette in hand earlier in the list", -1), ("↓", "Move the palette in hand later in the list", 1)];
            for (title, hint, by) in moves.into_iter().filter(|_| at.is_some()) {
                let to = at.and_then(|at| at.checked_add_signed(by)).filter(|to| *to < palette.sets.len());
                if ui.add_enabled(to.is_some(), egui::Button::new(title)).on_hover_text(hint).clicked() {
                    self.run("palette.reorder", json!({ "palette": set.0, "to": to }));
                }
            }
            let mut name = self.palettes.set_name.clone().filter(|(id, _)| *id == set).map_or(found.name.clone(), |(_, name)| name);
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).on_hover_text("The name of the palette in hand");
            if field.changed() {
                self.palettes.set_name = Some((set, name));
            }
            if field.lost_focus()
                && let Some((id, name)) = self.palettes.set_name.take()
                && name.trim() != found.name
                && !name.trim().is_empty()
            {
                self.run("palette.rename", json!({ "palette": id.0, "name": name }));
            }
        });
    }

    /// The window under a swatch's square that was clicked: its name, and its colour, picked
    /// by eye, set by its red, green, blue and alpha, or typed in hex. In a style of the
    /// palette it is the swatch's colour there. It closes at a click beside it, or Escape.
    fn swatch_window(&mut self, ctx: &egui::Context, palette: &iskra_model::Palette, styles: &[iskra_model::StyleId]) {
        let Some((id, at, fresh)) = self.palettes.swatch_popup else {
            (self.palettes.screen_pick, self.palettes.screen_pick_at) = (false, None);
            return;
        };
        let Some(swatch) = palette.swatch(id) else {
            self.palettes.swatch_popup = None;
            return;
        };
        // The style of the swatch's palette that the shot is shown in.
        let style = palette.style_among(styles, palette.set_of(swatch)).map(|style| style.id);
        // What it paints with, as it is being changed; a gradient's picker is of its stop.
        let own_kind = palette.kind_in(styles, id);
        let mut kind = self.palettes.swatch_kind_edit.clone().filter(|(edited, _)| *edited == id).map_or(own_kind.clone(), |(_, kind)| kind);
        if self.palettes.swatch_stop.0 != id {
            (self.palettes.swatch_stop, self.palettes.swatch_stop_drag) = ((id, 0), None);
        }
        let stop = match &kind {
            iskra_model::SwatchKind::Gradient(gradient) => Some(self.palettes.swatch_stop.1.min(gradient.stops.len().saturating_sub(1))),
            _ => None,
        };
        let solid = self.palettes.swatch_edit.filter(|(edited, _)| *edited == id).map_or(palette.color_in(styles, id), |(_, color)| color);
        let was = match (&kind, stop) {
            (iskra_model::SwatchKind::Gradient(gradient), Some(stop)) => gradient.stops[stop].color,
            _ => solid,
        };
        let mut color = was;
        // The eyedropper: the colour under a click anywhere in the window, read from a
        // picture of the window as it was drawn when it was clicked.
        if let Some(taken) = self.pick_from_screen(ctx) {
            color = taken;
        }
        let area = egui::Area::new(egui::Id::new("swatch colour")).order(egui::Order::Foreground).fixed_pos(at).constrain(true);
        let shown = area.show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(SWATCH_WINDOW_WIDTH);
                let mut name = self.palettes.swatch_name.clone().filter(|(named, _)| *named == id).map_or(swatch.name.clone(), |(_, name)| name);
                let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).on_hover_text("The swatch's name");
                if field.changed() {
                    self.palettes.swatch_name = Some((id, name));
                }
                if field.lost_focus()
                    && let Some((named, name)) = self.palettes.swatch_name.take()
                    && name.trim() != swatch.name
                    && !name.trim().is_empty()
                {
                    self.run("palette.set", json!({ "swatch": named.0, "name": name }));
                }
                // A picture has no picker.
                if !matches!(kind, iskra_model::SwatchKind::Texture(_)) {
                    // The eyedropper first, at the left of the colour in hex.
                    let dropping = self.palettes.screen_pick;
                    let mut toggled = false;
                    picker::picker(ui, &mut color, |ui| {
                        let tint = ui.visuals().text_color();
                        let dropper = egui::Button::image(icons::image("eyedropper", 16.0, tint)).selected(dropping);
                        let hint = "Take a colour from anywhere in the window: click on it. Click here again, or press Escape, to stop without one";
                        toggled = ui.add(dropper).on_hover_text(hint).clicked();
                    });
                    if toggled {
                        (self.palettes.screen_pick, self.palettes.screen_pick_at) = (!self.palettes.screen_pick, None);
                    }
                    // Each channel as a slider as wide as the window, with its number beside it.
                    let wide = (ui.available_width() - 72.0).max(60.0);
                    let narrow = std::mem::replace(&mut ui.spacing_mut().slider_width, wide);
                    for (channel, title) in color.iter_mut().zip(["R", "G", "B", "A"]) {
                        ui.add(egui::Slider::new(channel, 0..=255).text(title));
                    }
                    ui.spacing_mut().slider_width = narrow;
                }
                // A gradient's picked colour is its stop's: of the stop picked when it was
                // changed, before another is picked on the bar.
                if let (iskra_model::SwatchKind::Gradient(gradient), Some(stop)) = (&mut kind, stop)
                    && color != was
                    && let Some(stop) = gradient.stops.get_mut(stop)
                {
                    stop.color = color;
                }
                // The palette the swatch is in: another takes it, at its end, with its id.
                if palette.sets.len() > 1 {
                    let of = palette.set_of(swatch);
                    let mut to = of;
                    ui.horizontal(|ui| {
                        ui.label("Palette");
                        let named = palette.set(of).map_or("", |set| set.name.as_str());
                        let hint = "The palette the swatch is in. In another it keeps what it painted, and leaves the styles of this one";
                        egui::ComboBox::from_id_salt("swatch palette")
                            .selected_text(named)
                            .show_ui(ui, |ui| {
                                for set in &palette.sets {
                                    ui.selectable_value(&mut to, set.id, &set.name);
                                }
                            })
                            .response
                            .on_hover_text(hint);
                    });
                    if to != of {
                        self.move_swatch(id, to);
                    }
                }
                self.kind_part(ui, id, &mut kind, &mut color, palette);
                self.drift_part(ui, swatch, color);
                ui.separator();
                self.harmony_part(ui, id, color, palette.set_of(swatch));
            });
        });
        if kind != own_kind {
            self.palettes.swatch_kind_edit = Some((id, kind));
        } else if self.palettes.swatch_kind_edit.as_ref().is_some_and(|(edited, _)| *edited == id) {
            self.palettes.swatch_kind_edit = None;
        }
        if color != was && self.palettes.swatch_kind_edit.is_none() && stop.is_none() {
            self.palettes.swatch_edit = Some((id, color));
        }
        // A gradient or a picture is in the project once the pointer is let go; its stops in
        // their order then, the one picked still picked.
        if let Some((edited, changed)) =
            self.palettes.swatch_kind_edit.clone().filter(|_| !ctx.input(|i| i.pointer.any_down()) && self.palettes.swatch_stop_drag.is_none())
        {
            self.palettes.swatch_kind_edit = None;
            let changed = match changed {
                iskra_model::SwatchKind::Gradient(gradient) => {
                    let picked = gradient.stops.get(self.palettes.swatch_stop.1).copied();
                    let sorted = gradient.sorted();
                    if let Some(at) = picked.and_then(|picked| sorted.stops.iter().position(|stop| *stop == picked)) {
                        self.palettes.swatch_stop.1 = at;
                    }
                    iskra_model::SwatchKind::Gradient(sorted)
                }
                kind => kind,
            };
            // Made solid, with the colour it keeps, in the same step.
            let solid = self.palettes.swatch_edit.take_if(|(colored, _)| *colored == edited).map(|(_, color)| color);
            self.run("palette.set", json!({ "swatch": edited.0, "kind": changed, "color": solid, "style": style.map(|style| style.0) }));
        }
        // A colour is in the project once it is let go: one undo step for one pick.
        let held = ctx.input(|i| i.pointer.any_down());
        if let Some((edited, color)) = self.palettes.swatch_edit.filter(|_| !held) {
            self.palettes.swatch_edit = None;
            self.run("palette.set", json!({ "swatch": edited.0, "color": color, "style": style.map(|style| style.0) }));
        }
        // Escape puts the eyedropper down before it closes the window; a click to take a
        // colour leaves the window open.
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if self.palettes.screen_pick && escape {
            (self.palettes.screen_pick, self.palettes.screen_pick_at) = (false, None);
            return;
        }
        let away = !fresh && !self.palettes.screen_pick && (shown.response.clicked_elsewhere() || escape);
        self.palettes.swatch_popup = (!away).then_some((id, at, false));
    }

    /// The swatch window's choice of what the swatch paints with (plan §4.20): its colour, a
    /// gradient with the bar of its stops, whose picked stop `color` is, or a picture.
    /// How far a vector stroke's colour drifts from the swatch at most (the user's of
    /// 2026-11-04): its hue turned, its saturation and value moved, with the colour it drifts to
    /// beside them. In the project once the pointer is let go.
    fn drift_part(&mut self, ui: &mut egui::Ui, swatch: &iskra_model::Swatch, color: [u8; 4]) {
        let id = swatch.id;
        let own = swatch.drift.unwrap_or_default();
        let mut drift = self.palettes.swatch_drift_edit.filter(|(edited, _)| *edited == id).map_or(own, |(_, drift)| drift);
        let was = drift;
        egui::CollapsingHeader::new("Colour Drift").id_salt(("swatch drift", id.0)).default_open(swatch.drift.is_some()).show(ui, |ui| {
            if id.drifted(1) == id {
                ui.weak("Only the first 2046 swatches drift");
                return;
            }
            ui.horizontal(|ui| {
                let [r, g, b, a] = iskra_model::drifted(color, drift, 1.0);
                let (square, _) = ui.allocate_exact_size(egui::vec2(28.0, 18.0), egui::Sense::hover());
                ui.painter().rect_filled(square, 2.0, Color32::from_rgba_unmultiplied(r, g, b, a));
                ui.label("Drifts to").on_hover_text("The colour a vector stroke drifts to where its brush's drift is full");
            });
            let hint = "How far the colour drifts, where a vector brush's Colour Drift makes it: added to the swatch's colour, \
                        so another colour drifts as far";
            ui.add(egui::Slider::new(&mut drift[0], -180..=180).suffix("°").text("Hue")).on_hover_text(hint);
            ui.add(egui::Slider::new(&mut drift[1], -100..=100).suffix("%").text("Saturation")).on_hover_text(hint);
            ui.add(egui::Slider::new(&mut drift[2], -100..=100).suffix("%").text("Value")).on_hover_text(hint);
            if drift != [0; 3] && ui.small_button("None").on_hover_text("The colour does not drift").clicked() {
                drift = [0; 3];
            }
        });
        if drift != was {
            self.palettes.swatch_drift_edit = Some((id, drift));
        }
        let held = ui.ctx().input(|i| i.pointer.any_down());
        if let Some((edited, drift)) = self.palettes.swatch_drift_edit.filter(|(edited, _)| !held && *edited == id) {
            self.palettes.swatch_drift_edit = None;
            if drift != own {
                self.run("palette.set", json!({ "swatch": edited.0, "drift": drift }));
            }
        }
    }

    fn kind_part(&mut self, ui: &mut egui::Ui, id: SwatchId, kind: &mut iskra_model::SwatchKind, color: &mut [u8; 4], palette: &iskra_model::Palette) {
        use iskra_model::{Gradient, GradientShape, GradientStop, SwatchKind};
        #[derive(Clone, Copy, PartialEq)]
        enum Chosen {
            Solid,
            Gradient,
            Texture,
        }
        let texturing = self.palettes.swatch_texturing == Some(id);
        let was = match kind {
            SwatchKind::Solid if texturing => Chosen::Texture,
            SwatchKind::Solid => Chosen::Solid,
            SwatchKind::Gradient(_) => Chosen::Gradient,
            SwatchKind::Texture(_) => Chosen::Texture,
        };
        let mut chosen = was;
        let radios = ui.horizontal(|ui| {
            [
                ui.radio_value(&mut chosen, Chosen::Solid, "Solid").on_hover_text("One colour").rect,
                ui.radio_value(&mut chosen, Chosen::Gradient, "Gradient")
                    .on_hover_text("Colours that run into each other across each area painted with it")
                    .rect,
                ui.radio_value(&mut chosen, Chosen::Texture, "Texture").on_hover_text("A picture, laid over each area painted with it").rect,
            ]
        });
        #[cfg(test)]
        {
            self.palettes.drawn.kind = Some((radios.inner, None));
        }
        #[cfg(not(test))]
        let _ = radios;
        // Under the line, what the kind has to set.
        ui.separator();
        if chosen != was {
            self.palettes.swatch_texturing = None;
            match chosen {
                // A gradient keeps its picked colour; a picture its own.
                Chosen::Solid => {
                    let solid = if matches!(kind, SwatchKind::Texture(_)) { palette.color(id) } else { *color };
                    *kind = SwatchKind::Solid;
                    *color = solid;
                    self.palettes.swatch_edit = Some((id, solid));
                }
                // From the colour to the same, lighter.
                Chosen::Gradient => {
                    let lighter = [0, 1, 2, 3].map(|c| if c == 3 { color[3] } else { (u16::from(color[c]) + 255).div_ceil(2) as u8 });
                    let stops = vec![GradientStop { at: 0.0, color: *color }, GradientStop { at: 1.0, color: lighter }];
                    *kind = SwatchKind::Gradient(Gradient { shape: GradientShape::Linear, stops });
                    self.palettes.swatch_stop = (id, 0);
                }
                Chosen::Texture => self.palettes.swatch_texturing = Some(id),
            }
        }
        match kind {
            SwatchKind::Gradient(gradient) => {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut gradient.shape, GradientShape::Linear, "Linear").on_hover_text("Along a line from its start to its end");
                    ui.radio_value(&mut gradient.shape, GradientShape::Radial, "Radial").on_hover_text("Out from its middle");
                });
                let mut picked = self.palettes.swatch_stop.1.min(gradient.stops.len().saturating_sub(1));
                let was_picked = picked;
                let bar = stop_bar(ui, gradient, &mut picked, &mut self.palettes.swatch_stop_drag);
                #[cfg(test)]
                if let Some((_, drawn)) = &mut self.palettes.drawn.kind {
                    *drawn = Some(bar);
                }
                #[cfg(not(test))]
                let _ = bar;
                if picked != was_picked {
                    // The picker shows the stop picked from now on.
                    *color = gradient.stops[picked].color;
                }
                self.palettes.swatch_stop.1 = picked;
                ui.horizontal(|ui| {
                    ui.label("Place");
                    if let Some(stop) = gradient.stops.get_mut(picked) {
                        let mut percent = stop.at * 100.0;
                        let field = ui.add(egui::DragValue::new(&mut percent).range(0.0..=100.0).speed(0.5).suffix(" %").max_decimals(1));
                        if field.on_hover_text("Where the picked colour is along the gradient").changed() {
                            stop.at = percent / 100.0;
                        }
                    }
                });
            }
            SwatchKind::Texture(texture) => {
                if let Some(picture) = palette.pictures.get(&texture.media) {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 128.0), egui::Sense::hover());
                    paint_picture(ui.painter(), rect, picture);
                }
                let named = self.session.project().media(texture.media).map_or("(gone)".to_string(), |media| media.name.clone());
                ui.label(format!("Picture: {named}"));
                ui.horizontal(|ui| wrap_part(ui, texture));
                ui.horizontal(|ui| {
                    ui.label("Scale");
                    ui.add(egui::DragValue::new(&mut texture.scale).range(0.05..=20.0).speed(0.01).max_decimals(2))
                        .on_hover_text("How many of a drawing's pixels one of the picture's covers where it is fitted to an area");
                });
                self.choose_picture(ui, id, Some(texture));
            }
            SwatchKind::Solid if self.palettes.swatch_texturing == Some(id) => {
                ui.label("No picture yet");
                self.choose_picture(ui, id, None);
            }
            SwatchKind::Solid => {}
        }
        if !kind.is_solid() {
            let hint = "Take the Gradient/Texture tool, to see where this lies on an area of the drawing and move it";
            let place = ui.button("Place in Viewport").on_hover_text(hint);
            #[cfg(test)]
            {
                self.palettes.drawn.place = Some(place.rect);
            }
            if place.clicked() {
                self.tools.tool = Tool::Gradient;
            }
        }
    }

    /// *Choose Picture…*: one of the project's pictures, or a file brought in as media, for the
    /// swatch `id` to paint with, as `texture` does or tiled at its own size.
    fn choose_picture(&mut self, ui: &mut egui::Ui, id: SwatchId, texture: Option<&iskra_model::SwatchTexture>) {
        let pictures: Vec<(u64, String)> = self
            .session
            .project()
            .media
            .iter()
            .filter(|media| matches!(media.kind, iskra_model::MediaKind::Image { .. }))
            .map(|media| (media.id.0, media.name.clone()))
            .collect();
        let (tile, scale) = texture.map_or((true, 1.0), |texture| (texture.tile, texture.scale));
        let mut chosen = None;
        ui.menu_button("Choose Picture…", |ui| {
            for (media, name) in &pictures {
                if ui.button(name).clicked() {
                    chosen = Some(*media);
                }
            }
            if !pictures.is_empty() {
                ui.separator();
            }
            if ui.button("From File…").on_hover_text("Bring a picture in as media, and paint with it").clicked()
                && let Some(path) = dialogs::pick_picture("Choose a Picture for the Swatch")
            {
                chosen = self.run_for("media.import", json!({ "paths": [path] })).and_then(|made| made["media"][0].as_u64());
            }
        })
        .response
        .on_hover_text("The picture the swatch paints with");
        if let Some(media) = chosen {
            self.texture_swatch(id, media, tile, scale);
        }
    }

    /// Make the swatch `id` paint with the picture of media item `media`, tiled at its size.
    #[cfg(test)]
    pub(crate) fn choose_picture_for(&mut self, id: SwatchId, media: u64) {
        self.texture_swatch(id, media, true, 1.0);
    }

    /// Make the swatch `id` paint with the picture of media item `media`, in the style of its
    /// palette the shot in hand is shown in.
    fn texture_swatch(&mut self, id: SwatchId, media: u64, tile: bool, scale: f32) {
        self.palettes.swatch_texturing = None;
        let style = self.swatch_style(id);
        let kind = json!({ "kind": "texture", "media": media, "tile": tile, "scale": scale });
        self.run("palette.set", json!({ "swatch": id.0, "kind": kind, "style": style }));
    }

    /// The style of the swatch's palette that the shot in hand is shown in, by its id.
    pub(crate) fn swatch_style(&self, id: SwatchId) -> Option<u16> {
        let project = self.session.project();
        let palette = &project.palette;
        let styles = self.shot.and_then(|shot| project.shot(shot)).map_or(&[][..], |shot| &shot.styles);
        palette.swatch(id).and_then(|swatch| palette.style_among(styles, palette.set_of(swatch))).map(|style| style.id.0)
    }

    /// The swatch window's colours that go with the swatch's: a rule of the colour wheel, the
    /// five colours it gives, the swatch's first, and Add to Swatches for those picked.
    fn harmony_part(&mut self, ui: &mut egui::Ui, id: SwatchId, color: [u8; 4], set: iskra_model::SetId) {
        ui.horizontal(|ui| {
            for rule in harmony::Harmony::ALL {
                let hint = format!("{}: {}", rule.title(), rule.hint());
                if icons::button(ui, rule.icon(), self.palettes.harmony == rule, &hint).clicked() && self.palettes.harmony != rule {
                    (self.palettes.harmony, self.palettes.harmony_picked) = (rule, HARMONY_PICKED);
                }
            }
        });
        let five = self.palettes.harmony.of(color);
        let gap = ui.spacing().item_spacing.x;
        let side = ((ui.available_width() - gap * 4.0) / 5.0).max(16.0);
        let mut squares = [egui::Rect::NOTHING; 5];
        ui.horizontal(|ui| {
            for (at, colour) in five.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side * 0.375), egui::Sense::click());
                squares[at] = rect;
                let shown = Color32::from_rgba_unmultiplied(colour[0], colour[1], colour[2], colour[3]);
                ui.painter().rect_filled(rect, 3.0, shown);
                if self.palettes.harmony_picked[at] {
                    ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(2.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
                }
                let said = if at == 0 { "This swatch's colour".to_string() } else { format!("#{}", hex_of(*colour)) };
                if response.on_hover_text(format!("{said}. A click picks it to be added, or lets it go")).clicked() {
                    self.palettes.harmony_picked[at] = !self.palettes.harmony_picked[at];
                }
            }
        });
        let picked: Vec<[u8; 4]> = five.iter().zip(self.palettes.harmony_picked).filter(|(_, on)| *on).map(|(colour, _)| *colour).collect();
        let hint = "Add the picked colours to the palette as new swatches, after this one";
        let add = ui.add_enabled(!picked.is_empty(), egui::Button::new("Add to Swatches")).on_hover_text(hint);
        #[cfg(test)]
        {
            self.palettes.drawn.harmony = Some((squares, add.rect));
        }
        if add.clicked() {
            // Each put in just after the swatch, the last first, so that they come in order.
            let adds: Vec<Value> =
                picked.iter().rev().map(|colour| json!({ "id": "palette.add", "params": { "after": id.0, "palette": set.0, "color": colour } })).collect();
            self.run("edit.batch", json!({ "commands": adds, "title": "Add Colours to Swatches" }));
        }
    }

    /// While the swatch window's eyedropper is on: what the window shows is covered, so that
    /// a click takes a colour and does nothing else, and the pointer is the eyedropper. A
    /// click asks for a picture of the window; the colour under it is given when that comes.
    fn pick_from_screen(&mut self, ctx: &egui::Context) -> Option<[u8; 4]> {
        let screenshot = ctx.input(|i| {
            i.raw.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let taken = self.palettes.screen_pick_at.zip(screenshot).and_then(|(at, image)| {
            let points = ctx.pixels_per_point();
            let (x, y) = ((at.x * points) as usize, (at.y * points) as usize);
            let [width, height] = image.size;
            (x < width && y < height).then(|| image.pixels[y * width + x].to_srgba_unmultiplied())
        });
        // A colour taken puts the eyedropper down.
        if taken.is_some() {
            (self.palettes.screen_pick, self.palettes.screen_pick_at) = (false, None);
        }
        if !self.palettes.screen_pick {
            return taken;
        }
        let screen = ctx.content_rect();
        let (mut clicked, mut over) = (None, false);
        egui::Area::new(egui::Id::new("screen pick")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            let cover = ui.allocate_response(screen.size(), egui::Sense::click());
            clicked = cover.clicked().then(|| cover.interact_pointer_pos()).flatten();
            over = cover.hovered();
            if over {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
        });
        if let Some(at) = clicked {
            self.palettes.screen_pick_at = Some(at);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        } else if let Some(pointer) = ctx.pointer_hover_pos().filter(|_| over && self.palettes.screen_pick_at.is_none()) {
            // The eyedropper's tip is its bottom left corner, at the pointer. Not while the
            // window's picture is on its way, where it would be the colour taken.
            let side = 20.0;
            egui::Area::new(egui::Id::new("screen pick pointer"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(pointer - egui::vec2(0.0, side))
                .show(ctx, |ui| {
                    let tint = ui.visuals().strong_text_color();
                    ui.add(icons::image("eyedropper", side, tint));
                });
        }
        taken
    }

    /// What is done to the paint of the swatch in hand: protecting it, and giving it to
    /// another swatch.
    fn swatch_paint(&mut self, ui: &mut egui::Ui, palette: &iskra_model::Palette, swatch: &iskra_model::Swatch) {
        ui.horizontal_wrapped(|ui| {
            let mut protected = self.viewport.protect.contains(&swatch.id);
            let hint = "What is painted with this swatch is not painted over, erased or filled: lines stay clean under a brush";
            let why = self.swatch_only();
            let protect = ui.add_enabled(why.is_none(), egui::Checkbox::new(&mut protected, "Protect"));
            if protect.on_hover_text(self.hint(hint, "palette.protect")).on_disabled_hover_text(why.unwrap_or_default()).changed() {
                self.viewport.protect.retain(|id| *id != swatch.id);
                if protected {
                    self.viewport.protect.push(swatch.id);
                }
            }
            let hint = "Select what this swatch painted on the drawing that is shown, to move, scale, turn, cut or delete it with the Select tool";
            let select = ui.add_enabled(why.is_none(), egui::Button::new("Select"));
            if select.on_hover_text(self.hint(hint, "palette.select")).on_disabled_hover_text(why.unwrap_or_default()).clicked() {
                self.select_swatch();
            }
            ui.separator();
            // Plain colour keeps no swatch to give another: the recolour is greyed on it.
            ui.add_enabled_ui(why.is_none(), |ui| self.swatch_recolour(ui, palette, swatch)).response.on_disabled_hover_text(why.unwrap_or_default());
        });
    }

    /// Give the paint of the swatch in hand to another swatch, chosen with where.
    fn swatch_recolour(&mut self, ui: &mut egui::Ui, palette: &iskra_model::Palette, swatch: &iskra_model::Swatch) {
        const SCOPES: [&str; 6] =
            ["on this drawing", "on this layer", "in this shot", "in every shot", "in this shot, from its in point to its out point", "in what is selected"];
        ui.horizontal_wrapped(|ui| {
            let (to, scope) = &mut self.palettes.recolour;
            *to = to.filter(|to| *to != swatch.id && palette.swatch(*to).is_some());
            let chosen = to.and_then(|to| palette.swatch(to)).map_or("a swatch", |to| to.name.as_str());
            egui::ComboBox::from_id_salt("recolour to").selected_text(chosen).show_ui(ui, |ui| {
                for other in palette.swatches.iter().filter(|other| other.id != swatch.id) {
                    ui.selectable_value(to, Some(other.id), &other.name);
                }
            });
            egui::ComboBox::from_id_salt("recolour where").selected_text(SCOPES[*scope]).show_ui(ui, |ui| {
                for (index, title) in SCOPES.iter().enumerate() {
                    ui.selectable_value(scope, index, *title);
                }
            });
            let (to, scope) = (*to, *scope);
            let hint = "Give what is painted with the swatch in hand the chosen swatch instead";
            if ui.add_enabled(to.is_some(), egui::Button::new("Recolour")).on_hover_text(hint).clicked()
                && let Some(to) = to
            {
                self.recolour_paint(swatch.id, to, scope);
            }
        });
    }

    /// Give what `from` painted the swatch `to`: on the drawing shown (0), the layer drawn
    /// on (1), the shot (2), every shot (3), or the drawings the shot shows between its in
    /// and out points (4).
    pub(crate) fn recolour_paint(&mut self, from: SwatchId, to: SwatchId, scope: usize) {
        // In what the Select tool has selected (5): of that, what `from` painted.
        if scope == 5 {
            let Some(mut selected) = self.selection() else {
                self.error = Some("Nothing is selected to recolour in: select with the Select tool first.".to_string());
                return;
            };
            (selected["swatch"], selected["to"]) = (json!(from.0), json!(to.0));
            self.run("drawing.recolourSelection", selected);
            return;
        }
        let (layer, shot) = (self.layer.map(|layer| layer.0), self.shot().map(|shot| shot.id.0));
        let mut params = json!({ "from": from.0, "to": to.0 });
        match scope {
            0 => (params["layer"], params["frame"]) = (json!(layer), json!(self.tools.frame)),
            1 => params["layer"] = json!(layer),
            2 => params["shot"] = json!(shot),
            4 => {
                let played = self.shot().map(Shot::played).map(|(first, after)| [first, after.saturating_sub(1).max(first)]);
                (params["shot"], params["frames"]) = (json!(shot), json!(played));
            }
            _ => params["all"] = json!(true),
        }
        if scope < 2 && layer.is_none() {
            self.error = Some("Select a layer to recolour on.".to_string());
            return;
        }
        if let Some(done) = self.run_for("drawing.recolour", params) {
            let unread = done["unread"].as_array().map_or(0, Vec::len);
            if unread > 0 {
                self.error = Some(format!("{unread} shots are not open and were not recoloured."));
            }
        }
    }

    /// Which swatches are not used, and which are used and missing, when asked.
    fn swatch_use(&mut self, ui: &mut egui::Ui, palette: &iskra_model::Palette) {
        // What was said is of the project as it was.
        self.palettes.swatch_use = self.palettes.swatch_use.take().filter(|(of, _)| Arc::ptr_eq(of, self.session.project()));
        if ui.button("Check Use").on_hover_text("Which swatches nothing is painted with, and which colours drawings use that the palette lacks").clicked()
            && let Some(said) = self.run_for("palette.usage", Value::Null)
        {
            self.palettes.swatch_use = Some((self.session.project().clone(), said));
        }
        let Some((_, said)) = &self.palettes.swatch_use else { return };
        let ids = |key: &str| said[key].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|id| SwatchId(id as u16)).collect::<Vec<_>>();
        let (unused, missing) = (ids("unused"), ids("missing"));
        let names: Vec<&str> = unused.iter().filter_map(|id| palette.swatch(*id)).map(|swatch| swatch.name.as_str()).collect();
        ui.label(if names.is_empty() { "Every swatch is used.".to_string() } else { format!("Not used: {}.", names.join(", ")) });
        let hint = "Remove every swatch nothing is painted with, in any shot, open or not. A palette keeps its first";
        if !names.is_empty() && ui.button("Remove Unused").on_hover_text(hint).clicked() {
            self.remove_unused_swatches();
            return;
        }
        if !missing.is_empty() {
            let said = format!("{} missing: drawings are painted with colours the palette has no swatch for. They show magenta.", missing.len());
            ui.colored_label(ui.visuals().warn_fg_color, said);
            let in_hand = self.tools.swatch;
            if ui
                .button("Give Them the Swatch in Hand")
                .on_hover_text("What is painted with a missing colour is painted with the swatch in hand instead")
                .clicked()
            {
                for from in missing {
                    self.recolour_paint(from, in_hand, 3);
                }
            }
        }
    }
}

/// The bar of a gradient's stops in the swatch window: the gradient over a checker, and under
/// it a mark for each stop, the `picked` one marked out. A click on the bar adds a stop of the
/// colour there; a mark is dragged along to move its stop, and off the bar to take it away,
/// while it has more than two. `dragged` is the stop being dragged.
fn stop_bar(ui: &mut egui::Ui, gradient: &mut iskra_model::Gradient, picked: &mut usize, dragged: &mut Option<usize>) -> egui::Rect {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click_and_drag());
    let bar = egui::Rect::from_min_max(rect.min + egui::vec2(6.0, 0.0), egui::pos2(rect.max.x - 6.0, rect.min.y + 18.0));
    let painter = ui.painter_at(rect.expand(2.0));
    paint_gradient(&painter, bar, gradient);
    let x_of = |at: f32| bar.left() + at.clamp(0.0, 1.0) * bar.width();
    let at_of = |x: f32| ((x - bar.left()) / bar.width()).clamp(0.0, 1.0);
    let pointer = response.interact_pointer_pos();
    // Dragged well below the bar, a stop is let go, if two are left.
    let off = |pointer: Option<egui::Pos2>| pointer.is_some_and(|at| at.y > rect.bottom() + 24.0);
    if response.drag_started()
        && let Some(at) = pointer
    {
        let near = gradient.stops.iter().enumerate().map(|(i, stop)| (i, (x_of(stop.at) - at.x).abs())).filter(|(_, apart)| *apart < 7.0);
        *dragged = near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
        if let Some(i) = *dragged {
            *picked = i;
        }
    }
    if let (Some(i), Some(at)) = (*dragged, pointer)
        && let Some(stop) = gradient.stops.get_mut(i)
    {
        stop.at = at_of(at.x);
    }
    if response.drag_stopped() {
        if let Some(i) = dragged.take()
            && off(pointer.or(ui.input(|i| i.pointer.latest_pos())))
            && gradient.stops.len() > 2
        {
            gradient.stops.remove(i);
            *picked = picked.saturating_sub(usize::from(*picked >= i)).min(gradient.stops.len() - 1);
        }
    } else if response.clicked()
        && let Some(at) = pointer
    {
        let hit = gradient.stops.iter().position(|stop| (x_of(stop.at) - at.x).abs() < 7.0);
        match hit {
            Some(i) => *picked = i,
            None => {
                let t = at_of(at.x);
                gradient.stops.push(iskra_model::GradientStop { at: t, color: gradient.color_at(t, false) });
                *picked = gradient.stops.len() - 1;
            }
        }
    }
    let hidden = dragged.filter(|_| off(ui.input(|i| i.pointer.latest_pos())));
    let mark = ui.visuals().selection.stroke.color;
    for (i, stop) in gradient.stops.iter().enumerate().filter(|(i, _)| Some(*i) != hidden) {
        let x = x_of(stop.at);
        let tip = egui::pos2(x, bar.bottom() + 1.0);
        let points = vec![tip, egui::pos2(x + 6.0, bar.bottom() + 12.0), egui::pos2(x - 6.0, bar.bottom() + 12.0)];
        let [r, g, b, _] = stop.color;
        let edge = if i == *picked { egui::Stroke::new(2.0, mark) } else { egui::Stroke::new(1.0, Color32::WHITE) };
        painter.add(egui::Shape::convex_polygon(points, Color32::from_rgb(r, g, b), edge));
    }
    response.on_hover_text("Click to add a colour; drag a mark to move it, or down off the bar to take it away");
    bar
}

/// A grey checker over `rect`, as under what is see-through.
pub(crate) fn paint_checker(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, 0.0, Color32::from_gray(200));
    let side = 6.0;
    let (across, down) = ((rect.width() / side).ceil() as i32, (rect.height() / side).ceil() as i32);
    for j in 0..down {
        for i in (0..across).filter(|i| (i + j) % 2 == 0) {
            let min = rect.min + egui::vec2(i as f32 * side, j as f32 * side);
            painter.rect_filled(egui::Rect::from_min_max(min, (min + egui::vec2(side, side)).min(rect.max)), 0.0, Color32::from_gray(150));
        }
    }
}

/// A gradient's colours across `rect`, from left to right, over a checker.
fn paint_gradient(painter: &egui::Painter, rect: egui::Rect, gradient: &iskra_model::Gradient) {
    paint_checker(painter, rect);
    let slices = (rect.width() / 2.0).ceil().max(1.0) as usize;
    for i in 0..slices {
        let (a, b) = (i as f32 / slices as f32, (i + 1) as f32 / slices as f32);
        let [r, g, bl, al] = gradient.color_at((a + b) / 2.0, false);
        let part = egui::Rect::from_min_max(egui::pos2(rect.left() + a * rect.width(), rect.top()), egui::pos2(rect.left() + b * rect.width(), rect.bottom()));
        painter.rect_filled(part, 0.0, Color32::from_rgba_unmultiplied(r, g, bl, al));
    }
}

/// A picture over `rect`, drawn as squares of its colours a few points across, tiled.
fn paint_picture(painter: &egui::Painter, rect: egui::Rect, picture: &iskra_model::Picture) {
    paint_checker(painter, rect);
    let side = 4.0;
    let (across, down) = ((rect.width() / side).ceil() as usize, (rect.height() / side).ceil() as usize);
    // Each square's colour is the picture's at its middle, the picture shown as tall as `rect`.
    let per = picture.height.max(1) as f32 / rect.height();
    for j in 0..down {
        for i in 0..across {
            let [r, g, b, a] = picture.sample((i as f32 + 0.5) * side * per, (j as f32 + 0.5) * side * per, true);
            let min = rect.min + egui::vec2(i as f32 * side, j as f32 * side);
            painter.rect_filled(egui::Rect::from_min_max(min, (min + egui::vec2(side, side)).min(rect.max)), 0.0, Color32::from_rgba_unmultiplied(r, g, b, a));
        }
    }
}

/// What a swatch paints with, over `rect`: its gradient or its picture; nothing for a colour.
fn paint_kind(painter: &egui::Painter, rect: egui::Rect, kind: &iskra_model::SwatchKind, palette: &iskra_model::Palette) {
    match kind {
        iskra_model::SwatchKind::Gradient(gradient) => paint_gradient(painter, rect, gradient),
        iskra_model::SwatchKind::Texture(texture) => {
            if let Some(picture) = palette.pictures.get(&texture.media) {
                paint_picture(painter, rect, picture);
            }
        }
        iskra_model::SwatchKind::Solid => {}
    }
}

/// How a texture swatch's picture covers an area past its edges: repeated, its edges drawn
/// out, or shown once with the rest in the swatch's colour.
pub(crate) fn wrap_part(ui: &mut egui::Ui, texture: &mut iskra_model::SwatchTexture) {
    let mut wrap = (texture.tile, texture.once && !texture.tile);
    let ways = [
        ((true, false), "Repeat", "Repeat the picture across the area, as tiles"),
        ((false, false), "Edges", "The picture once, its edges drawn out past it across the area"),
        ((false, true), "Once", "The picture once, at its size; the rest of the area in the swatch's colour"),
    ];
    for (way, title, hint) in ways {
        ui.selectable_value(&mut wrap, way, title).on_hover_text(hint);
    }
    (texture.tile, texture.once) = wrap;
}

/// A colour as hex, as it is typed: `af4dbd`, with its alpha after it where it has any
/// transparency.
pub(crate) fn hex_of(color: [u8; 4]) -> String {
    let [r, g, b, a] = color;
    if a == 255 { format!("{r:02x}{g:02x}{b:02x}") } else { format!("{r:02x}{g:02x}{b:02x}{a:02x}") }
}

/// The colour that hex says: six digits, or eight with the alpha, or three as shorthand, with
/// or without a `#` before them.
pub(crate) fn color_of_hex(hex: &str) -> Option<[u8; 4]> {
    let digits: Vec<u8> = hex.trim().trim_start_matches('#').chars().map(|digit| digit.to_digit(16).map(|value| value as u8)).collect::<Option<_>>()?;
    let pair = |at: usize| digits[at] * 16 + digits[at + 1];
    match digits.len() {
        3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17, 255]),
        6 => Some([pair(0), pair(2), pair(4), 255]),
        8 => Some([pair(0), pair(2), pair(4), pair(6)]),
        _ => None,
    }
}
