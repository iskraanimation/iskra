//! The Storyboard Report window (the user's of 2026-12-21): on how many frames of each shot the
//! camera sees each character and the like, as it will be in the Excel file, and under it what
//! each is named for, shot by shot, for a slip in a shot's names to be seen and put right
//! before it is written. It is laid out as the Import Animation window is.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::RichText;
use iskra_export::{CountedAs, Doubt, Looked, Namer, Thing};
use iskra_model::{Project, ShotId, StoryboardId};
use serde_json::{Value, json};

use crate::theme::{self, Theme};
use crate::{IskraApp, dialogs, form, items};

/// What a thread of the window's own is making: what was looked at, or where the file is.
type Job<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub struct ReportWindow {
    pub open: bool,
    /// What the camera sees, found on a thread of its own, and of which project and storyboard.
    pub looked: Option<Looked>,
    of: Option<(Arc<Project>, StoryboardId)>,
    looking: Option<Job<Looked>>,
    /// What things are counted as, where that was chosen by hand.
    pub counted_as: CountedAs,
    /// The thing a new name is being typed for, by its node, and the name so far.
    typing: Option<(u64, String)>,
    /// The file being written.
    writing: Option<Job<PathBuf>>,
    problem: Option<String>,
    /// Where the shots' names and the lists were drawn: by the node, and what the list shows.
    #[cfg(test)]
    pub rows: Vec<(u64, egui::Rect, egui::Rect)>,
    /// Where the field for another name was drawn, in the list that is open.
    #[cfg(test)]
    pub field: Option<egui::Rect>,
}

impl ReportWindow {
    /// A file is being written, or what goes in it is being found.
    pub fn busy(&self) -> bool {
        self.looking.is_some() || self.writing.is_some()
    }
}

/// What a job has come to, if it has ended.
fn ended<T>(job: &mut Option<Job<T>>, lost: &str) -> Option<Result<T, String>> {
    let result = match job.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(lost.to_string()),
    };
    *job = None;
    Some(result)
}

/// How a thing's node is said: what it is, and its name.
fn named_by(thing: &Thing) -> String {
    let what = match thing.namer {
        Namer::Group => "group",
        Namer::Peg => "peg",
        Namer::Layer => "layer",
    };
    format!("{what} {}", thing.named)
}

/// What is said of a doubt beside its row.
fn doubt_of(doubt: &Doubt) -> String {
    match doubt {
        Doubt::New => "still a new board's name".to_string(),
        Doubt::Like(other) => format!("nearly {other}"),
        Doubt::Unseen => "never in the camera's frame".to_string(),
    }
}

/// The commands that name each thing's node as it is counted, where that was chosen: a peg
/// keeps the `-P` that marks it as one. One that is left out keeps its name.
fn renames(looked: &Looked, counted_as: &CountedAs) -> Vec<Value> {
    let one = |thing: &Thing| {
        let name = counted_as.get(&thing.node).map(|name| name.trim()).filter(|name| !name.is_empty() && *name != thing.name)?;
        let (kind, name) = match thing.namer {
            Namer::Group => ("group", name.to_string()),
            Namer::Peg if thing.named.contains("-P") => ("peg", format!("{name}-P")),
            Namer::Peg => ("peg", name.to_string()),
            Namer::Layer => ("layer", name.to_string()),
        };
        Some(json!({ "id": format!("{kind}.rename"), "params": { kind: thing.node, "name": name } }))
    };
    looked.things.iter().filter_map(one).collect()
}

/// The report as a table: the shots down, the things across, and their totals.
fn table(ui: &mut egui::Ui, looked: &Looked, counted_as: &CountedAs, doubted: &[String]) {
    let report = looked.report(counted_as);
    let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
    let number = |ui: &mut egui::Ui, text: RichText| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text));
    };
    // An empty column last, which takes what is left of the width: the last of the numbers
    // would else be laid against the window's edge.
    let end = |ui: &mut egui::Ui| {
        ui.label("");
        ui.end_row();
    };
    egui::Grid::new("report table").num_columns(report.things.len() + 3).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
        ui.weak("Shot");
        ui.weak("Frames");
        for thing in &report.things {
            let doubt = doubted.contains(thing);
            ui.label(if doubt { RichText::new(thing).color(amber) } else { RichText::new(thing).strong() });
        }
        end(ui);
        for row in &report.rows {
            ui.label(&row.shot);
            number(ui, RichText::new(row.frames.to_string()).weak());
            for seen in &row.seen {
                let text = RichText::new(seen.to_string());
                number(ui, if *seen == 0 { text.weak() } else { text });
            }
            end(ui);
        }
        ui.strong("Total");
        number(ui, RichText::new(report.rows.iter().map(|row| row.frames).sum::<u32>().to_string()).strong());
        for at in 0..report.things.len() {
            number(ui, RichText::new(report.rows.iter().map(|row| row.seen[at]).sum::<u32>().to_string()).strong());
        }
        end(ui);
    });
}

/// Each shot's things, with what each is named for and what it is counted as, to be set by
/// hand. The thing whose shot was clicked, to be gone to.
fn matching(ui: &mut egui::Ui, window: &mut ReportWindow, looked: &Looked, doubts: &[Option<Doubt>]) -> Option<usize> {
    let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
    let columns = looked.report(&window.counted_as).things;
    let mut go = None;
    #[cfg(test)]
    window.rows.clear();
    egui::Grid::new("report names").num_columns(5).striped(true).show(ui, |ui| {
        for title in ["Shot", "Named by", "Frames", "Counts as", ""] {
            ui.weak(title);
        }
        ui.end_row();
        let mut before = None;
        for (at, thing) in looked.things.iter().enumerate() {
            let shot = &looked.shots[thing.row].1;
            // Its shot's name on the first of its rows alone.
            let title = if before == Some(thing.row) { RichText::new(shot).weak() } else { RichText::new(shot) };
            before = Some(thing.row);
            let link = ui.add(egui::Button::new(title).frame(false)).on_hover_text("Go to it: the shot, with this board in hand");
            if link.clicked() {
                go = Some(at);
            }
            ui.label(named_by(thing)).on_hover_text(format!("On the boards {}", thing.boards.join(", ")));
            ui.label(thing.frames().to_string());
            let by_hand = window.counted_as.get(&thing.node).cloned();
            let left = "Left out";
            let shown = match &by_hand {
                Some(name) if name.is_empty() => left,
                Some(name) => name,
                None => &thing.name,
            };
            let shown = match (&by_hand, &doubts[at]) {
                (Some(_), _) => RichText::new(shown).strong(),
                (None, Some(_)) => RichText::new(shown).color(amber),
                (None, None) => RichText::new(shown),
            };
            // It stays open while a name is typed in it, and closes once one is chosen.
            let list = egui::ComboBox::from_id_salt(("report as", thing.node)).width(form::FIELD_WIDTH).selected_text(shown);
            let mut to = None;
            let list = list.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
                if ui.selectable_label(by_hand.is_none(), format!("By its name: {}", thing.name)).clicked() {
                    to = Some(None);
                }
                if ui.selectable_label(by_hand.as_deref() == Some(""), left).clicked() {
                    to = Some(Some(String::new()));
                }
                ui.separator();
                for name in columns.iter().filter(|name| **name != thing.name) {
                    if ui.selectable_label(by_hand.as_ref() == Some(name), name).clicked() {
                        to = Some(Some(name.clone()));
                    }
                }
                ui.separator();
                if window.typing.as_ref().is_none_or(|(node, _)| *node != thing.node) {
                    window.typing = Some((thing.node, String::new()));
                }
                if let Some((_, text)) = &mut window.typing {
                    let field = ui.add(egui::TextEdit::singleline(text).hint_text("Another name").desired_width(form::FIELD_WIDTH));
                    #[cfg(test)]
                    {
                        window.field = Some(field.rect);
                    }
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !text.trim().is_empty() {
                        to = Some(Some(text.trim().to_string()));
                    }
                }
                if to.is_some() {
                    ui.close();
                }
            });
            #[cfg(test)]
            window.rows.push((thing.node, link.rect, list.response.rect));
            list.response.on_hover_text("The column its frames are counted in");
            if let Some(to) = to {
                window.typing = None;
                match to {
                    Some(name) => window.counted_as.insert(thing.node, name),
                    None => window.counted_as.remove(&thing.node),
                };
            }
            match &doubts[at] {
                Some(doubt) => ui.colored_label(amber, doubt_of(doubt)),
                None => ui.label(""),
            };
            ui.end_row();
        }
    });
    go
}

impl IskraApp {
    /// Open the report of the storyboard in hand, with nothing set by hand.
    pub(crate) fn open_report(&mut self) {
        self.report = ReportWindow { open: true, ..Default::default() };
    }

    /// Have the open storyboard looked at, on a thread of its own.
    fn look_at_boards(&mut self, project: &Arc<Project>, board: StoryboardId) {
        let shots: Vec<ShotId> = project.storyboard(board).map_or(Vec::new(), |board| board.clips().iter().map(|clip| clip.shot).collect());
        let whole = self.printable(&shots);
        let (send, receive) = channel();
        std::thread::spawn(move || {
            let _ = send.send(iskra_export::look_at(&whole, board).map_err(|why| why.to_string()));
        });
        (self.report.of, self.report.looking) = (Some((project.clone(), board)), Some(receive));
    }

    /// Write the report as the window has it to the Excel file at `path`; with the shots' names
    /// to be put right, those first, as one step.
    pub(crate) fn report_to(&mut self, path: PathBuf) {
        let (Some(board), Some(looked)) = (self.storyboard, self.report.looked.clone()) else { return };
        self.report.problem = None;
        let commands = if self.prefs.report_rename { renames(&looked, &self.report.counted_as) } else { Vec::new() };
        if !commands.is_empty() {
            self.keep_locked();
            if let Err(why) = self.session.execute("edit.batch", json!({ "commands": commands, "title": "Rename for the Report" })) {
                self.report.problem = Some(format!("The shots were not renamed, and nothing was written: {why}"));
                return;
            }
            self.log.say(format!("export.report: {} renamed in the shots", commands.len()));
        }
        let shots: Vec<ShotId> = looked.shots.iter().map(|(shot, ..)| *shot).collect();
        let (project, counted_as) = (self.printable(&shots), self.report.counted_as.clone());
        let (send, receive) = channel();
        std::thread::spawn(move || {
            let written = iskra_export::export_visible(&project, board, &counted_as, &path);
            let _ = send.send(written.map(|_| path).map_err(|why| why.to_string()));
        });
        self.report.writing = Some(receive);
    }

    /// The Storyboard Report window, and the file it is writing.
    pub(crate) fn report_window(&mut self, ctx: &egui::Context) {
        match ended(&mut self.report.writing, "The report could not be written") {
            // Done with. The file is not opened (the user's of 2026-12-21).
            Some(Ok(path)) => {
                self.report.open = false;
                self.log.say(format!("export.report: written to {}", path.display()));
            }
            // Said by the window, or where it was closed meanwhile, by the status bar.
            Some(Err(why)) if self.report.open => self.report.problem = Some(why),
            Some(Err(why)) => self.error = Some(why),
            None => {}
        }
        if self.report.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.report.open {
            return;
        }
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)).cloned() else {
            self.report.open = false;
            return;
        };
        match ended(&mut self.report.looking, "The boards could not be looked at") {
            Some(Ok(looked)) => (self.report.looked, self.report.problem) = (Some(looked), None),
            Some(Err(why)) => (self.report.looked, self.report.problem) = (None, Some(why)),
            None => {}
        }
        // Looked at again where anything was changed since, the last shown meanwhile.
        let stale = self.report.of.as_ref().is_none_or(|(of, at)| !Arc::ptr_eq(of, &project) || *at != board.id);
        if stale && self.report.looking.is_none() {
            self.look_at_boards(&project, board.id);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let mut window = std::mem::take(&mut self.report);
        let looked = window.looked.clone().unwrap_or_default();
        let doubts = looked.doubts(&window.counted_as);
        let (mut asked, mut go) = (false, None);
        let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        egui::Window::new("Storyboard Report")
            .collapsible(false)
            .resizable(true)
            .default_size([660.0, 620.0])
            .min_size([440.0, 320.0])
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
                // The buttons and what may be wrong stay at the foot, however the window is sized.
                egui::Panel::bottom("report foot").frame(egui::Frame::NONE).show(ui, |ui| {
                    ui.add_space(4.0);
                    // Which names may be wrong, and where: the first few, as the list may be long.
                    let doubted = looked.things.iter().zip(&doubts).filter_map(|(thing, doubt)| {
                        let doubt = doubt.as_ref()?;
                        Some(format!("{} in {} ({})", thing.name, looked.shots[thing.row].1, doubt_of(doubt)))
                    });
                    let doubted: Vec<String> = doubted.collect();
                    if !doubted.is_empty() {
                        let more = if doubted.len() > 4 { format!(", and {} more", doubted.len() - 4) } else { String::new() };
                        let said = format!("To look at: {}{more}", doubted[..doubted.len().min(4)].join(", "));
                        ui.add(egui::Label::new(RichText::new(said).color(amber)).wrap());
                    }
                    if let Some(problem) = &window.problem {
                        ui.add(egui::Label::new(RichText::new(problem).color(ui.visuals().error_fg_color)).wrap());
                    }
                    let changes = renames(&looked, &window.counted_as).len();
                    let hint = "On Export, the group, peg or layer each corrected name comes from is named as it is counted, in its shot. One step to undo";
                    ui.add_enabled(changes > 0, egui::Checkbox::new(&mut self.prefs.report_rename, "Put the corrected names into the shots too"))
                        .on_hover_text(hint)
                        .on_disabled_hover_text("Nothing in the list is counted as another name");
                    ui.horizontal(|ui| {
                        // Not while the boards are looked at again: a name may be of one that is gone.
                        let can = window.looked.is_some() && !window.busy() && !stale;
                        if ui.add_enabled(can, egui::Button::new("Export…")).on_hover_text("As an Excel file").clicked() {
                            asked = true;
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                        if window.busy() {
                            ui.spinner();
                            ui.weak(if window.writing.is_some() { "Writing…" } else { "Looking at the boards…" });
                        }
                    });
                    ui.add_space(2.0);
                });
                if window.looked.is_none() {
                    return;
                }
                egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                    let of = looked.things.iter().zip(&doubts).filter(|(_, doubt)| doubt.is_some());
                    let doubted: Vec<String> = of.map(|(thing, _)| thing.name.clone()).collect();
                    egui::CollapsingHeader::new(format!("Frames in the camera's view: {}", board.name))
                        .id_salt("report table header")
                        .default_open(true)
                        .show(ui, |ui| table(ui, &looked, &window.counted_as, &doubted));
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new("Names, shot by shot").id_salt("report names header").default_open(true).show(ui, |ui| {
                        go = matching(ui, &mut window, &looked, &doubts);
                    });
                });
            });
        window.open = !close;
        self.report = window;
        // To the first frame it is seen on, with its first board in hand.
        if let Some(thing) = go.and_then(|at| looked.things.get(at))
            && let Some(clip) = board.clip(looked.shots[thing.row].0)
        {
            let frame = clip.start + thing.seen.iter().position(|seen| *seen).unwrap_or(0) as u32;
            self.item_actions(ctx, vec![items::Action::SelectShot(clip.shot), items::Action::Seek(frame), items::Action::SelectLayer(thing.first)]);
        }
        if asked && let Some(path) = dialogs::export_report(&format!("{} {} Report", self.name(), board.name)) {
            self.report_to(path);
        }
    }
}
