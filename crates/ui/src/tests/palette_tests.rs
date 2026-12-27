//! Palettes, swatches, styles and gradients.

use super::*;
use crate::palette::{PaletteImport, color_of_hex, hex_of};

#[test]
fn the_palette_panel_adds_takes_and_removes_swatches() {
    let mut h = Harness::swatches();
    let ids = |h: &Harness| h.app.session.project().palette.swatches.iter().map(|swatch| swatch.id.0).collect::<Vec<_>>();
    h.app.tools.swatch = SwatchId(3);
    run(&mut h, "palette.add");
    assert_eq!((ids(&h), h.app.tools.swatch), (vec![1, 2, 3, 6, 4, 5], SwatchId(6)), "after the swatch in hand, and taken");
    assert_eq!(h.app.session.project().palette.color(SwatchId(6)), h.app.session.project().palette.color(SwatchId(3)), "and like it");

    // The stroke that follows is painted with it, and the report knows.
    h.drag();
    assert_eq!(h.app.session.execute("palette.usage", Value::Null).unwrap()["unused"], json!([1, 2, 3, 4, 5]));

    // Removed, the swatch before it is in hand, and what it painted is missing.
    run(&mut h, "palette.remove");
    assert_eq!((ids(&h), h.app.tools.swatch, &h.app.error), (vec![1, 2, 3, 4, 5], SwatchId(3), &None));
    assert_eq!(h.app.session.execute("palette.usage", Value::Null).unwrap()["missing"], json!([6]));

    // A swatch taken with the bucket in hand is for the bucket; otherwise for the brush.
    h.app.tools.tool = Tool::Fill;
    h.app.take_swatch(SwatchId(4));
    assert_eq!((h.app.tools.tool, h.app.tools.swatch), (Tool::Fill, SwatchId(4)));
    h.app.tools.tool = Tool::Select;
    h.app.take_swatch(SwatchId(5));
    assert_eq!(h.app.tools.tool, Tool::Brush);

    // A swatch in hand that the palette lost, by an undo, is replaced by one it has.
    h.app.tools.swatch = SwatchId(77);
    h.frame(vec![]);
    assert_eq!(h.app.tools.swatch, SwatchId(1));
}

#[test]
fn the_drawing_menu_shows_the_shot_in_a_style_by_its_name() {
    let mut h = Harness::new();
    let entries = |h: &Harness| {
        let bar = h.app.menu_bar();
        let drawing = bar.iter().find(|(menu, _)| menu == "Drawing").map(|(_, nodes)| nodes.clone()).unwrap_or_default();
        drawing.into_iter().find_map(|node| match node {
            menus::MenuNode::Menu { title, items, .. } if title == "Show Shot In" => Some(items),
            _ => None,
        })
    };
    assert!(entries(&h).is_none(), "no styles, no menu");
    run(&mut h, "palette.addStyle");
    run(&mut h, "palette.addStyle");
    let style = |h: &Harness| h.app.session.project().shots[0].styles.clone();
    assert_eq!(entries(&h).map(|items| items.len()), Some(3), "the palettes' own, Style 1 and Style 2");
    let ctx = h.ctx.clone();
    h.app.run_menu_command("style.own", &ctx);
    assert!(style(&h).is_empty());
    h.app.run_menu_command("style.Style 1", &ctx);
    assert_eq!((style(&h), &h.app.error), (vec![iskra_model::StyleId(1)], &None));
    let checked: Vec<Option<bool>> = entries(&h)
        .unwrap()
        .into_iter()
        .filter_map(|node| match node {
            menus::MenuNode::Item(entry) => Some(entry.checked),
            _ => None,
        })
        .collect();
    assert_eq!(checked, [Some(false), Some(true), Some(false)]);
    // The storyboard says it on the shot's clip, after its name.
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].id;
    assert_eq!(h.app.storyboard_view.clip_styles, [(shot, "Style 1".to_string())]);
    h.app.run_menu_command("style.own", &ctx);
    h.frame(vec![]);
    assert!(h.app.storyboard_view.clip_styles.is_empty());
}

#[test]
fn the_swatch_window_offers_colours_that_go_with_it_and_adds_those_picked() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let red = SwatchId(3);
    let colour_of = |h: &Harness, id: SwatchId| h.app.session.project().palette.swatch(id).unwrap().color;
    let base = colour_of(&h, red);
    h.app.palettes.swatch_popup = Some((red, Pos2::new(700.0, 60.0), false));
    // The window is put where it fits once its size is known.
    h.frame(vec![]);
    h.frame(vec![]);
    let (squares, _) = h.app.palettes.drawn.harmony.expect("the window has the five colours");
    assert_eq!(h.app.palettes.harmony, harmony::Harmony::Analogous, "Analogous at first");
    // The second is let go: three of the four after the swatch's own are added.
    click(&mut h, squares[1].center());
    assert_eq!(h.app.palettes.harmony_picked, [false, false, true, true, true]);
    let before: Vec<SwatchId> = h.app.session.project().palette.swatches.iter().map(|s| s.id).collect();
    let (_, add) = h.app.palettes.drawn.harmony.unwrap();
    click(&mut h, add.center());
    let palette = h.app.session.project().palette.clone();
    assert_eq!(palette.swatches.len(), before.len() + 3);
    assert_eq!(h.app.session.history().undo_label(), Some("Add Colours to Swatches"), "one step");
    // Just after the swatch, in their order.
    let at = palette.swatches.iter().position(|s| s.id == red).unwrap();
    let five = harmony::Harmony::Analogous.of(base);
    let added: Vec<[u8; 4]> = palette.swatches[at + 1..at + 4].iter().map(|s| s.color).collect();
    assert_eq!(added, [five[2], five[3], five[4]]);
    assert!(h.app.palettes.swatch_popup.is_some(), "the window stays open");
}

#[test]
fn the_swatch_window_makes_a_swatch_a_gradient_or_a_picture() {
    use iskra_model::SwatchKind;
    let mut h = Harness::new();
    h.frame(vec![]);
    let red = SwatchId(3);
    let kind = |h: &Harness| h.app.session.project().palette.swatch(red).unwrap().kind.clone();
    let colour = |h: &Harness| h.app.session.project().palette.swatch(red).unwrap().color;
    let base = colour(&h);
    h.app.palettes.swatch_popup = Some((red, Pos2::new(600.0, 20.0), false));
    h.frame(vec![]);
    h.frame(vec![]);
    let (radios, bar) = h.app.palettes.drawn.kind.expect("the window has Solid, Gradient and Texture");
    assert!(bar.is_none(), "a solid swatch has no stops");
    // Made a gradient: from its colour to the same, lighter; its colour its first.
    click(&mut h, radios[1].center());
    let SwatchKind::Gradient(gradient) = kind(&h) else { panic!("a gradient: {:?}", kind(&h)) };
    assert_eq!((gradient.stops.len(), gradient.stops[0].color, colour(&h)), (2, base, base));
    assert_eq!(h.app.session.history().undo_label(), Some("Change Swatch"));
    // A click on the bar's middle adds a stop there, which the picker is of from then on.
    let bar = h.app.palettes.drawn.kind.and_then(|(_, bar)| bar).expect("the bar of its stops");
    click(&mut h, bar.center());
    let SwatchKind::Gradient(gradient) = kind(&h) else { panic!() };
    assert_eq!(gradient.stops.len(), 3);
    assert!((gradient.stops[1].at - 0.5).abs() < 0.02, "{:?}", gradient.stops);
    assert_eq!(h.app.palettes.swatch_stop, (red, 1), "the new stop is picked, in its place among them");
    // Picking another stop shows its colour, and changes no stop's.
    let bar = h.app.palettes.drawn.kind.and_then(|(_, bar)| bar).unwrap();
    click(&mut h, Pos2::new(bar.left() + 1.0, bar.bottom() + 6.0));
    assert_eq!(h.app.palettes.swatch_stop, (red, 0));
    let SwatchKind::Gradient(after) = kind(&h) else { panic!() };
    assert_eq!(after.stops, gradient.stops, "the stops keep their colours");
    // Made solid again, it keeps the colour of the stop picked, the first.
    let (radios, _) = h.app.palettes.drawn.kind.unwrap();
    click(&mut h, radios[0].center());
    assert_eq!((kind(&h), colour(&h)), (SwatchKind::Solid, gradient.stops[0].color));
    h.app.session.undo();
    assert!(matches!(kind(&h), SwatchKind::Gradient(_)), "one step");
    h.app.session.redo();

    // Texture asks for a picture; one of the project's is chosen from the menu.
    let dir = tempfile::tempdir().unwrap();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 200, 30, 255])).save(dir.path().join("grass.png")).unwrap();
    let made = h.app.session.execute("media.import", serde_json::json!({ "paths": [dir.path().join("grass.png")] })).unwrap();
    let media = made["media"][0].as_u64().unwrap();
    // The window is shorter without the gradient's part, and kept on the screen: its
    // radios are found where they are now.
    let (radios, _) = h.app.palettes.drawn.kind.unwrap();
    click(&mut h, radios[2].center());
    assert_eq!((h.app.palettes.swatch_texturing, kind(&h)), (Some(red), SwatchKind::Solid), "nothing changes until a picture is chosen");
    h.app.choose_picture_for(red, media);
    h.frame(vec![]);
    let SwatchKind::Texture(texture) = kind(&h) else { panic!("a texture: {:?}", kind(&h)) };
    assert_eq!((texture.media.0, texture.tile, texture.scale), (media, true, 1.0));
    assert_eq!(colour(&h), [10, 200, 30, 255], "its colour is the picture's");
    assert!(h.app.palettes.swatch_texturing.is_none() && h.app.palettes.swatch_popup.is_some());
}

#[test]
fn the_swatch_windows_eyedropper_takes_the_colour_clicked_on() {
    let mut h = Harness::new();
    h.frame(vec![]);
    // The swatch window of red is open, and its eyedropper on.
    (h.app.palettes.swatch_popup, h.app.palettes.screen_pick) = (Some((SwatchId(3), Pos2::new(700.0, 100.0), false)), true);
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    // A click in the viewport paints nothing, and asks for a picture of the window.
    click(&mut h, Pos2::new(400.0, 400.0));
    assert_eq!((h.app.session.history().entries().len(), h.painted(), h.app.palettes.screen_pick_at), (steps, None, Some(Pos2::new(400.0, 400.0))));
    assert!(h.app.palettes.swatch_popup.is_some(), "the window stays open");
    // When the picture comes, the colour under the click is the swatch's, as one step.
    let mut image = egui::ColorImage::filled([1000, 700], Color32::from_rgb(200, 200, 200));
    image.pixels[400 * 1000 + 400] = Color32::from_rgb(12, 34, 56);
    let shot = egui::Event::Screenshot { viewport_id: egui::ViewportId::ROOT, user_data: egui::UserData::default(), image: Arc::new(image) };
    h.frame(vec![shot]);
    h.frame(vec![]);
    assert_eq!(h.app.session.project().palette.color(SwatchId(3)), [12, 34, 56, 255]);
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label()), (steps + 1, Some("Change Swatch")));
    assert!(
        !h.app.palettes.screen_pick && h.app.palettes.screen_pick_at.is_none() && h.app.palettes.swatch_popup.is_some(),
        "it is put down, and the window stays"
    );
    // Escape puts it down without a colour and leaves the window; a second Escape closes the window.
    h.app.palettes.screen_pick = true;
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!h.app.palettes.screen_pick && h.app.palettes.swatch_popup.is_some());
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.palettes.swatch_popup.is_none());
}

#[test]
fn a_new_palette_style_is_the_one_the_shot_is_shown_in() {
    let mut h = Harness::new();
    h.app.tools.swatch = SwatchId(3);
    h.drag();
    let steps = h.app.session.history().entries().len();
    run(&mut h, "palette.addStyle");
    let project = h.app.session.project().clone();
    let style = *project.shots[0].styles.first().expect("the shot is shown in the new style");
    assert_eq!((project.palette.styles.len(), project.palette.styles[0].name.as_str(), &h.app.error), (1, "Style 1", &None));
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("New Palette Style"), steps + 1), "one step");

    // A colour given in the style is what the shot's drawings are coloured with, and the
    // palette as the style has it is made once for as long as nothing changes.
    h.app.run("palette.set", json!({ "swatch": 3, "style": style.0, "color": [60, 20, 90, 255] }));
    h.frame(vec![]);
    let project = h.app.session.project().clone();
    let colours = h.app.colours.of(&project.palette, &project.shots[0].styles);
    assert_eq!((colours.color(SwatchId(3)), colours.color(SwatchId(1))), ([60, 20, 90, 255], [0, 0, 0, 255]));
    assert!(Arc::ptr_eq(&colours, &h.app.colours.of(&project.palette, &project.shots[0].styles)));
    assert!(Arc::ptr_eq(&project.palette, &h.app.colours.of(&project.palette, &[])), "with no style, the palette itself");

    // A second style starts from the first; with the first removed the shot keeps the second.
    run(&mut h, "palette.addStyle");
    let project = h.app.session.project().clone();
    assert_eq!(project.palette.color_in(&project.shots[0].styles, SwatchId(3)), [60, 20, 90, 255]);
    h.app.run("palette.removeStyle", json!({ "style": style.0 }));
    h.frame(vec![]);
    assert_eq!(h.app.session.project().shots[0].styles, [iskra_model::StyleId(2)]);
}

#[test]
fn a_protected_swatch_is_drawn_around_and_its_paint_is_recoloured() {
    let mut h = Harness::swatches();
    let swatches = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).expect("a drawing").drawing;
        drawing.swatches().into_iter().map(|swatch| swatch.0).collect::<Vec<_>>()
    };
    // A black line, protected, and a wide red stroke along it: the line is still there.
    h.app.brushes.in_hand.raster.brush.size = 8.0;
    h.drag();
    let line = h.painted().expect("the line");
    h.app.viewport.protect = vec![SwatchId(1)];
    (h.app.tools.swatch, h.app.brushes.in_hand.raster.brush.size) = (SwatchId(3), 40.0);
    h.drag();
    assert_eq!((swatches(&h), &h.app.error), (vec![1, 3], &None), "the line was not painted over");
    assert!(h.painted().is_some_and(|all| all.1 > line.1), "and the red is around it");
    // The eraser leaves it too.
    (h.app.tools.tool, h.app.brushes.in_hand.raster.brush.size) = (Tool::Eraser, 80.0);
    h.drag();
    assert_eq!((swatches(&h), h.painted()), (vec![1], Some(line)));

    // The line's paint is given to blue, on the layer; undo gives it back.
    h.app.recolour_paint(SwatchId(1), SwatchId(5), 1);
    assert_eq!((swatches(&h), h.app.session.history().undo_label(), &h.app.error), (vec![5], Some("Recolour"), &None));
    h.app.session.undo();
    assert_eq!(swatches(&h), [1]);
    // A colour being picked is seen on the drawings: a palette with it, made once a colour.
    let mut picking = crate::viewport::Styled::default();
    let shown = h.app.session.project().palette.clone();
    let made = picking.picking(shown.clone(), Some((SwatchId(3), [1, 2, 3, 255])));
    assert_eq!((made.color(SwatchId(3)), made.color(SwatchId(1)), shown.color(SwatchId(3))), ([1, 2, 3, 255], [0, 0, 0, 255], [220, 50, 47, 255]));
    assert!(Arc::ptr_eq(&made, &picking.picking(shown.clone(), Some((SwatchId(3), [1, 2, 3, 255])))));
    assert!(
        Arc::ptr_eq(&shown, &picking.picking(shown.clone(), None))
            && Arc::ptr_eq(&shown, &picking.picking(shown.clone(), Some((SwatchId(3), [220, 50, 47, 255]))))
    );
    h.app.palettes.swatch_edit = Some((SwatchId(3), [1, 2, 3, 255]));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.input.recolouring, h.app.palettes.swatch_edit);
    h.app.palettes.swatch_edit = None;

    // The swatch in hand is protected by a command, and stepped through those of its palette.
    h.app.viewport.protect.clear();
    h.app.tools.swatch = SwatchId(5);
    run(&mut h, "palette.protect");
    assert_eq!((h.app.viewport.protect.clone(), commands::command("palette.protect").unwrap().checked.map(|on| on(&h.app))), (vec![SwatchId(5)], Some(true)));
    run(&mut h, "palette.protect");
    assert!(h.app.viewport.protect.is_empty());
    run(&mut h, "palette.nextSwatch");
    assert_eq!(h.app.tools.swatch, SwatchId(1), "around the end");
    run(&mut h, "palette.previousSwatch");
    run(&mut h, "palette.previousSwatch");
    assert_eq!((h.app.tools.swatch, h.app.tools.tool), (SwatchId(4), Tool::Brush));
    h.app.viewport.protect = vec![SwatchId(1)];
    // A swatch that leaves the palette is protected no longer.
    h.app.run("palette.remove", json!({ "swatch": 1 }));
    h.frame(vec![]);
    assert!(h.app.viewport.protect.is_empty());
}

#[test]
fn a_palette_file_is_brought_in_and_what_came_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Skin.gpl");
    std::fs::write(&path, "GIMP Palette\n#\n240 200 170\tSkin\n0 0 0\tBlack\n").unwrap();
    let mut h = Harness::new();
    h.app.import_palette(&path, PaletteImport::Into);
    h.frame(vec![]);
    let palette = h.app.session.project().palette.clone();
    assert_eq!(
        (palette.swatches.len(), palette.color(SwatchId(6)), h.app.error.as_deref()),
        (6, [240, 200, 170, 255], Some("Added to the palette: 1 swatch."))
    );
    h.app.import_palette(&path, PaletteImport::Into);
    assert_eq!(h.app.error.as_deref(), Some("The palette has every swatch of that file already, by its name."));
    h.app.import_palette(&dir.path().join("None.gpl"), PaletteImport::Into);
    assert!(h.app.error.as_deref().is_some_and(|why| why.contains("can't be read")), "{:?}", h.app.error);
    assert_eq!(h.app.palettes_folder(), None, "a project with no file has no folder of palettes");
}

#[test]
fn palette_files_are_dropped_on_the_window_and_update_the_palette_in_hand() {
    let dir = tempfile::tempdir().unwrap();
    let (hero, dog, picture) = (dir.path().join("Hero.gpl"), dir.path().join("Dog.gpl"), dir.path().join("Hero.png"));
    std::fs::write(&hero, "GIMP Palette\n#\n240 200 170\tSkin\n10 10 10\tBlack\n").unwrap();
    std::fs::write(&dog, "GIMP Palette\n#\n120 80 40\tFur\n").unwrap();
    let mut h = Harness::new();
    let listed = |h: &Harness| {
        let palette = h.app.session.project().palette.clone();
        let of = |set: &iskra_model::SwatchSet| palette.swatches_of(set.id).map(|swatch| swatch.id.0.to_string()).collect::<Vec<_>>().join(" ");
        palette.sets.iter().map(|set| format!("{} [{}]", set.name, of(set))).collect::<Vec<_>>().join("; ")
    };
    // Dropped, each file is a palette of its own, and the last is in hand; what is no
    // palette is said, and the palettes come all the same.
    h.app.files_dropped(&[hero.clone(), dog, picture]);
    h.frame(vec![]);
    assert_eq!((listed(&h).as_str(), h.app.palette_in_hand().0), ("Default [1 2 3 4 5]; Hero [6 7]; Dog [8]", 2));
    assert!(h.app.error.as_deref().is_some_and(|said| said.contains("palette files")), "{:?}", h.app.error);

    // The default palette's Black gets the file's colour, and Skin is added to it.
    h.app.palettes.palette_set = iskra_model::SetId::DEFAULT;
    h.app.import_palette(&hero, PaletteImport::Update);
    let palette = h.app.session.project().palette.clone();
    assert_eq!(
        (listed(&h).as_str(), palette.color(SwatchId(1)), h.app.error.as_deref()),
        ("Default [1 2 3 4 5 9]; Hero [6 7]; Dog [8]", [10, 10, 10, 255], Some("Added to the palette: 1 swatch. Given the file's colour: 1 swatch."))
    );
    h.app.import_palettes(&[hero.clone(), hero.clone()], PaletteImport::Into);
    assert_eq!(h.app.error.as_deref(), Some("The palette has every swatch of those files already, by its name."));
    // One that can't be read is said, though the other came.
    h.app.import_palettes(&[dir.path().join("None.aco"), hero], PaletteImport::New);
    assert!(h.app.error.as_deref().is_some_and(|why| why.contains("can't be read")), "{:?}", h.app.error);
    assert_eq!(h.app.session.project().palette.sets.len(), 4);
    assert!(h.app.palette_files().is_empty(), "a project with no file has no folder of palettes");
}

#[test]
fn a_click_on_a_swatchs_square_takes_it_and_a_double_click_opens_its_colour() {
    let mut h = Harness::new();
    let click = |h: &mut Harness, at: Pos2| {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![]);
    };
    assert_eq!(h.app.palettes.drawn.chips.iter().map(|(id, _)| id.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
    let red = h.app.palettes.drawn.chips[2].1;
    click(&mut h, red.center());
    assert_eq!((h.app.tools.swatch, h.app.palettes.swatch_popup), (SwatchId(3), None), "one click only takes it");
    let white = h.app.palettes.drawn.chips[1].1;
    for _ in 0..40 {
        h.frame(vec![]);
    }
    click(&mut h, white.center());
    click(&mut h, white.center());
    assert_eq!((h.app.tools.swatch, h.app.palettes.swatch_popup.map(|(id, ..)| id)), (SwatchId(2), Some(SwatchId(2))));
    assert!(!h.app.session.history().can_undo(), "opening it changes nothing");
    // It stays at a click in it, and goes at a click beside it.
    let inside = h.app.palettes.swatch_popup.unwrap().1 + egui::vec2(20.0, 60.0);
    click(&mut h, inside);
    assert!(h.app.palettes.swatch_popup.is_some());
    let beside = viewport_center(&h) + egui::vec2(-200.0, -150.0);
    click(&mut h, beside);
    assert_eq!(h.app.palettes.swatch_popup, None);

    assert_eq!((hex_of([175, 77, 189, 255]).as_str(), hex_of([175, 77, 189, 128]).as_str()), ("af4dbd", "af4dbd80"));
    assert_eq!(
        (color_of_hex("af4dbd"), color_of_hex(" #AF4DBD80 "), color_of_hex("f0a")),
        (Some([175, 77, 189, 255]), Some([175, 77, 189, 128]), Some([255, 0, 170, 255]))
    );
    assert_eq!((color_of_hex("af4db"), color_of_hex("zzzzzz"), color_of_hex("")), (None, None, None));
}

#[test]
fn a_swatch_is_dragged_to_anothers_place_in_the_palette_panel() {
    let mut h = Harness::new();
    let ids = |h: &Harness| h.app.session.project().palette.swatches.iter().map(|swatch| swatch.id.0).collect::<Vec<_>>();
    let at = |h: &Harness, swatch: u16| h.app.palettes.drawn.chips.iter().find(|(id, _)| id.0 == swatch).expect("its square").1.center();
    // Black, the first, is dragged onto green, the fourth: it lands there, and those between move up.
    let (from, to) = (at(&h, 1), at(&h, 4));
    h.drag_between(from, to);
    assert_eq!((ids(&h), h.app.session.history().undo_label(), &h.app.error), (vec![2, 3, 4, 1, 5], Some("Move Swatch"), &None));
    assert_eq!((h.app.palettes.swatch_popup, h.app.palettes.swatch_drag), (None, None), "a drag opens no colour, and is over");
    // Blue, the last, onto white, the first: it lands before it.
    let (from, to) = (at(&h, 5), at(&h, 2));
    h.drag_between(from, to);
    assert_eq!(ids(&h), [5, 2, 3, 4, 1]);
    // Let go beside the squares, nothing moves; a click still takes the swatch.
    let steps = h.app.session.history().entries().len();
    let from = at(&h, 3);
    h.drag_between(from, viewport_center(&h));
    assert_eq!((ids(&h), h.app.session.history().entries().len(), h.app.palettes.swatch_drag), (vec![5, 2, 3, 4, 1], steps, None));
    let red = at(&h, 3);
    h.drag_between(red, red);
    assert_eq!(h.app.tools.swatch, SwatchId(3));
}

#[test]
fn palettes_are_dragged_by_their_names_and_take_swatches_let_go_on_them() {
    let mut h = Harness::new();
    h.app.run("palette.new", json!({ "name": "Hero" }));
    h.frame(vec![]);
    h.frame(vec![]);
    let palette = |h: &Harness| h.app.session.project().palette.clone();
    let order = |h: &Harness| palette(h).sets.iter().map(|set| set.name.clone()).collect::<Vec<_>>().join(" ");
    let name = |h: &Harness, named: &str| {
        let set = palette(h).sets.iter().find(|set| set.name == named).expect("the palette").id;
        h.app.palettes.drawn.palettes.iter().find(|(id, _)| *id == set).expect("its name in the panel").1.center()
    };
    let first = order(&h);
    assert!(first.ends_with(" Hero"), "{first}");
    // Hero dragged onto the first name: it is first, and the other moves down.
    let (from, to) = (name(&h, "Hero"), name(&h, first.split(' ').next().unwrap()));
    h.drag_between(from, to);
    assert_eq!((order(&h).starts_with("Hero"), h.app.session.history().undo_label(), &h.app.error), (true, Some("Move Palette"), &None));
    assert_eq!(h.app.palettes.palette_drag, None);
    // A swatch of the palette in hand let go on Hero's name goes into Hero.
    h.frame(vec![]);
    let swatch = h.app.palettes.drawn.chips.first().copied().expect("a swatch is shown");
    let to = name(&h, "Hero");
    h.drag_between(swatch.1.center(), to);
    let hero = palette(&h).sets.iter().find(|set| set.name == "Hero").unwrap().id;
    let moved = palette(&h).swatch(swatch.0).cloned().unwrap();
    assert_eq!((palette(&h).set_of(&moved), &h.app.error, h.app.palettes.swatch_drag), (hero, &None, None));
}

#[test]
fn the_panel_shows_the_styles_and_swatches_of_the_palette_in_hand() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Hero.gpl");
    std::fs::write(&path, "GIMP Palette\n#\n240 200 170\tSkin\n0 0 0\tBlack\n").unwrap();
    let mut h = Harness::new();
    let listed = |h: &Harness| {
        let palette = h.app.session.project().palette.clone();
        let of = |set: &iskra_model::SwatchSet| palette.swatches_of(set.id).map(|swatch| swatch.id.0.to_string()).collect::<Vec<_>>().join(" ");
        let styles = |set: &iskra_model::SwatchSet| palette.styles_of(set.id).map(|style| style.name.clone()).collect::<Vec<_>>().join(" ");
        palette.sets.iter().map(|set| format!("{} [{}] ({})", set.name, of(set), styles(set))).collect::<Vec<_>>().join("; ")
    };
    let shown = |h: &Harness| h.app.palettes.drawn.chips.iter().map(|(id, _)| id.0).collect::<Vec<_>>();
    assert_eq!(shown(&h), [1, 2, 3, 4, 5]);
    // A file comes in as a palette of its own, named after it and then in hand: the
    // swatches shown are its own, and its Black is another swatch than the default one's.
    h.app.import_palette(&path, PaletteImport::New);
    h.frame(vec![]);
    assert_eq!((listed(&h).as_str(), h.app.palette_in_hand().0), ("Default [1 2 3 4 5] (); Hero [6 7] ()", 1));
    assert_eq!((shown(&h), h.app.error.as_deref()), (vec![6, 7], Some("Added to the palette: 2 swatches.")));

    // A new swatch and a new style go to the palette in hand, though the swatch in hand
    // is of another; the shot is then shown in that style of that palette.
    assert_eq!(h.app.tools.swatch, SwatchId(1));
    run(&mut h, "palette.add");
    run(&mut h, "palette.addStyle");
    assert_eq!((listed(&h).as_str(), h.app.tools.swatch), ("Default [1 2 3 4 5] (); Hero [6 7 8] (Style 1)", SwatchId(8)));
    let style = h.app.session.project().shots[0].styles[0];
    h.app.run("palette.set", json!({ "swatch": 6, "style": style.0, "color": [90, 80, 120, 255] }));

    // Back to the default palette: its swatches, and a style of its own beside the hero's.
    h.app.palettes.palette_set = iskra_model::SetId::DEFAULT;
    h.frame(vec![]);
    assert_eq!(shown(&h), [1, 2, 3, 4, 5]);
    run(&mut h, "palette.addStyle");
    assert_eq!(listed(&h), "Default [1 2 3 4 5] (Style 1); Hero [6 7 8] (Style 1)");
    let project = h.app.session.project().clone();
    assert_eq!((project.shots[0].styles.len(), project.palette.color_in(&project.shots[0].styles, SwatchId(6))), (2, [90, 80, 120, 255]), "one style of each");

    // A new palette is in hand and empty, and gets the next swatch.
    run(&mut h, "palette.new");
    assert_eq!((shown(&h), h.app.palette_in_hand().0), (vec![], 2));
    run(&mut h, "palette.add");
    assert_eq!((listed(&h).as_str(), &h.app.error), ("Default [1 2 3 4 5] (Style 1); Hero [6 7 8] (Style 1); Palette 2 [9] ()", &None));
}

#[test]
fn the_eyedropper_takes_the_swatch_under_the_pointer_and_gives_the_tool_back() {
    let mut h = Harness::swatches();
    let click = |h: &mut Harness, at: Pos2| {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![]);
    };
    // A red line, and a wide blue fill by hand on the colour art under and around it.
    (h.app.tools.swatch, h.app.brushes.in_hand.raster.brush.size) = (SwatchId(3), 8.0);
    h.drag();
    (h.app.tools.swatch, h.app.tools.art, h.app.brushes.in_hand.raster.brush.size) = (SwatchId(5), ArtLayerKind::ColourArt, 60.0);
    h.drag();
    let steps = h.app.session.history().entries().len();

    // From the bucket: on the line it is the line's swatch, and the bucket is back in hand.
    (h.app.tools.swatch, h.app.tools.tool) = (SwatchId(1), Tool::Fill);
    run(&mut h, "tool.eyedropper");
    assert_eq!(h.app.tools.tool, Tool::Eyedropper);
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.tools.swatch, h.app.tools.tool, &h.app.error), (SwatchId(3), Tool::Fill, &None));
    // Beside the line it is the fill's; from a tool that does not paint, the brush is taken.
    h.app.tools.tool = Tool::Select;
    run(&mut h, "tool.eyedropper");
    let zoom = h.app.viewport.view.zoom;
    click(&mut h, Pos2::new(500.0, 350.0 + 14.0 * zoom));
    assert_eq!((h.app.tools.swatch, h.app.tools.tool), (SwatchId(5), Tool::Brush));
    // Where nothing is painted nothing is taken, and the Eyedropper stays in hand.
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(500.0, 350.0 + 200.0 * zoom));
    assert_eq!((h.app.tools.swatch, h.app.tools.tool), (SwatchId(5), Tool::Eyedropper));
    assert_eq!(h.app.session.history().entries().len(), steps, "it changes nothing in the project");

    // Art that is not seen is not taken: with the colour art shown alone, the fill under
    // the line; with the line art switched off on the layer, the same.
    h.app.display.shown_art = Some(ArtLayerKind::ColourArt);
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.tools.swatch, SwatchId(5), "the hidden line does not block the fill");
    h.app.display.shown_art = Some(ArtLayerKind::LineArt);
    h.app.tools.swatch = SwatchId(1);
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(500.0, 350.0 + 14.0 * zoom));
    assert_eq!((h.app.tools.swatch, h.app.tools.tool), (SwatchId(1), Tool::Eyedropper), "nor is the hidden fill taken");
    h.app.display.shown_art = None;
    let layer = h.app.layer.expect("a layer in hand");
    h.app.run_for("layer.setArtShown", json!({ "layer": layer.0, "artLayer": ArtLayerKind::LineArt, "shown": false })).unwrap();
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.tools.swatch, SwatchId(5), "nor does a line art switched off");
}

#[test]
fn swatches_change_palettes_and_the_unused_go_at_once() {
    let mut h = Harness::new();
    let listed = |h: &Harness| {
        let palette = h.app.session.project().palette.clone();
        let of = |set: &iskra_model::SwatchSet| palette.swatches_of(set.id).map(|swatch| swatch.id.0.to_string()).collect::<Vec<_>>().join(" ");
        palette.sets.iter().map(|set| format!("{} [{}]", set.name, of(set))).collect::<Vec<_>>().join("; ")
    };
    // Red is painted with, and goes to a palette of the hero's, which is then in hand.
    h.app.tools.swatch = SwatchId(3);
    h.drag();
    run(&mut h, "palette.new");
    let hero = h.app.palette_in_hand();
    h.app.palettes.palette_set = iskra_model::SetId::DEFAULT;
    h.app.move_swatch(SwatchId(3), hero);
    h.frame(vec![]);
    assert_eq!((listed(&h).as_str(), h.app.palette_in_hand(), &h.app.error), ("Default [1 2 4 5]; Palette 2 [3]", hero, &None));
    assert_eq!(h.app.palettes.drawn.chips.iter().map(|(id, _)| id.0).collect::<Vec<_>>(), [3]);

    // The palettes change places.
    h.app.run("palette.reorder", json!({ "palette": hero.0, "to": 0 }));
    assert_eq!(listed(&h), "Palette 2 [3]; Default [1 2 4 5]");

    // What nothing is painted with goes, but for the first of a palette left with none.
    run(&mut h, "palette.removeUnused");
    assert_eq!((listed(&h).as_str(), h.app.error.as_deref()), ("Palette 2 [3]; Default [1]", Some("Removed 3 swatches.")));
    h.app.session.undo();
    assert_eq!(listed(&h), "Palette 2 [3]; Default [1 2 4 5]");

    // A style of one name in both, and the shot is shown in both at the name.
    h.app.run("palette.addStyle", json!({ "name": "Night", "palette": hero.0 }));
    h.app.run("palette.addStyle", json!({ "name": "Night", "palette": 0 }));
    h.app.run("shot.setStyle", json!({ "name": "Night" }));
    assert_eq!((h.app.session.project().shots[0].styles.len(), &h.app.error), (2, &None));
}

#[test]
fn a_click_on_the_name_of_the_swatch_in_hand_lets_it_be_typed_over() {
    let mut h = Harness::new();
    h.app.prefs.palette_names = true;
    h.frame(vec![]);
    let click = |h: &mut Harness, at: Pos2| {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        // Long enough apart that two clicks are not a double click.
        for _ in 0..40 {
            h.frame(vec![]);
        }
    };
    let red = |h: &Harness| h.app.palettes.drawn.names[2].1.center();
    let name = |h: &Harness| h.app.session.project().palette.swatch(SwatchId(3)).unwrap().name.clone();
    // The first click takes the swatch; the second, on the swatch in hand, opens its name.
    let at = red(&h);
    click(&mut h, at);
    assert_eq!((h.app.tools.swatch, h.app.palettes.swatch_rename.is_some()), (SwatchId(3), false));
    click(&mut h, at);
    assert_eq!(h.app.palettes.swatch_rename.as_ref().map(|(id, typed, _)| (id.0, typed.as_str())), Some((3, "Red")));
    // It opens selected whole: what is typed is the name at Enter, in one undo step.
    h.frame(vec![Event::Text("Lips".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(
        (name(&h).as_str(), h.app.session.history().undo_label(), h.app.palettes.swatch_rename.is_some(), &h.app.error),
        ("Lips", Some("Change Swatch"), false, &None)
    );

    // Escape leaves the name as it was.
    let at = red(&h);
    click(&mut h, at);
    h.frame(vec![Event::Text("Nose".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!((name(&h).as_str(), h.app.palettes.swatch_rename.is_some()), ("Lips", false));
}

#[test]
fn colours_painted_on_free_colour_lately_are_taken_again() {
    let mut h = Harness::new();
    let (green, blue) = ([10, 200, 150, 255], [20, 40, 230, 255]);
    h.app.tools.free = Some(green);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(600.0, 300.0));
    h.app.tools.free = Some(blue);
    h.drag_between(Pos2::new(300.0, 330.0), Pos2::new(600.0, 330.0));
    assert_eq!((h.app.prefs.recent_colours.clone(), &h.app.error), (vec![blue, green], &None), "the last first");
    // Painted again, a colour goes to the front and is there once.
    h.app.tools.free = Some(green);
    h.drag_between(Pos2::new(300.0, 360.0), Pos2::new(600.0, 360.0));
    assert_eq!(h.app.prefs.recent_colours, [green, blue]);
    // The colour in hand is the preferences' too.
    h.frame(vec![]);
    assert_eq!(h.app.prefs.free_colour, Some(green));
    // A click on one in the brush's bar takes it.
    h.app.tools.tool = Tool::Brush;
    h.frame(vec![]);
    let chip = *h.app.recent_chips.get(1).expect("two chips in the bar");
    click(&mut h, chip.center());
    assert_eq!(h.app.tools.free, Some(blue));
}

#[test]
fn a_stroke_of_a_swatch_made_a_gradient_is_drawn_as_one_in_the_viewport() {
    let mut h = Harness::swatches();
    h.drag();
    assert!(h.painted().is_some());
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let swatch = *drawing.swatches().iter().next().expect("the stroke has a swatch");
    assert_eq!(h.app.viewport.shaded_tiles_shown(), 0, "a solid swatch is drawn as ever");
    let ramp = serde_json::json!({ "kind": "gradient", "stops": [{ "at": 0.0, "color": [255, 0, 0, 255] }, { "at": 1.0, "color": [0, 0, 255, 255] }] });
    h.app.session.execute("palette.set", serde_json::json!({ "swatch": swatch.0, "kind": ramp })).unwrap();
    h.frame(vec![]);
    assert!(h.app.viewport.shaded_tiles_shown() > 0, "its tiles are painted with its areas");
    // Placed otherwise, the tiles are made again for the drawing as it is now.
    let kept = h.app.viewport.tiles_kept();
    let line = drawing.layer(ArtLayerKind::LineArt).unwrap().content.bounds();
    let (x, y) = (line.x0 + line.width() as i32 / 2, line.y0 + line.height() as i32 / 2);
    let at = (x..line.x1).find(|x| drawing.layer(ArtLayerKind::LineArt).unwrap().content.indexed().unwrap().pixel(*x, y).coverage > 0).unwrap_or(x);
    let placed = serde_json::json!({ "layer": h.app.session.project().shots[0].layers[0].id.0, "frame": 0, "x": at, "y": y, "artLayer": "lineArt", "start": [line.x1 as f32, 0.0], "end": [line.x0 as f32, 0.0] });
    h.app.session.execute("drawing.place", placed).unwrap();
    h.frame(vec![]);
    assert!(h.app.viewport.tiles_kept() > kept && h.app.viewport.shaded_tiles_shown() > 0);
}

#[test]
fn the_gradient_tool_shows_where_a_gradient_lies_and_moves_it() {
    let mut h = Harness::swatches();
    h.drag();
    let layer = h.app.session.project().shots[0].layers[0].id;
    let placements = |h: &Harness| h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.placements.clone();
    let swatch = *h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.swatches().iter().next().unwrap();
    let ramp = serde_json::json!({ "kind": "gradient", "stops": [{ "at": 0.0, "color": [255, 0, 0, 255] }, { "at": 1.0, "color": [0, 0, 255, 255] }] });
    h.app.session.execute("palette.set", serde_json::json!({ "swatch": swatch.0, "kind": ramp })).unwrap();
    // Place in Viewport in the swatch window takes the tool.
    h.app.palettes.swatch_popup = Some((swatch, Pos2::new(700.0, 20.0), false));
    h.frame(vec![]);
    h.frame(vec![]);
    let place = h.app.palettes.drawn.place.expect("Place in Viewport, for a gradient");
    click(&mut h, place.center());
    assert_eq!(h.app.tools.tool, Tool::Gradient);
    h.app.palettes.swatch_popup = None;
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // A click on the stroke shows its gradient, fitted across it from left to right.
    click(&mut h, Pos2::new(500.0, 350.0));
    let shown = h.app.viewport.placing.shown.clone().expect("the stroke's area is shown");
    assert!((shown.layer, shown.placed) == (layer, false) && shown.place.start[0] < shown.place.end[0], "{shown:?}");
    h.frame(vec![]);
    let (start, end) = h.app.viewport.placing.handles.expect("its handles are drawn");
    assert!(start.x < 400.0 && end.x > 600.0 && (start.y - 350.0).abs() < 20.0, "{start:?} {end:?}");
    // Its end dragged back past its start: the gradient is turned round, in one step.
    h.drag_between(end, start - egui::vec2(60.0, 0.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Place Gradient"));
    let placed = placements(&h);
    assert!(placed.len() == 1 && placed[0].end[0] < placed[0].start[0], "{placed:?}");
    assert!(h.app.viewport.placing.shown.as_ref().is_some_and(|shown| shown.placed));
    // Reset fits it again.
    let (id, params) = h.app.viewport.placing.reset().expect("a placed area can be reset");
    h.app.run(id, params);
    h.frame(vec![]);
    assert!(placements(&h).is_empty() && h.app.viewport.placing.shown.as_ref().is_some_and(|shown| !shown.placed));
    // A click on nothing lets it go.
    click(&mut h, Pos2::new(500.0, 150.0));
    assert!(h.app.viewport.placing.shown.is_none());
}

#[test]
fn the_gradient_tools_box_scales_skews_and_flips_and_takes_areas_together() {
    let mut h = Harness::swatches();
    h.drag();
    h.drag_between(Pos2::new(300.0, 450.0), Pos2::new(700.0, 450.0));
    let placements = |h: &Harness| h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.placements.clone();
    let swatch = *h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.swatches().iter().next().unwrap();
    let ramp = serde_json::json!({ "kind": "gradient", "stops": [{ "at": 0.0, "color": [255, 0, 0, 255] }, { "at": 1.0, "color": [0, 0, 255, 255] }] });
    h.app.session.execute("palette.set", serde_json::json!({ "swatch": swatch.0, "kind": ramp })).unwrap();
    h.app.tools.tool = Tool::Gradient;
    for _ in 0..30 {
        h.frame(vec![]);
    }
    click(&mut h, Pos2::new(500.0, 350.0));
    h.frame(vec![]);
    let corners = h.app.viewport.placing.corners.expect("the box is drawn");
    let length = |at: [f32; 2], to: [f32; 2]| ((to[0] - at[0]).powi(2) + (to[1] - at[1]).powi(2)).sqrt();
    let was = h.app.viewport.placing.shown.clone().unwrap().place;
    // Its bottom right corner dragged down: taller about its top, and kept, skewed or not.
    h.drag_between(corners[2], corners[2] + egui::vec2(0.0, 40.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Place Gradient"));
    let placed = placements(&h);
    let across = placed[0].across.expect("the other side is kept");
    assert!(length(placed[0].start, across) > length(was.start, was.across) * 1.1, "{placed:?} {was:?}");
    // Its right side dragged down along itself, between its squares: skewed, the line leans.
    h.frame(vec![]);
    let corners = h.app.viewport.placing.corners.unwrap();
    let on_side = corners[1] + (corners[2] - corners[1]) * 0.85;
    h.drag_between(on_side, on_side + egui::vec2(0.0, 30.0));
    let place = h.app.viewport.placing.shown.clone().unwrap().place;
    assert!(place.end[1] > place.start[1] + 1.0, "{place:?}");
    // Flipped across: its start and end change sides.
    let (id, params) = h.app.viewport.placing.turned(Turn::Across.linear()).expect("an area is shown");
    h.app.run(id, params);
    let placed = placements(&h);
    assert!(placed.len() == 1 && placed[0].end[0] < placed[0].start[0], "{placed:?}");

    // Let go, then a marquee across both strokes: they lie as one, moved as one, one step.
    click(&mut h, Pos2::new(500.0, 150.0));
    assert!(h.app.viewport.placing.shown.is_none());
    h.drag_between(Pos2::new(200.0, 250.0), Pos2::new(800.0, 540.0));
    let shown = h.app.viewport.placing.shown.clone().expect("the marquee takes the strokes");
    assert_eq!(shown.at.len(), 2, "{shown:?}");
    h.frame(vec![]);
    let corners = h.app.viewport.placing.corners.unwrap();
    let middle = corners[0] + (corners[2] - corners[0]) / 2.0;
    h.drag_between(middle + egui::vec2(30.0, 0.0), middle + egui::vec2(60.0, 0.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Place Gradient"));
    let both = placements(&h);
    assert!(both.iter().all(|placement| placement.end[0] < placement.start[0]), "both lie as the flipped one did, moved: {both:?}");
    assert!(both.len() == 2 && [both[0].start, both[0].end, both[0].across.unwrap()] == [both[1].start, both[1].end, both[1].across.unwrap()], "{both:?}");
    h.frame(vec![]);
    let shown = h.app.viewport.placing.shown.clone().unwrap();
    assert!(shown.placed && shown.at.len() == 2);
    assert!(both.iter().all(|placement| [placement.start, placement.end] == [shown.place.start, shown.place.end]), "{both:?}");
}
