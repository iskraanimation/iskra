use std::sync::Arc;

use super::*;
use crate::{Bone, Clip, Drawing, Role};

fn peg(project: &mut Project, name: &str, parent: Option<PegId>) -> Peg {
    Peg {
        id: PegId(project.new_id()),
        name: name.into(),
        parent,
        transform: Transform::default(),
        animation: Default::default(),
        template: None,
        follows: None,
        inherit: Default::default(),
        matches: Default::default(),
    }
}

/// A layer under `parent` with drawings of these names, each exposed four frames.
fn layer(project: &mut Project, name: &str, parent: Option<PegId>, drawings: &[&str]) -> Layer {
    let mut layer = project.new_layer(name, Role::Animation);
    layer.parent = parent;
    for (at, name) in drawings.iter().enumerate() {
        let id = crate::DrawingId(project.new_id());
        layer.drawings.push(PoolDrawing { id, name: (*name).into(), drawing: Arc::new(Drawing::default()) });
        layer.exposure.set(at as u32 * 4, 4, Some(id));
    }
    layer
}

/// A shot called `name` holding Huhu: a group of a body peg, a head peg under it, a body and a
/// head layer, and an arm bent by a chain of two bones; and a background beside it.
fn huhu_shot(project: &mut Project, name: &str) -> Shot {
    let mut shot = project.new_shot(name, 24);
    let body = peg(project, "Body-P", None);
    let head = peg(project, "Head-P", Some(body.id));
    let chain = DeformerId(project.new_id());
    let mut arm = layer(project, "Arm", Some(body.id), &["1"]);
    arm.deformer = Some(chain);
    let bones = Deformer::new(chain, "Arm Bones", [0.0, 0.0], vec![Bone::at_rest(0.0, 20.0), Bone::at_rest(0.0, 20.0)]);
    let layers = [layer(project, "Body", Some(body.id), &["1", "2"]), layer(project, "Head", Some(head.id), &["1"]), arm];
    let background = layer(project, "Background", None, &["1"]);
    let group = Group {
        id: GroupId(project.new_id()),
        name: "Huhu".into(),
        members: [body.id.0, head.id.0, chain.0].into_iter().chain(layers.iter().map(|layer| layer.id.0)).collect(),
        folded: false,
        rows_folded: false,
        board: false,
        template: None,
    };
    for layer in layers.iter().chain([&background]) {
        shot.connect_on_top(layer.id);
    }
    shot.layers.extend(layers.into_iter().chain([background]).map(Arc::new));
    shot.pegs.extend([body, head].map(Arc::new));
    shot.deformers.push(Arc::new(bones));
    shot.groups.push(Arc::new(group));
    shot
}

/// A project whose storyboard plays Huhu Rig, Idle and Walk, each holding Huhu.
fn board() -> (Project, StoryboardId) {
    let mut project = Project::default();
    let board = project.storyboards[0].id;
    let first = project.shots[0].id;
    Arc::make_mut(&mut project.storyboards[0]).take(first);
    project.shots.clear();
    for (at, name) in ["Huhu Rig", "Idle", "Walk"].into_iter().enumerate() {
        let shot = huhu_shot(&mut project, name);
        let clip = Clip { shot: shot.id, start: at as u32 * 24, in_point: 0, out_point: 24 };
        project.shots.push(Arc::new(shot));
        Arc::make_mut(&mut project.storyboards[0]).put(clip, false).unwrap();
    }
    (project, board)
}

/// The character called `name` made, Huhu Rig its rig.
fn share(project: &mut Project, name: &str) -> Result<Made, String> {
    let rig = shot(project, "Huhu Rig").id;
    project.make_character(rig, name)
}

fn shot<'a>(project: &'a Project, name: &str) -> &'a Shot {
    project.shots.iter().find(|shot| shot.name == name).unwrap()
}

/// Change the shot called `name` as `change` says, as an edit does, and share it.
fn edit(project: &mut Project, name: &str, change: impl FnOnce(&mut Shot, &mut Project)) {
    let was = project.clone();
    let at = project.shots.iter().position(|shot| shot.name == name).unwrap();
    let mut shot = (*project.shots[at]).clone();
    change(&mut shot, project);
    project.shots[at] = Arc::new(shot);
    project.share(&was);
}

fn peg_named<'a>(shot: &'a mut Shot, name: &str) -> &'a mut Peg {
    Arc::make_mut(shot.pegs.iter_mut().find(|peg| peg.name == name).unwrap())
}

fn layer_named<'a>(shot: &'a mut Shot, name: &str) -> &'a mut Layer {
    Arc::make_mut(shot.layers.iter_mut().find(|layer| layer.name == name).unwrap())
}

fn names(shot: &Shot) -> Vec<&str> {
    let mut names: Vec<&str> = shot.layers.iter().map(|layer| layer.name.as_str()).chain(shot.pegs.iter().map(|peg| peg.name.as_str())).collect();
    names.sort();
    names
}

#[test]
fn a_character_is_made_of_a_board_with_one_of_its_shots_the_rig() {
    let (mut project, board) = board();
    let made = share(&mut project, "Huhu").unwrap();
    let character = project.character(made.character.unwrap()).unwrap().clone();
    let rig = shot(&project, "Huhu Rig");
    assert_eq!((character.rig, made.rig), (rig.id, Some(rig.id)), "the shot itself, not a copy");
    assert_eq!(project.shots.len(), 3);
    assert_eq!(project.storyboard_of(rig.id).map(|found| found.id), Some(board), "the rig stays on the storyboard");
    assert_eq!(project.role_of(rig.id), ShotRole::Rig);
    assert_eq!(character.animations.iter().map(|linked| project.shot(linked.shot).unwrap().name.as_str()).collect::<Vec<_>>(), ["Idle", "Walk"]);
    // Each node of the rig is linked to the one of its name in each shot, its drawings too.
    let walk = shot(&project, "Walk");
    assert_eq!(project.role_of(walk.id), ShotRole::Plain);
    let links = character.links_of(walk.id).unwrap();
    for layer in rig.layers.iter().filter(|layer| layer.name != "Background") {
        let ours = walk.layer(LayerId(links[&layer.id.0])).unwrap();
        assert_eq!(ours.name, layer.name);
        for drawing in &layer.drawings {
            let theirs = ours.drawings.iter().find(|found| found.id.0 == links[&drawing.id.0]).unwrap();
            assert_eq!(theirs.name, drawing.name);
            assert!(Arc::ptr_eq(&theirs.drawing, &drawing.drawing), "the pixels are shared");
        }
    }
    assert_eq!(made.added, []);
    // A board can make a character once, and not one of a name there is none of.
    assert!(share(&mut project, "Huhu").is_err());
    let (mut other, _) = self::board();
    assert_eq!(share(&mut other, "Nobody"), Err("Huhu Rig has no group or top peg called Nobody".to_string()));
    // Nor of a shot on no storyboard.
    let spare = other.new_shot("Spare", 24);
    let spare_id = spare.id;
    other.shots.push(Arc::new(spare));
    assert_eq!(other.make_character(spare_id, "Huhu"), Err("Spare is on no storyboard: its shots are the animations".to_string()));
}

#[test]
fn the_rig_shot_keeps_its_first_frame_and_loses_its_keys() {
    let (mut project, _) = board();
    let at = project.shots.iter().position(|shot| shot.name == "Huhu Rig").unwrap();
    let mut rig = (*project.shots[at]).clone();
    let body = peg_named(&mut rig, "Body-P");
    body.animation.rotation.set(0, 5.0);
    body.animation.rotation.set(10, 20.0);
    let bones = Arc::make_mut(&mut rig.deformers[0]);
    bones.bones[1].turns.set(0, 30.0);
    bones.bones[1].turns.set(6, 60.0);
    let root = rig.character_named("Huhu").unwrap();
    // Body shows 1 then 2; Head and Arm show one drawing each, from frame 0.
    assert_eq!(rig.character_keys(root), (4, 1));
    let background = rig.layers.iter().find(|layer| layer.name == "Background").unwrap().clone();
    project.shots[at] = Arc::new(rig);

    share(&mut project, "Huhu").unwrap();
    let mut rig = shot(&project, "Huhu Rig").clone();
    assert_eq!(rig.character_keys(root), (0, 0));
    let body = peg_named(&mut rig, "Body-P");
    assert_eq!((body.transform.rotation, body.animation.rotation.is_empty()), (5.0, true), "the pose of its first frame");
    assert_eq!(rig.deformers[0].bones[1].turn, 30.0);
    let first = layer_named(&mut rig, "Body").drawings[0].id;
    assert_eq!(rig.layers.iter().find(|layer| layer.name == "Body").unwrap().exposure.runs(), [crate::Run { start: 0, len: 8, drawing: first }]);
    assert!(Arc::ptr_eq(rig.layers.iter().find(|layer| layer.name == "Background").unwrap(), &background), "not the character's: left as it is");
}

#[test]
fn a_shot_s_role_moves_the_rig_lets_it_go_and_leaves_a_shot_out() {
    let (mut project, _) = board();
    let [rig, idle, walk] = ["Huhu Rig", "Idle", "Walk"].map(|name| shot(&project, name).id);
    // A shot with a group and a top peg is asked which.
    assert_eq!(project.set_role(rig, ShotRole::Rig, None), Err("which character of Huhu Rig: Huhu, Body-P".to_string()));
    project.set_role(rig, ShotRole::Rig, Some("Huhu")).unwrap();

    // Walk left out: not an animation, nor checked for the character.
    project.set_role(walk, ShotRole::Skip, None).unwrap();
    let character = project.characters[0].clone();
    assert_eq!((project.role_of(walk), character.links_of(walk)), (ShotRole::Skip, None));
    // And back: an animation again, linked by name.
    edit(&mut project, "Huhu Rig", |shot, _| layer_named(shot, "Head").name = "Face".into());
    assert!(!shot(&project, "Walk").layers.iter().any(|layer| layer.name == "Face"), "left out, it is not shared into");
    project.set_role(walk, ShotRole::Plain, None).unwrap();
    assert_eq!(project.role_of(walk), ShotRole::Plain);
    assert!(project.characters[0].links_of(walk).is_some());
    assert!(shot(&project, "Walk").layers.iter().any(|layer| layer.name == "Face"), "made of the rig");

    // The role moved to Idle: the character's name is kept, Huhu Rig is an animation.
    project.set_role(idle, ShotRole::Rig, None).unwrap();
    assert_eq!(project.characters.len(), 1);
    let character = project.characters[0].clone();
    assert_eq!((character.name.as_str(), character.rig), ("Huhu", idle));
    assert_eq!(character.animations.iter().map(|linked| linked.shot).collect::<Vec<_>>(), [rig, walk]);

    // The rig made plain lets the character go; each shot keeps what it has.
    project.set_role(idle, ShotRole::Plain, None).unwrap();
    assert!(project.characters.is_empty());
    assert!(shot(&project, "Walk").layers.iter().any(|layer| layer.name == "Face"));
    // A skipped rig is let go too.
    project.set_role(rig, ShotRole::Rig, Some("Huhu")).unwrap();
    project.set_role(rig, ShotRole::Skip, None).unwrap();
    assert!(project.characters.is_empty());
    assert_eq!(project.role_of(rig), ShotRole::Skip);
    // And a skipped shot can be the rig: it is not skipped then.
    project.set_role(rig, ShotRole::Rig, Some("Huhu")).unwrap();
    assert_eq!(project.role_of(rig), ShotRole::Rig);
}

#[test]
fn a_change_to_the_rig_reaches_every_animation() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    // A rename, a pivot and a drawing's pixels, in the rig.
    edit(&mut project, "Huhu Rig", |shot, _| {
        peg_named(shot, "Head-P").name = "Skull-P".into();
        peg_named(shot, "Body-P").transform.pivot = [3.0, 4.0];
        layer_named(shot, "Body").drawings[0].drawing = Arc::new(Drawing { texts: Vec::new(), ..Drawing::default() });
    });
    let rig_pixels =
        shot(&project, "Huhu Rig").layer(shot(&project, "Huhu Rig").layers.iter().find(|layer| layer.name == "Body").unwrap().id).unwrap().drawings[0]
            .drawing
            .clone();
    for name in ["Idle", "Walk"] {
        let mut animation = shot(&project, name).clone();
        assert!(animation.pegs.iter().any(|peg| peg.name == "Skull-P") && !animation.pegs.iter().any(|peg| peg.name == "Head-P"), "{name}");
        assert_eq!(peg_named(&mut animation, "Body-P").transform.pivot, [3.0, 4.0]);
        assert!(Arc::ptr_eq(&layer_named(&mut animation, "Body").drawings[0].drawing, &rig_pixels));
    }
}

#[test]
fn a_change_to_the_rig_made_in_an_animation_reaches_the_rig_and_the_others() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    edit(&mut project, "Walk", |shot, _| {
        layer_named(shot, "Head").name = "Face".into();
        Arc::make_mut(shot.deformers.iter_mut().find(|deformer| deformer.name == "Arm Bones").unwrap()).bones[1].length = 30.0;
    });
    for name in ["Huhu Rig", "Idle", "Walk"] {
        let animation = shot(&project, name);
        assert!(animation.layers.iter().any(|layer| layer.name == "Face"), "{name}: {:?}", names(animation));
        assert_eq!(animation.deformers[0].bones[1].length, 30.0, "{name}");
    }
}

#[test]
fn each_animation_keeps_its_own_keys_exposures_and_pose() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    edit(&mut project, "Walk", |shot, _| {
        let body = peg_named(shot, "Body-P");
        body.transform.position = [10.0, 0.0];
        body.animation.rotation.set(0, 5.0);
        let head = layer_named(shot, "Body");
        let second = head.drawings[1].id;
        head.exposure.set(0, 24, Some(second));
        let bones = Arc::make_mut(&mut shot.deformers[0]);
        bones.bones[1].turn = 45.0;
    });
    let (mut idle, mut walk) = (shot(&project, "Idle").clone(), shot(&project, "Walk").clone());
    assert_eq!(peg_named(&mut walk, "Body-P").transform.position, [10.0, 0.0]);
    assert_eq!(peg_named(&mut idle, "Body-P").transform.position, [0.0, 0.0], "an unkeyed pose is each animation's own");
    assert!(peg_named(&mut idle, "Body-P").animation.rotation.is_empty());
    assert_eq!((walk.deformers[0].bones[1].turn, idle.deformers[0].bones[1].turn), (45.0, 0.0));
    let body = layer_named(&mut idle, "Body");
    assert_eq!(body.exposure.at(8), None, "Idle's exposure is its own: {:?}", body.exposure);
}

#[test]
fn a_layer_added_to_the_rig_is_added_to_each_animation_and_one_taken_away_goes() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    edit(&mut project, "Huhu Rig", |shot, project| {
        let head = shot.pegs.iter().find(|peg| peg.name == "Head-P").unwrap().id;
        let hat = layer(project, "Hat", Some(head), &["1"]);
        let id = hat.id;
        shot.connect_on_top(id);
        shot.layers.insert(0, Arc::new(hat));
        Arc::make_mut(shot.groups.iter_mut().find(|group| group.name == "Huhu").unwrap()).members.insert(id.0);
    });
    for name in ["Idle", "Walk"] {
        let animation = shot(&project, name);
        let hat = animation.layers.iter().find(|layer| layer.name == "Hat").unwrap_or_else(|| panic!("{name}: {:?}", names(animation)));
        let head = animation.pegs.iter().find(|peg| peg.name == "Head-P").unwrap();
        assert_eq!(hat.parent, Some(head.id), "{name}");
        assert_eq!(hat.exposure.at(0), Some(hat.drawings[0].id), "exposed as in the rig");
        let main = animation.composite(animation.main_composite().unwrap()).unwrap();
        assert_eq!(main.inputs.first(), Some(&Source::Layer(hat.id)), "{name}: stacked on top, as in the rig");
        assert!(animation.groups[0].members.contains(&hat.id.0));
    }
    // Taken out of the rig, it goes from every animation, and off its wires.
    edit(&mut project, "Huhu Rig", |shot, _| {
        let hat = shot.layers.iter().find(|layer| layer.name == "Hat").unwrap().id;
        shot.layers.retain(|layer| layer.id != hat);
        shot.disconnect(Source::Layer(hat));
    });
    for name in ["Idle", "Walk"] {
        let animation = shot(&project, name);
        assert!(!animation.layers.iter().any(|layer| layer.name == "Hat"), "{name}");
        let main = animation.composite(animation.main_composite().unwrap()).unwrap();
        assert!(main.inputs.iter().all(|input| animation.layer(LayerId(source_node(input))).is_some()), "{name}");
    }
}

#[test]
fn what_is_not_the_character_s_is_left_as_it_is() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    edit(&mut project, "Walk", |shot, _| layer_named(shot, "Background").name = "Sky".into());
    assert!(shot(&project, "Walk").layers.iter().any(|layer| layer.name == "Sky"));
    for name in ["Huhu Rig", "Idle"] {
        assert!(shot(&project, name).layers.iter().any(|layer| layer.name == "Background"), "{name}");
    }
}

#[test]
fn making_a_character_takes_into_its_rig_what_any_shot_has_of_its_own() {
    let (mut project, _) = board();
    // Walk has a drawing more of the body, and a layer the others have not.
    let at = project.shots.iter().position(|shot| shot.name == "Walk").unwrap();
    let mut walk = (*project.shots[at]).clone();
    let id = crate::DrawingId(project.new_id());
    layer_named(&mut walk, "Body").drawings.push(PoolDrawing { id, name: "3".into(), drawing: Arc::new(Drawing::default()) });
    layer_named(&mut walk, "Body").exposure.set(8, 4, Some(id));
    let body = walk.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    let dust = layer(&mut project, "Dust", Some(body), &["1"]);
    Arc::make_mut(&mut walk.groups[0]).members.insert(dust.id.0);
    walk.connect_on_top(dust.id);
    walk.layers.push(Arc::new(dust));
    project.shots[at] = Arc::new(walk);

    let made = share(&mut project, "Huhu").unwrap();
    assert_eq!(made.added, [(project.shots[at].id, vec!["Dust".to_string()])]);
    for name in ["Huhu Rig", "Idle", "Walk"] {
        let mut animation = shot(&project, name).clone();
        assert!(animation.layers.iter().any(|layer| layer.name == "Dust"), "{name}");
        let drawings: Vec<String> = layer_named(&mut animation, "Body").drawings.iter().map(|drawing| drawing.name.clone()).collect();
        assert_eq!(drawings, ["1", "2", "3"], "{name}");
    }
    // Walk still shows its third drawing where it did.
    let mut walk = shot(&project, "Walk").clone();
    let body = layer_named(&mut walk, "Body");
    assert_eq!(body.exposure.at(8), Some(body.drawings[2].id));
}

#[test]
fn a_peg_s_character_is_shared_too() {
    let (mut project, _) = board();
    share(&mut project, "Body-P").unwrap();
    edit(&mut project, "Huhu Rig", |shot, _| layer_named(shot, "Arm").name = "Wing".into());
    for name in ["Idle", "Walk"] {
        let animation = shot(&project, name);
        assert!(animation.layers.iter().any(|layer| layer.name == "Wing"), "{name}");
        assert!(animation.layers.iter().any(|layer| layer.name == "Background"), "{name}: not under the peg, left");
    }
}

#[test]
fn an_edit_that_changes_no_rig_changes_no_other_shot() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    let idle = project.shots.iter().find(|shot| shot.name == "Idle").unwrap().clone();
    edit(&mut project, "Walk", |shot, _| peg_named(shot, "Body-P").animation.rotation.set(3, 1.0));
    assert!(Arc::ptr_eq(&idle, project.shots.iter().find(|shot| shot.name == "Idle").unwrap()));
}

#[test]
fn a_project_with_a_character_reads_back() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    let json = serde_json::to_string(&project).unwrap();
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(back.characters, project.characters);
}

#[test]
fn a_pose_control_made_in_the_rig_reaches_each_animation_which_keys_its_own_rig() {
    let (mut project, _) = board();
    share(&mut project, "Huhu").unwrap();
    edit(&mut project, "Huhu Rig", |shot, project| {
        let head = shot.pegs.iter().find(|peg| peg.name == "Head-P").unwrap().id;
        let mut control = crate::PoseControl::new(crate::PoseControlId(project.new_id()), "HEAD", crate::ControlShape::Slider { stops: 2, across: true });
        control.hold(crate::Target::Peg(head, crate::PegValue::X), crate::Setting::Number(0.0));
        control.store([0.0, 0.0], vec![crate::Setting::Number(0.0)]);
        control.store([1.0, 0.0], vec![crate::Setting::Number(30.0)]);
        control.places[0].peg = Some(head);
        shot.controls.push(Arc::new(control));
    });
    edit(&mut project, "Walk", |shot, _| {
        let control = shot.controls.iter().find(|control| control.name == "HEAD").expect("it reached Walk").id;
        shot.set_control(control, [1.0, 0.0], 0, true);
    });
    for (name, x) in [("Idle", 0.0), ("Walk", 30.0)] {
        let animation = shot(&project, name);
        let control = animation.controls.iter().find(|control| control.name == "HEAD").unwrap_or_else(|| panic!("{name} has it"));
        let head = animation.pegs.iter().find(|peg| peg.name == "Head-P").unwrap();
        assert_eq!((control.held[0].target, control.places[0].peg), (crate::Target::Peg(head.id, crate::PegValue::X), Some(head.id)), "{name}: its own head");
        assert_eq!(animation.pose(head, 0).position[0], x, "{name}: its own keys");
    }
}
