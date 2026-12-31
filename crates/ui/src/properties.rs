//! Properties: what is selected, in numbers (plan §7): pegs, the camera, effects, events, drivers,
//! bones, and how keyframes ease.

use iskra_model::{ArtLayerKind, Deformer, Interp, Peg, PegId, Shot, Transform};
use serde_json::{Value, json};

use crate::dock::Page;
use crate::theme::Theme;
use crate::viewport::Tool;
use crate::{IskraApp, bones, form, icons, nodes, shots, timeline, tone};

/// What each ease of a keyframe does, for its tooltip.
const EASE_HINTS: [(&str, &str); 5] = [
    ("Linear", "Arrives and leaves at a steady rate"),
    ("Slow In", "Slows down into this keyframe"),
    ("Slow Out", "Starts slowly out of this keyframe"),
    ("Slow In and Out", "Comes to rest at this keyframe"),
    ("Hold", "Stays as it is until the next keyframe, then jumps"),
];

/// What Properties remembers from one frame to the next: what is being changed in it, before
/// the project has it. The part of it that shows shots is in `shots.rs`.
#[derive(Default)]
pub(crate) struct PropertiesPanel {
    /// A peg's transform while a value of it is being dragged or typed in the properties panel.
    /// The viewport shows it; the project gets it when the value is let go.
    pub(crate) peg_edit: Option<(PegId, Transform)>,
    /// A value of several pegs picked together, as it is being dragged or typed in Properties:
    /// which, and what it is now. It goes to all of them when it is let go.
    pegs_edit: Option<(usize, f64)>,
    /// The camera's zoom and field of view while one of them is being dragged or typed in the
    /// Properties panel.
    lens_edit: Option<[f64; 2]>,
    /// The peg whose tilt the Properties panel shows though it doesn't tilt yet.
    tilt_shown: Option<PegId>,
    /// The chain of bones whose pose is being edited in Properties, as the edit has it so far.
    pub(crate) bones_edit: Option<Deformer>,
    /// An Event node as Properties is changing it: its defaults and keys, sent to the project
    /// when what is dragged or typed is let go; and the frame whose key it shows.
    pub(crate) event_edit: Option<(iskra_model::Event, u32)>,
    /// A text of the shots Properties shows, as it is being typed: which, and the text so far.
    pub(crate) shot_text: Option<(shots::Text, String)>,
    /// The length of the shots Properties shows, as it is being dragged or typed.
    pub(crate) shots_length: Option<u32>,
    /// A driver's expressions as they are typed in Properties, before they are set (plan §8.8).
    pub(crate) driver_text: Option<(iskra_model::DriverId, String)>,
    /// A driver's parameter being dragged or typed in Properties: the project gets it when it
    /// is let go.
    pub(crate) driver_edit: Option<(iskra_model::DriverId, String, f64)>,
    /// An input's or a parameter's name being typed: the driver, whether it is an input's, the
    /// name it has, and the name so far.
    driver_naming: Option<(iskra_model::DriverId, bool, String, String)>,
    /// The name a driver's expressions are being saved as a preset under.
    driver_saving: Option<(iskra_model::DriverId, String)>,
    /// A number of an effect node that is being dragged or typed in Properties: the node, the
    /// parameter, and the value so far. The project gets it when it is let go.
    pub(crate) effect_edit: Option<(iskra_model::EffectId, String, f64)>,
    /// A colour of an effect node that is being picked in Properties, as sRGB with how solid:
    /// the project gets it when the pointer is let go.
    pub(crate) colour_edit: Option<(iskra_model::EffectId, String, [u8; 4])>,
    /// A name of an effect node that is being typed in Properties: the node, the parameter,
    /// and the text so far. The project gets it when the field is left.
    text_edit: Option<(iskra_model::EffectId, String, String)>,
    /// Curves of an effect node that are being drawn in Properties: the node, the parameter,
    /// and the curves so far. The project gets them when the pointer is let go.
    pub(crate) curves_edit: Option<(iskra_model::EffectId, String, iskra_model::Curves)>,
    /// The square the curves are drawn in, with which of them it shows.
    pub(crate) tone_curves: tone::ToneCurves,
    /// Where things were drawn, for the tests.
    #[cfg(test)]
    pub(crate) drawn: Drawn,
}

/// What Properties drew, and where, for the tests.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Drawn {
    /// Where the properties panel drew the fields of the peg's transform, in reading order.
    pub(crate) fields: Vec<egui::Rect>,
    /// Whether Properties showed nothing, for a node picked alone with nothing to set.
    pub(crate) bare: bool,
    /// Whether Properties showed the camera.
    pub(crate) camera: bool,
    /// The file Properties said a layer's picture is from.
    pub(crate) layer_file: Option<String>,
    /// Where Properties drew a peg's Flip X, and its Flip Y.
    pub(crate) flip_x: Option<egui::Rect>,
    pub(crate) flip_y: Option<egui::Rect>,
    /// Where the switch beside a peg's scale was, that scales both ways alike.
    pub(crate) uniform: Option<egui::Rect>,
    /// Where Properties drew the switch of each of a drawing's art layers.
    pub(crate) art_switches: Vec<(ArtLayerKind, egui::Rect)>,
    /// Where the switch that shows the layer's art layer ports on its node was drawn.
    pub(crate) art_ports: Option<egui::Rect>,
    /// Where Properties drew the Transparency switch of a layer of pictures brought in.
    pub(crate) transparency: Option<egui::Rect>,
    /// Where the fields of the bones' pose were drawn in Properties.
    pub(crate) bone_fields: Vec<egui::Rect>,
    /// Where the Bones panel's Reset was drawn.
    pub(crate) bones_reset: Option<egui::Rect>,
    /// Where the buttons that take a bone out of its chain were, in the bones' order.
    pub(crate) bone_removes: Vec<egui::Rect>,
    /// Where the chain's IK controls were: its switch, Bend Back and Stretch.
    pub(crate) ik_boxes: Vec<egui::Rect>,
    /// Where the shots' Properties drew Whole Shot, if they have frames left out of the cut.
    pub(crate) whole_shot: Option<egui::Rect>,
    /// Where the names of a Driver node's inputs and parameters were drawn in Properties.
    pub(crate) driver_fields: Vec<egui::Rect>,
    /// What Properties last showed a driven peg's driver add, value by value.
    pub(crate) driven: Vec<(iskra_model::Driven, f64)>,
    /// Where a driver's *Set* button was last drawn.
    pub(crate) driver_set: Option<egui::Rect>,
}

impl PropertiesPanel {
    /// An effect's number, colour or curves as they are being changed, for the viewport to
    /// show before the project has them.
    pub(crate) fn live_effect(&self) -> Option<(iskra_model::EffectId, String, iskra_model::Value)> {
        let number = self.effect_edit.as_ref().map(|(id, param, value)| (*id, param.clone(), iskra_model::Value::Number(*value)));
        let colour =
            self.colour_edit.as_ref().map(|(id, param, colour)| (*id, param.clone(), iskra_model::Value::Colour(colour.map(|part| f64::from(part) / 255.0))));
        let curves = self.curves_edit.as_ref().map(|(id, param, curves)| (*id, param.clone(), iskra_model::Value::Curves(curves.clone())));
        number.or(colour).or(curves)
    }
}

impl IskraApp {
    /// The Properties panel: what is selected, and under it the shot's camera; on the
    /// Storyboard and Media pages, the shots picked there.
    pub(crate) fn properties_panel(&mut self, ui: &mut egui::Ui) {
        // The panel shows what is in hand, and no more. The camera is, with the Camera tool,
        // which shows the camera alone, and with the peg that moves it selected, its lens over
        // the peg; and it is shown where nothing is selected, in a shot that has no layer yet.
        // The shots picked on the storyboard timeline or in the bin are what is in hand there.
        let shots = self.shots_in_properties();
        if !shots.is_empty() {
            self.properties.lens_edit = None;
            return self.shots_properties(ui, &shots);
        }
        (self.properties.shot_text, self.properties.shots_length) = (None, None);
        let project = self.session.project().clone();
        let shot = self.shot.and_then(|id| project.shot(id));
        let moves_camera = shot.zip(self.peg_shown()).is_some_and(|(shot, peg)| shot.ancestors(shot.camera.parent).any(|above| above.id == peg));
        let nothing = self.peg.is_none() && self.layer.is_none() && self.picked.is_empty();
        let filming = self.tools.tool == Tool::Camera;
        let camera = shot.is_some() && (filming || moves_camera || nothing);
        #[cfg(test)]
        {
            self.properties.drawn.camera = camera;
        }
        if !camera {
            self.properties.lens_edit = None;
            return self.node_properties(ui);
        }
        // Where nothing is selected, the camera is under what says so.
        if !filming && !moves_camera {
            self.node_properties(ui);
            ui.add_space(8.0);
            ui.separator();
            return self.camera_properties(ui);
        }
        // The camera in hand: its lens first, above the values of the peg that moves it.
        self.camera_properties(ui);
        if moves_camera {
            ui.add_space(8.0);
            ui.separator();
            self.node_properties(ui);
        }
    }

    /// Several pegs picked together, as Properties shows them (the user's word, 2026-10-15):
    /// each value they all have shown as it is, one that differs as a dash; one dragged or
    /// typed is given to all of them when it is let go, as one step, keyed as the Animate
    /// switch says.
    fn pegs_properties(&mut self, ui: &mut egui::Ui, pegs: &[&Peg]) {
        /// The values: their names, where they are in a transform, how fast a drag changes
        /// them, and their unit.
        const VALUES: [(&str, usize, f64, &str); 7] = [
            ("Position X", 0, 1.0, ""),
            ("Position Y", 1, 1.0, ""),
            ("Depth", 2, 0.01, ""),
            ("Rotation", 3, 0.5, "°"),
            ("Scale X", 4, 0.01, ""),
            ("Scale Y", 5, 0.01, ""),
            ("Skew", 6, 0.5, "°"),
        ];
        fn value(of: &Transform, which: usize) -> f64 {
            match which {
                0 => of.position[0],
                1 => of.position[1],
                2 => of.depth,
                3 => of.rotation,
                4 => of.scale[0],
                5 => of.scale[1],
                _ => of.skew,
            }
        }
        let frame = self.panel_frame();
        let poses: Vec<Transform> = pegs.iter().map(|peg| peg.transform_at(frame)).collect();
        ui.horizontal(|ui| {
            ui.add(icons::image("peg", icons::SIZE, Theme::of(ui.ctx()).text));
            ui.strong(format!("{} pegs", pegs.len()));
        });
        ui.weak("A value they share is shown; one they don't is a dash. Changed here, it is changed on all of them");
        ui.add_space(4.0);
        ui.separator();
        let mut done: Option<(usize, f64)> = None;
        #[cfg(test)]
        let mut fields = Vec::new();
        egui::Grid::new("pegs transform").num_columns(2).show(ui, |ui| {
            for (name, which, speed, unit) in VALUES {
                let first = value(&poses[0], which);
                let same = poses.iter().all(|pose| (value(pose, which) - first).abs() < 1e-9);
                let editing = self.properties.pegs_edit.filter(|(at, _)| *at == which);
                let mut now = editing.map_or(first, |(_, now)| now);
                form::name(ui, name);
                let mut field = egui::DragValue::new(&mut now).speed(speed).max_decimals(2).suffix(unit);
                if !same && editing.is_none() {
                    field = field.custom_formatter(|_, _| "—".to_string());
                }
                let typed = ui.add(field);
                #[cfg(test)]
                fields.push(typed.rect);
                if typed.changed() {
                    self.properties.pegs_edit = Some((which, now));
                }
                // Let go, or typed and left: to all of them.
                if let Some((_, to)) = self.properties.pegs_edit.filter(|(at, _)| *at == which && !typed.dragged() && !typed.has_focus()) {
                    done = Some((which, to));
                }
                ui.end_row();
            }
        });
        #[cfg(test)]
        {
            self.properties.drawn.fields = fields;
        }
        let Some((which, to)) = done else { return };
        self.properties.pegs_edit = None;
        let commands: Vec<Value> = pegs
            .iter()
            .zip(&poses)
            .map(|(peg, pose)| {
                let mut params = json!({ "peg": peg.id.0, "frame": frame });
                match which {
                    0 => params["position"] = json!([to, pose.position[1]]),
                    1 => params["position"] = json!([pose.position[0], to]),
                    2 => params["depth"] = json!(to),
                    3 => params["rotation"] = json!(to),
                    4 => params["scale"] = json!([to, pose.scale[1]]),
                    5 => params["scale"] = json!([pose.scale[0], to]),
                    _ => params["skew"] = json!(to),
                }
                json!({ "id": "peg.setTransform", "params": params })
            })
            .collect();
        let batch = self.animated("edit.batch", json!({ "commands": commands, "title": format!("Set {}", VALUES[which].0) }));
        self.run("edit.batch", batch);
    }

    /// The shot's camera: the peg that moves it, and its lens. A lens value is dragged or
    /// typed, and the project gets it when it is let go.
    fn camera_properties(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot.and_then(|id| project.shot(id)) else { return };
        let (camera, height) = (shot.camera.clone(), project.settings.height);
        ui.strong("Camera");
        match camera.parent.and_then(|id| shot.peg(id)) {
            Some(peg) => {
                ui.horizontal(|ui| {
                    ui.weak(format!("Moved by {}", peg.name));
                    if self.peg != Some(peg.id)
                        && ui.button("Select").on_hover_text("Select the peg, to move the camera with the Transform tool or in numbers").clicked()
                    {
                        (self.layer, self.peg) = (None, Some(peg.id));
                    }
                });
            }
            None => {
                ui.weak("At home: it sees the shot as it is drawn");
                if ui
                    .button("Add Camera Peg")
                    .on_hover_text("A peg above the camera: its position pans the camera, its rotation rolls it, its depth moves it in and out")
                    .clicked()
                {
                    self.add_camera_peg();
                }
            }
        }
        ui.add_space(4.0);
        ui.separator();
        // The lens as it is on the frame that is showing.
        let frame = self.panel_frame();
        let now = [camera.zoom_at(frame), camera.field_of_view(height, frame)];
        let mut edited = self.properties.lens_edit.unwrap_or(now);
        let mut busy = false;
        egui::Grid::new("camera lens").num_columns(2).show(ui, |ui| {
            form::name(ui, "Zoom").on_hover_text("How much larger than drawn the camera sees what is at depth 0");
            let zoom = ui.add(egui::DragValue::new(&mut edited[0]).speed(0.01).range(0.01..=100.0).max_decimals(2).suffix("×"));
            ui.end_row();
            form::name(ui, "Field of view")
                .on_hover_text("Top to bottom. Wide, depth shows strongly; narrow, hardly. What is at depth 0 fills the frame either way");
            let field = ui.add(egui::DragValue::new(&mut edited[1]).speed(0.2).range(1.0..=150.0).max_decimals(1).suffix("°"));
            ui.end_row();
            busy = zoom.dragged() || zoom.has_focus() || field.dragged() || field.has_focus();
        });
        if edited != now {
            self.properties.lens_edit = Some(edited);
        }
        if busy {
            return;
        }
        // The lens's keyframes: a zoom, or a field of view that changes over the shot.
        let keys = camera.animation.frames();
        form::row(ui, "", |ui| {
            let keyed = keys.contains(&frame);
            let hint = "Key the zoom and the field of view on this frame. With Animate on, changing one on another frame keys it there";
            if ui.selectable_label(keyed, if keyed { "Remove Lens Keyframe" } else { "Add Lens Keyframe" }).on_hover_text(hint).clicked() {
                self.run("camera.setKey", json!({ "shot": shot.id.0, "frame": frame, "remove": keyed }));
            }
            if !keys.is_empty() {
                let frames: Vec<String> = keys.iter().map(|key| (key + 1).to_string()).collect();
                ui.add(egui::Label::new(egui::RichText::new(format!("keys on {}", frames.join(", "))).weak()).truncate());
            }
        });
        let Some(to) = self.properties.lens_edit.take() else { return };
        let mut params = json!({ "shot": shot.id.0, "frame": frame });
        if to[0] != now[0] {
            params["zoom"] = json!(to[0]);
        }
        if to[1] != now[1] {
            params["fieldOfView"] = json!(to[1]);
        }
        if params.as_object().is_some_and(|given| given.len() > 2) {
            self.run("camera.setLens", self.animated("camera.setLens", params));
        }
    }

    /// An effect node's parameters (plan §8.3), made from what its kind says it has: no kind
    /// has a panel written for it. A number is dragged or typed, and the project gets it
    /// once, when it is let go; one that has keyframes is set on the frame that is showing.
    fn effect_properties(&mut self, ui: &mut egui::Ui, effect: &iskra_model::Effect) {
        use iskra_model::{ParamKind, Value as Set};
        let (id, frame) = (effect.id, self.panel_frame());
        ui.strong(&effect.name);
        let Some(kind) = effect.described() else {
            ui.weak(format!("A node of a kind this version of Iskra does not know ({}). It lets its picture through as it is.", effect.kind));
            return;
        };
        ui.weak(kind.title).on_hover_text(kind.hint);
        ui.add_space(4.0);
        ui.separator();
        let mut on = effect.enabled;
        let switch = form::row(ui, "", |ui| ui.checkbox(&mut on, "On"));
        if switch.on_hover_text("Off, the node lets its picture through as it is, here and in a render").changed() {
            self.run("effect.setEnabled", json!({ "effect": id.0, "enabled": on }));
        }
        let mut busy = false;
        let mut asked: Vec<(&'static str, Value)> = Vec::new();
        // Curves are drawn under the list, which is too narrow for their square.
        let mut drawn: Vec<(&'static str, iskra_model::Curves)> = Vec::new();
        egui::Grid::new(("effect", id.0)).num_columns(3).show(ui, |ui| {
            // Only what does anything as the node is set: a Particles node's own kind's.
            for spec in kind.params.iter().filter(|spec| effect.applies(spec.id, frame)) {
                form::name(ui, spec.title).on_hover_text(spec.hint);
                match (spec.kind, effect.value(spec.id, frame)) {
                    (ParamKind::Number { min, max, step, unit, .. }, Some(Set::Number(now))) => {
                        let edit = self.properties.effect_edit.as_ref().filter(|(of, param, _)| *of == id && param == spec.id).map(|(.., value)| *value);
                        let mut value = edit.unwrap_or(now);
                        let field = ui.add(egui::DragValue::new(&mut value).speed(step).range(min..=max).max_decimals(2).suffix(unit));
                        if value != now {
                            self.properties.effect_edit = Some((id, spec.id.to_string(), value));
                        }
                        busy |= field.dragged() || field.has_focus();
                        // Its keyframe on the frame that is showing.
                        let keys = effect.key_frames(Some(spec.id));
                        let keyed = keys.contains(&frame);
                        let hint = "Key this number on the frame that is showing. Once keyed, changing it on another frame keys it there";
                        if ui.selectable_label(keyed, if keyed { "Remove Keyframe" } else { "Add Keyframe" }).on_hover_text(hint).clicked() {
                            asked.push((if keyed { "effect.removeKey" } else { "effect.setKey" }, json!({ "effect": id.0, "param": spec.id, "frame": frame })));
                        }
                    }
                    (ParamKind::Choice { options }, Some(Set::Choice(now))) => {
                        egui::ComboBox::from_id_salt(("effect choice", id.0, spec.id)).selected_text(&now).show_ui(ui, |ui| {
                            for option in options {
                                if ui.selectable_label(now == *option, *option).clicked() {
                                    asked.push(("effect.set", json!({ "effect": id.0, "param": spec.id, "value": option })));
                                }
                            }
                        });
                    }
                    (ParamKind::Colour { .. }, Some(Set::Colour(now))) => {
                        let edit = self.properties.colour_edit.as_ref().filter(|(of, param, _)| *of == id && param == spec.id).map(|(.., colour)| *colour);
                        let was = now.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
                        let mut colour = edit.unwrap_or(was);
                        ui.color_edit_button_srgba_unmultiplied(&mut colour);
                        if colour != was {
                            self.properties.colour_edit = Some((id, spec.id.to_string(), colour));
                        }
                    }
                    // A Style node's palette is picked from the named palettes, and its style
                    // from the styles' names, each once, of the palette picked or of every one.
                    (ParamKind::Text, Some(Set::Text(now))) if effect.kind == iskra_model::STYLE => {
                        let palette = &self.session.project().palette;
                        let (none, names, missing) = match spec.id {
                            iskra_model::STYLE_PALETTE => (
                                "Every palette",
                                palette.sets.iter().map(|set| set.name.clone()).collect::<Vec<_>>(),
                                "No palette has this name: the picture is shown as the shot shows it",
                            ),
                            // And the skins', whose drawings it shows by the same names.
                            _ => {
                                let mut names = palette.style_names(&effect.text(iskra_model::STYLE_PALETTE));
                                for skin in &palette.skins {
                                    if !names.contains(&skin.name) {
                                        names.push(skin.name.clone());
                                    }
                                }
                                (
                                    "The palettes' own colours and the day drawings",
                                    names,
                                    "The palette picked has no style of this name, and no skin has it: the picture is shown as the shot shows it",
                                )
                            }
                        };
                        let shown = if now.is_empty() { none } else { now.as_str() };
                        egui::ComboBox::from_id_salt(("effect style", id.0, spec.id)).selected_text(shown).show_ui(ui, |ui| {
                            for (name, label) in std::iter::once((String::new(), none)).chain(names.iter().map(|name| (name.clone(), name.as_str()))) {
                                if ui.selectable_label(now == name, label).clicked() && now != name {
                                    asked.push(("effect.set", json!({ "effect": id.0, "param": spec.id, "value": name })));
                                }
                            }
                        });
                        if !now.is_empty() && !names.contains(&now) {
                            ui.colored_label(Theme::of(ui.ctx()).danger, "!").on_hover_text(missing);
                        }
                    }
                    (ParamKind::Text, Some(Set::Text(now))) => {
                        let edit = self.properties.text_edit.as_ref().filter(|(of, param, _)| *of == id && param == spec.id).map(|(.., text)| text.clone());
                        let mut text = edit.unwrap_or_else(|| now.clone());
                        let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(240.0));
                        if field.changed() {
                            self.properties.text_edit = Some((id, spec.id.to_string(), text.clone()));
                        }
                        // Left, the name that was typed goes to the project.
                        if field.lost_focus()
                            && let Some((.., text)) = self.properties.text_edit.take()
                            && text.trim() != now
                        {
                            asked.push(("effect.set", json!({ "effect": id.0, "param": spec.id, "value": text })));
                        }
                        // Of Sends that have one tag the first is read: a Send says so.
                        let shared = self.session.project().shots.iter().find(|shot| shot.effect(id).is_some()).and_then(|shot| {
                            let first = shot.tag_shared(effect)?;
                            Some(match first.id == id {
                                true => "Another Send has this tag too: Receives read this one, the first".to_string(),
                                false => format!("Not read: {}, the first Send with this tag, is read by its Receives", first.name),
                            })
                        });
                        if let Some(shared) = shared {
                            ui.colored_label(Theme::of(ui.ctx()).danger, "!").on_hover_text(shared);
                        }
                        // A Receive goes with the Send of its tag: the tags that the shot's
                        // Sends have are there to pick.
                        let sends: Vec<String> = match self.shot.and_then(|shot| self.session.project().shot(shot).cloned()) {
                            Some(shot) if effect.kind == iskra_model::RECEIVE => shot.tags(),
                            _ => Vec::new(),
                        };
                        if !sends.is_empty() {
                            egui::ComboBox::from_id_salt(("effect sends", id.0)).selected_text("Tags").show_ui(ui, |ui| {
                                for send in &sends {
                                    if ui.selectable_label(*send == now, send).clicked() {
                                        asked.push(("effect.set", json!({ "effect": id.0, "param": spec.id, "value": send })));
                                    }
                                }
                            });
                        }
                    }
                    (ParamKind::Curves, Some(Set::Curves(now))) => {
                        // Which of the four the square shows, and that one made straight again.
                        let names = ["Master", "Red", "Green", "Blue"];
                        let shown = self.properties.tone_curves.channel.min(3);
                        egui::ComboBox::from_id_salt(("effect curves", id.0, spec.id)).selected_text(names[shown]).show_ui(ui, |ui| {
                            for (channel, name) in names.into_iter().enumerate() {
                                // One that is changed is marked, so that it is found again.
                                let name = if now.points(channel).is_empty() { name.to_string() } else { format!("{name} •") };
                                if ui.selectable_label(shown == channel, name).clicked() {
                                    (self.properties.tone_curves.channel, self.properties.tone_curves.picked) = (channel, None);
                                }
                            }
                        });
                        let straight = now.points(shown).is_empty();
                        if ui
                            .add_enabled(!straight, egui::Button::new("Reset"))
                            .on_hover_text("Make this curve straight again: it changes nothing then")
                            .clicked()
                        {
                            let mut to = now.clone();
                            to.points_mut(shown).clear();
                            asked.push(("effect.set", json!({ "effect": id.0, "param": spec.id, "value": to })));
                        }
                        drawn.push((spec.id, now));
                    }
                    (ParamKind::Switch { .. }, Some(Set::Switch(now))) => {
                        let mut to = now;
                        let keys = effect.key_frames(Some(spec.id));
                        if ui.checkbox(&mut to, "").changed() {
                            // One that has keyframes is set on the frame that is showing.
                            let mut params = json!({ "effect": id.0, "param": spec.id, "value": to });
                            if !keys.is_empty() {
                                params["frame"] = json!(frame);
                            }
                            asked.push(("effect.set", params));
                        }
                        let keyed = keys.contains(&frame);
                        let hint = "Key this switch on the frame that is showing: it stays as a keyframe has it until the next";
                        if ui.selectable_label(keyed, if keyed { "Remove Keyframe" } else { "Add Keyframe" }).on_hover_text(hint).clicked() {
                            asked.push((if keyed { "effect.removeKey" } else { "effect.setKey" }, json!({ "effect": id.0, "param": spec.id, "frame": frame })));
                        }
                    }
                    _ => {}
                }
                ui.end_row();
            }
        });
        for (param, now) in drawn {
            ui.add_space(4.0);
            let edit = self.properties.curves_edit.as_ref().filter(|(of, edited, _)| *of == id && edited == param).map(|(.., curves)| curves.clone());
            let (changed, held) = self.properties.tone_curves.show(ui, edit.as_ref().unwrap_or(&now));
            if let Some(curves) = changed {
                self.properties.curves_edit = Some((id, param.to_string(), curves));
            }
            // Let go, the curve that was drawn goes to the project: a drag is one step.
            if !held
                && let Some((of, param, curves)) = self.properties.curves_edit.take_if(|(of, ..)| *of == id)
                && curves.clone().checked().is_ok_and(|kept| kept != now)
            {
                asked.push(("effect.set", json!({ "effect": of.0, "param": param, "value": curves })));
            }
        }
        for (command, params) in asked {
            self.run(command, params);
        }
        // A colour that was picked goes to the project when the pointer is let go, so that a
        // drag across the picker is one step.
        if !ui.input(|i| i.pointer.any_down())
            && let Some((of, param, colour)) = self.properties.colour_edit.take_if(|(of, ..)| *of == id)
        {
            let value: Vec<f64> = colour.iter().map(|part| f64::from(*part) / 255.0).collect();
            self.run("effect.set", json!({ "effect": of.0, "param": param, "value": value }));
        }
        if busy {
            return;
        }
        // Let go, the number that was dragged or typed goes to the project.
        if let Some((of, param, value)) = self.properties.effect_edit.take().filter(|(of, ..)| *of == id) {
            let mut params = json!({ "effect": of.0, "param": param, "value": value });
            if !effect.key_frames(Some(&param)).is_empty() {
                params["frame"] = json!(frame);
            }
            self.run("effect.set", self.animated("effect.set", params));
        }
    }

    /// The presets the user saved, in the *Drivers* folder of their Scripts folder (plan
    /// §8.8), by their names; a file that is not one is left out.
    pub(crate) fn user_driver_presets(&self) -> Vec<iskra_model::DriverPreset> {
        let Some(folder) = self.scripts_folder().map(|scripts| scripts.join("drivers")) else { return Vec::new() };
        let Ok(listed) = std::fs::read_dir(&folder) else { return Vec::new() };
        let mut files: Vec<_> = listed.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        files.iter().filter_map(|path| serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()).collect()
    }

    /// Save a driver's expressions, inputs and parameters as a preset of the user's, called
    /// `name`, in the *Drivers* folder: what the preset list then has after those that come
    /// with Iskra.
    pub(crate) fn save_driver_preset(&mut self, driver: &iskra_model::Driver, name: &str) {
        let Some(folder) = self.scripts_folder().map(|scripts| scripts.join("drivers")) else {
            self.error = Some("There is no Scripts folder to save the preset in".to_string());
            return;
        };
        let preset = iskra_model::DriverPreset {
            name: name.to_string(),
            hint: String::new(),
            expressions: driver.expressions.text().to_string(),
            inputs: driver.inputs.iter().map(|input| input.name.clone()).collect(),
            parameters: driver.parameters.iter().map(|p| iskra_model::PresetParameter { name: p.name.clone(), value: p.value }).collect(),
        };
        let file: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
        let path = folder.join(format!("{}.json", file.trim()));
        let written = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&path, serde_json::to_string_pretty(&preset).unwrap_or_default()));
        match written {
            Ok(()) => self.log.say(format!("drivers: the preset {name} saved to {}", path.display())),
            Err(why) => self.error = Some(format!("The preset could not be saved to {}: {why}", path.display())),
        }
    }

    /// An Event node in numbers: its int, float and string. On a frame it is keyed on they are
    /// what the key fires it with, each said to be the event's default or changed, which is the
    /// key's own; a change there is the key's, and a click on "changed" gives it the default
    /// again. On any other frame they are the defaults, which a new key fires it with.
    fn event_properties(&mut self, ui: &mut egui::Ui, shot: &Shot, event: &iskra_model::Event) {
        let (id, frame) = (event.id, self.panel_frame());
        let mut asked: Vec<(&'static str, Value)> = Vec::new();
        // An edit of another frame's key, whose field let go as the frame changed, is that
        // key's: sent before this frame's is shown.
        let mut edit = match self.properties.event_edit.take().filter(|(edit, _)| edit.id == id) {
            Some((edit, at)) if at == frame => edit,
            Some((edit, at)) => {
                self.event_commit(event, &edit, at);
                event.clone()
            }
            None => event.clone(),
        };
        ui.strong(&event.name);
        match event.peg.and_then(|peg| shot.peg(peg)) {
            Some(peg) => ui.weak(format!("On {}: a game is told of it on the frames it is keyed on", peg.name)),
            None => ui.weak("On no peg: a group's character has it when it is in the group"),
        };
        ui.add_space(4.0);
        ui.separator();
        let mut busy = false;
        let iskra_model::Event { int, float, string, keys, .. } = &mut edit;
        let key = keys.iter_mut().find(|key| key.frame == frame);
        let keyed = key.is_some();
        // Beside a key's value: whether it is the default, or changed, which a click undoes.
        let said = |ui: &mut egui::Ui, own: bool| {
            if own {
                ui.small_button("changed").on_hover_text("This key's own value: click to give it the event's default again").clicked()
            } else {
                ui.weak("default").on_hover_text("The event's default: changed here, it is this key's own");
                false
            }
        };
        match key {
            Some(key) => {
                form::row(ui, "Int", |ui| {
                    let mut value = key.int.unwrap_or(*int);
                    let field = ui.add(egui::DragValue::new(&mut value));
                    busy |= field.dragged() || field.has_focus();
                    if field.changed() {
                        key.int = Some(value);
                    }
                    if said(ui, key.int.is_some()) {
                        key.int = None;
                    }
                });
                form::row(ui, "Float", |ui| {
                    let mut value = key.float.unwrap_or(*float);
                    let field = ui.add(egui::DragValue::new(&mut value).speed(0.01).max_decimals(3));
                    busy |= field.dragged() || field.has_focus();
                    if field.changed() {
                        key.float = Some(value);
                    }
                    if said(ui, key.float.is_some()) {
                        key.float = None;
                    }
                });
                form::row(ui, "String", |ui| {
                    let mut value = key.string.clone().unwrap_or_else(|| string.clone());
                    let field = ui.add(egui::TextEdit::singleline(&mut value).desired_width(120.0));
                    busy |= field.has_focus();
                    if field.changed() {
                        key.string = Some(value);
                    }
                    if said(ui, key.string.is_some()) {
                        key.string = None;
                    }
                });
            }
            None => {
                let field = form::row(ui, "Int", |ui| ui.add(egui::DragValue::new(int)));
                busy |= field.dragged() || field.has_focus();
                let field = form::row(ui, "Float", |ui| ui.add(egui::DragValue::new(float).speed(0.01).max_decimals(3)));
                busy |= field.dragged() || field.has_focus();
                let field = form::row(ui, "String", |ui| ui.add(egui::TextEdit::singleline(string).desired_width(160.0)));
                busy |= field.has_focus();
            }
        }
        ui.add_space(4.0);
        if keyed {
            if ui.button("Remove Key").on_hover_text("It no longer fires on the frame that is showing").clicked() {
                asked.push(("event.removeKey", json!({ "event": id.0, "frame": frame })));
            }
        } else if ui.button("Add Key").on_hover_text("Fire it on the frame that is showing, with its defaults").clicked() {
            asked.push(("event.setKey", json!({ "event": id.0, "frame": frame })));
        }
        for (command, params) in asked {
            self.run(command, params);
        }
        if busy {
            self.properties.event_edit = Some((edit, frame));
            return;
        }
        self.event_commit(event, &edit, frame);
    }

    /// What Properties changed of `event`, let go, sent to the project: the defaults, and the
    /// key on `frame`.
    fn event_commit(&mut self, event: &iskra_model::Event, edit: &iskra_model::Event, frame: u32) {
        let id = event.id;
        if (edit.int, edit.float, &edit.string) != (event.int, event.float, &event.string) {
            self.run("event.setDefaults", json!({ "event": id.0, "int": edit.int, "float": edit.float, "string": edit.string }));
        }
        if let Some(key) = edit.key(frame).filter(|key| event.key(frame).is_some_and(|was| was != *key)) {
            self.run("event.setKey", json!({ "event": id.0, "frame": frame, "int": key.int, "float": key.float, "string": key.string }));
        }
    }

    /// A Driver node picked alone (plan §8.8): its preset, its expressions in an editor, the
    /// pegs wired into its inputs, and its parameters, which can be keyed.
    fn driver_properties(&mut self, ui: &mut egui::Ui, shot: &Shot, driver: &iskra_model::Driver) {
        #[cfg(test)]
        self.properties.drawn.driver_fields.clear();
        let (id, frame) = (driver.id, self.panel_frame());
        let theme = Theme::of(ui.ctx());
        let mut asked: Vec<(&'static str, Value)> = Vec::new();
        ui.strong(&driver.name);
        let peg = shot.peg(driver.drives).map_or("a peg that is gone", |peg| peg.name.as_str());
        ui.weak(format!("Drives {peg}: what it gives is added to the peg's own values"));
        ui.add_space(4.0);
        ui.separator();
        let mut on = !driver.off;
        if form::row(ui, "", |ui| ui.checkbox(&mut on, "On")).on_hover_text("Off, it adds nothing to its peg, here and in a render").changed() {
            asked.push(("driver.setEnabled", json!({ "driver": id.0, "enabled": on })));
        }
        // The presets: those that come with Iskra, then the user's.
        form::row(ui, "Preset", |ui| {
            let shown = driver.preset.as_deref().unwrap_or("Its own");
            egui::ComboBox::from_id_salt(("driver preset", id.0)).selected_text(shown).width(180.0).show_ui(ui, |ui| {
                for preset in iskra_model::driver_presets() {
                    let row = ui.selectable_label(driver.preset.as_deref() == Some(preset.name.as_str()), &preset.name).on_hover_text(&preset.hint);
                    if row.clicked() {
                        asked.push(("driver.setPreset", json!({ "driver": id.0, "preset": preset.name })));
                    }
                }
                let own = self.user_driver_presets();
                if !own.is_empty() {
                    ui.separator();
                }
                for preset in own {
                    if ui.selectable_label(driver.preset.as_deref() == Some(preset.name.as_str()), &preset.name).clicked() {
                        asked.push(("driver.setPreset", json!({ "driver": id.0, "preset": preset })));
                    }
                }
            });
        });
        ui.add_space(4.0);
        // The expressions, as they are typed: set when they are applied, with Ctrl+Enter or
        // the button, if they parse and read only what the driver has.
        let set = driver.expressions.text().to_string();
        let mut text = self.properties.driver_text.as_ref().filter(|(of, _)| *of == id).map_or_else(|| set.clone(), |(_, text)| text.clone());
        let lines = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
        let font = egui::FontId::monospace(12.0);
        let mut edited = false;
        let mut applied = false;
        ui.horizontal_top(|ui| {
            let numbers: String = (1..=lines.max(6)).map(|n| format!("{n}\n")).collect();
            ui.add(egui::Label::new(egui::RichText::new(numbers.trim_end()).font(font.clone()).color(theme.text_muted)).selectable(false));
            let colour = theme.text;
            let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _wrap: f32| {
                // Lines are not wrapped, so that each stays beside its number.
                let job = egui::text::LayoutJob::simple(buffer.as_str().to_string(), egui::FontId::monospace(12.0), colour, f32::INFINITY);
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            let editor = egui::TextEdit::multiline(&mut text)
                .code_editor()
                .desired_rows(6)
                .desired_width(f32::INFINITY)
                .layouter(&mut layouter)
                .hint_text("rotation = parent.travelled / radius * 180 / PI");
            let editor = egui::ScrollArea::horizontal().id_salt(("driver text", id.0)).show(ui, |ui| ui.add(editor)).inner;
            let editor = editor.on_hover_text(
                "x, y, rotation, scaleX, scaleY, skew or depth = …, one a line, added to the peg's own; let names a number. Ctrl+Enter (⌘+Enter) sets them",
            );
            edited = editor.changed();
            applied = editor.has_focus() && ui.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter)));
        });
        if edited {
            self.properties.driver_text = Some((id, text.clone()));
        }
        // What is wrong with them as typed, said at once.
        let checked = iskra_model::Expressions::parse(&text).map(|parsed| {
            let mut trial = driver.clone();
            trial.expressions = parsed;
            trial.missing()
        });
        let changed = text != set;
        match &checked {
            Err(why) => drop(ui.colored_label(theme.danger, why.to_string())),
            Ok(missing) if !missing.is_empty() => {
                let names: Vec<String> = missing.iter().map(|name| format!("`{name}`")).collect();
                ui.colored_label(theme.danger, format!("They read {}, which it has no input or parameter for: add it below", names.join(", ")));
            }
            Ok(_) if shot.amounts(driver, frame).failed && !changed => {
                ui.colored_label(theme.danger, "On this frame a value comes to no number, and adds nothing: a division by zero, or an input with no peg");
            }
            Ok(_) => {}
        }
        let fine = checked.as_ref().is_ok_and(Vec::is_empty);
        ui.horizontal(|ui| {
            let button = ui.add_enabled(changed && fine, egui::Button::new("Set")).on_hover_text("Set the expressions as they are typed: Ctrl+Enter (⌘+Enter)");
            #[cfg(test)]
            {
                self.properties.drawn.driver_set = Some(button.rect);
            }
            if button.clicked() {
                applied = true;
            }
            if ui.add_enabled(changed, egui::Button::new("Revert")).on_hover_text("Back to the expressions the driver has").clicked() {
                self.properties.driver_text = None;
            }
        });
        if applied && changed && fine {
            asked.push(("driver.setExpressions", json!({ "driver": id.0, "expressions": text })));
            self.properties.driver_text = None;
        }
        ui.add_space(4.0);
        ui.separator();
        // A name of an input or a parameter, which is typed in place.
        let naming = |app: &mut IskraApp, ui: &mut egui::Ui, input: bool, name: &str, asked: &mut Vec<(&'static str, Value)>| {
            let mut now = app
                .properties
                .driver_naming
                .as_ref()
                .filter(|(of, is_input, was, _)| *of == id && *is_input == input && was == name)
                .map_or(name.to_string(), |(.., now)| now.clone());
            // Sized, not only asked for: in a grid a field gets the room its column had the
            // time before, and one that starts narrow keeps it so. Room for sixteen letters.
            let font = egui::FontId::monospace(12.0);
            let wide = ui.painter().layout_no_wrap("m".repeat(16), font.clone(), egui::Color32::WHITE).size().x + 12.0;
            let edit = egui::TextEdit::singleline(&mut now).font(font);
            let field = ui.add_sized(egui::vec2(wide, ui.spacing().interact_size.y), edit);
            #[cfg(test)]
            app.properties.drawn.driver_fields.push(field.rect);
            if field.changed() {
                app.properties.driver_naming = Some((id, input, name.to_string(), now.clone()));
            }
            if field.lost_focus() && now != name && app.properties.driver_naming.take().is_some() {
                let (command, key) = if input { ("driver.renameInput", "input") } else { ("driver.renameParameter", "parameter") };
                asked.push((command, json!({ "driver": id.0, key: name, "name": now })));
            }
        };
        ui.strong("Inputs")
            .on_hover_text("The pegs it reads, each by its name here: wire one in from the node view, or pick it. `parent` is always its peg's parent");
        egui::Grid::new(("driver inputs", id.0)).num_columns(3).show(ui, |ui| {
            for input in &driver.inputs {
                naming(self, ui, true, &input.name, &mut asked);
                let wired = input.peg.and_then(|peg| shot.peg(peg)).map_or("Nothing", |peg| peg.name.as_str());
                egui::ComboBox::from_id_salt(("driver input", id.0, &input.name)).selected_text(wired).width(120.0).show_ui(ui, |ui| {
                    if ui.selectable_label(input.peg.is_none(), "Nothing").clicked() {
                        asked.push(("driver.connect", json!({ "driver": id.0, "input": input.name })));
                    }
                    // Not one that would have its peg move itself.
                    for peg in shot.pegs.iter().filter(|peg| !shot.driver_loops(driver.drives, peg.id)) {
                        if ui.selectable_label(input.peg == Some(peg.id), &peg.name).clicked() {
                            asked.push(("driver.connect", json!({ "driver": id.0, "input": input.name, "peg": peg.id.0 })));
                        }
                    }
                });
                let read = driver.expressions.inputs().contains(&input.name);
                let hint = if read { "The expressions read it: take it out of them first" } else { "Take this input away" };
                if ui.add_enabled(!read, egui::Button::new("✕")).on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
                    asked.push(("driver.removeInput", json!({ "driver": id.0, "input": input.name })));
                }
                ui.end_row();
            }
        });
        let free = |stem: &str| {
            (1..)
                .map(|n| if n == 1 { stem.to_string() } else { format!("{stem}{n}") })
                .find(|name| driver.input(name).is_none() && driver.parameter(name).is_none())
                .unwrap_or_default()
        };
        if ui.button("+ Input").on_hover_text("Another input, with nothing wired into it yet").clicked() {
            asked.push(("driver.addInput", json!({ "driver": id.0, "name": free("input") })));
        }
        ui.add_space(4.0);
        ui.strong("Parameters").on_hover_text("Numbers the expressions read by their names: a wheel's radius, a lag. Each can be keyed");
        let mut busy = false;
        egui::Grid::new(("driver parameters", id.0)).num_columns(4).show(ui, |ui| {
            for parameter in &driver.parameters {
                naming(self, ui, false, &parameter.name, &mut asked);
                let now = parameter.at(frame);
                let mut value =
                    self.properties.driver_edit.as_ref().filter(|(of, name, _)| *of == id && *name == parameter.name).map_or(now, |(.., value)| *value);
                let field = ui.add(egui::DragValue::new(&mut value).speed(0.1).max_decimals(3));
                if value != now {
                    self.properties.driver_edit = Some((id, parameter.name.clone(), value));
                }
                busy |= field.dragged() || field.has_focus();
                let keyed = parameter.track.keys().iter().any(|key| key.frame == frame);
                let hint = "Key this number on the frame that is showing. Once keyed, changing it on another frame keys it there";
                if ui.selectable_label(keyed, if keyed { "Remove Keyframe" } else { "Add Keyframe" }).on_hover_text(hint).clicked() {
                    let command = if keyed { "driver.removeKey" } else { "driver.setKey" };
                    asked.push((command, json!({ "driver": id.0, "parameter": parameter.name, "frame": frame })));
                }
                let read = driver.expressions.parameters().contains(&parameter.name);
                let hint = if read { "The expressions read it: take it out of them first" } else { "Take this parameter away" };
                if ui.add_enabled(!read, egui::Button::new("✕")).on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
                    asked.push(("driver.removeParameter", json!({ "driver": id.0, "parameter": parameter.name })));
                }
                ui.end_row();
            }
        });
        if ui.button("+ Parameter").on_hover_text("Another number for the expressions to read").clicked() {
            asked.push(("driver.addParameter", json!({ "driver": id.0, "name": free("value") })));
        }
        ui.add_space(4.0);
        ui.separator();
        // Saved as a preset of the user's, under a name typed in place.
        match self.properties.driver_saving.as_mut().filter(|(of, _)| *of == id) {
            Some((_, name)) => {
                let (mut save, mut cancel) = (false, false);
                ui.horizontal(|ui| {
                    let field = ui.add(egui::TextEdit::singleline(name).desired_width(140.0).hint_text("The preset's name"));
                    save = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    save |= ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    self.properties.driver_saving = None;
                }
                if let Some((_, name)) = self.properties.driver_saving.take_if(|(_, name)| save && !name.trim().is_empty()) {
                    self.save_driver_preset(driver, name.trim());
                }
            }
            None => {
                ui.horizontal(|ui| {
                    let hint = "Keep these expressions, inputs and parameters as a preset of your own, listed in every project";
                    if ui.button("Save as Preset…").on_hover_text(hint).clicked() {
                        self.properties.driver_saving = Some((id, driver.preset.clone().unwrap_or_else(|| driver.name.clone())));
                    }
                    let hint = "Key the peg on every frame of the shot with what the driver makes it, and take the driver away";
                    if ui.button("Bake into Keys").on_hover_text(hint).clicked() {
                        asked.push(("driver.bake", json!({ "driver": id.0 })));
                    }
                });
            }
        }
        for (command, params) in asked {
            self.run(command, params);
        }
        if busy {
            return;
        }
        // Let go, the number that was dragged or typed goes to the project: keyed on the frame
        // that is showing, for one that has keys.
        if let Some((of, name, value)) = self.properties.driver_edit.take_if(|(of, ..)| *of == id) {
            let mut params = json!({ "driver": of.0, "parameter": name, "value": value });
            if driver.parameter(&name).is_some_and(|parameter| !parameter.track.is_empty()) {
                params["frame"] = json!(frame);
            }
            self.run("driver.set", params);
        }
    }

    /// The selected peg in numbers. A value is dragged or typed; the viewport follows while
    /// it changes, and the project gets it once, when it is let go.
    fn node_properties(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot.and_then(|id| project.shot(id)) else {
            ui.weak("No shot is open.");
            return;
        };
        // What is locked is shown, and not changed.
        let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
        let shown = if self.picked.is_empty() { in_hand.into_iter().collect() } else { self.picked.clone() };
        if shown.iter().any(|node| self.is_locked(*node)) {
            ui.weak("Locked: unlock it on its row of the timeline, or the row of what carries it, to change it");
            ui.disable();
        }
        // An effect node that is picked alone, in the node view, is what Properties shows.
        let picked = self.picked.iter().next().filter(|_| self.picked.len() == 1).and_then(|id| shot.effect(iskra_model::EffectId(*id)));
        match picked {
            Some(effect) => return self.effect_properties(ui, effect),
            None => {
                (self.properties.effect_edit, self.properties.colour_edit, self.properties.text_edit, self.properties.curves_edit) = (None, None, None, None)
            }
        }
        // So is a driver.
        let driver = self.picked.iter().next().filter(|_| self.picked.len() == 1).and_then(|id| shot.driver(iskra_model::DriverId(*id)));
        match driver {
            Some(driver) => return self.driver_properties(ui, shot, driver),
            None => {
                (self.properties.driver_text, self.properties.driver_edit, self.properties.driver_naming, self.properties.driver_saving) =
                    (None, None, None, None)
            }
        }
        // And an event.
        let event = self.picked.iter().next().filter(|_| self.picked.len() == 1).and_then(|id| shot.event(iskra_model::EventId(*id)));
        match event {
            Some(event) => return self.event_properties(ui, shot, event),
            None => self.properties.event_edit = None,
        }
        // Several pegs picked together: their values at once, those they share shown, those
        // they don't as a dash, and one changed changed on all of them.
        let pegs: Vec<&Peg> = self.picked.iter().filter_map(|id| shot.peg(PegId(*id))).collect();
        if pegs.len() > 1 && pegs.len() == self.picked.len() {
            return self.pegs_properties(ui, &pegs);
        }
        self.properties.pegs_edit = None;
        // A node with nothing of its own to set, picked alone, a group, a display or the camera,
        // shows nothing: not what was selected before it.
        let alone = self.picked.iter().next().filter(|_| self.picked.len() == 1).copied();
        let bare =
            alone.is_some_and(|id| shot.group(iskra_model::GroupId(id)).is_some() || shot.has_display(iskra_model::DisplayId(id)) || id == shot.camera.id.0);
        let nothing = self.picked.is_empty() && self.layer.is_none() && self.peg.is_none();
        #[cfg(test)]
        {
            self.properties.drawn.bare = bare || nothing;
        }
        if nothing {
            ui.weak("Nothing is selected.");
        }
        if bare || nothing {
            return;
        }
        // So is a composite: how it orders what it stacks.
        let composite = self.picked.iter().next().filter(|_| self.picked.len() == 1).and_then(|id| shot.composite(iskra_model::CompositeId(*id)));
        if let Some(composite) = composite {
            ui.strong(&composite.name);
            ui.weak(format!("Stacks {} {}", composite.inputs.len(), if composite.inputs.len() == 1 { "picture" } else { "pictures" }));
            ui.add_space(4.0);
            ui.separator();
            form::row(ui, "Ordering", |ui| {
                ui.vertical(|ui| {
                    for (title, hint, said, stacking, right) in nodes::ORDERINGS {
                        let on = composite.stacking == stacking && right.is_none_or(|right| right == composite.right_first);
                        if ui.radio(on, title).on_hover_text(hint).clicked() && !on {
                            self.run("composite.setOrdering", json!({ "composite": composite.id.0, "ordering": said, "rightFirst": right }));
                        }
                    }
                });
            });
            return;
        }
        // A parent that is a port, a Send or a Receive is named with the peg it hands down.
        let parented = |parent: Option<PegId>| match (parent.and_then(|id| shot.peg(id)), parent.and_then(|id| shot.effect(iskra_model::EffectId(id.0)))) {
            (Some(parent), _) => format!("Parented to {}", parent.name),
            (None, Some(port)) => match shot.peg_above(parent) {
                Some(peg) => format!("Parented to {} through {}", peg.name, port.name),
                None => format!("Parented to {}, which no peg is wired into", port.name),
            },
            (None, None) => "Not parented to a peg".to_string(),
        };
        let Some(peg) = self.peg.and_then(|id| shot.peg(id)) else {
            let Some(layer) = self.layer.and_then(|id| shot.layer(id)) else {
                ui.weak("Nothing is selected.");
                return;
            };
            ui.strong(&layer.name);
            ui.weak(parented(layer.parent));
            // A picture brought in: the file it is of, as its media item has it.
            match layer.media.and_then(|id| project.media(id)) {
                Some(media) => {
                    let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
                    let file = match (media.path.is_relative(), folder) {
                        (true, Some(folder)) => folder.join(&media.path),
                        _ => media.path.clone(),
                    };
                    let shown = media.path.file_name().map_or_else(|| media.path.display().to_string(), |name| name.to_string_lossy().to_string());
                    let said = if file.exists() { format!("From {shown}") } else { format!("From {shown}, which is missing") };
                    ui.weak(said).on_hover_text(file.display().to_string());
                    #[cfg(test)]
                    {
                        self.properties.drawn.layer_file = Some(file.display().to_string());
                    }
                    // Its alpha, and how the file keeps its colours with it: the pictures are
                    // read again from the file as they are changed.
                    let found = file.exists();
                    ui.add_space(4.0);
                    ui.separator();
                    form::row(ui, "", |ui| {
                        let mut transparent = !layer.opaque;
                        // An alpha left out is in the file alone.
                        let switch = ui
                            .add_enabled(found || transparent, egui::Checkbox::new(&mut transparent, "Transparency"))
                            .on_hover_text("Whether the pictures' alpha is used. Without it each pixel is whole, its colour as the file has it")
                            .on_disabled_hover_text("The file is missing, and the pictures were read without their alpha: find the file to give it back");
                        #[cfg(test)]
                        {
                            self.properties.drawn.transparency = Some(switch.rect);
                        }
                        if switch.changed() {
                            self.run("layer.setTransparency", json!({ "layer": layer.id.0, "transparent": transparent }));
                        }
                        let modes = [
                            (iskra_model::Alpha::Straight, "Straight", "The colours as they are, apart from the alpha"),
                            (iskra_model::Alpha::PremultipliedBlack, "Premultiplied with Black", "The colours were kept as they look over black"),
                            (iskra_model::Alpha::PremultipliedWhite, "Premultiplied with White", "The colours were kept as they look over white"),
                        ];
                        let said = modes.iter().find(|mode| mode.0 == layer.alpha).map_or("", |mode| mode.1);
                        let mut chosen = layer.alpha;
                        ui.add_enabled_ui(transparent, |ui| {
                            egui::ComboBox::from_id_salt("picture alpha").selected_text(said).width(form::FIELD_WIDTH).show_ui(ui, |ui| {
                                for (alpha, title, hint) in modes {
                                    ui.selectable_value(&mut chosen, alpha, title).on_hover_text(hint);
                                }
                            });
                        });
                        if chosen != layer.alpha {
                            self.run("layer.setTransparency", json!({ "layer": layer.id.0, "alpha": chosen }));
                        }
                    });
                }
                None => {
                    ui.weak(format!("Drawn at {}× the shot's resolution", layer.density));
                }
            }
            // Its art layers, each seen or not, in the window and in a render.
            ui.add_space(4.0);
            ui.separator();
            ui.horizontal_top(|ui| {
                form::name(ui, "Art layers").on_hover_text("Which of the drawings' art layers are seen. One that is switched off is kept as it is");
                #[cfg(test)]
                self.properties.drawn.art_switches.clear();
                for (kind, title) in [(ArtLayerKind::Overart, "Over"), (ArtLayerKind::LineArt, "Line"), (ArtLayerKind::ColourArt, "Colour")] {
                    let mut shown = !layer.art_off.contains(&kind);
                    let switch = ui.checkbox(&mut shown, title);
                    #[cfg(test)]
                    self.properties.drawn.art_switches.push((kind, switch.rect));
                    if switch.changed() {
                        self.run("layer.setArtShown", json!({ "layer": layer.id.0, "artLayer": kind, "shown": shown }));
                    }
                }
            });
            // Its node's outputs of its art layers, in the node view.
            ui.horizontal_top(|ui| {
                form::name(ui, "");
                let mut shown = layer.art_ports;
                let hint = "Show an output for each art layer on the layer's node, beside its flat one: a wire from one gives that art layer alone";
                let switch = ui.checkbox(&mut shown, "Show Ports").on_hover_text(hint);
                #[cfg(test)]
                {
                    self.properties.drawn.art_ports = Some(switch.rect);
                }
                if switch.changed() {
                    self.run("layer.setArtPorts", json!({ "layer": layer.id.0, "shown": shown }));
                }
            });
            // As its own pose has it: what it shows is what its commands set.
            match self.deformer_in_hand(shot, layer).and_then(|id| shot.deformer(id)) {
                Some(bones) => self.bones_properties(ui, shot, bones),
                None => self.properties.bones_edit = None,
            }
            return;
        };
        self.properties.bones_edit = None;
        ui.horizontal(|ui| {
            ui.add(icons::image("peg", icons::SIZE, Theme::of(ui.ctx()).text));
            ui.strong(&peg.name);
        });
        ui.weak(parented(peg.parent));
        // A peg wired from bones follows one of their points: their end unless another is chosen.
        if let Some(follow) = peg.follows {
            let bones = shot.deformer(follow.deformer);
            let name = bones.map_or("?", |bones| bones.name.as_str());
            ui.add_space(4.0);
            ui.separator();
            ui.horizontal_top(|ui| {
                form::name(ui, "Follows").on_hover_text(
                    "The peg is carried as that point of the bones is posed, and what it carries is not bent. \
                     Wire the bones into it in the node view, or cut that wire to stop",
                );
                // A chain's joints, the start first, or a curve's or an envelope's points.
                let points: Vec<(Option<usize>, String)> = match bones {
                    Some(bones) if bones.is_curve() || !bones.spine.is_empty() => {
                        (0..bones.spine.len()).map(|at| (Some(at), format!("Point {}", at + 1))).collect()
                    }
                    Some(bones) => (0..=bones.bones.len()).map(|at| (Some(at), if at == 0 { "Start".to_string() } else { format!("Joint {at}") })).collect(),
                    None => Vec::new(),
                };
                let said = |point: Option<usize>| points.iter().find(|(at, _)| *at == point).map_or("End".to_string(), |(_, name)| name.clone());
                let mut chosen = follow.point;
                ui.label(format!("{name} at"));
                egui::ComboBox::from_id_salt("followed point").selected_text(said(chosen)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, "End").on_hover_text("The end, wherever it is as joints are put in and taken out");
                    for (at, name) in &points {
                        ui.selectable_value(&mut chosen, *at, name);
                    }
                });
                if chosen != follow.point {
                    self.run("peg.setFollow", json!({ "peg": peg.id.0, "deformer": follow.deformer.0, "point": chosen }));
                }
            });
            // The drawings right under it bent by the bones, or carried.
            let mut bends = follow.bends;
            let hint = "Bend what it carries: the drawings right under the peg are bent by the bones, as their own drawing is, and the pegs \
                        under it ride the point it follows. Off, all it carries is carried by the point, not bent";
            if ui.checkbox(&mut bends, "Bend What It Carries").on_hover_text(hint).changed() {
                self.run("peg.setFollow", json!({ "peg": peg.id.0, "deformer": follow.deformer.0, "point": follow.point, "bends": bends }));
            }
        }
        // What it takes from above: its parent's pegs and the bones it or its parent follows.
        if peg.follows.is_none() {
            ui.add_space(4.0);
            ui.separator();
        }
        let rides = shot.peg_above(peg.parent).filter(|_| peg.follows.is_none()).and_then(|parent| Some((parent, parent.follows?)));
        if let Some((parent, follow)) = rides {
            let bones = shot.deformer(follow.deformer);
            let point = match (follow.point, bones) {
                (None, _) => "End".to_string(),
                (Some(at), Some(bones)) if bones.is_curve() || !bones.spine.is_empty() => format!("Point {}", at + 1),
                (Some(0), _) => "Start".to_string(),
                (Some(at), _) => format!("Joint {at}"),
            };
            ui.horizontal_top(|ui| {
                form::name(ui, "Rides").on_hover_text(
                    "The parent peg follows bones, which carry the peg too: what it inherits below is taken from them as well, \
                     and without the rotation it rides the point without turning with it",
                );
                ui.label(format!("{} at {point}, through {}", bones.map_or("?", |bones| bones.name.as_str()), parent.name));
            });
        }
        ui.horizontal_top(|ui| {
            form::name(ui, "Inherits").on_hover_text(
                "What the peg takes from its parent peg and the bones it or its parent follows; the pegs above the parent always count. \
                 Without the position its pivot stays where its own values put it; without the rotation or the scale \
                 it goes where the parent puts it, and is not turned or scaled by it",
            );
            let mut inherit = peg.inherit;
            ui.vertical(|ui| {
                ui.checkbox(&mut inherit.position, "Position");
                ui.checkbox(&mut inherit.rotation, "Rotation");
                ui.checkbox(&mut inherit.scale, "Scale");
            });
            if inherit != peg.inherit {
                let params = json!({ "peg": peg.id.0, "position": inherit.position, "rotation": inherit.rotation, "scale": inherit.scale });
                self.run("peg.setInherit", params);
            }
        });
        ui.add_space(4.0);
        ui.separator();
        let (frame, pose) = (self.panel_frame(), peg.transform_at(self.panel_frame()));
        self.key_controls(ui, peg);
        self.ease_and_path(ui, Some(timeline::Keyed::Peg(peg.id, None)));
        ui.add_space(4.0);
        ui.separator();
        let mut edited = self.properties.peg_edit.filter(|(id, _)| *id == peg.id).map_or(pose, |(_, transform)| transform);
        let before = edited;
        let carries_camera = self.shot().is_some_and(|shot| shot.ancestors(shot.camera.parent).any(|above| above.id == peg.id));
        let tilting = !carries_camera && (edited.tilts() || self.properties.tilt_shown == Some(peg.id));
        // A value is being dragged, or typed into.
        let mut busy = false;
        let mut fields = Vec::new();
        let mut flip = [false; 2];
        egui::Grid::new("peg transform").num_columns(3).show(ui, |ui| {
            let mut field = |ui: &mut egui::Ui, value: &mut f64, speed: f64, limit: f64, suffix: &str| {
                let field = ui.add(egui::DragValue::new(value).speed(speed).range(-limit..=limit).max_decimals(2).suffix(suffix));
                busy |= field.dragged() || field.has_focus();
                fields.push(field.rect);
            };
            form::name(ui, "Position");
            field(ui, &mut edited.position[0], 1.0, 1e6, "");
            field(ui, &mut edited.position[1], 1.0, 1e6, "");
            ui.end_row();
            form::name(ui, "Depth").on_hover_text(
                "Towards the viewer. What is nearer is drawn over what is farther, whichever composite it is on; \
                 at the same depth the composites decide. A small step is enough to put one thing over another",
            );
            field(ui, &mut edited.depth, 0.01, 1e6, "");
            ui.end_row();
            form::name(ui, "Rotation").on_hover_text("Clockwise, about the pivot");
            field(ui, &mut edited.rotation, 0.5, 1e6, "°");
            ui.end_row();
            form::name(ui, "Scale");
            field(ui, &mut edited.scale[0], 0.01, 1e4, "");
            field(ui, &mut edited.scale[1], 0.01, 1e4, "");
            let hint = "Scale both ways alike: one value changed here takes the other along, and so does any handle of the Transform tool's box. \
                        Shift, while a handle is dragged, is the other way about";
            let link = ui.add(egui::Button::image(icons::image("link", 14.0, Theme::of(ui.ctx()).text)).selected(self.tools.uniform)).on_hover_text(hint);
            if link.clicked() {
                self.tools.uniform = !self.tools.uniform;
            }
            #[cfg(test)]
            {
                self.properties.drawn.uniform = Some(link.rect);
            }
            ui.end_row();
            // Mirrored left for right, or top for bottom: its scale that way made the other way,
            // keyed as a scale is.
            form::name(ui, "");
            let hint = "Mirror what the peg carries, left for right, about its pivot: its scale across the other way";
            let across = ui.selectable_label(edited.scale[0] < 0.0, "Flip X").on_hover_text(hint);
            let hint = "Mirror what the peg carries, top for bottom, about its pivot: its scale down the other way";
            let down = ui.selectable_label(edited.scale[1] < 0.0, "Flip Y").on_hover_text(hint);
            flip = [across.clicked(), down.clicked()];
            #[cfg(test)]
            {
                self.properties.drawn.flip_x = Some(across.rect);
                self.properties.drawn.flip_y = Some(down.rect);
            }
            ui.end_row();
            form::name(ui, "Skew");
            field(ui, &mut edited.skew, 0.5, 85.0, "°");
            ui.end_row();
            form::name(ui, "Pivot").on_hover_text("The point that turning, scaling and tilting leave where it is");
            field(ui, &mut edited.pivot[0], 1.0, 1e6, "");
            field(ui, &mut edited.pivot[1], 1.0, 1e6, "");
            ui.end_row();
            // Most pegs face the viewer squarely: the tilt is shown for one that is asked to lean.
            if tilting {
                form::name(ui, "Tilt").on_hover_text(
                    "Leans what the peg carries out of the picture, about the pivot: its top away from the viewer, and its right side away. \
                     The camera then sees it in perspective, as a floor or a wall",
                );
                field(ui, &mut edited.tilt[0], 0.5, 360.0, "°");
                field(ui, &mut edited.tilt[1], 0.5, 360.0, "°");
                ui.end_row();
            }
        });
        // Driven, what its driver adds on the frame that is showing, and what it comes to: the
        // values above are its own, which the driver adds to (plan §8.8).
        if let Some(driver) = shot.driver_of(peg.id).filter(|driver| !driver.off) {
            let (amounts, total) = (shot.amounts(driver, frame), shot.pose(peg, frame));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.strong("ƒ").on_hover_text("Driven: a Driver node adds to these values on every frame");
                ui.weak(format!("Driven by {}", driver.name));
                if ui.small_button("Pick").on_hover_text("Pick the driver, to change its expressions").clicked() {
                    self.picked = std::iter::once(driver.id.0).collect();
                }
            });
            #[cfg(test)]
            {
                self.properties.drawn.driven = iskra_model::Driven::ALL.into_iter().filter_map(|driven| Some((driven, amounts.of(driven)?))).collect();
            }
            egui::Grid::new("peg driven").num_columns(3).show(ui, |ui| {
                for driven in iskra_model::Driven::ALL {
                    let Some(amount) = amounts.of(driven) else { continue };
                    let (name, value) = match driven {
                        iskra_model::Driven::X => ("Position X", total.position[0]),
                        iskra_model::Driven::Y => ("Position Y", total.position[1]),
                        iskra_model::Driven::Rotation => ("Rotation", total.rotation),
                        iskra_model::Driven::ScaleX => ("Scale X", total.scale[0]),
                        iskra_model::Driven::ScaleY => ("Scale Y", total.scale[1]),
                        iskra_model::Driven::Skew => ("Skew", total.skew),
                        iskra_model::Driven::Depth => ("Depth", total.depth),
                    };
                    form::name(ui, name);
                    ui.weak(format!("{amount:+.2}"));
                    ui.label(format!("= {value:.2}"));
                    ui.end_row();
                }
            });
            if amounts.failed {
                ui.colored_label(Theme::of(ui.ctx()).danger, "On this frame a value it gives comes to no number, and adds nothing");
            }
        }
        // Scaled both ways alike, the value that was not changed goes by as much as the one that was.
        if self.tools.uniform {
            for (changed, other) in [(0, 1), (1, 0)] {
                if edited.scale[changed] != before.scale[changed] && edited.scale[other] == before.scale[other] {
                    // Against what the peg has, not what the drag had a moment ago, which would
                    // add up what is rounded away.
                    let from = if pose.scale[changed].abs() > 1e-9 { pose.scale } else { before.scale };
                    let by = if from[changed].abs() > 1e-9 { edited.scale[changed] / from[changed] } else { 1.0 };
                    edited.scale[other] = (from[other] * by).clamp(-1e4, 1e4);
                }
            }
        }
        // After the scale both ways alike, which would flip the other way too.
        for (way, flipped) in flip.into_iter().enumerate() {
            if flipped {
                edited.scale[way] = -edited.scale[way];
            }
        }

        form::row(ui, "", |ui| ui.checkbox(&mut self.prefs.keep_size, "Keep its size")).on_hover_text(
            "When the depth is changed here, scale and move the peg so that what it carries looks the same from the camera. \
             Only how it moves against the rest, when the camera moves, is then different",
        );
        if carries_camera {
            form::row(ui, "", |ui| ui.weak("The camera is not tilted yet: this peg moves it."));
        } else {
            let mut leans = tilting;
            let hint = "Lean what this peg carries out of the picture plane, as a floor or a wall. Switched off, it faces the viewer squarely again";
            if form::row(ui, "", |ui| ui.checkbox(&mut leans, "Tilt in depth")).on_hover_text(hint).changed() {
                self.properties.tilt_shown = leans.then_some(peg.id);
                if !leans {
                    edited.tilt = [0.0, 0.0];
                }
            }
        }
        #[cfg(test)]
        {
            self.properties.drawn.fields = fields;
        }
        if edited != before {
            self.properties.peg_edit = Some((peg.id, edited));
        }
        ui.add_space(4.0);
        ui.separator();
        // The pivot is where the peg turns, not how it is moved: it stays, as by the shortcuts.
        let rest = Transform { pivot: edited.pivot, ..Transform::default() };
        let reset = form::row(ui, "", |ui| ui.add_enabled(edited != rest, egui::Button::new("Reset")))
            .on_hover_text("Back to where it was drawn: nothing moved, turned or scaled. The pivot stays where it is")
            .clicked();
        if reset {
            self.properties.peg_edit = Some((peg.id, rest));
        }
        if busy {
            return;
        }
        // Let go: what changed goes to the project, as one step.
        let Some((_, to)) = self.properties.peg_edit.take().filter(|(id, _)| *id == peg.id) else { return };
        let (from, mut params) = (pose, json!({ "peg": peg.id.0, "frame": frame }));
        for (name, old, new) in
            [("position", from.position, to.position), ("scale", from.scale, to.scale), ("pivot", from.pivot, to.pivot), ("tilt", from.tilt, to.tilt)]
        {
            if old != new {
                params[name] = json!(new);
            }
        }
        for (name, old, new) in [("rotation", from.rotation, to.rotation), ("skew", from.skew, to.skew), ("depth", from.depth, to.depth)] {
            if old != new {
                params[name] = json!(new);
            }
        }
        // A change of depth alone can take the position and the scale along, but not a reset,
        // which leaves the peg at rest.
        if self.prefs.keep_size && !reset && params.as_object().is_some_and(|given| given.len() == 3 && given.contains_key("depth")) {
            params["keepSize"] = json!(true);
        }
        if params.as_object().is_some_and(|given| given.len() > 2) {
            self.run("peg.setTransform", self.animated("peg.setTransform", params));
        }
    }

    /// The bones that bend the selected layer (plan §4.5): their pose on the frame in numbers,
    /// and its keyframe. A value is dragged or typed; the viewport follows while it changes,
    /// and the project gets it once, when it is let go.
    fn bones_properties(&mut self, ui: &mut egui::Ui, shot: &Shot, bones: &Deformer) {
        let frame = self.panel_frame();
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(icons::image("bones", icons::SIZE, Theme::of(ui.ctx()).text));
            ui.strong(&bones.name);
        });
        let bent: Vec<&str> = shot.layers.iter().filter(|layer| shot.bends(layer, bones.id)).map(|layer| layer.name.as_str()).collect();
        ui.weak(format!("Bends {}", bent.join(", ")));
        // Where it is on a wire of deformers: what it bends after, and what bends it after.
        let below = shot.deformers.iter().filter(|below| below.above == Some(bones.id)).map(|below| format!("Bends what {} has shaped", below.name));
        let above = bones.above.and_then(|id| shot.deformer(id)).map(|above| format!("Bent on by {}, above it", above.name));
        for said in below.chain(above) {
            ui.weak(said);
        }
        let mut always = bones.always_visible;
        let hint = "Show it faintly, whichever layer is selected and whichever tool is in hand. It is never rendered";
        if form::row(ui, "", |ui| ui.checkbox(&mut always, "Always Visible")).on_hover_text(hint).changed() {
            self.run("deformer.setAlwaysVisible", json!({ "deformer": bones.id.0, "visible": always }));
        }
        ui.add_space(4.0);
        ui.separator();
        let at = json!({ "deformer": bones.id.0, "frame": frame });
        match bones.interp(frame) {
            None => {
                let hint = "Key the pose on this frame: every bone's turn, and where the chain starts. Once keyed, changing one on another frame keys it there";
                if form::row(ui, "Keyframe", |ui| ui.button("Add Keyframe")).on_hover_text(hint).clicked() {
                    self.run("deformer.setKey", at);
                }
                form::row(ui, "", |ui| {
                    ui.weak(if bones.is_animated() { "Between keyframes. A change here makes one." } else { "Not animated: the same on every frame." })
                });
            }
            Some(_) => {
                if form::row(ui, "Keyframe", |ui| ui.button("Remove Keyframe")).clicked() {
                    self.run("deformer.removeKey", at);
                }
            }
        }
        let layer = self
            .layer
            .filter(|id| shot.layers.iter().any(|layer| layer.id == *id && shot.bends(layer, bones.id)))
            .or_else(|| shot.layers.iter().find(|layer| shot.bends(layer, bones.id)).map(|layer| layer.id));
        self.ease_and_path(ui, layer.map(|layer| timeline::Keyed::Bones(bones.id, layer, None)));
        ui.add_space(4.0);
        ui.separator();
        // The setup pose, as it lies at rest, put back on the frame.
        let hint = if bones.is_curve() {
            "Put every point back where it lies at rest, with its rest's handles, on this frame: keyed here or not as the Animate switch has it"
        } else {
            "Put the chain back as it lies at rest on this frame: its start where it was set up, every bone unturned and at its length. \
             Keyed here or not as the Animate switch has it. The goal of its IK goes back with it, but not one that is a peg"
        };
        let reset = form::row(ui, "Setup pose", |ui| ui.button("Reset")).on_hover_text(hint);
        #[cfg(test)]
        {
            self.properties.drawn.bones_reset = Some(reset.rect);
        }
        if reset.clicked() {
            self.pose_reset(bones.id, frame);
        }
        // A curve's points: where each is on the frame, in numbers, as the Bones tool moves them.
        if bones.is_curve() {
            let what = if bones.is_envelope() { "An envelope" } else { "A curve" };
            ui.weak(format!("{what} through {} points. Move them with the Bones tool, or here.", bones.spine.len()));
            ui.add_space(4.0);
            // A point's two circles, which the Bones tool shows and drags.
            let mut edited = self.properties.bones_edit.take().filter(|edited| edited.id == bones.id).unwrap_or_else(|| bones.clone());
            let (mut busy, mut fields) = (false, Vec::new());
            // The points' circles fitted to what the curve bends, as a start to set them from.
            if !edited.is_envelope() {
                let hint = "Set every point's circles from what the curve bends: its reach a little past the farthest of the drawings \
                            beside the line there, its fade a quarter wider. A start to set them by hand from, in the viewport or here";
                if form::row(ui, "Reach", |ui| ui.button("Fit Reach")).on_hover_text(hint).clicked() {
                    self.run("deformer.fitReach", json!({ "deformer": bones.id.0, "frame": frame }));
                }
            }
            egui::Grid::new("curve reach").num_columns(3).show(ui, |ui| {
                for point in 0..edited.spine.len() {
                    // Where the point is on this frame, in the layer's own space: the pose,
                    // keyed here as the Animate switch has it.
                    let text = egui::RichText::new(format!("Point {} at", point + 1));
                    form::name(ui, if self.viewport.bone_joint == Some(point) { text.strong() } else { text }).on_hover_text(
                        "Where the point is on this frame, across and down, in the layer's own units, with the pegs wired into the \
                         curve's ports. Changing it poses the curve, keyed here or not as the Animate switch has it. The last point, \
                         where a peg in the end port puts it, is moved by that peg",
                    );
                    // Where it is seen: the first point carried by the peg in the start port,
                    // the last where the peg in the end port puts it, which can't be moved here.
                    let wired = shot.wired(&edited, frame).map(std::borrow::Cow::into_owned).unwrap_or_else(|| edited.clone());
                    let pinned = wired.pinned.is_some() && point + 1 == edited.spine.len();
                    let placed = wired.joints(Some(frame))[point];
                    let (mut x, mut y) = (placed.x, placed.y);
                    for value in [&mut x, &mut y] {
                        let field = ui.add_enabled(!pinned, egui::DragValue::new(value).speed(0.5).range(-1e6..=1e6).max_decimals(2));
                        busy |= field.dragged() || field.has_focus();
                        fields.push(field.rect);
                    }
                    if (x, y) != (placed.x, placed.y) {
                        // A move of the start taken back through its peg, onto its own pose.
                        let by = bones::held_back(&wired, point, [x - placed.x, y - placed.y]);
                        let own = edited.joints(Some(frame))[point];
                        edited.pose_knot(point, frame, [own.x + by[0], own.y + by[1]]);
                    }
                    ui.end_row();
                    let text = egui::RichText::new(format!("Point {} reach", point + 1));
                    form::name(ui, if self.viewport.bone_joint == Some(point) { text.strong() } else { text }).on_hover_text(
                        "Two circles about the point: how far to the side of the line the drawing is carried here. Within the first it follows the line wholly; \
                         from there less, and at the second and beyond it stays as it was drawn. Both at 0: no limit",
                    );
                    let [mut reach, mut fade] = edited.circles(point);
                    for value in [&mut reach, &mut fade] {
                        let field = ui.add(egui::DragValue::new(value).speed(0.5).range(0.0..=1e6).max_decimals(2));
                        busy |= field.dragged() || field.has_focus();
                        fields.push(field.rect);
                    }
                    // The second circle is never inside the first: whichever is changed takes the other along.
                    if fade < reach {
                        if reach != bones.circles(point)[0] { fade = reach } else { reach = fade }
                    }
                    edited.set_circles(point, [reach, fade]);
                    ui.end_row();
                }
                // How far from each end what is drawn is not stretched.
                if !edited.is_envelope() {
                    form::name(ui, "Stiff ends").on_hover_text(
                        "How far from the first point and from the last, along the line, what is drawn is only moved and turned \
                         with the curve, never stretched, so that a round end or a hand keeps its shape: the rest of the line \
                         stretches the more. In the layer's own units; at 0 the stretch is even",
                    );
                    for end in &mut edited.ends {
                        let field = ui.add(egui::DragValue::new(end).speed(0.5).range(0.0..=1e6).max_decimals(2));
                        busy |= field.dragged() || field.has_focus();
                        fields.push(field.rect);
                    }
                    ui.end_row();
                    // Whether a tight bend turns its inside over itself.
                    form::name(ui, "Tight bends");
                    let folds = ui.checkbox(&mut edited.folds, "Fold").on_hover_text(
                        "Where the curve bends tighter than the drawing is wide, what is on the inside of the bend turns over \
                         itself, past the middle of the bend. Off, it is squeezed towards the line instead and never gets there",
                    );
                    fields.push(folds.rect);
                    ui.end_row();
                    on_top_row(ui, &mut edited.start_on_top);
                }
            });
            // The selected point: where it lies at rest, and its handles, each from the
            // point. While the rest is edited the handles are the rest's, else the pose's.
            let at_rest = self.tools.rest();
            if let Some(point) = self.viewport.bone_joint.filter(|point| *point < edited.spine.len()) {
                ui.add_space(4.0);
                ui.separator();
                ui.strong(format!("Point {}", point + 1));
                egui::Grid::new("curve point").num_columns(3).show(ui, |ui| {
                    let mut pair = |ui: &mut egui::Ui, [mut x, mut y]: [f64; 2]| {
                        for value in [&mut x, &mut y] {
                            let field = ui.add(egui::DragValue::new(value).speed(0.5).range(-1e6..=1e6).max_decimals(2));
                            busy |= field.dragged() || field.has_focus();
                            fields.push(field.rect);
                        }
                        [x, y]
                    };
                    form::name(ui, "At rest").on_hover_text(
                        "Where the point lies at rest, across and down, in the layer's own units: on the drawing as it was drawn. \
                         It is the same on every frame, and the pose moves the point from there",
                    );
                    let was = edited.spine[point].at;
                    let now = pair(ui, was);
                    if now != was {
                        let mut joints = edited.joints(None);
                        joints[point] = iskra_model::Point::new(now[0], now[1]);
                        edited = edited.with_rest_joints(&joints, 0.0);
                    }
                    ui.end_row();
                    // Posed, as the shot shows them: with the pegs wired into the curve's ports.
                    let held = |curve: &Deformer| shot.wired(curve, frame).map(std::borrow::Cow::into_owned).unwrap_or_else(|| curve.clone());
                    let shown = |curve: &Deformer| if at_rest { curve.handles(point) } else { held(curve).handles_at(point, frame) }.unwrap_or_default();
                    let hint = if at_rest {
                        "from the point, across and down, at rest. It shapes how the line passes the point on the drawing as it was drawn"
                    } else {
                        "from the point, across and down, on this frame. Changing it poses the curve: \
                         keyed here or not as the Animate switch has it. With the Bones tool, it is the rest's"
                    };
                    // An end of a curve has the one handle: no line runs on from it.
                    let (last, closed) = (edited.spine.len() - 1, edited.is_envelope());
                    for (out, runs) in [(false, closed || point > 0), (true, closed || point < last)] {
                        if !runs {
                            continue;
                        }
                        let (name, way) = if out { ("Handle out", "leaves by") } else { ("Handle in", "arrives by") };
                        form::name(ui, name).on_hover_text(format!("The handle the line {way}, {hint}"));
                        let mut handles = shown(&edited);
                        let was = if out { handles.out } else { handles.into };
                        let now = pair(ui, was);
                        if now != was {
                            *(if out { &mut handles.out } else { &mut handles.into }) = now;
                            if at_rest {
                                edited.spine[point].bend = Some(handles);
                            } else {
                                let mut posed = held(&edited);
                                posed.pose_bend(point, frame, handles);
                                edited = Deformer { carried: None, pinned: None, ..posed };
                            }
                        }
                        ui.end_row();
                    }
                });
            }
            #[cfg(test)]
            {
                self.properties.drawn.bone_fields = fields;
            }
            if busy {
                self.properties.bones_edit = Some(edited);
                return;
            }
            // Let go: a point whose rest was moved is laid there, and nothing else was changed.
            if bones.spine.iter().zip(&edited.spine).any(|(was, now)| was.at != now.at) {
                let mut params = bones::rest_of(&edited);
                params["deformer"] = json!(bones.id.0);
                self.run("deformer.setRest", params);
                return;
            }
            // A handle that was changed: of the rest, or as a pose on the frame.
            for point in 0..bones.spine.len() {
                let (was, now) = (bones.spine[point].bend, edited.spine[point].bend);
                if let (true, Some(bend)) = (was != now, now) {
                    self.run("deformer.setBend", json!({ "deformer": bones.id.0, "knot": point, "into": bend.into, "out": bend.out }));
                } else if bones.spine[point].bent_at(frame) != edited.spine[point].bent_at(frame)
                    && let Some(bend) = shot.wired(&edited, frame).and_then(|posed| posed.handles_at(point, frame))
                {
                    self.pose(json!({ "deformer": bones.id.0, "frame": frame, "knot": point, "into": bend.into, "out": bend.out }));
                }
            }
            // A point that was moved is posed there, each as a step.
            let (was, now) = (bones.joints(Some(frame)), edited.joints(Some(frame)));
            for (point, (was, now)) in was.iter().zip(&now).enumerate() {
                if (was.x - now.x).abs() > 1e-9 || (was.y - now.y).abs() > 1e-9 {
                    self.pose(json!({ "deformer": bones.id.0, "frame": frame, "knot": point, "to": [now.x, now.y] }));
                }
            }
            for point in 0..bones.spine.len() {
                let [reach, fade] = edited.circles(point);
                if [reach, fade] != bones.circles(point) {
                    self.run("deformer.setWeights", json!({ "deformer": bones.id.0, "knot": point, "reach": reach, "fade": fade }));
                }
            }
            if edited.ends != bones.ends {
                self.run("deformer.setWeights", json!({ "deformer": bones.id.0, "ends": edited.ends }));
            }
            if edited.folds != bones.folds {
                self.run("deformer.setWeights", json!({ "deformer": bones.id.0, "folds": edited.folds }));
            }
            if edited.start_on_top != bones.start_on_top {
                self.run("deformer.setWeights", json!({ "deformer": bones.id.0, "startOnTop": edited.start_on_top }));
            }
            return;
        }
        let mut edited = self.properties.bones_edit.take().filter(|edited| edited.id == bones.id).unwrap_or_else(|| bones.clone());
        // A value is being dragged, or typed into.
        let mut busy = false;
        let mut fields = Vec::new();
        let mut field = |ui: &mut egui::Ui, value: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str| {
            let field = ui.add(egui::DragValue::new(value).speed(speed).range(range).max_decimals(2).suffix(suffix));
            busy |= field.dragged() || field.has_focus();
            fields.push(field.rect);
        };
        egui::Grid::new("bones pose").num_columns(3).show(ui, |ui| {
            form::name(ui, "Offset").on_hover_text("How far the chain's start is moved from where it lies at rest");
            let mut offset = edited.offset_at(frame);
            field(ui, &mut offset[0], 1.0, -1e6..=1e6, "");
            field(ui, &mut offset[1], 1.0, -1e6..=1e6, "");
            ui.end_row();
            if offset != edited.offset_at(frame) {
                edited.pose_offset(frame, offset);
            }
            form::name(ui, "");
            ui.weak("Turn").on_hover_text("How far the bone is turned from its rest, clockwise, about its start");
            ui.weak("Length").on_hover_text("How long the bone is, against its length at rest. What it holds is stretched along it");
            ui.end_row();
            for bone in 0..edited.bones.len() {
                form::name(ui, format!("Bone {}", bone + 1)).on_hover_text(format!("{:.0} long at rest", edited.bones[bone].length));
                let (mut turn, mut stretch) = (edited.bones[bone].turn_at(frame), edited.bones[bone].stretch_at(frame));
                field(ui, &mut turn, 0.5, -3600.0..=3600.0, "°");
                field(ui, &mut stretch, 0.01, 0.05..=20.0, "×");
                ui.end_row();
                if turn != edited.bones[bone].turn_at(frame) {
                    edited.pose_turn(bone, frame, turn);
                }
                if stretch != edited.bones[bone].stretch_at(frame) {
                    edited.pose_stretch(bone, frame, stretch);
                }
            }
        });
        // IK (plan §4.18): a joint reaching for a goal, which the Transform tool drags.
        let mut ik_asked = None;
        #[cfg(test)]
        self.properties.drawn.ik_boxes.clear();
        if !bones.is_curve() {
            ui.add_space(4.0);
            ui.separator();
            let ik = bones.ik.as_ref();
            egui::Grid::new("bones ik").num_columns(2).show(ui, |ui| {
                form::name(ui, "IK").on_hover_text(
                    "A joint of the chain reaches for a goal, which the Transform tool drags: the bones up to it are turned so that it lies there, \
                     and their own turns only say which way they bend. Keyed as a switch, held from key to key; switched, the pose stays as it was",
                );
                let mut on = ik.is_some_and(|ik| ik.on_at(frame));
                let switch = ui.checkbox(&mut on, "");
                #[cfg(test)]
                self.properties.drawn.ik_boxes.push(switch.rect);
                if switch.changed() {
                    ik_asked = Some(json!({ "frame": frame, "on": on, "animate": self.animate() }));
                }
                ui.end_row();
                let Some(ik) = ik else { return };
                form::name(ui, "Reaching").on_hover_text("The joint that reaches for the goal: the chain's end, or the end of another bone");
                let name = |point: Option<usize>| point.map_or("End".to_string(), |at| format!("Joint {at}"));
                egui::ComboBox::from_id_salt("ik joint").selected_text(name(ik.point.filter(|at| *at < bones.bones.len()))).show_ui(ui, |ui| {
                    for point in std::iter::once(None).chain((1..bones.bones.len()).map(Some)) {
                        if ui.selectable_label(ik.point == point, name(point)).clicked() && ik.point != point {
                            ik_asked = Some(json!({ "joint": point.map_or(json!("end"), |at| json!(at)) }));
                        }
                    }
                });
                ui.end_row();
                form::name(ui, "Bend Back").on_hover_text(
                    "Two bones bend the other way: the joint, as an elbow or a knee, goes to the other side. Keyed as a switch, as IK is, held from key to key",
                );
                let mut flip = ik.flip_at(frame);
                let flipped = ui.checkbox(&mut flip, "");
                #[cfg(test)]
                self.properties.drawn.ik_boxes.push(flipped.rect);
                if flipped.changed() {
                    ik_asked = Some(json!({ "frame": frame, "flip": flip, "animate": self.animate() }));
                }
                ui.end_row();
                form::name(ui, "Stretch").on_hover_text(
                    "A goal out of reach has the bones grow along the line to it, each by the same part of its length, for squash and stretch; \
                     else they point at it. A squash keyed on a bone is kept either way",
                );
                let mut stretch = ik.stretch;
                let stretched = ui.checkbox(&mut stretch, "");
                #[cfg(test)]
                self.properties.drawn.ik_boxes.push(stretched.rect);
                if stretched.changed() {
                    ik_asked = Some(json!({ "stretch": stretch }));
                }
                ui.end_row();
                form::name(ui, "");
                if ui.small_button("Remove IK").on_hover_text("Take the IK away: the bones are posed by their own turns again").clicked() {
                    ik_asked = Some(json!({ "remove": true }));
                }
                ui.end_row();
            });
        }
        // How the bones share the drawing out between them: the same on every frame.
        ui.add_space(4.0);
        ui.separator();
        let mut remove = None;
        #[cfg(test)]
        self.properties.drawn.bone_removes.clear();
        egui::Grid::new("bones weights").num_columns(3).show(ui, |ui| {
            form::name(ui, "Stiffness").on_hover_text(
                "How sharply a bone's hold on the drawing falls off with distance. Higher, the parts along the bones are stiffer and the bend at a joint tighter; \
                 lower, the bend spreads further along the bones",
            );
            field(ui, &mut edited.stiffness, 0.05, 1.0..=12.0, "");
            ui.end_row();
            on_top_row(ui, &mut edited.start_on_top);
            for bone in 0..edited.bones.len() {
                form::name(ui, format!("Bone {} holds", bone + 1)).on_hover_text(
                    "How strongly the bone holds the drawing against the others. More, and it takes more of what lies between it and the next",
                );
                field(ui, &mut edited.bones[bone].hold, 0.02, 0.05..=20.0, "×");
                // Taken out of the chain: the first and the last make it shorter, one between
                // lets the bone before it reach to where this one ended.
                let hint = "Take this bone out of the chain. Between two others, the bone before it reaches to where this one ended; \
                            the other bones lie as they did and keep their poses";
                if edited.bones.len() > 1 {
                    let button = ui.small_button("Remove").on_hover_text(hint);
                    #[cfg(test)]
                    self.properties.drawn.bone_removes.push(button.rect);
                    // The joint that goes: where the bone starts, or for the last where it ends.
                    if button.clicked() {
                        remove = Some(if bone + 1 == edited.bones.len() { bone + 1 } else { bone });
                    }
                }
                ui.end_row();
            }
            // A joint's two circles, which the Bones tool shows and drags while the rest is edited.
            for joint in 1..edited.bones.len() {
                // The joint that is selected in the viewport is marked.
                let name = |what: &str| {
                    let text = egui::RichText::new(format!("Joint {joint} {what}"));
                    if self.viewport.bone_joint == Some(joint) { text.strong() } else { text }
                };
                form::name(ui, name("round")).on_hover_text(
                    "Two circles about the joint. Within the first the drawing goes round the joint at its full width, as an elbow does; \
                     from there the roundness falls off, to nothing at the second, beyond which a sharp bend pinches. Both at 0: not round",
                );
                let bone = &mut edited.bones[joint];
                field(ui, &mut bone.round, 0.5, 0.0..=1e6, "");
                field(ui, &mut bone.fade, 0.5, 0.0..=1e6, "");
                // The second circle is never inside the first: whichever is dragged takes the other along.
                if bone.fade < bone.round {
                    let was = &bones.bones[joint];
                    if bone.round != was.round { bone.fade = bone.round } else { bone.round = bone.fade }
                }
                ui.end_row();
                form::name(ui, name("pull")).on_hover_text(
                    "Draws what is within the joint's circles towards the middle of the bend, the line at half the angle between the two bones: \
                     bent by 90°, the line at 45°. At 40% what is on either bone's side turns 40% of the way to that line; at 100% all of it turns \
                     by half the angle. Below 0 it is pushed from the middle, which bends more sharply",
                );
                let mut percent = edited.bones[joint].pull * 100.0;
                field(ui, &mut percent, 1.0, -100.0..=100.0, "%");
                edited.bones[joint].pull = percent / 100.0;
                ui.end_row();
                form::name(ui, name("crease")).on_hover_text(
                    "How sharp the inside of the bend is. At 100% what lies in the crook of the bend goes with the bone it is nearer, from either side, \
                     so the two sides meet in a sharp corner and fold over each other, while the outside stays round. At 0 the crook is round too, \
                     and shows a small round bite",
                );
                let mut percent = edited.bones[joint].crease * 100.0;
                field(ui, &mut percent, 1.0, 0.0..=100.0, "%");
                edited.bones[joint].crease = percent / 100.0;
                ui.end_row();
            }
        });
        #[cfg(test)]
        {
            self.properties.drawn.bone_fields = fields;
        }
        // Once the whole panel is drawn, so that it keeps its height and where it is scrolled to.
        if let Some(mut asked) = ik_asked {
            asked["deformer"] = json!(bones.id.0);
            self.run("deformer.setIk", asked);
            return;
        }
        if let Some(joint) = remove {
            self.run("deformer.removeBone", json!({ "deformer": bones.id.0, "joint": joint }));
            return;
        }
        if busy {
            self.properties.bones_edit = Some(edited);
            return;
        }
        // Let go: what changed goes to the project. One value is changed at a time, so it is
        // one step.
        let (to, chain) = (edited, json!({ "deformer": bones.id.0 }));
        let with = |extra: Value| {
            let mut params = chain.clone();
            if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
                params.extend(extra.clone());
            }
            params
        };
        if to.offset_at(frame) != bones.offset_at(frame) {
            self.pose(with(json!({ "frame": frame, "offset": to.offset_at(frame) })));
        }
        for (at, (was, is)) in bones.bones.iter().zip(&to.bones).enumerate() {
            if was.turn_at(frame) != is.turn_at(frame) {
                self.pose(with(json!({ "frame": frame, "bone": at, "turn": is.turn_at(frame) })));
            }
            if was.stretch_at(frame) != is.stretch_at(frame) {
                self.pose(with(json!({ "frame": frame, "bone": at, "stretch": is.stretch_at(frame) })));
            }
            if was.hold != is.hold {
                self.run("deformer.setWeights", with(json!({ "bone": at, "hold": is.hold })));
            }
            if (was.round, was.fade, was.pull, was.crease) != (is.round, is.fade, is.pull, is.crease) {
                let circles = json!({ "joint": at, "round": is.round, "fade": is.fade, "pull": is.pull, "crease": is.crease });
                self.run("deformer.setWeights", with(circles));
            }
        }
        if to.stiffness != bones.stiffness {
            self.run("deformer.setWeights", with(json!({ "stiffness": to.stiffness })));
        }
        if to.start_on_top != bones.start_on_top {
            self.run("deformer.setWeights", with(json!({ "startOnTop": to.start_on_top })));
        }
    }

    /// The keyframe on the current frame of a peg: add it or remove it. How keyframes ease and
    /// how the path passes through them is [`Iskra::ease_and_path`], below it.
    fn key_controls(&mut self, ui: &mut egui::Ui, peg: &Peg) {
        let frame = self.panel_frame();
        let at = json!({ "peg": peg.id.0, "frame": frame });
        if peg.animation.interp(frame).is_none() {
            let animated = !peg.animation.key_frames().is_empty();
            let hint = "Key the position, rotation, scale and skew on this frame. Once keyed, changing one on another frame keys it there";
            if form::row(ui, "Keyframe", |ui| ui.button("Add Keyframe")).on_hover_text(hint).clicked() {
                self.run("peg.setKey", at);
            }
            form::row(ui, "", |ui| ui.weak(if animated { "Between keyframes. A change here makes one." } else { "Not animated: the same on every frame." }));
            return;
        }
        if form::row(ui, "Keyframe", |ui| ui.button("Remove Keyframe")).clicked() {
            self.run("peg.removeKey", at);
        }
    }

    /// The keyframes Ease and Path work on: those picked on the timeline, whatever they are
    /// keys of, or with none picked the keyframe of `own`, the node in Properties, that the
    /// playhead is on. Those that ease at all: an Event's keys don't.
    pub(crate) fn eased_keys(&self, own: Option<timeline::Keyed>) -> Vec<(timeline::Keyed, u32)> {
        let Some(shot) = self.shot().filter(|_| self.page != Page::Storyboard) else { return Vec::new() };
        let frame = self.panel_frame();
        let keys = if self.timeline.picked_keys.is_empty() { own.map(|own| (own, frame)).into_iter().collect() } else { self.timeline.picked_keys.clone() };
        keys.into_iter().filter(|(of, frame)| of.eases(shot, *frame).is_some()).collect()
    }

    /// How keyframes ease and how a peg's path passes through them, apart from adding and
    /// removing the one on the current frame: for the keyframes picked on the timeline, all
    /// changed together as one step, or with none picked for the keyframe of `own` the
    /// playhead is on. Shown only where there are such keyframes; a choice the keyframes
    /// don't share shows as Mixed. Path is for pegs' position keyframes among them.
    fn ease_and_path(&mut self, ui: &mut egui::Ui, own: Option<timeline::Keyed>) {
        use timeline::Keyed;
        let keys = self.eased_keys(own);
        let Some(shot) = self.shot().cloned().filter(|_| !keys.is_empty()) else { return };
        ui.add_space(4.0);
        ui.separator();
        // Ease: what they share, or Mixed.
        let named = |(into, out): (Interp, Interp)| {
            let is = |(_, to_into, to_out): &(&str, Option<Interp>, Interp)| *to_out == out && to_into.is_none_or(|to_into| to_into == into);
            timeline::EASES.iter().find(|ease| is(ease)).map_or("Shaped by Hand", |ease| ease.0)
        };
        let eases: std::collections::BTreeSet<&str> = keys.iter().filter_map(|(of, frame)| of.eases(&shot, *frame)).map(named).collect();
        let now = if eases.len() == 1 { eases.first().copied().unwrap_or_default() } else { "Mixed" };
        let mut chosen = None;
        form::row(ui, "Ease", |ui| {
            egui::ComboBox::from_id_salt("keys ease").selected_text(now).width(form::FIELD_WIDTH).show_ui(ui, |ui| {
                for ease in timeline::EASES {
                    let hint = EASE_HINTS.iter().find(|(name, _)| *name == ease.0).map_or("", |hint| hint.1);
                    if ui.selectable_label(now == ease.0, ease.0).on_hover_text(hint).clicked() {
                        chosen = Some(ease);
                    }
                }
            });
        });
        if let Some((_, into, out)) = chosen {
            let one = |(of, frame): &(Keyed, u32)| {
                let mut params = of.params(json!({ "frame": frame, "out": out }));
                if let Some(into) = into {
                    params["into"] = json!(into);
                }
                json!({ "id": format!("{}.setEase", of.kind()), "params": params })
            };
            self.run("edit.batch", json!({ "commands": keys.iter().map(one).collect::<Vec<_>>(), "title": "Set Keyframe Ease" }));
        }
        // Path: of the pegs' keyframes that are of their position.
        let positions: Vec<(PegId, u32, Option<iskra_model::Bend>)> = keys
            .iter()
            .filter_map(|(of, frame)| match of {
                Keyed::Peg(peg, channel) if channel.is_none_or(|channel| channel == iskra_model::Channel::Position) => {
                    Some((*peg, *frame, shot.peg(*peg)?.animation.position.key(*frame)?.bend))
                }
                _ => None,
            })
            .collect();
        if positions.is_empty() {
            return;
        }
        let corner = Some(iskra_model::Bend::default());
        let named = |bend: Option<iskra_model::Bend>| match bend {
            None => "Smooth",
            bend if bend == corner => "Corner",
            _ => "Bent by Hand",
        };
        let paths: std::collections::BTreeSet<&str> = positions.iter().map(|(.., bend)| named(*bend)).collect();
        let now = if paths.len() == 1 { paths.first().copied().unwrap_or_default() } else { "Mixed" };
        let mut chosen = None;
        form::row(ui, "Path", |ui| {
            egui::ComboBox::from_id_salt("keys path").selected_text(now).width(form::FIELD_WIDTH).show_ui(ui, |ui| {
                if ui.selectable_label(now == "Smooth", "Smooth").on_hover_text("The path curves through the keyframe as the ones around it ask").clicked() {
                    chosen = Some(json!({ "smooth": true }));
                }
                if ui.selectable_label(now == "Corner", "Corner").on_hover_text("The path comes straight in and goes straight out").clicked() {
                    chosen = Some(json!({ "into": [0.0, 0.0], "out": [0.0, 0.0] }));
                }
            });
        });
        if let Some(bend) = chosen {
            let one = |(peg, frame, _): &(PegId, u32, Option<iskra_model::Bend>)| {
                let mut params = bend.clone();
                (params["peg"], params["frame"]) = (json!(peg.0), json!(frame));
                json!({ "id": "peg.setBend", "params": params })
            };
            self.run("edit.batch", json!({ "commands": positions.iter().map(one).collect::<Vec<_>>(), "title": "Set Keyframe Path" }));
        }
    }
}

/// A row of a chain's or a curve's weights: which part of the drawing is on top where it
/// folds over itself, the end or the start.
fn on_top_row(ui: &mut egui::Ui, start_on_top: &mut bool) {
    form::name(ui, "On top").on_hover_text(
        "Where the drawing folds over itself, the part nearer this end of the bones or the curve is drawn over the other: \
         the end, as a tail curling over itself has its tip on top, or the start",
    );
    egui::ComboBox::from_id_salt("on top").selected_text(if *start_on_top { "Start" } else { "End" }).show_ui(ui, |ui| {
        ui.selectable_value(start_on_top, false, "End");
        ui.selectable_value(start_on_top, true, "Start");
    });
    ui.end_row();
}
