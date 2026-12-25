use std::ops::Mul;

use crate::{Quat, Vec3};

/// Three columns: a rotation, or any other linear change of three axes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Mat3 {
    /// Where X goes.
    pub x_axis: Vec3,
    /// Where Y goes.
    pub y_axis: Vec3,
    /// Where Z goes.
    pub z_axis: Vec3,
}

impl Mat3 {
    /// Changes nothing.
    pub const IDENTITY: Self = Self::from_cols(Vec3::X, Vec3::Y, Vec3::Z);

    /// From its columns.
    pub const fn from_cols(x_axis: Vec3, y_axis: Vec3, z_axis: Vec3) -> Self {
        Self { x_axis, y_axis, z_axis }
    }

    /// Its columns.
    pub const fn to_cols(&self) -> [Vec3; 3] {
        [self.x_axis, self.y_axis, self.z_axis]
    }

    /// The rotation of a quaternion of length 1.
    pub fn from_quat(q: Quat) -> Self {
        let (x2, y2, z2) = (q.x + q.x, q.y + q.y, q.z + q.z);
        let (xx, xy, xz) = (q.x * x2, q.x * y2, q.x * z2);
        let (yy, yz, zz) = (q.y * y2, q.y * z2, q.z * z2);
        let (wx, wy, wz) = (q.w * x2, q.w * y2, q.w * z2);
        Self::from_cols(
            Vec3::new(1.0 - (yy + zz), xy + wz, xz - wy),
            Vec3::new(xy - wz, 1.0 - (xx + zz), yz + wx),
            Vec3::new(xz + wy, yz - wx, 1.0 - (xx + yy)),
        )
    }

    /// Stretches along the axes.
    pub const fn from_diagonal(scale: Vec3) -> Self {
        Self::from_cols(Vec3::new(scale.x, 0.0, 0.0), Vec3::new(0.0, scale.y, 0.0), Vec3::new(0.0, 0.0, scale.z))
    }

    /// Rows and columns exchanged; for a rotation, the opposite one.
    pub fn transpose(&self) -> Self {
        let [x, y, z] = self.to_cols();
        Self::from_cols(Vec3::new(x.x, y.x, z.x), Vec3::new(x.y, y.y, z.y), Vec3::new(x.z, y.z, z.z))
    }

    /// The volume of the box that the unit cube becomes; negative when it is mirrored.
    pub fn determinant(&self) -> f32 {
        self.z_axis.dot(self.x_axis.cross(self.y_axis))
    }

    /// The matrix that undoes this one. A matrix with a determinant of 0 gives values that aren't numbers.
    pub fn inverse(&self) -> Self {
        let [x, y, z] = self.to_cols();
        let (a, b, c) = (y.cross(z), z.cross(x), x.cross(y));
        let scale = 1.0 / z.dot(c);
        Self::from_cols(a * scale, b * scale, c * scale).transpose()
    }

    /// Applies the matrix to a vector.
    pub fn mul_vec3(&self, v: Vec3) -> Vec3 {
        self.x_axis * v.x + self.y_axis * v.y + self.z_axis * v.z
    }
}

impl Default for Mat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mul for Mat3 {
    type Output = Self;

    /// Applies `other` first, then `self`.
    fn mul(self, other: Self) -> Self {
        let [x, y, z] = other.to_cols();
        Self::from_cols(self.mul_vec3(x), self.mul_vec3(y), self.mul_vec3(z))
    }
}

impl Mul<Vec3> for Mat3 {
    type Output = Vec3;

    fn mul(self, v: Vec3) -> Vec3 {
        self.mul_vec3(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Mat3, b: Mat3) -> bool {
        a.to_cols().iter().zip(b.to_cols()).all(|(a, b)| a.distance(b) < 1e-5)
    }

    #[test]
    fn a_rotation_matrix_turns_like_its_quaternion() {
        let q = Quat::from_axis_angle(Vec3::new(1.0, -2.0, 0.5).normalize(), 1.7);
        let v = Vec3::new(3.0, 0.1, -4.0);
        assert!(Mat3::from_quat(q).mul_vec3(v).distance(q * v) < 1e-5);
        assert!((Mat3::from_quat(q).determinant() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_inverse_undoes_stretching_and_turning() {
        let m = Mat3::from_quat(Quat::from_rotation_z(0.6)) * Mat3::from_diagonal(Vec3::new(2.0, 0.5, -3.0));
        assert!(close(m.inverse() * m, Mat3::IDENTITY));
        assert!(m.determinant() < 0.0, "one axis is mirrored");
    }
}
