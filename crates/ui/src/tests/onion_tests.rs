//! The onion skin and the light table.

use super::*;
use crate::onion::OnionMode;

#[test]
fn the_art_layer_shown_alone_and_the_onion_skin_are_kept_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    h.frame(vec![]);
    run(&mut h, "view.colourArtAlone");
    run(&mut h, "view.artAloneEverywhere");
    h.frame(vec![]);
    assert_eq!((h.app.display.shown_art, h.app.display.shown_art_all), (Some(ArtLayerKind::ColourArt), true));
    assert!((commands::command("view.colourArtAlone").unwrap().checked.unwrap())(&h.app));
    let read = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!((read.display.shown_art, read.display.shown_art_all), (Some(ArtLayerKind::ColourArt), true), "kept for the next start");
    run(&mut h, "view.allArt");
    assert_eq!(h.app.display.shown_art, None);
    // So are the onion skin's steps before and after, their opacity, and whether it shows
    // line art alone and outlines alone, and whether it goes by drawing, frame or keyframe.
    let started = crate::onion::Display::default();
    assert_eq!((read.display.line_art_only, read.display.outline), (started.line_art_only, started.outline), "as it starts, before they are set");
    assert_eq!(read.display.mode, OnionMode::Drawing);
    let (mut before, after) = (onion::steps(3), onion::steps(1));
    before[4] = onion::Step { number: 9, opacity: 0.8 };
    (h.app.display.before, h.app.display.after) = (before, after);
    (h.app.display.line_art_only, h.app.display.outline) = (!started.line_art_only, !started.outline);
    h.app.display.mode = OnionMode::Keyframe;
    h.frame(vec![]);
    h.frame(vec![]);
    let read = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!((read.display.before, read.display.after), (before, after));
    assert_eq!((read.display.line_art_only, read.display.outline), (!started.line_art_only, !started.outline));
    assert_eq!(read.display.mode, OnionMode::Keyframe);
    // Preferences of version 0.5.4, where the steps were counts, are read, with the steps as
    // they start.
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    kept["onion"] = json!({ "before": 3, "after": 2, "opacity": 0.8, "line_art_only": true, "outline": true, "mode": "frame", "place": "over" });
    std::fs::write(&path, kept.to_string()).unwrap();
    let read = IskraApp::new(Session::new()).with_preferences(path);
    assert_eq!((read.display.before, read.display.outline, read.display.mode), (started.before, true, OnionMode::Frame));
}

/// The Onion Skin panel: a slider for each step, its number over it, and the X between them.
#[test]
fn the_onion_skins_steps_are_set_in_its_panel() {
    let mut h = Harness::new();
    // High enough for all of the panel.
    h.size = egui::vec2(1000.0, 1300.0);
    h.frame(vec![]);
    let at = |h: &Harness, what: &str, after: bool, step: usize| h.ctx.read_response(onion_panel::id(what, after, step)).expect(what).rect;
    h.app.display.onion = false;
    let panel = tab(&h, Panel::OnionSkin).center();
    click(&mut h, panel);
    h.frame(vec![]);
    // The third slider before, pressed at its top: as opaque as can be, and the onion skin is on.
    let slider = at(&h, "slider", false, 2);
    click(&mut h, slider.center_top());
    assert_eq!((h.app.display.before[2].opacity, h.app.display.onion), (1.0, true));
    h.drag_between(slider.center_top(), slider.center_bottom() + egui::vec2(0.0, 30.0));
    assert_eq!(h.app.display.before[2].opacity, 0.0, "dragged past its foot");
    h.drag_between(slider.center_bottom(), slider.center());
    assert!((h.app.display.before[2].opacity - 0.5).abs() < 0.02);
    // Its number, typed over; the others stay.
    let number = at(&h, "number", false, 2);
    click(&mut h, number.center());
    press(&mut h, Modifiers::COMMAND, Key::A);
    h.frame(vec![Event::Text("9".into())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    assert_eq!(h.app.display.before.map(|step| step.number), [1, 2, 9, 4, 5, 6]);
    // The X puts the opacity back, not the numbers.
    let reset = at(&h, "reset", false, 0);
    assert!(at(&h, "slider", false, 0).right() <= reset.left() + 1.0 && reset.right() <= at(&h, "slider", true, 0).left() + 1.0, "in the middle");
    click(&mut h, reset.center());
    assert_eq!(h.app.display.before.map(|step| step.opacity), onion::steps(2).map(|step| step.opacity));
    assert_eq!(h.app.display.before[2].number, 9);
    // Line art and outlines are switched each by itself.
    let was = (h.app.display.line_art_only, h.app.display.outline);
    let outlines = h.written("Outlines").unwrap().center();
    click(&mut h, outlines);
    assert_eq!((h.app.display.line_art_only, h.app.display.outline), (was.0, !was.1));
    // The drawing shown is pinned, and a second click takes it off again.
    click(&mut h, panel);
    h.drag();
    let pin = h.written("This drawing").unwrap().center();
    click(&mut h, pin);
    assert_eq!(h.app.display.pinned.len(), 1);
    click(&mut h, pin);
    assert_eq!(h.app.display.pinned, []);
    assert_eq!(h.app.error, None);
}

#[test]
fn alt_drag_moves_the_onion_skin_instead_of_painting() {
    let mut h = Harness::new();
    h.drag();
    let painted = h.painted();
    h.app.tools.frame = 1;
    h.app.display.onion = true;
    // Frame 1 is empty and frame 0's drawing shows as onion skin; drag with Alt held.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let start = Pos2::new(300.0, 350.0);
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(start)]);
    h.frame(vec![Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: alt }]);
    h.frame(vec![Event::PointerMoved(start + egui::vec2(100.0, 0.0))]);
    h.frame(vec![Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: false, modifiers: alt }]);
    let moved = 100.0 / f64::from(h.app.viewport.view.zoom);
    assert!((h.app.display.shift.offset[0] - moved).abs() < 0.5, "{:?}", h.app.display.shift);
    assert_eq!(h.app.session.project().shots[0].layers[0].drawings.len(), 1, "nothing was painted on frame 1");
    assert_eq!(h.painted(), painted, "and the traced drawing itself did not change");
    // With one drawing chosen in the Onion Skin panel, the drag moves that one alone: the
    // move of all stays, and the drawing shows where both put it.
    let drawing = h.app.session.project().shots[0].layers[0].drawings[0].id;
    let all = h.app.display.shift;
    h.app.display.shifting = Some(drawing);
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(start)]);
    h.frame(vec![Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: alt }]);
    h.frame(vec![Event::PointerMoved(start + egui::vec2(0.0, 50.0))]);
    h.frame(vec![Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: false, modifiers: alt }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let own = h.app.display.shifts[&drawing];
    assert!(h.app.display.shift == all && own.offset[0].abs() < 0.5 && (own.offset[1] - moved / 2.0).abs() < 0.5, "{own:?}");
    let both = h.app.display.shift_of(drawing);
    assert!((both.offset[0] - moved).abs() < 0.5 && (both.offset[1] - moved / 2.0).abs() < 0.5, "{both:?}");
    // Outlines only: the onion skin is drawn from other pictures of the same tiles, and
    // nothing of the drawing changes.
    let tiles = h.app.viewport.tiles_shown();
    h.app.display.outline = true;
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() >= tiles && h.painted() == painted && h.app.error.is_none());
    // The outline is as wide on screen whatever the zoom: zoomed out, it is more of the
    // drawing's pixels. (The drawing is held over frame 1: empty it, so it is a ghost.)
    h.app.run("exposure.set", json!({ "layer": h.app.layer.unwrap().0, "frame": 1, "length": 5, "drawing": null }));
    h.frame(vec![]);
    let near = h.app.viewport.outlines_shown();
    h.app.viewport.view.zoom /= 4.0;
    h.frame(vec![]);
    let far = h.app.viewport.outlines_shown();
    assert!(!near.is_empty() && !far.is_empty() && far.first() > near.last(), "{near:?} → {far:?}");
    h.app.display.reset_shifts();
    assert!(!h.app.display.is_shifted());
}

#[test]
fn the_viewers_bar_switches_the_onion_skin_and_the_light_table() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let [onion, _] = h.app.onion_buttons.expect("the switches are in the viewer's bar");
    let before = (h.app.display.onion, h.app.display.light_table);
    click(&mut h, onion.center());
    assert_eq!((h.app.display.onion, h.app.display.light_table), (!before.0, before.1));
    // The harness's window is narrow: the bar runs on under its menu, so the switch is
    // clicked at its left.
    let [_, light] = h.app.onion_buttons.unwrap();
    click(&mut h, light.left_center() + egui::vec2(8.0, 0.0));
    assert_eq!((h.app.display.onion, h.app.display.light_table), (!before.0, !before.1));
    assert!(!h.app.bar_part_here(Panel::Viewport, "onion") || h.app.page != Page::Export, "not in the Export page's player");
}

/// Under All or Over All, the ghosts of every layer in the onion skin are laid on merged,
/// on the graphics card, and none layer by layer; with Outlines Only, or without the card,
/// they are drawn with each layer as before.
#[test]
fn the_onion_skin_is_merged_under_or_over_all() {
    let mut h = Harness::new();
    let first = two_drawings(&mut h);
    run(&mut h, "layer.new");
    let second = two_drawings(&mut h);
    (h.app.display.onion, h.app.display.before, h.app.display.after) = (true, onion::steps(1), onion::steps(0));
    h.app.picked = [first.0, second.0].into();
    h.app.display.place = onion::GhostPlace::Under;
    h.frame(vec![]);
    assert_eq!((h.app.viewport.ghosts_drawn, h.app.viewport.ghosts_merged), (2, 0), "without the card, with each layer");
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the merged onion skin is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    for place in [onion::GhostPlace::Under, onion::GhostPlace::Over] {
        h.app.display.place = place;
        h.frame(vec![]);
        assert_eq!((h.app.viewport.ghosts_drawn, h.app.viewport.ghosts_merged), (0, 2), "{place:?}");
    }
    h.app.display.outline = true;
    h.frame(vec![]);
    assert_eq!((h.app.viewport.ghosts_drawn, h.app.viewport.ghosts_merged), (2, 0), "outlines, with each layer");
    (h.app.display.outline, h.app.display.place) = (false, onion::GhostPlace::WithLayer);
    h.frame(vec![]);
    assert_eq!((h.app.viewport.ghosts_drawn, h.app.viewport.ghosts_merged), (2, 0));
    assert_eq!(h.app.error, None);
}

#[test]
fn the_onion_skin_shows_of_every_layer_picked_and_under_a_peg_in_hand() {
    let mut h = Harness::new();
    let first = two_drawings(&mut h);
    run(&mut h, "layer.new");
    let second = two_drawings(&mut h);
    (h.app.display.onion, h.app.display.before, h.app.display.after) = (true, onion::steps(1), onion::steps(0));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 1, "of the layer in hand alone");
    // Both picked, with one of them in hand: the ghosts of both.
    h.app.picked = [first.0, second.0].into();
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 2);
    // A peg over both, in hand: the ghosts of what it carries.
    h.app.picked.clear();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("layer.setParent", json!({ "layer": first.0, "parent": peg.0 }));
    assert_eq!(h.app.error, None);
    (h.app.layer, h.app.picked) = (None, [peg.0].into());
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 2);
    // With no steps, a look pinned on one of them is all there is.
    let [from, at] = [0, 4].map(|frame| h.app.session.project().shots[0].layer(first).unwrap().exposure.at(frame).unwrap());
    assert_ne!(from, at);
    h.app.display.pinned = vec![onion::Pin { layer: first, drawing: from, frame: 0 }];
    h.app.display.before = onion::steps(0);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 1, "the pinned one alone");
    // With nothing selected, nothing is onion-skinned, though the layer last in hand is
    // still the one drawn on.
    h.app.display.before = onion::steps(1);
    (h.app.layer, h.app.peg, h.app.picked) = (Some(second), None, [second.0].into());
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 1);
    h.app.deselect();
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 0);
}

#[test]
fn a_drawing_held_under_a_moving_peg_is_pinned_in_one_pose() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 9 }));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 0, "position": [0, 0], "animate": true }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 8, "position": [300, 120], "animate": true }));
    assert_eq!(h.app.error, None);
    let drawing = h.app.session.project().shots[0].layer(layer).unwrap().exposure.at(0).unwrap();
    (h.app.layer, h.app.peg, h.app.picked) = (Some(layer), None, Default::default());
    (h.app.display.onion, h.app.display.before, h.app.display.after) = (true, onion::steps(0), onion::steps(0));
    h.app.display.pinned = vec![onion::Pin { layer, drawing, frame: 0 }];
    h.app.tools.frame = 6;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 1, "the pose of frame 0, though the drawing is the one shown");
    h.app.tools.frame = 0;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.ghosts_drawn, 0, "not over itself");
}

#[test]
fn the_onion_skin_and_the_light_table_show_all_a_peg_or_bones_in_hand_move() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let arm = h.app.session.project().shots[0].layers[0].id;
    let bones = json!([{ "angle": 0, "length": 100 }]);
    let chain =
        iskra_model::DeformerId(h.app.run_for("deformer.new", json!({ "layer": arm.0, "origin": [0, 0], "bones": bones })).unwrap()["id"].as_u64().unwrap());
    // A forearm under a peg that follows the bones, and a fist under a peg under that one;
    // another layer, apart.
    let new_layer = |h: &mut Harness| LayerId(h.app.run_for("layer.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let (forearm, fist, apart) = (new_layer(&mut h), new_layer(&mut h), new_layer(&mut h));
    let forearm_peg = PegId(h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap());
    let fist_peg = PegId(h.app.run_for("peg.new", json!({ "parent": forearm_peg.0 })).unwrap()["id"].as_u64().unwrap());
    h.app.run("layer.setParent", json!({ "layer": forearm.0, "parent": forearm_peg.0 }));
    h.app.run("layer.setParent", json!({ "layer": fist.0, "parent": fist_peg.0 }));
    h.app.run("peg.setFollow", json!({ "peg": forearm_peg.0, "deformer": chain.0, "bends": true }));
    assert_eq!(h.app.error, None);
    let ctx = h.ctx.clone();
    let shown = |h: &mut Harness| {
        h.frame(vec![]);
        h.app.viewport.input.onioned.clone()
    };
    let set = |layers: &[LayerId]| layers.iter().copied().collect::<std::collections::BTreeSet<_>>();
    // The forearm's peg: its whole tree, which the light table leaves bright, and fades the rest.
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Peg(forearm_peg)), frame: 0 }]);
    assert_eq!(shown(&mut h), set(&[forearm, fist]));
    assert!(!h.app.viewport.faded(None, fist) && h.app.viewport.faded(None, apart) && h.app.viewport.faded(None, arm));
    // The bones by their row: all they move.
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }, Action::PickBones(chain)]);
    assert_eq!(shown(&mut h), set(&[arm, forearm, fist]));
    assert!(!h.app.viewport.faded(Some(arm), fist) && h.app.viewport.faded(Some(arm), apart));
    // The layer itself: itself alone.
    h.app.timeline_actions(&ctx, vec![Action::Select { node: Some(Node::Layer(arm)), frame: 0 }]);
    assert_eq!(shown(&mut h), set(&[arm]));
    assert!(h.app.viewport.faded(Some(arm), fist));
}

#[test]
fn the_light_table_paints_the_other_layers_faded() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "layer.new");
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    h.app.prefs.viewport_on_card = false;
    // How solid the drawings' tiles are painted, over the paper.
    let painted = |h: &mut Harness| {
        h.time += 1.0 / 60.0;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))), time: Some(h.time), ..Default::default() };
        let mut output = h.ctx.run_ui(input, |ui| h.app.ui(ui));
        output.textures_delta.clear();
        let tile = |shape: &egui::epaint::ClippedShape| match &shape.shape {
            egui::Shape::Mesh(mesh) if h.app.viewport.shown_in.is_some_and(|area| area.contains_rect(shape.clip_rect)) => {
                mesh.vertices.first().map(|v| v.color.a())
            }
            _ => None,
        };
        output.shapes.iter().filter_map(tile).collect::<std::collections::BTreeSet<u8>>()
    };
    h.app.display.light_table = false;
    assert_eq!(painted(&mut h), [255].into(), "both as they are");
    h.app.display.light_table = true;
    let faded = (crate::onion::LIGHT_TABLE_OPACITY * 255.0) as u8;
    assert_eq!(painted(&mut h), [faded, 255].into(), "the other layer faded, the one in hand not");
}

/// A value of a peg edited in Properties is shown on the frame in hand alone: the ghosts of
/// the other frames stay where the peg's keys have them.
#[test]
fn a_pegs_value_edited_in_properties_leaves_the_onion_skin_where_it_is() {
    let mut h = Harness::new();
    // High enough for the peg's fields to be in sight.
    h.size = egui::vec2(1000.0, 1300.0);
    bare_camera(&mut h);
    h.frame(vec![]);
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.run("exposure.setHold", json!({ "layer": layer.0, "frame": 0, "length": 9 }));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    for (frame, x) in [(0, 0), (4, 100), (8, 300)] {
        h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": frame, "position": [x, 0], "animate": true }));
    }
    h.app.timeline.animate = true;
    h.app.tools.frame = 4;
    h.frame(vec![]);
    let places = |h: &Harness| {
        let shot = h.app.session.project().shots[0].clone();
        let posed = h.app.viewport.posed(&shot);
        [0, 4, 8].map(|frame| posed.world(Some(peg), frame).m[4].round())
    };
    assert_eq!(places(&h), [0.0, 100.0, 300.0]);
    let pose = h.app.session.project().shots[0].peg(peg).unwrap().transform_at(4);
    // Moved, its keys on the other frames stay; turned, all its positions do.
    for (now, there) in [
        (iskra_model::Transform { position: [150.0, 0.0], ..pose }, [0.0, 150.0, 300.0]),
        (iskra_model::Transform { rotation: 30.0, ..pose }, [0.0, 100.0, 300.0]),
    ] {
        h.app.viewport.input.live = Some((peg, now, 4));
        assert_eq!(places(&h), there);
    }
    h.app.viewport.input.live = None;
    // Dragged in the panel itself, held: the same.
    let field = *h.app.properties.drawn.fields.first().unwrap();
    let (from, to) = (field.center(), field.center() + egui::vec2(60.0, 0.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(30.0, 0.0))]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![]);
    let [before, now, after] = places(&h);
    assert!((before, after) == (0.0, 300.0) && now > 110.0, "{before} {now} {after}");
    h.frame(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert_eq!(places(&h), [before, now, after], "let go, it is as it was shown");
}
