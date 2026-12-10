use std::sync::Arc;

use iskra_model::{Group, GroupId, Layer, PoolDrawing, Role, Skin, SkinId, Variant};

use super::*;
use crate::Severity;

pub(crate) fn peg(project: &mut Project, name: &str, parent: Option<PegId>) -> Peg {
    Peg {
        id: PegId(project.new_id()),
        name: name.into(),
        parent,
        transform: iskra_model::Transform::default(),
        animation: Default::default(),
        template: None,
        follows: None,
        inherit: Default::default(),
        matches: Default::default(),
    }
}

pub(crate) fn layer(project: &mut Project, name: &str, parent: Option<PegId>, drawings: &[&str]) -> Layer {
    let mut layer = project.new_layer(name, Role::Animation);
    layer.parent = parent;
    for (at, name) in drawings.iter().enumerate() {
        let id = DrawingId(project.new_id());
        layer.drawings.push(PoolDrawing { id, name: (*name).into(), drawing: Arc::default() });
        layer.exposure.set(at as u32 * 4, 4, Some(id));
    }
    layer
}

/// A shot with a background and Huhu: a group of a body peg carrying the body and a head
/// peg, which carries the head, two drawings of it, the first of which has a night variant.
pub(crate) fn huhu() -> (Project, Shot) {
    let mut project = Project::default();
    let body_peg = peg(&mut project, "Body-P", None);
    let mut head_peg = peg(&mut project, "Head-P", Some(body_peg.id));
    head_peg.transform.pivot = [0.0, -40.0];
    head_peg.animation.rotation.set(0, 15.0);
    head_peg.animation.rotation.set(8, -15.0);
    head_peg.inherit.scale = false;
    let body = layer(&mut project, "Body", Some(body_peg.id), &["1"]);
    let mut head = layer(&mut project, "Head", Some(head_peg.id), &["1", "2"]);
    let night = SkinId(project.new_id());
    Arc::make_mut(&mut project.palette).skins.push(Skin { id: night, name: "Night".into() });
    let unused = SkinId(project.new_id());
    Arc::make_mut(&mut project.palette).skins.push(Skin { id: unused, name: "Unused".into() });
    let of = head.drawings[0].id;
    let variant = PoolDrawing { id: DrawingId(project.new_id()), name: "1".into(), drawing: Arc::default() };
    head.variants.push(Variant { skin: night, of, drawing: variant });
    let group = Group {
        id: GroupId(project.new_id()),
        name: "Huhu".into(),
        members: [body_peg.id.0, head_peg.id.0, body.id.0, head.id.0].into(),
        folded: false,
        rows_folded: false,
        board: false,
        template: None,
    };
    let mut shot = Shot::clone(&project.shots[0]);
    shot.layers[0] = Arc::new(Layer { name: "Background".into(), ..Layer::clone(&shot.layers[0]) });
    for layer in [body, head] {
        shot.connect_on_top(layer.id);
        shot.layers.push(Arc::new(layer));
    }
    shot.pegs.extend([body_peg, head_peg].map(Arc::new));
    shot.groups.push(Arc::new(group));
    (project, shot)
}

fn names<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<&str> {
    items.iter().map(name).collect()
}

#[test]
fn a_group_is_a_root_bone_over_its_pegs_and_its_layers_are_slots_in_draw_order() {
    let (project, shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(names(&rig.bones, |bone| &bone.name), ["Huhu", "Body-P", "Head-P"]);
    assert_eq!(rig.bones.iter().map(|bone| bone.parent).collect::<Vec<_>>(), [None, Some(0), Some(1)]);
    assert_eq!(rig.pegs[0], None, "the root is the group's own");

    // The head peg's pose on the first frame, and what it takes from its parent.
    let head = &rig.bones[2];
    assert_eq!((head.setup.rotation, head.setup.pivot), (15.0, [0.0, -40.0]));
    assert_eq!(head.inherit, Inherit { position: true, rotation: true, scale: false });

    // The background is not Huhu's; the head was put on top, so it is drawn last.
    assert_eq!(names(&rig.slots, |slot| &slot.name), ["Body", "Head"]);
    assert_eq!(rig.slots.iter().map(|slot| slot.bone).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(rig.slots[1].attachment.as_deref(), Some("1"), "exposed on frame 0");
    assert!(rig.warnings.is_empty(), "{:?}", rig.warnings);
}

#[test]
fn the_default_skin_has_every_drawing_and_a_skin_its_variants() {
    let (project, shot) = huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(names(&rig.skins, |skin| &skin.name), ["default", "Night"], "no skin with nothing of Huhu's");
    let entries = |skin: &RigSkin| skin.drawings.iter().map(|drawing| (drawing.slot, drawing.name.clone())).collect::<Vec<_>>();
    assert_eq!(entries(&rig.skins[0]), [(0, "1".into()), (1, "1".into()), (1, "2".into())]);
    assert_eq!(entries(&rig.skins[1]), [(1, "1".into())]);
    let head = shot.layer(rig.layers[1]).unwrap();
    assert_eq!(rig.skins[1].drawings[0].drawing, head.variants[0].drawing.id, "the variant's drawing, under the day drawing's name");
}

#[test]
fn a_top_peg_is_the_root_bone() {
    let (project, shot) = huhu();
    let rig = rig(&project, &shot, "Body-P").unwrap();
    assert_eq!(names(&rig.bones, |bone| &bone.name), ["Body-P", "Head-P"]);
    assert_eq!(rig.bones.iter().map(|bone| bone.parent).collect::<Vec<_>>(), [None, Some(0)]);
    assert_eq!(rig.slots.iter().map(|slot| slot.bone).collect::<Vec<_>>(), [0, 1]);

    // A peg under another is not a character.
    let problems = super::rig(&project, &shot, "Head-P").unwrap_err();
    assert!(problems[0].is_error() && problems[0].message.contains("under the peg Body-P"), "{problems:?}");
    let problems = super::rig(&project, &shot, "Nobody").unwrap_err();
    assert_eq!(problems[0].message, "no group or peg called Nobody");
}

#[test]
fn what_is_not_drawn_or_is_under_a_peg_outside_is_said() {
    let (mut project, mut shot) = huhu();
    // The head hidden; the group put under a peg that walks it, which is not Huhu's.
    let head = shot.layers.iter().find(|layer| layer.name == "Head").unwrap().id;
    shot.hidden.insert(head.0);
    let walk = peg(&mut project, "Walk-P", None);
    Arc::make_mut(shot.pegs.iter_mut().find(|peg| peg.name == "Body-P").unwrap()).parent = Some(walk.id);
    shot.pegs.push(Arc::new(walk));

    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(names(&rig.slots, |slot| &slot.name), ["Body"]);
    assert_eq!(rig.bones[1].parent, Some(0), "the body peg goes under the root");
    let said: Vec<&str> = rig.warnings.iter().map(|problem| problem.message.as_str()).collect();
    assert_eq!(said, ["Body-P is under Walk-P, which is not in Huhu: its moves are left out", "Head is not drawn on the first frame of Shot_01: left out"]);
    assert!(rig.warnings.iter().all(|problem| problem.severity == Severity::Warning));
}

#[test]
fn bones_come_after_their_parents_whatever_order_the_pegs_were_made_in() {
    let (mut project, mut shot) = huhu();
    // A hand made before the arm that carries it.
    let arm_id = PegId(project.new_id() + 100);
    let hand = peg(&mut project, "Hand-P", Some(arm_id));
    let arm = Peg { id: arm_id, ..peg(&mut project, "Arm-P", shot.pegs.iter().find(|peg| peg.name == "Body-P").map(|peg| peg.id)) };
    let group = Arc::make_mut(&mut shot.groups[0]);
    group.members.extend([hand.id.0, arm.id.0]);
    shot.pegs.extend([hand, arm].map(Arc::new));

    let rig = rig(&project, &shot, "Huhu").unwrap();
    assert_eq!(names(&rig.bones, |bone| &bone.name), ["Huhu", "Body-P", "Head-P", "Arm-P", "Hand-P"]);
    for (index, bone) in rig.bones.iter().enumerate() {
        assert!(bone.parent.is_none_or(|parent| (parent as usize) < index), "{} before its parent", bone.name);
    }
}

/// The user's, 2026-12-08: the runtime bends a slot by one deformer, so a layer bent by several
/// on its wire is said, naming the one it is bent by and those left out.
#[test]
fn a_layer_bent_by_stacked_deformers_is_said() {
    use iskra_model::{Deformer, DeformerId};
    let (mut project, mut shot) = huhu();
    let mut envelope = Deformer::curve(DeformerId(project.new_id()), "Head-Envelope", &[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]]);
    let arm = Deformer::curve(DeformerId(project.new_id()), "Head-Curve", &[[0.0, 0.0], [100.0, 0.0]]);
    envelope.above = Some(arm.id);
    let head = shot.layers.iter_mut().find(|layer| layer.name == "Head").unwrap();
    Arc::make_mut(head).deformer = Some(envelope.id);
    shot.deformers.extend([envelope, arm].map(Arc::new));

    let rig = rig(&project, &shot, "Huhu").unwrap();
    let said: Vec<&str> = rig.warnings.iter().map(|problem| problem.message.as_str()).collect();
    assert!(
        said.contains(&"Head is bent by 2 deformers on its wire: a game bends it by Head-Envelope, the nearest, alone; Head-Curve is left out"),
        "{said:?}"
    );
}
