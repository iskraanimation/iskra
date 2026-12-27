//! What is drawn over the picture: the guides, the bones, the handles and paths of what is in
//! hand, and the pointer.

use egui::{Color32, Pos2, Shape, Stroke as Outline};
use iskra_model::{LayerId, PegId, Shot};

use super::{Grab, Placement, Tool, Tools, Viewport, Zooming, draws_vector, guide_lines, mask_bands, outside, own_guide_lines, paint_turn_cursor};
use crate::select::Handle;
use crate::theme::{Role, Theme};

/// How large a tool's icon is drawn as the pointer, in points.
const POINTER_SIZE: f32 = 22.0;

/// The frame of the viewport that was just drawn, for what lies over it.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    pub ui: &'a egui::Ui,
    pub response: &'a egui::Response,
    pub painter: &'a egui::Painter,
    /// The shot as it was drawn, with what is being edited as the edit has it.
    pub shot: Option<&'a Shot>,
    pub layer: Option<LayerId>,
    pub peg: Option<PegId>,
    pub tools: &'a Tools,
    pub settings: &'a iskra_model::Settings,
    /// The corners of the camera's frame on screen.
    pub corners: [Pos2; 4],
    /// Whether what a tool draws is seen: not while the film plays, nor where the view is only
    /// looked at.
    pub tooling: bool,
    /// The view has the pen, and no tool.
    pub panning: bool,
}

impl Viewport {
    /// All that lies over the picture once it is drawn, the lowest first.
    pub(super) fn paint_overlays(&mut self, shown: Shown, brush: &iskra_drawing::InHand) {
        let Shown { response, painter, shot, layer, tools, tooling, .. } = shown;
        self.cut_to_frame(shown);
        self.paint_frame_handles(shown);
        self.paint_grid(shown);
        self.paint_frame_guides(shown);
        #[cfg(test)]
        {
            // The display it looks through, by its name: the posed shot still has its displays.
            self.viewing_said = shot.and_then(|shot| self.looking_through(shot).and_then(|display| shot.display_name_of(display)).map(str::to_string));
        }
        self.paint_rig(shown);
        let current = shot.and_then(|shot| Some(Placement::of(shot, shot.layer(layer?)?, tools.frame, self.flat)));
        if tooling {
            self.paint_selection(painter, current);
        }
        self.paint_edges(shown);
        self.paint_pivot(shown);
        self.paint_carried_box(shown);
        self.paint_motion_path(shown);
        if let Some(guide) = self.held_guide.clone().filter(|_| tooling) {
            self.paint_guide(painter, response.rect, &guide);
        }
        self.paint_shapes_handles(shown);
        self.paint_brush(shown, brush);
        // The Pose Controls, over all else of the picture.
        if let Some(shot) = shot {
            self.paint_controls(painter, response.rect, shot, tools.frame);
        }
        self.paint_fill_trail(shown);
        self.point_with_tool(shown);
    }

    /// What is outside the camera's frame covered, where the picture is cut to it, whichever way
    /// the frame lies; and in the flat view the frame outlined.
    fn cut_to_frame(&mut self, shown: Shown) {
        let Shown { painter, corners, .. } = shown;
        #[cfg(test)]
        {
            self.clipped = None;
        }
        if let (Some(surround), false) = (self.input.clip, self.flat) {
            painter.add(outside(corners, painter.clip_rect(), surround));
            #[cfg(test)]
            {
                self.clipped = Some(corners);
            }
        }
        if let Some(seen) = self.camera_outline {
            painter.add(Shape::closed_line(seen.to_vec(), Outline::new(1.5, Color32::from_rgb(230, 120, 40))));
        }
    }

    /// The Camera tool's handles: a square on each corner of the camera's frame, and while
    /// one is dragged the frame as it would be.
    fn paint_frame_handles(&mut self, shown: Shown) {
        let Shown { response, painter, shot, tools, tooling, settings, .. } = shown;
        let center = response.rect.center();
        let (w, h) = (f64::from(settings.width) / 2.0, f64::from(settings.height) / 2.0);
        #[cfg(test)]
        {
            self.frame_handles.clear();
            self.frame_preview = None;
        }
        if let (Tool::Camera, false, true, Some(shot)) = (tools.tool, self.input.black, tooling, shot) {
            let dark = Color32::from_gray(30);
            let square = |at: Pos2, fill: Color32| {
                painter.rect(egui::Rect::from_center_size(at, egui::vec2(8.0, 8.0)), 0.0, fill, Outline::new(1.0, dark), egui::StrokeKind::Middle)
            };
            let unit = [[-w, -h], [w, -h], [w, h], [-w, h]];
            let on_screen = |scale: f64, centre: [f64; 2]| -> Option<Vec<Pos2>> {
                unit.iter().map(|[x, y]| self.frame_point(center, shot, tools.frame, [centre[0] + x * scale, centre[1] + y * scale])).collect()
            };
            let (handles, preview) = (on_screen(1.0, [0.0, 0.0]), self.frame_drag.and_then(|drag| on_screen(drag.scale, drag.centre)));
            for at in handles.iter().flatten() {
                square(*at, Color32::WHITE);
            }
            if let Some(preview) = &preview {
                painter.add(Shape::closed_line(preview.clone(), Outline::new(1.5, Color32::from_rgb(230, 120, 40))));
                for at in preview {
                    square(*at, Color32::from_rgb(230, 120, 40));
                }
            }
            #[cfg(test)]
            {
                self.frame_handles = handles.unwrap_or_default();
                self.frame_preview = preview.and_then(|preview| preview.try_into().ok());
            }
        }
    }

    /// The Unity grid, where it is shown.
    fn paint_grid(&mut self, shown: Shown) {
        let Shown { response, painter, shot, tools, .. } = shown;
        let rect = response.rect;
        let center = response.rect.center();
        // The Unity grid lies in the scene, on the plane where depth is 0: a square for each of
        // Unity's units, from the scene's middle, whose two lines through it are stronger.
        #[cfg(test)]
        self.unity_lines.clear();
        if let (Some(unit), Some(shot)) = (self.input.unity_grid.filter(|unit| *unit > 0.0), shot) {
            self.paint_unity_grid(painter, rect, center, shot, tools.frame, unit);
        }
    }

    /// The mask, the guides and the texts that are burned in, on the camera's frame.
    fn paint_frame_guides(&mut self, shown: Shown) {
        let Shown { painter, shot, settings, corners, .. } = shown;
        // The guides lie on the camera's frame: the paper, or in the flat view its outline.
        if !self.input.black && (shot.is_some() || !self.flat) {
            let frame = self.camera_outline.filter(|_| self.flat).unwrap_or(corners);
            let frame_aspect = f64::from(settings.width) / f64::from(settings.height.max(1));
            // The mask first, under the lines: what is outside the picture's shape is dimmed.
            let bands = self.input.aspect_mask.map_or(Vec::new(), |aspect| mask_bands(aspect, frame, frame_aspect));
            let theme = Theme::of(painter.ctx());
            for band in &bands {
                painter.add(Shape::convex_polygon(band.to_vec(), theme.colour(Role::Mask), Outline::NONE));
            }
            #[cfg(test)]
            {
                self.masked = bands;
            }
            let [r, g, b, _] = theme.colour(Role::Guides).to_srgba_unmultiplied();
            for line in self.input.guides.iter().flat_map(|guide| guide_lines(*guide, frame)) {
                painter.add(Shape::line(line, Outline::new(1.0, Color32::from_rgba_unmultiplied(r, g, b, iskra_export::burn::GUIDE_ALPHA))));
            }
            for guide in self.input.user_guides.iter().filter(|guide| guide.shown) {
                let [r, g, b] = guide.colour;
                for line in own_guide_lines(guide.kind, frame, frame_aspect) {
                    painter.add(Shape::line(line, Outline::new(1.0, Color32::from_rgba_unmultiplied(r, g, b, iskra_export::burn::OWN_GUIDE_ALPHA))));
                }
            }
            #[cfg(test)]
            self.burned_drawn.clear();
            if let Some((burn, name, counter)) = self.input.burned.clone() {
                self.paint_burned(painter, frame, &burn, name.as_deref(), &counter);
            }
        }
    }

    /// The bones of the layer in hand, the emitter of the particles picked, and the other
    /// chains faint.
    fn paint_rig(&mut self, shown: Shown) {
        let Shown { painter, shot, layer, tools, tooling, .. } = shown;
        if let (Tool::Bones | Tool::Transform, true, Some(shot)) = (tools.tool, tooling, shot) {
            self.paint_bones(painter, shot, layer, tools);
        }
        if let Some(shot) = shot {
            self.paint_emitter(painter, shot, tools.frame);
        }
        if let (true, true, Some(shot)) = (self.input.bones_always, tooling, shot) {
            let whole = layer.filter(|_| tools.tool == Tool::Bones);
            self.paint_faint_bones(painter, shot, whole, tools);
        } else {
            self.faint_chains.clear();
        }
    }

    /// The outline of the view while what is changed is keyed, and the Zoom tool's box.
    fn paint_edges(&mut self, shown: Shown) {
        let Shown { response, painter, .. } = shown;
        #[cfg(test)]
        {
            self.animating_outline = None;
        }
        if self.input.animating {
            // On the view's very edge, laid inside it.
            let outline = response.rect;
            painter.rect_stroke(outline, 0.0, Outline::new(2.0, Theme::of(painter.ctx()).colour(Role::Animate)), egui::StrokeKind::Inside);
            #[cfg(test)]
            {
                self.animating_outline = Some(outline);
            }
        }
        if let Some(Zooming { from, to, boxing: true, .. }) = self.zooming {
            // Dark, as the selection's.
            painter.rect_stroke(egui::Rect::from_two_pos(from, to), 0.0, Outline::new(1.0, Color32::from_gray(30)), egui::StrokeKind::Middle);
        }
    }

    /// The pivot of the peg in hand, and the handle that turns it.
    fn paint_pivot(&mut self, shown: Shown) {
        let Shown { ui, response, painter, shot, peg, tools, tooling, panning, .. } = shown;
        let center = response.rect.center();
        #[cfg(test)]
        {
            self.pivot_on_screen = None;
        }
        let handled = shot.filter(|_| tooling).and_then(|shot| self.peg_handles(center, shot, peg?, tools.frame));
        if let (Tool::Transform | Tool::Camera, Some((pivot, handle))) = (tools.tool, handled) {
            #[cfg(test)]
            {
                self.pivot_on_screen = Some(pivot);
            }
            // Elsewhere than where a press turns or skews, the pointer moves the peg.
            if response.hovered() && !panning && (tools.tool != Tool::Transform || self.hover_handle.is_none()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
            }
            // Dark, like the selection's outline; a temporary pivot is orange.
            let temporary = tools.tool == Tool::Transform && self.temp_pivot.is_some_and(|(of, _)| Some(of) == peg);
            let dark = if temporary { Color32::from_rgb(230, 120, 20) } else { Color32::from_gray(30) };
            let pen = Outline::new(1.0, dark);
            if self.round_handle(peg) {
                painter.line_segment([pivot, handle], pen);
            }
            painter.circle_stroke(pivot, 6.0, pen);
            painter.line_segment([pivot - egui::vec2(9.0, 0.0), pivot + egui::vec2(9.0, 0.0)], pen);
            painter.line_segment([pivot - egui::vec2(0.0, 9.0), pivot + egui::vec2(0.0, 9.0)], pen);
            if self.round_handle(peg) {
                painter.circle(handle, 4.5, Color32::WHITE, Outline::new(1.0, Color32::from_gray(30)));
            }
        }
    }

    /// The box round what the peg carries: a square on each corner and each side scales it.
    fn paint_carried_box(&mut self, shown: Shown) {
        let Shown { response, painter, shot, tools, tooling, .. } = shown;
        let center = response.rect.center();
        #[cfg(test)]
        self.scale_handles.clear();
        let boxed = shot.filter(|_| tooling).zip(self.scale_box);
        if let Some(handles) = boxed.and_then(|(shot, (peg, bounds))| self.box_on_screen(center, shot, peg, tools.frame, bounds)) {
            let dark = Color32::from_gray(30);
            let outline: Vec<Pos2> = handles[..4].iter().chain(&handles[..1]).copied().collect();
            painter.add(Shape::line(outline, Outline::new(1.0, dark)));
            for at in handles {
                painter.rect(egui::Rect::from_center_size(at, egui::vec2(7.0, 7.0)), 0.0, Color32::WHITE, Outline::new(1.0, dark), egui::StrokeKind::Middle);
            }
            #[cfg(test)]
            self.scale_handles.extend(handles);
            // Where a press turns the peg, the pointer is a curved arrow.
            if let (Tool::Transform, Some(Handle::Rotate), Some(at)) = (tools.tool, self.hover_handle, self.pointer) {
                paint_turn_cursor(painter, at, self.turn_facing);
            }
        }
    }

    /// The path of the peg in hand, with its keyframes and the handles that bend it.
    fn paint_motion_path(&mut self, shown: Shown) {
        let Shown { response, painter, shot, peg, tools, tooling, .. } = shown;
        let center = response.rect.center();
        #[cfg(test)]
        {
            (self.path_keys, self.bend_dots, self.path_dots, self.path_picked) = (Vec::new(), None, Vec::new(), Vec::new());
        }
        let pathed = shot.filter(|_| tooling).and_then(|shot| Some((shot, shot.peg(peg?)?)));
        if let (Tool::Transform | Tool::Camera, Some((shot, peg))) = (tools.tool, pathed) {
            let dark = Color32::from_gray(30);
            // While an in-between is slid along it, the path's dots are as the drag has them.
            let sliding = self.peg_drag.or(self.peg_held).filter(|drag| drag.peg == peg.id).and_then(|drag| match drag.grab {
                Grab::Tween { key, .. } => Some(key),
                _ => None,
            });
            let charted = sliding.zip(self.tween.as_ref()).map(|(key, (_, now))| {
                let mut charted = peg.clone();
                charted.animation.position.set_chart(key, now);
                charted
            });
            let path = self.peg_path(center, shot, charted.as_ref().unwrap_or(peg), tools.frame);
            let line: Vec<Pos2> = path.iter().map(|(_, at, _)| *at).collect();
            painter.add(Shape::line(line, Outline::new(1.0, dark)));
            // A dot a frame shows the spacing; a square is a keyframe, filled on the playhead,
            // and in the accent where it is picked on the timeline, as its mark there is.
            let accent = Theme::of(painter.ctx()).accent;
            for (frame, at, key) in &path {
                if *key {
                    let picked = self.input.picked_path_keys.contains(&(peg.id, *frame));
                    let fill = match (picked, *frame == tools.frame) {
                        (true, _) => accent,
                        (false, true) => dark,
                        (false, false) => Color32::WHITE,
                    };
                    painter.rect(egui::Rect::from_center_size(*at, egui::vec2(7.0, 7.0)), 0.0, fill, Outline::new(1.0, dark), egui::StrokeKind::Middle);
                    #[cfg(test)]
                    if picked {
                        self.path_picked.push(*frame);
                    }
                } else {
                    painter.circle_filled(*at, 2.0, dark);
                }
            }
            // The handles that bend the path, in the accent's orange, as a curve's are: of the
            // keyframe on this frame and of those picked.
            let bent: Vec<_> = self.bent_keys(peg, tools.frame).into_iter().filter_map(|key| self.bend_handles(center, shot, peg, key)).collect();
            for (key, into, out) in &bent {
                for end in [*into, *out].into_iter().filter(|end| (*end - *key).length() > 1.0) {
                    painter.line_segment([*key, end], Outline::new(1.2, accent));
                    painter.circle(end, 3.5, Color32::WHITE, Outline::new(1.5, accent));
                }
            }
            #[cfg(test)]
            let handles = bent.first().copied();
            #[cfg(test)]
            {
                self.path_keys = path.iter().filter(|(.., key)| *key).map(|(frame, at, _)| (*frame, *at)).collect();
                self.path_dots = path.iter().filter(|(.., key)| !*key).map(|(frame, at, _)| (*frame, *at)).collect();
                self.bend_dots = handles.map(|(_, into, out)| (into, out));
            }
        }
    }

    /// The handles of what the Points, Gradient and Text tools have in hand on the drawing.
    fn paint_shapes_handles(&mut self, shown: Shown) {
        let Shown { ui, response, painter, shot, layer, tools, tooling, .. } = shown;
        let center = response.rect.center();
        // The point editor's points and handles over the drawing.
        if tools.tool == Tool::Points
            && tooling
            && let Some(shot) = shot
            && let Some(layer) = layer.and_then(|id| shot.layer(id))
            && let Some(space) = self.drawing_space(&Placement::of(&self.posed(shot), layer, tools.frame, self.flat), center)
        {
            let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
            let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
            self.points.paint(painter, layer, tools.frame, tools.art, &map, Theme::of(ui.ctx()).accent);
        }
        // The Gradient/Texture tool's handles on the area shown.
        if tools.tool == Tool::Gradient
            && tooling
            && let Some(shot) = shot
            && let Some(layer) = layer.and_then(|id| shot.layer(id))
            && let Some(space) = self.drawing_space(&Placement::of(&self.posed(shot), layer, tools.frame, self.flat), center)
        {
            let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
            let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
            self.placing.paint(painter, &map, Theme::of(ui.ctx()).accent);
        }
        // The Text tool's boxes, the one typed in with its cursor.
        if tools.tool == Tool::Text
            && tooling
            && let Some(shot) = shot
            && let Some(layer) = layer.and_then(|id| shot.layer(id)).filter(|layer| layer.text)
            && let Some(space) = self.drawing_space(&Placement::of(&self.posed(shot), layer, tools.frame, self.flat), center)
        {
            let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
            let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
            self.text.paint(ui, painter, layer, tools.frame, &map, Theme::of(ui.ctx()).accent);
        }
    }

    /// The brush outline under the pointer.
    fn paint_brush(&mut self, shown: Shown, brush: &iskra_drawing::InHand) {
        let Shown { ui, response, painter, shot, layer, tools, tooling, panning, .. } = shown;
        // Only where there is something to draw on: not between shots, nor with a peg selected.
        let brushing = |_: &Pos2| tooling && !panning && layer.is_some() && matches!(tools.tool, Tool::Brush | Tool::Eraser | Tool::Shape);
        if let Some(pointer) = response.hover_pos().filter(brushing) {
            let vector = shot.zip(layer).and_then(|(shot, layer)| shot.layer(layer)).is_some_and(|layer| draws_vector(layer, tools));
            let size = if vector { brush.vector.brush.size } else { brush.raster.brush.size };
            painter.circle_stroke(pointer, size * self.view.zoom / 2.0, Outline::new(1.0, Color32::from_gray(128)));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }

    /// Where the bucket has been dragged, until it is let go and fills.
    fn paint_fill_trail(&mut self, shown: Shown) {
        let Shown { painter, tools, tooling, .. } = shown;
        if tools.tool == Tool::Fill && tooling && self.fill_drag.len() > 1 {
            let trail: Vec<Pos2> = self.fill_drag.iter().map(|(pos, _)| *pos).collect();
            painter.add(Shape::line(trail.clone(), Outline::new(3.0, Color32::from_black_alpha(120))));
            painter.add(Shape::line(trail, Outline::new(1.0, Color32::WHITE)));
        }
    }

    /// The pointer over the picture: a cross for what takes a spot, or the tool's icon.
    fn point_with_tool(&mut self, shown: Shown) {
        let Shown { ui, response, layer, tools, tooling, panning, .. } = shown;
        if matches!(tools.tool, Tool::Fill | Tool::Eyedropper) && tooling && layer.is_some() && !panning && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        // The pointer is the tool's icon where the tool works on what is under it, unless a
        // handle has a pointer of its own there: a turn, a scale.
        let needs_layer = tools.tool != Tool::Camera;
        #[cfg(test)]
        {
            self.pointer_icon = None;
        }
        if let Some((icon, hot)) = tool_pointer(tools.tool).filter(|_| self.input.tool_pointers && tooling && !panning && (layer.is_some() || !needs_layer))
            && let Some(pointer) = response.hover_pos()
            && ui.ctx().output(|o| match o.cursor_icon {
                egui::CursorIcon::Default | egui::CursorIcon::Crosshair => true,
                // The camera is moved by a drag anywhere: its icon in place of the Move pointer.
                egui::CursorIcon::Move => tools.tool == Tool::Camera,
                _ => false,
            })
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            // In black, as a system's pointer is, with a white halo round it so that it is seen
            // over dark art too, and a soft shadow down and to the right, as the system's arrow
            // has: the icon in faint black a little off several ways, then in white a point off
            // each way, under the black.
            let ink = Color32::BLACK;
            let at = pointer - egui::vec2(hot[0], hot[1]) * (POINTER_SIZE / 24.0);
            egui::Area::new(egui::Id::new("tool pointer")).order(egui::Order::Tooltip).fixed_pos(at).interactable(false).show(ui.ctx(), |ui| {
                let (place, _) = ui.allocate_exact_size(egui::vec2(POINTER_SIZE, POINTER_SIZE), egui::Sense::hover());
                let shadow = crate::icons::image(icon, POINTER_SIZE, Color32::from_black_alpha(40));
                for (x, y) in [(1.0, 1.5), (2.0, 2.5), (0.5, 2.5), (2.0, 1.0), (1.5, 3.0), (3.0, 2.0)] {
                    shadow.clone().paint_at(ui, place.translate(egui::vec2(x, y)));
                }
                let halo = crate::icons::image(icon, POINTER_SIZE, Color32::WHITE);
                for (x, y) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                    halo.clone().paint_at(ui, place.translate(egui::vec2(x, y)));
                }
                crate::icons::image(icon, POINTER_SIZE, ink).paint_at(ui, place);
            });
            #[cfg(test)]
            {
                self.pointer_icon = Some(icon);
            }
        }
    }
}

/// The icon a tool's pointer is, and its point that acts, in the icon's 24 units: the
/// eyedropper's tip, the drop the bucket pours, the middle of the others.
fn tool_pointer(tool: Tool) -> Option<(&'static str, [f32; 2])> {
    match tool {
        Tool::Cutter => Some(("scissors", [12.0, 12.0])),
        Tool::Fill => Some(("paint-bucket", [20.0, 20.0])),
        Tool::Eyedropper => Some(("eyedropper", [4.0, 20.0])),
        Tool::Camera => Some(("camera", [12.0, 12.0])),
        Tool::Bones => Some(("bones", [12.0, 12.0])),
        _ => None,
    }
}
