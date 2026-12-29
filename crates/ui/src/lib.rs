//! The Iskra user interface. It is one client of the engine: everything it changes goes through
//! `Session::execute`.

mod bar;
mod bar_parts;
mod boards;
mod bones;
mod breakdown;
mod brushes;
mod buttons;
mod commands;
mod console;
mod controls_view;
mod curves;
mod depth;
mod dialogs;
mod dock;
mod export;
mod export_page;
mod form;
mod harmony;
mod icons;
mod import_animation;
mod imports;
mod items;
pub mod keymap;
mod keys;
mod layout_window;
mod library;
pub mod log;
mod media;
mod menus;
mod nodes;
mod notes;
mod onion;
mod palette;
mod picker;
mod placing;
mod playback;
mod playing;
mod points;
mod poses;
pub mod prefs;
mod preview;
mod print;
mod properties;
mod rename;
mod report;
mod scenes;
mod script_dialog;
mod scripts;
mod select;
mod selection;
mod settings;
mod shortcuts;
mod shots;
mod sound;
mod start;
mod storage;
pub mod stylus;
mod substitution;
mod templates;
mod text_panel;
mod text_tool;
pub mod theme;
mod timeline;
mod timings;
mod tone;
mod trace_preview;
mod view;
mod viewport;
mod viewport_panel;

/// Find the machine's fonts on a thread of their own, so that the first text laid out does not
/// wait for them (plan §4.19).
pub fn find_fonts() {
    std::thread::spawn(|| _ = text_tool::fonts());
}

use std::collections::HashMap;
use std::sync::Arc;

use egui::Color32;
use iskra_engine::{EngineError, Session};
use iskra_model::{ArtLayerKind, LayerId, Node, PegId, Shot, ShotId, Status, StoryboardId, SwatchId, Work};
use serde_json::{Value, json};

use crate::brushes::BrushesPanel;
use crate::commands::Palette;
use crate::curves::Curves;
use crate::dock::{Group, Page, Panel, TabAction, Zone};
use crate::imports::{RigJob, SkinsImport};
use crate::items::{LayersView, Playhead, StoryboardView};
use crate::keymap::{Keymap, Preset};
use crate::library::Library;
use crate::log::{Log, PenLog};
pub use crate::menus::{MenuEntry, MenuNode};
use crate::nodes::NodeView;
use crate::onion::{Display, OnionMode};
use crate::palette::PalettePanel;
use crate::playing::SoundState;
use crate::prefs::Preferences;
use crate::preview::PreviewPanel;
use crate::properties::PropertiesPanel;
use crate::selection::Clipboard;
use crate::stylus::Stylus;
use crate::substitution::Substitution;
use crate::templates::{ApplyTemplate, SaveTemplate};
use crate::theme::Theme;
use crate::timeline::{Action, Timeline, playback_frame};
use crate::viewport::{Tool, Tools, Viewport};

/// The plan's shot resolution presets.
const RESOLUTIONS: [(&str, u32, u32); 4] =
    [("HD 1920 × 1080", 1920, 1080), ("2K DCI 2048 × 1080", 2048, 1080), ("UHD 4K 3840 × 2160", 3840, 2160), ("DCI 4K 4096 × 2160", 4096, 2160)];

/// The size from which a brush file is read on a thread of its own, in bytes: a smaller one
/// is read before the window is drawn again.
const BRUSH_FILE_APART: u64 = 4 << 20;

/// A brush file that is being read apart from the window.
struct BrushReading {
    /// The file's name.
    file: String,
    /// Set to stop the reading at the next brush.
    stop: Arc<std::sync::atomic::AtomicBool>,
    /// How far the reading is, 0 to 1, as the bits of an `f32`.
    progress: Arc<std::sync::atomic::AtomicU32>,
    read: std::sync::mpsc::Receiver<Result<iskra_io::BrushImport, String>>,
}

/// A flip or a quarter turn of the Select tool's selection, about its middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    Across,
    Up,
    Left,
    Right,
}

impl Turn {
    /// Each with its icon, its name and what it does, in the order of the Select tool's buttons.
    const ALL: [(Turn, &'static str, &'static str, &'static str); 4] = [
        (Turn::Across, "flip-across", "Flip Horizontally", "the selection's left and right change places"),
        (Turn::Up, "flip-up", "Flip Vertically", "the selection's top and bottom change places"),
        (Turn::Left, "turn-left", "Rotate 90° Left", "the selection turns a quarter round anticlockwise"),
        (Turn::Right, "turn-right", "Rotate 90° Right", "the selection turns a quarter round clockwise"),
    ];

    /// What it does to a point about the origin, as `[a, b, c, d]` of an affine transform.
    fn linear(self) -> [f64; 4] {
        match self {
            Turn::Across => [-1.0, 0.0, 0.0, 1.0],
            Turn::Up => [1.0, 0.0, 0.0, -1.0],
            // A quarter anticlockwise on the screen, whose y is down: what was to the right goes up.
            Turn::Left => [0.0, -1.0, 1.0, 0.0],
            Turn::Right => [0.0, 1.0, -1.0, 0.0],
        }
    }

    fn command(self) -> &'static str {
        match self {
            Turn::Across => "edit.flipHorizontally",
            Turn::Up => "edit.flipVertically",
            Turn::Left => "edit.rotateLeft",
            Turn::Right => "edit.rotateRight",
        }
    }
}

/// How long a frame made for the playback cache may take, in seconds, before the log says so.
const SLOW_CACHE: f64 = 0.05;
/// How long the pen rests before an autosave that is due is made, in seconds.
const AUTOSAVE_REST: f64 = 1.5;
/// How long after it was due it no longer waits for a rest, only for the pen to lift.
const AUTOSAVE_LATE: f64 = 60.0;

/// The bar along the top of the window with the tool in hand's options. Hidden (the user's
/// word, 2026-10-26): the Tool Properties panel has them. Kept, as it may come back.
const TOOL_OPTIONS_BAR: bool = false;

/// The plan's frame rate presets.
const FRAME_RATES: [i64; 3] = [24, 25, 30];

/// The grey round the camera's frame where the pictures are cut to it: darker than the
/// settings' Dark Grey (the user's word, 2026-10-26).
const CLIPPED_SURROUND: u8 = 36;

pub struct IskraApp {
    pub session: Session,
    pub stylus: Stylus,
    /// What the app did and what went wrong, for the Log panel and a report.
    pub log: Log,
    pen_log: PenLog,
    /// The problem the log has been told of already.
    logged_error: Option<String>,
    viewport: Viewport,
    /// The selection as it was at each state of the history that a move of it went from or
    /// to, by the state's index: an undo or a redo to that state puts it back.
    selection_at: HashMap<usize, (Option<select::Selection>, Vec<(select::Selection, iskra_model::Affine)>)>,
    /// The history's state the viewport was last shown in.
    shown_state: usize,
    /// A piece of a line the Select tool split off, with the step the split is: let go with
    /// nothing done to it, the line is mended, as the split is taken back.
    piece_cut: Option<(usize, select::Selection)>,
    tools: Tools,
    display: Display,
    /// The page that is showing.
    page: Page,
    /// The storyboard the Storyboard page shows. When it is gone, the project's first is used.
    storyboard: Option<StoryboardId>,
    /// The shot being worked on: the one the viewer and the timeline show, on every page.
    /// When it is gone, the storyboard's first shot is used.
    shot: Option<ShotId>,
    storyboard_view: StoryboardView,
    layers_view: LayersView,
    /// The film inside transitions, as pictures of two shots mixed: by the film's frame, with
    /// what each is of (the shots' revisions, the project's look, and what of the shots is
    /// seen and on what: the page's).
    mixes: std::collections::HashMap<u32, ((u64, u64, u64, String), egui::TextureHandle)>,
    /// The shots that a transition under the playhead needs in memory beside the one in hand.
    mixing: Vec<ShotId>,
    notes_view: boards::NotesView,
    cards_view: boards::CardsView,
    /// The storyboard's playhead: a frame of the film. On the Storyboard page it says which
    /// shot and which of its frames are showing; elsewhere `tools.frame` does.
    film_frame: u32,
    /// The playhead is between shots, where the film is black.
    in_gap: bool,
    /// While the shot plays or the playhead is dragged: this page's playhead and the shot's
    /// frame as they were before, which the bars over the timelines and Properties go on
    /// showing until it stops, so that their numbers do not run (the user's word, 2026-10-15).
    /// The bars' frame and length are not held: they say where the playhead is (2026-11-29).
    held: Option<(u32, u32)>,
    /// The playhead and the shot's frame when a button was last pressed, while it is down.
    pressed_at: Option<(u32, u32)>,
    was_held: bool,
    /// The page that was showing in the last frame.
    last_page: Page,
    /// Loop, Snap, Ripple and the Razor: one set for the app, whichever bar they are switched
    /// in (see `bar::Switches`). Animate and Adjust are the preferences'.
    switches: bar::Switches,
    /// The commands the parts of the bars asked for while a panel was drawn, run after it.
    bar_asked: Vec<bar::Asked>,
    /// The master volume being dragged in a bar the app draws, as the timelines keep theirs.
    volume_edit: Option<(u64, f32)>,
    /// The start window, shown in place of the project's until a project is made or opened.
    start: Option<start::StartWindow>,
    /// The bar over the window with the tool's options is shown: as [`TOOL_OPTIONS_BAR`]
    /// says, and in the tests, which click on what it has.
    options_bar: bool,
    /// The name of the board selected on the Storyboard page: in the next shot the playhead
    /// comes to, the board of that name is selected, or none where the shot has none of it.
    /// None once it is let go of, another thing is selected, or the page is left.
    board_named: Option<String>,
    /// The layer that is selected, which the tools draw on. None until the user selects one:
    /// the app takes none by itself (the user's word, 2026-12-26), nor while a peg is selected.
    layer: Option<LayerId>,
    /// The peg that is selected, if one is: the one the Transform tool and the properties panel
    /// work on. One row is selected at a time: a peg holds no drawings, so while one is
    /// selected there is no layer to draw on.
    peg: Option<PegId>,
    /// The shots the Rename Shots window renames, while it is open.
    renaming_shots: Option<Vec<ShotId>>,
    /// Where the Rename Shots window's Rename was drawn, and whether it could be pressed.
    #[cfg(test)]
    rename_shots_button: Option<(egui::Rect, bool)>,
    /// A text field had the focus at the end of the frame before.
    was_typing: bool,
    /// What the Palette panel and the swatch window remember.
    palettes: PalettePanel,
    /// The tool that was in hand when the Eyedropper was taken, to go back to.
    picking_from: Option<Tool>,
    /// The tool that was in hand when the Camera tool was taken, which a click on another
    /// node in the node view takes again.
    before_camera: Option<Tool>,
    /// What was copied last, for a paste to lay.
    clipboard: Clipboard,
    /// The name being typed for the drawing guide in hand.
    guide_name: Option<(iskra_model::GuideId, String)>,
    /// Where the tool's settings are being drawn: in the bar over the viewport, or in the Tool
    /// Properties panel.
    tool_place: form::Place,
    /// The palette in the style the shot is shown in, for the panels that draw with it.
    colours: viewport::Styled,
    /// Why the last command failed, shown in the status bar until the next command.
    error: Option<String>,
    timeline: Timeline,
    curves: Curves,
    substitution: Substitution,
    /// The user's brushes: the brush in hand and their own presets (plan §7.12).
    pub brushes: iskra_drawing::Brushes,
    /// The brushes file and what it holds, once the app has been given its preferences.
    brushes_file: Option<(std::path::PathBuf, iskra_drawing::Brushes)>,
    brushes_panel: BrushesPanel,
    text_panel: text_panel::TextPanel,
    script_console: console::ScriptConsole,
    /// The commands the scripts of the Scripts folder add (plan §9.4).
    scripts: Vec<scripts::Entry>,
    /// The icons of the script buttons, and what is typed to add one.
    button_row: buttons::Row,
    /// The dialog a script asked for, which the window waits on.
    script_dialog: Option<script_dialog::Asking>,
    notes_panel: notes::NotesPanel,
    poses_panel: poses::PosesPanel,
    controls_view: controls_view::ControlsView,
    rename_panel: rename::RenamePanel,
    /// The swatch in hand as it was the last frame: one picked while a box is typed in is the
    /// box's.
    text_swatch: SwatchId,
    /// What a file of brushes that was read or written could not take, while the window that
    /// lists it is open: its title and the list.
    brush_report: Option<(String, Vec<String>)>,
    /// The frames of a shot on which a layer is shown too large for its pixels, for the
    /// timeline to mark, and the shot they are of.
    coarse_frames: Option<(std::sync::Arc<Shot>, std::collections::HashMap<LayerId, Vec<(u32, u32)>>)>,
    /// The Export page: its render settings and its render queue (plan §7.14).
    export: export::ExportPage,
    /// What is heard and what is recorded.
    sound: SoundState,
    /// What the Preview panel shows, and how it plays.
    preview: PreviewPanel,
    /// The window in which the user's own guides are made and changed is open.
    editing_guides: bool,
    nodes: NodeView,
    /// The scene from above and from the side (plan §4.4).
    top_view: depth::DepthView,
    side_view: depth::DepthView,
    library: Library,
    /// A template being dragged out of the Library panel, to be put into the shot.
    library_drag: Option<std::path::PathBuf>,
    /// Where the dock drew the Library panel, when it is showing: nodes dropped there are
    /// saved as a template.
    library_area: Option<egui::Rect>,
    /// The template that is about to be saved, while the little window that asks about it is
    /// open.
    saving_template: Option<SaveTemplate>,
    /// The nodes of the open shot that are picked together, by their ids: in the node view by
    /// a box dragged round them or clicks with Shift held, on the timeline by clicks with
    /// Shift or the command key. What is done to one of them, moving it, grouping it, saving
    /// it to the library, is done to all. The layer or the peg that is drawn on or posed is
    /// selected as before, by a plain click.
    picked: std::collections::BTreeSet<u64>,
    /// The layer and the peg in hand as they were when the timeline's group in hand was taken:
    /// once another is, from anywhere, the group is let go.
    group_with: Option<(Option<LayerId>, Option<PegId>)>,
    /// Where the names of the new projects' resolutions were drawn in Settings.
    #[cfg(test)]
    preset_fields: Vec<egui::Rect>,
    /// What Properties remembers.
    properties: PropertiesPanel,
    /// The template that is about to be applied onto the shot's own nodes, with how.
    applying_template: Option<ApplyTemplate>,
    importing_animation: Option<import_animation::ImportAnimation>,
    /// The file an animation was last imported from.
    animation_file: Option<std::path::PathBuf>,
    /// The shot the Import Animation window duplicated the last time, by name.
    import_duplicate: Option<String>,
    /// Where the colours painted lately were drawn in the brush's bar, for the tests.
    #[cfg(test)]
    recent_chips: Vec<egui::Rect>,
    /// The Make Vector Layer window's pictures of the drawing in hand, painted and traced.
    trace_preview: trace_preview::TracePreview,
    /// The camera's zoom while it is being dragged or typed in the Camera tool's bar.
    zoom_edit: Option<f64>,
    /// What the Media page's panels remember: the bin that is open, the pool's order.
    media: media::Media,
    /// The Media Storage panel: the folder of the disk that is open.
    storage: storage::Storage,
    /// Items of the media pool being dragged, to be put into the bin they are let go on.
    item_drag: Option<Vec<iskra_model::Item>>,
    /// The shots that are about to be sent out, while the window that asks about it is open.
    sending_out: Option<SendOut>,
    /// A shot that is about to be brought back, while the window that shows what would
    /// change is open.
    bringing_back: Option<BringBack>,
    /// While playing: the time playback started (egui's clock, in seconds) and the frame it
    /// started on.
    playing: Option<(f64, u32)>,
    /// Since when the project has had changes that are not in its file (egui's clock, in
    /// seconds).
    unsaved_since: Option<f64>,
    /// When the pen or a button of the mouse was last down, for the autosave to wait for a rest.
    last_down: f64,
    /// The window title as last set.
    title: String,
    /// A shot whose drawings could not be loaded, so that it isn't tried again every frame.
    load_failed: Option<ShotId>,
    pub prefs: Preferences,
    /// The preferences file and what it holds, once the app has been given one.
    prefs_file: Option<(std::path::PathBuf, Preferences)>,
    /// The theme and interface scale that are applied. `None` until the first frame, which
    /// also installs the fonts.
    styled: Option<(Theme, u32)>,
    /// The keymap in use, and the name it was read under.
    keymap: Keymap,
    keymap_name: String,
    /// The keymap's keys on the page that is shown, and which page that is: None, to be
    /// worked out again.
    keys: Keymap,
    keys_of: Option<Page>,
    /// The Settings window's Shortcuts: the page whose keys are shown (None, every page's),
    /// what the list is searched for, the command waiting for a key, and what the last
    /// binding took from other commands.
    shortcut_page: Option<Page>,
    shortcut_search: String,
    shortcut_capture: Option<&'static str>,
    shortcut_note: Option<String>,
    palette: Palette,
    /// A panel's tab being dragged to another place in the dock.
    tab_drag: Option<Panel>,
    /// Only the viewport is shown, for a clear view of the drawing.
    view_only: bool,
    /// The menus are shown by the system, in a bar of its own (macOS): the window has none.
    system_menus: bool,
    /// What the menus list that is read from the disk.
    listed: menus::Listed,
    /// Where the bottom strip's menu of shots was drawn.
    #[cfg(test)]
    shot_menu: Option<egui::Rect>,
    /// Where the bottom strip's list of shots was last shown, and how tall all of it is.
    #[cfg(test)]
    shot_menu_list: Option<(egui::Rect, f32)>,
    /// A frame for the playback cache was slow to make: since when, and the slowest since.
    slow_cache: Option<(f64, f64)>,
    /// How the playback that is going goes, for the log when it stops.
    played: Option<log::Playback>,
    /// A brush file that is being read on a thread of its own.
    brush_reading: Option<BrushReading>,
    /// The name being typed for a workspace to save, while its little window is open.
    naming_workspace: Option<String>,
    /// The About window is open.
    about_open: bool,
    /// The Storyboard PDF window.
    print: print::PrintWindow,
    /// The Storyboard Report window, and the file it is writing.
    report: report::ReportWindow,
    /// The Export Layout window, and the files it is writing.
    layout_window: layout_window::LayoutWindow,
    /// The Make Vector Art window, open with its settings, and whether it traces every
    /// drawing of the layer or the one shown (plan §4.16, step 9).
    pub(crate) tracing: Option<iskra_drawing::Trace>,
    /// The Import Rig window, while it is open: the drawing converter and the scene file, as
    /// typed or browsed to.
    pub(crate) importing_rig: Option<(String, String)>,
    /// A character file all of whose parts are in skins, while the user is asked which skin is
    /// the day one: the file, and the skins' names.
    pub(crate) day_skin: Option<(std::path::PathBuf, Vec<String>)>,
    /// The Import Skins window, while it is open.
    pub(crate) importing_skins: Option<SkinsImport>,
    /// Where the Import Skins window's Import button was drawn.
    #[cfg(test)]
    skins_import_button: Option<egui::Rect>,
    /// The drawings of a rig's scene being made pictures of, on a thread of their own, before
    /// the rig is brought in.
    rig_job: Option<RigJob>,
    /// How large the Import Rig window was drawn.
    #[cfg(test)]
    rig_window_size: Option<egui::Vec2>,
    #[cfg(test)]
    rig_window_fits: bool,
    /// How far the Import Rig window's Cancel button is from its right edge, and how wide its
    /// Scene field is.
    #[cfg(test)]
    rig_window_gaps: [f32; 2],
    /// The Settings window is open, at this section.
    settings: Option<settings::Section>,
    /// The master volume while it is dragged in the Settings window.
    settings_volume: Option<(u64, f32)>,
    /// The graphics cards found when the app started, and what it draws with.
    graphics: settings::Graphics,
    /// The machine's memory in bytes, all and free, and when it was read.
    system_memory: Option<(std::time::Instant, u64, u64)>,
    /// The Export page's Mute: its film plays silently.
    muted: bool,
    /// The pass the Export page's viewer shows, by its name; `None` for Final.
    export_pass: Option<String>,
    /// The Export page's Loop, apart from the timelines'.
    export_looping: bool,
    /// Where the Export page's line of the whole film and its controls were drawn.
    #[cfg(test)]
    export_line: Option<egui::Rect>,
    #[cfg(test)]
    export_reading: Option<(egui::Rect, String)>,
    /// Where the Settings window drew each section's name in its list.
    #[cfg(test)]
    settings_sections: Vec<(settings::Section, egui::Rect)>,
    /// Where the Settings window's Interface drew each colour's swatch.
    #[cfg(test)]
    colour_rows: Vec<(theme::Role, egui::Rect)>,
    /// Where each command's key is in the Settings window's Shortcuts, as last drawn.
    #[cfg(test)]
    shortcut_rows: Vec<(&'static str, egui::Rect)>,
    /// Where the dock drew each panel's tab and each group's content.
    #[cfg(test)]
    dock_drawn: (Vec<(Panel, egui::Rect)>, Vec<Group>),
    /// Where the Bones tool's bar drew its Add Bones switch.
    #[cfg(test)]
    add_bones_switch: Option<egui::Rect>,
    /// Where the viewer's bar drew its Fit button.
    #[cfg(test)]
    fit_button: Option<egui::Rect>,
    /// Where the viewer's bar drew its Onion Skin and Light Table switches.
    #[cfg(test)]
    onion_buttons: Option<[egui::Rect; 2]>,
    /// Where the viewer's Art Layers part drew All, Over, Line and Colour.
    #[cfg(test)]
    art_buttons: Vec<egui::Rect>,
    /// Where the bar at the viewer's foot was drawn, while it is.
    #[cfg(test)]
    viewport_foot: Option<egui::Rect>,
    /// Where the point editor's list of brushes to lay drew each, and its menu in the bar.
    #[cfg(test)]
    lay_buttons: Vec<(String, egui::Rect)>,
    #[cfg(test)]
    lay_menu: Option<egui::Rect>,
    /// Where the viewer's bar drew its Guides and Aspect Mask menus.
    #[cfg(test)]
    guides_menu: Option<egui::Rect>,
    #[cfg(test)]
    mask_menu: Option<egui::Rect>,
    /// Where the viewer's bar drew its Clip switch.
    #[cfg(test)]
    clip_button: Option<egui::Rect>,
    /// The key of Deselect was free to be pressed as this frame began: it is taken at the end
    /// of the frame, if nothing else had a use for it.
    deselecting: Option<keymap::Chord>,
    /// Bones or a curve taken in hand by their row or box, with the layer that selected:
    /// while that layer is still the one in hand, the onion skin and the light table show all
    /// the bones move.
    bones_in_hand: Option<(iskra_model::DeformerId, LayerId)>,
    /// How large the window was a frame ago, and where its outer corner was, in the
    /// system's points.
    window_seen: Option<([f32; 2], Option<[f32; 2]>)>,
    /// The window put where it was left: the frames still to wait for it to be there. Where
    /// it is not, on the display it was on, it is centred.
    placing: Option<u32>,
    /// Where the strip at the foot of the window drew each page's icon.
    #[cfg(test)]
    page_icons: Vec<(Page, egui::Rect)>,
    /// The project's file as it was a frame ago, to notice a project that was opened or saved
    /// under another name.
    last_file: Option<std::path::PathBuf>,
}

/// Shots about to be sent out (plan §7.2a): what the window that asks about it holds.
struct SendOut {
    shots: Vec<ShotId>,
    folder: std::path::PathBuf,
    /// Who gets them, as typed.
    to: String,
    /// Why the last try failed.
    problem: Option<String>,
}

/// A shot about to be brought back: the file, the shot it is of, and what would change.
struct BringBack {
    path: std::path::PathBuf,
    shot: ShotId,
    name: String,
    /// Whom the file says it was sent to.
    to: String,
    differences: Vec<String>,
    problem: Option<String>,
}

/// Show `text` beside the pointer: the name of what is being dragged from one panel to another.
pub(crate) fn drag_label(ctx: &egui::Context, text: &str) {
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let theme = Theme::of(ctx);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("dragged")));
    let name = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(12.0), theme.text);
    let around = egui::Rect::from_min_size(pos + egui::vec2(12.0, 12.0), name.size()).expand2(egui::vec2(6.0, 3.0));
    painter.rect(around, 4.0, theme.surface_raised, egui::Stroke::new(1.0, theme.accent), egui::StrokeKind::Inside);
    painter.galley(around.min + egui::vec2(6.0, 3.0), name, theme.text);
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
}

/// The side of a page's icon in the strip at the foot of the window: twice a toolbar icon's.
const PAGE_ICON: f32 = 32.0;

/// How many project files *File ▸ Open Recent* remembers.
const RECENT_FILES: usize = 10;

/// What the Animate switch does, for where it is shown.
pub(crate) const ANIMATE_HINT: &str = "Animate (Auto-Key)\nOn, changes create keyframes on the current frame. Off, changes apply to all frames.";

/// How many colours painted on free colour lately are kept to take again.
const RECENT_COLOURS: usize = 8;

/// The commands that can make a drawing, and so take the user's hold for new drawings.
const MAKES_A_DRAWING: [&str; 6] = ["drawing.newDrawing", "drawing.stroke", "drawing.shape", "drawing.mix", "drawing.paste", "text.add"];

/// The id of the command that quits the app.
pub const QUIT: &str = "app.quit";
/// The id of *About Iskra*, which the system's menu bar puts in the app's menu.
pub const ABOUT: &str = "app.about";
/// The id of *Settings…*, which the system's menu bar puts in the app's menu.
pub const SETTINGS: &str = "app.settings";
/// The id of *New Instance*, which starts another instance of the app: in the File menu, and
/// on macOS in the Dock's menu of the app's icon too.
pub const NEW_INSTANCE: &str = "app.newInstance";

/// How many frames a window put where it was left is waited for, to be there.
const PLACING_FRAMES: u32 = 10;

/// Put the window of the inner size `size` (in the interface's points) in the middle of the
/// main display, as the start window was. Its display's size is taken for the main one's,
/// whose corner is at the origin.
fn centre_window(ctx: &egui::Context, size: egui::Vec2) {
    let (inner, outer, display) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect, i.viewport().monitor_size));
    let frame = inner.zip(outer).map_or(egui::Vec2::ZERO, |(inner, outer)| outer.size() - inner.size());
    if let Some(display) = display {
        let corner = ((display - size - frame) / 2.0).max(egui::Vec2::ZERO);
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(corner.to_pos2()));
    }
}

/// Draw with `draw` in `ui`, keeping inside it what egui draws of its own meanwhile over the
/// whole window, as the warning that two widgets have the same id.
fn debug_kept_inside<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (area, debug) = (ui.max_rect().intersect(ui.clip_rect()), egui::LayerId::debug());
    let start = ui.ctx().graphics(|layers| layers.get(debug).map_or(0, |shapes| shapes.next_idx().0));
    let drawn = draw(ui);
    ui.ctx().graphics_mut(|layers| {
        let shapes = layers.entry(debug);
        for idx in start..shapes.next_idx().0 {
            shapes.mutate_shape(egui::layers::ShapeIdx(idx), |shape| shape.clip_rect = shape.clip_rect.intersect(area));
        }
    });
    drawn
}

impl IskraApp {
    pub fn new(mut session: Session) -> Self {
        iskra_script::install(&mut session);
        Self {
            session,
            stylus: Stylus::default(),
            log: Log::default(),
            pen_log: PenLog::default(),
            logged_error: None,
            viewport: Viewport::default(),
            selection_at: HashMap::new(),
            shown_state: 0,
            piece_cut: None,
            tools: Tools::default(),
            display: Display::default(),
            page: Page::Animation,
            storyboard: None,
            shot: None,
            storyboard_view: StoryboardView::default(),
            layers_view: LayersView::default(),
            mixes: std::collections::HashMap::new(),
            mixing: Vec::new(),
            notes_view: boards::NotesView::default(),
            cards_view: boards::CardsView::default(),
            film_frame: 0,
            held: None,
            pressed_at: None,
            was_held: false,
            in_gap: false,
            board_named: None,
            last_page: Page::Animation,
            switches: Default::default(),
            bar_asked: Vec::new(),
            volume_edit: None,
            options_bar: TOOL_OPTIONS_BAR,
            start: None,
            layer: None,
            peg: None,
            was_typing: false,
            renaming_shots: None,
            #[cfg(test)]
            rename_shots_button: None,
            palettes: PalettePanel::default(),
            picking_from: None,
            before_camera: None,
            clipboard: Clipboard::default(),
            guide_name: None,
            tool_place: form::Place::Bar,
            colours: viewport::Styled::default(),
            error: None,
            timeline: Timeline::default(),
            curves: Curves::default(),
            substitution: Substitution::default(),
            brushes: iskra_drawing::Brushes::default(),
            brushes_file: None,
            brushes_panel: BrushesPanel::default(),
            text_panel: text_panel::TextPanel::default(),
            script_console: console::ScriptConsole::default(),
            scripts: Vec::new(),
            button_row: buttons::Row::default(),
            script_dialog: None,
            notes_panel: notes::NotesPanel::default(),
            poses_panel: poses::PosesPanel::default(),
            controls_view: controls_view::ControlsView::default(),
            rename_panel: rename::RenamePanel::default(),
            text_swatch: SwatchId(1),
            brush_report: None,
            editing_guides: false,
            export: export::ExportPage::default(),
            sound: SoundState::default(),
            preview: PreviewPanel::default(),
            coarse_frames: None,
            nodes: NodeView::default(),
            top_view: depth::DepthView::new(depth::From::Above),
            side_view: depth::DepthView::new(depth::From::TheSide),
            library: Library::default(),
            library_drag: None,
            library_area: None,
            saving_template: None,
            picked: Default::default(),
            group_with: None,
            #[cfg(test)]
            preset_fields: Vec::new(),
            properties: PropertiesPanel::default(),
            applying_template: None,
            importing_animation: None,
            animation_file: None,
            import_duplicate: None,
            trace_preview: Default::default(),
            #[cfg(test)]
            recent_chips: Vec::new(),
            zoom_edit: None,
            media: media::Media::default(),
            storage: storage::Storage::default(),
            item_drag: None,
            sending_out: None,
            bringing_back: None,
            playing: None,
            unsaved_since: None,
            last_down: f64::NEG_INFINITY,
            title: String::new(),
            load_failed: None,
            prefs: Preferences::default(),
            prefs_file: None,
            styled: None,
            keymap: Keymap::preset(Preset::Harmony),
            keymap_name: Preset::Harmony.name().to_string(),
            keys: Keymap::preset(Preset::Harmony),
            keys_of: None,
            shortcut_page: None,
            shortcut_search: String::new(),
            shortcut_capture: None,
            shortcut_note: None,
            palette: Palette::default(),
            tab_drag: None,
            view_only: false,
            system_menus: false,
            listed: menus::Listed::default(),
            #[cfg(test)]
            shot_menu: None,
            #[cfg(test)]
            shot_menu_list: None,
            slow_cache: None,
            played: None,
            brush_reading: None,
            naming_workspace: None,
            about_open: false,
            print: print::PrintWindow::default(),
            report: report::ReportWindow::default(),
            layout_window: layout_window::LayoutWindow::default(),
            tracing: None,
            importing_rig: None,
            day_skin: None,
            importing_skins: None,
            #[cfg(test)]
            skins_import_button: None,
            rig_job: None,
            #[cfg(test)]
            rig_window_size: None,
            #[cfg(test)]
            rig_window_fits: false,
            #[cfg(test)]
            rig_window_gaps: [f32::INFINITY; 2],
            settings: None,
            settings_volume: None,
            graphics: settings::Graphics::default(),
            system_memory: None,
            muted: false,
            export_pass: None,
            export_looping: false,
            #[cfg(test)]
            export_line: None,
            #[cfg(test)]
            export_reading: None,
            #[cfg(test)]
            settings_sections: Vec::new(),
            #[cfg(test)]
            colour_rows: Vec::new(),
            #[cfg(test)]
            shortcut_rows: Vec::new(),
            #[cfg(test)]
            dock_drawn: Default::default(),
            window_seen: None,
            placing: None,
            deselecting: None,
            bones_in_hand: None,
            #[cfg(test)]
            add_bones_switch: None,
            #[cfg(test)]
            fit_button: None,
            #[cfg(test)]
            onion_buttons: None,
            #[cfg(test)]
            art_buttons: Vec::new(),
            #[cfg(test)]
            viewport_foot: None,
            #[cfg(test)]
            lay_buttons: Vec::new(),
            #[cfg(test)]
            lay_menu: None,
            #[cfg(test)]
            guides_menu: None,
            #[cfg(test)]
            mask_menu: None,
            #[cfg(test)]
            clip_button: None,
            #[cfg(test)]
            page_icons: Vec::new(),
            last_file: None,
        }
    }

    /// Make frames on the window's graphics card: with this, a shot that plays is shown from
    /// frames the GPU compositor made and keeps (plan §4.3). `device`, `queue` and `renderer`
    /// are the window's own.
    /// Write to `log` from here on: the desktop app's, begun before there was a window.
    pub fn with_log(mut self, log: Log) -> Self {
        self.log = log;
        self
    }

    pub fn with_gpu(mut self, device: wgpu::Device, queue: wgpu::Queue, renderer: std::sync::Arc<egui::mutex::RwLock<egui_wgpu::Renderer>>) -> Self {
        let mut cache = playback::FrameCache::new(iskra_gpu::Compositor::new(device, queue), renderer);
        cache.budget = (self.prefs.playback_memory.max(1) as usize) << 20;
        self.viewport.cache = Some(cache);
        self
    }

    /// The graphics cards that were found, by name, and the one the window is drawn with, as
    /// the Settings window lists them.
    pub fn with_cards(mut self, found: Vec<String>, in_use: String) -> Self {
        self.graphics.cards = found;
        self.graphics.in_use = Some(in_use);
        self
    }

    /// Whether the window wants every key for itself: while a command in the Settings window
    /// waits for the key it is to have.
    pub fn wants_keys(&self) -> bool {
        self.shortcut_capture.is_some()
    }

    /// The player the sound output asks for samples.
    pub fn player(&self) -> std::sync::Arc<iskra_audio::Player> {
        self.sound.player.clone()
    }

    /// What a sound input feeds while a take is recorded. It says when it wants one open.
    pub fn recorder(&self) -> std::sync::Arc<iskra_audio::Recorder> {
        self.sound.recorder.clone()
    }

    /// Start recording sound from the playhead on. The take goes into the project's Audio
    /// folder, so the project has to have a file.
    fn start_recording(&mut self, ctx: &egui::Context, play: bool) {
        if self.session.path().is_none() {
            self.error = Some("Save the project first: a recording is kept in its Audio folder".to_string());
            return;
        }
        self.sound.recorder.start();
        self.sound.recording_from = Some(self.film_frame);
        if play && self.playing.is_none() {
            self.toggle_play(ctx);
        }
    }

    /// End the take: write it as a WAV file into the project's Audio folder, bring that in
    /// as a sound, and lay it under the shots from the frame the take was started on.
    fn stop_recording(&mut self) {
        let (Some(from), Some(take)) = (self.sound.recording_from.take(), self.sound.recorder.stop()) else { return };
        if self.playing.take().is_some() {
            self.sound.player.stop();
        }
        let (Some(folder), Some(storyboard)) = (self.session.path().and_then(|file| file.parent()).map(|folder| folder.join("Audio")), self.storyboard) else {
            return;
        };
        if take.samples.is_empty() {
            self.error = Some("Nothing was heard: the take is empty".to_string());
            return;
        }
        // The first name that no file has.
        let path = (1u32..)
            .map(|number| folder.join(format!("Recording_{number:02}.wav")))
            .find(|path| !path.exists())
            .unwrap_or_else(|| folder.join("Recording.wav"));
        let written = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, iskra_audio::write_wav16(&take.samples, take.channels, take.rate)));
        if let Err(why) = written {
            self.error = Some(format!("{}: {why}", path.display()));
            return;
        }
        let media = self.run_for("media.import", json!({ "paths": [path] })).and_then(|made| made["media"][0].as_u64());
        if let Some(media) = media {
            self.run("sound.place", json!({ "storyboard": storyboard.0, "media": media, "start": from }));
        }
    }

    /// A sound output is open and asks [`IskraApp::player`] for samples: what plays is heard.
    pub fn with_sound(mut self) -> Self {
        self.sound.open = true;
        self
    }

    /// Listen to a sound item from its start, or stop listening to it.
    fn listen(&mut self, media: iskra_model::MediaId) {
        if self.sound.listening.take() == Some(media) {
            self.sound.player.stop();
            return;
        }
        if !self.sound.open {
            self.error = Some("No sound output is open on this machine, so nothing can be heard.".to_string());
            return;
        }
        let project = self.session.project().clone();
        let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
        let Some(item) = project.media(media) else { return };
        let Some(sound) = self.sound.files.get(item, folder.as_deref()) else {
            self.error = Some(format!("{} could not be read", item.file(folder.as_deref()).display()));
            return;
        };
        self.stop_preview();
        (self.playing, self.sound.heard) = (None, None);
        let length = sound.seconds();
        self.sound.player.set_clips(vec![iskra_audio::Clip { sound, start: 0.0, offset: 0.0, length, gain: 1.0 }]);
        self.sound.player.play(0.0);
        self.sound.listening = Some(media);
    }

    /// Read the user's preferences from the file at `path`, and keep them saved there.
    pub fn with_preferences(mut self, path: std::path::PathBuf) -> Self {
        self.prefs = Preferences::load(&path);
        self.prefs.animate = self.prefs.animate_at_start;
        // Without workspace changes kept, each start opens the pages as they were fixed.
        if let Some(fixed) = self.prefs.fixed_layouts.clone().filter(|_| !self.prefs.keep_layouts) {
            self.prefs.layouts = fixed;
        }
        iskra_render::set_shared_budget((self.prefs.effect_memory.max(1) as usize) << 20);
        self.graphics.started = (self.prefs.graphics_backend, self.prefs.graphics_card.clone());
        self.tools.art = if self.prefs.colour_art { ArtLayerKind::ColourArt } else { ArtLayerKind::LineArt };
        self.tools.free = self.prefs.free_colour;
        (self.switches.snap, self.switches.ripple, self.switches.razor) = (self.prefs.snap, self.prefs.ripple, self.prefs.razor);
        self.switches.resolution = self.prefs.playback_resolution;
        (self.preview.bar.looping, self.preview.bar.muted) = (self.prefs.preview_looping, self.prefs.preview_muted);
        self.media.widths = self.prefs.pool_widths.clone();
        self.export.game.warnings_hidden = self.prefs.game_warnings_hidden;
        self.tools.surface = self.prefs.brush_surface;
        self.tools.peg_select = self.prefs.peg_select;
        (self.display.shown_art, self.display.shown_art_all) = (self.prefs.shown_art, self.prefs.shown_art_all);
        let onion = self.prefs.onion;
        (self.display.before, self.display.after, self.display.opacity) = (onion.before, onion.after, onion.opacity);
        (self.display.line_art_only, self.display.outline, self.display.mode) = (onion.line_art_only, onion.outline, onion.mode);
        self.display.place = onion.place;
        // The brushes are the user's too, in a file of their own: they can be large.
        let brushes = path.with_file_name("brushes.json");
        self.brushes = iskra_drawing::Brushes::load(&brushes);
        self.brushes_file = Some((brushes, self.brushes.clone()));
        self.prefs_file = Some((path, self.prefs.clone()));
        self.take_kept_guide();
        self.take_kept_game();
        self.reload_scripts();
        self
    }

    /// Take in hand the drawing guide that was in hand when the open project was last worked
    /// on, as the preferences keep it. A guide the project no longer has is never in hand:
    /// [`IskraApp::guide_in_hand`] looks for it in the shot.
    fn take_kept_guide(&mut self) {
        let kept = self.prefs.guide_in_hand.as_ref().filter(|(file, _)| self.session.path() == Some(file.as_path()));
        self.viewport.guide = kept.map(|(_, guide)| iskra_model::GuideId(*guide));
        self.viewport.guide_off = self.prefs.guide_off && self.viewport.guide.is_some();
    }

    /// Set the Export page's Game tab, and where renders go, as they were last set for the open
    /// project: as they start, for one they were not set for.
    fn take_kept_game(&mut self) {
        let kept = self.session.path().and_then(|file| self.prefs.game_exports.get(file)).cloned();
        self.export.take_game_kept(kept.unwrap_or_default());
    }

    /// Start on the Media page, where the project's shots and files are, and not in a shot:
    /// nothing of a shot is drawn or made ready for playing until one is gone into. Not if
    /// the user has taken that page out of the bar.
    /// Show the start window first, as when the app is opened from its icon: a new project
    /// or a recent one, before the project's window.
    pub fn with_start_window(mut self) -> Self {
        self.start = Some(start::StartWindow::new(&self.prefs.new_project));
        self
    }

    /// Open the project file at `path` first, as when the app is opened by one.
    pub fn with_file(mut self, path: &std::path::Path) -> Self {
        self.open_file(path);
        self
    }

    /// The start window's new project: made, given its resolution and frame rate, and saved
    /// in a folder of its name in `folder`. What was chosen is what the window offers next.
    fn create_project(&mut self, name: &str, folder: &std::path::Path, width: u32, height: u32, frame_rate: u32) {
        let new = &mut self.prefs.new_project;
        (new.folder, new.width, new.height, new.frame_rate) = (Some(folder.to_path_buf()), width, height, frame_rate);
        self.run("file.new", Value::Null);
        self.run("project.setResolution", json!({ "width": width, "height": height }));
        self.run("project.setFrameRate", json!({ "num": frame_rate }));
        if let Err(why) = std::fs::create_dir_all(folder) {
            self.error = Some(format!("the folder {} could not be made: {why}", folder.display()));
        } else {
            self.save_project_as(&folder.join(format!("{name}.iskra")));
        }
        self.opened();
        self.viewport.fit();
    }

    /// The start window, while it is shown: what it asks for is done, and it goes.
    fn start_window(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(window) = self.start.as_mut() else { return false };
        let recent = self.prefs.recent_files.clone();
        if let Some(action) = window.show(ui, &self.prefs.new_project, &recent) {
            self.start_asked(ui.ctx(), action);
        }
        true
    }

    /// What the start window asked for: the app's window grows into the project's.
    fn start_asked(&mut self, ctx: &egui::Context, action: start::Action) {
        match action {
            start::Action::Quit => self.quit(ctx),
            // The system's dialog, which blocks: not in the tests, which say what was picked.
            start::Action::Browse => {
                #[cfg(not(test))]
                let picked = dialogs::open_project();
                #[cfg(test)]
                let picked = self.start.as_mut().and_then(|window| window.browsed.take());
                if let Some(path) = picked {
                    self.start_asked(ctx, start::Action::Open(path));
                }
            }
            start::Action::Open(path) => {
                self.start = None;
                self.grow_window(ctx);
                self.open_file(&path);
            }
            // A project of that name is in that folder already: it is not saved over.
            start::Action::Create { name, folder, .. } if folder.join(&name).join(format!("{name}.iskra")).exists() => {
                if let Some(window) = self.start.as_mut() {
                    window.problem = Some(format!("{name} is in that folder already: open it from Recent Projects, or give the new one another name"));
                }
            }
            start::Action::Create { name, folder, width, height, frame_rate } => {
                self.start = None;
                self.grow_window(ctx);
                self.create_project(&name, &folder, width, height, frame_rate);
            }
        }
    }

    /// The window, which was the start window, made the project's: as large as the
    /// preferences say, or maximised, resizable again, and where it was left.
    fn grow_window(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand as Command;
        let points = |[x, y]: [f32; 2]| egui::vec2(x, y) / ctx.zoom_factor();
        let size = points(self.prefs.opening_size());
        ctx.send_viewport_cmd(Command::Resizable(true));
        ctx.send_viewport_cmd(Command::EnableButtons { close: true, minimized: true, maximize: true });
        ctx.send_viewport_cmd(Command::MinInnerSize(points(prefs::WINDOW_SMALLEST)));
        ctx.send_viewport_cmd(Command::InnerSize(size));
        match self.prefs.opening_position() {
            Some(corner) => {
                ctx.send_viewport_cmd(Command::OuterPosition(points(corner).to_pos2()));
                self.placed_where_left();
            }
            None => centre_window(ctx, size),
        }
        if self.prefs.window_maximized {
            ctx.send_viewport_cmd(Command::Maximized(true));
        }
    }

    /// The window was opened where it was left, if that is known: see that it is there, on
    /// the display it was on. Not when it is maximised, which fills a display whatever.
    pub fn placed_where_left(&mut self) {
        let wanted = self.prefs.opening_position().is_some() && !self.prefs.window_maximized;
        self.placing = wanted.then_some(PLACING_FRAMES);
    }

    pub fn starting_on_media(mut self) -> Self {
        if !self.prefs.hidden_pages.contains(&Page::Media) {
            self.page = Page::Media;
        }
        self
    }

    /// Run an engine command and return its result, keeping its error for the status bar.
    fn run_for(&mut self, id: &str, mut params: Value) -> Option<Value> {
        if MAKES_A_DRAWING.contains(&id) {
            params["hold"] = self.prefs.new_drawing_hold.param();
        }
        // Layers made on the Storyboard page are the shot's boards (plan §7.2c).
        if id == "layer.new" && self.page == Page::Storyboard {
            params["role"] = json!("board");
        }
        // A layer whose kind is not said is of the kind the layer in hand is.
        if id == "layer.new" && params["kind"].is_null() {
            let text = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)).is_some_and(|layer| layer.text);
            params["kind"] = json!(if text {
                "text"
            } else if self.vector_art() {
                "vector"
            } else {
                "bitmap"
            });
        }
        // A free colour that is painted is one of those used lately.
        let painted: Option<[u8; 4]> = MAKES_A_DRAWING.contains(&id).then(|| serde_json::from_value(params["color"].clone()).ok()).flatten();
        let undoing = matches!(id, "edit.undo" | "edit.redo");
        let before = undoing.then(|| self.session.project().shots.iter().find(|shot| Some(shot.id) == self.shot).cloned()).flatten();
        let timer = timings::timer(id);
        let result = self.session.execute(id, params);
        drop(timer);
        // An undo or a redo of a change to another layer or peg than the one in hand selects it.
        if let Some(before) = before {
            self.select_changed(&before);
        }
        self.error = result.as_ref().err().map(|e| e.to_string());
        if let (Some(colour), true) = (painted, result.is_ok()) {
            let recent = &mut self.prefs.recent_colours;
            recent.retain(|other| *other != colour);
            recent.insert(0, colour);
            recent.truncate(RECENT_COLOURS);
        }
        // A stroke painted is not said, unless the log is to have them: what went wrong is. Nor
        // is each change typed into a text.
        let painting = matches!(id, "drawing.stroke" | "drawing.shape" | "drawing.mix");
        match &self.error {
            Some(why) => self.log.say(format!("{id}: {why}")),
            None if painting && !self.prefs.log_strokes => {}
            None if id == "text.type" => {}
            None => self.log.say(id),
        }
        // A text laid out in Inter for a font the machine lacks (plan §4.19).
        let missing = result.as_ref().ok().and_then(|done| done["standIn"].as_array());
        for font in missing.into_iter().flatten().filter_map(Value::as_str) {
            self.log.say(format!("{id}: the font {font} is not on this machine; the text was laid out in Inter"));
        }
        self.logged_error = self.error.clone();
        if painting {
            timings::stroke_ended(|| self.timings_state());
        }
        result.ok()
    }

    /// The Preview panel (the user's of 2026-10-26): the item picked in the pool, seen. A
    /// picture whole; an image sequence or a shot a frame at a time, by its slider or played
    /// at the project's rate; a sound as its waveform, with a button to hear it.
    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let Some(item) = self.media.picked else {
            ui.weak("Click an item in the Media Pool to see it here.");
            return;
        };
        let id = match item {
            iskra_model::Item::Media(id) => id,
            iskra_model::Item::Shot(id) => return self.preview_of_shot(ui, id),
            iskra_model::Item::Storyboard(_) => {
                ui.weak("A storyboard: a double click in the pool opens it.");
                return;
            }
        };
        self.preview.shot = None;
        let Some(media) = project.media(id).cloned() else { return };
        let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
        match media.kind {
            iskra_model::MediaKind::Sound { .. } => {
                if ui.button("Listen, or Stop").on_hover_text("Plays the sound from its start").clicked() {
                    self.listen(id);
                }
                let (rect, _) = ui.allocate_exact_size(ui.available_size().max(egui::vec2(10.0, 30.0)), egui::Sense::hover());
                let seconds = match media.kind {
                    iskra_model::MediaKind::Sound { sample_rate, frames, .. } => frames as f64 / f64::from(sample_rate.max(1)),
                    _ => 0.0,
                };
                let Some(peaks) = self.sound.files.peaks(&media, folder.as_deref(), (seconds / f64::from(rect.width().max(1.0))).max(1e-4)) else {
                    ui.weak("The sound's file could not be read.");
                    return;
                };
                let theme = Theme::of(ui.ctx());
                let middle = rect.center().y;
                for (at, [low, high]) in peaks.iter().enumerate().take(rect.width() as usize) {
                    let x = rect.left() + at as f32;
                    ui.painter().vline(x, (middle - high * rect.height() / 2.0)..=(middle - low * rect.height() / 2.0), egui::Stroke::new(1.0, theme.accent));
                }
            }
            iskra_model::MediaKind::Image { .. } | iskra_model::MediaKind::ImageSequence { .. } => {
                let frames = match media.kind {
                    iskra_model::MediaKind::ImageSequence { frames, .. } => frames.max(1),
                    _ => 1,
                };
                if self.preview.frame.0 != Some(id) {
                    (self.preview.frame, self.preview.playing) = ((Some(id), 0), None);
                }
                if frames > 1 {
                    let (time, rate) = (ui.input(|i| i.time), project.settings.frame_rate.as_f64());
                    let playing = self.preview.playing.is_some();
                    let mut shown = self.preview.frame.1;
                    match self.preview.bar.show(ui, &mut shown, frames, playing, false) {
                        Some(preview::Asked::Toggle) if playing => self.preview.playing = None,
                        Some(preview::Asked::Toggle) => {
                            self.preview.frame.1 = self.preview.bar.start(shown, 0, frames);
                            self.preview.playing = Some(time - f64::from(self.preview.frame.1) / rate);
                        }
                        Some(preview::Asked::Seek) => (self.preview.frame.1, self.preview.playing) = (shown, None),
                        None => {}
                    }
                    if let Some(since) = self.preview.playing {
                        match playback_frame(0, time - since + 1e-6, rate, frames, self.preview.bar.looping) {
                            Some(frame) => self.preview.frame.1 = frame,
                            None => (self.preview.frame.1, self.preview.playing) = (frames - 1, None),
                        }
                        ui.ctx().request_repaint();
                    }
                }
                let frame = self.preview.frame.1.min(frames - 1);
                let file = if frames > 1 {
                    if self.preview.files.as_ref().is_none_or(|(of, _)| *of != id) {
                        let all = iskra_io::sequence_from(&media.file(folder.as_deref())).unwrap_or_default();
                        self.preview.files = Some((id, all));
                    }
                    self.preview.files.as_ref().and_then(|(_, all)| all.get(frame as usize).cloned().flatten())
                } else {
                    Some(media.file(folder.as_deref()))
                };
                if self.preview.picture.as_ref().is_none_or(|(of, _)| *of != (id, frame)) {
                    let picture = file.as_deref().and_then(|file| iskra_io::read_picture(file).ok());
                    self.preview.picture = picture.map(|(width, height, rgba)| {
                        let image = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
                        ((id, frame), ui.ctx().load_texture("media preview", image, egui::TextureOptions::LINEAR))
                    });
                }
                match &self.preview.picture {
                    Some((_, texture)) => {
                        let rect = preview::place(ui, texture.size_vec2());
                        // What is see-through in the picture shows the squares under it.
                        let checker = self.preview.checker.get_or_insert_with(|| preview::checker(ui.ctx()));
                        preview::paint_checker(ui.painter(), checker.id(), rect);
                        ui.painter().image(texture.id(), rect, preview::WHOLE, Color32::WHITE);
                    }
                    None => {
                        ui.weak("This frame's picture could not be read.");
                    }
                }
            }
        }
    }

    /// Deletes items of the media pool in one step. A shot that is not loaded is loaded first,
    /// as undo wants its drawings.
    fn delete_items(&mut self, items: &[iskra_model::Item]) {
        let unloaded: Vec<ShotId> = items
            .iter()
            .filter_map(|item| if let iskra_model::Item::Shot(id) = item { Some(*id) } else { None })
            .filter(|id| self.session.project().shot(*id).is_some_and(|shot| !shot.loaded))
            .collect();
        for shot in unloaded {
            self.run("shot.load", json!({ "shot": shot.0 }));
        }
        let commands = items.iter().map(|item| match item {
            iskra_model::Item::Shot(id) => json!({ "id": "shot.delete", "params": { "shot": id.0 } }),
            iskra_model::Item::Storyboard(id) => json!({ "id": "storyboard.delete", "params": { "storyboard": id.0 } }),
            iskra_model::Item::Media(id) => json!({ "id": "media.delete", "params": { "media": id.0 } }),
        });
        self.run_several(commands.collect());
    }

    /// The Animate switch: one for the app, on every page.
    fn animate(&self) -> bool {
        self.prefs.animate && !self.editing_poses()
    }

    /// Whether a Pose Control's poses are being edited in the shot shown: what is moved then
    /// is the pose being made, and is not keyed (POSES.md §4.23.8 step 5).
    fn editing_poses(&self) -> bool {
        let project = self.session.project();
        self.shot.and_then(|id| project.shot(id)).is_some_and(|shot| shot.controls.iter().any(|control| control.editing.is_some()))
    }

    /// With `control` a drawings control (POSES.md §4.23.8 step 8): its layer in hand, and the
    /// Drawing Substitution panel showing its group's drawings alone, to pick from.
    fn narrow_to_drawings(&mut self, control: Option<iskra_model::PoseControlId>) {
        let project = self.session.project().clone();
        let Some(of) = control.and_then(|id| project.shots.iter().find_map(|shot| shot.control(id)?.drawings.clone())) else { return };
        self.substitution.show_group(of.layer, &of.group);
        if self.layer != Some(of.layer) {
            self.layer = Some(of.layer);
        }
    }

    /// The Controls panel: the shot's Pose Controls alone, or those of the rig in hand.
    fn controls_panel(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let shot = self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id));
        // The rig in hand: what is under the topmost peg above the peg or layer in hand.
        let rig: std::collections::BTreeSet<u64> = shot
            .and_then(|shot| {
                let parent = self.peg.or_else(|| shot.layer(self.layer?)?.parent)?;
                let top = shot.ancestors(Some(parent)).last()?.id;
                Some(shot.rig_under(top).into_iter().collect())
            })
            .unwrap_or_default();
        let ours = |control: &iskra_model::PoseControl| {
            control.held.iter().any(|held| rig.contains(&held.target.node()))
                || control.places.iter().any(|place| place.peg.is_some_and(|peg| rig.contains(&peg.0)))
        };
        let frame = self.tools.frame;
        for action in self.controls_view.show(ui, shot, ours, frame, self.animate()) {
            match action {
                controls_view::Action::Live(live) => self.viewport.live_control(live, frame),
                controls_view::Action::Run(id, params) => {
                    self.run(id, params);
                }
            }
        }
    }

    /// The Poses panel.
    fn poses_panel(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let shot = self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id));
        let nodes: Vec<u64> = match shot {
            Some(shot) if !self.picked.is_empty() => self.picked.iter().copied().filter(|node| !shot.targets_of(*node).is_empty()).collect(),
            _ => self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0)).into_iter().collect(),
        };
        // The group the Drawing Substitution panel shows of the layer in hand, for *Drawings*.
        let group = shot
            .zip(self.layer)
            .and_then(|(shot, layer)| shot.layer(layer))
            .and_then(|layer| Some((layer.id, self.substitution.group_shown(layer)?.name.clone())));
        let hand = poses::InHand { frame: self.tools.frame, nodes, peg: self.peg, group };
        let was = self.poses_panel.selected;
        for action in self.poses_panel.show(ui, shot, &hand) {
            let poses::Action::Run(id, params) = action;
            let said = self.run_for(id, params);
            if id == "control.new" {
                self.poses_panel.selected = said.and_then(|said| said["id"].as_u64()).map(iskra_model::PoseControlId);
            }
        }
        if self.poses_panel.selected != was {
            self.narrow_to_drawings(self.poses_panel.selected);
        }
    }

    fn toggle_animate(&mut self) {
        self.prefs.animate = !self.prefs.animate;
    }

    /// What a tool or a panel asks, with the Animate switch's say put into it where it moves
    /// a peg, poses bones or changes the lens, alone or as one of several: keyed on its frame, or not.
    /// What says for itself, a keyframe that is dragged, is left as it is. With Adjust on, what
    /// is keyed takes the frames of the keyframes picked on the timeline that are its own, to
    /// change alike.
    fn animated(&self, id: &str, mut params: Value) -> Value {
        let on = self.animate();
        let say = |id: &str, params: &mut Value| {
            if matches!(id, "peg.setTransform" | "camera.setLens" | "deformer.setPose") && params.get("animate").is_none() {
                params["animate"] = json!(on);
            }
            if params["animate"] != json!(false) {
                self.adjusting(id, params);
            }
        };
        say(id, &mut params);
        if id == "edit.batch" {
            for one in params["commands"].as_array_mut().into_iter().flatten() {
                let id = one["id"].as_str().unwrap_or_default().to_string();
                say(&id, &mut one["params"]);
            }
        }
        params
    }

    /// With Adjust on, a keyed command takes the frames of the keyframes picked on the
    /// timeline that are its own, to change alike, where it does not say them itself.
    fn adjusting(&self, id: &str, params: &mut Value) {
        if self.prefs.adjust && params.get("adjust").is_none() {
            let frames = self.adjusted(id, params);
            if !frames.is_empty() {
                params["adjust"] = json!(frames);
            }
        }
    }

    /// The frames of the keyframes picked on the timeline that are of what a keyed command
    /// changes: the peg's, the bones', the lens's or the effect node's.
    fn adjusted(&self, id: &str, params: &Value) -> Vec<u32> {
        let named = |key: &str| params[key].as_u64();
        let lens = named("shot").or(self.shot.map(|shot| shot.0));
        let mut frames: Vec<u32> = (self.timeline.picked_keys.iter())
            .filter(|(of, _)| match (id, of) {
                ("peg.setTransform", timeline::Keyed::Peg(peg, _)) => named("peg") == Some(peg.0),
                ("deformer.setPose", timeline::Keyed::Bones(bones, ..)) => named("deformer") == Some(bones.0),
                ("camera.setLens", timeline::Keyed::Lens(shot)) => lens == Some(shot.0),
                ("effect.set", timeline::Keyed::Effect(effect, _)) => named("effect") == Some(effect.0),
                ("driver.set", timeline::Keyed::Driver(driver, _)) => named("driver") == Some(driver.0),
                _ => false,
            })
            .map(|(_, frame)| *frame)
            .collect();
        frames.sort_unstable();
        frames.dedup();
        frames
    }

    /// Pose a deformer (`deformer.setPose`), keyed or not as the Animate switch has it.
    fn pose(&mut self, params: Value) {
        self.run("deformer.setPose", self.animated("deformer.setPose", params));
    }

    /// Put a deformer back in its setup pose on `frame`, keyed as the Animate switch has it.
    fn pose_reset(&mut self, deformer: iskra_model::DeformerId, frame: u32) {
        self.properties.bones_edit = None;
        self.run("deformer.resetPose", json!({ "deformer": deformer.0, "frame": frame, "animate": self.animate() }));
    }

    /// Run an engine command, keeping its error for the status bar.
    fn run(&mut self, id: &str, params: Value) {
        self.run_for(id, params);
    }

    /// The project's name: its file's, or "Untitled".
    fn name(&self) -> String {
        self.session.path().and_then(|p| p.file_stem()).map_or("Untitled".to_string(), |s| s.to_string_lossy().into_owned())
    }

    /// Work that would be lost if the project were closed now: changes since the last save or
    /// autosave, or anything at all done in a project that has no file yet.
    fn would_lose_work(&self) -> bool {
        match self.session.path() {
            Some(_) => self.session.is_dirty(),
            None => self.session.history().entries().len() > 1,
        }
    }

    /// Before leaving the open project: if it has unsaved changes, ask whether to save them.
    /// Returns whether to go ahead.
    fn may_leave(&mut self) -> bool {
        if !self.would_lose_work() {
            return true;
        }
        // With autosave on, the changes of a project that has a file are simply saved.
        if self.prefs.autosave && self.session.path().is_some() {
            self.run("file.autosave", Value::Null);
            return self.error.is_none();
        }
        match dialogs::unsaved_changes(&self.name()) {
            dialogs::Unsaved::Save => {
                self.save_project(false);
                !self.would_lose_work()
            }
            dialogs::Unsaved::Discard => true,
            dialogs::Unsaved::Cancel => false,
        }
    }

    /// After another project replaced the open one: nothing of the old view applies.
    fn opened(&mut self) {
        (self.storyboard, self.shot) = (None, None);
        self.load_failed = None;
        self.let_go_of_node();
        self.properties.peg_edit = None;
        self.playing = None;
        self.tools.frame = 0;
        self.viewport.fit();
        self.take_kept_guide();
        self.take_kept_game();
    }

    /// Say that the system shows the app's menus in a bar of its own, made from
    /// [`IskraApp::menu_bar`]: the window then draws none.
    pub fn set_system_menus(&mut self, shown: bool) {
        self.system_menus = shown;
    }

    /// Quit by asking the window to close, which asks about unsaved work like any close.
    fn quit(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn new_project(&mut self) {
        if self.may_leave() {
            self.run("file.new", Value::Null);
            self.opened();
        }
    }

    fn open_project(&mut self) {
        if !self.may_leave() {
            return;
        }
        if let Some(path) = dialogs::open_project() {
            self.open_file(&path);
        }
    }

    /// Open one of the files *Open Recent* lists, after asking about unsaved work.
    fn open_recent(&mut self, path: &std::path::Path) {
        if self.may_leave() {
            self.open_file(path);
        }
    }

    /// Start another instance of the app, on a new project: on macOS by `open -n` on the
    /// app's bundle, as the system starts an app, so that it has its own icon in the Dock;
    /// elsewhere, or run from outside a bundle, by starting the program again. What either
    /// opens, the other can't: a project file is held by the instance that has it open.
    fn new_instance(&mut self) {
        let start = || -> std::io::Result<std::process::Child> {
            let program = std::env::current_exe()?;
            #[cfg(target_os = "macos")]
            if let Some(bundle) = program.ancestors().nth(3).filter(|bundle| bundle.extension().is_some_and(|ext| ext == "app")) {
                return std::process::Command::new("open").arg("-n").arg(bundle).spawn();
            }
            std::process::Command::new(program).spawn()
        };
        match start() {
            Ok(mut child) => {
                self.log.say("started another instance".to_string());
                // Waited for, so that it leaves nothing behind when it ends.
                std::thread::spawn(move || child.wait());
            }
            Err(e) => self.error = Some(format!("Another instance could not be started: {e}")),
        }
    }

    /// Open the project file at `path` in place of the open project.
    fn open_file(&mut self, path: &std::path::Path) {
        let began = std::time::Instant::now();
        let mut result = self.session.execute("file.open", json!({ "path": path }));
        if result.is_ok() {
            self.log.say(format!("opened {} in {:.0} ms", path.display(), began.elapsed().as_secs_f64() * 1000.0));
        }
        // A damaged file: offer its backup, opened as a copy so nothing is overwritten.
        if let Err(EngineError::Store(iskra_store::StoreError::Damaged { backup: Some(_), .. })) = &result
            && dialogs::confirm("Damaged Project", "This project file is damaged. Open its backup, the last saved version, as a recovered copy?", "Open Backup")
        {
            result = self.session.execute("file.recover", json!({ "path": path }));
        }
        self.error = result.err().map(|e| e.to_string());
        if self.error.is_none() {
            self.opened();
            self.part_art();
        }
    }

    /// A project from before bitmap and vector went apart: its bitmap becomes plain colour, as
    /// it looks, and where a layer has both kinds the user is asked what becomes of it.
    fn part_art(&mut self) {
        if !self.session.project().has_old_art() {
            return;
        }
        let began = std::time::Instant::now();
        let mut result = self.session.execute("project.partArt", json!({}));
        let mixed = result.as_ref().ok().and_then(|found| found["mixed"].as_array().cloned()).unwrap_or_default();
        if !mixed.is_empty() {
            let named: Vec<String> =
                mixed.iter().map(|of| format!("{} in {}", of["layer"].as_str().unwrap_or(""), of["shot"].as_str().unwrap_or(""))).collect();
            let how = dialogs::mixed_layers(&named);
            result = self.session.execute("project.partArt", json!({ "mixed": how }));
        }
        match result {
            Ok(found) => {
                let done = |what: &str| found["done"][what].as_u64().unwrap_or(0);
                self.log.say(format!(
                    "bitmap and vector separated in {:.0} ms: {} bitmap layers made plain colour, {} flattened, {} split, {} left as they were; the file as it was is kept beside it at the next save",
                    began.elapsed().as_secs_f64() * 1000.0,
                    done("plain"),
                    done("flattened"),
                    done("split"),
                    done("kept"),
                ));
            }
            Err(why) => {
                self.log.say(format!("project.partArt: {why}"));
                self.error = Some(format!("The project's old bitmap layers were left as they are: {why}"));
            }
        }
    }

    /// A project opened from a file has its drawings still in the file: load those of the shot
    /// being worked on.
    fn load_shot(&mut self) {
        let Some((shot, name)) = self.shot().filter(|s| !s.loaded && self.load_failed != Some(s.id)).map(|s| (s.id, s.name.clone())) else { return };
        let began = std::time::Instant::now();
        match self.run_for("shot.load", json!({ "shot": shot.0 })) {
            Some(loaded) => {
                self.log.say(format!("loaded the drawings of `{name}` in {:.0} ms", began.elapsed().as_secs_f64() * 1000.0));
                let skipped = loaded["skipped"].as_array().map_or(0, Vec::len);
                self.error = (skipped > 0).then(|| format!("{skipped} drawing tiles could not be read and were left empty"));
            }
            None => self.load_failed = Some(shot),
        }
    }

    fn save_project(&mut self, save_as: bool) {
        if self.session.path().is_some() && !save_as {
            self.run("file.save", Value::Null);
        } else if let Some(chosen) = dialogs::save_project(&self.name()) {
            // The dialog asked about a file of that name where it was pointed; the project
            // goes into a folder there, and what is in that is asked about here.
            let file = iskra_store::in_project_folder(&chosen);
            let name = file.file_stem().map_or(String::new(), |stem| stem.to_string_lossy().into_owned());
            let question =
                format!("There is a project named {name} in a folder of that name here already. Replace it? The folder's other files are left as they are.");
            if file == chosen || !file.exists() || dialogs::confirm("Replace Project", &question, "Replace") {
                self.save_project_as(&chosen);
            }
        }
    }

    /// Save the project under the name and in the place the user chose: in a folder of that
    /// name there, which gets the folders a project starts with.
    fn save_project_as(&mut self, chosen: &std::path::Path) {
        self.run("file.saveAs", json!({ "path": chosen, "projectFolder": true }));
    }

    /// Keep the look of the interface as the preferences say: typefaces, theme and scale.
    fn style(&mut self, ctx: &egui::Context) {
        if self.styled.is_none() {
            egui_extras::install_image_loaders(ctx);
            theme::install(ctx);
        }
        let wanted = (Theme::for_appearance(self.prefs.appearance, ctx.system_theme()).with_colours(&self.prefs.colours), self.prefs.ui_scale.clamp(50, 300));
        if self.styled != Some(wanted) {
            wanted.0.apply(ctx);
            if self.styled.is_some_and(|(_, scale)| scale != wanted.1) || wanted.1 != 100 {
                ctx.set_zoom_factor(wanted.1 as f32 / 100.0);
            }
            self.styled = Some(wanted);
        }
    }

    /// Autosave, keep the preferences file and the window title current, and don't let the
    /// window close on unsaved work.
    fn housekeeping(&mut self, ui: &egui::Ui) {
        if self.keymap_name != self.prefs.keymap {
            self.keymap = Keymap::named(&self.prefs.keymap, self.keymaps_folder().as_deref());
            self.keymap_name = self.prefs.keymap.clone();
            self.keys_of = None;
        }
        if self.keys_of != Some(self.page) {
            self.keys = self.keymap.on(self.page);
            self.keys_of = Some(self.page);
        }
        // The window's size is kept, to open as large the next time: once it has stayed the
        // same for a frame, so that a window being dragged larger is not written at every step.
        // Where it is too, and how large its display is, to open there.
        let (inner, outer, display, state) = ui.input(|i| {
            let window = i.viewport();
            let state = (window.maximized.unwrap_or(false), window.fullscreen.unwrap_or(false), window.minimized.unwrap_or(false));
            (window.inner_rect, window.outer_rect, window.monitor_size, state)
        });
        // In the system's points, which the size of the interface does not change.
        let zoom = ui.ctx().zoom_factor();
        let system = |v: egui::Vec2| [(v.x * zoom).round(), (v.y * zoom).round()];
        let (corner, display) = (outer.map(|outer| system(outer.min.to_vec2())), display.map(system));
        if let Some(left) = self.placing {
            self.placing = match corner.zip(display).map(|(corner, display)| self.prefs.kept_place_holds(corner, display)) {
                Some(true) => None,
                _ if left > 0 => {
                    ui.ctx().request_repaint();
                    Some(left - 1)
                }
                // Not where it was left: centred, so that it is on a screen.
                Some(false) => {
                    centre_window(ui.ctx(), inner.map_or(egui::Vec2::ZERO, |inner| inner.size()));
                    None
                }
                // Where it is, the system does not say, as Wayland's does not.
                None => None,
            };
        }
        if let Some(inner) = inner.filter(|_| self.placing.is_none()) {
            let (size, (maximized, fullscreen, minimized)) = (system(inner.size()), state);
            if self.window_seen == Some((size, corner)) && !fullscreen && !minimized {
                self.prefs.window_maximized = maximized;
                if !maximized {
                    self.prefs.window_size = Some(size);
                    if corner.is_some() {
                        (self.prefs.window_position, self.prefs.window_display) = (corner, display);
                    }
                }
            }
            self.window_seen = Some((size, corner));
        }
        // The guide in hand, with the project it is of, to take in hand again next time.
        let guide = self.session.path().zip(self.viewport.guide).map(|(file, guide)| (file.to_path_buf(), guide.0));
        if guide != self.prefs.guide_in_hand {
            self.prefs.guide_in_hand = guide;
        }
        self.prefs.guide_off = self.viewport.guide_off;
        (self.prefs.preview_looping, self.prefs.preview_muted) = (self.preview.bar.looping, self.preview.bar.muted);
        if self.media.widths != self.prefs.pool_widths {
            self.prefs.pool_widths = self.media.widths.clone();
        }
        self.prefs.game_warnings_hidden = self.export.game.warnings_hidden;
        // The Game tab as it is set for this project, once it is not as it starts.
        if let Some(file) = self.session.path() {
            let (kept, was) = (self.export.game_kept(), self.prefs.game_exports.get(file));
            if was.map_or(kept != export::GameKept::default(), |was| *was != kept) {
                self.prefs.game_exports.insert(file.to_path_buf(), kept);
            }
        }
        (self.prefs.snap, self.prefs.ripple, self.prefs.razor) = (self.switches.snap, self.switches.ripple, self.switches.razor);
        self.prefs.playback_resolution = self.switches.resolution;
        // Not while something is dragged: a gap between panels changes the layout every frame.
        let dragging = ui.input(|i| i.pointer.any_down());
        if let Some((path, saved)) = self.prefs_file.as_mut().filter(|(_, saved)| !dragging && *saved != self.prefs) {
            *saved = self.prefs.clone();
            if let Err(e) = self.prefs.save(path) {
                self.error = Some(format!("the preferences could not be saved: {e}"));
            }
        }
        if let Some((path, saved)) = self.brushes_file.as_mut().filter(|(_, saved)| !dragging && *saved != self.brushes) {
            *saved = self.brushes.clone();
            if let Err(e) = self.brushes.save(path) {
                self.error = Some(format!("the brushes could not be saved: {e}"));
            }
        }
        // A sound that is listened to stops at its end, and the sounds of items that are gone
        // are let go.
        if self.sound.listening.is_some() {
            let end = self.sound.player.clips().iter().map(|clip| clip.start + clip.length).fold(0.0, f64::max);
            if self.sound.player.position().is_none_or(|at| at >= end) {
                self.sound.player.stop();
                self.sound.listening = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // The shot in the Preview panel is let go of while the panel is not seen.
        if self.preview.shot.as_mut().is_some_and(|shown| !std::mem::take(&mut shown.seen)) {
            self.preview.shot = None;
        }
        let project = self.session.project().clone();
        self.sound.files.keep(|media| project.media(media).is_some());
        self.sync_sound(ui.input(|i| i.pointer.primary_down()));
        self.render_on(ui.ctx());
        // A project that was opened, or saved under a name, goes to the top of the recent files.
        let file = self.session.path().map(std::path::Path::to_path_buf);
        if file != self.last_file {
            if let Some(file) = &file {
                self.prefs.recent_files.retain(|recent| recent != file);
                self.prefs.recent_files.insert(0, file.clone());
                self.prefs.recent_files.truncate(RECENT_FILES);
            }
            self.last_file = file;
        }
        // Changes are autosaved once they have waited the interval. Saves are incremental, so
        // this is cheap (plan §4.9).
        let now = ui.input(|i| i.time);
        let down = ui.input(|i| i.pointer.any_down());
        if down {
            self.last_down = now;
        }
        // The oldest steps of the undo history go once it is full, likewise not under the pen.
        if !down {
            let gone = self.session.limit_history((self.prefs.undo_memory.max(1) as usize) << 20);
            if gone > 0 {
                self.log.say(format!("undo: the oldest {gone} steps were let go, to keep to {} MB", self.prefs.undo_memory));
            }
        }
        let unsaved = self.session.path().is_some() && self.session.is_dirty();
        self.unsaved_since = unsaved.then(|| self.unsaved_since.unwrap_or(now));
        if let Some(since) = self.unsaved_since.filter(|_| self.prefs.autosave) {
            let mut wait = f64::from(self.prefs.autosave_minutes.max(1)) * 60.0 - (now - since);
            // Saving stops the window for a moment: not while something is drawn or dragged,
            // nor between two strokes, unless there was no rest for long.
            if down {
                wait = wait.max(AUTOSAVE_REST);
            } else if wait > -AUTOSAVE_LATE {
                wait = wait.max(AUTOSAVE_REST - (now - self.last_down));
            }
            if wait <= 0.0 {
                self.unsaved_since = None;
                self.run("file.autosave", Value::Null);
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
        }
        let title = format!("{}{} — Iskra", self.name(), if self.session.is_dirty() { " •" } else { "" });
        if title != self.title {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if ui.input(|i| i.viewport().close_requested()) && !self.may_leave() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    /// The shot being worked on: the project's first, until the pages bring a current shot
    /// (plan §7.8).
    fn shot(&self) -> Option<&Shot> {
        self.shot.and_then(|id| self.session.project().shot(id))
    }

    /// The layers whose onion skin shows: see `onion::onion_layers`. None with nothing selected.
    fn onion_layers(&self) -> std::collections::BTreeSet<LayerId> {
        let bones = self.bones_in_hand.filter(|(_, layer)| self.layer == Some(*layer) && self.peg.is_none()).map(|(bones, _)| bones);
        self.shot().map_or(Default::default(), |shot| onion::onion_layers(shot, self.layer, self.peg, bones, &self.picked))
    }

    /// The layers Hold to Here holds on to the playhead: see `timeline::layers_to_hold`.
    fn layers_to_hold(&self) -> Vec<LayerId> {
        let under = (self.timeline.group_in_hand, self.peg);
        self.shot().map_or(Vec::new(), |shot| timeline::layers_to_hold(shot, self.layer, &self.picked, self.tools.frame, under))
    }

    /// Make `shot` the shot being worked on. The one that was is released from memory, as far
    /// as it is saved (plan §6); the new one is loaded by the next frame.
    fn set_shot(&mut self, shot: ShotId) {
        if self.shot != Some(shot) {
            self.playing = None;
            self.switch_shot(shot);
        }
        self.film_frame = self.film_frame_of(self.tools.frame).unwrap_or(self.film_frame);
    }

    /// [`IskraApp::set_shot`] without touching playback or the storyboard's playhead: what the
    /// playhead does as it crosses from one shot into the next.
    fn switch_shot(&mut self, shot: ShotId) {
        if self.shot == Some(shot) {
            return;
        }
        // On the Storyboard page the board of the same name stays selected from shot to shot, so
        // that it can be drawn on all along the film; else nothing is selected in the new one.
        let board = self.shot().and_then(|open| open.layer(self.layer?).filter(|layer| open.is_board(layer.id))).map(|layer| layer.name.clone());
        let named = board.or(self.board_named.take()).filter(|_| self.page == Page::Storyboard);
        // The shot that was open is let go, unless a transition under the playhead still shows it.
        if let Some(old) = self.shot.filter(|old| self.session.project().shot(*old).is_some() && !self.mixing.contains(old)) {
            self.session.unload_shot(old);
        }
        self.shot = Some(shot);
        self.let_go_of_node();
        (self.viewport.selection, self.timeline.frames) = (None, None);
        (self.storyboard_view.picked_frames, self.storyboard_view.picked_boards) = (None, Vec::new());
        self.picked.clear();
        self.layer = self.shot().zip(named.as_ref()).and_then(|(shot, name)| {
            let board = shot.layers.iter().find(|layer| shot.is_board(layer.id) && layer.name == *name);
            board.map(|layer| layer.id)
        });
        self.board_named = named;
        self.tools.frame = 0;
    }

    /// The storyboard that is open, and the current shot's clip on it.
    fn clip(&self) -> Option<iskra_model::Clip> {
        let project = self.session.project();
        project.storyboard(self.storyboard?)?.clip(self.shot?).copied()
    }

    /// Where a frame of the current shot is in the film: `None` if the shot is not on the open
    /// storyboard. A frame in the shot's handles counts as the nearest frame in the cut.
    fn film_frame_of(&self, frame: u32) -> Option<u32> {
        let clip = self.clip()?;
        Some(clip.start + frame.clamp(clip.in_point, clip.out_point - 1) - clip.in_point)
    }

    /// Whether the playhead runs along the film, from shot to shot: on the Storyboard and the
    /// Export pages. Elsewhere it is in one shot.
    fn on_film(&self) -> bool {
        matches!(self.page, Page::Storyboard | Page::Export)
    }

    /// The frame the playhead is on: of the film on the Storyboard and Export pages, of the
    /// shot elsewhere.
    fn playhead(&self) -> u32 {
        if self.on_film() { self.film_frame } else { self.tools.frame }
    }

    fn set_playhead(&mut self, frame: u32) {
        if self.on_film() {
            self.film_frame = frame;
        } else {
            self.tools.frame = frame;
        }
    }

    /// On the Storyboard and Export pages the playhead runs along the film: the shot it is on
    /// is the one being worked on, at the frame the playhead is at in it (plan §7.2b).
    fn follow_playhead(&mut self) {
        // Coming to the page, the playhead starts on the shot that was being worked on.
        let arrived = std::mem::replace(&mut self.last_page, self.page) != self.page;
        self.in_gap = false;
        if !self.on_film() {
            return;
        }
        if arrived {
            self.film_frame = self.film_frame_of(self.tools.frame).unwrap_or(self.film_frame);
        }
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)) else { return };
        match board.clips().iter().find(|c| (c.start..c.end()).contains(&self.film_frame)) {
            Some(clip) => {
                self.switch_shot(clip.shot);
                self.tools.frame = clip.in_point + self.film_frame - clip.start;
            }
            None => self.in_gap = true,
        }
    }

    /// Keep the current storyboard and shot to ones the project has: an undo, or opening
    /// another project, can take them away.
    fn keep_current(&mut self) {
        let project = self.session.project().clone();
        if self.storyboard.is_none_or(|id| project.storyboard(id).is_none()) {
            self.storyboard = project.storyboards.first().map(|s| s.id);
        }
        if self.shot.is_none_or(|id| project.shot(id).is_none()) {
            let on_storyboard = self.storyboard.and_then(|id| project.storyboard(id)?.clips().first().map(|c| c.shot));
            self.shot = None;
            if let Some(shot) = on_storyboard.or(project.shots.first().map(|s| s.id)) {
                self.set_shot(shot);
            }
        }
        self.peg = self.peg.filter(|id| self.shot().is_some_and(|s| s.peg(*id).is_some()));
        // Nothing is selected in place of what is gone, nor of a layer of the other kind on
        // coming to a page that draws (plan §7.2c): boards are drawn on where the film is
        // boarded, the others where it is animated. The user selects what the tools work on.
        let boarding = self.page == Page::Storyboard;
        let gone = self.layer.is_some_and(|id| self.shot().is_none_or(|shot| shot.layer(id).is_none()));
        let other =
            self.last_page != self.page && self.page.draws() && self.layer.is_some_and(|id| self.shot().is_some_and(|shot| shot.is_board(id) != boarding));
        if self.peg.is_some() || gone || other {
            self.layer = None;
        }
        // The board selected, which stays so from shot to shot: see `switch_shot`.
        let board = self.shot().and_then(|shot| shot.layer(self.layer?).filter(|layer| shot.is_board(layer.id)));
        self.board_named = match board {
            _ if !boarding => None,
            Some(layer) => Some(layer.name.clone()),
            None if gone || self.layer.is_some() || self.peg.is_some() => None,
            None => self.board_named.take(),
        };
        self.properties.peg_edit = self.properties.peg_edit.filter(|(id, _)| self.peg == Some(*id));
        self.viewport.look_at(self.shot);
    }

    /// The peg the Transform tool works on: the selected one, or else the one the layer being
    /// drawn on is parented to.
    fn target_peg(&self) -> Option<PegId> {
        // The Camera tool is the Transform tool on the peg that moves the camera.
        if self.tools.tool == Tool::Camera {
            return self.shot()?.camera.parent;
        }
        self.peg.or_else(|| self.shot()?.layer(self.layer?)?.parent)
    }

    /// The peg a click of the Transform tool on a drawing of `layer` selects with *Peg
    /// Selection* on: the nearest above the drawing, or, where the peg in hand is above it,
    /// the next one up from that. `None` with the switch off, or with no peg above.
    fn clicked_peg(&self, layer: LayerId) -> Option<PegId> {
        if !(self.tools.peg_select && self.tools.tool == Tool::Transform) {
            return None;
        }
        let shot = self.shot()?;
        let above: Vec<PegId> = shot.ancestors(shot.layer(layer)?.parent).map(|peg| peg.id).collect();
        let held = self.peg.and_then(|peg| above.iter().position(|one| *one == peg));
        match held {
            Some(at) => above.get(at + 1).or(above.get(at)).copied(),
            None => above.first().copied(),
        }
    }

    /// Keep where the pivot of the Transform tool's peg is seen, in the scene.
    fn copy_pivot(&mut self) {
        let (Some(shot), Some(peg)) = (self.shot(), self.target_peg()) else { return };
        self.clipboard.pivot = self.viewport.pivot_in_scene(shot, peg, self.panel_frame()).or(self.clipboard.pivot);
    }

    /// Put the pivot of the Transform tool's peg where the copied one is seen, moving the peg
    /// by as much as keeps what it carries where it is, in one step.
    fn paste_pivot(&mut self) {
        let frame = self.panel_frame();
        let (Some(shot), Some(peg), Some(at)) = (self.shot(), self.target_peg(), self.clipboard.pivot) else { return };
        let Some(now) = self.viewport.pivot_put(shot, peg, frame, at) else { return };
        let params = json!({ "peg": peg.0, "frame": frame, "pivot": now.pivot, "position": now.position });
        self.run("peg.setTransform", self.animated("peg.setTransform", params));
    }

    /// The other pegs the Transform tool has in hand beside the one it works on: those that
    /// are picked, and those that carry a layer that is picked. Not one that the tool's own
    /// peg carries or is carried by, nor one that another of them carries: it goes along
    /// with that one already.
    fn pegs_in_hand(&self) -> Vec<PegId> {
        let (Some(shot), Some(main), Tool::Transform) = (self.shot(), self.target_peg(), self.tools.tool) else { return Vec::new() };
        // Only where what is in hand is one of those that are picked: picked alone, or with
        // something else in hand, they are not what the tool works on.
        let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
        if !in_hand.is_some_and(|node| self.picked.contains(&node)) || self.picked.len() < 2 {
            return Vec::new();
        }
        let of = |node: &u64| shot.peg(PegId(*node)).map(|peg| peg.id).or_else(|| shot.layer(LayerId(*node))?.parent);
        let mut all: Vec<PegId> = self.picked.iter().filter_map(of).filter(|peg| shot.peg(*peg).is_some()).collect();
        all.sort_unstable();
        all.dedup();
        let above = |peg: PegId| shot.ancestors(shot.peg(peg).and_then(|peg| peg.parent)).map(|peg| peg.id).collect::<Vec<_>>();
        let over_main = above(main);
        all.iter()
            .copied()
            .filter(|peg| *peg != main && !over_main.contains(peg) && !above(*peg).iter().any(|over| *over == main || all.contains(over)))
            .collect()
    }

    /// Put a new peg above the selected peg, or else above the layer being drawn on, and
    /// select it. Where that one is picked with others, each of them gets a peg of its own,
    /// and what was selected stays so.
    fn add_parent_peg(&mut self) {
        // Above each of several that are picked, the one in hand among them, as one step.
        let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
        let several = self.shot().filter(|_| in_hand.is_some_and(|node| self.picked.contains(&node)));
        if let Some(batch) = several.and_then(|shot| timeline::parenting(shot, &self.picked, timeline::Parenting::Above)) {
            return self.run("edit.batch", batch);
        }
        let params = match (self.peg, self.layer) {
            (Some(peg), _) => json!({ "abovePeg": peg.0 }),
            (None, Some(layer)) => json!({ "aboveLayer": layer.0 }),
            (None, None) => return,
        };
        self.peg = self.run_for("peg.new", params).and_then(|made| made["id"].as_u64()).map(PegId).or(self.peg);
    }

    /// Add a peg that carries nothing yet, under the selected peg if there is one, and select it.
    fn new_peg(&mut self) {
        let Some(shot) = self.shot else { return };
        let params = json!({ "shot": shot.0, "parent": self.peg.map(|peg| peg.0) });
        self.peg = self.run_for("peg.new", params).and_then(|made| made["id"].as_u64()).map(PegId).or(self.peg);
    }

    /// Whether the camera is in hand: the Camera tool, or the peg that holds the camera selected.
    fn camera_in_hand(&self) -> bool {
        self.shot().is_some_and(|shot| self.tools.tool == Tool::Camera || (self.peg_shown().is_some() && self.peg_shown() == shot.camera.parent))
    }

    /// The selected peg, while it is what is selected: not when another node is picked in its
    /// place, as an effect, a composite or a display is in the node view without changing it.
    fn peg_shown(&self) -> Option<PegId> {
        self.peg.filter(|peg| self.picked.is_empty() || self.picked.contains(&peg.0))
    }

    /// Put the open shot's camera in hand, from its row on the Storyboard timeline: the peg
    /// that moves it selected, made if it has none, and the Camera tool.
    fn select_camera(&mut self) {
        self.add_camera_peg();
        self.picked = self.peg.map(|peg| peg.0).into_iter().collect();
        self.take_tool(Tool::Camera);
    }

    /// The boards of the shot that are locked as reference on the page that is shown: on the
    /// Animation page those whose lock is not open; none on the Storyboard page, where boards
    /// are what is drawn on.
    fn locked_boards(&self) -> std::collections::BTreeSet<LayerId> {
        let Some(shot) = self.shot().filter(|_| self.page != Page::Storyboard) else { return Default::default() };
        shot.layers.iter().map(|layer| layer.id).filter(|id| shot.is_board(*id) && !shot.unlocked.contains(id)).collect()
    }

    /// The deformer of `layer` that is worked on: the one picked on its timeline row or in
    /// the node view, where it bends the layer, else the highest on the layer's wire, by the
    /// peg, as the Transform tool poses it.
    fn deformer_in_hand(&self, shot: &Shot, layer: &iskra_model::Layer) -> Option<iskra_model::DeformerId> {
        let picked = self.bones_in_hand.filter(|(_, of)| *of == layer.id).map(|(bones, _)| bones);
        picked.filter(|bones| shot.bends(layer, *bones)).or(shot.deformer_stack(layer.deformer).last().copied())
    }

    /// The layers that are not drawn on, picked in the viewport or given other drawings here:
    /// the boards that are locked, and on the Animation page those locked on their rows of
    /// the timeline, or by the row of what carries them or a group they are in.
    fn locked_layers(&self) -> std::collections::BTreeSet<LayerId> {
        let mut locked = self.locked_boards();
        if let Some(shot) = self.shot().filter(|_| self.page != Page::Storyboard) {
            locked.extend(shot.layers.iter().map(|layer| layer.id).filter(|id| shot.locks(*id)));
        }
        locked
    }

    /// Bring the selected node into sight: on the timeline, the pegs that carry it and the
    /// groups it is in are opened where they are folded, as one step, and the rows are
    /// scrolled to it; in the node view, the groups it is in are opened too, each fold apart,
    /// and its box is put in the middle.
    fn show_selected(&mut self) {
        let Some(shot) = self.shot() else { return };
        // A Pose Control picked is shown in place of the peg or layer selected.
        if let Some(control) = self.picked_control() {
            let carrier = shot.control(control).and_then(|control| control.places.first()).and_then(|place| place.peg);
            let pegs = shot.ancestors(carrier).filter(|peg| shot.folded.contains(&peg.id));
            let mut commands: Vec<Value> = pegs.map(|peg| json!({ "id": "peg.setFolded", "params": { "peg": peg.id.0, "folded": false } })).collect();
            for group in shot.groups_above(control.0) {
                for (fold, folded) in [("folded", group.folded), ("rowsFolded", group.rows_folded)] {
                    if folded {
                        commands.push(json!({ "id": "group.set", "params": { "group": group.id.0, fold: false } }));
                    }
                }
            }
            if !commands.is_empty() {
                self.run("edit.batch", json!({ "commands": commands, "title": "Show on the Timeline" }));
            }
            self.timeline.reveal = Some(control.0);
            self.nodes.centre = Some(nodes::Item::Control(control));
            return;
        }
        // Bones or a curve in hand are shown in place of the layer they bend: their row is
        // under the first layer listed that they bend, so that layer's pegs and groups open,
        // and the deformer's own groups in the node view.
        let bones = self.bones_shown();
        let bent = bones.and_then(|bones| {
            shot.rows().into_iter().find_map(|(node, _)| match node {
                Node::Layer(layer) if shot.layer(layer).is_some_and(|layer| shot.bends(layer, bones)) => Some(Node::Layer(layer)),
                _ => None,
            })
        });
        let Some(node) = bent.or(self.peg.map(Node::Peg)).or(self.layer.map(Node::Layer)) else { return };
        let id = match node {
            Node::Peg(peg) => peg.0,
            Node::Layer(layer) => layer.0,
        };
        let pegs = shot.ancestors(shot.parent_of(node)).filter(|peg| shot.folded.contains(&peg.id));
        let mut commands: Vec<Value> = pegs.map(|peg| json!({ "id": "peg.setFolded", "params": { "peg": peg.id.0, "folded": false } })).collect();
        let mut groups: Vec<&iskra_model::Group> = shot.groups_above(id).collect();
        for group in bones.into_iter().flat_map(|bones| shot.groups_above(bones.0)) {
            if !groups.iter().any(|seen| seen.id == group.id) {
                groups.push(group);
            }
        }
        for group in groups {
            let folds = [("folded", group.folded), ("rowsFolded", group.rows_folded)];
            for (fold, _) in folds.into_iter().filter(|(_, folded)| *folded) {
                commands.push(json!({ "id": "group.set", "params": { "group": group.id.0, fold: false } }));
            }
        }
        if !commands.is_empty() {
            self.run("edit.batch", json!({ "commands": commands, "title": "Show on the Timeline" }));
        }
        if let Some(bones) = bones {
            self.timeline.reveal = Some(bones.0);
            (self.top_view.fit, self.side_view.fit) = (true, true);
            self.nodes.centre = Some(nodes::Item::Deformer(bones));
            return;
        }
        // Scrolled to again, as a row newly selected is, and framed in the top and side views.
        self.timeline.shown_selected = None;
        (self.top_view.fit, self.side_view.fit) = (true, true);
        self.nodes.centre = Some(match node {
            Node::Peg(peg) => nodes::Item::Peg(peg),
            Node::Layer(layer) => nodes::Item::Layer(layer),
        });
    }

    /// The bones or curve Show Selected shows: those picked alone in the node view, or taken
    /// in hand by their row or box while the layer that selected them is still in hand.
    pub(crate) fn bones_shown(&self) -> Option<iskra_model::DeformerId> {
        let shot = self.shot()?;
        let known = |bones: &iskra_model::DeformerId| shot.deformer(*bones).is_some();
        let picked = self.picked.iter().next().filter(|_| self.picked.len() == 1).map(|id| iskra_model::DeformerId(*id)).filter(known);
        let in_hand = self.bones_in_hand.filter(|(_, layer)| self.layer == Some(*layer) && self.peg.is_none()).map(|(bones, _)| bones);
        picked.or(in_hand.filter(known))
    }

    /// The Pose Control of the shot shown that is picked, if one is.
    pub(crate) fn picked_control(&self) -> Option<iskra_model::PoseControlId> {
        let shot = self.shot()?;
        self.picked.iter().map(|node| iskra_model::PoseControlId(*node)).find(|id| shot.control(*id).is_some())
    }

    /// Take into what a render burns in the guides and the aspect mask the viewer shows, which
    /// are what its *Guides* and *Aspect Mask* burn: they are chosen in the View menu.
    fn burn_what_is_shown(&mut self) {
        let burn = &mut self.export.settings.burn_in;
        burn.shown = prefs::Guide::ALL.map(|guide| self.prefs.guides.contains(&guide));
        let mut own =
            self.prefs.user_guides.iter().filter(|guide| guide.shown).map(|guide| iskra_export::burn::OwnGuide { kind: guide.kind, colour: guide.colour });
        burn.own = std::array::from_fn(|_| own.next());
        burn.aspect = self.prefs.aspect_mask;
        // In the colours the viewer shows them in.
        let own = |role| self.prefs.colours.get(&role).copied();
        burn.guide_colour = own(theme::Role::Guides).map_or(iskra_export::burn::GUIDE_COLOUR, |[r, g, b, _]| [r, g, b]);
        burn.mask_colour = own(theme::Role::Mask).unwrap_or([0, 0, 0, iskra_export::burn::MASK_ALPHA]);
    }

    fn delete_peg(&mut self) {
        if let Some(peg) = self.peg.take() {
            self.run("peg.delete", json!({ "peg": peg.0 }));
        }
    }

    fn new_storyboard(&mut self) {
        if let Some(made) = self.run_for("storyboard.new", json!({})) {
            self.storyboard = made["id"].as_u64().map(StoryboardId);
            self.page = Page::Storyboard;
        }
    }

    /// Add a shot to the storyboard and go into it, ready to draw (plan §7.2b): right after
    /// the shot that is being worked on and as long as it, with a board layer; after the last
    /// if no shot of the storyboard is in hand.
    fn new_shot(&mut self) {
        let Some(storyboard) = self.storyboard else { return };
        let params = match self.clip() {
            Some(clip) => json!({ "after": clip.shot.0, "boards": true, "ripple": self.switches.ripple }),
            None => json!({ "storyboard": storyboard.0, "boards": true }),
        };
        if let Some(shot) = self.run_for("shot.new", params).and_then(|made| made["id"].as_u64()) {
            self.set_shot(ShotId(shot));
            self.film_frame = self.film_frame_of(0).unwrap_or(self.film_frame);
        }
    }

    /// The film on the playhead's frame as a picture, where the storyboard's playhead is
    /// inside a transition (plan §7.2b): the two shots, mixed as the transition has them
    /// there. On the Storyboard page their boards on the paper; on the Export page what the
    /// export renders of them, through the pass picked in its bar, on the export's matte, as
    /// the storyboard's movie has it. While the film plays, and standing still or scrubbing
    /// too unless the View menu's switch says the shot in hand is to be seen alone. `None`
    /// anywhere else. It is made by the reference compositor at a size that can be made while
    /// playing, once for each frame of the film.
    fn mixed_picture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        /// The widest a mixed picture is made, in pixels.
        const WIDEST: f64 = 640.0;
        let board = self.storyboard.and_then(|id| self.session.project().storyboards.iter().find(|board| board.id == id).cloned());
        let mixed = board.filter(|_| self.on_film() && (self.playing.is_some() || self.prefs.mix_at_rest)).and_then(|board| board.mixed_at(self.film_frame));
        let Some(mixed) = mixed else {
            // Out of the transition, what it needed in memory is let go.
            for shot in std::mem::take(&mut self.mixing) {
                if Some(shot) != self.shot && self.session.project().shot(shot).is_some() {
                    self.session.unload_shot(shot);
                }
            }
            return None;
        };
        let shots: Vec<ShotId> = [mixed.outgoing, mixed.incoming].into_iter().flatten().map(|(shot, _)| shot).collect();
        for shot in &shots {
            if self.session.project().shot(*shot).is_some_and(|shot| !shot.loaded) && self.session.load_shot(*shot).is_err() {
                return None;
            }
        }
        self.mixing = shots;
        let project = self.session.project().clone();
        let revision = |of: Option<(ShotId, u32)>| of.and_then(|(shot, _)| project.shot(shot)).map_or(0, |shot| shot.revision);
        // What of the shots is seen, and on what.
        let export = (self.page == Page::Export).then_some(&self.export.settings);
        let (work, pass) = match export {
            Some(settings) => (settings.work, self.export_pass.as_deref()),
            None => (Work::Boards, None),
        };
        let seen = format!("{work:?} {pass:?} {:?}", export.map(|settings| (settings.alpha, settings.matte)));
        let of = (revision(mixed.outgoing), revision(mixed.incoming), project.look, seen);
        if let Some((_, texture)) = self.mixes.get(&self.film_frame).filter(|(kept, _)| *kept == of) {
            return Some(texture.id());
        }
        let space = project.settings.working_space;
        let view = iskra_render::View::frame(&project.settings, (WIDEST / f64::from(project.settings.width.max(1))).min(1.0));
        // Each shot on its paper, or the export's matte, before it is mixed.
        let on_paper = |of: Option<(ShotId, u32)>| {
            let (shot, frame) = of?;
            let part = project.shot(shot)?.only(work);
            let part = pass.and_then(|pass| part.seen_as_pass(pass)).unwrap_or(part);
            let picture = iskra_render::composite(&part, &project.palette, space, frame, &view);
            Some(match export {
                Some(settings) => iskra_export::on_matte(&picture, space, settings),
                None => picture.into_iter().map(|[r, g, b, a]| [r + 1.0 - a, g + 1.0 - a, b + 1.0 - a, 1.0]).collect(),
            })
        };
        let (outgoing, incoming) = (on_paper(mixed.outgoing), on_paper(mixed.incoming));
        let pixels = view.width as usize * view.height as usize;
        let together = iskra_render::mix(mixed.kind, mixed.at, outgoing.as_deref(), incoming.as_deref(), pixels);
        let picture = iskra_render::finish(view.width, view.height, &together, space);
        let bytes: Vec<u8> = picture.pixels.iter().flatten().copied().collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &bytes);
        // Not more than a few transitions' worth of pictures are kept.
        if self.mixes.len() > 240 {
            self.mixes.clear();
        }
        let texture = ctx.load_texture("mixed", image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.mixes.insert(self.film_frame, (of, texture));
        Some(id)
    }

    /// A new layer on top of the shot's others, which is then the one drawn on: of vector art,
    /// of pixels, or with `None` of the kind the layer in hand is.
    /// A new layer of the kind `kind` (`bitmap`, `vector` or `text`), or of the default kind.
    fn new_layer(&mut self, kind: Option<&str>) {
        let mut params = json!({ "shot": self.shot.map(|shot| shot.0) });
        if let Some(kind) = kind {
            params["kind"] = json!(kind);
        }
        let made = self.run_for("layer.new", params);
        self.select_made_layer("layer.new", made.as_ref());
    }

    /// Select the layer that the command `id` made, if it makes one: it is what is drawn on next.
    fn select_made_layer(&mut self, id: &str, made: Option<&Value>) {
        if let ("layer.new" | "layer.useAsAnimation", Some(layer)) = (id, made.and_then(|made| made["id"].as_u64())) {
            (self.layer, self.peg, self.picked) = (Some(LayerId(layer)), None, [layer].into());
        }
    }

    /// Write what is spoken under the open storyboard's shots into their panels' dialogue,
    /// from the transcripts of the sounds there. What is written already is kept.
    fn fill_dialogue(&mut self) {
        let Some(storyboard) = self.storyboard else { return };
        if let Some(done) = self.run_for("storyboard.fillDialogue", json!({ "storyboard": storyboard.0 })) {
            let (filled, kept) = (done["filled"].as_u64().unwrap_or(0), done["kept"].as_u64().unwrap_or(0));
            // Not an error, but it is said where errors are: what was done is not seen at a glance.
            self.error = (kept > 0).then(|| format!("{filled} panels were given their dialogue; {kept} keep what was written in them already"));
        }
    }

    /// Whether there is a timeline to put a marker or an in or out point on: the film's on
    /// the Storyboard page, the shot's own elsewhere.
    fn has_timeline(&self) -> bool {
        if self.page == Page::Storyboard { self.storyboard.is_some() } else { self.shot.is_some() }
    }

    /// Run the command `what` of that timeline, the open storyboard's or the shot's, with
    /// `params`.
    fn on_timeline(&mut self, what: &str, mut params: Value) {
        let of = if self.page == Page::Storyboard { self.storyboard.map(|id| ("storyboard", id.0)) } else { self.shot.map(|id| ("shot", id.0)) };
        if let Some((kind, id)) = of {
            params[kind] = json!(id);
            self.run(&format!("{kind}.{what}"), params);
        }
    }

    /// Put the playhead on the next marker of that timeline, the open storyboard's or the
    /// shot's, or on the one before: the nearest after the playhead's frame, or before it.
    /// Where there is none that way, the playhead stays.
    fn go_to_marker(&mut self, next: bool) {
        let project = self.session.project().clone();
        let frames: Vec<u32> = if self.page == Page::Storyboard {
            self.storyboard.and_then(|id| project.storyboard(id)).map(|board| board.markers.iter().map(|marker| marker.frame).collect())
        } else {
            self.shot().map(|shot| shot.markers.iter().map(|marker| marker.frame).collect())
        }
        .unwrap_or_default();
        let at = self.playhead();
        let to = if next { frames.iter().copied().filter(|frame| *frame > at).min() } else { frames.iter().copied().filter(|frame| *frame < at).max() };
        if let Some(frame) = to {
            self.set_playhead(frame);
            self.playing = None;
        }
    }

    /// Run a command of that timeline with the playhead's frame under the name `key`.
    fn at_playhead(&mut self, what: &str, key: &str) {
        self.on_timeline(what, json!({ key: self.playhead() }));
    }

    /// Split the shot under the playhead in two at the playhead's frame.
    fn split_shot(&mut self) {
        if let Some(shot) = self.shot.filter(|_| !self.in_gap) {
            self.run("shot.split", json!({ "shot": shot.0, "frame": self.tools.frame }));
        }
    }

    /// Merge the shot that is being worked on with the one that follows it on the storyboard.
    /// With several shots picked, the first of them and every picked one that follows it with
    /// no gap are merged into one, in one step.
    fn merge_shot(&mut self) {
        let Some(clip) = self.clip() else { return };
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)) else { return };
        let picked = self.storyboard_view.picked_shots.clone();
        let several = picked.len() > 1;
        let next_of = |clip: &iskra_model::Clip| board.clips().iter().find(|other| other.start == clip.end()).copied();
        let first = board.clips().iter().find(|clip| several && picked.contains(&clip.shot)).copied().unwrap_or(clip);
        let mut merged = vec![first];
        while let Some(next) = merged.last().and_then(next_of) {
            if several && !picked.contains(&next.shot) {
                break;
            }
            merged.push(next);
            if !several {
                break;
            }
        }
        // The others' drawings have to be in memory to come over.
        for clip in &merged {
            if let Err(problem) = self.session.load_shot(clip.shot) {
                self.error = Some(problem.to_string());
                return;
            }
        }
        let commands: Vec<Value> = merged.iter().skip(1).map(|_| json!({ "id": "shot.merge", "params": { "shot": first.shot.0 } })).collect();
        match commands.len() {
            0 | 1 => self.run("shot.merge", json!({ "shot": first.shot.0 })),
            _ => self.run("edit.batch", json!({ "commands": commands, "title": "Merge Shots" })),
        }
    }

    /// Move the shot that is being worked on before the one before it on the storyboard, or
    /// after the one after it: the two change places, and a gap between them stays.
    fn move_shot(&mut self, later: bool) {
        let Some(clip) = self.clip() else { return };
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)) else { return };
        let Some(at) = board.clips().iter().position(|other| other.shot == clip.shot) else { return };
        let place = if later { at + 1 } else { at.saturating_sub(1) };
        self.reorder_shot(clip.shot, place, if later { "Move Shot Later" } else { "Move Shot Earlier" });
    }

    /// Put `shot` at `place` among the storyboard's shots, as [`boards::reorder`] does, in one
    /// step called `title`.
    fn reorder_shot(&mut self, shot: ShotId, place: usize, title: &str) {
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)) else { return };
        let Some((commands, starts)) = boards::reorder(board, shot, place) else { return };
        let open = self.clip();
        self.run("edit.batch", json!({ "commands": commands, "title": title }));
        // The playhead stays on the same frame of the shot that is open, if that moved.
        if let Some(clip) = open
            && let Some((_, start)) = starts.iter().find(|(moved, _)| *moved == clip.shot)
        {
            self.film_frame = start + self.tools.frame.saturating_sub(clip.in_point);
        }
    }

    /// A panel at the playhead, with a new empty drawing on each of the shot's board layers
    /// held until the next panel, to draw it on: one step.
    fn new_panel(&mut self) {
        let Some(shot) = self.shot().filter(|_| !self.in_gap).cloned() else { return };
        let frame = self.tools.frame;
        let next = shot.panels().iter().map(|panel| panel.frame).find(|start| *start > frame).unwrap_or(shot.duration);
        let mut commands = vec![json!({ "id": "panel.add", "params": { "shot": shot.id.0, "frame": frame } })];
        let boards = shot.layers.iter().filter(|layer| shot.is_board(layer.id));
        commands.extend(
            boards.map(
                |layer| json!({ "id": "drawing.newDrawing", "params": { "layer": layer.id.0, "frame": frame, "hold": next.saturating_sub(frame).max(1) } }),
            ),
        );
        self.run("edit.batch", json!({ "commands": commands, "title": "New Panel" }));
    }

    fn duplicate_shot(&mut self) {
        let Some(shot) = self.shot else { return };
        let params = json!({ "shot": shot.0, "ripple": self.switches.ripple });
        if let Some(copy) = self.run_for("shot.duplicate", params).and_then(|made| made["id"].as_u64()) {
            self.take_made_shot(ShotId(copy));
        }
    }

    /// A shot just made or copied on the storyboard becomes the one in hand and the only one
    /// picked (the user's, 2026-12-14): the one it was made from is let go, so it does not
    /// stay lit beside it.
    fn take_made_shot(&mut self, shot: ShotId) {
        self.set_shot(shot);
        let view = &mut self.storyboard_view;
        view.pick_nothing();
        view.picked_shots = vec![shot];
    }

    /// The shot in hand taken off its storyboard, kept in the project (the user's,
    /// 2026-12-09): shots are deleted on the Media page only.
    fn remove_shot(&mut self) {
        if let Some(shot) = self.shot {
            self.run("storyboard.remove", json!({ "shot": shot.0 }));
        }
    }

    /// The shot in hand is on a storyboard, to be taken off it.
    fn shot_on_storyboard(&self) -> bool {
        self.shot.is_some_and(|shot| self.session.project().storyboard_of(shot).is_some())
    }

    /// Carry out what was asked for in the project bin or on the storyboard timeline.
    fn item_actions(&mut self, ctx: &egui::Context, actions: Vec<items::Action>) {
        let ctx = ctx.clone();
        for action in actions {
            match action {
                items::Action::SelectShot(shot) => self.set_shot(shot),
                items::Action::Seek(frame) => {
                    self.film_frame = frame;
                    self.playing = None;
                    // Elsewhere than on the Storyboard page, whose playhead is of the film, it
                    // is the shot under that frame of the film that is opened, on that frame.
                    let project = self.session.project().clone();
                    let under = self
                        .storyboard
                        .and_then(|id| project.storyboard(id))
                        .and_then(|board| board.clips().iter().find(|c| (c.start..c.end()).contains(&frame)).copied());
                    if let (true, Some(clip)) = (self.page != Page::Storyboard, under) {
                        self.set_shot(clip.shot);
                        (self.tools.frame, self.film_frame) = (clip.in_point + frame - clip.start, frame);
                    }
                }
                items::Action::SelectLayer(layer) => {
                    // A board taken in hand puts the Camera tool down, as another node does in
                    // the node view.
                    if self.tools.tool == Tool::Camera {
                        self.tools.tool = self.before_camera.take().unwrap_or(Tool::Transform);
                    }
                    (self.layer, self.peg) = (Some(layer), None);
                    // Properties shows the board, not the shots that were picked.
                    self.storyboard_view.picked_shots.clear();
                }
                items::Action::SelectCamera => self.select_camera(),
                // The razor's cut: the shot is in memory first, as a split needs.
                items::Action::Split(shot, frame) => match self.session.load_shot(shot) {
                    Ok(_) => self.run("shot.split", json!({ "shot": shot.0, "frame": frame })),
                    Err(problem) => self.error = Some(problem.to_string()),
                },
                items::Action::Bar(asked) => self.answer_bar(&ctx, asked),
                items::Action::Command(id) => {
                    if let Some(command) = commands::command(id).filter(|command| (command.enabled)(self)) {
                        (command.run)(self, &ctx);
                    }
                }
                items::Action::OpenShot(shot) => {
                    self.set_shot(shot);
                    self.page = Page::Animation;
                }
                items::Action::Reorder(shot, place) => self.reorder_shot(shot, place, "Move Shot"),
                items::Action::OpenStoryboard(storyboard) => {
                    self.storyboard = Some(storyboard);
                    self.page = Page::Storyboard;
                }
                items::Action::Drag(dragged) => self.item_drag = Some(dragged),
                items::Action::Delete(items) => {
                    let question = media::delete_question(self.session.project(), &items);
                    if dialogs::confirm("Delete from the Project", &question, "Delete") {
                        self.delete_items(&items);
                        self.media.selected.clear();
                    }
                }
                items::Action::Place(media) => self.place_media(media),
                items::Action::Listen(media) => self.listen(media),
                items::Action::Relink(media) => {
                    let sound = self.session.project().media(media).is_some_and(|media| matches!(media.kind, iskra_model::MediaKind::Sound { .. }));
                    if let Some(path) = dialogs::relink_media(sound) {
                        self.run("media.relink", json!({ "media": media.0, "path": path }));
                        self.forget_files(&[media]);
                    }
                }
                items::Action::Refresh(media) => self.refresh_media(&media),
                items::Action::Record(play) => self.start_recording(&ctx, play),
                items::Action::StopRecording => self.stop_recording(),
                items::Action::Transcript(media) => {
                    if let Some(path) = dialogs::import_transcript() {
                        self.run("media.setTranscript", json!({ "media": media.0, "path": path }));
                    }
                }
                items::Action::SendOut(shots) => self.ask_send_out(shots),
                items::Action::RenameShots(shots) => self.renaming_shots = Some(shots),
                items::Action::SetRole(shot, role, character) => self.set_shot_role(shot, role, character),
                items::Action::BringBack(shot) => self.ask_bring_back(shot),
                // A shot made or copied here becomes the current one.
                items::Action::Run(id, params) => {
                    let all = self.for_all_picked(id, &params);
                    if !all.is_empty() {
                        self.run_several(all);
                        continue;
                    }
                    // A shot deleted from the pool may not be loaded, and undo wants its drawings.
                    let unloaded = params["shot"].as_u64().map(ShotId).filter(|shot| self.session.project().shot(*shot).is_some_and(|shot| !shot.loaded));
                    if let (true, Some(shot)) = (id == "shot.delete", unloaded) {
                        self.run("shot.load", json!({ "shot": shot.0 }));
                    }
                    let on_storyboard = !params["storyboard"].is_null() || !params["after"].is_null() || id == "shot.duplicate";
                    let made = self.run_for(id, params).and_then(|made| made["id"].as_u64());
                    if let (true, Some(shot)) = (on_storyboard && id.starts_with("shot."), made) {
                        self.take_made_shot(ShotId(shot));
                    } else if let (true, Some(layer)) = (id == "layer.new", made) {
                        (self.layer, self.peg) = (Some(LayerId(layer)), None);
                    }
                    // A shot that was moved or trimmed keeps the playhead on the frame it was on.
                    if id.starts_with("storyboard.") && !self.in_gap {
                        self.film_frame = self.film_frame_of(self.tools.frame).unwrap_or(self.film_frame);
                    }
                }
            }
        }
    }

    /// Draw one frame of the whole window.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        timings::set(self.prefs.log_timings, &self.log);
        let began = std::time::Instant::now();
        self.frame_ui(ui);
        timings::frame(began, || self.timings_state());
    }

    /// What the project and the window hold, for the timings in the log: what grows as the
    /// work does.
    fn timings_state(&self) -> String {
        let project = self.session.project();
        let shots = project.shots.iter();
        let layers: usize = shots.clone().map(|shot| shot.layers.len()).sum();
        let drawings: usize = shots.flat_map(|shot| &shot.layers).map(|layer| layer.drawings.len()).sum();
        let mut system = sysinfo::System::new();
        let memory = sysinfo::get_current_pid().ok().and_then(|pid| {
            system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), false);
            system.process(pid).map(|process| process.memory())
        });
        format!(
            "{} shots, {layers} layers, {drawings} drawings, {} undo steps, {} tile textures kept, {}",
            project.shots.len(),
            self.session.history().entries().len(),
            self.viewport.tiles_kept(),
            memory.map_or("the memory used unknown".to_string(), |bytes| format!("{} MB of memory used", bytes / 1_000_000)),
        )
    }

    fn frame_ui(&mut self, ui: &mut egui::Ui) {
        // The typefaces installed on the first frame are only there from the next: the start
        // window, the first thing drawn, waits for them, as its heading is in one of them.
        let first = self.styled.is_none();
        self.style(ui.ctx());
        if first && self.start.is_some() {
            ui.ctx().request_repaint();
            return;
        }
        if self.start_window(ui) {
            return;
        }
        ui.input(|i| {
            self.stylus.update(&i.events);
            if self.prefs.log_strokes {
                self.pen_log.watch(&self.log, &i.events, self.stylus.sample());
            }
        });
        self.keep_current();
        // A take that could not be heard is over, and why is said.
        if let Some(problem) = self.sound.recorder.problem() {
            (self.sound.recording_from, self.error) = (None, Some(problem));
        }
        if self.sound.recording_from.is_some() {
            ui.ctx().request_repaint();
        }
        self.hold_panels(ui);
        self.play(ui);
        self.tally_playback(ui);
        self.follow_playhead();
        self.load_shot();
        self.housekeeping(ui);
        self.tools.frame = self.tools.frame.min(self.shot().map_or(0, |s| s.duration.saturating_sub(1)));
        self.shortcuts(ui.ctx());

        // A frame made for the playback cache that kept the window waiting is said in the
        // log, the slowest of a few seconds at a time, so that it can be told from other waits.
        let now = ui.input(|i| i.time);
        self.slow_cache = match (self.slow_cache, self.viewport.cache_took.take().filter(|took| *took >= SLOW_CACHE)) {
            (None, Some(took)) => Some((now, took)),
            (Some((since, slowest)), took) => Some((since, slowest.max(took.unwrap_or(0.0)))),
            (None, None) => None,
        };
        if let Some((_, slowest)) = self.slow_cache.take_if(|(since, _)| now - *since >= 3.0) {
            self.log.say(format!("playback cache: a frame took {:.0} ms to make, and the window waited that long", slowest * 1000.0));
        }
        // The menus read from the disk only now and then.
        let listed_at = ui.input(|i| i.time);
        let keymaps = self.keymaps_folder();
        self.listed.refresh(listed_at, &self.prefs.recent_files, keymaps.as_deref());
        // Where the system has the app's menus in a bar of its own, the window has none.
        if !self.system_menus {
            egui::Panel::top("menu").show(ui, |ui| egui::MenuBar::new().ui(ui, |ui| self.menus(ui)));
        }
        egui::Panel::bottom("pages").show(ui, |ui| self.page_bar(ui));
        if self.page.draws() {
            if self.options_bar {
                egui::Panel::top("options").show(ui, |ui| self.tool_options(ui));
            }
            egui::Panel::left("tools").resizable(false).exact_size(46.0).show(ui, |ui| {
                self.tools_strip(ui);
                // Under them the parts of the bars that were put there.
                let strip = ui.max_rect().expand2(egui::vec2(8.0, 0.0));
                let mut layout = std::mem::take(&mut self.prefs.tools_bar);
                layout.show_column(ui, strip, |ui, part| self.bar_part(ui, Panel::ToolProperties, part));
                self.prefs.tools_bar = layout;
                self.run_bar_asked(ui.ctx());
            });
        }
        if self.page == Page::Export {
            self.export_page(ui);
        } else {
            let gaps = Theme::of(ui.ctx()).border;
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(gaps)).show(ui, |ui| self.dock(ui));
        }
        self.detached_windows(ui.ctx());
        self.workspace_name(ui.ctx());
        self.about(ui.ctx());
        self.print_window(ui.ctx());
        self.report_window(ui.ctx());
        self.layouts_window(ui.ctx());
        self.trace_window(ui.ctx());
        self.rename_shots_window(ui.ctx());
        self.rig_window(ui.ctx());
        self.day_skin_window(ui.ctx());
        self.skins_window(ui.ctx());
        self.rig_progress(ui.ctx());
        self.settings_window(ui.ctx());
        self.template_window(ui.ctx());
        self.apply_window(ui.ctx());
        self.import_animation_window(ui.ctx());
        self.send_out_window(ui.ctx());
        self.bring_back_window(ui.ctx());
        self.brush_report_window(ui.ctx());
        self.brush_reading_window(ui.ctx());
        self.guides_window(ui.ctx());
        // Files let go on the window.
        let dropped: Vec<std::path::PathBuf> =
            ui.input(|i| i.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).filter(|path| !path.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.files_dropped(&dropped);
        }
        self.script_dialog_window(ui.ctx());
        let mut palette = std::mem::take(&mut self.palette);
        let chosen = palette.show(ui.ctx(), self);
        self.palette = palette;
        if let Some(chord) = self.deselecting.take()
            && ui.input_mut(|i| chord.consume(i))
        {
            self.deselect();
        }
        match chosen {
            Some(commands::Picked::Command(command)) => (command.run)(self, ui.ctx()),
            Some(commands::Picked::Script(id)) => self.run_script_command(id),
            Some(commands::Picked::Brush(group, name)) => self.take_brush(&group, &name),
            None => {}
        }
        // What the status bar says of a problem, the log says too, once.
        if self.error != self.logged_error {
            if let Some(problem) = &self.error {
                self.log.say(problem.as_str());
            }
            self.logged_error = self.error.clone();
        }
    }

    /// Run the commands whose shortcuts were pressed, as the keymap says.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        // While a script's dialog is open, the keys are the dialog's.
        if self.script_dialog.is_some() {
            return;
        }
        // Keys are text only while a text field has the focus, or had it as the frame began:
        // the Escape or Enter that let it go is the field's too, not a Deselect. egui also
        // walks the focus from widget to widget on Tab; here Tab is a shortcut like any other,
        // so that is undone.
        let typing = std::mem::replace(&mut self.was_typing, ctx.text_edit_focused()) || ctx.text_edit_focused();
        if !typing && let Some(focused) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(focused));
        }
        // The system's cut, copy and paste shortcuts arrive as events, not as keys.
        for event in ctx.input(|i| i.events.clone()).into_iter().filter(|_| !typing) {
            match event {
                egui::Event::Copy => self.copy(ctx, "drawing.copy"),
                egui::Event::Cut => self.copy(ctx, "drawing.cut"),
                egui::Event::Paste(_) => self.paste(),
                _ => {}
            }
        }
        // A key pressed for a command in the Settings window is its new key, and runs nothing.
        if self.shortcut_capture.is_some() {
            return;
        }
        for (chord, id) in self.keys.clone().in_order() {
            // A key that types a character belongs to the text field while one has the focus.
            if typing && chord.is_typing() {
                continue;
            }
            // While a polyline is clicked out, Enter finishes it and Backspace takes a corner back.
            if self.viewport.polyline_open() && [egui::Key::Enter, egui::Key::Backspace, egui::Key::Delete].contains(&chord.key) {
                continue;
            }
            // Escape is first of all for what is open: a menu, a window, a line being clicked
            // out, a box being typed in. Deselect has it at the end of the frame, if it is left.
            if id == "edit.deselect" {
                let busy = egui::Popup::is_any_open(ctx) || self.viewport.polyline_open() || self.viewport.text.editing.is_some() || self.swatch_window_open();
                if !busy && self.can_deselect() {
                    self.deselecting = Some(chord);
                }
                continue;
            }
            // A command that can't run now leaves its key for whoever else wants it.
            if let Some(command) = commands::command(id)
                && (command.enabled)(self)
                && ctx.input_mut(|i| chord.consume(i))
            {
                (command.run)(self, ctx);
            } else if let Some(script) = self.scripts.iter().find(|script| script.id == id).map(|script| script.id)
                && ctx.input_mut(|i| chord.consume(i))
            {
                self.run_script_command(script);
            }
        }
    }

    /// The folder of the user's own keymap files: `keymaps` beside the preferences file.
    fn keymaps_folder(&self) -> Option<std::path::PathBuf> {
        Some(self.prefs_file.as_ref()?.0.parent()?.join("keymaps"))
    }

    /// The dock area: the page's panels as the layout places them (plan §7.4).
    fn dock(&mut self, ui: &mut egui::Ui) {
        // Where sound can be let go of is said again by the timelines that are drawn now.
        (self.storyboard_view.sound_drop, self.timeline.sound_drop) = (None, None);
        let area = ui.available_rect_before_wrap();
        let theme = Theme::of(ui.ctx());
        let mut groups = Vec::new();
        if self.view_only {
            groups.push(Group { rect: area, content: area, panels: vec![Panel::Viewport], active: 0 });
        } else {
            dock::layout(ui, self.prefs.layouts.of_mut(self.page), area, "", &mut groups);
        }
        self.library_area = groups.iter().find(|group| group.showing() == Some(Panel::Library)).map(|group| group.content);
        let (mut done, mut tabs) = (Vec::new(), Vec::new());
        for group in &groups {
            ui.painter().rect_filled(group.rect, 0.0, theme.surface);
            if !self.view_only {
                let (actions, placed) = dock::tab_strip(ui, group);
                done.extend(actions);
                tabs.extend(placed);
            }
            let Some(panel) = group.showing() else { continue };
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(group.content).id_salt(("panel", panel)));
            inside.set_clip_rect(group.content.intersect(ui.clip_rect()));
            self.panel(&mut inside, panel);
        }
        #[cfg(test)]
        {
            self.dock_drawn = (tabs.clone(), groups.clone());
        }
        for action in done {
            match action {
                TabAction::Activate(panel) => {
                    self.prefs.layouts.of_mut(self.page).activate(panel);
                }
                TabAction::Close(panel) => self.close_panel(panel),
                TabAction::Drag(panel) => self.tab_drag = Some(panel),
                TabAction::Detach(panel) => self.detach(panel),
                TabAction::AddPart(panel, part) => {
                    let mut layout = self.prefs.bar(self.page, panel);
                    layout.add(panel, part);
                    self.prefs.set_bar(self.page, panel, layout);
                }
            }
        }
        self.drop_template(ui, &groups);
        self.drop_items(ui);
        // A tab being dragged: show where it would land, and put it there when it is let go.
        let Some(panel) = self.tab_drag else { return };
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let target = pos.and_then(|pos| Some((pos, groups.iter().find(|g| g.rect.contains(pos))?)));
        if let Some((pos, group)) = target {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let zone = dock::drop_zone(group.rect, pos);
            ui.painter().rect_filled(dock::zone_rect(group.rect, zone), 0.0, theme.accent.gamma_multiply(0.25));
            if !down && let Some(anchor) = group.panels.iter().copied().find(|p| *p != panel) {
                let layout = self.prefs.layouts.of_mut(self.page);
                match zone {
                    // On a tab it goes before that tab; elsewhere in the middle, last.
                    Zone::Center => layout.insert_tab(panel, anchor, tabs.iter().find(|(_, tab)| tab.contains(pos)).map(|(p, _)| *p)),
                    zone => layout.dock_panel(panel, anchor, zone),
                };
            }
        }
        if !down {
            self.tab_drag = None;
        }
    }

    /// The little window that asks for the name of a workspace to save. Saving under a name
    /// that is taken replaces that workspace.
    fn workspace_name(&mut self, ctx: &egui::Context) {
        let Some(name) = self.naming_workspace.as_mut() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let window = egui::Window::new("Save Workspace").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            let field = ui.add(egui::TextEdit::singleline(name).hint_text("Name"));
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            crate::form::keep_focus(&field);
            ui.horizontal(|ui| {
                let named = !name.trim().is_empty();
                if ui.add_enabled(named, egui::Button::new("Save")).clicked() || (entered && named) {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        if let (Some(save), Some(name)) = (done, self.naming_workspace.clone()) {
            if save {
                self.prefs.workspaces.insert(name.trim().to_string(), self.prefs.layouts.of_mut(self.page).clone());
                if !self.prefs.keep_layouts {
                    self.prefs.fixed_layouts = Some(self.prefs.layouts.clone());
                }
            }
            self.naming_workspace = None;
        }
    }

    /// The Make Vector Layer window: how the pixels of the layer's drawings are traced into
    /// vector art, as the layer is made a vector layer.
    fn trace_window(&mut self, ctx: &egui::Context) {
        let Some(mut trace) = self.tracing.clone() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut go = false;
        let window = egui::Window::new("Make Vector Layer").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.open(&mut open).show(ctx, |ui| {
            ui.label("A layer holds one kind of art: the pixels of all its drawings, lines and colour, are traced into shapes, each of the swatch it was painted with.");
            ui.add(egui::Slider::new(&mut trace.detail, 0.0..=100.0).text("Detail"))
                .on_hover_text("How closely the shapes follow the pixels: more is closer, with more points");
            ui.add(egui::Slider::new(&mut trace.corners, 0.0..=100.0).text("Corners")).on_hover_text("How many corners stay sharp: less is rounder");
            ui.add(egui::Slider::new(&mut trace.specks, 0..=100).text("Leave out specks")).on_hover_text("Specks of fewer pixels than this are left out");
            ui.checkbox(&mut trace.lines, "Lines as strokes").on_hover_text(
                "Lines become strokes along their middle, which the point editor and the deformers move by few points. Off, everything becomes filled outlines",
            );
            ui.add_enabled_ui(trace.lines, |ui| {
                ui.add(egui::Slider::new(&mut trace.line_width, 1.0..=60.0).text("Widest line"))
                    .on_hover_text("Wider than this, in the drawing's pixels, is an area and becomes a filled outline");
            });
            ui.separator();
            // The drawing on this frame, painted and as these settings trace it.
            let shot = self.shot.and_then(|id| self.session.project().shot(id).cloned());
            let drawing = shot.as_ref().zip(self.layer).and_then(|(shot, layer)| {
                let entry = shot.layer(layer)?.drawing_at(self.tools.frame)?;
                Some((entry.id, entry.drawing.clone()))
            });
            let (palette, styles) = (self.session.project().palette.clone(), shot.map(|shot| shot.styles.clone()).unwrap_or_default());
            self.trace_preview.show(ui, drawing, &trace, &palette, &styles);
            ui.separator();
            ui.horizontal(|ui| {
                go = ui.button("Trace").clicked();
                if ui.button("Cancel").clicked() {
                    self.tracing = None;
                }
            });
        });
        if self.tracing.is_none() || !open {
            self.tracing = None;
            self.trace_preview.clear();
            return;
        }
        self.tracing = Some(trace.clone());
        if go {
            self.trace_with(&trace);
        }
    }

    /// Trace the art layer in hand into vector art as `trace` says, of every drawing of the
    /// layer or the one shown, as the Make Vector Art window's *Trace* does; and close it.
    fn trace_with(&mut self, trace: &iskra_drawing::Trace) {
        self.tracing = None;
        self.trace_preview.clear();
        let Some(layer) = self.layer else { return };
        self.run("layer.setArtMode", json!({ "layer": layer.0, "mode": "vector", "trace": trace }));
    }

    /// What the Storyboard PDF window's header says: the project's name and today's date.
    fn print_heading(&self) -> iskra_export::pages::Heading {
        iskra_export::pages::Heading { project: self.name(), date: iskra_export::pages::today() }
    }

    /// The project with `shots` in memory: those that are not are read from the file, without
    /// loading them, as the Panels view's cards are.
    fn printable(&mut self, shots: &[ShotId]) -> iskra_model::Project {
        let mut project = (**self.session.project()).clone();
        for id in shots {
            let Some(at) = project.shots.iter().position(|shot| shot.id == *id && !shot.loaded) else { continue };
            if let Ok(Some(read)) = self.session.peeked_shot(*id) {
                project.shots[at] = Arc::new(read);
            }
        }
        project
    }

    /// The Storyboard PDF window, and the PDF it is writing.
    fn print_window(&mut self, ctx: &egui::Context) {
        match self.print.finished() {
            Some(Ok(written)) if !cfg!(test) => dialogs::open_file(&written.pdf),
            Some(Err(why)) => self.error = Some(why),
            _ => {}
        }
        if !self.print.open {
            return;
        }
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)) else {
            self.print.open = false;
            return;
        };
        let (heading, picked) = (self.print_heading(), self.storyboard_view.picked_shots.clone());
        // What is set, and the presets, are the preferences': kept when the app closes.
        let mut window = std::mem::take(&mut self.print);
        if !window.loaded {
            (window.options, window.pngs, window.presets) = (self.prefs.print_options.clone(), self.prefs.print_pngs, self.prefs.print_presets.clone());
            window.loaded = true;
        }
        let asked = window.show(ctx, &project, board, &picked, &heading, &mut |shots| self.printable(shots));
        (self.prefs.print_options, self.prefs.print_pngs, self.prefs.print_presets) = (window.options.clone(), window.pngs, window.presets.clone());
        self.print = window;
        if asked == Some(print::Asked::Export)
            && let Some(path) = dialogs::export_pdf(&format!("{} {}", self.name(), board.name))
        {
            self.print_to(path);
        }
    }

    /// Write the open storyboard's pages to the PDF at `path`, as the window's options say.
    fn print_to(&mut self, path: std::path::PathBuf) {
        let Some(board) = self.storyboard.and_then(|id| self.session.project().storyboard(id)).cloned() else { return };
        let shots: Vec<ShotId> = board.clips().iter().map(|clip| clip.shot).collect();
        let project = self.printable(&shots);
        let heading = self.print_heading();
        self.print.start(project, board.id, heading, path);
    }

    /// The About window: what the app is, its version and its licence.
    fn about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let window = egui::Window::new("About Iskra").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]);
        window.open(&mut open).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("Iskra");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.weak("Iskra is the spark of life that animation gives a drawing.");
                ui.add_space(6.0);
                ui.weak(format!("Free and open source, under {}.", env!("CARGO_PKG_LICENSE").replace(" OR ", " or ")));
            });
        });
        self.about_open = open;
    }

    /// Close a panel, unless it is the last one open.
    fn close_panel(&mut self, panel: Panel) {
        if self.prefs.layouts.of_mut(self.page).panels().len() > 1 {
            self.prefs.layouts.of_mut(self.page).close(panel);
        }
    }

    /// Give a panel a window of its own (plan §7.4), which shows it on every page. The last
    /// panel of a page stays docked.
    fn detach(&mut self, panel: Panel) {
        if self.prefs.layouts.of(self.page).panels().len() <= 1 || self.prefs.detached.contains(&panel) {
            return;
        }
        for layout in self.prefs.layouts.all_mut() {
            if layout.panels() != [panel] {
                layout.close(panel);
            }
        }
        self.prefs.detached.push(panel);
    }

    /// Put a detached panel back into the dock of the page that is showing.
    fn attach(&mut self, panel: Panel) {
        self.prefs.detached.retain(|detached| *detached != panel);
        self.open_panel(panel);
    }

    /// Open a panel in the dock of the page that is showing, in its usual place: the timeline
    /// under the viewport, the others as tabs of the sidebar.
    fn open_panel(&mut self, panel: Panel) {
        let layout = self.prefs.layouts.of_mut(self.page);
        // The node view and the views from above and from the side are tabs of the viewport's
        // place: they are all views of the shot.
        if matches!(panel, Panel::NodeView | Panel::TopView | Panel::SideView) && layout.contains(Panel::Viewport) {
            layout.open_near(panel, Panel::Viewport);
            return;
        }
        // The curves and the timeline go together: both are about time. The log's lines are
        // long, and it is wide there.
        if matches!(panel, Panel::Curves | Panel::Log) && layout.contains(Panel::Timeline) {
            layout.open_near(panel, Panel::Timeline);
        } else if panel == Panel::Timeline && !layout.contains(panel) && layout.contains(Panel::Curves) {
            layout.insert_tab(panel, Panel::Curves, Some(Panel::Curves));
        } else if !(panel == Panel::Timeline && !layout.contains(panel) && layout.dock_panel(panel, Panel::Viewport, Zone::Bottom)) {
            // The sidebar is where its first panel that is still open is.
            let sidebar = [Panel::Palette, Panel::Brushes, Panel::OnionSkin, Panel::History, Panel::Properties];
            let near = sidebar.into_iter().find(|near| *near != panel && layout.contains(*near)).unwrap_or(Panel::Palette);
            layout.open_near(panel, near);
        }
    }

    /// Show the detached panels, each in its own window. Closing the window docks the panel
    /// again. Where the system can't give a second window, they float inside the main one.
    fn detached_windows(&mut self, ctx: &egui::Context) {
        for panel in self.prefs.detached.clone() {
            // A panel a page still has docked, as its only one, shows there.
            if self.prefs.layouts.of(self.page).contains(panel) {
                continue;
            }
            let size = if panel == Panel::Viewport { [960.0, 640.0] } else { [520.0, 420.0] };
            let window = egui::ViewportBuilder::default().with_title(format!("{} — Iskra", panel.title())).with_inner_size(size);
            let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(("panel", panel)), window, |ui, class| {
                let embedded = class == egui::ViewportClass::EmbeddedWindow;
                let dock_it = embedded && ui.button("Dock").on_hover_text("Put the panel back into the window's layout").clicked();
                egui::Frame::NONE.fill(Theme::of(ui.ctx()).surface).show(ui, |ui| {
                    let rect = ui.available_rect_before_wrap();
                    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("detached", panel)));
                    inside.set_clip_rect(rect);
                    self.panel(&mut inside, panel);
                    ui.allocate_rect(rect, egui::Sense::hover());
                });
                dock_it || ui.input(|i| i.viewport().close_requested())
            });
            if closed {
                self.attach(panel);
            }
        }
    }

    /// Open a panel that is closed, beside where it is by default; bring one that is behind
    /// another tab to the front; close one that is showing. A detached panel is docked again.
    fn toggle_panel(&mut self, panel: Panel) {
        if self.prefs.detached.contains(&panel) {
            self.attach(panel);
        } else if self.prefs.layouts.of_mut(self.page).shows(panel) {
            self.close_panel(panel);
        } else if !self.prefs.layouts.of_mut(self.page).activate(panel) {
            self.open_panel(panel);
        }
    }

    /// Show a shot on the Animation page, with `node` in hand, a layer or a peg, on `frame`:
    /// where a check of the Game export found something.
    fn go_to(&mut self, shot: ShotId, node: Option<u64>, frame: Option<u32>) {
        if self.session.project().shot(shot).is_none() {
            return;
        }
        self.set_shot(shot);
        self.page = Page::Animation;
        if let Some(node) = node {
            let project = self.session.project();
            let shot = project.shot(shot).expect("found above");
            if shot.layer(LayerId(node)).is_some() {
                (self.layer, self.peg) = (Some(LayerId(node)), None);
            } else if shot.peg(PegId(node)).is_some() {
                (self.layer, self.peg) = (None, Some(PegId(node)));
            }
        }
        if let Some(frame) = frame {
            self.tools.frame = frame;
            self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
        }
    }

    /// Files that were let go on the window: a brush file's brushes come in as *Import
    /// Brushes* brings them. Other kinds of file are brought in from their menus.
    fn files_dropped(&mut self, paths: &[std::path::PathBuf]) {
        let mut others = 0;
        let mut palettes = Vec::new();
        for path in paths {
            if iskra_io::is_brush_file(path) {
                self.import_brushes(path);
            } else if iskra_io::is_palette_file(path) {
                palettes.push(path.clone());
            } else {
                others += 1;
            }
        }
        // Each palette file is a palette of its own, as *Import Palette* makes it.
        if !palettes.is_empty() {
            self.import_palettes(&palettes, palette::PaletteImport::New);
        }
        if others > 0 {
            let said = "only brush files (.abr, .iskrabrushes) and palette files (.iskrapalette, .gpl, .aco, .ase) are brought in by dropping them on \
                        the window: use the File menu for the rest";
            self.error = Some(said.to_string());
        }
    }

    /// The Text panel (plan §4.19): the fonts, and the format of the box being typed in, or of
    /// the next box made.
    fn text_format_panel(&mut self, ui: &mut egui::Ui) {
        let fonts = text_tool::fonts();
        let editing = self.viewport.text.editing;
        let edited = editing.and_then(|e| {
            let layer = self.session.project().layer(e.layer)?;
            let text = layer.drawing(e.drawing)?.drawing.texts.get(e.index)?.clone();
            Some((e, layer.density, text))
        });
        // The size in the shot's pixels; the box's is in its drawing's.
        let format = match &edited {
            Some((_, density, text)) => iskra_model::TextFormat { size: text.format.size / density, ..text.format.clone() },
            None => iskra_model::TextFormat { swatch: self.tools.swatch, ..self.viewport.text.format.clone() },
        };
        // The kerning before the letter after the cursor, with nothing picked.
        let cursor = editing.and_then(|_| self.viewport.text.cursor(ui.ctx(), self.viewport.text.field()));
        let at = cursor.filter(|(at, anchor)| at == anchor).map(|(at, _)| at);
        let kerning = edited
            .as_ref()
            .zip(at)
            .filter(|((_, _, text), at)| *at < text.letters())
            .map(|((_, _, text), at)| text.kerning.get(&(at as u32)).copied().unwrap_or(0.0));
        let palette = self.session.project().palette.clone();
        let shown = text_panel::Shown { format: &format, editing: edited.is_some(), kerning, palette: &palette, in_hand: self.tools.swatch };
        let mut previews = self.prefs.font_previews;
        let changed = self.text_panel.show(ui, shown, &mut previews, fonts);
        self.prefs.font_previews = previews;
        self.apply_text_change(changed, edited.map(|(e, density, _)| (e, density)), at);
    }

    /// What the Text panel changed, given to the box typed in, `edited` with its layer's density,
    /// or to the format of the next box made; `at`, the cursor's place in it, takes the kerning.
    fn apply_text_change(&mut self, mut changed: text_panel::Changed, edited: Option<(text_tool::Editing, f64)>, at: Option<usize>) {
        if let (Some(spot), Some((e, _))) = (changed.place, edited) {
            self.place_text(e, spot);
        }
        if changed.to_shapes {
            self.text_to_shapes();
            return;
        }
        if let Some(size) = changed.fields.get("size").and_then(Value::as_f64) {
            let density = edited.map_or(1.0, |(_, density)| density);
            changed.fields.insert("size".into(), json!(size * density));
        }
        match edited {
            Some((e, _)) => {
                let target = json!({ "layer": e.layer.0, "drawing": e.drawing.0, "box": e.index, "newStep": changed.new_step });
                if !changed.fields.is_empty() {
                    let mut params = target.clone();
                    params["format"] = Value::Object(changed.fields);
                    self.run("text.setFormat", params);
                }
                if let (Some(kerning), Some(at)) = (changed.kerning, at) {
                    let mut params = target;
                    (params["at"], params["kerning"]) = (json!(at), json!(kerning));
                    self.run("text.setKerning", params);
                }
            }
            // Without a box typed in, it is the format of the next one.
            None if !changed.fields.is_empty() => {
                let mut next = json!(self.viewport.text.format);
                next.as_object_mut().expect("a format is an object").extend(changed.fields);
                if let Ok(next) = serde_json::from_value::<iskra_model::TextFormat>(next) {
                    if next.swatch != self.viewport.text.format.swatch {
                        self.tools.swatch = next.swatch;
                    }
                    self.viewport.text.format = next;
                }
            }
            None => {}
        }
    }

    /// The fonts the Text panel has made previews of, for tests.
    #[cfg(test)]
    fn text_panel_previews(&self) -> Vec<String> {
        self.text_panel.previewed()
    }

    /// Put the box `e` at the place `spot` of the camera's frame, across and down from 0 to 1,
    /// inside its title safe area, and align its lines that way, as one step.
    fn place_text(&mut self, e: text_tool::Editing, [across, down]: [f64; 2]) {
        let Some(shot) = self.session.project().shot_of(e.layer).cloned() else { return };
        let Some(layer) = shot.layer(e.layer) else { return };
        let Some(text) = layer.drawing(e.drawing).and_then(|d| d.drawing.texts.get(e.index)) else { return };
        let settings = &self.session.project().settings;
        let size = [f64::from(settings.width), f64::from(settings.height)];
        let Some([[x0, y0], [x1, y1]]) = self.viewport.frame_in_drawing(&shot, layer, self.tools.frame, size, 0.1) else { return };
        let laid = iskra_drawing::lay_out(text, text_tool::fonts());
        let [width, height] = [text.width.unwrap_or(laid.size[0]), laid.size[1]];
        let at = [x0 + (x1 - x0 - width) * across, y0 + (y1 - y0 - height) * down];
        let align = [iskra_model::TextAlign::Left, iskra_model::TextAlign::Centre, iskra_model::TextAlign::Right][(across * 2.0).round() as usize];
        let target = json!({ "layer": e.layer.0, "drawing": e.drawing.0, "box": e.index });
        let mut moved = target.clone();
        moved["at"] = json!(at);
        let mut aligned = target;
        aligned["format"] = json!({ "align": align });
        aligned["newStep"] = json!(true);
        let commands = json!([{ "id": "text.setBox", "params": moved }, { "id": "text.setFormat", "params": aligned }]);
        self.run("edit.batch", json!({ "commands": commands, "title": "Place Text" }));
    }

    /// Whether there is text to turn into shapes: a box typed in, or text on the drawing of the
    /// text layer in hand.
    pub(crate) fn has_text(&self) -> bool {
        let layer = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)).filter(|layer| layer.text);
        self.viewport.text.editing.is_some() || layer.and_then(|layer| layer.drawing_at(self.tools.frame)).is_some_and(|d| !d.drawing.texts.is_empty())
    }

    /// *Convert Text to Shapes* (plan §4.19): the box typed in, or else all the text of the
    /// drawing of the text layer in hand, turned into shapes that need no font.
    pub(crate) fn text_to_shapes(&mut self) {
        let params = match self.viewport.text.editing.take() {
            Some(e) => json!({ "layer": e.layer.0, "drawing": e.drawing.0, "box": e.index }),
            None => {
                let Some(layer) = self.shot().zip(self.layer).and_then(|(shot, layer)| shot.layer(layer)) else { return };
                let Some(drawing) = layer.drawing_at(self.tools.frame) else { return };
                json!({ "layer": layer.id.0, "drawing": drawing.id.0 })
            }
        };
        self.run("text.toShapes", params);
    }

    /// Show `panel`, wherever it is or was.
    fn show_panel(&mut self, panel: Panel) {
        if !self.prefs.detached.contains(&panel) && !self.prefs.layouts.of(self.page).shows(panel) {
            self.toggle_panel(panel);
        }
    }

    /// Run a script against the project (plan §9), as one undo step named `name`: what it
    /// printed and its error, with the error's line, go to the log, and the error to the status
    /// bar too.
    fn run_script(&mut self, code: &str, name: &str) -> iskra_script::Outcome {
        self.run_request(iskra_engine::ScriptRequest { code: code.to_string(), name: name.to_string(), ..Default::default() })
    }

    /// Run a script as [`IskraApp::run_script`] does, given what is in hand and whether it may
    /// write files.
    fn run_request(&mut self, mut request: iskra_engine::ScriptRequest) -> iskra_script::Outcome {
        (request.in_hand, request.write_files) = (self.in_hand(), self.prefs.scripts_write_files);
        let name = request.name.clone();
        let name = name.as_str();
        let outcome = iskra_script::run(&mut self.session, &request);
        self.log.say(format!("script.run {name}"));
        // A dialog it asked for, to be answered before it is run again.
        if let Some(asked) = &outcome.asks {
            self.log.say(format!("{name}: asks for the dialog \"{}\"", asked["title"].as_str().unwrap_or_default()));
            self.script_dialog = Some(script_dialog::Asking::new(request, asked));
            return outcome;
        }
        for line in &outcome.output {
            self.log.say(format!("{name}: {line}"));
        }
        self.error = outcome.error.as_ref().map(|error| error.to_string());
        if let Some(why) = &self.error {
            self.log.say(format!("script.run: {why}"));
        }
        self.logged_error = self.error.clone();
        outcome
    }

    /// The dialog a script waits on: answered, the script is run again with the answer, and a
    /// cancelled one is answered null.
    fn script_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(asking) = self.script_dialog.as_mut() else { return };
        let Some(answer) = asking.show(ctx) else { return };
        let Some(asking) = self.script_dialog.take() else { return };
        self.answer_script_dialog(asking, answer);
    }

    /// Run the script `asking` is for again, with `answer` added to its answers.
    fn answer_script_dialog(&mut self, asking: script_dialog::Asking, answer: script_dialog::Answer) {
        let mut request = asking.request;
        request.answers.push(match answer {
            script_dialog::Answer::Given(values) => values,
            script_dialog::Answer::Cancelled => Value::Null,
        });
        let name = request.name.clone();
        let outcome = self.run_request(request);
        self.script_console.ran(&name, &outcome);
    }

    /// Run a command a script adds: what it printed goes to the Script Console as well.
    fn run_script_command(&mut self, id: &str) {
        let Some(command) = self.session.script_commands().iter().find(|c| c.id == id).cloned() else { return };
        let outcome = self.run_request(command.request());
        self.script_console.ran(&command.title, &outcome);
    }

    /// The user's Scripts folder: `scripts` beside the preferences.
    fn scripts_folder(&self) -> Option<std::path::PathBuf> {
        Some(self.prefs_file.as_ref()?.0.parent()?.join("scripts"))
    }

    /// Read the Scripts folder again: the commands its scripts add replace those there were.
    fn reload_scripts(&mut self) {
        let Some(folder) = self.scripts_folder() else { return };
        let read = scripts::read(&folder, &mut self.session);
        for problem in &read.problems {
            self.log.say(format!("scripts: {problem}"));
        }
        self.error = read.problems.first().map(|problem| format!("A script in the Scripts folder: {problem}"));
        self.logged_error = self.error.clone();
        self.log.say(format!("scripts: {} commands from {}", read.commands.len(), folder.display()));
        self.scripts = scripts::entries(&read.commands);
        self.session.set_script_commands(read.commands);
        self.button_row.forget_icons();
    }

    /// *Scripts ▸ Show Scripts Folder*, made if it is not there yet.
    fn show_scripts_folder(&mut self) {
        let Some(folder) = self.scripts_folder() else { return };
        match std::fs::create_dir_all(&folder) {
            Ok(()) => dialogs::reveal(&folder),
            Err(why) => self.error = Some(format!("The Scripts folder {} can't be made: {why}", folder.display())),
        }
    }

    /// What a script is given as in hand (plan §9.3): the shot, layer and peg worked on, the
    /// frame, the art layer, the tool, the swatch, and the layers and pegs picked in the list.
    fn in_hand(&self) -> Value {
        let tool = format!("{:?}", self.tools.tool);
        let tool = tool.get(..1).map_or(String::new(), str::to_lowercase) + tool.get(1..).unwrap_or_default();
        json!({
            "shot": self.shot.map(|shot| shot.0),
            "layer": self.layer.map(|layer| layer.0),
            "peg": self.peg.map(|peg| peg.0),
            "frame": self.tools.frame,
            "artLayer": self.tools.art,
            "tool": tool,
            "swatch": self.tools.swatch.0,
            "picked": self.picked,
            "user": self.prefs.user_name.trim(),
        })
    }

    /// *Animation ▸ Write a Retake Note…*: the Retake Notes panel, its field ready to type in.
    fn write_note(&mut self) {
        self.show_panel(Panel::Notes);
        self.notes_panel.focus = true;
    }

    /// *Animation ▸ Rename Nodes…*: the Rename panel, its Find field ready to type in.
    fn rename_nodes(&mut self) {
        self.show_panel(Panel::Rename);
        self.rename_panel.focus = true;
    }

    /// Do what was done in the Retake Notes panel.
    fn notes_actions(&mut self, actions: Vec<notes::Action>) {
        for action in actions {
            match action {
                notes::Action::Run(id, params) => self.run(id, params),
                notes::Action::Go(shot, frame) => {
                    self.set_shot(shot);
                    self.tools.frame = frame;
                    self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
                }
            }
        }
    }

    /// *Scripts ▸ Run Script File…*: a script from anywhere, run once.
    fn ask_run_script_file(&mut self) {
        if let Some(path) = dialogs::script_file() {
            self.run_script_file(&path);
        }
    }

    /// Run the script in the file at `path`, named after the file. What it printed is in the
    /// Script Console too, if it is open.
    fn run_script_file(&mut self, path: &std::path::Path) {
        let name = path.file_name().map_or_else(|| "Script".to_string(), |n| n.to_string_lossy().into_owned());
        match std::fs::read_to_string(path) {
            Ok(code) => {
                let outcome = self.run_script(&code, &name);
                self.script_console.ran(&name, &outcome);
            }
            Err(why) => {
                self.error = Some(format!("The script {} could not be read: {why}", path.display()));
                self.log.say(format!("script.run: {}", self.error.as_deref().unwrap_or_default()));
                self.logged_error = self.error.clone();
            }
        }
    }

    /// Run what is typed in the Script Console.
    fn run_console(&mut self) {
        let code = self.script_console.code.clone();
        if code.trim().is_empty() {
            return;
        }
        let name = "Script Console";
        let outcome = self.run_script(&code, name);
        self.script_console.ran(name, &outcome);
    }

    /// Show the Text panel, wherever it is or was.
    fn show_text_panel(&mut self) {
        if !self.prefs.detached.contains(&Panel::Text) && !self.prefs.layouts.of(self.page).shows(Panel::Text) {
            self.toggle_panel(Panel::Text);
        }
    }

    /// Show the Brushes panel, wherever it is or was.
    fn show_brushes(&mut self) {
        if !self.prefs.detached.contains(&Panel::Brushes) && !self.prefs.layouts.of(self.page).shows(Panel::Brushes) {
            self.toggle_panel(Panel::Brushes);
        }
    }

    /// Take a preset as the brush in hand, by the group it is listed in and its name, as a
    /// click on it in the Brushes panel does: a brush is taken to draw with.
    fn take_brush(&mut self, group: &str, name: &str) {
        let preset = self.brushes.listed().find(|preset| preset.listed_group() == group && preset.name == name).cloned();
        if let Some(preset) = preset {
            self.brushes.take(&preset);
            if !matches!(self.tools.tool, Tool::Eraser | Tool::Shape) {
                self.tools.tool = Tool::Brush;
            }
        }
    }

    /// Take the preset that is listed `by` places after the one in hand.
    fn step_brush(&mut self, by: i64) {
        let kind = self.brush_kind();
        if let Some((group, name)) = self.brushes.stepped(by, kind).map(|preset| (preset.listed_group().to_string(), preset.name.clone())) {
            self.take_brush(&group, &name);
        }
    }

    /// Take the preset that has the slot `slot`, counted from 0.
    fn take_brush_slot(&mut self, slot: usize) {
        if let Some((group, name)) = self.brushes.in_slot(slot).map(|preset| (preset.listed_group().to_string(), preset.name.clone())) {
            self.take_brush(&group, &name);
        }
    }

    /// Show the Brushes panel and ask there for the name of a preset of the brush in hand.
    fn save_brush_as_preset(&mut self) {
        self.show_brushes();
        let kind = self.brush_kind();
        self.brushes_panel.ask_save(&self.brushes, kind);
    }

    /// Bring in the brushes of a file, the app's own or Photoshop's, as presets of the user's
    /// in a group named after the file. What could not be taken is listed in a window. A
    /// large file is read apart from the window, which goes on answering meanwhile.
    fn import_brushes(&mut self, path: &std::path::Path) {
        let large = std::fs::metadata(path).is_ok_and(|file| file.len() >= BRUSH_FILE_APART);
        if large {
            return self.import_brushes_apart(path);
        }
        let file = path.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned());
        self.brushes_came(&file, iskra_io::read_brushes(path));
    }

    /// Read a brush file on a thread of its own. Until it is read, a window says how far it
    /// is and can stop it; then its brushes come in as [`IskraApp::import_brushes`] has them.
    fn import_brushes_apart(&mut self, path: &std::path::Path) {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        // One file at a time: another waits to be asked for again.
        if self.brush_reading.is_some() {
            self.error = Some("brushes are being read from another file: wait for it, or stop it".to_string());
            return;
        }
        let (stop, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (send, read) = std::sync::mpsc::channel();
        let (path, stopped, told) = (path.to_path_buf(), stop.clone(), progress.clone());
        let file = path.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned());
        std::thread::spawn(move || {
            let stop = || stopped.load(Ordering::Relaxed);
            let progress = |fraction: f32| told.store(fraction.to_bits(), Ordering::Relaxed);
            // The window may be gone by then: nobody is left to be told.
            let _ = send.send(iskra_io::read_brushes_with(&path, &stop, &progress));
        });
        self.brush_reading = Some(BrushReading { file, stop, progress, read });
    }

    /// The window of a brush file that is being read apart: how far it is, and *Stop*. When
    /// the file is read, its brushes come in.
    fn brush_reading_window(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let Some(reading) = &self.brush_reading else { return };
        match reading.read.try_recv() {
            Ok(read) => {
                let (file, stopped) = (reading.file.clone(), reading.stop.load(Ordering::Relaxed));
                self.brush_reading = None;
                // One that was stopped brings nothing in, and is no error.
                if !stopped {
                    self.brushes_came(&file, read);
                }
                return;
            }
            // The thread ended without an answer: it can't have, but the window must not stay.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.error = Some(format!("{} could not be read", reading.file));
                self.brush_reading = None;
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        let stopping = reading.stop.load(Ordering::Relaxed);
        let done = f32::from_bits(reading.progress.load(Ordering::Relaxed));
        let mut stop = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let window = egui::Window::new("Reading Brushes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.label(if stopping { format!("Stopping at the next brush of {}", reading.file) } else { format!("Reading {}", reading.file) });
            ui.add(egui::ProgressBar::new(done).show_percentage());
            stop |= ui.add_enabled(!stopping, egui::Button::new("Stop")).on_hover_text("Leave the file: none of its brushes come in").clicked();
        });
        if stop {
            reading.stop.store(true, Ordering::Relaxed);
        }
        // To see how far it is, and when it is read.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// What came of reading a brush file called `file`: its brushes are the user's, in the
    /// panel, and what could not be taken of it is listed in a window.
    fn brushes_came(&mut self, file: &str, read: Result<iskra_io::BrushImport, String>) {
        let read = match read {
            Ok(read) => read,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let count = read.presets.len();
        self.brushes.import(read.presets);
        self.show_brushes();
        if count == 0 || !read.notes.is_empty() {
            let title = match count {
                0 => format!("No brushes in {file}"),
                1 => format!("1 brush from {file}"),
                count => format!("{count} brushes from {file}"),
            };
            self.brush_report = Some((title, read.notes));
        }
    }

    /// Write presets to a file: the app's own kind with everything, or by the file's
    /// extension a Photoshop brush file, of the new kind with all that shapes a stroke, or
    /// with `old` of the old kind with the tips alone.
    fn export_brushes(&mut self, path: &std::path::Path, presets: &[iskra_drawing::BrushPreset], old: bool) {
        match iskra_io::write_brushes(path, presets, old) {
            Ok(notes) if notes.is_empty() => {}
            Ok(notes) => self.brush_report = Some(("Brushes exported".to_string(), notes)),
            Err(e) => self.error = Some(e),
        }
    }

    /// The window in which guides of the user's own are made (plan §4.4): a frame of any
    /// aspect ratio, a margin, or a grid, each with a name and a colour.
    fn guides_window(&mut self, ctx: &egui::Context) {
        use prefs::{GuideKind, UserGuide};
        if !self.editing_guides {
            return;
        }
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let guides = &mut self.prefs.user_guides;
        egui::Window::new("My Guides").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
            if guides.is_empty() {
                ui.weak("Guides of your own lie over the camera's frame with the others: a frame of any shape, a margin, or a grid.");
            }
            let mut removed = None;
            egui::Grid::new("guides").num_columns(6).show(ui, |ui| {
                for (index, guide) in guides.iter_mut().enumerate() {
                    ui.checkbox(&mut guide.shown, "").on_hover_text("Show it over the frame");
                    ui.add(egui::TextEdit::singleline(&mut guide.name).desired_width(110.0));
                    let kind = match guide.kind {
                        GuideKind::Aspect(_) => "Frame",
                        GuideKind::Margin(_) => "Margin",
                        GuideKind::Grid { .. } => "Grid",
                    };
                    egui::ComboBox::from_id_salt(("guide kind", index)).selected_text(kind).width(70.0).show_ui(ui, |ui| {
                        for (name, fresh) in
                            [("Frame", GuideKind::Aspect(2.39)), ("Margin", GuideKind::Margin(10.0)), ("Grid", GuideKind::Grid { columns: 3, rows: 3 })]
                        {
                            if ui.selectable_label(name == kind, name).clicked() && name != kind {
                                guide.kind = fresh;
                            }
                        }
                    });
                    ui.horizontal(|ui| match &mut guide.kind {
                        GuideKind::Aspect(aspect) => {
                            ui.add(egui::DragValue::new(aspect).speed(0.01).range(0.1..=10.0).max_decimals(3).suffix(" : 1"))
                                .on_hover_text("Width over height");
                        }
                        GuideKind::Margin(percent) => {
                            ui.add(egui::DragValue::new(percent).speed(0.1).range(0.0..=50.0).max_decimals(1).suffix("%")).on_hover_text("In from each side");
                        }
                        GuideKind::Grid { columns, rows } => {
                            ui.add(egui::DragValue::new(columns).range(1..=64));
                            ui.label("by");
                            ui.add(egui::DragValue::new(rows).range(1..=64));
                        }
                    });
                    ui.color_edit_button_srgb(&mut guide.colour);
                    if ui.button("Remove").clicked() {
                        removed = Some(index);
                    }
                    ui.end_row();
                }
            });
            if let Some(index) = removed {
                guides.remove(index);
            }
            if ui.button("Add a Guide").clicked() {
                let name = (1..).map(|number| format!("Guide {number}")).find(|name| guides.iter().all(|guide| guide.name != *name)).unwrap_or_default();
                guides.push(UserGuide::new(name));
            }
        });
        self.editing_guides = open;
    }

    /// The window that lists what a file of brushes could not take.
    fn brush_report_window(&mut self, ctx: &egui::Context) {
        let Some((title, notes)) = &self.brush_report else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let window = egui::Window::new(title.as_str()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            ui.set_max_width(420.0);
            if notes.is_empty() {
                ui.label("The file holds no brushes that could be read.");
            } else {
                ui.label("Not everything could be taken:");
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for note in notes {
                        ui.label(format!("— {note}"));
                    }
                });
            }
            close |= ui.button("Close").clicked();
        });
        if close {
            self.brush_report = None;
        }
    }

    /// Draw one panel in the space the dock gave it. What egui draws of its own over the whole
    /// window while the panel is drawn, as the warning that two widgets have the same id, is
    /// kept inside the panel.
    fn panel(&mut self, ui: &mut egui::Ui, panel: Panel) {
        debug_kept_inside(ui, |ui| self.panel_inside(ui, panel));
    }

    /// Draw one panel: its bar, if it has one, and under it what it shows.
    fn panel_inside(&mut self, ui: &mut egui::Ui, panel: Panel) {
        // The parts that are of use on this page: a panel with none has no bar here. The
        // timelines draw their own, over their rows.
        if matches!(panel, Panel::Timeline | Panel::Storyboard) {
            self.panel_body(ui, panel);
            return self.run_bar_asked(ui.ctx());
        }
        let mut layout = self.prefs.bar(self.page, panel);
        let parts: Vec<bar::Part> = layout.parts(panel).into_iter().filter(|part| self.bar_part_here(panel, part.id)).collect();
        if parts.is_empty() {
            return self.panel_body(ui, panel);
        }
        // The viewport may have three bars, as the timelines: two at the top and one at its foot.
        let frame = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 3)).fill(Theme::of(ui.ctx()).surface);
        let several = panel == Panel::Viewport;
        let bar::Left { mut rest, foot } = layout.show(ui, panel.title(), &parts, several, frame, |ui, part| self.bar_part(ui, panel, part));
        #[cfg(test)]
        if several {
            self.viewport_foot = foot;
        }
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rest).id_salt(("panel body", panel)));
        inside.set_clip_rect(rest.intersect(ui.clip_rect()));
        self.panel_body(&mut inside, panel);
        rest.max.y = foot.map_or(rest.bottom(), |foot| foot.bottom());
        self.prefs.set_bar(self.page, panel, layout);
        ui.allocate_rect(rest, egui::Sense::hover());
        self.run_bar_asked(ui.ctx());
    }

    /// The pictures are cut to the camera's frame where it is asked for, and always on the
    /// Export page.
    fn clipped(&self) -> bool {
        self.prefs.clip || self.page == Page::Export
    }

    /// The colour round the camera's frame: darker than any grey of the settings where the
    /// pictures are cut to the frame; white with no aspect mask; else the settings' grey.
    fn surround(&self) -> Color32 {
        if self.clipped() {
            Color32::from_gray(CLIPPED_SURROUND)
        } else if self.prefs.aspect_mask.is_none() {
            Color32::WHITE
        } else {
            Color32::from_gray(self.prefs.canvas_surround)
        }
    }

    /// What a panel shows, in the space under its bar.
    fn panel_body(&mut self, ui: &mut egui::Ui, panel: Panel) {
        let _timer = timings::timer_of(|| format!("panel {}", panel.title()));
        if panel == Panel::Viewport {
            return self.viewport_panel(ui);
        }
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| match panel {
            Panel::Viewport => {}
            Panel::Timeline => self.timeline_panel(ui),
            Panel::Palette => self.palette_panel(ui),
            Panel::Brushes => {
                // A brush is taken to draw with.
                let kind = self.brush_kind();
                let shown = self.brushes_panel.show(ui, &mut self.brushes, kind, &mut self.prefs.brush_strokes_only, &mut self.prefs.brush_settings);
                if shown.taken && !matches!(self.tools.tool, Tool::Eraser | Tool::Shape) {
                    self.tools.tool = Tool::Brush;
                }
                // A group or a brush that was picked there to be written to a file.
                if let Some((name, presets)) = shown.export
                    && let Some(path) = dialogs::export_brushes(&name)
                {
                    self.export_brushes(&path, &presets, false);
                }
            }
            Panel::OnionSkin => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.onion_panel(ui));
            }
            Panel::Text => self.text_format_panel(ui),
            Panel::History => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.history_panel(ui));
            }
            Panel::Log => self.log.show(ui),
            Panel::ScriptConsole => {
                if self.script_console.show(ui) {
                    self.run_console();
                }
            }
            Panel::Notes => {
                let project = self.session.project().clone();
                let actions = self.notes_panel.show(ui, &project, self.shot);
                self.notes_actions(actions);
            }
            Panel::Poses => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.poses_panel(ui));
            }
            Panel::Controls => self.controls_panel(ui),
            Panel::Rename => {
                let project = self.session.project().clone();
                match self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id)) {
                    Some(shot) => {
                        let locked = self.locked_boards();
                        if let Some(params) = self.rename_panel.show(ui, shot, &locked) {
                            self.run("node.renameAll", params);
                        }
                    }
                    None => {
                        ui.weak("The playhead is on no shot.");
                    }
                }
            }
            // A chain of bones has a number a bone: the panel can be longer than its place.
            Panel::Properties => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.properties_panel(ui));
            }
            Panel::ToolProperties => self.tool_properties_panel(ui),
            Panel::Curves => self.curves_panel(ui),
            Panel::Substitution => self.substitution_panel(ui),
            Panel::NodeView => self.node_view_panel(ui),
            Panel::TopView | Panel::SideView => self.depth_panel(ui, panel),
            Panel::Library => {
                let actions = self.library.show(ui, &mut self.session, &self.prefs.library_folders);
                self.library_actions(actions);
            }
            Panel::Layers => {
                let project = self.session.project().clone();
                match self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id)) {
                    Some(shot) => {
                        let actions = self.layers_view.show(ui, shot, self.layer, self.tools.frame);
                        self.item_actions(ui.ctx(), actions);
                    }
                    None => {
                        ui.weak("The playhead is on no shot.");
                    }
                }
            }
            Panel::ShotNotes => self.shot_notes(ui),
            Panel::Panels => {
                // Over the cards: the notes switch, and a menu of how large the cards are and
                // what they are coloured by.
                ui.horizontal(|ui| {
                    ui.toggle_value(&mut self.prefs.panel_notes, "Notes")
                        .on_hover_text("Show what is written of the panel under the playhead, under the cards");
                    let dots = icons::image("ellipsis", 14.0, Theme::of(ui.ctx()).text_muted);
                    let menu = ui.menu_image_button(dots, |ui| {
                        let size = egui::Slider::new(&mut self.prefs.card_width, boards::CARD_SIZES).text("Picture size").suffix(" pt");
                        ui.add(size.clamping(egui::SliderClamping::Always));
                        ui.separator();
                        ui.strong("Colour Shots").on_hover_text("The clips on the storyboard timeline are coloured with the cards. Each scene's and sequence's colour is under Clip Colours, in a shot's Properties");
                        scenes::choose_by(ui, &mut self.prefs.clip_colours.by, "Not Coloured");
                        ui.separator();
                        if ui.button("Storyboard PDF…").on_hover_text("Print the storyboard's panels on pages, as a PDF").clicked() {
                            self.print.open = true;
                        }
                    });
                    menu.response.on_hover_text("How large the cards' pictures are, and what the cards are coloured by");
                });
                // The notes at the foot, the height they were dragged to kept, as the brush in
                // hand is kept under the brushes.
                if self.prefs.panel_notes {
                    let foot = egui::Panel::bottom(ui.id().with("panel notes")).resizable(true);
                    foot.default_size(ui.available_height() * 0.45).min_size(80.0).show(ui, |ui| self.shot_notes(ui));
                }
                self.cards_view.width = self.prefs.card_width;
                let project = self.session.project().clone();
                match self.storyboard.and_then(|id| project.storyboard(id)) {
                    Some(board) => {
                        let shot = self.shot.filter(|id| !self.in_gap && board.clip(*id).is_some());
                        let at = Playhead {
                            frame: self.film_frame,
                            shot,
                            layer: self.layer,
                            camera: self.camera_in_hand(),
                            keying: self.keying(self.tools.frame),
                            extendable: !self.layers_to_hold().is_empty(),
                            playing: self.playing.is_some(),
                            recording: self.sound.recording_from.map(|_| self.sound.recorder.progress()),
                        };
                        let actions = self.cards_view.show(ui, &project, board, at, &self.prefs.clip_colours);
                        // A shot whose cards have no picture, read from the file without loading it.
                        if let Some(shot) = self.cards_view.wanted.take()
                            && let Ok(Some(read)) = self.session.peeked_shot(shot)
                        {
                            self.cards_view.make_of(ui.ctx(), &project, board, &read);
                        }
                        self.item_actions(ui.ctx(), actions);
                    }
                    None => {
                        ui.weak("The project has no storyboard. Storyboard › New Storyboard makes one.");
                    }
                }
            }
            Panel::Bin => {
                let actions = self.media.bins(ui, &self.session.project().clone(), false);
                self.item_actions(ui.ctx(), actions);
            }
            Panel::Storage => {
                let actions = self.storage.show(ui, &self.prefs.storage_favourites);
                self.storage_actions(actions);
            }
            Panel::Preview => self.preview_panel(ui),
            Panel::Pool => {
                let project = self.session.project().clone();
                // Where the page has no Bins panel, as the Animation and Storyboard pages have
                // not, the pool has the bins beside it: else only Master could be opened.
                let bins_apart = self.prefs.layouts.of(self.page).contains(Panel::Bin) || self.prefs.detached.contains(&Panel::Bin);
                let mut actions = Vec::new();
                if !bins_apart {
                    let side = egui::Panel::left("pool bins").resizable(true).default_size(160.0).size_range(100.0..=320.0);
                    side.show(ui, |ui| actions.extend(self.media.bins(ui, &project, true)));
                }
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    // Several selected: their shots' fields, set together, and what is done to them.
                    if self.media.inspector && self.media.several() {
                        let side = egui::Panel::right("pool inspector").resizable(true).default_size(240.0).size_range(180.0..=420.0);
                        side.show(ui, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                let shots: Vec<ShotId> = self.media.selected_shots().into_iter().filter(|shot| project.shot(*shot).is_some()).collect();
                                if shots.is_empty() {
                                    ui.strong(format!("{} items", self.media.selected.len()));
                                } else {
                                    self.shots_properties(ui, &shots);
                                }
                                ui.separator();
                                actions.extend(self.media.several_buttons(ui, &project));
                            });
                        });
                    }
                    actions.extend(self.media.pool(ui, &project, self.storyboard, self.shot));
                });
                self.item_actions(ui.ctx(), actions);
            }
            Panel::Storyboard => {
                let project = self.session.project().clone();
                match self.storyboard.and_then(|id| project.storyboard(id)) {
                    Some(board) => {
                        let shot = self.shot.filter(|id| !self.in_gap && board.clip(*id).is_some());
                        let at = Playhead {
                            frame: self.film_frame,
                            shot,
                            layer: self.layer,
                            camera: self.camera_in_hand(),
                            keying: self.keying(self.tools.frame),
                            extendable: !self.layers_to_hold().is_empty(),
                            playing: self.playing.is_some(),
                            recording: self.sound.recording_from.map(|_| self.sound.recorder.progress()),
                        };
                        // A waveform has a low and a high for each frame of the film.
                        let folder = self.session.path().and_then(|file| file.parent()).map(std::path::Path::to_path_buf);
                        let frame = 1.0 / project.settings.frame_rate.as_f64();
                        self.storyboard_view.bar = self.prefs.bar(self.page, Panel::Storyboard);
                        (self.storyboard_view.names_wide, self.storyboard_view.frame_width) = (self.prefs.storyboard_names, self.prefs.storyboard_zoom);
                        (self.storyboard_view.animate, self.storyboard_view.adjust, self.storyboard_view.bar_switches) =
                            (self.prefs.animate, self.prefs.adjust, self.switches);
                        (self.storyboard_view.breakdowns, self.storyboard_view.hold) = (self.prefs.breakdowns, self.prefs.new_drawing_hold);
                        self.storyboard_view.clip_colours = std::mem::take(&mut self.prefs.clip_colours);
                        self.storyboard_view.folded_keys = self.prefs.folded_keys;
                        self.storyboard_view.cached = (self.shot, self.viewport.cached_frames.clone());
                        // Frames picked and a selection in the viewport are not both kept, as
                        // on the Animation timeline.
                        if self.viewport.selection.is_some() {
                            self.storyboard_view.picked_frames = None;
                        }
                        let picked = self.storyboard_view.picked_frames;
                        // Out of the app while it is shown, for the parts added to its bar,
                        // which the app draws.
                        let (mut view, mut sounds) = (std::mem::take(&mut self.storyboard_view), std::mem::take(&mut self.sound.files));
                        let mut waves = |media: iskra_model::MediaId| sounds.peaks(project.media(media)?, folder.as_deref(), frame);
                        let actions = view.show(ui, &project, board, at, &mut waves, &mut |ui, part| self.bar_part(ui, Panel::Storyboard, part));
                        #[cfg(test)]
                        crate::tests::recorder::record("storyboard", |to| write!(to, "{actions:?} {:?} {:?}", view.clips, view.sound_clips));
                        (self.storyboard_view, self.sound.files) = (view, sounds);
                        if self.storyboard_view.picked_frames.is_some() && self.storyboard_view.picked_frames != picked {
                            self.viewport.selection = None;
                        }
                        (self.prefs.animate, self.prefs.adjust, self.switches) =
                            (self.storyboard_view.animate, self.storyboard_view.adjust, self.storyboard_view.bar_switches);
                        (self.prefs.breakdowns, self.prefs.new_drawing_hold) = (self.storyboard_view.breakdowns, self.storyboard_view.hold);
                        self.prefs.clip_colours = std::mem::take(&mut self.storyboard_view.clip_colours);
                        self.prefs.set_bar(self.page, Panel::Storyboard, self.storyboard_view.bar.clone());
                        (self.prefs.storyboard_names, self.prefs.storyboard_zoom) = (self.storyboard_view.names_wide, self.storyboard_view.frame_width);
                        self.item_actions(ui.ctx(), actions);
                    }
                    None => {
                        ui.weak("The project has no storyboard. Storyboard › New Storyboard makes one.");
                    }
                }
            }
        });
    }

    fn timeline_panel(&mut self, ui: &mut egui::Ui) {
        let Some(shot) = self.shot.and_then(|id| self.session.project().shots.iter().find(|s| s.id == id).cloned()) else {
            ui.weak("No shot is open. Add one on the Storyboard page.");
            return;
        };
        // On which frames the camera shows a layer too large: worked out once for a shot, and
        // again when it is another.
        if !self.coarse_frames.as_ref().is_some_and(|(of, _)| std::sync::Arc::ptr_eq(of, &shot)) {
            self.coarse_frames = Some((shot.clone(), iskra_eval::enlarged_frames(&shot)));
        }
        self.timeline.sound = self.shot_sound(&shot);
        self.timeline.sound_tracks = self.session.project().storyboard_of(shot.id).map_or(0, |board| board.sound.len());
        self.timeline.film_start = self.session.project().storyboard_of(shot.id).and_then(|board| {
            let clip = board.clip(shot.id)?;
            Some((board.id, i64::from(clip.start) - i64::from(clip.in_point)))
        });
        // How its bar is laid out is a preference: handed over, and taken back as it is left.
        self.timeline.bar = self.prefs.bar(self.page, Panel::Timeline);
        self.timeline.names_wide = self.prefs.timeline_names;
        // Of the frame the bars show: while it plays or the playhead is dragged, the one from before.
        self.timeline.keying = self.keying(self.panel_frame());
        // The group in hand goes once another layer or peg is in hand.
        if self.timeline.group_in_hand.is_none() || self.group_with.is_some_and(|with| with != (self.layer, self.peg)) {
            (self.timeline.group_in_hand, self.group_with) = (None, None);
        }
        self.timeline.extendable = !self.layers_to_hold().is_empty();
        self.timeline.volume = self.session.project().settings.volume;
        self.timeline.cached.clone_from(&self.viewport.cached_frames);
        // Frames picked on the timeline and a selection in the viewport are not both kept:
        // the one made last is what the Edit menu works on.
        if self.viewport.selection.is_some() {
            self.timeline.frames = None;
        }
        let picked = self.timeline.frames;
        // A sound track's lock is one, here and on the storyboard timeline.
        self.timeline.sound_locked.clone_from(&self.storyboard_view.sound_locked);
        self.timeline.animate = self.prefs.animate;
        self.timeline.adjust = self.prefs.adjust;
        self.timeline.bar_switches = self.switches;
        self.timeline.breakdowns = self.prefs.breakdowns;
        self.timeline.zoom = self.prefs.timeline_zoom.unwrap_or(0.0);
        self.timeline.hide_boards = self.prefs.hide_boards;
        self.timeline.hold_playhead = self.prefs.hold_playhead;
        self.timeline.folded_keys = self.prefs.folded_keys;
        self.timeline.ruler_keys = self.prefs.ruler_keys;
        // Out of the app while it is shown, for the parts added to its bar, which the app draws.
        let (mut timeline, coarse, nodes) = (std::mem::take(&mut self.timeline), self.coarse_frames.take().expect("just made"), self.picked.clone());
        let (mut hold, at, playing, layer, peg) = (self.prefs.new_drawing_hold, self.tools.frame, self.playing.is_some(), self.layer, self.peg);
        let actions = timeline.show(ui, &shot, layer, peg, &nodes, at, playing, &mut hold, &coarse.1, &mut |ui, part| self.bar_part(ui, Panel::Timeline, part));
        #[cfg(test)]
        crate::tests::recorder::record("timeline", |to| write!(to, "{actions:?} {:?} {:?}", timeline.frames, timeline.picked_keys));
        (self.timeline, self.coarse_frames, self.prefs.new_drawing_hold) = (timeline, Some(coarse), hold);
        self.prefs.animate = self.timeline.animate;
        self.prefs.adjust = self.timeline.adjust;
        self.switches = self.timeline.bar_switches;
        self.prefs.breakdowns = self.timeline.breakdowns;
        self.prefs.timeline_zoom = (self.timeline.zoom > 0.0).then_some(self.timeline.zoom);
        self.storyboard_view.sound_locked.clone_from(&self.timeline.sound_locked);
        self.prefs.set_bar(self.page, Panel::Timeline, self.timeline.bar.clone());
        self.prefs.timeline_names = self.timeline.names_wide;
        if self.timeline.frames.is_some() && self.timeline.frames != picked {
            self.viewport.selection = None;
        }
        self.timeline_actions(ui.ctx(), actions);
        if self.timeline.group_in_hand.is_some() && self.group_with.is_none() {
            self.group_with = Some((self.layer, self.peg));
        }
    }

    /// The node view of the shot that is open. What is selected in it is what is selected in
    /// the timeline.
    fn node_view_panel(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot.and_then(|id| project.shot(id)) else {
            ui.weak("No shot is open. Add one on the Storyboard page.");
            return;
        };
        // Not what is in hand while other nodes are picked without it, as a composite is by a
        // click on it.
        let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
        let beside = !self.picked.is_empty() && !in_hand.is_some_and(|node| self.picked.contains(&node));
        let selected = self.peg.map(Node::Peg).or(self.layer.map(Node::Layer)).filter(|_| !beside);
        self.nodes.locked = self.locked_boards();
        self.nodes.map = self.prefs.node_map;
        self.nodes.copied = self.clipboard.nodes;
        let actions = self.nodes.show(ui, shot, selected, &self.picked, self.tools.frame);
        #[cfg(test)]
        crate::tests::recorder::record("node view", |to| write!(to, "{actions:?} {:?}", self.nodes.boxes));
        // Another node than the camera, selected or picked, puts the Camera tool down for the
        // tool that was in hand before it.
        let camera = shot.camera.id.0;
        let other = actions.iter().any(|action| match action {
            Action::Select { node: Some(_), .. } => true,
            Action::Pick(keys) => keys.iter().any(|key| *key != camera),
            _ => false,
        });
        if other && self.tools.tool == Tool::Camera {
            self.tools.tool = self.before_camera.take().unwrap_or(Tool::Transform);
        }
        self.timeline_actions(ui.ctx(), actions);
    }

    /// The top or the side view (plan §4.4): the shot's layers at their depths, and the camera.
    fn depth_panel(&mut self, ui: &mut egui::Ui, panel: Panel) {
        let project = self.session.project().clone();
        let Some(shot) = self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id)) else {
            ui.weak("No shot is open. Add one on the Storyboard page.");
            return;
        };
        let size = [project.settings.width, project.settings.height];
        // The other of the two views shows what is dragged in this one, and so does Properties.
        let other = if panel == Panel::TopView { self.side_view.live() } else { self.top_view.live() };
        let mut posed = Shot::clone(shot);
        if let Some((id, transform)) = other.or(self.properties.peg_edit)
            && let Some(edited) = posed.pegs.iter_mut().find(|peg| peg.id == id)
        {
            let edited = std::sync::Arc::make_mut(edited);
            (edited.transform, edited.animation) = (transform, Default::default());
        }
        // Each selected peg has a handle: the one in hand, and those picked with it.
        let mut pegs: Vec<PegId> = self.peg.into_iter().chain(self.picked.iter().map(|node| PegId(*node))).filter(|peg| posed.peg(*peg).is_some()).collect();
        pegs.sort_unstable();
        pegs.dedup();
        let locked = self.locked_layers();
        let view = if panel == Panel::TopView { &mut self.top_view } else { &mut self.side_view };
        view.locked = locked;
        // The Particles node picked alone has its sheets lit.
        let particles = self.picked.iter().next().filter(|_| self.picked.len() == 1).map(|id| iskra_model::EffectId(*id));
        let actions = view.show(ui, &posed, self.tools.frame, size, self.layer, self.peg, &pegs, self.prefs.depth_keep_size, particles);
        for action in actions {
            match action {
                depth::Action::Select(layer) => (self.layer, self.peg) = (Some(layer), None),
                depth::Action::SelectPeg(peg) => (self.layer, self.peg) = (None, Some(peg)),
                depth::Action::Pick(effect) => self.picked = [effect.0].into(),
                depth::Action::Run(id, params) => self.run(id, self.animated(id, params)),
            }
        }
    }

    /// Ask where to send shots out to, then whom to.
    fn ask_send_out(&mut self, shots: Vec<ShotId>) {
        if let Some(folder) = dialogs::send_out_folder().filter(|_| !shots.is_empty()) {
            self.send_out(shots, folder);
        }
    }

    /// Open the window that asks whom shots are sent to, before they are written into `folder`.
    fn send_out(&mut self, shots: Vec<ShotId>, folder: std::path::PathBuf) {
        self.sending_out = Some(SendOut { shots, folder, to: String::new(), problem: None });
    }

    /// The little window that says which shots go out and where to, and asks whom to.
    fn send_out_window(&mut self, ctx: &egui::Context) {
        let Some(sending) = self.sending_out.as_mut() else { return };
        let project = self.session.project().clone();
        let names: Vec<&str> = sending.shots.iter().filter_map(|id| project.shot(*id)).map(|shot| shot.name.as_str()).collect();
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        let window = egui::Window::new("Send Shots Out").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            ui.label(match names[..] {
                [name] => format!("“{name}” is written as a project file of its own, and marked as out."),
                _ => format!("{} shots are written as project files of their own, and marked as out.", names.len()),
            })
            .on_hover_text(names.join("\n"));
            ui.weak(format!("Into the folder “{}”. A file that is there under a shot's name is replaced.", library::name_of(&sending.folder)))
                .on_hover_text(sending.folder.display().to_string());
            let to = ui.add(egui::TextEdit::singleline(&mut sending.to).hint_text("Who gets them (may be left empty)"));
            let entered = to.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !to.has_focus() && !entered {
                to.request_focus();
            }
            if let Some(problem) = &sending.problem {
                ui.colored_label(ui.visuals().error_fg_color, problem);
            }
            ui.horizontal(|ui| {
                if ui.button("Send Out").clicked() || entered {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        let Some(send) = done else { return };
        let Some(sending) = self.sending_out.take().filter(|_| send) else { return };
        let shots: Vec<u64> = sending.shots.iter().map(|shot| shot.0).collect();
        if self.run_for("shot.sendOut", json!({ "shots": shots, "folder": sending.folder, "to": sending.to, "replace": true })).is_none() {
            // The window stays, and says why.
            self.sending_out = Some(SendOut { problem: self.error.clone(), ..sending });
        }
    }

    /// Ask for the file of a shot that has come back, then show what it would change.
    fn ask_bring_back(&mut self, shot: Option<ShotId>) {
        if let Some(path) = dialogs::returned_shot() {
            self.bring_back(path, shot);
        }
    }

    /// Open the window that shows what bringing a shot back from the file at `path` would
    /// change: in place of `shot`, or of the shot the file is of.
    fn bring_back(&mut self, path: std::path::PathBuf, shot: Option<ShotId>) {
        let Some(found) = self.run_for("shot.bringBack", json!({ "path": path, "shot": shot.map(|shot| shot.0), "preview": true })) else { return };
        let text = |key: &str| found[key].as_str().unwrap_or_default().to_string();
        let differences = found["differences"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        let Some(shot) = found["shot"].as_u64().map(ShotId) else { return };
        self.bringing_back = Some(BringBack { path, shot, name: text("name"), to: text("to"), differences, problem: None });
    }

    /// The window that shows what a returned shot would change, before it takes the place of
    /// the shot here.
    fn bring_back_window(&mut self, ctx: &egui::Context) {
        let Some(back) = self.bringing_back.as_ref() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            done = Some(true);
        }
        let window = egui::Window::new("Bring Shot Back").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]);
        window.show(ctx, |ui| {
            let from = if back.to.is_empty() { String::new() } else { format!(" from {}", back.to) };
            ui.label(format!("“{}” comes back{from}, from the file “{}”.", back.name, library::name_of(&back.path)))
                .on_hover_text(back.path.display().to_string());
            ui.separator();
            if back.differences.is_empty() {
                ui.weak("Nothing in it differs from the shot as it is here.");
            }
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for line in &back.differences {
                    ui.label(format!("•  {line}"));
                }
            });
            ui.separator();
            ui.weak("The shot here is replaced, and keeps its name and its place in the cut. Undo brings it back as it is now.");
            if let Some(problem) = &back.problem {
                ui.colored_label(ui.visuals().error_fg_color, problem);
            }
            ui.horizontal(|ui| {
                if ui.button("Replace the Shot").clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        let Some(replace) = done else { return };
        let Some(back) = self.bringing_back.take().filter(|_| replace) else { return };
        if self.run_for("shot.bringBack", json!({ "path": back.path, "shot": back.shot.0 })).is_none() {
            self.bringing_back = Some(BringBack { problem: self.error.clone(), ..back });
        }
    }

    /// Carry out what was asked for in the Media Storage panel.
    fn storage_actions(&mut self, actions: Vec<storage::Action>) {
        for action in actions {
            match action {
                storage::Action::Open(path) => self.open_recent(&path),
                storage::Action::BringBack(path) => self.bring_back(path, None),
                storage::Action::AddToLibrary(folder) => {
                    if !self.prefs.library_folders.contains(&folder) {
                        self.prefs.library_folders.push(folder.clone());
                    }
                    self.library.go(folder);
                }
                storage::Action::AddFavourite(folder) => {
                    if !self.prefs.storage_favourites.contains(&folder) {
                        self.prefs.storage_favourites.push(folder);
                    }
                }
                storage::Action::RemoveFavourite(folder) => self.prefs.storage_favourites.retain(|kept| *kept != folder),
                storage::Action::Import(path) => self.import_media(vec![path], false),
            }
        }
    }

    /// Items being dragged out of the media pool: what they are follows the pointer, and let
    /// go on a bin's row they are put into that bin.
    fn drop_items(&mut self, ui: &egui::Ui) {
        let Some(items) = self.item_drag.clone() else { return };
        let project = self.session.project().clone();
        let name = |item: &iskra_model::Item| match item {
            iskra_model::Item::Shot(id) => project.shot(*id).map(|shot| shot.name.clone()),
            iskra_model::Item::Storyboard(id) => project.storyboard(*id).map(|board| board.name.clone()),
            iskra_model::Item::Media(id) => project.media(*id).map(|media| media.name.clone()),
        };
        let said = match &items[..] {
            [one] => name(one).unwrap_or_default(),
            many => format!("{} items", many.len()),
        };
        // Sound over a timeline is laid on its sound tracks, from the frame under the pointer.
        let sounds: Vec<iskra_model::MediaId> = items
            .iter()
            .filter_map(|item| match item {
                iskra_model::Item::Media(id) => {
                    project.media(*id).filter(|media| matches!(media.kind, iskra_model::MediaKind::Sound { .. })).map(|media| media.id)
                }
                _ => None,
            })
            .collect();
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let drops = [self.storyboard_view.sound_drop.as_ref(), self.timeline.sound_drop.as_ref()];
        let laid =
            pos.filter(|_| !sounds.is_empty()).and_then(|pos| drops.into_iter().flatten().find_map(|drop| Some((drop.storyboard, drop.at(pos)?, drop.first))));
        let said = match laid {
            // The frame as the timeline numbers it: of the film, or of the shot.
            Some((storyboard, (frame, track), first)) => {
                let named = track.map(|track| project.storyboard(storyboard).and_then(|board| board.sound.get(track)).map(|of| of.name.clone()));
                let on = match named {
                    Some(Some(name)) => name,
                    Some(None) => "a new sound track".to_string(),
                    None => "a sound track".to_string(),
                };
                format!("{said}: on {on} from frame {}", i64::from(frame) - first + 1)
            }
            None => said,
        };
        drag_label(ui.ctx(), &said);
        if down {
            return;
        }
        self.item_drag = None;
        if let Some((storyboard, (frame, track), _)) = laid {
            for media in sounds {
                self.run("sound.place", json!({ "storyboard": storyboard.0, "media": media.0, "start": frame, "track": track }));
            }
        } else if let Some(bin) = pos.and_then(|pos| self.media.bin_at(pos)) {
            self.run("item.setBin", json!({ "items": items, "bin": bin.map(|bin| bin.0) }));
        }
    }

    /// What is written of the panel under the playhead: the Panels panel's foot.
    fn shot_notes(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        match self.shot.filter(|_| !self.in_gap).and_then(|id| project.shot(id)) {
            Some(shot) => {
                let rate = project.settings.frame_rate.as_f64();
                let actions = self.notes_view.show(ui, shot, self.clip(), self.tools.frame, rate);
                self.item_actions(ui.ctx(), actions);
            }
            None => {
                ui.weak("The playhead is on no shot.");
            }
        }
    }

    /// The drawing substitution picker (plan §4.13), for the layer that is drawn on.
    fn substitution_panel(&mut self, ui: &mut egui::Ui) {
        // The drawings as the skin the shot is shown in has them, under the day drawings' ids.
        let project = self.viewport.skins_show(self.session.project());
        let Some(layer) = self.layer.and_then(|id| project.layer(id)) else {
            ui.weak("Select a layer to see its drawings and pick the one to show on this frame.");
            return;
        };
        let exposed = layer.exposure.at(self.tools.frame);
        let own = self.session.project().layer(layer.id);
        let skin = self.shot().and_then(|shot| shot.skin);
        let day_only: Vec<iskra_model::DrawingId> = match (skin, own) {
            (Some(skin), Some(own)) => own.drawings.iter().filter(|day| own.variant(skin, day.id).is_none()).map(|day| day.id).collect(),
            _ => Vec::new(),
        };
        let styles = self.shot().map_or(Vec::new(), |shot| shot.styles.clone());
        let colours = self.colours.of(&project.palette, &styles);
        // A board that is locked here shows its drawings, and none is put on its frames; nor
        // does a layer locked on its row.
        let locked = self.locked_layers().contains(&layer.id);
        if self.locked_boards().contains(&layer.id) {
            ui.weak("A board, locked here: open its lock on its row of the timeline to change its drawings");
        } else if locked {
            ui.weak("Locked: unlock it on its row of the timeline, or the row of what carries it, to change its drawings");
        }
        let picked = self.substitution.show(ui, layer, &colours, exposed, &day_only).filter(|_| !locked);
        let group = self.substitution.group_shown(layer).map(|group| group.name.clone());
        self.substitution_picked(layer.id, group, picked);
    }

    /// The bar's *Groups* of the Drawing Substitution panel: the tabs of the drawing groups
    /// of the layer that is drawn on.
    fn substitution_groups(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let layer = self.layer.and_then(|id| project.layer(id));
        let picked = self.substitution.groups_bar(ui, layer);
        let locked = layer.is_some_and(|layer| self.locked_layers().contains(&layer.id) || self.locked_boards().contains(&layer.id));
        if let Some(layer) = layer.filter(|_| !locked) {
            self.substitution_picked(layer.id, None, picked);
        }
    }

    /// Do what was picked in the Drawing Substitution panel for `layer`, shown in `group`.
    fn substitution_picked(&mut self, layer: iskra_model::LayerId, group: Option<String>, picked: Option<substitution::Picked>) {
        let ids = |drawings: &[iskra_model::DrawingId]| drawings.iter().map(|drawing| drawing.0).collect::<Vec<_>>();
        match picked {
            Some(substitution::Picked::Drawing(drawing)) => self.substitute(drawing),
            // An empty drawing in the cell, as New Drawing makes it, in the group shown.
            Some(substitution::Picked::New) => self.run("drawing.newDrawing", json!({ "layer": layer.0, "frame": self.tools.frame, "group": group })),
            Some(substitution::Picked::Rename(drawing, name)) => self.run("drawing.rename", json!({ "layer": layer.0, "drawing": drawing.0, "name": name })),
            Some(substitution::Picked::Delete(drawings)) => self.run("drawing.delete", json!({ "layer": layer.0, "drawings": ids(&drawings) })),
            Some(substitution::Picked::Reorder(layer, order)) => self.run("drawing.reorder", json!({ "layer": layer.0, "order": ids(&order) })),
            Some(substitution::Picked::Group(drawings)) => {
                let made = self.run_for("drawingGroup.add", json!({ "layer": layer.0, "drawings": ids(&drawings) }));
                if let Some(name) = made.as_ref().and_then(|made| made["name"].as_str()) {
                    self.substitution.name_new_group(name);
                }
            }
            Some(substitution::Picked::AddToGroup(group, drawings)) => {
                self.run("drawingGroup.add", json!({ "layer": layer.0, "group": group, "drawings": ids(&drawings) }));
            }
            Some(substitution::Picked::Ungroup(drawings)) => self.run("drawingGroup.remove", json!({ "layer": layer.0, "drawings": ids(&drawings) })),
            Some(substitution::Picked::RenameGroup(from, to)) => {
                if self.run_for("drawingGroup.rename", json!({ "layer": layer.0, "group": from, "name": to })).is_some() {
                    self.substitution.group_renamed(layer, &from, &to);
                }
            }
            Some(substitution::Picked::DeleteGroup(group)) => self.run("drawingGroup.delete", json!({ "layer": layer.0, "group": group })),
            Some(substitution::Picked::ReorderGroup(layer, group, order)) => {
                self.run("drawingGroup.reorder", json!({ "layer": layer.0, "group": group, "order": ids(&order) }));
            }
            None => {}
        }
    }

    /// Show `drawing` on the current frame of the layer that is drawn on. With the picker set
    /// to move on, it shows for that many frames and the playhead goes on by as many; else it
    /// takes the place of the drawing held here, from this frame to the end of the hold.
    fn substitute(&mut self, drawing: iskra_model::DrawingId) {
        let Some((layer, shot)) = self.layer.zip(self.shot()) else { return };
        let Some(exposure) = shot.layer(layer).map(|layer| &layer.exposure) else { return };
        let (frame, advance, duration) = (self.tools.frame, self.prefs.substitution_advance, shot.duration);
        // In an empty cell there is no hold to take the place of: up to the next drawing.
        let hold = exposure.hold_from(frame, duration);
        let length = if advance > 0 { advance } else { hold };
        if self.run_for("exposure.set", json!({ "layer": layer.0, "frame": frame, "length": length, "drawing": drawing.0 })).is_some() && advance > 0 {
            self.tools.frame = (frame + advance).min(duration.saturating_sub(1));
            self.film_frame = self.film_frame_of(self.tools.frame).unwrap_or(self.film_frame);
            self.playing = None;
        }
    }

    /// Swap the drawing on the current frame for the next one in the layer's pool, or the
    /// previous one, going round at the ends.
    fn cycle_drawing(&mut self, forward: bool) {
        // Not on a board that is locked here, nor a layer locked on its row.
        if self.layer.is_some_and(|id| self.locked_layers().contains(&id)) {
            return;
        }
        let Some(layer) = self.layer.and_then(|id| self.session.project().layer(id)) else { return };
        let count = layer.drawings.len();
        let now = layer.exposure.at(self.tools.frame).and_then(|id| layer.drawings.iter().position(|d| d.id == id));
        let to = match (now, forward) {
            (Some(now), true) => (now + 1) % count.max(1),
            (Some(now), false) => (now + count - 1) % count.max(1),
            (None, true) => 0,
            (None, false) => count.saturating_sub(1),
        };
        if let Some(drawing) = layer.drawings.get(to).map(|d| d.id) {
            self.substitute(drawing);
        }
    }

    /// The function curve editor, for the peg the keyframe commands work on, or for the effect
    /// node that is picked alone, as Properties is.
    fn curves_panel(&mut self, ui: &mut egui::Ui) {
        self.curves.breakdowns = self.prefs.breakdowns;
        let project = self.session.project().clone();
        let Some(shot) = self.shot.and_then(|id| project.shot(id)) else {
            ui.weak("Open a shot to see how its values change over it.");
            return;
        };
        // A driven peg's values as they come out with its driver, frame by frame.
        let peg_node = |peg: &iskra_model::Peg| {
            let driven = match shot.driver_of(peg.id).filter(|driver| !driver.off) {
                Some(_) => (0..shot.duration.min(5000)).map(|frame| shot.pose(peg, frame)).collect(),
                None => Vec::new(),
            };
            curves::Node::Peg(peg.clone(), driven)
        };
        // Several nodes picked, each of them: a layer by the peg it is on.
        let mut nodes: Vec<curves::Node> = Vec::new();
        if self.picked.len() > 1 {
            let mut seen = std::collections::BTreeSet::new();
            for id in &self.picked {
                let node = if let Some(effect) = shot.effect(iskra_model::EffectId(*id)) {
                    Some(curves::Node::Effect(effect.clone()))
                } else if let Some(bones) = shot.deformer(iskra_model::DeformerId(*id)) {
                    Some(curves::Node::Bones(bones.clone()))
                } else {
                    let peg = shot.peg(PegId(*id)).or_else(|| shot.peg(shot.layer(LayerId(*id))?.parent?));
                    peg.map(peg_node)
                };
                if let Some(node) = node.filter(|node| seen.insert(node.id())) {
                    nodes.push(node);
                }
            }
        }
        // One, as the keyframe commands have it: the effect node picked, the bones keyed, or
        // the peg in hand.
        if nodes.is_empty() {
            let picked = self.picked.iter().next().filter(|_| self.picked.len() == 1);
            if let Some(effect) = picked.and_then(|id| shot.effect(iskra_model::EffectId(*id))) {
                nodes.push(curves::Node::Effect(effect.clone()));
            } else if let Some(bones) = self.keyed_bones() {
                nodes.push(curves::Node::Bones(bones.clone()));
            } else if let Some(peg) = self.target_peg().and_then(|peg| shot.peg(peg)) {
                nodes.push(peg_node(peg));
            }
        }
        if nodes.is_empty() {
            ui.weak("Select a peg, a layer that is on one or that bones bend, or pick an effect node, to see how its values change over the shot. Pick several to see their curves together.");
            return;
        }
        let actions = self.curves.show_nodes(ui, shot.duration, &nodes, self.tools.frame);
        self.curve_actions(ui.ctx(), actions);
    }

    /// What the function curves ask: a keyframe's value changed takes, with Adjust on, the
    /// other keyframes picked on the timeline along, as a change in the viewport does. The
    /// Animate switch has no say: a curve's keys are changed where they are.
    fn curve_actions(&mut self, ctx: &egui::Context, mut actions: Vec<Action>) {
        for action in &mut actions {
            if let Action::Run(id, params) = action {
                self.adjusting(id, params);
            }
        }
        self.timeline_actions(ctx, actions);
    }

    /// Carry out what was asked for in the timeline or the function curve editor.
    fn timeline_actions(&mut self, ctx: &egui::Context, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Select { node, frame } => {
                    if node.is_some() {
                        // A layer or a peg selected lets the group in hand go, and the bones.
                        (self.timeline.group_in_hand, self.bones_in_hand) = (None, None);
                    }
                    // A plain click picks the one node, and lets the others go.
                    match node {
                        Some(Node::Layer(LayerId(id)) | Node::Peg(PegId(id))) => self.picked = [id].into(),
                        None => {}
                    }
                    match node {
                        Some(Node::Layer(layer)) => (self.layer, self.peg) = (Some(layer), None),
                        Some(Node::Peg(peg)) => (self.layer, self.peg) = (None, Some(peg)),
                        None => {}
                    }
                    self.tools.frame = frame;
                    self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
                    self.playing = None;
                }
                // A node let go on the Library panel is saved there; let go elsewhere, it
                // was not on its way to the library.
                Action::Save { parts, at: Some(at) } => {
                    if self.library_area.is_some_and(|area| area.contains(at)) {
                        self.save_to_library(parts, self.library.folder_at(at));
                    }
                }
                Action::Save { parts, at: None } => self.save_to_library(parts, None),
                Action::ImportAnimation(peg) => self.import_animation_onto(peg),
                Action::PickBones(bones) => self.bones_in_hand = self.layer.map(|layer| (bones, layer)),
                Action::Pick(nodes) => {
                    // With nothing picked, what was selected is let go of too, as by Escape.
                    if nodes.is_empty() {
                        self.let_go_of_node();
                    }
                    // A Pose Control's row or key picked is the one the Poses panel shows.
                    let project = self.session.project().clone();
                    let control =
                        nodes.iter().map(|node| iskra_model::PoseControlId(*node)).find(|id| project.shots.iter().any(|shot| shot.control(*id).is_some()));
                    if control.is_some() {
                        self.poses_panel.selected = control;
                    }
                    self.picked = nodes.into_iter().collect();
                }
                Action::Bar(asked) => self.answer_bar(ctx, asked),
                Action::Command(id) => {
                    if let Some(command) = commands::command(id).filter(|command| (command.enabled)(self)) {
                        (command.run)(self, ctx);
                    }
                }
                // A peg made here becomes the selected one.
                Action::Run(id, mut params) => {
                    // A peg wired into a deformer's port takes hold of it where it is on the
                    // frame shown.
                    if id == "deformer.setPort" && params.get("frame").is_none() {
                        params["frame"] = json!(self.tools.frame);
                    }
                    // The display and the camera are picked with the others to be moved with
                    // them, and are in no group.
                    if let ("group.new", Some(shot), Some(nodes)) = (id, self.shot().cloned(), params["nodes"].as_array_mut()) {
                        nodes.retain(|node| node.as_u64().is_none_or(|node| node != shot.id.0 && node != shot.camera.id.0));
                        // A composite of the group's own goes under what it gathers.
                        let keys: Vec<u64> = nodes.iter().filter_map(Value::as_u64).collect();
                        if params["composite"] == json!(true) && params["compositeAt"].is_null() {
                            params["compositeAt"] = json!(self.nodes.below(&shot, &keys));
                        }
                    }
                    // A keyframe that is one of several picked is eased with them, which
                    // stay picked.
                    let key =
                        [("peg.setEase", "peg"), ("deformer.setEase", "deformer"), ("effect.setEase", "effect")].into_iter().find(|(ease, _)| *ease == id);
                    if let Some((_, kind)) = key {
                        let eases = self.picked_eases(&params);
                        let among = eases.iter().any(|one| one["id"] == id && one["params"][kind] == params[kind] && one["params"]["frame"] == params["frame"]);
                        if among && eases.len() > 1 {
                            self.run("edit.batch", json!({ "commands": eases, "title": "Set Keyframe Ease" }));
                            continue;
                        }
                    }
                    let mut all = self.for_all_picked(id, &params);
                    // A group deleted with all in it, and with what is picked beside it.
                    if let ("group.delete", true, Some(group)) = (id, params["contents"] == json!(true), params["group"].as_u64()) {
                        let beside = if self.picked.contains(&group) { self.picked.clone() } else { std::collections::BTreeSet::new() };
                        all = self.deletes_of(beside.into_iter().chain([group]).collect());
                    }
                    if !all.is_empty() {
                        self.run_several(all);
                        continue;
                    }
                    let made = self.run_for(id, params);
                    self.select_made_layer(id, made.as_ref());
                    let made = made.and_then(|made| made["id"].as_u64());
                    if let ("peg.new", Some(peg)) = (id, made) {
                        self.peg = Some(PegId(peg));
                    }
                }
            }
        }
    }

    /// Select the peg that moves the camera of the shot that is open; if it was deleted, put
    /// a new one above the camera first.
    fn add_camera_peg(&mut self) {
        let Some(shot) = self.shot else { return };
        // A shot's camera has its peg from the start: that one is selected, and no second made.
        if let Some(peg) = self.session.project().shot(shot).and_then(|shot| shot.camera.parent) {
            (self.layer, self.peg) = (None, Some(peg));
            return;
        }
        if let Some(peg) = self.run_for("peg.new", json!({ "shot": shot.0, "aboveCamera": true })).and_then(|made| made["id"].as_u64()) {
            (self.layer, self.peg) = (None, Some(PegId(peg)));
        }
    }

    fn onion_panel(&mut self, ui: &mut egui::Ui) {
        let (frame, layers) = (self.tools.frame, self.onion_layers());
        let display = &mut self.display;
        ui.checkbox(&mut display.onion, "Onion Skin");
        ui.checkbox(&mut display.light_table, "Light Table").on_hover_text("Fade the other layers");
        ui.separator();
        ui.radio_value(&mut display.mode, OnionMode::Drawing, "By Drawing").on_hover_text("The previous and next different drawings, skipping holds");
        ui.radio_value(&mut display.mode, OnionMode::Frame, "By Frame").on_hover_text("Every frame in the range");
        ui.radio_value(&mut display.mode, OnionMode::Keyframe, "By Keyframe")
            .on_hover_text("The keyframes alone of the pegs and bones that move the layer: its poses, without the drawings and frames between them");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut display.before).range(0..=12).prefix("Before "));
            ui.add(egui::DragValue::new(&mut display.after).range(0..=12).prefix("After "));
        });
        ui.add(egui::Slider::new(&mut display.opacity, 0.05..=1.0).text("Opacity"));
        ui.checkbox(&mut display.line_art_only, "Line Art Only");
        ui.checkbox(&mut display.outline, "Outlines Only")
            .on_hover_text("Of what an onion-skinned drawing covers, only the edge is shown: a filled shape is its outline, and what is drawn over it is seen");
        ui.separator();
        use onion::GhostPlace;
        ui.radio_value(&mut display.place, GhostPlace::WithLayer, "With Each Layer")
            .on_hover_text("Each layer's ghosts under that layer, among the other drawings");
        let merged = "The ghosts of one frame merged into one even silhouette, so that a part drawn in several pieces reads as one. \
                      Needs the graphics card, and not with Outlines Only, which shows them with each layer";
        ui.radio_value(&mut display.place, GhostPlace::Under, "Under All").on_hover_text(format!("All the ghosts under the whole picture. {merged}"));
        ui.radio_value(&mut display.place, GhostPlace::Over, "Over All").on_hover_text(format!("All the ghosts over the whole picture. {merged}"));
        ui.separator();
        // Of every layer whose onion skin shows, the drawing on the frame, as it is here.
        let shot = self.shot.and_then(|id| self.session.project().shot(id));
        let here: Vec<onion::Pin> = layers
            .iter()
            .filter_map(|&layer| Some(onion::Pin { layer, drawing: shot?.layer(layer)?.exposure.at(frame)?, frame }))
            .filter(|pin| !display.pinned.contains(pin))
            .collect();
        let pin = if layers.len() > 1 { "Pin These Drawings" } else { "Pin This Drawing" };
        if ui.add_enabled(!here.is_empty(), egui::Button::new(pin)).on_hover_text("Keep showing each as it is on this frame, on every frame").clicked() {
            display.pinned.extend(here);
        }
        if ui.add_enabled(!display.pinned.is_empty(), egui::Button::new("Clear Pins")).clicked() {
            display.pinned.clear();
        }
        ui.separator();
        ui.label("Shift and trace: Alt-drag moves the onion skin,\nAlt-Shift-drag turns it.");
        // What it moves: all the onion-skinned drawings together, or one of those that show
        // now, by its own move, to lay two drawings that are apart over each other.
        let mut shown: Vec<(iskra_model::DrawingId, String)> = Vec::new();
        if let Some(shot) = shot {
            for layer in layers.iter().filter_map(|&id| shot.layer(id)) {
                let ghosts = viewport::ghosts_of(shot, layer, frame, display);
                let named = |ghost: &onion::Ghost| {
                    let name = layer.drawing(ghost.drawing).map_or(String::new(), |drawing| drawing.name.clone());
                    let which = match ghost.distance {
                        ..0 => format!("{} before", -ghost.distance),
                        0 => "pinned".to_string(),
                        1.. => format!("{} after", ghost.distance),
                    };
                    (ghost.drawing, format!("Drawing {name} ({which})"))
                };
                for (drawing, said) in ghosts.iter().rev().map(named) {
                    if !shown.iter().any(|(listed, _)| *listed == drawing) {
                        shown.push((drawing, said));
                    }
                }
            }
        }
        // A drawing that is no longer among them is no longer the one that is moved.
        if display.shifting.is_some_and(|drawing| !shown.iter().any(|(listed, _)| *listed == drawing)) {
            display.shifting = None;
        }
        ui.radio_value(&mut display.shifting, None, "Moves all together");
        for (drawing, said) in shown {
            let moved = display.shifts.get(&drawing).is_some_and(|shift| *shift != Default::default());
            ui.radio_value(&mut display.shifting, Some(drawing), if moved { format!("{said}, moved") } else { said })
                .on_hover_text("Alt-drag moves this drawing alone, wherever it shows as onion skin");
        }
        if ui.add_enabled(display.is_shifted(), egui::Button::new("Reset Shift and Trace")).on_hover_text("Puts every drawing back where it is").clicked() {
            display.reset_shifts();
        }
    }

    /// Every state of the undo history; clicking one goes to it.
    fn history_panel(&mut self, ui: &mut egui::Ui) {
        let mut go = None;
        for entry in self.session.history().entries() {
            if ui.selectable_label(entry.current, &entry.label).clicked() {
                go = Some(entry.index);
            }
        }
        if let Some(index) = go {
            self.run("edit.gotoHistory", json!({ "index": index }));
        }
    }

    /// The page bar (plan §7.2): an icon for each page, and after them the status of the work.
    /// The strip at the foot of the window (plan §7.11): the pages in its middle, what the app
    /// has to say on the left, and what is to be known of the shot on the right.
    fn page_bar(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::of(ui.ctx());
        let pages: Vec<Page> = Page::ALL.into_iter().filter(|page| !self.prefs.hidden_pages.contains(page)).collect();
        let (strip, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), PAGE_ICON + 10.0), egui::Sense::hover());
        let each = PAGE_ICON + 14.0;
        let middle = egui::Rect::from_center_size(strip.center(), egui::vec2(each * pages.len() as f32, strip.height()));
        #[cfg(test)]
        self.page_icons.clear();
        for (index, page) in pages.into_iter().enumerate() {
            let place = egui::Rect::from_min_size(middle.min + egui::vec2(each * index as f32, 0.0), egui::vec2(each, strip.height()));
            let showing = self.page == page;
            let button = ui.interact(place, egui::Id::new(("page", page)), egui::Sense::click()).on_hover_text(page.purpose());
            if button.hovered() && !showing {
                ui.painter().rect_filled(place.shrink(2.0), 5.0, theme.surface_raised);
            }
            // The page that is showing is the one in the accent colour.
            let tint = if showing {
                theme.accent
            } else if button.hovered() {
                theme.text
            } else {
                theme.text_muted
            };
            icons::image(page.icon(), PAGE_ICON, tint).paint_at(ui, egui::Rect::from_center_size(place.center(), egui::Vec2::splat(PAGE_ICON)));
            #[cfg(test)]
            self.page_icons.push((page, place));
            if button.clicked() {
                self.page = page;
            }
        }
        let side = |from: f32, to: f32| egui::Rect::from_min_max(egui::pos2(from, strip.min.y), egui::pos2(to.max(from), strip.max.y));
        let mut left = ui
            .new_child(egui::UiBuilder::new().max_rect(side(strip.min.x + 4.0, middle.min.x - 12.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        left.set_clip_rect(left.max_rect().intersect(ui.clip_rect()));
        self.messages(&mut left);
        let mut right = ui
            .new_child(egui::UiBuilder::new().max_rect(side(middle.max.x + 12.0, strip.max.x - 4.0)).layout(egui::Layout::right_to_left(egui::Align::Center)));
        right.set_clip_rect(right.max_rect().intersect(ui.clip_rect()));
        self.facts(&mut right);
    }

    /// What is to be known at a glance, from the right edge leftwards: the pen, the view's zoom,
    /// the frame rate, the resolution, and the shot, whose name is a menu of the project's
    /// shots to go to another by.
    fn facts(&mut self, ui: &mut egui::Ui) {
        let settings = &self.session.project().settings;
        ui.weak(match self.stylus.sample() {
            Some(pen) => format!("{} {:.0}%", if pen.eraser { "Eraser end" } else { "Pen" }, pen.pressure * 100.0),
            None => "Mouse".to_string(),
        });
        ui.separator();
        ui.weak(format!("{:.0}%", self.viewport.view.zoom * 100.0)).on_hover_text("How large the view shows the shot");
        ui.separator();
        ui.weak(format!("{} fps", settings.frame_rate.label()));
        ui.separator();
        ui.weak(format!("{} × {}", settings.width, settings.height));
        ui.separator();
        let shots = self.shot_names();
        // The name of the shot in hand, with a small arrow: the others are under it.
        let name = shots.iter().find(|(.., in_hand)| *in_hand).map_or("no shot", |(_, name, _)| name.as_str());
        let mut chosen = None;
        // A long list scrolls within the room the window has for it (the user's, 2026-12-14).
        let mut listed = None;
        let menu = ui.add_enabled_ui(!shots.is_empty(), |ui| {
            ui.menu_button(format!("{name} ⌄"), |ui| {
                let scroll = egui::ScrollArea::vertical().id_salt("shot menu").show(ui, |ui| {
                    for (id, name, in_hand) in &shots {
                        if ui.radio(*in_hand, name).clicked() {
                            chosen = Some(*id);
                            ui.close();
                        }
                    }
                });
                listed = Some((scroll.inner_rect, scroll.content_size.y));
            })
        });
        let button = menu.inner.response.on_hover_text("The shot that is worked on. Click for the project's shots, to go to another");
        #[cfg(test)]
        {
            self.shot_menu = Some(button.rect);
            self.shot_menu_list = listed.or(self.shot_menu_list);
        }
        let _ = listed;
        let _ = button;
        if let Some(shot) = chosen {
            self.set_shot(shot);
        }
    }

    /// The project's shots by name, A to Z (the user's, 2026-12-09), each with its name and
    /// whether it is the one that is worked on: what the bottom strip's menu of shots lists.
    fn shot_names(&self) -> Vec<(ShotId, String, bool)> {
        let mut shots: Vec<(ShotId, String, bool)> =
            self.session.project().shots.iter().map(|shot| (shot.id, shot.name.clone(), self.shot == Some(shot.id))).collect();
        shots.sort_by_cached_key(|(_, name, _)| name_order(name));
        shots
    }

    /// What the app has to say, the most pressing first: why the last command failed, a shot
    /// that is out, a drawing shown too large.
    fn messages(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.add(egui::Label::new(egui::RichText::new(error).color(ui.visuals().error_fg_color)).truncate()).on_hover_text(error);
        }
        // A shot that is out is expected back, and what comes back takes its place.
        if let Some(shot) = self.shot().filter(|shot| shot.status == Status::Out) {
            let said = format!("{}: what is changed here is lost when it comes back", items::status_text(shot));
            ui.add(egui::Label::new(egui::RichText::new(said).color(items::status_color(ui.ctx(), Status::Out))).truncate());
        }
        // A drawing shown so large that its pixels show (plan §4.10).
        if let Some((layer, by)) = self.viewport.coarse.first() {
            let name = self.shot().and_then(|shot| shot.layer(*layer)).map_or("A layer", |layer| layer.name.as_str());
            let said = format!("{name} is shown {by:.1}× the size of its pixels here: it will look soft");
            ui.add(egui::Label::new(egui::RichText::new(said).color(Theme::of(ui.ctx()).colour(theme::Role::Coarse))).truncate()).on_hover_text(
                "One pixel of the drawing covers more than one and a half of the picture. Draw the layer at a higher resolution, or keep it smaller",
            );
        }
    }
}

/// How `name` is put in order among others: letters whatever their case, and a run of
/// digits as the number it is, so that `Run 2` comes before `Run 10`.
fn name_order(name: &str) -> Vec<Result<u128, String>> {
    let mut parts: Vec<Result<u128, String>> = Vec::new();
    for c in name.chars() {
        match (c.to_digit(10), parts.last_mut()) {
            (Some(digit), Some(Ok(number))) => *number = number.saturating_mul(10).saturating_add(u128::from(digit)),
            (Some(digit), _) => parts.push(Ok(u128::from(digit))),
            (None, Some(Err(text))) => text.extend(c.to_lowercase()),
            (None, _) => parts.push(Err(c.to_lowercase().collect())),
        }
    }
    parts
}

#[cfg(test)]
mod tests;
mod tool_options;
