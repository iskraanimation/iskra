//! The view: zoom and pan, guides, the camera, the viewer's bar.

use super::*;

#[test]
fn a_stroke_is_held_to_the_guide_in_hand_and_the_guide_is_placed_by_its_handles() {
    let mut h = Harness::swatches();
    h.app.brushes.in_hand.raster.brush.size = 4.0;
    run(&mut h, "guide.addRuler");
    let guide = h.app.guide_in_hand().expect("the new ruler is in hand").clone();
    assert_eq!((guide.name.as_str(), h.app.tools.tool, h.app.session.history().undo_label()), ("Ruler", Tool::Brush, Some("New Drawing Guide")));

    // A slanting drag is drawn level, along the ruler: as long as the drag is wide, and
    // no higher than the brush.
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(700.0, 380.0));
    let (width, height) = h.painted().expect("a stroke");
    let (zoom, size) = (h.app.viewport.view.zoom, across(8.0, h.app.brushes.in_hand.raster.brush.hardness));
    assert!(
        (width as f32 - (800.0 / zoom + size)).abs() < 4.0 && height as f32 <= size + 1.0,
        "{width} by {height} at zoom {zoom}, centre {:?}",
        viewport_center(&h)
    );

    // The Shape tool's line is held to it too: dragged out slanting, it lies level.
    run(&mut h, "tool.line");
    h.app.tools.swatch = SwatchId(4);
    h.drag_between(Pos2::new(300.0, 420.0), Pos2::new(700.0, 480.0));
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let ArtContent::Indexed(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("indexed") };
    let bounds = line.bounds();
    let rows: Vec<i32> = line
        .pixels(bounds)
        .into_iter()
        .enumerate()
        .filter(|(_, px)| px.coverage > 0 && px.swatch == SwatchId(4))
        .map(|(i, _)| i as i32 / bounds.width() as i32)
        .collect();
    let tall = rows.iter().max().unwrap_or(&0) - rows.iter().min().unwrap_or(&0) + 1;
    assert!(!rows.is_empty() && tall as f32 <= size.ceil() + 1.0, "{tall} rows of {}", rows.len());
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Line"), &None));
    h.app.tools.tool = Tool::Brush;

    // The ruler's second handle turns it: dragged to straight under its first, the ruler
    // stands upright, in one undo step, and the next stroke goes down however it slants.
    let center = viewport_center(&h);
    let handles: Vec<Pos2> = guide.kind.handles().into_iter().map(|at| h.app.viewport.view.to_screen(center, at)).collect();
    h.drag_between(handles[1], handles[0] + egui::vec2(0.0, 80.0));
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Change Drawing Guide")));
    let turned = h.app.guide_in_hand().unwrap().kind.clone();
    assert!(matches!(turned, iskra_model::GuideKind::Ruler { at, angle } if at == [0.0, 0.0] && (angle - 90.0).abs() < 0.5), "{turned:?}");
    h.app.tools.swatch = SwatchId(3);
    h.drag_between(Pos2::new(400.0, 290.0), Pos2::new(440.0, 400.0));
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let ArtContent::Indexed(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("indexed") };
    let bounds = line.bounds();
    let red = line.pixels(bounds).into_iter().enumerate().filter(|(_, pixel)| pixel.coverage > 0 && pixel.swatch == SwatchId(3));
    let at: Vec<(i32, i32)> = red.map(|(i, _)| (i as i32 % bounds.width() as i32, i as i32 / bounds.width() as i32)).collect();
    let span = |of: fn(&(i32, i32)) -> i32| at.iter().map(of).max().unwrap_or(0) - at.iter().map(of).min().unwrap_or(0) + 1;
    let (width, height) = (span(|at| at.0), span(|at| at.1));
    assert!(width as f32 <= size.ceil() + 1.0 && (height as f32 - (220.0 / zoom + size)).abs() < 4.0, "{width} by {height}");

    // Switched off, the pen is free and the guide not shown, and it is in hand still, as it was
    // placed; another one taken is on.
    let strokes = |h: &Harness| h.app.viewport.held_guide.is_some();
    h.frame(vec![]);
    assert!(strokes(&h));
    run(&mut h, "guide.toggle");
    h.frame(vec![]);
    assert!(!strokes(&h) && h.app.guide_in_hand().is_some_and(|held| held.kind == turned) && h.app.prefs.guide_off);
    let at = viewport_center(&h);
    h.app.tools.swatch = SwatchId(5);
    h.drag_between(at, at + egui::vec2(120.0, 120.0));
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let ArtContent::Indexed(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("indexed") };
    let bounds = line.bounds();
    let free = line.pixels(bounds).into_iter().enumerate().filter(|(_, pixel)| pixel.coverage > 0 && pixel.swatch == SwatchId(5));
    let across: std::collections::BTreeSet<i32> = free.map(|(i, _)| i as i32 % bounds.width() as i32).collect();
    assert!(across.len() as f32 > size * 3.0, "it slants: {} across", across.len());
    run(&mut h, "guide.toggle");
    h.frame(vec![]);
    assert!(strokes(&h));
    run(&mut h, "guide.toggle");
    run(&mut h, "guide.addPerspective1");
    assert!(!h.app.viewport.guide_off && h.app.guide_in_hand().is_some_and(|held| held.id != guide.id));
    let second = h.app.viewport.guide.unwrap();
    h.app.run("guide.remove", json!({ "guide": second.0 }));
    h.app.viewport.guide = Some(guide.id);

    // Put away, the pen is free again; removed, the shot has it no more.
    run(&mut h, "guide.putAway");
    assert!(h.app.guide_in_hand().is_none() && h.app.session.project().shots[0].guides.len() == 1);
    h.app.run("guide.remove", json!({ "guide": guide.id.0 }));
    assert!(h.app.session.project().shots[0].guides.is_empty());
}

#[test]
fn the_unity_grid_draws_a_square_for_each_unit_of_the_importers_size() {
    let mut h = Harness::new();
    h.frame(vec![]);
    assert!(h.app.viewport.unity_lines.is_empty(), "off to begin with");
    run(&mut h, "guide.unityGrid");
    h.frame(vec![]);
    // The upright lines, left to right, and how far apart they are on screen.
    let apart = |h: &Harness| {
        let mut xs: Vec<f32> = h.app.viewport.unity_lines.iter().filter(|(a, b)| (a.x - b.x).abs() < 0.01).map(|(a, _)| a.x).collect();
        xs.sort_by(f32::total_cmp);
        assert!(xs.len() > 2, "{xs:?}");
        xs[1] - xs[0]
    };
    let zoom = h.app.viewport.view.zoom;
    let wide = apart(&h);
    assert!((wide - 100.0 * zoom).abs() < 0.5, "a hundred scene units a square: {wide} at {zoom}");
    // At 50 pixels a unit, half as wide.
    h.app.prefs.unity_units = 50.0;
    h.frame(vec![]);
    assert!((apart(&h) - wide / 2.0).abs() < 0.5);
    // Off again from the View menu's command.
    run(&mut h, "guide.unityGrid");
    h.frame(vec![]);
    assert!(h.app.viewport.unity_lines.is_empty());
}

#[test]
fn the_viewers_zoom_slider_leaves_the_zoom_alone_until_it_is_dragged() {
    let mut h = Harness::new();
    let pan = h.app.viewport.view.pan;
    // A zoom between whole percents, and the furthest out and in the view goes.
    for zoom in [0.3337, view::MIN_ZOOM, view::MAX_ZOOM] {
        h.app.viewport.view.zoom = zoom;
        for _ in 0..3 {
            h.frame(vec![]);
        }
        assert_eq!((h.app.viewport.view.zoom, h.app.viewport.view.pan), (zoom, pan));
    }
}

#[test]
fn the_viewers_bar_fits_the_frame_in_the_view() {
    let mut h = Harness::new();
    // As the View menu's command fits it.
    run(&mut h, "view.fit");
    h.frame(vec![]);
    let fitted = h.app.viewport.view;
    h.app.viewport.view.zoom *= 3.0;
    h.app.viewport.view.pan.x += 80.0;
    h.frame(vec![]);
    let fit = h.app.fit_button.expect("the Fit button is in the viewer's bar");
    click(&mut h, fit.center());
    let view = h.app.viewport.view;
    assert!((view.zoom - fitted.zoom).abs() < 1e-3 && (view.pan - fitted.pan).length() < 0.5, "{view:?} for {fitted:?}");
}

#[test]
fn the_viewers_bar_has_the_guides_and_the_aspect_mask() {
    let mut h = Harness::new();
    // The harness's window is narrow: the bar's other parts are hidden, for these to be seen.
    let bar = h.app.prefs.viewport_bars.entry(h.app.page).or_default();
    bar.hidden = ["display", "zoom", "follow", "onion"].map(str::to_string).into();
    h.frame(vec![]);
    let guides = h.app.guides_menu.expect("the Guides menu is in the viewer's bar");
    // A guide is switched on from its menu, and shown over the camera's frame.
    click(&mut h, guides.left_center() + egui::vec2(8.0, 0.0));
    click(&mut h, guides.left_bottom() + egui::vec2(24.0, 14.0));
    assert_eq!(h.app.prefs.guides, [prefs::Guide::ActionSafe]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.input.guides, [prefs::Guide::ActionSafe]);
    assert!(h.app.guides_menu.is_some());
    // A mask is picked from its menu.
    let mask = h.app.mask_menu.unwrap();
    h.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    click(&mut h, mask.left_center() + egui::vec2(8.0, 0.0));
    click(&mut h, mask.left_bottom() + egui::vec2(24.0, 38.0));
    assert_eq!(h.app.prefs.aspect_mask, Some(4.0 / 3.0), "the first after None");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.input.aspect_mask, Some(4.0 / 3.0));
    // Clip, a switch in front of the mask, off to begin with, cuts the viewer to the
    // camera's frame; the mask stays.
    assert!(!h.app.prefs.clip && h.app.viewport.clipped.is_none());
    let clip = h.app.clip_button.expect("Clip is in the viewer's bar");
    assert!(clip.right() <= mask.left(), "in front of the mask");
    click(&mut h, clip.center());
    h.frame(vec![]);
    assert!(h.app.prefs.clip && h.app.viewport.clipped.is_some());
    assert_eq!(h.app.viewport.input.aspect_mask, Some(4.0 / 3.0));
    // From the View menu, off again.
    let ctx = h.ctx.clone();
    h.app.run_menu_command("view.clip", &ctx);
    h.frame(vec![]);
    assert!(!h.app.prefs.clip && h.app.viewport.clipped.is_none());
    // On the Storyboard page too, and not on the Export page, whose burn-in is its own.
    for (page, shown) in [(Page::Storyboard, true), (Page::Export, false)] {
        h.app.page = page;
        assert_eq!((h.app.bar_part_here(Panel::Viewport, "guides"), h.app.bar_part_here(Panel::Viewport, "mask")), (shown, shown), "{page:?}");
    }
    // The Export page's player is cut to the frame with Clip off, and its View menu has no
    // Clip; the Storyboard page's follows Clip.
    for (page, cut, listed) in [("page.export", true, false), ("page.storyboard", false, true)] {
        run(&mut h, page);
        h.frame(vec![]);
        let view = h.app.menu_bar().into_iter().find(|(menu, _)| menu == "View").map(|(_, nodes)| nodes).unwrap_or_default();
        let has_clip = view.iter().any(|node| matches!(node, menus::MenuNode::Item(entry) if entry.id == "view.clip"));
        assert_eq!((h.app.viewport.clipped.is_some(), has_clip), (cut, listed), "{page}");
    }
}

#[test]
fn the_viewport_looks_through_the_camera_and_a_stroke_lands_where_it_is_seen() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let layer = h.app.layer.unwrap();
    // The camera gets a peg, which is selected. Pulled back by its own distance it sees
    // what is at depth 0 at half its size; panned too, it looks 100 units to the right.
    run(&mut h, "camera.addPeg");
    let rig = h.app.peg.expect("the camera's peg is selected");
    let shot = h.app.session.project().shots[0].clone();
    assert_eq!((shot.camera.parent, shot.peg(rig).map(|peg| peg.name.as_str())), (Some(rig), Some("Camera-P")));
    let distance = shot.camera.distance;
    h.app.run("peg.setTransform", json!({ "peg": rig.0, "depth": distance, "position": [100.0, 0.0] }));
    let name = h.app.timeline.names.iter().find(|(node, _)| *node == Node::Layer(layer)).expect("the layer has a row").1;
    click(&mut h, name.left_center() + egui::vec2(6.0, 0.0));
    assert_eq!((h.app.peg, h.app.layer), (None, Some(layer)));

    // A stroke across the screen is twice as long in the scene as it is on the frame, and
    // the brush twice as wide: on the drawing, at two pixels a unit, four times.
    h.drag();
    assert_eq!(h.app.error, None);
    let bounds = h.app.session.project().shots[0].layers[0].drawing_at(0).expect("the stroke made a drawing").drawing.bounds();
    let (zoom, size) = (f64::from(h.app.viewport.view.zoom), f64::from(h.app.brushes.in_hand.raster.brush.size));
    let length = 4.0 * 400.0 / zoom;
    assert!((f64::from(bounds.width()) - (length + 4.0 * size)).abs() < 10.0, "{bounds:?} for a stroke of {length} pixels with a brush of {size}");
    assert!((f64::from(bounds.height()) - 4.0 * size).abs() < 6.0, "{bounds:?}");
    // It starts where the camera sees the pointer: twice as far from where it looks.
    let [x, _] = h.app.viewport.view.to_scene(viewport_center(&h), Pos2::new(300.0, 350.0));
    let starts = 2.0 * (2.0 * x + 100.0) - 2.0 * size;
    assert!((f64::from(bounds.x0) - starts).abs() < 6.0, "{bounds:?} for a stroke from x {x} of the frame");
    let tiles = h.app.viewport.tiles_shown();
    assert!(tiles > 0, "and it is drawn there");

    // The flat view shows the scene as it lies, with what the camera sees outlined: twice
    // the frame, about the point it looks at.
    assert!(h.app.viewport.camera_frame.is_none());
    run(&mut h, "view.flat");
    h.frame(vec![]);
    let seen = h.app.viewport.camera_frame.expect("the camera's frame is outlined");
    let width = f64::from(h.app.session.project().settings.width) * zoom;
    assert!((f64::from(seen[1].x - seen[0].x) - 2.0 * width).abs() < 1.0, "{seen:?}");
    let looks_at = h.app.viewport.view.to_screen(viewport_center(&h), [100.0, 0.0]);
    assert!((seen[0].x + (seen[1].x - seen[0].x) / 2.0 - looks_at.x).abs() < 1.0 && (seen[0].y + (seen[3].y - seen[0].y) / 2.0 - looks_at.y).abs() < 1.0);
    // Behind the camera, a layer is seen flat only.
    run(&mut h, "peg.addParent");
    let lift = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "depth": distance * 3.0 }));
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() > 0);
    run(&mut h, "view.flat");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.tiles_shown(), 0, "the camera has it behind it");

    // The Transform tool moves the camera's peg with the pointer, as the scene lies: a drag
    // of 100 points to the right pans the camera right by as many points of the scene.
    h.app.peg = Some(rig);
    h.app.layer = None;
    h.app.tools.tool = Tool::Transform;
    let before = peg_transform(&h, rig).position;
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(400.0, 300.0));
    let after = peg_transform(&h, rig).position;
    assert!((after[0] - before[0] - 100.0 / zoom).abs() < 1.0 && (after[1] - before[1]).abs() < 1.0, "{before:?} {after:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
}

#[test]
fn a_drawing_shown_too_large_is_marked_and_guides_lie_on_the_frame() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let lift = h.app.peg.unwrap();
    let distance = h.app.session.project().shots[0].camera.distance;
    assert!(h.app.viewport.coarse.is_empty(), "at twice the shot's resolution a drawing has pixels to spare");
    // Three quarters of the way to the camera it is four times the size: two pixels of
    // the picture to each of its own.
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "depth": distance * 0.75 }));
    h.frame(vec![]);
    let [(coarse, by)] = h.app.viewport.coarse[..] else { panic!("one layer is shown too large: {:?}", h.app.viewport.coarse) };
    assert!(coarse == layer && (by - 2.0).abs() < 1e-6, "{by}");
    // Kept at the size it was seen at, it is moved back without that.
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "depth": 0.0, "keepSize": true }));
    h.frame(vec![]);
    assert_eq!(peg_transform(&h, lift).scale, [4.0, 4.0]);
    assert_eq!(h.app.viewport.coarse.len(), 1, "as large as before, so as soft");

    // The timeline marks the frames on which it is too large: here all of the shot, and
    // with the depth keyed back to nothing by frame 8, only its first frames.
    let marks = |h: &Harness| h.app.timeline.coarse_marks.iter().map(|(layer, start, mark)| (*layer, *start, mark.width())).collect::<Vec<_>>();
    let whole = marks(&h);
    assert!(matches!(whole[..], [(marked, 0, width)] if marked == layer && width > 100.0), "{whole:?}");
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.app.run("peg.setKey", json!({ "peg": lift.0, "frame": 0 }));
    h.app.run("peg.setTransform", json!({ "peg": lift.0, "frame": 8, "depth": 0.0, "scale": [1.0, 1.0], "position": [0.0, 0.0] }));
    h.frame(vec![]);
    let part = marks(&h);
    assert!(matches!(part[..], [(_, 0, width)] if width > 16.0 && width < 8.0 * 16.0), "{part:?}");
    h.app.run("peg.removeKey", json!({ "peg": lift.0, "frame": 8 }));
    h.frame(vec![]);

    // Guides are the user's: switched on and off from the View menu, kept in the preferences.
    run(&mut h, "guide.thirds");
    run(&mut h, "guide.actionSafe");
    assert_eq!(h.app.prefs.guides, [prefs::Guide::Thirds, prefs::Guide::ActionSafe]);
    assert!((commands::command("guide.thirds").unwrap().checked.unwrap())(&h.app));
    run(&mut h, "view.flat");
    run(&mut h, "guide.thirds");
    assert_eq!(h.app.prefs.guides, [prefs::Guide::ActionSafe]);
    run(&mut h, "view.flat");

    // A mask dims the frame outside its shape: the 16:9 frame under 2.39:1 has a band above and below.
    assert!(h.app.viewport.masked.is_empty());
    h.app.prefs.aspect_mask = Some(2.39);
    h.frame(vec![]);
    let bands = h.app.viewport.masked.clone();
    assert_eq!(bands.len(), 2);
    assert!(bands[0][0].y < bands[0][3].y && bands[0][3].y < bands[1][0].y && bands[0][0].x == bands[1][0].x, "{bands:?}");

    // Guides of the user's own are made in a window, and kept in the preferences.
    run(&mut h, "guide.edit");
    h.frame(vec![]);
    h.app.prefs.user_guides.push(prefs::UserGuide::new("Scope".to_string()));
    h.app.prefs.user_guides.push(prefs::UserGuide { kind: prefs::GuideKind::Grid { columns: 4, rows: 3 }, ..prefs::UserGuide::new("Grid".to_string()) });
    h.frame(vec![]);
    assert_eq!((h.app.viewport.input.user_guides.len(), &h.app.error), (2, &None));
    let saved = serde_json::to_string(&h.app.prefs).unwrap();
    assert_eq!(serde_json::from_str::<Preferences>(&saved).unwrap().user_guides, h.app.prefs.user_guides);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!h.app.editing_guides);
}

#[test]
fn a_corner_of_the_cameras_frame_dragged_zooms_the_camera_and_moves_it_at_once() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "camera.addPeg");
    let rig = h.app.session.project().shots[0].camera.parent.unwrap();
    run(&mut h, "tool.camera");
    h.frame(vec![]);
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let (width, height) = {
        let settings = &h.app.session.project().settings;
        (f64::from(settings.width), f64::from(settings.height))
    };
    // A square on each corner of the frame. The bottom right one dragged half way to the
    // top left: the frame is half as large, and the top left corner stays.
    let [top_left, _, bottom_right, _] = h.app.viewport.frame_handles[..] else { panic!("four handles: {:?}", h.app.viewport.frame_handles) };
    let (steps, half_way) = (h.app.session.history().entries().len(), top_left + (bottom_right - top_left) / 2.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(bottom_right)]);
    h.frame(vec![button(bottom_right, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(bottom_right + (half_way - bottom_right) * (step as f32 / 10.0))]);
    }
    // While it is dragged the frame as it would be is shown, and nothing has changed yet.
    let preview = h.app.viewport.frame_preview.expect("the frame as it would be");
    assert!((preview[0] - top_left).length() < 1.0 && (preview[2] - half_way).length() < 1.0, "{preview:?}");
    assert_eq!((shot(&h).camera.zoom_at(0), h.app.session.history().entries().len()), (1.0, steps));
    h.frame(vec![button(half_way, false)]);
    h.frame(vec![]);
    // Let go, the camera is zoomed to twice and has gone to the middle of that frame: one step.
    let (zoomed, position) = (shot(&h).camera.zoom_at(0), shot(&h).peg(rig).unwrap().transform_at(0).position);
    assert!((zoomed - 2.0).abs() < 0.02, "{zoomed}");
    assert!((position[0] + width / 4.0).abs() < 4.0 && (position[1] + height / 4.0).abs() < 4.0, "{position:?}");
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps + 1, &None));
    // What was at the old frame's top left corner is at the new one's.
    let seen = shot(&h).seen(0.0, 0).unwrap().apply(iskra_drawing::Point::new(-width / 2.0, -height / 2.0));
    assert!((seen.x + width / 2.0).abs() < 8.0 && (seen.y + height / 2.0).abs() < 8.0, "{seen:?}");
    // With Alt the frame keeps its middle: the camera zooms and stays.
    h.frame(vec![]);
    let corner = h.app.viewport.frame_handles[2];
    let centre = h.app.viewport.frame_handles[0] + (corner - h.app.viewport.frame_handles[0]) / 2.0;
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    h.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(corner)]);
    h.frame(vec![Event::PointerButton { pos: corner, button: PointerButton::Primary, pressed: true, modifiers: alt }]);
    let to = corner + (centre - corner) / 2.0;
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(corner + (to - corner) * (step as f32 / 10.0))]);
    }
    h.frame(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: alt }]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let (again, stayed) = (shot(&h).camera.zoom_at(0), shot(&h).peg(rig).unwrap().transform_at(0).position);
    assert!((again - 4.0).abs() < 0.08 && (stayed[0] - position[0]).abs() < 0.01 && (stayed[1] - position[1]).abs() < 0.01, "{again} {stayed:?}");
}

#[test]
fn a_tilted_layer_is_seen_in_perspective_and_drawn_on_in_the_flat_view() {
    let mut h = Harness::swatches();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.frame(vec![]);
    let fields = h.app.properties.drawn.fields.len();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "tilt": [50.0, 20.0] }));
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Tilt Peg")));
    assert_eq!(peg_transform(&h, peg).tilt, [50.0, 20.0]);
    assert_eq!(h.app.properties.drawn.fields.len(), fields + 2, "a peg that tilts shows its tilt in Properties");

    // Through the camera the layer is seen in perspective, and the pen has no way back to it.
    (h.app.layer, h.app.peg) = (Some(layer), None);
    let (steps, painted) = (h.app.session.history().entries().len(), h.painted());
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(500.0, 420.0));
    assert_eq!((h.app.session.history().entries().len(), h.painted()), (steps, painted));
    // In the flat view it lies as it was drawn, and is drawn on.
    run(&mut h, "view.flat");
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(500.0, 420.0));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label()), (steps + 1, Some("Brush Stroke")));
    assert_ne!(h.painted(), painted);
    run(&mut h, "view.flat");

    // The top and side views and a playing shot go on drawing it.
    run(&mut h, "panel.topView");
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
}

#[test]
fn the_viewers_art_layers_part_shows_one_alone_and_says_which_is_drawn_on() {
    let mut h = Harness::new();
    art_layers_alone(&mut h);
    let at = |h: &Harness, index: usize| h.app.art_buttons[index].center();
    assert_eq!(h.app.art_buttons.len(), 4, "All, Over, Line, Colour");
    let on = at(&h, 2);
    click(&mut h, on);
    assert_eq!((h.app.tools.art, h.app.display.shown_art), (ArtLayerKind::LineArt, None), "drawn on, all shown");
    let on = at(&h, 0);
    click(&mut h, on);
    assert_eq!((h.app.display.shown_art, h.app.display.shown_art_all), (Some(ArtLayerKind::LineArt), true), "alone, in every drawing");
    let on = at(&h, 3);
    click(&mut h, on);
    assert_eq!((h.app.tools.art, h.app.display.shown_art), (ArtLayerKind::ColourArt, Some(ArtLayerKind::ColourArt)));
    let on = at(&h, 0);
    click(&mut h, on);
    assert_eq!((h.app.tools.art, h.app.display.shown_art), (ArtLayerKind::ColourArt, None));
}

#[test]
fn the_viewers_bars_are_laid_out_on_each_page_apart() {
    let mut h = Harness::new();
    let open = |h: &mut Harness, page: &str| {
        run(h, page);
        h.frame(vec![]);
        h.frame(vec![]);
    };
    // On the Animation page: Art Layers at the foot.
    art_layers_alone(&mut h);
    let from = bar::BarLayout::grip(&h.ctx, Panel::Viewport.title(), "art").expect("the part's grip").center();
    let view = h.app.viewport.shown_in.expect("the viewer is drawn");
    h.drag_between(from, Pos2::new(view.center().x, view.bottom() - 4.0));
    h.frame(vec![]);
    let animation = h.app.prefs.bar(Page::Animation, Panel::Viewport);
    assert!(animation.below.contains("art") && h.app.viewport_foot.is_some());
    // The Storyboard page's and the Export page's are as they start, with no bar at the foot.
    for page in ["page.storyboard", "page.export"] {
        open(&mut h, page);
        assert_eq!((h.app.prefs.bar(h.app.page, Panel::Viewport), h.app.viewport_foot), (Default::default(), None), "{page}");
    }
    // A part added on the Storyboard page is on that page alone.
    open(&mut h, "page.storyboard");
    let mut storyboard = bar::BarLayout::default();
    storyboard.add(Panel::Viewport, "volume");
    h.app.prefs.set_bar(h.app.page, Panel::Viewport, storyboard.clone());
    h.frame(vec![]);
    open(&mut h, "page.animation");
    assert!(h.app.prefs.bar(Page::Animation, Panel::Viewport) == animation && h.app.viewport_foot.is_some());
    assert_eq!((h.app.prefs.bar(Page::Storyboard, Panel::Viewport), &h.app.error), (storyboard, &None));
}

#[test]
fn a_part_of_the_viewers_bar_is_dragged_to_a_bar_at_its_foot_and_back() {
    let mut h = Harness::new();
    art_layers_alone(&mut h);
    assert_eq!(h.app.viewport_foot, None, "no bar at the foot until a part is put there");
    let grip = |h: &Harness| bar::BarLayout::grip(&h.ctx, Panel::Viewport.title(), "art").expect("the part's grip").center();
    let view = h.app.viewport.shown_in.expect("the viewer is drawn");
    let from = grip(&h);
    h.drag_between(from, Pos2::new(view.center().x, view.bottom() - 4.0));
    h.frame(vec![]);
    let layout = h.app.prefs.viewport_bars.get(&h.app.page).cloned().unwrap_or_default();
    assert!(layout.below.contains("art"), "{layout:?}");
    let foot = h.app.viewport_foot.expect("the bar at the foot");
    assert!(foot.contains(grip(&h)) && h.app.art_buttons.iter().all(|button| foot.contains(button.center())));
    // Its buttons work there as at the top.
    let over = h.app.art_buttons[1].center();
    click(&mut h, over);
    assert_eq!(h.app.tools.art, ArtLayerKind::Overart);
    // Dragged into the upper half, it is back at the top, and the foot's bar goes.
    let from = grip(&h);
    h.drag_between(from, Pos2::new(view.center().x, view.top() + 30.0));
    h.frame(vec![]);
    assert!(h.app.prefs.viewport_bars.get(&h.app.page).is_some_and(|layout| layout.below.is_empty()));
    assert_eq!(h.app.viewport_foot, None);
}

#[test]
fn the_surround_is_white_without_a_mask_and_darker_when_clipped() {
    let mut h = Harness::new();
    h.app.prefs.canvas_surround = 128;
    assert_eq!(h.app.surround(), Color32::WHITE);
    h.app.prefs.aspect_mask = Some(16.0 / 9.0);
    assert_eq!(h.app.surround(), Color32::from_gray(128));
    h.app.prefs.clip = true;
    assert_eq!(h.app.surround(), Color32::from_gray(CLIPPED_SURROUND));
    (h.app.prefs.clip, h.app.page) = (false, Page::Export);
    assert_eq!(h.app.surround(), Color32::from_gray(CLIPPED_SURROUND), "the Export page is always clipped");
}

#[test]
fn the_viewer_shows_what_the_display_shows() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let bottom = h.app.layer.unwrap();
    h.app.run("layer.rename", json!({ "layer": bottom.0, "name": "Sky" }));
    run(&mut h, "layer.new");
    h.frame(vec![]);
    // The rows of the timeline are in stacking order, the new layer on top.
    let rows = |h: &Harness| h.app.timeline.names.iter().map(|(node, _)| *node).collect::<Vec<_>>();
    let top = h.app.session.project().shots[0].stack()[0];
    assert_eq!(rows(&h), [Node::Layer(top), Node::Layer(bottom)]);
    // Moved under the sky in its composite, it is under it in the timeline too.
    h.app.run("layer.move", json!({ "layer": top.0, "index": 1 }));
    h.frame(vec![]);
    assert_eq!(rows(&h), [Node::Layer(bottom), Node::Layer(top)]);

    // A layer that is connected to nothing is not seen: no tile of it is drawn, though it
    // can still be selected and is still in the shot.
    h.app.layer = Some(bottom);
    h.drag();
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() > 0);
    h.app.run("node.disconnect", json!({ "node": { "layer": bottom.0 } }));
    h.frame(vec![]);
    assert_eq!((h.app.viewport.tiles_shown(), rows(&h), &h.app.error), (0, vec![Node::Layer(top), Node::Layer(bottom)], &None));
    // With the display on that layer alone, it is all that is seen.
    h.app.run("display.set", json!({ "node": { "layer": bottom.0 } }));
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_shown() > 0 && h.app.session.project().shots[0].stack() == [bottom]);
}

#[test]
fn dragging_with_space_held_pans_instead_of_painting() {
    let mut h = Harness::new();
    let before = h.app.viewport.view.pan;
    h.frame(vec![Event::Key { key: Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.drag();
    assert_eq!(h.painted(), None);
    assert!((h.app.viewport.view.pan - before - egui::vec2(400.0, 0.0)).length() < 1.0, "{:?}", h.app.viewport.view.pan);
}

#[test]
fn keys_step_the_zoom_and_reset_the_view() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let fitted = h.app.viewport.view.zoom;
    // Harmony's keys: 2 in a step, 1 out a step, Shift+Z to 100%, Shift+M zoom and turn.
    press(&mut h, Modifiers::NONE, Key::Num2);
    let stepped = h.app.viewport.view.zoom;
    assert!(stepped > fitted, "{stepped} from {fitted}");
    press(&mut h, Modifiers::NONE, Key::Num1);
    press(&mut h, Modifiers::NONE, Key::Num1);
    assert!(h.app.viewport.view.zoom < fitted);
    press(&mut h, Modifiers::SHIFT, Key::Z);
    assert_eq!(h.app.viewport.view.zoom, 1.0);
    h.app.viewport.view.rotation = 0.5;
    h.app.viewport.view.pan.x += 80.0;
    press(&mut h, Modifiers::SHIFT, Key::M);
    assert_eq!(h.app.viewport.view, view::View::default());
    // Also halfway through a stroke, with the brush still down.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let from = Pos2::new(300.0, 350.0);
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(40.0, 0.0))]);
    press(&mut h, Modifiers::NONE, Key::Num2);
    assert_eq!(h.app.viewport.view.zoom, 1.5);
    h.frame(vec![button(from + egui::vec2(40.0, 0.0), false)]);
    h.frame(vec![]);
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"));
}

#[test]
fn a_mouse_wheel_zooms_about_the_pointer_and_a_trackpad_pans() {
    let mut h = Harness::new();
    let pointer = Pos2::new(500.0, 300.0);
    h.frame(vec![Event::PointerMoved(pointer)]);
    let center = h.app.viewport.shown_in.expect("the viewport is shown").center();
    let (before, under) = (h.app.viewport.view, h.app.viewport.view.to_scene(center, pointer));
    let wheel = |unit, delta| Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE };
    h.frame(vec![wheel(egui::MouseWheelUnit::Line, egui::vec2(0.0, 1.0))]);
    let view = h.app.viewport.view;
    assert!((view.zoom / before.zoom - 1.2).abs() < 1e-4, "a notch forward zooms in: {view:?}");
    assert!((view.to_screen(center, under) - pointer).length() < 0.01, "about the pointer");
    h.frame(vec![wheel(egui::MouseWheelUnit::Line, egui::vec2(0.0, -1.0))]);
    assert!((h.app.viewport.view.zoom - before.zoom).abs() < 1e-4, "and back out");
    let zoom = h.app.viewport.view.zoom;
    h.frame(vec![wheel(egui::MouseWheelUnit::Point, egui::vec2(0.0, -30.0))]);
    h.frame(vec![]);
    let view = h.app.viewport.view;
    assert_eq!(view.zoom, zoom, "a trackpad's scroll doesn't zoom");
    assert!((view.pan.y - before.pan.y + 30.0).abs() < 0.5, "it pans: {view:?}");
}

#[test]
fn dragging_with_space_and_cmd_held_zooms_instead_of_panning() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let before = h.app.viewport.view;
    let held = Modifiers::COMMAND;
    h.frame(vec![Event::ModifiersChanged(held), Event::Key { key: Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: held }]);
    h.drag();
    let view = h.app.viewport.view;
    assert_eq!(h.painted(), None);
    assert!(view.zoom > before.zoom * 10.0, "dragged right, it zooms in: {view:?}");
    let center = h.app.viewport.shown_in.unwrap().center();
    let from = Pos2::new(300.0, 350.0);
    assert!((view.to_screen(center, before.to_scene(center, from)) - from).length() < 0.5, "about where the drag began");
}

#[test]
fn the_zoom_tool_zooms_by_drag_click_and_box() {
    let mut h = Harness::new();
    press(&mut h, Modifiers::ALT, Key::Z);
    assert_eq!(h.app.tools.tool, Tool::Zoom);
    h.frame(vec![]);
    let center = h.app.viewport.shown_in.expect("the viewport is shown").center();
    // Pressed at `from` with `held`, dragged to `to` and let go.
    let gesture = |h: &mut Harness, held: Modifiers, from: Pos2, to: Pos2| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: held };
        h.frame(vec![Event::ModifiersChanged(held), Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
        }
        h.frame(vec![button(to, false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    let (from, before) = (Pos2::new(300.0, 350.0), h.app.viewport.view);
    let under = before.to_scene(center, from);
    gesture(&mut h, Modifiers::NONE, from, from + egui::vec2(100.0, 0.0));
    let view = h.app.viewport.view;
    assert!(view.zoom > before.zoom * 2.0, "dragged right, it zooms in: {view:?}");
    assert!((view.to_screen(center, under) - from).length() < 0.5, "about where it was pressed");
    gesture(&mut h, Modifiers::NONE, from, from - egui::vec2(0.0, 100.0));
    assert!(h.app.viewport.view.zoom < view.zoom, "dragged up, out");
    assert_eq!(h.painted(), None, "nothing is drawn");
    // A click steps in, an Alt-click out.
    h.app.viewport.view.zoom = 1.0;
    gesture(&mut h, Modifiers::NONE, from, from);
    assert_eq!(h.app.viewport.view.zoom, 1.5);
    gesture(&mut h, Modifiers::ALT, from, from);
    gesture(&mut h, Modifiers::ALT, from, from);
    assert_eq!(h.app.viewport.view.zoom, 2.0 / 3.0);
    // With Shift a box, which fills the view once let go.
    let (corner, zoom) = (Pos2::new(400.0, 300.0), h.app.viewport.view.zoom);
    let middle = h.app.viewport.view.to_scene(center, corner + egui::vec2(25.0, 25.0));
    gesture(&mut h, Modifiers::SHIFT, corner, corner + egui::vec2(50.0, 50.0));
    let view = h.app.viewport.view;
    assert!(view.zoom > zoom * 5.0, "{view:?}");
    assert!((view.to_screen(center, middle) - center).length() < 0.5, "the box's middle is the view's");
}

#[test]
fn the_viewer_looks_through_another_display_until_another_shot_is_shown() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    let shot = |h: &Harness| (*h.app.session.project().shots[0]).clone();
    // One display alone: the View menu has no list of them.
    assert!(!h.app.menu_bar().iter().any(|(_, nodes)| format!("{nodes:?}").contains("display.main")));
    // The viewer has a bar of its own above it, with the display in it.
    let panel = |h: &Harness| h.app.dock_drawn.1.iter().find(|g| g.showing() == Some(Panel::Viewport)).unwrap().content;
    let under = |h: &Harness| h.app.viewport.shown_in.unwrap().top() - panel(h).top();
    assert!(Panel::Viewport.bar_parts().iter().any(|part| part.id == "display") && under(&h) > 10.0, "{}", under(&h));
    // With all its parts hidden it is a thin line with the menu that shows them again.
    let hidden = bar::BarLayout { hidden: ["display".to_string()].into(), ..Default::default() };
    h.app.prefs.viewport_bars.insert(h.app.page, hidden.clone());
    h.frame(vec![]);
    assert_eq!(h.app.prefs.viewport_bars.get(&h.app.page), Some(&hidden), "kept with the preferences");
    h.app.prefs.viewport_bars.clear();
    h.frame(vec![]);
    h.app.run("display.new", json!({ "name": "Matte" }));
    let matte = shot(&h).displays[0].id;
    h.frame(vec![]);
    let listed = |h: &Harness| h.app.menu_bar().iter().any(|(_, nodes)| format!("{nodes:?}").contains("display.main"));
    // The Storyboard page shows the main one alone: no choice there, in the menu or the bar.
    let page = h.app.page;
    h.app.page = Page::Storyboard;
    assert!(!listed(&h) && !h.app.bar_part_here(Panel::Viewport, "display"));
    h.app.page = page;
    assert!(listed(&h) && h.app.bar_part_here(Panel::Viewport, "display"));
    // Looked through, the viewer shows what it shows, nothing here, and says so.
    let before = h.app.viewport.evaluated();
    h.app.run_menu_command(&format!("display.{}", matte.0), &ctx);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.evaluated(), before + 1, "the shot as the matte shows it, through the cache");
    assert_eq!(h.app.viewport.viewing_said.as_deref(), Some("Matte"));
    // Its frames are kept as the main one's are: standing still, it is evaluated no more.
    let evaluated = h.app.viewport.evaluated();
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.evaluated(), evaluated);
    assert_eq!((h.app.viewport.posed(&shot(&h)).display, shot(&h).display.is_some()), (None, true), "the shot is as it was");
    // The Storyboard page shows the main one whatever the viewer looks through.
    h.app.viewport.input.work = Work::Boards;
    assert!(h.app.viewport.posed(&shot(&h)).display.is_some());
    h.app.viewport.input.work = Work::Whole;
    h.app.run_menu_command("display.main", &ctx);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.viewing_said, None);
    // Another shot is looked at through its main one.
    h.app.run_menu_command(&format!("display.{}", matte.0), &ctx);
    h.app.run("shot.new", json!({}));
    let other = h.app.session.project().shots.iter().map(|shot| shot.id).find(|id| *id != shot(&h).id).unwrap();
    h.app.set_shot(other);
    h.frame(vec![]);
    assert_eq!((h.app.viewport.viewing, h.app.viewport.viewing_said.clone()), (None, None));
}
