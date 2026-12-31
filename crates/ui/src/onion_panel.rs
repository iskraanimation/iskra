//! The Onion Skin panel (plan §4.13): a slider for each step before and after the current
//! frame, how the steps are counted, how the drawings look, the pins and shift-and-trace.
//! Whether the onion skin and the light table show is switched in the viewer's bar.

use egui::{Align, Align2, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

use crate::onion::{Display, FARTHEST, Ghost, GhostPlace, OnionMode, Pin, STEPS, Step};
use crate::theme::Theme;
use crate::{IskraApp, viewport};

/// How wide a step's column is where the panel has room, and the least it is made.
const COLUMN: [f32; 2] = [22.0, 35.0];
/// How wide the names of the rows are, where the panel has room, and the least they are made.
const NAMES: [f32; 2] = [40.0, 96.0];
/// How high the sliders and their handles are.
const SLIDER: f32 = 100.0;
const HANDLE: f32 = 13.0;

/// The id of a step's `slider` or `number`, or of the `reset` between the sides.
pub(crate) fn id(what: &str, after: bool, step: usize) -> egui::Id {
    egui::Id::new(("onion skin", what, after, step))
}

/// A choice of a row: in the accent colour where it is on, and only its name where it is not.
fn choice(ui: &mut Ui, on: bool, name: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let text = RichText::new(name).color(if on { theme.accent } else { theme.text });
    ui.add(egui::Button::new(text).selected(on).frame_when_inactive(on))
}

/// A row: its `name`, ending where the names end, and what is chosen in it after that.
fn row(ui: &mut Ui, names: f32, name: &str, contents: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(vec2(names, height), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(names);
            ui.label(name);
        });
        // In a narrow panel the choices go on in the next line, under the first of them.
        ui.vertical(|ui| ui.horizontal_wrapped(contents));
    });
}

/// How opaque a step is: a slider that stands, with a flat handle. Whether it was moved.
fn slider(ui: &mut Ui, id: egui::Id, column: Rect, opacity: &mut f32) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let mut response = ui.interact(column, id, Sense::click_and_drag());
    let run = column.shrink2(vec2(0.0, HANDLE / 2.0)).y_range();
    if let Some(at) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on() || response.clicked()) {
        let set = ((run.max - at.y) / run.span()).clamp(0.0, 1.0);
        if set != *opacity {
            *opacity = set;
            response.mark_changed();
        }
    }
    let rail = Rect::from_center_size(column.center(), vec2(8.0, column.height()));
    ui.painter().rect_filled(rail, 4.0, theme.well());
    let middle = egui::pos2(column.center().x, run.max - *opacity * run.span());
    let handle = Rect::from_center_size(middle, vec2(18.0, HANDLE));
    let held = response.hovered() || response.dragged();
    let edge = Stroke::new(1.0, if held { theme.accent } else { theme.text });
    ui.painter().rect(handle, 4.0, theme.well(), edge, StrokeKind::Inside);
    response
}

/// The steps: those before, the farthest first, the X, and those after.
fn steps(ui: &mut Ui, names: f32, column: f32, display: &mut Display) {
    let theme = Theme::of(ui.ctx());
    let height = ui.spacing().interact_size.y;
    let (area, _) = ui.allocate_exact_size(vec2(names + column * (2 * STEPS + 1) as f32, height + 8.0 + SLIDER), Sense::hover());
    // Laid out by itself, so that what is put in it moves nothing under it.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
    let top = |place: usize| Rect::from_min_size(area.min + vec2(names + column * place as f32, 0.0), vec2(column, height));
    let step_name = match display.mode {
        OnionMode::Drawing => "drawing",
        OnionMode::Frame => "frame",
        OnionMode::Keyframe => "keyframe",
    };
    let mut raised = false;
    for (after, side) in [(false, &mut display.before), (true, &mut display.after)] {
        let way = if after { "after" } else { "before" };
        for (at, Step { number, opacity }) in side.iter_mut().enumerate() {
            let over = top(if after { STEPS + 1 + at } else { STEPS - 1 - at });
            ui.push_id(id("number", after, at), |ui| {
                // As wide as its column, and not as a field elsewhere is at least.
                (ui.spacing_mut().button_padding.x, ui.spacing_mut().interact_size.x) = (0.0, over.width() - 4.0);
                let field = egui::DragValue::new(number).range(1..=FARTHEST).speed(0.05);
                let response = ui.put(over.shrink2(vec2(2.0, 0.0)), field);
                #[cfg(test)]
                ui.interact(response.rect, id("number", after, at), Sense::hover());
                response.on_hover_text(format!("Which {step_name} {way} this one the slider under it shows: 1 is the nearest. Drag it, or click and type"));
            });
            let under = Rect::from_min_size(over.left_bottom() + vec2(0.0, 8.0), vec2(column, SLIDER));
            let moved = slider(ui, id("slider", after, at), under, opacity);
            raised |= moved.changed() && *opacity > 0.0;
            let said = format!("{step_name} {number} {way}: {:.0}%", *opacity * 100.0);
            moved.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*opacity), &said));
            moved.on_hover_text(said);
        }
    }
    let middle = top(STEPS).shrink2(vec2(2.0, 0.0));
    let reset = ui.interact(middle, id("reset", false, 0), Sense::click());
    let look = ui.style().interact(&reset);
    ui.painter().rect_filled(middle, look.corner_radius, look.weak_bg_fill);
    ui.painter().text(middle.center(), Align2::CENTER_CENTER, "X", egui::TextStyle::Button.resolve(ui.style()), theme.text);
    if reset.on_hover_text("Puts the sliders back as they start. The numbers stay").clicked() {
        display.reset_opacity();
    }
    // A slider pulled up is to be seen, as with the shortcuts of the onion skin.
    display.onion |= raised;
}

impl IskraApp {
    pub(crate) fn onion_panel(&mut self, ui: &mut Ui) {
        let (frame, layers) = (self.tools.frame, self.onion_layers());
        let display = &mut self.display;
        // A narrow panel takes first from the names, then from the steps.
        let (room, columns) = (ui.available_width(), (2 * STEPS + 1) as f32);
        let names = (room - columns * COLUMN[1]).clamp(NAMES[0], NAMES[1]);
        let column = ((room - names) / columns).clamp(COLUMN[0], COLUMN[1]);
        // Too narrow for both: the steps begin at the panel's edge.
        let before_steps = names.min((room - columns * column).max(0.0));

        ui.add_space(4.0);
        row(ui, names, "By:", |ui| {
            for (mode, name, about) in [
                (OnionMode::Drawing, "Drawing", "The previous and next different drawings, skipping holds"),
                (OnionMode::Frame, "Frame", "Every frame, holds too"),
                (
                    OnionMode::Keyframe,
                    "Keyframe",
                    "The keyframes alone of the pegs and bones that move the layer: its poses, without the drawings and frames between them",
                ),
            ] {
                if choice(ui, display.mode == mode, name).on_hover_text(about).clicked() {
                    display.mode = mode;
                }
            }
        });
        ui.separator();
        ui.add_space(8.0);
        steps(ui, before_steps, column, display);
        ui.add_space(8.0);
        ui.separator();

        row(ui, names, "Type:", |ui| {
            if choice(ui, display.line_art_only, "Line art").on_hover_text("Only the line art, without the fills").clicked() {
                display.line_art_only = !display.line_art_only;
            }
            let about = "Of what an onion-skinned drawing covers, only the edge is shown: a filled shape is its outline, and what is drawn over it is seen";
            if choice(ui, display.outline, "Outlines").on_hover_text(about).clicked() {
                display.outline = !display.outline;
            }
        });
        row(ui, names, "Place:", |ui| {
            let merged = "The ghosts of one step merged into one even silhouette, so that a part drawn in several pieces reads as one. \
                          Needs the graphics card, and not with Outlines, which shows them with each layer";
            for (place, name, about) in [
                (GhostPlace::WithLayer, "Each layer", "Each layer's ghosts under that layer, among the other drawings".to_string()),
                (GhostPlace::Under, "Under all", format!("All the ghosts under the whole picture. {merged}")),
                (GhostPlace::Over, "Over all", format!("All the ghosts over the whole picture. {merged}")),
            ] {
                if choice(ui, display.place == place, name).on_hover_text(about).clicked() {
                    display.place = place;
                }
            }
        });
        ui.separator();

        // Of every layer whose onion skin shows, the drawing on the frame, as it is here.
        let shot = self.shot.and_then(|id| self.session.project().shot(id));
        let here: Vec<Pin> = layers.iter().filter_map(|&layer| Some(Pin { layer, drawing: shot?.layer(layer)?.exposure.at(frame)?, frame })).collect();
        let pinned = !here.is_empty() && here.iter().all(|pin| display.pinned.contains(pin));
        row(ui, names, "Pin:", |ui| {
            let name = if layers.len() > 1 { "These drawings" } else { "This drawing" };
            let pin = ui.add_enabled_ui(!here.is_empty(), |ui| choice(ui, pinned, name)).inner;
            if pin.on_hover_text("Keep showing each as it is on this frame, on every frame. Click again to let go").clicked() {
                display.pinned.retain(|pin| !here.contains(pin));
                if !pinned {
                    display.pinned.extend(here);
                }
            }
            if ui.add_enabled_ui(!display.pinned.is_empty(), |ui| choice(ui, false, "Clear pins")).inner.clicked() {
                display.pinned.clear();
            }
        });
        ui.separator();

        // What shift-and-trace moves: all the onion-skinned drawings together, or one of those
        // that show now, by its own move, to lay two drawings that are apart over each other.
        let mut shown: Vec<(iskra_model::DrawingId, String)> = Vec::new();
        if let Some(shot) = shot {
            for layer in layers.iter().filter_map(|&id| shot.layer(id)) {
                let ghosts = viewport::ghosts_of(shot, layer, frame, display);
                let named = |ghost: &Ghost| {
                    let name = layer.drawing(ghost.drawing).map_or(String::new(), |drawing| drawing.name.clone());
                    let which = match ghost.distance {
                        ..0 => format!("{} before", -ghost.distance),
                        0 => "pinned".to_string(),
                        1.. => format!("{} after", ghost.distance),
                    };
                    (ghost.drawing, format!("Drawing {name} ({which})"))
                };
                for (drawing, said) in ghosts.iter().rev().map(named) {
                    if !shown.iter().any(|(listed, _)| *listed == drawing) {
                        shown.push((drawing, said));
                    }
                }
            }
        }
        // A drawing that is no longer among them is no longer the one that is moved.
        if display.shifting.is_some_and(|drawing| !shown.iter().any(|(listed, _)| *listed == drawing)) {
            display.shifting = None;
        }
        row(ui, names, "", |ui| {
            ui.vertical(|ui| {
                ui.label("Shift and trace: Alt-drag moves the onion skin, Alt-Shift-drag turns it.");
                ui.radio_value(&mut display.shifting, None, "Moves all together");
                for (drawing, said) in shown {
                    let moved = display.shifts.get(&drawing).is_some_and(|shift| *shift != Default::default());
                    ui.radio_value(&mut display.shifting, Some(drawing), if moved { format!("{said}, moved") } else { said })
                        .on_hover_text("Alt-drag moves this drawing alone, wherever it shows as onion skin");
                }
                let reset = ui.add_enabled(display.is_shifted(), egui::Button::new("Reset Shift and Trace"));
                if reset.on_hover_text("Puts every drawing back where it is").clicked() {
                    display.reset_shifts();
                }
            });
        });
    }
}
