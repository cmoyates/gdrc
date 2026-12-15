//! The [`Transform`] type and related functions (port of `gdpc.transform`).

use std::fmt;
use std::ops::{Mul, Not};

use glam::{BVec3, IVec3};

use crate::error::{OverflowError, TryArith};
use crate::vector_tools::{
    Box, VectorToolsError, flip_rotation_3d, flip_to_scale_3d, mod_4, rotate_3d, rotate_size_3d,
};

/// A transformation of space.
///
/// When applied to a vector, `flip` is applied first, `rotation` second and `translation` third.
///
/// Only the four 90-degree rotations in the XZ-plane are supported, so `rotation` should be 0, 1,
/// 2 or 3. A rotation of 1 rotates (1,0,0) to (0,0,1), which is clockwise in Minecraft's
/// coordinate system.
///
/// Operators, each returning a `Result`: `a * b` composes (gdpc: `a @ b`), `t * vec` applies,
/// and `!t` inverts (gdpc: `~t`). gdpc's `a @= b` is [`push`](Self::push), which can fail, so
/// there is no `*=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transform {
    translation: IVec3,
    rotation: i32,
    flip: BVec3,
}

impl Default for Transform {
    /// The identity transform.
    fn default() -> Self {
        Self::new(IVec3::ZERO, 0, BVec3::FALSE)
    }
}

impl From<IVec3> for Transform {
    /// Interprets a vector as a translation (gdpc: `toTransform`/`TransformLike`).
    fn from(translation: IVec3) -> Self {
        Self::new(translation, 0, BVec3::FALSE)
    }
}

impl fmt::Display for Transform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (t, flip) = (self.translation, self.flip);
        let py_bool = |b: bool| if b { "True" } else { "False" };
        write!(
            f,
            "Transform(translation=({}, {}, {}), rotation={}, flip=({}, {}, {}))",
            t.x,
            t.y,
            t.z,
            self.rotation,
            py_bool(flip.x),
            py_bool(flip.y),
            py_bool(flip.z),
        )
    }
}

impl Transform {
    /// Creates a transform.
    ///
    /// Like gdpc, `rotation` is stored as given (only [`set_rotation`](Self::set_rotation)
    /// reduces it modulo 4); applying a transform with a rotation outside `0..=3` fails with
    /// [`VectorToolsError::InvalidRotation`].
    #[must_use]
    pub const fn new(translation: IVec3, rotation: i32, flip: BVec3) -> Self {
        Self {
            translation,
            rotation,
            flip,
        }
    }

    /// The translation component.
    #[must_use]
    pub const fn translation(&self) -> IVec3 {
        self.translation
    }

    /// Sets the translation component.
    pub const fn set_translation(&mut self, translation: IVec3) {
        self.translation = translation;
    }

    /// The rotation component.
    #[must_use]
    pub const fn rotation(&self) -> i32 {
        self.rotation
    }

    /// Sets the rotation component, modulo 4.
    pub const fn set_rotation(&mut self, rotation: i32) {
        self.rotation = rotation.rem_euclid(4);
    }

    /// The flip component.
    #[must_use]
    pub const fn flip(&self) -> BVec3 {
        self.flip
    }

    /// Sets the flip component.
    pub const fn set_flip(&mut self, flip: BVec3) {
        self.flip = flip;
    }

    /// Applies this transform to `vec`.
    ///
    /// # Errors
    ///
    /// [`VectorToolsError::InvalidRotation`] if the rotation is outside `0..=3`; overflow if the
    /// result overflows.
    pub fn apply(&self, vec: IVec3) -> Result<IVec3, VectorToolsError> {
        let rotated = rotate_3d(vec.try_mul(flip_to_scale_3d(self.flip))?, self.rotation)?;
        Ok(rotated.try_add(self.translation)?)
    }

    /// Applies the inverse of this transform to `vec`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn inv_apply(&self, vec: IVec3) -> Result<IVec3, VectorToolsError> {
        let rotated = rotate_3d(vec.try_sub(self.translation)?, mod_4_diff(4, self.rotation))?;
        Ok(rotated.try_mul(flip_to_scale_3d(self.flip))?)
    }

    /// Returns a transform that applies `self` after `other`.
    ///
    /// # Errors
    ///
    /// See [`apply`](Self::apply).
    pub fn compose(&self, other: &Self) -> Result<Self, VectorToolsError> {
        Ok(Self::new(
            self.apply(other.translation)?,
            mod_4_sum(self.rotation, flip_rotation_3d(other.rotation, self.flip)),
            self.flip ^ other.flip,
        ))
    }

    /// Returns a transform that applies the inverse of `self` after `other`.
    ///
    /// # Errors
    ///
    /// See [`inv_apply`](Self::inv_apply).
    pub fn inv_compose(&self, other: &Self) -> Result<Self, VectorToolsError> {
        Ok(Self::new(
            self.inv_apply(other.translation)?,
            flip_rotation_3d(mod_4_diff(other.rotation, self.rotation), self.flip),
            self.flip ^ other.flip,
        ))
    }

    /// Returns a transform that applies `self` after the inverse of `other`.
    ///
    /// # Errors
    ///
    /// Overflow if the translation overflows.
    pub fn compose_inv(&self, other: &Self) -> Result<Self, VectorToolsError> {
        let flip = self.flip ^ other.flip;
        let rotation = mod_4_diff(self.rotation, flip_rotation_3d(other.rotation, flip));
        let rotated = rotate_3d(other.translation.try_mul(flip_to_scale_3d(flip))?, rotation)?;
        Ok(Self::new(
            self.translation.try_sub(rotated)?,
            rotation,
            flip,
        ))
    }

    /// Adds the effect of `other` to this transform (gdpc: `self @= other`).
    ///
    /// # Errors
    ///
    /// See [`compose`](Self::compose); `self` is then unchanged.
    pub fn push(&mut self, other: &Self) -> Result<(), VectorToolsError> {
        let rotated = rotate_3d(
            other.translation.try_mul(flip_to_scale_3d(self.flip))?,
            self.rotation,
        )?;
        self.translation = self.translation.try_add(rotated)?;
        self.rotation = mod_4_sum(self.rotation, flip_rotation_3d(other.rotation, self.flip));
        self.flip ^= other.flip;
        Ok(())
    }

    /// Removes the effect of `other` from this transform: the inverse of [`push`](Self::push).
    ///
    /// # Errors
    ///
    /// Overflow if the translation overflows; `self` is then unchanged.
    pub fn pop(&mut self, other: &Self) -> Result<(), VectorToolsError> {
        let flip = self.flip ^ other.flip;
        let rotation = mod_4_diff(self.rotation, flip_rotation_3d(other.rotation, flip));
        let rotated = rotate_3d(other.translation.try_mul(flip_to_scale_3d(flip))?, rotation)?;
        self.translation = self.translation.try_sub(rotated)?;
        self.rotation = rotation;
        self.flip = flip;
        Ok(())
    }

    /// Returns the inverse of this transform.
    ///
    /// # Errors
    ///
    /// Overflow if the translation overflows.
    pub fn inverted(&self) -> Result<Self, VectorToolsError> {
        let rotation = flip_rotation_3d(mod_4_diff(4, self.rotation), self.flip);
        let rotated = rotate_3d(
            self.translation.try_mul(flip_to_scale_3d(self.flip))?,
            rotation,
        )?;
        Ok(Self::new(rotated.try_neg()?, rotation, self.flip))
    }

    /// Inverts this transform.
    ///
    /// # Errors
    ///
    /// See [`inverted`](Self::inverted); `self` is then unchanged.
    pub fn invert(&mut self) -> Result<(), VectorToolsError> {
        *self = self.inverted()?;
        Ok(())
    }
}

/// `(a + b) % 4` with Python's modulo. Exact: the sum of two `i32` always fits in an `i64`.
fn mod_4_sum(a: i32, b: i32) -> i32 {
    mod_4(i64::from(a).saturating_add(i64::from(b)))
}

/// `(a - b) % 4` (gdpc: `(a - b + 4) % 4`) with Python's modulo. Exact: the difference of two
/// `i32` always fits in an `i64`.
fn mod_4_diff(a: i32, b: i32) -> i32 {
    mod_4(i64::from(a).saturating_sub(i64::from(b)))
}

impl Mul<Self> for Transform {
    type Output = Result<Self, VectorToolsError>;

    /// Composition (gdpc: `self @ other`).
    fn mul(self, other: Self) -> Self::Output {
        self.compose(&other)
    }
}

impl Mul<IVec3> for Transform {
    type Output = Result<IVec3, VectorToolsError>;

    /// Application (gdpc: `self * vec`).
    fn mul(self, vec: IVec3) -> Self::Output {
        self.apply(vec)
    }
}

impl Not for Transform {
    type Output = Result<Self, VectorToolsError>;

    /// Inversion (gdpc: `~self`).
    fn not(self) -> Self::Output {
        self.inverted()
    }
}

/// Converts a transform-like value (a [`Transform`] or a translation vector) to a transform.
pub fn to_transform(transform_like: impl Into<Transform>) -> Transform {
    transform_like.into()
}

/// Returns a transform that maps the box `((0,0,0), size)` to `box_` under `rotation`, where
/// `size == rotate_size_3d(box_.size, rotation)`.
///
/// # Errors
///
/// Overflow if the translation overflows.
pub fn rotated_box_transform(box_: Box, rotation: i32) -> Result<Transform, OverflowError> {
    let x = if rotation == 1 || rotation == 2 {
        box_.size.x.try_sub(1)?
    } else {
        0
    };
    let z = if rotation == 2 || rotation == 3 {
        box_.size.z.try_sub(1)?
    } else {
        0
    };
    Ok(Transform::new(
        box_.offset.try_add(IVec3::new(x, 0, z))?,
        rotation,
        BVec3::FALSE,
    ))
}

/// Returns `(transform, size)` such that `transform` maps the box `((0,0,0), size)` to `box_`
/// under `rotation`.
///
/// # Errors
///
/// See [`rotated_box_transform`].
pub fn rotated_box_transform_and_size(
    box_: Box,
    rotation: i32,
) -> Result<(Transform, IVec3), OverflowError> {
    Ok((
        rotated_box_transform(box_, rotation)?,
        rotate_size_3d(box_.size, rotation),
    ))
}

/// Returns a transform that maps the box `((0,0,0), box_.size)` to `box_` under `flip`.
///
/// # Errors
///
/// Overflow if the translation overflows.
pub fn flipped_box_transform(box_: Box, flip: BVec3) -> Result<Transform, OverflowError> {
    let last = box_.size.try_sub(IVec3::ONE)?;
    let shift = IVec3::select(flip, last, IVec3::ZERO);
    Ok(Transform::new(box_.offset.try_add(shift)?, 0, flip))
}
