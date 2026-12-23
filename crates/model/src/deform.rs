//! Deformers (plan §4.5, R4): what bends a layer's drawings. The first kind is a chain of
//! bones: each bone holds the part of the drawing that is near it, and when a bone turns that
//! part turns with it, with the parts between two bones shared out between them.
//!
//! The second kind is a curve: a smooth line through a few points, laid along the drawing. What
//! is drawn keeps its place along the line and its distance from it, so when the points are
//! moved and the line bends, the drawing follows it, as a tail or a strand of hair does.
//!
//! The third kind is an envelope: a closed outline through points, laid round a shape. What is
//! drawn is held by all of the outline at once, each part of it counting for more the nearer
//! and the wider it is seen from there, so when its points are moved the shape inside is
//! squashed, stretched and bulged with it, as a belly or a cheek is.
//!
//! Deformers can follow one another on the wire from a peg to a drawing ([`Deformer::above`]):
//! the one nearest the drawing bends it first, and each one above bends what those below it
//! have made of it, as a curve along an upper arm bends the arm an envelope has shaped, the
//! shape going with the arm. Each takes what comes into it as it is, a finished picture, and
//! bends it by its own rest and pose; but they bend the drawing as one, each point going
//! through all of them in turn, so that it is drawn once and never resampled in between.
//!
//! A deformer lives in the space of the layers it bends: scene units, before the layers' pegs.
//! It has a *rest* pose, which is where its bones lie on the drawing as it was drawn, and a
//! pose on each frame; where the two are the same the drawing is as it was drawn.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Affine, Bend, Interp, PegId, Point, Shot, Track};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeformerId(pub u64);

/// One bone of a chain. It starts where the bone before it ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bone {
    /// At rest: the angle it lies at, in degrees from the bone before it, or for the first
    /// from the x axis; and its length, in scene units.
    pub rest_angle: f64,
    pub length: f64,
    /// How far it is turned from its rest, in degrees: on every frame, unless it has keys.
    #[serde(default)]
    pub turn: f64,
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub turns: Track<f64>,
    /// How long it is, as a part of its length at rest: on every frame, unless it has keys.
    /// What it holds is stretched along it.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub stretch: f64,
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub stretches: Track<f64>,
    /// How strongly it holds the drawing against the other bones of its chain: 1 as they do,
    /// more and it takes more of what lies between them.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub hold: f64,
    /// How round the joint is that the bone starts at, as two circles about it at rest, in
    /// scene units. Within `round` of the joint what lies between the two bones turns about
    /// the joint by an angle between theirs, and keeps its distance from it; from there the
    /// roundness falls off, to nothing at `fade`, where it goes part of the way with each
    /// bone, which pinches a sharp bend. Both at 0, the joint is not round. The first bone
    /// starts at no joint.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub round: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fade: f64,
    /// How much of what lies within that joint's circles is drawn towards the middle of its
    /// bend, from -1 to 1. The middle is half the angle between the two bones: where the
    /// joint is bent by 90°, the line at 45°. At 0.4, what is on either bone's side turns
    /// 40% of the way from where it would be to that line; at 1 all of it turns by half the
    /// angle, as a ball in the joint; below 0 it is pushed from the middle, a sharper bend.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pull: f64,
    /// How sharp the inside of that joint's bend is, from 0 to 1. A round joint leaves a
    /// small round bite in the crook of the bend, where the drawing turns away from the
    /// corner. At 1 what lies in the crook, about the middle of the bend, goes with the bone
    /// it is nearer instead, from either side: the two sides meet in a sharp corner and fold
    /// over each other, and the outside of the bend stays round. At 0 the crook is round too.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub crease: f64,
}

fn one() -> f64 {
    1.0
}

fn is_one(value: &f64) -> bool {
    *value == 1.0
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

/// How sharply a bone's hold on the drawing falls off with distance, unless a chain says
/// otherwise: the higher, the stiffer the parts along the bones and the tighter the bend at a
/// joint.
pub const STIFFNESS: f64 = 4.0;

fn stiffness() -> f64 {
    STIFFNESS
}

fn is_stiffness(value: &f64) -> bool {
    *value == STIFFNESS
}

impl Bone {
    pub fn at_rest(rest_angle: f64, length: f64) -> Bone {
        Bone {
            rest_angle,
            length,
            turn: 0.0,
            turns: Track::default(),
            stretch: 1.0,
            stretches: Track::default(),
            hold: 1.0,
            round: 0.0,
            fade: 0.0,
            pull: 0.0,
            crease: 1.0,
        }
    }

    /// How long the bone is on `frame`, as a part of its length at rest.
    pub fn stretch_at(&self, frame: u32) -> f64 {
        self.stretches.at(frame, false).unwrap_or(self.stretch)
    }

    /// How far the bone is turned from its rest on `frame`.
    pub fn turn_at(&self, frame: u32) -> f64 {
        self.turns.at(frame, false).unwrap_or(self.turn)
    }
}

/// A point of a curve deformer's line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Knot {
    /// Where it lies at rest.
    pub at: [f64; 2],
    /// How far it is moved from its rest: on every frame, unless it has keys.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub moved: [f64; 2],
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub moves: Track<[f64; 2]>,
    /// How far to the side of the line the drawing is carried here, as two circles about the
    /// point at rest, in scene units. Within `reach` of the line what is drawn follows it
    /// wholly; from there it follows less, and at `fade` and beyond it stays as it was drawn.
    /// Between two points the reach is between theirs. Both at 0, there is no limit.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reach: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fade: f64,
    /// How the line passes through the point at rest: its two handles, each from the point.
    /// The line arrives from the direction of `into` and leaves towards `out`, and the longer
    /// a handle, the wider the line swings on its side. Without them the line passes smoothly,
    /// in the direction from the point before to the point after. When the points are moved,
    /// the handles turn and grow as that direction does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend: Option<Bend>,
    /// How far each handle is moved from where it is at rest, before it is turned and grown
    /// with the points: on every frame, unless the handles have keys.
    #[serde(default, skip_serializing_if = "is_unbent")]
    pub bent: Bend,
    /// The keys of the two handles, which are always on the same frames.
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub bends_into: Track<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub bends_out: Track<[f64; 2]>,
}

fn is_unbent(value: &Bend) -> bool {
    *value == Bend::default()
}

fn is_origin(value: &[f64; 2]) -> bool {
    *value == [0.0; 2]
}

impl Knot {
    pub fn at_rest(at: [f64; 2]) -> Knot {
        Knot {
            at,
            moved: [0.0; 2],
            moves: Track::default(),
            reach: 0.0,
            fade: 0.0,
            bend: None,
            bent: Bend::default(),
            bends_into: Track::default(),
            bends_out: Track::default(),
        }
    }

    /// How far the point's handles are moved from their rest on `frame`.
    pub fn bent_at(&self, frame: u32) -> Bend {
        Bend { into: self.bends_into.at(frame, false).unwrap_or(self.bent.into), out: self.bends_out.at(frame, false).unwrap_or(self.bent.out) }
    }

    /// Whether the handles are posed at all: moved from their rest on any frame.
    fn is_bent(&self) -> bool {
        self.bent != Bend::default() || !self.bends_into.is_empty()
    }

    /// The tracks of the point's pose: of where it is, and of its two handles.
    fn tracks(&self) -> [&Track<[f64; 2]>; 3] {
        [&self.moves, &self.bends_into, &self.bends_out]
    }

    fn tracks_mut(&mut self) -> [&mut Track<[f64; 2]>; 3] {
        [&mut self.moves, &mut self.bends_into, &mut self.bends_out]
    }

    /// How far the point is moved from its rest on `frame`. Each number goes its own way
    /// between two keys, as the function curves show it and the game export carries it: a
    /// point has no motion path in the viewport, so a smooth path through its keys could
    /// not be seen or bent, and swung wide where the keys turn sharply (the user's ARML
    /// in HUHU's Lift-right, 2026-12-15).
    pub fn moved_at(&self, frame: u32) -> [f64; 2] {
        self.moves.at(frame, false).unwrap_or(self.moved)
    }
}

/// How many straight pieces the line of a curve is taken as between two of its points.
pub const PIECES: usize = 12;

/// A chain of bones that bends the layers it is given to, or a curve that does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deformer {
    pub id: DeformerId,
    pub name: String,
    /// Where the first bone starts, at rest.
    pub origin: [f64; 2],
    /// How far the first bone's start is moved from its rest: on every frame, unless it has
    /// keys.
    #[serde(default)]
    pub offset: [f64; 2],
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub offsets: Track<[f64; 2]>,
    pub bones: Vec<Bone>,
    /// How sharply the bones' hold falls off with distance: [`STIFFNESS`] unless it is set.
    #[serde(default = "stiffness", skip_serializing_if = "is_stiffness")]
    pub stiffness: f64,
    /// The points of a curve, in their order along it. A deformer that has them is a curve
    /// and has no bones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spine: Vec<Knot>,
    /// The points are an envelope: their line closes on itself, and holds what is within it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    /// Of a curve, how far from each of its ends, the first and the last, along its line at
    /// rest, what is drawn is only moved and turned with the line, never stretched: a curve
    /// made longer or shorter stretches the rest of its first and last stretch the more, so
    /// that a round end or a hand keeps its shape. In scene units; at 0 the stretch is even.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub ends: [f64; 2],
    /// Of a curve, whether what is drawn on the inside of a bend tighter than it is wide turns
    /// over itself, past the middle of the bend. Without it (as unless it is set) what lies
    /// there is squeezed towards the line instead, never as far as the middle: the stripes of
    /// a shirt bunch on the inside of a bent body where they would meet and cross.
    #[serde(default, skip_serializing_if = "is_false")]
    pub folds: bool,
    /// Of a chain or a curve, which part of the drawing is on top where it folds over itself:
    /// the part nearer the end, unless this is set, the part nearer the start. A tail curling
    /// over itself has its tip on top. Of an envelope it means nothing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub start_on_top: bool,
    /// What turns the bones by IK instead of their own turns, where it is on (plan §4.18).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ik: Option<Ik>,
    /// The peg wired into the start port: the chain's start, or a curve's first point, lies in
    /// that peg's space and goes with it as with a parent, so that a limb's start goes with
    /// the body while its end stays on its goal. A chain's bones turn with the peg too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_peg: Option<PegId>,
    /// How that peg carried what is in its space when it was wired in, from the deformer's
    /// space: the start is carried by how the peg has moved since, so that wiring it in moves
    /// nothing. None, as if it had been wired in at the scene's origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_bind: Option<Affine>,
    /// Of a curve, the peg wired into the end port: its last point is where that peg's pivot
    /// is. A chain's end port is its IK's goal ([`Ik::peg`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_peg: Option<PegId>,
    /// The deformer above this one on the wire from the peg to the drawing: it bends what this
    /// one has made of the drawing. A layer is given the deformer nearest it, and is bent by
    /// that one and all those above it, in turn ([`Shot::deformer_stack`]). All of them lie in
    /// the same space, on the drawing as it is drawn.
    #[serde(default, alias = "under", skip_serializing_if = "Option::is_none")]
    pub above: Option<DeformerId>,
    /// Switched off: it bends nothing, and a peg that follows it is carried by nothing, until
    /// it is switched on again. On a wire of several, those below and above it bend as if it
    /// were not there.
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    /// Always Visible: seen faintly in the viewport whatever is selected and whatever tool is in
    /// hand, as a guide to what bends where. Never rendered.
    #[serde(default, skip_serializing_if = "is_false")]
    pub always_visible: bool,
    /// Of a deformer as the shot poses it on a frame ([`Shot::chain`]), not kept: how the peg
    /// wired into its start carries the start, from the deformer's space to where it is; and
    /// where the peg wired into a curve's end puts its last point.
    #[serde(skip)]
    pub carried: Option<Affine>,
    #[serde(skip)]
    pub pinned: Option<[f64; 2]>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// A joint of a chain of bones reaching for a goal (plan §4.18): where it is on, the bones
/// from the chain's start up to that joint are turned so that the joint lies on the goal, and
/// those after it go along as their own turns say.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ik {
    /// Whether it is on: on every frame, unless it has keys. Held from one key to the next.
    #[serde(default)]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub ons: Track<bool>,
    /// The joint that reaches, as for a peg that follows the chain: `None` is the chain's end,
    /// whichever that is as bones are added and taken away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<usize>,
    /// Where the goal is, in the layer's own space: on every frame, unless it has keys.
    #[serde(default)]
    pub goal: [f64; 2],
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub goals: Track<[f64; 2]>,
    /// A peg wired into the chain's IK port: the goal is where its pivot is, on every frame,
    /// and `goal` is not used. See [`Shot::chain`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg: Option<PegId>,
    /// Two bones bend the other way: the joint goes to the other side of the line from the start
    /// to the goal than it would, whether they lie straight or are bent by their turns (the
    /// user's of 2026-12-18). Off, two that are bent bend the way their own turns bend them, and
    /// two lying straight with the second turned on from the first.
    /// On every frame, unless it has keys; held from one key to the next, as the switch is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub flips: Track<bool>,
    /// Out of reach, the bones up to the joint grow along the line to the goal until it is
    /// reached, each by the same part of its length; else they point at it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stretch: bool,
}

impl Ik {
    /// Whether it is on, on `frame`: as the key on it or the last before it says, and before
    /// the first key as that one does, however the keys are eased; in a cycle, as the frame
    /// it repeats.
    pub fn on_at(&self, frame: u32) -> bool {
        held_at(&self.ons, self.on, frame)
    }

    /// Whether two bones bend back on `frame`: held from key to key, as the switch is.
    pub fn flip_at(&self, frame: u32) -> bool {
        held_at(&self.flips, self.flip, frame)
    }

    /// Where the goal is on `frame`.
    pub fn goal_at(&self, frame: u32) -> [f64; 2] {
        self.goals.at(frame, true).unwrap_or(self.goal)
    }

    /// Switch it on or off: on every frame if it has no keys, else as a key on `frame`, held
    /// till the next.
    pub fn pose_on(&mut self, frame: u32, on: bool) {
        if self.ons.is_empty() {
            self.on = on;
        } else {
            self.ons.set(frame, on);
            self.hold();
        }
    }

    /// Bend back, or not: on every frame if it has no keys, else as a key on `frame`, held
    /// till the next.
    pub fn pose_flip(&mut self, frame: u32, flip: bool) {
        if self.flips.is_empty() {
            self.flip = flip;
        } else {
            self.flips.set(frame, flip);
            self.hold();
        }
    }

    /// Move the goal: on every frame if it has no keys, else as a key on `frame`.
    pub fn pose_goal(&mut self, frame: u32, goal: [f64; 2]) {
        if self.goals.is_empty() { self.goal = goal } else { self.goals.set(frame, goal) }
    }

    /// Have every key of the switch and of Bend Back held out of it, as a switch is: what the
    /// timeline and the curves show of them.
    pub fn hold(&mut self) {
        for track in [&mut self.ons, &mut self.flips] {
            let keys: Vec<u32> = track.keys().iter().map(|key| key.frame).collect();
            for frame in keys {
                if let Some(key) = track.key_mut(frame) {
                    key.out = Interp::Hold;
                }
            }
        }
    }
}

/// A switch on `frame`: as the key on it or the last before it says, and before the first key
/// as that one does, however the keys are eased; in a cycle, as the frame it repeats.
fn held_at(track: &Track<bool>, still: bool, frame: u32) -> bool {
    let frame = track.cycled(frame).unwrap_or(frame);
    let keys = track.keys();
    keys.iter().rev().find(|key| key.frame <= frame).or(keys.first()).map_or(still, |key| key.value)
}

/// How many times at most a chain of more than two bones is drawn towards its goal, and how
/// near it it has to come to stop sooner, in scene units.
const IK_PASSES: usize = 64;
const IK_NEAR: f64 = 0.01;

// As for `Peg`: lets `Arc<Deformer>` compare by address first. Its numbers are always finite.
impl Eq for Deformer {}

/// A deformer as it is on one frame, ready to move points.
#[derive(Clone, Debug, PartialEq)]
pub struct Warp {
    bones: Vec<WarpBone>,
    stiffness: f64,
    spine: Option<Spine>,
    /// Where it bends a drawing of another space than its own: what takes that drawing's
    /// pixels into its own, at rest; the point is taken there, moved, and brought back.
    through: Option<Affine>,
    /// A warp the point goes through first: the drawing's own bones, before those of a chain
    /// above it bend it.
    first: Option<Box<Warp>>,
    /// Where the drawing folds over itself, the part nearer the start is on top, not the part
    /// nearer the end ([`Deformer::start_on_top`]).
    start_on_top: bool,
}

/// Where a point lies against a warp's curve at rest ([`Warp::resting`]): what does not change
/// as the curve is posed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resting(Option<(usize, f64, f64)>);

/// A curve in a [`Warp`]: its line at rest and as posed, as the same number of points along
/// each, and for each of its own points the two circles of its reach.
#[derive(Clone, Debug, PartialEq)]
struct Spine {
    rest: Vec<Point>,
    posed: Vec<Point>,
    reach: Vec<(f64, f64)>,
    /// The line closes on itself: an envelope.
    closed: bool,
    /// How far from each end what is drawn is not stretched ([`Deformer::ends`]).
    ends: [f64; 2],
    /// Of each point of the line at rest and as posed, the way across it, square to the way
    /// the line runs through it; and how sharply the line turns there, by how much it turns
    /// over its length, to the side of the way across as more than nothing.
    rest_across: Vec<(f64, f64)>,
    posed_across: Vec<(f64, f64)>,
    rest_turn: Vec<f64>,
    posed_turn: Vec<f64>,
    /// What is on the inside of a tight bend turns over itself ([`Deformer::folds`]).
    folds: bool,
}

/// One bone of a [`Warp`].
#[derive(Clone, Debug, PartialEq)]
struct WarpBone {
    /// The line it lies on at rest.
    start: Point,
    end: Point,
    /// How it carries what it holds from the rest to the pose.
    carry: Affine,
    hold: f64,
    /// For a round joint, `carry` in two steps: how what it holds is stretched along it where
    /// it lies at rest, as the rows of a matrix, and then by how much it is turned, in radians.
    stretched: [f64; 4],
    turned: f64,
    /// The circles of the joint it starts at: round within the first, not beyond the second.
    round: f64,
    fade: f64,
    /// How far what is within the circles is drawn towards the middle of the bend.
    pull: f64,
    /// How sharp the crook of the bend is, and the way across the chain at the joint at rest,
    /// which a bend that turns the bone further (clockwise on screen) closes towards.
    crease: f64,
    across: (f64, f64),
}

/// One value of a pose that is keyed apart from the others (plan §4.5): the chain's offset, a
/// bone's turn or length, a point of a curve's move from its rest or one of its handles; the
/// switch of a chain's IK and its goal (§4.18).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PoseValue {
    Offset,
    Turn(usize),
    Stretch(usize),
    Moved(usize),
    BentInto(usize),
    BentOut(usize),
    Ik,
    Goal,
    Flip,
}

impl PoseValue {
    /// What the timeline and the menus call it: bones and points counted from 1.
    pub fn label(self) -> String {
        match self {
            PoseValue::Offset => "Offset".to_string(),
            PoseValue::Turn(bone) => format!("Bone {} Turn", bone + 1),
            PoseValue::Stretch(bone) => format!("Bone {} Length", bone + 1),
            PoseValue::Moved(knot) => format!("Point {}", knot + 1),
            PoseValue::BentInto(knot) => format!("Point {} Handle In", knot + 1),
            PoseValue::BentOut(knot) => format!("Point {} Handle Out", knot + 1),
            PoseValue::Ik => "IK".to_string(),
            PoseValue::Goal => "IK Goal".to_string(),
            PoseValue::Flip => "IK Bend Back".to_string(),
        }
    }
}

/// Do the same to each of a pose's tracks, with the value it rests at where it has no keys:
/// to all of them, or to the one named.
macro_rules! each_pose_track {
    ($pose:expr, $value:expr, |$track:ident, $rest:ident| $body:expr) => {{
        let (pose, value): (&mut Deformer, Option<PoseValue>) = ($pose, $value);
        let wanted = |of: PoseValue| value.is_none_or(|value| value == of);
        if wanted(PoseValue::Offset) {
            let ($track, $rest) = (&mut pose.offsets, &mut pose.offset);
            $body;
        }
        for (at, bone) in pose.bones.iter_mut().enumerate() {
            if wanted(PoseValue::Turn(at)) {
                let ($track, $rest) = (&mut bone.turns, &mut bone.turn);
                $body;
            }
            if wanted(PoseValue::Stretch(at)) {
                let ($track, $rest) = (&mut bone.stretches, &mut bone.stretch);
                $body;
            }
        }
        for (at, knot) in pose.spine.iter_mut().enumerate() {
            if wanted(PoseValue::Moved(at)) {
                let ($track, $rest) = (&mut knot.moves, &mut knot.moved);
                $body;
            }
            if wanted(PoseValue::BentInto(at)) {
                let ($track, $rest) = (&mut knot.bends_into, &mut knot.bent.into);
                $body;
            }
            if wanted(PoseValue::BentOut(at)) {
                let ($track, $rest) = (&mut knot.bends_out, &mut knot.bent.out);
                $body;
            }
        }
        if let Some(ik) = pose.ik.as_mut() {
            if wanted(PoseValue::Ik) {
                let ($track, $rest) = (&mut ik.ons, &mut ik.on);
                $body;
            }
            if wanted(PoseValue::Goal) {
                let ($track, $rest) = (&mut ik.goals, &mut ik.goal);
                $body;
            }
            if wanted(PoseValue::Flip) {
                let ($track, $rest) = (&mut ik.flips, &mut ik.flip);
                $body;
            }
        }
    }};
}

impl Deformer {
    /// The deformer with every key of its pose `by` frames later.
    pub fn shifted(&self, by: u32) -> Deformer {
        let mut later = self.clone();
        later.offsets = self.offsets.shifted(by);
        for bone in &mut later.bones {
            (bone.turns, bone.stretches) = (bone.turns.shifted(by), bone.stretches.shifted(by));
        }
        for knot in &mut later.spine {
            for track in knot.tracks_mut() {
                *track = track.shifted(by);
            }
        }
        if let Some(ik) = &mut later.ik {
            (ik.ons, ik.goals, ik.flips) = (ik.ons.shifted(by), ik.goals.shifted(by), ik.flips.shifted(by));
        }
        later
    }

    /// A chain at rest, with its bones laid from `origin`.
    pub fn new(id: DeformerId, name: impl Into<String>, origin: [f64; 2], bones: Vec<Bone>) -> Deformer {
        Deformer {
            id,
            name: name.into(),
            origin,
            offset: [0.0; 2],
            offsets: Track::default(),
            bones,
            stiffness: STIFFNESS,
            spine: Vec::new(),
            closed: false,
            ends: [0.0; 2],
            folds: false,
            start_on_top: false,
            ik: None,
            start_peg: None,
            start_bind: None,
            end_peg: None,
            above: None,
            off: false,
            always_visible: false,
            carried: None,
            pinned: None,
        }
    }

    /// A curve at rest, through `points` in their order.
    pub fn curve(id: DeformerId, name: impl Into<String>, points: &[[f64; 2]]) -> Deformer {
        let spine = points.iter().map(|at| Knot::at_rest(*at)).collect();
        Deformer { spine, origin: points.first().copied().unwrap_or_default(), ..Deformer::new(id, name, [0.0; 2], Vec::new()) }
    }

    /// An envelope at rest, through `points` in their order and back to the first.
    pub fn envelope(id: DeformerId, name: impl Into<String>, points: &[[f64; 2]]) -> Deformer {
        Deformer { closed: true, ..Deformer::curve(id, name, points) }
    }

    /// Whether it is of points, a curve or an envelope, and not a chain of bones.
    pub fn is_curve(&self) -> bool {
        !self.spine.is_empty() || self.closed
    }

    /// Whether it is an envelope: its points' line closes on itself.
    pub fn is_envelope(&self) -> bool {
        self.closed
    }

    /// What kind it is, in a word, and what its rest is called in its commands.
    pub fn kind(&self) -> (&'static str, &'static str) {
        match (self.is_envelope(), self.is_curve()) {
            (true, _) => ("an envelope", "envelope"),
            (false, true) => ("a curve", "curve"),
            (false, false) => ("a chain of bones", "bones"),
        }
    }

    /// The joints of the chain: where each bone starts, and after the last where it ends; of
    /// a curve, its points. With `frame` as they are posed there; without, at rest.
    pub fn joints(&self, frame: Option<u32>) -> Vec<Point> {
        if self.is_curve() {
            let offset = frame.map_or([0.0; 2], |frame| self.offset_at(frame));
            let moved = |knot: &Knot| frame.map_or([0.0; 2], |frame| knot.moved_at(frame));
            let place = |knot: &Knot| Point::new(knot.at[0] + moved(knot)[0] + offset[0], knot.at[1] + moved(knot)[1] + offset[1]);
            let mut points: Vec<Point> = self.spine.iter().map(place).collect();
            // As the pegs wired into its ports have its first and last points.
            if frame.is_some() && !self.closed {
                if let (Some(carried), Some(first)) = (self.carried, points.first_mut()) {
                    *first = carried.apply(*first);
                }
                if let (Some([x, y]), Some(last)) = (self.pinned, points.last_mut()) {
                    *last = Point::new(x, y);
                }
            }
            return points;
        }
        self.frames(frame).into_iter().map(|(start, _)| start).collect()
    }

    /// The line of a curve as points along it, a fixed number between each two of its own:
    /// smooth through them, each passed in the direction from the one before to the one
    /// after. An envelope's line goes on from its last point to its first, and is given
    /// without the first again at its end. With `frame` as it is posed there; without, at rest.
    pub fn line(&self, frame: Option<u32>) -> Vec<Point> {
        let knots = self.joints(frame);
        let count = knots.len();
        if count < 2 || (self.closed && count < 3) {
            return knots;
        }
        let ways = self.ways(frame);
        let stretches = if self.closed { count } else { count - 1 };
        let mut line = Vec::with_capacity(stretches * PIECES + 1);
        for at in 0..stretches {
            let next = (at + 1) % count;
            let (from, to, leaves, arrives) = (knots[at], knots[next], ways[at].1, ways[next].0);
            for piece in 0..PIECES {
                let t = piece as f64 / PIECES as f64;
                let (t2, t3) = (t * t, t * t * t);
                let (a, b, c, d) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2);
                line.push(Point::new(a * from.x + b * leaves.0 + c * to.x + d * arrives.0, a * from.y + b * leaves.1 + c * to.y + d * arrives.1));
            }
        }
        if !self.closed {
            line.push(knots[count - 1]);
        }
        line
    }

    /// The way the line passes through each of its points, as two speeds over one stretch:
    /// how it arrives and how it leaves. A point without handles is passed in the direction
    /// from the point before to the one after; one with handles as they say, turned and
    /// grown as its own move turns and grows the line ([`Deformer::own_carry`]). A point that
    /// is not moved keeps its handles as they are, whatever the others do (the user's word,
    /// 2026-10-15). On a frame the handles are first moved from their rest by as much as they
    /// are posed there.
    fn ways(&self, frame: Option<u32>) -> Vec<((f64, f64), (f64, f64))> {
        let (rest, posed) = (self.smooth(None), self.smooth(frame));
        let moved = self.moved(frame);
        let joints = self.joints(frame);
        let way = |(at, knot): (usize, &Knot)| {
            let bent = frame.filter(|_| knot.is_bent()).map(|frame| knot.bent_at(frame));
            // Without handles of its own it is passed smoothly: where it is moved, as the
            // points before and after it now lie; where it is not, as at rest.
            if knot.bend.is_none() && bent.is_none() {
                let way = if moved[at] { posed[at] } else { rest[at] };
                return (way, way);
            }
            // The handles at rest, its own or those of the smooth way, and how they are posed.
            let (bend, bent) = (knot.bend.unwrap_or_else(|| smooth_bend(rest[at])), bent.unwrap_or_default());
            let (into, out) = ([bend.into[0] + bent.into[0], bend.into[1] + bent.into[1]], [bend.out[0] + bent.out[0], bend.out[1] + bent.out[1]]);
            let (grown, (sin, cos)) = self.own_carry(frame, &joints, at);
            let carry = |[x, y]: [f64; 2], by: f64| ((x * cos - y * sin) * grown * by, (x * sin + y * cos) * grown * by);
            // A handle is a third of the speed, as a curve's control point is.
            (carry(into, -3.0), carry(out, 3.0))
        };
        self.spine.iter().enumerate().map(way).collect()
    }

    /// How a curve's point turns and grows its handles on `frame`, the curve's points as they
    /// are `posed` there: by as much as its own move turns and grows the line on each side of
    /// it, the two sides taken together; and at an open curve's start, as the peg wired into
    /// it turns it. Its own move is from where it would be without it, the curve's offset and
    /// the peg kept, the other points as they are posed. So a point that is not moved keeps
    /// its handles whatever the others do (the user's word, 2026-10-15), and one moved a little
    /// turns them a little. Turned by the whole turn of the line once moved at all, a point's
    /// handles jumped where it came back to its rest while the others were still away from
    /// theirs (HUHU's walk-down, Deformation-LEGL and LEGR, 2026-12-22).
    fn own_carry(&self, frame: Option<u32>, posed: &[Point], at: usize) -> (f64, (f64, f64)) {
        let (Some(frame), Some(knot), Some(is)) = (frame, self.spine.get(at), posed.get(at).copied()) else { return (1.0, (0.0, 1.0)) };
        let count = posed.len();
        let offset = self.offset_at(frame);
        let mut was = Point::new(knot.at[0] + offset[0], knot.at[1] + offset[1]);
        let mut pegged = 0.0;
        if let (false, 0, Some(carried)) = (self.closed, at, self.carried) {
            was = carried.apply(was);
            pegged = carried.m[1].atan2(carried.m[0]);
        }
        if !self.closed && at + 1 == count && self.pinned.is_some() {
            was = is;
        }
        let mut sides = Vec::with_capacity(2);
        if self.closed || at > 0 {
            let before = posed[(at + count - 1) % count];
            sides.push(((was.x - before.x, was.y - before.y), (is.x - before.x, is.y - before.y)));
        }
        if self.closed || at + 1 < count {
            let after = posed[(at + 1) % count];
            sides.push(((after.x - was.x, after.y - was.y), (after.x - is.x, after.y - is.y)));
        }
        let (mut turned, mut lengths, mut taken) = (0.0, (0.0, 0.0), 0.0);
        for (from, to) in sides {
            let (long, now) = (from.0.hypot(from.1), to.0.hypot(to.1));
            if long < 1e-9 || now < 1e-9 {
                continue;
            }
            let turn = to.1.atan2(to.0) - from.1.atan2(from.0);
            turned += turn.sin().atan2(turn.cos());
            lengths = (lengths.0 + long, lengths.1 + now);
            taken += 1.0;
        }
        let (grown, turned) = if taken == 0.0 { (1.0, 0.0) } else { (lengths.1 / lengths.0, turned / taken) };
        (grown, (turned + pegged).sin_cos())
    }

    /// Whether each point is somewhere else on `frame` than at rest.
    fn moved(&self, frame: Option<u32>) -> Vec<bool> {
        let (rest, posed) = (self.joints(None), self.joints(frame));
        rest.iter().zip(&posed).map(|(was, is)| (was.x - is.x).abs() > 1e-9 || (was.y - is.y).abs() > 1e-9).collect()
    }

    /// The smooth way through each point, as a speed over one stretch: in the direction from
    /// the point before to the one after.
    fn smooth(&self, frame: Option<u32>) -> Vec<(f64, f64)> {
        let knots = self.joints(frame);
        let (count, last) = (knots.len(), knots.len().saturating_sub(1));
        let way = |at: usize| {
            let (before, after) = if self.closed { ((at + last) % count, (at + 1) % count) } else { (at.saturating_sub(1), (at + 1).min(last)) };
            let stretches = if !self.closed && (at == 0 || at == last) { 1.0 } else { 2.0 };
            ((knots[after].x - knots[before].x) / stretches, (knots[after].y - knots[before].y) / stretches)
        };
        (0..count).map(way).collect()
    }

    /// The handles of a curve's point at rest, as they are shown: its own, or where it has
    /// none, those of the smooth way through it.
    pub fn handles(&self, knot: usize) -> Option<Bend> {
        let (into, out) = *self.ways(None).get(knot)?;
        Some(self.spine[knot].bend.unwrap_or(Bend { into: [-into.0 / 3.0, -into.1 / 3.0], out: [out.0 / 3.0, out.1 / 3.0] }))
    }

    /// The handles of a curve's point as they are shown on `frame`, each from the point where
    /// it is posed: turned and grown with the points, and moved as they are posed there.
    pub fn handles_at(&self, knot: usize, frame: u32) -> Option<Bend> {
        let (into, out) = *self.ways(Some(frame)).get(knot)?;
        Some(Bend { into: [-into.0 / 3.0, -into.1 / 3.0], out: [out.0 / 3.0, out.1 / 3.0] })
    }

    /// The handles a curve's point would have on `frame` if the line passed it smoothly there,
    /// in the direction from the point before to the one after as they are posed.
    pub fn smooth_handles_at(&self, knot: usize, frame: u32) -> Option<Bend> {
        self.smooth(Some(frame)).get(knot).copied().map(smooth_bend)
    }

    /// Pose the handles of a curve's point, to be shown as `shown` on `frame`: on every frame
    /// if neither the point nor its handles have keys, else as a key there. Where the point
    /// has keys and its handles had none, they get one on each of the point's, as they were,
    /// so that only this frame changes. A point the curve has not got is left alone.
    pub fn pose_bend(&mut self, knot: usize, frame: u32, shown: Bend) {
        if let Some(bent) = self.bend_for(knot, frame, shown) {
            self.set_bent(knot, frame, bent);
        }
    }

    /// How far the handles of a curve's point are to be moved from their rest to be shown as
    /// `shown` on `frame`: what [`Deformer::pose_bend`] keeps. `None` for a point the curve
    /// has not got.
    pub fn bend_for(&self, knot: usize, frame: u32, shown: Bend) -> Option<Bend> {
        let at_rest = self.handles(knot)?;
        // Back from how the handles are turned and grown with the point, to the rest.
        let (grown, (sin, cos)) = self.own_carry(Some(frame), &self.joints(Some(frame)), knot);
        let back = |[x, y]: [f64; 2], rest: [f64; 2]| [(x * cos + y * sin) / grown - rest[0], (y * cos - x * sin) / grown - rest[1]];
        Some(Bend { into: back(shown.into, at_rest.into), out: back(shown.out, at_rest.out) })
    }

    /// Put the handles of a curve's point back to those of its rest on `frame`, keyed or
    /// not as [`Deformer::pose_bend`] has it.
    pub fn rest_bend(&mut self, knot: usize, frame: u32) {
        if knot < self.spine.len() {
            self.set_bent(knot, frame, Bend::default());
        }
    }

    fn set_bent(&mut self, knot: usize, frame: u32, bent: Bend) {
        // The handles as they are shown on each of the point's keys, held there as they are:
        // a point that is not moved keeps them, whatever the others do since.
        let first = self.spine[knot].bends_into.is_empty() && !self.spine[knot].moves.is_empty();
        let shown: Vec<Bend> = match first {
            true => {
                let frames: Vec<u32> = self.spine[knot].moves.keys().iter().map(|key| key.frame).collect();
                let held = |frame: u32| self.handles_at(knot, frame).and_then(|shown| self.bend_for(knot, frame, shown));
                frames.into_iter().map(|frame| held(frame).unwrap_or(self.spine[knot].bent)).collect()
            }
            false => Vec::new(),
        };
        let knot = &mut self.spine[knot];
        if knot.moves.is_empty() && knot.bends_into.is_empty() {
            knot.bent = bent;
            return;
        }
        if knot.bends_into.is_empty() {
            for (key, was) in knot.moves.keys().to_vec().into_iter().zip(shown) {
                for (track, value) in [(&mut knot.bends_into, was.into), (&mut knot.bends_out, was.out)] {
                    track.set(key.frame, value);
                    if let Some(made) = track.key_mut(key.frame) {
                        (made.into, made.out) = (key.into, key.out);
                    }
                }
            }
        }
        knot.bends_into.set(frame, bent.into);
        knot.bends_out.set(frame, bent.out);
    }

    /// Put a point into a curve after the one at `after`, at `at` or else on the line half
    /// way to the next. It is moved, on each frame, by as much as the two beside it are
    /// between them, so the posed line keeps its shape.
    pub fn insert_knot(&mut self, after: usize, at: Option<[f64; 2]>) {
        let count = self.spine.len();
        if after >= count || (!self.closed && after + 1 >= count) {
            return;
        }
        let next = (after + 1) % count;
        let at = at.unwrap_or_else(|| self.line(None).get(after * PIECES + PIECES / 2).map_or(self.spine[after].at, |at| [at.x, at.y]));
        let (before, beyond) = (&self.spine[after], &self.spine[next]);
        let between = |frame: u32| {
            let (a, b) = (before.moved_at(frame), beyond.moved_at(frame));
            [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
        };
        let mut knot = Knot { moved: [(before.moved[0] + beyond.moved[0]) / 2.0, (before.moved[1] + beyond.moved[1]) / 2.0], ..Knot::at_rest(at) };
        let frames: BTreeSet<u32> = before.moves.keys().iter().chain(beyond.moves.keys()).map(|key| key.frame).collect();
        for frame in frames {
            knot.moves.set(frame, between(frame));
        }
        (knot.reach, knot.fade) = ((before.reach + beyond.reach) / 2.0, (before.fade + beyond.fade) / 2.0);
        self.spine.insert(after + 1, knot);
    }

    /// Take a point out of a curve. A curve keeps two points and an envelope three.
    pub fn remove_knot(&mut self, knot: usize) {
        if knot < self.spine.len() && self.spine.len() > if self.closed { 3 } else { 2 } {
            self.spine.remove(knot);
            self.origin = self.spine.first().map_or(self.origin, |first| first.at);
        }
    }

    /// The places that have two circles: of a chain the joints between two bones, by the
    /// place of the bone that starts there; of a curve every point.
    pub fn circled(&self) -> std::ops::Range<usize> {
        if self.is_curve() { 0..self.spine.len() } else { 1..self.bones.len().max(1) }
    }

    /// The radii of the two circles at a place: a joint's `round` and `fade`, or a curve's
    /// point's `reach` and `fade`.
    pub fn circles(&self, at: usize) -> [f64; 2] {
        match (self.spine.get(at), self.bones.get(at)) {
            (Some(knot), _) => [knot.reach, knot.fade],
            (None, Some(bone)) => [bone.round, bone.fade],
            (None, None) => [0.0; 2],
        }
    }

    /// Set the radii of the two circles at a place. The second is never less than the first.
    pub fn set_circles(&mut self, at: usize, [inner, outer]: [f64; 2]) {
        let outer = outer.max(inner);
        if let Some(knot) = self.spine.get_mut(at) {
            (knot.reach, knot.fade) = (inner, outer);
        } else if let Some(bone) = self.bones.get_mut(at) {
            (bone.round, bone.fade) = (inner, outer);
        }
    }

    /// Move a point of a curve to `to` on `frame`: on every frame if it has no keys, else as
    /// a key there. A point the curve has not got is left alone.
    pub fn pose_knot(&mut self, knot: usize, frame: u32, to: [f64; 2]) {
        let offset = self.offset_at(frame);
        if let Some(knot) = self.spine.get_mut(knot) {
            let moved = [to[0] - knot.at[0] - offset[0], to[1] - knot.at[1] - offset[1]];
            if knot.moves.is_empty() { knot.moved = moved } else { knot.moves.set(frame, moved) }
        }
    }

    /// How a point of the deformer is carried from its rest to its pose on `frame`, as a
    /// transform of its space: what lies at the point at rest goes where the pose has it,
    /// turned as the bone that ends there (or the first, at the chain's start) or the point's
    /// handle is turned, and grown as that bone is stretched. A curve grows nothing it carries:
    /// it stretches what it bends along its line and never across it, so a fist grown with the
    /// line would be larger than the forearm it hangs from (the user's word of 2026-12-04; a
    /// handle's length grew nothing before, 2026-10-30). A handle is
    /// the one the line arrives by, or at an open curve's start the one it leaves by; turned
    /// from its rest, by a pose or with its point, so what follows it starts where it was
    /// set up. `point` `None` is the last. `None` where there is no such point.
    pub fn carry(&self, point: Option<usize>, frame: u32) -> Option<Affine> {
        let (rest, posed) = (self.joints(None), self.joints(Some(frame)));
        let point = point.unwrap_or(rest.len().checked_sub(1)?);
        let (from, to) = (*rest.get(point)?, *posed.get(point)?);
        let (turned, grown) = if self.is_curve() {
            let grown = 1.0;
            let handle = |(into, out): ((f64, f64), (f64, f64))| if point == 0 && !self.closed { out } else { into };
            let (_, (sin, cos)) = carried(handle(self.ways(None)[point]), handle(self.ways(Some(frame))[point]));
            (sin.atan2(cos), grown)
        } else {
            // The bone that ends at the joint, or the first where the chain starts.
            let bone = point.saturating_sub(1);
            let (was, is) = (self.frames(None), self.frames(Some(frame)));
            let grown = if point == 0 { 1.0 } else { self.posed(frame).get(bone).map_or(1.0, |(_, stretch)| *stretch) };
            (is.get(bone).map_or(0.0, |is| is.1) - was.get(bone).map_or(0.0, |was| was.1), grown)
        };
        Some(Affine::translate(to.x, to.y).mul(&Affine::rotate(turned)).mul(&Affine::scale(grown)).mul(&Affine::translate(-from.x, -from.y)))
    }

    /// For each bone, where it starts and the angle it lies at, in radians; and last the end
    /// of the chain.
    fn frames(&self, frame: Option<u32>) -> Vec<(Point, f64)> {
        let (at, angle) = frame.map_or((Point::new(self.origin[0], self.origin[1]), 0.0), |frame| self.start_at(frame));
        let posed = frame.map_or_else(|| vec![(0.0, 1.0); self.bones.len()], |frame| self.posed(frame));
        walk(at, angle, &self.bones, &posed)
    }

    /// Where the chain starts on `frame`, moved from its rest by its offset and carried by the
    /// peg wired into its start; and the angle, in radians, its first bone is laid from.
    fn start_at(&self, frame: u32) -> (Point, f64) {
        let offset = self.offset_at(frame);
        let at = Point::new(self.origin[0] + offset[0], self.origin[1] + offset[1]);
        self.carried.map_or((at, 0.0), |carried| (carried.apply(at), carried.m[1].atan2(carried.m[0])))
    }

    /// Each bone's turn from its rest, in degrees, and its stretch, on `frame`: as they are keyed,
    /// or where IK is on, as it turns and grows the bones up to its joint.
    pub fn posed(&self, frame: u32) -> Vec<(f64, f64)> {
        let mut posed: Vec<(f64, f64)> = self.bones.iter().map(|bone| (bone.turn_at(frame), bone.stretch_at(frame))).collect();
        let Some(ik) = self.ik.as_ref().filter(|ik| ik.on_at(frame) && !self.is_curve()) else { return posed };
        let reaching = ik.point.unwrap_or(self.bones.len()).min(self.bones.len());
        if reaching == 0 {
            return posed;
        }
        let (start, laid) = self.start_at(frame);
        let goal = ik.goal_at(frame);
        let goal = Point::new(goal[0], goal[1]);
        let mut joints: Vec<Point> = walk(start, laid, &self.bones, &posed).into_iter().map(|(at, _)| at).take(reaching + 1).collect();
        let mut lengths: Vec<f64> = self.bones[..reaching].iter().zip(&posed).map(|(bone, (_, stretch))| bone.length * stretch).collect();
        let (far, reach) = ((goal.x - start.x).hypot(goal.y - start.y), lengths.iter().sum::<f64>());
        if ik.stretch && far > reach && reach > 1e-9 {
            let grown = far / reach;
            lengths.iter_mut().for_each(|length| *length *= grown);
            posed[..reaching].iter_mut().for_each(|(_, stretch)| *stretch *= grown);
        }
        solve(&mut joints, &lengths, goal, ik.flip_at(frame));
        // The turns back from where the joints are: each bone's angle from the one before, less
        // its rest, the nearest way round to its own turn, so a turn keyed past a full circle
        // stays as near it as it can.
        let mut before = laid.to_degrees();
        for (at, bone) in self.bones[..reaching].iter().enumerate() {
            let (from, to) = (joints[at], joints[at + 1]);
            let angle = if (to.x - from.x).hypot(to.y - from.y) > 1e-12 {
                (to.y - from.y).atan2(to.x - from.x).to_degrees()
            } else {
                before + bone.rest_angle + posed[at].0
            };
            let turn = angle - before - bone.rest_angle;
            let own = posed[at].0;
            posed[at].0 = own + (turn - own + 180.0).rem_euclid(360.0) - 180.0;
            before = angle;
        }
        posed
    }

    /// The deformer on `frame`, in the units of a layer that has `density` drawing pixels to
    /// a scene unit: what moves the pixels of that layer's drawings.
    pub fn warp(&self, frame: u32, density: f64) -> Warp {
        if self.is_curve() {
            let scaled = |line: Vec<Point>| line.into_iter().map(|at| Point::new(at.x * density, at.y * density)).collect();
            let reach = self.spine.iter().map(|knot| (knot.reach * density, knot.fade * density)).collect();
            let ends = self.ends.map(|end| end * density);
            let (rest, posed): (Vec<Point>, Vec<Point>) = (scaled(self.line(None)), scaled(self.line(Some(frame))));
            let ((rest_across, rest_turn), (posed_across, posed_turn)) = (lay(&rest), lay(&posed));
            let folds = self.folds;
            let spine = Some(Spine { rest, posed, reach, closed: self.closed, ends, rest_across, posed_across, rest_turn, posed_turn, folds });
            return Warp { bones: Vec::new(), stiffness: self.stiffness, spine, through: None, first: None, start_on_top: self.start_on_top };
        }
        let (rest, posed, stretches) = (self.frames(None), self.frames(Some(frame)), self.posed(frame));
        let place = |(at, angle): (Point, f64)| Affine::translate(at.x * density, at.y * density).mul(&Affine::rotate(angle));
        let bones = self.bones.iter().enumerate().map(|(at, bone)| {
            let (start, end) = (rest[at].0, rest[at + 1].0);
            // Stretched along the bone, in the bone's own space.
            let stretch = stretches[at].1;
            let along = Affine { m: [stretch, 0.0, 0.0, 1.0, 0.0, 0.0] };
            // From the rest to the bone's own space, and from there to where it is posed.
            let carry = place(rest[at]).inverse().map_or(Affine::IDENTITY, |back| place(posed[at]).mul(&along).mul(&back));
            // The same stretch where the bone lies at rest: c²s + s², cs(s − 1), s²s + c².
            let (sin, cos) = rest[at].1.sin_cos();
            let across = cos * sin * (stretch - 1.0);
            WarpBone {
                start: Point::new(start.x * density, start.y * density),
                end: Point::new(end.x * density, end.y * density),
                carry,
                hold: bone.hold,
                stretched: [cos * cos * stretch + sin * sin, across, across, sin * sin * stretch + cos * cos],
                turned: posed[at].1 - rest[at].1,
                round: bone.round * density,
                fade: bone.fade * density,
                pull: bone.pull,
                crease: bone.crease,
                across: {
                    // Square to the way the chain runs through the joint: between the two bones.
                    let through = (rest[at.saturating_sub(1)].1 + rest[at].1) / 2.0;
                    (-through.sin(), through.cos())
                },
            }
        });
        Warp { bones: bones.collect(), stiffness: self.stiffness, spine: None, through: None, first: None, start_on_top: self.start_on_top }
    }

    /// How far the chain's start is moved from its rest on `frame`.
    pub fn offset_at(&self, frame: u32) -> [f64; 2] {
        self.offsets.at(frame, true).unwrap_or(self.offset)
    }

    /// Move the chain's start from its rest: on every frame if the offset has no keys, else
    /// as a key on `frame`.
    pub fn pose_offset(&mut self, frame: u32, offset: [f64; 2]) {
        if self.offsets.is_empty() { self.offset = offset } else { self.offsets.set(frame, offset) }
    }

    /// Turn a bone from its rest: on every frame if its turn has no keys, else as a key on
    /// `frame`. A bone the chain has not got is left alone.
    pub fn pose_turn(&mut self, bone: usize, frame: u32, turn: f64) {
        if let Some(bone) = self.bones.get_mut(bone) {
            if bone.turns.is_empty() { bone.turn = turn } else { bone.turns.set(frame, turn) }
        }
    }

    /// Stretch a bone, to a part of its length at rest: on every frame if its length has no
    /// keys, else as a key on `frame`.
    pub fn pose_stretch(&mut self, bone: usize, frame: u32, stretch: f64) {
        if let Some(bone) = self.bones.get_mut(bone) {
            if bone.stretches.is_empty() { bone.stretch = stretch } else { bone.stretches.set(frame, stretch) }
        }
    }

    /// The chain with its rest laid through `joints`: where it starts, then where each bone
    /// ends. The bones it has keep their poses; those it gains are at rest, and no bone is
    /// shorter than `shortest`.
    pub fn with_rest_joints(&self, joints: &[Point], shortest: f64) -> Deformer {
        let mut laid = self.clone();
        let Some(first) = joints.first() else { return laid };
        laid.origin = [first.x, first.y];
        // A curve is laid through the points themselves; those it has keep how they are moved.
        if self.is_curve() {
            let mut was = std::mem::take(&mut laid.spine).into_iter();
            laid.spine = joints.iter().map(|at| was.next().map_or(Knot::at_rest([at.x, at.y]), |knot| Knot { at: [at.x, at.y], ..knot })).collect();
            return laid;
        }
        let (mut was, mut before) = (std::mem::take(&mut laid.bones).into_iter(), 0.0f64);
        for ends in joints.windows(2) {
            let (along, up) = (ends[1].x - ends[0].x, ends[1].y - ends[0].y);
            let (angle, length) = (up.atan2(along).to_degrees(), along.hypot(up).max(shortest));
            // The angle from the bone before, the short way round.
            let rest_angle = (angle - before + 180.0).rem_euclid(360.0) - 180.0;
            laid.bones.push(match was.next() {
                Some(bone) => Bone { rest_angle, length, ..bone },
                None => Bone::at_rest(rest_angle, length),
            });
            before = angle;
        }
        laid
    }

    /// The chain with one joint less: `joint` 0 is where it starts, and each one after is
    /// where a bone ends. The first joint taken away, the chain starts at the first bone's
    /// end; the last, it ends at the last bone's start; one between, the bone that ends there
    /// reaches to the end of the bone that started there, which goes, with its pose and what
    /// was set of the joint. The other bones lie as they did and keep their poses. `None` for
    /// a curve, for a chain of one bone, and for a joint the chain has not.
    pub fn without_joint(&self, joint: usize) -> Option<Deformer> {
        if self.is_curve() || self.bones.len() < 2 || joint > self.bones.len() {
            return None;
        }
        let mut joints = self.joints(None);
        joints.remove(joint);
        let mut less = self.clone();
        // The bone that goes: the one that started at the joint, or the last for the last joint.
        less.bones.remove(joint.min(self.bones.len() - 1));
        Some(less.with_rest_joints(&joints, 0.0))
    }

    /// The frames on which the pose has a key, of any of its values.
    pub fn key_frames(&self) -> BTreeSet<u32> {
        self.key_frames_of(None)
    }

    /// The frames on which the pose has a key: of any of its values, or of the one named.
    pub fn key_frames_of(&self, value: Option<PoseValue>) -> BTreeSet<u32> {
        let mut frames = BTreeSet::new();
        let mut pose = self.clone();
        each_pose_track!(&mut pose, value, |track, _rest| frames.extend(track.keys().iter().map(|key| key.frame)));
        frames
    }

    /// Key the pose on `frame`, as it is there: every bone's turn and length, and the chain's
    /// offset; of a curve every point and both its handles; the IK's switch and goal, where
    /// the chain has IK.
    ///
    /// A point whose handles were never posed is passed smoothly, its handles following the
    /// points beside it. Keyed, they are its own: they are keyed as they are shown here and
    /// on each frame the point has a key, as a first drag of them does, so that no keyed frame
    /// looks otherwise (the user's, 2026-12-09: the handles were left out until handled, and
    /// a frame keyed before then changed with them).
    pub fn key_all(&mut self, frame: u32) {
        let offset = self.offsets.at(frame, true).unwrap_or(self.offset);
        self.offsets.set(frame, offset);
        for bone in &mut self.bones {
            let (turn, stretch) = (bone.turn_at(frame), bone.stretch_at(frame));
            bone.turns.set(frame, turn);
            bone.stretches.set(frame, stretch);
        }
        // The handles of each point, worked out before any is keyed: on each frame to key, with
        // the eases of the point's key there.
        let held = |knot: usize, frame: u32| self.handles_at(knot, frame).and_then(|shown| self.bend_for(knot, frame, shown));
        let handles: Vec<Vec<(u32, Bend, Option<(Interp, Interp)>)>> = (0..self.spine.len())
            .map(|at| {
                let knot = &self.spine[at];
                if knot.is_bent() || knot.bend.is_some() {
                    return vec![(frame, knot.bent_at(frame), None)];
                }
                let keys = knot.moves.keys().iter().filter(|key| key.frame != frame).map(|key| (key.frame, Some((key.into, key.out))));
                keys.chain([(frame, None)]).map(|(on, key)| (on, held(at, on).unwrap_or(knot.bent), key)).collect()
            })
            .collect();
        for (knot, handles) in self.spine.iter_mut().zip(handles) {
            knot.moves.set(frame, knot.moved_at(frame));
            for (on, bent, key) in handles {
                for (track, value) in [(&mut knot.bends_into, bent.into), (&mut knot.bends_out, bent.out)] {
                    track.set(on, value);
                    if let (Some(eases), Some(made)) = (key, track.key_mut(on)) {
                        (made.into, made.out) = eases;
                    }
                }
            }
        }
        if let Some(ik) = &mut self.ik {
            let (on, goal, flip) = (ik.on_at(frame), ik.goal_at(frame), ik.flip_at(frame));
            ik.ons.set(frame, on);
            ik.flips.set(frame, flip);
            ik.hold();
            ik.goals.set(frame, goal);
        }
    }

    /// After a value was keyed on `frame` for the first time, it is keyed on each other frame
    /// `before` had keys on, as it was there, so those keyed poses stay as they were (the
    /// user's, 2026-12-09: a value first keyed on a later frame took the first frame with it,
    /// which was then left without a key). Handles a point had never posed are keyed as they
    /// were shown, as [`Deformer::key_all`] keys them.
    pub fn hold_first_keys(&mut self, before: &Deformer, frame: u32) {
        let frames: Vec<u32> = before.key_frames().into_iter().filter(|other| *other != frame).collect();
        if frames.is_empty() {
            return;
        }
        let first = |value: &PoseValue| before.key_frames_of(Some(*value)).is_empty() && !self.key_frames_of(Some(*value)).is_empty();
        let firsts: Vec<PoseValue> = self.pose_values().into_iter().filter(first).collect();
        for value in firsts {
            if let PoseValue::BentInto(knot) | PoseValue::BentOut(knot) = value {
                let into = matches!(value, PoseValue::BentInto(_));
                let was = &before.spine[knot];
                let smooth = !was.is_bent() && was.bend.is_none();
                let held = |on: u32| match smooth {
                    true => before.handles_at(knot, on).and_then(|shown| before.bend_for(knot, on, shown)).unwrap_or(was.bent),
                    false => was.bent,
                };
                let point = &mut self.spine[knot];
                let track = if into { &mut point.bends_into } else { &mut point.bends_out };
                for on in &frames {
                    if track.key(*on).is_none() {
                        let bent = held(*on);
                        track.set(*on, if into { bent.into } else { bent.out });
                    }
                }
                continue;
            }
            // Its still value is what it was on every frame, being unkeyed before.
            each_pose_track!(self, Some(value), |track, rest| for on in &frames {
                if track.key(*on).is_none() {
                    let was = *rest;
                    track.set(*on, was);
                }
            });
        }
    }

    /// Take the keys on `frame` away. A value that loses its last key stays as that key had
    /// it.
    pub fn remove_keys(&mut self, frame: u32) {
        self.remove_keys_of(frame, None);
    }

    /// [`Deformer::remove_keys`], of every value or of the one named.
    pub fn remove_keys_of(&mut self, frame: u32, value: Option<PoseValue>) {
        each_pose_track!(self, value, |track, rest| if let (Some(key), true) = (track.remove(frame), track.is_empty()) {
            *rest = key.value;
        });
    }

    /// Move the keys on `from` to `to`, over any that are there.
    pub fn move_keys(&mut self, from: u32, to: u32) {
        self.move_keys_of(from, to, None);
    }

    /// [`Deformer::move_keys`], of every value or of the one named.
    pub fn move_keys_of(&mut self, from: u32, to: u32, value: Option<PoseValue>) {
        each_pose_track!(self, value, |track, _rest| track.move_key(from, to));
    }

    /// Whether any value of the pose moves on after `frame`, towards a later key of its own.
    pub fn moves_after(&self, frame: u32) -> bool {
        self.moves_after_of(frame, None)
    }

    /// [`Deformer::moves_after`], of any value or of the one named.
    pub fn moves_after_of(&self, frame: u32, value: Option<PoseValue>) -> bool {
        let mut moves = false;
        let mut pose = self.clone();
        each_pose_track!(&mut pose, value, |track, _rest| moves |= track.moves_after(frame));
        moves
    }

    /// How the keys on `frame` ease, in and out: those of the first value that has a key there.
    pub fn interp(&self, frame: u32) -> Option<(Interp, Interp)> {
        self.interp_of(frame, None)
    }

    /// [`Deformer::interp`], of the first value that has a key there or of the one named.
    pub fn interp_of(&self, frame: u32, value: Option<PoseValue>) -> Option<(Interp, Interp)> {
        let mut found = None;
        let mut pose = self.clone();
        each_pose_track!(&mut pose, value, |track, _rest| found = found.or(track.key(frame).map(|key| (key.into, key.out))));
        found
    }

    /// Set how the keys on `frame` ease; a side that is `None` stays as it is.
    pub fn set_interp(&mut self, frame: u32, into: Option<Interp>, out: Option<Interp>) {
        self.set_interp_of(frame, None, into, out);
    }

    /// [`Deformer::set_interp`], of every value or of the one named.
    pub fn set_interp_of(&mut self, frame: u32, value: Option<PoseValue>, into: Option<Interp>, out: Option<Interp>) {
        each_pose_track!(self, value, |track, _rest| if let Some(key) = track.key_mut(frame) {
            (key.into, key.out) = (into.unwrap_or(key.into), out.unwrap_or(key.out));
        });
    }

    /// The values of the pose that can be keyed, in order: the chain's offset, each bone's
    /// turn and length; each point of a curve, and the handles of those that have them; the IK's
    /// switch and goal.
    pub fn pose_values(&self) -> Vec<PoseValue> {
        let mut values = Vec::new();
        if !self.bones.is_empty() {
            values.push(PoseValue::Offset);
        }
        for bone in 0..self.bones.len() {
            values.extend([PoseValue::Turn(bone), PoseValue::Stretch(bone)]);
        }
        for (at, knot) in self.spine.iter().enumerate() {
            values.push(PoseValue::Moved(at));
            if knot.is_bent() || !knot.bends_into.is_empty() {
                values.extend([PoseValue::BentInto(at), PoseValue::BentOut(at)]);
            }
        }
        if self.ik.is_some() {
            values.extend([PoseValue::Ik, PoseValue::Goal, PoseValue::Flip]);
        }
        values
    }

    /// Whether anything of the deformer has keys.
    pub fn is_animated(&self) -> bool {
        let bones = self.bones.iter().any(|bone| !bone.turns.is_empty() || !bone.stretches.is_empty());
        let ik = self.ik.as_ref().is_some_and(|ik| !ik.ons.is_empty() || !ik.goals.is_empty() || !ik.flips.is_empty());
        !self.offsets.is_empty() || bones || ik || self.spine.iter().flat_map(|knot| knot.tracks()).any(|track| !track.is_empty())
    }
}

/// For each bone, from `at`, where it starts and the angle it lies at, in radians, each turned
/// and stretched as `posed` says, the first from `angle`; and last the end of the chain.
fn walk(mut at: Point, mut angle: f64, bones: &[Bone], posed: &[(f64, f64)]) -> Vec<(Point, f64)> {
    let mut frames = Vec::with_capacity(bones.len() + 1);
    for (bone, (turn, stretch)) in bones.iter().zip(posed) {
        angle += (bone.rest_angle + turn).to_radians();
        frames.push((at, angle));
        let length = bone.length * stretch;
        at = Point::new(at.x + length * angle.cos(), at.y + length * angle.sin());
    }
    frames.push((at, angle));
    frames
}

/// Move `joints`, a chain's start and the ends of the bones of `lengths` as they are posed,
/// so that the last lies on `goal`, or as near it as the bones reach, the start staying. One
/// bone points at the goal. Two are turned exactly, the joint between them staying on the side
/// it is on, where they lie straight turned on, and with `flip` on the other side. More are drawn to the goal and
/// back to the start in turn (FABRIK) from where they are, so they bend as they were bent.
fn solve(joints: &mut [Point], lengths: &[f64], goal: Point, flip: bool) {
    let start = joints[0];
    let way = |from: Point, to: Point, fallback: (f64, f64)| {
        let (x, y) = (to.x - from.x, to.y - from.y);
        let length = x.hypot(y);
        if length > 1e-12 { (x / length, y / length) } else { fallback }
    };
    let along = |from: Point, (x, y): (f64, f64), length: f64| Point::new(from.x + x * length, from.y + y * length);
    let far = (goal.x - start.x).hypot(goal.y - start.y);
    let reach: f64 = lengths.iter().sum();
    // Of the first bone as it lies, for a goal on the start.
    let first = way(start, joints[1], (1.0, 0.0));
    let towards = way(start, goal, first);
    if far >= reach || lengths.len() == 1 {
        let mut at = start;
        for (joint, length) in joints[1..].iter_mut().zip(lengths) {
            at = along(at, towards, *length);
            *joint = at;
        }
        return;
    }
    if let [a, b] = *lengths {
        // The joint's side: as the two bones bend, or turned on where they lie straight; the
        // other side where `flip` says.
        let (bent_x, bent_y) = (joints[1].x - start.x, joints[1].y - start.y);
        let (end_x, end_y) = (joints[2].x - start.x, joints[2].y - start.y);
        let cross = bent_x * end_y - bent_y * end_x;
        let side = if cross.abs() > 1e-9 * a * b { -cross.signum() } else { -1.0 };
        let side = if flip { -side } else { side };
        // The law of cosines: the angle at the start between the goal and the first bone.
        let cos = ((a * a + far * far - b * b) / (2.0 * a * far.max(1e-12))).clamp(-1.0, 1.0);
        let turned = side * cos.acos();
        let (sin, cos) = turned.sin_cos();
        let elbow = (towards.0 * cos - towards.1 * sin, towards.0 * sin + towards.1 * cos);
        joints[1] = along(start, elbow, a);
        joints[2] = along(joints[1], way(joints[1], goal, elbow), b);
        return;
    }
    let last = joints.len() - 1;
    for _ in 0..IK_PASSES {
        joints[last] = goal;
        for at in (0..last).rev() {
            let back = way(joints[at + 1], joints[at], (-towards.0, -towards.1));
            joints[at] = along(joints[at + 1], back, lengths[at]);
        }
        joints[0] = start;
        for at in 0..last {
            let on = way(joints[at], joints[at + 1], towards);
            joints[at + 1] = along(joints[at], on, lengths[at]);
        }
        if (joints[last].x - goal.x).hypot(joints[last].y - goal.y) < IK_NEAR {
            break;
        }
    }
}

/// The handles of the smooth `way` through a point: a third of the speed, each way.
fn smooth_bend(way: (f64, f64)) -> Bend {
    Bend { into: [-way.0 / 3.0, -way.1 / 3.0], out: [way.0 / 3.0, way.1 / 3.0] }
}

/// How the smooth way through a point has grown and turned from the rest to the pose, as the
/// handles do with it: by how much, and the sine and cosine of the angle.
fn carried(was: (f64, f64), is: (f64, f64)) -> (f64, (f64, f64)) {
    let (length, turned) = (was.0.hypot(was.1), is.1.atan2(is.0) - was.1.atan2(was.0));
    let grown = if length > 1e-9 { is.0.hypot(is.1) / length } else { 1.0 };
    if length > 1e-9 && grown > 1e-9 { (grown, turned.sin_cos()) } else { (1.0, (0.0, 1.0)) }
}

impl Warp {
    /// A number that is the same for the same warp, and with near certainty another for
    /// another: what a compositor keeps a bent drawing under.
    pub fn key(&self) -> u64 {
        let of = |bone: &WarpBone| {
            [bone.start.x, bone.start.y, bone.end.x, bone.end.y, bone.hold, bone.turned, bone.round, bone.fade, bone.pull, bone.crease]
                .into_iter()
                .chain(bone.carry.m)
        };
        let spine = self.spine.iter().flat_map(|spine| spine.rest.iter().chain(&spine.posed)).flat_map(|at| [at.x, at.y]);
        let reach =
            self.spine.iter().flat_map(|spine| spine.reach.iter().copied().chain([(spine.ends[0], spine.ends[1])])).flat_map(|(reach, fade)| [reach, fade]);
        let through = self.through.iter().flat_map(|to| to.m);
        let first = self.first.iter().map(|first| f64::from_bits(first.key()));
        let folds = self.spine.iter().map(|spine| if spine.folds { 1.0 } else { 0.0 }).chain([if self.start_on_top { 1.0 } else { 0.0 }]);
        let numbers = self.bones.iter().flat_map(of).chain([self.stiffness]).chain(spine).chain(reach).chain(folds).chain(through).chain(first);
        numbers.fold(0xcbf2_9ce4_8422_2325u64, |sum, number| {
            number.to_bits().to_le_bytes().iter().fold(sum, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
        })
    }

    /// A number that is the same for warps that are the same at rest, however each is posed,
    /// and with near certainty another for others: what [`Warp::order`] and [`Warp::resting`]
    /// go by, so that what they say of a point can be kept from one pose to the next.
    pub fn rest_key(&self) -> u64 {
        let bones = self.bones.iter().flat_map(|bone| [bone.start.x, bone.start.y, bone.end.x, bone.end.y, bone.hold]);
        let spine = self.spine.iter().flat_map(|spine| spine.rest.iter()).flat_map(|at| [at.x, at.y]);
        let closed = self.spine.iter().map(|spine| if spine.closed { 1.0 } else { 0.0 });
        let through = self.through.iter().flat_map(|to| to.m);
        let flags = [f64::from(u8::from(self.start_on_top)), f64::from(u8::from(self.first.is_some())), self.bones.len() as f64];
        let numbers = bones.chain([self.stiffness]).chain(spine).chain(closed).chain(through).chain(flags);
        numbers.fold(0x84222325cbf29ce4u64, |sum, number| {
            number.to_bits().to_le_bytes().iter().fold(sum, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
        })
    }

    /// Where a point of the drawing lies against the curve at rest, which is the same however
    /// the curve is posed: kept, it is given to [`Warp::apply_resting`] in place of finding it
    /// again on every pose. `None` where it can't be kept: for a chain of bones or an envelope,
    /// and for a warp after another, where the point comes to it moved by the other's pose.
    pub fn resting(&self, at: Point) -> Option<Resting> {
        let spine = self.spine.as_ref().filter(|spine| !spine.closed && self.first.is_none())?;
        Some(Resting(rest_place(spine, self.own(at))))
    }

    /// Where a point of the drawing goes, as [`Warp::apply`] says, from where it lies against
    /// the curve at rest ([`Warp::resting`], of this warp at rest).
    pub fn apply_resting(&self, at: Point, resting: Resting) -> Point {
        match self.spine.as_ref().filter(|spine| !spine.closed && self.first.is_none()) {
            Some(spine) => self.in_own_space(at, |at| along_from(spine, at, resting.0)),
            None => self.apply(at),
        }
    }

    /// A point of the drawing in this warp's own space, where the drawing is of another.
    fn own(&self, at: Point) -> Point {
        match self.through.and_then(|to| Some((to, to.inverse()?))) {
            Some((to, _)) => to.apply(at),
            None => at,
        }
    }

    /// A point of the drawing moved by `bend` in this warp's own space, and brought back.
    fn in_own_space(&self, at: Point, bend: impl FnOnce(Point) -> Point) -> Point {
        match self.through.and_then(|to| Some((to, to.inverse()?))) {
            Some((to, back)) => back.apply(bend(to.apply(at))),
            None => bend(at),
        }
    }

    /// Whether it leaves every point where it is.
    pub fn is_still(&self) -> bool {
        let near = |(a, b): (&Point, &Point)| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9;
        self.spine.as_ref().is_none_or(|spine| spine.rest.iter().zip(&spine.posed).all(near))
            && self.bones.iter().all(|bone| bone.carry.m.iter().zip(Affine::IDENTITY.m).all(|(a, b)| (a - b).abs() < 1e-12))
            && self.first.as_ref().is_none_or(|first| first.is_still())
    }

    /// Which of two points of the drawing that the warp puts in one place is on top: the one
    /// whose number is less. It is how far along the line or the chain the point lies at
    /// rest, its end on top or its start ([`Deformer::start_on_top`]). Of an envelope, or a
    /// warp of nothing, every point is level.
    pub fn order(&self, at: Point) -> f64 {
        let at = self.through.map_or(at, |to| to.apply(at));
        let place = match &self.spine {
            Some(spine) if spine.closed => None,
            Some(spine) => placed(&spine.rest, &spine.rest_across, at).map(|(piece, part, _)| piece as f64 + part),
            None => self.along_chain(at),
        };
        place.map_or(0.0, |place| if self.start_on_top { place } else { -place })
    }

    /// How much of what a curve or an envelope does a point of the drawing takes, from 0 to 1,
    /// as its circles say: what [`Warp::apply`] moves it by, as a part of all the line's move.
    /// `None` for a chain of bones, which [`Warp::shares`] says of.
    pub fn taken(&self, at: Point) -> Option<f64> {
        let spine = self.spine.as_ref()?;
        let at = self.through.map_or(at, |to| to.apply(at));
        if spine.closed {
            return Some(if spine.rest.len() < 3 { 1.0 } else { held(spine, at) });
        }
        let pieces = spine.rest.len().checked_sub(1).filter(|pieces| *pieces > 0)?;
        let Some((piece, part, side)) = placed(&spine.rest, &spine.rest_across, at) else { return Some(1.0) };
        let mix = part.clamp(0.0, 1.0);
        let piece = piece.min(pieces - 1);
        let past = (part - mix) * (spine.rest[piece + 1].x - spine.rest[piece].x).hypot(spine.rest[piece + 1].y - spine.rest[piece].y);
        Some(taken(spine, piece, mix, side.hypot(past)))
    }

    /// Whether the warp turns the drawing over itself at a point: a little square there comes
    /// out the other way round, as where it folds.
    pub fn turns_over(&self, at: Point) -> bool {
        const STEP: f64 = 0.5;
        let (o, x, y) = (self.apply(at), self.apply(Point::new(at.x + STEP, at.y)), self.apply(Point::new(at.x, at.y + STEP)));
        (x.x - o.x) * (y.y - o.y) - (x.y - o.y) * (y.x - o.x) < 0.0
    }

    /// Where along the line or the chain a point of the drawing lies at rest: of a curve in
    /// its points, 1.5 half way from the second to the third, and past its ends below 0 or
    /// beyond the last; of a chain in bones, as the bones share it out. `None` of an envelope.
    pub fn along(&self, at: Point) -> Option<f64> {
        let at = self.through.map_or(at, |to| to.apply(at));
        match &self.spine {
            Some(spine) if spine.closed => None,
            Some(spine) => placed(&spine.rest, &spine.rest_across, at).map(|(piece, part, _)| (piece as f64 + part) / PIECES as f64),
            None => self.along_chain(at),
        }
    }

    /// Of a curve, where a point of the drawing lies at rest: how far along the line, in its
    /// points as [`Warp::along`] has it, and how far to the side of it, in the warp's units.
    /// `None` of a chain or an envelope.
    pub fn beside(&self, at: Point) -> Option<(f64, f64)> {
        let at = self.through.map_or(at, |to| to.apply(at));
        let spine = self.spine.as_ref().filter(|spine| !spine.closed)?;
        placed(&spine.rest, &spine.rest_across, at).map(|(piece, part, side)| ((piece as f64 + part) / PIECES as f64, side))
    }

    /// How far along the chain a point of the drawing lies at rest, in bones: 1.5 is half way
    /// along the second, as the bones share it out. `None` with no bones.
    fn along_chain(&self, at: Point) -> Option<f64> {
        let (mut whole, mut along) = (0.0, 0.0);
        for (index, bone) in self.bones.iter().enumerate() {
            let (way, to) = ((bone.end.x - bone.start.x, bone.end.y - bone.start.y), (at.x - bone.start.x, at.y - bone.start.y));
            let length = way.0 * way.0 + way.1 * way.1;
            let part = if length > 0.0 { ((to.0 * way.0 + to.1 * way.1) / length).clamp(0.0, 1.0) } else { 0.0 };
            let away = (to.0 - way.0 * part).hypot(to.1 - way.1 * part).max(1e-3);
            let weight = bone.hold * away.powf(-self.stiffness);
            (whole, along) = (whole + weight, along + weight * (index as f64 + part));
        }
        (whole > 0.0).then(|| along / whole)
    }

    /// This warp bending a drawing of another space: `to` takes that drawing's pixels into
    /// the pixels this warp is made in, at rest (a chain above the drawing's peg, plan §4.5).
    pub fn through(mut self, to: Affine) -> Warp {
        self.through = Some(to);
        self
    }

    /// This warp after `first`: a point goes through `first`, the drawing's own bones, and then
    /// through this one.
    pub fn after(mut self, first: Warp) -> Warp {
        self.first = Some(Box::new(first));
        self
    }

    /// How much of a point of the drawing each bone has, as parts of one, in the bones' order:
    /// its reach. It is what [`Warp::apply`] shares the point out by, before the joints are
    /// made round. `None` for a curve or an envelope, which has no bones.
    pub fn shares(&self, at: Point) -> Option<Vec<f64>> {
        if self.spine.is_some() || self.bones.is_empty() {
            return None;
        }
        let at = self.through.map_or(at, |to| to.apply(at));
        let weights: Vec<f64> = self
            .bones
            .iter()
            .map(|bone| {
                let (along, to) = ((bone.end.x - bone.start.x, bone.end.y - bone.start.y), (at.x - bone.start.x, at.y - bone.start.y));
                let length = along.0 * along.0 + along.1 * along.1;
                let part = if length > 0.0 { ((to.0 * along.0 + to.1 * along.1) / length).clamp(0.0, 1.0) } else { 0.0 };
                let away = (to.0 - along.0 * part).hypot(to.1 - along.1 * part).max(1e-3);
                bone.hold * away.powf(-self.stiffness)
            })
            .collect();
        let whole: f64 = weights.iter().sum();
        (whole > 0.0).then(|| weights.iter().map(|weight| weight / whole).collect())
    }

    /// The point of the drawing that goes to `to`: [`Warp::apply`] taken back, which is how a
    /// pen on a bent drawing finds the pixel it is over. Found by steps, each as far as the
    /// warp is straight near the point; where several points go to one place it is one of
    /// them, the one nearest to what a single bone carries there.
    pub fn undo(&self, to: Point) -> Point {
        self.undo_near(to, None)
    }

    /// The same, the search starting from `near` too where it is given and comes nearer: a
    /// point of the drawing that went near `to`, as where a dragged point was a moment ago.
    pub fn undo_near(&self, to: Point, near: Option<Point>) -> Point {
        // Away from the bones several points can go to the same place. The one that is looked
        // for is the one a bone carries there, or nearly: so the search starts from where
        // each bone alone would have brought the point from, at the one that comes nearest.
        let off = |at: Point| {
            let now = self.apply(at);
            (now.x - to.x).hypot(now.y - to.y)
        };
        let alone = self.bones.iter().filter_map(|bone| Some(bone.carry.inverse()?.apply(to)));
        let mut at = alone.chain(near).fold(to, |best, from| if off(from) < off(best) { from } else { best });
        for _ in 0..16 {
            let now = self.apply(at);
            let (off_x, off_y) = (now.x - to.x, now.y - to.y);
            if off_x.hypot(off_y) < 1e-3 {
                break;
            }
            // How the warp moves a point near here: by what a step each way does.
            let (right, down) = (self.apply(Point::new(at.x + 0.5, at.y)), self.apply(Point::new(at.x, at.y + 0.5)));
            let (a, b, c, d) = ((right.x - now.x) * 2.0, (down.x - now.x) * 2.0, (right.y - now.y) * 2.0, (down.y - now.y) * 2.0);
            let turn = a * d - b * c;
            if turn.abs() < 1e-9 {
                break;
            }
            // A step that would go further off is shortened until it comes nearer; where the
            // warp folds, a whole step can leap far past what is looked for.
            let step = ((d * off_x - b * off_y) / turn, (a * off_y - c * off_x) / turn);
            let was = off_x.hypot(off_y);
            let Some(next) =
                (0..12).map(|halved| 0.5f64.powi(halved)).map(|part| Point::new(at.x - step.0 * part, at.y - step.1 * part)).find(|next| off(*next) < was)
            else {
                break;
            };
            at = next;
        }
        at
    }

    /// Where a point of the drawing goes: through the warp it comes after, and through this
    /// one, in this one's space where it is of another.
    pub fn apply(&self, at: Point) -> Point {
        let at = self.first.as_ref().map_or(at, |first| first.apply(at));
        self.in_own_space(at, |at| self.bent(at))
    }

    /// Where a point goes, in this warp's own space. Each bone would carry it rigidly; it goes
    /// where the bones together put it, each counting for more the nearer the point is to it
    /// at rest.
    fn bent(&self, at: Point) -> Point {
        if let Some(spine) = &self.spine {
            return if spine.closed { within(spine, at) } else { along(spine, at) };
        }
        // Where the point goes if it goes part of the way with each bone; and which bone it
        // is of, as a place along the chain: 1.5 is half the second bone's and half the third's.
        let (mut x, mut y, mut whole, mut along_chain) = (0.0, 0.0, 0.0, 0.0);
        for (index, bone) in self.bones.iter().enumerate() {
            // How far the point is from the bone's line at rest, never quite nothing.
            let (along, to) = ((bone.end.x - bone.start.x, bone.end.y - bone.start.y), (at.x - bone.start.x, at.y - bone.start.y));
            let length = along.0 * along.0 + along.1 * along.1;
            let part = if length > 0.0 { ((to.0 * along.0 + to.1 * along.1) / length).clamp(0.0, 1.0) } else { 0.0 };
            let away = (to.0 - along.0 * part).hypot(to.1 - along.1 * part).max(1e-3);
            let weight = bone.hold * away.powf(-self.stiffness);
            let carried = bone.carry.apply(at);
            (x, y, whole) = (x + carried.x * weight, y + carried.y * weight, whole + weight);
            along_chain += weight * index as f64;
        }
        if whole <= 0.0 {
            return at;
        }
        let shared = Point::new(x / whole, y / whole);
        if self.bones.len() < 2 {
            return shared;
        }
        // The joint between the two bones it is of, and how round the joint is where the
        // point lies at rest: wholly within its first circle, not at all beyond its second.
        let place = along_chain / whole;
        let before = (place.floor() as usize).min(self.bones.len() - 2);
        let (first, second, part) = (&self.bones[before], &self.bones[before + 1], place - before as f64);
        let joint = first.end;
        let from = (at.x - joint.x, at.y - joint.y);
        let away = from.0.hypot(from.1);
        let roundness = if away <= second.round {
            1.0
        } else if away < second.fade {
            (second.fade - away) / (second.fade - second.round)
        } else {
            return shared;
        };
        // A point that is nearly all one bone's goes with that bone either way; there the
        // roundness of this joint gives way, so that it meets the next joint's without a step.
        let roundness = roundness * (4.0 * part.min(1.0 - part)).min(1.0);
        // The joint's crease: in the crook of the bend, the nearer the middle of it the more,
        // a point goes with the bone it is nearer, so that the two sides meet in a corner.
        let bend = second.turned - first.turned;
        let crook = if away > 0.0 { (from.0 * second.across.0 + from.1 * second.across.1) / away * (bend / 2.0).sin().signum() } else { 0.0 };
        let sharp = if bend != 0.0 { (second.crease * crook).clamp(0.0, 1.0) } else { 0.0 };
        // The joint's pull: towards the middle of the bend, which is half way between the
        // two bones, by as much of the way as the pull says; less where the crease is.
        let part = (part + second.pull * (1.0 - sharp) * (0.5 - part)).clamp(0.0, 1.0);
        let part = if sharp > 0.0 { (0.5 + (part - 0.5) / (1.0 - sharp).max(1e-9)).clamp(0.0, 1.0) } else { part };
        let mix = |a: f64, b: f64| a + (b - a) * part;
        // Round: about the joint, turned and stretched by as much as lies between the two
        // bones' turns and stretches.
        let [a, b, c, d] = [0, 1, 2, 3].map(|at| mix(first.stretched[at], second.stretched[at]));
        let (sin, cos) = mix(first.turned, second.turned).sin_cos();
        let stretched = (a * from.0 + b * from.1, c * from.0 + d * from.1);
        let to = first.carry.apply(joint);
        let round = Point::new(to.x + cos * stretched.0 - sin * stretched.1, to.y + sin * stretched.0 + cos * stretched.1);
        Point::new(shared.x + (round.x - shared.x) * roundness, shared.y + (round.y - shared.y) * roundness)
    }
}

/// Where a curve carries a point: the point keeps its place along the line and its distance
/// from it, as far to the side as the curve reaches. Its distance is taken along the way across
/// the line, which turns smoothly from each of the line's points to the next, both where the
/// point is found on the line at rest and where it is put by the line as posed: so a line
/// that is not moved leaves every point where it is, however it is bent at rest. On the
/// inside of a bend that is tighter posed than at rest, the distance is squeezed, unless the
/// curve folds ([`squeezed`]).
fn along(spine: &Spine, at: Point) -> Point {
    along_from(spine, at, rest_place(spine, at))
}

/// Whether a curve has as many points posed as at rest, and the ways across each, for
/// [`along`] to carry points by.
fn laid(spine: &Spine) -> bool {
    let (rest, posed) = (&spine.rest, &spine.posed);
    rest.len() > 1 && posed.len() == rest.len() && spine.rest_across.len() == rest.len() && spine.posed_across.len() == posed.len()
}

/// Where `at` lies against the curve at rest, as [`placed`] says, for [`along_from`]: none
/// where the curve can't carry points.
fn rest_place(spine: &Spine, at: Point) -> Option<(usize, f64, f64)> {
    if laid(spine) { placed(&spine.rest, &spine.rest_across, at) } else { None }
}

/// Where the curve carries `at`, which lies against it at rest at `place` ([`rest_place`]).
fn along_from(spine: &Spine, at: Point, place: Option<(usize, f64, f64)>) -> Point {
    let (rest, posed) = (&spine.rest, &spine.posed);
    if !laid(spine) {
        return at;
    }
    let Some((piece, part, side)) = place else { return at };
    // Past an end of the line, how far, at rest: there the point is only moved and turned
    // with the end, not stretched as the piece it is past is.
    let mix = part.clamp(0.0, 1.0);
    let past = (part - mix) * (rest[piece + 1].x - rest[piece].x).hypot(rest[piece + 1].y - rest[piece].y);
    let (to_piece, to_mix) = unstretched(spine, piece, mix);
    let (from, to) = (posed[to_piece], posed[to_piece + 1]);
    let way = (to.x - from.x, to.y - from.y);
    let ahead = past / way.0.hypot(way.1).max(1e-12);
    let ((ax, ay), (bx, by)) = (spine.posed_across[to_piece], spine.posed_across[to_piece + 1]);
    let (nx, ny) = (ax + (bx - ax) * to_mix, ay + (by - ay) * to_mix);
    let length = nx.hypot(ny).max(1e-12);
    let along = to_mix + ahead;
    let turn = |turns: &[f64], piece: usize, mix: f64| turns[piece] + (turns[piece + 1] - turns[piece]) * mix;
    let away =
        if spine.folds { side } else { side + squeezed(side, turn(&spine.posed_turn, to_piece, to_mix)) - squeezed(side, turn(&spine.rest_turn, piece, mix)) };
    let carried = Point::new(from.x + way.0 * along + nx / length * away, from.y + way.1 * along + ny / length * away);
    let taken = taken(spine, piece, mix, side.hypot(past));
    Point::new(at.x + (carried.x - at.x) * taken, at.y + (carried.y - at.y) * taken)
}

/// Of each point of `line`, the way across it, square to the way the line runs through it
/// (from the point before to the one after); and how sharply the line turns there, more than
/// nothing towards the way across. That is of the way across, as [`along`] turns it along
/// each piece: by how much, in radians, over the piece's length; at a point, the sharper of
/// its two pieces, so that along each piece it is never less than the piece's own.
fn lay(line: &[Point]) -> (Vec<(f64, f64)>, Vec<f64>) {
    let count = line.len();
    let last = count.saturating_sub(1);
    let across: Vec<(f64, f64)> = (0..count)
        .map(|point| {
            let (before, after) = (line[point.saturating_sub(1)], line[(point + 1).min(last)]);
            let (x, y) = (after.x - before.x, after.y - before.y);
            let length = x.hypot(y).max(1e-12);
            (-y / length, x / length)
        })
        .collect();
    let pieces: Vec<f64> = (0..last)
        .map(|piece| {
            let ((ax, ay), (bx, by)) = (across[piece], across[piece + 1]);
            let length = (line[piece + 1].x - line[piece].x).hypot(line[piece + 1].y - line[piece].y);
            // The way across turns as the line does: the same way as the line bends towards
            // it, where the middle of the bend is on its side.
            let angle = (ax * by - ay * bx).atan2(ax * bx + ay * by);
            if length <= 1e-12 { 0.0 } else { angle / length }
        })
        .collect();
    let sharper = |a: f64, b: f64| if a.abs() >= b.abs() { a } else { b };
    let turns = (0..count)
        .map(|point| match (point.checked_sub(1).and_then(|before| pieces.get(before)), pieces.get(point)) {
            (Some(&before), Some(&after)) => sharper(before, after),
            (Some(&one), None) | (None, Some(&one)) => one,
            (None, None) => 0.0,
        })
        .collect();
    (across, turns)
}

/// Where `at` lies against `line`: the piece of it, how far along that piece, and how far to
/// the side, along the way across the line, which turns evenly along each piece from the way
/// across its first point to that across its last (`across`, of each point). Past either end
/// the line runs straight on, and the way across stays its end's. Of the places on the line
/// whose way across passes through the point, the one nearest it. `None` where there is none.
fn placed(line: &[Point], across: &[(f64, f64)], at: Point) -> Option<(usize, f64, f64)> {
    let pieces = line.len().checked_sub(1)?;
    let cross = |u: (f64, f64), v: (f64, f64)| u.0 * v.1 - u.1 * v.0;
    let mut best: Option<(usize, f64, f64)> = None;
    let mut keep = |piece: usize, part: f64, side: f64| {
        if best.is_none_or(|(_, _, nearest)| side.abs() < nearest.abs()) {
            best = Some((piece, part, side));
        }
    };
    for piece in 0..pieces {
        let (from, to) = (line[piece], line[piece + 1]);
        let (way, off) = ((to.x - from.x, to.y - from.y), (at.x - from.x, at.y - from.y));
        let length = way.0 * way.0 + way.1 * way.1;
        if length <= 1e-18 {
            continue;
        }
        let (first, last) = (across[piece], across[piece + 1]);
        // Past an end, the way across is the end's, square to its piece.
        let straight = (off.0 * way.0 + off.1 * way.1) / length;
        if piece == 0 && straight < 0.0 {
            keep(piece, straight, (off.0 - way.0 * straight) * first.0 + (off.1 - way.1 * straight) * first.1);
        }
        if piece + 1 == pieces && straight > 1.0 {
            keep(piece, straight, (off.0 - way.0 * straight) * last.0 + (off.1 - way.1 * straight) * last.1);
        }
        // Within the piece: the places `t` where the point is on the way across, which is
        // where off − way·t lies along first + (last − first)·t, a square in t.
        let turn = (last.0 - first.0, last.1 - first.1);
        let (a, b, c) = (-cross(way, turn), cross(off, turn) - cross(way, first), cross(off, first));
        let mut roots = [f64::NAN; 2];
        if a.abs() < 1e-12 * (b.abs() + c.abs()).max(1e-300) {
            if b.abs() > 1e-300 {
                roots[0] = -c / b;
            }
        } else {
            let under = b * b - 4.0 * a * c;
            if under >= 0.0 {
                // The two roots without taking one large number from another.
                let q = -0.5 * (b + b.signum() * under.sqrt());
                roots = [q / a, if q != 0.0 { c / q } else { f64::NAN }];
            }
        }
        for t in roots.into_iter().filter(|t| (-1e-9..=1.0 + 1e-9).contains(t)) {
            let t = t.clamp(0.0, 1.0);
            let (nx, ny) = (first.0 + turn.0 * t, first.1 + turn.1 * t);
            let size = nx.hypot(ny);
            if size > 1e-9 {
                keep(piece, t, ((off.0 - way.0 * t) * nx + (off.1 - way.1 * t) * ny) / size);
            }
        }
    }
    best
}

/// How far to the side of a line a point at `side` of it is put where the line turns as
/// sharply as `turn` says (as [`lay`] has it): as far, on the outside of the bend; on the
/// inside, as far up to half the way to the middle of the bend, and from there less and less,
/// never past nine tenths of the way.
fn squeezed(side: f64, turn: f64) -> f64 {
    if side * turn <= 0.0 {
        return side;
    }
    let radius = 1.0 / turn.abs();
    let (knee, most, away) = (0.5 * radius, 0.9 * radius, side.abs());
    if away <= knee {
        return side;
    }
    side.signum() * (knee + (most - knee) * (1.0 - (-(away - knee) / (most - knee)).exp()))
}

/// Where on the posed line a place on the line at rest goes, `mix` of the way along its piece
/// `piece`, as a piece of the posed line and how far along it. Without stiff ends each piece
/// goes to its own posed piece. In the curve's first and last stretch, with stiff ends, the
/// place keeps its distance along the line from the stiff end it is within, and the rest of
/// the stretch takes the whole stretch, easing into it from the stiff ends so that no step
/// shows. A stretch squashed to nearly nothing in its middle is stretched evenly instead.
fn unstretched(spine: &Spine, piece: usize, mix: f64) -> (usize, f64) {
    let pieces = spine.rest.len() - 1;
    let (stretch, stretches) = (piece / PIECES, pieces / PIECES);
    let start = if stretch == 0 { spine.ends[0].max(0.0) } else { 0.0 };
    let end = if stretch + 1 == stretches { spine.ends[1].max(0.0) } else { 0.0 };
    if start + end <= 0.0 || !pieces.is_multiple_of(PIECES) {
        return (piece, mix);
    }
    let first = stretch * PIECES;
    let length = |line: &[Point], at: usize| (line[at + 1].x - line[at].x).hypot(line[at + 1].y - line[at].y);
    let (rest, posed): (Vec<f64>, Vec<f64>) = (first..first + PIECES).map(|at| (length(&spine.rest, at), length(&spine.posed, at))).unzip();
    let (whole, posed_whole) = (rest.iter().sum::<f64>(), posed.iter().sum::<f64>());
    if whole <= 0.0 {
        return (piece, mix);
    }
    let along = rest[..piece - first].iter().sum::<f64>() + mix * rest[piece - first];
    // The stiff ends leave at least a tenth of the stretch to be stretched, and ease into it
    // over as much as each is long, or as half of what they leave.
    let most = (0.9 * whole / (start + end)).min(1.0);
    let (start, end) = (start * most, end * most);
    let middle = whole - start - end;
    let (ease_in, ease_out) = (start.min(middle / 2.0), end.min(middle / 2.0));
    // How much of the stretch is stretched: all of the middle, half of each easing.
    let stretched = middle - (ease_in + ease_out) / 2.0;
    let even = along * posed_whole / whole;
    let to = if stretched <= 1e-9 {
        even
    } else {
        // Of the way from 0 to `at`, how much is stretched: within an easing, by as much as
        // a smooth step from none to all says.
        let eased = |at: f64, over: f64| {
            if at <= 0.0 {
                0.0
            } else if at < over {
                let x = at / over;
                over * (x * x * x - x * x * x * x / 2.0)
            } else {
                at - over / 2.0
            }
        };
        let by = 1.0 + (posed_whole - whole) / stretched;
        let stiff = along + (by - 1.0) * (eased(along - start, ease_in) - eased(along - (whole - end - ease_out), ease_out));
        // Squashed so far that the middle would fold back: towards even, all of it at none.
        let x = (by / 0.25).clamp(0.0, 1.0);
        even + (stiff - even) * x * x * (3.0 - 2.0 * x)
    };
    let mut left = to.max(0.0);
    for (at, length) in posed.iter().enumerate() {
        if left <= *length || at + 1 == PIECES {
            return (first + at, if *length > 0.0 { (left / length).clamp(0.0, 1.0) } else { 0.0 });
        }
        left -= length;
    }
    (piece, mix)
}

/// How much of what a curve or an envelope does to it a point takes, `away` from the line by
/// its piece `piece`, `mix` of the way along that piece: all of it within the reach there,
/// less from there on, none beyond where it has faded. There is between the two points the
/// piece lies between; a point with no circles reaches without limit.
fn taken(spine: &Spine, piece: usize, mix: f64, away: f64) -> f64 {
    let of = |knot: usize| match spine.reach.get(knot) {
        Some(&(reach, fade)) if fade > 0.0 => {
            if away <= reach {
                1.0
            } else if away < fade {
                (fade - away) / (fade - reach)
            } else {
                0.0
            }
        }
        _ => 1.0,
    };
    let (before, share) = (piece / PIECES, ((piece % PIECES) as f64 + mix) / PIECES as f64);
    let after = if spine.closed { (before + 1) % spine.reach.len().max(1) } else { before + 1 };
    of(before) + (of(after) - of(before)) * share
}

/// Where an envelope carries a point. The point is held by every corner of the outline at
/// rest, by its mean value coordinates: a corner counts for more the nearer it is and the
/// wider the outline is seen about it from the point. It goes where the same shares of the
/// posed corners put it, so an outline that is moved, turned or scaled as a whole takes what
/// it holds along exactly, and one point moved bulges what is near it.
fn within(spine: &Spine, at: Point) -> Point {
    let (rest, posed) = (&spine.rest, &spine.posed);
    let count = rest.len();
    if count < 3 || posed.len() != count {
        return at;
    }
    let to = |corner: usize| (rest[corner].x - at.x, rest[corner].y - at.y);
    // The tangent of half the angle a side of the outline is seen under from the point.
    let half = |corner: usize| {
        let (a, b) = (to(corner), to((corner + 1) % count));
        let (cross, dot) = (a.0 * b.1 - a.1 * b.0, a.0 * b.0 + a.1 * b.1);
        (cross, dot, a.0.hypot(a.1) * b.0.hypot(b.1))
    };
    let (mut x, mut y, mut whole) = (0.0, 0.0, 0.0);
    let mut before = {
        let (cross, dot, lengths) = half(count - 1);
        if cross.abs() > 1e-12 * lengths.max(1.0) { (lengths - dot) / cross } else { 0.0 }
    };
    for corner in 0..count {
        let (away, next) = (to(corner).0.hypot(to(corner).1), (corner + 1) % count);
        // On a corner, it is the corner's; on a side, it is between the side's two ends.
        if away < 1e-9 {
            return posed[corner];
        }
        let (cross, dot, lengths) = half(corner);
        let after = if cross.abs() > 1e-12 * lengths.max(1.0) {
            (lengths - dot) / cross
        } else if dot < 0.0 {
            let part = away / (away + to(next).0.hypot(to(next).1));
            return Point::new(posed[corner].x + (posed[next].x - posed[corner].x) * part, posed[corner].y + (posed[next].y - posed[corner].y) * part);
        } else {
            0.0
        };
        let weight = (before + after) / away;
        (x, y, whole) = (x + posed[corner].x * weight, y + posed[corner].y * weight, whole + weight);
        before = after;
    }
    if whole.abs() < 1e-12 {
        return at;
    }
    let carried = Point::new(x / whole, y / whole);
    let taken = held(spine, at);
    Point::new(at.x + (carried.x - at.x) * taken, at.y + (carried.y - at.y) * taken)
}

/// How much of what an envelope does to it a point takes: with no circles, all; with them,
/// all inside the outline, and outside it as far as the outline reaches there, by the side it
/// is nearest to.
fn held(spine: &Spine, at: Point) -> f64 {
    if spine.reach.iter().all(|(_, fade)| *fade <= 0.0) {
        return 1.0;
    }
    let (rest, count) = (&spine.rest, spine.rest.len());
    let mut inside = false;
    let mut nearest = (f64::INFINITY, 0, 0.0);
    for piece in 0..count {
        let (from, to) = (rest[piece], rest[(piece + 1) % count]);
        if (from.y > at.y) != (to.y > at.y) && at.x < from.x + (at.y - from.y) / (to.y - from.y) * (to.x - from.x) {
            inside = !inside;
        }
        let (way, off) = ((to.x - from.x, to.y - from.y), (at.x - from.x, at.y - from.y));
        let length = way.0 * way.0 + way.1 * way.1;
        let part = if length > 0.0 { ((off.0 * way.0 + off.1 * way.1) / length).clamp(0.0, 1.0) } else { 0.0 };
        let away = (off.0 - way.0 * part).hypot(off.1 - way.1 * part);
        if away < nearest.0 {
            nearest = (away, piece, part);
        }
    }
    if inside { 1.0 } else { taken(spine, nearest.1, nearest.2, nearest.0) }
}

impl Shot {
    pub fn deformer(&self, id: DeformerId) -> Option<&Deformer> {
        self.deformers.iter().map(|deformer| &**deformer).find(|deformer| deformer.id == id)
    }

    pub fn deformer_mut(&mut self, id: DeformerId) -> Option<&mut Deformer> {
        self.deformers.iter_mut().find(|deformer| deformer.id == id).map(Arc::make_mut)
    }

    /// A deformer as it is posed on `frame` in the shot, with the pegs wired into its ports:
    /// its start carried by the peg in its start port; where the goal of its IK is a peg that
    /// is on, the goal put where that peg's pivot is; and a curve's last point where the peg
    /// in its end port has its pivot, all in the deformer's space. A peg that is not there,
    /// or that the deformer itself places ([`Shot::ik_loops`]), is not followed: what it
    /// would place is as it was set.
    pub fn chain(&self, id: DeformerId, frame: u32) -> Option<Cow<'_, Deformer>> {
        self.wired(self.deformer(id)?, frame)
    }

    /// `deformer`, one of the shot's or a copy of one as it is being edited, posed on `frame`
    /// with the pegs wired into its ports, as [`Shot::chain`] has it.
    pub fn wired<'a>(&self, deformer: &'a Deformer, frame: u32) -> Option<Cow<'a, Deformer>> {
        let id = deformer.id;
        let wired = |peg: Option<PegId>| peg.filter(|peg| !self.ik_loops(id, *peg));
        let carried = wired(deformer.start_peg).and_then(|peg| self.carry_of(id, peg, frame));
        let carried = carried.and_then(|carried| Some(carried.mul(&deformer.start_bind.map_or(Some(Affine::IDENTITY), |bind| bind.inverse())?)));
        let goal = wired(deformer.ik.as_ref().filter(|ik| ik.on_at(frame) && !deformer.is_curve()).and_then(|ik| ik.peg));
        let goal = goal.and_then(|peg| self.goal_of(id, peg, frame));
        let pinned = wired(deformer.end_peg.filter(|_| deformer.is_curve())).and_then(|peg| self.goal_of(id, peg, frame));
        if carried.is_none() && goal.is_none() && pinned.is_none() {
            return Some(Cow::Borrowed(deformer));
        }
        let mut posed = deformer.clone();
        (posed.carried, posed.pinned) = (carried, pinned);
        if let (Some(ik), Some(at)) = (&mut posed.ik, goal) {
            (ik.goal, ik.goals) = (at, Track::default());
        }
        Some(Cow::Owned(posed))
    }

    /// How the peg `peg` carries what lies in its space on `frame`, from the space of the
    /// deformer `id` to where it is in that space: as if what is there were under the peg.
    /// `peg` can be a port, a Send or a Receive, which carries as the peg that comes into it.
    pub fn carry_of(&self, id: DeformerId, peg: PegId, frame: u32) -> Option<Affine> {
        self.peg_above(Some(peg))?;
        Some(self.world(self.home_of(id), frame).inverse()?.mul(&self.world(Some(peg), frame)))
    }

    /// Where the pivot of the peg `goal` is on `frame`, in the space of the deformer `id`:
    /// that of the first layer it bends. Through a port, a Send or a Receive, the pivot of the
    /// peg that comes into it.
    pub fn goal_of(&self, id: DeformerId, goal: PegId, frame: u32) -> Option<[f64; 2]> {
        let goal = self.peg_above(Some(goal))?;
        let [x, y] = goal.transform_at(frame).pivot;
        let seen = self.world(Some(goal.id), frame).apply(Point::new(x, y));
        let at = self.world(self.home_of(id), frame).inverse()?.apply(seen);
        Some([at.x, at.y])
    }

    /// The deformers' ports that `from`, a port, a Send or a Receive, is wired into are wired
    /// to `to` instead, which hands on the same transform: what came into it. With nothing
    /// there, a start lets go and stays where its own pose has it.
    pub fn rewire_ports(&mut self, from: PegId, to: Option<PegId>) {
        for chain in &mut self.deformers {
            let goal = chain.ik.as_ref().is_some_and(|ik| ik.peg == Some(from));
            if goal || chain.start_peg == Some(from) || chain.end_peg == Some(from) {
                let chain = Arc::make_mut(chain);
                if let Some(ik) = chain.ik.as_mut().filter(|_| goal) {
                    ik.peg = to;
                }
                if chain.start_peg == Some(from) {
                    chain.start_peg = to;
                    chain.start_bind = chain.start_bind.filter(|_| to.is_some());
                }
                if chain.end_peg == Some(from) {
                    chain.end_peg = to;
                }
            }
        }
    }

    /// The peg the space of the deformer `id` is under: the parent of the first layer it bends.
    pub(crate) fn home_of(&self, id: DeformerId) -> Option<PegId> {
        self.home_layer(id).and_then(|layer| layer.parent)
    }

    /// The first layer the deformer `id` bends, itself or as part of a stack: the layer whose
    /// space it lies in.
    pub fn home_layer(&self, id: DeformerId) -> Option<&crate::Layer> {
        self.layers.iter().map(|layer| &**layer).find(|layer| self.bends(layer, id))
    }

    /// Whether the deformer `id` bends `layer`: it is the layer's, or above it on its wire.
    pub fn bends(&self, layer: &crate::Layer, id: DeformerId) -> bool {
        self.deformer_stack(layer.deformer).contains(&id)
    }

    /// Take the deformer `id` off the wire it is on, from a peg to a drawing: the one below it
    /// is wired to the one above it, and a layer that was given to it is given to the one
    /// above it. It is left wired to nothing, bending nothing.
    pub fn take_off_deformer(&mut self, id: DeformerId) {
        let Some(above) = self.deformer(id).map(|deformer| deformer.above) else { return };
        for layer in self.layers.iter_mut().filter(|layer| layer.deformer == Some(id)) {
            Arc::make_mut(layer).deformer = above;
        }
        for below in self.deformers.iter_mut().filter(|below| below.above == Some(id)) {
            Arc::make_mut(below).above = above;
        }
        if let Some(deformer) = self.deformer_mut(id) {
            deformer.above = None;
        }
    }

    /// The deformers that bend what `nearest` is given to, in the order they bend it: `nearest`
    /// first, then each one above the one before it on the wire ([`Deformer::above`]). One
    /// that is not in the shot ends it, and so does one met twice, which bad data alone gives.
    pub fn deformer_stack(&self, nearest: Option<DeformerId>) -> Vec<DeformerId> {
        let mut stack = Vec::new();
        let mut at = nearest;
        while let Some(id) = at.filter(|id| !stack.contains(id)) {
            let Some(deformer) = self.deformer(id) else { break };
            stack.push(id);
            at = deformer.above;
        }
        stack
    }

    /// Whether the peg `goal`, wired into a port of the deformer `id` (its IK's goal, its
    /// start or its end), would be placed by that deformer: it or a peg above it follows the
    /// deformer, or follows another whose own wired pegs or space are so placed, and so on; or
    /// the deformer's own space is. A peg that does is a circle, and is not wired in.
    pub fn ik_loops(&self, id: DeformerId, goal: PegId) -> bool {
        self.placed_by(Some(goal), id, 0) || self.placed_by(self.home_of(id), id, 0)
    }

    /// Whether what is under `parent` is placed by the deformer `id`, through the pegs it
    /// follows. Deeper than the shot has deformers it is taken to be, which a circle is.
    fn placed_by(&self, parent: Option<PegId>, id: DeformerId, depth: usize) -> bool {
        if depth > self.deformers.len() {
            return true;
        }
        self.ancestors(parent).filter_map(|peg| peg.follows).any(|follow| {
            let other = self.deformer(follow.deformer);
            let wired = other.into_iter().flat_map(|other| [other.ik.as_ref().and_then(|ik| ik.peg), other.start_peg, other.end_peg]).flatten();
            follow.deformer == id
                || wired.collect::<Vec<_>>().into_iter().any(|peg| self.placed_by(Some(peg), id, depth + 1))
                || self.placed_by(self.home_of(follow.deformer), id, depth + 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arm along the x axis: an upper arm and a forearm, each 100 long, from (10, 20).
    fn arm() -> Deformer {
        let bones = vec![Bone::at_rest(0.0, 100.0), Bone::at_rest(0.0, 100.0)];
        Deformer::new(DeformerId(1), "Arm", [10.0, 20.0], bones)
    }

    fn near(at: Point, x: f64, y: f64) -> bool {
        (at.x - x).abs() < 1e-6 && (at.y - y).abs() < 1e-6
    }

    #[test]
    fn at_rest_nothing_moves_and_a_turned_bone_carries_what_is_on_it() {
        let mut arm = arm();
        assert_eq!(arm.joints(None), [Point::new(10.0, 20.0), Point::new(110.0, 20.0), Point::new(210.0, 20.0)]);
        let still = arm.warp(0, 1.0);
        assert!(still.is_still() && near(still.apply(Point::new(33.0, 44.0)), 33.0, 44.0));

        // The forearm turns a quarter: its end swings round the elbow, and what lies on the
        // upper arm stays.
        arm.bones[1].turn = 90.0;
        let bent = arm.warp(0, 1.0);
        assert!(near(arm.joints(Some(0))[2], 110.0, 120.0) && !bent.is_still());
        assert!(near(bent.apply(Point::new(210.0, 20.0)), 110.0, 120.0), "the hand: {:?}", bent.apply(Point::new(210.0, 20.0)));
        assert!(near(bent.apply(Point::new(110.0, 20.0)), 110.0, 20.0), "the elbow is where both bones meet");
        let shoulder = bent.apply(Point::new(10.0, 20.0));
        assert!((shoulder.x - 10.0).abs() < 0.01 && (shoulder.y - 20.0).abs() < 0.01, "{shoulder:?}");
        // Off the bones a point goes with the nearer one, mostly: beside the middle of the
        // forearm it has turned with it, beside the upper arm it has hardly moved.
        let beside = bent.apply(Point::new(160.0, 30.0));
        assert!((beside.x - 100.0).abs() < 2.0 && (beside.y - 70.0).abs() < 2.0, "{beside:?}");
        let upper = bent.apply(Point::new(40.0, 30.0));
        assert!((upper.x - 40.0).abs() < 1.0 && (upper.y - 30.0).abs() < 1.0, "{upper:?}");
        // Each bone's reach: on a bone the point is all its own, and half way between two
        // that hold alike it is half of each.
        let reach = bent.shares(Point::new(60.0, 21.0)).unwrap();
        assert!(reach[0] > 0.99 && (reach[0] + reach[1] - 1.0).abs() < 1e-9, "{reach:?}");
        let between = bent.shares(Point::new(110.0, 60.0)).unwrap();
        assert!((between[0] - 0.5).abs() < 1e-6, "{between:?}");
        // A joint taken out of the middle: the bone before it reaches to the end, and keeps
        // its pose; the bone that started there is gone. The ends stay where they were.
        let mut three = self::arm();
        three.bones.push(Bone::at_rest(90.0, 50.0));
        (three.bones[0].turn, three.bones[2].turn) = (10.0, 25.0);
        let (was, merged) = (three.joints(None), three.without_joint(1).expect("a joint between"));
        assert_eq!((merged.bones.len(), merged.bones[0].turn, merged.bones[1].turn), (2, 10.0, 25.0));
        let now = merged.joints(None);
        assert!(near(now[0], was[0].x, was[0].y) && near(now[1], was[2].x, was[2].y) && near(now[2], was[3].x, was[3].y), "{now:?} of {was:?}");
        // The first and the last: the chain is shorter by that bone. One bone stays one.
        assert!(near(three.without_joint(0).unwrap().joints(None)[0], was[1].x, was[1].y));
        assert_eq!(three.without_joint(3).unwrap().joints(None).len(), 3);
        assert!(three.without_joint(4).is_none() && merged.without_joint(1).unwrap().without_joint(0).is_none());
        // Taken back, a point that was moved is where it was drawn: on a bone, beside one,
        // and between the two.
        for drawn in [Point::new(210.0, 20.0), Point::new(160.0, 30.0), Point::new(40.0, 30.0), Point::new(150.0, -40.0), Point::new(60.0, -30.0)] {
            let back = bent.undo(bent.apply(drawn));
            assert!((back.x - drawn.x).abs() < 0.01 && (back.y - drawn.y).abs() < 0.01, "{drawn:?} came back as {back:?}");
        }
        // On the inside of the bend the drawing folds over itself, and several points go to
        // one place: what comes back is one of them.
        let folded = bent.apply(Point::new(80.0, 60.0));
        let one = bent.apply(bent.undo(folded));
        assert!((one.x - folded.x).abs() < 0.01 && (one.y - folded.y).abs() < 0.01, "{one:?} for {folded:?}");
        assert!(near(still.undo(Point::new(33.0, 44.0)), 33.0, 44.0));

        // Turning the upper arm swings all of it; in a layer of twice the pixels the same,
        // in its pixels.
        arm.bones[0].turn = 90.0;
        arm.bones[1].turn = 0.0;
        assert!(near(arm.warp(0, 1.0).apply(Point::new(210.0, 20.0)), 10.0, 220.0));
        assert!(near(arm.warp(0, 2.0).apply(Point::new(420.0, 40.0)), 20.0, 440.0));
    }

    #[test]
    fn a_pose_is_keyed_and_the_chain_can_be_moved() {
        let mut arm = arm();
        arm.bones[1].turns.set(0, 0.0);
        arm.bones[1].turns.set(10, 90.0);
        assert!(arm.is_animated() && arm.bones[1].turn_at(10) == 90.0 && arm.bones[1].turn_at(5) > 0.0);
        assert!(arm.warp(0, 1.0).is_still() && !arm.warp(10, 1.0).is_still());
        // The rest is never animated.
        assert_eq!(arm.joints(None)[2], Point::new(210.0, 20.0));
        arm.offset = [5.0, -5.0];
        assert!(near(arm.warp(0, 1.0).apply(Point::new(10.0, 20.0)), 15.0, 15.0));
        // The keys of a frame are moved and eased together.
        arm.key_all(0);
        arm.move_keys(10, 20);
        arm.set_interp(0, None, Some(Interp::Hold));
        assert_eq!(arm.key_frames().into_iter().collect::<Vec<_>>(), [0, 20]);
        assert_eq!((arm.interp(0), arm.interp(20), arm.interp(10)), (Some((Interp::Linear, Interp::Hold)), Some((Interp::Linear, Interp::Linear)), None));
        assert!(arm.bones[1].turn_at(19) == 0.0 && arm.bones[1].turn_at(20) == 90.0, "held until the next key");
    }

    #[test]
    fn a_round_joint_keeps_its_distance_and_a_stretched_bone_takes_what_it_holds_along() {
        let from_elbow = |at: Point| (at.x - 110.0).hypot(at.y - 20.0);
        let mut bent = arm();
        (bent.bones[1].turn, bent.bones[1].crease) = (120.0, 0.0);
        // Inside a sharp bend, a point shared by both bones is drawn in towards the joint:
        // the pinch. With round joints it keeps its distance, and turns half as far.
        let inside = Point::new(110.0, 40.0);
        let pinched = bent.warp(0, 1.0).apply(inside);
        assert!(from_elbow(pinched) < 12.0, "{pinched:?}");
        (bent.bones[1].round, bent.bones[1].fade) = (30.0, 40.0);
        let round = bent.warp(0, 1.0).apply(inside);
        assert!((from_elbow(round) - 20.0).abs() < 0.01, "{round:?}");
        assert!(near(round, 110.0 - 20.0 * 60f64.to_radians().sin(), 20.0 + 20.0 * 60f64.to_radians().cos()), "{round:?}");
        // What is all one bone's goes where the bone carries it, round or not.
        let hand = bent.warp(0, 1.0).apply(Point::new(210.0, 20.0));
        assert!(near(hand, bent.joints(Some(0))[2].x, bent.joints(Some(0))[2].y), "{hand:?}");
        assert!(near(bent.warp(0, 1.0).apply(Point::new(40.0, 20.0)), 40.0, 20.0));
        // Between the joint's two circles it is between the two, and beyond them pinched.
        (bent.bones[1].round, bent.bones[1].fade) = (10.0, 30.0);
        let half = bent.warp(0, 1.0).apply(inside);
        assert!(near(half, (pinched.x + round.x) / 2.0, (pinched.y + round.y) / 2.0));
        (bent.bones[1].round, bent.bones[1].fade) = (5.0, 15.0);
        assert_eq!(bent.warp(0, 1.0).apply(inside), pinched);
        // In a layer of twice the pixels the circles are twice as large, in its pixels.
        (bent.bones[1].round, bent.bones[1].fade) = (30.0, 40.0);
        let twice = bent.warp(0, 2.0).apply(Point::new(220.0, 80.0));
        assert!(near(twice, round.x * 2.0, round.y * 2.0), "{twice:?}");

        // With a pull, what is on either bone's side within the circles is drawn towards the
        // middle of the bend, which at 120° is the line at 60°: by 40% of the way at 0.4, and
        // all the way at 1. What is half of each bone is on that line already.
        (bent.bones[1].round, bent.bones[1].fade) = (30.0, 40.0);
        let turned_by = |bent: &Deformer, at: Point| {
            let to = bent.warp(0, 1.0).apply(at);
            ((to.y - 20.0).atan2(to.x - 110.0) - (at.y - 20.0).atan2(at.x - 110.0)).to_degrees().rem_euclid(360.0)
        };
        // Beside the joint: more the upper arm's, more the forearm's, and between the two.
        let (upper, fore, between) = (Point::new(95.0, 35.0), Point::new(125.0, 35.0), Point::new(110.0, 40.0));
        let even = [upper, fore, between].map(|at| turned_by(&bent, at));
        assert!(even[0] > 1.0 && even[0] < 55.0 && even[1] > 65.0 && even[1] < 119.0 && (even[2] - 60.0).abs() < 1e-6, "{even:?}");
        bent.bones[1].pull = 0.4;
        let drawn = [upper, fore, between].map(|at| turned_by(&bent, at));
        assert!(drawn[0] > even[0] + 1.0 && drawn[0] < 60.0 && drawn[1] < even[1] - 1.0 && drawn[1] > 60.0 && (drawn[2] - 60.0).abs() < 1e-6, "{drawn:?}");
        bent.bones[1].pull = 1.0;
        let ball = [upper, fore].map(|at| turned_by(&bent, at));
        assert!(ball[0] > drawn[0] && ball[0] <= 60.0 + 1e-9 && ball[1] < drawn[1] && ball[1] >= 60.0 - 1e-9, "{ball:?}");
        let kept = bent.warp(0, 1.0).apply(between);
        assert!((from_elbow(kept) - 20.0).abs() < 0.01, "still round: {kept:?}");
        // Below 0 it is pushed from the middle: a sharper bend.
        bent.bones[1].pull = -0.5;
        let sharper = [upper, fore].map(|at| turned_by(&bent, at));
        assert!(sharper[0] < even[0] && sharper[1] > even[1], "{sharper:?}");

        // With its crease, the crook of the bend is sharp: what lies there goes with the bone
        // it is nearer, the upper arm's side staying and the forearm's turning all the way,
        // where without it both turn part of the way and leave a round bite. The outside of
        // the bend, above the arm, is as round as it was.
        (bent.bones[1].pull, bent.bones[1].crease) = (0.0, 0.0);
        let (near_upper, near_fore, outside) = (Point::new(107.0, 40.0), Point::new(113.0, 40.0), Point::new(107.0, 0.0));
        let round = [near_upper, near_fore, outside].map(|at| turned_by(&bent, at));
        assert!(round[0] > 30.0 && round[1] < 90.0, "{round:?}");
        bent.bones[1].crease = 1.0;
        let creased = [near_upper, near_fore, outside].map(|at| turned_by(&bent, at));
        assert!(creased[0] < 1.0 && (creased[1] - 120.0).abs() < 1.0 && creased[2] == round[2], "{creased:?}");
        assert!(near(bent.warp(0, 1.0).apply(near_upper), 107.0, 40.0));
        // Bent the other way, the crook is on the other side.
        bent.bones[1].turn = -120.0;
        let other = bent.warp(0, 1.0).apply(Point::new(107.0, 0.0));
        assert!(near(other, 107.0, 0.0), "{other:?}");

        // A bone twice as long: its end is twice as far, what lies on it is stretched along
        // it, and the bone after it starts where it ends. Round joints say the same.
        for roundness in [0.0, 1000.0] {
            let mut long = arm();
            (long.bones[0].stretch, long.bones[1].round) = (2.0, roundness);
            assert_eq!(long.joints(Some(0)), [Point::new(10.0, 20.0), Point::new(210.0, 20.0), Point::new(310.0, 20.0)]);
            let warp = long.warp(0, 1.0);
            assert!(near(warp.apply(Point::new(60.0, 20.0)), 110.0, 20.0) && near(warp.apply(Point::new(210.0, 20.0)), 310.0, 20.0), "round {roundness}");
            let beside = warp.apply(Point::new(60.0, 25.0));
            assert!((beside.x - 110.0).abs() < 0.5 && (beside.y - 25.0).abs() < 0.01, "not made thicker: {beside:?}");
        }
        // The length is keyed with the turn, and a bone that holds harder takes more of what
        // lies between it and the next.
        let mut keyed = arm();
        keyed.key_all(0);
        keyed.pose_stretch(1, 10, 1.5);
        assert_eq!((keyed.bones[1].stretch_at(0), keyed.bones[1].stretch_at(10), keyed.key_frames().len()), (1.0, 1.5, 2));
        keyed.remove_keys(0);
        keyed.remove_keys(10);
        assert!(!keyed.is_animated() && keyed.bones[1].stretch == 1.5);
        let mut held_arm = arm();
        held_arm.bones[1].turn = 90.0;
        let even = held_arm.warp(0, 1.0).apply(Point::new(110.0, 40.0));
        held_arm.bones[0].hold = 8.0;
        let held = held_arm.warp(0, 1.0).apply(Point::new(110.0, 40.0));
        assert!((held.x - 110.0).hypot(held.y - 40.0) < (even.x - 110.0).hypot(even.y - 40.0), "{even:?} {held:?}");
        assert_ne!(held_arm.warp(0, 1.0).key(), arm().warp(0, 1.0).key());
    }

    /// How a warp turns a little square at `at` over, its area as it was 1: below 0 it is
    /// turned over, as where a drawing folds.
    fn spread(warp: &Warp, at: Point) -> f64 {
        let (o, x, y) = (warp.apply(at), warp.apply(Point::new(at.x + 0.5, at.y)), warp.apply(Point::new(at.x, at.y + 0.5)));
        ((x.x - o.x) * (y.y - o.y) - (x.y - o.y) * (y.x - o.x)) * 4.0
    }

    /// A curve laid bent, as a head's outline or an arch is, leaves what is drawn where it is
    /// while it is not posed, beside its line, past its ends and on either side of a bend
    /// (the audit of BEND-TEST, 2026-12-04: a face's outline moved it by 268 at rest).
    #[test]
    fn a_curve_laid_bent_leaves_the_drawing_where_it_is_at_rest() {
        let curves = [
            Deformer::curve(DeformerId(1), "Arch", &[[0.0, 0.0], [100.0, -100.0], [200.0, 0.0]]),
            Deformer::curve(DeformerId(2), "Hook", &[[0.0, 0.0], [100.0, 0.0], [120.0, -60.0], [60.0, -90.0]]),
            Deformer::curve(DeformerId(3), "Loop", &[[0.0, 0.0], [-150.0, -60.0], [0.0, -200.0], [150.0, -60.0], [5.0, 0.0]]),
        ];
        for curve in curves {
            let warp = curve.warp(0, 1.0);
            let mut worst = 0.0f64;
            for x in (-250..=350).step_by(10) {
                for y in (-300..=150).step_by(10) {
                    let at = Point::new(f64::from(x), f64::from(y));
                    let to = warp.apply(at);
                    worst = worst.max((to.x - at.x).hypot(to.y - at.y));
                }
            }
            assert!(worst < 1e-6, "{}: moved by {worst} at rest", curve.name);
        }
    }

    /// How much of a curve's move each place takes, as its circles say, and where a bend turns
    /// the drawing over itself: what the viewport shows of a curve's reach and its folds.
    #[test]
    fn a_curve_says_how_much_each_place_takes_and_where_it_turns_the_drawing_over() {
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        let at = |side: f64| Point::new(100.0, side);
        assert_eq!(tail.warp(0, 1.0).taken(at(500.0)), Some(1.0), "with no circles, all of it");
        for knot in 0..3 {
            tail.set_circles(knot, [20.0, 40.0]);
        }
        let warp = tail.warp(0, 1.0);
        let taken = [10.0, 30.0, 60.0].map(|side| warp.taken(at(side)).unwrap());
        assert!(taken[0] == 1.0 && (taken[1] - 0.5).abs() < 1e-9 && taken[2] == 0.0, "{taken:?}");
        let chain = Deformer::new(DeformerId(2), "Arm", [0.0, 0.0], vec![Bone::at_rest(0.0, 100.0)]);
        assert_eq!(chain.warp(0, 1.0).taken(at(10.0)), None, "a chain says its shares instead");
        // Bent back on itself, folding: the inside of the bend turns over; squeezed, nothing does.
        let mut hook = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]]);
        hook.pose_knot(2, 0, [100.0, -80.0]);
        hook.pose_knot(3, 0, [0.0, -80.0]);
        let drawn: Vec<Point> = (0..=300).step_by(10).flat_map(|x| (-60..=60).step_by(10).map(move |y| Point::new(f64::from(x), f64::from(y)))).collect();
        let folding = Deformer { folds: true, ..hook.clone() }.warp(0, 1.0);
        assert!(drawn.iter().any(|at| folding.turns_over(*at)));
        assert!(!drawn.iter().any(|at| hook.warp(0, 1.0).turns_over(*at)));
    }

    /// Along a curve, and past its ends, a point nearer the end is on top of one nearer the
    /// start, or under it where the start is on top; an envelope has every point level.
    #[test]
    fn a_curve_orders_what_it_folds_along_its_line() {
        let tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 40.0], [200.0, 0.0]]);
        let places = [-30.0, 10.0, 100.0, 190.0, 230.0].map(|x| Point::new(x, 20.0));
        let end = places.map(|at| tail.warp(0, 1.0).order(at));
        assert!(end.windows(2).all(|pair| pair[1] < pair[0]), "{end:?}");
        let start = places.map(|at| Deformer { start_on_top: true, ..tail.clone() }.warp(0, 1.0).order(at));
        assert!(start.windows(2).all(|pair| pair[1] > pair[0]), "{start:?}");
        let envelope = Deformer::envelope(DeformerId(2), "Belly", &[[0.0, 0.0], [100.0, 40.0], [0.0, 80.0]]).warp(0, 1.0);
        assert!(places.iter().all(|at| envelope.order(*at) == 0.0));
    }

    /// A curve bent into a hook tighter than what is drawn along it is wide squeezes the
    /// inside of the bend towards its line, where the drawing would turn over itself; one
    /// that folds lets it.
    /// Where a point lies against a curve at rest is kept from one pose to the next: the
    /// point goes exactly where it goes found again, on every frame, with stiff ends, and
    /// through another space. Not for an envelope, nor for a warp after another.
    #[test]
    fn where_a_point_lies_on_a_curve_at_rest_is_kept_from_pose_to_pose() {
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 40.0], [200.0, 0.0], [300.0, 0.0]]);
        tail.ends = [40.0, 25.0];
        tail.pose_knot(2, 10, [180.0, -90.0]);
        tail.pose_knot(3, 10, [90.0, -160.0]);
        tail.pose_knot(3, 20, [320.0, 60.0]);
        let drawn: Vec<Point> = (-40..=340).step_by(20).flat_map(|x| (-120..=120).step_by(20).map(move |y| Point::new(f64::from(x), f64::from(y)))).collect();
        let through = Affine::translate(12.0, -7.0).mul(&Affine::scale(1.5));
        let at_rest = tail.warp(0, 1.0);
        for warp in [at_rest.clone(), at_rest.clone().through(through)] {
            let resting: Vec<Resting> = drawn.iter().map(|at| warp.resting(*at).expect("an open curve")).collect();
            for frame in [0, 5, 10, 15, 20] {
                let posed = if warp.through.is_some() { tail.warp(frame, 1.0).through(through) } else { tail.warp(frame, 1.0) };
                assert_eq!(posed.rest_key(), warp.rest_key(), "the same at rest on frame {frame}");
                for (at, resting) in drawn.iter().zip(&resting) {
                    assert_eq!(posed.apply_resting(*at, *resting), posed.apply(*at), "{at:?} on frame {frame}");
                }
            }
        }
        // Another curve at rest, or the same one through another space, is another.
        let other = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]]).warp(0, 1.0);
        assert_ne!(other.rest_key(), at_rest.rest_key());
        assert_ne!(at_rest.clone().through(through).rest_key(), at_rest.rest_key());
        let envelope = Deformer::envelope(DeformerId(2), "Belly", &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]).warp(0, 1.0);
        assert_eq!(envelope.resting(Point::new(50.0, 50.0)), None);
        assert_eq!(at_rest.clone().after(other).resting(Point::new(50.0, 50.0)), None);
    }

    #[test]
    fn a_curve_bent_tight_squeezes_the_inside_of_the_bend_unless_it_folds() {
        let mut curve = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]]);
        // Turned back on itself round a bend of about 40: the drawing is 60 to each side.
        curve.pose_knot(2, 0, [100.0, -80.0]);
        curve.pose_knot(3, 0, [0.0, -80.0]);
        let drawn: Vec<Point> = (0..=300).step_by(5).flat_map(|x| (-60..=60).step_by(5).map(move |y| Point::new(f64::from(x), f64::from(y)))).collect();
        let turned = |warp: &Warp| drawn.iter().filter(|at| spread(warp, **at) < 0.0).count();
        let folding = Deformer { folds: true, ..curve.clone() }.warp(0, 1.0);
        assert!(turned(&folding) > 20, "the bend is tight enough to fold: {}", turned(&folding));
        let squeezing = curve.warp(0, 1.0);
        assert_eq!(turned(&squeezing), 0, "squeezed, nothing turns over");
        assert_ne!(squeezing.key(), folding.key());
        // The outside of the bend, and what is near the line, go as they do when it folds.
        for at in [Point::new(150.0, 40.0), Point::new(150.0, 5.0), Point::new(20.0, -10.0)] {
            let (a, b) = (squeezing.apply(at), folding.apply(at));
            assert!((a.x - b.x).hypot(a.y - b.y) < 1e-6, "{at:?}: {a:?} against {b:?}");
        }
        // At rest it is the drawing, squeezed or not.
        let rest = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]]).warp(0, 1.0);
        assert!(drawn.iter().all(|at| near(rest.apply(*at), at.x, at.y)));
    }

    #[test]
    fn a_curve_point_goes_straight_between_its_keys() {
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0]]);
        for (frame, to) in [(0, [100.0, 0.0]), (10, [200.0, 0.0]), (20, [200.0, 100.0])] {
            tail.spine[1].moves.set(frame, [to[0] - 100.0, to[1]]);
        }
        // Along a smooth path through the three it would swing out past the corner.
        assert_eq!(tail.joints(Some(15))[1], Point::new(200.0, 50.0));
        assert_eq!(tail.joints(Some(5))[1], Point::new(150.0, 0.0));
    }

    #[test]
    fn a_curve_point_moved_first_keeps_its_handles_as_they_were() {
        let mut arm = Deformer::curve(DeformerId(1), "Arm", &[[0.0, 0.0], [0.0, 300.0]]);
        arm.spine[0].bend = Some(Bend { into: [0.0, -60.0], out: [0.0, 60.0] });
        for knot in 0..2 {
            arm.spine[knot].moves.set(0, [0.0; 2]);
        }
        // The hand swung up to the side: the shoulder, not moved, keeps its handles.
        arm.pose_knot(1, 8, [300.0, 0.0]);
        let shown = arm.handles_at(0, 8).unwrap();
        assert_eq!(shown, Bend { into: [0.0, -60.0], out: [0.0, 60.0] });
        // Moved a little, they don't turn at once as far as the line has.
        arm.pose_knot(0, 8, [1.0, 0.0]);
        let now = arm.handles_at(0, 8).unwrap();
        let off = (now.out[0] - shown.out[0]).hypot(now.out[1] - shown.out[1]);
        assert!(off < 0.5, "{now:?} against {shown:?}");
        assert!(arm.spine[0].bends_into.is_empty(), "nor are they keyed to keep them");
        assert_eq!(arm.handles_at(0, 0), Some(Bend { into: [0.0, -60.0], out: [0.0, 60.0] }), "the other key keeps its own");
        // Moved on, they turn as its own move turns the line.
        arm.pose_knot(0, 8, [0.0, 150.0]);
        assert!(arm.handles_at(0, 8).unwrap().out[0] > 1.0);
    }

    /// A point that comes back to its rest between keys, while the others are still away from
    /// theirs, keeps its handles going smoothly into the frame it gets there (HUHU's
    /// walk-down, Deformation-LEGL: the hip's handle grew from 47 to 76 in one frame).
    #[test]
    fn a_curve_points_handles_go_smoothly_back_to_its_rest() {
        let mut leg = Deformer::curve(DeformerId(1), "Leg", &[[57.0, 305.7], [62.7, 490.4]]);
        leg.spine[0].bend = Some(Bend { into: [-18.8, -58.7], out: [18.7, 58.4] });
        leg.spine[0].moves.set(18, [5.9, -25.7]);
        leg.spine[0].moves.set(27, [0.0, 0.0]);
        leg.spine[1].moves.set(13, [20.4, -15.4]);
        leg.spine[1].moves.set(27, [-39.1, -79.7]);
        for (frame, into, out) in [(18, [44.9, 26.6], [-77.0, 13.2]), (27, [63.1, 62.0], [-94.9, -62.2])] {
            leg.spine[0].bends_into.set(frame, into);
            leg.spine[0].bends_out.set(frame, out);
        }
        let out = |frame: u32| leg.handles_at(0, frame).unwrap().out;
        let step = |frame: u32| (out(frame)[0] - out(frame - 1)[0]).hypot(out(frame)[1] - out(frame - 1)[1]);
        let steps: Vec<f64> = (20..=27).map(step).collect();
        assert!(steps.windows(2).all(|pair| pair[1] < pair[0] * 1.2), "no frame jumps further than the one before: {steps:?}");
    }

    #[test]
    fn a_curve_carries_what_is_drawn_along_it_and_keeps_its_distance() {
        // A tail along the x axis, through three points.
        let mut tail = Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        assert!(tail.is_curve() && tail.joints(None).len() == 3 && tail.line(None).len() == 2 * PIECES + 1);
        assert!(tail.warp(0, 1.0).is_still());
        // Its end is moved up by 100: the line bends, and a point on its end goes with it.
        tail.pose_knot(2, 0, [200.0, -100.0]);
        let warp = tail.warp(0, 1.0);
        assert!(!warp.is_still() && near(warp.apply(Point::new(200.0, 0.0)), 200.0, -100.0));
        assert_ne!(warp.key(), Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]).warp(0, 1.0).key());
        // What is beside the line stays as far from it: 10 from the middle point, and at the
        // start, where the line runs as it did, nearly where it was.
        let beside = warp.apply(Point::new(100.0, 10.0));
        assert!(((beside.x - 100.0).hypot(beside.y) - 10.0).abs() < 1e-6 && beside.x > 100.0, "{beside:?}");
        let start = warp.apply(Point::new(0.0, 10.0));
        assert!(start.x.abs() < 1.0 && (start.y - 10.0).abs() < 0.1, "{start:?}");
        // Past the end the line runs straight on, and takes what is there along.
        let past = warp.apply(Point::new(220.0, 0.0));
        assert!(past.x > 200.0 && past.y < -100.0, "{past:?}");
        // In a layer of twice the pixels, the same in its pixels.
        assert!(near(tail.warp(0, 2.0).apply(Point::new(400.0, 0.0)), 400.0, -200.0));

        // With circles, the curve reaches so far to the side and no further: within 20 of the
        // line all follows, at 40 and beyond nothing does, and at 30 half.
        let unbound = [10.0, 30.0, 60.0].map(|side| warp.apply(Point::new(200.0, side)));
        for knot in 0..3 {
            tail.set_circles(knot, [20.0, 40.0]);
        }
        let bound = tail.warp(0, 1.0);
        assert_ne!(bound.key(), warp.key());
        let reached = [10.0, 30.0, 60.0].map(|side| bound.apply(Point::new(200.0, side)));
        assert_eq!(reached[0], unbound[0]);
        assert!(near(reached[1], (200.0 + unbound[1].x) / 2.0, (30.0 + unbound[1].y) / 2.0), "{reached:?}");
        assert_eq!(reached[2], Point::new(200.0, 60.0));
        // Between a point with circles and one without, it is between the two; and past the
        // line's end the reach is from the end.
        tail.set_circles(2, [0.0, 0.0]);
        let part = tail.warp(0, 1.0).apply(Point::new(150.0, 60.0));
        let (free, held) = (warp.apply(Point::new(150.0, 60.0)), Point::new(150.0, 60.0));
        assert!(near(part, (free.x + held.x) / 2.0, (free.y + held.y) / 2.0), "{part:?}");
        tail.set_circles(2, [20.0, 40.0]);
        assert_eq!(tail.warp(0, 1.0).apply(Point::new(245.0, 0.0)), Point::new(245.0, 0.0));
        assert_eq!((tail.circled(), tail.circles(1), arm().circled(), arm().circles(1)), (0..3, [20.0, 40.0], 1..2, [0.0, 0.0]));
        for knot in 0..3 {
            tail.set_circles(knot, [0.0, 0.0]);
        }

        // A point with handles is passed as they say: with both at nothing it is a corner,
        // and the line runs straight to it and from it. Shown, a point without handles has
        // those of the smooth way through.
        let straight = Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 100.0], [200.0, 0.0]]);
        let shown = straight.handles(1).unwrap();
        assert!((shown.out[0] - 100.0 / 3.0).abs() < 1e-9 && shown.out[1].abs() < 1e-9 && shown.into == [-shown.out[0], 0.0], "{shown:?}");
        let mut cornered = straight.clone();
        cornered.spine[1].bend = Some(Bend::default());
        let by_corner = |line: &[Point]| line[PIECES + 1];
        // How steeply the line falls away just after the point: hardly, where it is smooth,
        // and as the straight way to the next point does, where it is a corner.
        let falls = |line: &[Point]| (100.0 - by_corner(line).y) / (by_corner(line).x - 100.0);
        assert!(
            falls(&straight.line(None)) < 0.25 && (falls(&cornered.line(None)) - 1.0).abs() < 0.01,
            "{} {}",
            falls(&straight.line(None)),
            falls(&cornered.line(None))
        );
        // A longer handle swings the line wider on its side.
        cornered.spine[1].bend = Some(Bend { into: [-60.0, 0.0], out: [60.0, 0.0] });
        assert!(by_corner(&cornered.line(None)).x > by_corner(&straight.line(None)).x + 3.0 && falls(&cornered.line(None)) < falls(&straight.line(None)));
        // Posed, the handles of a point turn only as its own move turns the line: the middle
        // one keeps them while the end swings away, and turns them a little moved a little.
        let mut swung = cornered.clone();
        swung.pose_knot(2, 0, [200.0, 200.0]);
        let at_rest = cornered.handles(1).unwrap();
        assert_eq!(swung.handles_at(1, 0), Some(at_rest));
        swung.pose_knot(1, 0, [100.5, 100.0]);
        let out = swung.handles_at(1, 0).unwrap().out;
        let turned = out[1].atan2(out[0]).to_degrees();
        assert!(turned.abs() < 1.0, "{turned}");
        // Moved aside by the offset, all of it goes with it, its handles unturned.
        let mut shifted = cornered.clone();
        shifted.offset = [10.0, 20.0];
        let (rest, moved) = (cornered.line(None), shifted.line(Some(0)));
        assert!(rest.iter().zip(&moved).all(|(was, is)| near(*is, was.x + 10.0, was.y + 20.0)));
        // A point that is not moved keeps its handles, also without handles of its own: the
        // line leaves it as at rest whatever the others do.
        let mut kept = straight.clone();
        kept.pose_knot(2, 0, [200.0, 150.0]);
        assert!(near(kept.line(Some(0))[1], straight.line(None)[1].x, straight.line(None)[1].y));

        // A point put in between two lies on the line, and is moved as the two beside it
        // are between them; one taken out leaves the rest, down to two.
        let mut longer = straight.clone();
        longer.spine[2].moves.set(0, [0.0, 0.0]);
        longer.spine[2].moves.set(8, [0.0, 40.0]);
        longer.insert_knot(1, None);
        assert_eq!((longer.spine.len(), longer.spine[2].moves.keys().len(), longer.spine[2].moved_at(8)), (4, 2, [0.0, 20.0]));
        let on_line = straight.line(None)[PIECES + PIECES / 2];
        assert_eq!(longer.spine[2].at, [on_line.x, on_line.y]);
        longer.insert_knot(0, Some([40.0, 60.0]));
        assert_eq!((longer.spine.len(), longer.spine[1].at), (5, [40.0, 60.0]));
        longer.insert_knot(4, None);
        assert_eq!(longer.spine.len(), 5, "nothing is after the last point of a curve");
        for _ in 0..6 {
            longer.remove_knot(1);
        }
        assert_eq!((longer.spine.len(), longer.spine[0].at), (2, [0.0, 0.0]));
        let mut round = Deformer::envelope(DeformerId(3), "Belly", &[[100.0, 0.0], [200.0, 100.0], [100.0, 200.0], [0.0, 100.0]]);
        round.insert_knot(3, None);
        assert!(
            round.spine.len() == 5 && round.spine[4].at[0] < 60.0 && round.spine[4].at[1] < 60.0,
            "between the last and the first: {:?}",
            round.spine[4].at
        );
        for _ in 0..6 {
            round.remove_knot(0);
        }
        assert_eq!(round.spine.len(), 3);

        // Its pose is keyed a point at a time, and all on a frame together.
        tail.pose_knot(2, 0, [200.0, 0.0]);
        tail.key_all(0);
        tail.pose_knot(2, 10, [200.0, -100.0]);
        assert_eq!((tail.key_frames().into_iter().collect::<Vec<_>>(), tail.interp(10)), (vec![0, 10], Some((Interp::Linear, Interp::Linear))));
        assert!(tail.is_animated() && tail.warp(0, 1.0).is_still() && tail.joints(Some(5))[2].y < -20.0);
        tail.move_keys(10, 20);
        tail.remove_keys(0);
        tail.remove_keys(20);
        assert!(!tail.is_animated() && tail.spine[2].moved == [0.0, -100.0]);
        // Laid anew through other points, those it had keep how they are moved.
        let laid = tail.with_rest_joints(&[Point::new(0.0, 0.0), Point::new(90.0, 0.0), Point::new(180.0, 0.0), Point::new(260.0, 0.0)], 1.0);
        assert_eq!((laid.spine.len(), laid.spine[2].at, laid.spine[2].moved, laid.spine[3].moved), (4, [180.0, 0.0], [0.0, -100.0], [0.0, 0.0]));
    }

    #[test]
    fn a_curves_stiff_ends_are_moved_and_not_stretched() {
        // An arm along the x axis, its hand end pulled out to three times as long.
        let mut arm = Deformer::curve(DeformerId(2), "Arm", &[[0.0, 0.0], [100.0, 0.0]]);
        arm.pose_knot(1, 0, [300.0, 0.0]);
        let even = arm.warp(0, 1.0);
        // Past its ends nothing is stretched, only moved.
        assert!(near(even.apply(Point::new(110.0, 0.0)), 310.0, 0.0) && near(even.apply(Point::new(-10.0, 0.0)), -10.0, 0.0));
        // With 20 stiff at each end: what is within them keeps its size, the rest stretches.
        arm.ends = [20.0, 20.0];
        let stiff = arm.warp(0, 1.0);
        assert_ne!(stiff.key(), even.key());
        assert!(near(stiff.apply(Point::new(10.0, 5.0)), 10.0, 5.0) && near(stiff.apply(Point::new(85.0, -5.0)), 285.0, -5.0));
        assert!(near(stiff.apply(Point::new(110.0, 0.0)), 310.0, 0.0));
        // The middle goes on without a step or a fold, made longer or shorter. Both ends are
        // moved, so that the line keeps no handle of its rest and stays straight.
        arm.pose_knot(0, 0, [-10.0, 0.0]);
        for to in [300.0, 50.0, 20.0, 5.0] {
            arm.pose_knot(1, 0, [to - 10.0, 0.0]);
            let warp = arm.warp(0, 1.0);
            let placed: Vec<f64> = (0..=100).map(|at| warp.apply(Point::new(f64::from(at), 0.0)).x).collect();
            assert!(placed.windows(2).all(|pair| pair[1] >= pair[0] && pair[1] - pair[0] < 7.0), "{to}: {placed:?}");
            assert!(near(Point::new(placed[100], 0.0), to - 10.0, 0.0), "{to}");
        }
    }

    #[test]
    fn what_rides_a_curves_end_turns_with_its_handle_and_is_not_grown_by_it() {
        let turn = |carry: Affine| {
            let (at, along) = (carry.apply(Point::new(200.0, 0.0)), carry.apply(Point::new(201.0, 0.0)));
            ((along.y - at.y).atan2(along.x - at.x).to_degrees(), (along.x - at.x).hypot(along.y - at.y))
        };
        // The end's handle set up at 20° from the line's way: at rest, nothing is turned.
        let mut tail = Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        let (sin, cos) = 20f64.to_radians().sin_cos();
        tail.spine[2].bend = Some(Bend { into: [-60.0 * cos, -60.0 * sin], out: [0.0, 0.0] });
        let (angle, grown) = turn(tail.carry(None, 0).unwrap());
        assert!(angle.abs() < 1e-9 && (grown - 1.0).abs() < 1e-9, "{angle} {grown}");
        // The handle posed 20° further round and twice as long: turned by 20°, not grown.
        let (sin, cos) = 40f64.to_radians().sin_cos();
        tail.pose_bend(2, 0, Bend { into: [-120.0 * cos, -120.0 * sin], out: [0.0, 0.0] });
        let (angle, grown) = turn(tail.carry(None, 0).unwrap());
        assert!((angle - 20.0).abs() < 1e-6 && (grown - 1.0).abs() < 1e-9, "{angle} {grown}");
        // The end moved, its handle turns with it, and so does what rides it.
        let mut moved = Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        moved.pose_knot(2, 0, [100.0, 100.0]);
        let (angle, _) = turn(moved.carry(None, 0).unwrap());
        assert!((angle - 90.0).abs() < 1e-6, "{angle}");
        // The line made twice as long: what rides its end goes with it and is not grown, as the
        // drawing it bends is stretched along the line and not across it.
        let mut long = Deformer::curve(DeformerId(2), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        long.pose_knot(2, 0, [400.0, 0.0]);
        let carry = long.carry(None, 0).unwrap();
        let (angle, grown) = turn(carry);
        let end = carry.apply(Point::new(200.0, 0.0));
        assert!(angle.abs() < 1e-6 && (grown - 1.0).abs() < 1e-9 && near(end, 400.0, 0.0), "{angle} {grown} {end:?}");
    }

    /// The user's, 2026-12-09: a value first keyed on a later frame left the frames keyed
    /// before without a key of it, and they changed with it.
    #[test]
    fn a_value_first_keyed_later_keeps_the_frames_keyed_before() {
        let mut arm = arm();
        arm.bones[0].turns.set(0, 10.0);
        arm.bones[0].turns.set(20, 40.0);
        let still = arm.bones[1].turn;
        let before = arm.clone();
        arm.bones[1].turns.set(10, still + 30.0);
        arm.hold_first_keys(&before, 10);
        let turns: Vec<(u32, f64)> = arm.bones[1].turns.keys().iter().map(|key| (key.frame, key.value)).collect();
        assert_eq!(turns, [(0, still), (10, still + 30.0), (20, still)]);
        assert!(arm.bones[1].stretches.is_empty(), "what was not keyed stays so");

        // A curve's handles never posed, first keyed on frame 10, are kept as shown on frame 0.
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        tail.spine[2].moves.set(0, [0.0, 60.0]);
        let (before, line) = (tail.clone(), tail.line(Some(0)));
        tail.spine[1].bends_into.set(10, [0.0, 30.0]);
        tail.spine[1].bends_out.set(10, [0.0, 30.0]);
        tail.hold_first_keys(&before, 10);
        assert!(tail.spine[1].bends_into.key(0).is_some());
        assert!(line.iter().zip(&tail.line(Some(0))).all(|(a, b)| near(*b, a.x, a.y)), "frame 0 as it was");
    }

    #[test]
    fn a_points_handles_are_posed_and_keyed() {
        let close = |a: Bend, b: Bend| a.into.iter().chain(&a.out).zip(b.into.iter().chain(&b.out)).all(|(a, b)| (a - b).abs() < 1e-9);
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        let rest = tail.line(None);
        // Not posed, a point's handles are shown as they are at rest.
        assert_eq!(tail.handles_at(1, 0), tail.handles(1));
        // Posed, they are shown as asked on the frame, and the line passes as they say; the
        // rest is as it was, and with no keys it is so on every frame.
        let asked = Bend { into: [-20.0, 30.0], out: [40.0, -10.0] };
        tail.pose_bend(1, 0, asked);
        assert!(close(tail.handles_at(1, 0).unwrap(), asked) && close(tail.handles_at(1, 7).unwrap(), asked));
        assert!(tail.line(None) == rest && tail.spine[1].bend.is_none() && tail.line(Some(0)) != rest && !tail.is_animated());
        // Another point moved, this one's handles stay as they are; the point itself moved,
        // they turn and grow with it, as those at rest do; posed again there, they are shown
        // as asked again.
        tail.pose_knot(2, 0, [100.0, 100.0]);
        assert!(close(tail.handles_at(1, 0).unwrap(), asked), "{:?}", tail.handles_at(1, 0));
        let mut cornered = Deformer::curve(DeformerId(3), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        cornered.spine[1].bend = Some(Bend { into: [-30.0, 10.0], out: [30.0, 10.0] });
        let was = cornered.handles_at(1, 0).unwrap();
        cornered.pose_knot(0, 0, [0.0, -80.0]);
        cornered.pose_knot(2, 0, [200.0, 90.0]);
        assert!(close(cornered.handles_at(1, 0).unwrap(), was), "handles of their own stay too");
        tail.pose_knot(1, 0, [100.0, 50.0]);
        assert!(!close(tail.handles_at(1, 0).unwrap(), asked));
        tail.pose_bend(1, 0, asked);
        assert!(close(tail.handles_at(1, 0).unwrap(), asked), "{:?}", tail.handles_at(1, 0));

        // Of a point that has keys, the handles are keyed: on the frame, and as they were on
        // the point's other keys, so that only this frame changes.
        let mut keyed = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        keyed.spine[1].moves.set(0, [0.0, 0.0]);
        keyed.spine[1].moves.set(10, [0.0, 20.0]);
        let before = keyed.handles_at(1, 0).unwrap();
        keyed.pose_bend(1, 10, asked);
        let half = keyed.handles_at(1, 5).unwrap();
        assert!(close(keyed.handles_at(1, 0).unwrap(), before) && close(keyed.handles_at(1, 10).unwrap(), asked));
        assert!(half.out[0] > before.out[0] && half.out[0] < asked.out[0], "{half:?}");
        assert_eq!((keyed.spine[1].bends_into.keys().len(), keyed.spine[1].bends_out.keys().len(), keyed.key_frames().len()), (2, 2, 2));
        // The keys of a frame go together: keyed, moved and taken away. A point whose handles
        // were never posed has them keyed too, as they are shown, so the line is as it was.
        let line = keyed.line(Some(20));
        keyed.key_all(20);
        assert_eq!((keyed.spine[1].bends_out.keys().len(), keyed.spine[0].bends_out.keys().len()), (3, 1));
        assert!(line.iter().zip(&keyed.line(Some(20))).all(|(a, b)| near(*b, a.x, a.y)));
        keyed.move_keys(20, 30);
        assert!(keyed.spine[1].bends_into.key(30).is_some() && close(keyed.handles_at(1, 30).unwrap(), asked));
        for frame in [0, 10, 30] {
            keyed.remove_keys(frame);
        }
        assert!(!keyed.is_animated() && close(keyed.handles_at(1, 3).unwrap(), asked));
        // Posed as the smooth way through, a point passes as one without handles does.
        let mut cornered = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        cornered.pose_knot(2, 0, [100.0, 100.0]);
        cornered.pose_knot(1, 0, [100.0, 10.0]);
        let smooth = cornered.line(Some(0));
        cornered.spine[1].bend = Some(Bend::default());
        assert!(cornered.line(Some(0)) != smooth);
        let way = cornered.smooth_handles_at(1, 0).unwrap();
        cornered.pose_bend(1, 0, way);
        let again = cornered.line(Some(0));
        assert!(smooth.iter().zip(&again).all(|(a, b)| near(*b, a.x, a.y)) && cornered.spine[1].bend == Some(Bend::default()));
        // Put back, the handles are those of the rest again.
        keyed.rest_bend(1, 3);
        assert_eq!((keyed.handles_at(1, 3), keyed.spine[1].bent), (keyed.handles(1), Bend::default()));
    }

    #[test]
    fn an_envelope_holds_what_is_within_it_and_takes_it_along() {
        // An outline round a shape, through four points: a square stood on its corner.
        let corners = [[100.0, 0.0], [200.0, 100.0], [100.0, 200.0], [0.0, 100.0]];
        let mut belly = Deformer::envelope(DeformerId(3), "Belly", &corners);
        assert!(belly.is_envelope() && belly.is_curve() && belly.kind().1 == "envelope" && belly.line(None).len() == 4 * PIECES);
        assert!(belly.warp(0, 1.0).is_still());
        let points = [Point::new(100.0, 100.0), Point::new(130.0, 60.0), Point::new(40.0, 110.0), Point::new(260.0, 30.0)];
        // Moved as a whole, it takes everything along exactly, within it and without.
        for (knot, at) in corners.iter().enumerate() {
            belly.pose_knot(knot, 0, [at[0] + 30.0, at[1] - 10.0]);
        }
        let moved = belly.warp(0, 1.0);
        for at in points {
            assert!(near(moved.apply(at), at.x + 30.0, at.y - 10.0), "{at:?} to {:?}", moved.apply(at));
        }
        // Made twice as large about its middle, what it holds is twice as large.
        for (knot, at) in corners.iter().enumerate() {
            belly.pose_knot(knot, 0, [100.0 + (at[0] - 100.0) * 2.0, 100.0 + (at[1] - 100.0) * 2.0]);
        }
        let grown = belly.warp(0, 1.0);
        for at in points {
            assert!(near(grown.apply(at), 100.0 + (at.x - 100.0) * 2.0, 100.0 + (at.y - 100.0) * 2.0), "{at:?} to {:?}", grown.apply(at));
        }
        // One point pulled out: what is on it goes all the way, what is near it most of the
        // way, and what is by the far side hardly moves.
        for (knot, at) in corners.iter().enumerate() {
            belly.pose_knot(knot, 0, *at);
        }
        belly.pose_knot(1, 0, [260.0, 100.0]);
        let bulged = belly.warp(0, 1.0);
        assert!(!bulged.is_still() && near(bulged.apply(Point::new(200.0, 100.0)), 260.0, 100.0));
        let (by_it, middle, far) = (bulged.apply(Point::new(180.0, 100.0)), bulged.apply(Point::new(100.0, 100.0)), bulged.apply(Point::new(15.0, 100.0)));
        assert!(by_it.x > 215.0 && middle.x > 105.0 && middle.x < 130.0 && far.x < 18.0 && (middle.y - 100.0).abs() < 1e-6, "{by_it:?} {middle:?} {far:?}");
        // With circles, what is outside the outline is taken along only as far as it reaches.
        let outside = Point::new(230.0, 100.0);
        let free = bulged.apply(outside);
        for knot in 0..4 {
            belly.set_circles(knot, [10.0, 20.0]);
        }
        let bound = belly.warp(0, 1.0);
        assert!(free.x > 260.0 && bound.apply(outside) == outside && bound.apply(Point::new(180.0, 100.0)) == by_it, "{free:?}");
        // Its pose is keyed like a curve's.
        belly.key_all(4);
        assert_eq!(belly.key_frames().into_iter().collect::<Vec<_>>(), [4]);
    }

    #[test]
    fn a_shot_given_new_ids_keeps_its_layers_on_their_bones() {
        let mut project = crate::Project::default();
        let mut next = 1000;
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.deformers.push(Arc::new(arm()));
        Arc::make_mut(&mut shot.layers[0]).deformer = Some(DeformerId(1));
        shot.places.insert(1, [30.0, 40.0]);
        shot.reidentify(crate::ShotId(999), || {
            next += 1;
            next
        });
        let bones = shot.deformers[0].id;
        assert!(bones.0 > 1000 && shot.layers[0].deformer == Some(bones) && shot.node_ids().any(|id| id == bones.0));
        assert_eq!(shot.places.get(&bones.0), Some(&[30.0, 40.0]), "where it was put in the node view goes with it");
    }

    #[test]
    fn a_peg_that_follows_a_point_is_carried_as_the_point_is_posed() {
        use crate::{Follow, Inherit, Peg, PegId, Transform};
        let mut project = crate::Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.deformers.push(Arc::new(arm()));
        Arc::make_mut(&mut shot.layers[0]).deformer = Some(DeformerId(1));
        let end = Some(Follow { deformer: DeformerId(1), point: None, bends: false });
        let fist = |follows, inherit| Peg {
            id: PegId(50),
            name: "Fist-P".to_string(),
            parent: None,
            transform: Transform::default(),
            animation: Default::default(),
            template: None,
            follows,
            inherit,
            matches: Default::default(),
        };
        // The forearm swung down a quarter round the elbow at (110, 20), and made twice as
        // long: the hand at (210, 20) is at (110, 220), and what is 10 past it goes along.
        let posed = Arc::make_mut(&mut shot.deformers[0]);
        posed.pose_turn(1, 0, 90.0);
        posed.pose_stretch(1, 0, 2.0);
        let carried = |shot: &Shot| shot.world(Some(PegId(50)), 0).apply(Point::new(220.0, 20.0));
        let place = |shot: &mut Shot, follows, inherit| {
            shot.pegs = vec![Arc::new(fist(follows, inherit))];
            carried(shot)
        };
        let all = Inherit::default();
        assert!(near(place(shot, end, all), 110.0, 240.0), "{:?}", carried(shot));
        // Taking less of it: about the hand, where it was at rest.
        assert!(near(place(shot, end, Inherit { scale: false, ..all }), 110.0, 230.0), "{:?}", carried(shot));
        assert!(near(place(shot, end, Inherit { rotation: false, scale: false, ..all }), 120.0, 220.0), "{:?}", carried(shot));
        assert!(near(place(shot, end, Inherit { position: false, ..all }), 210.0, 40.0), "{:?}", carried(shot));
        // A peg that follows nothing, or a point the chain has not got, is not carried.
        assert!(near(place(shot, None, all), 220.0, 20.0));
        assert!(near(place(shot, Some(Follow { deformer: DeformerId(1), point: Some(7), bends: false }), all), 220.0, 20.0));
        // The elbow, the joint the upper arm ends at, which is not turned: there it is moved
        // not at all.
        assert!(near(place(shot, Some(Follow { deformer: DeformerId(1), point: Some(1), bends: false }), all), 220.0, 20.0));

        // Under a parent of its own, where the bones' layer is under another: the hand is
        // followed where it is in the scene. The arm is 50 lower; the fist's parent is not.
        let lift = Peg { id: PegId(60), name: "Lift".to_string(), transform: Transform { position: [0.0, 50.0], ..Transform::default() }, ..fist(None, all) };
        Arc::make_mut(&mut shot.layers[0]).parent = Some(PegId(60));
        let position = Inherit { rotation: false, scale: false, ..all };
        shot.pegs = vec![Arc::new(lift), Arc::new(fist(end, position))];
        assert!(near(shot.world(Some(PegId(50)), 0).apply(Point::new(210.0, 70.0)), 110.0, 270.0));

        // A curve's end, moved, is followed too; and copied with new ids, the peg follows the
        // copy's deformer.
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        tail.pose_knot(2, 0, [200.0, 100.0]);
        Arc::make_mut(&mut shot.layers[0]).parent = None;
        (shot.deformers, shot.pegs) = (vec![Arc::new(tail)], vec![Arc::new(fist(end, position))]);
        assert!(near(shot.world(Some(PegId(50)), 0).apply(Point::new(200.0, 0.0)), 200.0, 100.0));
        let mut next = 1000;
        shot.reidentify(crate::ShotId(999), || {
            next += 1;
            next
        });
        assert_eq!(shot.pegs[0].follows.map(|follow| follow.deformer), Some(shot.deformers[0].id));
    }

    #[test]
    fn a_peg_that_bends_what_it_carries_passes_the_bend_to_its_drawings_and_carries_its_pegs() {
        use crate::{Follow, Peg, PegId, Transform};
        let mut project = crate::Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        shot.deformers.push(Arc::new(arm()));
        Arc::make_mut(&mut shot.layers[0]).deformer = Some(DeformerId(1));
        // The forearm swung down a quarter round the elbow at (110, 20).
        Arc::make_mut(&mut shot.deformers[0]).pose_turn(1, 0, 90.0);
        let peg = |id, parent, follows| Peg {
            id: PegId(id),
            name: format!("P{id}"),
            parent,
            transform: Transform::default(),
            animation: Default::default(),
            template: None,
            follows,
            inherit: Default::default(),
            matches: Default::default(),
        };
        // The lower arm's peg follows the end and bends what it carries; the fist's peg is under it.
        let bends = Some(Follow { deformer: DeformerId(1), point: None, bends: true });
        shot.pegs = vec![Arc::new(peg(50, None, bends)), Arc::new(peg(80, Some(PegId(50)), None))];
        let up = shot.layers[0].clone();
        let down = crate::Layer { id: crate::LayerId(70), parent: Some(PegId(50)), deformer: None, ..(*up).clone() };
        shot.layers.push(Arc::new(down.clone()));
        assert_eq!(shot.bending(&down), Some(DeformerId(1)));
        // A point of the lower arm, by the forearm, is bent as the upper arm's own drawing is
        // there; and the peg does not carry it besides.
        let d = down.density;
        let at = Point::new(180.0 * d, 20.0 * d);
        let (bent, own) = (shot.warp_of(&down, 0).expect("bent").apply(at), shot.warp_of(&up, 0).unwrap().apply(at));
        assert!(near(bent, own.x, own.y) && near(Point::new(bent.x / d, bent.y / d), 110.0, 90.0), "{bent:?} {own:?}");
        assert!(near(shot.layer_world(&down, 0).apply(Point::new(5.0, 5.0)), 5.0, 5.0), "not carried");
        // The fist's peg is carried by the end, as a peg that follows is.
        let hand = shot.world(Some(PegId(80)), 0).apply(Point::new(210.0, 20.0));
        assert!(near(hand, 110.0, 120.0), "{hand:?}");
        // Not inheriting the rotation, with its pivot at the hand, it rides the end without
        // turning with it, as without the position it stays where it is: what the bones carry
        // the lower arm's peg by is its parent's for it to leave out.
        let fist = |shot: &mut Shot, inherit| {
            let fist = Arc::make_mut(&mut shot.pegs[1]);
            (fist.inherit, fist.transform.pivot) = (inherit, [210.0, 20.0]);
            shot.world(Some(PegId(80)), 0).apply(Point::new(220.0, 20.0))
        };
        let all = crate::Inherit::default();
        let unturned = fist(shot, crate::Inherit { rotation: false, ..all });
        assert!(near(unturned, 120.0, 120.0), "{unturned:?}");
        assert!(near(fist(shot, crate::Inherit { position: false, ..all }), 210.0, 30.0));
        assert!(near(fist(shot, all), 110.0, 130.0));
        Arc::make_mut(&mut shot.pegs[1]).inherit = all;
        // Not bending, the drawing is carried, not bent.
        Arc::make_mut(&mut shot.pegs[0]).follows = Some(Follow { deformer: DeformerId(1), point: None, bends: false });
        assert_eq!((shot.bending(&down), shot.warp_of(&down, 0).is_none()), (None, true));
        assert!(near(shot.layer_world(&down, 0).apply(Point::new(210.0, 20.0)), 110.0, 120.0));
    }

    #[test]
    fn a_peg_takes_from_its_parent_only_what_it_inherits() {
        use crate::{Inherit, Peg, PegId, Transform};
        let mut project = crate::Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        let peg = |id, parent, transform, inherit| {
            Arc::new(Peg {
                id: PegId(id),
                name: id.to_string(),
                parent,
                transform,
                animation: Default::default(),
                template: None,
                follows: None,
                inherit,
                matches: Default::default(),
            })
        };
        // A parent that moves 100 across, turns a quarter and scales twice; a child at (10, 0)
        // of it, with its pivot there.
        let above = Transform { position: [100.0, 0.0], rotation: 90.0, scale: [2.0, 2.0], ..Transform::default() };
        let child = Transform { position: [10.0, 0.0], ..Transform::default() };
        let world = |shot: &mut Shot, inherit| {
            shot.pegs = vec![peg(1, None, above, Inherit::default()), peg(2, Some(PegId(1)), child, inherit)];
            let at = shot.world(Some(PegId(2)), 0).apply(Point::new(1.0, 0.0));
            [at.x, at.y]
        };
        let all = Inherit::default();
        // All of it: (1, 0) of the child is (11, 0) of the parent, turned and doubled.
        let whole = world(shot, all);
        assert!(near(Point::new(whole[0], whole[1]), 100.0, 22.0), "{whole:?}");
        // Without the scale or the rotation, its pivot goes where the parent puts it, and
        // what is about the pivot is not scaled, or not turned.
        let unscaled = world(shot, Inherit { scale: false, ..all });
        assert!(near(Point::new(unscaled[0], unscaled[1]), 100.0, 21.0), "{unscaled:?}");
        let unturned = world(shot, Inherit { rotation: false, ..all });
        assert!(near(Point::new(unturned[0], unturned[1]), 102.0, 20.0), "{unturned:?}");
        // Without the position, the pivot stays where its own values put it.
        let unmoved = world(shot, Inherit { position: false, ..all });
        assert!(near(Point::new(unmoved[0], unmoved[1]), 10.0, 2.0), "{unmoved:?}");
        // Only the parent's own transform is left out: a peg above the parent, which turns
        // a quarter the other way and moves 1000 down, still counts, for the parent's
        // world and for the child's alike.
        let top = Transform { position: [0.0, 1000.0], rotation: -90.0, ..Transform::default() };
        let under_top = |shot: &mut Shot, inherit| {
            shot.pegs = vec![peg(0, None, top, all), peg(1, Some(PegId(0)), above, all), peg(2, Some(PegId(1)), child, inherit)];
            let at = shot.world(Some(PegId(2)), 0).apply(Point::new(1.0, 0.0));
            (at, shot.world(Some(PegId(0)), 0).apply(Point::new(10.0, 2.0)))
        };
        let (at, expected) = under_top(shot, Inherit { position: false, ..all });
        assert!(near(at, expected.x, expected.y), "{at:?} is the top peg's (10, 2): {expected:?}");
        let (at, _) = under_top(shot, all);
        let whole_under_top = shot.world(Some(PegId(0)), 0).apply(Point::new(whole[0], whole[1]));
        assert!(near(at, whole_under_top.x, whole_under_top.y), "{at:?}");
        // What is above a peg, as the viewport moves it by, is the same.
        let child_peg = shot.pegs[2].clone();
        let above_child = shot.above(&child_peg, 0).mul(&child_peg.transform_at(0).matrix()).apply(Point::new(1.0, 0.0));
        assert!(near(above_child, at.x, at.y), "{above_child:?}");
    }

    /// The arm with IK on, reaching for `goal`.
    fn reaching(goal: [f64; 2]) -> Deformer {
        Deformer { ik: Some(Ik { on: true, goal, ..Ik::default() }), ..arm() }
    }

    /// Which side of the line from the shoulder to the hand the elbow is on: above 0 turned on
    /// from it, below turned back.
    fn side(joints: &[Point]) -> f64 {
        let (elbow, hand) = ((joints[1].x - joints[0].x, joints[1].y - joints[0].y), (joints[2].x - joints[0].x, joints[2].y - joints[0].y));
        elbow.0 * hand.1 - elbow.1 * hand.0
    }

    #[test]
    fn ik_turns_two_bones_so_the_hand_is_on_its_goal_and_bent_as_they_were() {
        let mut arm = reaching([110.0, 120.0]);
        arm.bones[1].turn = 10.0;
        let joints = arm.joints(Some(0));
        assert!(near(joints[2], 110.0, 120.0), "{joints:?}");
        let upper = (joints[1].x - 10.0).hypot(joints[1].y - 20.0);
        assert!((upper - 100.0).abs() < 1e-6 && side(&joints) > 0.0, "the elbow stays on the side the turns bend it to: {joints:?}");
        // Bent the other way by their own turns, the other way it is.
        arm.bones[1].turn = -10.0;
        assert!(near(arm.joints(Some(0))[2], 110.0, 120.0) && side(&arm.joints(Some(0))) < 0.0);
        // The turns IK gives are what the drawing and a follower are carried by: the hand's
        // rest goes to the goal.
        let hand = arm.warp(0, 1.0).apply(Point::new(210.0, 20.0));
        assert!((hand.x - 110.0).abs() < 0.01 && (hand.y - 120.0).abs() < 0.01, "{hand:?}");
        let carried = arm.carry(None, 0).unwrap().apply(Point::new(210.0, 20.0));
        assert!(near(carried, 110.0, 120.0), "{carried:?}");
        // Off, the bones are as their own turns have them.
        arm.ik.as_mut().unwrap().on = false;
        assert!((arm.joints(Some(0))[2].y - 20.0 + 100.0 * 10f64.to_radians().sin()).abs() < 1e-6);
    }

    #[test]
    fn two_bones_bend_back_with_flip_lying_straight_or_bent() {
        let mut arm = reaching([110.0, 120.0]);
        let joints = arm.joints(Some(0));
        assert!(near(joints[2], 110.0, 120.0) && side(&joints) > 0.0 && arm.posed(0)[1].0 > 0.0, "{joints:?}");
        arm.ik.as_mut().unwrap().flip = true;
        let joints = arm.joints(Some(0));
        assert!(near(joints[2], 110.0, 120.0) && side(&joints) < 0.0 && arm.posed(0)[1].0 < 0.0, "{joints:?}");
        // Bent by their own turns, the other way from how they bend, either way.
        for turn in [10.0, -10.0] {
            arm.bones[1].turn = turn;
            for flip in [false, true] {
                arm.ik.as_mut().unwrap().flip = flip;
                let joints = arm.joints(Some(0));
                let bends = if flip { -turn } else { turn };
                assert!(near(joints[2], 110.0, 120.0) && side(&joints).signum() == bends.signum(), "{turn} {flip}: {joints:?}");
            }
        }
    }

    #[test]
    fn bend_back_keyed_is_held_from_key_to_key() {
        let mut arm = reaching([110.0, 120.0]);
        arm.bones[1].turn = 10.0;
        let ik = arm.ik.as_mut().unwrap();
        ik.flips.set(0, false);
        ik.pose_flip(10, true);
        assert!(ik.flips.key(10).is_some_and(|key| key.value && key.out == Interp::Hold));
        assert!(side(&arm.joints(Some(5))) > 0.0 && side(&arm.joints(Some(10))) < 0.0 && side(&arm.joints(Some(40))) < 0.0);
        assert!(arm.is_animated() && arm.pose_values().contains(&PoseValue::Flip));
        // Later by 5, its keys are.
        assert!(arm.shifted(5).ik.unwrap().flips.key(15).is_some());
    }

    #[test]
    fn out_of_reach_the_bones_point_at_the_goal_or_grow_to_it() {
        let mut arm = reaching([10.0, 520.0]);
        let joints = arm.joints(Some(0));
        assert!(near(joints[1], 10.0, 120.0) && near(joints[2], 10.0, 220.0), "{joints:?}");
        arm.ik.as_mut().unwrap().stretch = true;
        let joints = arm.joints(Some(0));
        assert!(near(joints[1], 10.0, 270.0) && near(joints[2], 10.0, 520.0), "{joints:?}");
        assert!(arm.posed(0).iter().all(|(_, stretch)| (stretch - 2.5).abs() < 1e-9));
        // A squash keyed on a bone is kept, and the others bend to make up for it.
        arm.ik.as_mut().unwrap().goal = [110.0, 120.0];
        arm.bones[0].stretch = 0.8;
        let joints = arm.joints(Some(0));
        assert!(near(joints[2], 110.0, 120.0) && ((joints[1].x - 10.0).hypot(joints[1].y - 20.0) - 80.0).abs() < 1e-6, "{joints:?}");
    }

    #[test]
    fn more_bones_are_drawn_to_the_goal_and_the_joint_reaching_can_be_any() {
        let bones = vec![Bone::at_rest(0.0, 100.0), Bone::at_rest(10.0, 100.0), Bone::at_rest(10.0, 100.0)];
        let mut tail = Deformer { ik: Some(Ik { on: true, goal: [150.0, 150.0], ..Ik::default() }), ..Deformer::new(DeformerId(1), "Tail", [0.0, 0.0], bones) };
        let end = tail.joints(Some(0))[3];
        assert!((end.x - 150.0).hypot(end.y - 150.0) < IK_NEAR, "{end:?}");
        // The second bone's end reaching: the last bone goes along as its own turn says.
        let ik = tail.ik.as_mut().unwrap();
        (ik.point, ik.goal) = (Some(2), [100.0, 100.0]);
        let joints = tail.joints(Some(0));
        let last = (joints[3].y - joints[2].y).atan2(joints[3].x - joints[2].x) - (joints[2].y - joints[1].y).atan2(joints[2].x - joints[1].x);
        assert!(near(joints[2], 100.0, 100.0), "{joints:?}");
        assert!((last.to_degrees() - 10.0).abs() < 1e-6, "{}", last.to_degrees());
    }

    #[test]
    fn the_ik_switch_holds_from_key_to_key_and_keys_go_with_the_pose() {
        let mut arm = reaching([110.0, 120.0]);
        let ik = arm.ik.as_mut().unwrap();
        ik.ons.set(0, false);
        ik.ons.set(10, true);
        // Eased however, a switch is held.
        ik.ons.key_mut(0).unwrap().out = Interp::Linear;
        assert!(!ik.on_at(0) && !ik.on_at(9) && ik.on_at(10) && ik.on_at(30));
        assert!(near(arm.joints(Some(9))[2], 210.0, 20.0) && near(arm.joints(Some(10))[2], 110.0, 120.0));
        arm.key_all(20);
        let ik = arm.ik.as_ref().unwrap();
        assert!(ik.ons.key(20).is_some_and(|key| key.value && key.out == Interp::Hold) && ik.goals.key(20).is_some());
        assert_eq!(arm.key_frames_of(Some(PoseValue::Ik)).into_iter().collect::<Vec<_>>(), [0, 10, 20]);
        assert!(arm.shifted(5).ik.unwrap().ons.key(15).is_some() && arm.is_animated());
        arm.remove_keys_of(20, Some(PoseValue::Goal));
        assert!(arm.ik.as_ref().unwrap().goals.is_empty() && arm.ik.as_ref().unwrap().goal == [110.0, 120.0]);
    }

    #[test]
    fn a_peg_wired_into_the_ik_is_its_goal_and_a_circle_is_not_followed() {
        use crate::{Follow, Peg, PegId, Transform};
        let mut project = crate::Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        let mut chain = reaching([0.0, 0.0]);
        chain.ik.as_mut().unwrap().peg = Some(PegId(70));
        shot.deformers.push(Arc::new(chain));
        Arc::make_mut(&mut shot.layers[0]).deformer = Some(DeformerId(1));
        let peg = |id: u64, position: [f64; 2], follows: Option<Follow>| Peg {
            id: PegId(id),
            name: format!("P{id}"),
            parent: None,
            transform: Transform { position, ..Transform::default() },
            animation: Default::default(),
            template: None,
            follows,
            inherit: Default::default(),
            matches: Default::default(),
        };
        // The goal is the peg's pivot, and a peg that follows the hand goes there too.
        let hand = Some(Follow { deformer: DeformerId(1), point: None, bends: false });
        shot.pegs = vec![Arc::new(peg(70, [110.0, 120.0], None)), Arc::new(peg(80, [0.0, 0.0], hand))];
        let posed = shot.chain(DeformerId(1), 0).unwrap();
        assert!(near(posed.joints(Some(0))[2], 110.0, 120.0), "{:?}", posed.joints(Some(0)));
        assert!(near(shot.world(Some(PegId(80)), 0).apply(Point::new(210.0, 20.0)), 110.0, 120.0));
        // Where the chain's layer is under a peg of its own, the goal is taken into its space.
        shot.pegs.push(Arc::new(peg(60, [0.0, 50.0], None)));
        Arc::make_mut(&mut shot.layers[0]).parent = Some(PegId(60));
        assert_eq!(shot.goal_of(DeformerId(1), PegId(70), 0), Some([110.0, 70.0]));
        assert!(near(shot.chain(DeformerId(1), 0).unwrap().joints(Some(0))[2], 110.0, 70.0));
        // The goal following the hand itself, or under a peg that does, would go round in a
        // circle: it is not followed, and the goal is as it was set.
        assert!(!shot.ik_loops(DeformerId(1), PegId(70)));
        assert!(shot.ik_loops(DeformerId(1), PegId(80)));
        shot.pegs[0] = Arc::new(Peg { parent: Some(PegId(80)), ..peg(70, [110.0, 120.0], None) });
        assert!(shot.ik_loops(DeformerId(1), PegId(70)));
        assert!(matches!(shot.chain(DeformerId(1), 0), Some(Cow::Borrowed(_))));
        let _ = shot.world(Some(PegId(70)), 0);
        // Switched off, the peg is not looked at.
        shot.pegs[0] = Arc::new(peg(70, [110.0, 120.0], None));
        Arc::make_mut(&mut shot.deformers[0]).ik.as_mut().unwrap().on = false;
        assert!(matches!(shot.chain(DeformerId(1), 0), Some(Cow::Borrowed(_))));
    }

    #[test]
    fn a_peg_in_the_start_port_carries_a_limbs_start_while_its_end_keeps_its_goal() {
        use crate::{Follow, Peg, PegId, Transform};
        let mut project = crate::Project::default();
        let shot = Arc::make_mut(&mut project.shots[0]);
        let peg = |id: u64, transform: Transform, follows: Option<Follow>| Peg {
            id: PegId(id),
            name: format!("P{id}"),
            parent: None,
            transform,
            animation: Default::default(),
            template: None,
            follows,
            inherit: Default::default(),
            matches: Default::default(),
        };
        // A leg reaching for a goal on the floor, its start wired to the body, which is 30 lower.
        let mut leg = reaching([150.0, 20.0]);
        leg.start_peg = Some(PegId(90));
        shot.deformers.push(Arc::new(leg));
        Arc::make_mut(&mut shot.layers[0]).deformer = Some(DeformerId(1));
        shot.pegs = vec![Arc::new(peg(90, Transform { position: [0.0, 30.0], ..Transform::default() }, None))];
        let joints = shot.chain(DeformerId(1), 0).unwrap().joints(Some(0));
        assert!(near(joints[0], 10.0, 50.0) && near(joints[2], 150.0, 20.0), "the hip goes with the body, the foot stays: {joints:?}");
        assert!(((joints[1].x - 10.0).hypot(joints[1].y - 50.0) - 100.0).abs() < 1e-6);
        // Without IK the chain goes with the body whole, turned as it is turned.
        Arc::make_mut(&mut shot.deformers[0]).ik = None;
        shot.pegs = vec![Arc::new(peg(90, Transform { rotation: 90.0, ..Transform::default() }, None))];
        let joints = shot.chain(DeformerId(1), 0).unwrap().joints(Some(0));
        assert!(near(joints[0], -20.0, 10.0) && near(joints[2], -20.0, 210.0), "{joints:?}");
        // What it bends goes with it: the hand's rest is carried round.
        let hand = shot.chain(DeformerId(1), 0).unwrap().warp(0, 1.0).apply(Point::new(210.0, 20.0));
        assert!((hand.x + 20.0).abs() < 0.01 && (hand.y - 210.0).abs() < 0.01, "{hand:?}");
        // A curve: its first point goes with the peg in its start port, its last to the pivot of
        // the one in its end port, and the points between stay.
        let mut tail = Deformer::curve(DeformerId(1), "Tail", &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]]);
        (tail.start_peg, tail.end_peg) = (Some(PegId(90)), Some(PegId(91)));
        shot.deformers = vec![Arc::new(tail)];
        let end = Transform { position: [250.0, 30.0], ..Transform::default() };
        shot.pegs = vec![Arc::new(peg(90, Transform { position: [0.0, 50.0], ..Transform::default() }, None)), Arc::new(peg(91, end, None))];
        let points = shot.chain(DeformerId(1), 0).unwrap().joints(Some(0));
        assert!(near(points[0], 0.0, 50.0) && near(points[1], 100.0, 0.0) && near(points[2], 250.0, 30.0), "{points:?}");
        assert!(near(shot.chain(DeformerId(1), 0).unwrap().joints(None)[0], 0.0, 0.0), "the rest stays");
        // A start peg that follows the curve would go round in a circle: it is not followed.
        shot.pegs[0] = Arc::new(peg(90, Transform::default(), Some(Follow { deformer: DeformerId(1), point: None, bends: false })));
        assert!(shot.ik_loops(DeformerId(1), PegId(90)));
        assert!(near(shot.chain(DeformerId(1), 0).unwrap().joints(Some(0))[0], 0.0, 0.0));
    }
}
