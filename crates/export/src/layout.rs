//! Layouts (the user's of 2026-12-21): of each shot of a storyboard, or each of its panels, one
//! picture of its boards with all that the camera's frame passes over in it, and the frame
//! itself drawn on it where the camera has keyframes. A background is drawn, and a move
//! planned, over it.
//!
//! The boards are seen as the camera at home sees them, so that a pan or a zoom is a frame that
//! moves over a picture that stands still. The frames are where the camera's lie on the picture
//! plane, at depth 0: what lies at another depth goes past them as fast as its depth has it.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use iskra_drawing::{Affine, Point};
use iskra_model::{Project, Shot, ShotId, StoryboardId, Work};
use iskra_render::View;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{ExportError, Format, Settings};

/// The most pixels along a side of a layout, and in all, whatever it is asked to be: at 16
/// bytes a pixel while it is made, two thousand million of them.
const LONGEST: f64 = 16_384.0;
const MOST: f64 = 120_000_000.0;

/// How many layouts are made at once: each is held whole.
const AT_ONCE: usize = 3;

/// What a file's name can be made of, as it is written in the pattern, and what each is.
pub const NAME_PARTS: [(&str, &str); 6] = [
    ("{shot}", "The shot's name"),
    ("{panel}", "The panel's number in the shot"),
    ("{scene}", "The scene the shot is given to"),
    ("{sequence}", "The sequence the shot is given to"),
    ("{storyboard}", "The storyboard's name"),
    ("{project}", "The project's name"),
];

/// The kind of file a layout is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LayoutFormat {
    #[default]
    Png,
    Jpeg,
    Tiff,
    Exr,
    /// A Photoshop file, with the paper, each board and each of the camera's frames on a layer
    /// of its own.
    Psd,
}

impl LayoutFormat {
    pub const ALL: [LayoutFormat; 5] = [LayoutFormat::Png, LayoutFormat::Jpeg, LayoutFormat::Tiff, LayoutFormat::Exr, LayoutFormat::Psd];

    /// The kind of picture it is; `None` for one with layers.
    fn flat(self) -> Option<Format> {
        match self {
            LayoutFormat::Png => Some(Format::Png),
            LayoutFormat::Jpeg => Some(Format::Jpeg),
            LayoutFormat::Tiff => Some(Format::Tiff),
            LayoutFormat::Exr => Some(Format::Exr),
            LayoutFormat::Psd => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LayoutFormat::Png => "PNG",
            LayoutFormat::Jpeg => "JPEG",
            LayoutFormat::Tiff => "TIFF",
            LayoutFormat::Exr => "EXR",
            LayoutFormat::Psd => "PSD, with layers",
        }
    }

    pub fn extension(self) -> &'static str {
        self.flat().map_or("psd", Format::extension)
    }

    pub fn has_alpha(self) -> bool {
        self.flat().is_none_or(Format::has_alpha)
    }
}

/// How layouts are made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LayoutOptions {
    /// The files' names, with [`NAME_PARTS`] in it.
    pub pattern: String,
    pub format: LayoutFormat,
    /// With transparency where nothing is painted; else on white. In a Photoshop file, the
    /// paper's layer is hidden.
    pub alpha: bool,
    /// How large the camera's frame is on the picture, in percent of the shot's own size, where
    /// the camera sees the boards as large as they are drawn: 200 is twice as wide and as high.
    pub scale: f64,
    /// How much wider and higher the picture is than what the camera's frames reach over, in
    /// percent.
    pub expand: f64,
    /// The smallest of the camera's frames is as large as `scale` says, for the picture to be
    /// sharp where the camera is nearest.
    pub fit_smallest: bool,
    /// The most pixels along the picture's longer side.
    pub limit: Option<u32>,
    /// The camera's frame is drawn, on each of its keyframes and at both ends.
    pub frames: bool,
    /// A picture for each panel, not for each shot.
    pub panels: bool,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            pattern: "{shot}_layout".to_string(),
            format: LayoutFormat::Png,
            alpha: false,
            scale: 100.0,
            expand: 10.0,
            fit_smallest: false,
            limit: Some(8192),
            frames: true,
            panels: false,
        }
    }
}

/// The camera's frame as it is drawn on a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraFrame {
    /// The shot's frames it is there on, of those drawn, from 0.
    pub on: Vec<u32>,
    /// Its corners on the picture plane, in scene units, round from the top left.
    pub corners: [[f64; 2]; 4],
}

/// A layout to be made: which file it is, and what is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub shot: ShotId,
    /// The panel, from 1.
    pub panel: usize,
    /// The name of its file.
    pub file: String,
    /// The frame of the shot its boards are shown as they are on.
    pub frame: u32,
    pub cameras: Vec<CameraFrame>,
    /// The part of the picture plane it is of, in scene units from the middle of the camera's
    /// frame at home.
    pub low: [f64; 2],
    pub high: [f64; 2],
    /// How many pixels a scene unit is, and the picture's size.
    pub scale: f64,
    pub size: [u32; 2],
    /// It is smaller than its scale asks for, by the limit set or the most a picture can be.
    pub limited: bool,
}

/// Where the camera's frame lies on the picture plane on `frame`.
fn corners(shot: &Shot, settings: &iskra_model::Settings, frame: u32) -> Option<[[f64; 2]; 4]> {
    let to_scene = shot.seen(0.0, frame)?.inverse()?;
    let (x, y) = (f64::from(settings.width) / 2.0, f64::from(settings.height) / 2.0);
    let corners = [(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| to_scene.apply(Point::new(x, y))).map(|at| [at.x, at.y]);
    corners.iter().flatten().all(|value| value.is_finite()).then_some(corners)
}

fn across(corners: &[[f64; 2]; 4]) -> f64 {
    (corners[1][0] - corners[0][0]).hypot(corners[1][1] - corners[0][1])
}

/// The layout of `shot` over its frames from `first` to before `after`: all but its file's
/// name. `None` where the camera sees the picture plane on none of them.
fn lay(project: &Project, shot: &Shot, panel: usize, (first, after): (u32, u32), options: &LayoutOptions) -> Option<Layout> {
    let settings = &project.settings;
    let passed: Vec<[[f64; 2]; 4]> = (first..after).filter_map(|frame| corners(shot, settings, frame)).collect();
    let points = || passed.iter().flatten();
    let side = |at: usize| points().map(|point| point[at]).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)));
    let ((left, right), (top, bottom)) = (side(0), side(1));
    if !(right > left && bottom > top) {
        return None;
    }
    let more = options.expand.clamp(0.0, 400.0) / 200.0;
    let (wide, high) = (right - left, bottom - top);
    let (low, high) = ([left - wide * more, top - high * more], [right + wide * more, bottom + high * more]);
    // The camera's frame at home is as wide as the shot, in scene units.
    let smallest = passed.iter().map(across).fold(f64::INFINITY, f64::min);
    let frame = if options.fit_smallest { smallest } else { f64::from(settings.width) };
    let asked = options.scale.clamp(1.0, 2000.0) / 100.0 * f64::from(settings.width) / frame.max(1e-6);
    let (wide, tall) = (high[0] - low[0], high[1] - low[1]);
    let longest = options.limit.map_or(LONGEST, |limit| f64::from(limit.max(16)).min(LONGEST));
    let scale = asked.min(longest / wide.max(tall)).min((MOST / (wide * tall)).sqrt());
    let size = [wide, tall].map(|side| (side * scale).round().max(1.0) as u32);
    // The keyframes of the camera's lens and of every peg over it, and both ends.
    let mut keys: BTreeSet<u32> = shot.camera_keys();
    keys.extend(shot.ancestors(shot.camera.parent).flat_map(|peg| peg.animation.key_frames()));
    keys.retain(|frame| (first..after).contains(frame));
    keys.extend([first, after - 1]);
    let mut cameras: Vec<CameraFrame> = Vec::new();
    for on in keys {
        let Some(corners) = corners(shot, settings, on) else { continue };
        let same = |camera: &&mut CameraFrame| {
            let apart = camera.corners.iter().flatten().zip(corners.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            apart * scale < 1.0
        };
        match cameras.iter_mut().find(same) {
            Some(camera) => camera.on.push(on),
            None => cameras.push(CameraFrame { on: vec![on], corners }),
        }
    }
    Some(Layout { shot: shot.id, panel, file: String::new(), frame: first, cameras, low, high, scale, size, limited: scale < asked * 0.999 })
}

/// A file's name by `pattern`: what is put in it that is empty leaves no gap.
fn named(pattern: &str, parts: [&str; 6]) -> String {
    let mut name = pattern.to_string();
    for ((part, _), value) in NAME_PARTS.iter().zip(parts) {
        name = name.replace(part, value.trim());
    }
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    let name = name.trim_matches(['_', ' ', '-']);
    if name.is_empty() { "Layout".to_string() } else { crate::file_name(name) }
}

/// The layouts of `shots` of storyboard `storyboard`, or of all with none given, in the order
/// of the film, as `options` say. `name` is the project's. Of two that would have one file, the
/// second is numbered. Nothing is painted: the shots need not be loaded.
pub fn layouts(project: &Project, storyboard: StoryboardId, shots: Option<&[ShotId]>, options: &LayoutOptions, name: &str) -> Vec<Layout> {
    let Some(board) = project.storyboard(storyboard) else { return Vec::new() };
    let mut clips: Vec<_> = board.clips().iter().filter(|clip| shots.is_none_or(|shots| shots.contains(&clip.shot))).collect();
    clips.sort_by_key(|clip| clip.start);
    let mut taken: HashSet<String> = HashSet::new();
    let mut made = Vec::new();
    for (clip, shot) in clips.into_iter().filter_map(|clip| Some((clip, project.shot(clip.shot)?))) {
        // Each stretch it has a picture of, within the cut.
        let stretches: Vec<(usize, u32, u32)> = if options.panels {
            let panels = shot.panels();
            let panel = |(at, panel): (usize, &iskra_model::Panel)| {
                let (first, after) = (panel.frame.max(clip.in_point), shot.panel_end(panel.frame).min(clip.out_point));
                (first < after).then_some((at + 1, first, after))
            };
            panels.iter().enumerate().filter_map(panel).collect()
        } else {
            vec![(1, clip.in_point, clip.out_point.max(clip.in_point + 1))]
        };
        for (panel, first, after) in stretches {
            let Some(mut layout) = lay(project, shot, panel, (first, after), options) else { continue };
            let stem = named(&options.pattern, [&shot.name, &format!("{panel:02}"), &shot.scene, &shot.sequence, &board.name, name]);
            let numbered = (1..).map(|count| if count == 1 { stem.clone() } else { format!("{stem}_{count}") });
            let stem = numbered.into_iter().find(|stem| !taken.contains(&stem.to_lowercase())).unwrap_or(stem);
            taken.insert(stem.to_lowercase());
            layout.file = format!("{stem}.{}", options.format.extension());
            made.push(layout);
        }
    }
    made
}

/// What a layout is painted from: its shot's boards seen by the camera at home, the part it is
/// of, and how many pixels a scene unit is, at `less` of its size. The shot has to be loaded.
fn at_home(project: &Project, layout: &Layout, less: f64) -> Result<(Shot, View, f64), ExportError> {
    let shot = project.shot(layout.shot).ok_or_else(|| ExportError::Invalid(format!("no shot {}", layout.shot.0)))?;
    if !shot.loaded {
        return Err(ExportError::Invalid(format!("the drawings of `{}` are not loaded: load the shot first", shot.name)));
    }
    let mut shot = shot.only(Work::Boards);
    (shot.camera.parent, shot.camera.zoom, shot.camera.animation) = (None, 1.0, Default::default());
    let scale = layout.scale * less;
    let [width, height] = layout.size.map(|side| (f64::from(side) * less).round().max(1.0) as u32);
    let settings = &project.settings;
    let from_frame = Affine::scale(scale).mul(&Affine::translate(-layout.low[0], -layout.low[1]));
    Ok((shot, View { width, height, from_frame, frame: [f64::from(settings.width), f64::from(settings.height)] }, scale))
}

/// The camera's frames as they are drawn on a layout at `scale` pixels a scene unit.
pub(crate) fn framed(layout: &Layout, scale: f64) -> Vec<crate::burn::Framed> {
    let on = |[x, y]: [f64; 2]| [(x - layout.low[0]) * scale, (y - layout.low[1]) * scale];
    let count = layout.cameras.len();
    let one = |(at, camera): (usize, &CameraFrame)| crate::burn::Framed {
        corners: camera.corners.map(on),
        label: label(at, &camera.on),
        // The first green, the last red, those between blue; and one alone red.
        colour: match at {
            _ if at + 1 == count => [214, 40, 40],
            0 => [24, 140, 70],
            _ => [30, 96, 210],
        },
    };
    layout.cameras.iter().enumerate().map(one).collect()
}

/// How wide the lines of the camera's frames are on a picture of `size`, and how tall their
/// labels: by its size, so that they are read as well on a large one as on a small.
pub(crate) fn labels_and_lines(size: [u32; 2]) -> (f64, f64) {
    let longer = f64::from(size[0].max(size[1]));
    ((longer / 520.0).max(1.0), longer / 50.0)
}

/// A layout's picture as it is composited, colour times alpha in the project's space: its size
/// and its pixels. With `longest`, a smaller one whose longer side is no more than that many.
/// The shot has to be loaded.
pub fn layout_picture(project: &Project, layout: &Layout, options: &LayoutOptions, longest: Option<u32>) -> Result<([u32; 2], Vec<[f32; 4]>), ExportError> {
    let less = longest.map_or(1.0, |longest| (f64::from(longest) / f64::from(layout.size[0].max(layout.size[1]))).min(1.0));
    let (shot, view, scale) = at_home(project, layout, less)?;
    Ok(([view.width, view.height], painted(project, layout, options, &shot, &view, scale)))
}

fn painted(project: &Project, layout: &Layout, options: &LayoutOptions, shot: &Shot, view: &View, scale: f64) -> Vec<[f32; 4]> {
    let space = project.settings.working_space;
    let mut picture = iskra_render::composite(shot, &project.palette, space, layout.frame, view);
    if options.frames {
        let (line, px) = labels_and_lines([view.width, view.height]);
        crate::burn::draw_frames(&mut picture, (view.width, view.height), space, &framed(layout, scale), None, line, px);
    }
    picture
}

/// Make a layout, and write it to the file at `path`.
fn write_layout(project: &Project, layout: &Layout, options: &LayoutOptions, path: &Path) -> Result<(), ExportError> {
    let failed = |why: String| ExportError::Io { path: path.to_path_buf(), why };
    let space = project.settings.working_space;
    let (shot, view, scale) = at_home(project, layout, 1.0)?;
    let picture = painted(project, layout, options, &shot, &view, scale);
    let settings = Settings { format: options.format.flat().unwrap_or(Format::Png), alpha: options.alpha, matte: [255; 3], ..Settings::default() }.fitted();
    if options.format.flat().is_none() {
        let flat = iskra_render::finish(view.width, view.height, &crate::on_matte(&picture, space, &settings), space).pixels;
        drop(picture);
        let bytes = crate::layout_psd::psd(project, layout, options, (&shot, &view, scale), flat)?;
        return std::fs::write(path, bytes).map_err(|why| failed(why.to_string()));
    }
    let pixels = crate::pixels(&picture, space, &settings);
    drop(picture);
    crate::write(path, view.width, view.height, pixels, &settings).map_err(failed)
}

/// What is written at a camera frame: a letter, and the frames of the shot it is on, from 1.
fn label(at: usize, on: &[u32]) -> String {
    let letter = u8::try_from(at).ok().filter(|at| *at < 26).map_or_else(|| (at + 1).to_string(), |at| char::from(b'A' + at).to_string());
    let on: Vec<String> = on.iter().map(|frame| (frame + 1).to_string()).collect();
    format!("{letter}  {}", on.join(", "))
}

/// Make `layouts` and write them into `folder`, which is made if it is not there, over files
/// of their names. `progress` is told how many are done of how many; while it returns false,
/// no further one is begun, and it ends as [`ExportError::Stopped`]. Gives the files.
pub fn export_layouts(
    project: &Project,
    layouts: &[Layout],
    options: &LayoutOptions,
    folder: &Path,
    progress: &(dyn Fn(usize, usize) -> bool + Sync),
) -> Result<Vec<PathBuf>, ExportError> {
    if layouts.is_empty() {
        return Err(ExportError::Invalid("there are no shots to make layouts of".to_string()));
    }
    std::fs::create_dir_all(folder).map_err(|why| ExportError::Io { path: folder.to_path_buf(), why: why.to_string() })?;
    let done = AtomicUsize::new(0);
    let one = |layout: &Layout| {
        if !progress(done.load(Ordering::Relaxed), layouts.len()) {
            return Err(ExportError::Stopped);
        }
        let path = folder.join(&layout.file);
        write_layout(project, layout, options, &path)?;
        progress(done.fetch_add(1, Ordering::Relaxed) + 1, layouts.len());
        Ok(path)
    };
    let pool = rayon::ThreadPoolBuilder::new().num_threads(AT_ONCE).build().map_err(|why| ExportError::Invalid(why.to_string()))?;
    pool.install(|| layouts.par_iter().map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_leaves_no_gap_for_what_is_empty() {
        let parts = ["Shot_01", "02", "", "SQ010", "Board", "Film"];
        assert_eq!(named("{project}_{sequence}_{scene}_{shot}_p{panel}", parts), "Film_SQ010_Shot_01_p02");
        assert_eq!([named("{scene}", parts), named(" layout ", parts)], ["Layout", "layout"]);
    }

    #[test]
    fn camera_frames_are_lettered_with_the_frames_they_are_on() {
        assert_eq!([label(0, &[0]), label(1, &[24, 53]), label(26, &[7])], ["A  1", "B  25, 54", "27  8"]);
    }
}
