//! Generic utilities (port of `gdpc.utils`).

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::io;
use std::path::Path;

/// Returns the sign of `x`: -1, 0 or 1.
pub fn sign<T: PartialOrd + Default + Copy>(x: T) -> i32 {
    let zero = T::default();
    if x > zero {
        1
    } else if x < zero {
        -1
    } else {
        0
    }
}

/// Returns the sign of `x`, except that `non_zero_sign(0) == 1`.
pub fn non_zero_sign<T: PartialOrd + Default + Copy>(x: T) -> i32 {
    if x >= T::default() { 1 } else { -1 }
}

/// Clamps `x` to the range [`minimum`, `maximum`].
///
/// Unlike [`Ord::clamp`], this does not panic when `minimum > maximum`: `minimum` wins, as in
/// gdpc.
pub fn clamp<T: PartialOrd>(x: T, minimum: T, maximum: T) -> T {
    let upper_bounded = if maximum < x { maximum } else { x };
    if minimum > upper_bounded {
        minimum
    } else {
        upper_bounded
    }
}

/// Like [`Iterator::all`], but always evaluates every element.
pub fn eager_all(iterable: impl IntoIterator<Item = bool>) -> bool {
    iterable.into_iter().fold(true, |all, value| all & value)
}

/// Like [`Iterator::any`], but always evaluates every element.
pub fn eager_any(iterable: impl IntoIterator<Item = bool>) -> bool {
    iterable.into_iter().fold(false, |any, value| any | value)
}

/// Calls `function`, retrying it up to `retries` times while it fails with an error for which
/// `is_retryable` returns true.
///
/// Before each retry, calls `on_retry(<last error>, <remaining retries>)`.
///
/// # Errors
///
/// Returns the last error when it is not retryable or the retries have run out.
pub fn with_retries<T, E>(
    mut function: impl FnMut() -> Result<T, E>,
    is_retryable: impl Fn(&E) -> bool,
    mut retries: u32,
    mut on_retry: impl FnMut(&E, u32),
) -> Result<T, E> {
    loop {
        match function() {
            Err(error) if retries > 0 && is_retryable(&error) => {
                on_retry(&error, retries);
                // Exact: `retries > 0` here.
                retries = retries.saturating_sub(1);
            }
            result => return result,
        }
    }
}

/// Map ordered from least to most recently looked-up key.
///
/// Unless `max_size` is 0, the map size is limited to `max_size` by evicting the least recently
/// looked-up key when full. Only [`get`](Self::get) and [`insert`](Self::insert) count as
/// look-ups; [`peek`](Self::peek) and [`contains_key`](Self::contains_key) do not.
#[derive(Debug, Clone)]
pub struct OrderedByLookupDict<K, V> {
    max_size: usize,
    entries: HashMap<K, (V, u64)>,
    order: BTreeMap<u64, K>,
    next_stamp: u64,
}

impl<K: Hash + Eq + Clone, V> OrderedByLookupDict<K, V> {
    /// Creates an empty map with the given maximum size (0 means unbounded).
    #[must_use]
    pub fn new(max_size: usize) -> Self {
        Self {
            max_size,
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_stamp: 0,
        }
    }

    /// The maximum size (0 means unbounded).
    #[must_use]
    pub const fn max_size(&self) -> usize {
        self.max_size
    }

    /// Sets the maximum size, evicting the least recently looked-up keys if needed.
    pub fn set_max_size(&mut self, max_size: usize) {
        self.max_size = max_size;
        self.evict_to_max_size();
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `key` is present. Does not count as a look-up.
    pub fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Returns the value for `key` without counting as a look-up.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|(value, _)| value)
    }

    /// Returns the value for `key` and marks it as most recently looked up.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let stamp = self.take_stamp();
        let (value, old_stamp) = self.entries.get_mut(key)?;
        self.order.remove(old_stamp);
        *old_stamp = stamp;
        self.order.insert(stamp, key.clone());
        Some(value)
    }

    /// Inserts or replaces the value for `key`, marks it as most recently looked up, and evicts
    /// the least recently looked-up key if the map is over its maximum size.
    pub fn insert(&mut self, key: K, value: V) {
        let stamp = self.take_stamp();
        if let Some((_, old_stamp)) = self.entries.insert(key.clone(), (value, stamp)) {
            self.order.remove(&old_stamp);
        }
        self.order.insert(stamp, key);
        self.evict_to_max_size();
    }

    /// Removes all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    /// Iterates over the entries from least to most recently looked up.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.order
            .values()
            .filter_map(|key| self.entries.get(key).map(|(value, _)| (key, value)))
    }

    /// Iterates over the keys from least to most recently looked up.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.order.values()
    }

    const fn take_stamp(&mut self) -> u64 {
        let stamp = self.next_stamp;
        // A u64 counter incremented once per look-up does not saturate in practice.
        self.next_stamp = self.next_stamp.saturating_add(1);
        stamp
    }

    fn evict_to_max_size(&mut self) {
        if self.max_size == 0 {
            return;
        }
        while self.entries.len() > self.max_size {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

/// Reads the file at `file_path` and returns its bytes.
///
/// # Errors
///
/// Returns any I/O error from opening or reading the file.
pub fn read_file_bytes(file_path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    std::fs::read(file_path)
}

/// Rotates `sequence` by `n` positions, with Python slice semantics: `sequence[n:] +
/// sequence[:n]`.
///
/// Like gdpc, `n` does not wrap around: if `|n| >= len`, the sequence is unchanged.
pub fn rotate_sequence<T>(sequence: &[T], n: isize) -> impl Iterator<Item = &T> {
    let split = python_slice_index(n, sequence.len());
    let (head, tail) = sequence.split_at_checked(split).unwrap_or((sequence, &[]));
    tail.iter().chain(head)
}

/// Resolves a Python slice bound against a sequence of length `len`.
fn python_slice_index(index: isize, len: usize) -> usize {
    if index >= 0 {
        index.unsigned_abs().min(len)
    } else {
        len.saturating_sub(index.unsigned_abs())
    }
}
