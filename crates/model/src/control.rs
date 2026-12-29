//! Pose Control nodes (POSES.md §4.23): poses of a rig stored in a control, and a point on it
//! that blends them.
//!
//! A control holds some of the rig's values: a peg's, a deformer's, the drawing a layer shows.
//! Each was taken in at a **base**, the rig's own value then. A pose is a value for each of
//! them, at a place on the control. Put somewhere ([`Shot::set_control`]), the point blends
//! the poses round it and writes the blend into the rig's own values: keyed on the frame, as
//! a peg dragged is, or still. The rig is then as its keys have it, the control posing nothing
//! as it is played: between two keys each value goes straight from one to the other (the
//! user's choice of 2026-12-09, §4.23.10 answer 1 changed).
//!
//! A switch is the one control that is keyed itself: a node's switch has no keys of its own,
//! so the switch's keys switch it on and off as the frames are played.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Animation, Deformer, DeformerId, DrawingId, Exposure, Layer, LayerId, Peg, PegId, PoseControlId, Shot, Track, Transform};

/// A Pose Control node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoseControl {
    pub id: PoseControlId,
    /// Unique among the shot's nodes, as every node's name is.
    pub name: String,
    pub shape: ControlShape,
    /// Off, the point does not blend: the nearest pose is shown whole, a picker of poses for
    /// a body's turns or a mouth's drawings.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub blend: bool,
    /// The values it holds, each with its base.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<Held>,
    /// Its poses, each with a value for every held one, in the same order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<Pose>,
    /// Where its point was last put, in the control's own places (see [`ControlShape`]); a
    /// switch's on every frame unless it has keys.
    #[serde(default)]
    pub point: [f64; 2],
    /// A switch's keys. Another control has none: its point keys the rig.
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub track: Track<[f64; 2]>,
    /// Another control of the same shape whose point it takes, keeping its own poses: a
    /// shirt's collar following where the head looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<PoseControlId>,
    /// Switched off, it poses nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The library template it is a copy from, if it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Where it is drawn over the picture (POSES.md §4.23.8 step 11): one place or more, all
    /// the same control. None, it is not drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<ControlPlace>,
    /// A drawings control (POSES.md §4.23.8 step 8): a slider over a group of a layer's
    /// drawings, its stops the group's drawings in their order, read from the group as it is.
    /// It has no poses of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawings: Option<DrawingsOf>,
    /// Put away: not drawn, wherever its places are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// While its poses are being edited (POSES.md §4.23.8 step 5): the rig as it was, to be
    /// put back when they are done. Meanwhile the control poses nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<Editing>,
}

/// A place a control is drawn at, never rendered: on the rig, carried by a peg; on a board in
/// the scene; or fixed to a corner of the viewport, whatever its zoom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlPlace {
    /// The peg that carries it, in whose space `at` is. None: in the scene, or with `corner`
    /// on the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg: Option<PegId>,
    /// Where its middle is: in the peg's space or the scene, or with `corner`, in screen
    /// points from that corner, inwards.
    #[serde(default)]
    pub at: [f64; 2],
    /// How wide it is: a slider's length, a grid's or a pad's width, in the units `at` is in.
    #[serde(default = "control_size")]
    pub size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<Corner>,
}

/// How wide a control is made, in scene units.
pub const CONTROL_SIZE: f64 = 160.0;

fn control_size() -> f64 {
    CONTROL_SIZE
}

impl Default for ControlPlace {
    fn default() -> Self {
        ControlPlace { peg: None, at: [0.0, 0.0], size: CONTROL_SIZE, corner: None }
    }
}

/// The group of a layer's drawings a drawings control steps through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingsOf {
    pub layer: LayerId,
    /// The group's name, among the layer's groups.
    pub group: String,
    /// Other layers that step along with it, each through a group of its own: those a layer
    /// with both bitmap and vector art was split into.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<StepsAlong>,
}

/// A layer that steps through its own group as a drawings control's layer does through its.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepsAlong {
    pub layer: LayerId,
    pub group: String,
}

impl DrawingsOf {
    /// Every layer it steps, with the name of the layer's group.
    pub fn stepped(&self) -> impl Iterator<Item = (LayerId, &str)> {
        std::iter::once((self.layer, self.group.as_str())).chain(self.also.iter().map(|one| (one.layer, one.group.as_str())))
    }
}

/// How wide a switch is drawn, as a part of its size.
pub const SWITCH_WIDTH: f64 = 0.3;

/// A corner of the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ControlShape {
    /// Where the point at `at` is drawn, from the control's middle, for a control `size` wide:
    /// a slider across from left to right or up from the bottom, a grid's rows from the top, a
    /// pad's x right and y down.
    pub fn local(&self, at: [f64; 2], size: f64) -> [f64; 2] {
        let [_, high] = self.bounds();
        match self {
            ControlShape::Slider { across, .. } => {
                let along = if high[0] > 0.0 { at[0] / high[0] - 0.5 } else { 0.0 };
                if *across { [along * size, 0.0] } else { [0.0, -along * size] }
            }
            ControlShape::Switch => [(at[0] - 0.5) * size * SWITCH_WIDTH, 0.0],
            ControlShape::Grid { .. } => {
                let cell = size / high[0].max(1.0);
                [(at[0] - high[0] / 2.0) * cell, (at[1] - high[1] / 2.0) * cell]
            }
            ControlShape::Pad => [(at[0] - 0.5) * size, (at[1] - 0.5) * size],
        }
    }

    /// The point a place on the drawn control stands for, the other way from
    /// [`ControlShape::local`], held within the shape.
    pub fn from_local(&self, local: [f64; 2], size: f64) -> [f64; 2] {
        let [_, high] = self.bounds();
        let size = size.max(1e-9);
        let at = match self {
            ControlShape::Slider { across, .. } => {
                let along = if *across { local[0] } else { -local[1] } / size + 0.5;
                [along * high[0], 0.0]
            }
            // A switch is on or off, nothing between.
            ControlShape::Switch => [if local[0] / (size * SWITCH_WIDTH) + 0.5 >= 0.5 { 1.0 } else { 0.0 }, 0.0],
            ControlShape::Grid { .. } => {
                let cell = size / high[0].max(1.0);
                [local[0] / cell + high[0] / 2.0, local[1] / cell + high[1] / 2.0]
            }
            ControlShape::Pad => [local[0] / size + 0.5, local[1] / size + 0.5],
        };
        self.clamp(at)
    }
}

/// The rig's own posing values when a control's poses began to be edited: every peg's
/// transform and keys, every deformer's pose, every layer's exposure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Editing {
    /// The frame shown then, which poses are stored from and recalled on.
    pub frame: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pegs: Vec<(PegId, Transform, Animation)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deformers: Vec<Deformer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exposures: Vec<(LayerId, Exposure)>,
    /// Whether each node that has a switch was on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switches: Vec<(u64, bool)>,
}

fn yes() -> bool {
    true
}

fn is_yes(value: &bool) -> bool {
    *value
}

/// The shape of a control, and the places its point and poses are in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlShape {
    /// Stops along a line, at x = 0, 1 … `stops` - 1; y is 0. `across` lies it across the
    /// viewport rather than up.
    #[serde(rename_all = "camelCase")]
    Slider {
        stops: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        across: bool,
    },
    /// Points at whole places, x a column from 0 at the left, y a row from 0 at the top.
    /// Between a seam's column and the next the poses change at once, half way.
    #[serde(rename_all = "camelCase")]
    Grid {
        columns: u32,
        rows: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        seams: Vec<u32>,
    },
    /// Poses anywhere from 0 to 1 each way, the point blending all of them, the nearer the
    /// more.
    Pad,
    /// A checkbox (POSES.md §4.23.8 step 7): off at x = 0, on at x = 1. Its two poses are
    /// made with it, and its keys step from one to the other on their frames.
    Switch,
}

impl ControlShape {
    /// The places the point can be in: its least and most x and y.
    pub fn bounds(&self) -> [[f64; 2]; 2] {
        match self {
            ControlShape::Slider { stops, .. } => [[0.0, 0.0], [(*stops).max(1) as f64 - 1.0, 0.0]],
            ControlShape::Grid { columns, rows, .. } => [[0.0, 0.0], [(*columns).max(1) as f64 - 1.0, (*rows).max(1) as f64 - 1.0]],
            ControlShape::Pad => [[0.0, 0.0], [1.0, 1.0]],
            ControlShape::Switch => [[0.0, 0.0], [1.0, 0.0]],
        }
    }

    /// `at` held within the places.
    pub fn clamp(&self, at: [f64; 2]) -> [f64; 2] {
        let [low, high] = self.bounds();
        [at[0].clamp(low[0], high[0]), at[1].clamp(low[1], high[1])]
    }

    /// Whether a pose can be stored at `at`: a slider's stop, a grid's point, anywhere on a pad.
    pub fn is_place(&self, at: [f64; 2]) -> bool {
        let [low, high] = self.bounds();
        let within = (0..2).all(|axis| at[axis].is_finite() && at[axis] >= low[axis] - SAME && at[axis] <= high[axis] + SAME);
        let whole = (0..2).all(|axis| (at[axis] - at[axis].round()).abs() < SAME);
        // A slider, a grid and a switch have poses at whole places.
        within && (whole || matches!(self, ControlShape::Pad))
    }

    /// A slider's stops and a grid's points in the order poses are taken from frames and laid
    /// out on them: along each row, the top row first. None for a pad, whose places are its
    /// poses'.
    pub fn places(&self) -> Vec<[f64; 2]> {
        let [_, high] = self.bounds();
        match self {
            ControlShape::Pad => Vec::new(),
            _ => (0..=high[1] as u32).flat_map(|row| (0..=high[0] as u32).map(move |column| [column as f64, row as f64])).collect(),
        }
    }

    /// Whether a point on it is a point on `other` too: the same kind and size.
    pub fn same_places(&self, other: &ControlShape) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other) && self.bounds() == other.bounds()
    }
}

/// A value of the rig that a control holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Peg(PegId, PegValue),
    Deformer(DeformerId, DeformerValue),
    /// The drawing a layer shows.
    Drawing(LayerId),
    /// Whether a node is on (POSES.md §4.23.7 answer 5): a layer shown, an effect or a
    /// composite switched on.
    Switch(u64),
}

impl Target {
    /// The node whose value it is.
    pub fn node(&self) -> u64 {
        match self {
            Target::Peg(peg, _) => peg.0,
            Target::Deformer(deformer, _) => deformer.0,
            Target::Drawing(layer) => layer.0,
            Target::Switch(node) => *node,
        }
    }
}

/// One number of a peg's transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PegValue {
    X,
    Y,
    Rotation,
    ScaleX,
    ScaleY,
    Skew,
    Depth,
    TiltX,
    TiltY,
}

impl PegValue {
    pub const ALL: [PegValue; 9] =
        [PegValue::X, PegValue::Y, PegValue::Rotation, PegValue::ScaleX, PegValue::ScaleY, PegValue::Skew, PegValue::Depth, PegValue::TiltX, PegValue::TiltY];

    pub fn of(self, transform: &Transform) -> f64 {
        match self {
            PegValue::X => transform.position[0],
            PegValue::Y => transform.position[1],
            PegValue::Rotation => transform.rotation,
            PegValue::ScaleX => transform.scale[0],
            PegValue::ScaleY => transform.scale[1],
            PegValue::Skew => transform.skew,
            PegValue::Depth => transform.depth,
            PegValue::TiltX => transform.tilt[0],
            PegValue::TiltY => transform.tilt[1],
        }
    }

    pub fn of_mut(self, transform: &mut Transform) -> &mut f64 {
        match self {
            PegValue::X => &mut transform.position[0],
            PegValue::Y => &mut transform.position[1],
            PegValue::Rotation => &mut transform.rotation,
            PegValue::ScaleX => &mut transform.scale[0],
            PegValue::ScaleY => &mut transform.scale[1],
            PegValue::Skew => &mut transform.skew,
            PegValue::Depth => &mut transform.depth,
            PegValue::TiltX => &mut transform.tilt[0],
            PegValue::TiltY => &mut transform.tilt[1],
        }
    }
}

/// One number of a deformer's pose: how far its start is moved, a bone's turn or stretch, a
/// curve's or an envelope's point moved and its handles bent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeformerValue {
    OffsetX,
    OffsetY,
    Turn(usize),
    Stretch(usize),
    PointX(usize),
    PointY(usize),
    IntoX(usize),
    IntoY(usize),
    OutX(usize),
    OutY(usize),
}

impl DeformerValue {
    /// The values a deformer can be posed by, of its bones or of its points.
    pub fn all_of(deformer: &Deformer) -> Vec<DeformerValue> {
        let mut values = vec![DeformerValue::OffsetX, DeformerValue::OffsetY];
        for bone in 0..deformer.bones.len() {
            values.extend([DeformerValue::Turn(bone), DeformerValue::Stretch(bone)]);
        }
        for knot in 0..deformer.spine.len() {
            use DeformerValue::*;
            values.extend([PointX(knot), PointY(knot), IntoX(knot), IntoY(knot), OutX(knot), OutY(knot)]);
        }
        values
    }

    /// Its value on `frame`, as the deformer's own keys give it; none where it has no such
    /// bone or point.
    pub fn of(self, deformer: &Deformer, frame: u32) -> Option<f64> {
        let knot = |at: usize| deformer.spine.get(at);
        Some(match self {
            DeformerValue::OffsetX => deformer.offset_at(frame)[0],
            DeformerValue::OffsetY => deformer.offset_at(frame)[1],
            DeformerValue::Turn(bone) => deformer.bones.get(bone)?.turn_at(frame),
            DeformerValue::Stretch(bone) => deformer.bones.get(bone)?.stretch_at(frame),
            DeformerValue::PointX(at) => knot(at)?.moved_at(frame)[0],
            DeformerValue::PointY(at) => knot(at)?.moved_at(frame)[1],
            DeformerValue::IntoX(at) => knot(at)?.bent_at(frame).into[0],
            DeformerValue::IntoY(at) => knot(at)?.bent_at(frame).into[1],
            DeformerValue::OutX(at) => knot(at)?.bent_at(frame).out[0],
            DeformerValue::OutY(at) => knot(at)?.bent_at(frame).out[1],
        })
    }
}

/// What a held value is set to: a number, or the drawing a layer shows (none for nothing).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", untagged)]
pub enum Setting {
    Number(f64),
    Drawing { drawing: Option<DrawingId> },
    Switch { on: bool },
}

impl Setting {
    pub fn number(self) -> Option<f64> {
        if let Setting::Number(number) = self { Some(number) } else { None }
    }

    pub fn drawing(self) -> Option<Option<DrawingId>> {
        if let Setting::Drawing { drawing } = self { Some(drawing) } else { None }
    }
}

/// A value a control holds, with the rig's own value when it was taken in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    pub target: Target,
    pub base: Setting,
}

/// A stored pose.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pose {
    /// Its place on the control: a slider's stop, a grid's column and row, anywhere on a pad.
    pub at: [f64; 2],
    /// A pad's poses are named (*angry*, *sad*); a slider's and a grid's need not be.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A value for each of the control's held values, in their order.
    pub values: Vec<Setting>,
}

/// How near two places are to be the same.
const SAME: f64 = 1e-6;

impl PoseControl {
    pub fn new(id: PoseControlId, name: &str, shape: ControlShape) -> PoseControl {
        // A switch has its two poses from the first, and is on.
        let switch = shape == ControlShape::Switch;
        let poses = if switch { [[0.0, 0.0], [1.0, 0.0]].map(|at| Pose { at, name: String::new(), values: Vec::new() }).to_vec() } else { Vec::new() };
        PoseControl {
            id,
            name: name.to_string(),
            shape,
            blend: true,
            held: Vec::new(),
            poses,
            point: [if switch { 1.0 } else { 0.0 }, 0.0],
            track: Track::default(),
            follows: None,
            off: false,
            template: None,
            places: vec![ControlPlace::default()],
            drawings: None,
            hidden: false,
            editing: None,
        }
    }

    /// Where the held value `target` is in its list.
    pub fn held_index(&self, target: Target) -> Option<usize> {
        self.held.iter().position(|held| held.target == target)
    }

    /// Take in `target` at `base`, every pose holding it at its base. One held already stays
    /// as it was.
    pub fn hold(&mut self, target: Target, base: Setting) {
        if self.held_index(target).is_some() {
            return;
        }
        self.held.push(Held { target, base });
        let switch = self.shape == ControlShape::Switch;
        for pose in &mut self.poses {
            // A switch's node is off in its off pose and on in its on pose.
            let value = match target {
                Target::Switch(_) if switch => Setting::Switch { on: pose.at[0] > 0.5 },
                _ => base,
            };
            pose.values.push(value);
        }
    }

    /// Let go of `target`, in every pose too.
    pub fn let_go(&mut self, target: Target) {
        if let Some(index) = self.held_index(target) {
            self.held.remove(index);
            for pose in &mut self.poses {
                pose.values.remove(index);
            }
        }
    }

    /// Let go of every value of the node `node`, for one that is deleted.
    pub fn forget(&mut self, node: u64) {
        let gone: Vec<Target> = self.held.iter().map(|held| held.target).filter(|target| target.node() == node).collect();
        for target in gone {
            self.let_go(target);
        }
    }

    /// The pose at `at`, if one is stored there.
    pub fn pose_at(&self, at: [f64; 2]) -> Option<usize> {
        self.poses.iter().position(|pose| (pose.at[0] - at[0]).abs() < SAME && (pose.at[1] - at[1]).abs() < SAME)
    }

    /// Store `values`, one for each held value, as the pose at `at`, in place of one there.
    pub fn store(&mut self, at: [f64; 2], values: Vec<Setting>) {
        debug_assert_eq!(values.len(), self.held.len());
        match self.pose_at(at) {
            Some(index) => self.poses[index].values = values,
            None => self.poses.push(Pose { at, name: String::new(), values }),
        }
    }

    /// Where its own point is on `frame`, its keys or its still place.
    pub fn own_point_at(&self, frame: u32) -> [f64; 2] {
        // A switch's keys step: it is as its last key has it until the next.
        if self.shape == ControlShape::Switch {
            let keys = self.track.keys();
            return keys.iter().rev().find(|key| key.frame <= frame).or(keys.first()).map_or(self.point, |key| key.value);
        }
        self.track.at(frame, false).unwrap_or(self.point)
    }

    /// The same control with its keys `by` frames later.
    pub fn shifted(&self, by: u32) -> PoseControl {
        PoseControl { track: self.track.shifted(by), ..self.clone() }
    }

    /// How much of each pose there is where the point is at `at`, those with none left out.
    /// They add to 1, or there are none, for a control with no poses.
    pub fn weights(&self, at: [f64; 2]) -> Vec<(usize, f64)> {
        if self.poses.is_empty() {
            return Vec::new();
        }
        let at = self.shape.clamp(at);
        let nearest = || {
            let distance = |pose: &Pose| (pose.at[0] - at[0]).powi(2) + (pose.at[1] - at[1]).powi(2);
            let index = (0..self.poses.len()).min_by(|a, b| distance(&self.poses[*a]).total_cmp(&distance(&self.poses[*b]))).unwrap_or(0);
            vec![(index, 1.0)]
        };
        if !self.blend {
            return nearest();
        }
        match &self.shape {
            ControlShape::Pad => {
                if let Some(index) = self.pose_at(at) {
                    return vec![(index, 1.0)];
                }
                // Each pose by the inverse of its distance squared, so that a pose is all of
                // it on its own place and the nearest count the most.
                let weights: Vec<f64> = self.poses.iter().map(|pose| 1.0 / ((pose.at[0] - at[0]).powi(2) + (pose.at[1] - at[1]).powi(2))).collect();
                let total: f64 = weights.iter().sum();
                weights.into_iter().enumerate().map(|(index, weight)| (index, weight / total)).collect()
            }
            ControlShape::Switch => nearest(),
            ControlShape::Slider { .. } | ControlShape::Grid { .. } => {
                let seams: &[u32] = if let ControlShape::Grid { seams, .. } = &self.shape { seams } else { &[] };
                let [_, high] = self.shape.bounds();
                // The cell the point is in, and how far across it, each way.
                let cell = |at: f64, high: f64| -> (f64, f64) {
                    if high <= 0.0 {
                        return (0.0, 0.0);
                    }
                    let low = at.floor().clamp(0.0, high - 1.0);
                    (low, (at - low).clamp(0.0, 1.0))
                };
                let ((column, mut u), (row, v)) = (cell(at[0], high[0]), cell(at[1], high[1]));
                if seams.contains(&(column as u32)) {
                    u = if u < 0.5 { 0.0 } else { 1.0 };
                }
                let corners = [
                    ([column, row], (1.0 - u) * (1.0 - v)),
                    ([column + 1.0, row], u * (1.0 - v)),
                    ([column, row + 1.0], (1.0 - u) * v),
                    ([column + 1.0, row + 1.0], u * v),
                ];
                let mut weights: Vec<(usize, f64)> = Vec::new();
                for (place, weight) in corners.into_iter().filter(|(_, weight)| *weight > 0.0) {
                    if let Some(index) = self.pose_at(place) {
                        weights.push((index, weight));
                    }
                }
                // Corners with no pose are left out, and the others make up for them.
                let total: f64 = weights.iter().map(|(_, weight)| weight).sum();
                if total <= 0.0 {
                    return nearest();
                }
                weights.into_iter().map(|(index, weight)| (index, weight / total)).collect()
            }
        }
    }

    /// The blend of the held value at `index` where the weights are: a number blended, or the
    /// drawing of the pose there is most of.
    fn blended(&self, index: usize, weights: &[(usize, f64)]) -> Option<Setting> {
        match self.held.get(index)?.base {
            Setting::Number(_) => {
                let sum = weights.iter().map(|(pose, weight)| self.poses[*pose].values[index].number().unwrap_or(0.0) * weight).sum();
                Some(Setting::Number(sum))
            }
            Setting::Drawing { .. } | Setting::Switch { .. } => {
                let (pose, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
                Some(self.poses[*pose].values[index])
            }
        }
    }
}

impl PoseControl {
    /// Its ids and those of what it holds, by the maps from the old to the new, as a shot is
    /// copied: a value of something not copied is let go, and a follow of a control that was
    /// not is undone.
    pub(crate) fn reidentify(
        &mut self,
        controls: &HashMap<PoseControlId, PoseControlId>,
        pegs: &HashMap<PegId, PegId>,
        deformers: &HashMap<DeformerId, DeformerId>,
        layers: &HashMap<LayerId, LayerId>,
        drawings: &HashMap<DrawingId, DrawingId>,
        renamed: &HashMap<u64, u64>,
    ) {
        self.id = controls.get(&self.id).copied().unwrap_or(self.id);
        self.follows = self.follows.and_then(|id| controls.get(&id).copied());
        let moved = |target: Target| match target {
            Target::Peg(peg, value) => pegs.get(&peg).map(|peg| Target::Peg(*peg, value)),
            Target::Deformer(deformer, value) => deformers.get(&deformer).map(|deformer| Target::Deformer(*deformer, value)),
            Target::Drawing(layer) => layers.get(&layer).map(|layer| Target::Drawing(*layer)),
            Target::Switch(node) => renamed.get(&node).map(|node| Target::Switch(*node)),
        };
        let gone: Vec<Target> = self.held.iter().map(|held| held.target).filter(|target| moved(*target).is_none()).collect();
        for target in gone {
            self.let_go(target);
        }
        let drawing = |setting: &mut Setting| {
            if let Setting::Drawing { drawing: Some(id) } = setting {
                *id = drawings.get(id).copied().unwrap_or(*id);
            }
        };
        for held in &mut self.held {
            held.target = moved(held.target).unwrap_or(held.target);
            drawing(&mut held.base);
        }
        for pose in &mut self.poses {
            pose.values.iter_mut().for_each(drawing);
        }
        // A place on a peg that was not copied stays where that peg was, in the scene.
        for place in &mut self.places {
            place.peg = place.peg.and_then(|peg| pegs.get(&peg).copied());
        }
        if let Some(of) = &mut self.drawings {
            of.layer = layers.get(&of.layer).copied().unwrap_or(of.layer);
            of.also.retain_mut(|one| layers.get(&one.layer).map(|layer| one.layer = *layer).is_some());
        }
        if let Some(editing) = &mut self.editing {
            editing.pegs = editing.pegs.drain(..).filter_map(|(peg, transform, animation)| Some((*pegs.get(&peg)?, transform, animation))).collect();
            editing.deformers.retain(|deformer| deformers.contains_key(&deformer.id));
            for deformer in &mut editing.deformers {
                deformer.id = deformers[&deformer.id];
            }
            editing.switches = editing.switches.drain(..).filter_map(|(node, on)| Some((*renamed.get(&node)?, on))).collect();
            editing.exposures = editing.exposures.drain(..).filter_map(|(layer, exposure)| Some((*layers.get(&layer)?, exposure))).collect();
            for (_, exposure) in &mut editing.exposures {
                for (old, new) in drawings {
                    exposure.replace_drawing(*old, *new);
                }
            }
        }
    }
}

impl PoseControl {
    /// Set `new`, a layer that was split off the layer `of`, as it sets that one: shown and
    /// switched with it. `drawings` has the new layer's drawing for each of the old one's.
    pub(crate) fn also_set(&mut self, of: LayerId, new: LayerId, drawings: &HashMap<DrawingId, DrawingId>) {
        let likewise = |setting: Setting| match setting {
            Setting::Drawing { drawing: Some(id) } => Setting::Drawing { drawing: drawings.get(&id).copied() },
            other => other,
        };
        for (theirs, ours) in [(Target::Drawing(of), Target::Drawing(new)), (Target::Switch(of.0), Target::Switch(new.0))] {
            let Some(index) = self.held_index(theirs) else { continue };
            self.held.push(Held { target: ours, base: likewise(self.held[index].base) });
            for pose in &mut self.poses {
                pose.values.push(likewise(pose.values[index]));
            }
        }
        if let Some(steps) = &mut self.drawings
            && steps.layer == of
        {
            steps.also.push(StepsAlong { layer: new, group: steps.group.clone() });
        }
        if let Some(editing) = &mut self.editing {
            if let Some((_, exposure)) = editing.exposures.iter().find(|(layer, _)| *layer == of) {
                let mut exposure = exposure.clone();
                drawings.iter().for_each(|(old, new)| exposure.replace_drawing(*old, *new));
                editing.exposures.push((new, exposure));
            }
            if let Some((_, on)) = editing.switches.iter().find(|(node, _)| *node == of.0) {
                editing.switches.push((new.0, *on));
            }
        }
    }
}

/// What the switches give one node on a frame: for each switch of it they hold, the setting
/// of the last that holds it, with that one's base.
struct Given(Vec<(Target, Setting, Setting)>);

impl Shot {
    pub fn control(&self, id: PoseControlId) -> Option<&PoseControl> {
        self.controls.iter().find(|control| control.id == id).map(|control| &**control)
    }

    pub fn control_mut(&mut self, id: PoseControlId) -> Option<&mut PoseControl> {
        self.controls.iter_mut().find(|control| control.id == id).map(Arc::make_mut)
    }

    /// The control whose point `control` takes: the one it follows, by any chain, or itself.
    pub fn leader<'a>(&'a self, control: &'a PoseControl) -> &'a PoseControl {
        let mut at = control;
        // A chain of follows is no longer than the shot has controls; a loop ends there.
        for _ in 0..self.controls.len() {
            match at.follows.and_then(|id| self.control(id)) {
                Some(followed) if followed.id != control.id => at = followed,
                _ => break,
            }
        }
        at
    }

    /// Where the point of `control` is on `frame`: its own, or that of the control it follows.
    pub fn control_point(&self, control: &PoseControl, frame: u32) -> [f64; 2] {
        self.leader(control).own_point_at(frame)
    }

    /// What the switches give the switch of `node` on `frame`, the later over the earlier.
    fn given(&self, node: u64, frame: u32) -> Given {
        let mut given: Vec<(Target, Setting, Setting)> = Vec::new();
        let switches = self.controls.iter().rev().filter(|control| control.shape == ControlShape::Switch && !control.off && control.editing.is_none());
        for control in switches {
            let target = Target::Switch(node);
            let Some(index) = control.held_index(target) else { continue };
            if control.poses.is_empty() || given.iter().any(|(listed, _, _)| *listed == target) {
                continue;
            }
            let weights = control.weights(self.control_point(control, frame));
            if let Some(set) = control.blended(index, &weights) {
                given.push((target, set, control.held[index].base));
            }
        }
        Given(given)
    }

    /// What `control` puts on the rig with its point at `at`: a value for each it holds, the
    /// blend of its poses there; a drawings control's, the drawing of its group at the stop.
    /// Nothing for a control with no poses.
    pub fn settings_at(&self, control: &PoseControl, at: [f64; 2]) -> Vec<(Target, Setting)> {
        if let Some(of) = &control.drawings {
            let [_, high] = control.shape.bounds();
            let along = if high[0] > 0.0 { control.shape.clamp(at)[0] / high[0] } else { 0.0 };
            let step = |(layer, group): (LayerId, &str)| {
                let drawings = &self.layer(layer)?.group(group)?.drawings;
                let last = drawings.len().checked_sub(1)?;
                let drawing = drawings[((along * last as f64).round() as usize).min(last)];
                Some((Target::Drawing(layer), Setting::Drawing { drawing: Some(drawing) }))
            };
            return of.stepped().filter_map(step).collect();
        }
        if control.poses.is_empty() {
            return Vec::new();
        }
        let weights = control.weights(at);
        control.held.iter().enumerate().filter_map(|(index, held)| Some((held.target, control.blended(index, &weights)?))).collect()
    }

    /// Put the point of the control `id` at `at` on `frame` (POSES.md §4.23.8 step 15), and
    /// with it the point of every control that follows it. A switch is keyed there with `key`
    /// or where it has keys, else set on every frame. Every other control puts the blend of
    /// its poses into the rig's own values, as a peg dragged is set: keyed on `frame` with
    /// `key` or where a value has keys, else on every frame; a drawing in place of the one
    /// held on `frame`, to the end of its hold. Those switched off, or whose poses are being
    /// edited, put nothing. Followed, the point is the leader's.
    pub fn set_control(&mut self, id: PoseControlId, at: [f64; 2], frame: u32, key: bool) {
        let Some(control) = self.control(id) else { return };
        let leader = self.leader(control).id;
        let Some(control) = self.control_mut(leader) else { return };
        let at = control.shape.clamp(at);
        if control.shape == ControlShape::Switch {
            if key || !control.track.is_empty() {
                control.track.set(frame, at);
            } else {
                control.point = at;
            }
        } else {
            control.point = at;
            control.track = Track::default();
        }
        // Each control the point moves, in their order, so that where two hold a value the
        // later is the one it is left at.
        let moved: Vec<PoseControlId> = self
            .controls
            .iter()
            .filter(|control| control.shape != ControlShape::Switch && !control.off && control.editing.is_none() && self.leader(control).id == leader)
            .map(|control| control.id)
            .collect();
        for id in moved {
            let Some(control) = self.control(id) else { continue };
            for (target, setting) in self.settings_at(control, at) {
                match (target, setting) {
                    // A drawing as the Drawing Substitution panel puts one: in place of the one
                    // held here, to the end of its hold (the user's, 2026-12-09).
                    (Target::Drawing(layer), Setting::Drawing { drawing }) => self.substitute(layer, frame, drawing),
                    _ => self.set_own(target, frame, setting, key),
                }
            }
        }
    }

    /// The drawing `layer` shows on `frame`, by its exposure.
    pub fn exposed(&self, layer: &Layer, frame: u32) -> Option<DrawingId> {
        layer.exposure.at(frame)
    }

    /// Whether the node `node` is on, as the shot has it with no control: a layer shown, an
    /// effect switched on, a composite not off. None for another node.
    pub fn node_on(&self, node: u64) -> Option<bool> {
        if self.layer(LayerId(node)).is_some() {
            return Some(!self.hidden.contains(&node));
        }
        if let Some(effect) = self.effects.iter().find(|effect| effect.id.0 == node) {
            return Some(effect.enabled);
        }
        self.composites.iter().find(|composite| composite.id.0 == node).map(|composite| !composite.off)
    }

    fn set_node_on(&mut self, node: u64, on: bool) {
        if self.layer(LayerId(node)).is_some() {
            if on {
                self.hidden.remove(&node);
            } else {
                self.hidden.insert(node);
            }
        } else if let Some(effect) = self.effects.iter_mut().find(|effect| effect.id.0 == node) {
            if effect.enabled != on {
                Arc::make_mut(effect).enabled = on;
            }
        } else if let Some(composite) = self.composites.iter_mut().find(|composite| composite.id.0 == node)
            && composite.off == on
        {
            Arc::make_mut(composite).off = !on;
        }
    }

    /// The shot as it is switched on `frame`: each node a switch control holds the switch of
    /// on or off as the control has it there, where its own switch is the one it took it in at; one
    /// switched otherwise by hand is as it is. The shot itself where no control holds one.
    pub fn switched_at(&self, frame: u32) -> std::borrow::Cow<'_, Shot> {
        let held: Vec<u64> = self
            .controls
            .iter()
            .filter(|control| control.shape == ControlShape::Switch)
            .flat_map(|control| control.held.iter())
            .filter_map(|held| if let Target::Switch(node) = held.target { Some(node) } else { None })
            .collect();
        if held.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut set: Vec<(u64, bool)> = Vec::new();
        for node in held {
            if set.iter().any(|(listed, _)| *listed == node) {
                continue;
            }
            let given = self.given(node, frame);
            let Some((_, to, base)) = given.0.iter().find(|(target, _, _)| *target == Target::Switch(node)) else { continue };
            let (Setting::Switch { on }, Setting::Switch { on: was }, Some(own)) = (*to, *base, self.node_on(node)) else { continue };
            if own == was && own != on {
                set.push((node, on));
            }
        }
        if set.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut switched = self.clone();
        for (node, on) in set {
            switched.set_node_on(node, on);
        }
        std::borrow::Cow::Owned(switched)
    }

    /// Let go of `node`, which is deleted, in every control.
    pub fn controls_forget(&mut self, node: u64) {
        for control in &mut self.controls {
            if control.held.iter().any(|held| held.target.node() == node) {
                Arc::make_mut(control).forget(node);
            }
        }
        for control in &mut self.controls {
            if control.follows.is_some_and(|id| id.0 == node) {
                Arc::make_mut(control).follows = None;
            }
            if control.places.iter().any(|place| place.peg.is_some_and(|peg| peg.0 == node)) {
                for place in &mut Arc::make_mut(control).places {
                    place.peg = place.peg.filter(|peg| peg.0 != node);
                }
            }
        }
    }
}

impl PegValue {
    /// Key its value on `frame` at `value`, the other number of a pair as it is now.
    fn key(self, animation: &mut Animation, frame: u32, value: f64, now: &Transform) {
        match self {
            PegValue::X => animation.position.set(frame, [value, now.position[1]]),
            PegValue::Y => animation.position.set(frame, [now.position[0], value]),
            PegValue::Rotation => animation.rotation.set(frame, value),
            PegValue::ScaleX => animation.scale.set(frame, [value, now.scale[1]]),
            PegValue::ScaleY => animation.scale.set(frame, [now.scale[0], value]),
            PegValue::Skew => animation.skew.set(frame, value),
            PegValue::Depth => animation.depth.set(frame, value),
            PegValue::TiltX => animation.tilt.set(frame, [value, now.tilt[1]]),
            PegValue::TiltY => animation.tilt.set(frame, [now.tilt[0], value]),
        }
    }

    /// Whether the track of its value has keys.
    fn keyed(self, animation: &Animation) -> bool {
        match self {
            PegValue::X | PegValue::Y => !animation.position.is_empty(),
            PegValue::Rotation => !animation.rotation.is_empty(),
            PegValue::ScaleX | PegValue::ScaleY => !animation.scale.is_empty(),
            PegValue::Skew => !animation.skew.is_empty(),
            PegValue::Depth => !animation.depth.is_empty(),
            PegValue::TiltX | PegValue::TiltY => !animation.tilt.is_empty(),
        }
    }
}

impl DeformerValue {
    /// The bone or point it is of, if it is of one.
    pub fn index(self) -> Option<usize> {
        match self {
            DeformerValue::OffsetX | DeformerValue::OffsetY => None,
            DeformerValue::Turn(at)
            | DeformerValue::Stretch(at)
            | DeformerValue::PointX(at)
            | DeformerValue::PointY(at)
            | DeformerValue::IntoX(at)
            | DeformerValue::IntoY(at)
            | DeformerValue::OutX(at)
            | DeformerValue::OutY(at) => Some(at),
        }
    }

    /// The same value of another bone or point.
    pub fn of_index(self, to: usize) -> DeformerValue {
        match self {
            DeformerValue::OffsetX | DeformerValue::OffsetY => self,
            DeformerValue::Turn(_) => DeformerValue::Turn(to),
            DeformerValue::Stretch(_) => DeformerValue::Stretch(to),
            DeformerValue::PointX(_) => DeformerValue::PointX(to),
            DeformerValue::PointY(_) => DeformerValue::PointY(to),
            DeformerValue::IntoX(_) => DeformerValue::IntoX(to),
            DeformerValue::IntoY(_) => DeformerValue::IntoY(to),
            DeformerValue::OutX(_) => DeformerValue::OutX(to),
            DeformerValue::OutY(_) => DeformerValue::OutY(to),
        }
    }

    /// Whether it is a bone's, not a point's or the start's.
    pub fn is_bone(self) -> bool {
        matches!(self, DeformerValue::Turn(_) | DeformerValue::Stretch(_))
    }

    /// Its still value, which it has on every frame where it has no keys.
    fn still(self, deformer: &Deformer) -> Option<f64> {
        let knot = |at: usize| deformer.spine.get(at);
        Some(match self {
            DeformerValue::OffsetX => deformer.offset[0],
            DeformerValue::OffsetY => deformer.offset[1],
            DeformerValue::Turn(bone) => deformer.bones.get(bone)?.turn,
            DeformerValue::Stretch(bone) => deformer.bones.get(bone)?.stretch,
            DeformerValue::PointX(at) => knot(at)?.moved[0],
            DeformerValue::PointY(at) => knot(at)?.moved[1],
            DeformerValue::IntoX(at) => knot(at)?.bent.into[0],
            DeformerValue::IntoY(at) => knot(at)?.bent.into[1],
            DeformerValue::OutX(at) => knot(at)?.bent.out[0],
            DeformerValue::OutY(at) => knot(at)?.bent.out[1],
        })
    }

    /// Set it to `value` on `frame`: as a key where its track has keys or `key` asks for one,
    /// else on every frame.
    fn set(self, deformer: &mut Deformer, frame: u32, value: f64, key: bool) {
        let pair = |track: &mut Track<[f64; 2]>, still: &mut [f64; 2], mut to: [f64; 2], axis: usize| {
            to[axis] = value;
            if key || !track.is_empty() { track.set(frame, to) } else { *still = to }
        };
        let one = |track: &mut Track<f64>, still: &mut f64| {
            if key || !track.is_empty() { track.set(frame, value) } else { *still = value }
        };
        let offset = deformer.offset_at(frame);
        match self {
            DeformerValue::OffsetX => pair(&mut deformer.offsets, &mut deformer.offset, offset, 0),
            DeformerValue::OffsetY => pair(&mut deformer.offsets, &mut deformer.offset, offset, 1),
            DeformerValue::Turn(at) => {
                if let Some(bone) = deformer.bones.get_mut(at) {
                    one(&mut bone.turns, &mut bone.turn);
                }
            }
            DeformerValue::Stretch(at) => {
                if let Some(bone) = deformer.bones.get_mut(at) {
                    one(&mut bone.stretches, &mut bone.stretch);
                }
            }
            DeformerValue::PointX(at) | DeformerValue::PointY(at) => {
                let Some(knot) = deformer.spine.get_mut(at) else { return };
                let now = knot.moved_at(frame);
                pair(&mut knot.moves, &mut knot.moved, now, usize::from(matches!(self, DeformerValue::PointY(_))));
            }
            DeformerValue::IntoX(at) | DeformerValue::IntoY(at) | DeformerValue::OutX(at) | DeformerValue::OutY(at) => {
                let Some(knot) = deformer.spine.get_mut(at) else { return };
                let mut bent = knot.bent_at(frame);
                let axis = usize::from(matches!(self, DeformerValue::IntoY(_) | DeformerValue::OutY(_)));
                if matches!(self, DeformerValue::IntoX(_) | DeformerValue::IntoY(_)) {
                    bent.into[axis] = value;
                } else {
                    bent.out[axis] = value;
                }
                // The two handles are keyed on the same frames.
                if key || !knot.bends_into.is_empty() {
                    knot.bends_into.set(frame, bent.into);
                    knot.bends_out.set(frame, bent.out);
                } else {
                    knot.bent = bent;
                }
            }
        }
    }
}

/// How near two numbers are to be the same value.
const SAME_VALUE: f64 = 1e-9;

impl Setting {
    /// Whether it is another value than `other`.
    pub fn differs(self, other: Setting) -> bool {
        match (self, other) {
            (Setting::Number(a), Setting::Number(b)) => (a - b).abs() > SAME_VALUE,
            (a, b) => a != b,
        }
    }
}

impl Shot {
    /// The value of `target` as it is shown on `frame`, with the controls and drivers: what
    /// the viewport and a render show.
    pub fn shown_value(&self, target: Target, frame: u32) -> Option<Setting> {
        Some(match target {
            Target::Peg(peg, value) => Setting::Number(value.of(&self.pose(self.peg(peg)?, frame))),
            Target::Deformer(deformer, value) => Setting::Number(value.of(&*self.chain(deformer, frame)?, frame)?),
            Target::Drawing(layer) => Setting::Drawing { drawing: self.exposed(self.layer(layer)?, frame) },
            Target::Switch(node) => Setting::Switch { on: self.switched_at(frame).node_on(node)? },
        })
    }

    /// The values of the node `node` that a control can hold: a peg's nine, a deformer's
    /// start, bones and points, a layer's drawing. None for another node.
    pub fn targets_of(&self, node: u64) -> Vec<Target> {
        if let Some(peg) = self.peg(PegId(node)) {
            return PegValue::ALL.iter().map(|value| Target::Peg(peg.id, *value)).collect();
        }
        if let Some(deformer) = self.deformer(DeformerId(node)) {
            return DeformerValue::all_of(deformer).into_iter().map(|value| Target::Deformer(deformer.id, value)).collect();
        }
        if self.layer(LayerId(node)).is_some() {
            return vec![Target::Drawing(LayerId(node)), Target::Switch(node)];
        }
        if self.node_on(node).is_some() {
            return vec![Target::Switch(node)];
        }
        Vec::new()
    }

    /// The rig under `peg`: the peg, every peg under it, the layers they carry and the
    /// deformers on those layers' wires, by their ids. What *Hold Rig* holds.
    pub fn rig_under(&self, peg: PegId) -> Vec<u64> {
        let under = |parent: Option<PegId>| self.ancestors(parent).any(|above| above.id == peg);
        let pegs = self.pegs.iter().filter(|other| other.id == peg || under(other.parent)).map(|other| other.id.0);
        let layers: Vec<&Layer> = self.layers.iter().filter(|layer| under(layer.parent)).map(|layer| &**layer).collect();
        let deformers = layers.iter().flat_map(|layer| self.deformer_stack(layer.deformer)).map(|deformer| deformer.0);
        pegs.chain(layers.iter().map(|layer| layer.id.0)).chain(deformers).collect()
    }

    /// The rig's own value of `target` on `frame`, as its keys or still value make it, with no
    /// control. None where the shot has no such value.
    pub fn own(&self, target: Target, frame: u32) -> Option<Setting> {
        Some(match target {
            Target::Peg(peg, value) => Setting::Number(value.of(&self.peg(peg)?.transform_at(frame))),
            Target::Deformer(deformer, value) => Setting::Number(value.of(self.deformer(deformer)?, frame)?),
            Target::Drawing(layer) => Setting::Drawing { drawing: self.layer(layer)?.exposure.at(frame) },
            Target::Switch(node) => Setting::Switch { on: self.node_on(node)? },
        })
    }

    /// The value of `target` that a control takes it in at: what it is with no keys, its
    /// still value; for a drawing, the one shown on `frame`. While a control's poses are
    /// edited, as the rig was before.
    pub fn base_of(&self, target: Target, frame: u32) -> Option<Setting> {
        let editing = self.controls.iter().find_map(|control| control.editing.as_ref());
        if let Some(editing) = editing {
            let was = match target {
                Target::Peg(peg, value) => editing.pegs.iter().find(|(id, _, _)| *id == peg).map(|(_, still, _)| Setting::Number(value.of(still))),
                Target::Deformer(id, value) => {
                    editing.deformers.iter().find(|deformer| deformer.id == id).and_then(|deformer| value.still(deformer)).map(Setting::Number)
                }
                Target::Drawing(layer) => {
                    editing.exposures.iter().find(|(id, _)| *id == layer).map(|(_, exposure)| Setting::Drawing { drawing: exposure.at(editing.frame) })
                }
                Target::Switch(node) => editing.switches.iter().find(|(id, _)| *id == node).map(|(_, on)| Setting::Switch { on: *on }),
            };
            if was.is_some() {
                return was;
            }
        }
        Some(match target {
            Target::Peg(peg, value) => Setting::Number(value.of(&self.peg(peg)?.transform)),
            Target::Deformer(deformer, value) => Setting::Number(value.still(self.deformer(deformer)?)?),
            Target::Drawing(layer) => Setting::Drawing { drawing: self.layer(layer)?.exposure.at(frame) },
            Target::Switch(node) => Setting::Switch { on: self.node_on(node)? },
        })
    }

    /// Whether the rig's own value of `target` has keys, so that setting it keys it on a
    /// frame. A drawing is set on its frame alone, so it counts as keyed; a switch never is.
    pub fn is_keyed(&self, target: Target) -> bool {
        match target {
            Target::Peg(peg, value) => self.peg(peg).is_some_and(|peg| value.keyed(&peg.animation)),
            Target::Deformer(deformer, value) => self.deformer(deformer).is_some_and(|deformer| {
                let knot = |at: usize| deformer.spine.get(at);
                match value {
                    DeformerValue::OffsetX | DeformerValue::OffsetY => !deformer.offsets.is_empty(),
                    DeformerValue::Turn(at) => deformer.bones.get(at).is_some_and(|bone| !bone.turns.is_empty()),
                    DeformerValue::Stretch(at) => deformer.bones.get(at).is_some_and(|bone| !bone.stretches.is_empty()),
                    DeformerValue::PointX(at) | DeformerValue::PointY(at) => knot(at).is_some_and(|knot| !knot.moves.is_empty()),
                    _ => value.index().and_then(knot).is_some_and(|knot| !knot.bends_into.is_empty()),
                }
            }),
            Target::Drawing(_) => true,
            Target::Switch(_) => false,
        }
    }

    /// Set the rig's own value of `target` on `frame`: as a key where it has keys or `key`
    /// asks for one, else on every frame. A drawing is put on the frame alone.
    pub fn set_own(&mut self, target: Target, frame: u32, setting: Setting, key: bool) {
        match (target, setting) {
            (Target::Peg(peg, value), Setting::Number(number)) => {
                let Some(held) = self.pegs.iter_mut().find(|held| held.id == peg) else { return };
                let held = Arc::make_mut(held);
                if key || value.keyed(&held.animation) {
                    let now = held.transform_at(frame);
                    value.key(&mut held.animation, frame, number, &now);
                } else {
                    *value.of_mut(&mut held.transform) = number;
                }
            }
            (Target::Deformer(deformer, value), Setting::Number(number)) => {
                if let Some(held) = self.deformer_mut(deformer) {
                    value.set(held, frame, number, key);
                }
            }
            (Target::Drawing(layer), Setting::Drawing { drawing }) => {
                if let Some(held) = self.layers.iter_mut().find(|held| held.id == layer)
                    && held.exposure.at(frame) != drawing
                {
                    Arc::make_mut(held).exposure.set(frame, 1, drawing);
                }
            }
            // A node's switch has no keys of its own: it is set on every frame.
            (Target::Switch(node), Setting::Switch { on }) => self.set_node_on(node, on),
            _ => {}
        }
    }

    /// Show `drawing` on `layer` from `frame` in place of the drawing held there, to the end
    /// of its hold ([`Exposure::hold_from`]), as the Drawing Substitution panel does.
    pub fn substitute(&mut self, layer: LayerId, frame: u32, drawing: Option<DrawingId>) {
        let duration = self.duration;
        if let Some(held) = self.layers.iter_mut().find(|held| held.id == layer)
            && held.exposure.at(frame) != drawing
        {
            let length = held.exposure.hold_from(frame, duration);
            Arc::make_mut(held).exposure.set(frame, length, drawing);
        }
    }

    /// A shot of a file before version 69, whose controls posed the rig as it was played,
    /// brought to controls that key it: each key of a control's point (but a switch's) is put
    /// into the rig's values on its frame as the rig was shown there, its own value moved by
    /// the blend less the base, or the pose's drawing where the layer showed the base one. A
    /// control with no keys has its blend put into the rig's still values and drawings. Where
    /// two hold a value, the later in the order counts, as it did. Its point stays where its
    /// first key had it.
    pub fn controls_into_the_rig(&mut self) {
        let mut keyed: Vec<(Target, u32, Setting)> = Vec::new();
        let mut still: Vec<(Target, Setting, Setting)> = Vec::new();
        for control in self.controls.iter().filter(|control| control.shape != ControlShape::Switch && !control.off && control.editing.is_none()) {
            let leader = self.leader(control);
            let frames: Vec<u32> = leader.track.keys().iter().map(|key| key.frame).collect();
            let bases: HashMap<Target, Setting> = control.held.iter().map(|held| (held.target, held.base)).collect();
            if frames.is_empty() {
                for (target, set) in self.settings_at(control, leader.point) {
                    still.retain(|(listed, _, _)| *listed != target);
                    still.extend(bases.get(&target).map(|base| (target, set, *base)));
                }
                continue;
            }
            for frame in frames {
                for (target, set) in self.settings_at(control, leader.own_point_at(frame)) {
                    let (Some(base), Some(own)) = (bases.get(&target), self.own(target, frame)) else { continue };
                    let shown = match (set, *base, own) {
                        (Setting::Number(set), Setting::Number(base), Setting::Number(own)) => Setting::Number(own + set - base),
                        (Setting::Drawing { .. }, base, own) if base == own => set,
                        (Setting::Drawing { .. }, _, _) => continue,
                        _ => set,
                    };
                    keyed.retain(|(listed, at, _)| (*listed, *at) != (target, frame));
                    keyed.push((target, frame, shown));
                }
            }
        }
        for (target, set, base) in still {
            match (target, set, base) {
                // Its own value moved on every frame: where it has keys, those keep it.
                (Target::Peg(..) | Target::Deformer(..), Setting::Number(set), Setting::Number(base)) => {
                    if let Some(Setting::Number(own)) = self.base_of(target, 0) {
                        self.set_own(target, 0, Setting::Number(own + set - base), false);
                    }
                }
                // The pose's drawing wherever the layer showed the base one.
                (Target::Drawing(layer), Setting::Drawing { drawing: Some(set) }, Setting::Drawing { drawing: Some(base) }) => {
                    if let Some(layer) = self.layers.iter_mut().find(|held| held.id == layer) {
                        Arc::make_mut(layer).exposure.replace_drawing(base, set);
                    }
                }
                (Target::Switch(_), set, _) => self.set_own(target, 0, set, false),
                _ => {}
            }
        }
        for (target, frame, set) in keyed {
            self.set_own(target, frame, set, true);
        }
        for control in &mut self.controls {
            if control.shape != ControlShape::Switch && !control.track.is_empty() {
                let control = Arc::make_mut(control);
                control.point = control.track.keys().first().map_or(control.point, |key| key.value);
                control.track = Track::default();
            }
        }
    }

    /// The rig's posing values as they are now, for a control's poses to be edited from
    /// `frame` and put back after.
    pub fn editing_from(&self, frame: u32) -> Editing {
        Editing {
            frame,
            pegs: self.pegs.iter().map(|peg| (peg.id, peg.transform, peg.animation.clone())).collect(),
            deformers: self.deformers.iter().map(|deformer| Deformer::clone(deformer)).collect(),
            exposures: self.layers.iter().map(|layer| (layer.id, layer.exposure.clone())).collect(),
            switches: self.switchable().filter_map(|node| Some((node, self.node_on(node)?))).collect(),
        }
    }

    /// The nodes that have a switch: the layers, the effects and the composites.
    fn switchable(&self) -> impl Iterator<Item = u64> + '_ {
        let layers = self.layers.iter().map(|layer| layer.id.0);
        layers.chain(self.effects.iter().map(|effect| effect.id.0)).chain(self.composites.iter().map(|composite| composite.id.0))
    }

    /// The values that were changed since `editing` was taken: on its frame, every peg's,
    /// deformer's and layer's that is not what it was, each with the base a control would
    /// take it in at.
    pub fn changed_since(&self, editing: &Editing) -> Vec<(Target, Setting)> {
        let frame = editing.frame;
        let mut changed = Vec::new();
        for (id, transform, animation) in &editing.pegs {
            let Some(peg) = self.peg(*id) else { continue };
            let was = Peg { transform: *transform, animation: animation.clone(), ..peg.clone() }.transform_at(frame);
            let now = peg.transform_at(frame);
            for value in PegValue::ALL {
                if (value.of(&was) - value.of(&now)).abs() > SAME_VALUE {
                    changed.push((Target::Peg(*id, value), Setting::Number(value.of(transform))));
                }
            }
        }
        for was in &editing.deformers {
            let Some(now) = self.deformer(was.id) else { continue };
            for value in DeformerValue::all_of(now) {
                if let (Some(before), Some(after)) = (value.of(was, frame), value.of(now, frame))
                    && (before - after).abs() > SAME_VALUE
                {
                    changed.push((Target::Deformer(was.id, value), Setting::Number(value.still(was).unwrap_or(before))));
                }
            }
        }
        for (id, exposure) in &editing.exposures {
            let Some(layer) = self.layer(*id) else { continue };
            if layer.exposure.at(frame) != exposure.at(frame) {
                changed.push((Target::Drawing(*id), Setting::Drawing { drawing: exposure.at(frame) }));
            }
        }
        for (node, on) in &editing.switches {
            if self.node_on(*node).is_some_and(|now| now != *on) {
                changed.push((Target::Switch(*node), Setting::Switch { on: *on }));
            }
        }
        changed
    }

    /// Put the rig's posing values back as `editing` had them: pegs' transforms and keys,
    /// deformers' poses, layers' exposures. What was made since is left as it is.
    pub fn put_back(&mut self, editing: &Editing) {
        for (id, transform, animation) in &editing.pegs {
            if let Some(peg) = self.pegs.iter_mut().find(|peg| peg.id == *id)
                && (peg.transform != *transform || peg.animation != *animation)
            {
                let peg = Arc::make_mut(peg);
                (peg.transform, peg.animation) = (*transform, animation.clone());
            }
        }
        for was in &editing.deformers {
            let Some(now) = self.deformers.iter_mut().find(|now| now.id == was.id) else { continue };
            if **now == *was {
                continue;
            }
            let now = Arc::make_mut(now);
            (now.offset, now.offsets) = (was.offset, was.offsets.clone());
            for (bone, old) in now.bones.iter_mut().zip(&was.bones) {
                (bone.turn, bone.turns, bone.stretch, bone.stretches) = (old.turn, old.turns.clone(), old.stretch, old.stretches.clone());
            }
            for (knot, old) in now.spine.iter_mut().zip(&was.spine) {
                (knot.moved, knot.moves, knot.bent) = (old.moved, old.moves.clone(), old.bent);
                (knot.bends_into, knot.bends_out) = (old.bends_into.clone(), old.bends_out.clone());
            }
        }
        for (id, exposure) in &editing.exposures {
            if let Some(layer) = self.layers.iter_mut().find(|layer| layer.id == *id)
                && layer.exposure != *exposure
            {
                Arc::make_mut(layer).exposure = exposure.clone();
            }
        }
        for (node, on) in &editing.switches {
            self.set_node_on(*node, *on);
        }
    }

    /// The controls' values of `deformer`'s bones (with `bones`) or points after a change to
    /// how many it has: the one at `removed` let go of and those after it one back; or those
    /// from `inserted` one on; and those at `count` or beyond let go of.
    pub fn controls_renumber(&mut self, deformer: DeformerId, bones: bool, removed: Option<usize>, inserted: Option<usize>, count: Option<usize>) {
        let of = |target: &Target| matches!(target, Target::Deformer(id, value) if *id == deformer && value.index().is_some() && value.is_bone() == bones);
        let index = |target: &Target| if let Target::Deformer(_, value) = target { value.index().unwrap_or(0) } else { 0 };
        for control in &mut self.controls {
            if !control.held.iter().any(|held| of(&held.target)) {
                continue;
            }
            let control = Arc::make_mut(control);
            let gone: Vec<Target> = control
                .held
                .iter()
                .map(|held| held.target)
                .filter(|target| of(target) && (Some(index(target)) == removed || count.is_some_and(|count| index(target) >= count)))
                .collect();
            for target in gone {
                control.let_go(target);
            }
            for held in control.held.iter_mut().filter(|held| of(&held.target)) {
                let Target::Deformer(id, value) = held.target else { continue };
                let at = index(&held.target);
                let to = match (removed, inserted) {
                    (Some(removed), _) if at > removed => at - 1,
                    (_, Some(inserted)) if at >= inserted => at + 1,
                    _ => at,
                };
                held.target = Target::Deformer(id, value.of_index(to));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Exposure, Knot, Peg, Project};

    fn peg_of(id: PegId, name: &str) -> Peg {
        Peg {
            id,
            name: name.to_string(),
            parent: None,
            transform: Transform::default(),
            animation: Default::default(),
            template: None,
            follows: None,
            inherit: Default::default(),
            matches: Default::default(),
        }
    }

    /// A shot with one peg, `Head-P`, and a control of `shape` holding its x at 0.
    fn head(shape: ControlShape) -> (Project, PegId, PoseControlId) {
        let mut project = Project::default();
        let (peg, id) = (PegId(project.new_id()), PoseControlId(project.new_id()));
        let mut control = PoseControl::new(id, "HEAD", shape);
        control.hold(Target::Peg(peg, PegValue::X), Setting::Number(0.0));
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.pegs.push(Arc::new(peg_of(peg, "Head-P")));
        shot.controls.push(Arc::new(control));
        (project, peg, id)
    }

    fn x(project: &Project, peg: PegId, frame: u32) -> f64 {
        let shot = &project.shots[0];
        shot.pose(shot.peg(peg).unwrap(), frame).position[0]
    }

    fn control(project: &mut Project, id: PoseControlId) -> &mut PoseControl {
        Arc::make_mut(&mut project.shots[0]).control_mut(id).unwrap()
    }

    /// Put the control's point at `at` on frame 0, unkeyed.
    fn put(project: &mut Project, id: PoseControlId, at: [f64; 2]) {
        Arc::make_mut(&mut project.shots[0]).set_control(id, at, 0, false);
    }

    #[test]
    fn a_place_on_the_drawn_control_is_the_point_it_stands_for() {
        let shapes = [
            ControlShape::Slider { stops: 5, across: true },
            ControlShape::Slider { stops: 3, across: false },
            ControlShape::Grid { columns: 4, rows: 3, seams: vec![] },
            ControlShape::Pad,
        ];
        for shape in shapes {
            let [_, high] = shape.bounds();
            let at = [high[0] * 0.3, high[1] * 0.6];
            let back = shape.from_local(shape.local(at, 120.0), 120.0);
            assert!((back[0] - at[0]).abs() < 1e-9 && (back[1] - at[1]).abs() < 1e-9, "{shape:?}: {back:?}");
        }
        // Up from the bottom, and a grid's first row at the top.
        assert_eq!(ControlShape::Slider { stops: 3, across: false }.local([0.0, 0.0], 100.0), [0.0, 50.0]);
        assert_eq!(ControlShape::Grid { columns: 3, rows: 3, seams: vec![] }.local([0.0, 0.0], 100.0), [-50.0, -50.0]);
    }

    #[test]
    fn a_switch_steps_on_its_keys_and_an_effect_switched_by_hand_stays_so() {
        let mut project = Project::default();
        let (effect, id) = (crate::EffectId(project.new_id()), PoseControlId(project.new_id()));
        let shot = Arc::make_mut(&mut project.shots[0]);
        let mut glow = crate::Effect::new(effect, "Glow", &crate::effect_kinds()[0]);
        glow.enabled = true;
        shot.effects.push(Arc::new(glow));
        let mut switch = PoseControl::new(id, "SHADOW", ControlShape::Switch);
        switch.hold(Target::Switch(effect.0), Setting::Switch { on: true });
        assert_eq!(switch.poses.iter().map(|pose| pose.values[0]).collect::<Vec<_>>(), [Setting::Switch { on: false }, Setting::Switch { on: true }]);
        switch.track.set(0, [1.0, 0.0]);
        switch.track.set(10, [0.0, 0.0]);
        shot.controls.push(Arc::new(switch));
        let on = |project: &Project, frame: u32| project.shots[0].switched_at(frame).node_on(effect.0).unwrap();
        assert_eq!((on(&project, 0), on(&project, 9), on(&project, 10), on(&project, 30)), (true, true, false, false), "it steps on its key");
        // Switched off by hand, it is off whatever the control says.
        Arc::make_mut(&mut Arc::make_mut(&mut project.shots[0]).effects[0]).enabled = false;
        assert!(!on(&project, 0));
    }

    #[test]
    fn a_drawings_control_steps_through_its_group() {
        let mut project = Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        let layer = Arc::make_mut(&mut shot.layers[0]);
        let drawings = [DrawingId(801), DrawingId(802), DrawingId(803)];
        layer.exposure = Exposure::default();
        layer.exposure.set(0, 10, Some(drawings[0]));
        layer.exposure.set(10, 5, Some(drawings[1]));
        layer.groups.push(crate::DrawingGroup { name: "happy".into(), drawings: drawings.to_vec() });
        let layer = layer.id;
        let mut mouth = PoseControl::new(PoseControlId(804), "MOUTH happy", ControlShape::Slider { stops: 3, across: true });
        mouth.hold(Target::Drawing(layer), Setting::Drawing { drawing: Some(drawings[0]) });
        mouth.drawings = Some(DrawingsOf { layer, group: "happy".into(), also: Vec::new() });
        let id = mouth.id;
        shot.controls.push(Arc::new(mouth));
        put(&mut project, id, [2.0, 0.0]);
        let shown = |project: &Project, frame: u32| project.shots[0].exposed(project.shots[0].layer(layer).unwrap(), frame);
        // In place of the drawing held there, to the end of its hold, as the Drawing
        // Substitution panel puts one (the user's, 2026-12-09); the next drawing stays.
        let frames = [0, 9, 10, 14, 15].map(|frame| shown(&project, frame));
        assert_eq!(frames, [Some(drawings[2]), Some(drawings[2]), Some(drawings[1]), Some(drawings[1]), None]);
        // Put on frame 12, in the second hold: from there to its end.
        Arc::make_mut(&mut project.shots[0]).set_control(id, [0.0, 0.0], 12, false);
        let frames = [9, 11, 12, 14, 15].map(|frame| shown(&project, frame));
        assert_eq!(frames, [Some(drawings[2]), Some(drawings[1]), Some(drawings[0]), Some(drawings[0]), None]);
        // The group grown: the slider's ends stay its first and last drawing.
        let shot = Arc::make_mut(&mut project.shots[0]);
        Arc::make_mut(&mut shot.layers[0]).groups[0].drawings.push(DrawingId(805));
        put(&mut project, id, [2.0, 0.0]);
        assert_eq!(shown(&project, 0), Some(DrawingId(805)));
    }

    #[test]
    fn a_slider_blends_the_poses_either_side() {
        let (mut project, peg, id) = head(ControlShape::Slider { stops: 3, across: false });
        assert_eq!(x(&project, peg, 0), 0.0, "with no poses the rig is its own");
        for (stop, value) in [(0.0, 0.0), (1.0, 100.0), (2.0, 300.0)] {
            control(&mut project, id).store([stop, 0.0], vec![Setting::Number(value)]);
        }
        for (at, want) in [(0.0, 0.0), (0.5, 50.0), (1.5, 200.0), (2.0, 300.0), (9.0, 300.0)] {
            put(&mut project, id, [at, 0.0]);
            assert!((x(&project, peg, 0) - want).abs() < 1e-9, "at {at}: {}", x(&project, peg, 0));
        }
        // Not blending, it shows the nearest pose whole.
        control(&mut project, id).blend = false;
        put(&mut project, id, [1.4, 0.0]);
        assert_eq!(x(&project, peg, 0), 100.0);
    }

    #[test]
    fn a_point_put_with_a_key_keys_the_rig_not_the_control() {
        let (mut project, peg, id) = head(ControlShape::Slider { stops: 3, across: false });
        for (stop, value) in [(0.0, 0.0), (1.0, 100.0), (2.0, 0.0)] {
            control(&mut project, id).store([stop, 0.0], vec![Setting::Number(value)]);
        }
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.set_control(id, [0.0, 0.0], 0, true);
        shot.set_control(id, [2.0, 0.0], 10, true);
        // From 0 to 0 by the rig's own keys: the in-between does not go through the middle pose.
        assert_eq!((x(&project, peg, 0), x(&project, peg, 5), x(&project, peg, 10)), (0.0, 0.0, 0.0));
        assert!(project.shots[0].control(id).unwrap().track.is_empty());
        assert_eq!(project.shots[0].peg(peg).unwrap().animation.position.keys().len(), 2);
    }

    #[test]
    fn a_grid_blends_the_four_round_the_point_and_cuts_at_a_seam() {
        let (mut project, peg, id) = head(ControlShape::Grid { columns: 3, rows: 2, seams: vec![] });
        for (at, value) in [([0.0, 0.0], 0.0), ([1.0, 0.0], 100.0), ([0.0, 1.0], 20.0), ([1.0, 1.0], 120.0), ([2.0, 0.0], 500.0)] {
            control(&mut project, id).store(at, vec![Setting::Number(value)]);
        }
        put(&mut project, id, [0.5, 0.5]);
        assert!((x(&project, peg, 0) - 60.0).abs() < 1e-9);
        // [2, 1] has no pose: the three others make up for it.
        put(&mut project, id, [1.5, 1.0]);
        assert_eq!(x(&project, peg, 0), 120.0);
        put(&mut project, id, [1.4, 0.0]);
        assert!((x(&project, peg, 0) - 260.0).abs() < 1e-9, "{}", x(&project, peg, 0));
        // A seam at column 1: no blend to column 2, a change half way.
        control(&mut project, id).shape = ControlShape::Grid { columns: 3, rows: 2, seams: vec![1] };
        put(&mut project, id, [1.4, 0.0]);
        assert_eq!(x(&project, peg, 0), 100.0);
        put(&mut project, id, [1.6, 0.0]);
        assert_eq!(x(&project, peg, 0), 500.0);
    }

    #[test]
    fn a_pad_is_each_pose_on_its_place_and_between_them_elsewhere() {
        let (mut project, peg, id) = head(ControlShape::Pad);
        for (at, value) in [([0.0, 0.0], 0.0), ([1.0, 0.0], 100.0), ([0.5, 1.0], 50.0)] {
            control(&mut project, id).store(at, vec![Setting::Number(value)]);
        }
        put(&mut project, id, [1.0, 0.0]);
        assert_eq!(x(&project, peg, 0), 100.0);
        put(&mut project, id, [0.2, 0.1]);
        let near = x(&project, peg, 0);
        assert!(near > 0.0 && near < 50.0, "{near}");
    }

    #[test]
    fn an_old_control_keyed_is_put_into_the_rig_keys() {
        let (mut project, peg, id) = head(ControlShape::Slider { stops: 2, across: false });
        control(&mut project, id).store([0.0, 0.0], vec![Setting::Number(10.0)]);
        control(&mut project, id).store([1.0, 0.0], vec![Setting::Number(20.0)]);
        let held = control(&mut project, id);
        held.track.set(0, [0.0, 0.0]);
        held.track.set(10, [1.0, 0.0]);
        // A hand key of 5 on frame 10 was added to what the control gave there.
        Arc::make_mut(Arc::make_mut(&mut project.shots[0]).pegs.last_mut().unwrap()).animation.position.set(10, [5.0, 0.0]);
        Arc::make_mut(&mut project.shots[0]).controls_into_the_rig();
        let keys: Vec<(u32, f64)> = project.shots[0].peg(peg).unwrap().animation.position.keys().iter().map(|key| (key.frame, key.value[0])).collect();
        assert_eq!(keys, [(0, 15.0), (10, 25.0)], "the rig as it was shown on the control's keys");
        let control = project.shots[0].control(id).unwrap();
        assert!(control.track.is_empty() && control.point == [0.0, 0.0]);
    }

    #[test]
    fn a_follower_takes_the_point_of_the_control_it_follows() {
        let (mut project, peg, id) = head(ControlShape::Slider { stops: 2, across: false });
        let (shirt, collar) = (PoseControlId(project.new_id()), PegId(project.new_id()));
        let mut follower = PoseControl::new(shirt, "SHIRT", ControlShape::Slider { stops: 2, across: false });
        let _ = peg;
        follower.hold(Target::Peg(collar, PegValue::Rotation), Setting::Number(0.0));
        follower.store([0.0, 0.0], vec![Setting::Number(0.0)]);
        follower.store([1.0, 0.0], vec![Setting::Number(30.0)]);
        follower.follows = Some(id);
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.pegs.push(Arc::new(peg_of(collar, "Collar-P")));
        shot.controls.push(Arc::new(follower));
        put(&mut project, id, [1.0, 0.0]);
        let shot = &project.shots[0];
        assert_eq!(shot.pose(shot.peg(collar).unwrap(), 0).rotation, 30.0);
    }

    #[test]
    fn a_control_poses_a_curve() {
        let mut project = Project::default();
        let id = DeformerId(project.new_id());
        let mut curve = Deformer::curve(id, "Brow", &[[0.0, 0.0], [10.0, 0.0]]);
        curve.spine[1] = Knot { moved: [0.0, 2.0], ..curve.spine[1].clone() };
        let mut brow = PoseControl::new(PoseControlId(project.new_id()), "BROW", ControlShape::Slider { stops: 2, across: false });
        brow.hold(Target::Deformer(id, DeformerValue::PointY(1)), Setting::Number(0.0));
        brow.store([0.0, 0.0], vec![Setting::Number(0.0)]);
        brow.store([1.0, 0.0], vec![Setting::Number(-8.0)]);
        let brow_id = brow.id;
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.deformers.push(Arc::new(curve));
        shot.controls.push(Arc::new(brow));
        put(&mut project, brow_id, [1.0, 0.0]);
        let posed = project.shots[0].chain(id, 0).unwrap();
        assert_eq!(posed.spine[1].moved_at(0), [0.0, -8.0], "the pose's -8 put in place of its own 2");
    }

    #[test]
    fn a_control_goes_with_its_rig_into_a_copy_and_a_template() {
        let (mut project, peg, id) = head(ControlShape::Slider { stops: 2, across: false });
        control(&mut project, id).store([1.0, 0.0], vec![Setting::Number(40.0)]);
        put(&mut project, id, [1.0, 0.0]);
        let json = serde_json::to_string(&project.shots[0]).unwrap();
        let back: Shot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.controls, project.shots[0].controls);
        let shot = project.shots[0].id;
        let copied = project.duplicate_shot(shot, "Copy").unwrap();
        let (made, moved) = (&copied.controls[0], copied.pegs.iter().find(|peg| peg.name == "Head-P").unwrap());
        assert_ne!((made.id, moved.id), (id, peg));
        assert_eq!(made.held[0].target, Target::Peg(moved.id, PegValue::X));
        assert_eq!(copied.pose(moved, 0).position[0], 40.0);
        let template = project.template(shot, &[crate::Part::Peg(peg)], "Head").unwrap();
        assert_eq!(template.shots[0].controls.len(), 1);
        let placed = project.place_template(shot, &template, "Head", None).unwrap();
        assert_eq!(placed.controls.len(), 1);
        let shot = &project.shots[0];
        let placed = shot.control(placed.controls[0]).unwrap();
        let Target::Peg(on, _) = placed.held[0].target else { panic!() };
        assert_ne!(on, peg, "the placed control holds the placed peg");
        assert_eq!(shot.pose(shot.peg(on).unwrap(), 0).position[0], 40.0);
    }
}
