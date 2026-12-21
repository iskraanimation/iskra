//! The Export Layout window (the user's of 2026-12-21): a picture of each shot of the
//! storyboard with all that its camera passes over, to draw its background by
//! (`iskra_export::layouts`). Its options are down the left, and on the right is one of the
//! pictures, made again on a thread of its own as they change.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{RichText, TextureHandle, TextureOptions, vec2};
use iskra_export::{Layout, LayoutFormat, LayoutOptions, NAME_PARTS};
use iskra_model::{Project, ShotId, Storyboard};

use crate::theme::{self, Theme};
use crate::{IskraApp, dialogs, form};

/// The longer side of the picture shown, in pixels.
const PREVIEW: u32 = 1100;

/// Which of the storyboard's shots layouts are made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Range {
    #[default]
    All,
    Selected,
    Current,
}

/// What the picture shown is made of: the layout, and what else changes it.
#[derive(Clone)]
struct Shown {
    project: Arc<Project>,
    layout: Layout,
    frames: bool,
    alpha: bool,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        // By another name it is the same picture.
        let named = Layout { file: self.layout.file.clone(), ..other.layout.clone() };
        Arc::ptr_eq(&self.project, &other.project) && self.layout == named && (self.frames, self.alpha) == (other.frames, other.alpha)
    }
}

/// The files being written: how many are done, and whether to stop.
struct Writing {
    ended: Receiver<Result<Vec<PathBuf>, String>>,
    done: Arc<AtomicUsize>,
    of: usize,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct LayoutWindow {
    pub open: bool,
    /// Where the files of a project that has no file yet go. That of one that has is kept in the
    /// preferences, as the options and the range are.
    pub folder: Option<PathBuf>,
    /// Which of the layouts is shown.
    at: usize,
    shown: Option<(Shown, Result<TextureHandle, String>)>,
    #[allow(clippy::type_complexity)]
    making: Option<(Shown, Receiver<Result<egui::ColorImage, String>>)>,
    writing: Option<Writing>,
    problem: Option<String>,
    /// How many pictures were made to be shown: for tests.
    #[cfg(test)]
    pub made: usize,
}

impl LayoutWindow {
    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }

    #[cfg(test)]
    pub fn settled(&self) -> bool {
        !self.busy() && self.making.is_none()
    }
}

/// The options, down the left of the window.
///
/// `range` is the shots they are made of, of which there are `picked` selected and maybe one in
/// hand (`current`), and `folder` where the files go: each is changed where another is chosen.
fn options_ui(ui: &mut egui::Ui, o: &mut LayoutOptions, project: &Project, (range, picked, current): (&mut Range, usize, bool), folder: &mut Option<PathBuf>) {
    form::row(ui, "Shots", |ui| {
        ui.vertical(|ui| {
            ui.radio_value(range, Range::All, "All");
            ui.add_enabled_ui(picked > 0, |ui| ui.radio_value(range, Range::Selected, format!("Selected ({picked})")))
                .response
                .on_disabled_hover_text("No shots are selected on the Storyboard timeline");
            ui.add_enabled_ui(current, |ui| ui.radio_value(range, Range::Current, "Current"));
        });
    });
    form::row(ui, "A picture for", |ui| {
        ui.radio_value(&mut o.panels, false, "Each shot").on_hover_text("As its boards are on the first frame of its cut");
        ui.radio_value(&mut o.panels, true, "Each panel").on_hover_text("As its boards are where the panel starts, with what the camera passes over in it");
    });
    ui.separator();
    form::row(ui, "Folder", |ui| {
        ui.vertical(|ui| {
            if let Some(folder) = folder.as_ref() {
                let name = folder.file_name().map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned());
                ui.add(egui::Label::new(name).truncate()).on_hover_text(folder.display().to_string());
            }
            if ui.button("Choose…").clicked()
                && let Some(chosen) = dialogs::render_folder()
            {
                *folder = Some(chosen);
            }
        });
    });
    form::row(ui, "File name", |ui| {
        ui.add(egui::TextEdit::singleline(&mut o.pattern).desired_width(form::FIELD_WIDTH));
        ui.menu_button("+", |ui| {
            for (part, what) in NAME_PARTS {
                if ui.button(part).on_hover_text(what).clicked() {
                    // After what is there, apart from it.
                    if !o.pattern.is_empty() && !o.pattern.ends_with('_') {
                        o.pattern.push('_');
                    }
                    o.pattern.push_str(part);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Put a part into the name: the shot's, the panel's number and so on");
    });
    form::row(ui, "Format", |ui| {
        egui::ComboBox::from_id_salt("layout format").selected_text(o.format.label()).width(form::FIELD_WIDTH).show_ui(ui, |ui| {
            for format in LayoutFormat::ALL {
                ui.selectable_value(&mut o.format, format, format.label());
            }
        });
    });
    form::row(ui, "", |ui| {
        ui.add_enabled(o.format.has_alpha(), egui::Checkbox::new(&mut o.alpha, "Transparent"))
            .on_hover_text("Nothing under the boards; else they are on white. In a PSD the layer of the paper is there, and hidden")
            .on_disabled_hover_text("A JPEG has no transparency");
    });
    ui.separator();
    form::row(ui, "Size", |ui| {
        ui.add(egui::DragValue::new(&mut o.scale).range(5.0..=1000.0).speed(1.0).max_decimals(1).suffix(" %"))
            .on_hover_text("How large the camera's frame is on the picture, of the shot's own size: 200 % is twice as wide and as high");
        let [wide, high] = [project.settings.width, project.settings.height].map(|side| f64::from(side) * o.scale / 100.0);
        ui.weak(format!("{wide:.0} × {high:.0} px"));
    });
    form::row(ui, "", |ui| {
        let hint = "The smallest of the camera's frames in a picture is as large as the size set, so that the picture is sharp where the camera is nearest";
        ui.checkbox(&mut o.fit_smallest, "Scale to the smallest frame").on_hover_text(hint);
    });
    form::row(ui, "Expand", |ui| {
        ui.add(egui::DragValue::new(&mut o.expand).range(0.0..=400.0).speed(0.5).max_decimals(1).suffix(" %"))
            .on_hover_text("How much wider and higher the picture is than what the camera passes over");
    });
    form::row(ui, "Limit size", |ui| {
        let mut on = o.limit.is_some();
        if ui.checkbox(&mut on, "").on_hover_text("The most pixels along the longer side of a picture: a larger one is made smaller").changed() {
            o.limit = on.then_some(8192);
        }
        if let Some(limit) = &mut o.limit {
            ui.add(egui::DragValue::new(limit).range(256..=16_384).speed(8.0).suffix(" px"));
        }
    });
    ui.separator();
    form::row(ui, "Camera", |ui| {
        let hint = "The camera's frame is drawn on each of its keyframes and at both ends, lettered in their order, with the frames of the shot it is there on";
        ui.checkbox(&mut o.frames, "Draw its frames").on_hover_text(hint);
    });
}

impl IskraApp {
    pub(crate) fn open_layouts(&mut self) {
        let window = &mut self.layout_window;
        (window.open, window.problem, window.at) = (true, None, 0);
    }

    /// Where layouts go: the folder chosen for this project, or *Layouts* beside its file.
    pub(crate) fn layout_folder(&self) -> Option<PathBuf> {
        let Some(path) = self.session.path() else { return self.layout_window.folder.clone() };
        self.prefs.layout_folders.get(path).cloned().or_else(|| Some(path.parent()?.join("Layouts")))
    }

    /// Have this project's layouts go into `folder` from now on.
    pub(crate) fn set_layout_folder(&mut self, folder: PathBuf) {
        match self.session.path() {
            Some(path) => drop(self.prefs.layout_folders.insert(path.to_path_buf(), folder)),
            None => self.layout_window.folder = Some(folder),
        }
    }

    /// The shots layouts are made of: as was chosen, or all while there are none of that kind.
    pub(crate) fn layout_range(&self, board: &Storyboard) -> Range {
        match self.prefs.layout_range {
            Range::Selected if !board.clips().iter().any(|clip| self.storyboard_view.picked_shots.contains(&clip.shot)) => Range::All,
            Range::Current if !self.shot.is_some_and(|shot| board.clip(shot).is_some()) => Range::All,
            range => range,
        }
    }

    /// The layouts the window's options ask for.
    pub(crate) fn asked_layouts(&self, project: &Project, board: &Storyboard) -> Vec<Layout> {
        let picked = &self.storyboard_view.picked_shots;
        let current = self.shot.into_iter().collect::<Vec<ShotId>>();
        let shots = match self.layout_range(board) {
            Range::All => None,
            Range::Selected => Some(picked.as_slice()),
            Range::Current => Some(current.as_slice()),
        };
        iskra_export::layouts(project, board.id, shots, &self.prefs.layout_options, &self.name())
    }

    /// Make the layouts and write them into `folder`, on a thread of its own.
    pub(crate) fn write_layouts(&mut self, layouts: Vec<Layout>, folder: PathBuf) {
        let shots: Vec<ShotId> = layouts.iter().map(|layout| layout.shot).collect();
        let (project, options) = (self.printable(&shots), self.prefs.layout_options.clone());
        let (send, ended) = channel();
        let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        self.layout_window.problem = None;
        self.layout_window.writing = Some(Writing { ended, done: done.clone(), of: layouts.len(), stop: stop.clone() });
        std::thread::spawn(move || {
            let progress = |count: usize, _: usize| {
                done.fetch_max(count, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            let _ = send.send(iskra_export::export_layouts(&project, &layouts, &options, &folder, &progress).map_err(|why| why.to_string()));
        });
    }

    /// Have the picture of `wanted` made, to be shown.
    fn make_layout_preview(&mut self, wanted: Shown) {
        let project = self.printable(&[wanted.layout.shot]);
        let options = self.prefs.layout_options.clone();
        let (send, receive) = channel();
        let (layout, alpha) = (wanted.layout.clone(), wanted.alpha);
        std::thread::spawn(move || {
            let made = iskra_export::layout_picture(&project, &layout, &options, Some(PREVIEW)).map(|([width, height], picture)| {
                let space = project.settings.working_space;
                let settings = iskra_export::Settings { alpha, ..Default::default() };
                let image = iskra_render::finish(width, height, &iskra_export::on_matte(&picture, space, &settings), space);
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], image.pixels.as_flattened())
            });
            let _ = send.send(made.map_err(|why| why.to_string()));
        });
        self.layout_window.making = Some((wanted, receive));
    }

    /// The Export Layout window, and the files it is writing.
    pub(crate) fn layouts_window(&mut self, ctx: &egui::Context) {
        if let Some(writing) = &self.layout_window.writing {
            let ended = match writing.ended.try_recv() {
                Ok(ended) => Some(ended),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("The layouts could not be written".to_string())),
            };
            let stopped = writing.stop.load(Ordering::Relaxed);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            if let Some(ended) = ended {
                self.layout_window.writing = None;
                match ended {
                    // Done with, as the Storyboard Report's window is; nothing is opened.
                    Ok(files) => {
                        self.layout_window.open = false;
                        self.log.say(format!(
                            "export.layout: {} written to {}",
                            files.len(),
                            files.first().and_then(|file| file.parent()).unwrap_or(std::path::Path::new("")).display()
                        ));
                    }
                    Err(_) if stopped => self.layout_window.problem = Some("Stopped. The files written so far are left".to_string()),
                    Err(why) if self.layout_window.open => self.layout_window.problem = Some(why),
                    Err(why) => self.error = Some(why),
                }
            }
        }
        if !self.layout_window.open {
            // Its picture is let go of.
            self.layout_window.shown = None;
            return;
        }
        let project = self.session.project().clone();
        let Some(board) = self.storyboard.and_then(|id| project.storyboard(id)).cloned() else {
            self.layout_window.open = false;
            return;
        };
        let picked = board.clips().iter().filter(|clip| self.storyboard_view.picked_shots.contains(&clip.shot)).count();
        let current = self.shot.is_some_and(|shot| board.clip(shot).is_some());
        let range = self.layout_range(&board);
        let layouts = self.asked_layouts(&project, &board);
        self.layout_window.at = self.layout_window.at.min(layouts.len().saturating_sub(1));
        self.show_layout_preview(ctx, &project, layouts.get(self.layout_window.at));
        let folder = self.layout_folder();
        let there = folder.as_ref().map_or(0, |folder| layouts.iter().filter(|layout| folder.join(&layout.file).exists()).count());

        let mut window = std::mem::take(&mut self.layout_window);
        let mut options = self.prefs.layout_options.clone();
        let (mut asked, mut chosen_range, mut chosen_folder) = (false, range, folder.clone());
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let shell = egui::Window::new("Export Layout").collapsible(false).resizable(true).default_size(vec2(900.0, 540.0)).min_size(vec2(660.0, 420.0));
        shell.show(ctx, |ui| {
            let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
            egui::Panel::bottom("layout foot").show(ui, |ui| {
                ui.add_space(4.0);
                if there > 0 && !window.busy() {
                    let said = if there == 1 {
                        "1 file of these names is there already, and is written over".to_string()
                    } else {
                        format!("{there} files of these names are there already, and are written over")
                    };
                    ui.colored_label(amber, said);
                }
                if let Some(problem) = &window.problem {
                    ui.add(egui::Label::new(RichText::new(problem).color(ui.visuals().error_fg_color)).wrap());
                }
                ui.horizontal(|ui| {
                    if let Some(writing) = &window.writing {
                        let done = writing.done.load(Ordering::Relaxed);
                        let bar = egui::ProgressBar::new(done as f32 / writing.of.max(1) as f32).text(format!("{done} of {}", writing.of));
                        ui.add(bar.desired_width(220.0));
                        if ui.button("Stop").clicked() {
                            writing.stop.store(true, Ordering::Relaxed);
                        }
                    } else {
                        let label = if layouts.len() == 1 { "Export 1 Picture".to_string() } else { format!("Export {} Pictures", layouts.len()) };
                        let why =
                            if layouts.is_empty() { "There are no shots to make pictures of" } else { "Choose a folder first: the project has no file yet" };
                        asked = ui.add_enabled(!layouts.is_empty() && folder.is_some(), egui::Button::new(label)).on_disabled_hover_text(why).clicked();
                    }
                    if ui.button("Close").clicked() {
                        open = false;
                    }
                });
                ui.add_space(2.0);
            });
            egui::Panel::left("layout options").resizable(false).exact_size(320.0).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.add_enabled_ui(!window.busy(), |ui| options_ui(ui, &mut options, &project, (&mut chosen_range, picked, current), &mut chosen_folder));
                });
            });
            egui::CentralPanel::default().show(ui, |ui| preview_ui(ui, &mut window, &layouts));
        });
        window.open = open;
        self.layout_window = window;
        self.prefs.layout_options = options;
        // Only what was chosen: a range there are no shots of just now is still the one wanted.
        if chosen_range != range {
            self.prefs.layout_range = chosen_range;
        }
        if chosen_folder != folder
            && let Some(folder) = chosen_folder
        {
            self.set_layout_folder(folder);
        }
        if asked && let Some(folder) = folder {
            self.write_layouts(layouts, folder);
        }
    }

    /// Take the picture that was made, and have another made where the one shown is not of
    /// `layout` as the options have it: one at a time, the last shown meanwhile.
    fn show_layout_preview(&mut self, ctx: &egui::Context, project: &Arc<Project>, layout: Option<&Layout>) {
        if let Some((of, receive)) = &self.layout_window.making {
            let made = match receive.try_recv() {
                Ok(made) => Some(made),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("The picture could not be made".to_string())),
            };
            match made {
                Some(made) => {
                    let made = made.map(|image| ctx.load_texture("layout preview", image, TextureOptions::LINEAR));
                    self.layout_window.shown = Some((of.clone(), made));
                    self.layout_window.making = None;
                    #[cfg(test)]
                    {
                        self.layout_window.made += 1;
                    }
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(30)),
            }
        }
        let options = &self.prefs.layout_options;
        let alpha = options.alpha && options.format.has_alpha();
        let wanted = layout.map(|layout| Shown { project: project.clone(), layout: layout.clone(), frames: options.frames, alpha });
        if let Some(wanted) = wanted
            && self.layout_window.making.is_none()
            && self.layout_window.shown.as_ref().is_none_or(|(of, _)| *of != wanted)
        {
            self.make_layout_preview(wanted);
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }
}

/// One of the pictures, with its file's name and its size, and arrows to the others.
fn preview_ui(ui: &mut egui::Ui, window: &mut LayoutWindow, layouts: &[Layout]) {
    let Some(layout) = layouts.get(window.at) else {
        ui.centered_and_justified(|ui| ui.weak("There are no shots to make pictures of"));
        return;
    };
    ui.horizontal(|ui| {
        if ui.add_enabled(window.at > 0, egui::Button::new("‹")).clicked() {
            window.at -= 1;
        }
        if ui.add_enabled(window.at + 1 < layouts.len(), egui::Button::new("›")).clicked() {
            window.at += 1;
        }
        ui.weak(format!("{} of {}", window.at + 1, layouts.len()));
        ui.add(egui::Label::new(&layout.file).truncate());
    });
    ui.horizontal(|ui| {
        let size = format!("{} × {} px", layout.size[0], layout.size[1]);
        if layout.limited {
            let amber = Theme::of(ui.ctx()).colour(theme::Role::Warning);
            ui.colored_label(amber, format!("{size}, made smaller")).on_hover_text("At the size set it would be larger than a picture is allowed to be");
        } else {
            ui.weak(size);
        }
    });
    match &window.shown {
        Some((_, Ok(texture))) => {
            let (room, size) = (ui.available_size(), texture.size_vec2());
            let shown = size * (room.x / size.x).min(room.y / size.y).min(1.0);
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(shown, egui::Sense::hover());
                // Under what is transparent, a grey that both dark lines and white are seen on.
                ui.painter().rect_filled(rect, 0.0, egui::Color32::from_gray(150));
                egui::Image::new((texture.id(), shown)).paint_at(ui, rect);
            });
        }
        Some((_, Err(why))) => drop(ui.colored_label(ui.visuals().error_fg_color, why)),
        None => drop(ui.spinner()),
    }
}
