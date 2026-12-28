//! The bars over the panels (plan §7): a bar is made of parts, each a few controls that
//! belong together. Every part is listed once, in `PARTS`, and a panel's bar names the parts
//! it starts with (`of`). A part is dragged by the grip at its left to another place in the bar,
//! and the menu at the bar's right end, `…`, hides and shows the parts and puts the bar back
//! as it started. Which parts are shown, and in what order, is kept with the preferences.
//! A bar that is too long for its panel scrolls sideways; the menu stays at the right end.
//! The viewport and the two timelines may have three bars: two rows at the top and one at the
//! foot (`Row`). While a part is dragged its name goes with the pointer, the places it can go to
//! are outlined, and the one it would go to is lit, with a line where in it. The viewport's bars
//! are laid out on each page apart. The strip of tools may have parts under the tools, one under
//! the other (`BarLayout::show_column`): those that fit it (`IN_COLUMN`).

use std::collections::BTreeSet;

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::dock::Panel;
use crate::theme::Theme;

/// A part of a bar: what it is kept by, and what the menu calls it.
#[derive(Clone, Copy)]
pub struct Part {
    pub id: &'static str,
    pub title: &'static str,
}

/// Every part a bar can have, each once: a part of the same id in two bars is the same part.
pub const PARTS: [Part; 54] = [
    Part { id: "play", title: "Playback" },
    Part { id: "animate", title: "Animate" },
    Part { id: "volume", title: "Volume" },
    Part { id: "frame", title: "Frame and Length" },
    Part { id: "marks", title: "Markers" },
    Part { id: "range", title: "Range" },
    Part { id: "breakdown", title: "Breakdowns" },
    Part { id: "drawings", title: "Drawings" },
    Part { id: "zoom", title: "Zoom" },
    Part { id: "shots", title: "Shots" },
    Part { id: "sound", title: "Sound and Recording" },
    Part { id: "edit", title: "Snap, Ripple and Razor" },
    Part { id: "name", title: "Storyboard's Name" },
    Part { id: "display", title: "Display" },
    Part { id: "follow", title: "Follow" },
    Part { id: "onion", title: "Onion Skin and Light Table" },
    Part { id: "guides", title: "Guides" },
    Part { id: "clip", title: "Clip" },
    Part { id: "mask", title: "Aspect Mask" },
    Part { id: "pass", title: "Pass" },
    Part { id: "burn", title: "Burn-in" },
    Part { id: "duration", title: "Duration" },
    Part { id: "art", title: "Art Layers" },
    Part { id: "arrange", title: "Arrange" },
    Part { id: "map", title: "Mini Map" },
    Part { id: "keep", title: "Keep Size" },
    Part { id: "logged", title: "What Is Logged" },
    Part { id: "logcopy", title: "Copy and Clear" },
    Part { id: "logfile", title: "Log File" },
    Part { id: "fontsearch", title: "Search" },
    Part { id: "previews", title: "Previews" },
    Part { id: "scriptrun", title: "Run" },
    Part { id: "scriptclear", title: "Clear" },
    Part { id: "brushview", title: "Names and Strokes" },
    Part { id: "brushundo", title: "Undo" },
    Part { id: "brushsearch", title: "Search" },
    Part { id: "libfolders", title: "Folders" },
    Part { id: "libnav", title: "Up, New Folder, Refresh" },
    Part { id: "libsearch", title: "Search" },
    Part { id: "poolnew", title: "New and Bring Back" },
    Part { id: "poolshow", title: "Show" },
    Part { id: "poolcolumns", title: "Columns" },
    Part { id: "poolbin", title: "Bin" },
    Part { id: "inspector", title: "Inspector" },
    Part { id: "disknav", title: "Up and Refresh" },
    Part { id: "diskfavourite", title: "Add to Favourites" },
    Part { id: "diskfolder", title: "Folder" },
    Part { id: "advance", title: "Hold For" },
    Part { id: "reorder", title: "Reorder" },
    Part { id: "groups", title: "Groups" },
    Part { id: "newbin", title: "New Bin" },
    Part { id: "scripts", title: "Script Buttons" },
    Part { id: "notewrite", title: "Write a Note" },
    Part { id: "notedone", title: "Show Done" },
];

/// The parts that may be put in any bar, from its `…` menu, as well as where they start: those
/// that act on the app, not on the panel under the bar. The script buttons start in none: they
/// are put where the user wants them (plan §9.4).
pub const ANYWHERE: [&str; 12] = ["play", "frame", "animate", "edit", "breakdown", "drawings", "marks", "range", "volume", "onion", "art", "scripts"];

/// Those of them that fit in the strip of tools, which is as wide as a tool: made of small
/// buttons, which are laid there one under the other.
pub const IN_COLUMN: [&str; 9] = ["play", "animate", "edit", "breakdown", "marks", "range", "onion", "art", "scripts"];

/// The parts a panel's bar starts with, in its order: none for a panel without a bar.
pub fn of(panel: Panel) -> Vec<Part> {
    let ids: &[&str] = match panel {
        Panel::Timeline => &["play", "animate", "volume", "frame", "marks", "range", "breakdown", "drawings", "edit", "zoom"],
        Panel::Storyboard => {
            &["play", "frame", "animate", "breakdown", "drawings", "shots", "colours", "sound", "edit", "marks", "range", "zoom", "volume", "name"]
        }
        Panel::Viewport => &["display", "zoom", "follow", "onion", "guides", "clip", "mask", "pass", "burn", "duration", "art"],
        Panel::NodeView => &["arrange", "map", "zoom"],
        Panel::TopView | Panel::SideView => &["keep", "zoom"],
        Panel::Log => &["logged", "logcopy", "logfile"],
        Panel::Text => &["fontsearch", "previews"],
        Panel::ScriptConsole => &["scriptrun", "scriptclear"],
        Panel::Notes => &["notewrite", "notedone"],
        Panel::Brushes => &["brushview", "brushundo", "brushsearch"],
        Panel::Library => &["libfolders", "libnav", "libsearch"],
        Panel::Pool => &["poolnew", "poolshow", "poolcolumns", "poolbin", "inspector"],
        Panel::Storage => &["disknav", "diskfavourite", "diskfolder"],
        Panel::Substitution => &["advance", "reorder", "groups"],
        Panel::Bin => &["newbin"],
        _ => &[],
    };
    ids.iter().filter_map(|id| PARTS.iter().find(|part| part.id == *id)).copied().collect()
}

/// How a bar is laid out: the order its parts were put in, where that is not their own,
/// those that are hidden, those in the second row at the top and in the bar at the panel's foot,
/// and those added to it that it does not start with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarLayout {
    pub order: Vec<String>,
    pub hidden: BTreeSet<String>,
    pub below: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub second: BTreeSet<String>,
    pub added: Vec<String>,
}

/// A panel's bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    Top,
    /// Under the one at the top.
    Second,
    /// At the panel's foot.
    Foot,
}

impl Row {
    pub const ALL: [Row; 3] = [Row::Top, Row::Second, Row::Foot];
}

/// A row of a bar as it was drawn: where, its parts from their grips to their ends, and the part
/// that is held by its grip, with whether it is let go.
struct DrawnRow {
    row: Row,
    rect: Rect,
    parts: Vec<(&'static str, Rect)>,
    held: Option<(Part, bool)>,
}

/// What a panel's bars leave of it: the room for what the panel shows, and where the bar at its
/// foot is, if it has one.
pub struct Left {
    pub rest: Rect,
    pub foot: Option<Rect>,
}

/// Where the strip of tools takes parts, as it was last drawn; and a part let go there.
fn column_area() -> Id {
    Id::new("bar parts under the tools")
}
fn column_given() -> Id {
    Id::new("bar part given to the tools")
}

/// The switches of the parts every bar may have, other than Animate and Adjust, which the
/// preferences keep: one set for the app, so that a part switched in one bar is so in all. The
/// app hands it to a timeline before it is shown and takes it back after. All but Loop are
/// kept when the app closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// Playing goes round again at the end.
    pub looping: bool,
    /// The playhead, dragged, is caught by what it comes next to; and a dragged shot's ends.
    pub snap: bool,
    /// What is made longer or shorter moves what comes after it along: the drawings after a
    /// hold, the shots after a shot.
    pub ripple: bool,
    /// A click on a shot's clip splits it there, where it otherwise picks it.
    pub razor: bool,
    /// The size the frames for playback are made at, as a part of the size they are seen.
    pub resolution: PlaybackResolution,
    /// Not a switch, but what *Playback* warns of: of the frames the shot plays, how many fit
    /// in the playback cache, and how many there are, where not all fit. The app says so from
    /// the viewport's cache on every frame of the screen.
    pub short: Option<(u32, u32)>,
}

/// How large the frames for playback are made: the whole size they are seen at, or a half, a
/// third or a quarter of it each way. Smaller frames are made sooner, and more of them fit in
/// the playback cache's memory; they are shown at the same size, softer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackResolution {
    #[default]
    Full,
    Half,
    Third,
    Quarter,
}

impl PlaybackResolution {
    pub const ALL: [PlaybackResolution; 4] = [Self::Full, Self::Half, Self::Third, Self::Quarter];

    /// How many times smaller each way the frames are made.
    pub fn divisor(self) -> u32 {
        match self {
            Self::Full => 1,
            Self::Half => 2,
            Self::Third => 3,
            Self::Quarter => 4,
        }
    }

    /// As the bar's menu shows it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Half => "1/2",
            Self::Third => "1/3",
            Self::Quarter => "1/4",
        }
    }
}

impl Default for Switches {
    fn default() -> Self {
        Switches { looping: false, snap: true, ripple: false, razor: false, resolution: PlaybackResolution::Full, short: None }
    }
}

/// *Playback*: Play or Stop, Loop, the resolution the frames are played at, a warning where
/// they don't all fit in the playback cache, and where the playhead runs along the film, to
/// the start of the shot before and of the next. Returns the command asked for, if one is.
pub fn playback(ui: &mut egui::Ui, switches: &mut Switches, playing: bool, on_film: bool) -> Option<&'static str> {
    let mut asked = None;
    let (icon, hint) = if playing { ("square", "Stop (Enter)\nStops playback.") } else { ("play", "Play (Enter)\nPlays from the playhead.") };
    // At the bars' size, as every other part's buttons: a toolbar's would stand out of the bar.
    if crate::icons::switch(ui, icon, false, hint).clicked() {
        asked = Some("playback.toggle");
    }
    if crate::icons::switch(ui, "loop", switches.looping, "Loop\nRestarts from the first frame after the last.").clicked() {
        switches.looping = !switches.looping;
    }
    let hint = "Playback Resolution\nThe size frames are made at for playback: smaller ones are made sooner and more of them fit in the playback cache.";
    ui.menu_button(switches.resolution.title(), |ui| {
        for resolution in PlaybackResolution::ALL {
            if ui.selectable_label(switches.resolution == resolution, resolution.title()).clicked() {
                switches.resolution = resolution;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(hint);
    if let Some((fit, frames)) = switches.short {
        let amber = Theme::of(ui.ctx()).colour(crate::theme::Role::Warning);
        let hint = format!(
            "Playback Cache Full\nOnly {fit} of the {frames} frames that play fit in the playback cache, so the others are made again each time round. \
             Lower the playback resolution, or give the cache more memory in Settings ▸ Memory and GPU."
        );
        ui.label(egui::RichText::new(format!("Cache {fit}/{frames}")).color(amber)).on_hover_text(hint);
    }
    if on_film {
        if crate::icons::switch(ui, "shot-previous", false, "Previous Shot\nJumps to the start of this shot, or the one before.").clicked() {
            asked = Some("shot.previousCut");
        }
        if crate::icons::switch(ui, "shot-next", false, "Next Shot\nJumps to the start of the next shot.").clicked() {
            asked = Some("shot.nextCut");
        }
    }
    asked
}

/// What *Animate* asked for, if anything; and for the tests, where it drew its buttons.
pub struct Animated {
    pub asked: Option<Asked>,
    #[cfg(test)]
    pub switch: Rect,
    #[cfg(test)]
    pub adjust: Rect,
    #[cfg(test)]
    pub key: Rect,
    #[cfg(test)]
    pub all: Rect,
    #[cfg(test)]
    pub motion: Rect,
    #[cfg(test)]
    pub hold: Rect,
}

/// What *Animate* shows of what is in hand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keying {
    /// Whether the frame has a keyframe of what is in hand: none where nothing that can be
    /// keyed is.
    pub keyed: Option<bool>,
    /// There is something in the tree of what is selected to Key All.
    pub can_key_all: bool,
    /// Whether the keyframes Motion and Hold work on are all held: none where there are none.
    pub held: Option<bool>,
    /// There are keyframes picked to convert to held steps.
    pub can_step: bool,
    /// What the keyframes picked are to *Keyframe Cycle*.
    pub cycled: Cycled,
}

/// *Animate*: the Animate switch, dark red while it is on, as the keyframes it makes are;
/// Adjust beside it; the keyframe on the frame showing, added or taken away, and Key All;
/// Motion and Hold, how the keyframes of the frames picked leave for the next; and a menu
/// with *Convert to Hold* and *Keyframe Cycle*.
pub fn animate(ui: &mut egui::Ui, animate: &mut bool, adjust: &mut bool, keying: Keying) -> Animated {
    let theme = Theme::of(ui.ctx());
    let icon = |name: &str| crate::icons::image(name, crate::icons::BAR, theme.text);
    let red = theme.colour(crate::theme::Role::Animate);
    let button = match *animate {
        true => egui::Button::image(crate::icons::image("animate", crate::icons::BAR, egui::Color32::WHITE)).fill(red),
        false => egui::Button::image(icon("animate")),
    };
    let switch = ui.add(button).on_hover_text(crate::ANIMATE_HINT);
    if switch.clicked() {
        *animate = !*animate;
    }
    let hint = "Adjust\nChanges to a keyframe apply equally to all selected keyframes.";
    let adjusted = ui.add(egui::Button::image(icon("adjust")).selected(*adjust)).on_hover_text(hint);
    if adjusted.clicked() {
        *adjust = !*adjust;
    }
    let on = keying.keyed == Some(true);
    let (label, hint, command) = match on {
        true => ("key-remove", "Remove Keyframe\nRemoves the keyframe on this frame from the selection.", "key.remove"),
        false => ("key-add", "Add Keyframe\nKeys position, rotation, scale and skew of the selection on this frame.", "key.add"),
    };
    let key = ui.add_enabled(keying.keyed.is_some(), egui::Button::image(icon(label)).selected(on)).on_hover_text(hint);
    let mut asked = key.clicked().then_some(Asked::Command(command));
    let hint = "Key All\nCreates keyframes for all keyable properties in their hierarchy.";
    let all = ui.add_enabled(keying.can_key_all, egui::Button::image(icon("key-all"))).on_hover_text(hint);
    if all.clicked() {
        asked = Some(Asked::Command("key.all"));
    }
    let disabled = "Select keyframes, or a frame between two keyframes, first.";
    let hint = "Motion\nSelected keyframes move at a steady rate to the next.";
    let held = keying.held;
    let motion = crate::icons::button_enabled(ui, held.is_some(), "key-motion", held == Some(false), hint, disabled);
    if motion.clicked() {
        asked = Some(Asked::Command("key.motion"));
    }
    let hint = "Hold\nSelected keyframes hold until the next, then jump.";
    let hold = crate::icons::button_enabled(ui, held.is_some(), "key-hold", held == Some(true), hint, disabled);
    if hold.clicked() {
        asked = Some(Asked::Command("key.holdUntilNext"));
    }
    ui.menu_button("⌄", |ui| {
        ui.label("Convert to Hold");
        ui.horizontal(|ui| {
            if let Some(converted) = convert(ui, keying.can_step) {
                asked = Some(converted);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if let Some(cycled) = cycle(ui, keying.cycled) {
                asked = Some(cycled);
            }
        });
    })
    .response
    .on_hover_text("Keyframe Options\nConvert selected keyframes to held steps, or cycle them.");
    Animated {
        asked,
        #[cfg(test)]
        switch: switch.rect,
        #[cfg(test)]
        adjust: adjusted.rect,
        #[cfg(test)]
        key: key.rect,
        #[cfg(test)]
        all: all.rect,
        #[cfg(test)]
        motion: motion.rect,
        #[cfg(test)]
        hold: hold.rect,
    }
}

/// What a part asks of the app, where it is more than one of the app's commands: the app works
/// out from what is picked what it is done to.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// One of the app's commands, or a script's, by its id.
    Command(&'static str),
    /// A command of the project, with its parameters.
    Run(&'static str, serde_json::Value),
    /// A held key every so many frames between the keyframes picked on the page's timeline.
    HoldEvery(u32),
    /// The keyframes picked on the page's timeline cycled so, or with none their cycles
    /// taken away.
    Cycle(Option<iskra_model::CycleKind>),
}

/// What the keyframes picked on the page's timeline are to *Keyframe Cycle*: whether they can
/// be cycled, two or more of one thing or a key of a cycle being picked, and how the cycle
/// they are in repeats, where they are all in one of the same kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cycled {
    pub can: bool,
    pub kind: Option<iskra_model::CycleKind>,
}

/// *Keyframe Cycle*, in Animate's menu: what the keyframes picked do repeated after the last of them, until the
/// next keyframe or the end: *None*, *Loop* or *Ping Pong*. Greyed until two keyframes of one
/// thing, or a keyframe of a cycle, are picked.
pub fn cycle(ui: &mut egui::Ui, cycled: Cycled) -> Option<Asked> {
    use iskra_model::CycleKind;
    let mut asked = None;
    ui.add_enabled_ui(cycled.can, |ui| {
        ui.weak("Cycle").on_hover_text("Cycle\nRepeats selected keyframes until the next keyframe or the shot's end.");
        let kinds = [
            (None, "None", "None\nNo repeat after the last selected keyframe."),
            (Some(CycleKind::Loop), "Loop", "Loop\nRepeats from the first selected keyframe to the last."),
            (Some(CycleKind::PingPong), "Ping Pong", "Ping Pong\nRepeats forward, then backward."),
        ];
        for (kind, title, hint) in kinds {
            let radio = ui.radio(cycled.kind == kind, title).on_hover_text(hint).on_disabled_hover_text("Select two or more keyframes of one item first.");
            if radio.clicked() && cycled.kind != kind {
                asked = Some(Asked::Cycle(kind));
            }
        }
    });
    asked
}

/// *Convert to Hold*, in Animate's menu: a held key every so many frames, typed, between the
/// keyframes picked, as the motion was there. The number is one for every bar.
pub fn convert(ui: &mut egui::Ui, picked: bool) -> Option<Asked> {
    let id = Id::new("convert to hold every");
    let mut every = ui.data(|d| d.get_temp::<u32>(id)).unwrap_or(2);
    let hint =
        if picked { "Convert to Hold\nReplaces the motion between selected keyframes with held keys." } else { "Select keyframes on the timeline first." };
    let hold = ui.add_enabled(picked, egui::Button::new("Hold")).on_hover_text(hint).on_disabled_hover_text(hint);
    ui.add(egui::DragValue::new(&mut every).range(1..=99).suffix(" fr")).on_hover_text("Hold Step\nFrames between held keys: 1 on ones, 2 on twos.");
    ui.data_mut(|d| d.insert_temp(id, every));
    hold.clicked().then_some(Asked::HoldEvery(every))
}

/// *Drawings*: a new drawing on the layer in hand from the frame showing, or a copy of the one
/// exposed there; and how long a new one holds, typed in frames, or with *Whole Shot* until the
/// next drawing or the end of the shot. The number is kept while Whole Shot is on. *Extend*
/// holds the drawing before the playhead on to it, on each layer picked: `extendable` where
/// there is one to hold. Its menu adds a layer to `shot`, of one kind of art: pixels, vector
/// art, or texts to type on with the Text tool; greyed where there is no shot to put it in.
pub fn drawings(ui: &mut egui::Ui, hold: &mut crate::prefs::NewDrawingHold, shot: Option<u64>, layer: bool, extendable: bool) -> Option<Asked> {
    use crate::prefs::NewDrawingHold;
    let mut asked = None;
    ui.add_enabled_ui(shot.is_some(), |ui| {
        let hint = "New Layer\nAdds a bitmap, vector or text layer.";
        crate::icons::menu(ui, "layer-add", hint, |ui| {
            for (title, kind) in [("Bitmap Layer", "bitmap"), ("Vector Layer", "vector"), ("Text Layer", "text")] {
                if let (true, Some(shot)) = (ui.button(title).clicked(), shot) {
                    asked = Some(Asked::Run("layer.new", serde_json::json!({ "shot": shot, "kind": kind })));
                    ui.close();
                }
            }
        })
        .on_disabled_hover_text("Open a shot first.");
    });
    let hint = "New Drawing\nAdds a drawing on the current layer, held for the set frames.";
    if crate::icons::button_enabled(ui, layer, "drawing-new", false, hint, "Select a layer first.").clicked() {
        asked = Some(Asked::Command("drawing.newDrawing"));
    }
    let hint = "Duplicate Drawing\nCopies this frame's drawing so it can be edited separately.";
    if crate::icons::button_enabled(ui, layer, "drawing-duplicate", false, hint, "Select a layer first.").clicked() {
        asked = Some(Asked::Command("drawing.duplicate"));
    }
    let id = Id::new("new drawings hold frames");
    let mut frames = match *hold {
        NewDrawingHold::Frames(frames) => frames,
        NewDrawingHold::ToNext => ui.data(|d| d.get_temp::<u32>(id)).unwrap_or(1),
    };
    let muted = Theme::of(ui.ctx()).text_muted;
    let hint = "Hold For\nFrames a new drawing holds.";
    ui.add(crate::icons::image("hold-for", crate::icons::BAR, muted)).on_hover_text(hint);
    if ui.add(egui::DragValue::new(&mut frames).range(1..=99).suffix(" fr")).on_hover_text(hint).changed() {
        *hold = NewDrawingHold::Frames(frames);
    }
    ui.data_mut(|d| d.insert_temp(id, frames));
    let whole = *hold == NewDrawingHold::ToNext;
    let hint = "Whole Shot\nOn, a new drawing holds until the next drawing or the shot's end. Off, for the set frames.";
    if crate::icons::switch(ui, "whole-shot", whole, hint).clicked() {
        *hold = if whole { NewDrawingHold::Frames(frames) } else { NewDrawingHold::ToNext };
    }
    let hint = "Extend\nHolds the previous drawing over the empty cells up to the playhead, on the selected layers.";
    let disabled = "Put the playhead on an empty cell after a drawing first.";
    if crate::icons::button_enabled(ui, extendable, "extend", false, hint, disabled).clicked() {
        asked = Some(Asked::Command("exposure.extend"));
    }
    asked
}

/// *Frame and Length* over a shot: the playhead's frame as it is, while it plays and is dragged
/// too (the user's of 2026-11-29), in whichever bar it is; and the shot's length, typed, or
/// dragged over: what it is dragged to is held and set when it is let go, as one undo step and
/// not one for every value it passes. The number and the length are as wide as five figures
/// whatever they are, so that the bar stands still as they grow: what a shorter number leaves
/// is room before *Frame*, so the words stay beside their number (the user's, 2026-12-14).
/// `salt` keeps one bar's length being typed apart from another's. Where the length field was
/// drawn, for the tests.
pub fn frame_and_length(ui: &mut egui::Ui, salt: &str, frame: u32, (shot, length): (u64, u32)) -> (Option<Asked>, Rect) {
    let mono = crate::theme::mono(12.0);
    let five = ui.painter().layout_no_wrap("00000".to_string(), mono.clone(), egui::Color32::WHITE).size().x;
    // "Frame 16 of" as one text, so its words and its number stand on one line.
    let (words, colour) = (egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
    let said = |number: &str| {
        let mut job = egui::text::LayoutJob::default();
        job.append("Frame ", 0.0, egui::TextFormat::simple(words.clone(), colour));
        job.append(number, 0.0, egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(mono.clone(), colour) });
        job.append(" of", 0.0, egui::TextFormat::simple(words.clone(), colour));
        job
    };
    let widest = ui.painter().layout_job(said("00000")).size().x;
    let row = vec2(widest, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_width(widest);
        ui.label(said(&(frame + 1).to_string()));
    });
    let id = Id::new((salt, "length being typed"));
    let edit = ui.data(|d| d.get_temp::<u32>(id));
    let mut duration = edit.unwrap_or(length);
    let field = egui::DragValue::new(&mut duration).speed(0.2).range(1..=100_000).update_while_editing(false);
    let size = vec2(five + 12.0, ui.spacing().interact_size.y);
    let typed = ui.scope(|ui| {
        ui.style_mut().override_font_id = Some(mono);
        ui.add_sized(size, field)
    });
    let typed = typed.inner.on_hover_text("Shot Length\nIn frames. Type or drag to change.");
    let edit = if typed.changed() { Some(duration) } else { edit };
    let mut asked = None;
    match edit {
        Some(to) if !typed.dragged() && !typed.has_focus() => {
            ui.data_mut(|d| d.remove::<u32>(id));
            if to != length {
                asked = Some(Asked::Run("shot.setDuration", serde_json::json!({ "shot": shot, "frames": to })));
            }
        }
        Some(to) => {
            ui.data_mut(|d| d.insert_temp(id, to));
        }
        None => {}
    }
    (asked, typed.rect)
}

/// What *Markers* and *Range* set, and where: the shot's on the Animation page, the storyboard's
/// on the Storyboard page.
pub struct Marks {
    /// What they are of: `("shot", id)` or `("storyboard", id)`, the commands' own word.
    pub of: (&'static str, u64),
    /// The playhead's frame, where a marker or an end of the range is put.
    pub frame: u32,
    /// The colour of the marker on that frame, if there is one.
    pub here: Option<[u8; 3]>,
    /// There are an in and an out point to clear.
    pub ranged: bool,
}

impl Marks {
    pub(crate) fn asked(&self, what: &str, mut params: serde_json::Value) -> Asked {
        params[self.of.0] = serde_json::json!(self.of.1);
        let id = match (self.of.0, what) {
            ("shot", "marker") => "shot.setMarker",
            ("shot", _) => "shot.setRange",
            (_, "marker") => "storyboard.setMarker",
            _ => "storyboard.setRange",
        };
        Asked::Run(id, params)
    }
}

/// *Markers*: a marker on the playhead's frame, in the colour picked beside it; and the colour,
/// which a marker on the playhead's frame is given too. The colour is one for every bar.
pub fn markers(ui: &mut egui::Ui, marks: Option<&Marks>) -> Option<Asked> {
    let id = Id::new("new marker colour");
    let colour = ui.data(|d| d.get_temp::<[u8; 3]>(id)).unwrap_or(iskra_model::MARKER_COLOURS[0].1);
    let mut asked = None;
    ui.add_enabled_ui(marks.is_some(), |ui| {
        let hint = "Add Marker\nAdds a marker on the playhead's frame. Name it from its menu on the ruler.";
        if let (true, Some(marks)) = (crate::icons::switch(ui, "marker", false, hint).clicked(), marks) {
            asked = Some(marks.asked("marker", serde_json::json!({ "frame": marks.frame, "colour": colour })));
        }
        let dot = |rgb: [u8; 3]| egui::RichText::new("●").color(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        let hint = "Marker Colour\nFor new markers and the marker on the playhead's frame.";
        ui.menu_button(dot(marks.and_then(|marks| marks.here).unwrap_or(colour)), |ui| {
            for (name, rgb) in iskra_model::MARKER_COLOURS {
                let mut text = egui::text::LayoutJob::default();
                dot(rgb).append_to(&mut text, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                egui::RichText::new(format!("  {name}")).append_to(&mut text, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                if ui.selectable_label(rgb == colour, text).clicked() {
                    ui.data_mut(|d| d.insert_temp(id, rgb));
                    if let Some(marks) = marks.filter(|marks| marks.here.is_some()) {
                        asked = Some(marks.asked("marker", serde_json::json!({ "frame": marks.frame, "colour": rgb })));
                    }
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(hint);
    });
    asked
}

/// *Range*: the playhead's frame as the in or the out point of the stretch that plays and
/// loops, or no stretch: all of it plays.
pub fn range(ui: &mut egui::Ui, marks: Option<&Marks>) -> Option<Asked> {
    let on = marks.is_some();
    let mut asked = None;
    let hint = "Set In Point\nPlayback and loop start at the playhead.";
    if crate::icons::button_enabled(ui, on, "range-in", false, hint, "Open a shot first.").clicked() {
        asked = marks.map(|marks| marks.asked("range", serde_json::json!({ "in": marks.frame })));
    }
    let hint = "Set Out Point\nPlayback and loop end at the playhead.";
    if crate::icons::button_enabled(ui, on, "range-out", false, hint, "Open a shot first.").clicked() {
        asked = marks.map(|marks| marks.asked("range", serde_json::json!({ "out": marks.frame })));
    }
    let ranged = marks.is_some_and(|marks| marks.ranged);
    let hint = "Clear In and Out\nPlays the whole shot.";
    if crate::icons::button_enabled(ui, ranged, "range-clear", false, hint, "No in or out points to clear.").clicked() {
        asked = marks.map(|marks| marks.asked("range", serde_json::json!({ "clear": true })));
    }
    asked
}

/// What *Zoom* was asked: a zoom to go to, in percent, or to fit; and for the tests, where its
/// Fit was drawn.
pub struct Zoomed {
    pub to: Option<f32>,
    pub fit: bool,
    #[cfg(test)]
    pub fit_button: Rect,
}

/// *Zoom*: how near what the panel shows is seen, in percent, on a slider whose steps are each
/// as much again; and *Fit*, which shows all of it. The same in every panel that zooms: `hint`
/// says what its zoom is, and `fit` what fitting shows.
pub fn zoom(ui: &mut egui::Ui, percent: f32, range: std::ops::RangeInclusive<f32>, hint: &str, fit: &str) -> Zoomed {
    // The value is shown whole, and kept as it is: rounding it would change it.
    let mut value = percent;
    let muted = Theme::of(ui.ctx()).text_muted;
    ui.add(crate::icons::image("zoom", crate::icons::BAR, muted)).on_hover_text(hint);
    let slider = egui::Slider::new(&mut value, range).logarithmic(true).suffix("%").custom_formatter(|value, _| format!("{value:.0}"));
    let to = ui.add(slider).on_hover_text(hint).changed().then_some(value);
    let button = crate::icons::switch(ui, "fit", false, fit);
    Zoomed {
        to,
        fit: button.clicked(),
        #[cfg(test)]
        fit_button: button.rect,
    }
}

/// *Edit*: Snap, Ripple, and where the bar is over the storyboard, the Razor.
pub fn edit(ui: &mut egui::Ui, switches: &mut Switches, razor: bool) {
    let hint = "Snap\nThe dragged playhead and shot ends snap to drawings, keyframes, markers and shot ends.";
    if crate::icons::switch(ui, "magnet", switches.snap, hint).clicked() {
        switches.snap = !switches.snap;
    }
    let hint = "Ripple\nOn, changing a length moves what follows. Off, it stays put. Alt on a hold does the opposite.";
    if crate::icons::switch(ui, "ripple", switches.ripple, hint).clicked() {
        switches.ripple = !switches.ripple;
    }
    if razor {
        let hint = "Razor\nOn, a click splits a shot in two. Off, a click selects it.";
        if crate::icons::switch(ui, "razor", switches.razor, hint).clicked() {
            switches.razor = !switches.razor;
        }
    }
}

/// How wide the room for the menu at a bar's right end is, and a part's grip.
const MENU: f32 = 30.0;
const GRIP: f32 = 8.0;

impl BarLayout {
    /// The parts of the bar over `panel`: those it starts with, then those added to it.
    pub fn parts(&self, panel: Panel) -> Vec<Part> {
        let mut parts = of(panel);
        for id in &self.added {
            if let Some(part) = PARTS.iter().find(|part| part.id == id && ANYWHERE.contains(&part.id) && !parts.iter().any(|had| had.id == part.id)) {
                parts.push(*part);
            }
        }
        parts
    }

    /// Show the part `id` in the bar over `panel`: added at the end where it is not one of its
    /// parts, or shown again where it is hidden.
    pub fn add(&mut self, panel: Panel, id: &str) {
        self.hidden.remove(id);
        if ANYWHERE.contains(&id) && !self.parts(panel).iter().any(|part| part.id == id) {
            self.added.push(id.to_string());
        }
    }

    /// Take the part `id`, which was added, out of the bar.
    fn remove(&mut self, id: &str) {
        self.added.retain(|added| added != id);
        self.order.retain(|put| put != id);
        self.hidden.remove(id);
        self.below.remove(id);
        self.second.remove(id);
    }

    /// All of a bar's parts in the order they are in: those that were put somewhere first, as
    /// they were put, then the others in their own order. A part the bar no longer has is
    /// left out, and one that is new comes at the end.
    fn ordered(&self, all: &[Part]) -> Vec<Part> {
        let put = self.order.iter().filter_map(|id| all.iter().find(|part| part.id == id));
        let rest = all.iter().filter(|part| !self.order.iter().any(|id| id == part.id));
        put.chain(rest).copied().collect()
    }

    /// The parts that are shown, in their order.
    pub fn shown(&self, all: &[Part]) -> Vec<Part> {
        self.ordered(all).into_iter().filter(|part| !self.hidden.contains(part.id)).collect()
    }

    /// Which of the panel's bars the part `id` is in.
    fn row_of(&self, id: &str) -> Row {
        if self.below.contains(id) {
            Row::Foot
        } else if self.second.contains(id) {
            Row::Second
        } else {
            Row::Top
        }
    }

    /// The parts that are shown in one of the panel's bars.
    pub fn shown_in(&self, all: &[Part], row: Row) -> Vec<Part> {
        self.shown(all).into_iter().filter(|part| self.row_of(part.id) == row).collect()
    }

    /// Put the part `id` at `index` among the parts that are shown in its bar. Those that are
    /// hidden keep their places after them.
    #[cfg(test)]
    pub fn put(&mut self, all: &[Part], id: &str, index: usize) {
        self.put_in(all, id, self.row_of(id), index);
    }

    /// Put the part `id` in one of the panel's bars, at `index` among the parts shown there. The
    /// second row at the top is the first where that is left with none.
    pub fn put_in(&mut self, all: &[Part], id: &str, row: Row, index: usize) {
        let Some(part) = all.iter().find(|part| part.id == id) else { return };
        let mut ids: Vec<&'static str> = self.shown_in(all, row).iter().map(|part| part.id).filter(|other| *other != id).collect();
        ids.insert(index.min(ids.len()), part.id);
        self.below.remove(id);
        self.second.remove(id);
        match row {
            Row::Top => false,
            Row::Second => self.second.insert(id.to_string()),
            Row::Foot => self.below.insert(id.to_string()),
        };
        let others = Row::ALL.into_iter().filter(|other| *other != row).flat_map(|other| self.shown_in(all, other)).map(|part| part.id);
        let hidden = self.ordered(all).into_iter().map(|part| part.id).filter(|part| self.hidden.contains(*part));
        self.order = ids.iter().copied().chain(others.filter(|other| *other != id)).chain(hidden).map(str::to_string).collect();
        if self.shown_in(all, Row::Top).is_empty() {
            self.second.clear();
        }
    }

    /// Call the part `from` `to`, where it is laid out: a part whose controls went into another.
    pub fn rename(&mut self, from: &str, to: &str) {
        for id in self.order.iter_mut().filter(|id| *id == from) {
            *id = to.to_string();
        }
        for set in [&mut self.hidden, &mut self.below, &mut self.second] {
            if set.remove(from) {
                set.insert(to.to_string());
            }
        }
    }

    /// Where the grip of the part `id` of the bar keyed by `salt` was last drawn.
    #[cfg(test)]
    pub fn grip(ctx: &egui::Context, salt: &str, id: &str) -> Option<Rect> {
        ctx.data(|d| d.get_temp(Id::new((salt, id, "grip"))))
    }

    /// Draw the bars of the panel that `ui` is, each part that is shown by `part`, with its grip
    /// before it, and the menu at the right end: one bar, or with `several` as many of the three
    /// as have parts, in `frame`. What is left of the panel for what it shows is given back.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        salt: &str,
        all: &[Part],
        several: bool,
        frame: egui::Frame,
        mut part: impl FnMut(&mut egui::Ui, &'static str),
    ) -> Left {
        let panel = ui.available_rect_before_wrap();
        let mut drawn: Vec<DrawnRow> = Vec::new();
        let others = [Row::Second, Row::Foot].map(|row| several && !self.shown_in(all, row).is_empty());
        // With every part hidden, the bar at the top is there for its menu.
        if !several || !others.contains(&true) || !self.shown_in(all, Row::Top).is_empty() {
            frame.show(ui, |ui| drawn.push(self.row(ui, salt, all, Row::Top, several, &mut part)));
        }
        if others[0] {
            frame.show(ui, |ui| drawn.push(self.row(ui, salt, all, Row::Second, several, &mut part)));
        }
        let mut rest = ui.available_rect_before_wrap();
        let margin = frame.total_margin();
        let high = drawn.first().map_or(ui.spacing().interact_size.y, |row| row.rect.height());
        let foot = others[1].then(|| {
            let foot = rest.with_min_y((rest.bottom() - high - margin.sum().y).max(rest.top()));
            rest.max.y = foot.top();
            // Its id is its own, not the parent's next, which would be another once the bars over
            // it are more or fewer, and the grip held here would be let go of.
            let mut under = ui.new_child(egui::UiBuilder::new().max_rect(foot).id(Id::new((salt, "foot"))));
            under.set_clip_rect(foot.intersect(ui.clip_rect()));
            under.painter().rect_filled(foot, 0.0, frame.fill);
            frame.show(&mut under, |ui| drawn.push(self.row(ui, salt, all, Row::Foot, several, &mut part)));
            foot
        });
        if let Some((held, let_go)) = drawn.iter().find_map(|row| row.held)
            && let Some(at) = ui.input(|i| i.pointer.latest_pos())
        {
            self.drag(ui, panel, all, several, &drawn, high + margin.sum().y, held, let_go, at);
        }
        Left { rest, foot }
    }

    /// A part being dragged by its grip: its name by the pointer, the bars it can go to outlined,
    /// where it would go; and there it goes, let go. Off the panel it stays where it was, but on
    /// the strip of tools, which takes those that fit it out of the bar.
    #[allow(clippy::too_many_arguments)]
    fn drag(&mut self, ui: &egui::Ui, panel: Rect, all: &[Part], several: bool, drawn: &[DrawnRow], high: f32, held: Part, let_go: bool, at: Pos2) {
        let column = ui.data(|d| d.get_temp::<Rect>(column_area())).filter(|_| IN_COLUMN.contains(&held.id));
        let on_column = column.is_some_and(|column| column.contains(at));
        // Where each bar is, or would be: the frame's margins are part of it.
        let there = |row: Row| drawn.iter().find(|drawn| drawn.row == row).map(|drawn| drawn.rect.expand2(vec2(0.0, (high - drawn.rect.height()) / 2.0)));
        let line = |top: f32| Rect::from_min_size(pos2(panel.left(), top), vec2(panel.width(), high));
        let top = there(Row::Top).unwrap_or(line(panel.top()));
        let places = [
            (Row::Top, top),
            (Row::Second, there(Row::Second).unwrap_or(line(top.bottom()))),
            (Row::Foot, there(Row::Foot).unwrap_or(line(panel.bottom() - high))),
        ];
        let places = &places[..if several { 3 } else { 1 }];
        // The nearest: a little under the first row is still that one, and the lower half of the
        // panel is the foot.
        let row = match several {
            true if at.y > panel.center().y => Row::Foot,
            true if at.y > top.bottom() + high / 3.0 => Row::Second,
            _ => Row::Top,
        };
        let target = places.iter().find(|(place, _)| *place == row).filter(|_| !on_column && panel.expand(high).contains(at));
        let parts = drawn.iter().find(|drawn| drawn.row == row).map_or(&[][..], |drawn| &drawn.parts);
        // Before the first other part whose middle is to the right of the pointer.
        let after: Vec<Rect> = parts.iter().filter(|(id, rect)| *id != held.id && rect.center().x < at.x).map(|(_, rect)| *rect).collect();
        if let_go {
            if let Some((row, _)) = target {
                self.put_in(all, held.id, *row, after.len());
            } else if on_column {
                ui.data_mut(|d| d.insert_temp(column_given(), held.id.to_string()));
                match self.added.iter().any(|id| id == held.id) {
                    true => self.remove(held.id),
                    false => {
                        self.hidden.insert(held.id.to_string());
                    }
                }
            }
            return;
        }
        let accent = Theme::of(ui.ctx()).accent;
        let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("bar places")));
        for place in places.iter().map(|(_, place)| *place).chain(column) {
            over.rect_stroke(place.shrink(1.0), 2.0, Stroke::new(1.0, accent.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        if let Some((_, place)) = target {
            over.rect_filled(*place, 0.0, accent.gamma_multiply(0.25));
            let first = parts.iter().map(|(_, rect)| rect.left()).fold(f32::INFINITY, f32::min);
            let x = after.last().map_or(if first.is_finite() { first } else { place.left() + 4.0 }, |rect| rect.right());
            over.vline(x.clamp(place.left() + 1.0, place.right() - 1.0), place.y_range(), Stroke::new(2.0, accent));
        } else if let Some(column) = column.filter(|_| on_column) {
            over.rect_filled(column, 0.0, accent.gamma_multiply(0.25));
        }
        crate::drag_label(ui.ctx(), held.title);
    }

    /// A part's grip: three dots, across or down, by which it is dragged.
    fn grip_of(ui: &mut egui::Ui, salt: &str, id: &str, size: egui::Vec2, hint: &str) -> (Rect, egui::Response) {
        let theme = Theme::of(ui.ctx());
        let (grip, held) = ui.allocate_exact_size(size, Sense::drag());
        let held = held.on_hover_cursor(CursorIcon::Grab).on_hover_text(hint);
        let colour = if held.dragged() || held.hovered() { theme.accent } else { theme.text_muted.gamma_multiply(0.6) };
        let along = if size.x > size.y { vec2(5.0, 0.0) } else { vec2(0.0, 5.0) };
        for dot in [-1.0, 0.0, 1.0] {
            ui.painter().circle_filled(grip.center() + dot * along, 1.2, colour);
        }
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(Id::new((salt, id, "grip")), grip));
        #[cfg(not(test))]
        let _ = (salt, id);
        (grip, held)
    }

    /// Draw one of a panel's bars.
    fn row(&mut self, ui: &mut egui::Ui, salt: &str, all: &[Part], row: Row, several: bool, part: &mut dyn FnMut(&mut egui::Ui, &'static str)) -> DrawnRow {
        let shown = if several { self.shown_in(all, row) } else { self.shown(all) };
        let (mut parts, mut held) = (Vec::new(), None);
        let rect = ui.horizontal(|ui| {
            let room = (ui.available_width() - MENU).max(40.0);
            let across = egui::ScrollArea::horizontal().id_salt((salt, row)).max_width(room).auto_shrink([false, true]);
            across.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if shown.is_empty() {
                        ui.weak("Drag a part of the bar here");
                    }
                    for shown in shown {
                        let size = vec2(GRIP, ui.spacing().interact_size.y);
                        let (grip, taken) =
                            Self::grip_of(ui, salt, shown.id, size, "Move\nDrag to put this part elsewhere in the panel's bars, or under the tools.");
                        if taken.dragged() || taken.drag_stopped() {
                            held = Some((shown, taken.drag_stopped()));
                        }
                        part(ui, shown.id);
                        parts.push((shown.id, Rect::from_x_y_ranges(grip.left()..=ui.cursor().left(), grip.y_range())));
                        ui.separator();
                    }
                });
            });
            self.menu(ui, salt, all);
        });
        DrawnRow { row, rect: rect.response.rect, parts, held }
    }

    /// The menu at a bar's right end: its parts, shown and hidden, and those that can be added.
    fn menu(&mut self, ui: &mut egui::Ui, salt: &str, all: &[Part]) {
        ui.menu_button("…", |ui| {
            for listed in self.ordered(all) {
                let added = self.added.iter().any(|id| id == listed.id);
                let mut on = !self.hidden.contains(listed.id);
                let hint = if added { "Added to this bar. Untick to remove it." } else { "Shows or hides this part of the bar." };
                if ui.checkbox(&mut on, listed.title).on_hover_text(hint).changed() {
                    match (on, added) {
                        (false, true) => self.remove(listed.id),
                        (true, _) => drop(self.hidden.remove(listed.id)),
                        (false, false) => drop(self.hidden.insert(listed.id.to_string())),
                    }
                }
            }
            // The parts that may go anywhere and are not here yet.
            let more: Vec<Part> = ANYWHERE
                .iter()
                .filter(|id| !all.iter().any(|part| part.id == **id))
                .filter_map(|id| PARTS.iter().find(|part| part.id == *id))
                .copied()
                .collect();
            if !more.is_empty() {
                ui.menu_button("Add Part", |ui| {
                    for part in more {
                        if ui.button(part.title).on_hover_text("Adds it at the end of this bar.").clicked() {
                            self.added.push(part.id.to_string());
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            if ui
                .add_enabled(*self != Self::default(), egui::Button::new("Reset"))
                .on_hover_text("Reset\nRestores all parts in their original order.")
                .clicked()
            {
                *self = Self::default();
                ui.close();
            }
        })
        .response
        .on_hover_text(if salt == Panel::Viewport.title() {
            "Bar Parts\nShow or hide the parts of this bar. Each page has its own."
        } else {
            "Bar Parts\nShow or hide the parts of this bar."
        });
    }

    /// The parts put under the tools, in the strip `ui` is: each under a grip that is dragged up
    /// and down, its buttons one under the other, and last a menu of those that fit. `strip` is
    /// all of the strip, where a part of a panel's bar can be let go.
    pub fn show_column(&mut self, ui: &mut egui::Ui, strip: Rect, mut part: impl FnMut(&mut egui::Ui, &'static str)) {
        const SALT: &str = "Tools";
        let given = ui.data_mut(|d| {
            d.insert_temp(column_area(), strip);
            d.remove_temp::<String>(column_given())
        });
        if let Some(given) = given.filter(|given| IN_COLUMN.contains(&given.as_str()) && !self.added.contains(given)) {
            self.added.push(given);
        }
        let shown: Vec<Part> = self.added.iter().filter_map(|id| PARTS.iter().find(|part| part.id == id && IN_COLUMN.contains(&part.id))).copied().collect();
        let mut drawn: Vec<(&'static str, Rect)> = Vec::new();
        let mut taken: Option<(Part, bool)> = None;
        egui::ScrollArea::vertical().id_salt(SALT).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            let wide = ui.available_width();
            for shown in &shown {
                ui.separator();
                let (grip, held) = Self::grip_of(ui, SALT, shown.id, vec2(wide, GRIP), "Move\nDrag to put this part over or under another.");
                if held.dragged() || held.drag_stopped() {
                    taken = Some((*shown, held.drag_stopped()));
                }
                let inside = ui.push_id(shown.id, |ui| ui.vertical_centered(|ui| part(ui, shown.id)));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(Id::new((SALT, shown.id, "inside")), inside.response.rect));
                drawn.push((shown.id, grip.union(inside.response.rect)));
            }
            ui.separator();
            ui.vertical_centered(|ui| {
                ui.menu_button("…", |ui| {
                    for part in IN_COLUMN.iter().filter_map(|id| PARTS.iter().find(|part| part.id == *id)) {
                        let mut on = self.added.iter().any(|id| id == part.id);
                        if ui.checkbox(&mut on, part.title).on_hover_text("Shows or hides this part of the bars under the tools.").changed() {
                            if on { self.added.push(part.id.to_string()) } else { self.remove(part.id) }
                        }
                    }
                })
                .response
                .on_hover_text("Bar Parts\nPut parts of the panels' bars under the tools. A part dragged here from a bar goes here too.");
            });
        });
        let Some(((held, let_go), at)) = taken.zip(ui.input(|i| i.pointer.latest_pos())) else { return };
        let before: Vec<Rect> = drawn.iter().filter(|(id, rect)| *id != held.id && rect.center().y < at.y).map(|(_, rect)| *rect).collect();
        if !let_go {
            let y = before.last().or(drawn.first().map(|(_, rect)| rect)).map_or(at.y, |rect| if before.is_empty() { rect.top() } else { rect.bottom() });
            let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("bar places")));
            over.hline(strip.x_range(), y, Stroke::new(2.0, Theme::of(ui.ctx()).accent));
            crate::drag_label(ui.ctx(), held.title);
        } else if strip.contains(at) {
            self.added.retain(|id| id != held.id);
            self.added.insert(before.len().min(self.added.len()), held.id.to_string());
        }
    }

    /// Where a part under the tools was drawn: its buttons, under its grip.
    #[cfg(test)]
    pub fn in_column(ctx: &egui::Context, id: &str) -> Option<Rect> {
        ctx.data(|d| d.get_temp(Id::new(("Tools", id, "inside"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARTS: [Part; 4] = [
        Part { id: "play", title: "Playback" },
        Part { id: "marks", title: "Markers" },
        Part { id: "zoom", title: "Zoom" },
        Part { id: "cell", title: "Cell" },
    ];

    #[test]
    fn every_part_is_listed_once_and_every_bar_has_only_listed_parts() {
        let ids: BTreeSet<&str> = super::PARTS.iter().map(|part| part.id).collect();
        assert_eq!(ids.len(), super::PARTS.len(), "an id listed twice");
        let starts = |panel: Panel| match panel {
            Panel::Timeline => 10,
            Panel::Storyboard => 13,
            Panel::Viewport => 11,
            Panel::NodeView | Panel::Substitution => 3,
            Panel::TopView | Panel::SideView => 2,
            Panel::Bin => 1,
            Panel::Log | Panel::Brushes | Panel::Library | Panel::Storage => 3,
            Panel::Pool => 5,
            Panel::Text | Panel::ScriptConsole | Panel::Notes => 2,
            _ => 0,
        };
        for panel in Panel::ALL {
            assert_eq!(of(panel).len(), starts(panel), "{panel:?}");
        }
        // The same part in two bars: the zoom is in six.
        assert_eq!(Panel::ALL.iter().filter(|panel| of(**panel).iter().any(|part| part.id == "zoom")).count(), 6);
    }

    #[test]
    fn the_timelines_have_every_part_that_may_go_anywhere_but_the_viewers_and_the_script_buttons() {
        // An added part is drawn by the app while the timeline is out of it, so it must not
        // need the timeline: only the viewer's parts and the script buttons, which act on the
        // app alone, are added.
        for panel in [Panel::Timeline, Panel::Storyboard] {
            let lacks: Vec<&str> = ANYWHERE.iter().copied().filter(|id| !of(panel).iter().any(|part| part.id == *id)).collect();
            assert_eq!(lacks, ["onion", "art", "scripts"], "{panel:?}");
        }
    }

    #[test]
    fn a_part_added_to_a_bar_comes_after_its_own_and_goes_when_taken_out() {
        let mut layout = BarLayout { added: ["onion", "keep", "play", "onion"].map(str::to_string).to_vec(), ..Default::default() };
        let ids = |layout: &BarLayout| layout.parts(Panel::NodeView).iter().map(|part| part.id).collect::<Vec<_>>();
        // A part of one panel, and one added twice, are not added.
        assert_eq!(ids(&layout), ["arrange", "map", "zoom", "onion", "play"]);
        assert_eq!(layout.parts(Panel::Timeline).iter().filter(|part| part.id == "play").count(), 1, "the timeline's own");
        layout.hidden.insert("onion".to_string());
        layout.remove("onion");
        assert_eq!((ids(&layout), layout.hidden.len()), (vec!["arrange", "map", "zoom", "play"], 0));
        // Added from a panel's tab: once, shown again where it was hidden, and only a part that
        // may go anywhere.
        layout.hidden.insert("zoom".to_string());
        for id in ["scripts", "scripts", "zoom", "keep"] {
            layout.add(Panel::NodeView, id);
        }
        assert_eq!((ids(&layout), layout.hidden.len()), (vec!["arrange", "map", "zoom", "play", "scripts"], 0));
    }

    fn ids(layout: &BarLayout) -> Vec<&'static str> {
        layout.shown(&PARTS).iter().map(|part| part.id).collect()
    }

    #[test]
    fn a_bars_parts_are_hidden_and_put_elsewhere_and_what_is_new_comes_last() {
        let mut layout = BarLayout::default();
        assert_eq!(ids(&layout), ["play", "marks", "zoom", "cell"]);
        // The last part dragged to the front, and the second hidden.
        layout.put(&PARTS, "cell", 0);
        layout.hidden.insert("marks".to_string());
        assert_eq!(ids(&layout), ["cell", "play", "zoom"]);
        // A part put among those that are shown: the hidden one is not counted.
        layout.put(&PARTS, "play", 2);
        assert_eq!(ids(&layout), ["cell", "zoom", "play"]);
        layout.hidden.clear();
        assert_eq!(ids(&layout), ["cell", "zoom", "play", "marks"], "shown again, after those that were put");
        // A layout that names a part the bar has no more, and lacks one it has now.
        let old = BarLayout { order: vec!["zoom".to_string(), "gone".to_string(), "play".to_string()], ..Default::default() };
        assert_eq!(ids(&old), ["zoom", "play", "marks", "cell"]);
    }

    #[test]
    fn a_part_goes_to_the_bar_at_the_foot_and_back() {
        let mut layout = BarLayout::default();
        let row = |layout: &BarLayout, foot| layout.shown_in(&PARTS, if foot { Row::Foot } else { Row::Top }).iter().map(|part| part.id).collect::<Vec<_>>();
        layout.put_in(&PARTS, "zoom", Row::Foot, 0);
        layout.put_in(&PARTS, "play", Row::Foot, 0);
        assert_eq!((row(&layout, false), row(&layout, true)), (vec!["marks", "cell"], vec!["play", "zoom"]));
        // Put within its bar, it stays there.
        layout.put(&PARTS, "play", 5);
        assert_eq!(row(&layout, true), ["zoom", "play"]);
        // Hidden, it is in neither; shown again, in the bar it was in.
        layout.hidden.insert("zoom".to_string());
        assert_eq!(row(&layout, true), ["play"]);
        layout.hidden.clear();
        assert_eq!(row(&layout, true), ["zoom", "play"]);
        layout.put_in(&PARTS, "zoom", Row::Top, 1);
        assert_eq!((row(&layout, false), row(&layout, true)), (vec!["marks", "zoom", "cell"], vec!["play"]));
    }

    #[test]
    fn a_second_row_at_the_top_is_the_first_once_that_is_empty() {
        let mut layout = BarLayout::default();
        let row = |layout: &BarLayout, row| layout.shown_in(&PARTS, row).iter().map(|part| part.id).collect::<Vec<_>>();
        layout.put_in(&PARTS, "zoom", Row::Second, 0);
        layout.put_in(&PARTS, "play", Row::Second, 5);
        assert_eq!((row(&layout, Row::Top), row(&layout, Row::Second)), (vec!["marks", "cell"], vec!["zoom", "play"]));
        layout.put_in(&PARTS, "marks", Row::Foot, 0);
        assert_eq!(row(&layout, Row::Second), ["zoom", "play"]);
        layout.put_in(&PARTS, "cell", Row::Second, 1);
        assert_eq!((row(&layout, Row::Top), row(&layout, Row::Second)), (vec!["zoom", "cell", "play"], vec![]));
        // A layout of before there was a second row is read as it was.
        let old: BarLayout = serde_json::from_str(r#"{"order":["zoom"],"hidden":[],"below":["play"],"added":[]}"#).unwrap();
        assert_eq!((row(&old, Row::Top), row(&old, Row::Foot)), (vec!["zoom", "marks", "cell"], vec!["play"]));
    }

    #[test]
    fn what_fits_under_the_tools_may_go_anywhere() {
        assert!(IN_COLUMN.iter().all(|id| ANYWHERE.contains(id)));
    }
}
