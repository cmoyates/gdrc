//! The [`Transform`] type and related functions (port of `gdpc.transform`).

use std::fmt;
use std::ops::{Mul, MulAssign, Not};

use glam::{BVec3, IVec3};

use crate::vector_tools::{
    Box, flip_rotation_3d, flip_to_scale_3d, python_mod, rotate_3d, rotate_size_3d,
};

/// A transformation of space.
///
/// When applied to a vector, `flip` is applied first, `rotation` second and `translation` third.
///
/// Only the four 90-degree rotations in the XZ-plane are supported, so `rotation` should be 0, 1,
/// 2 or 3. A rotation of 1 rotates (1,0,0) to (0,0,1), which is clockwise in Minecraft's
/// coordinate system.
///
/// Operators: `a * b` composes (gdpc: `a @ b`), `t * vec` applies, `a *= b` pushes
/// (gdpc: `a @= b`), and `!t` inverts (gdpc: `~t`).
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
    /// reduces it modulo 4); applying a transform with a rotation outside `0..=3` panics.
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
        self.rotation = python_mod(rotation, 4);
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
    /// # Panics
    ///
    /// Panics if the rotation is outside `0..=3`.
    #[must_use]
    pub fn apply(&self, vec: IVec3) -> IVec3 {
        rotate_3d(vec * flip_to_scale_3d(self.flip), self.rotation) + self.translation
    }

    /// Applies the inverse of this transform to `vec`.
    ///
    /// # Panics
    ///
    /// Panics if the rotation is outside `-4..=3`.
    #[must_use]
    pub fn inv_apply(&self, vec: IVec3) -> IVec3 {
        rotate_3d(vec - self.translation, python_mod(-self.rotation + 4, 4))
            * flip_to_scale_3d(self.flip)
    }

    /// Returns a transform that applies `self` after `other`.
    ///
    /// # Panics
    ///
    /// Panics if the rotation of `self` is outside `0..=3`.
    #[must_use]
    pub fn compose(&self, other: &Self) -> Self {
        Self::new(
            self.apply(other.translation),
            python_mod(
                self.rotation + flip_rotation_3d(other.rotation, self.flip),
                4,
            ),
            self.flip ^ other.flip,
        )
    }

    /// Returns a transform that applies the inverse of `self` after `other`.
    ///
    /// # Panics
    ///
    /// Panics if the rotation of `self` is outside `-4..=3`.
    #[must_use]
    pub fn inv_compose(&self, other: &Self) -> Self {
        Self::new(
            self.inv_apply(other.translation),
            flip_rotation_3d(python_mod(other.rotation - self.rotation + 4, 4), self.flip),
            self.flip ^ other.flip,
        )
    }

    /// Returns a transform that applies `self` after the inverse of `other`.
    #[must_use]
    pub fn compose_inv(&self, other: &Self) -> Self {
        let flip = self.flip ^ other.flip;
        let rotation = python_mod(
            self.rotation - flip_rotation_3d(other.rotation, flip) + 4,
            4,
        );
        Self::new(
            self.translation - rotate_3d(other.translation * flip_to_scale_3d(flip), rotation),
            rotation,
            flip,
        )
    }

    /// Adds the effect of `other` to this transform (gdpc: `self @= other`).
    ///
    /// # Panics
    ///
    /// Panics if the rotation of `self` is outside `0..=3`.
    pub fn push(&mut self, other: &Self) {
        self.translation += rotate_3d(
            other.translation * flip_to_scale_3d(self.flip),
            self.rotation,
        );
        self.rotation = python_mod(
            self.rotation + flip_rotation_3d(other.rotation, self.flip),
            4,
        );
        self.flip ^= other.flip;
    }

    /// Removes the effect of `other` from this transform: the inverse of [`push`](Self::push).
    pub fn pop(&mut self, other: &Self) {
        self.flip ^= other.flip;
        self.rotation = python_mod(
            self.rotation - flip_rotation_3d(other.rotation, self.flip) + 4,
            4,
        );
        self.translation -= rotate_3d(
            other.translation * flip_to_scale_3d(self.flip),
            self.rotation,
        );
    }

    /// Returns the inverse of this transform.
    #[must_use]
    pub fn inverted(&self) -> Self {
        let rotation = flip_rotation_3d(python_mod(-self.rotation + 4, 4), self.flip);
        Self::new(
            -rotate_3d(self.translation * flip_to_scale_3d(self.flip), rotation),
            rotation,
            self.flip,
        )
    }

    /// Inverts this transform.
    pub fn invert(&mut self) {
        *self = self.inverted();
    }
}

impl Mul<Self> for Transform {
    type Output = Self;

    /// Composition (gdpc: `self @ other`).
    fn mul(self, other: Self) -> Self {
        self.compose(&other)
    }
}

impl Mul<IVec3> for Transform {
    type Output = IVec3;

    /// Application (gdpc: `self * vec`).
    fn mul(self, vec: IVec3) -> IVec3 {
        self.apply(vec)
    }
}

impl MulAssign<Self> for Transform {
    /// Push (gdpc: `self @= other`).
    fn mul_assign(&mut self, other: Self) {
        self.push(&other);
    }
}

impl Not for Transform {
    type Output = Self;

    /// Inversion (gdpc: `~self`).
    fn not(self) -> Self {
        self.inverted()
    }
}

/// Converts a transform-like value (a [`Transform`] or a translation vector) to a transform.
pub fn to_transform(transform_like: impl Into<Transform>) -> Transform {
    transform_like.into()
}

/// Returns a transform that maps the box `((0,0,0), size)` to `box_` under `rotation`, where
/// `size == rotate_size_3d(box_.size, rotation)`.
#[must_use]
pub fn rotated_box_transform(box_: Box, rotation: i32) -> Transform {
    let x = if rotation == 1 || rotation == 2 {
        box_.size.x - 1
    } else {
        0
    };
    let z = if rotation == 2 || rotation == 3 {
        box_.size.z - 1
    } else {
        0
    };
    Transform::new(box_.offset + IVec3::new(x, 0, z), rotation, BVec3::FALSE)
}

/// Returns `(transform, size)` such that `transform` maps the box `((0,0,0), size)` to `box_`
/// under `rotation`.
#[must_use]
pub fn rotated_box_transform_and_size(box_: Box, rotation: i32) -> (Transform, IVec3) {
    (
        rotated_box_transform(box_, rotation),
        rotate_size_3d(box_.size, rotation),
    )
}

/// Returns a transform that maps the box `((0,0,0), box_.size)` to `box_` under `flip`.
#[must_use]
pub fn flipped_box_transform(box_: Box, flip: BVec3) -> Transform {
    Transform::new(box_.offset + (box_.size - 1) * IVec3::from(flip), 0, flip)
}
