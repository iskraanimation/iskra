//! The Export page: the render queue, passes, the player, the Game tab.

use super::*;

#[test]
fn the_pool_s_column_widths_and_the_game_tab_s_warnings_are_kept_in_the_preferences() {
    let mut h = Harness::new();
    h.app.media.widths = [(media::Field::Name, 250.0), (media::Field::Status, 150.0)].into_iter().collect();
    run(&mut h, "page.media");
    h.frame(vec![]);
    h.frame(vec![]);
    let widths = &h.app.prefs.pool_widths;
    assert_eq!((widths.get(&media::Field::Name), widths.get(&media::Field::Status)), (Some(&250.0), Some(&150.0)), "as they were left");
    assert_eq!(widths.get(&media::Field::Type), Some(&media::Field::Type.width()), "a column not made otherwise, as wide as it starts");
    assert!(!widths.contains_key(media::Field::ALL.last().unwrap()), "the last takes what is left");
    let row = h.app.media.rows.first().map(|(_, rect)| rect.width()).expect("a row");
    assert!(row.is_finite() && row < 4000.0, "the last column ends: {row}");
    h.app.export.game.warnings_hidden = true;
    h.frame(vec![]);
    assert!(h.app.prefs.game_warnings_hidden);
}

#[test]
fn the_game_tab_is_kept_for_each_project() {
    let dir = tempfile::tempdir().unwrap();
    let (prefs, out) = (dir.path().join("preferences.json"), dir.path().join("out"));
    let (first, second) = (dir.path().join("first.iskra"), dir.path().join("second.iskra"));
    let start = || {
        let mut h = Harness::new();
        h.app = h.app.with_preferences(prefs.clone());
        h
    };
    let mut h = start();
    h.app.run("file.saveAs", json!({ "path": second }));
    h.frame(vec![]);
    assert!(h.app.prefs.game_exports.is_empty(), "nothing was set");
    h.app.run("file.saveAs", json!({ "path": first }));
    h.app.export.game.character = "Huhu".into();
    h.app.export.game.name = "hero".into();
    h.app.export.game.options.scale = 0.5;
    h.app.export.dest = Some(out.clone());
    (0..2).for_each(|_| h.frame(vec![]));
    let kept = h.app.export.game_kept();
    // Another project has its own, and this one is as it was left when the app starts again.
    let mut h = start();
    h.app.open_file(&second);
    assert_eq!(h.app.export.game_kept(), export::GameKept::default());
    h.app.open_file(&first);
    assert_eq!((h.app.export.game_kept(), h.app.error.clone()), (kept, None));
}

#[test]
fn the_export_player_shows_what_a_render_burns_in() {
    let mut h = Harness::new();
    (h.app.prefs.guides, h.app.prefs.aspect_mask) = (vec![prefs::Guide::Thirds], Some(2.39));
    h.app.prefs.user_guides.push(prefs::UserGuide::new("Scope".to_string()));
    run(&mut h, "page.export");
    h.frame(vec![]);
    h.frame(vec![]);
    // Nothing is burned in to begin with, and the player shows neither the guides nor the
    // mask the View menu has on.
    assert!(h.app.viewport.input.guides.is_empty() && h.app.viewport.input.aspect_mask.is_none() && h.app.viewport.burned_drawn.is_empty());
    assert!(h.app.viewport.input.user_guides.is_empty(), "nor the user's own guides, which a render burns in with the others");
    let burn = &mut h.app.export.settings.burn_in;
    (burn.guides, burn.mask, burn.name, burn.counter) = (true, true, true, true);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!((h.app.viewport.input.guides.as_slice(), h.app.viewport.input.aspect_mask), ([prefs::Guide::Thirds].as_slice(), Some(2.39)));
    assert_eq!(h.app.viewport.input.user_guides, h.app.prefs.user_guides);
    // The name in the top left, the timecode in the bottom right.
    let drawn = h.app.viewport.burned_drawn.clone();
    let said: Vec<&str> = drawn.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(said, ["Shot_01", "00:00:00:00"]);
    assert!(drawn[0].1.right() < drawn[1].1.left() && drawn[0].1.bottom() < drawn[1].1.top(), "{drawn:?}");
    // What a render burns is what the viewer shows.
    let burn = h.app.export.settings.burn_in;
    assert_eq!((burn.shown, burn.aspect), ([false, false, true, false, false], Some(2.39)));
    // Counted in frames, from 1, further on.
    h.app.export.settings.burn_in.counting = iskra_export::burn::Counting::Frames;
    h.app.set_playhead(5);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.viewport.burned_drawn[1].0, "6");
    // An app's preset keeps it; elsewhere than the Export page nothing of it is seen.
    h.app.export.take_preset(export::presets()[0].settings, false, None);
    assert!(h.app.export.settings.burn_in.name);
    run(&mut h, "page.animation");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.input.burned.is_none() && h.app.viewport.burned_drawn.is_empty());
    assert_eq!(h.app.viewport.input.guides, [prefs::Guide::Thirds]);
}

#[test]
fn the_export_viewer_runs_along_the_film_and_steps_from_shot_to_shot() {
    let mut h = Harness::new();
    h.frame(vec![]);
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    run(&mut h, "shot.new");
    h.frame(vec![]);
    let board = h.app.session.project().storyboards[0].clone();
    let clips = board.clips();
    let [first, second] = clips[..] else { panic!("two shots: {clips:?}") };
    run(&mut h, "page.export");
    h.app.film_frame = 0;
    h.frame(vec![]);
    h.frame(vec![]);
    // The bar over the viewer says how long the film is.
    assert_eq!(h.app.film_length(i64::from(board.end()), true), format!("{} frames", board.end()));
    // Next and Previous Shot go to the cuts, and the viewer shows the shot there.
    run(&mut h, "shot.nextCut");
    h.frame(vec![]);
    assert_eq!((h.app.film_frame, h.app.shot), (second.start, Some(second.shot)));
    run(&mut h, "shot.previousCut");
    h.frame(vec![]);
    assert_eq!((h.app.film_frame, h.app.shot), (first.start, Some(first.shot)));
    // A click on the line of the film puts the playhead on the frame under it.
    let line = h.app.export_line.expect("the line is drawn");
    let length = board.end() as f32;
    let at = second.start + 3;
    click(&mut h, Pos2::new(line.left() + line.width() * (at as f32 + 0.5) / length, line.center().y));
    assert_eq!((h.app.film_frame, h.app.shot, h.app.tools.frame), (at, Some(second.shot), second.in_point + 3));
    // Read as the film's frame, the shot's own, or the time from the shot's in point.
    let reading = |h: &mut Harness, kind| {
        h.app.prefs.time_reading = kind;
        h.frame(vec![]);
        h.app.export_reading.clone().expect("drawn").1
    };
    assert_eq!(reading(&mut h, prefs::TimeReading::TimelineFrame), format!("Frame {}", at + 1));
    assert_eq!(reading(&mut h, prefs::TimeReading::SourceFrame), format!("Frame {}", second.in_point + 4));
    let rate = h.app.session.project().settings.frame_rate;
    assert_eq!(reading(&mut h, prefs::TimeReading::ShotTimecode), iskra_model::timecode(3, rate));
    assert_eq!(reading(&mut h, prefs::TimeReading::TimelineTimecode), iskra_model::timecode(i64::from(at), rate));
    // Played, it runs on through the whole film, from shot to shot; its Loop is its own.
    assert_eq!(h.app.film_played(&board), (0, board.end()));
    run(&mut h, "playback.loop");
    assert!(h.app.export_looping && !h.app.switches.looping);
    run(&mut h, "playback.loop");
    // Mute is the Export page's alone.
    run(&mut h, "playback.mute");
    h.frame(vec![]);
    assert!(h.app.muted);
    assert_eq!(h.app.sound.heard_volume, 0.0);
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    assert_eq!(h.app.sound.heard_volume, h.app.session.project().settings.volume);
}

#[test]
fn the_render_queue_is_a_box_a_job_and_the_boxes_picked_are_rendered_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("project.setResolution", json!({ "width": 64, "height": 36 }));
    h.app.run("shot.setDuration", json!({ "frames": 2 }));
    let first = h.app.shot.unwrap();
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("shot.new", json!({ "storyboard": board.0, "frames": 2 }));
    let second = h.app.session.project().storyboards[0].clips()[1].shot;
    run(&mut h, "page.export");
    (h.app.export.dest, h.app.export.take) = (Some(dir.path().to_path_buf()), export::Take::Current);
    h.app.export.settings.format = iskra_export::Format::Png;
    // A job of each shot: Render 1 and Render 2.
    h.app.set_shot(first);
    let one = h.app.add_render_job().unwrap();
    h.app.set_shot(second);
    let two = h.app.add_render_job().unwrap();
    h.frame(vec![]);
    let boxes = |h: &Harness| h.app.export.queue_boxes.iter().map(|(of, ..)| *of).collect::<Vec<_>>();
    let place = |h: &Harness, of: export::Boxed| h.app.export.queue_boxes.iter().find(|(boxed, ..)| *boxed == of).map(|(_, at, cross)| (*at, *cross)).unwrap();
    assert_eq!(boxes(&h), [export::Boxed::Job(one), export::Boxed::Job(two)]);
    assert_eq!(h.app.export.render_said, "Render All");
    // One picked, the button renders it by its name; picked again, it is let go.
    let at = place(&h, export::Boxed::Job(two)).0.center();
    click(&mut h, at);
    assert_eq!((h.app.export.picked.as_slice(), h.app.export.render_said.as_str()), (&[export::Boxed::Job(two)][..], "Render 2"));
    let at = place(&h, export::Boxed::Job(two)).0.center();
    click(&mut h, at);
    assert_eq!((h.app.export.picked.as_slice(), h.app.export.render_said.as_str()), (&[][..], "Render All"));
    // Rendered alone, the other waits on.
    let project = h.app.session.project().clone();
    h.app.render_boxes(&project, &[export::Boxed::Job(two)]);
    for _ in 0..600 {
        h.frame(vec![]);
        if !h.app.export.rendering && h.app.export.running.is_none() {
            break;
        }
        recorder::wait(10);
    }
    let states = |h: &Harness| h.app.export.jobs.iter().map(|job| matches!(job.parts[0].state, export::State::Done { .. })).collect::<Vec<_>>();
    assert_eq!((states(&h), &h.app.error), (vec![false, true], &None));
    assert_eq!(h.app.export.jobs[0].parts[0].state, export::State::Waiting);
    // The render it made is in its box, not one of its own; taken out of the queue, its
    // render is a box of the project's, and its cross forgets the render.
    h.frame(vec![]);
    assert_eq!(boxes(&h), [export::Boxed::Job(one), export::Boxed::Job(two)]);
    let at = place(&h, export::Boxed::Job(two)).1.center();
    click(&mut h, at);
    assert_eq!(boxes(&h), [export::Boxed::Job(one), export::Boxed::Record(0)]);
    let at = place(&h, export::Boxed::Record(0)).1.center();
    click(&mut h, at);
    assert!(h.app.session.project().renders.is_empty());
    assert_eq!(boxes(&h), [export::Boxed::Job(one)]);
}

#[test]
fn the_game_tab_checks_a_character_shows_what_it_found_and_exports_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    let shot = h.app.shot.unwrap();
    let layer = h.app.session.project().shots[0].layers[0].id.0;
    h.app.run("peg.new", json!({ "aboveLayer": layer, "name": "Huhu" }));
    let peg = h.app.session.project().shots[0].pegs.iter().find(|peg| peg.name == "Huhu").unwrap().id;
    run(&mut h, "page.export");
    (h.app.export.dest, h.app.export.tab) = (Some(dir.path().to_path_buf()), export::Tab::Game);
    h.frame(vec![]);
    assert_eq!(h.app.export.game.character, "Huhu", "the first character there is, the camera's peg not one");
    let project = h.app.session.project().clone();
    let board = project.storyboards[0].id;
    assert!(h.app.export.game.problems(&project, board).iter().all(|problem| !problem.is_error()));

    // A character of no such name is an error, and the checks run again for it.
    h.app.export.game.character = "Nobody".into();
    assert_eq!(h.app.export.game.problems(&project, board)[0].message, "no group or peg called Nobody");
    h.app.export.game.character = "Huhu".into();

    // A drawing larger than a page only Check Pages finds, packing it; what it found is
    // listed till the options change.
    let stroke = json!({ "brush": { "size": 8 }, "points": [{ "x": 0, "y": 0, "pressure": 1.0 }, { "x": 200, "y": 200, "pressure": 1.0 }] });
    h.app.run("drawing.stroke", json!({ "layer": layer, "frame": 0, "swatch": 3, "stroke": stroke }));
    h.app.export.game.options.pack.max_size = [64, 64];
    let larger = |found: &[iskra_game_export::Problem]| found.iter().any(|problem| problem.is_error() && problem.message.contains("larger than a page"));
    let project = h.app.session.project().clone();
    assert!(!larger(h.app.export.game.problems(&project, board)));
    h.app.check_game_pages();
    let project = h.app.session.project().clone();
    assert!(h.app.export.game.pages_checked(&project, board));
    assert!(larger(h.app.export.game.problems(&project, board)), "{:?}", h.app.export.game.problems(&project, board));
    h.frame(vec![]);
    h.app.export.game.options.pack.max_size = [4096, 4096];
    assert!(!h.app.export.game.pages_checked(&project, board));
    assert!(!larger(h.app.export.game.problems(&project, board)));

    // A click on what was found shows it on the Animation page.
    h.app.go_to(shot, Some(peg.0), Some(5));
    assert_eq!((h.app.page, h.app.peg, h.app.layer, h.app.tools.frame), (Page::Animation, Some(peg), None, 5));

    run(&mut h, "page.export");
    h.app.export_game();
    assert_eq!(h.app.error, None);
    let package = dir.path().join("Game").join("Huhu.iskrt");
    assert!(package.is_file());
    // Exported again it would write over that, which the button asks about; under another name not.
    assert_eq!(h.app.game_file_there(), Some(package));
    h.app.export.game.name = "Other".into();
    assert_eq!(h.app.game_file_there(), None);
    assert!(h.app.export.said.as_deref().is_some_and(|said| said.starts_with("2 files written into")), "the package and its page: {:?}", h.app.export.said);
}

#[test]
fn a_job_is_of_one_shot_of_each_or_of_the_film_and_its_files_are_named_as_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("project.setResolution", json!({ "width": 64, "height": 36 }));
    h.app.run("shot.setDuration", json!({ "frames": 2 }));
    let first = h.app.shot.unwrap();
    let board = h.app.session.project().storyboards[0].id;
    h.app.run("shot.new", json!({ "storyboard": board.0, "frames": 2 }));
    h.app.set_shot(first);
    run(&mut h, "page.export");
    // Every tab of the settings is drawn, for a movie and for a sequence.
    for format in [iskra_export::Format::Mov, iskra_export::Format::Mp4, iskra_export::Format::Png] {
        h.app.export.settings.format = format;
        for tab in [export::Tab::Video, export::Tab::Audio, export::Tab::File] {
            h.app.export.tab = tab;
            h.frame(vec![]);
        }
    }
    h.app.export.dest = Some(dir.path().to_path_buf());
    let parts = |h: &Harness| {
        let job = h.app.export.jobs.last().unwrap();
        job.parts.iter().map(|part| (part.name.clone(), part.naming.name.clone())).collect::<Vec<_>>()
    };

    // Each shot a file of its own, named for the shot unless something else is asked.
    h.app.add_render_job().unwrap();
    assert_eq!(parts(&h), [("Shot_01".to_string(), None), ("Shot_02".to_string(), None)]);
    (h.app.export.file_naming.from, h.app.export.file_naming.custom) = (export::NameFrom::Custom, " Film ".to_string());
    h.app.add_render_job().unwrap();
    assert_eq!(parts(&h), [("Shot_01".to_string(), Some("Film_Shot_01".to_string())), ("Shot_02".to_string(), Some("Film_Shot_02".to_string()))]);
    // Of parts, the shots' sequence and scene before their names; one in neither without.
    let shots: Vec<u64> = h.app.session.project().storyboards[0].clips().iter().map(|clip| clip.shot.0).collect();
    h.app.run("shot.setScene", json!({ "shots": shots, "sequence": "SQ010" }));
    h.app.run("shot.setScene", json!({ "shots": [shots[1]], "scene": "SC020" }));
    let naming = &mut h.app.export.file_naming;
    (naming.from, naming.sequence, naming.scene) = (export::NameFrom::Parts, true, true);
    h.app.add_render_job().unwrap();
    assert_eq!(parts(&h), [("Shot_01".to_string(), Some("SQ010_Shot_01".to_string())), ("Shot_02".to_string(), Some("SQ010_SC020_Shot_02".to_string()))]);
    h.app.export.jobs.pop();
    (h.app.export.file_naming.from, h.app.export.file_naming.sequence, h.app.export.file_naming.scene) = (export::NameFrom::Custom, false, false);
    // The shot in the viewer alone has the name to itself.
    h.app.export.take = export::Take::Current;
    (h.app.export.file_naming.suffix, h.app.export.file_naming.subfolder) = ("_v2".to_string(), "dailies".to_string());
    h.app.add_render_job().unwrap();
    assert_eq!(parts(&h), [("Shot_01".to_string(), Some("Film".to_string()))]);
    h.app.export.jobs.drain(..2);
    h.app.export.rendering = true;
    for _ in 0..600 {
        h.frame(vec![]);
        if !h.app.export.rendering && h.app.export.running.is_none() {
            break;
        }
        recorder::wait(10);
    }
    assert!(dir.path().join("dailies/Film_v2/Film_v2.0001.png").exists(), "{:?}", h.app.export.jobs[0].parts[0].state);

    // The storyboard as one movie needs a movie format; it is named for the storyboard.
    h.app.export.take = export::Take::Film;
    h.frame(vec![]);
    assert_eq!(h.app.export.take, export::Take::Shots, "a sequence is never one movie");
    let proxy = iskra_export::Settings { format: iskra_export::Format::Mov, prores: iskra_export::ProRes::Proxy, ..Default::default() };
    (h.app.export.settings, h.app.export.take, h.app.export.file_naming.from) = (proxy, export::Take::Film, export::NameFrom::Storyboard);
    h.frame(vec![]);
    h.app.add_render_job().unwrap();
    let name = h.app.session.project().storyboards[0].name.clone();
    assert_eq!(parts(&h), [(name.clone(), Some(name))]);
    // A preset that is not of the film leaves what is rendered as it was chosen.
    h.app.export.take = export::Take::Current;
    h.app.export.take_preset(iskra_export::Settings::default(), false, None);
    assert_eq!(h.app.export.take, export::Take::Current);
    h.app.export.take_preset(proxy, true, None);
    h.app.export.take_preset(iskra_export::Settings::default(), false, None);
    assert_eq!(h.app.export.take, export::Take::Shots);
}

#[test]
fn passes_are_switched_under_the_shots_and_a_shot_without_them_is_rendered_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("project.setResolution", json!({ "width": 640, "height": 360 }));
    h.app.run("shot.setDuration", json!({ "frames": 2 }));
    h.frame(vec![]);
    // The layer that is drawn on has a Pass of its own, Character; another shot has none.
    let (shot, hero) = (h.app.shot.unwrap(), h.app.layer.unwrap());
    let points: Vec<Value> = (0..=20).map(|i| json!({ "x": i * 10, "y": 20, "pressure": 1.0 })).collect();
    h.app.run(
        "drawing.stroke",
        json!({ "layer": hero.0, "frame": 0, "swatch": 3, "stroke": { "brush": { "size": 20, "pressureSize": false }, "points": points } }),
    );
    h.app.run("display.new", json!({ "node": { "layer": hero.0 }, "pass": true, "name": "Character" }));
    h.app.run("layer.new", json!({ "name": "Notes" }));
    h.frame(vec![]);
    h.frame(vec![]);
    run(&mut h, "page.storyboard");
    h.frame(vec![]);
    run(&mut h, "shot.new");
    h.frame(vec![]);
    let other = h.app.shot.unwrap();
    run(&mut h, "page.export");
    h.app.set_shot(shot);
    h.frame(vec![]);
    h.frame(vec![]);
    // A row for Final and one for each pass the shots have; a cell where a shot has it.
    let project = h.app.session.project().clone();
    let rows = export::ExportPage::pass_rows(&project, &project.storyboards[0]);
    let character = Some("Character".to_string());
    assert_eq!(rows, [None, character.clone()]);
    assert_eq!(h.app.export.cells.len(), 3, "Final under both shots, Character under the one that has it");
    let cell =
        |h: &Harness, of: ShotId, row: &export::Row| h.app.export.cells.iter().find(|(at, own, _)| *at == of && own == row).map(|(_, _, rect)| rect.center());
    h.app.export.dest = Some(dir.path().to_path_buf());
    h.app.export.settings.scale = 0.25;
    let picks = |h: &Harness| {
        let job = h.app.export.jobs.last().unwrap();
        job.parts.iter().map(|part| (part.name.clone(), part.pick.as_ref().map(|pick| (pick.pass.clone(), pick.named.clone())))).collect::<Vec<_>>()
    };
    let final_ = Some((None, Some("Final".to_string())));
    let of_character = Some((character.clone(), character.clone()));

    // Until a pass is switched on, a job is of the shots as they are.
    h.app.add_render_job().unwrap();
    assert_eq!(picks(&h), [("Shot_01".to_string(), None), ("Shot_02".to_string(), None)]);
    // A pass on: an output of its own where a shot has it, Final beside it, and a shot
    // without it rendered whole, as Final.
    h.app.export.switch_row(&character);
    h.app.add_render_job().unwrap();
    assert_eq!(
        (picks(&h), h.app.export.jobs.last().unwrap().name.ends_with("a pass each")),
        (
            vec![
                ("Shot_01 · Character".to_string(), of_character.clone()),
                ("Shot_01 · Final".to_string(), final_.clone()),
                ("Shot_02 · Final".to_string(), final_.clone())
            ],
            true
        )
    );
    // Renamed in every shot, it stays switched as it was, and the viewer's choice with it.
    h.app.export_pass = character.clone();
    h.app.rename_pass("Character", "Hero");
    let hero_row = Some("Hero".to_string());
    assert!(h.app.export.row_on(&hero_row) && h.app.export_pass == hero_row);
    h.app.rename_pass("Hero", "Character");
    h.app.export_pass = None;
    // Final off: the pass alone, and still the whole of the shot without it.
    h.app.export.switch_row(&None);
    h.app.add_render_job().unwrap();
    assert_eq!(picks(&h), [("Shot_01 · Character".to_string(), of_character.clone()), ("Shot_02 · Final".to_string(), final_.clone())]);
    // A click on a cell switches it for that shot: with no pass on, and Final off, nothing.
    h.frame(vec![]);
    let at = cell(&h, shot, &character).unwrap();
    click(&mut h, at);
    assert!(!h.app.export.is_on(shot, &character) && !h.app.export.is_on(other, &None));
    assert!(h.app.add_render_job().is_none(), "with nothing on there is nothing to render");
    let at = cell(&h, shot, &character).unwrap();
    click(&mut h, at);
    assert!(h.app.export.is_on(shot, &character));

    // The viewer shows the pass picked in its bar, in the shot that has it.
    h.app.export_pass = character.clone();
    h.frame(vec![]);
    let pass = h.app.shot().and_then(|own| own.pass_named("Character")).map(|pass| pass.id);
    assert_eq!((h.app.viewport.viewing, pass.is_some()), (pass, true));

    // Rendered: the pass in a folder of its name; the other shot whole, as Final.
    h.app.export.jobs.clear();
    h.app.add_render_job().unwrap();
    h.app.export.rendering = true;
    for _ in 0..600 {
        h.frame(vec![]);
        if !h.app.export.rendering && h.app.export.running.is_none() {
            break;
        }
        recorder::wait(10);
    }
    let folder = dir.path().join("Shot_01");
    assert_eq!(h.app.export.jobs[0].parts[0].state, export::State::Done { files: 2, at: folder.join("Character") });
    let pass = image::open(folder.join("Character").join("Shot_01_Character.0001.png")).unwrap().into_rgba8();
    assert!(pass.pixels().any(|pixel| pixel[3] > 0), "the stroke is in its pass");
    assert!(dir.path().join("Shot_02").join("Final").is_dir());
    // Each output is recorded: the pass under its name, which its cell shows; the other
    // shot's whole picture, as Final, is a render of that shot.
    let project = h.app.session.project().clone();
    let passes: Vec<Option<&str>> = project.renders.iter().map(|record| record.pass.as_deref()).collect();
    assert_eq!(passes, [Some("Character"), Some("Final")]);
    assert_eq!((export::rendered(&project, shot), export::rendered(&project, other)), (None, Some(true)), "a pass is no render of the shot");
    h.frame(vec![]);
    let state = |h: &Harness| h.app.export.cell_states.iter().find(|(at, row, _)| *at == shot && *row == character).map(|(_, _, state)| *state);
    assert_eq!(state(&h), Some(Some(true)));
    // Changed since, it says so; and is rendered again as the pass, where it was.
    h.app.run("drawing.stroke", json!({ "layer": hero.0, "frame": 0, "swatch": 3, "stroke": { "brush": { "size": 8 }, "points": [{ "x": 0, "y": 0, "pressure": 1.0 }, { "x": 30, "y": 30, "pressure": 1.0 }] } }));
    h.frame(vec![]);
    assert_eq!(state(&h), Some(Some(false)));
    let record = h.app.session.project().renders[0].clone();
    let again = h.app.export.job_again(&h.app.session.project().clone(), &record).unwrap();
    let job = h.app.export.jobs.iter().find(|job| job.id == again).unwrap();
    assert_eq!(
        (job.dest.clone(), job.parts[0].pick.clone()),
        (dir.path().to_path_buf(), Some(iskra_export::Pick { pass: character.clone(), named: character.clone() }))
    );
    assert_eq!(job.parts[0].naming.name.as_deref(), Some("Shot_01"));
    h.app.export.jobs.retain(|job| job.id != again);

    // The storyboard as one movie: of each pass that is on, and of Final beside it if it is.
    (h.app.export.settings.format, h.app.export.take) = (iskra_export::Format::Mp4, export::Take::Film);
    h.app.add_render_job().unwrap();
    assert_eq!(picks(&h), [("Storyboard · Character".to_string(), of_character.clone())]);
    h.app.export.switch_row(&None);
    h.app.add_render_job().unwrap();
    assert_eq!(picks(&h), [("Storyboard · Character".to_string(), of_character.clone()), ("Storyboard · Final".to_string(), final_.clone())]);
    // With no pass on, the storyboard as it is.
    h.app.export.switch_row(&character);
    h.app.add_render_job().unwrap();
    assert_eq!(picks(&h), [("Storyboard".to_string(), None)]);
}

#[test]
fn the_export_page_queues_shots_and_renders_them_while_the_app_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.run("project.setResolution", json!({ "width": 640, "height": 360 }));
    h.app.run("shot.setDuration", json!({ "frames": 3 }));
    h.frame(vec![]);
    h.drag();
    let painted = h.painted();
    run(&mut h, "page.export");
    h.frame(vec![]);
    // The viewer there only shows: a drag in it draws nothing.
    let steps = h.app.session.history().entries().len();
    h.drag_between(Pos2::new(450.0, 250.0), Pos2::new(550.0, 300.0));
    assert_eq!((h.app.session.history().entries().len(), h.painted()), (steps, painted));

    // A project with no file has nowhere to render until a folder is chosen.
    assert!(h.app.add_render_job().is_none() && h.app.error.is_some());
    h.app.export.dest = Some(dir.path().to_path_buf());
    h.app.export.settings.scale = 0.25;
    let job = h.app.add_render_job().expect("a job of the storyboard's one shot");
    assert_eq!(h.app.export.jobs[0].parts.iter().map(|part| part.state.clone()).collect::<Vec<_>>(), [export::State::Waiting]);
    // Added, it waits until the queue is rendered; then it is rendered while frames go on.
    h.frame(vec![]);
    assert!(h.app.export.running.is_none() && !dir.path().join("Shot_01").exists());
    let render = |h: &mut Harness| {
        h.app.export.rendering = true;
        for _ in 0..600 {
            h.frame(vec![]);
            if !h.app.export.rendering && h.app.export.running.is_none() {
                return;
            }
            recorder::wait(10);
        }
        panic!("the queue is not through after six seconds");
    };
    render(&mut h);
    let folder = dir.path().join("Shot_01");
    assert_eq!(h.app.export.jobs[0].parts[0].state, export::State::Done { files: 3, at: folder.clone() });
    let frame = image::open(folder.join("Shot_01.0001.png")).unwrap();
    assert_eq!((frame.width(), frame.height()), (160, 90));
    assert_eq!(h.app.export.jobs[0].id, job);

    // A movie of the whole storyboard, as a second job; the settings of the first stay its own.
    let animatic = export::presets().into_iter().find(|preset| preset.name == "Animatic").unwrap();
    h.app.export.take_preset(animatic.settings, animatic.film, None);
    h.app.add_render_job().unwrap();
    assert_eq!((h.app.export.jobs[0].settings.format, h.app.export.jobs[1].parts.len()), (iskra_export::Format::Png, 1));
    render(&mut h);
    let film = dir.path().join("Storyboard.mp4");
    assert_eq!(h.app.export.jobs[1].parts[0].state, export::State::Done { files: 1, at: film.clone() });
    assert!(film.is_file());

    // Rendered again where it is said what to do with what is there: a version beside it.
    (h.app.export.settings, h.app.export.take) = (iskra_export::Settings { scale: 0.25, ..Default::default() }, export::Take::Shots);
    let again = h.app.add_render_job().unwrap();
    h.app.export.jobs.iter_mut().find(|job| job.id == again).unwrap().if_exists = iskra_export::IfExists::Version;
    render(&mut h);
    assert!(dir.path().join("Shot_01_v002").join("Shot_01_v002.0003.png").is_file());
    // The project knows what was rendered: the shot twice and the film, all as they are.
    // Drawn on, the shot and the film are changed since; rendered again, as rendered.
    let records = |h: &Harness| {
        let project = h.app.session.project().clone();
        project.renders.iter().map(|record| iskra_export::is_stale(&project, record)).collect::<Vec<_>>()
    };
    let shot = h.app.session.project().shots[0].id;
    assert_eq!((records(&h), export::rendered(h.app.session.project(), shot)), (vec![false, false, false], Some(true)));
    run(&mut h, "page.animation");
    h.drag();
    run(&mut h, "page.export");
    assert_eq!((records(&h), export::rendered(h.app.session.project(), shot)), (vec![true, true, true], Some(false)));
    assert_eq!(h.app.session.history().undo_label(), Some("Brush Stroke"), "a record is no step to undo");
    let first = h.app.session.project().renders[0].clone();
    h.app.export.job_again(&h.app.session.project().clone(), &first).expect("a job of the record");
    render(&mut h);
    assert_eq!(
        (records(&h), export::rendered(h.app.session.project(), shot)),
        (vec![true, true, false], Some(true)),
        "the record that was rendered again is the newest"
    );
    assert_eq!(h.app.session.project().renders[2].at, dir.path().join("Shot_01"));
    h.app.export.jobs.pop();

    // The cut as an edit list, beside the renders.
    h.app.write_edit_list(iskra_export::ListFormat::Otio);
    assert!(
        dir.path().join("Storyboard.otio").is_file() && h.app.export.said.as_ref().is_some_and(|said| said.contains("Storyboard.otio")),
        "{:?}",
        h.app.error
    );
    h.frame(vec![]);

    // The settings are kept as a preset of the user's, which goes to a file and comes back.
    h.app.export.settings = iskra_export::Settings { format: iskra_export::Format::Tiff, bits: 16, scale: 0.5, ..Default::default() };
    h.app.save_render_preset("Comp plates");
    h.frame(vec![]);
    let file = dir.path().join("Comp plates.iskrarender");
    let preset = h.app.prefs.render_presets[0].clone();
    h.app.export_render_preset(&preset, &file);
    h.app.prefs.render_presets.clear();
    h.app.export.settings = iskra_export::Settings::default();
    h.app.import_render_preset(&file);
    assert_eq!((h.app.prefs.render_presets.clone(), h.app.export.settings), (vec![preset.clone()], preset.settings), "it is the user's again, and in hand");
    // Saved again under its name it is changed, not doubled; a file that is no preset is said.
    h.app.export.settings.scale = 0.25;
    h.app.save_render_preset("Comp plates");
    assert_eq!((h.app.prefs.render_presets.len(), h.app.prefs.render_presets[0].settings.scale), (1, 0.25));
    std::fs::write(dir.path().join("notes.iskrarender"), "not a preset").unwrap();
    h.app.import_render_preset(&dir.path().join("notes.iskrarender"));
    assert!(h.app.error.as_ref().is_some_and(|said| said.contains("not a file of an Iskra render preset")) && h.app.prefs.render_presets.len() == 1);
    // A preset of the user's keeps what it renders as: here the shot in the viewer alone.
    h.app.export.take = export::Take::Current;
    h.app.save_render_preset("One shot");
    h.app.export.take = export::Take::Shots;
    let one = h.app.prefs.render_presets.iter().find(|preset| preset.name == "One shot").cloned().expect("saved");
    assert!(one.this_shot && !one.film);
    h.app.export.take_preset(one.settings, one.film, Some(one.this_shot));
    assert_eq!(h.app.export.take, export::Take::Current);
    // And its files' naming and its passes: taken again, they are as they were saved.
    h.app.export.file_naming.suffix = "_v9".to_string();
    h.app.export.rows_switched = vec![Some("Character".to_string())];
    h.app.save_render_preset("Comp passes");
    (h.app.export.file_naming, h.app.export.rows_switched) = (Default::default(), Vec::new());
    let comp = h.app.prefs.render_presets.iter().find(|preset| preset.name == "Comp passes").cloned().unwrap();
    h.app.export.take_own(&comp);
    assert_eq!((h.app.export.file_naming.suffix.as_str(), h.app.export.rows_switched.clone()), ("_v9", vec![Some("Character".to_string())]));
    h.app.prefs.render_presets.retain(|preset| preset.name != "Comp passes");
    (h.app.export.file_naming, h.app.export.rows_switched) = (Default::default(), Vec::new());
    h.app.prefs.render_presets.retain(|preset| preset.name != "One shot");
    let saved = serde_json::to_string(&h.app.prefs).unwrap();
    assert_eq!(serde_json::from_str::<Preferences>(&saved).unwrap().render_presets, h.app.prefs.render_presets, "kept with the preferences");
    h.frame(vec![]);

    // A job is taken out of the queue; what it rendered stays.
    h.app.export.jobs.retain(|job| job.id != again);
    h.frame(vec![]);
    assert_eq!(h.app.export.jobs.len(), 2);
}

#[test]
fn a_render_of_the_boards_is_no_render_of_the_shot() {
    let mut project = iskra_model::Project::clone(Harness::new().app.session.project());
    let shot = project.shots[0].id;
    let what = iskra_model::Rendered::Shot(shot);
    let record = |work: Work, project: &iskra_model::Project| {
        let settings = iskra_export::Settings { work, ..Default::default() };
        let mark = iskra_export::mark_of(project, what, &settings).unwrap();
        iskra_model::RenderRecord {
            what,
            at: format!("/renders/{work:?}").into(),
            settings: serde_json::to_string(&settings).unwrap(),
            mark,
            when: 1,
            pass: None,
        }
    };
    // An animatic of its boards alone: the shot is not rendered, and the record says boards.
    let boards = record(Work::Boards, &project);
    project.record_render(boards);
    assert_eq!(export::rendered(&project, shot), None);
    // Its animation rendered: it is, whichever was made last.
    let animation = record(Work::Animation, &project);
    project.record_render(animation);
    let again = record(Work::Boards, &project);
    project.record_render(again);
    assert_eq!(export::rendered(&project, shot), Some(true));
}
