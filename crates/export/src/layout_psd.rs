//! A layout as a Photoshop file, with its boards on layers of their own: a background is
//! painted under or over the sketch of it with the characters put away. From the bottom up:
//! the paper; the boards in the order they are drawn, those of one thing (a character, by its
//! group or peg) in a group of its name; and the camera's frames, one to a layer.
//!
//! The layers are pixels. What goes through an effect together is one layer, as the effect
//! makes it, laid on by its blend mode.

use iskra_eval::Card;
use iskra_model::{LayerId, Project, Shot};
use iskra_render::View;
use photocraft_psd::{BlendMode, GroupSpec, LayerSpec, PixelData, PsdBuilder};

use crate::layout::{Layout, LayoutOptions, framed, labels_and_lines};
use crate::{ExportError, visible};

/// The boards a card is of, in the order they are drawn in.
fn boards_of(card: &Card) -> Vec<LayerId> {
    match card {
        Card::Layer(placed) => vec![placed.layer],
        Card::Through { inside, .. } | Card::Flat { inside, .. } => inside.iter().flat_map(boards_of).collect(),
    }
}

/// How a card is laid on what is under it.
fn blend_of(shot: &Shot, card: &Card, frame: u32) -> BlendMode {
    let Card::Through { effect, .. } = card else { return BlendMode::Normal };
    match iskra_render::blend_mode(shot, *effect, frame).as_str() {
        "Add" => BlendMode::LinearDodge,
        "Screen" => BlendMode::Screen,
        "Multiply" => BlendMode::Multiply,
        "Subtract" => BlendMode::Subtract,
        _ => BlendMode::Normal,
    }
}

/// `pixels`, a picture `width` wide of straight colour, as a layer that is no larger than what
/// is painted of it. `None` where nothing is.
fn layer(name: &str, width: usize, pixels: &[[u8; 4]]) -> Option<LayerSpec> {
    let painted = |row: &[[u8; 4]]| row.iter().any(|pixel| pixel[3] > 0);
    let top = pixels.chunks(width).position(painted)?;
    let bottom = pixels.chunks(width).rposition(painted)? + 1;
    let (mut left, mut right) = (width, 0);
    for row in pixels.chunks(width).take(bottom).skip(top) {
        left = row.iter().position(|pixel| pixel[3] > 0).map_or(left, |at| at.min(left));
        right = row.iter().rposition(|pixel| pixel[3] > 0).map_or(right, |at| (at + 1).max(right));
    }
    let kept: Vec<u8> = pixels.chunks(width).take(bottom).skip(top).flat_map(|row| row[left..right].as_flattened()).copied().collect();
    Some(LayerSpec::new(name, left as i32, top as i32, (right - left) as u32, (bottom - top) as u32, PixelData::Rgba8(kept)))
}

/// The file's bytes: `flat` is the whole picture, straight colour, which the file holds beside
/// its layers for programs that show no layers. `at_home`, `view` and `scale` are what it was
/// made of and with.
pub(crate) fn psd(
    project: &Project,
    layout: &Layout,
    options: &LayoutOptions,
    (at_home, view, scale): (&Shot, &View, f64),
    flat: Vec<[u8; 4]>,
) -> Result<Vec<u8>, ExportError> {
    let wrong = |why: photocraft_psd::PsdError| ExportError::Invalid(format!("{}: {why}", layout.file));
    let (width, space) = (view.width as usize, project.settings.working_space);
    let mut file = PsdBuilder::new(view.width, view.height);
    let paper = PixelData::Rgba8(vec![255; flat.len() * 4]);
    file.push_layer(LayerSpec { visible: !options.alpha, ..LayerSpec::new("Paper", 0, 0, view.width, view.height, paper) });
    // The group that is open: boards of one thing with another's between them are two groups.
    let mut open: Option<String> = None;
    for card in &iskra_eval::evaluate(at_home, layout.frame).cards {
        let boards = boards_of(card);
        let Some(first) = boards.first() else { continue };
        let names: Vec<&str> = boards.iter().filter_map(|board| at_home.layer(*board)).map(|board| board.name.as_str()).collect();
        let picture = iskra_render::card(at_home, &project.palette, space, layout.frame, view, card);
        let Some(mut made) = layer(&names.join(", "), width, &picture.pixels) else { continue };
        made.blend_mode = blend_of(at_home, card, layout.frame);
        // Of one thing alone, and named otherwise than its board: `Huhu` with `head` in it.
        let thing = visible::group_of(at_home, *first).filter(|thing| boards.iter().all(|board| visible::group_of(at_home, *board).as_ref() == Some(thing)));
        let thing = thing.filter(|thing| names != [thing.as_str()]);
        if open != thing {
            if open.is_some() {
                file.end_group().map_err(wrong)?;
            }
            if let Some(thing) = &thing {
                file.begin_group(GroupSpec::new(thing));
            }
            open = thing;
        }
        file.push_layer(made);
    }
    if open.is_some() {
        file.end_group().map_err(wrong)?;
    }
    if options.frames {
        let frames = framed(layout, scale);
        let (line, px) = labels_and_lines([view.width, view.height]);
        file.begin_group(GroupSpec::new("Camera"));
        // The last on top, as where two cross on the whole picture.
        for at in 0..frames.len() {
            let mut picture = vec![[0.0; 4]; flat.len()];
            crate::burn::draw_frames(&mut picture, (view.width, view.height), space, &frames, Some(at), line, px);
            let picture = iskra_render::finish(view.width, view.height, &picture, space);
            if let Some(made) = layer(&frames[at].label, width, &picture.pixels) {
                file.push_layer(made);
            }
        }
        file.end_group().map_err(wrong)?;
    }
    file.composite(PixelData::Rgba8(flat.into_iter().flatten().collect()));
    file.to_bytes().map_err(wrong)
}
