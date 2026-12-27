//! Playing, the frames kept for it, and the viewport drawn on the card.

use super::*;

#[test]
fn rain_in_two_planes_is_two_pictures_in_the_viewport() {
    let mut h = Harness::new();
    let made = h.app.run_for("effect.new", json!({ "kind": "particles", "stack": "over" })).unwrap()["id"].as_u64().unwrap();
    h.frame(vec![]);
    assert_eq!(h.app.viewport.through_shown.0, 1);
    h.app.run("effect.set", json!({ "effect": made, "param": "depthRange", "value": 100.0 }));
    h.app.run("effect.set", json!({ "effect": made, "param": "planes", "value": 2.0 }));
    h.frame(vec![]);
    assert_eq!((h.app.viewport.through_shown.0, &h.app.error), (2, &None), "a picture for each sheet");
}

#[test]
fn a_shot_with_a_blend_is_drawn_on_the_card_whatever_the_switch_says() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the viewport on the card is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.drag();
    let layer = h.app.layer.unwrap();
    h.frame(vec![]);
    assert!(!h.app.viewport.from_card, "from its tiles, as the switch is off");
    let node = h.app.run_for("effect.new", json!({ "kind": "blend", "on": { "layer": layer.0 } })).unwrap()["id"].as_u64().unwrap();
    h.frame(vec![]);
    assert!(!h.app.viewport.from_card, "a Normal Blend is laid over, as the tiles have it");
    h.app.run("effect.set", json!({ "effect": node, "param": "mode", "value": "Add" }));
    h.frame(vec![]);
    assert!(h.app.viewport.from_card && h.app.error.is_none(), "{:?}", h.app.error);
}

#[test]
fn on_the_card_the_drawings_follow_a_colour_while_it_is_picked() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the viewport on the card is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::swatches();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.drag();
    run(&mut h, "view.onCard");
    h.frame(vec![]);
    let shown = h.app.viewport.shown_in.expect("the viewport is shown");
    let at = |h: &Harness| {
        let pixels = h.app.viewport.cache.as_ref().and_then(playback::FrameCache::window_pixels).expect("the picture is read back");
        pixels[(350.0 - shown.min.y) as usize * shown.width().round() as usize + (500.0 - shown.min.x) as usize]
    };
    let black = at(&h);
    assert!(h.app.viewport.from_card && black[3] > 200 && black[0] < 40, "{black:?}");
    // The stroke's swatch picked white, not yet let go: the picture follows.
    h.app.palettes.swatch_edit = Some((SwatchId(1), [255, 255, 255, 255]));
    h.frame(vec![]);
    let white = at(&h);
    assert!(h.app.viewport.from_card && white[0] > 200 && white[3] > 200, "{white:?}");
    assert_eq!(h.app.session.project().palette.color(SwatchId(1)), [0, 0, 0, 255], "the palette itself is as it was");
    h.app.palettes.swatch_edit = None;
    h.frame(vec![]);
    assert!(at(&h)[0] < 40);
}

#[test]
fn standing_still_the_viewport_is_the_cards_picture_when_asked_with_the_stroke_as_it_is_drawn() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the viewport on the card is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.drag();
    h.frame(vec![]);
    assert!(!h.app.viewport.from_card && h.app.viewport.tiles_shown() > 0, "unasked, the shot is drawn from its tiles");
    // Asked for, it is one picture made on the card, and no tile is drawn.
    run(&mut h, "view.onCard");
    h.frame(vec![]);
    assert!(h.app.viewport.from_card && h.app.viewport.tiles_shown() == 0 && h.app.error.is_none(), "{:?}", h.app.error);
    let painted = |h: &Harness| {
        let pixels = h.app.viewport.cache.as_ref().and_then(playback::FrameCache::window_pixels).expect("the picture is read back");
        pixels.iter().filter(|pixel| pixel[3] > 0).count()
    };
    let sent = |h: &Harness| h.app.viewport.cache.as_ref().map_or(0, playback::FrameCache::tiles_sent);
    let one = painted(&h);
    assert!(one > 400, "the stroke is in the picture: {one}");
    // While nothing it shows changes, the picture is shown again, not made again.
    let made = |h: &Harness| h.app.viewport.cache.as_ref().map_or(0, |cache| cache.windows_made);
    let pictures = made(&h);
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert_eq!(made(&h), pictures, "standing still, no picture is made");
    // And where it was drawn: along the line the pen took, and not well above it.
    let shown = h.app.viewport.shown_in.expect("the viewport is shown");
    let at = |h: &Harness, on: Pos2| {
        let pixels = h.app.viewport.cache.as_ref().and_then(playback::FrameCache::window_pixels).unwrap();
        pixels[(on.y - shown.min.y) as usize * shown.width().round() as usize + (on.x - shown.min.x) as usize][3]
    };
    assert!(at(&h, Pos2::new(500.0, 350.0)) > 200 && at(&h, Pos2::new(500.0, 300.0)) == 0, "{shown:?}");
    // A second stroke is in the picture while it is drawn, before the project has it, and
    // only the tiles it touches go to the card.
    let (steps, before) = (h.app.session.history().entries().len(), sent(&h));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (Pos2::new(300.0, 420.0), Pos2::new(700.0, 420.0));
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for step in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    let (two, during) = (painted(&h), sent(&h));
    assert!(made(&h) > pictures, "the stroke being drawn makes it anew");
    assert!(two > one + 400 && h.app.session.history().entries().len() == steps, "{one} {two}");
    assert!(during > before && during - before < 60, "{before} {during}");
    // On the frame the pen lifts the stroke is still there, though the project has it
    // only after: it does not go for a frame and come back.
    h.frame(vec![button(to, false)]);
    assert!(painted(&h) >= two, "the frame the pen lifts: {} of {two}", painted(&h));
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(painted(&h) >= two && h.app.session.history().entries().len() == steps + 1 && h.app.viewport.from_card);
    // The light table fades the layers that are not in hand; here there is none, and the
    // onion skin has nothing to show: the picture is the same.
    run(&mut h, "view.lightTable");
    run(&mut h, "view.onionSkin");
    h.frame(vec![]);
    assert!(h.app.viewport.from_card && painted(&h) >= two);
    // One art layer shown alone is drawn on the card too: the strokes are line art, so the
    // colour art alone is nothing, and the line art alone all of them.
    run(&mut h, "view.colourArtAlone");
    h.frame(vec![]);
    assert!(h.app.viewport.from_card && h.app.viewport.tiles_shown() == 0 && painted(&h) == 0, "{}", painted(&h));
    run(&mut h, "view.lineArtAlone");
    h.frame(vec![]);
    assert!(h.app.viewport.from_card && painted(&h) >= two);
    run(&mut h, "view.allArt");
    // Switched off, the tiles again.
    run(&mut h, "view.onCard");
    h.frame(vec![]);
    assert!(!h.app.viewport.from_card && h.app.viewport.tiles_shown() > 0);
}

#[test]
fn a_shot_left_alone_has_its_frames_made_ahead_and_the_ruler_marks_them() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the playback cache is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.drag();
    h.frame(vec![]);
    let cache = |h: &Harness| h.app.viewport.cache.as_ref().map(|cache| (cache.made, cache.kept())).unwrap();
    assert!(cache(&h) == (0, 0) && h.app.timeline.cache_marks.is_empty(), "just drawn on, nothing is made yet");
    // While the window is in use nothing is made, however long: the pointer moving
    // over it is enough, since the window would answer late while a frame is made.
    for step in 0..60 {
        h.frame(vec![Event::PointerMoved(Pos2::new(400.0 + step as f32, 300.0))]);
    }
    assert_eq!(cache(&h), (0, 0));
    // Left alone for half a second and more, all of its frames are made, a few on each
    // frame of the screen, and the ruler has a line over them.
    for _ in 0..60 {
        h.frame(vec![]);
    }
    assert_eq!((cache(&h), &h.app.timeline.cache_marks[..]), ((12, 12), &[(0, 12)][..]));
    // The playhead moved, the frame that is kept is shown at once, and none is made; once
    // it rests, the frame is drawn as it stands.
    assert!(!h.app.viewport.from_cache);
    h.app.tools.frame = 7;
    h.frame(vec![]);
    assert!(h.app.viewport.from_cache && h.app.viewport.tiles_shown() == 0 && cache(&h) == (12, 12), "{:?}", cache(&h));
    for _ in 0..12 {
        h.frame(vec![]);
    }
    assert!(!h.app.viewport.from_cache && cache(&h) == (12, 12));
    // While a rest is edited the drawings are shown as they were drawn, also while the
    // playhead is moved: a frame that is kept would show them posed.
    let tool = h.app.tools.tool;
    (h.app.tools.tool, h.app.tools.frame) = (Tool::Bones, 3);
    h.frame(vec![]);
    assert!(!h.app.viewport.from_cache && h.app.viewport.tiles_shown() > 0);
    h.app.tools.tool = tool;
    for _ in 0..12 {
        h.frame(vec![]);
    }
    // Playing then makes none: every frame is there.
    h.app.switches.looping = true;
    run(&mut h, "playback.toggle");
    for _ in 0..30 {
        h.frame(vec![]);
    }
    assert!(h.app.viewport.from_cache && cache(&h) == (12, 12), "{:?}", cache(&h));
    run(&mut h, "playback.toggle");
    // Drawn on, the frames are others: the line goes, and comes back once it is left alone.
    h.frame(vec![]);
    h.drag_between(Pos2::new(300.0, 420.0), Pos2::new(700.0, 420.0));
    h.frame(vec![]);
    assert!(h.app.timeline.cache_marks.is_empty(), "{:?}", h.app.timeline.cache_marks);
    for _ in 0..60 {
        h.frame(vec![]);
    }
    assert_eq!((cache(&h).1, &h.app.timeline.cache_marks[..]), (12, &[(0, 12)][..]));
    // The storyboard timeline has the line too, over the shot's clip in the film, once
    // the frames of the shot as that page plays it, its boards, are made.
    run(&mut h, "page.storyboard");
    for _ in 0..60 {
        h.frame(vec![]);
    }
    let clip = h.app.session.project().storyboards[0].clips()[0];
    let film = |frame: u32| clip.start + frame - clip.in_point;
    assert_eq!(h.app.storyboard_view.cache_marks, [(film(clip.in_point), film(clip.out_point.min(12)))], "{clip:?}");
    run(&mut h, "page.animation");
    for _ in 0..60 {
        h.frame(vec![]);
    }
    // With a budget for five frames, five are made, from the playhead on, and no more.
    h.app.viewport.cache.as_mut().unwrap().clear();
    let each = {
        let settings = &h.app.session.project().settings;
        settings.width as usize * settings.height as usize * 4
    };
    h.app.viewport.cache.as_mut().unwrap().budget = 5 * each;
    h.app.viewport.view.zoom = 1.0;
    h.app.tools.frame = 4;
    for _ in 0..90 {
        h.frame(vec![]);
    }
    assert_eq!((cache(&h).1, &h.app.timeline.cache_marks[..]), (5, &[(4, 9)][..]));
    // Playback says that only five of the twelve frames fit.
    assert_eq!(h.app.switches.short, Some((5, 12)));
    // At half the resolution a frame is a quarter of the memory: all twelve fit, the
    // warning goes, and every frame is made again at that size.
    h.app.switches.resolution = bar::PlaybackResolution::Half;
    for _ in 0..90 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.switches.short, cache(&h).1, &h.app.timeline.cache_marks[..]), (None, 12, &[(0, 12)][..]));
    let settings = h.app.session.project().settings.clone();
    let view = h.app.viewport.cache.as_ref().unwrap().view(&settings, 1.0);
    assert_eq!((view.width, view.height), (settings.width / 2, settings.height / 2));
}

#[test]
fn kept_frames_have_what_is_round_the_camera_frame_unless_it_is_clipped_or_masked() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the playback cache is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.drag();
    // Zoomed out, the viewport shows a good deal round the frame.
    h.app.viewport.view.zoom *= 0.5;
    let room = |h: &mut Harness| {
        h.app.switches.looping = true;
        run(h, "playback.toggle");
        for _ in 0..4 {
            h.frame(vec![]);
        }
        let shown = h.app.viewport.from_cache;
        run(h, "playback.toggle");
        h.frame(vec![]);
        let settings = h.app.session.project().settings.clone();
        let cache = h.app.viewport.cache.as_ref().unwrap();
        let view = cache.view(&settings, 1.0);
        (shown, cache.room, view.width > settings.width && view.height > settings.height)
    };
    let (shown, [across, down], wider) = room(&mut h);
    let settings = h.app.session.project().settings.clone();
    assert!(shown && wider && across > 0.0 && down > 0.0, "{across} {down}");
    // In eighths of the frame, and a frame at most on each side.
    let eighth = f64::from(settings.width) / 8.0;
    assert!((across / eighth).fract() == 0.0 && across <= f64::from(settings.width), "{across}");
    // Clipped, or masked, the frames are of the camera's frame alone.
    h.app.prefs.clip = true;
    assert_eq!(room(&mut h), (true, [0.0, 0.0], false));
    (h.app.prefs.clip, h.app.prefs.aspect_mask) = (false, Some(4.0 / 3.0));
    assert_eq!(room(&mut h), (true, [0.0, 0.0], false));
}

#[test]
fn a_shot_that_plays_is_shown_from_frames_made_once_on_the_card() {
    let Some(compositor) = iskra_gpu::Compositor::headless() else {
        eprintln!("no graphics card here: the playback cache is not tried");
        return;
    };
    let renderer = egui_wgpu::Renderer::new(compositor.device(), wgpu::TextureFormat::Rgba8Unorm, egui_wgpu::RendererOptions::default());
    let mut h = Harness::new();
    h.app.viewport.cache = Some(playback::FrameCache::new(compositor, std::sync::Arc::new(egui::mutex::RwLock::new(renderer))));
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    h.drag();
    h.frame(vec![]);
    let cache = |h: &Harness| h.app.viewport.cache.as_ref().map(|cache| (cache.made, cache.kept())).unwrap();
    assert!(!h.app.viewport.from_cache && h.app.viewport.tiles_shown() > 0 && cache(&h) == (0, 0), "standing still, the shot is drawn from its tiles");

    // Playing, it is shown from the cache, which makes the frame under the playhead and
    // some of those ahead.
    h.app.switches.looping = true;
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.from_cache && h.app.viewport.tiles_shown() == 0, "no tile is drawn under a cached frame");
    assert!(cache(&h).0 >= 3 && cache(&h).0 <= 12, "{:?}", cache(&h));
    // Round the loop: every frame is made once, and never again.
    for _ in 0..80 {
        h.frame(vec![]);
    }
    assert_eq!(cache(&h), (12, 12));
    for _ in 0..80 {
        h.frame(vec![]);
    }
    assert_eq!((cache(&h), h.app.playing.is_some()), ((12, 12), true));
    // The flat view is no picture the camera takes: it plays from the tiles.
    run(&mut h, "view.flat");
    h.frame(vec![]);
    assert!(!h.app.viewport.from_cache && h.app.viewport.tiles_shown() > 0);
    run(&mut h, "view.flat");

    // Stopped, it is drawn from its tiles again, to be worked on, once the playhead has
    // rested a moment. An edit makes another shot, whose frames are made anew when it plays.
    run(&mut h, "playback.toggle");
    for _ in 0..12 {
        h.frame(vec![]);
    }
    assert!(!h.app.viewport.from_cache && h.app.viewport.tiles_shown() > 0);
    h.app.tools.frame = 0;
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 450.0));
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    assert!(h.app.viewport.from_cache && cache(&h).0 > 12 && cache(&h).1 < 12, "{:?}", cache(&h));
    // A shot with effect nodes plays from the card's frames too, which have the effects in
    // them: a blur that the card makes, and a kind that the reference makes for it.
    run(&mut h, "playback.toggle");
    let layer = h.app.session.project().shots[0].layers[0].id.0;
    h.app.run("effect.new", json!({ "kind": "blur", "on": { "layer": layer } }));
    h.app.run("effect.new", json!({ "kind": "transparency", "on": { "layer": layer } }));
    assert_eq!((h.app.session.project().shots[0].effects.len(), &h.app.error), (2, &None));
    let before = cache(&h).0;
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.viewport.from_cache && h.app.viewport.tiles_shown() == 0 && cache(&h).0 > before, "{:?}", cache(&h));
}

#[test]
fn playing_keeps_the_drawings_textures_and_gets_the_next_frames_ready() {
    let mut h = Harness::new();
    h.app.prefs.new_drawing_hold = crate::prefs::NewDrawingHold::Frames(1);
    h.app.run("shot.setDuration", json!({ "frames": 12 }));
    // A drawing on frame 0 and another on frame 6, each a stroke over a few tiles.
    h.drag();
    h.app.tools.frame = 6;
    h.drag_between(Pos2::new(300.0, 250.0), Pos2::new(700.0, 450.0));
    h.app.tools.frame = 0;
    // Fresh textures, as after opening the project.
    h.app.viewport = Viewport::default();
    h.frame(vec![]);
    h.frame(vec![]);
    let first = h.app.viewport.tiles_shown();
    assert!(first > 0 && h.app.viewport.tiles_kept() == first, "only what frame 0 shows has been made");

    // Playing, the tiles of the drawing six frames on are made before the playhead is there.
    h.app.switches.looping = true;
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.tools.frame < 6 && h.app.viewport.tiles_kept() > first, "frame {}: {} kept", h.app.tools.frame, h.app.viewport.tiles_kept());
    // Round the loop twice: nothing more is made, and each frame was evaluated once.
    for _ in 0..40 {
        h.frame(vec![]);
    }
    let (kept, evaluated) = (h.app.viewport.tiles_kept(), h.app.viewport.frames_evaluated());
    for _ in 0..60 {
        h.frame(vec![]);
    }
    assert_eq!((h.app.viewport.tiles_kept(), h.app.viewport.frames_evaluated(), h.app.playing.is_some()), (kept, evaluated, true));
    assert!(evaluated <= 12, "{evaluated} evaluations for a shot of 12 frames");
    // An edit makes a new shot: its frames are evaluated afresh.
    run(&mut h, "playback.toggle");
    h.app.run("layer.rename", json!({ "layer": h.app.layer.unwrap().0, "name": "Ball" }));
    h.frame(vec![]);
    assert_eq!(h.app.viewport.frames_evaluated(), evaluated + 1);
}

#[test]
fn playing_every_frame_the_playhead_waits_for_a_frame_that_is_slow_to_make() {
    let mut h = Harness::new();
    h.frame(vec![]);
    assert!(h.app.prefs.play_every_frame, "on from the start");
    run(&mut h, "playback.toggle");
    h.frame(vec![]);
    let at = h.app.tools.frame;
    // A frame that took a second to make: the playhead goes on to the next frame alone.
    h.time += 1.0;
    h.frame(vec![]);
    assert_eq!(h.app.tools.frame, at + 1, "no frame is skipped");
    // And keeps time from there.
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.app.tools.frame <= at + 2, "{}", h.app.tools.frame);
    // Off, playing keeps time, and the frames that were not ready are skipped.
    run(&mut h, "playback.everyFrame");
    let at = h.app.tools.frame;
    h.time += 0.5;
    h.frame(vec![]);
    assert!(h.app.tools.frame >= at + 10, "{} after {at}", h.app.tools.frame);
    run(&mut h, "playback.toggle");
}
