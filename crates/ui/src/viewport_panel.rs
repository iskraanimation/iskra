//! The viewport as the app runs it: what it is told each frame, and what is done with what comes
//! of it. The viewport itself, what it draws and what the tools do in it, is in `viewport.rs`.

use iskra_model::{ArtLayerKind, LayerId, Work};
use serde_json::json;

use crate::dock::Page;
use crate::viewport::{Click, Found, Tool, ViewportInput, ViewportOutput};
use crate::{IskraApp, prefs, text_tool, timeline};

/// How far ahead of the playhead the viewport gets frames ready while playing: half a second
/// at 24 frames a second.
const FRAMES_AHEAD: u32 = 12;

impl IskraApp {
    /// The viewport, with what it is told, and what is done with what comes of it.
    pub(crate) fn viewport_panel(&mut self, ui: &mut egui::Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, self.surround());
        // Between shots there is nothing to draw on.
        let layer = self.layer.filter(|_| !self.in_gap);
        // What is chosen for drawing by is kept with the preferences.
        self.prefs.colour_art = self.tools.art == ArtLayerKind::ColourArt;
        (self.prefs.shown_art, self.prefs.shown_art_all) = (self.display.shown_art, self.display.shown_art_all);
        let display = &self.display;
        let (line_art_only, outline, mode) = (display.line_art_only, display.outline, display.mode);
        self.prefs.onion =
            prefs::OnionCounts { before: display.before, after: display.after, opacity: display.opacity, line_art_only, outline, mode, place: display.place };
        self.prefs.free_colour = self.tools.free;
        self.prefs.brush_surface = self.tools.surface;
        self.prefs.peg_select = self.tools.peg_select;
        self.burn_what_is_shown();
        let input = self.viewport_input(ui.ctx(), layer);
        // The Export page looks through the pass picked in its bar, by its name, in whichever
        // shot is under the playhead; elsewhere, a pass is not looked through.
        let shot = self.shot().cloned();
        let pass_of = |name: &String| shot.as_ref().and_then(|shot| shot.pass_named(name)).map(|pass| pass.id);
        if self.page == Page::Export {
            self.viewport.viewing = self.export_pass.as_ref().and_then(pass_of);
        } else if self.viewport.viewing.is_some_and(|id| shot.as_ref().is_some_and(|shot| shot.passes().any(|pass| pass.id == id))) {
            self.viewport.viewing = None;
        }
        self.tools.picked_frames = self.timeline.frames.filter(|frames| Some(frames.layer) == layer).map(|frames| [frames.first, frames.last]);
        // Gone back or forth through the history to where a selection was moved from or
        // to, the selection is as it was there.
        self.mend_piece(false);
        let state = self.session.history().current();
        if state != self.shown_state
            && let Some(kept) = self.selection_at.get(&state)
        {
            self.viewport.put_selection_back(kept.clone());
        }
        self.shown_state = state;
        // The Export page's player is only looked at: it follows no layer, whatever the
        // switch says, which stays as it is for the other pages.
        let follow = self.display.follow;
        self.display.follow &= self.page != Page::Export;
        // Taken apart with nothing passed over: one more in it does not compile until it is
        // said here what is done with it.
        let ViewportOutput { command, click, found, cut_kept, path_key, painted, cache_short } =
            self.viewport.show(ui, input, &self.session, layer, self.target_peg(), &self.tools, &self.brushes.in_hand, &mut self.display, self.stylus.sample());
        #[cfg(test)]
        crate::tests::recorder::record("given back", |to| {
            write!(to, "{command:?} {click:?} {found:?} {cut_kept} {path_key:?} {} {cache_short:?}", painted.is_some())
        });
        self.switches.short = cache_short;
        // A drawings control dragged narrows the Drawing Substitution panel to its group.
        if let Some(("control.set", params)) = &command {
            self.narrow_to_drawings(params["control"].as_u64().map(iskra_model::PoseControlId));
        }
        self.display.follow = follow;
        // A swatch picked while a box is typed in colours it.
        if let Some(e) = self.viewport.text.editing.filter(|_| self.tools.swatch != self.text_swatch && self.tools.tool == Tool::Text) {
            let params = json!({ "layer": e.layer.0, "drawing": e.drawing.0, "box": e.index, "format": { "swatch": self.tools.swatch }, "newStep": true });
            self.run("text.setFormat", params);
        }
        self.text_swatch = self.tools.swatch;
        // Another tool taken lets go of the box the Text tool typed in, deleted if empty.
        if self.tools.tool != Tool::Text
            && let Some(editing) = self.viewport.text.editing
            && let Some(layer) = self.session.project().layer(editing.layer).cloned()
            && let Some((id, params)) = self.viewport.text.let_go(&layer)
        {
            self.run(id, params);
        }
        match found {
            // The Eyedropper found a swatch: it is in hand, with the tool that was before.
            Some(Found::Swatch(swatch)) => self.pick_swatch(swatch),
            // On free colour it found a colour, which is painted there in place of a swatch's.
            Some(Found::Colour(colour)) => {
                self.tools.free = Some(colour);
                self.tools.tool = self.picking_from.take().filter(|tool| matches!(tool, Tool::Brush | Tool::Shape)).unwrap_or(Tool::Brush);
            }
            None => {}
        }
        // The Transform tool clicked on a drawing: its layer is the one in hand, and the
        // tool is on the peg that carries it.
        if let Some(Click::Layer { layer, more, bones }) = click {
            // With *Peg Selection*, the nearest peg above the drawing in place of its layer;
            // clicked again, the one above that. Bones clicked are selected themselves.
            let peg = if bones.is_some() { None } else { self.clicked_peg(layer) };
            if let Some(peg) = peg {
                if more {
                    let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
                    self.picked.extend(in_hand);
                    if !self.picked.remove(&peg.0) {
                        self.picked.insert(peg.0);
                    }
                    self.let_go_if_none_picked();
                } else {
                    (self.layer, self.peg, self.picked) = (None, Some(peg), [peg.0].into());
                }
            } else if more {
                // With Shift it is picked beside what is in hand, or let go if it was:
                // the tool then moves them together.
                let in_hand = self.peg.map(|peg| peg.0).or(self.layer.map(|layer| layer.0));
                self.picked.extend(in_hand);
                if !self.picked.remove(&layer.0) {
                    self.picked.insert(layer.0);
                }
                self.let_go_if_none_picked();
            } else {
                // Bones are picked alone, as by their node, with the layer in hand for the tools.
                (self.layer, self.peg, self.picked) = (Some(layer), None, [bones.map_or(layer.0, |bones| bones.0)].into());
                self.bones_in_hand = bones.map(|bones| (bones, layer));
            }
        }
        // The Cutter kept what it cut apart, selected: the Select tool moves it.
        if cut_kept {
            self.tools.tool = Tool::Select;
        }
        // And where nothing is drawn: what is selected is let go.
        if click == Some(Click::Nothing) {
            self.deselect();
        }
        // A keyframe's square on the motion path was clicked.
        // It is picked on the Animation timeline, alone, as a click on its mark there does;
        // the playhead stays where it is (the user's word, 2026-12-23).
        if let Some((peg, key)) = path_key.filter(|_| self.page != Page::Storyboard) {
            self.timeline.picked_keys = vec![(timeline::Keyed::Peg(peg, None), key)];
        }
        // A stroke the viewport painted already is offered with its command.
        if let Some(painted) = painted {
            self.session.offer_painted(painted);
        }
        // Another piece split off: the one before, untouched, is mended first.
        if matches!(&command, Some(("drawing.splitPiece", _))) {
            self.mend_piece(true);
        }
        let (before, kept) = (self.session.history().current(), self.viewport.selection_kept());
        let result = command.and_then(|(id, params)| Some((id, self.run_for(id, self.animated(id, params))?)));
        self.session.forget_painted();
        let moved = matches!(&result, Some(("drawing.transform", _))) || matches!(&result, Some(("edit.batch", _)) if self.tools.tool == Tool::Select);
        if let Some((id, mut result)) = result {
            match (id, self.layer) {
                // The selection follows what it moved.
                ("drawing.transform", Some(layer)) => self.viewport.select(layer, self.tools.frame, &result["rect"]),
                // With the other layers' drawings, the one in hand's is the first.
                ("edit.batch", Some(layer)) if self.tools.tool == Tool::Select => {
                    let landed = self.viewport.landed_with_others();
                    self.viewport.select(layer, self.tools.frame, &landed);
                }
                // The mixer brush carries on what the stroke left on it.
                ("drawing.mix", _) => self.viewport.carries = serde_json::from_value(result["state"].take()).unwrap_or_default(),
                // The piece of a line the Select tool split off is selected.
                ("drawing.splitPiece", Some(layer)) if !result.is_null() => {
                    let surface = result["surface"].as_bool() == Some(true);
                    let shape = iskra_model::ShapeId(result["shape"].as_u64().unwrap_or(0) as u32);
                    match self.shot().and_then(|shot| shot.layer(layer)).cloned().filter(|_| surface) {
                        Some(of) => self.viewport.select_surface(&of, self.tools.frame, self.tools.art, shape, self.tools.selected_art()),
                        None => self.viewport.select_piece(layer, self.tools.frame, &result),
                    }
                    self.piece_cut = self.viewport.selection.clone().map(|piece| (self.session.history().current(), piece));
                }
                // A layer's first bone laid, *Add Bones* is on for the next.
                // The deformer laid is picked: the tool goes on with it.
                ("deformer.new", Some(layer)) if self.tools.tool == Tool::Bones => {
                    self.tools.add_bones = true;
                    self.bones_in_hand = result["id"].as_u64().map(|id| (iskra_model::DeformerId(id), layer));
                }
                // The box the Text tool made is typed in at once.
                ("text.add", Some(layer)) => {
                    let (drawing, index) = (result["drawing"].as_u64().unwrap_or(0), result["box"].as_u64().unwrap_or(0) as usize);
                    self.viewport.text.edit(text_tool::Editing { layer, drawing: iskra_model::DrawingId(drawing), index }, 0, 0);
                }
                _ => {}
            }
        }
        // The selection where it was and where it went, for an undo or a redo to put back.
        let after = self.session.history().current();
        if moved && after != before {
            self.selection_at.insert(before, kept);
            self.selection_at.insert(after, self.viewport.selection_kept());
            self.shown_state = after;
        }
    }

    /// What the viewport is told for this frame, `layer` being the one in hand, none between
    /// shots. Every field is written out, so that one more in [`ViewportInput`] does not compile
    /// until it is said here what it is.
    pub(crate) fn viewport_input(&mut self, ctx: &egui::Context, layer: Option<LayerId>) -> ViewportInput {
        let (on_storyboard, on_export) = (self.page == Page::Storyboard, self.page == Page::Export);
        let (work, fade_boards) = self.work_seen();
        let locked = self.not_drawn_on(layer);
        // What is hidden on the storyboard's rows is hidden in its viewer.
        let (hidden, fenced) = match on_storyboard {
            true => (self.storyboard_view.hidden.clone(), self.storyboard_view.locked.clone()),
            false => (Default::default(), self.locked_layers()),
        };
        // It may read a shot into memory, or let go of one, so it goes before what is of the shot.
        let mixed = self.mixed_picture(ctx);
        // The Particles node picked alone has its emitter drawn.
        let alone = self.picked.iter().next().filter(|_| self.picked.len() == 1).map(|id| iskra_model::EffectId(*id));
        let emitter = alone.filter(|id| self.shot().and_then(|shot| shot.effect(*id)).is_some_and(|effect| effect.kind == iskra_model::PARTICLES));
        // The pegs' keyframes picked on the Animation timeline, marked on the motion path.
        let picked_path_keys = match on_storyboard {
            true => Vec::new(),
            false => self
                .timeline
                .picked_keys
                .iter()
                .filter_map(|(of, frame)| match of {
                    timeline::Keyed::Peg(peg, None | Some(iskra_model::Channel::Position)) => Some((*peg, *frame)),
                    _ => None,
                })
                .collect(),
        };
        // The Export page shows the guides and the mask where they are burned in, and the
        // texts that are, as a render will have them.
        let burn = self.export.settings.burn_in;
        let burned = (on_export && (burn.name || burn.counter)).then(|| {
            let name = self.shot().filter(|_| !self.in_gap).map(|shot| shot.name.clone());
            // Of the film where it is one movie; else of the shot, as its files count.
            let frame = if self.export.film() || self.in_gap { self.film_frame } else { self.tools.frame };
            (burn, name, burn.count(i64::from(frame), self.session.project().settings.frame_rate))
        });
        // While it plays, the viewport gets the next frames ready before they are shown.
        let (frame, frames, looping) = (self.tools.frame, self.shot().map_or(1, |shot| shot.duration.max(1)), self.switches.looping);
        let ahead = |step: u32| if looping { Some((frame + step) % frames) } else { Some(frame + step).filter(|at| *at < frames) };
        ViewportInput {
            // Between shots the film is black, and there is nothing to draw on.
            shot: self.shot.filter(|_| !self.in_gap),
            black: self.in_gap,
            work,
            fade_boards,
            locked,
            hidden,
            fenced,
            look_only: on_export,
            mixed,
            onioned: if self.in_gap { Default::default() } else { self.onion_layers() },
            // The user's choice, kept with the preferences.
            on_card: self.prefs.viewport_on_card,
            recolouring: self.palettes.swatch_edit,
            // A peg being moved in the top or side view is seen moving here too.
            live: self.properties.peg_edit.or(self.top_view.live()).or(self.side_view.live()),
            with_pegs: self.pegs_in_hand(),
            live_bones: self.properties.bones_edit.clone(),
            bones_in_hand: self.bones_in_hand.filter(|(_, layer)| self.layer == Some(*layer)).map(|(bones, _)| bones),
            bones_picked: self.bones_picked(),
            // An effect's number, colour or curves as they are being dragged in Properties.
            live_effect: self.properties.live_effect(),
            emitter,
            control_in_hand: self.picked_control(),
            animate: self.animate(),
            // What is keyed is changed on the Animation and Storyboard pages, not in the
            // Export page's player.
            animating: self.animate() && !on_export,
            picked_path_keys,
            breakdowns: self.prefs.breakdowns,
            // The Storyboard page leaves the other layers' bones out, as boards seldom have them.
            bones_always: !on_storyboard,
            // Nor are the Pose Controls drawn there: they pose the animation, not the boards.
            no_controls: on_storyboard,
            reach_own_only: self.prefs.reach_own_only,
            hide_folds: self.prefs.hide_folds,
            tool_pointers: self.prefs.tool_pointers,
            guides: if on_export && !burn.guides { Vec::new() } else { self.prefs.guides.clone() },
            user_guides: if on_export && !burn.guides { Vec::new() } else { self.prefs.user_guides.clone() },
            aspect_mask: self.prefs.aspect_mask.filter(|_| !on_export || burn.mask),
            // The Unity grid is for drawing by, and is not burned into a render.
            unity_grid: (self.prefs.unity_grid && !on_export).then_some(self.prefs.unity_units),
            // Cut to the camera's frame where it is asked for, and always on the Export page,
            // by the grey round the frame laid over what is outside it.
            clip: self.clipped().then(|| self.surround()),
            burned,
            playing: self.playing.is_some(),
            ahead: if self.playing.is_some() { (1..=FRAMES_AHEAD).filter_map(ahead).collect() } else { Vec::new() },
            divide: self.switches.resolution.divisor(),
        }
    }

    /// Which of the shot is seen (plan §7.2c), and whether its boards are faded: the boards
    /// alone where the film is boarded; all of it where it is animated, with the boards faded.
    fn work_seen(&self) -> (Work, bool) {
        match self.page {
            Page::Storyboard => (Work::Boards, false),
            Page::Export => (self.export.settings.work, false),
            _ if self.prefs.hide_boards => (Work::Animation, true),
            _ => (Work::Whole, true),
        }
    }

    /// The last of what was picked taken away with Shift: nothing is selected then.
    fn let_go_if_none_picked(&mut self) {
        if self.picked.is_empty() {
            self.let_go_of_node();
        }
    }

    /// Why `layer`, the one in hand, is not to be drawn on, where it is not: it is locked or
    /// hidden on the page that is shown, or its art layer in hand is switched off.
    fn not_drawn_on(&self, layer: Option<LayerId>) -> Option<&'static str> {
        let id = layer?;
        let shot = self.shot();
        let board = shot.is_some_and(|shot| shot.is_board(id));
        let locked = match self.page {
            Page::Storyboard if self.storyboard_view.locked.contains(&id) || self.storyboard_view.hidden.contains(&id) => {
                Some("The layer is locked or hidden on its row of the timeline")
            }
            Page::Storyboard => (!board).then_some("An animation layer: it is drawn on on the Animation page"),
            Page::Export => None,
            _ => {
                let is = |what: fn(&iskra_model::Shot, LayerId) -> bool| shot.is_some_and(|shot| what(shot, id));
                if board && !is(|shot, id| shot.unlocked.contains(&id)) {
                    Some("A board, locked here: open the lock on its row in the timeline to draw on it")
                } else if is(|shot, id| shot.locks(id)) {
                    Some("The layer is locked: unlock it on its row of the timeline, or the row of what carries it, to draw on it")
                } else if is(|shot, id| shot.hides(id)) {
                    Some("The layer is hidden: show it on its row of the timeline, or the row of what carries it, to draw on it")
                } else {
                    None
                }
            }
        };
        // Nor is an art layer that is switched off: what was painted on it would not be seen.
        let off = shot.and_then(|shot| shot.layer(id)).is_some_and(|layer| layer.art_off.contains(&self.tools.art));
        locked.or(off.then_some(match self.tools.art {
            ArtLayerKind::LineArt => "The line art is switched off on this layer: switch it on in Properties to draw on it",
            ArtLayerKind::ColourArt => "The colour art is switched off on this layer: switch it on in Properties to draw on it",
            ArtLayerKind::Overart => "The overart is switched off on this layer: switch it on in Properties to draw on it",
        }))
    }
}
