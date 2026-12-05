use std::sync::Arc;

use iskra_drawing::{ArtContent, ArtLayer, ArtLayerKind, Drawing, Rect};
use iskra_game_format::Timeline;
use iskra_model::{Clip, Effect, EffectId, Param, Project, Shot, ShotId, StoryboardId, SwatchId, Value, effect_kind};

use super::*;
use crate::rig::rig as rig_of;
use crate::rig::tests::huhu;
use crate::{AtlasOptions, animation, atlas, check, package};

/// A drawing with a black box painted on its line art.
fn painted(rect: Rect) -> Arc<Drawing> {
    let mut drawing = Drawing::default();
    let Some(ArtLayer { content: ArtContent::Indexed(line), .. }) = drawing.layer_mut(ArtLayerKind::LineArt) else { panic!("no line art") };
    line.paint(rect, &vec![1.0; rect.width() as usize * rect.height() as usize], SwatchId(1));
    Arc::new(drawing)
}

fn layer_mut<'a>(shot: &'a mut Shot, name: &str) -> &'a mut Layer {
    Arc::make_mut(shot.layers.iter_mut().find(|layer| layer.name == name).unwrap())
}

/// Huhu standing still, the head a 20 pixel box round its origin and the body one over the
/// head's right half, shown all through; a cutter keeping the head only where the body is, in place of the head
/// in the composite.
fn cut_huhu(effect: impl FnOnce(&mut Effect)) -> (Project, Shot) {
    let (mut project, mut shot) = huhu();
    let peg = shot.pegs.iter_mut().find(|peg| peg.name == "Head-P").unwrap();
    Arc::make_mut(peg).animation.rotation = Default::default();
    layer_mut(&mut shot, "Head").drawings[0].drawing = painted(Rect::new(-10, -10, 10, 10));
    let body = layer_mut(&mut shot, "Body");
    body.drawings[0].drawing = painted(Rect::new(0, -30, 20, 10));
    // The matte shows its drawing all through.
    let drawing = body.drawings[0].id;
    body.exposure.set(0, 48, Some(drawing));
    let (head, body) = (layer_named(&shot, "Head").unwrap().id, layer_named(&shot, "Body").unwrap().id);
    let mut cutter = Effect::new(EffectId(project.new_id()), "Head-Matte", effect_kind("cutter").unwrap());
    cutter.inputs.insert(PICTURE.into(), Source::Layer(head));
    cutter.inputs.insert(MATTE.into(), Source::Layer(body));
    cutter.params.insert("inverted".into(), Param::of(Value::Switch(true)));
    effect(&mut cutter);
    for composite in &mut shot.composites {
        for input in &mut Arc::make_mut(composite).inputs {
            if *input == Source::Layer(head) {
                *input = Source::Effect(cutter.id);
            }
        }
    }
    shot.effects.push(Arc::new(cutter));
    (project, shot)
}

/// `shot` on the project's board, and a second shot, `walk`, made of it.
fn on_board(shot: Shot, walk: impl FnOnce(&mut Shot)) -> (Project, StoryboardId) {
    let (mut project, _) = huhu();
    let mut second = Shot { id: ShotId(project.new_id()), name: "walk".into(), ..shot.clone() };
    walk(&mut second);
    project.shots[0] = Arc::new(shot);
    project.shots.push(Arc::new(second));
    let id = project.shots[1].id;
    let board = Arc::make_mut(&mut project.storyboards[0]);
    board.put(Clip { shot: id, start: 48, in_point: 0, out_point: 48 }, false).unwrap();
    let board = board.id;
    (project, board)
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|problem| problem.message.as_str()).collect()
}

#[test]
fn a_cut_is_baked_into_the_drawings_it_cuts() {
    let (project, shot) = cut_huhu(|_| {});
    let rig = rig_of(&project, &shot, "Huhu").unwrap();
    assert_eq!(rig.cuts.len(), 1);
    let packed = atlas(&project, &shot, &rig, "huhu", &AtlasOptions::default()).unwrap();
    let head = layer_named(&shot, "Head").unwrap();
    // Inverted, only the right half is kept: from 0 to 10, which is 5 units a side.
    let place = packed.placed[&head.drawings[0].id];
    assert_eq!((place.position, place.size), ([0.0, -5.0], [5.0, 10.0]));

    // Not inverted, the other half.
    let (project, shot) = cut_huhu(|cutter| {
        cutter.params.insert("inverted".into(), Param::of(Value::Switch(false)));
    });
    let rig = rig_of(&project, &shot, "Huhu").unwrap();
    let packed = atlas(&project, &shot, &rig, "huhu", &AtlasOptions::default()).unwrap();
    let place = packed.placed[&layer_named(&shot, "Head").unwrap().drawings[0].id];
    assert_eq!((place.position, place.size), ([-5.0, -5.0], [5.0, 10.0]));
}

#[test]
fn a_cut_steady_in_its_animation_says_nothing_one_that_moves_is_said() {
    let (project, board) = on_board(cut_huhu(|_| {}).1, |_| {});
    assert!(check(&project, board, "Huhu", crate::Cuts::Bake).iter().all(|problem| !problem.message.contains("Head-Matte")));

    // The walk turns the head against the body from its first frame on.
    let (project, board) = on_board(cut_huhu(|_| {}).1, |walk| {
        let peg = walk.pegs.iter_mut().find(|peg| peg.name == "Head-P").unwrap();
        let peg = Arc::make_mut(peg);
        peg.animation.rotation.set(0, 0.0);
        peg.animation.rotation.set(8, 30.0);
    });
    let problems = check(&project, board, "Huhu", crate::Cuts::Bake);
    let said: Vec<&Problem> = problems.iter().filter(|problem| problem.message.contains("Head-Matte")).collect();
    assert_eq!(said.len(), 1, "{:?}", messages(&problems));
    assert!(
        said[0].message.starts_with("Head-Matte is baked into Head's drawings as the first frame cuts them; then Body moves against it by up to"),
        "{}",
        said[0].message
    );
    assert_eq!((said[0].shot, said[0].frame), (project.shots[1].id, Some(1)));
}

#[test]
fn an_animation_that_starts_cut_otherwise_shows_drawings_baked_for_it() {
    let (project, board) = on_board(cut_huhu(|_| {}).1, |walk| {
        // The walk's head stands 4 units to the right all through: less of it is cut away.
        let peg = walk.pegs.iter_mut().find(|peg| peg.name == "Head-P").unwrap();
        Arc::make_mut(peg).transform.position = [4.0, 0.0];
    });
    let problems = check(&project, board, "Huhu", crate::Cuts::Bake);
    assert!(problems.iter().all(|problem| !problem.message.contains("Head-Matte")), "{:?}", messages(&problems));

    let shots: Vec<&Shot> = project.shots.iter().map(|shot| &**shot).collect();
    let mut rig = rig_of(&project, shots[0], "Huhu").unwrap();
    place(shots[0], &shots, &mut rig.cuts);
    assert_eq!(rig.cuts[0].placings.iter().map(|placing| placing.shot.as_str()).collect::<Vec<_>>(), ["walk"]);
    let packed = atlas(&project, shots[0], &rig, "huhu", &AtlasOptions::default()).unwrap();
    let head = layer_named(shots[0], "Head").unwrap();
    // 8 pixels farther over the body, the head keeps 18 of its 20.
    let walked = packed.baked[&(head.drawings[0].id, "walk".to_string())];
    assert_eq!((walked.position, walked.size), ([-4.0, -5.0], [9.0, 10.0]));

    let animations = shots.iter().map(|shot| animation(&project, shot, &rig, "Huhu").unwrap().0).collect();
    let made = package(&project, &rig, animations, &packed);
    assert!(made.skins[0].attachments.iter().any(|attachment| attachment.name == "1@walk"));
    let slot = rig.layers.iter().position(|id| *id == head.id).unwrap() as u32;
    let shown = |name: &str| {
        let animation = made.animations.iter().find(|animation| animation.name == name).unwrap();
        animation.timelines.iter().find_map(|timeline| match timeline {
            Timeline::Show { slot: of, keys } if *of == slot => Some(keys.iter().map(|key| key.attachment.clone()).collect::<Vec<_>>()),
            _ => None,
        })
    };
    // Each shows its own from the start, so that one after the other changes them back.
    assert_eq!(shown("walk").unwrap()[0].as_deref(), Some("1@walk"));
    assert_eq!(shown(&shots[0].name).unwrap()[0].as_deref(), Some("1"));
    iskra_game_format::check(&made).unwrap();
}

#[test]
fn a_cut_by_a_matte_outside_the_character_is_left_out_and_said() {
    let (mut project, mut shot) = cut_huhu(|_| {});
    let background = shot.layers.iter().find(|layer| layer.name == "Background").unwrap().id;
    let cutter = Arc::make_mut(shot.effects.last_mut().unwrap());
    cutter.inputs.insert(MATTE.into(), Source::Layer(background));
    let rig = rig_of(&project, &shot, "Huhu").unwrap();
    assert!(rig.cuts.is_empty());
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    let problems = check(&project, board, "Huhu", crate::Cuts::Bake);
    assert!(
        messages(&problems).contains(&"Head-Matte cuts Head by Background, which is not in Huhu: left out, the game draws Head whole"),
        "{:?}",
        messages(&problems)
    );
}

#[test]
fn an_effect_on_a_top_pegs_layers_is_said_to_be_left_out() {
    let (mut project, mut shot) = huhu();
    let head = layer_named(&shot, "Head").unwrap().id;
    let mut blur = Effect::new(EffectId(project.new_id()), "Blur-Head", effect_kind("blur").unwrap());
    blur.inputs.insert(PICTURE.into(), Source::Layer(head));
    for composite in &mut shot.composites {
        for input in &mut Arc::make_mut(composite).inputs {
            if *input == Source::Layer(head) {
                *input = Source::Effect(blur.id);
            }
        }
    }
    shot.effects.push(Arc::new(blur));
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    // Body-P is a character of its own, a top peg, with no group to be found in.
    let problems = check(&project, board, "Body-P", crate::Cuts::Bake);
    assert!(messages(&problems).contains(&"Blur-Head is an effect: left out"), "{:?}", messages(&problems));
}

/// What `cuts` makes of a board: the export with the cutters as the runtime's.
fn clipped(project: &Project, board: StoryboardId) -> crate::GameExport {
    let options = AtlasOptions { cuts: crate::Cuts::Clip, ..AtlasOptions::default() };
    crate::export(project, board, "Huhu", "huhu", &options).unwrap()
}

#[test]
fn a_cut_exported_as_a_clip_is_the_runtime_s_and_bakes_nothing() {
    // The walk's head stands over, which the bake would bake again for it.
    let (project, board) = on_board(cut_huhu(|_| {}).1, |walk| {
        let peg = walk.pegs.iter_mut().find(|peg| peg.name == "Head-P").unwrap();
        Arc::make_mut(peg).transform.position = [4.0, 0.0];
    });
    let made = clipped(&project, board);
    let slot = |name: &str| made.package.slots.iter().position(|slot| slot.name == name).unwrap() as u32;
    let clip = iskra_game_format::Clip { name: "Head-Matte".into(), inverted: true, on: true, cut: vec![slot("Head")], matte: vec![slot("Body")] };
    assert_eq!(made.package.clips, [clip]);
    // The head whole, and no drawing baked for the walk.
    assert!(made.package.skins.iter().flat_map(|skin| &skin.attachments).all(|attachment| !attachment.name.contains('@')));
    let head = made.package.skins[0].attachments.iter().find(|attachment| attachment.slot == slot("Head") && attachment.name == "1").unwrap();
    assert_eq!(head.size, [10.0, 10.0]);
    // Nothing of the bake is said: a cut that moves is the runtime's to follow.
    assert!(made.warnings.iter().all(|problem| !problem.message.contains("Head-Matte")), "{:?}", messages(&made.warnings));
    // The matte's shape, for a runtime to cut by geometry: the body's box, whole.
    let body: Vec<u32> = made.package.skins.iter().flat_map(|skin| &skin.attachments).filter(|a| a.slot == slot("Body")).map(|a| a.region).collect();
    assert_eq!(made.package.mattes.iter().map(|matte| matte.region).collect::<Vec<_>>(), body);
    let (matte, region) = (&made.package.mattes[0], made.package.atlas.regions[body[0] as usize]);
    let area: f32 = matte
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|at| matte.points[at as usize]);
            -((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        })
        .sum();
    assert!((area - (region.width * region.height) as f32).abs() < 1e-2, "{area} for {region:?}");
    let bytes = iskra_game_format::write(&made.package).unwrap();
    assert_eq!(iskra_game_format::read(&bytes).unwrap(), made.package);
}

/// Baked, the cutters are not the runtime's, and their mattes have no shapes.
#[test]
fn a_baked_cut_has_no_matte_shapes() {
    let (project, board) = on_board(cut_huhu(|_| {}).1, |_| {});
    let made = crate::export(&project, board, "Huhu", "huhu", &AtlasOptions { cuts: crate::Cuts::Bake, ..AtlasOptions::default() }).unwrap();
    assert!(made.package.clips.is_empty() && made.package.mattes.is_empty());
}

#[test]
fn a_clip_is_switched_off_where_its_cutter_is_off_or_gone() {
    let (project, board) = on_board(cut_huhu(|_| {}).1, |walk| {
        walk.effects.retain(|effect| effect.name != "Head-Matte");
    });
    let made = clipped(&project, board);
    let walk = made.package.animations.iter().find(|animation| animation.name == "walk").unwrap();
    let off = iskra_game_format::ClipKey { time: 0.0, on: false };
    assert!(walk.timelines.contains(&Timeline::Clip { clip: 0, keys: vec![off] }), "{:?}", walk.timelines);
    let first = &made.package.animations[0];
    assert!(!first.timelines.iter().any(|timeline| matches!(timeline, Timeline::Clip { .. })));
    assert!(
        messages(&made.warnings).contains(&"Head-Matte, a cutter of the rig, is not here: the game switches it off here"),
        "{:?}",
        messages(&made.warnings)
    );

    let (project, board) = on_board(cut_huhu(|_| {}).1, |walk| {
        Arc::make_mut(walk.effects.iter_mut().find(|effect| effect.name == "Head-Matte").unwrap()).enabled = false;
    });
    let made = clipped(&project, board);
    let walk = made.package.animations.iter().find(|animation| animation.name == "walk").unwrap();
    assert!(walk.timelines.contains(&Timeline::Clip { clip: 0, keys: vec![off] }));
}

#[test]
fn a_clip_by_a_matte_the_game_does_not_draw_is_left_out() {
    let (mut project, mut shot) = cut_huhu(|_| {});
    // The body only cuts: it is in no composite, so it is not drawn and is not a slot.
    let body = layer_named(&shot, "Body").unwrap().id;
    for composite in &mut shot.composites {
        Arc::make_mut(composite).inputs.retain(|input| *input != Source::Layer(body));
    }
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    let made = clipped(&project, board);
    assert!(made.package.clips.is_empty());
    assert!(
        messages(&made.warnings).contains(&"Head-Matte cuts by Body, which the game does not draw: left out, the game draws Head whole"),
        "{:?}",
        messages(&made.warnings)
    );
}

#[test]
fn a_baked_cut_whose_matte_a_curve_bends_is_said_not_to_follow() {
    let (mut project, mut shot) = cut_huhu(|_| {});
    let curve = iskra_model::DeformerId(project.new_id());
    layer_mut(&mut shot, "Body").deformer = Some(curve);
    shot.deformers.push(Arc::new(iskra_model::Deformer::curve(curve, "Belly", &[[0.0, 0.0], [10.0, 0.0]])));
    Arc::make_mut(&mut shot.groups[0]).members.insert(curve.0);
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    let said = "Head-Matte is baked into Head's drawings unbent, and Body is bent by Belly as the game plays: the cut does not follow it; --cuts clip does";
    assert!(messages(&check(&project, board, "Huhu", crate::Cuts::Bake)).contains(&said));
    assert!(!messages(&check(&project, board, "Huhu", crate::Cuts::Clip)).contains(&said));
}
