//! The Select tool and the Cutter: what is selected, its handles, and moving, scaling and cutting it.
//! The sums of a drag are in [`crate::select`].

use std::sync::Arc;

use egui::{Color32, Pos2, Shape, Stroke as Outline};
use iskra_drawing::{Affine, Point, Rect as PixelRect};
use iskra_model::{ArtContent, ArtLayerKind, Layer, LayerId, Shot, SwatchId, Work};
use serde_json::{Value, json};

use super::{CLICK_SLOP, HANDLE_REACH, Placement, Tools, Viewport, draws_vector, facing, paint_turn_cursor, set_handle_cursor, sides, turn_or_skew};
use crate::select::{self, Drag, Handle, Selection};

/// How far above the selection its rotate handle sits, in screen points.
pub(crate) const ROTATE_HANDLE_OFFSET: f32 = 24.0;

/// How near a line, on screen, in points, a click of the Select tool with *Pieces* takes it.
pub(super) const PIECE_REACH: f32 = 6.0;

/// How far from either end of a piece, in the drawing's pixels, its selection stops, short of
/// the lines that cross there; and how far out from its middle line it reaches.
const PIECE_TRIM: f64 = 4.0;

const PIECE_WIDTH: f64 = 2.0;

/// How far apart a flick's ends are at the least, for how long it is: a lasso comes back near
/// where it began, a C round something to a third of its length or so.
const FLICK_OPEN: f64 = 0.45;

impl Viewport {
    /// Where a selection's corners and rotate handle are on screen. `matrix` is the transform of
    /// a drag in progress.
    fn handles(&self, center: Pos2, to_scene: &Affine, rect: PixelRect, matrix: &Affine) -> ([Pos2; 4], Pos2) {
        // On a layer that bones bend, the handles are where the bones carry the corners.
        let on_screen = |p: Point| {
            let p = matrix.apply(p);
            let p = to_scene.apply(self.bend.as_ref().map_or(p, |warp| warp.apply(p)));
            self.view.to_screen(center, [p.x, p.y])
        };
        let corners = select::corners(rect).map(on_screen);
        let top = corners[0] + (corners[1] - corners[0]) / 2.0;
        let outward = (top - on_screen(select::center(rect))).normalized();
        (corners, top + outward * ROTATE_HANDLE_OFFSET)
    }

    /// What the selection in hand takes of the drawings of the other layers on `frame`: each
    /// layer that is seen and can be drawn on, with a drawing painted where the box or the
    /// outline is, with the same box or outline in its own pixels.
    pub(super) fn others_of(&self, shot: &Shot, frame: u32) -> Vec<(Selection, Affine)> {
        let Some(main) = self.selection.as_ref() else { return Vec::new() };
        let parts = main.outlines();
        self.others_across(shot, main.layer, frame)
            .into_iter()
            .filter_map(|(id, across, to_scene)| {
                let layer = shot.layer(id)?;
                let parts: Vec<_> = parts.iter().filter_map(|part| part.transformed(&across)).collect();
                let rect = iskra_model::LassoPart::around(&parts);
                let painted = layer.drawing_at(frame)?.drawing.bounds();
                (!rect.is_empty() && !rect.intersect(&painted).is_empty())
                    .then_some((Selection { layer: id, frame, rect, parts, swatch: main.swatch }, to_scene))
            })
            .collect()
    }

    /// The layers seen beside `main` that can be drawn on, each with what takes the pixels of
    /// `main`'s drawing to its own, and its own to the scene.
    fn others_across(&self, shot: &Shot, main: LayerId, frame: u32) -> Vec<(LayerId, Affine, Affine)> {
        let posed = self.posed(shot);
        let Some(of) = posed.layer(main) else { return Vec::new() };
        let from = Placement::of(&posed, of, frame, self.flat).to_scene;
        let work = self.input.work;
        let shown = |id: LayerId| match work {
            Work::Boards => shot.is_board(id),
            Work::Animation => !shot.is_board(id),
            Work::Whole => true,
        };
        let seen = shot
            .stack()
            .into_iter()
            .filter(|id| *id != main && !shot.hides(*id) && !self.input.hidden.contains(id) && !self.input.fenced.contains(id) && shown(*id));
        seen.filter_map(|id| {
            let layer = posed.layer(id)?;
            let place = Placement::of(&posed, layer, frame, self.flat);
            // From the pixels of the drawing in hand to this one's.
            let across = place.to_pixels?.mul(&from);
            Some((id, across, place.to_scene))
        })
        .collect()
    }

    /// Select the piece `drawing.splitPiece` split off, of `layer` on `frame`, by its middle
    /// line as `result` gives it: a thin outline along it, short of its ends, so that it takes
    /// the piece and not the lines crossing it there.
    pub fn select_piece(&mut self, layer: LayerId, frame: u32, result: &Value) {
        let line: Vec<Point> =
            result["line"].as_array().into_iter().flatten().filter_map(|at| Some(Point::new(at.get(0)?.as_f64()?, at.get(1)?.as_f64()?))).collect();
        // A point a pixel or so apart along it, as a straight line is flattened to its ends.
        let mut line: Vec<Point> = line
            .windows(2)
            .flat_map(|pair| {
                let steps = (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y).ceil().max(1.0) as usize;
                (0..steps).map(move |step| {
                    let t = step as f64 / steps as f64;
                    Point::new(pair[0].x + (pair[1].x - pair[0].x) * t, pair[0].y + (pair[1].y - pair[0].y) * t)
                })
            })
            .chain(line.last().copied())
            .collect::<Vec<_>>();
        line.dedup_by(|a, b| a.x == b.x && a.y == b.y);
        // How far along each point is, and what is kept of it: past the trim at either end.
        let mut along = vec![0.0];
        for pair in line.windows(2) {
            along.push(along.last().copied().unwrap_or(0.0) + (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y));
        }
        let length = along.last().copied().unwrap_or(0.0);
        let trim = PIECE_TRIM.min(length / 3.0);
        let kept: Vec<Point> = line.iter().zip(&along).filter(|(_, at)| **at >= trim && **at <= length - trim).map(|(at, _)| *at).collect();
        let middle = line.get(line.len() / 2).copied();
        let kept = if kept.len() >= 2 { kept } else { middle.into_iter().chain(middle).collect() };
        if kept.is_empty() {
            return;
        }
        // Each side, out from the line square to it; across a dot, as if it went to the right.
        let side = |at: usize, out: f64| {
            let (before, after) = (kept[at.saturating_sub(1)], kept[(at + 1).min(kept.len() - 1)]);
            let (dx, dy) = (after.x - before.x, after.y - before.y);
            let length = dx.hypot(dy);
            let (dx, dy) = if length > 1e-6 { (dx / length, dy / length) } else { (1.0, 0.0) };
            Point::new(kept[at].x - dy * out, kept[at].y + dx * out)
        };
        let mut outline: Vec<Point> = (0..kept.len()).map(|at| side(at, PIECE_WIDTH)).collect();
        outline.extend((0..kept.len()).rev().map(|at| side(at, -PIECE_WIDTH)));
        if let Some(lasso) = iskra_model::Lasso::new(&outline) {
            self.selection = Some(Selection::of_lasso(layer, frame, lasso));
        }
    }

    /// A transform of the selection in hand, `params`, as one step with the same done to what
    /// it takes of the other layers' drawings: the matrix taken to each one's pixels. Their
    /// selections go where it takes them.
    pub(super) fn with_others(&mut self, shot: &Shot, params: Value, frame: u32) -> (&'static str, Value) {
        let posed = self.posed(shot);
        let main = posed.layer(LayerId(params["layer"].as_u64().unwrap_or_default())).map(|layer| Placement::of(&posed, layer, frame, self.flat).to_scene);
        let matrix = params["matrix"].as_array().map(|m| m.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
        let (Some(main), Some(Ok(m))) = (main, matrix.map(<[f64; 6]>::try_from)) else { return ("drawing.transform", params) };
        // In the scene, what the matrix does in the drawing in hand.
        let Some(back) = main.inverse() else { return ("drawing.transform", params) };
        let moved = main.mul(&Affine { m }).mul(&back);
        let mut commands = vec![json!({ "id": "drawing.transform", "params": params.clone() })];
        // The selection in hand lands as its box or outline is moved, round what all of them
        // took, and not round what it moved of its own drawing alone.
        if let Some(main) = &self.selection {
            self.carried = Some((main.outlines().iter().filter_map(|part| part.transformed(&Affine { m })).collect(), main.swatch));
        }
        for (other, to_scene) in &mut self.also {
            let Some(to_pixels) = to_scene.inverse() else { continue };
            let mut one = other.params();
            let across = to_pixels.mul(&moved).mul(to_scene);
            (one["matrix"], one["artLayer"], one["protect"]) = (json!(across.m), params["artLayer"].clone(), params["protect"].clone());
            if let Some(every) = params.get("everyDrawing") {
                one["everyDrawing"] = every.clone();
            }
            commands.push(json!({ "id": "drawing.transform", "params": one }));
            other.parts = other.parts.iter().filter_map(|part| part.transformed(&across)).collect();
            other.rect = iskra_model::LassoPart::around(&other.parts);
        }
        self.also.retain(|(other, _)| !other.rect.is_empty());
        ("edit.batch", json!({ "commands": commands, "title": "Transform Selection" }))
    }

    /// Where the selection in hand lands after a transform of it with the other layers': round
    /// its box or outline, moved.
    pub fn landed_with_others(&self) -> Value {
        let rect = self.carried.as_ref().map_or(PixelRect::EMPTY, |(parts, _)| iskra_model::LassoPart::around(parts));
        json!([rect.x0, rect.y0, rect.x1, rect.y1])
    }

    /// The Cutter tool: an outline drawn by hand, or a box dragged out, across lines. Let go,
    /// the lines are cut along its edge and what is inside goes; with Alt it is kept apart,
    /// and selected for the Select tool to move.
    pub(super) fn cutter_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shot: Option<&Shot>,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        panning: bool,
    ) -> Option<(&'static str, Value)> {
        let (layer, place) = current?;
        let pixels = place.to_pixels?;
        let (center, view, bend) = (response.rect.center(), self.view, self.bend.clone());
        let to_pixels = |pos: Pos2| {
            let [x, y] = view.to_scene(center, pos);
            let at = pixels.apply(Point::new(x, y));
            bend.as_ref().map_or(at, |warp| warp.undo(at))
        };
        if !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let now = to_pixels(response.interact_pointer_pos()?);
            match (&mut self.marquee, &mut self.lassoing) {
                (Some(marquee), _) => marquee.1 = now,
                (_, Some(outline)) => {
                    // A point of the outline for every point or so the pen goes on the screen.
                    let apart = 1.5 / (place.scale() * f64::from(view.zoom)).max(1e-9);
                    if outline.last().is_none_or(|last| (last.x - now.x).hypot(last.y - now.y) >= apart) {
                        outline.push(now);
                    }
                }
                _ if tools.cut_box => self.marquee = Some((now, now)),
                _ => self.lassoing = Some(vec![now]),
            }
            return None;
        }
        // What is inside is kept, selected, to be changed or deleted; with Alt it is taken away.
        let keep = !ui.input(|i| i.modifiers.alt);
        // On vector art, an outline that encloses next to nothing is a flick across lines.
        if let Some(outline) = self.lassoing.as_ref().filter(|outline| draws_vector(layer, tools) && is_flick(outline)) {
            let (outline, frame) = (outline.clone(), tools.frame);
            self.lassoing = None;
            let flick = |layer: LayerId, across: &Affine| {
                let points: Vec<[f64; 2]> = outline.iter().map(|at| across.apply(*at)).map(|at| [at.x, at.y]).collect();
                json!({
                    "layer": layer.0, "frame": frame, "points": points, "artLayer": tools.selected_art(), "protect": self.protect, "cap": tools.cut_cap,
                    "everyDrawing": tools.all_drawings,
                })
            };
            let mut flicks = vec![flick(layer.id, &Affine::IDENTITY)];
            if let Some(shot) = shot.filter(|_| tools.all_layers) {
                let others = self.others_across(shot, layer.id, frame).into_iter();
                let drawn = others.filter(|(id, ..)| shot.layer(*id).is_some_and(|other| other.drawing_at(frame).is_some()));
                flicks.extend(drawn.map(|(id, across, _)| flick(id, &across)));
            }
            return (outline.len() > 1).then(|| cut_all("drawing.cutFlick", flicks));
        }
        let cut = match (self.marquee.take(), self.lassoing.take()) {
            (Some((from, to)), _) => select::marquee(from, to).map(|rect| Selection::of(layer.id, tools.frame, rect)),
            (_, Some(outline)) => iskra_model::Lasso::new(&outline).map(|lasso| Selection::of_lasso(layer.id, tools.frame, lasso)),
            _ => None,
        }?;
        let along = |cut: &Selection| {
            let mut params = cut.params();
            (params["artLayer"], params["protect"], params["keep"], params["cap"], params["everyDrawing"]) =
                (json!(tools.selected_art()), json!(self.protect), json!(keep), json!(tools.cut_cap), json!(tools.all_drawings));
            params
        };
        let mut cuts = vec![along(&cut)];
        // With *Select All Layers*, the same edge in each other layer's drawing that it crosses.
        if let Some(shot) = shot.filter(|_| tools.all_layers) {
            let outlines = cut.outlines();
            for (id, across, _) in self.others_across(shot, layer.id, tools.frame) {
                let Some(painted) = shot.layer(id).and_then(|other| other.drawing_at(tools.frame)).map(|entry| entry.drawing.bounds()) else { continue };
                let parts: Vec<_> = outlines.iter().filter_map(|part| part.transformed(&across)).collect();
                let rect = iskra_model::LassoPart::around(&parts);
                if !rect.is_empty() && !rect.intersect(&painted).is_empty() {
                    cuts.push(along(&Selection { layer: id, frame: tools.frame, rect, parts, swatch: None }));
                }
            }
        }
        // Kept apart, it is selected, to be moved: what was kept of the drawing in hand.
        if keep {
            (self.selection, self.output.cut_kept) = (Some(cut), true);
        }
        Some(cut_all("drawing.cutAlong", cuts))
    }

    /// Which handle of a selection round `rect` a press at `pos` on screen takes: a corner, the
    /// middle of a side, the handle above, then just outside a corner, which turns as the
    /// handle above does, and a side between its handles, which skews. `None` elsewhere.
    fn selection_hit(&self, center: Pos2, to_scene: &Affine, rect: PixelRect, pos: Pos2) -> Option<Handle> {
        let (corners, rotate) = self.handles(center, to_scene, rect, &Affine::IDENTITY);
        let near = |handle: Pos2| (handle - pos).length() <= HANDLE_REACH;
        let corner = corners.iter().position(|&c| near(c)).map(Handle::Corner);
        let side = || sides(&corners).iter().position(|&c| near(c)).map(Handle::Side);
        corner.or_else(side).or(near(rotate).then_some(Handle::Rotate)).or_else(|| turn_or_skew(&corners, pos, true))
    }

    /// The Select tool: drag out a rectangle, or drag the selection or one of its handles.
    pub(super) fn select_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        current: Option<(&Layer, Placement)>,
        tools: &Tools,
        panning: bool,
    ) -> Option<(&'static str, Value)> {
        let (layer, place) = current?;
        let pixels = place.to_pixels?;
        let (center, view) = (response.rect.center(), self.view);
        // A flip or a turn from the buttons: one step, as a drag let go is.
        if let Some(matrix) = self.operation.take().filter(|_| self.drag.is_none()) {
            let selection = self.selection.clone().filter(|selection| selection.layer == layer.id)?;
            return Some(self.transformed(&selection, matrix, tools));
        }
        // On a layer that bones bend, the pointer is taken back through the bend: what is
        // selected is the part of the drawing that is seen under it.
        let bend = self.bend.clone();
        let to_pixels = |pos: Pos2| {
            let [x, y] = view.to_scene(center, pos);
            let at = pixels.apply(Point::new(x, y));
            bend.as_ref().map_or(at, |warp| warp.undo(at))
        };
        // The pointer says what a press would take: a turn, or a skew along a side.
        let pointed = response.hover_pos().filter(|_| !panning && self.combining.is_none());
        let rect = self.selection.as_ref().map(|selection| selection.rect);
        let hovered = pointed.zip(rect).and_then(|(pos, rect)| self.selection_hit(center, &place.to_scene, rect, pos));
        if let (None, Some(Handle::Rotate), Some(pos), Some(rect)) = (&self.drag, hovered, pointed, rect) {
            let (corners, rotate) = self.handles(center, &place.to_scene, rect, &Affine::IDENTITY);
            self.turn_facing = facing(&corners, pos, Some(rotate));
        }
        // Inside the selection, the pointer moves it.
        let inside = pointed.zip(rect).is_some_and(|(pos, rect)| {
            let at = to_pixels(pos);
            rect.contains(at.x.floor() as i32, at.y.floor() as i32)
        });
        self.hover_handle = self.drag.as_ref().map(|drag| drag.handle).or(hovered).or(inside.then_some(Handle::Move));
        set_handle_cursor(ui.ctx(), self.hover_handle);
        if !panning && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let pos = response.interact_pointer_pos()?;
            let now = to_pixels(pos);
            if self.drag.is_none() && self.marquee.is_none() && self.lassoing.is_none() {
                // The press: on a handle, inside the selection, or somewhere else.
                let hit = self.selection.as_ref().and_then(|s| {
                    let handle = self.selection_hit(center, &place.to_scene, s.rect, pos);
                    handle.or(s.rect.contains(now.x.floor() as i32, now.y.floor() as i32).then_some(Handle::Move))
                });
                // With Shift what is selected next is added to the selection, with Alt it is
                // taken from it: the press then starts that, wherever it is, but for Shift
                // inside the selection, which moves it held to one way, and on a corner or a
                // side, which scales it both ways alike.
                let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
                let held = matches!(hit, Some(Handle::Move | Handle::Corner(_) | Handle::Side(_)));
                self.combining = if alt { Some(true) } else { (shift && !held).then_some(false) };
                self.combining = self.combining.filter(|_| self.selection.is_some());
                let hit = hit.filter(|_| self.combining.is_none());
                match (hit, &self.selection, layer.drawing_at(tools.frame)) {
                    (Some(handle), Some(selection), Some(drawing)) => {
                        let placed = layer.media.is_some();
                        self.drag = Some(Drag::new(handle, now, &drawing.drawing, &selection.picked(&self.protect), tools.selected_art(), placed));
                        self.drag_axis = (pos, None);
                    }
                    // A new selection, or more or less of the one there is: an outline drawn
                    // by hand, or a rectangle dragged out.
                    _ if tools.lasso => self.lassoing = Some(vec![now]),
                    _ => self.marquee = Some((now, now)),
                }
            }
            if let (Some(drag), Some(selection)) = (&mut self.drag, &self.selection) {
                // With Shift, the selection moves only across or only up and down the screen,
                // the way the pointer went more once the drag began, as a peg does.
                let (from, axis) = &mut self.drag_axis;
                let went = pos - *from;
                let now = match drag.handle == Handle::Move && went.length() >= CLICK_SLOP && ui.input(|i| i.modifiers.shift) {
                    true => match *axis.get_or_insert(usize::from(went.y.abs() > went.x.abs())) {
                        0 => to_pixels(Pos2::new(pos.x, from.y)),
                        _ => to_pixels(Pos2::new(from.x, pos.y)),
                    },
                    false => now,
                };
                // With Shift, a corner or a side scales both ways alike.
                let even = matches!(drag.handle, Handle::Corner(_) | Handle::Side(_)) && ui.input(|i| i.modifiers.shift);
                drag.update(selection.rect, now, even);
            }
            if let Some(marquee) = &mut self.marquee {
                marquee.1 = now;
            }
            // A point of the outline for every point or so the pen goes on the screen.
            let apart = 1.5 / (place.scale() * f64::from(view.zoom)).max(1e-9);
            if let Some(outline) = self.lassoing.as_mut().filter(|outline| outline.last().is_none_or(|last| (last.x - now.x).hypot(last.y - now.y) >= apart)) {
                outline.push(now);
            }
            return None;
        }
        // The button is up: a dragged-out rectangle becomes the selection, a dragged handle a command.
        // What was there is added to or taken from, if Shift or Alt was held, or else replaced.
        let combining = self.combining.take().zip(self.selection.clone());
        let made = self.marquee.is_some();
        if let Some((from, to)) = self.marquee.take() {
            // A press that barely moved on screen is a click: it only drops the selection.
            let on_screen = ((to.x - from.x).hypot(to.y - from.y) * place.scale()) as f32 * view.zoom;
            let rect = select::marquee(from, to).filter(|_| on_screen >= CLICK_SLOP);
            self.selection = match (rect, &combining) {
                (Some(rect), Some((subtract, had))) => iskra_model::Lasso::of_rect(rect).and_then(|more| had.with(more, *subtract)),
                // With Shift or Alt, a click leaves the selection as it is.
                (None, Some((_, had))) => Some(had.clone()),
                (rect, None) => rect.map(|rect| Selection::of(layer.id, tools.frame, rect)),
            };
        }
        // And so does the inside of an outline, closed from where it ends to where it began.
        let outlined = self.lassoing.take();
        if let Some(outline) = &outlined {
            self.close_outline(outline, combining.clone(), layer.id, tools.frame);
        }
        if made || outlined.is_some() {
            self.fit_to_shapes(layer, tools.frame, tools.selected_art());
        }
        let (drag, selection) = (self.drag.take()?, self.selection.clone()?);
        if drag.matrix == Affine::IDENTITY {
            return None;
        }
        let command = self.transformed(&selection, drag.matrix, tools);
        self.dropped = Some(drag);
        Some(command)
    }

    /// The command that moves, scales or turns what `selection` takes by `matrix`: of every
    /// drawing of the layer with *Select All Drawings*.
    fn transformed(&mut self, selection: &Selection, matrix: Affine, tools: &Tools) -> (&'static str, Value) {
        let mut params = selection.params();
        (params["matrix"], params["artLayer"], params["protect"]) = (json!(matrix.m), json!(tools.selected_art()), json!(self.protect));
        if tools.all_drawings {
            params["everyDrawing"] = json!(true);
        }
        // Where it lands, the selection is of the same swatch, inside the same outlines, moved.
        let moved = selection.parts.iter().filter_map(|part| part.transformed(&matrix)).collect();
        self.carried = Some((moved, selection.swatch));
        ("drawing.transform", params)
    }

    /// On vector art, a selection's handles round the whole shapes it takes, not round the box
    /// or the outline that was drawn, which stays what decides which shapes those are: it is
    /// kept as the selection's outline. On pixels, or where it takes nothing, it is as it was.
    /// Select the surface `id` of the art layer `kind` of `layer`'s drawing on `frame`, whole, as
    /// *Shapes* takes a shape: by a pixel only it covers of the art layers `reach` takes, the
    /// handles fitted round it. The Select tool's *Pieces* on a surface.
    pub fn select_surface(&mut self, layer: &Layer, frame: u32, kind: ArtLayerKind, id: iskra_model::ShapeId, reach: iskra_model::ArtReach) {
        let Some(entry) = layer.drawing_at(frame) else { return };
        let vector = |of: ArtLayerKind| match entry.drawing.layer(of).map(|art| &art.content) {
            Some(ArtContent::Vector(vector)) => Some(vector),
            _ => None,
        };
        let Some(art) = vector(kind) else { return };
        let Some(index) = art.shapes().iter().position(|shape| shape.id == id) else { return };
        let others: Vec<&iskra_model::VectorArt> =
            ArtLayerKind::ALL.iter().filter(|other| **other != kind && reach.takes(**other)).filter_map(|other| vector(*other)).collect();
        let Some((x, y)) = art.own_pixel(index, &others) else { return };
        let Some(lasso) = iskra_model::Lasso::of_rect(PixelRect::new(x, y, x + 1, y + 1)) else { return };
        self.selection = Some(Selection::of_lasso(layer.id, frame, lasso));
        self.fit_to_shapes(layer, frame, reach);
    }

    pub(super) fn fit_to_shapes(&mut self, layer: &Layer, frame: u32, art: iskra_model::ArtReach) {
        let Some(selection) = self.selection.clone().filter(|selection| selection.layer == layer.id && selection.frame == frame) else { return };
        let Some(entry) = layer.drawing_at(frame) else { return };
        let arts: Vec<&ArtContent> = entry.drawing.art_layers.iter().filter(|of| art.takes(of.kind)).map(|of| &of.content).collect();
        if arts.is_empty() || !arts.iter().all(|content| content.is_vector()) {
            return;
        }
        let picked = selection.picked(&self.protect);
        let taken = arts.iter().fold(PixelRect::EMPTY, |around, content| match content {
            ArtContent::Vector(vector) => around.union(&vector.extract_picked(&picked).raster().bounds()),
            _ => around,
        });
        if taken.is_empty() || taken == selection.rect {
            return;
        }
        let mut parts = selection.parts.clone();
        if parts.is_empty() {
            let Some(drawn) = iskra_model::Lasso::of_rect(selection.rect) else { return };
            parts.push(iskra_model::LassoPart { lasso: Arc::new(drawn), subtract: false });
        }
        self.selection = Some(Selection { rect: taken, parts, ..selection });
    }

    /// The selection's drag that shows: the one under way, or the one let go on this frame.
    pub(super) fn dragging(&self) -> Option<&Drag> {
        self.drag.as_ref().or(self.dropped.as_ref())
    }

    /// The inside of an outline, closed from where it ends to where it began, is the
    /// selection: or with `combining` is added to the one there was, or taken from it.
    fn close_outline(&mut self, outline: &[Point], combining: Option<(bool, Selection)>, layer: LayerId, frame: u32) {
        let lasso = iskra_model::Lasso::new(outline).filter(|lasso| lasso.bounds().width() >= 2 && lasso.bounds().height() >= 2);
        self.selection = match (lasso, &combining) {
            (Some(lasso), Some((subtract, had))) => had.with(lasso, *subtract),
            (None, Some((_, had))) => Some(had.clone()),
            (lasso, None) => lasso.map(|lasso| Selection::of_lasso(layer, frame, lasso)),
        };
    }

    /// Select what `swatch` painted on the drawing `layer` shows on `frame`, on every art
    /// layer or the `only` one: the selection is around all of it, and of that swatch alone.
    /// Says whether anything is painted with it there.
    pub fn select_swatch(&mut self, layer: &Layer, frame: u32, swatch: SwatchId, only: iskra_model::ArtReach) -> bool {
        let Some(entry) = layer.drawing_at(frame) else { return false };
        let of = entry.drawing.art_layers.iter().filter(|art| only.takes(art.kind));
        let around = of.fold(PixelRect::EMPTY, |around, art| match art.content.indexed() {
            Some(surface) => {
                let picked = iskra_model::Picked { swatch: Some(swatch), ..iskra_model::Picked::all(surface.bounds()) };
                around.union(&surface.extract_picked(&picked).bounds())
            }
            None => around,
        });
        self.selection = (!around.is_empty()).then(|| Selection { swatch: Some(swatch), ..Selection::of(layer.id, frame, around) });
        self.selection.is_some()
    }

    /// The selection, with what it takes of the other layers' drawings: to be put back as it
    /// was when an undo or a redo goes back to where it was.
    pub(crate) fn selection_kept(&self) -> (Option<Selection>, Vec<(Selection, Affine)>) {
        (self.selection.clone(), self.also.clone())
    }

    pub(crate) fn put_selection_back(&mut self, (selection, also): (Option<Selection>, Vec<(Selection, Affine)>)) {
        (self.selection, self.also, self.drag, self.dropped) = (selection, also, None, None);
    }

    /// The selection is now `rect` (`[x0, y0, x1, y1]`, as a command returned it): where a
    /// transformed selection landed, or what was pasted.
    pub fn select(&mut self, layer: LayerId, frame: u32, rect: &Value) {
        let side = |i: usize| rect.get(i).and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
        let (Some(x0), Some(y0), Some(x1), Some(y1)) = (side(0), side(1), side(2), side(3)) else { return };
        let rect = PixelRect::new(x0, y0, x1, y1);
        let (parts, swatch) = self.carried.take().unwrap_or_default();
        self.selection = (!rect.is_empty()).then_some(Selection { layer, frame, rect, parts, swatch });
    }

    /// The outline of a rectangle of the drawing in hand, on screen: its four corners, or on a
    /// layer that bones bend its sides in short pieces, each where the bones carry it, so that
    /// the outline lies on what it selects.
    fn outlined(&self, center: Pos2, to_scene: &Affine, rect: PixelRect, matrix: &Affine) -> Vec<Pos2> {
        let corners = select::corners(rect);
        let Some(warp) = &self.bend else { return self.handles(center, to_scene, rect, matrix).0.to_vec() };
        const PIECES: usize = 12;
        let along = (0..4).flat_map(|side| {
            let (from, to) = (corners[side], corners[(side + 1) % 4]);
            (0..PIECES).map(move |piece| {
                let part = piece as f64 / PIECES as f64;
                Point::new(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part)
            })
        });
        along
            .map(|p| {
                let p = to_scene.apply(warp.apply(matrix.apply(p)));
                self.view.to_screen(center, [p.x, p.y])
            })
            .collect()
    }

    /// Outline the selection, with its handles, or the rectangle being dragged out. `place` is
    /// where the layer the selection is on sits.
    pub(super) fn paint_selection(&self, painter: &egui::Painter, place: Option<Placement>) {
        let Some(place) = place.map(|place| place.to_scene) else { return };
        let center = painter.clip_rect().center();
        let outline = |points: &[Pos2]| {
            painter.add(Shape::closed_line(points.to_vec(), Outline::new(1.0, Color32::from_gray(30))));
        };
        if let Some((from, to)) = self.marquee {
            let rect = PixelRect::new(from.x.min(to.x) as i32, from.y.min(to.y) as i32, from.x.max(to.x) as i32, from.y.max(to.y) as i32);
            outline(&self.outlined(center, &place, rect, &Affine::IDENTITY));
        }
        // A point of the drawing on screen, moved by `matrix` first and bent as the layer is.
        let seen = |at: Point, matrix: &Affine| {
            let moved = matrix.apply(at);
            let p = place.apply(self.bend.as_ref().map_or(moved, |warp| warp.apply(moved)));
            self.view.to_screen(center, [p.x, p.y])
        };
        if let Some(drawn) = self.lassoing.as_ref().filter(|drawn| drawn.len() > 1) {
            outline(&drawn.iter().map(|at| seen(*at, &Affine::IDENTITY)).collect::<Vec<_>>());
        }
        let Some(selection) = &self.selection else { return };
        let matrix = self.dragging().map_or(Affine::IDENTITY, |d| d.matrix);
        // What is selected of the other layers' drawings, fainter, moved as the drag has it.
        let moved = place.inverse().map_or(Affine::IDENTITY, |back| place.mul(&matrix).mul(&back));
        for (other, to_scene) in &self.also {
            let on_screen = |at: &Point| {
                let p = moved.apply(to_scene.apply(*at));
                self.view.to_screen(center, [p.x, p.y])
            };
            for part in &other.parts {
                let points: Vec<Pos2> = part.lasso.points().iter().map(on_screen).collect();
                painter.add(Shape::closed_line(points, Outline::new(1.0, Color32::from_gray(30))));
            }
        }
        // Once made, the selection is shown by its box and handles alone, not by the rectangle
        // or the outline it was drawn with (the user's of 2026-10-27).
        let (corners, rotate) = self.handles(center, &place, selection.rect, &matrix);
        outline(&self.outlined(center, &place, selection.rect, &matrix));
        let top = corners[0] + (corners[1] - corners[0]) / 2.0;
        painter.line_segment([top, rotate], Outline::new(1.0, Color32::from_gray(30)));
        painter.circle(rotate, 4.5, Color32::WHITE, Outline::new(1.0, Color32::from_gray(30)));
        #[cfg(test)]
        {
            *self.side_handles.borrow_mut() = sides(&corners).to_vec();
        }
        for corner in corners.into_iter().chain(sides(&corners)) {
            painter.rect(
                egui::Rect::from_center_size(corner, egui::vec2(7.0, 7.0)),
                0.0,
                Color32::WHITE,
                Outline::new(1.0, Color32::from_gray(30)),
                egui::StrokeKind::Middle,
            );
        }
        // Where a press turns the selection, the pointer is a curved arrow.
        if let (Some(Handle::Rotate), Some(at)) = (self.hover_handle, self.pointer) {
            paint_turn_cursor(painter, at, self.turn_facing);
        }
    }
}

/// One cut, or a cut of several layers' drawings as one step.
fn cut_all(id: &'static str, mut cuts: Vec<Value>) -> (&'static str, Value) {
    if cuts.len() == 1 {
        return (id, cuts.remove(0));
    }
    let commands: Vec<Value> = cuts.into_iter().map(|params| json!({ "id": id, "params": params })).collect();
    ("edit.batch", json!({ "commands": commands, "title": "Cut" }))
}

/// The middles of the sides of a box whose `corners` are clockwise from the top left: the
/// top's first, clockwise.
/// Whether the way the pointer went, in pixels, is a flick and not an outline round
/// something: what it would enclose is small for how long it is, or it ends far from where it
/// began, as an outline round something does not, however it bends on the way.
pub(super) fn is_flick(outline: &[Point]) -> bool {
    let length: f64 = outline.windows(2).map(|pair| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y)).sum();
    let twice: f64 = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
    let open = match (outline.first(), outline.last()) {
        (Some(first), Some(last)) => (last.x - first.x).hypot(last.y - first.y) >= length * FLICK_OPEN,
        _ => false,
    };
    open || (twice / 2.0).abs() <= length * length * 0.02
}

/// All of the drawing `layer` shows on `frame`, as a selection: what is painted on it, or on
/// its art layer `art` alone. `None` where nothing is.
pub(super) fn whole(layer: &Layer, frame: u32, art: iskra_model::ArtReach) -> Option<Selection> {
    let drawing = &layer.drawing_at(frame)?.drawing;
    let taken = drawing.art_layers.iter().filter(|of| art.takes(of.kind));
    let rect = taken.fold(PixelRect::EMPTY, |around, of| around.union(&of.content.bounds()));
    (!rect.is_empty()).then(|| Selection::of(layer.id, frame, rect))
}
