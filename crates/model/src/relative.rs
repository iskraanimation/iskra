//! An animation of one character put onto the rig of another (plan §4.12), as it differs from
//! the first's rest: each key is how far the first is from its rest there, taken into the
//! other's directions and size and put onto the other's own rest. Where applying a template
//! (see `apply`) copies the values, which are the one rig's own, this is for two rigs built
//! alike and drawn otherwise: their pegs are matched by name and what bends them by the pegs
//! it hangs from. Drawings stay the rig's, and so does their timing, but where a layer of the
//! animation changes its drawing: then the rig's shows its own of the same names.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::{
    Affine, Deformer, DeformerId, DrawingId, Exposure, Found, Ik, Layer, LayerId, Peg, PegId, Point, Project, Shot, ShotId, Track, Transform, compared,
};

/// A shot as a character rests in it on a frame.
#[derive(Clone, Copy, Debug)]
pub struct Rest<'a> {
    pub shot: &'a Shot,
    pub frame: u32,
}

/// What is put onto a rig: an animation, and the rest of who it is of. The two shots hold the
/// same character, its pegs under the same names.
#[derive(Clone, Copy, Debug)]
pub struct Performance<'a> {
    pub shot: &'a Shot,
    pub rest: Rest<'a>,
    /// The peg it is under, by name; without one, all the shot's.
    pub root: Option<&'a str>,
}

/// How it is asked to go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelativeOptions {
    /// Pegs matched by hand: a peg of the rig, by its name, to the animation's peg it takes
    /// from. Two of the rig's can take from one. An empty name leaves the rig's peg as it is.
    pub map: BTreeMap<String, String>,
    /// The size of what a peg of the rig's takes, by its name, instead of the one measured.
    pub sizes: BTreeMap<String, f64>,
    /// Where the animation's first frame goes.
    pub frame: u32,
    /// Keep the keys the rig has, and put the animation's over them.
    pub merge: bool,
}

/// One peg or event of the animation and what became of it, or what bends under a peg.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    /// What it is, in the animation: `peg`, `curve`, `bones`, `drawings` (a layer's
    /// changes of drawing) or `event`.
    pub kind: &'static str,
    pub item: String,
    pub rig: Option<String>,
    pub found: Found,
    /// How much larger its moves are on the rig, as the scene sees them.
    pub size: Option<f64>,
    pub note: Option<String>,
    /// Whether the animation does anything with it: what does not is nothing missed.
    pub moves: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Relative {
    pub matches: Vec<Carried>,
    /// The rig's pegs nothing is put onto: left as they are.
    pub untouched: Vec<String>,
}

/// A name's words that say a peg is of a leg, whose end is on the ground.
const LEG: [&str; 5] = ["leg", "foot", "thigh", "shin", "knee"];
/// The sizes that are taken for true: a pivot that nobody set gives others.
const SIZES: std::ops::RangeInclusive<f64> = 0.2..=5.0;

/// A name as two characters have it: as [`compared`], without what it says of being a peg.
fn stem(name: &str) -> String {
    let name = ["-Peg", "_Peg", " Peg", "-P", "_P", " P"].iter().find_map(|end| name.strip_suffix(end)).filter(|name| !name.is_empty()).unwrap_or(name);
    compared(name, false)
}

/// The same, one or many alike: `shoulders` and `shoulder`.
fn loose(name: &str) -> String {
    let stem = stem(name);
    stem.strip_suffix('s').filter(|one| one.len() > 2).map(str::to_string).unwrap_or(stem)
}

/// The stem of the peg on the other side, for a name that ends or begins with a side.
fn twins(stem: &str) -> Vec<String> {
    let other = |side: &str| if side == "l" { "r" } else { "l" };
    ["l", "r"]
        .into_iter()
        .flat_map(|side| {
            let end = stem.strip_suffix(side).map(|base| format!("{base}{}", other(side)));
            let start = stem.strip_prefix(side).map(|base| format!("{}{base}", other(side)));
            [end, start]
        })
        .flatten()
        .filter(|twin| twin.len() > 1)
        .collect()
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn less(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn length([x, y]: [f64; 2]) -> f64 {
    x.hypot(y)
}

/// A direction through a transform: how it turns and scales, not where it puts.
fn through(by: &Affine, [x, y]: [f64; 2]) -> [f64; 2] {
    [by.m[0] * x + by.m[2] * y, by.m[1] * x + by.m[3] * y]
}

impl Rest<'_> {
    fn peg(&self, name: &str) -> Option<&Peg> {
        self.shot.pegs.iter().find(|peg| peg.name == name).map(|peg| &**peg)
    }

    /// Where a peg's pivot is in the scene. One that was left at nothing says nothing.
    fn pivot(&self, name: &str) -> Option<[f64; 2]> {
        let peg = self.peg(name)?;
        let pivot = self.shot.pose(peg, self.frame).pivot;
        let at = self.shot.world(Some(peg.id), self.frame).apply(Point::new(pivot[0], pivot[1]));
        (pivot != [0.0; 2]).then_some([at.x, at.y])
    }

    fn apart(&self, one: &str, other: &str) -> Option<f64> {
        Some(length(less(self.pivot(one)?, self.pivot(other)?)))
    }

    /// The names from a peg up to the top, its own first.
    fn line<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        self.shot.ancestors(self.peg(name).map(|peg| peg.id)).map(|peg| peg.name.as_str())
    }

    fn is_of(&self, name: &str, words: &[&str]) -> bool {
        self.line(name).any(|name| words.iter().any(|word| stem(name).contains(word)))
    }

    /// The way a chain or a curve goes at rest, in the scene: from its first point to its
    /// last, or of an envelope, which closes on itself, to the point half round it.
    fn way(&self, deformer: &Deformer) -> Option<[f64; 2]> {
        let points = deformer.joints(None);
        let last = if deformer.closed { points.get(points.len() / 2)? } else { points.last()? };
        let space = self.shot.world(self.shot.home_of(deformer.id), self.frame);
        let way = through(&space, [last.x - points[0].x, last.y - points[0].y]);
        (length(way) > 1e-6).then_some(way)
    }

    /// What hangs from a peg: the deformers whose space is the peg's.
    fn bends(&self, name: &str) -> Vec<&Deformer> {
        bends(self.shot, name)
    }
}

fn bends<'a>(shot: &'a Shot, peg: &str) -> Vec<&'a Deformer> {
    let Some(peg) = shot.pegs.iter().find(|own| own.name == peg) else { return Vec::new() };
    shot.deformers.iter().map(|deformer| &**deformer).filter(|deformer| shot.home_of(deformer.id) == Some(peg.id)).collect()
}

/// The pegs under one, with it, parents first; without one, all that are not the camera's.
fn under(shot: &Shot, root: Option<PegId>) -> Vec<&Peg> {
    let camera = shot.camera.parent;
    let mut listed: Vec<&Peg> =
        shot.pegs.iter().map(|peg| &**peg).filter(|peg| root.map_or(peg.parent.is_none() && Some(peg.id) != camera, |root| peg.id == root)).collect();
    let mut seen: HashSet<PegId> = listed.iter().map(|peg| peg.id).collect();
    let mut at = 0;
    while at < listed.len() {
        let parent = listed[at].id;
        listed.extend(shot.pegs.iter().map(|peg| &**peg).filter(|peg| peg.parent == Some(parent) && seen.insert(peg.id)));
        at += 1;
    }
    listed
}

/// Which of the animation's pegs each of the rig's takes from: (the animation's, the rig's).
struct Pairs {
    listed: Vec<(String, String, Found)>,
}

impl Pairs {
    fn onto(&self, item: &str) -> Option<&str> {
        self.listed.iter().find(|(from, ..)| from == item).map(|(_, onto, _)| onto.as_str())
    }

    fn made(items: &[&Peg], rig: &[&Peg], roots: bool, map: &BTreeMap<String, String>) -> Pairs {
        let mut listed: Vec<(String, String, Found)> = Vec::new();
        let mut taken: HashSet<PegId> = HashSet::new();
        let mut given: HashSet<PegId> = HashSet::new();
        // By hand first. A peg that is given by hand is still given by its name too.
        for peg in rig {
            let Some(from) = map.get(&peg.name) else { continue };
            let item = items.iter().find(|item| item.name == *from);
            // One the animation has not got, as of another character's, is not meant for it.
            if item.is_some() || from.is_empty() {
                taken.insert(peg.id);
            }
            if let Some(item) = item {
                listed.push((item.name.clone(), peg.name.clone(), Found::Mapped));
            }
        }
        // The two tops are each other's, whatever they are called.
        if let (true, Some(item), Some(top)) = (roots, items.first(), rig.first())
            && taken.insert(top.id)
        {
            given.insert(item.id);
            listed.push((item.name.clone(), top.name.clone(), Found::Matched));
        }
        // Then by name, the stricter ways first: a name that two have says nothing.
        for (way, found) in [(stem as fn(&str) -> String, Found::Matched), (loose, Found::Elsewhere)] {
            for item in items {
                let name = way(&item.name);
                let mut alike = rig.iter().filter(|peg| way(&peg.name) == name && !taken.contains(&peg.id));
                let (Some(onto), None) = (alike.next(), alike.next()) else { continue };
                if !given.insert(item.id) {
                    continue;
                }
                taken.insert(onto.id);
                listed.push((item.name.clone(), onto.name.clone(), found));
            }
        }
        Pairs { listed }
    }
}

/// How sizes compare between two rigs at rest.
struct Measure<'a> {
    from: Rest<'a>,
    rig: Rest<'a>,
    pairs: &'a Pairs,
    legs: Option<f64>,
    head: Option<f64>,
}

impl<'a> Measure<'a> {
    fn new(from: Rest<'a>, rig: Rest<'a>, pairs: &'a Pairs) -> Measure<'a> {
        let mut measure = Measure { from, rig, pairs, legs: None, head: None };
        let listed = || pairs.listed.iter().filter(|(_, _, found)| *found != Found::Mapped);
        // A leg is as long as what bends it; with nothing that does, as from hip to foot.
        let legs: Vec<f64> = listed().filter(|(item, ..)| from.is_of(item, &LEG)).filter_map(|(item, onto, _)| measure.bent(item, onto)).collect();
        let feet = || {
            let foot = listed().find(|(item, ..)| stem(item).contains("foot"))?;
            let (hip, hip_onto, _) =
                listed().find(|(item, ..)| ["leg", "thigh"].iter().any(|word| stem(item).contains(word)) && from.line(&foot.0).any(|up| up == item))?;
            sound(rig.apart(&foot.1, hip_onto)?, from.apart(&foot.0, hip)?)
        };
        measure.legs = mean(&legs).or_else(feet);
        // The head, by how far what is right under it is from its neck.
        let parts: Vec<f64> = listed()
            .filter_map(|(item, onto, _)| {
                let parent = from.line(item).nth(1).filter(|parent| stem(parent) == "head")?;
                sound(rig.apart(onto, pairs.onto(parent)?)?, from.apart(item, parent)?)
            })
            .collect();
        measure.head = mean(&parts);
        measure
    }

    /// How much longer the one thing that bends the rig's peg is than that of the other.
    fn bent(&self, item: &str, onto: &str) -> Option<f64> {
        let (from, to) = (self.from.bends(item), self.rig.bends(onto));
        let ([from], [to]) = (&from[..], &to[..]) else { return None };
        sound(length(self.rig.way(to)?), length(self.from.way(from)?))
    }

    /// How much larger the rig's moves are than the peg's it takes from, as the scene sees
    /// them. Legs and what carries the head keep to the legs' length, so that feet stay on
    /// the ground under a body that goes up and down with them; what has another side to it
    /// goes by how far apart the two are, as shoulders that are wider swing wider.
    fn of(&self, item: &str, onto: &str) -> f64 {
        let trunk = || self.from.line(item).skip(1).find_map(|up| self.bent(up, self.pairs.onto(up)?));
        let overall = self.legs.or_else(trunk).unwrap_or(1.0);
        if self.from.is_of(item, &LEG) {
            return overall;
        }
        let in_head = self.from.line(item).skip(1).any(|up| stem(up) == "head");
        if in_head {
            return self.head.unwrap_or(overall);
        }
        let carries_head = self.from.shot.pegs.iter().any(|peg| stem(&peg.name) == "head" && self.from.line(&peg.name).any(|up| up == item));
        if carries_head {
            return overall;
        }
        let apart = || {
            let twins = twins(&stem(item));
            let (twin, twin_onto, _) = self.pairs.listed.iter().find(|(other, ..)| twins.contains(&stem(other)))?;
            sound(self.rig.apart(onto, twin_onto)?, self.from.apart(item, twin)?)
        };
        apart().or_else(trunk).unwrap_or(overall)
    }
}

fn sound(rig: f64, from: f64) -> Option<f64> {
    Some(rig / from).filter(|size| SIZES.contains(size))
}

fn mean(sizes: &[f64]) -> Option<f64> {
    (!sizes.is_empty()).then(|| sizes.iter().sum::<f64>() / sizes.len() as f64)
}

/// The value of a track with none of its keys, or its keys over the rig's.
macro_rules! put {
    ($merge:expr, $value:expr, $keys:expr, $new:expr, $moved:expr) => {{
        let moved = $moved;
        if !$merge {
            ($value, $keys) = ($new, moved);
        } else if moved.is_empty() && $keys.is_empty() {
            $value = $new;
        } else {
            $keys.merge(&moved);
        }
    }};
}

/// Give a peg of the rig what one of the animation does from its rest. `turn` takes a
/// direction of the one's space into the other's.
#[allow(clippy::too_many_arguments)]
fn carry_peg(onto: &mut Peg, rest: &Transform, item: &Peg, from: &Transform, by: u32, merge: bool, side: f64, turn: impl Fn([f64; 2]) -> [f64; 2], root: bool) {
    let place = |value: [f64; 2]| add(rest.position, turn(less(value, from.position)));
    let turned = |value: f64| rest.rotation + side * (value - from.rotation);
    let part = |rest: f64, value: f64, from: f64| if from.abs() < 1e-9 { rest } else { rest * value / from };
    let scaled = |value: [f64; 2]| [part(rest.scale[0], value[0], from.scale[0]), part(rest.scale[1], value[1], from.scale[1])];
    let leaned = |value: f64| rest.skew + side * (value - from.skew);
    let nearer = |value: f64| rest.depth + value - from.depth;
    let tilted = |value: [f64; 2]| [rest.tilt[0] + value[0] - from.tilt[0], rest.tilt[1] + side * (value[1] - from.tilt[1])];
    macro_rules! value {
        ($value:ident, $map:expr, $handle:expr) => {{
            let moved = item.animation.$value.mapped(&$map, $handle).shifted(by);
            // Where a shot's character stands is the shot's own: a top with no keys is no move.
            if !(root && moved.is_empty()) {
                put!(merge, onto.transform.$value, onto.animation.$value, $map(item.transform.$value), moved);
            }
        }};
    }
    let same = |handle: [f64; 2]| handle;
    value!(position, place, &turn);
    value!(rotation, turned, same);
    value!(scale, scaled, same);
    value!(skew, leaned, same);
    value!(depth, nearer, same);
    value!(tilt, tilted, same);
}

/// Whether a deformer's pose can be put onto another: says why not.
fn unlike(onto: &Deformer, item: &Deformer) -> Option<String> {
    let differ = onto.kind() != item.kind() || onto.bones.len() != item.bones.len() || onto.spine.len() != item.spine.len();
    differ.then(|| format!("its {} differ from the animation's: the pose is not put onto it", if onto.is_curve() { "points" } else { "bones" }))
}

/// The same of what bends: its points, handles, bones and goal.
#[allow(clippy::too_many_arguments)]
fn carry_bend(
    onto: &mut Deformer,
    rest: (&Deformer, u32),
    item: &Deformer,
    from: (&Deformer, u32),
    by: u32,
    merge: bool,
    side: f64,
    turn: impl Fn([f64; 2]) -> [f64; 2],
) {
    let ((rest, at), (from, from_at)) = (rest, from);
    let moved = |rest: [f64; 2], from: [f64; 2]| {
        let turn = &turn;
        move |value: [f64; 2]| add(rest, turn(less(value, from)))
    };
    let offset = moved(rest.offset_at(at), from.offset_at(from_at));
    put!(merge, onto.offset, onto.offsets, offset(item.offset), item.offsets.mapped(&offset, &turn).shifted(by));
    for (bone, ((own, item), from)) in onto.bones.iter_mut().zip(rest.bones.iter().zip(&item.bones).zip(&from.bones)) {
        let turned = |value: f64| own.turn_at(at) + side * (value - from.turn_at(from_at));
        let long = |value: f64| own.stretch_at(at) * value / Some(from.stretch_at(from_at)).filter(|part| part.abs() > 1e-9).unwrap_or(1.0);
        put!(merge, bone.turn, bone.turns, turned(item.turn), item.turns.mapped(turned, |handle| handle).shifted(by));
        put!(merge, bone.stretch, bone.stretches, long(item.stretch), item.stretches.mapped(long, |handle| handle).shifted(by));
    }
    for (knot, ((own, item), from)) in onto.spine.iter_mut().zip(rest.spine.iter().zip(&item.spine).zip(&from.spine)) {
        let (own_bent, from_bent) = (own.bent_at(at), from.bent_at(from_at));
        let place = moved(own.moved_at(at), from.moved_at(from_at));
        let (into, out) = (moved(own_bent.into, from_bent.into), moved(own_bent.out, from_bent.out));
        put!(merge, knot.moved, knot.moves, place(item.moved), item.moves.mapped(&place, &turn).shifted(by));
        put!(merge, knot.bent.into, knot.bends_into, into(item.bent.into), item.bends_into.mapped(&into, &turn).shifted(by));
        put!(merge, knot.bent.out, knot.bends_out, out(item.bent.out), item.bends_out.mapped(&out, &turn).shifted(by));
    }
    // A goal is a place, from where the chain starts: at rest, with IK off, it says nothing.
    if let (Some(ik), Some(goal)) = (onto.ik.as_mut(), item.ik.as_ref()) {
        let place = |value: [f64; 2]| add(rest.origin, turn(less(value, item.origin)));
        let Ik { on, ons, flip, flips, .. } = goal.clone();
        put!(merge, ik.on, ik.ons, on, ons.shifted(by));
        put!(merge, ik.flip, ik.flips, flip, flips.shifted(by));
        put!(merge, ik.goal, ik.goals, place(goal.goal), goal.goals.mapped(place, &turn).shifted(by));
    }
}

/// Whether a track's value is not the same on all frames.
fn moves<V: PartialEq + crate::Animatable>(track: &Track<V>) -> bool {
    track.keys().windows(2).any(|two| two[0].value != two[1].value)
}

/// Whether a peg is anywhere else than at its rest. A top with no keys is where its shot has it.
fn does(peg: &Peg, rest: Option<&Transform>, top: bool) -> bool {
    let frames = peg.animation.frames(None);
    if frames.is_empty() {
        return !top && rest.is_some_and(|rest| *rest != Transform { pivot: rest.pivot, ..peg.transform });
    }
    frames.into_iter().any(|frame| rest.is_none_or(|rest| *rest != Transform { pivot: rest.pivot, ..peg.transform_at(frame) }))
}

/// The same of what bends.
fn does_bend(item: &Deformer, rest: Option<(&Deformer, u32)>) -> bool {
    let pose = |deformer: &Deformer, frame: u32| {
        let bones: Vec<_> = deformer.bones.iter().map(|bone| (bone.turn_at(frame), bone.stretch_at(frame))).collect();
        let knots: Vec<_> = deformer.spine.iter().map(|knot| (knot.moved_at(frame), knot.bent_at(frame))).collect();
        (deformer.offset_at(frame), bones, knots, deformer.ik.as_ref().map(|ik| (ik.on_at(frame), ik.flip_at(frame))))
    };
    let mut frames = vec![0];
    frames.extend(item.offsets.keys().iter().map(|key| key.frame));
    for bone in &item.bones {
        frames.extend(bone.turns.keys().iter().chain(bone.stretches.keys()).map(|key| key.frame));
    }
    for knot in &item.spine {
        frames.extend(knot.moves.keys().iter().chain(knot.bends_into.keys()).chain(knot.bends_out.keys()).map(|key| key.frame));
    }
    if let Some(ik) = &item.ik {
        frames.extend(ik.ons.keys().iter().chain(ik.flips.keys()).map(|key| key.frame).chain(ik.goals.keys().iter().map(|key| key.frame)));
    }
    rest.is_none_or(|(rest, at)| frames.iter().any(|frame| pose(item, *frame) != pose(rest, at)))
}

/// The layers with drawings that hang from a peg.
fn drawn(shot: &Shot, peg: PegId) -> Vec<&Layer> {
    shot.layers.iter().map(|layer| &**layer).filter(|layer| layer.parent == Some(peg) && !layer.drawings.is_empty()).collect()
}

/// What a layer shows over the frames of its shot, by the names of its drawings: each from a
/// frame, for so many. `None` is an empty cell; those at the end say nothing, as of a drawing
/// that was not held on when the shot was made longer.
fn shows(layer: &Layer, duration: u32) -> Vec<(u32, u32, Option<&str>)> {
    let mut listed: Vec<(u32, u32, Option<&str>)> = Vec::new();
    for frame in 0..duration {
        let shown = layer.exposure.at(frame).and_then(|id| layer.drawings.iter().find(|entry| entry.id == id)).map(|entry| entry.name.as_str());
        match listed.last_mut() {
            Some((_, len, last)) if *last == shown => *len += 1,
            _ => listed.push((frame, 1, shown)),
        }
    }
    if listed.last().is_some_and(|(_, _, shown)| shown.is_none()) {
        listed.pop();
    }
    listed
}

/// The name of the drawing with nothing on it, that a part is hidden with.
fn is_blank(name: Option<&str>) -> bool {
    name.is_some_and(|name| name.trim().eq_ignore_ascii_case("empty"))
}

/// Whether a layer is hidden all through, where it is not at its rest: as a face is in a shot
/// from behind.
fn hidden(shown: &[(u32, u32, Option<&str>)], rest: Option<&Layer>, at: u32) -> bool {
    let at_rest = rest.and_then(|rest| rest.drawing_at(at)).map(|entry| entry.name.as_str());
    matches!(shown, [(_, _, name)] if is_blank(*name)) && !is_blank(at_rest)
}

/// The timing of a layer with what another shows put over it, by the drawings' names; and the
/// names it has no drawing of, where it goes on showing what it does. Without one it has, none.
fn retimed(own: &Layer, shown: &[(u32, u32, Option<&str>)], by: u32) -> (Option<Exposure>, Vec<String>) {
    let (mut exposure, mut any, mut lacks) = (own.exposure.clone(), false, Vec::new());
    for &(start, len, name) in shown {
        let drawing: Option<DrawingId> = match name {
            Some(name) => match own.drawings.iter().find(|entry| entry.name == name || is_blank(Some(name)) && is_blank(Some(&entry.name))) {
                Some(entry) => Some(entry.id),
                None => {
                    if !lacks.iter().any(|lacked| lacked == name) {
                        lacks.push(name.to_string());
                    }
                    continue;
                }
            },
            None => None,
        };
        any |= drawing.is_some();
        exposure.set(start.saturating_add(by), len, drawing);
    }
    (any.then_some(exposure), lacks)
}

/// How a peg of the rig's is named among what its top keeps of matches made by hand, apart
/// from those of templates, which go by nodes' names: no name has a `/`.
const KEPT: &str = "animation/";

impl Peg {
    /// Of a rig whose top this peg is: the pegs matched by hand to another character's, as
    /// [`RelativeOptions::map`] has them, kept from one animation to the next.
    pub fn taken_from(&self) -> BTreeMap<String, String> {
        self.matches.iter().filter_map(|(name, from)| Some((name.strip_prefix(KEPT)?.to_string(), from.clone()))).collect()
    }

    /// Keep those, in place of any that were, beside the matches of templates.
    pub fn keep_taken_from(&mut self, map: &BTreeMap<String, String>) {
        self.matches.retain(|name, _| !name.starts_with(KEPT));
        self.matches.extend(map.iter().map(|(name, from)| (format!("{KEPT}{name}"), from.clone())));
    }
}

impl Shot {
    /// Whether the shot can be the rest of another, as its name says: `RIG`, `Dot rest`.
    fn says_rest(&self) -> bool {
        self.name.split(|letter: char| !letter.is_alphanumeric()).any(|word| ["rig", "rest"].contains(&word.to_lowercase().as_str()))
    }

    /// The top of the character in the shot: of the pegs with none above, the one that carries
    /// the most, and not the camera.
    pub fn character_top(&self) -> Option<&Peg> {
        let tops = self.pegs.iter().filter(|peg| peg.parent.is_none() && Some(peg.id) != self.camera.parent);
        // Of two that carry as many, the first.
        tops.rev().max_by_key(|peg| under(self, Some(peg.id)).len()).map(|peg| &**peg)
    }

    /// Whether anything at or under a peg moves over the shot: a shot where it does can't
    /// say how the rig rests.
    pub fn is_moving(&self, root: PegId) -> bool {
        let pegs = under(self, Some(root));
        let within: HashSet<PegId> = pegs.iter().map(|peg| peg.id).collect();
        let moved = |peg: &&Peg| {
            let keys = &peg.animation;
            moves(&keys.position) || moves(&keys.rotation) || moves(&keys.scale) || moves(&keys.skew) || moves(&keys.depth) || moves(&keys.tilt)
        };
        let bent = |deformer: &&Arc<Deformer>| {
            moves(&deformer.offsets)
                || deformer.bones.iter().any(|bone| moves(&bone.turns) || moves(&bone.stretches))
                || deformer.spine.iter().any(|knot| moves(&knot.moves) || moves(&knot.bends_into) || moves(&knot.bends_out))
                || deformer.ik.as_ref().is_some_and(|ik| moves(&ik.ons) || moves(&ik.goals) || moves(&ik.flips))
        };
        pegs.iter().any(moved)
            || self.deformers.iter().filter(|deformer| self.home_of(deformer.id).is_some_and(|home| within.contains(&home))).any(|deformer| bent(&deformer))
    }
}

impl Project {
    /// The shot that says how the character of `shot` rests, as far as can be told: its
    /// character's rig; else one by its name, which has the peg `top` too.
    pub fn rest_of(&self, shot: ShotId, top: &str) -> Option<&Shot> {
        let rig = self.character_of(shot).and_then(|character| self.shot(character.rig));
        let has = |shot: &Shot| shot.pegs.iter().any(|peg| peg.name == top);
        rig.filter(|rig| has(rig)).or_else(|| self.shots.iter().map(|shot| &**shot).find(|other| other.says_rest() && has(other)))
    }

    /// The matches by hand of the rig under the peg `top` of `shot`: those kept with it, or
    /// with the same rig in another shot, as it was duplicated from or beside.
    pub fn taken_from(&self, shot: ShotId, top: PegId) -> BTreeMap<String, String> {
        let Some(own) = self.shot(shot).and_then(|shot| shot.peg(top)) else { return BTreeMap::new() };
        let kept = own.taken_from();
        if !kept.is_empty() {
            return kept;
        }
        let same = self.shots.iter().rev().flat_map(|shot| &shot.pegs).filter(|peg| peg.name == own.name);
        same.map(|peg| peg.taken_from()).find(|kept| !kept.is_empty()).unwrap_or_default()
    }

    /// Put `item` onto the rig under the peg `root` of `shot`, which rests as `rest` says (see
    /// the module). With `preview` nothing is changed. The shot is made as long as the
    /// animation needs, and the rig's drawings shown to its end go on being shown. A layer that
    /// changes its drawing in the animation has the rig's, on the peg that takes from its own,
    /// show its drawings of the same names on the same frames.
    pub fn apply_relative(&mut self, shot: ShotId, root: PegId, rest: Rest, item: Performance, options: &RelativeOptions, preview: bool) -> Option<Relative> {
        let rig = self.shot(shot)?;
        rig.peg(root)?;
        let from_root = match item.root {
            Some(name) => Some(item.shot.pegs.iter().find(|peg| peg.name == name)?.id),
            None => None,
        };
        let (items, pegs) = (under(item.shot, from_root), under(rig, Some(root)));
        let pairs = Pairs::made(&items, &pegs, from_root.is_some(), &options.map);
        let measure = Measure::new(item.rest, rest, &pairs);
        let mut said = Relative::default();
        // The pegs, each in the order of the animation's, with what bends right after.
        let mut made: Vec<(PegId, Arc<Peg>)> = Vec::new();
        let mut bent: Vec<(DeformerId, Arc<Deformer>)> = Vec::new();
        for from in &items {
            let mut any = false;
            let still = item.rest.peg(&from.name).map(|peg| peg.transform_at(item.rest.frame));
            let moves = does(from, still.as_ref(), Some(from.id) == from_root);
            for (_, name, found) in pairs.listed.iter().filter(|(name, ..)| *name == from.name) {
                any = true;
                let mut listed = Carried { kind: "peg", item: from.name.clone(), rig: Some(name.clone()), found: *found, size: None, note: None, moves };
                let Some(own) = pegs.iter().find(|peg| peg.name == *name) else { continue };
                let (Some(from_rest), Some(own_rest)) = (item.rest.peg(&from.name), rest.peg(name)) else {
                    listed.found = Found::Missing;
                    listed.note = Some("it is not in the shot that says how it rests".to_string());
                    said.matches.push(listed);
                    continue;
                };
                let size = options.sizes.get(name).copied().unwrap_or_else(|| measure.of(&from.name, name));
                let (above, own_above) = (item.rest.shot.above(from_rest, item.rest.frame), rest.shot.above(own_rest, rest.frame));
                let Some(back) = own_above.inverse() else {
                    listed.found = Found::Missing;
                    listed.note = Some("at rest it has no size".to_string());
                    said.matches.push(listed);
                    continue;
                };
                listed.size = Some(size);
                let turn = |way: [f64; 2]| through(&back, through(&above, way).map(|part| part * size));
                let side = (above.determinant() * own_above.determinant()).signum();
                let (own_pose, from_pose) = (own_rest.transform_at(rest.frame), from_rest.transform_at(item.rest.frame));
                let mut peg = (*own).clone();
                carry_peg(&mut peg, &own_pose, from, &from_pose, options.frame, options.merge, side, turn, own.id == root);
                made.push((own.id, Arc::new(peg)));
                said.matches.push(listed);

                // What bends, where it hangs from this peg on both sides: the one, or the one of its name.
                let onto = bends(rig, name);
                for bend in bends(item.shot, &from.name) {
                    if *found == Found::Mapped && onto.is_empty() {
                        continue;
                    }
                    let kind = if bend.is_curve() { "curve" } else { "bones" };
                    let at_rest = item.rest.shot.deformers.iter().find(|rest| rest.name == bend.name);
                    let moves = does_bend(bend, at_rest.map(|rest| (&**rest, item.rest.frame)));
                    let mut listed = Carried { kind, item: bend.name.clone(), rig: None, found: Found::Missing, size: None, note: None, moves };
                    let only = (onto.len() == 1 && bends(item.shot, &from.name).len() == 1).then(|| onto[0]);
                    let own = onto.iter().copied().find(|own| compared(&own.name, false) == compared(&bend.name, false)).or(only);
                    let from_rest = at_rest;
                    let own_rest = own.and_then(|own| rest.shot.deformers.iter().find(|rest| rest.name == own.name));
                    if let (Some(own), Some(from_rest), Some(own_rest)) = (own, from_rest, own_rest) {
                        listed.rig = Some(own.name.clone());
                        let problem = unlike(own, bend).or_else(|| unlike(own_rest, bend)).or_else(|| unlike(from_rest, bend));
                        let ways = item.rest.way(from_rest).zip(rest.way(own_rest));
                        let (above, own_above) = (
                            item.rest.shot.world(item.rest.shot.home_of(from_rest.id), item.rest.frame),
                            rest.shot.world(rest.shot.home_of(own_rest.id), rest.frame),
                        );
                        match (problem, ways.zip(own_above.inverse())) {
                            (None, Some(((way, own_way), back))) => {
                                // From one way to the other: turned and grown alike. A leg's is
                                // not turned, or what is level under it would not be.
                                let squared = way[0] * way[0] + way[1] * way[1];
                                let size = length(own_way) / length(way);
                                let turned = if item.rest.is_of(&from.name, &LEG) {
                                    [size, 0.0]
                                } else {
                                    [(way[0] * own_way[0] + way[1] * own_way[1]) / squared, (way[0] * own_way[1] - way[1] * own_way[0]) / squared]
                                };
                                let turn = |part: [f64; 2]| {
                                    let [x, y] = through(&above, part);
                                    through(&back, [turned[0] * x - turned[1] * y, turned[1] * x + turned[0] * y])
                                };
                                let side = (above.determinant() * own_above.determinant()).signum();
                                let mut posed = own.clone();
                                carry_bend(&mut posed, (own_rest, rest.frame), bend, (from_rest, item.rest.frame), options.frame, options.merge, side, turn);
                                bent.push((own.id, Arc::new(posed)));
                                (listed.found, listed.size) = (*found, Some(size));
                            }
                            (problem, _) => listed.note = Some(problem.unwrap_or_else(|| "at rest it has no length".to_string())),
                        }
                    } else if own.is_some() {
                        listed.note = Some("it is not in the shot that says how it rests".to_string());
                    }
                    said.matches.push(listed);
                }
            }
            if !any {
                said.matches.push(Carried { kind: "peg", item: from.name.clone(), rig: None, found: Found::Missing, size: None, note: None, moves });
                // What bends under it goes nowhere either.
                for bend in bends(item.shot, &from.name) {
                    let at_rest = item.rest.shot.deformers.iter().find(|rest| rest.name == bend.name);
                    let moves = does_bend(bend, at_rest.map(|rest| (&**rest, item.rest.frame)));
                    let kind = if bend.is_curve() { "curve" } else { "bones" };
                    said.matches.push(Carried { kind, item: bend.name.clone(), rig: None, found: Found::Missing, size: None, note: None, moves });
                }
            }
        }
        let onto: HashSet<PegId> = made.iter().map(|(id, _)| *id).collect();
        said.untouched = pegs.iter().filter(|peg| !onto.contains(&peg.id)).map(|peg| peg.name.clone()).collect();
        // Changes of drawing: from the layer on a peg to the one on the rig's, or of several
        // there to the one of its name. A drawing that is held all through is the rig's own, but
        // for the empty one, which hides the part.
        let last = options.frame.saturating_add(item.shot.duration);
        let mut timed: Vec<(LayerId, Vec<(u32, u32, Option<&str>)>)> = Vec::new();
        for from in &items {
            let layers = drawn(item.shot, from.id);
            for layer in &layers {
                let shown = shows(layer, item.shot.duration);
                let at_rest = item.rest.shot.layers.iter().find(|rest| rest.name == layer.name).map(|rest| &**rest);
                if shown.len() < 2 && !hidden(&shown, at_rest, item.rest.frame) {
                    continue;
                }
                let mut listed = Carried { kind: "drawings", item: layer.name.clone(), rig: None, found: Found::Missing, size: None, note: None, moves: true };
                let mut any = false;
                for (_, name, found) in pairs.listed.iter().filter(|(name, ..)| *name == from.name) {
                    let mut onto = pegs.iter().find(|peg| peg.name == *name).map(|peg| drawn(rig, peg.id)).unwrap_or_default();
                    // A peg that only carries others, as `EYE-P` does the `EYE2-P` that its
                    // drawing hangs from: that one, where it takes from none itself.
                    if onto.is_empty() {
                        let numbered = |peg: &Peg| {
                            let number = stem(&peg.name).strip_prefix(&stem(name)).map(str::to_string);
                            number.is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
                        };
                        let free = |peg: &Peg| !options.map.contains_key(&peg.name) && !pairs.listed.iter().any(|(_, onto, _)| *onto == peg.name);
                        let above = pegs.iter().find(|peg| peg.name == *name).map(|peg| peg.id);
                        let below = pegs.iter().filter(|peg| peg.parent == above && numbered(peg) && free(peg));
                        let mut below = below.map(|peg| drawn(rig, peg.id)).filter(|layers| !layers.is_empty());
                        if let (Some(layers), None) = (below.next(), below.next()) {
                            onto = layers;
                        }
                    }
                    let only = (onto.len() == 1 && layers.len() == 1).then(|| onto[0]);
                    let Some(own) = onto.iter().copied().find(|own| compared(&own.name, false) == compared(&layer.name, false)).or(only) else {
                        if !onto.is_empty() {
                            listed.note = Some(format!("`{name}` has several layers, none of its name"));
                        }
                        continue;
                    };
                    any = true;
                    let (exposure, lacks) = retimed(own, &shown, options.frame);
                    let lacking = (!lacks.is_empty()).then(|| format!("`{}` has no drawing {}: its own is left there", own.name, lacks.join(", ")));
                    let found = if exposure.is_some() { *found } else { Found::Missing };
                    if exposure.is_some() {
                        timed.push((own.id, shown.clone()));
                    }
                    said.matches.push(Carried { rig: Some(own.name.clone()), found, note: lacking, ..listed.clone() });
                }
                if !any {
                    said.matches.push(listed);
                }
            }
        }
        // Events, by name: those of the animation's pegs go onto the rig's.
        let (item_ids, rig_ids): (HashSet<PegId>, HashSet<PegId>) = (items.iter().map(|peg| peg.id).collect(), pegs.iter().map(|peg| peg.id).collect());
        let within = |of: Option<PegId>, ids: &HashSet<PegId>| of.is_none_or(|peg| ids.contains(&peg));
        let mut fired = Vec::new();
        for event in item.shot.events.iter().filter(|event| within(event.peg, &item_ids)) {
            let own = rig.events.iter().find(|own| within(own.peg, &rig_ids) && compared(&own.name, false) == compared(&event.name, false));
            match own {
                Some(own) => {
                    let mut changed = (**own).clone();
                    if !options.merge {
                        changed.keys.clear();
                    }
                    for key in event.shifted(options.frame).keys {
                        // What it fires with is the animation's, its defaults too.
                        let (int, float, string) = event.values(&key);
                        changed.set_key(crate::EventKey {
                            frame: key.frame,
                            int: Some(int).filter(|int| *int != own.int),
                            float: Some(float).filter(|float| *float != own.float),
                            string: Some(string.to_string()).filter(|string| *string != own.string),
                        });
                    }
                    fired.push(changed);
                }
                // One that never fires is nothing missed.
                None if event.keys.is_empty() => continue,
                None => {}
            }
            let found = if own.is_some() { Found::Matched } else { Found::Missing };
            said.matches.push(Carried {
                kind: "event",
                item: event.name.clone(),
                rig: own.map(|own| own.name.clone()),
                found,
                size: None,
                note: None,
                moves: !event.keys.is_empty(),
            });
        }
        if preview {
            return Some(said);
        }
        let rig = self.shot_mut(shot)?;
        let home: HashMap<PegId, Arc<Peg>> = made.into_iter().collect();
        for peg in &mut rig.pegs {
            if let Some(made) = home.get(&peg.id) {
                *peg = made.clone();
            }
        }
        for (id, posed) in bent {
            if let Some(own) = rig.deformers.iter_mut().find(|own| own.id == id) {
                *own = posed;
            }
        }
        for changed in fired {
            if let Some(own) = rig.events.iter_mut().find(|own| own.id == changed.id) {
                *own = Arc::new(changed);
            }
        }
        // As long as the animation: what was shown to the old end is, to the new one.
        let end = rig.duration;
        if last > end {
            rig.duration = last;
            for layer in rig.layers.iter_mut().filter(|layer| layer.parent.is_some_and(|parent| rig_ids.contains(&parent))) {
                let shown = end.checked_sub(1).and_then(|frame| layer.exposure.run_at(frame)).filter(|run| run.end() == end);
                if let Some(run) = shown {
                    Arc::make_mut(layer).exposure.set(run.start, last - run.start, Some(run.drawing));
                }
            }
        }
        // Over what is held on, so that a drawing the rig has not got leaves what it shows there.
        for (id, shown) in timed {
            if let Some(own) = rig.layers.iter_mut().find(|own| own.id == id)
                && let (Some(exposure), _) = retimed(own, &shown, options.frame)
            {
                Arc::make_mut(own).exposure = exposure;
            }
        }
        Some(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Bend, Bone, Event, EventId, EventKey, Knot, LayerId, PoolDrawing, Role};

    /// A character: a body under its top, with two arms and two legs. `size` is how large it is
    /// drawn, its arms and legs apart by it; with `flipped` the body is drawn the other way
    /// round, as a design drawn once and mirrored is.
    fn character(project: &mut Project, name: &str, size: f64, flipped: bool, names: [&str; 5]) -> ShotId {
        let mut shot = project.new_shot(name, 10);
        let mut peg = |shot: &mut Shot, name: &str, parent: Option<PegId>, pivot: [f64; 2], flip: bool| {
            let id = PegId(project.new_id());
            let scale = [if flip { -1.0 } else { 1.0 }, 1.0];
            let transform = Transform { pivot: pivot.map(|part| part * size), scale, ..Transform::default() };
            let animation = Animation::default();
            let (template, follows, inherit, matches) = (None, None, Default::default(), Default::default());
            shot.pegs.push(Arc::new(Peg { id, name: name.to_string(), parent, transform, animation, template, follows, inherit, matches }));
            id
        };
        let top = peg(&mut shot, names[0], None, [1.0, 400.0], false);
        let body = peg(&mut shot, names[1], Some(top), [0.0, 100.0], flipped);
        peg(&mut shot, names[2], Some(body), [-30.0, 10.0], false);
        peg(&mut shot, names[3], Some(body), [30.0, 10.0], false);
        let leg = peg(&mut shot, names[4], Some(top), [10.0, 110.0], false);
        // The leg's curve hangs straight down.
        let bend = DeformerId(project.new_id());
        let mut curve = Deformer::new(bend, format!("{name} leg"), [10.0 * size, 110.0 * size], Vec::new());
        curve.spine = [[10.0, 110.0], [10.0, 210.0]].map(|at| Knot::at_rest(at.map(|part| part * size))).into();
        shot.deformers.push(Arc::new(curve));
        let mut layer = project.new_layer(&format!("{name} drawing"), Role::Animation);
        (layer.parent, layer.deformer) = (Some(leg), Some(bend));
        let drawing = DeformerId(project.new_id()).0;
        layer.drawings.push(PoolDrawing { id: crate::DrawingId(drawing), name: "1".to_string(), drawing: Default::default() });
        layer.exposure.set(0, 10, Some(crate::DrawingId(drawing)));
        shot.layers.push(Arc::new(layer));
        shot.events.push(Arc::new(Event::new(EventId(project.new_id()), "step", Some(top))));
        let id = shot.id;
        project.shots.push(Arc::new(shot));
        id
    }

    const DOT: [&str; 5] = ["BODY_ALL-P", "BODY-P", "ARML-P", "ARMR-P", "LEGL-P"];
    const HUHU: [&str; 5] = ["all", "Bodys", "arm_L", "arm_R", "legL"];

    fn peg_of<'a>(project: &'a Project, shot: ShotId, name: &str) -> &'a Peg {
        project.shot(shot).unwrap().pegs.iter().find(|peg| peg.name == name).unwrap()
    }

    fn change(project: &mut Project, shot: ShotId, name: &str, change: impl FnOnce(&mut Peg)) {
        let peg = project.shot_mut(shot).unwrap().pegs.iter_mut().find(|peg| peg.name == name).unwrap();
        change(Arc::make_mut(peg));
    }

    /// Dot, mirrored in his body, as he rests and as he walks; and Huhu, twice his size.
    fn two() -> (Project, ShotId, ShotId, ShotId) {
        let mut project = Project::default();
        let rest = character(&mut project, "Dot", 1.0, true, DOT);
        let huhu = character(&mut project, "Huhu", 2.0, false, HUHU);
        let mut walk = project.shot(rest).unwrap().clone();
        walk.id = ShotId(project.new_id());
        walk.duration = 24;
        let walk_id = walk.id;
        project.shots.push(Arc::new(walk));
        (project, rest, walk_id, huhu)
    }

    fn put(project: &mut Project, [rest, walk, huhu]: [ShotId; 3], options: &RelativeOptions) -> Relative {
        let before = project.clone();
        let (item, rest) = (before.shot(walk).unwrap(), Rest { shot: before.shot(rest).unwrap(), frame: 0 });
        let performance = Performance { shot: item, rest, root: Some(DOT[0]) };
        let rig_rest = Rest { shot: before.shot(huhu).unwrap(), frame: 0 };
        project.apply_relative(huhu, peg_of(&before, huhu, HUHU[0]).id, rig_rest, performance, options, false).unwrap()
    }

    #[test]
    fn a_character_at_rest_leaves_another_at_its_own_rest() {
        let (mut project, rest, walk, huhu) = two();
        Arc::make_mut(project.shots.iter_mut().find(|shot| shot.id == walk).unwrap()).duration = 10;
        // Huhu stands turned and scaled, his leg keyed where it is.
        change(&mut project, huhu, HUHU[1], |peg| (peg.transform.rotation, peg.transform.scale) = (12.0, [0.75, 1.5]));
        change(&mut project, huhu, HUHU[4], |peg| peg.animation.position.set(0, [7.0, 8.0]));
        let posed = |project: &Project| HUHU.map(|name| peg_of(project, huhu, name).transform_at(5));
        let before = posed(&project);
        let said = put(&mut project, [rest, walk, huhu], &RelativeOptions::default());
        assert_eq!(posed(&project), before, "{said:?}");
        assert!(said.matches.iter().all(|found| found.found.applies()) && said.untouched.is_empty(), "{said:?}");
        assert_eq!(said.matches.iter().find(|found| found.rig.as_deref() == Some("Bodys")).unwrap().found, Found::Elsewhere);
    }

    #[test]
    fn what_moves_goes_the_same_way_and_as_far_as_the_rig_is_large() {
        let (mut project, rest, walk, huhu) = two();
        change(&mut project, walk, DOT[2], |peg| {
            // In a mirrored body this is to the left in the scene.
            peg.animation.position.set(0, [0.0, 0.0]);
            peg.animation.position.set(8, [10.0, 4.0]);
            peg.animation.position.key_mut(8).unwrap().bend = Some(Bend { into: [1.0, 0.0], out: [0.0, 1.0] });
            peg.animation.rotation.set(8, 30.0);
            peg.animation.scale.set(8, [2.0, 0.5]);
        });
        change(&mut project, huhu, HUHU[2], |peg| (peg.transform.position, peg.transform.rotation, peg.transform.scale) = ([5.0, 6.0], 10.0, [0.5, 1.0]));
        // Both arms, or they would be nearer to each other.
        change(&mut project, huhu, HUHU[3], |peg| peg.transform.position = [5.0, 6.0]);
        let leg = |project: &mut Project| {
            let shot = project.shot_mut(walk).unwrap();
            let curve = Arc::make_mut(&mut shot.deformers[0]);
            curve.spine[1].moves.set(0, [3.0, -4.0]);
            curve.spine[0].bends_out.set(0, [1.0, 2.0]);
        };
        leg(&mut project);
        put(&mut project, [rest, walk, huhu], &RelativeOptions { frame: 2, ..RelativeOptions::default() });
        let arm = peg_of(&project, huhu, HUHU[2]);
        let keys: Vec<_> = arm.animation.position.keys().iter().map(|key| (key.frame, key.value)).collect();
        // The frames later, twice as far, the other way across; from where Huhu's arm rests.
        assert_eq!((keys.len(), keys[0], keys[1].0), (2, (2, [5.0, 6.0]), 10));
        let near = |one: [f64; 2], other: [f64; 2]| length(less(one, other)) < 1e-6;
        let swing = keys[1].1[0] - 5.0;
        assert!(swing < 0.0 && near(less(keys[1].1, [5.0, 6.0]), [swing, -swing * 0.4]), "{keys:?}");
        assert!((swing + 10.0 * 2.0).abs() < 1e-6, "{keys:?}");
        assert!(arm.animation.position.keys()[1].bend.is_some_and(|bend| bend.into[0] < 0.0 && bend.out[1] > 0.0));
        // Turned the other way, as the mirrored body has it; scaled by as much of its own.
        assert_eq!((arm.transform_at(10).rotation, arm.transform_at(10).scale, arm.transform.pivot), (-20.0, [1.0, 0.5], [-60.0, 20.0]));
        // The curve, whose name is another, is found by the peg it hangs from.
        let shot = project.shot(huhu).unwrap();
        assert!(near(shot.deformers[0].spine[1].moves.keys()[0].value, [6.0, -8.0]), "{:?}", shot.deformers[0]);
        assert!(near(shot.deformers[0].spine[0].bends_out.keys()[0].value, [2.0, 4.0]));
        // The shot is as long as it needs, its drawing held to the end.
        let layer = shot.layers.iter().find(|layer| layer.deformer.is_some()).unwrap();
        assert_eq!((shot.duration, layer.exposure.runs().len(), layer.exposure.runs()[0].len), (26, 1, 26));
    }

    #[test]
    fn a_curve_hanging_another_way_is_turned_unless_it_is_a_leg() {
        // Rests of the same curve: one hangs down, the other twice as long, to the right.
        for (names, expected) in [(DOT, [0.0, 20.0]), (["BODY_ALL-P", "BODY-P", "ARML-P", "ARMR-P", "TAIL-P"], [20.0, 0.0])] {
            let mut project = Project::default();
            let rest = character(&mut project, "Dot", 1.0, false, names);
            let huhu = character(&mut project, "Huhu", 1.0, false, names);
            Arc::make_mut(&mut project.shot_mut(huhu).unwrap().deformers[0]).spine[1].at = [210.0, 110.0];
            let mut walk = project.shot(rest).unwrap().clone();
            walk.id = ShotId(project.new_id());
            Arc::make_mut(&mut walk.deformers[0]).spine[1].moves.set(0, [0.0, 10.0]);
            let walk_id = walk.id;
            project.shots.push(Arc::new(walk));
            let before = project.clone();
            let performance = Performance { shot: before.shot(walk_id).unwrap(), rest: Rest { shot: before.shot(rest).unwrap(), frame: 0 }, root: None };
            let rig = Rest { shot: before.shot(huhu).unwrap(), frame: 0 };
            project.apply_relative(huhu, peg_of(&before, huhu, names[0]).id, rig, performance, &RelativeOptions::default(), false).unwrap();
            let moved = project.shot(huhu).unwrap().deformers[0].spine[1].moves.keys()[0].value;
            assert!(length(less(moved, expected)) < 1e-6, "{names:?} {moved:?}");
        }
    }

    #[test]
    fn bones_turn_from_their_own_rest_and_other_counts_are_left() {
        let (mut project, rest, walk, huhu) = two();
        for (shot, angle, turn) in [(rest, 90.0, 5.0), (walk, 90.0, 25.0), (huhu, 80.0, 40.0)] {
            let deformer = Arc::make_mut(&mut project.shot_mut(shot).unwrap().deformers[0]);
            deformer.spine.clear();
            deformer.bones = vec![Bone::at_rest(angle, 50.0)];
            deformer.bones[0].turn = turn;
        }
        let mut other = project.clone();
        put(&mut project, [rest, walk, huhu], &RelativeOptions::default());
        assert_eq!(project.shot(huhu).unwrap().deformers[0].bones[0].turn, 60.0);
        Arc::make_mut(&mut other.shot_mut(huhu).unwrap().deformers[0]).bones.push(Bone::at_rest(0.0, 20.0));
        let said = put(&mut other, [rest, walk, huhu], &RelativeOptions::default());
        let bones = said.matches.iter().find(|found| found.kind == "bones").unwrap();
        assert!(!bones.found.applies() && bones.note.as_deref().unwrap().contains("bones differ"), "{bones:?}");
        assert_eq!(other.shot(huhu).unwrap().deformers[0].bones[0].turn, 40.0);
    }

    #[test]
    fn pegs_are_matched_by_hand_sized_by_hand_and_events_fire() {
        let (mut project, rest, walk, huhu) = two();
        change(&mut project, walk, DOT[2], |peg| peg.animation.position.set(0, [10.0, 0.0]));
        {
            let event = Arc::make_mut(&mut project.shot_mut(walk).unwrap().events[0]);
            event.int = 3;
            event.keys = vec![EventKey::at(11)];
            Arc::make_mut(&mut project.shot_mut(huhu).unwrap().events[0]).keys = vec![EventKey::at(1)];
        }
        // Both arms take from the left one, the body from none.
        let map = [(HUHU[3].to_string(), DOT[2].to_string()), (HUHU[1].to_string(), String::new())].into();
        let options = RelativeOptions { map, sizes: [(HUHU[2].to_string(), 5.0)].into(), ..RelativeOptions::default() };
        let merged = RelativeOptions { merge: true, ..options.clone() };
        let said = put(&mut project, [rest, walk, huhu], &options);
        let first = |project: &Project, name: &str| peg_of(project, huhu, name).animation.position.keys()[0].value[0];
        assert_eq!(first(&project, HUHU[2]), -50.0);
        assert!(first(&project, HUHU[3]) < 0.0 && said.untouched == [HUHU[1]], "{said:?}");
        let keys = |project: &Project| project.shot(huhu).unwrap().events[0].keys.clone();
        assert_eq!(keys(&project), [EventKey { int: Some(3), ..EventKey::at(11) }]);
        // Merged, what is there stays.
        put(&mut project, [rest, walk, huhu], &RelativeOptions { frame: 4, ..merged });
        assert_eq!(keys(&project).iter().map(|key| key.frame).collect::<Vec<_>>(), [11, 15]);
        let layer: Vec<LayerId> = project.shot(huhu).unwrap().layers.iter().map(|layer| layer.id).collect();
        assert_eq!(layer.len(), 1, "nothing is made");
    }

    #[test]
    fn matches_by_hand_are_kept_with_the_rig_beside_those_of_templates_and_found_in_its_other_shots() {
        let (mut project, rest, walk, huhu) = two();
        let top = peg_of(&project, huhu, HUHU[0]).id;
        let map: BTreeMap<_, _> = [("wing".to_string(), "ARM-P".to_string())].into();
        change(&mut project, huhu, HUHU[0], |peg| {
            peg.matches.insert("legL".to_string(), "limb".to_string());
            peg.keep_taken_from(&[("old".to_string(), "gone".to_string())].into());
            peg.keep_taken_from(&map);
        });
        let peg = peg_of(&project, huhu, HUHU[0]);
        assert_eq!((peg.taken_from(), peg.matches.len(), peg.matches["legL"].as_str()), (map.clone(), 2, "limb"));
        // A shot beside it, with the same rig and no matches of its own, has them too.
        let mut other = project.shot(huhu).unwrap().clone();
        other.id = ShotId(project.new_id());
        Arc::make_mut(other.pegs.iter_mut().find(|peg| peg.id == top).unwrap()).keep_taken_from(&BTreeMap::new());
        let other_id = other.id;
        project.shots.push(Arc::new(other));
        assert_eq!((project.taken_from(other_id, top), project.taken_from(huhu, top)), (map.clone(), map));
        // One to a peg this animation has not got is another character's: by name then.
        let stale = [(HUHU[2].to_string(), "CHICO_ARM".to_string())].into();
        let said = put(&mut project, [rest, walk, huhu], &RelativeOptions { map: stale, ..RelativeOptions::default() });
        assert!(said.matches.iter().any(|found| found.rig.as_deref() == Some(HUHU[2])), "{said:?}");
    }

    #[test]
    fn the_rest_and_the_top_of_a_character_are_told_where_they_can_be() {
        let (mut project, rest, walk, huhu) = two();
        assert!(project.rest_of(walk, DOT[0]).is_none(), "no shot says it is a rest");
        project.shot_mut(rest).unwrap().name = "Dot RIG".to_string();
        assert_eq!(project.rest_of(walk, DOT[0]).map(|shot| shot.id), Some(rest));
        assert!(project.rest_of(huhu, HUHU[0]).is_none(), "another's rest is not its own");
        assert_eq!(project.shot(walk).unwrap().character_top().map(|peg| peg.name.as_str()), Some(DOT[0]));
        project.shot_mut(rest).unwrap().name = "Bright forest".to_string();
        assert!(project.rest_of(walk, DOT[0]).is_none());
    }

    #[test]
    fn what_does_not_move_is_said_to() {
        let (mut project, rest, walk, huhu) = two();
        change(&mut project, walk, DOT[2], |peg| peg.animation.rotation.set(3, 20.0));
        change(&mut project, walk, DOT[0], |peg| peg.transform.position = [30.0, 0.0]);
        Arc::make_mut(&mut project.shot_mut(walk).unwrap().deformers[0]).spine[1].moves.set(3, [0.0, 5.0]);
        let said = put(&mut project, [rest, walk, huhu], &RelativeOptions::default());
        let moves: Vec<&str> = said.matches.iter().filter(|found| found.moves).map(|found| found.item.as_str()).collect();
        assert_eq!(moves, ["Dot leg", "ARML-P"], "{said:?}");
    }

    #[test]
    fn where_a_shots_character_stands_is_no_move() {
        let (mut project, rest, walk, huhu) = two();
        change(&mut project, walk, DOT[0], |peg| peg.transform.position = [300.0, 0.0]);
        put(&mut project, [rest, walk, huhu], &RelativeOptions::default());
        assert_eq!(peg_of(&project, huhu, HUHU[0]).transform.position, [0.0, 0.0]);
    }

    #[test]
    fn changes_of_drawing_go_by_the_drawings_names_and_what_the_rig_lacks_is_left() {
        let (mut project, rest, walk, huhu) = two();
        // A layer's drawings by name, and its timing by theirs: an empty name is an empty cell.
        let draw = |project: &mut Project, shot: ShotId, names: &[&str], runs: &[(u32, u32, &str)]| {
            let drawings: Vec<PoolDrawing> =
                names.iter().map(|name| PoolDrawing { id: DrawingId(project.new_id()), name: name.to_string(), drawing: Default::default() }).collect();
            let layer = Arc::make_mut(&mut project.shot_mut(shot).unwrap().layers[0]);
            layer.exposure = Exposure::default();
            for (start, len, name) in runs {
                layer.exposure.set(*start, *len, drawings.iter().find(|entry| entry.name == *name).map(|entry| entry.id));
            }
            layer.drawings = drawings;
        };
        let shown = |project: &Project| {
            let layer = &project.shot(huhu).unwrap().layers[0];
            let runs = shows(layer, project.shot(huhu).unwrap().duration).into_iter();
            runs.map(|(start, len, name)| (start, len, name.unwrap_or("").to_string())).collect::<Vec<_>>()
        };
        let is = |runs: &[(u32, u32, &str)]| runs.iter().map(|(start, len, name)| (*start, *len, name.to_string())).collect::<Vec<_>>();
        let drawings = |said: &Relative| said.matches.iter().find(|found| found.kind == "drawings").cloned();
        let shots = [rest, walk, huhu];

        // Held all through, the drawing is the rig's own, whatever the other's is.
        draw(&mut project, walk, &["1", "2"], &[(0, 24, "2")]);
        draw(&mut project, huhu, &["4", "2", "1", "rest"], &[(0, 10, "rest")]);
        let mut held = project.clone();
        assert!(drawings(&put(&mut held, shots, &RelativeOptions::default())).is_none());
        assert_eq!(shown(&held), is(&[(0, 24, "rest")]));

        // It blinks: the 3 that the rig has not got leaves what it shows, held on to the new
        // end too, and what is past the shot's end is not looked at.
        draw(&mut project, walk, &["1", "2", "3", "4"], &[(0, 2, "1"), (2, 2, "2"), (4, 9, "3"), (13, 3, "4"), (18, 40, "1")]);
        let pool = project.shot(huhu).unwrap().layers[0].drawings.clone();
        let mut blinks = project.clone();
        let said = drawings(&put(&mut blinks, shots, &RelativeOptions::default())).unwrap();
        assert_eq!((said.rig.as_deref(), said.found, said.moves), (Some("Huhu drawing"), Found::Matched, true));
        assert!(said.note.unwrap().contains("no drawing 3"));
        assert_eq!(shown(&blinks), is(&[(0, 2, "1"), (2, 2, "2"), (4, 9, "rest"), (13, 3, "4"), (16, 2, ""), (18, 6, "1")]));
        assert_eq!(blinks.shot(huhu).unwrap().layers[0].drawings, pool, "the drawings are the rig's");
        // From another frame, what is before it stays.
        let mut later = project.clone();
        put(&mut later, shots, &RelativeOptions { frame: 5, ..RelativeOptions::default() });
        assert_eq!(shown(&later)[..2], is(&[(0, 5, "rest"), (5, 2, "1")]));

        // Hidden all through, where at rest it is not: the rig's is too, if it has an empty one.
        let mut behind = project.clone();
        draw(&mut behind, walk, &["1", "empty"], &[(0, 24, "empty")]);
        let mut lacks = behind.clone();
        assert!(!drawings(&put(&mut lacks, shots, &RelativeOptions::default())).unwrap().found.applies());
        assert_eq!(shown(&lacks), is(&[(0, 24, "rest")]));
        draw(&mut behind, huhu, &["1", "Empty"], &[(0, 10, "1")]);
        let mut both = behind.clone();
        put(&mut both, shots, &RelativeOptions::default());
        assert_eq!(shown(&both), is(&[(0, 24, "Empty")]));
        // On a peg of the same name and a number, under the one that takes: found there.
        let mut below = behind.clone();
        let (number, leg) = (PegId(below.new_id()), peg_of(&below, huhu, HUHU[4]).clone());
        let shot = below.shot_mut(huhu).unwrap();
        shot.pegs.push(Arc::new(Peg { id: number, name: format!("{}2-P", leg.name), parent: Some(leg.id), ..leg }));
        Arc::make_mut(&mut shot.layers[0]).parent = Some(number);
        put(&mut below, shots, &RelativeOptions::default());
        assert_eq!(shown(&below), is(&[(0, 24, "Empty")]));
        // Hidden at rest as well, it says nothing.
        draw(&mut behind, rest, &["empty"], &[(0, 10, "empty")]);
        assert!(drawings(&put(&mut behind, shots, &RelativeOptions::default())).is_none());

        // None of the names there, or the peg left by hand: said, and nothing is changed.
        let mut left = project.clone();
        let map = [(HUHU[4].to_string(), String::new())].into();
        assert!(!drawings(&put(&mut left, shots, &RelativeOptions { map, ..RelativeOptions::default() })).unwrap().found.applies());
        draw(&mut project, huhu, &["rest"], &[(0, 10, "rest")]);
        assert!(!drawings(&put(&mut project, shots, &RelativeOptions::default())).unwrap().found.applies());
        assert_eq!((shown(&left), shown(&project)), (is(&[(0, 24, "rest")]), is(&[(0, 24, "rest")])));
    }

    #[test]
    fn names_are_matched_as_characters_have_them() {
        assert!(stem("BODY_ALL-P") == stem("BODY-ALL-P") && stem("ARML-P") == stem("arm_L") && stem("P") == "p");
        assert!(loose("SHOLDERS-P") == loose("SHOLDER-P") && stem("SHOLDERS-P") != stem("SHOLDER-P"));
        assert_eq!((twins("arml"), twins("lwing")), (vec!["armr".to_string()], vec!["rwing".to_string()]));
    }
}
