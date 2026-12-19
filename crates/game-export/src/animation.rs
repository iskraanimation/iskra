//! The animations of a character (ISKRA-RUNTIME §3.1, phase 1 step c): each shot of the board
//! is one, its character matched to the rig by name. A peg's keys become curves, its
//! exposures show timelines, and the depths a draw order.
//!
//! A way between two keys is the curve Iskra's own interpolation is, a Bézier of the value
//! over time with the same handles. Where that curve does not give the value Iskra has on
//! every frame of the way, as for a motion path that bends, a timing chart or a cycle, the way
//! is sampled instead: a key on every frame, straight between. That is exact on the frames
//! and near between them, where a game may sample.

use std::collections::{HashMap, HashSet};

use iskra_game_format::{Animation, ChainProperty, Curve, CurveProperty, EventKey, IkProperty, Key, OrderKey, Property, ShowKey, Timeline, value_at};
use iskra_model::{Animatable, Deformer, DeformerId, Interp, LayerId, Peg, PegId, Project, Shot, ShotId, Slope, StoryboardId, Track};

use crate::chain::Parts;
use crate::rig::{Character, events_of, find_character, members};
use crate::{Problem, Rig};

/// The shots of a board, in the order they come on it, each once: its animations, the first
/// the rig.
pub fn board_shots(project: &Project, board: StoryboardId) -> Vec<ShotId> {
    let Some(board) = project.storyboard(board) else { return Vec::new() };
    let mut clips = board.clips().to_vec();
    clips.sort_by_key(|clip| clip.start);
    let mut seen = HashSet::new();
    clips.into_iter().map(|clip| clip.shot).filter(|shot| seen.insert(*shot)).collect()
}

/// The animation `shot` makes of the character called `name`, whose skeleton is `rig`: named
/// as the shot, as long as it is.
pub fn animation(project: &Project, shot: &Shot, rig: &Rig, name: &str) -> Result<(Animation, Vec<Problem>), Vec<Problem>> {
    let rate = project.settings.frame_rate;
    let fps = rate.num as f64 / rate.den as f64;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let character = find_character(shot, name).map_err(|problem| vec![problem])?;
    let group_rig = rig.pegs.first().is_some_and(Option::is_none);
    if group_rig != matches!(character, Character::Group(_)) {
        let (here, there) = if group_rig { ("a peg", "a group") } else { ("a group", "a peg") };
        return Err(vec![Problem::error(shot.id, None, format!("{name} is {here} here and {there} in the rig"))]);
    }
    let (pegs, layers) = members(shot, character);
    let in_pegs: HashSet<PegId> = pegs.iter().map(|peg| peg.id).collect();
    let peg_named: HashMap<&str, &Peg> = pegs.iter().map(|peg| (peg.name.as_str(), *peg)).collect();
    let layer_named: HashMap<&str, &iskra_model::Layer> = layers.iter().map(|layer| (layer.name.as_str(), *layer)).collect();
    let carrier = |parent: Option<PegId>| shot.ancestors(parent).find(|above| in_pegs.contains(&above.id)).map(|above| above.name.as_str());
    let bone_peg_name = |bone: u32| rig.pegs[bone as usize].map(|_| rig.bones[bone as usize].name.as_str());

    // Every node of the rig here, of the same kind and under the same peg, and nothing more.
    let mut bone_pegs: Vec<Option<&Peg>> = Vec::new();
    for (bone, peg) in rig.bones.iter().zip(&rig.pegs) {
        if peg.is_none() {
            bone_pegs.push(None);
            continue;
        }
        let found = peg_named.get(bone.name.as_str()).copied();
        match found {
            None if layer_named.contains_key(bone.name.as_str()) => {
                errors.push(Problem::error(shot.id, None, format!("{} is a drawing layer here and a peg in the rig", bone.name)))
            }
            None => errors.push(Problem::error(shot.id, None, format!("the rig's peg {} is not in {name} here", bone.name))),
            Some(here) if carrier(here.parent) != bone.parent.and_then(bone_peg_name) => {
                let message = format!(
                    "{} is under {} here and under {} in the rig",
                    bone.name,
                    or_top(carrier(here.parent)),
                    or_top(bone.parent.and_then(bone_peg_name))
                );
                errors.push(Problem::error(shot.id, Some(here.id.0), message));
            }
            Some(_) => {}
        }
        bone_pegs.push(found);
    }
    let mut slot_layers: Vec<Option<&iskra_model::Layer>> = Vec::new();
    for slot in &rig.slots {
        let found = layer_named.get(slot.name.as_str()).copied();
        match found {
            None if peg_named.contains_key(slot.name.as_str()) => {
                errors.push(Problem::error(shot.id, None, format!("{} is a peg here and a drawing layer in the rig", slot.name)))
            }
            None => errors.push(Problem::error(shot.id, None, format!("the rig's layer {} is not in {name} here", slot.name))),
            Some(here) if carrier(here.parent) != bone_peg_name(slot.bone) => {
                let message = format!("{} is under {} here and under {} in the rig", slot.name, or_top(carrier(here.parent)), or_top(bone_peg_name(slot.bone)));
                errors.push(Problem::error(shot.id, Some(here.id.0), message));
            }
            Some(_) => {}
        }
        slot_layers.push(found);
    }
    let known: HashSet<&str> = rig.bones.iter().map(|bone| bone.name.as_str()).chain(rig.slots.iter().map(|slot| slot.name.as_str())).collect();
    for peg in pegs.iter().filter(|peg| !known.contains(peg.name.as_str())) {
        errors.push(Problem::error(shot.id, Some(peg.id.0), format!("{} is in {name} here and not in the rig", peg.name)));
    }
    let omitted: HashSet<&str> = rig.omitted.iter().map(String::as_str).collect();
    for layer in layers.iter().filter(|layer| !known.contains(layer.name.as_str()) && !omitted.contains(layer.name.as_str())) {
        errors.push(Problem::error(shot.id, Some(layer.id.0), format!("{} is in {name} here and not in the rig", layer.name)));
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let end = shot.duration.saturating_sub(1);
    let mut timelines = Vec::new();

    // The bones.
    for (index, (bone, peg)) in rig.bones.iter().zip(&bone_pegs).enumerate() {
        let Some(peg) = peg else { continue };
        let (still, animation) = (&peg.transform, &peg.animation);
        // As near as an f32 keeps it: the rig's is the pivot as the package holds it.
        let [x, y] = peg_setup_pivot(bone);
        if !(near(still.pivot[0], x) && near(still.pivot[1], y)) {
            warnings.push(Problem::warning(shot.id, Some(peg.id.0), format!("{}'s pivot is not the rig's: the rig's is used", peg.name)));
        }
        let inherit = &peg.inherit;
        if (inherit.position, inherit.rotation, inherit.scale) != (bone.inherit.position, bone.inherit.rotation, bone.inherit.scale) {
            warnings.push(Problem::warning(
                shot.id,
                Some(peg.id.0),
                format!("{} takes other things from its parent than in the rig: the rig's are used", peg.name),
            ));
        }
        if !animation.tilt.is_empty() || still.tilt != [0.0, 0.0] {
            warnings.push(Problem::warning(shot.id, Some(peg.id.0), format!("{} is tilted: a game is flat, the tilt is left out", peg.name)));
        }
        if shot.drivers.iter().any(|driver| driver.drives == peg.id && !driver.off) {
            warnings.push(Problem::warning(shot.id, Some(peg.id.0), format!("a driver moves {}: what it adds is left out", peg.name)));
        }

        let setup = &bone.setup;
        let channels: [(Property, Vec<Side>, f64, f32); 6] = [
            (Property::X, sides(&animation.position), still.position[0], setup.position[0]),
            (Property::Y, sides(&animation.position), still.position[1], setup.position[1]),
            (Property::Rotation, sides(&animation.rotation), still.rotation, setup.rotation),
            (Property::ScaleX, sides(&animation.scale), still.scale[0], setup.scale[0]),
            (Property::ScaleY, sides(&animation.scale), still.scale[1], setup.scale[1]),
            (Property::Skew, sides(&animation.skew), still.skew, setup.skew),
        ];
        for (property, sides, still, setup) in channels {
            let at = |frame: u32| {
                let pose = peg.transform_at(frame);
                match property {
                    Property::X => pose.position[0],
                    Property::Y => pose.position[1],
                    Property::Rotation => pose.rotation,
                    Property::ScaleX => pose.scale[0],
                    Property::ScaleY => pose.scale[1],
                    Property::Skew => pose.skew,
                }
            };
            let path = if matches!(property, Property::X | Property::Y) { BENDS } else { "in a way no curve is" };
            let value = Value { sides: &sides, at: &at, still, setup, cycled: &|frame| cycled(animation, property, frame), unsampled: path };
            let what = format!("{}'s {}", peg.name, property_name(property));
            if let Some(keys) = value.keys(end, fps, shot.id, peg.id.0, &what, &mut warnings) {
                timelines.push(Timeline::Bone { bone: index as u32, property, keys });
            }
        }
    }

    // The chains of bones and their IKs.
    let chains = chain_timelines(shot, rig, character, &pegs, &bone_pegs, &slot_layers, end, fps, &mut warnings)?;
    timelines.extend(chains);

    // The events fired, matched to the rig's by name. A key carries what it fires the event
    // with that is not the rig's defaults, so that it fires what it does here.
    let mut fired = Vec::new();
    for event in events_of(shot, character, &pegs) {
        let Some(index) = rig.events.iter().position(|known| known.name == event.name) else {
            return Err(vec![Problem::error(shot.id, Some(event.id.0), format!("{} is an event here and not in the rig", event.name))]);
        };
        let known = &rig.events[index];
        for key in &event.keys {
            if key.frame >= shot.duration {
                let message = format!("{} fires on frame {}, past the end of {}: left out", event.name, key.frame, shot.name);
                warnings.push(Problem::warning(shot.id, Some(event.id.0), message).on(shot.duration.saturating_sub(1)));
                continue;
            }
            let (int, float, string) = event.values(key);
            let float = float as f32;
            fired.push(EventKey {
                time: (f64::from(key.frame) / fps) as f32,
                event: index as u32,
                int: (int != known.int).then_some(int),
                float: (float != known.float).then_some(float),
                string: (string != known.string).then(|| string.to_string()),
            });
        }
    }
    if !fired.is_empty() {
        fired.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.event.cmp(&b.event)));
        timelines.push(Timeline::Event { keys: fired });
    }

    // What each slot shows, and the draw order, frame by frame.
    let slot_of: HashMap<LayerId, u32> = slot_layers.iter().enumerate().filter_map(|(slot, layer)| Some(((*layer)?.id, slot as u32))).collect();
    let default: HashSet<(u32, &str)> = rig.skins[0].drawings.iter().map(|drawing| (drawing.slot, drawing.name.as_str())).collect();
    let mut shows: Vec<Vec<Option<String>>> = vec![Vec::new(); rig.slots.len()];
    let mut orders: Vec<Vec<u32>> = Vec::new();
    let mut unknown = HashSet::new();
    for frame in 0..shot.duration {
        let evaluated = iskra_eval::evaluate(shot, frame);
        // The atlas has a drawing's art layers as the rig shot draws them, once for all.
        if frame == 0 {
            for (slot, layer) in slot_layers.iter().enumerate() {
                let layer = layer.expect("matched above");
                let here = crate::rig::art_off(&evaluated, layer);
                // Only an art layer that is painted somewhere makes a difference.
                let differs = |kind: &iskra_model::ArtLayerKind| here.contains(kind) != rig.art_off[slot].contains(kind);
                let painted = |kind: &iskra_model::ArtLayerKind| {
                    let drawings = layer.drawings.iter().map(|pool| &pool.drawing);
                    drawings.flat_map(|drawing| &drawing.art_layers).any(|art| art.kind == *kind && !art.content.bounds().is_empty())
                };
                if iskra_model::ArtLayerKind::ALL.iter().any(|kind| differs(kind) && painted(kind)) {
                    let said = |off: &[iskra_model::ArtLayerKind]| {
                        let drawn: Vec<&str> = iskra_model::ArtLayerKind::ALL.iter().filter(|kind| !off.contains(kind)).map(|kind| art_name(*kind)).collect();
                        match drawn.split_last() {
                            None => "none of its art".to_string(),
                            Some((last, [])) => format!("its {last}"),
                            Some((last, rest)) => format!("its {} and {last}", rest.join(", ")),
                        }
                    };
                    let message = format!(
                        "{} draws {} here and {} in the rig shot: the game draws its drawings as the rig shot does",
                        layer.name,
                        said(&here),
                        said(&rig.art_off[slot])
                    );
                    warnings.push(Problem::warning(shot.id, Some(layer.id.0), message));
                }
            }
        }
        // A layer whose art the shot draws in two places (its line art over a part, its colour
        // art under it) is one slot, drawn where it comes first, as the rig has it.
        let mut drawn: Vec<u32> = Vec::new();
        for slot in evaluated.layers.iter().filter_map(|placed| slot_of.get(&placed.layer).copied()) {
            if !drawn.contains(&slot) {
                drawn.push(slot);
            }
        }
        let mut order: Vec<u32> = (0..rig.slots.len() as u32).filter(|slot| !drawn.contains(slot)).collect();
        order.extend(drawn.iter().copied());
        orders.push(order);
        for (slot, layer) in slot_layers.iter().enumerate() {
            let layer = layer.expect("matched above");
            let shown = drawn.contains(&(slot as u32)).then(|| shot.exposed(layer, frame).and_then(|day| layer.drawing(day))).flatten();
            let shown = shown.map(|drawing| drawing.name.clone());
            if let Some(drawing) = &shown
                && !default.contains(&(slot as u32, drawing.as_str()))
                && unknown.insert((slot, drawing.clone()))
            {
                let message = format!("{} shows {drawing}, which the rig's {} has not", layer.name, layer.name);
                errors.push(Problem::error(shot.id, Some(layer.id.0), message).on(frame));
            }
            shows[slot].push(shown);
        }
    }
    if !errors.is_empty() {
        errors.extend(warnings);
        return Err(errors);
    }
    let time = |frame: usize| (frame as f64 / fps) as f32;
    for (slot, shown) in shows.into_iter().enumerate() {
        if shown.iter().all(|name| *name == rig.slots[slot].attachment) {
            continue;
        }
        let keys = changes(&shown).map(|frame| ShowKey { time: time(frame), attachment: shown[frame].clone() }).collect();
        timelines.push(Timeline::Show { slot: slot as u32, keys });
    }
    let setup: Vec<u32> = (0..rig.slots.len() as u32).collect();
    if orders.iter().any(|order| *order != setup) {
        let keys = changes(&orders).map(|frame| OrderKey { time: time(frame), order: (orders[frame] != setup).then(|| orders[frame].clone()) }).collect();
        timelines.push(Timeline::Order { keys });
    }

    let animation = Animation { name: shot.name.clone(), duration: (f64::from(shot.duration) / fps) as f32, timelines };
    Ok((animation, warnings))
}

/// The timelines of the rig's chains in `shot`, matched by name: each must be here with as
/// many bones, bending the same slots and carrying the same bones, and the character has no
/// chain the rig has not.
#[allow(clippy::too_many_arguments)]
fn chain_timelines(
    shot: &Shot,
    rig: &Rig,
    character: Character,
    pegs: &[&Peg],
    bone_pegs: &[Option<&Peg>],
    slot_layers: &[Option<&iskra_model::Layer>],
    end: u32,
    fps: f64,
    warnings: &mut Vec<Problem>,
) -> Result<Vec<Timeline>, Vec<Problem>> {
    let ids: Vec<Option<PegId>> = bone_pegs.iter().map(|peg| peg.map(|peg| peg.id)).collect();
    let layers: Vec<&iskra_model::Layer> = slot_layers.iter().map(|layer| layer.expect("matched")).collect();
    let group = match character {
        Character::Group(id) => Some(id),
        Character::Peg(_) => None,
    };
    let parts = Parts { shot, pegs: &ids, layers: &layers, members: pegs, group };
    let here: Vec<&Deformer> = parts.deformers().into_iter().filter(|deformer| !deformer.is_curve() && !deformer.bones.is_empty()).collect();
    let rig_chains = &rig.chains;
    let mut errors = Vec::new();
    let mut matched = Vec::new();
    for chain in &rig_chains.chains {
        match here.iter().find(|deformer| deformer.name == chain.name) {
            None => errors.push(Problem::error(shot.id, None, format!("the rig's chain {} is not in the character here", chain.name))),
            Some(deformer) if deformer.bones.len() != chain.bones.len() => {
                let message = format!("{} has {} bones here and {} in the rig", chain.name, deformer.bones.len(), chain.bones.len());
                errors.push(Problem::error(shot.id, Some(deformer.id.0), message));
            }
            Some(deformer) => matched.push((chain, *deformer)),
        }
    }
    for deformer in here.iter().filter(|deformer| !rig_chains.chains.iter().any(|chain| chain.name == deformer.name)) {
        errors.push(Problem::error(shot.id, Some(deformer.id.0), format!("{} is a chain here and not in the rig", deformer.name)));
    }
    // The curves, matched as the chains are.
    let curves_here: Vec<&Deformer> = parts.deformers().into_iter().filter(|deformer| deformer.is_curve()).collect();
    let mut curves = Vec::new();
    for curve in &rig_chains.curves {
        match curves_here.iter().find(|deformer| deformer.name == curve.name) {
            None => errors.push(Problem::error(shot.id, None, format!("the rig's curve {} is not in the character here", curve.name))),
            Some(deformer) if deformer.spine.len() != curve.points.len() || deformer.closed != curve.closed => {
                let message = format!("{} has {} points here and {} in the rig", curve.name, deformer.spine.len(), curve.points.len());
                let message = if deformer.closed != curve.closed { format!("{} is closed in one of here and the rig", curve.name) } else { message };
                errors.push(Problem::error(shot.id, Some(deformer.id.0), message));
            }
            Some(deformer) => curves.push((curve, *deformer)),
        }
    }
    for deformer in curves_here.iter().filter(|deformer| !rig_chains.curves.iter().any(|curve| curve.name == deformer.name)) {
        errors.push(Problem::error(shot.id, Some(deformer.id.0), format!("{} is a curve here and not in the rig", deformer.name)));
    }
    // What bends each slot and what each bone follows, by the deformers' names.
    let every: Vec<&Deformer> = here.iter().chain(&curves_here).copied().collect();
    let chain_name = |id: Option<DeformerId>| id.and_then(|id| every.iter().find(|deformer| deformer.id == id)).map(|deformer| deformer.name.as_str());
    let rig_bending = |slot: u32| {
        let chain = rig_chains.chains.iter().find(|chain| chain.slots.contains(&slot)).map(|chain| chain.name.as_str());
        chain.or_else(|| rig_chains.curves.iter().find(|curve| curve.slots.contains(&slot)).map(|curve| curve.name.as_str()))
    };
    for (slot, layer) in layers.iter().enumerate() {
        let (now, then) = (chain_name(layer.deformer), rig_bending(slot as u32));
        if now != then {
            let message = format!("{} is bent by {} here and by {} in the rig", layer.name, now.unwrap_or("no chain"), then.unwrap_or("no chain"));
            errors.push(Problem::error(shot.id, Some(layer.id.0), message));
        }
    }
    for (bone, peg) in bone_pegs.iter().enumerate() {
        let Some(peg) = peg else { continue };
        let now = peg.follows.and_then(|follow| Some((chain_name(Some(follow.deformer))?, follow.point.map(|point| point as u32), follow.bends)));
        let riding = |name: &'_ str, followers: &[iskra_game_format::Follower]| {
            followers.iter().find(|follower| follower.bone == bone as u32).map(|follower| (name.to_owned(), follower.point, follower.bends))
        };
        let then = rig_chains
            .chains
            .iter()
            .find_map(|chain| riding(&chain.name, &chain.followers))
            .or_else(|| rig_chains.curves.iter().find_map(|curve| riding(&curve.name, &curve.followers)));
        let then = then.as_ref().map(|(name, point, bends)| (name.as_str(), *point, *bends));
        if now != then {
            errors.push(Problem::error(shot.id, Some(peg.id.0), format!("{} follows other bones here than in the rig", peg.name)));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut timelines = Vec::new();
    for (chain, deformer) in matched {
        let index = rig_chains.chains.iter().position(|rigged| std::ptr::eq(rigged, chain)).expect("of the rig") as u32;
        let node = deformer.id.0;
        let offsets = sides(&deformer.offsets);
        for (axis, property) in [ChainProperty::OffsetX, ChainProperty::OffsetY].into_iter().enumerate() {
            let at = |frame: u32| deformer.offset_at(frame)[axis];
            let cycled = |frame: u32| deformer.offsets.cycled(frame).is_some();
            let value =
                Value { sides: &offsets, at: &at, still: deformer.offset[axis], setup: chain.offset[axis], cycled: &cycled, unsampled: "in a way no curve is" };
            let what = format!("{}'s offset {}", deformer.name, ["x", "y"][axis]);
            if let Some(keys) = value.keys(end, fps, shot.id, node, &what, warnings) {
                timelines.push(Timeline::Chain { chain: index, property, bone: 0, keys });
            }
        }
        for (number, (bone, rigged)) in deformer.bones.iter().zip(&chain.bones).enumerate() {
            let turns = sides(&bone.turns);
            let at = |frame: u32| bone.turn_at(frame);
            let cycled = |frame: u32| bone.turns.cycled(frame).is_some();
            let value = Value { sides: &turns, at: &at, still: bone.turn, setup: rigged.turn, cycled: &cycled, unsampled: "in a way no curve is" };
            let what = format!("{}'s bone {}'s turn", deformer.name, number + 1);
            if let Some(keys) = value.keys(end, fps, shot.id, node, &what, warnings) {
                timelines.push(Timeline::Chain { chain: index, property: ChainProperty::Turn, bone: number as u32, keys });
            }
            let stretches = sides(&bone.stretches);
            let at = |frame: u32| bone.stretch_at(frame);
            let cycled = |frame: u32| bone.stretches.cycled(frame).is_some();
            let value = Value { sides: &stretches, at: &at, still: bone.stretch, setup: rigged.stretch, cycled: &cycled, unsampled: "in a way no curve is" };
            let what = format!("{}'s bone {}'s stretch", deformer.name, number + 1);
            if let Some(keys) = value.keys(end, fps, shot.id, node, &what, warnings) {
                timelines.push(Timeline::Chain { chain: index, property: ChainProperty::Stretch, bone: number as u32, keys });
            }
        }
        let Some((ik_index, rigged)) = rig_chains.iks.iter().enumerate().find(|(_, ik)| ik.chain == index) else {
            if deformer.ik.as_ref().is_some_and(|ik| (0..=end).any(|frame| ik.on_at(frame))) {
                warnings.push(Problem::warning(shot.id, Some(node), format!("{} has an IK here and none in the rig: left out", deformer.name)));
            }
            continue;
        };
        let ik_index = ik_index as u32;
        // The switch, held from each change; off where the chain has no IK here.
        let on: Vec<bool> = (0..=end).map(|frame| deformer.ik.as_ref().is_some_and(|ik| ik.on_at(frame))).collect();
        if on.iter().any(|on| *on != rigged.on) {
            let keys = changes(&on).map(|frame| Key { time: (frame as f64 / fps) as f32, value: f32::from(u8::from(on[frame])), curve: Curve::Held }).collect();
            timelines.push(Timeline::Ik { ik: ik_index, property: IkProperty::On, keys });
        }
        let Some(ik) = &deformer.ik else { continue };
        if rigged.goal_bone.is_some() != ik.peg.is_some() || (rigged.stretch, rigged.point) != (ik.stretch, ik.point.map(|point| point as u32)) {
            warnings.push(Problem::warning(shot.id, Some(node), format!("{}'s IK is set otherwise here than in the rig: the rig's is used", deformer.name)));
        }
        // A game has no timeline of Bend Back yet: the rig's holds throughout.
        if let Some(frame) = (0..=end).find(|frame| ik.flip_at(*frame) != rigged.flip) {
            let message = format!("{}'s Bend Back is otherwise here than in the rig, which a game can't play yet: the rig's is used", deformer.name);
            warnings.push(Problem::warning(shot.id, Some(node), message).on(frame));
        }
        if rigged.goal_bone.is_some() {
            continue;
        }
        let goals = sides(&ik.goals);
        for (axis, property) in [IkProperty::GoalX, IkProperty::GoalY].into_iter().enumerate() {
            let at = |frame: u32| ik.goal_at(frame)[axis];
            let cycled = |frame: u32| ik.goals.cycled(frame).is_some();
            let value = Value { sides: &goals, at: &at, still: ik.goal[axis], setup: rigged.goal[axis], cycled: &cycled, unsampled: BENDS };
            let what = format!("{}'s IK goal {}", deformer.name, ["x", "y"][axis]);
            if let Some(keys) = value.keys(end, fps, shot.id, node, &what, warnings) {
                timelines.push(Timeline::Ik { ik: ik_index, property, keys });
            }
        }
    }
    for (curve, deformer) in curves {
        let index = rig_chains.curves.iter().position(|rigged| std::ptr::eq(rigged, curve)).expect("of the rig") as u32;
        let node = deformer.id.0;
        let mut push = |property: CurveProperty, point: u32, value: Value, what: String, warnings: &mut Vec<Problem>| {
            if let Some(keys) = value.keys(end, fps, shot.id, node, &what, warnings) {
                timelines.push(Timeline::Curve { curve: index, property, point, keys });
            }
        };
        let offsets = sides(&deformer.offsets);
        for (axis, property) in [CurveProperty::OffsetX, CurveProperty::OffsetY].into_iter().enumerate() {
            let at = |frame: u32| deformer.offset_at(frame)[axis];
            let cycled = |frame: u32| deformer.offsets.cycled(frame).is_some();
            let value =
                Value { sides: &offsets, at: &at, still: deformer.offset[axis], setup: curve.offset[axis], cycled: &cycled, unsampled: "in a way no curve is" };
            push(property, 0, value, format!("{}'s offset {}", deformer.name, ["x", "y"][axis]), warnings);
        }
        for (number, (knot, rigged)) in deformer.spine.iter().zip(&curve.points).enumerate() {
            let point = number as u32;
            let moves = sides(&knot.moves);
            for (axis, property) in [CurveProperty::PointX, CurveProperty::PointY].into_iter().enumerate() {
                let at = |frame: u32| knot.moved_at(frame)[axis];
                let cycled = |frame: u32| knot.moves.cycled(frame).is_some();
                let value = Value { sides: &moves, at: &at, still: knot.moved[axis], setup: rigged.moved[axis], cycled: &cycled, unsampled: BENDS };
                push(property, point, value, format!("{}'s point {} {}", deformer.name, number + 1, ["x", "y"][axis]), warnings);
            }
            for (side, track) in [(0, &knot.bends_into), (1, &knot.bends_out)] {
                let handles = sides(track);
                for axis in 0..2 {
                    let pick = |bend: iskra_model::Bend| if side == 0 { bend.into[axis] } else { bend.out[axis] };
                    let at = |frame: u32| pick(knot.bent_at(frame));
                    let cycled = |frame: u32| track.cycled(frame).is_some();
                    let setup = if side == 0 { rigged.bent.into[axis] } else { rigged.bent.out[axis] };
                    let value = Value { sides: &handles, at: &at, still: pick(knot.bent), setup, cycled: &cycled, unsampled: "in a way no curve is" };
                    let property = [[CurveProperty::IntoX, CurveProperty::IntoY], [CurveProperty::OutX, CurveProperty::OutY]][side][axis];
                    let what = format!("{}'s point {}'s {} handle {}", deformer.name, number + 1, ["in", "out"][side], ["x", "y"][axis]);
                    push(property, point, value, what, warnings);
                }
            }
        }
    }
    Ok(timelines)
}

/// One number of a pose as Iskra keys it: its keys' sides, its value on each frame, its value
/// with no keys, the rig's setup of it, and whether a frame is in a cycle.
struct Value<'a> {
    sides: &'a [Side],
    at: &'a dyn Fn(u32) -> f64,
    still: f64,
    setup: f32,
    cycled: &'a dyn Fn(u32) -> bool,
    /// Why a way is sampled where no timing chart or cycle says.
    unsampled: &'static str,
}

impl Value<'_> {
    /// Its keys on frames 0 to `end`, none where it is the setup's on every frame; a way that
    /// is sampled is said, as `what` moving.
    fn keys(&self, end: u32, fps: f64, shot: ShotId, node: u64, what: &str, warnings: &mut Vec<Problem>) -> Option<Vec<Key>> {
        if (0..=end).all(|frame| near((self.at)(frame), f64::from(self.setup))) {
            return None;
        }
        if self.sides.is_empty() {
            return Some(vec![Key { time: 0.0, value: self.still as f32, curve: Curve::Linear }]);
        }
        let (keys, sampled) = convert(self.sides, self.at, end, fps);
        for (from, to) in sampled {
            let charted = self.sides.iter().any(|side| side.chart && side.frame == from);
            let why = match (charted, (from..=to).any(self.cycled)) {
                (true, _) => "by a timing chart",
                (_, true) => continue,
                // A bend sampled on one frame alone is that frame's key: nothing is lost on
                // the frames, so it is not said (the user's, 2026-11-29).
                _ if self.unsampled == BENDS && to == from + 1 => continue,
                _ => self.unsampled,
            };
            warnings.push(Problem::warning(shot, Some(node), format!("{what} moves {why} from frame {from} to {to}: sampled on every frame")).on(from));
        }
        Some(keys)
    }
}

/// Why a position is sampled where its way is not a curve of its own.
const BENDS: &str = "along a motion path that bends";

/// An art layer's name, as Iskra calls it.
fn art_name(kind: iskra_model::ArtLayerKind) -> &'static str {
    match kind {
        iskra_model::ArtLayerKind::ColourArt => "colour art",
        iskra_model::ArtLayerKind::LineArt => "line art",
        iskra_model::ArtLayerKind::Overart => "overart",
    }
}

fn or_top(peg: Option<&str>) -> &str {
    peg.unwrap_or("no peg of it")
}

fn peg_setup_pivot(bone: &iskra_game_format::Bone) -> [f64; 2] {
    bone.setup.pivot.map(f64::from)
}

fn property_name(property: Property) -> &'static str {
    match property {
        Property::X => "x",
        Property::Y => "y",
        Property::Rotation => "rotation",
        Property::ScaleX => "scale x",
        Property::ScaleY => "scale y",
        Property::Skew => "skew",
    }
}

fn cycled(animation: &iskra_model::Animation, property: Property, frame: u32) -> bool {
    match property {
        Property::X | Property::Y => animation.position.cycled(frame).is_some(),
        Property::Rotation => animation.rotation.cycled(frame).is_some(),
        Property::ScaleX | Property::ScaleY => animation.scale.cycled(frame).is_some(),
        Property::Skew => animation.skew.cycled(frame).is_some(),
    }
}

/// The frames on which a list made frame by frame changes: the first, and each that differs
/// from the one before it.
fn changes<T: PartialEq>(frames: &[T]) -> impl Iterator<Item = usize> + '_ {
    (0..frames.len()).filter(|&frame| frame == 0 || frames[frame] != frames[frame - 1])
}

/// One number of a key: its frame, how it is left and arrived at, and whether a timing chart
/// times the way after it.
#[derive(Clone, Copy, Debug)]
struct Side {
    frame: u32,
    into: Interp,
    out: Interp,
    chart: bool,
}

fn sides<V: Animatable>(track: &Track<V>) -> Vec<Side> {
    track.keys().iter().map(|key| Side { frame: key.frame, into: key.into, out: key.out, chart: !key.chart.is_empty() }).collect()
}

/// Whether two values are one, as far as an f32 keeps them.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * (1.0 + a.abs().max(b.abs()))
}

/// The keys of one number on frames 0 to `end`, whose value Iskra gives on each frame by `at`;
/// and the stretches of frames that were sampled, first and last.
fn convert(sides: &[Side], at: &dyn Fn(u32) -> f64, end: u32, fps: f64) -> (Vec<Key>, Vec<(u32, u32)>) {
    let time = |frame: u32| (f64::from(frame) / fps) as f32;
    let key = |frame: u32| Key { time: time(frame), value: at(frame) as f32, curve: Curve::Linear };
    let (mut keys, mut sampled) = (Vec::new(), Vec::new());
    for (index, side) in sides.iter().enumerate() {
        keys.push(key(side.frame));
        if side.frame >= end {
            break;
        }
        let next = sides.get(index + 1);
        let last = next.map_or(end, |next| (next.frame - 1).min(end));
        let between = side.frame + 1..=last;
        let made = match next {
            Some(next) => {
                let curve = curve(side, next, at(side.frame), at(next.frame), fps);
                let pair = [Key { curve, ..key(side.frame) }, key(next.frame)];
                if between.clone().all(|frame| near(f64::from(value_at(&pair, time(frame)).unwrap()), at(frame))) {
                    keys.last_mut().unwrap().curve = curve;
                    continue;
                }
                false
            }
            None => between.clone().all(|frame| near(at(frame), at(side.frame))),
        };
        if !made && !between.is_empty() {
            keys.extend(between.clone().map(key));
            sampled.push((side.frame, last));
        }
    }
    (keys, sampled)
}

/// The way from `side` to `next` as Iskra's interpolation makes it (`iskra_model::key`): a
/// Bézier of the value over time whose handles reach `reach` of the time between, and climb
/// `speed` of the steady rise over that time.
fn curve(side: &Side, next: &Side, from: f64, to: f64, fps: f64) -> Curve {
    let steady = Slope { reach: 1.0 / 3.0, speed: 1.0 };
    let Some(out) = side.out.slope() else { return Curve::Held };
    if side.out == Interp::Linear && matches!(next.into, Interp::Linear | Interp::Hold) {
        return Curve::Linear;
    }
    let into = next.into.slope().unwrap_or(steady);
    let (start, stop) = (f64::from(side.frame), f64::from(next.frame));
    let (span, rise) = (stop - start, to - from);
    let (r0, r1) = (out.reach.clamp(0.001, 1.0), into.reach.clamp(0.001, 1.0));
    let one = [((start + r0 * span) / fps) as f32, (from + out.speed * rise * r0) as f32];
    let two = [((stop - r1 * span) / fps) as f32, (to - into.speed * rise * r1) as f32];
    Curve::Bezier(one, two)
}

#[cfg(test)]
mod tests;
