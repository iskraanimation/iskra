//! Characters whose rig their shots share (ISKRA-RUNTIME §3.1): a shot made the rig of its
//! storyboard's character by its role, or left out of the Game export, and a character let go. Sharing itself is [`Session::edit`]'s:
//! after every command, a change to a character's rig is made in all its shots.

use iskra_model::{CharacterId, ShotId, ShotRole};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{checked_name, invalid, parse, title};
use crate::{Result, Session};

/// Gives a shot its role for the Game export (ISKRA-RUNTIME §3.1): `rig`, the rig of its
/// character, called `character` or else the one it is of or its only group or top peg, whose
/// keys in the shot are taken away, its first frame kept, and of which every other shot of its
/// storyboard is an animation; `skip`, left out of the Game export and of its character; or
/// `none`, neither ([`iskra_model::Project::set_role`]). Returns the `character`, its `rig`
/// shot and, by shot, what was `added` from it to the rig. A character's shots are loaded, and
/// stay so.
pub(super) fn set_role(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        shot: u64,
        role: ShotRole,
        character: Option<String>,
    }
    let id = "shot.setRole";
    let Params { shot, role, character } = parse(id, params)?;
    let shot = ShotId(shot);
    if s.project().shot(shot).is_none() {
        return invalid(format!("no shot {}", shot.0));
    }
    let character = character.map(|name| checked_name(&name).map(str::to_string)).transpose()?;
    // A rig is made of its shots' pixels and shared from there: they are loaded first.
    let project = s.project();
    let board = project.storyboard_of(shot).map(|board| board.clips().iter().map(|clip| clip.shot).collect::<Vec<_>>()).unwrap_or_default();
    let held = project.characters.iter().filter(|held| held.shots().any(|of| of == shot || board.contains(&of))).flat_map(|held| held.shots());
    let shots: Vec<ShotId> = std::iter::once(shot).chain(board.iter().copied()).chain(held).collect();
    for shot in shots {
        s.load_shot(shot)?;
    }
    let made = s.edit(title(id), |p| p.set_role(shot, role, character.as_deref()).or_else(invalid))?;
    let added: Vec<Value> = made.added.iter().map(|(shot, names)| json!({ "shot": shot.0, "names": names })).collect();
    Ok(json!({ "character": made.character.map(|id| id.0), "rig": made.rig.map(|id| id.0), "added": added }))
}

/// Lets a character go: its shots keep what they are, each its own from here on, and its rig
/// shot stays a shot.
pub(super) fn unshare(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        character: u64,
    }
    let id = "character.unshare";
    let Params { character } = parse(id, params)?;
    s.edit(title(id), |p| {
        let before = p.characters.len();
        p.characters.retain(|held| held.id != CharacterId(character));
        if p.characters.len() == before {
            return invalid(format!("no character {character}"));
        }
        Ok(())
    })?;
    Ok(Value::Null)
}
