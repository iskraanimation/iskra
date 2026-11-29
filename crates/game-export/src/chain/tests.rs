use std::sync::Arc;

use iskra_game_format::{ChainProperty, CurveProperty, IkProperty, Key, Timeline, value_at};
use iskra_model::{Bone, Deformer, DeformerId, Follow, Ik, Project, Shot};

use crate::rig::tests::{huhu, layer, peg};
use crate::{Severity, animation, rig};

/// Huhu with an arm: a layer under the body bent by a chain of two bones, whose IK reaches
/// for the hand peg, and an elbow peg riding the chain's middle joint.
pub(crate) fn armed() -> (Project, Shot) {
    let (mut project, mut shot) = huhu();
    let body = shot.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    let mut hand = peg(&mut project, "Hand-P", Some(body));
    hand.transform.position = [40.0, 10.0];
    let chain = DeformerId(project.new_id());
    let mut elbow = peg(&mut project, "Elbow-P", Some(body));
    elbow.follows = Some(Follow { deformer: chain, point: Some(1), bends: false });
    let mut arm = layer(&mut project, "Arm", Some(body), &["1"]);
    arm.deformer = Some(chain);
    let mut bones = Deformer::new(chain, "Arm Bones", [0.0, -20.0], vec![Bone::at_rest(0.0, 30.0), Bone::at_rest(10.0, 25.0)]);
    bones.bones[1].round = 6.0;
    bones.bones[1].turns.set(0, 0.0);
    bones.bones[1].turns.set(12, 40.0);
    bones.ik = Some(Ik { on: true, peg: Some(hand.id), flip: true, ..Ik::default() });
    let group = Arc::make_mut(&mut shot.groups[0]);
    group.members.extend([hand.id.0, elbow.id.0, arm.id.0, chain.0]);
    shot.connect_on_top(arm.id);
    shot.layers.push(Arc::new(arm));
    shot.pegs.extend([hand, elbow].map(Arc::new));
    shot.deformers.push(Arc::new(bones));
    (project, shot)
}

fn deformer_mut<'a>(shot: &'a mut Shot, name: &str) -> &'a mut Deformer {
    Arc::make_mut(shot.deformers.iter_mut().find(|deformer| deformer.name == name).unwrap())
}

#[test]
fn a_chain_is_exported_with_its_slots_its_followers_and_its_ik() {
    let (project, shot) = armed();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let chains = &rig.chains;
    assert_eq!(chains.chains.len(), 1);
    let chain = &chains.chains[0];
    let bone = |name: &str| rig.bones.iter().position(|bone| bone.name == name).unwrap() as u32;
    let slot = rig.slots.iter().position(|slot| slot.name == "Arm").unwrap() as u32;
    assert_eq!((chain.name.as_str(), chain.bone, chain.origin, chain.start), ("Arm Bones", bone("Body-P"), [0.0, -20.0], None));
    assert_eq!(chain.bones.iter().map(|bone| (bone.rest_angle, bone.length, bone.round)).collect::<Vec<_>>(), [(0.0, 30.0, 0.0), (10.0, 25.0, 6.0)]);
    assert_eq!(chain.slots, [slot]);
    assert_eq!(chain.followers, [iskra_game_format::Follower { bone: bone("Elbow-P"), point: Some(1), bends: false }]);
    let ik = chains.iks[0];
    assert_eq!((ik.chain, ik.on, ik.flip, ik.stretch, ik.point, ik.goal_bone), (0, true, true, false, None, Some(bone("Hand-P"))));
    assert!(!rig.warnings.iter().any(|problem| problem.message.contains("follows")), "{:?}", rig.warnings);
}

#[test]
fn a_chain_s_pose_and_its_ik_s_switch_are_keyed() {
    let (project, mut shot) = armed();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let bones = deformer_mut(&mut shot, "Arm Bones");
    bones.offsets.set(0, [0.0, 0.0]);
    bones.offsets.set(6, [4.0, -2.0]);
    let ik = bones.ik.as_mut().unwrap();
    ik.ons.set(0, true);
    ik.ons.set(8, false);
    ik.hold();
    let (animation, _) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let chain_keys = |property, bone| {
        animation.timelines.iter().find_map(|timeline| match timeline {
            Timeline::Chain { chain: 0, property: p, bone: b, keys } if *p == property && *b == bone => Some(keys.clone()),
            _ => None,
        })
    };
    // Each value as Iskra has it on every frame, the turn of the second bone and the offset.
    let deformer = shot.deformers.iter().find(|deformer| deformer.name == "Arm Bones").unwrap();
    let turn = chain_keys(ChainProperty::Turn, 1).unwrap();
    let offset_x = chain_keys(ChainProperty::OffsetX, 0).unwrap();
    for frame in 0..shot.duration {
        let time = frame as f32 / 24.0;
        assert!((f64::from(value_at(&turn, time).unwrap()) - deformer.bones[1].turn_at(frame)).abs() < 1e-3, "turn on frame {frame}");
        assert!((f64::from(value_at(&offset_x, time).unwrap()) - deformer.offset_at(frame)[0]).abs() < 1e-3, "offset on frame {frame}");
    }
    assert_eq!(chain_keys(ChainProperty::Turn, 0), None, "the first bone does not turn");
    let on = animation.timelines.iter().find_map(|timeline| match timeline {
        Timeline::Ik { ik: 0, property: IkProperty::On, keys } => Some(keys.clone()),
        _ => None,
    });
    assert_eq!(
        on.unwrap(),
        [Key { time: 0.0, value: 1.0, curve: iskra_game_format::Curve::Held }, Key { time: 8.0 / 24.0, value: 0.0, curve: iskra_game_format::Curve::Held }]
    );
    // The goal is the hand's: no goal timeline.
    assert!(!animation.timelines.iter().any(|timeline| matches!(timeline, Timeline::Ik { property: IkProperty::GoalX | IkProperty::GoalY, .. })));
}

#[test]
fn an_ik_with_a_goal_of_its_own_keys_the_goal() {
    let (project, mut shot) = armed();
    deformer_mut(&mut shot, "Arm Bones").ik.as_mut().unwrap().peg = None;
    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(rig.chains.iks[0].goal_bone, None);
    let ik = deformer_mut(&mut shot, "Arm Bones").ik.as_mut().unwrap();
    ik.goals.set(0, [10.0, 0.0]);
    ik.goals.set(10, [30.0, 5.0]);
    let (animation, _) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let goal_y = animation.timelines.iter().find_map(|timeline| match timeline {
        Timeline::Ik { ik: 0, property: IkProperty::GoalY, keys } => Some(keys.clone()),
        _ => None,
    });
    assert_eq!(goal_y.unwrap().last().unwrap().value, 5.0);
}

#[test]
fn another_shot_s_chain_must_be_the_rig_s() {
    let (project, shot) = armed();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let errors = |change: fn(&mut Shot)| {
        let mut other = shot.clone();
        change(&mut other);
        let found = animation(&project, &other, &rig, "Huhu").unwrap_err();
        found.into_iter().filter(|problem| problem.severity == Severity::Error).map(|problem| problem.message).collect::<Vec<_>>()
    };
    assert_eq!(
        errors(|shot| deformer_mut(shot, "Arm Bones").name = "Limb".into()),
        [
            "the rig's chain Arm Bones is not in the character here",
            "Limb is a chain here and not in the rig",
            "Arm is bent by Limb here and by Arm Bones in the rig",
            "Elbow-P follows other bones here than in the rig"
        ]
    );
    assert_eq!(errors(|shot| deformer_mut(shot, "Arm Bones").bones.push(Bone::at_rest(0.0, 5.0))), ["Arm Bones has 3 bones here and 2 in the rig"]);
    assert_eq!(
        errors(|shot| Arc::make_mut(shot.pegs.iter_mut().find(|peg| peg.name == "Elbow-P").unwrap()).follows = None),
        ["Elbow-P follows other bones here than in the rig"]
    );
}

/// Armed Huhu with hair: the head bent by a curve of three points that a toe peg rides the end
/// of, its middle point with handles of its own; the curve's middle point and its offset
/// keyed, and its handles posed.
pub(crate) fn haired() -> (Project, Shot) {
    let (mut project, mut shot) = armed();
    let curve = DeformerId(project.new_id());
    let body = shot.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    let mut toe = peg(&mut project, "Toe-P", Some(body));
    toe.follows = Some(Follow { deformer: curve, point: None, bends: false });
    Arc::make_mut(shot.layers.iter_mut().find(|layer| layer.name == "Head").unwrap()).deformer = Some(curve);
    let mut hair = Deformer::curve(curve, "Hair", &[[0.0, 0.0], [10.0, 0.0], [20.0, 5.0]]);
    hair.spine[0].reach = 4.0;
    hair.spine[0].fade = 9.0;
    hair.spine[1].bend = Some(iskra_model::Bend { into: [-3.0, 1.0], out: [3.0, -1.0] });
    hair.spine[1].moves.set(0, [0.0, 0.0]);
    hair.spine[1].moves.set(12, [0.0, 6.0]);
    hair.spine[1].bends_into.set(0, [0.0, 0.0]);
    hair.spine[1].bends_into.set(12, [2.0, 0.0]);
    hair.spine[1].bends_out.set(0, [0.0, 0.0]);
    hair.spine[1].bends_out.set(12, [0.0, 0.0]);
    hair.offsets.set(0, [0.0, 0.0]);
    hair.offsets.set(8, [1.0, 2.0]);
    hair.ends = [2.0, 3.0];
    Arc::make_mut(&mut shot.groups[0]).members.extend([toe.id.0, curve.0]);
    shot.pegs.push(Arc::new(toe));
    shot.deformers.push(Arc::new(hair));
    (project, shot)
}

#[test]
fn a_curve_is_exported_with_its_points_its_slots_and_its_followers() {
    let (project, shot) = haired();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(rig.chains.chains.iter().map(|chain| chain.name.as_str()).collect::<Vec<_>>(), ["Arm Bones"]);
    let curve = &rig.chains.curves[0];
    let bone = |name: &str| rig.bones.iter().position(|bone| bone.name == name).unwrap() as u32;
    let slot = rig.slots.iter().position(|slot| slot.name == "Head").unwrap() as u32;
    assert_eq!((curve.name.as_str(), curve.bone, curve.start, curve.end, curve.closed, curve.ends), ("Hair", bone("Head-P"), None, None, false, [2.0, 3.0]));
    assert_eq!(curve.points.iter().map(|point| point.at).collect::<Vec<_>>(), [[0.0, 0.0], [10.0, 0.0], [20.0, 5.0]]);
    assert_eq!((curve.points[0].reach, curve.points[0].fade, curve.points[0].handles), (4.0, 9.0, None));
    let middle = curve.points[1];
    assert_eq!((middle.handles, middle.posed), (Some(iskra_game_format::Handles { into: [-3.0, 1.0], out: [3.0, -1.0] }), true));
    assert!(!curve.points[0].posed);
    assert_eq!(curve.slots, [slot]);
    assert_eq!(curve.followers, [iskra_game_format::Follower { bone: bone("Toe-P"), point: None, bends: false }]);
    assert!(!rig.warnings.iter().any(|problem| problem.message.contains("follows")), "{:?}", rig.warnings);
}

#[test]
fn a_curve_s_pose_is_keyed_as_iskra_has_it() {
    let (project, shot) = haired();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let (animation, _) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let keys = |property, point| {
        animation.timelines.iter().find_map(|timeline| match timeline {
            Timeline::Curve { curve: 0, property: p, point: n, keys } if *p == property && *n == point => Some(keys.clone()),
            _ => None,
        })
    };
    let hair = shot.deformers.iter().find(|deformer| deformer.name == "Hair").unwrap();
    let (moved, into, offset) = (keys(CurveProperty::PointY, 1).unwrap(), keys(CurveProperty::IntoX, 1).unwrap(), keys(CurveProperty::OffsetY, 0).unwrap());
    for frame in 0..shot.duration {
        let time = frame as f32 / 24.0;
        let near = |keys: &[Key], value: f64| (value_at(keys, time).unwrap() - value as f32).abs() < 1e-3;
        assert!(near(&moved, hair.spine[1].moved_at(frame)[1]), "frame {frame}");
        assert!(near(&into, hair.spine[1].bent_at(frame).into[0]), "frame {frame}");
        assert!(near(&offset, hair.offset_at(frame)[1]), "frame {frame}");
    }
    // What does not move has no timeline: the first point, the out handle all at its rest.
    assert!(keys(CurveProperty::PointY, 0).is_none() && keys(CurveProperty::OutX, 1).is_none());
}

#[test]
fn another_shot_s_curve_must_be_the_rig_s() {
    let (project, shot) = haired();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let mut other = shot.clone();
    deformer_mut(&mut other, "Hair").spine.pop();
    let found = animation(&project, &other, &rig, "Huhu").unwrap_err();
    assert!(found.iter().any(|problem| problem.message == "Hair has 2 points here and 3 in the rig"), "{found:?}");
    let mut other = shot.clone();
    deformer_mut(&mut other, "Hair").name = "Mane".into();
    let found: Vec<String> = animation(&project, &other, &rig, "Huhu").unwrap_err().into_iter().map(|problem| problem.message).collect();
    assert!(found.contains(&"the rig's curve Hair is not in the character here".to_string()), "{found:?}");
    assert!(found.contains(&"Mane is a curve here and not in the rig".to_string()), "{found:?}");
}

#[test]
fn a_board_with_a_chain_and_a_curve_is_checked_and_exported_whole() {
    let (mut project, shot) = haired();
    project.shots[0] = Arc::new(shot);
    let board = project.storyboards[0].id;
    let problems = crate::check(&project, board, "Huhu", crate::Cuts::Bake);
    let said: Vec<&str> = problems.iter().map(|problem| problem.message.as_str()).collect();
    assert!(!said.iter().any(|message| message.contains("Hair")), "{said:?}");
    let made = crate::export(&project, board, "Huhu", "huhu", &crate::AtlasOptions::default()).unwrap();
    assert_eq!((made.package.chains.len(), made.package.iks.len(), made.package.curves.len()), (1, 1, 1));
    let bytes = iskra_game_format::write(&made.package).unwrap();
    assert_eq!(iskra_game_format::read(&bytes).unwrap(), made.package);
}
