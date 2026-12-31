//! The Storyboard page: shots, boards, panels, transitions, printing.

use super::*;

#[test]
fn a_characters_animations_are_tagged_on_the_storyboard() {
    let mut h = Harness::new();
    let layer = h.app.session.project().shots[0].layers[0].id.0;
    h.app.session.execute("peg.new", json!({ "aboveLayer": layer, "name": "Huhu" })).unwrap();
    let first = h.app.session.project().shots[0].id;
    h.app.session.execute("shot.duplicate", json!({ "shot": first.0, "name": "Walk" })).unwrap();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    assert!(h.app.storyboard_view.clip_characters.is_empty(), "not shared, no tag");
    h.app.session.execute("shot.setRole", json!({ "shot": first.0, "role": "rig", "character": "Huhu" })).unwrap();
    h.frame(vec![]);
    let walk = h.app.session.project().shots.iter().find(|shot| shot.name == "Walk").unwrap().id;
    assert_eq!(h.app.storyboard_view.clip_characters, [(first, "Huhu · Rig".to_string()), (walk, "Huhu".to_string())]);
    // A shot left out is tagged so.
    h.app.session.execute("shot.setRole", json!({ "shot": walk.0, "role": "skip" })).unwrap();
    h.frame(vec![]);
    assert_eq!(h.app.storyboard_view.clip_characters, [(first, "Huhu · Rig".to_string()), (walk, "Skip".to_string())]);
}

#[test]
fn a_board_drawings_hold_is_dragged_on_the_storyboard_page() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let shot = h.app.shot.unwrap();
    let board = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 0 }));
    h.app.run("exposure.setHold", json!({ "layer": board.0, "frame": 0, "length": 10 }));
    h.app.layer = Some(board);
    h.frame(vec![]);
    h.frame(vec![]);
    let handle = h.app.storyboard_view.hold_handles.iter().find(|(layer, start, _)| (*layer, *start) == (board, 0)).expect("the hold has a handle").2;
    // Dragged five frames on, the drawing is held for fifteen, as one step.
    // The block of ten frames ends a little inside the tenth frame's edge.
    let wide = (handle.right() + 1.5 - h.app.storyboard_view.origin.x) / 10.0;
    let from = handle.center();
    h.drag_between(from, from + egui::vec2(5.0 * wide, 0.0));
    let held = h.app.session.project().shot(shot).unwrap().layer(board).unwrap().exposure.run_at(0).map(|run| run.len);
    assert_eq!((held, h.app.session.history().undo_label(), &h.app.error), (Some(15), Some("Set Hold"), &None));

    // A second drawing after it, from frame 15. With Ripple off, as it starts, shortening
    // the first hold by five leaves a gap and the second drawing stays.
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 15 }));
    h.frame(vec![]);
    let second = |h: &Harness| {
        let exposure = &h.app.session.project().shot(shot).unwrap().layer(board).unwrap().exposure;
        (exposure.run_at(0).map(|run| run.len), exposure.runs().get(1).map(|run| run.start))
    };
    assert!(!h.app.switches.ripple);
    let drag_first = |h: &mut Harness, by: f32| {
        let handle = h.app.storyboard_view.hold_handles.iter().find(|(layer, start, _)| (*layer, *start) == (board, 0)).unwrap().2;
        h.drag_between(handle.center(), handle.center() + egui::vec2(by * wide, 0.0));
    };
    drag_first(&mut h, -5.0);
    assert_eq!(second(&h), (Some(10), Some(15)), "a gap is left");
    // With Ripple on, lengthening it moves the second drawing along.
    h.app.switches.ripple = true;
    h.frame(vec![]);
    drag_first(&mut h, 3.0);
    assert_eq!((second(&h), &h.app.error), ((Some(13), Some(18)), &None), "the second drawing moved along");

    // By its start, the second starts elsewhere: earlier, over the end of the first; and later
    // with Ripple on, the first is held up to it.
    let drag_second = |h: &mut Harness, by: f32| {
        let start = second(h).1.unwrap();
        let handle = h.app.storyboard_view.start_handles.iter().find(|(layer, at, _)| (*layer, *at) == (board, start)).unwrap().2;
        h.drag_between(handle.center(), handle.center() + egui::vec2(by * wide, 0.0));
    };
    drag_second(&mut h, -8.0);
    assert_eq!((second(&h), h.app.session.history().undo_label()), ((Some(10), Some(10)), Some("Set Hold Start")));
    drag_second(&mut h, 4.0);
    assert_eq!((second(&h), &h.app.error), ((Some(14), Some(14)), &None));
}

#[test]
fn a_shot_copied_on_the_storyboard_is_picked_alone_in_place_of_the_original() {
    let mut h = Harness::new();
    let first = h.app.shot.unwrap();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let on = clip(&h, first).center();
    click(&mut h, on);
    assert_eq!(h.app.storyboard_view.picked_shots, [first]);
    // From the clip's menu: the copy is in hand and picked, the original let go.
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("shot.duplicate", json!({ "shot": first.0 }))]);
    h.frame(vec![]);
    let copy = h.app.shot.unwrap();
    assert_ne!(copy, first);
    assert_eq!(h.app.storyboard_view.picked_shots, [copy]);
    // From the menu bar or its shortcut, the same.
    run(&mut h, "shot.duplicate");
    let again = h.app.shot.unwrap();
    assert!(again != copy && h.app.storyboard_view.picked_shots == [again]);
    // A shot inserted after another, too.
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("shot.new", json!({ "after": first.0 }))]);
    h.frame(vec![]);
    let inserted = h.app.shot.unwrap();
    assert!(![first, copy, again].contains(&inserted) && h.app.storyboard_view.picked_shots == [inserted]);
    assert!(h.app.error.is_none(), "{:?}", h.app.error);
}

#[test]
fn shots_and_sound_are_picked_together_on_the_storyboard_and_dragged_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 8000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.app.import_media(vec![line], false);
    let media = h.app.session.project().media[0].id;
    let first = h.app.shot.unwrap();
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media.0, "start": 60 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let sound = |h: &Harness| h.app.session.project().storyboards[0].sound[0].clips[0];
    assert_eq!((cut(&h).as_str(), sound(&h).start), ("Shot_01 0-48, Shot_02 48-72", 60));
    // Every second shot of the film is drawn a little lighter: here the second alone.
    assert_eq!(h.app.storyboard_view.lighter, [second]);
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let shift_click = |h: &mut Harness, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: shift };
        h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };

    // A click picks a shot alone; with Shift held another is picked beside it.
    let on = clip(&h, first).center();
    click(&mut h, on);
    assert_eq!(h.app.storyboard_view.picked_shots, [first]);
    let on = clip(&h, second).center();
    shift_click(&mut h, on);
    assert_eq!(h.app.storyboard_view.picked_shots, [first, second]);
    // One of them dragged by ten frames takes the other along, in one step.
    let steps = h.app.session.history().entries().len();
    let from = clip(&h, first).center();
    h.drag_between(from, from + egui::vec2(30.0, 0.0));
    assert_eq!((cut(&h).as_str(), h.app.session.history().entries().len(), &h.app.error), ("Shot_01 10-58, Shot_02 58-82", steps + 1, &None));
    h.app.session.undo();
    h.frame(vec![]);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72");

    // A box dragged out from the empty end of the shot track down over the sound picks the
    // second shot and the sound clip, and not the first shot.
    let (shot_block, sound_block) = (clip(&h, second), h.app.storyboard_view.sound_clips[0].1);
    let from = Pos2::new(sound_block.right() + 20.0, shot_block.center().y);
    h.drag_between(from, Pos2::new(shot_block.left() + 6.0, sound_block.center().y));
    assert_eq!((&h.app.storyboard_view.picked_shots[..], h.app.storyboard_view.picked_sounds.len()), (&[second][..], 1));
    // The sound dragged by five frames takes the shot with it.
    let from = h.app.storyboard_view.sound_clips[0].1.center();
    h.drag_between(from, from + egui::vec2(15.0, 0.0));
    assert_eq!((cut(&h).as_str(), sound(&h).start, &h.app.error), ("Shot_01 0-48, Shot_02 53-77", 65, &None));
    // A click on nothing lets all go.
    let nothing = Pos2::new(h.app.storyboard_view.sound_clips[0].1.right() + 40.0, clip(&h, second).center().y);
    click(&mut h, nothing);
    assert!(h.app.storyboard_view.picked_shots.is_empty() && h.app.storyboard_view.picked_sounds.is_empty());

    // Delete takes the shots picked off the storyboard in one step, and they stay in the
    // project: shots are deleted on the Media page (the user's, 2026-12-09).
    let shots = h.app.session.project().shots.len();
    for (index, how) in ["the Delete key", "the clip's menu"].into_iter().enumerate() {
        let on = clip(&h, first).center();
        click(&mut h, on);
        let on = clip(&h, second).center();
        shift_click(&mut h, on);
        let steps = h.app.session.history().entries().len();
        if index == 0 {
            run(&mut h, "edit.delete");
        } else {
            h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("storyboard.remove", json!({ "shot": first.0 }))]);
            h.frame(vec![]);
        }
        let project = h.app.session.project();
        assert_eq!((cut(&h).as_str(), project.shots.len(), h.app.session.history().entries().len(), &h.app.error), ("", shots, steps + 1, &None), "{how}");
        h.app.session.undo();
        h.frame(vec![]);
        assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 53-77");
    }
}

#[test]
fn the_storyboard_timeline_has_the_cameras_breakdown_lines_too() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].id;
    h.app.add_camera_peg();
    let rig = h.app.session.project().shots[0].camera.parent.unwrap();
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 0, "withPeg": true }));
    h.app.run("peg.setTransform", json!({ "peg": rig.0, "frame": 10, "position": [100.0, 0.0] }));
    h.frame(vec![]);
    let lines = |h: &Harness| {
        h.app.storyboard_view.breakdown_lines.iter().filter(|(of, ..)| *of == items::KeyOwner::Camera).map(|(.., line)| *line).collect::<Vec<_>>()
    };
    let drawn = lines(&h);
    assert_eq!(drawn.len(), 9, "{:?}", h.app.error);
    // The fifth line dragged to the first key's side by halves: the camera is a quarter of the
    // way on frame 5, and the ones before it bunch towards the first key.
    let keys = h.app.storyboard_view.camera_keys.clone();
    let (start, end) = (keys[0].1.center().x, keys[1].1.center().x);
    let fifth = drawn[4].center();
    h.drag_between(fifth, egui::pos2(start + (end - start) * 0.25, fifth.y));
    let across = |frame: u32| peg_transform_at(&h, rig, frame).position[0];
    assert!((across(5) - 25.0).abs() < 0.6 && (across(4) - 12.5).abs() < 0.6 && across(1) < 2.0, "{} {} {}", across(5), across(4), across(1));
    assert_eq!(h.app.error, None);
}

#[test]
fn the_board_in_hand_on_the_storyboard_is_the_one_of_its_name_in_every_shot() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    // Three shots of a new shot's two boards, Background and Character; the middle one's
    // Character is renamed, and it has none.
    let shots: Vec<ShotId> = (0..3).map(|_| second_shot(&mut h)).collect();
    let boards = |h: &Harness, shot: ShotId| h.app.session.project().shot(shot).unwrap().layers.iter().map(|layer| layer.id).collect::<Vec<_>>();
    h.app.run("layer.rename", json!({ "layer": boards(&h, shots[1])[1].0, "name": "Props" }));
    let named = |h: &Harness| h.app.layer.and_then(|id| h.app.session.project().layer(id)).map(|layer| layer.name.clone());
    // Character taken in hand on the first; the playhead on the second, which has none of
    // it: no board in hand; on the last, its Character.
    h.app.set_shot(shots[0]);
    h.frame(vec![]);
    h.app.layer = Some(boards(&h, shots[0])[1]);
    h.frame(vec![]);
    h.app.set_shot(shots[1]);
    h.frame(vec![]);
    assert_eq!(h.app.layer, None);
    h.app.set_shot(shots[2]);
    h.frame(vec![]);
    assert_eq!((h.app.layer, named(&h).as_deref()), (Some(boards(&h, shots[2])[1]), Some("Character")));
    // Along the film as the playhead goes, too.
    h.app.film_frame = h.app.session.project().storyboards[0].clip(shots[0]).unwrap().start;
    h.frame(vec![]);
    assert_eq!((h.app.shot, h.app.layer), (Some(shots[0]), Some(boards(&h, shots[0])[1])));
    // Let go of, no board is selected in the next shot; nor with a peg selected; nor on
    // another page, or coming back from it.
    run(&mut h, "edit.deselect");
    assert_eq!((h.app.layer, h.app.can_deselect()), (None, false));
    h.app.set_shot(shots[2]);
    h.frame(vec![]);
    assert_eq!(h.app.layer, None);
    h.select_layer();
    run(&mut h, "peg.addParent");
    h.app.set_shot(shots[0]);
    h.frame(vec![]);
    assert_eq!((h.app.layer, h.app.peg), (None, None));
    h.select_layer();
    run(&mut h, "page.animation");
    run(&mut h, "page.storyboard");
    h.app.set_shot(shots[2]);
    h.frame(vec![]);
    assert_eq!(h.app.layer, None);
}

#[test]
fn nothing_is_selected_in_place_of_what_is_let_go_of_deleted_or_in_another_shot() {
    let mut h = Harness::new();
    h.drag();
    let (shot, layer) = (h.app.shot.unwrap(), h.app.layer.unwrap());
    // Paint that is selected goes alone at the first Escape, its layer at the next.
    run(&mut h, "edit.selectAll");
    assert!(h.app.viewport.selection.is_some());
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.viewport.selection.is_none() && h.app.layer == Some(layer));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.app.layer, None);
    // The Select tool's click on the drawing takes its layer again, and the drawing whole.
    h.app.tools.tool = Tool::Select;
    click(&mut h, Pos2::new(500.0, 350.0));
    h.frame(vec![]);
    assert!(h.app.layer == Some(layer) && h.app.viewport.selection.is_some());
    // Another shot, on the Animation page: nothing.
    run(&mut h, "shot.duplicate");
    let copy = h.app.shot.unwrap();
    assert!(copy != shot && h.app.layer.is_none() && h.app.picked.is_empty());
    // A layer that is made is selected, from the bar too; deleted, none is in its place.
    let asked = bar::Asked::Run("layer.new", json!({ "shot": copy.0, "kind": "bitmap" }));
    h.app.timeline_actions(&h.ctx.clone(), vec![Action::Bar(asked)]);
    let made = h.app.layer.expect("the layer that was made");
    h.app.run("layer.delete", json!({ "layer": made.0 }));
    h.frame(vec![]);
    assert_eq!((h.app.layer, &h.app.error), (None, &None));
    // A window that is open has the Escape before what is selected.
    h.select_layer();
    run(&mut h, "storyboard.exportReport");
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!h.app.report.open && h.app.layer.is_some());
}

#[test]
fn shots_are_added_ordered_and_opened_on_the_storyboard_page() {
    let mut h = Harness::new();
    let first = h.app.shot.expect("the project's shot is the current one");
    run(&mut h, "page.storyboard");
    assert_eq!((h.app.page, cut(&h).as_str()), (Page::Storyboard, "Shot_01 0-48"));

    // A new shot goes after the one in hand, as long as it, with a board to draw on, and
    // becomes the one being worked on, with the playhead on its first frame.
    run(&mut h, "shot.new");
    let second = h.app.shot.unwrap();
    assert_eq!((cut(&h).as_str(), second != first, h.app.film_frame), ("Shot_01 0-48, Shot_02 48-96", true, 48));
    assert!(h.app.session.project().shot(second).is_some_and(|shot| shot.layers.len() == 2 && shot.layers.iter().all(|layer| shot.is_board(layer.id))));
    h.app.run("shot.setDuration", json!({ "shot": second.0, "frames": 24 }));
    h.frame(vec![]);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72");
    // A layer made here is a board layer, and drawing in the viewer draws on it.
    run(&mut h, "layer.new");
    h.drag();
    let boards = &h.app.session.project().shot(second).unwrap().layers[0];
    assert_eq!((boards.role, boards.drawings.len(), &h.app.error), (iskra_model::Role::Board, 1, &None));

    // Dragging a clip moves it; without ripple it can't go where another clip is.
    let from = clip(&h, second).center();
    h.drag_between(from, from + egui::vec2(60.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 68-92", "twenty frames later: the gap plays as black");
    let from = clip(&h, second).center();
    h.drag_between(from, from - egui::vec2(105.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 68-92");
    assert!(h.app.error.as_deref().is_some_and(|e| e.contains("would run into `Shot_01`")), "{:?}", h.app.error);
    // Let go a little way inside it, the two are joined by a dissolve, and get the handles
    // for it by being shortened: these two had none.
    h.drag_between(from, from - egui::vec2(90.0, 0.0));
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_01 0-43, Shot_02 43-62", &None));
    assert_eq!(h.app.session.project().storyboards[0].transitions.iter().map(|transition| transition.length).collect::<Vec<_>>(), [10]);
    h.app.session.undo();
    h.frame(vec![]);

    // Dragging a clip's end trims it, or past the shot's last frame lengthens the shot.
    let end = clip(&h, second).right_center() - egui::vec2(2.0, 0.0);
    h.drag_between(end, end - egui::vec2(18.0, 0.0));
    assert_eq!((cut(&h).as_str(), h.app.session.project().shot(second).unwrap().duration), ("Shot_01 0-48, Shot_02 68-86", 24));
    // With ripple on, lengthening the first shot moves the second along.
    h.app.switches.ripple = true;
    let end = clip(&h, first).right_center() - egui::vec2(2.0, 0.0);
    h.drag_between(end, end + egui::vec2(90.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-78, Shot_02 78-96");
    assert_eq!((h.app.shot, h.app.film_frame), (Some(second), 78), "the playhead stayed on the shot it was on, which moved under it");

    // Double-clicking a clip opens the shot on the Animation page.
    let on_second = clip(&h, second).center();
    click(&mut h, on_second);
    click(&mut h, on_second);
    assert_eq!((h.app.page, h.app.shot), (Page::Animation, Some(second)));
    // The board that was drawn on is not selected there, nor a layer in its place.
    assert_eq!((h.app.layer, h.app.session.project().shot(second).unwrap().loaded), (None, true));
}

#[test]
fn the_storyboard_shows_the_boards_alone_and_the_animation_page_has_them_locked_as_reference() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let shot = h.app.shot.unwrap();
    let layers = |h: &Harness| h.app.session.project().shot(shot).unwrap().layers.clone();
    let strokes = |h: &Harness, layer: LayerId| {
        let project = h.app.session.project().clone();
        let layer = project.layer(layer).unwrap();
        layer.drawings.iter().filter(|drawing| !drawing.drawing.bounds().is_empty()).count()
    };
    // The shot is animated: its one layer is drawn on, on the Animation page.
    let animation = h.app.layer.unwrap();
    h.drag();
    assert!(strokes(&h, animation) == 1 && h.app.viewport.tiles_shown() > 0);

    // The Storyboard page shows none of it: no board is drawn yet, and no layer is in hand.
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    assert_eq!((h.app.layer, h.app.viewport.tiles_shown(), h.app.viewport.input.work), (None, 0, Work::Boards));
    assert_eq!(h.app.storyboard_view.names.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Shots", "Camera"]);
    // A layer made here is a board: it is what is drawn on, and what is seen.
    run(&mut h, "layer.new");
    let board = h.app.layer.unwrap();
    h.drag();
    assert!(layers(&h)[0].role == iskra_model::Role::Board && strokes(&h, board) == 1 && h.app.viewport.tiles_shown() > 0);
    let boards_alone = h.app.viewport.tiles_shown();

    // On the Animation page both are seen, the board is let go of, and it has the first row,
    // with a lock.
    run(&mut h, "page.animation");
    h.frame(vec![]);
    assert_eq!(h.app.layer, None);
    h.app.layer = Some(animation);
    h.frame(vec![]);
    assert!(h.app.layer == Some(animation) && h.app.viewport.tiles_shown() > boards_alone && h.app.viewport.input.locked.is_none());
    // The board is under the peg it was given, which is the Storyboard page's to animate it by.
    let [(Node::Peg(peg), _), (Node::Layer(first), on_board), (Node::Layer(second), _)] = h.app.timeline.names[..] else {
        panic!("three rows: {:?}", h.app.timeline.names)
    };
    assert_eq!((first, second, layers(&h)[0].parent), (board, animation, Some(peg)), "the board at the top, under its peg");
    // Selected, the board is locked: the pen leaves it as it is.
    click(&mut h, on_board.center());
    let before = layers(&h);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(600.0, 300.0));
    assert!(h.app.layer == Some(board) && h.app.viewport.input.locked.is_some() && layers(&h) == before, "nothing was drawn");
    // With its lock opened it is drawn on here too.
    let [(locked, lock)] = h.app.timeline.locks[..] else { panic!("one lock: {:?}", h.app.timeline.locks) };
    assert_eq!(locked, board);
    // It is the row's own lock at its right end, as every row has: the row has no other.
    let row_locks: Vec<_> = h.app.timeline.row_locks.iter().filter(|(id, _)| *id == board.0).map(|(_, rect)| *rect).collect();
    assert_eq!(row_locks, [lock], "one lock on the board's row");
    assert!(h.app.timeline.row_icons.iter().any(|(node, _)| *node == Node::Layer(board)), "the board's kind is shown before its name");
    click(&mut h, lock.center());
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(600.0, 300.0));
    assert!(h.app.viewport.input.locked.is_none() && layers(&h) != before, "the retake is drawn");

    // The boards are put away with one switch, rows and all.
    let all = h.app.viewport.tiles_shown();
    run(&mut h, "view.boards");
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() < all && h.app.timeline.names.len() == 1 && h.app.timeline.locks.is_empty());
    run(&mut h, "view.boards");
    h.frame(vec![]);

    // A board is copied into an animation layer, which is then the one in hand.
    let ctx = h.ctx.clone();
    h.app.timeline_actions(&ctx, vec![Action::Run("layer.useAsAnimation", json!({ "layer": board.0 }))]);
    h.frame(vec![]);
    let copy = layers(&h)[0].clone();
    assert_eq!((copy.name.as_str(), copy.role, Some(copy.id), copy.drawings.len()), ("Drawing 2 Animation", iskra_model::Role::Animation, h.app.layer, 1));
    assert!(copy.drawings[0].id != layers(&h)[1].drawings[0].id && h.app.session.history().undo_label() == Some("Use Board as Animation"));
}

#[test]
fn panels_are_marked_on_the_clip_written_of_in_shot_notes_and_read_as_cards() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let shot = h.app.shot.unwrap();
    let ctx = h.ctx.clone();
    let panels = |h: &Harness| h.app.session.project().shot(shot).unwrap().panels();
    // A board to have something in the pictures.
    run(&mut h, "layer.new");
    h.drag();
    // A panel is made where the playhead is, and has a mark on the shot's clip.
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    run(&mut h, "panel.new");
    h.frame(vec![]);
    assert_eq!(panels(&h).iter().map(|panel| panel.frame).collect::<Vec<_>>(), [0, 12]);
    let [(of, 12, mark)] = h.app.storyboard_view.panel_marks[..] else { panic!("one mark: {:?}", h.app.storyboard_view.panel_marks) };
    assert!(of == shot && (mark.center().x - (h.app.storyboard_view.origin.x + 36.0)).abs() < 0.5, "at twelve frames, three points a frame: {mark:?}");
    // Dragged along the clip, the panel starts later; the clip itself stays.
    h.drag_between(mark.center(), mark.center() + egui::vec2(18.0, 0.0));
    assert_eq!((panels(&h)[1].frame, cut(&h).as_str(), h.app.session.history().undo_label()), (18, "Shot_01 0-48", Some("Move Panel")));

    // The notes, at the foot of the Panels panel, have the panel under the playhead, which
    // is the first now; what is typed there is written when the field is left.
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    let [action, ..] = h.app.notes_view.fields[..] else { panic!("three fields: {:?}", h.app.notes_view.fields) };
    click(&mut h, action.center());
    h.frame(vec![Event::Text("A dark hall".to_string())]);
    assert!(panels(&h)[0].is_blank(), "not yet: it is still being written");
    // The notes share the panel with the cards: they are scrolled to the next field.
    let wheel =
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -120.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move };
    h.frame(vec![Event::PointerMoved(action.center()), wheel]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let dialogue = h.app.notes_view.fields[1];
    click(&mut h, dialogue.center());
    h.frame(vec![Event::Text("Hello?".to_string())]);
    // The playhead goes on to the next panel with the second field still in hand: it is written too.
    h.app.item_actions(&ctx, vec![items::Action::Seek(20)]);
    h.frame(vec![]);
    h.frame(vec![]);
    let first = panels(&h)[0].clone();
    assert_eq!((first.action.as_str(), first.dialogue.as_str(), &h.app.error), ("A dark hall", "Hello?", &None));

    // The Panels view has a card a panel, with a picture each, made once.
    h.app.open_panel(Panel::Panels);
    for _ in 0..4 {
        h.frame(vec![]);
    }
    let cards = h.app.cards_view.cards.clone();
    assert_eq!(cards.iter().map(|(of, frame, _)| (*of, *frame)).collect::<Vec<_>>(), [(shot, 0), (shot, 18)]);
    let made = h.app.cards_view.made;
    for _ in 0..4 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.cards_view.made, made, "made once, not on every frame");
    // A click on a card goes to its panel.
    click(&mut h, cards[0].2.center());
    assert_eq!((h.app.film_frame, h.app.tools.frame), (0, 0));
    // Drawn on, the shot is another, and its pictures are made again: those in sight.
    h.app.open_panel(Panel::Viewport);
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(500.0, 300.0));
    h.app.open_panel(Panel::Panels);
    for _ in 0..4 {
        h.frame(vec![]);
    }
    assert!(h.app.cards_view.made > made);
    // On the Animation page a click on a card opens its shot on the panel's frame. The
    // notes folded, the cards have all of the panel.
    run(&mut h, "page.animation");
    h.app.open_panel(Panel::Panels);
    h.app.tools.frame = 0;
    h.app.prefs.panel_notes = false;
    for _ in 0..2 {
        h.frame(vec![]);
    }
    // By its top: below the first card, it is cut off at the foot of the panel.
    let second = h.app.cards_view.cards.iter().find(|(_, frame, _)| *frame == 18).expect("the second card").2;
    click(&mut h, second.left_top() + egui::vec2(20.0, 10.0));
    assert_eq!((h.app.shot, h.app.tools.frame), (Some(shot), 18));
    // The picture size of the panel's menu: smaller cards, two of them side by side; made
    // larger again, the pictures are made again at that size.
    h.app.prefs.card_width = 100.0;
    h.frame(vec![]);
    let cards: Vec<Rect> = h.app.cards_view.cards.iter().map(|(.., rect)| *rect).collect();
    assert_eq!((cards[0].width(), cards[0].top()), (108.0, cards[1].top()), "{cards:?}");
    let made = h.app.cards_view.made;
    h.app.prefs.card_width = 240.0;
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.app.cards_view.made > made && h.app.cards_view.cards[0].2.width() == 248.0);

    // What is written takes two lines of the card, and what does not fit ends with an
    // ellipsis. The first panel's action is short, its dialogue long and of several lines.
    h.app.prefs.card_width = boards::CARD_WIDTH;
    let long = "Someone is out there in the dark.\nThey call again, louder, and the hall answers with nothing but their own voice coming back from far away.";
    h.app.run("panel.set", json!({ "shot": shot.0, "frame": 0, "dialogue": long }));
    h.frame(vec![]);
    let texts: Vec<(usize, bool)> = h.app.cards_view.card_texts.iter().filter(|(_, frame, ..)| *frame == 0).map(|(.., rows, cut)| (*rows, *cut)).collect();
    assert_eq!((texts, &h.app.error), (vec![(1, false), (2, true)], &None));
    // The cards one under another, one with nothing written of it takes no room for it.
    let texts_of = |h: &mut Harness, frame: u32, action: &str, dialogue: &str| {
        h.app.run("panel.set", json!({ "shot": shot.0, "frame": frame, "action": action, "dialogue": dialogue }));
        h.frame(vec![]);
        h.app.cards_view.cards.iter().map(|(.., rect)| *rect).collect::<Vec<Rect>>()
    };
    let cards = texts_of(&mut h, 18, " ", "");
    let bare = cards[1].height();
    assert!(cards[0].bottom() < cards[1].top() && bare + 50.0 < cards[0].height(), "{cards:?}");
    // One of the two texts takes the room of one.
    let one = texts_of(&mut h, 18, "", "Who is there?")[1].height();
    assert!(bare < one && one < cards[0].height(), "{bare} {one} {cards:?}");
    // Side by side they line up, as tall as what is written of any of them asks for.
    h.app.prefs.card_width = 100.0;
    let cards = texts_of(&mut h, 18, "", "");
    assert!(cards[0].top() == cards[1].top() && cards[0].height() == cards[1].height(), "{cards:?}");
    let cards = texts_of(&mut h, 0, "", "");
    assert!(cards[0].top() == cards[1].top() && cards[0].height() < one, "{cards:?}");
    // The length is written after the shot's name only where there is room for both, and a
    // name too long for the card is cut off.
    let heads = |h: &mut Harness, width: f32, name: &str| {
        h.app.prefs.card_width = width;
        h.app.run("shot.rename", json!({ "shot": shot.0, "name": name }));
        h.frame(vec![]);
        h.app.cards_view.card_heads.clone()
    };
    assert_eq!(heads(&mut h, 240.0, "Hall")[0], (false, true));
    assert_eq!(heads(&mut h, 80.0, "Hall")[0], (false, false));
    assert_eq!(heads(&mut h, 80.0, "Damagefront-upright")[0], (true, false));
    assert_eq!((heads(&mut h, 400.0, "Damagefront-upright")[0], &h.app.error), ((false, true), &None));
}

#[test]
fn the_report_window_shows_doubtful_names_and_puts_them_right_in_the_shots() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    // Two shots with a board each, whose pegs are named nearly alike.
    run(&mut h, "layer.new");
    h.drag();
    let first = h.app.shot.unwrap();
    let peg_of = |h: &Harness| h.app.shot().unwrap().layer(h.app.layer.unwrap()).unwrap().parent.unwrap();
    let huhu = peg_of(&h);
    h.app.run("peg.rename", json!({ "peg": huhu.0, "name": "Huhu-P" }));
    let second = second_shot(&mut h);
    h.app.layer = h.app.shot().unwrap().layers.iter().find(|layer| layer.name == "Character").map(|layer| layer.id);
    h.drag();
    let hunu = peg_of(&h);
    h.app.run("peg.rename", json!({ "peg": hunu.0, "name": "Hunu-P" }));
    assert_eq!(h.app.error, None);
    run(&mut h, "storyboard.exportReport");
    let wait = |h: &mut Harness| {
        let from = std::time::Instant::now();
        h.frame(vec![]);
        while h.app.report.busy() && from.elapsed().as_secs() < 20 {
            recorder::wait(5);
            h.frame(vec![]);
        }
        (0..40).for_each(|_| h.frame(vec![]));
    };
    wait(&mut h);
    let columns = |h: &Harness| h.app.report.looked.as_ref().unwrap().report(&h.app.report.counted_as).things;
    assert!(columns(&h).contains(&"Huhu".to_string()) && columns(&h).contains(&"Hunu".to_string()), "{:?}", columns(&h));
    let looked = h.app.report.looked.clone().unwrap();
    let doubts = looked.doubts(&h.app.report.counted_as);
    let doubt = |peg: PegId| doubts[looked.things.iter().position(|thing| thing.node == peg.0).unwrap()].clone();
    assert_eq!((doubt(huhu), doubt(hunu)), (Some(iskra_export::Doubt::Like("Hunu".into())), Some(iskra_export::Doubt::Like("Huhu".into()))));
    // A click on a shot's name goes to it, with the board in hand.
    let row = |h: &Harness, peg: PegId| *h.app.report.rows.iter().find(|(node, ..)| *node == peg.0).unwrap();
    let at = row(&h, huhu).1.center();
    click(&mut h, at);
    assert_eq!((h.app.shot, h.app.layer.map(|layer| h.app.shot().unwrap().layer(layer).unwrap().parent)), (Some(first), Some(Some(huhu))));
    // Counted as the other from its list: another name is typed there, and Enter keeps it.
    wait(&mut h);
    let at = row(&h, hunu).2.center();
    click(&mut h, at);
    wait(&mut h);
    let field = h.app.report.field.expect("the list has a field").center();
    click(&mut h, field);
    h.frame(vec![Event::Text("Huhu".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    wait(&mut h);
    assert_eq!((h.app.report.counted_as.get(&hunu.0).map(String::as_str), h.app.report.open), (Some("Huhu"), true));
    assert!(!columns(&h).contains(&"Hunu".to_string()), "{:?}", columns(&h));
    // Written with the names put into the shots: one step, and nothing is doubted after.
    let path = dir.path().join("report.xlsx");
    h.app.prefs.report_rename = true;
    h.app.report_to(path.clone());
    wait(&mut h);
    assert!(std::fs::read(&path).unwrap().starts_with(b"PK"));
    assert!(!h.app.report.open, "the window closes once the file is written");
    let name = |h: &Harness, shot: ShotId, peg: PegId| h.app.session.project().shot(shot).unwrap().peg(peg).unwrap().name.clone();
    assert_eq!((name(&h, first, huhu), name(&h, second, hunu)), ("Huhu-P".to_string(), "Huhu-P".to_string()));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Rename for the Report"), &None));
    h.app.session.undo();
    assert_eq!(name(&h, second, hunu), "Hunu-P");
    // Where it can't be written, the window stays and says why.
    h.app.prefs.report_rename = false;
    run(&mut h, "storyboard.exportReport");
    wait(&mut h);
    h.app.report_to(dir.path().join("no such folder").join("report.xlsx"));
    wait(&mut h);
    assert!(h.app.report.open && h.app.error.is_none(), "{:?}", h.app.error);
}

#[test]
fn the_layout_window_shows_a_shots_picture_and_writes_them_all() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    h.drag();
    let first = h.app.shot.unwrap();
    let second = second_shot(&mut h);
    run(&mut h, "storyboard.exportLayout");
    let wait = |h: &mut Harness| {
        let from = std::time::Instant::now();
        h.frame(vec![]);
        while !h.app.layout_window.settled() && from.elapsed().as_secs() < 20 {
            recorder::wait(5);
            h.frame(vec![]);
        }
        h.frame(vec![]);
    };
    wait(&mut h);
    assert!(h.app.layout_window.open && h.app.layout_window.made == 1, "{} {:?}", h.app.layout_window.made, h.app.error);
    // Made again for what changes it, and not for what does not.
    h.app.prefs.layout_options.pattern = "{shot}_bg".to_string();
    wait(&mut h);
    assert_eq!(h.app.layout_window.made, 1, "its name is not in the picture");
    h.app.prefs.layout_options.expand = 50.0;
    wait(&mut h);
    assert_eq!(h.app.layout_window.made, 2);
    // All the shots, those selected on the timeline, or the one in hand.
    let asked = |h: &Harness| {
        let project = h.app.session.project().clone();
        let board = project.storyboard(h.app.storyboard.unwrap()).unwrap();
        h.app.asked_layouts(&project, board).iter().map(|layout| layout.shot).collect::<Vec<_>>()
    };
    assert_eq!(asked(&h), [first, second]);
    h.app.prefs.layout_range = layout_window::Range::Current;
    assert_eq!(asked(&h), [h.app.shot.unwrap()]);
    (h.app.storyboard_view.picked_shots, h.app.storyboard_view.picked_sounds) = (vec![first], Vec::new());
    h.app.prefs.layout_range = layout_window::Range::Selected;
    assert_eq!(asked(&h), [first]);
    h.app.storyboard_view.picked_shots.clear();
    wait(&mut h);
    assert_eq!(asked(&h), [first, second], "all, with none selected");
    assert_eq!(h.app.prefs.layout_range, layout_window::Range::Selected, "and it is what is wanted again when some are");
    h.app.prefs.layout_range = layout_window::Range::All;
    // Written, the window closes; where they can't be, it stays.
    h.app.prefs.layout_options.scale = 10.0;
    let project = h.app.session.project().clone();
    let layouts = h.app.asked_layouts(&project, project.storyboard(h.app.storyboard.unwrap()).unwrap());
    let blocked = dir.path().join("a file");
    std::fs::write(&blocked, b"").unwrap();
    h.app.write_layouts(layouts.clone(), blocked);
    wait(&mut h);
    assert!(h.app.layout_window.open && h.app.error.is_none());
    let folder = dir.path().join("Layouts");
    h.app.write_layouts(layouts, folder.clone());
    wait(&mut h);
    assert!(!h.app.layout_window.open, "{:?}", h.app.error);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
    assert!(folder.join("Shot_01_bg.png").is_file());
    // What was chosen is kept: the folder for this project's file alone, all of it through a
    // restart, and through closing the window.
    let file = dir.path().join("film.iskra");
    h.app.run("file.saveAs", json!({ "path": file }));
    assert_eq!(h.app.layout_folder(), Some(dir.path().join("Layouts")), "beside its file to begin with");
    let chosen = dir.path().join("for the painter");
    h.app.set_layout_folder(chosen.clone());
    h.app.prefs.layout_range = layout_window::Range::Current;
    h.app.prefs.layout_options.format = iskra_export::LayoutFormat::Psd;
    run(&mut h, "storyboard.exportLayout");
    assert_eq!((h.app.layout_folder(), h.app.prefs.layout_range), (Some(chosen.clone()), layout_window::Range::Current));
    let kept = dir.path().join("prefs.json");
    h.app.prefs.save(&kept).unwrap();
    let again: prefs::Preferences = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!((again.layout_folders.get(&file), again.layout_range), (Some(&chosen), layout_window::Range::Current));
    assert_eq!(again.layout_options, h.app.prefs.layout_options);
}

#[test]
fn the_storyboard_pdf_window_shows_a_page_and_writes_the_pdf() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    h.drag();
    // In the File menu, under Export.
    let file = h.app.menu_bar().into_iter().find(|(title, _)| title == "File").unwrap().1;
    let export = file.iter().find_map(|node| match node {
        menus::MenuNode::Menu { title, items, .. } if title == "Export" => Some(items.clone()),
        _ => None,
    });
    let titles: Vec<String> = export
        .expect("an Export menu")
        .iter()
        .filter_map(|node| if let menus::MenuNode::Item(item) = node { Some(item.title.clone()) } else { None })
        .collect();
    assert_eq!(titles, ["Storyboard PDF…", "Storyboard Report…", "Layout…"]);
    run(&mut h, "storyboard.exportPdf");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.app.print.open);
    // The page's picture is made once, and again when the options change.
    let made = h.app.print.made;
    assert!(made >= 1, "a page is shown");
    h.frame(vec![]);
    assert_eq!(h.app.print.made, made, "not on every frame");
    h.app.print.options = iskra_export::pages::PageOptions::of(iskra_export::pages::Mode::Script);
    h.frame(vec![]);
    assert_eq!(h.app.print.made, made + 1);
    // What is set is kept as a preset, in the preferences, and set again from it.
    h.app.print.save_preset("Read-through");
    h.frame(vec![]);
    assert_eq!(h.app.prefs.print_presets.iter().map(|preset| preset.name.as_str()).collect::<Vec<_>>(), ["Read-through"]);
    assert_eq!(h.app.print.preset_in_use(), Some(0));
    h.app.print.options.rows = 2;
    h.frame(vec![]);
    assert_eq!(h.app.print.preset_in_use(), None, "changed since");
    h.app.print.apply_preset(0);
    h.frame(vec![]);
    assert_eq!((h.app.prefs.print_options.rows, h.app.print.preset_in_use()), (4, Some(0)), "and kept in the preferences");
    // Kept under the same name, it is that preset again, not a second.
    h.app.print.options.grey = true;
    h.frame(vec![]);
    h.app.print.save_preset("Read-through");
    h.frame(vec![]);
    assert!(h.app.prefs.print_presets.len() == 1 && h.app.prefs.print_presets[0].options.grey);
    // Export writes it on a thread of its own, the window going on meanwhile.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Hall.pdf");
    h.app.print.pngs = true;
    h.app.print_to(path.clone());
    assert!(h.app.print.busy());
    let started = std::time::Instant::now();
    while h.app.print.busy() && started.elapsed().as_secs() < 30 {
        h.frame(vec![]);
        recorder::wait(10);
    }
    assert_eq!(&h.app.error, &None);
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));
    assert!(dir.path().join("Hall_01.png").is_file());
    assert!(h.app.print.said.as_deref().is_some_and(|said| said.starts_with("Written: ")), "{:?}", h.app.print.said);
}

#[test]
fn the_cards_of_the_panels_view_are_tinted_as_their_shots_clips_are() {
    let (mut h, first, second) = two_shots();
    h.app.run("shot.setScene", json!({ "shots": [first.0], "scene": "SC010" }));
    h.app.run("shot.setScene", json!({ "shots": [first.0, second.0], "sequence": "SQ01" }));
    h.app.open_panel(Panel::Panels);
    (h.app.prefs.panel_notes, h.app.prefs.card_width) = (false, 80.0);
    for _ in 0..4 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.cards_view.card_tints.clone(), &h.app.error), (vec![], &None), "coloured by nothing");
    let colour = |name: &str| {
        let [r, g, b] = scenes::made(name);
        egui::Color32::from_rgb(r, g, b)
    };
    // By scene: the second shot is in none.
    h.app.prefs.clip_colours.by = scenes::ColourBy::Scene;
    h.frame(vec![]);
    assert_eq!(h.app.cards_view.card_tints, [(first, colour("SC010"))]);
    assert_eq!(h.app.storyboard_view.clip_fills, h.app.cards_view.card_tints, "as the clips are");
    h.app.prefs.clip_colours.by = scenes::ColourBy::Sequence;
    h.frame(vec![]);
    assert_eq!(h.app.cards_view.card_tints, [(first, colour("SQ01")), (second, colour("SQ01"))]);
}

#[test]
fn a_card_of_the_panels_view_dragged_takes_its_shot_to_where_it_is_let_go() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let first = h.app.shot.unwrap();
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Split(first, 20)]);
    let second = h.app.session.project().storyboards[0].clips()[1].shot;
    h.app.item_actions(&ctx, vec![items::Action::Split(second, 34)]);
    assert_eq!(cut(&h), "Shot_01 0-20, Shot_02 20-34, Shot_03 34-48");
    // Small cards side by side, the notes folded, so that all are in sight.
    h.app.open_panel(Panel::Panels);
    (h.app.prefs.panel_notes, h.app.prefs.card_width) = (false, 80.0);
    for _ in 0..4 {
        h.frame(vec![]);
    }
    let cards = h.app.cards_view.cards.clone();
    assert_eq!(cards[0].2.top(), cards[1].2.top(), "side by side: {cards:?}");
    let card = |h: &Harness, name: &str| {
        let shot = h.app.session.project().shots.iter().find(|shot| shot.name == name).unwrap().id;
        h.app.cards_view.cards.iter().find(|(of, ..)| *of == shot).expect("a card of the shot").2
    };
    // The first, let go on the right half of the last, goes after it; the playhead stays
    // on the frame of the open shot it was on.
    h.app.item_actions(&ctx, vec![items::Action::Seek(5)]);
    h.frame(vec![]);
    let (from, onto) = (card(&h, "Shot_01"), card(&h, "Shot_03"));
    h.drag_between(from.center(), onto.right_center() - egui::vec2(10.0, 0.0));
    assert_eq!(
        (cut(&h).as_str(), h.app.session.history().undo_label(), &h.app.error),
        ("Shot_02 0-14, Shot_03 14-28, Shot_01 28-48", Some("Move Shot"), &None)
    );
    assert_eq!(h.app.film_frame, 33);
    // Let go on the left half of the first, it is first again, in one step.
    let (from, onto) = (card(&h, "Shot_01"), card(&h, "Shot_02"));
    h.drag_between(from.center(), onto.left_center() + egui::vec2(10.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-20, Shot_02 20-34, Shot_03 34-48");
    h.app.session.undo();
    assert_eq!(cut(&h), "Shot_02 0-14, Shot_03 14-28, Shot_01 28-48");
    h.app.session.redo();
    // A gap stays where it was among the shots that take each other's places.
    h.app.run("storyboard.moveClip", json!({ "shot": h.app.session.project().storyboards[0].clips()[2].shot.0, "start": 40 }));
    h.frame(vec![]);
    let (from, onto) = (card(&h, "Shot_03"), card(&h, "Shot_01"));
    h.drag_between(from.center(), onto.left_center() + egui::vec2(10.0, 0.0));
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_03 0-14, Shot_01 14-34, Shot_02 40-54", &None));
    // Let go where it was, or off the cards, nothing moves.
    let from = card(&h, "Shot_03");
    h.drag_between(from.center(), from.center() + egui::vec2(20.0, 0.0));
    h.drag_between(card(&h, "Shot_01").center(), Pos2::new(5.0, 5.0));
    assert_eq!(cut(&h), "Shot_03 0-14, Shot_01 14-34, Shot_02 40-54");
    // Large cards are one under another: let go on the top half of the first, the second
    // goes before it.
    h.app.prefs.card_width = boards::CARD_WIDTH;
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let (from, onto) = (card(&h, "Shot_01"), card(&h, "Shot_03"));
    assert!(from.top() > onto.bottom(), "in a column: {from:?} {onto:?}");
    h.drag_between(from.center_top() + egui::vec2(0.0, 30.0), onto.center_top() + egui::vec2(0.0, 30.0));
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_01 0-20, Shot_03 20-34, Shot_02 40-54", &None));
}

#[test]
fn a_shot_is_split_at_the_playhead_and_merged_with_the_next_from_the_storyboard_menu() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let first = h.app.shot.unwrap();
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(20)]);
    h.frame(vec![]);
    run(&mut h, "shot.split");
    h.frame(vec![]);
    // The playhead's frame is the new shot's first, so that is the shot in hand now.
    let second = h.app.session.project().shots[1].id;
    assert_eq!((cut(&h).as_str(), h.app.shot, h.app.tools.frame, &h.app.error), ("Shot_01 0-20, Shot_02 20-48", Some(second), 20, &None));
    // Merged from the first, they are one again, and a mark says where the join is.
    h.app.item_actions(&ctx, vec![items::Action::Seek(5)]);
    h.frame(vec![]);
    assert_eq!(h.app.shot, Some(first));
    run(&mut h, "shot.merge");
    h.frame(vec![]);
    assert_eq!((cut(&h).as_str(), h.app.session.project().shots.len(), &h.app.error), ("Shot_01 0-48", 1, &None));
    assert_eq!(h.app.storyboard_view.panel_marks.iter().map(|(_, frame, _)| *frame).collect::<Vec<_>>(), [20]);
    // With nothing after it, there is nothing to merge with, and it is said.
    run(&mut h, "shot.merge");
    assert!(h.app.error.as_deref().is_some_and(|error| error.contains("no shot follows")), "{:?}", h.app.error);
    // The keys for it are in every keymap.
    press(&mut h, Modifiers { command: true, shift: true, ..Modifiers::NONE }, Key::N);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-96");
}

#[test]
fn a_new_project_has_nothing_selected_until_a_layer_of_the_page_is() {
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::fresh());
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].clone();
    let (drawing, board) = (shot.layers[0].id, shot.layers[2].id);
    let steps = |h: &Harness| h.app.session.history().entries().len();
    let before = steps(&h);
    // Nothing is selected, and the brush draws on nothing: its pointer says so.
    assert_eq!((h.app.layer, h.app.peg), (None, None));
    h.app.tools.tool = Tool::Brush;
    h.drag();
    h.frame(vec![Event::PointerMoved(Pos2::new(500.0, 350.0))]);
    assert_eq!((steps(&h), h.cursor, &h.app.error), (before, egui::CursorIcon::NotAllowed, &None));
    // The animation layer, selected, is let go of on the Storyboard page, whose boards are
    // others; the top board, Character, selected there, is drawn on.
    h.select_layer();
    assert_eq!(h.app.layer, Some(drawing));
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    assert_eq!((h.app.layer, &h.app.error), (None, &None));
    h.select_layer();
    assert_eq!(h.app.layer, Some(board));
    let on = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Viewport)).expect("the viewer is shown").content.center();
    h.drag_between(on, on + egui::vec2(40.0, 0.0));
    let painted = h.app.session.project().shots[0].layer(board).unwrap().drawings.len();
    assert_eq!((painted, &h.app.error), (1, &None));
}

#[test]
fn the_storyboard_timelines_names_are_dragged_wider_and_its_zoom_is_kept_and_holds_the_playhead() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    second_shot(&mut h);
    h.frame(vec![]);
    // The column's edge dragged 100 points to the right: the frames begin as far to the
    // right, and the preferences keep the width.
    let (edge, was) = (h.app.storyboard_view.names_edge.expect("the column has its edge"), h.app.storyboard_view.origin.x);
    h.drag_between(edge.center(), edge.center() + egui::vec2(100.0, 0.0));
    h.frame(vec![]);
    let moved = h.app.storyboard_view.origin.x - was;
    assert!(
        (moved - 100.0).abs() < 8.0 && h.app.prefs.storyboard_names.is_some_and(|wide| (wide - 250.0).abs() < 8.0),
        "{moved} {:?}",
        h.app.prefs.storyboard_names
    );
    // Zoomed in, and in again, the playhead's frame stays where it is in the window, and
    // the preferences keep the zoom.
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(40)]);
    h.app.prefs.storyboard_zoom = Some(16.0);
    h.frame(vec![]);
    h.frame(vec![]);
    let playhead = |h: &Harness, width: f32| h.app.storyboard_view.origin.x + width * 40.0;
    let at = playhead(&h, 16.0);
    h.app.prefs.storyboard_zoom = Some(24.0);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!((playhead(&h, 24.0) - at).abs() < 1.5, "{} {at}", playhead(&h, 24.0));
    assert_eq!((h.app.storyboard_view.frame_width, &h.app.error), (Some(24.0), &None));
}

#[test]
fn a_transition_is_a_band_on_the_cut_and_the_film_plays_through_it_mixed() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let first = h.app.shot.unwrap();
    let ctx = h.ctx.clone();
    // Two shots with handles on both sides of their cut: one shot, split.
    h.app.item_actions(&ctx, vec![items::Action::Seek(24)]);
    h.frame(vec![]);
    run(&mut h, "shot.split");
    h.frame(vec![]);
    let second = h.app.shot.unwrap();
    assert!(second != first);
    // A dissolve on the first shot's end lies across the cut, half before it and half after.
    let dissolve = json!({ "shot": first.0, "edge": "end", "kind": "crossDissolve", "length": 8 });
    h.app.item_actions(&ctx, vec![items::Action::Run("storyboard.setTransition", dissolve)]);
    h.frame(vec![]);
    let [(of, iskra_model::Edge::End, band)] = h.app.storyboard_view.transitions[..] else { panic!("one band: {:?}", h.app.storyboard_view.transitions) };
    let x = |frame: f32| h.app.storyboard_view.origin.x + 3.0 * frame;
    assert!(of == first && (band.left() - x(20.0)).abs() < 0.5 && (band.right() - x(28.0)).abs() < 0.5, "{band:?}");
    // Dragged outwards by two frames, it is four frames longer: two on each side.
    let grip = band.right_center() - egui::vec2(3.0, 0.0);
    h.drag_between(grip, grip + egui::vec2(6.0, 0.0));
    let length = |h: &Harness| h.app.session.project().storyboards[0].transitions[0].length;
    assert_eq!((length(&h), h.app.session.history().undo_label(), &h.app.error), (12, Some("Set Transition"), &None));

    // A shot dragged a little way into the one beside it is joined to it by a dissolve
    // over the frames where they overlap: each is shortened by half of them, which are
    // then its handles, and the cut is in the middle.
    h.app.item_actions(&ctx, vec![items::Action::Run("storyboard.removeTransition", json!({ "shot": first.0, "edge": "end" }))]);
    h.app.run("storyboard.moveClip", json!({ "shot": second.0, "start": 40 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let from = clip(&h, second).center();
    h.drag_between(from, from - egui::vec2(60.0, 0.0));
    let joined = h.app.session.project().storyboards[0].clone();
    assert_eq!((cut(&h).as_str(), joined.transitions.len(), length(&h), &h.app.error), ("Shot_01 0-22, Shot_02 22-44", 1, 4, &None));
    assert_eq!((joined.clips()[0].out_point, joined.clips()[1].in_point), (22, 26), "two frames off each");
    assert_eq!((joined.lying()[0].start, joined.lying()[0].end), (20, 24), "over the frames that overlapped");
    assert_eq!(h.app.session.history().undo_label(), Some("Add Transition"));
    // The other way: the first shot dragged into the start of the second.
    h.app.session.undo();
    h.app.run("storyboard.moveClip", json!({ "shot": second.0, "start": 60 }));
    h.frame(vec![]);
    h.frame(vec![]);
    let from = clip(&h, first).center();
    h.drag_between(from, from + egui::vec2(3.0 * 42.0, 0.0));
    let joined = h.app.session.project().storyboards[0].clone();
    assert_eq!((cut(&h).as_str(), length(&h), &h.app.error), ("Shot_01 42-63, Shot_02 63-84", 6, &None));
    assert_eq!((joined.clips()[0].out_point, joined.clips()[1].in_point), (21, 27));
    // Back to the two shots touching, with a dissolve of twelve frames, to play through.
    h.app.session.undo();
    h.app.session.undo();
    h.app.session.undo();
    h.app.run("storyboard.moveClip", json!({ "shot": second.0, "start": 24 }));
    h.app.run("storyboard.setTransition", json!({ "shot": first.0, "edge": "end", "kind": "crossDissolve", "length": 12 }));
    h.frame(vec![]);

    // Inside the transition the viewer shows the two shots mixed, standing still as when
    // the film plays, and both are in memory for it; before it, the shot in hand.
    h.app.item_actions(&ctx, vec![items::Action::Seek(15)]);
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_none());
    h.app.item_actions(&ctx, vec![items::Action::Seek(22)]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_some() && h.app.mixing.len() == 2 && h.app.viewport.mixed_shown);
    // While the pen is down the shot in hand is seen alone, so that what is drawn is seen.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let shot = h.app.shot.unwrap();
    let board = h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap();
    h.app.layer = Some(LayerId(board));
    h.app.tools.tool = Tool::Brush;
    h.frame(vec![]);
    let on = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Viewport)).expect("the viewer is shown").content.center();
    h.frame(vec![Event::PointerMoved(on)]);
    h.frame(vec![button(on, true)]);
    h.frame(vec![Event::PointerMoved(on + egui::vec2(30.0, 0.0))]);
    h.frame(vec![Event::PointerMoved(on + egui::vec2(40.0, 0.0))]);
    assert!(!h.app.viewport.mixed_shown, "the stroke is seen: {:?}", h.app.error);
    h.frame(vec![button(on + egui::vec2(30.0, 0.0), false)]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.mixed_shown && h.app.error.is_none());
    // The View menu's switch off, standing still shows the shot in hand, as before.
    run(&mut h, "view.mixAtRest");
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_none() && !h.app.prefs.mix_at_rest);
    run(&mut h, "view.mixAtRest");
    h.app.item_actions(&ctx, vec![items::Action::Seek(15)]);
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_none());
    run(&mut h, "playback.toggle");
    let (mut inside, mut after) = (0, 0);
    for _ in 0..80 {
        h.frame(vec![]);
        match h.app.film_frame {
            18..30 => {
                inside += 1;
                let loaded = |shot: ShotId| h.app.session.project().shot(shot).is_some_and(|shot| shot.loaded);
                assert!(h.app.viewport.input.mixed.is_some() && loaded(first) && loaded(second), "at {}", h.app.film_frame);
            }
            30.. => {
                after += 1;
                assert!(h.app.viewport.input.mixed.is_none() && h.app.mixing.is_empty(), "at {}", h.app.film_frame);
            }
            _ => {}
        }
    }
    assert!(inside > 4 && after > 0 && h.app.mixes.len() >= 4, "{inside} {after} {}", h.app.mixes.len());
    // The Export page's player shows it mixed too, standing still as when it plays, made
    // anew of what the export renders: not the Storyboard page's picture of the boards.
    h.app.playing = None;
    run(&mut h, "page.export");
    h.app.set_playhead(15);
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_none());
    let made = h.app.mixes.get(&22).map(|(of, _)| of.3.clone());
    h.app.set_playhead(22);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.input.mixed.is_some() && h.app.viewport.mixed_shown && h.app.mixing.len() == 2);
    assert_ne!(h.app.mixes.get(&22).map(|(of, _)| of.3.clone()), made);
    run(&mut h, "page.storyboard");
    // Its menu's last word takes it away.
    h.app.item_actions(&ctx, vec![items::Action::Run("storyboard.removeTransition", json!({ "shot": first.0, "edge": "end" }))]);
    h.frame(vec![]);
    assert!(h.app.storyboard_view.transitions.is_empty());
}

/// Ctrl (Cmd) and the wheel over the frames zoom the storyboard timeline as they do the
/// animation timeline, the playhead's frame staying where it is, and in past 800%.
#[test]
fn the_storyboard_timeline_zooms_by_ctrl_and_the_wheel_past_eight_hundred_percent() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    second_shot(&mut h);
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(20)]);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let width = |h: &Harness| h.app.storyboard_view.frame_width.unwrap_or(3.0);
    let playhead = |h: &Harness| h.app.storyboard_view.origin.x + width(h) * 20.0;
    let over = clip(&h, h.app.session.project().shots[0].id).center();
    let at = playhead(&h);
    h.frame(vec![Event::PointerMoved(over)]);
    h.frame(vec![Event::Zoom(2.0)]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!((width(&h) - 6.0).abs() < 0.01 && h.app.prefs.storyboard_zoom.is_some(), "{}", width(&h));
    assert!((playhead(&h) - at).abs() < 1.5, "{} {at}", playhead(&h));
    // Past 800%, a frame 24 points wide, up to its widest.
    for _ in 0..8 {
        h.frame(vec![Event::Zoom(4.0)]);
    }
    assert_eq!(width(&h), *items::ZOOM.end());
    assert!(*items::ZOOM.end() > 24.0);
}

#[test]
fn the_storyboard_timeline_zooms_and_a_dragged_shot_is_caught_by_its_neighbours_end() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    let away = |h: &mut Harness| {
        h.app.run("storyboard.moveClip", json!({ "shot": second.0, "start": 60 }));
        h.frame(vec![]);
        h.frame(vec![]);
    };
    // Let go two frames short of the first shot's end, the shot goes to it.
    away(&mut h);
    let from = clip(&h, second).center();
    h.drag_between(from, from - egui::vec2(30.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72");
    // Without snapping it stays where it was let go.
    away(&mut h);
    h.app.switches.snap = false;
    h.drag_between(from, from - egui::vec2(30.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 50-74");
    // Zoomed to six points a frame, a clip is twice as wide, and a drag moves half as far.
    let narrow = clip(&h, second).width();
    h.app.prefs.storyboard_zoom = Some(6.0);
    h.frame(vec![]);
    h.frame(vec![]);
    let wide = clip(&h, second);
    assert!((wide.width() - (2.0 * narrow + 2.0)).abs() < 0.5, "{narrow} {}", wide.width());
    h.drag_between(wide.center(), wide.center() + egui::vec2(30.0, 0.0));
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 55-79");
}

#[test]
fn with_snapping_a_dragged_playhead_is_caught_on_the_storyboard_timeline() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72");
    let ruler = |h: &Harness, frame: f32| h.app.storyboard_view.origin + egui::vec2(frame * 3.0 + 1.0, 6.0);
    // Let go two frames short of the cut, the playhead is on it.
    let (from, to) = (ruler(&h, 10.0), ruler(&h, 46.0));
    h.drag_between(from, to);
    assert_eq!((h.app.film_frame, h.app.shot), (48, Some(second)));
    // A click goes where it is clicked.
    click(&mut h, to);
    assert_eq!(h.app.film_frame, 46);
    // A marker catches it, and so does a drawing of the shot it comes to.
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("storyboard.setMarker", json!({ "storyboard": board.0, "frame": 20 }));
    let (from, to) = (ruler(&h, 4.0), ruler(&h, 22.0));
    h.drag_between(from, to);
    assert_eq!(h.app.film_frame, 20);
    let at = ruler(&h, 58.0);
    click(&mut h, at);
    run(&mut h, "layer.new");
    h.drag();
    let (from, to) = (ruler(&h, 30.0), ruler(&h, 60.0));
    h.drag_between(from, to);
    assert_eq!((h.app.film_frame, h.app.tools.frame), (58, 10), "the drawing starts on the shot's frame 10");
    // Without snapping it stays where it was let go.
    h.app.switches.snap = false;
    h.drag_between(from, to);
    assert_eq!(h.app.film_frame, 60);
}

#[test]
fn the_rows_of_the_storyboard_have_switches_that_hide_and_lock() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    h.select_layer();
    h.drag();
    let board = h.app.layer.unwrap();
    let drawn = |h: &Harness| h.app.session.history().entries().len();
    let switch = |h: &Harness, row: &str, what: &str| {
        let found = h.app.storyboard_view.switches.iter().find(|(name, kind, _)| name == row && *kind == what);
        found.unwrap_or_else(|| panic!("{row} has no {what}: {:?}", h.app.storyboard_view.switches)).2.center()
    };
    assert!(h.app.viewport.tiles_shown() > 0);
    // Hidden, the layer is not in the viewer, and the pen leaves it alone.
    let eye = switch(&h, "Character", "hide");
    click(&mut h, eye);
    h.frame(vec![]);
    let steps = drawn(&h);
    h.drag();
    let hidden = |h: &Harness| h.app.session.project().shot(h.app.shot.unwrap()).unwrap().hidden.iter().copied().collect::<Vec<_>>();
    assert!(hidden(&h) == [board.0] && h.app.viewport.tiles_shown() == 0 && drawn(&h) == steps);
    click(&mut h, eye);
    h.frame(vec![]);
    assert!(hidden(&h).is_empty() && h.app.viewport.tiles_shown() > 0);
    // Hidden on the Animation timeline by the peg that carries it, the peg's eye here says so
    // and shows it again; the board's own leaves it hidden.
    let shot = h.app.shot.unwrap();
    let peg = h.app.session.project().layer(board).unwrap().parent.expect("a board has its peg");
    let steps = drawn(&h);
    h.app.run("shot.setHidden", json!({ "node": peg.0, "hidden": true }));
    (0..40).for_each(|_| h.frame(vec![]));
    assert_eq!((hidden(&h), h.app.viewport.tiles_shown()), (vec![peg.0], 0));
    let name = h.app.session.project().shot(shot).unwrap().peg(peg).unwrap().name.clone();
    let of_peg = switch(&h, &name, "hide");
    click(&mut h, of_peg);
    h.frame(vec![]);
    assert!(hidden(&h).is_empty() && h.app.viewport.tiles_shown() > 0 && drawn(&h) > steps);
    let steps = drawn(&h);
    (0..40).for_each(|_| h.frame(vec![]));
    // Locked, it is seen and not drawn on.
    let lock = switch(&h, "Character", "lock");
    click(&mut h, lock);
    h.frame(vec![]);
    h.drag();
    assert!(h.app.viewport.tiles_shown() > 0 && h.app.viewport.input.locked.is_some() && drawn(&h) == steps);
    click(&mut h, lock);
    h.frame(vec![]);
    h.drag();
    assert!(drawn(&h) > steps);
    // With the shot track locked, a shot is not dragged away.
    let lock = switch(&h, "Shots", "lock");
    click(&mut h, lock);
    let before = cut(&h);
    let from = clip(&h, second).center();
    h.drag_between(from, from + egui::vec2(60.0, 0.0));
    assert_eq!(cut(&h), before);
    click(&mut h, lock);
    h.drag_between(from, from + egui::vec2(60.0, 0.0));
    assert_ne!(cut(&h), before);
}

#[test]
fn the_storyboard_timeline_has_one_playhead_that_runs_along_the_film() {
    let mut h = Harness::new();
    let first = h.app.shot.unwrap();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    // The second shot is trimmed to start on its frame 6, and moved to leave a gap.
    h.app.run("storyboard.trimClip", json!({ "shot": second.0, "in": 6 }));
    h.app.run("storyboard.moveClip", json!({ "shot": second.0, "start": 60 }));
    h.frame(vec![]);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 60-78");

    // Clicking the ruler puts the playhead there. The shot under it is the one worked on,
    // at the frame the playhead is at in it.
    let ruler = |h: &Harness, frame: f32| h.app.storyboard_view.origin + egui::vec2(frame * 3.0 + 1.0, 6.0);
    let at = ruler(&h, 10.0);
    click(&mut h, at);
    assert_eq!((h.app.film_frame, h.app.shot, h.app.tools.frame, h.app.in_gap), (10, Some(first), 10, false));
    let at = ruler(&h, 64.0);
    click(&mut h, at);
    assert_eq!((h.app.shot, h.app.tools.frame), (Some(second), 10), "four frames into the cut, which starts on the shot's frame 6");
    // Drawing in the viewer draws on that frame of that shot.
    run(&mut h, "layer.new");
    h.drag();
    let boards = h.app.session.project().shot(second).unwrap().layers[0].clone();
    assert_eq!(boards.exposure.runs().iter().map(|r| (r.start, r.len)).collect::<Vec<_>>(), [(10, 1)]);

    // Between shots the film is black, and there is nothing to draw on.
    let at = ruler(&h, 52.0);
    click(&mut h, at);
    assert!(h.app.in_gap && h.app.viewport.input.black);
    let steps = h.app.session.history().entries().len();
    h.drag();
    assert_eq!(h.app.session.history().entries().len(), steps);

    // The frame keys step along the film, across the cut.
    let at = ruler(&h, 59.0);
    click(&mut h, at);
    run(&mut h, "frame.next");
    assert_eq!((h.app.film_frame, h.app.shot, h.app.tools.frame, h.app.in_gap), (60, Some(second), 6, false));
    run(&mut h, "frame.previous");
    assert!(h.app.in_gap);

    // Playing plays the film from shot to shot, and stops after the last.
    let at = ruler(&h, 40.0);
    click(&mut h, at);
    run(&mut h, "playback.toggle");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert!(h.app.playing.is_some() && h.app.in_gap, "half a second on, it is in the gap: frame {}", h.app.film_frame);
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.shot, h.app.playing.is_some(), &h.app.error), (Some(second), true, &None), "and then in the second shot, still playing");
    for _ in 0..60 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.film_frame, h.app.playing), (77, None));

    // Back from the Animation page, the playhead is on the frame that was being worked on.
    run(&mut h, "page.animation");
    h.app.tools.frame = 12;
    run(&mut h, "page.storyboard");
    assert_eq!((h.app.film_frame, h.app.tools.frame), (66, 12));
}

#[test]
fn going_to_another_shot_releases_the_one_that_was_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    let first = h.app.shot.unwrap();
    h.drag();
    run(&mut h, "shot.duplicate");
    let second = h.app.shot.unwrap();
    h.app.run("file.saveAs", json!({ "path": dir.path().join("Film.iskra") }));
    h.frame(vec![]);
    let loaded = |h: &Harness, shot| h.app.session.project().shot(shot).unwrap().loaded;
    assert!(loaded(&h, first) && loaded(&h, second), "a project made in this session is all in memory");

    // Each shot is released when it is left and loaded when it is come back to.
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::SelectShot(first)]);
    h.frame(vec![]);
    assert!(loaded(&h, first) && !loaded(&h, second));
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::OpenShot(second)]);
    h.frame(vec![]);
    assert!(!loaded(&h, first) && loaded(&h, second));
    assert_eq!((h.app.page, &h.app.error, h.app.session.is_dirty()), (Page::Animation, &None, false));
    h.select_layer();
    // A shot with changes that are not saved stays in memory.
    h.drag();
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::SelectShot(first)]);
    h.frame(vec![]);
    assert!(loaded(&h, first) && loaded(&h, second));
}

#[test]
fn the_camera_tool_frames_a_shot_on_the_storyboard_page() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    run(&mut h, "page.storyboard");
    run(&mut h, "tool.camera");
    h.frame(vec![]);
    assert_eq!((h.app.page, h.app.tools.tool, h.app.target_peg()), (Page::Storyboard, Tool::Camera, None));
    let viewport = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Viewport)).expect("the page has a viewer").content;
    let (from, steps) = (viewport.center() - egui::vec2(60.0, 20.0), h.app.session.history().entries().len());
    // At home the camera has nothing to drag it by, and the brush is not in hand.
    h.drag_between(from, from + egui::vec2(80.0, 0.0));
    assert_eq!(h.app.session.history().entries().len(), steps);

    // With its peg, a drag pans it, whatever is selected.
    h.app.add_camera_peg();
    let rig = h.app.session.project().shots[0].camera.parent.expect("the camera has its peg");
    (h.app.peg, h.app.layer) = (None, h.app.session.project().shots[0].layers.first().map(|layer| layer.id));
    h.frame(vec![]);
    assert_eq!(h.app.target_peg(), Some(rig));
    h.drag_between(from, from + egui::vec2(80.0, 0.0));
    let (zoom, moved) = (f64::from(h.app.viewport.view.zoom), peg_transform(&h, rig).position);
    assert!((moved[0] - 80.0 / zoom).abs() < 1.0 && moved[1].abs() < 1.0, "{moved:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
    assert_eq!(h.app.error, None);
}

#[test]
fn the_camera_has_a_row_on_the_storyboard_whose_keyframes_are_moved_and_gone_to() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].id;
    assert!(h.app.storyboard_view.camera_keys.is_empty(), "at home, the camera has no keys");
    // With its peg, the camera is keyed where it is, and a move on another frame keys it there.
    h.app.add_camera_peg();
    let rig = h.app.session.project().shots[0].camera.parent.unwrap();
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 4, "withPeg": true }));
    h.app.run("peg.setTransform", json!({ "peg": rig.0, "frame": 20, "position": [60.0, 0.0] }));
    h.frame(vec![]);
    let keys = |h: &Harness| h.app.storyboard_view.camera_keys.clone();
    assert_eq!(keys(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [4, 20]);
    assert_eq!(h.app.storyboard_view.camera_tweens, [(4, 20)], "a line where the camera moves between its keys");
    // Its row is the one named Camera, under the layer's, and a key is 16 frames on, at three points a frame.
    let named = h.app.storyboard_view.names.iter().find(|(name, _)| name == "Camera").expect("the camera has its name").1;
    let (first, second) = (keys(&h)[0].1, keys(&h)[1].1);
    assert!((named.center().y - first.center().y).abs() < 1.0 && (second.center().x - first.center().x - 48.0).abs() < 0.5, "{named:?} {first:?} {second:?}");

    // A click goes to the key's frame; a drag takes it to another, as one step.
    click(&mut h, second.center());
    assert_eq!(h.app.film_frame, 20);
    let steps = h.app.session.history().entries().len();
    h.drag_between(second.center(), second.center() - egui::vec2(8.0 * 3.0, 0.0));
    assert_eq!(keys(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [4, 12]);
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("Move Camera Keyframe"), steps + 1));
    assert_eq!(peg_transform_at(&h, rig, 12).position, [60.0, 0.0], "the camera is where it was keyed, on the new frame");
    // A key is never dragged out of the cut.
    let first = keys(&h)[0].1;
    h.drag_between(first.center(), first.center() - egui::vec2(200.0, 0.0));
    assert_eq!(keys(&h)[0].0, 0);
    assert_eq!(h.app.error, None);
}

#[test]
fn a_boards_peg_is_keyed_on_the_storyboard_and_its_keys_are_on_a_track_of_its_own() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    let board = h.app.layer.unwrap();
    h.drag();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let peg = shot(&h).layer(board).and_then(|layer| layer.parent).expect("a new board has its peg");
    let peg_name = shot(&h).peg(peg).unwrap().name.clone();
    let names = |h: &Harness| h.app.storyboard_view.names.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    // Its row is there before it has keys, as on the Animation timeline.
    assert!(names(&h).contains(&peg_name), "{:?}", names(&h));
    assert!(h.app.storyboard_view.board_keys.is_empty());
    // Moved with the Transform tool, Animate on, on two frames: keyed there.
    h.app.prefs.animate = true;
    run(&mut h, "tool.transform");
    for (frame, to) in [(2, 340.0), (14, 420.0)] {
        h.app.film_frame = frame;
        h.frame(vec![]);
        h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(to, 350.0));
    }
    let keys = |h: &Harness| h.app.storyboard_view.board_keys.iter().filter(|(of, ..)| *of == peg).map(|(_, frame, mark)| (*frame, *mark)).collect::<Vec<_>>();
    assert_eq!(keys(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [2, 14], "{:?}", h.app.error);
    // Keyed, the peg has a track over the board's row, and its keys are on it.
    let row = |h: &Harness, name: &str| h.app.storyboard_view.names.iter().find(|(named, _)| named == name).map(|(_, rect)| *rect);
    let (track, board_row) = (row(&h, &peg_name).expect("the peg's track"), row(&h, &shot(&h).layer(board).unwrap().name).expect("the board's row"));
    assert!(track.center().y < board_row.center().y, "over the board");
    assert!((track.center().y - keys(&h)[0].1.center().y).abs() < 1.0, "on the peg's track");
    // A click goes to a key; a drag moves it, as one step; Delete takes a picked one away.
    let second = keys(&h)[1].1.center();
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, second);
    assert_eq!(h.app.film_frame, 14);
    h.drag_between(second, second + egui::vec2(3.0 * 4.0, 0.0));
    assert_eq!(keys(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [2, 18]);
    assert_eq!(h.app.session.history().undo_label(), Some("Move Keyframe"));
    let first = keys(&h)[0].1.center();
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, first);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(keys(&h).iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [18]);
    assert_eq!(h.app.error, None);
    h.app.run("peg.removeKey", json!({ "peg": peg.0, "frame": 18 }));
    h.frame(vec![]);
    // Bones on the board: its peg's track and a track of the bones under it.
    let bones = json!([{ "angle": 0, "length": 100 }]);
    h.app.run("deformer.new", json!({ "layer": board.0, "origin": [-100, 0], "bones": bones }));
    h.frame(vec![]);
    let chain = shot(&h).layer(board).unwrap().deformer.and_then(|id| shot(&h).deformer(id).cloned()).expect("the bones");
    let (track, board_row) = (row(&h, &peg_name).expect("the peg's track"), row(&h, &shot(&h).layer(board).unwrap().name).unwrap());
    let bones_row = row(&h, &chain.name).expect("the bones' track");
    assert!(track.center().y < board_row.center().y && board_row.center().y < bones_row.center().y);
}

#[test]
fn the_storyboards_rows_are_the_animation_timelines_of_the_boards_folded_and_opened_apart() {
    use timeline::Keyed;
    let mut h = Harness::new();
    // An animation layer under a peg, which has no rows on the Storyboard page.
    run(&mut h, "peg.addParent");
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let animated = h.app.peg.unwrap();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    let one = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let two = h.app.layer.unwrap();
    let pegs = [one, two].map(|layer| shot(&h).layer(layer).unwrap().parent.unwrap());
    // One peg over those of both boards: listed once, with all it carries under it.
    let above = PegId(h.app.run_for("peg.new", json!({ "abovePeg": pegs[0].0, "name": "Both" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("peg.setParent", json!({ "peg": pegs[1].0, "parent": above.0 }));
    h.app.run("peg.setKey", json!({ "peg": pegs[0].0, "frame": 4 }));
    h.app.run("peg.setKey", json!({ "peg": above.0, "frame": 9 }));
    h.app.layer = Some(two);
    let wait = |h: &mut Harness| (0..40).for_each(|_| h.frame(vec![]));
    wait(&mut h);
    let names = |h: &Harness| h.app.storyboard_view.names.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    let named = |h: &Harness, peg: PegId| shot(h).peg(peg).unwrap().name.clone();
    assert!(!names(&h).contains(&named(&h, animated)), "{:?}", names(&h));
    assert_eq!((names(&h).iter().filter(|name| **name == named(&h, above)).count(), names(&h).len()), (1, 8), "{:?} {:?}", names(&h), h.app.error);
    // Its eye hides both boards in the viewer, and shows them again.
    let eye = |h: &Harness| h.app.storyboard_view.switches.iter().find(|(name, what, _)| name == "Both" && *what == "hide").unwrap().2.center();
    let at = eye(&h);
    click(&mut h, at);
    assert!(shot(&h).hides(one) && shot(&h).hides(two));
    wait(&mut h);
    click(&mut h, at);
    assert!(shot(&h).hidden.is_empty());
    // A click on its name leaves the board in hand that is under it.
    wait(&mut h);
    let row = h.app.storyboard_view.names.iter().find(|(name, _)| name == "Both").unwrap().1;
    click(&mut h, row.left_center() + egui::vec2(48.0, 0.0));
    assert_eq!(h.app.layer, Some(two));
    // Opened by its `+`, a row for each of its values, with its keys; a key picked with
    // that of the whole peg is taken away once.
    wait(&mut h);
    let plus = h.app.storyboard_view.openers.iter().find(|(of, _)| *of == above.0).unwrap().1.center();
    click(&mut h, plus);
    wait(&mut h);
    assert!(names(&h).contains(&"Position".to_string()) && names(&h).len() == 14, "{:?}", names(&h));
    let of = |channel| items::KeyOwner::Of(Keyed::Peg(above, channel));
    h.app.storyboard_view.picked_keys = vec![(of(None), 9), (of(Some(iskra_model::Channel::Position)), 9)];
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((shot(&h).peg(above).unwrap().animation.key_frames().len(), &h.app.error), (0, &None));
    h.app.session.undo();
    // A key of a value copied is that value's alone.
    h.app.storyboard_view.picked_keys = vec![(of(Some(iskra_model::Channel::Position)), 9)];
    assert_eq!(h.app.picked_keyframes(), [json!({ "owner": { "peg": above.0 }, "frame": 9, "value": "position" })]);
    h.app.storyboard_view.picked_keys.clear();
    // Folded, its row stands for them, marks their keys, and the keyframe keys pass them
    // over. The Animation timeline's folds are its own, and the other way round.
    wait(&mut h);
    assert_eq!(h.app.frames_with_keys().into_iter().collect::<Vec<_>>(), [4, 9]);
    let arrow = h.app.storyboard_view.arrows.iter().find(|(of, _)| *of == above.0).unwrap().1.center();
    click(&mut h, arrow);
    wait(&mut h);
    assert!(!names(&h).contains(&named(&h, pegs[0])), "{:?}", names(&h));
    assert_eq!(h.app.storyboard_view.put_away_marks, [(above.0, 4)]);
    assert_eq!(h.app.frames_with_keys().into_iter().collect::<Vec<_>>(), [9]);
    assert!(shot(&h).folded.is_empty());
    let group = shot(&h).groups[0].id;
    h.app.run("group.set", json!({ "group": group.0, "rowsFolded": true }));
    click(&mut h, arrow);
    wait(&mut h);
    assert!(names(&h).contains(&named(&h, pegs[0])) && h.app.error.is_none(), "{:?} {:?}", names(&h), h.app.error);
}

#[test]
fn the_cameras_keyframes_are_cycled_on_the_storyboard_and_their_repeats_shown() {
    use iskra_model::CycleKind;
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "page.storyboard");
    let shot = h.app.session.project().shots[0].id;
    h.app.add_camera_peg();
    let rig = h.app.session.project().shots[0].camera.parent.unwrap();
    h.app.run("camera.setKey", json!({ "shot": shot.0, "frame": 0, "withPeg": true }));
    h.app.run("peg.setTransform", json!({ "peg": rig.0, "frame": 4, "position": [40.0, 0.0] }));
    h.frame(vec![]);
    h.app.storyboard_view.picked_keys = vec![(items::KeyOwner::Camera, 0), (items::KeyOwner::Camera, 4)];
    assert!(h.app.picked_cycle().can);
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Bar(bar::Asked::Cycle(Some(CycleKind::Loop)))]);
    assert_eq!((peg_transform_at(&h, rig, 6).position, &h.app.error), ([20.0, 0.0], &None));
    h.frame(vec![]);
    let repeated: Vec<u32> = h.app.storyboard_view.repeated_marks.iter().map(|(_, frame)| *frame).collect();
    assert!(repeated.starts_with(&[8, 12]), "{repeated:?}");
    assert_eq!(h.app.storyboard_view.camera_keys.iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [0, 4]);
}

#[test]
fn the_storyboards_bar_keys_the_board_in_hand_and_the_camera() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    run(&mut h, "layer.new");
    let board = h.app.layer.unwrap();
    h.drag();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let peg = shot(&h).layer(board).and_then(|layer| layer.parent).expect("a new board has its peg");
    h.app.film_frame = 6;
    h.frame(vec![]);
    let frame = h.app.tools.frame;
    // Add Key keys the board's peg on the playhead's frame; a second click takes it away.
    let key = |h: &Harness| h.app.storyboard_view.key_button.expect("the bar's key button");
    (0..30).for_each(|_| h.frame(vec![]));
    let at = key(&h).center();
    click(&mut h, at);
    assert_eq!(shot(&h).peg(peg).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>(), [frame], "{:?}", h.app.error);
    (0..30).for_each(|_| h.frame(vec![]));
    let at = key(&h).center();
    click(&mut h, at);
    assert!(shot(&h).peg(peg).unwrap().animation.key_frames().is_empty());
    // With the Camera tool it is the camera's peg that is keyed.
    let camera = shot(&h).camera.parent.expect("a shot's camera has its peg");
    run(&mut h, "tool.camera");
    (0..30).for_each(|_| h.frame(vec![]));
    let at = key(&h).center();
    click(&mut h, at);
    assert_eq!(shot(&h).peg(camera).unwrap().animation.key_frames().into_iter().collect::<Vec<_>>(), [frame]);
    assert!(shot(&h).peg(peg).unwrap().animation.key_frames().is_empty());
}

#[test]
fn the_storyboard_bar_adds_a_board_layer_and_a_drawing() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let layers = shot(&h).layers.len();
    h.app.item_actions(&ctx, vec![items::Action::Command("layer.new")]);
    let layer = h.app.layer.unwrap();
    let made = shot(&h).layer(layer).cloned().expect("the new layer is in hand");
    assert_eq!((shot(&h).layers.len(), made.role, &h.app.error), (layers + 1, iskra_model::Role::Board, &None));
    let drawings = made.drawings.len();
    h.app.item_actions(&ctx, vec![items::Action::Command("drawing.newDrawing")]);
    let layer = shot(&h).layer(layer).cloned().unwrap();
    assert_eq!((layer.drawings.len(), layer.drawing_at(h.app.tools.frame).is_some(), &h.app.error), (drawings + 1, true, &None));
}

#[test]
fn a_shot_moved_under_the_playhead_on_the_storyboard_timeline_holds_nothing() {
    let mut h = Harness::new();
    h.app.page = Page::Storyboard;
    h.frame(vec![]);
    h.app.film_frame = 5;
    h.frame(vec![]);
    let shot = h.app.shot.unwrap();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let aside = Pos2::new(990.0, 690.0);
    h.frame(vec![Event::PointerMoved(aside), button(aside, true)]);
    // While the button is down the shot is moved later, and the playhead goes with it, on
    // the same frame of the shot, as the storyboard timeline has it when a shot is dragged.
    let before = h.app.film_frame;
    h.app.run("storyboard.moveClip", json!({ "shot": shot.0, "start": 10 }));
    h.app.film_frame = h.app.film_frame_of(h.app.tools.frame).unwrap();
    h.frame(vec![]);
    assert!(h.app.film_frame != before && h.app.tools.frame == 5, "{} {}", h.app.film_frame, h.app.tools.frame);
    assert_eq!(h.app.held, None, "what the bars show is not held");
    h.frame(vec![button(aside, false)]);
}

#[test]
fn a_board_is_used_as_animation_from_the_storyboard_pages_layers_panel() {
    let mut h = Harness::new();
    h.app.page = Page::Storyboard;
    h.frame(vec![]);
    let shot = h.app.shot.unwrap();
    let board = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap());
    h.app.layer = Some(board);
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Run("layer.useAsAnimation", json!({ "layer": board.0 }))]);
    let shot = h.app.shot().unwrap().clone();
    let copies =
        shot.layers.iter().filter(|layer| layer.id != board && !shot.is_board(layer.id) && layer.name.contains(&shot.layer(board).unwrap().name)).count();
    assert_eq!((copies, h.app.layer), (1, Some(board)), "the copy waits on the Animation page; the board stays in hand");
}

#[test]
fn a_board_locked_on_the_animation_timeline_is_not_changed_on_its_row() {
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    let board = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 0 }));
    assert!(h.app.error.as_ref().is_some_and(|why| why.contains("is locked")), "locked: no command changes it");
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": true }));
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 0 }));
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": false }));
    h.frame(vec![]);
    let handles = |h: &Harness| h.app.timeline.hold_handles.iter().filter(|(layer, ..)| *layer == board).count();
    assert_eq!(handles(&h), 0, "locked: no hold to drag");
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": true }));
    h.frame(vec![]);
    assert_eq!(handles(&h), 1, "opened, it is changed as any layer");
}

#[test]
fn played_the_boards_are_faded_in_their_place_among_the_layers() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the playback cache is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    // A board with a stroke on it, under the animation layer, locked again once drawn.
    let shot = h.app.shot.unwrap();
    let board = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": true }));
    h.app.layer = Some(board);
    h.drag();
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": false }));
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() > 0, "standing still, from its tiles");
    // Playing, all of it is from the cache, the board faded there in its place: none of it
    // is laid over the frames from its tiles.
    h.app.switches.looping = true;
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    h.frame(vec![]);
    let faded = h.app.viewport.cache.as_ref().and_then(|cache| cache.boards);
    assert!(h.app.viewport.from_cache && h.app.viewport.tiles_shown() == 0 && faded.is_some(), "{faded:?}");
    run(&mut h, "playback.toggle");
}

#[test]
fn a_locked_board_keeps_its_drawings_and_depth_in_the_other_panels() {
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    let board = LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": true }));
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 0 }));
    h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": 1 }));
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": false }));
    h.app.layer = Some(board);
    h.app.tools.frame = 0;
    h.frame(vec![]);
    let shown = |h: &Harness| h.app.session.project().layer(board).unwrap().exposure.at(0);
    let before = shown(&h);
    // Locked on the Animation page: the drawing on its frame is not swapped.
    assert!(h.app.locked_boards().contains(&board));
    h.app.cycle_drawing(true);
    assert_eq!(shown(&h), before);
    // On the Storyboard page, or opened, it is.
    h.app.page = Page::Storyboard;
    assert!(h.app.locked_boards().is_empty());
    h.app.page = Page::Animation;
    h.app.run("shot.setUnlocked", json!({ "layer": board.0, "unlocked": true }));
    h.app.cycle_drawing(true);
    assert_ne!(shown(&h), before);
}

#[test]
fn a_new_panel_starts_a_drawing_on_each_board_layer() {
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::fresh());
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    run(&mut h, "panel.new");
    let shot = h.app.shot().unwrap().clone();
    assert_eq!((shot.panels().iter().map(|panel| panel.frame).collect::<Vec<_>>(), h.app.session.history().undo_label()), (vec![0, 12], Some("New Panel")));
    // Character and Background each have a new drawing from the panel on, to its end.
    for name in ["Character", "Background"] {
        let layer = shot.layers.iter().find(|layer| layer.name == name).unwrap();
        let run = layer.exposure.run_at(12).unwrap_or_else(|| panic!("{name} has a drawing on 12"));
        assert_eq!((run.start, run.end()), (12, shot.duration), "{name}");
    }
    h.app.session.undo();
    assert_eq!(h.app.shot().unwrap().panels().len(), 1, "one step");
}

#[test]
fn the_razor_cuts_shots_and_shots_are_moved_and_merged_several_at_once() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let first = h.app.shot.unwrap();
    // The razor on, a click on the shot's clip splits it there.
    h.app.switches.razor = true;
    h.frame(vec![]);
    let block = clip(&h, first);
    let x = h.app.storyboard_view.origin.x + 3.0 * 20.0 + 1.5;
    click(&mut h, Pos2::new(x, block.center().y));
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_01 0-20, Shot_02 20-48", &None));
    h.app.switches.razor = false;
    let second = h.app.session.project().storyboards[0].clips()[1].shot;
    // Moved by command, the first goes after the second, and back.
    (h.app.shot, h.app.tools.frame) = (Some(first), 0);
    run(&mut h, "shot.moveLater");
    assert_eq!((cut(&h).as_str(), h.app.session.history().undo_label()), ("Shot_02 0-28, Shot_01 28-48", Some("Move Shot Later")));
    run(&mut h, "shot.moveEarlier");
    h.frame(vec![]);
    assert_eq!(cut(&h), "Shot_01 0-20, Shot_02 20-48");
    // Split again, and the three picked: merged into one, in one step.
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Split(second, 34)]);
    let third = h.app.session.project().storyboards[0].clips()[2].shot;
    assert_eq!(cut(&h), "Shot_01 0-20, Shot_02 20-34, Shot_03 34-48");
    h.app.storyboard_view.picked_shots = vec![first, second, third];
    (h.app.shot, h.app.tools.frame) = (Some(first), 0);
    run(&mut h, "shot.merge");
    assert_eq!((cut(&h).as_str(), h.app.session.history().undo_label(), &h.app.error), ("Shot_01 0-48", Some("Merge Shots"), &None));
}

#[test]
fn a_transitions_length_is_typed_in_its_menu() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let first = second_shot(&mut h);
    // A fade out at the film's end, which needs no handles.
    h.app.run("storyboard.setTransition", json!({ "shot": first.0, "edge": "end", "kind": "dipToBlack", "length": 12 }));
    h.frame(vec![]);
    let band = h.app.storyboard_view.transitions.iter().find(|(shot, ..)| *shot == first).unwrap_or_else(|| panic!("its band: {:?}", h.app.error)).2;
    let secondary = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(band.center())]);
    h.frame(vec![secondary(band.center(), true)]);
    h.frame(vec![secondary(band.center(), false)]);
    h.frame(vec![]);
    let field = h.app.storyboard_view.length_field.expect("the menu offers the length");
    click(&mut h, field.center());
    h.frame(vec![]);
    let key = |key, pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    h.frame(vec![key(Key::A, true), Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }]);
    h.frame(vec![Event::Text("6".to_string())]);
    h.frame(vec![key(Key::Enter, true), key(Key::Enter, false)]);
    h.frame(vec![]);
    let length = h.app.session.project().storyboards[0].transition(first, iskra_model::Edge::End).map(|transition| transition.length);
    assert_eq!(length, Some(6), "{:?}", h.app.error);
}

#[test]
fn the_shots_picked_on_the_storyboard_or_in_the_bin_are_set_together_in_properties() {
    let mut h = Harness::new();
    let board = h.app.session.project().storyboards[0].id.0;
    let first = h.app.session.project().shots[0].id;
    let second = ShotId(h.app.run_for("shot.new", json!({ "storyboard": board })).unwrap()["id"].as_u64().unwrap());
    h.app.run("shot.setDuration", json!({ "shot": second.0, "frames": 30 }));
    h.app.run("shot.setScene", json!({ "shots": [first.0], "scene": "SC010" }));
    h.app.page = Page::Storyboard;
    h.app.open_panel(Panel::Properties);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.shots_in_properties(), [], "nothing picked: Properties is as it was");

    // Two picked on the storyboard timeline: name, status, length, scene and sequence.
    h.app.storyboard_view.picked_shots = vec![first, second];
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.properties.drawn.fields.len(), 4, "the name is a shot's own, and has no field for several");
    let of = |h: &Harness, shot: ShotId| h.app.session.project().shot(shot).map(|s| (s.scene.clone(), s.sequence.clone(), s.duration)).unwrap();
    // The scene they differ in is typed, and given to both at Enter, as one step.
    let scene = h.app.properties.drawn.fields[2];
    click(&mut h, scene.center());
    h.frame(vec![Event::Text("SC020".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!((of(&h, first).0, of(&h, second).0), ("SC020".to_string(), "SC020".to_string()));
    assert_eq!(h.app.session.history().undo_label(), Some("Set Scene and Sequence"));
    // Escape keeps what was.
    let sequence = h.app.properties.drawn.fields[3];
    click(&mut h, sequence.center());
    h.frame(vec![Event::Text("SQ".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!((of(&h, first).1, h.app.storyboard_view.picked_shots.len()), (String::new(), 2), "and the shots stay picked");
    // The length they differ in, dragged, is given to both.
    let length = h.app.properties.drawn.fields[1];
    h.drag_between(length.center(), length.center() + egui::vec2(40.0, 0.0));
    h.frame(vec![]);
    let (one, two) = (of(&h, first).2, of(&h, second).2);
    assert!(one == two && one != 30, "{one} {two}");
    assert_eq!(h.app.session.history().undo_label(), Some("Set Shot Duration"));

    // Frames left out of the cut: Whole Shot puts them back, each clip keeping its start
    // and the clips after it moved along, as one step.
    let clip = |h: &Harness, shot: ShotId| *h.app.session.project().storyboards[0].clip(shot).unwrap();
    assert_eq!(h.app.properties.drawn.whole_shot, None, "nothing is left out yet");
    let whole = of(&h, first).2;
    h.app.run("storyboard.trimClip", json!({ "shot": first.0, "in": 2, "out": whole - 3 }));
    h.app.run("storyboard.trimClip", json!({ "shot": second.0, "in": 2 }));
    let starts = (clip(&h, first).start, clip(&h, second).start);
    h.frame(vec![]);
    h.frame(vec![]);
    let button = h.app.properties.drawn.whole_shot.expect("frames are left out");
    click(&mut h, button.center());
    let (one, two) = (clip(&h, first), clip(&h, second));
    assert_eq!((one.start, one.in_point, one.out_point), (starts.0, 0, whole));
    assert_eq!((two.start, two.in_point, two.out_point), (one.end(), 0, whole));
    assert_eq!(h.app.session.history().undo_label(), Some("Put the Whole Shot in the Cut"));
    h.frame(vec![]);
    assert_eq!(h.app.properties.drawn.whole_shot, None);

    // A board taken in hand is what Properties shows then.
    let layer = h.app.session.project().shots[0].layers[0].id;
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::SelectLayer(layer)]);
    assert_eq!(h.app.shots_in_properties(), []);

    // On the Media page, the shot picked in the bin, renamed in its field.
    h.app.page = Page::Media;
    h.app.open_panel(Panel::Properties);
    h.app.media.picked = Some(iskra_model::Item::Shot(second));
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.properties.drawn.fields.len(), 5);
    let name = h.app.properties.drawn.fields[0];
    click(&mut h, name.center());
    press(&mut h, Modifiers::COMMAND, Key::A);
    h.frame(vec![Event::Text("Chase".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.app.session.project().shot(second).unwrap().name, "Chase");
    let rows = media::rows(h.app.session.project(), None);
    let row = rows.iter().find(|row| row.item == iskra_model::Item::Shot(first)).unwrap();
    assert_eq!(row.text(media::Field::Scene, h.app.session.project()), "SC020");

    // Several selected in the pool, its inspector has their fields, set on all of them
    // together (the user's, 2026-12-09), and so has Properties.
    h.app.close_panel(Panel::Properties);
    h.app.open_panel(Panel::Pool);
    h.app.media.inspector = true;
    h.app.media.selected = vec![iskra_model::Item::Shot(first), iskra_model::Item::Shot(second)];
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((h.app.shots_in_properties(), h.app.properties.drawn.fields.len()), (vec![first, second], 4));
    let sequence = h.app.properties.drawn.fields[3];
    click(&mut h, sequence.center());
    h.frame(vec![Event::Text("SQ02".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!((of(&h, first).1, of(&h, second).1), ("SQ02".to_string(), "SQ02".to_string()));
    assert_eq!(h.app.session.history().undo_label(), Some("Set Scene and Sequence"));
}

#[test]
fn the_shots_picked_are_renamed_together_from_a_window_that_shows_the_names_first() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let board = h.app.session.project().storyboards[0].id.0;
    let first = h.app.shot.unwrap();
    let second = ShotId(h.app.run_for("shot.new", json!({ "storyboard": board })).unwrap()["id"].as_u64().unwrap());
    h.app.run_for("shot.new", json!({ "name": "SH020" }));
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::RenameShots(vec![second, first])]);
    h.frame(vec![]);
    h.frame(vec![]);
    // As it starts, SH010 and SH020: the second is another shot's, and Rename can't be pressed.
    assert_eq!(h.app.prefs.shot_numbering, iskra_model::Numbering::default());
    assert_eq!(h.app.rename_shots_button.map(|(_, can)| can), Some(false));
    // From 100, they can.
    h.app.prefs.shot_numbering.first = 100;
    h.frame(vec![]);
    let (button, can) = h.app.rename_shots_button.unwrap();
    assert!(can);
    click(&mut h, button.center());
    let name = |h: &Harness, shot: ShotId| h.app.session.project().shot(shot).unwrap().name.clone();
    assert_eq!((name(&h, first), name(&h, second), h.app.renaming_shots.is_some()), ("SH100".to_string(), "SH110".to_string(), false));
    assert_eq!(h.app.session.history().undo_label(), Some("Rename Shots"));
    assert_eq!(h.app.prefs.shot_numbering.first, 100, "kept for the next time");
}

/// The Storyboard page over two shots, `Shot_01 0-48` and `Shot_02 48-72`.
fn two_shots() -> (Harness, ShotId, ShotId) {
    let mut h = Harness::new();
    let first = h.app.shot.unwrap();
    run(&mut h, "page.storyboard");
    let second = second_shot(&mut h);
    h.frame(vec![]);
    assert_eq!(cut(&h), "Shot_01 0-48, Shot_02 48-72");
    (h, first, second)
}

/// And a sound of a second laid from frame 10 on, by its id.
fn with_sound(h: &mut Harness) -> iskra_model::SoundClipId {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 8000], 1, 8000)).unwrap();
    h.app.import_media(vec![line], false);
    let (media, board) = (h.app.session.project().media[0].id, h.app.session.project().storyboards[0].id);
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media.0, "start": 10 }));
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    h.app.storyboard_view.sound_clips[0].0
}

/// Where the sound clip is. Its track is at the foot of the panel, under the rows of whatever
/// shot the playhead is on: it is scrolled into sight.
fn sound_in_sight(h: &mut Harness) -> Rect {
    let over = h.app.storyboard_view.names[0].1.center();
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -200.0));
    h.frame(vec![Event::PointerMoved(over), Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    rest(h);
    h.app.storyboard_view.sound_clips[0].1
}

/// Go on until a click is no part of a double click with the one before.
fn rest(h: &mut Harness) {
    (0..40).for_each(|_| h.frame(vec![]));
}

#[test]
fn a_clips_menu_makes_copies_splits_and_takes_off_its_shot() {
    let (mut h, first, second) = two_shots();
    let ctx = h.ctx.clone();
    let undo = |h: &mut Harness| {
        h.app.session.undo();
        h.frame(vec![]);
        h.app.item_actions(&h.ctx.clone(), vec![items::Action::Seek(12)]);
        rest(h);
        assert_eq!(h.app.film_frame, 12);
        assert_eq!(cut(h), "Shot_01 0-48, Shot_02 48-72");
    };
    h.app.switches.ripple = true;
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    let at = |h: &Harness| clip(h, first).center();
    let on = at(&h);
    h.choose(on, &["Insert Shot"]);
    assert_eq!((cut(&h).as_str(), &h.app.error), ("Shot_01 0-48, Shot_03 48-96, Shot_02 96-120", &None));
    undo(&mut h);
    let on = at(&h);
    h.choose(on, &["Duplicate"]);
    assert_eq!((h.app.session.project().storyboards[0].clips().len(), h.app.session.project().storyboards[0].clip(second).unwrap().start), (3, 96));
    undo(&mut h);
    let on = at(&h);
    h.choose(on, &["Split at the Playhead"]);
    let clips: Vec<(u32, u32)> = h.app.session.project().storyboards[0].clips().iter().map(|clip| (clip.start, clip.end())).collect();
    assert_eq!((clips, &h.app.error), (vec![(0, 12), (12, 48), (48, 72)], &None));
    undo(&mut h);
    // The playhead is not over the second shot, which is not split.
    let steps = h.app.session.history().entries().len();
    let on = clip(&h, second).center();
    h.choose(on, &["Split at the Playhead"]);
    assert_eq!(h.app.session.history().entries().len(), steps);
    press(&mut h, Modifiers::NONE, Key::Escape);
    // A transition on either end, half a second long.
    for (menu, edge) in [("Transition In", iskra_model::Edge::Start), ("Transition Out", iskra_model::Edge::End)] {
        let shot = if edge == iskra_model::Edge::Start { first } else { second };
        let on = clip(&h, shot).center();
        h.choose(on, &[menu, "Dip to Black"]);
        let made = h.app.session.project().storyboards[0].transition(shot, edge).map(|transition| (transition.kind, transition.length));
        assert_eq!((made, &h.app.error), (Some((iskra_model::TransitionKind::DipToBlack, 12)), &None));
        undo(&mut h);
    }
    let shots = h.app.session.project().shots.len();
    let on = at(&h);
    h.choose(on, &["Delete"]);
    assert_eq!((h.app.session.project().storyboards[0].clip(first), h.app.session.project().shots.len(), &h.app.error), (None, shots, &None));
}

#[test]
fn a_clips_menu_picks_the_shots_of_its_scene_and_renames_those_picked() {
    let (mut h, first, second) = two_shots();
    h.app.run("shot.setScene", json!({ "shots": [first.0, second.0], "scene": "SC010" }));
    h.app.run("shot.setSequence", json!({ "shots": [first.0], "sequence": "SQ01" }));
    h.app.error = None;
    let on = clip(&h, first).center();
    h.choose(on, &["Pick the Shots of Scene SC010"]);
    assert_eq!(h.app.storyboard_view.picked_shots, [first, second]);
    // Of several picked, the menu renames them together. Sending them out asks for a folder.
    h.choose(on, &[]);
    assert!(h.written("Send Out the Shots of Scene SC010…").is_some());
    let rename = h.written("Rename Picked Shots…").expect("offered for several");
    click(&mut h, rename.center());
    assert_eq!((h.app.renaming_shots.clone(), &h.app.error), (Some(vec![first, second]), &None));
}

#[test]
fn a_clip_is_trimmed_by_its_start_and_let_go_of_with_shift() {
    let (mut h, first, second) = two_shots();
    let start = clip(&h, second).left_center() + egui::vec2(2.0, 0.0);
    h.drag_between(start, start + egui::vec2(15.0, 0.0));
    let trimmed = *h.app.session.project().storyboards[0].clip(second).unwrap();
    assert_eq!((trimmed.start, trimmed.in_point, trimmed.end(), &h.app.error), (53, 5, 72, &None));
    rest(&mut h);
    let on = clip(&h, first).center();
    click(&mut h, on);
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let on = clip(&h, second).center();
    held_click(&mut h, shift, on);
    assert_eq!(h.app.storyboard_view.picked_shots, [first, second]);
    rest(&mut h);
    held_click(&mut h, shift, on);
    assert_eq!(h.app.storyboard_view.picked_shots, [first]);
}

#[test]
fn a_marker_is_gone_to_by_a_click_and_named_coloured_and_removed_from_its_menu() {
    let (mut h, ..) = two_shots();
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("storyboard.setMarker", json!({ "storyboard": board.0, "frame": 30 }));
    h.frame(vec![]);
    let markers = |h: &Harness| h.app.session.project().storyboards[0].markers.clone();
    let flag = h.app.storyboard_view.markers[0].1.center();
    click(&mut h, flag);
    assert_eq!(h.app.film_frame, 30);
    // Its name is typed in its menu, and is beside it on the ruler.
    let name = |h: &Harness| markers(h)[0].name.clone();
    name_a_marker(&mut h, flag, &name);
    assert!(h.written("Door 2").is_some_and(|name| name.left() > flag.x));
    let (name, colour) = *iskra_model::MARKER_COLOURS.iter().find(|(_, colour)| *colour != markers(&h)[0].colour).unwrap();
    h.choose(flag, &[name]);
    assert_eq!((markers(&h)[0].colour, &h.app.error), (colour, &None));
    h.choose(flag, &["Remove Marker"]);
    assert_eq!((markers(&h).len(), &h.app.error), (0, &None));
}

#[test]
fn a_panels_mark_is_gone_to_by_a_click_and_removed_from_its_menu() {
    let (mut h, first, _) = two_shots();
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(20)]);
    h.frame(vec![]);
    run(&mut h, "panel.new");
    h.app.item_actions(&ctx, vec![items::Action::Seek(0)]);
    h.frame(vec![]);
    let [(of, 20, mark)] = h.app.storyboard_view.panel_marks[..] else { panic!("one mark: {:?}", h.app.storyboard_view.panel_marks) };
    assert_eq!(of, first);
    click(&mut h, mark.center());
    assert_eq!(h.app.film_frame, 20);
    h.choose(mark.center(), &["Remove Panel"]);
    assert_eq!((h.app.session.project().shot(first).unwrap().panels().len(), &h.app.error), (1, &None));
}

#[test]
fn a_fade_in_is_dragged_longer_and_changed_and_removed_from_its_menu() {
    let (mut h, first, _) = two_shots();
    h.app.run("storyboard.setTransition", json!({ "shot": first.0, "edge": "start", "kind": "dipToBlack", "length": 12 }));
    h.frame(vec![]);
    let band = |h: &Harness| h.app.storyboard_view.transitions[0].2;
    let has = |h: &Harness| h.app.session.project().storyboards[0].transition(first, iskra_model::Edge::Start).map(|lies| (lies.kind, lies.length));
    let on = band(&h).center();
    h.drag_between(on, on + egui::vec2(12.0, 0.0));
    assert_eq!((has(&h), &h.app.error), (Some((iskra_model::TransitionKind::DipToBlack, 16)), &None));
    let on = band(&h).center();
    h.choose(on, &["Dip to White"]);
    assert_eq!((has(&h), &h.app.error), (Some((iskra_model::TransitionKind::DipToWhite, 16)), &None));
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.choose(on, &["Remove Transition"]);
    assert_eq!((has(&h), &h.app.error), (None, &None));
}

#[test]
fn a_sound_clip_is_trimmed_by_its_start_picked_with_shift_and_deleted_from_its_menu() {
    let (mut h, first, _) = two_shots();
    let id = with_sound(&mut h);
    let sound = |h: &Harness| h.app.session.project().storyboards[0].sound[0].clips.first().copied();
    let was = sound(&h).unwrap();
    let start = sound_in_sight(&mut h).left_center() + egui::vec2(2.0, 0.0);
    h.drag_between(start, start + egui::vec2(15.0, 0.0));
    let now = sound(&h).unwrap();
    assert_eq!((now.start, now.offset, now.length, &h.app.error), (was.start + 5, was.offset + 5, was.length - 5, &None));
    // Its end dragged past the end of the sound asks for nothing.
    let steps = h.app.session.history().entries().len();
    let end = sound_in_sight(&mut h).right_center() - egui::vec2(2.0, 0.0);
    h.drag_between(end, end + egui::vec2(60.0, 0.0));
    assert_eq!((sound(&h).unwrap(), h.app.session.history().entries().len()), (now, steps), "no further than the sound goes");
    // Shift puts it beside what is picked, and lets it go; a click picks it alone and takes the
    // playhead there.
    (h.app.storyboard_view.picked_shots, h.app.storyboard_view.picked_sounds) = (vec![first], Vec::new());
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let on = sound_in_sight(&mut h).center();
    held_click(&mut h, shift, on);
    assert_eq!((&h.app.storyboard_view.picked_shots[..], &h.app.storyboard_view.picked_sounds[..]), (&[first][..], &[id][..]));
    let on = sound_in_sight(&mut h).center();
    held_click(&mut h, shift, on);
    assert!(h.app.storyboard_view.picked_sounds.is_empty());
    let on = sound_in_sight(&mut h).center();
    click(&mut h, on);
    assert_eq!((h.app.storyboard_view.picked_shots.len(), &h.app.storyboard_view.picked_sounds[..]), (0, &[id][..]));
    assert_eq!(h.app.film_frame, ((on.x - h.app.storyboard_view.origin.x) / 3.0) as u32);
    let on = sound_in_sight(&mut h).center();
    h.choose(on, &[]);
    assert!(h.written("Volume").is_some());
    let delete = h.written("Delete").expect("the menu has Delete");
    click(&mut h, delete.center());
    assert_eq!((sound(&h), &h.app.error), (None, &None));
}

#[test]
fn a_sound_track_is_clicked_muted_and_removed_from_its_menu() {
    let (mut h, ..) = two_shots();
    with_sound(&mut h);
    let tracks = |h: &Harness| h.app.session.project().storyboards[0].sound.iter().map(|track| track.mute).collect::<Vec<_>>();
    let nothing = |h: &mut Harness| sound_in_sight(h).right_center() + egui::vec2(31.0, 0.0);
    let on = nothing(&mut h);
    click(&mut h, on);
    assert_eq!(h.app.film_frame, ((on.x - h.app.storyboard_view.origin.x) / 3.0) as u32);
    let on = nothing(&mut h);
    h.choose(on, &["Mute the Track"]);
    assert_eq!((tracks(&h), &h.app.error), (vec![true], &None));
    let on = nothing(&mut h);
    h.choose(on, &["Unmute the Track"]);
    assert_eq!(tracks(&h), [false]);
    let on = nothing(&mut h);
    h.choose(on, &["Remove the Track"]);
    assert_eq!((tracks(&h).len(), &h.app.error), (0, &None));
}

#[test]
fn a_click_on_a_boards_row_takes_the_board_in_hand() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let shot = h.app.shot.unwrap();
    let boards: Vec<LayerId> =
        (0..2).map(|_| LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap())).collect();
    h.frame(vec![]);
    h.frame(vec![]);
    let name = |h: &Harness, board: LayerId| h.app.session.project().layer(board).unwrap().name.clone();
    // Each by the row of the peg over it, as the last row is under the panel's foot.
    for board in boards {
        let row = h.app.storyboard_view.names.iter().find(|(said, _)| *said == format!("{}-P", name(&h, board))).expect("its peg's row").1;
        let on = Pos2::new(h.app.storyboard_view.origin.x + 3.0 * 30.5, row.center().y);
        rest(&mut h);
        click(&mut h, on);
        assert_eq!((h.app.layer, h.app.film_frame, &h.app.error), (Some(board), 30, &None));
    }
}

#[test]
fn a_boards_drawings_are_picked_on_the_storyboard_by_click_shift_and_box_and_moved() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(5);
    let shot = h.app.shot.unwrap();
    let boards: Vec<LayerId> =
        (0..2).map(|_| LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board" })).unwrap()["id"].as_u64().unwrap())).collect();
    for board in &boards {
        for frame in [0, 10] {
            h.app.run("drawing.newDrawing", json!({ "layer": board.0, "frame": frame }));
        }
    }
    // Room for every row, in a window as small as the harness's.
    let camera = h.app.session.project().shots[0].camera.parent;
    for peg in h.app.session.project().shots[0].pegs.iter().map(|peg| peg.id).filter(|peg| Some(*peg) != camera).collect::<Vec<_>>() {
        h.app.run("peg.delete", json!({ "peg": peg.0 }));
    }
    h.app.switches.snap = false;
    (0..2).for_each(|_| h.frame(vec![]));
    let at = |h: &Harness, board: LayerId, frame: f32| {
        let row = h.app.storyboard_view.hold_handles.iter().find(|(layer, ..)| *layer == board).expect("its row is drawn").2;
        Pos2::new(h.app.storyboard_view.origin.x + 3.0 * (frame + 0.5), row.center().y)
    };
    let picked = |h: &Harness| h.app.storyboard_view.picked_frames.map(|picked| (picked.layer, picked.first, picked.last));
    let shown =
        |h: &Harness, board: LayerId| h.app.session.project().layer(board).unwrap().exposure.runs().iter().map(|run| (run.start, run.len)).collect::<Vec<_>>();
    let (one, two) = (boards[1], boards[0]);

    // A click picks a frame and goes to it, one with Shift from there on, on that row alone.
    let on = at(&h, one, 2.0);
    click(&mut h, on);
    assert_eq!((picked(&h), h.app.film_frame, h.app.layer), (Some((one, 2, 2)), 2, Some(one)));
    rest(&mut h);
    h.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
    let on = at(&h, one, 7.0);
    click(&mut h, on);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((picked(&h), h.app.storyboard_view.frame_marks.len()), (Some((one, 2, 7)), 1));

    // A box over both rows picks its frames on each. The shot stays unpicked.
    let (from, to) = (at(&h, one, 7.0), at(&h, two, 17.0));
    rest(&mut h);
    h.app.storyboard_view.pick_nothing();
    h.drag_between(from, to);
    assert_eq!((picked(&h).map(|(_, first, last)| (first, last)), h.app.storyboard_view.picked_boards.len()), (Some((7, 17)), 2));
    assert!(h.app.storyboard_view.picked_shots.is_empty() && h.app.storyboard_view.picked_sounds.is_empty());

    // Dragged, they go together, in one step, and stay picked.
    let steps = h.app.session.history().entries().len();
    let (from, to) = (at(&h, two, 12.0), at(&h, two, 20.0));
    h.drag_between(from, to);
    assert_eq!((shown(&h, one), shown(&h, two), &h.app.error), (vec![(0, 5), (18, 5)], vec![(0, 5), (18, 5)], &None));
    assert_eq!((h.app.session.history().entries().len(), picked(&h).map(|(_, first, last)| (first, last))), (steps + 1, Some((15, 25))));

    // The Edit menu works on them: copied and deleted, they are pasted at the playhead.
    run(&mut h, "edit.copy");
    run(&mut h, "edit.delete");
    assert_eq!((shown(&h, one), shown(&h, two)), (vec![(0, 5)], vec![(0, 5)]));
    let on = at(&h, one, 30.0);
    rest(&mut h);
    click(&mut h, on);
    run(&mut h, "edit.paste");
    assert_eq!((shown(&h, one), shown(&h, two), &h.app.error), (vec![(0, 5), (33, 5)], vec![(0, 5), (33, 5)], &None));

    // A locked board has none picked. A drag on the ruler still moves the playhead.
    h.app.storyboard_view.locked.insert(one);
    let on = at(&h, one, 2.0);
    rest(&mut h);
    click(&mut h, on);
    assert_eq!(picked(&h), None);
    let ruler = |h: &Harness, frame: f32| h.app.storyboard_view.origin + egui::vec2(frame * 3.0 + 1.0, 6.0);
    let (from, to) = (ruler(&h, 4.0), ruler(&h, 22.0));
    h.drag_between(from, to);
    assert_eq!((h.app.film_frame, picked(&h)), (22, None));
}

#[test]
fn a_boards_row_dragged_by_its_name_on_the_storyboard_goes_over_or_under_another() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let shot = h.app.shot.unwrap();
    let boards: Vec<LayerId> = ["One", "Two"]
        .map(|name| LayerId(h.app.run_for("layer.new", json!({ "shot": shot.0, "role": "board", "name": name })).unwrap()["id"].as_u64().unwrap()))
        .to_vec();
    (0..2).for_each(|_| h.frame(vec![]));
    let stack = |h: &Harness| h.app.session.project().shots[0].stack().into_iter().filter(|layer| boards.contains(layer)).collect::<Vec<_>>();
    assert_eq!(stack(&h), [boards[1], boards[0]]);
    // By the pegs that carry them: the one below dragged onto the top of the other.
    let name = |h: &Harness, board: &str| {
        let row = h.app.storyboard_view.names.iter().find(|(said, _)| *said == format!("{board}-P")).expect("its peg's row").1;
        Pos2::new(row.left() + 50.0, row.center().y)
    };
    let (from, to) = (name(&h, "One"), name(&h, "Two"));
    h.drag_between(from, to - egui::vec2(0.0, 6.0));
    assert_eq!((stack(&h), &h.app.error), (vec![boards[0], boards[1]], &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Change Order"));
}
