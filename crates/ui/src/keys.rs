//! The keyframe commands: what they work on, adding and taking away keys, tweens, eases, cycles,
//! and going from key to key and drawing to drawing.

use iskra_model::{Deformer, Interp, LayerId, Peg, PegId, Shot};
use serde_json::{Value, json};

use crate::dock::Page;
use crate::viewport::Tool;
use crate::{IskraApp, bar, timeline};

impl IskraApp {
    /// The peg the keyframe commands work on, which is the Transform tool's.
    fn keyed_peg(&self) -> Option<&Peg> {
        self.shot()?.peg(self.free_peg()?)
    }

    /// The bones the keyframe commands work on in place of a peg: those that bend the layer
    /// in hand, while the Bones tool is in hand, or when there is no peg to key; and a
    /// deformer whose node is picked alone, whatever the tool, as Properties shows it (the
    /// user's ARML, 2026-12-15: the function curves showed the layer's peg instead). It is
    /// their pose that is keyed.
    pub(crate) fn keyed_bones(&self) -> Option<&Deformer> {
        let shot = self.shot()?;
        let layer = shot.layer(self.layer?)?;
        let bones = shot.deformer(self.deformer_in_hand(shot, layer)?)?;
        (self.bones_picked() || self.tools.tool == Tool::Bones || self.target_peg().is_none()).then_some(bones)
    }

    /// Whether the deformer in hand is picked alone, by its node or its row: it is then what
    /// is selected, and neither its layer nor the peg above that.
    pub(crate) fn bones_picked(&self) -> bool {
        let in_hand = self.shot().and_then(|shot| self.deformer_in_hand(shot, shot.layer(self.layer?)?));
        self.picked.len() == 1 && in_hand.is_some_and(|bones| self.picked.contains(&bones.0))
    }

    /// The shot whose camera the keyframe commands key, its peg and its lens together: where
    /// the peg they work on is the one that holds the camera, with the Camera tool or that
    /// peg selected.
    fn keyed_camera(&self) -> Option<&Shot> {
        let shot = self.shot()?;
        (self.keyed_bones().is_none() && shot.camera.parent.is_some() && self.target_peg() == shot.camera.parent).then_some(shot)
    }

    /// The frames that what the keyframe commands work on has keyframes on: the bones' pose,
    /// the camera's peg and lens, or else the peg. `None` when there is none of them.
    pub(crate) fn keyed_frames(&self) -> Option<std::collections::BTreeSet<u32>> {
        if let Some(shot) = self.keyed_camera() {
            return Some(shot.camera_keys());
        }
        self.keyed_bones().map(Deformer::key_frames).or_else(|| self.keyed_peg().map(|peg| peg.animation.key_frames()))
    }

    /// Add a keyframe, or with `remove` take it away, on the current frame: of the camera, its
    /// peg and its lens in one step, or else of the peg or the bones' pose.
    pub(crate) fn add_key(&mut self, remove: bool) {
        if let Some(shot) = self.keyed_camera().map(|shot| shot.id) {
            return self.run("camera.setKey", json!({ "shot": shot.0, "frame": self.tools.frame, "withPeg": true, "remove": remove }));
        }
        let several = self.several_keyed();
        if several.len() > 1 {
            let (frame, verb) = (self.tools.frame, if remove { "removeKey" } else { "setKey" });
            let commands: Vec<Value> = several
                .into_iter()
                .filter(|of| !remove || self.shot().is_some_and(|shot| of.frames(shot).contains(&frame)))
                .map(|of| json!({ "id": format!("{}.{verb}", of.kind()), "params": of.params(json!({ "frame": frame })) }))
                .collect();
            let title = if remove { "Remove Keyframes" } else { "Add Keyframes" };
            return self.run("edit.batch", json!({ "commands": commands, "title": title }));
        }
        self.key(if remove { "peg.removeKey" } else { "peg.setKey" }, json!({}));
    }

    /// What Add Key keys where several layers and pegs are picked with the one in hand: for
    /// each, the peg, or of a layer the bones that bend it where the Bones tool is in hand or
    /// it is carried by no peg, else the peg that carries it; each once. Empty where the one
    /// in hand is not among those picked.
    fn several_keyed(&self) -> Vec<timeline::Keyed> {
        use timeline::Keyed;
        let Some(shot) = self.shot() else { return Vec::new() };
        let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
        if self.picked.len() < 2 || !in_hand.is_some_and(|node| self.picked.contains(&node)) {
            return Vec::new();
        }
        let mut keyed = Vec::new();
        for node in &self.picked {
            let one = match (shot.peg(PegId(*node)), shot.layer(LayerId(*node))) {
                (Some(peg), _) => Some(Keyed::Peg(peg.id, None)),
                (None, Some(layer)) => {
                    let bones = shot.deformer_stack(layer.deformer).last().copied().map(|bones| Keyed::Bones(bones, layer.id, None));
                    match (self.tools.tool == Tool::Bones || layer.parent.is_none(), bones) {
                        (true, Some(bones)) => Some(bones),
                        _ => layer.parent.map(|peg| Keyed::Peg(peg, None)),
                    }
                }
                _ => None,
            };
            // What is locked is passed by.
            let one = one.filter(|one| !self.is_locked(*node) && !self.is_locked(one.id()));
            if let Some(one) = one.filter(|one| !keyed.iter().any(|had: &Keyed| had.kind() == one.kind() && had.id() == one.id())) {
                keyed.push(one);
            }
        }
        keyed
    }

    /// The keyframes Motion and Hold work on: those whose way out crosses the frames picked on
    /// the Animation timeline (see `Timeline::tween_keys`), or else those the switch between
    /// held and animated works on.
    fn keys_to_tween(&self) -> Vec<(timeline::Keyed, u32)> {
        let Some(shot) = self.shot() else { return Vec::new() };
        if let Some(keys) = self.timeline.tween_keys(shot).filter(|_| self.page != Page::Storyboard) {
            return keys;
        }
        self.keys_to_switch().into_iter().map(|(of, frame, _)| (of, frame)).collect()
    }

    /// What the Animate part shows of what is in hand, on `frame`.
    pub(crate) fn keying(&self, frame: u32) -> bar::Keying {
        bar::Keying {
            keyed: self.keyed_frames().map(|frames| frames.contains(&frame)),
            can_key_all: !self.key_all_commands().is_empty(),
            held: self.tweened_held(),
            can_step: self.can_step(),
            cycled: self.picked_cycle(),
        }
    }

    /// Whether the keyframes Motion and Hold work on are all held: `None` where there are none.
    pub(crate) fn tweened_held(&self) -> Option<bool> {
        let shot = self.shot()?;
        let keys = self.keys_to_tween();
        (!keys.is_empty()).then(|| keys.iter().all(|(of, frame)| of.eases(shot, *frame).is_some_and(|(_, out)| out == Interp::Hold)))
    }

    /// Motion, or with `hold` Hold: the keyframes Motion and Hold work on move on at a steady
    /// rate to the next, or hold until it, as one step. Their way in is left as it is.
    pub(crate) fn tween(&mut self, hold: bool) {
        let out = if hold { "hold" } else { "linear" };
        let commands: Vec<Value> = self
            .keys_to_tween()
            .iter()
            .map(|(of, frame)| json!({ "id": format!("{}.setEase", of.kind()), "params": of.params(json!({ "frame": frame, "out": out })) }))
            .collect();
        if !commands.is_empty() {
            self.run("edit.batch", json!({ "commands": commands, "title": if hold { "Hold Keyframes" } else { "Motion Keyframes" } }));
        }
    }

    /// The keyframes Key All adds on the current frame, as commands: of all that can be keyed
    /// in the tree of what is selected (see [`Self::selected_key_owners`]).
    pub(crate) fn key_all_commands(&self) -> Vec<Value> {
        let frame = self.tools.frame;
        self.selected_key_owners()
            .into_iter()
            .filter_map(|owner| match owner {
                iskra_model::KeyOwner::Peg(peg) => Some(json!({ "id": "peg.setKey", "params": { "peg": peg.0, "frame": frame } })),
                iskra_model::KeyOwner::Deformer(bones) => Some(json!({ "id": "deformer.setKey", "params": { "deformer": bones.0, "frame": frame } })),
                iskra_model::KeyOwner::Effect(effect) => Some(json!({ "id": "effect.setKey", "params": { "effect": effect.0, "frame": frame } })),
                iskra_model::KeyOwner::Camera(_) | iskra_model::KeyOwner::Driver(_) | iskra_model::KeyOwner::Event(_) | iskra_model::KeyOwner::Control(_) => {
                    None
                }
            })
            .collect()
    }

    /// All that can be keyed in the tree of what is selected, the peg or layer in hand and the
    /// nodes and groups picked, with all that the pegs carry and the groups have in them; with
    /// nothing selected, of the whole shot. The pegs and the layers' bones, and of the effects
    /// those picked or already animated, so an effect left alone is not named. None on the
    /// Storyboard page.
    pub(crate) fn selected_key_owners(&self) -> Vec<iskra_model::KeyOwner> {
        let Some(shot) = self.shot().filter(|_| self.page != Page::Storyboard) else { return Vec::new() };
        let roots: std::collections::BTreeSet<u64> =
            self.picked.iter().copied().chain(self.peg.map(|peg| peg.0)).chain(self.layer.map(|layer| layer.0)).collect();
        let marked = |id: u64| roots.contains(&id) || shot.groups_above(id).any(|group| roots.contains(&group.id.0));
        let under = |id: u64, parent: Option<PegId>| roots.is_empty() || marked(id) || shot.ancestors(parent).any(|peg| marked(peg.id.0));
        let mut owners: Vec<iskra_model::KeyOwner> =
            shot.pegs.iter().filter(|peg| under(peg.id.0, peg.parent)).map(|peg| iskra_model::KeyOwner::Peg(peg.id)).collect();
        let (mut bones, mut effects) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
        for layer in shot.layers.iter().filter(|layer| under(layer.id.0, layer.parent)) {
            bones.extend(shot.deformer_stack(layer.deformer));
            effects.extend(timeline::effects_of(shot, layer.id).into_iter().filter(|effect| !effect.key_frames(None).is_empty()).map(|effect| effect.id));
        }
        bones.extend(shot.deformers.iter().map(|bones| bones.id).filter(|id| roots.contains(&id.0)));
        effects.extend(shot.effects.iter().map(|effect| effect.id).filter(|id| roots.contains(&id.0)));
        owners.extend(bones.into_iter().map(iskra_model::KeyOwner::Deformer));
        owners.extend(effects.into_iter().map(iskra_model::KeyOwner::Effect));
        // What is locked is passed by.
        owners.retain(|owner| match owner {
            iskra_model::KeyOwner::Peg(peg) => !self.is_locked(peg.0),
            iskra_model::KeyOwner::Deformer(bones) => !self.is_locked(bones.0),
            iskra_model::KeyOwner::Effect(effect) => !self.is_locked(effect.0),
            _ => true,
        });
        owners
    }

    /// Take away the keyframes that hold the value before them and change nothing
    /// (`keys.cleanUp`): of the tree of what is selected, the camera's lens with its peg, or
    /// with `whole` of everything in the shot.
    pub(crate) fn clean_up_animation(&mut self, whole: bool) {
        let Some(shot) = self.shot else { return };
        if whole {
            return self.run("keys.cleanUp", json!({ "shot": shot.0 }));
        }
        let mut owners = self.selected_key_owners();
        if let Some(shot) = self.keyed_camera() {
            owners.push(iskra_model::KeyOwner::Camera(shot.id));
        }
        self.run("keys.cleanUp", json!({ "shot": shot.0, "owners": owners }));
    }

    /// Key, on the current frame, all that can be keyed in the tree of what is selected, as
    /// one step (see [`Self::key_all_commands`]).
    pub(crate) fn key_all(&mut self) {
        let commands = self.key_all_commands();
        if !commands.is_empty() {
            self.run("edit.batch", json!({ "commands": commands, "title": "Key All" }));
        }
    }

    /// Whether what the keyframe commands work on has a keyframe on the current frame.
    pub(crate) fn on_key(&self) -> bool {
        self.keyed_frames().is_some_and(|frames| frames.contains(&self.tools.frame))
    }

    /// Whether that peg's position has a keyframe on the current frame: a point of its path.
    /// A pose of bones has no path.
    pub(crate) fn on_path_key(&self) -> bool {
        self.keyed_bones().is_none() && self.keyed_peg().is_some_and(|peg| peg.animation.position.key(self.tools.frame).is_some())
    }

    /// Run a keyframe command on the current frame, plus `extra`: the peg's command that is
    /// named, or the same of the bones' pose where it is the bones that are keyed.
    pub(crate) fn key(&mut self, id: &str, extra: Value) {
        let bones = self.keyed_bones().map(|bones| bones.id).zip(id.strip_prefix("peg.").filter(|what| *what != "setBend"));
        if let Some((bones, what)) = bones {
            let mut params = json!({ "deformer": bones.0, "frame": self.tools.frame });
            if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
                params.extend(extra.clone());
            }
            return self.run(&format!("deformer.{what}"), params);
        }
        let Some(peg) = self.free_peg() else { return };
        let mut params = json!({ "peg": peg.0, "frame": self.tools.frame });
        if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
            params.extend(extra.clone());
        }
        self.run(id, params);
    }

    /// The commands that ease every keyframe picked on the Animation timeline as `ease` says,
    /// its `into`, its `out` or both: a peg's, a pose of bones' and an effect's alike. None
    /// where none is picked, or on the Storyboard page, which has keyframes of its own.
    pub(crate) fn picked_eases(&self, ease: &Value) -> Vec<Value> {
        use timeline::Keyed;
        if self.page == Page::Storyboard {
            return Vec::new();
        }
        let one = |(of, frame): &(Keyed, u32)| {
            let (id, mut params) = (format!("{}.setEase", of.kind()), of.params(json!({ "frame": frame })));
            for side in ["into", "out"] {
                if !ease[side].is_null() {
                    params[side] = ease[side].clone();
                }
            }
            json!({ "id": id, "params": params })
        };
        self.timeline.picked_keys.iter().map(one).collect()
    }

    /// There is a keyframe to ease: those that are picked, or the one the playhead is on.
    pub(crate) fn can_ease(&self) -> bool {
        self.on_key() || !self.picked_eases(&Value::Null).is_empty()
    }

    /// Ease the keyframes that are picked, all alike and as one step: they stay picked. With
    /// none picked it is the keyframe the playhead is on, and with one too where the playhead
    /// is on a keyframe, since the one that was clicked last may be far from where the
    /// playhead has gone since.
    /// Make the motion between the keyframes picked on the timeline held steps of `every`
    /// frames, as drawn animation on ones, twos or threes moves (`keys.step`).
    pub(crate) fn step_keys(&mut self, every: u32) {
        let (Some(shot), keys) = (self.shot, self.picked_keyframes()) else { return };
        self.run("keys.step", json!({ "shot": shot.0, "keys": keys, "every": every }));
    }

    /// There are keyframes picked to hold in steps.
    pub(crate) fn can_step(&self) -> bool {
        self.shot.is_some() && !self.picked_keyframes().is_empty()
    }

    /// The keyframes picked on the page's timeline, each with the cycle it is in, if any.
    fn picked_cycles(&self) -> Vec<(Value, Option<(u32, u32, iskra_model::CycleKind)>)> {
        let Some(shot) = self.shot() else { return Vec::new() };
        let cycle = |key: &Value| {
            let owner: iskra_model::KeyOwner = serde_json::from_value(key["owner"].clone()).ok()?;
            let value = key["value"].as_str();
            shot.cycle_of(owner, value.as_ref().map(std::slice::from_ref), key["frame"].as_u64()? as u32)
        };
        self.picked_keyframes().into_iter().map(|key| (cycle(&key), key)).map(|(cycle, key)| (key, cycle)).collect()
    }

    /// What *Keyframe Cycle* shows of the keyframes picked: it can cycle two or more of one
    /// thing, or change a cycle a picked one is in; the kind is shown where all are in cycles
    /// of one kind.
    pub(crate) fn picked_cycle(&self) -> bar::Cycled {
        let picked = self.picked_cycles();
        let mut kinds = picked.iter().map(|(_, cycle)| cycle.map(|(.., kind)| kind));
        let kind = kinds.next().flatten().filter(|first| kinds.all(|kind| kind == Some(*first)));
        let of = |key: &Value| (key["owner"].clone(), key["value"].clone());
        let two = picked.iter().any(|(key, _)| picked.iter().any(|(other, _)| of(other) == of(key) && other["frame"] != key["frame"]));
        bar::Cycled { can: two || picked.iter().any(|(_, cycle)| cycle.is_some()), kind }
    }

    /// Cycle the keyframes picked as `kind` says, or take their cycles away (`keys.cycle`).
    /// A picked keyframe of a cycle stands for the whole of it, so that one key picked
    /// changes how its cycle repeats.
    pub(crate) fn cycle_picked(&mut self, kind: Option<iskra_model::CycleKind>) {
        let Some(shot) = self.shot else { return };
        let mut keys = Vec::new();
        for (key, cycle) in self.picked_cycles() {
            if let Some((from, to, _)) = cycle {
                for frame in [from, to] {
                    let mut end = key.clone();
                    end["frame"] = json!(frame);
                    keys.push(end);
                }
            }
            keys.push(key);
        }
        self.run("keys.cycle", json!({ "shot": shot.0, "keys": keys, "kind": kind }));
    }

    pub(crate) fn ease(&mut self, ease: Value) {
        let all = self.picked_eases(&ease);
        if all.is_empty() || (all.len() == 1 && self.on_key()) {
            return self.key("peg.setEase", ease);
        }
        self.run("edit.batch", json!({ "commands": all, "title": "Set Keyframe Ease" }));
    }

    /// The keyframes the switch between held and animated works on: those picked on the
    /// timeline, or else the keyframe of the peg in hand that the playhead is on or past, which
    /// is the one the stretch under the playhead leaves from. With how each leaves: held or not.
    pub(crate) fn keys_to_switch(&self) -> Vec<(timeline::Keyed, u32, bool)> {
        use timeline::Keyed;
        let Some(shot) = self.shot() else { return Vec::new() };
        let before = || {
            let frame = *self.keyed_frames()?.range(..=self.tools.frame).next_back()?;
            let bones = self.keyed_bones().zip(self.layer).map(|(bones, layer)| Keyed::Bones(bones.id, layer, None));
            Some((bones.or_else(|| Some(Keyed::Peg(self.keyed_peg()?.id, None)))?, frame))
        };
        let keys = if self.timeline.picked_keys.is_empty() { before().into_iter().collect() } else { self.timeline.picked_keys.clone() };
        let eased = |of: Keyed, frame: u32| of.eases(shot, frame);
        keys.into_iter().filter_map(|(of, frame)| Some((of, frame, eased(of, frame)?.1 == Interp::Hold))).collect()
    }

    /// Switch those keyframes between held and animated: all of them the way the first goes.
    pub(crate) fn switch_held(&mut self) {
        let keys = self.keys_to_switch();
        let Some(&(.., held)) = keys.first() else { return };
        let out = if held { "linear" } else { "hold" };
        let commands: Vec<Value> = keys
            .iter()
            .map(|(of, frame, _)| json!({ "id": format!("{}.setEase", of.kind()), "params": of.params(json!({ "frame": frame, "out": out })) }))
            .collect();
        self.run("edit.batch", json!({ "commands": commands, "title": if held { "Animate Keyframe" } else { "Hold Keyframe" } }));
    }

    /// The frames the selected layer's drawings start on, where it has any: each exposure of
    /// a drawing on its row.
    pub(crate) fn drawing_starts(&self) -> Option<std::collections::BTreeSet<u32>> {
        let layer = self.shot()?.layer(self.layer?)?;
        let starts: std::collections::BTreeSet<u32> = layer.exposure.runs().iter().map(|run| run.start).collect();
        (!starts.is_empty()).then_some(starts)
    }

    /// Go to where the next drawing on the selected layer's row starts, or the previous: the
    /// one the playhead is on, from further along it.
    pub(crate) fn go_to_drawing(&mut self, forward: bool) {
        let Some(starts) = self.drawing_starts() else { return };
        let frame = self.tools.frame;
        let found = if forward { starts.range(frame + 1..).next() } else { starts.range(..frame).next_back() };
        if let Some(frame) = found.copied() {
            self.tools.frame = frame;
            self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
            self.playing = None;
        }
    }

    /// The frames where the timeline of the page that is shown has a keyframe on any of its
    /// rows, whatever is selected.
    pub(crate) fn frames_with_keys(&self) -> std::collections::BTreeSet<u32> {
        let Some(shot) = self.shot() else { return Default::default() };
        if self.page == Page::Storyboard {
            return self.clip().map(|clip| self.storyboard_view.frames_with_keys(shot, &clip)).unwrap_or_default();
        }
        self.timeline.frames_with_keys(shot)
    }

    /// Put the playhead on the next frame where the timeline shows a keyframe, or the previous.
    pub(crate) fn go_to_key(&mut self, forward: bool) {
        let frames = self.frames_with_keys();
        let frame = self.tools.frame;
        let found = if forward { frames.range(frame + 1..).next() } else { frames.range(..frame).next_back() };
        if let Some(frame) = found.copied() {
            self.tools.frame = frame;
            self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
            self.playing = None;
        }
    }
}
