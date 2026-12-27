//! The library and templates, imports of rigs, skins and animations, sending shots out, substitution.

use super::*;

#[test]
fn import_rig_asks_for_the_converter_and_the_scene_and_says_what_came_in() {
    let dir = tempfile::tempdir().unwrap();
    let scene = dir.path().join("hero.xstage");
    std::fs::write(
        &scene,
        r#"<project><elements><element id="2" elementName="ARM" elementFolder="ARM"><drawings><dwg name="1"/></drawings></element></elements>
               <options><resolution size="1920,1080"/></options>
               <scenes><scene startFrame="1"><columns><column type="0" name="C"><elementSeq exposures="1" val="1" id="2"/></column></columns>
               <rootgroup name="Top"><nodeslist>
                <module type="PEG" name="ARM-P"/><module type="READ" name="ARM"><attrs><drawing><element col="C"/></drawing></attrs></module>
                <module type="MasterController" name="mc"/><module type="DISPLAY" name="Display"/>
               </nodeslist><linkedlist><link out="ARM-P" in="ARM"/><link out="ARM" in="Display"/></linkedlist></rootgroup></scene></scenes></project>"#,
    )
    .unwrap();
    let mut h = Harness::new();
    h.app.prefs.rig_converter = Some("/tools/convert".into());
    run(&mut h, "rig.import");
    h.frame(vec![]);
    assert_eq!(h.app.importing_rig, Some(("/tools/convert".to_string(), String::new())), "the converter it was given last");
    assert_eq!(h.app.error, None, "the window draws");
    h.app.import_rig(&scene, None);
    let shot = h.app.shot().unwrap().clone();
    let arm = shot.layers.iter().find(|layer| layer.name == "ARM").expect("the drawing node is a layer");
    assert_eq!(arm.parent, shot.pegs.iter().find(|peg| peg.name == "ARM-P").map(|peg| peg.id));
    assert_eq!(h.app.error.as_deref(), Some("Rig brought in: 1 peg, 1 layer, 0 composites; 1 thing not brought, listed in the Log panel"));
    assert!(h.app.log.text().contains("rig import: mc: not brought"), "{}", h.app.log.text());
}

/// A converter standing in for the user's: a script that writes a picture, 4 by 2 with one
/// red pixel, wherever it is told to, and says a small box.
#[cfg(unix)]
#[test]
fn import_rig_makes_pictures_of_the_drawings_with_the_converter_first() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let picture = dir.path().join("red.png");
    let mut pixels = vec![[0u8; 4]; 8];
    pixels[2] = [255, 0, 0, 255];
    std::fs::write(&picture, iskra_io::encode_png(4, 2, &pixels).unwrap()).unwrap();
    let script = dir.path().join("convert");
    let body = format!(
        "#!/bin/sh\nout=\"\"; prev=\"\"\nfor arg in \"$@\"; do [ \"$prev\" = \"-outfile\" ] && out=\"$arg\"; prev=\"$arg\"; done\n[ -n \"$out\" ] && cp \"{}\" \"$out\"\necho \"-10 -10 10 10\"\n",
        picture.display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir_all(dir.path().join("elements/ARM")).unwrap();
    std::fs::write(dir.path().join("elements/ARM/ARM-1.tvg"), "drawing").unwrap();
    let scene = dir.path().join("hero.xstage");
    std::fs::write(
            &scene,
            r#"<project><elements><element id="2" elementName="ARM" elementFolder="ARM"><drawings><dwg name="1"/></drawings></element></elements>
               <options><resolution size="1920,1080"/></options>
               <scenes><scene startFrame="1"><columns><column type="0" name="C"><elementSeq exposures="1" val="1" id="2"/></column></columns>
               <rootgroup name="Top"><nodeslist><module type="READ" name="ARM"><attrs><drawing><element col="C"/></drawing></attrs></module></nodeslist></rootgroup>
               </scene></scenes></project>"#,
        )
        .unwrap();
    let mut h = Harness::new();
    h.app.convert_rig(&scene, script);
    let folder = h.app.rig_job.as_ref().expect("converting").out.clone();
    for _ in 0..200 {
        h.frame(vec![]);
        if h.app.rig_job.is_none() {
            break;
        }
        recorder::wait(10);
    }
    assert!(h.app.rig_job.is_none(), "the pictures were made, and the rig brought in");
    let shot = h.app.shot().unwrap().clone();
    let arm = shot.layers.iter().find(|layer| layer.name == "ARM").expect("the layer");
    let drawing = &arm.drawings[0].drawing;
    let ArtContent::Rgba(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("plain colour") };
    let mut found = [[0u8; 4]];
    line.read_rgba8_into(iskra_model::Rect::new(0, -1, 1, 0), &mut found);
    assert_eq!(found[0][3], 255, "the red pixel, with the picture's middle at the origin");
    let log = h.app.log.text();
    assert!(log.contains("converter -debug -printbox") && log.contains("3 pictures made of 1 drawings"), "{log}");
    assert!(!folder.exists(), "the folder of pictures is taken away");
}

#[test]
fn the_import_rig_window_keeps_its_width() {
    let mut h = Harness::new();
    h.app.importing_rig = Some(("C:/a/rather/long/path/to/the/converter.exe".to_string(), String::new()));
    let width = |h: &Harness| h.app.rig_window_size.map(|size| size.x);
    h.frame(vec![]);
    h.frame(vec![]);
    let first = width(&h).expect("the window is shown");
    for _ in 0..20 {
        h.frame(vec![]);
    }
    assert_eq!(width(&h), Some(first), "as wide after twenty frames as after two");
    assert!(first < 700.0, "{first}");
    assert!(h.app.rig_window_fits, "its names, fields and buttons are all inside it");
    let height = h.app.rig_window_size.unwrap().y;
    assert!(height < 200.0, "as high as what is in it: {height}");
    let [cancel, field] = h.app.rig_window_gaps;
    assert!(cancel < 1.0, "Cancel at the right edge: {cancel} from it");
    assert!(field > first - 240.0, "the field fills the row between its name and Browse: {field} of {first}");
}

#[test]
fn a_character_is_imported_into_the_open_shot_with_its_peg_selected() {
    use photocraft_psd::{GroupSpec, LayerSpec, PixelData, PsdBuilder};
    let dir = tempfile::tempdir().unwrap();
    let part = |name: &str, left: i32| LayerSpec::new(name, left, 40, 20, 20, PixelData::Rgba8([200, 60, 60, 255].repeat(400)));
    let mut builder = PsdBuilder::new(200, 100);
    builder.push_layer(part("body", 90));
    builder.begin_group(GroupSpec::new("[slot] mouth"));
    builder.push_layer(part("A", 60));
    builder.push_layer(part("O", 60));
    builder.end_group().unwrap();
    let path = dir.path().join("hero.psd");
    std::fs::write(&path, builder.to_bytes().unwrap()).unwrap();

    let mut h = Harness::new();
    bare_camera(&mut h);
    assert!(commands::command("character.import").is_some_and(|command| (command.enabled)(&h.app)));
    h.app.import_character(&path);
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].clone();
    let top = shot.pegs.iter().find(|peg| peg.name == "hero").expect("a peg named after the file");
    assert_eq!((h.app.peg, h.app.layer, &h.app.error), (Some(top.id), None, &None));
    // The file is listed with the project's media, once however often it is brought in.
    let listed = |h: &Harness| h.app.session.project().media.iter().map(|media| (media.name.clone(), media.kind.clone())).collect::<Vec<_>>();
    assert_eq!(listed(&h), [("hero".to_string(), iskra_model::MediaKind::Image { width: 200, height: 100 })]);
    h.app.import_character(&path);
    assert_eq!(listed(&h).len(), 1);
    h.app.session.undo();
    // Its rows are on the timeline under its peg, and the slot's drawings are in the picker.
    let rows: Vec<Node> = h.app.timeline.names.iter().map(|(node, _)| *node).collect();
    let mouth = shot.layers.iter().find(|layer| layer.name == "mouth").unwrap();
    assert!(rows.first() == Some(&Node::Peg(top.id)) && rows.contains(&Node::Layer(mouth.id)), "{rows:?}");
    // Every layer has a peg of its own, under the one over all.
    let over = shot.peg(mouth.parent.expect("the mouth is on a peg")).unwrap();
    assert_eq!((over.name.as_str(), over.parent, shot.pegs.len()), ("mouth-P", Some(top.id), 3));
    assert_eq!(mouth.drawings.iter().map(|drawing| drawing.name.as_str()).collect::<Vec<_>>(), ["A", "O"]);
    assert!(h.app.viewport.tiles_shown() > 0, "it is seen in the viewport");
}

#[test]
fn with_a_skin_shown_the_window_draws_on_its_variant() {
    let mut h = Harness::new();
    h.drag();
    let shot = h.app.shot.unwrap();
    let layer = h.app.layer.unwrap();
    let bounds = |h: &Harness, variant: bool| {
        let project = h.app.session.project().clone();
        let layer = project.layer(layer).unwrap();
        let drawing = if variant { &layer.variants[0].drawing } else { &layer.drawings[0] };
        drawing.drawing.bounds()
    };
    let day = bounds(&h, false);
    // A skin made in the Palette panel's way, the shot shown in it: the next stroke is the
    // variant's, made as a copy of the day drawing, and the day drawing is left as it was.
    h.app.run("skin.add", json!({ "name": "Night", "shot": shot.0 }));
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    assert_eq!(h.app.error, None);
    let project = h.app.session.project().clone();
    assert_eq!(project.layer(layer).unwrap().variants.len(), 1);
    assert_eq!(bounds(&h, false), day);
    let night = bounds(&h, true);
    assert!(night.y0 < day.y0 && night.y1 >= day.y1, "both strokes: {night:?} over {day:?}");
    // With the day drawings shown, strokes are the day drawing's again.
    h.app.run("shot.setSkin", json!({ "shot": shot.0 }));
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 450.0), Pos2::new(700.0, 450.0));
    assert!(bounds(&h, false).y1 > day.y1 && bounds(&h, true) == night);
}

#[test]
fn skins_are_imported_onto_the_character_of_the_peg_in_hand_from_a_window() {
    use photocraft_psd::{LayerSpec, PixelData, PsdBuilder};
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, color: [u8; 4]| {
        let mut builder = PsdBuilder::new(200, 100);
        builder.push_layer(LayerSpec::new("body", 90, 40, 20, 20, PixelData::Rgba8(color.repeat(400))));
        let path = dir.path().join(name);
        std::fs::write(&path, builder.to_bytes().unwrap()).unwrap();
        path
    };
    let mut h = Harness::new();
    h.app.import_character(&file("hero.psd", [255, 0, 0, 255]));
    let peg = h.app.peg.expect("the character's peg is in hand");
    h.app.open_skins_import(&file("night.psd", [0, 0, 90, 255]));
    assert!(h.app.importing_skins.as_ref().is_some_and(|import| import.untagged && import.tagged.is_empty()));
    h.frame(vec![]);
    // Not until the untagged parts' skin is named.
    let button = h.app.skins_import_button.unwrap();
    click(&mut h, button.center());
    assert!(h.app.importing_skins.is_some() && h.app.session.project().skins().is_empty());
    h.app.importing_skins.as_mut().unwrap().name = "Night".to_string();
    h.frame(vec![]);
    let button = h.app.skins_import_button.unwrap();
    click(&mut h, button.center());
    let project = h.app.session.project().clone();
    let body = project.shots[0].layers.iter().find(|layer| layer.name == "body").unwrap();
    assert!(h.app.importing_skins.is_none() && body.variant(project.skin_named("Night").unwrap().id, body.drawings[0].id).is_some());
    assert_eq!(h.app.peg, Some(peg));
}

#[test]
fn a_character_file_all_in_skins_asks_which_is_the_day_one() {
    use photocraft_psd::{LayerSpec, PixelData, PsdBuilder};
    let dir = tempfile::tempdir().unwrap();
    let part = |name: &str| LayerSpec::new(name, 90, 40, 20, 20, PixelData::Rgba8([200, 0, 0, 255].repeat(400)));
    let mut builder = PsdBuilder::new(200, 100);
    builder.push_layer(part("[skin Day] body"));
    builder.push_layer(part("[skin Night] body"));
    let path = dir.path().join("skins.psd");
    std::fs::write(&path, builder.to_bytes().unwrap()).unwrap();
    let mut h = Harness::new();
    let before = h.app.session.project().shots[0].layers.len();
    h.app.import_character(&path);
    assert_eq!(h.app.day_skin, Some((path.clone(), vec!["Day".to_string(), "Night".to_string()])), "it is asked, and nothing is brought in yet");
    assert_eq!(h.app.session.project().shots[0].layers.len(), before);
    h.frame(vec![]);
    // Night picked as the day one: Day's parts are its variants.
    h.app.day_skin = None;
    h.app.import_character_with(&path, Some("Night"));
    let project = h.app.session.project().clone();
    let body = project.shots[0].layers.iter().find(|layer| layer.name == "body").unwrap();
    assert!(body.variant(project.skin_named("Day").unwrap().id, body.drawings[0].id).is_some() && h.app.error.is_none());
}

#[test]
fn the_picker_shows_the_drawings_as_the_skin_has_them_under_the_day_ids() {
    let mut h = Harness::new();
    h.drag();
    let (shot, layer) = (h.app.shot.unwrap(), h.app.layer.unwrap());
    h.app.run("skin.add", json!({ "name": "Night", "shot": shot.0 }));
    h.frame(vec![]);
    // A stroke makes the first drawing's variant; a second drawing has none.
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 2 }));
    run(&mut h, "panel.substitution");
    h.frame(vec![]);
    let days: Vec<_> = h.app.session.project().layer(layer).unwrap().drawings.iter().map(|d| d.id).collect();
    let listed: Vec<_> = h.app.substitution.drawn.iter().map(|(id, _)| *id).collect();
    assert_eq!((listed, h.app.substitution.day_marked.clone()), (days.clone(), vec![days[1]]), "the day ids, the one with no variant marked");
    // With the day drawings shown, none is marked.
    h.app.run("shot.setSkin", json!({ "shot": shot.0 }));
    h.frame(vec![]);
    assert!(h.app.substitution.day_marked.is_empty());
}

#[test]
fn the_substitution_picker_shows_a_layers_drawings_and_swaps_the_one_on_the_frame() {
    let mut h = Harness::new();
    h.app.run("shot.setDuration", json!({ "frames": 8 }));
    let layer = h.app.layer.unwrap();
    // Three mouths; the first is held for the whole shot.
    h.drag();
    for frame in [1, 2] {
        h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    h.app.run("exposure.set", json!({ "layer": layer.0, "frame": 0, "length": 8, "drawing": h.app.session.project().shots[0].layers[0].drawings[0].id.0 }));
    assert_eq!(cells(&h, 8), "1 1 1 1 1 1 1 1");
    run(&mut h, "panel.substitution");
    h.frame(vec![]);
    let ids: Vec<_> = h.app.session.project().shots[0].layers[0].drawings.iter().map(|d| d.id).collect();
    let thumb =
        |h: &Harness, index: usize| h.app.substitution.drawn.iter().find(|(id, _)| *id == ids[index]).expect("every drawing has a thumbnail").1.center();
    assert_eq!(h.app.substitution.drawn.len(), 3);

    // A click swaps the drawing held here, from this frame to the end of the hold.
    h.app.tools.frame = 4;
    let second = thumb(&h, 1);
    click(&mut h, second);
    assert_eq!((cells(&h, 8).as_str(), h.app.tools.frame, &h.app.error), ("1 1 1 1 2 2 2 2", 4, &None));
    assert_eq!(h.app.session.history().undo_label(), Some("Set Exposure"));
    // Set to move on by two, each click is a mouth for two frames: one click a shape.
    h.app.prefs.substitution_advance = 2;
    h.app.tools.frame = 0;
    for index in [2, 1, 0] {
        let at = thumb(&h, index);
        click(&mut h, at);
    }
    assert_eq!((cells(&h, 8).as_str(), h.app.tools.frame), ("3 3 2 2 1 1 2 2", 6));
    // The keys go round the layer's drawings on the frame.
    h.app.prefs.substitution_advance = 0;
    run(&mut h, "substitution.next");
    assert_eq!(cells(&h, 8), "3 3 2 2 1 1 3 3");
    run(&mut h, "substitution.next");
    run(&mut h, "substitution.previous");
    assert_eq!(cells(&h, 8), "3 3 2 2 1 1 3 3");
    // The tile after the drawings puts a new empty one on the frame.
    h.app.tools.frame = 6;
    let new = h.app.substitution.new_tile.expect("a tile for a new drawing").center();
    click(&mut h, new);
    let layer = &h.app.session.project().shots[0].layers[0];
    assert_eq!((layer.drawings.len(), &h.app.error), (4, &None));
    assert!(layer.drawing_at(6).is_some_and(|drawing| drawing.id == layer.drawings[3].id && drawing.drawing.bounds().is_empty()));
    h.frame(vec![]);
    assert_eq!(h.app.substitution.drawn.len(), 4);
    // A thumbnail's menu renames the drawing, the name typed under it, and deletes it,
    // leaving the frames that showed it empty.
    let menu = |h: &mut Harness, index: usize, item: &str| {
        let at = thumb(h, index);
        let secondary = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![secondary(at, true)]);
        h.frame(vec![secondary(at, false)]);
        h.frame(vec![]);
        let button = h.app.substitution.menu.iter().find(|(name, _)| *name == item).unwrap_or_else(|| panic!("the menu has {item}")).1;
        click(h, button.center());
        h.frame(vec![]);
    };
    // While a name is typed, every thumbnail and the tile for a new one stay put.
    let tiles = |h: &Harness| (h.app.substitution.drawn.clone(), h.app.substitution.new_tile);
    let were = tiles(&h);
    menu(&mut h, 1, "Rename");
    h.frame(vec![]);
    assert!(h.app.substitution.is_renaming());
    assert_eq!(tiles(&h), were);
    h.frame(vec![Event::Text("mouth-O".to_string())]);
    h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    let names = |h: &Harness| h.app.session.project().shots[0].layers[0].drawings.iter().map(|d| d.name.clone()).collect::<Vec<_>>().join(" ");
    assert_eq!((names(&h).as_str(), h.app.session.history().undo_label(), &h.app.error), ("1 mouth-O 3 4", Some("Rename Drawing"), &None));
    // A double-click renames it too.
    let on = thumb(&h, 2);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    click(&mut h, on);
    click(&mut h, on);
    h.frame(vec![Event::Text("mouth-E".to_string())]);
    h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert_eq!((names(&h).as_str(), &h.app.error), ("1 mouth-O mouth-E 4", &None));
    menu(&mut h, 1, "Delete");
    // (The double-click's first click showed mouth-E on frame 6.)
    assert_eq!((names(&h).as_str(), cells(&h, 8).as_str(), &h.app.error), ("1 mouth-E 4", "mouth-E mouth-E - - 1 1 mouth-E mouth-E", &None));
    // With a peg selected there is no layer to show.
    run(&mut h, "peg.new");
    h.frame(vec![]);
    assert!(h.app.substitution.drawn.len() == 3 && !(commands::command("substitution.next").unwrap().enabled)(&h.app));
}

#[test]
fn the_substitution_pickers_drawings_are_dragged_into_another_order_kept_when_reorder_goes_off() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.drag();
    for frame in [1, 2] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    run(&mut h, "panel.substitution");
    h.frame(vec![]);
    let pool = |h: &Harness| h.app.session.project().layer(layer).unwrap().drawings.iter().map(|d| d.id).collect::<Vec<_>>();
    let (ids, cells_were) = (pool(&h), cells(&h, 3));
    let shown = |h: &Harness| h.app.substitution.drawn.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let at = |h: &Harness, index: usize| h.app.substitution.drawn[index].1.center();
    // On, a thumbnail dragged over the others takes the place of the last, and no new tile.
    h.app.substitution.reorder = true;
    h.frame(vec![]);
    assert!(h.app.substitution.new_tile.is_none());
    let (from, to) = (at(&h, 0), at(&h, 2));
    h.drag_between(from, to);
    assert_eq!((shown(&h), pool(&h)), (vec![ids[1], ids[2], ids[0]], ids.clone()), "shown so, the layer not yet changed");
    // A click picks no drawing while reordering.
    let undone = h.app.session.history().entries().len();
    let first = at(&h, 0);
    click(&mut h, first);
    assert_eq!(h.app.session.history().entries().len(), undone);
    // Off, the layer takes the order, as one step, and its frames show what they did.
    h.app.substitution.reorder = false;
    h.frame(vec![]);
    assert_eq!(
        (pool(&h), cells(&h, 3), h.app.session.history().undo_label(), &h.app.error),
        (vec![ids[1], ids[2], ids[0]], cells_were, Some("Reorder Drawings"), &None)
    );
    h.frame(vec![]);
    assert_eq!(shown(&h), vec![ids[1], ids[2], ids[0]]);
    // On and off again with nothing moved changes nothing.
    let steps = h.app.session.history().entries().len();
    h.app.substitution.reorder = true;
    h.frame(vec![]);
    h.app.substitution.reorder = false;
    h.frame(vec![]);
    assert_eq!(h.app.session.history().entries().len(), steps);
}

#[test]
fn drawings_selected_in_the_substitution_picker_are_grouped_and_a_group_shows_alone() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    // Room in the bar for the tabs.
    h.app.prefs.set_bar(h.app.page, Panel::Substitution, bar::BarLayout { hidden: ["advance".to_string()].into(), ..Default::default() });
    h.drag();
    for frame in [1, 2, 3] {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    run(&mut h, "panel.substitution");
    h.frame(vec![]);
    let ids: Vec<_> = h.app.session.project().layer(layer).unwrap().drawings.iter().map(|d| d.id).collect();
    let at = |h: &Harness, id| h.app.substitution.drawn.iter().find(|(drawn, _)| *drawn == id).expect("a thumbnail").1.center();
    let shown = |h: &Harness| h.app.substitution.drawn.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let groups = |h: &Harness| {
        let layer = h.app.session.project().layer(layer).unwrap();
        layer.groups.iter().map(|group| (group.name.clone(), group.drawings.clone())).collect::<Vec<_>>()
    };
    let tab = |h: &Harness, name: Option<&str>| {
        h.app.substitution.tabs.iter().find(|(tab, _)| tab.as_deref() == name).unwrap_or_else(|| panic!("a tab {name:?}")).1.center()
    };
    // A click picks the first, a Shift-click selects up to the third, a Ctrl-click leaves
    // out the second.
    let first = at(&h, ids[0]);
    click(&mut h, first);
    let with = |h: &mut Harness, pos: Pos2, modifiers: Modifiers| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![Event::ModifiersChanged(modifiers), button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    let third = at(&h, ids[2]);
    with(&mut h, third, Modifiers::SHIFT);
    let second = at(&h, ids[1]);
    with(&mut h, second, Modifiers::COMMAND);
    // The menu puts them in a new group, whose tab is ready for its name.
    let secondary = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(first)]);
    h.frame(vec![secondary(first, true)]);
    h.frame(vec![secondary(first, false)]);
    h.frame(vec![]);
    let group = h.app.substitution.menu.iter().find(|(name, _)| *name == "Group").expect("the menu has Group").1;
    click(&mut h, group.center());
    assert_eq!((groups(&h), h.app.session.history().undo_label()), (vec![("Group".to_string(), vec![ids[0], ids[2]])], Some("Group Drawings")));
    h.frame(vec![Event::Text("happy".to_string())]);
    h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert_eq!((groups(&h)[0].0.as_str(), &h.app.error), ("happy", &None));
    // Its tab shows its drawings alone, and the tile makes a new drawing in it.
    let happy = tab(&h, Some("happy"));
    click(&mut h, happy);
    assert_eq!(shown(&h), vec![ids[0], ids[2]]);
    let new = h.app.substitution.new_tile.expect("a tile for a new drawing").center();
    click(&mut h, new);
    h.frame(vec![]);
    assert_eq!(shown(&h).len(), 3);
    // A slow second click on the tab shown types it a new name.
    (0..30).for_each(|_| h.frame(vec![]));
    let happy = tab(&h, Some("happy"));
    click(&mut h, happy);
    h.frame(vec![Event::Text("sad".to_string())]);
    h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert_eq!((groups(&h)[0].0.as_str(), shown(&h).len()), ("sad", 3), "still shown, under its new name");
    // On All, a drag round the second selects it, and it is dragged onto the group's tab.
    let all = tab(&h, None);
    click(&mut h, all);
    let (second, third) = (h.app.substitution.drawn[1].1, h.app.substitution.drawn[2].1);
    h.drag_between(second.center(), second.center() + (third.center() - second.center()) * 0.3);
    let second = at(&h, ids[1]);
    let sad = tab(&h, Some("sad"));
    h.drag_between(second, sad);
    assert_eq!((groups(&h)[0].1.len(), groups(&h)[0].1.contains(&ids[1]), &h.app.error), (4, true, &None));
    // Dragged onto All, a drawing leaves its group.
    let second = at(&h, ids[1]);
    let all = tab(&h, None);
    h.drag_between(second, all);
    assert_eq!((groups(&h)[0].1.len(), h.app.session.history().undo_label()), (3, Some("Ungroup Drawings")));
    // The menu's Delete deletes every drawing selected, as one step.
    let (first, second) = (at(&h, ids[0]), at(&h, ids[1]));
    click(&mut h, first);
    with(&mut h, second, Modifiers::COMMAND);
    let steps = h.app.session.history().entries().len();
    h.frame(vec![Event::PointerMoved(second)]);
    h.frame(vec![secondary(second, true)]);
    h.frame(vec![secondary(second, false)]);
    h.frame(vec![]);
    let delete = h.app.substitution.menu.iter().find(|(name, _)| *name == "Delete").expect("the menu has Delete").1;
    click(&mut h, delete.center());
    let pool: Vec<_> = h.app.session.project().layer(layer).unwrap().drawings.iter().map(|d| d.id).collect();
    assert_eq!((pool.contains(&ids[0]), pool.contains(&ids[1]), pool.len(), h.app.session.history().entries().len()), (false, false, 3, steps + 1));
}

#[test]
fn a_template_is_applied_onto_the_selected_peg_from_a_window_that_says_what_goes_where() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // The peg's pose is saved, and then it is put back to where it was drawn.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "rotation": 25 }));
    let saved = h.app.run_for("library.save", json!({ "folder": dir.path(), "name": "Pose", "nodes": [{ "peg": peg.0 }] })).unwrap();
    let path = std::path::PathBuf::from(saved["path"].as_str().unwrap());
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "rotation": 0 }));
    let rotation = |h: &Harness| peg_transform(h, peg).rotation;
    let (pegs, steps) = (h.app.session.project().shots[0].pegs.len(), h.app.session.history().entries().len());

    // Asked for from the library, a window says what would go where and changes nothing.
    h.app.library_actions(vec![library::Action::Apply(path)]);
    h.frame(vec![]);
    h.frame(vec![]);
    let would = h.app.applying_template.as_ref().and_then(|applying| applying.would.clone()).expect("the window has asked what would happen");
    assert_eq!((&would["applied"], &would["skipped"], &would["matches"][0]["found"]), (&json!(2), &json!(0), &json!("matched")));
    assert_eq!((rotation(&h), h.app.session.history().entries().len(), h.app.layer), (0.0, steps, None));
    // Escape closes it; asked again and applied, the shot's own peg has the pose, in one step.
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.applying_template.is_none() && rotation(&h) == 0.0);
    let applying = ApplyTemplate {
        path: dir.path().join("Pose.iskratpl"),
        onto_selected: true,
        mirror: false,
        merge: false,
        at_playhead: false,
        replace_drawings: false,
        make_missing: false,
        drawings: Default::default(),
        map: Default::default(),
        would: None,
        problem: None,
    };
    let applying = ApplyTemplate { map: [("Hand".to_string(), "Drawing".to_string())].into(), ..applying };
    let params = h.app.apply_params(&applying, false);
    assert_eq!((&params["peg"], &params["preview"], params.get("frame"), &params["keepMatches"]), (&json!(peg.0), &json!(false), None, &json!(true)));
    assert_eq!(h.app.apply_params(&applying, true)["keepMatches"], json!(false), "a preview keeps nothing");
    let chosen = ApplyTemplate { drawings: [("Hand".to_string(), [("1".to_string(), true)].into())].into(), ..applying };
    assert_eq!(h.app.apply_params(&chosen, true)["drawings"], json!({ "Hand": { "1": true } }), "drawings chosen one at a time go along");
    h.app.run("library.apply", params);
    assert_eq!((rotation(&h), h.app.session.history().undo_label(), &h.app.error), (25.0, Some("Apply Template"), &None));
    assert_eq!((h.app.session.project().shots[0].pegs.len(), h.app.session.project().shots[0].layers.len()), (pegs, 1), "nothing was copied");
    // The match made by hand is kept with the peg, and the window has it again next time.
    h.app.library_actions(vec![library::Action::Apply(dir.path().join("Pose.iskratpl"))]);
    let map = h.app.applying_template.as_ref().map(|applying| applying.map.clone());
    assert_eq!(map, Some([("Hand".to_string(), "Drawing".to_string())].into()));
}

#[test]
fn an_animation_is_imported_onto_the_rig_in_hand_from_a_window_that_says_what_takes_from_what() {
    let dir = tempfile::tempdir().unwrap();
    // A file of another character: a hip over an arm, at rest in RIG, and waving in Wave.
    let path = dir.path().join("Dot.iskra");
    {
        let mut dot = Session::new();
        let rest = dot.project().shots[0].id.0;
        let mut made = |name: &str| dot.execute("peg.new", json!({ "name": name })).unwrap()["id"].as_u64().unwrap();
        let (hip, arm) = (made("HIP-P"), made("ARM-P"));
        dot.execute("peg.setParent", json!({ "peg": arm, "parent": hip })).unwrap();
        dot.execute("shot.rename", json!({ "shot": rest, "name": "RIG" })).unwrap();
        dot.execute("shot.duplicate", json!({ "shot": rest })).unwrap();
        let wave = dot.project().shots.iter().find(|shot| shot.id.0 != rest).unwrap().clone();
        let arm = wave.pegs.iter().find(|peg| peg.name.starts_with("ARM")).unwrap().id.0;
        dot.execute("shot.rename", json!({ "shot": wave.id.0, "name": "Wave" })).unwrap();
        dot.execute("peg.setKey", json!({ "peg": arm, "frame": 0 })).unwrap();
        dot.execute("peg.setTransform", json!({ "peg": arm, "frame": 6, "rotation": 40 })).unwrap();
        dot.execute("file.saveAs", json!({ "path": path })).unwrap();
    }
    // The rig: a hip over a wing, with another character's match by hand kept on it.
    let mut h = Harness::new();
    let made = |h: &mut Harness, name: &str| PegId(h.app.run_for("peg.new", json!({ "name": name })).unwrap()["id"].as_u64().unwrap());
    let (hip, wing) = (made(&mut h, "hip"), made(&mut h, "wing"));
    h.app.run("peg.setParent", json!({ "peg": wing.0, "parent": hip.0 }));
    h.app.run("peg.setTransform", json!({ "peg": wing.0, "rotation": 100 }));
    let turned = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(wing).unwrap().transform_at(frame).rotation;
    (h.app.peg, h.app.layer) = (None, None);
    assert!(!h.app.on_a_rig());

    // Asked for with the wing selected, it is for the rig the wing is in; with no file of
    // the last time, from this project, which has nothing: the window says so and stays.
    h.app.peg = Some(wing);
    assert!((commands::command("animation.import").unwrap().enabled)(&h.app));
    run(&mut h, "animation.import");
    let window = |h: &Harness| h.app.importing_animation.as_ref().map(|importing| (importing.peg, importing.tops.clone(), importing.problem.is_some()));
    assert_eq!(window(&h), Some((hip, vec![hip, wing], true)));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(window(&h).is_none());

    // From the file: what moves is taken, not the rest; the rest and the top are found.
    let steps = h.app.session.history().entries().len();
    h.app.open_import_animation(wing, Some(path.clone()));
    h.frame(vec![]);
    h.frame(vec![]);
    let importing = h.app.importing_animation.as_ref().unwrap();
    let chosen = (importing.animation.as_str(), importing.from.as_deref(), importing.rest.as_deref());
    assert_eq!((chosen, &importing.problem), (("Wave", Some("HIP-P"), Some("RIG")), &None));
    let found = |h: &Harness, item: &str| {
        let would = h.app.importing_animation.as_ref().unwrap().would.clone().unwrap();
        would["matches"].as_array().unwrap().iter().find(|found| found["item"] == item).cloned().unwrap()
    };
    let arm = found(&h, "ARM-P");
    assert_eq!((&arm["rig"], &arm["moves"], &found(&h, "HIP-P")["moves"]), (&Value::Null, &json!(true), &json!(false)));
    // The arm matched by hand to the wing: the window asks again, and changes nothing.
    let importing = h.app.importing_animation.as_mut().unwrap();
    importing.map.insert("wing".to_string(), "ARM-P".to_string());
    importing.would = None;
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((&found(&h, "ARM-P")["rig"], h.app.session.history().entries().len()), (&json!("wing"), steps));
    // Import, pressed: one step, and the window is gone. The match is kept with the rig.
    let (button, can) = h.app.importing_animation.as_ref().unwrap().button.unwrap();
    assert!(can);
    click(&mut h, button.center());
    assert!(window(&h).is_none(), "{:?}", h.app.error);
    assert_eq!((turned(&h, 0), turned(&h, 6), h.app.session.history().undo_label()), (100.0, 140.0, Some("Import Animation")));
    let kept: std::collections::BTreeMap<_, _> = [("wing".to_string(), "ARM-P".to_string())].into();
    let hip_peg = |h: &Harness| (**h.app.session.project().shots[0].pegs.iter().find(|peg| peg.id == hip).unwrap()).clone();
    assert_eq!(hip_peg(&h).taken_from(), kept);

    // Again: the same file is at hand, the match is there, and the rig moves in its shot:
    // refused, and said, until it is said where it rests.
    run(&mut h, "animation.import");
    h.frame(vec![]);
    let importing = h.app.importing_animation.as_ref().unwrap();
    assert_eq!((importing.path.as_ref(), &importing.map), (Some(&path), &kept));
    assert!(importing.problem.as_ref().is_some_and(|why| why.contains("rigRest")), "{:?}", importing.problem);
    // An undo with the window open has it ask again: now it can.
    h.app.session.undo();
    h.frame(vec![]);
    h.frame(vec![]);
    let importing = h.app.importing_animation.as_ref().unwrap();
    assert!(importing.problem.is_none() && importing.button.is_some_and(|(_, can)| can));
    // Its rig gone, the window goes.
    h.app.run("peg.delete", json!({ "peg": hip.0 }));
    h.frame(vec![]);
    assert!(window(&h).is_none());
}

#[test]
fn animations_to_import_are_picked_as_in_a_file_list() {
    use std::collections::BTreeSet;
    let names = ["A", "B", "C", "D", "E"];
    let (mut picked, mut anchor) = (BTreeSet::new(), None);
    let as_list = |picked: &BTreeSet<String>| picked.iter().cloned().collect::<Vec<_>>().join("");
    let mut click = |name: &str, command: bool, shift: bool| {
        import_animation::pick(&mut picked, &mut anchor, &names, name, command, shift);
        as_list(&picked)
    };
    // A click picks one alone; Shift, those from it to the one clicked, either way.
    assert_eq!(click("B", false, false), "B");
    assert_eq!(click("D", false, true), "BCD");
    assert_eq!(click("A", false, true), "AB");
    // Command adds one, or takes it away, and is where the next range starts.
    assert_eq!(click("E", true, false), "ABE");
    assert_eq!(click("A", true, false), "BE");
    assert_eq!(click("C", true, true), "ABCE");
    // A click alone again: that one.
    assert_eq!(click("D", false, false), "D");
}

#[test]
fn several_animations_are_imported_at_once_each_into_a_copy_of_the_rig_shot() {
    let dir = tempfile::tempdir().unwrap();
    // A file of another character: an arm at rest in RIG, waving in Wave and in Wave 2.
    let path = dir.path().join("Dot.iskra");
    {
        let mut dot = Session::new();
        let rest = dot.project().shots[0].id.0;
        dot.execute("peg.new", json!({ "name": "ARM-P" })).unwrap();
        dot.execute("shot.rename", json!({ "shot": rest, "name": "RIG" })).unwrap();
        for (name, turn) in [("Wave", 40.0), ("Wave 2", 20.0)] {
            let wave = ShotId(dot.execute("shot.duplicate", json!({ "shot": rest, "name": name })).unwrap()["id"].as_u64().unwrap());
            let arm = dot.project().shot(wave).unwrap().pegs.iter().find(|peg| peg.name == "ARM-P").unwrap().id.0;
            dot.execute("peg.setKey", json!({ "peg": arm, "frame": 0 })).unwrap();
            dot.execute("peg.setTransform", json!({ "peg": arm, "frame": 6, "rotation": turn })).unwrap();
            let number = if name == "Wave" { "SC010" } else { "SC020" };
            dot.execute("shot.setScene", json!({ "shots": [wave.0], "scene": number, "sequence": "SQ01" })).unwrap();
        }
        dot.execute("file.saveAs", json!({ "path": path })).unwrap();
    }
    // The rig, in its shot RIG: a wing, turned.
    let mut h = Harness::new();
    let rig = h.app.session.project().shots[0].id;
    h.app.run("shot.rename", json!({ "shot": rig.0, "name": "RIG" }));
    let wing = PegId(h.app.run_for("peg.new", json!({ "name": "wing" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("peg.setTransform", json!({ "peg": wing.0, "rotation": 100 }));
    let turned = |h: &Harness, shot: &str, frame: u32| {
        let project = h.app.session.project();
        let shot = project.shots.iter().find(|other| other.name == shot)?;
        Some(shot.pegs.iter().find(|peg| peg.name == "wing")?.transform_at(frame).rotation)
    };
    let shots = |h: &Harness| h.app.session.project().shots.len();
    let open = |h: &mut Harness, duplicate: bool, ticked: &[&str]| {
        h.app.open_import_animation(wing, Some(path.clone()));
        let mut importing = h.app.importing_animation.take().unwrap();
        if duplicate {
            h.app.duplicate_for_import(&mut importing, Some(rig));
        }
        assert!(importing.duplicate && importing.peg == wing);
        importing.map.insert("wing".to_string(), "ARM-P".to_string());
        importing.ticked = ticked.iter().map(|name| name.to_string()).collect();
        importing.would = None;
        h.app.importing_animation = Some(importing);
        h.frame(vec![]);
        h.frame(vec![]);
        let (button, can) = h.app.importing_animation.as_ref().unwrap().button.unwrap();
        assert!(can, "{:?}", h.app.importing_animation.as_ref().unwrap().problem);
        click(h, button.center());
    };

    // Wave, into a copy of RIG named Wave: RIG keeps its rest, and it is one step.
    open(&mut h, true, &["Wave"]);
    assert!(h.app.importing_animation.is_none());
    assert_eq!((turned(&h, "RIG", 6), turned(&h, "Wave", 6), shots(&h)), (Some(100.0), Some(140.0), 2));
    assert_eq!(h.app.session.history().undo_label(), Some("Import Animations"));
    // It is in the scene and the sequence it was in there; RIG, duplicated, is in none still.
    let grouped =
        |h: &Harness, name: &str| h.app.session.project().shots.iter().find(|shot| shot.name == name).map(|shot| format!("{} {}", shot.sequence, shot.scene));
    assert_eq!((grouped(&h, "Wave").as_deref(), grouped(&h, "RIG").as_deref()), (Some("SQ01 SC010"), Some(" ")));

    // Again, duplicating RIG as the last time: Wave goes into its shot again, Wave 2 into a
    // new copy, and RIG, the shot duplicated, is refused and left ticked, saying why.
    open(&mut h, false, &["Wave", "Wave 2", "RIG"]);
    assert_eq!((turned(&h, "Wave", 6), turned(&h, "Wave 2", 6), shots(&h)), (Some(140.0), Some(120.0), 3));
    assert_eq!(grouped(&h, "Wave 2").as_deref(), Some("SQ01 SC020"));
    let importing = h.app.importing_animation.as_ref().unwrap();
    assert_eq!(importing.ticked.iter().collect::<Vec<_>>(), vec!["RIG"]);
    assert!(importing.failed.as_ref().is_some_and(|why| why.contains("RIG: it is the shot duplicated")), "{:?}", importing.failed);
    // One undo takes both back.
    h.app.session.undo();
    assert_eq!((turned(&h, "Wave 2", 6), shots(&h)), (None, 2));
    // Not asked for, or into the shot in hand, the scene and the sequence do not come along.
    let importing = h.app.importing_animation.as_mut().unwrap();
    let asked = |importing: &import_animation::ImportAnimation| importing.params("Wave", wing, None, 0, false)["scenes"].clone();
    assert_eq!(asked(importing), json!(true));
    importing.scenes = false;
    assert_eq!(asked(importing), json!(false));
    (importing.scenes, importing.duplicate) = (true, false);
    assert_eq!(asked(importing), json!(false));
    importing.duplicate = true;
    // They are listed alphabetically, whatever order the file has its shots in.
    let importing = h.app.importing_animation.as_mut().unwrap();
    importing.list(None, ["walk-up", "RIG", "blink", "Run-up", "walk-down"].map(|name| json!({ "name": name })).into(), "");
    let listed: Vec<_> = importing.shots.iter().filter_map(|shot| shot["name"].as_str()).collect();
    assert_eq!(listed, ["blink", "RIG", "Run-up", "walk-down", "walk-up"]);
}

#[test]
fn nodes_are_dragged_onto_the_library_to_save_them_and_templates_out_of_it_into_the_shot() {
    use crate::nodes::Item;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    bare_camera(&mut h);
    // A stroke, so that the template has something to show.
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.prefs.library_folders = vec![dir.path().to_path_buf()];
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.nodeView");
    run(&mut h, "panel.library");
    h.frame(vec![]);
    let at = |h: &Harness, item: Item| h.app.nodes.boxes.iter().find(|(other, _)| *other == item).expect("the node has a box").1;
    let showing = |h: &Harness, panel: Panel| h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(panel)).expect("the panel is showing").content;
    let area = h.app.library_area.expect("the Library panel is showing");
    let steps = h.app.session.history().entries().len();

    // A peg's box dragged onto the Library panel: a window asks what to call the template,
    // and Enter saves it into the folder the panel shows. The box stays where it was.
    h.drag_between(at(&h, Item::Peg(peg)).center(), area.center());
    let asked = h.app.saving_template.as_ref().map(|saving| (saving.name.clone(), saving.folder.clone(), saving.parts.clone()));
    assert_eq!(asked, Some(("Drawing-P".to_string(), dir.path().to_path_buf(), vec![Part::Peg(peg)])));
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    let file = dir.path().join("Drawing-P.iskratpl");
    assert!(file.is_file() && h.app.saving_template.is_none(), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().entries().len(), steps, "nothing of the project changed, nor was the node moved in the view");
    h.frame(vec![]);
    let [(path, tile)] = &h.app.library.tiles[..] else { panic!("one template in the panel: {:?}", h.app.library.tiles) };
    assert_eq!(path, &file);
    let tile = *tile;

    // The template dragged out onto the node view: copies of the peg and its layer, in one
    // step, with free names; what was put in is selected.
    let free = showing(&h, Panel::NodeView).left_top() + egui::vec2(60.0, 60.0);
    h.drag_between(tile.center(), free);
    let shot = h.app.session.project().shots[0].clone();
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Place Template"), &None));
    assert_eq!(shot.node_names().collect::<Vec<_>>(), ["Drawing 2", "Drawing", "Drawing-P", "Drawing-P 2", "Composite"]);
    assert_eq!((h.app.peg, h.app.layer, shot.layers[0].parent), (Some(shot.pegs[1].id), None, Some(shot.pegs[1].id)));
    assert_eq!(shot.layers[0].template.as_deref(), Some("Drawing-P"));
    assert!(!shot.layers[0].drawings[0].drawing.bounds().is_empty() && shot.stack() == [shot.layers[0].id, layer]);
    // Let go onto a peg's box, it is to be applied onto that peg: the window that says what
    // would change opens for it, and nothing is changed yet.
    let steps = h.app.session.history().entries().len();
    h.frame(vec![]);
    h.drag_between(tile.center(), at(&h, Item::Peg(peg)).center());
    let asked = h.app.applying_template.as_ref().map(|applying| (applying.path.clone(), applying.onto_selected));
    assert_eq!((asked, h.app.peg, h.app.session.history().entries().len(), &h.app.error), (Some((file.clone(), true)), Some(peg), steps, &None));
    h.app.applying_template = None;
    // Let go over a panel that doesn't show the shot, it is put nowhere.
    h.drag_between(tile.center(), showing(&h, Panel::Palette).center());
    assert_eq!((h.app.session.history().entries().len(), h.app.library_drag.is_some()), (steps, false));

    // A row of the timeline is dragged there by its name. Escape leaves without saving.
    let name = h.app.timeline.names.iter().find(|(node, _)| *node == Node::Layer(layer)).expect("the layer has a row").1;
    h.drag_between(name.center(), area.center());
    assert_eq!(h.app.saving_template.as_ref().map(|saving| (saving.name.as_str(), saving.parts.clone())), Some(("Drawing", vec![Part::Layer(layer)])));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.saving_template.is_none() && !dir.path().join("Drawing.iskratpl").exists());
    // Let go anywhere else, a row or a box is on its way to no library.
    h.drag_between(name.center(), free);
    h.drag_between(at(&h, Item::Peg(peg)).center(), showing(&h, Panel::Palette).center());
    assert!(h.app.saving_template.is_none() && h.app.session.history().entries().len() == steps);
}

#[test]
fn the_library_panel_goes_through_folders_and_a_drop_on_a_folder_saves_into_it() {
    let dir = tempfile::tempdir().unwrap();
    let props = dir.path().join("Props");
    std::fs::create_dir(&props).unwrap();
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "panel.library");
    assert!(h.app.library.folder().is_none(), "with no folder in the library, the panel asks for one");
    // Without a folder there is nowhere to save: the status bar says how to add one.
    run(&mut h, "library.save");
    assert!(h.app.saving_template.is_none() && h.app.error.as_ref().is_some_and(|why| why.contains("no folder yet")));
    h.app.prefs.library_folders = vec![dir.path().to_path_buf()];
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.library.folder(), Some(dir.path()));
    let [(folder, tile)] = &h.app.library.folder_tiles[..] else { panic!("one folder in the panel") };
    assert_eq!(folder, &props);
    let tile = *tile;

    // A row let go on the folder's tile is saved into that folder, under the name typed.
    let name = h.app.timeline.names.iter().find(|(node, _)| *node == Node::Layer(layer)).expect("the layer has a row").1;
    h.drag_between(name.center(), tile.center());
    assert_eq!(h.app.saving_template.as_ref().map(|saving| saving.folder.clone()), Some(props.clone()));
    h.app.saving_template.as_mut().unwrap().name = "Ball".to_string();
    h.app.saving_template.as_mut().unwrap().tags = "prop, round".to_string();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    let saved = iskra_store::read_template_info(&props.join("Ball.iskratpl")).expect("the template is in the folder");
    assert_eq!((saved.tags, saved.source.as_str()), (vec!["prop".to_string(), "round".to_string()], "Untitled"));
    // The panel shows the folder it was saved into; saving the same name again offers to
    // replace it, and does.
    h.frame(vec![]);
    assert_eq!((h.app.library.folder(), h.app.library.tiles.len()), (Some(props.as_path()), 1));
    run(&mut h, "library.save");
    h.app.saving_template.as_mut().unwrap().name = "Ball".to_string();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.app.saving_template.is_none() && h.app.error.is_none(), "{:?}", h.app.error);
    assert!(iskra_store::read_template_info(&props.join("Ball.iskratpl")).unwrap().tags.is_empty());
    // A name that can be no file's keeps the window open, which says why.
    run(&mut h, "library.save");
    h.app.saving_template.as_mut().unwrap().name = "a/b".to_string();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.app.saving_template.as_ref().is_some_and(|saving| saving.problem.as_ref().is_some_and(|why| why.contains("can't contain"))));
}

#[test]
fn a_shot_is_sent_out_and_brought_back_through_a_window_that_says_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.drag();
    let shot = h.app.shot.unwrap();
    let status = |h: &Harness| h.app.session.project().shot(shot).map(|shot| (shot.status, shot.out_to.clone())).unwrap();

    // Sent out to a folder: the window asks whom to, and Enter sends.
    h.app.send_out(vec![shot], dir.path().to_path_buf());
    h.frame(vec![]);
    h.frame(vec![Event::Text("Ana".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    let file = dir.path().join("Shot_01.iskra");
    assert!(file.is_file() && h.app.sending_out.is_none(), "{:?}", h.app.error);
    assert_eq!((status(&h), h.app.session.history().undo_label()), ((Status::Out, Some("Ana".to_string())), Some("Send Shots Out")));
    // The bin and the storyboard show its status, and every page still draws.
    for page in ["page.media", "page.storyboard", "page.animation"] {
        run(&mut h, page);
        h.frame(vec![]);
    }

    // Whoever has it adds a layer and saves.
    let mut theirs = Session::new();
    theirs.execute("file.open", json!({ "path": file })).unwrap();
    theirs.execute("shot.load", Value::Null).unwrap();
    theirs.execute("layer.new", json!({ "name": "Shadow" })).unwrap();
    theirs.execute("file.save", Value::Null).unwrap();
    drop(theirs);

    // Brought back: the window says what would change. Escape leaves the shot as it is.
    let steps = h.app.session.history().entries().len();
    h.app.bring_back(file.clone(), None);
    let asked = h.app.bringing_back.as_ref().map(|back| (back.shot, back.name.clone(), back.to.clone(), back.differences.clone()));
    let said = vec!["A new layer, “Shadow”, with 0 drawings.".to_string(), "What is seen, or which layer is over which, has changed.".to_string()];
    assert_eq!(asked, Some((shot, "Shot_01".to_string(), "Ana".to_string(), said)), "{:?}", h.app.error);
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.bringing_back.is_none() && h.app.session.history().entries().len() == steps && status(&h).0 == Status::Out);
    // Enter replaces the shot, in one step; its layers are others, and none is selected.
    h.app.bring_back(file, None);
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    let back = h.app.session.project().shot(shot).unwrap().clone();
    assert_eq!((status(&h), back.layers.len(), h.app.session.history().undo_label()), ((Status::Animation, None), 2, Some("Bring Shot Back")));
    assert!(h.app.bringing_back.is_none() && h.app.layer.is_none(), "{:?}", h.app.error);
    let drawn = back.layers[1].drawing_at(0).map(|entry| entry.drawing.bounds().width());
    assert!(drawn.is_some_and(|width| width > 300), "with the drawing it went out with: {drawn:?}");
    // A file that is no shot's opens no window; the status bar says why.
    h.app.bring_back(dir.path().join("none.iskra"), None);
    assert!(h.app.bringing_back.is_none() && h.app.error.is_some());
}
