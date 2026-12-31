//! The function curve editor: values of pegs, numbers of effect nodes, and values of poses of
//! bones or of curves' points, over the frames of the shot, as curves. The list beside the
//! plot has each node it is handed, the ones picked, with its values under it: a click shows
//! one, a click with Cmd or Shift shows it with the others, of the same node or of another.
//! Each shown curve has a colour of its own, and all are edited where they are drawn; laid
//! over each other on one scale, or with *Normalize* each from its least to its most. A pose
//! eases as a whole: a handle shaped on one of its values shapes all of them on that frame. Its
//! keyframes are squares; dragging one up or down changes the value there. Beside each
//! keyframe are the handles of the way to the next and from the last: dragging one shapes how
//! the value gets from key to key, slow or fast at the key, and for how much of the way.
//!
//! A way timed by a chart (the timeline's breakdown lines) has no handles: its in-betweens are
//! points on the curve, in the breakdowns' colour, dragged up or down to say how far along
//! the way the value is on their frames; the others follow by halves or thirds, as the
//! timeline's Breakdown menu has it.
//!
//! A position is a place on a path, shaped in the viewport. Its curve here is how far along
//! the path the peg has come, so its handles are the same slow in and slow out, and its
//! keyframes are moved in the viewport and the timeline, not here.

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{Channel, Deformer, Effect, Interp, ParamKind, Peg, Slope, Track, Transform};
use serde_json::json;

use crate::theme::{self, Theme};
use crate::timeline::Action;
use crate::viewport::{scrolled, wheeled};

/// What is plotted: a value that has a curve of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Curve {
    /// How far along its path the peg has come.
    #[default]
    Position,
    Rotation,
    ScaleX,
    ScaleY,
    Skew,
    Depth,
}

impl Curve {
    pub const ALL: [Curve; 6] = [Curve::Position, Curve::Rotation, Curve::ScaleX, Curve::ScaleY, Curve::Skew, Curve::Depth];

    fn title(self) -> &'static str {
        match self {
            Curve::Position => "Along the Path",
            Curve::Rotation => "Rotation",
            Curve::ScaleX => "Scale Across",
            Curve::ScaleY => "Scale Up",
            Curve::Skew => "Skew",
            Curve::Depth => "Depth",
        }
    }

    /// The track its keyframes are on. The two scales share theirs.
    pub fn channel(self) -> Channel {
        match self {
            Curve::Position => Channel::Position,
            Curve::Rotation => Channel::Rotation,
            Curve::ScaleX | Curve::ScaleY => Channel::Scale,
            Curve::Skew => Channel::Skew,
            Curve::Depth => Channel::Depth,
        }
    }

    /// The value on every frame of a shot of `frames` frames.
    fn samples(self, peg: &Peg, frames: u32) -> Vec<f64> {
        self.samples_of((0..frames).map(|frame| peg.transform_at(frame)))
    }

    /// The value of each of `poses`, a frame's each.
    fn samples_of(self, poses: impl Iterator<Item = iskra_model::Transform>) -> Vec<f64> {
        match self {
            Curve::Rotation => poses.map(|pose| pose.rotation).collect(),
            Curve::ScaleX => poses.map(|pose| pose.scale[0]).collect(),
            Curve::ScaleY => poses.map(|pose| pose.scale[1]).collect(),
            Curve::Skew => poses.map(|pose| pose.skew).collect(),
            Curve::Depth => poses.map(|pose| pose.depth).collect(),
            // The way come so far, a frame's step at a time.
            Curve::Position => {
                let places: Vec<[f64; 2]> = poses.map(|pose| pose.position).collect();
                let steps = places.windows(2).map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]));
                std::iter::once(0.0)
                    .chain(steps.scan(0.0, |sum, step| {
                        *sum += step;
                        Some(*sum)
                    }))
                    .collect()
            }
        }
    }
}

/// The most frames that are plotted.
const MAX_FRAMES: u32 = 5000;
/// The width of the list of values beside the plot.
const LIST_WIDTH: f32 = 118.0;
/// The room left above and below the curve, for handles that reach past it.
const MARGIN: f32 = 22.0;
/// How near the pointer has to be to a keyframe or a handle to take it, in points.
const REACH: f32 = 7.0;
/// How much a notch of a mouse wheel zooms, as in the viewport.
const WHEEL_ZOOM: f64 = 1.2;
/// The fewest frames a zoom in shows across.
const FEWEST_FRAMES: f64 = 2.0;

/// The part of the plot that is zoomed into, for what is plotted: the frames from the left
/// edge to the right, and the values from the bottom of the curve's room to the top. Without
/// one, the plot is fitted: the whole shot across, and all the curve's values up and down.
#[derive(Clone, Debug, PartialEq)]
struct View {
    of: String,
    frames: (f64, f64),
    values: (f64, f64),
}

impl View {
    /// Zoomed by `by` (more than 1 is in) about the frame and the value under the pointer,
    /// across and up and down as `across` and `up` say.
    fn zoom(&mut self, at: (f64, f64), by: f64, across: bool, up: bool, most_frames: f64) {
        let about = |(low, high): (f64, f64), at: f64, fewest: f64, most: f64| {
            let span = ((high - low) / by).clamp(fewest, most);
            let part = if high - low > 0.0 { (at - low) / (high - low) } else { 0.5 };
            (at - part * span, at - part * span + span)
        };
        if across {
            self.frames = about(self.frames, at.0, FEWEST_FRAMES, most_frames);
        }
        if up {
            let span = (self.values.1 - self.values.0).abs().max(1e-9);
            self.values = about(self.values, at.1, span.min(1.0) * 1e-3, span * 1e3);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A keyframe's square: its value.
    Value,
    /// A handle: the slope out of the keyframe, or into it.
    Slope { out: bool },
    /// A point of the chart of the way from the keyframe: which in-between.
    Chart { line: usize },
}

/// A value of a pose of bones that is plotted: how far the chain's start is moved from its
/// rest, each way, and of the bone at a place how far it is turned and how long it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    MoveX,
    MoveY,
    Turn(usize),
    Length(usize),
    /// Where a point of a curve or an envelope is, across and down, in the layer's own space.
    PointX(usize),
    PointY(usize),
}

impl Pose {
    fn title(self) -> String {
        match self {
            Pose::MoveX => "Move X".to_string(),
            Pose::MoveY => "Move Y".to_string(),
            Pose::Turn(bone) => format!("Bone {} turn", bone + 1),
            Pose::Length(bone) => format!("Bone {} length", bone + 1),
            Pose::PointX(knot) => format!("Point {} across", knot + 1),
            Pose::PointY(knot) => format!("Point {} down", knot + 1),
        }
    }
}

/// What a curve is of: a value of a peg, a number of an effect node (plan §8.3), or a value
/// of a pose of bones. The plot is the same for all; this says how each is read, changed,
/// and set in the project.
#[derive(Clone, PartialEq)]
enum Subject {
    Peg(Box<Peg>, Curve),
    Effect(Effect, &'static str),
    Bones(Box<Deformer>, Pose),
}

/// The keys of one value of a pose, each with its frame and how it eases.
fn pose_keys(bones: &Deformer, pose: Pose) -> Vec<(u32, Interp, Interp)> {
    let of = |keys: Vec<(u32, Interp, Interp)>| keys;
    match pose {
        Pose::MoveX | Pose::MoveY => of(bones.offsets.keys().iter().map(|key| (key.frame, key.into, key.out)).collect()),
        Pose::Turn(bone) => of(bones.bones.get(bone).into_iter().flat_map(|bone| bone.turns.keys()).map(|key| (key.frame, key.into, key.out)).collect()),
        Pose::Length(bone) => of(bones.bones.get(bone).into_iter().flat_map(|bone| bone.stretches.keys()).map(|key| (key.frame, key.into, key.out)).collect()),
        Pose::PointX(knot) | Pose::PointY(knot) => {
            of(bones.spine.get(knot).into_iter().flat_map(|knot| knot.moves.keys()).map(|key| (key.frame, key.into, key.out)).collect())
        }
    }
}

/// One value of a pose on a frame.
fn pose_value(bones: &Deformer, pose: Pose, frame: u32) -> f64 {
    match pose {
        Pose::MoveX => bones.offset_at(frame)[0],
        Pose::MoveY => bones.offset_at(frame)[1],
        Pose::Turn(bone) => bones.bones.get(bone).map_or(0.0, |bone| bone.turn_at(frame)),
        Pose::Length(bone) => bones.bones.get(bone).map_or(1.0, |bone| bone.stretch_at(frame)),
        Pose::PointX(knot) => bones.joints(Some(frame)).get(knot).map_or(0.0, |at| at.x),
        Pose::PointY(knot) => bones.joints(Some(frame)).get(knot).map_or(0.0, |at| at.y),
    }
}

impl Subject {
    /// What is plotted, as a zoom into it is kept for: another value or node starts fitted.
    fn name(&self) -> String {
        match self {
            Subject::Peg(peg, curve) => format!("peg {} {curve:?}", peg.id.0),
            Subject::Effect(effect, param) => format!("effect {} {param}", effect.id.0),
            Subject::Bones(bones, pose) => format!("bones {} {pose:?}", bones.id.0),
        }
    }

    /// The value on every frame of a shot of `frames` frames.
    fn samples(&self, frames: u32) -> Vec<f64> {
        match self {
            Subject::Peg(peg, curve) => curve.samples(peg, frames),
            Subject::Effect(effect, param) => (0..frames).map(|frame| effect.number(param, frame)).collect(),
            Subject::Bones(bones, pose) => (0..frames).map(|frame| pose_value(bones, *pose, frame)).collect(),
        }
    }

    /// The frames that have a keyframe of it, in their order.
    fn key_frames(&self) -> Vec<u32> {
        match self {
            Subject::Peg(peg, curve) => peg.animation.frames(Some(curve.channel())).into_iter().collect(),
            Subject::Effect(effect, param) => effect.key_frames(Some(param)).into_iter().collect(),
            Subject::Bones(bones, pose) => pose_keys(bones, *pose).into_iter().map(|(frame, ..)| frame).collect(),
        }
    }

    /// How its keyframe on `frame` eases, in and out.
    fn interp(&self, frame: u32) -> Option<(Interp, Interp)> {
        match self {
            Subject::Peg(peg, curve) => peg.animation.interp_of(frame, Some(curve.channel())),
            Subject::Effect(effect, param) => effect.interp(frame, Some(param)),
            Subject::Bones(bones, pose) => pose_keys(bones, *pose).into_iter().find(|(at, ..)| *at == frame).map(|(_, into, out)| (into, out)),
        }
    }

    /// Whether a keyframe's value is changed here. A place is moved on its path, in the
    /// viewport; here its keyframes only show.
    fn valued(&self) -> bool {
        !matches!(self, Subject::Peg(_, Curve::Position))
    }

    /// Give the keyframe on `frame` a new value.
    fn set_value(&mut self, frame: u32, value: f64) {
        match self {
            Subject::Peg(peg, curve) => set_value(peg, *curve, frame, value),
            Subject::Effect(effect, param) => {
                // Held to the parameter's range, as the engine will hold it.
                let within = match effect.described().and_then(|kind| kind.param(param)).map(|spec| spec.kind) {
                    Some(ParamKind::Number { min, max, .. }) => value.clamp(min, max),
                    _ => value,
                };
                if let Some(held) = effect.param_mut(param) {
                    held.keys.set(frame, within);
                }
            }
            Subject::Bones(bones, pose) => match *pose {
                Pose::MoveX | Pose::MoveY => {
                    let mut moved = bones.offset_at(frame);
                    moved[usize::from(*pose == Pose::MoveY)] = value;
                    bones.offsets.set(frame, moved);
                }
                Pose::Turn(bone) => bones.bones.get_mut(bone).into_iter().for_each(|bone| bone.turns.set(frame, value)),
                // A bone is never of no length.
                Pose::Length(bone) => bones.bones.get_mut(bone).into_iter().for_each(|bone| bone.stretches.set(frame, value.max(0.01))),
                Pose::PointX(knot) | Pose::PointY(knot) => {
                    if let Some(at) = bones.joints(Some(frame)).get(knot).copied() {
                        let to = if matches!(pose, Pose::PointX(_)) { [value, at.y] } else { [at.x, value] };
                        bones.pose_knot(knot, frame, to);
                    }
                }
            },
        }
    }

    /// Set how the keyframe on `frame` eases; a side that is `None` stays as it is.
    fn set_interp(&mut self, frame: u32, into: Option<Interp>, out: Option<Interp>) {
        match self {
            Subject::Peg(peg, curve) => peg.animation.set_interp(frame, Some(curve.channel()), into, out),
            Subject::Effect(effect, param) => {
                if let Some(key) = effect.params.get_mut(*param).and_then(|held| held.keys.key_mut(frame)) {
                    (key.into, key.out) = (into.unwrap_or(key.into), out.unwrap_or(key.out));
                }
            }
            // A pose eases as a whole, all of its values on the frame together.
            Subject::Bones(bones, _) => bones.set_interp(frame, into, out),
        }
    }

    /// The command that gives the project the value this has on `frame`.
    fn value_command(&self, frame: u32) -> (&'static str, serde_json::Value) {
        match self {
            Subject::Peg(peg, curve) => {
                let (mut params, now) = (json!({ "peg": peg.id.0, "frame": frame }), peg.transform_at(frame));
                match curve {
                    Curve::Rotation => params["rotation"] = json!(now.rotation),
                    Curve::ScaleX | Curve::ScaleY => params["scale"] = json!(now.scale),
                    Curve::Skew => params["skew"] = json!(now.skew),
                    Curve::Depth => params["depth"] = json!(now.depth),
                    Curve::Position => {}
                }
                ("peg.setTransform", params)
            }
            Subject::Effect(effect, param) => {
                ("effect.set", json!({ "effect": effect.id.0, "param": param, "value": effect.number(param, frame), "frame": frame }))
            }
            Subject::Bones(bones, pose) => {
                let mut params = json!({ "deformer": bones.id.0, "frame": frame });
                match *pose {
                    Pose::MoveX | Pose::MoveY => params["offset"] = json!(bones.offset_at(frame)),
                    Pose::Turn(bone) => (params["bone"], params["turn"]) = (json!(bone), json!(pose_value(bones, *pose, frame))),
                    Pose::Length(bone) => (params["bone"], params["stretch"]) = (json!(bone), json!(pose_value(bones, *pose, frame))),
                    Pose::PointX(knot) | Pose::PointY(knot) => {
                        let at = bones.joints(Some(frame)).get(knot).map_or([0.0; 2], |at| [at.x, at.y]);
                        (params["knot"], params["to"]) = (json!(knot), json!(at));
                    }
                }
                ("deformer.setPose", params)
            }
        }
    }

    /// The command that gives the project the ease this has on one side of `frame`.
    fn ease_command(&self, frame: u32, out: bool) -> (&'static str, serde_json::Value) {
        let side = self.interp(frame).map(|(into, leaving)| if out { leaving } else { into });
        let (id, mut params) = match self {
            Subject::Peg(peg, curve) => ("peg.setEase", json!({ "peg": peg.id.0, "frame": frame, "channel": curve.channel() })),
            Subject::Effect(effect, param) => ("effect.setEase", json!({ "effect": effect.id.0, "frame": frame, "param": param })),
            Subject::Bones(bones, _) => ("deformer.setEase", json!({ "deformer": bones.id.0, "frame": frame })),
        };
        params[if out { "out" } else { "into" }] = json!(side);
        (id, params)
    }

    /// The value's track: of a number, or of a pair, as `one` or `two` reads it.
    fn track<R>(&self, one: impl FnOnce(&Track<f64>) -> R, two: impl FnOnce(&Track<[f64; 2]>) -> R) -> Option<R> {
        Some(match self {
            Subject::Peg(peg, curve) => match curve.channel() {
                Channel::Position => two(&peg.animation.position),
                Channel::Rotation => one(&peg.animation.rotation),
                Channel::Scale => two(&peg.animation.scale),
                Channel::Skew => one(&peg.animation.skew),
                Channel::Depth => one(&peg.animation.depth),
                Channel::Tilt => two(&peg.animation.tilt),
            },
            Subject::Effect(effect, param) => one(&effect.params.get(*param)?.keys),
            Subject::Bones(bones, pose) => match *pose {
                Pose::MoveX | Pose::MoveY => two(&bones.offsets),
                Pose::Turn(bone) => one(&bones.bones.get(bone)?.turns),
                Pose::Length(bone) => one(&bones.bones.get(bone)?.stretches),
                Pose::PointX(knot) | Pose::PointY(knot) => two(&bones.spine.get(knot)?.moves),
            },
        })
    }

    /// [`Subject::track`], to be changed.
    fn track_mut<R>(&mut self, one: impl FnOnce(&mut Track<f64>) -> R, two: impl FnOnce(&mut Track<[f64; 2]>) -> R) -> Option<R> {
        Some(match self {
            Subject::Peg(peg, curve) => match curve.channel() {
                Channel::Position => two(&mut peg.animation.position),
                Channel::Rotation => one(&mut peg.animation.rotation),
                Channel::Scale => two(&mut peg.animation.scale),
                Channel::Skew => one(&mut peg.animation.skew),
                Channel::Depth => one(&mut peg.animation.depth),
                Channel::Tilt => two(&mut peg.animation.tilt),
            },
            Subject::Effect(effect, param) => one(&mut effect.params.get_mut(*param)?.keys),
            Subject::Bones(bones, pose) => match *pose {
                Pose::MoveX | Pose::MoveY => two(&mut bones.offsets),
                Pose::Turn(bone) => one(&mut bones.bones.get_mut(bone)?.turns),
                Pose::Length(bone) => one(&mut bones.bones.get_mut(bone)?.stretches),
                Pose::PointX(knot) | Pose::PointY(knot) => two(&mut bones.spine.get_mut(knot)?.moves),
            },
        })
    }

    /// How the way from its keyframe on `from` is spaced, where a chart times it.
    fn chart(&self, from: u32) -> Option<Vec<f64>> {
        let charted = |chart: bool, spacing: Option<Vec<f64>>| spacing.filter(|_| chart);
        self.track(
            |track| charted(track.key(from).is_some_and(|key| !key.chart.is_empty()), track.spacing(from)),
            |track| charted(track.key(from).is_some_and(|key| !key.chart.is_empty()), track.spacing(from)),
        )
        .flatten()
    }

    fn set_chart(&mut self, from: u32, spacing: &[f64]) {
        self.track_mut(|track| track.set_chart(from, spacing), |track| track.set_chart(from, spacing));
    }

    /// The command that gives the project the chart this has of the way from `from` to `to`.
    fn chart_command(&self, from: u32, to: u32) -> (&'static str, serde_json::Value) {
        let (owner, value) = match self {
            Subject::Peg(peg, curve) => (json!({ "peg": peg.id.0 }), format!("{:?}", curve.channel()).to_lowercase()),
            Subject::Effect(effect, param) => (json!({ "effect": effect.id.0 }), param.to_string()),
            Subject::Bones(bones, pose) => (
                json!({ "deformer": bones.id.0 }),
                match *pose {
                    Pose::MoveX | Pose::MoveY => "offset".to_string(),
                    Pose::Turn(bone) => format!("bone{bone}.turn"),
                    Pose::Length(bone) => format!("bone{bone}.stretch"),
                    Pose::PointX(knot) | Pose::PointY(knot) => format!("point{knot}.move"),
                },
            ),
        };
        let spacing = self.chart(from).unwrap_or_default();
        ("keys.chart", json!({ "owner": owner, "value": value, "from": from, "to": to, "spacing": spacing }))
    }

    /// What the plot says of a value with no keyframes.
    fn unkeyed(&self) -> &'static str {
        match self {
            Subject::Peg(..) => "This value has no keyframes. Animation › Add Keyframe keys the peg on the current frame.",
            Subject::Effect(..) => "This number has no keyframes. Add Keyframe beside it in Properties keys it on the current frame.",
            Subject::Bones(..) => "This value has no keyframes. Animation › Add Keyframe keys the pose on the current frame.",
        }
    }
}

/// A keyframe or a handle being dragged. The engine gets one command when it is let go.
struct Drag {
    /// Which curve: its node and value, and where it is among those shown.
    key: (u64, Value),
    index: usize,
    frame: u32,
    grab: Grab,
    /// What is plotted as the drag has it so far, which is what the plot shows meanwhile.
    edited: Subject,
    /// The values at the bottom and the top of the plot, kept as they were when the drag began
    /// so that the curve doesn't slide about under the pointer; and so each curve's own scale,
    /// where they are normalized.
    range: (f64, f64),
    units: Vec<(f64, f64)>,
}

/// Which value of a node a curve is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Peg(Curve),
    Effect(&'static str),
    Pose(Pose),
}

/// A node whose curves the panel offers, as the app hands it over: a peg, with what it comes
/// to on each frame with its driver (plan §8.8), empty where it is not driven; an effect node;
/// or a chain of bones, a curve or an envelope.
pub enum Node {
    Peg(Peg, Vec<Transform>),
    Effect(Effect),
    Bones(Deformer),
}

/// A value the list offers: what it is, what it is called, whether it has keyframes, and
/// whether a driver adds to it.
struct Offer {
    value: Value,
    title: String,
    keyed: bool,
    driven: bool,
}

impl Node {
    /// The node's id.
    pub fn id(&self) -> u64 {
        match self {
            Node::Peg(peg, _) => peg.id.0,
            Node::Effect(effect) => effect.id.0,
            Node::Bones(bones) => bones.id.0,
        }
    }

    fn name(&self) -> &str {
        match self {
            Node::Peg(peg, _) => &peg.name,
            Node::Effect(effect) => &effect.name,
            Node::Bones(bones) => &bones.name,
        }
    }

    /// The values it has curves of, on `frame` of a shot of `frames` frames.
    fn offers(&self, frames: u32, frame: u32) -> Vec<Offer> {
        match self {
            Node::Peg(peg, driven) => Curve::ALL
                .into_iter()
                .map(|curve| Offer {
                    value: Value::Peg(curve),
                    title: curve.title().to_string(),
                    keyed: !peg.animation.frames(Some(curve.channel())).is_empty(),
                    driven: driven_of(curve, peg, driven, frames).is_some(),
                })
                .collect(),
            Node::Effect(effect) => effect
                .described()
                .into_iter()
                .flat_map(|kind| kind.params)
                .filter(|spec| matches!(spec.kind, ParamKind::Number { .. }) && effect.applies(spec.id, frame))
                .map(|spec| Offer {
                    value: Value::Effect(spec.id),
                    title: spec.title.to_string(),
                    keyed: !effect.key_frames(Some(spec.id)).is_empty(),
                    driven: false,
                })
                .collect(),
            Node::Bones(bones) => {
                // A chain's bones, or a curve's or an envelope's points.
                let each: Vec<Pose> = match bones.is_curve() {
                    true => (0..bones.spine.len()).flat_map(|knot| [Pose::PointX(knot), Pose::PointY(knot)]).collect(),
                    false => (0..bones.bones.len()).flat_map(|bone| [Pose::Turn(bone), Pose::Length(bone)]).collect(),
                };
                [Pose::MoveX, Pose::MoveY]
                    .into_iter()
                    .chain(each)
                    .map(|pose| Offer { value: Value::Pose(pose), title: pose.title(), keyed: !pose_keys(bones, pose).is_empty(), driven: false })
                    .collect()
            }
        }
    }

    /// Its value plotted as `value`, if it has that.
    fn subject(&self, value: Value) -> Option<Subject> {
        match (self, value) {
            (Node::Peg(peg, _), Value::Peg(curve)) => Some(Subject::Peg(Box::new(peg.clone()), curve)),
            (Node::Effect(effect), Value::Effect(param)) => Some(Subject::Effect(effect.clone(), param)),
            (Node::Bones(bones), Value::Pose(pose)) => Some(Subject::Bones(Box::new(bones.clone()), pose)),
            _ => None,
        }
    }
}

/// A curve as it is plotted: which, of what, with what its driver makes of it, in its colour.
struct Shown {
    key: (u64, Value),
    subject: Subject,
    driven: Option<Vec<f64>>,
    colour: Color32,
}

/// The colour of the `index`th curve shown: the text's where it is the only one.
fn colour(theme: &Theme, index: usize, many: bool) -> Color32 {
    use theme::Role::*;
    if !many {
        return theme.text;
    }
    let roles = [NodePeg, NodeEffect, NodeDeformer, NodeComposite, NodeCamera, NodeControl, NodeDisplay, NodeLayer];
    match index {
        0 => theme.text,
        at => theme.colour(roles[(at - 1) % roles.len()]),
    }
}

/// What `curve` of `peg` comes to with its driver on each frame (`driven`, a frame's each),
/// where that is not what its own values make it.
fn driven_of(curve: Curve, peg: &Peg, driven: &[Transform], frames: u32) -> Option<Vec<f64>> {
    if driven.len() < frames as usize {
        return None;
    }
    let made = curve.samples_of(driven.iter().take(frames as usize).copied());
    let own = curve.samples(peg, frames);
    made.iter().zip(&own).any(|(a, b)| (a - b).abs() > 1e-9).then_some(made)
}

#[derive(Default)]
pub struct Curves {
    pub curve: Curve,
    /// The nodes shown whose keys are not dragged: they are locked. Handed over before the
    /// curves are shown.
    pub locked: std::collections::BTreeSet<u64>,
    /// The number of an effect node that is plotted, by its id, when a node's are shown.
    pub param: Option<&'static str>,
    /// The value of a pose of bones that is plotted, when a chain's are shown.
    pub pose: Option<Pose>,
    /// How a chart's points are spaced again when one is dragged: the timelines', handed over
    /// before the curves are shown.
    pub breakdowns: crate::breakdown::Breakdowns,
    /// The curves shown beside each other, each by its node and value, where more than one
    /// is or another node's is; empty for each node's own (`curve`, `param`, `pose`).
    pub ticked: Vec<(u64, Value)>,
    /// Each curve fitted from its least to its most, where several are shown, in place of all
    /// on one scale.
    pub normalize: bool,
    drag: Option<Drag>,
    /// The part of the plot zoomed into; `None` fitted.
    view: Option<View>,
    /// Whether the last plot was zoomed into, not fitted.
    #[cfg(test)]
    pub zoomed: bool,
    /// Whether the last plot drew a driven value's curve beside the keyed one.
    #[cfg(test)]
    pub driven_drawn: bool,
    /// Where the keyframes and the handles were drawn: frame, and for a handle whether it is the
    /// one out of the keyframe.
    #[cfg(test)]
    pub keys: Vec<(u32, Pos2)>,
    #[cfg(test)]
    pub handles: Vec<(u32, bool, Pos2)>,
    /// And the points of the charts: the way's first frame, which in-between, where.
    #[cfg(test)]
    pub chart_points: Vec<(u32, usize, Pos2)>,
}

/// A handle of the curve between two keyframes, in the plot's own measures.
struct Handle {
    /// The keyframe it belongs to, and whether it is the one out of it.
    frame: u32,
    out: bool,
    /// Where it is: a frame, with parts of a frame, and a value.
    at: (f64, f64),
}

/// The handles of the way from the keyframe on `from` to the one on `to`, whose values are
/// `v0` and `v1`.
fn handles(of: &Subject, (from, v0): (u32, f64), (to, v1): (u32, f64)) -> Vec<Handle> {
    let (frames, rise) = (f64::from(to - from), v1 - v0);
    let (Some((_, out)), Some((into, _))) = (of.interp(from), of.interp(to)) else {
        return Vec::new();
    };
    // A chart times the way, not the eases: its points are shown in their place.
    if of.chart(from).is_some() {
        return Vec::new();
    }
    // Out of a held keyframe the value doesn't move, so there is nothing to shape.
    let (Some(out), Some(into)) = (out.slope(), into.slope().or(Interp::Linear.slope())) else { return Vec::new() };
    vec![
        Handle { frame: from, out: true, at: (f64::from(from) + out.reach * frames, v0 + out.speed * out.reach * rise) },
        Handle { frame: to, out: false, at: (f64::from(to) - into.reach * frames, v1 - into.speed * into.reach * rise) },
    ]
}

impl Curves {
    /// Show the curves of `nodes` in a shot of `frames` frames, with the playhead on `frame`:
    /// those ticked in the list, or each node's own.
    pub fn show_nodes(&mut self, ui: &mut egui::Ui, frames: u32, nodes: &[Node], frame: u32) -> Vec<Action> {
        let mut actions = Vec::new();
        let frames = frames.clamp(1, MAX_FRAMES);
        let offers: Vec<Vec<Offer>> = nodes.iter().map(|node| node.offers(frames, frame)).collect();
        let offered =
            |key: &(u64, Value)| nodes.iter().zip(&offers).any(|(node, offers)| node.id() == key.0 && offers.iter().any(|offer| offer.value == key.1));
        // What was ticked, of what is offered now; or else each node's own.
        let ticked: Vec<(u64, Value)> = self.ticked.iter().filter(|key| offered(key)).copied().collect();
        let keys: Vec<(u64, Value)> = match ticked.is_empty() {
            false => ticked,
            true => nodes.iter().zip(&offers).filter_map(|(node, offers)| Some((node.id(), self.own(node, offers)?))).collect(),
        };
        let theme = Theme::of(ui.ctx());
        let many = keys.len() > 1;
        let shown: Vec<Shown> = keys
            .iter()
            .enumerate()
            .filter_map(|(at, key)| {
                let node = nodes.iter().find(|node| node.id() == key.0)?;
                let driven = match (node, key.1) {
                    (Node::Peg(peg, driven), Value::Peg(curve)) => driven_of(curve, peg, driven, frames),
                    _ => None,
                };
                Some(Shown { key: *key, subject: node.subject(key.1)?, driven, colour: colour(&theme, at, many) })
            })
            .collect();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(LIST_WIDTH, ui.available_height()), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                if many {
                    ui.checkbox(&mut self.normalize, "Normalize").on_hover_text("Fit each curve from its least to its most, in place of all on one scale");
                }
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    for (node, offers) in nodes.iter().zip(&offers) {
                        ui.strong(node.name());
                        for offer in offers {
                            let key = (node.id(), offer.value);
                            let at = shown.iter().position(|shown| shown.key == key);
                            let label = if offer.keyed { offer.title.clone() } else { format!("{} ·", offer.title) };
                            // A value its driver adds to says so.
                            let label = if offer.driven { format!("{label} ƒ") } else { label };
                            let text = match at.filter(|_| many) {
                                Some(at) => egui::RichText::new(label).color(shown[at].colour),
                                None => egui::RichText::new(label),
                            };
                            let hint = match offer.keyed {
                                true => "Show this value's curve; with Cmd or Shift, beside the others",
                                false => "This value has no keyframes: it is the same on every frame",
                            };
                            if ui.selectable_label(at.is_some(), text).on_hover_text(hint).clicked() {
                                let beside = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                                self.pick(key, beside, &keys, nodes.len() > 1);
                            }
                        }
                    }
                });
            });
            match shown.is_empty() {
                true => drop(ui.weak("Nothing here has values to plot.")),
                false => self.plot(ui, frames, &shown, frame, &mut actions),
            }
        });
        actions
    }

    /// The value of `node` shown where none of its are ticked: the one picked last for its
    /// kind, if it has it; else, of an effect its first number, of bones the first value with
    /// keys, or the first bone's turn, or the first point's place.
    fn own(&self, node: &Node, offers: &[Offer]) -> Option<Value> {
        let has = |value: Value| offers.iter().any(|offer| offer.value == value);
        match node {
            Node::Peg(..) => Some(Value::Peg(self.curve)),
            Node::Effect(_) => self.param.map(Value::Effect).filter(|value| has(*value)).or(offers.first().map(|offer| offer.value)),
            Node::Bones(_) => self.pose.map(Value::Pose).filter(|value| has(*value)).or_else(|| {
                let keyed = offers.iter().find(|offer| offer.keyed);
                let first = offers.iter().find(|offer| matches!(offer.value, Value::Pose(Pose::Turn(_) | Pose::PointX(_))));
                keyed.or(first).or(offers.first()).map(|offer| offer.value)
            }),
        }
    }

    /// A value clicked in the list: shown alone, or with `beside` shown with those shown now
    /// (`shown`), or let go of if it is one of them and not the last. Of one node, a value
    /// shown alone is its own again; of several, it is ticked.
    fn pick(&mut self, key: (u64, Value), beside: bool, shown: &[(u64, Value)], several: bool) {
        self.drag = None;
        if beside {
            let mut ticked = shown.to_vec();
            match ticked.iter().position(|one| *one == key) {
                Some(at) if ticked.len() > 1 => drop(ticked.remove(at)),
                Some(_) => {}
                None => ticked.push(key),
            }
            self.ticked = ticked;
            return;
        }
        match key.1 {
            Value::Peg(curve) => self.curve = curve,
            Value::Effect(param) => self.param = Some(param),
            Value::Pose(pose) => self.pose = Some(pose),
        }
        self.ticked = if several { vec![key] } else { Vec::new() };
    }

    fn plot(&mut self, ui: &mut egui::Ui, frames: u32, shown: &[Shown], frame: u32, actions: &mut Vec<Action>) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let (rect, theme) = (response.rect, Theme::of(ui.ctx()));
        // A drag of a curve that is not shown now, or not where it was, is none.
        if self.drag.as_ref().is_some_and(|drag| shown.get(drag.index).is_none_or(|one| one.key != drag.key)) {
            self.drag = None;
        }
        // While a curve is dragged, it is plotted as the drag has it.
        let plotted: Vec<Subject> = shown
            .iter()
            .map(|one| self.drag.as_ref().filter(|drag| drag.key == one.key).map_or_else(|| one.subject.clone(), |drag| drag.edited.clone()))
            .collect();
        let samples: Vec<Vec<f64>> = plotted.iter().map(|subject| subject.samples(frames)).collect();
        #[cfg(test)]
        {
            self.driven_drawn = shown.iter().any(|one| one.driven.is_some());
        }
        // Each curve's least and most, with what its driver makes of it.
        let fits: Vec<(f64, f64)> = samples
            .iter()
            .zip(shown)
            .map(|(samples, one)| {
                let all = samples.iter().chain(one.driven.iter().flatten());
                let (low, high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(*v), high.max(*v)));
                // A value that doesn't change is a level line in the middle.
                if high - low < 1e-9 { (low - 1.0, low + 1.0) } else { (low, high) }
            })
            .collect();
        // Each curve's scale: what its values are taken from and by, into the plot's. One
        // scale for all, or each its own from its least to its most.
        let normalized = self.normalize && shown.len() > 1;
        let units: Vec<(f64, f64)> = match &self.drag {
            Some(drag) if drag.units.len() == shown.len() => drag.units.clone(),
            _ if normalized => fits.iter().map(|(low, high)| (*low, high - low)).collect(),
            _ => vec![(0.0, 1.0); shown.len()],
        };
        let into = |at: usize, value: f64| (value - units[at].0) / units[at].1;
        let from = |at: usize, plotted: f64| units[at].0 + plotted * units[at].1;
        let fitted = match normalized {
            true => (0.0, 1.0),
            false => fits.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), (a, b)| (low.min(*a), high.max(*b))),
        };
        // Zoomed into other curves than these, or on another scale, it is fitted again.
        let name = format!("{}{}", shown.iter().map(|one| one.subject.name()).collect::<Vec<_>>().join(" "), if normalized { " normalized" } else { "" });
        if self.view.as_ref().is_some_and(|view| view.of != name) {
            self.view = None;
        }
        let window = self.view.as_ref().map_or((-0.5, f64::from(frames) - 0.5), |view| view.frames);
        let range = self.drag.as_ref().map_or_else(|| self.view.as_ref().map_or(fitted, |view| view.values), |drag| drag.range);
        let step = rect.width() / (window.1 - window.0) as f32;
        let x = |at: f64| rect.left() + ((at - window.0) as f32) * step;
        let y = |value: f64| rect.bottom() - MARGIN - ((value - range.0) / (range.1 - range.0)) as f32 * (rect.height() - 2.0 * MARGIN);
        // A curve's own value, where it is drawn.
        let y_of = |at: usize, value: f64| y(into(at, value));
        let frame_at = |pos: Pos2| window.0 + f64::from((pos.x - rect.left()) / step);
        let value_at = |pos: Pos2| range.0 + f64::from((rect.bottom() - MARGIN - pos.y) / (rect.height() - 2.0 * MARGIN).max(1.0)) * (range.1 - range.0);

        // Zoom and pan as in the viewport: a trackpad's scroll pans, a mouse wheel and a pinch
        // (or Cmd and the wheel) zoom about the pointer, with Alt the frames alone and with
        // Shift the values alone; a drag with the middle button or Space held pans. A
        // double-click where nothing is fits the plot again.
        let panning = ui.input(|i| i.key_down(egui::Key::Space) || i.pointer.button_down(egui::PointerButton::Middle));
        let mut moved: Option<View> = None;
        let view = |moved: &mut Option<View>| -> View { moved.take().unwrap_or_else(|| View { of: name.clone(), frames: window, values: range }) };
        if let Some(pointer) = response.hover_pos().filter(|_| self.drag.is_none()) {
            let (scroll, wheel, zoom, alt, shift) = ui.input(|i| (scrolled(i), wheeled(i), i.zoom_delta(), i.modifiers.alt, i.modifiers.shift));
            if scroll != egui::Vec2::ZERO {
                let mut panned = view(&mut moved);
                let (across, up) =
                    (-f64::from(scroll.x / step), f64::from(scroll.y) * (range.1 - range.0) / f64::from((rect.height() - 2.0 * MARGIN).max(1.0)));
                (panned.frames, panned.values) = ((window.0 + across, window.1 + across), (range.0 + up, range.1 + up));
                moved = Some(panned);
            }
            let by = f64::from(zoom) * WHEEL_ZOOM.powf(f64::from(wheel));
            if (by - 1.0).abs() > 1e-9 {
                let mut zoomed = view(&mut moved);
                let at = (frame_at(pointer), value_at(pointer));
                zoomed.zoom(at, by, !shift, !alt || shift, f64::from(frames.max(1)) * 4.0);
                moved = Some(zoomed);
            }
        }
        if panning && response.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            let mut panned = view(&mut moved);
            let (across, up) = (-f64::from(delta.x / step), f64::from(delta.y) * (range.1 - range.0) / f64::from((rect.height() - 2.0 * MARGIN).max(1.0)));
            (panned.frames, panned.values) = ((window.0 + across, window.1 + across), (range.0 + up, range.1 + up));
            moved = Some(panned);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if moved.is_some() {
            // Seen on the next frame of the screen, which is asked for now.
            self.view = moved;
            ui.ctx().request_repaint();
        }
        #[cfg(test)]
        {
            self.zoomed = self.view.is_some();
        }

        // The frames, numbered as often as there is room for, and the values at the top and the
        // bottom of the curves' room: as parts of each curve's own, normalized.
        let every = [1u32, 5, 10, 25, 50, 100, 250, 500, 1000].into_iter().find(|every| *every as f32 * step >= 24.0).unwrap_or(5000);
        let (first, last) = (window.0.ceil().max(0.0) as u32, (window.1.floor().max(0.0) as u32).min(frames.saturating_sub(1)));
        for at in (first..=last).filter(|at| (at + 1) % every == 0 || *at == 0) {
            painter.vline(x(f64::from(at)), rect.y_range(), Stroke::new(1.0, theme.border));
            painter.text(pos2(x(f64::from(at)) + 3.0, rect.top()), Align2::LEFT_TOP, at + 1, theme::mono(10.0), theme.text_muted);
        }
        for value in [range.0, range.1] {
            painter.hline(rect.x_range(), y(value), Stroke::new(1.0, theme.border));
            let said = if normalized { format!("{:.0}%", value * 100.0) } else { format!("{value:.1}") };
            painter.text(pos2(rect.right() - 4.0, y(value) - 1.0), Align2::RIGHT_BOTTOM, said, theme::mono(10.0), theme.text_muted);
        }
        if self.view.is_some() {
            let said = "Zoomed: double-click to fit";
            painter.text(rect.left_bottom() + vec2(4.0, -3.0), Align2::LEFT_BOTTOM, said, egui::FontId::proportional(10.0), theme.text_muted);
        }
        painter.vline(x(f64::from(frame)), rect.y_range(), Stroke::new(1.5, theme.accent));

        for (at, one) in shown.iter().enumerate() {
            let line: Vec<Pos2> = samples[at].iter().enumerate().map(|(on, value)| pos2(x(on as f64), y_of(at, *value))).collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.5, one.colour)));
            // Dashed, as a driver's wires are: it can't be dragged, as it is worked out.
            if let Some(driven) = &one.driven {
                let line: Vec<Pos2> = driven.iter().enumerate().map(|(on, value)| pos2(x(on as f64), y_of(at, *value))).collect();
                let dash = if shown.len() > 1 { one.colour } else { theme.colour(theme::Role::NodePeg) };
                painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.5, dash), 5.0, 4.0));
            }
        }
        if shown.iter().any(|one| one.driven.is_some()) {
            let said = "ƒ dashed: with its driver";
            painter.text(rect.right_top() + vec2(-6.0, 14.0), Align2::RIGHT_TOP, said, egui::FontId::proportional(10.0), theme.text_muted);
        }

        // Of each curve, its keyframes, its handles, and the points of the ways a chart times.
        let keys: Vec<Vec<(u32, f64)>> = plotted
            .iter()
            .zip(&samples)
            .map(|(subject, samples)| subject.key_frames().into_iter().filter(|at| *at < frames).map(|at| (at, samples[at as usize])).collect())
            .collect();
        if keys.iter().all(Vec::is_empty) {
            painter.text(rect.center_top() + vec2(0.0, 16.0), Align2::CENTER_TOP, plotted[0].unkeyed(), egui::FontId::proportional(11.0), theme.text_muted);
        }
        let all_handles: Vec<Vec<Handle>> =
            plotted.iter().zip(&keys).map(|(subject, keys)| keys.windows(2).flat_map(|pair| handles(subject, pair[0], pair[1])).collect()).collect();
        let chart_points: Vec<Vec<(u32, usize, Pos2)>> = plotted
            .iter()
            .zip(&keys)
            .enumerate()
            .map(|(of, (subject, keys))| {
                keys.windows(2)
                    .filter_map(|pair| Some((pair[0].0, subject.chart(pair[0].0)?)))
                    .flat_map(|(from, spacing)| (0..spacing.len()).map(move |line| (from, line)))
                    .filter_map(|(from, line)| {
                        let at = from + 1 + line as u32;
                        Some((from, line, pos2(x(f64::from(at)), y_of(of, *samples[of].get(at as usize)?))))
                    })
                    .collect()
            })
            .collect();
        #[cfg(test)]
        {
            self.keys =
                keys.iter().enumerate().flat_map(|(of, keys)| keys.iter().map(move |(at, value)| (*at, pos2(x(f64::from(*at)), y_of(of, *value))))).collect();
            self.handles = all_handles
                .iter()
                .enumerate()
                .flat_map(|(of, handles)| handles.iter().map(move |handle| (handle.frame, handle.out, pos2(x(handle.at.0), y_of(of, handle.at.1)))))
                .collect();
            self.chart_points = chart_points.iter().flatten().copied().collect();
        }

        // What is under the pointer is taken by a drag: a handle before the keyframe it is on,
        // of whichever curve it is.
        let mut grips: Vec<(usize, u32, Grab, Pos2)> = Vec::new();
        for of in 0..shown.len() {
            grips.extend(all_handles[of].iter().map(|handle| (of, handle.frame, Grab::Slope { out: handle.out }, pos2(x(handle.at.0), y_of(of, handle.at.1)))));
            grips.extend(chart_points[of].iter().map(|(from, line, at)| (of, *from, Grab::Chart { line: *line }, *at)));
            if plotted[of].valued() {
                grips.extend(keys[of].iter().map(|(at, value)| (of, *at, Grab::Value, pos2(x(f64::from(*at)), y_of(of, *value)))));
            }
        }
        grips.retain(|(of, ..)| !self.locked.contains(&shown[*of].key.0));
        let near = |pos: Pos2| grips.iter().find(|(.., at)| (*at - pos).length() <= REACH).map(|(of, frame, grab, _)| (*of, *frame, *grab));
        if response.hover_pos().and_then(near).is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        // A drag is known as one only once the pointer has moved: what it took is what was under
        // the press.
        if response.drag_started()
            && !panning
            && let Some((of, frame, grab)) = ui.input(|i| i.pointer.press_origin()).and_then(near)
        {
            let units = units.clone();
            self.drag = Some(Drag { key: shown[of].key, index: of, frame, grab, edited: shown[of].subject.clone(), range, units });
        }
        let pointer = response.interact_pointer_pos().filter(|_| !panning && (response.dragged() || response.clicked()));
        if response.double_clicked() && response.interact_pointer_pos().and_then(near).is_none() {
            self.view = None;
        }
        match (&mut self.drag, pointer) {
            (Some(drag), Some(pos)) => {
                let of = drag.index;
                let subject = &shown[of].subject;
                drag.edited = subject.clone();
                let (at, value) = (frame_at(pos), from(of, value_at(pos)));
                match drag.grab {
                    Grab::Value => drag.edited.set_value(drag.frame, value),
                    Grab::Slope { out } => {
                        // The handle's own way: from its keyframe to the next, or from the last.
                        let way = keys[of].windows(2).find(|pair| if out { pair[0].0 == drag.frame } else { pair[1].0 == drag.frame });
                        if let Some(&[(from, v0), (to, v1)]) = way.map(|pair| [pair[0], pair[1]]).as_ref() {
                            let (frames, rise) = (f64::from(to - from), v1 - v0);
                            let reach = (if out { at - f64::from(from) } else { f64::from(to) - at } / frames).clamp(0.01, 1.0);
                            let climbed = if out { value - v0 } else { v1 - value };
                            // On a level way there is no speed to give.
                            let speed = if rise.abs() > 1e-9 { (climbed / (reach * rise)).clamp(-20.0, 20.0) } else { 0.0 };
                            let side = Some(Interp::Curve(Slope { reach, speed }));
                            let (into, out) = if out { (None, side) } else { (side, None) };
                            drag.edited.set_interp(drag.frame, into, out);
                        }
                    }
                    Grab::Chart { line } => {
                        // How far along the way from its keyframe to the next; the others
                        // follow as on the timeline.
                        let way = keys[of].windows(2).find(|pair| pair[0].0 == drag.frame);
                        if let (Some(&[(_, v0), (_, v1)]), Some(spacing)) = (way.map(|pair| [pair[0], pair[1]]).as_ref(), subject.chart(drag.frame))
                            && (v1 - v0).abs() > 1e-9
                        {
                            let rule = self.breakdowns.rule_now(ui);
                            let spacing = iskra_model::squash(&spacing, line, (value - v0) / (v1 - v0), rule, self.breakdowns.other_side);
                            drag.edited.set_chart(drag.frame, &spacing);
                        }
                    }
                }
            }
            // Anywhere else, the pointer puts the playhead on its frame.
            (None, Some(pos)) => actions.push(Action::Select { node: None, frame: (frame_at(pos).round().max(0.0) as u32).min(frames - 1) }),
            _ => {}
        }
        if response.drag_stopped()
            && let Some(drag) = self.drag.take()
        {
            let (of, subject) = (drag.index, &shown[drag.index].subject);
            let command = match drag.grab {
                Grab::Value => (*subject != drag.edited).then(|| drag.edited.value_command(drag.frame)),
                Grab::Slope { out } => (subject.interp(drag.frame) != drag.edited.interp(drag.frame)).then(|| drag.edited.ease_command(drag.frame, out)),
                Grab::Chart { .. } => {
                    let next = keys[of].iter().map(|(at, _)| *at).find(|at| *at > drag.frame);
                    next.filter(|_| subject.chart(drag.frame) != drag.edited.chart(drag.frame)).map(|to| drag.edited.chart_command(drag.frame, to))
                }
            };
            actions.extend(command.map(|(id, params)| Action::Run(id, params)));
        }

        // Handles under the keyframes, so a keyframe is never hidden by its own handle.
        let red = theme.colour(theme::Role::Breakdowns);
        for (of, one) in shown.iter().enumerate() {
            let handle_colour = if shown.len() > 1 { one.colour } else { theme.text };
            for handle in &all_handles[of] {
                let key = keys[of].iter().find(|(at, _)| *at == handle.frame).map_or(Pos2::ZERO, |(at, value)| pos2(x(f64::from(*at)), y_of(of, *value)));
                let end = pos2(x(handle.at.0), y_of(of, handle.at.1));
                painter.line_segment([key, end], Stroke::new(1.0, theme.text_muted));
                painter.circle(end, 3.5, theme.surface, Stroke::new(1.0, handle_colour));
            }
            for (.., at) in &chart_points[of] {
                painter.circle(*at, 3.0, red, Stroke::new(1.0, theme.surface));
            }
            for (at, value) in &keys[of] {
                let fill = if *at == frame { theme.accent } else { one.colour };
                painter.rect_filled(Rect::from_center_size(pos2(x(f64::from(*at)), y_of(of, *value)), vec2(7.0, 7.0)), 0.0, fill);
            }
        }
    }
}

/// Give the keyframe of `curve` on `frame` a new value.
fn set_value(peg: &mut Peg, curve: Curve, frame: u32, value: f64) {
    let scale = peg.transform_at(frame).scale;
    let animation = &mut peg.animation;
    match curve {
        Curve::Rotation => animation.rotation.set(frame, value),
        Curve::ScaleX => animation.scale.set(frame, [value, scale[1]]),
        Curve::ScaleY => animation.scale.set(frame, [scale[0], value]),
        // A skew of 90° would lay the drawing flat on a line.
        Curve::Skew => animation.skew.set(frame, value.clamp(-85.0, 85.0)),
        Curve::Depth => animation.depth.set(frame, value),
        Curve::Position => {}
    }
}

#[cfg(test)]
mod tests {
    use iskra_model::DeformerId;

    use super::*;

    /// A value clicked in the list is shown alone; with Cmd or Shift beside those shown, or let
    /// go of if it is one of them, but never the last. Of one node, one shown alone is its own.
    #[test]
    fn values_clicked_in_the_list_are_shown_alone_or_beside_the_others() {
        let mut curves = Curves::default();
        let (rotation, skew, other) = ((1, Value::Peg(Curve::Rotation)), (1, Value::Peg(Curve::Skew)), (2, Value::Peg(Curve::Rotation)));
        curves.pick(rotation, false, &[], false);
        assert_eq!((curves.curve, curves.ticked.clone()), (Curve::Rotation, vec![]), "one node: its own");
        curves.pick(skew, true, &[rotation], false);
        assert_eq!(curves.ticked, [rotation, skew]);
        curves.pick(other, true, &curves.ticked.clone(), true);
        assert_eq!(curves.ticked, [rotation, skew, other]);
        curves.pick(rotation, true, &curves.ticked.clone(), true);
        assert_eq!(curves.ticked, [skew, other], "let go of");
        curves.pick(other, false, &curves.ticked.clone(), true);
        assert_eq!(curves.ticked, [other], "several nodes: shown alone");
        curves.pick(other, true, &curves.ticked.clone(), true);
        assert_eq!(curves.ticked, [other], "never the last");
    }

    #[test]
    fn a_curves_points_are_values_of_its_pose() {
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        tail.pose_knot(1, 0, [100.0, 0.0]);
        tail.key_all(0);
        tail.pose_knot(1, 10, [100.0, 40.0]);
        // Where the point lies on each frame, down, with its keys and theirs only.
        let down = Pose::PointY(1);
        assert_eq!((pose_value(&tail, down, 0), pose_value(&tail, down, 10), pose_value(&tail, Pose::PointX(1), 10)), (0.0, 40.0, 100.0));
        assert_eq!(pose_keys(&tail, down).iter().map(|(frame, ..)| *frame).collect::<Vec<_>>(), [0, 10]);
        assert!(pose_keys(&tail, Pose::PointY(2)).iter().all(|(frame, ..)| *frame == 0));
        // A key's value set here moves the point there, and the project is asked the same.
        let mut subject = Subject::Bones(Box::new(tail), down);
        subject.set_value(10, 25.0);
        let Subject::Bones(changed, _) = &subject else { unreachable!() };
        assert_eq!(pose_value(changed, down, 10), 25.0);
        let (command, params) = subject.value_command(10);
        assert_eq!((command, &params["knot"], &params["to"], &params["frame"]), ("deformer.setPose", &json!(1), &json!([100.0, 25.0]), &json!(10)));
    }
}
