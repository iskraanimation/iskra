//! Which tool has the pen, and what it asks for. What each does with it is in its own file.

use std::sync::Arc;

use egui::Pos2;
use iskra_drawing::Rect as PixelRect;
use iskra_model::{ArtContent, ArtLayerKind, Layer, LayerId, Palette, PegId, Shape as Drawn, Shot};
use serde_json::{Value, json};

use super::pegs::Grab;
use super::selection::{PIECE_REACH, whole};
use super::{Click, Found, Placement, Tool, Tools, Viewport, draws_vector, set_handle_cursor, warp_of};
use crate::onion::Display;
use crate::select::{Handle, Selection};
use crate::stylus::PenSample;

/// A command of the engine, with its parameters, if one is asked for.
type Command = Option<(&'static str, Value)>;

/// What a tool is given to work with, for a frame of the viewport.
#[derive(Clone, Copy)]
pub(super) struct Given<'a> {
    pub response: &'a egui::Response,
    /// The shot as the project has it.
    pub shot: Option<&'a Shot>,
    pub layer: Option<LayerId>,
    pub peg: Option<PegId>,
    pub tools: &'a Tools,
    pub brush: &'a iskra_drawing::InHand,
    pub pen: Option<PenSample>,
    pub display: &'a Display,
    pub settings: &'a iskra_model::Settings,
    pub colours: &'a Arc<Palette>,
    /// The view has the pen, and no tool.
    pub panning: bool,
}

/// What is said where a tool is used with no layer selected.
pub(crate) const NO_LAYER: &str = "Select a layer to draw on: in the timeline, or with a click of the Select or the Transform tool on its drawing";

impl Viewport {
    /// Let go of what is not of the tool, the layer or the frame in hand any more, and of what the
    /// last frame's drags left, which the project has by now.
    pub(super) fn put_away(&mut self, layer: Option<LayerId>, peg: Option<PegId>, tools: &Tools) {
        // A selection belongs to one drawing: it goes when the tool, layer or frame changes.
        // What a command of the last frame was to carry to where it landed is there by now.
        self.carried = None;
        self.hover_handle = None;
        self.bone_hover = false;
        if self.selection.as_ref().is_some_and(|s| tools.tool != Tool::Select || Some(s.layer) != layer || s.frame != tools.frame) {
            (self.selection, self.drag) = (None, None);
        }
        if self.selection.is_none() || !tools.all_layers {
            self.also.clear();
        }
        if !matches!(tools.tool, Tool::Transform | Tool::Camera) {
            self.peg_drag = None;
        }
        // The temporary pivot goes with the switch, and when another layer or peg is taken.
        if !tools.temp_pivot || (tools.tool == Tool::Transform && self.temp_for != (layer, peg)) {
            self.temp_pivot = None;
        }
        if tools.tool == Tool::Transform {
            self.temp_for = (layer, peg);
        }
        if tools.tool != Tool::Fill {
            self.fill_live = None;
        }
        if tools.tool != Tool::Camera {
            self.frame_drag = None;
        }
        if !matches!(tools.tool, Tool::Bones | Tool::Transform) {
            self.bone_drag = None;
        }
        // What the last frame's drag asked for is in the project by now.
        self.bone_held = None;
        self.control_held = None;
        self.control_moved = None;
        if self.peg_held.take().is_some() {
            self.peg_along.clear();
        }
    }

    /// Hand the pen to what has it, and give back the command it asks for: a Pose Control or a
    /// guide by its handle, whatever the tool; else the tool. The order is what matters here:
    /// the first that has it keeps it.
    pub(super) fn ask_tools(&mut self, ui: &mut egui::Ui, given: Given) -> Command {
        let Given { response, shot, layer, peg, tools, panning, .. } = given;
        self.resting = shot.zip(layer).and_then(|(shot, layer)| shot.layer(layer)?.deformer).filter(|_| tools.rest());
        // The layer in hand as its bones bend it, for the pen to be taken back through. Not
        // while the Bones tool lays a chain at rest, when the drawing is shown as it was drawn.
        self.bend = shot.and_then(|shot| {
            let (layer, posed) = (shot.layer(layer?)?, self.posed(shot));
            warp_of(&posed, layer, tools.frame, !tools.rest())
        });
        // The Transform tool's box, round what its peg carries.
        self.scale_box = match (tools.tool, shot, peg) {
            (Tool::Transform, Some(shot), Some(peg)) => self.carried_box(shot, peg, tools.frame).map(|bounds| (peg, bounds)),
            _ => None,
        };
        // The guide in hand has the pen while one of its handles is dragged.
        let guiding = if self.input.look_only { None } else { self.guide_input(response, shot, tools, panning) };
        // A Pose Control has the pen, whatever the tool, while its point is dragged; but for
        // one carried by the Transform tool's peg, which moves with the peg.
        self.control_pegs = match (tools.tool, peg) {
            (Tool::Transform, Some(peg)) => std::iter::once(peg).chain(self.input.with_pegs.iter().copied()).collect(),
            _ => Vec::new(),
        };
        let controlling = match shot {
            Some(shot) if !self.input.look_only && guiding.is_none() && self.peg_drag.is_none() && self.bone_drag.is_none() && self.stroke.is_none() => {
                // Its name dragged moves it; elsewhere on it, its point.
                match self.control_move_input(ui, response, shot, tools.frame, panning) {
                    Some(moved) => Some(moved),
                    None => self.control_input(ui, response, shot, tools.frame, panning),
                }
            }
            _ => None,
        };
        match (tools.tool, shot) {
            _ if self.input.look_only => {
                (self.stroke, self.marquee, self.peg_drag, self.bone_drag, self.control_drag) = (None, None, None, None, None);
                None
            }
            _ if controlling.is_some() => {
                (self.stroke, self.marquee) = (None, None);
                controlling.flatten()
            }
            _ if guiding.is_some() => {
                (self.stroke, self.marquee) = (None, None);
                guiding.flatten()
            }
            (Tool::Bones, Some(shot)) => self.ask_bones(ui, given, shot),
            (Tool::Bones, None) => None,
            (Tool::Zoom, _) => {
                (self.stroke, self.marquee) = (None, None);
                self.zoom_input(ui, response, panning);
                None
            }
            (Tool::Transform | Tool::Camera, Some(shot)) => self.ask_transform(ui, given, shot),
            (Tool::Transform | Tool::Camera, None) => None,
            // A locked layer is looked at, not drawn on.
            _ if self.input.locked.is_some() => {
                self.ask_locked(given);
                None
            }
            _ => self.ask_on_layer(ui, given),
        }
    }

    /// The Bones tool.
    fn ask_bones(&mut self, ui: &egui::Ui, given: Given, shot: &Shot) -> Command {
        let Given { response, layer, tools, panning, .. } = given;
        let center = response.rect.center();
        let shift_key = ui.input(|i| i.modifiers.shift);
        (self.stroke, self.marquee) = (None, None);
        // The bones of a locked layer stay as they are.
        let free = layer.filter(|layer| !self.input.fenced.contains(layer));
        let asked = self.bone_input(ui, response, shot, free, tools, panning);
        // A click on no part of the chain selects the layer whose drawing is under
        // it, as the Transform tool's does; on nothing it keeps the layer in hand.
        if let Some(at) = self.click(response, panning)
            && !self.bone_hit
        {
            let under = self.layer_under(shot, center, at, tools.frame).filter(|under| Some(*under) != layer);
            self.output.click = under.map(|layer| Click::Layer { layer, more: shift_key, bones: None });
        }
        asked
    }

    /// The Transform tool, on the bones of the layer in hand or on its peg; and the Camera tool.
    fn ask_transform(&mut self, ui: &egui::Ui, given: Given, shot: &Shot) -> Command {
        let Given { response, layer, peg, tools, settings, panning, .. } = given;
        let center = response.rect.center();
        let rect = response.rect;
        let shift_key = ui.input(|i| i.modifiers.shift);
        (self.stroke, self.marquee) = (None, None);
        // The Transform tool poses the bones of the layer in hand: a press on a bone, a
        // joint or a handle of them takes it, and one anywhere else is the peg's, or
        // nothing's where the bones are what is selected. It is
        // tried only as the press begins, so that the peg dragged over a joint stays.
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        let transforming = tools.tool == Tool::Transform;
        if transforming && pressed {
            self.bone_hit = false;
        }
        let posing = transforming && self.peg_drag.is_none() && (self.bone_drag.is_some() || pressed || !response.is_pointer_button_down_on());
        // The bones of a locked layer stay as they are; nor is there a peg to move by way of it.
        let free = layer.filter(|layer| !self.input.fenced.contains(layer));
        let posed = if posing { self.bone_input(ui, response, shot, free, tools, panning) } else { None };
        if let Some(why) = self.input.locked.filter(|_| transforming && layer.is_some() && free.is_none() && peg.is_none() && response.hovered()) {
            response.clone().on_hover_text_at_pointer(why);
        }
        let bones_have_it = self.bone_drag.is_some() || posed.is_some();
        // A click with the Transform tool selects the bones under it, those of the layer in hand
        // or a chain drawn faint, with *Peg Selection* on too; else the layer whose drawing is
        // under it: the topmost that is painted there. On the box round what the selected peg
        // carries, its sides and corners and their handles too, which only a drag takes: a small
        // part that lies on a large peg's box is selected there.
        let boxed = |grab: Grab| matches!(grab, Grab::Move | Grab::Rotate | Grab::Scale { .. } | Grab::Skew { .. });
        if transforming
            && let Some(at) = self.click(response, panning)
            && self.peg_drag.is_none_or(|drag| boxed(drag.grab))
        {
            let whole = layer.and_then(|id| self.worked_on(shot, shot.layer(id)?, tools));
            let hit = if self.bone_hit { layer.zip(whole) } else { self.faint_under(shot, whole, at) };
            let bones = hit.map(|(_, bones)| bones);
            let under = hit.map(|(layer, _)| layer).or_else(|| self.layer_under(shot, center, at, tools.frame));
            // With Shift, a click on nothing lets nothing go; nor does one on a control
            // the peg in hand carries, which is the peg's as its drawings are.
            let on_control = under.is_none() && self.control_under(rect, shot, tools.frame, at, true).is_some();
            self.output.click = match under {
                // With Shift, a click on the bones in hand is the pose's alone.
                _ if self.bone_hit && shift_key => None,
                // Bones selected stay so at a click beside them on the drawing they bend: a
                // joint was missed, and the next drag is meant for it too.
                Some(under) if bones.is_none() && self.input.bones_picked && !shift_key && Some(under) == layer => None,
                Some(layer) => Some(Click::Layer { layer, more: shift_key, bones }),
                None => (!shift_key && !on_control).then_some(Click::Nothing),
            };
        }
        if tools.tool != Tool::Transform {
            self.press = None;
        }
        // The Camera tool's frame has the pen while one of its corners is dragged.
        let half = [f64::from(settings.width) / 2.0, f64::from(settings.height) / 2.0];
        let framing = if tools.tool == Tool::Camera { self.frame_input(ui, response, shot, peg, tools.frame, half, panning) } else { None };
        let asked = match framing {
            Some(done) => done,
            None if bones_have_it => posed,
            None => {
                let (even, pivoting, spot) = (tools.uniform != shift_key, tools.pivot && transforming, tools.temp_pivot && transforming);
                self.peg_input(ui, response, shot, peg, tools.frame, panning, even, pivoting, spot, tools.squash && transforming)
            }
        };
        // Over a bone, a point or a handle the pointer is the tool's, as over what a peg moves:
        // a press there is theirs, whatever of the peg's box is under it. Not while the shot
        // plays, when they are not drawn.
        if self.bone_hover && self.peg_drag.is_none() && !self.input.playing {
            self.hover_handle = Some(Handle::Move);
            set_handle_cursor(ui.ctx(), self.hover_handle);
        }
        asked
    }

    /// On a layer that is not to be drawn on, a click can still pick another, and why is said.
    fn ask_locked(&mut self, given: Given) {
        let Given { response, shot, layer, tools, panning, .. } = given;
        let center = response.rect.center();
        (self.stroke, self.marquee, self.selection, self.drag, self.lassoing) = (None, None, None, None, None);
        // The Select tool's click still picks a drawing that is seen, on another layer,
        // as the Transform tool's does: it is selected whole once its layer is in hand.
        if tools.tool == Tool::Select
            && let (Some(shot), Some(at)) = (shot, self.click(response, panning))
            && let Some(under) = self.layer_under(shot, center, at, tools.frame).filter(|under| Some(*under) != layer)
        {
            self.output.click = Some(Click::Layer { layer: under, more: false, bones: None });
            self.whole_pending = Some(under);
        }
        if let Some(why) = self.input.locked.filter(|_| response.hovered()) {
            response.clone().on_hover_text_at_pointer(why);
        }
    }

    /// The tools that work on the drawing in hand.
    fn ask_on_layer(&mut self, ui: &mut egui::Ui, given: Given) -> Command {
        let Given { response, shot, layer, tools, brush, pen, display, panning, .. } = given;
        let current = shot.and_then(|shot| {
            let layer = shot.layer(layer?)?;
            Some((layer, Placement::of(&self.posed(shot), layer, tools.frame, self.flat)))
        });
        // With no layer selected there is nothing to draw on, and the pointer says so. The
        // Select tool's click takes the layer whose drawing is under it.
        if shot.is_some() && current.is_none() && tools.tool != Tool::Select && response.hovered() && !panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            response.clone().on_hover_text_at_pointer(NO_LAYER);
        }
        match tools.tool {
            Tool::Select => self.ask_select(ui, given, current),
            Tool::Cutter => {
                self.stroke = None;
                self.cutter_input(ui, response, shot, current, tools, panning)
            }
            Tool::Fill => {
                (self.stroke, self.marquee) = (None, None);
                self.fill_input(response, current, tools, pen, panning)
            }
            Tool::Points => self.ask_points(ui, given, current),
            Tool::Text => self.ask_text(ui, given, current),
            Tool::Gradient => self.ask_gradient(given, current),
            Tool::Eyedropper => {
                (self.stroke, self.marquee) = (None, None);
                match self.pick_input(response, current, tools, display, panning) {
                    Some(Ok(swatch)) => self.output.found = Some(Found::Swatch(swatch)),
                    Some(Err(colour)) => self.output.found = Some(Found::Colour(colour)),
                    None => {}
                }
                None
            }
            Tool::Shape if tools.shape == Drawn::Polyline && !pen.is_some_and(|p| p.eraser) => {
                (self.stroke, self.marquee) = (None, None);
                self.polyline_input(ui, response, current, tools, brush, panning)
            }
            _ => {
                (self.marquee, self.polyline) = (None, None);
                let _timer = crate::timings::timer("viewport: pen input");
                self.draw_input(ui, response, current, tools, brush, pen, panning)
            }
        }
    }

    /// The Select tool: what it drags, and what a click takes.
    fn ask_select(&mut self, ui: &egui::Ui, given: Given, current: Option<(&Layer, Placement)>) -> Command {
        let Given { response, shot, layer, tools, panning, .. } = given;
        let center = response.rect.center();
        self.stroke = None;
        // A drawing whose layer a click took in hand is selected whole once it is.
        if let (Some(pending), Some(current)) = (self.whole_pending, current.as_ref())
            && pending == current.0.id
        {
            (self.selection, self.whole_pending) = (whole(current.0, tools.frame, tools.selected_art()), None);
        }
        // A click, not a corner of a lasso nor with Shift or Alt, selects the
        // drawing under it whole: the topmost that is painted there.
        let combining = ui.input(|i| i.modifiers.shift || i.modifiers.alt);
        let click = self.click(response, panning).filter(|_| !combining);
        let had = self.selection.clone();
        let mut return_piece = None;
        let asked = self.select_input(ui, response, current, tools, panning);
        let piece = click.filter(|_| tools.pieces && asked.is_none()).and_then(|at| self.piece_under(given, current, at));
        let shape = click.filter(|_| tools.shapes && !tools.pieces && asked.is_none()).and_then(|at| self.shape_under(given, current, at));
        if piece.is_some() {
            return_piece = piece;
        } else if let Some((drawn, picked)) = shape {
            self.selection = Some(picked);
            if let Some(layer) = shot.and_then(|shot| shot.layer(drawn)) {
                self.fit_to_shapes(layer, tools.frame, tools.selected_art());
            }
        } else if let (Some(shot), Some(at)) = (shot, click) {
            match self.layer_under(shot, center, at, tools.frame) {
                Some(under) if Some(under) == layer => {
                    self.selection = shot.layer(under).and_then(|layer| whole(layer, tools.frame, tools.selected_art()));
                }
                Some(under) => {
                    self.output.click = Some(Click::Layer { layer: under, more: false, bones: None });
                    self.whole_pending = Some(under);
                }
                None => {}
            }
        }
        // A new selection, with *Select All Drawings*, is made on the other layers too.
        if let Some(shot) = shot.filter(|_| tools.all_layers && asked.is_none() && self.selection != had) {
            self.also = self.others_of(shot, tools.frame);
        }
        match (asked, shot) {
            (Some(("drawing.transform", params)), Some(shot)) if !self.also.is_empty() => Some(self.with_others(shot, params, tools.frame)),
            (asked, _) => asked.or(return_piece),
        }
    }

    /// With *Pieces*, a click on a vector line of the layer in hand takes the piece of it between
    /// the crossings either side, split from the rest.
    fn piece_under(&self, given: Given, current: Option<(&Layer, Placement)>, at: Pos2) -> Command {
        let Given { response, tools, .. } = given;
        let center = response.rect.center();
        let (drawn, place) = current.as_ref()?;
        let space = self.drawing_space(place, center).filter(|_| draws_vector(drawn, tools))?;
        let (on, beside) = (space.to_drawing(at), space.to_drawing(at + egui::vec2(PIECE_REACH, 0.0)));
        let reach = (beside.x - on.x).hypot(beside.y - on.y);
        let params = json!({
            "layer": drawn.id.0, "frame": tools.frame, "artLayer": tools.art, "x": on.x, "y": on.y, "reach": reach, "protect": self.protect,
        });
        Some(("drawing.splitPiece", params))
    }

    /// With *Shapes*, a click on vector art of the layer in hand takes the one shape under it
    /// whole, whatever crosses it: its layer, and the selection that takes it.
    fn shape_under(&self, given: Given, current: Option<(&Layer, Placement)>, at: Pos2) -> Option<(LayerId, Selection)> {
        let Given { response, tools, .. } = given;
        let center = response.rect.center();
        let (drawn, place) = current.as_ref()?;
        let space = self.drawing_space(place, center).filter(|_| draws_vector(drawn, tools))?;
        let drawing = &drawn.drawing_at(tools.frame)?.drawing;
        let (on, beside) = (space.to_drawing(at), space.to_drawing(at + egui::vec2(PIECE_REACH, 0.0)));
        let reach = (beside.x - on.x).hypot(beside.y - on.y);
        // The art layers the selection takes, the top first.
        let arts: Vec<&iskra_model::VectorArt> = ArtLayerKind::ALL
            .iter()
            .rev()
            .filter(|kind| tools.selected_art().takes(**kind))
            .filter_map(|kind| match drawing.layer(*kind).map(|art| &art.content) {
                Some(ArtContent::Vector(vector)) => Some(vector),
                _ => None,
            })
            .collect();
        let (at, index) = arts.iter().enumerate().find_map(|(at, art)| Some((at, art.shape_at(on, reach)?)))?;
        let others: Vec<&iskra_model::VectorArt> = arts.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, art)| *art).collect();
        let (x, y) = arts[at].own_pixel(index, &others)?;
        let lasso = iskra_model::Lasso::of_rect(PixelRect::new(x, y, x + 1, y + 1))?;
        Some((drawn.id, Selection::of_lasso(drawn.id, tools.frame, lasso)))
    }

    /// The point editor.
    fn ask_points(&mut self, ui: &egui::Ui, given: Given, current: Option<(&Layer, Placement)>) -> Command {
        let Given { response, tools, panning, .. } = given;
        let center = response.rect.center();
        (self.stroke, self.marquee) = (None, None);
        let click = self.click(response, panning);
        match (current, panning) {
            (Some((layer, place)), false) => self.drawing_space(&place, center).and_then(|space| {
                let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
                let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
                self.points.input(ui, response, click, layer, tools.frame, tools.art, &map)
            }),
            _ => None,
        }
    }

    /// The Text tool.
    fn ask_text(&mut self, ui: &mut egui::Ui, given: Given, current: Option<(&Layer, Placement)>) -> Command {
        let Given { response, tools, panning, .. } = given;
        let center = response.rect.center();
        (self.stroke, self.marquee) = (None, None);
        match current {
            Some((layer, place)) if layer.text => self.drawing_space(&place, center).and_then(|space| {
                let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
                let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
                self.text.input(ui, response, layer, tools.frame, &map, tools.swatch, panning)
            }),
            // A box typed in on a layer let go of, or on another tool, is let go.
            _ => {
                if response.hovered() {
                    response.clone().on_hover_text_at_pointer("The Text tool types on a text layer: make one with Drawing ▸ New Text Layer");
                }
                None
            }
        }
    }

    /// The Gradient/Texture tool.
    fn ask_gradient(&mut self, given: Given, current: Option<(&Layer, Placement)>) -> Command {
        let Given { response, tools, colours, panning, .. } = given;
        let center = response.rect.center();
        (self.stroke, self.marquee) = (None, None);
        let click = self.click(response, panning);
        match current {
            Some((layer, place)) => self.drawing_space(&place, center).and_then(|space| {
                let (to_screen, to_drawing) = (|at| space.to_screen(at), |pos| space.to_drawing(pos));
                let map = crate::points::Map { to_screen: &to_screen, to_drawing: &to_drawing };
                self.placing.input(response, click, layer, tools.frame, colours, &map, panning)
            }),
            None => None,
        }
    }
}
