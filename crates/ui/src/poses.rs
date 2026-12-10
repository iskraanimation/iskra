//! The Poses panel (POSES.md §4.23.8 step 2, §4.23.11 step 4): the shot's Pose Controls in
//! the order that settles the values two hold, each shown or not; buttons that make one of
//! what is picked; and the selected control's shape, values, places and poses, which are
//! edited by posing the rig and storing what it shows at a place.

use egui::{Color32, RichText};
use iskra_model::{ControlShape, Corner, PegId, PoseControl, PoseControlId, Shot};
use serde_json::{Value, json};

/// What was done in the panel, for the app to do.
pub enum Action {
    Run(&'static str, Value),
}

#[derive(Default)]
pub struct PosesPanel {
    /// The control whose details are shown.
    pub selected: Option<PoseControlId>,
    /// The place picked on it, where a pose is stored, recalled or cleared.
    pub place: [f64; 2],
    /// The first frame poses are taken from or laid out on.
    pub from_frame: u32,
    /// What is being typed into a name field, and whose it is: the control's, or a pose's at
    /// its place. Kept between frames until the field is let go.
    typing: Option<(PoseControlId, Option<[f64; 2]>, String)>,
    /// Where each control's row and the place buttons were last drawn.
    #[cfg(test)]
    pub rows: Vec<(PoseControlId, egui::Rect)>,
    #[cfg(test)]
    pub buttons: Vec<(String, egui::Rect)>,
}

/// What the panel is given of the window: the frame shown, the nodes in hand and the peg in
/// hand.
pub struct InHand {
    pub frame: u32,
    pub nodes: Vec<u64>,
    pub peg: Option<PegId>,
    /// The layer in hand and the group of its drawings the Drawing Substitution panel shows.
    pub group: Option<(iskra_model::LayerId, String)>,
}

/// What a new control of `nodes` would hold, in a line: the nodes by name, a few of them.
fn holds_of(shot: &Shot, nodes: &[u64]) -> String {
    let values: usize = nodes.iter().map(|node| shot.targets_of(*node).len()).sum();
    let names: Vec<&str> = nodes.iter().filter_map(|node| name_of(shot, *node)).collect();
    match names.len() {
        0 => "A new control holds nothing: each Store takes in what was changed".to_string(),
        1 => format!("A new control holds {} ({values} values); each Store takes in what else was changed", names[0]),
        count => {
            let shown = names.iter().take(4).copied().collect::<Vec<_>>().join(", ");
            let more = if count > 4 { format!(" and {} more", count - 4) } else { String::new() };
            format!("A new control holds {count} nodes picked: {shown}{more} ({values} values)")
        }
    }
}

/// The name of the peg, layer, deformer, effect or composite `node`.
fn name_of(shot: &Shot, node: u64) -> Option<&str> {
    use iskra_model::{CompositeId, DeformerId, EffectId, LayerId};
    shot.peg(PegId(node))
        .map(|peg| peg.name.as_str())
        .or_else(|| shot.layer(LayerId(node)).map(|layer| layer.name.as_str()))
        .or_else(|| shot.deformer(DeformerId(node)).map(|deformer| deformer.name.as_str()))
        .or_else(|| shot.effect(EffectId(node)).map(|effect| effect.name.as_str()))
        .or_else(|| shot.composite(CompositeId(node)).map(|composite| composite.name.as_str()))
}

/// A control's shape in a few words.
fn shape_of(shape: &ControlShape) -> String {
    match shape {
        ControlShape::Slider { stops, .. } => format!("Slider of {stops}"),
        ControlShape::Grid { columns, rows, .. } => format!("Grid {columns} × {rows}"),
        ControlShape::Pad => "Pad".to_string(),
        ControlShape::Switch => "Switch".to_string(),
    }
}

/// The later control of `shot` that wins over `control` on values both hold, with how many,
/// and the earlier it wins over.
fn overlaps(shot: &Shot, control: &PoseControl) -> (Vec<(String, usize)>, Vec<(String, usize)>) {
    let at = shot.controls.iter().position(|other| other.id == control.id).unwrap_or(0);
    let shared = |other: &PoseControl| control.held.iter().filter(|held| other.held_index(held.target).is_some()).count();
    let side = |others: &[std::sync::Arc<PoseControl>]| -> Vec<(String, usize)> {
        others.iter().filter(|other| !other.off).map(|other| (other.name.clone(), shared(other))).filter(|(_, count)| *count > 0).collect()
    };
    (side(&shot.controls[at + 1..]), side(&shot.controls[..at]))
}

impl PosesPanel {
    fn button(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, hint: &str) -> bool {
        let response = ui.add_enabled(enabled, egui::Button::new(label)).on_hover_text(hint);
        #[cfg(test)]
        self.buttons.push((label.to_string(), response.rect));
        response.clicked()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, shot: Option<&Shot>, hand: &InHand) -> Vec<Action> {
        let mut actions = Vec::new();
        #[cfg(test)]
        {
            self.rows.clear();
            self.buttons.clear();
        }
        let Some(shot) = shot else {
            ui.weak("The playhead is on no shot.");
            return actions;
        };
        if self.selected.is_some_and(|id| shot.control(id).is_none()) {
            self.selected = None;
        }
        let mut run = |id: &'static str, params: Value| actions.push(Action::Run(id, params));
        // A control whose poses are being edited has its places and Store at the top.
        if let Some(edited) = shot.controls.iter().find(|control| control.editing.is_some()) {
            if self.selected != Some(edited.id) {
                self.selected = Some(edited.id);
            }
            ui.strong(format!("Editing the poses of {}", edited.name));
            self.editing_block(ui, edited, &mut run);
            ui.separator();
        }
        // New controls, of what is in hand.
        ui.horizontal_wrapped(|ui| {
            ui.label("New:");
            let of = if hand.nodes.is_empty() { "holding nothing yet: each Store takes in what was changed" } else { "holding every value of what is picked" };
            let shapes = [
                ("Slider", json!({ "slider": { "stops": 3, "across": true } })),
                ("Grid", json!({ "grid": { "columns": 3, "rows": 3 } })),
                ("Pad", json!("pad")),
            ];
            for (label, shape) in shapes {
                if self.button(ui, true, label, &format!("A new {} control, {of}", label.to_lowercase())) {
                    run("control.new", json!({ "shot": shot.id.0, "shape": shape, "nodes": hand.nodes, "frame": hand.frame }));
                }
            }
            // A keyed checkbox that switches the picked layers and effects on and off.
            let switches: Vec<Value> = hand.nodes.iter().filter(|node| shot.node_on(**node).is_some()).map(|node| json!({ "switch": node })).collect();
            let hint = "A keyed checkbox that switches the layers, effects and composites picked on and off: a shadow, a highlight, a slow effect";
            if self.button(ui, !switches.is_empty(), "Switch", hint) {
                run("control.new", json!({ "shot": shot.id.0, "shape": "switch", "values": switches, "frame": hand.frame, "blend": false }));
            }
            // A slider over the group of drawings the Drawing Substitution panel shows.
            let hint = match &hand.group {
                Some((_, group)) => format!(
                    "A slider over the drawings of the group `{group}`: each stop shows one, and moving it narrows the Drawing Substitution panel to them"
                ),
                None => "A slider over a group of a layer's drawings: show the group in the Drawing Substitution panel first".to_string(),
            };
            if self.button(ui, hand.group.is_some(), "Drawings", &hint)
                && let Some((layer, group)) = &hand.group
            {
                run("control.new", json!({ "shape": "pad", "drawings": { "layer": layer.0, "group": group }, "frame": hand.frame }));
            }
            ui.separator();
            let any_hidden = shot.controls.iter().any(|control| control.hidden);
            let label = if any_hidden { "Show All" } else { "Hide All" };
            if self.button(ui, !shot.controls.is_empty(), label, "Show or put away every control of the shot in the viewport") {
                run("control.setShown", json!({ "shot": shot.id.0, "shown": any_hidden }));
            }
        });
        // What a new control would hold: the user's, 2026-12-09, picking being shown nowhere else.
        ui.weak(holds_of(shot, &hand.nodes));
        ui.separator();
        if shot.controls.is_empty() {
            ui.weak("No pose controls. Pick the pegs, deformers or layers a control is to move, then make one above.");
            return actions;
        }
        // The controls, in their order: a later one wins over an earlier one.
        let count = shot.controls.len();
        for (index, control) in shot.controls.iter().enumerate() {
            let row = ui.horizontal_wrapped(|ui| {
                let mut shown = !control.hidden;
                if ui.checkbox(&mut shown, "").on_hover_text("Shown in the viewport").changed() {
                    run("control.setShown", json!({ "controls": [control.id.0], "shown": shown }));
                }
                let mut on = !control.off;
                if ui.checkbox(&mut on, "").on_hover_text("On: it poses the rig").changed() {
                    run("control.setEnabled", json!({ "control": control.id.0, "enabled": on }));
                }
                let mut name = RichText::new(&control.name);
                if control.editing.is_some() {
                    name = name.color(Color32::from_rgb(240, 80, 80));
                }
                if ui.selectable_label(self.selected == Some(control.id), name).clicked() {
                    self.selected = Some(control.id);
                }
                ui.weak(format!("{}, {} poses, {} values", shape_of(&control.shape), control.poses.len(), control.held.len()));
                if ui.add_enabled(index > 0, egui::Button::new("▲").small()).on_hover_text("Earlier: what a later control holds too wins over it").clicked() {
                    run("control.setOrder", json!({ "control": control.id.0, "index": index - 1 }));
                }
                if ui
                    .add_enabled(index + 1 < count, egui::Button::new("▼").small())
                    .on_hover_text("Later: it wins over the earlier on what both hold")
                    .clicked()
                {
                    run("control.setOrder", json!({ "control": control.id.0, "index": index + 1 }));
                }
            });
            #[cfg(test)]
            self.rows.push((control.id, row.response.rect));
            let _ = row;
            // Where it shares values with another: which wins.
            let (over_it, under_it) = overlaps(shot, control);
            for (name, shared) in over_it {
                ui.label(RichText::new(format!("    {shared} of its values: {name} wins, being later")).small().color(Color32::from_rgb(240, 150, 60)));
            }
            for (name, shared) in under_it {
                ui.label(RichText::new(format!("    {shared} of its values: wins over {name}")).small().weak());
            }
        }
        let Some(control) = self.selected.and_then(|id| shot.control(id)) else {
            ui.separator();
            ui.weak("Click a control's name to set it up and store its poses.");
            return actions;
        };
        ui.separator();
        self.details(ui, shot, control, hand, &mut run);
        actions
    }

    fn details(&mut self, ui: &mut egui::Ui, shot: &Shot, control: &PoseControl, hand: &InHand, run: &mut impl FnMut(&'static str, Value)) {
        let id = control.id.0;
        let editing = control.editing.is_some();
        // The name, the shape and how it blends.
        ui.horizontal(|ui| {
            if let Some(name) = self.name_field(ui, control.id, None, &control.name, "", 140.0)
                && !name.trim().is_empty()
                && name.trim() != control.name
            {
                run("control.rename", json!({ "control": id, "name": name.trim() }));
            }
            let mut blend = control.blend;
            if ui.checkbox(&mut blend, "Blend").on_hover_text("Off, it stops at each pose and shows the nearest whole: a picker of poses").changed() {
                run("control.setBlend", json!({ "control": id, "blend": blend }));
            }
        });
        // A drawings control has no poses: its stops are its group's drawings.
        if let Some(of) = &control.drawings {
            let layer = shot.layer(of.layer).map_or("?", |layer| layer.name.as_str());
            let count = shot.layer(of.layer).and_then(|layer| layer.group(&of.group)).map_or(0, |group| group.drawings.len());
            ui.label(format!("Steps through the {count} drawings of the group `{}` of {layer}", of.group));
        } else if !editing {
            ui.horizontal_wrapped(|ui| {
                if self.button(
                    ui,
                    true,
                    "Edit Poses",
                    "Pose the rig and store what it shows at the control's places. Nothing is keyed meanwhile; Done puts the rig back",
                ) {
                    run("control.editPoses", json!({ "control": id, "frame": hand.frame }));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::DragValue::new(&mut self.from_frame)
                        .range(0..=999_999)
                        .custom_formatter(|n, _| format!("{}", n as u64 + 1))
                        .custom_parser(|s| s.parse::<f64>().ok().map(|n| n - 1.0))
                        .prefix("From frame "),
                );
                let hint =
                    "The rig's poses on a run of frames from this one, one a place: along each row, the top first; values that change among them are taken in";
                if self.button(ui, true, "Store from Frames", hint) {
                    run("control.storeFromFrames", json!({ "control": id, "from": self.from_frame, "holdChanged": true }));
                }
                if self.button(
                    ui,
                    !control.poses.is_empty(),
                    "Lay Out on Frames",
                    "Its poses as keys on frames from this one, in the same order, to change and store again",
                ) {
                    run("control.layOutOnFrames", json!({ "control": id, "from": self.from_frame }));
                }
            });
        }
        // How it is set up, folded away: its shape, what it follows, what it holds, where it is.
        let header = egui::CollapsingHeader::new("Setup").id_salt(("setup", id)).show(ui, |ui| {
            ui.horizontal(|ui| match &control.shape {
                ControlShape::Slider { stops, across } => {
                    let (mut stops, mut across) = (*stops, *across);
                    let changed =
                        ui.add(egui::DragValue::new(&mut stops).range(1..=64).prefix("Stops ")).changed() | ui.checkbox(&mut across, "Across").changed();
                    if changed {
                        run("control.setShape", json!({ "control": id, "shape": { "slider": { "stops": stops, "across": across } } }));
                    }
                }
                ControlShape::Grid { columns, rows, seams } => {
                    let (mut columns, mut rows) = (*columns, *rows);
                    let changed = ui.add(egui::DragValue::new(&mut columns).range(1..=64).prefix("Columns ")).changed()
                        | ui.add(egui::DragValue::new(&mut rows).range(1..=64).prefix("Rows ")).changed();
                    if changed {
                        let seams: Vec<u32> = seams.iter().copied().filter(|seam| seam + 1 < columns).collect();
                        run("control.setShape", json!({ "control": id, "shape": { "grid": { "columns": columns, "rows": rows, "seams": seams } } }));
                    }
                }
                ControlShape::Pad => {
                    ui.weak("Pad: poses anywhere on it, the point blending the nearest");
                }
                ControlShape::Switch => {
                    ui.weak("Switch: what it holds is off at its left, on at its right; its keys step");
                }
            });
            if let ControlShape::Grid { columns, seams, .. } = &control.shape {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Seams after column:").on_hover_text("Between it and the next the poses change at once, half way: for a head's turn round");
                    for column in 0..columns.saturating_sub(1) {
                        let mut on = seams.contains(&column);
                        if ui.checkbox(&mut on, format!("{}", column + 1)).changed() {
                            let mut seams: Vec<u32> = seams.iter().copied().filter(|seam| *seam != column).collect();
                            if on {
                                seams.push(column);
                            }
                            run("control.setSeams", json!({ "control": id, "seams": seams }));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Follows");
                let others: Vec<&PoseControl> =
                    shot.controls.iter().map(|other| &**other).filter(|other| other.id != control.id && other.shape.same_places(&control.shape)).collect();
                let shown = control.follows.and_then(|id| shot.control(id)).map_or("nothing".to_string(), |other| other.name.clone());
                egui::ComboBox::from_id_salt(("follows", id))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(control.follows.is_none(), "nothing").clicked() {
                            run("control.follow", json!({ "control": id }));
                        }
                        for other in others {
                            if ui.selectable_label(control.follows == Some(other.id), &other.name).clicked() {
                                run("control.follow", json!({ "control": id, "follows": other.id.0 }));
                            }
                        }
                    })
                    .response
                    .on_hover_text("Takes the point of another control of its shape, keeping its own poses: a shirt following the head");
            });
            // What it holds.
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Holds {} values", control.held.len()));
                if self.button(ui, !hand.nodes.is_empty(), "Hold Picked", "Every value of the pegs, deformers and layers picked") {
                    run("control.hold", json!({ "control": id, "nodes": hand.nodes, "frame": hand.frame }));
                }
                let rig = hand.peg.filter(|peg| shot.peg(*peg).is_some());
                let hint = match rig.and_then(|peg| shot.peg(peg)) {
                    Some(peg) => format!(
                        "Every value of the rig under {}: its pegs, the layers they carry and their deformers; Trim lets go of what no pose changes",
                        peg.name
                    ),
                    None => "Every value of the rig under the peg in hand: pick a peg first".to_string(),
                };
                if self.button(ui, rig.is_some(), "Hold Rig", &hint)
                    && let Some(peg) = rig
                {
                    run("control.hold", json!({ "control": id, "nodes": shot.rig_under(peg), "frame": hand.frame }));
                }
                if self.button(ui, !hand.nodes.is_empty(), "Let Go of Picked", "Its values of what is picked") {
                    run("control.letGo", json!({ "control": id, "nodes": hand.nodes }));
                }
                if self.button(ui, !control.poses.is_empty(), "Trim", "Let go of what no pose changes") {
                    run("control.trim", json!({ "control": id }));
                }
            });
            // Where it is drawn: its first place.
            let place = control.places.first().copied().unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                let on = place.peg.and_then(|peg| shot.peg(peg)).map(|peg| format!("on {}", peg.name));
                let at = match place.corner {
                    Some(_) => "fixed to the viewport".to_string(),
                    None => on.unwrap_or_else(|| "in the scene".to_string()),
                };
                ui.label(format!("Drawn {at}"));
                if self.button(ui, hand.peg.is_some(), "On Peg", "Carried by the peg in hand, beside what it moves") {
                    run("control.place", json!({ "control": id, "peg": hand.peg.map(|peg| peg.0), "corner": null, "at": [0.0, 0.0] }));
                }
                if self.button(ui, true, "In Scene", "On a board in the scene, zooming and panning with it") {
                    run("control.place", json!({ "control": id, "peg": null, "corner": null }));
                }
                if self.button(ui, true, "Fixed", "Fixed to the viewport's top left corner, whatever the zoom") {
                    run("control.place", json!({ "control": id, "corner": Corner::TopLeft, "at": [place.size / 2.0 + 20.0, 40.0] }));
                }
                let mut size = place.size;
                if ui.add(egui::DragValue::new(&mut size).range(20.0..=4000.0).prefix("Size ")).changed() {
                    run("control.place", json!({ "control": id, "size": size }));
                }
            });
        });
        #[cfg(test)]
        self.buttons.push(("Setup".to_string(), header.header_response.rect));
        let _ = header;
    }

    /// While `control`'s poses are edited: its places to pick, and Store, Recall, Clear and
    /// Done, at the top of the panel.
    fn editing_block(&mut self, ui: &mut egui::Ui, control: &PoseControl, run: &mut impl FnMut(&'static str, Value)) {
        let id = control.id.0;
        ui.label(RichText::new("Editing poses: pose the rig, pick a place, Store.").color(Color32::from_rgb(240, 80, 80)));
        self.place_picker(ui, control);
        let stored = control.pose_at(self.place).is_some();
        ui.horizontal_wrapped(|ui| {
            let hint = "What the rig shows as the pose at the place picked, taking in every value changed since the editing began";
            if self.button(ui, control.shape.is_place(self.place), "Store", hint) {
                run("control.store", json!({ "control": id, "at": self.place, "holdChanged": true }));
            }
            if self.button(ui, stored, "Recall", "Put the rig in the pose at the place picked, to change and store again") {
                run("control.recall", json!({ "control": id, "at": self.place }));
            }
            if self.button(ui, stored, "Clear", "Take the pose at the place picked away") {
                run("control.clear", json!({ "control": id, "at": self.place }));
            }
            if self.button(ui, true, "Done", "Put the rig back as it was, keys and all") {
                run("control.done", json!({ "control": id }));
            }
        });
        if let ControlShape::Pad = control.shape
            && let Some(pose) = control.pose_at(self.place).map(|index| &control.poses[index])
        {
            ui.horizontal(|ui| {
                let place = Some(self.place);
                if let Some(name) = self.name_field(ui, control.id, place, &pose.name, "Its name: angry, sad", 140.0)
                    && name != pose.name
                {
                    run("control.namePose", json!({ "control": id, "at": self.place, "name": name }));
                }
            });
        }
    }

    /// A field to type a name in, `now` until it is typed in: what was typed, once the field
    /// is let go with Enter or a click elsewhere.
    fn name_field(&mut self, ui: &mut egui::Ui, control: PoseControlId, place: Option<[f64; 2]>, now: &str, hint: &str, width: f32) -> Option<String> {
        let ours = |typing: &(PoseControlId, Option<[f64; 2]>, String)| typing.0 == control && typing.1 == place;
        let mut text = self.typing.as_ref().filter(|typing| ours(typing)).map_or_else(|| now.to_string(), |typing| typing.2.clone());
        let field = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(width));
        #[cfg(test)]
        self.buttons.push((format!("name:{}", now), field.rect));
        if field.lost_focus() {
            self.typing = None;
            return Some(text);
        }
        if field.has_focus() {
            self.typing = Some((control, place, text));
        }
        None
    }

    /// The control's places as buttons, the one picked lit, a stored one marked: a slider's
    /// stops in a row, a grid's points in its rows, a pad's poses and the point.
    fn place_picker(&mut self, ui: &mut egui::Ui, control: &PoseControl) {
        let label = |control: &PoseControl, at: [f64; 2]| {
            let mark = if control.pose_at(at).is_some() { "●" } else { "○" };
            match control.shape {
                ControlShape::Slider { .. } => format!("{mark} {}", at[0] as u32 + 1),
                ControlShape::Grid { .. } => format!("{mark} {},{}", at[0] as u32 + 1, at[1] as u32 + 1),
                ControlShape::Switch => format!("{mark} {}", if at[0] > 0.5 { "On" } else { "Off" }),
                ControlShape::Pad => {
                    let name = control.pose_at(at).map(|index| control.poses[index].name.clone()).filter(|name| !name.is_empty());
                    format!("{mark} {}", name.unwrap_or_else(|| format!("{:.2}, {:.2}", at[0], at[1])))
                }
            }
        };
        match &control.shape {
            ControlShape::Switch => {
                ui.horizontal(|ui| {
                    for (at, text) in [([0.0, 0.0], "Off"), ([1.0, 0.0], "On")] {
                        if ui.selectable_label(self.place == at, text).clicked() {
                            self.place = at;
                        }
                    }
                });
            }
            ControlShape::Pad => {
                ui.horizontal_wrapped(|ui| {
                    for pose in &control.poses {
                        if ui.selectable_label(self.place == pose.at, label(control, pose.at)).clicked() {
                            self.place = pose.at;
                        }
                    }
                    let point = control.point;
                    if self.button(ui, true, "At the Point", "The place the control's point is at: drag it in the viewport, then store") {
                        self.place = point;
                    }
                });
            }
            _ => {
                let [_, high] = control.shape.bounds();
                for row in 0..=high[1] as u32 {
                    ui.horizontal(|ui| {
                        for column in 0..=high[0] as u32 {
                            let at = [f64::from(column), f64::from(row)];
                            let text = label(control, at);
                            let response = ui.selectable_label(self.place == at, text.clone());
                            #[cfg(test)]
                            self.buttons.push((text, response.rect));
                            if response.clicked() {
                                self.place = at;
                            }
                        }
                    });
                }
            }
        }
    }
}
