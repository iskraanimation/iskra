//! The Text tool, the Text panel and text layers.

use super::*;

#[test]
fn the_text_tool_puts_a_box_where_clicked_and_types_in_it() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.expect("the new text layer is in hand");
    run(&mut h, "tool.text");
    assert_eq!(h.app.tools.tool, Tool::Text);
    let texts = |h: &Harness| {
        let layer = h.app.session.project().layer(layer).unwrap();
        layer.drawing_at(0).map(|d| d.drawing.texts.iter().map(|t| (t.text.clone(), t.width.is_some())).collect::<Vec<_>>()).unwrap_or_default()
    };
    let middle = viewport_center(&h);
    click(&mut h, middle);
    assert_eq!(h.app.error, None);
    assert_eq!(texts(&h), vec![(String::new(), false)], "an empty box where it was clicked");
    assert!(h.app.viewport.text.editing.is_some());
    // Typed letters go to the box, not to the shortcuts: B would take the Brush.
    h.frame(vec![Event::Text("Hi b".to_string())]);
    h.frame(vec![]);
    assert_eq!((texts(&h)[0].0.as_str(), h.app.tools.tool), ("Hi b", Tool::Text));
    press(&mut h, Modifiers::NONE, Key::Backspace);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("x".to_string())]);
    h.frame(vec![]);
    assert_eq!(texts(&h)[0].0, "Hi \nx", "Backspace takes a letter, Enter breaks the line");
    // The typing is one step of the history: undone, the box is as it was made.
    assert_eq!(h.app.session.history().undo_label(), Some("Type Text"));
    press(&mut h, Modifiers::COMMAND, Key::Z);
    h.frame(vec![]);
    assert_eq!(texts(&h)[0].0, "");
    // Escape lets the box go, and a box let go empty is deleted.
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.frame(vec![]);
    assert!(h.app.viewport.text.editing.is_none());
    assert_eq!(texts(&h), vec![]);

    // A drag makes a box as wide as it was dragged.
    h.drag_between(middle + egui::vec2(-150.0, -100.0), middle + egui::vec2(150.0, -60.0));
    assert_eq!(texts(&h), vec![(String::new(), true)]);
    h.frame(vec![Event::Text("Wide".to_string())]);
    h.frame(vec![]);
    // A click elsewhere lets it go, kept, and makes another box there.
    click(&mut h, middle + egui::vec2(0.0, 150.0));
    assert_eq!(texts(&h), vec![("Wide".to_string(), true), (String::new(), false)]);
    // A click on the first goes back into it, the empty one deleted on the way.
    click(&mut h, middle + egui::vec2(-148.0, -92.0));
    h.frame(vec![]);
    assert_eq!(texts(&h), vec![("Wide".to_string(), true)]);
    let editing = h.app.viewport.text.editing.expect("typing in the first box again");
    assert_eq!(editing.index, 0);
    h.frame(vec![Event::Text("!".to_string())]);
    h.frame(vec![]);
    assert_eq!(texts(&h)[0].0, "!Wide", "the cursor where it was clicked, at the start");
}

#[test]
fn the_text_tool_says_it_needs_a_text_layer() {
    let mut h = Harness::new();
    h.frame(vec![]);
    // A text layer's row on the timeline says it is one.
    run(&mut h, "layer.newText");
    run(&mut h, "panel.timeline");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.timeline.row_icons.iter().any(|(_, icon)| *icon == "text"), "{:?}", h.app.timeline.row_icons);
    h.app.session.undo();
    h.frame(vec![]);
    run(&mut h, "tool.text");
    let middle = viewport_center(&h);
    click(&mut h, middle);
    let layer = h.app.session.project().shots[0].layers[0].clone();
    assert!(!layer.text && layer.drawing_at(0).is_none_or(|d| d.drawing.texts.is_empty()), "nothing is made on a drawing layer");
}

#[test]
fn the_text_tool_goes_up_and_down_its_lines_and_picks_a_word_by_a_double_click() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.text");
    let text = |h: &Harness| h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.texts[0].text.clone();
    let middle = viewport_center(&h);
    click(&mut h, middle);
    h.frame(vec![Event::Text("ab".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![Event::Text("cd".to_string())]);
    h.frame(vec![]);
    // From the end of the second line, up is the end of the first.
    press(&mut h, Modifiers::NONE, Key::ArrowUp);
    h.frame(vec![Event::Text("X".to_string())]);
    h.frame(vec![]);
    assert_eq!(text(&h), "abX\ncd");
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    h.frame(vec![Event::Text("Y".to_string())]);
    h.frame(vec![]);
    assert_eq!(text(&h), "abX\ncdY");
    // A double-click on the first line picks its word, and what is typed replaces it.
    let first_line = middle + egui::vec2(3.0, 6.0);
    click(&mut h, first_line);
    click(&mut h, first_line);
    h.frame(vec![Event::Text("Z".to_string())]);
    h.frame(vec![]);
    assert_eq!(text(&h), "Z\ncdY");
}

#[test]
fn the_text_panel_comes_with_the_tool_and_sets_the_box_typed_in_or_the_next() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.unwrap();
    assert!(!h.app.prefs.layouts.of(h.app.page).shows(Panel::Text));
    run(&mut h, "tool.text");
    assert!(h.app.prefs.layouts.of(h.app.page).shows(Panel::Text), "the Text panel is shown with the tool");
    // Its list draws, previews and all, over a few frames.
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert!(!h.app.text_panel_previews().is_empty(), "previews of the fonts listed are made");
    let density = h.app.session.project().layer(layer).unwrap().density;
    let format = |h: &Harness| h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.texts[0].clone();

    // Without a box typed in, it is the next box's format: its size in the shot's pixels.
    let changed = |fields: Value| text_panel::Changed { fields: fields.as_object().unwrap().clone(), new_step: true, ..Default::default() };
    h.app.apply_text_change(changed(json!({ "size": 30.0, "align": "centre", "font": "Inter", "style": "SemiBold" })), None, None);
    assert_eq!(h.app.viewport.text.format.size, 30.0);
    let middle = viewport_center(&h);
    click(&mut h, middle);
    let made = format(&h);
    assert_eq!((made.format.size, made.format.align, made.format.style.as_str()), (30.0 * density, iskra_model::TextAlign::Centre, "SemiBold"));
    h.frame(vec![Event::Text("Hey".to_string())]);
    h.frame(vec![]);

    // With a box typed in, it is the box's, as one step for a change dragged on.
    let editing = h.app.viewport.text.editing.expect("typing");
    let steps = h.app.session.history().entries().len();
    h.app.apply_text_change(changed(json!({ "size": 40.0 })), Some((editing, density)), None);
    h.app.apply_text_change(text_panel::Changed { new_step: false, ..changed(json!({ "size": 50.0 })) }, Some((editing, density)), None);
    assert_eq!(format(&h).format.size, 50.0 * density);
    assert_eq!(h.app.session.history().entries().len(), steps + 1, "a dragged size is one step");
    assert_eq!(h.app.session.history().undo_label(), Some("Format Text"));
    // Kerning at the cursor, before the letter after it.
    h.app.apply_text_change(text_panel::Changed { kerning: Some(80.0), ..Default::default() }, Some((editing, density)), Some(1));
    assert_eq!(format(&h).kerning.get(&1), Some(&80.0));
    assert_eq!(format(&h).text, "Hey");
}

#[test]
fn a_text_layer_made_on_the_storyboard_page_is_a_board_and_is_typed_on_there() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.expect("the text layer is in hand");
    let shot = h.app.shot().unwrap().clone();
    assert!(shot.layer(layer).unwrap().text && shot.is_board(layer), "a board, as any layer made on the page");
    run(&mut h, "tool.text");
    let middle = viewport_center(&h);
    click(&mut h, middle);
    h.frame(vec![Event::Text("INT. DAY".to_string())]);
    h.frame(vec![]);
    let texts = h.app.session.project().layer(layer).unwrap().drawing_at(0).map(|d| d.drawing.texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
    assert_eq!(texts, Some(vec!["INT. DAY".to_string()]));
}

#[test]
fn a_text_is_placed_on_the_frame_given_a_background_and_turned_into_shapes() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.text");
    let middle = viewport_center(&h);
    click(&mut h, middle);
    h.frame(vec![Event::Text("Subtitle".to_string())]);
    h.frame(vec![]);
    let drawing = |h: &Harness| h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.clone();
    let editing = h.app.viewport.text.editing.unwrap();
    let density = h.app.session.project().layer(layer).unwrap().density;
    // At the bottom of the frame, in the middle, as a subtitle is: centred, inside the
    // title safe area, which is a tenth in from each side.
    h.app.apply_text_change(text_panel::Changed { place: Some([0.5, 1.0]), ..Default::default() }, Some((editing, density)), None);
    assert_eq!(h.app.session.history().undo_label(), Some("Place Text"));
    let placed = drawing(&h).texts[0].clone();
    let laid = iskra_drawing::lay_out(&placed, text_tool::fonts());
    let settings = h.app.session.project().settings.clone();
    let (width, height) = (f64::from(settings.width) * density, f64::from(settings.height) * density);
    assert_eq!(placed.format.align, iskra_model::TextAlign::Centre);
    assert!((placed.at[0] + laid.size[0] / 2.0).abs() < 1.0, "in the middle across: {:?}", placed.at);
    assert!((placed.at[1] + laid.size[1] - height * 0.4).abs() < 1.0, "on the bottom of the title safe area: {:?} of {width}x{height}", placed.at);
    // A background behind it.
    let changed = text_panel::Changed { fields: json!({ "background": 2 }).as_object().unwrap().clone(), new_step: true, ..Default::default() };
    h.app.apply_text_change(changed, Some((editing, density)), None);
    assert_eq!(drawing(&h).texts[0].format.background, Some(SwatchId(2)));
    assert!(!drawing(&h).layer(ArtLayerKind::ColourArt).unwrap().content.is_empty());
    // Cmd+Shift+T while it is typed in turns it into shapes, no longer text.
    assert!(commands::command("text.convertToShapes").is_some_and(|c| (c.enabled)(&h.app)));
    press(&mut h, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::T);
    h.frame(vec![]);
    assert_eq!(h.app.session.history().undo_label(), Some("Convert Text to Shapes"));
    let converted = drawing(&h);
    assert!(converted.texts.is_empty() && h.app.viewport.text.editing.is_none());
    assert_eq!(converted.own_shapes(ArtLayerKind::LineArt).len(), 8, "a shape for each letter of Subtitle");
    assert!(!(commands::command("text.convertToShapes").unwrap().enabled)(&h.app), "no text left to convert");
}

#[test]
fn the_box_typed_in_stays_while_the_text_panel_is_used_and_takes_the_swatch_picked() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.text");
    h.frame(vec![]);
    let middle = viewport_center(&h);
    click(&mut h, middle);
    h.frame(vec![Event::Text("Hi".to_string())]);
    h.frame(vec![]);
    let editing = h.app.viewport.text.editing.expect("typing");
    // A click in the Text panel, outside the view, keeps the box: the panel sets its format.
    let panel = tab(&h, Panel::Text);
    click(&mut h, panel.center() + egui::vec2(0.0, 120.0));
    assert_eq!(h.app.viewport.text.editing, Some(editing), "still typing in it");
    // A swatch picked in the palette colours it.
    h.app.tools.swatch = SwatchId(3);
    h.frame(vec![]);
    let swatch = h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.texts[0].format.swatch;
    assert_eq!(swatch, SwatchId(3));
    // Typed on, the letters still go to it.
    click(&mut h, middle + egui::vec2(2.0, 4.0));
    h.frame(vec![Event::Text("!".to_string())]);
    h.frame(vec![]);
    assert!(h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.texts[0].text.contains('!'));
}

#[test]
fn the_text_box_typed_in_is_resized_by_its_handles_and_moved_by_its_outline() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "layer.newText");
    let layer = h.app.layer.unwrap();
    run(&mut h, "tool.text");
    let middle = viewport_center(&h);
    click(&mut h, middle);
    h.frame(vec![Event::Text("one two three".to_string())]);
    h.frame(vec![]);
    let text = |h: &Harness| h.app.session.project().layer(layer).unwrap().drawing_at(0).unwrap().drawing.texts[0].clone();
    // On screen, a drawing's pixel is this many points.
    let scale = (h.app.viewport.view.zoom / h.app.session.project().layer(layer).unwrap().density as f32) as f64;
    let size = |h: &Harness| {
        let text = text(h);
        let laid = iskra_drawing::lay_out(&text, text_tool::fonts());
        [text.width.unwrap_or(laid.size[0]), laid.size[1].max(text.height.unwrap_or(0.0))]
    };
    let [width, height] = size(&h);
    let at = text(&h).at;
    // The frame and its handles are drawn a little outside the letters, clear of the cursor.
    let gap = text_tool::FRAME_GAP;
    // The right side's handle, dragged 60 points right: as much wider, its lines wrapping in it.
    let right = middle + egui::vec2((width * scale) as f32 + gap, (height * scale / 2.0) as f32);
    h.drag_between(right, right + egui::vec2(60.0, 0.0));
    assert_eq!(h.app.session.history().undo_label(), Some("Change Text Box"));
    let widened = text(&h);
    assert!((widened.width.unwrap() - width - 60.0 / scale).abs() < 2.0 / scale, "{:?} from {width}", widened.width);
    assert_eq!(widened.at, at, "the left side stays");
    assert_eq!(widened.text, "one two three", "nothing typed or picked");
    // The bottom's handle gives it a height.
    let [width, height] = size(&h);
    let bottom = middle + egui::vec2((width * scale / 2.0) as f32, (height * scale) as f32 + gap);
    h.drag_between(bottom, bottom + egui::vec2(0.0, 40.0));
    assert!((text(&h).height.unwrap() - height - 40.0 / scale).abs() < 2.0 / scale);
    // A drag on the top of its outline, between the handles, moves it.
    let top = middle + egui::vec2((width * scale / 4.0) as f32, -gap);
    h.drag_between(top, top + egui::vec2(30.0, 20.0));
    let moved = text(&h);
    assert!((moved.at[0] - at[0] - 30.0 / scale).abs() < 2.0 / scale && (moved.at[1] - at[1] - 20.0 / scale).abs() < 2.0 / scale, "{:?} from {at:?}", moved.at);
    assert_eq!(moved.width, widened.width, "moved, not resized");
    assert!(h.app.viewport.text.editing.is_some(), "still typing in it");
}
