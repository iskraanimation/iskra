//! The Brushes panel, presets and brush files.

use super::*;

#[test]
fn on_vector_art_the_brushes_panel_lists_vector_brushes_and_the_one_taken_draws() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(dir.path().join("preferences.json"));
    h.frame(vec![]);
    h.select_layer();
    run(&mut h, "art.vector");
    run(&mut h, "panel.brushes");
    h.frame(vec![]);
    h.frame(vec![]);
    // The vector presets are listed; the raster ones are folded away, greyed.
    let drawn: Vec<String> = h.app.brushes_panel.drawn.iter().map(|(name, _)| name.clone()).collect();
    let vector: Vec<String> = h.app.brushes.listed_of(iskra_drawing::BrushKind::Vector).map(|preset| preset.name.clone()).collect();
    assert_eq!(drawn, vector);
    assert!(h.app.brushes_panel.headers.iter().any(|(group, _)| group == iskra_drawing::VECTOR_GROUP));
    // A click takes one as the vector brush in hand; the raster one stays.
    let at = h.app.brushes_panel.drawn.iter().find(|(name, _)| name == "Brush Pen").map(|(_, rect)| rect.center()).unwrap();
    click(&mut h, at);
    assert_eq!((h.app.brushes.in_hand.vector.name.as_str(), h.app.brushes.in_hand.raster.name.as_str()), ("Brush Pen", "Pen"));
    h.app.take_brush(iskra_drawing::VECTOR_GROUP, "Calligraphy");
    // The bar's size is the vector brush's here, and the stroke is drawn with its nib.
    assert_eq!(h.app.brushes.in_hand.size_and_smoothing(iskra_drawing::BrushKind::Vector).0.to_bits(), 18.0f32.to_bits());
    h.drag();
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Vector Stroke"), &None));
    let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
    let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
    let iskra_model::ShapeKind::Stroke(stroke) = &art.shapes()[0].kind else { panic!("a stroke") };
    assert_eq!((stroke.nib.angle, stroke.nib.roundness), (45.0, f64::from(0.2f32)));
    // Saved as a preset, it is a vector one of the user's.
    run(&mut h, "brush.saveAsPreset");
    h.frame(vec![Event::Text("Broad Nib".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let own = &h.app.brushes.presets;
    assert!(own.len() == 1 && own[0].name == "Broad Nib" && matches!(own[0].brush, iskra_drawing::Brush::Vector(_)), "{own:?}");
    assert_eq!(h.app.brushes.in_hand.vector.name, "Broad Nib");
}

#[test]
fn the_vector_brushs_pressure_curve_is_shaped_in_its_settings() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    run(&mut h, "panel.brushes");
    h.app.prefs.brush_settings = true;
    h.frame(vec![]);
    h.frame(vec![]);
    // A drag up from the middle of the square makes a point there: half the pressure gives
    // more than half the width.
    // The settings are scrolled down to its middle.
    for _ in 0..40 {
        h.frame(vec![]);
        let (area, seen) = (h.app.brushes_panel.pressure.area.expect("the curve is shown"), h.app.brushes_panel.pressure.seen.unwrap());
        if seen.shrink(10.0).contains(area.center()) {
            break;
        }
        h.frame(vec![
            Event::PointerMoved(seen.center()),
            Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -20.0), phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE },
        ]);
        h.frame(vec![]);
    }
    // Scrolling eases to a stop over some frames: the square is taken where it comes to rest.
    let mut area = h.app.brushes_panel.pressure.area.unwrap();
    for _ in 0..60 {
        h.frame(vec![]);
        let now = h.app.brushes_panel.pressure.area.unwrap();
        if now == area {
            break;
        }
        area = now;
    }
    h.drag_between(area.center(), area.center() - egui::vec2(0.0, area.height() * 0.1));
    let brush = h.app.brushes.in_hand.vector.brush.clone();
    assert_eq!(brush.pressure_curve.len(), 3, "{:?}", brush.pressure_curve);
    let straight = iskra_drawing::VectorBrush { pressure_curve: Vec::new(), ..brush.clone() };
    assert!(brush.width(0.5) > straight.width(0.5) + 0.5, "{} {}", brush.width(0.5), straight.width(0.5));
    // A stroke takes it, and *Straight* puts the line back.
    h.drag();
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Vector Stroke"), &None));
    h.frame(vec![]);
    // A right click on its point takes it away: the straight line again.
    let point = h.app.brushes_panel.pressure.area.unwrap();
    let (x, y) = (point.left() + 0.5 * point.width(), point.bottom() - brush.pressure_curve[1][1] as f32 * point.height());
    h.frame(vec![Event::PointerMoved(egui::pos2(x, y))]);
    h.frame(vec![Event::PointerButton { pos: egui::pos2(x, y), button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::PointerButton { pos: egui::pos2(x, y), button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert!(h.app.brushes.in_hand.vector.brush.pressure_curve.is_empty(), "{:?}", h.app.brushes.in_hand.vector.brush.pressure_curve);
}

#[test]
fn the_point_editor_lays_a_brush_from_its_list_on_the_lines_shown() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    h.drag();
    let stroke = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        let iskra_model::ShapeKind::Stroke(stroke) = &art.shapes()[0].kind else { panic!("a stroke") };
        stroke.clone()
    };
    run(&mut h, "tool.points");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert!(h.app.lay_menu.is_none(), "no list until a line is shown");
    click(&mut h, Pos2::new(500.0, 350.0));
    // The list in Tool Properties, which the app shows the tool's settings in; the bar,
    // shown in the tests, has it as a menu.
    h.app.options_bar = false;
    run(&mut h, "panel.toolProperties");
    h.frame(vec![]);
    h.frame(vec![]);
    let calligraphy = h.app.lay_buttons.iter().find(|(name, _)| name == "Calligraphy").map(|(_, rect)| rect.center()).expect("the vector brushes listed");
    let before = stroke(&h);
    click(&mut h, calligraphy);
    let after = stroke(&h);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Lay Brush"), &None));
    assert!(after.path == before.path && after.nib != before.nib, "the line stays, the nib is the brush's");
}

#[test]
fn a_vector_brush_with_a_second_tip_draws_a_stroke_it_cuts() {
    use iskra_model::ShapeKind;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    let covered = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        let bounds = art.raster().bounds();
        let total: u64 =
            (bounds.y0..bounds.y1).flat_map(|y| (bounds.x0..bounds.x1).map(move |x| (x, y))).map(|(x, y)| u64::from(art.raster().pixel(x, y).coverage)).sum();
        let grain = art.shapes().last().and_then(|shape| if let ShapeKind::Stroke(stroke) = &shape.kind { stroke.grain.clone() } else { None });
        (total, grain)
    };
    h.drag();
    let (plain, none) = covered(&h);
    assert!(none.is_none());
    h.app.session.undo();
    let brush = &mut h.app.brushes.in_hand.vector.brush;
    (brush.dual_brush.enabled, brush.dual_brush.size, brush.dual_brush.spacing) = (true, 2.0, 4.0);
    h.drag();
    let (cut, grain) = covered(&h);
    assert!(grain.is_some_and(|grain| grain.dual_brush.enabled) && cut < plain / 2, "{cut} of {plain}");
}

#[test]
fn a_stamped_vector_brush_draws_a_line_of_its_tips_stamps() {
    use iskra_model::ShapeKind;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    h.app.take_brush(iskra_drawing::STAMP_GROUP, "Ink Blots");
    assert!(h.app.brushes.in_hand.vector.brush.stamp.stamps());
    h.drag();
    let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
    let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
    let ShapeKind::Stroke(stroke) = &art.shapes()[0].kind else { panic!("a line") };
    assert!(stroke.stamp.as_ref().is_some_and(|stamp| stamp.build_up && stamp.jitter == 180.0));
    let bounds = art.raster().bounds();
    let partly = (bounds.y0..bounds.y1)
        .flat_map(|y| (bounds.x0..bounds.x1).map(move |x| (x, y)))
        .filter(|(x, y)| (2000..63000).contains(&art.raster().pixel(*x, *y).coverage))
        .count();
    assert!(partly > 100, "its stamps' grain: {partly} pixels partly covered");
}

#[test]
fn a_group_of_the_brushes_panel_folds_by_a_click_on_its_name() {
    let mut h = Harness::new();
    run(&mut h, "panel.brushes");
    h.frame(vec![]);
    let all = h.app.brushes_panel.drawn.len();
    let (group, name) = h.app.brushes_panel.headers.first().cloned().expect("a group");
    click(&mut h, name.center());
    // Once it has folded away.
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let folded = h.app.brushes_panel.drawn.len();
    assert!(folded < all, "{group} folds: {folded} of {all} drawn");
    click(&mut h, name.center());
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.brushes_panel.drawn.len(), all, "and unfolds");
}

#[test]
fn the_brushes_panel_lists_presets_and_a_click_takes_one_as_the_brush_in_hand() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::swatches();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    h.frame(vec![]);
    h.frame(vec![]);
    h.select_layer();
    assert_eq!((h.app.brushes.in_hand.raster.name.as_str(), h.app.brushes.in_hand.raster.brush.size), ("Pen", 8.0));
    run(&mut h, "panel.brushes");
    h.frame(vec![]);
    let at = |h: &Harness, name: &str| h.app.brushes_panel.drawn.iter().find(|(preset, _)| preset == name).map(|(_, rect)| rect.center());
    let raster = |brushes: &iskra_drawing::Brushes| brushes.listed_of(iskra_drawing::BrushKind::Raster).count();
    assert_eq!(h.app.brushes_panel.drawn.len(), raster(&h.app.brushes), "every raster preset of the engine is listed, the vector ones folded away");

    // A preset brings its size; the smoothing is the tool's and stays.
    h.app.brushes.in_hand.raster.brush.smoothing.amount = 0.5;
    h.app.tools.tool = Tool::Select;
    let soft = at(&h, "Soft Round").expect("listed");
    click(&mut h, soft);
    let held = h.app.brushes.in_hand.raster.clone();
    assert_eq!((held.name.as_str(), held.brush.size, held.brush.hardness, held.brush.smoothing.amount), ("Soft Round", 45.0, 0.0, 0.5));
    assert_eq!(h.app.tools.tool, Tool::Brush, "a brush is taken to draw with");

    // The stroke is drawn by the brush in hand: as wide as the preset is.
    h.app.brushes.in_hand.raster.brush.smoothing.amount = 0.0;
    h.drag();
    let (_, height) = h.painted().expect("painted");
    assert!((height as f32 - across(90.0, 0.0)).abs() < 8.0, "{height} pixels high for a soft brush of 45, at two pixels a unit");

    // Strokes alone, without names, are the same presets.
    h.app.prefs.brush_strokes_only = true;
    h.frame(vec![]);
    assert_eq!(h.app.brushes_panel.drawn.len(), raster(&h.app.brushes));
    h.app.prefs.brush_strokes_only = false;

    // The brush in hand is kept for the next start, beside the preferences.
    let read = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!(read.brushes.in_hand.raster.name, "Soft Round");
    assert!(dir.path().join("brushes.json").exists());
}

#[test]
fn the_brush_in_hand_is_tried_on_a_stroke_and_saved_as_a_preset() {
    let mut h = Harness::new();
    run(&mut h, "panel.brushes");
    h.frame(vec![]);
    assert_eq!(h.app.brushes_panel.trials, 0, "folded away, the settings draw nothing");
    // Unfolded, the brush in hand has a stroke that tries it, drawn again when it changes.
    h.app.prefs.brush_settings = true;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.brushes_panel.trials, 1);
    h.app.brushes.in_hand.raster.brush.scattering.enabled = true;
    h.app.brushes.in_hand.raster.brush.scattering.scatter.jitter = 2.0;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.brushes_panel.trials, 2);

    // Saved under a name, it is a preset of the user's, listed after the engine's and in hand.
    let engines = h.app.brushes.listed_of(iskra_drawing::BrushKind::Raster).count();
    run(&mut h, "brush.saveAsPreset");
    h.frame(vec![Event::Text("Spatter Pen".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let own: Vec<(&str, &str)> = h.app.brushes.presets.iter().map(|preset| (preset.listed_group(), preset.name.as_str())).collect();
    assert_eq!(own, [(iskra_drawing::OWN_GROUP, "Spatter Pen")]);
    assert_eq!(h.app.brushes.in_hand.raster.name, "Spatter Pen");
    assert_eq!(h.app.brushes_panel.drawn.len(), engines + 1);
    assert_eq!(h.app.brushes_panel.drawn.last().map(|(name, _)| name.as_str()), Some("Spatter Pen"));

    // Escape gives the name up; a deleted brush of the engine's comes back by its command.
    run(&mut h, "brush.saveAsPreset");
    h.frame(vec![Event::Text("Other".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.app.brushes.presets.len(), 1);
    assert!(!(commands::command("brush.restore").unwrap().enabled)(&h.app));
    assert!(h.app.brushes.delete("General", "Soft Round"));
    h.frame(vec![]);
    assert_eq!(h.app.brushes_panel.drawn.len(), engines);
    run(&mut h, "brush.restore");
    assert_eq!(h.app.brushes_panel.drawn.len(), engines + 1);
}

#[test]
fn a_brush_is_taken_by_a_command_from_its_slot_or_by_its_name_in_the_palette() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let listed: Vec<String> = h.app.brushes.listed().map(|preset| preset.name.clone()).collect();
    let in_hand = |h: &Harness| h.app.brushes.in_hand.raster.name.clone();
    // Next and Previous go through the list, round at its ends; a brush is taken to draw with.
    h.app.tools.tool = Tool::Select;
    run(&mut h, "brush.next");
    assert_eq!((in_hand(&h), h.app.tools.tool), (listed[0].clone(), Tool::Brush));
    run(&mut h, "brush.next");
    run(&mut h, "brush.next");
    run(&mut h, "brush.previous");
    assert_eq!(in_hand(&h), listed[1]);
    // A slot's command can run once a brush has the slot, and takes that brush.
    let slot = commands::command("brush.slot2").unwrap();
    assert!(!(slot.enabled)(&h.app));
    let last = h.app.brushes.listed_of(iskra_drawing::BrushKind::Raster).last().cloned().unwrap();
    h.app.brushes.set_slot(last.listed_group(), &last.name, Some(1));
    assert!((slot.enabled)(&h.app) && !(commands::command("brush.slot1").unwrap().enabled)(&h.app));
    run(&mut h, "brush.slot2");
    assert_eq!(in_hand(&h), last.name);
    // The palette finds brushes by their names, after the commands, once something is typed.
    assert!(commands::Palette::brushes("", &h.app.brushes).is_empty());
    let found = commands::Palette::brushes("soft round", &h.app.brushes);
    assert!(found.contains(&("General".to_string(), "Soft Round".to_string())), "{found:?}");
    assert!(commands::Palette::brushes("brush general", &h.app.brushes).len() > 1 && commands::Palette::brushes("no such thing", &h.app.brushes).is_empty());
    h.app.take_brush("General", "Soft Round");
    assert_eq!((in_hand(&h), &h.app.error), ("Soft Round".to_string(), &None));
    // The Storyboard page has the Brushes panel in its sidebar from the start.
    assert!(dock::DockNode::for_page(Page::Storyboard).contains(Panel::Brushes));
}

#[test]
fn a_brush_file_is_dropped_on_the_window_and_a_large_one_is_read_apart_and_can_be_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.brushes.save_in_hand("Inker", "", iskra_drawing::BrushKind::Raster);
    let file = dir.path().join("Kit.iskrabrushes");
    let own = h.app.brushes.presets.clone();
    h.app.export_brushes(&file, &own, false);
    h.app.brushes.presets.clear();
    // Let go on the window, a brush file's brushes come in; another kind of file is said
    // to be brought in from its menu.
    h.app.files_dropped(std::slice::from_ref(&file));
    h.frame(vec![]);
    assert_eq!((h.app.brushes.presets.len(), &h.app.error), (1, &None));
    h.app.files_dropped(&[dir.path().join("picture.png")]);
    assert!(h.app.error.as_ref().is_some_and(|said| said.contains("only brush files")) && h.app.brushes.presets.len() == 1);
    h.app.error = None;
    // Read apart from the window, the file's brushes come in once it is read: the
    // window is drawn meanwhile, and says so.
    h.app.brushes.presets.clear();
    h.app.import_brushes_apart(&file);
    assert!(h.app.brush_reading.is_some());
    for _ in 0..200 {
        h.frame(vec![]);
        if h.app.brush_reading.is_none() {
            break;
        }
        recorder::wait(5);
    }
    assert_eq!((h.app.brush_reading.is_none(), h.app.brushes.presets.len(), &h.app.error), (true, 1, &None));
    // Stopped, it brings nothing in and is no error; and one file is read at a time.
    h.app.brushes.presets.clear();
    h.app.import_brushes_apart(&file);
    h.app.import_brushes_apart(&file);
    assert!(h.app.error.take().is_some_and(|said| said.contains("another file")));
    h.app.brush_reading.as_ref().unwrap().stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..200 {
        h.frame(vec![]);
        if h.app.brush_reading.is_none() {
            break;
        }
        recorder::wait(5);
    }
    assert_eq!((h.app.brush_reading.is_none(), h.app.brushes.presets.len(), &h.app.error), (true, 0, &None));
    // A file that is not there says so.
    h.app.import_brushes_apart(&dir.path().join("none.abr"));
    for _ in 0..200 {
        h.frame(vec![]);
        if h.app.brush_reading.is_none() {
            break;
        }
        recorder::wait(5);
    }
    assert!(h.app.error.as_ref().is_some_and(|said| said.contains("could not be read")), "{:?}", h.app.error);
}

#[test]
fn the_users_brushes_are_dragged_to_another_place_and_onto_a_groups_name() {
    let mut h = Harness::new();
    for (name, group) in [("One", "Inks"), ("Two", "Inks"), ("Three", "Paints")] {
        h.app.brushes.save_in_hand(name, group, iskra_drawing::BrushKind::Raster);
    }
    run(&mut h, "panel.brushes");
    h.frame(vec![]);
    // With the engine's brushes out of the list, the user's are all in view.
    h.app.brushes.hidden = iskra_drawing::builtin_brushes().iter().map(|preset| preset.name.clone()).collect();
    h.frame(vec![]);
    h.frame(vec![]);
    let at = |h: &Harness, name: &str| h.app.brushes_panel.drawn.iter().find(|(preset, _)| preset == name).map(|(_, rect)| rect.center()).unwrap();
    let header = |h: &Harness, group: &str| h.app.brushes_panel.headers.iter().find(|(name, _)| name == group).map(|(_, rect)| *rect).unwrap();
    let own = |h: &Harness| h.app.brushes.presets.iter().map(|preset| format!("{}/{}", preset.listed_group(), preset.name)).collect::<Vec<_>>();
    assert_eq!(own(&h), ["Inks/One", "Inks/Two", "Paints/Three"]);
    // One let go on another goes before it.
    h.drag_between(at(&h, "Two"), at(&h, "One"));
    assert_eq!(own(&h), ["Inks/Two", "Inks/One", "Paints/Three"]);
    // Let go on a group's name, it goes to the end of that group.
    let name = header(&h, "Paints");
    h.drag_between(at(&h, "Two"), name.center());
    assert_eq!(own(&h), ["Inks/One", "Paints/Three", "Paints/Two"]);
    // Let go on one of another group, it goes into that group, before it.
    h.drag_between(at(&h, "Three"), at(&h, "One"));
    assert_eq!(own(&h), ["Inks/Three", "Inks/One", "Paints/Two"]);
    // A group is dragged by its name before another.
    let (paints, inks) = (header(&h, "Paints"), header(&h, "Inks"));
    h.drag_between(paints.center(), inks.center());
    assert_eq!(own(&h), ["Paints/Two", "Inks/Three", "Inks/One"]);
    // A click still takes a brush.
    let one = at(&h, "One");
    click(&mut h, one);
    assert_eq!(h.app.brushes.in_hand.raster.name, "One");
}

#[test]
fn brushes_go_out_to_files_and_come_in_as_presets_in_a_group_of_the_files_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    assert!(!(commands::command("brush.export").unwrap().enabled)(&h.app), "there is nothing of the user's to export yet");
    // Two presets of the user's: a pen that pressure sizes, and one with a sampled tip.
    h.app.brushes.save_in_hand("Inker", "", iskra_drawing::BrushKind::Raster);
    let sampled =
        iskra_drawing::builtin_brushes().iter().find(|p| matches!(&p.brush, iskra_drawing::Brush::Raster(b) if b.tip != iskra_drawing::TipShape::Round));
    h.app.brushes.take(sampled.expect("the engine has sampled tips"));
    h.app.brushes.save_in_hand("Chalky", "", iskra_drawing::BrushKind::Raster);
    let own = h.app.brushes.presets.clone();

    // The app's own file carries them whole; they come in under the file's name.
    let file = dir.path().join("Kit.iskrabrushes");
    h.app.export_brushes(&file, &own, false);
    assert_eq!((&h.app.error, &h.app.brush_report), (&None, &None));
    h.app.brushes.presets.clear();
    h.app.import_brushes(&file);
    h.frame(vec![]);
    assert_eq!(h.app.brushes.presets, own, "they said their group, so they are back in it");
    assert!(h.app.brush_report.is_none() && h.app.brushes_panel.drawn.iter().any(|(name, _)| name == "Chalky"));

    // Photoshop's old kind holds the tips; the window says what was left behind, and Escape closes it.
    let abr = dir.path().join("Old.abr");
    h.app.export_brushes(&abr, &own, true);
    assert!(h.app.brush_report.as_ref().is_some_and(|(_, notes)| notes.iter().any(|note| note.contains("Inker"))), "{:?}", h.app.brush_report);
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.brush_report.is_none());
    h.app.import_brushes(&abr);
    h.frame(vec![]);
    let groups: Vec<&str> = h.app.brushes.presets.iter().map(|preset| preset.listed_group()).collect();
    assert_eq!(groups, [iskra_drawing::OWN_GROUP, iskra_drawing::OWN_GROUP, "Old", "Old"]);
    assert_eq!(h.app.brushes.presets[3].name, "Chalky", "a sampled tip keeps its name");

    // Photoshop's new kind holds a brush with all that shapes its stroke: both come
    // back with their names and as they were.
    let new = dir.path().join("New.abr");
    h.app.export_brushes(&new, &own, false);
    // All it says is that a made pattern went as a picture of it.
    let said = h.app.brush_report.take().map(|(_, notes)| notes).unwrap_or_default();
    assert!(h.app.error.is_none() && said.len() == 1 && said[0].contains("made pattern"), "{said:?}");
    h.app.import_brushes(&new);
    h.frame(vec![]);
    let came: Vec<&iskra_drawing::BrushPreset> = h.app.brushes.presets.iter().filter(|preset| preset.listed_group() == "New").collect();
    assert_eq!(came.iter().map(|preset| preset.name.as_str()).collect::<Vec<_>>(), ["Inker", "Chalky"]);
    let (iskra_drawing::Brush::Raster(was), iskra_drawing::Brush::Raster(is)) = (&own[0].brush, &came[0].brush) else { panic!("raster brushes") };
    assert_eq!((is.pressure_size, is.size, is.shape_dynamics.enabled), (was.pressure_size, was.size, was.shape_dynamics.enabled));
    assert!(h.app.brush_report.is_none(), "{:?}", h.app.brush_report);

    // A file that is no brush file says so in the status bar, and adds nothing.
    std::fs::write(dir.path().join("Bad.abr"), b"nothing of the kind").unwrap();
    h.app.import_brushes(&dir.path().join("Bad.abr"));
    assert!(h.app.error.is_some() && h.app.brushes.presets.len() == 6);
}
