//! What goes through an effect node (plan §8), made into a picture on the card, or by the
//! reference where the card can't.

use iskra_drawing::{Affine, Point};
use iskra_eval::Card;
use iskra_model::Effect;
use iskra_render::View;
use wgpu::util::DeviceExt;

use crate::{Compositor, FORMAT, Of, Pasted, SENT, TAPS, WIDEST, kernel, readings};

/// What goes through an effect, and what it is wanted for.
#[derive(Clone, Copy)]
struct Through<'a> {
    of: &'a Of<'a>,
    /// The picture that what is made is put into.
    view: &'a View,
    card: &'a Card,
    effect: &'a Effect,
    inside: &'a [Card],
    /// What is wired into the effect's matte port, if anything is.
    matte: Option<&'a [Card]>,
}

impl Through<'_> {
    fn number(&self, id: &str) -> f64 {
        self.effect.number(id, self.of.frame)
    }

    /// A parameter given in hundredths.
    fn share(&self, id: &str) -> f32 {
        (self.number(id) / 100.0) as f32
    }

    /// The effect's colour, as it is laid into a picture.
    fn paint(&self) -> [f32; 4] {
        iskra_render::paint(self.effect.colour("colour", self.of.frame), self.of.space)
    }

    /// How far round what goes through it the effect reaches, in pixels.
    fn room(&self) -> usize {
        iskra_render::reach(self.effect, self.of.frame, self.view.scale(), self.view.width.max(self.view.height) as usize)
    }
}

/// The part of a picture that an effect is worked out in.
struct Part {
    view: View,
    /// The pixel of it that the first pixel of the picture is.
    at: [f32; 2],
}

impl Part {
    /// Round what goes through, with `room` round that. The whole picture with that room where it
    /// is not known what can be painted; `None` where nothing is.
    fn round(through: Through, room: u32) -> Option<Part> {
        let wide = through.view.with_room(room as usize);
        match Compositor::painted_part(through.of, &wide, through.inside) {
            Some([x0, y0, x1, y1]) if x0 < x1 && y0 < y1 => {
                let (x0, y0) = (x0.saturating_sub(room), y0.saturating_sub(room));
                let (x1, y1) = ((x1 + room).min(wide.width), (y1 + room).min(wide.height));
                let from_frame = Affine::translate(-f64::from(x0), -f64::from(y0)).mul(&wide.from_frame);
                let view = View { width: x1 - x0, height: y1 - y0, from_frame, frame: wide.frame };
                Some(Part { view, at: [room as f32 - x0 as f32, room as f32 - y0 as f32] })
            }
            Some(_) => None,
            None => Some(Part::whole(through, room)),
        }
    }

    /// All of the picture, with `room` round it.
    fn whole(through: Through, room: u32) -> Part {
        Part { view: through.view.with_room(room as usize), at: [room as f32; 2] }
    }

    fn size(&self) -> (u32, u32) {
        (self.view.width, self.view.height)
    }
}

/// How a plane is softened: how much of a pixel itself, and the readings to each side of it
/// ([`readings`]).
struct Softening {
    middle: f32,
    taps: Vec<[f32; 2]>,
}

impl Softening {
    /// By `soft`, as an effect's parameter has it, in pixels of a picture at `scale`: none where
    /// it is next to nothing.
    fn of(soft: f64, scale: f64) -> Softening {
        let sigma = soft * scale / 2.0;
        let (middle, taps) = if sigma <= 0.05 { (1.0, Vec::new()) } else { readings(&kernel(iskra_render::boxes(sigma))) };
        Softening { middle, taps }
    }

    /// Whether the card takes it: a wider one is the reference's.
    fn is_on_card(&self) -> bool {
        self.taps.len() <= TAPS
    }
}

/// How many pixels a plane is made wider or narrower for `by`, as an effect's parameter has it.
fn widening(by: f64, scale: f64) -> u32 {
    if (by * scale).abs() < 0.5 { 0 } else { (by * scale).abs().round() as u32 }
}

impl Compositor {
    /// What goes through an effect, made into a picture and ready to be put into `view`'s.
    /// `None` for a card that is no effect's, and where nothing is to be put in.
    pub(crate) fn through(&mut self, of: &Of, view: &View, card: &Card) -> Option<wgpu::BindGroup> {
        let Card::Through { effect, inside, mattes, .. } = card else { return None };
        let effect = of.shot.effect(*effect)?;
        let matte = mattes.iter().find(|(port, _)| port == iskra_model::MATTE).map(|(_, cards)| &cards[..]);
        let through = Through { of, view, card, effect, inside, matte };
        let scale = view.scale();
        match effect.kind.as_str() {
            "transparency" | iskra_model::BLEND => return Some(self.faded(through)),
            iskra_model::STYLE => return Some(self.styled(through)),
            iskra_model::COLOUR_CARD => return Some(self.colour_card(through)),
            "cutter" if through.number("grow") == 0.0 && through.number("blur") == 0.0 => {
                return self.kept_or_made(through, |card| card.cut(through));
            }
            "colourCorrection" => return self.kept_or_made(through, |card| card.colour_corrected(through)),
            kind @ ("tone" | "highlight" | "cutter") => {
                // A plane of how much, made wider or narrower and softened, by which the picture
                // is laid over or cut; a radius wider than the card takes is the reference's.
                let (soft, by) = if kind == "cutter" { ("blur", "grow") } else { ("softness", "width") };
                let (soft, by) = (Softening::of(through.number(soft), scale), through.number(by));
                if soft.is_on_card() && widening(by, scale) <= WIDEST {
                    return self
                        .kept_or_made(through, |card| if kind == "cutter" { card.cut_soft(through, by, &soft) } else { card.toned(through, by, &soft) });
                }
            }
            "dropShadow" => {
                let soft = Softening::of(through.number("softness"), scale);
                if soft.is_on_card() {
                    return self.kept_or_made(through, |card| card.shadowed(through, &soft));
                }
            }
            "directionalBlur" => return self.kept_or_made(through, |card| card.blurred_along(through)),
            "radialBlur" => return self.kept_or_made(through, |card| card.blurred_round(through)),
            iskra_model::PARTICLES => {
                if let Some(laid) = self.particles(through) {
                    return Some(laid);
                }
            }
            "blur" | "glow" => {
                // Within its room a blur never reads past the picture's edges, where the reference
                // has nothing and the card would have the edge again.
                let (middle, taps) = readings(&kernel(iskra_render::boxes(through.number("radius") * scale / 2.0)));
                let soft = Softening { middle, taps };
                if soft.is_on_card() && 2 * soft.taps.len() <= through.room() {
                    return Some(self.blurred_or_glowing(through, &soft));
                }
            }
            _ => {}
        }
        self.by_reference(through)
    }

    /// The picture an effect gave lately, where all it is made of is the same, or else what `make`
    /// makes of it on the card, kept for the next time.
    fn kept_or_made(&mut self, through: Through, make: impl FnOnce(&mut Self) -> Option<wgpu::BindGroup>) -> Option<wgpu::BindGroup> {
        let Through { of, view, card, .. } = through;
        let (key, looks) = (self.reference.key(of.shot, of.palette, of.space, of.frame, view, card), of.looks.cloned());
        if let Some(kept) = self.kept_effect(key.as_ref(), &looks) {
            return Some(kept);
        }
        self.effects.0 += 1;
        let made = make(self)?;
        self.keep_effect(key, looks, &made);
        Some(made)
    }

    /// An empty picture.
    fn picture(&self, (width, height): (u32, u32)) -> wgpu::TextureView {
        self.target("iskra through", width, height, FORMAT).create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// `cards` drawn into a picture of their own, as large as `view`.
    fn drawn(&mut self, of: &Of, view: &View, cards: &[Card]) -> wgpu::TextureView {
        let picture = self.picture((view.width, view.height));
        self.draw(of, view, cards, &picture);
        picture
    }

    /// The effect's matte, if one is wired, drawn as the reference draws it, with nothing of how
    /// the window looks.
    fn matte(&mut self, through: Through, view: &View) -> Option<wgpu::TextureView> {
        through.matte.map(|cards| self.drawn(&Of { looks: None, ..*through.of }, view, cards))
    }

    /// What is made less solid is drawn as it is and put in fainter; what a Blend lays on
    /// is put in as much as its amount says, by its mode.
    fn faded(&mut self, through: Through) -> wgpu::BindGroup {
        self.effects.0 += 1;
        let inner = self.drawn(through.of, through.view, through.inside);
        let amount = (through.number("amount") / 100.0).clamp(0.0, 1.0) as f32;
        let kept = if through.effect.kind == iskra_model::BLEND { amount } else { 1.0 - amount };
        self.pasted(&inner, &inner, [0.0, 0.0], Some(Pasted::Faded(kept)))
    }

    /// What goes through a Style node is drawn twice, in the shot's colours and in the
    /// style's, and the two are mixed as it says.
    fn styled(&mut self, through: Through) -> wgpu::BindGroup {
        let Through { of, view, effect, inside, matte, .. } = through;
        self.effects.0 += 1;
        let shown = self.drawn(of, view, inside);
        let restyled = self.restyled(of, &effect.text(iskra_model::STYLE_PALETTE), &effect.text(iskra_model::STYLE));
        let in_style = Of { palette: &restyled, colours: &restyled, ..*of };
        // And in the skin of its name.
        let skinned = iskra_render::in_style_skin(of.shot, of.colours, effect, inside);
        let styled = self.drawn(&in_style, view, &skinned);
        // Its matte is seen as the window looks at it.
        let matte = matte.map(|cards| self.drawn(of, view, cards));
        let share = (through.number("amount") / 100.0).clamp(0.0, 1.0) as f32;
        self.pasted(&shown, &styled, [0.0, 0.0], Some(Pasted::Styled(share, matte)))
    }

    /// A Colour Card is its colour all over.
    fn colour_card(&mut self, through: Through) -> wgpu::BindGroup {
        self.effects.0 += 1;
        // Its picture is told, not read: one pixel stands for it.
        let none = self.target("iskra colour card", 1, 1, FORMAT).create_view(&wgpu::TextureViewDescriptor::default());
        self.pasted(&none, &none, [0.0, 0.0], Some(Pasted::Filled(through.paint())))
    }

    /// A cutter that neither grows nor softens its matte cuts by it as it is. It is worked out
    /// where what goes through can paint, and only there.
    fn cut(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let part = Part::round(through, 0)?;
        let inner = self.drawn(through.of, &part.view, through.inside);
        Some(match self.matte(through, &part.view) {
            Some(matte) => self.pasted(&inner, &matte, part.at, Some(Pasted::Cut(through.effect.switch("inverted", through.of.frame)))),
            // With no matte wired there is nothing to cut by.
            None => self.pasted(&inner, &inner, part.at, None),
        })
    }

    /// A Colour Correction changes each pixel alone, so it is worked out round what goes
    /// through it.
    fn colour_corrected(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let part = Part::round(through, 0)?;
        let inner = self.drawn(through.of, &part.view, through.inside);
        let corrected = self.picture(part.size());
        self.corrected(through.effect, through.of.frame, through.of.space, &inner, &corrected);
        Some(self.pasted(&corrected, &corrected, part.at, None))
    }

    /// `plane` made wider by `by`, or narrower where that is less than nothing.
    fn grown(&self, plane: &wgpu::TextureView, part: &Part, by: f64, scale: f64) -> wgpu::TextureView {
        match widening(by, scale) {
            0 => plane.clone(),
            radius => self.widened(plane, part.size(), radius, by > 0.0, None),
        }
    }

    /// A Cutter that grows its matte by `by` or softens it.
    fn cut_soft(&mut self, through: Through, by: f64, soft: &Softening) -> Option<wgpu::BindGroup> {
        let part = Part::round(through, through.room() as u32)?;
        let inner = self.drawn(through.of, &part.view, through.inside);
        Some(match self.matte(through, &part.view) {
            Some(matte) => {
                let grown = self.grown(&matte, &part, by, through.view.scale());
                let cut = self.blurred(&grown, part.size(), soft.middle, &soft.taps);
                self.pasted(&inner, &cut, part.at, Some(Pasted::Cut(through.effect.switch("inverted", through.of.frame))))
            }
            // With no matte wired there is nothing to cut by.
            None => self.pasted(&inner, &inner, part.at, None),
        })
    }

    /// A Tone or a Highlight: its colour laid over the picture where its matte is, `by` wider; or
    /// with none, on a rim inside the picture's edge: the shape less the shape made narrower.
    fn toned(&mut self, through: Through, by: f64, soft: &Softening) -> Option<wgpu::BindGroup> {
        let scale = through.view.scale();
        let part = Part::round(through, through.room() as u32)?;
        let inner = self.drawn(through.of, &part.view, through.inside);
        let region = match self.matte(through, &part.view) {
            Some(matte) => self.grown(&matte, &part, by, scale),
            None => match widening(-by, scale) {
                0 => self.picture(part.size()),
                radius => self.widened(&inner, part.size(), radius, -by > 0.0, Some(&inner)),
            },
        };
        let region = self.blurred(&region, part.size(), soft.middle, &soft.taps);
        Some(self.pasted(&inner, &region, part.at, Some(Pasted::Toned(through.paint(), through.share("amount")))))
    }

    /// A Drop Shadow: the picture's shape moved aside, softened, and laid under it as a glow
    /// is.
    fn shadowed(&mut self, through: Through, soft: &Softening) -> Option<wgpu::BindGroup> {
        let scale = through.view.scale();
        let part = Part::round(through, through.room() as u32)?;
        let inner = self.drawn(through.of, &part.view, through.inside);
        // Moved aside by whole pixels: each pixel what the picture has that far up and to
        // the left of it.
        let (across, down) = ((through.number("offsetX") * scale).round() as f32, (through.number("offsetY") * scale).round() as f32);
        let moved = self.picture(part.size());
        self.pass("iskra moved", &self.pipelines.paste, &self.pasted(&inner, &inner, [-across, -down], None), &moved);
        let shadow = self.blurred(&moved, part.size(), soft.middle, &soft.taps);
        Some(self.pasted(&inner, &shadow, part.at, Some(Pasted::Glow(through.paint(), through.share("opacity")))))
    }

    /// A Directional Blur, along a line through each pixel, worked out round what goes through
    /// with its room.
    fn blurred_along(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let part = Part::round(through, through.room() as u32)?;
        // Its own angle is from straight up, clockwise.
        let (angle, length) = ((90.0 - through.number("angle")).to_radians(), through.number("radius") * through.view.scale() * 2.0);
        let count = (length.ceil() as usize * 2 + 1).clamp(3, 257);
        let told = [0.0, count as f32, angle.sin() as f32, -angle.cos() as f32, length as f32, 0.0, 0.0, 0.0];
        Some(self.moved(through, &part, (length >= 0.5).then_some(told)))
    }

    /// A Radial Blur, which reads from as far as it turns or pulls, over the whole picture with
    /// its room.
    fn blurred_round(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let part = Part::whole(through, through.room() as u32);
        let zoom = through.effect.choice("kind", through.of.frame) == "Zoom";
        let amount = if zoom { through.number("amount") / 100.0 } else { through.number("amount") };
        let centre = part.view.from_frame.apply(Point::new(through.number("centreX"), through.number("centreY")));
        let told = [if zoom { 2.0 } else { 1.0 }, 32.0, 0.0, 0.0, 0.0, amount as f32, centre.x as f32, centre.y as f32];
        Some(self.moved(through, &part, (amount.abs() >= 1e-6).then_some(told)))
    }

    /// What goes through, blurred by `motion.wgsl`. What it is told: which blur, how many
    /// readings, along what, how long, how much, round where. One that moves nothing is told
    /// nothing, and leaves the picture as it is.
    fn moved(&mut self, through: Through, part: &Part, told: Option<[f32; 8]>) -> wgpu::BindGroup {
        let inner = self.drawn(through.of, &part.view, through.inside);
        let blurred = match told {
            None => inner,
            Some(told) => {
                let told: Vec<u8> = told.into_iter().flat_map(f32::to_le_bytes).collect();
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("iskra motion"),
                    contents: &told,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("iskra motion"),
                    layout: &self.pipelines.correct_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&inner) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&inner) },
                    ],
                });
                let blurred = self.picture(part.size());
                self.pass("iskra motion", &self.pipelines.motion, &bindings, &blurred);
                blurred
            }
        };
        self.pasted(&blurred, &blurred, part.at, None)
    }

    /// Particles are worked out by the reference and laid on the card. `None` where they can't
    /// be: the reference lays them too.
    fn particles(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let Through { of, view, card, .. } = through;
        let particles = self.reference.particles(of.shot, of.palette, of.space, of.frame, view, card)?;
        let laid = self.scattered(&particles, view)?;
        self.effects.0 += 1;
        let faded = Self::faded_alike(of, card).map(Pasted::Faded);
        Some(self.pasted(&laid, &laid, [0.0, 0.0], faded))
    }

    /// A Blur, or a Glow: the picture over a light as wide as its shape is spread. Both are of
    /// all of the picture, with their room round it.
    fn blurred_or_glowing(&mut self, through: Through, soft: &Softening) -> wgpu::BindGroup {
        self.effects.0 += 1;
        let part = Part::whole(through, through.room() as u32);
        let inner = self.drawn(through.of, &part.view, through.inside);
        let blurred = self.blurred(&inner, part.size(), soft.middle, &soft.taps);
        match through.effect.kind == "glow" {
            true => self.pasted(&inner, &blurred, part.at, Some(Pasted::Glow(through.paint(), through.share("strength")))),
            false => self.pasted(&blurred, &blurred, part.at, None),
        }
    }

    /// Made by the reference: the card is sent the part of the picture where the effect changes
    /// anything, to be put there. `None` where it changes nothing.
    fn by_reference(&mut self, through: Through) -> Option<wgpu::BindGroup> {
        let Through { of, view, card, .. } = through;
        self.effects.1 += 1;
        let made = self.reference.through_part(of.shot, of.palette, of.space, of.frame, view, card)?;
        if made.width == 0 {
            return None;
        }
        let described = wgpu::TextureDescriptor {
            label: Some("iskra effect"),
            size: wgpu::Extent3d { width: made.width as u32, height: made.height() as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SENT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let bytes: Vec<u8> = made.pixels.iter().flatten().flat_map(|number| number.to_le_bytes()).collect();
        let texture = self.device.create_texture_with_data(&self.queue, &described, wgpu::util::TextureDataOrder::LayerMajor, &bytes);
        let at = [-(made.left as f32), -(made.top as f32)];
        let made = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // The reference knows nothing of how the window looks at the layers: where all that
        // goes through is faded alike, by the light table or as a board under the
        // animation, the picture is put in as faded.
        let faded = Self::faded_alike(of, card).map(Pasted::Faded);
        Some(self.pasted(&made, &made, at, faded))
    }
}
