//! Typed IDs, and a store that is indexed by them.
//!
//! # Why not a generational index
//!
//! CAD models often use a generational index, but this project's model is
//! **persisted to text files and diffed with git** (DESIGN.md, "Project format").
//! A generational index is reassigned on every load, so an object that has not
//! changed would show up in the diff.
//!
//! So **the ID is a u64 that increases monotonically within the project, and it is
//! persisted as it is**. An ID that has been handed out is never reused, so a reference
//! to a deleted ID is detected as "not found".
//!
//! # The iteration order is deterministic
//!
//! [`Store`] uses a [`BTreeMap`]. With a hash map the iteration order changes from run
//! to run, the Gerber output order and the router's search order become
//! non-deterministic, and regression tests in CI stop working.

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;
use std::collections::BTreeMap;
use std::collections::btree_map;

use serde::de::Deserializer;
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

/// An identifier that refers to a `T`.
///
/// It uses `PhantomData<fn() -> T>`, so `Id<T>` is `Copy` / `Send` / `Sync`
/// whatever the properties of `T`.
pub struct Id<T> {
    raw: u64,
    _marker: PhantomData<fn() -> T>,
}

// Because of the PhantomData, the derive macro would require a `T: Serialize` bound.
// An ID is just a u64, so it is read and written as a plain number.
impl<T> Serialize for Id<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.raw)
    }
}

impl<'de, T> Deserialize<'de> for Id<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(Id::from_raw)
    }
}

impl<T> Id<T> {
    /// Builds an ID from a raw value. For loading persisted files.
    pub const fn from_raw(raw: u64) -> Self {
        Self {
            raw,
            _marker: PhantomData,
        }
    }

    pub const fn raw(self) -> u64 {
        self.raw
    }
}

impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Id<T> {}

impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}
impl<T> Eq for Id<T> {}

impl<T> PartialOrd for Id<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for Id<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.raw.cmp(&other.raw)
    }
}

impl<T> Hash for Id<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl<T> fmt::Debug for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Printing the full type name is hard to read, so shorten it
        let type_name = core::any::type_name::<T>();
        let short = type_name.rsplit("::").next().unwrap_or(type_name);
        write!(f, "{short}#{}", self.raw)
    }
}

impl<T> fmt::Display for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.raw)
    }
}

/// A store indexed by `Id<T>`. Iteration is in ascending ID order and deterministic.
#[derive(Serialize, Deserialize)]
#[serde(bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>"))]
pub struct Store<T> {
    items: BTreeMap<Id<T>, T>,
    /// The next ID to hand out. Removing an item does not give its ID back.
    next: u64,
}

impl<T> Store<T> {
    pub fn new() -> Self {
        Self {
            items: BTreeMap::new(),
            next: 1, // 0 is left free so that it can stand for "unassigned"
        }
    }

    /// Adds a value and returns its new ID.
    pub fn insert(&mut self, value: T) -> Id<T> {
        let id = Id::from_raw(self.next);
        self.next += 1;
        self.items.insert(id, value);
        id
    }

    /// Adds a value under a given ID. Used when loading.
    ///
    /// If it overwrites an existing ID, the old value is returned.
    /// The allocation counter is advanced past the given ID.
    pub fn insert_with_id(&mut self, id: Id<T>, value: T) -> Option<T> {
        self.next = self.next.max(id.raw() + 1);
        self.items.insert(id, value)
    }

    /// The next ID to hand out. **Needed to save and restore the store.**
    pub const fn next_raw(&self) -> u64 {
        self.next
    }

    /// Rebuilds a store from what was saved.
    ///
    /// # Why the allocation counter is restored too
    ///
    /// Putting the items back with [`Self::insert_with_id`] alone
    /// **flattens the counter to max(id) + 1**. If the board was saved after a
    /// deletion, the original counter was larger than that, so the reloaded board
    /// hands out next "an ID that was already used". Undo puts a deleted object back
    /// under its original ID, and there it **collides with the newly added one**.
    ///
    /// If `next` is smaller than the contents, it is raised to max(id) + 1.
    /// With a corrupt file, a counter that jumps is better than IDs that collide.
    pub fn restore(items: impl IntoIterator<Item = (Id<T>, T)>, next: u64) -> Self {
        let items: BTreeMap<Id<T>, T> = items.into_iter().collect();
        let least = items.keys().last().map_or(1, |id| id.raw() + 1);
        Self {
            next: next.max(least),
            items,
        }
    }

    pub fn get(&self, id: Id<T>) -> Option<&T> {
        self.items.get(&id)
    }

    pub fn get_mut(&mut self, id: Id<T>) -> Option<&mut T> {
        self.items.get_mut(&id)
    }

    pub fn remove(&mut self, id: Id<T>) -> Option<T> {
        self.items.remove(&id)
    }

    pub fn contains(&self, id: Id<T>) -> bool {
        self.items.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Iterates in ascending ID order.
    pub fn iter(&self) -> btree_map::Iter<'_, Id<T>, T> {
        self.items.iter()
    }

    pub fn iter_mut(&mut self) -> btree_map::IterMut<'_, Id<T>, T> {
        self.items.iter_mut()
    }

    pub fn values(&self) -> btree_map::Values<'_, Id<T>, T> {
        self.items.values()
    }

    pub fn values_mut(&mut self) -> btree_map::ValuesMut<'_, Id<T>, T> {
        self.items.values_mut()
    }

    pub fn ids(&self) -> impl Iterator<Item = Id<T>> + '_ {
        self.items.keys().copied()
    }

    /// Keeps only the elements that satisfy the condition.
    pub fn retain(&mut self, mut keep: impl FnMut(Id<T>, &T) -> bool) {
        self.items.retain(|&id, value| keep(id, value));
    }
}

impl<T> Default for Store<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: fmt::Debug> fmt::Debug for Store<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.items.iter()).finish()
    }
}

impl<T: Clone> Clone for Store<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            next: self.next,
        }
    }
}

impl<T: PartialEq> PartialEq for Store<T> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl<'a, T> IntoIterator for &'a Store<T> {
    type Item = (&'a Id<T>, &'a T);
    type IntoIter = btree_map::Iter<'a, Id<T>, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T> FromIterator<T> for Store<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut store = Store::new();
        for value in iter {
            store.insert(value);
        }
        store
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Widget(String);

    fn widget(name: &str) -> Widget {
        Widget(name.to_owned())
    }

    #[test]
    fn ids_start_at_one_and_increase() {
        let mut store = Store::new();
        let a = store.insert(widget("a"));
        let b = store.insert(widget("b"));
        assert_eq!(a.raw(), 1, "0 is left free for unassigned");
        assert_eq!(b.raw(), 2);
        assert_ne!(a, b);
    }

    #[test]
    fn removed_ids_are_never_reused() {
        let mut store = Store::new();
        let a = store.insert(widget("a"));
        store.remove(a);
        let b = store.insert(widget("b"));
        assert_ne!(
            a, b,
            "reusing a deleted ID would make an old reference point at something else"
        );
        assert!(!store.contains(a));
        assert_eq!(store.get(a), None, "a deleted ID cannot be looked up");
    }

    #[test]
    fn iteration_is_ordered_by_id() {
        let mut store = Store::new();
        for name in ["a", "b", "c", "d"] {
            store.insert(widget(name));
        }
        // The order is kept even after removing one from the middle
        store.remove(Id::from_raw(2));
        let seen: Vec<_> = store.values().map(|w| w.0.as_str()).collect();
        assert_eq!(seen, ["a", "c", "d"]);
        let ids: Vec<_> = store.ids().map(Id::raw).collect();
        assert_eq!(ids, [1, 3, 4]);
    }

    #[test]
    fn insert_with_id_advances_the_counter() {
        let mut store = Store::new();
        store.insert_with_id(Id::from_raw(100), widget("loaded"));
        let next = store.insert(widget("new"));
        assert_eq!(next.raw(), 101, "allocation continues after the loaded ID");
    }

    #[test]
    fn insert_with_id_overwrites_and_returns_old() {
        let mut store = Store::new();
        let id = Id::from_raw(7);
        assert_eq!(store.insert_with_id(id, widget("first")), None);
        assert_eq!(
            store.insert_with_id(id, widget("second")),
            Some(widget("first"))
        );
        assert_eq!(store.get(id), Some(&widget("second")));
    }

    #[test]
    fn ids_are_typed_and_copy() {
        // Shows through the types that Ids of different types do not mix (rejected at compile time)
        let id: Id<Widget> = Id::from_raw(1);
        let copied = id;
        assert_eq!(id, copied, "it is Copy");
    }

    #[test]
    fn debug_output_is_readable() {
        let id: Id<Widget> = Id::from_raw(42);
        assert_eq!(format!("{id:?}"), "Widget#42");
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn retain_keeps_matching_entries() {
        let mut store = Store::new();
        for name in ["keep", "drop", "keep"] {
            store.insert(widget(name));
        }
        store.retain(|_, w| w.0 == "keep");
        assert_eq!(store.len(), 2);
        assert!(store.values().all(|w| w.0 == "keep"));
    }

    #[test]
    fn round_trips_through_json_preserving_ids() {
        let mut store = Store::new();
        store.insert(widget("a"));
        let b = store.insert(widget("b"));
        store.remove(Id::from_raw(1));

        let json = serde_json::to_string(&store).expect("serialize");
        let back: Store<Widget> = serde_json::from_str(&json).expect("deserialize");

        assert_eq!(back.len(), 1);
        assert_eq!(back.get(b), Some(&widget("b")), "the ID is kept");
        assert_eq!(back, store);
    }

    #[test]
    fn json_keeps_the_counter_so_reload_does_not_collide() {
        let mut store = Store::new();
        let a = store.insert(widget("a"));
        store.remove(a);

        let json = serde_json::to_string(&store).expect("serialize");
        let mut back: Store<Widget> = serde_json::from_str(&json).expect("deserialize");
        let fresh = back.insert(widget("fresh"));

        assert_ne!(fresh, a, "a deleted ID is not reused after loading either");
    }
}
