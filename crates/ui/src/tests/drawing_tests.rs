//! Drawing: the brush, the bucket, shapes, the point editor, art layers.

use super::*;

#[test]
fn dragging_in_the_viewport_paints_a_stroke_through_the_engine() {
    let mut h = Harness::new();
    assert_eq!(h.painted(), None);
    h.drag();
    assert_eq!(h.app.error, None);
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"));
    // 400 screen points are 400 / zoom scene units, and the drawing has 2 pixels per unit.
    let (width, height) = h.painted().expect("a drawing was made and painted");
    let brush = &h.app.brushes.in_hand.raster.brush;
    let (length, size) = (400.0 / h.app.viewport.view.zoom * 2.0, across(brush.size * 2.0, brush.hardness));
    assert!((width as f32 - (length + size)).abs() < 4.0, "{width} wide for a {length} pixel drag with a {size} pixel brush");
    assert!((height as f32 - size).abs() < 3.0, "{height} high for a {size} pixel brush");

    // The eraser tool takes it away again, as its own undo step.
    (h.app.tools.tool, h.app.brushes.in_hand.raster.brush.size) = (Tool::Eraser, 40.0);
    h.drag();
    assert_eq!(h.app.session.history().undo_label(), Some("Eraser Stroke"));
    assert_eq!(h.painted(), Some((0, 0)));
    h.app.session.undo();
    assert_eq!(h.painted().map(|(w, _)| w), Some(width));
}

#[test]
fn the_pen_draws_on_the_art_layer_in_hand() {
    let mut h = Harness::new();
    let painted = |h: &Harness, art| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0)?.drawing;
        let surface = &as_swatches(h, &drawing.layer(art)?.content);
        Some(surface.bounds().width())
    };
    // Harmony's key: L switches between the line art and the colour art.
    press(&mut h, Modifiers::NONE, Key::L);
    assert_eq!(h.app.tools.art, ArtLayerKind::ColourArt);
    h.drag();
    assert_eq!(h.app.error, None);
    let width = painted(&h, ArtLayerKind::ColourArt).expect("a drawing was made");
    assert!(width > 0, "the stroke is on the colour art");
    assert_eq!(painted(&h, ArtLayerKind::LineArt), Some(0), "and the line art is left alone");

    // Both art layers of the drawing are shown; or, when asked, the one in hand alone.
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, ArtLayerKind::ALL);
    run(&mut h, "view.oneArtLayer");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, [ArtLayerKind::ColourArt]);
    // Another art layer taken in hand is the one shown alone, as the viewer's Art Layers
    // part has it.
    press(&mut h, Modifiers::NONE, Key::L);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, [ArtLayerKind::LineArt]);
    // Only the drawing in hand: with another layer in hand, this one is shown whole, unless
    // it is asked of all of them.
    let drawn_on = h.app.layer;
    run(&mut h, "layer.new");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, ArtLayerKind::ALL);
    h.app.display.shown_art_all = true;
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, [ArtLayerKind::LineArt]);
    h.app.session.undo();
    (h.app.display.shown_art_all, h.app.layer) = (false, drawn_on);
    h.frame(vec![]);
    run(&mut h, "view.oneArtLayer");
    assert_eq!(h.app.display.shown_art, None, "the View menu's switch goes back to all");

    // The Select tool, set to the art layer in hand, moves the fill and leaves the lines.
    press(&mut h, Modifiers::NONE, Key::K);
    (h.app.tools.swatch, h.app.tools.tool) = (SwatchId(3), Tool::Brush);
    h.app.tools.art = ArtLayerKind::LineArt;
    h.drag();
    let layer = h.app.layer.unwrap();
    let bounds = |h: &Harness, art| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        drawing.layer(art).map(|art| art.content.bounds())
    };
    let (lines, fills) = (bounds(&h, ArtLayerKind::LineArt).unwrap(), bounds(&h, ArtLayerKind::ColourArt).unwrap());
    (h.app.tools.tool, h.app.tools.art, h.app.tools.select_one) = (Tool::Select, ArtLayerKind::ColourArt, true);
    h.app.viewport.select(layer, 0, &json!([fills.x0, fills.y0, fills.x1, fills.y1]));
    let mut moved = h.app.selection().expect("a selection");
    assert_eq!((moved["artLayer"].clone(), moved["protect"].clone()), (json!("colourArt"), json!([])));
    moved["matrix"] = json!([1, 0, 0, 1, 0, 300]);
    h.app.run("drawing.transform", moved);
    assert_eq!(
        (bounds(&h, ArtLayerKind::LineArt), bounds(&h, ArtLayerKind::ColourArt).map(|at| at.y0), &h.app.error),
        (Some(lines), Some(fills.y0 + 300), &None)
    );
    h.app.session.undo();
    // Select All Art Layers, with the line art in hand: it and the colour art under it,
    // moved together; with Select All Visible Elements, every art layer, the pair aside.
    (h.app.tools.art, h.app.tools.select_one) = (ArtLayerKind::LineArt, false);
    h.app.viewport.select(layer, 0, &json!([fills.x0, fills.y0, fills.x1, fills.y1]));
    let mut both = h.app.selection().expect("a selection");
    assert_eq!(both["artLayer"], json!({ "down": "lineArt" }));
    both["matrix"] = json!([1, 0, 0, 1, 0, 300]);
    h.app.run("drawing.transform", both);
    assert_eq!(
        (bounds(&h, ArtLayerKind::LineArt).map(|at| at.y0), bounds(&h, ArtLayerKind::ColourArt).map(|at| at.y0), &h.app.error),
        (Some(lines.y0 + 300), Some(fills.y0 + 300), &None)
    );
    h.app.session.undo();
    h.app.tools.all_layers = true;
    assert_eq!(h.app.tools.selected_art(), iskra_model::ArtReach::All);
    (h.app.tools.all_layers, h.app.tools.select_one, h.app.viewport.selection) = (false, false, None);

    // The eraser takes from the art layer in hand only.
    run(&mut h, "art.lineArt");
    (h.app.tools.tool, h.app.brushes.in_hand.raster.brush.size) = (Tool::Eraser, 40.0);
    h.drag();
    assert_eq!(painted(&h, ArtLayerKind::ColourArt), Some(width), "erasing the lines leaves the fills");
    run(&mut h, "art.toggle");
    h.drag();
    assert_eq!(painted(&h, ArtLayerKind::ColourArt), Some(0));
}

#[test]
fn the_paint_bucket_fills_inside_lines_drawn_in_the_viewport() {
    let mut h = Harness::new();
    let colour = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0)?.drawing;
        let surface = &as_swatches(h, &drawing.layer(ArtLayerKind::ColourArt)?.content);
        Some((surface.bounds(), surface.swatches().into_iter().map(|swatch| swatch.0).collect::<Vec<_>>()))
    };
    let click = |h: &mut Harness, at: Pos2| {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![]);
    };
    // A box of four lines.
    let corners = [Pos2::new(300.0, 290.0), Pos2::new(700.0, 290.0), Pos2::new(700.0, 410.0), Pos2::new(300.0, 410.0), Pos2::new(300.0, 290.0)];
    for side in corners.windows(2) {
        h.drag_between(side[0], side[1]);
    }
    let lines = h.painted().expect("the lines");

    // Alt+I takes the bucket in Harmony's keys, and a swatch taken then is for it.
    press(&mut h, Modifiers { alt: true, ..Modifiers::NONE }, Key::I);
    assert_eq!(h.app.tools.tool, Tool::Fill);
    h.app.tools.swatch = iskra_model::SwatchId(3);
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Fill")));
    let (filled, swatches) = colour(&h).expect("colour art");
    assert_eq!(swatches, [3]);
    assert!(filled.width() > lines.0 / 2 && filled.width() < lines.0 && filled.height() < lines.1, "inside the lines: {filled:?} in {lines:?}");
    assert_eq!(h.painted(), Some(lines), "the lines are not touched");

    // Outside the box nothing closes the area: it is said, and nothing is filled.
    let steps = h.app.session.history().entries().len();
    click(&mut h, Pos2::new(500.0, 250.0));
    assert!(h.app.error.as_deref().is_some_and(|why| why.contains("don't close")), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().entries().len(), steps);

    // Unpaint takes the fill away again.
    h.app.tools.unpaint = true;
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Unpaint"));
    assert_eq!(colour(&h).map(|(bounds, _)| bounds.is_empty()), Some(true));
}

#[test]
fn the_bucket_fills_the_same_place_on_the_drawings_of_the_picked_frames() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    // A box on frame 0, and another drawing of a box on frame 3.
    h.app.brushes.in_hand.raster.brush.size = 6.0;
    run(&mut h, "tool.rectangle");
    h.drag_between(Pos2::new(350.0, 300.0), Pos2::new(450.0, 400.0));
    h.app.run("exposure.set", json!({ "layer": layer.0, "frame": 3, "length": 3, "drawing": null }));
    h.app.tools.frame = 3;
    h.frame(vec![]);
    h.drag_between(Pos2::new(350.0, 300.0), Pos2::new(450.0, 400.0));
    let filled = |h: &Harness, frame: u32| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(frame).expect("a drawing").drawing;
        drawing.layer(ArtLayerKind::ColourArt).is_some_and(|art| as_swatches(h, &art.content).swatches().contains(&SwatchId(3)))
    };
    let exposure = &h.app.session.project().shots[0].layers[0].exposure;
    assert!(exposure.at(0).is_some() && exposure.at(3).is_some() && exposure.at(0) != exposure.at(3), "two drawings");

    // From frame 0, with frames 0 to 3 picked on the layer's row: both are filled.
    run(&mut h, "tool.fill");
    (h.app.tools.swatch, h.app.tools.frame, h.app.tools.fill_on) = (SwatchId(3), 0, viewport::FillOn::Picked);
    h.app.timeline.frames = Some(timeline::Frames { layer, first: 0, last: 3 });
    h.frame(vec![]);
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(400.0, 350.0));
    assert_eq!((filled(&h, 0), filled(&h, 3), &h.app.error), (true, true, &None));
    // Picked on frame 0 alone, the other is left.
    h.app.session.undo();
    h.app.timeline.frames = Some(timeline::Frames { layer, first: 0, last: 0 });
    h.frame(vec![]);
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(400.0, 350.0));
    assert_eq!((filled(&h, 0), filled(&h, 3)), (true, false));
}

#[test]
fn the_bucket_dragged_fills_every_area_it_crosses_and_recolours_a_line() {
    let mut h = Harness::new();
    let swatches = |h: &Harness, art| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).expect("a drawing").drawing;
        let surface = &as_swatches(h, &drawing.layer(art).expect("the art layer").content);
        surface.swatches().into_iter().map(|swatch| swatch.0).collect::<Vec<_>>()
    };
    // Two boxes side by side, drawn with the Shape tool.
    h.app.brushes.in_hand.raster.brush.size = 6.0;
    run(&mut h, "tool.rectangle");
    h.drag_between(Pos2::new(350.0, 300.0), Pos2::new(450.0, 400.0));
    h.drag_between(Pos2::new(550.0, 300.0), Pos2::new(650.0, 400.0));
    let steps = h.app.session.history().entries().len();

    // Dragged from inside the one to inside the other, over the lines and the gap between:
    // both are filled red in one step, and nothing is said of the places that can't be.
    run(&mut h, "tool.fill");
    h.app.tools.swatch = SwatchId(3);
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(600.0, 350.0));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Fill"), &None));
    assert_eq!(swatches(&h, ArtLayerKind::ColourArt), [3]);
    let filled = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let surface = &as_swatches(h, &drawing.layer(ArtLayerKind::ColourArt).unwrap().content);
        surface.bounds().width()
    };
    let zoom = h.app.viewport.view.zoom;
    let density = h.app.session.project().settings.drawing_density as f32;
    assert!(filled(&h) as f32 > 250.0 / zoom * density, "from the first box to the second: {} pixels wide", filled(&h));

    // While it is dragged, what it has filled so far is seen: the first box, and then the
    // second as well; let go, the project has what was seen.
    h.app.session.undo();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(400.0, 350.0), Pos2::new(600.0, 350.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(5.0, 0.0))]);
    let first = as_swatches(&h, &h.app.viewport.fill_shown().expect("the drag's fills are shown"));
    assert!(first.swatches().contains(&SwatchId(3)) && (first.bounds().width() as f32) < 120.0 / zoom * density, "{:?}", first.bounds());
    for step in 1..=20 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 20.0))]);
    }
    let both = as_swatches(&h, &h.app.viewport.fill_shown().expect("still dragged"));
    assert!(both.bounds().width() as f32 > 250.0 / zoom * density, "{:?}", both.bounds());
    assert_eq!(swatches(&h, ArtLayerKind::ColourArt), Vec::<u16>::new(), "nothing is filled in the project yet");
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
    let project = &as_swatches(&h, &drawing.layer(ArtLayerKind::ColourArt).unwrap().content);
    assert!(project.bounds() == both.bounds() && h.app.viewport.fill_shown().is_none() && h.app.error.is_none());

    // On vector art, with Lines, a click on a box's line gives that box's line the swatch, and no other.
    let mut h = Harness::vector();
    h.app.brushes.in_hand.vector.brush.size = 6.0;
    run(&mut h, "tool.rectangle");
    h.drag_between(Pos2::new(350.0, 300.0), Pos2::new(450.0, 400.0));
    h.drag_between(Pos2::new(550.0, 300.0), Pos2::new(650.0, 400.0));
    run(&mut h, "tool.fill");
    (h.app.tools.fill_lines, h.app.tools.swatch) = (true, SwatchId(5));
    h.drag_between(Pos2::new(350.0, 350.0), Pos2::new(350.0, 350.0));
    assert_eq!((swatches(&h, ArtLayerKind::LineArt), h.app.session.history().undo_label(), &h.app.error), (vec![1, 5], Some("Recolour Line"), &None));
    // Beside every line there is nothing to recolour, and it is said.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 350.0));
    assert!(h.app.error.as_deref().is_some_and(|why| why.contains("no line")), "{:?}", h.app.error);
}

#[test]
fn overart_is_drawn_on_over_the_lines_taken_from_and_recoloured() {
    let mut h = Harness::vector();
    let swatches = |h: &Harness, kind: ArtLayerKind| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let art = &as_swatches(h, &drawing.layer(kind).unwrap().content);
        art.swatches().into_iter().map(|swatch| swatch.0).collect::<Vec<_>>()
    };
    // A red line, and a blue mark over it on the overart.
    (h.app.tools.swatch, h.app.brushes.in_hand.vector.brush.size) = (SwatchId(3), 8.0);
    h.drag();
    run(&mut h, "art.overart");
    assert_eq!(h.app.tools.art, ArtLayerKind::Overart);
    h.app.tools.swatch = SwatchId(5);
    h.drag_between(Pos2::new(450.0, 350.0), Pos2::new(550.0, 350.0));
    assert_eq!((swatches(&h, ArtLayerKind::LineArt), swatches(&h, ArtLayerKind::Overart)), (vec![3], vec![5]), "the lines are left alone");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, ArtLayerKind::ALL);
    // The Eyedropper takes what is seen on top: the mark over the line, and beside it the line.
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.tools.swatch, SwatchId(5));
    run(&mut h, "tool.eyedropper");
    click(&mut h, Pos2::new(650.0, 350.0));
    assert_eq!(h.app.tools.swatch, SwatchId(3));
    // The bucket, with the overart in hand, recolours its mark and not the line.
    (h.app.tools.tool, h.app.tools.swatch) = (Tool::Fill, SwatchId(1));
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((swatches(&h, ArtLayerKind::LineArt), swatches(&h, ArtLayerKind::Overart), &h.app.error), (vec![3], vec![1], &None));
    // Shown alone, it is the one art layer drawn.
    run(&mut h, "view.overartAlone");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, [ArtLayerKind::Overart]);
}

#[test]
fn the_shape_tool_drags_out_a_shape_drawn_with_the_brush() {
    let mut h = Harness::new();
    run(&mut h, "tool.rectangle");
    assert_eq!((h.app.tools.tool, h.app.tools.shape), (Tool::Shape, iskra_model::Shape::Rectangle));
    h.app.brushes.in_hand.raster.brush.size = 4.0;
    // 400 points across and 60 down: at two pixels a unit, a box of lines 8 pixels wide.
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(700.0, 360.0));
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Rectangle")));
    let (width, height) = h.painted().expect("a drawing was made for it");
    let (zoom, size) = (h.app.viewport.view.zoom, across(8.0, h.app.brushes.in_hand.raster.brush.hardness));
    assert!((width as f32 - (800.0 / zoom + size)).abs() < 3.0 && (height as f32 - (120.0 / zoom + size)).abs() < 3.0, "{width} by {height} at zoom {zoom}");
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let line = &as_swatches(&h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content);
    let (bounds, middle) = (line.bounds(), |b: iskra_model::Rect| ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2));
    assert_eq!(line.pixel(middle(bounds).0, middle(bounds).1).coverage, 0, "its sides alone");
    assert!(line.pixel(bounds.x0 + 4, middle(bounds).1).coverage > 0 && line.pixel(middle(bounds).0, bounds.y1 - 5).coverage > 0);

    // A press that goes nowhere draws nothing; a swatch taken stays with the tool.
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(500.0, 330.0), Pos2::new(500.0, 330.0));
    assert_eq!(h.app.session.history().entries().len(), steps);
    h.app.take_swatch(SwatchId(3));
    run(&mut h, "tool.ellipse");
    h.drag_between(Pos2::new(400.0, 310.0), Pos2::new(600.0, 350.0));
    assert_eq!((h.app.tools.tool, h.app.session.history().undo_label()), (Tool::Shape, Some("Ellipse")));
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let swatches = as_swatches(&h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content).swatches();
    assert!([1, 3].iter().all(|swatch| swatches.contains(&SwatchId(*swatch))), "{swatches:?}");
}

#[test]
fn the_bucket_fills_between_vector_lines_on_vector_colour_art() {
    let mut h = Harness::new();
    // A vector layer: its colour art is vector art too.
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    let corners = [Pos2::new(400.0, 250.0), Pos2::new(600.0, 250.0), Pos2::new(600.0, 450.0), Pos2::new(400.0, 450.0)];
    for side in 0..4 {
        h.drag_between(corners[side], corners[(side + 1) % 4]);
    }
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Vector Stroke"), &None));
    h.app.tools.tool = Tool::Fill;
    h.app.tools.swatch = SwatchId(4);
    // While it is dragged, what it fills is seen before it is let go.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let shows = |h: &Harness, swatch: SwatchId| h.app.viewport.fill_shown().is_some_and(|art| as_swatches(h, &art).swatches().contains(&swatch));
    let held = |h: &mut Harness, at: Pos2| {
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(at, true)]);
        h.frame(vec![Event::PointerMoved(at + egui::vec2(10.0, 0.0))]);
        h.frame(vec![Event::PointerMoved(at + egui::vec2(20.0, 0.0))]);
    };
    held(&mut h, Pos2::new(500.0, 350.0));
    assert!(shows(&h, SwatchId(4)) && h.app.session.history().undo_label() == Some("Vector Stroke"), "seen, not yet filled");
    h.frame(vec![button(Pos2::new(520.0, 350.0), false)]);
    h.frame(vec![]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Fill"), &None));
    let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
    let ArtContent::Vector(colour) = &drawing.layer(ArtLayerKind::ColourArt).unwrap().content else { panic!("vector colour art") };
    assert!(matches!(colour.shapes(), [shape] if shape.swatch == SwatchId(4) && matches!(shape.kind, iskra_model::ShapeKind::Fill(_))));
    // On the lines, the line it goes over is seen in the swatch.
    (h.app.tools.fill_lines, h.app.tools.swatch) = (true, SwatchId(5));
    held(&mut h, Pos2::new(390.0, 350.0));
    assert!(shows(&h, SwatchId(5)), "the line recoloured while dragged");
    h.frame(vec![button(Pos2::new(410.0, 350.0), false)]);
    h.frame(vec![]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Recolour Line"), &None));
}

#[test]
fn the_point_editor_adds_a_point_on_a_line_drags_it_and_deletes_it() {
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
    let points = |h: &Harness| iskra_drawing::points::points(&stroke(h).path).into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(points(&h).len(), 2, "a straight line of two points");
    run(&mut h, "tool.points");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // A click on the line shows its points; another on it, between them, puts one there.
    click(&mut h, Pos2::new(500.0, 350.0));
    assert!(h.app.viewport.points.shown.is_some(), "its points are shown");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, points(&h).len()), (Some("Edit Points"), &None, 3));
    let shape = h.app.viewport.points.shown.as_ref().unwrap().shapes[0];
    assert_eq!((h.app.viewport.points.picked.clone(), stroke(&h).widths.len()), (vec![(shape, 1)], 3), "the new point is picked, with a width");
    // Dragged down, the line bends there: seen bending while it is dragged, one step after.
    let before = points(&h)[1];
    let steps = h.app.session.history().entries().len();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(Pos2::new(500.0, 350.0))]);
    h.frame(vec![button(Pos2::new(500.0, 350.0), true)]);
    for y in [360.0, 380.0, 400.0] {
        h.frame(vec![Event::PointerMoved(Pos2::new(500.0, y))]);
    }
    let layer = h.app.layer.unwrap();
    let (_, live) = h.app.viewport.points.live(layer, 0).expect("the line as it is dragged");
    let was = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.layer(ArtLayerKind::LineArt).unwrap().content.bounds();
    assert!(live.raster().bounds().y1 > was.y1 + 10, "{:?} below {was:?}", live.raster().bounds());
    assert_eq!(h.app.session.history().entries().len(), steps, "nothing changed yet");
    h.frame(vec![button(Pos2::new(500.0, 400.0), false)]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.points.live(layer, 0).is_none() && h.app.session.history().entries().len() == steps + 1);
    let after = points(&h)[1];
    assert!(after.y > before.y + 10.0 && (after.x - before.x).abs() < 1.0, "{before:?} to {after:?}");
    // Made smooth, the point has handles. With another point picked, they are still shown,
    // and one dragged reshapes the line about it, which stays where it is.
    let layer = h.app.session.project().shots[0].layers[0].clone();
    let (command, params) = h.app.viewport.points.smooth(&layer, 0, ArtLayerKind::LineArt, true).unwrap();
    h.app.run(command, params);
    h.app.viewport.points.picked = vec![(shape, 0)];
    h.frame(vec![]);
    let handle = h.app.viewport.points.drawn_handles.iter().find(|(point, _)| point.1 == 1).map(|(_, at)| *at).expect("the handles of a point not picked");
    let path = |h: &Harness| stroke(h).path.clone();
    let (was, point) = (path(&h), points(&h)[1]);
    h.drag_between(handle, handle + egui::vec2(0.0, 30.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Edit Points"), &None));
    assert!(path(&h) != was && points(&h)[1] == point, "the line reshaped about its point");
    h.app.viewport.points.picked_handles_only = true;
    h.frame(vec![]);
    assert!(h.app.viewport.points.drawn_handles.iter().all(|(point, _)| point.1 == 0), "only the picked point's");
    // The picked point's diamond, dragged out, widens the stroke there.
    h.app.viewport.points.picked = vec![(shape, 1)];
    h.frame(vec![]);
    let diamond = h.app.viewport.points.drawn_diamonds.iter().find(|(point, _)| point.1 == 1).map(|(_, at)| *at).expect("the width's diamond");
    let wide = stroke(&h).widths[1];
    h.drag_between(diamond, diamond + egui::vec2(0.0, 20.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Edit Points"), &None));
    assert!(stroke(&h).widths[1] > wide + 20.0 && stroke(&h).widths[0] == wide, "{wide} to {:?}", stroke(&h).widths);
    // Its width set, then Delete takes it away.
    let (command, params) = h.app.viewport.points.set_width(&layer, 0, ArtLayerKind::LineArt, 20.0).unwrap();
    h.app.run(command, params);
    assert_eq!(stroke(&h).widths[1], 20.0);
    // Shift-dragged left, the diamond makes the stroke fainter there; with Alt and Shift
    // dragged right, its colour drifts (the user's of 2026-11-04). The bar's fields set them.
    let drag = |h: &mut Harness, from: Pos2, to: Pos2, modifiers: Modifiers| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
        }
        h.frame(vec![button(to, false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        h.frame(vec![]);
    };
    h.frame(vec![]);
    let diamond = h.app.viewport.points.drawn_diamonds.iter().find(|(point, _)| point.1 == 1).map(|(_, at)| *at).expect("the diamond");
    drag(&mut h, diamond, diamond - egui::vec2(100.0, 0.0), Modifiers::SHIFT);
    assert_eq!(&h.app.error, &None);
    assert!(stroke(&h).widths[1] == 20.0 && (stroke(&h).opacities[1] - 0.5).abs() < 0.02 && stroke(&h).opacities[0] == 1.0, "{:?}", stroke(&h).opacities);
    drag(&mut h, diamond, diamond + egui::vec2(60.0, 0.0), Modifiers::SHIFT | Modifiers::ALT);
    assert!((stroke(&h).drifts[1] - 0.3).abs() < 0.02 && stroke(&h).drifts[0] == 0.0, "{:?}", stroke(&h).drifts);
    let layer = h.app.session.project().shots[0].layers[0].clone();
    let points_now = &h.app.viewport.points;
    assert!((points_now.value(&layer, 0, ArtLayerKind::LineArt, 1).unwrap() - 0.5).abs() < 0.02);
    let (command, params) = points_now.set_value(&layer, 0, ArtLayerKind::LineArt, 1, 1.0).unwrap();
    h.app.run(command, params);
    assert!(stroke(&h).opacities.is_empty(), "opaque all along again");
    run(&mut h, "edit.delete");
    assert_eq!((points(&h).len(), &h.app.error), (2, &None));
    // A line keeps two points: Delete then says why.
    h.app.viewport.points.picked = vec![(shape, 0)];
    run(&mut h, "edit.delete");
    assert!(h.app.error.is_some() && points(&h).len() == 2);
}

#[test]
fn a_vector_fill_follows_a_line_dragged_with_the_point_editor() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // Four lines by hand, crossing at the corners.
    let corners = [
        Pos2::new(395.0, 250.0),
        Pos2::new(605.0, 250.0),
        Pos2::new(600.0, 245.0),
        Pos2::new(600.0, 455.0),
        Pos2::new(605.0, 450.0),
        Pos2::new(395.0, 450.0),
        Pos2::new(400.0, 455.0),
        Pos2::new(400.0, 245.0),
    ];
    for side in corners.chunks(2) {
        h.drag_between(side[0], side[1]);
    }
    // The bucket: on a vector layer the fills are vector art.
    h.app.tools.tool = Tool::Fill;
    assert!(h.app.art_is_vector(ArtLayerKind::ColourArt));
    h.app.tools.swatch = SwatchId(4);
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Fill"), &None));
    let fill = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(colour) = &drawing.layer(ArtLayerKind::ColourArt).unwrap().content else { panic!("vector colour art") };
        let iskra_model::ShapeKind::Fill(fill) = &colour.shapes()[0].kind else { panic!("a fill") };
        (fill.open, fill.bound_by.len(), iskra_model::kurbo::Shape::bounding_box(&fill.outline))
    };
    let (open, bounds, before) = fill(&h);
    assert!(!open && bounds == 4, "bound by the four lines: open {open}, {bounds} bounds, {before:?}");
    // A point put in the middle of the right side with the point editor, and dragged out:
    // the side bulges, and the fill goes with it.
    run(&mut h, "tool.points");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    click(&mut h, Pos2::new(600.0, 350.0));
    assert!(h.app.viewport.points.shown.is_some(), "the right side's points are shown");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    click(&mut h, Pos2::new(600.0, 350.0));
    h.drag_between(Pos2::new(600.0, 350.0), Pos2::new(660.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Edit Points"), &None));
    let (open, _, after) = fill(&h);
    assert!(!open && after.x1 > before.x1 + 100.0, "the fill followed: {before:?} to {after:?}");
    // Its end dragged clear of the bottom line, the lines no longer close round the fill:
    // it stays as it was, marked open.
    h.drag_between(Pos2::new(600.0, 455.0), Pos2::new(700.0, 455.0));
    let (open, _, kept) = fill(&h);
    assert!(open && kept == after, "kept as it was, open");
}

#[test]
fn a_new_layer_is_bitmap_or_vector_and_new_layer_takes_the_kind_in_hand() {
    let mut h = Harness::new();
    let kind = |h: &Harness| h.app.layer.and_then(|id| h.app.shot()?.layer(id).map(|layer| layer.is_vector()));
    run(&mut h, "layer.newVector");
    assert_eq!((kind(&h), &h.app.error), (Some(true), &None));
    run(&mut h, "layer.new");
    assert_eq!(kind(&h), Some(true), "of the kind of the layer in hand");
    run(&mut h, "layer.newBitmap");
    assert_eq!(kind(&h), Some(false));
    run(&mut h, "layer.new");
    assert_eq!(kind(&h), Some(false));
    // Its row on the timeline says which it is.
    run(&mut h, "panel.timeline");
    h.frame(vec![]);
    h.frame(vec![]);
    let icons: Vec<&str> = h.app.timeline.row_icons.iter().map(|(_, icon)| *icon).collect();
    assert!(icons.contains(&"layer-vector") && icons.contains(&"layer-bitmap"), "{icons:?}");
    // A text layer too, and *New Layer* with one in hand makes another.
    run(&mut h, "layer.newText");
    let text = |h: &Harness| h.app.layer.and_then(|id| h.app.shot()?.layer(id).map(|layer| layer.text));
    assert_eq!(text(&h), Some(true));
    run(&mut h, "layer.new");
    assert_eq!(text(&h), Some(true));
    run(&mut h, "layer.newBitmap");
    // The switch makes the whole layer vector, and the brush draws vector strokes on both.
    run(&mut h, "art.vector");
    assert_eq!(kind(&h), Some(true));
    assert_eq!(h.app.brush_kind(), iskra_drawing::BrushKind::Vector);
    run(&mut h, "art.colourArt");
    assert_eq!(h.app.brush_kind(), iskra_drawing::BrushKind::Vector);
}

#[test]
fn the_art_layer_in_hand_is_made_vector_art_and_its_pixels_traced() {
    let mut h = Harness::new();
    let vector = |h: &Harness| h.app.session.project().shots[0].layers[0].vector.clone();
    run(&mut h, "art.vector");
    assert_eq!((h.app.vector_art(), vector(&h), &h.app.error), (true, ArtLayerKind::ALL.to_vec(), &None), "the whole layer");
    assert_eq!(h.app.session.history().undo_label(), Some("Change Art Layer Kind"));
    // The brush draws a vector stroke on it, made into a drawing in the empty cell.
    h.drag();
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Vector Stroke"), &None));
    let shapes = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().to_vec()
    };
    use iskra_model::kurbo::ParamCurve;
    let iskra_model::ShapeKind::Stroke(stroke) = &shapes(&h)[0].kind else { panic!("a stroke") };
    let ends = (stroke.path.segments().next().unwrap().start(), stroke.path.segments().last().unwrap().end());
    assert!(ends.1.x - ends.0.x > 100.0 && (ends.1.y - ends.0.y).abs() < 1.0, "across, level: {ends:?}");
    // The eraser, dragged down across the stroke's middle, cuts it in two strokes.
    h.app.tools.tool = Tool::Eraser;
    h.app.brushes.in_hand.vector.brush.size = 30.0;
    h.drag_between(Pos2::new(500.0, 250.0), Pos2::new(500.0, 450.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Eraser Stroke"), &None));
    let cut = shapes(&h);
    assert!(cut.len() == 2 && cut.iter().all(|shape| matches!(shape.kind, iskra_model::ShapeKind::Stroke(_))), "{cut:?}");
    h.app.session.undo();
    h.app.tools.tool = Tool::Brush;
    // Made indexed, the stroke is kept as its pixels.
    run(&mut h, "art.vector");
    assert_eq!((h.app.vector_art(), vector(&h)), (false, vec![]));
    h.app.session.undo();
    h.app.session.undo();
    h.app.session.undo();
    assert!(h.app.session.project().shots[0].layers[0].drawings.is_empty(), "as it was");
    // Painted on, the Make Vector Layer window opens to say how its pixels are traced; traced,
    // the layer is vector art, its stroke shapes of its swatch.
    h.drag();
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"));
    run(&mut h, "art.vector");
    let trace = h.app.tracing.clone().expect("the window is open");
    assert!(!h.app.vector_art());
    // The window shows the drawing traced as its settings say, made on a thread; another
    // trace once they change.
    let traced = |h: &mut Harness| {
        for _ in 0..500 {
            h.frame(vec![]);
            if !h.app.trace_preview.busy() && h.app.trace_preview.shapes().is_some() {
                return h.app.trace_preview.shapes();
            }
            recorder::wait(5);
        }
        None
    };
    assert!(traced(&mut h).is_some_and(|shapes| shapes > 0));
    h.app.tracing = Some(iskra_drawing::Trace { lines: true, ..trace.clone() });
    h.frame(vec![]);
    assert!(h.app.trace_preview.busy(), "traced again for the new settings");
    assert!(traced(&mut h).is_some_and(|shapes| shapes > 0));
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"), "nothing changed yet");
    h.app.trace_with(&iskra_drawing::Trace { lines: true, ..trace });
    assert!(h.app.vector_art() && h.app.error.is_none() && h.app.tracing.is_none(), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Change Art Layer Kind"));
    // Made a bitmap layer again, all of it is pixels; Make Vector Layer traces all of it.
    run(&mut h, "drawing.makePixels");
    assert!(!h.app.has_vector_art());
    run(&mut h, "drawing.makeVector");
    let trace = h.app.tracing.clone().expect("the window is open");
    h.app.trace_with(&trace);
    assert_eq!((h.app.vector_art(), h.app.session.history().undo_label()), (true, Some("Change Art Layer Kind")));
}

#[test]
fn free_colour_art_is_drawn_on_in_the_viewport_in_the_shots_colours() {
    let mut h = Harness::new();
    let free = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0)?.drawing;
        let ArtContent::Rgba(surface) = &drawing.layer(ArtLayerKind::ColourArt)?.content else { return None };
        let (bounds, mut pixel) = (surface.content_bounds(), [[0u8; 4]]);
        let (x, y) = ((bounds.x0 + bounds.x1) / 2, (bounds.y0 + bounds.y1) / 2);
        surface.read_rgba8_into(iskra_model::Rect::new(x, y, x + 1, y + 1), &mut pixel);
        Some((bounds.width(), pixel[0]))
    };
    // The colour art of a new layer is free colour, and with the shot shown in a style
    // where red is violet the stroke is painted in the colour that is seen.
    run(&mut h, "art.colourArt");
    assert!(h.app.free_colour() && commands::command("art.freeColour").is_none(), "with no switch");
    run(&mut h, "palette.addStyle");
    let style = h.app.session.project().shots[0].styles.first().map(|style| style.0);
    h.app.run("palette.set", json!({ "swatch": 3, "style": style, "color": [60, 20, 90, 255] }));
    h.app.tools.swatch = SwatchId(3);
    h.drag();
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"));
    let (width, colour) = free(&h).expect("a free-colour drawing was made by the stroke");
    assert!(width > 100 && colour == [60, 20, 90, 255], "{width} wide, {colour:?}");
    assert_eq!(h.painted(), Some((0, 0)), "nothing on the line art");

    // A colour of its own, which is no swatch's, is painted over it; the Eyedropper then
    // finds that colour on the drawing, and gives the brush back with it in hand.
    h.app.tools.free = Some([10, 200, 150, 255]);
    h.drag();
    assert_eq!((free(&h).map(|(_, colour)| colour), &h.app.error), (Some([10, 200, 150, 255]), &None));
    h.app.tools.free = None;
    run(&mut h, "tool.eyedropper");
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 350.0));
    assert_eq!((h.app.tools.free, h.app.tools.tool, h.app.tools.swatch), (Some([10, 200, 150, 255]), Tool::Brush, SwatchId(3)));
    // A swatch that is taken is painted with again.
    h.app.take_swatch(SwatchId(3));
    assert_eq!(h.app.tools.free, None);

    // The bucket fills free colour: what is of one colour around the click, in the colour
    // in hand; and the Select tool lifts it, here moved down with the rest of the drawing.
    h.app.tools.free = Some([10, 200, 150, 255]);
    h.drag();
    (h.app.tools.tool, h.app.tools.free) = (Tool::Fill, Some([90, 30, 160, 255]));
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 350.0));
    assert_eq!((free(&h).map(|(_, colour)| colour), h.app.session.history().undo_label(), &h.app.error), (Some([90, 30, 160, 255]), Some("Fill"), &None));
    let layer = h.app.layer.unwrap();
    let before = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.bounds();
    h.app.tools.tool = Tool::Select;
    h.app.viewport.select(layer, 0, &json!([before.x0, before.y0, before.x1, before.y1]));
    let mut moved = h.app.selection().expect("a selection");
    moved["matrix"] = json!([1, 0, 0, 1, 0, 40]);
    h.app.run("drawing.transform", moved);
    let after = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.bounds();
    assert_eq!((after.y0, after.height(), &h.app.error), (before.y0 + 40, before.height(), &None));
    h.app.session.undo();
    (h.app.tools.tool, h.app.viewport.selection, h.app.tools.free) = (Tool::Brush, None, None);

    // The mixer brush: loaded with blue and dry, a stroke is blue; wet and not cleaned,
    // it goes on carrying what it picked up, which the window keeps, not the project.
    run(&mut h, "art.mixer");
    (h.app.tools.swatch, h.app.tools.mixing.wet, h.app.tools.mixing.load) = (SwatchId(5), 0.0, 1.0);
    h.app.brushes.in_hand.raster.brush.size = 30.0;
    let steps = h.app.session.history().entries().len();
    h.drag();
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len(), &h.app.error), (Some("Mixer Stroke"), steps + 1, &None));
    assert_eq!(free(&h).map(|(_, colour)| colour), Some([38, 110, 210, 255]));
    assert!(h.app.viewport.carries.reservoir.is_some() && h.app.viewport.carries.pickup.is_none());
    (h.app.tools.mixing.wet, h.app.tools.mixing.mix, h.app.tools.mixing.clean) = (1.0, 1.0, false);
    h.app.tools.free = Some([250, 240, 20, 255]);
    h.drag_between(Pos2::new(500.0, 300.0), Pos2::new(500.0, 400.0));
    let carried = h.app.viewport.carries.clone();
    assert!(carried.pickup.is_some_and(|picked| picked[2] > 0.1), "it picked the blue up: {carried:?}");
    h.app.session.undo();
    assert_eq!(h.app.viewport.carries, carried, "undo takes the paint off the drawing, not off the brush");
    h.app.session.undo();
    (h.app.tools.mixing.on, h.app.tools.free, h.app.tools.swatch) = (false, None, SwatchId(3));

    // A rectangle and the eraser work on it as on any art; the line art is free too.
    run(&mut h, "tool.rectangle");
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(700.0, 400.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Rectangle"), &None));
    run(&mut h, "art.lineArt");
    assert!(h.app.free_colour());
    run(&mut h, "art.colourArt");
    (h.app.tools.tool, h.app.brushes.in_hand.raster.brush.size) = (Tool::Eraser, 400.0);
    h.drag();
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(700.0, 400.0));
    assert_eq!(free(&h).map(|(width, _)| width), Some(0), "erased");
}

#[test]
fn what_works_on_swatches_alone_is_greyed_on_plain_colour_and_the_bucket_fills_between_its_lines() {
    let enabled = |h: &Harness, id: &str| (commands::command(id).unwrap().enabled)(&h.app);
    let mut h = Harness::new();
    h.drag();
    assert_eq!(h.app.swatch_only(), Some(PLAIN_COLOUR));
    assert!(!enabled(&h, "palette.protect") && !enabled(&h, "palette.select") && !h.app.follows_palette());
    // A box of plain-colour lines: with Lines on, the bucket fills between them all the
    // same, as it has no swatch to give a line.
    h.app.session.undo();
    let corners = [Pos2::new(300.0, 290.0), Pos2::new(700.0, 290.0), Pos2::new(700.0, 410.0), Pos2::new(300.0, 410.0), Pos2::new(300.0, 290.0)];
    for side in corners.windows(2) {
        h.drag_between(side[0], side[1]);
    }
    (h.app.tools.tool, h.app.tools.fill_lines, h.app.tools.free) = (Tool::Fill, true, Some([90, 30, 160, 255]));
    h.frame(vec![]);
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 350.0));
    assert_eq!((&h.app.error, h.app.session.history().undo_label()), (&None, Some("Fill")));
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let colour = drawing.layer(ArtLayerKind::ColourArt).unwrap().content.bounds();
    assert!(colour.width() > 0 && colour.width() < drawing.bounds().width(), "inside the lines: {colour:?}");

    // On vector art they work, and styles have what to recolour.
    let mut h = Harness::vector();
    h.drag();
    assert_eq!(h.app.swatch_only(), None);
    assert!(enabled(&h, "palette.protect") && enabled(&h, "palette.select") && h.app.follows_palette());
}

#[test]
fn a_shape_is_dragged_out_from_its_middle_and_filled() {
    let mut h = Harness::new();
    let pixel = |h: &Harness, at: Pos2| {
        // Where a point of the window is in the drawing: the view is fitted, not turned.
        let view = h.app.viewport.view;
        let [x, y] = view.to_scene(h.app.viewport.shown_in.expect("the viewport is shown").center(), at);
        let density = h.app.session.project().settings.drawing_density;
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).expect("a drawing").drawing;
        let surface = &as_swatches(h, &drawing.layer(ArtLayerKind::LineArt).expect("line art").content);
        let found = surface.pixel((x * density).floor() as i32, (y * density).floor() as i32);
        (found.swatch.0, found.coverage > 60000)
    };
    run(&mut h, "tool.rectangle");
    (h.app.tools.swatch, h.app.brushes.in_hand.raster.brush.size) = (SwatchId(3), 6.0);
    (h.app.tools.form.centred, h.app.tools.form.filled, h.app.tools.form.round) = (true, true, 40.0);
    // From the middle at (500, 350), out to (600, 400): its far corner is at (400, 300).
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(600.0, 400.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Rectangle"), &None));
    assert_eq!((pixel(&h, Pos2::new(500.0, 350.0)), pixel(&h, Pos2::new(410.0, 350.0))), ((3, true), (3, true)), "filled, to the left as far as to the right");
    assert_eq!((pixel(&h, Pos2::new(500.0, 302.0)), pixel(&h, Pos2::new(390.0, 350.0)).0), ((3, true), 0));
    assert_eq!(pixel(&h, Pos2::new(401.0, 301.0)).0, 0, "the corner is rounded off");
    // Not filled and from a corner, the middle stays as it is.
    h.app.session.undo();
    (h.app.tools.form.centred, h.app.tools.form.filled) = (false, false);
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(600.0, 400.0));
    assert_eq!((pixel(&h, Pos2::new(500.0, 350.0)).0, pixel(&h, Pos2::new(500.0, 300.0))), (0, (3, true)));
}

#[test]
fn a_polyline_is_clicked_out_corner_by_corner() {
    let mut h = Harness::new();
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
    run(&mut h, "tool.polyline");
    assert_eq!((h.app.tools.tool, h.app.tools.shape), (Tool::Shape, iskra_model::Shape::Polyline));
    (h.app.tools.swatch, h.app.brushes.in_hand.raster.brush.size) = (SwatchId(3), 6.0);
    let steps = h.app.session.history().entries().len();
    // Three corners: nothing is in the project until it is finished, by a click on the first.
    let corners = [Pos2::new(400.0, 400.0), Pos2::new(500.0, 300.0), Pos2::new(600.0, 400.0)];
    for corner in corners {
        click(&mut h, corner);
    }
    assert_eq!(h.app.session.history().entries().len(), steps);
    click(&mut h, corners[0]);
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Polyline"), &None));
    let (wide, tall) = h.painted().expect("the polyline is drawn");
    let zoom = h.app.viewport.view.zoom;
    let density = h.app.session.project().settings.drawing_density as f32;
    assert!((wide as f32 - 200.0 / zoom * density).abs() < 30.0 && (tall as f32 - 100.0 / zoom * density).abs() < 30.0, "{wide} by {tall}");
    // Closed, its base is drawn too: the middle of the way from the last corner to the first.
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.clone();
    let line = &as_swatches(&h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content);
    let bounds = line.bounds();
    assert!(line.pixel((bounds.x0 + bounds.x1) / 2, bounds.y1 - 6).coverage > 0, "the base");

    // Two corners and Escape: given up, and nothing is drawn.
    click(&mut h, Pos2::new(300.0, 200.0));
    click(&mut h, Pos2::new(350.0, 250.0));
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.frame(vec![]);
    assert_eq!((h.app.session.history().entries().len(), h.painted()), (steps + 1, Some((wide, tall))));

    // Three corners, the last taken back by Backspace, and Enter: an open line of the two,
    // whatever the keys do elsewhere.
    h.app.session.undo();
    click(&mut h, Pos2::new(300.0, 300.0));
    click(&mut h, Pos2::new(500.0, 300.0));
    click(&mut h, Pos2::new(500.0, 420.0));
    press(&mut h, Modifiers::NONE, Key::Backspace);
    assert!(h.app.session.history().undo_label() != Some("Polyline") && h.app.viewport.polyline_open());
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Polyline"), &None));
    let (across, down) = h.painted().expect("the line is drawn");
    assert!((across as f32 - 200.0 / zoom * density).abs() < 30.0 && down < 30, "level, without the corner taken back: {across} by {down}");
    assert!(h.app.playing.is_none() && !h.app.viewport.polyline_open());
    // Backspace on the one corner left gives the polyline up.
    click(&mut h, Pos2::new(300.0, 200.0));
    press(&mut h, Modifiers::NONE, Key::Backspace);
    assert!(!h.app.viewport.polyline_open());
}

#[test]
fn pen_pressure_sets_the_width_of_the_stroke() {
    let pen = |pressure| PenSample { pressure, tilt_x: 0.0, tilt_y: 0.0, rotation: 0.0, eraser: false };
    let height = |sample| {
        let mut h = Harness::new();
        h.app.brushes.in_hand.raster.brush.size = 30.0;
        h.app.stylus.feed.set(sample);
        h.drag();
        h.painted().expect("painted").1
    };
    let (light, heavy, mouse) = (height(Some(pen(0.25))), height(Some(pen(1.0))), height(None));
    assert!(heavy > light * 2, "a light pen stroke is thinner: {light} against {heavy}");
    assert_eq!(heavy, mouse, "a mouse draws at full pressure");
}

/// As the events of a slow frame come: moves before the press, and moves before the lift, in
/// the frame of each.
#[test]
fn a_stroke_is_what_the_pen_did_between_the_press_and_the_lift() {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let at = |x: f32| Pos2::new(x, 350.0);
    for vector in [false, true] {
        let mut h = Harness::new();
        if vector {
            let layer = h.app.layer.unwrap();
            h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
            h.app.brushes.in_hand.vector.brush.smoothing = 0.0;
        }
        let wide = |h: &Harness| h.painted().expect("painted").0 as f32 / (h.app.viewport.view.zoom.recip() * 2.0);
        h.frame(vec![Event::PointerMoved(at(300.0))]);
        // It hovers 100 on before it comes down, and draws 200 in this frame and the next.
        h.frame(vec![Event::PointerMoved(at(400.0)), button(at(400.0), true), Event::PointerMoved(at(500.0))]);
        h.frame(vec![Event::PointerMoved(at(600.0)), button(at(600.0), false), Event::PointerMoved(at(700.0))]);
        h.frame(vec![]);
        assert_eq!(h.app.error, None);
        assert!((200.0..225.0).contains(&wide(&h)), "vector {vector}: {} wide", wide(&h));
        h.app.session.undo();
        // Down and up within a frame it is a dot.
        let steps = h.app.session.history().current();
        h.frame(vec![Event::PointerMoved(at(450.0))]);
        h.frame(vec![button(at(450.0), true), button(at(450.0), false)]);
        h.frame(vec![]);
        assert_ne!(h.app.session.history().current(), steps, "vector {vector}: the tap is a stroke");
        assert!((1.0..25.0).contains(&wide(&h)), "vector {vector}: {} wide", wide(&h));
        h.app.session.undo();
        // And a quick stroke is whole.
        h.frame(vec![button(at(450.0), true), Event::PointerMoved(at(500.0)), Event::PointerMoved(at(550.0)), button(at(550.0), false)]);
        h.frame(vec![]);
        assert!((100.0..125.0).contains(&wide(&h)), "vector {vector}: {} wide", wide(&h));
    }
}

#[test]
fn a_smoothed_line_catches_up_while_the_pen_rests_if_it_is_to() {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let at = |x: f32| Pos2::new(x, 350.0);
    // How wide the line is, lifted after a rest of some frames, ending where it had come to; and
    // then drawn on from there.
    let wide = |catch_up: bool, frames: usize, on: bool| {
        let mut h = Harness::new();
        let brush = &mut h.app.brushes.in_hand.raster.brush;
        (brush.size, brush.pressure_size) = (10.0, false);
        (brush.smoothing.amount, brush.smoothing.catch_up, brush.smoothing.catch_up_on_end) = (0.9, catch_up, false);
        h.frame(vec![Event::PointerMoved(at(400.0))]);
        h.frame(vec![button(at(400.0), true)]);
        h.frame(vec![Event::PointerMoved(at(500.0)), Event::PointerMoved(at(600.0))]);
        (0..frames).for_each(|_| h.frame(vec![]));
        if on {
            h.frame(vec![Event::PointerMoved(at(601.0))]);
        }
        h.frame(vec![button(at(if on { 601.0 } else { 600.0 }), false)]);
        h.frame(vec![]);
        assert_eq!(h.app.error, None);
        h.painted().expect("painted").0 as f32 / (h.app.viewport.view.zoom.recip() * 2.0)
    };
    let (at_once, caught, stopped) = (wide(true, 0, false), wide(true, 90, false), wide(false, 90, false));
    assert!(at_once < 100.0 && caught > 190.0, "{at_once} at once, {caught} after a rest");
    assert!((stopped - at_once).abs() < 5.0, "{stopped}, not to catch up, for {at_once}");
    // The rest is no part of the way from there: the line does not jump to the pen after it.
    let on = wide(false, 90, true);
    assert!(on < stopped + 60.0, "{on} drawn on from {stopped}");
}

#[test]
fn each_point_of_a_frame_has_its_own_pressure() {
    let pen = |pressure| PenSample { pressure, tilt_x: 0.0, tilt_y: 0.0, rotation: 0.0, eraser: false };
    let mut h = Harness::new();
    let brush = &mut h.app.brushes.in_hand.raster.brush;
    (brush.size, brush.pressure_size, brush.smoothing.amount) = (60.0, true, 0.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let at = |x: f32| Pos2::new(x, 350.0);
    h.app.stylus.feed.set(Some(pen(0.1)));
    h.frame(vec![Event::PointerMoved(at(300.0))]);
    h.frame(vec![button(at(300.0), true)]);
    // Pressed harder and lighter again, all in one frame.
    for pressure in [0.1, 1.0, 0.1, 0.1] {
        h.app.stylus.feed.set(Some(pen(pressure)));
    }
    h.frame([400.0, 500.0, 600.0, 700.0].map(|x| Event::PointerMoved(at(x))).to_vec());
    h.frame(vec![button(at(700.0), false)]);
    h.frame(vec![]);
    let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
    let surface = &as_swatches(&h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content);
    let bounds = surface.bounds();
    let tall = |part: f64| {
        let x = bounds.x0 + (f64::from(bounds.width()) * part) as i32;
        (bounds.y0..bounds.y1).filter(|&y| surface.pixel(x, y).coverage > 0).count()
    };
    assert!(tall(0.5) > 3 * tall(0.1) && tall(0.5) > 3 * tall(0.9), "{} {} {}", tall(0.1), tall(0.5), tall(0.9));
}

#[test]
fn the_cutter_bucket_eyedropper_camera_and_bones_point_with_their_icons() {
    let mut h = Harness::new();
    h.drag();
    let over = viewport_center(&h);
    for (tool, icon) in [
        (Tool::Cutter, Some("scissors")),
        (Tool::Fill, Some("paint-bucket")),
        (Tool::Eyedropper, Some("eyedropper")),
        (Tool::Camera, Some("camera")),
        (Tool::Bones, Some("bones")),
        (Tool::Brush, None),
    ] {
        h.app.tools.tool = tool;
        h.frame(vec![Event::PointerMoved(over)]);
        h.frame(vec![]);
        assert_eq!(h.app.viewport.pointer_icon, icon, "{tool:?}");
        assert_eq!(h.cursor == egui::CursorIcon::None, icon.is_some(), "{tool:?}: the system's pointer is hidden");
    }
    // With Tool pointers off in Settings, the system's pointer is shown.
    h.app.prefs.tool_pointers = false;
    h.app.tools.tool = Tool::Cutter;
    h.frame(vec![Event::PointerMoved(over)]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.pointer_icon, None);
    assert_ne!(h.cursor, egui::CursorIcon::None);
    assert!(!IskraApp::new(Session::new()).options_bar, "the bar over the window is hidden");
}

#[test]
fn the_shape_tool_draws_vector_shapes_on_vector_art() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    let kinds = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).map(|d| d.drawing.clone());
        let Some(drawing) = drawing else { return String::new() };
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| if matches!(shape.kind, iskra_model::ShapeKind::Fill(_)) { 'f' } else { 's' }).collect::<String>()
    };
    // A star, filled: a fill under its line, drawn with the vector brush.
    run(&mut h, "tool.star");
    assert_eq!((h.app.tools.tool, h.app.tools.shape), (Tool::Shape, iskra_model::Shape::Star));
    h.app.tools.form.filled = true;
    h.frame(vec![]);
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(550.0, 420.0));
    assert_eq!((kinds(&h).as_str(), h.app.session.history().undo_label(), &h.app.error), ("fs", Some("Star"), &None));
    // With no line, its fill alone.
    h.app.tools.form.no_line = true;
    h.drag_between(Pos2::new(300.0, 200.0), Pos2::new(380.0, 260.0));
    assert_eq!(kinds(&h), "fsf");
    // A grid, its lines apart.
    run(&mut h, "tool.grid");
    (h.app.tools.form.rows, h.app.tools.form.columns) = (2, 2);
    h.frame(vec![]);
    h.drag_between(Pos2::new(420.0, 450.0), Pos2::new(560.0, 520.0));
    assert_eq!((kinds(&h).as_str(), h.app.session.history().undo_label()), ("fsfsss", Some("Grid")));
}

#[test]
fn the_brush_scatters_copies_of_a_shape_on_vector_art() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    let count = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).map(|d| d.drawing.clone());
        let Some(drawing) = drawing else { return 0 };
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().len()
    };
    h.app.tools.tool = Tool::Brush;
    h.app.tools.scatter = true;
    h.app.tools.scatter_with =
        iskra_drawing::Scatter { preset: iskra_drawing::ScatterPreset::Stars, min_size: 10.0, max_size: 20.0, spacing: 30.0, ..Default::default() };
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(600.0, 300.0));
    let stars = count(&h);
    assert!(stars >= 4 && h.app.session.history().undo_label() == Some("Scatter"), "{stars} stars, {:?}", h.app.error);
    // From the clipboard with nothing copied, it is refused and said.
    h.app.tools.scatter_with.preset = iskra_drawing::ScatterPreset::Clipboard;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 400.0), Pos2::new(600.0, 400.0));
    assert_eq!(count(&h), stars);
    assert!(h.app.error.as_deref().is_some_and(|said| said.contains("clipboard")), "{:?}", h.app.error);
}

#[test]
fn the_brush_draws_behind_and_repaints_as_its_bar_says() {
    use iskra_drawing::PaintMode;
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let first = h.app.tools.swatch;
    // The pixel of the line art at a place on screen.
    let at = |h: &Harness, pos: Pos2| {
        let shot = &h.app.session.project().shots[0];
        let of = shot.layer(layer).unwrap();
        let [x, y] = h.app.viewport.view.to_scene(viewport_center(h), pos);
        let (x, y) = (x * of.density, y * of.density);
        let drawing = of.drawing_at(0).unwrap().drawing.clone();
        let line = &as_swatches(h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content);
        line.pixel(x.floor() as i32, y.floor() as i32)
    };
    (h.app.tools.swatch, h.app.tools.paint_mode) = (SwatchId(4), PaintMode::Behind);
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(400.0, 400.0));
    // Where they cross the first line stays in front; above it the new one shows.
    assert_eq!((at(&h, Pos2::new(400.0, 350.0)).swatch, at(&h, Pos2::new(400.0, 320.0)).swatch), (first, SwatchId(4)));
    // Repainting across the line further on: it takes the swatch there, and the canvas
    // above it stays empty.
    (h.app.tools.swatch, h.app.tools.paint_mode) = (SwatchId(5), PaintMode::Repaint);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(600.0, 400.0));
    assert_eq!((at(&h, Pos2::new(600.0, 350.0)).swatch, at(&h, Pos2::new(600.0, 320.0)).coverage, &h.app.error), (SwatchId(5), 0, &None));
}

#[test]
fn on_plain_colour_the_brush_draws_behind_and_repaints_too() {
    use iskra_drawing::PaintMode;
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let at = |h: &Harness, pos: Pos2| {
        let of = h.app.session.project().shots[0].layer(layer).unwrap();
        let [x, y] = h.app.viewport.view.to_scene(viewport_center(h), pos);
        let (x, y) = ((x * of.density).floor() as i32, (y * of.density).floor() as i32);
        let drawing = of.drawing_at(0).unwrap().drawing.clone();
        let ArtContent::Rgba(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("plain colour") };
        let mut pixel = [[0u8; 4]];
        line.read_rgba8_into(iskra_model::Rect::new(x, y, x + 1, y + 1), &mut pixel);
        pixel[0]
    };
    let (crossed, repainted) = (Pos2::new(400.0, 350.0), Pos2::new(600.0, 350.0));
    let line = at(&h, crossed);
    assert_eq!((line[3], at(&h, repainted)), (255, line), "the first line runs through both");
    (h.app.tools.swatch, h.app.tools.paint_mode) = (SwatchId(4), PaintMode::Behind);
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(400.0, 400.0));
    let above = at(&h, Pos2::new(400.0, 320.0));
    assert!(at(&h, crossed) == line && above[3] == 255 && above != line, "the first line stays in front: {above:?}");
    (h.app.tools.swatch, h.app.tools.paint_mode) = (SwatchId(5), PaintMode::Repaint);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(600.0, 400.0));
    let now = at(&h, repainted);
    assert!(now[3] == 255 && now != line, "repainted: {now:?}");
    assert_eq!((at(&h, Pos2::new(600.0, 320.0)), &h.app.error), ([0; 4], &None), "the canvas above stays empty");
}

#[test]
fn auto_flatten_merges_a_vector_stroke_with_those_of_its_swatch() {
    use iskra_model::ShapeKind;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    let kinds = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| (shape.swatch, matches!(shape.kind, ShapeKind::Fill(_)))).collect::<Vec<_>>()
    };
    h.drag();
    h.app.tools.auto_flatten = true;
    h.frame(vec![]);
    // Across the line, of its swatch: one shape with it. Of another swatch: apart.
    let first = h.app.tools.swatch;
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(400.0, 400.0));
    assert_eq!(kinds(&h), vec![(first, true)]);
    h.app.tools.swatch = SwatchId(4);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(600.0, 400.0));
    assert_eq!((kinds(&h), &h.app.error), (vec![(first, true), (SwatchId(4), false)], &None));
}

#[test]
fn the_brush_set_to_surface_leaves_areas_merged_by_swatch() {
    use iskra_model::ShapeKind;
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    let kinds = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| (shape.swatch, matches!(shape.kind, ShapeKind::Fill(_)))).collect::<Vec<_>>()
    };
    h.app.tools.surface = true;
    h.frame(vec![]);
    // A stroke alone is a surface; one across it of its swatch is one with it; another's
    // lies on top, apart.
    let first = h.app.tools.swatch;
    h.drag();
    assert_eq!(kinds(&h), vec![(first, true)]);
    h.drag_between(Pos2::new(400.0, 300.0), Pos2::new(400.0, 400.0));
    assert_eq!(kinds(&h), vec![(first, true)]);
    h.app.tools.swatch = SwatchId(4);
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(600.0, 400.0));
    assert_eq!((kinds(&h), &h.app.error), (vec![(first, true), (SwatchId(4), true)], &None));
    // Kept for the next start.
    assert!(h.app.prefs.brush_surface);
    // Set back to the pencil, a stroke is a line again.
    h.app.tools.surface = false;
    h.drag_between(Pos2::new(700.0, 300.0), Pos2::new(700.0, 400.0));
    assert_eq!(kinds(&h).last(), Some(&(SwatchId(4), false)));
}

#[test]
fn the_right_button_held_with_the_brush_erases() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let middle = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let bounds = drawing.bounds();
        let line = &as_swatches(h, &drawing.layer(ArtLayerKind::LineArt).unwrap().content);
        (line.pixel((bounds.x0 + bounds.x1) / 2, (bounds.y0 + bounds.y1) / 2).coverage, bounds)
    };
    let (painted, bounds) = middle(&h);
    assert!(painted > 0);
    // Down across the middle with the right button: it is erased there, and the line is
    // as long as it was.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(500.0, 300.0), Pos2::new(500.0, 400.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    let (erased, after) = middle(&h);
    assert_eq!((erased, after.x0, after.x1, h.app.tools.tool, &h.app.error), (0, bounds.x0, bounds.x1, Tool::Brush, &None));
}

#[test]
fn layers_and_drawings_are_added_in_the_layers_panel() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(2);
    run(&mut h, "page.storyboard");
    let shot = h.app.session.project().shots[0].clone();
    let ctx = h.ctx.clone();
    // What the panel's buttons ask for, carried out by the app.
    h.app.item_actions(&ctx, vec![items::Action::Run("layer.new", json!({ "shot": shot.id.0 }))]);
    let project = h.app.session.project().clone();
    let [new, old] = &project.shots[0].layers[..] else { panic!("two layers") };
    assert_eq!((new.role, old.role, h.app.layer), (iskra_model::Role::Board, iskra_model::Role::Animation, Some(new.id)), "a new layer is the one drawn on");
    h.app.item_actions(&ctx, vec![items::Action::Seek(4), items::Action::Run("drawing.newDrawing", json!({ "layer": new.id.0, "frame": 4 }))]);
    h.frame(vec![]);
    let runs = h.app.session.project().shots[0].layers[0].exposure.runs().iter().map(|r| (r.start, r.len)).collect::<Vec<_>>();
    assert_eq!(runs, [(4, 2)], "at the playhead, held as the user's setting says");
    h.app.item_actions(&ctx, vec![items::Action::SelectLayer(old.id)]);
    h.frame(vec![]);
    assert_eq!(h.app.layer, Some(old.id));
    // The panel itself draws, with the shot's layers in it.
    assert!(h.app.dock_drawn.1.iter().any(|g| g.showing() == Some(Panel::Layers)));
}

#[test]
fn a_value_dragged_in_the_properties_panel_is_one_step() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    run(&mut h, "peg.new");
    let peg = h.app.peg.expect("a new peg is selected");
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    let field = *h.app.properties.drawn.fields.first().expect("the panel shows the peg's transform");
    h.drag_between(field.center(), field.center() + egui::vec2(60.0, 0.0));
    let moved = peg_transform(&h, peg);
    assert!(moved.position[0] > 20.0 && moved.position[1] == 0.0, "the first field is the position across: {moved:?}");
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("Move Peg"), steps + 1));
    assert_eq!((h.app.properties.peg_edit, &h.app.error), (None, &None));

    // Deleting the peg, or undoing it away, leaves nothing selected.
    run(&mut h, "peg.delete");
    assert!(h.app.peg.is_none() && h.app.session.project().shots[0].pegs.is_empty());
    h.app.session.undo();
    h.app.peg = Some(peg);
    h.app.session.undo();
    h.app.session.undo();
    h.frame(vec![]);
    assert_eq!(h.app.peg, None);
}

#[test]
fn a_drawings_art_layers_are_switched_off_in_properties() {
    let mut h = Harness::new();
    press(&mut h, Modifiers::NONE, Key::L);
    h.drag();
    h.app.open_panel(Panel::Properties);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, ArtLayerKind::ALL);
    let switch = |h: &Harness, kind| h.app.properties.drawn.art_switches.iter().find(|(k, _)| *k == kind).expect("Properties has the switch").1;
    // The colour art switched off is not drawn, and is one step.
    let at = switch(&h, ArtLayerKind::ColourArt).center();
    click(&mut h, at);
    let layer = h.app.layer.and_then(|id| h.app.session.project().layer(id)).unwrap();
    assert_eq!((layer.art_off.as_slice(), h.app.session.history().undo_label()), (&[ArtLayerKind::ColourArt][..], Some("Show Art Layer")));
    assert_eq!(h.app.viewport.painted_art, [ArtLayerKind::LineArt, ArtLayerKind::Overart]);
    let at = switch(&h, ArtLayerKind::LineArt).center();
    click(&mut h, at);
    let at = switch(&h, ArtLayerKind::Overart).center();
    click(&mut h, at);
    assert!(h.app.viewport.painted_art.is_empty());
    // The pen leaves an art layer that is switched off as it is, and says why.
    assert!(h.app.viewport.input.locked.is_some_and(|why| why.contains("colour art is switched off")), "{:?}", h.app.viewport.input.locked);
    let steps = h.app.session.history().undo_label().map(str::to_string);
    h.drag();
    assert_eq!(h.app.session.history().undo_label(), steps.as_deref(), "no stroke");
    for _ in 0..3 {
        h.app.session.undo();
    }
    h.frame(vec![]);
    assert_eq!(h.app.viewport.painted_art, ArtLayerKind::ALL);
}
