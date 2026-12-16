//! A fast hasher for block positions.
//!
//! The standard library's `SipHash` resists hash-flooding by untrusted keys. Block positions come
//! from the caller's own program, so a multiply-rotate hash (the rustc-hash/FxHash scheme)
//! is enough, and several times cheaper per lookup.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// The rustc-hash multiplier (an odd constant with well-mixed bits).
const MULTIPLIER: u64 = 0xf135_7aea_2e62_a9c5;

/// Multiply-rotate hasher for small integer keys such as `IVec3`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub` here would trip the denied `unreachable_pub`"
)]
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct PositionHasher {
    state: u64,
}

impl PositionHasher {
    #[inline]
    const fn add(&mut self, word: u64) {
        self.state = self.state.wrapping_add(word).wrapping_mul(MULTIPLIER);
    }
}

impl Hasher for PositionHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.add(u64::from(byte));
        }
    }

    #[inline]
    fn write_i32(&mut self, value: i32) {
        self.add(u64::from(u32::from_ne_bytes(value.to_ne_bytes())));
    }

    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.add(u64::from(value));
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.add(u64::try_from(value).unwrap_or(u64::MAX));
    }

    #[inline]
    fn finish(&self) -> u64 {
        // The multiply leaves the best-mixed bits at the top; hashbrown takes bucket bits from
        // the bottom, so bring them down.
        self.state.rotate_left(26)
    }
}

/// A `HashMap` keyed by positions, hashed with [`PositionHasher`].
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub` here would trip the denied `unreachable_pub`"
)]
pub(crate) type PositionMap<V> = HashMap<glam::IVec3, V, BuildHasherDefault<PositionHasher>>;

/// A `HashSet` of positions, hashed with [`PositionHasher`].
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub` here would trip the denied `unreachable_pub`"
)]
pub(crate) type PositionSet = HashSet<glam::IVec3, BuildHasherDefault<PositionHasher>>;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    #[test]
    fn neighboring_positions_spread_over_buckets() {
        // Low bits pick the bucket: a 16³ cube should land in many distinct low-12-bit values.
        let mut seen = std::collections::HashSet::new();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let mut hasher = PositionHasher::default();
                    std::hash::Hash::hash(&IVec3::new(x, y, z), &mut hasher);
                    seen.insert(hasher.finish() & 0xfff);
                }
            }
        }
        assert!(seen.len() > 2400, "only {} distinct buckets", seen.len());
    }
}
