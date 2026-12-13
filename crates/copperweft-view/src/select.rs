//! What is selected now.
//!
//! # An unordered set
//!
//! Remembering "the order things were selected in" allows operations that
//! give different results from the same picture (aligning to the last thing
//! selected, for example). In a CAD that causes accidents. The selection is
//! held as a set, and an operation that needs an order **must be given its
//! reference explicitly**.

use std::collections::BTreeSet;

use copperweft_edit::ObjectRef;

/// The selection set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    objects: BTreeSet<ObjectRef>,
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn contains(&self, object: ObjectRef) -> bool {
        self.objects.contains(&object)
    }

    pub fn iter(&self) -> impl Iterator<Item = ObjectRef> + '_ {
        self.objects.iter().copied()
    }

    /// Make this the only one. An ordinary click.
    pub fn set(&mut self, object: ObjectRef) {
        self.objects.clear();
        self.objects.insert(object);
    }

    /// Add. Shift + click.
    pub fn add(&mut self, object: ObjectRef) {
        self.objects.insert(object);
    }

    /// Remove it if it is in, add it if it is not. Ctrl + click.
    ///
    /// **A toggle, not a new selection.** People often "deselect just the one
    /// picked by mistake".
    pub fn toggle(&mut self, object: ObjectRef) {
        if !self.objects.remove(&object) {
            self.objects.insert(object);
        }
    }

    pub fn remove(&mut self, object: ObjectRef) {
        self.objects.remove(&object);
    }

    pub fn clear(&mut self) {
        self.objects.clear();
    }

    pub fn extend(&mut self, objects: impl IntoIterator<Item = ObjectRef>) {
        self.objects.extend(objects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Id, Track, Via};

    fn track(raw: u64) -> ObjectRef {
        ObjectRef::Track(Id::<Track>::from_raw(raw))
    }
    fn via(raw: u64) -> ObjectRef {
        ObjectRef::Via(Id::<Via>::from_raw(raw))
    }

    #[test]
    fn a_plain_click_replaces_the_selection() {
        let mut selection = Selection::new();
        selection.set(track(1));
        selection.set(track(2));
        assert_eq!(selection.len(), 1);
        assert!(selection.contains(track(2)));
    }

    #[test]
    fn adding_keeps_what_was_there() {
        let mut selection = Selection::new();
        selection.set(track(1));
        selection.add(via(1));
        assert_eq!(selection.len(), 2);
    }

    /// **A toggle.** If it replaced the selection, "deselect just one" would be impossible.
    #[test]
    fn toggling_removes_what_is_already_there() {
        let mut selection = Selection::new();
        selection.add(track(1));
        selection.add(track(2));
        selection.toggle(track(1));
        assert!(!selection.contains(track(1)));
        assert!(selection.contains(track(2)));
        selection.toggle(track(1));
        assert!(selection.contains(track(1)));
    }

    #[test]
    fn the_same_object_is_never_held_twice() {
        let mut selection = Selection::new();
        selection.add(track(1));
        selection.add(track(1));
        assert_eq!(selection.len(), 1);
    }

    /// Does not depend on the order of selection. The same set is the same value.
    #[test]
    fn the_order_of_selection_does_not_matter() {
        let mut one = Selection::new();
        one.add(track(1));
        one.add(via(2));
        let mut other = Selection::new();
        other.add(via(2));
        other.add(track(1));
        assert_eq!(one, other);
        assert_eq!(
            one.iter().collect::<Vec<_>>(),
            other.iter().collect::<Vec<_>>()
        );
    }
}
