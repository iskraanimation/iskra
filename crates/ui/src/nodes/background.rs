//! What is done on the background of the node view: a click, a box pulled out round nodes, and its
//! menu, which adds them.

use egui::{Pos2, Rect, Stroke, Vec2};
use iskra_model::effect_kinds;
use serde_json::json;

use super::graph::Graph;
use super::wires::Wires;
use super::{NodeView, STRUCTURE, added, categories, is_port_kind, structure_made};
use crate::timeline::Action;

impl NodeView {
    /// A click on the background and a drag there. While `panning`, the drag moves the view.
    pub(super) fn click_background(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, panning: bool, actions: &mut Vec<Action>) {
        let (shot, response, picked) = (graph.shot, graph.response, graph.picked);
        // Alt-click on a wire takes it away.
        if response.clicked()
            && ui.input(|i| i.modifiers.alt)
            && let Some(pos) = response.interact_pointer_pos()
        {
            actions.extend(wires.cut_at(graph, pos));
        } else if response.clicked() {
            // A click on the background lets all go: what is picked, and what is selected.
            actions.push(Action::Pick(Vec::new()));
        }
        // A drag on the background pulls out a box, and what it touches is picked: with
        // Shift held, beside what is picked already.
        if response.dragged_by(egui::PointerButton::Primary) && !panning {
            if let (Some(from), Some(to)) = (ui.input(|i| i.pointer.press_origin()), response.interact_pointer_pos()) {
                if self.marquee.is_none() {
                    self.marquee_shift = Vec2::ZERO;
                }
                self.marquee = Some((from + self.marquee_shift, to));
            }
        } else if let Some((from, to)) = self.marquee.take() {
            let pulled = Rect::from_two_pos(from, to);
            let touched = graph.boxes.iter().filter(|(_, rect)| rect.intersects(pulled)).map(|(item, _)| item.key(shot));
            let kept = picked.iter().copied().filter(|_| ui.input(|i| i.modifiers.shift));
            actions.push(Action::Pick(kept.chain(touched).collect()));
        }
    }

    /// The box that is being pulled out round nodes, over all else.
    pub(super) fn paint_marquee(&self, graph: &Graph) {
        let (painter, theme) = (graph.painter, graph.theme);
        if let Some((from, to)) = self.marquee {
            let pulled = Rect::from_two_pos(from, to);
            painter.rect(pulled, 2.0, theme.accent.gamma_multiply(0.12), Stroke::new(1.0, theme.accent), egui::StrokeKind::Inside);
        }
    }

    /// The background's menu, and the search that adds a node.
    pub(super) fn background_menu(&mut self, ui: &egui::Ui, graph: &Graph, actions: &mut Vec<Action>) {
        let (shot, response, picked) = (graph.shot, graph.response, graph.picked);
        // Where the menu was opened, which is not where the pointer is once it is on the menu.
        if response.secondary_clicked() {
            self.menu_at = response.interact_pointer_pos();
        }
        let opened = self.menu_at.or(response.interact_pointer_pos()).or(response.hover_pos());
        // A click on the background, or its menu opened, is where nodes are pasted next.
        if response.clicked() || response.secondary_clicked() {
            let at = response.interact_pointer_pos();
            self.paste_at = graph.here(at).map(|place| (shot.id, place, graph.group_at(at)));
        }
        response.context_menu(|ui| self.show_background_menu(ui, graph, opened, actions));
        let (below, driving) = (graph.below(), graph.driving());
        // Enter over the view opens the search that adds a node: with nothing picked, or with
        // the one node it goes below, or the peg a Driver would go on.
        if self.search.is_none()
            && (picked.is_empty() || below.is_some() || driving.is_some())
            && self.renaming.is_none()
            && response.hovered()
            && !ui.ctx().text_edit_focused()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
        {
            self.search = response.hover_pos().map(|at| (String::new(), at, 0));
        }
        self.search_window(ui, shot, |pos| graph.here(pos), |pos| graph.group_at(pos), below.as_ref(), driving, actions);
    }

    /// What is in the background's menu, `opened` at a place in the window.
    fn show_background_menu(&mut self, ui: &mut egui::Ui, graph: &Graph, opened: Option<Pos2>, actions: &mut Vec<Action>) {
        let shot = graph.shot;
        // Where a node that is added goes: where the menu was opened, in the graph, and into the
        // open group there.
        let (at, group) = (graph.here(opened), graph.group_at(opened));
        let hint = "The nodes that were copied, here and in the open group here, wired to nothing";
        if ui.add_enabled(self.copied, egui::Button::new("Paste")).on_hover_text(hint).clicked() {
            actions.push(Action::Command("edit.paste"));
            ui.close();
        }
        ui.separator();
        for (title, id) in [("New Layer", "layer.new"), ("New Peg", "peg.new"), ("New Composite", "composite.new")] {
            if ui.button(title).clicked() {
                actions.push(Action::Run(id, json!({ "shot": shot.id.0, "group": group, "at": at })));
                ui.close();
            }
            if id == "layer.new" && ui.button("New Text Layer").clicked() {
                actions.push(Action::Run(id, json!({ "shot": shot.id.0, "group": group, "at": at, "kind": "text" })));
                ui.close();
            }
        }
        let hint = "Another picture of the shot, for the viewer: the View menu switches between the displays";
        if ui.button("New Display").on_hover_text(hint).clicked() {
            actions.push(Action::Run("display.new", json!({ "shot": shot.id.0, "at": at })));
            ui.close();
        }
        let hint = "What is wired into it is rendered apart on the Export page, under its name: name it as the same pass is named in the other shots";
        if ui.button("New Pass").on_hover_text(hint).clicked() {
            actions.push(Action::Run("display.new", json!({ "shot": shot.id.0, "at": at, "pass": true })));
            ui.close();
        }
        ui.separator();
        self.arrange_menu(ui);
        ui.separator();
        self.add_node_menu(ui, graph, opened, actions);
    }

    /// How the nodes that were never put anywhere are arranged.
    fn arrange_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Arrange", |ui| {
            let hint = "A node stays where it is. One that is new is laid out once, where the layout would have it";
            if ui.radio(!self.arrange, "By Hand").on_hover_text(hint).clicked() {
                self.arrange = false;
                ui.close();
            }
            let hint = "The nodes that were never dragged anywhere are laid out anew whenever the graph changes";
            if ui.radio(self.arrange, "By the View").on_hover_text(hint).clicked() {
                self.arrange = true;
                ui.close();
            }
            ui.separator();
            if ui.button("Arrange Now").on_hover_text("Lay the nodes that were never dragged anywhere out anew, once").clicked() {
                self.kept.1.clear();
                ui.close();
            }
        });
    }

    /// Every kind of effect node, by its category (plan §8.3).
    fn add_node_menu(&mut self, ui: &mut egui::Ui, graph: &Graph, opened: Option<Pos2>, actions: &mut Vec<Action>) {
        let (shot, at, group) = (graph.shot, graph.here(opened), graph.group_at(opened));
        let below = graph.below();
        let title = below.as_ref().map_or("Add Node".to_string(), |below| format!("Add Node below {}", below.name));
        ui.menu_button(title, |ui| {
            if ui.button("Search…").on_hover_text("Find a node by its name. Enter over the node view opens this too, when nothing is picked").clicked() {
                self.search = opened.map(|at| (String::new(), at, 0));
                ui.close();
            }
            ui.separator();
            // A Driver goes on a peg: the one selected, or picked alone, that has none.
            // The nodes that are no effects, in their categories, before the kinds of effect.
            let structure_in = |ui: &mut egui::Ui, category: &str, actions: &mut Vec<Action>| {
                for (title, command, hint, _) in STRUCTURE.iter().filter(|(.., of)| *of == category) {
                    if ui.button(*title).on_hover_text(*hint).clicked() {
                        actions.push(structure_made(shot, command, at, group));
                        ui.close();
                    }
                }
            };
            ui.menu_button("Move", |ui| {
                structure_in(ui, "Move", actions);
                let peg = graph.driving();
                let hint = match peg.and_then(|peg| shot.peg(peg)) {
                    Some(peg) => format!("A Driver of {}: expressions over other pegs that add to its position, rotation and scale", peg.name),
                    None => "A Driver goes on a peg: select a peg that has none first".to_string(),
                };
                let button = ui.add_enabled(peg.is_some(), egui::Button::new("Driver")).on_hover_text(hint.clone()).on_disabled_hover_text(hint);
                if let (true, Some(peg)) = (button.clicked(), peg) {
                    actions.push(Action::Run("driver.new", json!({ "peg": peg.0, "at": at })));
                    ui.close();
                }
                // A Pose Control, holding the peg selected, with a Driver or without; its poses are
                // made in the Poses panel.
                let peg = graph.peg_in_hand();
                let hint = match peg.and_then(|peg| shot.peg(peg)) {
                    Some(peg) => format!("A slider of poses of {}, made in the Poses panel", peg.name),
                    None => "A slider of poses, holding nothing yet: made in the Poses panel".to_string(),
                };
                if ui.button("Pose Control").on_hover_text(hint).clicked() {
                    let shape = json!({ "slider": { "stops": 3, "across": true } });
                    let nodes: Vec<u64> = peg.map(|peg| peg.0).into_iter().collect();
                    actions.push(Action::Run("control.new", json!({ "shot": shot.id.0, "shape": shape, "nodes": nodes, "at": at })));
                    ui.close();
                }
            });
            for category in categories() {
                ui.menu_button(category, |ui| {
                    structure_in(ui, category, actions);
                    if STRUCTURE.iter().any(|(.., of)| *of == category) {
                        ui.separator();
                    }
                    for kind in effect_kinds().iter().filter(|kind| kind.category == category && !is_port_kind(kind.id)) {
                        if ui.button(kind.title).on_hover_text(kind.hint).clicked() {
                            actions.push(added(shot, kind, below.as_ref(), at, group));
                            ui.close();
                        }
                    }
                });
            }
        });
    }
}
