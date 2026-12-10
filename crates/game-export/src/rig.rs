//! The skeleton of a character (ISKRA-RUNTIME §3, phase 1 step b): its pegs as bones, its
//! drawing layers as slots, the pose on the rig shot's first frame as the setup, and the
//! skins its layers have variants in.

use std::collections::HashSet;

use iskra_game_format::{Bone, Inherit, Slot, Transform};
use iskra_model::{ArtLayerKind, DrawingId, GroupId, LayerId, Peg, PegId, Project, Shot};

use crate::Problem;
use crate::chain::{Parts, RigChains, chains};
use crate::cut::{Cut, cuts};

/// The name of the skin that has every drawing.
pub const DEFAULT_SKIN: &str = "default";

/// A character's skeleton, with what each part came from, for the steps after it: the
/// animations find their bones and slots by it, and the atlas the drawings.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    /// Parents before children. A group's character has a bone of its own first, the root,
    /// named as the group is, standing still; a peg's has the peg as its root.
    pub bones: Vec<Bone>,
    /// The peg of each bone; `None` for a group's root.
    pub pegs: Vec<Option<PegId>>,
    /// In the order the rig shot draws them on its first frame, first drawn first.
    pub slots: Vec<Slot>,
    /// The layer of each slot.
    pub layers: Vec<LayerId>,
    /// Of each slot, the art layers of its drawings the atlas leaves out: those its layer has
    /// switched off, and those the rig shot does not draw, as where only some of its art
    /// layers' ports are wired ([`art_off`]).
    pub art_off: Vec<Vec<ArtLayerKind>>,
    /// The default skin first, with every drawing of every slot under its own name; then each
    /// skin of the project the character's layers have variants in, with those.
    pub skins: Vec<RigSkin>,
    /// What was found and is exported all the same.
    pub warnings: Vec<Problem>,
    /// The names of the character's layers that are not slots: another shot's of those names
    /// are left out too.
    pub omitted: Vec<String>,
    /// The chains of bones that bend its slots or carry its bones, and their IKs.
    pub chains: RigChains,
    /// Its Event nodes, with their defaults (ISKRA-RUNTIME §3.2): another shot's are matched
    /// to these by name.
    pub events: Vec<iskra_game_format::Event>,
    /// Its cutters that the atlas bakes into the drawings they cut (ISKRA-RUNTIME §3.4 a).
    pub cuts: Vec<Cut>,
    /// Its cutters as the runtime makes them (§3.4 b), where the export is asked for them in
    /// place of the bake: filled by the export, which then bakes nothing.
    pub clips: Vec<iskra_game_format::Clip>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RigSkin {
    pub name: String,
    pub drawings: Vec<RigDrawing>,
}

/// A drawing of a slot in a skin: the attachment `name`, the day drawing's, is `drawing`.
#[derive(Clone, Debug, PartialEq)]
pub struct RigDrawing {
    pub slot: u32,
    pub name: String,
    pub drawing: DrawingId,
}

/// What a character is in a shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Group(GroupId),
    Peg(PegId),
}

/// The character called `name` in `shot`: a group, or a peg with no parent.
pub fn find_character(shot: &Shot, name: &str) -> Result<Character, Problem> {
    if let Some(group) = shot.groups.iter().find(|group| group.name == name) {
        return Ok(Character::Group(group.id));
    }
    if let Some(peg) = shot.pegs.iter().find(|peg| peg.name == name) {
        if let Some(above) = shot.peg_above(peg.parent) {
            let message = format!("{name} is under the peg {}: the character is a group, or a peg with nothing above it", above.name);
            return Err(Problem::error(shot.id, Some(peg.id.0), message));
        }
        return Ok(Character::Peg(peg.id));
    }
    Err(Problem::error(shot.id, None, format!("no group or peg called {name}")))
}

/// The skeleton of the character called `name` in `shot`, the rig shot of a board.
pub fn rig(project: &Project, shot: &Shot, name: &str) -> Result<Rig, Vec<Problem>> {
    let character = find_character(shot, name).map_err(|problem| vec![problem])?;
    let (pegs, layers) = members(shot, character);
    let in_pegs: HashSet<PegId> = pegs.iter().map(|peg| peg.id).collect();
    let group_root = matches!(character, Character::Group(_));
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    for peg in &pegs {
        warnings.extend(outside(shot, &in_pegs, name, peg.id.0, &peg.name, peg.parent));
    }

    // The bones, parents first: down from the root, each peg's children in the shot's order.
    let mut bones = Vec::new();
    let mut bone_pegs = Vec::new();
    if let Character::Group(id) = character {
        let group = shot.group(id).expect("found above");
        bones.push(Bone { name: group.name.clone(), parent: None, inherit: Inherit::default(), setup: Transform::default() });
        bone_pegs.push(None);
    }
    // The nearest peg above, of the character's own.
    let carrier = |parent: Option<PegId>| shot.ancestors(parent).find(|above| in_pegs.contains(&above.id)).map(|above| above.id);
    let mut open: Vec<(Option<PegId>, Option<u32>)> = vec![(None, group_root.then_some(0))];
    while let Some((above, parent_bone)) = open.pop() {
        let children: Vec<&&Peg> = pegs.iter().filter(|peg| carrier(peg.parent) == above).collect();
        // Popped last first: pushed in reverse, they come off in the shot's order.
        let mut next = Vec::new();
        for peg in children {
            let index = bones.len() as u32;
            bones.push(bone(peg, parent_bone));
            bone_pegs.push(Some(peg.id));
            next.push((Some(peg.id), Some(index)));
            check_peg(shot, peg, &mut warnings);
        }
        open.extend(next.into_iter().rev());
    }
    let bone_of = |peg: Option<PegId>| match peg {
        Some(peg) => bone_pegs.iter().position(|bone| *bone == Some(peg)).map(|at| at as u32),
        None => group_root.then_some(0),
    };

    // The slots, as the rig shot draws them on its first frame.
    let frame = iskra_eval::evaluate(shot, 0);
    let drawn: Vec<LayerId> = frame.layers.iter().map(|placed| placed.layer).collect();
    let mut slots = Vec::new();
    let mut slot_layers = Vec::new();
    let mut split = Vec::new();
    for id in drawn.iter().filter(|id| layers.iter().any(|layer| layer.id == **id)) {
        if slot_layers.contains(id) {
            if !split.contains(id) {
                split.push(*id);
                let layer = shot.layer(*id).expect("evaluated");
                let message = format!("{}'s art is drawn in two places in {}: the game draws it whole, in the lower", layer.name, shot.name);
                warnings.push(Problem::warning(shot.id, Some(layer.id.0), message));
            }
            continue;
        }
        let layer = shot.layer(*id).expect("evaluated");
        warnings.extend(outside(shot, &in_pegs, name, layer.id.0, &layer.name, layer.parent));
        warnings.extend(stacked(shot, layer));
        let Some(bone) = bone_of(carrier(layer.parent)) else {
            errors.push(Problem::error(shot.id, Some(layer.id.0), format!("{} is in {name} but under none of its pegs", layer.name)));
            continue;
        };
        let attachment = layer.exposure.at(0).and_then(|day| layer.drawing(day)).map(|drawing| drawing.name.clone());
        slots.push(Slot { name: layer.name.clone(), bone, attachment, colour: [1.0; 4] });
        slot_layers.push(*id);
    }
    let art_off: Vec<Vec<ArtLayerKind>> = slot_layers.iter().map(|id| art_off(&frame, shot.layer(*id).expect("evaluated"))).collect();
    let mut omitted = Vec::new();
    for layer in layers.iter().filter(|layer| !slot_layers.contains(&layer.id)) {
        omitted.push(layer.name.clone());
        let message = format!("{} is not drawn on the first frame of {}: left out", layer.name, shot.name);
        warnings.push(Problem::warning(shot.id, Some(layer.id.0), message));
    }

    // The skins: the day drawings, then each skin's variants of them.
    let mut skins = vec![RigSkin {
        name: DEFAULT_SKIN.into(),
        drawings: slot_layers
            .iter()
            .enumerate()
            .flat_map(|(slot, id)| {
                let layer = shot.layer(*id).expect("evaluated");
                layer.drawings.iter().map(move |drawing| RigDrawing { slot: slot as u32, name: drawing.name.clone(), drawing: drawing.id })
            })
            .collect(),
    }];
    for skin in project.skins() {
        let mut drawings = Vec::new();
        for (slot, id) in slot_layers.iter().enumerate() {
            let layer = shot.layer(*id).expect("evaluated");
            for drawing in &layer.drawings {
                if let Some(variant) = layer.variant(skin.id, drawing.id) {
                    drawings.push(RigDrawing { slot: slot as u32, name: drawing.name.clone(), drawing: variant.drawing.id });
                }
            }
        }
        if drawings.is_empty() {
            continue;
        }
        if skin.name == DEFAULT_SKIN {
            errors.push(Problem::error(shot.id, None, format!("a skin is called {DEFAULT_SKIN}, as the skin of the day drawings is: rename it")));
            continue;
        }
        skins.push(RigSkin { name: skin.name.clone(), drawings });
    }

    let slot_of: Vec<&iskra_model::Layer> = slot_layers.iter().map(|id| shot.layer(*id).expect("evaluated")).collect();
    let group = match character {
        Character::Group(id) => Some(id),
        Character::Peg(_) => None,
    };
    let parts = Parts { shot, pegs: &bone_pegs, layers: &slot_of, members: &pegs, group };
    let chains = chains(&parts, &mut warnings);
    let events = events_of(shot, character, &pegs)
        .into_iter()
        .map(|event| iskra_game_format::Event { name: event.name.clone(), int: event.int, float: event.float as f32, string: event.string.clone() })
        .collect();

    // What is said of them is said shot by shot, with the other shots' (`shot_warnings`).
    let (cuts, _) = cuts(shot, &layers, name);

    if !errors.is_empty() {
        errors.extend(warnings);
        return Err(errors);
    }
    Ok(Rig { bones, pegs: bone_pegs, slots, layers: slot_layers, art_off, skins, warnings, omitted, chains, events, cuts, clips: Vec::new() })
}

/// The art layers of `layer`'s drawings that `frame` does not draw, in their order: those the
/// layer has switched off, and, where its art layers have ports of their own, those whose
/// ports are wired to nothing that is drawn. None where the layer's whole picture is drawn.
pub(crate) fn art_off(frame: &iskra_eval::Frame, layer: &iskra_model::Layer) -> Vec<ArtLayerKind> {
    let placed: Vec<Option<ArtLayerKind>> = frame.layers.iter().filter(|placed| placed.layer == layer.id).map(|placed| placed.art).collect();
    let whole = placed.is_empty() || placed.contains(&None);
    ArtLayerKind::ALL.into_iter().filter(|kind| layer.art_off.contains(kind) || (!whole && !placed.contains(&Some(*kind)))).collect()
}

/// Of a node of the character under a peg that is not: that peg's moves, and those above it,
/// are left out.
fn outside(shot: &Shot, in_pegs: &HashSet<PegId>, character: &str, node: u64, node_name: &str, parent: Option<PegId>) -> Option<Problem> {
    let above = shot.peg_above(parent).filter(|above| !in_pegs.contains(&above.id))?;
    let message = format!("{node_name} is under {}, which is not in {character}: its moves are left out", above.name);
    Some(Problem::warning(shot.id, Some(node), message))
}

/// The character's pegs and drawing layers, in the shot's order; not its boards.
pub(crate) fn members(shot: &Shot, character: Character) -> (Vec<&Peg>, Vec<&iskra_model::Layer>) {
    let pegs = shot.pegs.iter().map(|peg| &**peg);
    let layers = shot.layers.iter().map(|layer| &**layer).filter(|layer| !shot.is_board(layer.id));
    match character {
        Character::Group(id) => {
            let nodes = shot.group_nodes(id);
            (pegs.filter(|peg| nodes.contains(&peg.id.0)).collect(), layers.filter(|layer| nodes.contains(&layer.id.0)).collect())
        }
        Character::Peg(top) => {
            let under = |parent: Option<PegId>| shot.ancestors(parent).any(|above| above.id == top);
            (pegs.filter(|peg| peg.id == top || under(peg.parent)).collect(), layers.filter(|layer| under(layer.parent)).collect())
        }
    }
}

/// The Event nodes of the character, in the shot's order: those on its pegs, and in a group's
/// those of the group.
pub(crate) fn events_of<'a>(shot: &'a Shot, character: Character, pegs: &[&Peg]) -> Vec<&'a iskra_model::Event> {
    let nodes = match character {
        Character::Group(id) => shot.group_nodes(id),
        Character::Peg(_) => Default::default(),
    };
    let on_ours = |peg: Option<PegId>| peg.is_some_and(|peg| pegs.iter().any(|ours| ours.id == peg));
    shot.events.iter().map(|event| &**event).filter(|event| nodes.contains(&event.id.0) || on_ours(event.peg)).collect()
}

/// A peg as a bone: its pose on the first frame.
fn bone(peg: &Peg, parent: Option<u32>) -> Bone {
    let pose = peg.transform_at(0);
    let pair = |[x, y]: [f64; 2]| [x as f32, y as f32];
    let inherit = Inherit { position: peg.inherit.position, rotation: peg.inherit.rotation, scale: peg.inherit.scale };
    let setup =
        Transform { position: pair(pose.position), rotation: pose.rotation as f32, scale: pair(pose.scale), skew: pose.skew as f32, pivot: pair(pose.pivot) };
    Bone { name: peg.name.clone(), parent, inherit, setup }
}

/// What a peg has that a bone does not, left out (ISKRA-RUNTIME §1).
fn check_peg(shot: &Shot, peg: &Peg, warnings: &mut Vec<Problem>) {
    if peg.transform_at(0).tilt != [0.0, 0.0] {
        warnings.push(Problem::warning(shot.id, Some(peg.id.0), format!("{} is tilted: a game is flat, the tilt is left out", peg.name)).on(0));
    }
}

/// A layer bent by several deformers on its wire (a curve over an envelope): the runtime bends
/// a slot by one, the nearest the layer, and leaves the others out (ISKRA-RUNTIME §3.3, §3.5;
/// the user's, 2026-12-08).
fn stacked(shot: &Shot, layer: &iskra_model::Layer) -> Option<Problem> {
    let stack = shot.deformer_stack(layer.deformer);
    let [nearest, rest @ ..] = &stack[..] else { return None };
    if rest.is_empty() {
        return None;
    }
    let name = |id: &iskra_model::DeformerId| shot.deformer(*id).map_or_else(|| "?".to_string(), |deformer| deformer.name.clone());
    let others: Vec<String> = rest.iter().map(name).collect();
    let message = format!(
        "{} is bent by {} deformers on its wire: a game bends it by {}, the nearest, alone; {} left out",
        layer.name,
        stack.len(),
        name(nearest),
        others.join(", ") + if others.len() == 1 { " is" } else { " are" }
    );
    Some(Problem::warning(shot.id, Some(layer.id.0), message))
}

#[cfg(test)]
pub(crate) mod tests;
