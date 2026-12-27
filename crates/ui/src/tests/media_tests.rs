//! The Media page, the Preview panel and sound.

use super::*;

#[test]
fn the_media_page_inspects_and_previews_the_item_clicked_in_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    let picture = dir.path().join("sky.png");
    std::fs::write(&picture, iskra_io::encode_png(4, 2, &[[200, 100, 50, 255]; 8]).unwrap()).unwrap();
    let mut h = Harness::new();
    h.app.run("media.import", json!({ "paths": [picture] }));
    run(&mut h, "page.media");
    h.frame(vec![]);
    h.frame(vec![]);
    let media = h.app.session.project().media[0].id;
    let row = h.app.media.rows.iter().find(|(item, _)| *item == iskra_model::Item::Media(media)).map(|(_, rect)| rect.center()).expect("its row");
    assert!(h.app.preview.picture.is_none());
    click(&mut h, row);
    h.frame(vec![]);
    assert_eq!(h.app.media.picked, Some(iskra_model::Item::Media(media)));
    let shown = h.app.preview.picture.as_ref().map(|(of, texture)| (*of, texture.size()));
    assert_eq!(shown, Some(((media, 0), [4, 2])), "the picture is in the Preview panel");
    // The file painted over, Refresh in its menu has it read again.
    std::fs::write(&picture, iskra_io::encode_png(6, 2, &[[0, 100, 50, 90]; 12]).unwrap()).unwrap();
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Refresh(vec![media])]);
    h.frame(vec![]);
    assert_eq!(h.app.preview.picture.as_ref().map(|(of, texture)| (*of, texture.size())), Some(((media, 0), [6, 2])));
    // The inspector opens beside the pool, and shows it too.
    h.app.media.inspector = true;
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
}

#[test]
fn the_preview_panel_plays_the_shot_clicked_in_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    for compositor in [None, iskra_gpu::Compositor::headless()] {
        let on_card = compositor.is_some();
        let mut h = Harness::new();
        if let Some(compositor) = compositor {
            let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
            h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
        }
        h.drag();
        let shot = h.app.shot.unwrap();
        h.app.run("shot.setDuration", json!({ "frames": 12 }));
        run(&mut h, "page.media");
        h.app.media.picked = Some(iskra_model::Item::Shot(shot));
        h.frame(vec![]);
        h.frame(vec![]);
        let shown = |h: &Harness| h.app.preview.shot.as_ref().map(|shown| (shown.id(), shown.frame, shown.drawn)).expect("the shot is seen");
        assert_eq!(shown(&h), (shot, 0, true));
        assert_eq!(h.app.preview.shot.as_ref().unwrap().on_card(), on_card);
        // Played, it goes on by the time that passes, and round.
        let button = h.app.preview.bar.buttons[0].center();
        click(&mut h, button);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..120 {
            h.frame(vec![]);
            seen.insert(shown(&h).1);
        }
        assert_eq!(seen, (0..12).collect(), "every frame is come by, and none past its end");
        click(&mut h, button);
        let rested = shown(&h).1;
        (0..20).for_each(|_| h.frame(vec![]));
        assert_eq!(shown(&h).1, rested, "stopped, it stands");
        // Not seen, it is let go of.
        run(&mut h, "page.animation");
        (0..3).for_each(|_| h.frame(vec![]));
        assert!(h.app.preview.shot.is_none());
        // Not loaded, it is read from the file to look at, and stays so.
        let other = h.app.session.execute("shot.new", json!({})).unwrap()["id"].as_u64().map(ShotId).unwrap();
        h.app.set_shot(other);
        h.app.run("file.saveAs", json!({ "path": dir.path().join(format!("Film {on_card}.iskra")) }));
        let painted = h.app.session.project().shot(shot).unwrap().layers.clone();
        h.app.run("shot.unload", json!({ "shot": shot.0 }));
        run(&mut h, "page.media");
        h.app.media.picked = Some(iskra_model::Item::Shot(shot));
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(shown(&h).2 && !h.app.session.project().shot(shot).unwrap().loaded);
        let layers = h.app.preview.shot.as_ref().unwrap().layers();
        assert!(layers.iter().all(|layer| painted.contains(layer)) && layers.iter().any(|layer| !layer.drawings.is_empty()));
        assert_eq!(h.app.error, None);
    }
}

#[test]
fn a_shot_in_the_preview_panel_plays_with_its_sound_loops_and_is_muted() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&[0.5; 16_000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.app = std::mem::replace(&mut h.app, IskraApp::new(Session::new())).with_sound();
    let shot = h.app.shot.unwrap();
    let media = h.app.run_for("media.import", json!({ "paths": [line] })).unwrap()["media"][0].as_u64().unwrap();
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media, "track": 0, "start": 0 }));
    assert_eq!(h.app.error, None);
    run(&mut h, "page.media");
    h.app.media.picked = Some(iskra_model::Item::Shot(shot));
    h.frame(vec![]);
    h.frame(vec![]);
    let [play, looped, mute] = h.app.preview.bar.buttons.map(|rect| rect.center());
    let frame = |h: &Harness| h.app.preview.shot.as_ref().unwrap().frame;
    click(&mut h, play);
    assert_eq!((h.app.previewed(), h.app.sound.player.position()), (Some(shot), Some(0.0)));
    // Seen is what is heard: half a second on, at 24 frames a second.
    let mut out = vec![0.0f32; 2 * 4000];
    h.app.sound.player.fill(&mut out, 2, 8000);
    assert!(out[0] > 0.2, "its sound is heard");
    h.frame(vec![]);
    assert_eq!(frame(&h), 12);
    // Muted it goes on, silently.
    click(&mut h, mute);
    h.frame(vec![]);
    h.app.sound.player.fill(&mut out[..2 * 8], 2, 8000);
    assert!(h.app.previewed().is_some() && out[..16].iter().all(|sample| *sample == 0.0));
    click(&mut h, mute);
    h.frame(vec![]);
    // Round the loop, the sound starts again with the picture.
    let length = h.app.session.project().shot(shot).unwrap().played().1;
    h.app.sound.player.fill(&mut vec![0.0; 2 * (8000 * length as usize / 24 - 3900)], 2, 8000);
    h.frame(vec![]);
    assert!(frame(&h) < 2 && h.app.sound.player.position().is_some_and(|at| at < 0.1));
    // Not looped, it stops on its last frame, and plays again from its first.
    click(&mut h, looped);
    h.app.sound.player.fill(&mut vec![0.0; 2 * 8000 * 60], 2, 8000);
    h.frame(vec![]);
    assert_eq!((frame(&h), h.app.previewed(), h.app.sound.player.position()), (length - 1, None, None));
    click(&mut h, play);
    assert_eq!((frame(&h), h.app.sound.player.position()), (0, Some(0.0)));
    // The film played stops it, and it the film; and gone from sight, it is silent.
    run(&mut h, "playback.toggle");
    assert!(h.app.previewed().is_none() && h.app.playing.is_some());
    click(&mut h, play);
    assert!(h.app.previewed().is_some() && h.app.playing.is_none());
    run(&mut h, "page.animation");
    (0..3).for_each(|_| h.frame(vec![]));
    assert_eq!((h.app.previewed(), h.app.sound.player.position()), (None, None));
    assert_eq!(h.app.error, None);
}

#[test]
fn the_preview_panels_loop_and_mute_are_kept_when_the_app_closes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_preferences(path.clone());
    assert!(h.app.preview.bar.looping && !h.app.preview.bar.muted, "as they are at first");
    run(&mut h, "page.media");
    h.app.media.picked = h.app.shot.map(iskra_model::Item::Shot);
    (0..3).for_each(|_| h.frame(vec![]));
    let [_, looped, mute] = h.app.preview.bar.buttons.map(|rect| rect.center());
    click(&mut h, looped);
    click(&mut h, mute);
    h.frame(vec![]);
    let again = IskraApp::new(Session::new()).with_preferences(path);
    assert_eq!((again.preview.bar.looping, again.preview.bar.muted), (false, true));
}

#[test]
fn the_pool_on_a_page_with_no_bins_panel_has_the_bins_beside_it() {
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    h.app.run("bin.new", json!({ "name": "SHOTS" }));
    let bin = h.app.session.project().bins[0].id;
    h.app.run("item.setBin", json!({ "items": [iskra_model::Item::Shot(shot)], "bin": bin.0 }));
    assert_eq!((h.app.session.project().bin_of(iskra_model::Item::Shot(shot)), &h.app.error), (Some(bin), &None));
    // On the Animation page, which has no Bins panel, the pool shows Master and the bin.
    assert!(!h.app.prefs.layouts.animation.contains(Panel::Bin));
    h.app.open_panel(Panel::Pool);
    h.app.media.bin_rows.clear();
    h.frame(vec![]);
    h.frame(vec![]);
    let bin_row = |h: &Harness, of: Option<iskra_model::BinId>| h.app.media.bin_rows.iter().find(|(other, _)| *other == of).map(|(_, row)| *row);
    let row = bin_row(&h, Some(bin)).expect("the bin has a row beside the pool");
    assert!(bin_row(&h, None).is_some_and(|master| master.top() < row.top()));
    // A click on it opens it, and the pool lists the shot in it.
    click(&mut h, row.left_center() + egui::vec2(80.0, 0.0));
    h.frame(vec![]);
    let items: Vec<_> = h.app.media.rows.iter().map(|(item, _)| *item).collect();
    assert_eq!((h.app.media.bin, items, &h.app.error), (Some(bin), vec![iskra_model::Item::Shot(shot)], &None));
}

#[test]
fn several_items_of_the_pool_are_selected_dragged_and_deleted_together() {
    let mut h = Harness::new();
    for _ in 0..3 {
        h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("shot.new", json!({}))]);
    }
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("bin.new", json!({ "name": "Scenes" }))]);
    run(&mut h, "page.media");
    h.frame(vec![]);
    h.frame(vec![]);
    let listed: Vec<iskra_model::Item> = h.app.media.rows.iter().map(|(item, _)| *item).collect();
    assert_eq!(listed.len(), 5, "the storyboard and four shots: {listed:?}");
    let row = |h: &Harness, at: usize| h.app.media.rows[at].1.center();
    let with = |h: &mut Harness, modifiers: Modifiers, pos: Pos2| {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        h.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        (0..30).for_each(|_| h.frame(vec![]));
    };
    let selected = |h: &Harness| h.app.media.selected.clone();

    // A click selects one; Shift the rows from it; Cmd takes one, and adds it again.
    let at = row(&h, 1);
    with(&mut h, Modifiers::NONE, at);
    assert_eq!(selected(&h), [listed[1]]);
    let at = row(&h, 3);
    with(&mut h, Modifiers::SHIFT, at);
    assert_eq!(selected(&h), [listed[1], listed[2], listed[3]]);
    let at = row(&h, 2);
    with(&mut h, Modifiers::COMMAND, at);
    assert_eq!(selected(&h), [listed[1], listed[3]]);
    let at = row(&h, 2);
    with(&mut h, Modifiers::COMMAND, at);
    assert_eq!(selected(&h), [listed[1], listed[3], listed[2]]);

    // A box drawn up from under the rows selects those it crosses; a click there, none.
    let under = h.app.media.rows[4].1.left_bottom() + egui::vec2(60.0, 40.0);
    let at = row(&h, 3);
    h.drag_between(under, at);
    assert_eq!(selected(&h), [listed[3], listed[4]], "{:?}", h.app.error);
    with(&mut h, Modifiers::NONE, under);
    assert!(selected(&h).is_empty());

    // The selected rows dragged onto a bin go into it together, in one step.
    let at = row(&h, 2);
    with(&mut h, Modifiers::NONE, at);
    let at = row(&h, 4);
    with(&mut h, Modifiers::SHIFT, at);
    let scenes = h.app.session.project().bins[0].id;
    let bin = h.app.media.bin_rows.iter().find(|(bin, _)| *bin == Some(scenes)).unwrap().1.center();
    let at = row(&h, 3);
    h.drag_between(at, bin);
    let project = h.app.session.project().clone();
    let moved: Vec<_> = listed.iter().filter(|item| project.bin_of(**item) == Some(scenes)).copied().collect();
    assert_eq!((moved, project.items_in(None).len()), (listed[2..5].to_vec(), 2), "{:?}", h.app.error);
    assert_eq!(h.app.session.history().undo_label(), Some("Move to Bin"));

    // Deleted together, in one step that undo brings back.
    let question = media::delete_question(h.app.session.project(), &listed[2..5]);
    assert!(question.starts_with("Are you sure you want to delete 3 shots?"), "{question}");
    h.app.delete_items(&listed[2..5]);
    h.frame(vec![]);
    assert_eq!((h.app.session.project().shots.len(), &h.app.error), (1, &None));
    run(&mut h, "edit.undo");
    assert_eq!(h.app.session.project().shots.len(), 4);
}

#[test]
fn the_media_page_has_bins_and_a_pool_of_what_the_open_bin_holds() {
    let mut h = Harness::new();
    run(&mut h, "page.media");
    h.frame(vec![]);
    let (shot, board) = (h.app.shot.unwrap(), h.app.session.project().storyboards[0].id);
    let items = |h: &Harness| h.app.media.rows.iter().map(|(item, _)| *item).collect::<Vec<_>>();
    assert_eq!(items(&h), [iskra_model::Item::Storyboard(board), iskra_model::Item::Shot(shot)], "Master lists the storyboard and its shot");
    let row = |h: &Harness, item: iskra_model::Item| h.app.media.rows.iter().find(|(other, _)| *other == item).expect("the item has a row").1;

    // A bin is made in the bin that is open, and has a row in the tree under Master.
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("bin.new", json!({ "name": "Scenes" }))]);
    h.frame(vec![]);
    let scenes = h.app.session.project().bins[0].id;
    let bin_row = |h: &Harness, bin: Option<iskra_model::BinId>| h.app.media.bin_rows.iter().find(|(other, _)| *other == bin).expect("the bin has a row").1;
    assert!(bin_row(&h, Some(scenes)).top() > bin_row(&h, None).top());
    // The shot's row dragged onto the bin's puts the shot into it, in one step.
    h.drag_between(row(&h, iskra_model::Item::Shot(shot)).center(), bin_row(&h, Some(scenes)).center());
    assert_eq!(
        (h.app.session.project().bin_of(iskra_model::Item::Shot(shot)), h.app.session.history().undo_label(), &h.app.error),
        (Some(scenes), Some("Move to Bin"), &None)
    );
    assert_eq!(items(&h), [iskra_model::Item::Storyboard(board)], "and out of the pool, which lists Master");
    // A bin that holds bins can hide them; one that is hidden has no row.
    h.app.media.closed.push(None);
    h.frame(vec![]);
    assert_eq!(h.app.media.bin_rows.len(), 1, "Master alone");
    h.app.media.closed.clear();
    h.frame(vec![]);
    // A click on the bin opens it in the pool; a shot made there is in it.
    let on_bin = bin_row(&h, Some(scenes)).left_center() + egui::vec2(95.0, 0.0);
    click(&mut h, on_bin);
    assert_eq!((h.app.media.bin, items(&h)), (Some(scenes), vec![iskra_model::Item::Shot(shot)]));
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("shot.new", json!({ "bin": scenes.0 }))]);
    h.frame(vec![]);
    assert_eq!(items(&h).len(), 2);
    // A double click on a shot's row opens it for animation.
    // (Long enough after the last click not to be taken for a third.)
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let on = row(&h, iskra_model::Item::Shot(shot)).center();
    click(&mut h, on);
    click(&mut h, on);
    assert_eq!((h.app.page, h.app.shot), (Page::Animation, Some(shot)));
    // With its bin deleted, the pool falls back to Master, which holds its items again.
    run(&mut h, "page.media");
    h.app.run("bin.delete", json!({ "bin": scenes.0 }));
    h.frame(vec![]);
    assert_eq!((h.app.media.bin, items(&h).len()), (None, 3));
    // Narrowed to a status, the pool lists the shots that have it.
    h.app.media.only = Some(Status::Final);
    h.frame(vec![]);
    assert!(items(&h).is_empty());
}

#[test]
fn in_the_pool_a_storyboard_is_renamed_from_its_menu_and_a_shot_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("shot.new", json!({}));
    let film = dir.path().join("Film.iskra");
    h.app.run("file.saveAs", json!({ "path": film }));
    h.app.run("file.open", json!({ "path": film }));
    run(&mut h, "page.media");
    h.frame(vec![]);
    let project = h.app.session.project().clone();
    let board = project.storyboards[0].id;
    let spare = project.shots.iter().find(|shot| project.storyboard_of(shot.id).is_none()).expect("a shot on no storyboard").id;
    assert!(!project.shot(spare).unwrap().loaded, "its drawings are still in the file");
    let row = |h: &Harness, item: iskra_model::Item| h.app.media.rows.iter().find(|(other, _)| *other == item).expect("the item has a row").1;

    // A double click on a storyboard's row opens it.
    (0..40).for_each(|_| h.frame(vec![]));
    let on = row(&h, iskra_model::Item::Storyboard(board)).center();
    click(&mut h, on);
    click(&mut h, on);
    assert_eq!((h.app.page, h.app.storyboard), (Page::Storyboard, Some(board)));
    // Its menu's Rename edits the name in its row: what is typed goes after it, and Enter
    // keeps it.
    run(&mut h, "page.media");
    h.app.media.renaming_board = Some((board, project.storyboard(board).unwrap().name.clone()));
    h.frame(vec![]);
    h.frame(vec![Event::Text(" 2".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    let name = h.app.session.project().storyboard(board).unwrap().name.clone();
    assert_eq!(
        (name, h.app.page, h.app.session.history().undo_label(), &h.app.error),
        ("Storyboard 2".to_string(), Page::Media, Some("Rename Storyboard"), &None)
    );

    // A shot that is not loaded is deleted from its menu, and undo brings it back.
    let spare_item = [iskra_model::Item::Shot(spare)];
    let question = media::delete_question(h.app.session.project(), &spare_item);
    let name = &h.app.session.project().shot(spare).unwrap().name;
    assert!(question.starts_with(&format!("Are you sure you want to delete the shot \"{name}\"?")), "{question}");
    h.app.delete_items(&spare_item);
    assert_eq!(h.app.session.history().undo_label(), Some("Delete Shot"));
    h.frame(vec![]);
    assert_eq!((h.app.session.project().shot(spare).is_none(), &h.app.error), (true, &None));
    assert!(!h.app.media.rows.iter().any(|(item, _)| *item == iskra_model::Item::Shot(spare)), "and it is out of the pool");
    run(&mut h, "edit.undo");
    assert!(h.app.session.project().shot(spare).is_some_and(|shot| shot.loaded));
}

#[test]
fn media_storage_shows_the_disk_and_opens_what_the_app_knows() {
    let dir = tempfile::tempdir().unwrap();
    let shots = dir.path().join("shots");
    std::fs::create_dir(&shots).unwrap();
    std::fs::write(dir.path().join("voice.wav"), b"not yet").unwrap();
    let mut h = Harness::new();
    // Two projects: the one that is open, saved, and another in the folder to be shown.
    let (film, other) = (dir.path().join("Film.iskra"), shots.join("Other.iskra"));
    h.app.run("file.saveAs", json!({ "path": other }));
    h.app.run("file.saveAs", json!({ "path": film }));
    run(&mut h, "page.media");
    h.app.storage.go(dir.path().to_path_buf());
    h.frame(vec![]);
    h.frame(vec![]);
    let listed = |h: &Harness| h.app.storage.rows.iter().map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert_eq!(listed(&h), ["shots", "Film.backup.iskra", "Film.iskra", "voice.wav"], "the folder first, then the files by name");
    let row =
        |h: &Harness, name: &str| h.app.storage.rows.iter().find(|(path, _)| path.file_name().is_some_and(|file| file == name)).expect("the file has a row").1;
    let double_click = |h: &mut Harness, at: Pos2| {
        for _ in 0..40 {
            h.frame(vec![]);
        }
        click(h, at);
        click(h, at);
    };
    // A double click on a folder goes into it; on a project, opens it.
    let on = row(&h, "shots").center();
    double_click(&mut h, on);
    assert_eq!((h.app.storage.folder.as_deref(), listed(&h)), (Some(shots.as_path()), vec!["Other.backup.iskra".to_string(), "Other.iskra".to_string()]));
    let on = row(&h, "Other.iskra").center();
    double_click(&mut h, on);
    assert_eq!((h.app.session.path(), &h.app.error), (Some(other.as_path()), &None));
    h.frame(vec![]);
    assert_eq!(h.app.prefs.recent_files[0], other, "and it is the newest of the recent files");

    // Folders are pinned as favourites and added to the library from here.
    h.app.storage_actions(vec![
        storage::Action::AddFavourite(shots.clone()),
        storage::Action::AddFavourite(shots.clone()),
        storage::Action::AddToLibrary(dir.path().to_path_buf()),
    ]);
    assert_eq!((&h.app.prefs.storage_favourites, &h.app.prefs.library_folders), (&vec![shots.clone()], &vec![dir.path().to_path_buf()]));
    h.frame(vec![]);
    h.app.storage_actions(vec![storage::Action::RemoveFavourite(shots.clone())]);
    assert!(h.app.prefs.storage_favourites.is_empty());
    // A project file brought back as a shot: its one shot is found by name, and the window
    // that says what would change opens.
    h.app.storage_actions(vec![storage::Action::BringBack(film.clone())]);
    assert!(h.app.bringing_back.is_some(), "{:?}", h.app.error);
}

#[test]
fn a_take_of_sound_is_recorded_into_the_audio_folder_and_laid_under_the_shots() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    run(&mut h, "page.storyboard");
    let ctx = h.ctx.clone();
    h.app.item_actions(&ctx, vec![items::Action::Seek(12)]);
    h.frame(vec![]);
    // A project with no file has no folder for a recording.
    h.app.item_actions(&ctx, vec![items::Action::Record(false)]);
    assert!(!h.app.recorder().is_recording() && h.app.error.as_deref().is_some_and(|error| error.contains("Save the project first")));
    h.app.save_project_as(&dir.path().join("Film").join("Film.iskra"));
    // Recording, the app wants an input; what the input hears is the take.
    h.app.item_actions(&ctx, vec![items::Action::Record(false)]);
    h.frame(vec![]);
    assert!(h.app.recorder().is_recording() && h.app.playing.is_none());
    h.app.recorder().feed(&vec![0.25; 24_000], 1, 48_000);
    h.frame(vec![]);
    h.app.item_actions(&ctx, vec![items::Action::StopRecording]);
    h.frame(vec![]);
    // Half a second of it: a WAV file in the project's Audio folder, a sound item of the
    // project, and a clip on a sound track from where the playhead was.
    let project = h.app.session.project().clone();
    let folder = h.app.session.path().unwrap().parent().unwrap().to_path_buf();
    assert!(folder.join("Audio").join("Recording_01.wav").is_file() && !h.app.recorder().is_recording(), "{:?}", h.app.error);
    let [media] = &project.media[..] else { panic!("one sound: {:?}", project.media) };
    assert_eq!((media.name.as_str(), &media.kind), ("Recording_01", &iskra_model::MediaKind::Sound { sample_rate: 48_000, channels: 1, frames: 24_000 }));
    let clips = &project.storyboards[0].sound[0].clips;
    assert_eq!(clips.iter().map(|clip| (clip.media, clip.start, clip.length)).collect::<Vec<_>>(), [(media.id, 12, 12)]);
    // The next take has the next name. An input that can't be opened ends the take, and it is said.
    h.app.item_actions(&ctx, vec![items::Action::Record(true)]);
    assert!(h.app.playing.is_some(), "the film plays meanwhile");
    h.app.recorder().feed(&[0.1; 4800], 1, 48_000);
    h.app.item_actions(&ctx, vec![items::Action::StopRecording]);
    assert!(folder.join("Audio").join("Recording_02.wav").is_file() && h.app.playing.is_none());
    h.app.item_actions(&ctx, vec![items::Action::Record(false)]);
    h.app.recorder().fail("no microphone");
    h.frame(vec![]);
    assert_eq!((h.app.sound.recording_from, h.app.error.as_deref()), (None, Some("no microphone")));
}

#[test]
fn pictures_and_sound_are_brought_in_and_listed_in_the_media_pool() {
    let dir = tempfile::tempdir().unwrap();
    let png = |name: &str| {
        let path = dir.path().join(name);
        image::RgbaImage::from_pixel(64, 36, image::Rgba([40, 90, 200, 255])).save(&path).unwrap();
        path
    };
    let (sky, first) = (png("sky.png"), png("walk_01.png"));
    png("walk_02.png");
    png("walk_03.png");
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.0; 48_000], 1, 48_000)).unwrap();
    let mut h = Harness::new();
    run(&mut h, "page.media");
    // From the menu's dialog, files come in together; a run of numbered pictures as one item.
    h.app.import_media(vec![sky, line, dir.path().join("gone.png")], false);
    assert!(h.app.error.as_ref().is_some_and(|said| said.contains("gone.png")), "what could not be read is said: {:?}", h.app.error);
    h.app.import_media(vec![first], true);
    h.frame(vec![]);
    assert_eq!(h.app.error, None);
    let project = h.app.session.project().clone();
    let listed: Vec<(String, String, String, String)> = media::rows(&project, None)
        .iter()
        .filter(|row| matches!(row.item, iskra_model::Item::Media(_)))
        .map(|row| {
            (row.name.clone(), row.text(media::Field::Type, &project), row.text(media::Field::Frames, &project), row.text(media::Field::Resolution, &project))
        })
        .collect();
    let said = |name: &str, kind: &str, frames: &str, size: &str| (name.to_string(), kind.to_string(), frames.to_string(), size.to_string());
    assert_eq!(listed, [said("sky", "Image", "1", "64 × 36"), said("line", "Sound", "24", ""), said("walk_01", "Image Sequence", "3", "64 × 36")]);
    assert_eq!(h.app.media.rows.iter().filter(|(item, _)| matches!(item, iskra_model::Item::Media(_))).count(), 3, "and the pool shows them");
    assert_eq!(h.app.session.history().undo_label(), Some("Import Media"));

    // Placed, a picture is a layer of the shot that is worked on, and the viewport draws it.
    let sky = h.app.session.project().media[0].id;
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Place(sky)]);
    run(&mut h, "page.animation");
    h.frame(vec![]);
    let shot = h.app.session.project().shots[0].clone();
    let placed = h.app.layer.and_then(|layer| shot.layer(layer)).expect("the new layer is selected");
    assert_eq!((placed.name.as_str(), placed.media, &h.app.error), ("sky", Some(sky), &None));
    // Its Properties say the file it is from.
    assert!(h.app.properties.drawn.layer_file.as_deref().is_some_and(|file| file.ends_with("sky.png")), "{:?}", h.app.properties.drawn.layer_file);
    // And its Transparency, switched off there, reads it again whole.
    let switch = h.app.properties.drawn.transparency.expect("Properties has the switch");
    click(&mut h, switch.center());
    let opaque = h.app.layer.and_then(|layer| h.app.session.project().layer(layer)).is_some_and(|layer| layer.opaque);
    assert_eq!((opaque, h.app.session.history().undo_label()), (true, Some("Set Pictures' Transparency")));
    h.app.session.undo();
    assert!((commands::command("layer.refreshMedia").unwrap().enabled)(&h.app));
    // A stroke over it goes onto its line art, as onto any layer.
    h.drag();
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"));
    run(&mut h, "page.media");

    // A sound is listened to from the pool, and stops at its end, or when asked again.
    let line = h.app.session.project().media[1].id;
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Listen(line)]);
    assert!(h.app.sound.listening.is_none() && h.app.error.as_ref().is_some_and(|said| said.contains("No sound output")), "a machine without sound says so");
    h.app = std::mem::replace(&mut h.app, IskraApp::new(Session::new())).with_sound();
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Listen(line)]);
    h.frame(vec![]);
    assert_eq!((h.app.sound.listening, h.app.sound.player.position(), h.app.sound.player.clips().len()), (Some(line), Some(0.0), 1));
    // The sound card asks for the second the sound lasts, and a little more.
    h.app.sound.player.fill(&mut vec![0.0; 2 * 50_000], 2, 48_000);
    h.frame(vec![]);
    assert_eq!((h.app.sound.listening, h.app.sound.player.position()), (None, None));
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Listen(line)]);
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Listen(line)]);
    assert_eq!((h.app.sound.listening, h.app.sound.player.position()), (None, None), "asked again, it stops");

    // A double click on a file in Media Storage brings it in too, into the bin that is open.
    let bin = h.app.run_for("bin.new", json!({ "name": "Backgrounds" })).and_then(|made| made["id"].as_u64()).map(iskra_model::BinId);
    h.app.media.bin = bin;
    h.app.storage_actions(vec![storage::Action::Import(dir.path().join("walk_02.png"))]);
    assert_eq!(h.app.session.project().items_in(bin).len(), 1);
}

#[test]
fn sound_is_heard_under_a_dragged_playhead_and_not_under_one_that_jumps() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 2 * 8000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_sound();
    h.frame(vec![]);
    h.select_layer();
    h.app.import_media(vec![line], false);
    let (media, board) = (h.app.session.project().media[0].id, h.app.session.project().storyboards[0].id);
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media.0, "start": 0 }));
    // A drawing that holds one frame: its handle says where the cells are.
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    let layer = h.app.layer.unwrap();
    h.app.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": 0 }));
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(!h.app.sound.player.clips().is_empty());
    // A playhead that jumps is silent: put on a frame, stepped by a key, clicked to on the
    // ruler, or found on another frame by coming to another page.
    h.app.tools.frame = 20;
    h.frame(vec![]);
    run(&mut h, "frame.next");
    let handle = h.app.timeline.hold_handles[0].2;
    let ruler = |frame: f32| Pos2::new(handle.right() + 1.5 + 16.0 * (frame - 0.5), handle.center().y - 22.0);
    click(&mut h, ruler(9.0));
    assert_eq!(h.app.tools.frame, 9);
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    run(&mut h, "page.animation");
    h.frame(vec![]);
    assert!(!h.app.sound.player.scrubbing(), "nothing was dragged");
    // Dragged along the ruler, what is under it is heard.
    h.drag_between(ruler(4.0), ruler(12.0));
    assert_eq!((h.app.tools.frame, h.app.sound.player.scrubbing()), (12, true));
}

#[test]
fn sound_dragged_from_the_pool_is_laid_where_it_is_let_go_on_either_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 8000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.frame(vec![]);
    bare_camera(&mut h);
    h.app.import_media(vec![line], false);
    let media = h.app.session.project().media[0].id;
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media.0, "start": 0 }));
    // Pressed in the pool, and let go at `to`.
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let drop = |h: &mut Harness, to: Pos2| {
        let from = Pos2::new(2.0, 698.0);
        h.frame(vec![Event::PointerMoved(from), button(from, true)]);
        h.app.item_drag = Some(vec![iskra_model::Item::Media(media)]);
        h.frame(vec![Event::PointerMoved(to)]);
        h.frame(vec![Event::PointerMoved(to)]);
        h.frame(vec![button(to, false)]);
        h.frame(vec![]);
    };
    let clips = |h: &Harness| {
        let board = &h.app.session.project().storyboards[0];
        board.sound.iter().enumerate().flat_map(|(track, of)| of.clips.iter().map(move |clip| (track, clip.start))).collect::<Vec<_>>()
    };
    // On the storyboard timeline: on the track under the pointer, from the frame under it.
    run(&mut h, "page.storyboard");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let block = h.app.storyboard_view.sound_clips[0].1;
    let origin = h.app.storyboard_view.origin;
    drop(&mut h, Pos2::new(origin.x + 3.0 * 30.5, block.center().y));
    assert_eq!(clips(&h), [(0, 0), (0, 30)]);
    // Over a track with no room there, on the next that has.
    drop(&mut h, Pos2::new(origin.x + 3.0 * 10.5, block.center().y));
    assert_eq!(clips(&h), [(0, 0), (0, 30), (1, 10)]);
    // On the Animation timeline: from the frame of the shot under the pointer, here on a
    // new track, as the two have no room there.
    run(&mut h, "page.animation");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let row = h.app.timeline.sound_rows[1];
    drop(&mut h, Pos2::new(row.left() + 16.0 * 20.5, row.center().y));
    assert_eq!(clips(&h), [(0, 0), (0, 30), (1, 10), (2, 20)]);
    // Let go of anywhere else, it lays nothing.
    drop(&mut h, Pos2::new(500.0, 30.0));
    assert_eq!(clips(&h).len(), 4);
}

#[test]
fn sound_dropped_on_a_shot_with_no_sound_rows_makes_a_track() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 8000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.frame(vec![]);
    bare_camera(&mut h);
    h.app.import_media(vec![line], false);
    let media = h.app.session.project().media[0].id;
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.app.timeline.sound_rows.is_empty() && h.app.session.project().storyboards[0].sound.is_empty());
    // Let go of under the layers' rows, where the timeline has nothing drawn yet.
    let names = h.app.timeline.names.iter().map(|(_, rect)| *rect).max_by(|a, b| a.bottom().total_cmp(&b.bottom())).expect("a row");
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(2.0, 698.0), Pos2::new(names.right() + 16.0 * 4.5, names.bottom() + 12.0));
    h.frame(vec![Event::PointerMoved(from), button(from, true)]);
    h.app.item_drag = Some(vec![iskra_model::Item::Media(media)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    let board = &h.app.session.project().storyboards[0];
    assert_eq!((board.sound.len(), board.sound[0].clips.len()), (1, 1), "a track is made for it");
}

#[test]
fn sound_lies_under_the_shots_and_the_film_plays_by_the_sounds_clock() {
    let dir = tempfile::tempdir().unwrap();
    let line = dir.path().join("line.wav");
    // Two seconds of a steady tone, so that any stretch of it can be told from silence.
    std::fs::write(&line, iskra_audio::write_wav16(&vec![0.25; 2 * 8000], 1, 8000)).unwrap();
    let mut h = Harness::new();
    h.app = IskraApp::new(Session::new()).with_sound();
    h.frame(vec![]);
    bare_camera(&mut h);
    h.app.import_media(vec![line], false);
    let media = h.app.session.project().media[0].id;
    run(&mut h, "page.storyboard");
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("sound.place", json!({ "storyboard": board.0, "media": media.0, "start": 12 }));
    h.frame(vec![]);
    h.frame(vec![]);
    // The clip is drawn under the shots, as long as its sound, and the player has it.
    let [(clip, block)] = h.app.storyboard_view.sound_clips[..] else { panic!("one sound clip is drawn: {:?}", h.app.storyboard_view.sound_clips) };
    assert!((block.width() - (48.0 * 3.0 - 3.0)).abs() < 0.5, "48 frames at three points a frame: {block:?}");
    let heard = h.app.sound.player.clips();
    assert_eq!((heard.len(), heard[0].start, heard[0].length), (1, 0.5, 2.0), "in seconds: half a second into the film, for two");

    // The rows have their names in a column on the left, each beside its row: the shot
    // track, the open shot's board, its camera, the sound track. The layer the shot came
    // with is an animation layer, and has no row here.
    h.app.item_actions(&h.ctx.clone(), vec![items::Action::Run("layer.new", json!({ "name": "Roughs" }))]);
    h.frame(vec![]);
    h.frame(vec![]);
    let names = h.app.storyboard_view.names.clone();
    assert_eq!(names.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Shots", "Storyboard", "Roughs-P", "Roughs", "Camera", "Sound 1"]);
    // Its group folded, they fit in the window.
    h.app.storyboard_view.folded = [h.app.session.project().shots[0].groups[0].id.0].into();
    h.frame(vec![]);
    h.frame(vec![]);
    let names = h.app.storyboard_view.names.clone();
    assert_eq!(names.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Shots", "Storyboard", "Camera", "Sound 1"]);
    let block = h.app.storyboard_view.sound_clips[0].1;
    assert!((names[3].1.center().y - block.center().y).abs() < 1.0 && names[3].1.right() <= block.left(), "{:?} beside {block:?}", names[3].1);
    assert!((names[0].1.center().y - h.app.storyboard_view.clips[0].1.center().y).abs() < 1.0);
    // A double click on a sound track's name renames it.
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let on_name = names[3].1.left_center() + egui::vec2(20.0, 0.0);
    click(&mut h, on_name);
    click(&mut h, on_name);
    // The name is selected whole, to be typed over.
    h.frame(vec![Event::Text("Dialogue".to_string())]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    h.frame(vec![]);
    assert_eq!((h.app.session.project().storyboards[0].sound[0].name.as_str(), &h.app.error), ("Dialogue", &None));
    assert_eq!(h.app.storyboard_view.names[3].0, "Dialogue");

    // Dragged a second later, it is moved, as one step.
    h.drag_between(block.center(), block.center() + egui::vec2(24.0 * 3.0, 0.0));
    let moved = *h.app.session.project().storyboards[0].sound_clip(clip).unwrap().1;
    assert_eq!((moved.start, h.app.session.history().undo_label(), h.app.sound.player.clips()[0].start), (36, Some("Move Sound"), 1.5));
    // Dragged by its end, it is trimmed.
    let block = h.app.storyboard_view.sound_clips[0].1;
    h.drag_between(block.right_center() - egui::vec2(2.0, 0.0), block.right_center() - egui::vec2(2.0 + 12.0 * 3.0, 0.0));
    let trimmed = *h.app.session.project().storyboards[0].sound_clip(clip).unwrap().1;
    assert_eq!((trimmed.start, trimmed.length, h.app.session.history().undo_label()), (36, 36, Some("Trim Sound")));

    // Playing, the sound starts with the picture, and the picture goes where the sound has got to:
    // keeping time, as the picture does not wait for frames here.
    h.app.prefs.play_every_frame = false;
    h.app.film_frame = 0;
    h.frame(vec![]);
    run(&mut h, "playback.toggle");
    assert_eq!(h.app.sound.player.position(), Some(0.0));
    h.frame(vec![]);
    assert_eq!(h.app.film_frame, 0, "the sound card has asked for nothing yet, so no time has passed");
    // The sound card takes a second and a half; then two frames more.
    let mut out = vec![0.0f32; 2 * 12_000];
    h.app.sound.player.fill(&mut out, 2, 8000);
    assert!(out.iter().all(|sample| *sample == 0.0), "silence until the clip starts, a second and a half in");
    h.frame(vec![]);
    assert_eq!(h.app.film_frame, 36);
    h.app.sound.player.fill(&mut out[..2 * 400], 2, 8000);
    assert!(out[0] > 0.2, "and then the clip is heard");
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    assert_eq!((h.app.sound.player.position(), h.app.playing), (None, None), "stopped, the sound stops");

    // A playhead that jumps to a frame is silent; dragged along the ruler, it lets what
    // is under it be heard for a moment.
    h.app.film_frame = 48;
    h.frame(vec![]);
    assert!(!h.app.sound.player.scrubbing());
    let ruler = |frame: f32| h.app.storyboard_view.origin + egui::vec2(3.0 * frame + 1.0, 6.0);
    let (from, to) = (ruler(40.0), ruler(48.0));
    h.drag_between(from, to);
    assert_eq!(h.app.film_frame, 48);
    let mut out = vec![0.0f32; 2 * 400];
    h.app.sound.player.fill(&mut out, 2, 8000);
    assert!(out[0] > 0.2 && out[2 * 399] < out[0], "a short stretch that fades: {} to {}", out[0], out[2 * 399]);
    // A muted track is not heard.
    h.app.run("sound.setTrack", json!({ "storyboard": board.0, "track": 0, "mute": true }));
    h.frame(vec![]);
    assert!(h.app.sound.player.clips().is_empty());

    // On the Animation page the shot hears the stretch of the film that lies under it:
    // its frame 40 is the film's frame 40, a second and two thirds in. Its timeline has
    // a row for the track, with the wave on the frames the clip lies under: 36 to 47.
    h.app.run("sound.setTrack", json!({ "storyboard": board.0, "track": 0, "mute": false }));
    run(&mut h, "page.animation");
    // The boards and their pegs put away, so that the track's row is in sight.
    h.app.prefs.hide_boards = true;
    h.app.tools.frame = 40;
    h.frame(vec![]);
    run(&mut h, "playback.toggle");
    assert!((h.app.sound.player.position().unwrap() - 40.0 / 24.0).abs() < 1e-9);
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    let [row] = &h.app.timeline.sound[..] else { panic!("one sound row: {:?}", h.app.timeline.sound.len()) };
    let heard: Vec<usize> = row.peaks.iter().enumerate().filter(|(_, peak)| peak.is_some()).map(|(at, _)| at).collect();
    assert_eq!((row.name.as_str(), heard, h.app.timeline.sound_rows.len()), ("Dialogue", (36..48).collect::<Vec<_>>(), 1));
    assert!(row.peaks[40].is_some_and(|[_, high]| (high - 0.25).abs() < 0.01));
    // The row's switches: the track muted, which is the project's; its clips locked, which
    // is the storyboard timeline's lock too; and its waveform put away, here only.
    let switch = |h: &Harness, what: &str| h.app.timeline.sound_switches.iter().find(|(_, kind, _)| *kind == what).unwrap().2.center();
    let muted = |h: &Harness| h.app.session.project().storyboards[0].sound[0].mute;
    let at = switch(&h, "mute");
    click(&mut h, at);
    assert!(muted(&h) && h.app.timeline.sound[0].mute && h.app.error.is_none(), "{:?}", h.app.error);
    let at = switch(&h, "mute");
    click(&mut h, at);
    assert!(!muted(&h));
    let at = switch(&h, "lock");
    click(&mut h, at);
    assert!(h.app.storyboard_view.sound_locked.contains(&0));
    let at = switch(&h, "lock");
    click(&mut h, at);
    assert!(h.app.storyboard_view.sound_locked.is_empty());
    let at = switch(&h, "hide");
    click(&mut h, at);
    assert!(h.app.timeline.sound_hidden.contains(&0) && h.app.timeline.sound_rows.len() == 1, "the row stays, without its waveform");
    // The row knows its clip under the shot, for its volume; and the master volume, the
    // project's, is how loud the player's clips are, with their own.
    let clip = h.app.session.project().storyboards[0].sound[0].clips[0].id;
    assert_eq!(h.app.timeline.sound[0].clips.iter().map(|(id, _, gain)| (*id, *gain)).collect::<Vec<_>>(), [(clip.0, 1.0)]);
    h.app.run("sound.setClip", json!({ "clip": clip.0, "gain": 0.5 }));
    h.app.run("project.setVolume", json!({ "volume": 0.5 }));
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((h.app.sound.player.clips()[0].gain, h.app.timeline.volume, &h.app.error), (0.25, 0.5, &None));
}
