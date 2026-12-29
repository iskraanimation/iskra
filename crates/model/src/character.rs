//! Characters (ISKRA-RUNTIME §3.1, phase 3): a rig that shots share. A character is a group,
//! or a peg with nothing above it, of a *rig shot*, one of its storyboard's; each of its
//! *animations* is a shot that holds the same character, its nodes linked to the rig's.
//!
//! What a character is made of is split in two:
//!
//! - its **rig**, which every one of its shots has the same: its nodes and how they are wired,
//!   their names and parents, the drawings and their pixels, a peg's pivot, a deformer's rest,
//!   an effect's values;
//! - each shot's **animation**, its own: keys and exposures, and the pose of what is not keyed
//!   (a peg's transform but its pivot, a deformer's pose, an IK's switch and goal), an effect
//!   switched on or off.
//!
//! A change to the rig, in whichever of the character's shots it is made, is made in all of
//! them ([`Project::share`], the user's word of 2026-11-29: live, two-way). A shot's nodes
//! are tied to the rig's by links, not names, so a rename carries.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{
    CharacterId, Composite, CompositeId, Deformer, DeformerId, Driver, DriverId, Effect, EffectId, Event, EventId, Exposure, Follow, Group, GroupId, Layer,
    LayerId, Peg, PegId, PoolDrawing, PoseControl, Project, Shot, ShotId, Source, StoryboardId, Transform, Variant,
};

/// What a shot is to the Game export, as the media pool's Role column says it: a character's
/// rig, left out (`skip`), or neither, the default, which is an animation where its storyboard
/// is exported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShotRole {
    #[default]
    Plain,
    Rig,
    Skip,
}

impl ShotRole {
    /// As the media pool says it: empty for neither.
    pub fn label(self) -> &'static str {
        match self {
            ShotRole::Plain => "",
            ShotRole::Rig => "Rig",
            ShotRole::Skip => "Skip",
        }
    }
}

/// A rig its shots share: see the module's documentation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub id: CharacterId,
    pub name: String,
    /// The shot that holds the rig: one of its storyboard's, of which no animation is made. On
    /// no storyboard in files from before version 71, whose rig was a copy.
    pub rig: ShotId,
    /// The node of the rig shot that is the character: a group, or a peg with nothing above it.
    pub root: u64,
    /// The shots that are its animations, each with its links.
    #[serde(default)]
    pub animations: Vec<Linked>,
}

/// An animation of a character: a shot, and the node or drawing of it that each of the rig's
/// is, by their ids.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub shot: ShotId,
    #[serde(default)]
    pub links: BTreeMap<u64, u64>,
}

impl Character {
    /// Every shot of the character: the rig first, then its animations.
    pub fn shots(&self) -> impl Iterator<Item = ShotId> + '_ {
        std::iter::once(self.rig).chain(self.animations.iter().map(|linked| linked.shot))
    }

    /// The links of the shot `shot`, from the rig's ids to its own: none for the rig, whose
    /// are its own.
    pub fn links_of(&self, shot: ShotId) -> Option<&BTreeMap<u64, u64>> {
        self.animations.iter().find(|linked| linked.shot == shot).map(|linked| &linked.links)
    }

    /// The node of `shot` that is the character: the root, or what it is linked to there.
    pub fn root_in(&self, shot: ShotId) -> Option<u64> {
        if shot == self.rig {
            return Some(self.root);
        }
        self.links_of(shot)?.get(&self.root).copied()
    }
}

/// What a node keeps of its own in each of a character's shots, apart from the rig.
trait Animated {
    /// Take `from`'s animation in place of its own.
    fn take_animation(&mut self, from: &Self);
    /// Its keys taken away, its unkeyed pose kept: as a node new to a shot starts.
    fn clear_keys(&mut self);
    /// Its animation as it starts with nothing: what is compared of the rig.
    fn clear_animation(&mut self);
    /// Posed as on `frame`, with no keys: what a shot made a rig keeps of it.
    fn settle(&mut self, frame: u32);
    /// How many keys it has: for a layer, how many times its exposure changes.
    fn keys(&self) -> usize;
}

impl Animated for Peg {
    fn take_animation(&mut self, from: &Self) {
        let pivot = self.transform.pivot;
        (self.transform, self.animation) = (from.transform, from.animation.clone());
        self.transform.pivot = pivot;
    }

    fn clear_keys(&mut self) {
        self.animation = Default::default();
    }

    fn clear_animation(&mut self) {
        self.transform = Transform { pivot: self.transform.pivot, ..Transform::default() };
        self.animation = Default::default();
    }

    fn settle(&mut self, frame: u32) {
        self.transform = self.transform_at(frame);
        self.animation = Default::default();
    }

    fn keys(&self) -> usize {
        self.animation.key_frames().len()
    }
}

impl Animated for Layer {
    fn take_animation(&mut self, from: &Self) {
        // The cells of drawings it has not got any more are emptied.
        let mut exposure = from.exposure.clone();
        let have: BTreeSet<_> = self.drawings.iter().map(|drawing| drawing.id).collect();
        let gone: BTreeSet<_> = exposure.runs().iter().map(|run| run.drawing).filter(|drawing| !have.contains(drawing)).collect();
        for drawing in gone {
            exposure.remove_drawing(drawing);
        }
        self.exposure = exposure;
    }

    // A layer new to a shot is exposed as where it came from, so that it is seen.
    fn clear_keys(&mut self) {}

    fn clear_animation(&mut self) {
        self.exposure = Exposure::default();
    }

    // The drawing it shows on `frame`, held as long as the exposure was.
    fn settle(&mut self, frame: u32) {
        let end = self.exposure.runs().last().map_or(0, |run| run.end());
        let shown = self.exposure.at(frame);
        let mut exposure = Exposure::default();
        if shown.is_some() {
            exposure.set(0, end.max(1), shown);
        }
        self.exposure = exposure;
    }

    fn keys(&self) -> usize {
        self.exposure.runs().len().saturating_sub(1)
    }
}

impl Animated for Deformer {
    fn take_animation(&mut self, from: &Self) {
        (self.offset, self.offsets) = (from.offset, from.offsets.clone());
        for (bone, theirs) in self.bones.iter_mut().zip(&from.bones) {
            (bone.turn, bone.turns, bone.stretch, bone.stretches) = (theirs.turn, theirs.turns.clone(), theirs.stretch, theirs.stretches.clone());
        }
        for (knot, theirs) in self.spine.iter_mut().zip(&from.spine) {
            (knot.moved, knot.moves) = (theirs.moved, theirs.moves.clone());
            (knot.bent, knot.bends_into, knot.bends_out) = (theirs.bent, theirs.bends_into.clone(), theirs.bends_out.clone());
        }
        if let (Some(ik), Some(theirs)) = (&mut self.ik, &from.ik) {
            (ik.on, ik.ons, ik.goal, ik.goals) = (theirs.on, theirs.ons.clone(), theirs.goal, theirs.goals.clone());
            (ik.flip, ik.flips) = (theirs.flip, theirs.flips.clone());
        }
    }

    fn clear_keys(&mut self) {
        self.offsets = Default::default();
        for bone in &mut self.bones {
            (bone.turns, bone.stretches) = Default::default();
        }
        for knot in &mut self.spine {
            (knot.moves, knot.bends_into, knot.bends_out) = Default::default();
        }
        if let Some(ik) = &mut self.ik {
            (ik.ons, ik.goals, ik.flips) = Default::default();
        }
    }

    fn clear_animation(&mut self) {
        self.clear_keys();
        self.offset = [0.0; 2];
        for bone in &mut self.bones {
            (bone.turn, bone.stretch) = (0.0, 1.0);
        }
        for knot in &mut self.spine {
            (knot.moved, knot.bent) = Default::default();
        }
        if let Some(ik) = &mut self.ik {
            (ik.on, ik.goal) = (false, [0.0; 2]);
        }
    }

    fn settle(&mut self, frame: u32) {
        self.offset = self.offset_at(frame);
        for bone in &mut self.bones {
            (bone.turn, bone.stretch) = (bone.turn_at(frame), bone.stretch_at(frame));
        }
        for knot in &mut self.spine {
            (knot.moved, knot.bent) = (knot.moved_at(frame), knot.bent_at(frame));
        }
        if let Some(ik) = &mut self.ik {
            (ik.on, ik.goal, ik.flip) = (ik.on_at(frame), ik.goal_at(frame), ik.flip_at(frame));
        }
        self.clear_keys();
    }

    fn keys(&self) -> usize {
        let bones: usize = self.bones.iter().map(|bone| bone.turns.keys().len() + bone.stretches.keys().len()).sum();
        let knots: usize = self.spine.iter().map(|knot| knot.moves.keys().len() + knot.bends_into.keys().len() + knot.bends_out.keys().len()).sum();
        let ik = self.ik.as_ref().map_or(0, |ik| ik.ons.keys().len() + ik.goals.keys().len() + ik.flips.keys().len());
        self.offsets.keys().len() + bones + knots + ik
    }
}

impl Animated for Effect {
    fn take_animation(&mut self, from: &Self) {
        self.enabled = from.enabled;
        for (id, param) in &mut self.params {
            param.keys = from.params.get(id).map(|theirs| theirs.keys.clone()).unwrap_or_default();
        }
    }

    fn clear_keys(&mut self) {
        self.params.values_mut().for_each(|param| param.keys = Default::default());
    }

    fn clear_animation(&mut self) {
        self.clear_keys();
        self.enabled = true;
    }

    fn settle(&mut self, frame: u32) {
        for param in self.params.values_mut() {
            param.value = param.at(frame);
            param.keys = Default::default();
        }
    }

    fn keys(&self) -> usize {
        self.params.values().map(|param| param.keys.keys().len()).sum()
    }
}

impl Animated for Driver {
    fn take_animation(&mut self, from: &Self) {
        for (parameter, theirs) in self.parameters.iter_mut().zip(&from.parameters) {
            (parameter.value, parameter.track) = (theirs.value, theirs.track.clone());
        }
    }

    fn clear_keys(&mut self) {
        self.parameters.iter_mut().for_each(|parameter| parameter.track = Default::default());
    }

    fn clear_animation(&mut self) {
        self.parameters.iter_mut().for_each(|parameter| (parameter.value, parameter.track) = Default::default());
    }

    fn settle(&mut self, frame: u32) {
        for parameter in &mut self.parameters {
            (parameter.value, parameter.track) = (parameter.at(frame), Default::default());
        }
    }

    fn keys(&self) -> usize {
        self.parameters.iter().map(|parameter| parameter.track.keys().len()).sum()
    }
}

impl Animated for Event {
    fn take_animation(&mut self, from: &Self) {
        self.keys = from.keys.clone();
    }

    fn clear_keys(&mut self) {
        self.keys.clear();
    }

    fn clear_animation(&mut self) {
        self.keys.clear();
    }

    fn settle(&mut self, _: u32) {
        self.keys.clear();
    }

    fn keys(&self) -> usize {
        self.keys.len()
    }
}

impl Shot {
    /// The ids of what the character whose node is `root` is made of in this shot: for a group,
    /// what is in it, and the group; for a peg, it and what is under it, pegs, ports and
    /// layers, and the cutters and other effects that take only its layers; and with either
    /// the deformers its layers and pegs are given to, follow or are wired into, and the
    /// drivers and events of its pegs. Empty where `root` is neither.
    pub fn character_nodes(&self, root: u64) -> BTreeSet<u64> {
        let mut nodes = BTreeSet::new();
        if self.group(GroupId(root)).is_some() {
            // A group may keep the id of a node that was deleted: only those there count.
            let there: BTreeSet<u64> = self.pegs.iter().map(|peg| peg.id.0).chain(self.layers.iter().map(|layer| layer.id.0)).collect();
            let there: BTreeSet<u64> = there
                .into_iter()
                .chain(self.deformers.iter().map(|deformer| deformer.id.0))
                .chain(self.effects.iter().map(|effect| effect.id.0))
                .chain(self.composites.iter().map(|composite| composite.id.0))
                .chain(self.groups.iter().map(|group| group.id.0))
                .chain(self.drivers.iter().map(|driver| driver.id.0))
                .chain(self.events.iter().map(|event| event.id.0))
                .chain(self.controls.iter().map(|control| control.id.0))
                .collect();
            nodes.insert(root);
            nodes.extend(self.group_nodes(GroupId(root)).into_iter().filter(|id| there.contains(id)));
        } else if self.peg(PegId(root)).is_some() {
            nodes.insert(root);
            // What is under it, down to the layers, through the ports and Sends that carry.
            loop {
                let before = nodes.len();
                let under = |parent: Option<PegId>| parent.is_some_and(|parent| nodes.contains(&parent.0));
                let pegs = self.pegs.iter().filter(|peg| under(peg.parent)).map(|peg| peg.id.0);
                let ports = self.effects.iter().filter(|effect| under(effect.parent)).map(|effect| effect.id.0);
                let found: Vec<u64> = pegs.chain(ports).collect();
                nodes.extend(found);
                if nodes.len() == before {
                    break;
                }
            }
            let layers: Vec<u64> =
                self.layers.iter().filter(|layer| layer.parent.is_some_and(|parent| nodes.contains(&parent.0))).map(|layer| layer.id.0).collect();
            nodes.extend(layers);
            // An effect all of whose pictures are the character's: a cutter of its own.
            let own = |source: &Source| match source {
                Source::Layer(layer) | Source::Art(layer, _) => nodes.contains(&layer.0),
                Source::Effect(effect) => nodes.contains(&effect.0),
                Source::Control(control) => nodes.contains(&control.0),
                Source::Composite(_) => false,
            };
            let effects: Vec<u64> =
                self.effects.iter().filter(|effect| !effect.inputs.is_empty() && effect.inputs.values().all(own)).map(|effect| effect.id.0).collect();
            nodes.extend(effects);
        } else {
            return nodes;
        }
        // A layer's deformers, those of its stack with it.
        let layers = self.layers.iter().filter(|layer| nodes.contains(&layer.id.0)).flat_map(|layer| self.deformer_stack(layer.deformer));
        let follows = self.pegs.iter().filter(|peg| nodes.contains(&peg.id.0)).filter_map(|peg| peg.follows.map(|follow| follow.deformer));
        let deformers: Vec<u64> = layers.chain(follows).map(|deformer| deformer.0).collect();
        nodes.extend(deformers);
        let drivers: Vec<u64> = self.drivers.iter().filter(|driver| nodes.contains(&driver.drives.0)).map(|driver| driver.id.0).collect();
        let events: Vec<u64> = self.events.iter().filter(|event| event.peg.is_some_and(|peg| nodes.contains(&peg.0))).map(|event| event.id.0).collect();
        nodes.extend(drivers.into_iter().chain(events));
        // A Pose Control is the character's where it holds a value of it or is carried by it.
        let controls: Vec<u64> = self
            .controls
            .iter()
            .filter(|control| {
                control.held.iter().any(|held| nodes.contains(&held.target.node()))
                    || control.places.iter().any(|place| place.peg.is_some_and(|peg| nodes.contains(&peg.0)))
            })
            .map(|control| control.id.0)
            .collect();
        nodes.extend(controls);
        nodes
    }

    /// What can be a character of the shot: each group, and each peg with nothing above it but
    /// the camera's, by id and name, in the shot's order, groups first.
    pub fn character_tops(&self) -> Vec<(u64, String)> {
        let camera = self.camera.parent;
        let groups = self.groups.iter().filter(|group| !group.board).map(|group| (group.id.0, group.name.clone()));
        let pegs = self.pegs.iter().filter(|peg| peg.parent.is_none() && Some(peg.id) != camera && !self.is_board_peg(peg.id));
        groups.chain(pegs.map(|peg| (peg.id.0, peg.name.clone()))).collect()
    }

    /// The node of the character called `name`: its group, else a peg of that name with nothing
    /// above it.
    pub fn character_named(&self, name: &str) -> Option<u64> {
        let group = self.groups.iter().find(|group| group.name == name).map(|group| group.id.0);
        group.or_else(|| self.pegs.iter().find(|peg| peg.name == name && peg.parent.is_none()).map(|peg| peg.id.0))
    }

    /// How much of the character whose node is `root` is animated: how many keys its nodes
    /// have, and how many times its layers' exposures change.
    pub fn character_keys(&self, root: u64) -> (usize, usize) {
        let nodes = self.character_nodes(root);
        let mut keys = 0;
        macro_rules! count {
            ($($list:ident),*) => {$(
                keys += self.$list.iter().filter(|node| nodes.contains(&node.id.0)).map(|node| Animated::keys(&**node)).sum::<usize>();
            )*};
        }
        count!(pegs, deformers, effects, drivers, events, controls);
        let changes = self.layers.iter().filter(|layer| nodes.contains(&layer.id.0)).map(|layer| Animated::keys(&**layer)).sum();
        (keys, changes)
    }

    /// The character whose node is `root` posed as on `frame`, its keys taken away: each layer
    /// showing the drawing it shows there, held. What is not the character's is left as it is.
    pub fn settle_character(&mut self, root: u64, frame: u32) {
        let nodes = self.character_nodes(root);
        macro_rules! settle {
            ($($list:ident),*) => {$(
                for node in self.$list.iter_mut().filter(|node| nodes.contains(&node.id.0)) {
                    Animated::settle(Arc::make_mut(node), frame);
                }
            )*};
        }
        settle!(pegs, layers, deformers, effects, drivers, events, controls);
    }
}

/// What the rig part of a shot's character is, to tell whether an edit changed it: each node
/// with its animation taken away, drawings by their pixels' address, and where the shot's own
/// composites stack the character's pictures.
#[derive(Debug, PartialEq)]
struct RigPart {
    nodes: BTreeMap<u64, Part>,
    /// The drawings of its layers and their variants: id, name, address of the pixels.
    drawings: BTreeMap<u64, (String, usize)>,
    /// For each composite not of the character, what of the character it stacks, in order.
    wired: Vec<(CompositeId, Vec<Source>)>,
}

#[derive(Debug, PartialEq)]
enum Part {
    Peg(Peg),
    Layer(Layer),
    Deformer(Deformer),
    Effect(Effect),
    Group(Group),
    Composite(Composite),
    Driver(Driver),
    Event(Event),
    Control(PoseControl),
}

fn source_node(source: &Source) -> u64 {
    match source {
        Source::Layer(layer) | Source::Art(layer, _) => layer.0,
        Source::Composite(composite) => composite.0,
        Source::Effect(effect) => effect.0,
        Source::Control(control) => control.0,
    }
}

fn rig_part(shot: &Shot, nodes: &BTreeSet<u64>) -> RigPart {
    let mut parts = BTreeMap::new();
    let mut drawings = BTreeMap::new();
    for peg in shot.pegs.iter().filter(|peg| nodes.contains(&peg.id.0)) {
        let mut peg = (**peg).clone();
        peg.clear_animation();
        parts.insert(peg.id.0, Part::Peg(peg));
    }
    for layer in shot.layers.iter().filter(|layer| nodes.contains(&layer.id.0)) {
        let mut layer = (**layer).clone();
        layer.clear_animation();
        let pool = layer.drawings.iter().chain(layer.variants.iter().map(|variant| &variant.drawing));
        for drawing in pool {
            drawings.insert(drawing.id.0, (drawing.name.clone(), Arc::as_ptr(&drawing.drawing) as usize));
        }
        // The drawings are compared by where their pixels are, above, not pixel by pixel.
        layer.drawings.iter_mut().for_each(|drawing| drawing.drawing = Arc::default());
        layer.variants.iter_mut().for_each(|variant| variant.drawing.drawing = Arc::default());
        parts.insert(layer.id.0, Part::Layer(layer));
    }
    for deformer in shot.deformers.iter().filter(|deformer| nodes.contains(&deformer.id.0)) {
        let mut deformer = (**deformer).clone();
        deformer.clear_animation();
        parts.insert(deformer.id.0, Part::Deformer(deformer));
    }
    for effect in shot.effects.iter().filter(|effect| nodes.contains(&effect.id.0)) {
        let mut effect = (**effect).clone();
        effect.clear_animation();
        parts.insert(effect.id.0, Part::Effect(effect));
    }
    for group in shot.groups.iter().filter(|group| nodes.contains(&group.id.0)) {
        parts.insert(group.id.0, Part::Group((**group).clone()));
    }
    for composite in shot.composites.iter().filter(|composite| nodes.contains(&composite.id.0)) {
        parts.insert(composite.id.0, Part::Composite((**composite).clone()));
    }
    for driver in shot.drivers.iter().filter(|driver| nodes.contains(&driver.id.0)) {
        let mut driver = (**driver).clone();
        driver.clear_animation();
        parts.insert(driver.id.0, Part::Driver(driver));
    }
    for event in shot.events.iter().filter(|event| nodes.contains(&event.id.0)) {
        let mut event = (**event).clone();
        event.clear_animation();
        parts.insert(event.id.0, Part::Event(event));
    }
    for control in shot.controls.iter().filter(|control| nodes.contains(&control.id.0)) {
        let mut control = (**control).clone();
        control.clear_animation();
        parts.insert(control.id.0, Part::Control(control));
    }
    let wired = shot
        .composites
        .iter()
        .filter(|composite| !nodes.contains(&composite.id.0))
        .map(|composite| (composite.id, composite.inputs.iter().filter(|input| nodes.contains(&source_node(input))).copied().collect::<Vec<_>>()))
        .filter(|(_, inputs)| !inputs.is_empty())
        .collect();
    RigPart { nodes: parts, drawings, wired }
}

/// How a weave goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Weave {
    /// The rig part of `to` is made `from`'s.
    Whole,
    /// Only what `to` has not got of `from`'s is made, and the drawings its layers have not
    /// got: what a character is first made of, from all its shots.
    Missing,
}

/// `to`, its character made as `from`'s is: what is of the rig as `from` has it, what is of the
/// animation as `to` has it, and what is not the character's left as it is. `links` takes the
/// ids of `from`'s character to `to`'s, and is given ids for what `to` has not got yet, from
/// `new_id`. A node of `to`'s character linked to one `from` has no more goes.
fn weave(from: &Shot, from_root: u64, to: &mut Shot, links: &mut BTreeMap<u64, u64>, how: Weave, new_id: &mut dyn FnMut() -> u64) {
    let theirs = from.character_nodes(from_root);
    // Every node and drawing of `from`'s character has its own in `to`, from here on.
    let their_drawings: BTreeSet<u64> = from.layers.iter().filter(|layer| theirs.contains(&layer.id.0)).flat_map(|layer| drawings_of(layer)).collect();
    for id in theirs.iter().chain(&their_drawings) {
        links.entry(*id).or_insert_with(&mut *new_id);
    }
    let links: &BTreeMap<u64, u64> = links;
    let to_root = links[&from_root];
    let ours = to.character_nodes(to_root);
    // Linked to what `from`'s character has not got any more: gone with it.
    let made: BTreeSet<u64> = theirs.iter().map(|id| links[id]).collect();
    let linked: BTreeSet<u64> = links.values().copied().collect();
    let gone: BTreeSet<u64> = match how {
        Weave::Whole => ours.iter().copied().filter(|id| linked.contains(id) && !made.contains(id)).collect(),
        Weave::Missing => BTreeSet::new(),
    };
    let built = Built::of(from, &theirs, to, links, how);

    put(&mut to.pegs, |peg| peg.id.0, built.pegs, &gone, how, false);
    put(&mut to.layers, |layer| layer.id.0, built.layers, &gone, how, true);
    put(&mut to.deformers, |deformer| deformer.id.0, built.deformers, &gone, how, false);
    put(&mut to.effects, |effect| effect.id.0, built.effects, &gone, how, false);
    put(&mut to.composites, |composite| composite.id.0, built.composites, &gone, how, false);
    put(&mut to.groups, |group| group.id.0, built.groups, &gone, how, false);
    put(&mut to.drivers, |driver| driver.id.0, built.drivers, &gone, how, false);
    put(&mut to.events, |event| event.id.0, built.events, &gone, how, false);
    put(&mut to.controls, |control| control.id.0, built.controls, &gone, how, false);

    // What is gone is taken off the wires of what is not the character's.
    for id in &gone {
        for source in [Source::Layer(LayerId(*id)), Source::Composite(CompositeId(*id)), Source::Effect(EffectId(*id))] {
            to.disconnect(source);
        }
    }
    wire(from, &theirs, to, links);

    // Where the nodes are put in the node view, and their colours, as in `from`.
    for id in &theirs {
        let ours = links[id];
        if let Some(place) = from.places.get(id) {
            to.places.insert(ours, *place);
        }
        if let Some(colour) = from.colours.get(id) {
            to.colours.insert(ours, *colour);
        }
    }
}

/// The ids of a layer's drawings, its variants' too.
fn drawings_of(layer: &Layer) -> Vec<u64> {
    layer.drawings.iter().chain(layer.variants.iter().map(|variant| &variant.drawing)).map(|drawing| drawing.id.0).collect()
}

/// A source of `from`'s character as `to` has it, by `links`; none for one not of it.
fn source_in(theirs: &BTreeSet<u64>, links: &BTreeMap<u64, u64>, source: &Source) -> Option<Source> {
    let id = source_node(source);
    let id = *links.get(&id).filter(|_| theirs.contains(&id))?;
    Some(match *source {
        Source::Layer(_) => Source::Layer(LayerId(id)),
        Source::Art(_, kind) => Source::Art(LayerId(id), kind),
        Source::Composite(_) => Source::Composite(CompositeId(id)),
        Source::Effect(_) => Source::Effect(EffectId(id)),
        Source::Control(_) => Source::Control(crate::PoseControlId(id)),
    })
}

/// `from`'s character, its nodes under `to`'s ids, ready to be put into `to`.
struct Built {
    pegs: Vec<Peg>,
    layers: Vec<Layer>,
    deformers: Vec<Deformer>,
    effects: Vec<Effect>,
    composites: Vec<Composite>,
    groups: Vec<Group>,
    drivers: Vec<Driver>,
    events: Vec<Event>,
    controls: Vec<PoseControl>,
}

impl Built {
    fn of(from: &Shot, theirs: &BTreeSet<u64>, to: &Shot, links: &BTreeMap<u64, u64>, how: Weave) -> Built {
        // An id of `from`'s in `to`: its link where it is the character's, else the node of the
        // same name in `to`, as a peg above a group's character may be.
        let peg_of = |peg: Option<PegId>| -> Option<PegId> {
            let peg = peg?;
            if theirs.contains(&peg.0) {
                return Some(PegId(links[&peg.0]));
            }
            let name = from.peg(peg).map(|peg| peg.name.as_str()).or_else(|| from.effect(EffectId(peg.0)).map(|port| port.name.as_str()))?;
            let peg = to.pegs.iter().find(|other| other.name == name).map(|other| other.id);
            peg.or_else(|| to.effects.iter().find(|port| port.name == name).map(|port| PegId(port.id.0)))
        };
        let deformer_of = |deformer: DeformerId| -> Option<DeformerId> {
            if theirs.contains(&deformer.0) {
                return Some(DeformerId(links[&deformer.0]));
            }
            let name = &from.deformer(deformer)?.name;
            to.deformers.iter().find(|other| &other.name == name).map(|other| other.id)
        };
        let source_of = |source: &Source| source_in(theirs, links, source);
        let drawing_of =
            |drawing: &PoolDrawing| PoolDrawing { id: crate::DrawingId(links[&drawing.id.0]), name: drawing.name.clone(), drawing: drawing.drawing.clone() };
        let of = |id: u64| theirs.contains(&id);
        // Making a character, a node `to` has already is kept as it is.
        fn kept<T: Clone>(ours: Option<&T>, made: T, how: Weave) -> T {
            match (how, ours) {
                (Weave::Missing, Some(ours)) => ours.clone(),
                _ => made,
            }
        }

        let pegs = from.pegs.iter().filter(|peg| of(peg.id.0)).map(|peg| {
            let mut peg = (**peg).clone();
            peg.id = PegId(links[&peg.id.0]);
            peg.parent = peg_of(peg.parent);
            peg.follows = peg.follows.and_then(|follow| Some(Follow { deformer: deformer_of(follow.deformer)?, ..follow }));
            kept(to.peg(peg.id), peg, how)
        });
        let layers = from.layers.iter().filter(|layer| of(layer.id.0)).map(|layer| {
            let their_drawings = drawings_of(layer);
            let mut layer = (**layer).clone();
            layer.id = LayerId(links[&layer.id.0]);
            layer.parent = peg_of(layer.parent);
            layer.deformer = layer.deformer.and_then(deformer_of);
            layer.drawings = layer.drawings.iter().map(drawing_of).collect();
            let variant = |variant: &Variant| Variant { skin: variant.skin, of: crate::DrawingId(links[&variant.of.0]), drawing: drawing_of(&variant.drawing) };
            layer.variants = layer.variants.iter().map(variant).collect();
            for group in &mut layer.groups {
                group.drawings = group.drawings.iter().filter_map(|id| links.get(&id.0).map(|id| crate::DrawingId(*id))).collect();
            }
            // Its exposure under `to`'s ids, which a layer new to `to` starts with.
            for drawing in their_drawings {
                layer.exposure.replace_drawing(crate::DrawingId(drawing), crate::DrawingId(links[&drawing]));
            }
            // Making a character, a layer `to` has keeps what it is and gets the drawings it
            // has not got.
            match (how, to.layer(layer.id)) {
                (Weave::Missing, Some(ours)) => {
                    let mut kept = ours.clone();
                    let have: BTreeSet<_> = ours.drawings.iter().map(|drawing| drawing.id).collect();
                    kept.drawings.extend(layer.drawings.iter().filter(|drawing| !have.contains(&drawing.id)).cloned());
                    kept
                }
                _ => layer,
            }
        });
        let deformers = from.deformers.iter().filter(|deformer| of(deformer.id.0)).map(|deformer| {
            let mut deformer = (**deformer).clone();
            deformer.id = DeformerId(links[&deformer.id.0]);
            deformer.start_peg = peg_of(deformer.start_peg);
            deformer.start_bind = deformer.start_bind.filter(|_| deformer.start_peg.is_some());
            deformer.end_peg = peg_of(deformer.end_peg);
            if let Some(ik) = &mut deformer.ik {
                ik.peg = peg_of(ik.peg);
            }
            deformer.above = deformer.above.and_then(deformer_of);
            (deformer.carried, deformer.pinned) = (None, None);
            kept(to.deformer(deformer.id), deformer, how)
        });
        let effects = from.effects.iter().filter(|effect| of(effect.id.0)).map(|effect| {
            let mut effect = (**effect).clone();
            effect.id = EffectId(links[&effect.id.0]);
            effect.inputs = effect.inputs.iter().filter_map(|(port, source)| Some((port.clone(), source_of(source)?))).collect();
            effect.parent = peg_of(effect.parent);
            kept(to.effect(effect.id), effect, how)
        });
        let composites = from.composites.iter().filter(|composite| of(composite.id.0)).map(|composite| {
            let mut composite = (**composite).clone();
            composite.id = CompositeId(links[&composite.id.0]);
            composite.inputs = composite.inputs.iter().filter_map(source_of).collect();
            kept(to.composite(composite.id), composite, how)
        });
        let groups = from.groups.iter().filter(|group| of(group.id.0)).map(|group| {
            let mut group = (**group).clone();
            group.id = GroupId(links[&group.id.0]);
            group.members = group.members.iter().filter(|member| of(**member)).map(|member| links[member]).collect();
            // Making a character, a group `to` has takes in what it has not got.
            match (how, to.group(group.id)) {
                (Weave::Missing, Some(ours)) => {
                    let mut kept = ours.clone();
                    kept.members.extend(group.members);
                    kept
                }
                _ => group,
            }
        });
        let drivers = from.drivers.iter().filter(|driver| of(driver.id.0)).filter_map(|driver| {
            let mut driver = (**driver).clone();
            driver.id = DriverId(links[&driver.id.0]);
            driver.drives = peg_of(Some(driver.drives))?;
            driver.inputs.iter_mut().for_each(|input| input.peg = peg_of(input.peg));
            Some(kept(to.driver(driver.id), driver, how))
        });
        let events = from.events.iter().filter(|event| of(event.id.0)).map(|event| {
            let mut event = (**event).clone();
            event.id = EventId(links[&event.id.0]);
            event.peg = peg_of(event.peg);
            kept(to.event(event.id), event, how)
        });
        // A control holds `to`'s copies of what it held, its drawings by their links.
        let controls = from.controls.iter().filter(|control| of(control.id.0)).map(|control| {
            let mut control = (**control).clone();
            control.id = crate::PoseControlId(links[&control.id.0]);
            control.editing = None;
            let node = |id: u64| links.get(&id).copied();
            let gone: Vec<u64> = control.held.iter().map(|held| held.target.node()).filter(|id| node(*id).is_none()).collect();
            gone.into_iter().for_each(|id| control.forget(id));
            let drawing = |setting: &mut crate::Setting| {
                if let crate::Setting::Drawing { drawing: Some(id) } = setting {
                    *id = crate::DrawingId(links.get(&id.0).copied().unwrap_or(id.0));
                }
            };
            for held in &mut control.held {
                held.target = match held.target {
                    crate::Target::Peg(peg, value) => crate::Target::Peg(PegId(links[&peg.0]), value),
                    crate::Target::Deformer(id, value) => crate::Target::Deformer(DeformerId(links[&id.0]), value),
                    crate::Target::Drawing(layer) => crate::Target::Drawing(LayerId(links[&layer.0])),
                    crate::Target::Switch(id) => crate::Target::Switch(links[&id]),
                };
                drawing(&mut held.base);
            }
            control.poses.iter_mut().for_each(|pose| pose.values.iter_mut().for_each(drawing));
            control.places.iter_mut().for_each(|place| place.peg = peg_of(place.peg));
            control.follows = control.follows.and_then(|id| node(id.0)).map(crate::PoseControlId);
            if let Some(of) = &mut control.drawings {
                of.layer = LayerId(node(of.layer.0).unwrap_or(of.layer.0));
                of.also.iter_mut().for_each(|one| one.layer = LayerId(node(one.layer.0).unwrap_or(one.layer.0)));
            }
            kept(to.control(control.id), control, how)
        });
        Built {
            controls: controls.collect(),
            pegs: pegs.collect(),
            layers: layers.collect(),
            deformers: deformers.collect(),
            effects: effects.collect(),
            composites: composites.collect(),
            groups: groups.collect(),
            drivers: drivers.collect(),
            events: events.collect(),
        }
    }
}

/// Each kind of node: `made` as `to` has it, in `to`'s order, those it had not got after (or
/// before, with `front`), those `gone` taken out. A node `to` has takes its own animation
/// (with [`Weave::Missing`] it is left as it is); a new one starts with no keys.
fn put<T: Clone + Animated>(list: &mut Vec<Arc<T>>, id: impl Fn(&T) -> u64, made: Vec<T>, gone: &BTreeSet<u64>, how: Weave, front: bool) {
    let mut made: Vec<Option<T>> = made.into_iter().map(Some).collect();
    let at: HashMap<u64, usize> = made.iter().enumerate().filter_map(|(at, node)| Some((id(node.as_ref()?), at))).collect();
    for node in list.iter_mut() {
        if let Some(&at) = at.get(&id(node))
            && let Some(mut ours) = made[at].take()
        {
            // Making a character, what `to` has is as it is, but for what it is given
            // ([`Built::of`] makes it so).
            if how == Weave::Whole {
                ours.take_animation(node);
            }
            *node = Arc::new(ours);
        }
    }
    list.retain(|node| !gone.contains(&id(node)));
    let new: Vec<Arc<T>> = made
        .into_iter()
        .flatten()
        .map(|mut node| {
            node.clear_keys();
            Arc::new(node)
        })
        .collect();
    if front {
        list.splice(0..0, new);
    } else {
        list.extend(new);
    }
}

/// Nodes that are all rig: nothing of them is an animation's.
macro_rules! rigged {
    ($($kind:ty),*) => {$(
        impl Animated for $kind {
            fn take_animation(&mut self, _: &Self) {}
            fn clear_keys(&mut self) {}
            fn clear_animation(&mut self) {}
            fn settle(&mut self, _: u32) {}
            fn keys(&self) -> usize {
                0
            }
        }
    )*};
}
rigged!(Composite, Group);

/// A Pose Control's animation is its point: where it is and its keys.
impl Animated for PoseControl {
    fn take_animation(&mut self, from: &Self) {
        (self.point, self.track) = (from.point, from.track.clone());
    }

    fn clear_keys(&mut self) {
        self.track = Default::default();
    }

    fn clear_animation(&mut self) {
        (self.point, self.track) = (Default::default(), Default::default());
    }

    fn settle(&mut self, frame: u32) {
        (self.point, self.track) = (self.own_point_at(frame), Default::default());
    }

    fn keys(&self) -> usize {
        self.track.keys().len()
    }
}

/// The character's pictures stacked in `to`'s own composites as `from`'s stack them: in the
/// composite of the same name, else the main one. One `to` has nowhere is put below the one
/// above it in `from`'s, or on top; those it has are put in `from`'s order among themselves.
fn wire(from: &Shot, theirs: &BTreeSet<u64>, to: &mut Shot, links: &BTreeMap<u64, u64>) {
    let source_of = |source: &Source| source_in(theirs, links, source);
    let ours: BTreeSet<u64> = theirs.iter().filter_map(|id| links.get(id).copied()).collect();
    let main = to.main_composite();
    for composite in from.composites.iter().filter(|composite| !theirs.contains(&composite.id.0)) {
        let stacked: Vec<Source> = composite.inputs.iter().filter(|input| theirs.contains(&source_node(input))).filter_map(source_of).collect();
        if stacked.is_empty() {
            continue;
        }
        let Some(into) = to.composites.iter().find(|other| other.name == composite.name && !ours.contains(&other.id.0)).map(|other| other.id).or(main) else {
            continue;
        };
        let wired_anywhere = |to: &Shot, source: &Source| {
            to.composites.iter().any(|composite| composite.inputs.contains(source))
                || to.effects.iter().any(|effect| effect.inputs.values().any(|input| input == source))
                || to.display == Some(*source)
        };
        let missing: Vec<Source> = stacked.iter().filter(|source| !wired_anywhere(to, source)).copied().collect();
        let Some(target) = to.composites.iter_mut().find(|other| other.id == into) else { continue };
        let target = Arc::make_mut(target);
        for source in missing {
            let above = stacked.iter().take_while(|other| **other != source).filter(|other| target.inputs.contains(other)).last().copied();
            let at = above.and_then(|above| target.inputs.iter().position(|input| *input == above)).map_or(0, |at| at + 1);
            target.inputs.insert(at, source);
        }
        // Those it stacks of the character, in `from`'s order, in the places they have.
        let places: Vec<usize> = target.inputs.iter().enumerate().filter(|(_, input)| stacked.contains(input)).map(|(at, _)| at).collect();
        let order: Vec<Source> = stacked.iter().filter(|source| target.inputs.contains(source)).copied().collect();
        for (at, source) in places.into_iter().zip(order) {
            target.inputs[at] = source;
        }
    }
}

/// How making a character went: what was found to differ between its shots, which the rig's
/// first shot decided.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub character: Option<CharacterId>,
    /// Its rig shot.
    pub rig: Option<ShotId>,
    /// In each shot, what of its own was taken into the rig, by name.
    pub added: Vec<(ShotId, Vec<String>)>,
}

impl Project {
    pub fn character(&self, id: CharacterId) -> Option<&Character> {
        self.characters.iter().find(|character| character.id == id)
    }

    /// The character whose rig or animation `shot` is.
    pub fn character_of(&self, shot: ShotId) -> Option<&Character> {
        self.characters.iter().find(|character| character.shots().any(|of| of == shot))
    }

    /// Each drawing of a character's animation that stands for a drawing of its rig, with
    /// that one: (the animation's, the rig's). Shared, the two have the same pixels, which a
    /// project file keeps once, as the rig's.
    pub fn rig_drawings(&self) -> Vec<(crate::DrawingId, crate::DrawingId)> {
        let mut pairs = Vec::new();
        for character in &self.characters {
            let Some(rig) = self.shot(character.rig) else { continue };
            let of_rig: BTreeSet<u64> = rig.drawings().map(|drawing| drawing.id.0).collect();
            for linked in &character.animations {
                let drawings = linked.links.iter().filter(|(from, _)| of_rig.contains(from));
                pairs.extend(drawings.map(|(from, to)| (crate::DrawingId(*to), crate::DrawingId(*from))));
            }
        }
        pairs
    }

    /// What `shot` is to the Game export: a character's rig, left out, or neither.
    pub fn role_of(&self, shot: ShotId) -> ShotRole {
        match (self.character_of(shot), self.shot(shot)) {
            (Some(character), _) if character.rig == shot => ShotRole::Rig,
            (_, Some(found)) if found.skip => ShotRole::Skip,
            _ => ShotRole::Plain,
        }
    }

    /// Make the character called `name` one whose rig its shots share, with the shot `rig`, on
    /// a storyboard, as its rig: the character's keys in it are taken away, its pose on its
    /// first frame kept ([`Shot::settle_character`]). Each other shot of the storyboard, but
    /// those left out of the Game export, is an animation, linked to the rig by its nodes'
    /// names (their drawings by theirs, in each layer). What an animation has that the rig has
    /// not is taken into the rig, and then every animation is made of the rig as it is: where
    /// they differ, the rig's is kept. Fails where a shot has no group or top peg of that name,
    /// or one is another character's already.
    pub fn make_character(&mut self, rig: ShotId, name: &str) -> Result<Made, String> {
        let Some(rig_shot) = self.shot(rig) else { return Err("the shot is not there".into()) };
        let Some(board) = self.storyboard_of(rig).map(|board| board.id) else {
            return Err(format!("{} is on no storyboard: its shots are the animations", rig_shot.name));
        };
        if self.characters.iter().any(|character| character.name == name) {
            return Err(format!("there is a character called {name} already"));
        }
        let shots: Vec<ShotId> = self.board_shots(board).into_iter().filter(|shot| *shot != rig && self.shot(*shot).is_some_and(|shot| !shot.skip)).collect();
        if let Some(shot) = std::iter::once(&rig).chain(&shots).find(|shot| self.character_of(**shot).is_some()) {
            let shot = self.shot(*shot).map_or(String::new(), |shot| shot.name.clone());
            return Err(format!("{shot} is of another character already"));
        }
        for id in std::iter::once(&rig).chain(&shots) {
            let shot = self.shot(*id).expect("of the board");
            if shot.character_named(name).is_none() {
                return Err(format!("{} has no group or top peg called {name}", shot.name));
            }
        }
        let mut rig_shot = rig_shot.clone();
        let root = rig_shot.character_named(name).expect("checked above");
        rig_shot.skip = false;
        rig_shot.settle_character(root, 0);
        let mut made = Made { rig: Some(rig), ..Made::default() };
        let mut animations = Vec::new();
        for id in &shots {
            let (linked, added) = self.link_into(&mut rig_shot, root, *id, name);
            if !added.is_empty() {
                made.added.push((*id, added));
            }
            animations.push(linked);
        }
        // Then each animation is made of the rig.
        for linked in &mut animations {
            self.made_of_rig(&rig_shot, root, linked);
        }
        let at = self.shots.iter().position(|shot| shot.id == rig).expect("found above");
        self.shots[at] = Arc::new(rig_shot);
        let id = CharacterId(self.new_id());
        self.characters.push(Character { id, name: name.to_string(), rig, root, animations });
        made.character = Some(id);
        Ok(made)
    }

    /// Give `shot` the role `role` (the user's of 2026-12-10):
    ///
    /// - **Rig**: the shot is the rig of its character, called `name`, or else the one it is
    ///   of already, or its only group or top peg ([`Project::make_character`]). A character
    ///   of that name of its storyboard, or the one it is of, is let go first, so the role
    ///   moves from another of its shots.
    /// - **Skip**: it is left out of the Game export, and of its character: let go where it
    ///   was its rig, taken out of its animations where it was one.
    /// - **Plain**: neither. A rig let go; a shot left out is an animation again, of the
    ///   character of its storyboard where it has one of that name.
    pub fn set_role(&mut self, shot: ShotId, role: ShotRole, name: Option<&str>) -> Result<Made, String> {
        let Some(found) = self.shot(shot) else { return Err("the shot is not there".into()) };
        let (skipped, tops, called) = (found.skip, found.character_tops(), found.name.clone());
        let held = self.character_of(shot).map(|character| (character.id, character.rig == shot, character.name.clone()));
        let board: Vec<ShotId> = self.storyboard_of(shot).map(|board| self.board_shots(board.id)).unwrap_or_default();
        match role {
            ShotRole::Rig => {
                let name = match (name, &held) {
                    (Some(name), _) => name.to_string(),
                    (None, Some((_, _, name))) => name.clone(),
                    (None, None) => match tops.as_slice() {
                        [(_, only)] => only.clone(),
                        [] => return Err(format!("{called} has no group or top peg to be a character")),
                        several => {
                            let names: Vec<&str> = several.iter().map(|(_, name)| name.as_str()).collect();
                            return Err(format!("which character of {called}: {}", names.join(", ")));
                        }
                    },
                };
                if held.as_ref().is_some_and(|(_, rig, held)| *rig && *held == name) {
                    return Ok(Made::default());
                }
                let mine = held.as_ref().map(|(id, _, _)| *id);
                self.characters.retain(|character| Some(character.id) != mine && !(character.name == name && character.shots().any(|of| board.contains(&of))));
                self.make_character(shot, &name)
            }
            ShotRole::Skip => {
                if let Some((id, rig, _)) = held {
                    self.let_go_of(id, shot, rig);
                }
                self.shot_mut(shot).expect("found above").skip = true;
                Ok(Made::default())
            }
            ShotRole::Plain => {
                if let Some((id, true, _)) = held {
                    self.let_go_of(id, shot, true);
                }
                self.shot_mut(shot).expect("found above").skip = false;
                let mut made = Made::default();
                // Back among the animations of its storyboard's character.
                let of_board = self.characters.iter().position(|character| character.shots().any(|of| of != shot && board.contains(&of)));
                if let (true, Some(at)) = (skipped, of_board) {
                    let character = self.characters[at].clone();
                    if self.shot(shot).and_then(|found| found.character_named(&character.name)).is_some() {
                        let mut rig = self.shot(character.rig).expect("a character's rig is there").clone();
                        let (mut linked, added) = self.link_into(&mut rig, character.root, shot, &character.name);
                        self.made_of_rig(&rig, character.root, &mut linked);
                        let place = self.shots.iter().position(|of| of.id == character.rig).expect("found above");
                        self.shots[place] = Arc::new(rig);
                        self.characters[at].animations.push(linked);
                        (made.character, made.rig) = (Some(character.id), Some(character.rig));
                        if !added.is_empty() {
                            made.added.push((shot, added));
                        }
                    }
                }
                Ok(made)
            }
        }
    }

    /// The character `id` let go of `shot`: all of it where `shot` is its rig, else that one
    /// animation.
    fn let_go_of(&mut self, id: CharacterId, shot: ShotId, rig: bool) {
        if rig {
            self.characters.retain(|character| character.id != id);
        } else if let Some(character) = self.characters.iter_mut().find(|character| character.id == id) {
            character.animations.retain(|linked| linked.shot != shot);
        }
    }

    /// The animation `shot` linked to `rig`, whose character's node is `root`, by the names of
    /// the nodes of its character called `name`; what it has that the rig has not taken into
    /// the rig. Returns its links, and the names of what was taken.
    fn link_into(&mut self, rig: &mut Shot, root: u64, shot: ShotId, name: &str) -> (Linked, Vec<String>) {
        let found = self.shot(shot).expect("of the character").clone();
        let ours = found.character_named(name).expect("checked by the caller");
        let links = by_name(rig, root, &found, ours);
        let mut back: BTreeMap<u64, u64> = links.iter().map(|(rig, ours)| (*ours, *rig)).collect();
        let before: BTreeSet<u64> = rig.character_nodes(root);
        let mut next = || self.new_id();
        weave(&found, ours, rig, &mut back, Weave::Missing, &mut next);
        let added: Vec<String> = rig.character_nodes(root).difference(&before).filter_map(|id| node_name(rig, *id)).collect();
        let links = back.iter().map(|(ours, rig)| (*rig, *ours)).collect();
        (Linked { shot, links }, added)
    }

    /// The animation `linked` made of `rig`, whose character's node is `root`.
    fn made_of_rig(&mut self, rig: &Shot, root: u64, linked: &mut Linked) {
        let mut shot = self.shot(linked.shot).expect("of the character").clone();
        let mut next = || self.new_id();
        weave(rig, root, &mut shot, &mut linked.links, Weave::Whole, &mut next);
        let at = self.shots.iter().position(|other| other.id == linked.shot).expect("of the character");
        self.shots[at] = Arc::new(shot);
    }

    /// The shots of a storyboard, in the order it plays them, each once.
    fn board_shots(&self, board: StoryboardId) -> Vec<ShotId> {
        let Some(board) = self.storyboard(board) else { return Vec::new() };
        let mut clips = board.clips().to_vec();
        clips.sort_by_key(|clip| clip.start);
        let mut seen = BTreeSet::new();
        clips.into_iter().map(|clip| clip.shot).filter(|shot| seen.insert(*shot)).collect()
    }

    /// After an edit from `was`: where it changed the rig of a character in one of its shots,
    /// that change made in all of them, the rig first. A character one of whose shots is gone
    /// is let go of that shot; one whose rig shot is gone is let go. A shot whose pixels are
    /// not loaded is left as it is, and so is the whole character while one is not.
    pub fn share(&mut self, was: &Project) {
        self.characters.retain(|character| self.shots.iter().any(|shot| shot.id == character.rig));
        let shots: BTreeSet<ShotId> = self.shots.iter().map(|shot| shot.id).collect();
        for character in &mut self.characters {
            character.animations.retain(|linked| shots.contains(&linked.shot));
        }
        for at in 0..self.characters.len() {
            let character = self.characters[at].clone();
            let loaded = character.shots().all(|shot| self.shot(shot).is_some_and(|shot| shot.loaded));
            if !loaded {
                continue;
            }
            // The first of its shots whose rig this edit changed: the rig shot before others.
            let changed = character.shots().find(|id| {
                let (Some(now), Some(then)) = (self.shot(*id), was.shot(*id)) else { return false };
                if std::ptr::eq(now, then) {
                    return false;
                }
                let root = |project: &Project| project.character(character.id).and_then(|character| character.root_in(*id));
                let (Some(root_now), Some(root_then)) = (root(self), root(was).or(root(self))) else { return false };
                rig_part(now, &now.character_nodes(root_now)) != rig_part(then, &then.character_nodes(root_then))
            });
            let Some(source) = changed else { continue };
            let mut character = character;
            let mut rig = self.shot(character.rig).expect("kept above").clone();
            if source != character.rig {
                // Into the rig first, by the links taken back.
                let linked = character.animations.iter_mut().find(|linked| linked.shot == source).expect("one of its shots");
                let mut back: BTreeMap<u64, u64> = linked.links.iter().map(|(rig, ours)| (*ours, *rig)).collect();
                let from = self.shot(source).expect("kept above").clone();
                let Some(from_root) = back.iter().find(|(_, rig)| **rig == character.root).map(|(ours, _)| *ours) else { continue };
                let mut next = || self.new_id();
                weave(&from, from_root, &mut rig, &mut back, Weave::Whole, &mut next);
                linked.links = back.into_iter().map(|(ours, rig)| (rig, ours)).collect();
            }
            for linked in character.animations.iter_mut().filter(|linked| linked.shot != source) {
                let mut shot = self.shot(linked.shot).expect("kept above").clone();
                let mut next = || self.new_id();
                weave(&rig, character.root, &mut shot, &mut linked.links, Weave::Whole, &mut next);
                let place = self.shots.iter().position(|other| other.id == linked.shot).expect("kept above");
                self.shots[place] = Arc::new(shot);
            }
            let place = self.shots.iter().position(|other| other.id == character.rig).expect("kept above");
            self.shots[place] = Arc::new(rig);
            self.characters[at] = character;
        }
    }
}

/// The name of a node of `shot`, for a report.
fn node_name(shot: &Shot, id: u64) -> Option<String> {
    let names = shot.pegs.iter().map(|peg| (peg.id.0, &peg.name)).chain(shot.layers.iter().map(|layer| (layer.id.0, &layer.name)));
    let names = names.chain(shot.deformers.iter().map(|deformer| (deformer.id.0, &deformer.name)));
    let names = names.chain(shot.effects.iter().map(|effect| (effect.id.0, &effect.name)));
    let names = names.chain(shot.composites.iter().map(|composite| (composite.id.0, &composite.name)));
    let names = names.chain(shot.groups.iter().map(|group| (group.id.0, &group.name)));
    let names = names.chain(shot.drivers.iter().map(|driver| (driver.id.0, &driver.name)));
    let names = names.chain(shot.events.iter().map(|event| (event.id.0, &event.name)));
    let mut names = names.chain(shot.controls.iter().map(|control| (control.id.0, &control.name)));
    names.find(|(of, _)| *of == id).map(|(_, name)| name.clone())
}

/// The links of `shot`'s character to `rig`'s, by the names of their nodes, each of the same
/// kind; and of their layers' drawings, by the drawings' names.
fn by_name(rig: &Shot, rig_root: u64, shot: &Shot, root: u64) -> BTreeMap<u64, u64> {
    let (theirs, ours) = (rig.character_nodes(rig_root), shot.character_nodes(root));
    let mut links = BTreeMap::from([(rig_root, root)]);
    macro_rules! link {
        ($list:ident) => {
            for node in rig.$list.iter().filter(|node| theirs.contains(&node.id.0)) {
                if let Some(other) = shot.$list.iter().find(|other| ours.contains(&other.id.0) && other.name == node.name) {
                    links.insert(node.id.0, other.id.0);
                }
            }
        };
    }
    link!(pegs);
    link!(layers);
    link!(deformers);
    link!(effects);
    link!(composites);
    link!(groups);
    link!(drivers);
    link!(events);
    link!(controls);
    for layer in rig.layers.iter().filter(|layer| theirs.contains(&layer.id.0)) {
        let Some(other) = links.get(&layer.id.0).and_then(|id| shot.layer(LayerId(*id))) else { continue };
        for drawing in &layer.drawings {
            if let Some(found) = other.drawings.iter().find(|found| found.name == drawing.name) {
                links.insert(drawing.id.0, found.id.0);
            }
        }
        for variant in &layer.variants {
            let of = other.variants.iter().find(|found| found.skin == variant.skin && found.drawing.name == variant.drawing.name);
            if let Some(found) = of {
                links.insert(variant.drawing.id.0, found.drawing.id.0);
            }
        }
    }
    links
}

#[cfg(test)]
mod tests;
