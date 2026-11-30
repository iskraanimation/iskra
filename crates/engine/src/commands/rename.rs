//! Find and replace in the names of a shot's nodes.

use std::collections::BTreeSet;
use std::sync::Arc;

use iskra_model::{DeformerId, LayerId, PegId, Shot};
use regex::{Captures, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{checked_name, invalid, name_is_free, parse, shot_id, title};
use crate::{Result, Session};

/// What is looked for in the names of a shot's nodes, and what is put in its place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Renaming {
    pub find: String,
    pub replace: String,
    pub match_case: bool,
    /// Only the first place in each name is replaced.
    pub first: bool,
    /// `find` is a regular expression, and `$1` in `replace` is what its first group found.
    pub regex: bool,
    /// The kinds of nodes looked through: deformers, pegs and drawing layers.
    pub bones: bool,
    pub pegs: bool,
    pub drawings: bool,
    /// Nodes left alone, by their ids.
    pub except: BTreeSet<u64>,
}

impl Default for Renaming {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            match_case: false,
            first: false,
            regex: false,
            bones: true,
            pegs: true,
            drawings: true,
            except: BTreeSet::new(),
        }
    }
}

/// A node whose name has what was looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub node: u64,
    pub old: String,
    pub new: String,
    /// Why it can't have the new name.
    pub problem: Option<String>,
}

impl Found {
    pub fn changes(&self) -> bool {
        self.old != self.new
    }
}

/// `$1`, `$12` and `${name}` in a replacement as the groups they name, and `$$` as a dollar;
/// any other dollar is itself. Not the `regex` crate's own, to which `$1_L` is a group `1_L`.
fn expand(replace: &str, found: &Captures) -> String {
    let (mut out, mut rest) = (String::new(), replace);
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let braced = after.strip_prefix('{').and_then(|inner| inner.split_once('}'));
        if let Some(left) = after.strip_prefix('$') {
            out.push('$');
            rest = left;
        } else if let (1.., Ok(group)) = (digits, after[..digits].parse::<usize>()) {
            out.push_str(found.get(group).map_or("", |group| group.as_str()));
            rest = &after[digits..];
        } else if let Some((name, left)) = braced {
            let group = name.parse::<usize>().map_or_else(|_| found.name(name), |group| found.get(group));
            out.push_str(group.map_or("", |group| group.as_str()));
            rest = left;
        } else {
            out.push('$');
            rest = after;
        }
    }
    out + rest
}

impl Renaming {
    fn pattern(&self) -> std::result::Result<Regex, String> {
        let pattern = if self.regex { self.find.clone() } else { regex::escape(&self.find) };
        let built = RegexBuilder::new(&pattern).case_insensitive(!self.match_case).build();
        built.map_err(|why| match why {
            regex::Error::Syntax(said) => {
                // The last line says what is wrong; those before it draw where.
                let last = said.lines().last().unwrap_or_default();
                format!("not a regular expression: {}", last.trim_start_matches("error: "))
            }
            other => format!("not a regular expression: {other}"),
        })
    }

    /// The nodes of `shot` whose names have what is looked for, in the order of their names,
    /// each with its new name and what is wrong with that. Nothing looked for finds nothing.
    pub fn found(&self, shot: &Shot) -> std::result::Result<Vec<Found>, String> {
        if self.find.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = self.pattern()?;
        let bones = shot.deformers.iter().map(|d| (self.bones, d.id.0, &d.name));
        let pegs = shot.pegs.iter().map(|p| (self.pegs, p.id.0, &p.name));
        let layers = shot.layers.iter().map(|l| (self.drawings, l.id.0, &l.name));
        let within = bones.chain(pegs).chain(layers).filter(|(on, id, _)| *on && !self.except.contains(id));
        let put = |found: &Captures| if self.regex { expand(&self.replace, found) } else { self.replace.clone() };
        let mut all: Vec<Found> = within
            .filter(|(_, _, name)| pattern.is_match(name))
            .map(|(_, node, name)| {
                let new = pattern.replacen(name, usize::from(self.first), put);
                Found { node, old: name.clone(), new: new.trim().to_string(), problem: None }
            })
            .collect();
        all.sort_by(|a, b| a.old.cmp(&b.old));
        // The names as they will be: those renamed may take each other's.
        let mut after = shot.clone();
        for found in &all {
            give(&mut after, found);
        }
        for found in all.iter_mut().filter(|found| found.changes()) {
            let fine = checked_name(&found.new).and_then(|name| name_is_free(&after, name, Some(found.node)));
            found.problem = fine.err().map(|why| why.to_string());
        }
        Ok(all)
    }
}

/// Give the node that was found its new name.
fn give(shot: &mut Shot, Found { node, new, .. }: &Found) {
    if let Some(peg) = shot.pegs.iter_mut().find(|peg| peg.id == PegId(*node)) {
        Arc::make_mut(peg).name.clone_from(new);
    } else if let Some(layer) = shot.layers.iter_mut().find(|layer| layer.id == LayerId(*node)) {
        Arc::make_mut(layer).name.clone_from(new);
    } else if let Some(deformer) = shot.deformers.iter_mut().find(|deformer| deformer.id == DeformerId(*node)) {
        Arc::make_mut(deformer).name.clone_from(new);
    }
}

/// Replaces what a [`Renaming`] finds in the names of a shot's nodes, as one step; none is
/// renamed if one can't be. Returns the `names` given, each with its `node`.
pub(super) fn rename_all(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        shot: Option<u64>,
        #[serde(flatten)]
        renaming: Renaming,
    }
    let id = "node.renameAll";
    let Params { shot, renaming } = parse(id, params)?;
    if renaming.find.is_empty() {
        return invalid("say what to find in the names");
    }
    let names = s.edit(title(id), |p| {
        let shot = shot_id(p, shot)?;
        let Some(shot) = p.shot_mut(shot) else { return invalid("no such shot") };
        let mut found = match renaming.found(shot) {
            Ok(found) => found,
            Err(why) => return invalid(why),
        };
        found.retain(Found::changes);
        if let Some((found, why)) = found.iter().find_map(|found| Some((found, found.problem.as_ref()?))) {
            return invalid(format!("`{}` can't be renamed: {why}", found.old));
        }
        for found in &found {
            give(shot, found);
        }
        Ok(found.into_iter().map(|found| json!({ "node": found.node, "name": found.new })).collect::<Vec<_>>())
    })?;
    Ok(json!({ "names": names }))
}
