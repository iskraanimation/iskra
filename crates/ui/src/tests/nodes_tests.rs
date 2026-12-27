//! The node view and the nodes: wires, groups, effects, drivers.

use super::*;

#[test]
fn picked_nodes_are_switched_off_and_on_by_their_keys() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let shot = h.app.shot.unwrap();
    h.app.run("effect.new", json!({ "shot": shot.0, "kind": "transparency", "on": { "layer": layer.0 } }));
    assert_eq!(h.app.error, None);
    let effect = h.app.session.project().shots[0].effects[0].id;
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    let off = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        (shot.hidden.iter().copied().collect::<Vec<_>>(), !shot.effects[0].enabled)
    };
    // Nothing picked, nothing to switch.
    h.app.picked.clear();
    assert!(!enabled(&h, "node.switchOn") && !enabled(&h, "node.switchOff"));
    // A peg and an effect, picked together: off by the key, in one step, and still picked.
    h.app.picked = [peg.0, effect.0].into();
    assert!(!enabled(&h, "node.switchOn") && enabled(&h, "node.switchOff"));
    press(&mut h, Modifiers::NONE, Key::D);
    assert_eq!((off(&h), h.app.session.history().undo_label(), &h.app.error), ((vec![peg.0], true), Some("Switch Off"), &None));
    assert!(h.app.session.project().shots[0].hides(layer) && h.app.picked.len() == 2);
    assert!(enabled(&h, "node.switchOn") && !enabled(&h, "node.switchOff"));
    // One of them on again by hand: the key switches on the one that is left.
    h.app.run("effect.setEnabled", json!({ "effect": effect.0, "enabled": true }));
    press(&mut h, Modifiers::NONE, Key::A);
    assert_eq!((off(&h), h.app.session.history().undo_label()), ((vec![], false), Some("Switch On")));
    h.app.session.undo();
    assert_eq!(off(&h), (vec![peg.0], false));
}

#[test]
fn picked_nodes_are_copied_pasted_and_duplicated_from_the_edit_menu() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    let counts = |h: &Harness| (h.app.session.project().shots[0].layers.len(), h.app.session.project().shots[0].pegs.len());
    let was = counts(&h);
    // With nothing picked there is nothing to copy: the layer in hand alone is not taken.
    h.app.picked.clear();
    assert!(!enabled(&h, "edit.copy") && !enabled(&h, "edit.duplicate"));
    // The peg picked, as a click on it picks it: copied, and pasted alone, without what
    // it carries.
    h.app.picked = [peg.0].into();
    assert!(enabled(&h, "edit.copy") && enabled(&h, "edit.duplicate"));
    run(&mut h, "edit.copy");
    assert!(h.app.clipboard.nodes && h.app.error.is_none() && counts(&h) == was, "{:?}", h.app.error);
    run(&mut h, "edit.paste");
    assert_eq!((counts(&h), h.app.session.history().undo_label(), &h.app.error), ((was.0, was.1 + 1), Some("Paste Nodes"), &None));
    // The copy is the one picked, and not the peg it was copied from.
    assert!(h.app.picked.len() == 1 && !h.app.picked.contains(&peg.0) && !h.app.picked.contains(&layer.0), "{:?}", h.app.picked);
    // Duplicate does both in one step, by its key, on what is picked: the copy, here.
    press(&mut h, Modifiers::COMMAND, Key::D);
    assert_eq!((counts(&h), h.app.session.history().undo_label(), &h.app.error), ((was.0, was.1 + 2), Some("Duplicate Nodes"), &None));
    h.app.session.undo();
    h.app.session.undo();
    assert_eq!(counts(&h), was);
    // Paint that is selected comes first: copied, a paste lays paint again, not nodes.
    h.app.picked = [layer.0].into();
    (h.app.layer, h.app.peg) = (Some(layer), None);
    h.app.select_all();
    run(&mut h, "edit.copy");
    assert!(!h.app.clipboard.nodes);
    run(&mut h, "edit.paste");
    assert_eq!((counts(&h), &h.app.error), (was, &None));
}

#[test]
fn a_deformer_node_is_picked_alone_switched_off_and_lifted_off_its_wire() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let arm = h.app.layer.unwrap();
    let made = |h: &mut Harness, params: Value| iskra_model::DeformerId(h.app.run_for("deformer.new", params).unwrap()["id"].as_u64().unwrap());
    let envelope = made(&mut h, json!({ "layer": arm.0, "envelope": [[0, -40], [200, -40], [200, 40], [0, 40]] }));
    let curve = made(&mut h, json!({ "layer": arm.0, "curve": [[0, 0], [100, 0], [200, 0]], "over": true }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1.center();
    // A click on the envelope lights it alone, not the drawing it bends, and has it in hand.
    let on = at(&h, Item::Deformer(envelope));
    click(&mut h, on);
    h.frame(vec![]);
    assert_eq!((h.app.nodes.outlined.clone(), h.app.bones_in_hand), (vec![Item::Deformer(envelope)], Some((envelope, arm))));
    // D switches it off, A on again.
    press(&mut h, Modifiers::NONE, Key::D);
    assert!(shot(&h).deformer(envelope).unwrap().off && h.app.error.is_none());
    press(&mut h, Modifiers::NONE, Key::A);
    assert!(!shot(&h).deformer(envelope).unwrap().off);
    // Dragged with Alt held, it comes off its wire: the curve bends the arm alone.
    (0..40).for_each(|_| h.frame(vec![]));
    let (from, to) = (at(&h, Item::Deformer(envelope)), at(&h, Item::Deformer(envelope)) + egui::vec2(200.0, 60.0));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT };
    h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=20 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 20.0))]);
    }
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let now = shot(&h);
    assert_eq!((now.deformer_stack(now.layer(arm).unwrap().deformer), &h.app.error), (vec![curve], &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Take Deformer off Its Wire"));
    // Dropped with Alt held on the wire from the curve to the arm, it goes back into it.
    (0..40).for_each(|_| h.frame(vec![]));
    let from = at(&h, Item::Deformer(envelope));
    let wire = (at(&h, Item::Deformer(curve)) + at(&h, Item::Layer(arm)).to_vec2()) / 2.0;
    h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=20 {
        h.frame(vec![Event::PointerMoved(from + (wire - from) * (step as f32 / 20.0))]);
    }
    h.frame(vec![button(wire, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let now = shot(&h);
    assert_eq!((now.deformer_stack(now.layer(arm).unwrap().deformer), &h.app.error), (vec![envelope, curve], &None));
}

#[test]
fn a_double_click_in_the_node_view_renames_a_layer_and_a_peg_and_not_the_camera() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1.center();
    let double_click = |h: &mut Harness, at: Pos2| {
        (0..40).for_each(|_| h.frame(vec![]));
        click(h, at);
        click(h, at);
    };
    // What is typed goes after the name, and Enter keeps it, as one step.
    let (layer_name, peg_name) = (shot(&h).layer(layer).unwrap().name.clone(), shot(&h).peg(peg).unwrap().name.clone());
    for (item, was) in [(Item::Layer(layer), layer_name), (Item::Peg(peg), peg_name)] {
        let on = at(&h, item);
        double_click(&mut h, on);
        h.frame(vec![Event::Text(" 2".to_string())]);
        press(&mut h, Modifiers::NONE, Key::Enter);
        let now = match item {
            Item::Layer(id) => shot(&h).layer(id).unwrap().name.clone(),
            Item::Peg(id) => shot(&h).peg(id).unwrap().name.clone(),
            _ => unreachable!(),
        };
        assert_eq!((now, &h.app.error), (format!("{was} 2"), &None));
    }
    assert_eq!(h.app.session.history().undo_label(), Some("Rename Peg"));
    // The camera's name is its kind: a double click and typing change nothing.
    let steps = h.app.session.history().entries().len();
    let on = at(&h, Item::Camera);
    double_click(&mut h, on);
    h.frame(vec![Event::Text(" 2".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.app.session.history().entries().len(), steps);
}

#[test]
fn the_node_view_scrolls_over_a_box_and_moves_along_under_a_drag_at_its_edge() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let view = h.app.nodes.shown_in().expect("the node view is shown");
    // Scrolling with the pointer over a box moves the graph, as over the background.
    let before = at(&h, Item::Layer(layer));
    h.frame(vec![Event::PointerMoved(before.center())]);
    let wheel =
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -30.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE };
    h.frame(vec![wheel]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let scrolled = at(&h, Item::Layer(layer));
    assert!((scrolled.center().y - before.center().y + 30.0).abs() < 2.0 && scrolled.center().x == before.center().x, "{before:?} {scrolled:?}");

    // The peg's box dragged to the left edge and held there: the graph moves to the right
    // under it, and the box stays under the pointer.
    let (from, other) = (at(&h, Item::Peg(peg)).center(), at(&h, Item::Layer(layer)).center());
    let edge = Pos2::new(view.left() + 6.0, view.center().y);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (edge - from) * (step as f32 / 10.0))]);
    }
    for _ in 0..20 {
        h.frame(vec![]);
    }
    let moved = at(&h, Item::Layer(layer)).center();
    assert!(moved.x > other.x + 100.0, "{other:?} {moved:?}");
    assert!((at(&h, Item::Peg(peg)).center().x - edge.x).abs() < 20.0, "{:?}", at(&h, Item::Peg(peg)));
    h.frame(vec![button(edge, false)]);
    h.frame(vec![]);
    // Let go, it is where it was dragged to, further left of the layer than the view is wide.
    let apart = at(&h, Item::Layer(layer)).center().x - at(&h, Item::Peg(peg)).center().x;
    assert!((apart - (moved.x - edge.x)).abs() < 20.0 && h.app.error.is_none(), "{apart}");
}

#[test]
fn a_wire_from_a_layers_colour_art_output_carries_the_colour_art_alone() {
    use crate::nodes::Item;
    use iskra_model::{ArtLayerKind, Source};
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let mixed = iskra_model::CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let output = |h: &Harness, art| h.app.nodes.outputs.iter().find(|(item, of, _)| *item == Item::Layer(layer) && *of == art).map(|(.., at)| *at);
    // The layer's box has its flat output, and its art layers' only once they are shown,
    // by the switch in Properties under its art layers: one step.
    assert!(output(&h, None).is_some() && ArtLayerKind::ALL.into_iter().all(|kind| output(&h, Some(kind)).is_none()));
    h.app.open_panel(Panel::Properties);
    h.frame(vec![]);
    let switch = h.app.properties.drawn.art_ports.expect("Properties has the switch");
    assert!(h.app.properties.drawn.art_switches.iter().all(|(_, above)| above.bottom() <= switch.top()), "under the art layers' switches");
    click(&mut h, switch.center());
    let shown = h.app.session.project().layer(layer).unwrap().art_ports;
    assert_eq!((shown, h.app.session.history().undo_label()), (true, Some("Show Art Layer Ports")));
    h.frame(vec![]);
    let flat = output(&h, None).expect("the flat output");
    assert!(ArtLayerKind::ALL.into_iter().all(|kind| output(&h, Some(kind)).is_some_and(|at| at.x < flat.x && (at.y - flat.y).abs() < 1.0)));
    // A wire dragged from the colour art's output onto the composite takes it there alone.
    let from = output(&h, Some(ArtLayerKind::ColourArt)).unwrap();
    h.drag_between(from, at(&h, Item::Composite(mixed)).center());
    let inputs = |h: &Harness| h.app.session.project().shots[0].composite(mixed).unwrap().inputs.clone();
    assert_eq!((inputs(&h), &h.app.error), (vec![Source::Art(layer, ArtLayerKind::ColourArt)], &None));
    h.frame(vec![]);
    // Its wire leaves from that output.
    let wire = h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (Item::Layer(layer), Item::Composite(mixed))).expect("the wire is drawn");
    assert!(wire.2.distance(from) < 1.0, "{:?} from {from:?}", wire.2);
    // Its end dragged off onto nothing takes it away, and the flat output's wire stays.
    let end = wire.3;
    h.drag_between(end, end + egui::vec2(0.0, 160.0));
    assert_eq!((inputs(&h), &h.app.error), (vec![], &None));
    assert!(h.app.session.project().shots[0].composites[0].inputs.contains(&Source::Layer(layer)));
    // Hidden again, a port that carries a wire is still shown, and the others are not.
    h.app.run("node.connect", json!({ "node": Source::Art(layer, ArtLayerKind::LineArt), "to": mixed.0 }));
    h.app.run("layer.setArtPorts", json!({ "layer": layer.0, "shown": false }));
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(output(&h, Some(ArtLayerKind::LineArt)).is_some() && output(&h, Some(ArtLayerKind::ColourArt)).is_none());
}

#[test]
fn picked_nodes_are_wired_by_an_alt_click_and_a_wires_end_is_taken_to_another_node() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    let mixed = iskra_model::CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let wired = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().any(|(a, b, ..)| *a == from && *b == to);
    assert!(!wired(&h, Item::Layer(first), Item::Composite(mixed)));
    // Both layers picked, an Alt-click on the new composite wires both into it, as one step.
    h.app.picked = [first.0, second.0].into();
    h.frame(vec![]);
    let on = at(&h, Item::Composite(mixed)).center();
    let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    h.frame(vec![Event::PointerMoved(on)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), button(on, true, Modifiers::ALT)]);
    h.frame(vec![button(on, false, Modifiers::ALT)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert!(wired(&h, Item::Layer(first), Item::Composite(mixed)) && wired(&h, Item::Layer(second), Item::Composite(mixed)), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Connect Nodes"));
    h.app.session.undo();
    h.frame(vec![]);
    assert!(!wired(&h, Item::Layer(first), Item::Composite(mixed)) && !wired(&h, Item::Layer(second), Item::Composite(mixed)), "one step");

    // Two pegs picked, an Alt-click on a third makes the third the parent of both: a peg
    // that is clicked is what carries the picked, not what they carry.
    let pegs: Vec<PegId> = (0..3).map(|_| PegId(h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap())).collect();
    // Put where the view shows them, clear of the other boxes.
    let moves: Vec<Value> = pegs.iter().zip([[120.0, -250.0], [260.0, -250.0], [190.0, -295.0]]).map(|(peg, at)| json!({ "node": peg.0, "at": at })).collect();
    h.app.run("node.place", json!({ "moves": moves }));
    h.app.picked = [pegs[0].0, pegs[1].0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    let on = at(&h, Item::Peg(pegs[2])).center();
    h.frame(vec![Event::PointerMoved(on)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), button(on, true, Modifiers::ALT)]);
    h.frame(vec![button(on, false, Modifiers::ALT)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    let above = |h: &Harness, peg: PegId| shot(h).peg(peg).unwrap().parent;
    assert_eq!((above(&h, pegs[0]), above(&h, pegs[1]), above(&h, pegs[2]), &h.app.error), (Some(pegs[2]), Some(pegs[2]), None, &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Connect Nodes"));
    h.app.session.undo();
    assert_eq!((above(&h, pegs[0]), above(&h, pegs[1])), (None, None), "one step");
    for peg in pegs {
        h.app.run("peg.delete", json!({ "peg": peg.0 }));
    }
    h.frame(vec![]);
    // The wire that leaves a picked node is lit, and only that one.
    h.app.picked = [second.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    let leaving: Vec<Item> = h.app.nodes.leaving_chosen.iter().map(|(from, _)| *from).collect();
    assert!(!leaving.is_empty() && leaving.iter().all(|from| *from == Item::Layer(second)), "{:?}", h.app.nodes.leaving_chosen);
    // A box dragged out round all of it picks the display and the camera too, to be moved
    // with the rest; and they are left out of a group of what is picked.
    let view = h.app.nodes.shown_in().expect("the node view is shown");
    h.drag_between(view.left_top() + egui::vec2(4.0, 4.0), view.right_bottom() - egui::vec2(4.0, 4.0));
    let (shot_id, camera) = (shot(&h).id.0, shot(&h).camera.id.0);
    assert!(h.app.picked.contains(&shot_id) && h.app.picked.contains(&camera), "{:?}", h.app.picked);
    let ctx = h.ctx.clone();
    let nodes: Vec<u64> = h.app.picked.iter().copied().collect();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.new", json!({ "nodes": nodes }))]);
    assert_eq!((shot(&h).groups.len(), &h.app.error), (1, &None));
    assert!(!shot(&h).groups[0].members.contains(&camera) && !shot(&h).groups[0].members.contains(&shot_id));
    h.app.session.undo();
    h.app.picked.clear();
    h.frame(vec![]);
    // A peg over the first layer: the end of its wire, dragged off that layer onto the
    // second, makes the second the one it carries.
    h.app.picked.clear();
    (h.app.layer, h.app.peg) = (Some(first), None);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    let end = h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (Item::Peg(peg), Item::Layer(first))).expect("the peg is wired to the layer").3;
    let onto = at(&h, Item::Layer(second)).center();
    h.drag_between(end, onto);
    let parents = |h: &Harness| (shot(h).layer(first).unwrap().parent, shot(h).layer(second).unwrap().parent);
    assert_eq!((parents(&h), h.app.session.history().undo_label(), &h.app.error), ((None, Some(peg)), Some("Rewire"), &None));
    h.app.session.undo();
    assert_eq!(parents(&h), (Some(peg), None), "one step");
    // Hardly moved, the wire stays as it was; let go on nothing, it is taken away.
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    h.drag_between(end, end + egui::vec2(0.0, -9.0));
    assert_eq!((parents(&h), h.app.session.history().entries().len()), ((Some(peg), None), steps));
    h.drag_between(end, end + egui::vec2(70.0, -40.0));
    assert_eq!((parents(&h), h.app.session.history().entries().len(), &h.app.error), ((None, None), steps + 1, &None));
    h.app.session.undo();
    // One of several wires into a composite, dragged off it onto nothing, is taken away too.
    h.app.run("node.connect", json!({ "node": iskra_model::Source::Layer(first), "to": mixed.0 }));
    h.app.run("node.connect", json!({ "node": iskra_model::Source::Layer(second), "to": mixed.0 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let end = h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (Item::Layer(first), Item::Composite(mixed))).expect("it is wired in").3;
    h.drag_between(end, end + egui::vec2(70.0, -40.0));
    h.frame(vec![]);
    assert!(!wired(&h, Item::Layer(first), Item::Composite(mixed)) && wired(&h, Item::Layer(second), Item::Composite(mixed)), "{:?}", h.app.error);
}

#[test]
fn a_click_in_the_node_view_leaves_one_box_outlined_and_on_nothing_none() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let mixed = iskra_model::CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let pegs: Vec<PegId> = (0..2).map(|_| PegId(h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap())).collect();
    let moves: Vec<Value> = pegs.iter().zip([[120.0, -250.0], [300.0, -250.0]]).map(|(peg, at)| json!({ "node": peg.0, "at": at })).collect();
    h.app.run("node.place", json!({ "moves": moves }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let on = |h: &mut Harness, item: Item| {
        let pos = at(h, item).center();
        // Clear of the click before, which would make this one a double click.
        (0..30).for_each(|_| h.frame(vec![]));
        click(h, pos);
        h.frame(vec![]);
        h.app.nodes.outlined.clone()
    };
    // A peg, then another peg: the second alone.
    assert_eq!(on(&mut h, Item::Peg(pegs[0])), [Item::Peg(pegs[0])]);
    assert_eq!(on(&mut h, Item::Peg(pegs[1])), [Item::Peg(pegs[1])]);
    // A composite after a peg, and a peg after a composite: again the one that was clicked.
    assert_eq!(on(&mut h, Item::Composite(mixed)), [Item::Composite(mixed)]);
    assert_eq!(h.app.peg, Some(pegs[1]), "the peg stays the one in hand for the tools");
    assert_eq!(on(&mut h, Item::Peg(pegs[0])), [Item::Peg(pegs[0])]);
    let display = Item::Display(main_display(&h));
    assert_eq!(on(&mut h, display), [display]);
    assert_eq!(on(&mut h, Item::Layer(layer)), [Item::Layer(layer)]);
    // A click on nothing: none, and no layer to draw on.
    let view = h.app.nodes.shown_in().expect("the node view is shown");
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, view.left_top() + egui::vec2(6.0, 6.0));
    h.frame(vec![]);
    assert_eq!((h.app.nodes.outlined.len(), h.app.picked.len(), h.app.layer, &h.app.error), (0, 0, None, &None));
}

#[test]
fn a_driver_is_a_box_in_the_node_view_a_pegs_wire_dragged_onto_it_is_read_by_it() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    let peg =
        |h: &mut Harness, name: &str, parent: Option<u64>| h.app.run_for("peg.new", json!({ "name": name, "parent": parent })).unwrap()["id"].as_u64().unwrap();
    let car = peg(&mut h, "Car-P", None);
    let wheel = peg(&mut h, "Wheel-P", Some(car));
    let driver = h.app.run_for("driver.new", json!({ "peg": wheel })).unwrap()["id"].as_u64().unwrap();
    let driver = iskra_model::DriverId(driver);
    h.frame(vec![]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let wired = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().any(|(a, b, ..)| *a == from && *b == to);
    // Its wire goes into the side of its peg.
    assert!(wired(&h, Item::Driver(driver), Item::Peg(PegId(wheel))));
    assert!(at(&h, Item::Driver(driver)).right() <= at(&h, Item::Peg(PegId(wheel))).left() + 1.0, "beside its peg, at its left");
    // The car's wire dragged from its port onto the driver: the driver reads it as `car`.
    let (from, onto) = (at(&h, Item::Peg(PegId(car))).center_bottom(), at(&h, Item::Driver(driver)).center());
    h.drag_between(from, onto);
    let input = shot(&h).driver(driver).unwrap().inputs.first().cloned();
    assert_eq!((input.map(|input| (input.name, input.peg)), &h.app.error), (Some(("car".to_string(), Some(PegId(car)))), &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Add Driver Input"));
    h.frame(vec![]);
    assert!(wired(&h, Item::Peg(PegId(car)), Item::Driver(driver)));
    // Dragged, it stays where it is put; clicked, it is picked; *Delete Picked Nodes* takes
    // it away.
    let before = at(&h, Item::Driver(driver)).center();
    h.drag_between(before, before + egui::vec2(-30.0, -20.0));
    h.frame(vec![]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Node"), &None));
    let on = at(&h, Item::Driver(driver)).center();
    click(&mut h, on);
    assert_eq!(h.app.picked.iter().copied().collect::<Vec<_>>(), [driver.0]);
    run(&mut h, "node.deletePicked");
    assert!(shot(&h).drivers.is_empty() && h.app.error.is_none(), "{:?}", h.app.error);
    h.frame(vec![]);
    assert!(!h.app.nodes.boxes.iter().any(|(item, _)| *item == Item::Driver(driver)));
}

#[test]
fn a_drivers_names_in_properties_have_room_for_sixteen_letters() {
    let mut h = Harness::new();
    let car = h.app.run_for("peg.new", json!({ "name": "Car-P" })).unwrap()["id"].as_u64().unwrap();
    let wheel = h.app.run_for("peg.new", json!({ "name": "Wheel-P", "parent": car })).unwrap()["id"].as_u64().unwrap();
    let id = iskra_model::DriverId(h.app.run_for("driver.new", json!({ "peg": wheel })).unwrap()["id"].as_u64().unwrap());
    h.app.run("driver.setPreset", json!({ "driver": id.0, "preset": "Roll with Parent" }));
    h.app.picked = [id.0].into();
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let fields = h.app.properties.drawn.driver_fields.clone();
    assert!(!fields.is_empty(), "its names are drawn");
    let sixteen = h.ctx.fonts_mut(|fonts| fonts.layout_no_wrap("m".repeat(16), egui::FontId::monospace(12.0), egui::Color32::WHITE).size().x);
    assert!(fields.iter().all(|field| field.width() >= sixteen), "{fields:?} for {sixteen}");
}

#[test]
fn a_driver_is_set_in_properties_from_a_preset_its_expressions_and_its_parameters() {
    let mut h = Harness::new();
    let folder = tempfile::tempdir().unwrap();
    h.app.prefs_file = Some((folder.path().join("prefs.json"), Preferences::default()));
    let peg =
        |h: &mut Harness, name: &str, parent: Option<u64>| h.app.run_for("peg.new", json!({ "name": name, "parent": parent })).unwrap()["id"].as_u64().unwrap();
    let car = peg(&mut h, "Car-P", None);
    let wheel = peg(&mut h, "Wheel-P", Some(car));
    h.app.run("peg.setTransform", json!({ "peg": car, "frame": 0, "position": [0.0, 0.0], "animate": true }));
    h.app.run("peg.setTransform", json!({ "peg": car, "frame": 10, "position": [100.0, 0.0], "animate": true }));
    let id = iskra_model::DriverId(h.app.run_for("driver.new", json!({ "peg": wheel })).unwrap()["id"].as_u64().unwrap());
    let driver = |h: &Harness| h.app.session.project().shots[0].driver(id).unwrap().clone();
    let turned = |h: &Harness, frame: u32| {
        let shot = &h.app.session.project().shots[0];
        shot.pose(shot.peg(PegId(wheel)).unwrap(), frame).rotation
    };
    h.app.picked = [id.0].into();
    h.frame(vec![]);
    // A preset, from the list.
    h.app.run("driver.setPreset", json!({ "driver": id.0, "preset": "Roll with Parent" }));
    h.frame(vec![]);
    assert!((turned(&h, 10) - 100.0 / 50.0 * 180.0 / std::f64::consts::PI).abs() < 1e-9);
    // Expressions typed that read what it has not got are not set, and can't be.
    h.app.properties.driver_text = Some((id, "rotation = parent.x * speed".to_string()));
    h.frame(vec![]);
    let set = h.app.properties.drawn.driver_set.expect("the Set button");
    click(&mut h, set.center());
    assert_eq!((driver(&h).expressions.text().contains("travelled"), h.app.properties.driver_text.is_some()), (true, true));
    // Typed so that they read what it has, Set sets them, as one step.
    h.app.properties.driver_text = Some((id, "rotation = parent.x / radius".to_string()));
    h.frame(vec![]);
    let set = h.app.properties.drawn.driver_set.expect("the Set button");
    click(&mut h, set.center());
    assert_eq!(
        (driver(&h).expressions.text(), h.app.session.history().undo_label(), &h.app.error),
        ("rotation = parent.x / radius", Some("Set Driver Expressions"), &None)
    );
    assert_eq!((turned(&h, 10), driver(&h).preset.as_deref()), (2.0, None), "its own now, no preset's");
    // A parameter dragged, let go, is the project's.
    h.app.properties.driver_edit = Some((id, "radius".to_string(), 25.0));
    h.frame(vec![]);
    assert_eq!((turned(&h, 10), h.app.session.history().undo_label()), (4.0, Some("Set Driver Parameter")));
    // Saved as a preset, it is listed with the user's.
    h.app.save_driver_preset(&driver(&h), "My Roll");
    let own = h.app.user_driver_presets();
    assert_eq!((own.len(), own[0].name.as_str(), own[0].expressions.as_str(), &h.app.error), (1, "My Roll", "rotation = parent.x / radius", &None));
    assert_eq!(own[0].parameters[0].value, 25.0);
    // The peg it drives says so in Properties: what it adds on the frame showing.
    h.app.picked.clear();
    h.app.tools.frame = 10;
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Peg(PegId(wheel))), frame: 10 }]);
    h.frame(vec![]);
    assert_eq!(h.app.properties.drawn.driven, [(iskra_model::Driven::Rotation, 4.0)]);
}

#[test]
fn a_driver_is_found_by_the_search_on_the_peg_picked_and_its_box_says_when_it_fails() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    let wheel = h.app.run_for("peg.new", json!({ "name": "Wheel-P" })).unwrap()["id"].as_u64().unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    // With the peg picked, Enter over the view opens the search, which finds the Driver.
    let on = at(&h, Item::Peg(PegId(wheel))).center();
    click(&mut h, on);
    let free = on + egui::vec2(-200.0, -60.0);
    h.frame(vec![Event::PointerMoved(free)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("driver".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let made = shot(&h).driver_of(PegId(wheel)).map(|driver| driver.id).expect("a driver of the peg was made");
    assert_eq!(h.app.session.history().undo_label(), Some("Add Driver"));
    // Its expressions coming to no number on the frame showing, its box says so.
    h.app.run("driver.setExpressions", json!({ "driver": made.0, "expressions": "x = 1 / 0" }));
    h.frame(vec![]);
    assert!(h.app.nodes.tags_said.contains(&(Item::Driver(made), "!".to_string())));
    h.app.run("driver.setExpressions", json!({ "driver": made.0, "expressions": "x = 1" }));
    h.frame(vec![]);
    assert!(!h.app.nodes.tags_said.iter().any(|(item, _)| *item == Item::Driver(made)));
}

#[test]
fn the_camera_is_a_box_in_the_node_view_with_the_wire_of_the_peg_that_moves_it() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let wired = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().any(|(a, b, ..)| *a == from && *b == to);
    // From the start: the camera under its peg, the peg's wire going into it.
    let rig = shot(&h).camera.parent.expect("a shot's camera has its peg");
    assert!(wired(&h, Item::Peg(rig), Item::Camera) && at(&h, Item::Camera).top() > at(&h, Item::Peg(rig)).bottom());
    // A click on it takes the Camera tool in hand, which Properties shows the camera by.
    let on = at(&h, Item::Camera).center();
    click(&mut h, on);
    assert_eq!(h.app.tools.tool, Tool::Camera);
    // Another peg's wire dragged onto it: that peg moves the camera then.
    let other = PegId(h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    h.frame(vec![]);
    let (from, onto) = (at(&h, Item::Peg(other)).center_bottom(), at(&h, Item::Camera).center());
    h.drag_between(from, onto);
    assert_eq!((shot(&h).camera.parent, h.app.session.history().undo_label(), &h.app.error), (Some(other), Some("Parent Camera"), &None));
    h.frame(vec![]);
    assert!(wired(&h, Item::Peg(other), Item::Camera) && !wired(&h, Item::Peg(rig), Item::Camera));
    // Dragged, the box stays where it was put.
    let before = at(&h, Item::Camera).center();
    h.drag_between(before, before + egui::vec2(40.0, 30.0));
    h.frame(vec![]);
    let after = at(&h, Item::Camera).center();
    // But for the first points of the drag, which are a click's until it has gone far enough.
    assert!((after - before - egui::vec2(40.0, 30.0)).length() < 6.0 && h.app.error.is_none(), "{before:?} {after:?} {:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Move Node"));
}

#[test]
fn grouping_makes_the_groups_ports_and_a_port_goes_with_its_last_wire() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    // The clicks below are on wires where the layout puts them: the view arranges the nodes.
    h.app.nodes.arrange = true;
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // The layer grouped alone, as the menus group: the peg that carries it is outside, so
    // the group has a way in for it, and a way out for the layer's picture.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.new", json!({ "nodes": [layer.0], "ports": true }))]);
    h.frame(vec![]);
    h.frame(vec![]);
    let kinds = |h: &Harness| shot(h).effects.iter().map(|port| port.kind.clone()).collect::<Vec<_>>();
    assert_eq!((kinds(&h), &h.app.error), (vec!["portIn".to_string(), "portOut".to_string()], &None));
    let way_in = shot(&h).effects[0].id;
    assert_eq!((shot(&h).effects[0].parent, shot(&h).layer(layer).unwrap().parent), (Some(peg), Some(PegId(way_in.0))));
    // Neither is a node to add: the search finds no port.
    assert!(nodes::found("port").is_empty());
    // The wire from the peg into the port cut with Alt: the port has its other wire still.
    let middle = |h: &Harness, from: Item, to: Item| {
        let wire = h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (from, to)).unwrap_or_else(|| panic!("no wire: {:?}", h.app.nodes.wire_ends));
        wire.2 + (wire.3 - wire.2) * 0.5
    };
    let alt_click = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT };
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        h.frame(vec![]);
    };
    // The top of the graph is above what the view shows: it is scrolled down into sight.
    let view = h.app.nodes.shown_in().expect("the node view is shown");
    h.frame(vec![Event::PointerMoved(view.center())]);
    let wheel =
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 140.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE };
    h.frame(vec![wheel]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let on = middle(&h, Item::Peg(peg), Item::Effect(way_in));
    assert!(view.contains(on), "{on:?} in {view:?}");
    alt_click(&mut h, on);
    assert_eq!((shot(&h).effect(way_in).map(|port| port.parent), &h.app.error), (Some(None), &None));
    // Its last wire cut, the port is gone with it.
    let on = middle(&h, Item::Effect(way_in), Item::Layer(layer));
    assert!(view.contains(on), "{on:?} in {view:?}");
    alt_click(&mut h, on);
    assert_eq!((kinds(&h), shot(&h).layer(layer).unwrap().parent, &h.app.error), (vec!["portOut".to_string()], None, &None));
}

#[test]
fn a_folded_groups_box_is_wired_into_and_out_of_by_its_ports() {
    use crate::nodes::Item;
    use iskra_model::{CompositeId, Source};
    let mut h = Harness::new();
    h.app.nodes.arrange = true;
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.nodeView");
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // The layer grouped alone with its ports, and folded into one box.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.new", json!({ "nodes": [layer.0], "ports": true }))]);
    let group = shot(&h).groups[0].id;
    h.app.run("group.set", json!({ "group": group.0, "folded": true }));
    let other = CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let (way_in, way_out) = (shot(&h).effects[0].id, shot(&h).effects[1].id);
    for _ in 0..4 {
        h.frame(vec![]);
    }
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    // Out of the box by its one Port Out, in the middle of its bottom, into the composite.
    let (from, onto) = (at(&h, Item::Group(group)).center_bottom(), at(&h, Item::Composite(other)).center());
    h.drag_between(from, onto);
    assert_eq!((shot(&h).composite(other).unwrap().inputs.clone(), &h.app.error), (vec![Source::Effect(way_out)], &None));
    // Into the box from a new peg: its one Port In carries the first peg, so a second is
    // made, carrying the new one.
    run(&mut h, "peg.new");
    let second = h.app.peg.unwrap();
    // It is laid out to the right of what the view shows: the view is scrolled to it, and
    // down, so that the box is clear of the top edge, where a drag scrolls the view.
    let view = h.app.nodes.shown_in().expect("the node view is shown");
    h.frame(vec![Event::PointerMoved(view.center())]);
    let wheel =
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(-300.0, 60.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE };
    h.frame(vec![wheel]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let (from, onto) = (at(&h, Item::Peg(second)).center_bottom(), at(&h, Item::Group(group)).center());
    assert!(view.contains(from) && view.contains(onto), "{from:?} {onto:?} in {view:?}");
    h.drag_between(from, onto);
    let ins: Vec<_> = shot(&h).effects.iter().filter(|port| port.kind == iskra_model::PORT_IN).map(|port| (port.id, port.parent)).collect();
    assert_eq!((ins.len(), ins[0], ins[1].1, &h.app.error), (2, (way_in, Some(peg)), Some(second), &None));
    let ins_new = ins[1].0;
    assert!(shot(&h).group_nodes(group).contains(&ins[1].0.0), "the new port is in the group");
    // The wire from the new peg cut with Alt where it arrives at the box: it was its port's
    // only wire, and the port goes with it.
    h.frame(vec![]);
    let wire = |h: &Harness, from: Item, to: Item| {
        *h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (from, to)).unwrap_or_else(|| panic!("no wire: {:?}", h.app.nodes.wire_ends))
    };
    let (.., start, end) = wire(&h, Item::Peg(second), Item::Group(group));
    let on = start + (end - start) * 0.5;
    let button = |pressed| Event::PointerButton { pos: on, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT };
    h.frame(vec![Event::PointerMoved(on)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), button(true)]);
    h.frame(vec![button(false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let ins = shot(&h).effects.iter().filter(|port| port.kind == iskra_model::PORT_IN).count();
    assert_eq!((ins, shot(&h).effect(ins_new).is_none(), &h.app.error), (1, true, &None));
    // The wire out of the box taken off the composite onto nothing: it is cut, and the Port
    // Out stays, with its wire inside the group.
    h.frame(vec![]);
    let (.., end) = wire(&h, Item::Group(group), Item::Composite(other));
    h.drag_between(end, end + egui::vec2(0.0, 120.0));
    assert_eq!((shot(&h).composite(other).unwrap().inputs.clone(), &h.app.error), (vec![], &None));
    assert!(shot(&h).effect(way_out).is_some_and(|port| port.picture() == Some(Source::Layer(layer))));
    // A new layer's wire taken off the main composite and let go on the box: the Port In
    // carries a peg, so a new one takes the layer's picture.
    run(&mut h, "layer.new");
    let new = h.app.layer.unwrap();
    // The view scrolled down, for the box to be in it and clear of its top edge.
    let wheel =
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 100.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(view.center()), wheel]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let main = shot(&h).main_composite().unwrap();
    let (.., end) = wire(&h, Item::Layer(new), Item::Composite(main));
    let onto = at(&h, Item::Group(group)).center();
    assert!(view.contains(end) && view.contains(onto), "{end:?} {onto:?} in {view:?}");
    h.drag_between(end, onto);
    let taken = shot(&h).effects.iter().find(|port| port.kind == iskra_model::PORT_IN && port.picture() == Some(Source::Layer(new))).map(|port| port.id);
    assert!(taken.is_some_and(|port| shot(&h).group_nodes(group).contains(&port.0)), "{:?}", shot(&h).effects);
    assert!(!shot(&h).composite(main).unwrap().inputs.contains(&Source::Layer(new)) && h.app.error.is_none(), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Rewire"));
}

#[test]
fn a_composite_says_its_ordering_on_its_box_and_in_properties() {
    use crate::nodes::Item;
    use iskra_model::CompositeId;
    let mut h = Harness::new();
    let mixed = CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let said = |h: &Harness| h.app.nodes.tags_said.iter().find(|(item, _)| *item == Item::Composite(mixed)).map(|(_, said)| said.clone());
    assert_eq!(said(&h).as_deref(), Some("3D"));
    h.app.run("composite.setOrdering", json!({ "composite": mixed.0, "ordering": "2d", "rightFirst": true }));
    h.frame(vec![]);
    assert_eq!(said(&h).as_deref(), Some("2D Right"));
    let composite = h.app.session.project().shots[0].composite(mixed).unwrap().clone();
    assert_eq!(nodes::ordering_title(&composite), "2D, Right on Top");
    // Picked alone, Properties is the composite's, and draws without a fault.
    h.app.picked = [mixed.0].into();
    run(&mut h, "panel.properties");
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
}

#[test]
fn sends_that_have_one_tag_say_which_is_read() {
    use crate::nodes::Item;
    use iskra_model::EffectId;
    let mut h = Harness::new();
    let send = |h: &mut Harness, name: &str| EffectId(h.app.run_for("effect.new", json!({ "kind": "send", "name": name })).unwrap()["id"].as_u64().unwrap());
    let (first, second) = (send(&mut h, "Arm"), send(&mut h, "Leg"));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let said = |h: &Harness, id: EffectId| h.app.nodes.tags_said.iter().find(|(item, _)| *item == Item::Effect(id)).map(|(_, said)| said.clone());
    assert_eq!((said(&h, first).as_deref(), said(&h, second).as_deref()), (Some("tag: Arm"), Some("tag: Leg")));
    h.app.run("effect.set", json!({ "effect": second.0, "param": "tag", "value": "Arm" }));
    h.frame(vec![]);
    assert_eq!(said(&h, first).as_deref(), Some("tag: Arm, read here; another Send has it too"));
    assert_eq!(said(&h, second).as_deref(), Some("tag: Arm, not read: Arm has it first"));
    let shot = h.app.session.project().shots[0].clone();
    assert_eq!(shot.tag_shared(shot.effect(second).unwrap()).map(|send| send.id), Some(first));
}

#[test]
fn a_wires_end_is_taken_from_one_composite_to_another() {
    use crate::nodes::Item;
    use iskra_model::{CompositeId, Source};
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let other = CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let main = shot(&h).main_composite().unwrap();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let end = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (from, to)).expect("the wire is there").3;
    let stacked = |h: &Harness, composite: CompositeId| shot(h).composite(composite).unwrap().inputs.clone();
    // The one layer of the main composite, taken to the other composite.
    let (from, onto) = (end(&h, Item::Layer(first), Item::Composite(main)), at(&h, Item::Composite(other)).center());
    h.drag_between(from, onto);
    assert_eq!((stacked(&h, main), stacked(&h, other), &h.app.error), (vec![], vec![Source::Layer(first)], &None));
    // Back, and with a second layer beside it in the main composite: one of two taken over.
    h.app.session.undo();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(stacked(&h, main).len(), 2);
    let (from, onto) = (end(&h, Item::Layer(second), Item::Composite(main)), at(&h, Item::Composite(other)).center());
    h.drag_between(from, onto);
    assert_eq!((stacked(&h, main), stacked(&h, other), &h.app.error), (vec![Source::Layer(first)], vec![Source::Layer(second)], &None));
    // A composite's own wire: the other composite goes into the main one, and is taken
    // from there to a third.
    h.app.run("node.connect", json!({ "node": { "composite": other.0 }, "to": main.0 }));
    let third = CompositeId(h.app.run_for("composite.new", json!({})).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    h.frame(vec![]);
    let (from, onto) = (end(&h, Item::Composite(other), Item::Composite(main)), at(&h, Item::Composite(third)).center());
    h.drag_between(from, onto);
    assert_eq!((stacked(&h, main), stacked(&h, third), &h.app.error), (vec![Source::Layer(first)], vec![Source::Composite(other)], &None));
}

#[test]
fn nodes_stay_where_they_were_laid_out_unless_the_view_arranges_them() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1.center();
    let was = at(&h, Item::Layer(layer));
    // A second layer beside it in the composite: the layout would move the first aside,
    // and by hand it stays.
    run(&mut h, "layer.new");
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(at(&h, Item::Layer(layer)), was);
    // Arranged by the view, it is where the layout has it, and goes back to moving.
    h.app.nodes.arrange = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let arranged = at(&h, Item::Layer(layer));
    assert!((arranged.x - was.x).abs() > 20.0, "{was:?} {arranged:?}");
    // By hand again, all stay where they are now.
    h.app.nodes.arrange = false;
    h.frame(vec![]);
    run(&mut h, "layer.new");
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(at(&h, Item::Layer(layer)), arranged);
    assert_eq!(h.app.error, None);
}

#[test]
fn an_open_group_is_framed_in_its_own_colour() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let one = h.app.run_for("group.new", json!({ "nodes": [layer.0], "name": "One" })).unwrap()["id"].as_u64().unwrap();
    let two = h.app.run_for("group.new", json!({ "nodes": [peg.0], "name": "Two" })).unwrap()["id"].as_u64().unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let colour = |h: &Harness, group: u64| h.app.nodes.frame_colours.iter().find(|(id, _)| id.0 == group).expect("the group's frame").1;
    let kinds = colour(&h, one);
    assert_eq!(colour(&h, two), kinds, "both of the group kind's colour");
    // Each of the colour set by Colour in its menu, and back to its kind's.
    h.app.run("node.setColour", json!({ "nodes": [one], "colour": [219, 68, 55] }));
    h.app.run("node.setColour", json!({ "nodes": [two], "colour": [66, 133, 244] }));
    h.frame(vec![]);
    assert_eq!((colour(&h, one), colour(&h, two)), (egui::Color32::from_rgb(219, 68, 55), egui::Color32::from_rgb(66, 133, 244)));
    h.app.run("node.setColour", json!({ "nodes": [one] }));
    h.frame(vec![]);
    assert_eq!((colour(&h, one), &h.app.error), (kinds, &None));
}

#[test]
fn a_node_added_over_an_open_group_goes_into_it() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let group = h.app.run_for("group.new", json!({ "nodes": [peg.0, layer.0], "name": "Rig" })).unwrap()["id"].as_u64().unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let frame = h.app.nodes.frames[0].1;
    // Between the peg's box and the layer's, off to the side, the frame is bare.
    let bare = egui::pos2(frame.left() + 8.0, frame.center().y);
    click(&mut h, bare);
    assert!(h.app.picked.is_empty());
    h.frame(vec![Event::PointerMoved(bare)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("transp".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].clone();
    let [made] = &shot.effects[..] else { panic!("one node was added: {:?} {:?}", shot.effects, h.app.error) };
    assert!(shot.group(iskra_model::GroupId(group)).unwrap().members.contains(&made.id.0), "{:?}", shot.groups);
    // So does a layer, a peg or a composite that the view's menu makes there.
    let ctx = h.ctx.clone();
    for id in ["layer.new", "peg.new", "composite.new"] {
        let before = h.app.session.project().shots[0].group(iskra_model::GroupId(group)).unwrap().members.len();
        h.app.timeline_actions(&ctx, vec![timeline::Action::Run(id, json!({ "shot": shot.id.0, "group": group }))]);
        let after = h.app.session.project().shots[0].group(iskra_model::GroupId(group)).unwrap().members.len();
        assert_eq!((after, &h.app.error), (before + 1, &None), "{id}");
    }
}

#[test]
fn nodes_dragged_with_alt_cross_the_edge_of_a_group_and_its_ports_follow() {
    use crate::nodes::Item;
    use iskra_model::{GroupId, Source};
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let new = |h: &mut Harness| LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let (second, third) = (new(&mut h), new(&mut h));
    let group = GroupId(h.app.run_for("group.new", json!({ "nodes": [second.0], "name": "Rig", "ports": true })).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    for (node, at) in [(peg.0, [-150.0, -160.0]), (first.0, [-150.0, -60.0]), (second.0, [80.0, -60.0]), (third.0, [-150.0, 0.0])] {
        h.app.run("node.place", json!({ "node": node, "at": at }));
    }
    h.frame(vec![]);
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("its box").1.center();
    let frame = |h: &Harness| h.app.nodes.frames.iter().find(|(id, ..)| *id == group).expect("the group's frame").1;
    let of = |h: &Harness, node: u64| shot(h).group_of(node).map(|group| group.id);
    let drag = |h: &mut Harness, from: Pos2, to: Pos2, modifiers: Modifiers| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for step in 1..=20 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 20.0))]);
        }
        let over = h.app.nodes.crossing;
        h.frame(vec![button(to, false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        h.frame(vec![]);
        over
    };
    // Where there is nothing but the frame of the group; and where there is nothing.
    let inside = |h: &Harness| frame(h).left_center() + egui::vec2(6.0, 0.0);
    let stacked = shot(&h).stack();
    let ports = |h: &Harness| shot(h).effects.len();
    assert_eq!(ports(&h), 1, "the second layer's way out");

    // Without Alt it is only moved.
    let (from, to) = (at(&h, Item::Layer(first)), inside(&h));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!((of(&h, first.0), h.app.session.history().undo_label()), (None, Some("Move Node")));
    h.app.session.undo();
    h.frame(vec![]);
    // With Alt it goes in, in one step: its picture goes out by a port and its peg comes in
    // by one, and what is shown is as it was.
    let steps = h.app.session.history().entries().len();
    let (from, to) = (at(&h, Item::Layer(first)), inside(&h));
    assert_eq!(drag(&mut h, from, to, Modifiers::ALT), Some(Some(group)));
    assert_eq!((of(&h, first.0), h.app.session.history().undo_label(), &h.app.error), (Some(group), Some("Move into Group"), &None));
    assert_eq!((h.app.session.history().entries().len(), ports(&h), shot(&h).stack()), (steps + 1, 3, stacked.clone()));
    let carried = shot(&h).layer(first).unwrap().parent.unwrap();
    assert!(carried != peg && shot(&h).peg_above(Some(carried)).map(|peg| peg.id) == Some(peg));
    // The peg goes in too, and keeps hold of its layer: the port between them is gone.
    let (from, to) = (at(&h, Item::Peg(peg)), inside(&h));
    drag(&mut h, from, to, Modifiers::ALT);
    assert_eq!((of(&h, peg.0), shot(&h).layer(first).unwrap().parent, ports(&h), &h.app.error), (Some(group), Some(peg), 2, &None));
    // A little way with Alt, still in the frame, crosses nothing.
    let from = at(&h, Item::Layer(second));
    assert_eq!(drag(&mut h, from, from + egui::vec2(12.0, 0.0), Modifiers::ALT), None);
    assert_eq!(of(&h, second.0), Some(group));
    // Both picked and dragged out: the frame stays where it was, and they are out of it.
    h.app.picked = [peg.0, first.0].into();
    h.frame(vec![]);
    let (from, to) = (at(&h, Item::Layer(first)), frame(&h).left_center() - egui::vec2(40.0, 0.0));
    assert_eq!(drag(&mut h, from, to, Modifiers::ALT), Some(None));
    assert_eq!((of(&h, first.0), of(&h, peg.0), h.app.session.history().undo_label()), (None, None, Some("Move out of Group")));
    assert_eq!((ports(&h), shot(&h).layer(first).unwrap().parent, shot(&h).stack(), &h.app.error), (1, Some(peg), stacked.clone(), &None));
    // Onto a folded group's box it goes in as well.
    h.app.run("group.set", json!({ "group": group.0, "folded": true }));
    h.frame(vec![]);
    let (from, to) = (at(&h, Item::Layer(third)), at(&h, Item::Group(group)));
    assert_eq!(drag(&mut h, from, to, Modifiers::ALT), Some(Some(group)));
    assert_eq!((of(&h, third.0), shot(&h).stack(), &h.app.error), (Some(group), stacked.clone(), &None));
    // The last one out takes the group with it.
    h.app.run("group.set", json!({ "group": group.0, "folded": false }));
    h.app.picked = [second.0, third.0].into();
    h.frame(vec![]);
    let (from, to) = (at(&h, Item::Layer(second)), frame(&h).right_center() + egui::vec2(40.0, 0.0));
    assert_eq!(drag(&mut h, from, to, Modifiers::ALT), Some(None));
    assert!(shot(&h).groups.is_empty() && shot(&h).effects.is_empty() && h.app.error.is_none(), "{:?}", h.app.error);
    assert_eq!(shot(&h).stack(), stacked);
    assert!(!shot(&h).composites[0].inputs.iter().any(|input| matches!(input, Source::Effect(_))));
}

#[test]
fn a_groups_own_composite_is_put_under_what_it_gathers() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let (a, b) = (at(&h, Item::Layer(first)), at(&h, Item::Layer(second)));
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.new", json!({ "nodes": [first.0, second.0], "composite": true, "ports": true }))]);
    h.frame(vec![]);
    let own = shot(&h).groups[0].members.iter().copied().find(|member| shot(&h).composite(iskra_model::CompositeId(*member)).is_some());
    let own = iskra_model::CompositeId(own.expect("the group has a composite of its own"));
    assert_eq!(h.app.error, None);
    let put = at(&h, Item::Composite(own));
    assert!(put.top() > a.bottom().max(b.bottom()), "below both: {put:?} {a:?} {b:?}");
    assert!((put.center().x - (a.center().x + b.center().x) / 2.0).abs() < 2.0, "between them across: {put:?} {a:?} {b:?}");
}

#[test]
fn a_group_is_deleted_with_all_that_is_in_it_as_one_step() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "layer.new");
    let other = h.app.layer.unwrap();
    let group = h.app.run_for("group.new", json!({ "nodes": [peg.0, layer.0], "name": "Rig" })).unwrap()["id"].as_u64().unwrap();
    let left = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        (shot.layers.iter().map(|layer| layer.id).collect::<Vec<_>>(), shot.pegs.len(), shot.groups.len())
    };
    // From its own menu, the group goes with the peg and the layer in it.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.delete", json!({ "group": group, "contents": true }))]);
    h.frame(vec![]);
    assert_eq!((left(&h), &h.app.error), ((vec![other], 0, 0), &None));
    h.app.session.undo();
    assert_eq!(left(&h).1, 1, "one step");
    assert_eq!((left(&h).0.len(), left(&h).2), (2, 1));
    // Picked with a layer outside it, a Delete on that layer takes the group and all in it.
    run(&mut h, "layer.new");
    let third = h.app.layer.unwrap();
    h.app.picked = [group, other.0].into();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("layer.delete", json!({ "layer": other.0 }))]);
    h.frame(vec![]);
    assert_eq!((left(&h), &h.app.error), ((vec![third], 0, 0), &None));
    // A group with its ports: they go with the group, and are not deleted again after.
    h.app.session.undo();
    h.app.run("group.delete", json!({ "group": group }));
    let made = h.app.run_for("group.new", json!({ "nodes": [peg.0, layer.0, third.0], "name": "Prop", "ports": true })).unwrap();
    let prop = made["id"].as_u64().unwrap();
    assert!(h.app.session.project().shots[0].effects.iter().any(|effect| h.app.session.project().shots[0].is_port(effect.id.0)), "it has ports");
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.delete", json!({ "group": prop, "contents": true }))]);
    let shot = h.app.session.project().shots[0].clone();
    assert_eq!((h.app.error.clone(), shot.layer(third).is_none(), shot.effects.len()), (None, true, 0));
    h.app.session.undo();
    // Ungrouping is as it was: what is in the group stays.
    h.app.session.undo();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("group.delete", json!({ "group": group }))]);
    assert_eq!((left(&h).0.len(), left(&h).1, left(&h).2), (3, 1, 0));
}

#[test]
fn properties_shows_the_camera_only_when_it_is_in_hand() {
    let mut h = Harness::new();
    h.frame(vec![]);
    assert!(h.app.layer.is_some() && !h.app.properties.drawn.camera, "a layer is in hand: the panel is the layer's");
    // With the Camera tool the panel is the camera's.
    h.app.tools.tool = Tool::Camera;
    h.frame(vec![]);
    assert!(h.app.properties.drawn.camera);
    h.app.tools.tool = Tool::Brush;
    h.frame(vec![]);
    assert!(!h.app.properties.drawn.camera);
    // The peg that moves the camera has the camera under its own values; another peg has not.
    h.app.add_camera_peg();
    h.frame(vec![]);
    assert!(h.app.properties.drawn.camera && !h.app.properties.drawn.fields.is_empty());
    run(&mut h, "peg.new");
    h.frame(vec![]);
    assert!(!h.app.properties.drawn.camera);
}

#[test]
fn an_effect_node_is_seen_in_the_viewport_and_set_in_properties() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let tiles = h.app.viewport.tiles_shown();
    assert!(tiles > 0 && h.app.viewport.through_shown == (0, 0));
    // Added as the node view's menu adds it: on the wire that leaves the layer.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Run("effect.new", json!({ "kind": "transparency", "on": { "layer": layer.0 } }))]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let node = shot(&h).effects[0].id;
    // What goes through it is shown as the one picture the node makes, not from tiles;
    // the picture is made once and shown again while the shot stays the same.
    assert_eq!((h.app.viewport.through_shown, h.app.viewport.tiles_shown(), &h.app.error), ((1, 1), 0, &None));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.through_shown, (1, 0));
    // In the node view it lies between the layer and the composite.
    let places = nodes::layout(&shot(&h));
    let (above, at, below) =
        (places[&nodes::Item::Layer(layer)], places[&nodes::Item::Effect(node)], places[&nodes::Item::Composite(shot(&h).composites[0].id)]);
    assert!(above.y < at.y && at.y < below.y, "{above:?} {at:?} {below:?}");

    // Picked alone, Properties shows its parameters; a number let go is the project's.
    h.app.picked = [node.0].into();
    h.frame(vec![]);
    h.app.properties.effect_edit = Some((node, "amount".to_string(), 80.0));
    h.frame(vec![]);
    let amount = |h: &Harness, frame: u32| shot(h).effect(node).unwrap().number("amount", frame);
    assert_eq!((amount(&h, 0), h.app.session.history().undo_label(), &h.app.error, &h.app.properties.effect_edit), (80.0, Some("Set Effect"), &None, &None));
    assert_eq!(h.app.viewport.input.live_effect, Some((node, "amount".to_string(), iskra_model::Value::Number(80.0))), "shown while in hand");
    h.frame(vec![]);
    assert_eq!((h.app.viewport.through_shown.0, &h.app.viewport.input.live_effect), (1, &None), "and the picture is of the node as it is now");
    // Keyed, a number that is changed on another frame is keyed there.
    h.app.run("effect.setKey", json!({ "effect": node.0, "frame": 0 }));
    h.app.tools.frame = 10;
    h.frame(vec![]);
    h.app.properties.effect_edit = Some((node, "amount".to_string(), 20.0));
    h.frame(vec![]);
    assert_eq!((amount(&h, 0), amount(&h, 10), &h.app.error), (80.0, 20.0, &None));
    // A number in hand is what the viewport shows, on every frame, before the project has it.
    h.app.viewport.input.live_effect = Some((node, "amount".to_string(), iskra_model::Value::Number(50.0)));
    let posed = h.app.viewport.posed(&h.app.session.project().shots[0]).into_owned();
    assert_eq!((posed.effect(node).unwrap().number("amount", 0), posed.effect(node).unwrap().number("amount", 10), amount(&h, 10)), (50.0, 50.0, 20.0));
    h.app.viewport.input.live_effect = None;
    // Switched off, the layer is drawn from its tiles again.
    h.app.run("effect.setEnabled", json!({ "effect": node.0, "enabled": false }));
    h.frame(vec![]);
    assert!(h.app.viewport.through_shown == (0, 0) && h.app.viewport.tiles_shown() > 0);
    // A Visible node shows what comes into it from its tiles, as it came; switched to
    // hidden on a frame, nothing of it is in the viewport there. Its switch has a row in
    // Properties as any parameter has.
    let visible = h.app.run_for("effect.new", json!({ "kind": "visible", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    h.app.picked = [visible].into();
    h.frame(vec![]);
    assert!(h.app.viewport.through_shown == (0, 0) && h.app.viewport.tiles_shown() > 0 && h.app.error.is_none());
    h.app.run("effect.setKey", json!({ "effect": visible, "frame": 0 }));
    h.app.run("effect.set", json!({ "effect": visible, "param": "shown", "frame": 10, "value": false }));
    h.frame(vec![]);
    assert_eq!((h.app.viewport.tiles_shown(), &h.app.error), (0, &None), "hidden on the frame that is showing");
    h.app.tools.frame = 5;
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() > 0, "and shown on one before");
}

#[test]
fn a_style_node_is_seen_in_the_viewport_and_lists_the_palettes_and_styles_in_properties() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.run("palette.addStyle", json!({ "name": "Night" }));
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Run("effect.new", json!({ "kind": "style", "on": { "layer": layer.0 } }))]);
    h.frame(vec![]);
    let node = h.app.session.project().shots[0].effects[0].id;
    assert_eq!((h.app.viewport.through_shown.0, &h.app.error), (1, &None), "what goes through is the node's one picture");
    // Picked, Properties offers the styles by name, with one of a name no palette has
    // marked; neither is refused.
    assert_eq!(h.app.session.project().palette.style_names(""), ["Night"]);
    h.app.picked = [node.0].into();
    for style in ["Night", "Dusk", ""] {
        h.app.run("effect.set", json!({ "effect": node.0, "param": "style", "value": style }));
        h.frame(vec![]);
        assert_eq!((h.app.session.project().shots[0].effect(node).unwrap().text("style"), &h.app.error), (style.to_string(), &None));
    }
    // And the palettes by name, with the styles of the one picked.
    h.app.run("palette.new", json!({ "name": "Hero" }));
    for palette in ["Hero", "Sky", ""] {
        h.app.run("effect.set", json!({ "effect": node.0, "param": "palette", "value": palette }));
        h.frame(vec![]);
        assert_eq!((h.app.session.project().shots[0].effect(node).unwrap().text("palette"), &h.app.error), (palette.to_string(), &None));
    }
    assert!(h.app.session.project().palette.style_names("Hero").is_empty());
}

#[test]
fn an_effect_node_that_can_be_keyed_has_a_row_on_the_timeline() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    let node = h.app.run_for("effect.new", json!({ "kind": "transparency", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    let node = iskra_model::EffectId(node);
    h.frame(vec![]);
    // It can be keyed, so it has a row before it has a key.
    assert!(matches!(h.app.timeline.effect_names[..], [(named, _)] if named == node), "{:?}", h.app.timeline.effect_names);
    h.app.run("effect.setKey", json!({ "effect": node.0, "frame": 0 }));
    h.app.run("effect.set", json!({ "effect": node.0, "param": "amount", "value": 100, "frame": 10 }));
    h.frame(vec![]);
    // Keyed, its row is under its layer's, with its keys and the line between them.
    let [(named, name)] = h.app.timeline.effect_names[..] else { panic!("one effect row: {:?}", h.app.timeline.effect_names) };
    let layer_name = h.app.timeline.names.iter().find(|(of, _)| *of == Node::Layer(layer)).unwrap().1;
    assert!(named == node && name.top() > layer_name.top() && name.left() > layer_name.left());
    let mark = |h: &Harness, frame: u32| h.app.timeline.effect_key_marks.iter().find(|(of, at, _)| (*of, *at) == (node, frame)).expect("the key has a mark").2;
    assert!((mark(&h, 0).center().y - name.center().y).abs() < 2.0, "{:?} beside {name:?}", mark(&h, 0));
    assert!(h.app.timeline.tweens.contains(&(node.0, 0, 10)));
    // A key is dragged along its row, as a peg's is.
    let keys = |h: &Harness| h.app.session.project().shots[0].effect(node).unwrap().key_frames(None).into_iter().collect::<Vec<_>>();
    let from = mark(&h, 10).center();
    h.drag_between(from, from + egui::vec2(64.0, 0.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label(), &h.app.error), (vec![0, 14], Some("Move Keyframe"), &None));
    // A click on a key goes to it and picks the node, which Properties then shows; the
    // switch between held and animated works on it.
    let on = mark(&h, 0).center();
    click(&mut h, on);
    assert_eq!((h.app.tools.frame, h.app.picked.iter().copied().collect::<Vec<_>>(), h.app.layer), (0, vec![node.0], Some(layer)));
    run(&mut h, "key.switchHeld");
    let out = h.app.session.project().shots[0].effect(node).unwrap().interp(0, None).unwrap().1;
    assert_eq!((out, &h.app.error), (Interp::Hold, &None));
    assert!(!h.app.timeline.tweens.contains(&(node.0, 0, 14)));
    // Its last key gone, its row stays, as it can be keyed again.
    h.app.run("effect.removeKey", json!({ "effect": node.0, "frame": 0 }));
    h.app.run("effect.removeKey", json!({ "effect": node.0, "frame": 14 }));
    h.frame(vec![]);
    assert!(h.app.timeline.effect_names.len() == 1 && h.app.error.is_none());
}

#[test]
fn a_colour_corrections_curves_are_drawn_in_properties() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Run("effect.new", json!({ "kind": "colourCorrection", "on": { "layer": layer.0 } }))]);
    let node = h.app.session.project().shots[0].effects[0].id;
    let curves = |h: &Harness| h.app.session.project().shots[0].effect(node).unwrap().curves("curves");
    // Picked alone, Properties shows the node, and under its numbers the square.
    h.app.picked = [node.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    // The panel is longer than its place: scrolled down, the square is all in the window.
    let below = h.app.properties.tone_curves.area.expect("the curves have their square");
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -400.0));
    h.frame(vec![Event::PointerMoved(egui::pos2(below.center().x, 500.0))]);
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let area = h.app.properties.tone_curves.area.unwrap();
    assert!(area.bottom() < 690.0 && area.top() < below.top(), "{area:?}");
    let steps = h.app.session.history().entries().len();
    // A drag from the middle of the straight line, up: a point is made there and lifted,
    // and it is the project's when it is let go, in one step.
    h.drag_between(area.center(), area.center() - egui::vec2(0.0, area.height() / 4.0));
    let master = curves(&h).master;
    assert_eq!((master.len(), h.app.session.history().entries().len(), &h.app.error), (3, steps + 1, &None), "{master:?}");
    assert!((master[1][0] - 0.5).abs() < 0.02 && (master[1][1] - 0.75).abs() < 0.02, "{master:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.properties.curves_edit), (Some("Set Effect"), &None));
    // The point is taken hold of again where it is, and moved: still three points.
    let point = egui::pos2(area.center().x, area.center().y - area.height() / 4.0);
    h.drag_between(point, point + egui::vec2(area.width() / 8.0, 0.0));
    let master = curves(&h).master;
    assert!(master.len() == 3 && (master[1][0] - 0.625).abs() < 0.02, "{master:?}");
    // It is picked, and its numbers are typed: the tone it gives out set to 64 of 255, as
    // one step.
    assert_eq!(h.app.properties.tone_curves.picked, Some(1));
    assert!(h.app.properties.tone_curves.fields.is_some(), "the picked point's numbers are shown");
    let steps = h.app.session.history().entries().len();
    // Scrolled further, so that they are well inside the panel.
    h.frame(vec![Event::PointerMoved(area.center())]);
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let (_, out) = h.app.properties.tone_curves.fields.unwrap();
    click(&mut h, out.center());
    h.frame(vec![Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }]);
    h.frame(vec![Event::Text("64".to_string())]);
    h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    h.frame(vec![]);
    let master = curves(&h).master;
    assert!((master[1][1] - 64.0 / 255.0).abs() < 1e-6 && (master[1][0] - 0.625).abs() < 0.02, "{master:?}");
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps + 1, &None));
    // Another of the four is shown, and drawn on alone.
    let area = h.app.properties.tone_curves.area.unwrap();
    h.app.properties.tone_curves.channel = 3;
    h.frame(vec![]);
    h.drag_between(area.center(), area.center() + egui::vec2(0.0, area.height() / 4.0));
    let all = curves(&h);
    assert!(all.master.len() == 3 && all.blue.len() == 3 && all.red.is_empty() && (all.blue[1][1] - 0.25).abs() < 0.02, "{all:?}");
}

#[test]
fn a_node_is_found_by_search_dropped_on_a_wire_and_coloured_in_the_node_view() {
    use crate::nodes::Item;
    use iskra_model::Source;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let composite = shot(&h).composites[0].id;
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    // The search finds kinds by any words of their category and name.
    assert_eq!(nodes::found("colour transp").iter().map(|kind| kind.id).collect::<Vec<_>>(), ["transparency"]);
    assert!(nodes::found("zzz").is_empty() && !nodes::found("").is_empty());

    // With nothing picked, Enter over the view opens the search; what is typed is found,
    // and Enter adds it where the search was opened, wired to nothing.
    let free = at(&h, Item::Display(main_display(&h))).center() + egui::vec2(170.0, -30.0);
    click(&mut h, free);
    assert!(h.app.picked.is_empty());
    h.frame(vec![Event::PointerMoved(free)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("transp".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let [made] = &shot(&h).effects[..] else { panic!("one node was added: {:?} {:?}", shot(&h).effects, h.app.error) };
    let node = made.id;
    assert_eq!((made.picture(), made.kind.as_str(), &h.app.error), (None, "transparency", &None));
    let put = at(&h, Item::Effect(node));
    assert!((put.center() - free).length() < 2.0, "{put:?} {free:?}");

    // Its box let go with Alt on the wire from the layer to the composite puts it on that wire.
    let (from, to) = (at(&h, Item::Layer(layer)).center_bottom(), at(&h, Item::Composite(composite)).center_top());
    let on_wire = from + (to - from) * 0.5;
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    h.frame(vec![Event::ModifiersChanged(alt)]);
    h.drag_between(put.center(), on_wire);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let wired = shot(&h);
    assert_eq!(
        (wired.effect(node).unwrap().picture(), wired.composites[0].inputs.clone(), &h.app.error),
        (Some(Source::Layer(layer)), vec![Source::Effect(node)], &None)
    );
    // With the layer picked, the search adds below it, on the wire that leaves it: between
    // it and the first node, and under its box.
    let on_layer = at(&h, Item::Layer(layer)).center();
    click(&mut h, on_layer);
    assert_eq!(h.app.picked, [layer.0].into());
    h.frame(vec![Event::PointerMoved(free)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("blur".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let added = shot(&h).effects.iter().find(|effect| effect.kind == "blur").map(|effect| effect.id).expect("a blur was added");
    assert_eq!(
        (shot(&h).effect(added).unwrap().picture(), shot(&h).effect(node).unwrap().picture(), &h.app.error),
        (Some(Source::Layer(layer)), Some(Source::Effect(added)), &None)
    );
    let (above, put) = (at(&h, Item::Layer(layer)), at(&h, Item::Effect(added)));
    assert!((put.center().x - above.center().x).abs() < 1.0 && put.top() > above.bottom(), "{above:?} {put:?}");
    // The node that was under the layer, where the new one goes, made room: it and what
    // its picture goes on to are moved down, and the new one is not under it.
    let (first, composite_now) = (at(&h, Item::Effect(node)), at(&h, Item::Composite(composite)));
    assert!(first.top() > put.bottom() && composite_now.top() > first.bottom(), "{put:?} {first:?} {composite_now:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Add Blur"));
    h.app.session.undo();
    h.frame(vec![]);
    assert!((at(&h, Item::Effect(node)).center() - on_wire).length() < 2.0, "one step: the room made goes too");
    let wired = shot(&h);
    // The user's colour for a node is the shot's, and changes nothing that is rendered.
    let revision = wired.revision;
    h.app.run("node.setColour", json!({ "node": node.0, "colour": [219, 68, 55] }));
    assert_eq!((shot(&h).colours.get(&node.0), shot(&h).revision, &h.app.error), (Some(&[219, 68, 55]), revision, &None));
    h.app.run("node.setColour", json!({ "nodes": [node.0] }));
    assert!(shot(&h).colours.is_empty());
    h.frame(vec![]);
}

#[test]
fn the_top_view_shows_a_line_for_each_plane_of_rain_and_a_click_picks_it() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    let made = h.app.run_for("effect.new", json!({ "kind": "particles", "stack": "over" })).unwrap()["id"].as_u64().unwrap();
    for (param, value) in [("depth", 50.0), ("depthRange", 100.0), ("planes", 2.0)] {
        h.app.run("effect.set", json!({ "effect": made, "param": param, "value": value }));
    }
    run(&mut h, "panel.topView");
    h.frame(vec![]);
    let sheets = h.app.top_view.sheets.clone();
    let depths: Vec<f64> = sheets.iter().map(|(_, depth, _)| *depth).collect();
    assert_eq!(depths, [-50.0, 50.0], "{sheets:?}");
    let (far, near) = (sheets[0].2, sheets[1].2);
    assert!(near[0].y > far[0].y + 10.0, "the near one is nearer the camera, down the screen: {far:?} {near:?}");
    assert!((near[1].x - near[0].x) < (far[1].x - far[0].x), "the camera sees less of the scene nearer it");
    // A click on one picks the node.
    assert!(h.app.picked.is_empty() || !h.app.picked.contains(&made));
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, near[0] + (near[1] - near[0]) * 0.25);
    assert_eq!(h.app.picked, [made].into());
}

#[test]
fn a_particles_node_picked_is_copied_and_pasted() {
    let mut h = Harness::new();
    let made = h.app.run_for("effect.new", json!({ "kind": "particles", "stack": "over" })).unwrap()["id"].as_u64().unwrap();
    run(&mut h, "panel.nodeView");
    h.app.layer = None;
    h.app.picked = [made].into();
    h.frame(vec![]);
    run(&mut h, "edit.copy");
    run(&mut h, "edit.paste");
    let particles = h.app.session.project().shots[0].effects.iter().filter(|effect| effect.kind == iskra_model::PARTICLES).count();
    assert_eq!((particles, &h.app.error), (2, &None));
}

#[test]
fn the_emitter_of_the_particles_picked_is_drawn_in_the_viewport() {
    let mut h = Harness::new();
    let made = h.app.run_for("effect.new", json!({ "kind": "particles", "stack": "over" })).unwrap()["id"].as_u64().unwrap();
    let set = |h: &mut Harness, param: &str, value: Value| h.app.run("effect.set", json!({ "effect": made, "param": param, "value": value }));
    set(&mut h, "emitter", json!("Line"));
    set(&mut h, "emitterY", json!(-100.0));
    set(&mut h, "emitterWidth", json!(300.0));
    h.frame(vec![]);
    assert!(h.app.viewport.emitter_outline.is_empty(), "not picked, not drawn");
    h.app.picked = [made].into();
    h.frame(vec![]);
    let line = h.app.viewport.emitter_outline.clone();
    assert_eq!(line.len(), 2, "a line: {line:?}");
    assert!((line[0].y - line[1].y).abs() < 0.5 && line[1].x > line[0].x, "{line:?}");
    // An area is a box round, and the whole frame nothing.
    set(&mut h, "emitter", json!("Area"));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.emitter_outline.len(), 5);
    set(&mut h, "emitter", json!("Whole Frame"));
    h.frame(vec![]);
    assert!(h.app.viewport.emitter_outline.is_empty());
    assert_eq!(h.app.error, None);
}

#[test]
fn a_colour_card_added_by_the_search_is_stacked_under_the_layers_whatever_is_picked() {
    use crate::nodes::Item;
    use iskra_model::Source;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    assert_eq!(nodes::found("colour card").iter().map(|kind| kind.id).collect::<Vec<_>>(), [iskra_model::COLOUR_CARD]);
    // With the layer picked, a Colour Card does not go on its wire, as it takes no picture:
    // it is under the layer in the main composite.
    let on_layer = at(&h, Item::Layer(layer)).center();
    click(&mut h, on_layer);
    let free = at(&h, Item::Display(main_display(&h))).center() + egui::vec2(170.0, -30.0);
    h.frame(vec![Event::PointerMoved(free)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("colour card".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let [card] = &shot(&h).effects[..] else { panic!("one node was added: {:?} {:?}", shot(&h).effects, h.app.error) };
    let card = card.id;
    assert_eq!((shot(&h).composites[0].inputs.clone(), &h.app.error), (vec![Source::Layer(layer), Source::Effect(card)], &None));
    // Picked, its colour is set as any parameter is.
    h.app.picked = [card.0].into();
    h.frame(vec![]);
    h.app.run("effect.set", json!({ "effect": card.0, "param": "colour", "value": [0.2, 0.6, 0.3] }));
    assert_eq!((shot(&h).effect(card).unwrap().colour("colour", 0), &h.app.error), ([0.2, 0.6, 0.3, 1.0], &None));
    h.frame(vec![]);
    // Particles, rain to begin with, go over everything instead. Opened elsewhere than on
    // the card's box, where the search was opened before.
    let right = h.app.nodes.boxes.iter().map(|(_, rect)| rect.right()).fold(f32::MIN, f32::max);
    let elsewhere = egui::pos2(right + 60.0, free.y);
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, elsewhere);
    assert!(h.app.picked.is_empty());
    h.frame(vec![Event::PointerMoved(elsewhere)]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("particles".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let rain = shot(&h).effects.iter().find(|effect| effect.kind == iskra_model::PARTICLES).map(|effect| effect.id).expect("particles were added");
    assert_eq!((shot(&h).composites[0].inputs.first(), &h.app.error), (Some(&Source::Effect(rain)), &None));
    assert_eq!(shot(&h).effect(rain).unwrap().choice("kind", 0), "Rain");
    // A wire from the layer let go on its box goes into its sprite port: it has no other.
    h.frame(vec![]);
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), at(&h, Item::Effect(rain)).center());
    assert_eq!((shot(&h).effect(rain).unwrap().inputs.get(iskra_model::SPRITE), &h.app.error), (Some(&Source::Layer(layer)), &None));
    // Let go on its second input along the top, rain's, into its splash's port.
    h.frame(vec![]);
    let onto = at(&h, Item::Effect(rain));
    let splash = onto.left_top() + egui::vec2(onto.width() * 0.24, 4.0);
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), splash);
    assert_eq!((shot(&h).effect(rain).unwrap().inputs.get(iskra_model::SPLASH_SPRITE), &h.app.error), (Some(&Source::Layer(layer)), &None));
    // Made a burst, it has a third, its collider's, which the layer is wired into and stays
    // where it was besides.
    h.app.run("effect.set", json!({ "effect": rain.0, "param": "kind", "value": "Burst" }));
    h.frame(vec![]);
    let onto = at(&h, Item::Effect(rain));
    let collider = onto.left_top() + egui::vec2(onto.width() * 0.36, 4.0);
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), collider);
    assert_eq!((shot(&h).effect(rain).unwrap().inputs.get(iskra_model::COLLIDER), &h.app.error), (Some(&Source::Layer(layer)), &None));
    assert_eq!(shot(&h).effect(rain).unwrap().inputs.get(iskra_model::SPLASH_SPRITE), Some(&Source::Layer(layer)));
    assert!(shot(&h).effect(rain).unwrap().applies("bounce", 0));
}

#[test]
fn a_matte_is_wired_into_the_side_of_a_cutter_and_cut_again() {
    use crate::nodes::Item;
    use iskra_model::{MATTE, Source};
    let mut h = Harness::new();
    // The clicks below are on wires where the layout puts them: the view arranges the nodes.
    h.app.nodes.arrange = true;
    let layer = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let shape = h.app.layer.unwrap();
    let node = h.app.run_for("effect.new", json!({ "kind": "cutter", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    let node = iskra_model::EffectId(node);
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    // A wire dragged from under the other layer onto the left end of the cutter's box is
    // its matte; the picture that goes through stays.
    let onto = at(&h, Item::Effect(node));
    h.drag_between(at(&h, Item::Layer(shape)).center_bottom(), onto.left_center() + egui::vec2(8.0, 0.0));
    let wired = shot(&h).effect(node).unwrap().clone();
    assert_eq!((wired.inputs.get(MATTE), wired.picture(), &h.app.error), (Some(&Source::Layer(shape)), Some(Source::Layer(layer)), &None));
    // Picked, Properties shows what a cutter has, and a number let go is the project's.
    h.app.picked = [node.0].into();
    h.frame(vec![]);
    h.app.properties.effect_edit = Some((node, "blur".to_string(), 12.0));
    h.frame(vec![]);
    assert_eq!((shot(&h).effect(node).unwrap().number("blur", 0), &h.app.error), (12.0, &None));
    h.app.run("effect.set", json!({ "effect": node.0, "param": "inverted", "value": true }));
    assert!(shot(&h).effect(node).unwrap().switch("inverted", 0) && h.app.error.is_none());
    // A colour that was picked is the project's when the pointer is let go.
    let glow = h.app.run_for("effect.new", json!({ "kind": "glow", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    let glow = iskra_model::EffectId(glow);
    h.app.picked = [glow.0].into();
    h.frame(vec![]);
    h.app.properties.colour_edit = Some((glow, "colour".to_string(), [255, 0, 51, 255]));
    h.frame(vec![]);
    assert_eq!((shot(&h).effect(glow).unwrap().colour("colour", 0), &h.app.error, &h.app.properties.colour_edit), ([1.0, 0.0, 0.2, 1.0], &None, &None));
    h.app.picked = [node.0].into();
    // Alt-click on the matte's wire takes it away again.
    h.frame(vec![]);
    let (from, to) = (at(&h, Item::Layer(shape)).center_bottom(), at(&h, Item::Effect(node)).left_center());
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let button = |pos: Pos2, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    // Half way along, the wire is half way between its ends: it bends as much out of the
    // one as into the other. The layer's wire to the composite is nowhere near there.
    let on_wire = from + (to - from) * 0.5;
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(on_wire)]);
    h.frame(vec![button(on_wire, true)]);
    h.frame(vec![button(on_wire, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((shot(&h).effect(node).unwrap().inputs.get(MATTE), &h.app.error), (None, &None));
}

#[test]
fn the_node_view_shows_the_graph_and_wires_are_dragged_and_cut_in_it() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "panel.nodeView");
    // Once more, for the panel's bar to have its height.
    h.frame(vec![]);
    h.frame(vec![]);
    let composite = h.app.session.project().shots[0].composites[0].id;
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let (display, stacker, drawing) = (at(&h, Item::Display(main_display(&h))), at(&h, Item::Composite(composite)), at(&h, Item::Layer(layer)));
    assert!(drawing.center().y < stacker.center().y && stacker.center().y < display.center().y, "pictures flow down to the display");
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();

    // A wire dragged from under a peg onto the layer parents the layer to the peg, as the
    // timeline then shows; clicking the peg's box selects it there too.
    run(&mut h, "peg.new");
    let peg = h.app.peg.unwrap();
    h.app.peg = None;
    h.frame(vec![]);
    h.drag_between(at(&h, Item::Peg(peg)).center_bottom(), at(&h, Item::Layer(layer)).center());
    assert_eq!((shot(&h).layer(layer).unwrap().parent, h.app.session.history().undo_label(), &h.app.error), (Some(peg), Some("Parent Layer"), &None));
    let on = at(&h, Item::Peg(peg)).center();
    click(&mut h, on);
    assert_eq!((h.app.peg, h.app.layer), (Some(peg), None));

    // Alt-click on the wire into the composite cuts it: the layer is no longer seen.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let alt_click = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
        h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    let into = at(&h, Item::Composite(composite)).center_top() - egui::vec2(0.0, 8.0);
    alt_click(&mut h, into);
    assert_eq!((shot(&h).stack(), h.app.session.history().undo_label()), (vec![], Some("Disconnect Node")));
    // Dragged from under the layer onto the composite, it is connected again.
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), at(&h, Item::Composite(composite)).center());
    assert_eq!((shot(&h).stack(), h.app.session.history().undo_label()), (vec![layer], Some("Connect Node")));
    // Onto the display, the layer is shown alone; the composite's wire brings the rest back.
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), at(&h, Item::Display(main_display(&h))).center());
    assert_eq!(shot(&h).display, Some(iskra_model::Source::Layer(layer)));
    h.drag_between(at(&h, Item::Composite(composite)).center_bottom(), at(&h, Item::Display(main_display(&h))).center());
    assert_eq!(shot(&h).display, Some(iskra_model::Source::Composite(composite)));
    // A wire dropped on nothing, or where it makes no sense, changes nothing.
    let steps = h.app.session.history().entries().len();
    h.drag_between(at(&h, Item::Layer(layer)).center_bottom(), at(&h, Item::Peg(peg)).center());
    // Let go on nothing, well inside the view: its edges take the view along.
    let nothing = h.app.nodes.shown_in().expect("the node view is shown").left_center() + egui::vec2(80.0, 0.0);
    h.drag_between(at(&h, Item::Composite(composite)).center_bottom(), nothing);
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps, &None));

    // Dragging a box moves the node, and its place is kept with the shot.
    let before = at(&h, Item::Composite(composite));
    h.drag_between(before.center(), before.center() + egui::vec2(60.0, 20.0));
    let after = at(&h, Item::Composite(composite));
    assert!((after.center() - before.center() - egui::vec2(60.0, 20.0)).length() < 8.0, "{before:?} {after:?}");
    assert_eq!((h.app.session.history().undo_label(), shot(&h).places.len()), (Some("Move Node"), 1));
    assert!((at(&h, Item::Display(main_display(&h))).center() - display.center()).length() < 0.5, "the others stay");

    // The end of a wire is dragged along the composite's ports to another place among
    // them: the layer that was on top goes under the other.
    let sky = LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    let inputs = |h: &Harness| shot(h).composite(composite).unwrap().inputs.clone();
    let (top, under) = (iskra_model::Source::Layer(sky), iskra_model::Source::Layer(layer));
    assert_eq!(inputs(&h), [top, under]);
    let onto = at(&h, Item::Composite(composite));
    let end = |index: f32| Pos2::new(onto.left() + onto.width() * index / 3.0, onto.top());
    h.drag_between(end(1.0), end(2.0) + egui::vec2(12.0, 0.0));
    assert_eq!((inputs(&h), h.app.session.history().undo_label(), &h.app.error), (vec![under, top], Some("Connect Node"), &None));
    // Let go where it was, it changes nothing.
    let steps = h.app.session.history().entries().len();
    h.drag_between(end(1.0), end(1.0) + egui::vec2(8.0, 0.0));
    assert_eq!((inputs(&h), h.app.session.history().entries().len()), (vec![under, top], steps));
    h.drag_between(end(2.0), end(1.0) - egui::vec2(12.0, 0.0));
    assert_eq!(inputs(&h), [top, under]);
}

#[test]
fn a_transform_is_wired_through_a_send_and_a_receive_in_the_node_view() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.new");
    let peg = h.app.peg.unwrap();
    let new = |h: &mut Harness, kind: &str, at: [f64; 2]| {
        iskra_model::EffectId(h.app.run_for("effect.new", json!({ "kind": kind, "at": at })).unwrap()["id"].as_u64().unwrap())
    };
    let (send, receive) = (new(&mut h, "send", [150.0, -150.0]), new(&mut h, "receive", [150.0, -300.0]));
    h.app.run("effect.set", json!({ "effect": receive.0, "param": "tag", "value": "Send" }));
    h.app.run("node.place", json!({ "moves": [{ "node": peg.0, "at": [-150.0, -300.0] }] }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // From under the peg onto the Send: the peg's transform goes into it.
    h.drag_between(at(&h, Item::Peg(peg)).center_bottom(), at(&h, Item::Effect(send)).center());
    assert_eq!(
        (shot(&h).effect(send).unwrap().parent, h.app.session.history().undo_label(), &h.app.error),
        (Some(peg), Some("Wire a Transform into a Port"), &None)
    );
    // From under the Receive onto the layer: the layer is carried by what the Send is given.
    h.drag_between(at(&h, Item::Effect(receive)).center_bottom(), at(&h, Item::Layer(layer)).center());
    assert_eq!((shot(&h).layer(layer).unwrap().parent, &h.app.error), (Some(PegId(receive.0)), &None));
    assert_eq!(shot(&h).peg_above(Some(PegId(receive.0))).map(|above| above.id), Some(peg));
    // Both wires are drawn, as a peg's are.
    let wired = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().any(|(a, b, ..)| *a == from && *b == to);
    assert!(wired(&h, Item::Peg(peg), Item::Effect(send)) && wired(&h, Item::Effect(receive), Item::Layer(layer)));
}

#[test]
fn an_effect_node_comes_off_its_wire_with_alt_and_goes_onto_one_it_is_let_go_on() {
    use crate::nodes::Item;
    use iskra_model::{EffectId, Source};
    let mut h = Harness::new();
    let composite = h.app.session.project().shots[0].composites[0].id;
    let made = h.app.run_for("effect.new", json!({ "kind": "transparency", "on": { "composite": composite.0 } })).unwrap()["id"].as_u64().unwrap();
    let effect = EffectId(made);
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).map(|(_, rect)| *rect).unwrap();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    assert_eq!(shot(&h).display, Some(Source::Effect(effect)));
    // Dragged with Alt held, the node comes off its wire. While it is dragged the wire
    // that is joined behind it, from the composite to the display, is drawn in red.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let (from, to) = (at(&h, Item::Effect(effect)).center(), at(&h, Item::Effect(effect)).center() + egui::vec2(170.0, -10.0));
    let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, alt)]);
    h.frame(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![]);
    assert_eq!(h.app.nodes.lit, [(Item::Composite(composite), Item::Display(main_display(&h)), true)]);
    assert_eq!(shot(&h).display, Some(Source::Effect(effect)), "nothing is changed until it is let go");
    h.frame(vec![button(to, false, alt)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!((shot(&h).display, shot(&h).effect(effect).unwrap().picture()), (Some(Source::Composite(composite)), None));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, h.app.nodes.lit.len()), (Some("Take Effect off Its Wire"), &None, 0));
    assert!((at(&h, Item::Effect(effect)).center() - to).length() < 8.0, "it lies where it was let go");
    // Dragged over a wire without Alt, the wire is not lit, and let go there the node is
    // only moved.
    let wire = h
        .app
        .nodes
        .wire_ends
        .iter()
        .find(|(a, b, ..)| *a == Item::Composite(composite) && *b == Item::Display(main_display(&h)))
        .map(|(.., a, b)| (*a, *b))
        .unwrap();
    let (from, middle) = (at(&h, Item::Effect(effect)).center(), wire.0 + (wire.1 - wire.0) * 0.5);
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, Modifiers::NONE)]);
    h.frame(vec![Event::PointerMoved(from + (middle - from) * 0.5)]);
    h.frame(vec![Event::PointerMoved(middle)]);
    h.frame(vec![]);
    assert_eq!(h.app.nodes.lit.len(), 0, "no wire is lit without Alt");
    h.frame(vec![button(middle, false, Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!(
        (shot(&h).display, shot(&h).effect(effect).unwrap().picture(), h.app.session.history().undo_label()),
        (Some(Source::Composite(composite)), None, Some("Move Node"))
    );
    // With Alt pressed on the way, the wire is lit; let go so, the node is on it.
    let wire = h
        .app
        .nodes
        .wire_ends
        .iter()
        .find(|(a, b, ..)| *a == Item::Composite(composite) && *b == Item::Display(main_display(&h)))
        .map(|(.., a, b)| (*a, *b))
        .unwrap();
    let (from, middle) = (at(&h, Item::Effect(effect)).center(), wire.0 + (wire.1 - wire.0) * 0.5);
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, Modifiers::NONE)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(0.0, 60.0))]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(0.0, 120.0))]);
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(middle)]);
    h.frame(vec![]);
    assert_eq!(h.app.nodes.lit, [(Item::Composite(composite), Item::Display(main_display(&h)), false)]);
    h.frame(vec![button(middle, false, alt)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!(
        (shot(&h).display, shot(&h).effect(effect).unwrap().picture(), &h.app.error),
        (Some(Source::Effect(effect)), Some(Source::Composite(composite)), &None)
    );
    // A node that is out of what the shot shows is drawn darker: an effect that is
    // switched off, and a layer whose row is hidden on the timeline, with the peg over it
    // when it is the peg that is hidden.
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.frame(vec![]);
    assert!(h.app.nodes.dimmed.is_empty());
    h.app.run("effect.setEnabled", json!({ "effect": made, "enabled": false }));
    h.app.run("shot.setHidden", json!({ "node": layer.0, "hidden": true }));
    h.frame(vec![]);
    assert_eq!(
        (h.app.nodes.dimmed.len(), h.app.nodes.dimmed.contains(&Item::Layer(layer)), h.app.nodes.dimmed.contains(&Item::Effect(effect))),
        (2, true, true)
    );
    h.app.run("shot.setHidden", json!({ "node": layer.0, "hidden": false }));
    h.app.run("shot.setHidden", json!({ "node": peg.0, "hidden": true }));
    h.app.run("effect.setEnabled", json!({ "effect": made, "enabled": true }));
    h.frame(vec![]);
    assert_eq!(
        (h.app.nodes.dimmed.len(), h.app.nodes.dimmed.contains(&Item::Layer(layer)), h.app.nodes.dimmed.contains(&Item::Peg(peg)), &h.app.error),
        (2, true, true, &None)
    );
    h.app.run("shot.setHidden", json!({ "node": peg.0, "hidden": false }));
    h.frame(vec![]);
    // Dragged without Alt, a node that is on a wire stays on it.
    let from = at(&h, Item::Effect(effect)).center();
    h.drag_between(from, from + egui::vec2(-160.0, 0.0));
    assert_eq!((shot(&h).display, h.app.session.history().undo_label()), (Some(Source::Effect(effect)), Some("Move Node")));
}

#[test]
fn a_free_peg_or_composite_goes_onto_a_wire_let_go_there_with_alt_and_a_peg_comes_off_its_chain_with_alt() {
    use crate::nodes::Item;
    use iskra_model::{CompositeId, PegId, Source};
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let above = h.app.peg.unwrap();
    let composite = h.app.session.project().shots[0].composites[0].id;
    let free = PegId(h.app.run_for("peg.new", json!({ "at": [250.0, -300.0] })).unwrap()["id"].as_u64().unwrap());
    let mixed = CompositeId(h.app.run_for("composite.new", json!({ "at": [-250.0, 0.0] })).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).map(|(_, rect)| *rect).expect("a box");
    let middle = |h: &Harness, from: Item, to: Item| {
        let (a, b) = h.app.nodes.wire_ends.iter().find(|(a, b, ..)| (*a, *b) == (from, to)).map(|(.., a, b)| (*a, *b)).expect("the wire");
        a + (b - a) * 0.5
    };
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let alt_drag = |h: &mut Harness, from: Pos2, to: Pos2| {
        h.frame(vec![Event::ModifiersChanged(alt)]);
        h.drag_between(from, to);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        h.frame(vec![]);
    };
    // Let go on the wire from the peg to the layer without Alt, the free peg is only moved.
    let to = middle(&h, Item::Peg(above), Item::Layer(layer));
    h.drag_between(at(&h, Item::Peg(free)).center(), to);
    assert_eq!((shot(&h).layer(layer).unwrap().parent, shot(&h).peg(free).unwrap().parent), (Some(above), None));
    h.drag_between(at(&h, Item::Peg(free)).center(), to + egui::vec2(300.0, 0.0));
    // With Alt it goes between them, as one step.
    let to = middle(&h, Item::Peg(above), Item::Layer(layer));
    let from = at(&h, Item::Peg(free)).center();
    alt_drag(&mut h, from, to);
    assert_eq!((shot(&h).layer(layer).unwrap().parent, shot(&h).peg(free).unwrap().parent, &h.app.error), (Some(free), Some(above), &None));
    // A free composite goes onto the picture wire from the layer into the composite.
    let to = middle(&h, Item::Layer(layer), Item::Composite(composite));
    let from = at(&h, Item::Composite(mixed)).center();
    alt_drag(&mut h, from, to);
    let wired = shot(&h);
    assert_eq!(
        (wired.composite(composite).unwrap().inputs.clone(), wired.composite(mixed).unwrap().inputs.clone(), &h.app.error),
        (vec![Source::Composite(mixed)], vec![Source::Layer(layer)], &None)
    );
    // The peg, wired now, is not put on a wire with Alt pressed on the way: it is only moved.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let camera_peg = shot(&h).camera.parent.expect("the camera's peg");
    let to = middle(&h, Item::Peg(camera_peg), Item::Camera);
    let from = at(&h, Item::Peg(free)).center();
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!(
        (shot(&h).peg(free).unwrap().parent, shot(&h).layer(layer).unwrap().parent, shot(&h).camera.parent),
        (Some(above), Some(free), Some(camera_peg))
    );
    // With Alt held from the start, a peg comes off its chain: what it carried goes to its
    // parent, and while it is dragged that wire is drawn in red.
    let from = at(&h, Item::Peg(free)).center();
    let away = from + egui::vec2(0.0, -60.0);
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: alt }]);
    h.frame(vec![Event::PointerMoved(from + (away - from) * 0.5)]);
    h.frame(vec![Event::PointerMoved(away)]);
    h.frame(vec![]);
    assert!(h.app.nodes.lit.contains(&(Item::Peg(above), Item::Layer(layer), true)), "{:?}", h.app.nodes.lit);
    h.frame(vec![Event::PointerButton { pos: away, button: PointerButton::Primary, pressed: false, modifiers: alt }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!(
        (shot(&h).peg(free).unwrap().parent, shot(&h).layer(layer).unwrap().parent, h.app.session.history().undo_label(), &h.app.error),
        (None, Some(above), Some("Take Peg off Its Chain"), &None)
    );
    assert!((at(&h, Item::Peg(free)).center() - away).length() < 8.0, "it lies where it was let go");
    // Put back, then taken off with Alt held from the start and let go on another wire,
    // it goes there, as one step.
    h.app.run("edit.undo", json!({}));
    h.frame(vec![]);
    assert_eq!(shot(&h).layer(layer).unwrap().parent, Some(free));
    let to = middle(&h, Item::Peg(camera_peg), Item::Camera);
    h.drag_between(at(&h, Item::Peg(free)).center(), to + egui::vec2(0.0, -70.0));
    let from = at(&h, Item::Peg(free)).center();
    alt_drag(&mut h, from, to);
    assert_eq!(
        (shot(&h).peg(free).unwrap().parent, shot(&h).layer(layer).unwrap().parent, shot(&h).camera.parent, &h.app.error),
        (Some(camera_peg), Some(above), Some(free), &None)
    );
    h.app.run("edit.undo", json!({}));
    h.app.run("edit.undo", json!({}));
    assert_eq!(
        (shot(&h).peg(free).unwrap().parent, shot(&h).layer(layer).unwrap().parent, shot(&h).camera.parent),
        (Some(above), Some(free), Some(camera_peg))
    );
}

#[test]
fn groups_side_by_side_are_stacked_and_the_one_taken_hold_of_comes_on_top() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    h.frame(vec![]);
    let made = |h: &mut Harness| LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let (first, second) = (made(&mut h), made(&mut h));
    let group = |h: &mut Harness, layer: LayerId| h.app.run_for("group.new", json!({ "nodes": [layer.0] })).unwrap()["id"].as_u64().unwrap();
    let (one, two) = (group(&mut h, first), group(&mut h, second));
    for group in [one, two] {
        h.app.run("group.set", json!({ "group": group, "folded": false }));
    }
    // The two frames lap over each other.
    let moves = json!([{ "node": first.0, "at": [0.0, 0.0] }, { "node": second.0, "at": [60.0, 30.0] }]);
    h.app.run("node.place", json!({ "moves": moves }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let order = |h: &Harness| h.app.nodes.floating.iter().filter_map(|item| if let Item::Layer(id) = item { Some(*id) } else { None }).collect::<Vec<_>>();
    let strip = |h: &Harness, group: u64| h.app.nodes.frames.iter().find(|(id, ..)| id.0 == group).expect("the group's frame").2;
    let at = |h: &Harness, layer: LayerId| h.app.nodes.boxes.iter().find(|(item, _)| *item == Item::Layer(layer)).expect("a box").1;
    // Taken hold of by its strip, the first is on top: its frame and its layer after the
    // second's.
    let by = strip(&h, one).left_center() + egui::vec2(20.0, 0.0);
    click(&mut h, by);
    h.frame(vec![]);
    assert_eq!(order(&h), [second, first]);
    // Then the second's layer clicked: the second is on top, and the first's layer, where
    // the second's frame is over it, is out of reach.
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // By its right end: its left end is under the first group's frame, out of reach.
    let first_frame = h.app.nodes.frames.iter().find(|(id, ..)| id.0 == one).unwrap().1;
    let on = at(&h, second).right_center() - egui::vec2(6.0, 0.0);
    assert!(!first_frame.contains(on), "{first_frame:?} {:?}", at(&h, second));
    click(&mut h, on);
    h.frame(vec![]);
    assert_eq!((order(&h), h.app.layer), (vec![first, second], Some(second)));
    let frame = h.app.nodes.frames.iter().find(|(id, ..)| id.0 == two).unwrap().1;
    let under = at(&h, first);
    let pos = [under.right_bottom() - egui::vec2(4.0, 4.0), under.center()].into_iter().find(|pos| frame.contains(*pos) && !at(&h, second).contains(*pos));
    let pos = pos.unwrap_or_else(|| panic!("the second frame laps over the first layer: {frame:?} {under:?}"));
    for _ in 0..30 {
        h.frame(vec![]);
    }
    click(&mut h, pos);
    assert_eq!(h.app.layer, None, "the first's layer is under the second group's frame: the click is on nothing");
}

#[test]
fn a_group_in_an_open_group_is_drawn_over_what_is_in_the_outer_one() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    h.frame(vec![]);
    let made = |h: &mut Harness| LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let (outer_layer, inner_layer) = (made(&mut h), made(&mut h));
    let inner = h.app.run_for("group.new", json!({ "nodes": [inner_layer.0] })).unwrap()["id"].as_u64().unwrap();
    let outer = h.app.run_for("group.new", json!({ "nodes": [outer_layer.0, inner] })).unwrap()["id"].as_u64().unwrap();
    for group in [inner, outer] {
        h.app.run("group.set", json!({ "group": group, "folded": false }));
    }
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((h.app.nodes.frames.len(), &h.app.error), (2, &None));
    // What is in the inner group is drawn after what is only in the outer one.
    let order = |h: &Harness, item: Item| h.app.nodes.floating.iter().position(|other| *other == item);
    assert!(order(&h, Item::Layer(outer_layer)) < order(&h, Item::Layer(inner_layer)), "{:?}", h.app.nodes.floating);
    // The outer group's layer put just under the inner one's, where the inner frame lies
    // over it: there the frame is over it, and a click does not take it.
    let moves = json!([{ "node": inner_layer.0, "at": [0.0, 0.0] }, { "node": outer_layer.0, "at": [0.0, 40.0] }]);
    h.app.run("node.place", json!({ "moves": moves }));
    h.frame(vec![]);
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let inner_frame = h.app.nodes.frames.iter().find(|(group, ..)| group.0 == inner).expect("the inner frame").1;
    let outer_box = at(&h, Item::Layer(outer_layer));
    let pos = egui::pos2(outer_box.center().x, outer_box.top() + 4.0);
    assert!(inner_frame.contains(pos) && !at(&h, Item::Layer(inner_layer)).contains(pos), "{inner_frame:?} {outer_box:?}");
    h.app.layer = Some(inner_layer);
    click(&mut h, pos);
    assert_eq!(h.app.layer, None, "under the inner frame the outer group's layer is out of reach: the click is on nothing");
    // Clear of the inner frame it is taken (a while later, not as a double click).
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // At its left end: the inner group's way out laps over the middle of the frame's bottom.
    let clear = egui::pos2(outer_box.left() + 10.0, outer_box.bottom() - 3.0);
    assert!(!inner_frame.contains(clear), "{inner_frame:?} {outer_box:?}");
    click(&mut h, clear);
    assert_eq!(h.app.layer, Some(outer_layer));
}

#[test]
fn a_group_is_a_frame_in_the_node_view_and_a_row_on_the_timeline_and_folds_into_one_in_each_apart() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    bare_camera(&mut h);
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let sky = LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let made = h.app.run_for("group.new", json!({ "nodes": [peg.0, layer.0], "name": "Rig" })).unwrap()["id"].as_u64().unwrap();
    let rig = iskra_model::GroupId(made);
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).map(|(_, rect)| *rect);
    let group = |h: &Harness| h.app.session.project().shots[0].group(rig).cloned().unwrap();
    let rows = |h: &Harness| h.app.timeline.names.iter().map(|(node, _)| *node).collect::<Vec<_>>();

    // What is in the open group is drawn over its frame, and what is in none under it.
    assert_eq!(h.app.nodes.floating, [Item::Peg(peg), Item::Layer(layer)]);
    assert!(h.app.nodes.boxes.iter().position(|(item, _)| *item == Item::Layer(sky)) < h.app.nodes.boxes.iter().position(|(item, _)| *item == Item::Peg(peg)));
    // Open, the group is a frame round what is in it, and has a row over their rows.
    let [(framed, frame, _)] = h.app.nodes.frames[..] else { panic!("one frame: {:?}", h.app.nodes.frames) };
    let (peg_box, layer_box, sky_box) = (at(&h, Item::Peg(peg)).unwrap(), at(&h, Item::Layer(layer)).unwrap(), at(&h, Item::Layer(sky)).unwrap());
    assert!(framed == rig && frame.contains_rect(peg_box) && frame.contains_rect(layer_box) && !frame.contains_rect(sky_box), "{frame:?}");
    assert!(at(&h, Item::Group(rig)).is_none() && rows(&h).contains(&Node::Layer(layer)) && rows(&h).contains(&Node::Peg(peg)));
    let [(named, arrow)] = h.app.timeline.group_names[..] else { panic!("one group row: {:?}", h.app.timeline.group_names) };
    let peg_row = h.app.timeline.names.iter().find(|(node, _)| *node == Node::Peg(peg)).unwrap().1;
    assert!(named == rig && arrow.center().y < peg_row.center().y, "the group's row is over the rows of what is in it");

    // Its arrow folds its rows: they are put away, and the node view keeps it open.
    click(&mut h, arrow.center());
    assert_eq!((group(&h).rows_folded, h.app.session.history().undo_label(), &h.app.error), (true, Some("Set Group"), &None));
    assert_eq!((rows(&h), h.app.timeline.group_names.len()), (vec![Node::Layer(sky)], 1));
    assert!(!group(&h).folded && at(&h, Item::Group(rig)).is_none() && h.app.nodes.frames.len() == 1);
    // Opened on the timeline, and folded in the node view: it is one box, with the wire
    // that went from the layer into the composite going from the box, and its rows stay.
    h.app.run("group.set", json!({ "group": rig.0, "rowsFolded": false }));
    h.app.run("group.set", json!({ "group": rig.0, "folded": true }));
    h.frame(vec![]);
    assert_eq!((group(&h).folded, group(&h).rows_folded, rows(&h).len(), &h.app.error), (true, false, 3, &None));
    let folded = at(&h, Item::Group(rig)).expect("a folded group is a box");
    assert!(at(&h, Item::Peg(peg)).is_none() && at(&h, Item::Layer(layer)).is_none() && at(&h, Item::Layer(sky)).is_some() && h.app.nodes.frames.is_empty());
    // The box is dragged, and its place kept with the shot.
    h.drag_between(folded.center(), folded.center() + egui::vec2(-50.0, 30.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Node"), &None));
    assert!((at(&h, Item::Group(rig)).unwrap().center() - folded.center() - egui::vec2(-50.0, 30.0)).length() < 8.0);
    // Folded, the box has the group's ports: a wire that leaves a Port Out leaves the box
    // at that port's place along its bottom, the first of two a third of the way along.
    let composite = h.app.session.project().shots[0].composites[0].id;
    h.app.run("effect.new", json!({ "kind": "portOut", "on": { "layer": layer.0 }, "group": rig.0 }));
    h.app.run("effect.new", json!({ "kind": "portOut", "group": rig.0 }));
    h.frame(vec![]);
    assert_eq!((group(&h).members.len(), &h.app.error), (4, &None));
    let onto = at(&h, Item::Group(rig)).unwrap();
    let leaves: Vec<Pos2> = h
        .app
        .nodes
        .wire_ends
        .iter()
        .filter(|(from, to, ..)| *from == Item::Group(rig) && *to == Item::Composite(composite))
        .map(|(.., from, _)| *from)
        .collect();
    let [left] = leaves[..] else { panic!("one wire from the box to the composite: {leaves:?}") };
    assert!((left.x - (onto.left() + onto.width() / 3.0)).abs() < 1.0 && (left.y - onto.bottom()).abs() < 1.0, "{left:?} of {onto:?}");
    // Opened again in the node view, all is as it was.
    h.app.run("group.set", json!({ "group": rig.0, "folded": false }));
    h.frame(vec![]);
    assert!(!group(&h).folded && at(&h, Item::Layer(layer)).is_some() && rows(&h).len() == 3);
    // What was put away went along with the box when it was dragged.
    let went = at(&h, Item::Layer(layer)).unwrap().center() - layer_box.center();
    assert!((went - egui::vec2(-50.0, 30.0)).length() < 8.0, "{went:?}");
    // Open, the ports are on the frame, not in it: the ports out side by side on its
    // bottom edge, smaller than a box, and a port in on its top edge.
    h.app.run("effect.new", json!({ "kind": "portIn", "group": rig.0 }));
    h.frame(vec![]);
    let frame = h.app.nodes.frames[0].1;
    let kind = |h: &Harness, id: iskra_model::EffectId| h.app.session.project().shots[0].effect(id).unwrap().kind.clone();
    let ports: Vec<(iskra_model::EffectId, egui::Rect)> =
        h.app.nodes.boxes.iter().filter_map(|(item, rect)| if let Item::Effect(id) = item { Some((*id, *rect)) } else { None }).collect();
    let outs: Vec<&(iskra_model::EffectId, egui::Rect)> = ports.iter().filter(|(id, _)| kind(&h, *id) == "portOut").collect();
    let ins: Vec<&(iskra_model::EffectId, egui::Rect)> = ports.iter().filter(|(id, _)| kind(&h, *id) == "portIn").collect();
    assert_eq!((outs.len(), ins.len()), (2, 1));
    let layer_now = at(&h, Item::Layer(layer)).unwrap();
    for (_, tab) in &outs {
        assert!(tab.top() < frame.bottom() && tab.bottom() > frame.bottom() && tab.height() < layer_now.height() && !tab.intersects(layer_now), "{tab:?}");
    }
    assert!(ins[0].1.bottom() > frame.top() && ins[0].1.top() < frame.top() && (outs[0].1.center().x - outs[1].1.center().x).abs() > outs[0].1.width());
    // The wire from the layer runs inside the frame to the port, and from the port on
    // outside to the composite.
    let wired = outs.iter().find(|(id, _)| h.app.session.project().shots[0].effect(*id).unwrap().picture().is_some()).unwrap();
    let ends = |h: &Harness, from: Item, to: Item| h.app.nodes.wire_ends.iter().find(|(a, b, ..)| *a == from && *b == to).map(|(.., from, to)| (*from, *to));
    let (_, arrives) = ends(&h, Item::Layer(layer), Item::Effect(wired.0)).expect("a wire from the layer to the port");
    let (leaves, _) = ends(&h, Item::Effect(wired.0), Item::Composite(composite)).expect("a wire from the port to the composite");
    assert!((arrives - wired.1.center_top()).length() < 1.0 && (leaves - wired.1.center_bottom()).length() < 1.0, "{arrives:?} {leaves:?}");
    // Dragged by its name, the open group moves with all that is in it.
    let (name, peg_now) = (h.app.nodes.frames[0].2, at(&h, Item::Peg(peg)).unwrap());
    h.drag_between(name.center(), name.center() + egui::vec2(60.0, 40.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Node"), &None));
    let moved = [(Item::Layer(layer), layer_now), (Item::Peg(peg), peg_now), (Item::Effect(wired.0), wired.1)];
    for (item, was) in moved {
        let by = at(&h, item).unwrap().center() - was.center();
        assert!((by - egui::vec2(60.0, 40.0)).length() < 8.0, "{item:?} by {by:?}");
    }
    assert!((h.app.nodes.frames[0].1.center() - frame.center() - egui::vec2(60.0, 40.0)).length() < 8.0 && at(&h, Item::Layer(sky)) == Some(sky_box));
    // By the strip along its top anywhere, out to its right end, as well as by its name.
    let (moved, strip) = (h.app.nodes.frames[0].1, h.app.nodes.frames[0].2);
    assert!((strip.right() - moved.right()).abs() < 8.0 && (strip.left() - moved.left()).abs() < 8.0, "{strip:?} across {moved:?}");
    let end = strip.right_center() - egui::vec2(6.0, 0.0);
    h.drag_between(end, end + egui::vec2(-30.0, 20.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Node"), &None));
    assert!((h.app.nodes.frames[0].1.center() - moved.center() - egui::vec2(-30.0, 20.0)).length() < 8.0, "{:?}", h.app.nodes.frames[0].1);
    h.app.session.undo();
    h.frame(vec![]);
    // A wire let go on a port that carries something already makes another port beside
    // it, as a composite makes room for another input: the peg's transform goes out by
    // a third port, and the layer's picture still by the first.
    let of_kind = |h: &Harness, kind: &str| {
        let shot = &h.app.session.project().shots[0];
        shot.effects.iter().filter(|effect| effect.kind == kind).map(|effect| (effect.id, effect.picture(), effect.parent)).collect::<Vec<_>>()
    };
    let taken = at(&h, Item::Effect(wired.0)).unwrap();
    h.drag_between(at(&h, Item::Peg(peg)).unwrap().center_bottom(), taken.center());
    let outs = of_kind(&h, "portOut");
    assert_eq!((outs.len(), h.app.session.history().undo_label(), &h.app.error), (3, Some("Add Effect"), &None));
    assert!(
        outs.iter().any(|(id, picture, _)| *id == wired.0 && picture.is_some())
            && outs.iter().any(|(_, picture, parent)| picture.is_none() && *parent == Some(peg))
    );
    let beside = outs.iter().find(|(_, _, parent)| *parent == Some(peg)).unwrap().0;
    let (first, new) = (at(&h, Item::Effect(wired.0)).unwrap(), at(&h, Item::Effect(beside)).unwrap());
    assert!(new.center().x > first.center().x && (new.center().y - first.center().y).abs() < 1.0 && group(&h).members.contains(&beside.0));
    // Let go on the frame's top edge, where no port is, a wire makes a port in there.
    let frame = h.app.nodes.frames[0].1;
    h.drag_between(at(&h, Item::Layer(sky)).unwrap().center_bottom(), egui::pos2(frame.left() + 6.0, frame.top()));
    let ins = of_kind(&h, "portIn");
    assert_eq!((ins.len(), &h.app.error), (2, &None));
    assert!(ins.iter().any(|(_, picture, _)| *picture == Some(iskra_model::Source::Layer(sky))), "{ins:?}");
    // The frame leaves room round what is in it.
    let (frame, inside) = (h.app.nodes.frames[0].1, at(&h, Item::Layer(layer)).unwrap());
    assert!(inside.left() - frame.left() >= 25.0 && frame.bottom() - inside.bottom() >= 25.0, "{frame:?} round {inside:?}");
    // Taken apart, what was in it stays.
    h.app.run("group.delete", json!({ "group": rig.0 }));
    h.frame(vec![]);
    assert!(h.app.nodes.frames.is_empty() && h.app.timeline.group_names.is_empty() && rows(&h).len() == 3 && h.app.error.is_none());
}

#[test]
fn several_nodes_are_picked_together_and_moved_grouped_and_saved_as_one() {
    use crate::nodes::Item;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.prefs.library_folders = vec![dir.path().to_path_buf()];
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let sky = LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let picked = |h: &Harness| h.app.picked.iter().copied().collect::<Vec<_>>();
    let (peg_box, layer_box, sky_box) = (at(&h, Item::Peg(peg)), at(&h, Item::Layer(layer)), at(&h, Item::Layer(sky)));

    // A box dragged out on the background round the peg and its layer picks the two, and
    // not the layer beside them.
    let around = peg_box.union(layer_box).expand(10.0);
    assert!(!around.intersects(sky_box), "{around:?} {sky_box:?}");
    h.drag_between(around.left_top(), around.right_bottom());
    assert_eq!(picked(&h), {
        let mut both = vec![layer.0, peg.0];
        both.sort_unstable();
        both
    });
    // One of them dragged takes the other along, in one step.
    let steps = h.app.session.history().entries().len();
    h.drag_between(layer_box.center(), layer_box.center() + egui::vec2(-30.0, 25.0));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Move Node"), &None));
    for (item, was) in [(Item::Peg(peg), peg_box), (Item::Layer(layer), layer_box)] {
        assert!((at(&h, item).center() - was.center() - egui::vec2(-30.0, 25.0)).length() < 8.0, "{item:?}");
    }
    assert!((at(&h, Item::Layer(sky)).center() - sky_box.center()).length() < 0.5, "what is not picked stays");
    // With Shift held, a click picks another beside them, and a second lets it go.
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let shift_click = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: shift };
        h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    let on = at(&h, Item::Layer(sky)).center();
    shift_click(&mut h, on);
    assert_eq!(picked(&h).len(), 3);
    shift_click(&mut h, on);
    assert_eq!(picked(&h).len(), 2);
    // Dragged onto the Library panel, the two are one template.
    h.app.open_panel(Panel::Library);
    h.frame(vec![]);
    let area = h.app.library_area.expect("the Library panel is shown");
    h.drag_between(at(&h, Item::Peg(peg)).center(), area.center());
    let parts = h.app.saving_template.as_ref().map(|saving| saving.parts.clone()).expect("the window asks for a name");
    assert!(parts.len() == 2 && parts.contains(&Part::Peg(peg)) && parts.contains(&Part::Layer(layer)), "{parts:?}");
    press(&mut h, Modifiers::NONE, Key::Escape);
    // A plain click on a node selects it alone again; one on the background lets all go.
    let on = at(&h, Item::Layer(sky)).center();
    click(&mut h, on);
    assert_eq!((picked(&h), h.app.layer), (vec![sky.0], Some(sky)));

    // On the timeline, a click with Shift picks the rows from the one clicked last to
    // that one, and a dragged row takes them to the library with it.
    let name = |h: &Harness, node: Node| h.app.timeline.names.iter().find(|(other, _)| *other == node).expect("the node has a row").1.center();
    let (first, last) = (h.app.timeline.names[0], *h.app.timeline.names.last().unwrap());
    click(&mut h, first.1.center());
    shift_click(&mut h, last.1.center());
    assert_eq!(picked(&h).len(), 3, "all three rows");
    let grip = name(&h, Node::Layer(layer));
    h.drag_between(grip, area.center());
    assert_eq!(h.app.saving_template.as_ref().map(|saving| saving.parts.len()), Some(3));
    press(&mut h, Modifiers::NONE, Key::Escape);
    // A plain click on a row selects it alone.
    click(&mut h, grip);
    assert_eq!((picked(&h), h.app.layer), (vec![layer.0], Some(layer)));
}

#[test]
fn picked_nodes_are_deleted_by_commands_of_their_own_a_group_ungrouped_or_with_all_in_it() {
    let mut h = Harness::new();
    let ctx = h.ctx.clone();
    let made = |h: &mut Harness, name: &str| h.app.run_for("layer.new", json!({ "name": name })).and_then(|made| made["id"].as_u64()).unwrap();
    let (a, b, c, d) = (made(&mut h, "A"), made(&mut h, "B"), made(&mut h, "C"), made(&mut h, "D"));
    let peg = h.app.run_for("peg.new", json!({ "name": "P" })).and_then(|made| made["id"].as_u64()).unwrap();
    let names = |h: &Harness| h.app.session.project().shots[0].layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    let has = |h: &Harness, name: &str| names(h).iter().any(|n| n == name);
    let enabled = |h: &Harness, id: &str| commands::command(id).is_some_and(|c| (c.enabled)(&h.app));
    let group =
        |h: &mut Harness, layers: [u64; 2]| h.app.run_for("group.new", json!({ "nodes": layers, "name": "G" })).and_then(|made| made["id"].as_u64()).unwrap();

    // Edit ▸ Delete takes no nodes; Delete Picked Nodes takes them all, as one step.
    h.app.picked = [a, peg].into();
    assert!(!enabled(&h, "edit.delete") && enabled(&h, "node.deletePicked") && enabled(&h, "node.deletePickedWithAll"));
    let steps = h.app.session.history().entries().len();
    h.app.run_menu_command("node.deletePicked", &ctx);
    assert!(!has(&h, "A") && h.app.session.project().shots[0].peg(PegId(peg)).is_none());
    assert_eq!(h.app.session.history().entries().len(), steps + 1, "one step");
    assert!(h.app.picked.is_empty() && !enabled(&h, "node.deletePicked"));

    // A group picked: ungrouped, what is in it kept; or deleted with all in it.
    let g = group(&mut h, [b, c]);
    h.app.picked = [g].into();
    h.app.run_menu_command("node.deletePicked", &ctx);
    assert!(h.app.session.project().shots[0].groups.is_empty() && has(&h, "B") && has(&h, "C"));
    let g = group(&mut h, [b, c]);
    h.app.picked = [g, d].into();
    h.app.run_menu_command("node.deletePickedWithAll", &ctx);
    assert!(h.app.session.project().shots[0].groups.is_empty() && !has(&h, "B") && !has(&h, "C") && !has(&h, "D"), "{:?}", names(&h));

    // Both can be put on a script button: the + lists them.
    let listed: Vec<&str> = commands::Palette::matches("delete picked").iter().map(|c| c.id).collect();
    assert_eq!(listed, ["node.deletePicked", "node.deletePickedWithAll"]);
}

#[test]
fn its_key_shows_the_selected_node_on_the_timeline_opening_what_is_folded_over_it_and_in_the_middle_of_the_node_view() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setFolded", json!({ "peg": peg.0, "folded": true }));
    h.app.open_panel(Panel::NodeView);
    // The layer selected, as from the node view, while its row is put away under the peg.
    (h.app.layer, h.app.peg) = (Some(layer), None);
    h.frame(vec![]);
    assert!(!h.app.timeline.names.iter().any(|(node, _)| *node == Node::Layer(layer)), "put away");
    // Its box out of the middle of the node view.
    let panel = h.app.nodes.shown_in().expect("the node view is open");
    let at = |h: &Harness| h.app.nodes.boxes.iter().find(|(item, _)| *item == nodes::Item::Layer(layer)).expect("the layer has a box").1.center();
    h.frame(vec![
        Event::PointerMoved(panel.center()),
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(300.0, 200.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE },
    ]);
    // The wheel's smoothed scroll spent.
    for _ in 0..60 {
        h.frame(vec![]);
    }
    assert!((at(&h) - panel.center()).length() > 100.0, "panned away");
    // And in a group folded in the node view, its rows folded on the timeline apart.
    let made = h.app.run_for("group.new", json!({ "nodes": [peg.0, layer.0] })).unwrap()["id"].as_u64().unwrap();
    let group = iskra_model::GroupId(made);
    h.app.run("group.set", json!({ "group": made, "folded": true }));
    h.app.run("group.set", json!({ "group": made, "rowsFolded": true }));
    (h.app.layer, h.app.peg) = (Some(layer), None);
    // O in the Harmony preset, as Harmony's Centre On Selection; F in the others.
    let key = |pressed| Event::Key { key: Key::O, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    h.frame(vec![key(true)]);
    h.frame(vec![key(false)]);
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].clone();
    assert!(!shot.folded.contains(&peg) && h.app.session.history().undo_label() == Some("Show on the Timeline"));
    assert!(shot.group(group).is_some_and(|group| !group.folded && !group.rows_folded), "both folds of the group opened");
    assert!(h.app.timeline.names.iter().any(|(node, _)| *node == Node::Layer(layer)), "its row is there");
    assert!((at(&h) - panel.center()).length() < 1.0, "its box is in the middle: {:?} {:?}", at(&h), panel.center());
}

#[test]
fn the_camera_node_takes_its_tool_and_another_node_gives_the_one_before_back() {
    use nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Brush;
    h.app.open_panel(Panel::NodeView);
    h.frame(vec![]);
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1.center();
    let camera = at(&h, Item::Camera);
    click(&mut h, camera);
    assert_eq!(h.app.tools.tool, Tool::Camera);
    let drawing = at(&h, Item::Layer(layer));
    click(&mut h, drawing);
    assert_eq!(h.app.tools.tool, Tool::Brush, "the tool in hand before");
}

#[test]
fn the_node_view_has_a_bar_and_reset_view_shows_every_node() {
    let mut h = Harness::new();
    for name in ["A", "B", "C", "D", "E", "F"] {
        h.app.run("layer.new", json!({ "name": name }));
    }
    h.app.open_panel(Panel::NodeView);
    h.frame(vec![]);
    assert!(Panel::NodeView.bar_parts().iter().any(|part| part.id == "zoom") && Panel::NodeView.bar_parts().iter().any(|part| part.id == "arrange"));
    // Zoomed in, some nodes are out of sight.
    let panel = h.app.nodes.shown_in().expect("the node view is open");
    h.frame(vec![Event::PointerMoved(panel.center())]);
    h.frame(vec![Event::Zoom(3.0)]);
    h.frame(vec![]);
    assert!(h.app.nodes.boxes.iter().any(|(_, rect)| !panel.contains_rect(*rect)), "zoomed in");
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let boxes = &h.app.nodes.boxes;
    assert!(!boxes.is_empty() && boxes.iter().all(|(_, rect)| panel.contains_rect(*rect)), "{panel:?} {boxes:?}");
}

#[test]
fn properties_shows_nothing_for_a_group_picked_alone() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let group = h.app.run_for("group.new", json!({ "nodes": [layer.0] })).unwrap()["id"].as_u64().unwrap();
    h.app.open_panel(Panel::Properties);
    h.frame(vec![]);
    assert!(!h.app.properties.drawn.bare, "the drawing is shown");
    h.app.picked = [group].into();
    h.frame(vec![]);
    assert!(h.app.properties.drawn.bare, "the group has nothing to set: not the drawing selected before");
}

#[test]
fn layers_pegs_and_composites_are_found_by_the_node_search() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let free = at(&h, Item::Display(main_display(&h))).center() + egui::vec2(170.0, -30.0);
    let pegs: fn(&iskra_model::Shot) -> usize = |shot| shot.pegs.len();
    let composites: fn(&iskra_model::Shot) -> usize = |shot| shot.composites.len();
    for (step, (typed, count)) in [("peg", pegs), ("composite", composites)].into_iter().enumerate() {
        // Each where nothing is yet, clear of the one made before.
        let free = free + egui::vec2(0.0, 70.0 * step as f32);
        let before = count(&shot(&h));
        click(&mut h, free);
        h.frame(vec![Event::PointerMoved(free)]);
        press(&mut h, Modifiers::NONE, Key::Enter);
        h.frame(vec![Event::Text(typed.to_string())]);
        press(&mut h, Modifiers::NONE, Key::Enter);
        h.frame(vec![]);
        assert_eq!((count(&shot(&h)), &h.app.error), (before + 1, &None), "{typed}");
        // Put where the search was opened.
        let made = shot(&h).node_ids().max().unwrap();
        assert!(shot(&h).places.contains_key(&made), "{typed} is put there");
    }
}

#[test]
fn a_folded_groups_wire_is_dragged_along_a_composites_ports() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.new", json!({ "name": "Other" }));
    let group = iskra_model::GroupId(h.app.run_for("group.new", json!({ "nodes": [layer.0], "ports": true })).unwrap()["id"].as_u64().unwrap());
    h.app.run("group.set", json!({ "group": group.0, "folded": true }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let main = h.app.session.project().shots[0].composites[0].id;
    let inputs = |h: &Harness| h.app.session.project().shots[0].composite(main).unwrap().inputs.clone();
    let before = inputs(&h);
    let ends = |h: &Harness, from: Item| h.app.nodes.wire_ends.iter().find(|(a, b, ..)| *a == from && *b == Item::Composite(main)).map(|(.., end)| *end);
    let (folded, other) = (
        ends(&h, Item::Group(group)).expect("the folded group's wire"),
        h.app
            .nodes
            .wire_ends
            .iter()
            .find(|(a, b, ..)| *a != Item::Group(group) && *b == Item::Composite(main))
            .map(|(.., end)| *end)
            .expect("the other's wire"),
    );
    // Its end taken past the other's, the group is stacked on the other side of it.
    let past = other + egui::vec2(if folded.x < other.x { 12.0 } else { -12.0 }, 0.0);
    h.drag_between(folded, past);
    let after = inputs(&h);
    assert!(after != before && after.len() == before.len(), "{before:?} {after:?} {:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Connect Node"));
}

#[test]
fn two_wires_out_of_one_folded_group_into_a_composite_are_dragged_each_alone() {
    use crate::nodes::Item;
    // Wired straight out of the group, not by ports, as a rig import leaves them: both
    // wires are drawn from the group's box.
    let mut h = Harness::new();
    let layers: Vec<LayerId> =
        ["A", "B"].iter().map(|name| LayerId(h.app.run_for("layer.new", json!({ "name": name })).unwrap()["id"].as_u64().unwrap())).collect();
    let group =
        iskra_model::GroupId(h.app.run_for("group.new", json!({ "nodes": [layers[0].0, layers[1].0], "ports": false })).unwrap()["id"].as_u64().unwrap());
    h.app.run("group.set", json!({ "group": group.0, "folded": true }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let main = h.app.session.project().shots[0].composites[0].id;
    let inputs = |h: &Harness| h.app.session.project().shots[0].composite(main).unwrap().inputs.clone();
    let before = inputs(&h);
    assert_eq!(before.len(), 3, "{before:?}");
    let mut ends: Vec<egui::Pos2> =
        h.app.nodes.wire_ends.iter().filter(|(from, to, ..)| *from == Item::Group(group) && *to == Item::Composite(main)).map(|(.., end)| *end).collect();
    assert_eq!(ends.len(), 2, "both drawn from the group's box");
    ends.sort_by(|a, b| a.x.total_cmp(&b.x));
    let all: Vec<egui::Pos2> = h.app.nodes.wire_ends.iter().filter(|(_, to, ..)| *to == Item::Composite(main)).map(|(.., end)| *end).collect();
    let right = all.iter().map(|end| end.x).fold(f32::MIN, f32::max);
    // The group's left wire taken past the rightmost: it alone goes to the end.
    h.drag_between(ends[0], egui::pos2(right + 12.0, ends[0].y));
    let after = inputs(&h);
    // The ports go left to right in the order of the inputs.
    let moved = before.iter().position(|input| layers.iter().any(|layer| *input == iskra_model::Source::Layer(*layer))).unwrap();
    let mut expected = before.clone();
    let input = expected.remove(moved);
    expected.push(input);
    assert_eq!(after, expected, "{:?}", h.app.error);
    assert_ne!(before, after);
}

#[test]
fn nodes_are_pasted_where_the_node_view_was_clicked_in_the_group_there() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let other = LayerId(h.app.run_for("layer.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    let rig = h.app.run_for("group.new", json!({ "nodes": [other.0], "name": "Rig" })).unwrap()["id"].as_u64().unwrap();
    let moves = json!([{ "node": first.0, "at": [-200.0, 0.0] }, { "node": other.0, "at": [100.0, 0.0] }]);
    h.app.run("node.place", json!({ "moves": moves }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    // The first layer copied, then the background clicked inside the Rig's frame.
    h.app.picked = [first.0].into();
    h.app.copy(&h.ctx.clone(), "drawing.copy");
    assert!(h.app.clipboard.nodes && h.app.nodes.paste_at.is_none());
    let frame = h.app.nodes.frames[0].1;
    let inside = egui::pos2(frame.left() + 12.0, frame.bottom() - 12.0);
    click(&mut h, inside);
    assert_eq!(h.app.nodes.paste_at.map(|(_, _, group)| group), Some(Some(rig)));
    let main = h.app.session.project().shots[0].composites[0].id;
    let pasted_layer =
        |h: &Harness, before: &[LayerId]| h.app.session.project().shots[0].layers.iter().map(|layer| layer.id).find(|id| !before.contains(id)).unwrap();
    let before: Vec<LayerId> = h.app.session.project().shots[0].layers.iter().map(|layer| layer.id).collect();
    h.app.paste();
    h.frame(vec![]);
    let copy = pasted_layer(&h, &before);
    let shot = h.app.session.project().shots[0].clone();
    assert_eq!((shot.group_of(copy.0).map(|group| group.id.0), &h.app.error), (Some(rig), &None));
    assert!(!shot.composite(main).unwrap().inputs.contains(&iskra_model::Source::Layer(copy)), "wired to nothing");
    let placed = h.app.nodes.boxes.iter().find(|(item, _)| *item == Item::Layer(copy)).unwrap().1;
    assert!((placed.center() - inside).length() < 2.0, "{placed:?} at {inside:?}");
    // Pasted again with no click since, beside the first and in no group, as it is.
    assert!(h.app.nodes.paste_at.is_none());
    let before: Vec<LayerId> = h.app.session.project().shots[0].layers.iter().map(|layer| layer.id).collect();
    h.app.paste();
    let again = pasted_layer(&h, &before);
    assert_eq!(h.app.session.project().shots[0].group_of(again.0).map(|group| group.id.0), None);
}

#[test]
fn what_is_under_an_open_groups_frame_is_out_of_reach_there() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let grouped = h.app.layer.unwrap();
    let other = LayerId(h.app.run_for("layer.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("group.new", json!({ "nodes": [grouped.0], "name": "Rig" }));
    // The other layer's box is half under the frame, beside the grouped one's.
    let moves = json!([{ "node": grouped.0, "at": [0.0, 0.0] }, { "node": other.0, "at": [80.0, 0.0] }]);
    h.app.run("node.place", json!({ "moves": moves }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    h.frame(vec![]);
    let main = h.app.session.project().shots[0].composites[0].id;
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).map(|(_, rect)| *rect).unwrap();
    let ([(_, frame, _)], member, boxed) = (&h.app.nodes.frames[..], at(&h, Item::Layer(grouped)), at(&h, Item::Layer(other))) else {
        panic!("one frame: {:?}", h.app.nodes.frames)
    };
    let (frame, y) = (*frame, boxed.center().y);
    let (under, clear) = (egui::pos2((member.right() + frame.right()) / 2.0, y), egui::pos2((frame.right() + boxed.right()) / 2.0, y));
    assert!(boxed.contains(under) && !member.contains(under) && frame.contains(under) && boxed.contains(clear) && !frame.contains(clear));
    // Its wire leaves its box under the frame: an Alt-click on it there cuts nothing.
    let (.., start, _) = *h.app.nodes.wire_ends.iter().find(|(from, to, ..)| *from == Item::Layer(other) && *to == Item::Composite(main)).unwrap();
    let on_wire = start + egui::vec2(0.0, 12.0);
    assert!(frame.contains(on_wire) && !member.contains(on_wire));
    alt_click(&mut h, on_wire);
    let inputs = |h: &Harness| h.app.session.project().shots[0].composite(main).unwrap().inputs.clone();
    assert!(inputs(&h).contains(&iskra_model::Source::Layer(other)), "{:?}", h.app.error);
    // Its box is not taken where the frame is over it, and is where it is not. A drag near
    // the view's edge moves the view: where it is, is beside the grouped box.
    let beside = |h: &Harness| at(h, Item::Layer(other)).min - at(h, Item::Layer(grouped)).min;
    let before = beside(&h);
    h.drag_between(under, under + egui::vec2(0.0, 40.0));
    assert_eq!(beside(&h), before);
    let (frame, boxed) = (h.app.nodes.frames[0].1, at(&h, Item::Layer(other)));
    let clear = egui::pos2((frame.right() + boxed.right()) / 2.0, boxed.center().y);
    h.drag_between(clear, clear + egui::vec2(0.0, 40.0));
    assert_ne!(beside(&h), before);
}

#[test]
fn the_node_views_mini_map_shows_the_graph_and_takes_the_view_there() {
    let mut h = Harness::new();
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    assert!(h.app.nodes.map_drawn.is_none(), "off to begin with");
    h.app.prefs.node_map = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let map = h.app.nodes.map_drawn.expect("the map is drawn");
    let view = h.app.nodes.shown_in().unwrap();
    assert!(view.contains_rect(map) && map.width() <= 180.0);
    // A click in the map's corner takes the view there: the boxes move.
    let before: Vec<_> = h.app.nodes.boxes.iter().map(|(_, rect)| rect.center()).collect();
    click(&mut h, map.left_top() + egui::vec2(3.0, 3.0));
    h.frame(vec![]);
    let after: Vec<_> = h.app.nodes.boxes.iter().map(|(_, rect)| rect.center()).collect();
    assert_ne!(before, after);
}

/// The node view of a shot with a layer in the open group Rig and another in none, all of it in
/// sight; the group, and a place in its frame and one on the background where nothing else is.
fn a_group_in_view(h: &mut Harness) -> (iskra_model::GroupId, Pos2, Pos2) {
    let first = h.app.layer.unwrap();
    let grouped = h.app.run_for("layer.new", json!({ "name": "Grouped" })).unwrap()["id"].as_u64().unwrap();
    let rig = h.app.run_for("group.new", json!({ "nodes": [grouped], "name": "Rig" })).unwrap()["id"].as_u64().unwrap();
    let moves = json!([{ "node": first.0, "at": [-200.0, 0.0] }, { "node": grouped, "at": [100.0, 0.0] }]);
    h.app.run("node.place", json!({ "moves": moves }));
    run(h, "panel.nodeView");
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let (frame, view) = (h.app.nodes.frames[0].1, h.app.nodes.shown_in().unwrap());
    (iskra_model::GroupId(rig), egui::pos2(frame.left() + 6.0, frame.bottom() - 6.0), view.left_top() + egui::vec2(8.0, 8.0))
}

fn node_box(h: &Harness, item: crate::nodes::Item) -> Rect {
    h.app.nodes.boxes.iter().find(|(other, _)| *other == item).unwrap_or_else(|| panic!("{item:?} has a box")).1
}

/// The one of `now` that is not in `before`.
fn new_in(before: &[u64], now: &[u64]) -> u64 {
    let new: Vec<u64> = now.iter().copied().filter(|id| !before.contains(id)).collect();
    assert_eq!(new.len(), 1, "one new: {before:?} {now:?}");
    new[0]
}

#[test]
fn a_drag_with_the_middle_button_moves_the_graph() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let (_, _, clear) = a_group_in_view(&mut h);
    let before = node_box(&h, Item::Layer(layer));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Middle, pressed, modifiers: Modifiers::NONE };
    let by = egui::vec2(40.0, 25.0);
    h.frame(vec![Event::PointerMoved(clear)]);
    h.frame(vec![button(clear, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(clear + by * (step as f32 / 10.0))]);
    }
    h.frame(vec![button(clear + by, false)]);
    h.frame(vec![]);
    let moved = node_box(&h, Item::Layer(layer)).center() - before.center();
    // But for the first step, by which it is known for a drag.
    assert!((moved - by * 0.9).length() < 1.0, "{moved:?}");
    assert!(h.app.picked.is_empty() && h.app.error.is_none());
}

#[test]
fn the_backgrounds_menu_makes_nodes_where_it_was_opened_and_in_the_group_there() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let (rig, inside, clear) = a_group_in_view(&mut h);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let layers = |h: &Harness| shot(h).layers.iter().map(|layer| layer.id.0).collect::<Vec<_>>();
    let pegs = |h: &Harness| shot(h).pegs.iter().map(|peg| peg.id.0).collect::<Vec<_>>();
    let composites = |h: &Harness| shot(h).composites.iter().map(|composite| composite.id.0).collect::<Vec<_>>();
    let displays = |h: &Harness| shot(h).displays.iter().map(|display| display.id.0).collect::<Vec<_>>();
    let near = |h: &Harness, item: Item, at: Pos2| {
        let made = node_box(h, item);
        assert!((made.center() - at).length() < 2.0, "{item:?} at {made:?}, not {at:?}");
    };
    // Over the frame of the open group: into it. A layer, and a text layer.
    let before = layers(&h);
    h.choose(inside, &["New Layer"]);
    let made = new_in(&before, &layers(&h));
    near(&h, Item::Layer(LayerId(made)), inside);
    assert_eq!((shot(&h).group_of(made).map(|group| group.id), &h.app.error), (Some(rig), &None));
    h.app.session.undo();
    h.frame(vec![]);
    let before = layers(&h);
    h.choose(clear, &["New Text Layer"]);
    let made = new_in(&before, &layers(&h));
    near(&h, Item::Layer(LayerId(made)), clear);
    assert_eq!(shot(&h).group_of(made).map(|group| group.id), None);
    assert!(shot(&h).layer(LayerId(made)).unwrap().text);
    h.app.session.undo();
    h.frame(vec![]);
    let before = pegs(&h);
    h.choose(clear, &["New Peg"]);
    near(&h, Item::Peg(PegId(new_in(&before, &pegs(&h)))), clear);
    h.app.session.undo();
    h.frame(vec![]);
    let before = composites(&h);
    h.choose(clear, &["New Composite"]);
    near(&h, Item::Composite(iskra_model::CompositeId(new_in(&before, &composites(&h)))), clear);
    h.app.session.undo();
    h.frame(vec![]);
    // A display, which makes the shot's own the main one, and says so; and a pass, which does too.
    assert!(!h.app.nodes.tags_said.iter().any(|(_, said)| said == "main"));
    let before = displays(&h);
    h.choose(clear, &["New Display"]);
    let made = iskra_model::DisplayId(new_in(&before, &displays(&h)));
    near(&h, Item::Display(made), clear);
    assert!(h.app.nodes.tags_said.contains(&(Item::Display(main_display(&h)), "main".to_string())), "{:?}", h.app.nodes.tags_said);
    assert!(!shot(&h).passes().any(|pass| pass.id == made));
    h.app.session.undo();
    h.frame(vec![]);
    h.choose(clear, &["New Pass"]);
    let pass = shot(&h).passes().next().expect("a pass").id;
    near(&h, Item::Display(pass), clear);
    assert!(h.app.nodes.tags_said.contains(&(Item::Display(pass), "pass".to_string())), "{:?}", h.app.nodes.tags_said);
    assert_eq!(h.app.error, None);
}

#[test]
fn the_backgrounds_menu_pastes_and_says_how_nodes_are_arranged() {
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let (rig, inside, clear) = a_group_in_view(&mut h);
    let layers = |h: &Harness| h.app.session.project().shots[0].layers.iter().map(|layer| layer.id.0).collect::<Vec<_>>();
    h.app.picked = [first.0].into();
    h.app.copy(&h.ctx.clone(), "drawing.copy");
    let before = layers(&h);
    h.choose(inside, &["Paste"]);
    let copy = new_in(&before, &layers(&h));
    assert_eq!(h.app.session.project().shots[0].group_of(copy).map(|group| group.id), Some(rig));
    let copied = node_box(&h, crate::nodes::Item::Layer(LayerId(copy)));
    assert!((copied.center() - inside).length() < 2.0, "{copied:?} at {inside:?}");
    // Arranged by hand to begin with, by the view, and by hand again.
    assert!(!h.app.nodes.arrange);
    h.choose(clear, &["Arrange", "By the View"]);
    assert!(h.app.nodes.arrange);
    h.choose(clear, &["Arrange", "By Hand"]);
    assert!(!h.app.nodes.arrange);
    // Once: a node that was laid out beside what was there goes to where the layout has it.
    let peg = PegId(h.app.run_for("peg.new", json!({ "aboveLayer": first.0 })).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    h.choose(clear, &["Arrange", "Arrange Now"]);
    h.frame(vec![]);
    let now = node_box(&h, crate::nodes::Item::Peg(peg));
    h.app.nodes.arrange_now();
    h.frame(vec![]);
    assert_eq!((now, h.app.nodes.arrange), (node_box(&h, crate::nodes::Item::Peg(peg)), false));
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps, &None), "how it is seen is no step");
}

#[test]
fn the_backgrounds_menu_adds_a_node_of_every_category() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let (rig, inside, clear) = a_group_in_view(&mut h);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // A node that is no effect, in its category, where the menu was opened and in the group there.
    let before: Vec<u64> = shot(&h).composites.iter().map(|composite| composite.id.0).collect();
    h.choose(inside, &["Add Node", "Combine", "Composite"]);
    let made = new_in(&before, &shot(&h).composites.iter().map(|composite| composite.id.0).collect::<Vec<_>>());
    assert_eq!(shot(&h).group_of(made).map(|group| group.id), Some(rig));
    h.app.session.undo();
    h.frame(vec![]);
    let before: Vec<u64> = shot(&h).pegs.iter().map(|peg| peg.id.0).collect();
    h.choose(clear, &["Add Node", "Move", "Peg"]);
    let peg = PegId(new_in(&before, &shot(&h).pegs.iter().map(|peg| peg.id.0).collect::<Vec<_>>()));
    assert!((node_box(&h, Item::Peg(peg)).center() - clear).length() < 2.0);
    // With the peg picked alone, a Pose Control that holds it, and a Driver of it.
    h.app.nodes.fit = true;
    h.app.picked = [peg.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    // Each from another corner: what is made is where the menu was opened, and has its own menu.
    let view = h.app.nodes.shown_in().unwrap().shrink(8.0);
    h.choose(view.left_bottom(), &["Add Node", "Move", "Pose Control"]);
    let held = |h: &Harness| shot(h).controls[0].held.iter().map(|held| held.target.node()).collect::<Vec<_>>();
    assert!(!held(&h).is_empty() && held(&h).iter().all(|node| *node == peg.0) && h.app.error.is_none(), "{:?}", held(&h));
    h.app.picked = [peg.0].into();
    h.frame(vec![]);
    h.choose(view.right_bottom(), &["Add Node", "Move", "Driver"]);
    assert_eq!((shot(&h).driver_of(peg).is_some(), &h.app.error), (true, &None));
    // The peg is held by a Pose Control the same once it has a Driver.
    h.app.session.execute("control.delete", json!({ "control": shot(&h).controls[0].id.0 })).unwrap();
    h.app.picked = [peg.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    h.choose(view.left_bottom(), &["Add Node", "Move", "Pose Control"]);
    assert!(!held(&h).is_empty() && held(&h).iter().all(|node| *node == peg.0) && h.app.error.is_none(), "{:?}", held(&h));
    // With a layer picked alone, the menu says that an effect goes below it, and it does.
    h.app.picked = [first.0].into();
    h.frame(vec![]);
    let kind = iskra_model::effect_kind("transparency").unwrap();
    let title = format!("Add Node below {}", shot(&h).layer(first).unwrap().name);
    h.choose(view.right_top(), &[&title, kind.category, kind.title]);
    let effects = shot(&h).effects.iter().map(|effect| (effect.kind.clone(), effect.picture())).collect::<Vec<_>>();
    assert_eq!((effects, &h.app.error), (vec![("transparency".to_string(), Some(iskra_model::Source::Layer(first)))], &None));
    // Or it is searched for by its name.
    h.app.picked.clear();
    h.frame(vec![]);
    h.choose(view.left_center(), &["Add Node", "Search…"]);
    h.frame(vec![Event::Text("transparency".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!((shot(&h).effects.len(), &h.app.error), (2, &None));
}

#[test]
fn a_node_of_every_kind_is_renamed_on_its_box_and_escape_keeps_its_name() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let mut made = |command: &str, params: Value| {
        let made = h.app.run_for(command, params).unwrap_or_else(|| panic!("{command}: {:?}", h.app.error));
        made["id"].as_u64().unwrap()
    };
    let peg = made("peg.new", json!({ "name": "Arm-P", "at": [0.0, -200.0] }));
    let items = [
        Item::Composite(iskra_model::CompositeId(made("composite.new", json!({ "at": [-200.0, 0.0] })))),
        Item::Deformer(iskra_model::DeformerId(made("deformer.new", json!({ "layer": layer.0, "curve": [[0, 0], [100, 0], [200, 0]] })))),
        Item::Effect(iskra_model::EffectId(made("effect.new", json!({ "kind": "transparency", "at": [-200.0, 100.0] })))),
        Item::Display(iskra_model::DisplayId(made("display.new", json!({ "at": [-200.0, 200.0] })))),
        Item::Driver(iskra_model::DriverId(made("driver.new", json!({ "peg": peg, "at": [-200.0, -200.0] })))),
        Item::Event(iskra_model::EventId(made("event.new", json!({ "peg": peg, "at": [200.0, -200.0] })))),
        Item::Control(iskra_model::PoseControlId(made(
            "control.new",
            json!({ "shape": { "slider": { "stops": 3, "across": true } }, "nodes": [peg], "at": [200.0, -100.0] }),
        ))),
    ];
    run(&mut h, "panel.nodeView");
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let name = |h: &Harness, item: Item| {
        let shot = &h.app.session.project().shots[0];
        match item {
            Item::Composite(id) => shot.composite(id).unwrap().name.clone(),
            Item::Deformer(id) => shot.deformer(id).unwrap().name.clone(),
            Item::Effect(id) => shot.effect(id).unwrap().name.clone(),
            Item::Display(id) => shot.display_name_of(id).unwrap().to_string(),
            Item::Driver(id) => shot.driver(id).unwrap().name.clone(),
            Item::Event(id) => shot.event(id).unwrap().name.clone(),
            Item::Control(id) => shot.control(id).unwrap().name.clone(),
            _ => unreachable!(),
        }
    };
    let typed = |h: &mut Harness, item: Item, key: Key| {
        let at = node_box(h, item).center();
        (0..40).for_each(|_| h.frame(vec![]));
        click(h, at);
        click(h, at);
        h.frame(vec![Event::Text(" 2".to_string())]);
        press(h, Modifiers::NONE, key);
        h.frame(vec![]);
    };
    for item in items {
        let was = name(&h, item);
        typed(&mut h, item, Key::Escape);
        assert_eq!((name(&h, item), &h.app.error), (was.clone(), &None), "{item:?}");
        typed(&mut h, item, Key::Enter);
        assert_eq!((name(&h, item), &h.app.error), (format!("{was} 2"), &None), "{item:?}");
    }
}

#[test]
fn a_group_is_folded_opened_and_renamed_on_its_frame_and_its_box() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let (rig, ..) = a_group_in_view(&mut h);
    let group = |h: &Harness| h.app.session.project().shots[0].group(rig).cloned().unwrap();
    let double_click = |h: &mut Harness, at: Pos2| {
        (0..40).for_each(|_| h.frame(vec![]));
        click(h, at);
        click(h, at);
        h.frame(vec![]);
    };
    let title = |h: &Harness| h.app.nodes.frames[0].2.center();
    let typed = |h: &mut Harness, text: &str, key: Key| {
        h.frame(vec![Event::Text(text.to_string())]);
        press(h, Modifiers::NONE, key);
        h.frame(vec![]);
    };
    // Its name is edited on its frame, from its menu.
    let at = title(&h);
    h.choose(at, &["Rename"]);
    typed(&mut h, " A", Key::Enter);
    assert_eq!((group(&h).name.as_str(), &h.app.error), ("Rig A", &None));
    h.choose(at, &["Rename"]);
    typed(&mut h, " B", Key::Escape);
    assert_eq!(group(&h).name, "Rig A");
    // A double click on the frame's name folds it into a box, and one on the box opens it.
    double_click(&mut h, at);
    assert_eq!((group(&h).folded, h.app.nodes.frames.len(), &h.app.error), (true, 0, &None));
    let boxed = node_box(&h, Item::Group(rig)).center();
    h.choose(boxed, &["Rename"]);
    typed(&mut h, " C", Key::Enter);
    assert_eq!(group(&h).name, "Rig A C");
    double_click(&mut h, boxed);
    assert_eq!((group(&h).folded, h.app.nodes.frames.len(), &h.app.error), (false, 1, &None));
}

#[test]
fn a_group_dragged_by_its_name_with_alt_goes_into_another() {
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let (rig, inside, _) = a_group_in_view(&mut h);
    let other = iskra_model::GroupId(h.app.run_for("group.new", json!({ "nodes": [first.0], "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    h.frame(vec![]);
    let name = h.app.nodes.frames.iter().find(|(id, ..)| *id == other).unwrap().2.center();
    let of = |h: &Harness| h.app.session.project().shots[0].group_of(other.0).map(|group| group.id);
    h.drag_between(name, name + egui::vec2(0.0, 10.0));
    assert_eq!((of(&h), h.app.session.history().undo_label()), (None, Some("Move Node")));
    let name = h.app.nodes.frames.iter().find(|(id, ..)| *id == other).unwrap().2.center();
    alt_drag(&mut h, name, inside);
    assert_eq!((of(&h), h.app.session.history().undo_label(), &h.app.error), (Some(rig), Some("Move into Group"), &None));
}

#[test]
fn a_wire_let_go_on_a_folded_group_takes_its_free_port_or_makes_one() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    let grouped = h.app.run_for("layer.new", json!({ "name": "Grouped" })).unwrap()["id"].as_u64().unwrap();
    let rig = iskra_model::GroupId(h.app.run_for("group.new", json!({ "nodes": [grouped] })).unwrap()["id"].as_u64().unwrap());
    let pegs: Vec<PegId> =
        [-200.0, 0.0, 200.0].map(|x| PegId(h.app.run_for("peg.new", json!({ "at": [x, -200.0] })).unwrap()["id"].as_u64().unwrap())).to_vec();
    h.app.run("layer.setParent", json!({ "layer": first.0, "parent": pegs[2].0 }));
    h.app.run("node.place", json!({ "moves": [{ "node": first.0, "at": [-200.0, 0.0] }, { "node": grouped, "at": [100.0, 0.0] }] }));
    h.app.run("group.set", json!({ "group": rig.0, "folded": true }));
    run(&mut h, "panel.nodeView");
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let ins = |h: &Harness| {
        let ports = shot(h).effects.iter().filter(|port| port.kind == iskra_model::PORT_IN).map(|port| (port.id, port.parent)).collect::<Vec<_>>();
        assert!(ports.iter().all(|(port, _)| shot(h).group_nodes(rig).contains(&port.0)));
        ports
    };
    // It has no ports: one is made, over what is in it.
    let (from, onto) = (node_box(&h, Item::Peg(pegs[0])).center_bottom(), node_box(&h, Item::Group(rig)).center());
    h.drag_between(from, onto);
    let made = ins(&h);
    assert_eq!((made.len(), made[0].1, &h.app.error), (1, Some(pegs[0]), &None));
    // It has one that carries nothing: that one takes the wire.
    let free = iskra_model::EffectId(h.app.run_for("effect.new", json!({ "kind": "portIn", "group": rig.0 })).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    let (from, onto) = (node_box(&h, Item::Peg(pegs[1])).center_bottom(), node_box(&h, Item::Group(rig)).center());
    h.drag_between(from, onto);
    let now = ins(&h);
    assert_eq!((now.len(), now[0], now[1], &h.app.error), (2, made[0], (free, Some(pegs[1])), &None));
    // The end of a wire taken off a layer and let go on the box: the layer has it no more.
    let end = h.app.nodes.wire_ends.iter().find(|(from, to, ..)| (*from, *to) == (Item::Peg(pegs[2]), Item::Layer(first))).expect("the wire").3;
    let onto = node_box(&h, Item::Group(rig)).center();
    h.drag_between(end, onto);
    let now = ins(&h);
    assert_eq!((now.len(), now[2].1, shot(&h).layer(first).unwrap().parent, &h.app.error), (3, Some(pegs[2]), None, &None));
}

#[test]
fn a_deformer_dragged_with_alt_from_one_wire_to_another_goes_there() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    let arm = h.app.layer.unwrap();
    let made = |h: &mut Harness, params: Value| iskra_model::DeformerId(h.app.run_for("deformer.new", params).unwrap()["id"].as_u64().unwrap());
    let envelope = made(&mut h, json!({ "layer": arm.0, "envelope": [[0, -40], [200, -40], [200, 40], [0, 40]] }));
    let curve = made(&mut h, json!({ "layer": arm.0, "curve": [[0, 0], [100, 0], [200, 0]], "over": true }));
    run(&mut h, "panel.nodeView");
    h.app.nodes.fit = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let stack = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        shot.deformer_stack(shot.layer(arm).unwrap().deformer)
    };
    assert_eq!(stack(&h), [envelope, curve]);
    let steps = h.app.session.history().entries().len();
    // The curve is over the envelope: off there, and onto the wire from the envelope to the arm.
    let (from, over, under) = (node_box(&h, Item::Deformer(curve)), node_box(&h, Item::Deformer(envelope)), node_box(&h, Item::Layer(arm)));
    alt_drag(&mut h, from.center(), over.center_bottom() + (under.center_top() - over.center_bottom()) * 0.5);
    assert_eq!((stack(&h), &h.app.error), (vec![curve, envelope], &None));
    // Off the one and onto the other is one step; where its box lies is another.
    let made: Vec<String> = h.app.session.history().entries().split_off(steps).into_iter().map(|step| step.label.to_string()).collect();
    assert_eq!(made, ["Put Node on a Wire", "Move Node"]);
}
