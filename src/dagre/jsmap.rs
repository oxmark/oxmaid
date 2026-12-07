//! A map that iterates like the keys of a JavaScript object.
//!
//! graphlib keeps nodes, edges and adjacency in plain objects, so their
//! iteration order is the ECMAScript property order: array index keys
//! (`"0"`, `"7"`, `"42"`) first in ascending numeric order, then the other
//! keys in insertion order. dagre's results depend on that order.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// A node or edge id.
pub(crate) type Id = Rc<str>;

/// `key` as an array index, when JavaScript would treat it as one.
fn array_index(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    if b.is_empty() || b.len() > 10 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if b.len() > 1 && b[0] == b'0' {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    (n < u64::from(u32::MAX)).then_some(n as u32)
}

#[derive(Clone, Debug)]
pub(crate) struct JsMap<V> {
    ints: BTreeMap<u32, (Id, V)>,
    slots: Vec<Option<(Id, V)>>,
    pos: HashMap<Id, usize>,
}

impl<V> Default for JsMap<V> {
    fn default() -> Self {
        JsMap {
            ints: BTreeMap::new(),
            slots: Vec::new(),
            pos: HashMap::new(),
        }
    }
}

impl<V> JsMap<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.ints.len() + self.pos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains_key(&self, key: &str) -> bool {
        match array_index(key) {
            Some(i) => self.ints.contains_key(&i),
            None => self.pos.contains_key(key),
        }
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        match array_index(key) {
            Some(i) => self.ints.get(&i).map(|(_, v)| v),
            None => {
                let p = *self.pos.get(key)?;
                self.slots[p].as_ref().map(|(_, v)| v)
            }
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        match array_index(key) {
            Some(i) => self.ints.get_mut(&i).map(|(_, v)| v),
            None => {
                let p = *self.pos.get(key)?;
                self.slots[p].as_mut().map(|(_, v)| v)
            }
        }
    }

    /// Sets `key`, keeping its place when it already exists.
    pub fn insert(&mut self, key: Id, value: V) {
        match array_index(&key) {
            Some(i) => {
                self.ints.insert(i, (key, value));
            }
            None => {
                if let Some(&p) = self.pos.get(&key) {
                    self.slots[p] = Some((key, value));
                } else {
                    self.pos.insert(key.clone(), self.slots.len());
                    self.slots.push(Some((key, value)));
                }
            }
        }
    }

    /// The value at `key`, inserted with `f` when missing.
    pub fn entry_or_insert_with(&mut self, key: &Id, f: impl FnOnce() -> V) -> &mut V {
        if !self.contains_key(key) {
            self.insert(key.clone(), f());
        }
        self.get_mut(key).unwrap()
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        match array_index(key) {
            Some(i) => self.ints.remove(&i).map(|(_, v)| v),
            None => {
                let p = self.pos.remove(key)?;
                let v = self.slots[p].take().map(|(_, v)| v);
                if self.slots.len() > 32 && self.pos.len() * 2 < self.slots.len() {
                    self.compact();
                }
                v
            }
        }
    }

    fn compact(&mut self) {
        self.slots.retain(Option::is_some);
        for (i, s) in self.slots.iter().enumerate() {
            let (k, _) = s.as_ref().unwrap();
            *self.pos.get_mut(k).unwrap() = i;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Id, &V)> {
        self.ints
            .values()
            .map(|(k, v)| (k, v))
            .chain(self.slots.iter().flatten().map(|(k, v)| (k, v)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Id, &mut V)> {
        self.ints
            .values_mut()
            .map(|(k, v)| (&*k, v))
            .chain(self.slots.iter_mut().flatten().map(|(k, v)| (&*k, v)))
    }

    pub fn keys(&self) -> Vec<Id> {
        self.iter().map(|(k, _)| k.clone()).collect()
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_keys_come_first() {
        let mut m = JsMap::new();
        for k in ["b", "10", "a", "2", "02", "-1", "4294967295", "0"] {
            m.insert(Id::from(k), ());
        }
        let keys: Vec<String> = m.keys().iter().map(|k| k.to_string()).collect();
        assert_eq!(keys, ["0", "2", "10", "b", "a", "02", "-1", "4294967295"]);
        m.remove("b");
        m.insert(Id::from("b"), ());
        let keys: Vec<String> = m.keys().iter().map(|k| k.to_string()).collect();
        assert_eq!(keys, ["0", "2", "10", "a", "02", "-1", "4294967295", "b"]);
    }
}
