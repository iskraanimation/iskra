//! What lies over the camera's frame to draw by: the guides, the drawing guide in hand, the Unity
//! grid, the aspect mask, and the texts a render burns in.

use egui::{Color32, PointerButton, Pos2, Shape, Stroke as Outline};
use iskra_drawing::Point;
use iskra_model::{GuideKind, Shot};
use serde_json::{Value, json};

use super::{HANDLE_REACH, Placement, Tool, Tools, Viewport};
use crate::theme::{Role, Theme};

impl Viewport {
    /// The texts `burn` puts on the frame whose corners on screen are `frame`, as the export's
    /// [`iskra_export::burn::burn`] lays them: the same places and sizes, in the same typeface.
    pub(super) fn paint_burned(&mut self, painter: &egui::Painter, frame: [Pos2; 4], burn: &iskra_export::BurnIn, name: Option<&str>, counter: &str) {
        let burn = burn.fitted();
        let (origin, width, height) = (frame[0], (frame[1] - frame[0]).length(), (frame[3] - frame[0]).length());
        let px = burn.size * height;
        if px < 2.0 {
            return;
        }
        let font = egui::FontId::monospace(px);
        for (text, spot) in burn.texts(name, counter) {
            let pad = iskra_export::burn::PADDING * px;
            let light =
                painter.layout_no_wrap(text.clone(), font.clone(), Color32::from_white_alpha(if burn.boxed { 255 } else { (burn.opacity * 255.0) as u8 }));
            let size = light.size() + egui::vec2(2.0 * pad, 2.0 * pad);
            let [x, y] = burn.place(spot, size.x, size.y, width, height);
            let around = egui::Rect::from_min_size(origin + egui::vec2(x, y), size);
            let alpha = (burn.opacity * 255.0).round() as u8;
            if burn.boxed {
                painter.rect_filled(around, 0.0, Color32::from_black_alpha(alpha));
            } else {
                // An outline, as the render strokes the letters dark under them.
                let dark = painter.layout_no_wrap(text.clone(), font.clone(), Color32::from_black_alpha(alpha));
                let by = px / 16.0;
                for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                    painter.galley(around.min + egui::vec2(pad + dx * by, pad + dy * by), dark.clone(), Color32::BLACK);
                }
            }
            painter.galley(around.min + egui::vec2(pad, pad), light, Color32::WHITE);
            #[cfg(test)]
            self.burned_drawn.push((text, around));
        }
    }

    /// The guide in hand, and a drag of one of its handles. `None` when the guide has nothing
    /// to do with the pen; `Some` while a handle is dragged, with the command that sets the
    /// guide when the handle is let go.
    pub(super) fn guide_input(
        &mut self,
        response: &egui::Response,
        shot: Option<&Shot>,
        tools: &Tools,
        panning: bool,
    ) -> Option<Option<(&'static str, Value)>> {
        let drawing = matches!(tools.tool, Tool::Brush | Tool::Eraser | Tool::Shape);
        let found = self.guide.filter(|_| drawing && !self.guide_off).and_then(|id| shot?.guides.iter().find(|guide| guide.id == id));
        let Some(found) = found else {
            (self.held_guide, self.guide_drag) = (None, None);
            return None;
        };
        let center = response.rect.center();
        if let (None, false, true, Some(pos)) = (&self.guide_drag, panning, response.drag_started_by(PointerButton::Primary), response.interact_pointer_pos()) {
            let near = |handle: &[f64; 2]| (self.view.to_screen(center, *handle) - pos).length() <= HANDLE_REACH;
            let index = found.kind.handles().iter().position(near);
            self.guide_drag = index.map(|index| (found.id, index, found.kind.clone()));
        }
        let Some((id, index, kind)) = self.guide_drag.take().filter(|(id, ..)| *id == found.id) else {
            self.held_guide = Some(found.kind.clone());
            return None;
        };
        if response.dragged_by(PointerButton::Primary) || response.drag_started_by(PointerButton::Primary) {
            let kind = response.interact_pointer_pos().map_or(kind.clone(), |pos| found.kind.with_handle(index, self.view.to_scene(center, pos)));
            self.held_guide = Some(kind.clone());
            self.guide_drag = Some((id, index, kind));
            return Some(None);
        }
        // Let go: the guide is where the handle was taken, shown so until the project has it.
        self.held_guide = Some(kind.clone());
        let params = match kind {
            GuideKind::Ruler { at, angle } => json!({ "guide": id.0, "at": at, "angle": angle }),
            GuideKind::Perspective { points } => json!({ "guide": id.0, "points": points }),
        };
        Some(Some(("guide.set", params)))
    }

    /// Draw the guide in hand over the picture: a ruler's edge, or the lines that run to the
    /// vanishing points, with the handles that place it.
    pub(super) fn paint_guide(&self, painter: &egui::Painter, rect: egui::Rect, guide: &GuideKind) {
        let center = rect.center();
        let (line, faint) = (Color32::from_rgb(40, 150, 230), Color32::from_rgba_unmultiplied(40, 150, 230, 70));
        let screen = |at: [f64; 2]| self.view.to_screen(center, at);
        // Far enough to leave the window whatever the zoom.
        let far = f64::from(rect.width() + rect.height()) / f64::from(self.view.zoom.max(1e-3)) * 4.0;
        let through = |at: [f64; 2], angle: f64, color: Color32| {
            let (sin, cos) = angle.sin_cos();
            painter.line_segment([screen([at[0] - far * cos, at[1] - far * sin]), screen([at[0] + far * cos, at[1] + far * sin])], Outline::new(1.0, color));
        };
        match guide {
            GuideKind::Ruler { at, angle } => through(*at, angle.to_radians(), line),
            GuideKind::Perspective { points } => {
                for point in points {
                    for ray in 0..12 {
                        through(*point, std::f64::consts::PI * f64::from(ray) / 12.0, faint);
                    }
                }
                // The horizon, where there are two points to lay it through.
                if let [left, right, ..] = points[..] {
                    painter.line_segment([screen(left), screen(right)], Outline::new(1.0, line));
                }
            }
        }
        for (index, handle) in guide.handles().into_iter().enumerate() {
            // A ruler's second handle turns it, and is a square; the others are moved.
            if matches!(guide, GuideKind::Ruler { .. }) && index == 1 {
                painter.rect(
                    egui::Rect::from_center_size(screen(handle), egui::vec2(8.0, 8.0)),
                    1.0,
                    Color32::WHITE,
                    Outline::new(1.5, line),
                    egui::StrokeKind::Inside,
                );
            } else {
                painter.circle(screen(handle), 5.0, Color32::WHITE, Outline::new(1.5, line));
            }
        }
    }

    /// The part of the camera's frame of `width` by `height` that is in from each side by
    /// `inset` of it, in the pixels of `layer`'s drawing on `frame`, as the viewport sees it:
    /// its corner at the top left and the one at the bottom right, across the box of the four.
    /// `None` where the drawing can't be drawn on.
    pub(crate) fn frame_in_drawing(&self, shot: &Shot, layer: &iskra_model::Layer, frame: u32, [width, height]: [f64; 2], inset: f64) -> Option<[[f64; 2]; 2]> {
        let to_pixels = Placement::of(&self.posed(shot), layer, frame, self.flat).to_pixels?;
        let (x, y) = (width * (0.5 - inset), height * (0.5 - inset));
        let corners = [(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| to_pixels.apply(Point::new(x, y)));
        let along = |of: fn(&Point) -> f64| corners.iter().map(of).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((x0, x1), (y0, y1)) = (along(|p| p.x), along(|p| p.y));
        Some([[x0, y0], [x1, y1]])
    }

    /// The Unity grid over what is seen of the viewer, `rect`: lines `unit` scene units apart
    /// on the plane at depth 0, seen through the camera as what is there is, or in the flat
    /// view as it lies. None where they would be closer than a few points.
    pub(super) fn paint_unity_grid(&mut self, painter: &egui::Painter, rect: egui::Rect, center: Pos2, shot: &Shot, frame: u32, unit: f64) {
        // From the scene to the view's space, and back.
        let seen = if self.flat { Some(iskra_drawing::Affine::IDENTITY) } else { shot.seen(0.0, frame) };
        let Some((seen, back)) = seen.and_then(|seen| Some((seen, seen.inverse()?))) else { return };
        let on_screen = |[x, y]: [f64; 2]| {
            let at = seen.apply(Point::new(x, y));
            self.view.to_screen(center, [at.x, at.y])
        };
        let in_scene = |pos: Pos2| {
            let [x, y] = self.view.to_scene(center, pos);
            let at = back.apply(Point::new(x, y));
            [at.x, at.y]
        };
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(in_scene);
        let (low, high) = corners
            .iter()
            .fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(low, high), [x, y]| ([low[0].min(*x), low[1].min(*y)], [high[0].max(*x), high[1].max(*y)]));
        // Too close together to be read: not drawn.
        let across = (on_screen([unit, 0.0]) - on_screen([0.0, 0.0])).length();
        if across < 6.0 || !low.iter().chain(&high).all(|at| at.is_finite()) {
            return;
        }
        let theme = Theme::of(painter.ctx());
        let [r, g, b, _] = theme.colour(Role::Guides).to_srgba_unmultiplied();
        let (faint, strong) = (Color32::from_rgba_unmultiplied(r, g, b, 60), Color32::from_rgba_unmultiplied(r, g, b, 150));
        let steps = |from: f64, to: f64| ((from / unit).floor() as i64)..=((to / unit).ceil() as i64);
        #[allow(unused_mut, reason = "it pushes to the tests' list")]
        let mut line = |from: [f64; 2], to: [f64; 2], middle: bool| {
            let (a, b) = (on_screen(from), on_screen(to));
            painter.line_segment([a, b], Outline::new(1.0, if middle { strong } else { faint }));
            #[cfg(test)]
            self.unity_lines.push((a, b));
        };
        for at in steps(low[0], high[0]).take(2000) {
            let x = at as f64 * unit;
            line([x, low[1]], [x, high[1]], at == 0);
        }
        for at in steps(low[1], high[1]).take(2000) {
            let y = at as f64 * unit;
            line([low[0], y], [high[0], y], at == 0);
        }
    }
}

/// The place on screen of a place in a frame whose corners on screen are `frame`: top left,
/// top right, bottom right, bottom left. Across and down, each from 0 to 1.
fn in_frame(frame: [Pos2; 4], [across, down]: [f32; 2]) -> Pos2 {
    let (top, bottom) = (frame[0] + (frame[1] - frame[0]) * across, frame[3] + (frame[2] - frame[3]) * across);
    top + (bottom - top) * down
}

/// The lines of a guide over a frame whose corners on screen are `frame` (see [`in_frame`]).
pub(super) fn guide_lines(guide: crate::prefs::Guide, frame: [Pos2; 4]) -> Vec<Vec<Pos2>> {
    let lines = iskra_export::burn::guide_lines(guide);
    lines.into_iter().map(|line| line.into_iter().map(|at| in_frame(frame, at)).collect()).collect()
}

/// The lines of a guide of the user's own over a frame (see [`guide_lines`]) whose aspect
/// ratio is `frame_aspect`.
pub(super) fn own_guide_lines(kind: crate::prefs::GuideKind, frame: [Pos2; 4], frame_aspect: f64) -> Vec<Vec<Pos2>> {
    let lines = iskra_export::burn::own_guide_lines(kind, frame_aspect);
    lines.into_iter().map(|line| line.into_iter().map(|at| in_frame(frame, at)).collect()).collect()
}

/// What lies outside `frame` and inside `seen`, as one shape of `colour`: a ring between the
/// frame and the frame made as large as covers all that is seen.
pub(super) fn outside(frame: [Pos2; 4], seen: egui::Rect, colour: Color32) -> Shape {
    let middle = frame.iter().fold(egui::Vec2::ZERO, |sum, at| sum + at.to_vec2()) / 4.0;
    let nearest = frame.iter().map(|at| (at.to_vec2() - middle).length()).fold(f32::INFINITY, f32::min).max(1.0);
    let far = (seen.min.to_vec2() - middle).length().max((seen.max.to_vec2() - middle).length()) + seen.size().length();
    let by = 1.0 + 3.0 * far / nearest;
    let mut mesh = egui::Mesh::default();
    for at in frame {
        mesh.colored_vertex(at, colour);
    }
    for at in frame {
        mesh.colored_vertex((middle + (at.to_vec2() - middle) * by).to_pos2(), colour);
    }
    for i in 0..4u32 {
        let next = (i + 1) % 4;
        mesh.add_triangle(i, next, 4 + next);
        mesh.add_triangle(i, 4 + next, 4 + i);
    }
    Shape::mesh(mesh)
}

/// The parts of a frame that an aspect mask darkens: the two bands outside the largest frame
/// of ratio `aspect` that fits in the middle. None if that is the frame itself.
pub(super) fn mask_bands(aspect: f64, frame: [Pos2; 4], frame_aspect: f64) -> Vec<[Pos2; 4]> {
    let band = |[[x0, y0], [x1, y1]]: [[f32; 2]; 2]| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|at| in_frame(frame, at));
    iskra_export::burn::mask_bands(aspect, frame_aspect).into_iter().map(band).collect()
}
