//! Bones, curves and envelopes.

use super::*;

#[test]
fn the_transform_tool_drags_the_goal_of_a_chains_ik() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.frame(vec![]);
    h.drag();
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    let chain = |h: &Harness| iskra_model::Deformer::clone(&h.app.session.project().shots[0].deformers[0]);
    h.app.run("deformer.setIk", json!({ "deformer": chain(&h).id.0, "on": true }));
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    // The goal is shown where the hand is, and the hand dragged moves it: the elbow bends.
    let hand = h.app.viewport.bone_joints[2];
    assert!(h.app.viewport.bone_goal.is_some_and(|goal| (goal - hand).length() < 1.0), "{:?} {hand:?}", h.app.viewport.bone_goal);
    h.drag_between(hand, hand + egui::vec2(-100.0, 80.0));
    h.frame(vec![]);
    let joints = h.app.viewport.bone_joints.clone();
    assert!((joints[2] - (hand + egui::vec2(-100.0, 80.0))).length() < 2.0, "{joints:?}");
    assert!((joints[1] - Pos2::new(500.0, 350.0)).length() > 10.0 && (joints[0] - Pos2::new(300.0, 350.0)).length() < 1.0, "{joints:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Pose Bones"), &None));
    // By its ring too, and keyed with the Animate switch on.
    h.app.run("deformer.setKey", json!({ "deformer": chain(&h).id.0, "frame": 0 }));
    (h.app.tools.frame, h.app.prefs.animate) = (6, true);
    h.frame(vec![]);
    let goal = h.app.viewport.bone_goal.unwrap();
    h.drag_between(goal, goal + egui::vec2(0.0, -60.0));
    let ik = chain(&h).ik.unwrap();
    assert_eq!(ik.goals.keys().iter().map(|key| key.frame).collect::<Vec<_>>(), [0, 6]);
    assert!(ik.goal_at(6) != ik.goal_at(0));
    // Off, there is no goal to drag, and the hand is a bone's end again.
    h.app.run("deformer.setIk", json!({ "deformer": chain(&h).id.0, "frame": 6, "on": false }));
    h.frame(vec![]);
    assert!(h.app.viewport.bone_goal.is_none());
}

#[test]
fn properties_switch_a_chains_ik_and_its_values_are_keyed_with_the_pose() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let chain = |h: &Harness| iskra_model::Deformer::clone(&h.app.session.project().shots[0].deformers[0]);
    h.frame(vec![]);
    // Scrolled to where the switch is.
    let at = h.app.properties.drawn.ik_boxes[0].center();
    h.frame(vec![Event::PointerMoved(Pos2::new(at.x, 600.0))]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -300.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.properties.drawn.ik_boxes.len(), 1, "without IK only its switch");
    assert!(h.app.properties.drawn.ik_boxes[0].bottom() < 600.0, "{:?}", h.app.properties.drawn.ik_boxes);
    let switch = h.app.properties.drawn.ik_boxes[0].center();
    click(&mut h, switch);
    let ik = chain(&h).ik.unwrap_or_else(|| panic!("the switch gives the chain IK: {switch:?} {:?} {:?}", h.app.error, h.app.properties.drawn.ik_boxes));
    assert!(ik.on && ik.goal == [100.0, 0.0], "{ik:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Bones' IK"), &None));
    h.frame(vec![]);
    let [_, flip, stretch] = h.app.properties.drawn.ik_boxes[..] else { panic!("{:?}", h.app.properties.drawn.ik_boxes) };
    click(&mut h, flip.center());
    assert_eq!(h.app.properties.drawn.ik_boxes[2], stretch, "the panel stays where it is scrolled to");
    click(&mut h, stretch.center());
    let ik = chain(&h).ik.unwrap();
    assert!(ik.flip && ik.stretch, "{ik:?} {flip:?} {stretch:?} {:?}", h.app.error);
    // The switch and the goal are values of the pose: rows of their own on the timeline, keyed with it.
    h.app.run("deformer.setKey", json!({ "deformer": made, "frame": 0 }));
    h.frame(vec![]);
    let rows = chain(&h).pose_values();
    use iskra_model::PoseValue;
    assert!(rows.ends_with(&[PoseValue::Ik, PoseValue::Goal, PoseValue::Flip]), "{rows:?}");
    assert_eq!(chain(&h).key_frames_of(Some(PoseValue::Ik)).into_iter().collect::<Vec<_>>(), [0]);
    assert_eq!(chain(&h).key_frames_of(Some(PoseValue::Flip)).into_iter().collect::<Vec<_>>(), [0]);
    // Bend Back is keyed as the switch is: with Animate on, a key on the frame, held to the next.
    (h.app.prefs.animate, h.app.tools.frame) = (true, 10);
    h.frame(vec![]);
    h.frame(vec![]);
    let flip = h.app.properties.drawn.ik_boxes[1].center();
    click(&mut h, flip);
    let ik = chain(&h).ik.unwrap();
    assert_eq!((ik.flip_at(0), ik.flip_at(9), ik.flip_at(10), ik.flip_at(30), &h.app.error), (true, true, false, false, &None));
    assert_eq!(chain(&h).key_frames_of(Some(PoseValue::Flip)).into_iter().collect::<Vec<_>>(), [0, 10]);
}

#[test]
fn a_peg_wired_into_a_chains_end_port_is_cut_in_the_node_view() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let goal = h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setPort", json!({ "deformer": made, "port": "end", "peg": goal }));
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let wired = |h: &Harness| h.app.session.project().shots[0].deformers[0].ik.as_ref().and_then(|ik| ik.peg);
    assert_eq!((wired(&h), &h.app.error), (Some(PegId(goal)), &None));
    // Scrolled down, clear of the view's top.
    let inside = at(&h, Item::Layer(layer)).center();
    h.frame(vec![Event::PointerMoved(inside)]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, 120.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // By its end, dragged off onto nothing.
    let into = Item::Deformer(iskra_model::DeformerId(made));
    let wire =
        |h: &Harness| h.app.nodes.wire_ends.iter().find(|(from, to, ..)| (*from, *to) == (Item::Peg(PegId(goal)), into)).map(|(.., from, to)| (*from, *to));
    let (from, end) = wire(&h).expect("the goal's wire is drawn");
    let target = at(&h, into);
    assert!((end - (target.left_top() + egui::vec2(target.width() * 0.3, 0.0))).length() < 2.0, "the end's port, at the left of the top: {end:?} {target:?}");
    h.drag_between(end, end + egui::vec2(250.0, 30.0));
    assert_eq!((wired(&h), &h.app.error), (None, &None));
    h.app.session.undo();
    h.frame(vec![]);
    // And by an Alt-click on it.
    let pos = from + (end - from) / 2.0;
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((wired(&h), &h.app.error), (None, &None));
}

#[test]
fn the_bones_tool_lays_a_chain_and_the_transform_tool_poses_it() {
    let mut h = Harness::new();
    // Posed with the Animate switch off: on every frame, with no keys.
    h.app.prefs.animate = false;
    h.frame(vec![]);
    // A stroke to bend, from (300, 350) to (700, 350) on screen.
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    let chain = |h: &Harness| h.app.session.project().shots[0].deformers.first().cloned();
    // The Bones tool lays the rest at once: there is no switch to turn on first.
    assert!(h.app.tools.rest());
    // A drag along the drawing lays the first bone, and the layer is given to the chain.
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    let first = chain(&h).expect("a chain was made");
    assert_eq!(
        (first.bones.len(), h.app.session.project().shots[0].layers[0].deformer, h.app.session.history().undo_label()),
        (1, Some(first.id), Some("New Bones"))
    );
    assert!(first.bones[0].rest_angle.abs() < 0.01 && first.bones[0].length > 10.0, "{:?}", first.bones[0]);
    assert_eq!(h.app.session.project().shots[0].layers[0].id, layer);
    h.frame(vec![]);
    let joints = h.app.viewport.bone_joints.clone();
    assert!(joints.len() == 2 && (joints[0] - Pos2::new(300.0, 350.0)).length() < 1.5 && (joints[1] - Pos2::new(500.0, 350.0)).length() < 1.5, "{joints:?}");
    // Add Bones is on after the first: switched off, a drag off the joints adds nothing,
    // it is a click.
    assert!(h.app.tools.add_bones);
    let switch = h.app.add_bones_switch.expect("the bar has Add Bones");
    click(&mut h, switch.center());
    assert!(!h.app.tools.add_bones);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    assert_eq!(chain(&h).unwrap().bones.len(), 1);
    // With it on, a drag from anywhere off the joints pulls a second bone out of the
    // chain's end; and it stays on.
    click(&mut h, switch.center());
    assert!(h.app.tools.add_bones);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    let two = chain(&h).unwrap();
    assert!(two.bones.len() == 2 && two.bones[1].rest_angle.abs() < 0.01 && (two.bones[1].length - first.bones[0].length).abs() < 1.0, "{:?}", two.bones);
    // A drag on a joint moves it: the elbow goes down, and the bones on either side follow.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 400.0));
    let moved = chain(&h).unwrap();
    assert!(moved.bones[0].rest_angle > 5.0 && moved.bones[1].rest_angle < -10.0, "{:?}", moved.bones);
    let (end, was) = (moved.joints(None)[2], two.joints(None)[2]);
    assert!((end.x - was.x).abs() < 1e-6 && (end.y - was.y).abs() < 1e-6, "the chain's end stays where it was");
    assert_eq!(h.app.session.history().undo_label(), Some("Set Bones' Rest"));
    h.app.session.undo();
    h.frame(vec![]);
    assert_eq!(h.app.viewport.bent_tiles, 0, "at rest nothing is bent");

    // With the rest laid, drags pose: the hand end of the second bone is swung down a
    // quarter round the elbow, and the drawing bends with it.
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    h.drag_between(Pos2::new(700.0, 350.0), Pos2::new(500.0, 550.0));
    let posed = chain(&h).unwrap();
    assert!((posed.bones[1].turn - 90.0).abs() < 2.0 && posed.bones[0].turn == 0.0, "{:?}", posed.bones);
    assert_eq!(h.app.session.history().undo_label(), Some("Pose Bones"));
    h.frame(vec![]);
    let joints = h.app.viewport.bone_joints.clone();
    assert!((joints[2] - Pos2::new(500.0, 550.0)).length() < 8.0 && h.app.viewport.bent_tiles > 0, "{joints:?}");
    // A drag on a bone itself turns it too; one on the chain's start moves all of it.
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(390.0, 250.0));
    assert!(chain(&h).unwrap().bones[0].turn < -30.0);
    h.app.session.undo();
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(320.0, 330.0));
    let shifted = chain(&h).unwrap();
    assert!(shifted.offset[0] > 5.0 && shifted.offset[1] < -5.0 && shifted.bones[1].turn == posed.bones[1].turn, "{:?}", shifted.offset);
    // On the frame the pointer lets go, the chain is still shown where it was dragged
    // to, not where the project has it until the command is run.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (h.app.viewport.bone_joints[1] + egui::vec2(0.0, 100.0), h.app.viewport.bone_joints[1] + egui::vec2(-80.0, 60.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![Event::PointerMoved(to)]);
    let dragged = h.app.viewport.bone_joints[2];
    h.frame(vec![button(to, false)]);
    assert!((h.app.viewport.bone_joints[2] - dragged).length() < 0.5, "{:?} and then {:?}", dragged, h.app.viewport.bone_joints[2]);
    h.frame(vec![]);
    assert!((h.app.viewport.bone_joints[2] - dragged).length() < 0.5 && h.app.viewport.bone_held.is_none());
    h.app.session.undo();
    h.frame(vec![]);
    // A press off the chain does nothing when posing.
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(600.0, 150.0), Pos2::new(650.0, 180.0));
    assert_eq!(h.app.session.history().entries().len(), steps);

    // Keyed, a pose dragged on another frame is a key there, with the Animate switch on.
    h.app.run("deformer.setKey", json!({ "deformer": shifted.id.0, "frame": 0 }));
    (h.app.tools.frame, h.app.prefs.animate) = (6, true);
    h.frame(vec![]);
    // By the middle of the forearm, which hangs from the elbow.
    let elbow = h.app.viewport.bone_joints[1];
    h.drag_between(elbow + egui::vec2(0.0, 100.0), elbow + egui::vec2(60.0, 100.0));
    let keyed = chain(&h).unwrap();
    assert_eq!(keyed.bones[1].turns.keys().iter().map(|key| key.frame).collect::<Vec<_>>(), [0, 6]);
    assert!(keyed.bones[1].turn_at(6) != keyed.bones[1].turn_at(0));

    // With Alt held, a bone dragged by its end is made as long as the pointer is far from
    // its start: the upper arm, by the elbow, half as long again along the way it lies.
    let (shoulder, elbow) = (h.app.viewport.bone_joints[0], h.app.viewport.bone_joints[1]);
    let (alt, to) = (Modifiers { alt: true, ..Modifiers::NONE }, elbow + (elbow - shoulder) * 0.5);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(elbow)]);
    h.frame(vec![button(elbow, true)]);
    h.frame(vec![Event::PointerMoved(elbow + (to - elbow) * 0.5)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let pulled = chain(&h).unwrap();
    assert!((pulled.bones[0].stretch_at(6) - 1.5).abs() < 0.05 && pulled.bones[0].stretch_at(0) == 1.0, "{:?}", pulled.bones[0].stretches);
    assert!((pulled.bones[0].turn_at(6) - keyed.bones[0].turn_at(6)).abs() < 2.0 && pulled.bones[1].stretch_at(6) == 1.0);
    assert!((h.app.viewport.bone_joints[1] - to).length() < 3.0, "the chain is drawn as long as it is");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Pose Bones"), &None));
}

#[test]
fn on_a_tilted_layer_a_bone_is_turned_towards_the_pointer_as_it_is_seen() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "tilt": [50.0, 20.0] }));
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones }));
    (h.app.layer, h.app.peg) = (Some(layer), None);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    h.frame(vec![]);
    let joints = h.app.viewport.bone_joints.clone();
    assert_eq!(joints.len(), 3, "the chain is drawn");
    // The end of the second bone dragged up: it goes round the second joint towards where
    // the pointer is let go, on the screen's line from the joint through it.
    let to = joints[2] + egui::vec2(-20.0, -70.0);
    h.drag_between(joints[2], to);
    assert_eq!(h.app.error, None);
    h.frame(vec![]);
    let now = h.app.viewport.bone_joints.clone();
    let (pivot, end) = (now[1], now[2]);
    assert!((end - joints[2]).length() > 10.0, "it turned: {:?} to {end:?}", joints[2]);
    let (ray, along) = (to - pivot, end - pivot);
    let off = (ray.x * along.y - ray.y * along.x).abs() / ray.length();
    assert!(off < 3.0 && ray.dot(along) > 0.0, "{off} points off the line to the pointer");
    // The bone that was turned is the selected one, drawn in the accent's orange, until a
    // press on nothing lets it go.
    assert_eq!((h.app.viewport.bone_picked, h.app.viewport.bone_lit), (Some(1), Some(1)));
    let away = pivot + egui::vec2(160.0, 160.0);
    click(&mut h, away);
    h.frame(vec![]);
    assert_eq!((h.app.viewport.bone_picked, h.app.viewport.bone_lit), (None, None));
    // The click let the layer go, and its chain is drawn whole no more: with Always
    // Visible it is faint as the others are, and a click on it selects the layer again,
    // its chain whole, no bone selected, and poses nothing.
    assert_eq!(h.app.viewport.bone_joints.len(), 0);
    always_visible(&mut h, true);
    h.frame(vec![]);
    let faint = h.app.viewport.faint_chains.iter().find(|(of, ..)| *of == layer).map(|(.., joints)| joints.clone()).expect("drawn faint");
    let steps = h.app.session.history().entries().len();
    click(&mut h, faint[1] + (faint[2] - faint[1]) * 0.5);
    h.frame(vec![]);
    assert_eq!((h.app.layer, h.app.viewport.bone_joints.len(), h.app.viewport.bone_picked), (Some(layer), 3, None));
    assert_eq!(h.app.session.history().entries().len(), steps, "the click poses nothing");
    // Posed again, Deselect lets the bone go with the rest.
    let joints = h.app.viewport.bone_joints.clone();
    h.drag_between(joints[2], joints[2] + egui::vec2(10.0, 10.0));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.bone_picked, Some(1));
    run(&mut h, "edit.deselect");
    h.frame(vec![]);
    assert_eq!((h.app.viewport.bone_picked, h.app.viewport.bone_lit, h.app.viewport.bone_joints.len()), (None, None, 0));
}

#[test]
fn a_drawing_held_while_its_bones_move_has_ghosts_in_the_onion_skin() {
    use crate::onion::OnionMode;
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 9 }));
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones }));
    let bones = h.app.session.project().shots[0].deformers[0].id.0;
    for (frame, turn) in [(0, 0.0), (8, 60.0)] {
        h.app.run("deformer.setPose", json!({ "deformer": bones, "frame": frame, "bone": 1, "turn": turn, "animate": true }));
    }
    assert_eq!(h.app.error, None);
    (h.app.layer, h.app.tools.tool, h.app.tools.frame) = (Some(layer), Tool::Brush, 4);
    h.app.display.onion = true;
    // By frame, the frames around are bent otherwise; by drawing, the bones' keys are steps.
    for mode in [OnionMode::Frame, OnionMode::Drawing] {
        h.app.display.mode = mode;
        h.frame(vec![]);
        assert!(h.app.viewport.ghosts_drawn > 0, "{mode:?}: the held drawing has ghosts");
    }
    // Still bones: what looks the same is no ghost.
    h.app.run("deformer.removeKey", json!({ "deformer": bones, "frame": 8 }));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 0);
}

#[test]
fn the_delete_key_takes_the_selected_joint_or_point_out() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-150, 0], "bones": bones }));
    let chain = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        shot.deformer(shot.layer(layer).unwrap().deformer.unwrap()).unwrap().clone()
    };
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    // Not the chain's first joint, which is where it starts: nothing to delete.
    h.app.viewport.bone_joint = Some(0);
    assert!(!(commands::command("edit.delete").unwrap().enabled)(&h.app));
    h.app.viewport.bone_joint = Some(1);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((chain(&h).bones.len(), h.app.viewport.bone_joint, h.app.session.history().undo_label(), &h.app.error), (2, None, Some("Remove Bone"), &None));
    // A curve's point, while it keeps two.
    h.app.session.undo();
    h.app.run("deformer.delete", json!({ "deformer": chain(&h).id.0 }));
    h.app.run("deformer.new", json!({ "layer": layer.0, "curve": [[-150, 0], [0, 0], [150, 0]] }));
    h.app.viewport.bone_joint = Some(1);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((chain(&h).spine.len(), h.app.session.history().undo_label()), (2, Some("Remove Point")));
    h.app.viewport.bone_joint = Some(1);
    assert!(!(commands::command("edit.delete").unwrap().enabled)(&h.app), "a curve keeps two points");
}

#[test]
fn a_joints_circles_are_pulled_out_of_it_and_dragged_by_their_edges() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones }));
    pick_bones(&mut h, layer);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    let elbow = |h: &Harness| h.app.session.project().shots[0].deformers[0].bones[1].clone();
    assert_eq!(h.app.viewport.bone_circles, [(1, 0.0, 0.0)], "a joint is not round until it is made so");
    let joint = h.app.viewport.bone_joints[1];
    // The scene's units on screen: the first bone is 100 of them long.
    let unit = (joint - h.app.viewport.bone_joints[0]).length() / 100.0;

    // With Alt held, a drag out of the joint pulls its circles out: the inner as far as
    // the pointer, the outer half as far again.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let to = joint + egui::vec2(0.0, -40.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(joint)]);
    h.frame(vec![button(joint, true)]);
    h.frame(vec![Event::PointerMoved(joint + egui::vec2(0.0, -20.0))]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let pulled = elbow(&h);
    assert!((pulled.round * f64::from(unit) - 40.0).abs() < 1.0 && (pulled.fade - pulled.round * 1.5).abs() < 1e-6, "{pulled:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Bones' Weights"), &None));
    let [(1, round, fade)] = h.app.viewport.bone_circles[..] else { panic!("{:?}", h.app.viewport.bone_circles) };
    assert!((round - 40.0).abs() < 1.0 && (fade - 60.0).abs() < 1.5, "drawn as large as they are: {round} {fade}");
    assert_eq!(h.app.session.project().shots[0].deformers[0].bones.len(), 2, "no bone was pulled out of the chain");

    // The outer circle is dragged by its edge and leaves the inner where it is; the inner
    // takes the outer along, as far out as it was.
    h.drag_between(joint + egui::vec2(0.0, -fade), joint + egui::vec2(0.0, -fade - 20.0));
    let wider = elbow(&h);
    assert!(wider.round == pulled.round && ((wider.fade - pulled.fade) * f64::from(unit) - 20.0).abs() < 1.0, "{wider:?}");
    h.drag_between(joint + egui::vec2(0.0, -round), joint + egui::vec2(0.0, -round + 15.0));
    let smaller = elbow(&h);
    assert!(((pulled.round - smaller.round) * f64::from(unit) - 15.0).abs() < 1.0, "{smaller:?}");
    assert!(((smaller.fade - smaller.round) - (wider.fade - wider.round)).abs() < 1e-6, "{smaller:?}");
    // The outer circle is never inside the inner.
    let edge = h.app.viewport.bone_circles[0].2;
    h.drag_between(joint + egui::vec2(0.0, -edge), joint + egui::vec2(0.0, -5.0));
    assert_eq!(elbow(&h).fade, elbow(&h).round);
    assert_eq!(h.app.session.project().shots[0].deformers[0].bones.len(), 2);
}

#[test]
fn a_joint_is_selected_by_a_click_and_its_circles_are_dragged_while_posing() {
    let mut h = Harness::new();
    // Posed with the Animate switch off: on every frame, with no keys.
    h.app.prefs.animate = false;
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones }));
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    let chain = |h: &Harness| h.app.session.project().shots[0].deformers[0].clone();
    let (joint, steps) = (h.app.viewport.bone_joints[1], h.app.session.history().entries().len());
    let unit = (joint - h.app.viewport.bone_joints[0]).length() / 100.0;

    // A click on the joint between the bones selects it, and changes nothing.
    assert_eq!(h.app.viewport.bone_joint, None);
    click(&mut h, joint);
    assert_eq!((h.app.viewport.bone_joint, h.app.session.history().entries().len()), (Some(1), steps));
    // It has no circles yet, and shows a ring to pull them out by: dragged from 14 points
    // out to 50, the inner circle is 50 points and the outer half as large again.
    h.drag_between(joint + egui::vec2(0.0, -14.0), joint + egui::vec2(0.0, -50.0));
    let pulled = chain(&h).bones[1].clone();
    assert!((pulled.round * f64::from(unit) - 50.0).abs() < 1.0 && (pulled.fade - pulled.round * 1.5).abs() < 1e-6, "{pulled:?}");
    assert_eq!((h.app.session.history().undo_label(), pulled.turn, &h.app.error), (Some("Set Bones' Weights"), 0.0, &None));
    // The outer circle by its edge, while posing too; the joint stays selected.
    h.drag_between(joint + egui::vec2(0.0, -75.0), joint + egui::vec2(0.0, -90.0));
    let wider = chain(&h).bones[1].clone();
    assert!(wider.round == pulled.round && (wider.fade * f64::from(unit) - 90.0).abs() < 1.0, "{wider:?}");
    assert_eq!(h.app.viewport.bone_joint, Some(1));
    // A drag by the joint itself still turns the bone before it, and a click on the
    // chain's start or on nothing lets the joint go.
    h.drag_between(joint, joint + egui::vec2(-20.0, 60.0));
    assert!(chain(&h).bones[0].turn.abs() > 10.0 && chain(&h).bones[1].round == pulled.round);
    let start = h.app.viewport.bone_joints[0];
    click(&mut h, start);
    assert_eq!(h.app.viewport.bone_joint, None);
    // Unselected, its circles are out of reach while posing: a press on one's edge that
    // is on no bone does nothing.
    let (steps, elbow) = (h.app.session.history().entries().len(), h.app.viewport.bone_joints[1]);
    let edge = h.app.viewport.bone_circles[0].1;
    let off = elbow + (start - elbow).rot90().normalized() * edge;
    h.drag_between(off, off + egui::vec2(12.0, 12.0));
    assert_eq!((h.app.session.history().entries().len(), chain(&h).bones[1].round), (steps, pulled.round));
}

#[test]
fn a_click_with_the_bones_tool_selects_a_drawing_as_bent_and_the_transform_box_is_round_the_bend() {
    let mut h = Harness::new();
    // An arm along the middle on the first layer, and a stroke higher up on a second.
    h.drag();
    let arm = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let other = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    // The arm is given two bones, and its forearm is swung down a quarter round.
    h.app.layer = Some(arm);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    h.app.tools.add_bones = true;
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    h.drag_between(Pos2::new(700.0, 350.0), Pos2::new(500.0, 550.0));
    let steps = h.app.session.history().entries().len();
    // A click on the other drawing selects it; one on nothing lets go of it.
    click(&mut h, Pos2::new(400.0, 250.0));
    assert_eq!(h.app.layer, Some(other));
    click(&mut h, Pos2::new(400.0, 450.0));
    assert_eq!(h.app.layer, None);
    // The forearm is clicked where it is seen bent, which is not where it was drawn.
    click(&mut h, Pos2::new(500.0, 450.0));
    assert_eq!(h.app.layer, Some(arm));
    // A click on the arm's own bone is the tool's: it selects nothing else and runs nothing.
    click(&mut h, Pos2::new(400.0, 350.0));
    assert_eq!((h.app.layer, h.app.session.history().entries().len()), (Some(arm), steps));

    // The Transform tool's box is round the arm as it is bent: down to the hand, and not
    // out to where the forearm was drawn.
    run(&mut h, "peg.addParent");
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    let handles = h.app.viewport.scale_handles.clone();
    let [top_left, _, bottom_right, ..] = handles[..] else { panic!("eight handles: {handles:?}") };
    assert!(top_left.x < 300.0 && bottom_right.x < 600.0 && bottom_right.y > 540.0, "{handles:?}");
}

#[test]
fn the_drawing_being_rigged_is_outlined_while_the_rest_is_edited() {
    let mut h = Harness::new();
    h.drag();
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    // Not while the Transform tool poses.
    assert!(h.app.viewport.rigged_outline.is_empty());
    // With the Bones tool, round the stroke from (300, 350) to (700, 350), before any bone.
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    let outline = h.app.viewport.rigged_outline.clone();
    let [top_left, _, bottom_right, _] = outline[..] else { panic!("four corners: {outline:?}") };
    assert!(top_left.x < 300.0 && bottom_right.x > 700.0 && top_left.y < 350.0 && bottom_right.y > 350.0, "{outline:?}");
}

#[test]
fn a_peg_that_follows_bones_is_shown_at_rest_while_their_rest_is_edited() {
    let mut h = Harness::new();
    h.drag();
    let arm = h.app.layer.unwrap();
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    h.app.tools.add_bones = true;
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    let bones = h.app.session.project().shots[0].deformers[0].id;
    h.app.run("deformer.setPose", json!({ "deformer": bones.0, "bone": 1, "turn": 90 }));
    let peg = h.app.session.project().shots[0].layers.iter().find(|layer| layer.id == arm).and_then(|layer| layer.parent);
    let fist = h.app.run_for("peg.new", json!({ "parent": peg.map(|peg| peg.0), "name": "Fist-P" })).unwrap()["id"].as_u64().unwrap();
    h.app.run("peg.setFollow", json!({ "peg": fist, "deformer": bones.0 }));
    let hand = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        let at = h.app.viewport.posed(shot).world(Some(PegId(fist)), 0).apply(iskra_model::Point::new(0.0, 0.0));
        (at.x, at.y)
    };
    // Posed, the fist is carried; while the rest is edited, it is where it is at rest.
    let (resting, posing) = (hand(&h), {
        h.app.tools.tool = Tool::Transform;
        h.frame(vec![]);
        hand(&h)
    });
    assert!(resting != posing, "{resting:?} {posing:?}");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    assert_eq!(hand(&h), resting);
    let still = h.app.session.project().shots[0].world(Some(PegId(fist)), 0).apply(iskra_model::Point::new(0.0, 0.0));
    assert_ne!((still.x, still.y), resting, "the project keeps the follow");
}

#[test]
fn a_pose_is_keyed_as_the_animate_switch_has_it() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    h.app.tools.add_bones = true;
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    h.app.tools.tool = Tool::Transform;
    let chain = |h: &Harness| h.app.session.project().shots[0].deformers[0].clone();
    // On: the forearm swung on frame 2 is keyed there, though it had no keys.
    (h.app.prefs.animate, h.app.tools.frame) = (true, 2);
    h.frame(vec![]);
    h.drag_between(Pos2::new(700.0, 350.0), Pos2::new(640.0, 490.0));
    let keyed = chain(&h);
    let frames: Vec<u32> = keyed.bones[1].turns.keys().iter().map(|key| key.frame).collect();
    assert_eq!(frames, [2]);
    assert!((keyed.bones[1].turns.keys()[0].value - 45.0).abs() < 2.0, "{:?}", keyed.bones[1]);
    // Off: a swing on frame 4 makes no key, and the key there is moved by as much.
    (h.app.prefs.animate, h.app.tools.frame) = (false, 4);
    h.frame(vec![]);
    // By the middle of the forearm: a press where the last drag let go would be a double
    // click.
    h.drag_between(Pos2::new(570.0, 420.0), Pos2::new(600.0, 350.0));
    let moved = chain(&h);
    let frames: Vec<u32> = moved.bones[1].turns.keys().iter().map(|key| key.frame).collect();
    assert_eq!(frames, [2]);
    assert!(moved.bones[1].turns.keys()[0].value.abs() < 2.0, "{:?}", moved.bones[1]);
}

#[test]
fn the_bones_tool_lays_a_curve_over_the_envelope_a_layer_has() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let envelope = iskra_model::DeformerId(
        h.app.run_for("deformer.new", json!({ "layer": layer.0, "envelope": [[-200, -40], [200, -40], [200, 40], [-200, 40]] })).unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    // The layer selected, nothing picked: the tool shows no deformer, and a drag lays one.
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }]);
    run(&mut h, "tool.bones");
    h.app.tools.lays = Lays::Curve;
    h.frame(vec![]);
    assert!(h.app.viewport.bone_joints.is_empty(), "the envelope is not shown to be changed");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    let shot = h.app.shot().unwrap();
    let curve = h.app.bones_in_hand.expect("the curve laid is in hand").0;
    let stack = shot.deformer_stack(shot.layer(layer).unwrap().deformer);
    assert_eq!((stack, &h.app.error), (vec![envelope, curve], &None), "the curve is above the envelope on its wire");
    // The curve laid is in hand, and shown; the envelope's node or row picks it instead.
    h.frame(vec![]);
    assert_eq!((h.app.bones_in_hand, h.app.viewport.bone_joints.len()), (Some((curve, layer)), 2));
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }, Action::PickBones(envelope)]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.bone_joints.len(), 4);
}

#[test]
fn the_bones_tool_lays_a_curve_and_moves_its_points() {
    let mut h = Harness::new();
    // Posed with the Animate switch off: on every frame, with no keys.
    h.app.prefs.animate = false;
    h.frame(vec![]);
    // A stroke to bend, from (300, 350) to (700, 350) on screen.
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.bones");
    h.app.tools.lays = Lays::Curve;
    h.frame(vec![]);
    let curve = |h: &Harness| h.app.session.project().shots[0].deformers.first().cloned();
    // A drag along the drawing lays the curve's first two points, and the layer is given
    // to it; a drag from anywhere else pulls a third out of its end.
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    let laid = curve(&h).expect("a curve was made");
    assert!(laid.is_curve() && laid.spine.len() == 2 && laid.bones.is_empty() && laid.name.ends_with("-Curve"), "{laid:?}");
    assert_eq!((h.app.session.project().shots[0].layers[0].deformer, &h.app.error), (Some(laid.id), &None));
    h.app.tools.add_bones = true;
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    let three = curve(&h).unwrap();
    assert_eq!((three.spine.len(), h.app.session.history().undo_label()), (3, Some("Set Bones' Rest")));
    assert!((three.spine[2].at[0] - three.spine[1].at[0] - (three.spine[1].at[0] - three.spine[0].at[0])).abs() < 1.0, "{:?}", three.spine);
    // A drag on a point moves it at rest: the drawing stays as it was drawn.
    let middle = h.app.viewport.bone_joints[1];
    h.drag_between(middle, middle + egui::vec2(0.0, 10.0));
    assert!(curve(&h).unwrap().spine[1].at[1] > three.spine[1].at[1] && h.app.viewport.bent_tiles == 0);
    h.app.session.undo();
    h.frame(vec![]);

    // Posing: a drag on a point moves it on the frame, and the drawing follows the line.
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    let end = h.app.viewport.bone_joints[2];
    let unit = f64::from((end - h.app.viewport.bone_joints[0]).length()) / (three.spine[2].at[0] - three.spine[0].at[0]);
    h.drag_between(end, end + egui::vec2(0.0, 80.0));
    let posed = curve(&h).unwrap();
    assert!(
        (posed.spine[2].moved[1] * unit - 80.0).abs() < 1.0 && posed.spine[2].moved[0].abs() < 0.5 && posed.spine[1].moved == [0.0, 0.0],
        "{:?}",
        posed.spine
    );
    assert_eq!((h.app.session.history().undo_label(), posed.spine[2].at, &h.app.error), (Some("Pose Bones"), three.spine[2].at, &None));
    assert!(h.app.viewport.bent_tiles > 0 && (h.app.viewport.bone_joints[2] - end - egui::vec2(0.0, 80.0)).length() < 1.0);
    // A click on a point selects it, its end too, and changes nothing; a press off its
    // points does nothing while posing but let the selected one go.
    let steps = h.app.session.history().entries().len();
    let on = h.app.viewport.bone_joints[2];
    click(&mut h, on);
    assert_eq!((h.app.viewport.bone_joint, h.app.session.history().entries().len()), (Some(2), steps));
    h.drag_between(Pos2::new(400.0, 200.0), Pos2::new(450.0, 230.0));
    assert_eq!((h.app.viewport.bone_joint, h.app.session.history().entries().len()), (None, steps));
    // A selected point with no circles has a ring to pull them out by: dragged from 14
    // points out to 40, the curve reaches 40 points to the side there, fading to 60.
    click(&mut h, on);
    h.drag_between(on + egui::vec2(0.0, -14.0), on + egui::vec2(0.0, -40.0));
    let reach = curve(&h).unwrap().circles(2);
    assert!((reach[0] * unit - 40.0).abs() < 1.0 && (reach[1] - reach[0] * 1.5).abs() < 1e-6, "{reach:?}");
    assert_eq!((h.app.session.history().undo_label(), curve(&h).unwrap().circles(1), &h.app.error), (Some("Set Bones' Weights"), [0.0, 0.0], &None));
    let [_, _, (2, inner, outer)] = h.app.viewport.bone_circles[..] else { panic!("{:?}", h.app.viewport.bone_circles) };
    assert!((inner - 40.0).abs() < 1.0 && (outer - 60.0).abs() < 1.5);
    // Its reach shown: dots on the stroke, which lies along the line and takes all of it,
    // each in the colour of the point it is nearest along the line: the first's at the
    // start, the others' further on.
    h.app.viewport.show_reach = true;
    h.frame(vec![]);
    let dots = h.app.viewport.reach_dots.clone();
    let nearest = |of: usize| dots.iter().filter(|(at, _)| *at == of).count();
    assert!(nearest(0) > 0 && nearest(1) + nearest(2) > 0, "{dots:?}");
    h.app.viewport.show_reach = false;
    h.frame(vec![]);
    // Its stiff ends, each a diamond beside where it stops along the line, at its ends
    // while they are nothing long: the first's dragged forty points along the line makes it
    // as long, as one step, and the other stays.
    let handles = h.app.viewport.stiff_handles.clone();
    assert_eq!(handles.len(), 2, "{handles:?}");
    let first = h.app.viewport.bone_joints[0];
    assert!((handles[0] - first).length() < 25.0 && (handles[1] - first).length() > 100.0, "{handles:?} by {first:?}");
    h.drag_between(handles[0], handles[0] + egui::vec2(40.0, 0.0));
    let ends = curve(&h).unwrap().ends;
    assert!((ends[0] * unit - 40.0).abs() < 4.0 && ends[1] == 0.0, "{ends:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Bones' Weights"), &None));
    let moved = h.app.viewport.stiff_handles[0];
    assert!((moved.x - handles[0].x - 40.0).abs() < 4.0, "the diamond went along: {moved:?}");
    h.app.session.undo();
    h.frame(vec![]);
    // The outer one by its edge; and Properties has both as numbers, two a point.
    h.drag_between(on + egui::vec2(0.0, -outer), on + egui::vec2(0.0, -outer - 20.0));
    let wider = curve(&h).unwrap().circles(2);
    assert!(wider[0] == reach[0] && ((wider[1] - reach[1]) * unit - 20.0).abs() < 1.0, "{wider:?}");
    // Each point has where it is, across and down, and its two circles: in numbers. The
    // first point's place dragged across by forty points of the screen moves it, at half
    // a unit a point.
    // Then the curve's two stiff ends, and whether its tight bends fold. The selected
    // point, the last, has where it lies at rest and its one handle too.
    assert_eq!((h.app.viewport.bone_joint, h.app.properties.drawn.bone_fields.len()), (Some(2), 3 * 4 + 2 + 1 + 2 * 2));
    // They are below what the panel shows: it is scrolled to them.
    let below = h.app.properties.drawn.bone_fields[0].center();
    h.frame(vec![Event::PointerMoved(Pos2::new(below.x, 560.0))]);
    let (unit_of, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -160.0));
    h.frame(vec![Event::MouseWheel { unit: unit_of, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let (across, before) = (h.app.properties.drawn.bone_fields[0], curve(&h).unwrap().joints(Some(0))[0]);
    let panel = |h: &Harness| h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
    assert!(panel(&h).contains_rect(across), "{across:?}");
    h.drag_between(across.center(), across.center() + egui::vec2(40.0, 0.0));
    let after = curve(&h).unwrap().joints(Some(0))[0];
    assert!((10.0..=22.0).contains(&(after.x - before.x)) && after.y == before.y, "{before:?} to {after:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Pose Bones"), &None));
    // The selected point's rest dragged lays the curve anew, and leaves its pose; its
    // handle dragged poses the curve on the frame, and leaves the rest.
    h.frame(vec![Event::PointerMoved(Pos2::new(below.x, 560.0))]);
    let delta = egui::vec2(0.0, -300.0);
    h.frame(vec![Event::MouseWheel { unit: unit_of, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let (rest, was) = (h.app.properties.drawn.bone_fields[15], curve(&h).unwrap());
    assert!(panel(&h).contains_rect(rest) && !h.app.tools.rest(), "{rest:?} in {:?}", panel(&h));
    h.drag_between(rest.center(), rest.center() + egui::vec2(40.0, 0.0));
    let laid = curve(&h).unwrap();
    assert!((10.0..=22.0).contains(&(laid.spine[2].at[0] - was.spine[2].at[0])) && laid.spine[2].moved == was.spine[2].moved, "{:?}", laid.spine[2]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, laid.spine[1].at), (Some("Set Bones' Rest"), &None, was.spine[1].at));
    let handle = h.app.properties.drawn.bone_fields[17];
    assert!(panel(&h).contains_rect(handle), "{handle:?} in {:?}", panel(&h));
    h.drag_between(handle.center(), handle.center() + egui::vec2(40.0, 0.0));
    let (swung, before) = (curve(&h).unwrap(), laid.handles_at(2, 0).unwrap());
    let now = swung.handles_at(2, 0).unwrap();
    assert!((10.0..=22.0).contains(&(now.into[0] - before.into[0])) && (now.into[1] - before.into[1]).abs() < 1e-6, "{before:?} to {now:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, swung.spine[2].bend, swung.line(None)), (Some("Pose Bones"), &None, None, laid.line(None)));
    // The first stiff end dragged makes it longer, as one step.
    let stiff = h.app.properties.drawn.bone_fields[12];
    h.drag_between(stiff.center(), stiff.center() + egui::vec2(40.0, 0.0));
    let ends = curve(&h).unwrap().ends;
    assert!((10.0..=22.0).contains(&ends[0]) && ends[1] == 0.0, "{ends:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Bones' Weights"), &None));
    // Its tight bends squeezed, unless *Fold* is ticked.
    assert!(!curve(&h).unwrap().folds);
    let fold = h.app.properties.drawn.bone_fields[14].center();
    click(&mut h, fold);
    assert_eq!((curve(&h).unwrap().folds, h.app.session.history().undo_label(), &h.app.error), (true, Some("Set Bones' Weights"), &None));
    h.app.session.undo();
    h.app.session.undo();
    h.app.session.undo();
    // Keyed, a point moved on another frame with the Animate switch on is a key there,
    // and the curve has its row on the timeline with the keys of its pose.
    h.app.run("deformer.setKey", json!({ "deformer": posed.id.0, "frame": 0 }));
    (h.app.tools.frame, h.app.prefs.animate) = (5, true);
    h.frame(vec![]);
    let end = h.app.viewport.bone_joints[2];
    h.drag_between(end, end + egui::vec2(-30.0, 0.0));
    assert_eq!(curve(&h).unwrap().spine[2].moves.keys().iter().map(|key| key.frame).collect::<Vec<_>>(), [0, 5]);
    assert_eq!((h.app.timeline.bone_names.len(), h.app.timeline.bone_key_marks.len(), h.app.layer), (1, 2, Some(layer)));
}

#[test]
fn the_bones_tool_lays_an_envelope_as_an_oval_and_moves_its_points() {
    let mut h = Harness::new();
    // Posed with the Animate switch off: on every frame, with no keys.
    h.app.prefs.animate = false;
    h.frame(vec![]);
    // A stroke to hold, from (300, 350) to (700, 350) on screen.
    h.drag();
    run(&mut h, "tool.bones");
    h.app.tools.lays = Lays::Envelope;
    h.frame(vec![]);
    let envelope = |h: &Harness| h.app.session.project().shots[0].deformers.first().cloned();
    // A box dragged out round the stroke lays an oval of four points: the middles of the
    // box's sides, from the top round.
    h.drag_between(Pos2::new(280.0, 300.0), Pos2::new(720.0, 400.0));
    let laid = envelope(&h).expect("an envelope was made");
    assert!(laid.is_envelope() && laid.spine.len() == 4 && laid.name.ends_with("-Envelope"), "{laid:?}");
    assert_eq!((h.app.session.project().shots[0].layers[0].deformer, &h.app.error), (Some(laid.id), &None));
    let on_screen = h.app.viewport.bone_joints.clone();
    for (point, at) in on_screen.iter().zip([Pos2::new(500.0, 300.0), Pos2::new(720.0, 350.0), Pos2::new(500.0, 400.0), Pos2::new(280.0, 350.0)]) {
        assert!((*point - at).length() < 1.5, "{on_screen:?}");
    }
    // Posing: its right point pulled out by 60 takes the end of the stroke with it.
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.bent_tiles, 0);
    h.drag_between(on_screen[1], on_screen[1] + egui::vec2(60.0, 0.0));
    let posed = envelope(&h).unwrap();
    assert!(posed.spine[1].moved[0] > 10.0 && posed.spine[1].moved[1].abs() < 0.5 && posed.spine[3].moved == [0.0, 0.0], "{:?}", posed.spine);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Pose Bones"), &None));
    assert!(h.app.viewport.bent_tiles > 0 && (h.app.viewport.bone_joints[1] - on_screen[1] - egui::vec2(60.0, 0.0)).length() < 1.0);
    // Its points are selected and have circles as a curve's.
    let on = h.app.viewport.bone_joints[0];
    click(&mut h, on);
    assert_eq!((h.app.viewport.bone_joint, h.app.viewport.bone_circles.len()), (Some(0), 4));
}

#[test]
fn a_curves_points_have_handles_and_points_are_put_in_and_taken_out() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    // A curve of three points along the stroke: at scene x -150, 0 and 150.
    h.app.run("deformer.new", json!({ "layer": layer.0, "curve": [[-150, 0], [0, 0], [150, 0]] }));
    pick_bones(&mut h, layer);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Bones;
    h.frame(vec![]);
    let curve = |h: &Harness| h.app.session.project().shots[0].deformers[0].clone();
    let points = h.app.viewport.bone_joints.clone();
    let unit = f64::from((points[2] - points[0]).length()) / 300.0;

    // A drag that starts on the line between two points puts a point in there, where it
    // is let go, and the new point is the selected one.
    let on_line = points[0] + (points[1] - points[0]) * 0.5;
    h.drag_between(on_line, on_line + egui::vec2(0.0, -30.0));
    let four = curve(&h);
    assert_eq!((four.spine.len(), h.app.session.history().undo_label(), h.app.viewport.bone_joint, &h.app.error), (4, Some("Add Point"), Some(1), &None));
    assert!(
        (four.spine[1].at[0] + 75.0).abs() < 1.0 && (four.spine[1].at[1] * unit + 30.0).abs() < 1.0 && four.spine[2].at == [0.0, 0.0],
        "{:?}",
        four.spine[1].at
    );
    // Every point shows its handles, the ends one each, and the selected point its two:
    // the one the line arrives by, and the one it leaves by. One dragged swings the other
    // round to stay in line with it.
    assert_eq!(h.app.viewport.handles_shown, vec![0, 1, 1, 2, 2, 3]);
    let [(false, _), (true, out)] = h.app.viewport.bone_handles[..] else { panic!("{:?}", h.app.viewport.bone_handles) };
    assert_eq!(four.spine[1].bend, None);
    let point = h.app.viewport.bone_joints[1];
    h.drag_between(out, point + egui::vec2(0.0, 50.0));
    let bend = curve(&h).spine[1].bend.expect("the point has handles of its own");
    assert!(bend.out[0].abs() < 0.5 && (bend.out[1] * unit - 50.0).abs() < 1.0 && bend.into[0].abs() < 0.5 && bend.into[1] < -5.0, "{bend:?}");
    assert_eq!((h.app.session.history().undo_label(), h.app.viewport.bone_joint, curve(&h).spine.len()), (Some("Shape Curve at Point"), Some(1), 4));
    // With Alt held the other stays where it is: a corner.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let [(false, _), (true, out)] = h.app.viewport.bone_handles[..] else { panic!("{:?}", h.app.viewport.bone_handles) };
    let to = point + egui::vec2(40.0, 0.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(out)]);
    h.frame(vec![button(out, true)]);
    h.frame(vec![Event::PointerMoved(out + (to - out) * 0.5)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let broken = curve(&h).spine[1].bend.unwrap();
    assert!((broken.out[0] * unit - 40.0).abs() < 1.0 && broken.out[1].abs() < 0.5 && broken.into == bend.into, "{broken:?}");
    // The end of a curve has the one handle, since no line runs on from it.
    click(&mut h, points[2]);
    assert_eq!((h.app.viewport.bone_joint, h.app.viewport.bone_handles.len(), h.app.viewport.bone_handles[0].0), (Some(3), 1, false));
    // While the curve is posed the handles are shown too, and one dragged poses it: the
    // line passes the point another way on the frame, and its rest is as it was.
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    click(&mut h, point);
    let [(false, _), (true, out)] = h.app.viewport.bone_handles[..] else { panic!("{:?}", h.app.viewport.bone_handles) };
    let to = point + egui::vec2(30.0, 30.0);
    h.drag_between(out, to);
    let posed = curve(&h);
    let swung = posed.handles_at(1, 0).unwrap();
    assert_eq!((posed.spine[1].bend, h.app.session.history().undo_label(), &h.app.error), (Some(broken), Some("Pose Bones"), &None));
    assert!((swung.out[0] * unit - 30.0).abs() < 1.0 && (swung.out[1] * unit - 30.0).abs() < 1.0 && posed.line(Some(0)) != posed.line(None), "{swung:?}");
    let [(false, _), (true, shown)] = h.app.viewport.bone_handles[..] else { panic!("{:?}", h.app.viewport.bone_handles) };
    assert!((shown - to).length() < 1.5, "{shown:?} {to:?}");
    h.app.session.undo();
    // Taken out, a point leaves the others as they were.
    h.app.run("deformer.removeKnot", json!({ "deformer": curve(&h).id.0, "knot": 1 }));
    assert_eq!((curve(&h).spine.len(), curve(&h).spine[1].at, &h.app.error), (3, [0.0, 0.0], &None));
}

#[test]
fn a_curves_handle_dragged_stays_where_it_is_let_go_where_a_peg_carries_its_start() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "curve": [[-150, 0], [0, 0], [150, 0]] })).unwrap()["id"].as_u64().unwrap();
    // The first point wired to a peg that has moved and turned since.
    let body = h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setPort", json!({ "deformer": made, "port": "start", "peg": body }));
    h.app.run("peg.setTransform", json!({ "peg": body, "position": [-40, 60], "rotation": 30 }));
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    // Each point's handle, dragged as the curve is posed, is shown where it was let go.
    for knot in [1, 0] {
        let point = h.app.viewport.bone_joints[knot];
        click(&mut h, point);
        let &(_, out) = h.app.viewport.bone_handles.iter().find(|(out, _)| *out).expect("a handle out");
        let to = point + egui::vec2(30.0, 30.0);
        h.drag_between(out, to);
        h.frame(vec![]);
        let &(_, shown) = h.app.viewport.bone_handles.iter().find(|(out, _)| *out).expect("a handle out");
        assert!((shown - to).length() < 1.5, "point {knot}: {shown:?} {to:?} {:?}", h.app.error);
    }
}

#[test]
fn a_layer_that_bones_bend_is_drawn_bent_in_the_viewport() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    h.frame(vec![]);
    // At rest the bones bend nothing, and the layer is drawn the plain way.
    assert!(h.app.viewport.tiles_shown() > 0 && h.app.viewport.bent_tiles == 0);
    // Posed, its tiles are drawn through the deformer's mesh; on the frames where the
    // pose is the rest, they are not.
    h.app.run("deformer.setKey", json!({ "deformer": made, "frame": 0 }));
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 8, "bone": 1, "turn": 70 }));
    h.frame(vec![]);
    assert_eq!((h.app.tools.frame, h.app.viewport.bent_tiles), (0, 0));
    h.app.tools.frame = 8;
    h.frame(vec![]);
    assert!(h.app.viewport.bent_tiles > 0 && h.app.viewport.bent_tiles == h.app.viewport.tiles_shown());
}

#[test]
fn a_click_on_another_rigged_drawing_with_the_bones_tool_selects_it_and_adds_no_bone() {
    let mut h = Harness::new();
    // Two drawings, one above the other, each with a bone along it.
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    let bone = json!([{ "angle": 0, "length": 100 }]);
    for layer in [first, second] {
        h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bone }));
    }
    let bones = |h: &Harness| h.app.session.project().shots[0].deformers.iter().map(|chain| chain.bones.len()).collect::<Vec<_>>();
    h.app.layer = Some(first);
    run(&mut h, "tool.bones");
    assert!(!h.app.tools.add_bones, "off at first");
    // A click on the other drawing, off the chain in hand, selects that drawing.
    click(&mut h, Pos2::new(650.0, 250.0));
    assert_eq!((h.app.layer, bones(&h), &h.app.error), (Some(second), vec![1, 1], &None));
}

#[test]
fn always_visible_shows_every_rigged_layers_bones_faint() {
    let mut h = Harness::new();
    h.drag();
    let rigged = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": rigged.0, "origin": [-100, 0], "bones": bones }));
    let shot = h.app.session.project().shots[0].id;
    let other = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0 })).unwrap()["id"].as_u64().unwrap());
    // Another layer selected, with the brush: the bones are not seen.
    (h.app.layer, h.app.tools.tool) = (Some(other), Tool::Brush);
    h.frame(vec![]);
    assert!(h.app.viewport.faint_chains.is_empty());
    // Always Visible on: the rigged layer's three joints are seen, faint.
    always_visible(&mut h, true);
    h.frame(vec![]);
    let faint = h.app.viewport.faint_chains.clone();
    assert_eq!(faint.iter().map(|(layer, _, joints)| (*layer, joints.len())).collect::<Vec<_>>(), [(rigged, 3)]);
    // Not on the Storyboard page.
    h.app.page = Page::Storyboard;
    h.frame(vec![]);
    assert!(
        h.app.viewport.faint_chains.is_empty() && h.app.session.project().shots[0].deformers.iter().all(|bones| bones.always_visible),
        "the switch stays on for the Animation page"
    );
    h.app.page = Page::Animation;
    h.frame(vec![]);
    // With the Bones tool on the rigged layer's chain, picked, it is drawn whole, and not
    // faint as well.
    h.app.layer = Some(rigged);
    pick_bones(&mut h, rigged);
    run(&mut h, "tool.bones");
    assert!(h.app.viewport.faint_chains.is_empty());
    assert_eq!(h.app.viewport.bone_joints, faint[0].2, "in the same place");
}

#[test]
fn always_visible_shows_every_deformer_on_a_layers_wire() {
    let mut h = Harness::new();
    h.drag();
    let arm = h.app.layer.unwrap();
    let made = |h: &mut Harness, params: Value| iskra_model::DeformerId(h.app.run_for("deformer.new", params).unwrap()["id"].as_u64().unwrap());
    let envelope = made(&mut h, json!({ "layer": arm.0, "envelope": [[0, -40], [200, -40], [200, 40], [0, 40]] }));
    let curve = made(&mut h, json!({ "layer": arm.0, "curve": [[0, 0], [100, 0], [200, 0]], "over": true }));
    let shot = h.app.session.project().shots[0].id;
    let other = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0 })).unwrap()["id"].as_u64().unwrap());
    let faint = |h: &mut Harness| {
        h.frame(vec![]);
        h.app.viewport.faint_chains.iter().map(|(layer, _, joints)| (*layer, joints.len())).collect::<Vec<_>>()
    };
    // Another layer selected: each deformer is seen as its own switch says, the curve's
    // three points alone, then the envelope's four as well.
    (h.app.layer, h.app.tools.tool) = (Some(other), Tool::Brush);
    h.app.run("deformer.setAlwaysVisible", json!({ "deformer": curve.0, "visible": true }));
    assert_eq!(faint(&mut h), [(arm, 3)]);
    always_visible(&mut h, true);
    assert_eq!(faint(&mut h), [(arm, 4), (arm, 3)]);
    // The envelope picked with the Bones tool is drawn whole: the curve stays faint.
    h.app.layer = Some(arm);
    h.app.bones_in_hand = Some((envelope, arm));
    run(&mut h, "tool.bones");
    assert_eq!(faint(&mut h), [(arm, 3)]);
}

#[test]
fn a_click_on_a_chain_seen_faint_selects_its_bones() {
    let mut h = Harness::new();
    h.drag();
    let rigged = h.app.layer.unwrap();
    // The chain well above the drawing, where nothing is painted.
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": rigged.0, "origin": [-100, -120], "bones": bones }));
    run(&mut h, "layer.new");
    let other = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Transform;
    always_visible(&mut h, true);
    h.frame(vec![]);
    let [(chained, bones, joints)] = &h.app.viewport.faint_chains[..] else { panic!("one faint chain: {:?}", h.app.viewport.faint_chains) };
    assert_eq!(*chained, rigged);
    let bones = *bones;
    // Between two joints, along the bone.
    let on = joints[0] + (joints[1] - joints[0]) * 0.5;
    click(&mut h, on);
    assert_eq!((h.app.layer, h.app.bones_in_hand, h.app.picked.clone()), (Some(rigged), Some((bones, rigged)), [bones.0].into()));
    // The layer in hand, a click on a bone of it selects them as well, and poses nothing.
    let steps = h.app.session.history().entries().len();
    h.app.picked = [rigged.0].into();
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, on);
    assert_eq!((h.app.layer, h.app.picked.clone(), h.app.session.history().entries().len()), (Some(rigged), [bones.0].into(), steps));
    // With Peg Selection on too: the bones, not the peg above their layer.
    h.app.run("peg.new", json!({ "aboveLayer": rigged.0, "name": "Above" }));
    (h.app.layer, h.app.peg) = (Some(other), None);
    assert!(h.app.shot().unwrap().layer(rigged).unwrap().parent.is_some());
    h.app.tools.peg_select = true;
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, on);
    assert_eq!((h.app.layer, h.app.peg, h.app.picked.clone()), (Some(rigged), None, [bones.0].into()));
    assert!(h.app.viewport.scale_handles.is_empty(), "the peg has no box");
    assert!(h.app.prefs.peg_select, "kept for the next start");
    h.app.tools.peg_select = false;
    // Off, it is not seen and not taken: the click is on nothing.
    h.app.layer = Some(other);
    always_visible(&mut h, false);
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, on);
    assert_ne!(h.app.layer, Some(rigged));
}

/// A chain's reach is shown over every drawing it bends, the layer it is on and one under a
/// peg that bends by it, and a ring a place over what it only carries, under that peg's
/// child (a fist under the forearm's peg); the folds of every drawing it bends.
#[test]
fn the_reach_is_shown_over_every_drawing_the_chain_bends_or_carries() {
    let mut h = Harness::swatches();
    h.drag();
    let arm = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": arm.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    // A forearm under a peg that bends by the chain, and a fist under that peg's child.
    let layer_with_stroke = |h: &mut Harness, y: f32| {
        let layer = h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap();
        h.app.layer = Some(LayerId(layer));
        h.frame(vec![]);
        h.drag_between(Pos2::new(300.0, y), Pos2::new(700.0, y));
        layer
    };
    let (forearm, fist) = (layer_with_stroke(&mut h, 380.0), layer_with_stroke(&mut h, 320.0));
    let forearm_peg = h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap();
    let fist_peg = h.app.run_for("peg.new", json!({ "parent": forearm_peg })).unwrap()["id"].as_u64().unwrap();
    h.app.run("layer.setParent", json!({ "layer": forearm, "parent": forearm_peg }));
    h.app.run("layer.setParent", json!({ "layer": fist, "parent": fist_peg }));
    h.app.run("peg.setFollow", json!({ "peg": forearm_peg, "deformer": made, "bends": true }));
    assert_eq!(h.app.error, None);
    // The chain in hand, posed, its reach shown.
    h.app.layer = Some(arm);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Transform;
    h.app.viewport.show_reach = true;
    h.frame(vec![]);
    let shown = h.app.viewport.reach_layers.clone();
    assert!(shown.contains(&arm) && shown.contains(&LayerId(forearm)) && !shown.contains(&LayerId(fist)), "{shown:?}");
    let carried = &h.app.viewport.carried_dots;
    assert!(!carried.is_empty() && carried.iter().all(|(layer, _)| *layer == LayerId(fist)), "{}", carried.len());
    // One grid for all of them: unposed, no two dots nearer than its step, whichever
    // drawings they stand for.
    let all: Vec<Pos2> = h.app.viewport.reach_dots.iter().map(|(_, at)| *at).chain(carried.iter().map(|(_, at)| *at)).collect();
    let nearest = all.iter().enumerate().flat_map(|(i, a)| all[i + 1..].iter().map(move |b| (*a - *b).length())).fold(f32::INFINITY, f32::min);
    assert!(nearest > 10.0, "two dots {nearest} apart");
    // Without Extended Reach, over the chain's own layer alone.
    h.app.prefs.reach_own_only = true;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.reach_layers, vec![arm]);
    assert!(h.app.viewport.carried_dots.is_empty() && !h.app.viewport.reach_dots.is_empty());
    h.app.prefs.reach_own_only = false;
    // Bent back on itself, the forearm is folded too, and its folds are shown.
    h.app.viewport.show_reach = false;
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 0, "bone": 1, "turn": 175 }));
    h.frame(vec![]);
    assert!(h.app.viewport.fold_dots.len() > 2, "{}", h.app.viewport.fold_dots.len());
    assert!(h.app.viewport.carried_dots.is_empty(), "rings only with the reach shown");
    // Folds switched off: none.
    h.app.prefs.hide_folds = true;
    h.frame(vec![]);
    assert!(h.app.viewport.fold_dots.is_empty());
}

#[test]
fn a_stroke_on_a_layer_that_bones_bend_lands_where_it_is_seen() {
    let mut h = Harness::swatches();
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 0, "bone": 1, "turn": 70 }));
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    let painted = |h: &Harness| {
        let shot = h.app.session.project().shots[0].clone();
        let drawing = shot.layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let iskra_model::ArtContent::Indexed(surface) = &drawing.layer(h.app.tools.art).unwrap().content else { panic!("indexed line art") };
        let bounds = surface.bounds();
        let all = (bounds.y0..bounds.y1).flat_map(|y| (bounds.x0..bounds.x1).map(move |x| (x, y)));
        all.filter(|(x, y)| surface.pixel(*x, *y).coverage > 0).collect::<std::collections::BTreeSet<_>>()
    };
    let before = painted(&h);
    // A short stroke where the turned bone now lies, a little way along it.
    let (shot, shown) = (h.app.session.project().shots[0].clone(), h.app.viewport.shown_in.unwrap());
    let (density, warp) =
        (shot.layer(layer).unwrap().density, shot.deformer(iskra_model::DeformerId(made)).unwrap().warp(0, shot.layer(layer).unwrap().density));
    let along = (70f64.to_radians().cos() * 50.0, 70f64.to_radians().sin() * 50.0);
    let middle = h.app.viewport.view.to_screen(shown.center(), [along.0, along.1]);
    h.drag_between(middle - egui::vec2(6.0, 0.0), middle + egui::vec2(6.0, 0.0));
    assert_eq!(h.app.error, None);
    // What it painted, as the bones carry it, is under where the pen went: not where the
    // drawing was before the bones bent it.
    let new: Vec<(i32, i32)> = painted(&h).difference(&before).copied().collect();
    assert!(new.len() > 20, "{}", new.len());
    let count = new.len() as f64;
    let drawn = iskra_drawing::Point::new(
        new.iter().map(|(x, _)| f64::from(*x) + 0.5).sum::<f64>() / count,
        new.iter().map(|(_, y)| f64::from(*y) + 0.5).sum::<f64>() / count,
    );
    let carried = warp.apply(drawn);
    let seen = h.app.viewport.view.to_screen(shown.center(), [carried.x / density, carried.y / density]);
    assert!((seen - middle).length() < 3.0, "{seen:?} for {middle:?}");
    assert!((carried.x - drawn.x).hypot(carried.y - drawn.y) > 20.0, "and the bones do move it: {drawn:?} to {carried:?}");
    // The bones' reach, shown with the Bones tool: dots over the drawing, each of the bone
    // that has most of that place. Beside the middle of a bone, the dots are that bone's.
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Transform;
    h.app.viewport.show_reach = true;
    h.frame(vec![]);
    let dots = h.app.viewport.reach_dots.clone();
    assert!(!dots.is_empty() && dots.iter().any(|(bone, _)| *bone == 1), "{}", dots.len());
    let nearest = |to: Pos2| dots.iter().min_by(|a, b| (a.1 - to).length().total_cmp(&(b.1 - to).length())).map(|(bone, _)| *bone);
    assert_eq!(nearest(middle), Some(1), "by the turned bone where it is seen");
    // Only where something is painted: every dot is within a cell of a painted pixel, as
    // the bones carry it.
    let seen: Vec<Pos2> = painted(&h)
        .iter()
        .map(|(x, y)| warp.apply(iskra_drawing::Point::new(f64::from(*x) + 0.5, f64::from(*y) + 0.5)))
        .map(|at| h.app.viewport.view.to_screen(shown.center(), [at.x / density, at.y / density]))
        .collect();
    for (_, dot) in &dots {
        let away = seen.iter().map(|pixel| (*pixel - *dot).length()).fold(f32::INFINITY, f32::min);
        assert!(away < 25.0, "a dot {away} points from anything painted");
    }
    h.app.viewport.show_reach = false;
    // Where the bones turn the drawing over itself, red dots, shown while posing: none at
    // this bend, some with the bone turned nearly back on the first, none at rest.
    h.frame(vec![]);
    assert!(h.app.viewport.fold_dots.is_empty(), "{}", h.app.viewport.fold_dots.len());
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 0, "bone": 1, "turn": 175 }));
    h.frame(vec![]);
    assert!(!h.app.viewport.fold_dots.is_empty() && h.app.viewport.reach_dots.is_empty(), "folded, with the reach not shown");
    h.app.run("edit.undo", json!({}));
    h.frame(vec![]);
    assert!(h.app.viewport.fold_dots.is_empty());
    // The Select tool, dragged round that stroke where it is seen, selects it: the middle
    // of what is selected, as the bones carry it, is under the middle of the drag.
    run(&mut h, "tool.select");
    h.drag_between(middle - egui::vec2(14.0, 14.0), middle + egui::vec2(14.0, 14.0));
    let rect = h.app.viewport.selection.expect("a selection").rect;
    let centre = warp.apply(iskra_drawing::Point::new(f64::from(rect.x0 + rect.x1) / 2.0, f64::from(rect.y0 + rect.y1) / 2.0));
    let seen = h.app.viewport.view.to_screen(shown.center(), [centre.x / density, centre.y / density]);
    // Near enough: the rectangle is upright in the drawing, which the bone has turned.
    assert!((seen - middle).length() < 8.0, "{seen:?} for {middle:?}");
    assert!(rect.contains(drawn.x as i32, drawn.y as i32), "{rect:?} has the stroke at {drawn:?}");
}

#[test]
fn the_animation_menus_keyframe_commands_work_on_a_pose_of_bones() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    h.drag();
    let layer = h.app.layer.unwrap();
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    assert!(!enabled(&h, "key.add"), "nothing to key: no peg, no bones");
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let chain = |h: &Harness| h.app.session.project().shots[0].deformer(iskra_model::DeformerId(made)).cloned().unwrap();
    let keys = |h: &Harness| chain(h).key_frames().into_iter().collect::<Vec<_>>();
    // With no peg to key, the commands are the pose's: a keyframe added, gone to, held, removed.
    h.app.tools.frame = 6;
    assert!(enabled(&h, "key.add") && !enabled(&h, "key.remove"));
    run(&mut h, "key.add");
    h.app.tools.frame = 14;
    run(&mut h, "key.add");
    assert_eq!((keys(&h), h.app.session.history().undo_label(), &h.app.error), (vec![6, 14], Some("Add Keyframe"), &None));
    assert!(!enabled(&h, "key.add") && enabled(&h, "key.remove") && !enabled(&h, "key.smooth"), "a pose has no path");
    run(&mut h, "key.previous");
    assert_eq!(h.app.tools.frame, 6);
    run(&mut h, "key.next");
    assert_eq!(h.app.tools.frame, 14);
    run(&mut h, "key.hold");
    assert_eq!(chain(&h).interp(14).map(|(_, out)| out), Some(Interp::Hold));
    run(&mut h, "key.switchHeld");
    assert_eq!(chain(&h).interp(14).map(|(_, out)| out), Some(Interp::Linear));
    run(&mut h, "key.remove");
    assert_eq!((keys(&h), &h.app.error), (vec![6], &None));
    // Under a peg, the peg is what is keyed, but for the Bones tool: then it is the pose.
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.tools.frame = 10;
    run(&mut h, "key.add");
    let peg_keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    assert_eq!((peg_keys(&h), keys(&h)), (vec![10], vec![6]));
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 18 }]);
    run(&mut h, "tool.bones");
    run(&mut h, "key.add");
    assert_eq!((peg_keys(&h), keys(&h), &h.app.error), (vec![10], vec![6, 18], &None));
}

#[test]
fn a_chains_number_dragged_in_properties_leaves_it_where_its_start_port_carries_it() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    // A body wired into the start, and moved down: the chain goes with it.
    let body = h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setPort", json!({ "deformer": made, "port": "start", "peg": body }));
    h.app.run("peg.setTransform", json!({ "peg": body, "frame": 0, "position": [0, 80] }));
    run(&mut h, "tool.transform");
    (h.app.layer, h.app.peg) = (Some(layer), None);
    h.frame(vec![]);
    // Properties scrolled down to the chain's numbers.
    let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
    h.frame(vec![Event::PointerMoved(panel.center())]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -300.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let joints = h.app.viewport.bone_joints.clone();
    assert_eq!((joints.len(), &h.app.error), (3, &None));
    // The stiffness, after the move and a turn and a length a bone, held in the middle of
    // its drag: the chain stays where the body has it.
    let stiffness = h.app.properties.drawn.bone_fields[2 + 2 * 2];
    assert!(panel.contains_rect(stiffness), "{stiffness:?} in {panel:?}");
    let stiffness = stiffness.center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(stiffness)]);
    h.frame(vec![button(stiffness, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(stiffness + egui::vec2(3.0 * step as f32, 0.0))]);
    }
    assert!(h.app.properties.bones_edit.is_some(), "the drag is under way");
    let held = h.app.viewport.bone_joints.clone();
    assert!(joints.iter().zip(&held).all(|(was, now)| (*was - *now).length() < 0.5), "{joints:?} to {held:?}");
    h.frame(vec![button(stiffness + egui::vec2(30.0, 0.0), false)]);
    h.frame(vec![]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Bones' Weights"), &None));
}

#[test]
fn a_curves_first_point_in_properties_is_where_its_start_port_carries_it() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "curve": [[-150, 0], [0, 0], [150, 0]] })).unwrap()["id"].as_u64().unwrap();
    // A body wired into the start, and turned a quarter: the first point goes round with it.
    let body = h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setPort", json!({ "deformer": made, "port": "start", "peg": body }));
    h.app.run("peg.setTransform", json!({ "peg": body, "frame": 0, "rotation": 90 }));
    run(&mut h, "tool.transform");
    (h.app.layer, h.app.peg) = (Some(layer), None);
    h.frame(vec![]);
    let seen = |h: &Harness| h.app.session.project().shots[0].chain(iskra_model::DeformerId(made), 0).unwrap().joints(Some(0))[0];
    let before = seen(&h);
    // Its first field, across, dragged: the point is seen to move across, as the number
    // says, and not as its own pose would be turned by the body.
    let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
    h.frame(vec![Event::PointerMoved(panel.center())]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -300.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let across = h.app.properties.drawn.bone_fields[0];
    assert!(panel.contains_rect(across), "{across:?} in {panel:?}");
    h.drag_between(across.center(), across.center() + egui::vec2(40.0, 0.0));
    let after = seen(&h);
    assert!((10.0..=22.0).contains(&(after.x - before.x)) && (after.y - before.y).abs() < 1e-6, "{before:?} to {after:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Pose Bones"), &None));
}

#[test]
fn the_bones_panels_reset_puts_the_chain_back_in_its_setup_pose_on_the_frame() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let chain = |h: &Harness| h.app.session.project().shots[0].deformer(iskra_model::DeformerId(made)).cloned().unwrap();
    h.app.run("deformer.setKey", json!({ "deformer": made, "frame": 0 }));
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 8, "bone": 1, "turn": 70, "offset": [12, 5] }));
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 8, "offset": [12, 5] }));
    (h.app.tools.frame, h.app.layer, h.app.peg) = (8, Some(layer), None);
    h.frame(vec![]);
    // With Animate on, the setup pose is keyed on the frame, the other keys as they were.
    h.app.prefs.animate = true;
    // It is below what the panel shows: scrolled to.
    let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
    h.frame(vec![Event::PointerMoved(panel.center())]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -120.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let reset = h.app.properties.drawn.bones_reset.expect("the Bones panel has a Reset");
    assert!(panel.contains_rect(reset), "{reset:?} in {panel:?}");
    click(&mut h, reset.center());
    let now = chain(&h);
    assert_eq!((now.bones[1].turn_at(8), now.offset_at(8), now.bones[1].turn_at(0)), (0.0, [0.0, 0.0], 0.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Reset Pose"), &None));
}

#[test]
fn a_layers_bones_have_keys_on_the_timeline_numbers_in_properties_and_a_box_in_the_node_view() {
    use crate::nodes::Item;
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let made = iskra_model::DeformerId(made);
    h.frame(vec![]);
    let chain = |h: &Harness| h.app.session.project().shots[0].deformer(made).cloned().unwrap();
    let keys = |h: &Harness| chain(h).key_frames().into_iter().collect::<Vec<_>>();

    // The bones have a row of their own under the layer they bend, with no keys yet.
    let row = |h: &Harness, node: Node| h.app.timeline.names.iter().find(|(other, _)| *other == node).expect("the layer has a row").1;
    let [(named, name)] = h.app.timeline.bone_names[..] else { panic!("one row of bones: {:?}", h.app.timeline.bone_names) };
    assert!(named == made && name.top() > row(&h, Node::Layer(layer)).top() && name.left() > row(&h, Node::Layer(layer)).left());
    assert!(h.app.timeline.bone_key_marks.is_empty());

    // Keyed, the pose's keys are marks on that row. Dragging one four frames along moves it.
    h.app.run("deformer.setKey", json!({ "deformer": made.0, "frame": 0 }));
    h.app.run("deformer.setPose", json!({ "deformer": made.0, "frame": 8, "bone": 1, "turn": 70 }));
    h.frame(vec![]);
    let mark = |h: &Harness, frame: u32| h.app.timeline.bone_key_marks.iter().find(|(id, at, _)| (*id, *at) == (made, frame)).expect("the key has a mark").2;
    assert!((mark(&h, 8).center().y - name.center().y).abs() < 2.0, "on the bones' row");
    let from = mark(&h, 8).center();
    h.drag_between(from, from + egui::vec2(64.0, 0.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label(), &h.app.error), (vec![0, 12], Some("Move Keyframe"), &None));
    // Clicking one goes to its frame and selects the layer the bones bend.
    h.app.layer = None;
    let on = mark(&h, 12).center();
    click(&mut h, on);
    assert_eq!((h.app.tools.frame, h.app.layer, h.app.peg), (12, Some(layer), None));

    // Properties has the pose in numbers: where the chain is moved to, then a turn a
    // bone. One dragged is one step, and on a frame between keys it would be a key.
    let steps = h.app.session.history().entries().len();
    // Two fields for the move, a turn and a length a bone, then the stiffness, a hold a
    // bone, and two circles, a pull and a crease a joint.
    assert_eq!(h.app.properties.drawn.bone_fields.len(), 2 + 2 * 2 + 1 + 2 + 4);
    // They are below what the panel shows: it is scrolled to them.
    let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
    h.frame(vec![Event::PointerMoved(panel.center())]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -120.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let across = h.app.properties.drawn.bone_fields[0];
    h.drag_between(across.center(), across.center() + egui::vec2(60.0, 0.0));
    let posed = chain(&h);
    assert!(posed.offset_at(12)[0] > 20.0 && posed.offset_at(0) == [0.0, 0.0] && posed.bones[1].turn_at(12) == 70.0, "{:?}", posed.offsets);
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("Pose Bones"), steps + 1));
    assert_eq!((&h.app.properties.bones_edit, &h.app.error, keys(&h)), (&None, &None, vec![0, 12]));

    // In the node view the chain is a box, wired to the layer it bends. A wire dragged
    // from under it onto another layer bends that one too, and Alt-click cuts it.
    let sleeve = LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    run(&mut h, "panel.nodeView");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let bent = |h: &Harness, layer: LayerId| h.app.session.project().shots[0].layer(layer).unwrap().deformer;
    assert!(at(&h, Item::Deformer(made)).center().y < at(&h, Item::Layer(layer)).center().y, "over the layer it bends");
    h.drag_between(at(&h, Item::Deformer(made)).center_bottom(), at(&h, Item::Layer(sleeve)).center());
    assert_eq!(
        (bent(&h, sleeve), bent(&h, layer), h.app.session.history().undo_label(), &h.app.error),
        (Some(made), Some(made), Some("Set Layer's Deformer"), &None)
    );
    assert_eq!(h.app.timeline.bone_names.len(), 1, "a chain that bends two layers is listed once");
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    // The wire arrives a quarter along the layer's top; half way along, it is half way
    // between its ends.
    let target = at(&h, Item::Layer(sleeve));
    let end = target.center_top() - egui::vec2(target.width() / 4.0, 0.0);
    let pos = at(&h, Item::Deformer(made)).center_bottom() + (end - at(&h, Item::Deformer(made)).center_bottom()) / 2.0;
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: alt };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((bent(&h, sleeve), bent(&h, layer), &h.app.error), (None, Some(made), &None));
    // A click on the chain's box selects the layer it bends.
    let on = at(&h, Item::Deformer(made)).center();
    click(&mut h, on);
    assert_eq!(h.app.layer, Some(layer));
    // Its place there is kept with the shot when it is dragged.
    let before = at(&h, Item::Deformer(made));
    h.drag_between(before.center(), before.center() + egui::vec2(-40.0, -30.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Node"), &None));
    assert!((at(&h, Item::Deformer(made)).center() - before.center() - egui::vec2(-40.0, -30.0)).length() < 8.0);
    // A bone is taken out of the chain from Properties: a button a bone, while there are two.
    h.frame(vec![]);
    // It is below what the panel shows: the panel is scrolled to it.
    let below = h.app.properties.drawn.bone_removes[0].center();
    h.frame(vec![Event::PointerMoved(Pos2::new(below.x, 600.0))]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -200.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let [first, _] = h.app.properties.drawn.bone_removes[..] else { panic!("a button a bone: {:?}", h.app.properties.drawn.bone_removes) };
    assert!(first.bottom() < 700.0, "{first:?}");
    click(&mut h, first.center());
    assert_eq!((chain(&h).bones.len(), h.app.session.history().undo_label(), &h.app.error), (1, Some("Remove Bone"), &None));
    h.frame(vec![]);
    assert!(h.app.properties.drawn.bone_removes.is_empty(), "the last bone stays");
}

#[test]
fn a_chain_of_bones_on_a_tilted_layer_is_drawn_in_perspective_with_it() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "tilt": [50.0, 20.0] }));
    let bones = json!([{ "angle": 0, "length": 300 }, { "angle": 0, "length": 300 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-300, 0], "bones": bones }));
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }]);
    run(&mut h, "tool.bones");
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    // Its joints are where the camera sees those places of the tilted layer: the far end
    // of the chain is not where a flat layer's would be.
    let (shot, shown) = (h.app.session.project().shots[0].clone(), h.app.viewport.shown_in.unwrap());
    let leant = shot.projected(Some(peg), 0).expect("the layer is tilted");
    let [_, _, end] = h.app.viewport.bone_joints[..] else { panic!("three joints: {:?}", h.app.viewport.bone_joints) };
    let seen = leant.apply(iskra_drawing::Point::new(300.0, 0.0)).unwrap();
    let there = h.app.viewport.view.to_screen(shown.center(), [seen.x, seen.y]);
    let flat = h.app.viewport.view.to_screen(shown.center(), [300.0, 0.0]);
    assert!((end - there).length() < 0.5 && (end - flat).length() > 3.0, "{end:?}, in perspective {there:?}, flat {flat:?}");
}

#[test]
fn the_transform_tool_poses_bones_on_them_and_moves_the_peg_off_them() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.select_layer();
    // A bone laid along the stroke with the Bones tool.
    run(&mut h, "tool.bones");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    let chain = |h: &Harness| h.app.session.project().shots[0].deformers.first().cloned().expect("a chain was made");
    assert_eq!(chain(&h).bones.len(), 1);
    run(&mut h, "tool.transform");
    h.frame(vec![]);
    assert!(!h.app.tools.rest(), "the Transform tool poses, it doesn't lay");
    assert_eq!(h.app.viewport.bone_joints.len(), 2, "the bones are shown with it");
    // On the bone's end, a drag turns the bone and leaves the peg.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(300.0, 550.0));
    assert!((chain(&h).bones[0].turn - 90.0).abs() < 2.0, "{:?}", chain(&h).bones);
    assert_eq!((h.app.session.history().undo_label(), peg_transform(&h, peg).position), (Some("Pose Bones"), [0.0, 0.0]));
    // Off the bones, a drag moves the peg, and a joint it passes over stays as it was.
    let turn = chain(&h).bones[0].turn;
    h.drag_between(Pos2::new(600.0, 250.0), Pos2::new(300.0, 350.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
    assert_eq!(chain(&h).bones[0].turn, turn);
}

#[test]
fn the_transform_tools_pointer_shows_over_bones_points_and_handles() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    run(&mut h, "tool.transform");
    h.app.picked = [made].into();
    h.frame(vec![]);
    let over = |h: &mut Harness, at: Pos2| {
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![]);
        h.cursor
    };
    // On its joints and on a bone between them, and not off them.
    let joints = h.app.viewport.bone_joints.clone();
    assert_eq!(joints.len(), 3);
    for at in [joints[0], joints[1], joints[2], joints[0] + (joints[1] - joints[0]) * 0.5] {
        assert_eq!(over(&mut h, at), egui::CursorIcon::Move, "{at:?}");
    }
    let off = joints[1] + egui::vec2(0.0, 80.0);
    assert_eq!(over(&mut h, off), egui::CursorIcon::Default);
    // It stays while a bone is dragged, though the pointer leaves it.
    let (from, button) = (joints[2], egui::PointerButton::Primary);
    over(&mut h, from);
    h.frame(vec![Event::PointerButton { pos: from, button, pressed: true, modifiers: Modifiers::NONE }]);
    assert_eq!(over(&mut h, off), egui::CursorIcon::Move);
    h.frame(vec![Event::PointerButton { pos: off, button, pressed: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    // A curve's points and handles have it too.
    h.app.run("deformer.delete", json!({ "deformer": made }));
    let points = json!([[-150, 0], [0, 60], [150, 0]]);
    let curve = h.app.run_for("deformer.new", json!({ "layer": layer.0, "curve": points })).unwrap()["id"].as_u64().unwrap();
    h.app.picked = [curve].into();
    h.frame(vec![]);
    let point = h.app.viewport.bone_joints[1];
    assert_eq!(over(&mut h, point), egui::CursorIcon::Move);
    click(&mut h, point);
    h.frame(vec![]);
    let handle = h.app.viewport.bone_handles[0].1;
    assert!((handle - point).length() > 12.0, "{handle:?} {point:?}");
    assert_eq!((over(&mut h, handle), h.app.error.clone()), (egui::CursorIcon::Move, None));
}

#[test]
fn with_bones_selected_the_transform_tool_leaves_the_peg() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.select_layer();
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.bones");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    run(&mut h, "tool.transform");
    let chain = |h: &Harness| h.app.session.project().shots[0].deformers[0].clone();
    let bones = chain(&h).id;
    let ctx = h.ctx.clone();
    let select = |h: &mut Harness, bones: Option<iskra_model::DeformerId>| {
        let picked = bones.into_iter().flat_map(|bones| [Action::PickBones(bones), Action::Pick(vec![bones.0])]);
        let actions = [Action::Select { node: Some(Node::Layer(layer)), frame: 0 }].into_iter().chain(picked).collect();
        h.app.timeline_actions(&ctx, actions);
        (0..30).for_each(|_| h.frame(vec![]));
    };
    // The layer selected: the peg has its box and its pivot.
    select(&mut h, None);
    assert!(h.app.viewport.pivot_on_screen.is_some() && !h.app.viewport.scale_handles.is_empty());
    // The bones selected: neither, and a drag that misses them changes nothing.
    select(&mut h, Some(bones));
    assert!(h.app.viewport.pivot_on_screen.is_none() && h.app.viewport.scale_handles.is_empty());
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(600.0, 250.0), Pos2::new(600.0, 450.0));
    assert_eq!((h.app.session.history().entries().len(), peg_transform(&h, peg).position), (steps, [0.0, 0.0]));
    // Nor does a click that misses them, on the drawing they bend, let them go; with Peg
    // Selection on too.
    for peg_select in [false, true] {
        h.app.tools.peg_select = peg_select;
        click(&mut h, Pos2::new(650.0, 350.0));
        assert_eq!((h.app.layer, h.app.peg, h.app.picked.clone()), (Some(layer), None, [bones.0].into()));
        (0..30).for_each(|_| h.frame(vec![]));
    }
    h.app.tools.peg_select = false;
    // On them, a drag poses them.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(300.0, 550.0));
    assert!((chain(&h).bones[0].turn - 90.0).abs() < 2.0, "{:?}", chain(&h).bones);
    // The layer selected again, its peg is moved as before.
    select(&mut h, None);
    h.drag_between(Pos2::new(600.0, 250.0), Pos2::new(600.0, 300.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
}

#[test]
fn the_bones_tool_shows_only_the_layer_in_hand_at_rest() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.drag();
    let posed_layer = h.app.layer.unwrap();
    run(&mut h, "tool.bones");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    run(&mut h, "tool.transform");
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(300.0, 550.0));
    h.frame(vec![]);
    assert!(h.app.viewport.bent_tiles > 0, "posed, the drawing bends");
    // With the Bones tool on another layer, the posed one stays posed.
    run(&mut h, "layer.new");
    assert_ne!(h.app.layer, Some(posed_layer));
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    assert!(h.app.viewport.bent_tiles > 0, "another layer's bones stay posed");
    // On its own layer, it is shown as drawn.
    h.app.layer = Some(posed_layer);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.bent_tiles, 0);
}

#[test]
fn add_bones_is_on_after_a_layers_first_bone() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "tool.bones");
    h.frame(vec![]);
    assert!(!h.app.tools.add_bones);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(500.0, 350.0));
    assert!(h.app.tools.add_bones, "on, for the next bone");
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(700.0, 350.0));
    let layer = h.app.session.project().shots[0].layer(h.app.layer.unwrap()).cloned().unwrap();
    let chain = h.app.session.project().shots[0].deformer(layer.deformer.unwrap()).cloned().unwrap();
    assert_eq!((chain.bones.len(), &h.app.error), (2, &None));
}

/// The onion skin and the light table show all of what is in hand: a peg's whole tree, and
/// all that bones in hand by their row move, the layers under the pegs that follow them
/// included; a layer alone, itself.
#[test]
fn the_deformer_picked_in_a_stack_is_the_one_worked_on() {
    let mut h = Harness::new();
    let arm = h.app.layer.unwrap();
    let made = |h: &mut Harness, params: Value| iskra_model::DeformerId(h.app.run_for("deformer.new", params).unwrap()["id"].as_u64().unwrap());
    let envelope = made(&mut h, json!({ "layer": arm.0, "envelope": [[0, -40], [200, -40], [200, 40], [0, 40]] }));
    let curve = made(&mut h, json!({ "layer": arm.0, "curve": [[0, 0], [200, 0]] }));
    h.app.run("deformer.setAbove", json!({ "deformer": envelope.0, "above": curve.0 }));
    assert_eq!(h.app.error, None);
    let ctx = h.ctx.clone();
    let in_hand = |h: &Harness| {
        let shot = h.app.shot().unwrap();
        h.app.deformer_in_hand(shot, shot.layer(arm).unwrap())
    };
    // The highest on its wire, unless another is picked: by its row, or its node.
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }]);
    assert_eq!(in_hand(&h), Some(curve));
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }, Action::PickBones(envelope)]);
    h.frame(vec![]);
    assert_eq!((in_hand(&h), h.app.viewport.input.bones_in_hand), (Some(envelope), Some(envelope)));
    // Both have rows under the arm's, in the order they bend it.
    let rows = h.app.shot().unwrap().deformer_stack(Some(envelope));
    assert_eq!(rows, vec![envelope, curve]);
}

#[test]
fn a_deformer_picked_by_its_node_is_what_the_keys_and_curves_work_on() {
    let mut h = Harness::new();
    let arm = h.app.layer.unwrap();
    run(&mut h, "tool.transform");
    h.app.run("peg.new", json!({ "aboveLayer": arm.0 }));
    let curve = iskra_model::DeformerId(h.app.run_for("deformer.new", json!({ "layer": arm.0, "curve": [[0, 0], [200, 0]] })).unwrap()["id"].as_u64().unwrap());
    // The layer in hand on a peg: that peg is keyed, not its curve.
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }]);
    assert!(h.app.target_peg().is_some() && h.app.keyed_bones().is_none());
    // The curve's node clicked, as the node view sends it: the curve, with the Transform tool.
    let node = vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }, Action::PickBones(curve), Action::Pick(vec![curve.0])];
    h.app.timeline_actions(&h.ctx.clone(), node);
    assert_eq!(h.app.keyed_bones().map(|bones| bones.id), Some(curve));
    // Its row on the timeline clicked does the same, and is lit alone, not the layer's.
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert!(h.app.keyed_bones().is_none());
    let row = h.app.timeline.bone_names.iter().find(|(id, _)| *id == curve).expect("the curve has a row").1;
    click(&mut h, row.center());
    assert_eq!((h.app.keyed_bones().map(|bones| bones.id), h.app.layer), (Some(curve), Some(arm)));
    assert_eq!(h.app.picked, [curve.0].into());
}

#[test]
fn a_curves_reach_lies_on_the_drawing_as_the_envelope_below_shapes_it() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    // A stroke from (300, 350) to (700, 350) on screen.
    h.drag();
    let arm = h.app.layer.unwrap();
    let made = |h: &mut Harness, params: Value| iskra_model::DeformerId(h.app.run_for("deformer.new", params).unwrap()["id"].as_u64().unwrap());
    let envelope = made(&mut h, json!({ "layer": arm.0, "envelope": [[-300, -60], [300, -60], [300, 60], [-300, 60]] }));
    let curve = made(&mut h, json!({ "layer": arm.0, "curve": [[-250, 0], [0, 0], [250, 0]], "over": true }));
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }, Action::PickBones(curve)]);
    run(&mut h, "tool.transform");
    h.app.viewport.show_reach = true;
    h.frame(vec![]);
    let lowest = |h: &Harness| h.app.viewport.reach_dots.iter().map(|(_, dot)| dot.y).fold(f32::MIN, f32::max);
    let before = lowest(&h);
    assert!(before > f32::MIN, "the reach is shown");
    // The envelope's lower side pulled down: the stroke is fatter there, and so is what the
    // curve takes of it.
    for knot in [2, 3] {
        let at = h.app.shot().unwrap().deformer(envelope).unwrap().spine[knot].at;
        h.app.run("deformer.setPose", json!({ "deformer": envelope.0, "knot": knot, "to": [at[0], 200] }));
    }
    h.frame(vec![]);
    assert!(lowest(&h) > before + 5.0, "{before} {}", lowest(&h));
}

#[test]
fn show_selected_shows_bones_picked_on_the_timeline_and_in_the_node_view() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let peg = h.app.session.execute("peg.new", json!({ "name": "Arm-P" })).unwrap()["id"].as_u64().unwrap();
    h.app.run("layer.setParent", json!({ "layer": layer.0, "parent": peg }));
    h.app.run("peg.setFolded", json!({ "peg": peg, "folded": true }));
    h.app.picked = [made].into();
    h.frame(vec![]);
    run(&mut h, "timeline.showSelected");
    assert_eq!(h.app.nodes.centre, Some(nodes::Item::Deformer(iskra_model::DeformerId(made))));
    assert!(!h.app.session.project().shots[0].folded.contains(&PegId(peg)), "the peg that put the bent layer's row away opened");
    h.frame(vec![]);
    assert!(h.app.timeline.reveal.is_none(), "the bones' row scrolled to");
}
