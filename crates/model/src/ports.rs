//! The ports of a group (plan §8.6) kept to what is in the group: when nodes go into a group or
//! come out of it, what is wired across its edge goes through a port there, and what is no
//! longer wired across it goes through none.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::{CompositeId, DeformerId, Effect, EffectId, GroupId, LayerId, PICTURE, PORT_IN, PORT_OUT, PegId, Shot, Source, effect_kind, unique_name};

/// What takes a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Taker {
    Composite(CompositeId),
    /// An effect, by one of its ports.
    Effect(EffectId, String),
    /// The shot's displays, which are in no group.
    Displays,
}

/// What is carried by a peg, or reads where one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carried {
    Layer(LayerId),
    Peg(PegId),
    Effect(EffectId),
    Camera,
    /// A deformer's start, end and goal.
    Deformer(DeformerId),
}

/// A wire, by what it goes into and what it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wire {
    Picture(Taker, Source),
    Transform(Carried, PegId),
}

impl Wire {
    /// The node it goes into, by its id: none for a display's or the camera's, which are in no
    /// group.
    fn to(&self) -> Option<u64> {
        match self {
            Wire::Picture(Taker::Composite(id), _) => Some(id.0),
            Wire::Picture(Taker::Effect(id, _), _) | Wire::Transform(Carried::Effect(id), _) => Some(id.0),
            Wire::Transform(Carried::Layer(id), _) => Some(id.0),
            Wire::Transform(Carried::Peg(id), _) => Some(id.0),
            Wire::Transform(Carried::Deformer(id), _) => Some(id.0),
            Wire::Picture(Taker::Displays, _) | Wire::Transform(Carried::Camera, _) => None,
        }
    }

    /// The node it comes from.
    fn from(&self) -> u64 {
        match self {
            Wire::Picture(_, source) => node_of(*source),
            Wire::Transform(_, peg) => peg.0,
        }
    }

    /// A port is made for it where it crosses a group's edge. The camera and the deformers
    /// keep hold of the peg itself.
    fn goes_by_port(&self) -> bool {
        !matches!(self, Wire::Transform(Carried::Camera | Carried::Deformer(_), _))
    }
}

/// The node that makes a picture.
fn node_of(source: Source) -> u64 {
    match source {
        Source::Layer(id) | Source::Art(id, _) => id.0,
        Source::Composite(id) => id.0,
        Source::Effect(id) => id.0,
        Source::Control(id) => id.0,
    }
}

impl Shot {
    /// Every wire that a port can be on.
    fn port_wires(&self) -> Vec<Wire> {
        let mut wires = Vec::new();
        for composite in &self.composites {
            wires.extend(composite.inputs.iter().map(|source| Wire::Picture(Taker::Composite(composite.id), *source)));
        }
        for effect in &self.effects {
            wires.extend(effect.inputs.iter().map(|(port, source)| Wire::Picture(Taker::Effect(effect.id, port.clone()), *source)));
            wires.extend(effect.parent.map(|peg| Wire::Transform(Carried::Effect(effect.id), peg)));
        }
        let shown = self.display.iter().chain(self.displays.iter().filter_map(|display| display.shows.as_ref()));
        wires.extend(shown.map(|source| Wire::Picture(Taker::Displays, *source)));
        wires.extend(self.pegs.iter().filter_map(|peg| Some(Wire::Transform(Carried::Peg(peg.id), peg.parent?))));
        wires.extend(self.layers.iter().filter_map(|layer| Some(Wire::Transform(Carried::Layer(layer.id), layer.parent?))));
        wires.extend(self.camera.parent.map(|peg| Wire::Transform(Carried::Camera, peg)));
        for chain in &self.deformers {
            let pegs = [chain.start_peg, chain.end_peg, chain.ik.as_ref().and_then(|ik| ik.peg)];
            wires.extend(pegs.into_iter().flatten().map(|peg| Wire::Transform(Carried::Deformer(chain.id), peg)));
        }
        wires
    }

    /// Take a wire from another picture than it comes from now.
    fn take_picture(&mut self, taker: &Taker, from: Source, to: Option<Source>) {
        match taker {
            Taker::Composite(id) => {
                let Some(composite) = self.composites.iter_mut().find(|composite| composite.id == *id).map(Arc::make_mut) else { return };
                // A composite stacks a node once.
                match to.filter(|to| !composite.inputs.contains(to)) {
                    Some(to) => composite.inputs.iter_mut().filter(|input| **input == from).for_each(|input| *input = to),
                    None => composite.inputs.retain(|input| *input != from),
                }
            }
            Taker::Effect(id, port) => {
                let Some(effect) = self.effect_mut(*id) else { return };
                match to {
                    Some(to) => drop(effect.inputs.insert(port.clone(), to)),
                    None => drop(effect.inputs.remove(port)),
                }
            }
            Taker::Displays => {
                if self.display == Some(from) {
                    self.display = to;
                }
                for display in self.displays.iter_mut().filter(|display| display.shows == Some(from)) {
                    display.shows = to;
                }
            }
        }
    }

    /// Have something carried by another peg, or port, than it is now.
    fn take_peg(&mut self, carried: Carried, from: PegId, to: Option<PegId>) {
        match carried {
            Carried::Layer(id) => {
                if let Some(layer) = self.layers.iter_mut().find(|layer| layer.id == id) {
                    Arc::make_mut(layer).parent = to;
                }
            }
            Carried::Peg(id) => {
                if let Some(peg) = self.pegs.iter_mut().find(|peg| peg.id == id) {
                    Arc::make_mut(peg).parent = to;
                }
            }
            Carried::Effect(id) => {
                if let Some(effect) = self.effect_mut(id) {
                    effect.parent = to;
                }
            }
            Carried::Camera => self.camera.parent = to,
            Carried::Deformer(id) => {
                let Some(chain) = self.deformer_mut(id) else { return };
                if let Some(ik) = chain.ik.as_mut().filter(|ik| ik.peg == Some(from)) {
                    ik.peg = to;
                }
                if chain.start_peg == Some(from) {
                    chain.start_peg = to;
                    chain.start_bind = chain.start_bind.filter(|_| to.is_some());
                }
                if chain.end_peg == Some(from) {
                    chain.end_peg = to;
                }
            }
        }
    }

    /// Take a port away: it comes off its wire, which is joined again behind it, and is no more.
    pub(crate) fn remove_port(&mut self, port: EffectId) {
        self.take_off(port);
        self.effects.retain(|effect| effect.id != port);
        self.places.remove(&port.0);
        self.colours.remove(&port.0);
        for group in self.groups.iter_mut().filter(|group| group.members.contains(&port.0)) {
            Arc::make_mut(group).members.remove(&port.0);
        }
    }

    /// The ports of `groups` that something takes a picture or a transform from.
    fn ports_in_use(&self, groups: &BTreeSet<GroupId>) -> BTreeSet<u64> {
        let mut used: BTreeSet<u64> = self.port_wires().iter().map(Wire::from).collect();
        used.extend(self.drivers.iter().flat_map(|driver| driver.inputs.iter()).filter_map(|input| input.peg).map(|peg| peg.0));
        used.extend(self.events.iter().filter_map(|event| event.peg).map(|peg| peg.0));
        used.extend(self.controls.iter().flat_map(|control| control.places.iter()).filter_map(|place| place.peg).map(|peg| peg.0));
        let of = groups.iter().filter_map(|group| self.group(*group)).flat_map(|group| group.members.iter().copied());
        of.filter(|node| self.is_port(*node) && used.contains(node)).collect()
    }

    /// Put each of the nodes `to` names into the group it gives, or into none, out of the one
    /// it is in; and see to the ports of every group whose edge one of them crossed, so that
    /// what the shot shows stays as it was:
    ///
    /// - a wire between a node that went and one that is now on the same side goes straight to
    ///   it, where it went through a port;
    /// - a wire of a node that went that is now across the edge goes through a port, one that
    ///   is there with the same thing in it or a new one;
    /// - a port that this leaves with nothing taken from it is gone.
    ///
    /// Wires that none of the nodes have are left as they are, with a port or without. `new_id`
    /// gives the new ports their ids. Returns the ports made.
    pub fn regroup(&mut self, to: &BTreeMap<u64, Option<GroupId>>, mut new_id: impl FnMut() -> u64) -> Vec<u64> {
        let to: BTreeMap<u64, Option<GroupId>> =
            to.iter().map(|(node, group)| (*node, *group)).filter(|(node, group)| self.group_of(*node).map(|own| own.id) != *group).collect();
        // All that goes, with what is in the groups that do.
        let mut touched: BTreeSet<u64> = to.keys().flat_map(|node| self.group_nodes(GroupId(*node)).into_iter().chain([*node])).collect();
        let mut crossed: BTreeSet<GroupId> = to.keys().flat_map(|node| self.groups_above(*node).map(|group| group.id)).collect();
        for (_, group) in to.iter().filter_map(|(node, group)| Some((node, (*group)?))) {
            crossed.insert(group);
            crossed.extend(self.groups_above(group.0).map(|group| group.id));
        }
        let used = self.ports_in_use(&crossed);
        for (node, group) in &to {
            for own in self.groups.iter_mut().filter(|own| own.members.contains(node)) {
                Arc::make_mut(own).members.remove(node);
            }
            self.add_to_group(*group, *node);
        }
        let mut within: BTreeMap<GroupId, BTreeSet<u64>> = crossed.iter().map(|group| (*group, self.group_nodes(*group))).collect();

        // Straight, where a port is no longer between. One wire at a time, as the wire behind
        // it may go through a port of a group further out. Each time a wire goes by one port
        // fewer; the limit only keeps bad data from looping.
        for _ in 0..=self.port_wires().len() * (self.effects.len() + 1) {
            let passes = |wire: &Wire| -> Option<Wire> {
                let port = self.effect(EffectId(wire.from())).filter(|port| port.kind == PORT_IN || port.kind == PORT_OUT)?;
                let inside = within.get(&self.group_of(port.id.0)?.id)?;
                let behind = match wire {
                    Wire::Picture(taker, _) => Wire::Picture(taker.clone(), port.picture()?),
                    Wire::Transform(carried, _) => Wire::Transform(*carried, port.parent?),
                };
                if !touched.contains(&behind.from()) && !wire.to().is_some_and(|to| touched.contains(&to)) {
                    return None;
                }
                let (to, from) = (wire.to().is_some_and(|to| inside.contains(&to)), inside.contains(&behind.from()));
                let right = if port.kind == PORT_IN { (true, false) } else { (false, true) };
                ((to, from) != right).then_some(behind)
            };
            let Some((wire, behind)) = self.port_wires().into_iter().find_map(|wire| Some((passes(&wire)?, wire))).map(|(behind, wire)| (wire, behind)) else {
                break;
            };
            match (wire, behind) {
                (Wire::Picture(taker, from), Wire::Picture(_, to)) => self.take_picture(&taker, from, Some(to)),
                (Wire::Transform(carried, from), Wire::Transform(_, to)) => self.take_peg(carried, from, Some(to)),
                _ => break,
            }
        }

        // By a port, where an edge is now between: the innermost groups first, so that a wire
        // out of a group in a group goes by a port of each.
        let mut groups: Vec<GroupId> = crossed.iter().copied().collect();
        groups.sort_by_key(|group| std::cmp::Reverse(self.groups_above(group.0).count()));
        let mut made = Vec::new();
        for group in &groups {
            for wire in self.port_wires() {
                let (from, inside) = (wire.from(), &within[group]);
                let own = |node: u64| self.is_port(node) && self.group_of(node).is_some_and(|of| of.id == *group);
                let (from_in, to_in) = (inside.contains(&from), wire.to().is_some_and(|to| inside.contains(&to)));
                let of_one = touched.contains(&from) || wire.to().is_some_and(|to| touched.contains(&to));
                if from_in == to_in || !of_one || !wire.goes_by_port() || own(from) || wire.to().is_some_and(own) {
                    continue;
                }
                let kind = if from_in { PORT_OUT } else { PORT_IN };
                let same = |port: &Effect| match &wire {
                    Wire::Picture(_, source) => port.picture() == Some(*source) && port.parent.is_none(),
                    Wire::Transform(_, peg) => port.parent == Some(*peg) && port.picture().is_none(),
                };
                let found = self.effects.iter().find(|port| port.kind == kind && own(port.id.0) && same(port)).map(|port| port.id);
                let port = match (found, effect_kind(kind)) {
                    (Some(port), _) => port,
                    (None, None) => continue,
                    (None, Some(described)) => {
                        let id = EffectId(new_id());
                        let mut port = Effect::new(id, &unique_name(described.title, self.node_names()), described);
                        match &wire {
                            Wire::Picture(_, source) => drop(port.inputs.insert(PICTURE.to_string(), *source)),
                            Wire::Transform(_, peg) => port.parent = Some(*peg),
                        }
                        self.effects.push(Arc::new(port));
                        self.add_to_group(Some(*group), id.0);
                        // It is in the groups round this one too.
                        for (round, nodes) in &mut within {
                            if round == group || nodes.contains(&group.0) {
                                nodes.insert(id.0);
                            }
                        }
                        made.push(id.0);
                        id
                    }
                };
                touched.insert(port.0);
                match wire {
                    Wire::Picture(taker, from) => self.take_picture(&taker, from, Some(Source::Effect(port))),
                    Wire::Transform(carried, from) => self.take_peg(carried, from, Some(PegId(port.0))),
                }
            }
        }

        // And the ports that nothing is taken from any more. One that was not in use before is
        // the user's, waiting for its wire, unless what is wired into it changed sides.
        loop {
            let now = self.ports_in_use(&crossed);
            let idle = groups.iter().filter_map(|group| Some((group, self.group(*group)?))).find_map(|(id, group)| {
                let idle = |node: &&u64| {
                    let Some(port) = self.effect(EffectId(**node)).filter(|port| self.is_port(port.id.0) && !now.contains(&port.id.0)) else { return false };
                    let behind = port.picture().map(node_of).or(port.parent.map(|peg| peg.0));
                    let wrong = behind.is_some_and(|behind| within[id].contains(&behind) == (port.kind == PORT_IN));
                    used.contains(&port.id.0) || made.contains(&port.id.0) || wrong
                };
                group.members.iter().find(idle).copied()
            });
            let Some(idle) = idle else { break };
            self.remove_port(EffectId(idle));
            made.retain(|port| *port != idle);
        }
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Composite, Group, Peg, Project, Role};

    /// What a wire comes from past every port it goes through.
    fn behind(shot: &Shot, wire: &Wire) -> (Option<u64>, Option<Source>, Option<PegId>) {
        let port = |node: u64| shot.effect(EffectId(node)).filter(|_| shot.is_port(node));
        match wire {
            Wire::Picture(_, source) => {
                let mut at = Some(*source);
                while let Some(through) = at.and_then(|source| port(node_of(source))) {
                    at = through.picture();
                }
                (wire.to(), at, None)
            }
            Wire::Transform(_, peg) => {
                let mut at = Some(*peg);
                while let Some(through) = at.and_then(|peg| port(peg.0)) {
                    at = through.parent;
                }
                (wire.to(), None, at)
            }
        }
    }

    /// The wires as they are with no ports, in order: what a regrouping leaves as it was.
    fn plain(shot: &Shot) -> Vec<String> {
        let wires = shot.port_wires().into_iter().filter(|wire| !wire.to().is_some_and(|to| shot.is_port(to)));
        wires.map(|wire| format!("{:?}", behind(shot, &wire))).collect()
    }

    /// Each wire goes through one port at each edge it crosses and through none elsewhere, and
    /// each port has something taken from it.
    fn right(shot: &Shot) -> Result<(), String> {
        let above = |node: u64| shot.groups_above(node).map(|group| group.id).collect::<BTreeSet<_>>();
        let inner = |node: u64| shot.group_of(node).map(|group| group.id);
        for wire in shot.port_wires() {
            let kind = |node: u64| shot.effect(EffectId(node)).filter(|_| shot.is_port(node)).map(|port| port.kind.as_str());
            // Where the wire leaves from and arrives, a port being on its group's edge: its
            // out side is round the group, its in side in it.
            let round = |node: u64| above(node).into_iter().filter(|group| Some(*group) != inner(node)).collect::<BTreeSet<_>>();
            let from = if kind(wire.from()) == Some(PORT_OUT) { round(wire.from()) } else { above(wire.from()) };
            let to = wire.to().map_or(BTreeSet::new(), |to| if kind(to) == Some(PORT_IN) { round(to) } else { above(to) });
            if from != to {
                return Err(format!("{wire:?} crosses an edge: {from:?} {to:?}"));
            }
        }
        let used: BTreeSet<u64> = shot.port_wires().iter().map(Wire::from).collect();
        match shot.effects.iter().find(|port| shot.is_port(port.id.0) && !used.contains(&port.id.0)) {
            Some(idle) => Err(format!("{idle:?} is idle")),
            None => Ok(()),
        }
    }

    #[test]
    fn nodes_put_in_and_out_of_groups_keep_their_wires_through_ports_where_they_cross() {
        let mut project = Project::default();
        let mut next = 10_000;
        let mut id = || {
            next += 1;
            next
        };
        // Six layers under a tree of pegs, two composites stacked in the main one, and four
        // groups, the second in the first.
        let layers: Vec<crate::Layer> = (0..5).map(|at| project.new_layer(&format!("L{at}"), Role::Animation)).collect();
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.layers.extend(layers.into_iter().map(Arc::new));
        let pegs: Vec<u64> = (0..4).map(|_| id()).collect();
        for (at, peg) in pegs.iter().enumerate() {
            let parent = [None, Some(0), Some(1), Some(0)][at].map(|up: usize| PegId(pegs[up]));
            shot.pegs.push(Arc::new(Peg {
                id: PegId(*peg),
                name: format!("P{at}"),
                parent,
                transform: Default::default(),
                animation: Default::default(),
                template: None,
                follows: None,
                inherit: Default::default(),
                matches: Default::default(),
            }));
        }
        let ids: Vec<LayerId> = shot.layers.iter().map(|layer| layer.id).collect();
        for (at, layer) in shot.layers.iter_mut().enumerate() {
            Arc::make_mut(layer).parent = [Some(0), Some(1), Some(1), Some(2), Some(3), None][at].map(|peg: usize| PegId(pegs[peg]));
        }
        let (one, two) = (CompositeId(id()), CompositeId(id()));
        shot.composites.push(Arc::new(Composite::new(one, "One", vec![Source::Layer(ids[0]), Source::Layer(ids[1])])));
        shot.composites.push(Arc::new(Composite::new(two, "Two", vec![Source::Layer(ids[2]), Source::Composite(one), Source::Layer(ids[3])])));
        Arc::make_mut(&mut shot.composites[0]).inputs = vec![Source::Composite(two), Source::Layer(ids[4]), Source::Layer(ids[5]), Source::Layer(ids[1])];
        let groups: Vec<GroupId> = (0..4).map(|_| GroupId(id())).collect();
        for (at, group) in groups.iter().enumerate() {
            let members = if at == 0 { [groups[1].0].into() } else { BTreeSet::new() };
            let name = format!("G{at}");
            shot.groups.push(Arc::new(Group { id: *group, name, members, folded: false, rows_folded: false, board: false, template: None }));
        }
        let was = plain(shot);
        right(shot).expect("nothing is in a group yet");
        // Nodes moved about, one to three at a time and now and then a group, by a fixed run of
        // numbers: after each the shot is wired as it was, and its ports are right.
        let nodes: Vec<u64> = ids.iter().map(|layer| layer.0).chain(pegs.iter().copied()).chain([one.0, two.0, groups[1].0, groups[2].0]).collect();
        let mut seed = 7u64;
        let mut roll = |of: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % of
        };
        for step in 0..3000 {
            let into = [None, Some(groups[0]), Some(groups[1]), Some(groups[2]), Some(groups[3])][roll(5)];
            let mut to = BTreeMap::new();
            for _ in 0..=roll(3) {
                let node = nodes[roll(nodes.len())];
                // Not a group into itself or into what is in it.
                if into.is_none_or(|into| into.0 != node && !shot.group_nodes(GroupId(node)).contains(&into.0)) {
                    to.insert(node, into);
                }
            }
            // As the commands have it, a node that goes with its group stays in it.
            let with_it = |node: &u64| shot.groups_above(*node).any(|group| to.contains_key(&group.id.0));
            let to: BTreeMap<u64, Option<GroupId>> = to.iter().filter(|(node, _)| !with_it(node)).map(|(node, group)| (*node, *group)).collect();
            let before = shot.clone();
            shot.regroup(&to, &mut id);
            assert_eq!(plain(shot), was, "step {step}: {to:?}");
            if let Err(wrong) = right(shot) {
                panic!("step {step}: {to:?}: {wrong}\n{:?}\n{:?}", before.groups, shot.groups);
            }
            for (node, group) in &to {
                assert_eq!(shot.group_of(*node).map(|own| own.id), *group);
            }
        }
        // All out again: there are no ports left.
        let out = nodes.iter().map(|node| (*node, None)).collect();
        shot.regroup(&out, &mut id);
        assert_eq!((plain(shot), shot.effects.len()), (was, 0));
    }
}
