//! Event nodes (ISKRA-RUNTIME §3.2): what a game is told as an animation plays, a footstep or
//! a hit, on the frames it is keyed on. An event is a name and three defaults, an int, a float
//! and a string; a key fires it on its frame, with the values it sets and the defaults of the
//! rest. Nothing of it is seen or heard in Iskra: the game export takes it.

use serde::{Deserialize, Serialize};

use crate::{EventId, PegId, Shot};

/// An Event node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: EventId,
    /// Unique among the shot's nodes, as every node's name is: the name the game knows it by.
    pub name: String,
    /// The peg it is on: its row is under that peg's on the timeline, and a peg's character
    /// has the events on its pegs. `None`, it is free in the shot (a group's character has the
    /// events of the group).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg: Option<PegId>,
    /// The values a key fires it with where it sets none of its own.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub int: i32,
    #[serde(default, skip_serializing_if = "is_nought")]
    pub float: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub string: String,
    /// In frame order, one a frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<EventKey>,
    /// The library template it is a copy from, if it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

fn is_nought(value: &f64) -> bool {
    *value == 0.0
}

/// A frame the event fires on, and what it fires it with that is not the defaults.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventKey {
    pub frame: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub int: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub float: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string: Option<String>,
}

impl EventKey {
    pub fn at(frame: u32) -> EventKey {
        EventKey { frame, ..EventKey::default() }
    }
}

impl Event {
    pub fn new(id: EventId, name: impl Into<String>, peg: Option<PegId>) -> Event {
        Event { id, name: name.into(), peg, int: 0, float: 0.0, string: String::new(), keys: Vec::new(), template: None }
    }

    /// The key on `frame`, if it fires there.
    pub fn key(&self, frame: u32) -> Option<&EventKey> {
        self.keys.iter().find(|key| key.frame == frame)
    }

    /// Put `key` in, over one on its frame.
    pub fn set_key(&mut self, key: EventKey) {
        match self.keys.binary_search_by_key(&key.frame, |key| key.frame) {
            Ok(at) => self.keys[at] = key,
            Err(at) => self.keys.insert(at, key),
        }
    }

    /// Take the key on `frame` away; whether there was one.
    pub fn remove_key(&mut self, frame: u32) -> bool {
        let before = self.keys.len();
        self.keys.retain(|key| key.frame != frame);
        self.keys.len() != before
    }

    /// Move the key on `from` to `to`, over one there; whether there was one to move.
    pub fn move_key(&mut self, from: u32, to: u32) -> bool {
        let Some(at) = self.keys.iter().position(|key| key.frame == from) else { return false };
        let key = self.keys.remove(at);
        self.set_key(EventKey { frame: to, ..key });
        true
    }

    /// What `key` fires it with: its own values, else the defaults.
    pub fn values<'a>(&'a self, key: &'a EventKey) -> (i32, f64, &'a str) {
        (key.int.unwrap_or(self.int), key.float.unwrap_or(self.float), key.string.as_deref().unwrap_or(&self.string))
    }

    /// The same event with its keys `by` frames later.
    pub fn shifted(&self, by: u32) -> Event {
        let mut later = self.clone();
        for key in &mut later.keys {
            key.frame += by;
        }
        later
    }
}

impl Shot {
    pub fn event(&self, id: EventId) -> Option<&Event> {
        self.events.iter().find(|event| event.id == id).map(|event| &**event)
    }

    /// The events on `peg`, in the shot's order.
    pub fn events_on(&self, peg: PegId) -> impl Iterator<Item = &Event> {
        self.events.iter().map(|event| &**event).filter(move |event| event.peg == Some(peg))
    }

    /// A peg that goes: the events on it are on `parent`, its parent, as what it carried is.
    pub fn events_forget(&mut self, peg: PegId, parent: Option<PegId>) {
        for event in self.events.iter_mut().filter(|event| event.peg == Some(peg)) {
            std::sync::Arc::make_mut(event).peg = parent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_in_frame_order_one_a_frame() {
        let mut event = Event::new(EventId(1), "footstep", None);
        event.set_key(EventKey::at(8));
        event.set_key(EventKey::at(2));
        event.set_key(EventKey { int: Some(3), ..EventKey::at(8) });
        assert_eq!(event.keys.iter().map(|key| (key.frame, key.int)).collect::<Vec<_>>(), [(2, None), (8, Some(3))]);
        assert!(event.move_key(2, 8));
        assert_eq!(event.keys, [EventKey::at(8)]);
        assert!(!event.move_key(5, 6));
        assert!(event.remove_key(8) && !event.remove_key(8));
    }

    #[test]
    fn a_key_fires_its_own_values_and_the_defaults_of_the_rest() {
        let event = Event { int: 1, float: 0.5, string: "dust".into(), ..Event::new(EventId(1), "footstep", None) };
        assert_eq!(event.values(&EventKey::at(0)), (1, 0.5, "dust"));
        assert_eq!(event.values(&EventKey { float: Some(2.0), string: Some("mud".into()), ..EventKey::at(0) }), (1, 2.0, "mud"));
        assert_eq!(event.shifted(10).keys, []);
    }

    #[test]
    fn an_event_is_kept_in_the_file_with_what_is_not_its_default() {
        let mut event = Event::new(EventId(7), "hit", None);
        event.set_key(EventKey { string: Some("left".into()), ..EventKey::at(4) });
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json, serde_json::json!({ "id": 7, "name": "hit", "keys": [{ "frame": 4, "string": "left" }] }));
        assert_eq!(serde_json::from_value::<Event>(json).unwrap(), event);
    }
}
