//! Property holders (`MapPropertyHolder`) and the property keys of ELK
//! Layered: `InternalProperties`, `LayeredOptions` and `CoreOptions`.
//!
//! A property is a zero-sized marker type implementing [`Prop`]; its value type
//! and default mirror the Java `IProperty`. Values are stored type-erased, so
//! a processor can declare a property with its own value type next to its
//! code (see [`properties!`]).

use std::any::Any;
use std::fmt::Debug;

use super::graph::{EdgeId, GraphId, LabelId, LayerId, NodeId, PortId};
use super::options::*;
use crate::elk::math::{KVector, KVectorChain, Spacing};
use crate::elk::random::JavaRandom;

/// A property key: its Java id and its place in the key table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key(pub &'static KeyInfo);

/// Reads a property value from the step oracle's JSON.
#[cfg(test)]
pub(crate) type FromJson =
    fn(&crate::elk::json::Json, &super::state::LoadCx) -> Result<Box<dyn PropValue>, String>;

/// Static information about a property key.
#[derive(Debug)]
pub(crate) struct KeyInfo {
    /// The Java property id, such as `org.eclipse.elk.spacing.nodeNode`.
    pub id: &'static str,
    /// Reads a value from the step oracle's JSON (tests only).
    #[cfg(test)]
    pub from_json: FromJson,
    /// Writes a value as the step oracle's JSON (tests only).
    #[cfg(test)]
    pub to_json: fn(&dyn PropValue, &super::state::DumpCx) -> crate::elk::json::Json,
}

// Keys compare by their Java id: a `const` key's `&KeyInfo` is not
// guaranteed to have a single address (each codegen unit may get its own
// copy), so pointer equality can fail for the same property.
impl PartialEq for KeyInfo {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self, o) || self.id == o.id
    }
}
impl Eq for KeyInfo {}
impl std::hash::Hash for KeyInfo {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.id.hash(h)
    }
}

/// A typed property (`IProperty<T>`).
pub(crate) trait Prop: 'static {
    type T: Clone + Debug + 'static;
    const KEY: Key;
    /// `IProperty.getDefault()`.
    fn default() -> Self::T;
}

/// A stored property value.
pub(crate) trait PropValue: Any + Debug {
    fn clone_box(&self) -> Box<dyn PropValue>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Any + Debug + Clone> PropValue for T {
    fn clone_box(&self) -> Box<dyn PropValue> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `MapPropertyHolder`: the properties set on a graph element, in insertion order.
#[derive(Debug, Default)]
pub(crate) struct Props {
    entries: Vec<(Key, Box<dyn PropValue>)>,
}

impl Clone for Props {
    fn clone(&self) -> Self {
        Props {
            entries: self
                .entries
                .iter()
                .map(|(k, v)| (*k, (**v).clone_box()))
                .collect(),
        }
    }
}

impl Props {
    fn find(&self, key: Key) -> Option<usize> {
        self.entries.iter().position(|(k, _)| *k == key)
    }

    /// `getProperty`: the stored value, or the default.
    pub fn get<P: Prop>(&self) -> P::T {
        self.get_ref::<P>().cloned().unwrap_or_else(P::default)
    }

    /// The stored value, if any.
    pub fn get_ref<P: Prop>(&self) -> Option<&P::T> {
        self.find(P::KEY).map(|i| {
            self.entries[i]
                .1
                .as_any()
                .downcast_ref::<P::T>()
                .expect("property type")
        })
    }

    /// The stored value, inserting the default first if absent. Note that in
    /// Java, mutating a default returned by `getProperty` does not store it.
    pub fn get_mut<P: Prop>(&mut self) -> &mut P::T {
        let i = match self.find(P::KEY) {
            Some(i) => i,
            None => {
                self.entries.push((P::KEY, Box::new(P::default())));
                self.entries.len() - 1
            }
        };
        self.entries[i]
            .1
            .as_any_mut()
            .downcast_mut::<P::T>()
            .expect("property type")
    }

    /// `setProperty`.
    pub fn set<P: Prop>(&mut self, value: P::T) {
        self.set_boxed(P::KEY, Box::new(value));
    }

    /// Stores a type-erased value.
    pub fn set_boxed(&mut self, key: Key, value: Box<dyn PropValue>) {
        match self.find(key) {
            Some(i) => self.entries[i].1 = value,
            None => self.entries.push((key, value)),
        }
    }

    /// `hasProperty`.
    pub fn has<P: Prop>(&self) -> bool {
        self.find(P::KEY).is_some()
    }

    /// `setProperty(p, null)`: removes the property, returning its value.
    pub fn remove<P: Prop>(&mut self) -> Option<P::T> {
        let i = self.find(P::KEY)?;
        let v = self.entries[i].1.as_any().downcast_ref::<P::T>().cloned();
        self.entries.remove(i);
        v
    }

    /// `copyProperties`: copies every property of `other` into `self`.
    pub fn copy_from(&mut self, other: &Props) {
        for (k, v) in &other.entries {
            self.set_boxed(*k, (**v).clone_box());
        }
    }

    /// The stored keys and values.
    #[cfg(test)]
    pub fn entries(&self) -> impl Iterator<Item = (Key, &dyn PropValue)> {
        self.entries.iter().map(|(k, v)| (*k, v.as_ref()))
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `IndividualSpacings` (`org.eclipse.elk.spacing.individual`): spacing values a node sets
/// for itself, which `getIndividualOrInherited` reads before the graph's. Parsed from ELK's
/// `key:value;,;key:value` string form.
#[derive(Clone, Debug, Default)]
pub(crate) struct IndividualSpacings(pub Props);

#[cfg(test)]
impl super::state::JsonValue for IndividualSpacings {
    fn from_json(_: &crate::elk::json::Json, _: &super::state::LoadCx) -> Result<Self, String> {
        Err("individual spacings are not read from the step oracle".into())
    }
    fn to_json(&self, _: &super::state::DumpCx) -> crate::elk::json::Json {
        crate::elk::json::Json::Null
    }
}

/// Where an LGraph element comes from (`InternalProperties.ORIGIN`). The step
/// oracle has some origins that the port never sets.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    ElkNode(u32),
    ElkPort(u32),
    ElkEdge(u32),
    ElkLabel(u32),
    Node(NodeId),
    Port(PortId),
    Edge(EdgeId),
    Label(LabelId),
    Graph(GraphId),
    Layer(LayerId),
}

/// Declares properties: `Name: Type = default, "java.id";`.
///
/// Every value type needs [`state::JsonValue`](super::state::JsonValue) for
/// the step oracle tests.
macro_rules! properties {
    ($($(#[$m:meta])* $name:ident: $ty:ty = $default:expr, $id:literal;)*) => {
        $(
            $(#[$m])*
            #[derive(Clone, Copy, Debug)]
            pub(crate) struct $name;
            impl $crate::elk::layered::props::Prop for $name {
                type T = $ty;
                const KEY: $crate::elk::layered::props::Key = $crate::elk::layered::props::Key(&$crate::elk::layered::props::KeyInfo {
                    id: $id,
                    #[cfg(test)]
                    from_json: |j, cx| {
                        <$ty as $crate::elk::layered::state::JsonValue>::from_json(j, cx)
                            .map(|v| Box::new(v) as Box<dyn $crate::elk::layered::props::PropValue>)
                    },
                    #[cfg(test)]
                    to_json: |v, cx| {
                        <$ty as $crate::elk::layered::state::JsonValue>::to_json(
                            v.as_any().downcast_ref::<$ty>().expect("property type"), cx)
                    },
                });
                #[allow(clippy::default_trait_access)]
                fn default() -> $ty { $default }
            }
        )*
        /// The keys declared in this block, for the step oracle.
        #[cfg(test)]
        pub(crate) const KEYS: &[$crate::elk::layered::props::Key] = &[
            $(<$name as $crate::elk::layered::props::Prop>::KEY),*
        ];
    };
}
pub(crate) use properties;

/// The id-to-key table of every declared property block (step oracle).
#[cfg(test)]
pub(crate) fn key_by_id(id: &str) -> Option<Key> {
    keys::KEYS
        .iter()
        .chain(super::extra_keys().iter().flat_map(|ks| ks.iter()))
        .copied()
        .find(|k| k.0.id == id)
}

pub(crate) use keys::*;

/// The properties of `InternalProperties`, `LayeredOptions` and `CoreOptions`.
// The step oracle reads every key by its id, the port only some of them.
#[allow(dead_code)]
pub(crate) mod keys {
    use super::*;
    include!("props_list.rs");
}
