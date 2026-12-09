//! Pose Control commands (POSES.md §4.23.11 step 2): a control is made, given the rig's
//! values to hold, its poses stored by posing or from frames, and its point set, which keys
//! the rig it holds; a switch's point is keyed itself.

use std::collections::BTreeSet;
use std::sync::Arc;

use iskra_model::{
    ControlPlace, ControlShape, Corner, DrawingsOf, Interp, PegId, PoseControl, PoseControlId, Project, Setting, Shot, ShotId, Target, unique_name,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{checked_frames, checked_name, invalid, name_is_free, parse, shot_id, title};
use crate::{Result, Session};

/// The most stops, columns or rows a control has.
const MOST_PLACES: u32 = 64;

/// The shot that holds the control a command names.
fn shot_of(project: &Project, control: u64) -> Result<&Shot> {
    match project.shots.iter().find(|shot| shot.control(PoseControlId(control)).is_some()) {
        Some(shot) => Ok(shot),
        None => invalid(format!("no pose control {control}")),
    }
}

fn control_in(shot: &Shot, control: u64) -> Result<&PoseControl> {
    shot.control(PoseControlId(control)).map_or_else(|| invalid(format!("no pose control {control}")), Ok)
}

/// Change the control a command names, in its shot.
fn change<T>(p: &mut Project, control: u64, f: impl FnOnce(&mut Shot, PoseControlId) -> Result<T>) -> Result<T> {
    let within = shot_of(p, control)?.id;
    let Some(shot) = p.shot_mut(within) else { return invalid("no such shot") };
    f(shot, PoseControlId(control))
}

fn held_mut(shot: &mut Shot, id: PoseControlId) -> &mut PoseControl {
    shot.control_mut(id).expect("found by shot_of")
}

/// A shape as a command gives it, within its sizes.
fn checked_shape(shape: ControlShape) -> Result<ControlShape> {
    let sized = |what: &str, count: u32| {
        if (1..=MOST_PLACES).contains(&count) { Ok(()) } else { invalid(format!("a control has 1 to {MOST_PLACES} {what}")) }
    };
    match &shape {
        ControlShape::Slider { stops, .. } => sized("stops", *stops)?,
        ControlShape::Grid { columns, rows, seams } => {
            sized("columns", *columns)?;
            sized("rows", *rows)?;
            if let Some(seam) = seams.iter().find(|seam| **seam + 1 >= *columns) {
                return invalid(format!("a seam is between a column and the next: column {seam} is the last or beyond"));
            }
        }
        ControlShape::Pad | ControlShape::Switch => {}
    }
    Ok(shape)
}

/// `at` is a place on `control` a pose can be at.
fn checked_place(control: &PoseControl, at: [f64; 2]) -> Result<[f64; 2]> {
    if control.shape.is_place(at) {
        return Ok(at);
    }
    let what = match control.shape {
        ControlShape::Slider { .. } => "a stop, at a whole x from 0, y 0",
        ControlShape::Grid { .. } => "a point of the grid, a whole column and row from 0",
        ControlShape::Pad => "on the pad, from 0 to 1 each way",
        ControlShape::Switch => "off at [0, 0] or on at [1, 0]",
    };
    invalid(format!("[{}, {}] is not a place on `{}`: a pose is {what}", at[0], at[1], control.name))
}

fn stored_at(control: &PoseControl, at: [f64; 2]) -> Result<usize> {
    control.pose_at(at).map_or_else(|| invalid(format!("`{}` has no pose at [{}, {}]", control.name, at[0], at[1])), Ok)
}

/// The values a command names: every value of `nodes` a control can hold, and `values`, each
/// one the shot has.
fn targets(shot: &Shot, nodes: &[u64], values: &[Target]) -> Result<Vec<Target>> {
    let mut found: Vec<Target> = Vec::new();
    for node in nodes {
        let of = shot.targets_of(*node);
        if of.is_empty() {
            return invalid(format!("`{}` has no peg, deformer or layer {node}", shot.name));
        }
        found.extend(of.into_iter().filter(|target| !found.contains(target)).collect::<Vec<_>>());
    }
    for value in values {
        if shot.own(*value, 0).is_none() {
            return invalid(format!("`{}` has no value {}", shot.name, serde_json::to_string(value).unwrap_or_default()));
        }
        if !found.contains(value) {
            found.push(*value);
        }
    }
    Ok(found)
}

/// Hold `targets` in the control, each at its base on `frame`. Returns how many were new.
fn hold(shot: &mut Shot, id: PoseControlId, targets: &[Target], frame: u32) -> usize {
    let bases: Vec<(Target, Setting)> = targets.iter().filter_map(|target| Some((*target, shot.base_of(*target, frame)?))).collect();
    let control = held_mut(shot, id);
    let before = control.held.len();
    for (target, base) in bases {
        control.hold(target, base);
    }
    control.held.len() - before
}

/// The frame poses are stored from: the one the control's poses are being edited on, or the
/// one given.
fn frame_of(control: &PoseControl, frame: Option<u32>) -> Result<u32> {
    match (control.editing.as_ref(), frame) {
        (Some(editing), _) => Ok(editing.frame),
        (None, Some(frame)) => Ok(frame),
        (None, None) => invalid(format!("say on which `frame` to take `{}`'s pose from, or edit its poses", control.name)),
    }
}

/// What the rig's own values of the control's held ones are on `frame`.
fn own_values(shot: &Shot, control: &PoseControl, frame: u32) -> Vec<Setting> {
    control.held.iter().map(|held| shot.own(held.target, frame).unwrap_or(held.base)).collect()
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Named {
    #[serde(default)]
    nodes: Vec<u64>,
    #[serde(default)]
    values: Vec<Target>,
}

/// Makes a Pose Control in `shot` (or the shot of `nodes`, or the first shot) of `shape`
/// (`{ "slider": { "stops": 3 } }`, `{ "grid": { "columns": 3, "rows": 3 } }` or `"pad"`),
/// holding every value of `nodes` and the `values` named, at their bases on `frame`. Last in
/// the order, so it wins where it holds what another does. Returns its `id`.
pub(super) fn new(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        shot: Option<u64>,
        name: Option<String>,
        shape: ControlShape,
        #[serde(flatten)]
        named: Named,
        #[serde(default)]
        frame: u32,
        #[serde(default = "yes")]
        blend: bool,
        at: Option<[f64; 2]>,
        drawings: Option<DrawingsOf>,
    }
    fn yes() -> bool {
        true
    }
    let id = "control.new";
    let Params { shot, name, shape, named, frame, blend, at, drawings } = parse(id, params)?;
    let shape = checked_shape(shape)?;
    if at.is_some_and(|at| at.iter().any(|v| !v.is_finite() || v.abs() > 1e6)) {
        return invalid("a place in the node view is within ±1000000");
    }
    let made = s.edit(title(id), |p| {
        let of_nodes = named.nodes.first().and_then(|node| p.shots.iter().find(|shot| !shot.targets_of(*node).is_empty())).map(|shot| shot.id);
        let within: ShotId = match (shot, of_nodes) {
            (Some(shot), _) => shot_id(p, Some(shot))?,
            (None, Some(found)) => found,
            (None, None) => shot_id(p, None)?,
        };
        // A drawings control is in the shot of its layer, a slider of the group's drawings.
        let within = match &drawings {
            Some(of) => {
                p.shots.iter().find(|shot| shot.layer(of.layer).is_some()).map_or_else(|| invalid(format!("no layer {}", of.layer.0)), |shot| Ok(shot.id))?
            }
            None => within,
        };
        let made = PoseControlId(p.new_id());
        let Some(shot) = p.shot_mut(within) else { return invalid("no such shot") };
        let mut shape = shape;
        let mut named = Named { nodes: named.nodes.clone(), values: named.values.clone() };
        if let Some(of) = &drawings {
            let layer = shot.layer(of.layer).map_or_else(|| invalid("no such layer"), Ok)?;
            let Some(group) = layer.group(&of.group) else { return invalid(format!("`{}` has no group `{}`", layer.name, of.group)) };
            if group.drawings.is_empty() {
                return invalid(format!("the group `{}` of `{}` has no drawings", of.group, layer.name));
            }
            shape = ControlShape::Slider { stops: (group.drawings.len() as u32).min(MOST_PLACES), across: true };
            named = Named { nodes: Vec::new(), values: vec![Target::Drawing(of.layer)] };
        }
        let default_name = match &drawings {
            Some(of) => format!("{} {}", shot.layer(of.layer).map_or("", |layer| layer.name.as_str()), of.group),
            None => "Control".to_string(),
        };
        let name = match &name {
            Some(name) => {
                let name = checked_name(name)?;
                name_is_free(shot, name, None)?;
                name.to_string()
            }
            None => unique_name(&default_name, shot.node_names()),
        };
        let held = targets(shot, &named.nodes, &named.values)?;
        let mut control = PoseControl::new(made, &name, shape);
        control.blend = blend && drawings.is_none();
        control.drawings = drawings;
        shot.controls.push(Arc::new(control));
        hold(shot, made, &held, frame);
        if let Some(at) = at {
            shot.places.insert(made.0, at);
        }
        Ok(made)
    })?;
    Ok(json!({ "id": made.0 }))
}

/// Deletes a control. The rig is as its own values have it, without the control's poses.
pub(super) fn delete(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
    }
    let id = "control.delete";
    let Params { control } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            // One being edited puts the rig back first.
            if let Some(editing) = shot.control(id).and_then(|control| control.editing.clone()) {
                shot.put_back(&editing);
            }
            shot.controls.retain(|held| held.id != id);
            shot.disconnect(iskra_model::Source::Control(id));
            shot.places.remove(&control);
            shot.colours.remove(&control);
            for follower in shot.controls.iter_mut().filter(|follower| follower.follows == Some(id)) {
                Arc::make_mut(follower).follows = None;
            }
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

pub(super) fn rename(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        name: String,
    }
    let id = "control.rename";
    let Params { control, name } = parse(id, params)?;
    let name = checked_name(&name)?;
    s.edit(title(id), |p| {
        name_is_free(shot_of(p, control)?, name, Some(control))?;
        change(p, control, |shot, id| {
            held_mut(shot, id).name = name.to_string();
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Gives a control another shape, or another size of its own. Its poses must all be at
/// places of the new one; its point is held within it.
pub(super) fn set_shape(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        shape: ControlShape,
    }
    let id = "control.setShape";
    let Params { control, shape } = parse(id, params)?;
    let shape = checked_shape(shape)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            if let Some(off) = control.poses.iter().find(|pose| !shape.is_place(pose.at)) {
                return invalid(format!(
                    "`{}` has a pose at [{}, {}], which is not on the new shape: clear it or move it first",
                    control.name, off.at[0], off.at[1]
                ));
            }
            control.point = shape.clamp(control.point);
            control.shape = shape;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Sets whether a control blends its poses, or shows the nearest whole: a picker of poses.
pub(super) fn set_blend(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        blend: bool,
    }
    let id = "control.setBlend";
    let Params { control, blend } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            held_mut(shot, id).blend = blend;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Sets a grid's seams: the columns between which and the next its poses change at once.
pub(super) fn set_seams(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        seams: Vec<u32>,
    }
    let id = "control.setSeams";
    let Params { control, seams } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            let ControlShape::Grid { columns, rows, .. } = control.shape else {
                return invalid(format!("`{}` is not a grid: only a grid has seams", control.name));
            };
            let seams: Vec<u32> = seams.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
            control.shape = checked_shape(ControlShape::Grid { columns, rows, seams })?;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Gives a control more values to hold: every value of `nodes` (pegs, deformers, layers) and
/// the `values` named, each at its base, its still value (for a drawing, the one shown on
/// `frame`); its poses hold each at its base too. Returns how many were new.
pub(super) fn hold_values(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        #[serde(flatten)]
        named: Named,
        frame: Option<u32>,
    }
    let id = "control.hold";
    let Params { control, named, frame } = parse(id, params)?;
    let added = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let frame = control_in(shot, id.0)?.editing.as_ref().map_or(frame.unwrap_or(0), |editing| editing.frame);
            let held = targets(shot, &named.nodes, &named.values)?;
            Ok(hold(shot, id, &held, frame))
        })
    })?;
    Ok(json!({ "held": added }))
}

/// Lets go of values a control holds: every value of `nodes`, and the `values` named.
pub(super) fn let_go(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        #[serde(flatten)]
        named: Named,
    }
    let id = "control.letGo";
    let Params { control, named } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            for node in &named.nodes {
                control.forget(*node);
            }
            for value in &named.values {
                control.let_go(*value);
            }
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Lets go of every value a control holds that no pose changes: each at its base in all of
/// them. Returns how many it let go of.
pub(super) fn trim(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
    }
    let id = "control.trim";
    let Params { control } = parse(id, params)?;
    let gone = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            let unchanged: Vec<Target> = (0..control.held.len())
                .filter(|index| control.poses.iter().all(|pose| !pose.values[*index].differs(control.held[*index].base)))
                .map(|index| control.held[index].target)
                .collect();
            for target in &unchanged {
                control.let_go(*target);
            }
            Ok(unchanged.len())
        })
    })?;
    Ok(json!({ "letGo": gone }))
}

/// Begins editing a control's poses on `frame` (POSES.md §4.23.8 step 5): the rig is kept as
/// it is, to be put back by `control.done`, and meanwhile the control poses nothing, so what
/// is moved is the pose being made. One control of a shot at a time.
pub(super) fn edit_poses(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        frame: u32,
    }
    let id = "control.editPoses";
    let Params { control, frame } = parse(id, params)?;
    checked_frames(frame, 1)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            if let Some(other) = shot.controls.iter().find(|other| other.editing.is_some()) {
                return invalid(format!("the poses of `{}` are being edited: be done with them first", other.name));
            }
            let editing = shot.editing_from(frame);
            held_mut(shot, id).editing = Some(editing);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Ends editing a control's poses: the rig is put back as it was when it began, keys and all.
pub(super) fn done(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
    }
    let id = "control.done";
    let Params { control } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let Some(editing) = held_mut(shot, id).editing.take() else {
                return invalid(format!("the poses of `{}` are not being edited", control_in(shot, id.0)?.name));
            };
            shot.put_back(&editing);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Stores the rig's own values of what a control holds as its pose at `at`, in place of one
/// there: as they are now, while its poses are edited, or on `frame`. With `holdChanged`,
/// while they are edited, it first takes in every value changed since they began. Returns
/// `changed`: the values changed since then that it does not hold, to be offered.
pub(super) fn store(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        control: u64,
        at: [f64; 2],
        frame: Option<u32>,
        #[serde(default)]
        hold_changed: bool,
    }
    let id = "control.store";
    let Params { control, at, frame, hold_changed } = parse(id, params)?;
    let changed = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            if held.drawings.is_some() {
                return invalid(format!("`{}` steps through a drawing group: its stops are the group's drawings, not poses", held.name));
            }
            let (at, frame) = (checked_place(held, at)?, frame_of(held, frame)?);
            let changed = held.editing.as_ref().map(|editing| shot.changed_since(editing)).unwrap_or_default();
            if hold_changed {
                if held.editing.is_none() {
                    return invalid(format!("edit the poses of `{}` to take in what was changed", held.name));
                }
                let control = held_mut(shot, id);
                for (target, base) in &changed {
                    control.hold(*target, *base);
                }
            }
            let values = own_values(shot, control_in(shot, id.0)?, frame);
            let control = held_mut(shot, id);
            control.store(at, values);
            let not_held: Vec<Target> = changed.iter().map(|(target, _)| *target).filter(|target| control.held_index(*target).is_none()).collect();
            Ok(not_held)
        })
    })?;
    Ok(json!({ "changed": changed }))
}

/// Puts the rig in a control's pose at `at`, while its poses are edited: its own values of
/// what the control holds are set to the pose's, to be changed and stored again.
pub(super) fn recall(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        at: [f64; 2],
    }
    let id = "control.recall";
    let Params { control, at } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            let Some(editing) = &held.editing else { return invalid(format!("edit the poses of `{}` to put the rig in one", held.name)) };
            let pose = &held.poses[stored_at(held, at)?];
            let set: Vec<(Target, Setting)> = held.held.iter().map(|held| held.target).zip(pose.values.iter().copied()).collect();
            let frame = editing.frame;
            for (target, value) in set {
                shot.set_own(target, frame, value, false);
            }
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Clears a control's pose at `at`.
pub(super) fn clear(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        at: [f64; 2],
    }
    let id = "control.clear";
    let Params { control, at } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let index = stored_at(control_in(shot, id.0)?, at)?;
            held_mut(shot, id).poses.remove(index);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Moves a control's pose from `from` to `to`, a place with no pose.
pub(super) fn move_pose(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        from: [f64; 2],
        to: [f64; 2],
    }
    let id = "control.movePose";
    let Params { control, from, to } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            let (index, to) = (stored_at(held, from)?, checked_place(held, to)?);
            if held.pose_at(to).is_some_and(|other| other != index) {
                return invalid(format!("`{}` has a pose at [{}, {}] already", held.name, to[0], to[1]));
            }
            held_mut(shot, id).poses[index].at = to;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Names a control's pose at `at` (*angry*, *sad*), or with an empty name, unnames it.
pub(super) fn name_pose(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        at: [f64; 2],
        name: String,
    }
    let id = "control.namePose";
    let Params { control, at, name } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let index = stored_at(control_in(shot, id.0)?, at)?;
            held_mut(shot, id).poses[index].name = name.trim().to_string();
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// The places poses go to and come from on frames, in order: a slider's stops and a grid's
/// points along each row, the top first; a pad's poses in their order.
fn laid_places(control: &PoseControl) -> Vec<[f64; 2]> {
    match control.shape {
        ControlShape::Pad => control.poses.iter().map(|pose| pose.at).collect(),
        _ => control.shape.places(),
    }
}

/// Stores the rig's poses on a run of frames from `from` as a control's poses, one a frame,
/// as Harmony's riggers pose on the timeline (POSES.md §4.23.8 step 6): frame `from` to the
/// first place, the next frame to the next, along each row of a grid, the top first; on a
/// pad, to the places of its poses in their order. `count` stops sooner. With `holdChanged`,
/// it first takes in every value of the shot that is not the same on all those frames.
/// Returns how many poses it stored.
pub(super) fn store_from_frames(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        control: u64,
        from: u32,
        count: Option<usize>,
        #[serde(default)]
        hold_changed: bool,
    }
    let id = "control.storeFromFrames";
    let Params { control, from, count, hold_changed } = parse(id, params)?;
    let stored = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            if held.editing.is_some() {
                return invalid(format!("be done editing the poses of `{}` first", held.name));
            }
            let mut places = laid_places(held);
            if places.is_empty() {
                return invalid(format!("`{}` is a pad with no poses: store them one by one, at the places they go", held.name));
            }
            places.truncate(count.unwrap_or(places.len()));
            checked_frames(from, places.len() as u32)?;
            let frames: Vec<u32> = (from..from + places.len() as u32).collect();
            if hold_changed {
                let nodes: Vec<u64> =
                    shot.pegs.iter().map(|p| p.id.0).chain(shot.deformers.iter().map(|d| d.id.0)).chain(shot.layers.iter().map(|l| l.id.0)).collect();
                let all: Vec<Target> = nodes.iter().flat_map(|node| shot.targets_of(*node)).collect();
                let moving: Vec<Target> = all
                    .into_iter()
                    .filter(|target| {
                        let first = shot.own(*target, from);
                        frames.iter().any(|frame| match (first, shot.own(*target, *frame)) {
                            (Some(first), Some(now)) => first.differs(now),
                            _ => false,
                        })
                    })
                    .collect();
                hold(shot, id, &moving, from);
            }
            let held = control_in(shot, id.0)?;
            let poses: Vec<([f64; 2], Vec<Setting>)> = places.iter().zip(&frames).map(|(at, frame)| (*at, own_values(shot, held, *frame))).collect();
            let control = held_mut(shot, id);
            for (at, values) in poses {
                control.store(at, values);
            }
            Ok(places.len())
        })
    })?;
    Ok(json!({ "stored": stored }))
}

/// Lays a control's poses out on frames from `from` as keys of the rig, the way back of
/// `control.storeFromFrames` (Harmony's Unroll): each place's pose keyed on its frame, in the
/// same order, a place with no pose leaving its frame unkeyed. They can then be changed there
/// and stored again. Returns how many frames it took.
pub(super) fn lay_out_on_frames(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        from: u32,
    }
    let id = "control.layOutOnFrames";
    let Params { control, from } = parse(id, params)?;
    let frames = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            if held.editing.is_some() {
                return invalid(format!("be done editing the poses of `{}` first", held.name));
            }
            let places = laid_places(held);
            if places.is_empty() {
                return invalid(format!("`{}` has no poses to lay out", held.name));
            }
            checked_frames(from, places.len() as u32)?;
            let mut keys: Vec<(Target, u32, Setting)> = Vec::new();
            for (frame, at) in (from..).zip(&places) {
                let Some(pose) = held.pose_at(*at).map(|index| &held.poses[index]) else { continue };
                keys.extend(held.held.iter().zip(&pose.values).map(|(held, value)| (held.target, frame, *value)));
            }
            for (target, frame, value) in keys {
                shot.set_own(target, frame, value, true);
            }
            Ok(places.len())
        })
    })?;
    Ok(json!({ "frames": frames }))
}

/// Puts a control's point at `at`, held within its shape, and the blend of its poses there
/// into the rig's values it holds (and those of the controls that follow it): keyed on
/// `frame` with `animate` or where a value has keys, else on every frame, as a peg dragged
/// is. A switch's point is keyed itself on `frame` with `animate` or where it has keys.
pub(super) fn set(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        at: [f64; 2],
        frame: Option<u32>,
        #[serde(default)]
        animate: bool,
    }
    let id = "control.set";
    let Params { control, at, frame, animate } = parse(id, params)?;
    if at.iter().any(|v| !v.is_finite()) {
        return invalid("a point is two numbers");
    }
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = shot.leader(control_in(shot, id.0)?);
            // A frame is wanted where something is keyed: a switch's point, else what it holds.
            let keys = animate || if held.shape == ControlShape::Switch { !held.track.is_empty() } else { held_keyed(shot, held) };
            let frame = match frame {
                Some(frame) => frame,
                None if !keys => 0,
                None => return invalid(format!("`{}` keys on a frame: say on which `frame`", held.name)),
            };
            checked_frames(frame, 1)?;
            shot.set_control(id, at, frame, animate);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Whether a control, or one that follows it, holds a value with keys, or shows a drawing,
/// which is set on its frame alone: setting it then wants a frame.
fn held_keyed(shot: &Shot, leader: &PoseControl) -> bool {
    shot.controls.iter().filter(|control| shot.leader(control).id == leader.id).flat_map(|control| control.held.iter()).any(|held| shot.is_keyed(held.target))
}

/// A switch, whose point is keyed: another control keys the rig, not itself.
fn switch_of(control: &PoseControl) -> Result<()> {
    if control.shape == ControlShape::Switch {
        Ok(())
    } else {
        invalid(format!("`{}` keys the rig it holds, not itself: only a switch has keys", control.name))
    }
}

/// Keys a switch's point on `frame` where it is there.
pub(super) fn set_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        frame: u32,
    }
    let id = "control.setKey";
    let Params { control, frame } = parse(id, params)?;
    checked_frames(frame, 1)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            switch_of(control)?;
            let at = control.own_point_at(frame);
            control.track.set(frame, at);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Takes the key of a control's point on `frame` away. With its last, the point stays where
/// that key had it.
pub(super) fn remove_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        frame: u32,
    }
    let id = "control.removeKey";
    let Params { control, frame } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            let Some(key) = control.track.remove(frame) else { return invalid(format!("`{}` has no keyframe on frame {frame}", control.name)) };
            if control.track.is_empty() {
                control.point = key.value;
            }
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Moves the key of a control's point on `from` to `to`. One on `to` gives way.
pub(super) fn move_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        from: u32,
        to: u32,
    }
    let id = "control.moveKey";
    let Params { control, from, to } = parse(id, params)?;
    checked_frames(to, 1)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            if control.track.key(from).is_none() {
                return invalid(format!("`{}` has no keyframe on frame {from}", control.name));
            }
            control.track.move_key(from, to);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Sets how the key of a control's point on `frame` eases, `into` it, `out` of it or both, as
/// a peg's do.
pub(super) fn set_ease(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        frame: u32,
        into: Option<Interp>,
        out: Option<Interp>,
    }
    let id = "control.setEase";
    let Params { control, frame, into, out } = parse(id, params)?;
    if into == Some(Interp::Hold) {
        return invalid("a value is held out of a keyframe, not into one");
    }
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            let name = control.name.clone();
            let Some(key) = control.track.key_mut(frame) else { return invalid(format!("`{name}` has no keyframe on frame {frame}")) };
            (key.into, key.out) = (into.unwrap_or(key.into), out.unwrap_or(key.out));
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Puts a control at `index` in its shot's order of controls: where two hold a value, the
/// later wins (POSES.md §4.23.7 answer 8).
pub(super) fn set_order(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        index: usize,
    }
    let id = "control.setOrder";
    let Params { control, index } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let at = shot.controls.iter().position(|held| held.id == id).expect("found by shot_of");
            let moved = shot.controls.remove(at);
            let index = index.min(shot.controls.len());
            shot.controls.insert(index, moved);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Has a control take the point of `follows`, another of the same shape and size, keeping its
/// own poses; or with `follows` null or left out, its own point again.
pub(super) fn follow(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        follows: Option<u64>,
    }
    let id = "control.follow";
    let Params { control, follows } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let held = control_in(shot, id.0)?;
            if let Some(follows) = follows {
                let Some(followed) = shot.control(PoseControlId(follows)) else { return invalid(format!("`{}` has no pose control {follows}", shot.name)) };
                if !followed.shape.same_places(&held.shape) {
                    return invalid(format!("`{}` is not of the shape and size of `{}`: it can't follow it", held.name, followed.name));
                }
                // No loop: what it follows does not follow it, by any chain.
                let mut at = Some(followed);
                for _ in 0..=shot.controls.len() {
                    match at {
                        Some(other) if other.id == id => return invalid(format!("`{}` follows `{}` already, by a chain", followed.name, held.name)),
                        Some(other) => at = other.follows.and_then(|next| shot.control(next)),
                        None => break,
                    }
                }
            }
            held_mut(shot, id).follows = follows.map(PoseControlId);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Switches a control on or off. Off, it poses nothing, in the window and in a render alike.
pub(super) fn set_enabled(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        enabled: bool,
    }
    let id = "control.setEnabled";
    let Params { control, enabled } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            held_mut(shot, id).off = !enabled;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Places a control where it is drawn (POSES.md §4.23.8 step 11): its place at `index` (0, its
/// first; as many as it has, a new one) carried by `peg`, or with `peg` null in the scene, or
/// with `corner` fixed to that corner of the viewport, `at` its middle and `size` its width
/// in the units of where it is. What is not given stays. Returns how many places it has.
pub(super) fn place(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        #[serde(default)]
        index: usize,
        #[serde(default, deserialize_with = "some")]
        peg: Option<Option<u64>>,
        at: Option<[f64; 2]>,
        size: Option<f64>,
        #[serde(default, deserialize_with = "some")]
        corner: Option<Option<Corner>>,
    }
    fn some<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<T>, D::Error> {
        T::deserialize(d).map(Some)
    }
    let id = "control.place";
    let Params { control, index, peg, at, size, corner } = parse(id, params)?;
    if at.is_some_and(|at| at.iter().any(|v| !v.is_finite() || v.abs() > 1e6)) {
        return invalid("a control's place is within ±1000000");
    }
    if size.is_some_and(|size| !(1.0..=1e5).contains(&size)) {
        return invalid("a control is 1 to 100000 wide");
    }
    let places = s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            if let Some(Some(peg)) = peg
                && shot.peg(PegId(peg)).is_none()
            {
                return invalid(format!("`{}` has no peg {peg}", shot.name));
            }
            let control = held_mut(shot, id);
            if index > control.places.len() {
                return invalid(format!("`{}` has {} places: the next is {}", control.name, control.places.len(), control.places.len()));
            }
            if index == control.places.len() {
                control.places.push(ControlPlace::default());
            }
            let place = &mut control.places[index];
            if let Some(peg) = peg {
                place.peg = peg.map(PegId);
            }
            if let Some(corner) = corner {
                place.corner = corner;
            }
            place.at = at.unwrap_or(place.at);
            place.size = size.unwrap_or(place.size);
            if place.corner.is_some() {
                place.peg = None;
            }
            Ok(control.places.len())
        })
    })?;
    Ok(json!({ "places": places }))
}

/// Takes the place at `index` away from a control; with none left it is not drawn.
pub(super) fn remove_place(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        control: u64,
        index: usize,
    }
    let id = "control.removePlace";
    let Params { control, index } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, control, |shot, id| {
            let control = held_mut(shot, id);
            if index >= control.places.len() {
                return invalid(format!("`{}` has no place {index}", control.name));
            }
            control.places.remove(index);
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Shows or puts away controls: those named in `controls`, or every control of `shot` (the
/// first shot where it is left out).
pub(super) fn set_shown(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        controls: Option<Vec<u64>>,
        shot: Option<u64>,
        shown: bool,
    }
    let id = "control.setShown";
    let Params { controls, shot, shown } = parse(id, params)?;
    s.edit(title(id), |p| {
        let named: Vec<(ShotId, u64)> = match &controls {
            Some(controls) => controls.iter().map(|control| Ok((shot_of(p, *control)?.id, *control))).collect::<Result<_>>()?,
            None => {
                let within = shot_id(p, shot)?;
                p.shot(within).map(|shot| shot.controls.iter().map(|control| (within, control.id.0)).collect()).unwrap_or_default()
            }
        };
        for (within, control) in named {
            if let Some(held) = p.shot_mut(within).and_then(|shot| shot.control_mut(PoseControlId(control)))
                && held.hidden == shown
            {
                held.hidden = !shown;
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}
