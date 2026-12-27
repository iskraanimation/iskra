//! Scripts and the console, the log, retake notes, renaming.

use super::*;

/// The log has what was run and what went wrong, and its panel opens beside the timeline.
#[test]
fn the_log_says_what_was_run_and_what_went_wrong_and_opens_by_the_timeline() {
    let mut h = Harness::new();
    // The pen and the strokes are not said unless the log is to have them.
    h.app.log.clear();
    h.drag();
    assert_eq!(h.app.log.text().lines().count(), 1, "{}", h.app.log.text());
    h.app.prefs.log_strokes = true;
    h.app.log.clear();
    h.drag();
    h.app.run("no.suchCommand", json!({}));
    let failed = h.app.error.clone().expect("there is no such command");
    h.frame(vec![]);
    h.app.error = Some("The disk is full".to_string());
    h.frame(vec![]);
    h.frame(vec![]);
    let log = h.app.log.text();
    let said: Vec<&str> = log.lines().skip(1).map(|line| &line[11..]).collect();
    assert_eq!(
        said,
        ["pointer down: a mouse (no pen is reported)", "drawing.stroke", &format!("no.suchCommand: {failed}"), "The disk is full"],
        "each once: a failed command is not said again as the status bar's problem"
    );
    run(&mut h, "panel.log");
    h.frame(vec![]);
    let group = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Log)).expect("the Log panel is shown");
    assert!(group.panels.contains(&Panel::Timeline), "{:?}", group.panels);
}

#[test]
fn a_script_runs_from_the_console_or_a_file_as_one_undo_step_and_its_errors_are_logged() {
    let mut h = Harness::new();
    let layer = h.app.session.project().shots[0].layers[0].id.0;
    for frame in 0..3 {
        h.app.run("drawing.newDrawing", json!({ "layer": layer, "frame": frame, "name": format!("d{frame}") }));
    }
    let names = |h: &Harness| h.app.session.project().shots[0].layers[0].drawings.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&h), ["d0", "d1", "d2"]);
    let scripts = h.app.menu_bar().into_iter().find(|(menu, _)| menu == "Scripts").map(|(_, nodes)| nodes).expect("a Scripts menu");
    let titles: Vec<String> = scripts.iter().filter_map(|node| if let menus::MenuNode::Item(item) = node { Some(item.title.clone()) } else { None }).collect();
    assert_eq!(titles, ["Run Script File…", "Script Console", "Reload Scripts", "Show Scripts Folder"]);
    run(&mut h, "script.console");
    h.frame(vec![]);
    assert!(h.app.dock_drawn.1.iter().any(|group| group.showing() == Some(Panel::ScriptConsole)), "the console is shown");

    h.app.script_console.code = "var l = iskra.run('project.get').shots[0].layers[0];\n\
            l.drawings.forEach(function (d, i) { iskra.run('drawing.rename', { layer: l.id, drawing: d.id, name: 'pose-' + (i + 1) }); });\n\
            print('renamed', l.drawings.length); l.drawings.length"
        .to_string();
    h.app.log.clear();
    h.app.run_console();
    h.frame(vec![]);
    assert_eq!(names(&h), ["pose-1", "pose-2", "pose-3"]);
    assert_eq!(h.app.session.history().undo_label(), Some("Script Console"), "one step for the three renames");
    assert_eq!(h.app.script_console.said(), ["› Script Console", "renamed 3", "= 3"]);
    assert!(h.app.log.text().contains("Script Console: renamed 3"), "{}", h.app.log.text());
    run(&mut h, "edit.undo");
    assert_eq!(names(&h), ["d0", "d1", "d2"]);
    // A script sees what is in hand: the layer and the frame.
    h.app.tools.frame = 2;
    h.app.script_console.code = "[iskra.layer.drawingAt(iskra.frame).name, iskra.shot.name, iskra.tool]".to_string();
    h.app.run_console();
    assert_eq!(h.app.script_console.said().last().map(String::as_str), Some("= [\"d2\",\"Shot_01\",\"brush\"]"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.js");
    std::fs::write(&path, "print('start');\niskra.run('drawing.rename', { layer: 0, drawing: 0, name: 'x' });").unwrap();
    h.app.run_script_file(&path);
    let error = h.app.error.clone().expect("the script failed");
    assert!(error.starts_with("broken.js:2:"), "{error}");
    assert!(h.app.log.text().contains(&format!("script.run: {error}")), "{}", h.app.log.text());
    assert_eq!(h.app.script_console.said()[5..7], ["› broken.js".to_string(), "start".to_string()]);
    assert_eq!(h.app.session.history().redo_label(), Some("Script Console"), "a script that failed made no step");
    h.app.run_script_file(&dir.path().join("missing.js"));
    assert!(h.app.error.as_deref().is_some_and(|why| why.starts_with("The script ")), "{:?}", h.app.error);
}

#[test]
fn the_scripts_folders_commands_are_in_the_menus_the_palette_and_the_shortcuts_table() {
    let dir = tempfile::tempdir().unwrap();
    let scripts = dir.path().join("scripts");
    std::fs::create_dir(&scripts).unwrap();
    std::fs::write(
        scripts.join("rename.js"),
        "iskra.command({ id: 'my.renameAll', title: 'Rename All Drawings', menu: 'drawing', run: () => {\n\
             iskra.layer.drawings.forEach((d, i) => d.rename('pose-' + (i + 1))); print('done'); } });",
    )
    .unwrap();
    std::fs::write(scripts.join("hello.js"), "print('hello from', iskra.shot.name)").unwrap();
    std::fs::write(scripts.join("broken.js"), "iskra.command({ id: 'nogroup', run: () => 1 })").unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(dir.path().join("preferences.json"));
    h.frame(vec![]);
    let listed: Vec<(&str, &str, commands::Menu)> = h.app.scripts.iter().map(|s| (s.id, s.title, s.menu)).collect();
    assert_eq!(listed, [("script.hello", "hello", commands::Menu::Scripts), ("my.renameAll", "Rename All Drawings", commands::Menu::Drawing)]);
    assert!(h.app.log.text().contains("scripts: broken.js:"), "{}", h.app.log.text());
    assert!(h.app.error.as_deref().is_some_and(|why| why.contains("broken.js")), "{:?}", h.app.error);

    let items = |h: &Harness, menu: &str| {
        let nodes = h.app.menu_bar().into_iter().find(|(title, _)| title == menu).map(|(_, nodes)| nodes).unwrap_or_default();
        nodes.into_iter().filter_map(|node| if let menus::MenuNode::Item(item) = node { Some(item.title) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(items(&h, "Drawing").last().map(String::as_str), Some("Rename All Drawings"));
    assert_eq!(items(&h, "Scripts"), ["Run Script File…", "Script Console", "Reload Scripts", "Show Scripts Folder", "hello"]);
    assert_eq!(commands::Palette::scripts("drawing rename", &h.app.scripts).iter().map(|s| s.id).collect::<Vec<_>>(), ["my.renameAll"]);

    let layer = h.app.session.project().shots[0].layers[0].id;
    h.app.layer = Some(layer);
    for frame in 0..2 {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    let ctx = h.ctx.clone();
    h.app.run_menu_command("my.renameAll", &ctx);
    let names: Vec<String> = h.app.session.project().shots[0].layers[0].drawings.iter().map(|d| d.name.clone()).collect();
    assert_eq!(names, ["pose-1", "pose-2"]);
    assert_eq!(h.app.session.history().undo_label(), Some("Rename All Drawings"));
    h.app.run_menu_command("script.hello", &ctx);
    assert_eq!(h.app.script_console.said()[2..], ["› hello".to_string(), "hello from Shot_01".to_string()]);

    // A key given to it in the Shortcuts table runs it.
    h.app.keys.bind("script.hello", keymap::Chord::pressed(egui::Key::H, egui::Modifiers::ALT), None);
    h.frame(vec![egui::Event::Key { key: egui::Key::H, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::ALT }]);
    assert_eq!(h.app.script_console.said().iter().filter(|line| *line == "› hello").count(), 2);

    // Taken out of the folder and read again, it is gone.
    std::fs::remove_file(scripts.join("hello.js")).unwrap();
    run(&mut h, "script.reload");
    assert_eq!(h.app.scripts.iter().map(|s| s.id).collect::<Vec<_>>(), ["my.renameAll"]);
}

#[test]
fn the_rename_panel_lists_what_it_finds_and_renames_it() {
    let mut h = Harness::new();
    let layer = h.app.session.project().shots[0].layers[0].id;
    h.app.run("layer.rename", json!({ "layer": layer.0, "name": "Arm_L" }));
    h.app.run("peg.new", json!({ "name": "Arm_L-P" }));
    let ctx = h.ctx.clone();
    h.app.run_menu_command("node.renameAll", &ctx);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.ctx.text_edit_focused(), "Find is ready to type in");
    h.frame(vec![Event::Text("_L$".to_string())]);
    assert_eq!(h.app.rename_panel.renaming.find, "_L$");
    assert!(h.app.rename_panel.listed.is_empty() && h.app.rename_panel.button.is_some_and(|(_, can)| !can));
    h.app.rename_panel.renaming.regex = true;
    h.app.rename_panel.renaming.replace = "_R".to_string();
    h.frame(vec![]);
    assert_eq!(h.app.rename_panel.listed, [("Arm_L".to_string(), "Arm_R".to_string())]);
    h.frame(vec![]);
    let (button, can) = h.app.rename_panel.button.unwrap();
    assert!(can);
    click(&mut h, button.center());
    assert_eq!(h.app.session.project().layer(layer).unwrap().name, "Arm_R");
    assert_eq!(h.app.session.history().undo_label(), Some("Rename Nodes"));
    // A name another node has can't be given.
    h.app.rename_panel.renaming.find = "^Arm_R$".to_string();
    h.app.rename_panel.renaming.replace = "Arm_L-P".to_string();
    h.frame(vec![]);
    assert!(h.app.rename_panel.listed.len() == 1 && h.app.rename_panel.button.is_some_and(|(_, can)| !can));
}

#[test]
fn a_retake_note_on_frame_42_is_written_at_the_playhead_marked_on_both_timelines_and_ticked_done() {
    let mut h = Harness::new();
    h.app.prefs.user_name = " Ana ".to_string();
    let shot = h.app.session.project().shots[0].id;
    h.app.run("shot.setDuration", json!({ "shot": shot.0, "frames": 48 }));
    let ctx = h.ctx.clone();
    h.app.run_menu_command("note.write", &ctx);
    assert!(h.app.prefs.layouts.of(h.app.page).shows(Panel::Notes) || h.app.prefs.detached.contains(&Panel::Notes));
    h.app.tools.frame = 41;
    h.app.notes_panel.writing = "The arm pops".to_string();
    h.frame(vec![]);
    let add = h.app.notes_panel.add_button.expect("the bar's button");
    click(&mut h, add.center());
    let notes = |h: &Harness| h.app.session.project().shots[0].notes.clone();
    let [note] = &notes(&h)[..] else { panic!("one note: {:?}", notes(&h)) };
    assert_eq!((note.frame, note.text.as_str(), note.author.as_str(), note.done), (41, "The arm pops", "Ana", false));
    assert!(h.app.notes_panel.writing.is_empty());

    // On the Animation page's timeline, a band over each note's frames; a click on one goes
    // to it. (Frame 42 lies past what the harness's timeline shows, so frame 6's is clicked.)
    h.app.run("note.add", json!({ "shot": shot.0, "frame": 5, "length": 2, "text": "Too slow" }));
    h.app.tools.frame = 20;
    h.frame(vec![]);
    let marked: Vec<u64> = h.app.timeline.note_marks.iter().map(|(id, _)| *id).collect();
    assert_eq!(marked, [2, 1], "in the order of their frames");
    let (_, band) = h.app.timeline.note_marks[0];
    click(&mut h, band.center());
    assert_eq!(h.app.tools.frame, 5);
    h.app.run("note.remove", json!({ "shot": shot.0, "note": 2 }));
    h.frame(vec![]);

    // Ticked done in the panel, it is listed no more, but with Show Done.
    let tick = h.app.notes_panel.tick(shot, 1).expect("listed");
    click(&mut h, tick.center());
    assert!(notes(&h)[0].done);
    assert_eq!(h.app.session.history().undo_label(), Some("Change Retake Note"));
    h.frame(vec![]);
    assert!(h.app.notes_panel.tick(shot, 1).is_none());
    h.app.notes_panel.show_done = true;
    h.frame(vec![]);
    assert!(h.app.notes_panel.tick(shot, 1).is_some());

    // On the storyboard's timeline, where the shot lies on the film from frame 0.
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    let marks: Vec<(ShotId, u64)> = h.app.storyboard_view.note_marks.iter().map(|(shot, id, _)| (*shot, *id)).collect();
    assert_eq!(marks, [(shot, 1)]);
    let band = h.app.storyboard_view.note_marks[0].2;
    assert!((band.left() - (h.app.storyboard_view.origin.x + 41.0 * 3.0)).abs() < 2.0, "{band:?}");
}

#[test]
fn a_scripts_dialog_is_shown_and_its_answer_runs_the_script_again() {
    let dir = tempfile::tempdir().unwrap();
    let scripts = dir.path().join("scripts");
    std::fs::create_dir(&scripts).unwrap();
    std::fs::write(
        scripts.join("rename.js"),
        "iskra.command({ id: 'my.rename', title: 'Rename Drawings…', run: () => {\n\
             var got = iskra.dialog({ title: 'Rename Drawings', fields: [{ name: 'prefix', value: 'pose' }, { name: 'layer', kind: 'layer' }] });\n\
             if (got === null) { print('cancelled'); return; }\n\
             got.layer.drawings.forEach((d, i) => d.rename(got.prefix + '-' + (i + 1))); print('renamed'); } });",
    )
    .unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(dir.path().join("preferences.json"));
    h.frame(vec![]);
    let layer = h.app.session.project().shots[0].layers[0].id;
    h.app.layer = Some(layer);
    for frame in 0..2 {
        h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": frame }));
    }
    let names = |h: &Harness| h.app.session.project().shots[0].layers[0].drawings.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
    let steps = h.app.session.history().entries().len();

    h.app.run_script_command("my.rename");
    let asking = h.app.script_dialog.as_ref().expect("the dialog is up");
    assert_eq!(asking.values(), json!({ "prefix": "pose", "layer": layer.0 }), "the layer in hand");
    assert_eq!((h.app.session.history().entries().len(), h.app.script_console.said().len()), (steps, 0), "nothing done yet");
    // Drawn over the window, which runs no shortcut meanwhile.
    h.frame(vec![Event::Key { key: egui::Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }]);
    assert_eq!(h.app.session.history().entries().len(), steps);
    assert!(h.app.script_dialog.is_some());

    let mut asking = h.app.script_dialog.take().unwrap();
    asking.set("prefix", json!("walk"));
    let values = asking.values();
    h.app.answer_script_dialog(asking, script_dialog::Answer::Given(values));
    assert_eq!(names(&h), ["walk-1", "walk-2"]);
    assert_eq!(h.app.session.history().undo_label(), Some("Rename Drawings…"));
    assert_eq!(h.app.script_console.said(), ["› Rename Drawings…", "renamed"]);

    // Escape cancels it: the script is told, and changes nothing.
    h.app.run_script_command("my.rename");
    h.frame(vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    assert!(h.app.script_dialog.is_none());
    assert_eq!(h.app.script_console.said()[2..], ["› Rename Drawings…".to_string(), "cancelled".to_string()]);
    assert_eq!(names(&h), ["walk-1", "walk-2"]);
}

#[test]
fn script_buttons_are_one_row_put_in_any_bar_and_run_their_commands() {
    let dir = tempfile::tempdir().unwrap();
    let scripts = dir.path().join("scripts");
    std::fs::create_dir(&scripts).unwrap();
    std::fs::write(scripts.join("hello.js"), "print('hello')").unwrap();
    let mut icon = Vec::new();
    let pixels = [[255u8, 0, 0, 255]; 4];
    image::write_buffer_with_format(
        &mut std::io::Cursor::new(&mut icon),
        pixels.as_flattened(),
        2,
        2,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .unwrap();
    std::fs::write(scripts.join("hello.png"), icon).unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(dir.path().join("preferences.json"));
    // A script's command, one of the app's with a title of the user's, one with an icon and
    // one whose script is gone.
    let button = |command: &str| buttons::ScriptButton { command: command.to_string(), ..Default::default() };
    h.app.prefs.script_buttons = vec![
        button("script.hello"),
        buttons::ScriptButton { title: Some("Console".to_string()), ..button("panel.scriptConsole") },
        buttons::ScriptButton { icon: Some(scripts.join("hello.png")), ..button("script.hello") },
        button("my.gone"),
    ];
    // Put in the viewport's bar as from a tab's menu, once though asked twice.
    for _ in 0..2 {
        let mut layout = h.app.prefs.bar(h.app.page, Panel::Viewport);
        layout.add(Panel::Viewport, "scripts");
        h.app.prefs.set_bar(h.app.page, Panel::Viewport, layout);
    }
    assert_eq!(h.app.prefs.bar(h.app.page, Panel::Viewport).added, ["scripts"]);
    // At the bar's start, where it is not scrolled out of sight.
    let mut layout = h.app.prefs.bar(h.app.page, Panel::Viewport);
    layout.put(&layout.parts(Panel::Viewport), "scripts", 0);
    h.app.prefs.set_bar(h.app.page, Panel::Viewport, layout);
    h.frame(vec![]);
    let drawn: Vec<(String, bool)> = h.app.button_row.drawn.iter().map(|(title, _, icon)| (title.clone(), *icon)).collect();
    let titled = |title: &str, icon| (title.to_string(), icon);
    assert_eq!(drawn, [titled("hello", false), titled("Console", false), titled("hello", true), titled("my.gone", false)]);

    let at = h.app.button_row.drawn[0].1.center();
    click(&mut h, at);
    assert_eq!(h.app.script_console.said(), ["› hello", "hello"]);
    // The gone one can't be clicked.
    let at = h.app.button_row.drawn[3].1.center();
    click(&mut h, at);
    assert_eq!(h.app.script_console.said().len(), 2);

    // Kept with the preferences, the one row for every bar.
    let read: prefs::Preferences = serde_json::from_value(serde_json::to_value(&h.app.prefs).unwrap()).unwrap();
    assert_eq!(read.script_buttons, h.app.prefs.script_buttons);
}

#[test]
fn with_log_timings_on_a_stroke_is_said_with_what_its_frames_took_and_what_the_project_holds() {
    let mut h = Harness::new();
    h.app.prefs.log_timings = true;
    h.frame(vec![]);
    h.app.log.clear();
    h.drag();
    let log = h.app.log.text();
    let stroke = log.lines().find(|line| line.contains("timings, a stroke of")).unwrap_or_else(|| panic!("the stroke is said: {log}"));
    assert!(stroke.contains("panel Viewport") && stroke.contains("viewport: pen input") && stroke.contains("drawing.stroke 1×"), "{stroke}");
    let state = log.lines().find(|line| line.contains("timings, as it stands:")).expect("and what the project holds");
    assert!(state.contains("1 shots, 1 layers, 1 drawings") && state.contains("undo steps") && state.contains("tile textures kept"), "{state}");
    // Off, nothing more is said.
    h.app.prefs.log_timings = false;
    h.frame(vec![]);
    h.app.log.clear();
    h.drag();
    assert!(!h.app.log.text().contains("timings"), "{}", h.app.log.text());
}
