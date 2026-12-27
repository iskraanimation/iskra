//! Pose Controls: the node, the Poses and Controls panels.

use super::*;

#[test]
fn a_pose_control_is_dragged_in_the_viewport_and_keys_its_peg() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let run = |h: &mut Harness, id: &str, params: Value| h.app.session.execute(id, params).unwrap();
    let head = run(&mut h, "peg.new", json!({ "name": "Head-P" }))["id"].as_u64().unwrap();
    let shape = json!({ "slider": { "stops": 3, "across": true } });
    let control = run(&mut h, "control.new", json!({ "name": "HEAD", "shape": shape, "values": [{ "peg": [head, "x"] }] }))["id"].as_u64().unwrap();
    run(&mut h, "control.editPoses", json!({ "control": control, "frame": 0 }));
    for (stop, x) in [(0, -50.0), (1, 10.0), (2, 90.0)] {
        run(&mut h, "peg.setTransform", json!({ "peg": head, "position": [x, 0.0] }));
        run(&mut h, "control.store", json!({ "control": control, "at": [stop, 0] }));
    }
    run(&mut h, "control.done", json!({ "control": control }));
    h.frame(vec![]);
    let handle = |h: &Harness| h.app.viewport.controls_drawn.iter().find(|(id, _)| id.0 == control).map(|(_, at)| *at).expect("drawn");
    let x = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        shot.pose(shot.peg(iskra_model::PegId(head)).unwrap(), 0).position[0]
    };
    assert_eq!(x(&h), 0.0, "the rig as it was until the point is put");
    // Dragged along the slider past its end, whatever the tool: held at the last stop, and
    // the peg keyed with Animate on.
    h.app.prefs.animate = true;
    let from = handle(&h);
    h.drag_between(from, from + egui::vec2(2000.0, 0.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Set Pose Control Point"), &None));
    assert_eq!(x(&h), 90.0);
    let shot = &h.app.session.project().shots[0];
    assert!(shot.control(iskra_model::PoseControlId(control)).unwrap().track.is_empty(), "the control has no keys");
    assert_eq!(shot.peg(iskra_model::PegId(head)).unwrap().animation.position.keys().len(), 1, "the peg has");
    assert!(handle(&h).x > from.x + 50.0, "its point drawn where it went");
    // Fixed to the viewport's top left corner, in screen points, whatever the zoom.
    run(&mut h, "control.place", json!({ "control": control, "corner": "topLeft", "at": [100.0, 100.0], "size": 120.0 }));
    h.frame(vec![]);
    let corner = h.app.viewport.shown_in.unwrap().left_top();
    assert!((handle(&h) - (corner + egui::vec2(160.0, 100.0))).length() < 0.5, "{:?} {corner:?}", handle(&h));
    // Put away, it is not drawn nor dragged.
    run(&mut h, "control.setShown", json!({ "controls": [control], "shown": false }));
    h.frame(vec![]);
    assert!(h.app.viewport.controls_drawn.is_empty());
}

#[test]
fn pose_controls_are_not_drawn_on_the_storyboard_page() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.app.session.execute("control.new", json!({ "name": "FACE", "shape": "pad" })).unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.controls_drawn.len(), 1, "drawn on the Animation page");
    h.app.page = Page::Storyboard;
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.controls_drawn.is_empty());
}

#[test]
fn a_pose_control_on_the_peg_in_hand_is_moved_with_the_peg_unless_it_is_picked() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let run = |h: &mut Harness, id: &str, params: Value| h.app.session.execute(id, params).unwrap();
    let ctrl = run(&mut h, "peg.new", json!({ "name": "CTRL-P" }))["id"].as_u64().unwrap();
    let shape = json!({ "slider": { "stops": 2, "across": true } });
    let control = run(&mut h, "control.new", json!({ "name": "FACE", "shape": shape }))["id"].as_u64().unwrap();
    run(&mut h, "control.place", json!({ "control": control, "peg": ctrl, "at": [0.0, 0.0] }));
    (h.app.tools.tool, h.app.peg, h.app.layer) = (Tool::Transform, Some(PegId(ctrl)), None);
    h.app.viewport.view.zoom = 1.0;
    h.frame(vec![]);
    h.frame(vec![]);
    let [x0, _, x1, _] = h.app.viewport.scale_box.expect("a box round the control the peg carries").1;
    assert!(x1 - x0 >= 159.0, "as wide as the control: {x0} {x1}");
    let handle = |h: &Harness| h.app.viewport.controls_drawn.iter().find(|(id, _)| id.0 == control).map(|(_, at)| *at).expect("drawn");
    let x = |h: &Harness| {
        let shot = &h.app.session.project().shots[0];
        shot.pose(shot.peg(PegId(ctrl)).unwrap(), 0).position[0]
    };
    // Its peg in hand, a drag on the control moves the peg, the control with it: inside
    // the box, clear of its handles, of which the point at the slider's end is on one.
    let from = handle(&h) + egui::vec2(40.0, 0.0);
    h.drag_between(from, from + egui::vec2(40.0, 0.0));
    assert!(x(&h) > 1.0, "the peg moved: {} {:?}", x(&h), h.app.session.history().undo_label());
    assert_eq!(h.app.session.project().shots[0].control(iskra_model::PoseControlId(control)).unwrap().point, [0.0, 0.0]);
    // Picked, the control is dragged as a control.
    h.app.picked = [control].into();
    h.frame(vec![]);
    let (moved, from) = (x(&h), handle(&h));
    h.drag_between(from, from + egui::vec2(400.0, 0.0));
    assert_eq!((x(&h), h.app.session.history().undo_label()), (moved, Some("Set Pose Control Point")));
}

#[test]
fn show_selected_shows_a_pose_control_picked_on_the_timeline_and_in_the_node_view() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let run_ = |h: &mut Harness, id: &str, params: Value| h.app.session.execute(id, params).unwrap();
    let ctrl = run_(&mut h, "peg.new", json!({ "name": "CTRL-P" }))["id"].as_u64().unwrap();
    let control = run_(&mut h, "control.new", json!({ "name": "FACE", "shape": "pad" }))["id"].as_u64().unwrap();
    run_(&mut h, "control.place", json!({ "control": control, "peg": ctrl, "at": [0.0, 0.0] }));
    run_(&mut h, "peg.setFolded", json!({ "peg": ctrl, "folded": true }));
    h.app.picked = [control].into();
    h.frame(vec![]);
    run(&mut h, "timeline.showSelected");
    assert_eq!(h.app.nodes.centre, Some(nodes::Item::Control(iskra_model::PoseControlId(control))));
    assert!(!h.app.session.project().shots[0].folded.contains(&PegId(ctrl)), "the peg that put its row away opened");
    h.frame(vec![]);
    assert!(h.app.timeline.reveal.is_none(), "its row scrolled to");
    assert!(h.app.timeline.value_names.iter().any(|(of, _)| *of == timeline::Keyed::Control(iskra_model::PoseControlId(control))));
}

#[test]
fn poses_are_made_in_the_poses_panel_by_posing_the_rig_and_storing_it() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let head = h.app.session.execute("peg.new", json!({ "name": "Head-P" })).unwrap()["id"].as_u64().unwrap();
    h.app.peg = Some(iskra_model::PegId(head));
    h.app.prefs.animate = true;
    h.app.show_panel(Panel::Poses);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let press = |h: &mut Harness, label: &str| {
        let at = h.app.poses_panel.buttons.iter().find(|(text, _)| text == label).map(|(_, rect)| rect.center());
        click(h, at.unwrap_or_else(|| panic!("no {label}: {:?}", h.app.poses_panel.buttons.iter().map(|(t, _)| t).collect::<Vec<_>>())));
    };
    press(&mut h, "Slider");
    let control = |h: &Harness| h.app.session.project().shots[0].controls[0].clone();
    assert_eq!((control(&h).held.len(), h.app.poses_panel.selected, &h.app.error), (9, Some(control(&h).id), &None), "of the peg in hand, and selected");
    press(&mut h, "Edit Poses");
    assert!(control(&h).editing.is_some() && !h.app.animate(), "nothing is keyed while poses are edited");
    for (stop, x) in [(1, -50.0), (2, 10.0), (3, 90.0)] {
        h.app.run("peg.setTransform", h.app.animated("peg.setTransform", json!({ "peg": head, "frame": 0, "position": [x, 0.0] })));
        h.frame(vec![]);
        press(&mut h, &format!("○ {stop}"));
        press(&mut h, "Store");
        assert_eq!((&h.app.error, h.app.poses_panel.place), (&None, [f64::from(stop - 1), 0.0]));
    }
    let shot = &h.app.session.project().shots[0];
    assert!(shot.peg(iskra_model::PegId(head)).unwrap().animation.position.is_empty(), "the peg was not keyed");
    assert_eq!(control(&h).poses.len(), 3);
    press(&mut h, "● 1");
    press(&mut h, "Recall");
    press(&mut h, "Done");
    assert!(control(&h).editing.is_none() && h.app.animate());
    assert_eq!(h.app.session.project().shots[0].peg(iskra_model::PegId(head)).unwrap().transform.position[0], 0.0, "the rig back as it was");
    // Scrolled down to it, below what the panel shows at first, and again once it is open.
    for open in [true, false] {
        h.frame(vec![Event::PointerMoved(Pos2::new(800.0, 250.0))]);
        let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -200.0));
        h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
        for _ in 0..40 {
            h.frame(vec![]);
        }
        if open {
            press(&mut h, "Setup");
        }
    }
    press(&mut h, "Trim");
    assert_eq!(control(&h).held.len(), 1, "x alone changes from pose to pose");
}

/// HUHU's Control-Turn (2026-12-09): made with BODY-P in hand, it held BODY-P alone, and
/// the head posed under it was never stored.
#[test]
fn a_pose_control_of_a_peg_stores_what_is_changed_under_it_and_holds_the_rig() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let new = |h: &mut Harness, name: &str, parent: Option<u64>| {
        h.app.session.execute("peg.new", json!({ "name": name, "parent": parent })).unwrap()["id"].as_u64().unwrap()
    };
    let body = new(&mut h, "BODY-P", None);
    let head = new(&mut h, "HEAD-P", Some(body));
    let pupil = new(&mut h, "PUPIL-P", Some(head));
    h.app.peg = Some(iskra_model::PegId(body));
    h.app.show_panel(Panel::Poses);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let press = |h: &mut Harness, label: &str| {
        let at = h.app.poses_panel.buttons.iter().find(|(text, _)| text == label).map(|(_, rect)| rect.center());
        click(h, at.unwrap_or_else(|| panic!("no {label}: {:?}", h.app.poses_panel.buttons.iter().map(|(t, _)| t).collect::<Vec<_>>())));
    };
    press(&mut h, "Slider");
    let control = |h: &Harness| h.app.session.project().shots[0].controls[0].clone();
    assert_eq!(control(&h).held.len(), 9, "BODY-P's nine values");
    press(&mut h, "Edit Poses");
    h.app.run("peg.setTransform", json!({ "peg": head, "frame": 0, "rotation": 30.0 }));
    h.frame(vec![]);
    press(&mut h, "○ 3");
    press(&mut h, "Store");
    let turn = iskra_model::Target::Peg(iskra_model::PegId(head), iskra_model::PegValue::Rotation);
    let index = control(&h).held_index(turn).expect("the head's turn taken in, though BODY-P was what was picked");
    assert_eq!(control(&h).poses[0].values[index], iskra_model::Setting::Number(30.0));
    press(&mut h, "Done");
    // Hold Rig: every value of BODY-P and what is under it.
    // Scrolled down to it, below what the panel shows at first, and again once it is open.
    for open in [true, false] {
        h.frame(vec![Event::PointerMoved(Pos2::new(800.0, 250.0))]);
        let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -200.0));
        h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
        for _ in 0..40 {
            h.frame(vec![]);
        }
        if open {
            press(&mut h, "Setup");
        }
    }
    press(&mut h, "Hold Rig");
    let pupil_x = iskra_model::Target::Peg(iskra_model::PegId(pupil), iskra_model::PegValue::X);
    assert_eq!((control(&h).held.len(), control(&h).held_index(pupil_x).is_some(), &h.app.error), (27, true, &None));
}

#[test]
fn a_pose_control_is_a_row_of_the_timeline_and_a_switchs_keys_are_dragged_and_deleted() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let control = h.app.session.execute("control.new", json!({ "name": "SHADOW", "shape": "switch" })).unwrap()["id"].as_u64().unwrap();
    let id = iskra_model::PoseControlId(control);
    h.frame(vec![]);
    assert!(h.app.timeline.value_names.iter().any(|(of, _)| *of == timeline::Keyed::Control(id)), "its row, keyed or not");
    h.app.run("control.set", json!({ "control": control, "at": [1, 0], "frame": 0, "animate": true }));
    h.app.run("control.set", json!({ "control": control, "at": [0, 0], "frame": 10, "animate": true }));
    h.frame(vec![]);
    let marks = |h: &Harness| {
        h.app.timeline.value_key_marks.iter().filter(|(of, ..)| *of == timeline::Keyed::Control(id)).map(|(_, frame, mark)| (*frame, *mark)).collect::<Vec<_>>()
    };
    assert_eq!(marks(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [0, 10]);
    let key = marks(&h)[1].1;
    h.drag_between(key.center(), key.center() + egui::vec2(4.0 * timeline::CELL_WIDTH, 0.0));
    let frames = |h: &Harness| h.app.session.project().shots[0].control(id).unwrap().track.keys().iter().map(|key| key.frame).collect::<Vec<_>>();
    assert_eq!(frames(&h), [0, 14]);
    // A click on a key picks the control, which the Poses panel then shows.
    let key = marks(&h)[1].1;
    click(&mut h, key.center());
    assert_eq!(h.app.poses_panel.selected, Some(id));
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Control(id), 14)];
    run(&mut h, "edit.delete");
    assert_eq!(frames(&h), [0]);
}

#[test]
fn a_drawings_control_is_made_of_the_group_shown_and_narrows_the_substitution_to_it() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let layer = h.app.layer.expect("a layer in hand");
    let run = |h: &mut Harness, id: &str, params: Value| h.app.session.execute(id, params).unwrap();
    let drawings: Vec<u64> =
        (0..3).map(|frame| run(&mut h, "drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }))["id"].as_u64().unwrap()).collect();
    run(&mut h, "drawingGroup.add", json!({ "layer": layer.0, "group": "happy", "drawings": drawings }));
    h.app.substitution.show_group(layer, "happy");
    h.app.show_panel(Panel::Poses);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let at = h.app.poses_panel.buttons.iter().find(|(text, _)| text == "Drawings").map(|(_, rect)| rect.center()).expect("its button");
    click(&mut h, at);
    let control = h.app.session.project().shots[0].controls[0].clone();
    assert_eq!((control.drawings.as_ref().map(|of| of.group.as_str()), h.app.poses_panel.selected, &h.app.error), (Some("happy"), Some(control.id), &None));
    // Shown in All, then the control dragged: the panel shows the group again.
    h.app.substitution.show_all(layer);
    h.frame(vec![]);
    let handle = h.app.viewport.controls_drawn.iter().find(|(id, _)| *id == control.id).map(|(_, at)| *at).expect("drawn");
    h.drag_between(handle, handle + egui::vec2(500.0, 0.0));
    let shot = &h.app.session.project().shots[0];
    let group = h.app.substitution.group_shown(shot.layer(layer).unwrap()).map(|group| group.name.clone());
    assert_eq!(group.as_deref(), Some("happy"));
    assert_eq!(shot.exposed(shot.layer(layer).unwrap(), 0).map(|d| d.0), Some(drawings[2]), "the last stop, the group's last drawing");
}

#[test]
fn a_pose_control_is_renamed_in_the_panel_and_moved_by_its_name_only_fixed_to_a_corner() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let control = h.app.session.execute("control.new", json!({ "shape": { "slider": { "stops": 3, "across": true } } })).unwrap()["id"].as_u64().unwrap();
    let id = iskra_model::PoseControlId(control);
    h.app.poses_panel.selected = Some(id);
    h.app.show_panel(Panel::Poses);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    // Typed over several frames, the name is the control's once Enter lets the field go.
    let field = h.app.poses_panel.buttons.iter().find(|(text, _)| text == "name:Control").map(|(_, rect)| rect.center()).expect("its name field");
    click(&mut h, field);
    press(&mut h, Modifiers::COMMAND, Key::A);
    for letter in ["H", "E", "A", "D"] {
        h.frame(vec![Event::Text(letter.to_string())]);
    }
    press(&mut h, Modifiers::NONE, Key::Enter);
    let held = |h: &Harness| h.app.session.project().shots[0].control(id).unwrap().clone();
    assert_eq!((held(&h).name.as_str(), &h.app.error), ("HEAD", &None));
    // In the scene its name is no handle: a peg wired into it moves it.
    h.frame(vec![]);
    assert!(!h.app.viewport.control_labels.iter().any(|(of, ..)| *of == id));
    // Fixed to a corner, its name dragged moves it from there, by as much as the pen went.
    h.app.session.execute("control.place", json!({ "control": control, "corner": "topLeft", "at": [100.0, 100.0] })).unwrap();
    h.frame(vec![]);
    let label = h.app.viewport.control_labels.iter().find(|(of, ..)| *of == id).map(|(_, _, rect)| rect.center()).expect("its name drawn");
    h.drag_between(label, label + egui::vec2(100.0, 50.0));
    let at = held(&h).places[0].at;
    assert!((at[0] - 200.0).abs() < 1.0 && (at[1] - 150.0).abs() < 1.0, "{at:?}");
    assert_eq!((held(&h).point, h.app.session.history().undo_label()), ([0.0, 0.0], Some("Place Pose Control")), "its point stayed");
}

#[test]
fn the_controls_panel_shows_the_controls_alone_and_a_drag_there_poses_the_rig() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let run = |h: &mut Harness, id: &str, params: Value| h.app.session.execute(id, params).unwrap();
    let head = run(&mut h, "peg.new", json!({ "name": "Head-P" }))["id"].as_u64().unwrap();
    let other = run(&mut h, "peg.new", json!({ "name": "Other-P" }))["id"].as_u64().unwrap();
    let shape = json!({ "slider": { "stops": 2, "across": true } });
    let control = run(&mut h, "control.new", json!({ "name": "HEAD", "shape": shape, "values": [{ "peg": [head, "x"] }] }))["id"].as_u64().unwrap();
    run(&mut h, "control.new", json!({ "name": "OTHER", "shape": "pad", "values": [{ "peg": [other, "x"] }] }));
    run(&mut h, "control.editPoses", json!({ "control": control, "frame": 0 }));
    run(&mut h, "control.store", json!({ "control": control, "at": [0, 0] }));
    run(&mut h, "peg.setTransform", json!({ "peg": head, "position": [80.0, 0.0] }));
    run(&mut h, "control.store", json!({ "control": control, "at": [1, 0] }));
    run(&mut h, "control.done", json!({ "control": control }));
    h.app.show_panel(Panel::Controls);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.controls_view.cells.len(), 2, "every control of the shot");
    let id = iskra_model::PoseControlId(control);
    let cell = h.app.controls_view.cells.iter().find(|(of, ..)| *of == id).map(|(_, rect, handle)| (*rect, *handle)).unwrap();
    h.drag_between(cell.1, Pos2::new(cell.0.right() - 2.0, cell.1.y));
    let shot = &h.app.session.project().shots[0];
    assert_eq!((shot.pose(shot.peg(iskra_model::PegId(head)).unwrap(), 0).position[0], &h.app.error), (80.0, &None));
    // The rig in hand only: the head's.
    h.app.peg = Some(iskra_model::PegId(head));
    h.app.controls_view.rig_only = true;
    h.frame(vec![]);
    assert_eq!(h.app.controls_view.cells.iter().map(|(of, ..)| *of).collect::<Vec<_>>(), [id]);
}
