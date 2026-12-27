//! Moving the view over the graph: scrolling, zooming, the edges, and going to a node.

use std::collections::HashMap;

use egui::{Rect, Vec2};
use iskra_model::Shot;

use super::graph::Graph;
use super::{Drag, Item, NodeView, SIZE, arranged, edge_push, layout};

impl NodeView {
    /// Move the view as the pointer asks, whatever is under it. Whether the background is being
    /// dragged to move it: no nodes are picked with the same drag.
    pub(super) fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let rect = response.rect;
        // Scrolling pans, and so does dragging the background with the middle button or with
        // Space held; a pinch zooms about the pointer.
        // Over a box too: the pointer need only be in the view, with no window over it.
        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()).filter(|_| ui.rect_contains_pointer(rect)) {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            self.pan += scroll;
            if zoom != 1.0 {
                let to = (self.zoom * zoom).clamp(*Self::ZOOM.start(), *Self::ZOOM.end());
                let from_origin = pointer - rect.center() - self.pan;
                self.pan += from_origin - from_origin * (to / self.zoom);
                self.zoom = to;
            }
        }
        // What is dragged to an edge of the view takes the view along: the graph moves the
        // other way under it, faster the nearer the edge. A box that is dragged out of the
        // view is on its way to the library, and moves nothing.
        let leaving = matches!(self.drag, Some(Drag::Node(..)));
        let dragging = self.drag.is_some() || self.marquee.is_some();
        self.edge_armed &= dragging;
        if let Some(pointer) = ui.input(|i| i.pointer.latest_pos()).filter(|at| dragging && (rect.contains(*at) || !leaving)) {
            let push = edge_push(rect, pointer) * ui.input(|i| i.stable_dt).min(0.1);
            self.edge_armed |= push == Vec2::ZERO;
            if push != Vec2::ZERO && self.edge_armed {
                self.pan += push;
                self.marquee_shift += push;
                // The box that is dragged stays under the pointer.
                if let Some(Drag::Node(_, at)) = &mut self.drag {
                    *at -= push / self.zoom;
                    for (_, at) in &mut self.along {
                        *at -= push / self.zoom;
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        let panning = response.dragged_by(egui::PointerButton::Middle) || (response.dragged() && ui.input(|i| i.key_down(egui::Key::Space)));
        if panning {
            self.pan += response.drag_delta();
        }
        panning
    }

    /// Where every node is, with what is dragged where it is dragged to; and where the view goes
    /// next, if it was asked to show all of them or one.
    pub(super) fn place_nodes(&mut self, ui: &egui::Ui, graph: &mut Graph) {
        let (shot, zoom, rect): (&Shot, f32, Rect) = (graph.shot, graph.zoom, graph.response.rect);
        // Not arranged by the view, a node that was never put anywhere stays where it was
        // first laid out, and a new one comes beside what it is wired to (see `arranged`).
        if self.kept.0 != Some(shot.id) || self.arrange {
            self.kept = (Some(shot.id), HashMap::new());
        }
        graph.places = if self.arrange { layout(shot) } else { arranged(shot, &mut self.kept.1) };
        // What is dragged, and with Alt held how far it has come: the frames of the groups it is
        // in then stay where they were, so that it can be taken over their edges.
        if let Some(Drag::Node(item, at)) = &self.drag {
            graph.moving.extend(std::iter::once(*item).chain(self.along.iter().map(|(other, _)| *other)).map(|other| other.key(shot)));
            let grouped = !matches!(item, Item::Display(_) | Item::Camera | Item::Driver(_)) && !shot.is_port(item.key(shot));
            graph.taken = graph.places.get(item).filter(|_| grouped && ui.input(|i| i.modifiers.alt)).map(|was| (*at - *was) * zoom);
            graph.places.insert(*item, *at);
            graph.places.extend(self.along.iter().copied());
        }
        // Every node seen, once: the view as wide as all of them with a box's room about them,
        // its middle on theirs, from the next frame on.
        if std::mem::take(&mut self.fit) {
            let mut around = Rect::NOTHING;
            for at in graph.places.values() {
                around = around.union(Rect::from_center_size(*at, SIZE));
            }
            if around.is_positive() {
                let room = around.expand2(SIZE);
                self.zoom = (rect.width() / room.width()).min(rect.height() / room.height()).clamp(*Self::ZOOM.start(), 1.5);
                self.pan = -room.center().to_vec2() * self.zoom;
                ui.ctx().request_repaint();
            }
        }
        // A node to be shown, or the folded group it is put away in, in the middle of the view,
        // from the next frame on.
        if let Some(item) = self.centre.take() {
            let shown = shot.folded_into(item.key(shot)).map_or(item, Item::Group);
            if let Some(at) = graph.places.get(&shown) {
                self.pan = -at.to_vec2() * self.zoom;
                ui.ctx().request_repaint();
            }
        }
    }
}
