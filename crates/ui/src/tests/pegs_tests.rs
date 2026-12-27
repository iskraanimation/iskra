//! Pegs: the Transform tool, pivots, motion paths, the top and side views.

use super::*;

#[test]
fn layers_and_pegs_that_are_picked_are_parented_together() {
    use timeline::{Parenting, parenting};
    let mut h = Harness::new();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    let shot = |h: &Harness| h.app.session.project().shots[0].clone();
    let parents = |h: &Harness| [first, second].map(|layer| shot(h).layer(layer).unwrap().parent);
    let pegs = shot(&h).pegs.len();
    // Both picked, the second in hand: Add Parent Peg puts a peg above each, in one step.
    h.app.picked = [first.0, second.0].into();
    press(&mut h, Modifiers::COMMAND, Key::P);
    let [Some(a), Some(b)] = parents(&h) else { panic!("each has a peg: {:?} {:?}", parents(&h), h.app.error) };
    assert!(a != b && shot(&h).pegs.len() == pegs + 2 && h.app.layer == Some(second));
    assert_eq!(h.app.session.history().undo_label(), Some("New Pegs"));
    // Their two pegs picked, and put under a third: the third itself is left where it is.
    run(&mut h, "peg.new");
    let over = h.app.peg.unwrap();
    h.app.run("peg.setParent", json!({ "peg": over.0 }));
    let batch = parenting(&shot(&h), &[a.0, b.0, over.0].into(), Parenting::Under(over.0)).expect("two of them go under it");
    assert_eq!(batch["commands"].as_array().map(Vec::len), Some(2));
    h.app.run("edit.batch", batch);
    let above = |h: &Harness| [a, b, over].map(|peg| shot(h).peg(peg).unwrap().parent);
    assert_eq!((above(&h), h.app.session.history().undo_label(), &h.app.error), ([Some(over), Some(over), None], Some("Parent to Peg"), &None));
    // Taken off again together; one alone that has a peg is no batch.
    let batch = parenting(&shot(&h), &[a.0, b.0, over.0].into(), Parenting::Off).unwrap();
    h.app.run("edit.batch", batch);
    assert_eq!((above(&h), h.app.session.history().undo_label()), ([None, None, None], Some("Take Off Their Pegs")));
    assert!(parenting(&shot(&h), &[first.0, over.0].into(), Parenting::Off).is_none());
    while shot(&h).pegs.len() > pegs {
        h.app.session.undo();
    }
    assert_eq!(parents(&h), [None, None]);
}

#[test]
fn the_view_follows_the_layers_peg_from_frame_to_frame() {
    let mut h = Harness::new();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // The peg goes from the middle to the right and down over ten frames.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 0, "position": [0, 0], "animate": true }));
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 10, "position": [300, 120], "animate": true }));
    // The layer selected, as it is drawn on.
    h.app.layer = Some(layer);
    h.app.viewport.view.zoom = 3.0;
    h.frame(vec![]);
    let middle = h.app.viewport.shown_in.unwrap().center();
    let pivot_seen = |h: &Harness, frame: u32| {
        let shot = &h.app.session.project().shots[0];
        let at = h.app.viewport.pivot_in_scene(shot, peg, frame).unwrap();
        h.app.viewport.view.to_screen(middle, at)
    };
    // Off, the view stays where it is as the peg moves away.
    h.app.set_playhead(10);
    h.frame(vec![]);
    assert!((pivot_seen(&h, 10) - middle).length() > 100.0);
    // Its switch is in the viewer's bar, beside the zoom; not in the Export page's player.
    assert!(Panel::Viewport.bar_parts().iter().any(|part| part.id == "follow") && h.app.bar_part_here(Panel::Viewport, "follow"));
    // On, it is brought to the middle, and kept there on each frame.
    run(&mut h, "view.follow");
    assert!(h.app.display.follow);
    h.frame(vec![]);
    assert!((pivot_seen(&h, 10) - middle).length() < 0.5, "{:?}", pivot_seen(&h, 10));
    h.app.set_playhead(5);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!((pivot_seen(&h, 5) - middle).length() < 0.5);
    assert_eq!(h.app.viewport.view.zoom, 3.0, "only panned");
    // Panned by hand, it stays until the frame changes.
    h.app.viewport.view.pan.x += 40.0;
    h.frame(vec![]);
    assert!((pivot_seen(&h, 5).x - middle.x - 40.0).abs() < 0.5);
    // The Export page's player follows nothing, and the switch stays on for the others.
    run(&mut h, "page.export");
    h.frame(vec![]);
    let pan = h.app.viewport.view.pan;
    h.app.set_playhead(10);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((h.app.viewport.view.pan, h.app.display.follow), (pan, true));
}

#[test]
fn a_peg_is_added_above_a_layer_and_a_stroke_lands_where_it_is_seen() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.expect("the new peg is selected");
    assert_eq!(h.app.session.project().shots[0].layer(layer).unwrap().parent, Some(peg));
    // The timeline lists the peg with the layer under it, moved in.
    let [(Node::Peg(first), peg_name), (Node::Layer(second), layer_name)] = h.app.timeline.names[..] else { panic!("a peg row over a layer row") };
    assert!((first, second) == (peg, layer) && layer_name.left() > peg_name.left() + 8.0 && layer_name.top() > peg_name.top());
    // Clicking the layer's name lets go of the peg; clicking the peg's selects it again.
    click(&mut h, layer_name.left_center() + egui::vec2(6.0, 0.0));
    assert_eq!((h.app.peg, h.app.layer), (None, Some(layer)));
    click(&mut h, peg_name.left_center() + egui::vec2(6.0, 0.0));
    assert_eq!((h.app.peg, h.app.layer), (Some(peg), None), "one row is selected at a time");

    // A peg holds no drawings: while one is selected the brush draws nothing.
    let steps = h.app.session.history().entries().len();
    h.drag();
    assert_eq!((h.painted(), h.app.session.history().entries().len()), (None, steps));
    assert!(!(commands::command("drawing.newDrawing").unwrap().enabled)(&h.app), "and the drawing commands are off");

    // The peg shows the drawing 100 units to the right at twice the size. A stroke across the
    // screen is then half as long on the drawing, and starts 100 units further left on it.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "position": [100.0, 0.0], "scale": [2.0, 2.0] }));
    click(&mut h, layer_name.left_center() + egui::vec2(6.0, 0.0));
    h.drag();
    assert_eq!(h.app.error, None);
    let drawing = h.app.session.project().shots[0].layers[0].drawing_at(0).expect("the stroke made a drawing").drawing.clone();
    let bounds = drawing.bounds();
    let brush = &h.app.brushes.in_hand.raster.brush;
    let (zoom, size) = (f64::from(h.app.viewport.view.zoom), f64::from(across(brush.size, brush.hardness)));
    // In drawing pixels, of which the layer has 2 a unit and the peg shows each twice as big.
    let length = 400.0 / zoom;
    assert!((f64::from(bounds.width()) - (length + size)).abs() < 4.0, "{bounds:?} for a stroke of {length} pixels with a {size} pixel brush");
    assert!((f64::from(bounds.height()) - size).abs() < 3.0, "the brush is as wide on screen as without the peg: {bounds:?}");
    let [x, _] = h.app.viewport.view.to_scene(viewport_center(&h), Pos2::new(300.0, 350.0));
    assert!((f64::from(bounds.x0) - (x - 100.0 - size / 2.0)).abs() < 3.0, "{bounds:?} for a stroke from scene x {x}");
}

#[test]
fn the_top_and_side_views_show_layers_at_their_depths_and_drag_them_in_depth() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "panel.topView");
    h.frame(vec![]);
    let top = |h: &Harness| (h.app.top_view.marks.clone(), h.app.top_view.camera.expect("the camera is drawn"));
    let (marks, camera) = top(&h);
    assert_eq!(marks.iter().map(|mark| (mark.layer, mark.depth)).collect::<Vec<_>>(), [(layer, 0.0)]);
    let [left, right] = marks[0].ends;
    assert!(left.y == right.y && right.x - left.x > 40.0, "a stroke is a line across, as wide as it is: {left:?} to {right:?}");
    assert!(camera.y > left.y + 40.0, "the camera is below, looking up the screen at the layer");

    // Dragged towards the camera, the peg that carries the layer comes nearer by as much.
    let (zoom, middle) = (f64::from(h.app.top_view.view.zoom), left + (right - left) / 2.0);
    let steps = h.app.session.history().entries().len();
    h.drag_between(middle, middle + egui::vec2(0.0, 30.0));
    let depth = peg_transform(&h, peg).depth;
    assert!((depth - 30.0 / zoom).abs() < 0.5, "{depth} for 30 points at {zoom} a unit");
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("Move Peg in Depth"), steps + 1), "one drag is one step");
    assert_eq!(peg_transform(&h, peg).scale, [1.0, 1.0]);
    h.frame(vec![]);
    assert!((top(&h).0[0].ends[0].y - (left.y + 30.0)).abs() < 1.0, "and its line is where it was dragged to");

    // Keeping its size, it is made smaller as it comes nearer, so the camera sees it as before.
    h.app.prefs.depth_keep_size = true;
    let at = top(&h).0[0].ends[0] + egui::vec2(20.0, 0.0);
    h.drag_between(at, at + egui::vec2(0.0, 30.0));
    let nearer = peg_transform(&h, peg);
    assert!(nearer.depth > depth + 1.0 && nearer.scale[0] < 1.0, "{nearer:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg in Depth"));
    h.app.prefs.depth_keep_size = false;

    // A click on the line selects the layer; the peg was selected before.
    assert_eq!((h.app.layer, h.app.peg), (None, Some(peg)));
    let on_line = top(&h).0[0].ends[0] + egui::vec2(20.0, 0.0);
    click(&mut h, on_line);
    assert_eq!((h.app.layer, h.app.peg), (Some(layer), None));

    // From the side the camera is on the left, and a drag to the left brings a layer nearer.
    run(&mut h, "panel.sideView");
    h.frame(vec![]);
    let (mark, camera) = (h.app.side_view.marks[0].clone(), h.app.side_view.camera.unwrap());
    assert!(mark.ends[0].x == mark.ends[1].x && camera.x < mark.ends[0].x - 40.0, "{mark:?}, camera at {camera:?}");
    let (zoom, before) = (f64::from(h.app.side_view.view.zoom), peg_transform(&h, peg).depth);
    let middle = mark.ends[0] + (mark.ends[1] - mark.ends[0]) / 2.0;
    h.drag_between(middle, middle - egui::vec2(20.0, 0.0));
    assert!((peg_transform(&h, peg).depth - before - 20.0 / zoom).abs() < 0.5);

    // The camera is dragged by its peg, once it has one.
    let camera = h.app.side_view.camera.unwrap();
    let steps = h.app.session.history().entries().len();
    h.drag_between(camera, camera - egui::vec2(20.0, 0.0));
    assert_eq!(h.app.session.history().entries().len(), steps, "without a peg the camera stays");
    run(&mut h, "camera.addPeg");
    let camera_peg = h.app.peg.unwrap();
    h.drag_between(camera, camera - egui::vec2(20.0, 0.0));
    assert!((peg_transform(&h, camera_peg).depth - 20.0 / zoom).abs() < 0.5);
    h.frame(vec![]);
    assert!((h.app.side_view.camera.unwrap().x - (camera.x - 20.0)).abs() < 1.0, "the camera stands where it was dragged to");
}

#[test]
fn the_top_and_side_views_fit_what_is_selected_and_zoom_from_their_bar() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "depth": -500.0, "position": [300.0, 0.0] }));
    run(&mut h, "panel.topView");
    h.frame(vec![]);
    assert!(Panel::TopView.bar_parts().iter().chain(&Panel::SideView.bar_parts()).filter(|part| part.id == "zoom").count() == 2);
    let before = h.app.top_view.view.zoom;
    let middle = |h: &Harness| {
        let [a, b] = h.app.top_view.marks[0].ends;
        a + (b - a) / 2.0
    };
    let away = middle(&h);

    // Show Selected frames the selected peg's layer and pivot, nearer than the whole scene.
    run(&mut h, "timeline.showSelected");
    h.frame(vec![]);
    h.frame(vec![]);
    let zoom = h.app.top_view.view.zoom;
    assert!(zoom > before * 1.5, "zoomed in from {before} to {zoom}");
    // The line and the pivot's handle, round the middle of the view.
    let (line, handle) = (h.app.top_view.marks[0].ends, h.app.top_view.handles[0].at);
    let around = egui::Rect::from_points(&[line[0], line[1], handle]);
    let rect = h.app.top_view.rect;
    assert!(rect.contains_rect(around) && (around.center() - rect.center()).length() < 2.0, "{around:?} in {rect:?}");
    assert!(around.width() > rect.width() * 0.5, "it fills the view across: {around:?}");
    assert!(middle(&h) != away);

    // The bar's zoom goes nearer than the viewport's, and no farther.
    h.app.top_view.zoom_to(1000.0);
    assert_eq!(h.app.top_view.view.zoom, *depth::DepthView::ZOOM.end());
    assert!(*depth::DepthView::ZOOM.end() > view::MAX_ZOOM);
}

#[test]
fn a_selected_peg_has_a_handle_in_the_top_view_that_moves_it_where_lines_lie_on_one_another() {
    let mut h = Harness::new();
    bare_camera(&mut h);
    h.drag();
    run(&mut h, "peg.addParent");
    let first = h.app.peg.unwrap();
    run(&mut h, "layer.new");
    h.drag();
    run(&mut h, "peg.addParent");
    let second = h.app.peg.unwrap();
    run(&mut h, "panel.topView");
    h.frame(vec![]);
    // Both at depth 0, one line over the other: the selected peg alone has a handle.
    let handles = h.app.top_view.handles.clone();
    assert_eq!(handles.iter().map(|handle| handle.peg).collect::<Vec<_>>(), [second]);
    let handle = handles[0];
    assert!(handle.depth.y < handle.at.y && handle.across.x > handle.at.x, "away up the screen, across to the right: {handle:?}");

    // The square moves it every way: the first peg stays.
    let zoom = f64::from(h.app.top_view.view.zoom);
    let steps = h.app.session.history().entries().len();
    h.drag_between(handle.at, handle.at + egui::vec2(20.0, -30.0));
    let moved = peg_transform(&h, second);
    assert!((moved.depth + 30.0 / zoom).abs() < 0.5 && (moved.position[0] - 20.0 / zoom).abs() < 0.5, "{moved:?} at {zoom} a unit");
    assert_eq!(h.app.session.history().entries().len(), steps + 1, "one drag is one step");
    assert_eq!(peg_transform(&h, first), Transform::default());

    // The arrow across moves it across alone, and the arrow in depth in depth alone.
    h.frame(vec![]);
    let handle = h.app.top_view.handles[0];
    let on_arrow = handle.at + (handle.across - handle.at) * 0.7;
    h.drag_between(on_arrow, on_arrow + egui::vec2(10.0, -25.0));
    let across = peg_transform(&h, second);
    assert!(across.depth == moved.depth && (across.position[0] - moved.position[0] - 10.0 / zoom).abs() < 0.5, "{across:?}");
    h.frame(vec![]);
    let handle = h.app.top_view.handles[0];
    let on_arrow = handle.at + (handle.depth - handle.at) * 0.7;
    h.drag_between(on_arrow, on_arrow + egui::vec2(15.0, 10.0));
    let deeper = peg_transform(&h, second);
    assert!(deeper.position == across.position && (deeper.depth - across.depth - 10.0 / zoom).abs() < 0.5, "{deeper:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg in Depth"));

    // The views keep the size by their own switch, in their bar, not by Properties'.
    assert!(Panel::TopView.bar_parts().iter().chain(&Panel::SideView.bar_parts()).filter(|part| part.id == "keep").count() == 2);
    h.app.prefs.keep_size = true;
    h.frame(vec![]);
    let handle = h.app.top_view.handles[0];
    h.drag_between(handle.depth, handle.depth + egui::vec2(0.0, 20.0));
    assert_eq!(peg_transform(&h, second).scale, [1.0, 1.0], "Properties' switch leaves the views alone");
    h.app.prefs.depth_keep_size = true;
    h.frame(vec![]);
    let handle = h.app.top_view.handles[0];
    h.drag_between(handle.depth, handle.depth + egui::vec2(0.0, 20.0));
    assert!(peg_transform(&h, second).scale[0] < 1.0, "{:?}", peg_transform(&h, second));

    // With the other peg picked too, it has a handle of its own.
    h.app.picked = [first.0, second.0].into();
    h.frame(vec![]);
    assert_eq!(h.app.top_view.handles.iter().map(|handle| handle.peg).collect::<Vec<_>>(), [first, second]);
}

#[test]
fn a_peg_let_go_with_the_transform_tool_does_not_spring_back_for_a_frame() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    // A drag by hand, a frame at a time, to see the frame the pointer is let go on.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(420.0, 350.0), Pos2::new(480.0, 300.0));
    let was = h.app.viewport.scale_handles[0];
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![Event::PointerMoved(to)]);
    let dragged = h.app.viewport.scale_handles[0];
    assert!((dragged - was).length() > 40.0, "{was:?} to {dragged:?}");
    // On the frame it is let go, it is still where it was dragged to, not where the project
    // has it until the command is run; and after, where the project has it then.
    h.frame(vec![button(to, false)]);
    assert!((h.app.viewport.scale_handles[0] - dragged).length() < 0.5, "{dragged:?} and then {:?}", h.app.viewport.scale_handles[0]);
    h.frame(vec![]);
    assert!((h.app.viewport.scale_handles[0] - dragged).length() < 0.5);
    assert_eq!(h.app.session.history().undo_label(), Some("Move Peg"));
}

#[test]
fn with_shift_the_transform_tool_moves_a_peg_one_way_only() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.select_layer();
    run(&mut h, "tool.transform");
    // Shift held: the pointer goes across first, so the move keeps across, though it then
    // goes far down.
    let shift = Modifiers { shift: true, ..Modifiers::NONE };
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: shift };
    let (from, to) = (Pos2::new(300.0, 350.0), Pos2::new(380.0, 450.0));
    h.frame(vec![Event::ModifiersChanged(shift), Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    h.frame(vec![Event::PointerMoved(from + egui::vec2(20.0, 5.0))]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let zoom = f64::from(h.app.viewport.view.zoom);
    let [x, y] = peg_transform(&h, peg).position;
    assert!((x - 80.0 / zoom).abs() < 0.5 && y.abs() < 1e-9, "held across: {x}, {y}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Peg"), &None));
    // Without Shift the same drag goes both ways.
    h.app.session.undo();
    h.frame(vec![]);
    h.drag_between(from, to);
    let [x, y] = peg_transform(&h, peg).position;
    assert!((x - 80.0 / zoom).abs() < 0.5 && (y - 100.0 / zoom).abs() < 0.5, "{x}, {y}");
}

#[test]
fn the_transform_tool_moves_and_turns_a_peg() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // With a layer selected the tool takes the peg that carries it.
    h.select_layer();
    run(&mut h, "tool.transform");
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(400.0, 300.0));
    let zoom = f64::from(h.app.viewport.view.zoom);
    let [x, y] = peg_transform(&h, peg).position;
    assert!((x - 100.0 / zoom).abs() < 0.5 && (y + 50.0 / zoom).abs() < 0.5, "moved by the drag, in scene units: {x}, {y}");
    assert_eq!((h.app.session.history().undo_label(), h.app.session.history().entries().len()), (Some("Move Peg"), steps + 1), "one drag is one step");
    assert_eq!(h.painted(), None, "and nothing was drawn");

    // The round handle is out to the right of the pivot; taking it a quarter round, to under
    // the pivot, turns the peg a quarter clockwise.
    let pivot = h.app.viewport.view.to_screen(viewport_center(&h), [x, y]);
    h.drag_between(pivot + egui::vec2(56.0, 0.0), pivot + egui::vec2(0.0, 56.0));
    let turned = peg_transform(&h, peg);
    assert!((turned.rotation - 90.0).abs() < 1.0 && turned.position == [x, y], "{turned:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Rotate Peg"));
    // While the film plays the handles are put away, and come back once it stops.
    h.frame(vec![]);
    assert!(h.app.viewport.pivot_on_screen.is_some());
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    assert!(h.app.viewport.pivot_on_screen.is_none());
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    assert!(h.app.viewport.pivot_on_screen.is_some());
    // The Export page's player, standing still, shows the film and not the tool in hand.
    let shown = |h: &Harness| h.app.viewport.pivot_on_screen.is_some() || !h.app.viewport.scale_handles.is_empty();
    run(&mut h, "page.export");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(!shown(&h) && h.app.viewport.path_keys.is_empty());
    run(&mut h, "page.animation");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.pivot_on_screen.is_some());
    // A click that doesn't move is no step.
    click(&mut h, Pos2::new(300.0, 350.0));
    assert_eq!(h.app.session.history().entries().len(), steps + 2);

    // A layer that is on no peg gives the tool nothing to move.
    run(&mut h, "layer.new");
    h.app.layer = h.app.session.project().shots[0].layers.first().map(|e| e.id);
    h.drag_between(Pos2::new(300.0, 350.0), Pos2::new(400.0, 300.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("New Layer"), &None));
}

#[test]
fn the_transform_tool_scales_a_peg_by_the_handles_of_a_box_round_what_it_carries() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    // The box is round the stroke: its corners clockwise from the top left, then its sides.
    let handles = h.app.viewport.scale_handles.clone();
    let [top_left, _, bottom_right, _, _, right, _, _] = handles[..] else { panic!("eight handles: {handles:?}") };
    assert!(top_left.x < 300.0 && bottom_right.x > 700.0 && (top_left.y..bottom_right.y).contains(&350.0), "{handles:?}");
    // A corner pulled away from the pivot scales both ways by as much.
    let scaled = |h: &Harness| peg_transform(h, peg).scale;
    h.drag_between(bottom_right, bottom_right + egui::vec2(80.0, 20.0));
    let both = scaled(&h);
    assert!((both[0] - both[1]).abs() < 1e-9 && both[0] > 1.1, "{both:?}");
    assert_eq!(h.app.session.history().undo_label(), Some("Scale Peg"));
    // The box follows.
    h.frame(vec![]);
    assert!(h.app.viewport.scale_handles[2].x > bottom_right.x + 20.0);
    // Not both alike, a side scales one way only.
    h.app.session.undo();
    h.app.tools.uniform = false;
    h.frame(vec![]);
    h.drag_between(right, right + egui::vec2(40.0, 25.0));
    let one = scaled(&h);
    assert!(one[0] > 1.05 && one[1] == 1.0, "{one:?}");
    // Elsewhere a drag still moves the peg.
    let before = peg_transform(&h, peg).position;
    h.drag_between(Pos2::new(480.0, 330.0), Pos2::new(520.0, 330.0));
    assert!(peg_transform(&h, peg).position[0] > before[0] + 1.0 && scaled(&h) == one);
    // Squashed and stretched, a side keeps the area, whichever way the link says.
    h.app.session.undo();
    h.app.session.undo();
    (h.app.tools.squash, h.app.tools.uniform) = (true, true);
    h.frame(vec![]);
    h.drag_between(right, right + egui::vec2(40.0, 25.0));
    let kept = scaled(&h);
    assert!(kept[0] > 1.05 && (kept[0] * kept[1] - 1.0).abs() < 1e-9, "{kept:?}");
}

#[test]
fn the_transform_tool_turns_a_peg_from_outside_a_corner_and_skews_it_by_a_side() {
    let mut h = Harness::new();
    // A cross, so that every side of the box has room between its handles.
    h.drag();
    h.drag_between(Pos2::new(500.0, 270.0), Pos2::new(500.0, 420.0));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.tools.tool = Tool::Transform;
    h.frame(vec![]);
    let handles = h.app.viewport.scale_handles.clone();
    let [top_left, top_right, bottom_right, ..] = handles[..] else { panic!("eight handles: {handles:?}") };

    // Just outside a corner the pointer is a turn, drawn as a curved arrow bulging out at
    // that corner, with no other pointer under it; inside, it is the cross that moves.
    let facing = |h: &mut Harness, at: Pos2| {
        h.frame(vec![Event::PointerMoved(at)]);
        assert_eq!((h.app.viewport.hover_handle, h.cursor), (Some(select::Handle::Rotate), egui::CursorIcon::None));
        h.app.viewport.turn_facing.to_degrees().round()
    };
    let bottom_left = handles[3];
    let corners = [top_left + egui::vec2(-12.0, -12.0), bottom_right + egui::vec2(12.0, 12.0), bottom_left + egui::vec2(-12.0, 12.0)];
    let faced = corners.map(|at| facing(&mut h, at));
    assert!(faced[0] < -100.0 && faced[0] > -170.0 && faced[1] > 10.0 && faced[1] < 80.0 && faced[2] > 100.0 && faced[2] < 170.0, "{faced:?}");
    h.frame(vec![Event::PointerMoved(Pos2::new(420.0, 300.0))]);
    assert_eq!((h.app.viewport.hover_handle, h.cursor), (None, egui::CursorIcon::Move));
    let outside = top_right + egui::vec2(12.0, -12.0);
    assert!((-80.0..-10.0).contains(&facing(&mut h, outside)), "the arrow as drawn, bulging up and to the right");
    h.drag_between(outside, outside + egui::vec2(-40.0, 60.0));
    let turned = peg_transform(&h, peg);
    assert!(turned.rotation.abs() > 1.0 && turned.scale == [1.0, 1.0] && turned.skew == 0.0, "{turned:?}");
    h.app.session.undo();
    h.frame(vec![]);

    // On the top, between its handles, it is a skew across: the skew alone changes.
    let on_top = Pos2::new(top_left.x + 40.0, top_left.y);
    h.frame(vec![Event::PointerMoved(on_top)]);
    assert_eq!(h.app.viewport.hover_handle, Some(select::Handle::Skew(0)));
    h.drag_between(on_top, on_top + egui::vec2(30.0, 0.0));
    let leant = peg_transform(&h, peg);
    assert!(leant.skew.abs() > 1.0 && leant.rotation == 0.0 && (leant.scale[0] - 1.0).abs() < 1e-9, "{leant:?}");
    h.app.session.undo();
    h.frame(vec![]);

    // On the right side, slid up, that side goes up with the pointer and the left side down,
    // about the pivot: the peg is turned, skewed and scaled to do it, in one step.
    let steps = h.app.session.history().entries().len();
    let on_right = Pos2::new(bottom_right.x, top_right.y + 40.0);
    h.frame(vec![Event::PointerMoved(on_right)]);
    assert_eq!(h.app.viewport.hover_handle, Some(select::Handle::Skew(1)));
    h.drag_between(on_right, on_right + egui::vec2(0.0, -60.0));
    let slid = peg_transform(&h, peg);
    assert!(slid.rotation.abs() > 1.0 && slid.skew.abs() > 1.0, "{slid:?}");
    assert_eq!(h.app.session.history().entries().len(), steps + 1);
    h.frame(vec![]);
    let now = h.app.viewport.scale_handles.clone();
    assert!((now[5].y - (handles[5].y - 60.0)).abs() < 1.0 && now[5].x == handles[5].x, "{handles:?} became {now:?}");
    assert!(now[7].y > handles[7].y + 5.0 && now[7].x == handles[7].x, "{handles:?} became {now:?}");
}

#[test]
fn a_pegs_scale_in_properties_goes_both_ways_alike_until_its_switch_is_off() {
    let mut h = Harness::new();
    run(&mut h, "peg.new");
    let peg = h.app.peg.expect("a new peg is selected");
    h.frame(vec![]);
    // It is below what the panel shows: the panel is scrolled to it.
    scroll_properties(&mut h, 200.0);
    let across = h.app.properties.drawn.fields[4];
    h.drag_between(across.center(), across.center() + egui::vec2(60.0, 0.0));
    let both = peg_transform(&h, peg).scale;
    assert!(both[0] > 1.1 && both[0] == both[1], "{both:?}");
    // The switch is beside the two values, which are where the panel has them now that
    // the scale is keyed, further down, and the panel is scrolled to them again.
    scroll_properties(&mut h, 200.0);
    let across = h.app.properties.drawn.fields[4];
    let switch = h.app.properties.drawn.uniform.expect("the scale has its switch");
    assert!(switch.left() > h.app.properties.drawn.fields[5].right() - 1.0 && (switch.center().y - across.center().y).abs() < 6.0);
    click(&mut h, switch.center());
    assert!(!h.app.tools.uniform);
    h.drag_between(across.center(), across.center() + egui::vec2(60.0, 0.0));
    let one = peg_transform(&h, peg).scale;
    assert!(one[0] > both[0] + 0.1 && one[1] == both[1], "{one:?}");
}

#[test]
fn several_pegs_in_hand_are_moved_and_scaled_together_by_the_transform_tool() {
    let mut h = Harness::new();
    // A stroke on each of two layers, each under a peg of its own.
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let first_peg = h.app.peg.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    run(&mut h, "peg.addParent");
    let second_peg = h.app.peg.unwrap();
    h.app.tools.tool = Tool::Transform;
    // The first clicked, the second clicked with Shift: both are in hand.
    click(&mut h, Pos2::new(500.0, 350.0));
    let on = Pos2::new(500.0, 250.0);
    let button = |pressed| Event::PointerButton { pos: on, button: PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT };
    h.frame(vec![Event::PointerMoved(on)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT), button(true)]);
    h.frame(vec![button(false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frame(vec![]);
    assert_eq!((h.app.layer, h.app.picked.len(), h.app.pegs_in_hand()), (Some(first), 2, vec![second_peg]));
    assert!(h.app.picked.contains(&second.0));
    // A drag moves both as far, as one step.
    h.drag_between(Pos2::new(480.0, 300.0), Pos2::new(540.0, 320.0));
    let (a, b) = (peg_transform(&h, first_peg).position, peg_transform(&h, second_peg).position);
    assert!(a[0] > 10.0 && (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Move Pegs"), &None));
    h.app.session.undo();
    assert_eq!((peg_transform(&h, first_peg).position, peg_transform(&h, second_peg).position), ([0.0, 0.0], [0.0, 0.0]), "one step");
    // The box is round both drawings: its top is the second's, a hundred points above
    // the first's, where with the first alone in hand it is round that one.
    h.frame(vec![]);
    h.frame(vec![]);
    let top = |h: &Harness| h.app.viewport.scale_handles.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
    let bottom = |h: &Harness| h.app.viewport.scale_handles.iter().map(|at| at.y).fold(f32::NEG_INFINITY, f32::max);
    assert!(top(&h) < 262.0 && bottom(&h) > 338.0, "{:?}", h.app.viewport.scale_handles);
    let both = h.app.picked.clone();
    h.app.picked = [first.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(top(&h) > 300.0, "{:?}", h.app.viewport.scale_handles);
    h.app.picked = both;
    // A corner of the box scales both, and the second moves from the first's pivot as it
    // grows: they are scaled as one thing.
    h.frame(vec![]);
    h.frame(vec![]);
    let corner = h.app.viewport.scale_handles[2];
    h.drag_between(corner, corner + egui::vec2(60.0, 15.0));
    let (a, b) = (peg_transform(&h, first_peg), peg_transform(&h, second_peg));
    assert!(a.scale[0] > 1.05 && a.scale == b.scale && a.position == [0.0, 0.0], "{a:?} {b:?}");
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Scale Pegs"), &None));
}

#[test]
fn the_transform_tool_moves_a_pegs_pivot_and_leaves_what_it_carries() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    // Turned and scaled, so that a pivot moved without care would move the drawing.
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "rotation": 30.0, "scale": [1.5, 0.8], "position": [20.0, -10.0] }));
    h.app.tools.tool = Tool::Transform;
    h.app.tools.pivot = true;
    h.frame(vec![]);
    let world = |h: &Harness| h.app.session.project().shots[0].world(Some(peg), 0).m;
    let (before, zoom) = (world(&h), f64::from(h.app.viewport.view.zoom));
    h.drag_between(Pos2::new(480.0, 330.0), Pos2::new(540.0, 300.0));
    let moved = peg_transform(&h, peg);
    // The pivot went as the pointer did, by sixty points across and thirty up on the
    // screen, taken back through the peg; and the peg carries all as it did.
    assert!(moved.pivot[0].hypot(moved.pivot[1]) * zoom > 20.0, "{:?}", moved.pivot);
    let after = world(&h);
    assert!(before.iter().zip(after).all(|(a, b)| (a - b).abs() < 1e-6), "{before:?} {after:?}");
    assert_eq!((moved.rotation, moved.scale, &h.app.error), (30.0, [1.5, 0.8], &None));
    // Let go near a corner of the box, the pivot is caught on it, and what the peg
    // carries still stays where it was.
    h.frame(vec![]);
    let corner = h.app.viewport.scale_handles[1];
    let pivot = h.app.viewport.pivot_on_screen.expect("the pivot is shown");
    h.drag_between(pivot, corner + egui::vec2(4.0, -3.0));
    h.frame(vec![]);
    let caught = h.app.viewport.pivot_on_screen.unwrap();
    assert!((caught - corner).length() < 0.5, "{caught:?} {corner:?}");
    assert!(world(&h).iter().zip(after).all(|(a, b)| (a - b).abs() < 1e-6));
    let moved = peg_transform(&h, peg);
    // One step; and with the tool back to moving, a drag moves the peg again.
    let steps = h.app.session.history().entries().len();
    h.app.tools.pivot = false;
    h.drag_between(Pos2::new(480.0, 330.0), Pos2::new(520.0, 330.0));
    assert!(world(&h).iter().zip(after).any(|(a, b)| (a - b).abs() > 1.0) && peg_transform(&h, peg).pivot == moved.pivot);
    assert_eq!(h.app.session.history().entries().len(), steps + 1);
}

#[test]
fn the_transform_tool_turns_about_a_temporary_pivot_and_leaves_the_pegs_own() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.tools.tool = Tool::Transform;
    h.app.tools.temp_pivot = true;
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    // The pivot dragged a hundred points to the right is the tool's, not the peg's.
    let pivot = h.app.viewport.pivot_on_screen.expect("the pivot is shown");
    let spot = pivot + egui::vec2(100.0, 0.0);
    h.drag_between(pivot, spot);
    assert!((h.app.viewport.pivot_on_screen.unwrap() - spot).length() < 0.5);
    assert_eq!((peg_transform(&h, peg), h.app.session.history().entries().len()), (Transform::default(), steps));
    // A peg with a box has no round handle: dragged from where it was, the peg is moved,
    // and dragged back.
    assert!(h.app.viewport.scale_handles.len() == 8, "the peg has its box");
    let (gone, below) = (spot + egui::vec2(56.0, 0.0), spot + egui::vec2(0.0, 56.0));
    h.drag_between(gone, below);
    assert_eq!((peg_transform(&h, peg).rotation, h.app.session.history().undo_label()), (0.0, Some("Move Peg")));
    h.drag_between(below, gone);
    let steps = h.app.session.history().entries().len();
    // Turned from just outside a corner of the box: about the temporary pivot, which stays
    // where it is on screen, so the peg is moved as well, in one step.
    let corners = &h.app.viewport.scale_handles[..4];
    let middle = corners.iter().fold(egui::Vec2::ZERO, |sum, at| sum + at.to_vec2()) / 4.0;
    let from = corners[0] + (corners[0] - middle.to_pos2()).normalized() * 12.0;
    let off = from - spot;
    h.drag_between(from, spot + egui::vec2(-off.y, off.x));
    let turned = peg_transform(&h, peg);
    assert!((turned.rotation - 90.0).abs() < 2.0 && turned.pivot == [0.0, 0.0], "{turned:?}");
    let world = h.app.session.project().shots[0].world(Some(peg), 0);
    let (sx, sy) = h.app.viewport.temp_pivot.map(|(_, at)| (at[0], at[1])).expect("the temporary pivot is kept");
    let kept = world.apply(iskra_drawing::Point::new(sx, sy));
    let first = iskra_drawing::Point::new(sx, sy);
    assert!((kept.x - first.x).abs() < 1e-6 && (kept.y - first.y).abs() < 1e-6, "{kept:?} {first:?}");
    assert_eq!(h.app.session.history().entries().len(), steps + 1);
    // Off, the pivot shown is the peg's again.
    h.app.tools.temp_pivot = false;
    h.frame(vec![]);
    assert!(h.app.viewport.temp_pivot.is_none());
}

#[test]
fn paste_pivot_puts_a_pegs_pivot_where_the_copied_one_is_and_leaves_what_it_carries() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let first = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": first.0, "rotation": 20.0, "pivot": [40.0, 10.0], "position": [5.0, 0.0] }));
    run(&mut h, "layer.new");
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    run(&mut h, "peg.addParent");
    let second = h.app.peg.unwrap();
    h.app.run("peg.setTransform", json!({ "peg": second.0, "rotation": -35.0, "scale": [1.2, 0.9], "position": [-30.0, 12.0] }));
    (h.app.tools.tool, h.app.tools.pivot) = (Tool::Transform, true);
    h.app.peg = Some(first);
    h.frame(vec![]);
    h.app.copy_pivot();
    let copied = h.app.clipboard.pivot.expect("the pivot is copied");
    h.app.peg = Some(second);
    h.frame(vec![]);
    let world = |h: &Harness| h.app.session.project().shots[0].world(Some(second), 0).m;
    let (before, steps) = (world(&h), h.app.session.history().entries().len());
    h.app.paste_pivot();
    let shot = &h.app.session.project().shots[0];
    let put = h.app.viewport.pivot_in_scene(shot, second, 0).unwrap();
    assert!((put[0] - copied[0]).abs() < 1e-6 && (put[1] - copied[1]).abs() < 1e-6, "{put:?} {copied:?}");
    assert!(before.iter().zip(world(&h)).all(|(a, b)| (a - b).abs() < 1e-6));
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps + 1, &None));
}

#[test]
fn a_click_in_the_viewport_passes_over_a_hidden_layer() {
    let mut h = Harness::new();
    // Two strokes in the same place, on two layers.
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag();
    h.app.tools.tool = Tool::Transform;
    click(&mut h, Pos2::new(500.0, 350.0));
    let top = h.app.layer.unwrap();
    let under = if top == first { second } else { first };
    // The one on top hidden, or switched off, which is the same, a click there finds the
    // one under it. With the Bones tool too.
    h.app.run("shot.setHidden", json!({ "node": top.0, "hidden": true }));
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.layer, &h.app.error), (Some(under), &None));
    h.app.run("shot.setHidden", json!({ "node": under.0, "hidden": true }));
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.layer, None, "on nothing seen, the click lets go of the layer");
    h.app.run("shot.setHidden", json!({ "node": under.0, "hidden": false }));
    h.app.layer = Some(top);
    run(&mut h, "tool.bones");
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.layer, Some(under));
}

#[test]
fn a_click_with_the_transform_tool_selects_the_layer_whose_drawing_is_under_it() {
    let mut h = Harness::new();
    // A stroke on the first layer along the middle, and one on a second, higher up.
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    h.app.tools.tool = Tool::Transform;
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.layer, h.app.peg, h.app.picked.iter().copied().collect::<Vec<_>>()), (Some(first), None, vec![first.0]));
    click(&mut h, Pos2::new(500.0, 250.0));
    assert_eq!(h.app.layer, Some(second));
    // A drag selects nothing.
    h.drag_between(Pos2::new(500.0, 350.0), Pos2::new(540.0, 350.0));
    assert_eq!(h.app.layer, Some(second));
    // The layer that was clicked is the one the tool then moves, by its peg.
    click(&mut h, Pos2::new(500.0, 350.0));
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    click(&mut h, Pos2::new(500.0, 250.0));
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!((h.app.layer, h.app.target_peg()), (Some(first), Some(peg)));
    // A click where nothing is painted lets it go: the tool has hold of nothing, its box
    // is gone, and a drag moves nothing. No layer is selected to draw on either.
    h.frame(vec![]);
    assert!(!h.app.viewport.scale_handles.is_empty());
    h.app.open_panel(Panel::Properties);
    h.frame(vec![]);
    assert!(!h.app.properties.drawn.bare, "Properties shows what is in hand");
    click(&mut h, Pos2::new(500.0, 300.0));
    h.frame(vec![]);
    assert_eq!((h.app.target_peg(), h.app.layer, h.app.picked.len(), h.app.viewport.scale_handles.len()), (None, None, 0, 0));
    // Properties shows nothing then, and the timeline no row selected.
    assert!(h.app.properties.drawn.bare && h.app.peg.is_none(), "nothing is selected");
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(500.0, 320.0), Pos2::new(540.0, 320.0));
    assert_eq!(h.app.session.history().entries().len(), steps);
    // Clicked again, it is in hand again; and Escape lets go as the click on nothing does.
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.target_peg(), Some(peg));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!((h.app.target_peg(), h.app.picked.len()), (None, 0));
}

#[test]
fn a_click_on_the_box_of_a_larger_peg_selects_a_small_drawing_under_it() {
    let mut h = Harness::new();
    // A long stroke under a peg, and a short one on another layer across the right side of
    // the box round it.
    h.drag();
    let large = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    run(&mut h, "layer.new");
    let small = h.app.layer.unwrap();
    h.drag_between(Pos2::new(704.0, 300.0), Pos2::new(704.0, 400.0));
    h.app.tools.tool = Tool::Transform;
    click(&mut h, Pos2::new(500.0, 350.0));
    assert_eq!(h.app.layer, Some(large));
    h.frame(vec![]);
    // The box's top right corner is on the short stroke: a click there selects it, where it
    // took the handle to scale and selected nothing.
    let handles = h.app.viewport.scale_handles.clone();
    let corner = handles.iter().copied().min_by(|a, b| (a.y - a.x).total_cmp(&(b.y - b.x))).unwrap();
    let on = Pos2::new(704.0, corner.y - 6.0);
    assert!((on - corner).length() < crate::viewport::HANDLE_REACH, "on the corner's handle: {handles:?}");
    (0..30).for_each(|_| h.frame(vec![]));
    click(&mut h, on);
    assert_eq!(h.app.layer, Some(small));
    // A drag there still scales.
    click(&mut h, Pos2::new(500.0, 350.0));
    h.frame(vec![]);
    let steps = h.app.session.history().entries().len();
    h.drag_between(on, on + egui::vec2(20.0, -20.0));
    assert_eq!((h.app.session.history().entries().len(), h.app.layer), (steps + 1, Some(large)));
}

#[test]
fn peg_selection_picks_the_peg_above_a_drawing_and_goes_up_on_a_second_click() {
    let mut h = Harness::new();
    h.drag();
    let layer = h.app.layer.unwrap();
    run(&mut h, "peg.addParent");
    let near = h.app.peg.unwrap();
    run(&mut h, "peg.addParent");
    let far = h.app.peg.unwrap();
    assert_ne!(near, far);
    h.app.tools.tool = Tool::Transform;
    h.app.tools.peg_select = true;
    click(&mut h, Pos2::new(500.0, 300.0));
    // The nearest peg, not the layer; then the one above it, which is the top. Clicked
    // away from the middle of the box's side, which scales.
    click(&mut h, Pos2::new(400.0, 350.0));
    assert_eq!((h.app.peg, h.app.target_peg(), h.app.picked.iter().copied().collect::<Vec<_>>()), (Some(near), Some(near), vec![near.0]));
    // Clicks soon after each other at one place would be a double click.
    let wait = |h: &mut Harness| (0..30).for_each(|_| h.frame(vec![]));
    wait(&mut h);
    click(&mut h, Pos2::new(400.0, 350.0));
    assert_eq!(h.app.peg, Some(far));
    wait(&mut h);
    click(&mut h, Pos2::new(400.0, 350.0));
    assert_eq!(h.app.peg, Some(far));
    // A drag then moves the peg that was picked, where a key goes.
    h.drag_between(Pos2::new(400.0, 350.0), Pos2::new(440.0, 350.0));
    assert!(peg_transform(&h, far).position[0] > 1.0 && peg_transform(&h, near).position == [0.0, 0.0]);
    // Off, the click selects the layer again.
    h.app.tools.peg_select = false;
    click(&mut h, Pos2::new(440.0, 350.0));
    assert_eq!((h.app.layer, h.app.peg), (Some(layer), None));
}

#[test]
fn an_in_between_slid_along_the_motion_path_times_the_way_and_the_others_follow() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "tool.transform");
    // Two keys: at the middle on frame 0, 120 points right on frame 6.
    run(&mut h, "key.add");
    h.app.tools.frame = 6;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(420.0, 300.0));
    let across = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).position[0];
    let start = across(&h, 0);
    let way = across(&h, 6) - start;
    assert!(way > 50.0 && (across(&h, 3) - start - way / 2.0).abs() < 1e-6, "{way}");
    let dot = |h: &Harness, frame: u32| h.app.viewport.path_dots.iter().find(|(at, _)| *at == frame).expect("the in-between is on the path").1;
    let key = |h: &Harness, frame: u32| h.app.viewport.path_keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the path").1;
    assert_eq!(h.app.viewport.path_dots.len(), 5);
    // The third in-between slid back to three tenths of the way, by thirds with the other
    // side left: the first two follow evenly, along the path, as one undo step; the frame
    // shown stays.
    h.app.prefs.breakdowns = crate::breakdown::Breakdowns { shown: true, rule: iskra_model::Spacing::Thirds, other_side: false };
    let (first, last) = (key(&h, 0), key(&h, 6));
    let steps = h.app.session.history().entries().len();
    h.drag_between(dot(&h, 3), first + (last - first) * 0.3 + egui::vec2(0.0, 6.0));
    assert_eq!(
        (h.app.session.history().entries().len(), h.app.session.history().undo_label(), h.app.tools.frame, &h.app.error),
        (steps + 1, Some("Space In-betweens"), 6, &None)
    );
    let moved: Vec<f64> = (1..6).map(|frame| (across(&h, frame) - start) / way).collect();
    assert!((moved[2] - 0.3).abs() < 0.02, "{moved:?}");
    assert!((moved[0] - moved[2] / 3.0).abs() < 1e-6 && (moved[1] - moved[2] * 2.0 / 3.0).abs() < 1e-6, "{moved:?}");
    assert!((moved[3] - 4.0 / 6.0).abs() < 1e-6 && (moved[4] - 5.0 / 6.0).abs() < 1e-6, "the other side stays: {moved:?}");
    // The keys did not move, and the path is where it was.
    assert!((across(&h, 6) - start - way).abs() < 1e-6);
    assert!((dot(&h, 3).y - first.y).abs() < 1.0);
}

/// A keyframe's square on the motion path and its mark on the timeline are picked
/// together: a click on either picks it, and the square is filled in the accent.
#[test]
fn a_keyframe_picked_on_the_motion_path_is_picked_on_the_timeline_and_the_other_way() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "tool.transform");
    run(&mut h, "key.add");
    h.app.tools.frame = 6;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(420.0, 300.0));
    let key = |h: &Harness, frame: u32| h.app.viewport.path_keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the path").1;
    assert!(h.app.viewport.path_picked.is_empty());
    (0..30).for_each(|_| h.frame(vec![]));
    let first = key(&h, 0);
    click(&mut h, first);
    h.frame(vec![]);
    assert_eq!(h.app.timeline.picked_keys, vec![(timeline::Keyed::Peg(peg, None), 0)]);
    assert_eq!((h.app.tools.frame, h.app.viewport.path_picked.clone()), (6, vec![0]), "picked, and the playhead stays");
    // Picked on the timeline, on the peg's row or its Position row, it is filled on the path.
    h.app.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, Some(iskra_model::Channel::Position)), 6)];
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.path_picked, vec![6]);
    h.app.timeline.picked_keys.clear();
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.path_picked.is_empty());
}

#[test]
fn the_motion_path_stays_while_the_peg_is_moved_and_shows_how_it_will_be() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    run(&mut h, "tool.transform");
    // Two keys: at the middle on frame 0, 120 points right on frame 6.
    run(&mut h, "key.add");
    h.app.tools.frame = 6;
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 300.0), Pos2::new(420.0, 300.0));
    let key = |h: &Harness, frame: u32| h.app.viewport.path_keys.iter().find(|(at, _)| *at == frame).map(|(_, at)| *at);
    let (first, last) = (key(&h, 0).unwrap(), key(&h, 6).unwrap());
    // Held down, partway: away from the squares, so the peg is moved, not a key.
    let held = |h: &mut Harness, from: Pos2, by: egui::Vec2| {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(from + by * (step as f32 / 10.0))]);
        }
        h.frame(vec![]);
    };
    let let_go = |h: &mut Harness, at: Pos2| {
        h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        h.frame(vec![]);
    };
    let from = last + egui::vec2(0.0, 40.0);
    held(&mut h, from, egui::vec2(0.0, 50.0));
    // Animate on: the key under the playhead goes with the pointer, the other stays.
    assert_eq!(h.app.viewport.path_keys.len(), 2, "the path is still shown");
    assert!((key(&h, 6).unwrap() - last - egui::vec2(0.0, 50.0)).length() < 1.0, "{:?}", key(&h, 6));
    assert!((key(&h, 0).unwrap() - first).length() < 1.0);
    let_go(&mut h, from + egui::vec2(0.0, 50.0));
    assert!((key(&h, 6).unwrap() - last - egui::vec2(0.0, 50.0)).length() < 1.0, "and is so once let go");
    // Animate off: every key moves alike, as letting go will do.
    h.app.prefs.animate = false;
    let (first, last) = (key(&h, 0).unwrap(), key(&h, 6).unwrap());
    let from = last + egui::vec2(0.0, 40.0);
    held(&mut h, from, egui::vec2(30.0, 0.0));
    assert_eq!(h.app.viewport.path_keys.len(), 2);
    assert!((key(&h, 0).unwrap() - first - egui::vec2(30.0, 0.0)).length() < 1.0, "{:?}", key(&h, 0));
    assert!((key(&h, 6).unwrap() - last - egui::vec2(30.0, 0.0)).length() < 1.0);
    let_go(&mut h, from + egui::vec2(30.0, 0.0));
    assert!((key(&h, 0).unwrap() - first - egui::vec2(30.0, 0.0)).length() < 1.0, "{:?}", h.app.error);
}

#[test]
fn the_motion_path_shows_in_the_viewport_and_its_keys_and_handles_drag() {
    let mut h = Harness::new();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    run(&mut h, "tool.transform");
    assert!(h.app.viewport.path_keys.is_empty(), "a peg that is not animated has no path");
    // Three keys: at the middle, 100 points right and down on frame 10, 200 right on frame 20.
    run(&mut h, "key.add");
    for (frame, from, to) in [(10, Pos2::new(300.0, 300.0), Pos2::new(400.0, 400.0)), (20, Pos2::new(400.0, 400.0), Pos2::new(500.0, 300.0))] {
        h.app.tools.frame = frame;
        h.frame(vec![]);
        h.drag_between(from, to);
    }
    let position = |h: &Harness, frame: u32| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(frame).position;
    let key = |h: &Harness, frame: u32| h.app.viewport.path_keys.iter().find(|(at, _)| *at == frame).expect("the keyframe is on the path").1;
    let origin = key(&h, 0);
    assert_eq!(h.app.viewport.path_keys.len(), 3);
    assert!((key(&h, 10) - origin - egui::vec2(100.0, 100.0)).length() < 1.0 && (key(&h, 20) - origin - egui::vec2(200.0, 0.0)).length() < 1.0);

    // Clicking a keyframe's square picks it and leaves the playhead where it is; the
    // path's handles show there: level, since the keys before and after are level with
    // each other.
    let steps = h.app.session.history().entries().len();
    let middle = key(&h, 10);
    click(&mut h, middle);
    h.frame(vec![]);
    assert_eq!((h.app.tools.frame, h.app.session.history().entries().len()), (20, steps));
    // The keyframe's own commands, as Corner, are of the frame the playhead is on.
    h.app.tools.frame = 10;
    h.frame(vec![]);
    let (into, out) = h.app.viewport.bend_dots.expect("the keyframe under the playhead has handles");
    assert!(out.x > middle.x + 10.0 && (out.y - middle.y).abs() < 1.0 && into.x < middle.x - 10.0, "{into:?} {middle:?} {out:?}");

    // Dragging the leaving handle to straight under the key bends the path: the other
    // handle swings to straight above, and the peg now dips below the key after it.
    h.drag_between(out, middle + egui::vec2(0.0, 50.0));
    assert_eq!((h.app.session.history().undo_label(), &h.app.error), (Some("Bend Motion Path"), &None));
    let (into, out) = h.app.viewport.bend_dots.unwrap();
    assert!((out - middle - egui::vec2(0.0, 50.0)).length() < 1.5 && (into.x - middle.x).abs() < 1.5 && into.y < middle.y - 10.0, "{into:?} {out:?}");
    assert!(position(&h, 11)[1] > position(&h, 10)[1]);
    // At a corner the peg goes straight from key to key; smooth curves it again.
    run(&mut h, "key.corner");
    let halfway = |h: &Harness| (position(h, 5)[1] - (position(h, 0)[1] + position(h, 10)[1]) / 2.0).abs();
    assert!(halfway(&h) < 1e-6);
    // Its handles lie along the straight ways, to pull it into a curve by; pulling one
    // leaves the other side straight.
    let (_, out) = h.app.viewport.bend_dots.unwrap();
    h.drag_between(out, middle + egui::vec2(0.0, 50.0));
    assert!(halfway(&h) < 1e-6 && position(&h, 11)[1] > position(&h, 10)[1], "bent on the way out only");
    run(&mut h, "key.smooth");
    assert!(halfway(&h) > 1.0);
    assert!((h.app.viewport.bend_dots.unwrap().1.y - middle.y).abs() < 1.0);

    // Dragging the square of another frame's keyframe moves that keyframe, from here.
    let last = key(&h, 20);
    h.drag_between(last, last + egui::vec2(0.0, 80.0));
    assert_eq!((h.app.session.history().undo_label(), h.app.tools.frame), (Some("Move Peg"), 10));
    assert!((key(&h, 20) - last - egui::vec2(0.0, 80.0)).length() < 1.0 && (key(&h, 10) - middle).length() < 0.5);
}

#[test]
fn a_peg_is_flipped_from_its_properties() {
    let mut h = Harness::new();
    run(&mut h, "peg.new");
    let peg = h.app.peg.unwrap();
    h.frame(vec![]);
    // It is below what the panel shows: the panel is scrolled to it.
    scroll_properties(&mut h, 200.0);
    let flip = h.app.properties.drawn.flip_x.expect("Properties has Flip X");
    click(&mut h, flip.center());
    let scale = |h: &Harness| h.app.session.project().shots[0].peg(peg).unwrap().transform_at(0).scale;
    assert_eq!(scale(&h), [-1.0, 1.0], "mirrored across, not up and down: {:?}", h.app.error);
    h.frame(vec![]);
    // Keyed by the flip, the keyframe's Ease and Path show above it.
    let flip = h.app.properties.drawn.flip_x.expect("Properties has Flip X");
    click(&mut h, flip.center());
    assert_eq!(scale(&h), [1.0, 1.0]);
    // Flip Y mirrors it up and down, and alone.
    h.frame(vec![]);
    let flip = h.app.properties.drawn.flip_y.expect("Properties has Flip Y");
    click(&mut h, flip.center());
    assert_eq!(scale(&h), [1.0, -1.0], "mirrored up and down: {:?}", h.app.error);
    h.frame(vec![]);
    click(&mut h, flip.center());
    assert_eq!(scale(&h), [1.0, 1.0]);
}

#[test]
fn several_pegs_picked_are_set_together_in_properties() {
    let mut h = Harness::new();
    let pegs: Vec<PegId> = (0..2).map(|_| PegId(h.app.run_for("peg.new", json!({})).unwrap()["id"].as_u64().unwrap())).collect();
    h.app.run("peg.setTransform", json!({ "peg": pegs[0].0, "rotation": 10.0, "position": [5.0, 0.0] }));
    h.app.run("peg.setTransform", json!({ "peg": pegs[1].0, "rotation": 30.0, "position": [5.0, 0.0] }));
    (h.app.peg, h.app.layer) = (None, None);
    h.app.picked = pegs.iter().map(|peg| peg.0).collect();
    h.frame(vec![]);
    h.frame(vec![]);
    let pose = |h: &Harness, at: usize| h.app.session.project().shots[0].peg(pegs[at]).unwrap().transform_at(0);
    // Seven values: position across, which they share, and the rotation, which they don't.
    assert_eq!(h.app.properties.drawn.fields.len(), 7);
    let rotation = h.app.properties.drawn.fields[3];
    h.drag_between(rotation.center(), rotation.center() + egui::vec2(40.0, 0.0));
    h.frame(vec![]);
    let (one, two) = (pose(&h, 0), pose(&h, 1));
    assert!(one.rotation == two.rotation && one.rotation != 10.0 && one.rotation != 30.0, "{} {}", one.rotation, two.rotation);
    assert_eq!((one.position, two.position, h.app.session.history().undo_label()), ([5.0, 0.0], [5.0, 0.0], Some("Set Rotation")));
}

#[test]
fn reset_in_properties_puts_a_peg_at_rest_and_leaves_its_pivot() {
    let mut h = Harness::new();
    h.drag();
    run(&mut h, "peg.addParent");
    let peg = h.app.peg.unwrap();
    h.app.open_panel(Panel::Properties);
    let rest = iskra_model::Transform { pivot: [30.0, -20.0], ..Default::default() };
    let reset = |h: &mut Harness| {
        // Scrolled to the foot of the panel, where the button is.
        h.frame(vec![]);
        let panel = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).expect("Properties is shown").content;
        let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -2000.0));
        h.frame(vec![Event::PointerMoved(panel.center())]);
        h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
        (0..40).for_each(|_| h.frame(vec![]));
        let button = h.written("Reset").expect("the peg's Reset is painted").center();
        assert!(panel.contains(button), "{button:?} in {panel:?}");
        click(h, button);
        h.frame(vec![]);
    };
    h.app.run(
        "peg.setTransform",
        json!({ "peg": peg.0, "frame": 0, "position": [40.0, 10.0], "rotation": 25.0, "scale": [2.0, 0.5], "skew": 5.0, "pivot": rest.pivot, "depth": 12.0 }),
    );
    let steps = h.app.session.history().entries().len();
    reset(&mut h);
    assert_eq!((peg_transform(&h, peg), &h.app.error), (rest, &None));
    assert_eq!(h.app.session.history().entries().len(), steps + 1, "one step");
    // With only the pivot moved there is nothing to reset.
    reset(&mut h);
    assert_eq!((peg_transform(&h, peg), h.app.session.history().entries().len()), (rest, steps + 1));
    // Only its depth changed, and depth keeping its size: it is at rest all the same.
    h.app.prefs.keep_size = true;
    h.app.run("peg.setTransform", json!({ "peg": peg.0, "frame": 0, "depth": 50.0 }));
    reset(&mut h);
    assert_eq!((peg_transform(&h, peg), &h.app.error), (rest, &None));
}
