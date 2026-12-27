//! Moving the view, whatever the tool: panning, zooming and turning it, following what is in
//! hand, and shifting the onion skin; and the Zoom tool.

use egui::{Key, PointerButton, Pos2};
use iskra_model::{LayerId, PegId, Shot};

use super::{CLICK_SLOP, Tool, Tools, Viewport};
use crate::onion::Display;

/// How much a notch of a mouse wheel zooms.
const WHEEL_ZOOM: f32 = 1.2;

/// How much a drag that zooms zooms a point of the screen it goes right or down: left or up,
/// it zooms out as much.
const DRAG_ZOOM: f32 = 0.01;

/// The Zoom tool's press: where it began and where the pointer is now, on screen, whether
/// it has moved far enough to be a drag, and whether it draws a box.
#[derive(Clone, Copy, Debug)]
pub(super) struct Zooming {
    pub(super) from: Pos2,
    pub(super) to: Pos2,
    moved: bool,
    pub(super) boxing: bool,
}

impl Viewport {
    /// Move the view as is asked, whatever the tool. Returns whether it has the pen: the view is
    /// being panned or zoomed by a drag, or the onion skin shifted.
    pub(super) fn navigate(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: Option<&Shot>,
        layer: Option<LayerId>,
        peg: Option<PegId>,
        tools: &Tools,
        display: &mut Display,
    ) -> bool {
        let panning = self.pan_and_zoom(ui, response);
        self.follow(response, shot, layer, peg, tools.frame, display.follow);
        panning || self.shift_and_trace(ui, response, tools, display)
    }

    /// A trackpad's scroll pans and a mouse wheel zooms, pinch zooms, a two-finger twist
    /// rotates, and dragging with Space held or with the middle button pans; with Space and Cmd
    /// held, a drag zooms. Returns whether Space or the middle button is held for it.
    fn pan_and_zoom(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let center = response.rect.center();
        let (spacebar, command) = ui.input(|i| (i.key_down(Key::Space), i.modifiers.command));
        let panning = spacebar || ui.input(|i| i.pointer.button_down(PointerButton::Middle));
        self.pointer = response.hover_pos();
        if let Some(pointer) = response.hover_pos() {
            let (scroll, wheel, zoom, twist) = ui.input(|i| (scrolled(i), wheeled(i), i.zoom_delta(), i.multi_touch().map_or(0.0, |t| t.rotation_delta)));
            self.view.pan += scroll;
            let zoom = zoom * WHEEL_ZOOM.powf(wheel);
            if zoom != 1.0 {
                self.view.zoom_about(center, pointer, zoom);
            }
            if twist != 0.0 {
                self.view.rotate_about(center, pointer, twist);
            }
            if spacebar && !response.is_pointer_button_down_on() {
                ui.ctx().set_cursor_icon(if command { egui::CursorIcon::ZoomIn } else { egui::CursorIcon::Grab });
            }
        }
        if panning && response.is_pointer_button_down_on() {
            let delta = ui.input(|i| i.pointer.delta());
            if spacebar && command {
                // About where the drag began.
                let from = *self.zoom_from.get_or_insert(response.interact_pointer_pos().unwrap_or(center));
                self.view.zoom_about(center, from, drag_zoom(delta));
                ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
            } else {
                self.view.pan += delta;
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        if !response.is_pointer_button_down_on() {
            self.zoom_from = None;
        }
        panning
    }

    /// Following the layer in hand, or the peg: on another frame, or another layer, the view
    /// is panned to bring the pivot of the peg that carries it to the middle; never while
    /// something is drawn or dragged, until it is let go.
    fn follow(&mut self, response: &egui::Response, shot: Option<&Shot>, layer: Option<LayerId>, peg: Option<PegId>, frame: u32, following: bool) {
        let followed = shot.and_then(|shot| layer.and_then(|layer| shot.layer(layer)?.parent).or(peg)).map(|peg| (peg, frame));
        if !following {
            self.followed = None;
        } else if followed != self.followed && self.stroke.is_none() && !response.is_pointer_button_down_on() {
            if let Some(at) = shot.zip(followed).and_then(|(shot, (peg, frame))| self.pivot_in_scene(shot, peg, frame)) {
                self.view.centre_on(at);
            }
            self.followed = followed;
        }
    }

    /// Shift-and-trace: with the onion skin on, Alt-drag moves the onion-skinned drawings and
    /// Alt-Shift-drag turns them: all together, or the one that is chosen in the panel. Returns
    /// whether Alt is held for it.
    fn shift_and_trace(&self, ui: &egui::Ui, response: &egui::Response, tools: &Tools, display: &mut Display) -> bool {
        let (alt, shift_key) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        // Not with the Bones tool, where Alt stretches the bone that is dragged.
        let shifting = display.onion && alt && tools.tool != Tool::Bones;
        if shifting && response.is_pointer_button_down_on() {
            let delta = ui.input(|i| i.pointer.delta());
            // One drawing's own move is made before the move of all, which may have turned it.
            let turned = if display.shifting.is_some() { display.shift.rotation as f32 } else { 0.0 };
            let moves = display.shift_in_hand();
            if shift_key {
                moves.rotation += f64::from(delta.x) * 0.005;
            } else {
                let moved = egui::emath::Rot2::from_angle(-self.view.rotation - turned) * delta / self.view.zoom;
                moves.offset[0] += f64::from(moved.x);
                moves.offset[1] += f64::from(moved.y);
            }
        }
        shifting
    }

    /// The Zoom tool: a drag right or down zooms in about where it began, left or up out; a
    /// click steps in about where it is, with Alt out; with Shift, a drag draws a box that is
    /// zoomed to fill the viewport once it is let go.
    pub(super) fn zoom_input(&mut self, ui: &egui::Ui, response: &egui::Response, panning: bool) {
        let (rect, alt) = (response.rect, ui.input(|i| i.modifiers.alt));
        if panning {
            self.zooming = None;
            return;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(if alt { egui::CursorIcon::ZoomOut } else { egui::CursorIcon::ZoomIn });
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(at) = response.interact_pointer_pos()
        {
            let boxing = ui.input(|i| i.modifiers.shift);
            self.zooming = Some(Zooming { from: at, to: at, moved: false, boxing });
        }
        let Some(mut zooming) = self.zooming else { return };
        if let Some(now) = response.interact_pointer_pos() {
            let delta = now - zooming.to;
            zooming.to = now;
            let was = zooming.moved;
            zooming.moved |= (now - zooming.from).length() >= CLICK_SLOP;
            // Once it is a drag, and from what it moves after; not the slop it took to be one.
            if was && !zooming.boxing {
                self.view.zoom_about(rect.center(), zooming.from, drag_zoom(delta));
            }
        }
        if response.is_pointer_button_down_on() {
            self.zooming = Some(zooming);
            return;
        }
        self.zooming = None;
        match zooming {
            Zooming { moved: false, from, .. } => self.view.step_about(rect.center(), from, !alt),
            Zooming { boxing: true, from, to, .. } => self.view.zoom_to(rect, egui::Rect::from_two_pos(from, to)),
            _ => {}
        }
    }
}

/// What a drag that zooms by `delta` on screen zooms by: in to the right and down.
pub(super) fn drag_zoom(delta: egui::Vec2) -> f32 {
    (DRAG_ZOOM * (delta.x + delta.y)).exp()
}

/// How far a trackpad scrolled the view this frame, in screen points. A mouse wheel's scroll,
/// which is in lines, is not here: it zooms. Nor is one with Cmd held, which egui makes a zoom.
pub(crate) fn scrolled(input: &egui::InputState) -> egui::Vec2 {
    let mut by = egui::Vec2::ZERO;
    for event in &input.events {
        if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, modifiers, .. } = event
            && !modifiers.command
        {
            // With Shift, a scroll goes across, as egui has it elsewhere.
            by += if modifiers.shift { egui::vec2(delta.x + delta.y, 0.0) } else { *delta };
        }
    }
    by
}

/// How many notches a mouse wheel turned this frame: forward, away from the hand, more than 0.
pub(crate) fn wheeled(input: &egui::InputState) -> f32 {
    let mut notches = 0.0;
    for event in &input.events {
        if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, .. } = event
            && !modifiers.command
        {
            notches += delta.x + delta.y;
        }
    }
    notches
}
