//! Commands that are mostly a key away: going along the shot's
//! rows and up and down its pegs, hiding and locking rows, folding them, the onion skin's
//! counts, resetting a peg and the view's pan, and groups in the node view. Each works on
//! what is selected or picked, as the menus' own commands do.

use iskra_model::{GroupId, Node, PegId, Shot};
use serde_json::{Value, json};

use crate::IskraApp;

/// One of the ways the selection goes from the node in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    /// The next row of the timeline, or the one before.
    Row(bool),
    /// The peg that carries it.
    Parent,
    /// The first thing it carries, as the timeline lists them.
    Child,
    /// The next or the previous of what its peg carries.
    Sibling(bool),
}

impl IskraApp {
    /// The layer's or the peg's row in hand, let go of or not.
    fn node_in_hand(&self) -> Option<Node> {
        self.peg.map(Node::Peg).or(self.layer.map(Node::Layer))
    }

    /// Select a row's node as a click on its name does.
    fn select_row(&mut self, node: Node) {
        let id = match node {
            Node::Layer(layer) => layer.0,
            Node::Peg(peg) => peg.0,
        };
        (self.picked, self.released) = ([id].into(), None);
        match node {
            Node::Layer(layer) => (self.layer, self.peg) = (Some(layer), None),
            Node::Peg(peg) => (self.layer, self.peg) = (None, Some(peg)),
        }
    }

    /// Where `along` goes from the node in hand: `None` where it goes nowhere.
    pub(crate) fn along(&self, along: Along) -> Option<Node> {
        let shot = self.shot()?;
        let rows = self.timeline.node_rows(shot);
        let here = self.node_in_hand();
        let carried_by = |peg: Option<PegId>| rows.iter().copied().filter(move |node| shot.parent_of(*node) == peg);
        match (along, here) {
            // From nothing, the first row.
            (Along::Row(_), None) => rows.first().copied(),
            (Along::Row(forward), Some(here)) => {
                let at = rows.iter().position(|node| *node == here)?;
                if forward { rows.get(at + 1).copied() } else { at.checked_sub(1).and_then(|at| rows.get(at).copied()) }
            }
            (Along::Parent, Some(here)) => shot.parent_of(here).map(Node::Peg),
            (Along::Child, Some(Node::Peg(peg))) => carried_by(Some(peg)).next(),
            (Along::Sibling(forward), Some(here)) => {
                let siblings: Vec<Node> = carried_by(shot.parent_of(here)).collect();
                let at = siblings.iter().position(|node| *node == here)?;
                if forward { siblings.get(at + 1).copied() } else { at.checked_sub(1).and_then(|at| siblings.get(at).copied()) }
            }
            _ => None,
        }
    }

    pub(crate) fn go_along(&mut self, along: Along) {
        if let Some(node) = self.along(along) {
            self.select_row(node);
        }
    }

    /// Go to the first frame, or the last: of the film where the playhead runs along it, else
    /// of the shot.
    pub(crate) fn go_to_end(&mut self, last: bool) {
        let end = match self.on_film() {
            true => self.storyboard.and_then(|id| self.session.project().storyboard(id)).map(|board| board.end()),
            false => self.shot().map(|shot| shot.duration),
        };
        let frame = if last { end.unwrap_or(1).saturating_sub(1) } else { 0 };
        self.set_playhead(frame);
        if !self.on_film() {
            self.film_frame = self.film_frame_of(frame).unwrap_or(self.film_frame);
        }
        self.playing = None;
    }

    /// The rows the row commands work on: those picked, or the one in hand.
    fn rows_in_hand(&self) -> Vec<u64> {
        let shot = self.shot();
        let row = |id: &u64| {
            shot.is_some_and(|shot| shot.layer(iskra_model::LayerId(*id)).is_some() || shot.peg(PegId(*id)).is_some() || shot.group(GroupId(*id)).is_some())
        };
        let picked: Vec<u64> = self.picked.iter().filter(|id| row(id)).copied().collect();
        if !picked.is_empty() {
            return picked;
        }
        self.node_in_hand().filter(|_| self.released.is_none()).map(|node| vec![node_id(node)]).unwrap_or_default()
    }

    /// Every layer's and peg's row of the shot.
    fn every_row(shot: &Shot) -> Vec<u64> {
        shot.layers.iter().map(|layer| layer.id.0).chain(shot.pegs.iter().map(|peg| peg.id.0)).collect()
    }

    /// Run the commands as one step, under `title`; nothing where there are none.
    fn batch(&mut self, title: &str, commands: Vec<Value>) {
        if !commands.is_empty() {
            self.run("edit.batch", json!({ "commands": commands, "title": title }));
        }
    }

    /// Hide the rows in hand, as their eyes do.
    pub(crate) fn hide_rows(&mut self) {
        let Some(shot) = self.shot() else { return };
        let hidden = |id: &u64| shot.hidden.contains(id);
        let commands = self.rows_in_hand().into_iter().filter(|id| !hidden(id)).map(|node| set_hidden(node, true)).collect();
        self.batch("Hide Selected", commands);
    }

    /// Show every row of the shot that is hidden.
    pub(crate) fn show_hidden(&mut self) {
        let Some(shot) = self.shot() else { return };
        let commands = shot.hidden.iter().map(|node| set_hidden(*node, false)).collect();
        self.batch("Show Hidden", commands);
    }

    /// Lock or unlock rows: those in hand, all of them, or all but those in hand.
    pub(crate) fn lock_rows(&mut self, which: Locking, locked: bool) {
        let Some(shot) = self.shot() else { return };
        let in_hand = self.rows_in_hand();
        let rows: Vec<u64> = match which {
            Locking::InHand => in_hand,
            Locking::All => Self::every_row(shot),
            Locking::Others => Self::every_row(shot).into_iter().filter(|id| !in_hand.contains(id)).collect(),
        };
        let changes = |id: &u64| shot.locked.contains(id) != locked;
        let commands = rows.into_iter().filter(changes).map(|node| json!({ "id": "shot.setLocked", "params": { "node": node, "locked": locked } })).collect();
        let title = match (which, locked) {
            (Locking::InHand, true) => "Lock Selection",
            (Locking::All, true) => "Lock All",
            (Locking::Others, true) => "Lock All Others",
            (Locking::InHand, false) => "Unlock Selection",
            (_, false) => "Unlock All",
        };
        self.batch(title, commands);
    }

    /// Fold every peg that carries something, or open every one that is folded.
    pub(crate) fn fold_all(&mut self, folded: bool) {
        let Some(shot) = self.shot() else { return };
        let carries = |peg: PegId| shot.pegs.iter().any(|other| other.parent == Some(peg)) || shot.layers.iter().any(|layer| layer.parent == Some(peg));
        let commands = shot
            .pegs
            .iter()
            .filter(|peg| carries(peg.id) && shot.folded.contains(&peg.id) != folded)
            .map(|peg| json!({ "id": "peg.setFolded", "params": { "peg": peg.id.0, "folded": folded } }))
            .collect();
        self.batch(if folded { "Collapse All" } else { "Expand All" }, commands);
    }

    /// Fold the peg in hand, or open it.
    pub(crate) fn fold_in_hand(&mut self) {
        let (Some(shot), Some(peg)) = (self.shot(), self.peg) else { return };
        let folded = !shot.folded.contains(&peg);
        self.run("peg.setFolded", json!({ "peg": peg.0, "folded": folded }));
    }

    /// The onion skin shows `count` drawings before this one, or after it, and is on where
    /// that is any.
    pub(crate) fn onion_count(&mut self, after: bool, count: u32) {
        match after {
            true => self.display.after = count,
            false => self.display.before = count,
        }
        if count > 0 {
            self.display.onion = true;
        }
    }

    /// Put the peg in hand back as it was made, on the frame showing: its move, turn, scale
    /// and skew, and with `all` its depth and tilt too. The pivot stays.
    pub(crate) fn reset_peg(&mut self, all: bool) {
        let Some(peg) = self.target_peg() else { return };
        let mut params = json!({ "peg": peg.0, "frame": self.tools.frame, "position": [0.0, 0.0], "rotation": 0.0, "scale": [1.0, 1.0], "skew": 0.0 });
        if all {
            (params["depth"], params["tilt"]) = (json!(0.0), json!([0.0, 0.0]));
        }
        let params = self.animated("peg.setTransform", params);
        self.run("peg.setTransform", params);
    }

    /// Put empty cells at the playhead on the layer in hand, moving what is there along.
    pub(crate) fn insert_blank(&mut self) {
        let Some(layer) = self.layer else { return };
        self.run("exposure.insert", json!({ "layer": layer.0, "frame": self.tools.frame, "blank": true }));
    }

    /// The groups that are picked, or the one the node in hand is in.
    fn groups_in_hand(&self) -> (Vec<GroupId>, Option<GroupId>) {
        let Some(shot) = self.shot() else { return (Vec::new(), None) };
        let picked: Vec<GroupId> = self.picked.iter().map(|id| GroupId(*id)).filter(|id| shot.group(*id).is_some()).collect();
        let around = self.picked.iter().copied().chain(self.node_in_hand().map(node_id)).find_map(|id| shot.group_of(id).map(|group| group.id));
        (picked, around)
    }

    /// Open the picked groups in the node view.
    pub(crate) fn enter_groups(&mut self) {
        let Some(shot) = self.shot() else { return };
        let (picked, _) = self.groups_in_hand();
        let folded = |id: &GroupId| shot.group(*id).is_some_and(|group| group.folded);
        let commands = picked.into_iter().filter(folded).map(|group| json!({ "id": "group.set", "params": { "group": group.0, "folded": false } })).collect();
        self.batch("Enter Group", commands);
    }

    /// Fold the group that what is picked is in.
    pub(crate) fn exit_group(&mut self) {
        if let (_, Some(group)) = self.groups_in_hand() {
            self.run("group.set", json!({ "group": group.0, "folded": true }));
        }
    }

    /// Group the picked nodes, or the node in hand with what goes with it, as the node view's
    /// menu does; with `composite`, with a composite of what it shows.
    pub(crate) fn group_in_hand(&mut self, composite: bool) {
        let Some(shot) = self.shot() else { return };
        let nodes = crate::nodes::nodes_to_group(shot, &self.picked, self.node_in_hand().map(node_id));
        if nodes.is_empty() {
            return;
        }
        let mut params = json!({ "nodes": nodes, "ports": true });
        if composite {
            params["composite"] = json!(true);
        }
        self.run("group.new", params);
    }

    pub(crate) fn can_group(&self) -> bool {
        self.shot().is_some_and(|shot| !crate::nodes::nodes_to_group(shot, &self.picked, self.node_in_hand().map(node_id)).is_empty())
    }

    pub(crate) fn can_enter_group(&self) -> bool {
        let Some(shot) = self.shot() else { return false };
        self.groups_in_hand().0.iter().any(|id| shot.group(*id).is_some_and(|group| group.folded))
    }

    pub(crate) fn can_exit_group(&self) -> bool {
        self.groups_in_hand().1.is_some()
    }
}

/// Which rows a lock is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Locking {
    InHand,
    All,
    Others,
}

fn node_id(node: Node) -> u64 {
    match node {
        Node::Layer(layer) => layer.0,
        Node::Peg(peg) => peg.0,
    }
}

fn set_hidden(node: u64, hidden: bool) -> Value {
    json!({ "id": "shot.setHidden", "params": { "node": node, "hidden": hidden } })
}
