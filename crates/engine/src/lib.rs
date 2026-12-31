//! The headless engine (plan §3). A [`Session`] holds the project snapshot and its undo
//! history, and every action is a command: a stable id plus JSON parameters, dispatched by
//! [`Session::execute`]. The GUI, tests, and later the CLI and MCP server all go through it.

mod commands;
mod history;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use iskra_model::{ArtLayerKind, DrawingId, PoolDrawing, Project, Shot, ShotId};
use iskra_store::{LoadReport, ProjectStore};
use serde_json::Value;

pub use commands::{Command, Found, Renaming, commands};
pub use history::{History, HistoryEntry};

pub type Result<T> = std::result::Result<T, EngineError>;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("unknown command `{0}`")]
    UnknownCommand(String),
    #[error("`{id}`: invalid parameters: {source}")]
    BadParams { id: &'static str, source: serde_json::Error },
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Store(#[from] iskra_store::StoreError),
}

/// One open project, its undo history and the file it is saved in.
#[derive(Default)]
pub struct Session {
    history: History,
    /// The project file, once the project has been saved or opened.
    store: Option<Box<dyn ProjectStore>>,
    /// The snapshot that is in the file.
    saved: Option<Arc<Project>>,
    /// What was last cut or copied from a drawing: each art layer's lifted pixels.
    clipboard: Vec<(ArtLayerKind, iskra_model::ArtContent)>,
    /// The nodes that were last copied, as a template of them: what `node.paste` puts into a shot.
    copied_nodes: Option<Arc<Project>>,
    /// A stroke a client has painted already, which `drawing.stroke` takes in place of painting
    /// it again when it is the very same stroke on the very same pixels.
    painted: Option<Painted>,
    /// The run of `text.type`, or of `text.setFormat`, that the next of the same into the same
    /// box joins: the command and the box (its layer, drawing and place), where the history was
    /// before the run, and where it was after its last step. A step of anything else between
    /// ends the run.
    typing: Option<((&'static str, u64, u64, usize), history::Mark, history::Mark)>,
    /// What runs `script.run`: the script engine, which is a crate of its own above this one
    /// (`iskra-script`) and gives itself to a session with [`Session::set_script_runner`].
    script: Option<ScriptRunner>,
    /// The commands scripts add (plan §9.4), run by id as any command is.
    script_commands: Vec<ScriptCommand>,
    /// What is locked where a window works, which no command changes
    /// ([`Session::keep_locked`]), and whether the command that is running keeps to that.
    keeps_locked: Option<(ShotId, Locks)>,
    keeping: bool,
    /// Whether the project file is held against other instances of the app while it is open
    /// ([`Session::hold_files`]), and its lock while it is.
    holds_files: bool,
    lock: Option<iskra_store::ProjectLock>,
}

/// Runs a script against a session and gives back what came of it, as `script.run` returns it.
pub type ScriptRunner = fn(&mut Session, &ScriptRequest) -> Result<Value>;

/// A script to run (plan §9).
#[derive(Clone, Debug, Default)]
pub struct ScriptRequest {
    pub code: String,
    /// The script's name, a file's for one: what its undo step and its errors are called.
    pub name: String,
    /// What the script is given as in hand, where a window would have it: the shot, the
    /// layer, the frame, as an object of JSON. A window gives its own.
    pub in_hand: Value,
    /// The script may write files, and read them outside the project's folder.
    pub write_files: bool,
    /// The command of the script's to run, where the script adds commands: its file is run to
    /// add them, and then that one's `run`.
    pub command: Option<String>,
    /// The answers to the script's dialogs, in the order it asks them: each the values of its
    /// fields by name, or null for one cancelled. A dialog the run has no answer for stops it,
    /// and is the outcome's to ask; answered, the script is run again from its start.
    pub answers: Vec<Value>,
}

/// A command a script adds (plan §9.4), with the script that has it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptCommand {
    pub id: String,
    pub title: String,
    /// The menu it is in, by its title; none for the Scripts menu.
    pub menu: Option<String>,
    /// The script, and its file's name.
    pub code: String,
    pub file: String,
    /// The script adds it with `iskra.command`, and runs it by its `run`; else the command is
    /// the whole script.
    pub added: bool,
}

impl ScriptCommand {
    /// What runs it.
    pub fn request(&self) -> ScriptRequest {
        ScriptRequest { code: self.code.clone(), name: self.title.clone(), command: self.added.then(|| self.id.clone()), ..Default::default() }
    }
}

/// Which rows of a shot are locked ([`Session::keep_locked`]).
#[derive(Clone, Debug)]
pub enum Locks {
    /// The shot's own, as the Animation page has them ([`Shot::locked_rows`]).
    OfShot,
    /// These, which a window keeps itself, as the Storyboard page does.
    Rows(BTreeSet<u64>),
}

/// A place in the history to fold what came after it into one step, with
/// [`Session::fold`].
#[derive(Clone, Copy, Debug)]
pub struct HistoryMark(history::Mark);

/// A stroke as a client painted it while it was drawn, offered to the next `drawing.stroke`
/// ([`Session::offer_painted`]). Painting a large brush's stroke anew takes long enough to be
/// felt when the pen lifts. The command takes `after` only if each of these is what it would
/// paint with and `before` is what is on the art layer, so the result is the same either way;
/// otherwise it paints the stroke itself.
#[derive(Clone, Debug)]
pub struct Painted {
    pub layer: u64,
    pub frame: u32,
    pub art_layer: ArtLayerKind,
    /// The brush the stroke was painted with: on free colour, with the colour it was painted in.
    pub brush: iskra_drawing::BrushSettings,
    pub points: Vec<iskra_drawing::StrokePoint>,
    pub swatch: iskra_drawing::SwatchId,
    pub protect: Vec<iskra_drawing::SwatchId>,
    pub mode: iskra_drawing::PaintMode,
    /// The art layer before the stroke, and with it.
    pub before: iskra_model::ArtContent,
    pub after: iskra_model::ArtContent,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    /// A session with the project the app opens with ([`Project::fresh`]): as `new`, and
    /// with a board in its shot.
    pub fn fresh() -> Self {
        let mut session = Self::default();
        session.replace(Arc::new(Project::fresh()), None);
        session
    }

    /// Hold the project file against other instances of the app from here on: one opens
    /// a file another has open, or saves over it, with [`iskra_store::StoreError::InUse`]. For
    /// the app's own session: a tool or a test that opens a file beside the app does not.
    pub fn hold_files(&mut self) {
        self.holds_files = true;
    }

    /// The lock to take for the project file at `path` before it becomes the session's: none
    /// where files are not held or the session holds that one already. Fails where another
    /// instance holds it.
    pub(crate) fn lock_for(&self, path: &Path) -> Result<Option<iskra_store::ProjectLock>> {
        if !self.holds_files || self.lock.as_ref().is_some_and(|lock| lock.is_of(path)) {
            return Ok(None);
        }
        Ok(Some(iskra_store::ProjectLock::take(path)?))
    }

    /// The session's file is now the one `lock` was taken for (as [`Session::lock_for`] gave
    /// it), or none: the lock held before is let go where it is not that file's.
    pub(crate) fn hold(&mut self, lock: Option<iskra_store::ProjectLock>) {
        let path = self.path().map(Path::to_path_buf);
        match (lock, path) {
            (Some(lock), _) => self.lock = Some(lock),
            (None, Some(path)) if self.lock.as_ref().is_some_and(|held| held.is_of(&path)) => {}
            (None, _) => self.lock = None,
        }
    }

    /// The file the project is saved in, if it has one yet.
    pub fn path(&self) -> Option<&Path> {
        self.store.as_deref().map(ProjectStore::path)
    }

    /// The project has changes that are not in its file, or has no file yet.
    pub fn is_dirty(&self) -> bool {
        !self.saved.as_ref().is_some_and(|saved| Arc::ptr_eq(saved, self.project()))
    }

    /// Make `project` the open project, with a fresh history. `store` is its file, which holds
    /// exactly this snapshot.
    fn replace(&mut self, project: Arc<Project>, store: Option<Box<dyn ProjectStore>>) {
        self.saved = store.is_some().then(|| project.clone());
        self.history = History::new(project);
        self.store = store;
    }

    /// Begin the history anew with `project`, which is the open one changed as a part of opening
    /// it: its file stays its file, and does not hold it yet.
    fn begin_anew(&mut self, project: Arc<Project>) {
        self.history = History::new(project);
        self.saved = None;
        self.typing = None;
    }

    /// The current project snapshot. Cloning the `Arc` gives a stable view for rendering or
    /// saving while editing continues.
    pub fn project(&self) -> &Arc<Project> {
        self.history.state()
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// The vector shapes last cut or copied, of every art layer that had any, bottom first:
    /// what the scatter brush sprays from the clipboard. Empty where none were.
    pub fn clipboard_shapes(&self) -> Vec<iskra_model::VectorShape> {
        let vector = self.clipboard.iter().filter_map(|(_, art)| if let iskra_model::ArtContent::Vector(art) = art { Some(art) } else { None });
        vector.flat_map(|art| art.shapes().iter().cloned()).collect()
    }

    /// Run the command `id` with `params` and return its result.
    pub fn execute(&mut self, id: &str, params: Value) -> Result<Value> {
        if let Some(command) = commands().iter().find(|c| c.id == id) {
            // One command may run others, each by its own id.
            let outer = std::mem::replace(&mut self.keeping, commands::keeps_locked(id));
            let result = (command.run)(self, params);
            self.keeping = outer;
            return result;
        }
        // A script's command, run by its script.
        let request = self.script_commands.iter().find(|c| c.id == id).map(ScriptCommand::request);
        match (request, self.script) {
            (Some(request), Some(runner)) => runner(self, &request),
            _ => Err(EngineError::UnknownCommand(id.to_string())),
        }
    }

    /// From now on, turn down a command that would change what is locked on the rows of a shot
    /// ([`iskra_model::Shot::locks_node_in`]); of none with `None`, as it starts. It is for a
    /// window, where a lock keeps the user's hand off a row. Commands of the shot as a whole
    /// or of the project, as its length or a palette, change what is locked all the same.
    pub fn keep_locked(&mut self, locks: Option<(ShotId, Locks)>) {
        self.keeps_locked = locks;
    }

    /// Let this session run scripts with `runner` (see [`ScriptRunner`]).
    pub fn set_script_runner(&mut self, runner: ScriptRunner) {
        self.script = Some(runner);
    }

    /// The commands scripts add, in place of those there were.
    pub fn set_script_commands(&mut self, commands: Vec<ScriptCommand>) {
        self.script_commands = commands;
    }

    pub fn script_commands(&self) -> &[ScriptCommand] {
        &self.script_commands
    }

    /// Offer the next `drawing.stroke` the stroke as it was painted already (see [`Painted`]).
    pub fn offer_painted(&mut self, painted: Painted) {
        self.painted = Some(painted);
    }

    /// Let go of a stroke that was offered and not taken.
    pub fn forget_painted(&mut self) {
        self.painted = None;
    }

    /// Apply `f` to a copy of the project and make the result the next undo step, named `label`.
    /// Nothing is recorded when `f` fails or changes nothing.
    pub fn edit<T>(&mut self, label: &str, f: impl FnOnce(&mut Project) -> Result<T>) -> Result<T> {
        let mut next = Project::clone(self.project());
        let result = f(&mut next)?;
        // What is locked where a window works is left as it is.
        if let Some((shot, locks)) = self.keeps_locked.as_ref().filter(|_| self.keeping)
            && let (Some(was), Some(now)) = (self.project().shot(*shot), next.shot(*shot))
            && !std::ptr::eq(was, now)
            && let Some(name) = match locks {
                Locks::OfShot => now.changed_locked(was, &was.locked_rows()),
                Locks::Rows(rows) => now.changed_locked(was, rows),
            }
        {
            return Err(EngineError::Invalid(format!("`{name}` is locked: unlock it on its row of the timeline, or the row of what carries it, to change it")));
        }
        // There are no empty groups: one whose last node an edit took goes with it.
        for shot in next.shots.iter_mut().filter(|shot| shot.has_empty_group()) {
            Arc::make_mut(shot).drop_empty_groups();
        }
        // A layer holds bitmap or vector art, whatever was pasted or brought into it.
        if let Err(name) = next.keep_art_apart(self.project()) {
            return Err(EngineError::Invalid(format!("`{name}` is a vector layer, and holds no pixels: draw or put them on a bitmap layer")));
        }
        // A node an edit took away has no row left to be hidden or locked.
        for shot in next.shots.iter_mut().filter(|shot| shot.has_gone_rows()) {
            Arc::make_mut(shot).forget_gone_rows();
        }
        // A panel goes with the board drawing it is tied to, wherever an edit took it.
        for at in 0..next.shots.len() {
            let Some(was) = self.project().shot(next.shots[at].id) else { continue };
            if !std::ptr::eq(was, &*next.shots[at]) && !was.panels.is_empty() {
                Arc::make_mut(&mut next.shots[at]).panels_follow(was);
            }
        }
        // A change to a character's rig in one of its shots is made in all of them
        // (ISKRA-RUNTIME §3.1).
        if !next.characters.is_empty() {
            next.share(self.project());
        }
        if next != **self.project() {
            // What would now render otherwise is marked, so that a render made before is
            // known to be of an earlier state.
            next.stamp(self.project());
            self.history.push(label, Arc::new(next));
        }
        Ok(result)
    }

    /// Run `f`, which may make several undo steps, and leave them as one, named as `f` says
    /// beside what it returns. If `f` fails, none of what it did stays.
    pub fn batch<T>(&mut self, f: impl FnOnce(&mut Session) -> Result<(T, String)>) -> Result<T> {
        let mark = self.history.mark();
        match f(self) {
            Ok((result, label)) => {
                self.history.fold(mark, &label, true);
                Ok(result)
            }
            Err(why) => {
                self.history.fold(mark, "", false);
                Err(why)
            }
        }
    }

    /// Where the history is now: [`Session::fold`] makes one step of what is done after it.
    /// [`Session::batch`] for what is not one closure, as a script's run is.
    pub fn mark(&self) -> HistoryMark {
        HistoryMark(self.history.mark())
    }

    /// Make one step of all that was done since `mark`, named `label`; with `keep` false, take
    /// it all back, leaving the history as it was at the mark.
    pub fn fold(&mut self, mark: HistoryMark, label: &str, keep: bool) {
        self.history.fold(mark.0, label, keep);
    }

    /// Write something down in the project that is no edit: it is not a step to undo, it is
    /// in every state of the history alike, and the project then has it to save.
    pub fn note(&mut self, f: impl Fn(&mut Project)) {
        self.history.replace_states(|state| {
            let mut next = Project::clone(state);
            f(&mut next);
            Some(Arc::new(next))
        });
        // The file no longer holds what the project does.
        self.saved = None;
    }

    /// Let the oldest steps of the undo history go once it holds more than `bytes` beside the
    /// project as it is. For the app to call between commands, when it may take a moment.
    /// Returns how many states went.
    pub fn limit_history(&mut self, bytes: usize) -> usize {
        // The run of typing that the next letter joins begins at a state that is needed.
        let from = self.typing.as_ref().map_or(usize::MAX, |(_, start, _)| start.1);
        self.history.trim(bytes, from)
    }

    /// Replace a shot, in every state of the history, by what `f` gives for that state's
    /// version of it. This is not an edit: nothing is added to the history, and a project that
    /// was saved still is.
    fn swap_shot(&mut self, shot: ShotId, f: impl Fn(&Shot) -> Option<Shot>) {
        // States share the versions they didn't change, and go on sharing them.
        let mut swapped: HashMap<*const Shot, (Arc<Shot>, Option<Arc<Shot>>)> = HashMap::new();
        let mut swap = |state: &Arc<Project>| {
            let at = state.shots.iter().position(|s| s.id == shot)?;
            let old = &state.shots[at];
            let (_, new) = swapped.entry(Arc::as_ptr(old)).or_insert_with(|| (old.clone(), f(old).map(Arc::new)));
            let mut next = Project::clone(state);
            next.shots[at] = new.clone()?;
            Some(Arc::new(next))
        };
        // The saved snapshot is one of the states, and stays that one.
        let saved_at = self.saved.as_ref().and_then(|saved| self.history.states().position(|state| Arc::ptr_eq(state, saved)));
        self.history.replace_states(&mut swap);
        match saved_at {
            Some(at) => self.saved = self.history.states().nth(at).cloned(),
            None => self.saved = self.saved.take().map(|saved| swap(&saved).unwrap_or(saved)),
        }
    }

    /// Load a shot: read the pixels of its drawings from the project file, for every state of
    /// the history. A project opened from a file starts with no shot loaded, and only a loaded
    /// shot can be drawn on. Loading a loaded shot does nothing. A shot of a character
    /// (ISKRA-RUNTIME §3.1) is loaded with all the character's others, as a change to the rig
    /// in one is made in all of them.
    pub fn load_shot(&mut self, shot: ShotId) -> Result<LoadReport> {
        if self.project().shot(shot).is_none() {
            return Err(EngineError::Invalid(format!("no shot {}", shot.0)));
        }
        let mut report = self.fill_shot(shot)?;
        let others: Vec<ShotId> = self.project().character_of(shot).map(|character| character.shots().filter(|of| *of != shot).collect()).unwrap_or_default();
        for other in others {
            report.skipped.extend(self.fill_shot(other)?.skipped);
        }
        Ok(report)
    }

    /// Load a shot in every state of the history that has it not loaded.
    fn fill_shot(&mut self, shot: ShotId) -> Result<LoadReport> {
        let mut waiting = self.history.states().filter_map(|state| state.shot(shot)).filter(|s| !s.loaded).peekable();
        // Without a file every shot is in memory.
        let (Some(_), Some(store)) = (waiting.peek(), self.store.as_mut()) else { return Ok(LoadReport::default()) };
        let mut drawings: HashMap<DrawingId, PoolDrawing> = HashMap::new();
        for entry in waiting.flat_map(Shot::drawings) {
            drawings.entry(entry.id).or_insert_with(|| entry.clone());
        }
        let (pixels, report) = store.load(&drawings.into_values().collect::<Vec<_>>())?;
        self.swap_shot(shot, |version| (!version.loaded).then(|| version.with_pixels(&pixels)));
        Ok(report)
    }

    /// The swatches the drawings of the shots that are not loaded are painted with, as the
    /// project file has them: read a shot at a time and let go, so nothing is loaded.
    pub(crate) fn swatches_in_file(&mut self) -> Result<BTreeSet<iskra_model::SwatchId>> {
        let project = self.project().clone();
        let mut used = BTreeSet::new();
        let Some(store) = self.store.as_mut() else { return Ok(used) };
        for shot in project.shots.iter().filter(|shot| !shot.loaded) {
            let drawings: Vec<PoolDrawing> = shot.drawings().cloned().collect();
            used.extend(store.peek(&drawings)?.values().flat_map(|drawing| drawing.swatches()));
        }
        Ok(used)
    }

    /// To be called before the current state is saved. A state in which a shot is not loaded
    /// stands for that shot as the file has it, so before a save changes or deletes a shot's
    /// drawings in the file, the states that still stand for the old ones are given them.
    fn keep_history_whole(&mut self) -> Result<()> {
        let project = self.project().clone();
        let in_file_only = |shot: ShotId| project.shot(shot).is_some_and(|s| !s.loaded);
        let waiting: BTreeSet<ShotId> = self.history.states().flat_map(|state| &state.shots).filter(|s| !s.loaded).map(|s| s.id).collect();
        for shot in waiting.into_iter().filter(|&shot| !in_file_only(shot)) {
            self.fill_shot(shot)?;
        }
        Ok(())
    }

    /// A shot with the pixels of its drawings, to look at: as it is if it is loaded, else read
    /// from the project file as it was saved, and not loaded. A picture of it is made; the
    /// shot is let go with what holds it.
    pub fn peeked_shot(&mut self, shot: ShotId) -> Result<Option<Shot>> {
        let Some(own) = self.project().shot(shot).cloned() else { return Ok(None) };
        let Some(store) = self.store.as_mut().filter(|_| !own.loaded) else { return Ok(Some(own)) };
        let drawings: Vec<PoolDrawing> = own.drawings().cloned().collect();
        let pixels = store.peek(&drawings)?;
        Ok(Some(own.with_pixels(&pixels)))
    }

    /// Release a shot's pixels from memory: the opposite of [`Session::load_shot`]. Only what
    /// is in the project file is released, so a shot with unsaved changes stays loaded, and so
    /// do the states of the history in which its drawings differ from the saved ones: undo
    /// still works. A character's shot is not released. Returns whether the shot is released
    /// in the current state.
    pub fn unload_shot(&mut self, shot: ShotId) -> bool {
        // Without a file there is nowhere else the pixels are; and a character's shots stay
        // loaded, all of them, while it is shared.
        if self.store.is_none() || self.project().character_of(shot).is_some() {
            return false;
        }
        let saved: HashMap<DrawingId, PoolDrawing> = match (&self.store, self.saved.as_ref().and_then(|saved| saved.shot(shot))) {
            (Some(_), Some(saved)) if saved.loaded => saved.drawings().map(|d| (d.id, d.clone())).collect(),
            _ => HashMap::new(),
        };
        let as_saved = |entry: &PoolDrawing| saved.get(&entry.id).is_some_and(|saved| Arc::ptr_eq(&saved.drawing, &entry.drawing));
        self.swap_shot(shot, |version| (version.loaded && version.drawings().all(as_saved)).then(|| version.without_pixels()));
        if let Some(store) = self.store.as_mut() {
            store.release(&saved.into_keys().collect::<Vec<_>>());
        }
        self.project().shot(shot).is_some_and(|s| !s.loaded)
    }

    /// Undo and redo end a run of typing (see `text.type`): what is typed next is a step of
    /// its own.
    pub fn undo(&mut self) -> bool {
        self.typing = None;
        self.history.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.typing = None;
        self.history.redo()
    }
}
