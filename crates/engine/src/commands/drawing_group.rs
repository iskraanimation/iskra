//! Drawing group commands (POSES.md §4.23.8 step 10): a layer's groups of its drawings, which
//! the Drawing Substitution panel's bar shows as tabs. A drawing is in one group at most; a
//! group keeps its drawings in an order of its own. The node groups of a shot are another
//! thing, in `group`.

use iskra_model::{DrawingGroup, DrawingId, Layer, unique_name};
use serde::Deserialize;
use serde_json::{Value, json};

use super::layer::layer_mut;
use super::{checked_name, invalid, parse, title};
use crate::{Result, Session};

/// What a new group is called when it is given no name: "Group", "Group 2"…
const NEW: &str = "Group";

fn group_mut<'a>(layer: &'a mut Layer, name: &str) -> Result<&'a mut DrawingGroup> {
    let of = layer.name.clone();
    match layer.groups.iter_mut().find(|group| group.name == name) {
        Some(group) => Ok(group),
        None => invalid(format!("`{of}` has no group `{name}`")),
    }
}

/// Every one of `drawings` in the pool of `layer`, else why not.
fn checked_drawings(layer: &Layer, drawings: &[u64]) -> Result<Vec<DrawingId>> {
    let mut ids = Vec::with_capacity(drawings.len());
    for drawing in drawings.iter().copied().map(DrawingId) {
        if !layer.drawings.iter().any(|entry| entry.id == drawing) {
            return invalid(format!("`{}` has no drawing {}", layer.name, drawing.0));
        }
        if !ids.contains(&drawing) {
            ids.push(drawing);
        }
    }
    Ok(ids)
}

/// Puts drawings in the group `group`, after those it has, made at the end of the bar if the
/// layer has none of that name; without `group`, in a new one with a free name. Each is taken
/// out of the group it was in; one already in this group keeps its place. Returns the name.
pub(super) fn add(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        layer: u64,
        group: Option<String>,
        drawings: Vec<u64>,
    }
    let id = "drawingGroup.add";
    let Params { layer, group, drawings } = parse(id, params)?;
    let group = group.as_deref().map(checked_name).transpose()?.map(str::to_string);
    let name = s.edit(title(id), |p| {
        let layer = layer_mut(p, layer)?;
        let drawings = checked_drawings(layer, &drawings)?;
        let name = group.unwrap_or_else(|| unique_name(NEW, layer.groups.iter().map(|group| group.name.as_str())));
        if layer.group(&name).is_none() {
            layer.groups.push(DrawingGroup { name: name.clone(), drawings: Vec::new() });
        }
        for other in layer.groups.iter_mut().filter(|other| other.name != name) {
            other.drawings.retain(|id| !drawings.contains(id));
        }
        let group = group_mut(layer, &name)?;
        let new: Vec<DrawingId> = drawings.into_iter().filter(|id| !group.drawings.contains(id)).collect();
        group.drawings.extend(new);
        Ok(name)
    })?;
    Ok(json!({ "name": name }))
}

/// Takes drawings out of the groups they are in. They stay in the layer.
pub(super) fn remove(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        layer: u64,
        drawings: Vec<u64>,
    }
    let id = "drawingGroup.remove";
    let Params { layer, drawings } = parse(id, params)?;
    s.edit(title(id), |p| {
        let layer = layer_mut(p, layer)?;
        let drawings = checked_drawings(layer, &drawings)?;
        for group in &mut layer.groups {
            group.drawings.retain(|id| !drawings.contains(id));
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Puts a group's drawings in the order `order` gives, every one of them once: the order the
/// picker shows them in when the group is chosen. The layer's own order is not changed.
pub(super) fn reorder(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        layer: u64,
        group: String,
        order: Vec<u64>,
    }
    let id = "drawingGroup.reorder";
    let Params { layer, group, order } = parse(id, params)?;
    s.edit(title(id), |p| {
        let group = group_mut(layer_mut(p, layer)?, &group)?;
        let order: Vec<DrawingId> = order.into_iter().map(DrawingId).collect();
        for (at, drawing) in order.iter().enumerate() {
            if !group.drawings.contains(drawing) {
                return invalid(format!("drawing {} is not in `{}`", drawing.0, group.name));
            }
            if order[..at].contains(drawing) {
                return invalid(format!("drawing {} is given twice", drawing.0));
            }
        }
        if let Some(missing) = group.drawings.iter().find(|id| !order.contains(id)) {
            return invalid(format!("the order leaves out drawing {}: give every drawing of `{}`", missing.0, group.name));
        }
        group.drawings = order;
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Gives a group another name, free among the layer's groups.
pub(super) fn rename(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        layer: u64,
        group: String,
        name: String,
    }
    let id = "drawingGroup.rename";
    let Params { layer, group, name } = parse(id, params)?;
    let name = checked_name(&name)?.to_string();
    s.edit(title(id), |p| {
        let layer = layer_mut(p, layer)?;
        if name != group && layer.group(&name).is_some() {
            return invalid(format!("`{}` already has a group named `{name}`", layer.name));
        }
        let id = layer.id;
        group_mut(layer, &group)?.name = name.clone();
        // A drawings control stepping through it goes on doing so under its new name.
        if let Some(shot) = p.shots.iter_mut().find(|shot| shot.layer(id).is_some()).map(std::sync::Arc::make_mut) {
            let steps = |of: &iskra_model::DrawingsOf| of.stepped().any(|(layer, of)| layer == id && of == group);
            for control in shot.controls.iter_mut().filter(|control| control.drawings.as_ref().is_some_and(steps)) {
                if let Some(of) = &mut std::sync::Arc::make_mut(control).drawings {
                    let names = std::iter::once((of.layer, &mut of.group)).chain(of.also.iter_mut().map(|one| (one.layer, &mut one.group)));
                    names.filter(|(layer, of)| *layer == id && **of == group).for_each(|(_, of)| *of = name.clone());
                }
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Deletes a group. Its drawings stay in the layer, in no group.
pub(super) fn delete(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        layer: u64,
        group: String,
    }
    let id = "drawingGroup.delete";
    let Params { layer, group } = parse(id, params)?;
    s.edit(title(id), |p| {
        let layer = layer_mut(p, layer)?;
        group_mut(layer, &group)?;
        layer.groups.retain(|own| own.name != group);
        Ok(())
    })?;
    Ok(Value::Null)
}
