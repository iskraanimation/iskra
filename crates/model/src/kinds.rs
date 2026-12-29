//! Bitmap and vector, wholly apart (the user's of 2026-12-28): bitmap art is plain colour and
//! vector art is shapes with swatches, and a layer holds one of the two. Projects from before
//! may have bitmap art whose pixels are linked to swatches, and layers with both kinds in them:
//! what makes those as layers are now.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use iskra_drawing::{ArtContent, ArtLayerKind, Drawing};
use serde::{Deserialize, Serialize};

use crate::{Composite, CompositeId, DrawingId, Layer, LayerId, Palette, Project, Shot, ShotId, Source, StyleId, WorkingSpace, unique_name};

/// What becomes of a layer that has both bitmap and vector art.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MixedArt {
    /// Its vector art becomes bitmap, as it is drawn.
    Flatten,
    /// Each kind goes on a layer of its own, stacked as they were.
    Split,
    /// It is left as it is.
    Keep,
}

/// What [`Project::part_art`] did: how many layers of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parted {
    /// Whose swatch-linked pixels were made plain colour.
    pub plain: usize,
    pub flattened: usize,
    pub split: usize,
    pub kept: usize,
}

/// Drawings changed already, with what each became, by where the one it was lies in memory:
/// drawings that several cells or shots share stay shared. The old ones are held, so that no
/// other comes to lie where one did.
type Made<K> = HashMap<(*const Drawing, K), (Arc<Drawing>, Arc<Drawing>)>;

/// What a split layer became: the new layers, and the new id of each drawing in each of them.
struct Split {
    layers: Vec<(LayerId, HashMap<DrawingId, DrawingId>)>,
    stack: Option<CompositeId>,
}

fn is_linked(content: &ArtContent) -> bool {
    matches!(content, ArtContent::Indexed(_))
}

impl Layer {
    /// Its drawings, those in skins with them.
    fn every_drawing(&self) -> impl Iterator<Item = &Arc<Drawing>> {
        self.drawings.iter().chain(self.variants.iter().map(|variant| &variant.drawing)).map(|entry| &entry.drawing)
    }

    fn change_drawings(&mut self, mut change: impl FnMut(&Arc<Drawing>) -> Arc<Drawing>) {
        for entry in self.drawings.iter_mut().chain(self.variants.iter_mut().map(|variant| &mut variant.drawing)) {
            entry.drawing = change(&entry.drawing);
        }
    }

    /// Whether it is as layers were before bitmap and vector went apart, as far as its
    /// structure says, which is known without its pixels.
    fn is_of_old(&self) -> bool {
        let plain = |kind: &ArtLayerKind| self.vector.contains(kind) || self.free_colour.contains(kind);
        self.is_mixed()
            || (self.media.is_none() && !ArtLayerKind::ALL.iter().all(plain))
            || self
                .every_drawing()
                .flat_map(|drawing| &drawing.art_layers)
                .any(|art| is_linked(&art.content) || art.content.is_vector() == self.vector.is_empty())
    }

    /// Its art from the bottom up, in runs of one kind: whether each is vector, and the art
    /// layers in it. Empty art is of no kind. A bitmap or a vector layer has one at most.
    fn runs(&self) -> Vec<(bool, Vec<ArtLayerKind>)> {
        let mut runs: Vec<(bool, Vec<ArtLayerKind>)> = Vec::new();
        for kind in ArtLayerKind::ALL {
            let has = |vector: bool| {
                let art = |drawing: &Arc<Drawing>| drawing.layer(kind).is_some_and(|art| art.content.is_vector() == vector && !art.content.is_empty());
                self.every_drawing().any(art)
            };
            // Where some drawings have it so and some the other way, the run that is there goes on.
            let first = runs.last().is_some_and(|(vector, _)| *vector);
            for vector in [first, !first].into_iter().filter(|vector| has(*vector)) {
                match runs.last_mut() {
                    Some((of, kinds)) if *of == vector => kinds.push(kind),
                    _ => runs.push((vector, vec![kind])),
                }
            }
        }
        runs
    }

    /// Make it a layer of one kind, with the art of that kind in `kinds` alone.
    fn keep_only(&mut self, vector: bool, kinds: &[ArtLayerKind], run: usize, made: &mut Made<usize>) {
        (self.vector, self.free_colour) = if vector { (ArtLayerKind::ALL.to_vec(), Vec::new()) } else { (Vec::new(), ArtLayerKind::ALL.to_vec()) };
        let blank = Drawing::blank(&self.vector);
        self.change_drawings(|drawing| {
            let make = || {
                let mut out = Drawing::clone(drawing);
                for art in &mut out.art_layers {
                    if (art.content.is_vector() != vector || !kinds.contains(&art.kind))
                        && let Some(empty) = blank.layer(art.kind)
                    {
                        art.content = empty.content.clone();
                    }
                }
                out.placements.retain(|placement| vector && kinds.contains(&placement.art));
                (drawing.clone(), Arc::new(out))
            };
            made.entry((Arc::as_ptr(drawing), run)).or_insert_with(make).1.clone()
        });
    }

    /// Make its swatch-linked pixels plain colour, as `palette` shows them; and with `vector`
    /// its vector art too, which makes it a bitmap layer.
    fn make_plain(&mut self, palette: &Palette, space: WorkingSpace, vector: bool, made: &mut Made<bool>) {
        if vector {
            self.vector.clear();
        }
        self.free_colour = ArtLayerKind::ALL.into_iter().filter(|kind| !self.vector.contains(kind)).collect();
        let changes = |content: &ArtContent| is_linked(content) || (vector && content.is_vector());
        self.change_drawings(|drawing| {
            if !drawing.art_layers.iter().any(|art| changes(&art.content)) {
                return drawing.clone();
            }
            let make = || {
                let mut out = Drawing::clone(drawing);
                for art in out.art_layers.iter_mut().filter(|art| changes(&art.content)) {
                    let alone = Drawing { art_layers: vec![art.clone()], texts: Vec::new(), placements: drawing.placements.clone() };
                    let bounds = alone.bounds();
                    art.content = ArtContent::of_rgba8(bounds, &palette.paint(&alone, bounds, space));
                    out.placements.retain(|placement| placement.art != art.kind);
                }
                (drawing.clone(), Arc::new(out))
            };
            made.entry((Arc::as_ptr(drawing), vector)).or_insert_with(make).1.clone()
        });
    }
}

impl Shot {
    /// Make every art layer of swatch-linked pixels plain colour, as `palette` shows it, its
    /// gradients and pictures painted in. Vector art stays, and drawings with nothing to change
    /// stay shared.
    pub(crate) fn make_bitmap_plain(&mut self, palette: &Palette, space: WorkingSpace) {
        self.make_plain(palette, space, &mut Made::new());
    }

    /// The same, sharing with the shots that `made` is of. Returns how many layers changed.
    fn make_plain(&mut self, palette: &Palette, space: WorkingSpace, made: &mut Made<bool>) -> usize {
        let mut count = 0;
        for layer in &mut self.layers {
            let linked = layer.every_drawing().flat_map(|drawing| &drawing.art_layers).any(|art| is_linked(&art.content));
            let plain = ArtLayerKind::ALL.iter().all(|kind| layer.vector.contains(kind) != layer.free_colour.contains(kind));
            if linked || !plain {
                Arc::make_mut(layer).make_plain(palette, space, false, made);
                count += 1;
            }
        }
        count
    }

    /// Part the layer `id` into one for each run of its art of one kind, stacked as they were
    /// in it, wherever it is wired. The one with the line art stays the layer it was. `None`
    /// where it is of one kind.
    fn split(&mut self, id: LayerId, new_id: &mut impl FnMut() -> u64, made: &mut Made<usize>) -> Option<Split> {
        let place = self.layers.iter().position(|layer| layer.id == id)?;
        let runs = self.layers[place].runs();
        if runs.len() < 2 {
            let (vector, _) = runs.first().cloned().unwrap_or((self.layers[place].vector.contains(&ArtLayerKind::LineArt), Vec::new()));
            Arc::make_mut(&mut self.layers[place]).keep_only(vector, &ArtLayerKind::ALL, usize::from(vector) + ArtLayerKind::ALL.len(), made);
            return None;
        }
        let stays = runs.iter().position(|(_, kinds)| kinds.contains(&ArtLayerKind::LineArt)).unwrap_or(0);
        let of = self.layers[place].clone();
        let (mut stack, mut layers, mut owners) = (Vec::new(), Vec::new(), HashMap::new());
        for (run, (vector, kinds)) in runs.iter().enumerate() {
            let mut layer = Layer::clone(&of);
            if run != stays {
                layer.id = LayerId(new_id());
                let name = format!("{} {}", of.name, if *vector { "Vector" } else { "Bitmap" });
                layer.name = unique_name(&name, self.node_names());
            }
            layer.keep_only(*vector, kinds, run, made);
            kinds.iter().for_each(|kind| _ = owners.entry(*kind).or_insert(layer.id));
            stack.insert(0, Source::Layer(layer.id));
            if run == stays {
                self.layers[place] = Arc::new(layer);
                continue;
            }
            let renamed = layer.renumber_drawings(&mut *new_id);
            layers.push((layer.id, renamed));
            self.layers.push(Arc::new(layer));
        }
        // In the list, beside the layer it was: it was put last for its name to be taken.
        let new = self.layers.split_off(self.layers.len() - layers.len());
        self.layers.splice(place + 1..place + 1, new);
        let flat = Source::Layer(id);
        for composite in self.composites.iter_mut().filter(|composite| composite.inputs.iter().any(|input| input.layer() == Some(id))) {
            let composite = Arc::make_mut(composite);
            let mut stacked = stack.clone();
            if composite.right_first {
                stacked.reverse();
            }
            composite.inputs = composite.inputs.iter().flat_map(|input| if *input == flat { stacked.clone() } else { vec![*input] }).collect();
        }
        // One art layer alone comes from the layer that has it now.
        for (kind, owner) in owners.iter().filter(|(_, owner)| **owner != id) {
            self.rewire(Source::Art(id, *kind), Some(Source::Art(*owner, *kind)));
        }
        // What takes one picture gets a composite of them.
        let alone = self.effects.iter().any(|effect| effect.inputs.values().any(|input| *input == flat))
            || self.display == Some(flat)
            || self.displays.iter().any(|display| display.shows == Some(flat));
        let composite = alone.then(|| CompositeId(new_id()));
        if let Some(composite) = composite {
            for effect in self.effects.iter_mut().filter(|effect| effect.inputs.values().any(|input| *input == flat)) {
                Arc::make_mut(effect).inputs.values_mut().filter(|input| **input == flat).for_each(|input| *input = Source::Composite(composite));
            }
            let shows = self.displays.iter_mut().map(|display| &mut display.shows).chain([&mut self.display]);
            shows.filter(|shows| **shows == Some(flat)).for_each(|shows| *shows = Some(Source::Composite(composite)));
            let name = unique_name(&format!("{} Stack", of.name), self.node_names());
            self.composites.push(Arc::new(Composite::new(composite, &name, stack)));
        }
        // With it in its group, and beside it in the node view.
        let nodes: Vec<u64> = layers.iter().map(|(layer, _)| layer.0).chain(composite.map(|composite| composite.0)).collect();
        for group in self.groups.iter_mut().filter(|group| group.members.contains(&id.0)) {
            Arc::make_mut(group).members.extend(nodes.iter().copied());
        }
        // Its row is hidden, locked and coloured as the layer's is, and what poses or switches
        // the layer does the same to it.
        for (layer, drawings) in &layers {
            for rows in [&mut self.hidden, &mut self.locked] {
                if rows.contains(&id.0) {
                    rows.insert(layer.0);
                }
            }
            if self.unlocked.contains(&id) {
                self.unlocked.insert(*layer);
            }
            if let Some(colour) = self.colours.get(&id.0).copied() {
                self.colours.insert(layer.0, colour);
            }
            for control in &mut self.controls {
                Arc::make_mut(control).also_set(id, *layer, drawings);
            }
        }
        if let Some([x, y]) = self.places.get(&id.0).copied() {
            for (at, node) in nodes.iter().enumerate() {
                self.places.insert(*node, [x + 40.0 * (at + 1) as f64, y + 40.0 * (at + 1) as f64]);
            }
        }
        Some(Split { layers, stack: composite })
    }
}

impl Project {
    /// Whether any layer is as layers were before bitmap and vector went apart: with pixels
    /// linked to swatches, or with both kinds. Known without loading a shot.
    pub fn has_old_art(&self) -> bool {
        self.shots.iter().flat_map(|shot| &shot.layers).any(|layer| layer.is_of_old())
    }

    /// The layers that have both bitmap and vector art drawn in them, with their shots. The
    /// shots are to be loaded: one that is not is taken to have nothing drawn.
    pub fn mixed_layers(&self) -> Vec<(ShotId, LayerId)> {
        let of = |shot: &Arc<Shot>| shot.layers.iter().filter(|layer| layer.runs().len() > 1).map(|layer| (shot.id, layer.id)).collect::<Vec<_>>();
        self.shots.iter().flat_map(of).collect()
    }

    /// Make every bitmap layer plain colour, looking as it does, and of every layer with both
    /// kinds of art what `mixed` says. Every shot is to be loaded. Drawings that shots share
    /// stay shared, and a character's shots stay linked to its rig.
    pub fn part_art(&mut self, mixed: MixedArt) -> Parted {
        let mut parted = Parted::default();
        let both = self.mixed_layers();
        let space = self.settings.working_space;
        let palette = self.palette.clone();
        let mut plain: HashMap<Vec<StyleId>, Made<bool>> = HashMap::new();
        let mut split: Made<usize> = HashMap::new();
        let mut splits: BTreeMap<(ShotId, LayerId), Split> = BTreeMap::new();
        for at in 0..self.shots.len() {
            let mut shot = self.shots[at].clone();
            if !shot.layers.iter().any(|layer| layer.is_of_old()) {
                continue;
            }
            let shown = palette.styled(&shot.styles);
            let made = plain.entry(shot.styles.clone()).or_default();
            let changed = Arc::make_mut(&mut shot);
            if mixed == MixedArt::Flatten {
                for layer in changed.layers.iter_mut().filter(|layer| both.contains(&(self.shots[at].id, layer.id))) {
                    Arc::make_mut(layer).make_plain(&shown, space, true, made);
                    parted.flattened += 1;
                }
            }
            parted.plain += changed.make_plain(&shown, space, made);
            // Those that only could have both kinds, and have one, become that.
            let of_old: Vec<LayerId> = changed.layers.iter().filter(|layer| layer.is_of_old()).map(|layer| layer.id).collect();
            for layer in of_old {
                if both.contains(&(changed.id, layer)) && mixed == MixedArt::Keep {
                    parted.kept += 1;
                    continue;
                }
                if let Some(done) = changed.split(layer, &mut || self.new_id(), &mut split) {
                    parted.split += 1;
                    splits.insert((changed.id, layer), done);
                }
            }
            self.shots[at] = shot;
        }
        self.link_splits(&splits);
        parted
    }

    /// Keep bitmap and vector apart in what changed since `was`: vector art that came onto a
    /// bitmap layer becomes the pixels it is drawn as, and swatch-linked pixels in a layer
    /// that was not here, from an older file, plain colour. Fails with the layer's name where
    /// pixels came onto a vector layer: they are not traced unasked.
    pub fn keep_art_apart(&mut self, was: &Project) -> Result<(), String> {
        let mut made: HashMap<Vec<StyleId>, Made<bool>> = HashMap::new();
        for at in 0..self.shots.len() {
            let shot = &self.shots[at];
            let old = was.shots.get(at).filter(|old| old.id == shot.id).or_else(|| was.shots.iter().find(|old| old.id == shot.id));
            if !shot.loaded || old.is_some_and(|old| Arc::ptr_eq(old, shot)) {
                continue;
            }
            // Which are to be changed, and whether their vector art too.
            let mut changes: Vec<(usize, bool)> = Vec::new();
            for (place, layer) in shot.layers.iter().enumerate() {
                let had =
                    old.and_then(|old| old.layers.get(place).filter(|old| old.id == layer.id).or_else(|| old.layers.iter().find(|old| old.id == layer.id)));
                if had.is_some_and(|had| Arc::ptr_eq(had, layer)) {
                    continue;
                }
                let has = |kind: fn(&ArtContent) -> bool| layer.every_drawing().flat_map(|drawing| &drawing.art_layers).any(|art| kind(&art.content));
                if layer.is_vector() && has(|content| !content.is_vector() && !content.is_empty()) {
                    return Err(layer.name.clone());
                }
                let vector = layer.vector.is_empty() && has(ArtContent::is_vector);
                if vector || (had.is_none() && has(is_linked)) {
                    changes.push((place, vector));
                }
            }
            if changes.is_empty() {
                continue;
            }
            let shown = self.palette.styled(&shot.styles);
            let shot = Arc::make_mut(&mut self.shots[at]);
            let made = made.entry(shot.styles.clone()).or_default();
            for (place, vector) in changes {
                Arc::make_mut(&mut shot.layers[place]).make_plain(&shown, self.settings.working_space, vector, made);
            }
        }
        Ok(())
    }

    /// Link what a character's rig layers were split into to what their likes in its
    /// animations were.
    fn link_splits(&mut self, splits: &BTreeMap<(ShotId, LayerId), Split>) {
        for character in &mut self.characters {
            let rig = character.rig;
            for linked in &mut character.animations {
                for ((_, layer), ours) in splits.iter().filter(|((shot, _), _)| *shot == rig) {
                    let Some(theirs) = linked.links.get(&layer.0).and_then(|there| splits.get(&(linked.shot, LayerId(*there)))) else { continue };
                    let mut links = Vec::new();
                    for ((our_layer, our_drawings), (their_layer, their_drawings)) in ours.layers.iter().zip(&theirs.layers) {
                        links.push((our_layer.0, their_layer.0));
                        for (old, new) in our_drawings {
                            if let Some(there) = linked.links.get(&old.0).and_then(|there| their_drawings.get(&DrawingId(*there))) {
                                links.push((new.0, there.0));
                            }
                        }
                    }
                    links.extend(ours.stack.zip(theirs.stack).map(|(ours, theirs)| (ours.0, theirs.0)));
                    linked.links.extend(links);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use iskra_drawing::{IndexedSurface, Rect, ShapeId, ShapeKind, SwatchId, VectorArt, VectorShape, VectorStroke, kurbo};

    use super::*;
    use crate::PoolDrawing;

    fn line(y: f64) -> ArtContent {
        let mut path = kurbo::BezPath::new();
        path.move_to((0.0, y));
        path.line_to((80.0, y));
        ArtContent::Vector(VectorArt::new(vec![VectorShape { id: ShapeId(1), swatch: SwatchId(1), kind: ShapeKind::Stroke(VectorStroke::even(path, 9.0)) }]))
    }

    fn block() -> ArtContent {
        let mut surface = IndexedSurface::new();
        surface.paint(Rect::new(10, 0, 60, 40), &[1.0; 2000], SwatchId(3));
        ArtContent::Indexed(surface)
    }

    /// The standard project, its layer with `art` on it as old projects had it: swatch-linked
    /// pixels, and which of its art layers are vector.
    fn old(art: Vec<(ArtLayerKind, ArtContent)>) -> Project {
        let mut project = Project::default();
        let id = DrawingId(project.new_id());
        let layer = Arc::make_mut(&mut Arc::make_mut(&mut project.shots[0]).layers[0]);
        layer.free_colour.clear();
        layer.vector = art.iter().filter(|(_, content)| content.is_vector()).map(|(kind, _)| *kind).collect();
        let mut drawing = Drawing::default();
        for art in drawing.art_layers.iter_mut().filter(|art| layer.vector.contains(&art.kind)) {
            art.content = ArtContent::Vector(VectorArt::default());
        }
        for (kind, content) in art {
            drawing.layer_mut(kind).unwrap().content = content;
        }
        layer.drawings = vec![PoolDrawing { id, name: "1".to_string(), drawing: Arc::new(drawing) }];
        layer.exposure.set(0, 12, Some(id));
        project
    }

    /// What the layers show on frame 0, stacked as the first composite has them.
    fn seen(project: &Project) -> Vec<[u8; 4]> {
        let (rect, shot) = (Rect::new(-10, -10, 100, 60), &project.shots[0]);
        let mut out = vec![[0u8; 4]; (rect.width() * rect.height()) as usize];
        for input in shot.composites[0].inputs.iter().rev() {
            let drawing = &shot.layer(input.layer().unwrap()).unwrap().drawing_at(0).unwrap().drawing;
            for (under, over) in out.iter_mut().zip(project.palette.paint(drawing, rect, project.settings.working_space)) {
                *under = laid(over, *under);
            }
        }
        out
    }

    fn laid(over: [u8; 4], under: [u8; 4]) -> [u8; 4] {
        let (a, b) = (f32::from(over[3]) / 255.0, f32::from(under[3]) / 255.0);
        let alpha = a + b * (1.0 - a);
        let mix = |at: usize| if alpha > 0.0 { (f32::from(over[at]) * a + f32::from(under[at]) * b * (1.0 - a)) / alpha } else { 0.0 };
        [mix(0).round() as u8, mix(1).round() as u8, mix(2).round() as u8, (alpha * 255.0).round() as u8]
    }

    fn alike(a: &[[u8; 4]], b: &[[u8; 4]]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a[3] == 0 && b[3] == 0) || a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 2))
    }

    #[test]
    fn swatch_linked_bitmap_becomes_plain_colour_that_looks_the_same() {
        let mut project = old(vec![(ArtLayerKind::ColourArt, block())]);
        let before = seen(&project);
        assert!(project.has_old_art() && project.mixed_layers().is_empty());
        assert_eq!(project.part_art(MixedArt::Keep), Parted { plain: 1, ..Default::default() });
        assert!(alike(&seen(&project), &before) && !project.has_old_art());
        let layer = &project.shots[0].layers[0];
        assert!(layer.free_colour == ArtLayerKind::ALL && layer.drawings[0].drawing.art_layers.iter().all(|art| art.content.is_rgba()));
        // It keeps its colour where the swatch gets another.
        Arc::make_mut(&mut project.palette).swatches.iter_mut().for_each(|swatch| swatch.color = [1, 2, 3, 255]);
        assert!(alike(&seen(&project), &before));
        assert_eq!(project.part_art(MixedArt::Split), Parted::default(), "nothing is left to do");
    }

    #[test]
    fn a_layer_that_only_could_hold_both_kinds_becomes_the_one_it_has() {
        for (kind, content, vector) in [(ArtLayerKind::LineArt, line(20.0), true), (ArtLayerKind::ColourArt, block(), false)] {
            let mut project = old(vec![(kind, content)]);
            Arc::make_mut(&mut Arc::make_mut(&mut project.shots[0]).layers[0]).vector = vec![ArtLayerKind::LineArt];
            let before = seen(&project);
            assert!(project.has_old_art() && project.mixed_layers().is_empty());
            project.part_art(MixedArt::Keep);
            let layer = &project.shots[0].layers[0];
            assert_eq!((layer.is_vector(), layer.is_mixed(), project.has_old_art()), (vector, false, false));
            assert!(alike(&seen(&project), &before));
        }
    }

    #[test]
    fn a_mixed_layer_is_flattened_split_or_kept() {
        let art = || vec![(ArtLayerKind::ColourArt, block()), (ArtLayerKind::LineArt, line(20.0))];
        let project = old(art());
        let (before, id) = (seen(&project), project.shots[0].layers[0].id);
        assert_eq!(project.mixed_layers(), [(project.shots[0].id, id)]);

        let mut flat = project.clone();
        assert_eq!(flat.part_art(MixedArt::Flatten).flattened, 1);
        assert_eq!((flat.shots[0].layers.len(), flat.has_old_art()), (1, false));
        assert!(!flat.shots[0].layers[0].is_vector() && alike(&seen(&flat), &before));

        let mut kept = project.clone();
        assert_eq!(kept.part_art(MixedArt::Keep).kept, 1);
        assert!(kept.shots[0].layers[0].is_mixed() && kept.has_old_art() && alike(&seen(&kept), &before));

        // Split, the lines stay on their layer, and the colour goes on one under it.
        let mut split = project.clone();
        assert_eq!(split.part_art(MixedArt::Split).split, 1);
        let shot = &split.shots[0];
        let [lines, colour] = [&shot.layers[0], &shot.layers[1]];
        assert_eq!((lines.id, lines.is_vector(), colour.is_vector(), split.has_old_art()), (id, true, false, false));
        assert_eq!(shot.composites[0].inputs, [Source::Layer(lines.id), Source::Layer(colour.id)]);
        assert_ne!(lines.drawings[0].id, colour.drawings[0].id);
        assert_eq!((colour.parent, colour.exposure.runs().len()), (lines.parent, lines.exposure.runs().len()));
        assert!(alike(&seen(&split), &before));
    }

    #[test]
    fn a_layer_split_off_is_posed_stepped_and_hidden_as_the_one_it_was_in() {
        use crate::{ControlShape, DrawingGroup, DrawingsOf, PoseControl, PoseControlId, Setting, Target};
        let mut project = old(vec![(ArtLayerKind::ColourArt, block()), (ArtLayerKind::LineArt, line(20.0))]);
        let (second, steps, poses) = (DrawingId(project.new_id()), PoseControlId(project.new_id()), PoseControlId(project.new_id()));
        let shot = Arc::make_mut(&mut project.shots[0]);
        let layer = Arc::make_mut(&mut shot.layers[0]);
        let (id, first) = (layer.id, layer.drawings[0].id);
        layer.drawings.push(PoolDrawing { id: second, name: "2".to_string(), ..layer.drawings[0].clone() });
        layer.groups.push(DrawingGroup { name: "mouths".into(), drawings: vec![first, second] });
        let slider = || ControlShape::Slider { stops: 2, across: false };
        let mut stepper = PoseControl::new(steps, "Mouth", slider());
        stepper.drawings = Some(DrawingsOf { layer: id, group: "mouths".into(), also: Vec::new() });
        let mut poser = PoseControl::new(poses, "Face", slider());
        let drawing = |drawing| Setting::Drawing { drawing: Some(drawing) };
        poser.hold(Target::Drawing(id), drawing(first));
        poser.poses =
            [first, second].iter().enumerate().map(|(at, of)| crate::Pose { at: [at as f64, 0.0], name: String::new(), values: vec![drawing(*of)] }).collect();
        shot.controls = vec![Arc::new(stepper), Arc::new(poser)];
        shot.hidden.insert(id.0);
        assert_eq!(project.part_art(MixedArt::Split).split, 1);
        let shot = &project.shots[0];
        assert!(shot.hidden.contains(&shot.layers[1].id.0));
        for control in [steps, poses] {
            for at in [1usize, 0] {
                let mut shot = Shot::clone(shot);
                shot.set_control(control, [at as f64, 0.0], 0, false);
                for layer in &shot.layers[..2] {
                    assert_eq!(layer.exposure.at(0), Some(layer.drawings[at].id), "{control:?} at {at} on {}", layer.name);
                }
            }
        }
    }

    #[test]
    fn art_of_one_kind_between_the_other_keeps_its_place_and_its_wires() {
        let mut project = old(vec![(ArtLayerKind::ColourArt, line(8.0)), (ArtLayerKind::LineArt, block()), (ArtLayerKind::Overart, line(30.0))]);
        let before = seen(&project);
        let id = project.shots[0].layers[0].id;
        // An effect takes the layer too, and another its overart alone.
        let (blur, tone) = (crate::EffectId(project.new_id()), crate::EffectId(project.new_id()));
        let shot = Arc::make_mut(&mut project.shots[0]);
        for (effect, takes) in [(blur, Source::Layer(id)), (tone, Source::Art(id, ArtLayerKind::Overart))] {
            let mut node = crate::Effect::new(effect, &format!("Blur {}", effect.0), crate::effect_kind("blur").unwrap());
            node.inputs.insert(crate::PICTURE.to_string(), takes);
            shot.effects.push(Arc::new(node));
        }
        assert_eq!(project.part_art(MixedArt::Split).split, 1);
        assert!(alike(&seen(&project), &before), "three layers, stacked as they were");
        let shot = &project.shots[0];
        let taken = |effect| shot.effects.iter().find(|node| node.id == effect).unwrap().inputs[crate::PICTURE];
        let Source::Composite(stack) = taken(blur) else { panic!("a composite of them") };
        assert_eq!(shot.composite(stack).unwrap().inputs, shot.composites[0].inputs);
        let Source::Art(of, ArtLayerKind::Overart) = taken(tone) else { panic!("the overart alone") };
        assert!(of != id && shot.layer(of).unwrap().is_vector());
    }
}
