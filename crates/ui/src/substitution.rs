//! The drawing substitution picker (plan §4.13): every drawing of the selected layer as a
//! thumbnail. Clicking one shows it on the current frame, which is how a mouth is given its
//! shapes along a line of dialogue, or a hand another pose. A thumbnail's menu renames the
//! drawing or deletes it. With the bar's *Reorder* on, the thumbnails are dragged into
//! another order, which the layer takes when it is switched off.
//!
//! Drawings are selected by a drag around them, or Shift- and Ctrl-clicks (⌘ on a Mac), and
//! put in a group from the menu (POSES.md §4.23.8 step 10). The bar's *Groups* has a tab for
//! each group of the layer after *All*: one chosen shows only its drawings, in its own order,
//! which *Reorder* then changes. Selected drawings dragged onto a tab go into its group, onto
//! *All* out of theirs. A slow second click on the tab chosen types it a new name.
//!
//! The thumbnails are framed alike, around everything painted on any of the layer's drawings,
//! so the shapes can be told apart by where they are as well as by what they are.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, vec2};
use iskra_drawing::{Drawing, Rect as PixelRect};
use iskra_model::{DrawingId, Layer, LayerId, Palette};

use crate::theme::Theme;

/// The side of a thumbnail's picture, in points and in pixels.
const SIDE: usize = 64;

/// The picture of one drawing under one palette in one framing. It holds the drawing and the
/// palette so that their addresses, which are in the key, can't be reused while it lives.
struct Thumb {
    texture: TextureHandle,
    used: bool,
    _drawing: Arc<Drawing>,
    _palette: Arc<Palette>,
}

/// What was clicked in the picker.
#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    Drawing(DrawingId),
    /// The tile after the drawings: a new empty drawing on the frame.
    New,
    /// A drawing given a new name, typed under its thumbnail.
    Rename(DrawingId, String),
    /// The drawings selected, deleted by a thumbnail's menu.
    Delete(Vec<DrawingId>),
    /// The drawings of a layer, every one, in the order they were dragged into.
    Reorder(LayerId, Vec<DrawingId>),
    /// Drawings put in a new group, to be named on its tab.
    Group(Vec<DrawingId>),
    /// Drawings put in the group named, dropped on its tab.
    AddToGroup(String, Vec<DrawingId>),
    /// Drawings taken out of their groups.
    Ungroup(Vec<DrawingId>),
    /// A group given a new name: the old one, the new one.
    RenameGroup(String, String),
    DeleteGroup(String),
    /// The drawings of a layer's group, every one, in the order they were dragged into.
    ReorderGroup(LayerId, String, Vec<DrawingId>),
}

/// Between a first click on a group's tab and a second that types it a new name: slower than
/// a double click, and not so slow that it is another click.
const SLOW_SECOND_CLICK: std::ops::RangeInclusive<f64> = 0.35..=1.5;

/// The order the drawings of a layer are being dragged into, while *Reorder* is on.
struct Reordering {
    layer: LayerId,
    /// The group whose order it is, or the layer's.
    group: Option<String>,
    order: Vec<DrawingId>,
    /// The drawing held by the pointer.
    dragged: Option<DrawingId>,
}

#[derive(Default)]
pub struct Substitution {
    thumbs: HashMap<(usize, usize, [i32; 4]), Thumb>,
    /// The drawing whose name is being typed under its thumbnail, and the name so far.
    renaming: Option<(DrawingId, String)>,
    /// The bar's *Reorder*: whether the thumbnails are dragged into another order.
    pub reorder: bool,
    reordering: Option<Reordering>,
    /// The group each layer is shown in, by name: a layer not here shows all its drawings.
    shown: HashMap<LayerId, String>,
    /// The drawings selected, of the layer named, and the one a Shift-click goes from.
    selected: Vec<DrawingId>,
    selected_of: Option<LayerId>,
    anchor: Option<DrawingId>,
    /// A drag around drawings to select them: where it began, and what was selected before
    /// it with Shift or Ctrl held, which it adds to.
    band: Option<(Pos2, Vec<DrawingId>)>,
    /// The selected drawings dragged towards a group's tab.
    carrying: bool,
    /// The drawings in the order they were last shown in.
    order: Vec<DrawingId>,
    /// The group tabs, *All* as `None`, where they were last seen in the bar, which scrolls:
    /// what selected drawings are dropped on.
    pub tabs: Vec<(Option<String>, Rect)>,
    /// The group whose name is being typed on its tab, and the name so far.
    naming: Option<(String, String)>,
    /// The last click on a group's tab, and when, for a slow second click.
    tab_click: Option<(String, f64)>,
    /// Where each drawing's thumbnail was drawn, and the tile for a new one.
    #[cfg(test)]
    pub drawn: Vec<(DrawingId, Rect)>,
    #[cfg(test)]
    pub new_tile: Option<Rect>,
    /// The drawings marked as having no variant in the skin shown.
    #[cfg(test)]
    pub day_marked: Vec<DrawingId>,
    /// Where each button of a thumbnail's menu was drawn, while it is open.
    #[cfg(test)]
    pub menu: Vec<(&'static str, Rect)>,
}

impl Substitution {
    /// Show the drawings of `layer`, the one in `exposed` marked, and with a mark in a corner
    /// those of `day_only`: the drawings the skin shown has no variant of, which show as they
    /// are. `advance` is how many frames a picked drawing shows for before the playhead moves
    /// on, 0 for staying on the frame. Returns the drawing that was clicked, or the tile for a
    /// new one.
    /// The bar's *Hold For*: how many frames a drawing clicked is shown for, the playhead moved
    /// on by as many.
    pub fn advance(ui: &mut egui::Ui, advance: &mut u32) {
        let hint = "After a click, show the drawing for this many frames and move the playhead on by as many: \
                    one click a mouth shape along a line of dialogue. At 0 the playhead stays, and the drawing takes the place of the one held here";
        ui.add(egui::DragValue::new(advance).range(0..=24).prefix("hold for ")).on_hover_text(hint);
    }

    /// The bar's *Reorder*: on, the thumbnails are dragged into another order; switched off,
    /// the layer takes it.
    pub fn reorder_toggle(&mut self, ui: &mut egui::Ui) {
        let hint = "Drag the drawings into another order: the order they are shown in here and cycled through on a frame. \
                    Switch it off to keep the new order";
        if ui.selectable_label(self.reorder, "Reorder").on_hover_text(hint).clicked() {
            self.reorder = !self.reorder;
        }
    }

    /// A drawing's name is being typed under its thumbnail.
    #[cfg(test)]
    pub fn is_renaming(&self) -> bool {
        self.renaming.is_some()
    }

    /// The group `layer` is shown in, if it is shown in one it has.
    pub fn group_shown<'a>(&self, layer: &'a Layer) -> Option<&'a iskra_model::DrawingGroup> {
        self.shown.get(&layer.id).and_then(|name| layer.group(name))
    }

    /// Show `layer`'s drawings of the group `name` alone, as a click on its tab does.
    pub fn show_group(&mut self, layer: LayerId, name: &str) {
        self.shown.insert(layer, name.to_string());
    }

    /// Show every drawing of `layer`, as *All* does.
    #[cfg(test)]
    pub fn show_all(&mut self, layer: LayerId) {
        self.shown.remove(&layer);
    }

    /// A group was made: its tab is ready for its name to be typed.
    pub fn name_new_group(&mut self, name: &str) {
        self.naming = Some((name.to_string(), name.to_string()));
    }

    /// A group of `layer` was renamed: if it was shown, it is shown under its new name.
    pub fn group_renamed(&mut self, layer: LayerId, from: &str, to: &str) {
        if let Some(shown) = self.shown.get_mut(&layer).filter(|shown| *shown == from) {
            *shown = to.to_string();
        }
    }

    /// The selection, in the order the drawings are shown in.
    fn selection(&self) -> Vec<DrawingId> {
        self.order.iter().copied().filter(|id| self.selected.contains(id)).collect()
    }

    /// The bar's *Groups*: *All*, then a tab for each of the layer's groups. A click shows
    /// the drawings of one; a slow second click on the one shown types it a new name.
    pub fn groups_bar(&mut self, ui: &mut egui::Ui, layer: Option<&Layer>) -> Option<Picked> {
        let theme = Theme::of(ui.ctx());
        self.tabs.clear();
        let layer = layer?;
        let shown = self.group_shown(layer).map(|group| group.name.clone());
        let pointer = ui.ctx().pointer_latest_pos();
        let mut picked = None;
        // While selected drawings are carried, the tab under the pointer is lit.
        let lit = |rect: Rect| self.carrying && pointer.is_some_and(|at| rect.contains(at));
        let all =
            ui.selectable_label(shown.is_none(), "All").on_hover_text("Show every drawing of the layer. Drop drawings here to take them out of their groups");
        if lit(all.rect) {
            ui.painter().rect_stroke(all.rect, 4.0, Stroke::new(2.0, theme.accent), egui::StrokeKind::Inside);
        }
        if all.clicked() {
            self.shown.remove(&layer.id);
            self.tab_click = None;
        }
        self.tabs.push((None, all.rect.intersect(ui.clip_rect())));
        for group in &layer.groups {
            if let Some((_, text)) = self.naming.as_mut().filter(|(named, _)| *named == group.name) {
                let width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.clone(), egui::FontId::proportional(13.0), theme.text).size().x);
                let mut field = egui::TextEdit::singleline(text).desired_width(width.max(40.0) + 12.0).show(ui);
                let edit = field.response.clone();
                // Just opened, the whole name is selected and the field has the keys.
                if !edit.has_focus() && !edit.lost_focus() {
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                    field.state.cursor.set_char_range(Some(all));
                    field.state.store(ui.ctx(), edit.id);
                }
                if edit.lost_focus() {
                    // Enter, or a click elsewhere, keeps the name; Escape, or the same name, not.
                    let keep = !ui.input(|i| i.key_pressed(egui::Key::Escape)) && text.trim() != group.name && !text.trim().is_empty();
                    if let Some((_, text)) = self.naming.take().filter(|_| keep) {
                        picked = Some(Picked::RenameGroup(group.name.clone(), text.trim().to_string()));
                    }
                } else {
                    crate::form::keep_focus(&edit);
                }
                self.tabs.push((Some(group.name.clone()), edit.rect.intersect(ui.clip_rect())));
                continue;
            }
            let on = shown.as_deref() == Some(group.name.as_str());
            let count = group.drawings.len();
            let hint = format!(
                "Show the {count} {} of {}, in its order. Click again, slowly, to rename it. Drop drawings here to put them in it",
                if count == 1 { "drawing" } else { "drawings" },
                group.name
            );
            let tab = ui.selectable_label(on, &group.name).on_hover_text(hint);
            if lit(tab.rect) {
                ui.painter().rect_stroke(tab.rect, 4.0, Stroke::new(2.0, theme.accent), egui::StrokeKind::Inside);
            }
            if tab.clicked() {
                let now = ui.input(|i| i.time);
                let slow = matches!(&self.tab_click, Some((name, then)) if *name == group.name && SLOW_SECOND_CLICK.contains(&(now - then)));
                if on && slow {
                    self.naming = Some((group.name.clone(), group.name.clone()));
                    self.tab_click = None;
                } else {
                    self.shown.insert(layer.id, group.name.clone());
                    self.tab_click = Some((group.name.clone(), now));
                }
            }
            tab.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    self.naming = Some((group.name.clone(), group.name.clone()));
                    ui.close();
                }
                if ui.button("Delete").on_hover_text("Its drawings stay in the layer, in no group").clicked() {
                    picked = Some(Picked::DeleteGroup(group.name.clone()));
                    ui.close();
                }
            });
            self.tabs.push((Some(group.name.clone()), tab.rect.intersect(ui.clip_rect())));
        }
        // A group that is gone is no longer named.
        if self.naming.as_ref().is_some_and(|(named, _)| layer.group(named).is_none()) {
            self.naming = None;
        }
        picked
    }

    /// The order being dragged into when *Reorder* was switched off, or the layer shown is
    /// another: what the layer is to take, if it is not the order it has.
    fn reordered(&mut self, layer: &Layer) -> Option<Picked> {
        let group = self.group_shown(layer).map(|group| group.name.clone());
        let ended = self.reordering.as_ref().is_some_and(|reordering| !self.reorder || reordering.layer != layer.id || reordering.group != group);
        if !ended {
            return None;
        }
        let Reordering { layer: of, group, order, .. } = self.reordering.take()?;
        // Another layer's order is taken as it is: the command turns it down if it no longer fits.
        let had: Vec<DrawingId> = match &group {
            Some(name) => layer.group(name).map(|group| group.drawings.clone()).unwrap_or_default(),
            None => layer.drawings.iter().map(|entry| entry.id).collect(),
        };
        if of == layer.id && order == had {
            return None;
        }
        Some(match group {
            Some(group) => Picked::ReorderGroup(of, group, order),
            None => Picked::Reorder(of, order),
        })
    }

    pub fn show(&mut self, ui: &mut egui::Ui, layer: &Layer, palette: &Arc<Palette>, exposed: Option<DrawingId>, day_only: &[DrawingId]) -> Option<Picked> {
        let theme = Theme::of(ui.ctx());
        ui.strong(&layer.name);
        let frame = layer.drawings.iter().fold(PixelRect::EMPTY, |all, entry| all.union(&entry.drawing.bounds()));
        let mut clicked = self.reordered(layer);
        // The drawings of the group shown, in its order, or all of them.
        let group = self.group_shown(layer);
        let of_view: Vec<DrawingId> = match group {
            Some(group) => group.drawings.iter().copied().filter(|id| layer.drawing(*id).is_some()).collect(),
            None => layer.drawings.iter().map(|entry| entry.id).collect(),
        };
        // Reordering: the order dragged into so far, with the drawings made or deleted since
        // it began taken in or left out.
        if self.reorder {
            self.renaming = None;
            let group = group.map(|group| group.name.clone());
            let reordering = self.reordering.get_or_insert_with(|| Reordering { layer: layer.id, group, order: Vec::new(), dragged: None });
            reordering.order.retain(|id| of_view.contains(id));
            for id in &of_view {
                if !reordering.order.contains(id) {
                    reordering.order.push(*id);
                }
            }
        }
        let order: Vec<&iskra_model::PoolDrawing> = match &self.reordering {
            Some(reordering) => reordering.order.iter().filter_map(|id| layer.drawing(*id)).collect(),
            None => of_view.iter().filter_map(|id| layer.drawing(*id)).collect(),
        };
        // The selection is of the layer shown, and of what it shows.
        if self.selected_of != Some(layer.id) {
            (self.selected, self.anchor, self.band, self.carrying) = (Vec::new(), None, None, false);
            self.selected_of = Some(layer.id);
        }
        self.order = order.iter().map(|entry| entry.id).collect();
        let shown_ids = self.order.clone();
        self.selected.retain(|id| shown_ids.contains(id));
        if self.reorder {
            (self.band, self.carrying) = (None, false);
        }
        let held = ui.input(|i| i.pointer.any_down());
        let (shift, command) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        // Behind the thumbnails: a click clears the selection, a drag selects what it goes round.
        let back = ui.interact(ui.available_rect_before_wrap(), ui.id().with("behind the drawings"), Sense::click_and_drag());
        if !self.reorder {
            if back.clicked() && !shift && !command {
                self.selected.clear();
            }
            if back.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
                self.band = Some((from, if shift || command { self.selected.clone() } else { Vec::new() }));
            }
        }
        // Let go anywhere, nothing is held.
        if let Some(reordering) = self.reordering.as_mut().filter(|_| !ui.input(|i| i.pointer.any_down())) {
            reordering.dragged = None;
        }
        let dragged = self.reordering.as_ref().and_then(|reordering| reordering.dragged);
        let mut tiles = Vec::new();
        #[cfg(test)]
        {
            self.drawn.clear();
            self.day_marked.clear();
            self.new_tile = None;
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for entry in order {
                    let key = (Arc::as_ptr(&entry.drawing) as usize, Arc::as_ptr(palette) as usize, [frame.x0, frame.y0, frame.x1, frame.y1]);
                    let thumb = self.thumbs.entry(key).or_insert_with(|| Thumb {
                        texture: ui.ctx().load_texture("thumbnail", picture(&entry.drawing, palette, frame), TextureOptions::LINEAR),
                        used: false,
                        _drawing: entry.drawing.clone(),
                        _palette: palette.clone(),
                    });
                    thumb.used = true;
                    let sense = if self.reorder { Sense::drag() } else { Sense::click_and_drag() };
                    // The drawing's own id, so a drag stays with it when it is moved in the order.
                    let (rect, _) = ui.allocate_exact_size(vec2(SIDE as f32 + 6.0, SIDE as f32 + 20.0), Sense::hover());
                    let response = ui.interact(rect, ui.id().with(("drawing", entry.id.0)), sense);
                    let paper = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(SIDE as f32, SIDE as f32));
                    #[cfg(test)]
                    self.drawn.push((entry.id, rect));
                    tiles.push((entry.id, rect));
                    let showing = exposed == Some(entry.id);
                    let selected = self.selected.contains(&entry.id);
                    if showing || selected || response.hovered() {
                        let fill = match (showing, selected) {
                            (true, _) => theme.accent.gamma_multiply(0.35),
                            (false, true) => theme.accent.gamma_multiply(0.2),
                            _ => theme.surface_raised,
                        };
                        ui.painter().rect_filled(rect, 4.0, fill);
                    }
                    if selected {
                        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.5, theme.accent), egui::StrokeKind::Inside);
                    }
                    if dragged == Some(entry.id) {
                        ui.painter().rect_stroke(rect, 4.0, Stroke::new(2.0, theme.accent), egui::StrokeKind::Inside);
                    }
                    // Paper, so that a drawing looks as it does in the viewport in either theme.
                    ui.painter().rect(paper, 0.0, Color32::WHITE, Stroke::new(1.0, theme.border), egui::StrokeKind::Outside);
                    ui.painter().image(thumb.texture.id(), paper, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    let day = day_only.contains(&entry.id);
                    #[cfg(test)]
                    if day {
                        self.day_marked.push(entry.id);
                    }
                    if day {
                        ui.painter().circle_filled(paper.right_top() + vec2(-6.0, 6.0), 4.0, theme.text_muted);
                    }
                    let strip = Rect::from_min_max(egui::pos2(rect.left(), paper.bottom() + 1.0), rect.max);
                    if let Some((_, text)) = self.renaming.as_mut().filter(|(renamed, _)| *renamed == entry.id) {
                        let field = egui::TextEdit::singleline(text).font(egui::FontId::proportional(11.0)).margin(vec2(2.0, 0.0));
                        // In the tile's own strip, taking no room of the row: the others stay put.
                        let mut shown = field.show(&mut ui.new_child(egui::UiBuilder::new().max_rect(strip)));
                        let edit = shown.response;
                        // Just opened, the whole name is selected, so that typing replaces it.
                        if !edit.has_focus() && !edit.lost_focus() {
                            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                            shown.state.cursor.set_char_range(Some(all));
                            shown.state.store(ui.ctx(), edit.id);
                        }
                        if edit.lost_focus() {
                            // Enter keeps the new name; Escape, or the same name, changes nothing.
                            let keep = !ui.input(|i| i.key_pressed(egui::Key::Escape)) && *text != entry.name;
                            if let Some((_, text)) = self.renaming.take().filter(|_| keep) {
                                clicked = Some(Picked::Rename(entry.id, text.trim().to_string()));
                            }
                        } else {
                            crate::form::keep_focus(&edit);
                        }
                    } else {
                        let name = egui::Align2::CENTER_BOTTOM;
                        ui.painter().with_clip_rect(rect).text(
                            rect.center_bottom() - vec2(0.0, 2.0),
                            name,
                            &entry.name,
                            egui::FontId::proportional(11.0),
                            theme.text,
                        );
                    }
                    if self.reorder {
                        // Held, the drawing is moved to wherever the pointer is over another.
                        let response = response.on_hover_text(format!("Drag {} to another place in the order", entry.name));
                        if response.hovered() || response.dragged() {
                            ui.ctx().set_cursor_icon(if response.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                        }
                        if let Some(reordering) = self.reordering.as_mut() {
                            if response.drag_started() {
                                reordering.dragged = Some(entry.id);
                            }
                            if response.drag_stopped() {
                                reordering.dragged = None;
                            }
                        }
                        continue;
                    }
                    let in_group = layer.group_of(entry.id).map(|group| format!(", in {}", group.name)).unwrap_or_default();
                    let response = response.on_hover_text(match day {
                        true => {
                            format!("Show {} on this frame{in_group}. The skin has no variant of it: it shows as it is. Double-click to rename it", entry.name)
                        }
                        false => format!("Show {} on this frame{in_group}. Shift- or Ctrl-click to select more; double-click to rename it", entry.name),
                    });
                    if response.clicked() {
                        if shift && let Some(anchor) = self.anchor.and_then(|anchor| shown_ids.iter().position(|id| *id == anchor)) {
                            // From the drawing clicked before to this one.
                            let at = shown_ids.iter().position(|id| *id == entry.id).unwrap_or(anchor);
                            self.selected = shown_ids[anchor.min(at)..=anchor.max(at)].to_vec();
                        } else if shift || command {
                            match self.selected.iter().position(|id| *id == entry.id) {
                                Some(at) => _ = self.selected.remove(at),
                                None => self.selected.push(entry.id),
                            }
                            self.anchor = Some(entry.id);
                        } else {
                            clicked = Some(Picked::Drawing(entry.id));
                            (self.selected, self.anchor) = (vec![entry.id], Some(entry.id));
                        }
                    }
                    // A double-click renames it, as the menu's Rename does: the first click of
                    // the two has shown it on the frame.
                    if response.double_clicked() && !shift && !command {
                        self.renaming = Some((entry.id, entry.name.clone()));
                    }
                    // A drag from a selected drawing carries the selection to a group's tab;
                    // from another, it selects what it goes round.
                    if response.drag_started() {
                        if selected {
                            self.carrying = true;
                        } else {
                            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
                            self.band = Some((from, if shift || command { self.selected.clone() } else { Vec::new() }));
                        }
                    }
                    if response.secondary_clicked() && !selected {
                        (self.selected, self.anchor) = (vec![entry.id], Some(entry.id));
                    }
                    response.context_menu(|ui| {
                        let chosen = self.selection();
                        let many = chosen.len();
                        let hint = match many {
                            1 => format!("Put {} in a new group, named on its tab", entry.name),
                            _ => format!("Put the {many} drawings selected in a new group, named on its tab"),
                        };
                        let group = ui.button("Group").on_hover_text(hint);
                        let grouped = chosen.iter().any(|id| layer.group_of(*id).is_some());
                        let ungroup = grouped.then(|| ui.button("Ungroup").on_hover_text("Take them out of their groups. They stay in the layer"));
                        let rename = ui.button("Rename");
                        let hint = match many {
                            1 => format!("Delete {}: the frames that show it are left empty", entry.name),
                            _ => format!("Delete the {many} drawings selected: the frames that show them are left empty"),
                        };
                        let delete = ui.button("Delete").on_hover_text(hint);
                        #[cfg(test)]
                        {
                            self.menu = vec![("Group", group.rect), ("Rename", rename.rect), ("Delete", delete.rect)];
                            self.menu.extend(ungroup.as_ref().map(|ungroup| ("Ungroup", ungroup.rect)));
                        }
                        if group.clicked() {
                            clicked = Some(Picked::Group(chosen.clone()));
                            ui.close();
                        }
                        if ungroup.is_some_and(|ungroup| ungroup.clicked()) {
                            clicked = Some(Picked::Ungroup(chosen.clone()));
                            ui.close();
                        }
                        if rename.clicked() {
                            self.renaming = Some((entry.id, entry.name.clone()));
                            ui.close();
                        }
                        if delete.clicked() {
                            clicked = Some(Picked::Delete(chosen));
                            ui.close();
                        }
                    });
                }
                // After the drawings, a tile for a new empty one: not while they are reordered.
                if self.reorder {
                    return;
                }
                let (rect, response) = ui.allocate_exact_size(vec2(SIDE as f32 + 6.0, SIDE as f32 + 20.0), Sense::click());
                let paper = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(SIDE as f32, SIDE as f32));
                #[cfg(test)]
                {
                    self.new_tile = Some(rect);
                }
                if response.hovered() {
                    ui.painter().rect_filled(rect, 4.0, theme.surface_raised);
                }
                let edge = Stroke::new(1.0, theme.text_muted);
                ui.painter().rect_stroke(paper, 0.0, edge, egui::StrokeKind::Inside);
                ui.painter().text(paper.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(28.0), theme.text_muted);
                let name = egui::Align2::CENTER_BOTTOM;
                ui.painter().text(rect.center_bottom() - vec2(0.0, 2.0), name, "New", egui::FontId::proportional(11.0), theme.text);
                let hint = match self.shown.get(&layer.id).filter(|name| layer.group(name).is_some()) {
                    Some(group) => format!("A new empty drawing on this frame, in {group}"),
                    None => "A new empty drawing on this frame".to_string(),
                };
                if response.on_hover_text(hint).clicked() {
                    clicked = Some(Picked::New);
                }
            });
        });
        let pointer = ui.ctx().pointer_latest_pos();
        // The band selects the drawings it touches, with those it adds to.
        if let (Some((from, before)), Some(to)) = (&self.band, pointer) {
            let band = Rect::from_two_pos(*from, to);
            let mut chosen = before.clone();
            chosen.extend(tiles.iter().filter(|(id, rect)| rect.intersects(band) && !before.contains(id)).map(|(id, _)| *id));
            self.selected = chosen;
            let paint = ui.painter().with_clip_rect(ui.clip_rect());
            paint.rect(band, 0.0, theme.accent.gamma_multiply(0.12), Stroke::new(1.0, theme.accent), egui::StrokeKind::Inside);
            if !held {
                self.band = None;
            }
        }
        // Carried, the selection shows its count by the pointer; let go on a tab, it goes in.
        if self.carrying {
            let chosen = self.selection();
            if let Some(at) = pointer {
                let count = format!("{} {}", chosen.len(), if chosen.len() == 1 { "drawing" } else { "drawings" });
                let paint = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.id().with("carried")));
                let text = paint.layout_no_wrap(count, egui::FontId::proportional(12.0), theme.text);
                let label = Rect::from_min_size(at + vec2(14.0, 10.0), text.size() + vec2(10.0, 6.0));
                paint.rect(label, 4.0, theme.surface_raised, Stroke::new(1.0, theme.accent), egui::StrokeKind::Inside);
                paint.galley(label.min + vec2(5.0, 3.0), text, theme.text);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if !held {
                self.carrying = false;
                let tab = pointer.and_then(|at| self.tabs.iter().find(|(_, rect)| rect.is_positive() && rect.contains(at)));
                clicked = match tab {
                    Some((Some(group), _)) if !chosen.is_empty() => Some(Picked::AddToGroup(group.clone(), chosen)),
                    Some((None, _)) if chosen.iter().any(|id| layer.group_of(*id).is_some()) => Some(Picked::Ungroup(chosen)),
                    _ => clicked,
                };
            }
        }
        // The drawing held goes to the place of the one the pointer is over.
        let over = ui.ctx().pointer_latest_pos().and_then(|at| tiles.iter().find(|(_, rect)| rect.contains(at)).map(|(id, _)| *id));
        if let (Some(reordering), Some(held), Some(over)) = (self.reordering.as_mut(), dragged, over)
            && held != over
            && let (Some(from), Some(to)) = (reordering.order.iter().position(|id| *id == held), reordering.order.iter().position(|id| *id == over))
        {
            let moved = reordering.order.remove(from);
            reordering.order.insert(to, moved);
            ui.ctx().request_repaint();
        }
        self.thumbs.retain(|_, thumb| std::mem::take(&mut thumb.used));
        clicked
    }
}

/// A drawing as a small square picture of what `frame` holds of it, on transparency. Each of
/// its pixels is the average of the drawing pixels it stands for.
fn picture(drawing: &Drawing, palette: &Palette, frame: PixelRect) -> egui::ColorImage {
    let mut image = egui::ColorImage::filled([SIDE, SIDE], Color32::TRANSPARENT);
    if frame.is_empty() {
        return image;
    }
    // A square around the frame, so the drawing keeps its proportions.
    let (width, height) = (frame.width() as usize, frame.height() as usize);
    let side = width.max(height);
    let (left, top) = ((side - width) / 2, (side - height) / 2);
    let pixels = palette.paint(drawing, frame, iskra_model::WorkingSpace::Srgb);
    if side <= SIDE {
        // A drawing smaller than the picture: each of the picture's pixels shows the one it is on.
        for (index, pixel) in image.pixels.iter_mut().enumerate() {
            let (x, y) = ((index % SIDE * side / SIDE).checked_sub(left), (index / SIDE * side / SIDE).checked_sub(top));
            if let (Some(x), Some(y)) = (x.filter(|x| *x < width), y.filter(|y| *y < height)) {
                let [r, g, b, a] = pixels[y * width + x];
                *pixel = Color32::from_rgba_unmultiplied(r, g, b, a);
            }
        }
        return image;
    }
    // For each pixel of the picture: the sums of colour weighted by alpha, of alpha, and the count.
    let mut sums = vec![[0u64; 5]; SIDE * SIDE];
    for (index, [r, g, b, a]) in pixels.into_iter().enumerate() {
        let (x, y) = ((index % width + left) * SIDE / side, (index / width + top) * SIDE / side);
        let sum = &mut sums[y.min(SIDE - 1) * SIDE + x.min(SIDE - 1)];
        let alpha = u64::from(a);
        for (channel, value) in [r, g, b].into_iter().enumerate() {
            sum[channel] += u64::from(value) * alpha;
        }
        (sum[3], sum[4]) = (sum[3] + alpha, sum[4] + 1);
    }
    for (pixel, [r, g, b, alpha, count]) in image.pixels.iter_mut().zip(sums) {
        // Nothing painted in the block leaves the pixel clear.
        let mean = |sum: u64, over: u64| sum.checked_div(over).map(|mean| mean as u8);
        if let (Some(r), Some(g), Some(b), Some(cover)) = (mean(r, alpha), mean(g, alpha), mean(b, alpha), mean(alpha, count)) {
            *pixel = Color32::from_rgba_unmultiplied(r, g, b, cover);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use iskra_drawing::{ArtContent, ArtLayerKind};
    use iskra_model::SwatchId;

    use super::*;

    #[test]
    fn a_thumbnail_shows_the_drawing_small_in_its_place_in_the_frame() {
        let mut drawing = Drawing::default();
        let Some(ArtContent::Indexed(line)) = drawing.layer_mut(ArtLayerKind::LineArt).map(|l| &mut l.content) else { panic!("indexed") };
        // Red over the left half of a 200 × 100 frame.
        line.paint(PixelRect::new(0, 0, 100, 100), &vec![1.0; 100 * 100], SwatchId(3));
        let image = picture(&drawing, &Palette::standard(), PixelRect::new(0, 0, 200, 100));
        assert_eq!(image.size, [SIDE, SIDE]);
        let at = |x: usize, y: usize| image.pixels[y * SIDE + x];
        assert_eq!(at(10, 32).to_array(), Color32::from_rgb(220, 50, 47).to_array(), "the palette's red, in the left half");
        assert_eq!((at(50, 32).a(), at(10, 5).a(), at(10, 58).a()), (0, 0, 0), "nothing to the right, nor above and below the wide frame");
        assert_eq!(picture(&Drawing::default(), &Palette::standard(), PixelRect::EMPTY).pixels[0], Color32::TRANSPARENT);
    }
}
