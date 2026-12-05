//! The game package (plan §4.22, ISKRA-RUNTIME §4): one character, exported for a game and
//! played by the Iskra runtime. One file a character, `<name>.iskrt`, beside its atlas pages.
//!
//! This crate is the format alone: the [`Package`] the exporter fills, [`write`] and [`read`].
//! It knows nothing of a project, so the C# reader of the Unity runtime is held against the
//! same files and the same description, which is this one.
//!
//! # Layout
//!
//! Little-endian. `varint` is unsigned LEB128 of at most 32 bits; `f32` is IEEE 754; `str` is a
//! varint index into the string table; `opt` is a varint that is 0 for none and *n* + 1 for
//! the index *n*.
//!
//! ```text
//! header   "ISKR"  u16 version  u16 flags  f32 frame rate
//! section  [u8; 4] tag  u32 length  body (length bytes)   ... to the end of the file
//! ```
//!
//! A reader skips a section whose tag it does not know. `STRS` comes first; the others may
//! come in any order, each at most once but `ANIM`, which is one an animation. A section
//! with nothing in it is not written: a package with no chains has no `WARP`, so a reader made
//! before chains reads it whole, and skips them where there are some.
//!
//! ```text
//! STRS  varint count, then each: varint byte length, UTF-8 bytes
//! BONE  varint count, then each:
//!         str name, opt parent (an earlier bone), u8 inherit (bit 0 position, 1 rotation,
//!         2 scale), f32 x, y, rotation, scale x, scale y, skew, pivot x, pivot y
//! SLOT  varint count, then each, in setup draw order (first drawn first):
//!         str name, varint bone, opt setup attachment (str), f32 r, g, b, a
//! SKIN  varint count, then each (the first is the default skin):
//!         str name, varint entries, then each:
//!           varint slot, str attachment, varint region, f32 x, y, width, height
//! ATLS  varint pages, then each: str file, varint width, varint height, u8 flags
//!         (bit 0 premultiplied alpha, bit 1 linear filter, bit 2 mipmaps)
//!       varint regions, then each: varint page, varint x, y, width, height, u8 rotated
//!         (1: turned a quarter clockwise on the page, the drawing's top edge on the right;
//!         width and height are the drawing's, before it is turned)
//! WARP  varint count, then each chain of bones (a deformer):
//!         str name, varint bone (the space it lies in: that of the slots it bends),
//!         opt start bone, then if there is one f32 a, b, c, d, e, f (its bind),
//!         f32 origin x, y, offset x, y, stiffness, u8 flags (bit 0 start on top: see
//!         *Folds*),
//!         varint bones (at least one), then each: f32 rest angle, length, turn, stretch,
//!           hold, round, fade, pull, crease,
//!         varint slots, then each: varint slot (bent by the chain, each slot by one chain),
//!         varint followers, then each: varint bone, opt point (a joint: 0 the chain's
//!           start; none its end), u8 bends (0 or 1)
//! IKCN  varint count, then each, at most one a chain: varint chain, u8 flags (bit 0 on,
//!         bit 1 flip, bit 2 stretch), opt point (the joint that reaches; none the end),
//!         opt goal bone, f32 goal x, y
//! EVNT  varint count, then each: str name, then its defaults: i32 int, f32 float, str string
//! CURV  varint count, then each curve deformer:
//!         str name, varint bone (its space, as a chain's), opt start bone, then if there is
//!         one f32 a, b, c, d, e, f (its bind, as a chain's), opt end bone, u8 flags (bit 0
//!         closed: an envelope; bit 1 folds: the inside of a tight bend turns over itself,
//!         else it is squeezed towards the line; bit 2 start on top: see *Folds*), f32 offset x, y, stiffness, ends first, last,
//!         varint points (at least 2, 3 if closed), then each: f32 x, y (at rest),
//!           f32 moved x, y, reach, fade, u8 flags (bit 0 its own handles, bit 1 its handles
//!           are posed), then if bit 0 f32 into x, y, out x, y (its handles at rest), then
//!           f32 bent into x, y, out x, y (how far its handles are moved from their rest),
//!         varint slots, then each: varint slot (each slot bent by one chain or curve),
//!         varint followers, then each: varint bone, opt point (none: the last), u8 bends
//! CLIP  varint count, then each cutter: str name, u8 flags (bit 0 inverted, bit 1 on),
//!         varint cut slots (at least one), then each: varint slot,
//!         varint matte slots (at least one), then each: varint slot
//! MESH  varint most cells a side, varint least cell (pixels), then varint slots, then each:
//!         varint slot, varint most cells a side, varint least cell (its own, in place of
//!         the package's)
//! MATT  varint count, then each matte shape: varint region,
//!         varint points, then each: f32 x, y (in the region's pixels: see *Matte shapes*),
//!         varint triangles, then each: varint a, b, c (points)
//! ANIM  str name, f32 duration (seconds), varint timelines, then each:
//!         u8 kind, varint length, body (length bytes; a reader skips a kind it does not know)
//! ```
//!
//! Timeline kinds and their bodies. Times are in seconds from the animation's start, keys in
//! time order. A bone's values are the values themselves, not offsets from the setup pose; a
//! value with no timeline in an animation is the setup's. Before a timeline's first key its
//! value is the first's, after the last the last's; [`value_at`] is how a runtime works out
//! the value between.
//!
//! ```text
//! 1 bone   varint bone, u8 property (Property), varint keys, then each:
//!            f32 time, f32 value, curve to the next key
//! 2 show   varint slot, varint keys, then each: f32 time, opt attachment (str)
//! 3 order  varint keys, then each: f32 time, u8 0 (the setup order) or 1 then
//!            varint count and that many varint slots, first drawn first
//! 4 chain  varint chain, u8 property (ChainProperty), varint bone (of the chain's bones,
//!            0 for the offset), varint keys, then each as a bone timeline's
//! 5 ik     varint ik, u8 property (IkProperty), varint keys, then each as a bone
//!            timeline's; the switch's values are 0 (off) or 1 (on), its curves held
//! 6 event  varint keys, then each: f32 time, varint event, u8 set (bit 0 int, bit 1 float,
//!            bit 2 string), then those set, in that order: i32, f32, str; what is not set
//!            is the event's default. At most one in an animation.
//! 7 curve  varint curve, u8 property (CurveProperty), varint point (of the curve's points,
//!            0 for the offset), varint keys, then each as a bone timeline's
//! 8 clip   varint clip, varint keys, then each: f32 time, u8 on (0 or 1), held to the next
//! curve    u8 0 linear, 1 held, 2 Bézier then f32 x1, y1, x2, y2: the two handles, in
//!            seconds and value units, absolute (not relative to the keys)
//! ```
//!
//! Nothing has shipped, so [`VERSION`] goes up freely while the runtime is made, and a reader
//! reads its own version only.
//!
//! # Units
//!
//! Values are Iskra's own, as a peg has them (`iskra_model::Transform`): scene units with y
//! down, rotation and skew in degrees clockwise on screen, rotation, skew and scale about the
//! pivot. The runtime turns them into its engine's space; nothing here does.
//!
//! # Chains, IK and events
//!
//! A chain is Iskra's deformer of bones (`iskra_model::Deformer`), its values as the
//! deformer's: lengths and places in the units of its bone's space, angles in degrees
//! clockwise, a bone's rest angle from the bone before it (the first's from the x axis), its
//! turn from that rest. What it does to what it bends is `iskra_model::Warp`, which the
//! runtime repeats. With a start bone, the chain's start goes with it: the chain is carried
//! by how that bone has moved, from the chain's space, since the bind (`Deformer::start_bind`,
//! an affine `[a c e; b d f]` from the chain's space to where the bone carried it then). A
//! follower is a bone that rides a joint of the chain (`iskra_model::Follow`): it is carried
//! as the joint is posed, under its parent and before its own transform, and with `bends`
//! the slots on it are bent by the chain instead.
//!
//! A chain's bone is the bone of the first slot it bends, as Iskra lays a deformer in the
//! space of the first layer it bends; one that bends none lies in the scene, which is a
//! group's root bone. Its slots' attachments are placed in the same space as it is.
//!
//! An IK (`iskra_model::Ik`) turns its chain's bones, from the start to its point, so that the
//! point lies on the goal, where it is on: where the goal bone puts its own pivot (its world
//! applied to its setup pivot), taken into the chain's space; or else its own goal, in the
//! chain's space. The bones' turns in the timelines are their own, which the IK overrides
//! where it is on. Two bones exactly, more by FABRIK; `flip` and `stretch` as Iskra has them.
//!
//! An event (`EVNT`) is a name and three defaults; an event timeline's key fires it at its
//! time with the values it sets and the defaults of the rest.
//!
//! # Curves
//!
//! A curve is Iskra's deformer of points (`iskra_model::Deformer` with a `spine`), its values
//! as the deformer's, in the units of its bone's space. On a frame each point lies at its rest
//! plus how far it is moved plus the curve's offset; with a start bone the first point is
//! carried as a chain's start is, by its bind, and with an end bone the last lies where that
//! bone puts its pivot (`Deformer::joints`). Its line passes the points as
//! `Deformer::line` lays it, through each point by its handles: its own (bit 0), turned and
//! grown with the points, and moved by `bent` where they are posed (bit 1, `Knot::is_bent`),
//! or else smoothly from the point before to the one after (`Deformer::ways`). What it does to
//! what it bends is `iskra_model::Warp` with a spine, made by `Deformer::warp`, which the
//! runtime repeats; a follower rides a point as `Deformer::carry` has it, and is otherwise as
//! a chain's.
//!
//! # Folds
//!
//! A chain or a curve may bend a drawing over itself, two parts of it in one place. Which is
//! on top goes by where each lies along the chain or the line at rest
//! (`iskra_model::Warp::order`): the part nearer the end is on top, as a tail curling over
//! itself has its tip on top, or with `start_on_top` the part nearer the start.
//!
//! Iskra sorts the triangles of its grid (*Grids*) by `Warp::order` of each one's middle at
//! rest, which is less for the one on top: `-along`, or `along` with `start_on_top`. The sort
//! is stable, so triangles of one value keep the grid's order, row by row, each cell's two
//! as laid. It then lays them in that order under what is laid already, the one on top first
//! (`iskra_render::Mesh::of`; blending `src * (1 - dst alpha) + dst`). A runtime that blends
//! over, as is usual, draws the same list from its end, the one on top last. The order is of
//! the rest alone: it does not change as the drawing bends, so a slot's triangles may be
//! sorted once. How far along a point lies is, for a curve, the piece of its line at rest
//! (`Deformer::line`, the points `warp.txt` gives as the line at rest) that the warp places
//! it on, plus how far along that piece: 0 at the line's first point, 1 at its second, and
//! so on (`iskra_model::Warp::order`); for a chain, the mean of the bones' `index +
//! part` (`part` where the point falls along the bone at rest, from 0 to 1), each weighed as
//! the bone holds the point there, `hold / distance ^ stiffness`. An envelope (a closed
//! curve), or a point of a curve placed on no piece, is 0: level, as laid. `fold.txt` among
//! the fixtures gives the values.
//!
//! # Cutters
//!
//! A cutter (`CLIP`, Iskra's Cutter effect) draws its cut slots only where its matte is, with
//! `inverted`, or only where it is not: the matte is its matte slots as they are drawn on that
//! frame (shown, posed and bent): a pixel is matte where any one of them is at least half
//! opaque there, each counted alone (not their alphas laid over one another, which differs
//! only where two overlap partly clear; the Iskra runtime's stencil, HUHU.world 84d9f3f).
//! The matte slots are drawn where they are in the draw order as well; the
//! matte is in force for the cut slots wherever they come. A slot two cutters cut is drawn
//! where both let it through. A cutter switched off lets its slots through whole.
//!
//! # Grids
//!
//! A runtime that bends a drawing does so on a grid over it, its points bent and the drawing
//! drawn on its cells. `MESH` says how fine, as an export chose it: the cells are square, of
//! a side in the region's pixels `cell = max(least, ceil(longest / most))`, `longest` the
//! longer side of the region; `ceil(width / cell)` across and `ceil(height / cell)` down,
//! the last of a row or column cut short by the region's edge. This is how Iskra's own
//! renderer lays it (`iskra_render::Mesh`, 96 and 4). A slot listed has its own, for every
//! drawing it shows; the others the package's. Without `MESH` a runtime chooses its own.
//!
//! # Matte shapes
//!
//! `MATT`, written with the cutters a runtime cuts (Iskra's *Cut by the runtime*), gives each
//! region that is a matte the shape of its matte as triangles, so that a runtime can cut on
//! the processor, by geometry, in place of a stencil: one shape for every region that any
//! skin attaches to a slot that is any cutter's matte slot. A runtime without it, or one that
//! reads a package without it, masks by the stencil as above; with it, the two agree within
//! the tolerance below.
//!
//! A shape is in the region's own pixels as the drawing stands, before it is turned onto
//! the page: x from the drawing's left, y down from its top, from 0 to the region's `width`
//! and `height`. An attachment places it as it places the region: a point `p` lies in the
//! bone's space at `position + p * size / (width, height)`, and a slot that is bent bends it
//! as it bends that space. It is traced from the region's pixels as they are on the page, a
//! pixel matte where its alpha is at least half (128 of 255), its outlines and its holes
//! along the pixels' edges, then simplified by at most half a pixel of the region, and laid
//! in triangles that do not overlap and cover the traced shape. No edge of a triangle is
//! longer than [`MATTE_EDGE`] pixels of the region, so that the shape follows a slot bent
//! by a chain or a curve when its points are bent as a mesh's are. Each triangle `a, b, c`
//! turns counter-clockwise on screen (y down): `(b - a) × (c - a) = (bx - ax)(cy - ay) -
//! (by - ay)(cx - ax)` is below 0. A region with no pixel at least half opaque has a shape
//! of no triangles: its matte is nothing.
//!
//! The shape is fixed for its region: a slot's colour is not animated, so the pixels that
//! are matte stay so; a matte slot that shows another drawing shows another region, with
//! its own shape.

mod check;
mod read;
mod sample;
mod wire;
mod write;

#[cfg(test)]
mod tests;

pub use check::check;
pub use read::read;
pub use sample::value_at;
pub use write::write;

/// The version this crate writes and reads.
pub const VERSION: u16 = 2;

/// The longest edge of a matte shape's triangles, in pixels of its region.
pub const MATTE_EDGE: f32 = 16.0;

/// The first four bytes of a package.
pub const MAGIC: [u8; 4] = *b"ISKR";

/// The extension of a package's file.
pub const EXTENSION: &str = "iskrt";

/// A character, as the game gets it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Package {
    /// Frames a second of the board the character came from. Times are in seconds; this is for
    /// tools that show frames.
    pub frame_rate: f32,
    /// Spare, written as is: no flag is defined yet.
    pub flags: u16,
    /// Parents before children: a bone's parent is an earlier bone.
    pub bones: Vec<Bone>,
    /// In the setup draw order, first drawn first.
    pub slots: Vec<Slot>,
    /// The first is the default skin, which has every attachment; another skin has those it
    /// replaces, and a slot finds the rest in the default.
    pub skins: Vec<Skin>,
    pub atlas: Atlas,
    pub animations: Vec<Animation>,
    /// The chains of bones that bend the slots.
    pub chains: Vec<Chain>,
    /// What turns chains by inverse kinematics, at most one a chain.
    pub iks: Vec<Ik>,
    /// What the animations' event timelines fire.
    pub events: Vec<Event>,
    /// The curve deformers that bend the slots.
    pub curves: Vec<CurveDeformer>,
    /// The cutters: slots drawn only where, or where not, other slots are.
    pub clips: Vec<Clip>,
    /// The shapes of the cutters' mattes, by region, to cut by geometry; none to cut by a
    /// stencil.
    pub mattes: Vec<Matte>,
    /// How fine a runtime's grids over bent drawings are; none for its own choice.
    pub mesh: Option<Mesh>,
}

/// A deformer of points: see the module's documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveDeformer {
    pub name: String,
    /// The bone whose space it lies in: that of the slots it bends.
    pub bone: u32,
    /// The bone its first point goes with, and its bind.
    pub start: Option<ChainStart>,
    /// The bone at whose pivot its last point lies.
    pub end: Option<u32>,
    /// Its line closes on itself: an envelope.
    pub closed: bool,
    /// What is on the inside of a bend tighter than it is wide turns over itself, as
    /// `iskra_model::Deformer::folds`; else it is squeezed towards the line.
    pub folds: bool,
    /// Where it folds what it bends over itself, the part nearer its first point is on top,
    /// not the part nearer its last: see the module's documentation, *Folds*.
    pub start_on_top: bool,
    pub offset: [f32; 2],
    pub stiffness: f32,
    /// How far from its first and last points what it bends is only carried, never stretched.
    pub ends: [f32; 2],
    /// At least two; three if closed.
    pub points: Vec<CurvePoint>,
    pub slots: Vec<u32>,
    pub followers: Vec<Follower>,
}

/// A point of a curve, as `iskra_model::Knot`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CurvePoint {
    pub at: [f32; 2],
    /// How far it is moved from its rest in the setup.
    pub moved: [f32; 2],
    pub reach: f32,
    pub fade: f32,
    /// Its own handles at rest; none passes it smoothly.
    pub handles: Option<Handles>,
    /// Its handles are posed in some animation (`Knot::is_bent`).
    pub posed: bool,
    /// How far its handles are moved from their rest in the setup.
    pub bent: Handles,
}

/// A point's two handles, each from the point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Handles {
    pub into: [f32; 2],
    pub out: [f32; 2],
}

/// A cutter: see the module's documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// Keep the cut slots where the matte is, and cut the rest away.
    pub inverted: bool,
    /// On in the setup.
    pub on: bool,
    pub cut: Vec<u32>,
    pub matte: Vec<u32>,
}

/// How fine the grids over bent drawings are: see the module's documentation, *Grids*.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Cells along the longer side of a drawing, at most; at least 1.
    pub most: u32,
    /// The side of a cell, in the region's pixels, at least; at least 1.
    pub least: u32,
    /// Slots with their own, each once.
    pub slots: Vec<SlotMesh>,
}

/// A slot's own grid, in place of the package's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotMesh {
    pub slot: u32,
    pub most: u32,
    pub least: u32,
}

/// The shape of a matte region, in triangles: see the module's documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Matte {
    pub region: u32,
    /// In the region's pixels, y down.
    pub points: Vec<[f32; 2]>,
    /// Indices into `points`, each turning counter-clockwise on screen, no edge longer than
    /// [`MATTE_EDGE`].
    pub triangles: Vec<[u32; 3]>,
}

/// A deformer of bones: see the module's documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub name: String,
    /// The bone whose space the chain lies in: that of the slots it bends.
    pub bone: u32,
    /// The bone the chain's start goes with, and its bind.
    pub start: Option<ChainStart>,
    /// Where the first bone starts at rest, and how far it is moved from there in the setup.
    pub origin: [f32; 2],
    pub offset: [f32; 2],
    /// How sharply the bones' hold falls off with distance.
    pub stiffness: f32,
    /// Where it folds what it bends over itself, the part nearer its start is on top, not
    /// the part nearer its end: see the module's documentation, *Folds*.
    pub start_on_top: bool,
    /// At least one.
    pub bones: Vec<ChainBone>,
    /// The slots it bends with its own bones.
    pub slots: Vec<u32>,
    /// The bones that ride its joints.
    pub followers: Vec<Follower>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainStart {
    pub bone: u32,
    /// `[a, b, c, d, e, f]` of `[a c e; b d f]`: from the chain's space to where the bone
    /// carried it when it was bound.
    pub bind: [f32; 6],
}

/// One bone of a chain, as `iskra_model::Bone`: its rest, its setup pose (turn and stretch)
/// and how it holds what it bends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainBone {
    pub rest_angle: f32,
    pub length: f32,
    pub turn: f32,
    pub stretch: f32,
    pub hold: f32,
    pub round: f32,
    pub fade: f32,
    pub pull: f32,
    pub crease: f32,
}

impl Default for ChainBone {
    fn default() -> Self {
        ChainBone { rest_angle: 0.0, length: 0.0, turn: 0.0, stretch: 1.0, hold: 1.0, round: 0.0, fade: 0.0, pull: 0.0, crease: 1.0 }
    }
}

/// A bone that rides a joint of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Follower {
    pub bone: u32,
    /// The joint: 0 is the chain's start, None its end.
    pub point: Option<u32>,
    /// The slots on the bone are bent by the chain, not carried.
    pub bends: bool,
}

/// A chain's joint reaching for a goal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ik {
    pub chain: u32,
    /// On in the setup.
    pub on: bool,
    pub flip: bool,
    pub stretch: bool,
    /// The joint that reaches: None is the chain's end.
    pub point: Option<u32>,
    /// The bone whose pivot is the goal; else `goal`, in the chain's space.
    pub goal_bone: Option<u32>,
    pub goal: [f32; 2],
}

/// What an event timeline fires, with its defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub name: String,
    pub int: i32,
    pub float: f32,
    pub string: String,
}

/// A peg.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<u32>,
    pub inherit: Inherit,
    /// The pose with no animation.
    pub setup: Transform,
}

/// What a bone takes from its parent, as a peg's `inherit` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inherit {
    pub position: bool,
    pub rotation: bool,
    pub scale: bool,
}

impl Default for Inherit {
    fn default() -> Self {
        Inherit { position: true, rotation: true, scale: true }
    }
}

/// A bone's transform, as a peg's: see the module's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: [f32; 2],
    pub rotation: f32,
    pub scale: [f32; 2],
    pub skew: f32,
    pub pivot: [f32; 2],
}

impl Default for Transform {
    fn default() -> Self {
        Transform { position: [0.0; 2], rotation: 0.0, scale: [1.0; 2], skew: 0.0, pivot: [0.0; 2] }
    }
}

/// A drawing layer: where a bone's drawings are shown, one at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub name: String,
    pub bone: u32,
    /// The attachment shown with no animation, by its name in the skins.
    pub attachment: Option<String>,
    /// Straight RGBA, 0 to 1, the drawings are tinted by.
    pub colour: [f32; 4],
}

/// A set of attachments: the drawings of the slots, or a variant of some of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub name: String,
    pub attachments: Vec<Attachment>,
}

/// A drawing of a slot: a region of the atlas, placed in the slot's bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub slot: u32,
    /// The name an animation shows it by: the day drawing's, in every skin.
    pub name: String,
    pub region: u32,
    /// The top left corner of the region, in the bone's space, and its size there.
    pub position: [f32; 2],
    pub size: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atlas {
    pub pages: Vec<Page>,
    pub regions: Vec<Region>,
}

/// One picture of the atlas, a file beside the package.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// The file's name, beside the package: `huhu.png`, `huhu_2.png`.
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub premultiplied: bool,
    pub linear: bool,
    pub mipmaps: bool,
}

/// A drawing's rectangle on a page, in pixels from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub page: u32,
    pub x: u32,
    pub y: u32,
    /// As the drawing stands, before it is turned onto the page.
    pub width: u32,
    pub height: u32,
    /// Turned a quarter clockwise on the page.
    pub rotated: bool,
}

/// A shot of the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: String,
    /// In seconds.
    pub duration: f32,
    pub timelines: Vec<Timeline>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Timeline {
    /// One value of a bone's transform.
    Bone { bone: u32, property: Property, keys: Vec<Key> },
    /// Which attachment a slot shows: the exposure.
    Show { slot: u32, keys: Vec<ShowKey> },
    /// The draw order, from the depths.
    Order { keys: Vec<OrderKey> },
    /// One value of a chain's pose: `bone` is 0 for the offset.
    Chain { chain: u32, property: ChainProperty, bone: u32, keys: Vec<Key> },
    /// An IK's switch (values 0 and 1, held) or its goal.
    Ik { ik: u32, property: IkProperty, keys: Vec<Key> },
    /// The events fired.
    Event { keys: Vec<EventKey> },
    /// One value of a curve's pose: `point` is 0 for the offset.
    Curve { curve: u32, property: CurveProperty, point: u32, keys: Vec<Key> },
    /// A cutter switched on and off, each key held.
    Clip { clip: u32, keys: Vec<ClipKey> },
}

/// The value of a curve's pose a timeline animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CurveProperty {
    OffsetX = 0,
    OffsetY = 1,
    /// How far a point is moved from its rest.
    PointX = 2,
    PointY = 3,
    /// How far a point's handles are moved from their rest.
    IntoX = 4,
    IntoY = 5,
    OutX = 6,
    OutY = 7,
}

impl CurveProperty {
    pub const ALL: [CurveProperty; 8] = [
        CurveProperty::OffsetX,
        CurveProperty::OffsetY,
        CurveProperty::PointX,
        CurveProperty::PointY,
        CurveProperty::IntoX,
        CurveProperty::IntoY,
        CurveProperty::OutX,
        CurveProperty::OutY,
    ];

    fn from_u8(byte: u8) -> Option<CurveProperty> {
        CurveProperty::ALL.get(byte as usize).copied()
    }

    /// Of one of the curve's points, not of the curve.
    pub fn of_a_point(self) -> bool {
        !matches!(self, CurveProperty::OffsetX | CurveProperty::OffsetY)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipKey {
    pub time: f32,
    pub on: bool,
}

/// The value of a chain's pose a timeline animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChainProperty {
    OffsetX = 0,
    OffsetY = 1,
    /// A bone's turn from its rest.
    Turn = 2,
    /// A bone's length, as a part of its length at rest.
    Stretch = 3,
}

impl ChainProperty {
    pub const ALL: [ChainProperty; 4] = [ChainProperty::OffsetX, ChainProperty::OffsetY, ChainProperty::Turn, ChainProperty::Stretch];

    fn from_u8(byte: u8) -> Option<ChainProperty> {
        ChainProperty::ALL.get(byte as usize).copied()
    }

    /// Of one of the chain's bones, not of the chain.
    pub fn of_a_bone(self) -> bool {
        matches!(self, ChainProperty::Turn | ChainProperty::Stretch)
    }
}

/// The value of an IK a timeline animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IkProperty {
    On = 0,
    GoalX = 1,
    GoalY = 2,
}

impl IkProperty {
    pub const ALL: [IkProperty; 3] = [IkProperty::On, IkProperty::GoalX, IkProperty::GoalY];

    fn from_u8(byte: u8) -> Option<IkProperty> {
        IkProperty::ALL.get(byte as usize).copied()
    }
}

/// An event fired: what it sets, the event's defaults for the rest.
#[derive(Clone, Debug, PartialEq)]
pub struct EventKey {
    pub time: f32,
    pub event: u32,
    pub int: Option<i32>,
    pub float: Option<f32>,
    pub string: Option<String>,
}

/// The value of a bone a timeline animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Property {
    X = 0,
    Y = 1,
    Rotation = 2,
    ScaleX = 3,
    ScaleY = 4,
    Skew = 5,
}

impl Property {
    pub const ALL: [Property; 6] = [Property::X, Property::Y, Property::Rotation, Property::ScaleX, Property::ScaleY, Property::Skew];

    fn from_u8(byte: u8) -> Option<Property> {
        Property::ALL.get(byte as usize).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub time: f32,
    pub value: f32,
    /// How the value goes to the next key's. The last key's is not used.
    pub curve: Curve,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// The value stays until the next key.
    Held,
    /// The two handles, `[time, value]`, absolute.
    Bezier([f32; 2], [f32; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShowKey {
    pub time: f32,
    /// None shows nothing.
    pub attachment: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderKey {
    pub time: f32,
    /// The slots, first drawn first; None is the setup order.
    pub order: Option<Vec<u32>>,
}

/// Why a package could not be read, or written.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("not an Iskra game package")]
    NotAPackage,
    #[error("format version {0}; this reads version {VERSION} only")]
    Version(u16),
    #[error("the file ends inside {0}")]
    Truncated(&'static str),
    #[error("{0}")]
    Invalid(String),
}
