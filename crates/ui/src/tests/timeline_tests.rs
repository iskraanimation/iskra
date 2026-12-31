//! The Animation timeline: rows, frames, keyframes, markers, its bar.

use super::*;

#[test]
fn the_ruler_marks_the_shots_keyframes_when_settings_say_so() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 2 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 9, "rotation": 30 }));
    h.frame(vec![]);
    assert!(h.app.timeline.ruler_key_marks.is_empty(), "off to begin with");
    h.app.prefs.ruler_keys = true;
    h.frame(vec![]);
    assert_eq!(h.app.timeline.ruler_key_marks, [2, 9]);
    // Folded away, the peg's keys are still on the ruler.
    h.app.run("peg.setFolded", json!({ "peg": peg.0, "folded": true }));
    h.frame(vec![]);
    assert_eq!(h.app.timeline.ruler_key_marks, [2, 9]);
}

#[test]
fn the_timeline_bars_frame_and_length_keep_their_width_as_they_grow() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.frame(vec![]);
    let field = |h: &Harness| h.app.timeline.length_field.expect("the length field is drawn");
    let before = field(&h);
    // A long shot, its playhead far on: five figures each, and the bar stands still.
    h.app.run("shot.setDuration", json!({ "frames": 12000 }));
    h.app.tools.frame = 10500;
    h.frame(vec![]);
    h.frame(vec![]);
    let after = field(&h);
    assert!((after.left() - before.left()).abs() < 0.5 && (after.width() - before.width()).abs() < 0.5, "{before:?} → {after:?}");
}

#[test]
fn the_play_shortcut_plays_the_shot_at_its_frame_rate_and_stops_at_the_end() {
    let key = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    let mut h = Harness::new();
    h.app.prefs.keymap = "Animate".to_string();
    h.frame(vec![]);
    h.frame(vec![key(true)]);
    h.frame(vec![key(false)]);
    assert!(h.app.playing.is_some());
    // A little over half a second of 60 Hz screen frames, at 24 fps.
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.tools.frame, 12);
    // Properties and the bars stay on the frame it started from while it plays; the
    // bars' frame and length say where the playhead is.
    assert_eq!(h.app.panel_frame(), 0);
    for _ in 0..100 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.tools.frame, h.app.playing), (47, None), "it stops on the last frame");
    // Stopped, they show the frame it stopped on.
    h.frame(vec![]);
    assert_eq!(h.app.panel_frame(), 47);
    // A press that moves the playhead holds them too, until it is let go.
    let rows = h.app.timeline.rows_seen.expect("the rows are drawn");
    let (from, to) = (Pos2::new(rows.right() - 200.0, rows.top() - 9.0), Pos2::new(rows.right() - 120.0, rows.top() - 9.0));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    let pressed = h.app.tools.frame;
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    assert!(h.app.tools.frame != pressed && h.app.panel_frame() != h.app.tools.frame, "{} {}", h.app.tools.frame, h.app.panel_frame());
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    assert_eq!(h.app.panel_frame(), h.app.tools.frame);

    // With Loop on it carries on from the first frame.
    h.app.switches.looping = true;
    h.app.tools.frame = 40;
    h.frame(vec![key(true)]);
    h.frame(vec![key(false)]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.tools.frame, 4);
    assert!(h.app.playing.is_some());
}

#[test]
fn the_shot_length_in_the_timeline_bar_is_dragged_over_as_one_undo_step() {
    let mut h = Harness::new();
    // The bar is wider than the harness's window: the parts before the length are hidden,
    // so that it is in sight.
    h.app.prefs.panel_bars.entry(Panel::Timeline).or_default().hidden.extend(["animate", "volume"].map(str::to_string));
    h.frame(vec![]);
    let length = |h: &Harness| h.app.session.project().shots[0].duration;
    let before = length(&h);
    let field = h.app.timeline.length_field.expect("the bar shows the length");
    h.drag_between(field.center(), field.center() + egui::vec2(60.0, 0.0));
    let after = length(&h);
    assert!(after > before + 5, "dragged right, the shot is longer: {before} became {after}");
    assert_eq!(h.app.session.history().undo_label().map(str::to_string), Some("Set Shot Duration".to_string()));
    run(&mut h, "edit.undo");
    assert_eq!(length(&h), before, "the whole drag is undone at once");
}

#[test]
fn the_handle_at_the_end_of_the_shot_is_dragged_to_make_it_longer_or_shorter() {
    let mut h = Harness::new();
    let length = |h: &Harness| h.app.session.project().shots[0].duration;
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.frame(vec![]);
    let grip = h.app.timeline.end_grip.expect("the ruler shows the end of the shot");
    // Two frames out, then let go: one step.
    let wide = timeline::CELL_WIDTH;
    h.drag_between(grip.center(), grip.center() + egui::vec2(2.0 * wide, 0.0));
    assert_eq!(length(&h), 14);
    let grip = h.app.timeline.end_grip.unwrap();
    h.drag_between(grip.center(), grip.center() - egui::vec2(5.0 * wide, 0.0));
    assert_eq!(length(&h), 9, "dragged in, it is shorter");
    run(&mut h, "edit.undo");
    assert_eq!(length(&h), 14, "each drag is one undo step");
    // Never shorter than a frame.
    let grip = h.app.timeline.end_grip.unwrap();
    h.drag_between(grip.center(), grip.center() - egui::vec2(20.0 * wide, 0.0));
    assert_eq!(length(&h), 1);
}

#[test]
fn hold_to_here_holds_each_picked_layers_drawing_on_as_one_step() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 6 }));
    // A drawing for a frame on each of two layers, and a third layer that is not picked.
    let mut layers = Vec::new();
    for at in 0..3 {
        if at > 0 {
            run(&mut h, "layer.new");
        }
        let layer = h.app.layer.unwrap();
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
        h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 1, "ripple": false }));
        layers.push(layer);
    }
    let held = |h: &Harness, layer: LayerId| (0..6).filter(|f| h.app.session.project().layer(layer).unwrap().drawing_at(*f).is_some()).count();
    h.app.picked = [layers[0].0, layers[1].0].into_iter().collect();
    h.app.layer = Some(layers[1]);
    h.app.tools.frame = 3;
    run(&mut h, "exposure.extend");
    assert_eq!(layers.iter().map(|l| held(&h, *l)).collect::<Vec<_>>(), vec![4, 4, 1], "the picked layers hold on to the playhead");
    run(&mut h, "edit.undo");
    assert_eq!(layers.iter().map(|l| held(&h, *l)).collect::<Vec<_>>(), vec![1, 1, 1], "as one step");
    // The layer in hand alone, when it is not one of those picked.
    h.app.layer = Some(layers[2]);
    run(&mut h, "exposure.extend");
    assert_eq!(layers.iter().map(|l| held(&h, *l)).collect::<Vec<_>>(), vec![1, 1, 4]);
    // Drawings' Extend in the bar asks for the same, and is greyed with nothing to hold.
    run(&mut h, "edit.undo");
    h.app.layer = Some(layers[1]);
    h.frame(vec![]);
    assert!(h.app.timeline.extendable);
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::Command("exposure.extend"))]);
    assert_eq!(layers.iter().map(|l| held(&h, *l)).collect::<Vec<_>>(), vec![4, 4, 1]);
    h.frame(vec![]);
    assert!(!h.app.timeline.extendable, "the playhead's cells show the drawings now");
}

#[test]
fn extend_holds_on_all_the_layers_of_the_group_or_the_peg_in_hand() {
    let mut h = Harness::new();
    let mut layers = vec![h.app.layer.unwrap()];
    for _ in 0..2 {
        run(&mut h, "layer.new");
        layers.push(h.app.layer.unwrap());
    }
    for layer in &layers {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
        h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 1, "ripple": false }));
    }
    let held = |h: &Harness, layer: LayerId| (0..6).filter(|f| h.app.session.project().layer(layer).unwrap().drawing_at(*f).is_some()).count();
    let all = |h: &Harness| layers.iter().map(|l| held(h, *l)).collect::<Vec<_>>();
    // The first two under a peg, and the last two in a group.
    h.app.layer = Some(layers[0]);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("layer.setParent", json!({ "layer": layers[1].0, "parent": peg.0 }));
    let made = h.app.run_for("group.new", json!({ "nodes": [layers[1].0, layers[2].0] })).expect("a group");
    let group = iskra_model::GroupId(made["id"].as_u64().expect("its id"));
    h.app.tools.frame = 3;

    // The peg in hand: both layers under it.
    h.frame(vec![]);
    assert!(h.app.timeline.extendable);
    run(&mut h, "exposure.extend");
    assert_eq!(all(&h), vec![4, 4, 1], "{:?}", h.app.error);
    run(&mut h, "edit.undo");

    // The group's name clicked: it is in hand, and Extend holds on both its layers.
    h.frame(vec![]);
    let name = h.app.timeline.group_names.iter().find(|(of, _)| *of == group).expect("the group's row").1;
    click(&mut h, name.right_center() + egui::vec2(30.0, 0.0));
    assert_eq!(h.app.timeline.group_in_hand, Some(group));
    run(&mut h, "exposure.extend");
    assert_eq!(all(&h), vec![1, 4, 4], "{:?}", h.app.error);
    run(&mut h, "edit.undo");
    // Another layer in hand, from anywhere, lets the group go.
    h.app.layer = Some(layers[0]);
    h.app.peg = None;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.timeline.group_in_hand, None);
    run(&mut h, "exposure.extend");
    assert_eq!(all(&h), vec![4, 1, 1]);
}

#[test]
fn keys_and_holds_past_the_end_of_the_shot_are_shown_darkened() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    run(&mut h, "peg.new");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "position": [10.0, 0.0], "animate": true }));
    h.frame(vec![]);
    assert_eq!(h.app.timeline.past_end, None, "all of it is in the shot");
    // Shortened, the key at frame 20 is past the end: shown, and the frames up to it dimmed.
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.frame(vec![]);
    let past = h.app.timeline.past_end.expect("what is past the end is darkened");
    let key = h.app.timeline.key_marks.iter().find(|(of, frame, _)| *of == peg && *frame == 20).expect("the key past the end is shown").2;
    assert!(past.contains(key.center()) && (past.right() - key.right()).abs() < 1.0, "{past:?} ends with {key:?}");
    // Dragged back in, nothing is past the end.
    h.drag_between(key.center(), key.center() - egui::vec2(15.0 * timeline::CELL_WIDTH, 0.0));
    assert!(h.app.timeline.key_marks.iter().any(|(of, frame, _)| *of == peg && *frame < 12));
    assert_eq!(h.app.timeline.past_end, None);
}

#[test]
fn the_cameras_lens_keys_have_a_row_on_the_animation_timeline() {
    use timeline::Keyed;
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    let shot = h.app.shot.unwrap();
    h.frame(vec![]);
    let lens = |h: &Harness| {
        h.app.timeline.value_key_marks.iter().filter(|(of, ..)| *of == Keyed::Lens(shot)).map(|(_, frame, mark)| (*frame, *mark)).collect::<Vec<_>>()
    };
    assert!(lens(&h).is_empty() && !h.app.timeline.value_names.iter().any(|(of, _)| *of == Keyed::Lens(shot)), "no keys, no row");
    // The lens keyed on 0 and 10, and the camera's peg on 10.
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 0 }));
    h.app.run("camera.setLens", json!({ "shot": shot.0, "frame": 10, "zoom": 2.0 }));
    let pan = h.app.session.project().shot(shot).unwrap().camera.parent.expect("the camera has its peg");
    h.app.run("peg.setTransform", json!({ "peg": pan.0, "frame": 10, "position": [40.0, 0.0], "animate": true }));
    h.frame(vec![]);
    assert!(h.app.timeline.value_names.iter().any(|(of, _)| *of == Keyed::Lens(shot)), "the row is named");
    assert_eq!(lens(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [0, 10]);
    // Its key dragged moves the lens's alone; the peg's stays.
    let key = lens(&h)[1].1;
    h.drag_between(key.center(), key.center() + egui::vec2(4.0 * timeline::CELL_WIDTH, 0.0));
    let camera = h.app.session.project().shot(shot).unwrap().clone();
    assert_eq!(camera.camera.animation.frames().into_iter().collect::<Vec<_>>(), [0, 14]);
    assert_eq!(camera.peg(pan).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>(), [10]);
    // Picked and deleted, it goes, the lens's alone.
    h.app.timeline.picked_keys = vec![(Keyed::Lens(shot), 14)];
    run(&mut h, "edit.delete");
    let camera = h.app.session.project().shot(shot).unwrap().clone();
    assert_eq!(camera.camera.animation.frames().into_iter().collect::<Vec<_>>(), [0]);
    assert_eq!(camera.peg(pan).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>(), [10]);
}

#[test]
fn a_new_drawing_holds_as_long_as_the_users_setting_says() {
    use crate::prefs::NewDrawingHold;
    let mut h = Harness::new();
    assert_eq!(h.app.prefs.new_drawing_hold, NewDrawingHold::ToNext);
    h.app.run("shot.setDuration", json!({ "frames": 6 }));
    h.drag();
    assert_eq!(cells(&h, 7), "1 1 1 1 1 1 -", "a stroke on an empty shot shows for all of it");

    h.app.prefs.new_drawing_hold = NewDrawingHold::Frames(2);
    h.app.run("exposure.set", json!({ "layer": h.app.layer.unwrap().0, "frame": 1, "length": 5, "drawing": null }));
    h.app.tools.frame = 2;
    h.drag();
    assert_eq!(cells(&h, 7), "1 - 2 2 - - -", "on twos");
    h.app.run("drawing.newDrawing", json!({ "layer": h.app.layer.unwrap().0, "frame": 5 }));
    assert_eq!((cells(&h, 7), &h.app.error), ("1 - 2 2 - 3 3".to_string(), &None), "the menu's New Drawing follows it too");
}

#[test]
fn a_layers_row_is_in_the_colour_given_its_node_and_only_then() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    h.frame(vec![]);
    // No colour given: no band, and the blocks as ever.
    let plain = h.app.timeline.block_fills.iter().find(|(of, _)| *of == layer).map(|(_, fill)| *fill).expect("a block");
    assert!(h.app.timeline.row_colours.is_empty());
    let red = Color32::from_rgb(219, 68, 55);
    h.app.run("node.setColour", json!({ "node": layer.0, "colour": [219, 68, 55] }));
    h.frame(vec![]);
    assert_eq!(h.app.timeline.row_colours, [(layer.0, red)]);
    let tinted = h.app.timeline.block_fills.iter().find(|(of, _)| *of == layer).map(|(_, fill)| *fill).unwrap();
    assert!(tinted != plain && tinted.r() > tinted.g() && tinted.r() > tinted.b(), "{tinted:?}");
    // Back to no colour, as it was.
    h.app.run("node.setColour", json!({ "node": layer.0, "colour": null }));
    h.frame(vec![]);
    assert!(h.app.timeline.row_colours.is_empty());
    assert_eq!(h.app.timeline.block_fills.iter().find(|(of, _)| *of == layer).map(|(_, fill)| *fill), Some(plain));
}

#[test]
fn harmonys_keys_go_along_the_rows_hide_lock_fold_and_reset_them() {
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // A second layer under the same peg, and a third on its own.
    h.app.run("layer.new", json!({ "name": "Second" }));
    let second = h.app.session.project().shots[0].layers.iter().find(|layer| layer.name == "Second").unwrap().id;
    h.app.run("layer.setParent", json!({ "layer": second.0, "parent": peg.0 }));
    h.app.run("layer.new", json!({ "name": "Third" }));
    h.frame(vec![]);
    let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let none = Modifiers::NONE;
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let in_hand = |h: &Harness| h.app.peg.map(Node::Peg).or(h.app.layer.map(Node::Layer));
    let rows = h.app.timeline.node_rows(&shot(&h));

    // J and H go down and up the rows; B to the peg, Shift+B to what it carries first;
    // / and ? along what the peg carries.
    (h.app.layer, h.app.peg) = (None, Some(peg));
    let at = rows.iter().position(|row| *row == Node::Peg(peg)).unwrap();
    h.frame(vec![key(Key::J, none)]);
    assert_eq!(in_hand(&h), Some(rows[at + 1]), "{rows:?}");
    h.frame(vec![key(Key::H, none)]);
    assert_eq!(in_hand(&h), Some(Node::Peg(peg)));
    h.frame(vec![key(Key::B, Modifiers::SHIFT)]);
    let child = in_hand(&h).unwrap();
    assert!(matches!(child, Node::Layer(layer) if layer == first || layer == second), "{child:?}");
    h.frame(vec![key(Key::Questionmark, none)]);
    let sibling = in_hand(&h).unwrap();
    assert!(sibling != child && matches!(sibling, Node::Layer(layer) if layer == first || layer == second), "{sibling:?}");
    h.frame(vec![key(Key::Slash, none)]);
    assert_eq!(in_hand(&h), Some(child));
    h.frame(vec![key(Key::B, none)]);
    assert_eq!(in_hand(&h), Some(Node::Peg(peg)));

    // Alt+H hides the row in hand, Alt+Shift+H shows them all again.
    h.frame(vec![key(Key::H, Modifiers::ALT)]);
    assert!(shot(&h).hidden.contains(&peg.0));
    h.frame(vec![key(Key::H, Modifiers::ALT | Modifiers::SHIFT)]);
    assert!(shot(&h).hidden.is_empty());
    // Locks: the selection, all others, all, and all unlocked again.
    h.frame(vec![key(Key::L, Modifiers::ALT | Modifiers::COMMAND)]);
    assert_eq!(shot(&h).locked.iter().copied().collect::<Vec<_>>(), [peg.0]);
    h.frame(vec![key(Key::K, Modifiers::SHIFT | Modifiers::COMMAND)]);
    assert!(shot(&h).locked.is_empty());
    h.frame(vec![key(Key::O, Modifiers::ALT | Modifiers::SHIFT | Modifiers::COMMAND)]);
    assert!(!shot(&h).locked.contains(&peg.0) && shot(&h).locked.contains(&first.0));
    h.frame(vec![key(Key::L, Modifiers::SHIFT | Modifiers::COMMAND)]);
    assert!(shot(&h).locked.contains(&peg.0));
    h.frame(vec![key(Key::L, Modifiers::ALT | Modifiers::SHIFT | Modifiers::COMMAND)]);
    assert!(shot(&h).locked.is_empty());
    // 0 folds every peg, 9 opens them, Cmd+I the one in hand.
    h.frame(vec![key(Key::Num0, none)]);
    assert!(shot(&h).folded.contains(&peg));
    h.frame(vec![key(Key::Num9, none)]);
    assert!(shot(&h).folded.is_empty());
    h.frame(vec![key(Key::I, Modifiers::COMMAND)]);
    assert!(shot(&h).folded.contains(&peg));
    h.frame(vec![key(Key::I, Modifiers::COMMAND)]);

    // R puts the peg back as it was made, the pivot kept; Shift+R its depth too.
    h.app.prefs.animate = false;
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "position": [40.0, 10.0], "rotation": 30.0, "pivot": [5.0, 5.0], "depth": 20.0 }));
    h.frame(vec![key(Key::R, none)]);
    let transform = shot(&h).peg(peg).unwrap().transform;
    assert_eq!((transform.position, transform.rotation, transform.pivot, transform.depth), ([0.0, 0.0], 0.0, [5.0, 5.0], 20.0));
    h.frame(vec![key(Key::R, Modifiers::SHIFT)]);
    assert_eq!(shot(&h).peg(peg).unwrap().transform.depth, 0.0);

    // Shift+J puts an empty cell at the playhead.
    (h.app.layer, h.app.peg) = (Some(first), None);
    h.app.run("drawing.newDrawing", json!({ "layer": first.0, "frame": 0, "hold": 3 }));
    h.app.tools.frame = 1;
    h.frame(vec![key(Key::J, Modifiers::SHIFT)]);
    let exposure = shot(&h).layer(first).unwrap().exposure.clone();
    assert!(exposure.at(0).is_some() && exposure.at(1).is_none() && exposure.at(2).is_some() && exposure.at(3).is_some());
    // Shift+, and Shift+. go to the first frame and the last.
    h.frame(vec![key(Key::Period, Modifiers::SHIFT)]);
    assert_eq!(h.app.tools.frame, shot(&h).duration - 1);
    h.frame(vec![key(Key::Comma, Modifiers::SHIFT)]);
    assert_eq!(h.app.tools.frame, 0);
    // The onion skin's counts: Cmd+2 after, Shift+3 before, and none either way.
    h.frame(vec![key(Key::Num2, Modifiers::COMMAND), key(Key::Num3, Modifiers::SHIFT)]);
    let showing = |h: &Harness| [h.app.display.after, h.app.display.before].map(|side| side.iter().filter(|step| step.opacity > 0.0).count());
    assert_eq!((showing(&h), h.app.display.onion), ([2, 3], true));
    h.frame(vec![key(Key::Backtick, Modifiers::COMMAND), key(Key::Backtick, Modifiers::SHIFT)]);
    assert_eq!(showing(&h), [0, 0]);
    // N puts the view's pan back.
    h.app.viewport.view.pan = egui::vec2(40.0, 30.0);
    h.frame(vec![key(Key::N, none)]);
    assert_eq!(h.app.viewport.view.pan, egui::Vec2::ZERO);

    // Cmd+G groups the peg with what it carries; Cmd+Enter opens the group, Cmd+Shift+Enter
    // folds it again.
    (h.app.layer, h.app.peg, h.app.picked) = (None, Some(peg), [peg.0].into());
    h.frame(vec![key(Key::G, Modifiers::COMMAND)]);
    let group = shot(&h).group_of(peg.0).map(|group| group.id).expect("grouped");
    let nodes = shot(&h).group(group).unwrap().members.clone();
    assert!(nodes.contains(&peg.0) && nodes.contains(&first.0) && nodes.contains(&second.0), "{nodes:?}");
    h.app.run("group.set", json!({ "group": group.0, "folded": true }));
    h.app.picked = [group.0].into();
    h.frame(vec![key(Key::Enter, Modifiers::COMMAND)]);
    assert!(!shot(&h).group(group).unwrap().folded);
    h.frame(vec![key(Key::Enter, Modifiers::COMMAND | Modifiers::SHIFT)]);
    assert!(shot(&h).group(group).unwrap().folded);
    assert_eq!(h.app.error, None);
}

#[test]
fn the_playhead_goes_to_the_next_and_the_previous_drawing_of_the_layer() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    // Drawings on frames 0, 3 (held 2) and 8, the frames between empty.
    for (frame, hold) in [(0, 3), (3, 2), (8, 1)] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame, "hold": hold }));
    }
    h.app.tools.frame = 0;
    h.frame(vec![]);
    // G and F, as in Harmony.
    let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut went = Vec::new();
    for _ in 0..3 {
        h.frame(vec![key(egui::Key::G)]);
        went.push(h.app.tools.frame);
    }
    assert_eq!(went, [3, 8, 8], "the last stays where it is");
    // Back, from the middle of a drawing's hold first to its start.
    h.app.tools.frame = 4;
    h.frame(vec![key(egui::Key::F)]);
    assert_eq!(h.app.tools.frame, 3);
    h.frame(vec![key(egui::Key::F)]);
    h.frame(vec![key(egui::Key::F)]);
    assert_eq!(h.app.tools.frame, 0);
}

#[test]
fn the_timeline_zooms_by_ctrl_and_the_wheel_and_keeps_it() {
    let mut h = Harness::new();
    h.drag();
    h.frame(vec![]);
    let width = h.app.timeline.frame_width();
    assert_eq!(width, timeline::CELL_WIDTH);
    // A frame picked by a click is marked a frame wide.
    let on = |h: &Harness| h.app.timeline.rows_seen.unwrap().left_top() + egui::vec2(160.0 + 3.5 * h.app.timeline.frame_width(), 11.0);
    let at = on(&h);
    click(&mut h, at);
    let mark = |h: &Harness| h.app.timeline.frames_mark.expect("the frame picked is marked").width();
    assert!((mark(&h) - width).abs() < 2.0, "{}", mark(&h));
    // Over the rows, a zoom in by two: the frames twice as wide, kept with the preferences.
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Event::Zoom(2.0)]);
    h.frame(vec![]);
    assert!((h.app.timeline.frame_width() - 2.0 * width).abs() < 0.01 && h.app.prefs.timeline_zoom.is_some());
    assert!((mark(&h) - 2.0 * width).abs() < 2.0, "{}", mark(&h));
    // Never past its widest.
    for _ in 0..8 {
        h.frame(vec![Event::Zoom(4.0)]);
    }
    assert_eq!(h.app.timeline.frame_width(), *timeline::CELL_RANGE.end());
}

#[test]
fn dragging_the_end_of_a_block_sets_its_hold() {
    use crate::prefs::NewDrawingHold;
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    for frame in [0, 1] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    h.frame(vec![]);
    assert_eq!(cells(&h, 6), "1 2 - - - -");
    let handle = |h: &Harness, start: u32| {
        let found = h.app.timeline.hold_handles.iter().find(|(e, s, _)| (*e, *s) == (layer, start));
        found.expect("every block has a handle").2.center()
    };

    // With Ripple on, three frames to the right: held three frames longer, and drawing 2
    // moves along.
    h.app.switches.ripple = true;
    let from = handle(&h, 0);
    h.drag_between(from, from + egui::vec2(48.0, 0.0));
    assert_eq!((cells(&h, 6), &h.app.error), ("1 1 1 1 2 -".to_string(), &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Set Hold"), "one drag is one undo step");
    assert_eq!(h.app.tools.frame, 0, "dragging a handle doesn't move the playhead");

    // Back by two; then with Alt held the later drawing stays and is covered.
    let from = handle(&h, 0);
    h.drag_between(from, from - egui::vec2(32.0, 0.0));
    assert_eq!(cells(&h, 6), "1 1 2 - - -");
    let steps = h.app.session.history().entries().len();
    let from = handle(&h, 2);
    h.drag_between(from, from + egui::vec2(3.0, 0.0));
    assert_eq!(h.app.session.history().entries().len(), steps, "a drag that ends where it began changes nothing");
    h.frame(vec![Event::ModifiersChanged(Modifiers { alt: true, ..Modifiers::NONE })]);
    let from = handle(&h, 0);
    h.drag_between(from, from + egui::vec2(16.0, 0.0));
    assert_eq!(cells(&h, 6), "1 1 1 - - -", "drawing 2 was covered, not moved");
    // With Ripple off, as it starts, the later drawings stay without Alt.
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.app.switches.ripple = false;
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 4 }));
    h.frame(vec![]);
    assert_eq!(cells(&h, 6), "1 1 1 - 3 -");
    let from = handle(&h, 0);
    h.drag_between(from, from + egui::vec2(32.0, 0.0));
    assert_eq!(cells(&h, 6), "1 1 1 1 1 -", "drawing 3 was covered, not moved");
}

#[test]
fn dragging_the_start_of_a_block_starts_it_elsewhere() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(3);
    let layer = h.app.layer.unwrap();
    for frame in [0, 3] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame, "hold": 3 }));
    }
    h.frame(vec![]);
    assert_eq!(cells(&h, 8), "1 1 1 2 2 2 - -");
    let drag = |h: &mut Harness, start: u32, by: f32| {
        let found = h.app.timeline.start_handles.iter().find(|(e, s, _)| (*e, *s) == (layer, start));
        let from = found.expect("every block has a handle on its start").2.center();
        h.drag_between(from, from + egui::vec2(by * 16.0, 0.0));
    };
    // Two frames on, with Ripple off: its end stays, and empty cells are left.
    h.app.switches.ripple = false;
    drag(&mut h, 3, 2.0);
    assert_eq!((cells(&h, 8), &h.app.error), ("1 1 1 - - 2 - -".to_string(), &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Set Hold Start"), "one drag is one undo step");
    // Back over what is before it, and past its own end: it keeps a frame.
    drag(&mut h, 5, -4.0);
    assert_eq!(cells(&h, 8), "1 2 2 2 2 2 - -");
    drag(&mut h, 1, 9.0);
    assert_eq!(cells(&h, 8), "1 - - - - 2 - -");
    // With Ripple on, the drawing before it is held up to it.
    drag(&mut h, 5, -4.0);
    h.app.switches.ripple = true;
    drag(&mut h, 1, 2.0);
    assert_eq!(cells(&h, 8), "1 1 1 2 2 2 - -");
    let steps = h.app.session.history().entries().len();
    drag(&mut h, 3, 0.2);
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps, &None), "let go where it began, nothing changes");
}

#[test]
fn the_viewer_has_a_red_outline_while_animate_is_on() {
    let mut h = Harness::new();
    h.app.prefs.animate = false;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.animating_outline, None);
    h.app.prefs.animate = true;
    h.frame(vec![]);
    let outline = h.app.viewport.animating_outline.expect("an outline while Animate is on");
    assert!(h.app.viewport.shown_in.is_some_and(|view| view.contains_rect(outline) && view == outline));
    // On the Storyboard page too, by its own switch; not in the Export page's player.
    h.app.prefs.animate = true;
    for (page, outlined) in [("page.storyboard", true), ("page.export", false)] {
        run(&mut h, page);
        h.frame(vec![]);
        assert_eq!(h.app.viewport.animating_outline.is_some(), outlined, "{page}");
    }
}

#[test]
fn the_keyframes_that_are_picked_are_eased_together() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    for frame in [0, 10, 20] {
        h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": frame }));
    }
    let eased = |h: &Harness| {
        let animation = &h.app.session.project().shots[0].peg(peg).unwrap().animation;
        [0, 10, 20].map(|frame| animation.interp(frame).unwrap())
    };
    let (linear, ease) = (Interp::Linear, Interp::Ease);
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    // The playhead is on no key, and two are picked: the menu's ease is theirs, in one step.
    h.app.tools.frame = 5;
    assert!(!enabled(&h, "key.slowInOut"));
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 10), (timeline::Keyed::Peg(peg, None), 20)];
    assert!(enabled(&h, "key.slowInOut"));
    run(&mut h, "key.slowInOut");
    assert_eq!(
        (eased(&h), h.app.session.history().undo_label(), &h.app.error),
        ([(linear, linear), (ease, ease), (ease, ease)], Some("Set Keyframe Ease"), &None)
    );
    assert_eq!(h.app.timeline.picked_keys.len(), 2, "they stay picked");
    h.app.session.undo();
    assert_eq!(eased(&h), [(linear, linear); 3], "one step");
    // One key's own menu eases all that are picked with it, and a key that is not among
    // them alone.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("peg.setEase", json!({ "peg": peg.0, "frame": 20, "out": "hold" }))]);
    assert_eq!(eased(&h), [(linear, linear), (linear, Interp::Hold), (linear, Interp::Hold)]);
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("peg.setEase", json!({ "peg": peg.0, "frame": 0, "into": "ease" }))]);
    assert_eq!(eased(&h)[0], (ease, linear));
    assert_eq!(eased(&h)[1], (linear, Interp::Hold));
}

#[test]
fn a_deformers_offset_key_is_deleted_alone_and_with_the_key_of_its_whole_pose() {
    use iskra_model::PoseValue;
    use timeline::Keyed;
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }, { "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    let id = iskra_model::DeformerId(made);
    h.app.run("deformer.setIk", json!({ "deformer": made, "on": true }));
    for frame in [0, 11] {
        h.app.run("deformer.setKey", json!({ "deformer": made, "frame": frame }));
    }
    let keys = |h: &Harness, value| h.app.session.project().shots[0].deformer(id).unwrap().key_frames_of(value).into_iter().collect::<Vec<_>>();
    let of = |layer: LayerId, value| (Keyed::Bones(id, layer, value), 11);
    h.app.timeline.picked_keys = vec![of(layer, Some(PoseValue::Offset))];
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((keys(&h, Some(PoseValue::Offset)), keys(&h, Some(PoseValue::Goal)), &h.app.error), (vec![0], vec![0, 11], &None));
    h.app.session.undo();
    // Under two layers it bends, its rows are of the same keys.
    let other = LayerId(layer.0 + 1000);
    for picked in [
        vec![of(layer, None), of(layer, Some(PoseValue::Offset)), of(layer, Some(PoseValue::Goal))],
        vec![of(layer, Some(PoseValue::Offset)), of(other, None)],
        vec![of(layer, None), of(other, None)],
    ] {
        h.app.timeline.picked_keys = picked;
        h.frame(vec![]);
        press(&mut h, Modifiers::NONE, Key::Delete);
        assert_eq!((keys(&h, None), &h.app.error), (vec![0], &None));
        h.app.session.undo();
    }
}

#[test]
fn delete_takes_all_that_is_picked_as_one_step() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    // Keyframes picked on the Animation timeline go with the key.
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    for frame in [0, 10, 20] {
        h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": frame }));
    }
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 10), (timeline::Keyed::Peg(peg, None), 20)];
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((keys(&h), &h.app.error, h.app.timeline.picked_keys.len()), (vec![0], &None, 0));
    h.app.session.undo();
    assert_eq!(keys(&h), [0, 10, 20], "one step");
    // One key's menu removes all that are picked with it, and a key that is not among them alone.
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 0), (timeline::Keyed::Peg(peg, None), 10)];
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("peg.removeKey", json!({ "peg": peg.0, "frame": 10 }))]);
    assert_eq!(keys(&h), [20]);
    h.app.session.undo();
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 0), (timeline::Keyed::Peg(peg, None), 10)];
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("peg.removeKey", json!({ "peg": peg.0, "frame": 20 }))]);
    assert_eq!(keys(&h), [0, 10]);
    // The key of all the peg's values picked with that of one of them, which is in it: from
    // the keyboard and from the menu of either.
    let (whole, one) = (timeline::Keyed::Peg(peg, None), timeline::Keyed::Peg(peg, Some(iskra_model::Channel::Position)));
    let picked = vec![(one, 10), (whole, 10)];
    h.app.timeline.picked_keys = picked.clone();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((keys(&h), &h.app.error), (vec![0], &None));
    for of in [whole, one] {
        h.app.session.undo();
        h.app.timeline.picked_keys = picked.clone();
        h.app.timeline_actions(&ctx, vec![timeline::Action::Run("peg.removeKey", of.params(json!({ "frame": 10 })))]);
        assert_eq!((keys(&h), &h.app.error), (vec![0], &None));
    }

    // A row's Delete takes the rows that are picked with it: here two layers and the peg.
    let first = h.app.session.project().shots[0].layers[0].id;
    run(&mut h, "layer.new");
    run(&mut h, "layer.new");
    let layers = |h: &Harness| h.app.session.project().shots[0].layers.iter().map(|layer| layer.id).collect::<Vec<_>>();
    let all = layers(&h);
    let [second, third] = all.iter().copied().filter(|layer| *layer != first).collect::<Vec<_>>()[..] else { panic!("three layers: {all:?}") };
    h.app.picked = [first.0, second.0, peg.0].into();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Run("layer.delete", json!({ "layer": second.0 }))]);
    h.frame(vec![]);
    assert_eq!((layers(&h), h.app.session.project().shots[0].pegs.len(), &h.app.error), (vec![third], 0, &None));
    h.app.session.undo();
    assert_eq!((layers(&h), h.app.session.project().shots[0].pegs.len()), (all, 1), "one step");

    // On the Storyboard page the shots that are picked go with the key.
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    let third = second_shot(&mut h);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72, Shot_03 72-96");
    h.app.storyboard_view.picked_shots = vec![second, third];
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    h.frame(vec![]);
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_01 0-48", &None));
    h.app.session.undo();
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72, Shot_03 72-96", "one step");
}

#[test]
fn the_line_between_keyframes_is_of_all_a_pegs_values_and_follows_a_dragged_key() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 10, "rotation": 30 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "position": [40.0, 0.0] }));
    // The rotation is held from frame 10, where it alone has a key. The peg still moves
    // on from there, to where it is on frame 20, but a held key has no line after it
    // (the user's of 2026-12-13): the line is a motion key's.
    h.app.run("peg.setEase", json!({ "peg": peg.0, "frame": 10, "out": Interp::Hold }));
    h.frame(vec![]);
    assert_eq!((&h.app.timeline.tweens[..], &h.app.error), (&[(peg.0, 0, 10)][..], &None));
    h.app.run("peg.setEase", json!({ "peg": peg.0, "frame": 10, "out": Interp::Linear }));
    h.frame(vec![]);
    assert_eq!(&h.app.timeline.tweens[..], &[(peg.0, 0, 10), (peg.0, 10, 20)][..]);
    // While the last key is dragged three frames back, the line ends where the key is shown.
    let from = h.app.timeline.key_marks.iter().find(|(_, frame, _)| *frame == 20).unwrap().2.center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=6 {
        h.frame(vec![Event::PointerMoved(from - egui::vec2(8.0 * step as f32, 0.0))]);
    }
    assert_eq!(h.app.timeline.tweens, [(peg.0, 0, 10), (peg.0, 10, 17)]);
    h.frame(vec![button(from - egui::vec2(48.0, 0.0), false)]);
    h.frame(vec![]);
    let keys = h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames();
    assert_eq!((keys.into_iter().collect::<Vec<_>>(), &h.app.timeline.tweens[..]), (vec![0, 10, 17], &[(peg.0, 0, 10), (peg.0, 10, 17)][..]));
}

#[test]
/// A tween's line dragged on the timeline of a shot that is not the project's first times
/// that shot's peg: the timeline does not say which shot, and the peg's is the one (the
/// user's, 2026-12-17: refused as "nothing goes from a keyframe on 0 straight to one on
/// 54" in any shot but the first).
fn a_tweens_line_dragged_in_another_shot_than_the_first_times_it() {
    let mut h = Harness::new();
    let other = h.app.session.execute("shot.new", json!({})).unwrap()["id"].as_u64().map(ShotId).unwrap();
    h.app.set_shot(other);
    h.frame(vec![]);
    run(&mut h, "layer.new");
    h.frame(vec![]);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    assert!(h.app.session.project().shot(other).unwrap().peg(peg).is_some() && h.app.session.project().shots[0].id != other);
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 6, "rotation": 60 }));
    h.frame(vec![]);
    let lines: Vec<egui::Rect> =
        h.app.timeline.breakdown_lines.iter().filter(|(of, from, _)| *of == timeline::Keyed::Peg(peg, None) && *from == 0).map(|(.., line)| *line).collect();
    assert_eq!(lines.len(), 5);
    let third = lines[2].center();
    h.drag_between(third, egui::pos2(third.x - 20.0, third.y));
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Space In-betweens")));
    let turned = h.app.session.project().shot(other).unwrap().peg(peg).unwrap().transform_at(3).rotation;
    assert!(turned < 30.0, "the third in-between moved back: {turned}");
}

#[test]
fn a_tweens_lines_are_dragged_to_time_it_and_the_others_follow_by_halves_or_thirds() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 6, "rotation": 60 }));
    h.frame(vec![]);
    // Five in-betweens, five red lines, each on its frame on a steady way.
    let lines = |h: &Harness| {
        h.app
            .timeline
            .breakdown_lines
            .iter()
            .filter(|(of, from, _)| *of == timeline::Keyed::Peg(peg, None) && *from == 0)
            .map(|(.., line)| *line)
            .collect::<Vec<_>>()
    };
    let keys =
        |h: &Harness| h.app.timeline.key_marks.iter().filter(|(of, ..)| *of == peg).map(|(_, frame, mark)| (*frame, mark.center().x)).collect::<Vec<_>>();
    let (start, end) = (keys(&h)[0].1, keys(&h)[1].1);
    let drawn = lines(&h);
    assert_eq!(drawn.len(), 5, "{:?}", h.app.error);
    for (at, line) in drawn.iter().enumerate() {
        let even = start + (end - start) * (at + 1) as f32 / 6.0;
        assert!((line.center().x - even).abs() < 0.5, "line {at} at {} not {even}", line.center().x);
    }
    let turned = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).rotation;
    // By thirds, the other side left as it is: the third line dragged to three tenths of the
    // way, the first two spaced evenly before it, as one step.
    h.app.prefs.breakdowns = crate::breakdown::Breakdowns { shown: true, rule: iskra_model::Spacing::Thirds, other_side: false };
    h.frame(vec![]);
    let third = lines(&h)[2].center();
    let to = egui::pos2(start + (end - start) * 0.3, third.y);
    let steps = h.app.session.history().entries().len();
    h.drag_between(third, to);
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Space In-betweens"), &None));
    let timed: Vec<f64> = (1..6).map(|frame| (turned(&h, frame) * 1000.0).round() / 1000.0).collect();
    assert_eq!(timed, [6.0, 12.0, 18.0, 40.0, 50.0]);
    // The lines are where the chart puts them now.
    let now = lines(&h);
    assert!((now[0].center().x - (start + (end - start) * 0.1)).abs() < 0.5 && (now[3].center().x - (start + (end - start) * 4.0 / 6.0)).abs() < 0.5);
    // Even, from the Breakdown menu's command, with the first key picked: steady again.
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 0)];
    let commands: Vec<Value> = timeline::Keyed::Peg(peg, None).charted(&h.app.session.project().shots[0].clone(), 0, &[]);
    h.app.run("edit.batch", json!({ "commands": commands }));
    assert!((turned(&h, 3) - 30.0).abs() < 1e-6);
    // Hidden from the menu, there are none.
    h.app.prefs.breakdowns.shown = false;
    h.frame(vec![]);
    assert!(lines(&h).is_empty());
}

#[test]
fn a_line_joins_keyframes_that_move_and_a_switch_holds_them() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 10, "rotation": 30 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 20, "rotation": 60 }));
    h.frame(vec![]);
    // Between keys that move there is a line.
    assert_eq!(h.app.timeline.tweens, [(peg.0, 0, 10), (peg.0, 10, 20)]);
    // The switch holds the stretch the playhead is in, which leaves from the key before it.
    h.app.tools.frame = 14;
    assert!((commands::command("key.switchHeld").unwrap().enabled)(&h.app));
    run(&mut h, "key.switchHeld");
    let out = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().animation.interp(frame).unwrap().1;
    assert_eq!((out(&h, 10), out(&h, 0), h.app.session.history().undo_label(), &h.app.error), (Interp::Hold, Interp::Linear, Some("Hold Keyframe"), &None));
    assert_eq!(h.app.timeline.tweens, [(peg.0, 0, 10)], "a held stretch has no line");
    // And back; with keys picked it is those that are switched, in one step.
    run(&mut h, "key.switchHeld");
    assert_eq!((out(&h, 10), h.app.session.history().undo_label()), (Interp::Linear, Some("Animate Keyframe")));
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), 0), (timeline::Keyed::Peg(peg, None), 10)];
    let steps = h.app.session.history().entries().len();
    run(&mut h, "key.switchHeld");
    assert_eq!((out(&h, 0), out(&h, 10), h.app.session.history().entries().len()), (Interp::Hold, Interp::Hold, steps + 1));
    assert!(h.app.timeline.tweens.is_empty());
    // Before the first key there is nothing to switch.
    h.app.timeline.picked_keys.clear();
    h.app.run("peg.moveKey", json!({ "peg": peg.0, "from": 0, "to": 5 }));
    h.app.tools.frame = 2;
    h.frame(vec![]);
    assert!(!(commands::command("key.switchHeld").unwrap().enabled)(&h.app));
}

#[test]
fn keyframes_are_picked_together_on_the_timeline_and_dragged_as_one() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 10, "rotation": 30 }));
    h.frame(vec![]);
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    let mark = |h: &Harness, frame: u32| h.app.timeline.key_marks.iter().find(|(id, at, _)| (*id, *at) == (peg, frame)).expect("the key has a mark").2;
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let shift_click = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: shift };
        h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    // A click picks a keyframe alone; with Shift held another beside it.
    let on = mark(&h, 0).center();
    click(&mut h, on);
    let on = mark(&h, 10).center();
    shift_click(&mut h, on);
    assert_eq!(h.app.timeline.picked_keys.len(), 2);
    // One dragged four frames along takes the other, in one step.
    let steps = h.app.session.history().entries().len();
    let from = mark(&h, 10).center();
    h.drag_between(from, from + egui::vec2(64.0, 0.0));
    assert_eq!(
        (keys(&h), h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error),
        (vec![4, 14], steps + 1, Some("Move Keyframe"), &None)
    );
    assert_eq!(h.app.timeline.picked_keys.iter().map(|(_, frame)| *frame).collect::<Vec<_>>(), [4, 14], "they stay picked where they went");
    // A click on nothing lets them go; a box dragged out along the peg's row picks them again.
    let (a, b) = (mark(&h, 4), mark(&h, 14));
    click(&mut h, Pos2::new(b.right() + 60.0, b.center().y));
    assert!(h.app.timeline.picked_keys.is_empty());
    h.drag_between(Pos2::new(b.right() + 30.0, b.center().y + 3.0), Pos2::new(a.left() + 4.0, a.center().y - 3.0));
    assert_eq!(h.app.timeline.picked_keys.len(), 2);
    // And back together.
    let from = mark(&h, 4).center();
    h.drag_between(from, from - egui::vec2(64.0, 0.0));
    assert_eq!(keys(&h), [0, 10]);
}

#[test]
fn a_drawing_copied_from_one_frame_of_its_hold_is_pasted_with_all_its_hold_or_in_place_of_another() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    let other = LayerId(h.app.run_for("layer.new", json!({})).and_then(|made| made["id"].as_u64()).expect("a second layer"));
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    for (on, frame, length) in [(layer, 0, 4), (layer, 4, 2), (other, 0, 3), (other, 3, 9)] {
        h.app.run("drawing.newDrawing", json!({ "layer": on.0, "frame": frame }));
        h.app.run("exposure.setHold", json!({ "layer": on.0, "frame": frame, "length": length, "ripple": false }));
    }
    let cells = |h: &Harness, of: LayerId| {
        let layer = h.app.session.project().shots[0].layer(of).unwrap().clone();
        (0..16).map(|f| layer.drawing_at(f).map_or("-", |d| d.name.as_str())).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(cells(&h, layer), "1 1 1 1 2 2 - - - - - - - - - -", "{:?}", h.app.error);
    assert_eq!(cells(&h, other), "1 1 1 2 2 2 2 2 2 2 2 2 - - - -");
    // One frame of the first hold picked, as a click picks it: copied, the whole hold is,
    // and the frames picked stay as they were.
    h.app.timeline.pick_frames(Some(timeline::Frames { layer, first: 1, last: 1 }), Vec::new());
    run(&mut h, "edit.copy");
    assert_eq!(h.app.timeline.frames.map(|picked| (picked.first, picked.last)), Some((1, 1)));
    // On empty cells it is laid as it was held.
    h.app.tools.frame = 8;
    run(&mut h, "edit.paste");
    assert_eq!((cells(&h, layer).as_str(), &h.app.error), ("1 1 1 1 2 2 - - 1 1 1 1 - - - -", &None));
    h.app.session.undo();
    // On a drawing it takes its place, from the playhead to the end of its hold.
    h.app.tools.frame = 5;
    run(&mut h, "edit.paste");
    assert_eq!((cells(&h, layer).as_str(), &h.app.error), ("1 1 1 1 2 1 - - - - - - - - - -", &None));
    assert_eq!(h.app.timeline.frames.map(|picked| (picked.first, picked.last)), None);
    h.app.session.undo();
    // Frame 2 of both layers: each layer's own hold is taken, not one grown over both.
    h.app.timeline.pick_frames(Some(timeline::Frames { layer, first: 2, last: 2 }), vec![other]);
    run(&mut h, "edit.copy");
    let copied: Vec<u64> =
        h.app.clipboard.frames.clone().unwrap().iter().map(|(_, cells)| cells.as_array().unwrap().iter().filter_map(|cell| cell[0].as_u64()).sum()).collect();
    assert_eq!(copied, [4, 3]);
}

#[test]
fn the_hold_before_an_empty_cell_is_extended_to_the_playhead_by_its_key() {
    let mut h = Harness::new();
    let layer = h.app.layer.expect("a layer in hand");
    // A drawing held one frame, the cells after it empty.
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 1, "ripple": false }));
    let held = |h: &Harness| h.app.session.project().layer(layer).map(|l| (0..6).filter(|f| l.exposure.at(*f).is_some()).count());
    let extendable = |h: &Harness| (commands::command("exposure.extend").unwrap().enabled)(&h.app);
    // On the drawing itself there is nothing to extend.
    assert!(!extendable(&h));
    h.app.set_playhead(4);
    h.frame(vec![]);
    assert!(extendable(&h));
    press(&mut h, Modifiers::NONE, Key::F5);
    assert_eq!((held(&h), h.app.session.history().undo_label()), (Some(5), Some("Extend Hold")));
    assert!(!extendable(&h), "the playhead's cell now shows the drawing");
}

#[test]
fn with_snapping_a_dragged_playhead_is_caught_on_the_animation_timeline() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 20 }));
    h.frame(vec![]);
    // The ruler over the frame before the key's, and over one far from it.
    let key = h.app.timeline.key_marks.iter().find(|(_, frame, _)| *frame == 20).expect("the key has a mark").2.center();
    let ruler = |frame: f32| Pos2::new(key.x + 16.0 * (frame - 20.0), h.app.timeline.rows_seen.unwrap().top() - 9.0);
    let (from, to) = (ruler(5.0), ruler(19.0));
    h.drag_between(from, to);
    assert_eq!(h.app.tools.frame, 20, "snapping is on to begin with, the storyboard's too");
    h.app.switches.snap = false;
    h.drag_between(from, to);
    assert_eq!(h.app.tools.frame, 19);
    h.app.switches.snap = true;
    h.drag_between(from, to);
    assert_eq!(h.app.tools.frame, 20);
    // A click goes where it is clicked.
    click(&mut h, to);
    assert_eq!(h.app.tools.frame, 19);
}

#[test]
fn with_the_playhead_held_a_click_on_a_row_or_a_key_leaves_it_be() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 20 }));
    h.app.prefs.hold_playhead = true;
    run(&mut h, "layer.new");
    assert_eq!(h.app.peg, None);
    h.frame(vec![]);
    let key = h.app.timeline.key_marks.iter().find(|(_, frame, _)| *frame == 20).expect("the key has a mark").2.center();
    let cell = |frame: f32| Pos2::new(key.x + 16.0 * (frame - 20.0), key.y);
    let ruler = Pos2::new(cell(5.0).x, h.app.timeline.rows_seen.unwrap().top() - 9.0);
    let wait = |h: &mut Harness| (0..30).for_each(|_| h.frame(vec![]));
    assert_eq!(h.app.tools.frame, 0);
    // The key is picked, and its peg selected; the playhead stays.
    click(&mut h, key);
    assert_eq!((h.app.tools.frame, h.app.peg, h.app.timeline.picked_keys.len()), (0, Some(peg), 1));
    wait(&mut h);
    click(&mut h, cell(10.0));
    assert_eq!(h.app.tools.frame, 0, "a click on the row leaves it be");
    // The ruler still moves it, and a drag over the ruler.
    wait(&mut h);
    click(&mut h, ruler);
    assert_eq!(h.app.tools.frame, 5);
    h.drag_between(ruler, Pos2::new(cell(12.0).x, ruler.y));
    assert_eq!(h.app.tools.frame, 12);
    // Not held, a click on the key goes to it.
    h.app.prefs.hold_playhead = false;
    wait(&mut h);
    click(&mut h, key);
    assert_eq!(h.app.tools.frame, 20);
}

#[test]
fn markers_lie_on_the_ruler_and_the_film_plays_round_between_its_in_and_out_points() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let ctx = h.ctx.clone();
    let board = |h: &Harness| h.app.session.project().storyboards[0].clone();
    // A marker goes on the playhead's frame, by its key, and is dragged along the ruler.
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    press(&mut h, Modifiers { command: true, shift: true, ..Modifiers::NONE }, Key::M);
    h.frame(vec![]);
    let [(12, flag)] = h.app.storyboard_view.markers[..] else { panic!("one marker: {:?}", h.app.storyboard_view.markers) };
    assert!((flag.center().x - (h.app.storyboard_view.origin.x + 12.0 * 3.0 + 2.0)).abs() < 1.0, "{flag:?}");
    h.drag_between(flag.center(), flag.center() + egui::vec2(18.0, 0.0));
    assert_eq!(board(&h).markers.iter().map(|marker| marker.frame).collect::<Vec<_>>(), [18]);
    // With a second marker, the playhead goes from one to the next by its keys, and
    // back; past the last, and before the first, it stays.
    h.app.run("storyboard.setMarker", json!({ "storyboard": board(&h).id.0, "frame": 30 }));
    h.app.item_actions(&ctx, vec![items::Action::Seek(0)]);
    h.frame(vec![]);
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let mut went = Vec::new();
    for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown, Key::ArrowUp, Key::ArrowUp] {
        press(&mut h, shift, key);
        went.push(h.app.film_frame);
    }
    assert_eq!((went, &h.app.error), (vec![18, 30, 30, 18, 18], &None));
    h.app.run("storyboard.removeMarker", json!({ "storyboard": board(&h).id.0, "frame": 30 }));
    // A shot's own markers are gone to the same on the Animation page.
    run(&mut h, "page.animation");
    let shot = h.app.shot.unwrap();
    h.app.run("shot.setMarker", json!({ "shot": shot.0, "frame": 7 }));
    h.app.tools.frame = 0;
    run(&mut h, "marker.next");
    assert_eq!(h.app.tools.frame, 7);
    h.app.run("shot.removeMarker", json!({ "shot": shot.0, "frame": 7 }));
    run(&mut h, "page.storyboard");
    h.frame(vec![]);

    // In and out points are set at the playhead, and shown on the ruler.
    h.app.item_actions(&ctx, vec![items::Action::Seek(10)]);
    h.frame(vec![]);
    run(&mut h, "range.in");
    h.app.item_actions(&ctx, vec![items::Action::Seek(15)]);
    h.frame(vec![]);
    run(&mut h, "range.out");
    h.frame(vec![]);
    let x = |frame: f32| h.app.storyboard_view.origin.x + 3.0 * frame;
    assert_eq!((board(&h).range, h.app.storyboard_view.range_ends), (Some((10, 16)), Some((x(10.0), x(16.0)))));
    // Played with the loop on, the film goes round between them, from the in point if the
    // playhead was outside.
    h.app.switches.looping = true;
    h.app.item_actions(&ctx, vec![items::Action::Seek(40)]);
    h.frame(vec![]);
    run(&mut h, "playback.toggle");
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..60 {
        h.frame(vec![]);
        seen.insert(h.app.film_frame);
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [10, 11, 12, 13, 14, 15]);
    // Without the loop it stops on the out point; cleared, all of the film plays again.
    run(&mut h, "playback.toggle");
    h.app.switches.looping = false;
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    run(&mut h, "playback.toggle");
    for _ in 0..40 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.film_frame, h.app.playing.is_some()), (15, false));
    run(&mut h, "range.clear");
    h.frame(vec![]);
    assert_eq!((board(&h).range, h.app.storyboard_view.range_ends), (None, None));
}

#[test]
fn the_camera_is_selected_on_its_row_and_keyed_with_its_zoom_in_one_click() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    let board = h.app.layer.unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    let row = |h: &Harness, name: &str| h.app.storyboard_view.names.iter().find(|(named, _)| named == name).unwrap().1.left_center() + egui::vec2(45.0, 0.0);
    // Clicked on its row, the camera is in hand: the peg that moves it, with the Camera tool.
    let camera = row(&h, "Camera");
    click(&mut h, camera);
    h.frame(vec![]);
    let peg = h.app.shot().unwrap().camera.parent;
    assert_eq!((h.app.tools.tool, h.app.peg, h.app.layer), (Tool::Camera, peg, None));
    assert!(h.app.camera_in_hand());
    // Add Key keys the peg and the zoom in one step; Remove Key takes both away.
    h.app.tools.frame = 3;
    run(&mut h, "key.add");
    let keys = |h: &Harness| {
        let shot = h.app.shot().unwrap();
        (shot.peg(peg.unwrap()).unwrap().animation.key_frames(), shot.camera.animation.frames())
    };
    assert_eq!(keys(&h), ([3].into(), [3].into()));
    assert_eq!(h.app.session.history().undo_label(), Some("Add Camera Keyframe"));
    // The frame follows the storyboard's playhead again once drawn.
    h.app.tools.frame = 3;
    assert!(h.app.on_key());
    run(&mut h, "key.remove");
    assert_eq!(keys(&h), (Default::default(), Default::default()));
    // A board's row puts the Camera tool down for the tool before it.
    h.frame(vec![]);
    let name = h.app.shot().unwrap().layer(board).unwrap().name.clone();
    let on_board = row(&h, &name);
    click(&mut h, on_board);
    h.frame(vec![]);
    assert_eq!((h.app.tools.tool, h.app.layer, h.app.camera_in_hand()), (Tool::Brush, Some(board), false));
    // On the Animation page, the camera's peg selected keys the zoom too.
    run(&mut h, "page.animation");
    (h.app.layer, h.app.peg, h.app.tools.frame) = (None, peg, 5);
    run(&mut h, "key.add");
    assert_eq!(keys(&h), ([5].into(), [5].into()));
    // Properties are the camera's, but not with a node picked in the peg's place, as an
    // effect is in the node view, leaving the peg selected.
    h.app.picked = peg.iter().map(|peg| peg.0).collect();
    h.frame(vec![]);
    assert!(h.app.properties.drawn.camera && h.app.camera_in_hand());
    let effect = h.app.run_for("effect.new", json!({ "kind": "send", "name": "Out" })).unwrap()["id"].as_u64().unwrap();
    h.app.picked = [effect].into();
    h.frame(vec![]);
    assert_eq!((h.app.peg, h.app.properties.drawn.camera, h.app.camera_in_hand()), (peg, false, false));
}

#[test]
fn a_keyframe_let_go_is_shown_where_it_went_and_the_bar_keys_the_peg() {
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 10 }));
    h.frame(vec![]);
    let mark = h.app.timeline.key_marks.iter().find(|(of, frame, _)| *of == peg && *frame == 10).expect("its key").2;
    // Dragged four frames on and let go: on the frame it is let go it is drawn on 14
    // already, as the project has it on the next.
    let to = mark.center() + egui::vec2(4.0 * mark.width(), 0.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    (0..30).for_each(|_| h.frame(vec![]));
    h.frame(vec![Event::PointerMoved(mark.center())]);
    h.frame(vec![button(mark.center(), true)]);
    for step in 1..=8 {
        h.frame(vec![Event::PointerMoved(mark.center() + (to - mark.center()) * (step as f32 / 8.0))]);
    }
    h.frame(vec![button(to, false)]);
    let drawn = |h: &Harness| h.app.timeline.keys_drawn.iter().filter(|(of, ..)| *of == Keyed::Peg(peg, None)).map(|(_, _, shown)| *shown).collect::<Vec<_>>();
    assert_eq!(drawn(&h), [14], "on the frame it is let go");
    h.frame(vec![]);
    assert_eq!(drawn(&h), [14], "and after");
    assert_eq!(h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>(), [14]);
    // The Animate part's button keys the peg on the frame showing, and takes it away.
    h.app.tools.frame = 20;
    (0..30).for_each(|_| h.frame(vec![]));
    let key = h.app.timeline.key_button.expect("the key button");
    click(&mut h, key.center());
    assert!(h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().contains(&20), "{:?}", h.app.error);
    // While it plays on from there, the button stays as it was on the frame it started from.
    h.app.toggle_play(&h.ctx);
    (0..30).for_each(|_| h.frame(vec![]));
    assert!(h.app.tools.frame > 20 && h.app.timeline.keying.keyed == Some(true), "{}", h.app.tools.frame);
    (h.app.playing, h.app.tools.frame) = (None, 20);
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, key.center());
    assert!(!h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().contains(&20));
}

#[test]
fn keyframes_picked_on_the_timeline_are_held_on_twos_from_its_bar() {
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 0, "rotation": 0.0, "animate": true }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 8, "rotation": 80.0, "animate": true }));
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.rotation.keys().iter().map(|key| key.frame).collect::<Vec<_>>();
    // Animate's menu has it, greyed with nothing picked.
    assert!(Panel::Timeline.bar_parts().iter().any(|part| part.id == "animate"));
    assert!(!h.app.can_step() && !h.app.keying(0).can_step);
    h.app.timeline.picked_keys = vec![(Keyed::Peg(peg, None), 0), (Keyed::Peg(peg, None), 8)];
    run(&mut h, "key.stepTwos");
    assert_eq!((keys(&h), &h.app.error), (vec![0, 2, 4, 6, 8], &None));
    let turned = h.app.session.project().shots[0].peg(peg).unwrap().transform_at(3).rotation;
    assert_eq!((turned, h.app.session.history().undo_label()), (20.0, Some("Hold Keyframes in Steps")));
    // Convert to Hold, every so many frames as its box says: what the bar asks.
    assert!(h.app.session.undo());
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::HoldEvery(4))]);
    assert_eq!((keys(&h), &h.app.error), (vec![0, 4, 8], &None));
}

#[test]
fn keyframes_picked_on_the_timeline_are_cycled_from_its_bar_and_their_repeats_shown() {
    use iskra_model::CycleKind;
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 0, "rotation": 0.0, "animate": true }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 4, "rotation": 40.0, "animate": true }));
    let turned = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).rotation;
    let row = Keyed::Peg(peg, None);
    // Greyed with one key picked that is in no cycle; two of one peg can be cycled.
    assert!(Panel::Timeline.bar_parts().iter().any(|part| part.id == "animate") && Panel::Storyboard.bar_parts().iter().any(|part| part.id == "animate"));
    h.app.timeline.picked_keys = vec![(row, 4)];
    assert_eq!(h.app.picked_cycle(), bar::Cycled { can: false, kind: None });
    h.app.timeline.picked_keys = vec![(row, 0), (row, 4)];
    assert_eq!(h.app.picked_cycle(), bar::Cycled { can: true, kind: None });
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::Cycle(Some(CycleKind::Loop)))]);
    assert_eq!((turned(&h, 6), turned(&h, 8), &h.app.error), (20.0, 0.0, &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Cycle Keyframes"));
    // The keys it repeats are drawn darker on the peg's row, and are not picked by a click.
    h.frame(vec![]);
    let repeated: Vec<u32> = h.app.timeline.repeated_marks.iter().filter(|(of, _)| *of == row).map(|(_, frame)| *frame).collect();
    assert!(repeated.starts_with(&[8, 12, 16]), "{repeated:?}");
    assert!(h.app.timeline.key_marks.iter().all(|(_, frame, _)| [0, 4].contains(frame)), "only the keys themselves are marks to pick");
    // One key of the cycle picked shows it, and switches it to back and forth; None takes
    // it away.
    h.app.timeline.picked_keys = vec![(row, 4)];
    assert_eq!(h.app.picked_cycle(), bar::Cycled { can: true, kind: Some(CycleKind::Loop) });
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::Cycle(Some(CycleKind::PingPong)))]);
    assert_eq!((turned(&h, 6), turned(&h, 8), &h.app.error), (20.0, 0.0, &None));
    assert_eq!(turned(&h, 5), 30.0, "on its way back");
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::Cycle(None))]);
    assert_eq!((turned(&h, 8), h.app.picked_cycle().kind, &h.app.error), (40.0, None, &None));
    h.frame(vec![]);
    assert!(h.app.timeline.repeated_marks.is_empty());
}

#[test]
fn keyframes_picked_on_the_timeline_are_copied_and_pasted_on_the_playhead() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let arm = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let shoulder = h.app.peg.unwrap();
    for (frame, rotation) in [(2, 10.0), (6, 50.0)] {
        h.app.run("peg.setTransform", json!({ "peg": arm.0, "frame": frame, "rotation": rotation, "animate": true }));
    }
    let rotation = |h: &Harness, peg: PegId| {
        let keys = h.app.session.project().shots[0].peg(peg).unwrap().animation.rotation.clone();
        keys.keys().iter().map(|key| (key.frame, key.value)).collect::<Vec<_>>()
    };
    // Nothing picked, nothing to copy; the two keys picked, they are.
    h.app.peg = Some(arm);
    h.app.picked.clear();
    h.frame(vec![]);
    assert!(!h.app.can_copy());
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(arm, None), 2), (timeline::Keyed::Peg(arm, None), 6)];
    assert!(h.app.can_copy());
    run(&mut h, "edit.copy");
    // Pasted on the playhead at 10, onto the peg in hand: 10 and 14, and those are picked.
    h.app.tools.frame = 10;
    run(&mut h, "edit.paste");
    assert_eq!((rotation(&h, arm), &h.app.error), (vec![(2, 10.0), (6, 50.0), (10, 10.0), (14, 50.0)], &None));
    assert_eq!(h.app.timeline.picked_keys, [(timeline::Keyed::Peg(arm, None), 10), (timeline::Keyed::Peg(arm, None), 14)]);
    // With the other peg in hand, onto that one.
    (h.app.peg, h.app.tools.frame) = (Some(shoulder), 0);
    run(&mut h, "edit.paste");
    assert_eq!(rotation(&h, shoulder), [(0, 10.0), (4, 50.0)]);
    // Cut takes them away as it copies them.
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(shoulder, None), 4)];
    assert!(h.app.can_cut());
    run(&mut h, "edit.cut");
    assert_eq!(rotation(&h, shoulder), [(0, 10.0)]);
    (h.app.peg, h.app.tools.frame) = (Some(arm), 20);
    run(&mut h, "edit.paste");
    assert_eq!(rotation(&h, arm).last(), Some(&(20, 50.0)));
}

#[test]
fn with_adjust_a_peg_moved_on_one_key_moves_the_keys_picked_alike() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    for (frame, position) in [(5, [100.0, 100.0]), (15, [0.0, 0.0]), (25, [50.0, 0.0])] {
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "position": position, "animate": true }));
    }
    h.frame(vec![]);
    let at = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).position;
    let mark = |h: &Harness, frame: u32| h.app.timeline.key_marks.iter().find(|(id, at, _)| (*id, *at) == (peg, frame)).expect("the key has a mark").2;
    // The menu's button is beside the Animate switch.
    let (switch, adjust) = (h.app.timeline.animate_switch.unwrap(), h.app.timeline.adjust_switch.expect("Adjust is beside Animate"));
    assert!(adjust.left() >= switch.right() && (adjust.center().y - switch.center().y).abs() < 2.0);
    // The keys on 5 and 15 picked, the playhead on 5.
    let fifteen = mark(&h, 15).center();
    click(&mut h, fifteen);
    (0..30).for_each(|_| h.frame(vec![]));
    let five = mark(&h, 5).center();
    click(&mut h, five);
    let shift = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT };
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT), button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    (0..30).for_each(|_| h.frame(vec![]));
    let fifteen = mark(&h, 15).center();
    shift(&mut h, fifteen);
    assert_eq!((h.app.tools.frame, h.app.timeline.picked_keys.len()), (5, 2));
    // Its switch turns it on.
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, adjust.center());
    assert!(h.app.prefs.adjust);
    run(&mut h, "tool.transform");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(400.0, 350.0));
    let by = at(&h, 5)[0] - 100.0;
    assert!(by > 10.0 && at(&h, 5)[1] == 100.0, "{:?}", at(&h, 5));
    assert_eq!((at(&h, 15), at(&h, 25)), ([by, 0.0], [50.0, 0.0]), "the key picked goes as far, the other stays");
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
    // Off, the key in hand alone is moved.
    h.app.prefs.adjust = false;
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(400.0, 350.0));
    assert_eq!(at(&h, 15), [by, 0.0]);
}

#[test]
fn the_timelines_column_of_names_is_dragged_wider_and_a_long_name_stays_clear_of_the_eye() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.rename", json!({ "layer": layer.0, "name": "A very long name for a layer that will not fit in the column" }));
    h.frame(vec![]);
    h.frame(vec![]);
    let name = |h: &Harness| h.app.timeline.names.iter().find(|(node, _)| *node == Node::Layer(layer)).expect("the layer has a row").1;
    let eye = |h: &Harness| h.app.timeline.eyes.iter().find(|(id, _)| *id == layer.0).expect("the row has its eye").1;
    // The name's place ends where the eye begins, however long the name is.
    assert!(name(&h).right() <= eye(&h).left() + 0.5, "{:?} {:?}", name(&h), eye(&h));
    // The column's edge dragged 120 points to the right: the eye is as far to the right,
    // and the preferences keep the width.
    let (edge, was) = (h.app.timeline.names_edge.expect("the column has its edge"), eye(&h));
    h.drag_between(edge.center(), edge.center() + egui::vec2(120.0, 0.0));
    h.frame(vec![]);
    let moved = eye(&h).center().x - was.center().x;
    assert!((moved - 120.0).abs() < 8.0, "{moved}");
    assert!(h.app.prefs.timeline_names.is_some_and(|wide| (wide - 270.0).abs() < 8.0), "{:?}", h.app.prefs.timeline_names);
    assert!(name(&h).right() <= eye(&h).left() + 0.5 && h.app.error.is_none());
    // Never narrower than the switches need.
    let edge = h.app.timeline.names_edge.unwrap();
    h.drag_between(edge.center(), edge.center() - egui::vec2(500.0, 0.0));
    assert_eq!(h.app.prefs.timeline_names, Some(90.0));
}

#[test]
fn the_parts_of_a_timelines_bar_are_hidden_from_the_preferences_and_the_rest_still_work() {
    let mut h = Harness::new();
    h.frame(vec![]);
    // All the parts to begin with; one hidden in the preferences is not on the bar, which
    // is shorter for it, and the timeline under it is as it was.
    let rows = |h: &Harness| h.app.timeline.rows_seen.expect("the timeline is shown");
    let was = rows(&h);
    h.app.prefs.panel_bars.entry(Panel::Timeline).or_default().hidden.extend(["cell", "hold", "marks", "layer", "frame", "volume"].map(str::to_string));
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((rows(&h), &h.app.timeline.bar, &h.app.error), (was, &h.app.prefs.bar(h.app.page, Panel::Timeline), &None));
    // Put elsewhere and shown again, what the timeline has is what the preferences keep.
    let order = vec!["cell".to_string(), "play".to_string()];
    h.app.prefs.set_bar(h.app.page, Panel::Timeline, bar::BarLayout { order, ..Default::default() });
    h.frame(vec![]);
    assert_eq!(h.app.timeline.bar.order, ["cell", "play"]);
    // The storyboard timeline's bar is its own.
    run(&mut h, "page.storyboard");
    h.app.prefs.panel_bars.entry(Panel::Storyboard).or_default().hidden.insert("zoom".to_string());
    h.frame(vec![]);
    assert!(h.app.storyboard_view.bar.hidden.contains("zoom") && h.app.timeline.bar.hidden.is_empty() && h.app.error.is_none());
}

#[test]
fn an_event_has_a_row_under_its_peg_whose_keys_are_picked_moved_copied_and_put_by_a_double_click() {
    let mut h = Harness::new();
    // The shot's first layer, which this has no use for, taken away: the small window's
    // rows then show the event's whole, under the ruler.
    let first = h.app.session.project().shots[0].layers[0].id;
    h.app.run("layer.delete", json!({ "layer": first.0 }));
    let foot = h.app.run_for("peg.new", json!({ "name": "Foot-P" })).unwrap()["id"].as_u64().unwrap();
    let made = json!({ "peg": foot, "name": "footstep", "string": "dust" });
    let id = iskra_model::EventId(h.app.run_for("event.new", made).unwrap()["id"].as_u64().unwrap());
    h.app.run("event.setKey", json!({ "event": id.0, "frame": 6, "string": "mud" }));
    h.frame(vec![]);
    let of = timeline::Keyed::Event(id);
    let mark = |h: &Harness, frame: u32| h.app.timeline.value_key_marks.iter().find(|(on, at, _)| *on == of && *at == frame).map(|(.., mark)| *mark);
    let event = |h: &Harness| h.app.session.project().shots[0].event(id).unwrap().clone();
    // A click on its key goes to it and picks it, as any keyframe, and the event, which
    // Properties then shows.
    let on = mark(&h, 6).expect("its key on frame 6").center();
    click(&mut h, on);
    assert_eq!((h.app.tools.frame, h.app.picked.iter().copied().collect::<Vec<_>>()), (6, vec![id.0]));
    assert_eq!(h.app.timeline.picked_keys, [(of, 6)]);
    // Dragged two frames on, the key goes there.
    let to = on + egui::vec2(2.0 * h.app.timeline.frame_width(), 0.0);
    h.drag_between(on, to);
    assert_eq!((event(&h).keys.iter().map(|key| key.frame).collect::<Vec<_>>(), &h.app.error), (vec![8], &None));
    // A double click on a frame of its row with no key puts one there.
    h.frame(vec![]);
    let row = mark(&h, 8).expect("moved to frame 8");
    let empty = row.center() - egui::vec2(5.0 * h.app.timeline.frame_width(), 0.0);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    click(&mut h, empty);
    click(&mut h, empty);
    assert_eq!((event(&h).keys.iter().map(|key| key.frame).collect::<Vec<_>>(), &h.app.error), (vec![3, 8], &None));
    // Properties: a default changed, let go, is the project's; the key's own string too.
    h.app.tools.frame = 8;
    let mut edit = event(&h);
    edit.int = 4;
    edit.keys[1].string = Some("snow".into());
    h.app.properties.event_edit = Some((edit, 8));
    h.frame(vec![]);
    assert_eq!((event(&h).int, event(&h).keys[1].string.as_deref(), &h.app.error), (4, Some("snow"), &None));
    assert_eq!(event(&h).keys[0], iskra_model::EventKey::at(3), "the other key as it was");
    // An edit of the key on frame 8, still held as the frame changes, is that key's.
    let mut edit = event(&h);
    edit.keys[1].int = Some(7);
    h.app.properties.event_edit = Some((edit, 8));
    h.app.tools.frame = 3;
    h.frame(vec![]);
    assert_eq!((event(&h).keys[1].int, event(&h).keys[0].int, &h.app.error), (Some(7), None, &None));
    // Picked, the key on 8 is copied and pasted on 12, with what it fires.
    h.app.timeline.picked_keys = vec![(of, 8)];
    h.app.picked = [id.0].into();
    run(&mut h, "edit.copy");
    h.app.tools.frame = 12;
    run(&mut h, "edit.paste");
    let pasted = event(&h).key(12).cloned();
    assert_eq!((pasted, &h.app.error), (Some(iskra_model::EventKey { int: Some(7), string: Some("snow".into()), ..iskra_model::EventKey::at(12) }), &None));
    assert_eq!(h.app.timeline.picked_keys, [(of, 12)], "the key pasted is the one picked");
}

#[test]
fn a_drivers_keyed_parameters_have_a_row_on_the_timeline_and_its_peg_a_dashed_curve() {
    let mut h = Harness::new();
    let peg =
        |h: &mut Harness, name: &str, parent: Option<u64>| h.app.run_for("peg.new", json!({ "name": name, "parent": parent })).unwrap()["id"].as_u64().unwrap();
    // Alone, so that its driver's row is among those the timeline shows.
    let wheel = peg(&mut h, "Wheel-P", None);
    let made = json!({ "peg": wheel, "expressions": "rotation = amount", "parameters": [{ "name": "amount", "value": 0.0 }] });
    let id = iskra_model::DriverId(h.app.run_for("driver.new", made).unwrap()["id"].as_u64().unwrap());
    h.frame(vec![]);
    // With no keys it has no row.
    assert!(h.app.timeline.driver_names.is_empty());
    h.app.run("driver.setKey", json!({ "driver": id.0, "frame": 0 }));
    h.app.run("driver.set", json!({ "driver": id.0, "parameter": "amount", "value": 90.0, "frame": 10 }));
    h.frame(vec![]);
    scroll_rows(&mut h);
    let named = h.app.timeline.driver_names.iter().find(|(of, _)| *of == id).expect("its row").1;
    let mark = |h: &Harness, frame: u32| {
        h.app.timeline.value_key_marks.iter().find(|(of, at, _)| *of == timeline::Keyed::Driver(id, None) && *at == frame).map(|(.., mark)| *mark)
    };
    // Its row has its keys, beside its name; a click on one goes to it and picks the
    // driver, which Properties then shows.
    assert!((mark(&h, 0).expect("its key on frame 0").center().y - named.center().y).abs() < 2.0);
    let on = mark(&h, 0).unwrap().center();
    click(&mut h, on);
    assert_eq!((h.app.tools.frame, h.app.picked.iter().copied().collect::<Vec<_>>()), (0, vec![id.0]));
    // A key dragged along it moves the parameters' keys.
    let from = mark(&h, 10).expect("its key on frame 10").center();
    let to = from + egui::vec2(2.0 * h.app.timeline.frame_width(), 0.0);
    h.drag_between(from, to);
    let keys: Vec<u32> = h.app.session.project().shots[0].driver(id).unwrap().parameters[0].track.keys().iter().map(|key| key.frame).collect();
    assert_eq!((keys, &h.app.error), (vec![0, 12], &None));
    // Opened by its `+`, each parameter has a row of its own, whose keys are its alone.
    h.app.run("driver.addParameter", json!({ "driver": id.0, "name": "other", "value": 1.0 }));
    h.app.run("driver.setKey", json!({ "driver": id.0, "parameter": "other", "frame": 4 }));
    h.frame(vec![]);
    let plus = h.app.timeline.openers.iter().find(|(node, _)| *node == id.0).expect("the driver has a +").1;
    click(&mut h, plus.center());
    h.frame(vec![]);
    let row_of = |name: &str| timeline::Keyed::Driver(id, timeline::Word::of(name));
    let marks =
        |h: &Harness, name: &str| h.app.timeline.value_key_marks.iter().filter(|(of, ..)| *of == row_of(name)).map(|(_, frame, _)| *frame).collect::<Vec<_>>();
    assert_eq!((marks(&h, "amount"), marks(&h, "other")), (vec![0, 12], vec![4]));
    // A key of a row moved is that parameter's alone: what the row's drag asks for. The rows
    // are below what the harness's timeline shows, so it is asked for here.
    let moved = row_of("amount").params(json!({ "from": 12, "to": 14 }));
    assert_eq!(moved, json!({ "driver": id.0, "parameter": "amount", "from": 12, "to": 14 }));
    h.app.run("driver.moveKey", moved);
    let frames = |h: &Harness, at: usize| {
        h.app.session.project().shots[0].driver(id).unwrap().parameters[at].track.keys().iter().map(|key| key.frame).collect::<Vec<_>>()
    };
    assert_eq!((frames(&h, 0), frames(&h, 1), &h.app.error), (vec![0, 14], vec![4], &None));
    // The wheel's rotation curve has the driven value dashed beside its own.
    h.app.picked.clear();
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Peg(PegId(wheel))), frame: 0 }]);
    run(&mut h, "panel.curves");
    h.app.curves.curve = curves::Curve::Rotation;
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.curves.driven_drawn);
    h.app.curves.curve = curves::Curve::Skew;
    h.frame(vec![]);
    assert!(!h.app.curves.driven_drawn, "only where the driver adds something");
}

#[test]
fn the_bars_markers_and_range_set_the_pages_own() {
    let mut h = Harness::new();
    let ctx = h.ctx.clone();
    let red = iskra_model::MARKER_COLOURS[1].1;
    // On the Animation page, the shot's: a marker in the colour picked, and the range.
    h.app.tools.frame = 4;
    let marks = h.app.bar_marks().expect("a shot is open");
    assert_eq!((marks.of.0, marks.frame, marks.here, marks.ranged), ("shot", 4, None, false));
    let asked = |marks: &bar::Marks, what: &str, params: Value| marks.asked(what, params);
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(asked(&marks, "marker", json!({ "frame": 4, "colour": red })))]);
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(asked(&marks, "range", json!({ "in": 4 })))]);
    let shot = &h.app.session.project().shots[0];
    assert_eq!((shot.markers.iter().map(|marker| (marker.frame, marker.colour)).collect::<Vec<_>>(), shot.range.is_some()), (vec![(4, red)], true));
    assert_eq!(h.app.bar_marks().map(|marks| (marks.here, marks.ranged)), Some((Some(red), true)));
    // On the Storyboard page, the storyboard's.
    run(&mut h, "page.storyboard");
    let marks = h.app.bar_marks().expect("the storyboard is open");
    assert_eq!(marks.of.0, "storyboard");
    h.app.item_actions(&ctx, vec![items::Action::Bar(asked(&marks, "marker", json!({ "frame": marks.frame, "colour": red })))]);
    assert_eq!((h.app.session.project().storyboards[0].markers.len(), &h.app.error), (1, &None));
}

#[test]
fn the_bars_add_layer_and_drawings_ask_the_same_on_both_timelines() {
    let mut h = Harness::new();
    let ctx = h.ctx.clone();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // Add Layer, of vector art, from the storyboard's bar and from the timeline's.
    let (layers, id) = (shot(&h).layers.len(), shot(&h).id.0);
    let asked = bar::Asked::Run("layer.new", json!({ "shot": id, "kind": "vector" }));
    run(&mut h, "page.storyboard");
    h.app.item_actions(&ctx, vec![items::Action::Bar(asked.clone())]);
    run(&mut h, "page.animation");
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(asked)]);
    assert_eq!((shot(&h).layers.len(), &h.app.error), (layers + 2, &None));
    // A new drawing holds as Drawings' box says.
    h.app.prefs.new_drawing_hold = prefs::NewDrawingHold::Frames(3);
    h.app.timeline_actions(&ctx, vec![timeline::Action::Bar(bar::Asked::Command("drawing.newDrawing"))]);
    let layer = shot(&h).layer(h.app.layer.unwrap()).cloned().unwrap();
    let held: Vec<bool> = (0..4).map(|frame| layer.drawing_at(h.app.tools.frame + frame).is_some()).collect();
    assert_eq!((held, &h.app.error), (vec![true, true, true, false], &None));
}

#[test]
fn the_animate_switch_is_on_the_timelines_bar_too() {
    let mut h = Harness::new();
    h.frame(vec![]);
    assert!(h.app.prefs.animate && h.app.timeline.animate);
    let switch = h.app.timeline.animate_switch.expect("the bar has the switch");
    click(&mut h, switch.center());
    h.frame(vec![]);
    assert!(!h.app.prefs.animate && !h.app.timeline.animate, "it is the preferences' switch");
    // And the menu's command is the same switch, shown on the bar.
    run(&mut h, "animate.toggle");
    h.frame(vec![]);
    assert!(h.app.prefs.animate && h.app.timeline.animate);
}

#[test]
fn the_shared_parts_of_the_bars_are_one_on_both_timelines() {
    let mut h = Harness::new();
    h.frame(vec![]);
    // Loop switched on the Storyboard page, which had none, is the Animation page's Loop.
    run(&mut h, "page.storyboard");
    run(&mut h, "playback.loop");
    h.frame(vec![]);
    assert!(h.app.storyboard_view.bar_switches.looping && h.app.storyboard_view.key_button.is_some(), "and Animate has Add Key");
    run(&mut h, "page.animation");
    h.frame(vec![]);
    assert!(h.app.timeline.bar_switches.looping && h.app.looping());
    assert_eq!(h.app.timeline.bar_switches, h.app.switches);
    // The parts are each in both bars once, with the one title.
    for id in ["play", "animate", "breakdown", "edit", "frame"] {
        assert!([Panel::Timeline, Panel::Storyboard].iter().all(|panel| panel.bar_parts().iter().filter(|part| part.id == id).count() == 1), "{id}");
    }
}

#[test]
fn the_timelines_zoom_fits_the_shot_and_the_film() {
    let mut h = Harness::new();
    // The parts before the zoom are hidden, for it to be in the harness's narrow window.
    let hidden = |panel: Panel| bar::of(panel).iter().map(|part| part.id).filter(|id| *id != "zoom").map(str::to_string).collect();
    h.app.prefs.set_bar(h.app.page, Panel::Timeline, bar::BarLayout { hidden: hidden(Panel::Timeline), ..Default::default() });
    h.app.prefs.set_bar(h.app.page, Panel::Storyboard, bar::BarLayout { hidden: hidden(Panel::Storyboard), ..Default::default() });
    h.app.prefs.timeline_zoom = Some(60.0);
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].duration as f32;
    // The frames are seen beside the column of names.
    let seen = h.app.timeline.rows_seen.expect("the timeline is shown").width() - h.app.timeline.names_width();
    assert!(60.0 * shot > seen, "zoomed in, the shot is wider than the timeline");
    let fit = h.app.timeline.fit_button.expect("the zoom has Fit").center();
    click(&mut h, fit);
    h.frame(vec![]);
    let width = h.app.timeline.frame_width();
    assert!(width * shot <= seen + 1.0 && width * shot > seen * 0.9, "{width} × {shot} in {seen}");
    // The storyboard's fits the whole film.
    run(&mut h, "page.storyboard");
    h.app.prefs.storyboard_zoom = Some(24.0);
    h.frame(vec![]);
    let fit = h.app.storyboard_view.fit_button.expect("the zoom has Fit").center();
    click(&mut h, fit);
    h.frame(vec![]);
    let (width, film) = (h.app.prefs.storyboard_zoom.expect("zoomed to fit"), h.app.session.project().storyboards[0].end() as f32);
    assert!(width < 24.0 && width * film < 800.0, "{width} × {film}");
}

#[test]
fn a_part_added_to_the_timelines_bar_is_drawn_and_works_there() {
    let mut h = Harness::new();
    // The timeline's own parts hidden, for the one added to be in the harness's window;
    // and the viewer's Onion Skin, for the buttons to be the timeline's.
    let own = bar::of(Panel::Timeline).iter().map(|part| part.id.to_string()).collect();
    h.app.prefs.set_bar(h.app.page, Panel::Timeline, bar::BarLayout { hidden: own, added: vec!["onion".to_string()], ..Default::default() });
    h.app.prefs.set_bar(h.app.page, Panel::Viewport, bar::BarLayout { hidden: ["onion".to_string()].into(), ..Default::default() });
    h.frame(vec![]);
    let [onion, _] = h.app.onion_buttons.expect("Onion Skin is in the timeline's bar");
    let rows = h.app.timeline.rows_seen.expect("the timeline is shown");
    assert!(onion.bottom() <= rows.top() && onion.left() >= rows.left(), "{onion:?} over {rows:?}");
    let was = h.app.display.onion;
    click(&mut h, onion.center());
    assert_ne!(h.app.display.onion, was);
    assert!(h.app.prefs.bar(h.app.page, Panel::Timeline).added == ["onion"] && h.app.error.is_none());
}

#[test]
fn the_panels_with_rows_of_their_own_have_bars_of_parts() {
    let mut h = Harness::new();
    h.app.prefs.library_folders = vec![tempfile::tempdir().unwrap().keep()];
    for panel in [Panel::Log, Panel::Text, Panel::Brushes, Panel::Library, Panel::Pool, Panel::Storage, Panel::Substitution, Panel::Bin] {
        h.app.open_panel(panel);
        h.frame(vec![]);
        h.frame(vec![]);
        for part in panel.bar_parts() {
            assert!(bar::BarLayout::grip(&h.ctx, panel.title(), part.id).is_some(), "{} has {}", panel.title(), part.id);
        }
    }
    assert!(h.app.error.is_none());
}

#[test]
fn the_animate_switch_keys_a_first_move_and_off_takes_the_keys_along() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    let at = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).position[0];
    let checked = |h: &Harness| (commands::command("animate.toggle").unwrap().checked.unwrap())(&h.app);
    run(&mut h, "tool.transform");
    let step = 50.0 / f64::from(h.app.viewport.view.zoom);
    // On, as it is at first: a move of what has no keys is keyed where it is done, and a
    // move on another frame is a second key, so it goes from the one to the other.
    assert!(checked(&h));
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(350.0, 350.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label()), (vec![0], Some("Move Peg")));
    h.app.tools.frame = 10;
    h.drag_between(Pos2::new(350.0, 350.0), Pos2::new(400.0, 350.0));
    assert_eq!((keys(&h), &h.app.error), (vec![0, 10], &None));
    assert!((at(&h, 0) - step).abs() < 0.5 && (at(&h, 10) - 2.0 * step).abs() < 0.5, "{} {}", at(&h, 0), at(&h, 10));
    // Off, a move between the keys makes none: both keys go as far as the drag.
    run(&mut h, "animate.toggle");
    assert!(!checked(&h));
    h.app.tools.frame = 5;
    h.drag_between(Pos2::new(375.0, 350.0), Pos2::new(425.0, 350.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label(), &h.app.error), (vec![0, 10], Some("Move Peg"), &None));
    assert!((at(&h, 0) - 2.0 * step).abs() < 0.5 && (at(&h, 10) - 3.0 * step).abs() < 0.5, "{} {}", at(&h, 0), at(&h, 10));
}

#[test]
fn a_peg_is_keyed_moved_on_another_frame_and_its_keys_dragged_in_the_timeline() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    let at = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).position[0];
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);

    // With the Animate switch off, moving the peg on a later frame moves it on every
    // frame, and makes no key.
    run(&mut h, "tool.transform");
    assert!(h.app.prefs.animate, "it is on in a new window");
    run(&mut h, "animate.toggle");
    h.app.tools.frame = 10;
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(350.0, 350.0));
    let step = 50.0 / f64::from(h.app.viewport.view.zoom);
    assert!((at(&h, 0) - step).abs() < 0.5 && keys(&h).is_empty());

    // Keyed on the first frame, the same drag on frame 10 with the switch on makes a key
    // there.
    h.app.tools.frame = 0;
    assert!(enabled(&h, "key.add") && !enabled(&h, "key.remove"));
    run(&mut h, "key.add");
    assert!((keys(&h), enabled(&h, "key.add"), enabled(&h, "key.remove")) == (vec![0], false, true));
    h.app.tools.frame = 10;
    run(&mut h, "animate.toggle");
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(350.0, 350.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label(), &h.app.error), (vec![0, 10], Some("Move Peg"), &None));
    assert!((at(&h, 0) - step).abs() < 0.5 && (at(&h, 5) - 1.5 * step).abs() < 0.5 && (at(&h, 10) - 2.0 * step).abs() < 0.5, "it goes there over ten frames");

    // The keys are marks on the peg's row. Dragging one four frames along moves it.
    let mark = |h: &Harness, frame: u32| h.app.timeline.key_marks.iter().find(|(id, at, _)| (*id, *at) == (peg, frame)).expect("the key has a mark").2;
    let from = mark(&h, 10).center();
    h.drag_between(from, from + egui::vec2(64.0, 0.0));
    assert_eq!((keys(&h), h.app.session.history().undo_label()), (vec![0, 14], Some("Move Keyframe")));
    assert_eq!(h.app.tools.frame, 10, "dragging a key doesn't move the playhead");
    // Clicking one goes to its frame, and the keyframe keys step from one to the next.
    let on = mark(&h, 14).center();
    click(&mut h, on);
    assert_eq!((h.app.tools.frame, h.app.peg), (14, Some(peg)));
    run(&mut h, "key.previous");
    assert_eq!(h.app.tools.frame, 0);
    run(&mut h, "key.previous");
    run(&mut h, "key.next");
    assert_eq!(h.app.tools.frame, 14);

    // Held, the first key's pose stays until the next key.
    h.app.tools.frame = 0;
    run(&mut h, "key.hold");
    assert!((at(&h, 13) - step).abs() < 0.5 && (at(&h, 14) - 2.0 * step).abs() < 0.5);
    assert_eq!(h.app.session.history().undo_label(), Some("Set Keyframe Ease"));
    run(&mut h, "key.remove");
    assert_eq!((keys(&h), &h.app.error), (vec![14], &None));
}

#[test]
fn the_keyframe_keys_step_through_every_row_of_the_timeline_whatever_is_selected() {
    use timeline::Keyed;
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 24 }));
    let (shot, first) = (h.app.shot.unwrap(), h.app.layer.unwrap());
    let enabled = |h: &Harness| (commands::command("key.next").unwrap().enabled)(&h.app);
    assert!(!enabled(&h), "there is no keyframe");
    run(&mut h, "peg.addParent");
    let one = h.app.peg.unwrap();
    let bare = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0 })).unwrap()["id"].as_u64().unwrap());
    (h.app.layer, h.app.peg) = (Some(bare), None);
    run(&mut h, "peg.addParent");
    let two = h.app.peg.unwrap();
    for (peg, frame) in [(one, 2), (two, 6), (one, 10), (two, 14)] {
        h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": frame }));
    }
    let steps = |h: &mut Harness| {
        h.app.tools.frame = 0;
        h.frame(vec![]);
        assert!(enabled(h));
        let mut at = Vec::new();
        for id in ["key.next", "key.next", "key.next", "key.next", "key.next", "key.previous"] {
            run(h, id);
            at.push(h.app.tools.frame);
        }
        at
    };
    let all = [2, 6, 10, 14, 14, 10];
    // With a peg, the other's layer, or nothing in hand; with a keyframe or frames picked.
    assert_eq!(steps(&mut h), all);
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(first)), frame: 0 }]);
    assert_eq!(steps(&mut h), all);
    h.app.timeline.picked_keys = vec![(Keyed::Peg(two, None), 6)];
    assert_eq!(steps(&mut h), all);
    (h.app.layer, h.app.peg) = (None, None);
    h.app.picked.clear();
    assert_eq!(steps(&mut h), all);
    // Under a folded peg they are passed over, whether they are marked on its row or not.
    h.app.run("peg.setParent", json!({ "peg": two.0, "parent": one.0 }));
    h.app.run("peg.setFolded", json!({ "peg": one.0, "folded": true }));
    assert_eq!((steps(&mut h), &h.app.error), (vec![2, 10, 10, 10, 10, 2], &None));
    h.app.prefs.folded_keys = false;
    assert_eq!(steps(&mut h), [2, 10, 10, 10, 10, 2]);
    // The Storyboard timeline has rows for the boards and the camera alone: of these keys,
    // only the camera's are gone to.
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 4 }));
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 12 }));
    run(&mut h, "page.storyboard");
    assert_eq!((steps(&mut h), &h.app.error), (vec![4, 12, 12, 12, 12, 4], &None));
}

#[test]
fn dragging_along_the_ruler_moves_the_playhead_and_along_a_layer_picks_its_frames() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.frame(vec![]);
    // The peg's row is over the layer's. The handle of the drawing on frame 0 says where the
    // layer's cells are: sixteen points a frame.
    let handle = h.app.timeline.hold_handles[0].2;
    let cell = |frame: f32, row: f32| Pos2::new(handle.right() + 1.5 + 16.0 * (frame - 0.5), handle.center().y + 22.0 * row);
    let picked = |h: &Harness| h.app.timeline.frames.map(|picked| (picked.layer, picked.first, picked.last));

    // Pressed on the layer's row and dragged along it, and up across the peg's: the press
    // selects the layer and puts the playhead there, and the drag picks the layer's frames.
    h.drag_between(cell(3.0, 0.0), cell(7.0, -2.0));
    assert_eq!((h.app.tools.frame, h.app.layer, h.app.peg, picked(&h)), (3, Some(layer), None, Some((layer, 3, 7))));
    let mark = h.app.timeline.frames_mark.expect("the picked frames are marked");
    assert!((mark.left() - (cell(3.0, 0.0).x - 8.0)).abs() < 1.0 && (mark.width() - 5.0 * 16.0).abs() < 2.0, "{mark:?}");
    // Backwards picks as well.
    h.drag_between(cell(9.0, 0.0), cell(8.0, 0.0));
    assert_eq!((h.app.tools.frame, picked(&h)), (9, Some((layer, 8, 9))));
    // Pressed on the ruler and dragged down across both rows: the playhead goes along, and
    // nothing is selected or picked by it.
    h.drag_between(cell(7.0, -2.0), cell(2.0, 0.0));
    assert_eq!((h.app.tools.frame, h.app.layer, h.app.peg, picked(&h)), (2, Some(layer), None, Some((layer, 8, 9))));
    // Pressed on the peg's row and dragged down over the layer's: the peg, and it stays.
    // On a row of keyframes the drag pulls out the box that picks them, so the playhead
    // stays too.
    h.drag_between(cell(4.0, -1.0), cell(9.0, 0.0));
    assert_eq!((h.app.tools.frame, h.app.layer, h.app.peg), (2, None, Some(peg)));
    // A click still selects the row it is on, and picks the frame it is on alone; with
    // Shift, from the frame picked to the one clicked. On the ruler it lets them go.
    click(&mut h, cell(5.0, 0.0));
    assert_eq!((h.app.tools.frame, h.app.layer, h.app.peg, picked(&h)), (5, Some(layer), None, Some((layer, 5, 5))));
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let at = cell(8.0, 0.0);
    h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(at)]);
    h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: shift }]);
    h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: shift }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!(picked(&h), Some((layer, 5, 8)));
    click(&mut h, cell(5.0, -2.0));
    assert_eq!(picked(&h), None);
}

#[test]
fn a_box_over_several_rows_picks_their_frames_and_keys_which_move_and_copy_together() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let first = h.app.layer.unwrap();
    let second = LayerId(h.app.run_for("layer.new", json!({})).and_then(|made| made["id"].as_u64()).expect("a second layer"));
    for layer in [first, second] {
        for frame in [0, 1, 2] {
            h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
        }
    }
    h.app.layer = Some(first);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 1 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 2, "rotation": 30 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let cells_of = |h: &Harness, layer: LayerId| {
        let layer = h.app.session.project().shots[0].layer(layer).unwrap().clone();
        (0..8).map(|f| layer.drawing_at(f).map_or("-", |d| d.name.as_str())).collect::<Vec<_>>().join(" ")
    };
    let (a, b) = (cells_of(&h, first), cells_of(&h, second));
    assert_eq!((a.as_str(), b.as_str()), ("1 2 3 - - - - -", "1 2 3 - - - - -"));
    let row = |h: &Harness, layer: LayerId| h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (layer, 0)).unwrap().2;
    let key_row = h.app.timeline.key_marks.iter().find(|(of, _, _)| *of == peg).expect("the peg's keys").2.center().y;
    let handle = row(&h, first);
    let x = |frame: f32| handle.right() + 1.5 + 16.0 * (frame - 0.5);
    let ys = [row(&h, first).center().y, row(&h, second).center().y, key_row];
    let (top, bottom) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
    // Pulled out from frame 3 of the lowest of the three rows, where no key is, back to
    // frame 1 of the highest: both layers' frames 1 to 3, and the peg's keys there.
    h.drag_between(Pos2::new(x(3.0), bottom), Pos2::new(x(1.0), top));
    let mut layers = h.app.timeline.picked_layers();
    layers.sort();
    let mut both = vec![first, second];
    both.sort();
    let picked = h.app.timeline.frames.map(|picked| (picked.first, picked.last));
    assert_eq!((layers, picked, h.app.timeline.picked_keys.len()), (both, Some((1, 3)), 2), "{:?}", h.app.error);

    // Dragged three frames along from a picked frame: the frames of both and the keys go
    // with it, in one step.
    let steps = h.app.session.history().entries().len();
    let on = Pos2::new(x(1.0), row(&h, first).center().y);
    h.drag_between(on, on + egui::vec2(48.0, 0.0));
    let keys: Vec<u32> = h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect();
    let (a, b) = (cells_of(&h, first), cells_of(&h, second));
    // The holds they were leave no hole: the one before takes their frames.
    assert_eq!((a.as_str(), b.as_str(), keys, &h.app.error), ("1 1 1 - 2 3 - -", "1 1 1 - 2 3 - -", vec![4, 5], &None));
    assert_eq!(h.app.session.history().entries().len(), steps + 1);
    assert_eq!(h.app.timeline.frames.map(|picked| (picked.first, picked.last)), Some((4, 6)), "they stay picked where they went");

    // Copied, deleted from both, and pasted at the playhead on both again.
    run(&mut h, "edit.copy");
    run(&mut h, "edit.delete");
    let (a, b) = (cells_of(&h, first), cells_of(&h, second));
    assert_eq!((a.as_str(), b.as_str()), ("1 1 1 - - - - -", "1 1 1 - - - - -"));
    h.app.tools.frame = 1;
    run(&mut h, "edit.paste");
    let (a, b) = (cells_of(&h, first), cells_of(&h, second));
    // On drawing 1's hold, the first drawing takes its place from the playhead to its
    // end, and the rest is laid after it on the empty cells.
    assert_eq!((a.as_str(), b.as_str(), &h.app.error), ("1 2 2 3 - - - -", "1 2 2 3 - - - -", &None));
    assert_eq!((h.app.timeline.frames, h.app.timeline.picked_layers().len()), (None, 0), "nothing pasted is picked");
}

#[test]
fn a_box_scrolls_the_timeline_past_its_edge_and_with_alt_picks_keyframes_alone() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    for frame in [0, 1, 2] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    h.app.run("shot.setDuration", json!({ "frames": 200 }));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 1 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 150, "rotation": 30 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let mark = |h: &Harness, frame: u32| h.app.timeline.key_marks.iter().find(|(of, at, _)| (*of, *at) == (peg, frame)).expect("the key has a mark").2;
    let seen = h.app.timeline.rows_seen.expect("the rows are seen");
    assert!(mark(&h, 150).left() > seen.right(), "the last key is out of sight to the right");
    let layer_y = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (layer, 0)).unwrap().2.center().y;
    let x = |h: &Harness, frame: u32| mark(h, 1).center().x + 16.0 * (frame as f32 - 1.0);

    // A box with Alt over the layer's row and the peg's picks the key and none of the
    // frames.
    let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let (from, to) = (Pos2::new(x(&h, 2), layer_y), Pos2::new(x(&h, 0), mark(&h, 1).center().y));
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, alt)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    h.frame(vec![button(to, false, alt)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!(h.app.timeline.picked_keys.iter().map(|(_, frame)| *frame).collect::<Vec<_>>(), [1]);
    assert_eq!(h.app.timeline.frames, None, "with Alt, no frames");

    // Pulled from frame 3 of the layer's row up over the peg's and out past the right edge,
    // and held there: the cells scroll, and the box reaches the last key, which it picks.
    let from = Pos2::new(x(&h, 3), layer_y);
    let out = Pos2::new(seen.right() + 30.0, mark(&h, 1).center().y);
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, Modifiers::NONE)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (out - from) * (step as f32 / 10.0))]);
    }
    (0..150).for_each(|_| h.frame(vec![]));
    assert!(mark(&h, 150).center().x < out.x, "scrolled to it: {:?}", mark(&h, 150));
    h.frame(vec![button(out, false, Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!(h.app.timeline.picked_keys.iter().map(|(_, frame)| *frame).collect::<Vec<_>>(), [150]);
}

#[test]
fn motion_and_hold_set_the_keys_of_a_frame_picked_on_a_pegs_row_and_all_under_it_folded() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    run(&mut h, "peg.addParent");
    let inner = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let outer = h.app.peg.unwrap();
    for peg in [inner, outer] {
        for (frame, rotation) in [(0, 0.0), (10, 90.0), (20, 0.0)] {
            h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "rotation": rotation, "animate": true }));
        }
    }
    h.frame(vec![]);
    h.frame(vec![]);
    let out = |h: &Harness, peg: PegId, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().animation.interp_of(frame, None).unwrap().1;
    let handle = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (layer, 0)).unwrap().2;
    let x = |frame: u32| handle.right() + 1.5 + 16.0 * (frame as f32 - 0.5);
    let outer_y = |h: &Harness| h.app.timeline.names.iter().find(|(node, _)| *node == Node::Peg(outer)).expect("the peg's row").1.center().y;
    // Nothing picked, and the playhead on no key of the peg in hand: on the key before it.
    assert_eq!(h.app.keying(0).held, Some(false));
    // A frame between two keys on the opened peg's row, clicked where a line of the way's
    // timing chart is: its own key before it, alone.
    let at = Pos2::new(x(5), outer_y(&h));
    click(&mut h, at);
    assert_eq!(h.app.keying(5).held, Some(false), "{:?}", h.app.error);
    // The frame is marked on the peg's row, as a layer's picked frames are.
    let mark = h.app.timeline.group_marks.iter().find(|(of, _)| *of == outer.0).expect("the frame picked is marked").1;
    assert!((mark.center().x - x(5)).abs() < 2.0 && (mark.width() - 16.0).abs() < 2.0, "{mark:?}");
    run(&mut h, "key.holdUntilNext");
    assert_eq!((out(&h, outer, 0), out(&h, outer, 10), out(&h, inner, 0), &h.app.error), (Interp::Hold, Interp::Linear, Interp::Linear, &None));
    assert_eq!(h.app.keying(5).held, Some(true));
    assert_eq!(h.app.session.history().undo_label(), Some("Hold Keyframes"));
    // Folded, its row stands for all under it, and frames across a key take both ways.
    h.app.run("peg.setFolded", json!({ "peg": outer.0, "folded": true }));
    (0..30).for_each(|_| h.frame(vec![]));
    let at = Pos2::new(x(5), outer_y(&h));
    click(&mut h, at);
    (0..30).for_each(|_| h.frame(vec![]));
    let to = Pos2::new(x(12), outer_y(&h));
    held_click(&mut h, Modifiers::SHIFT, to);
    (0..30).for_each(|_| h.frame(vec![]));
    run(&mut h, "key.holdUntilNext");
    let all = |h: &Harness| [out(h, outer, 0), out(h, outer, 10), out(h, inner, 0), out(h, inner, 10)];
    assert_eq!((all(&h), &h.app.error), ([Interp::Hold; 4], &None));
    run(&mut h, "key.motion");
    assert_eq!((all(&h), &h.app.error), ([Interp::Linear; 4], &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Motion Keyframes"));
}

#[test]
fn a_frame_picked_on_a_folded_pegs_row_dragged_elsewhere_keys_all_under_it_there() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    run(&mut h, "peg.addParent");
    let inner = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let outer = h.app.peg.unwrap();
    for (peg, turn) in [(inner, 100.0), (outer, 50.0)] {
        for (frame, rotation) in [(0, 0.0), (10, turn)] {
            h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "rotation": rotation, "animate": true }));
        }
    }
    (0..3).for_each(|_| h.frame(vec![]));
    let handle = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (layer, 0)).unwrap().2;
    h.app.run("peg.setFolded", json!({ "peg": outer.0, "folded": true }));
    (0..30).for_each(|_| h.frame(vec![]));
    let peg = |h: &Harness, peg: PegId| h.app.session.project().shots[0].peg(peg).unwrap().clone();
    let frames = |h: &Harness, of: PegId| peg(h, of).animation.rotation.keys().iter().map(|key| key.frame).collect::<Vec<_>>();
    let x = |frame: u32| handle.right() + 1.5 + 16.0 * (frame as f32 - 0.5);
    let y = h.app.timeline.names.iter().find(|(node, _)| *node == Node::Peg(outer)).expect("the peg's row").1.center().y;
    // Frame 5 picked by a plain click, and dragged to 8, where a line of the chart is.
    click(&mut h, Pos2::new(x(5), y));
    (0..30).for_each(|_| h.frame(vec![]));
    h.drag_between(Pos2::new(x(5), y), Pos2::new(x(8), y));
    (0..3).for_each(|_| h.frame(vec![]));
    assert_eq!((frames(&h, outer), frames(&h, inner), &h.app.error), (vec![0, 8, 10], vec![0, 8, 10], &None));
    assert_eq!((peg(&h, outer).transform_at(8).rotation, peg(&h, inner).transform_at(8).rotation), (25.0, 50.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Key from Other Frames"));
    // The frame picked went with it.
    let mark = h.app.timeline.group_marks.iter().find(|(of, _)| *of == outer.0).expect("the frame picked is marked").1;
    assert!((mark.center().x - x(8)).abs() < 2.0, "{mark:?}");
}

#[test]
fn add_key_keys_every_layer_and_peg_picked_with_the_one_in_hand() {
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let one = h.app.peg.unwrap();
    let second = LayerId(h.app.run_for("layer.new", json!({})).and_then(|made| made["id"].as_u64()).expect("a second layer"));
    h.app.layer = Some(second);
    h.app.peg = None;
    run(&mut h, "peg.addParent");
    let two = h.app.peg.unwrap();
    // The first layer picked with the second's peg: its peg is keyed, and the other.
    (h.app.peg, h.app.layer) = (Some(two), Some(first));
    h.app.picked = [first.0, two.0].into_iter().collect();
    h.app.tools.frame = 3;
    let keyed = |h: &Harness, peg: PegId| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().contains(&3);
    run(&mut h, "key.add");
    assert_eq!((keyed(&h, one), keyed(&h, two), &h.app.error), (true, true, &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Add Keyframes"));
    run(&mut h, "key.remove");
    assert_eq!((keyed(&h, one), keyed(&h, two), &h.app.error), (false, false, &None));
}

#[test]
fn a_groups_row_picks_the_frames_of_its_layers_and_its_keyframes_to_copy_together() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let first = h.app.layer.unwrap();
    let second = LayerId(h.app.run_for("layer.new", json!({})).and_then(|made| made["id"].as_u64()).expect("a second layer"));
    for layer in [first, second] {
        for frame in [0, 1, 2] {
            h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
        }
    }
    h.app.layer = Some(first);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 1 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 2, "rotation": 30 }));
    let made = h.app.run_for("group.new", json!({ "nodes": [first.0, second.0, peg.0] })).expect("a group");
    let group = iskra_model::GroupId(made["id"].as_u64().expect("its id"));
    h.frame(vec![]);
    h.frame(vec![]);
    let cells_of = |h: &Harness, layer: LayerId| {
        let layer = h.app.session.project().shots[0].layer(layer).unwrap().clone();
        (0..8).map(|f| layer.drawing_at(f).map_or("-", |d| d.name.as_str())).collect::<Vec<_>>().join(" ")
    };
    let keys = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<u32>>();
    let picked = |h: &Harness| {
        let mut layers = h.app.timeline.picked_layers();
        layers.sort();
        let frames = h.app.timeline.frames.map(|picked| (picked.first, picked.last));
        let keys: Vec<u32> = h.app.timeline.picked_keys.iter().map(|(_, frame)| *frame).collect();
        (layers, frames, keys)
    };
    let mut both = vec![first, second];
    both.sort();
    let handle = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (first, 0)).unwrap().2;
    let x = |_: &Harness, frame: u32| handle.right() + 1.5 + 16.0 * (frame as f32 - 0.5);
    let group_y = |h: &Harness| h.app.timeline.group_names.iter().find(|(of, _)| *of == group).expect("the group's row").1.center().y;
    let cmd_click = |h: &mut Harness, pos: Pos2| {
        held_click(h, Modifiers::COMMAND, pos);
        (0..30).for_each(|_| h.frame(vec![]));
    };

    // A plain click on the group's row picks nothing: it has no track of its own.
    let at = Pos2::new(x(&h, 1), group_y(&h));
    click(&mut h, at);
    assert_eq!(picked(&h), (vec![], None, vec![]), "{:?}", h.app.error);
    (0..30).for_each(|_| h.frame(vec![]));
    // With Alt, the keys there of what is in it, and no frames.
    held_click(&mut h, Modifiers::ALT, at);
    assert_eq!(picked(&h), (vec![], None, vec![1]));
    (0..30).for_each(|_| h.frame(vec![]));
    // With Cmd, that frame of both its layers, and its peg's key there; with Shift too,
    // on to the next.
    cmd_click(&mut h, at);
    assert_eq!(picked(&h), (both.clone(), Some((1, 1)), vec![1]), "{:?}", h.app.error);
    let at = Pos2::new(x(&h, 2), group_y(&h));
    held_click(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, at);
    (0..30).for_each(|_| h.frame(vec![]));
    assert_eq!(picked(&h), (both.clone(), Some((1, 2)), vec![1, 2]));
    assert!((commands::command("edit.copyKeyframes").unwrap().enabled)(&h.app));

    // Copied, and pasted on frame 4: the frames of both and the keys, in one step.
    run(&mut h, "edit.copy");
    h.app.tools.frame = 4;
    let steps = h.app.session.history().entries().len();
    run(&mut h, "edit.paste");
    let (a, b) = (cells_of(&h, first), cells_of(&h, second));
    assert_eq!((a.as_str(), b.as_str(), keys(&h), &h.app.error), ("1 2 3 - 2 3 - -", "1 2 3 - 2 3 - -", vec![1, 2, 4, 5], &None));
    assert_eq!(h.app.session.history().entries().len(), steps + 1);

    // Folded, its row with Cmd still picks them all; Copy Keyframes Only takes the keys alone.
    h.app.run("group.set", json!({ "group": group.0, "rowsFolded": true }));
    h.frame(vec![]);
    h.frame(vec![]);
    let at = Pos2::new(x(&h, 1), group_y(&h));
    cmd_click(&mut h, at);
    assert_eq!(picked(&h), (both, Some((1, 1)), vec![1]));
    // Its row marks the frame picked, as a layer's would.
    let mark = h.app.timeline.group_marks.iter().find(|(of, _)| *of == group.0).expect("the folded row marks the frames picked").1;
    assert!((mark.center().x - x(&h, 1)).abs() < 2.0 && (mark.width() - 16.0).abs() < 2.0, "{mark:?}");
    run(&mut h, "edit.copyKeyframes");
    assert!(h.app.clipboard.frames.is_none() && h.app.clipboard.keys.is_some());

    // On a frame with no keyframe, Copy Frames Only is there, and Keyframes Only is not.
    let at = Pos2::new(x(&h, 3), group_y(&h));
    cmd_click(&mut h, at);
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    assert_eq!((picked(&h).2.len(), enabled(&h, "edit.copyFrames"), enabled(&h, "edit.copyKeyframes")), (0, true, false));
    // Dragged from the folded row's mark, the frames of both layers go along.
    let from = Pos2::new(x(&h, 3), group_y(&h));
    h.drag_between(from, from + egui::vec2(32.0, 0.0));
    assert_eq!(h.app.timeline.frames.map(|picked| (picked.first, picked.last)), Some((5, 5)), "{:?}", h.app.error);
}

#[test]
fn a_pegs_row_picks_its_own_keys_and_with_cmd_or_alt_what_is_under_it() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let first = h.app.layer.unwrap();
    let second = LayerId(h.app.run_for("layer.new", json!({})).and_then(|made| made["id"].as_u64()).expect("a second layer"));
    for layer in [first, second] {
        for frame in [0, 1, 2] {
            h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
        }
    }
    h.app.layer = Some(first);
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("layer.setParent", json!({ "layer": second.0, "parent": peg.0 }));
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 1 }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 2, "rotation": 30 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let handle = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (first, 0)).unwrap().2;
    let x = |frame: u32| handle.right() + 1.5 + 16.0 * (frame as f32 - 0.5);
    let peg_y = h.app.timeline.key_marks.iter().find(|(of, ..)| *of == peg).expect("the peg's keys").2.center().y;
    let picked = |h: &Harness| {
        let mut layers = h.app.timeline.picked_layers();
        layers.sort();
        let frames = h.app.timeline.frames.map(|picked| (picked.first, picked.last));
        let keys: Vec<u32> = h.app.timeline.picked_keys.iter().map(|(_, frame)| *frame).collect();
        (layers, frames, keys)
    };
    let mut both = vec![first, second];
    both.sort();

    // Open: a click on the peg's row picks its own key there, and no frames; with Cmd, on
    // a frame with no key, that frame of both layers under it, and its row marks them.
    click(&mut h, Pos2::new(x(2), peg_y));
    assert_eq!(picked(&h), (vec![], None, vec![2]), "{:?}", h.app.error);
    (0..30).for_each(|_| h.frame(vec![]));
    held_click(&mut h, Modifiers::COMMAND, Pos2::new(x(3), peg_y));
    assert_eq!(picked(&h), (both.clone(), Some((3, 3)), vec![]), "{:?}", h.app.error);
    assert!(h.app.timeline.group_marks.iter().any(|(of, _)| *of == peg.0), "the peg's row marks them");

    // Folded: a box along its row picks its own keys there, and no frames under it.
    h.app.run("peg.setFolded", json!({ "peg": peg.0, "folded": true }));
    h.frame(vec![]);
    h.frame(vec![]);
    let peg_y = h.app.timeline.peg_arrows.iter().find(|(of, _)| *of == peg).expect("the peg's row").1.center().y;
    // (From a frame not picked: from one that is, the drag would move them.)
    h.drag_between(Pos2::new(x(4), peg_y), Pos2::new(x(1), peg_y));
    assert_eq!(picked(&h), (vec![], None, vec![1, 2]));
    // With Alt, the keys of all under it as well, and no frames.
    let bones = json!([{ "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": second.0, "origin": [0, 0], "bones": bones })).unwrap();
    let bones = iskra_model::DeformerId(made["id"].as_u64().unwrap());
    h.app.run("deformer.setKey", json!({ "deformer": bones.0, "frame": 3 }));
    h.frame(vec![]);
    h.frame(vec![]);
    held_drag(&mut h, Modifiers { alt: true, ..Modifiers::NONE }, Pos2::new(x(4), peg_y), Pos2::new(x(1), peg_y));
    assert_eq!(picked(&h), (vec![], None, vec![1, 2, 3]), "the bones' key on 3 too");
    // With Cmd, the frames under it, and the keys of all under it.
    h.app.session.undo();
    h.frame(vec![]);
    h.frame(vec![]);
    held_drag(&mut h, Modifiers::COMMAND, Pos2::new(x(4), peg_y), Pos2::new(x(1), peg_y));
    assert_eq!(picked(&h), (both, Some((1, 4)), vec![1, 2]));
    assert!(h.app.timeline.group_marks.iter().any(|(of, _)| *of == peg.0));
    // Copied and pasted on frame 6: the frames of both and the keys, in one step.
    run(&mut h, "edit.copy");
    h.app.tools.frame = 6;
    run(&mut h, "edit.paste");
    let keys: Vec<u32> = h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect();
    assert_eq!((keys, &h.app.error), (vec![1, 2, 6, 7], &None));
}

#[test]
fn frames_and_keyframes_copied_in_one_shot_are_pasted_in_another_by_name() {
    use crate::timeline::Keyed;
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    for frame in [0, 1] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 1, "rotation": 20.0, "animate": true }));
    let first = h.app.shot.unwrap();
    let second = ShotId(h.app.run_for("shot.duplicate", json!({ "shot": first.0 })).unwrap()["id"].as_u64().unwrap());
    let into = h.app.session.project().shot(second).unwrap().clone();
    let (its_layer, its_peg) = (into.layers[0].id, into.pegs.iter().find(|of| of.name == h.app.shot().unwrap().peg(peg).unwrap().name).unwrap().id);

    // Both frames and the key on 1 picked, and copied.
    h.frame(vec![]);
    h.app.timeline.pick_frames(Some(timeline::Frames { layer, first: 0, last: 1 }), Vec::new());
    h.app.timeline.picked_keys = vec![(Keyed::Peg(peg, None), 1)];
    run(&mut h, "edit.copy");
    // Pasted on frame 10 of the other shot.
    h.app.switch_shot(second);
    h.frame(vec![]);
    h.app.tools.frame = 10;
    run(&mut h, "edit.paste");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Paste from Another Shot"), &None));
    let into = h.app.session.project().shot(second).unwrap().clone();
    let laid = into.layer(its_layer).unwrap();
    assert!(laid.drawing_at(10).is_some() && laid.drawing_at(11).is_some(), "both frames on its layer of the same name");
    assert_eq!(into.peg(its_peg).unwrap().transform_at(11).rotation, 20.0, "the key on 1 is on 11");
    assert_eq!((h.app.timeline.frames, h.app.timeline.picked_keys.len()), (None, 0), "nothing pasted is picked");
    // In the shot they came from, a paste lays them on the same layer, as before.
    h.app.switch_shot(first);
    h.frame(vec![]);
    h.app.tools.frame = 5;
    run(&mut h, "edit.paste");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Paste Frames and Keyframes"), &None));
}

#[test]
fn frames_picked_on_a_layers_row_are_moved_copied_pasted_and_deleted() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    for frame in [0, 1, 2] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    h.frame(vec![]);
    assert_eq!(cells(&h, 10), "1 2 3 - - - - - - -");
    let handle = h.app.timeline.hold_handles.iter().find(|(_, start, _)| *start == 0).unwrap().2;
    let cell = |frame: f32| Pos2::new(handle.right() + 1.5 + 16.0 * (frame - 0.5), handle.center().y);
    let picked = |h: &Harness| h.app.timeline.frames.map(|picked| (picked.first, picked.last));
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    assert!(!enabled(&h, "edit.copy") && !enabled(&h, "edit.delete"));

    // Two frames are picked by a drag, and dragged four frames along by a second: what
    // they showed goes with them, the hold before taking their frames, in one step. The
    // playhead stays.
    h.drag_between(cell(1.0), cell(2.0));
    assert_eq!((picked(&h), h.app.tools.frame), (Some((1, 2)), 1));
    let steps = h.app.session.history().entries().len();
    h.drag_between(cell(2.0), cell(6.0));
    assert_eq!((cells(&h, 10).as_str(), picked(&h), h.app.tools.frame, &h.app.error), ("1 1 1 - - 2 3 - - -", Some((5, 6)), 1, &None));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label()), (steps + 1, Some("Move Frames")));
    // They can't be dragged off the front of the shot.
    h.drag_between(cell(5.0), cell(5.0) - egui::vec2(200.0, 0.0));
    assert_eq!((cells(&h, 10).as_str(), picked(&h)), ("2 3 1 - - - - - - -", Some((0, 1))));
    h.app.session.undo();
    h.frame(vec![]);
    h.app.timeline.frames = Some(timeline::Frames { layer, first: 5, last: 6 });

    // Copied, and pasted at the playhead: nothing is picked then.
    assert!(enabled(&h, "edit.copy"));
    run(&mut h, "edit.copy");
    h.app.tools.frame = 8;
    run(&mut h, "edit.paste");
    assert_eq!((cells(&h, 10).as_str(), picked(&h), h.app.session.history().undo_label()), ("1 1 1 - - 2 3 - 2 3", None, Some("Paste Frames")));
    h.app.timeline.frames = Some(timeline::Frames { layer, first: 8, last: 9 });
    // Cut, they leave empty cells, and are pasted elsewhere.
    run(&mut h, "edit.cut");
    assert_eq!(cells(&h, 10), "1 1 1 - - 2 3 - - -");
    h.app.tools.frame = 3;
    run(&mut h, "edit.paste");
    assert_eq!((cells(&h, 10).as_str(), picked(&h)), ("1 1 1 2 3 2 3 - - -", None));
    h.app.timeline.frames = Some(timeline::Frames { layer, first: 3, last: 4 });
    // Deleted by the key, they are empty cells; Escape lets them go.
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((cells(&h, 10).as_str(), picked(&h), &h.app.error), ("1 1 1 - - 2 3 - - -", Some((3, 4)), &None));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(picked(&h), None);
    // On another layer there are none of these drawings: the paste says so.
    run(&mut h, "layer.new");
    h.app.clipboard.frames = h.app.clipboard.frames.take().map(|copied| copied.into_iter().map(|(_, cells)| (h.app.layer.unwrap(), cells)).collect());
    run(&mut h, "edit.paste");
    assert!(h.app.error.as_deref().is_some_and(|error| error.contains("the layer they were copied from")), "{:?}", h.app.error);
}

#[test]
fn a_pegs_row_folds_what_it_carries_away() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.new", json!({}));
    h.frame(vec![]);
    let rows = |h: &Harness| h.app.timeline.names.iter().map(|(node, _)| *node).collect::<Vec<_>>();
    assert_eq!(rows(&h).len(), 3);
    // Only the peg that carries something has the arrow. A click on it puts the layer's
    // row away, and another brings it back.
    let [(folds, arrow)] = h.app.timeline.peg_arrows[..] else { panic!("one arrow: {:?}", h.app.timeline.peg_arrows) };
    assert_eq!(folds, peg);
    click(&mut h, arrow.center());
    assert!(!rows(&h).contains(&Node::Layer(layer)) && rows(&h).len() == 2 && h.app.error.is_none(), "{:?}", rows(&h));
    assert!(h.app.timeline.hold_handles.is_empty() || h.app.timeline.hold_handles.iter().all(|(of, ..)| *of != layer));
    let arrow = h.app.timeline.peg_arrows[0].1;
    click(&mut h, arrow.center());
    assert_eq!(rows(&h).len(), 3);
}

#[test]
fn the_eye_on_a_row_of_bones_switches_them_off_and_on() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.drag();
    let bones = json!([{ "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }]);
    h.frame(vec![]);
    let off = |h: &Harness| h.app.session.project().shots[0].deformer(iskra_model::DeformerId(made)).unwrap().off;
    for now_off in [true, false] {
        let at = h.app.timeline.eyes.iter().find(|(of, _)| *of == made).expect("the bones' row has its eye").1.center();
        click(&mut h, at);
        h.frame(vec![]);
        assert_eq!((off(&h), &h.app.error), (now_off, &None));
    }
}

#[test]
fn a_rows_eye_hides_a_layer_or_all_that_a_peg_carries_or_a_group_has_in_it() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("group.new", json!({ "nodes": [peg.0] }));
    let group = h.app.session.project().shots[0].groups[0].id;
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }]);
    h.frame(vec![]);
    let eye = |h: &Harness, id: u64| h.app.timeline.eyes.iter().find(|(of, _)| *of == id).unwrap_or_else(|| panic!("no eye of {id}")).1.center();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let steps = |h: &Harness| h.app.session.history().entries().len();
    assert!(h.app.viewport.tiles_shown() > 0);
    // Each hides the layer: its own row, the peg that carries it, the group the peg is in.
    for id in [layer.0, peg.0, group.0] {
        let at = eye(&h, id);
        click(&mut h, at);
        h.frame(vec![]);
        assert!(shot(&h).hidden.contains(&id) && shot(&h).hides(layer) && h.app.error.is_none(), "{id}: {:?}", h.app.error);
        assert_eq!((h.app.viewport.tiles_shown(), iskra_eval::evaluate(&shot(&h), 0).layers.len()), (0, 0), "{id}");
        // Hidden, the pen leaves it alone.
        let before = steps(&h);
        h.drag();
        assert_eq!(steps(&h), before, "{id}");
        let at = eye(&h, id);
        click(&mut h, at);
        h.frame(vec![]);
        assert!(shot(&h).hidden.is_empty() && h.app.viewport.tiles_shown() > 0, "{id}");
    }
}

#[test]
fn a_rows_lock_keeps_a_layer_or_all_that_a_peg_carries_or_a_group_has_in_it_from_the_pen_and_the_pick() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("group.new", json!({ "nodes": [peg.0] }));
    let group = h.app.session.project().shots[0].groups[0].id;
    let other = LayerId(h.app.run_for("layer.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    let select = |h: &mut Harness, layer: LayerId| {
        h.app.timeline_actions(&h.ctx.clone(), vec![Action::Select { node: Some(Node::Layer(layer)), frame: 0 }]);
        h.frame(vec![]);
    };
    select(&mut h, layer);
    let lock = |h: &Harness, id: u64| h.app.timeline.row_locks.iter().find(|(of, _)| *of == id).unwrap_or_else(|| panic!("no lock of {id}")).1.center();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let steps = |h: &Harness| h.app.session.history().entries().len();
    // Each locks the layer: its own row, the peg that carries it, the group the peg is in.
    for id in [layer.0, peg.0, group.0] {
        let at = lock(&h, id);
        click(&mut h, at);
        h.frame(vec![]);
        assert!(shot(&h).locked.contains(&id) && shot(&h).locks(layer) && !shot(&h).locks(other), "{id}: {:?}", h.app.error);
        assert_eq!(h.app.session.history().undo_label(), Some("Lock or Unlock Row"));
        // Still seen, and rendered.
        assert!(h.app.viewport.tiles_shown() > 0 && iskra_eval::evaluate(&shot(&h), 0).layers.len() == 2, "{id}");
        // Locked, the pen leaves it alone, and says why.
        let before = steps(&h);
        h.drag();
        assert_eq!(steps(&h), before, "{id}");
        assert!(h.app.viewport.input.locked.is_some_and(|why| why.contains("locked")), "{id}: {:?}", h.app.viewport.input.locked);
        // Nor is it picked by a click on its drawing from the other layer.
        select(&mut h, other);
        h.app.tools.tool = Tool::Transform;
        click(&mut h, Pos2::new(500.0, 350.0));
        assert_eq!(h.app.layer, None, "{id}: the click is on nothing");
        select(&mut h, layer);
        let at = lock(&h, id);
        click(&mut h, at);
        h.frame(vec![]);
        assert!(shot(&h).locked.is_empty(), "{id}");
        click(&mut h, Pos2::new(500.0, 350.0));
        assert_eq!(h.app.layer, Some(layer), "{id}: unlocked, a click picks it");
        h.app.tools.tool = Tool::Brush;
        h.frame(vec![]);
    }
}

/// Locked, a layer or a peg is changed by no tool and no command, and nothing of it is picked
/// on the timeline.
#[test]
fn what_is_locked_is_not_picked_on_the_timeline_nor_changed_by_any_tool() {
    use timeline::Row;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    for frame in [0, 4] {
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "position": [frame * 5, 0], "animate": true }));
    }
    h.app.run("group.new", json!({ "nodes": [peg.0, layer.0] }));
    let group = h.app.session.project().shots[0].groups[0].id;
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let ctx = h.ctx.clone();
    let node = |h: &mut Harness, node: Node| {
        h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(node), frame: 0 }]);
        h.frame(vec![]);
    };
    h.frame(vec![]);
    // The cell of a frame on a row, below the diamonds, by the row's lane.
    let cell = |h: &Harness, row: Row, frame: u32| {
        let at = timeline::rows_of(&shot(h)).iter().position(|other| *other == row).unwrap();
        let mark = h.app.timeline.key_marks.iter().find(|(of, at, _)| *of == peg && *at == 0).unwrap().2;
        let peg_at = timeline::rows_of(&shot(h)).iter().position(|other| *other == Row::Node(Node::Peg(peg))).unwrap();
        mark.center() + egui::vec2(mark.width() * frame as f32, mark.height() * (at as f32 - peg_at as f32))
    };
    let held = |h: &mut Harness, at: Pos2, modifiers: Modifiers| {
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(at)]);
        for pressed in [true, false] {
            h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers }]);
        }
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    let picked = |h: &Harness| (h.app.timeline.picked_layers().len(), h.app.timeline.picked_keys.len());
    for modifiers in [Modifiers::COMMAND, Modifiers::ALT] {
        let at = cell(&h, Row::Group(group), 4);
        held(&mut h, at, modifiers);
        assert_eq!(picked(&h).1, 1, "unlocked, {modifiers:?} on the group's row picks the peg's key");
    }
    let at = cell(&h, Row::Group(group), 4);
    held(&mut h, at, Modifiers::COMMAND);
    assert_eq!(picked(&h), (1, 1));
    // Locked with them picked, they are let go of.
    h.app.run("shot.setLocked", json!({ "node": peg.0, "locked": true }));
    h.frame(vec![]);
    assert_eq!(picked(&h), (0, 0));
    for modifiers in [Modifiers::NONE, Modifiers::COMMAND, Modifiers::ALT, Modifiers::SHIFT] {
        for row in [Row::Group(group), Row::Node(Node::Peg(peg)), Row::Node(Node::Layer(layer))] {
            let at = cell(&h, row, 4);
            held(&mut h, at, modifiers);
            assert_eq!(picked(&h), (0, 0), "{modifiers:?} on {row:?}");
        }
        // A box over all of them.
        let (from, to) = (cell(&h, Row::Group(group), 7), cell(&h, Row::Node(Node::Layer(layer)), 0));
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
        h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers }]);
        h.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        h.frame(vec![Event::PointerMoved(to)]);
        h.frame(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers }]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        assert_eq!(picked(&h), (0, 0), "a box with {modifiers:?}");
    }
    // The layer alone locked, or its peg: selected by either row, the Transform tool moves
    // nothing, nor do Properties and the commands.
    h.app.run("shot.setLocked", json!({ "node": peg.0, "locked": false }));
    for (locked, rows) in [(layer.0, vec![Node::Layer(layer)]), (peg.0, vec![Node::Layer(layer), Node::Peg(peg)])] {
        h.app.run("shot.setLocked", json!({ "node": locked, "locked": true }));
        let steps = h.app.session.history().entries().len();
        for row in rows {
            h.app.tools.tool = Tool::Transform;
            node(&mut h, row);
            h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(560.0, 380.0));
            node(&mut h, row);
            if let (Node::Peg(_), Some(field)) = (row, h.app.properties.drawn.fields.first().copied()) {
                h.drag_between(field.center(), field.center() + egui::vec2(60.0, 0.0));
            }
            run(&mut h, "peg.reset");
            run(&mut h, "key.all");
        }
        h.app.run("drawing.clear", json!({ "layer": layer.0, "frame": 0 }));
        h.app.run("layer.delete", json!({ "layer": layer.0 }));
        assert!(h.app.error.as_ref().is_some_and(|why| why.contains("is locked")), "{:?}", h.app.error);
        assert_eq!(h.app.session.history().entries().len(), steps, "{:?}", h.app.session.history().undo_label());
        h.app.run("shot.setLocked", json!({ "node": locked, "locked": false }));
    }
    // Unlocked, the same drag changes the peg: it is a handle of its box that it takes.
    h.app.tools.tool = Tool::Transform;
    node(&mut h, Node::Layer(layer));
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(560.0, 380.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Scale Peg"));
}

#[test]
fn key_all_keys_the_tree_of_what_is_selected_or_all_of_the_shot() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let inner = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let outer = h.app.peg.unwrap();
    let bones = json!([{ "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": layer.0, "origin": [-100, 0], "bones": bones }));
    let other = LayerId(h.app.run_for("layer.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    (h.app.layer, h.app.peg) = (Some(other), None);
    run(&mut h, "peg.addParent");
    let aside = h.app.peg.unwrap();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let keyed = |h: &Harness, peg: PegId| shot(h).peg(peg).unwrap().animation.key_frames().contains(&5);
    let bones_keyed = |h: &Harness| shot(h).deformers[0].key_frames().contains(&5);
    // The outer peg selected: it, the peg it carries and the bones of the layer under
    // that are keyed, in one step; the peg aside is not.
    (h.app.layer, h.app.peg, h.app.tools.frame) = (None, Some(outer), 5);
    h.frame(vec![]);
    let button = h.app.timeline.key_all_button.expect("the Animate part has Key All");
    click(&mut h, button.center());
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Key All"), &None));
    assert!(keyed(&h, outer) && keyed(&h, inner) && bones_keyed(&h) && !keyed(&h, aside));
    // With nothing selected, all of the shot.
    h.app.session.undo();
    (h.app.layer, h.app.peg) = (None, None);
    run(&mut h, "key.all");
    assert!(keyed(&h, outer) && keyed(&h, inner) && bones_keyed(&h) && keyed(&h, aside));
}

#[test]
fn animation_is_cleaned_up_of_the_selection_or_of_the_whole_shot() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let first = h.app.peg.unwrap();
    let other = LayerId(h.app.run_for("layer.new", json!({ "name": "Other" })).unwrap()["id"].as_u64().unwrap());
    (h.app.layer, h.app.peg) = (Some(other), None);
    run(&mut h, "peg.addParent");
    let second = h.app.peg.unwrap();
    // Each keyed on 0, 5 and 10 and never moved.
    for peg in [first, second] {
        for frame in [0, 5, 10] {
            h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": frame }));
        }
    }
    let frames = |h: &Harness, peg: PegId| h.app.session.project().shots[0].peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>();
    // The first selected: its keys after the first go, the other's stay.
    (h.app.layer, h.app.peg) = (None, Some(first));
    run(&mut h, "key.cleanUp");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Clean Up Animation"), &None));
    assert_eq!((frames(&h, first), frames(&h, second)), (vec![0], vec![0, 5, 10]));
    // Of the whole shot, the other's too.
    run(&mut h, "key.cleanUpShot");
    assert_eq!(frames(&h, second), [0]);
}

#[test]
fn a_folded_row_marks_the_frames_that_have_something_on_the_rows_it_puts_away() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let inner = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let outer = h.app.peg.unwrap();
    // A drawing on frames 2 and 9, which are no keyframes; a key of the peg between on
    // frame 5, and one of the outer peg's own on 20.
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 2 }));
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 9 }));
    h.app.run("peg.setKey", json!({ "peg": inner.0, "frame": 5 }));
    h.app.run("peg.setKey", json!({ "peg": outer.0, "frame": 20 }));
    h.frame(vec![]);
    assert!(h.app.timeline.put_away_marks.is_empty() && h.app.error.is_none(), "open, a peg's row has no marks: {:?}", h.app.error);
    // Folded, the outer peg's row marks what is under it, and not its own key.
    h.app.run("peg.setFolded", json!({ "peg": outer.0, "folded": true }));
    h.frame(vec![]);
    assert_eq!(h.app.timeline.put_away_marks, [(outer.0, 5)]);
    // The inner one folded alone carries a layer with drawings and no keyframes: no marks.
    // A folded group of the inner peg marks the peg's key.
    h.app.run("peg.setFolded", json!({ "peg": outer.0, "folded": false }));
    h.app.run("peg.setFolded", json!({ "peg": inner.0, "folded": true }));
    h.frame(vec![]);
    assert!(h.app.timeline.put_away_marks.is_empty(), "{:?}", h.app.timeline.put_away_marks);
    h.app.run("peg.setFolded", json!({ "peg": inner.0, "folded": false }));
    h.app.run("group.new", json!({ "nodes": [inner.0] }));
    let group = h.app.session.project().shots[0].groups[0].id;
    h.app.run("group.set", json!({ "group": group.0, "rowsFolded": true }));
    h.frame(vec![]);
    assert_eq!((&h.app.timeline.put_away_marks[..], &h.app.error), (&[(group.0, 5)][..], &None));
    // Off in Settings ▸ Interface, the folded row marks none.
    h.app.prefs.folded_keys = false;
    h.frame(vec![]);
    assert!(h.app.timeline.put_away_marks.is_empty(), "{:?}", h.app.timeline.put_away_marks);
}

#[test]
fn the_timelines_rows_scroll_up_and_down_under_a_ruler_that_stays() {
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": h.app.layer.unwrap().0, "frame": 0 }));
    h.app.run("shot.setMarker", json!({ "shot": shot.0, "frame": 3 }));
    for _ in 0..40 {
        h.app.run("layer.new", json!({ "shot": shot.0 }));
    }
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    let names = |h: &Harness| h.app.timeline.names.clone();
    let name_of = |h: &Harness, node: Node| names(h).iter().find(|(of, _)| *of == node).unwrap().1;
    let (first, last) = (names(&h)[0], names(&h)[40]);
    let seen = h.app.timeline.rows_seen.unwrap();
    let (marker, handle) = (h.app.timeline.markers[0].1, h.app.timeline.hold_handles[0]);
    // More rows than the panel is high: the last is below what is seen.
    assert!(seen.contains(first.1.center()) && last.1.top() > seen.bottom(), "{seen:?} {first:?} {last:?}");
    // The wheel over the cells takes the names and the cells up together. The ruler stays.
    let wheel = |h: &mut Harness, at: Pos2| {
        let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -110.0));
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
        for _ in 0..40 {
            h.frame(vec![]);
        }
    };
    wheel(&mut h, Pos2::new(seen.left() + 250.0, seen.center().y));
    let by = first.1.top() - names(&h)[0].1.top();
    let handle_by = handle.2.top() - h.app.timeline.hold_handles.iter().find(|(layer, ..)| *layer == handle.0).unwrap().2.top();
    assert!(by > 60.0 && (by - handle_by).abs() < 0.01, "{by} {handle_by}");
    assert_eq!(h.app.timeline.markers[0].1, marker);
    // And over the names.
    wheel(&mut h, Pos2::new(seen.left() + 40.0, seen.center().y));
    let further = first.1.top() - names(&h)[0].1.top();
    assert!(further > by + 60.0, "{further} {by}");
    // Sideways the frames scroll, the ruler with them, and the names stay: however short
    // the shot is, since there is room after its last frame.
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(-90.0, 0.0));
    let (flag, name) = (h.app.timeline.markers[0].1, names(&h)[0].1);
    h.frame(vec![Event::PointerMoved(Pos2::new(seen.left() + 250.0, seen.center().y))]);
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let sideways = flag.left() - h.app.timeline.markers[0].1.left();
    assert!(sideways > 60.0 && names(&h)[0].1 == name && h.app.timeline.markers[0].1.top() == flag.top(), "{sideways}");
    // A press on the ruler is on the ruler, not on the row that is scrolled under it.
    let (layer, on_ruler) = (h.app.layer, Pos2::new(marker.center().x + 16.0 * 4.0, marker.center().y));
    click(&mut h, on_ruler);
    assert_eq!((h.app.layer, h.app.tools.frame > 0), (layer, true));
    // A row that is selected from elsewhere is scrolled into sight: one in the middle, the
    // last, the first.
    let ctx = h.ctx.clone();
    for node in [names(&h)[20].0, last.0, first.0] {
        h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(node), frame: 0 }]);
        h.frame(vec![]);
        h.frame(vec![]);
        let (name, seen) = (name_of(&h, node), h.app.timeline.rows_seen.unwrap());
        assert!(name.top() >= seen.top() - 1.0 && name.bottom() <= seen.bottom() + 1.0, "{node:?} {name:?} {seen:?}");
    }
    assert_eq!(h.app.error, None);
}

#[test]
fn a_deformer_selected_elsewhere_has_its_row_scrolled_into_sight() {
    let mut h = Harness::new();
    let (shot, first) = (h.app.shot.unwrap(), h.app.layer.unwrap());
    let bones = json!([{ "angle": 0, "length": 100 }]);
    let made = h.app.run_for("deformer.new", json!({ "layer": first.0, "origin": [0, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap();
    for _ in 0..40 {
        h.app.run("layer.new", json!({ "shot": shot.0 }));
    }
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    // The layers made later are above it, so its row is the last but for the camera's.
    let top = h.app.timeline.names[0].0;
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(top), frame: 0 }]);
    (0..2).for_each(|_| h.frame(vec![]));
    let row = |h: &Harness| h.app.timeline.bone_names.iter().find(|(id, _)| id.0 == made).unwrap().1;
    let seen = |h: &Harness| h.app.timeline.rows_seen.unwrap();
    assert!(row(&h).top() > seen(&h).bottom(), "{:?} {:?}", row(&h), seen(&h));
    // Picked as by a click on its node or on its bones in the viewport.
    (h.app.layer, h.app.peg, h.app.picked) = (Some(first), None, [made].into());
    (0..2).for_each(|_| h.frame(vec![]));
    let (row, seen) = (row(&h), seen(&h));
    assert!(row.top() >= seen.top() - 1.0 && row.bottom() <= seen.bottom() + 1.0, "{row:?} {seen:?}");
    // By a click on its node in the node view too, from out of sight again.
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(top), frame: 0 }]);
    h.app.open_panel(Panel::NodeView);
    (0..2).for_each(|_| h.frame(vec![]));
    // Near enough to click on, in the middle of the view.
    h.app.nodes.zoom_to(1.0);
    let item = nodes::Item::Deformer(iskra_model::DeformerId(made));
    (0..2).for_each(|_| h.frame(vec![]));
    let view = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::NodeView)).unwrap().content;
    let off = h.app.nodes.boxes.iter().find(|(of, _)| *of == item).expect("its box").1.center() - view.center();
    h.frame(vec![Event::PointerMoved(view.center())]);
    h.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: -off, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    (0..40).for_each(|_| h.frame(vec![]));
    let of = |h: &Harness| h.app.timeline.bone_names.iter().find(|(id, _)| id.0 == made).unwrap().1;
    assert!(of(&h).top() > h.app.timeline.rows_seen.unwrap().bottom(), "out of sight again");
    let node = h.app.nodes.boxes.iter().find(|(of, _)| *of == item).expect("its box").1;
    click(&mut h, node.center());
    (0..2).for_each(|_| h.frame(vec![]));
    assert_eq!(h.app.picked.iter().copied().collect::<Vec<_>>(), [made]);
    let (row, seen) = (of(&h), h.app.timeline.rows_seen.unwrap());
    assert!(row.top() >= seen.top() - 1.0 && row.bottom() <= seen.bottom() + 1.0, "by its node: {row:?} {seen:?}");
    assert_eq!(h.app.error, None);
}

#[test]
fn a_shot_has_markers_on_its_ruler_and_plays_round_between_its_in_and_out_points() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    // A marker goes on the playhead's frame, by its key, and is dragged along the ruler.
    h.app.tools.frame = 12;
    press(&mut h, Modifiers { command: true, shift: true, ..Modifiers::NONE }, Key::M);
    h.frame(vec![]);
    let [(12, flag)] = h.app.timeline.markers[..] else { panic!("one marker: {:?} {:?}", h.app.timeline.markers, h.app.error) };
    // The handle of the drawing, which holds for all of the shot, says where the cells are.
    let cells_left = h.app.timeline.hold_handles[0].2.right() + 1.5 - 16.0 * shot(&h).duration as f32;
    assert!((flag.center().x - 0.5 - (cells_left + 12.0 * 16.0 + 8.0)).abs() < 1.0, "{flag:?} {cells_left}");
    h.drag_between(flag.center(), flag.center() + egui::vec2(48.0, 0.0));
    assert_eq!((shot(&h).markers.iter().map(|marker| marker.frame).collect::<Vec<_>>(), &h.app.error), (vec![15], &None));
    assert!(h.app.session.project().storyboards[0].markers.is_empty(), "the film's ruler has none");
    // A click on it goes to its frame.
    let flag = h.app.timeline.markers[0].1;
    click(&mut h, flag.center());
    assert_eq!(h.app.tools.frame, 15);

    // In and out points are set at the playhead, and shown on the ruler.
    h.app.tools.frame = 10;
    run(&mut h, "range.in");
    h.app.tools.frame = 15;
    run(&mut h, "range.out");
    h.frame(vec![]);
    assert_eq!((shot(&h).range, h.app.timeline.range_ends), (Some((10, 16)), Some((cells_left + 160.0, cells_left + 256.0))));
    // Played with the loop on, the shot goes round between them, from the in point if the
    // playhead was outside.
    h.app.switches.looping = true;
    h.app.tools.frame = 40;
    run(&mut h, "playback.toggle");
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..60 {
        h.frame(vec![]);
        seen.insert(h.app.tools.frame);
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [10, 11, 12, 13, 14, 15]);
    // Without the loop it stops on the out point; cleared, all of the shot plays again.
    run(&mut h, "playback.toggle");
    h.app.switches.looping = false;
    h.app.tools.frame = 12;
    run(&mut h, "playback.toggle");
    for _ in 0..40 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.tools.frame, h.app.playing.is_some()), (15, false));
    run(&mut h, "range.clear");
    h.frame(vec![]);
    assert_eq!((shot(&h).range, h.app.timeline.range_ends), (None, None));
}

#[test]
fn a_key_clicked_on_a_values_row_leaves_a_held_playhead_where_it_is() {
    use iskra_model::Channel;
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 10, "channel": "rotation" }));
    h.frame(vec![]);
    let plus = h.app.timeline.openers.iter().find(|(node, _)| *node == peg.0).expect("the peg has a +").1;
    click(&mut h, plus.center());
    h.frame(vec![]);
    h.app.tools.frame = 3;
    h.app.prefs.hold_playhead = true;
    h.frame(vec![]);
    let mark = h.app.timeline.value_key_marks.iter().find(|(of, frame, _)| *of == Keyed::Peg(peg, Some(Channel::Rotation)) && *frame == 10).expect("its key").2;
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, mark.center());
    assert_eq!(h.app.timeline.picked_keys, vec![(Keyed::Peg(peg, Some(Channel::Rotation)), 10)]);
    assert_eq!(h.app.tools.frame, 3, "the playhead is held");
    // A key on the peg's own row, and an empty cell of a value's row, alike.
    let own = h.app.timeline.key_marks.iter().find(|(of, frame, _)| *of == peg && *frame == 10).map(|(.., mark)| *mark).expect("the peg's own key");
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, own.center());
    assert_eq!(h.app.tools.frame, 3);
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, mark.center() - egui::vec2(5.0 * mark.width(), 0.0));
    assert_eq!(h.app.tools.frame, 3);
    // A box pulled out from an empty cell of the value's row picks the keys it touches.
    h.app.timeline.picked_keys.clear();
    (0..30).for_each(|_| h.frame(vec![]));
    let from = mark.center() - egui::vec2(3.0 * mark.width(), 0.0);
    h.drag_between(from, mark.center() + egui::vec2(mark.width(), 0.0));
    assert_eq!(h.app.timeline.picked_keys, vec![(Keyed::Peg(peg, Some(Channel::Rotation)), 10)]);
    assert_eq!(h.app.tools.frame, 3, "and the playhead stays");
}

#[test]
fn a_pegs_values_open_by_its_plus_each_on_a_row_with_its_own_keys() {
    use iskra_model::Channel;
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // Its place keyed on frame 0, its turn on 10.
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 0, "channel": "position" }));
    h.app.run("peg.setKey", json!({ "peg": peg.0, "frame": 10, "channel": "rotation" }));
    h.frame(vec![]);
    let animation = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().animation.clone();
    assert_eq!((animation(&h).position.keys().len(), animation(&h).rotation.keys().len(), animation(&h).scale.keys().len()), (1, 1, 0));
    assert!(h.app.timeline.value_names.is_empty(), "closed to begin with");
    // Its `+` opens a row for each of its values, with its own keys.
    let plus = h.app.timeline.openers.iter().find(|(node, _)| *node == peg.0).expect("the peg has a +").1;
    click(&mut h, plus.center());
    h.frame(vec![]);
    let named: Vec<Keyed> = h.app.timeline.value_names.iter().map(|(of, _)| *of).collect();
    assert_eq!(named, Channel::ALL.map(|channel| Keyed::Peg(peg, Some(channel))));
    let keys = |h: &Harness, channel| {
        h.app.timeline.value_key_marks.iter().filter(|(of, ..)| *of == Keyed::Peg(peg, Some(channel))).map(|(_, frame, _)| *frame).collect::<Vec<_>>()
    };
    assert_eq!((keys(&h, Channel::Position), keys(&h, Channel::Rotation), keys(&h, Channel::Scale)), (vec![0], vec![10], vec![]));
    // A key picked on a value's row is copied alone, by its value's name.
    h.app.timeline.picked_keys = vec![(Keyed::Peg(peg, Some(Channel::Rotation)), 10)];
    assert_eq!(h.app.picked_keyframes(), [json!({ "owner": { "peg": peg.0 }, "frame": 10, "value": "rotation" })]);
    // And taken away alone: the place keeps its key.
    run(&mut h, "edit.delete");
    assert_eq!((animation(&h).position.keys().len(), animation(&h).rotation.keys().len()), (1, 0));
    // Its `−` puts the rows away.
    h.frame(vec![]);
    let minus = h.app.timeline.openers.iter().find(|(node, _)| *node == peg.0).unwrap().1;
    click(&mut h, minus.center());
    h.frame(vec![]);
    assert!(h.app.timeline.value_names.is_empty());
}

/// Ease and Path work on the keyframes picked on the timeline, wherever the playhead is,
/// and with none picked on the keyframe it is on; off a keyframe with none picked, on none.
#[test]
fn ease_and_path_work_on_the_picked_keyframes() {
    use timeline::Keyed;
    let mut h = Harness::new();
    run(&mut h, "peg.new");
    let peg = h.app.peg.unwrap();
    for (frame, x) in [(0, 0.0), (10, 50.0), (20, 0.0)] {
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "position": [x, 0.0], "animate": true }));
    }
    let own = Some(Keyed::Peg(peg, None));
    h.app.tools.frame = 5;
    assert!(h.app.eased_keys(own).is_empty(), "between keyframes, with none picked");
    h.app.tools.frame = 10;
    assert_eq!(h.app.eased_keys(own), vec![(Keyed::Peg(peg, None), 10)]);
    h.app.tools.frame = 5;
    h.app.timeline.picked_keys = vec![(Keyed::Peg(peg, None), 0), (Keyed::Peg(peg, None), 20)];
    assert_eq!(h.app.eased_keys(own).len(), 2, "the picked ones, off a keyframe");
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
}

#[test]
fn the_cells_menu_cuts_copies_pastes_and_deletes_the_frames_picked() {
    let mut h = Harness::new();
    let layer = two_drawings(&mut h);
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 4, "length": 1, "ripple": false }));
    h.frame(vec![]);
    assert_eq!(cells(&h, 7), "1 - - - 2 - -");
    let handle = h.app.timeline.hold_handles.iter().find(|(of, start, _)| (*of, *start) == (layer, 0)).expect("the first hold has a handle").2;
    // The middle of a frame's cell on the layer's row: the first ends a little after the handle.
    let cell = |frame: u32| Pos2::new(handle.right() + 1.5 + 16.0 * (frame as f32 - 0.5), handle.center().y);
    let pick = |h: &mut Harness, frame: u32| {
        (0..40).for_each(|_| h.frame(vec![]));
        click(h, cell(frame));
        assert_eq!(h.app.timeline.frames.map(|picked| (picked.layer, picked.first, picked.last)), Some((layer, frame, frame)));
        assert_eq!(h.app.tools.frame, frame);
    };
    pick(&mut h, 0);
    h.choose(cell(0), &["Copy Frames"]);
    pick(&mut h, 2);
    h.choose(cell(2), &["Paste at the Playhead"]);
    assert_eq!((cells(&h, 7).as_str(), &h.app.error), ("1 - 1 - 2 - -", &None));
    pick(&mut h, 4);
    h.choose(cell(4), &["Cut Frames"]);
    assert_eq!((cells(&h, 7).as_str(), &h.app.error), ("1 - 1 - - - -", &None));
    pick(&mut h, 6);
    h.choose(cell(6), &["Paste at the Playhead"]);
    assert_eq!((cells(&h, 7).as_str(), &h.app.error), ("1 - 1 - - - 2", &None));
    pick(&mut h, 2);
    h.choose(cell(2), &["Delete Frames"]);
    assert_eq!((cells(&h, 7).as_str(), &h.app.error), ("1 - - - - - 2", &None));
    // Frames alone are picked: the menu copies them, and has no keyframes to copy.
    pick(&mut h, 0);
    h.choose(cell(0), &["Copy Frames Only"]);
    pick(&mut h, 3);
    h.choose(cell(3), &["Copy Keyframes Only"]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.choose(cell(3), &["Paste at the Playhead"]);
    assert_eq!((cells(&h, 7).as_str(), &h.app.error), ("1 - - 1 - - 2", &None));
}

#[test]
fn the_cells_say_why_they_are_marked_soft_and_darkened_under_the_pointer() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let (lift, distance) = (h.app.peg.unwrap(), h.app.session.project().shots[0].camera.distance);
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "depth": distance * 0.75 }));
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "frame": 20, "position": [10.0, 0.0], "animate": true }));
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.frame(vec![]);
    let (soft, past) = (h.app.timeline.coarse_marks[0].2, h.app.timeline.past_end.expect("the key is past the end"));
    let mut said = |at: Pos2, text: &str| {
        h.frame(vec![Event::PointerMoved(at)]);
        (0..60).for_each(|_| h.frame(vec![]));
        assert!(h.written(text).is_some(), "{text}");
    };
    said(
        soft.left_center() + egui::vec2(20.0, 0.0),
        "On these frames the camera shows this layer larger than its pixels allow: it will look soft. Draw it at a higher resolution, or keep it smaller",
    );
    said(past.center(), "Past the end of the shot: not played. Drag the end of the shot out to take it in, or the keys back into it");
}

#[test]
fn a_marker_is_named_from_its_menu_on_the_animation_timeline() {
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    h.app.run("shot.setMarker", json!({ "shot": shot.0, "frame": 12 }));
    h.frame(vec![]);
    let flag = h.app.timeline.markers[0].1.center();
    name_a_marker(&mut h, flag, &|h| h.app.session.project().shots[0].markers[0].name.clone());
}

#[test]
fn a_row_dragged_by_its_name_goes_over_or_under_another() {
    let mut h = Harness::new();
    let shot_id = h.app.shot.unwrap();
    let made: Vec<LayerId> =
        ["Under", "Over"].map(|name| LayerId(h.app.run_for("layer.new", json!({ "shot": shot_id.0, "name": name })).unwrap()["id"].as_u64().unwrap())).to_vec();
    let (under, over) = (made[0], made[1]);
    (0..2).for_each(|_| h.frame(vec![]));
    let stack = |h: &Harness| h.app.session.project().shots[0].stack();
    let name = |h: &Harness, node: Node| h.app.timeline.names.iter().find(|(of, _)| *of == node).expect("it has a row").1;
    let first = stack(&h)[2];
    assert_eq!(stack(&h), [over, under, first]);
    // The one on top let go on the lower half of the one below it is under it, in one step.
    let steps = h.app.session.history().entries().len();
    let to = name(&h, Node::Layer(under));
    let from = name(&h, Node::Layer(over)).center();
    h.drag_between(from, to.center() + egui::vec2(0.0, 6.0));
    assert_eq!((stack(&h), &h.app.error), (vec![under, over, first], &None));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label()), (steps + 1, Some("Change Order")));
    // Let go where it is, nothing changes.
    let on = name(&h, Node::Layer(over));
    h.drag_between(on.center(), on.center() + egui::vec2(12.0, 2.0));
    assert_eq!(h.app.session.history().entries().len(), steps + 1);
    // A peg takes what it carries.
    let peg = h.app.run_for("peg.new", json!({ "aboveLayer": first.0 })).unwrap()["id"].as_u64().map(PegId).unwrap();
    (0..2).for_each(|_| h.frame(vec![]));
    let (from, to) = (name(&h, Node::Peg(peg)).center(), name(&h, Node::Layer(under)));
    h.drag_between(from, to.center() - egui::vec2(0.0, 6.0));
    assert_eq!((stack(&h), &h.app.error), (vec![first, under, over], &None));
    // Those that are picked go together, in their order.
    h.app.picked = [under.0, over.0].into();
    h.frame(vec![]);
    let (from, to) = (name(&h, Node::Layer(over)).center(), name(&h, Node::Peg(peg)));
    h.drag_between(from, to.center() - egui::vec2(0.0, 6.0));
    assert_eq!((stack(&h), &h.app.error), (vec![under, over, first], &None));
}

#[test]
fn a_timelines_bar_has_a_second_row_and_one_at_the_foot() {
    let mut h = Harness::new();
    let grip = |h: &Harness, id: &str| bar::BarLayout::grip(&h.ctx, "timeline bar", id).expect("the part's grip").center();
    let rows_top = |h: &Harness| h.app.timeline.rows_seen.expect("the rows are drawn");
    let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Timeline)).unwrap().content;
    let (from, was) = (grip(&h, "animate"), rows_top(&h));
    // Held, nothing moves under the pointer; let go a row further down, it is in a second row.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let to = Pos2::new(from.x, from.y + 26.0);
    for event in [Event::PointerMoved(from), button(from, true), Event::PointerMoved(from + egui::vec2(0.0, 12.0)), Event::PointerMoved(to)] {
        h.frame(vec![event]);
    }
    assert_eq!((grip(&h, "animate"), rows_top(&h)), (from, was));
    h.frame(vec![button(to, false)]);
    (0..2).for_each(|_| h.frame(vec![]));
    let layout = h.app.prefs.bar(h.app.page, Panel::Timeline);
    assert_eq!((layout.second.iter().map(String::as_str).collect::<Vec<_>>(), layout.below.is_empty()), (vec!["animate"], true));
    assert!(grip(&h, "animate").y > grip(&h, "play").y + 10.0 && rows_top(&h).top() > was.top() + 10.0);
    // And at the foot, under the rows.
    let from = grip(&h, "animate");
    h.drag_between(from, Pos2::new(from.x, panel.bottom() - 6.0));
    (0..2).for_each(|_| h.frame(vec![]));
    let layout = h.app.prefs.bar(h.app.page, Panel::Timeline);
    assert_eq!((layout.second.is_empty(), layout.below.iter().map(String::as_str).collect::<Vec<_>>()), (true, vec!["animate"]));
    assert!(grip(&h, "animate").y > rows_top(&h).bottom() && rows_top(&h).bottom() < was.bottom());
    // Let go off the panel, a part stays where it is.
    let from = grip(&h, "animate");
    h.drag_between(from, Pos2::new(panel.center().x, panel.top() - 200.0));
    assert_eq!(h.app.prefs.bar(h.app.page, Panel::Timeline), layout);
    assert_eq!(h.app.error, None);
}

#[test]
fn parts_of_the_bars_go_under_the_tools() {
    let mut h = Harness::new();
    h.size = egui::vec2(1400.0, 1500.0);
    h.app.prefs.tools_bar.added = bar::IN_COLUMN.map(str::to_string).to_vec();
    (0..3).for_each(|_| h.frame(vec![]));
    // Every part that may go there fits the strip.
    for id in bar::IN_COLUMN {
        let part = bar::BarLayout::in_column(&h.ctx, id).unwrap_or_else(|| panic!("{id} is drawn"));
        assert!(part.left() >= 0.0 && part.right() <= 46.0 && part.height() > 10.0, "{id}: {part:?}");
    }
    // One dragged there from the timeline's bar goes there, out of the bar it was in.
    h.app.prefs.tools_bar = Default::default();
    (0..2).for_each(|_| h.frame(vec![]));
    let from = bar::BarLayout::grip(&h.ctx, "timeline bar", "play").unwrap().center();
    h.drag_between(from, Pos2::new(20.0, 900.0));
    (0..2).for_each(|_| h.frame(vec![]));
    assert_eq!(h.app.prefs.tools_bar.added, ["play"]);
    assert!(h.app.prefs.bar(h.app.page, Panel::Timeline).hidden.contains("play"));
    // One that does not fit stays.
    let from = bar::BarLayout::grip(&h.ctx, "timeline bar", "volume").unwrap().center();
    h.drag_between(from, Pos2::new(20.0, 900.0));
    (0..2).for_each(|_| h.frame(vec![]));
    assert_eq!((h.app.prefs.tools_bar.added.len(), h.app.prefs.bar(h.app.page, Panel::Timeline).hidden.contains("volume")), (1, false));
}
