//! The atlas of a character (ISKRA-RUNTIME §7, phase 1 step d): each drawing of its skins
//! flattened in the rig shot's styles, trimmed, packed onto pages, and placed in its bone;
//! and the package made of it all.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iskra_game_format::{Animation, Atlas, Attachment, Package, Page, Region, Skin, Timeline};
use iskra_model::{Drawing, DrawingId, Project, Shot};

use crate::cut::{Matte, Pair, bake, variant, variants};
use crate::pack::{PackOptions, Picture, pack};
use crate::{Problem, Rig};

/// How the drawings are made pictures, beside how the pictures are packed.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AtlasOptions {
    pub pack: PackOptions,
    /// 1 is the drawings at their density; 0.5 an atlas of half the size.
    pub scale: f64,
    /// Trim what is no more opaque than `threshold` from the edges.
    pub strip: bool,
    /// 0 trims only what is fully clear.
    pub threshold: u8,
    /// How the character's cutters reach the game (ISKRA-RUNTIME §3.4).
    pub cuts: Cuts,
    /// How fine the runtime's grids over bent drawings are (the package's `MESH`): at most
    /// this many cells along a drawing's longer side, of at least `grid_cell` pixels.
    pub grid: u32,
    pub grid_cell: u32,
}

/// The Iskra runtime's grid, where a package does not say: 24 cells at most, of 4 pixels
/// at least.
pub const GRID: (u32, u32) = (24, 4);

impl Default for AtlasOptions {
    fn default() -> Self {
        AtlasOptions { pack: PackOptions::default(), scale: 1.0, strip: true, threshold: 0, cuts: Cuts::default(), grid: GRID.0, grid_cell: GRID.1 }
    }
}

/// How a character's cutters are exported (ISKRA-RUNTIME §3.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cuts {
    /// Baked into the drawings they cut, each animation's from its first frame (§3.4 a): the
    /// runtime needs nothing, and a cut that moves after does not follow. For a runtime that
    /// cannot mask.
    Bake,
    /// As the package's cutters (`CLIP`, §3.4 b), which the runtime masks by: a cut that moves
    /// follows, bent by curves and chains, posed by IK. The Iskra runtime masks by them
    /// (HUHU.world 84d9f3f).
    #[default]
    Clip,
}

/// The pages and where each drawing is on them.
#[derive(Clone, Debug, PartialEq)]
pub struct Packed {
    pub atlas: Atlas,
    /// The pictures of `atlas.pages`, in their order.
    pub pages: Vec<Picture>,
    /// Each drawing with something painted on it. One with nothing has no place: it shows as
    /// nothing.
    pub placed: HashMap<DrawingId, Placement>,
    /// The drawings baked again for an animation that cuts them otherwise than the rig shot
    /// (ISKRA-RUNTIME §3.4), by the drawing and the animation's name.
    pub baked: HashMap<(DrawingId, String), Placement>,
}

/// A drawing on the atlas, and where it lies in its slot's bone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub region: u32,
    /// Its top left corner and its size, in the bone's units.
    pub position: [f32; 2],
    pub size: [f32; 2],
}

/// The file of the `index`th page of a package called `name`: `huhu.png`, `huhu_2.png`.
pub fn page_file(name: &str, index: usize) -> String {
    match index {
        0 => format!("{name}.png"),
        _ => format!("{name}_{}.png", index + 1),
    }
}

/// The atlas of the drawings of `rig`, made from `shot`, the rig shot, for a package called
/// `name`.
pub fn atlas(project: &Project, shot: &Shot, rig: &Rig, name: &str, options: &AtlasOptions) -> Result<Packed, Vec<Problem>> {
    let palette = project.palette.styled(&shot.styles);
    let space = project.settings.working_space;
    let scale = options.scale.clamp(1.0 / 64.0, 1.0);

    // Every drawing of every skin once, with its layer, as its picture and its place.
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    let mut pictures = Vec::new();
    let mut places = Vec::new();
    for skin in &rig.skins {
        for entry in skin.drawings.iter().filter(|entry| seen.insert(entry.drawing)) {
            let Some(layer) = shot.layer(rig.layers[entry.slot as usize]) else { continue };
            let Some(pool) = layer.drawing(entry.drawing) else { continue };
            let drawing = shown(&pool.drawing, &rig.art_off[entry.slot as usize]);
            let bounds = drawing.bounds();
            if bounds.is_empty() {
                continue;
            }
            let painted = Picture { width: bounds.width(), height: bounds.height(), pixels: palette.paint(&drawing, bounds, space) };
            // The drawing as the rig's cutters cut it (ISKRA-RUNTIME §3.4), and again for each
            // animation that has its own bake of it.
            let variants = std::iter::once(None).chain(variants(&rig.cuts, layer.id).into_iter().map(Some));
            for variant in variants {
                let mut painted = painted.clone();
                for cut in rig.cuts.iter().filter(|cut| cut.cut.contains(&layer.id)) {
                    let pairs = variant.map_or(&cut.pairs[..], |shot| cut.pairs_for(shot));
                    let mattes: Vec<Matte> =
                        pairs.iter().filter(|pair| pair.cut == layer.name).filter_map(|pair| matte(shot, layer, pair, &palette, space)).collect();
                    bake(&mut painted.pixels, bounds, &mattes, cut.inverted);
                }
                let kept = if options.strip { painted.opaque_bounds(options.threshold) } else { Some([0, 0, painted.width, painted.height]) };
                let Some(kept @ [left, top, width, height]) = kept else { continue };
                pictures.push(painted.cropped(kept).scaled(scale));
                let density = layer.density as f32;
                let corner = [(bounds.x0 + left as i32) as f32 / density, (bounds.y0 + top as i32) as f32 / density];
                places.push((corner, [width as f32 / density, height as f32 / density]));
                ids.push((entry.drawing, variant.map(str::to_owned), layer.name.clone(), pool.name.clone(), layer.id));
            }
        }
    }

    let (pages, spots) = pack(&pictures, &options.pack).map_err(|index| {
        let (_, _, layer, drawing, id) = &ids[index];
        let (picture, [w, h]) = (&pictures[index], options.pack.max_size);
        let message = format!("{layer}'s drawing {drawing} is {} by {} pixels, larger than a page of {w} by {h}", picture.width, picture.height);
        vec![Problem::error(shot.id, Some(id.0), message)]
    })?;

    // A region a spot: pictures alike share theirs.
    let mut regions = Vec::new();
    let mut region_of = HashMap::new();
    let (mut placed, mut baked) = (HashMap::new(), HashMap::new());
    for (index, spot) in spots.iter().enumerate() {
        let region = *region_of.entry((spot.page, spot.x, spot.y)).or_insert_with(|| {
            let picture = &pictures[index];
            regions.push(Region { page: spot.page, x: spot.x, y: spot.y, width: picture.width, height: picture.height, rotated: spot.rotated });
            regions.len() as u32 - 1
        });
        let (position, size) = places[index];
        let placement = Placement { region, position, size };
        match &ids[index].1 {
            None => placed.insert(ids[index].0, placement),
            Some(shot) => baked.insert((ids[index].0, shot.clone()), placement),
        };
    }
    let pack = &options.pack;
    let pages_info = pages
        .iter()
        .enumerate()
        .map(|(index, page)| Page {
            file: page_file(name, index),
            width: page.width,
            height: page.height,
            premultiplied: pack.premultiplied,
            linear: pack.linear,
            mipmaps: pack.mipmaps,
        })
        .collect();
    Ok(Packed { atlas: Atlas { pages: pages_info, regions }, pages, placed, baked })
}

/// The drawing without the art layers `off`.
fn shown(drawing: &Arc<Drawing>, off: &[iskra_model::ArtLayerKind]) -> Arc<Drawing> {
    if off.is_empty() {
        return drawing.clone();
    }
    let art_layers = drawing.art_layers.iter().filter(|art| !off.contains(&art.kind)).cloned().collect();
    Arc::new(Drawing { art_layers, texts: Vec::new(), placements: drawing.placements.clone() })
}

/// The matte of `pair` for `layer`'s drawings: the drawing of the rig shot's matte layer that
/// the pair has it show, painted.
fn matte(shot: &Shot, layer: &iskra_model::Layer, pair: &Pair, palette: &iskra_model::Palette, space: iskra_model::WorkingSpace) -> Option<Matte> {
    let matte = shot.layers.iter().find(|matte| matte.name == pair.matte)?;
    let drawing = pair.drawing.as_ref().and_then(|name| matte.drawings.iter().find(|pool| pool.name == *name)).map(|pool| shown(&pool.drawing, &matte.art_off));
    let (rect, pixels) = match drawing {
        Some(drawing) => {
            let rect = drawing.bounds();
            (rect, palette.paint(&drawing, rect, space))
        }
        // Nothing shown is a matte of nothing.
        None => (iskra_model::Rect::new(0, 0, 0, 0), Vec::new()),
    };
    Some(Matte::new(layer, matte, &pair.relation, rect, &pixels))
}

/// The package of a character: its rig, its animations and its atlas. A drawing with nothing
/// painted has no attachment, and where it would be shown nothing is.
pub fn package(project: &Project, rig: &Rig, animations: Vec<Animation>, packed: &Packed) -> Package {
    let rate = project.settings.frame_rate;
    let skins: Vec<Skin> = rig
        .skins
        .iter()
        .map(|skin| Skin {
            name: skin.name.clone(),
            attachments: skin
                .drawings
                .iter()
                .flat_map(|entry| {
                    // The drawing, then each bake of it for an animation of its own.
                    let own = packed.placed.get(&entry.drawing).map(|placement| (entry.name.clone(), placement));
                    let shots = variants(&rig.cuts, rig.layers[entry.slot as usize]);
                    let baked = shots.into_iter().filter_map(|shot| Some((variant(&entry.name, shot), packed.baked.get(&(entry.drawing, shot.to_owned()))?)));
                    own.into_iter()
                        .chain(baked)
                        .map(|(name, placement)| Attachment {
                            slot: entry.slot,
                            name,
                            region: placement.region,
                            position: placement.position,
                            size: placement.size,
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        })
        .collect();
    let attached: HashSet<(u32, String)> = skins.first().map(|skin| skin.attachments.iter().map(|a| (a.slot, a.name.clone())).collect()).unwrap_or_default();
    let kept = |slot: u32, name: &Option<String>| name.clone().filter(|name| attached.contains(&(slot, name.clone())));

    let mut slots = rig.slots.clone();
    for (index, slot) in slots.iter_mut().enumerate() {
        slot.attachment = kept(index as u32, &slot.attachment);
    }
    // The slots with drawings baked for an animation of their own: each animation shows the
    // drawings its own is, those of the rig shot's where it has none, from its start, so that
    // one that follows another changes them back.
    let cut_slots: Vec<(u32, Vec<&str>)> =
        rig.layers.iter().enumerate().map(|(slot, layer)| (slot as u32, variants(&rig.cuts, *layer))).filter(|(_, shots)| !shots.is_empty()).collect();
    let animations = animations
        .into_iter()
        .map(|mut animation| {
            for (slot, shots) in &cut_slots {
                let shown = |timeline: &Timeline| matches!(timeline, Timeline::Show { slot: of, .. } if of == slot);
                if !animation.timelines.iter().any(shown) {
                    let setup = rig.slots[*slot as usize].attachment.clone();
                    animation.timelines.push(Timeline::Show { slot: *slot, keys: vec![iskra_game_format::ShowKey { time: 0.0, attachment: setup }] });
                }
                if !shots.contains(&animation.name.as_str()) {
                    continue;
                }
                for timeline in &mut animation.timelines {
                    if let Timeline::Show { slot: of, keys } = timeline
                        && of == slot
                    {
                        for key in keys.iter_mut() {
                            key.attachment = key.attachment.take().map(|name| variant(&name, &animation.name));
                        }
                    }
                }
            }
            for timeline in &mut animation.timelines {
                if let Timeline::Show { slot, keys } = timeline {
                    for key in keys.iter_mut() {
                        key.attachment = kept(*slot, &key.attachment);
                    }
                    keys.dedup_by(|later, earlier| later.attachment == earlier.attachment);
                }
            }
            animation
        })
        .collect();
    let mut made = Package {
        frame_rate: (rate.num as f64 / rate.den as f64) as f32,
        flags: 0,
        bones: rig.bones.clone(),
        slots,
        skins,
        atlas: packed.atlas.clone(),
        animations,
        chains: rig.chains.chains.clone(),
        iks: rig.chains.iks.clone(),
        events: rig.events.clone(),
        curves: rig.chains.curves.clone(),
        clips: rig.clips.clone(),
        mattes: Vec::new(),
        mesh: None,
    };
    // The shapes of the cutters' mattes, to cut by geometry (ISKRA-RUNTIME §3.4 b).
    made.mattes = crate::matte::shapes(&made, &packed.pages);
    made
}

/// A page as a PNG file.
pub fn png(page: &Picture) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, page.width, page.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("writing to memory");
    writer.write_image_data(page.pixels.as_flattened()).expect("writing to memory");
    drop(writer);
    bytes
}

#[cfg(test)]
mod tests;
