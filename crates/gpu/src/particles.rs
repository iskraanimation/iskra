//! A Particles node's particles laid on the card (`particles.wgsl`): the marks and the sprites
//! that the reference worked out, each a quad round it.

use iskra_drawing::Point;
use iskra_render::{Mark, Particle, Particles, Picture, View};
use wgpu::util::DeviceExt;

use crate::{Compositor, FORMAT, SENT};

/// A particle as the shader is told it: `particles.wgsl`'s `Item`.
type Item = [f64; ITEM];
const ITEM: usize = 36;

/// Where a particle is laid: the corners of the quad round it, and the lowest and the highest
/// place it may touch.
struct Quad {
    corners: [Point; 4],
    low: Point,
    high: Point,
}

/// The sprites side by side in one picture, in rows, each row as tall as its tallest.
struct Atlas {
    size: (u32, u32),
    /// Where the first pixel of each sprite is.
    places: Vec<[u32; 2]>,
}

impl Atlas {
    /// `None` where they can't be held in a picture that is `longest` a side at most.
    fn of(pictures: &[Picture], longest: u32) -> Option<Atlas> {
        let (mut places, mut row, mut across, mut wide, mut tall) = (Vec::new(), 0u32, 0u32, 1u32, 1u32);
        for picture in pictures {
            let [x0, y0, x1, y1] = picture.bounds;
            let (width, height) = ((x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32);
            if across + width > longest {
                (across, row) = (0, tall);
            }
            places.push([across, row]);
            across += width;
            wide = wide.max(across);
            tall = tall.max(row + height);
        }
        (wide <= longest && tall <= longest).then_some(Atlas { size: (wide, tall), places })
    }

    /// Its pixels, row by row.
    fn pixels(&self, pictures: &[Picture]) -> Vec<[f32; 4]> {
        let (wide, tall) = self.size;
        let mut pixels = vec![[0.0f32; 4]; wide as usize * tall as usize];
        for (picture, [left, top]) in pictures.iter().zip(&self.places) {
            let width = (picture.bounds[2] - picture.bounds[0]).max(0) as usize;
            for (y, line) in picture.pixels.chunks(width.max(1)).enumerate() {
                let at = (*top as usize + y) * wide as usize + *left as usize;
                pixels[at..at + line.len()].copy_from_slice(line);
            }
        }
        pixels
    }
}

/// A particle for the shader; `None` for one that touches no pixel of `view`.
fn item(particle: &Particle, pictures: &[Picture], atlas: &Atlas, view: &View) -> Option<Item> {
    let mut item = [0.0; ITEM];
    let Quad { corners, low, high } = match particle {
        Particle::Mark(mark) => put_mark(mark, &mut item),
        Particle::Sprite { picture, to_picture, alpha } => {
            let to_sprite = to_picture.inverse()?;
            let [x0, y0, x1, y1] = pictures[*picture].bounds.map(f64::from);
            let [left, top] = atlas.places[*picture].map(f64::from);
            item[12..16].copy_from_slice(&[1.0, f64::from(*alpha), 0.0, 0.0]);
            item[24..30].copy_from_slice(&to_sprite.m);
            item[30..36].copy_from_slice(&[x0, y0, left, top, x1 - x0, y1 - y0]);
            quad_of_sprite([x0, y0, x1, y1], |x, y| to_picture.apply(Point::new(x, y)))
        }
    };
    // The pixels it may touch.
    let (width, height) = (f64::from(view.width), f64::from(view.height));
    let kept = [low.x.floor().max(0.0), low.y.floor().max(0.0), high.x.ceil().min(width), high.y.ceil().min(height)];
    if kept[0] >= kept[2] || kept[1] >= kept[3] {
        return None;
    }
    for (at, corner) in corners.iter().enumerate() {
        item[2 * at] = corner.x;
        item[2 * at + 1] = corner.y;
    }
    item[8..12].copy_from_slice(&kept);
    Some(item)
}

/// What a mark is, into `item`, and where it is laid.
fn put_mark(mark: &Mark, item: &mut Item) -> Quad {
    let (from, to, reach) = (mark.from, mark.to, mark.reach());
    item[12..16].copy_from_slice(&[0.0, f64::from(mark.alpha), 0.0, 0.0]);
    item[16..24].copy_from_slice(&[from.x, from.y, to.x, to.y, mark.radius, mark.taper, mark.soft, 0.0]);
    let (along_x, along_y) = (to.x - from.x, to.y - from.y);
    let long = along_x.hypot(along_y);
    let (dx, dy) = if long > 0.0 { (along_x / long, along_y / long) } else { (1.0, 0.0) };
    // A pixel more than it reaches, all round.
    let (ex, ey, ax, ay) = (dx * (reach + 1.0), dy * (reach + 1.0), -dy * (reach + 1.0), dx * (reach + 1.0));
    Quad {
        corners: [
            Point::new(from.x - ex - ax, from.y - ey - ay),
            Point::new(to.x + ex - ax, to.y + ey - ay),
            Point::new(to.x + ex + ax, to.y + ey + ay),
            Point::new(from.x - ex + ax, from.y - ey + ay),
        ],
        low: Point::new(from.x.min(to.x) - reach, from.y.min(to.y) - reach),
        high: Point::new(from.x.max(to.x) + reach, from.y.max(to.y) + reach),
    }
}

/// Where a sprite of these bounds is laid, `placed` by what takes its pixels to the picture's.
fn quad_of_sprite([x0, y0, x1, y1]: [f64; 4], placed: impl Fn(f64, f64) -> Point) -> Quad {
    // As the reference finds it: the box round its corners.
    let ends = [placed(x0, y0), placed(x1, y0), placed(x1, y1), placed(x0, y1)];
    let lowest = |of: fn(&Point) -> f64| ends.iter().map(of).fold(f64::INFINITY, f64::min);
    let highest = |of: fn(&Point) -> f64| ends.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
    Quad {
        // Its edge pixels are read between them and nothing, half a pixel past it.
        corners: [placed(x0 - 1.0, y0 - 1.0), placed(x1 + 1.0, y0 - 1.0), placed(x1 + 1.0, y1 + 1.0), placed(x0 - 1.0, y1 + 1.0)],
        low: Point::new(lowest(|at| at.x), lowest(|at| at.y)),
        high: Point::new(highest(|at| at.x), highest(|at| at.y)),
    }
}

impl Compositor {
    /// A Particles node's `particles` laid onto a picture as large as `view`, as the reference
    /// lays them. `None` where its sprites can't be held in one picture on this card, for the
    /// reference to lay them.
    pub(crate) fn scattered(&self, particles: &Particles, view: &View) -> Option<wgpu::TextureView> {
        let atlas = Atlas::of(&particles.pictures, self.longest)?;
        let sprites = self.sprites(&atlas, &particles.pictures);
        let items: Vec<Item> = particles.drawn.iter().filter_map(|particle| item(particle, &particles.pictures, &atlas, view)).collect();
        let bindings = self.scatter_bindings(particles, view, &items, &sprites);
        let laid = self.target("iskra particles", view.width, view.height, FORMAT).create_view(&wgpu::TextureViewDescriptor::default());
        // Two triangles for each.
        self.pass_of("iskra particles", &self.pipelines.scatter, &bindings, &laid, 0..6, 0..items.len() as u32);
        Some(laid)
    }

    /// The sprites' one picture, sent to the card.
    fn sprites(&self, atlas: &Atlas, pictures: &[Picture]) -> wgpu::TextureView {
        let (width, height) = atlas.size;
        let described = wgpu::TextureDescriptor {
            label: Some("iskra sprites"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SENT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let bytes: Vec<u8> = atlas.pixels(pictures).iter().flatten().flat_map(|number| number.to_le_bytes()).collect();
        let texture = self.device.create_texture_with_data(&self.queue, &described, wgpu::util::TextureDataOrder::LayerMajor, &bytes);
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// What the shader is told and given: `particles.wgsl`'s `Told`, the items, the sprites.
    fn scatter_bindings(&self, particles: &Particles, view: &View, items: &[Item], sprites: &wgpu::TextureView) -> wgpu::BindGroup {
        let buffer =
            |contents: &[u8], usage| self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("iskra particles"), contents, usage });
        let [red, green, blue, _] = particles.tint.0;
        let told = [[view.width as f32, view.height as f32, 0.0, 0.0], particles.colour, [red, green, blue, particles.tint.1]];
        let told: Vec<u8> = told.into_iter().flatten().flat_map(f32::to_le_bytes).collect();
        let told = buffer(&told, wgpu::BufferUsages::UNIFORM);
        // A storage buffer may not be empty.
        let items = if items.is_empty() { &[[0.0; ITEM]] } else { items };
        let items: Vec<u8> = items.iter().flatten().flat_map(|number| (*number as f32).to_le_bytes()).collect();
        let items = buffer(&items, wgpu::BufferUsages::STORAGE);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("iskra particles"),
            layout: &self.pipelines.scatter_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: told.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: items.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(sprites) },
            ],
        })
    }
}
