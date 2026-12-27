//! The function curves.

use super::*;

/// Several nodes picked, the function curves show each one's curve together, on one scale
/// or each from its least to its most, and a keyframe dragged is of its own curve alone.
#[test]
fn the_function_curves_show_and_edit_several_picked_nodes_together() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let first = h.app.peg.unwrap();
    let second = PegId(h.app.session.execute("peg.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    for (peg, turn) in [(first, 90.0), (second, -45.0)] {
        h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "rotation": turn }));
    }
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.app.picked = [first.0, second.0].into();
    h.frame(vec![]);
    // Both rotations, two keyframes each, the first's then the second's; on one scale the
    // first's turned up is above the second's turned down.
    let keys = |h: &Harness| h.app.curves.keys.clone();
    let both = keys(&h);
    assert_eq!(both.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [0, 20, 0, 20], "{:?}", h.app.error);
    assert!(both[1].1.y < both[0].1.y && both[3].1.y > both[2].1.y && both[1].1.y < both[3].1.y);
    // The second's last keyframe dragged down: the second peg turns further, the first not.
    let turned = |h: &Harness, peg: PegId| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(20).rotation;
    h.drag_between(both[3].1, both[3].1 + egui::vec2(0.0, 30.0));
    assert!(turned(&h, second) < -46.0 && (turned(&h, first) - 90.0).abs() < 1e-9, "{} {}", turned(&h, second), turned(&h, first));
    // Normalized, each goes from its least to its most: the first's top is its last key,
    // the second's its first, level with each other; and so their bottoms.
    h.app.curves.normalize = true;
    h.frame(vec![]);
    let now = keys(&h);
    assert!((now[1].1.y - now[2].1.y).abs() < 1.0 && (now[0].1.y - now[3].1.y).abs() < 1.0, "{now:?}");
    // One node picked again: its own curve alone, as before.
    h.app.picked = [first.0].into();
    h.frame(vec![]);
    assert_eq!(keys(&h).len(), 2);
}

#[test]
fn the_function_curves_zoom_about_the_pointer_pan_and_fit_again() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "key.add");
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "rotation": 90.0 }));
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.frame(vec![]);
    let key = |h: &Harness, frame: u32| h.app.curves.keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the curve").1;
    let (first, last) = (key(&h, 0), key(&h, 20));
    assert!(!h.app.curves.zoomed);
    // A pinch in by two over the last key: it stays under the pointer, the first twice as far.
    h.frame(vec![Event::PointerMoved(last)]);
    h.frame(vec![Event::Zoom(2.0)]);
    h.frame(vec![]);
    assert!(h.app.curves.zoomed);
    assert!((key(&h, 20) - last).length() < 1.0, "{:?} against {last:?}", key(&h, 20));
    let wide = key(&h, 20) - key(&h, 0);
    assert!((wide.x - 2.0 * (last - first).x).abs() < 1.0 && (wide.y - 2.0 * (last - first).y).abs() < 1.0, "{wide:?}");
    // With Alt, the frames alone: across twice again, up and down as it was.
    h.frame(vec![Event::PointerMoved(last), Event::ModifiersChanged(Modifiers::ALT), Event::Zoom(2.0)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let wider = key(&h, 20) - key(&h, 0);
    assert!((wider.x - 2.0 * wide.x).abs() < 1.0 && (wider.y - wide.y).abs() < 1.0, "{wider:?} against {wide:?}");
    // A trackpad's scroll pans: the keys move with it.
    let before = key(&h, 20);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(-30.0, 0.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert!((key(&h, 20).x - (before.x - 30.0)).abs() < 1.0, "{:?} against {before:?}", key(&h, 20));
    // A double-click where nothing is: fitted again, as before the zoom.
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let empty = Pos2::new(key(&h, 0).x.max(key(&h, 20).x) + 40.0, (first.y + last.y) / 2.0 - 40.0);
    let button = |pressed| Event::PointerButton { pos: empty, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(empty)]);
    for _ in 0..2 {
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
    }
    h.frame(vec![]);
    assert!(!h.app.curves.zoomed);
    assert!((key(&h, 0) - first).length() < 1.0 && (key(&h, 20) - last).length() < 1.0);
}

#[test]
fn the_function_curves_show_a_value_over_time_and_shape_how_it_gets_there() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // The rotation goes from 0 on frame 0 to 90 on frame 20.
    run(&mut h, "key.add");
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "rotation": 90.0 }));
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.frame(vec![]);
    let rotation = |h: &Harness, frame: u32| peg_transform_at(h, peg, frame).rotation;
    let key = |h: &Harness, frame: u32| h.app.curves.keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the curve").1;
    let handle = |h: &Harness, frame: u32, out: bool| h.app.curves.handles.iter().find(|(at, side, _)| (*at, *side) == (frame, out)).expect("a handle").2;
    let (first, last) = (key(&h, 0), key(&h, 20));
    assert!(last.x > first.x + 100.0 && last.y < first.y - 20.0, "later is to the right, more is up: {first:?} {last:?}");
    // Linear, the handles lie on the straight line between the keys, a third of the way in.
    let out = handle(&h, 0, true);
    assert!((out - (first + (last - first) / 3.0)).length() < 1.0, "{out:?}");
    assert!((rotation(&h, 5) - 22.5).abs() < 1e-6);

    // Pulling the first handle down to the level of its key: a slow start.
    let steps = h.app.session.history().entries().len();
    h.drag_between(out, Pos2::new(out.x, first.y));
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len(), &h.app.error), (Some("Set Keyframe Ease"), steps + 1, &None));
    assert!(rotation(&h, 5) < 15.0 && (rotation(&h, 20) - 90.0).abs() < 1e-9, "{}", rotation(&h, 5));
    assert!((handle(&h, 0, true).y - first.y).abs() < 1.0, "the handle is where it was left");
    // Only the rotation's key was eased; the position's on the same frame is as it was.
    let sides = |channel| h.app.session.project().shots[0].peg(peg).unwrap().animation.interp_of(0, Some(channel)).unwrap();
    assert!(matches!(sides(iskra_model::Channel::Rotation).1, Interp::Curve(_)) && sides(iskra_model::Channel::Position).1 == Interp::Linear);

    // Dragging a keyframe up raises its value; the frame stays.
    let last = key(&h, 20);
    h.drag_between(last, last - egui::vec2(0.0, 30.0));
    assert!(rotation(&h, 20) > 100.0 && h.app.session.history().undo_label() == Some("Rotate Peg"), "{}", rotation(&h, 20));
    // Anywhere else, the pointer puts the playhead on its frame.
    let on = key(&h, 20);
    click(&mut h, Pos2::new(on.x, on.y + 40.0));
    assert_eq!(h.app.tools.frame, 20);

    // The position's curve is the way along its path: its keys show, and don't drag here.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "position": [300.0, 0.0] }));
    h.app.curves.curve = curves::Curve::Position;
    h.frame(vec![]);
    let (first, last) = (key(&h, 0), key(&h, 20));
    assert!(last.y < first.y - 20.0);
    let steps = h.app.session.history().entries().len();
    h.drag_between(last, last + egui::vec2(0.0, 30.0));
    assert_eq!(h.app.session.history().entries().len(), steps);
    let into = handle(&h, 20, false);
    h.drag_between(into, Pos2::new(into.x, last.y));
    let x = |h: &Harness, frame: u32| peg_transform_at(h, peg, frame).position[0];
    assert!(x(&h, 15) > 240.0 && h.app.session.history().undo_label() == Some("Set Keyframe Ease"), "a slow arrival: {}", x(&h, 15));
}

#[test]
fn a_keys_value_dragged_on_the_curves_with_adjust_moves_the_picked_keys_alike() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // The rotation keyed on 0, 10 and 20.
    run(&mut h, "key.add");
    for (frame, rotation) in [(10, 40.0), (20, 10.0)] {
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "rotation": rotation }));
    }
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.frame(vec![]);
    let rotation = |h: &Harness, frame: u32| peg_transform_at(h, peg, frame).rotation;
    // With Adjust on and the key on 20 picked, the key on 10 dragged up takes it as far.
    h.app.prefs.adjust = true;
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 20)];
    let key = h.app.curves.keys.iter().find(|(at, _)| *at == 10).expect("the keyframe is on the curve").1;
    h.drag_between(key, key - egui::vec2(0.0, 30.0));
    let by = rotation(&h, 10) - 40.0;
    assert!(by > 1.0, "{by}");
    assert!((rotation(&h, 20) - 10.0 - by).abs() < 1e-9 && rotation(&h, 0) == 0.0, "{} {}", rotation(&h, 20), rotation(&h, 0));
    assert_eq!(h.app.error, None);
}

#[test]
fn a_charted_way_shows_its_in_betweens_on_the_curve_and_they_are_dragged() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // The rotation goes from 0 on frame 0 to 60 on frame 6, timed by a chart.
    run(&mut h, "key.add");
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 6, "rotation": 60.0 }));
    let chart = json!({ "owner": { "peg": peg.0 }, "value": "rotation", "from": 0, "to": 6, "spacing": [0.1, 0.2, 0.3, 0.6, 0.9] });
    h.app.run("keys.chart", chart);
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.frame(vec![]);
    // Its five in-betweens are points on the curve, and the eases have no handles there.
    let points = |h: &Harness| h.app.curves.chart_points.iter().filter(|(from, ..)| *from == 0).map(|(.., at)| *at).collect::<Vec<_>>();
    assert_eq!((points(&h).len(), h.app.curves.handles.iter().filter(|(frame, ..)| *frame == 0).count()), (5, 0));
    let rotation = |h: &Harness, frame: u32| peg_transform_at(h, peg, frame).rotation;
    // The third dragged down to a tenth of the way, by thirds with the other side left: the
    // two before it spaced evenly under it, as one undo step.
    h.app.prefs.breakdowns = crate::breakdown::Breakdowns { shown: true, rule: iskra_model::Spacing::Thirds, other_side: false };
    let (third, key) = (points(&h)[2], h.app.curves.keys[0].1);
    let steps = h.app.session.history().entries().len();
    h.drag_between(third, Pos2::new(third.x, key.y + (h.app.curves.keys[1].1.y - key.y) * 0.15));
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len(), &h.app.error), (Some("Space In-betweens"), steps + 1, &None));
    let third = rotation(&h, 3);
    assert!((third - 9.0).abs() < 0.5 && (rotation(&h, 1) - third / 3.0).abs() < 1e-6 && (rotation(&h, 2) - third * 2.0 / 3.0).abs() < 1e-6, "{third}");
    assert!((rotation(&h, 4) - 36.0).abs() < 1e-6 && (rotation(&h, 5) - 54.0).abs() < 1e-6, "the other side stays");
    // The position, not charted, keeps its handles.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 6, "position": [300.0, 0.0] }));
    h.app.curves.curve = curves::Curve::Position;
    h.frame(vec![]);
    assert!(points(&h).is_empty() && !h.app.curves.handles.is_empty());
}

#[test]
fn the_function_curves_show_a_pose_of_bones_and_its_keys_are_dragged() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    h.app.run("deformer.setKey", json!({ "deformer": made, "frame": 0 }));
    h.app.run("deformer.setPose", json!({ "deformer": made, "frame": 20, "bone": 1, "turn": 60 }));
    run(&mut h, "panel.curves");
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    let turn = |h: &Harness, frame: u32| h.app.session.project().shots[0].deformer(iskra_model::DeformerId(made)).unwrap().bones[1].turn_at(frame);
    let key = |h: &Harness, frame: u32| h.app.curves.keys.iter().find(|(at, _)| *at == frame).map(|(_, at)| *at);
    // With no peg, the curves are of the pose: the first bone's turn to begin with, which
    // has the one key that keyed the whole pose; the second bone's rises to a second.
    assert!(key(&h, 0).is_some() && key(&h, 20).is_none(), "{:?}", h.app.curves.keys);
    h.app.curves.pose = Some(curves::Pose::Turn(1));
    h.frame(vec![]);
    let (first, last) = (key(&h, 0).unwrap(), key(&h, 20).unwrap());
    assert!(last.x > first.x + 100.0 && last.y < first.y - 20.0, "later is to the right, more is up: {first:?} {last:?}");
    // The handle out of the first key pulled down to its level: a slow start, of all the
    // pose's values together, as one step.
    let out = h.app.curves.handles.iter().find(|(at, side, _)| (*at, *side) == (0, true)).expect("a pose's way is shaped by its handles").2;
    let linear = turn(&h, 5);
    h.drag_between(out, Pos2::new(out.x, first.y));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Keyframe Ease"), &None));
    assert!(turn(&h, 5) < linear - 2.0, "{} against {linear}", turn(&h, 5));
    let shot = h.app.session.project().shots[0].clone();
    let eased = shot.deformer(iskra_model::DeformerId(made)).unwrap().interp(0);
    assert!(matches!(eased, Some((_, iskra_model::Interp::Curve(_)))), "{eased:?}");
    h.frame(vec![]);
    let (first, last) = (key(&h, 0).unwrap(), key(&h, 20).unwrap());
    // Its last key dragged down to the level of the first: the bone turns less there, as one step.
    let steps = h.app.session.history().entries().len();
    h.drag_between(last, Pos2::new(last.x, first.y + (last.y - first.y) / 2.0));
    assert!((turn(&h, 20) - 30.0).abs() < 3.0 && turn(&h, 0) == 0.0, "{}", turn(&h, 20));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Pose Bones"), &None));
}

#[test]
fn the_function_curves_show_an_effect_nodes_number_and_shape_it() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    let node = h.app.run_for("effect.new", json!({ "kind": "transparency", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    h.app.run("effect.set", json!({ "effect": node, "param": "amount", "value": 0 }));
    h.app.run("effect.setKey", json!({ "effect": node, "frame": 0 }));
    h.app.run("effect.set", json!({ "effect": node, "param": "amount", "value": 100, "frame": 20 }));
    run(&mut h, "panel.curves");
    // Picked alone, the node is what the curves are of.
    h.app.picked = [node].into();
    h.frame(vec![]);
    h.frame(vec![]);
    let key = |h: &Harness, frame: u32| h.app.curves.keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the curve").1;
    let handle = |h: &Harness, frame: u32, out: bool| h.app.curves.handles.iter().find(|(at, side, _)| (*at, *side) == (frame, out)).expect("a handle").2;
    let amount = |h: &Harness, frame: u32| h.app.session.project().shots[0].effect(iskra_model::EffectId(node)).unwrap().number("amount", frame);
    assert!(key(&h, 20).y < key(&h, 0).y - 20.0, "the number rises: {:?}", h.app.curves.keys);
    assert_eq!(amount(&h, 10), 50.0);
    // A keyframe dragged down lowers the number there, within its range.
    let last = key(&h, 20);
    h.drag_between(last, Pos2::new(last.x, (last.y + key(&h, 0).y) / 2.0));
    assert!((amount(&h, 20) - 50.0).abs() < 8.0 && h.app.session.history().undo_label() == Some("Set Effect") && h.app.error.is_none(), "{}", amount(&h, 20));
    // The handle out of the first keyframe, laid level, starts the number slowly.
    let (first, out) = (key(&h, 0), handle(&h, 0, true));
    let before = amount(&h, 5);
    h.drag_between(out, Pos2::new(out.x, first.y));
    assert!(amount(&h, 5) < before - 1.0 && h.app.session.history().undo_label() == Some("Set Keyframe Ease"), "{} then {}", before, amount(&h, 5));
    assert_eq!(&h.app.error, &None);
}
