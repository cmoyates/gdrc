//! The [`Transform`] type and related functions (port of `gdpc.transform`).

use std::fmt;
use std::ops::{Mul, Not};

use glam::{BVec3, IVec3};

use crate::error::{OverflowError, TryArith};
use crate::vector_tools::{
    Box, Rotation, flip_rotation_3d, flip_to_scale_3d, rotate_3d, rotate_size_3d,
};

/// A transformation of space.
///
/// When applied to a vector, `flip` is applied first, `rotation` second and `translation` third.
///
/// Only the four quarter-turn rotations in the XZ-plane exist (see [`Rotation`]).
///
/// Operators, each returning a `Result` (the translation can overflow): `a * b` composes (gdpc:
/// `a @ b`), `t * vec` applies, and `!t` inverts (gdpc: `~t`). gdpc's `a @= b` is
/// [`push`](Self::push), which can fail, so there is no `*=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transform {
    translation: IVec3,
    rotation: Rotation,
    flip: BVec3,
}

impl Default for Transform {
    /// The identity transform.
    fn default() -> Self {
        Self::new(IVec3::ZERO, Rotation::Zero, BVec3::FALSE)
    }
}

impl From<IVec3> for Transform {
    /// Interprets a vector as a translation (gdpc: `toTransform`/`TransformLike`).
    fn from(translation: IVec3) -> Self {
        Self::new(translation, Rotation::Zero, BVec3::FALSE)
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
    #[must_use]
    pub const fn new(translation: IVec3, rotation: Rotation, flip: BVec3) -> Self {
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
    pub const fn rotation(&self) -> Rotation {
        self.rotation
    }

    /// Sets the rotation component.
    pub const fn set_rotation(&mut self, rotation: Rotation) {
        self.rotation = rotation;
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
    /// Overflow if the result overflows.
    pub fn apply(&self, vec: IVec3) -> Result<IVec3, OverflowError> {
        let rotated = rotate_3d(vec.try_mul(flip_to_scale_3d(self.flip))?, self.rotation)?;
        rotated.try_add(self.translation)
    }

    /// Applies the inverse of this transform to `vec`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn inv_apply(&self, vec: IVec3) -> Result<IVec3, OverflowError> {
        let rotated = rotate_3d(vec.try_sub(self.translation)?, self.rotation.inverse())?;
        rotated.try_mul(flip_to_scale_3d(self.flip))
    }

    /// Returns a transform that applies `self` after `other`.
    ///
    /// # Errors
    ///
    /// See [`apply`](Self::apply).
    pub fn compose(&self, other: &Self) -> Result<Self, OverflowError> {
        Ok(Self::new(
            self.apply(other.translation)?,
            self.rotation
                .then(flip_rotation_3d(other.rotation, self.flip)),
            self.flip ^ other.flip,
        ))
    }

    /// Returns a transform that applies the inverse of `self` after `other`.
    ///
    /// # Errors
    ///
    /// See [`inv_apply`](Self::inv_apply).
    pub fn inv_compose(&self, other: &Self) -> Result<Self, OverflowError> {
        Ok(Self::new(
            self.inv_apply(other.translation)?,
            flip_rotation_3d(other.rotation.minus(self.rotation), self.flip),
            self.flip ^ other.flip,
        ))
    }

    /// Returns a transform that applies `self` after the inverse of `other`.
    ///
    /// # Errors
    ///
    /// Overflow if the translation overflows.
    pub fn compose_inv(&self, other: &Self) -> Result<Self, OverflowError> {
        let flip = self.flip ^ other.flip;
        let rotation = self.rotation.minus(flip_rotation_3d(other.rotation, flip));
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
    pub fn push(&mut self, other: &Self) -> Result<(), OverflowError> {
        let rotated = rotate_3d(
            other.translation.try_mul(flip_to_scale_3d(self.flip))?,
            self.rotation,
        )?;
        self.translation = self.translation.try_add(rotated)?;
        self.rotation = self
            .rotation
            .then(flip_rotation_3d(other.rotation, self.flip));
        self.flip ^= other.flip;
        Ok(())
    }

    /// Removes the effect of `other` from this transform: the inverse of [`push`](Self::push).
    ///
    /// # Errors
    ///
    /// Overflow if the translation overflows; `self` is then unchanged.
    pub fn pop(&mut self, other: &Self) -> Result<(), OverflowError> {
        let flip = self.flip ^ other.flip;
        let rotation = self.rotation.minus(flip_rotation_3d(other.rotation, flip));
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
    pub fn inverted(&self) -> Result<Self, OverflowError> {
        let rotation = flip_rotation_3d(self.rotation.inverse(), self.flip);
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
    pub fn invert(&mut self) -> Result<(), OverflowError> {
        *self = self.inverted()?;
        Ok(())
    }
}

impl Mul<Self> for Transform {
    type Output = Result<Self, OverflowError>;

    /// Composition (gdpc: `self @ other`).
    fn mul(self, other: Self) -> Self::Output {
        self.compose(&other)
    }
}

impl Mul<IVec3> for Transform {
    type Output = Result<IVec3, OverflowError>;

    /// Application (gdpc: `self * vec`).
    fn mul(self, vec: IVec3) -> Self::Output {
        self.apply(vec)
    }
}

impl Not for Transform {
    type Output = Result<Self, OverflowError>;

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
pub fn rotated_box_transform(box_: Box, rotation: Rotation) -> Result<Transform, OverflowError> {
    let x = if matches!(rotation, Rotation::Quarter | Rotation::Half) {
        box_.size.x.try_sub(1)?
    } else {
        0
    };
    let z = if matches!(rotation, Rotation::Half | Rotation::ThreeQuarters) {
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
    rotation: Rotation,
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
    Ok(Transform::new(
        box_.offset.try_add(shift)?,
        Rotation::Zero,
        flip,
    ))
}
