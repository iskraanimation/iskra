//! What is selected, and the Edit menu's work on it: copy, paste, duplicate, delete, of paint,
//! frames, keyframes and nodes. How a selection is dragged is in `select.rs`.

use iskra_model::{LayerId, Part, PegId, ShotId};
use serde_json::{Value, json};

use crate::dock::Page;
use crate::viewport::Tool;
use crate::{IskraApp, Turn, items, nodes, timeline, viewport};

/// What a copy takes of frames and keyframes picked together on the timeline.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Copying {
    All,
    Frames,
    Keyframes,
}

/// What was copied last, but for paint, which the session keeps. Frames, nodes and keyframes take
/// the place of one another; the pivot is of *Copy Pivot* and *Paste Pivot* alone.
#[derive(Default)]
pub(crate) struct Clipboard {
    /// Where the pivot that *Copy Pivot* took is in the scene, for *Paste Pivot* to put
    /// another peg's pivot there.
    pub(crate) pivot: Option<[f64; 2]>,
    /// The frames that were copied on the timeline last, if they and not paint are what a
    /// paste lays: their layer, and what they showed, as `exposure.copy` gave it.
    pub(crate) frames: Option<Vec<(LayerId, Value)>>,
    /// What was copied last is nodes, which the session keeps: they are what a paste puts
    /// into the shot, and not paint or frames.
    pub(crate) nodes: bool,
    /// Keyframes copied last (`keys.copy`'s clip): what a paste puts on the playhead.
    pub(crate) keys: Option<Value>,
    /// Copied with frames, how many frames after the first of them the first keyframe was.
    keys_after: u32,
    /// The shot the frames or the keyframes were copied in: pasted in another, they go onto
    /// its layers and nodes of the same names (`shot.pasteFrom`).
    from: Option<ShotId>,
}

impl IskraApp {
    /// Select the layer or peg of the shot in hand that is not as it was in `before`, the shot
    /// as it was: what an undo or a redo changed. The one in hand stays if it is among them;
    /// bones changed select the layer they bend.
    pub(crate) fn select_changed(&mut self, before: &iskra_model::Shot) {
        let Some(now) = self.session.project().shots.iter().find(|shot| shot.id == before.id).cloned() else { return };
        let changed_layers: Vec<LayerId> = now
            .layers
            .iter()
            .filter(|layer| before.layers.iter().find(|was| was.id == layer.id).is_none_or(|was| !std::sync::Arc::ptr_eq(was, layer)))
            .map(|layer| layer.id)
            .collect();
        let bent: Vec<LayerId> = now
            .deformers
            .iter()
            .filter(|chain| before.deformers.iter().find(|was| was.id == chain.id).is_none_or(|was| !std::sync::Arc::ptr_eq(was, chain)))
            .filter_map(|chain| now.home_layer(chain.id).map(|layer| layer.id))
            .collect();
        let changed_pegs: Vec<PegId> = now
            .pegs
            .iter()
            .filter(|peg| before.pegs.iter().find(|was| was.id == peg.id).is_none_or(|was| !std::sync::Arc::ptr_eq(was, peg)))
            .map(|peg| peg.id)
            .collect();
        let layers: Vec<LayerId> = changed_layers.into_iter().chain(bent).collect();
        let in_hand = self.peg.map_or_else(|| self.layer.is_some_and(|layer| layers.contains(&layer)), |peg| changed_pegs.contains(&peg));
        if in_hand {
            return;
        }
        if let Some(layer) = layers.first() {
            (self.layer, self.peg, self.picked) = (Some(*layer), None, [layer.0].into());
        } else if let Some(peg) = changed_pegs.first() {
            (self.layer, self.peg, self.picked) = (None, Some(*peg), [peg.0].into());
        }
    }

    /// The Select tool's selection as the parameters its commands take.
    pub(crate) fn selection(&self) -> Option<Value> {
        let mut selection = self.viewport.selection.as_ref()?.params();
        // Of the art layer in hand alone, if the tool is set so; and never of protected paint.
        (selection["artLayer"], selection["protect"]) = (json!(self.tools.selected_art()), json!(self.viewport.protect));
        Some(selection)
    }

    /// Flip or turn the selection a quarter round, about its middle: done by the viewport as
    /// a drag of it is, with the other drawings and layers the options take.
    pub(crate) fn turn_selection(&mut self, turn: Turn) {
        let Some(rect) = self.viewport.selection.as_ref().map(|selection| selection.rect) else { return };
        // About the middle, put on a pixel's corner or middle so that pixels land on pixels.
        let (x, y) = (f64::from(rect.x0 + rect.x1), f64::from(rect.y0 + rect.y1));
        let (e, f) = match turn {
            Turn::Across => (x, 0.0),
            Turn::Up => (0.0, y),
            Turn::Left => (((x - y) / 2.0).round(), ((x + y) / 2.0).round()),
            Turn::Right => (((x + y) / 2.0).round(), ((y - x) / 2.0).round()),
        };
        let [a, b, c, d] = turn.linear();
        self.tools.tool = Tool::Select;
        self.viewport.operation = Some(iskra_drawing::Affine { m: [a, b, c, d, e, f] });
    }

    /// Whether the selection can be merged: it is of vector art.
    pub(crate) fn can_merge(&self) -> bool {
        let layer = self.shot().zip(self.viewport.selection.as_ref()).and_then(|(shot, selection)| shot.layer(selection.layer));
        layer.is_some_and(|layer| viewport::draws_vector(layer, &self.tools))
    }

    /// The piece of a line split off for the selection, mended where it was let go, or with
    /// `now`, with nothing done to it since: the split is taken back, and the line is whole as
    /// it was. Once something is done to it, it stays a piece of its own.
    pub(crate) fn mend_piece(&mut self, now: bool) {
        let Some((cut, piece)) = &self.piece_cut else { return };
        let untouched = self.session.history().current() == *cut;
        if untouched && !now && self.viewport.selection.as_ref() == Some(piece) {
            return;
        }
        if untouched {
            self.session.undo();
            if self.viewport.selection.as_ref() == Some(piece) {
                self.viewport.selection = None;
            }
        }
        self.piece_cut = None;
    }

    /// Run a command on the selection, if there is one.
    pub(crate) fn on_selection(&mut self, id: &str) {
        if let Some(selection) = self.selection() {
            self.run(id, selection);
        }
    }

    /// The frames that are picked on the timeline of the page that is shown.
    pub(crate) fn frames_on_page(&self) -> Option<timeline::Frames> {
        match self.page {
            Page::Animation => self.timeline.frames,
            Page::Storyboard => self.storyboard_view.picked_frames,
            _ => None,
        }
    }

    /// The frames that are picked on the timeline, if they are what the Edit menu works on:
    /// frames of a layer of the shot that is open, on the page where they are seen, with nothing
    /// selected in the viewport.
    pub(crate) fn picked_frames(&self) -> Option<timeline::Frames> {
        let picked = self.frames_on_page().filter(|_| self.viewport.selection.is_none())?;
        self.shot()?.layer(picked.layer).map(|_| picked)
    }

    /// What Copy takes of `picked` on each of the layers whose frames are picked, first and
    /// last: the frames picked grown to the whole holds of the drawings at their two ends, on
    /// that layer alone, so that a drawing is taken with all its exposure.
    fn frame_spans(&self, picked: timeline::Frames) -> Vec<(LayerId, u32, u32)> {
        let Some(shot) = self.shot() else { return Vec::new() };
        let layers = self.picked_frame_layers().into_iter().filter_map(|layer| shot.layer(layer));
        layers
            .map(|layer| {
                let first = layer.exposure.run_at(picked.first).map_or(picked.first, |run| run.start);
                let last = layer.exposure.run_at(picked.last).map_or(picked.last, |run| run.end() - 1);
                (layer.id, first, last)
            })
            .collect()
    }

    /// The layers whose frames are picked, as `picked_frames` has them: the same frames on
    /// each, its own layer first, those of the shot alone.
    fn picked_frame_layers(&self) -> Vec<LayerId> {
        let (Some(_), Some(shot)) = (self.picked_frames(), self.shot()) else { return Vec::new() };
        let layers = if self.page == Page::Storyboard { self.storyboard_view.picked_boards.clone() } else { self.timeline.picked_layers() };
        layers.into_iter().filter(|layer| shot.layer(*layer).is_some()).collect()
    }

    /// Whether there is something for the Edit menu to cut, copy or delete: a selection in the
    /// viewport, or frames picked on the timeline.
    fn has_selection(&self) -> bool {
        self.viewport.selection.is_some() || self.picked_frames().is_some()
    }

    /// There is something for Delete to take: what is selected, or the keyframes, shots or
    /// sound clips that are picked on the timeline of the page that is shown.
    pub(crate) fn can_delete(&self) -> bool {
        self.has_selection() || !self.picked_removals().is_empty() || self.joint_removal().is_some() || self.points_picked()
    }

    /// Whether the point editor is in hand with points picked, which Delete takes away.
    fn points_picked(&self) -> bool {
        self.tools.tool == Tool::Points && !self.viewport.points.picked.is_empty()
    }

    /// With the Bones tool in hand, the command that takes the selected joint of the chain of
    /// the layer drawn on out of it, or the selected point of a curve or an envelope: as the
    /// tool's bar does. `None` where none is selected, or none can go: the chain's first and
    /// last joints, and a line's points where it has as few as it can have.
    fn joint_removal(&self) -> Option<(&'static str, Value)> {
        let joint = self.viewport.bone_joint.filter(|_| self.tools.tool == Tool::Bones)?;
        let shot = self.shot()?;
        let chain = shot.deformer(shot.layer(self.layer?)?.deformer?)?;
        if !chain.is_curve() {
            let inside = (1..chain.bones.len()).contains(&joint);
            return inside.then(|| ("deformer.removeBone", json!({ "deformer": chain.id.0, "joint": joint })));
        }
        let least = if chain.is_envelope() { 3 } else { 2 };
        (joint < chain.spine.len() && chain.spine.len() > least).then(|| ("deformer.removeKnot", json!({ "deformer": chain.id.0, "knot": joint })))
    }

    /// Delete what is selected: the paint in the viewport's selection, or the picked frames,
    /// which are left as empty cells. With neither, all the keyframes that are picked on the
    /// timeline, and on the Storyboard page the shots and sound clips that are, as one step.
    pub(crate) fn delete_selection(&mut self) {
        // With the point editor in hand, its picked points.
        if self.points_picked() {
            let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer).cloned());
            let (frame, art) = (self.tools.frame, self.tools.art);
            match layer.and_then(|layer| self.viewport.points.delete(&layer, frame, art)) {
                Some((command, params)) => self.run(command, params),
                None => self.error = Some("A line keeps two points at least: delete the shape with the Select tool".to_string()),
            }
            return;
        }
        // With the Bones tool in hand, its selected joint, or a curve's point.
        if self.viewport.selection.is_none()
            && let Some((command, params)) = self.joint_removal()
        {
            self.run(command, params);
            self.viewport.bone_joint = None;
            return;
        }
        match self.picked_frames() {
            Some(_) => self.clear_frames(false),
            None if self.viewport.selection.is_some() => self.on_selection("drawing.clear"),
            None => self.run_several(self.picked_removals()),
        }
    }

    /// Empty the frames picked on each of their layers, or with `whole` the whole holds of
    /// their drawings, as Copy takes them ([`Self::frame_spans`]); the keyframes picked with
    /// them go too, in the same step.
    fn clear_frames(&mut self, whole: bool) {
        let Some(picked) = self.picked_frames() else { return };
        let spans = match whole {
            true => self.frame_spans(picked),
            false => self.picked_frame_layers().into_iter().map(|layer| (layer, picked.first, picked.last)).collect(),
        };
        let cleared = |(layer, first, last): (LayerId, u32, u32)| json!({ "layer": layer.0, "frame": first, "length": last - first + 1, "drawing": null });
        let keys = self.picked_removals();
        match (&spans[..], keys.is_empty()) {
            ([one], true) => self.run("exposure.set", cleared(*one)),
            (spans, _) => {
                let mut commands: Vec<Value> = spans.iter().map(|span| json!({ "id": "exposure.set", "params": cleared(*span) })).collect();
                commands.extend(keys);
                self.run_several(commands);
            }
        }
    }

    /// The commands that take away what is picked on the timeline of the page that is shown:
    /// on the Storyboard page the keyframes of the camera and the boards' pegs, the sound clips
    /// and the shots, elsewhere
    /// the keyframes of the Animation timeline.
    fn picked_removals(&self) -> Vec<Value> {
        let one = |id: &str, params: Value| json!({ "id": id, "params": params });
        if self.page != Page::Storyboard {
            // Of all a node's values on the frame, or of the one whose row the key is on.
            let key = |(of, frame): &(timeline::Keyed, u32)| one(&format!("{}.removeKey", of.kind()), of.params(json!({ "frame": frame })));
            return timeline::distinct_keys(&self.timeline.picked_keys).iter().map(key).collect();
        }
        let view = &self.storyboard_view;
        let keys = self.shot.into_iter().flat_map(|shot| {
            items::distinct_keys(&view.picked_keys).into_iter().map(move |(of, frame)| {
                let (id, params) = of.removal(shot, frame);
                one(id, params)
            })
        });
        let sounds = view.picked_sounds.iter().map(|clip| one("sound.delete", json!({ "clip": clip.0 })));
        // Shots are taken off the storyboard, not out of the project: the Media page deletes them.
        let shots = view.picked_shots.iter().map(|shot| one("storyboard.remove", json!({ "shot": shot.0 })));
        keys.chain(sounds).chain(shots).collect()
    }

    /// The commands that delete the nodes that are picked together, on the timeline's rows or
    /// in the node view.
    pub(crate) fn picked_deletes(&self) -> Vec<Value> {
        self.deletes_of(self.picked.clone())
    }

    /// *Animation ▸ Delete Picked Nodes*: the picked nodes deleted, but a group ungrouped, what
    /// was in it kept, as the node view's *Ungroup*. *Delete Picked Nodes with All in Them*
    /// takes a group's contents too (`picked_deletes`).
    pub(crate) fn picked_deletes_ungrouping(&self) -> Vec<Value> {
        let Some(shot) = self.shot() else { return Vec::new() };
        let (groups, rest): (std::collections::BTreeSet<u64>, _) = self.picked.iter().partition(|id| shot.group(iskra_model::GroupId(**id)).is_some());
        // A group's ports go with it; what else is picked inside it is deleted on its own.
        let rest = rest.into_iter().filter(|id| !(shot.is_port(*id) && shot.group_of(*id).is_some_and(|group| groups.contains(&group.id.0)))).collect();
        let ungroup = groups.iter().map(|group| json!({ "id": "group.delete", "params": { "group": group } }));
        ungroup.chain(self.deletes_of(rest)).collect()
    }

    /// The commands that delete `nodes` of the shot that is open: a group among them with all
    /// that is in it, however deep. The groups are taken away first, then what hangs on
    /// others, the bones and the effects, then the layers, the pegs and the composites. A
    /// group's ports go with the group, and are not asked for again.
    pub(crate) fn deletes_of(&self, mut nodes: std::collections::BTreeSet<u64>) -> Vec<Value> {
        let Some(shot) = self.shot() else { return Vec::new() };
        for group in nodes.clone() {
            nodes.extend(shot.group_nodes(iskra_model::GroupId(group)));
        }
        let gone_with = |node: &u64| shot.is_port(*node) && shot.group_of(*node).is_some_and(|group| nodes.contains(&group.id.0));
        let ports: Vec<u64> = nodes.iter().copied().filter(gone_with).collect();
        nodes.retain(|node| !ports.contains(node));
        let of = |id: &'static str, key: &'static str, has: &dyn Fn(u64) -> bool| -> Vec<Value> {
            nodes.iter().filter(|node| has(**node)).map(|node| json!({ "id": id, "params": { key: node } })).collect()
        };
        [
            of("group.delete", "group", &|id| shot.group(iskra_model::GroupId(id)).is_some()),
            // Before the pegs, which would hand them to their parents.
            of("event.delete", "event", &|id| shot.event(iskra_model::EventId(id)).is_some()),
            of("deformer.delete", "deformer", &|id| shot.deformer(iskra_model::DeformerId(id)).is_some()),
            of("effect.delete", "effect", &|id| shot.effect(iskra_model::EffectId(id)).is_some()),
            of("layer.delete", "layer", &|id| shot.layer(LayerId(id)).is_some()),
            of("peg.delete", "peg", &|id| shot.peg(PegId(id)).is_some()),
            of("composite.delete", "composite", &|id| shot.composite(iskra_model::CompositeId(id)).is_some()),
            // Last, so that one whose peg goes too is not deleted twice: it went with the peg.
            of("driver.delete", "driver", &|id| {
                shot.driver(iskra_model::DriverId(id)).is_some() && !nodes.contains(&shot.driver(iskra_model::DriverId(id)).map_or(0, |driver| driver.drives.0))
            }),
        ]
        .concat()
    }

    /// Run several commands as one step, and let go of what was picked for them.
    pub(crate) fn run_several(&mut self, commands: Vec<Value>) {
        if commands.is_empty() {
            return;
        }
        self.run("edit.batch", json!({ "commands": commands }));
        if self.error.is_none() {
            self.picked.clear();
            self.timeline.picked_keys.clear();
            let view = &mut self.storyboard_view;
            (view.picked_shots, view.picked_sounds, view.picked_keys) = (Vec::new(), Vec::new(), Vec::new());
        }
    }

    /// What is asked of one thing that is picked together with others is done to them all:
    /// a keyframe removed, a row or a node, a shot or a sound clip deleted, from its menu.
    /// The commands for all of them, or none when `id` with `params` is no such thing.
    pub(crate) fn for_all_picked(&self, id: &str, params: &Value) -> Vec<Value> {
        let named = |key: &str| params[key].as_u64();
        let all = match id {
            "peg.removeKey" | "deformer.removeKey" | "effect.removeKey" | "sound.delete" => self.picked_removals(),
            "camera.setKey" if params["remove"] == json!(true) => self.picked_removals(),
            "storyboard.remove" => self.picked_removals(),
            "layer.delete" | "peg.delete" | "effect.delete" | "composite.delete" | "deformer.delete" | "driver.delete" | "event.delete" => {
                self.picked_deletes()
            }
            _ => return Vec::new(),
        };
        // Only where what was asked is one of several that are picked.
        let key = id.split('.').next().map_or("", |kind| {
            if kind == "sound" {
                "clip"
            } else if kind == "camera" || kind == "storyboard" {
                "shot"
            } else {
                kind
            }
        });
        // A keyframe by its value too, as one of a value may be left out of `all` for the key
        // of all its node's values.
        if id.ends_with(".removeKey") {
            let picked: Vec<(timeline::Keyed, u32)> = match self.page {
                Page::Storyboard => {
                    let of = |(owner, frame): &(items::KeyOwner, u32)| if let items::KeyOwner::Of(of) = owner { Some((*of, *frame)) } else { None };
                    self.storyboard_view.picked_keys.iter().filter_map(of).collect()
                }
                _ => self.timeline.picked_keys.clone(),
            };
            // What is null in either is as if it were not there.
            let within = |a: &Value, b: &Value| a.as_object().is_some_and(|a| a.iter().all(|(name, value)| value.is_null() || b.get(name) == Some(value)));
            let among = picked.iter().any(|(of, frame)| {
                let one = of.params(json!({ "frame": frame }));
                id.split('.').next() == Some(of.kind()) && within(&one, params) && within(params, &one)
            });
            return if among && (picked.len() > 1 || all.len() > 1) { all } else { Vec::new() };
        }
        let among = all.iter().any(|one| one["id"] == id && one["params"][key].as_u64() == named(key) && one["params"]["frame"] == params["frame"]);
        if among && all.len() > 1 { all } else { Vec::new() }
    }

    /// Nothing is selected: neither a layer nor a peg, nor a board to go on with in the next shot.
    pub(crate) fn let_go_of_node(&mut self) {
        (self.layer, self.peg, self.board_named) = (None, None, None);
    }

    /// There is something for Deselect, and Escape, to let go of.
    pub(crate) fn can_deselect(&self) -> bool {
        let view = &self.storyboard_view;
        let picked = !self.picked.is_empty() || !self.timeline.picked_keys.is_empty() || !view.picked_shots.is_empty() || !view.picked_sounds.is_empty();
        self.has_selection() || picked || !view.picked_keys.is_empty() || self.layer.is_some() || self.peg.is_some()
    }

    /// Let go of what is selected: the paint in the viewport, the frames and the keyframes on
    /// the timelines, the nodes, shots and clips that are picked, and the layer or the peg: the
    /// tools then have nothing to work on until something is selected again. Paint that is
    /// selected goes alone, and its layer with the rest the next time, so that a selection can
    /// be let go of and another made.
    pub(crate) fn deselect(&mut self) {
        if self.viewport.selection.take().is_some() {
            return;
        }
        self.timeline.let_go_of_frames();
        self.timeline.picked_keys.clear();
        self.picked.clear();
        self.storyboard_view.pick_nothing();
        self.let_go_of_node();
        // The bone and the joint of the chain that were selected are let go with the rest.
        (self.viewport.bone_picked, self.viewport.bone_joint) = (None, None);
    }

    /// Paste the clipboard on the current frame. Frames that were copied are laid on their layer
    /// from the playhead on, and nothing is picked then (the user's of 2026-12-19); paint,
    /// nodes, and keyframes pasted alone are selected.
    pub(crate) fn paste(&mut self) {
        // Copied in another shot: onto the layers and nodes of this one with their names.
        if let (Some(from), Some(shot)) = (self.clipboard.from, self.shot)
            && from != shot
            && !self.clipboard.nodes
            && (self.clipboard.frames.is_some() || self.clipboard.keys.is_some())
            && self.paste_from_shot(from, shot)
        {
            return;
        }
        // Frames and keyframes copied together: laid together from the playhead, as one step,
        // each keyframe as far after the first frame as it was, on what it was copied from.
        if let (Some(copied), Some(clip), Some(shot)) = (self.clipboard.frames.clone(), self.clipboard.keys.clone(), self.shot) {
            let frame = self.tools.frame;
            let mut commands: Vec<Value> = copied
                .iter()
                .map(|(layer, cells)| json!({ "id": "exposure.paste", "params": { "layer": layer.0, "frame": frame, "cells": cells, "substitute": true } }))
                .collect();
            let at = frame + self.clipboard.keys_after;
            commands.push(json!({ "id": "keys.paste", "params": { "shot": shot.0, "clip": clip, "frame": at } }));
            if self.run_for("edit.batch", json!({ "commands": commands, "title": "Paste Frames and Keyframes" })).is_some() {
                self.pick_nothing();
            }
            return;
        }
        if let (Some(clip), Some(shot)) = (self.clipboard.keys.clone(), self.shot) {
            // Keyframes, from the playhead on: they are the ones picked then.
            let params = json!({ "shot": shot.0, "clip": clip, "frame": self.tools.frame, "onto": self.paste_keys_onto() });
            if let Some(pasted) = self.run_for("keys.paste", params) {
                self.pick_pasted_keys(&pasted["keys"]);
            }
            return;
        }
        if self.clipboard.nodes {
            // Copies of the nodes, in the shot that is open, where its node view was last
            // clicked and in the open group there, or else beside the copied ones: they are
            // the ones picked then.
            let Some(shot) = self.shot else { return };
            let params = match self.nodes.paste_at.take().filter(|(of, ..)| *of == shot) {
                Some((_, at, group)) => json!({ "shot": shot.0, "at": at, "group": group }),
                None => json!({ "shot": shot.0 }),
            };
            if let Some(made) = self.run_for("node.paste", params) {
                self.pick_made(&made);
            }
            return;
        }
        if let Some(copied) = self.clipboard.frames.clone().filter(|copied| !copied.is_empty()) {
            // Each layer's frames laid on it again from the playhead, as one step.
            // On a drawing, the drawings copied take the places of the one there, from the
            // playhead to the end of its hold, and of those of the holds after it.
            let frame = self.tools.frame;
            let laid = |(layer, cells): &(LayerId, Value)| json!({ "layer": layer.0, "frame": frame, "cells": cells, "substitute": true });
            let done = match &copied[..] {
                [one] => self.run_for("exposure.paste", laid(one)),
                several => {
                    let commands: Vec<Value> = several.iter().map(|one| json!({ "id": "exposure.paste", "params": laid(one) })).collect();
                    self.run_for("edit.batch", json!({ "commands": commands, "title": "Paste Frames" }))
                }
            };
            if done.is_some() {
                self.pick_nothing();
            }
            return;
        }
        let Some(layer) = self.layer else { return };
        // Onto the art layer in hand, where the Select tool works on that one alone.
        let params = json!({ "layer": layer.0, "frame": self.tools.frame, "artLayer": self.tools.selected_art() });
        if let Some(pasted) = self.run_for("drawing.paste", params) {
            self.tools.tool = Tool::Select;
            self.viewport.select(layer, self.tools.frame, &pasted["rect"]);
        }
    }

    /// Let go of the frames and the keyframes that are picked, and of any selection in the
    /// viewport, after frames are pasted: frames pasted on many layers would light them all,
    /// and what was picked before is of what the paste laid over.
    fn pick_nothing(&mut self) {
        self.viewport.selection = None;
        self.timeline.let_go_of_frames();
        self.timeline.picked_keys.clear();
        self.storyboard_view.picked_keys.clear();
        (self.storyboard_view.picked_frames, self.storyboard_view.picked_boards) = (None, Vec::new());
    }

    /// Pick the keyframes that were pasted, as `keys.paste` gives them, on the timeline of
    /// the page that is shown.
    fn pick_pasted_keys(&mut self, pasted: &Value) {
        let Some(shot) = self.shot().cloned() else { return };
        let keys = pasted.as_array().into_iter().flatten();
        let frame = |key: &Value| key["frame"].as_u64().map(|frame| frame as u32);
        let of = |owner: &Value| {
            let id = |name: &str| owner.get(name).and_then(Value::as_u64);
            if let Some(peg) = id("peg") {
                return Some(timeline::Keyed::Peg(PegId(peg), None));
            }
            if let Some(effect) = id("effect") {
                return Some(timeline::Keyed::Effect(iskra_model::EffectId(effect), None));
            }
            if let Some(driver) = id("driver") {
                return Some(timeline::Keyed::Driver(iskra_model::DriverId(driver), None));
            }
            if let Some(event) = id("event") {
                return Some(timeline::Keyed::Event(iskra_model::EventId(event)));
            }
            if let Some(shot) = id("camera") {
                return Some(timeline::Keyed::Lens(iskra_model::ShotId(shot)));
            }
            let bones = iskra_model::DeformerId(id("deformer")?);
            let layer = shot.home_layer(bones)?;
            Some(timeline::Keyed::Bones(bones, layer.id, None))
        };
        let picked = keys.filter_map(|key| Some((of(&key["owner"])?, frame(key)?)));
        if self.page == Page::Storyboard {
            let owner = |of| match of {
                timeline::Keyed::Lens(_) => Some(items::KeyOwner::Camera),
                timeline::Keyed::Peg(..) | timeline::Keyed::Bones(..) => Some(items::KeyOwner::Of(of)),
                _ => None,
            };
            self.storyboard_view.picked_keys = picked.filter_map(|(of, frame)| Some((owner(of)?, frame))).collect();
            return;
        }
        self.timeline.picked_keys = picked.collect();
    }

    /// The nodes that Copy and Duplicate take, where no paint is selected and no frames are
    /// picked: those that are picked in the node view or on the Animation timeline, each
    /// with what goes with it, as a template takes it. A layer or a peg that was clicked is
    /// picked; the layer in hand that nothing picked is not, so that Copy does nothing by
    /// itself while drawing.
    pub(crate) fn nodes_to_copy(&self) -> Vec<Part> {
        match self.shot().filter(|_| self.page != Page::Storyboard && !self.has_selection()) {
            Some(shot) => timeline::parts_of(shot, &self.picked),
            None => Vec::new(),
        }
    }

    /// There is something for Copy to take: paint, frames, or nodes.
    pub(crate) fn can_copy(&self) -> bool {
        self.has_selection() || !self.picked_keyframes().is_empty() || !self.nodes_to_copy().is_empty()
    }

    /// There is something Cut takes: paint or frames that are selected, or keyframes.
    pub(crate) fn can_cut(&self) -> bool {
        self.has_selection() || !self.picked_keyframes().is_empty()
    }

    /// There is something a paste can lay, and somewhere to lay it.
    pub(crate) fn can_paste(&self) -> bool {
        // Frames go onto the layers they were copied from, or of their names: only what was cut
        // out of a drawing needs a layer selected to go on.
        let placed = self.clipboard.nodes || self.clipboard.keys.is_some() || self.clipboard.frames.as_ref().is_some_and(|frames| !frames.is_empty());
        if placed { self.shot.is_some() } else { self.layer.is_some() }
    }

    /// The keyframes picked on the timeline of the page that is shown, as `keys.copy` takes
    /// them: on the Storyboard page the camera's and the boards' pegs', elsewhere those of the
    /// Animation timeline.
    pub(crate) fn picked_keyframes(&self) -> Vec<Value> {
        if self.page == Page::Storyboard {
            let Some(shot) = self.shot else { return Vec::new() };
            return self.storyboard_view.picked_keys.iter().map(|(of, frame)| of.copied(shot, *frame)).collect();
        }
        // A key on a value's own row is copied alone, by the name of its value.
        let owner = |of: &timeline::Keyed| json!({ of.kind(): of.id() });
        let picked = |(of, frame): &(timeline::Keyed, u32)| {
            let mut picked = json!({ "owner": owner(of), "frame": frame });
            if let Some(name) = of.clip_name() {
                picked["value"] = json!(name);
            }
            picked
        };
        self.timeline.picked_keys.iter().map(picked).collect()
    }

    /// Paste frames and keyframes copied in the shot `from` into `shot`, from the playhead,
    /// onto the layers and nodes with their names, in one step; nothing is picked then, and
    /// what had no namesake is said in the status bar. Keyframes alone of one thing
    /// go onto the one of its kind in hand, as in the shot they came from. Whether it was
    /// pasted here: false leaves the paste to go on as in one shot.
    fn paste_from_shot(&mut self, from: ShotId, shot: ShotId) -> bool {
        let frame = self.tools.frame;
        let copied = self.clipboard.frames.clone().unwrap_or_default();
        let clip = self.clipboard.keys.clone();
        if copied.is_empty()
            && let (Some(clip), Some(onto)) = (&clip, self.paste_keys_onto())
        {
            let mut owners: Vec<&Value> = clip["frames"].as_array().into_iter().flatten().map(|copied| &copied["owner"]).collect();
            owners.dedup();
            let kind = |owner: &Value| owner.as_object().and_then(|owner| owner.keys().next().cloned());
            if let [one] = owners[..]
                && kind(one) == kind(&onto)
            {
                return false;
            }
        }
        let frames: Vec<Value> = copied.iter().map(|(layer, cells)| json!({ "layer": layer.0, "cells": cells })).collect();
        let params = json!({ "from": from.0, "shot": shot.0, "frame": frame, "frames": frames, "clip": clip, "keysAt": frame + self.clipboard.keys_after, "substitute": true });
        let Some(done) = self.run_for("shot.pasteFrom", params) else { return true };
        self.pick_nothing();
        let missing: Vec<&str> = done["missing"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !missing.is_empty() {
            let name = self.shot().map_or(String::new(), |shot| shot.name.clone());
            self.error = Some(format!("Pasted; `{name}` has nothing named {}, so what was copied of it was left out", missing.join(", ")));
        }
        true
    }

    /// What keyframes that are pasted go onto, of what is in hand: the one effect node that
    /// is picked, the peg, or the bones of the layer. Keys of another kind of thing go back
    /// to where they came from.
    fn paste_keys_onto(&self) -> Option<Value> {
        let shot = self.shot()?;
        let effect = self.picked.iter().next().filter(|_| self.picked.len() == 1).copied().filter(|id| shot.effect(iskra_model::EffectId(*id)).is_some());
        if let Some(effect) = effect {
            return Some(json!({ "effect": effect }));
        }
        // An event's keys go onto the event picked, as a click on one of its keys picks it.
        let event = self.picked.iter().next().filter(|_| self.picked.len() == 1).copied().filter(|id| shot.event(iskra_model::EventId(*id)).is_some());
        if let Some(event) = event {
            return Some(json!({ "event": event }));
        }
        if let Some(peg) = self.peg {
            return Some(json!({ "peg": peg.0 }));
        }
        let bones = self.layer.and_then(|layer| shot.layer(layer)?.deformer)?;
        Some(json!({ "deformer": bones.0 }))
    }

    /// Copies of the picked nodes beside them, in one step, which are then the ones picked.
    pub(crate) fn duplicate(&mut self) {
        let (nodes, Some(shot)) = (self.nodes_to_copy(), self.shot) else { return };
        if let Some(made) = self.run_for("node.duplicate", json!({ "shot": shot.0, "nodes": nodes })) {
            self.pick_made(&made);
        }
    }

    /// What switches the picked nodes on, or off, as `edit.batch` takes it: `None` where none
    /// of them would change, or on the Storyboard page, where no nodes are seen.
    pub(crate) fn picked_switch(&self, on: bool) -> Option<Value> {
        let shot = self.shot().filter(|_| self.page != Page::Storyboard)?;
        nodes::switching(shot, self.picked.iter().copied(), on)
    }

    /// Switch the picked nodes on or off, in one step. They stay picked.
    pub(crate) fn switch_picked(&mut self, on: bool) {
        if let Some(batch) = self.picked_switch(on) {
            self.run("edit.batch", batch);
        }
    }

    /// Pick the nodes a paste or a duplicate made, by the ids the command gave back.
    fn pick_made(&mut self, made: &Value) {
        let ids = |kind: &str| made[kind].as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<_>>();
        self.picked = ["layers", "pegs", "composites", "groups", "effects"].into_iter().flat_map(ids).collect();
    }

    /// Select everything painted on the current drawing.
    pub(crate) fn select_all(&mut self) {
        let Some(layer) = self.layer else { return };
        let bounds = self.session.project().layer(layer).and_then(|e| e.drawing_at(self.tools.frame)).map(|d| d.drawing.bounds());
        if let Some(b) = bounds {
            self.tools.tool = Tool::Select;
            self.viewport.select(layer, self.tools.frame, &json!([b.x0, b.y0, b.x1, b.y1]));
        }
    }

    /// Turn the selection inside out, within all that is painted on its drawing and itself.
    pub(crate) fn invert_selection(&mut self) {
        let Some(selection) = self.viewport.selection.as_ref() else { return };
        let drawing = self.session.project().layer(selection.layer).and_then(|layer| layer.drawing_at(selection.frame));
        let whole = drawing.map_or(selection.rect, |drawing| drawing.drawing.bounds());
        if let Some(inverted) = selection.inverted(whole) {
            self.viewport.selection = Some(inverted);
        }
    }

    /// Cut or copy the selection. The system clipboard gets a line of text as well: without
    /// any text on it, the system's paste shortcut would not reach the app.
    pub(crate) fn copy(&mut self, ctx: &egui::Context, id: &str) {
        self.copy_as(ctx, id, Copying::All);
    }

    /// Cut or copy what is selected, or of frames and keyframes picked together on the
    /// timeline, only one of the two.
    pub(crate) fn copy_as(&mut self, ctx: &egui::Context, id: &str, what: Copying) {
        if self.viewport.selection.is_some() {
            self.on_selection(id);
            (self.clipboard.frames, self.clipboard.nodes, self.clipboard.keys) = (None, false, None);
            ctx.copy_text("Iskra drawing selection".to_string());
        } else if let Some(picked) = self.picked_frames().filter(|_| what != Copying::Keyframes) {
            // Frames picked on the timeline: what they show is kept here, to be laid on the
            // same layers again; cut, they are left as empty cells. A drawing is taken with
            // all its hold, on each layer, so that it is pasted as it was exposed.
            let mut kept = Vec::new();
            for (layer, first, last) in self.frame_spans(picked) {
                let span = json!({ "layer": layer.0, "frame": first, "length": last - first + 1 });
                let Some(copied) = self.run_for("exposure.copy", span) else { return };
                kept.push((layer, copied["cells"].clone()));
            }
            // And the keyframes picked with them, kept as far after the first frame as they are.
            let keys = self.picked_keyframes();
            let clip = match (what, self.shot) {
                (Copying::All, Some(shot)) if !keys.is_empty() => {
                    self.run_for("keys.copy", json!({ "shot": shot.0, "keys": keys })).map(|copied| copied["clip"].clone())
                }
                _ => None,
            };
            let first_key = match self.page {
                Page::Storyboard => self.storyboard_view.picked_keys.iter().map(|(_, frame)| *frame).min(),
                _ => self.timeline.picked_keys.iter().map(|(_, frame)| *frame).min(),
            };
            let first_key = first_key.unwrap_or(picked.first);
            self.clipboard.keys_after = first_key.saturating_sub(picked.first);
            (self.clipboard.frames, self.clipboard.nodes, self.clipboard.keys) = (Some(kept), false, clip);
            self.clipboard.from = self.shot;
            if id == "drawing.cut" {
                self.clear_frames(true);
            }
            ctx.copy_text("Iskra frames".to_string());
        } else if let (false, Some(shot)) = (self.picked_keyframes().is_empty(), self.shot) {
            // Keyframes picked on the timeline: their values, eases and handles are kept, to
            // be pasted on the playhead; cut, they are taken away.
            let Some(copied) = self.run_for("keys.copy", json!({ "shot": shot.0, "keys": self.picked_keyframes() })) else { return };
            (self.clipboard.frames, self.clipboard.nodes, self.clipboard.keys) = (None, false, Some(copied["clip"].clone()));
            (self.clipboard.keys_after, self.clipboard.from) = (0, Some(shot));
            if id == "drawing.cut" {
                self.delete_selection();
            }
            ctx.copy_text("Iskra keyframes".to_string());
        } else if let (false, Some(shot), "drawing.copy") = (self.nodes_to_copy().is_empty(), self.shot, id) {
            // Nodes that are picked: the session keeps a copy of them, for a paste here or
            // in another shot. They are not cut: Delete takes them away.
            let nodes = self.nodes_to_copy();
            if self.run_for("node.copy", json!({ "shot": shot.0, "nodes": nodes })).is_some() {
                (self.clipboard.frames, self.clipboard.nodes, self.clipboard.keys) = (None, true, None);
                // Pasted beside them, until the node view is clicked where they are to go.
                self.nodes.paste_at = None;
                ctx.copy_text("Iskra nodes".to_string());
            }
        }
    }
}
