use std::sync::Arc;

use iskra_game_format::{Bone, Property};
use iskra_model::{CycleKind, Interp, Shot, Slope};

use super::*;
use crate::rig::rig;
use crate::rig::tests::huhu;

fn peg_mut<'a>(shot: &'a mut Shot, name: &str) -> &'a mut Peg {
    Arc::make_mut(shot.pegs.iter_mut().find(|peg| peg.name == name).unwrap())
}

fn bone_keys(animation: &Animation, bone: u32, property: Property) -> Option<&[Key]> {
    animation.timelines.iter().find_map(|timeline| match timeline {
        Timeline::Bone { bone: b, property: p, keys } if *b == bone && *p == property => Some(keys.as_slice()),
        _ => None,
    })
}

/// Every bone's values, as the animation gives them on each frame, are the shot's.
fn same_on_every_frame(animation: &Animation, rig: &Rig, shot: &Shot) {
    for (index, (bone, peg)) in rig.bones.iter().zip(&rig.pegs).enumerate() {
        let Some(peg) = peg.and_then(|id| shot.peg(id)) else { continue };
        for frame in 0..shot.duration {
            let pose = peg.transform_at(frame);
            let wanted = [pose.position[0], pose.position[1], pose.rotation, pose.scale[0], pose.scale[1], pose.skew];
            for (property, wanted) in Property::ALL.into_iter().zip(wanted) {
                let got = match bone_keys(animation, index as u32, property) {
                    Some(keys) => value_at(keys, frame as f32 / 24.0).unwrap(),
                    None => setup_value(bone, property),
                };
                assert!(near(f64::from(got), wanted), "{}'s {property:?} on frame {frame}: {got}, not {wanted}", bone.name);
            }
        }
    }
}

fn setup_value(bone: &Bone, property: Property) -> f32 {
    let setup = &bone.setup;
    match property {
        Property::X => setup.position[0],
        Property::Y => setup.position[1],
        Property::Rotation => setup.rotation,
        Property::ScaleX => setup.scale[0],
        Property::ScaleY => setup.scale[1],
        Property::Skew => setup.skew,
    }
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|problem| problem.message.as_str()).collect()
}

#[test]
fn the_rig_shot_is_an_animation_of_its_keys_and_exposures() {
    let (project, shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let (animation, warnings) = animation(&project, &shot, &rig, "Huhu").unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((animation.name.as_str(), animation.duration), ("Shot_01", 2.0));

    // The head turns from 15 to -15 over the first 8 frames, straight; nothing else moves.
    let keys = bone_keys(&animation, 2, Property::Rotation).unwrap();
    assert_eq!(keys, [Key { time: 0.0, value: 15.0, curve: Curve::Linear }, Key { time: 8.0 / 24.0, value: -15.0, curve: Curve::Linear }]);
    assert_eq!(animation.timelines.iter().filter(|line| matches!(line, Timeline::Bone { .. })).count(), 1);

    // The head shows its two drawings, four frames each, then nothing; the body one, then nothing.
    let shows: Vec<(u32, Vec<(f32, Option<&str>)>)> = animation
        .timelines
        .iter()
        .filter_map(|line| match line {
            Timeline::Show { slot, keys } => Some((*slot, keys.iter().map(|key| (key.time, key.attachment.as_deref())).collect())),
            _ => None,
        })
        .collect();
    assert_eq!(shows, [(0, vec![(0.0, Some("1")), (4.0 / 24.0, None)]), (1, vec![(0.0, Some("1")), (4.0 / 24.0, Some("2")), (8.0 / 24.0, None)])]);
    assert!(!animation.timelines.iter().any(|line| matches!(line, Timeline::Order { .. })), "drawn as the setup is");
    same_on_every_frame(&animation, &rig, &shot);
}

#[test]
fn eases_and_curves_are_curves_as_iskra_has_them() {
    let (project, mut shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let head = peg_mut(&mut shot, "Head-P");
    head.animation.rotation.key_mut(0).unwrap().out = Interp::Ease;
    head.animation.rotation.key_mut(8).unwrap().into = Interp::Curve(Slope { reach: 0.6, speed: 2.5 });
    head.animation.scale.set(2, [1.0, 1.0]);
    head.animation.scale.set(20, [2.0, 0.5]);
    head.animation.scale.key_mut(2).unwrap().out = Interp::Curve(Slope { reach: 0.2, speed: -1.0 });
    // A move along a straight line is the line, eased, whatever way it goes.
    head.animation.position.set(0, [0.0, 0.0]);
    head.animation.position.set(12, [30.0, -40.0]);
    head.animation.position.key_mut(12).unwrap().into = Interp::Ease;

    let (animation, warnings) = animation(&project, &shot, &rig, "Huhu").unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let keys = bone_keys(&animation, 2, Property::Rotation).unwrap();
    assert_eq!(keys.len(), 2, "no frame sampled");
    assert!(matches!(keys[0].curve, Curve::Bezier(..)));
    assert_eq!(bone_keys(&animation, 2, Property::ScaleY).unwrap().len(), 2);
    assert_eq!(bone_keys(&animation, 2, Property::X).unwrap().len(), 2);
    same_on_every_frame(&animation, &rig, &shot);
}

#[test]
fn a_motion_path_a_chart_and_a_cycle_are_sampled() {
    let (project, mut shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let body = peg_mut(&mut shot, "Body-P");
    // Round a corner: the smooth path through three keys bends.
    body.animation.position.set(0, [0.0, 0.0]);
    body.animation.position.set(10, [100.0, 0.0]);
    body.animation.position.set(20, [100.0, 100.0]);
    // The head's turn timed by a chart, and its skew swung back and forth for ever.
    let head = peg_mut(&mut shot, "Head-P");
    assert!(head.animation.rotation.set_chart(0, &[0.05, 0.1, 0.2, 0.4, 0.6, 0.8, 0.95]));
    head.animation.skew.set(30, 0.0);
    head.animation.skew.set(34, 10.0);
    assert!(head.animation.skew.set_cycle(30, 34, CycleKind::PingPong, false));

    let (animation, warnings) = animation(&project, &shot, &rig, "Huhu").unwrap();
    assert_eq!(
        messages(&warnings),
        [
            "Body-P's x moves along a motion path that bends from frame 0 to 9: sampled on every frame",
            "Body-P's x moves along a motion path that bends from frame 10 to 19: sampled on every frame",
            "Body-P's y moves along a motion path that bends from frame 0 to 9: sampled on every frame",
            "Body-P's y moves along a motion path that bends from frame 10 to 19: sampled on every frame",
            "Head-P's rotation moves by a timing chart from frame 0 to 7: sampled on every frame",
        ],
        "a cycle is not warned of"
    );
    assert_eq!(bone_keys(&animation, 2, Property::Skew).unwrap().len(), 2 + (47 - 34), "a key on each frame the cycle repeats on");
    same_on_every_frame(&animation, &rig, &shot);
}

#[test]
fn a_bend_sampled_on_one_frame_is_not_warned_of() {
    let (project, mut shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    // A tight corner: a key every other frame, so each bend is one frame between keys.
    let body = peg_mut(&mut shot, "Body-P");
    body.animation.position.set(0, [0.0, 0.0]);
    body.animation.position.set(2, [100.0, 0.0]);
    body.animation.position.set(4, [100.0, 100.0]);
    let (animation, warnings) = animation(&project, &shot, &rig, "Huhu").unwrap();
    assert!(messages(&warnings).iter().all(|message| !message.contains("bends")), "{:?}", messages(&warnings));
    assert!(bone_keys(&animation, 1, Property::X).unwrap().len() > 3, "the frame between is still a key of its own");
    same_on_every_frame(&animation, &rig, &shot);
}

#[test]
fn depths_are_a_draw_order() {
    let (project, mut shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    // The body comes in front of the head from frame 6 to 9.
    let body = peg_mut(&mut shot, "Body-P");
    body.animation.depth.set(5, 0.0);
    body.animation.depth.set(6, 1.0);
    body.animation.depth.key_mut(5).unwrap().out = Interp::Hold;
    body.animation.depth.set(10, 0.0);
    body.animation.depth.key_mut(6).unwrap().out = Interp::Hold;
    // The head rides on the body, so it comes too: hold its depth back.
    let head = peg_mut(&mut shot, "Head-P");
    head.animation.depth.set(5, 0.0);
    head.animation.depth.set(6, -1.0);
    head.animation.depth.key_mut(5).unwrap().out = Interp::Hold;
    head.animation.depth.set(10, 0.0);
    head.animation.depth.key_mut(6).unwrap().out = Interp::Hold;

    let (animation, _) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let keys = animation.timelines.iter().find_map(|line| if let Timeline::Order { keys } = line { Some(keys.clone()) } else { None }).unwrap();
    let order: Vec<(f32, Option<Vec<u32>>)> = keys.into_iter().map(|key| (key.time, key.order)).collect();
    assert_eq!(order, [(0.0, None), (6.0 / 24.0, Some(vec![1, 0])), (10.0 / 24.0, None)]);
}

#[test]
fn another_shot_is_matched_to_the_rig_by_name() {
    let (project, rig_shot) = huhu();
    let rig = rig(&project, &rig_shot, "Huhu").unwrap();
    let mut walk = Shot { name: "walk".into(), ..rig_shot.clone() };
    // Unkeyed, the head stands turned here: a key of it.
    let head = peg_mut(&mut walk, "Head-P");
    head.animation.rotation = Default::default();
    head.transform.rotation = 30.0;
    let (animation, _) = animation(&project, &walk, &rig, "Huhu").unwrap();
    assert_eq!(animation.name, "walk");
    assert_eq!(bone_keys(&animation, 2, Property::Rotation).unwrap(), [Key { time: 0.0, value: 30.0, curve: Curve::Linear }]);

    // A peg renamed is the rig's gone and one the rig has not.
    let mut renamed = walk.clone();
    peg_mut(&mut renamed, "Head-P").name = "Noggin-P".into();
    let problems = super::animation(&project, &renamed, &rig, "Huhu").unwrap_err();
    assert_eq!(
        messages(&problems),
        ["the rig's peg Head-P is not in Huhu here", "Head is under Noggin-P here and under Head-P in the rig", "Noggin-P is in Huhu here and not in the rig"]
    );

    // A layer put under another peg.
    let mut moved = walk.clone();
    let body_peg = moved.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    Arc::make_mut(moved.layers.iter_mut().find(|layer| layer.name == "Head").unwrap()).parent = Some(body_peg);
    let problems = super::animation(&project, &moved, &rig, "Huhu").unwrap_err();
    assert_eq!(messages(&problems), ["Head is under Body-P here and under Head-P in the rig"]);

    // A drawing the rig has not.
    let mut drawn = walk.clone();
    let head = Arc::make_mut(drawn.layers.iter_mut().find(|layer| layer.name == "Head").unwrap());
    head.drawings[1].name = "3".into();
    let problems = super::animation(&project, &drawn, &rig, "Huhu").unwrap_err();
    assert_eq!(messages(&problems), ["Head shows 3, which the rig's Head has not"]);
    assert_eq!(problems[0].frame, Some(4));

    // No Huhu at all.
    let mut empty = walk;
    empty.groups.clear();
    assert_eq!(messages(&super::animation(&project, &empty, &rig, "Huhu").unwrap_err()), ["no group or peg called Huhu"]);
}

#[test]
fn a_board_s_shots_come_in_its_order() {
    let project = Project::default();
    let board = project.storyboards[0].id;
    assert_eq!(board_shots(&project, board), [project.shots[0].id]);
}

/// Huhu's shot with a footstep on the body peg, keyed on frames 4 and 12 (the second with a
/// string of its own) and on 60, past the end; and a free event outside the group.
fn stepping() -> (Project, Shot) {
    use iskra_model::{Event, EventId, EventKey};
    let (mut project, mut shot) = huhu();
    let body = shot.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    let mut step = Event { int: 1, float: 0.5, string: "dust".into(), ..Event::new(EventId(project.new_id()), "footstep", Some(body)) };
    step.set_key(EventKey::at(4));
    step.set_key(EventKey { string: Some("mud".into()), ..EventKey::at(12) });
    step.set_key(EventKey::at(60));
    let mut apart = Event::new(EventId(project.new_id()), "thunder", None);
    apart.set_key(EventKey::at(2));
    shot.events.extend([step, apart].map(Arc::new));
    (project, shot)
}

fn event_keys(animation: &Animation) -> Vec<iskra_game_format::EventKey> {
    animation.timelines.iter().find_map(|line| if let Timeline::Event { keys } = line { Some(keys.clone()) } else { None }).unwrap_or_default()
}

#[test]
fn a_character_s_events_fire_on_their_keys_with_what_is_not_their_defaults() {
    let (project, shot) = stepping();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(rig.events, [iskra_game_format::Event { name: "footstep".into(), int: 1, float: 0.5, string: "dust".into() }], "not the free one outside it");
    let (animation, warnings) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let keys = event_keys(&animation);
    let fired: Vec<(f32, u32, Option<&str>)> = keys.iter().map(|key| (key.time, key.event, key.string.as_deref())).collect();
    assert_eq!(fired, [(4.0 / 24.0, 0, None), (12.0 / 24.0, 0, Some("mud"))]);
    assert!(keys.iter().all(|key| key.int.is_none() && key.float.is_none()));
    assert_eq!(messages(&warnings), ["footstep fires on frame 60, past the end of Shot_01: left out"]);
}

#[test]
fn another_shot_s_events_are_the_rig_s_by_name_with_its_own_values_where_they_differ() {
    let (project, shot) = stepping();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let mut walk = shot.clone();
    // Its footstep's defaults are other than the rig's: its keys fire them all the same.
    let step = Arc::make_mut(walk.events.iter_mut().find(|event| event.name == "footstep").unwrap());
    (step.int, step.string) = (2, "snow".into());
    step.keys.retain(|key| key.frame == 4);
    let (walked, _) = animation(&project, &walk, &rig, "Huhu").unwrap();
    let keys = event_keys(&walked);
    assert_eq!((keys.len(), keys[0].int, keys[0].float, keys[0].string.as_deref()), (1, Some(2), None, Some("snow")));
    // One the rig has not is an error; none at all is no event timeline.
    let mut other = walk.clone();
    Arc::make_mut(other.events.iter_mut().find(|event| event.name == "footstep").unwrap()).name = "stomp".into();
    let refused = animation(&project, &other, &rig, "Huhu").unwrap_err();
    assert_eq!(messages(&refused), ["stomp is an event here and not in the rig"]);
    let mut quiet = walk.clone();
    quiet.events.clear();
    assert!(event_keys(&animation(&project, &quiet, &rig, "Huhu").unwrap().0).is_empty());
}

#[test]
fn a_board_s_events_go_into_the_package_and_read_back() {
    let (mut project, shot) = stepping();
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    let problems = crate::check(&project, board, "Huhu", crate::Cuts::Bake);
    assert!(problems.iter().any(|problem| problem.message.contains("past the end")), "{problems:?}");
    let made = crate::export(&project, board, "Huhu", "huhu", &crate::AtlasOptions::default()).unwrap();
    assert_eq!(made.package.events.len(), 1);
    let bytes = iskra_game_format::write(&made.package).unwrap();
    assert_eq!(iskra_game_format::read(&bytes).unwrap(), made.package);
    assert_eq!(event_keys(&made.package.animations[0]).len(), 2);
}

#[test]
fn a_pivot_is_the_rig_s_as_near_as_the_package_keeps_it_and_one_moved_is_said() {
    let (project, mut shot) = huhu();
    // A pivot an f32 does not hold exactly, as one dragged with the pivot tool.
    peg_mut(&mut shot, "Head-P").transform.pivot = [12.3, -40.7];
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let said = |shot: &Shot| {
        let (_, warnings) = animation(&project, shot, &rig, "Huhu").unwrap();
        warnings.into_iter().filter(|problem| problem.message.contains("pivot")).map(|problem| problem.message).collect::<Vec<_>>()
    };
    assert_eq!(said(&shot), Vec::<String>::new(), "the rig shot's own pivot is the rig's");
    let mut moved = shot.clone();
    peg_mut(&mut moved, "Head-P").transform.pivot = [12.3, -30.0];
    assert_eq!(said(&moved), ["Head-P's pivot is not the rig's: the rig's is used"]);
}
