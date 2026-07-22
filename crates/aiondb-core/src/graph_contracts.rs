//! Graph primitives shared across layer boundaries.
//!
//! These types sit in `aiondb-core` because both the storage API (traversal
//! scans) and the graph API (views, projections) need them, and the
//! workspace dependency contract keeps `aiondb-storage-api` below
//! `aiondb-graph-api`. `aiondb-graph-api` re-exports everything here, so
//! downstream crates keep importing through it.

/// Directed traversal side for neighbor lookups.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum GraphDirection {
    Outgoing,
    Incoming,
}

/// Per-neighbor weighted edge payload.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WeightedNeighbor {
    pub target: u32,
    pub weight: f64,
}

/// Cursor over neighbor payloads.
///
/// The cursor model is the baseline contract. Implementations may also expose
/// a fast-path slice when the underlying representation is contiguous.
pub trait NeighborCursor<T: Clone> {
    fn next_neighbor(&mut self) -> Option<T>;

    fn remaining_hint(&self) -> usize {
        0
    }

    fn slice_fast_path(&self) -> Option<&[T]> {
        None
    }
}

/// Cursor backed by an immutable slice.
#[derive(Clone, Debug)]
pub struct SliceCursor<'a, T: Clone> {
    slice: &'a [T],
    index: usize,
}

impl<'a, T: Clone> SliceCursor<'a, T> {
    #[must_use]
    pub fn new(slice: &'a [T]) -> Self {
        Self { slice, index: 0 }
    }
}

impl<T: Clone> NeighborCursor<T> for SliceCursor<'_, T> {
    fn next_neighbor(&mut self) -> Option<T> {
        let value = self.slice.get(self.index)?.clone();
        self.index = self.index.saturating_add(1);
        Some(value)
    }

    fn remaining_hint(&self) -> usize {
        self.slice.len().saturating_sub(self.index)
    }

    fn slice_fast_path(&self) -> Option<&[T]> {
        Some(&self.slice[self.index..])
    }
}

/// Cursor backed by owned values.
#[derive(Clone, Debug)]
pub struct OwnedCursor<T: Clone> {
    values: Vec<T>,
    index: usize,
}

impl<T: Clone> OwnedCursor<T> {
    #[must_use]
    pub fn new(values: Vec<T>) -> Self {
        Self { values, index: 0 }
    }
}

impl<T: Clone> NeighborCursor<T> for OwnedCursor<T> {
    fn next_neighbor(&mut self) -> Option<T> {
        let value = self.values.get(self.index)?.clone();
        self.index = self.index.saturating_add(1);
        Some(value)
    }

    fn remaining_hint(&self) -> usize {
        self.values.len().saturating_sub(self.index)
    }

    fn slice_fast_path(&self) -> Option<&[T]> {
        Some(&self.values[self.index..])
    }
}

/// Planner/runtime metadata about an available graph representation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GraphStats {
    pub node_count: Option<u64>,
    pub edge_count: u64,
    pub source_node_count: Option<u64>,
    pub target_node_count: Option<u64>,
    pub has_reverse_adjacency: bool,
    pub has_weighted_adjacency: bool,
    pub directed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;

    #[test]
    fn slice_cursor_exposes_remaining_slice() {
        let mut cursor = SliceCursor::new(&[1u32, 2, 3]);
        assert_eq!(cursor.slice_fast_path(), Some(&[1u32, 2, 3][..]));
        assert_eq!(cursor.next_neighbor(), Some(1));
        assert_eq!(cursor.slice_fast_path(), Some(&[2u32, 3][..]));
        assert_eq!(cursor.remaining_hint(), 2);
    }

    #[test]
    fn owned_cursor_advances() {
        let mut cursor = OwnedCursor::new(vec![Value::Int(1), Value::Int(2)]);
        assert_eq!(cursor.next_neighbor(), Some(Value::Int(1)));
        assert_eq!(cursor.next_neighbor(), Some(Value::Int(2)));
        assert_eq!(cursor.next_neighbor(), None);
        assert_eq!(cursor.remaining_hint(), 0);
    }
}
