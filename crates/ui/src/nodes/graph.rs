//! The graph as one frame of the view has it: where each box and each open group's frame is, what
//! lies over what, and what is under the pointer.

use std::collections::{BTreeSet, HashMap};

use egui::{Align2, Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use iskra_model::{ArtLayerKind, EffectId, GroupId, Node, PegId, Shot};

use super::{Below, DOWN, Drag, Item, LAP, NodeView, ROOM, ROOM_ABOVE, SIZE, TAB, is_off, item_of, join, new_port, node_colour};
use crate::theme::Theme;
use crate::timeline::Action;

/// The graph of a shot as it lies in the view on the frame that is being drawn.
pub(super) struct Graph<'a> {
    pub shot: &'a Shot,
    /// The layer or the peg that is selected, and the nodes that are picked together.
    pub selected: Option<Node>,
    pub picked: &'a BTreeSet<u64>,
    /// The frame that is showing.
    pub frame: u32,
    pub response: &'a egui::Response,
    pub painter: &'a egui::Painter,
    pub theme: Theme,
    /// Where the graph's origin is in the window, and points per unit of it.
    pub origin: Pos2,
    pub zoom: f32,
    /// Where each node is, in the graph's units.
    pub places: HashMap<Item, Pos2>,
    /// What is dragged, by its keys, and with Alt held how far it has come: the frames of the
    /// groups it is in then stay where they were, so that it can be taken over their edges.
    pub moving: BTreeSet<u64>,
    pub taken: Option<Vec2>,
    /// Where each box is drawn, the topmost last.
    pub boxes: Vec<(Item, Rect)>,
    /// The ports on the open groups' frames, and the number each has there: 1, 2, 3 from the
    /// left, in and out apart.
    pub tabs: HashMap<Item, Rect>,
    pub numbers: HashMap<Item, usize>,
    /// The frames of the open groups, the widest first.
    pub frames: Vec<(GroupId, Rect)>,
    /// The innermost open group of every node that is in one, with how many nodes it has.
    owner: HashMap<u64, (usize, GroupId)>,
    /// The place of each open group in the stack, from 1: what is in no group is on 0.
    pub ranks: HashMap<GroupId, usize>,
    /// The group that what is dragged with Alt is over, if that is another than it is in: the
    /// open one whose frame is the uppermost there, or a folded one by its box; or `Some(None)`
    /// for none. Let go there, it crosses the edges between.
    pub crossing: Option<Option<GroupId>>,
}

impl NodeView {
    /// Lay out the graph for this frame, where [`NodeView::navigate`] left the view.
    pub(super) fn graph<'a>(
        &mut self,
        ui: &egui::Ui,
        response: &'a egui::Response,
        painter: &'a egui::Painter,
        shot: &'a Shot,
        selected: Option<Node>,
        picked: &'a BTreeSet<u64>,
        frame: u32,
    ) -> Graph<'a> {
        let theme = Theme::of(&response.ctx);
        let (origin, zoom) = (response.rect.center() + self.pan, self.zoom);
        self.drawn = Some((response.rect, origin));
        let mut graph = Graph {
            shot,
            selected,
            picked,
            frame,
            response,
            painter,
            theme,
            origin,
            zoom,
            places: HashMap::new(),
            moving: BTreeSet::new(),
            taken: None,
            boxes: Vec::new(),
            tabs: HashMap::new(),
            numbers: HashMap::new(),
            frames: Vec::new(),
            owner: HashMap::new(),
            ranks: HashMap::new(),
            crossing: None,
        };
        self.place_nodes(ui, &mut graph);
        graph.lay_boxes();
        graph.frame_groups();
        graph.stack_groups(&self.stack);
        graph.crossing = graph.crossed_to(self.drag.as_ref());
        graph
    }
}

impl Graph<'_> {
    /// The box of every node that is seen.
    fn lay_boxes(&mut self) {
        let (shot, zoom) = (self.shot, self.zoom);
        self.boxes = {
            // The display last, then composites, pegs, layers and bones: the order they are drawn in.
            let composites = shot.composites.iter().map(|c| Item::Composite(c.id));
            let all = composites.chain(shot.pegs.iter().map(|p| Item::Peg(p.id))).chain(shot.layers.iter().map(|l| Item::Layer(l.id)));
            let all = all.chain(shot.deformers.iter().map(|d| Item::Deformer(d.id))).chain(shot.effects.iter().map(|e| Item::Effect(e.id)));
            // What is in a folded group is put away, and the group is a box in its place.
            let folded = shot.groups.iter().filter(|group| group.folded).map(|group| Item::Group(group.id));
            let all = all.chain(folded).filter(|item| shot.folded_into(item.key(shot)).is_none());
            let placed = |item: Item| Some((item, Rect::from_center_size(self.on_screen(*self.places.get(&item)?), SIZE * zoom)));
            let displays = std::iter::once(shot.main_display()).chain(shot.displays.iter().map(|display| display.id)).map(Item::Display);
            // A driver is put away with the peg it drives.
            let drivers = shot.drivers.iter().filter(|driver| shot.folded_into(driver.drives.0).is_none()).map(|driver| Item::Driver(driver.id));
            // An event is put away with the group it is in, or the peg it is on.
            let events = shot
                .events
                .iter()
                .filter(|event| shot.folded_into(event.id.0).is_none() && event.peg.is_none_or(|peg| shot.folded_into(peg.0).is_none()))
                .map(|event| Item::Event(event.id));
            // A control is put away with the group it is in, or the peg that carries it.
            let carrier = |control: &iskra_model::PoseControl| control.places.first().and_then(|place| place.peg);
            let controls = shot
                .controls
                .iter()
                .filter(|control| shot.folded_into(control.id.0).is_none() && carrier(control).is_none_or(|peg| shot.folded_into(peg.0).is_none()))
                .map(|control| Item::Control(control.id));
            let drivers = drivers.chain(events).chain(controls);
            all.chain(drivers).chain([Item::Camera]).chain(displays).filter_map(placed).collect()
        };
    }

    /// The frames of the open groups that are seen, the widest first so that a group in a
    /// group is drawn over it: round the boxes of what is in each, with room for its name.
    /// A group's own ports are not in its frame but on it (plan §8.6): the ports in along
    /// the top edge and the ports out along the bottom, in the order they were put in
    /// from the left. Each is a small box that laps over the edge.
    fn frame_groups(&mut self) {
        let (shot, zoom, taken) = (self.shot, self.zoom, self.taken);
        let Graph { places, boxes, moving, tabs, numbers, frames, .. } = self;
        let mut open: Vec<&iskra_model::Group> = shot.groups.iter().map(|group| &**group).filter(|group| !group.folded).collect();
        open.retain(|group| shot.folded_into(group.id.0).is_none());
        // The innermost first, so that a group round another has room for the inner one's ports.
        open.sort_by_key(|group| shot.group_nodes(group.id).len());
        let ports_of = |group: &iskra_model::Group, kind: &str| -> Vec<Item> {
            let port = |node: &u64| {
                let port = shot.effect(EffectId(*node)).filter(|effect| effect.kind == kind)?;
                Some((places.get(&Item::Effect(port.id)).map_or(0.0, |at| at.x), port.id))
            };
            let mut ports: Vec<(f32, EffectId)> = group.members.iter().filter_map(port).collect();
            ports.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            ports.into_iter().map(|(_, id)| Item::Effect(id)).collect()
        };
        // The room each frame takes with its ports.
        let mut rooms: Vec<(GroupId, Rect)> = Vec::new();
        for group in open {
            let nodes = shot.group_nodes(group.id);
            let (ins, outs) = (ports_of(group, iskra_model::PORT_IN), ports_of(group, iskra_model::PORT_OUT));
            let own = |item: &Item| ins.contains(item) || outs.contains(item);
            let within = boxes.iter().filter(|(item, _)| nodes.contains(&item.key(shot)) && !matches!(item, Item::Display(_)) && !own(item));
            let within = within.map(|(item, rect)| (item.key(shot), *rect));
            let inner = rooms.iter().filter(|(inner, _)| nodes.contains(&inner.0)).map(|(inner, room)| (inner.0, *room));
            // What is taken away with Alt is framed where it was, but by a group taken with it.
            let rest = |(node, at): (u64, Rect)| match taken.filter(|_| moving.contains(&node) && !moving.contains(&group.id.0)) {
                Some(by) => at.translate(-by),
                None => at,
            };
            let Some(around) = within.chain(inner).map(rest).reduce(|all, rect| all.union(rect)) else { continue };
            let mut frame = Rect::from_min_max(around.min - vec2(ROOM.x, ROOM_ABOVE) * zoom, around.max + ROOM * zoom);
            // Wide enough for its ports side by side.
            let needed = (ins.len().max(outs.len()) as f32 * (TAB.x + 8.0) + 8.0) * zoom;
            if frame.width() < needed {
                frame = frame.expand2(vec2((needed - frame.width()) / 2.0, 0.0));
            }
            let mut room = frame;
            for (ports, top) in [(ins, true), (outs, false)] {
                let count = ports.len();
                for (index, port) in ports.into_iter().enumerate() {
                    let x = frame.left() + frame.width() * (index as f32 + 0.5) / count as f32;
                    let off = (TAB.y / 2.0 - LAP) * zoom;
                    let tab = Rect::from_center_size(pos2(x, if top { frame.top() - off } else { frame.bottom() + off }), TAB * zoom);
                    if let Some(drawn) = boxes.iter_mut().find(|(item, _)| *item == port) {
                        (drawn.1, room) = (tab, room.union(tab));
                        tabs.insert(port, tab);
                        numbers.insert(port, index + 1);
                    }
                }
            }
            frames.push((group.id, frame));
            rooms.push((group.id, room));
        }
        frames.sort_by(|a, b| b.1.area().total_cmp(&a.1.area()));
    }

    /// The name of an open group on its frame.
    pub(super) fn title(&self, frame: Rect) -> Rect {
        // The strip along the top, all of its width: below where the ports lap over it.
        let zoom = self.zoom;
        Rect::from_min_size(frame.min + vec2(6.0, LAP + 1.0) * zoom, vec2(frame.width() - 12.0 * zoom, 18.0 * zoom))
    }

    /// Each open group is a layer of its own, over what is in no group, layer 0: its frame,
    /// which is on the ground's colour and hides what is under it, then what is in it and
    /// in none of its open groups, then each of those groups the same way, over it. Groups
    /// side by side are stacked as they were last taken hold of, the last on top
    /// (`NodeView::stack`), and those not yet taken hold of the larger under the smaller.
    /// Worked out once a frame: the innermost open group of every node, and each group's
    /// place in the stack.
    fn stack_groups(&mut self, stack: &[GroupId]) {
        let shot = self.shot;
        let Graph { frames, owner, ranks, .. } = self;
        for (group, _) in frames.iter() {
            let nodes = shot.group_nodes(*group);
            for key in &nodes {
                let held = owner.entry(*key).or_insert((nodes.len(), *group));
                if nodes.len() < held.0 {
                    *held = (nodes.len(), *group);
                }
            }
        }
        let parent_of = |group: GroupId| owner.get(&group.0).map(|(_, parent)| *parent);
        let raised = |group: GroupId| stack.iter().position(|other| *other == group).map_or(0, |at| at + 1);
        let children = |of: Option<GroupId>| {
            let mut inside: Vec<(usize, GroupId)> =
                frames.iter().enumerate().filter(|(_, (group, _))| parent_of(*group) == of).map(|(at, (group, _))| (at, *group)).collect();
            inside.sort_by_key(|(at, group)| (raised(*group), *at));
            inside.into_iter().map(|(_, group)| group).rev().collect::<Vec<_>>()
        };
        let mut next = children(None);
        while let Some(group) = next.pop() {
            ranks.insert(group, ranks.len() + 1);
            next.extend(children(Some(group)));
        }
        let mut boxes = std::mem::take(&mut self.boxes);
        boxes.sort_by_key(|(item, _)| self.layer(*item));
        self.boxes = boxes;
    }

    /// The place of an open group in the stack.
    pub(super) fn rank(&self, group: GroupId) -> usize {
        self.ranks.get(&group).copied().unwrap_or(0)
    }

    /// How deep in the stack of open groups a box is drawn: 0 is under all their frames.
    pub(super) fn layer(&self, item: Item) -> usize {
        match item {
            Item::Display(_) => 0,
            // Over every frame, while it is taken over their edges.
            _ if self.taken.is_some() && self.moving.contains(&item.key(self.shot)) => self.ranks.len(),
            _ => self.owner.get(&item.key(self.shot)).map_or(0, |(_, group)| self.rank(*group)),
        }
    }

    /// The group that what is dragged would cross into, let go now: see [`Graph::crossing`].
    fn crossed_to(&self, drag: Option<&Drag>) -> Option<Option<GroupId>> {
        let shot = self.shot;
        match (drag, self.taken, self.response.ctx.input(|i| i.pointer.interact_pos())) {
            (Some(Drag::Node(item, _)), Some(_), Some(pos)) if self.response.rect.contains(pos) => {
                let stays = |group: &GroupId| !self.moving.contains(&group.0);
                let open = self
                    .frames
                    .iter()
                    .filter(|(group, frame)| stays(group) && frame.contains(pos))
                    .map(|(group, _)| *group)
                    .max_by_key(|group| self.rank(*group));
                let deep = open.map_or(0, |group| self.rank(group));
                let folded = self.boxes.iter().rev().find_map(|(other, at)| match other {
                    Item::Group(group) if stays(group) && at.contains(pos) && self.layer(*other) >= deep => Some(*group),
                    _ => None,
                });
                let over = folded.or(open);
                (shot.group_of(item.key(shot)).map(|group| group.id) != over).then_some(over)
            }
            _ => None,
        }
    }

    pub(super) fn on_screen(&self, at: Pos2) -> Pos2 {
        self.origin + at.to_vec2() * self.zoom
    }

    /// Where a node that is added at `pos` of the window goes, in the graph.
    pub(super) fn here(&self, pos: Option<Pos2>) -> Option<[f64; 2]> {
        pos.map(|pos| (pos - self.origin) / self.zoom).map(|at| [f64::from(at.x), f64::from(at.y)])
    }

    /// And the group it goes into: the open one whose frame it is added over, the innermost.
    pub(super) fn group_at(&self, pos: Option<Pos2>) -> Option<u64> {
        self.frames.iter().rev().find(|(_, frame)| pos.is_some_and(|pos| frame.contains(pos))).map(|(group, _)| group.0)
    }

    pub(super) fn rect_of(&self, item: Item) -> Option<Rect> {
        self.boxes.iter().find(|(other, _)| *other == item).map(|(_, rect)| *rect)
    }

    /// On an open group's frame, what is drawn under it is out of reach: a box, a port or a
    /// wire there is not taken, cut, gone onto nor let go on. What is on `layer` is under
    /// the frames of the layers over it.
    pub(super) fn covered(&self, pos: Pos2, layer: usize) -> bool {
        self.frames.iter().any(|(group, frame)| self.rank(*group) > layer && frame.contains(pos))
    }

    /// Where to take what is drawn at `rect` from: nowhere while the pointer is on a frame
    /// over it, unless it is being dragged already.
    pub(super) fn reach(&self, rect: Rect, id: egui::Id, layer: usize) -> Rect {
        let ctx = &self.response.ctx;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        match pointer.is_some_and(|pos| self.covered(pos, layer)) && !ctx.is_being_dragged(id) {
            true => Rect::from_min_size(rect.min, Vec2::ZERO),
            false => rect,
        }
    }

    /// The box at `pos`, but for `but`.
    pub(super) fn under(&self, pos: Pos2, but: Item) -> Option<Item> {
        self.boxes
            .iter()
            .rev()
            .find(|(item, rect)| *item != but && rect.expand(4.0).contains(pos) && !self.covered(pos, self.layer(*item)))
            .map(|(item, _)| *item)
    }

    /// What is seen of a node: itself, or the folded group it is put away in.
    pub(super) fn seen(&self, item: Item) -> Item {
        self.shot.folded_into(item.key(self.shot)).map_or(item, Item::Group)
    }

    /// A folded group's box has the ports of what is in it (plan §8.6): its Port In nodes
    /// side by side along the top, and its Port Out nodes along the bottom, in the order
    /// they lie in from the left. This is how far along the box a port is, from 0 to 1.
    pub(super) fn along(&self, item: Item, kind: &str) -> Option<f32> {
        let shot = self.shot;
        let (Item::Effect(id), Item::Group(group)) = (item, self.seen(item)) else { return None };
        shot.effect(id).filter(|effect| effect.kind == kind)?;
        let ports = shot.group_nodes(group).into_iter().filter_map(|node| {
            let port = shot.effect(iskra_model::EffectId(node)).filter(|effect| effect.kind == kind)?;
            Some((self.places.get(&Item::Effect(port.id)).map_or(0.0, |at| at.x), node))
        });
        let mut ports: Vec<(f32, u64)> = ports.collect();
        ports.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let at = ports.iter().position(|(_, node)| *node == id.0)?;
        Some((at + 1) as f32 / (ports.len() + 1) as f32)
    }

    /// A folded group's ports of a kind, each with how far along the box it is.
    pub(super) fn folded_ports(&self, group: GroupId, kind: &str) -> Vec<(EffectId, f32)> {
        let shot = self.shot;
        let ports = shot.group_nodes(group).into_iter().map(EffectId);
        ports.filter_map(|port| Some((port, self.along(Item::Effect(port), kind).filter(|_| self.seen(Item::Effect(port)) == Item::Group(group))?))).collect()
    }

    /// A folded group, by the box it is.
    pub(super) fn folded(&self, item: Item) -> Option<GroupId> {
        match item {
            Item::Group(group) if self.shot.group(group).is_some_and(|group| group.folded) => Some(group),
            _ => None,
        }
    }

    /// What wires `from` into a folded group, let go on its box at `pos`: into the free
    /// Port In nearest to there, or into a new one beside it, or above what is in the group.
    pub(super) fn wire_folded(&self, from: (Item, Option<ArtLayerKind>), group: GroupId, pos: Pos2) -> Option<Action> {
        let shot = self.shot;
        let onto = self.boxes.iter().find(|(item, _)| *item == Item::Group(group))?.1;
        let part = (pos.x - onto.left()) / onto.width().max(1.0);
        let mut ins = self.folded_ports(group, iskra_model::PORT_IN);
        ins.sort_by(|a, b| (a.1 - part).abs().total_cmp(&(b.1 - part).abs()));
        let free = |port: &EffectId| shot.effect(*port).is_some_and(|port| port.picture().is_none() && port.parent.is_none());
        match (ins.iter().find(|(port, _)| free(port)), ins.first()) {
            (Some((free, _)), _) => join(shot, from, Item::Effect(*free), 0, None),
            (None, Some((taken, _))) => {
                let at = self.places.get(&Item::Effect(*taken)).map_or([0.0; 2], |at| [f64::from(at.x) + 1.0, f64::from(at.y)]);
                new_port(shot, from, group, iskra_model::PORT_IN, at)
            }
            (None, None) => {
                let inside = shot.group_nodes(group).into_iter().filter_map(|node| self.places.iter().find(|(item, _)| item.key(shot) == node));
                let inside: Vec<Pos2> = inside.map(|(_, at)| *at).collect();
                let x = inside.iter().map(|at| at.x).sum::<f32>() / inside.len().max(1) as f32;
                let top = inside.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
                let top = if top.is_finite() { top } else { 0.0 };
                new_port(shot, from, group, iskra_model::PORT_IN, [f64::from(x), f64::from(top - DOWN * 0.6)])
            }
        }
    }

    /// Whether a node is selected, or picked.
    pub(super) fn chosen(&self, item: Item) -> bool {
        (match item {
            Item::Layer(id) => self.selected == Some(Node::Layer(id)),
            Item::Peg(id) => self.selected == Some(Node::Peg(id)),
            // A deformer is lit when it is picked itself, not when its drawing is selected.
            _ => false,
        }) || self.picked.contains(&item.key(self.shot))
    }

    /// Whether the node is one of several that are picked together: what is done to it is done
    /// to them all.
    pub(super) fn is_one_of_several(&self, item: Item) -> bool {
        self.picked.contains(&item.key(self.shot)) && self.picked.len() > 1
    }

    /// One node picked that gives a picture: an effect that is added goes below it.
    pub(super) fn below(&self) -> Option<Below> {
        let (shot, picked) = (self.shot, self.picked);
        picked.iter().next().filter(|_| picked.len() == 1).and_then(|key| item_of(shot, *key)).and_then(|item| Below::of(shot, item, &self.places))
    }

    /// The peg that is selected, or picked alone.
    pub(super) fn peg_in_hand(&self) -> Option<PegId> {
        let picked = self.picked;
        let peg = match self.selected {
            Some(Node::Peg(peg)) => Some(peg),
            _ => picked.iter().next().filter(|_| picked.len() == 1).map(|key| PegId(*key)),
        };
        peg.filter(|peg| self.shot.peg(*peg).is_some())
    }

    /// The peg a Driver that is added goes on: the one in hand, if it has none.
    pub(super) fn driving(&self) -> Option<PegId> {
        self.peg_in_hand().filter(|peg| self.shot.driver_of(*peg).is_none())
    }

    /// Of the colour the user gave the group, or else of its kind's.
    pub(super) fn frame_colour(&self, group: GroupId) -> Color32 {
        node_colour(self.shot, Item::Group(group), &self.theme)
    }

    /// The frames of the open groups that are at `at` in the stack; the name of the one that is
    /// being `renamed` is not written.
    pub(super) fn paint_frames(&self, at: usize, renamed: Option<GroupId>) {
        let (shot, painter, theme, zoom) = (self.shot, self.painter, self.theme, self.zoom);
        for (group, frame) in self.frames.iter().filter(|(group, _)| self.rank(*group) == at) {
            let title = self.title(*frame);
            // The frame of a group that is hidden is fainter, as what is in it is darker.
            let color = self.frame_colour(*group).gamma_multiply(if is_off(shot, Item::Group(*group)) { 0.45 } else { 1.0 });
            // Three quarters of the ground's colour: what is under the frame shows through faintly.
            painter.rect_filled(*frame, 8.0 * zoom, theme.surface.gamma_multiply(0.75));
            painter.rect(*frame, 8.0 * zoom, color.gamma_multiply(0.08), Stroke::new(1.0, color.gamma_multiply(0.7)), egui::StrokeKind::Inside);
            // What is dragged would go into it.
            if self.crossing == Some(Some(*group)) {
                painter.rect(*frame, 8.0 * zoom, theme.accent.gamma_multiply(0.12), Stroke::new(2.0, theme.accent), egui::StrokeKind::Inside);
            }
            if renamed != Some(*group) {
                let (name, font) = (Item::Group(*group).name(shot), egui::FontId::proportional((11.0 * zoom).max(6.0)));
                painter.with_clip_rect(title).text(title.left_center(), Align2::LEFT_CENTER, name, font, color);
            }
        }
    }
}
