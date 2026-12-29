//! File commands: the project file the session is saved in. None of them is an undo step.

use std::path::PathBuf;
use std::sync::Arc;

use iskra_store::{SaveReport, SqliteStore};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{invalid, parse};
use crate::{Result, Session};

#[derive(Deserialize)]
struct File {
    path: PathBuf,
}

fn report(report: SaveReport) -> Value {
    json!({ "tilesWritten": report.tiles_written, "tilesDeleted": report.tiles_deleted, "vectorsWritten": report.vectors_written, "structureWritten": report.structure_written })
}

/// Replaces the open project with a new, empty one that has no file yet: the one the app
/// opens with, its shot with the peg that moves its camera, an animation layer and a board.
pub(super) fn new(s: &mut Session, _: Value) -> Result<Value> {
    s.replace(Arc::new(iskra_model::Project::fresh()), None);
    s.hold(None);
    Ok(Value::Null)
}

/// Opens a project file: its structure, with no shot loaded yet. A shot's drawings are read
/// when it is loaded (`shot.load`).
pub(super) fn open(s: &mut Session, params: Value) -> Result<Value> {
    let File { path } = parse("file.open", params)?;
    // Not while another instance of the app has it open: the two would save over each other.
    let lock = s.lock_for(&path)?;
    let (store, mut project) = SqliteStore::open(&path)?;
    // The pictures of texture swatches, which are not in the file but in their media's.
    let media = project.media.clone();
    let palette = Arc::make_mut(&mut Arc::make_mut(&mut project).palette);
    super::palette::read_pictures(palette, &media, path.parent(), None);
    s.replace(project, Some(Box::new(store)));
    s.hold(lock);
    Ok(Value::Null)
}

/// Makes the bitmap layers of a project from before plain colour, looking as they do, and
/// parts bitmap from vector where a layer has both, as `mixed` says: `flatten` it into
/// bitmap, `split` it into a layer for each, or `keep` it as it is. Without `mixed`, where any
/// layer has both, nothing is changed and `mixed` of the result names them. Every shot is
/// loaded for it. It is part of opening the project and no undo step: the history begins
/// anew with the project as it is then, to be saved.
pub(super) fn part_art(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        mixed: Option<iskra_model::MixedArt>,
    }
    let Params { mixed } = parse("project.partArt", params)?;
    if !s.project().has_old_art() {
        return Ok(json!({ "mixed": [], "done": iskra_model::Parted::default() }));
    }
    let mut skipped = Vec::new();
    for shot in s.project().shots.iter().filter(|shot| !shot.loaded).map(|shot| shot.id).collect::<Vec<_>>() {
        skipped.extend(s.load_shot(shot)?.skipped);
    }
    if !skipped.is_empty() {
        return invalid(format!("{} drawing tiles could not be read, so the drawings are left as they are", skipped.len()));
    }
    // What a texture paints would be lost for good, where its picture only can't be read now.
    let project = s.project().clone();
    let missing = super::palette::unread_pictures(&project.palette, &project.media);
    if !missing.is_empty() {
        return invalid(format!("the pictures of texture swatches could not be read ({}): find them first, in the Media page", missing.join(", ")));
    }
    let both = project.mixed_layers();
    if mixed.is_none() && !both.is_empty() {
        let named = |(shot, layer): &(iskra_model::ShotId, iskra_model::LayerId)| {
            let shot = project.shot(*shot)?;
            Some(json!({ "shot": shot.name, "layer": shot.layer(*layer)?.name }))
        };
        return Ok(json!({ "mixed": both.iter().filter_map(named).collect::<Vec<_>>() }));
    }
    let mut next = iskra_model::Project::clone(&project);
    let done = next.part_art(mixed.unwrap_or(iskra_model::MixedArt::Keep));
    s.begin_anew(Arc::new(next));
    Ok(json!({ "mixed": [], "done": done }))
}

/// Saves the project into its file, writing only what changed since the last save, and replaces
/// the backup beside it with a copy of what was saved.
pub(super) fn save(s: &mut Session, _: Value) -> Result<Value> {
    s.keep_history_whole()?;
    let project = s.project().clone();
    let Some(store) = s.store.as_mut() else { return invalid("the project has no file yet; save it with file.saveAs") };
    let written = store.save(&project)?;
    s.saved = Some(project);
    Ok(report(written))
}

/// Saves the project into its file as `file.save` does, and leaves the backup alone: for the
/// app's own saves between the user's, so the backup stays the version the user last saved.
pub(super) fn autosave(s: &mut Session, _: Value) -> Result<Value> {
    s.keep_history_whole()?;
    let project = s.project().clone();
    let Some(store) = s.store.as_mut() else { return invalid("the project has no file yet; save it with file.saveAs") };
    let written = store.autosave(&project)?;
    s.saved = Some(project);
    Ok(report(written))
}

/// Saves the project into a new file, which becomes the project's file. A file already at
/// `path` is replaced. With `projectFolder`, the file goes into a folder named after it beside
/// where `path` points (`Films/Ball.iskra` is saved as `Films/Ball/Ball.iskra`), and the folder
/// gets the folders a project starts with: Images, Audio, Palettes, Library, Shots, Renders.
/// Returns the `path` the project was saved at.
pub(super) fn save_as(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        path: PathBuf,
        #[serde(default)]
        project_folder: bool,
    }
    let Params { path, project_folder } = parse("file.saveAs", params)?;
    let path = if project_folder { iskra_store::in_project_folder(&path) } else { path };
    if project_folder {
        iskra_store::make_project_folder(&path)?;
    }
    if s.path().is_some_and(|current| current == path) {
        save(s, Value::Null)?;
        return Ok(json!({ "path": path }));
    }
    // Not over a file another instance of the app has open.
    let lock = s.lock_for(&path)?;
    s.keep_history_whole()?;
    let project = s.project().clone();
    // The shots that are not loaded have their drawings in the old file only.
    s.store = Some(match s.store.as_mut() {
        Some(old) => old.save_as(&path, &project)?,
        None => Box::new(SqliteStore::create(&path, &project)?),
    });
    s.saved = Some(project);
    s.hold(lock);
    Ok(json!({ "path": path }))
}

/// For a damaged project file: copies its backup, the last saved version, to `<name> (recovered).iskra` beside it
/// and opens the copy. The damaged file and the backup are left as they are.
pub(super) fn recover(s: &mut Session, params: Value) -> Result<Value> {
    let File { path } = parse("file.recover", params)?;
    let recovered = iskra_store::recover(&path)?;
    open(s, json!({ "path": recovered }))?;
    Ok(json!({ "path": recovered }))
}
