//! The Game export (plan §4.22, ISKRA-RUNTIME): a character of a board, made into the package
//! of `iskra-game-format` that the Iskra runtime plays.
//!
//! The character is a group, or a top peg, of one name in every shot of the board; the first
//! shot's is the rig. [`rig`] makes its skeleton: the pegs as bones, the drawing layers as
//! slots, the setup pose and the skins. [`animation`] makes each shot one of its animations,
//! [`atlas`] packs its drawings, and [`package`] puts it all together.
//! [`check`] lists what the Export page shows before it exports, [`check_packed`] that and
//! what only packing finds, and [`export`] does it all.

mod animation;
mod atlas;
mod chain;
mod cut;
mod export;
mod matte;
mod pack;
#[cfg(test)]
mod posed;
mod problem;
mod rig;

pub use animation::{animation, board_shots};
pub use atlas::{AtlasOptions, Cuts, GRID, Packed, Placement, atlas, package, page_file, png};
pub use chain::RigChains;
pub use cut::{Cut, Pair};
pub use export::{GameExport, characters, check, check_packed, export, files, game_shots, rig_shot, write_files};
pub use pack::{PackOptions, Picture, Spot, pack};
pub use problem::{Problem, Severity};
pub use rig::{Rig, RigDrawing, RigSkin, find_character, rig};
