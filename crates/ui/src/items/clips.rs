//! The shot track of the storyboard timeline: the shots' clips, with what each says of itself, how
//! it is clicked, moved and trimmed, its menu, and its panels' marks.

use egui::{Align2, CursorIcon, FontId, Rect, Sense, Stroke, pos2, vec2};
use iskra_model::{Clip, Shot, ShotId};
use serde_json::json;

use super::strip::Strip;
use super::{Action, ClipDrag, EDGE_WIDTH, Grip, PanelDrag, REMOVE_HINT, RULER_HEIGHT, SNAP_REACH, StoryboardView, TRANSITIONS, dissolve_into, status_color};
use crate::theme;

/// A clip as it is drawn: while it is dragged, where letting go would put it.
#[derive(Clone, Copy)]
struct Placed<'a> {
    clip: &'a Clip,
    shot: Option<&'a Shot>,
    /// The frame of the film it starts on.
    start: i64,
    block: Rect,
    is_picked: bool,
}

/// The three parts of a clip that is drawn at `block` by which it is dragged, with the pointer
/// over each.
pub(super) fn grips(block: Rect) -> [(Grip, Rect, CursorIcon); 3] {
    let edge = EDGE_WIDTH.min(block.width() / 3.0);
    [
        (Grip::Body, block.shrink2(vec2(edge, 0.0)), CursorIcon::Grab),
        (Grip::In, Rect::from_min_max(block.min, pos2(block.min.x + edge, block.max.y)), CursorIcon::ResizeHorizontal),
        (Grip::Out, Rect::from_min_max(pos2(block.max.x - edge, block.min.y), block.max), CursorIcon::ResizeHorizontal),
    ]
}

impl StoryboardView {
    /// The shots' clips.
    pub(super) fn show_clips(&mut self, ui: &egui::Ui, strip: Strip, actions: &mut Vec<Action>) {
        let Strip { project, board, pulled, along, .. } = strip;
        // Every second shot of the film is a little lighter, so that one shot is told from the
        // next at a glance: the second, the fourth and so on, as they lie in time.
        let mut in_time: Vec<(u32, ShotId)> = board.clips().iter().map(|clip| (clip.start, clip.shot)).collect();
        in_time.sort_unstable();
        let even: std::collections::HashSet<ShotId> = in_time.iter().skip(1).step_by(2).map(|(_, shot)| *shot).collect();
        #[cfg(test)]
        {
            self.lighter = in_time.iter().map(|(_, shot)| *shot).filter(|shot| even.contains(shot)).collect();
        }
        #[cfg(test)]
        self.clip_fills.clear();
        for clip in board.clips() {
            // While this clip is dragged it shows where letting go would put it.
            let is_picked = self.picked_shots.contains(&clip.shot);
            let by = self.drag.filter(|d| d.shot == clip.shot).map_or((Grip::Body, along.filter(|_| is_picked).unwrap_or(0)), |d| (d.grip, d.frames));
            let (mut start, mut end) = (i64::from(clip.start), i64::from(clip.end()));
            match by {
                (Grip::Body, frames) => (start, end) = ((start + frames).max(0), (start + frames).max(0) + end - start),
                (Grip::In, frames) => start = (start + frames).min(end - 1),
                (Grip::Out, frames) => end = (end + frames).max(start + 1),
            }
            let block = Rect::from_min_max(pos2(strip.column(start), strip.origin().y + RULER_HEIGHT), pos2(strip.column(end), strip.rows_top())).shrink(1.0);
            #[cfg(test)]
            self.clips.push((clip.shot, block));
            if pulled.is_some_and(|pulled| pulled.intersects(block)) && !is_picked {
                self.picked_shots.push(clip.shot);
            }
            let placed = Placed { clip, shot: project.shot(clip.shot), start, block, is_picked };
            self.paint_clip(ui, strip, placed, even.contains(&clip.shot));
            for (grip, rect, cursor) in grips(block) {
                self.hold_clip(ui, strip, placed, (grip, rect, cursor), actions);
            }
            self.show_panels(ui, strip, placed, actions);
        }
    }

    /// The clip, with its shot's name, length and status, and what else is said of it.
    fn paint_clip(&mut self, ui: &egui::Ui, strip: Strip, placed: Placed, lighter: bool) {
        let Strip { project, at, painter, theme, .. } = strip;
        let Placed { clip, shot, block, is_picked, .. } = placed;
        let selected = at.shot == Some(clip.shot) || is_picked;
        let mut fill = theme.colour(if lighter { theme::Role::ShotEven } else { theme::Role::ShotOdd });
        // Coloured by its scene or sequence, the clip is that colour half over its own,
        // still a little lighter every second shot.
        if let Some(colour) = shot.and_then(|shot| self.clip_colours.of_shot(shot)) {
            fill = theme::mix(fill, colour, 0.5);
            #[cfg(test)]
            self.clip_fills.push((clip.shot, colour));
        }
        painter.rect(block, 4.0, fill, Stroke::new(1.0, if selected { theme.accent } else { theme.border }), egui::StrokeKind::Inside);
        let text = painter.with_clip_rect(block);
        let named =
            text.text(block.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, shot.map_or("?", |s| s.name.as_str()), FontId::proportional(12.0), theme.text);
        // The palette styles the shot is shown in, after its name.
        let styles: Vec<&str> = shot.into_iter().flat_map(|s| &s.styles).filter_map(|id| project.palette.style(*id)).map(|style| style.name.as_str()).collect();
        let mut written = named.right();
        if !styles.is_empty() {
            let said = styles.join(", ");
            written = text.text(named.right_top() + vec2(6.0, 1.0), Align2::LEFT_TOP, &said, FontId::proportional(11.0), theme.text_muted).right();
            #[cfg(test)]
            self.clip_styles.push((clip.shot, said));
        }
        // The frames in the cut, and the handles outside it if there are any.
        let handles = shot.map_or(0, |s| s.duration.saturating_sub(clip.length()));
        let length = if handles > 0 { format!("{} + {handles}", clip.length()) } else { clip.length().to_string() };
        // A shot that came back shorter than its out point: the cut needs looking at.
        let short = shot.is_some_and(|s| clip.out_point > s.duration);
        let (length, color) = if short { (format!("{length}  ends early"), theme.danger) } else { (length, theme.text_muted) };
        text.text(block.left_bottom() + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, length, theme::mono(10.0), color);
        // The shot's status, as a dot of its colour.
        if let Some(shot) = shot {
            text.circle_filled(block.right_top() + vec2(-9.0, 9.0), 4.0, status_color(ui.ctx(), shot.status));
        }
        // A shot of a character whose rig its shots share: the character's name, and "Rig"
        // after it for its rig, left of the dot, in the accent colour, as a tag rather than
        // a name; a shot left out of the Game export, "Skip". Left out where it would run
        // into the shot's name.
        let tag = match (project.character_of(clip.shot), project.role_of(clip.shot)) {
            (Some(character), iskra_model::ShotRole::Rig) => Some(format!("{} · Rig", character.name)),
            (Some(character), _) => Some(character.name.clone()),
            (None, iskra_model::ShotRole::Skip) => Some("Skip".to_string()),
            (None, _) => None,
        };
        if let Some(tag) = tag {
            let galley = painter.layout_no_wrap(tag.clone(), FontId::proportional(10.0), theme.accent);
            let right = block.right() - 18.0;
            if right - galley.size().x > written + 6.0 {
                text.galley(pos2(right - galley.size().x, block.top() + 3.0), galley, theme.accent);
                #[cfg(test)]
                self.clip_characters.push((clip.shot, tag));
            }
        }
    }

    /// A clip taken by one of its grips: clicked, dragged or opened, and its menu.
    fn hold_clip(&mut self, ui: &egui::Ui, strip: Strip, placed: Placed, (grip, rect, cursor): (Grip, Rect, CursorIcon), actions: &mut Vec<Action>) {
        let Strip { response, shift, .. } = strip;
        let clip = placed.clip;
        // Locked, the shots are clicked and opened, not dragged; with the razor, cut.
        let (sense, cursor) = match (self.shots_locked, self.bar_switches.razor) {
            (true, _) => (Sense::click(), CursorIcon::Default),
            (false, true) => (Sense::click(), CursorIcon::Crosshair),
            (false, false) => (Sense::click_and_drag(), cursor),
        };
        let held = ui.interact(rect, response.id.with(("clip", clip.shot.0, grip as u8)), sense).on_hover_cursor(cursor);
        // A click on a clip puts the playhead where it was clicked, and picks the clip
        // alone; with Shift held it picks it beside the others, or lets it go. With the
        // razor, the click splits the shot there.
        if let (true, Some(pos)) = (self.bar_switches.razor && !self.shots_locked, held.interact_pointer_pos().filter(|_| held.clicked())) {
            let frame = strip.frame_at(pos.x).clamp(clip.start, clip.end() - 1);
            actions.push(Action::Split(clip.shot, clip.in_point + frame - clip.start));
        } else if held.clicked() && shift {
            match self.picked_shots.iter().position(|shot| *shot == clip.shot) {
                Some(at) => drop(self.picked_shots.remove(at)),
                None => self.picked_shots.push(clip.shot),
            }
        } else if let Some(pos) = held.interact_pointer_pos().filter(|_| held.clicked()) {
            (self.picked_shots, self.picked_sounds, self.picked_keys) = (vec![clip.shot], Vec::new(), Vec::new());
            actions.push(Action::Seek(strip.frame_at(pos.x).clamp(clip.start, clip.end() - 1)));
        }
        if held.double_clicked() {
            actions.push(Action::OpenShot(clip.shot));
        }
        held.context_menu(|ui| self.clip_menu(ui, strip, placed, actions));
        self.drag_clip(ui, strip, placed, grip, &held, actions);
    }

    /// A clip's menu (the user's of 2026-10-26): a new shot after it, a copy, a split at
    /// the playhead, deleting it; and a transition on either end (plan §7.2b), across
    /// the cut where another shot meets it, a fade where none does.
    fn clip_menu(&mut self, ui: &mut egui::Ui, strip: Strip, placed: Placed, actions: &mut Vec<Action>) {
        let Strip { project, board, at, .. } = strip;
        let Placed { clip, shot, is_picked, .. } = placed;
        let split_at = (clip.start..clip.end()).contains(&at.frame).then(|| clip.in_point + at.frame - clip.start).filter(|frame| *frame > clip.in_point);
        let hint = "A new shot right after this one, as long as it, with a layer to draw on. With Ripple the later shots make room";
        if ui.button("Insert Shot").on_hover_text(hint).clicked() {
            actions.push(Action::Run("shot.new", json!({ "after": clip.shot.0, "boards": true, "ripple": self.bar_switches.ripple })));
            ui.close();
        }
        if ui.button("Duplicate").on_hover_text("A copy of the shot after it. With Ripple the later shots make room").clicked() {
            actions.push(Action::Run("shot.duplicate", json!({ "shot": clip.shot.0, "ripple": self.bar_switches.ripple })));
            ui.close();
        }
        let hint = "Split the shot in two at the playhead, which is to be over it";
        if ui.add_enabled(split_at.is_some(), egui::Button::new("Split at the Playhead")).on_hover_text(hint).clicked()
            && let Some(frame) = split_at
        {
            actions.push(Action::Split(clip.shot, frame));
            ui.close();
        }
        if ui.button("Delete").on_hover_text(REMOVE_HINT).clicked() {
            actions.push(Action::Run("storyboard.remove", json!({ "shot": clip.shot.0 })));
            ui.close();
        }
        let several = self.picked_shots.len() > 1 && is_picked;
        let hint = "Rename the shots picked together, as a text and a number in their order";
        if several && ui.button("Rename Picked Shots…").on_hover_text(hint).clicked() {
            actions.push(Action::RenameShots(self.picked_shots.clone()));
            ui.close();
        }
        // The shots of its scene and of its sequence, picked on this storyboard.
        let groups = shot.map(|shot| [(false, "Scene", shot.scene.clone()), (true, "Sequence", shot.sequence.clone())]);
        let groups: Vec<(bool, &str, String)> = groups.into_iter().flatten().filter(|(_, _, name)| !name.is_empty()).collect();
        if !groups.is_empty() {
            ui.separator();
        }
        for (sequence, title, name) in groups {
            let shots = crate::scenes::shots_of(project, board, sequence, &name);
            if ui.button(format!("Pick the Shots of {title} {name}")).clicked() {
                (self.picked_shots, self.picked_sounds, self.picked_keys) = (shots.clone(), Vec::new(), Vec::new());
                ui.close();
            }
            let hint = "Each as a project file of its own, for someone to work on, as a shot is sent out";
            if ui.button(format!("Send Out the Shots of {title} {name}…")).on_hover_text(hint).clicked() {
                actions.push(Action::SendOut(shots));
                ui.close();
            }
        }
        ui.separator();
        let half_second = (project.settings.frame_rate.as_f64() / 2.0).round().max(1.0) as u32;
        for (name, title) in [("start", "Transition In"), ("end", "Transition Out")] {
            ui.menu_button(title, |ui| {
                for (kind, label) in TRANSITIONS {
                    if ui.button(label).clicked() {
                        let params = json!({ "shot": clip.shot.0, "edge": name, "kind": kind, "length": half_second });
                        actions.push(Action::Run("storyboard.setTransition", params));
                        ui.close();
                    }
                }
            });
        }
    }

    /// A clip dragged by its body, which moves it, or by an end, which trims it.
    fn drag_clip(&mut self, ui: &egui::Ui, strip: Strip, placed: Placed, grip: Grip, held: &egui::Response, actions: &mut Vec<Action>) {
        let Strip { board, frame_width, snapping, .. } = strip;
        let Placed { clip, is_picked, .. } = placed;
        if held.drag_started() {
            self.drag = Some(ClipDrag { shot: clip.shot, grip, frames: 0 });
            // One that is not picked is dragged alone.
            if !is_picked {
                (self.picked_shots, self.picked_sounds, self.picked_keys) = (vec![clip.shot], Vec::new(), Vec::new());
            }
        }
        let Some(drag) = self.drag.as_mut().filter(|d| d.shot == clip.shot && d.grip == grip) else { return };
        if let (Some(now), Some(from)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
            drag.frames = ((now.x - from.x) / frame_width).round() as i64;
            // With snapping, an end that comes within a few points of another clip's
            // end, or of the playhead, goes to it.
            if snapping {
                let (first, last) = (i64::from(clip.start) + drag.frames, i64::from(clip.end()) + drag.frames);
                let moving: &[i64] = match grip {
                    Grip::Body => &[first, last],
                    Grip::In => &[first],
                    Grip::Out => &[last],
                };
                let nearest = strip.catches(clip.shot).into_iter().flat_map(|to| moving.iter().map(move |end| to - end)).min_by_key(|by| by.abs());
                if let Some(by) = nearest.filter(|by| (by.abs() as f32) * frame_width <= SNAP_REACH) {
                    drag.frames += by;
                }
            }
        }
        if held.drag_stopped() {
            let frames = drag.frames;
            self.drag = None;
            let moved = |from: u32| (i64::from(from) + frames).max(0);
            let shot = clip.shot.0;
            let command = match grip {
                _ if frames == 0 => return,
                Grip::Body if self.picked_shots.len() + self.picked_sounds.len() > 1 => ("edit.batch", self.move_picked(board, frames, None)),
                // Let go a little way inside the shot beside it, the two are joined
                // by a dissolve over the frames where they overlap.
                Grip::Body if dissolve_into(board, clip, moved(clip.start)).is_some() => {
                    ("edit.batch", dissolve_into(board, clip, moved(clip.start)).unwrap_or_default())
                }
                Grip::Body => ("storyboard.moveClip", json!({ "shot": shot, "start": moved(clip.start), "ripple": self.bar_switches.ripple })),
                Grip::In => ("storyboard.trimClip", json!({ "shot": shot, "in": moved(clip.in_point), "ripple": self.bar_switches.ripple })),
                Grip::Out => ("storyboard.trimClip", json!({ "shot": shot, "out": moved(clip.out_point), "ripple": self.bar_switches.ripple })),
            };
            actions.push(Action::Run(command.0, command.1));
        }
    }

    /// The panels after the shot's first, each a mark on the clip where it starts in
    /// the film: dragged, the panel starts earlier or later; its menu removes it.
    fn show_panels(&mut self, ui: &egui::Ui, strip: Strip, placed: Placed, actions: &mut Vec<Action>) {
        let Strip { response, painter, theme, frame_width, .. } = strip;
        let Placed { clip, shot, start, block, .. } = placed;
        let Some(shot) = shot else { return };
        for panel in shot.panels().into_iter().filter(|panel| panel.frame > clip.in_point && panel.frame < clip.out_point) {
            let dragged = self.panel_drag.filter(|drag| drag.shot == shot.id && drag.frame == panel.frame).map_or(0, |drag| drag.frames);
            let x = strip.column(start + i64::from(panel.frame - clip.in_point) + dragged);
            let mark = Rect::from_min_max(pos2(x - 3.0, block.top()), pos2(x + 3.0, block.bottom()));
            #[cfg(test)]
            self.panel_marks.push((shot.id, panel.frame, mark));
            let held =
                ui.interact(mark, response.id.with(("panel", shot.id.0, panel.frame)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
            let color = if held.hovered() || dragged != 0 { theme.accent } else { theme.text_muted };
            painter.vline(x, block.y_range(), Stroke::new(1.0, color));
            painter.add(egui::Shape::convex_polygon(vec![pos2(x, block.top()), pos2(x + 6.0, block.top()), pos2(x, block.top() + 6.0)], color, Stroke::NONE));
            let said = if panel.action.is_empty() { "A panel starts here".to_string() } else { panel.action.clone() };
            let held = held.on_hover_text(format!("{said}\nDrag to make it start earlier or later; right-click to remove it"));
            if held.clicked() {
                actions.push(Action::Seek(clip.start + panel.frame - clip.in_point));
            }
            if held.drag_started() {
                self.panel_drag = Some(PanelDrag { shot: shot.id, frame: panel.frame, frames: 0 });
            }
            if let Some(drag) = self.panel_drag.as_mut().filter(|drag| drag.shot == shot.id && drag.frame == panel.frame) {
                if let (Some(now), Some(from)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
                    // It stays between the panels beside it.
                    let (before, after) = (shot.panel_at(panel.frame - 1).frame, shot.panel_end(panel.frame));
                    let reach = (i64::from(before) + 1 - i64::from(panel.frame), i64::from(after) - 1 - i64::from(panel.frame));
                    drag.frames = (((now.x - from.x) / frame_width).round() as i64).clamp(reach.0, reach.1);
                }
                if held.drag_stopped() {
                    let to = i64::from(panel.frame) + drag.frames;
                    self.panel_drag = None;
                    if to != i64::from(panel.frame) {
                        actions.push(Action::Run("panel.move", json!({ "shot": shot.id.0, "frame": panel.frame, "to": to })));
                    }
                }
            }
            held.context_menu(|ui| {
                if ui.button("Remove Panel").on_hover_text("With what is written of it. Nothing drawn changes").clicked() {
                    actions.push(Action::Run("panel.remove", json!({ "shot": shot.id.0, "frame": panel.frame })));
                    ui.close();
                }
            });
        }
    }
}
