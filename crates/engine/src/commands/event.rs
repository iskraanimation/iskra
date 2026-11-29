//! Event node commands (ISKRA-RUNTIME §3.2): an event is made in a shot, on a peg or free,
//! named, given its defaults, and keyed on the frames it fires on.

use std::sync::Arc;

use iskra_model::{Event, EventId, EventKey, PegId, Project, Shot, unique_name};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{checked_frames, checked_name, invalid, name_is_free, parse, shot_id, title};
use crate::{Result, Session};

/// The shot that holds the event a command names.
fn shot_of(project: &Project, event: u64) -> Result<&Shot> {
    match project.shots.iter().find(|shot| shot.event(EventId(event)).is_some()) {
        Some(shot) => Ok(shot),
        None => invalid(format!("no event {event}")),
    }
}

/// Change the event a command names.
fn change<T>(p: &mut Project, event: u64, f: impl FnOnce(&Shot, &mut Event) -> Result<T>) -> Result<T> {
    let within = shot_of(p, event)?.id;
    let shot = p.shot(within).expect("found above").clone();
    let Some(shot_mut) = p.shot_mut(within) else { return invalid("no such shot") };
    let held = shot_mut.events.iter_mut().find(|held| held.id == EventId(event)).expect("found above");
    f(&shot, Arc::make_mut(held))
}

/// A peg of `shot` an event can be on.
fn peg_in(shot: &Shot, peg: u64) -> Result<PegId> {
    match shot.peg(PegId(peg)) {
        Some(peg) => Ok(peg.id),
        None => invalid(format!("no peg {peg} in `{}`", shot.name)),
    }
}

fn finite(value: Option<f64>) -> Result<Option<f64>> {
    match value {
        Some(value) if !value.is_finite() => invalid("the float is a number"),
        value => Ok(value),
    }
}

pub(super) fn new(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        shot: Option<u64>,
        peg: Option<u64>,
        name: Option<String>,
        #[serde(default)]
        int: i32,
        #[serde(default)]
        float: f64,
        #[serde(default)]
        string: String,
        group: Option<u64>,
        at: Option<[f64; 2]>,
    }
    let id = "event.new";
    let Params { shot, peg, name, int, float, string, group, at } = parse(id, params)?;
    finite(Some(float))?;
    let made = s.edit(title(id), |p| {
        let within = match peg {
            Some(peg) => match p.shots.iter().find(|shot| shot.peg(PegId(peg)).is_some()) {
                Some(shot) => shot.id,
                None => return invalid(format!("no peg {peg}")),
            },
            None => shot_id(p, shot)?,
        };
        let made = EventId(p.new_id());
        let Some(shot) = p.shot(within) else { return invalid("no such shot") };
        let name = match &name {
            Some(name) => {
                let name = checked_name(name)?;
                name_is_free(shot, name, None)?;
                name.to_string()
            }
            None => unique_name("Event", shot.node_names()),
        };
        let peg = peg.map(|peg| peg_in(shot, peg)).transpose()?;
        let event = Event { int, float, string: string.clone(), ..Event::new(made, name, peg) };
        let Some(shot) = p.shot_mut(within) else { return Ok(made) };
        shot.events.push(Arc::new(event));
        super::group::put_into(p, within, group, at, made.0)?;
        Ok(made)
    })?;
    Ok(json!({ "id": made.0 }))
}

pub(super) fn delete(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
    }
    let id = "event.delete";
    let Params { event } = parse(id, params)?;
    s.edit(title(id), |p| {
        let within = shot_of(p, event)?.id;
        let Some(shot) = p.shot_mut(within) else { return Ok(()) };
        shot.events.retain(|held| held.id != EventId(event));
        shot.places.remove(&event);
        shot.colours.remove(&event);
        for group in &mut shot.groups {
            if group.members.contains(&event) {
                Arc::make_mut(group).members.remove(&event);
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

pub(super) fn rename(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        name: String,
    }
    let id = "event.rename";
    let Params { event, name } = parse(id, params)?;
    let name = checked_name(&name)?;
    s.edit(title(id), |p| {
        change(p, event, |shot, held| {
            name_is_free(shot, name, Some(event))?;
            held.name = name.to_string();
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Puts an event on a peg of its shot, or with none free in it.
pub(super) fn set_peg(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        peg: Option<u64>,
    }
    let id = "event.setPeg";
    let Params { event, peg } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, event, |shot, held| {
            held.peg = peg.map(|peg| peg_in(shot, peg)).transpose()?;
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Sets the values a key fires the event with where it sets none: those given.
pub(super) fn set_defaults(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        int: Option<i32>,
        float: Option<f64>,
        string: Option<String>,
    }
    let id = "event.setDefaults";
    let Params { event, int, float, string } = parse(id, params)?;
    let float = finite(float)?;
    s.edit(title(id), |p| {
        change(p, event, |_, held| {
            if let Some(int) = int {
                held.int = int;
            }
            if let Some(float) = float {
                held.float = float;
            }
            if let Some(string) = string {
                held.string = string;
            }
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

/// Fires the event on `frame`, with the values given and the defaults for the rest: over a key
/// there, which it replaces whole.
pub(super) fn set_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        frame: u32,
        int: Option<i32>,
        float: Option<f64>,
        string: Option<String>,
    }
    let id = "event.setKey";
    let Params { event, frame, int, float, string } = parse(id, params)?;
    checked_frames(frame, 1)?;
    let float = finite(float)?;
    s.edit(title(id), |p| {
        change(p, event, |_, held| {
            held.set_key(EventKey { frame, int, float, string });
            Ok(())
        })
    })?;
    Ok(Value::Null)
}

pub(super) fn remove_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        frame: u32,
    }
    let id = "event.removeKey";
    let Params { event, frame } = parse(id, params)?;
    s.edit(title(id), |p| {
        change(p, event, |_, held| match held.remove_key(frame) {
            true => Ok(()),
            false => invalid(format!("`{}` has no key on frame {frame}", held.name)),
        })
    })?;
    Ok(Value::Null)
}

/// Moves the key on `from` to `to`, over one there.
pub(super) fn move_key(s: &mut Session, params: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Params {
        event: u64,
        from: u32,
        to: u32,
    }
    let id = "event.moveKey";
    let Params { event, from, to } = parse(id, params)?;
    checked_frames(to, 1)?;
    s.edit(title(id), |p| {
        change(p, event, |_, held| match held.move_key(from, to) {
            true => Ok(()),
            false => invalid(format!("`{}` has no key on frame {from}", held.name)),
        })
    })?;
    Ok(Value::Null)
}
