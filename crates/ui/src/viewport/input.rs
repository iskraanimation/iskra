//! What the viewport is told each frame. It reads this and never changes it; what it remembers
//! itself, and what it has for the app, is in [`super::Viewport`].

use egui::Color32;
use iskra_model::{LayerId, PegId, SwatchId, Transform, Work};

/// What the app says to the viewport for a frame, handed to [`super::Viewport::show`]. The app
/// writes out every field (`IskraApp::viewport_input`), with nothing left to a default, so that
/// one that is forgotten does not compile. The default is for a viewport not shown yet.
#[derive(Default)]
pub struct ViewportInput {
    /// The shot to show; none between shots.
    pub shot: Option<iskra_model::ShotId>,
    /// Show the camera frame black: the storyboard's playhead is between shots.
    pub black: bool,
    /// Which of the shot is shown (plan §7.2c): the boards alone on the Storyboard page, all
    /// of it on the Animation page.
    pub work: Work,
    /// Where all of the shot is shown, the boards are faded, as on a light table: they are
    /// what the animation is made after. The one that is drawn on is shown plain.
    pub fade_boards: bool,
    /// The layer in hand is not to be drawn on, and why: a board that is locked on the
    /// Animation page. The pen changes nothing of it.
    pub locked: Option<&'static str>,
    /// The pen at each of the frame's pointer moves, in order (`Stylus::moves`).
    pub pen_moves: Vec<Option<crate::stylus::PenSample>>,
    /// The layers that can't be drawn on here, locked on their rows: the Select tool's
    /// *Select All Drawings* passes them by.
    pub fenced: std::collections::BTreeSet<LayerId>,
    /// Only look: the pen and the pointer change nothing. For a viewer that is no place to
    /// draw, as on the Export page.
    pub look_only: bool,
    /// A picture to show over the camera's frame in place of the shot: the film inside a
    /// transition, two shots mixed (plan §7.2b).
    pub mixed: Option<egui::TextureId>,
    /// The layers whose onion skin shows: the layer in hand, those picked with it and those
    /// under a peg in hand or picked (`onion::onion_layers`).
    pub onioned: std::collections::BTreeSet<LayerId>,
    /// Standing still, draw the shot on the graphics card, as one picture the compositor
    /// makes of the part that is seen, where the viewport otherwise draws each drawing's
    /// tiles itself (M13). Only where there is a card, and not in the flat view.
    pub on_card: bool,
    /// A swatch whose colour is being picked in the Palette panel, and the colour so far, as
    /// the shot would show it: the drawings follow it.
    pub recolouring: Option<(SwatchId, [u8; 4])>,
    /// A peg's transform as it is being edited somewhere else (the properties panel), to show
    /// before it is in the project; and the frame it is edited on.
    pub live: Option<(PegId, Transform, u32)>,
    /// The other pegs the Transform tool has in hand with the one it works on: they are moved,
    /// turned and scaled along with it.
    pub with_pegs: Vec<PegId>,
    /// A chain of bones as Properties has it while one of its values is dragged there.
    pub live_bones: Option<iskra_model::Deformer>,
    /// The deformer picked on the layer that is drawn on, where it has a stack: the one the
    /// Bones tool works on, in place of the top one ([`crate::bones`]).
    pub bones_in_hand: Option<iskra_model::DeformerId>,
    /// That deformer is what is selected, not its layer: the Transform tool poses it alone,
    /// and has no peg.
    pub bones_picked: bool,
    /// A parameter of an effect node as it is being edited in Properties, a number dragged or
    /// a curve's point: shown before the project has it, held on every frame.
    pub live_effect: Option<(iskra_model::EffectId, String, iskra_model::Value)>,
    /// The Particles node picked alone, whose emitter is drawn.
    pub emitter: Option<iskra_model::EffectId>,
    /// The Pose Control picked, whose point a press takes even where the peg in hand carries
    /// it (POSES.md §4.23.13).
    pub control_in_hand: Option<iskra_model::PoseControlId>,
    /// The Animate switch, as the app has it: how a peg dragged on an animated value will be
    /// keyed, which the drag shows before it is let go.
    pub animate: bool,
    /// The Animate switch is on: a thin outline of the keyframes' red runs round the view, so
    /// that what is changed in it is seen to be keyed.
    pub animating: bool,
    /// The pegs' keyframes picked on the timeline, by frame: their squares on the path are
    /// filled in the accent, as their marks on the timeline are.
    pub picked_path_keys: Vec<(PegId, u32)>,
    /// How the in-betweens a dot slid along the path pushes are spaced again: the timelines'.
    pub breakdowns: crate::breakdown::Breakdowns,
    /// The deformers set Always Visible can be seen faint here: not on the Storyboard page.
    pub bones_always: bool,
    /// The Pose Controls are neither drawn nor dragged: on the Storyboard page, whose boards
    /// they do not pose.
    pub no_controls: bool,
    /// The Bones tool's reach shown over the deformer's own layers alone, not what it bends and
    /// carries through pegs (*Extended Reach* off).
    pub reach_own_only: bool,
    /// The red dots of the reach's folds put away (*Folds* off).
    pub hide_folds: bool,
    /// The pointer is the tool's icon where a tool has one (Settings ▸ Interface's *Tool
    /// pointers*).
    pub tool_pointers: bool,
    /// The guides to draw over the camera's frame.
    pub guides: Vec<crate::prefs::Guide>,
    /// The user's own guides.
    pub user_guides: Vec<crate::prefs::UserGuide>,
    /// The aspect ratio outside which the frame is darkened.
    pub aspect_mask: Option<f64>,
    /// The Unity grid, where it is shown: how many scene units a square is across.
    pub unity_grid: Option<f64>,
    /// Whether only what is in the camera's frame is seen: what is outside it is covered by
    /// this, the grey round the frame. Not in the flat view.
    pub clip: Option<Color32>,
    /// The texts the Export page burns into its renders, with the shot's name and the frame's
    /// count under the playhead: drawn over the frame as the render will have them.
    pub burned: Option<(iskra_export::BurnIn, Option<String>, String)>,
    /// The shot is playing.
    pub playing: bool,
    /// The frames of the shot that playback will show next, nearest first. Empty when it is
    /// not playing.
    pub ahead: Vec<u32>,
    /// By how much the frames of the playback cache are made smaller, as *Playback* has it.
    pub divide: u32,
}
