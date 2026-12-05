//! The matte shapes of a package's cutters (`MATT`, ISKRA-RUNTIME §3.4 b): each region a
//! cutter's matte slot shows, traced from its pixels on the page and laid in triangles, so
//! that a runtime can cut by geometry in place of a stencil. What a shape is, and the space
//! it is in, is `iskra_game_format`'s, *Matte shapes*.

use std::collections::{BTreeSet, HashMap, HashSet};

use iskra_game_format::{MATTE_EDGE, Matte, Package, Region};
use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::Picture;

/// How far a traced outline is let move when it is simplified, in pixels of the region.
const TOLERANCE: f64 = 0.5;

/// The alpha from which a pixel is matte: half of 255, rounded up.
const MATTE_ALPHA: u8 = 128;

/// The lattice of points laid inside a shape, as a part of [`MATTE_EDGE`]: a little under,
/// so that the triangles it makes with the outline's points are seldom too long; and how
/// near an outline, as a part of the lattice's step, none is laid.
const LATTICE: f64 = 0.9;
const CLEARANCE: f64 = 0.5;

/// The shapes of every region a matte slot of `package`'s cutters shows, in any skin, from
/// `pages`, the pictures of its atlas; none where it has no cutters.
pub fn shapes(package: &Package, pages: &[Picture]) -> Vec<Matte> {
    let matte_slots: HashSet<u32> = package.clips.iter().flat_map(|clip| clip.matte.iter().copied()).collect();
    let regions: BTreeSet<u32> =
        package.skins.iter().flat_map(|skin| &skin.attachments).filter(|attachment| matte_slots.contains(&attachment.slot)).map(|a| a.region).collect();
    regions
        .into_iter()
        .map(|index| {
            let region = &package.atlas.regions[index as usize];
            let (points, triangles) = shape(&mask(&pages[region.page as usize], region), region.width, region.height);
            Matte { region: index, points, triangles }
        })
        .collect()
}

/// Which of a region's pixels are matte, row by row from its top left, as the drawing stands
/// (before it is turned onto the page).
fn mask(page: &Picture, region: &Region) -> Vec<bool> {
    let (width, height) = (region.width, region.height);
    let mut matte = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height {
        for x in 0..width {
            // Turned a quarter clockwise, the drawing's top row is the spot's right column.
            let (px, py) = if region.rotated { (region.x + height - 1 - y, region.y + x) } else { (region.x + x, region.y + y) };
            matte.push(page.pixel(px, py)[3] >= MATTE_ALPHA);
        }
    }
    matte
}

/// The triangles of what is matte in `mask`, a region `width` by `height`: its points, in the
/// region's pixels, and the triangles, counter-clockwise on screen.
fn shape(mask: &[bool], width: u32, height: u32) -> (Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let loops: Vec<Vec<[f64; 2]>> =
        trace(mask, width, height).into_iter().map(|(points, fixed)| simplify(&points, &fixed)).filter(|line| line.len() >= 3).collect();
    if loops.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
    for line in &loops {
        let split = split_long(line);
        let handles: Vec<FixedVertexHandle> = split.iter().map(|&[x, y]| cdt.insert(Point2::new(x, y)).expect("a point of a region is finite")).collect();
        for (at, &from) in handles.iter().enumerate() {
            let to = handles[(at + 1) % handles.len()];
            if from != to {
                cdt.add_constraint_and_split(from, to, |point| point);
            }
        }
    }
    // Inside, by whether its middle is within an odd number of the outlines: holes and
    // outlines alike, whichever way they run.
    let inside = |middle: [f64; 2]| loops.iter().filter(|line| encloses(line, middle)).count() % 2 == 1;
    let middle = |corners: [Point2<f64>; 3]| [(corners[0].x + corners[1].x + corners[2].x) / 3.0, (corners[0].y + corners[1].y + corners[2].y) / 3.0];
    // Inside, a lattice of points as far apart as the longest edge allows, in rows of
    // equilateral triangles, so that few are left to split; none near an outline, where
    // they would make slivers with its points.
    let step = f64::from(MATTE_EDGE) * LATTICE;
    let near = Near::new(&loops, step);
    let rise = step * 3f64.sqrt() / 2.0;
    let mut row = 0;
    while (row as f64 + 0.5) * rise < f64::from(height) {
        let y = (row as f64 + 0.5) * rise;
        let mut x = if row % 2 == 0 { step / 2.0 } else { step };
        while x < f64::from(width) {
            if inside([x, y]) && !near.within([x, y], step * CLEARANCE) {
                cdt.insert(Point2::new(x, y)).expect("a point of a region is finite");
            }
            x += step;
        }
        row += 1;
    }
    // What is inside, then its long edges split until none is left.
    let mut index: HashMap<FixedVertexHandle, usize> = HashMap::new();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();
    for face in cdt.inner_faces() {
        let corners = face.vertices();
        if !inside(middle(corners.map(|vertex| vertex.position()))) {
            continue;
        }
        triangles.push(corners.map(|vertex| {
            *index.entry(vertex.fix()).or_insert_with(|| {
                let at = vertex.position();
                points.push([at.x, at.y]);
                points.len() - 1
            })
        }));
    }
    bisect(&mut points, &mut triangles);
    let points: Vec<[f32; 2]> = points.iter().map(|&[x, y]| [(x as f32).clamp(0.0, width as f32), (y as f32).clamp(0.0, height as f32)]).collect();
    let triangles = triangles
        .into_iter()
        .filter_map(|corners| {
            let mut triangle = corners.map(|at| at as u32);
            let [a, b, c] = triangle.map(|at| points[at as usize]);
            let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if turn > 0.0 {
                triangle.swap(1, 2);
            }
            // A triangle that rounding to f32 has made flat covers nothing.
            (turn != 0.0).then_some(triangle)
        })
        .collect();
    (points, triangles)
}

/// Splits the triangles' edges longer than [`MATTE_EDGE`] until none is: each time the longest
/// edge of a triangle at its middle, and every triangle on that edge with it (one at an
/// outline, two inside), from the middle to its corner across, so that no point lies on an
/// edge it does not end. Such a split makes no edge longer than the triangle's others, so it
/// ends.
fn bisect(points: &mut Vec<[f64; 2]>, triangles: &mut Vec<[usize; 3]>) {
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let length = |points: &[[f64; 2]], a: usize, b: usize| distance(points[a], points[b]);
    let mut on: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (at, triangle) in triangles.iter().enumerate() {
        for side in 0..3 {
            on.entry(key(triangle[side], triangle[(side + 1) % 3])).or_default().push(at);
        }
    }
    let mut work: Vec<usize> = (0..triangles.len()).rev().collect();
    while let Some(at) = work.pop() {
        let triangle = triangles[at];
        let longest = (0..3).max_by(|&x, &y| {
            let (a, b) = (length(points, triangle[x], triangle[(x + 1) % 3]), length(points, triangle[y], triangle[(y + 1) % 3]));
            a.total_cmp(&b)
        });
        let Some(side) = longest else { continue };
        let (u, v) = (triangle[side], triangle[(side + 1) % 3]);
        if length(points, u, v) <= f64::from(MATTE_EDGE) {
            continue;
        }
        let middle = points.len();
        points.push([(points[u][0] + points[v][0]) / 2.0, (points[u][1] + points[v][1]) / 2.0]);
        for split in on.remove(&key(u, v)).unwrap_or_default() {
            // The triangle as it runs from u to v, then to the corner across: two of it, the
            // same way round.
            let corners = triangles[split];
            let from = (0..3).find(|&side| key(corners[side], corners[(side + 1) % 3]) == key(u, v)).expect("the triangle is on the edge");
            let (a, b, across) = (corners[from], corners[(from + 1) % 3], corners[(from + 2) % 3]);
            let (first, second) = ([a, middle, across], [middle, b, across]);
            for (one, two) in [(a, across), (b, across)] {
                if let Some(list) = on.get_mut(&key(one, two)) {
                    list.retain(|&other| other != split);
                }
            }
            triangles[split] = first;
            triangles.push(second);
            let added = triangles.len() - 1;
            for (made, corners) in [(split, first), (added, second)] {
                for side in 0..3 {
                    on.entry(key(corners[side], corners[(side + 1) % 3])).or_default().push(made);
                }
                work.push(made);
            }
        }
    }
}

/// The outlines of what is matte, along the pixels' edges: each a loop of its corners, the
/// matte on its left as it runs on screen (y down), so outlines and holes run opposite ways;
/// with whether each corner is one where two pixels of it touch only by their corners, which
/// stays where it is when the loop is simplified.
fn trace(mask: &[bool], width: u32, height: u32) -> Vec<(Vec<[i64; 2]>, Vec<bool>)> {
    let (w, h) = (i64::from(width), i64::from(height));
    let matte = |x: i64, y: i64| x >= 0 && y >= 0 && x < w && y < h && mask[(y * w + x) as usize];
    // Each edge between a matte pixel and one that is not, from one corner to the next.
    let mut edges: Vec<([i64; 2], [i64; 2])> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if !matte(x, y) {
                continue;
            }
            if !matte(x, y - 1) {
                edges.push(([x + 1, y], [x, y]));
            }
            if !matte(x - 1, y) {
                edges.push(([x, y], [x, y + 1]));
            }
            if !matte(x, y + 1) {
                edges.push(([x, y + 1], [x + 1, y + 1]));
            }
            if !matte(x + 1, y) {
                edges.push(([x + 1, y + 1], [x + 1, y]));
            }
        }
    }
    let mut leaving: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (at, (from, _)) in edges.iter().enumerate() {
        leaving.entry(*from).or_default().push(at);
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut points = Vec::new();
        let mut edge = start;
        loop {
            used[edge] = true;
            let (from, to) = edges[edge];
            points.push(from);
            let way = [to[0] - from[0], to[1] - from[1]];
            let next = &leaving[&to];
            // Where two edges leave a corner, two pixels touch there by their corners: the
            // turn to the right keeps them apart.
            edge = match next[..] {
                [one] => one,
                _ => {
                    let right = [-way[1], way[0]];
                    *next.iter().find(|&&other| edges[other].1 == [to[0] + right[0], to[1] + right[1]]).unwrap_or(&next[0])
                }
            };
            if edge == start {
                break;
            }
        }
        // A corner two edges leave is fixed.
        let fixed: Vec<bool> = points.iter().map(|point| leaving[point].len() > 1).collect();
        // Only the corners where the loop turns, or that are fixed.
        let count = points.len();
        let kept: Vec<usize> = (0..count)
            .filter(|&at| {
                let (before, here, after) = (points[(at + count - 1) % count], points[at], points[(at + 1) % count]);
                let turns = [here[0] - before[0], here[1] - before[1]] != [after[0] - here[0], after[1] - here[1]];
                turns || fixed[at]
            })
            .collect();
        loops.push((kept.iter().map(|&at| points[at]).collect(), kept.iter().map(|&at| fixed[at]).collect()));
    }
    loops
}

/// A closed loop of corners with as few points as keep it within [`TOLERANCE`] of where it
/// was (Douglas and Peucker's), its fixed corners kept.
fn simplify(points: &[[i64; 2]], fixed: &[bool]) -> Vec<[f64; 2]> {
    let points: Vec<[f64; 2]> = points.iter().map(|&[x, y]| [x as f64, y as f64]).collect();
    let count = points.len();
    if count < 4 {
        return points;
    }
    // Held: the fixed corners, or else the first and the one farthest from it.
    let mut anchors: Vec<usize> = (0..count).filter(|&at| fixed[at]).collect();
    if anchors.len() < 2 {
        let first = anchors.first().copied().unwrap_or(0);
        let far = (0..count).max_by(|&a, &b| distance(points[first], points[a]).total_cmp(&distance(points[first], points[b]))).unwrap_or(0);
        anchors = if first == far { vec![first] } else { vec![first.min(far), first.max(far)] };
    }
    let mut keep = vec![false; count];
    for &at in &anchors {
        keep[at] = true;
    }
    for (at, &from) in anchors.iter().enumerate() {
        let to = anchors[(at + 1) % anchors.len()];
        // The corners between, round the loop.
        let span = (to + count - from) % count;
        let span = if span == 0 { count } else { span };
        let run: Vec<usize> = (0..=span).map(|step| (from + step) % count).collect();
        reduce(&points, &run, &mut keep);
    }
    (0..count).filter(|&at| keep[at]).map(|at| points[at]).collect()
}

/// Marks in `keep` the corners of `run` (indices into `points`, its ends kept) that keep the
/// line between its ends within [`TOLERANCE`].
fn reduce(points: &[[f64; 2]], run: &[usize], keep: &mut [bool]) {
    if run.len() < 3 {
        return;
    }
    let (a, b) = (points[run[0]], points[run[run.len() - 1]]);
    let (far, gap) = run[1..run.len() - 1]
        .iter()
        .enumerate()
        .map(|(at, &point)| (at + 1, off_line(points[point], a, b)))
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .unwrap_or((0, 0.0));
    if gap > TOLERANCE {
        keep[run[far]] = true;
        reduce(points, &run[..=far], keep);
        reduce(points, &run[far..], keep);
    }
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far `point` is from the segment from `a` to `b`.
fn off_line(point: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let way = [b[0] - a[0], b[1] - a[1]];
    let length = way[0] * way[0] + way[1] * way[1];
    let part = if length > 0.0 { (((point[0] - a[0]) * way[0] + (point[1] - a[1]) * way[1]) / length).clamp(0.0, 1.0) } else { 0.0 };
    distance(point, [a[0] + way[0] * part, a[1] + way[1] * part])
}

/// The loop with its edges longer than [`MATTE_EDGE`] cut into equal parts no longer.
fn split_long(line: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut split = Vec::with_capacity(line.len());
    for (at, &a) in line.iter().enumerate() {
        let b = line[(at + 1) % line.len()];
        let parts = (distance(a, b) / f64::from(MATTE_EDGE)).ceil().max(1.0) as usize;
        split.extend((0..parts).map(|part| {
            let t = part as f64 / parts as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    }
    split
}

/// The edges of the outlines, in square cells, to find quickly whether a point is near one.
struct Near {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<([f64; 2], [f64; 2])>>,
}

impl Near {
    fn new(loops: &[Vec<[f64; 2]>], cell: f64) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<([f64; 2], [f64; 2])>> = HashMap::new();
        for line in loops {
            for (at, &a) in line.iter().enumerate() {
                let b = line[(at + 1) % line.len()];
                let (x0, x1) = ((a[0].min(b[0]) / cell).floor() as i64, (a[0].max(b[0]) / cell).floor() as i64);
                let (y0, y1) = ((a[1].min(b[1]) / cell).floor() as i64, (a[1].max(b[1]) / cell).floor() as i64);
                for cx in x0..=x1 {
                    for cy in y0..=y1 {
                        cells.entry((cx, cy)).or_default().push((a, b));
                    }
                }
            }
        }
        Near { cell, cells }
    }

    /// Whether an edge is within `reach` of `point`, `reach` no more than a cell.
    fn within(&self, point: [f64; 2], reach: f64) -> bool {
        let (cx, cy) = ((point[0] / self.cell).floor() as i64, (point[1] / self.cell).floor() as i64);
        (cx - 1..=cx + 1)
            .flat_map(|x| (cy - 1..=cy + 1).map(move |y| (x, y)))
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .any(|&(a, b)| off_line(point, a, b) < reach)
    }
}

/// Whether the closed `line` goes round `point` an odd number of times (a ray's crossings).
fn encloses(line: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut odd = false;
    for (at, &a) in line.iter().enumerate() {
        let b = line[(at + 1) % line.len()];
        if (a[1] > point[1]) != (b[1] > point[1]) {
            let x = a[0] + (point[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if point[0] < x {
                odd = !odd;
            }
        }
    }
    odd
}

#[cfg(test)]
mod tests;
