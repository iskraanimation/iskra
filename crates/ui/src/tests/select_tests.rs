//! The Select tool and the Cutter.

use super::*;

#[test]
fn a_box_over_vector_lines_has_its_handles_round_the_lines_it_takes() {
    use iskra_model::kurbo::Shape as _;
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // A level line, and an upright one beside its middle that the box does not reach.
    h.drag();
    h.drag_between(Pos2::new(600.0, 300.0), Pos2::new(600.0, 400.0));
    let art = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.clone()
    };
    h.app.tools.tool = Tool::Select;
    h.frame(vec![]);
    h.drag_between(Pos2::new(480.0, 335.0), Pos2::new(520.0, 365.0));
    let selection = h.app.viewport.selection.clone().expect("a selection");
    let level = art(&h).shapes()[0].kind.area().bounding_box();
    // The handles round the whole level line, much wider than the box drawn.
    let rect = selection.rect;
    assert!(f64::from(rect.x0) <= level.x0 + 1.0 && f64::from(rect.x1) >= level.x1 - 1.0, "{rect:?} round {level:?}");
    // What it takes is still what the box touched: the level line, not the upright one
    // inside the handles.
    let taken = art(&h).extract_picked(&selection.picked(&[]));
    assert_eq!(taken.shapes().iter().map(|shape| shape.id.0).collect::<Vec<_>>(), [1]);
}

#[test]
fn the_select_tool_moves_a_whole_vector_stroke_from_a_box_over_its_middle() {
    use iskra_model::kurbo::Shape as _;
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.drag();
    let stroke = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().to_vec()
    };
    let before = stroke(&h)[0].kind.area().bounding_box();
    let middle = ((before.x0 + before.x1) / 2.0) as i64;
    let mid_y = ((before.y0 + before.y1) / 2.0) as i64;
    // A box over the middle of the line only, moved down by 40.
    let layer = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Select;
    h.app.viewport.select(layer, 0, &json!([middle - 10, mid_y - 10, middle + 10, mid_y + 10]));
    let mut moved = h.app.selection().expect("a selection");
    moved["matrix"] = json!([1, 0, 0, 1, 0, 40]);
    h.app.run("drawing.transform", moved);
    let after = stroke(&h);
    let reach = after[0].kind.area().bounding_box();
    assert_eq!((after.len(), after[0].id, &h.app.error), (1, iskra_model::ShapeId(1), &None));
    assert!((reach.x0 - before.x0).abs() < 1e-6 && (reach.y0 - before.y0 - 40.0).abs() < 1e-6, "the whole line, down: {before:?} to {reach:?}");
}

#[test]
fn the_point_editor_picks_strokes_and_points_of_several_lines_by_a_box_and_a_lasso() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // Two lines, one over the other, and a third far below.
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    h.drag_between(Pos2::new(300.0, 330.0), Pos2::new(700.0, 330.0));
    h.drag_between(Pos2::new(300.0, 430.0), Pos2::new(700.0, 430.0));
    let lines = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes()
            .iter()
            .map(|shape| match &shape.kind {
                iskra_model::ShapeKind::Stroke(stroke) => iskra_drawing::points::points(&stroke.path).into_iter().flatten().collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect::<Vec<_>>()
    };
    let ids = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| shape.id).collect::<Vec<_>>()
    };
    run(&mut h, "tool.points");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    // Strokes, by a box across the middle of the first two: both shown, none of their points picked.
    h.app.viewport.points.picks_strokes = true;
    h.drag_between(Pos2::new(450.0, 230.0), Pos2::new(550.0, 350.0));
    let shown = |h: &Harness| h.app.viewport.points.shown.as_ref().map_or(Vec::new(), |shown| shown.shapes.clone());
    let all = ids(&h);
    assert_eq!((shown(&h), h.app.viewport.points.picked.len()), (all[..2].to_vec(), 0));
    // Points, by a lasso round the left ends of both: picked, and dragged up together.
    (h.app.viewport.points.picks_strokes, h.app.viewport.points.lasso) = (false, true);
    let way = [Pos2::new(250.0, 230.0), Pos2::new(350.0, 230.0), Pos2::new(350.0, 350.0), Pos2::new(250.0, 350.0), Pos2::new(250.0, 240.0)];
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(way[0])]);
    h.frame(vec![button(way[0], true)]);
    for pair in way.windows(2) {
        for step in 1..=5 {
            h.frame(vec![Event::PointerMoved(pair[0] + (pair[1] - pair[0]) * (step as f32 / 5.0))]);
        }
    }
    h.frame(vec![button(way[4], false)]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.points.picked, vec![(all[0], 0), (all[1], 0)]);
    let before = lines(&h);
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(300.0, 220.0));
    let after = lines(&h);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Edit Points"), &None));
    assert!(after[0][0].y < before[0][0].y - 10.0 && after[1][0].y < before[1][0].y - 10.0, "both left ends went up");
    assert!(after[0][1] == before[0][1] && after[2] == before[2], "and nothing else");
    // Add Point puts one after each picked point; Alt-click takes one out.
    let layer = h.app.session.project().shots[0].layers[0].clone();
    let (command, params) = h.app.viewport.points.add_points(&layer, 0, ArtLayerKind::LineArt).unwrap();
    h.app.run(command, params);
    assert_eq!((lines(&h)[0].len(), lines(&h)[1].len(), h.app.viewport.points.picked.clone()), (3, 3, vec![(all[0], 1), (all[1], 1)]));
    h.frame(vec![]);
    alt_click(&mut h, Pos2::new(500.0, 235.0));
    assert_eq!((lines(&h)[0].len(), &h.app.error), (2, &None), "{:?}", lines(&h)[0]);
    // A box round it all with none shown picks every point, and shows each line once: shown
    // for each of its points, long lines were more to draw than the graphics card takes.
    (h.app.viewport.points.shown, h.app.viewport.points.lasso) = (None, false);
    h.app.viewport.points.picked.clear();
    h.drag_between(Pos2::new(250.0, 200.0), Pos2::new(750.0, 460.0));
    let count: usize = lines(&h).iter().map(Vec::len).sum();
    assert_eq!((shown(&h), h.app.viewport.points.picked.len()), (all, count));
}

#[test]
fn the_select_tool_takes_a_piece_of_a_line() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // A line across, crossed by two down it.
    h.drag();
    h.drag_between(Pos2::new(450.0, 250.0), Pos2::new(450.0, 450.0));
    h.drag_between(Pos2::new(550.0, 250.0), Pos2::new(550.0, 450.0));
    let strokes = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes()
            .iter()
            .filter_map(|shape| match &shape.kind {
                iskra_model::ShapeKind::Stroke(stroke) => Some(iskra_model::kurbo::Shape::bounding_box(&stroke.path)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(strokes(&h).len(), 3);
    // Pieces: a piece let go with nothing done to it is mended, the line whole as it was;
    // another piece clicked, the one before is mended first.
    (h.app.tools.tool, h.app.tools.pieces) = (Tool::Select, true);
    h.frame(vec![]);
    let drawn = h.app.session.history().current();
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(strokes(&h).len(), 5);
    run(&mut h, "edit.deselect");
    h.frame(vec![]);
    assert_eq!((strokes(&h).len(), h.app.session.history().current()), (3, drawn), "mended");
    click(&mut h, Pos2::new(400.0, 350.0));
    click(&mut h, Pos2::new(600.0, 350.0));
    // Each end piece splits the line in two: the first mended, the second's split alone.
    assert_eq!((strokes(&h).len(), h.app.session.history().undo_label()), (4, Some("Split Line")), "one split at a time");
    run(&mut h, "edit.deselect");
    h.frame(vec![]);
    assert_eq!(strokes(&h).len(), 3);
    // A click between the two takes that piece alone, which Delete takes away: done to,
    // it stays a piece.
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, strokes(&h).len()), (Some("Split Line"), &None, 5));
    assert!(h.app.viewport.selection.is_some(), "the piece is selected");
    run(&mut h, "edit.delete");
    let left = strokes(&h);
    assert_eq!(left.len(), 4, "{left:?}");
    let across: Vec<_> = left.iter().filter(|bounds| bounds.height() < 1.0).collect();
    assert_eq!(across.len(), 2, "the line's two ends are left: {left:?}");
}

#[test]
fn the_select_tool_takes_a_piece_of_a_surface() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    let brush = &mut h.app.brushes.in_hand.vector.brush;
    (brush.pressure_size, brush.size) = (false, 30.0);
    // A broad surface across, a line of another swatch down it.
    h.app.tools.surface = true;
    h.drag();
    h.app.tools.surface = false;
    h.app.tools.swatch = SwatchId(4);
    h.drag_between(Pos2::new(450.0, 250.0), Pos2::new(450.0, 450.0));
    let shapes = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| matches!(shape.kind, iskra_model::ShapeKind::Fill(_))).collect::<Vec<_>>()
    };
    assert_eq!(shapes(&h), [true, false]);
    // Pieces: a click on the surface left of the line takes the part of it there, split off
    // and selected whole, which Delete takes away.
    (h.app.tools.tool, h.app.tools.pieces) = (Tool::Select, true);
    h.frame(vec![]);
    click(&mut h, Pos2::new(400.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error, shapes(&h)), (Some("Split Line"), &None, vec![true, true, false]));
    assert!(h.app.viewport.selection.is_some(), "the piece is selected");
    run(&mut h, "edit.delete");
    assert_eq!((shapes(&h), &h.app.error), (vec![true, false], &None), "the rest and the line are left");
}

#[test]
fn the_selected_vector_shapes_are_merged_into_one_and_pixels_have_none_to_merge() {
    let mut h = Harness::new();
    let merge = |h: &Harness| commands::command("edit.mergeShapes").is_some_and(|command| (command.enabled)(&h.app));
    // On pixels there are no shapes: the button and its command are greyed.
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.viewport.select(layer, 0, &json!([0, 0, 100, 100]));
    assert!(!merge(&h));
    h.app.session.undo();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // A line across and one down it, of one swatch: selected, they are one fill.
    h.drag();
    h.drag_between(Pos2::new(450.0, 250.0), Pos2::new(450.0, 450.0));
    let kinds = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| matches!(shape.kind, iskra_model::ShapeKind::Fill(_))).collect::<Vec<_>>()
    };
    assert_eq!(kinds(&h), [false, false]);
    h.app.tools.tool = Tool::Select;
    run(&mut h, "edit.selectAll");
    assert!(merge(&h));
    run(&mut h, "edit.mergeShapes");
    assert_eq!((kinds(&h), h.app.session.history().undo_label(), &h.app.error), (vec![true], Some("Merge Shapes"), &None));
    // Once merged, there are no two left to merge: it is said so.
    run(&mut h, "edit.mergeShapes");
    assert!(h.app.error.as_deref().is_some_and(|said| said.contains("no two vector shapes")), "{:?}", h.app.error);
}

#[test]
fn the_selection_is_flipped_and_turned_a_quarter_about_its_middle() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    let lines = |h: &Harness| h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing.layer(ArtLayerKind::LineArt).unwrap().content.bounds();
    let was = lines(&h);
    let (middle_x, middle_y) = (was.x0 + was.x1, was.y0 + was.y1);
    h.app.tools.tool = Tool::Select;
    h.app.viewport.select(layer, 0, &json!([was.x0, was.y0, was.x1, was.y1]));
    // A line across, turned a quarter, is a line down through the same middle, in one step.
    h.app.turn_selection(Turn::Left);
    h.frame(vec![]);
    let turned = lines(&h);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Transform Selection"), &None));
    assert!(
        turned.height() > turned.width() && (turned.x0 + turned.x1 - middle_x).abs() <= 1 && (turned.y0 + turned.y1 - middle_y).abs() <= 1,
        "{was:?} {turned:?}"
    );
    assert_eq!(h.app.viewport.selection.as_ref().map(|selection| selection.rect), Some(turned), "the selection goes with it");
    // And back: turned the other way it is as it was, but for a pixel where its middle is
    // between pixels one way and on one the other, as pixels only land on pixels.
    h.app.turn_selection(Turn::Right);
    h.frame(vec![]);
    let back = lines(&h);
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    assert!(near(back.x0, was.x0) && near(back.y0, was.y0) && (back.width(), back.height()) == (was.width(), was.height()), "{was:?} {back:?}");
    // Flipped, a line across lies where it was; its commands are the buttons'.
    assert!(commands::command("edit.flipHorizontally").is_some_and(|command| (command.enabled)(&h.app)));
    h.app.turn_selection(Turn::Across);
    h.frame(vec![]);
    assert_eq!((lines(&h), &h.app.error), (back, &None));
    // Flipped top to bottom in a selection reaching 100 below it, it lands 100 lower.
    h.app.viewport.select(layer, 0, &json!([back.x0, back.y0, back.x1, back.y1 + 100]));
    h.app.turn_selection(Turn::Up);
    h.frame(vec![]);
    assert_eq!(lines(&h).y0, back.y0 + 100);
    h.app.viewport.selection = None;
    assert!(!commands::command("edit.rotateLeft").is_some_and(|command| (command.enabled)(&h.app)), "nothing to turn");
}

#[test]
fn the_select_tool_takes_a_shape_whole_whatever_crosses_it() {
    let mut h = Harness::new();
    run(&mut h, "art.vector");
    h.app.brushes.in_hand.vector.brush.pressure_size = false;
    // A line across, crossed by two down it.
    h.drag();
    h.drag_between(Pos2::new(450.0, 250.0), Pos2::new(450.0, 450.0));
    h.drag_between(Pos2::new(550.0, 250.0), Pos2::new(550.0, 450.0));
    let tall = |h: &Harness| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        art.shapes().iter().map(|shape| iskra_model::kurbo::Shape::bounding_box(&shape.kind.area()).height() > 100.0).collect::<Vec<_>>()
    };
    assert_eq!(tall(&h), [false, true, true]);
    // Shapes: a click on the line across takes it whole, not the lines down it, nor a piece.
    (h.app.tools.tool, h.app.tools.shapes) = (Tool::Select, true);
    h.frame(vec![]);
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Vector Stroke"), &None), "nothing is split");
    let rect = h.app.viewport.selection.as_ref().expect("the line is selected").rect;
    run(&mut h, "edit.delete");
    assert_eq!(tall(&h), [true, true], "the lines down are left: {rect:?}");
    // One down, on its own: the other is left.
    h.app.session.undo();
    h.frame(vec![]);
    click(&mut h, Pos2::new(450.0, 300.0));
    run(&mut h, "edit.delete");
    assert_eq!(tall(&h), [false, true]);
}

#[test]
fn with_shift_the_select_tools_box_scales_the_selection_both_ways_alike() {
    let mut h = Harness::new();
    // A line from corner to corner of a square.
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(500.0, 450.0));
    let layer = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Select;
    click(&mut h, Pos2::new(400.0, 350.0));
    h.frame(vec![]);
    let bounds = |h: &Harness| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.bounds();
    let before = bounds(&h);
    // Its right side dragged out with Shift: wider, and as much higher.
    let right = h.app.viewport.side_handles.borrow()[1];
    held_drag(&mut h, Modifiers::SHIFT, right, right + egui::vec2(100.0, 0.0));
    h.frame(vec![]);
    let after = bounds(&h);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Transform Selection"), &None));
    let (across, down) = (after.width() as f64 / before.width() as f64, after.height() as f64 / before.height() as f64);
    assert!(across > 1.3 && (across - down).abs() < 0.05, "{before:?} → {after:?}");
}

#[test]
fn a_click_with_the_select_tool_selects_a_drawing_whole() {
    let mut h = Harness::new();
    h.drag();
    let first = h.app.layer.unwrap();
    // A second layer, with a stroke higher up.
    run(&mut h, "layer.new");
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    let second = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Select;
    // On the drawing in hand: all that is painted on it is selected.
    click(&mut h, Pos2::new(500.0, 250.0));
    let bounds = |h: &Harness, layer: LayerId| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.bounds();
    let selection = h.app.viewport.selection.clone().expect("the drawing is selected");
    assert_eq!((selection.layer, selection.rect), (second, bounds(&h, second)));
    // On another layer's drawing: that layer is in hand, and its drawing selected.
    click(&mut h, Pos2::new(500.0, 350.0));
    h.frame(vec![]);
    let selection = h.app.viewport.selection.clone().expect("the other drawing is selected");
    assert_eq!((h.app.layer, selection.layer, selection.rect), (Some(first), first, bounds(&h, first)));
    // Dragged, the drawing itself moves, with no key; a click on nothing lets it go.
    let before = bounds(&h, first);
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 300.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Transform Selection"));
    assert!(bounds(&h, first).y0 < before.y0, "moved up");
    // Its right side dragged out, it is wider and as high.
    let before = bounds(&h, first);
    let right = h.app.viewport.side_handles.borrow()[1];
    h.drag_between(right, right + egui::vec2(60.0, 0.0));
    let after = bounds(&h, first);
    assert!(after.width() > before.width() + 20 && after.height().abs_diff(before.height()) <= 2, "{before:?} → {after:?}");
    click(&mut h, Pos2::new(150.0, 120.0));
    assert!(h.app.viewport.selection.is_none());
    // What is not seen is not picked: the second layer's drawing with its line art
    // switched off, or with its row hidden.
    h.app.run("layer.setArtShown", json!({ "layer": second.0, "artLayer": "lineArt", "shown": false }));
    click(&mut h, Pos2::new(500.0, 250.0));
    h.frame(vec![]);
    assert!(h.app.viewport.selection.is_none() && h.app.layer == Some(first), "{:?}", h.app.layer);
    h.app.session.undo();
    h.app.run("shot.setHidden", json!({ "node": second.0, "hidden": true }));
    click(&mut h, Pos2::new(500.0, 250.0));
    h.frame(vec![]);
    assert!(h.app.viewport.selection.is_none() && h.app.layer == Some(first), "{:?} {:?}", h.app.layer, h.app.error);
    // With the layer in hand hidden, which can't be drawn on, a click still picks a drawing
    // that is seen, as the Transform tool's does.
    h.app.layer = Some(second);
    h.frame(vec![]);
    assert!(h.app.viewport.input.locked.is_some());
    click(&mut h, Pos2::new(500.0, 300.0));
    h.frame(vec![]);
    let selection = h.app.viewport.selection.clone().expect("the seen drawing is selected");
    assert_eq!((h.app.layer, selection.layer), (Some(first), first));
}

#[test]
fn a_shift_click_on_nothing_says_nothing_of_the_next_click() {
    let mut h = Harness::new();
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    h.app.tools.tool = Tool::Transform;
    held_click(&mut h, Modifiers::SHIFT, Pos2::new(150.0, 120.0));
    // Clicked plainly with the Select tool, the other drawing takes the place of what is picked,
    // and is not picked beside it as with Shift.
    h.app.tools.tool = Tool::Select;
    click(&mut h, Pos2::new(500.0, 350.0));
    h.frame(vec![]);
    assert_eq!((h.app.layer, &h.app.picked), (Some(first), &[first.0].into()));
}

#[test]
fn a_selection_turns_from_just_outside_a_corner_and_skews_by_a_side() {
    use crate::select::Handle;
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.tools.tool = Tool::Select;
    h.drag_between(Pos2::new(350.0, 320.0), Pos2::new(650.0, 380.0));
    h.frame(vec![]);
    let [top, right, ..] = h.app.viewport.side_handles.borrow()[..] else { panic!("the selection has its handles") };
    let corner = Pos2::new(right.x, top.y);
    let bounds = |h: &Harness| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.bounds();
    // Just outside the top right corner, the pointer turns it: a drag round there turns
    // the long line, which is then higher than it was.
    let outside = corner + egui::vec2(12.0, -12.0);
    h.frame(vec![Event::PointerMoved(outside)]);
    assert_eq!((h.app.viewport.hover_handle, h.cursor), (Some(Handle::Rotate), egui::CursorIcon::None));
    assert!((-80.0..-10.0).contains(&h.app.viewport.turn_facing.to_degrees()), "the curved arrow bulges out at the top right");
    // By the bottom left corner it bulges out there; inside, the pointer is the cross that moves.
    h.frame(vec![Event::PointerMoved(Pos2::new(top.x - (corner.x - top.x) - 12.0, right.y + (right.y - corner.y) + 12.0))]);
    assert!((100.0..170.0).contains(&h.app.viewport.turn_facing.to_degrees()), "{}", h.app.viewport.turn_facing.to_degrees());
    h.frame(vec![Event::PointerMoved(Pos2::new(450.0, 360.0))]);
    assert_eq!((h.app.viewport.hover_handle, h.cursor), (Some(Handle::Move), egui::CursorIcon::Move));
    h.frame(vec![Event::PointerMoved(outside)]);
    let before = bounds(&h);
    h.drag_between(outside, Pos2::new(outside.x - 60.0, outside.y - 120.0));
    let turned = bounds(&h);
    assert!(turned.height() > before.height() + 20, "{before:?} → {turned:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Transform Selection"));
    // Undone and selected again as it was: on the top, between its handles, it skews. The
    // top slides across with the pointer and the bottom stays, so the line across the
    // middle goes half as far.
    h.app.session.undo();
    click(&mut h, Pos2::new(150.0, 120.0));
    h.drag_between(Pos2::new(350.0, 320.0), Pos2::new(650.0, 380.0));
    h.frame(vec![]);
    let on_top = Pos2::new((top.x + corner.x) / 2.0, top.y);
    h.frame(vec![Event::PointerMoved(on_top)]);
    assert_eq!(h.app.viewport.hover_handle, Some(Handle::Skew(0)));
    let held = h.app.viewport.selection.as_ref().map(|s| s.rect).unwrap();
    h.drag_between(on_top, on_top + egui::vec2(80.0, 0.0));
    // The selection is round the line it moved: about half as far as the top went, which
    // a move would have taken all the way. The line stays level.
    let (skewed, travel) = (h.app.viewport.selection.as_ref().map(|s| s.rect).unwrap(), 80.0 / h.app.viewport.view.zoom);
    let went = f64::from(skewed.x1 - held.x1) * h.app.session.project().shots[0].layer(layer).unwrap().density.recip();
    assert!(went > f64::from(travel) * 0.3 && went < f64::from(travel) * 0.7 && skewed.height() < 30, "{held:?} → {skewed:?}, {went} of {travel}");
    assert_eq!(h.app.session.history().undo_label(), Some("Transform Selection"));
}

#[test]
fn select_all_drawings_moves_the_selection_on_every_drawing_of_the_layer() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    h.app.tools.frame = 5;
    run(&mut h, "drawing.newDrawing");
    h.drag();
    let bounds = |h: &Harness, frame| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(frame).unwrap().drawing.bounds();
    let exposed = |h: &Harness, frame| h.app.session.project().shots[0].layer(layer).unwrap().exposure.at(frame);
    assert_ne!(exposed(&h, 0), exposed(&h, 5), "two drawings");
    let before = (bounds(&h, 0), bounds(&h, 5));
    h.app.tools.frame = 0;
    (h.app.tools.tool, h.app.tools.all_drawings) = (Tool::Select, true);
    h.frame(vec![]);
    h.drag_between(Pos2::new(250.0, 300.0), Pos2::new(750.0, 400.0));
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 300.0));
    // Both went up, by as much, in one step.
    let after = (bounds(&h, 0), bounds(&h, 5));
    assert!(after.0.y0 < before.0.y0 - 5 && after.0.y0 - before.0.y0 == after.1.y0 - before.1.y0, "{before:?} → {after:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Transform Selection"), &None));
}

#[test]
fn select_all_layers_takes_and_moves_what_is_under_the_box_on_every_layer() {
    let mut h = Harness::new();
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    let bounds = |h: &Harness, layer: LayerId| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.bounds();
    let before = (bounds(&h, first), bounds(&h, second));
    (h.app.tools.tool, h.app.tools.all_layers) = (Tool::Select, true);
    h.frame(vec![]);
    h.drag_between(Pos2::new(250.0, 200.0), Pos2::new(750.0, 400.0));
    assert_eq!(h.app.viewport.also.iter().map(|(other, _)| other.layer).collect::<Vec<_>>(), vec![first]);
    // Moved up: each line in its own drawing, by as much, in one step.
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(500.0, 300.0), Pos2::new(500.0, 260.0));
    let after = (bounds(&h, first), bounds(&h, second));
    let up = (before.0.y0 - after.0.y0, before.1.y0 - after.1.y0);
    assert!(up.0 > 5 && up.0.abs_diff(up.1) <= 1, "{before:?} → {after:?}");
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Transform Selection"), &None));
    // Both are still selected, and go again together.
    h.frame(vec![]);
    assert_eq!(h.app.viewport.also.len(), 1);
    h.drag_between(Pos2::new(500.0, 260.0), Pos2::new(500.0, 240.0));
    assert!(bounds(&h, first).y0 < after.0.y0 && bounds(&h, second).y0 < after.1.y0);
    // Off, the box takes the layer in hand alone.
    h.app.tools.all_layers = false;
    h.frame(vec![]);
    assert!(h.app.viewport.also.is_empty());
}

#[test]
fn the_cutter_with_select_all_layers_cuts_every_layer_under_its_box_in_one_step() {
    let mut h = Harness::swatches();
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag();
    let middle = |h: &Harness, layer: LayerId| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let bounds = drawing.bounds();
        // The second layer, a new one, is free colour: its coverage is its alpha.
        let line = drawing.layer(ArtLayerKind::LineArt).unwrap().content.lines();
        line.pixel((bounds.x0 + bounds.x1) / 2, (bounds.y0 + bounds.y1) / 2).coverage
    };
    assert!(middle(&h, first) > 0 && middle(&h, second) > 0);
    (h.app.tools.tool, h.app.tools.cut_box, h.app.tools.all_layers) = (Tool::Cutter, true, true);
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    alt_drag(&mut h, Pos2::new(470.0, 300.0), Pos2::new(530.0, 400.0));
    assert_eq!((middle(&h, first), middle(&h, second), &h.app.error), (0, 0, &None));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label()), (steps + 1, Some("Cut")));
}

#[test]
fn the_cutter_keeps_what_its_box_holds_selected_and_with_alt_takes_it_away() {
    use iskra_model::{ShapeKind, VectorArt};
    let mut h = Harness::swatches();
    h.drag();
    let layer = h.app.layer.unwrap();
    let drawing = |h: &Harness| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
    let middle = |h: &Harness| {
        let (bounds, drawing) = (drawing(h).bounds(), drawing(h));
        let ArtContent::Indexed(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("pixels") };
        line.pixel((bounds.x0 + bounds.x1) / 2, (bounds.y0 + bounds.y1) / 2).coverage
    };
    assert!(middle(&h) > 0);
    (h.app.tools.tool, h.app.tools.cut_box) = (Tool::Cutter, true);
    h.frame(vec![]);
    // On pixels, kept: nothing goes, and what the box holds is selected.
    h.drag_between(Pos2::new(470.0, 300.0), Pos2::new(530.0, 400.0));
    assert!(middle(&h) > 0);
    assert_eq!((h.app.tools.tool, h.app.viewport.selection.is_some(), &h.app.error), (Tool::Select, true, &None));
    // With Alt it is taken away.
    h.app.tools.tool = Tool::Cutter;
    h.frame(vec![]);
    alt_drag(&mut h, Pos2::new(470.0, 300.0), Pos2::new(530.0, 400.0));
    assert_eq!((middle(&h), h.app.session.history().undo_label(), &h.app.error), (0, Some("Cut"), &None));

    // On vector art: the line is cut in three, and the middle one is selected.
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    h.drag();
    let shapes = |h: &Harness| {
        let drawing = h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
        let ArtContent::Vector(art) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("vector art") };
        VectorArt::clone(art)
    };
    assert_eq!(shapes(&h).shapes().len(), 1);
    (h.app.tools.tool, h.app.tools.cut_box, h.app.tools.cut_cap) = (Tool::Cutter, true, iskra_model::Cap::Straight);
    h.frame(vec![]);
    h.drag_between(Pos2::new(470.0, 300.0), Pos2::new(530.0, 400.0));
    let cut = shapes(&h);
    assert!(cut.shapes().len() == 3 && cut.shapes().iter().all(|shape| matches!(shape.kind, ShapeKind::Stroke(_))), "{:?}", h.app.error);
    // The ends the cut made are as the bar says, Straight here; the line's own stay round.
    let caps: Vec<[iskra_model::Cap; 2]> =
        cut.shapes().iter().filter_map(|shape| if let ShapeKind::Stroke(s) = &shape.kind { Some(s.caps) } else { None }).collect();
    let (round, straight) = (iskra_model::Cap::Round, iskra_model::Cap::Straight);
    assert_eq!(caps, vec![[round, straight], [straight, straight], [straight, round]]);
    assert_eq!((h.app.tools.tool, h.app.viewport.selection.is_some()), (Tool::Select, true));
    // Dragged, only the middle moves.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(500.0, 250.0));
    let moved = shapes(&h);
    let still = moved.shapes().iter().filter(|shape| cut.shapes().contains(shape)).count();
    assert_eq!((moved.shapes().len(), still), (3, 2), "{:?}", h.app.error);
}

#[test]
fn a_flick_of_the_cutter_takes_off_a_vector_lines_overshoot() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    h.app.run("layer.setArtMode", json!({ "layer": layer.0, "artLayer": "lineArt", "mode": "vector" }));
    // A line across, and one down through it near its right end.
    h.drag();
    h.drag_between(Pos2::new(600.0, 250.0), Pos2::new(600.0, 450.0));
    let bounds = |h: &Harness| h.app.session.project().shots[0].layer(layer).unwrap().drawing_at(0).unwrap().drawing.bounds();
    let before = bounds(&h);
    h.app.tools.tool = Tool::Cutter;
    h.frame(vec![]);
    // Flicked across the end that runs past the line down: it goes, from the crossing.
    h.drag_between(Pos2::new(650.0, 330.0), Pos2::new(655.0, 370.0));
    let after = bounds(&h);
    let gone = f64::from(before.x1 - after.x1) / layer_density(&h, layer) * f64::from(h.app.viewport.view.zoom);
    assert!((80.0..=110.0).contains(&gone), "{before:?} → {after:?}: {gone} {:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Cut"));
}

#[test]
fn a_selection_let_go_on_the_card_is_where_it_was_dragged_to_on_that_frame() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the viewport on the card is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    run(&mut h, "view.onCard");
    // A line thick enough on screen that a press in it is on none of the selection's handles.
    h.app.brushes.in_hand.raster.brush.size = 80.0;
    h.drag();
    h.app.tools.tool = Tool::Select;
    click(&mut h, Pos2::new(500.0, 350.0));
    assert!(h.app.viewport.selection.is_some());
    let shown = h.app.viewport.shown_in.expect("the viewport is shown");
    let at = |h: &Harness, on: Pos2| {
        let pixels = h.app.viewport.cache.as_ref().and_then(playback::FrameCache::window_pixels).unwrap();
        pixels[(on.y - shown.min.y) as usize * shown.width().round() as usize + (on.x - shown.min.x) as usize][3]
    };
    // Dragged 80 points up and let go: on that very frame it is where it was dragged to.
    // Caught away from the middle, where the handles of the selection's top and bottom are.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(420.0, 350.0), Pos2::new(420.0, 270.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    // The line is narrower than the drag: what is under the pointer is mostly there, or mostly gone.
    assert!(at(&h, to) > 100 && at(&h, from) < 50, "dragged there");
    h.frame(vec![button(to, false)]);
    assert!(at(&h, to) > 100 && at(&h, from) < 50, "the frame it is let go: {} {}", at(&h, to), at(&h, from));
    h.frame(vec![]);
    assert!(at(&h, to) > 100 && at(&h, from) < 50 && h.app.session.history().undo_label() == Some("Transform Selection"));
}

#[test]
fn with_shift_the_select_tool_moves_a_selection_one_way_only() {
    let mut h = Harness::swatches();
    h.drag();
    h.app.tools.tool = Tool::Select;
    h.drag_between(Pos2::new(280.0, 330.0), Pos2::new(520.0, 370.0));
    let selection = h.app.viewport.selection.clone().unwrap();
    // The drag goes across first, Shift is pressed during it, and then it goes far down:
    // the selection is moved across alone.
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let (from, to) = (Pos2::new(400.0, 350.0), Pos2::new(480.0, 450.0));
    let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, Modifiers::NONE)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(20.0, 5.0))]);
    h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(from + egui::vec2(25.0, 5.0))]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false, shift)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Transform Selection"), &None));
    let (held, painted) = (h.app.viewport.selection.clone().unwrap(), h.painted());
    // The same as a drag that goes straight across.
    h.app.session.undo();
    h.frame(vec![]);
    assert_eq!(h.app.viewport.selection.as_ref(), Some(&selection));
    h.drag_between(from, Pos2::new(to.x, from.y));
    assert_eq!((h.app.viewport.selection.as_ref(), h.painted()), (Some(&held), painted));
    // Shift held at a press inside the selection moves it held too, and adds nothing.
    h.app.session.undo();
    h.frame(vec![]);
    h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true, shift)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(20.0, 5.0))]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false, shift)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!((h.app.viewport.selection.as_ref(), h.painted()), (Some(&held), painted));
    assert_eq!(h.app.session.history().undo_label(), Some("Transform Selection"));
}

#[test]
fn the_select_tool_moves_what_a_dragged_rectangle_encloses() {
    let mut h = Harness::swatches();
    h.drag();
    let (width, height) = h.painted().unwrap();
    h.app.tools.tool = Tool::Select;

    // A rectangle around the left part of the stroke, then drag it 100 points down.
    h.drag_between(Pos2::new(280.0, 330.0), Pos2::new(520.0, 370.0));
    let selection = h.app.viewport.selection.clone().expect("the dragged rectangle is the selection");
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"), "selecting is not an edit");
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(400.0, 450.0));
    assert_eq!(h.app.error, None);
    assert_eq!(h.app.session.history().undo_label(), Some("Transform Selection"));
    let moved = 100.0 / h.app.viewport.view.zoom * 2.0;
    let (new_width, new_height) = h.painted().unwrap();
    assert!((new_height as f32 - (height as f32 + moved)).abs() < 3.0, "part of the stroke is now {moved} pixels lower: {height} → {new_height}");
    assert_eq!(new_width, width, "the rest stayed where it was");
    let after = h.app.viewport.selection.clone().expect("still selected");
    assert!((after.rect.y0 - selection.rect.y0) as f32 > moved - 30.0, "the selection followed: {selection:?} → {after:?}");
    // Undone, the selection is back where it was with what it holds; redone, where it went.
    run(&mut h, "edit.undo");
    h.frame(vec![]);
    assert_eq!((h.painted(), h.app.viewport.selection.as_ref()), (Some((width, height)), Some(&selection)));
    run(&mut h, "edit.redo");
    h.frame(vec![]);
    assert_eq!(h.app.viewport.selection.as_ref(), Some(&after));

    // Delete clears it; a press outside the selection drops it.
    h.app.on_selection("drawing.clear");
    assert_eq!(h.painted().map(|(_, height)| height), Some(height));
    h.drag_between(Pos2::new(100.0, 200.0), Pos2::new(100.5, 200.5));
    assert_eq!(h.app.viewport.selection, None);

    // Select All takes the drawing's bounds; cut and paste bring it back selected.
    h.app.select_all();
    h.app.on_selection("drawing.cut");
    assert_eq!(h.painted(), Some((0, 0)));
    h.app.paste();
    assert!(h.painted().is_some_and(|(w, _)| w > 0) && h.app.viewport.selection.is_some());
}

#[test]
fn a_selection_is_turned_inside_out() {
    let mut h = Harness::swatches();
    h.app.brushes.in_hand.raster.brush.size = 6.0;
    h.drag_between(Pos2::new(300.0, 340.0), Pos2::new(700.0, 340.0));
    let (wide, _) = h.painted().unwrap();
    assert!(!(commands::command("edit.invertSelection").unwrap().enabled)(&h.app), "nothing is selected");
    // A rectangle round the left end, turned inside out: Delete takes all but that end.
    run(&mut h, "tool.select");
    h.drag_between(Pos2::new(280.0, 320.0), Pos2::new(400.0, 360.0));
    let around = h.app.viewport.selection.clone().expect("a rectangle");
    run(&mut h, "edit.invertSelection");
    let inverted = h.app.viewport.selection.clone().expect("still a selection");
    assert!(inverted.rect.width() > around.rect.width() && inverted.parts.len() == 2 && inverted.parts[1].subtract, "{inverted:?}");
    run(&mut h, "edit.delete");
    let (left, _) = h.painted().expect("the left end is left");
    assert!(left < wide / 3 && left > 0 && h.app.error.is_none(), "{wide} → {left}");
    // Turned again, it is what it was: Delete takes the end too.
    h.app.session.undo();
    run(&mut h, "edit.invertSelection");
    run(&mut h, "edit.delete");
    let (right, _) = h.painted().unwrap();
    assert!(right < wide && right > wide / 2, "{wide} → {right}");
}

#[test]
fn a_lasso_selects_what_its_outline_holds_and_a_swatch_what_it_painted() {
    let mut h = Harness::swatches();
    let layer = h.app.layer.unwrap();
    let swatches_at = |h: &Harness, rows: std::ops::Range<i32>| {
        let drawing = &h.app.session.project().shots[0].layers[0].drawing_at(0).unwrap().drawing;
        let ArtContent::Indexed(line) = &drawing.layer(ArtLayerKind::LineArt).unwrap().content else { panic!("indexed") };
        let bounds = line.bounds();
        let within = iskra_model::Rect::new(bounds.x0, bounds.y0 + rows.start, bounds.x1, bounds.y0 + rows.end);
        line.extract(within).swatches().into_iter().map(|swatch| swatch.0).collect::<Vec<_>>()
    };
    // A black line, and a red one a little under it.
    h.app.brushes.in_hand.raster.brush.size = 6.0;
    h.drag_between(Pos2::new(300.0, 340.0), Pos2::new(700.0, 340.0));
    h.app.tools.swatch = SwatchId(3);
    h.drag_between(Pos2::new(300.0, 370.0), Pos2::new(700.0, 370.0));
    let (wide, tall) = h.painted().unwrap();

    // The lasso: a triangle drawn around the left ends of both, closed by letting go.
    run(&mut h, "tool.lasso");
    assert_eq!((h.app.tools.tool, h.app.tools.lasso), (Tool::Select, true));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let outline = [Pos2::new(280.0, 320.0), Pos2::new(420.0, 320.0), Pos2::new(420.0, 390.0), Pos2::new(280.0, 390.0)];
    h.frame(vec![Event::PointerMoved(outline[0])]);
    h.frame(vec![button(outline[0], true)]);
    for corner in &outline[1..] {
        h.frame(vec![Event::PointerMoved(*corner)]);
    }
    h.frame(vec![button(outline[3], false)]);
    h.frame(vec![]);
    let selection = h.app.viewport.selection.clone().expect("the outline's inside is the selection");
    assert!(selection.parts.len() == 1 && selection.swatch.is_none(), "{selection:?}");
    let steps = h.app.session.history().entries().len();
    // Dragged up, both lines' left ends go, and the lasso is around them where they land.
    h.drag_between(Pos2::new(350.0, 355.0), Pos2::new(350.0, 255.0));
    assert_eq!((h.app.session.history().entries().len(), h.app.session.history().undo_label(), &h.app.error), (steps + 1, Some("Transform Selection"), &None));
    let (_, taller) = h.painted().unwrap();
    let landed = h.app.viewport.selection.clone().expect("still selected");
    assert!(taller > tall + 50 && landed.parts.len() == 1 && landed.rect.y0 < selection.rect.y0 - 50, "{tall} → {taller}, {landed:?}");
    assert_eq!(h.painted().map(|(width, _)| width), Some(wide), "the right ends stayed");
    h.app.session.undo();
    h.frame(vec![]);
    h.app.viewport.selection = None;

    // A rectangle around the left of the lines; with Shift another around their right is
    // added to it, and with Alt its lower half, where the red line is, is taken away.
    run(&mut h, "tool.select");
    let drag = |h: &mut Harness, from: Pos2, to: Pos2, modifiers: Modifiers| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
        }
        h.frame(vec![button(to, false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    drag(&mut h, Pos2::new(280.0, 320.0), Pos2::new(400.0, 390.0), Modifiers::NONE);
    let first = h.app.viewport.selection.clone().expect("a rectangle");
    drag(&mut h, Pos2::new(600.0, 320.0), Pos2::new(720.0, 390.0), Modifiers::SHIFT);
    let both = h.app.viewport.selection.clone().expect("the two together");
    assert!(both.parts.len() == 2 && both.rect.width() > first.rect.width() * 3 && both.rect.height() == first.rect.height(), "{first:?} → {both:?}");
    drag(&mut h, Pos2::new(270.0, 355.0), Pos2::new(730.0, 400.0), Modifiers::ALT);
    let upper = h.app.viewport.selection.clone().expect("what is left");
    assert_eq!((upper.parts.len(), upper.parts[2].subtract), (3, true));
    // Blue for what red painted in it: nothing, since red is in what was taken away; for
    // what black painted in it, the two ends of the black line.
    h.app.recolour_paint(SwatchId(3), SwatchId(5), 5);
    assert_eq!((swatches_at(&h, 0..tall as i32), &h.app.error), (vec![1, 3], &None));
    h.app.recolour_paint(SwatchId(1), SwatchId(5), 5);
    assert_eq!((swatches_at(&h, 0..tall as i32), h.app.session.history().undo_label()), (vec![1, 3, 5], Some("Recolour Selection")));
    h.app.session.undo();
    h.app.viewport.selection = None;
    h.app.recolour_paint(SwatchId(1), SwatchId(5), 5);
    assert!(h.app.error.as_deref().is_some_and(|said| said.contains("Nothing is selected")));
    h.app.error = None;

    // What red painted, selected from the panel, is the red line alone, and deleted goes.
    run(&mut h, "palette.select");
    let red = h.app.viewport.selection.clone().expect("the red line is selected");
    assert_eq!((red.swatch, red.layer, h.app.tools.tool, &h.app.error), (Some(SwatchId(3)), layer, Tool::Select, &None));
    assert!(red.rect.height() < tall / 2, "around the red line only: {red:?}");
    h.app.on_selection("drawing.clear");
    assert_eq!(swatches_at(&h, 0..tall as i32), [1]);
    // A swatch nothing is painted with selects nothing, and says so.
    h.app.tools.swatch = SwatchId(4);
    run(&mut h, "palette.select");
    assert!(h.app.viewport.selection.is_none() && h.app.error.as_deref().is_some_and(|said| said.contains("Nothing on this drawing")));
}
