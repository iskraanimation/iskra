//! Characters whose rig their shots share (ISKRA-RUNTIME §3.1): a storyboard's character made
//! one, with a rig shot of its own, and let go again. Sharing itself is [`Session::edit`]'s:
//! after every command, a change to a character's rig is made in all its shots.

use iskra_model::{CharacterId, ShotId, unique_name};
use serde::Deserialize;
use serde_json::{Value, json};

use super::storyboard::storyboard_id;
use super::{checked_name, invalid, parse, title};
use crate::{Result, Session};

/// Makes the character called `name` of a storyboard (or the project's first) one whose rig its
/// shots share: a rig shot is made of it as the storyboard's first shot has it, called `rig`
/// (or "<name> Rig"), on no storyboard; every shot of the storyboard is linked to it, what one
/// has of its own (a layer, a drawing) is taken into the rig, and each is made of the rig.
/// Returns the `character`, its `rig` shot and, by shot, what was `added` from it. Its shots
/// are loaded, and stay so.
pub(super) fn share(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        storyboard: Option<u64>,
        name: String,
        rig: Option<String>,
    }
    let id = "character.share";
    let Params { storyboard, name, rig } = parse(id, params)?;
    let name = checked_name(&name)?.to_string();
    let board = match (storyboard, s.project().storyboards.first()) {
        (Some(board), _) => storyboard_id(s.project(), board)?,
        (None, Some(first)) => first.id,
        (None, None) => return invalid("the project has no storyboard"),
    };
    let rig = match rig {
        Some(rig) => checked_name(&rig)?.to_string(),
        None => unique_name(&format!("{name} Rig"), s.project().shots.iter().map(|shot| shot.name.as_str())),
    };
    // Its pixels are copied into the rig and shared from there: every shot is loaded first.
    let shots: Vec<ShotId> = s.project().storyboard(board).map(|board| board.clips().iter().map(|clip| clip.shot).collect()).unwrap_or_default();
    for shot in shots {
        s.load_shot(shot)?;
    }
    let made = s.edit(title(id), |p| p.make_character(board, &name, &rig).or_else(invalid))?;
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
