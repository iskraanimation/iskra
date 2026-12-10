//! The Game export of a board (ISKRA-RUNTIME §3.3, phase 1 step e): the checks the Export page
//! lists, and the package and its pages, as files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use iskra_game_format::{EXTENSION, Package};
use iskra_model::{PegId, Project, Shot, ShotId, StoryboardId};

use crate::rig::{Character, find_character, members};
use crate::{AtlasOptions, Picture, Problem, animation, atlas, board_shots, package, page_file, png, rig};
use crate::{Cuts, Rig};

/// What can be the character of a board: in the first of its shots the export takes, each
/// group, and each peg with nothing above it but the camera's, by name.
pub fn characters(project: &Project, board: StoryboardId) -> Vec<String> {
    let Some(shot) = game_shots(project, board).first().and_then(|id| project.shot(*id)) else { return Vec::new() };
    shot.character_tops().into_iter().map(|(_, name)| name).collect()
}

/// The shots of a board the Game export takes, in the order they come on it: all but those
/// left out of it (ISKRA-RUNTIME §3.1, a shot's role).
pub fn game_shots(project: &Project, board: StoryboardId) -> Vec<ShotId> {
    board_shots(project, board).into_iter().filter(|shot| project.shot(*shot).is_some_and(|shot| !shot.skip)).collect()
}

/// The animations of a board of `shots` whose rig is made of `home`: all of them, but `home`
/// where it is a character's rig shot, which is then no animation wherever it is on the board.
fn animations_of<'a>(project: &Project, shots: &[&'a Shot], home: &Shot) -> Vec<&'a Shot> {
    let rig = project.role_of(home.id) == iskra_model::ShotRole::Rig;
    shots.iter().copied().filter(|shot| !rig || shot.id != home.id).collect()
}

/// The rig of a board, made of its rig shot ([`rig_shot`]), with what the `shots` add to it: the
/// cuts each animation is baked with, the curve points whose handles any of them poses; and
/// with `cuts` [`Cuts::Clip`] its cutters made the runtime's in place of the bake, what that
/// leaves out said.
fn board_rig(project: &Project, shots: &[&Shot], character: &str, cuts: Cuts) -> Result<Rig, Vec<Problem>> {
    let home = rig_shot(project, shots, character);
    let shots = &animations_of(project, shots, home)[..];
    let mut rig = rig(project, home, character).map_err(sorted)?;
    crate::cut::place(home, shots, &mut rig.cuts);
    crate::chain::pose_handles(shots, &mut rig.chains);
    if cuts == Cuts::Bake {
        let exported: Vec<_> = rig.chains.deformers.iter().chain(&rig.chains.curve_deformers).copied().collect();
        let said = crate::cut::bent_cuts(home, &rig.cuts, &exported);
        rig.warnings.extend(said);
    }
    if cuts == Cuts::Clip {
        let (clips, said) = crate::cut::clips(home, &rig);
        rig.clips = clips;
        rig.warnings.extend(said);
        rig.cuts.clear();
    }
    Ok(rig)
}

/// The shot the rig of the character called `character` of a board of `shots` is made of: its
/// rig shot where it is a character whose rig its shots share (ISKRA-RUNTIME §3.1), on the
/// board or not, else the board's first shot. Its first frame is the setup pose.
pub fn rig_shot<'a>(project: &'a Project, shots: &[&'a Shot], character: &str) -> &'a Shot {
    let shared = project.characters.iter().find(|held| held.name == character && held.shots().any(|of| shots.iter().any(|shot| shot.id == of)));
    shared.and_then(|held| project.shot(held.rig)).unwrap_or(shots[0])
}

/// Everything the export would find wrong, but what only its pictures and the whole package
/// can say (a drawing larger than a page; see [`check_packed`]): errors first, then warnings,
/// each in the order of the shots. `cuts` is how the cutters are to be exported.
pub fn check(project: &Project, board: StoryboardId, character: &str, cuts: Cuts) -> Vec<Problem> {
    let shots: Vec<&Shot> = game_shots(project, board).into_iter().filter_map(|id| project.shot(id)).collect();
    let mut problems = Vec::new();
    if shots.is_empty() {
        let id = project.shots.first().map(|shot| shot.id).unwrap_or(iskra_model::ShotId(0));
        let why = if board_shots(project, board).is_empty() { "the storyboard has no shots" } else { "every shot of the storyboard is left out (Skip)" };
        return vec![Problem::error(id, None, why)];
    }
    let rig = match board_rig(project, &shots, character, cuts) {
        Ok(rig) => rig,
        Err(found) => return found,
    };
    problems.extend(rig.warnings.iter().cloned());
    let home = rig_shot(project, &shots, character);
    if let Some(warning) = keyed_rig(project, home, character) {
        problems.push(warning);
    }
    let shots = animations_of(project, &shots, home);
    let mut names = HashMap::new();
    for shot in &shots {
        if let Some(other) = names.insert(shot.name.as_str(), shot.id)
            && other != shot.id
        {
            problems.push(Problem::error(shot.id, None, format!("two shots are called {}: an animation is found by its name", shot.name)));
        }
        match animation(project, shot, &rig, character) {
            Ok((_, warnings)) => problems.extend(warnings),
            Err(found) => problems.extend(found),
        }
        problems.extend(shot_warnings(shot, &rig, character));
    }
    sorted(problems)
}

/// A rig shot whose character is keyed: its keys were taken away when it was made the rig, and
/// its first frame is still the setup pose, whatever it shows after.
fn keyed_rig(project: &Project, home: &Shot, character: &str) -> Option<Problem> {
    if project.role_of(home.id) != iskra_model::ShotRole::Rig {
        return None;
    }
    let root = home.character_named(character)?;
    let (keys, changes) = home.character_keys(root);
    (keys + changes > 0).then(|| Problem::warning(home.id, Some(root), format!("the rig shot {} is keyed: its first frame is the setup pose", home.name)))
}

fn sorted(mut problems: Vec<Problem>) -> Vec<Problem> {
    // Errors first; the sort keeps the order within each.
    problems.sort_by_key(|problem| std::cmp::Reverse(problem.severity));
    problems
}

/// What a shot's character has that the export leaves out, or that a game may not want.
fn shot_warnings(shot: &Shot, rig: &crate::Rig, name: &str) -> Vec<Problem> {
    let mut warnings = Vec::new();
    let Ok(character) = find_character(shot, name) else { return warnings };
    let (pegs, layers) = members(shot, character);
    let in_pegs: HashSet<PegId> = pegs.iter().map(|peg| peg.id).collect();

    // The pegs at the top of the character, which carry all of it.
    let tops = pegs.iter().filter(|peg| shot.ancestors(peg.parent).all(|above| !in_pegs.contains(&above.id)));
    for peg in tops {
        let start = peg.transform_at(0).position;
        if (1..shot.duration).any(|frame| peg.transform_at(frame).position != start) {
            let message = format!("{} moves {name} along: a game cycle usually runs in place, the game moving the character", peg.name);
            warnings.push(Problem::warning(shot.id, Some(peg.id.0), message));
        }
    }

    // If it loops, it should close: the frame after the last is the first again.
    let end = shot.duration;
    let open: Vec<&str> = rig
        .bones
        .iter()
        .filter_map(|bone| pegs.iter().find(|peg| peg.name == bone.name))
        .filter(|peg| {
            let (first, after) = (peg.transform_at(0), peg.transform_at(end));
            (first.position, first.rotation, first.scale, first.skew) != (after.position, after.rotation, after.scale, after.skew)
        })
        .map(|peg| peg.name.as_str())
        .collect();
    if end > 1 && !open.is_empty() {
        let message = format!(
            "if it loops, it does not close: on frame {end}, after its last, {} not as on frame 0",
            open.join(", ") + if open.len() == 1 { " is" } else { " are" }
        );
        warnings.push(Problem::warning(shot.id, None, message).on(end.saturating_sub(1)));
    }

    // What is in it that a game does not get (§1).
    let mut left_out = |node: u64, what: String| warnings.push(Problem::warning(shot.id, Some(node), format!("{what}: left out")));
    let nodes = match character {
        Character::Group(group) => shot.group_nodes(group),
        Character::Peg(_) => Default::default(),
    };
    // An effect in the character's group, or one that what it draws goes through. A cutter
    // is baked into what it cuts instead (§3.4), and said of below where it is not as baked.
    let through = |effect: &iskra_model::Effect| effect.enabled && !crate::cut::of_character(shot, effect, &layers).is_empty();
    let effects = shot.effects.iter().filter(|effect| !shot.is_port(effect.id.0) && !crate::cut::is_cutter(effect));
    for effect in effects.filter(|effect| nodes.contains(&effect.id.0) || through(effect)) {
        left_out(effect.id.0, format!("{} is an effect", effect.name));
    }
    if let Some(peg) = shot.camera.parent.filter(|peg| in_pegs.contains(peg)) {
        left_out(peg.0, format!("the camera is under {name}"));
    }

    // The cutters: those that cannot be baked, those not in the rig, and where one is not as
    // the rig's first frame, which the bake is of.
    let (here, said) = crate::cut::cuts(shot, &layers, name);
    warnings.extend(said);
    let rigged = |name: &str| rig.cuts.iter().any(|ours| ours.name == name) || rig.clips.iter().any(|ours| ours.name == name);
    for cut in here.iter().filter(|cut| !rigged(&cut.name)) {
        let message = format!("{} cuts {} here and is not in the rig: left out", cut.name, crate::cut::names_in(&cut.pairs));
        warnings.push(Problem::warning(shot.id, Some(cut.cutter.0), message));
    }
    warnings.extend(crate::cut::changes(shot, &rig.cuts));
    warnings.extend(crate::cut::clip_changes(shot, &rig.clips));
    warnings
}

/// A board's character, made into a package and its pages.
pub struct GameExport {
    pub package: Package,
    pub pages: Vec<Picture>,
    pub warnings: Vec<Problem>,
}

/// The package of the character called `character` of `board`, for files called `name`. Its
/// shots must hold their pixels (be loaded).
pub fn export(project: &Project, board: StoryboardId, character: &str, name: &str, options: &AtlasOptions) -> Result<GameExport, Vec<Problem>> {
    let problems = check(project, board, character, options.cuts);
    if problems.iter().any(Problem::is_error) {
        return Err(problems);
    }
    let shots: Vec<&Shot> = game_shots(project, board).into_iter().filter_map(|id| project.shot(id)).collect();
    let first = rig_shot(project, &shots, character);
    let rig = board_rig(project, &shots, character, options.cuts)?;
    let shots = animations_of(project, &shots, first);
    let mut animations =
        shots.iter().map(|shot| animation(project, shot, &rig, character).map(|(made, _)| made)).collect::<Result<Vec<_>, _>>().map_err(sorted)?;
    for (animation, shot) in animations.iter_mut().zip(&shots) {
        animation.timelines.extend(crate::cut::clip_timelines(shot, &rig.clips));
    }
    let packed = atlas(project, first, &rig, name, options).map_err(|mut found| {
        found.extend(problems.iter().cloned());
        found
    })?;
    let mut package = package(project, &rig, animations, &packed);
    package.mesh = Some(iskra_game_format::Mesh { most: options.grid.max(1), least: options.grid_cell.max(1), slots: Vec::new() });
    // What the writer would refuse, said as the export's own error and not a file's.
    if let Err(why) = iskra_game_format::check(&package) {
        let mut problems = problems;
        problems.insert(0, Problem::error(first.id, None, format!("the package is not whole: {why}")));
        return Err(problems);
    }
    Ok(GameExport { package, pages: packed.pages, warnings: problems })
}

/// What [`check`] finds, and what the export finds after it: a drawing larger than a page of
/// `options`, and a package the writer would refuse. Its shots must hold their pixels (be
/// loaded), as for [`export`], which it runs without writing anything.
pub fn check_packed(project: &Project, board: StoryboardId, character: &str, options: &AtlasOptions) -> Vec<Problem> {
    let problems = check(project, board, character, options.cuts);
    if problems.iter().any(Problem::is_error) {
        return problems;
    }
    match export(project, board, character, character, options) {
        Ok(made) => made.warnings,
        Err(found) => sorted(found),
    }
}

/// The files of an export, by their names: the package, then its pages.
pub fn files(name: &str, export: &GameExport) -> Result<Vec<(String, Vec<u8>)>, iskra_game_format::Error> {
    let mut files = vec![(format!("{name}.{EXTENSION}"), iskra_game_format::write(&export.package)?)];
    files.extend(export.pages.iter().enumerate().map(|(index, page)| (page_file(name, index), png(page))));
    Ok(files)
}

/// The files of an export written into `folder`, made if it is not there. Those of another
/// export of that name are written over; a page it had beyond these is left, and not read, as
/// the package names its pages. Returns the paths written.
pub fn write_files(folder: &Path, name: &str, export: &GameExport) -> Result<Vec<PathBuf>, String> {
    let files = files(name, export).map_err(|why| why.to_string())?;
    std::fs::create_dir_all(folder).map_err(|why| format!("{}: {why}", folder.display()))?;
    let mut written = Vec::new();
    for (file, bytes) in files {
        let path = folder.join(file);
        std::fs::write(&path, bytes).map_err(|why| format!("{}: {why}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests;
