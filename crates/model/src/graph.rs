//! The node graph of a shot (plan §4.3): how pictures flow from its layers to what is seen.
//! A composite stacks what is connected to it, an effect changes the picture that goes through
//! it (see `effect`), and the display shows one node: a composite, an effect, or a single
//! layer.
//!
//! Pegs are nodes too, joined to what they carry by its `parent` (see `peg`). That is the
//! other kind of connection: a transform goes down it, where a picture goes along these.

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use crate::{ArtLayerKind, CompositeId, EffectId, Layer, LayerId, Shot};

/// A node that makes a picture, which can be connected to a composite or to the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// A layer's drawings, all their art layers as one picture: its flat output.
    Layer(LayerId),
    /// One art layer of a layer's drawings alone, from the output the layer has for it.
    Art(LayerId, ArtLayerKind),
    Composite(CompositeId),
    Effect(EffectId),
    /// A Pose Control (POSES.md §4.23), which makes no picture: wired in, it has a place among
    /// what the composite stacks, which the timeline lists it at.
    Control(crate::PoseControlId),
}

impl Source {
    /// A layer's outputs: its flat one, then one for each of its art layers.
    pub fn outputs(layer: LayerId) -> impl Iterator<Item = Source> {
        std::iter::once(Source::Layer(layer)).chain(ArtLayerKind::ALL.into_iter().map(move |kind| Source::Art(layer, kind)))
    }

    /// The layer it is an output of: its flat one or one of its art layers'.
    pub fn layer(self) -> Option<LayerId> {
        match self {
            Source::Layer(id) | Source::Art(id, _) => Some(id),
            Source::Composite(_) | Source::Effect(_) | Source::Control(_) => None,
        }
    }
}

/// How a composite orders what it stacks (plan §8.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stacking {
    /// *3D:* by depth, among all else that the shot shows. What it stacks stays cards of
    /// their own, so that something from elsewhere can stand between them.
    #[default]
    Depth,
    /// *3D flat:* by depth among themselves, and then one flat card for what is above.
    DepthFlat,
    /// *2D:* by the order of its ports alone, whatever their depths, as one flat card.
    Ports,
}

impl Stacking {
    /// As a command says it.
    pub const NAMES: [(&'static str, Stacking); 3] = [("3d", Stacking::Depth), ("3dFlat", Stacking::DepthFlat), ("2d", Stacking::Ports)];

    fn is_depth(&self) -> bool {
        *self == Stacking::Depth
    }
}

/// Stacks its inputs into one picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Composite {
    pub id: CompositeId,
    pub name: String,
    /// What is connected to it, top first, each at most once.
    pub inputs: Vec<Source>,
    /// The library template the composite is a copy from, if it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// How it orders what it stacks.
    #[serde(default, skip_serializing_if = "Stacking::is_depth")]
    pub stacking: Stacking,
    /// Stacked by its ports ([`Stacking::Ports`]), the last of `inputs` is on top, where
    /// otherwise the first is: in the node view, the right port and not the left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub right_first: bool,
    /// Switched off, it gives nothing: all that comes into it is out of what the shot shows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

impl Composite {
    /// A composite that stacks `inputs`, top first, by depth.
    pub fn new(id: CompositeId, name: &str, inputs: Vec<Source>) -> Self {
        Self { id, name: name.to_string(), inputs, template: None, stacking: Stacking::Depth, right_first: false, off: false }
    }
}

impl Shot {
    pub fn composite(&self, id: CompositeId) -> Option<&Composite> {
        self.composites.iter().find(|c| c.id == id).map(|c| &**c)
    }

    /// The composite that `source` is connected to, straight or through the effects on its
    /// wire: the first, if it is connected to several.
    pub fn composite_of(&self, source: Source) -> Option<&Composite> {
        let tip = self.tip(source);
        self.composites.iter().find(|c| c.inputs.contains(&source) || c.inputs.contains(&tip)).map(|c| &**c)
    }

    /// What is wired into a node that takes pictures: a composite's inputs, an effect's ports.
    /// A layer takes none.
    pub fn inputs_of(&self, source: Source) -> Vec<Source> {
        match source {
            Source::Layer(_) | Source::Art(..) | Source::Control(_) => Vec::new(),
            Source::Composite(id) => self.composite(id).map(|composite| composite.inputs.clone()).unwrap_or_default(),
            // A Receive gets its picture from the Send it names, as if by a wire.
            Source::Effect(id) => self.effect(id).map_or(Vec::new(), |effect| {
                let named = self.sender(effect).map(|send| Source::Effect(send.id));
                effect.inputs.values().copied().chain(named).collect()
            }),
        }
    }

    /// Whether `inner` is `outer` or gives its picture to it, straight or through other nodes.
    /// A node can't be wired into one that it gets its picture from.
    pub fn flows_into(&self, inner: Source, outer: Source) -> bool {
        let (mut seen, mut open) = (HashSet::new(), vec![outer]);
        while let Some(at) = open.pop() {
            if at == inner {
                return true;
            }
            if seen.insert(at) {
                open.extend(self.inputs_of(at));
            }
        }
        false
    }

    /// The composite that a new layer is connected to: the one on display, or else the first.
    pub fn main_composite(&self) -> Option<CompositeId> {
        match self.display {
            Some(Source::Composite(id)) if self.composite(id).is_some() => Some(id),
            _ => self.composites.first().map(|c| c.id),
        }
    }

    /// Whether `inside` is `composite` or feeds it, directly or through other nodes.
    pub fn feeds(&self, inside: CompositeId, composite: CompositeId) -> bool {
        self.flows_into(Source::Composite(inside), Source::Composite(composite))
    }

    /// The layers that are seen, top first: what the display shows, with every composite
    /// opened up into the layers it stacks. A layer that reaches the display by two ways is
    /// listed where it comes first.
    pub fn stack(&self) -> Vec<LayerId> {
        self.stacked().0
    }

    /// Where each Pose Control wired into what the display shows is stacked (POSES.md
    /// §4.23.13): how many of [`Shot::stack`]'s layers are above it.
    pub fn control_ranks(&self) -> Vec<(crate::PoseControlId, usize)> {
        self.stacked().1
    }

    /// The layers that are seen, top first, and where the controls among them are.
    fn stacked(&self) -> (Vec<LayerId>, Vec<(crate::PoseControlId, usize)>) {
        let (mut stack, mut seen, mut controls) = (Vec::new(), HashSet::new(), Vec::new());
        // What is still to list, the next on top.
        let mut open: Vec<Source> = self.display.into_iter().collect();
        while let Some(source) = open.pop() {
            match source {
                Source::Layer(id) | Source::Art(id, _) if self.layer(id).is_some() && !stack.contains(&id) => stack.push(id),
                Source::Layer(_) | Source::Art(..) => {}
                // The top of what it stacks is listed first: its first input, or stacked by its
                // ports with the right on top, its last.
                Source::Composite(id) if seen.insert(source) => {
                    let Some(composite) = self.composite(id) else { continue };
                    match composite.stacking == Stacking::Ports && composite.right_first {
                        true => open.extend(composite.inputs.iter()),
                        false => open.extend(composite.inputs.iter().rev()),
                    }
                }
                // What goes through an effect is seen where the effect is stacked, and what a
                // Send is given where a Receive that reads it is.
                Source::Effect(id) if seen.insert(source) => {
                    let Some(effect) = self.effect(id) else { continue };
                    match effect.kind == crate::RECEIVE {
                        true => open.extend(self.sender(effect).map(|send| Source::Effect(send.id))),
                        false => open.extend(effect.picture()),
                    }
                }
                Source::Control(id) if !controls.iter().any(|(listed, _)| *listed == id) => controls.push((id, stack.len())),
                Source::Composite(_) | Source::Effect(_) | Source::Control(_) => {}
            }
        }
        (stack, controls)
    }

    /// The shot's layers in the order they are listed: those that are seen as the display
    /// stacks them, top first, then the rest.
    pub fn listed(&self) -> Vec<&Layer> {
        let stack = self.stack();
        let mut listed: Vec<&Layer> = stack.iter().filter_map(|id| self.layer(*id)).collect();
        listed.extend(self.layers.iter().map(|layer| &**layer).filter(|layer| !stack.contains(&layer.id)));
        listed
    }

    /// Where a layer is among the inputs of the composite it is connected to, from the top,
    /// and how many inputs that composite has.
    pub fn place(&self, layer: LayerId) -> Option<(usize, usize)> {
        let (composite, tip) = (self.composite_of(Source::Layer(layer))?, self.tip(Source::Layer(layer)));
        Some((composite.inputs.iter().position(|input| *input == Source::Layer(layer) || *input == tip)?, composite.inputs.len()))
    }

    /// The layers and the Pose Controls that `source` shows, however far back: of an effect, what
    /// goes through it, and not what only cuts or colours that.
    fn leaves(&self, source: Source) -> HashSet<Source> {
        let (mut seen, mut open, mut leaves) = (HashSet::new(), vec![source], HashSet::new());
        while let Some(at) = open.pop() {
            match at {
                Source::Layer(id) | Source::Art(id, _) => drop(leaves.insert(Source::Layer(id))),
                Source::Control(_) => drop(leaves.insert(at)),
                Source::Composite(_) if seen.insert(at) => open.extend(self.inputs_of(at)),
                Source::Effect(id) if seen.insert(at) => {
                    let Some(effect) = self.effect(id) else { continue };
                    let sent = self.sender(effect).filter(|_| effect.kind == crate::RECEIVE).map(|send| Source::Effect(send.id));
                    open.extend(sent.or(effect.picture()));
                }
                _ => {}
            }
        }
        leaves
    }

    /// What `nodes`, rows of the timeline, stack once they are put right over the row `target`,
    /// or right under it: the composite that stacks both, with its inputs in their new order.
    /// A peg or a group is all the layers it carries or has in it, which keep their order. No
    /// wire goes from one composite to another: where `target` is stacked in a composite of its
    /// own, they go over or under all of that one. `None` where nothing would change.
    ///
    /// # Errors
    /// Why they can't be put there.
    pub fn restacked(&self, nodes: &BTreeSet<u64>, target: u64, over: bool) -> Result<Option<(CompositeId, Vec<Source>)>, String> {
        let marked = |rows: &BTreeSet<u64>| -> HashSet<Source> {
            self.layers.iter().map(|layer| layer.id).filter(|layer| self.marked_in(rows, *layer)).map(Source::Layer).collect()
        };
        // A Pose Control goes with the peg that carries it.
        let carried = |control: crate::PoseControlId| {
            let peg = self.control(control).and_then(|control| control.places.first()).and_then(|place| place.peg);
            self.ancestors(peg).any(|peg| nodes.contains(&peg.id.0) || self.groups_above(peg.id.0).any(|group| nodes.contains(&group.id.0)))
        };
        let moved = marked(nodes);
        let beside: HashSet<Source> = marked(&BTreeSet::from([target])).difference(&moved).copied().collect();
        if moved.is_empty() || beside.is_empty() {
            return Ok(None);
        }
        // Each composite's inputs with what comes to them, and how much of what moves does.
        let stacks: Vec<(&Composite, Vec<HashSet<Source>>, usize)> = (self.composites.iter())
            .map(|composite| {
                let leaves: Vec<_> = composite.inputs.iter().map(|input| self.leaves(*input)).collect();
                let how_many = moved.iter().filter(|layer| leaves.iter().any(|leaves| leaves.contains(layer))).count();
                (&**composite, leaves, how_many)
            })
            .collect();
        let most = stacks.iter().map(|(.., how_many)| *how_many).max().unwrap_or(0);
        if most == 0 {
            return Err("it is not connected to a composite, so it is neither over nor under another".to_string());
        }
        let mut mixed = false;
        let mut fits: Vec<(usize, CompositeId, Vec<Source>)> = Vec::new();
        for (composite, leaves, _) in stacks.iter().filter(|(.., how_many)| *how_many == most) {
            let goes = |leaves: &HashSet<Source>| {
                leaves.iter().any(|leaf| moved.contains(leaf))
                    || (!leaves.is_empty() && leaves.iter().all(|leaf| matches!(leaf, Source::Control(id) if carried(*id))))
            };
            let is_beside = |leaves: &HashSet<Source>| leaves.iter().any(|leaf| beside.contains(leaf));
            if !leaves.iter().any(is_beside) {
                continue;
            }
            // An input that has other layers in it would take them along.
            if leaves.iter().any(|leaves| goes(leaves) && leaves.iter().any(|leaf| matches!(leaf, Source::Layer(_)) && !moved.contains(leaf))) {
                mixed = true;
                continue;
            }
            let (mut go, mut inputs) = (Vec::new(), Vec::new());
            for (input, leaves) in composite.inputs.iter().zip(leaves) {
                if goes(leaves) { go.push((*input, false)) } else { inputs.push((*input, is_beside(leaves))) }
            }
            // The first input is on top, but where the ports on the right are.
            let upwards = composite.stacking == Stacking::Ports && composite.right_first;
            let place = match over != upwards {
                true => inputs.iter().position(|(_, beside)| *beside),
                false => inputs.iter().rposition(|(_, beside)| *beside).map(|at| at + 1),
            };
            let Some(place) = place else { continue };
            inputs.splice(place..place, go);
            let size = leaves.iter().map(HashSet::len).sum();
            fits.push((size, composite.id, inputs.into_iter().map(|(input, _)| input).collect()));
        }
        // The one furthest in, if both come to several.
        let Some((_, composite, inputs)) = fits.into_iter().min_by_key(|(size, ..)| *size) else {
            return Err(match mixed {
                true => "it is stacked in a composite together with others, which would go along: change the wires in the node view".to_string(),
                false => "no composite stacks both of them: wire them into one in the node view".to_string(),
            });
        };
        Ok(self.composite(composite).filter(|before| before.inputs != inputs).map(|_| (composite, inputs)))
    }

    /// The ids of the shot's nodes: its layers, pegs, composites, deformers, groups, effects,
    /// drivers, events and controls, and its camera.
    pub fn node_ids(&self) -> impl Iterator<Item = u64> {
        let (layers, pegs) = (self.layers.iter().map(|l| l.id.0), self.pegs.iter().map(|p| p.id.0));
        let pegs = pegs.chain(self.drivers.iter().map(|d| d.id.0)).chain(self.events.iter().map(|e| e.id.0)).chain(self.controls.iter().map(|c| c.id.0));
        let groups = self.groups.iter().map(|g| g.id.0).chain(self.effects.iter().map(|e| e.id.0)).chain(self.displays.iter().map(|d| d.id.0));
        layers.chain(pegs).chain(self.composites.iter().map(|c| c.id.0)).chain(self.deformers.iter().map(|d| d.id.0)).chain(groups).chain([self.camera.id.0])
    }

    /// The names of the shot's nodes, of every kind. No two share one.
    pub fn node_names(&self) -> impl Iterator<Item = &str> + Clone {
        let (layers, pegs) = (self.layers.iter().map(|l| l.name.as_str()), self.pegs.iter().map(|p| p.name.as_str()));
        let pegs = pegs
            .chain(self.drivers.iter().map(|d| d.name.as_str()))
            .chain(self.events.iter().map(|e| e.name.as_str()))
            .chain(self.controls.iter().map(|c| c.name.as_str()));
        let groups = self.groups.iter().map(|g| g.name.as_str()).chain(self.effects.iter().map(|e| e.name.as_str()));
        let groups = groups.chain(self.displays.iter().map(|d| d.name.as_str()));
        layers.chain(pegs).chain(self.composites.iter().map(|c| c.name.as_str())).chain(self.deformers.iter().map(|d| d.name.as_str())).chain(groups)
    }

    /// Connect a layer on top of the composite new layers go to, if the shot has one: the end
    /// of its wire, if it has effects on it.
    pub fn connect_on_top(&mut self, layer: LayerId) {
        let (Some(main), tip) = (self.main_composite(), self.tip(Source::Layer(layer))) else { return };
        if let Some(composite) = self.composites.iter_mut().find(|c| c.id == main) {
            std::sync::Arc::make_mut(composite).inputs.insert(0, tip);
        }
    }

    /// Wherever `from` is wired to, wire `to` there instead: in the composites that stack it,
    /// in the effects' ports and on the displays. With `None` it is taken out.
    pub fn rewire(&mut self, from: Source, to: Option<Source>) {
        let Some(to) = to else { return self.disconnect(from) };
        for composite in self.composites.iter_mut().filter(|c| c.inputs.contains(&from)) {
            let composite = std::sync::Arc::make_mut(composite);
            // A composite stacks a node once: if it has the other already, this one only goes.
            match composite.inputs.contains(&to) {
                true => composite.inputs.retain(|input| *input != from),
                false => composite.inputs.iter_mut().filter(|input| **input == from).for_each(|input| *input = to),
            }
        }
        for effect in self.effects.iter_mut().filter(|e| e.inputs.values().any(|input| *input == from)) {
            std::sync::Arc::make_mut(effect).inputs.values_mut().filter(|input| **input == from).for_each(|input| *input = to);
        }
        if self.display == Some(from) {
            self.display = Some(to);
        }
        for display in self.displays.iter_mut().filter(|display| display.shows == Some(from)) {
            display.shows = Some(to);
        }
    }

    /// Wherever `from`'s picture goes on as a picture, wire `to` there instead: as
    /// [`Shot::rewire`], but a matte port of an effect, which takes it to cut or to mask with
    /// and not to change it, keeps its wire from `from`. This is the wire an effect is put on.
    pub fn rewire_picture(&mut self, from: Source, to: Source) {
        // The mattes wired from it, which stay as they are.
        let mattes: Vec<(crate::EffectId, String)> = self
            .effects
            .iter()
            .flat_map(|effect| {
                effect.inputs.iter().filter(|(port, input)| **input == from && port.as_str() != crate::PICTURE).map(|(port, _)| (effect.id, port.clone()))
            })
            .collect();
        self.rewire(from, Some(to));
        for (effect, port) in mattes {
            if let Some(effect) = self.effects.iter_mut().find(|own| own.id == effect) {
                std::sync::Arc::make_mut(effect).inputs.insert(port, from);
            }
        }
    }

    /// Take a node out of every composite, out of every effect's ports and off the displays.
    /// A layer goes with the outputs of its art layers.
    pub fn disconnect(&mut self, source: Source) {
        let gone = |input: &Source| *input == source || matches!((source, *input), (Source::Layer(of), Source::Art(art, _)) if of == art);
        for composite in self.composites.iter_mut().filter(|c| c.inputs.iter().any(gone)) {
            std::sync::Arc::make_mut(composite).inputs.retain(|input| !gone(input));
        }
        for effect in self.effects.iter_mut().filter(|e| e.inputs.values().any(gone)) {
            std::sync::Arc::make_mut(effect).inputs.retain(|_, input| !gone(input));
        }
        if self.display.as_ref().is_some_and(gone) {
            self.display = None;
        }
        for display in self.displays.iter_mut().filter(|display| display.shows.as_ref().is_some_and(gone)) {
            display.shows = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{Project, Role};

    #[test]
    fn rows_are_put_over_and_under_others_in_the_composite_that_stacks_both() {
        let mut project = Project::default();
        let layers: Vec<LayerId> = ["hat", "head", "sky", "sun"].map(|name| project.new_layer(name, Role::Animation).id).to_vec();
        let (character, all) = (CompositeId(project.new_id()), CompositeId(project.new_id()));
        let peg = crate::Peg {
            id: crate::PegId(project.new_id()),
            name: "Sky-P".to_string(),
            parent: None,
            transform: Default::default(),
            animation: Default::default(),
            template: None,
            follows: None,
            inherit: Default::default(),
            matches: Default::default(),
        };
        let shot = Arc::make_mut(&mut project.shots[0]);
        let made = |id: LayerId| Arc::new(crate::Layer { id, ..Project::default().new_layer("x", Role::Animation) });
        shot.layers = layers.iter().map(|id| made(*id)).collect();
        let [hat, head, sky, sun] = [0, 1, 2, 3].map(|i| Source::Layer(layers[i]));
        let inner = Source::Composite(character);
        shot.composites = vec![Arc::new(Composite::new(character, "Character", vec![hat, head])), Arc::new(Composite::new(all, "All", vec![inner, sky, sun]))];
        shot.display = Some(Source::Composite(all));
        let order = |shot: &Shot, nodes: &[usize], target: usize, over: bool| {
            shot.restacked(&nodes.iter().map(|at| layers[*at].0).collect(), layers[target].0, over).map(|order| order.map(|(_, inputs)| inputs))
        };
        assert_eq!(order(shot, &[1], 0, true), Ok(Some(vec![head, hat])));
        assert_eq!(order(shot, &[1], 0, false), Ok(None), "it is there already");
        assert_eq!(order(shot, &[3], 3, true), Ok(None), "nor over itself");
        // Several keep their order; and beside a layer of a composite of its own, they go beside
        // all of that one.
        assert_eq!(order(shot, &[2, 3], 1, true), Ok(Some(vec![sky, sun, inner])));
        assert_eq!(order(shot, &[0, 1], 3, false), Ok(Some(vec![sky, sun, inner])), "both are the whole composite");
        assert!(order(shot, &[0], 2, false).is_err(), "the head would go along");
        // Stacked by ports with the right on top, over is after.
        Arc::make_mut(&mut shot.composites[0]).stacking = Stacking::Ports;
        Arc::make_mut(&mut shot.composites[0]).right_first = true;
        assert_eq!(order(shot, &[0], 1, true), Ok(Some(vec![head, hat])));
        // A peg is what it carries; and a layer goes over the rest of what its own peg does.
        shot.pegs = vec![Arc::new(peg.clone())];
        for at in [2, 3] {
            Arc::make_mut(&mut shot.layers[at]).parent = Some(peg.id);
        }
        let moved = shot.restacked(&BTreeSet::from([peg.id.0]), layers[0].0, true).map(|order| order.map(|(_, inputs)| inputs));
        assert_eq!(moved, Ok(Some(vec![sky, sun, inner])));
        let moved = shot.restacked(&BTreeSet::from([layers[3].0]), peg.id.0, true).map(|order| order.map(|(_, inputs)| inputs));
        assert_eq!(moved, Ok(Some(vec![inner, sun, sky])));
        // One that is wired to nothing is neither over nor under another.
        shot.disconnect(sun);
        assert!(order(shot, &[3], 0, true).is_err());
    }

    #[test]
    fn the_stack_is_what_the_display_shows_with_composites_opened_up() {
        let mut project = Project::default();
        let layers: Vec<LayerId> = ["hat", "head", "sky", "spare"].map(|name| project.new_layer(name, Role::Animation)).map(|l| l.id).to_vec();
        let (character, all) = (CompositeId(project.new_id()), CompositeId(project.new_id()));
        let shot = Arc::make_mut(&mut project.shots[0]);
        let [hat, head, sky, spare] = [0, 1, 2, 3].map(|i| Source::Layer(layers[i]));
        // No layer of these is in the shot yet: nothing of them is seen.
        shot.composites = vec![
            Arc::new(Composite::new(character, "Character", vec![hat, head])),
            Arc::new(Composite::new(all, "All", vec![Source::Composite(character), sky, hat])),
        ];
        shot.display = Some(Source::Composite(all));
        assert_eq!(shot.stack(), []);
        let made = |id: LayerId| Arc::new(crate::Layer { id, ..Project::default().new_layer("x", Role::Animation) });
        shot.layers = layers.iter().map(|id| made(*id)).collect();
        assert_eq!(shot.stack(), [layers[0], layers[1], layers[2]], "the character over the sky; the spare layer is connected to nothing");
        assert_eq!((shot.main_composite(), shot.composite_of(hat).map(|c| c.id)), (Some(all), Some(character)));
        assert!(shot.feeds(character, all) && !shot.feeds(all, character) && shot.feeds(all, all));
        // Stacked by its ports with the right on top, the character lists its head first.
        let character_at = shot.composites.iter().position(|c| c.id == character).unwrap();
        let made_2d = Arc::make_mut(&mut shot.composites[character_at]);
        (made_2d.stacking, made_2d.right_first) = (Stacking::Ports, true);
        assert_eq!(shot.stack(), [layers[1], layers[0], layers[2]]);
        Arc::make_mut(&mut shot.composites[character_at]).right_first = false;
        assert_eq!(shot.stack(), [layers[0], layers[1], layers[2]]);
        // A Receive lists what its Send is given where the Receive is.
        let kind = crate::effect_kind(crate::SEND).unwrap();
        let mut send = crate::Effect::new(crate::EffectId(900), "Spare Out", kind);
        send.inputs.insert(crate::PICTURE.to_string(), spare);
        if let Some(tag) = send.param_mut(crate::TAG) {
            tag.value = crate::Value::Text("Spare Out".to_string());
        }
        let mut receive = crate::Effect::new(crate::EffectId(901), "Spare In", crate::effect_kind(crate::RECEIVE).unwrap());
        if let Some(tag) = receive.param_mut(crate::TAG) {
            tag.value = crate::Value::Text("Spare Out".to_string());
        }
        shot.effects = vec![Arc::new(send), Arc::new(receive)];
        Arc::make_mut(&mut shot.composites[character_at]).inputs.insert(0, Source::Effect(crate::EffectId(901)));
        assert_eq!(shot.stack(), [layers[3], layers[0], layers[1], layers[2]]);
        Arc::make_mut(&mut shot.composites[character_at]).inputs.remove(0);
        shot.effects.clear();

        // The display can show one layer alone, or nothing.
        shot.display = Some(spare);
        assert_eq!(shot.stack(), [layers[3]]);
        shot.display = Some(Source::Composite(all));
        shot.disconnect(Source::Composite(character));
        assert_eq!(shot.stack(), [layers[2], layers[0]]);
        shot.connect_on_top(layers[3]);
        assert_eq!(shot.stack(), [layers[3], layers[2], layers[0]]);
        shot.disconnect(Source::Composite(all));
        assert_eq!((shot.stack(), shot.display), (vec![], None));
        // Bad data: composites in a ring are walked once.
        Arc::make_mut(&mut shot.composites[0]).inputs = vec![Source::Composite(all)];
        Arc::make_mut(&mut shot.composites[1]).inputs = vec![Source::Composite(character), sky];
        shot.display = Some(Source::Composite(all));
        assert_eq!(shot.stack(), [layers[2]]);
    }
}
