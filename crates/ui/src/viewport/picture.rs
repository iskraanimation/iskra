//! The picture itself: the shot as the viewport shows it, from the frames that are kept, from the
//! graphics card, or from its drawings' tiles. What lies over it is in `overlays.rs`.

use std::borrow::Cow;
use std::sync::Arc;

use egui::epaint::Vertex;
use egui::{Color32, Pos2, Shape, Stroke as Outline};
use iskra_drawing::{Affine, Point};
use iskra_model::{ArtLayerKind, Layer, LayerId, Palette, Projection, Shot, Work};

use super::{
    BOARD_OPACITY, CACHE_TIME, CACHED_A_FRAME, Look, Made, Pixels, Placement, SCRUB, SETTLE, TEXTURE_BUDGET, ThroughOf, ThroughPicture, Tools, Viewport, space,
    warp_of,
};
use crate::onion::{Display, GhostPlace, LIGHT_TABLE_OPACITY, Motion, ghosts};
use crate::theme::{Role, Theme};

/// What the picture is made of, for a frame of the viewport.
#[derive(Clone, Copy)]
pub(super) struct Picture<'a> {
    pub ui: &'a egui::Ui,
    pub painter: &'a egui::Painter,
    /// Where the viewport is.
    pub rect: egui::Rect,
    pub project: &'a iskra_model::Project,
    /// The palette as the shot shows it.
    pub colours: &'a Arc<Palette>,
    /// The shot as it shows, with what is being edited as the edit has it.
    pub shot: Option<&'a Shot>,
    /// The same as the project has it, where nothing of it is being edited: what is made of it
    /// can be kept.
    pub kept: Option<&'a Arc<Shot>>,
    /// What the shot shows on the frame.
    pub shown: &'a iskra_eval::Frame,
    pub layer: Option<LayerId>,
    pub tools: &'a Tools,
    pub display: &'a Display,
    /// The corners of the camera's frame on screen.
    pub corners: [Pos2; 4],
}

/// A layer that is seen: of which shot, where it lies, and the one art layer it is of where it
/// comes from that art layer's output.
type Lying<'a> = (&'a Shot, &'a Layer, Projection, Option<ArtLayerKind>);

/// What is drawn, in its order: a layer from its tiles, or what goes through an effect node as
/// the one picture the node makes of it. The layers of such a picture follow it, for what is only
/// in the window: the onion skin and the stroke being drawn.
type Drawing<'a> = (Option<&'a iskra_eval::Card>, Option<Lying<'a>>);

impl Viewport {
    /// The shot as the display that is looked through shows it, where that is another than the
    /// main one and nothing is being edited: made once for as long as the shot and the display
    /// are the same, so that its frames are kept as the main one's are.
    pub(super) fn seen_through(&mut self, project_shot: Option<&Arc<Shot>>, shot: Option<&Shot>) -> Option<Arc<Shot>> {
        let unedited = shot.is_some_and(|shot| matches!(self.posed_as_edited(shot), Cow::Borrowed(_)));
        match (project_shot, unedited) {
            (Some(own), true) => self.looking_through(own).and_then(|display| {
                if let Some((of, by, seen)) = &self.seen
                    && Arc::ptr_eq(of, own)
                    && *by == display
                {
                    return Some(seen.clone());
                }
                let seen = Arc::new(own.seen_through(display)?);
                self.seen = Some((own.clone(), display, seen.clone()));
                Some(seen)
            }),
            _ => None,
        }
    }

    /// What the shot shows on `frame`: evaluated once for as long as the shot stays the same,
    /// where it is as the project has it; one with a peg held by a drag is worked out as it goes.
    /// The boards alone are evaluated as the boards are seen: with the storyboard's group, which
    /// its eye on the Animation page does not put away here.
    pub(super) fn evaluate(&mut self, shot: Option<&Shot>, kept: Option<&Arc<Shot>>, frame: u32) -> Arc<iskra_eval::Frame> {
        let _timer = crate::timings::timer("viewport: evaluate");
        match (shot, kept) {
            (_, Some(kept)) if self.input.work == Work::Boards => {
                let boards = self.worked(kept, Work::Boards);
                self.frames.frame(&boards, frame)
            }
            (_, Some(kept)) => self.frames.frame(kept, frame),
            (Some(posed), None) if self.input.work == Work::Boards => Arc::new(iskra_eval::evaluate(&posed.only(Work::Boards), frame)),
            (Some(posed), None) => Arc::new(iskra_eval::evaluate(posed, frame)),
            (None, None) => Arc::default(),
        }
    }

    /// Draw the shot, from the paper up.
    pub(super) fn paint_picture(&mut self, picture: Picture) {
        let Picture { ui, painter, rect, project, colours, shot, kept, shown, layer, tools, display, corners } = picture;
        let (settings, center) = (&project.settings, rect.center());
        // The camera frame as paper.
        let paper = if self.input.black { Color32::BLACK } else { Color32::WHITE };
        painter.add(Shape::convex_polygon(corners.to_vec(), paper, Outline::new(1.0, Color32::from_gray(90))));
        self.outline_camera(picture);
        // What the camera enlarges past what its pixels allow, to say so and to outline.
        self.coarse = shot.map_or(Vec::new(), |shot| iskra_eval::enlarged(shot, shown));
        // Where the boards are seen with the animation, the frames are of all of it, the boards
        // faded in their place among the layers: over what they are stacked over, under the rest.
        let played = kept.map(|kept| self.worked(kept, self.input.work));
        let cached = self.show_kept_frame(picture, played.as_ref());
        self.make_frames_ahead(picture, played.as_ref());
        #[cfg(test)]
        {
            self.from_cache = cached;
            self.bent_tiles = 0;
            self.ghosts_drawn = 0;
            self.painted_art.clear();
        }
        self.from_card = false;
        // The onion skin merged under all, standing still.
        #[cfg(test)]
        {
            self.ghosts_merged = 0;
        }
        let to_lay = |shot| ((rect, center), (shot, &project.palette), (layer, tools, display));
        if let (false, Some(shot)) = (cached, shot) {
            let to_lay = to_lay(shot);
            self.lay_merged_ghosts(ui, painter, to_lay.0, settings, to_lay.1, to_lay.2, GhostPlace::Under);
        }
        if !cached {
            self.from_card = self.draw_on_card(picture);
        }
        self.draw_from_tiles(picture, cached);
        // The onion skin merged over all, standing still.
        if let (false, Some(shot)) = (cached, shot) {
            let to_lay = to_lay(shot);
            self.lay_merged_ghosts(ui, painter, to_lay.0, settings, to_lay.1, to_lay.2, GhostPlace::Over);
        }
        if let Some(kept) = kept.filter(|_| !cached && !self.from_card) {
            let _timer = crate::timings::timer("viewport: textures ahead");
            self.warm(ui, kept, colours);
        }
        self.let_go_of_unseen();
    }

    /// The boards are seen with the animation, and faded.
    fn fading(&self) -> bool {
        self.input.work == Work::Whole && self.input.fade_boards
    }

    /// In the flat view, what the camera sees of the plane at depth 0, to be outlined on it.
    fn outline_camera(&mut self, picture: Picture) {
        let Picture { rect, project, shot, tools, .. } = picture;
        let center = rect.center();
        let (w, h) = half_frame(&project.settings);
        #[cfg(test)]
        {
            self.camera_frame = None;
        }
        if let Some(back) = shot.filter(|_| self.flat).and_then(|shot| shot.seen(0.0, tools.frame)?.inverse()) {
            let seen = [[-w, -h], [w, -h], [w, h], [-w, h]].map(|[x, y]| {
                let at = back.apply(Point::new(x, y));
                self.view.to_screen(center, [at.x, at.y])
            });
            #[cfg(test)]
            {
                self.camera_frame = Some(seen);
            }
            self.camera_outline = Some(seen);
        } else {
            self.camera_outline = None;
        }
    }

    /// How far round the camera's frame a kept frame goes, across and down. Where nothing cuts the
    /// picture to the frame or masks what is round it, it has what the viewport shows round the
    /// frame too, as the window does standing still: in eighths of the frame, so that a little
    /// pan keeps the frames, and a frame's size at most on each side.
    fn room_round(&self, picture: Picture) -> [f64; 2] {
        let Picture { rect, project, .. } = picture;
        let center = rect.center();
        let (w, h) = half_frame(&project.settings);
        match (self.input.clip, self.input.aspect_mask) {
            (None, None) => {
                let seen = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(|at| self.view.to_scene(center, at));
                let out = |axis: usize, half: f64| {
                    let past = seen.iter().map(|at| at[axis].abs() - half).fold(0.0, f64::max).min(2.0 * half);
                    (past / (half / 4.0)).ceil() * (half / 4.0)
                };
                [out(0, w), out(1, h)]
            }
            _ => [0.0, 0.0],
        }
    }

    /// Show the shot from a whole picture, if there is one to show: two shots mixed inside a
    /// transition; or a frame made on the card, while the film plays, with a few of those ahead
    /// made meanwhile, and where the playhead is being moved. Not in the flat view, which is no
    /// picture the camera takes. Returns whether it did.
    fn show_kept_frame(&mut self, picture: Picture, played: Option<&Arc<Shot>>) -> bool {
        let Picture { ui, painter, rect, project, tools, display, corners, .. } = picture;
        let (settings, center) = (&project.settings, rect.center());
        let (w, h) = half_frame(settings);
        let room = self.room_round(picture);
        // The cache has the boards alone, the animation alone, or both with the boards faded.
        let fading = self.fading();
        let mut cached = false;
        if let Some(cache) = self.cache.as_mut() {
            (cache.boards, cache.room) = (fading.then_some(BOARD_OPACITY), room);
        }
        let around = [[-w - room[0], -h - room[1]], [w + room[0], -h - room[1]], [w + room[0], h + room[1]], [-w - room[0], h + room[1]]]
            .map(|p| self.view.to_screen(center, p));
        // The playhead moved a moment ago, with nothing that only the window shows wanted
        // under it: no stroke, no onion skin, no light table.
        let now = ui.input(|i| i.time);
        if self.scrubbed.is_none_or(|(frame, _)| frame != tools.frame) {
            // The first frame that is shown is no move.
            self.scrubbed = Some((tools.frame, if self.scrubbed.is_some() { now } else { f64::NEG_INFINITY }));
        }
        let moved = self.scrubbed.is_some_and(|(_, since)| now - since < SCRUB);
        // Nor while a rest is edited, when the drawings are shown as they were drawn: a frame
        // that is kept has them posed.
        let at_rest = tools.rest();
        let scrubbing =
            moved && !at_rest && self.stroke.is_none() && self.landed.is_none() && self.dragging().is_none() && !display.onion && !display.light_table;
        // Not while something is drawn or dragged with the film standing still: what the pen
        // does is seen on the shot in hand, alone.
        let working = self.stroke.is_some() || self.landed.is_some() || self.dragging().is_some();
        #[cfg(test)]
        {
            self.mixed_shown = false;
        }
        if let Some(picture) = self.input.mixed.filter(|_| !self.flat && (self.input.playing || !working)) {
            // Inside a transition the film is two shots mixed, which the app has made.
            painter.add(laid(picture, &corners));
            cached = true;
            #[cfg(test)]
            {
                self.mixed_shown = true;
            }
        } else if let (true, false, false, Some(cache), Some(kept)) =
            (scrubbing && !self.input.playing, self.flat, self.input.black, self.cache.as_mut(), played)
        {
            // The playhead is being moved: a frame that is kept is shown as it is, at once.
            // One that is not is drawn as when the shot stands still. A kept frame has what
            // is round the camera's frame where nothing cuts or masks it, as far as is seen.
            let scale = crate::playback::FrameCache::scale_for(self.view.zoom * ui.ctx().pixels_per_point());
            if cache.made_of(kept, &project.palette, settings, scale).binary_search(&tools.frame).is_ok() {
                painter.add(laid(cache.frame(kept, &project.palette, settings, scale, tools.frame), &around));
                cached = true;
            }
            // Once it rests, the frame is drawn as it stands, with what only the window shows.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(SCRUB));
        } else if let (true, false, false, Some(cache), Some(kept)) = (self.input.playing, self.flat, self.input.black, self.cache.as_mut(), played) {
            let scale = crate::playback::FrameCache::scale_for(self.view.zoom * ui.ctx().pixels_per_point());
            let picture = cache.frame(kept, &project.palette, settings, scale, tools.frame);
            painter.add(laid(picture, &around));
            let coming: Vec<u32> = self.input.ahead.iter().copied().filter(|frame| !cache.has(*frame)).take(CACHED_A_FRAME).collect();
            for frame in coming {
                cache.frame(kept, &project.palette, settings, scale, frame);
            }
            cached = true;
        }
        cached
    }

    /// Standing still and left alone for a moment, the frames are made ahead of playing, a few on
    /// each frame of the screen, from the playhead on and round the stretch that plays, for as
    /// many as the budget has room: so that the first time round is smooth.
    fn make_frames_ahead(&mut self, picture: Picture, played: Option<&Arc<Shot>>) {
        let Picture { ui, project, tools, .. } = picture;
        let settings = &project.settings;
        let _timer = crate::timings::timer("viewport: playback cache");
        self.cached_frames.clear();
        if let (false, false, Some(cache), Some(played)) = (self.flat, self.input.black, self.cache.as_mut(), played) {
            let scale = crate::playback::FrameCache::scale_for(self.view.zoom * ui.ctx().pixels_per_point());
            let (first, after) = played.played();
            let (frames, fit) = (after.saturating_sub(first).max(1), cache.room_for(settings, scale).max(1));
            self.output.cache_short = (fit < frames as usize).then_some((fit as u32, frames));
            // The window is in use: a button is down, the pointer moves, or something came
            // in, a key or a turn of the wheel.
            let (now, held) = ui.input(|i| (i.time, i.pointer.any_down() || i.pointer.is_moving() || !i.events.is_empty()));
            let of = (Arc::as_ptr(played) as usize, Arc::as_ptr(&project.palette) as usize, scale.to_bits());
            if held || self.stroke.is_some() || self.settled.is_none_or(|(was, _)| was != of) {
                self.settled = Some((of, now));
            }
            let waited = self.settled.is_some_and(|(_, since)| now - since >= SETTLE);
            if !self.input.playing && self.input.mixed.is_none() {
                let (first, after) = played.played();
                let (span, from) = (after.saturating_sub(first).max(1), tools.frame.clamp(first, after.saturating_sub(1).max(first)));
                let made = cache.made_of(played, &project.palette, settings, scale);
                let mut missing = (0..span).map(|step| first + (from - first + step) % span).filter(|frame| made.binary_search(frame).is_err());
                if waited {
                    let began = std::time::Instant::now();
                    for frame in missing.by_ref().take(CACHED_A_FRAME) {
                        if cache.full(settings, scale) {
                            break;
                        }
                        let from = began.elapsed().as_secs_f64();
                        cache.frame(played, &project.palette, settings, scale, frame);
                        // How long the slowest took, for the app to say if it is long.
                        let took = began.elapsed().as_secs_f64();
                        self.cache_took = Some(self.cache_took.map_or(took - from, |slowest| slowest.max(took - from)));
                        if took >= CACHE_TIME {
                            break;
                        }
                    }
                }
                // More to make: on the next frame of the screen, or once it has been left alone.
                if missing.next().is_some() && !cache.full(settings, scale) {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(if waited { 0.0 } else { SETTLE }));
                }
            }
            self.cached_frames = cache.made_of(played, &project.palette, settings, scale);
        }
    }

    /// Standing still, on the card if that is asked for: the compositor's picture of the part that
    /// is seen, at the screen's own pixels, with what only the window shows. Returns whether it
    /// was drawn so.
    fn draw_on_card(&mut self, picture: Picture) -> bool {
        let Picture { ui, painter, rect, project, colours, shot, layer, tools, display, .. } = picture;
        let (settings, center) = (&project.settings, rect.center());
        let _timer = crate::timings::timer("viewport: card");
        // A Blend that is not laid on over what is under it can't be shown over tiles, which
        // have its picture alone: a shot with one is drawn on the card whatever the switch says.
        let blends = shot.as_ref().is_some_and(|shot| {
            shot.effects.iter().any(|effect| effect.enabled && effect.kind == iskra_model::BLEND && effect.choice("mode", tools.frame) != "Normal")
        });
        if let (true, false, false, Some(shot)) = ((self.input.on_card || blends) && self.cache.is_some(), self.flat, self.input.black, shot)
            && let Some(view) = self.card_view(ui, rect, center, settings)
        {
            let theme = Theme::of(ui.ctx());
            let onion = [theme.colour(Role::OnionBefore), theme.colour(Role::OnionAfter)];
            let (mut own, looks) = self.windowed(shot, layer, tools, display, onion);
            // A colour being picked for a swatch: the palette as the shot shows it, with
            // that colour, and no style for the card to show it in again.
            let palette = match self.input.recolouring {
                Some(_) if !Arc::ptr_eq(colours, &project.palette) => {
                    own.styles.clear();
                    colours.clone()
                }
                _ => project.palette.clone(),
            };
            if let Some(cache) = self.cache.as_mut() {
                let picture = cache.window(&own, &palette, settings.working_space, tools.frame, &view, &looks);
                Self::lay_picture(painter, rect, picture);
                return true;
            }
        }
        false
    }

    /// Draw the shot's layers from their tiles, and what goes through effect nodes from the
    /// pictures of it; and over the card's picture, what only the window has.
    fn draw_from_tiles(&mut self, picture: Picture, cached: bool) {
        let Picture { painter, corners, .. } = picture;
        let _timer = crate::timings::timer("viewport: layers from tiles");
        let flat = self.flat;
        let seen = self.to_draw(picture, cached);
        #[cfg(test)]
        {
            self.through_shown = (0, 0);
        }
        // While it plays, only what is in the camera's frame is seen, as on the frames that
        // are kept: a frame that is drawn from its tiles for once is cut to the frame too.
        let framed = egui::Rect::from_points(&corners).intersect(painter.clip_rect());
        let layers_painter = if self.input.playing && !flat { painter.with_clip_rect(framed) } else { painter.clone() };
        for (card, layer) in seen {
            match layer {
                Some(layer) => self.draw_layer(picture, &layers_painter, layer, card.is_some()),
                // On the card, it is in the picture already.
                None if self.from_card => {}
                None => self.draw_through(picture, &layers_painter, card),
            }
        }
    }

    /// What of the shot is drawn, bottom first: only what the display shows.
    fn to_draw<'a>(&self, picture: Picture<'a>, cached: bool) -> Vec<Drawing<'a>> {
        let Picture { shot, shown, .. } = picture;
        let flat = self.flat;
        // Through the camera, what is behind it is not seen.
        // The flat view shows every layer as it lies, tilted or not.
        let place = move |placed: &iskra_eval::Placed| if flat { Some(Projection::flat(&placed.to_scene)) } else { placed.projection };
        // Only the work that is shown; and what the cache has shown is not drawn again from tiles.
        let (work, hidden) = (self.input.work, self.input.hidden.clone());
        let wanted = |board: bool| {
            let shows = match work {
                Work::Boards => board,
                Work::Animation => !board,
                Work::Whole => true,
            };
            shows && !cached
        };
        let mut seen = Vec::new();
        // A composite's flat card is drawn as the cards in it.
        for (s, card) in shot.into_iter().flat_map(|s| shown.cards.iter().flat_map(iskra_eval::Card::leaves).map(move |card| (s, card))) {
            let layers = card.placed();
            let layers = layers
                .iter()
                .filter_map(|placed| Some((s, s.layer(placed.layer)?, place(placed)?, placed.art)))
                .filter(|(_, layer, ..)| !hidden.contains(&layer.id));
            match card {
                // A picture the camera takes: the flat view shows the layers as they lie.
                iskra_eval::Card::Through { .. } if !flat => {
                    // It is a board's if all that goes through is boards.
                    // A picture an effect makes itself, with nothing going through, is animation.
                    let placed = card.placed();
                    let board = !placed.is_empty() && placed.iter().all(|placed| s.is_board(placed.layer));
                    if wanted(board) {
                        seen.push((Some(card), None));
                        seen.extend(layers.map(|layer| (Some(card), Some(layer))));
                    }
                }
                _ => seen.extend(layers.filter(|(shot, layer, ..)| wanted(shot.is_board(layer.id))).map(|layer| (None, Some(layer)))),
            }
        }
        seen
    }

    /// The picture of what goes through an effect node, laid over the camera's frame.
    fn draw_through(&mut self, picture: Picture, painter: &egui::Painter, card: Option<&iskra_eval::Card>) {
        let Picture { ui, project, shot, kept, tools, corners, .. } = picture;
        let settings = &project.settings;
        let (Some(iskra_eval::Card::Through { effect, plane, .. }), Some(shot)) = (card, shot) else { return };
        // A Particles node in sheets has a picture for each.
        let key = (*effect, *plane);
        let scale = crate::playback::FrameCache::scale_for(self.view.zoom * ui.ctx().pixels_per_point());
        let view = iskra_render::View::frame(settings, scale);
        // Of the shot as the project has it, the picture is kept; of one that is being
        // posed it is made as the pose goes.
        let of = kept.map(|kept| ThroughOf {
            shot: kept.clone(),
            palette: project.palette.clone(),
            frame: tools.frame,
            size: (view.width, view.height),
            space: settings.working_space,
        });
        if !self.through.get(&key).is_some_and(|made| of.is_some() && made.of == of) {
            let Some(card) = card else { return };
            // On the card where there is one, as while the shot plays; else by the
            // reference, on the processor.
            let texture = match self.cache.as_mut() {
                Some(cache) => Made::Card(cache.card(key, shot, &project.palette, settings.working_space, tools.frame, &view, card)),
                None => {
                    let made = self.made.card(shot, &project.palette, settings.working_space, tools.frame, &view, card);
                    let bytes: Vec<u8> = made.pixels.iter().flatten().copied().collect();
                    let image = egui::ColorImage::from_rgba_unmultiplied([made.width as usize, made.height as usize], &bytes);
                    Made::Window(ui.ctx().load_texture("through", image, egui::TextureOptions::LINEAR))
                }
            };
            self.through.insert(key, ThroughPicture { of, texture, used: self.drawn });
            #[cfg(test)]
            {
                self.through_shown.1 += 1;
            }
        }
        if let Some(made) = self.through.get_mut(&key) {
            made.used = self.drawn;
            painter.add(laid(made.texture.id(), &corners));
            #[cfg(test)]
            {
                self.through_shown.0 += 1;
            }
        }
    }

    /// A layer's drawing from its tiles, with its ghosts under it. Where it goes `through` an
    /// effect node, or the card has drawn it, only what those have not: the ghosts, the stroke.
    fn draw_layer(&mut self, picture: Picture, painter: &egui::Painter, lying: Lying, through: bool) {
        let Picture { ui, project, colours, layer: layer_in_hand, tools, display, .. } = picture;
        let (shot, layer, place, only) = lying;
        let settings = &project.settings;
        let is_current = layer_in_hand == Some(layer.id);
        self.draw_ghosts(picture, painter, lying);
        // How the layer's deformer bends its drawings on a frame, if it has one that does.
        // While the Bones tool lays a chain at rest, its drawing is shown as it was drawn;
        // the other layers' bones stay posed.
        let at_rest = tools.rest() && is_current;
        let bent = |frame: u32| warp_of(shot, layer, frame, !at_rest);
        let warp = bent(tools.frame);
        let warp = warp.as_ref();
        // A board under the animation is reference, unless it is the layer in hand and may be drawn on.
        let reference = self.fading() && shot.is_board(layer.id) && (!is_current || self.input.locked.is_some());
        let look = match (reference, display.light_table && self.faded(layer_in_hand, layer.id)) {
            (true, _) => Look::faded(BOARD_OPACITY),
            (false, true) => Look::faded(LIGHT_TABLE_OPACITY),
            (false, false) => Look::PLAIN,
        };
        let live = self.live_art(layer.id, tools.frame);
        // As the skin the shot is shown in has it.
        let exposed = layer.shown_at(shot.skin, tools.frame);
        // Its art layers as the deformer bends them: vector art point by point where the
        // drawing is all vector art, with nothing left to bend; else through the mesh.
        let bent_exposed = exposed.map(|d| iskra_render::bent_points(&d.drawing, warp.cloned()));
        let art_warp = bent_exposed.as_ref().map_or(warp, |(_, bent)| bent.as_ref());
        // Its gradients' and pictures' areas, where the palette has any it is painted with;
        // none looked for where the card drew the picture, which found its own.
        let from_card = self.from_card;
        let areas = bent_exposed.as_ref().filter(|_| !from_card).and_then(|(drawing, _)| self.areas_of(drawing, colours));
        // Vector art seen larger than its pixels, drawn at the size it is seen on screen;
        // not one with gradients, which lie where its pixels are.
        let on_screen = Affine::scale(f64::from(self.view.zoom * ui.ctx().pixels_per_point()));
        let sharpened = bent_exposed
            .as_ref()
            .filter(|_| areas.is_none() && !from_card)
            .and_then(|(drawing, bent)| iskra_render::sharpened(drawing, bent.is_some(), &place, &on_screen));
        let art_place = sharpened.as_ref().map_or(place, |(_, sharp)| *sharp);
        let shown_drawing = sharpened.as_ref().map(|(drawing, _)| drawing).or(bent_exposed.as_ref().map(|(drawing, _)| drawing));
        for (index, art) in shown_drawing.into_iter().flat_map(|drawing| &drawing.art_layers).enumerate() {
            // One art layer alone, if that is asked for: of the drawing in hand, or of all.
            if display.shown_art.is_some_and(|kind| art.kind != kind) && (is_current || display.shown_art_all) {
                continue;
            }
            // Switched off on its layer, or another art layer than the output it comes from.
            if layer.art_off.contains(&art.kind) || only.is_some_and(|kind| art.kind != kind) {
                continue;
            }
            #[cfg(test)]
            self.painted_art.push(art.kind);
            // While a selection handle is dragged, the art layer shows the result so far.
            if let Some(preview) = self.dragging().filter(|_| is_current).and_then(|d| d.preview.get(index).cloned().flatten()) {
                self.paint_layer(ui, painter, Pixels::of(&preview), colours, &place, warp, look);
                continue;
            }
            match (&art.content, &live) {
                (_, Some((kind, live))) if art.kind == *kind => self.paint_layer(ui, painter, live.pixels(), colours, &place, warp, look),
                // What goes through an effect node is in the node's picture already.
                _ if through => {}
                // A picture that was brought in is drawn as it is, with the rest.
                (content, _) => {
                    let pixels = match (content.indexed(), &areas) {
                        (Some(surface), Some(areas)) => {
                            Pixels::Shaded { surface, art: art.kind, areas, linear: settings.working_space == iskra_model::WorkingSpace::Linear }
                        }
                        _ => Pixels::of(content),
                    };
                    self.paint_layer(ui, painter, pixels, colours, &art_place, art_warp, look)
                }
            }
        }
        // A stroke in an empty cell: its drawing exists only once the stroke is committed.
        if let (None, Some((_, live))) = (exposed, &live) {
            self.paint_layer(ui, painter, live.pixels(), colours, &place, warp, look);
        }
        self.outline_coarse(picture, painter, lying);
    }

    /// The onion skin of the layer being drawn on, and of those picked with it, under its
    /// drawing. Each ghost is where the pegs had the layer on its own frame.
    fn draw_ghosts(&mut self, picture: Picture, painter: &egui::Painter, (shot, layer, place, only): Lying) {
        let Picture { ui, colours, layer: layer_in_hand, tools, display, .. } = picture;
        let is_current = layer_in_hand == Some(layer.id);
        // How the layer's deformer bends its drawings on a frame, if it has one that does.
        // While the Bones tool lays a chain at rest, its drawing is shown as it was drawn;
        // the other layers' bones stay posed.
        let at_rest = tools.rest() && is_current;
        let bent = |frame: u32| warp_of(shot, layer, frame, !at_rest);
        let placed = |frame: u32| space(shot, self.flat, layer.parent, layer.parent, frame).m;
        let keys = Motion::keys_of(shot, layer);
        // Not of a layer seen in perspective: its ghosts would lie flat.
        let ghosted = self.input.onioned.contains(&layer.id) && place.as_flat().is_some() && !self.merged(display);
        let found = if ghosted { ghosts(layer, tools.frame, display, &Motion { keys, placed: &placed, bent: &bent }) } else { Vec::new() };
        for ghost in found {
            #[cfg(test)]
            {
                self.ghosts_drawn += 1;
            }
            let theme = Theme::of(painter.ctx());
            let onion = [theme.colour(Role::OnionBefore), theme.colour(Role::OnionAfter)];
            let look = Look { color: ghost.color(display.opacity, onion), silhouette: true, outline: display.outline, shift: display.shift_of(ghost.drawing) };
            let place = Projection::flat(&Placement::of(shot, layer, ghost.frame, self.flat).to_scene);
            // Vector art is bent point by point, where the drawing is all vector art.
            let ghost_bent = layer.drawing(shot.shown(layer, ghost.drawing)).map(|d| iskra_render::bent_points(&d.drawing, bent(ghost.frame)));
            let ghost_warp = ghost_bent.as_ref().and_then(|(_, warp)| warp.clone());
            let art_layers = ghost_bent.iter().flat_map(|(drawing, _)| &drawing.art_layers);
            // Nor the one that is not shown alone, as on the card.
            let alone = display.shown_art.filter(|_| display.shown_art_all || is_current);
            let art_layers = art_layers
                .filter(|art| !layer.art_off.contains(&art.kind) && alone.is_none_or(|kind| art.kind == kind) && only.is_none_or(|kind| art.kind == kind));
            for art in art_layers.filter(|l| l.kind == ArtLayerKind::LineArt || !display.line_art_only) {
                self.paint_layer(ui, painter, Pixels::of(&art.content), colours, &place, ghost_warp.as_ref(), look);
            }
        }
    }

    /// Shown too large for its pixels: what is painted of the layer is outlined.
    fn outline_coarse(&self, picture: Picture, painter: &egui::Painter, (shot, layer, place, _): Lying) {
        let Picture { rect, tools, .. } = picture;
        let center = rect.center();
        if let (false, Some(entry), true) = (self.flat, layer.shown_at(shot.skin, tools.frame), self.coarse.iter().any(|(coarse, _)| *coarse == layer.id)) {
            let bounds = entry.drawing.bounds();
            let corner = |x: i32, y: i32| {
                let at = place.apply(Point::new(f64::from(x), f64::from(y)))?;
                Some(self.view.to_screen(center, [at.x, at.y]))
            };
            let around: Option<Vec<Pos2>> = [(bounds.x0, bounds.y0), (bounds.x1, bounds.y0), (bounds.x1, bounds.y1), (bounds.x0, bounds.y1)]
                .into_iter()
                .map(|(x, y)| corner(x, y))
                .collect();
            if let Some(around) = around {
                painter.add(Shape::closed_line(around, Outline::new(1.5, Theme::of(painter.ctx()).colour(Role::Coarse))));
            }
        }
    }

    /// Let go of the pictures of effects and the textures that are not seen any more.
    fn let_go_of_unseen(&mut self) {
        // The pictures of effects that are no longer seen go.
        let drawn = self.drawn;
        self.through.retain(|_, made| made.used == drawn);
        if let Some(cache) = self.cache.as_mut() {
            cache.keep_cards(|key| self.through.contains_key(&key));
        }
        // Past the budget, the textures drawn longest ago go.
        if self.textures.len() > TEXTURE_BUDGET {
            let mut used: Vec<u64> = self.textures.values().map(|texture| texture.used).collect();
            used.sort_unstable_by(|a, b| b.cmp(a));
            let oldest_kept = used[TEXTURE_BUDGET - 1];
            self.textures.retain(|_, texture| texture.used >= oldest_kept);
        }
    }
}

/// Half the camera's frame, across and down, in the shot's pixels.
fn half_frame(settings: &iskra_model::Settings) -> (f64, f64) {
    (f64::from(settings.width) / 2.0, f64::from(settings.height) / 2.0)
}

/// A whole picture, laid over the camera's frame, or a kept frame over it and the room round it:
/// over what has these `corners` on screen.
fn laid(picture: egui::TextureId, corners: &[Pos2; 4]) -> Shape {
    let mut mesh = egui::Mesh::with_texture(picture);
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    mesh.vertices.extend(corners.iter().zip(uvs).map(|(&pos, [u, v])| Vertex { pos, uv: Pos2::new(u, v), color: Color32::WHITE }));
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    Shape::mesh(mesh)
}
