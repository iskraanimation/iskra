//! The texture packer (ISKRA-RUNTIME §7): pictures put on as few pages as they fit on, each
//! where the most room is left round it (MaxRects, the best short side fit).
//!
//! It knows pictures only, not drawings: [`crate::atlas`] makes the pictures of a rig's
//! drawings and gives them here.

use std::collections::HashMap;

/// A picture: rows of RGBA8, the top row first, straight alpha unless said otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

impl Picture {
    pub fn new(width: u32, height: u32) -> Picture {
        Picture { width, height, pixels: vec![[0; 4]; width as usize * height as usize] }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        self.pixels[y as usize * self.width as usize + x as usize]
    }

    fn set(&mut self, x: u32, y: u32, pixel: [u8; 4]) {
        let width = self.width as usize;
        self.pixels[y as usize * width + x as usize] = pixel;
    }

    /// The picture at `scale` of its size, each pixel the mean of those it covers, weighted by
    /// how opaque they are, so clear pixels do not darken the edges.
    pub fn scaled(&self, scale: f64) -> Picture {
        if scale == 1.0 {
            return self.clone();
        }
        let side = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
        let mut out = Picture::new(side(self.width), side(self.height));
        let (sx, sy) = (f64::from(self.width) / f64::from(out.width), f64::from(self.height) / f64::from(out.height));
        for y in 0..out.height {
            let (top, bottom) = ((f64::from(y) * sy) as u32, ((f64::from(y + 1) * sy).ceil() as u32).clamp(1, self.height));
            for x in 0..out.width {
                let (left, right) = ((f64::from(x) * sx) as u32, ((f64::from(x + 1) * sx).ceil() as u32).clamp(1, self.width));
                let mut sum = [0u64; 4];
                let mut count = 0u64;
                for (row, column) in (top..bottom.max(top + 1)).flat_map(|row| (left..right.max(left + 1)).map(move |column| (row, column))) {
                    let [r, g, b, a] = self.pixel(column.min(self.width - 1), row.min(self.height - 1));
                    let alpha = u64::from(a);
                    sum = [sum[0] + u64::from(r) * alpha, sum[1] + u64::from(g) * alpha, sum[2] + u64::from(b) * alpha, sum[3] + alpha];
                    count += 1;
                }
                if sum[3] > 0 {
                    let colour = |channel: u64| (channel / sum[3]) as u8;
                    out.set(x, y, [colour(sum[0]), colour(sum[1]), colour(sum[2]), (sum[3] / count) as u8]);
                }
            }
        }
        out
    }

    /// The smallest part of the picture with a pixel more opaque than `threshold` in each
    /// row and column at its edges: its left, top, width and height. `None` if there is none.
    pub fn opaque_bounds(&self, threshold: u8) -> Option<[u32; 4]> {
        let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.pixel(x, y)[3] > threshold {
                    (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
                }
            }
        }
        (left < right).then(|| [left, top, right - left, bottom - top])
    }

    pub fn cropped(&self, [left, top, width, height]: [u32; 4]) -> Picture {
        let mut out = Picture::new(width, height);
        for y in 0..height {
            for x in 0..width {
                out.set(x, y, self.pixel(left + x, top + y));
            }
        }
        out
    }
}

/// How pictures are put on pages. Saved with the export preset.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PackOptions {
    /// Pixels between two pictures, across and down.
    pub padding: [u32; 2],
    /// Pixels round each picture that repeat its edge, so a filter does not bring in what is
    /// beside it.
    pub extrude: u32,
    /// A picture may be turned a quarter for a tighter pack.
    pub rotation: bool,
    /// Pictures alike, pixel for pixel, share one region.
    pub alias: bool,
    /// The largest a page may be.
    pub max_size: [u32; 2],
    /// Pages whose sides are powers of two.
    pub power_of_two: bool,
    pub square: bool,
    /// The padding at the page's edges too.
    pub edge_padding: bool,
    /// The pages' colours multiplied by their alpha.
    pub premultiplied: bool,
    /// Passed to the importer: a linear filter, or the nearest pixel.
    pub linear: bool,
    pub mipmaps: bool,
}

impl Default for PackOptions {
    fn default() -> Self {
        PackOptions {
            padding: [2, 2],
            extrude: 0,
            rotation: false,
            alias: true,
            max_size: [2048, 2048],
            power_of_two: false,
            square: false,
            edge_padding: false,
            premultiplied: false,
            linear: true,
            mipmaps: false,
        }
    }
}

/// Where a picture went: its page, its left and top on it, and whether it is turned a quarter
/// clockwise there (its top edge on the right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub page: u32,
    pub x: u32,
    pub y: u32,
    pub rotated: bool,
}

/// The pages, and the spot of each picture given, in the order given. Pictures alike share a
/// spot where `alias` says so. `Err` with the index of a picture too large for a page.
pub fn pack(pictures: &[Picture], options: &PackOptions) -> Result<(Vec<Picture>, Vec<Spot>), usize> {
    let [pad_x, pad_y] = options.padding;
    let edge = options.extrude;
    // The first of each set of pictures alike.
    let mut first: HashMap<(u32, u32, &[[u8; 4]]), usize> = HashMap::new();
    let same: Vec<usize> = pictures
        .iter()
        .enumerate()
        .map(|(index, picture)| match options.alias {
            true => *first.entry((picture.width, picture.height, &picture.pixels)).or_insert(index),
            false => index,
        })
        .collect();

    let (offset_x, offset_y) = if options.edge_padding { (pad_x, pad_y) } else { (0, 0) };
    // Each cell has the padding on its right and below; without padding at the edges the last
    // one's falls off the page.
    let bin = |max: u32, pad: u32| if options.edge_padding { max.saturating_sub(pad) } else { max + pad };
    let (bin_w, bin_h) = (bin(options.max_size[0], pad_x), bin(options.max_size[1], pad_y));
    let cell = |index: usize| (pictures[index].width + 2 * edge + pad_x, pictures[index].height + 2 * edge + pad_y);

    let mut order: Vec<usize> = (0..pictures.len()).filter(|&index| same[index] == index).collect();
    order.sort_by_key(|&index| {
        let (w, h) = cell(index);
        (std::cmp::Reverse(w.max(h)), std::cmp::Reverse(w * h), index)
    });
    let mut bins: Vec<Bin> = Vec::new();
    let mut spots: Vec<Option<Spot>> = vec![None; pictures.len()];
    for index in order {
        let (w, h) = cell(index);
        let placed = bins.iter_mut().enumerate().find_map(|(page, bin)| bin.insert(w, h, options.rotation).map(|spot| (page, spot)));
        let (page, (x, y, rotated)) = match placed {
            Some(placed) => placed,
            None => {
                let mut fresh = Bin::new(bin_w, bin_h);
                let spot = fresh.insert(w, h, options.rotation).ok_or(index)?;
                bins.push(fresh);
                (bins.len() - 1, spot)
            }
        };
        spots[index] = Some(Spot { page: page as u32, x: offset_x + x + edge, y: offset_y + y + edge, rotated });
    }
    let spots: Vec<Spot> = (0..pictures.len()).map(|index| spots[same[index]].expect("each first is placed")).collect();

    // Each page as large as what is on it, then as the options round it.
    let mut pages: Vec<Picture> = bins
        .iter()
        .map(|bin| {
            let round = |used: u32, pad: u32, max: u32| {
                let side = used + if options.edge_padding { pad } else { 0 };
                let side = if options.power_of_two { side.next_power_of_two() } else { side };
                side.clamp(1, max)
            };
            let (mut w, mut h) = (
                round(bin.used[0].saturating_sub(pad_x) + offset_x, pad_x, options.max_size[0]),
                round(bin.used[1].saturating_sub(pad_y) + offset_y, pad_y, options.max_size[1]),
            );
            if options.square {
                (w, h) = (w.max(h), w.max(h));
            }
            Picture::new(w, h)
        })
        .collect();
    for (index, spot) in spots.iter().enumerate().filter(|(index, _)| same[*index] == *index) {
        blit(&mut pages[spot.page as usize], &pictures[index], spot, edge);
    }
    if options.premultiplied {
        for pixel in pages.iter_mut().flat_map(|page| page.pixels.iter_mut()) {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
    Ok((pages, spots))
}

/// `picture` onto `page` at `spot`, its edges repeated `edge` pixels out.
fn blit(page: &mut Picture, picture: &Picture, spot: &Spot, edge: u32) {
    let (w, h) = if spot.rotated { (picture.height, picture.width) } else { (picture.width, picture.height) };
    // The picture's pixel that the page's (x, y) of the spot's box shows, edges held.
    let source = |x: i64, y: i64| {
        let (x, y) = (x.clamp(0, i64::from(w) - 1) as u32, y.clamp(0, i64::from(h) - 1) as u32);
        // Turned a quarter clockwise: the top row is the right column.
        if spot.rotated { picture.pixel(y, picture.height - 1 - x) } else { picture.pixel(x, y) }
    };
    let edge = i64::from(edge);
    for y in -edge..i64::from(h) + edge {
        for x in -edge..i64::from(w) + edge {
            let (px, py) = (i64::from(spot.x) + x, i64::from(spot.y) + y);
            if px >= 0 && py >= 0 && px < i64::from(page.width) && py < i64::from(page.height) {
                page.set(px as u32, py as u32, source(x, y));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Free {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// One page's room: the free rectangles left on it, which may overlap.
struct Bin {
    free: Vec<Free>,
    /// How far right and down what is on it goes.
    used: [u32; 2],
}

impl Bin {
    fn new(width: u32, height: u32) -> Bin {
        Bin { free: vec![Free { x: 0, y: 0, w: width, h: height }], used: [0, 0] }
    }

    /// A place for a cell of `w` by `h`, turned or not: where the shorter side left over is
    /// least. Its left, top and whether it is turned.
    fn insert(&mut self, w: u32, h: u32, rotation: bool) -> Option<(u32, u32, bool)> {
        let mut best: Option<((u32, u32), Free, bool)> = None;
        for free in &self.free {
            for (rotated, (cw, ch)) in [(false, (w, h)), (true, (h, w))] {
                if (rotated && !rotation) || cw > free.w || ch > free.h {
                    continue;
                }
                let (short, long) = {
                    let (a, b) = (free.w - cw, free.h - ch);
                    (a.min(b), a.max(b))
                };
                if best.is_none_or(|(score, ..)| (short, long) < score) {
                    best = Some(((short, long), Free { x: free.x, y: free.y, w: cw, h: ch }, rotated));
                }
            }
        }
        let (_, placed, rotated) = best?;
        self.split(placed);
        self.used = [self.used[0].max(placed.x + placed.w), self.used[1].max(placed.y + placed.h)];
        Some((placed.x, placed.y, rotated))
    }

    /// Take `used` out of every free rectangle it overlaps, keeping what is left of each on its
    /// four sides, and drop those inside another.
    fn split(&mut self, used: Free) {
        let mut next = Vec::with_capacity(self.free.len() + 4);
        for free in self.free.drain(..) {
            let overlaps = used.x < free.x + free.w && free.x < used.x + used.w && used.y < free.y + free.h && free.y < used.y + used.h;
            if !overlaps {
                next.push(free);
                continue;
            }
            if used.x > free.x {
                next.push(Free { w: used.x - free.x, ..free });
            }
            if used.x + used.w < free.x + free.w {
                next.push(Free { x: used.x + used.w, w: free.x + free.w - used.x - used.w, ..free });
            }
            if used.y > free.y {
                next.push(Free { h: used.y - free.y, ..free });
            }
            if used.y + used.h < free.y + free.h {
                next.push(Free { y: used.y + used.h, h: free.y + free.h - used.y - used.h, ..free });
            }
        }
        let inside = |a: &Free, b: &Free| a.x >= b.x && a.y >= b.y && a.x + a.w <= b.x + b.w && a.y + a.h <= b.y + b.h;
        let mut kept: Vec<Free> = Vec::with_capacity(next.len());
        for (index, free) in next.iter().enumerate() {
            let covered = next.iter().enumerate().any(|(other, rect)| other != index && inside(free, rect) && (free != rect || other < index));
            if !covered {
                kept.push(*free);
            }
        }
        self.free = kept;
    }
}

#[cfg(test)]
mod tests;
