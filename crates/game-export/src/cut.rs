//! Cutters (ISKRA-RUNTIME §3.4): a cut the game does not make as it plays, baked into the
//! drawings it cuts.
//!
//! A Cutter keeps what comes into its picture port where its matte is not, or with `inverted`
//! only where it is. Where both are drawings of the character, the cut is baked into each
//! drawing of each layer the picture is drawn from, against the matte as an animation has it on
//! its first frame: the drawing the matte layer shows then, placed against the cut layer as
//! the game's bones place them. The rig shot's is the bake of the drawings themselves; an
//! animation that places the matte otherwise on its first frame has drawings baked for it,
//! which it shows ([`variant`]). That is exact where the cut stays as it starts; [`changes`]
//! says where an animation moves it after. A cutter whose matte is not the character's is left
//! out, and said.

use std::collections::BTreeSet;

use iskra_game_format::{Clip, ClipKey, Timeline};
use iskra_model::{Affine, EffectId, Layer, LayerId, MATTE, PICTURE, Shot, Source};

use crate::Problem;

/// The kind id of a Cutter node.
const CUTTER: &str = "cutter";

/// Less than this, in pixels, a matte is not said to have moved.
const STILL: f64 = 0.5;

/// A cutter of the character, as the rig shot has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// The cutter's name: another shot's cutter is matched to it by name.
    pub name: String,
    pub cutter: EffectId,
    /// The character's layers its picture is drawn from, each of which it cuts.
    pub cut: Vec<LayerId>,
    /// The layers its matte is drawn from, all the character's: the matte is them all as one.
    pub mattes: Vec<LayerId>,
    /// Keep what is under the matte, and cut the rest away.
    pub inverted: bool,
    /// Each cut layer against each matte on the rig shot's first frame, by their names: what
    /// the drawings are baked with.
    pub pairs: Vec<Pair>,
    /// The animations that start with it placed otherwise, each with its own bake.
    pub placings: Vec<Placing>,
}

/// A cut layer and a matte layer, as a bake has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub cut: String,
    pub matte: String,
    /// From the cut layer's space to the matte layer's.
    pub relation: Affine,
    /// The drawing the matte shows, by its name; `None` for none.
    pub drawing: Option<String>,
}

/// An animation's own bake of a cut: its pairs on its first frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Placing {
    pub shot: String,
    pub pairs: Vec<Pair>,
}

impl Cut {
    /// The pairs the animation of the shot called `shot` is baked with.
    pub fn pairs_for(&self, shot: &str) -> &[Pair] {
        self.placings.iter().find(|placing| placing.shot == shot).map_or(&self.pairs, |placing| &placing.pairs)
    }
}

/// The name of the attachment of the drawing called `drawing` baked for the animation `shot`.
pub fn variant(drawing: &str, shot: &str) -> String {
    format!("{drawing}@{shot}")
}

/// The animations that have their own bake of `layer`'s drawings, by name, each once.
pub(crate) fn variants(cuts: &[Cut], layer: LayerId) -> Vec<&str> {
    let mut shots: Vec<&str> =
        cuts.iter().filter(|cut| cut.cut.contains(&layer)).flat_map(|cut| cut.placings.iter().map(|placing| placing.shot.as_str())).collect();
    shots.sort_unstable();
    shots.dedup();
    shots
}

/// The layers that the picture of `source` is drawn from: a layer's own, those that go into a
/// composite, and through an effect those of what goes into its picture port.
fn drawn_from(shot: &Shot, source: Source, found: &mut BTreeSet<LayerId>, deep: u32) {
    // A graph has no loops; the limit only keeps bad data from going round one.
    if deep > 256 {
        return;
    }
    match source {
        Source::Layer(id) | Source::Art(id, _) => {
            found.insert(id);
        }
        Source::Composite(id) => {
            for input in shot.composite(id).into_iter().flat_map(|composite| composite.inputs.clone()) {
                drawn_from(shot, input, found, deep + 1);
            }
        }
        Source::Effect(id) => {
            if let Some(input) = shot.effect(id).and_then(|effect| effect.inputs.get(PICTURE).copied()) {
                drawn_from(shot, input, found, deep + 1);
            }
        }
        Source::Control(_) => {}
    }
}

/// The character's layers among those an effect's picture port is drawn from.
pub(crate) fn of_character(shot: &Shot, effect: &iskra_model::Effect, layers: &[&Layer]) -> Vec<LayerId> {
    let mut found = BTreeSet::new();
    if let Some(input) = effect.inputs.get(PICTURE) {
        drawn_from(shot, *input, &mut found, 0);
    }
    layers.iter().map(|layer| layer.id).filter(|id| found.contains(id)).collect()
}

pub(crate) fn is_cutter(effect: &iskra_model::Effect) -> bool {
    effect.kind == CUTTER
}

/// A layer's world on `frame` as the game's bones make it: each peg's own values, taking what
/// its `inherit` says of its parent's, and none of the deformers it follows. The export leaves
/// a curve out, and a peg that follows one stands where its own values put it; a chain is
/// bent at run time, which a baked cut cannot follow anyway.
fn game_world(shot: &Shot, layer: &Layer, frame: u32) -> Affine {
    let pegs: Vec<&iskra_model::Peg> = shot.ancestors(layer.parent).collect();
    // Down from the top, as `Shot::world` goes: what is above a peg is the world above its
    // parent, then the parent's own transform, which the peg may leave out of.
    let mut parent = (Affine::IDENTITY, Affine::IDENTITY);
    for peg in pegs.into_iter().rev() {
        let pose = peg.transform_at(frame);
        let anchor = [pose.position[0] + pose.pivot[0], pose.position[1] + pose.pivot[1]];
        let above = parent.0.mul(&peg.inherit.apply(parent.1, anchor));
        parent = (above, pose.matrix());
    }
    parent.0.mul(&parent.1)
}

/// From `cut`'s space to `matte`'s on `frame`, as the game places them.
fn relation(shot: &Shot, cut: &Layer, matte: &Layer, frame: u32) -> Option<Affine> {
    Some(game_world(shot, matte, frame).inverse()?.mul(&game_world(shot, cut, frame)))
}

/// The drawing a layer shows on `frame`, by its name.
fn shows(shot: &Shot, layer: &Layer, frame: u32) -> Option<String> {
    shot.exposed(layer, frame).and_then(|day| layer.drawing(day)).map(|drawing| drawing.name.clone())
}

fn layer_named<'a>(shot: &'a Shot, name: &str) -> Option<&'a Layer> {
    shot.layers.iter().find(|layer| layer.name == name).map(|layer| &**layer)
}

fn names(shot: &Shot, ids: &[LayerId]) -> String {
    names_of(ids.iter().filter_map(|id| shot.layer(*id)).map(|layer| layer.name.as_str()))
}

/// Names, each once, in their order, joined.
fn names_of<'a>(all: impl Iterator<Item = &'a str>) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for name in all {
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen.join(", ")
}

/// The cut layers of `pairs`, by name, each once.
pub(crate) fn names_in(pairs: &[Pair]) -> String {
    names_of(pairs.iter().map(|pair| pair.cut.as_str()))
}

/// `pairs` as `shot` has them on `frame`, its layers found by name; `None` if one is not there.
fn pairs_at(shot: &Shot, pairs: &[Pair], frame: u32) -> Option<Vec<Pair>> {
    pairs
        .iter()
        .map(|pair| {
            let (cut, matte) = (layer_named(shot, &pair.cut)?, layer_named(shot, &pair.matte)?);
            Some(Pair { relation: relation(shot, cut, matte, frame)?, drawing: shows(shot, matte, frame), ..pair.clone() })
        })
        .collect()
}

/// The cutters of `shot` that cut the character's `layers`, of the character called `name`,
/// and what is said of those that cannot be baked or are baked near.
pub(crate) fn cuts(shot: &Shot, layers: &[&Layer], name: &str) -> (Vec<Cut>, Vec<Problem>) {
    let (mut cuts, mut said) = (Vec::new(), Vec::new());
    let ours = |id: &LayerId| layers.iter().any(|layer| layer.id == *id);
    // Switched off, a cutter lets its picture through: there is nothing to bake.
    for effect in shot.effects.iter().filter(|effect| is_cutter(effect) && effect.enabled) {
        let cut = of_character(shot, effect, layers);
        if cut.is_empty() {
            continue;
        }
        // With no matte wired there is nothing to cut by, in Iskra as in the game.
        let Some(matte) = effect.inputs.get(MATTE) else { continue };
        let mut found = BTreeSet::new();
        drawn_from(shot, *matte, &mut found, 0);
        let mattes: Vec<LayerId> = found.into_iter().collect();
        let outside: Vec<LayerId> = mattes.iter().copied().filter(|id| !ours(id)).collect();
        if !outside.is_empty() || mattes.is_empty() {
            let by = if outside.is_empty() { "nothing drawn".to_string() } else { format!("{}, which is not in {name}", names(shot, &outside)) };
            let message = format!("{} cuts {} by {by}: left out, the game draws {} whole", effect.name, names(shot, &cut), names(shot, &cut));
            said.push(Problem::warning(shot.id, Some(effect.id.0), message));
            continue;
        }
        if effect.number("grow", 0) != 0.0 || effect.number("blur", 0) != 0.0 {
            let message = format!("{} has an Alpha Size or an Alpha Blur: left out, the game's cut is hard", effect.name);
            said.push(Problem::warning(shot.id, Some(effect.id.0), message));
        }
        let mut pairs = Vec::new();
        for (cut, matte) in cut.iter().flat_map(|cut| mattes.iter().map(move |matte| (*cut, *matte))) {
            let (Some(cut), Some(matte)) = (shot.layer(cut), shot.layer(matte)) else { continue };
            let Some(relation) = relation(shot, cut, matte, 0) else { continue };
            pairs.push(Pair { cut: cut.name.clone(), matte: matte.name.clone(), relation, drawing: shows(shot, matte, 0) });
        }
        let inverted = effect.switch("inverted", 0);
        cuts.push(Cut { name: effect.name.clone(), cutter: effect.id, cut, mattes, inverted, pairs, placings: Vec::new() });
    }
    (cuts, said)
}

/// How far, in the matte's pixels, a drawing of `cut` of `bounds` (its pixels) lies from where
/// `baked` has it against `matte`, when `now` places it: the most any of its corners is moved.
fn moved(cut: &Layer, matte: &Layer, bounds: iskra_model::Rect, baked: &Affine, now: &Affine) -> f64 {
    let corners = [(bounds.x0, bounds.y0), (bounds.x1, bounds.y0), (bounds.x0, bounds.y1), (bounds.x1, bounds.y1)];
    let unit = |(x, y): (i32, i32)| iskra_model::Point::new(f64::from(x) / cut.density, f64::from(y) / cut.density);
    let apart = |corner| {
        let (was, is) = (baked.apply(unit(corner)), now.apply(unit(corner)));
        (was.x - is.x).hypot(was.y - is.y) * matte.density
    };
    corners.into_iter().map(apart).fold(0.0, f64::max)
}

/// How far `now` is from `baked` in `shot`, the most of any pair and any drawing of its cut
/// layer, in pixels; and whether a matte shows another drawing.
fn apart(shot: &Shot, baked: &[Pair], now: &[Pair]) -> (f64, Option<String>) {
    let mut most = 0.0f64;
    for (was, is) in baked.iter().zip(now) {
        if was.drawing != is.drawing {
            return (most, Some(was.matte.clone()));
        }
        let (Some(cut), Some(matte)) = (layer_named(shot, &was.cut), layer_named(shot, &was.matte)) else { continue };
        for pool in &cut.drawings {
            most = most.max(moved(cut, matte, pool.drawing.bounds(), &was.relation, &is.relation));
        }
    }
    (most, None)
}

/// The rig's cuts given the placings of the board's `shots` but `rig`, the rig shot (the
/// board's first, or a shared character's own): each whose first frame has a cut otherwise than
/// the rig shot's has its own bake.
pub(crate) fn place(rig: &Shot, shots: &[&Shot], cuts: &mut [Cut]) {
    for shot in shots.iter().filter(|shot| shot.id != rig.id) {
        for cut in cuts.iter_mut() {
            let Some(now) = pairs_at(shot, &cut.pairs, 0) else { continue };
            let (most, drawn) = apart(shot, &cut.pairs, &now);
            if most >= STILL || drawn.is_some() {
                cut.placings.push(Placing { shot: shot.name.clone(), pairs: now });
            }
        }
    }
}

/// What `shot` has of the rig's cuts that the bake does not: a cutter it does not have, and
/// after its first frame, which its bake is of, the frames on which a cut is set otherwise or
/// its matte shows another drawing, and how far a matte moves against what it cuts. One
/// problem a cut at most, on the first frame of it.
pub(crate) fn changes(shot: &Shot, cuts: &[Cut]) -> Vec<Problem> {
    let mut said = Vec::new();
    for cut in cuts {
        let Some(effect) = shot.effects.iter().find(|effect| is_cutter(effect) && effect.name == cut.name) else {
            let message = format!("{}, a cutter of the rig, is not here: the game cuts {} as the rig does", cut.name, names_in(&cut.pairs));
            said.push(Problem::warning(shot.id, None, message));
            continue;
        };
        let baked = cut.pairs_for(&shot.name);
        // The first frame each way, and how far the matte goes from where the bake has it.
        let (mut set, mut drawn, mut largest, mut from) = (None, None, 0.0f64, None);
        for frame in 0..shot.duration.max(1) {
            if set.is_none() && (!effect.enabled || effect.switch("inverted", frame) != cut.inverted) {
                set = Some(frame);
            }
            let Some(now) = pairs_at(shot, baked, frame) else { continue };
            let (most, other) = apart(shot, baked, &now);
            if drawn.is_none()
                && let Some(matte) = other
            {
                drawn = Some((frame, matte));
            }
            largest = largest.max(most);
            if most >= STILL && from.is_none() {
                from = Some(frame);
            }
        }
        let mut why = Vec::new();
        let mut first = u32::MAX;
        if let Some(frame) = set {
            why.push(format!("{} is set otherwise", cut.name));
            first = first.min(frame);
        }
        if let Some((frame, matte)) = drawn {
            why.push(format!("{matte} shows another drawing"));
            first = first.min(frame);
        }
        if let Some(frame) = from {
            let mattes = names_of(baked.iter().map(|pair| pair.matte.as_str()));
            why.push(format!("{mattes} moves against it by up to {:.0} px", largest.ceil()));
            first = first.min(frame);
        }
        if !why.is_empty() {
            let message = format!(
                "{} is baked into {}'s drawings as the first frame cuts them; then {}: the game's cut does not follow",
                cut.name,
                names_in(baked),
                why.join(", and "),
            );
            said.push(Problem::warning(shot.id, Some(effect.id.0), message).on(first));
        }
    }
    said
}

/// What is said of the rig's baked cuts that the runtime moves otherwise than the bake: a cut
/// or matte layer bent by a deformer the package has (`exported`), or carried along one that
/// the other is not. The bake is of them unbent; `--cuts clip` follows them.
pub(crate) fn bent_cuts(shot: &Shot, cuts: &[Cut], exported: &[iskra_model::DeformerId]) -> Vec<Problem> {
    let ours = |id: Option<iskra_model::DeformerId>| id.filter(|id| exported.contains(id));
    let bent = |layer: &Layer| ours(layer.deformer).or_else(|| ours(shot.bending(layer)));
    // The deformers the pegs above a layer follow, nearest first.
    let carried = |layer: &Layer| -> Vec<iskra_model::DeformerId> {
        shot.ancestors(layer.parent).filter_map(|peg| ours(peg.follows.map(|follow| follow.deformer))).collect()
    };
    let name = |id: iskra_model::DeformerId| shot.deformer(id).map_or(String::new(), |deformer| deformer.name.clone());
    let mut said = Vec::new();
    for cut in cuts {
        let why = cut.pairs.iter().find_map(|pair| {
            let (cutting, matte) = (layer_named(shot, &pair.cut)?, layer_named(shot, &pair.matte)?);
            if let Some((layer, by)) = [cutting, matte].into_iter().find_map(|layer| Some((layer, bent(layer)?))) {
                return Some(format!("{} is bent by {}", layer.name, name(by)));
            }
            let (one, other) = (carried(cutting), carried(matte));
            let apart = one.iter().chain(&other).find(|id| one.contains(id) != other.contains(id))?;
            Some(format!(
                "{} goes with {} and {} does not",
                if one.contains(apart) { &pair.cut } else { &pair.matte },
                name(*apart),
                if one.contains(apart) { &pair.matte } else { &pair.cut }
            ))
        });
        if let Some(why) = why {
            let message = format!(
                "{} is baked into {}'s drawings unbent, and {why} as the game plays: the cut does not follow it; --cuts clip does",
                cut.name,
                names_in(&cut.pairs)
            );
            said.push(Problem::warning(shot.id, Some(cut.cutter.0), message));
        }
    }
    said
}

/// The rig's cuts as the package's cutters (§3.4 b), the slots they cut and cut by, made of
/// `shot`, the rig shot; and what is said of those left out: a layer of a matte that is not a
/// slot (not drawn), whose drawings the runtime has not.
pub(crate) fn clips(shot: &Shot, rig: &crate::Rig) -> (Vec<Clip>, Vec<Problem>) {
    let (mut clips, mut said) = (Vec::new(), Vec::new());
    let slot = |id: &LayerId| rig.layers.iter().position(|layer| layer == id).map(|at| at as u32);
    for cut in &rig.cuts {
        let unslotted: Vec<LayerId> = cut.mattes.iter().copied().filter(|id| slot(id).is_none()).collect();
        if !unslotted.is_empty() {
            let message = format!(
                "{} cuts by {}, which the game does not draw: left out, the game draws {} whole",
                cut.name,
                names(shot, &unslotted),
                names(shot, &cut.cut)
            );
            said.push(Problem::warning(shot.id, Some(cut.cutter.0), message));
            continue;
        }
        let cut_slots: Vec<u32> = cut.cut.iter().filter_map(slot).collect();
        if cut_slots.is_empty() {
            continue;
        }
        clips.push(Clip { name: cut.name.clone(), inverted: cut.inverted, on: true, cut: cut_slots, matte: cut.mattes.iter().filter_map(slot).collect() });
    }
    (clips, said)
}

/// The timelines of `clips` in the animation of `shot`: off from its start where its cutter of
/// that name is switched off, or not there.
pub(crate) fn clip_timelines(shot: &Shot, clips: &[Clip]) -> Vec<Timeline> {
    let on = |name: &str| shot.effects.iter().any(|effect| is_cutter(effect) && effect.name == name && effect.enabled);
    let off = clips.iter().enumerate().filter(|(_, clip)| !on(&clip.name));
    off.map(|(index, _)| Timeline::Clip { clip: index as u32, keys: vec![ClipKey { time: 0.0, on: false }] }).collect()
}

/// What `shot` has of `clips` otherwise than the rig: a cutter it does not have.
pub(crate) fn clip_changes(shot: &Shot, clips: &[Clip]) -> Vec<Problem> {
    let here = |name: &str| shot.effects.iter().any(|effect| is_cutter(effect) && effect.name == name);
    let missing = clips.iter().filter(|clip| !here(&clip.name));
    missing.map(|clip| Problem::warning(shot.id, None, format!("{}, a cutter of the rig, is not here: the game switches it off here", clip.name))).collect()
}

/// A matte's drawing as how solid each pixel is, and how to find it from a cut drawing's
/// pixels.
pub(crate) struct Matte {
    x0: i32,
    y0: i32,
    width: u32,
    height: u32,
    solid: Vec<f32>,
    /// From the cut layer's pixels to the matte's.
    from: Affine,
}

impl Matte {
    /// The matte layer's drawing in `pixels` (its painted rect `x0`, `y0`, its size and
    /// RGBA8), placed against `cut` by `relation` (from `cut`'s space to the matte's).
    pub(crate) fn new(cut: &Layer, matte: &Layer, relation: &Affine, rect: iskra_model::Rect, pixels: &[[u8; 4]]) -> Matte {
        let from = Affine::scale(matte.density).mul(relation).mul(&Affine::scale(1.0 / cut.density));
        let solid = pixels.iter().map(|pixel| f32::from(pixel[3]) / 255.0).collect();
        Matte { x0: rect.x0, y0: rect.y0, width: rect.width(), height: rect.height(), solid, from }
    }

    /// How solid the matte is at the centre of the cut drawing's pixel `x`, `y`, between
    /// its pixels' centres.
    fn at(&self, x: i32, y: i32) -> f32 {
        let point = self.from.apply(iskra_model::Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let (fx, fy) = (point.x - f64::from(self.x0) - 0.5, point.y - f64::from(self.y0) - 0.5);
        let (left, top) = (fx.floor(), fy.floor());
        let (across, down) = ((fx - left) as f32, (fy - top) as f32);
        let pixel = |column: f64, row: f64| {
            if column < 0.0 || row < 0.0 || column >= f64::from(self.width) || row >= f64::from(self.height) {
                return 0.0;
            }
            self.solid[row as usize * self.width as usize + column as usize]
        };
        let upper = pixel(left, top) * (1.0 - across) + pixel(left + 1.0, top) * across;
        let lower = pixel(left, top + 1.0) * (1.0 - across) + pixel(left + 1.0, top + 1.0) * across;
        upper * (1.0 - down) + lower * down
    }
}

/// `pixels`, a cut drawing's of `rect`, straight RGBA8, cut by `mattes` as one: each pixel's
/// alpha times what is kept of it.
pub(crate) fn bake(pixels: &mut [[u8; 4]], rect: iskra_model::Rect, mattes: &[Matte], inverted: bool) {
    let width = rect.width() as usize;
    for (at, pixel) in pixels.iter_mut().enumerate().filter(|(_, pixel)| pixel[3] > 0) {
        let (x, y) = (rect.x0 + (at % width) as i32, rect.y0 + (at / width) as i32);
        // The mattes laid over one another.
        let clear: f32 = mattes.iter().map(|matte| 1.0 - matte.at(x, y).clamp(0.0, 1.0)).product();
        let kept = if inverted { 1.0 - clear } else { clear };
        pixel[3] = (f32::from(pixel[3]) * kept).round() as u8;
    }
}

#[cfg(test)]
mod tests;
