//! Branching undo history of whole-project snapshots.
//!
//! The states form a tree. Undo moves to the parent and Redo back along the line last walked.
//! A new step made after undoing starts a new branch and the undone states stay in the tree,
//! reachable with [`History::goto`].
//!
//! Snapshots share their unchanged data, so a step costs what it changed. Once the steps take
//! more memory than they may ([`History::trim`]), the oldest states go: Undo stops at the
//! oldest one left. The others keep their index.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iskra_model::{ArtContent, Drawing, DrawingId, Project, Shot};
use serde::Serialize;

struct Node {
    label: String,
    /// None once it was let go.
    state: Option<Arc<Project>>,
    parent: Option<usize>,
    /// The child Redo moves to.
    redo: Option<usize>,
}

/// The steps that are never let go, however much memory they take: the latest ones.
const KEPT_STEPS: usize = 20;

/// A place in the history: how many states it had, the current one, and that one's redo.
pub(crate) type Mark = (usize, usize, Option<usize>);

pub struct History {
    nodes: Vec<Node>,
    current: usize,
    /// About how many bytes the steps hold beside the state the history began with.
    held: usize,
    /// How many states there were when it was last trimmed: there is nothing to do until a step.
    trimmed: usize,
}

/// What of a project was counted already, by where it lies in memory.
#[derive(Default)]
struct Counted {
    shots: HashSet<usize>,
    layers: HashSet<usize>,
    drawings: HashSet<usize>,
    art: HashSet<usize>,
}

fn at<T: ?Sized>(shared: &Arc<T>) -> usize {
    Arc::as_ptr(shared).cast::<()>() as usize
}

impl Counted {
    /// The bytes that `project`'s drawings hold and nothing counted before does.
    fn project(&mut self, project: &Project) -> usize {
        let mut bytes = 0;
        for shot in project.shots.iter().filter(|shot| self.shots.insert(at(shot))).collect::<Vec<_>>() {
            for layer in &shot.layers {
                if self.layers.insert(at(layer)) {
                    let entries = layer.drawings.iter().chain(layer.variants.iter().map(|variant| &variant.drawing));
                    bytes += entries.map(|entry| self.drawing(&entry.drawing)).sum::<usize>();
                }
            }
        }
        bytes
    }

    fn drawing(&mut self, drawing: &Arc<Drawing>) -> usize {
        if !self.drawings.insert(at(drawing)) {
            return 0;
        }
        let mut bytes = 0;
        for layer in &drawing.art_layers {
            for (_, tile) in layer.content.tiles().tiles() {
                if self.art.insert(at(tile)) {
                    bytes += tile.bytes().len();
                }
            }
            if let ArtContent::Vector(art) = &layer.content
                && self.art.insert(art.shapes().as_ptr() as usize)
            {
                bytes += art.shapes_bytes();
            }
        }
        bytes
    }
}

/// About how many bytes `next` holds that `was`, the state it was made from, does not. What
/// it has from elsewhere in the project, as a copied drawing, counts as its own.
fn added(was: &Project, next: &Project) -> usize {
    let mut counted = Counted::default();
    let mut bytes = 0;
    let drawings = |shot: &Shot| shot.drawings().map(|entry| (entry.id, entry.drawing.clone())).collect::<HashMap<DrawingId, Arc<Drawing>>>();
    let same = |place: usize, shot: &Arc<Shot>| was.shots.get(place).is_some_and(|old| Arc::ptr_eq(old, shot));
    for (_, shot) in next.shots.iter().enumerate().filter(|(place, shot)| !same(*place, shot)) {
        let old = was.shot(shot.id).map(drawings).unwrap_or_default();
        for entry in shot.drawings() {
            match old.get(&entry.id) {
                Some(old) if Arc::ptr_eq(old, &entry.drawing) => continue,
                Some(old) => _ = counted.drawing(old),
                None => {}
            }
            bytes += counted.drawing(&entry.drawing);
        }
    }
    bytes
}

/// One state of the history tree, as listed by `edit.history`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    /// The state's index, stable for the life of the session.
    pub index: usize,
    /// The step that made this state.
    pub label: String,
    pub parent: Option<usize>,
    pub current: bool,
}

impl Default for History {
    fn default() -> Self {
        Self::new(Arc::new(Project::starting()))
    }
}

impl History {
    /// A history whose only state is `project`.
    pub fn new(project: Arc<Project>) -> Self {
        Self { nodes: vec![Node { label: "Original".to_string(), state: Some(project), parent: None, redo: None }], current: 0, held: 0, trimmed: 0 }
    }

    pub fn state(&self) -> &Arc<Project> {
        self.nodes[self.current].state.as_ref().expect("the current state is never let go")
    }

    /// The index of the current state, as [`HistoryEntry::index`] has it.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Add `state` as a step after the current state and move to it.
    pub fn push(&mut self, label: &str, state: Arc<Project>) {
        let index = self.nodes.len();
        self.held += added(self.state(), &state);
        self.nodes.push(Node { label: label.to_string(), state: Some(state), parent: Some(self.current), redo: None });
        self.nodes[self.current].redo = Some(index);
        self.current = index;
    }

    pub fn can_undo(&self) -> bool {
        self.nodes[self.current].parent.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.nodes[self.current].redo.is_some()
    }

    /// Label of the step Undo would take back.
    pub fn undo_label(&self) -> Option<&str> {
        self.can_undo().then(|| self.nodes[self.current].label.as_str())
    }

    /// Label of the step Redo would apply again.
    pub fn redo_label(&self) -> Option<&str> {
        self.nodes[self.current].redo.map(|i| self.nodes[i].label.as_str())
    }

    pub fn undo(&mut self) -> bool {
        let Some(parent) = self.nodes[self.current].parent else { return false };
        self.nodes[parent].redo = Some(self.current);
        self.current = parent;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(child) = self.nodes[self.current].redo else { return false };
        self.current = child;
        true
    }

    /// Jump to any state of the tree. Redo from its ancestors then leads back to it.
    pub fn goto(&mut self, index: usize) -> bool {
        if self.nodes.get(index).is_none_or(|node| node.state.is_none()) {
            return false;
        }
        let mut child = index;
        while let Some(parent) = self.nodes[child].parent {
            self.nodes[parent].redo = Some(child);
            child = parent;
        }
        self.current = index;
        true
    }

    /// Where the history is now, to come back to with [`History::fold`].
    pub(crate) fn mark(&self) -> Mark {
        (self.nodes.len(), self.current, self.nodes[self.current].redo)
    }

    /// Make one step of all that was pushed since `mark`, named `label`: the state the history
    /// is at now, straight after the state it was at then. With `keep` false, or if nothing
    /// came of it, the steps are forgotten and the history is as it was at the mark.
    pub(crate) fn fold(&mut self, (length, current, redo): Mark, label: &str, keep: bool) {
        let now = self.state().clone();
        let was = self.nodes[current].state.clone();
        self.nodes.truncate(length);
        self.current = current;
        self.nodes[current].redo = redo;
        if keep && was.is_none_or(|was| !Arc::ptr_eq(&was, &now) && *was != *now) {
            self.push(label, now);
        }
    }

    /// The snapshot of every state, in the order they were made.
    pub(crate) fn states(&self) -> impl Iterator<Item = &Arc<Project>> {
        self.nodes.iter().filter_map(|n| n.state.as_ref())
    }

    /// Replace the snapshot of each state for which `f` gives another. This is for changes
    /// that are not edits, such as loading a shot's pixels: the tree and its labels stay.
    pub(crate) fn replace_states(&mut self, mut f: impl FnMut(&Arc<Project>) -> Option<Arc<Project>>) {
        for node in &mut self.nodes {
            if let Some(state) = node.state.as_ref().and_then(&mut f) {
                node.state = Some(state);
            }
        }
    }

    /// Let the oldest states go once the steps hold more than `budget` bytes, down to a little
    /// under it, but none of the latest [`KEPT_STEPS`] nor any from the index `from` on. Returns
    /// how many went. Only straight after a step: with steps undone nothing is let go, so
    /// that they can be done again.
    pub(crate) fn trim(&mut self, budget: usize, from: usize) -> usize {
        if self.held <= budget || self.current + 1 != self.nodes.len() || self.trimmed == self.nodes.len() {
            return 0;
        }
        self.trimmed = self.nodes.len();
        // What each holds that no later one does, from the latest back.
        let mut counted = Counted::default();
        counted.project(self.state());
        let (mut held, mut first) = (0, 0);
        for (index, state) in self.nodes.iter().enumerate().rev().skip(1).filter_map(|(index, node)| Some((index, node.state.as_ref()?))) {
            let more = counted.project(state);
            let may_go = index + KEPT_STEPS < self.nodes.len() && index < from;
            if may_go && held + more > budget / 10 * 9 {
                first = index + 1;
                break;
            }
            held += more;
        }
        self.held = held;
        let mut gone = 0;
        for node in &mut self.nodes[..first] {
            gone += usize::from(node.state.take().is_some());
            (node.parent, node.redo) = (None, None);
        }
        for node in &mut self.nodes[first..] {
            node.parent = node.parent.filter(|parent| *parent >= first);
        }
        gone
    }

    /// Every state there is, in the order they were made.
    pub fn entries(&self) -> Vec<HistoryEntry> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.state.is_some())
            .map(|(index, n)| HistoryEntry { index, label: n.label.clone(), parent: n.parent, current: index == self.current })
            .collect()
    }
}
