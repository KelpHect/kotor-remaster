use std::fmt;
use std::ops::{Mul, MulAssign, Neg};

use crate::{Mat3, Vec3, acos, atan2, sin_cos};

/// A rotation. Only quaternions of length 1 are rotations; keep them so with [`normalize`](Self::normalize).
#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Quat {
    /// The vector part along X.
    pub x: f32,
    /// The vector part along Y.
    pub y: f32,
    /// The vector part along Z.
    pub z: f32,
    /// The scalar part.
    pub w: f32,
}

impl Quat {
    /// No rotation.
    pub const IDENTITY: Self = Self::from_xyzw(0.0, 0.0, 0.0, 1.0);

    /// From its components. The games' files store `w` first.
    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Turns by `angle` radians about the unit vector `axis`, counter-clockwise when the axis points at the viewer.
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (sin, cos) = sin_cos(f64::from(angle) * 0.5);
        let v = axis * sin as f32;
        Self::from_xyzw(v.x, v.y, v.z, cos as f32)
    }

    /// Turns by `angle` radians about X.
    pub fn from_rotation_x(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::X, angle)
    }

    /// Turns by `angle` radians about Y.
    pub fn from_rotation_y(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Y, angle)
    }

    /// Turns by `angle` radians about Z, which is a change of heading.
    pub fn from_rotation_z(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Z, angle)
    }

    /// The rotation of a matrix whose columns are perpendicular unit vectors.
    pub fn from_mat3(m: &Mat3) -> Self {
        let [x, y, z] = m.to_cols();
        // The largest component is computed from the diagonal, so that the division never loses precision.
        let largest = [x.x + y.y + z.z, x.x - y.y - z.z, y.y - x.x - z.z, z.z - x.x - y.y];
        let which = (1..4).fold(0, |best, i| if largest[i] > largest[best] { i } else { best });
        let twice = (largest[which] + 1.0).max(0.0).sqrt();
        let (big, scale) = (twice * 0.5, 0.5 / twice);
        match which {
            0 => Self::from_xyzw((y.z - z.y) * scale, (z.x - x.z) * scale, (x.y - y.x) * scale, big),
            1 => Self::from_xyzw(big, (x.y + y.x) * scale, (z.x + x.z) * scale, (y.z - z.y) * scale),
            2 => Self::from_xyzw((x.y + y.x) * scale, big, (y.z + z.y) * scale, (z.x - x.z) * scale),
            _ => Self::from_xyzw((z.x + x.z) * scale, (y.z + z.y) * scale, big, (x.y - y.x) * scale),
        }
    }

    /// The shortest turn that takes the unit vector `from` to the unit vector `to`.
    pub fn from_rotation_arc(from: Vec3, to: Vec3) -> Self {
        let cosine = from.dot(to);
        if cosine < -0.999_999 {
            return Self::from_axis_angle(from.any_orthonormal_vector(), std::f32::consts::PI);
        }
        let v = from.cross(to);
        Self::from_xyzw(v.x, v.y, v.z, 1.0 + cosine).normalize()
    }

    /// The vector part.
    pub const fn xyz(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    /// The scalar product; 1 or -1 for the same rotation.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z + self.w * other.w
    }

    /// The length, 1 for a rotation.
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The same quaternion with length 1.
    pub fn normalize(self) -> Self {
        self.scale(1.0 / self.length())
    }

    /// The opposite rotation, for a quaternion of length 1.
    pub fn inverse(self) -> Self {
        Self::from_xyzw(-self.x, -self.y, -self.z, self.w)
    }

    /// Blends the components along the shorter way and normalizes: quick, with a speed that isn't quite even.
    pub fn lerp(self, end: Self, t: f32) -> Self {
        let end = if self.dot(end) < 0.0 { -end } else { end };
        self.scale(1.0 - t).plus(end.scale(t)).normalize()
    }

    /// Turns from here (0) to `end` (1) along the shorter way at an even speed.
    pub fn slerp(self, end: Self, t: f32) -> Self {
        let cosine = self.dot(end);
        let (end, cosine) = if cosine < 0.0 { (-end, -cosine) } else { (end, cosine) };
        // Close together the sines vanish, and the straight blend is as good.
        if cosine > 0.9995 {
            return self.lerp(end, t);
        }
        let (angle, t) = (acos(cosine.into()), f64::from(t));
        let sin = |angle| sin_cos(angle).0;
        let share = |t: f64| (sin(t * angle) / sin(angle)) as f32;
        self.scale(share(1.0 - t)).plus(end.scale(share(t)))
    }

    /// The unit axis and the angle in radians, from 0 to 2π. No rotation gives the X axis.
    pub fn to_axis_angle(self) -> (Vec3, f32) {
        let v = self.xyz();
        match v.try_normalize() {
            Some(axis) => (axis, 2.0 * atan2(v.length().into(), self.w.into()) as f32),
            None => (Vec3::X, 0.0),
        }
    }

    /// Turns a vector.
    pub fn mul_vec3(self, v: Vec3) -> Vec3 {
        let b = self.xyz();
        v * (self.w * self.w - b.dot(b)) + b * (v.dot(b) * 2.0) + b.cross(v) * (self.w * 2.0)
    }

    /// Whether every component is an ordinary number.
    pub fn is_finite(self) -> bool {
        self.xyz().is_finite() && self.w.is_finite()
    }

    fn scale(self, s: f32) -> Self {
        Self::from_xyzw(self.x * s, self.y * s, self.z * s, self.w * s)
    }

    fn plus(self, other: Self) -> Self {
        Self::from_xyzw(self.x + other.x, self.y + other.y, self.z + other.z, self.w + other.w)
    }
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl fmt::Debug for Quat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Quat({:?}, {:?}, {:?}, {:?})", self.x, self.y, self.z, self.w)
    }
}

impl Mul for Quat {
    type Output = Self;

    /// Applies `other` first, then `self`.
    fn mul(self, other: Self) -> Self {
        let (a, b) = (self, other);
        Self::from_xyzw(
            a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        )
    }
}

impl MulAssign for Quat {
    fn mul_assign(&mut self, other: Self) {
        *self = *self * other;
    }
}

impl Mul<Vec3> for Quat {
    type Output = Vec3;

    fn mul(self, v: Vec3) -> Vec3 {
        self.mul_vec3(v)
    }
}

impl Neg for Quat {
    type Output = Self;

    /// The same rotation, with all components negated.
    fn neg(self) -> Self {
        self.scale(-1.0)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-5
    }

    /// Rotations spread over all axes and angles.
    fn samples() -> impl Iterator<Item = Quat> {
        (0..200).map(|i| {
            let t = i as f32;
            let axis = Vec3::new((t * 0.7).sin(), (t * 1.3).cos(), (t * 2.1).sin()).normalize();
            Quat::from_axis_angle(axis, t * 0.0628 - PI)
        })
    }

    #[test]
    fn turns_counter_clockwise() {
        assert!(close(Quat::from_rotation_z(FRAC_PI_2) * Vec3::X, Vec3::Y));
        assert!(close(Quat::from_rotation_x(FRAC_PI_2) * Vec3::Y, Vec3::Z));
        assert!(close(Quat::from_rotation_y(FRAC_PI_2) * Vec3::Z, Vec3::X));
    }

    #[test]
    fn a_product_applies_the_right_side_first() {
        let (a, b) = (Quat::from_rotation_z(0.4), Quat::from_rotation_x(1.1));
        let v = Vec3::new(0.3, -2.0, 0.7);
        assert!(close((a * b) * v, a * (b * v)));
        assert!(close((a * a.inverse()) * v, v));
    }

    #[test]
    fn matrices_and_back() {
        for q in samples() {
            let back = Quat::from_mat3(&Mat3::from_quat(q));
            assert!(back.dot(q).abs() > 0.999_999, "{q:?} became {back:?}");
        }
    }

    #[test]
    fn axis_and_angle_and_back() {
        for q in samples() {
            let (axis, angle) = q.to_axis_angle();
            assert!(Quat::from_axis_angle(axis, angle).dot(q).abs() > 0.999_999, "{q:?}");
        }
        assert_eq!(Quat::IDENTITY.to_axis_angle(), (Vec3::X, 0.0));
    }

    #[test]
    fn blends_reach_both_ends_and_go_the_short_way() {
        let (a, b) = (Quat::from_rotation_z(0.2), Quat::from_rotation_z(1.2));
        for (t, angle) in [(0.0, 0.2), (0.25, 0.45), (1.0, 1.2)] {
            assert!(a.slerp(b, t).dot(Quat::from_rotation_z(angle)) > 0.999_999, "{t}");
            assert!(a.slerp(-b, t).dot(Quat::from_rotation_z(angle)) > 0.999_999, "{t}, other sign");
        }
        assert!(a.lerp(b, 0.5).dot(Quat::from_rotation_z(0.7)) > 0.999_999);
        assert!(a.slerp(a, 0.5).dot(a) > 0.999_999);
    }

    #[test]
    fn arcs_take_one_direction_to_the_other() {
        let directions = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::new(1.0, 2.0, -3.0).normalize()];
        for from in directions {
            for to in directions {
                assert!(close(Quat::from_rotation_arc(from, to) * from, to), "{from:?} to {to:?}");
            }
        }
    }
}
