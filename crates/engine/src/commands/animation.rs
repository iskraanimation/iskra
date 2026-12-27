//! An animation of another character put onto a rig (plan §4.12): a shot of this project or of
//! another file, as it differs from how that character rests.

use std::collections::BTreeMap;
use std::path::PathBuf;

use iskra_model::{PegId, Performance, Project, RelativeOptions, Rest, Shot, ShotId};
use iskra_store::SqliteStore;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{checked_frames, invalid, parse, title};
use crate::{Result, Session};

/// A shot by its name, where one shot has it.
fn named<'a>(project: &'a Project, name: &str) -> Result<&'a Shot> {
    let mut found = project.shots.iter().filter(|shot| shot.name == name);
    match (found.next(), found.next()) {
        (Some(shot), None) => Ok(shot),
        (Some(_), Some(_)) => invalid(format!("several shots are named `{name}`")),
        (None, _) => invalid(format!("there is no shot `{name}`")),
    }
}

/// The rig shot of the character whose animation a shot is, if it is one's.
fn rig_of(project: &Project, shot: ShotId) -> Option<&Shot> {
    project.character_of(shot).and_then(|character| project.shot(character.rig))
}

/// Lists the shots an animation can be imported from, of the project file at `path`, which is
/// only read, or without it of this project: each shot's `name`, its `frames`, the `scene` and
/// `sequence` it is in, empty for none, its `tops`, the pegs with none above, its `pegs`, and as far as can be told the `top` that is the character and
/// the shot that is its `rest`.
pub(super) fn list(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        path: Option<PathBuf>,
    }
    let Params { path } = parse("animation.list", params)?;
    let project = match &path {
        Some(path) => std::sync::Arc::new(SqliteStore::read(path)?),
        None => s.project().clone(),
    };
    let listed = project.shots.iter().map(|shot| {
        let top = character_top(&project, shot).or_else(|| shot.character_top().map(|peg| peg.name.clone()));
        let rest = top.as_ref().and_then(|top| project.rest_of(shot.id, top)).map(|rest| &rest.name);
        let tops = shot.pegs.iter().filter(|peg| peg.parent.is_none() && Some(peg.id) != shot.camera.parent).map(|peg| &peg.name);
        let pegs = shot.pegs.iter().filter(|peg| Some(peg.id) != shot.camera.parent).map(|peg| &peg.name);
        json!({ "name": shot.name, "frames": shot.duration, "scene": shot.scene, "sequence": shot.sequence, "tops": tops.collect::<Vec<_>>(), "pegs": pegs.collect::<Vec<_>>(), "top": top, "rest": rest })
    });
    Ok(json!({ "shots": listed.collect::<Vec<_>>() }))
}

/// The peg of a shot that is the character whose animation it is, by name, where a peg is.
fn character_top(project: &Project, shot: &Shot) -> Option<String> {
    let character = project.character_of(shot.id)?;
    let top = project.shot(character.rig)?.peg(PegId(character.root))?;
    shot.pegs.iter().find(|peg| peg.name == top.name).map(|peg| peg.name.clone())
}

/// Puts the animation of one character onto the rig of another: what each peg, curve and chain
/// does from its rest, in the rig's own directions and sizes, over the rig's own rest. `peg` is
/// the rig's top peg. `animation` is the name of the shot it comes from, in the project file at
/// `path`, or without it in this project; `from` is the peg it is under there, by name, as a
/// character's is when it says none: else the animation is all the shot's. The file is only read.
///
/// `rest` says how who is animated stands at rest: `{ shot, frame }`, a shot by name, of the
/// same file, and its frame, the first unless it is said. Without it, it is the rig of the
/// character whose animation it is. `rigRest` says the same of the rig: without it, it is
/// the rig of its character, or where it has none, the first frame of its own shot, refused
/// if the rig moves there, as it does once an animation has been put onto it.
///
/// Pegs are matched by name. `map` matches by hand, the rig's peg to the one it takes from, as
/// `{ "PUPILS": "FACE-P" }`: two can take from one, and one given `""` is left; with
/// `keepMatches` the rig keeps them, for the next time. `sizes` gives
/// how much larger a peg of the rig's moves, where what is measured won't do. `frame` is where
/// the animation's first frame goes, 0 unless it is said; with `merge` the keys the rig has
/// stay under it. Drawings are the rig's, held on when the shot is made longer for the
/// animation; a layer that changes its drawing has the rig's on the matched peg show its own
/// drawings of the same names, and where it has none of a name, what it showed.
///
/// With `scenes` the rig's shot is given the scene and the sequence of the shot the animation
/// comes from; one that shot is not in stays as the rig's shot has it.
///
/// With `preview` nothing is changed, and a character's rig can be asked of, as what importing
/// into a copy of it would do. Returns `matches`, each peg, curve, chain, layer whose drawings change and event of the
/// animation with its `kind`, the `rig`'s it goes onto, how it was `found`, its `size`, a
/// `note`, and whether it `moves` in the animation at all; the rig's pegs that are `untouched`; and how many were `applied` and `skipped`.
pub(super) fn import(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Clone, Deserialize)]
    struct At {
        shot: String,
        #[serde(default)]
        frame: u32,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        path: Option<PathBuf>,
        animation: String,
        from: Option<String>,
        rest: Option<At>,
        peg: u64,
        rig_rest: Option<At>,
        #[serde(default)]
        map: BTreeMap<String, String>,
        #[serde(default)]
        sizes: BTreeMap<String, f64>,
        #[serde(default)]
        frame: u32,
        #[serde(default)]
        merge: bool,
        #[serde(default)]
        scenes: bool,
        #[serde(default)]
        keep_matches: bool,
        #[serde(default)]
        preview: bool,
    }
    let id = "animation.import";
    let Params { path, animation, from, rest, peg, rig_rest, map, sizes, frame, merge, scenes, keep_matches, preview } = parse(id, params)?;
    checked_frames(frame, 1)?;
    if sizes.values().any(|size| !size.is_finite()) {
        return invalid("a size is a number");
    }
    let own = s.project().clone();
    let source = match &path {
        Some(path) => std::sync::Arc::new(SqliteStore::read(path)?),
        None => own.clone(),
    };
    let item = named(&source, &animation)?;
    checked_frames(frame, item.duration)?;
    let item_rest = match &rest {
        Some(at) => Rest { shot: named(&source, &at.shot)?, frame: at.frame },
        None => match rig_of(&source, item.id) {
            Some(shot) => Rest { shot, frame: 0 },
            None => return invalid(format!("`{animation}` is no character's animation: say with `rest` in which shot it stands at rest")),
        },
    };
    // Without a name, the peg that is the character the animation is of.
    let root = from.clone().or_else(|| character_top(&source, item));
    if let Some(root) = root.as_ref().filter(|root| !item.pegs.iter().any(|peg| peg.name == **root)) {
        return invalid(format!("`{animation}` has no peg `{root}`"));
    }
    let peg = PegId(peg);
    let Some(shot) = own.shots.iter().find(|shot| shot.peg(peg).is_some()) else {
        return invalid("no such peg to put the animation onto");
    };
    // Seen, nothing changes: what importing into a copy of the rig would do.
    if !preview && own.character_of(shot.id).is_some_and(|character| character.rig == shot.id) {
        return invalid(format!("`{}` is a character's rig, how it rests: put the animation onto a shot of its animations", shot.name));
    }
    let rig_rest = match &rig_rest {
        Some(at) => Rest { shot: named(&own, &at.shot)?, frame: at.frame },
        None => match rig_of(&own, shot.id) {
            Some(rig) => Rest { shot: rig, frame: 0 },
            None if shot.is_moving(peg) => {
                return invalid(format!("the rig moves in `{}` already: say with `rigRest` in which shot it stands at rest", shot.name));
            }
            None => Rest { shot, frame: 0 },
        },
    };
    let kept = keep_matches.then(|| map.clone());
    let options = RelativeOptions { map, sizes, frame, merge };
    let performance = Performance { shot: item, rest: item_rest, root: root.as_deref() };
    let gone = || crate::EngineError::Invalid("no such peg to put the animation onto".to_string());
    let shot = shot.id;
    let said = if preview {
        Project::clone(&own).apply_relative(shot, peg, rig_rest, performance, &options, true).ok_or_else(gone)?
    } else {
        s.edit(title(id), |p| {
            let said = p.apply_relative(shot, peg, rig_rest, performance, &options, false).ok_or_else(gone)?;
            if let Some(shot) = p.shot_mut(shot).filter(|_| scenes) {
                for (own, theirs) in [(&mut shot.scene, &item.scene), (&mut shot.sequence, &item.sequence)] {
                    if !theirs.is_empty() {
                        own.clone_from(theirs);
                    }
                }
            }
            // The hand matches stay with the rig, for the next animation put onto it.
            if let (Some(kept), Some(rig)) = (&kept, p.shot_mut(shot).and_then(|shot| shot.pegs.iter_mut().find(|rig| rig.id == peg))) {
                std::sync::Arc::make_mut(rig).keep_taken_from(kept);
            }
            Ok(said)
        })?
    };
    let applied = said.matches.iter().filter(|found| found.found.applies()).count();
    let matches: Vec<Value> = said
        .matches
        .iter()
        .map(|found| json!({ "kind": found.kind, "item": found.item, "rig": found.rig, "found": found.found.label(), "applies": found.found.applies(), "size": found.size, "moves": found.moves, "note": found.note }))
        .collect();
    Ok(json!({ "matches": matches, "untouched": said.untouched, "applied": applied, "skipped": matches.len() - applied }))
}
