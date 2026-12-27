//! The wires and the ports they arrive at: how they run and are drawn, and what is done to them.
//! What a new one is dragged out of a box by is with the boxes (`boxes.rs`).

use std::collections::BTreeMap;

use egui::epaint::CubicBezierShape;
use egui::{Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{DeformerId, GroupId, PegId, Shot};
use serde_json::json;

use super::graph::Graph;
use super::{
    CLEAR, Drag, END_PORT, Item, Kind, NodeView, SIZE, START_PORT, WIRE_REACH, Wire, cut_last, distance_to_piece, end_peg, has_ports, input_tabs, moved,
    put_on, rewired, side_ports, sits_on, top_port, wires,
};
use crate::timeline::Action;

/// The wires that are seen. While a node is dragged off its wire, they are those the shot will
/// have.
pub(super) struct Wires {
    pub all: Vec<Wire>,
    /// Those all inside a folded group, by their ends: they are not seen, but are still their
    /// ports' wires.
    pub inside: Vec<(Item, Item)>,
    /// The shot as it is to be with what is dragged off its chain or its wire, if it is being
    /// taken off.
    pub lifted: Option<Shot>,
    /// The one that what is dragged goes onto, let go now.
    over: Option<usize>,
}

/// What is drawn over the frames of the open groups, once the nodes that are in no group are
/// drawn: the wires that touch a node of a group, and the ports on them, by their layer.
pub(super) struct Over {
    waiting: BTreeMap<usize, Vec<egui::Shape>>,
    /// The layers whose frames are drawn, up to this.
    drawn: usize,
    /// The open group whose name is being edited.
    renamed: Option<GroupId>,
}

impl Over {
    /// Draw `shapes` of a layer: now, where that is under all the frames, or else over its own.
    fn put(&mut self, graph: &Graph, layer: usize, shapes: Vec<egui::Shape>) {
        match layer {
            0 => graph.painter.extend(shapes),
            deep => self.waiting.entry(deep).or_default().extend(shapes),
        }
    }

    /// A small circle of a port, under the frames or over them as what it is on is.
    fn dot(&mut self, graph: &Graph, on: Item, at: Pos2, fill: Color32, edge: Color32) {
        let shape = egui::Shape::Circle(egui::epaint::CircleShape { center: at, radius: 3.0 * graph.zoom.max(0.7), fill, stroke: Stroke::new(1.0, edge) });
        self.put(graph, graph.layer(on), vec![shape]);
    }

    /// Draw the frames up to the layer `at`, each with what goes over it.
    pub(super) fn draw_up_to(&mut self, graph: &Graph, at: usize) {
        while self.drawn < at {
            self.drawn += 1;
            graph.paint_frames(self.drawn, self.renamed);
            graph.painter.extend(self.waiting.remove(&self.drawn).unwrap_or_default());
        }
    }
}

impl Wires {
    /// The shot as it is to be when what is dragged is let go: off its chain or its wire, if
    /// it is being taken off.
    pub(super) fn now<'b>(&'b self, shot: &'b Shot) -> &'b Shot {
        self.lifted.as_ref().unwrap_or(shot)
    }

    /// The wire an effect node that is dragged alone is over with Alt held: let go so, the
    /// node goes onto it; without Alt it is only moved, so a node dragged past a wire is not
    /// wired in by mistake. Not for a port on a group's frame, which is only moved along
    /// its edge.
    pub(super) fn goes_onto(&self, graph: &Graph, item: Item, pos: Pos2, alone: bool) -> Option<usize> {
        let (all, now, alt) = (&self.all, self.now(graph.shot), graph.response.ctx.input(|i| i.modifiers.alt));
        // Only a node that is wired to nothing goes onto a wire; one that is wired is wired by
        // hand. An effect that is taken off its wire as it is dragged is wired to nothing.
        let free = |item: Item| !all.iter().any(|wire| [wire.from, wire.to, wire.ends().0, wire.ends().1].contains(&item));
        if !(alone && alt && !graph.tabs.contains_key(&item) && free(item)) {
            return None;
        }
        let takes = |wire: &Wire| {
            sits_on(now, item, wire.kind)
                && graph.on_wire(wire, pos, WIRE_REACH * 2.0)
                && (matches!(item, Item::Effect(_)) || put_on(now, wire, item).is_some())
        };
        all.iter().position(takes)
    }

    /// What takes the wire at `pos` away, if there is one.
    pub(super) fn cut_at(&self, graph: &Graph, pos: Pos2) -> Option<Action> {
        self.all.iter().find(|wire| graph.on_wire(wire, pos, WIRE_REACH)).and_then(|wire| cut_last(graph.shot, wire, &self.all, &self.inside))
    }
}

impl Graph<'_> {
    /// The wires of the shot, or of the shot as it is to be with a node off its wire; and
    /// apart, by their ends, those all inside a folded group.
    fn wires_of(&self, of: &Shot) -> (Vec<Wire>, Vec<(Item, Item)>) {
        let (shot, origin, zoom) = (self.shot, self.origin, self.zoom);
        let mut all = wires(of, &self.places);
        if of != shot {
            let were: Vec<(Item, Item)> = wires(shot, &self.places).iter().map(|wire| (wire.from, wire.to)).collect();
            for wire in &mut all {
                wire.fresh = !were.contains(&(wire.from, wire.to));
            }
        }
        for wire in &mut all {
            if self.seen(wire.to) != wire.to {
                let top = self.places.get(&self.seen(wire.to)).map_or(wire.end, |at| *at - vec2(0.0, SIZE.y / 2.0));
                wire.end = top + vec2(self.along(wire.to, iskra_model::PORT_IN).map_or(0.0, |part| (part - 0.5) * SIZE.x), 0.0);
            }
            wire.leaves = self.along(wire.from, iskra_model::PORT_OUT).or(wire.leaves);
            if (self.seen(wire.from), self.seen(wire.to)) != (wire.from, wire.to) {
                wire.was = Some((wire.from, wire.to));
            }
            (wire.from, wire.to) = (self.seen(wire.from), self.seen(wire.to));
            // A wire into a port on an open group's frame ends where the port is drawn.
            if let Some(tab) = self.tabs.get(&wire.to) {
                wire.end = ((tab.center_top() - origin) / zoom).to_pos2();
            }
        }
        let inside = all.iter().filter(|wire| wire.from == wire.to).map(Wire::ends).collect();
        all.retain(|wire| wire.from != wire.to);
        (all, inside)
    }

    /// The run of a wire between two places of the window.
    pub(super) fn curve(&self, from: Pos2, to: Pos2) -> [Pos2; 4] {
        let bend = vec2(0.0, ((to.y - from.y).abs() * 0.5).max(18.0 * self.zoom));
        [from, from + bend, to - bend, to]
    }

    /// Where a wire leaves its box and where it arrives, in the window.
    pub(super) fn ends(&self, wire: &Wire) -> Option<(Pos2, Pos2)> {
        let from = self.rect_of(wire.from)?;
        Some((pos2(from.left() + from.width() * wire.leaves.unwrap_or(0.5), from.bottom()), self.on_screen(wire.end)))
    }

    pub(super) fn wire_color(&self, kind: Kind) -> Color32 {
        let theme = self.theme;
        match kind {
            Kind::Picture => theme.text_muted,
            Kind::Transform => Item::Peg(PegId(0)).color(&theme),
            Kind::Bend => Item::Deformer(DeformerId(0)).color(&theme),
            Kind::Read => Item::Peg(PegId(0)).color(&theme),
        }
    }

    /// Whether `pos` is on a wire, or within `reach` of it.
    fn on_wire(&self, wire: &Wire, pos: Pos2, reach: f32) -> bool {
        let Some((from, to)) = self.ends(wire) else { return false };
        if self.covered(pos, self.layer(wire.from).max(self.layer(wire.to))) {
            return false;
        }
        let shape = CubicBezierShape::from_points_stroke(self.curve(from, to), false, Color32::TRANSPARENT, Stroke::NONE);
        // The curve as straight pieces: near any of them is near the wire.
        shape.flatten(Some(1.0)).windows(2).any(|piece| distance_to_piece(pos, piece[0], piece[1]) <= reach)
    }
}

impl NodeView {
    /// The wires for this frame. While a node is dragged off its wire, they are those the shot
    /// will have: the one that is joined behind it is marked, and drawn in another colour.
    pub(super) fn wires(&self, graph: &Graph) -> Wires {
        let shot = graph.shot;
        let lifted = match (&self.drag, self.lifting) {
            (Some(Drag::Node(Item::Effect(id), _)), true) => {
                let mut without = shot.clone();
                without.take_off(*id);
                Some(without).filter(|without| without != shot)
            }
            (Some(Drag::Node(Item::Peg(id), _)), true) => {
                let mut without = shot.clone();
                without.take_off_peg(*id);
                Some(without).filter(|without| without != shot)
            }
            (Some(Drag::Node(Item::Deformer(id), _)), true) => {
                let mut without = shot.clone();
                without.take_off_deformer(*id);
                Some(without).filter(|without| without != shot)
            }
            _ => None,
        };
        let (all, inside) = graph.wires_of(lifted.as_ref().unwrap_or(shot));
        let mut wires = Wires { all, inside, lifted, over: None };
        wires.over = match (&self.drag, graph.response.ctx.input(|i| i.pointer.interact_pos())) {
            (Some(Drag::Node(item, _)), Some(pos)) => wires.goes_onto(graph, *item, pos, self.along.is_empty()),
            _ => None,
        };
        // Taken over a group's edge and onto no wire, a node keeps its own wires.
        if graph.crossing.is_some() && wires.over.is_none() && wires.lifted.is_some() {
            wires.lifted = None;
            (wires.all, wires.inside) = graph.wires_of(shot);
        }
        wires
    }

    /// The wires, under the boxes. Each leaves the bottom of a box and arrives at a top. What
    /// goes over the open groups' frames is given back, to be drawn with them.
    pub(super) fn paint_wires(&mut self, graph: &Graph, wires: &Wires) -> Over {
        let (theme, zoom, over) = (graph.theme, graph.zoom, wires.over);
        let all = &wires.all;
        #[cfg(test)]
        {
            self.wire_ends = all.iter().filter_map(|wire| graph.ends(wire).map(|(from, to)| (wire.from, wire.to, from, to))).collect();
            self.lit =
                all.iter().enumerate().filter(|(index, wire)| over == Some(*index) || wire.fresh).map(|(_, wire)| (wire.from, wire.to, wire.fresh)).collect();
            self.leaving_chosen = all.iter().filter(|wire| graph.chosen(wire.from)).map(|wire| (wire.from, wire.to)).collect();
        }
        let renamed = match &self.renaming {
            Some((Item::Group(renamed), _)) => Some(*renamed),
            _ => None,
        };
        let mut over_frames = Over { waiting: BTreeMap::new(), drawn: 0, renamed };
        // A wire is drawn in its kind's colour; the one a node is about to go onto is lit,
        // and the one that is joined behind a node that comes off its wire is red.
        // The wire that leaves a node that is selected, or picked, is lit too: where what it
        // makes goes is seen at a glance.
        for (index, wire) in all.iter().enumerate() {
            if let Some((from, to)) = graph.ends(wire) {
                let stroke = match (over == Some(index), wire.fresh) {
                    (true, _) => Stroke::new(2.5, theme.accent),
                    (false, true) => Stroke::new(2.5, theme.danger),
                    (false, false) if graph.chosen(wire.from) => Stroke::new(2.5, theme.accent),
                    (false, false) => Stroke::new(1.5, graph.wire_color(wire.kind)),
                };
                let shape = CubicBezierShape::from_points_stroke(graph.curve(from, to), false, Color32::TRANSPARENT, stroke);
                // What a driver reads, and its wire into its peg, are dashed: they carry nothing.
                let shapes: Vec<egui::Shape> = match wire.kind {
                    Kind::Read => egui::Shape::dashed_line(&shape.flatten(Some(1.0)), stroke, 5.0 * zoom.max(0.5), 4.0 * zoom.max(0.5)),
                    _ => vec![shape.into()],
                };
                over_frames.put(graph, graph.layer(wire.from).max(graph.layer(wire.to)), shapes);
            }
        }
        over_frames
    }

    /// The ports. One where each wire arrives, in the wire's colour; and an empty one on the top
    /// of what takes a picture and has none yet.
    pub(super) fn paint_ports(&self, ui: &egui::Ui, graph: &Graph, wires: &Wires, over: &mut Over) {
        let (shot, response, theme, zoom) = (graph.shot, graph.response, graph.theme, graph.zoom);
        for wire in &wires.all {
            if graph.rect_of(wire.to).is_some() {
                over.dot(graph, wire.to, graph.on_screen(wire.end), graph.wire_color(wire.kind), theme.surface);
            }
            // And where one leaves a port of a folded group.
            if let (Some(_), Some((from, _))) = (wire.leaves, graph.ends(wire)) {
                over.dot(graph, wire.from, from, graph.wire_color(wire.kind), theme.surface);
            }
        }
        for (item, node) in &graph.boxes {
            let empty = match item {
                // A Receive takes no wire: it reads the Send it names.
                Item::Effect(id) => shot
                    .effect(*id)
                    .is_some_and(|effect| input_tabs(effect).is_empty() && top_port(effect).is_some_and(|port| !effect.inputs.contains_key(port))),
                Item::Composite(id) => shot.composite(*id).is_some_and(|composite| composite.inputs.is_empty()),
                Item::Display(id) => shot.shown_by(*id).flatten().is_none(),
                Item::Camera => shot.camera.parent.is_none(),
                _ => false,
            };
            if empty {
                over.dot(graph, *item, node.center_top(), theme.surface, theme.text_muted);
            }
            // A matte port with nothing wired into it, on the left side.
            let no_matte = matches!(item, Item::Effect(id) if shot.effect(*id).is_some_and(|effect| {
                input_tabs(effect).is_empty() && side_ports(effect).iter().any(|port| !effect.inputs.contains_key(*port))
            }));
            // Inputs along the top at its left: one with nothing wired shows so, and each says
            // what it takes.
            if let Item::Effect(id) = item
                && let Some(effect) = shot.effect(*id)
            {
                for (port, part, hint) in input_tabs(effect) {
                    let at = pos2(node.left() + node.width() * part, node.top());
                    if !effect.inputs.contains_key(port) {
                        over.dot(graph, *item, at, theme.surface, theme.text_muted);
                    }
                    let near = Rect::from_center_size(at, vec2(12.0, 12.0) * zoom.max(0.7));
                    let input = response.id.with(("input", id.0, port));
                    ui.interact(graph.reach(near, input, graph.layer(*item)), input, Sense::hover()).on_hover_text(hint);
                }
            }
            if no_matte {
                over.dot(graph, *item, node.left_center(), theme.surface, theme.text_muted);
            }
            paint_chain_ports(ui, graph, *item, *node, over);
        }
    }

    /// The end of a wire on a composite is dragged along the composite's ports to another
    /// place among them, which changes what is over what (plan §8.3).
    pub(super) fn drag_among_inputs(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, actions: &mut Vec<Action>) {
        let (shot, response, painter, theme, zoom) = (graph.shot, graph.response, graph.painter, graph.theme, graph.zoom);
        let Wires { all, inside, .. } = wires;
        for wire in all.iter().filter(|wire| wire.kind == Kind::Picture) {
            // From a folded group's box, the wire is its Port Out's, which is what is stacked.
            let (Item::Composite(composite), Some(onto), Some(node)) = (wire.to, graph.rect_of(wire.to), wire.source()) else { continue };
            let others: Vec<f32> =
                all.iter().filter(|other| other.to == wire.to && other.leaves_from() != wire.leaves_from()).map(|other| graph.on_screen(other.end).x).collect();
            if others.is_empty() {
                continue;
            }
            let end = graph.on_screen(wire.end);
            let grip = Rect::from_center_size(end, vec2(12.0, 12.0) * zoom.max(0.7));
            let id = response.id.with(("end", wire.leaves_from(), composite.0));
            let held = ui.interact(graph.reach(grip, id, graph.layer(wire.from).max(graph.layer(wire.to))), id, Sense::drag());
            let hint = "Drag along the ports to change what is over what, onto another node to wire it there, or off onto nothing to take the wire away";
            let held = held.on_hover_cursor(egui::CursorIcon::ResizeHorizontal).on_hover_text(hint);
            if held.drag_started() {
                self.drag = Some(Drag::End(wire.leaves_from(), composite));
            }
            if !matches!(self.drag, Some(Drag::End(from, to)) if from == wire.leaves_from() && to == composite) {
                continue;
            }
            let Some(pos) = held.interact_pointer_pos() else { continue };
            painter.circle(pos2(pos.x.clamp(onto.left(), onto.right()), end.y), 4.5 * zoom.max(0.7), theme.accent, Stroke::new(1.0, theme.surface));
            // Let go on another box, the wire is that box's: off the composite it follows the
            // pointer, lit over a box that can take it. Over nothing it is red: let go
            // there, it is taken away.
            let other = graph.under(pos, wire.from).filter(|other| *other != wire.to);
            let off = !onto.expand(8.0 * zoom).contains(pos);
            let gone = off && graph.under(pos, wire.from).is_none();
            if let (true, Some((start, _))) = (off, graph.ends(wire)) {
                let colour = if other.is_some() { theme.accent } else { theme.danger };
                painter.add(CubicBezierShape::from_points_stroke(graph.curve(start, pos), false, Color32::TRANSPARENT, Stroke::new(2.0, colour)));
            }
            if let (true, Some(group)) = (held.drag_stopped(), other.and_then(|other| graph.folded(other))) {
                self.drag = None;
                actions.extend(graph.wire_folded((wire.ends().0, wire.art), group, pos).and_then(|joined| moved(shot, wire, joined)));
            } else if let (true, Some(other)) = (held.drag_stopped(), other) {
                self.drag = None;
                actions.extend(rewired(shot, wire, other, all.iter().filter(|arriving| arriving.to == other).count()));
            } else if held.drag_stopped() && gone {
                self.drag = None;
                actions.extend(cut_last(shot, wire, all, inside));
            } else if held.drag_stopped() {
                self.drag = None;
                // Before those that arrive to the right of where it was let go.
                let (index, was) = (others.iter().filter(|x| **x < pos.x).count(), others.iter().filter(|x| **x < end.x).count());
                if index != was {
                    actions.push(Action::Run("node.connect", json!({ "node": node, "to": composite.0, "index": index })));
                }
            }
        }
    }

    /// The end of any other wire is taken off the box it arrives at and let go on another,
    /// which the wire then goes to; let go on nothing, clear of the box it was on, the wire
    /// is taken away, as an Alt-click takes it; let go on its own box, it stays as it was.
    pub(super) fn drag_wire_ends(&mut self, ui: &egui::Ui, graph: &Graph, wires: &Wires, actions: &mut Vec<Action>) {
        let (shot, response, painter, theme, zoom) = (graph.shot, graph.response, graph.painter, graph.theme, graph.zoom);
        let Wires { all, inside, .. } = wires;
        for wire in all.iter().filter(|wire| !wire.fresh) {
            let alone = !all.iter().any(|other| other.to == wire.to && other.leaves_from() != wire.leaves_from());
            if (wire.kind == Kind::Picture && matches!(wire.to, Item::Composite(_)) && !alone) || graph.rect_of(wire.to).is_none() {
                continue;
            }
            let Some((start, end)) = graph.ends(wire) else { continue };
            let grip = Rect::from_center_size(end, vec2(12.0, 12.0) * zoom.max(0.7));
            let (from, to) = wire.ends();
            let id = response.id.with(("rewire", from.key(shot), wire.art, to.key(shot)));
            let held = ui.interact(graph.reach(grip, id, graph.layer(wire.from).max(graph.layer(wire.to))), id, Sense::drag());
            let held =
                held.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag onto another node to wire it there, or onto nothing to take the wire away");
            if held.drag_started() {
                self.drag = Some(Drag::Rewire((from, wire.art), to));
            }
            if !matches!(self.drag, Some(Drag::Rewire(dragged, into)) if (dragged, into) == ((from, wire.art), to)) {
                continue;
            }
            let Some(pos) = held.interact_pointer_pos() else { continue };
            let other = graph.under(pos, wire.from).filter(|other| *other != wire.to);
            // Red over nothing, where letting go takes it away.
            let gone = graph.under(pos, wire.from).is_none() && !graph.rect_of(wire.to).is_some_and(|onto| onto.expand(CLEAR).contains(pos));
            let colour = match (other, gone) {
                (Some(_), _) => theme.accent,
                (None, true) => theme.danger,
                (None, false) => graph.wire_color(wire.kind),
            };
            painter.add(CubicBezierShape::from_points_stroke(graph.curve(start, pos), false, Color32::TRANSPARENT, Stroke::new(2.0, colour)));
            if held.drag_stopped() {
                self.drag = None;
                actions.extend(match other {
                    Some(Item::Group(group)) if graph.folded(Item::Group(group)).is_some() => {
                        graph.wire_folded((wire.ends().0, wire.art), group, pos).and_then(|joined| moved(shot, wire, joined))
                    }
                    Some(other) => rewired(shot, wire, other, all.iter().filter(|arriving| arriving.to == other).count()),
                    None if gone => cut_last(shot, wire, all, inside),
                    None => None,
                });
            }
        }
    }
}

/// The start and end ports of a chain or a curve, at the left of its top, where nothing is wired
/// in.
fn paint_chain_ports(ui: &egui::Ui, graph: &Graph, item: Item, node: Rect, over: &mut Over) {
    let (shot, response, theme, zoom) = (graph.shot, graph.response, graph.theme, graph.zoom);
    if let Item::Deformer(id) = item
        && has_ports(shot, id)
        && let Some(chain) = shot.deformer(id)
    {
        let (start, end) = if chain.is_curve() {
            (
                "Start: a peg wired in here carries the curve's first point, as the body carries a limb",
                "End: the curve's last point goes where the pivot of a peg wired in here is",
            )
        } else {
            (
                "Start: a peg wired in here carries the first bone, as the body carries a limb; the bones turn with it",
                "End: a peg wired in here is the goal of the bones' IK, which their end reaches for",
            )
        };
        for (peg, part, hint) in [(chain.start_peg, START_PORT, start), (end_peg(chain), END_PORT, end)] {
            let at = pos2(node.left() + node.width() * part, node.top());
            if peg.is_none() {
                over.dot(graph, item, at, theme.surface, theme.text_muted);
            }
            let near = Rect::from_center_size(at, vec2(12.0, 12.0) * zoom.max(0.7));
            let port = response.id.with(("port", id.0, part.to_bits()));
            ui.interact(graph.reach(near, port, graph.layer(item)), port, Sense::hover()).on_hover_text(hint);
        }
    }
}
