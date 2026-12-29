//! The window itself: docking, workspaces, preferences, menus, shortcuts, the start window, saving.

use super::*;

#[test]
fn changes_are_autosaved_and_the_backup_stays_at_the_users_last_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Ball.iskra");
    let mut h = Harness::new();
    h.drag();
    assert!(h.app.would_lose_work(), "an untitled project with a stroke");
    assert_eq!(h.app.title, "Untitled • — Iskra");
    h.app.run("file.saveAs", json!({ "path": path }));
    h.frame(vec![]);
    assert_eq!(h.app.title, "Ball — Iskra");
    assert!(!h.app.would_lose_work());

    // With autosave off nothing is saved on its own.
    assert!(h.app.prefs.autosave && h.app.prefs.autosave_minutes == 1, "on by default, after a minute");
    h.app.prefs.autosave = false;
    let saved = h.app.session.project().clone();
    let backup = dir.path().join("Ball.backup.iskra");
    h.drag();
    let wait = |h: &mut Harness, seconds: usize| (0..seconds * 60).for_each(|_| h.frame(vec![]));
    wait(&mut h, 70);
    assert!(h.app.session.is_dirty() && h.app.would_lose_work());
    assert_eq!(h.app.title, "Ball • — Iskra");
    let on_disk = |path: &std::path::Path| iskra_store::SqliteStore::open_whole(path).unwrap().1;
    assert_eq!((on_disk(&path), on_disk(&backup)), (saved.clone(), saved.clone()));

    // With it on, changes are saved once they have waited the interval, and not before.
    h.app.prefs.autosave = true;
    h.frame(vec![]);
    assert!(!h.app.session.is_dirty(), "these had waited long enough");
    h.drag();
    wait(&mut h, 50);
    assert!(h.app.session.is_dirty(), "not saved the moment it changes…");
    wait(&mut h, 15);
    assert!(!h.app.session.is_dirty() && h.app.error.is_none(), "…but after a minute");
    assert_eq!(&on_disk(&path), h.app.session.project());
    assert_eq!(on_disk(&backup), saved, "the backup is still the version the user saved");
    h.drag();

    h.app.save_project(false);
    assert!(!h.app.session.is_dirty() && !h.app.would_lose_work());
    assert_eq!(h.app.error, None);
    assert_eq!(&on_disk(&dir.path().join("Ball.backup.iskra")), h.app.session.project(), "the backup is the last saved version");

    // What is on disk is the project with both strokes.
    let mut other = Session::new();
    other.execute("file.open", json!({ "path": path })).unwrap();
    other.execute("shot.load", Value::Null).unwrap();
    assert_eq!(other.project(), h.app.session.project());

    // Opened in the app, the shot on screen is loaded without being asked for.
    h.app.run("file.open", json!({ "path": path }));
    h.app.opened();
    assert_eq!(h.painted(), Some((0, 0)), "only the structure is read…");
    h.frame(vec![]);
    assert_eq!((h.app.session.project(), &h.app.error), (other.project(), &None), "…and the first frame loads the shot");
}

#[test]
fn an_old_project_opened_has_its_bitmap_made_plain_colour() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Old.iskra");
    let mut old = Harness::new();
    old.drag();
    // Its pixels are linked to the swatch they were painted with, as they were then.
    let palette = old.app.session.project().palette.clone();
    let of = old.app.layer.unwrap();
    old.app
        .session
        .edit("Old", |p| {
            let layer = p.layer_mut(of).unwrap();
            layer.free_colour.clear();
            for art in layer.drawings.iter_mut().flat_map(|entry| &mut Arc::make_mut(&mut entry.drawing).art_layers) {
                art.content = art.content.to_indexed(|colour| palette.nearest(colour).unwrap_or_default());
            }
            Ok(())
        })
        .unwrap();
    old.app.run("file.saveAs", json!({ "path": path }));
    let size = old.painted();
    let mut h = Harness::new();
    h.app.open_file(&path);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    h.select_layer();
    h.frame(vec![]);
    assert_eq!((h.app.session.project().has_old_art(), h.app.free_colour(), h.app.session.is_dirty()), (false, true, true));
    // The faintest pixels of its edge, under half a level of 255, are nothing in plain colour.
    let (was, is) = (size.unwrap(), h.painted().unwrap());
    assert!(was.0.abs_diff(is.0) <= 2 && was.1.abs_diff(is.1) <= 2, "with what was drawn: {was:?} and {is:?}");
}

#[test]
fn an_autosave_waits_for_the_pen_to_rest() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("file.saveAs", json!({ "path": dir.path().join("Ball.iskra") }));
    h.drag();
    let wait = |h: &mut Harness, seconds: f64| (0..(seconds * 60.0) as usize).for_each(|_| h.frame(vec![]));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let at = Pos2::new(400.0, 350.0);
    // A stroke is begun before it is due, and goes on past that.
    wait(&mut h, 55.0);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![button(at, true)]);
    wait(&mut h, 20.0);
    assert!(h.app.session.is_dirty(), "not while the pen is down");
    h.frame(vec![button(at, false)]);
    wait(&mut h, 1.0);
    assert!(h.app.session.is_dirty(), "nor at once when it lifts, when the next stroke may come");
    wait(&mut h, 1.0);
    assert!(!h.app.session.is_dirty(), "but once it has rested");
    // Stroke upon stroke with no rest between, it is saved all the same in the end.
    for _ in 0..300 {
        h.drag();
        wait(&mut h, 0.1);
        if h.app.session.is_dirty() {
            continue;
        }
        return;
    }
    panic!("never saved");
}

#[test]
fn the_undo_history_keeps_to_its_memory() {
    let mut h = Harness::new();
    h.app.prefs.undo_memory = 1;
    let begun = h.app.session.history().current();
    let entries = |h: &Harness| h.app.session.history().entries();
    // Each of these paints on tiles of its own state.
    for _ in 0..40 {
        h.drag();
    }
    h.frame(vec![]);
    let left = entries(&h);
    assert_eq!(left.len(), 20, "the latest twenty stay, whatever they take");
    assert_eq!((left[0].parent, left[19].index), (None, begun + 40), "the oldest left begins the history, and the others keep their index");
    let mut undone = 0;
    while h.app.session.history().can_undo() {
        h.app.run("edit.undo", Value::Null);
        h.frame(vec![]);
        undone += 1;
    }
    assert_eq!((undone, entries(&h).len()), (19, 20), "with steps undone nothing goes");
    assert!(h.app.session.history().can_redo() && h.painted().is_some());
    h.app.run("edit.gotoHistory", json!({ "index": 3 }));
    assert!(h.app.error.is_some() || h.app.session.history().current() == left[0].index, "one that went can't be gone to");
    // With room enough all of them stay.
    let mut h = Harness::new();
    (0..40).for_each(|_| h.drag());
    assert_eq!(entries(&h).len(), begun + 41);
}

#[test]
fn the_new_projects_resolution_names_have_room_for_their_whole_name() {
    let mut h = Harness::new();
    h.app.settings = Some(settings::Section::NewProjects);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let fields = h.app.preset_fields.clone();
    assert!(!fields.is_empty(), "the presets are listed");
    assert!(fields.iter().all(|field| field.width() >= 200.0), "{fields:?}");
}

#[test]
fn the_tool_properties_panel_has_the_bars_settings_in_two_columns() {
    let mut h = Harness::new();
    let (green, blue) = ([10, 200, 150, 255], [20, 40, 230, 255]);
    h.app.prefs.recent_colours = vec![green, blue];
    run(&mut h, "panel.toolProperties");
    h.frame(vec![]);
    h.frame(vec![]);
    let group = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::ToolProperties)).expect("the panel is shown").clone();
    // The chips are below what the panel shows: it is scrolled to them.
    h.frame(vec![Event::PointerMoved(group.content.center())]);
    let (unit, delta) = (egui::MouseWheelUnit::Point, egui::vec2(0.0, -100.0));
    h.frame(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    // The bar is drawn first, then the panel: the chips last recorded are the panel's.
    let chip = *h.app.recent_chips.get(1).expect("two chips in the panel");
    assert!(group.content.contains_rect(chip), "{chip:?} in {:?}", group.content);
    assert!(chip.top() > group.content.top() + 20.0, "the art layers, what is shown and the colour are rows of their own: {chip:?}");
    assert!(chip.left() > group.content.left() + form::NAME_WIDTH, "after the column of names, as in Properties: {chip:?}");
    click(&mut h, chip.center());
    assert_eq!((h.app.tools.free, &h.app.error), (Some(blue), &None));
    // The bar over the viewport stays.
    h.app.close_panel(Panel::ToolProperties);
    h.frame(vec![]);
    let chip = *h.app.recent_chips.first().expect("the chips in the bar");
    assert!(!group.content.contains_rect(chip) && chip.top() < 80.0, "{chip:?}");
}

#[test]
fn a_changed_preference_is_written_to_the_users_file() {
    use crate::prefs::NewDrawingHold;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    h.frame(vec![]);
    assert!(!path.exists(), "nothing changed, nothing written");
    h.app.prefs.new_drawing_hold = NewDrawingHold::Frames(1);
    h.frame(vec![]);
    assert_eq!(Preferences::load(&path), h.app.prefs);
    assert_eq!(IskraApp::new(Session::new()).with_preferences(path.clone()).prefs.new_drawing_hold, NewDrawingHold::Frames(1), "and read at the next start");

    // The art layer in hand is the user's too, and is in hand at the next start.
    run(&mut h, "art.colourArt");
    h.frame(vec![]);
    assert_eq!(IskraApp::new(Session::new()).with_preferences(path.clone()).tools.art, ArtLayerKind::ColourArt);
    h.app.tools.free = Some([1, 2, 3, 255]);
    // Taken into the preferences on one frame, and written on the next.
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(IskraApp::new(Session::new()).with_preferences(path.clone()).tools.free, Some([1, 2, 3, 255]), "and the free colour in hand");

    // So is the drawing guide in hand, with its project: in hand when that is opened, and
    // not in another one.
    let file = dir.path().join("Ruled.iskra");
    h.app.run("file.saveAs", json!({ "path": file }));
    run(&mut h, "guide.addRuler");
    let ruler = h.app.viewport.guide.expect("the new ruler is in hand");
    run(&mut h, "file.save");
    h.frame(vec![]);
    let mut again = Harness::new();
    again.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!(again.app.viewport.guide, None, "another project");
    again.app.open_file(&file);
    again.frame(vec![]);
    assert_eq!((again.app.viewport.guide, again.app.guide_in_hand().map(|guide| guide.id), &again.app.error), (Some(ruler), Some(ruler), &None));
    // Put away, it is not taken in hand again.
    run(&mut again, "guide.putAway");
    again.frame(vec![]);
    assert_eq!(Preferences::load(&path).guide_in_hand, None);
}

#[test]
fn the_bars_snap_ripple_razor_and_playback_resolution_are_kept_when_the_app_closes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    let set = |app: &IskraApp| (app.switches.snap, app.switches.ripple, app.switches.razor);
    assert_eq!(set(&h.app), (true, false, false), "as they are at first");
    for now in [(false, true, true), (true, false, true), (false, true, false)] {
        (h.app.switches.snap, h.app.switches.ripple, h.app.switches.razor) = now;
        h.frame(vec![]);
        let again = IskraApp::new(Session::new()).with_preferences(path.clone());
        assert_eq!(set(&again), now);
    }
    assert_eq!(h.app.switches.resolution, bar::PlaybackResolution::Full, "as it is at first");
    h.app.switches.resolution = bar::PlaybackResolution::Third;
    h.frame(vec![]);
    let again = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!(again.switches.resolution, bar::PlaybackResolution::Third);
}

#[test]
fn the_start_window_is_drawn_from_the_first_frame_of_a_new_window() {
    // A context whose typefaces are not yet installed, as the app's is when it opens.
    let ctx = egui::Context::default();
    let mut app = IskraApp::new(Session::new()).with_start_window();
    // At the size the app's window opens at to show it, with a few recent projects.
    app.prefs.recent_files = (0..20).map(|at| std::path::PathBuf::from(format!("/projects/Shot {at}.iskra"))).collect();
    let size = egui::Vec2::from(app.prefs.start_size());
    for frame in 0..3 {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(f64::from(frame) / 60.0), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();
    }
    assert!(app.start.as_ref().is_some_and(|window| !window.drawn.is_empty()), "drawn, and not ended by a missing typeface");
    let drawn = app.start.as_ref().map(|window| window.drawn.clone()).unwrap_or_default();
    let open = drawn.iter().find(|(name, _)| name == "Open").map(|(_, rect)| *rect);
    assert!(open.is_some_and(|open| open.max.x <= size.x && open.max.y <= size.y), "it fits its window: {open:?} in {size:?}");
}

#[test]
fn the_start_window_makes_a_new_project_or_opens_a_recent_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_start_window();
    h.frame(vec![]);
    h.frame(vec![]);
    let button =
        |h: &Harness, name: &str| h.app.start.as_ref().and_then(|window| window.drawn.iter().find(|(drawn, _)| drawn == name)).map(|(_, rect)| rect.center());
    assert!(button(&h, "Open").is_some() && button(&h, "Cancel").is_some(), "the window is shown in place of the project's");
    // A new one: named, in a folder, at 4K and 25 frames a second.
    if let Some(window) = h.app.start.as_mut() {
        (window.name, window.folder, window.width, window.height, window.frame_rate) = ("Walk".to_string(), Some(dir.path().to_path_buf()), 3840, 2160, 25);
    }
    // Laid out again as it now is: a long folder does not widen it.
    h.frame(vec![]);
    h.frame(vec![]);
    let open = button(&h, "Open").unwrap();
    assert!(open.x < 1000.0, "inside the window");
    click(&mut h, open);
    assert!(h.app.start.is_none() && h.app.error.is_none(), "{:?}", h.app.error);
    let settings = h.app.session.project().settings.clone();
    assert_eq!((settings.width, settings.height, settings.frame_rate.num, settings.frame_rate.den), (3840, 2160, 25, 1));
    let saved = h.app.session.path().map(std::path::Path::to_path_buf).expect("saved");
    assert!(saved.is_file() && saved.starts_with(dir.path()) && saved.file_stem().is_some_and(|stem| stem == "Walk"), "{saved:?}");
    let new = &h.app.prefs.new_project;
    assert_eq!((new.folder.clone(), new.width, new.frame_rate), (Some(dir.path().to_path_buf()), 3840, 25), "what is offered next");
    // A new one of the same name in the same folder is refused, and says why.
    let again = |h: &mut Harness| {
        let prefs = h.app.prefs.clone();
        h.app = IskraApp::new(Session::new()).with_start_window();
        h.app.prefs = prefs;
    };
    again(&mut h);
    if let Some(window) = h.app.start.as_mut() {
        (window.name, window.folder) = ("Walk".to_string(), Some(dir.path().to_path_buf()));
    }
    h.frame(vec![]);
    h.frame(vec![]);
    let open = button(&h, "Open").unwrap();
    click(&mut h, open);
    assert!(h.app.start.as_ref().is_some_and(|window| window.problem.is_some()), "not saved over");
    // Again, from the start: the recent project, double-clicked, is opened.
    h.app.prefs.recent_files = vec![saved.clone()];
    let prefs = h.app.prefs.clone();
    h.app = IskraApp::new(Session::new()).with_start_window();
    h.app.prefs = prefs;
    h.frame(vec![]);
    h.frame(vec![]);
    let recent = button(&h, &saved.display().to_string()).expect("the recent project listed");
    for _ in 0..40 {
        h.frame(vec![]);
    }
    click(&mut h, recent);
    click(&mut h, recent);
    assert!(h.app.start.is_none() && h.app.session.path() == Some(saved.as_path()), "{:?}", h.app.error);
    // Or by *Browse…*, at the foot of the recent column, level with the buttons: the file
    // picked in the dialog is opened, listed or not.
    let prefs = h.app.prefs.clone();
    h.app = IskraApp::new(Session::new()).with_start_window();
    (h.app.prefs.recent_files, h.app.prefs.new_project) = (Vec::new(), prefs.new_project);
    h.frame(vec![]);
    h.frame(vec![]);
    let rect = |h: &Harness, name: &str| h.app.start.as_ref().and_then(|window| window.drawn.iter().find(|(drawn, _)| drawn == name)).map(|(_, rect)| *rect);
    let (browse, open) = (rect(&h, "Browse…").expect("Browse is drawn"), rect(&h, "Open").unwrap());
    assert!(browse.right() > 900.0 && (browse.center().y - open.center().y).abs() < 2.0, "bottom right, by Open: {browse:?} {open:?}");
    if let Some(window) = h.app.start.as_mut() {
        window.browsed = Some(saved.clone());
    }
    (0..40).for_each(|_| h.frame(vec![]));
    click(&mut h, browse.center());
    assert!(h.app.start.is_none() && h.app.session.path() == Some(saved.as_path()), "{:?}", h.app.error);
}

#[test]
fn the_start_window_grows_into_the_projects_window_where_it_was_left() {
    use egui::ViewportCommand as Command;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = IskraApp::new(Session::new()).with_start_window();
    (app.prefs.window_size, app.prefs.window_position, app.prefs.window_display) = (Some([1500.0, 900.0]), Some([2100.0, 140.0]), Some([1920.0, 1080.0]));
    let start = Pos2::new(620.0, 350.0);
    let display = egui::vec2(1920.0, 1080.0);
    for _ in 0..3 {
        window_frame(&ctx, &mut app, start, display);
    }
    // Asked for the new project, as *Open* does.
    app.start_asked(&ctx, start::Action::Create { name: "Walk".to_string(), folder: dir.path().to_path_buf(), width: 1920, height: 1080, frame_rate: 24 });
    let sent = window_frame(&ctx, &mut app, start, display);
    assert!(app.start.is_none());
    for wanted in [Command::Resizable(true), Command::InnerSize(egui::vec2(1500.0, 900.0)), Command::OuterPosition(Pos2::new(2100.0, 140.0))] {
        assert!(sent.contains(&wanted), "{wanted:?} in {sent:?}");
    }
    // There, on a display as large as it was: it stays, and its size and place are kept.
    let sent = window_frame(&ctx, &mut app, Pos2::new(2100.0, 140.0), display);
    assert!(app.placing.is_none() && !sent.iter().any(|command| matches!(command, Command::OuterPosition(_))));
    window_frame(&ctx, &mut app, Pos2::new(300.0, 200.0), display);
    window_frame(&ctx, &mut app, Pos2::new(300.0, 200.0), display);
    assert_eq!((app.prefs.window_position, app.prefs.window_size), (Some([300.0, 200.0]), Some([1000.0, 700.0])), "moved, it is kept where it was put");
    // Where the display it was on is now another size, it is centred on the main one.
    app.prefs.window_display = Some([2560.0, 1440.0]);
    app.placed_where_left();
    let mut sent = Vec::new();
    for _ in 0..=PLACING_FRAMES {
        sent = window_frame(&ctx, &mut app, Pos2::new(300.0, 200.0), display);
    }
    assert!(app.placing.is_none());
    assert!(sent.contains(&Command::OuterPosition(Pos2::new(460.0, 176.0))), "centred: {sent:?}");
}

#[test]
fn an_undo_of_a_change_to_another_layer_selects_it() {
    let mut h = Harness::new();
    h.drag();
    let first = h.app.layer.unwrap();
    run(&mut h, "layer.new");
    let second = h.app.layer.unwrap();
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 250.0));
    // Back on the first, a stroke there.
    h.app.layer = Some(first);
    h.drag_between(Pos2::new(300.0, 420.0), Pos2::new(700.0, 420.0));
    // The first undo is of the layer in hand: it stays.
    run(&mut h, "edit.undo");
    assert_eq!(h.app.layer, Some(first));
    // The second, of the other: it is selected.
    run(&mut h, "edit.undo");
    assert_eq!((h.app.layer, h.app.peg), (Some(second), None));
    // And a redo of the first's stroke selects the first again.
    run(&mut h, "edit.redo");
    run(&mut h, "edit.redo");
    assert_eq!(h.app.layer, Some(first));
}

#[test]
fn shortcuts_come_from_the_keymap_and_change_with_it() {
    let mut h = Harness::new();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    // Harmony's keys by default: tools on Alt, play on Shift+Enter.
    press(&mut h, alt, Key::E);
    assert_eq!(h.app.tools.tool, Tool::Eraser);
    press(&mut h, Modifiers::NONE, Key::B);
    assert_eq!(h.app.tools.tool, Tool::Eraser, "B alone is not Harmony's brush");
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.app.playing.is_none());
    press(&mut h, Modifiers::SHIFT, Key::Enter);
    assert!(h.app.playing.is_some());
    press(&mut h, Modifiers::SHIFT, Key::Enter);

    // The same commands on Animate's keys.
    h.app.prefs.keymap = "Animate".to_string();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::B);
    assert_eq!(h.app.tools.tool, Tool::Brush);
    press(&mut h, alt, Key::E);
    assert_eq!(h.app.tools.tool, Tool::Brush, "and no longer on Harmony's");
    press(&mut h, Modifiers::NONE, Key::F7);
    assert_eq!((cells(&h, 2).as_str(), h.app.session.history().undo_label()), ("1 1", Some("New Drawing")), "F7 makes a drawing on the current cell");

    // A command that can't run now ignores its shortcut: nothing is selected to delete.
    let steps = h.app.session.history().entries().len();
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((h.app.session.history().entries().len(), &h.app.error), (steps, &None));
    press(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(cells(&h, 2), "- -", "undo is on the system's key in every keymap");
}

#[test]
fn the_command_palette_finds_a_command_and_runs_it() {
    let mut h = Harness::new();
    press(&mut h, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::P);
    h.frame(vec![]);
    h.frame(vec![Event::Text("onion".to_string())]);
    // While the palette has the focus, typed keys are text, not shortcuts.
    h.app.prefs.keymap = "Animate".to_string();
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::E);
    assert_eq!(h.app.tools.tool, Tool::Brush);
    assert!(!h.app.display.onion);
    h.frame(vec![Event::Key { key: Key::Backspace, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.app.display.onion, "Enter runs the command that was found");
    h.frame(vec![]);
    press(&mut h, Modifiers::NONE, Key::E);
    assert_eq!(h.app.tools.tool, Tool::Eraser, "and the palette is closed again");
}

#[test]
fn panels_are_tabs_that_can_be_shown_dragged_elsewhere_and_closed() {
    let mut h = Harness::new();
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Palette* Brushes OnionSkin] / [Properties* ToolProperties Substitution Library History]))"
    );

    // Clicking a tab shows its panel.
    let brushes = tab(&h, Panel::Brushes).left_center() + egui::vec2(12.0, 0.0);
    click(&mut h, brushes);
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Palette Brushes* OnionSkin] / [Properties* ToolProperties Substitution Library History]))"
    );

    // Dragging it onto the right edge of the timeline splits the timeline's place.
    let timeline = h.app.dock_drawn.1.iter().find(|g| g.showing() == Some(Panel::Timeline)).unwrap().content;
    h.drag_between(brushes, timeline.right_center() - egui::vec2(30.0, 0.0));
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / ([Timeline* Curves] | [Brushes*])) | ([Palette OnionSkin*] / [Properties* ToolProperties Substitution Library History]))"
    );
    assert_eq!(h.app.tab_drag, None);
    // Dragging it onto another group's tabs makes it a tab there again, before the one it is dropped on.
    let from = tab(&h, Panel::Brushes).left_center() + egui::vec2(12.0, 0.0);
    let onto = tab(&h, Panel::OnionSkin).center();
    h.drag_between(from, onto);
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Palette Brushes* OnionSkin] / [Properties* ToolProperties Substitution Library History]))"
    );

    // The cross on a tab closes its panel; the Workspace menu's command brings it back.
    let cross = tab(&h, Panel::Palette).right_center() - egui::vec2(12.0, 0.0);
    click(&mut h, cross);
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Brushes* OnionSkin] / [Properties* ToolProperties Substitution Library History]))"
    );
    let toggle = commands::command("panel.palette").unwrap();
    assert!(!(toggle.checked.unwrap())(&h.app));
    (toggle.run)(&mut h.app, &h.ctx.clone());
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Brushes OnionSkin Palette*] / [Properties* ToolProperties Substitution Library History]))"
    );
}

#[test]
fn a_stack_too_narrow_for_its_tabs_leaves_some_out_and_never_the_showing_one() {
    let mut h = Harness::new();
    let has_tab = |h: &Harness, panel: Panel| h.app.dock_drawn.0.iter().any(|(tabbed, _)| *tabbed == panel);
    // The lower stack of the sidebar has four panels and no room for four tabs: the
    // showing one has its tab, and at least one other has none.
    let lower = [Panel::Properties, Panel::ToolProperties, Panel::Substitution, Panel::Library, Panel::History];
    let left_out: Vec<Panel> = lower.into_iter().filter(|panel| !has_tab(&h, *panel)).collect();
    assert!(has_tab(&h, Panel::Properties) && !left_out.is_empty() && left_out.len() < lower.len(), "{left_out:?}");
    let stack = h.app.dock_drawn.1.iter().find(|group| group.showing() == Some(Panel::Properties)).unwrap().rect;
    let tabs = h.app.dock_drawn.0.iter().filter(|(_, tab)| stack.contains(tab.center()));
    assert!(tabs.clone().count() >= 1 && tabs.clone().all(|(_, tab)| tab.right() <= stack.right() - 20.0), "room is left for the list's button");
    // Shown, by the Workspace menu or the stack's list, a panel that had none gets a tab.
    let hidden = left_out[0];
    h.app.toggle_panel(hidden);
    h.frame(vec![]);
    assert!(has_tab(&h, hidden) && lower.into_iter().any(|panel| !has_tab(&h, panel)));
    assert_eq!(h.app.dock_drawn.1.iter().filter(|group| group.showing() == Some(hidden)).count(), 1);
    // The upper stack has room for all of its own.
    assert!([Panel::Palette, Panel::Brushes, Panel::OnionSkin].into_iter().all(|panel| has_tab(&h, panel)));
}

#[test]
fn the_pages_are_in_the_middle_of_the_strip_at_the_foot_of_the_window() {
    let mut h = Harness::new();
    let icons = h.app.page_icons.clone();
    assert_eq!(icons.iter().map(|(page, _)| *page).collect::<Vec<_>>(), Page::ALL);
    let (first, last) = (icons[0].1, icons[3].1);
    assert!(((first.left() + last.right()) / 2.0 - 500.0).abs() < 1.0, "centred in a window 1000 points wide: {first:?} to {last:?}");
    assert!(first.width() >= PAGE_ICON && first.height() >= PAGE_ICON && first.bottom() <= 700.0 && first.top() > 640.0);
    // A click on a page's icon goes to the page; a page that is hidden has no icon.
    click(&mut h, icons[1].1.center());
    assert_eq!(h.app.page, Page::Storyboard);
    h.app.prefs.hidden_pages = vec![Page::Export];
    h.frame(vec![]);
    let icons = h.app.page_icons.clone();
    assert!(icons.len() == 3 && ((icons[0].1.left() + icons[2].1.right()) / 2.0 - 500.0).abs() < 1.0, "the three that are left, centred");
}

#[test]
fn projects_that_were_opened_or_saved_are_remembered_the_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    assert!(h.app.prefs.recent_files.is_empty(), "a project with no file is none to return to");
    let files: Vec<_> = ["First", "Second", "Third"].map(|name| dir.path().join(format!("{name}.iskra"))).to_vec();
    for file in &files {
        h.app.run("file.saveAs", json!({ "path": file }));
        h.frame(vec![]);
    }
    assert_eq!(h.app.prefs.recent_files, [files[2].clone(), files[1].clone(), files[0].clone()]);
    // Opened again, a file goes to the top, once.
    h.app.open_recent(&files[0]);
    h.frame(vec![]);
    assert_eq!((h.app.session.path(), &h.app.error), (Some(files[0].as_path()), &None));
    assert_eq!(h.app.prefs.recent_files, [files[0].clone(), files[2].clone(), files[1].clone()]);
    // No more than ten are kept.
    for n in 0..12 {
        h.app.run("file.saveAs", json!({ "path": dir.path().join(format!("More {n}.iskra")) }));
        h.frame(vec![]);
    }
    assert_eq!((h.app.prefs.recent_files.len(), h.app.prefs.recent_files[0].file_name().unwrap().to_str()), (10, Some("More 11.iskra")));
    assert!(!h.app.prefs.recent_files.contains(&files[1]));
}

#[test]
fn tab_shows_only_the_viewport_and_the_history_panel_goes_to_a_state() {
    let mut h = Harness::new();
    h.drag();
    h.app.tools.tool = Tool::Eraser;
    h.drag();
    (commands::command("panel.history").unwrap().run)(&mut h.app, &h.ctx.clone());
    h.frame(vec![]);
    // The History panel lists the states; the first is the project before the stroke.
    let panel = h.app.dock_drawn.1.iter().find(|g| g.showing() == Some(Panel::History)).unwrap().content;
    click(&mut h, panel.left_top() + egui::vec2(30.0, 16.0));
    assert_eq!((h.painted(), h.app.session.history().can_redo()), (None, true), "back at the original");

    let drawn = h.app.dock_drawn.1.len();
    press(&mut h, Modifiers::NONE, Key::Tab);
    assert!(h.app.view_only && h.app.dock_drawn.1.len() == 1 && drawn == 4);
    let whole = h.app.dock_drawn.1[0].content;
    press(&mut h, Modifiers::NONE, Key::Tab);
    assert!(!h.app.view_only && h.app.dock_drawn.1[0].content.width() < whole.width());
    (commands::command("panel.history").unwrap().run)(&mut h.app, &h.ctx.clone());
    (commands::command("workspace.reset").unwrap().run)(&mut h.app, &h.ctx.clone());
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Palette* Brushes OnionSkin] / [Properties* ToolProperties Substitution Library History]))"
    );
}

#[test]
fn a_layout_can_be_saved_as_a_workspace_and_returned_to() {
    let mut h = Harness::new();
    (commands::command("panel.timeline").unwrap().run)(&mut h.app, &h.ctx.clone());
    let no_timeline = h.app.prefs.layouts.animation.clone();
    (commands::command("workspace.save").unwrap().run)(&mut h.app, &h.ctx.clone());
    h.frame(vec![]);
    h.frame(vec![Event::Text("Clean view".to_string())]);
    // Typing a name is not pressing shortcuts: B is Animate's brush.
    h.app.prefs.keymap = "Animate".to_string();
    h.app.tools.tool = Tool::Eraser;
    h.frame(vec![Event::Text("B".to_string())]);
    press(&mut h, Modifiers::NONE, Key::B);
    assert_eq!(h.app.tools.tool, Tool::Eraser);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.app.prefs.workspaces.keys().collect::<Vec<_>>(), ["Clean viewB"]);
    assert!(h.app.naming_workspace.is_none());

    (commands::command("workspace.reset").unwrap().run)(&mut h.app, &h.ctx.clone());
    assert!(h.app.prefs.layouts.animation.contains(Panel::Timeline));
    h.app.prefs.layouts.animation = h.app.prefs.workspaces["Clean viewB"].clone();
    assert_eq!(h.app.prefs.layouts.animation, no_timeline);
    // Escape leaves the window without saving.
    (commands::command("workspace.save").unwrap().run)(&mut h.app, &h.ctx.clone());
    h.frame(vec![]);
    h.frame(vec![Event::Text("Other".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.app.naming_workspace.is_none() && h.app.prefs.workspaces.len() == 1);
}

#[test]
fn the_bottom_strips_list_of_shots_scrolls_when_it_is_longer_than_the_window() {
    let mut h = Harness::new();
    for at in 0..80 {
        h.app.run("shot.new", json!({ "name": format!("Shot {at:02}") }));
    }
    h.frame(vec![]);
    let button = h.app.shot_menu.expect("the shot's name is drawn");
    click(&mut h, button.center());
    h.frame(vec![]);
    assert!(egui::Popup::is_any_open(&h.ctx), "the list of shots is open");
    let (list, all) = h.app.shot_menu_list.expect("the list is drawn");
    let window = h.ctx.content_rect();
    assert!(list.top() >= window.top() && list.bottom() <= button.top(), "the list {list:?} fits above the strip, in {window:?}");
    assert!(all > list.height() + 100.0, "the list holds more than it shows ({all} in {list:?}), to scroll to");
}

#[test]
fn every_page_draws_and_the_bin_opens_items_on_their_pages() {
    let mut h = Harness::new();
    for page in ["page.media", "page.export", "page.storyboard", "page.animation"] {
        run(&mut h, page);
        h.frame(vec![]);
    }
    run(&mut h, "storyboard.new");
    assert_eq!((h.app.page, h.app.session.project().storyboards.len()), (Page::Storyboard, 2));
    let second = h.app.storyboard;
    run(&mut h, "shot.new");
    assert_eq!(h.app.session.project().storyboards[1].clips().len(), 1, "a new shot goes on the storyboard that is open");

    run(&mut h, "page.media");
    let first = h.app.session.project().storyboards[0].id;
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::OpenStoryboard(first)]);
    assert_eq!((h.app.page, h.app.storyboard != second), (Page::Storyboard, true));
    // Deleting the open shot, as the Media page does, falls back to one the project still has.
    let gone = h.app.shot.unwrap();
    h.app.run("shot.delete", json!({ "shot": gone.0 }));
    h.frame(vec![]);
    assert!(h.app.shot.is_some_and(|shot| shot != gone) && h.app.error.is_none(), "{:?}", h.app.error);
    // A page taken out of the bar is still reachable by its command.
    h.app.prefs.hidden_pages.push(Page::Export);
    run(&mut h, "page.export");
    assert_eq!(h.app.page, Page::Export);
}

#[test]
fn a_panel_can_be_detached_into_its_own_window_and_docked_again() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    h.app.run("drawing.newDrawing", json!({ "layer": h.app.layer.unwrap().0, "frame": 0 }));
    h.app.detach(Panel::Timeline);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(
        layout(&h),
        "(([Viewport* NodeView TopView SideView] / [Curves*]) | ([Palette* Brushes OnionSkin] / [Properties* ToolProperties Substitution Library History]))",
        "it has left the dock…"
    );
    assert!(!h.app.prefs.layouts.storyboard.contains(Panel::Timeline), "…on every page");
    // Without a second window to give it, it floats in the main one, and still works.
    let handle = h.app.timeline.hold_handles.first().expect("the timeline is drawn in its window").2.center();
    assert!(!h.app.dock_drawn.1.iter().any(|g| g.rect.contains(handle) && g.showing() == Some(Panel::Timeline)));
    h.drag_between(handle, handle + egui::vec2(32.0, 0.0));
    assert_eq!(cells(&h, 4), "1 1 1 -");

    let toggle = commands::command("panel.timeline").unwrap();
    assert!((toggle.checked.unwrap())(&h.app), "detached is still open");
    (toggle.run)(&mut h.app, &h.ctx.clone());
    assert_eq!(
        (layout(&h).as_str(), h.app.prefs.detached.len()),
        (
            "(([Viewport* NodeView TopView SideView] / [Timeline* Curves]) | ([Palette* Brushes OnionSkin] / [Properties* ToolProperties Substitution Library History]))",
            0
        )
    );
    // The last panel of a page can't leave it.
    run(&mut h, "page.media");
    h.app.close_panel(Panel::Pool);
    h.app.close_panel(Panel::Storage);
    h.app.close_panel(Panel::Preview);
    h.app.detach(Panel::Bin);
    assert!(h.app.prefs.detached.is_empty());
}

#[test]
fn saving_under_a_name_makes_the_projects_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.drag();
    h.app.save_project_as(&dir.path().join("Ball.iskra"));
    h.frame(vec![]);
    let file = dir.path().join("Ball").join("Ball.iskra");
    assert_eq!((&h.app.error, h.app.session.path(), h.app.name().as_str()), (&None, Some(file.as_path()), "Ball"));
    assert!(iskra_store::PROJECT_FOLDERS.iter().all(|folder| dir.path().join("Ball").join(folder).is_dir()));
    assert_eq!(h.app.prefs.recent_files, [file], "the file in the folder is the one remembered");
}

#[test]
fn the_animate_switch_is_one_on_every_page() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let checked = |h: &Harness| (commands::command("animate.toggle").unwrap().checked.unwrap())(&h.app);
    assert!(checked(&h), "on at the start");
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    assert!(checked(&h) && h.app.storyboard_view.animate, "the Storyboard page's is the same");
    run(&mut h, "animate.toggle");
    h.frame(vec![]);
    assert!(!checked(&h) && !h.app.prefs.animate);
    run(&mut h, "page.animation");
    h.frame(vec![]);
    assert!(!checked(&h) && !h.app.timeline.animate, "switched off there, it is off here");
    // At the next start it is as the settings say, whatever it was left at.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut prefs = Preferences { animate: false, ..Preferences::default() };
    prefs.save(&path).unwrap();
    let app = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert!(app.prefs.animate);
    prefs.animate_at_start = false;
    prefs.animate = true;
    prefs.save(&path).unwrap();
    assert!(!IskraApp::new(Session::new()).with_preferences(path).prefs.animate);
}

#[test]
fn the_interfaces_colours_are_listed_in_settings_and_kept_with_the_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    h.app.settings = Some(settings::Section::Interface);
    h.frame(vec![]);
    h.frame(vec![]);
    let listed: Vec<theme::Role> = h.app.colour_rows.iter().map(|(role, _)| *role).collect();
    assert_eq!(listed, theme::Role::ALL, "every colour has its row");
    // One set is what the interface is drawn with, in either appearance, and what is burned in.
    let green = Color32::from_rgb(20, 200, 90);
    h.app.prefs.colours.insert(theme::Role::Animate, green.to_srgba_unmultiplied());
    h.app.prefs.colours.insert(theme::Role::Guides, [200, 0, 200, 255]);
    h.app.prefs.colours.insert(theme::Role::Accent, [0, 120, 255, 255]);
    h.frame(vec![]);
    let theme = Theme::of(&h.ctx);
    assert_eq!((theme.colour(theme::Role::Animate), theme.accent), (green, Color32::from_rgb(0, 120, 255)));
    h.app.prefs.appearance = theme::Appearance::Light;
    h.frame(vec![]);
    assert_eq!((Theme::of(&h.ctx).dark, Theme::of(&h.ctx).colour(theme::Role::Animate)), (false, green));
    h.app.burn_what_is_shown();
    assert_eq!(h.app.export.settings.burn_in.guide_colour, [200, 0, 200]);
    // Kept in the preferences file; one taken back to its default is the theme's again.
    h.frame(vec![]);
    let read = IskraApp::new(Session::new()).with_preferences(path);
    assert_eq!(read.prefs.colours, h.app.prefs.colours);
    h.app.prefs.colours.remove(&theme::Role::Accent);
    h.frame(vec![]);
    assert_eq!(Theme::of(&h.ctx).accent, Theme::light().accent);
}

#[test]
fn the_settings_window_has_its_sections_and_keeps_or_fixes_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    h.frame(vec![]);
    // Cmd+, opens it at General; a click on a section's name shows that one.
    assert_eq!(h.app.keymap.chords(SETTINGS).first().map(|chord| String::from(*chord)), Some("Cmd+Comma".to_string()));
    run(&mut h, SETTINGS);
    h.frame(vec![]);
    assert_eq!(h.app.settings, Some(settings::Section::General));
    let interface = h.app.settings_sections.iter().find(|(section, _)| *section == settings::Section::Interface).expect("listed").1;
    click(&mut h, interface.center());
    assert_eq!(h.app.settings, Some(settings::Section::Interface));
    // Memory and GPU reads the machine's memory.
    let memory = h.app.settings_sections.iter().find(|(section, _)| *section == settings::Section::Memory).expect("listed").1;
    click(&mut h, memory.center());
    h.frame(vec![]);
    assert_eq!(h.app.settings, Some(settings::Section::Memory));
    assert!(h.app.system_memory.is_some_and(|(_, total, free)| total > 0 && free <= total), "{:?}", h.app.system_memory);
    // The project's Format is listed apart, under the project, and shown.
    let format = h.app.settings_sections.iter().find(|(section, _)| *section == settings::Section::Format).expect("listed").1;
    assert!(format.top() > memory.bottom());
    click(&mut h, format.center());
    assert_eq!((h.app.settings, &h.app.error), (Some(settings::Section::Format), &None));
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.app.settings, None);
    // Workspace changes not kept: the next start opens the pages as they were when that
    // was switched off, whatever was moved since.
    h.app.prefs.keep_layouts = false;
    h.app.prefs.fixed_layouts = Some(h.app.prefs.layouts.clone());
    let fixed = h.app.prefs.layouts.clone();
    h.app.close_panel(Panel::Properties);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.prefs.layouts != fixed);
    let read = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert_eq!(read.prefs.layouts, fixed);
    // Kept, it opens as it was left.
    h.app.prefs.keep_layouts = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let read = IskraApp::new(Session::new()).with_preferences(path);
    assert_eq!(read.prefs.layouts, h.app.prefs.layouts);
}

#[test]
fn a_key_pressed_in_shortcuts_binds_it_takes_it_and_is_kept_as_the_users_keymap() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(dir.path().join("preferences.json"));
    h.frame(vec![]);
    run(&mut h, SETTINGS);
    h.frame(vec![]);
    let shortcuts = h.app.settings_sections.iter().find(|(section, _)| *section == settings::Section::Shortcuts).expect("listed").1;
    click(&mut h, shortcuts.center());
    h.frame(vec![]);
    // Searched, the table shows the tools alone.
    h.app.shortcut_search = "eraser".to_string();
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.app.shortcut_rows.iter().all(|(id, _)| id.contains("eraser")), "{:?}", h.app.shortcut_rows);
    let eraser = h.app.shortcut_rows.iter().find(|(id, _)| *id == "tool.eraser").expect("the Eraser is listed").1;
    // A click, and the key pressed: the Eraser has the Brush's key, which runs nothing now.
    let tool = h.app.tools.tool;
    click(&mut h, eraser.center());
    assert_eq!(h.app.shortcut_capture, Some("tool.eraser"));
    press(&mut h, Modifiers::ALT, Key::B);
    h.frame(vec![]);
    assert_eq!((h.app.shortcut_capture, h.app.tools.tool), (None, tool));
    let key = |text| keymap::Chord::parse(text).unwrap();
    assert_eq!((h.app.keymap.chords("tool.eraser"), h.app.keymap.chords("tool.brush")), (&[key("Alt+B")][..], &[][..]));
    assert_eq!(h.app.shortcut_note.as_deref(), Some("Alt+B was taken from Brush"));
    // The preset is kept as the user's own, which is the keymap from now on.
    assert_eq!(h.app.prefs.keymap, "Harmony (mine)");
    assert!(dir.path().join("keymaps").join("Harmony (mine).json").is_file());
    // Escape while a key is waited for leaves the key, and the window, as they were.
    let eraser = h.app.shortcut_rows.iter().find(|(id, _)| *id == "tool.eraser").expect("the Eraser is listed").1;
    click(&mut h, eraser.center());
    assert_eq!(h.app.shortcut_capture, Some("tool.eraser"));
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.frame(vec![]);
    assert_eq!((h.app.shortcut_capture, h.app.settings), (None, Some(settings::Section::Shortcuts)));
    assert_eq!(h.app.keymap.chords("tool.eraser"), [key("Alt+B")]);
    // Shift goes down before the A it is held for, as a key of its own: it is waited through.
    let given = h.app.keymap.clone();
    click(&mut h, eraser.center());
    for (modifier, held) in
        [(Key::ShiftLeft, Modifiers::SHIFT), (Key::ControlLeft, Modifiers::CTRL), (Key::AltRight, Modifiers::ALT), (Key::SuperLeft, Modifiers::COMMAND)]
    {
        press(&mut h, held, modifier);
        h.frame(vec![]);
        assert_eq!(h.app.shortcut_capture, Some("tool.eraser"), "{modifier:?}");
    }
    press(&mut h, Modifiers::SHIFT, Key::A);
    h.frame(vec![]);
    assert_eq!((h.app.shortcut_capture, h.app.keymap.chords("tool.eraser")), (None, &[key("Shift+A")][..]));
    h.app.keymap = given;
    // On the Storyboard page alone, the Eraser has another key.
    h.app.shortcut_page = Some(Page::Storyboard);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let eraser = h.app.shortcut_rows.iter().find(|(id, _)| *id == "tool.eraser").expect("the Eraser is listed").1;
    click(&mut h, eraser.center());
    press(&mut h, Modifiers::ALT, Key::X);
    h.frame(vec![]);
    assert_eq!(h.app.keymap.on(Page::Storyboard).chords("tool.eraser"), [key("Alt+X")]);
    assert_eq!(h.app.keymap.on(Page::Animation).chords("tool.eraser"), [key("Alt+B")]);
    // Closed, the new key runs the Eraser on the Animation page.
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.app.page = Page::Animation;
    h.frame(vec![]);
    press(&mut h, Modifiers::ALT, Key::B);
    h.frame(vec![]);
    assert_eq!(h.app.tools.tool, Tool::Eraser);
    // What was changed is in the user's file.
    let read = keymap::Keymap::named("Harmony (mine)", Some(&dir.path().join("keymaps")));
    assert_eq!(read, h.app.keymap);
}

#[test]
fn the_bottom_strip_has_a_menu_of_the_shots_and_the_app_can_start_on_the_media_page() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let first = h.app.shot.unwrap();
    h.app.run("shot.rename", json!({ "shot": first.0, "name": "run 10" }));
    let second = ShotId(h.app.run_for("shot.new", json!({ "name": "Second" })).unwrap()["id"].as_u64().unwrap());
    h.app.run("shot.new", json!({ "name": "Run 2" }));
    h.app.set_shot(first);
    h.frame(vec![]);
    // The strip names the shot in hand, and lists the project's shots by name, A to Z.
    let listed = h.app.shot_names();
    let names: Vec<&str> = listed.iter().map(|(_, name, _)| name.as_str()).collect();
    assert_eq!(names, ["Run 2", "run 10", "Second"]);
    assert_eq!((listed[2].0, listed[2].2), (second, false));
    assert!(listed[1].0 == first && listed[1].2 && h.app.error.is_none());
    // Its name is a button at the right of the strip, which opens the list.
    let button = h.app.shot_menu.expect("the shot's name is drawn");
    let strip = h.app.page_icons[0].1;
    assert!(button.center().x > strip.right() && (button.center().y - strip.center().y).abs() < 12.0, "{button:?}");
    click(&mut h, button.center());
    assert!(egui::Popup::is_any_open(&h.ctx), "the list of shots is open");
    h.frame(vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    // Going to another is what choosing it there does.
    h.app.set_shot(second);
    h.frame(vec![]);
    assert!(h.app.shot_names()[2].2 && h.app.error.is_none());

    // The app starts in a shot unless it is told to start on the Media page; and there
    // only if the user has not taken that page out of the bar.
    assert_eq!(IskraApp::new(Session::new()).page, Page::Animation);
    assert_eq!(IskraApp::new(Session::new()).starting_on_media().page, Page::Media);
    let mut without = IskraApp::new(Session::new());
    without.prefs.hidden_pages.push(Page::Media);
    assert_eq!(without.starting_on_media().page, Page::Animation);
}

#[test]
fn the_drawing_menu_keeps_its_tools_rulers_palettes_brushes_and_drawings_in_menus_of_their_own() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let bar = h.app.menu_bar();
    let drawing = &bar.iter().find(|(title, _)| title == "Drawing").expect("a Drawing menu").1;
    let within: Vec<(&str, Vec<String>)> = drawing
        .iter()
        .filter_map(|node| match node {
            MenuNode::Menu { title, items, .. } => Some((
                title.as_str(),
                items
                    .iter()
                    .filter_map(|item| match item {
                        MenuNode::Item(entry) => Some(entry.id.clone()),
                        _ => None,
                    })
                    .collect(),
            )),
            _ => None,
        })
        .collect();
    let titles: Vec<&str> = within.iter().map(|(title, _)| *title).collect();
    assert_eq!(&titles[..5], ["Tools", "Ruler", "Palette", "Brush", "Drawing"]);
    let has = |title: &str, id: &str| within.iter().any(|(t, ids)| *t == title && ids.iter().any(|i| i == id));
    assert!(has("Tools", "tool.brush") && has("Ruler", "guide.addRuler") && has("Palette", "palette.add") && has("Brush", "brush.next"));
    assert!(has("Drawing", "drawing.newDrawing") && has("Drawing", "exposure.insert") && has("Drawing", "substitution.next"));
    // What is of the art layer stays in the menu itself, and is short.
    let top: Vec<&str> = drawing.iter().filter_map(|node| if let MenuNode::Item(entry) = node { Some(entry.id.as_str()) } else { None }).collect();
    assert!(top.contains(&"art.lineArt") && top.contains(&"drawing.makeVector") && top.len() < 15, "{top:?}");
    // A command in a menu within the menu is run by its id as before.
    h.app.run_menu_command("tool.eraser", &h.ctx.clone());
    assert_eq!(h.app.tools.tool, Tool::Eraser);
}

#[test]
fn the_file_menu_keeps_its_imports_in_an_import_menu() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let bar = h.app.menu_bar();
    let file = &bar.iter().find(|(title, _)| title == "File").expect("a File menu").1;
    let Some(MenuNode::Menu { items, .. }) = file.iter().find(|node| matches!(node, MenuNode::Menu { title, .. } if title == "Import")) else {
        panic!("an Import menu in {file:?}")
    };
    // The imports, named without the menu's own word, then a line and their options.
    let shown: Vec<String> = items
        .iter()
        .map(|item| match item {
            MenuNode::Item(entry) => entry.title.clone(),
            MenuNode::Separator => "-".to_string(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(shown, ["Media…", "Character…", "Skins…", "Rig…", "-", "Read the Layer's Pictures Again", "Add Skin From Folder…"]);
    let top: Vec<&str> = file.iter().filter_map(|node| if let MenuNode::Item(entry) = node { Some(entry.id.as_str()) } else { None }).collect();
    assert!(!top.iter().any(|id| id.ends_with(".import")), "{top:?}");
    // The command keeps its whole name elsewhere.
    assert_eq!(crate::commands::command("rig.import").unwrap().title(), "Import Rig…");
}

#[test]
fn the_menus_are_listed_for_a_menu_bar_outside_the_window_and_run_by_id() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let bar = h.app.menu_bar();
    let titles: Vec<&str> = bar.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(titles, ["File", "Edit", "Drawing", "Animation", "View", "Play", "Storyboard", "Scripts", "Workspace"]);
    // Everything that can be chosen, in the menus and in the menus within them.
    fn entries(nodes: &[MenuNode]) -> Vec<MenuEntry> {
        let of = |node: &MenuNode| match node {
            MenuNode::Item(entry) => vec![entry.clone()],
            MenuNode::Menu { items, .. } => entries(items),
            MenuNode::Separator | MenuNode::Note(_) => Vec::new(),
        };
        nodes.iter().flat_map(of).collect()
    }
    let all = |h: &Harness| h.app.menu_bar().iter().flat_map(|(_, nodes)| entries(nodes)).collect::<Vec<_>>();
    let entry = |h: &Harness, id: &str| all(h).into_iter().find(|entry| entry.id == id).unwrap_or_else(|| panic!("no {id}"));
    // A line is between two groups: never first, never last, never two together. Every
    // entry has a name and an id, and no two the same id, which is what it is run by.
    for (title, nodes) in &bar {
        let line = |node: &MenuNode| *node == MenuNode::Separator;
        assert!(!nodes.first().is_some_and(line) && !nodes.last().is_some_and(line), "{title}");
        assert!(nodes.windows(2).all(|pair| !line(&pair[0]) || !line(&pair[1])), "{title}");
    }
    let ids: Vec<String> = all(&h).into_iter().map(|entry| entry.id).collect();
    let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
    assert!(ids.len() == distinct.len() && all(&h).iter().all(|entry| !entry.id.is_empty() && !entry.title.is_empty()));
    assert_eq!(entry(&h, QUIT).title, "Quit");
    // About Iskra opens a window of its own, which Escape closes.
    assert!(entry(&h, ABOUT).enabled);
    run(&mut h, ABOUT);
    h.frame(vec![]);
    assert!(h.app.about_open);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!h.app.about_open);
    // Each says how it is now: with nothing done yet Undo can't run and says only Undo;
    // a command with a shortcut has it.
    let undo = entry(&h, "edit.undo");
    assert_eq!((undo.title.as_str(), undo.enabled, undo.checked, undo.shortcut.is_some()), ("Undo", false, None, true));
    h.drag();
    let undo = entry(&h, "edit.undo");
    assert!(undo.enabled && undo.title.starts_with("Undo ") && undo.title.len() > 5, "{undo:?}");
    // A command chosen there is run as the window's menus run it; one that can't run
    // now, or that is not known, does nothing.
    let layers = |h: &Harness| h.app.session.project().shots[0].layers.len();
    let before = layers(&h);
    h.app.run_menu_command("layer.new", &h.ctx.clone());
    assert_eq!((layers(&h), &h.app.error), (before + 1, &None));
    h.app.run_menu_command("edit.redo", &h.ctx.clone());
    h.app.run_menu_command("no.such", &h.ctx.clone());
    assert_eq!((layers(&h), &h.app.error), (before + 1, &None));
    // The settings that are picked from a list are in menus within the menus, each
    // marked where it is the one that is on, and are chosen the same way: a page out of
    // the bar and in again.
    let page = entry(&h, "page.Media");
    assert_eq!(page.checked, Some(true));
    h.app.run_menu_command("page.Media", &h.ctx.clone());
    assert!(entry(&h, "page.Media").checked == Some(false) && h.app.prefs.hidden_pages.len() == 1);
    h.app.run_menu_command("page.Media", &h.ctx.clone());
    assert!(h.app.prefs.hidden_pages.is_empty());
    // What the Settings window has is in no menu; with no recent files that menu can't
    // be opened.
    assert!(all(&h).iter().all(|entry| !["autosave", "scale.", "appearance.", "surround.", "project."].iter().any(|moved| entry.id.starts_with(moved))));
    let recent = bar[0].1.iter().find_map(|node| match node {
        MenuNode::Menu { title, enabled, .. } if title == "Open Recent" => Some(*enabled),
        _ => None,
    });
    assert_eq!(recent, Some(false));
    // Where the system shows the menus in a bar of its own, the window draws none.
    let top = |h: &mut Harness| {
        h.frame(vec![]);
        h.app.viewport.shown_in.map_or(0.0, |shown| shown.top())
    };
    let with = top(&mut h);
    h.app.set_system_menus(true);
    let without = top(&mut h);
    assert!(without < with - 10.0, "{without} against {with}");
}

#[test]
fn an_arrow_moves_the_cursor_in_a_name_being_edited_and_enter_keeps_it() {
    let mut h = Harness::new();
    let layer = h.app.session.project().shots[0].layers[0].id;
    h.app.run("layer.rename", json!({ "layer": layer.0, "name": "Arm" }));
    let name = |h: &Harness| h.app.session.project().layer(layer).unwrap().name.clone();
    let label = |h: &Harness| h.app.timeline.names.iter().find(|(node, _)| *node == Node::Layer(layer)).unwrap().1;
    for (key, kept) in [(Key::Enter, "Ax1rm"), (Key::Escape, "Ax1rm")] {
        // Long enough after the last click to be no third one.
        h.time += 2.0;
        h.frame(vec![]);
        let at = label(&h).left_center() + egui::vec2(6.0, 0.0);
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false, true, false] {
            h.frame(vec![button(pressed)]);
        }
        for _ in 0..3 {
            h.frame(vec![]);
        }
        assert!(h.ctx.text_edit_focused(), "a double click opens the field");
        let steps = h.app.session.history().entries().len();
        press(&mut h, Modifiers::NONE, Key::Home);
        press(&mut h, Modifiers::NONE, Key::ArrowRight);
        press(&mut h, Modifiers::NONE, Key::ArrowRight);
        press(&mut h, Modifiers::NONE, Key::ArrowLeft);
        h.frame(vec![Event::Text("x1".to_string())]);
        assert!(h.ctx.text_edit_focused(), "the arrows leave the field open");
        assert_eq!(h.app.session.history().entries().len(), steps);
        press(&mut h, Modifiers::NONE, key);
        assert_eq!(name(&h), kept);
    }
}

#[test]
fn egui_s_warning_of_an_id_clash_in_a_panel_is_kept_inside_it() {
    let ctx = egui::Context::default();
    ctx.options_mut(|options| options.warn_on_id_clash = true);
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0)));
    let panel = Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 150.0));
    let mut clips = Vec::new();
    let mut output = ctx.run_ui(RawInput { screen_rect, ..Default::default() }, |ui| {
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(panel));
        let debug = egui::LayerId::debug();
        let before = ctx.graphics(|layers| layers.get(debug).map_or(0, |shapes| shapes.next_idx().0));
        debug_kept_inside(&mut inside, |ui| {
            let id = egui::Id::new("twice");
            ui.interact(Rect::from_min_size(egui::pos2(110.0, 110.0), egui::vec2(10.0, 10.0)), id, egui::Sense::click());
            ui.interact(Rect::from_min_size(egui::pos2(150.0, 110.0), egui::vec2(10.0, 10.0)), id, egui::Sense::click());
        });
        clips =
            ctx.graphics(|layers| layers.get(debug).map(|shapes| shapes.all_entries().skip(before).map(|shape| shape.clip_rect).collect()).unwrap_or_default());
    });
    output.textures_delta.clear();
    assert!(!clips.is_empty(), "egui warned of the clash");
    assert!(clips.iter().all(|clip| panel.contains_rect(*clip)), "{clips:?}");
}

#[test]
fn the_storyboards_clips_are_coloured_by_scene_or_sequence_as_the_preferences_say() {
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let board = h.app.session.project().storyboards[0].id.0;
    let first = h.app.shot.unwrap();
    let second = ShotId(h.app.run_for("shot.new", json!({ "storyboard": board })).unwrap()["id"].as_u64().unwrap());
    h.app.run("shot.setScene", json!({ "shots": [first.0, second.0], "scene": "SC010" }));
    h.app.run("shot.setScene", json!({ "shots": [second.0], "sequence": "SQ01" }));
    h.frame(vec![]);
    assert_eq!(h.app.storyboard_view.clip_fills, [], "coloured by nothing to begin with");

    h.app.prefs.clip_colours.by = scenes::ColourBy::Scene;
    h.app.prefs.clip_colours.scenes.insert("SC010".to_string(), [10, 200, 30]);
    h.frame(vec![]);
    let green = egui::Color32::from_rgb(10, 200, 30);
    assert_eq!(h.app.storyboard_view.clip_fills, [(first, green), (second, green)]);
    assert_eq!(h.app.prefs.clip_colours.scenes.len(), 1, "taken back into the preferences");
    h.app.prefs.clip_colours.by = scenes::ColourBy::Sequence;
    h.frame(vec![]);
    let [r, g, b] = scenes::made("SQ01");
    assert_eq!(h.app.storyboard_view.clip_fills, [(second, egui::Color32::from_rgb(r, g, b))], "the first is in no sequence");
}
