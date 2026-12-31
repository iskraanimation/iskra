//! The tools strip, and the settings of the tool in hand (plan §7.3), as the tool options bar and
//! the Tool Properties panel show them.

use egui::Color32;
use iskra_model::{ArtContent, ArtLayerKind};
use serde_json::{Value, json};

use crate::theme::Theme;
use crate::viewport::{Lays, Tool, Tools};
use crate::{IskraApp, Turn, bones, commands, form, icons, palette, viewport};

/// Why a control that works on swatches alone is greyed on plain colour.
pub(crate) const PLAIN_COLOUR: &str = "The art here is plain colour: each pixel has its own colour and no swatch, so this works only on vector art";

impl IskraApp {
    /// The tools strip (plan §7.3): one icon per tool, down the left edge.
    pub(crate) fn tools_strip(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            // The order of both pages, the user's of 2026-10-26.
            for (tool, icon, title, id) in [
                (
                    Tool::Select,
                    "mouse-pointer-2",
                    "Select: click a drawing to select all of it, or drag a rectangle around a part; then drag it to move, with Shift only across or up and down, a corner or a side to scale, with Shift both ways alike, the handle above to turn",
                    "tool.select",
                ),
                (
                    Tool::Cutter,
                    "scissors",
                    "Cutter: draw an outline or a box across lines to cut them along its edge, and what is inside is selected apart, to move or delete; with Alt it is taken away. A flick across a line takes it off to the next crossing",
                    "tool.cutter",
                ),
                (Tool::Brush, "brush", "Brush", "tool.brush"),
                (Tool::Eraser, "eraser", "Eraser", "tool.eraser"),
                (Tool::Fill, "paint-bucket", "Paint Bucket: click inside lines to fill the colour art there with the swatch in hand", "tool.fill"),
                (
                    Tool::Shape,
                    "shapes",
                    "Shape: drag out a line, a rectangle or an ellipse, drawn with the brush in hand; which is in Tool Properties",
                    "tool.line",
                ),
                (
                    Tool::Eyedropper,
                    "eyedropper",
                    "Eyedropper: click on the drawing to take the swatch it is painted with there, and go back to the tool that was in hand",
                    "tool.eyedropper",
                ),
                (
                    Tool::Gradient,
                    "gradient",
                    "Gradient/Texture: click an area painted with a gradient or a picture to see where it lies, and drag its ends to move it",
                    "tool.gradient",
                ),
                (
                    Tool::Points,
                    "spline-pointer",
                    "Point Editor: click a shape of vector art to see its points, and drag them and their handles; click its line to add a point",
                    "tool.points",
                ),
                (
                    Tool::Text,
                    "text",
                    "Text: on a text layer, click to type, or drag a box whose lines wrap in its width; click a text to type in it, double-click to pick a word",
                    "tool.text",
                ),
                (
                    Tool::Zoom,
                    "zoom",
                    "Zoom: drag right or down to zoom in, left or up out; click to zoom in a step, Alt-click out; Shift-drag a box to fill the view with it",
                    "tool.zoom",
                ),
                (
                    Tool::Camera,
                    "camera",
                    "Camera: drag to pan the shot's camera, drag its round handle to roll it; zoom and keyframes are in Tool Properties",
                    "tool.camera",
                ),
                (
                    Tool::Bones,
                    "bones",
                    "Bones: lay a chain of bones on the layer's drawing and edit it at rest; the Transform tool poses it. Its settings are in Tool Properties",
                    "tool.bones",
                ),
                (Tool::Transform, "move", "Transform: drag to move the peg with what it carries, with Shift only across or up and down; drag just outside a corner of its box to turn it", "tool.transform"),
            ] {
                if icons::button(ui, icon, self.tools.tool == tool, &self.hint(title, id)).clicked() {
                    self.take_tool(tool);
                }
            }
        });
    }

    /// The Bones tool's bar (plan §4.5): what is done to the rest of the chain of the layer
    /// that is drawn on. The Transform tool's has the pose's.
    fn bones_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let Some(layer) = self.layer.and_then(|id| self.shot()?.layer(id).cloned()) else {
            place.note(ui, "Select a layer to give bones to.");
            return;
        };
        // Only a deformer that is picked, by its node or its row: with none, a drag lays a new one.
        let picked = self.bones_in_hand.filter(|(_, of)| *of == layer.id).map(|(bones, _)| bones);
        let chain = self.shot().and_then(|shot| shot.deformer(picked.filter(|bones| shot.bends(&layer, *bones))?).cloned());
        let Some(chain) = chain else {
            ui.separator();
            // What the first drag lays: a chain of bones, a curve or an envelope.
            place.row(ui, "Lays", |ui| {
                for (lays, icon, hint) in [
                    (Lays::Bones, "bones", "Bones: a chain of stiff parts that turn about joints, as an arm or a leg"),
                    (Lays::Curve, "lays-curve", "Curve: a smooth line through points, which the drawing follows as it bends, as a tail or a strand of hair"),
                    (
                        Lays::Envelope,
                        "lays-envelope",
                        "Envelope: a closed outline round a shape, which squashes, stretches and bulges with its points, as a belly or a cheek",
                    ),
                ] {
                    if icons::switch(ui, icon, self.tools.lays == lays, hint).clicked() {
                        self.tools.lays = lays;
                    }
                }
            });
            let what = match self.tools.lays {
                Lays::Bones => "bones: drag in the viewport along the drawing to lay the first.",
                Lays::Curve => "curve: drag in the viewport along the drawing to lay its first two points.",
                Lays::Envelope => "envelope: drag a box in the viewport round the shape to lay an oval of four points.",
            };
            let top = layer.deformer.and_then(|id| self.shot()?.deformer(id).map(|top| top.name.clone()));
            match top {
                Some(top) => place.note(
                    ui,
                    format!("A new {what} It goes over {top}, bending what that has shaped. To change {top}, select its node or its row of the timeline"),
                ),
                None => place.note(ui, format!("{} has no {what}", layer.name)),
            };
            return;
        };
        ui.separator();
        let (count, one, many) = if chain.is_curve() { (chain.spine.len(), "point", "points") } else { (chain.bones.len(), "bone", "bones") };
        place.note(ui, format!("{}, {count} {}", chain.name, if count == 1 { one } else { many }));
        let hint = format!("Show {} faintly, whichever layer is selected and whichever tool is in hand. It is never rendered", chain.name);
        if place.row(ui, "Always Visible", |ui| icons::switch(ui, "eye", chain.always_visible, &hint)).clicked() {
            self.run("deformer.setAlwaysVisible", json!({ "deformer": chain.id.0, "visible": !chain.always_visible }));
        }
        // A drag off the chain adds to it only while this is on; until then a click off it
        // selects the drawing under it.
        let (title, hint) = match chain.is_curve() {
            true => ("Add Points", "While on, a drag off the curve pulls a new point out of its end. Off, a click off it selects the drawing under it"),
            false => ("Add Bones", "While on, a drag off the chain pulls a new bone out of its end. Off, a click off it selects the drawing under it"),
        };
        let add = place.row(ui, title, |ui| icons::switch(ui, "bones-add", self.tools.add_bones, &format!("{title}: {hint}")));
        #[cfg(test)]
        {
            self.add_bones_switch = Some(add.rect);
        }
        if add.clicked() {
            self.tools.add_bones = !self.tools.add_bones;
        }
        // Which bone has how much of the drawing: seen while the holds and the stiffness are set.
        let hint = match chain.is_curve() {
            false => {
                "Show each bone's reach: dots all over the drawing in the colour of the bone that has most of that place, fainter where the others \
                      have much of it too. The stiffness and each bone's hold, in Properties, change it. Red dots, shown while posing, are where the \
                      bones turn the drawing over itself"
            }
            true => {
                "Show the curve's reach: dots all over what it bends and carries, each in the colour of where it lies along the line, the \
                 first point's blue, the second's magenta, and between two points between theirs; fainter where it takes less of the curve's \
                 move, none where it takes nothing, and darker where it is reached through a peg. The circles of the points change it. \
                 Red dots, shown while posing, are where the curve turns the drawing over itself"
            }
        };
        if place.row(ui, "", |ui| ui.add(egui::Button::new("Reach").selected(self.viewport.show_reach))).on_hover_text(hint).clicked() {
            self.viewport.show_reach = !self.viewport.show_reach;
        }
        // Under the reach: over what is moved through pegs too, and the folds.
        let mut extended = !self.prefs.reach_own_only;
        let hint = "Extended Reach: the reach shown also over what the deformer bends and carries through pegs, in a darker shade. \
                    Off, over its own layers alone";
        let extended_box = place.row(ui, "", |ui| ui.add_enabled(self.viewport.show_reach, egui::Checkbox::new(&mut extended, "Extended Reach")));
        if extended_box.on_hover_text(hint).changed() {
            self.prefs.reach_own_only = !extended;
        }
        let mut folds = !self.prefs.hide_folds;
        let hint = "Folds: red dots, while posing, wherever the deformer turns a drawing over itself";
        if place.row(ui, "", |ui| ui.checkbox(&mut folds, "Folds")).on_hover_text(hint).changed() {
            self.prefs.hide_folds = !folds;
        }
        let (title, least) = match (chain.is_envelope(), chain.is_curve()) {
            (true, _) => ("Remove Last Point", 3),
            (false, true) => ("Remove Last Point", 2),
            (false, false) => ("Remove Last Bone", 1),
        };
        let said = "Takes away what is at the chain's or the curve's end. The last of all takes the deformer with it";
        if place.row(ui, "", |ui| ui.button(title)).on_hover_text(said).clicked() {
            if count > least {
                // Laid anew without its last: through all but the last of its joints.
                let joints = chain.joints(None);
                let mut params = bones::rest_of(&chain.with_rest_joints(&joints[..joints.len() - 1], 0.0));
                params["deformer"] = json!(chain.id.0);
                self.run("deformer.setRest", params);
            } else {
                self.run("deformer.delete", json!({ "deformer": chain.id.0 }));
            }
        }
        // The selected joint of a chain of bones: taken out, with the bone that started at it.
        if let Some(joint) = self.viewport.bone_joint.filter(|joint| !chain.is_curve() && (1..chain.bones.len()).contains(joint)) {
            ui.separator();
            let named = format!("Joint {joint}");
            if place == form::Place::Bar {
                ui.label(&named);
            }
            let hint = "Takes the selected joint out of the chain: the bone before it reaches to where the bone after it ended, \
                        and the other bones lie as they did and keep their poses";
            if place.row(ui, named, |ui| ui.button("Remove")).on_hover_text(hint).clicked() {
                self.run("deformer.removeBone", json!({ "deformer": chain.id.0, "joint": joint }));
                self.viewport.bone_joint = None;
            }
        }
        // The selected point of a curve or an envelope: taken out, one put in after
        // it, and how the line passes it.
        if let Some(point) = self.viewport.bone_joint.filter(|point| chain.is_curve() && *point < chain.spine.len()) {
            ui.separator();
            let named = format!("Point {}", point + 1);
            if place == form::Place::Bar {
                ui.label(&named);
            }
            let at = json!({ "deformer": chain.id.0, "knot": point });
            place.row(ui, named, |ui| {
                if ui.add_enabled(count > least, egui::Button::new("Remove")).on_hover_text("Takes the selected point out of the line").clicked() {
                    self.run("deformer.removeKnot", at.clone());
                    self.viewport.bone_joint = None;
                }
                let has_next = chain.is_envelope() || point + 1 < count;
                let hint = "Puts a point in on the line, half way to the next. A drag that starts on the line puts one in where it starts";
                if ui.add_enabled(has_next, egui::Button::new("Add After")).on_hover_text(hint).clicked()
                    && self.run_for("deformer.insertKnot", json!({ "deformer": chain.id.0, "after": point })).is_some()
                {
                    self.viewport.bone_joint = Some(point + 1);
                }
            });
            place.row(ui, "", |ui| {
            let bend = chain.spine[point].bend;
            let hint = "The line passes the point smoothly, in the direction from the point before to the one after";
            if ui.add(egui::Button::new("Smooth").selected(bend.is_none())).on_hover_text(hint).clicked() && bend.is_some() {
                let mut params = at.clone();
                params["smooth"] = json!(true);
                self.run("deformer.setBend", params);
            }
            let corner = Some(iskra_model::Bend::default());
            let hint = "The line runs straight to the point and straight on from it. Drag a handle of a smooth point with Alt held for a corner with a curve on one side";
            if ui.add(egui::Button::new("Corner").selected(bend == corner)).on_hover_text(hint).clicked() && bend != corner {
                let mut params = at;
                (params["into"], params["out"]) = (json!([0, 0]), json!([0, 0]));
                self.run("deformer.setBend", params);
            }
            });
        }
        ui.separator();
        if place.row(ui, "", |ui| ui.button("Delete Bones")).on_hover_text("Takes the chain away: the layer is as it was drawn again").clicked() {
            self.run("deformer.delete", json!({ "deformer": chain.id.0 }));
        }
    }

    /// The Transform tool's settings for the bones of the layer in hand, which it poses: the
    /// keys of the pose, and what is done to the selected point of a curve on this frame.
    fn pose_options(&mut self, ui: &mut egui::Ui, chain: &iskra_model::Deformer) {
        let (frame, place) = (self.panel_frame(), self.tool_place);
        let keys = chain.key_frames();
        let keyed = keys.contains(&frame);
        place.row(ui, "Pose", |ui| {
            if ui
                .add_enabled(!keyed, egui::Button::new("Key Pose"))
                .on_hover_text("Keys the pose on this frame. From then on a bone dragged on another frame makes a key there")
                .on_disabled_hover_text("The pose has a key on this frame")
                .clicked()
            {
                self.run("deformer.setKey", json!({ "deformer": chain.id.0, "frame": frame }));
            }
            if ui.add_enabled(keyed, egui::Button::new("Remove Key")).on_disabled_hover_text("The pose has no key on this frame").clicked() {
                self.run("deformer.removeKey", json!({ "deformer": chain.id.0, "frame": frame }));
            }
        });
        let said = match keys.len() {
            0 => "not animated: a pose is for every frame".to_string(),
            1 => "1 key".to_string(),
            count => format!("{count} keys"),
        };
        place.note(ui, egui::RichText::new(said).weak());
        // The selected point of a curve, while it is posed: its handles put back.
        if let Some(point) = self.viewport.bone_joint.filter(|point| chain.is_curve() && *point < chain.spine.len()) {
            ui.separator();
            let named = format!("Point {}", point + 1);
            if place == form::Place::Bar {
                ui.label(&named);
            }
            let swung = chain.spine[point].bent_at(frame) != iskra_model::Bend::default();
            let hint = "Puts the point's handles back to those of the curve's rest on this frame, keyed or not as the Animate switch has it";
            if place
                .row(ui, named, |ui| ui.add_enabled(swung, egui::Button::new("Handles as at Rest")))
                .on_hover_text(hint)
                .on_disabled_hover_text("The point's handles are as they are at rest on this frame. Drag one to pose the curve")
                .clicked()
            {
                self.pose(json!({ "deformer": chain.id.0, "frame": frame, "knot": point, "atRest": true }));
            }
            // Smooth or a corner on this frame, whatever the point is at rest.
            let alike =
                |a: iskra_model::Bend, b: iskra_model::Bend| a.into.iter().chain(&a.out).zip(b.into.iter().chain(&b.out)).all(|(a, b)| (a - b).abs() < 1e-6);
            let (shown, smooth) = (chain.handles_at(point, frame).unwrap_or_default(), chain.smooth_handles_at(point, frame).unwrap_or_default());
            let ways = [
                (
                    "Smooth",
                    smooth,
                    "On this frame the line passes the point smoothly, in the direction from the point before to the one after, whatever its handles are at rest",
                ),
                (
                    "Corner",
                    iskra_model::Bend::default(),
                    "On this frame the line runs straight to the point and straight on from it, whatever its handles are at rest",
                ),
            ];
            place.row(ui, "", |ui| {
                for (name, way, hint) in ways {
                    let is = alike(shown, way);
                    if ui.add(egui::Button::new(name).selected(is)).on_hover_text(hint).clicked() && !is {
                        self.pose(json!({ "deformer": chain.id.0, "frame": frame, "knot": point, "into": way.into, "out": way.out }));
                    }
                }
            });
        }
    }

    /// A tooltip: what a button does, and the shortcut the keymap gives its command.
    pub(crate) fn hint(&self, title: &str, command: &str) -> String {
        match self.keys.chords(command).first() {
            Some(chord) => format!("{title} ({})", String::from(*chord)),
            None => title.to_string(),
        }
    }

    /// The tool options bar (plan §7.3): the settings of the current tool.
    pub(crate) fn tool_options(&mut self, ui: &mut egui::Ui) {
        self.tool_place = form::Place::Bar;
        ui.horizontal(|ui| self.tool_settings(ui));
    }

    /// The Tool Properties panel (plan §7.3): what the tool options bar has, laid out as the
    /// other panels of settings are: each name in a column, what it sets after it, and the
    /// groups split by rules.
    pub(crate) fn tool_properties_panel(&mut self, ui: &mut egui::Ui) {
        if !self.page.draws() {
            ui.weak("The tools are on the Storyboard and Animation pages.");
            return;
        }
        self.tool_place = form::Place::Panel;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.tool_settings(ui));
        self.tool_place = form::Place::Bar;
    }

    /// The settings of the current tool, as the bar and the Tool Properties panel show them.
    fn tool_settings(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        if self.tools.tool == Tool::Camera {
            self.camera_options(ui);
            return;
        }
        if self.tools.tool == Tool::Bones {
            self.bones_options(ui);
            return;
        }
        if self.tools.tool == Tool::Points {
            self.points_options(ui);
            return;
        }
        if self.tools.tool == Tool::Zoom {
            self.zoom_options(ui);
            return;
        }
        if self.tools.tool == Tool::Text {
            // The format is set in the Text panel, which the font's name opens.
            let format = &self.viewport.text.format;
            let name = format!("{} {} · {} pt", format.font, format.style, format.size);
            let hint = "The font of the next text made: the Text panel sets it, and the format of the text typed in";
            if place.row(ui, "Font", |ui| ui.button(name)).on_hover_text(hint).clicked() {
                self.show_text_panel();
            }
            return;
        }
        if self.tools.tool == Tool::Transform {
            // The pivot is moved by the same tool, set to it: what the peg carries stays.
            let hint = "Move the pivot: a drag moves the point the peg turns and scales about, and leaves what it carries where it is";
            if place.row(ui, "Pivot", |ui| icons::switch(ui, "pivot", self.tools.pivot, hint)).clicked() {
                self.tools.pivot = !self.tools.pivot;
            }
            // One peg's pivot put where another's is seen, what it carries staying put.
            if self.tools.pivot {
                let peg = self.free_peg();
                let hint = "Copy where this peg's pivot is seen, for Paste Pivot to put another peg's there";
                if place.row(ui, "", |ui| ui.add_enabled(peg.is_some(), egui::Button::new("Copy Pivot"))).on_hover_text(hint).clicked() {
                    self.copy_pivot();
                }
                let hint = "Put this peg's pivot where the copied one is seen, and leave what the peg carries where it is";
                let can = peg.is_some() && self.clipboard.pivot.is_some();
                if place.row(ui, "", |ui| ui.add_enabled(can, egui::Button::new("Paste Pivot"))).on_hover_text(hint).clicked() {
                    self.paste_pivot();
                }
            }
            let hint = "Peg selection: a click on a drawing selects the nearest peg above it, not its layer, so that keys go on the peg; \
                        a second click there selects the peg above that one. A click on a chain seen faint (the Bones tool's Always Visible) \
                        selects those bones, to pose them";
            if place.row(ui, "Peg Selection", |ui| icons::switch(ui, "peg", self.tools.peg_select, hint)).clicked() {
                self.tools.peg_select = !self.tools.peg_select;
            }
            let hint = "Squash and stretch: a handle on the middle of a side keeps the area, the other way shrinking as this one grows";
            if place.row(ui, "Squash & Stretch", |ui| icons::switch(ui, "squash-stretch", self.tools.squash, hint)).clicked() {
                self.tools.squash = !self.tools.squash;
            }
            // A pivot of the tool's own, to try a turn about: the peg's stays as it is.
            let hint = "Temporary pivot: drag the pivot to turn and scale about another point, as about an elbow, and leave the peg's own pivot as it is. \
                        It is kept until another layer or peg is selected, or this is off";
            if place.row(ui, "Temporary Pivot", |ui| icons::switch(ui, "pivot-temporary", self.tools.temp_pivot, hint)).clicked() {
                self.tools.temp_pivot = !self.tools.temp_pivot;
            }
            // The bones of the layer in hand, which the tool poses.
            let chain = self.layer.and_then(|id| self.shot()?.deformer(self.shot()?.layer(id)?.deformer?).cloned());
            if let Some(chain) = chain {
                ui.separator();
                self.pose_options(ui, &chain);
            }
            if self.bones_picked() {
                ui.separator();
                place.note(ui, "Bones are selected: a drag poses them, and leaves the peg. Select the layer or the peg to move that.");
            } else if self.target_peg().is_some() && self.free_peg().is_none() {
                ui.separator();
                place.note(ui, "What is selected is locked: unlock it on its row of the timeline, or the row of what carries it, to move it.");
            } else if self.target_peg().is_none() {
                ui.separator();
                place.note(ui, "Nothing selected is on a peg. Animation › Add Parent Peg puts one above the selected row.");
            }
            return;
        }
        if self.peg.is_some() {
            place.note(ui, "A peg holds no drawings. Select a layer's row to draw on it.");
            return;
        }
        if self.layer.is_none() {
            place.note(ui, "Nothing is selected. Select a layer to draw on it.");
            return;
        }
        let leant =
            self.shot().zip(self.layer).is_some_and(|(shot, layer)| shot.layer(layer).is_some_and(|layer| shot.tilted(layer.parent, self.panel_frame())));
        if leant && !self.viewport.flat {
            place.note(ui, "This layer is tilted, and seen in perspective. To draw on it, show it flat: View › Flat View.");
            return;
        }
        if self.tools.tool == Tool::Fill {
            self.fill_options(ui);
            return;
        }
        if self.tools.tool == Tool::Eyedropper {
            place.note(ui, "Click on the drawing of the layer in hand to take the swatch it is painted with there: a line's, or the fill's under no line.");
            return;
        }
        if self.tools.tool == Tool::Gradient {
            self.gradient_options(ui);
            return;
        }
        // Which art layer the pen works on: the lines, the fills under them, or the overart
        // over them. The Select tool and the Cutter take the one the viewer's Art Layers part
        // says, which also says which are shown.
        if !matches!(self.tools.tool, Tool::Select | Tool::Cutter) {
            place.row(ui, "Draw on", |ui| {
                for (art, icon, hint, id) in [
                    (ArtLayerKind::Overart, "art-over", "Over: draw on the overart, which lies over the lines", "art.overart"),
                    (ArtLayerKind::LineArt, "art-line", "Line: draw on the line art", "art.lineArt"),
                    (ArtLayerKind::ColourArt, "art-colour", "Colour: draw on the colour art, which lies under the lines", "art.colourArt"),
                ] {
                    if icons::switch(ui, icon, self.tools.art == art, &self.hint(hint, id)).clicked() {
                        self.tools.art = art;
                    }
                }
            });
            // What the Brush leaves on vector art: lines with a width, or surfaces.
            if self.tools.tool == Tool::Brush && self.vector_art() {
                place.row(ui, "Surface", |ui| {
                    let line = "Pencil: a stroke is a line, its middle line and its width, to edit as a line";
                    if icons::switch(ui, "pencil", !self.tools.surface && !self.tools.scatter, line).clicked() {
                        (self.tools.surface, self.tools.scatter) = (false, false);
                    }
                    let area = "Brush: a stroke is a surface, the area it covers with no middle line, merged with the surfaces of its swatch it \
                                overlaps, as paint is; on others of another swatch it lies on top, or under them with Draw Behind";
                    if icons::switch(ui, "brush", self.tools.surface && !self.tools.scatter, area).clicked() {
                        (self.tools.surface, self.tools.scatter) = (true, false);
                    }
                    let spray = "Scatter: copies of a shape are sprayed along the stroke, each its own size, turned and flipped by chance: \
                                 one of the presets in the swatch in hand, or the vector art last cut or copied";
                    if icons::switch(ui, "scatter", self.tools.scatter, spray).clicked() {
                        self.tools.scatter = true;
                    }
                });
                // The scatter brush's settings (Moho's Scatter Brush, the user's of 2026-11-23).
                if self.tools.scatter {
                    let with = &mut self.tools.scatter_with;
                    place.row(ui, "Sprays", |ui| {
                        egui::ComboBox::from_id_salt("scatter-preset").selected_text(with.preset.title()).show_ui(ui, |ui| {
                            for preset in iskra_drawing::ScatterPreset::ALL {
                                ui.selectable_value(&mut with.preset, preset, preset.title());
                            }
                        })
                    });
                    let least = egui::DragValue::new(&mut with.min_size).range(1.0..=2000.0).speed(0.5).prefix(place.on_bar("Min "));
                    place.row(ui, "Min Size", |ui| ui.add(least)).on_hover_text("The smallest a copy is across, in the shot's pixels");
                    let most = egui::DragValue::new(&mut with.max_size).range(1.0..=2000.0).speed(0.5).prefix(place.on_bar("Max "));
                    place.row(ui, "Max Size", |ui| ui.add(most)).on_hover_text("The largest a copy is across: each is between, by chance");
                    let spacing = egui::DragValue::new(&mut with.spacing).range(1.0..=2000.0).speed(0.5).prefix(place.on_bar("Spacing "));
                    place.row(ui, "Spacing", |ui| ui.add(spacing)).on_hover_text("How far apart the copies are along the stroke, in the shot's pixels");
                    let angle = egui::DragValue::new(&mut with.angle_jitter).range(0.0..=180.0).speed(1.0).suffix("°").prefix(place.on_bar("Angle "));
                    place.row(ui, "Angle Jitter", |ui| ui.add(angle)).on_hover_text("How far a copy may be turned either way, by chance");
                    if place.row(ui, "Flip X", |ui| icons::switch(ui, "flip-across", with.flip_x, "Half the copies flipped left to right, by chance")).clicked()
                    {
                        with.flip_x = !with.flip_x;
                    }
                    if place.row(ui, "Flip Y", |ui| icons::switch(ui, "flip-up", with.flip_y, "Half the copies flipped upside down, by chance")).clicked() {
                        with.flip_y = !with.flip_y;
                    }
                }
            }
            ui.separator();
        }
        if self.tools.tool == Tool::Brush {
            use iskra_drawing::PaintMode;
            let mut behind = self.tools.paint_mode == PaintMode::Behind;
            let hint = "Draw behind: a new stroke goes under what is already drawn on the art layer, as on a layer below, on pixels and on vector art; \
                        a vector surface still merges with those of its swatch, under the rest";
            if place.row(ui, "Draw Behind", |ui| icons::switch(ui, "draw-behind", behind, hint)).clicked() {
                behind = !behind;
                self.tools.paint_mode = if behind { PaintMode::Behind } else { PaintMode::Over };
            }
            let mut repaint = self.tools.paint_mode == PaintMode::Repaint;
            let hint = "Repaint: paint only over what is painted, never on the empty canvas. On pixels its colour changes and its shape \
                        and transparency stay, a soft edge changing it partly; vector shapes the stroke touches take the swatch";
            if place.row(ui, "Repaint", |ui| icons::switch(ui, "repaint", repaint, hint)).clicked() {
                repaint = !repaint;
                self.tools.paint_mode = if repaint { PaintMode::Repaint } else { PaintMode::Over };
            }
            // Surfaces are merged anyway, and scattered copies are not.
            if self.vector_art() && !self.tools.surface && !self.tools.scatter {
                let hint = "Auto-flatten: a stroke that overlaps others of its swatch is merged into one shape with them, their outline; \
                            shapes of other swatches stay apart";
                if place.row(ui, "Auto-Flatten", |ui| icons::switch(ui, "flatten", self.tools.auto_flatten, hint)).clicked() {
                    self.tools.auto_flatten = !self.tools.auto_flatten;
                }
            }
            ui.separator();
        }
        if self.tools.tool == Tool::Shape {
            place.row(ui, "Shape", |ui| {
                for shape in iskra_model::Shape::ALL {
                    let id = [
                        "tool.line",
                        "tool.rectangle",
                        "tool.ellipse",
                        "tool.polyline",
                        "tool.triangle",
                        "tool.star",
                        "tool.arrow",
                        "tool.spiral",
                        "tool.grid",
                    ][shape as usize];
                    let hint = match shape {
                        iskra_model::Shape::Polyline => {
                            "Click each corner. A double click ends it there, a click on its first corner closes it, Escape gives it up"
                        }
                        iskra_model::Shape::Triangle => "Drag from one corner of the box it lies in to the other, its point at the top. With Shift: even",
                        iskra_model::Shape::Star => "Drag from one corner of the box it lies in to the other, a point at the top. With Shift: even",
                        iskra_model::Shape::Arrow => "Drag from its tail to its head. With Shift: at a step of 45°",
                        iskra_model::Shape::Spiral => "Drag out from its middle: the further, the more it winds. Spacing sets how far apart its turns are",
                        iskra_model::Shape::Grid => "Drag from one corner to the other: a box cut into the rows and columns set here",
                        _ => "Drag from one end or corner to the other. With Shift: a line at a step of 45°, a square, a circle",
                    };
                    let hint = self.hint(&format!("{}: {hint}", shape.title()), id);
                    let icon = [
                        "shape-line",
                        "shape-rectangle",
                        "shape-ellipse",
                        "shape-polyline",
                        "shape-triangle",
                        "shape-star",
                        "shape-arrow",
                        "shape-spiral",
                        "shape-grid",
                    ][shape as usize];
                    if icons::switch(ui, icon, self.tools.shape == shape, &hint).clicked() {
                        self.tools.shape = shape;
                    }
                }
            });
            let form = &mut self.tools.form;
            if self.tools.shape == iskra_model::Shape::Polyline {
                if place
                    .row(ui, "Closed", |ui| {
                        icons::switch(ui, "closed", form.closed, "The polyline goes back from its last corner to its first. One that is filled does anyway")
                    })
                    .clicked()
                {
                    form.closed = !form.closed;
                }
            } else if self.tools.shape != iskra_model::Shape::Spiral
                && place
                    .row(ui, "From the Middle", |ui| {
                        icons::switch(ui, "from-middle", form.centred, "The press is the shape's middle, and it is dragged out from there to all sides")
                    })
                    .clicked()
            {
                form.centred = !form.centred;
            }
            let hint = "The inside is painted too, with the swatch in hand, on the art layer in hand";
            let shape = self.tools.shape;
            if shape.has_inside() && place.row(ui, "Filled", |ui| icons::switch(ui, "filled", form.filled, hint)).clicked() {
                form.filled = !form.filled;
            }
            // Moho's Auto-stroke off: the inside alone (the user's of 2026-11-23).
            let hint = "No line: a filled shape is its inside alone, with no line round it";
            if shape.has_inside() && form.filled && place.row(ui, "No Line", |ui| icons::switch(ui, "no-line", form.no_line, hint)).clicked() {
                form.no_line = !form.no_line;
            }
            if shape == iskra_model::Shape::Star {
                let tips = egui::DragValue::new(&mut form.tips).range(3..=64).prefix(place.on_bar("Points "));
                place.row(ui, "Points", |ui| ui.add(tips)).on_hover_text("How many points the star has");
            }
            if shape == iskra_model::Shape::Spiral {
                let spacing = egui::DragValue::new(&mut form.spacing).range(1.0..=2000.0).speed(0.5).prefix(place.on_bar("Spacing "));
                place.row(ui, "Spacing", |ui| ui.add(spacing)).on_hover_text("How far apart the spiral's turns are, in the shot's pixels");
                let hint = "Against the clock: the spiral winds the other way";
                if place.row(ui, "Counter", |ui| icons::switch(ui, "turn-left", form.counter, hint)).clicked() {
                    form.counter = !form.counter;
                }
            }
            if shape == iskra_model::Shape::Grid {
                let rows = egui::DragValue::new(&mut form.rows).range(1..=200).prefix(place.on_bar("Rows "));
                place.row(ui, "Rows", |ui| ui.add(rows)).on_hover_text("How many rows the grid is cut into");
                let columns = egui::DragValue::new(&mut form.columns).range(1..=200).prefix(place.on_bar("Columns "));
                place.row(ui, "Columns", |ui| ui.add(columns)).on_hover_text("How many columns the grid is cut into");
            }
            if self.tools.shape == iskra_model::Shape::Rectangle {
                let hint = "How far the rectangle's corners are rounded, in the shot's pixels. 0 leaves them sharp";
                let corners = egui::DragValue::new(&mut form.round).range(0.0..=2000.0).speed(0.5).prefix(place.on_bar("Corners "));
                place.row(ui, "Corners", |ui| ui.add(corners)).on_hover_text(hint);
            }
            ui.separator();
        }
        if self.tools.tool == Tool::Cutter {
            let hint = "Draw an outline across the lines to cut them along it: what is inside is selected apart, to move or delete, and with Alt taken away. \
                 On vector art, a quick flick across a line takes it off from the crossing to its end or the next crossing, or all of it if it crosses none";
            let boxed = "Drag out a box across the lines to cut them along its sides: what is inside is selected apart, and with Alt taken away";
            place.row(ui, "Cut", |ui| {
                if icons::switch(ui, "lasso", !self.tools.cut_box, hint).clicked() {
                    self.tools.cut_box = false;
                }
                if icons::switch(ui, "box", self.tools.cut_box, boxed).clicked() {
                    self.tools.cut_box = true;
                }
            });
            let ends = [
                (iskra_model::Cap::Straight, "cap-straight", "Straight: the ends of vector lines a cut makes are square across, where the cut is"),
                (iskra_model::Cap::Round, "cap-round", "Round: the ends of vector lines a cut makes are round, as the nib is"),
                (
                    iskra_model::Cap::Miter,
                    "cap-miter",
                    "Miter: the ends of vector lines a cut makes are square, reaching past the cut by half the line's width",
                ),
            ];
            place.row(ui, "Ends", |ui| {
                for (cap, icon, hint) in ends {
                    if icons::switch(ui, icon, self.tools.cut_cap == cap, hint).clicked() {
                        self.tools.cut_cap = cap;
                    }
                }
            });
            place.row(ui, "Options", |ui| Self::select_reach(&mut self.tools, ui));
            ui.separator();
        }
        if self.tools.tool == Tool::Select {
            let rectangle = self.hint("Rectangular selection: drag out a rectangle around what to select", "tool.select");
            let lasso = self.hint("Lasso selection: draw an outline around what to select; it closes from where it ends to where it began", "tool.lasso");
            place.row(ui, "Tools", |ui| {
                if icons::switch(ui, "box", !self.tools.lasso, &rectangle).clicked() {
                    self.tools.lasso = false;
                }
                if icons::switch(ui, "lasso", self.tools.lasso, &lasso).clicked() {
                    self.tools.lasso = true;
                }
            });
            place.row(ui, "Modes", |ui| {
                let hint = "Pieces: on vector art, a click on a line takes the piece of it between the lines that cross it either side, \
                            split from the rest, to move, recolour or delete. Off, a click takes the drawing under it";
                if icons::switch(ui, "pieces", self.tools.pieces, hint).clicked() {
                    (self.tools.pieces, self.tools.shapes) = (!self.tools.pieces, false);
                }
                let hint = "Shapes: on vector art, a click takes the one line, stroke or fill under it whole, whatever crosses it, \
                            to move, recolour or delete. Off, a click takes the drawing under it";
                if icons::switch(ui, "select-shapes", self.tools.shapes, hint).clicked() {
                    (self.tools.shapes, self.tools.pieces) = (!self.tools.shapes, false);
                }
            });
            place.row(ui, "Options", |ui| {
                let visible = self.tools.all_layers;
                let why = "Select All Visible Elements takes every art layer of every layer";
                let one = "Art layer only: select what is on the art layer in hand alone, the lines without their fills, or the fills without the lines. \
                           Protected swatches are left either way";
                let down = "Select all art layers: what is on the art layer in hand and on those under it, the lines with their fills; \
                            from the overart, all three";
                for (on, icon, hint) in [(true, "art-one", one), (false, "art-down", down)] {
                    let lit = self.tools.select_one == on && !visible;
                    let switch = ui.add_enabled_ui(!visible, |ui| icons::switch(ui, icon, lit, hint)).inner.on_disabled_hover_text(why);
                    if switch.clicked() {
                        self.tools.select_one = on;
                    }
                }
                Self::select_reach(&mut self.tools, ui);
            });
            let selected = self.viewport.selection.is_some();
            place.row(ui, "Operations", |ui| {
                for (turn, icon, title, hint) in Turn::ALL {
                    let button =
                        ui.add_enabled_ui(selected, |ui| icons::switch(ui, icon, false, &self.hint(&format!("{title}: {hint}"), turn.command()))).inner;
                    if button.on_disabled_hover_text("Select something first").clicked() {
                        self.turn_selection(turn);
                    }
                }
                let hint = "Merge down: the selected vector shapes of each swatch become one fill of their outline, where the topmost was; \
                            shapes of other swatches stay apart";
                let merge = ui.add_enabled_ui(self.can_merge(), |ui| icons::switch(ui, "merge-down", false, &self.hint(hint, "edit.mergeShapes"))).inner;
                if merge.on_disabled_hover_text("Select vector shapes first: pixels have no shapes to merge").clicked() {
                    self.on_selection("drawing.mergeSelection");
                }
            });
            ui.separator();
        }
        // A picture that was placed is read again from its file, and is not painted on.
        let placed = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)).filter(|layer| layer.is_picture(self.tools.art));
        let picture = placed.and_then(|layer| layer.drawing_at(self.tools.frame)).is_some();
        if picture {
            place.note(ui, "The colour art here is a picture that was brought in. Draw on the line art over it.");
            return;
        }
        if placed.is_none() {
            // Bitmap art is free colour; swatch-linked pixels from before stay as they are.
            let free = self.free_colour();
            let mut vector = self.vector_art();
            let hint = "Shapes instead of pixels: lines kept as their middle line and width, sharp at any size, \
                        and bent by deformers point by point. Each shape is one swatch of the palette";
            if place.row(ui, "", |ui| ui.checkbox(&mut vector, "Vector")).on_hover_text(self.hint(hint, "art.vector")).changed() {
                self.set_vector_art(vector);
            }
            // On free colour, any colour can be painted: the swatch's, or one picked here.
            if free {
                let styles = self.shot().map_or(Vec::new(), |shot| shot.styles.clone());
                let mut colour = self.tools.free.unwrap_or_else(|| self.session.project().palette.color_in(&styles, self.tools.swatch));
                let hint = "The colour painted on free colour: the swatch's, until another is picked here or taken from the drawing with the Eyedropper";
                place.row(ui, "Colour", |ui| {
                    if ui.color_edit_button_srgba_unmultiplied(&mut colour).on_hover_text(hint).changed() {
                        self.tools.free = Some(colour);
                    }
                    if self.tools.free.is_some() && ui.button("Swatch").on_hover_text("Paint with the colour of the swatch in hand again").clicked() {
                        self.tools.free = None;
                    }
                });
                // The colours painted lately, the last first: a click takes one again.
                #[cfg(test)]
                self.recent_chips.clear();
                let recents = self.prefs.recent_colours.clone();
                if !recents.is_empty() {
                    place.row(ui, "Lately", |ui| {
                        for recent in recents {
                            let [r, g, b, a] = recent;
                            let (square, chip) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
                            let theme = Theme::of(ui.ctx());
                            ui.painter().rect_filled(square, 2.0, egui::Color32::from_rgba_unmultiplied(r, g, b, a));
                            let edge = if Some(recent) == self.tools.free { theme.accent } else { theme.border };
                            ui.painter().rect_stroke(square, 2.0, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
                            #[cfg(test)]
                            self.recent_chips.push(square);
                            if chip.on_hover_text("A colour painted lately: click to paint with it again").clicked() {
                                self.tools.free = Some(recent);
                            }
                        }
                    });
                }
                if self.tools.tool == Tool::Brush {
                    self.mixer_options(ui);
                }
            }
            ui.separator();
        }
        // The brush in hand of the kind that draws here: raster, or vector on vector art. The
        // Select tool and the Cutter draw with none.
        if !matches!(self.tools.tool, Tool::Select | Tool::Cutter) {
            let kind = self.brush_kind();
            let name = self.brushes.in_hand.named(kind).0.to_string();
            let named = place.row(ui, "Brush", |ui| ui.button(name)).on_hover_text("The brush in hand. Click for the Brushes panel, to take another");
            let (size, smoothing) = self.brushes.in_hand.size_and_smoothing(kind);
            place.row(ui, "Size", |ui| ui.add(egui::Slider::new(size, 1.0..=5000.0).logarithmic(true).text(place.on_bar("Size"))));
            place
                .row(ui, "Smoothing", |ui| ui.add(egui::Slider::new(smoothing, 0.0..=1.0).text(place.on_bar("Smoothing"))))
                .on_hover_text("Stabiliser: the line follows the pen more slowly and evens out jitter");
            if named.clicked() {
                self.show_brushes();
            }
            ui.separator();
        }
        self.swatch_in_hand(ui);
        ui.separator();
        self.guide_options(ui);
    }

    /// The Gradient/Texture tool's part of the bar, in rows as the Select tool's: what the
    /// swatch of the areas shown paints with (a linear or radial gradient, a picture repeated,
    /// with its edges drawn out, or once), and what is done to where it lies.
    fn gradient_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let shown = self.viewport.placing.shown.clone();
        if shown.is_none() {
            place.note(ui, "Click an area painted with a gradient or a picture to see where it lies. Drag a marquee across areas of one swatch, or Shift-click them, to lay it across them all.");
        }
        // The swatch's kind, in the style the shot is shown in: changed for every area of it.
        if let Some(swatch) = shown.as_ref().map(|shown| shown.swatch) {
            let styles = self.shot().map_or(Vec::new(), |shot| shot.styles.clone());
            let own = self.session.project().palette.kind_in(&styles, swatch);
            let mut kind = own.clone();
            match &mut kind {
                iskra_model::SwatchKind::Gradient(gradient) => {
                    place.row(ui, "Gradient", |ui| {
                        let linear = "Linear: along the line from its start to its end, the same across it";
                        ui.selectable_value(&mut gradient.shape, iskra_model::GradientShape::Linear, "Linear").on_hover_text(linear);
                        let radial = "Radial: out from its middle to its ring, its colours from its focal point, the diamond";
                        ui.selectable_value(&mut gradient.shape, iskra_model::GradientShape::Radial, "Radial").on_hover_text(radial);
                    });
                }
                iskra_model::SwatchKind::Texture(texture) => {
                    place.row(ui, "Picture", |ui| palette::wrap_part(ui, texture));
                }
                iskra_model::SwatchKind::Solid => {}
            }
            if kind != own {
                let style = self.swatch_style(swatch);
                self.run("palette.set", json!({ "swatch": swatch.0, "kind": kind, "style": style }));
            }
        }
        let some = shown.is_some();
        place.row(ui, "Operations", |ui| {
            for (turn, icon, title, hint) in Turn::ALL {
                let hint = format!("{title}: {}", hint.replace("the selection", "the gradient or picture"));
                let button = ui.add_enabled_ui(some, |ui| icons::switch(ui, icon, false, &hint)).inner;
                if button.on_disabled_hover_text("Click an area painted with a gradient or a picture first").clicked()
                    && let Some((id, params)) = self.viewport.placing.turned(turn.linear())
                {
                    self.run(id, params);
                }
            }
            let reset = self.viewport.placing.reset();
            let hint = "Reset: fit the gradient or the picture to each area shown again, as it lies on an area of its own";
            if ui.add_enabled(reset.is_some(), egui::Button::new("Reset")).on_hover_text(hint).clicked()
                && let Some((id, params)) = reset
            {
                self.run(id, params);
            }
            let hint = "Copy to all drawings: give the layer's other drawings this drawing's placements of gradients and pictures, \
                        for a fill that is to stay put while they change";
            if let Some(layer) = self.layer
                && ui.button("Copy to All Drawings").on_hover_text(hint).clicked()
            {
                self.run("drawing.copyPlacements", json!({ "layer": layer.0, "frame": self.tools.frame }));
            }
        });
    }

    /// The Select tool's and the Cutter's reach, each on or off: every drawing of the layer, and
    /// what is under the box or outline on every layer seen.
    fn select_reach(tools: &mut Tools, ui: &mut egui::Ui) {
        let drawings = "Select all drawings: every drawing the layer shows on its timeline; what is done to the selection, or the cut, \
                        is done the same to each, as when a whole walk cycle is shifted. One step";
        if icons::switch(ui, "all-drawings", tools.all_drawings, drawings).clicked() {
            tools.all_drawings = !tools.all_drawings;
        }
        let visible = "Select all visible elements: every layer that is seen and not locked; the rectangle or outline takes what is \
                       under it on each, on every art layer, each part in its own drawing, all in one step";
        if icons::switch(ui, "all-layers", tools.all_layers, visible).clicked() {
            tools.all_layers = !tools.all_layers;
        }
    }

    /// The point editor's part of the tool's bar (plan §4.16): the picked points made smooth or
    /// corners, and a stroke's width at them.
    /// The Zoom tool's buttons: a step in or out, 100%, and the frame fitted in the view.
    fn zoom_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let percent = self.viewport.view.zoom * 100.0;
        place.row(ui, "Zoom", |ui| ui.label(format!("{percent:.0}%")));
        place.row(ui, "Step", |ui| {
            for (icon, hint, id) in [
                ("zoom", "Zoom in a step, about the middle of the view", "view.zoomIn"),
                ("zoom-out", "Zoom out a step, about the middle of the view", "view.zoomOut"),
            ] {
                if icons::switch(ui, icon, false, &self.hint(hint, id)).clicked()
                    && let Some(command) = commands::command(id)
                {
                    (command.run)(self, ui.ctx());
                }
            }
        });
        let buttons =
            [("100%", "Zoom to 100%: a point of the screen to a pixel of the shot", "view.resetZoom"), ("Fit", "Fit the shot's frame in the view", "view.fit")];
        for (title, hint, id) in buttons {
            let hint = self.hint(hint, id);
            if place.row(ui, "", |ui| ui.button(title)).on_hover_text(hint).clicked()
                && let Some(command) = commands::command(id)
            {
                (command.run)(self, ui.ctx());
            }
        }
    }

    fn points_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer).cloned());
        let Some(layer) = layer.filter(|layer| crate::points::art_of(layer, self.tools.frame, self.tools.art).is_some()) else {
            place.note(ui, "The point editor works on vector art: make the art layer in hand vector, and draw on it.");
            return;
        };
        let (frame, art) = (self.tools.frame, self.tools.art);
        let points = &mut self.viewport.points;
        place.row(ui, "Pick", |ui| {
            let hint = "A box or a lasso picks the strokes it touches, and shows their points";
            if icons::switch(ui, "strokes", points.picks_strokes, hint).clicked() {
                points.picks_strokes = true;
            }
            let hint = "A box or a lasso picks the points inside it: of the shapes shown, or with none of them there, of any";
            if icons::switch(ui, "spline-pointer", !points.picks_strokes, hint).clicked() {
                points.picks_strokes = false;
            }
        });
        place.row(ui, "With", |ui| {
            if icons::switch(ui, "box", !points.lasso, "Box: drag out a box round what to pick").clicked() {
                points.lasso = false;
            }
            if icons::switch(ui, "lasso", points.lasso, "Lasso: draw round what to pick").clicked() {
                points.lasso = true;
            }
        });
        let mut all = !points.picked_handles_only;
        let hint = "The handles of every point, those not picked fainter; off, only the picked points' handles";
        if place.row(ui, "All Handles", |ui| icons::switch(ui, "handles", all, hint)).clicked() {
            all = !all;
            points.picked_handles_only = !all;
        }
        if points.shown.is_none() {
            place.note(ui, "Click a line or a fill to see its points, Shift-click for more, or drag a box or a lasso round some.");
            return;
        }
        let picked = points.picked.len();
        place.note(
            ui,
            match picked {
                0 => "Click a point to pick it, Shift-click for more, or drag round some; click a line to add a point, Alt-click a point to take it out"
                    .to_string(),
                1 => "1 point picked: drag it or its handles (Alt: a handle alone), or its diamond for the width; Delete or Alt-click takes it out".to_string(),
                n => format!("{n} points picked: drag them together, Delete takes them out"),
            },
        );
        if picked == 0 {
            self.brushes_to_lay(ui, &layer);
            return;
        }
        let (mut add, mut remove) = (false, false);
        place.row(ui, "", |ui| {
            let hint = "Put a point halfway along the line after each picked point, or before it at a line's end";
            add = ui.button("Add Point").on_hover_text(hint).clicked();
            remove = ui.button("Remove Points").on_hover_text("Take the picked points out of their lines, as Delete does").clicked();
        });
        let asked = if add {
            self.viewport.points.add_points(&layer, frame, art)
        } else if remove {
            let asked = self.viewport.points.delete(&layer, frame, art);
            if asked.is_none() {
                self.error = Some("A line keeps two points at least: delete the shape with the Select tool".to_string());
            }
            asked
        } else {
            None
        };
        if let Some((command, params)) = asked {
            self.run(command, params);
            return;
        }
        ui.separator();
        let points = &self.viewport.points;
        let smooth = points.all_smooth(&layer, frame, art);
        let mut asked = None;
        place.row(ui, "Points", |ui| {
            if ui
                .selectable_label(smooth, "Smooth")
                .on_hover_text("The picked points' handles on one line through them: the line goes round smoothly")
                .clicked()
            {
                asked = points.smooth(&layer, frame, art, true);
            }
            if ui.selectable_label(!smooth, "Corner").on_hover_text("The picked points' handles drawn in: the line turns sharply there").clicked() {
                asked = points.smooth(&layer, frame, art, false);
            }
        });
        let points = &self.viewport.points;
        if let Some(width) = points.width(&layer, frame, art) {
            ui.separator();
            // The value being dragged is kept until it is let go, and given then, as one step.
            let mut set = points.width_edit.unwrap_or(width as f32);
            let field = place
                .row(ui, "Width", |ui| ui.add(egui::DragValue::new(&mut set).range(0.0..=1000.0).speed(0.2).suffix(" px")))
                .on_hover_text("The stroke's width at the picked points");
            if place == form::Place::Bar {
                ui.label("Width");
            }
            if field.dragged() {
                self.viewport.points.width_edit = Some(set);
            } else if field.changed() || field.drag_stopped() {
                self.viewport.points.width_edit = None;
                asked = self.viewport.points.set_width(&layer, frame, art, f64::from(set));
            }
            // Its opacity and drift there, as parts of a hundred (the user's of 2026-11-04).
            let tones = [
                ("Opacity", "How opaque the stroke is at the picked points. Shift-drag a width diamond to change it on the line"),
                (
                    "Drift",
                    "How far the stroke's colour drifts at the picked points, towards its swatch's drift. Alt-Shift-drag a width diamond to change it on the line",
                ),
            ];
            for (at, (name, hint)) in tones.into_iter().enumerate() {
                let points = &self.viewport.points;
                let Some(value) = points.value(&layer, frame, art, at + 1) else { continue };
                let mut set = points.tone_edit[at].unwrap_or(value as f32 * 100.0);
                let field = place.row(ui, name, |ui| ui.add(egui::DragValue::new(&mut set).range(0.0..=100.0).speed(0.5).suffix("%"))).on_hover_text(hint);
                if place == form::Place::Bar {
                    ui.label(name);
                }
                if field.dragged() {
                    self.viewport.points.tone_edit[at] = Some(set);
                } else if field.changed() || field.drag_stopped() {
                    self.viewport.points.tone_edit[at] = None;
                    asked = self.viewport.points.set_value(&layer, frame, art, at + 1, f64::from(set) / 100.0);
                }
            }
        }
        if let Some((command, params)) = asked {
            self.run(command, params);
        }
        self.brushes_to_lay(ui, &layer);
    }

    /// The point editor's list of vector brushes, at the foot of its properties: a click lays the
    /// brush on the strokes shown, each keeping its line and its thick and thin.
    fn brushes_to_lay(&mut self, ui: &mut egui::Ui, layer: &iskra_model::Layer) {
        let (frame, art) = (self.tools.frame, self.tools.art);
        let Some(vector) = crate::points::art_of(layer, frame, art) else { return };
        let shown = self.viewport.points.shown.as_ref().map_or(Vec::new(), |shown| shown.shapes.clone());
        let strokes: Vec<u32> = vector
            .shapes()
            .iter()
            .filter(|shape| shown.contains(&shape.id) && matches!(shape.kind, iskra_model::ShapeKind::Stroke(_)))
            .map(|shape| shape.id.0)
            .collect();
        if strokes.is_empty() {
            return;
        }
        ui.separator();
        let place = self.tool_place;
        let said = if strokes.len() == 1 { "Lay a brush on the line shown:".to_string() } else { format!("Lay a brush on the {} lines shown:", strokes.len()) };
        place.note(ui, said.as_str());
        let presets: Vec<(String, iskra_drawing::VectorBrush)> = self
            .brushes
            .listed_of(iskra_drawing::BrushKind::Vector)
            .filter_map(|preset| match &preset.brush {
                iskra_drawing::Brush::Vector(brush) => Some((preset.name.clone(), brush.clone())),
                iskra_drawing::Brush::Raster(_) => None,
            })
            .collect();
        #[cfg(test)]
        self.lay_buttons.clear();
        let mut laid = None;
        let hint = "Lay this brush on the lines shown: each keeps its line, and takes the brush's width, tapers, nib and grain";
        let list = |ui: &mut egui::Ui| {
            for (name, brush) in &presets {
                let button = ui.button(name).on_hover_text(hint);
                #[cfg(test)]
                self.lay_buttons.push((name.clone(), button.rect));
                if button.clicked() {
                    laid = Some(brush.clone());
                    ui.close();
                }
            }
        };
        // In the bar, a menu, as it has no room for the list.
        if place == form::Place::Bar {
            let menu = ui.menu_button("Lay Brush", list);
            #[cfg(test)]
            {
                self.lay_menu = Some(menu.response.rect);
            }
            #[cfg(not(test))]
            let _ = menu;
        } else {
            ui.horizontal_wrapped(list);
        }
        if let Some(brush) = laid {
            let brush = serde_json::to_value(brush).unwrap_or_default();
            self.run("drawing.layBrush", json!({ "layer": layer.id.0, "frame": frame, "artLayer": art, "shapes": strokes, "brush": brush }));
        }
    }

    /// The mixer brush's part of the brush's bar, on free colour (plan §4.8).
    fn mixer_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let hint = "The mixer brush: it lays down the colour it is loaded with, picks up what is painted under it, and mixes the two as it goes";
        let hint = self.hint(hint, "art.mixer");
        place.row(ui, "", |ui| ui.checkbox(&mut self.tools.mixing.on, "Mixer")).on_hover_text(hint);
        if !self.tools.mixing.on {
            return;
        }
        let mixing = &mut self.tools.mixing;
        for (value, title, hint) in [
            (
                &mut mixing.wet,
                "Wet",
                "How much of what is painted under the brush it picks up. At 0 it only lays its own colour; high, it smears what is there",
            ),
            (
                &mut mixing.load,
                "Load",
                "How long the colour the brush is loaded with lasts. At 100 it never runs dry; low, a stroke fades into what it picks up",
            ),
            (&mut mixing.mix, "Mix", "Of what the brush lays, how much is what it picked up and not what it was loaded with"),
            (&mut mixing.flow, "Flow", "How strongly the brush lays its paint"),
        ] {
            let mut percent = *value * 100.0;
            let field = egui::DragValue::new(&mut percent).range(0.0..=100.0).speed(1.0).prefix(place.on_bar(&format!("{title} "))).suffix("%");
            if place.row(ui, title, |ui| ui.add(field)).on_hover_text(hint).changed() {
                *value = percent / 100.0;
            }
        }
        place
            .row(ui, "", |ui| ui.checkbox(&mut mixing.reload, "Load Each Stroke"))
            .on_hover_text("Each stroke begins with the brush loaded anew with the colour in hand. Off, it goes on with what it has left");
        place
            .row(ui, "", |ui| ui.checkbox(&mut mixing.clean, "Clean Each Stroke"))
            .on_hover_text("Each stroke begins with the brush emptied: nothing picked up, and no colour unless it is loaded anew. Off, the brush carries what it has into the next stroke");
        if mixing.reload && mixing.clean {
            return;
        }
        // What the brush has on it, when that goes from stroke to stroke.
        let carries = self.viewport.carries.clone();
        place.row(ui, "On the brush", |ui| {
            for (colour, said) in [(carries.reservoir, "The colour the brush is loaded with"), (carries.pickup, "What the brush has picked up")] {
                let Some([r, g, b, a]) = colour.map(|colour| colour.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)) else { continue };
                let (chip, sensed) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(chip, 2.0, Color32::from_rgba_unmultiplied(r, g, b, a));
                sensed.on_hover_text(said);
            }
            if ui.button("Clean").on_hover_text("Take everything off the brush: what it is loaded with, and what it picked up").clicked() {
                self.viewport.carries = Default::default();
            }
        });
    }

    /// Whether the art layer in hand is free colour on the layer that is drawn on.
    pub(crate) fn free_colour(&self) -> bool {
        self.is_free(self.tools.art)
    }

    /// Whether the art layer `art` is free colour on the layer that is drawn on.
    fn is_free(&self, art: ArtLayerKind) -> bool {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer));
        layer.is_some_and(|layer| layer.free_colour.contains(&art))
    }

    /// Why what works on swatches alone does nothing on the art layer in hand, where it is
    /// plain colour; `None` where it is vector art.
    pub(crate) fn swatch_only(&self) -> Option<&'static str> {
        self.free_colour().then_some(PLAIN_COLOUR)
    }

    /// Whether anything of the shot follows the palette, as vector art does.
    /// Plain colour keeps the colours it was painted in.
    pub(crate) fn follows_palette(&self) -> bool {
        self.shot().is_some_and(|shot| {
            shot.layers.iter().any(|layer| layer.media.is_none() && (!layer.vector.is_empty() || layer.free_colour.len() < ArtLayerKind::ALL.len()))
        })
    }

    /// Which kind of brush draws on the art layer in hand: a vector one on vector art.
    pub(crate) fn brush_kind(&self) -> iskra_drawing::BrushKind {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer));
        match layer.is_some_and(|layer| viewport::draws_vector(layer, &self.tools)) {
            true => iskra_drawing::BrushKind::Vector,
            false => iskra_drawing::BrushKind::Raster,
        }
    }

    /// Whether the art layer `art` is vector art on the layer that is drawn on: its drawing on the
    /// frame has it so, or with no drawing there the layer makes it so.
    pub(crate) fn art_is_vector(&self, art: ArtLayerKind) -> bool {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer));
        layer.is_some_and(|layer| viewport::draws_vector(layer, &viewport::Tools { art, ..self.tools }))
    }

    /// Whether the layer that is drawn on is a vector layer (plan §4.16).
    pub(crate) fn vector_art(&self) -> bool {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer));
        layer.is_some_and(|layer| layer.is_vector())
    }

    /// Whether the layer that is drawn on has any vector art: a vector layer, or a mixed one
    /// from before a layer held one kind.
    pub(crate) fn has_vector_art(&self) -> bool {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer));
        layer.is_some_and(|layer| !layer.vector.is_empty())
    }

    /// Make the layer that is drawn on a vector layer, or a bitmap layer, whole: a layer holds
    /// one kind of art. Where its drawings have pixels, they are traced as the Make Vector
    /// Layer window says, which is opened for it; vector art made pixels is what it is drawn as.
    pub(crate) fn set_vector_art(&mut self, vector: bool) {
        let Some(layer) = self.layer else { return };
        let painted = self.shot().and_then(|shot| shot.layer(layer)).is_some_and(|layer| {
            let pixels = |art: &iskra_drawing::ArtLayer| !art.content.is_vector() && !art.content.is_empty();
            layer.drawings.iter().any(|entry| ArtLayerKind::ALL.iter().any(|kind| entry.drawing.layer(*kind).is_some_and(pixels)))
        });
        if vector && painted {
            self.tracing = Some(iskra_drawing::Trace::default());
            return;
        }
        // Made pixels, the layer is free colour, as bitmap art is.
        let mode = if vector { "vector" } else { "rgba" };
        self.run("layer.setArtMode", json!({ "layer": layer.0, "mode": mode }));
    }

    /// The drawing guide in hand, if the shot still has it.
    pub(crate) fn guide_in_hand(&self) -> Option<&iskra_model::DrawGuide> {
        let id = self.viewport.guide?;
        self.shot()?.guides.iter().find(|guide| guide.id == id)
    }

    /// Add a drawing guide to the shot and take it in hand, with a tool that draws by it.
    pub(crate) fn add_guide(&mut self, mut params: Value) {
        let Some(shot) = self.shot().map(|shot| shot.id) else { return };
        params["shot"] = json!(shot.0);
        if let Some(added) = self.run_for("guide.add", params) {
            self.take_guide(added["guide"].as_u64().map(iskra_model::GuideId));
            if !matches!(self.tools.tool, Tool::Brush | Tool::Eraser | Tool::Shape) {
                self.tools.tool = Tool::Brush;
            }
        }
    }

    /// Take a drawing guide in hand, or none. One that is newly taken is on.
    fn take_guide(&mut self, guide: Option<iskra_model::GuideId>) {
        if guide != self.viewport.guide {
            (self.viewport.guide, self.viewport.guide_off) = (guide, false);
        }
    }

    /// The drawing guides in the viewer's Guides menu, whichever tool is in hand: the switch that
    /// turns the one in hand on and off, which one that is, a new one, and it removed.
    pub(crate) fn guide_menu(&mut self, ui: &mut egui::Ui) {
        let guides: Vec<(iskra_model::GuideId, String)> =
            self.shot().map_or(Vec::new(), |shot| shot.guides.iter().map(|guide| (guide.id, guide.name.clone())).collect());
        let in_hand = self.guide_in_hand().map(|guide| guide.id);
        ui.weak("Drawing Guide");
        let mut on = in_hand.is_some() && !self.viewport.guide_off;
        let hint = self.hint("Off, the guide is neither shown nor are strokes held to it. It stays chosen, and where it is", "guide.toggle");
        if ui.add_enabled(in_hand.is_some(), egui::Checkbox::new(&mut on, "On")).on_hover_text(hint).changed() {
            self.viewport.guide_off = !on;
        }
        for (id, name) in &guides {
            if ui.radio(in_hand == Some(*id), name).clicked() {
                self.take_guide(Some(*id));
            }
        }
        self.new_guide_menu(ui);
        if let Some(guide) = in_hand
            && ui.button("Remove the Guide").on_hover_text("Remove the guide in hand from the shot").clicked()
        {
            self.run("guide.remove", json!({ "guide": guide.0 }));
        }
    }

    /// The menu of the drawing guides that can be made.
    fn new_guide_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("New Guide", |ui| {
            for id in ["guide.addRuler", "guide.addPerspective1", "guide.addPerspective2", "guide.addPerspective3"] {
                if let Some(command) = commands::command(id).filter(|command| ui.button(command.title()).clicked()) {
                    (command.run)(self, ui.ctx());
                }
            }
        });
    }

    /// The drawing guides of the shot (plan §5, M7), in the brush's bar: which one strokes are
    /// held to, a new one, and the one in hand removed.
    fn guide_options(&mut self, ui: &mut egui::Ui) {
        let guides: Vec<(iskra_model::GuideId, String)> =
            self.shot().map_or(Vec::new(), |shot| shot.guides.iter().map(|guide| (guide.id, guide.name.clone())).collect());
        let in_hand = self.guide_in_hand().map(|guide| guide.id);
        let shown = guides.iter().find(|(id, _)| Some(*id) == in_hand).map_or("No guide", |(_, name)| name.as_str());
        let hint = "A ruler or perspective that strokes are held to: a stroke goes along one of its lines from where it begins. Drag its handles to place it";
        let mut chosen = in_hand;
        let place = self.tool_place;
        let switch = self.hint("Guide On: show the guide and hold strokes to it. Off, it stays chosen, and where it is", "guide.toggle");
        place.row(ui, "Guide", |ui| {
            let mut list = egui::ComboBox::from_id_salt("drawing guide").selected_text(shown);
            if place == form::Place::Panel {
                list = list.width(form::FIELD_WIDTH);
            }
            list.show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, "No guide");
                for (id, name) in &guides {
                    ui.selectable_value(&mut chosen, Some(*id), name);
                }
            })
            .response
            .on_hover_text(hint);
            if in_hand.is_some() {
                let icon = if self.viewport.guide_off { "eye-off" } else { "eye" };
                if icons::switch(ui, icon, !self.viewport.guide_off, &switch).clicked() {
                    self.viewport.guide_off = !self.viewport.guide_off;
                }
            }
        });
        self.take_guide(chosen);
        place.row(ui, "", |ui| {
            self.new_guide_menu(ui);
            if let Some(guide) = in_hand
                && ui.button("Remove").on_hover_text("Remove the guide in hand from the shot").clicked()
            {
                self.run("guide.remove", json!({ "guide": guide.0 }));
            }
        });
        // The name of the guide in hand, to type over.
        let Some((guide, named)) = guides.into_iter().find(|(id, _)| Some(*id) == in_hand) else { return };
        let mut name = self.guide_name.clone().filter(|(id, _)| *id == guide).map_or(named.clone(), |(_, name)| name);
        let width = if place == form::Place::Panel { form::FIELD_WIDTH } else { 90.0 };
        let field =
            place.row(ui, "Name", |ui| ui.add(egui::TextEdit::singleline(&mut name).desired_width(width))).on_hover_text("The name of the guide in hand");
        if field.changed() {
            self.guide_name = Some((guide, name));
        }
        if field.lost_focus()
            && let Some((id, name)) = self.guide_name.take()
            && name.trim() != named
            && !name.trim().is_empty()
        {
            self.run("guide.set", json!({ "guide": id.0, "name": name }));
        }
    }

    /// The swatch in hand, as a chip of its colour and its name.
    fn swatch_in_hand(&self, ui: &mut egui::Ui) {
        let palette = &self.session.project().palette;
        let [r, g, b, a] = palette.color_in(self.shot().map_or(&[], |shot| &shot.styles), self.tools.swatch);
        self.tool_place.row(ui, "Swatch", |ui| {
            let (chip, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            ui.painter().rect(chip, 3.0, Color32::from_rgba_unmultiplied(r, g, b, a), ui.visuals().widgets.noninteractive.bg_stroke, egui::StrokeKind::Inside);
            ui.label(palette.swatch(self.tools.swatch).map_or("no swatch", |s| s.name.as_str()));
        });
    }

    /// The paint bucket's bar (plan §4.8): what it fills with, and how wide a gap it closes.
    fn fill_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let exposed = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)?.drawing_at(self.tools.frame));
        let Some(exposed) = exposed else {
            place.note(ui, "There is no drawing here to fill. Draw the lines first.");
            return;
        };
        // A picture that was brought in is its file's; colour art that is free colour is filled.
        let placed = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)).is_some_and(|layer| layer.media.is_some());
        let picture = placed && matches!(exposed.drawing.layer(ArtLayerKind::ColourArt).map(|art| &art.content), Some(ArtContent::Rgba(_)));
        // Fills whose lines no longer close round them stay as they were, and are said so.
        let open = match exposed.drawing.layer(ArtLayerKind::ColourArt).map(|art| &art.content) {
            Some(ArtContent::Vector(colour)) => {
                colour.shapes().iter().filter(|shape| matches!(&shape.kind, iskra_model::ShapeKind::Fill(fill) if fill.open)).count()
            }
            _ => 0,
        };
        // The overart has no areas: its marks are recoloured, as lines are.
        if self.tools.art == ArtLayerKind::Overart && self.is_free(ArtLayerKind::Overart) {
            place.note(ui, "The overart here is plain colour: its marks have no swatch to give another, and it has no areas to fill.");
            return;
        }
        if self.tools.art == ArtLayerKind::Overart {
            place.note(ui, "On the overart, a click gives the mark under it the swatch in hand.");
            ui.separator();
            return self.swatch_in_hand(ui);
        }
        let hint = "Give the line under the click the swatch in hand, on the line art: all of it that touches and is of one swatch. No area is filled";
        // Plain-colour lines have no swatch to give another; the bucket fills between them.
        let free_lines = self.is_free(ArtLayerKind::LineArt);
        let mut lines = self.tools.fill_lines && !free_lines;
        let why = "The line art here is plain colour: its lines have no swatch to give another. The bucket fills between them";
        if place
            .row(ui, "", |ui| ui.add_enabled(!free_lines, egui::Checkbox::new(&mut lines, "Lines")))
            .on_hover_text(hint)
            .on_disabled_hover_text(why)
            .changed()
        {
            self.tools.fill_lines = lines;
        }
        if picture && !lines {
            place.note(ui, "The colour art here is a picture that was brought in, and can't be filled.");
            return;
        }
        if !lines {
            // The fills are of the layer's kind: shapes that follow their lines on a vector
            // layer, paint on a bitmap one. A mixed layer from before is said to be.
            let (lines_vector, fills_vector) = (self.art_is_vector(ArtLayerKind::LineArt), self.art_is_vector(ArtLayerKind::ColourArt));
            if lines_vector && !fills_vector {
                place.note(ui, "The lines are vector art, the fills pixels: these fills won't follow the lines. Make it a vector layer for fills that do.");
            }
            if open > 0 {
                let what = if open == 1 { "1 fill here has".to_string() } else { format!("{open} fills here have") };
                place.note(ui, format!("{what} lines that no longer close round it, and stays as it was: close them, or fill it again"))
                    .on_hover_text("A fill follows its lines while they close round it. Where an end was moved clear, or a line erased, it keeps its outline until its lines close again");
            }
            place
                .row(ui, "Close gaps", |ui| ui.add(egui::Slider::new(&mut self.tools.gap, 0.0..=40.0).text(place.on_bar("Close gaps"))))
                .on_hover_text("Gaps in the lines up to this wide are closed, so the fill doesn't run out through them");
        }
        place
            .row(ui, "", |ui| ui.checkbox(&mut self.tools.unpaint, "Unpaint"))
            .on_hover_text("Take the paint of an area away, or with Lines a line. The eraser end of the pen does it too");
        let hint = "Fill the same place on the drawing shown, on the drawings of the frames picked on the layer's timeline row, or on every drawing of the layer, in one step. The drawings where it can't be filled there are left";
        place.row(ui, "Fill on", |ui| {
            let mut list = egui::ComboBox::from_id_salt("fill on").selected_text(self.tools.fill_on.name());
            if place == form::Place::Panel {
                list = list.width(form::FIELD_WIDTH);
            }
            list.show_ui(ui, |ui| {
                for on in viewport::FillOn::ALL {
                    ui.selectable_value(&mut self.tools.fill_on, on, on.name());
                }
            })
            .response
            .on_hover_text(hint);
        });
        if self.tools.fill_on == viewport::FillOn::Picked && self.tools.picked_frames.is_none() {
            place.note(ui, "Pick frames on the layer's row of the timeline; until then the drawing shown is filled.");
        }
        ui.separator();
        match (self.tools.unpaint, lines) {
            (true, false) => _ = place.note(ui, "Click inside lines to take the paint there away, or drag over several areas."),
            (true, true) => _ = place.note(ui, "Click on a line to take it away."),
            (false, _) => self.swatch_in_hand(ui),
        }
    }

    /// The Camera tool's bar (plan §7.2b): framing a shot and keying simple camera moves, on
    /// the Storyboard page as on the Animation page, without the timeline or Properties.
    fn camera_options(&mut self, ui: &mut egui::Ui) {
        let place = self.tool_place;
        let Some(shot) = self.shot().filter(|_| !self.in_gap) else {
            place.note(ui, "The playhead is on no shot.");
            return;
        };
        // The frame the bars show: while it plays or the playhead is dragged, the one from before.
        let (shot_id, frame, camera) = (shot.id, self.panel_frame(), shot.camera.clone());
        let keyed = camera.parent.and_then(|id| shot.peg(id)).map(|_| shot.camera_keys().contains(&frame));
        match keyed {
            None => {
                place.note(ui, "The camera is at home.");
                if place.row(ui, "", |ui| ui.button("Add Camera Peg")).on_hover_text("A peg above the camera, to pan and roll it by dragging here").clicked() {
                    self.add_camera_peg();
                    self.tools.tool = Tool::Camera;
                }
            }
            Some(keyed) => {
                let hint = "Key where the camera is on this frame, and its zoom. Once keyed, moving it on another frame keys it there: a camera move";
                let key = |ui: &mut egui::Ui| ui.selectable_label(keyed, if keyed { "Remove Keyframe" } else { "Add Keyframe" });
                if place.row(ui, "", key).on_hover_text(hint).clicked() {
                    self.run("camera.setKey", json!({ "shot": shot_id.0, "frame": frame, "withPeg": true, "remove": keyed }));
                }
            }
        }
        ui.separator();
        // The zoom follows the drag in the bar, and goes to the project when it is let go.
        let now = camera.zoom_at(frame);
        let mut zoom = self.zoom_edit.unwrap_or(now);
        let field = egui::DragValue::new(&mut zoom).speed(0.01).range(0.01..=100.0).max_decimals(2).prefix(place.on_bar("Zoom ")).suffix("×");
        let field = place.row(ui, "Zoom", |ui| ui.add(field));
        if zoom != now {
            self.zoom_edit = Some(zoom);
        }
        if !(field.dragged() || field.has_focus())
            && let Some(to) = self.zoom_edit.take().filter(|to| *to != now)
        {
            self.run("camera.setLens", self.animated("camera.setLens", json!({ "shot": shot_id.0, "frame": frame, "zoom": to })));
        }
        let keyed = camera.animation.frames().contains(&frame);
        let hint = "Key the zoom on this frame. With Animate on, changing it on another frame keys it there: a zoom in or out";
        let key = |ui: &mut egui::Ui| ui.selectable_label(keyed, if keyed { "Remove Zoom Keyframe" } else { "Add Zoom Keyframe" });
        if place.row(ui, "", key).on_hover_text(hint).clicked() {
            self.run("camera.setKey", json!({ "shot": shot_id.0, "frame": frame, "remove": keyed }));
        }
    }

    /// Take a tool in hand. The Eyedropper remembers the one it takes the place of.
    pub(crate) fn take_tool(&mut self, tool: Tool) {
        if tool == Tool::Eyedropper && self.tools.tool != Tool::Eyedropper {
            self.picking_from = Some(self.tools.tool);
        }
        if tool == Tool::Camera && self.tools.tool != Tool::Camera {
            self.before_camera = Some(self.tools.tool);
        }
        // The Text tool comes with its panel.
        if tool == Tool::Text && self.tools.tool != Tool::Text {
            self.show_text_panel();
        }
        self.tools.tool = tool;
    }
}
