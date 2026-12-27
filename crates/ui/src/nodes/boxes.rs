//! The boxes of the nodes: how each is drawn, clicked, named and dragged, and the wires dragged
//! out of it.

use egui::epaint::CubicBezierShape;
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use iskra_model::{ArtLayerKind, GroupId, Node};
use serde_json::{Value, json};

use super::graph::Graph;
use super::wires::{Over, Wires};
use super::{
    ART_PORTS, Drag, Item, NodeView, carried, crossed, is_off, item_of, join, kind_from, named_port, new_port, node_colour, ordering_title, placed, put_on,
    raise, source_of,
};
use crate::theme::Role;
use crate::timeline::{Action, parts_of};

impl NodeView {
    /// The boxes: those in no group first, then layer by layer a frame with what goes over
    /// it, and the boxes of its group.
    pub(super) fn show_boxes(&mut self, ui: &mut egui::Ui, graph: &Graph, wires: &Wires, mut over: Over, actions: &mut Vec<Action>) {
        let shot = graph.shot;
        #[cfg(test)]
        self.tags_said.clear();
        for (item, node) in graph.boxes.iter().copied() {
            over.draw_up_to(graph, graph.layer(item));
            let id = graph.response.id.with(("node", item));
            let body = ui.interact(graph.reach(node, id, graph.layer(item)), id, Sense::click_and_drag());
            // Taken hold of, a node's groups come to the top of those beside them.
            if body.clicked() || body.drag_started() || body.secondary_clicked() {
                raise(&mut self.stack, shot, item.key(shot));
            }
            self.paint_box(graph, item, node);
            if self.renaming.as_ref().is_some_and(|(renamed, _)| *renamed == item) {
                self.edit_name(ui, graph, item, node.shrink2(vec2(8.0, 3.0)), actions);
            } else {
                self.label_box(graph, item, node);
            }
            self.click_box(ui, graph, wires, item, &body, actions);
            self.drag_box(ui, graph, wires, item, &body, actions);
            body.context_menu(|ui| self.node_menu(ui, shot, item, graph.picked, &graph.places, actions));
            say_of_box(graph, item, body);
            self.drag_wires_out(ui, graph, wires, (item, node, id), actions);
        }
        over.draw_up_to(graph, graph.ranks.len());
    }

    /// The box itself, with a band of its colour.
    fn paint_box(&mut self, graph: &Graph, item: Item, node: Rect) {
        let (shot, painter, theme, zoom) = (graph.shot, graph.painter, graph.theme, graph.zoom);
        let is_selected = graph.chosen(item);
        #[cfg(test)]
        if is_selected {
            self.outlined.push(item);
        }
        // A node that is hidden on the timeline, or an effect that is switched off, is
        // darker: its box is of the ground's colour, and its band and its name are faint.
        let off = is_off(shot, item);
        #[cfg(test)]
        if off {
            self.dimmed.push(item);
        }
        painter.rect(
            node,
            5.0 * zoom,
            if off { theme.surface } else { theme.surface_raised },
            Stroke::new(if is_selected { 2.0 } else { 1.0 }, if is_selected { theme.accent } else { theme.border }),
            egui::StrokeKind::Inside,
        );
        // A band of the kind's colour down the left side.
        let band = Rect::from_min_max(node.min, pos2(node.min.x + 5.0 * zoom, node.max.y)).shrink(1.0);
        // Of the colour the user gave the node, or else of its kind's.
        let colour = node_colour(shot, item, &theme);
        painter.rect_filled(band, 3.0 * zoom, if off { colour.gamma_multiply(0.35) } else { colour });
    }

    /// The name of a node being edited, in `place`.
    pub(super) fn edit_name(&mut self, ui: &mut egui::Ui, graph: &Graph, item: Item, place: Rect, actions: &mut Vec<Action>) {
        let shot = graph.shot;
        let Some((_, name)) = self.renaming.as_mut() else { return };
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place));
        let edit = inside.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
        if edit.lost_focus() {
            // Enter keeps the new name; Escape, or the same name, changes nothing.
            let keep = !inside.input(|i| i.key_pressed(egui::Key::Escape)) && name.as_str() != item.name(shot);
            if let Some((_, name)) = self.renaming.take().filter(|_| keep) {
                actions.extend(match item {
                    Item::Composite(id) => Some(Action::Run("composite.rename", json!({ "composite": id.0, "name": name }))),
                    Item::Deformer(id) => Some(Action::Run("deformer.rename", json!({ "deformer": id.0, "name": name }))),
                    Item::Group(id) => Some(Action::Run("group.rename", json!({ "group": id.0, "name": name }))),
                    Item::Effect(id) => Some(Action::Run("effect.rename", json!({ "effect": id.0, "name": name }))),
                    Item::Display(id) => Some(Action::Run("display.rename", json!({ "display": id.0, "name": name }))),
                    Item::Layer(id) => Some(Action::Run("layer.rename", json!({ "layer": id.0, "name": name }))),
                    Item::Peg(id) => Some(Action::Run("peg.rename", json!({ "peg": id.0, "name": name }))),
                    Item::Driver(id) => Some(Action::Run("driver.rename", json!({ "driver": id.0, "name": name }))),
                    Item::Event(id) => Some(Action::Run("event.rename", json!({ "event": id.0, "name": name }))),
                    Item::Control(id) => Some(Action::Run("control.rename", json!({ "control": id.0, "name": name }))),
                    Item::Camera => None,
                });
            }
        } else {
            crate::form::keep_focus(&edit);
        }
    }

    /// The name on a box, and what it says of itself beside it and under it.
    fn label_box(&mut self, graph: &Graph, item: Item, node: Rect) {
        let (shot, painter, theme, zoom, frame) = (graph.shot, graph.painter, graph.theme, graph.zoom, graph.frame);
        let off = is_off(shot, item);
        // An effect or a composite that is switched off says so.
        let switched_off = match item {
            Item::Effect(id) => shot.effect(id).is_some_and(|effect| !effect.enabled),
            Item::Composite(id) => shot.composite(id).is_some_and(|composite| composite.off),
            _ => false,
        };
        let failing = |item: Item| match item {
            Item::Driver(id) => shot.driver(id).is_some_and(|driver| !driver.off && shot.amounts(driver, frame).failed),
            _ => false,
        };
        let font = egui::FontId::proportional((12.0 * zoom).max(6.0));
        let written = if off { theme.text_muted } else { theme.text };
        // A port on a group's frame is its number there, unless it was given a name of
        // its own.
        let number = graph.numbers.get(&item).filter(|_| !named_port(shot, item)).map(|number| number.to_string());
        let said = number.as_deref().unwrap_or_else(|| item.name(shot));
        painter.with_clip_rect(node).text(node.center() + vec2(2.0 * zoom, 0.0), Align2::CENTER_CENTER, said, font, written);
        if switched_off {
            let small = egui::FontId::proportional((9.0 * zoom).max(5.0));
            painter.text(node.right_top() + vec2(-5.0, 3.0) * zoom, Align2::RIGHT_TOP, "off", small, theme.text_muted);
        }
        // A driver whose expressions come to no number on the frame that is showing.
        if failing(item) {
            let small = egui::FontId::proportional((11.0 * zoom).max(6.0));
            #[cfg(test)]
            self.tags_said.push((item, "!".to_string()));
            painter.text(node.right_top() + vec2(-5.0, 2.0) * zoom, Align2::RIGHT_TOP, "!", small, theme.danger);
        }
        // A Pass says so under its box.
        if matches!(item, Item::Display(id) if shot.passes().any(|pass| pass.id == id)) {
            let small = egui::FontId::proportional((9.0 * zoom).max(5.0));
            #[cfg(test)]
            self.tags_said.push((item, "pass".to_string()));
            painter.text(node.center_bottom() + vec2(0.0, 2.0) * zoom, Align2::CENTER_TOP, "pass", small, theme.colour(Role::Pass));
        }
        // The main display says so under its box, when the shot has others.
        if item == Item::Display(shot.main_display()) && shot.looks().next().is_some() {
            let small = egui::FontId::proportional((9.0 * zoom).max(5.0));
            #[cfg(test)]
            self.tags_said.push((item, "main".to_string()));
            painter.text(node.center_bottom() + vec2(0.0, 2.0) * zoom, Align2::CENTER_TOP, "★ main", small, theme.accent);
        }
        // A Send and a Receive say their tag under the box: the same tag goes together.
        let tag = match item {
            Item::Effect(id) => shot.effect(id).filter(|effect| [iskra_model::SEND, iskra_model::RECEIVE].contains(&effect.kind.as_str())),
            _ => None,
        };
        if let Some(effect) = tag {
            let (tag, small) = (effect.text(iskra_model::TAG), egui::FontId::proportional((9.0 * zoom).max(5.0)));
            // Of Sends that have one tag the first is read: each says so, in red.
            let (said, colour) = match shot.tag_shared(effect) {
                Some(first) if first.id == effect.id => (format!("tag: {tag}, read here; another Send has it too"), theme.danger),
                Some(first) => (format!("tag: {tag}, not read: {} has it first", first.name), theme.danger),
                None if tag.is_empty() => ("no tag".to_string(), theme.text_muted),
                None => (format!("tag: {tag}"), theme.text_muted),
            };
            #[cfg(test)]
            self.tags_said.push((item, said.clone()));
            painter.text(node.left_bottom() + vec2(8.0, 2.0) * zoom, Align2::LEFT_TOP, said, small, colour);
        }
        // A composite says how it orders what it stacks.
        if let Some(composite) = match item {
            Item::Composite(id) => shot.composite(id),
            _ => None,
        } {
            let small = egui::FontId::proportional((9.0 * zoom).max(5.0));
            // Short, and to the right, clear of the port in the middle that it leaves by.
            let said = ordering_title(composite).replace(", ", " ").replace(" on Top", "");
            #[cfg(test)]
            self.tags_said.push((item, said.clone()));
            painter.text(node.right_bottom() + vec2(-8.0, 2.0) * zoom, Align2::RIGHT_TOP, said, small, theme.text_muted);
        }
    }

    /// A click on a box, and a double click.
    fn click_box(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, item: Item, body: &egui::Response, actions: &mut Vec<Action>) {
        let (shot, picked, frame) = (graph.shot, graph.picked, graph.frame);
        let all = &wires.all;
        // With Alt held, a click on a box that is not picked wires all that is picked into
        // it, as one step: from the left to the right, after what arrives there already.
        // A peg that is clicked, or a chain of bones, is wired the other way, into each of
        // the picked: it is what carries them, or bends them.
        if body.clicked() && ui.input(|i| i.modifiers.alt) && !picked.is_empty() && !picked.contains(&item.key(shot)) {
            let mut from: Vec<(Item, f32)> =
                picked.iter().filter_map(|key| item_of(shot, *key)).filter_map(|from| Some((from, graph.places.get(&from)?.x))).collect();
            from.sort_by(|a, b| a.1.total_cmp(&b.1));
            let arriving = all.iter().filter(|wire| wire.to == item).count();
            let down = matches!(item, Item::Peg(_) | Item::Deformer(_));
            let joined = |nth: usize, from: Item| {
                if down { join(shot, (item, None), from, 0, None) } else { join(shot, (from, None), item, arriving + nth, None) }
            };
            let wired = from.iter().enumerate().filter_map(|(nth, (from, _))| match joined(nth, *from)? {
                Action::Run(id, params) => Some(json!({ "id": id, "params": params })),
                _ => None,
            });
            let commands: Vec<Value> = wired.collect();
            if !commands.is_empty() {
                actions.push(Action::Run("edit.batch", json!({ "commands": commands, "title": "Connect Nodes" })));
            }
        } else if body.clicked() && ui.input(|i| i.modifiers.shift) {
            let mut all = picked.clone();
            if !all.remove(&item.key(shot)) {
                all.insert(item.key(shot));
            }
            actions.push(Action::Pick(all.into_iter().collect()));
        } else if body.clicked() {
            // A node that is not a layer or a peg is picked alone; those are selected,
            // which picks them. Either way what was outlined before no longer is.
            match item {
                Item::Layer(id) => actions.push(Action::Select { node: Some(Node::Layer(id)), frame }),
                Item::Peg(id) => actions.push(Action::Select { node: Some(Node::Peg(id)), frame }),
                // A deformer is picked as any other node, and lit alone: the layer it bends
                // is taken in hand for the tools first, which the pick then leaves unlit.
                Item::Deformer(id) => {
                    let bent = shot.home_layer(id);
                    actions.extend(bent.map(|layer| Action::Select { node: Some(Node::Layer(layer.id)), frame }));
                    actions.extend(bent.map(|_| Action::PickBones(id)));
                }
                // The camera is in hand with its tool, which Properties then shows it by.
                Item::Camera => actions.push(Action::Command("tool.camera")),
                Item::Composite(_) | Item::Group(_) | Item::Effect(_) | Item::Display(_) | Item::Driver(_) | Item::Event(_) | Item::Control(_) => {}
            }
            if !matches!(item, Item::Layer(_) | Item::Peg(_)) {
                actions.push(Action::Pick(vec![item.key(shot)]));
            }
        }
        // A double click edits the name: of any node but a group, which it opens, the camera,
        // whose name is its kind, and a board locked as reference.
        let named = match item {
            Item::Layer(id) => !self.locked.contains(&id),
            Item::Peg(_)
            | Item::Composite(_)
            | Item::Deformer(_)
            | Item::Effect(_)
            | Item::Display(_)
            | Item::Driver(_)
            | Item::Event(_)
            | Item::Control(_) => true,
            Item::Group(_) | Item::Camera => false,
        };
        if body.double_clicked() && named {
            self.renaming = Some((item, item.name(shot).to_string()));
        }
        // A double click on a folded group's box opens it.
        if let (true, Item::Group(id)) = (body.double_clicked(), item) {
            actions.push(Action::Run("group.set", json!({ "group": id.0, "folded": false })));
        }
    }

    /// Dragging the box moves it; letting go keeps the place with the shot.
    fn drag_box(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, item: Item, body: &egui::Response, actions: &mut Vec<Action>) {
        let (shot, picked, zoom, rect) = (graph.shot, graph.picked, graph.zoom, graph.response.rect);
        // One of several that are picked takes the others along.
        let several = graph.is_one_of_several(item);
        if body.drag_started() {
            self.drag = graph.places.get(&item).map(|at| Drag::Node(item, *at));
            // With Alt held, an effect node, a peg or a deformer that is dragged alone comes
            // off its wire or its chain.
            self.lifting = !several
                && matches!(item, Item::Effect(_) | Item::Peg(_) | Item::Deformer(_))
                && !graph.tabs.contains_key(&item)
                && ui.input(|i| i.modifiers.alt);
            let others = graph.boxes.iter().map(|(other, _)| *other).filter(|other| several && *other != item && picked.contains(&other.key(shot)));
            self.along = carried(shot, item, others).into_iter().filter_map(|other| Some((other, *graph.places.get(&other)?))).collect();
        }
        if let (true, Some(Drag::Node(dragged, at))) = (body.dragged(), &mut self.drag)
            && *dragged == item
        {
            *at += body.drag_delta() / zoom;
            for (_, at) in &mut self.along {
                *at += body.drag_delta() / zoom;
            }
        }
        // Dragged out of the view, a node is on its way to the library: it stays where it
        // was here, and the app saves it if the Library panel is where it is let go.
        let outside = body.interact_pointer_pos().filter(|pos| !rect.contains(*pos)).and_then(|pos| Some((pos, item.part()?)));
        if body.dragged() && outside.is_some() {
            crate::drag_label(ui.ctx(), item.name(shot));
        }
        if body.drag_stopped()
            && let Some(Drag::Node(dragged, at)) = self.drag.take_if(|drag| matches!(drag, Drag::Node(dragged, _) if *dragged == item))
        {
            let along = std::mem::take(&mut self.along);
            // A node wired to nothing, let go with Alt held on a wire it can sit on, goes
            // onto that wire.
            let now = wires.now(shot);
            let dropped = body.interact_pointer_pos().filter(|_| !several);
            let onto = dropped.and_then(|pos| wires.all.get(wires.goes_onto(graph, item, pos, true)?));
            let put = onto.and_then(|wire| match item {
                Item::Effect(effect) => Some(Action::Run("effect.putOn", json!({ "effect": effect.0, "on": wire.source()? }))),
                // A peg or a deformer taken off its chain is taken off it first, in the same step.
                Item::Peg(_) | Item::Deformer(_) if self.lifting && wires.lifted.is_some() => match put_on(now, wire, item)? {
                    Action::Run(_, params) => {
                        let off = match item {
                            Item::Peg(peg) => json!({ "id": "peg.takeOff", "params": { "peg": peg.0 } }),
                            _ => json!({ "id": "deformer.takeOff", "params": { "deformer": item.key(shot) } }),
                        };
                        let commands: Vec<Value> = [off].into_iter().chain(params["commands"].as_array()?.iter().cloned()).collect();
                        Some(Action::Run("edit.batch", json!({ "commands": commands, "title": "Put Node on a Wire" })))
                    }
                    _ => None,
                },
                _ => put_on(now, wire, item),
            });
            // Over the edge of a group with Alt held, it goes in or out, all in one step.
            if let Some(into) = graph.crossing {
                self.lifting = false;
                actions.push(crossed(shot, (dragged, at), &along, put, into));
            } else {
                let onto = put.is_some().then_some(());
                actions.extend(put);
                // One that was dragged off its wire, and let go on no other, is off it.
                let lifted = std::mem::take(&mut self.lifting) && onto.is_none() && wires.lifted.is_some();
                actions.push(match outside {
                    Some((pos, _)) if several => Action::Save { parts: parts_of(shot, picked), at: Some(pos) },
                    Some((pos, part)) => Action::Save { parts: vec![part], at: Some(pos) },
                    None if lifted && matches!(item, Item::Peg(_)) => Action::Run("peg.takeOff", json!({ "peg": item.key(shot), "at": [at.x, at.y] })),
                    None if lifted && matches!(item, Item::Deformer(_)) => {
                        Action::Run("deformer.takeOff", json!({ "deformer": item.key(shot), "at": [at.x, at.y] }))
                    }
                    None if lifted => Action::Run("effect.takeOff", json!({ "effect": item.key(shot), "at": [at.x, at.y] })),
                    None => Action::Run("node.place", placed(shot, (dragged, at), &along)),
                });
            }
        }
    }

    /// The ports under the box: a wire is dragged out of each.
    fn drag_wires_out(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, (boxed, node, id): (Item, Rect, egui::Id), actions: &mut Vec<Action>) {
        let (shot, painter, theme, zoom, origin) = (graph.shot, graph.painter, graph.theme, graph.zoom, graph.origin);
        let all = &wires.all;
        let sources = outputs(graph, wires, boxed, node);
        #[cfg(test)]
        self.outputs.extend(sources.iter().map(|(item, at, art)| (*item, *art, *at)));
        for (item, start, art) in sources {
            let port = Rect::from_center_size(start, vec2(if art.is_some() { 12.0 } else { 16.0 }, 12.0) * zoom.max(0.7));
            let grip = id.with(("port", item, art));
            let grip = ui.interact(graph.reach(port, grip, graph.layer(boxed)), grip, Sense::drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
            // Under a folded group's box, which port it is; under a layer's, which art layer.
            let named = ART_PORTS.iter().find(|(kind, ..)| Some(*kind) == art).map(|(.., hint)| *hint);
            let grip = match (named, item != boxed) {
                (Some(hint), _) => grip.on_hover_text(hint),
                (None, true) => grip.on_hover_text(item.name(shot)),
                (None, false) => grip,
            };
            let fill = if grip.hovered() { theme.accent } else { boxed.color(&theme) };
            // An art layer's output is a small square, the flat one a dot.
            let edge = Stroke::new(1.0, theme.surface);
            match art {
                Some(_) => painter.rect(Rect::from_center_size(start, Vec2::splat(5.0 * zoom.max(0.7))), 1.0, fill, edge, egui::StrokeKind::Middle),
                None => painter.circle(start, 3.5 * zoom.max(0.7), fill, edge),
            };
            if grip.drag_started() {
                self.drag = Some(Drag::Wire(item, art));
            }
            let wiring = matches!(self.drag, Some(Drag::Wire(from, out)) if from == item && out == art);
            if let (true, Some(pos)) = (wiring, grip.interact_pointer_pos()) {
                // Not into the folded group it leaves.
                let target = graph.under(pos, item).filter(|target| *target != boxed);
                // The edge of an open group's frame the wire is over, where no box is: let go
                // there, it makes a port of the group, in on the top edge and out on the bottom.
                let on_edge = |(group, frame): &(GroupId, Rect)| {
                    let reach = 9.0 * zoom.max(0.7);
                    let within = pos.x >= frame.left() && pos.x <= frame.right();
                    let kind = if (pos.y - frame.top()).abs() <= reach {
                        iskra_model::PORT_IN
                    } else if (pos.y - frame.bottom()).abs() <= reach {
                        iskra_model::PORT_OUT
                    } else {
                        return None;
                    };
                    within.then_some((*group, kind))
                };
                let edge = graph.frames.iter().rev().find_map(on_edge).filter(|_| target.is_none());
                // A port that carries something already takes no second wire: another port is
                // made beside it, as a composite makes room for another input.
                let beside = target.filter(|port| graph.tabs.contains_key(port)).and_then(|port| {
                    let Item::Effect(id) = port else { return None };
                    let taken = shot.effect(id).filter(|taken| taken.picture().is_some() || taken.parent.is_some())?;
                    let same =
                        taken.picture() == source_of(item, art) && item.source().is_some() || matches!(item, Item::Peg(peg) if taken.parent == Some(peg));
                    let at = graph.places.get(&port)?;
                    (!same).then_some((shot.group_of(id.0)?.id, taken.kind.clone(), [f64::from(at.x) + 1.0, f64::from(at.y)]))
                });
                painter.add(CubicBezierShape::from_points_stroke(
                    graph.curve(start, pos),
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(2.0, if target.is_some() || edge.is_some() { theme.accent } else { graph.wire_color(kind_from(item)) }),
                ));
                if let (true, Some(group)) = (grip.drag_stopped(), target.and_then(|target| graph.folded(target))) {
                    self.drag = None;
                    actions.extend(graph.wire_folded((item, art), group, pos));
                } else if let (true, Some((group, kind, at))) = (grip.drag_stopped(), &beside) {
                    self.drag = None;
                    actions.extend(new_port(shot, (item, art), *group, kind, *at));
                } else if let (true, Some((group, kind))) = (grip.drag_stopped(), edge) {
                    self.drag = None;
                    let at = (pos - origin) / zoom;
                    actions.extend(new_port(shot, (item, art), group, kind, [f64::from(at.x), f64::from(at.y)]));
                } else if grip.drag_stopped() {
                    self.drag = None;
                    // Among a composite's inputs it goes where it was dropped: before those
                    // that arrive to the right of it.
                    let index = all.iter().filter(|wire| Some(wire.to) == target && wire.out() != (item, art) && graph.on_screen(wire.end).x < pos.x).count();
                    let across = target.and_then(|target| graph.rect_of(target)).map(|onto| (pos.x - onto.left()) / onto.width());
                    actions.extend(target.and_then(|to| join(shot, (item, art), to, index, across)));
                }
            } else if wiring && grip.drag_stopped() {
                self.drag = None;
            }
        }
    }

    /// The name on an open group's frame: a drag moves the group with all that is in it, a
    /// double click folds it, a right-click has the rest, and the name is edited there.
    pub(super) fn show_group_names(&mut self, ui: &mut egui::Ui, graph: &Graph, actions: &mut Vec<Action>) {
        let (shot, response, picked, zoom) = (graph.shot, graph.response, graph.picked, graph.zoom);
        for (group, frame) in graph.frames.iter().rev() {
            let (item, group, title) = (Item::Group(*group), *group, graph.title(*frame));
            if self.renaming.as_ref().is_some_and(|(renamed, _)| *renamed == item) {
                self.edit_name(ui, graph, item, title, actions);
                continue;
            }
            let name = ui.interact(title, response.id.with(("group", group.0)), Sense::click_and_drag());
            if name.clicked() || name.drag_started() || name.secondary_clicked() {
                raise(&mut self.stack, shot, group.0);
            }
            if name.double_clicked() {
                actions.push(Action::Run("group.set", json!({ "group": group.0, "folded": true })));
            }
            if name.drag_started() {
                let several = graph.is_one_of_several(item);
                let others = picked.iter().filter(|_| several).filter_map(|key| item_of(shot, *key)).filter(|other| *other != item);
                self.along = carried(shot, item, others).into_iter().filter_map(|other| Some((other, *graph.places.get(&other)?))).collect();
                self.drag = graph.places.get(&item).map(|at| Drag::Node(item, *at));
            }
            if let (true, Some(Drag::Node(dragged, at))) = (name.dragged(), &mut self.drag)
                && *dragged == item
            {
                *at += name.drag_delta() / zoom;
                for (_, at) in &mut self.along {
                    *at += name.drag_delta() / zoom;
                }
            }
            if name.drag_stopped()
                && let Some(Drag::Node(dragged, at)) = self.drag.take_if(|drag| matches!(drag, Drag::Node(dragged, _) if *dragged == item))
            {
                let along = std::mem::take(&mut self.along);
                actions.push(match graph.crossing {
                    Some(into) => crossed(shot, (dragged, at), &along, None, into),
                    None => Action::Run("node.place", placed(shot, (dragged, at), &along)),
                });
            }
            name.context_menu(|ui| self.node_menu(ui, shot, item, picked, &graph.places, actions));
            name.on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text("A group. Drag to move it with all that is in it, with Alt into another group or out of one; double-click to fold it into one box; right-click for more");
        }
    }
}

/// What a box says of itself while the pointer is over it.
fn say_of_box(graph: &Graph, item: Item, body: egui::Response) {
    let (shot, frame) = (graph.shot, graph.frame);
    if let Some(template) = item.template(shot) {
        body.on_hover_text(format!("A copy from the library template “{template}”"));
    } else if let Item::Driver(id) = item
        && let Some(driver) = shot.driver(id)
    {
        let peg = shot.peg(driver.drives).map_or("its peg", |peg| peg.name.as_str());
        let mut said = match driver.expressions.text().trim() {
            "" => format!("A driver of {peg}, with no expressions yet"),
            text => format!("A driver of {peg}: what it gives is added to the peg's own values\n\n{text}"),
        };
        if !driver.off && shot.amounts(driver, frame).failed {
            said.push_str("\n\n! On this frame a value it gives comes to no number, and adds nothing: a division by zero, or an input with no peg");
        }
        body.on_hover_text(said);
    } else if let Item::Deformer(_) = item {
        body.on_hover_text(
            "Bones: they bend the drawings of the layers they are wired to. Drag from the port under them to a layer to bend that one too, \
             or to a peg to have it follow the bones' end without being bent. Of the two ports at the left of their top, a peg wired into the first carries their start, as the body carries a limb; one in the second is their end's goal",
        );
    }
}

/// The ports under a box that a wire is dragged out of, each with the node it leaves and where it
/// is. The display has none, nor has the camera. A folded group's box has one for each of its
/// Port Out nodes, where their wires leave it, and the wire is dragged out of that node. A layer's
/// box has an output for each of its art layers too, to the left of its flat one, where its
/// Properties show them: a wire from one of them gives that art layer of the drawings alone. One
/// that carries a wire is always shown.
fn outputs(graph: &Graph, wires: &Wires, item: Item, node: Rect) -> Vec<(Item, Pos2, Option<ArtLayerKind>)> {
    let (shot, all) = (graph.shot, &wires.all);
    match item {
        Item::Display(_) | Item::Camera | Item::Driver(_) => Vec::new(),
        Item::Group(group) => {
            let out = graph.folded_ports(group, iskra_model::PORT_OUT).into_iter();
            out.map(|(port, part)| (Item::Effect(port), pos2(node.left() + node.width() * part, node.bottom()), None)).collect()
        }
        Item::Layer(id) => {
            let ports = shot.layer(id).is_some_and(|layer| layer.art_ports);
            let wired = |kind: ArtLayerKind| all.iter().any(|wire| wire.ends().0 == item && wire.art == Some(kind));
            let arts = ART_PORTS.iter().filter(|(kind, ..)| ports || wired(*kind));
            let arts = arts.map(|(kind, part, _)| (item, pos2(node.left() + node.width() * part, node.bottom()), Some(*kind)));
            std::iter::once((item, node.center_bottom(), None)).chain(arts).collect()
        }
        _ => vec![(item, node.center_bottom(), None)],
    }
}
