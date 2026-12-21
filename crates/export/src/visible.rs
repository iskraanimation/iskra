//! The storyboard report: for each shot of a storyboard, on how many frames of its cut the
//! camera sees each of the main things drawn on its boards, as a table and as an Excel file.
//!
//! A main thing is what a board's outermost group is named for, inside the storyboard's own;
//! where it is in none, the outermost peg that carries it; and with no peg of a name of its
//! own, the board itself. Things of one name are one column, through all the shots.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use iskra_drawing::{ArtLayerKind, Drawing, Point, Rect};
use iskra_eval::Card;
use iskra_model::{Clip, LayerId, Project, Projection, Shot, ShotId, Source, StoryboardId, Work};
use iskra_render::View;
use rayon::prelude::*;

use crate::ExportError;

/// How wide the picture is that a thing is looked for in, in pixels: enough for a thin line to
/// be found on it.
const LOOKED_AT: f64 = 480.0;

/// What is fainter than this everywhere in the frame is not seen.
const FAINTEST: f32 = 0.02;

/// How many pixels of a drawing, across and down, are looked at as one.
const BLOCK: i32 = 4;

/// A drawing where it is seen on a frame: which it is, and where it lies.
struct Lying {
    drawing: DrawingKey,
    to_frame: Projection,
}

/// A drawing of one of the things, by its address, and its art layers that are off.
type DrawingKey = (usize, usize, Vec<ArtLayerKind>);

/// A drawing to look at: as it is shown, without its art layers that are off. The drawing its
/// key is the address of is held, for no other to get that address meanwhile.
struct Painted {
    key: DrawingKey,
    shown: Arc<Drawing>,
    bounds: Rect,
    _held: Arc<Drawing>,
}

/// How a thing is looked for on a frame.
enum Look {
    /// By where its drawings lie: they are as they were drawn.
    Lying(Vec<Lying>),
    /// By its picture: something bends it, or an effect changes it.
    Picture,
}

/// The middles of the blocks of a drawing that something is painted in.
fn painted_blocks(painted: &Painted, project: &Project, shot: &Shot) -> Vec<Point> {
    let (drawing, bounds) = (&*painted.shown, painted.bounds);
    let palette = project.palette.styled(&shot.styles);
    let areas = palette.areas_of(drawing);
    let wide = bounds.width() as usize;
    let mut blocks = Vec::new();
    // A few rows at a time, for a large drawing not to be held whole.
    for top in (bounds.y0..bounds.y1).step_by(BLOCK as usize * 32) {
        let band = Rect::new(bounds.x0, top, bounds.x1, (top + BLOCK * 32).min(bounds.y1));
        let pixels = palette.paint_in(drawing, band, &areas, project.settings.working_space);
        for (down, rows) in pixels.chunks(wide * BLOCK as usize).enumerate() {
            let painted = |across: usize| {
                rows.chunks(wide).any(|row| row[across..(across + BLOCK as usize).min(wide)].iter().any(|[.., alpha]| f32::from(*alpha) / 255.0 > FAINTEST))
            };
            blocks.extend((0..wide).step_by(BLOCK as usize).filter(|across| painted(*across)).map(|across| {
                let half = f64::from(BLOCK) / 2.0;
                Point::new(f64::from(bounds.x0) + across as f64 + half, f64::from(top) + (down as f64) * f64::from(BLOCK) + half)
            }));
        }
    }
    blocks
}

/// What names a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namer {
    Group,
    Peg,
    Layer,
}

/// One of the main things on the boards of one shot, and where in its cut it is seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// Which of [`Looked::shots`] it is in.
    pub row: usize,
    /// The node it is named for, by its id, and that node's own name: `Huhu-P`.
    pub namer: Namer,
    pub node: u64,
    pub named: String,
    /// What it is called: `Huhu`.
    pub name: String,
    /// The names of the boards it is drawn on, and the first of them.
    pub boards: Vec<String>,
    pub first: LayerId,
    /// Whether the camera sees it, for each frame of the cut.
    pub seen: Vec<bool>,
}

impl Thing {
    /// On how many frames of the cut it is seen.
    pub fn frames(&self) -> u32 {
        self.seen.iter().filter(|seen| **seen).count() as u32
    }
}

/// What the report is added up from: what is seen where, whatever it is counted as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Looked {
    /// The shots in the order of the film: each by its name and its frames in the cut.
    pub shots: Vec<(ShotId, String, u32)>,
    /// Their things, shot by shot, from the top down.
    pub things: Vec<Thing>,
}

/// What things are counted as in place of their own names, by the ids of the nodes that name
/// them; as nothing, a thing is left out.
pub type CountedAs = BTreeMap<u64, String>;

/// Why a name may be a mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// It is still named as a new board is, which doesn't say who or what it is.
    New,
    /// It is written nearly as another, which more shots have.
    Like(String),
    /// The camera sees it on no frame of the cut.
    Unseen,
}

/// A name as it is compared for a slip of the pen: its letters, and its digits apart, as
/// `Guard 1` and `Guard 2` are two.
fn letters_and_digits(name: &str) -> (Vec<char>, String) {
    let lower = name.to_lowercase();
    (lower.chars().filter(|c| c.is_alphabetic()).collect(), lower.chars().filter(char::is_ascii_digit).collect())
}

/// Whether two names that are not the same may be meant to be: all but a letter in short ones
/// or two in long ones is alike, or the letters are the same in another order, and any
/// numbers in them are alike.
fn nearly(a: &str, b: &str) -> bool {
    let ((a, a_digits), (b, b_digits)) = (letters_and_digits(a), letters_and_digits(b));
    let shorter = a.len().min(b.len());
    if a_digits != b_digits || shorter < 3 {
        return false;
    }
    let in_order = |letters: &[char]| {
        let mut letters = letters.to_vec();
        letters.sort_unstable();
        letters
    };
    if in_order(&a) == in_order(&b) {
        return true;
    }
    // How many letters have to be put in, taken out or changed to make one the other.
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (corner + usize::from(x != y)).min(above + 1).min(row[j] + 1);
            corner = above;
        }
    }
    row[b.len()] <= if shorter < 7 { 1 } else { 2 }
}

/// Whether a name is one that a new board or its peg is given.
fn is_new(name: &str) -> bool {
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    ["Character", "Drawing", "Layer"].iter().any(|new| same(new, bare)) && !name.is_empty()
}

impl Looked {
    /// What a thing is counted as: `None` if it is left out.
    pub fn counted_as<'a>(&'a self, thing: &'a Thing, counted_as: &'a CountedAs) -> Option<&'a str> {
        let name = counted_as.get(&thing.node).map_or(thing.name.as_str(), |name| name.trim());
        (!name.is_empty()).then_some(name)
    }

    /// The report: things counted as one name are one column, a frame on which several of them
    /// are seen being counted once.
    pub fn report(&self, counted_as: &CountedAs) -> Visible {
        let mut report = Visible::default();
        for row in 0..self.shots.len() {
            let names = self.things.iter().filter(|thing| thing.row == row).filter_map(|thing| self.counted_as(thing, counted_as));
            merge(&mut report.things, &names.map(str::to_string).collect::<Vec<_>>());
        }
        for (row, (_, name, frames)) in self.shots.iter().enumerate() {
            let on = |column: &String| {
                let of = |thing: &&Thing| thing.row == row && self.counted_as(thing, counted_as).is_some_and(|name| same(name, column));
                let of: Vec<&Thing> = self.things.iter().filter(of).collect();
                (0..*frames as usize).filter(|at| of.iter().any(|thing| thing.seen.get(*at) == Some(&true))).count() as u32
            };
            report.rows.push(Row { shot: name.clone(), frames: *frames, seen: report.things.iter().map(on).collect() });
        }
        report
    }

    /// What may be wrong with each thing's name, in their order. Nothing of one that is counted
    /// as was said by hand.
    pub fn doubts(&self, counted_as: &CountedAs) -> Vec<Option<Doubt>> {
        let shots_with = |name: &str| {
            let of = |thing: &&Thing| self.counted_as(thing, counted_as).is_some_and(|other| same(other, name));
            self.things.iter().filter(of).map(|thing| thing.row).collect::<BTreeSet<usize>>().len()
        };
        let names = self.report(counted_as).things;
        let doubt = |thing: &Thing| {
            if counted_as.contains_key(&thing.node) {
                return None;
            }
            if is_new(&thing.name) {
                return Some(Doubt::New);
            }
            // Of two that are nearly one, that of fewer shots, or either where they have as many.
            let own = shots_with(&thing.name);
            let like = names.iter().filter(|other| !same(other, &thing.name) && nearly(other, &thing.name));
            let like = like.map(|other| (shots_with(other), other)).filter(|(shots, _)| *shots >= own).max_by_key(|(shots, _)| *shots);
            like.map(|(_, other)| Doubt::Like(other.clone())).or_else(|| (thing.frames() == 0).then_some(Doubt::Unseen))
        };
        self.things.iter().map(doubt).collect()
    }
}

/// A shot of the report: its name, how many frames of it are in the cut, and on how many of
/// those each thing is seen, in the order of [`Visible::things`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub shot: String,
    pub frames: u32,
    pub seen: Vec<u32>,
}

/// The report: the things, over and before what they are over and before in their shots, and
/// a row for each shot in the order of the film.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Visible {
    pub things: Vec<String>,
    pub rows: Vec<Row>,
}

/// A peg's name without the `-P` that marks it as one: `Huhu` for `Huhu-P`, and `Huhu 2` for
/// the `Huhu-P 2` that a second is named. `None` for one that is still named as a new layer's
/// peg is, `Drawing 2-P`, which says nothing of what it carries.
fn thing_of_peg(name: &str) -> Option<String> {
    let name = name.trim();
    let numbered = name.rsplit_once(' ').filter(|(_, number)| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    let bare = match (name.strip_suffix("-P"), numbered.and_then(|(before, number)| Some((before.strip_suffix("-P")?, number)))) {
        (Some(bare), _) => bare.to_string(),
        (None, Some((bare, number))) => format!("{bare} {number}"),
        (None, None) => name.to_string(),
    };
    let new = bare.strip_prefix("Drawing").is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == ' '));
    (!new && !bare.trim().is_empty()).then(|| bare.trim().to_string())
}

/// What a board is a part of: the node that names it, and by what name.
fn named_by(shot: &Shot, layer: LayerId) -> Option<(Namer, u64, String, String)> {
    let layer = shot.layer(layer)?;
    let pegs: Vec<_> = shot.ancestors(layer.parent).collect();
    let nodes = pegs.iter().rev().map(|peg| peg.id.0).chain([layer.id.0]);
    let group = nodes.filter_map(|node| shot.groups_above(node).filter(|group| !group.board).last()).next();
    if let Some(group) = group.filter(|group| !group.name.trim().is_empty()) {
        return Some((Namer::Group, group.id.0, group.name.clone(), group.name.trim().to_string()));
    }
    let peg = pegs.iter().rev().find_map(|peg| Some((Namer::Peg, peg.id.0, peg.name.clone(), thing_of_peg(&peg.name)?)));
    peg.or_else(|| Some((Namer::Layer, layer.id.0, layer.name.clone(), layer.name.trim().to_string())))
}

/// The group or the peg that a board is named by, as it is called: what a character's boards
/// have in common. `None` for a board that is by itself.
pub(crate) fn group_of(shot: &Shot, layer: LayerId) -> Option<String> {
    named_by(shot, layer).filter(|(namer, ..)| *namer != Namer::Layer).map(|(.., name)| name)
}

/// The things of a shot's boards, from the top down, each with the boards it is.
fn things(boards: &Shot, row: usize) -> Vec<(Thing, Vec<LayerId>)> {
    let mut things: Vec<(Thing, Vec<LayerId>)> = Vec::new();
    for layer in boards.stack() {
        let Some((namer, node, named, name)) = named_by(boards, layer) else { continue };
        let board = boards.layer(layer).map(|layer| layer.name.clone()).unwrap_or_default();
        match things.iter_mut().find(|(had, _)| had.node == node) {
            Some((had, layers)) => {
                layers.push(layer);
                had.boards.push(board);
            }
            None => things.push((Thing { row, namer, node, named, name, boards: vec![board], first: layer, seen: Vec::new() }, vec![layer])),
        }
    }
    things
}

/// One name, whatever its capitals.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Put the things of another shot among `all`: each that is new before the next one under it
/// that is there already, so that what lies over the background comes before it, or at the end.
fn merge(all: &mut Vec<String>, new: &[String]) {
    for (at, name) in new.iter().enumerate() {
        if all.iter().any(|had| same(had, name)) {
            continue;
        }
        let before = new[at + 1..].iter().find_map(|under| all.iter().position(|had| same(had, under)));
        all.insert(before.unwrap_or(all.len()), name.clone());
    }
}

/// How `shot`, a thing alone, the `at`th, is looked for on `frame`, and the drawings that are
/// looked at for it.
fn look(at: usize, shot: &Shot, frame: u32) -> (Look, Vec<Painted>) {
    let evaluated = iskra_eval::evaluate(shot, frame);
    let (mut lying, mut drawings) = (Vec::new(), Vec::new());
    for card in evaluated.cards.iter().flat_map(Card::leaves) {
        let Card::Layer(placed) = card else { return (Look::Picture, Vec::new()) };
        let Some(seen) = iskra_render::seen_of(shot, frame, placed) else { continue };
        if seen.warp.is_some() {
            return (Look::Picture, Vec::new());
        }
        let drawing: DrawingKey = (at, Arc::as_ptr(&seen.drawing) as usize, seen.off.to_vec());
        drawings.push(Painted { key: drawing.clone(), shown: seen.shown().into_owned(), bounds: seen.bounds, _held: seen.drawing.clone() });
        lying.push(Lying { drawing, to_frame: seen.to_frame });
    }
    (Look::Lying(lying), drawings)
}

/// Look, in each shot of storyboard `storyboard`, on which frames of its cut the camera sees
/// each thing on its boards: some of it is in the camera's frame, whether something else is
/// over it there or not. What is hidden is not seen. Every shot has to be loaded.
pub fn look_at(project: &Project, storyboard: StoryboardId) -> Result<Looked, ExportError> {
    let Some(board) = project.storyboard(storyboard) else { return Err(ExportError::Invalid(format!("no storyboard {}", storyboard.0))) };
    let mut clips: Vec<&Clip> = board.clips().iter().collect();
    clips.sort_by_key(|clip| clip.start);
    if clips.is_empty() {
        return Err(ExportError::Invalid(format!("`{}` has no shots to report", board.name)));
    }
    let mut looked = Looked::default();
    // Each thing, as its shot with nothing else on it.
    let mut alone: Vec<(Shot, &Clip)> = Vec::new();
    for (row, clip) in clips.into_iter().enumerate() {
        let shot = project.shot(clip.shot).ok_or_else(|| ExportError::Invalid(format!("no shot {}", clip.shot.0)))?;
        if !shot.loaded {
            return Err(ExportError::Invalid(format!("the drawings of `{}` are not loaded: load the shot first", shot.name)));
        }
        let boards = shot.only(Work::Boards);
        looked.shots.push((shot.id, shot.name.clone(), clip.length()));
        for (mut thing, layers) in things(&boards, row) {
            let mut one = boards.clone();
            for other in boards.stack().into_iter().filter(|other| !layers.contains(other)) {
                one.disconnect(Source::Layer(other));
            }
            thing.seen = vec![false; clip.length() as usize];
            looked.things.push(thing);
            alone.push((one, clip));
        }
    }
    let view = View::frame(&project.settings, (LOOKED_AT / f64::from(project.settings.width.max(1))).min(1.0));
    let frames: Vec<(usize, u32)> =
        alone.iter().enumerate().flat_map(|(at, (_, clip))| (clip.in_point..clip.out_point).map(move |frame| (at, frame))).collect();
    // Where everything lies on every frame; then each drawing that is seen, looked at once;
    // and then whether any of it that is painted falls in the frame.
    let looks: Vec<(Look, Vec<Painted>)> = frames.par_iter().map(|(at, frame)| look(*at, &alone[*at].0, *frame)).collect();
    let mut drawings: HashMap<&DrawingKey, &Painted> = HashMap::new();
    for painted in looks.iter().flat_map(|(_, drawings)| drawings) {
        drawings.entry(&painted.key).or_insert(painted);
    }
    let blocks: HashMap<&DrawingKey, Vec<Point>> =
        drawings.into_par_iter().map(|(key, painted)| (key, painted_blocks(painted, project, &alone[key.0].0))).collect();
    let half = [f64::from(project.settings.width) / 2.0, f64::from(project.settings.height) / 2.0];
    let inside = |at: Point| at.x.abs() < half[0] && at.y.abs() < half[1];
    let seen: Vec<(usize, u32)> = (frames.par_iter().zip(&looks))
        .filter(|((at, frame), (look, _))| match look {
            Look::Lying(lying) => lying.iter().any(|one| {
                let blocks = blocks.get(&one.drawing).map_or(&[][..], Vec::as_slice);
                blocks.iter().any(|at| one.to_frame.apply(*at).is_some_and(inside))
            }),
            Look::Picture => {
                let picture = iskra_render::composite(&alone[*at].0, &project.palette, project.settings.working_space, *frame, &view);
                picture.iter().any(|[.., alpha]| *alpha > FAINTEST)
            }
        })
        .map(|(at, _)| *at)
        .collect();
    for (at, frame) in seen {
        looked.things[at].seen[(frame - alone[at].1.in_point) as usize] = true;
    }
    Ok(looked)
}

/// Write the report of storyboard `storyboard` ([`look_at`]), its things counted as
/// `counted_as` says, to the Excel file at `path`, over one that is there: the shots down, their length in the cut and then the things across, and
/// a row of totals.
pub fn export_visible(project: &Project, storyboard: StoryboardId, counted_as: &CountedAs, path: &Path) -> Result<Visible, ExportError> {
    let report = look_at(project, storyboard)?.report(counted_as);
    let head = ["Shot", "Frames"].into_iter().map(str::to_string).chain(report.things.iter().cloned()).collect();
    let rows = report.rows.iter().map(|row| (row.shot.clone(), std::iter::once(row.frames).chain(row.seen.iter().copied()).collect())).collect();
    let name = project.storyboard(storyboard).map_or("Storyboard", |board| board.name.as_str());
    let bytes = crate::xlsx::workbook(&crate::xlsx::Sheet { name, head, rows });
    std::fs::write(path, bytes).map_err(|why| ExportError::Io { path: path.to_path_buf(), why: why.to_string() })?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_named_for_its_peg_but_not_for_one_of_a_new_layer() {
        let named = |name: &str| thing_of_peg(name);
        assert_eq!([named("Huhu-P"), named("Huhu-P 2"), named("Fire")], ["Huhu", "Huhu 2", "Fire"].map(|name| Some(name.to_string())));
        assert_eq!([named("Drawing-P"), named("Drawing 2-P"), named("Drawing 2-P 2"), named("-P")], [None, None, None, None]);
        assert_eq!(named("Drawing Room-P").as_deref(), Some("Drawing Room"));
    }

    #[test]
    fn new_things_come_before_what_they_are_over() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let mut all = Vec::new();
        for shot in [&["Huhu", "Background"][..], &["Door", "huhu", "Background"], &["Spike", "Background"], &["Fire"]] {
            merge(&mut all, &names(shot));
        }
        assert_eq!(all, ["Door", "Huhu", "Spike", "Background", "Fire"]);
    }

    #[test]
    fn names_that_may_be_mistakes_are_doubted_and_counted_as_others() {
        let thing = |row: usize, node: u64, name: &str, seen: &[bool]| Thing {
            row,
            namer: Namer::Peg,
            node,
            named: format!("{name}-P"),
            name: name.to_string(),
            boards: Vec::new(),
            first: LayerId(node),
            seen: seen.to_vec(),
        };
        let shots = (0..3).map(|at| (ShotId(at), format!("K_0{at}"), 2)).collect();
        let things = vec![
            thing(0, 1, "Huhu", &[true, false]),
            thing(0, 2, "Guard 1", &[true, true]),
            thing(1, 3, "huhu", &[true, true]),
            thing(1, 4, "Guard 2", &[false, false]),
            thing(2, 5, "Hhuu", &[true, false]),
            thing(2, 6, "Hunu", &[true, false]),
            thing(2, 7, "Character 2", &[false, true]),
        ];
        let looked = Looked { shots, things };
        let mut counted = CountedAs::new();
        assert_eq!(looked.report(&counted).things, ["Huhu", "Guard 1", "Guard 2", "Hhuu", "Hunu", "Character 2"]);
        let doubts = looked.doubts(&counted);
        assert_eq!(doubts[..4], [None, None, None, Some(Doubt::Unseen)], "numbered names are no slips, nor capitals");
        let huhu = || Some(Doubt::Like("Huhu".to_string()));
        assert_eq!(doubts[4..], [huhu(), huhu(), Some(Doubt::New)]);
        // Counted as Huhu, a frame both are on is counted once; and one is left out.
        counted.extend([(6, "HUHU".to_string()), (7, "Huhu".to_string()), (5, " ".to_string())]);
        let report = looked.report(&counted);
        assert_eq!((report.things.clone(), report.rows[2].seen.clone()), (vec!["Huhu".into(), "Guard 1".into(), "Guard 2".into()], vec![2, 0, 0]));
        assert_eq!(looked.doubts(&counted)[4..], [None, None, None]);
    }
}
