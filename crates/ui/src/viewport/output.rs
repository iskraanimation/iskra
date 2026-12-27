//! What comes of the viewport each frame, for the app to do something about.

use iskra_model::{DeformerId, LayerId, PegId, SwatchId};
use serde_json::Value;

/// What came of a frame of the viewport, which [`super::Viewport::show`] gives back. The app
/// takes it apart field by field (`IskraApp::viewport_panel`), with none passed over, so that
/// one more does not compile until it is said there what is done with it.
#[derive(Default)]
#[must_use]
pub struct ViewportOutput {
    /// The engine command that was asked for, with its parameters.
    pub command: Option<(&'static str, Value)>,
    /// What was clicked, to be taken in hand or let go of.
    pub click: Option<Click>,
    /// What the Eyedropper found under the pointer.
    pub found: Option<Found>,
    /// The Cutter tool's cut was with Alt: what it kept apart is selected, for the Select tool.
    pub cut_kept: bool,
    /// A keyframe's square on the path was clicked: the peg's keyframe it is, for the app to
    /// pick on the timeline. The playhead stays where it is.
    pub path_key: Option<(PegId, u32)>,
    /// The stroke that was finished on this frame, as painted while it was drawn: offered to
    /// the engine with the command, which then need not paint it again.
    pub painted: Option<iskra_engine::Painted>,
    /// Of the frames the shot plays, how many fit in the playback cache and how many there
    /// are, where not all of them fit: for *Playback* to warn of.
    pub cache_short: Option<(u32, u32)>,
}

/// A click on the drawings that is no drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// A layer's drawing was clicked.
    Layer {
        layer: LayerId,
        /// With Shift held: it is to be picked beside what is picked, and not in its place.
        more: bool,
        /// It was bones of the layer that were clicked, not its drawing: they are selected, as
        /// by their node, never the peg above the layer.
        bones: Option<DeformerId>,
    },
    /// Nothing is drawn there: what is selected is let go of.
    Nothing,
}

/// What the Eyedropper finds: a swatch, or on free colour a colour, which has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Swatch(SwatchId),
    Colour([u8; 4]),
}
