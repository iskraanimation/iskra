//! The parts of the bars over the panels, as the app draws them and answers them. How a bar is laid
//! out is in `bar.rs`.

use egui::Color32;
use iskra_model::ArtLayerKind;
use serde_json::{Value, json};

use crate::dock::{Page, Panel};
use crate::substitution::Substitution;
use crate::theme::Theme;
use crate::{IskraApp, bar, breakdown, buttons, commands, depth, dialogs, export, icons, nodes, prefs, sound, theme, view};

impl IskraApp {
    /// What the bars' Markers and Range set: the storyboard's where the page plays along the
    /// film, the open shot's elsewhere.
    pub(crate) fn bar_marks(&self) -> Option<bar::Marks> {
        let project = self.session.project();
        let (of, frame, markers, range) = match self.on_film() {
            true => {
                let board = self.storyboard.and_then(|id| project.storyboard(id))?;
                (("storyboard", board.id.0), self.film_frame, &board.markers, board.range)
            }
            false => {
                let shot = self.shot()?;
                (("shot", shot.id.0), self.panel_frame(), &shot.markers, shot.range)
            }
        };
        let here = markers.iter().find(|marker| marker.frame == frame).map(|marker| marker.colour);
        Some(bar::Marks { of, frame, here, ranged: range.is_some() })
    }

    /// Run what the parts of the bars asked for while the panel was drawn.
    pub(crate) fn run_bar_asked(&mut self, ctx: &egui::Context) {
        for asked in std::mem::take(&mut self.bar_asked) {
            self.answer_bar(ctx, asked);
        }
    }

    /// Do what a part of a bar asked for.
    pub(crate) fn answer_bar(&mut self, ctx: &egui::Context, asked: bar::Asked) {
        match asked {
            bar::Asked::Command(id) => match commands::command(id) {
                Some(command) if (command.enabled)(self) => (command.run)(self, ctx),
                Some(_) => {}
                None => self.run_script_command(id),
            },
            bar::Asked::Run(id, params) => {
                let made = self.run_for(id, params);
                self.select_made_layer(id, made.as_ref());
            }
            bar::Asked::HoldEvery(every) if self.can_step() => self.step_keys(every),
            bar::Asked::HoldEvery(_) => {}
            bar::Asked::Cycle(kind) if self.picked_cycle().can => self.cycle_picked(kind),
            bar::Asked::Cycle(_) => {}
        }
    }

    /// Whether a part of a panel's bar is of use on the page that is showing. The Storyboard
    /// page shows a shot's main display alone, and has no choice of display.
    pub(crate) fn bar_part_here(&self, panel: Panel, part: &str) -> bool {
        match (panel, part) {
            // The Export page looks through passes, not displays; and its film has a duration.
            (Panel::Viewport, "display") => !matches!(self.page, Page::Storyboard | Page::Export),
            (Panel::Viewport, "pass" | "burn" | "duration") => self.page == Page::Export,
            // The Export page's player is only looked at; what it burns in is its own.
            (Panel::Viewport, "follow" | "onion" | "guides" | "clip" | "mask" | "art") => self.page != Page::Export,
            // A library with no folders has none to show, nor a way up or a search.
            (Panel::Library, "libfolders" | "libnav" | "libsearch") => !self.prefs.library_folders.is_empty(),
            _ => true,
        }
    }

    /// A part of the bar over a panel (see `Panel::bar_parts`).
    pub(crate) fn bar_part(&mut self, ui: &mut egui::Ui, panel: Panel, part: &'static str) {
        match (panel, part) {
            (Panel::Viewport, "display") => self.display_menu(ui),
            (Panel::Viewport, "duration") => self.film_duration(ui),
            (Panel::Viewport, "pass") => self.pass_menu(ui),
            (Panel::Viewport, "burn") => self.burn_menu(ui),
            (_, "art") => self.art_layers_part(ui),
            (Panel::Viewport, "follow") => {
                let hint = "Follow the Layer: on each frame, pan the view to keep the pivot of the peg that carries the selected layer in the middle";
                let icon = icons::image("follow", 16.0, Theme::of(ui.ctx()).text);
                let button = egui::Button::image(icon).selected(self.display.follow);
                if ui.add(button).on_hover_text(self.hint(hint, "view.follow")).clicked() {
                    self.display.follow = !self.display.follow;
                }
            }
            // The guides over the camera's frame and the aspect mask, as the View menu has them.
            (Panel::Viewport, "guides") => {
                let shown = self.prefs.guides.len() + self.prefs.user_guides.iter().filter(|guide| guide.shown).count();
                let title = if shown == 0 { "Guides".to_string() } else { format!("Guides ({shown})") };
                let menu = ui.menu_button(title, |ui| {
                    for (guide, name) in [
                        (prefs::Guide::ActionSafe, "Action Safe"),
                        (prefs::Guide::TitleSafe, "Title Safe"),
                        (prefs::Guide::Thirds, "Rule of Thirds"),
                        (prefs::Guide::Centre, "Centre Cross"),
                        (prefs::Guide::Fields, "12 Fields"),
                    ] {
                        let mut on = self.prefs.guides.contains(&guide);
                        if ui.checkbox(&mut on, name).changed() {
                            self.prefs.guides.retain(|other| *other != guide);
                            if on {
                                self.prefs.guides.push(guide);
                            }
                        }
                    }
                    // A square for each of Unity's units, at the size the Iskra runtime's importer
                    // gives a character: its Pixels Per Unit, in scene units.
                    ui.separator();
                    ui.horizontal(|ui| {
                        let hint = "A square for each of Unity's units, as the Iskra runtime imports a character: so it is drawn at the size the game wants. Not rendered";
                        ui.checkbox(&mut self.prefs.unity_grid, "Unity Grid").on_hover_text(hint);
                        let units = egui::DragValue::new(&mut self.prefs.unity_units).range(1.0..=10_000.0).speed(1.0).suffix(" px a unit");
                        ui.add(units).on_hover_text("The importer's Pixels Per Unit: how many of Iskra's scene units are one of Unity's. 100 unless it was changed there");
                    });
                    if !self.prefs.user_guides.is_empty() {
                        ui.separator();
                        for guide in &mut self.prefs.user_guides {
                            ui.checkbox(&mut guide.shown, guide.name.clone());
                        }
                    }
                    ui.separator();
                    self.guide_menu(ui);
                    ui.separator();
                    if ui.button("My Guides…").clicked() {
                        self.editing_guides = true;
                        ui.close();
                    }
                });
                let menu = menu.response.on_hover_text("The guides over the camera's frame, as in View ▸ Guide");
                #[cfg(test)]
                {
                    self.guides_menu = Some(menu.rect);
                }
                #[cfg(not(test))]
                let _ = menu;
            }
            // In front of the mask: what is outside the camera's frame shown or not.
            (Panel::Viewport, "clip") => {
                let clip = icons::switch(ui, "clip", self.prefs.clip, "Clip: show only what is in the camera's frame, as a render does");
                if clip.clicked() {
                    self.prefs.clip = !self.prefs.clip;
                }
                #[cfg(test)]
                {
                    self.clip_button = Some(clip.rect);
                }
                #[cfg(not(test))]
                let _ = clip;
            }
            (Panel::Viewport, "mask") => {
                let named = prefs::ASPECTS.iter().find(|(_, aspect)| self.prefs.aspect_mask == Some(*aspect)).map(|(name, _)| *name);
                let menu = ui.menu_button(named.map_or("Aspect Mask".to_string(), |name| format!("Mask {name}")), |ui| {
                    if ui.radio(self.prefs.aspect_mask.is_none(), "None").clicked() {
                        self.prefs.aspect_mask = None;
                        ui.close();
                    }
                    for (name, aspect) in prefs::ASPECTS {
                        if ui.radio(self.prefs.aspect_mask == Some(aspect), name).clicked() {
                            self.prefs.aspect_mask = Some(aspect);
                            ui.close();
                        }
                    }
                });
                let menu = menu.response.on_hover_text("Darken what is outside a frame of another aspect ratio, as in View ▸ Aspect Mask");
                #[cfg(test)]
                {
                    self.mask_menu = Some(menu.rect);
                }
                #[cfg(not(test))]
                let _ = menu;
            }
            (Panel::Log, "logged") => {
                let hint = "Say in the log what the pen does at each touch, and every stroke that is painted: to find out what a tablet sends";
                ui.checkbox(&mut self.prefs.log_strokes, "Log the pen and strokes").on_hover_text(hint);
                let hint = "Say in the log how long the window's frames take and what in them, for each stroke and every few seconds \
                            when one was slow, with what the project holds: to copy out when the app slows down";
                ui.checkbox(&mut self.prefs.log_timings, "Log timings").on_hover_text(hint);
            }
            (Panel::Library, "libfolders" | "libnav" | "libsearch") => {
                let actions = self.library.bar_part(ui, part, &self.prefs.library_folders);
                self.library_actions(actions);
            }
            (Panel::Pool, "poolnew" | "poolshow" | "poolcolumns" | "poolbin" | "inspector") => {
                let project = self.session.project().clone();
                let actions = self.media.pool_bar_part(ui, part, &project);
                self.item_actions(ui.ctx(), actions);
            }
            (Panel::Storage, "disknav" | "diskfavourite" | "diskfolder") => {
                let actions = self.storage.bar_part(ui, part, &self.prefs.storage_favourites);
                self.storage_actions(actions);
            }
            (Panel::Substitution, "advance") => Substitution::advance(ui, &mut self.prefs.substitution_advance),
            (Panel::Substitution, "reorder") => self.substitution.reorder_toggle(ui),
            (Panel::Substitution, "groups") => self.substitution_groups(ui),
            (Panel::Bin, "newbin") => {
                let project = self.session.project().clone();
                let actions = self.media.new_bin(ui, &project).into_iter().collect();
                self.item_actions(ui.ctx(), actions);
            }
            (Panel::Log, "logcopy" | "logfile") => self.log.bar_part(ui, part),
            (Panel::ScriptConsole, "scriptrun") => {
                let hint = "Run the script against the open project, as one undo step: Ctrl+Enter (⌘+Enter on a Mac) in it";
                if ui.button("Run").on_hover_text(hint).clicked() {
                    self.run_console();
                }
            }
            // A note written at the playhead, signed with the user's name.
            (Panel::Notes, "notewrite") => {
                let frame = self.panel_frame();
                let shot = self.shot.filter(|_| !self.in_gap).and_then(|id| self.session.project().shot(id).map(|shot| (id, shot.name.clone())));
                if let Some(text) = self.notes_panel.write_bar(ui, shot.as_ref().map(|(_, name)| (name.as_str(), frame)))
                    && let Some((shot, _)) = shot
                {
                    let author = self.prefs.user_name.trim().to_string();
                    self.run("note.add", json!({ "shot": shot.0, "frame": frame, "text": text, "author": author }));
                }
            }
            (Panel::Notes, "notedone") => {
                ui.checkbox(&mut self.notes_panel.show_done, "Show Done").on_hover_text("List the notes ticked done too");
            }
            (Panel::ScriptConsole, "scriptclear") => {
                if ui.button("Clear").on_hover_text("Clear what the runs printed").clicked() {
                    self.script_console.clear();
                }
            }
            (Panel::Text, "fontsearch" | "previews") => self.text_panel.bar_part(ui, part, &mut self.prefs.font_previews),
            (Panel::Brushes, "brushview" | "brushundo" | "brushsearch") => {
                self.brushes_panel.bar_part(ui, part, &mut self.brushes, &mut self.prefs.brush_strokes_only)
            }
            (_, "onion") => {
                let text = Theme::of(ui.ctx()).text;
                let onion = egui::Button::image(icons::image("onion-skin", 16.0, text)).selected(self.display.onion);
                let onion = ui.add(onion).on_hover_text(self.hint("Onion Skin: show the drawings before and after this frame", "view.onionSkin"));
                if onion.clicked() {
                    self.display.onion = !self.display.onion;
                }
                let light = egui::Button::image(icons::image("light-table", 16.0, text)).selected(self.display.light_table);
                let light = ui.add(light).on_hover_text(self.hint("Light Table: fade the other layers", "view.lightTable"));
                if light.clicked() {
                    self.display.light_table = !self.display.light_table;
                }
                #[cfg(test)]
                {
                    self.onion_buttons = Some([onion.rect, light.rect]);
                }
            }
            // How the nodes that were never put anywhere are laid out, as the view's own menu.
            (Panel::NodeView, "arrange") => {
                ui.menu_button("Arrange", |ui| {
                    let hint = "A node stays where it is. One that is new is laid out once, where the layout would have it";
                    if ui.radio(!self.nodes.arrange, "By Hand").on_hover_text(hint).clicked() {
                        self.nodes.arrange = false;
                        ui.close();
                    }
                    let hint = "The nodes that were never dragged anywhere are laid out anew whenever the graph changes";
                    if ui.radio(self.nodes.arrange, "By the View").on_hover_text(hint).clicked() {
                        self.nodes.arrange = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Arrange Now").on_hover_text("Lay the nodes that were never dragged anywhere out anew, once").clicked() {
                        self.nodes.arrange_now();
                        ui.close();
                    }
                });
            }
            // Both views share the switch; Properties keeps its own.
            (Panel::TopView | Panel::SideView, "keep") => {
                let hint = "Keep Size: a peg moved in depth here is scaled and moved so that what it carries looks the same from the camera; \
                            only its parallax changes. The views' own switch: Properties' Keep its size is for its Depth field";
                if icons::switch(ui, "keep-size", self.prefs.depth_keep_size, hint).clicked() {
                    self.prefs.depth_keep_size = !self.prefs.depth_keep_size;
                }
            }
            (Panel::NodeView, "map") => {
                let hint = "The whole graph small in the view's corner, with the part that is seen: a click or a drag there goes to that part";
                if icons::switch(ui, "map", self.prefs.node_map, hint).clicked() {
                    self.prefs.node_map = !self.prefs.node_map;
                }
            }
            (Panel::Viewport, "zoom") => {
                // About the middle of the view; 100% is a screen point to a pixel of the shot.
                let (percent, range) = (self.viewport.view.zoom * 100.0, view::MIN_ZOOM * 100.0..=view::MAX_ZOOM * 100.0);
                let hint = "How large the shot is seen: at 100%, a point of the screen to a pixel of the shot";
                let zoomed = bar::zoom(ui, percent, range, hint, &self.hint("Fit the shot's frame in the view", "view.fit"));
                #[cfg(test)]
                {
                    self.fit_button = Some(zoomed.fit_button);
                }
                if let Some(percent) = zoomed.to {
                    let view = &mut self.viewport.view;
                    view.zoom_about(egui::Pos2::ZERO, egui::Pos2::ZERO, percent / 100.0 / view.zoom);
                }
                if zoomed.fit {
                    self.viewport.fit();
                }
            }
            (Panel::NodeView, "zoom") => {
                let (from, to) = (*nodes::NodeView::ZOOM.start(), *nodes::NodeView::ZOOM.end());
                let hint = "How large the nodes are seen, about the middle of the view";
                let zoomed = bar::zoom(ui, self.nodes.zoom() * 100.0, from * 100.0..=to * 100.0, hint, "Pan and zoom so that all the nodes are seen");
                if let Some(percent) = zoomed.to {
                    self.nodes.zoom_to(percent / 100.0);
                }
                self.nodes.fit |= zoomed.fit;
            }
            (Panel::TopView | Panel::SideView, "zoom") => {
                let fit = self.hint("Pan and zoom to what is selected, or to the whole scene where nothing is", "timeline.showSelected");
                let view = if panel == Panel::TopView { &mut self.top_view } else { &mut self.side_view };
                let (from, to) = (*depth::DepthView::ZOOM.start(), *depth::DepthView::ZOOM.end());
                let hint = "How large the scene is seen, about the middle of the view: at 100%, a point of the screen to a pixel of the shot";
                let zoomed = bar::zoom(ui, view.view.zoom * 100.0, from * 100.0..=to * 100.0, hint, &fit);
                if let Some(percent) = zoomed.to {
                    view.zoom_to(percent / 100.0);
                }
                view.fit |= zoomed.fit;
            }
            // The parts that may be put in any bar (`bar::ANYWHERE`), in a bar that does not draw
            // its own. Their commands are run once the panel is drawn, as a timeline drawing its
            // bar is out of the app meanwhile; the timelines draw their own Breakdowns and
            // Volume, so these are not drawn there.
            (_, "play") => {
                let (playing, on_film) = (self.playing.is_some(), self.on_film());
                let asked = bar::playback(ui, &mut self.switches, playing, on_film);
                self.bar_asked.extend(asked.map(bar::Asked::Command));
            }
            (_, "animate") => {
                let keying = self.keying(self.panel_frame());
                let asked = bar::animate(ui, &mut self.prefs.animate, &mut self.prefs.adjust, keying).asked;
                self.bar_asked.extend(asked);
            }
            (_, "edit") => bar::edit(ui, &mut self.switches, self.page == Page::Storyboard),
            (_, "drawings") => {
                let extendable = !self.layers_to_hold().is_empty();
                let asked = bar::drawings(ui, &mut self.prefs.new_drawing_hold, self.shot.map(|shot| shot.0), self.layer.is_some(), extendable);
                self.bar_asked.extend(asked);
            }
            (_, "marks" | "range") => {
                let marks = self.bar_marks();
                let asked = if part == "marks" { bar::markers(ui, marks.as_ref()) } else { bar::range(ui, marks.as_ref()) };
                self.bar_asked.extend(asked);
            }
            (_, "frame") => {
                // The playhead's frame and the length, as the playhead goes: of the film where the
                // page plays along it, else of the shot, whose length is typed here too.
                if self.on_film() {
                    let said = self
                        .storyboard
                        .and_then(|id| self.session.project().storyboard(id))
                        .map(|board| format!("{:>5} / {}", self.film_frame + 1, board.end()));
                    ui.label(egui::RichText::new(said.unwrap_or_default()).font(theme::mono(12.0))).on_hover_text("The playhead's frame, and the length");
                } else if let Some(shot) = self.shot().map(|shot| (shot.id.0, shot.duration)) {
                    let salt = format!("{panel:?}");
                    let (asked, _) = bar::frame_and_length(ui, &salt, self.tools.frame, shot);
                    self.bar_asked.extend(asked);
                }
            }
            (_, "breakdown") => {
                // On the keyframes picked on the page's timeline.
                let storyboard = self.page == Page::Storyboard;
                let picked = if storyboard { !self.storyboard_view.picked_keys.is_empty() } else { !self.timeline.picked_keys.is_empty() };
                if breakdown::menu(ui, &mut self.prefs.breakdowns, picked)
                    && let Some(shot) = self.shot().cloned()
                {
                    let commands: Vec<Value> = match storyboard {
                        true => self.storyboard_view.picked_keys.iter().flat_map(|(owner, frame)| owner.charted(&shot, *frame, &[])).collect(),
                        false => self.timeline.picked_keys.iter().flat_map(|(of, frame)| of.charted(&shot, *frame, &[])).collect(),
                    };
                    if !commands.is_empty() {
                        self.run("edit.batch", json!({ "commands": commands }));
                    }
                }
            }
            (_, "volume") => {
                // The master volume, the project's: all of its sound, played and in a movie.
                let asked = ui.scope(|ui| {
                    ui.spacing_mut().slider_width = 60.0;
                    ui.add(crate::icons::image("sound", crate::icons::BAR, crate::theme::Theme::of(ui.ctx()).text_muted))
                        .on_hover_text("Master Volume\nLoudness of all project sound, in playback and export.");
                    sound::volume_slider(ui, &mut self.volume_edit, 0, self.session.project().settings.volume)
                });
                if let Some(volume) = asked.inner {
                    self.run("project.setVolume", json!({ "volume": volume }));
                }
            }
            // The script buttons, the same row in every bar they are in; a button's command is
            // run once the panel is drawn, as the others' are.
            (_, "scripts") => {
                let known: Vec<_> = self.prefs.script_buttons.iter().map(|button| self.script_button_known(&button.command)).collect();
                let scripts = &self.scripts;
                let choices = |query: &str| {
                    let app = commands::Palette::matches(query).into_iter().map(|c| (c.id, format!("{} › {}", c.menu.title(), c.title())));
                    let added = commands::Palette::scripts(query, scripts).into_iter().map(|s| (s.id, format!("{} › {}", s.menu.title(), s.title)));
                    app.chain(added).collect()
                };
                let done = self.button_row.show(ui, &mut self.prefs.script_buttons, &known, choices);
                self.bar_asked.extend(done.run.map(bar::Asked::Command));
                if let Some(index) = done.pick_icon
                    && let Some(path) = dialogs::button_icon()
                    && let Some(button) = self.prefs.script_buttons.get_mut(index)
                {
                    button.icon = Some(path);
                }
            }
            _ => {}
        }
    }

    /// What a script button's command is, by its id: one of the app's or a script's.
    fn script_button_known(&self, id: &str) -> Option<buttons::Known> {
        if let Some(command) = commands::command(id) {
            let hint = self.hint(&format!("{} › {}", command.menu.title(), command.title()), command.id);
            return Some(buttons::Known { id: command.id, title: command.title(), hint, enabled: (command.enabled)(self) });
        }
        let script = self.scripts.iter().find(|script| script.id == id)?;
        let hint = self.hint(&format!("{} › {}", script.menu.title(), script.title), script.id);
        Some(buttons::Known { id: script.id, title: script.title, hint, enabled: true })
    }

    /// Draw on the art layer `art`; while one is shown alone, it is the one shown.
    pub(crate) fn draw_on(&mut self, art: ArtLayerKind) {
        self.tools.art = art;
        if self.display.shown_art.is_some() {
            self.display.shown_art = Some(art);
        }
    }

    /// Show the art layer `art` alone, and draw on it.
    pub(crate) fn alone(&mut self, art: ArtLayerKind) {
        (self.tools.art, self.display.shown_art) = (art, Some(art));
    }

    /// The viewer's Art Layers part: *All* shows every art layer of every drawing, and off
    /// shows the one drawn on alone; *Over*, *Line* and *Colour* say which is drawn on.
    fn art_layers_part(&mut self, ui: &mut egui::Ui) {
        let text = Theme::of(ui.ctx()).text;
        let all = egui::Button::image(icons::image("art-all", 16.0, text)).selected(self.display.shown_art.is_none());
        let hint = "All Art Layers: show the overart, the line art and the colour art of every drawing. \
                    Off, the art layer drawn on is shown alone, in every drawing";
        let all = ui.add(all).on_hover_text(hint);
        if all.clicked() {
            self.display.shown_art = if self.display.shown_art.is_some() { None } else { Some(self.tools.art) };
            self.display.shown_art_all = true;
        }
        #[cfg(test)]
        self.art_buttons.clear();
        #[cfg(test)]
        self.art_buttons.push(all.rect);
        for (art, icon, hint, id) in [
            (ArtLayerKind::Overart, "art-over", "Over: draw on the overart, which lies over the lines", "art.overart"),
            (ArtLayerKind::LineArt, "art-line", "Line: draw on the line art", "art.lineArt"),
            (ArtLayerKind::ColourArt, "art-colour", "Colour: draw on the colour art, which lies under the lines", "art.colourArt"),
        ] {
            let button = egui::Button::image(icons::image(icon, 16.0, text)).selected(self.tools.art == art);
            let button = ui.add(button).on_hover_text(self.hint(hint, id));
            if button.clicked() {
                self.draw_on(art);
            }
            #[cfg(test)]
            self.art_buttons.push(button.rect);
        }
    }

    /// The displays the viewer can look through (plan §8.6): the main one, which is what the
    /// Export page renders and the Storyboard page shows, and the others. In amber while it
    /// looks through another.
    fn display_menu(&mut self, ui: &mut egui::Ui) {
        let Some(shot) = self.shot() else { return };
        let hint = "Which display the viewer looks through. The main one is what the Export page renders and the Storyboard page shows";
        let viewing = self.viewport.looking_through(shot);
        let displays: Vec<(Option<iskra_model::DisplayId>, String)> = std::iter::once((None, format!("{} (Main)", shot.display_name)))
            .chain(shot.looks().map(|display| (Some(display.id), display.name.clone())))
            .collect();
        let said = match viewing.and_then(|display| shot.display_name_of(display)) {
            Some(name) => egui::RichText::new(format!("Display: {name}, not the main one")).color(Theme::of(ui.ctx()).colour(theme::Role::Warning)),
            None => egui::RichText::new(format!("Display: {}", shot.display_name)),
        };
        let mut chosen = None;
        ui.menu_button(said, |ui| {
            for (display, name) in &displays {
                if ui.radio(viewing == *display, name).clicked() {
                    chosen = Some(*display);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(hint);
        if let Some(display) = chosen {
            self.viewport.viewing = display;
        }
    }

    /// What the Export page's viewer shows (plan §7.14): *Final*, the shot's whole picture, or
    /// one of the passes of the film's shots, by its name. A shot without that pass is shown
    /// whole, as it is rendered.
    fn pass_menu(&mut self, ui: &mut egui::Ui) {
        let project = self.session.project().clone();
        let rows = self.export_board().map(|board| export::ExportPage::pass_rows(&project, &board)).unwrap_or_default();
        let said = match &self.export_pass {
            Some(name) if self.shot().is_some_and(|shot| shot.pass_named(name).is_none()) => format!("Pass: {name} (this shot has none: Final)"),
            Some(name) => format!("Pass: {name}"),
            None => format!("Pass: {}", export::FINAL),
        };
        let hint = "What the viewer shows: Final, each shot's whole picture, or a pass of the shots, as it is rendered";
        ui.add_enabled_ui(rows.len() > 1, |ui| {
            ui.menu_button(said, |ui| {
                for row in &rows {
                    if ui.radio(self.export_pass == *row, row.as_deref().unwrap_or(export::FINAL)).clicked() {
                        self.export_pass = row.clone();
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(hint)
            .on_disabled_hover_text("The film's shots have no passes: a Pass is added in the node view, or from a layer's menu");
        });
    }

    /// What the Export page burns into its renders over the film (plan §7.14): the guides and
    /// the aspect mask the viewer shows, the shot's name and the frame's count, each at one of
    /// nine places, on a box or bare. The viewer shows it as a render will have it.
    fn burn_menu(&mut self, ui: &mut egui::Ui) {
        use iskra_export::burn::{Counting, SIZES, Spot};
        let burn = &mut self.export.settings.burn_in;
        let said = if burn.any() { "Burn-in: On" } else { "Burn-in" };
        let hint = "What is burned into the rendered pictures over the film, as the viewer shows it";
        // Nine buttons in three rows, a place each.
        let places = |ui: &mut egui::Ui, at: &mut Spot, on: bool| {
            ui.add_enabled_ui(on, |ui| {
                egui::Grid::new(ui.next_auto_id()).spacing([2.0, 2.0]).show(ui, |ui| {
                    // Darker than the menu, so the places are seen before the pointer is on one;
                    // the one picked in the colour of what is selected.
                    let unpicked = crate::theme::mix(ui.visuals().window_fill, Color32::BLACK, 0.35);
                    for (index, spot) in Spot::ALL.into_iter().enumerate() {
                        let button = egui::Button::new("").selected(*at == spot).frame_when_inactive(true).min_size(egui::vec2(18.0, 12.0));
                        let button = if *at == spot { button } else { button.fill(unpicked) };
                        let clicked = ui.add(button).on_hover_text(spot.name());
                        if clicked.hovered() && *at != spot {
                            let stroke = ui.visuals().widgets.hovered.bg_stroke;
                            ui.painter().rect_stroke(clicked.rect, 2.0, stroke, egui::StrokeKind::Inside);
                        }
                        if clicked.clicked() {
                            *at = spot;
                        }
                        if index % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
            });
        };
        ui.menu_button(said, |ui| {
            ui.checkbox(&mut burn.guides, "Guides").on_hover_text("The guides the viewer shows, chosen in the View menu");
            ui.checkbox(&mut burn.mask, "Aspect Mask").on_hover_text("The aspect mask the viewer shows, chosen in the View menu");
            ui.separator();
            ui.checkbox(&mut burn.name, "Shot Name");
            places(ui, &mut burn.name_at, burn.name);
            ui.separator();
            ui.checkbox(&mut burn.counter, "Timecode / Frames")
                .on_hover_text("The frame: of the film where the storyboard is rendered as one movie, else of the shot");
            ui.add_enabled_ui(burn.counter, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut burn.counting, Counting::Timecode, "Timecode");
                    ui.radio_value(&mut burn.counting, Counting::Frames, "Frames");
                });
            });
            places(ui, &mut burn.counter_at, burn.counter);
            ui.separator();
            ui.add_enabled_ui(burn.name || burn.counter, |ui| {
                ui.checkbox(&mut burn.boxed, "On a Box").on_hover_text("The text on a dark box; without, bare with a dark outline");
                let percent = |value: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0}%", value * 100.0);
                let hint = if burn.boxed { "How much the box hides of the film under it" } else { "How strong the text is" };
                ui.add(egui::Slider::new(&mut burn.opacity, 0.0..=1.0).text("Opacity").custom_formatter(percent)).on_hover_text(hint);
                let hint = "How tall the text is, of the frame's height";
                ui.add(egui::Slider::new(&mut burn.size, SIZES).text("Size").custom_formatter(|value, _| format!("{:.1}%", value * 100.0))).on_hover_text(hint);
            });
        })
        .response
        .on_hover_text(hint);
    }
}
