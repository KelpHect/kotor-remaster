use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Div, DivAssign, Index, IndexMut, Mul, MulAssign, Neg, Sub, SubAssign};

use crate::real::{acos, atan2, sin_cos};

macro_rules! vector {
    ($(#[$doc:meta])* $name:ident, $length:literal: $($field:ident $index:literal $axis:ident $neg_axis:ident),+) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Default, PartialEq)]
        #[repr(C)]
        pub struct $name {
            $(
                #[doc = concat!("Component ", stringify!($index), ".")]
                pub $field: f32,
            )+
        }

        impl $name {
            /// All zeros.
            pub const ZERO: Self = Self::splat(0.0);
            /// All ones.
            pub const ONE: Self = Self::splat(1.0);
            $(
                #[doc = concat!("Length 1 along `", stringify!($field), "`.")]
                pub const $axis: Self = { let mut v = Self::ZERO; v.$field = 1.0; v };
                #[doc = concat!("Length 1 against `", stringify!($field), "`.")]
                pub const $neg_axis: Self = { let mut v = Self::ZERO; v.$field = -1.0; v };
            )+

            /// From its components.
            pub const fn new($($field: f32),+) -> Self {
                Self { $($field),+ }
            }

            /// The same value in every component.
            pub const fn splat(value: f32) -> Self {
                Self { $($field: value),+ }
            }

            /// From an array.
            pub const fn from_array(a: [f32; $length]) -> Self {
                Self { $($field: a[$index]),+ }
            }

            /// As an array.
            pub const fn to_array(self) -> [f32; $length] {
                [$(self.$field),+]
            }

            /// The scalar product.
            pub fn dot(self, other: Self) -> f32 {
                let products = self * other;
                let mut sum = products.x;
                $(if $index > 0 { sum += products.$field; })+
                sum
            }

            /// The length.
            pub fn length(self) -> f32 {
                self.dot(self).sqrt()
            }

            /// The square of the length, which costs no root.
            pub fn length_squared(self) -> f32 {
                self.dot(self)
            }

            /// The distance between two points.
            pub fn distance(self, other: Self) -> f32 {
                (self - other).length()
            }

            /// The square of the distance between two points.
            pub fn distance_squared(self, other: Self) -> f32 {
                (self - other).length_squared()
            }

            /// The same direction with length 1. A vector without a length gives components that aren't numbers.
            pub fn normalize(self) -> Self {
                self * (1.0 / self.length())
            }

            /// The same direction with length 1, or `None` for a vector without a usable length.
            pub fn try_normalize(self) -> Option<Self> {
                let scale = 1.0 / self.length();
                (scale.is_finite() && scale > 0.0).then(|| self * scale)
            }

            /// The same direction with length 1, or zero for a vector without a usable length.
            pub fn normalize_or_zero(self) -> Self {
                self.try_normalize().unwrap_or(Self::ZERO)
            }

            /// The point at `t` on the way from here (0) to `end` (1).
            pub fn lerp(self, end: Self, t: f32) -> Self {
                self + (end - self) * t
            }

            /// The smaller of each pair of components.
            pub fn min(self, other: Self) -> Self {
                Self { $($field: self.$field.min(other.$field)),+ }
            }

            /// The larger of each pair of components.
            pub fn max(self, other: Self) -> Self {
                Self { $($field: self.$field.max(other.$field)),+ }
            }

            /// Every component kept between those of `low` and `high`.
            pub fn clamp(self, low: Self, high: Self) -> Self {
                self.max(low).min(high)
            }

            /// Every component without its sign.
            pub fn abs(self) -> Self {
                Self { $($field: self.$field.abs()),+ }
            }

            /// The smallest component.
            pub fn min_element(self) -> f32 {
                let mut least = self.x;
                $(least = least.min(self.$field);)+
                least
            }

            /// The largest component.
            pub fn max_element(self) -> f32 {
                let mut most = self.x;
                $(most = most.max(self.$field);)+
                most
            }

            /// Whether every component is an ordinary number.
            pub fn is_finite(self) -> bool {
                $(self.$field.is_finite())&&+
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_list().entries(self.to_array()).finish()
            }
        }

        impl From<[f32; $length]> for $name {
            fn from(a: [f32; $length]) -> Self {
                Self::from_array(a)
            }
        }

        impl From<$name> for [f32; $length] {
            fn from(v: $name) -> Self {
                v.to_array()
            }
        }

        impl Index<usize> for $name {
            type Output = f32;

            fn index(&self, index: usize) -> &f32 {
                match index {
                    $($index => &self.$field,)+
                    _ => panic!("component {index} of a vector with {}", $length),
                }
            }
        }

        impl IndexMut<usize> for $name {
            fn index_mut(&mut self, index: usize) -> &mut f32 {
                match index {
                    $($index => &mut self.$field,)+
                    _ => panic!("component {index} of a vector with {}", $length),
                }
            }
        }

        impl Neg for $name {
            type Output = Self;

            fn neg(self) -> Self {
                Self { $($field: -self.$field),+ }
            }
        }

        impl Sum for $name {
            fn sum<I: Iterator<Item = Self>>(vectors: I) -> Self {
                vectors.fold(Self::ZERO, Add::add)
            }
        }

        vector!(@operator $name Add add AddAssign add_assign: $($field)+);
        vector!(@operator $name Sub sub SubAssign sub_assign: $($field)+);
        vector!(@operator $name Mul mul MulAssign mul_assign: $($field)+);
        vector!(@operator $name Div div DivAssign div_assign: $($field)+);

        impl Mul<$name> for f32 {
            type Output = $name;

            fn mul(self, vector: $name) -> $name {
                vector * self
            }
        }
    };
    (@operator $name:ident $trait:ident $method:ident $assign_trait:ident $assign:ident: $($field:ident)+) => {
        impl $trait for $name {
            type Output = Self;

            fn $method(self, other: Self) -> Self {
                Self { $($field: self.$field.$method(other.$field)),+ }
            }
        }

        impl $trait<f32> for $name {
            type Output = Self;

            fn $method(self, scalar: f32) -> Self {
                Self { $($field: self.$field.$method(scalar)),+ }
            }
        }

        impl $assign_trait for $name {
            fn $assign(&mut self, other: Self) {
                *self = self.$method(other);
            }
        }

        impl $assign_trait<f32> for $name {
            fn $assign(&mut self, scalar: f32) {
                *self = self.$method(scalar);
            }
        }
    };
}

vector! {
    /// Two floats: a point or direction on a plane, or a texture coordinate.
    Vec2, 2: x 0 X NEG_X, y 1 Y NEG_Y
}
vector! {
    /// Three floats: a point, direction or colour.
    Vec3, 3: x 0 X NEG_X, y 1 Y NEG_Y, z 2 Z NEG_Z
}
vector! {
    /// Four floats: a point in clip space, a plane, or a colour with alpha.
    Vec4, 4: x 0 X NEG_X, y 1 Y NEG_Y, z 2 Z NEG_Z, w 3 W NEG_W
}

impl Vec2 {
    /// With a third component.
    pub const fn extend(self, z: f32) -> Vec3 {
        Vec3::new(self.x, self.y, z)
    }

    /// The signed area of the parallelogram of two vectors: positive when `other` lies to the left.
    pub fn perp_dot(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    /// Turned a quarter to the left.
    pub fn perp(self) -> Self {
        Self::new(-self.y, self.x)
    }

    /// The unit vector at `angle` radians, counted from X towards Y.
    pub fn from_angle(angle: f32) -> Self {
        let (sin, cos) = sin_cos(angle.into());
        Self::new(cos as f32, sin as f32)
    }

    /// The angle from X towards Y in radians, from -π to π.
    pub fn to_angle(self) -> f32 {
        atan2(self.y.into(), self.x.into()) as f32
    }
}

impl Vec3 {
    /// With a fourth component.
    pub const fn extend(self, w: f32) -> Vec4 {
        Vec4::new(self.x, self.y, self.z, w)
    }

    /// The first two components.
    pub const fn truncate(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// The vector product: perpendicular to both, as long as the area between them.
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// The angle between two directions in radians, from 0 to π.
    pub fn angle_between(self, other: Self) -> f32 {
        let cosine = self.dot(other) / (self.length_squared() * other.length_squared()).sqrt();
        acos(cosine.clamp(-1.0, 1.0).into()) as f32
    }

    /// Some unit vector perpendicular to this unit vector.
    pub fn any_orthonormal_vector(self) -> Self {
        let smallest = if self.x.abs() < 0.6 { Self::X } else { Self::Y };
        self.cross(smallest).normalize()
    }
}

impl Vec4 {
    /// The first three components.
    pub const fn truncate(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operators_work_per_component() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(a + b, Vec3::new(5.0, 7.0, 9.0));
        assert_eq!(b - a, Vec3::splat(3.0));
        assert_eq!(a * b, Vec3::new(4.0, 10.0, 18.0));
        assert_eq!(b / 2.0, Vec3::new(2.0, 2.5, 3.0));
        assert_eq!(2.0 * a, a + a);
        assert_eq!(-a, Vec3::ZERO - a);
        assert_eq!([a, b, a].into_iter().sum::<Vec3>(), Vec3::new(6.0, 9.0, 12.0));
        let mut c = a;
        c += b;
        c *= 2.0;
        assert_eq!(c, Vec3::new(10.0, 14.0, 18.0));
    }

    #[test]
    fn products_and_lengths() {
        assert_eq!(Vec4::new(1.0, 2.0, 3.0, 4.0).dot(Vec4::new(5.0, 6.0, 7.0, 8.0)), 70.0);
        assert_eq!(Vec2::new(3.0, 4.0).length(), 5.0);
        assert_eq!(Vec3::X.cross(Vec3::Y), Vec3::Z);
        assert_eq!(Vec3::Y.cross(Vec3::Z), Vec3::X);
        assert_eq!(Vec2::X.perp(), Vec2::Y);
        assert_eq!(Vec2::X.perp_dot(Vec2::Y), 1.0);
        assert_eq!(Vec3::X.angle_between(Vec3::NEG_X), std::f32::consts::PI);
    }

    #[test]
    fn a_vector_without_length_has_no_direction() {
        assert_eq!(Vec3::ZERO.try_normalize(), None);
        assert_eq!(Vec3::ZERO.normalize_or_zero(), Vec3::ZERO);
        assert_eq!(Vec3::splat(f32::INFINITY).try_normalize(), None);
        assert_eq!(Vec3::new(0.0, 0.0, 2.0).try_normalize(), Some(Vec3::Z));
    }

    #[test]
    fn components_by_number() {
        let mut v = Vec4::new(1.0, 2.0, 3.0, 4.0);
        v[2] = 9.0;
        assert_eq!((v[0], v[1], v[2], v[3]), (1.0, 2.0, 9.0, 4.0));
        assert_eq!((v.min_element(), v.max_element()), (1.0, 9.0));
        assert_eq!(Vec4::from(<[f32; 4]>::from(v)), v);
    }

    #[test]
    fn angles_on_the_plane() {
        for degrees in [-170.0_f32, -90.0, 0.0, 45.0, 179.0] {
            let angle = degrees.to_radians();
            assert!((Vec2::from_angle(angle).to_angle() - angle).abs() < 1e-6, "{degrees}");
        }
    }

    #[test]
    fn finds_a_perpendicular_vector_for_every_direction() {
        for v in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1.0, 1.0, 1.0).normalize(), Vec3::new(-0.6, 0.8, 0.0)] {
            let perpendicular = v.any_orthonormal_vector();
            assert!(v.dot(perpendicular).abs() < 1e-6 && (perpendicular.length() - 1.0).abs() < 1e-6, "{v:?}");
        }
    }
}
