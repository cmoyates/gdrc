//! Errors shared by every module.
//!
//! gdpc computes with Python integers, which never overflow. gdrc uses fixed-width integers, so
//! every integer operation is checked, and an overflow is returned as [`OverflowError`] instead of
//! wrapping or panicking.

use std::num::TryFromIntError;

use glam::{IVec2, IVec3};
use thiserror::Error;

/// An integer operation overflowed (a result that Python's unbounded integers would represent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Error)]
#[error("integer overflow")]
pub struct OverflowError;

impl From<TryFromIntError> for OverflowError {
    fn from(_: TryFromIntError) -> Self {
        Self
    }
}

/// Turns a failed `checked_*` operation or integer conversion into an [`OverflowError`].
pub(crate) trait OrOverflow<T> {
    /// Returns the value, or [`OverflowError`] if the operation overflowed.
    fn or_overflow(self) -> Result<T, OverflowError>;
}

impl<T> OrOverflow<T> for Option<T> {
    fn or_overflow(self) -> Result<T, OverflowError> {
        self.ok_or(OverflowError)
    }
}

impl<T> OrOverflow<T> for Result<T, TryFromIntError> {
    fn or_overflow(self) -> Result<T, OverflowError> {
        self.map_err(OverflowError::from)
    }
}

/// Checked arithmetic that reports overflow as [`OverflowError`].
pub(crate) trait TryArith: Sized {
    /// `self + other`.
    fn try_add(self, other: Self) -> Result<Self, OverflowError>;
    /// `self - other`.
    fn try_sub(self, other: Self) -> Result<Self, OverflowError>;
    /// `self * other`.
    fn try_mul(self, other: Self) -> Result<Self, OverflowError>;
    /// `-self`.
    fn try_neg(self) -> Result<Self, OverflowError>;
}

macro_rules! impl_try_arith_int {
    ($($int:ty),*) => {$(
        impl TryArith for $int {
            fn try_add(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_add(other).or_overflow()
            }
            fn try_sub(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_sub(other).or_overflow()
            }
            fn try_mul(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_mul(other).or_overflow()
            }
            fn try_neg(self) -> Result<Self, OverflowError> {
                self.checked_neg().or_overflow()
            }
        }
    )*};
}

impl_try_arith_int!(i32, i64, usize, u32, u64);

macro_rules! impl_try_arith_vec {
    ($($vec:ty),*) => {$(
        impl TryArith for $vec {
            fn try_add(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_add(other).or_overflow()
            }
            fn try_sub(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_sub(other).or_overflow()
            }
            fn try_mul(self, other: Self) -> Result<Self, OverflowError> {
                self.checked_mul(other).or_overflow()
            }
            fn try_neg(self) -> Result<Self, OverflowError> {
                Self::ZERO.checked_sub(self).or_overflow()
            }
        }
    )*};
}

impl_try_arith_vec!(IVec2, IVec3);
