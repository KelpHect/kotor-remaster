use std::ops::Mul;

use crate::{Affine3, Mat3, Vec3, Vec4, sin_cos};

/// Four columns: any change of space, projections included.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Mat4 {
    /// Where X goes.
    pub x_axis: Vec4,
    /// Where Y goes.
    pub y_axis: Vec4,
    /// Where Z goes.
    pub z_axis: Vec4,
    /// Where the origin goes.
    pub w_axis: Vec4,
}

impl Mat4 {
    /// Changes nothing.
    pub const IDENTITY: Self = Self::from_cols(Vec4::X, Vec4::Y, Vec4::Z, Vec4::W);

    /// From its columns.
    pub const fn from_cols(x_axis: Vec4, y_axis: Vec4, z_axis: Vec4, w_axis: Vec4) -> Self {
        Self { x_axis, y_axis, z_axis, w_axis }
    }

    /// Its columns.
    pub const fn to_cols(&self) -> [Vec4; 4] {
        [self.x_axis, self.y_axis, self.z_axis, self.w_axis]
    }

    /// Its 16 numbers, column by column.
    pub const fn to_cols_array(&self) -> [f32; 16] {
        let [x, y, z, w] = self.to_cols();
        [x.x, x.y, x.z, x.w, y.x, y.y, y.z, y.w, z.x, z.y, z.z, z.w, w.x, w.y, w.z, w.w]
    }

    /// From world space to a camera at `eye` that looks along the unit vector `forward`: X right, Y up, Z backwards.
    pub fn look_to_rh(eye: Vec3, forward: Vec3, up: Vec3) -> Self {
        let right = forward.cross(up).normalize();
        let axes = Mat3::from_cols(right, right.cross(forward), -forward).transpose();
        Affine3 { matrix3: axes, translation: -(axes * eye) }.into()
    }

    /// A perspective for Direct3D with reversed depth: 1 at `near`, 0 at `far`, which spreads precision evenly.
    ///
    /// `fov_y` is the vertical angle of view in radians, `aspect` the width divided by the height.
    pub fn perspective_reversed(fov_y: f32, aspect: f32, near: f32, far: f32) -> Self {
        let depth = near / (far - near);
        Self::perspective(fov_y, aspect, depth, depth * far)
    }

    /// A perspective for Direct3D with reversed depth, 1 at `near` and 0 infinitely far away.
    pub fn perspective_infinite_reversed(fov_y: f32, aspect: f32, near: f32) -> Self {
        Self::perspective(fov_y, aspect, 0.0, near)
    }

    fn perspective(fov_y: f32, aspect: f32, depth_scale: f32, depth_offset: f32) -> Self {
        let (sin, cos) = sin_cos(f64::from(fov_y) * 0.5);
        let height = (cos / sin) as f32;
        Self::from_cols(
            Vec4::new(height / aspect, 0.0, 0.0, 0.0),
            Vec4::new(0.0, height, 0.0, 0.0),
            Vec4::new(0.0, 0.0, depth_scale, -1.0),
            Vec4::new(0.0, 0.0, depth_offset, 0.0),
        )
    }

    /// A box seen without perspective, with reversed depth: 1 at `near`, 0 at `far`.
    pub fn orthographic_reversed(min: crate::Vec2, max: crate::Vec2, near: f32, far: f32) -> Self {
        let (size, depth) = (max - min, 1.0 / (far - near));
        Self::from_cols(
            Vec4::new(2.0 / size.x, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 2.0 / size.y, 0.0, 0.0),
            Vec4::new(0.0, 0.0, depth, 0.0),
            Vec4::new(-(max.x + min.x) / size.x, -(max.y + min.y) / size.y, far * depth, 1.0),
        )
    }

    /// Rows and columns exchanged.
    pub fn transpose(&self) -> Self {
        let [x, y, z, w] = self.to_cols();
        Self::from_cols(
            Vec4::new(x.x, y.x, z.x, w.x),
            Vec4::new(x.y, y.y, z.y, w.y),
            Vec4::new(x.z, y.z, z.z, w.z),
            Vec4::new(x.w, y.w, z.w, w.w),
        )
    }

    /// The matrix that undoes this one. One that can't be undone gives values that aren't numbers.
    pub fn inverse(&self) -> Self {
        // Cramer's rule with 2x2 determinants of the first and last two columns.
        let [a, b, c, d] = self.to_cols();
        let (s, t) = (a.truncate().cross(b.truncate()), c.truncate().cross(d.truncate()));
        let (u, v) = (a.truncate() * b.w - b.truncate() * a.w, c.truncate() * d.w - d.truncate() * c.w);
        let scale = 1.0 / (s.dot(v) + t.dot(u));
        let (s, t, u, v) = (s * scale, t * scale, u * scale, v * scale);
        let rows = [
            b.truncate().cross(v) + t * b.w,
            v.cross(a.truncate()) - t * a.w,
            d.truncate().cross(u) + s * d.w,
            u.cross(c.truncate()) - s * c.w,
        ];
        let last = [-b.truncate().dot(t), a.truncate().dot(t), -d.truncate().dot(s), c.truncate().dot(s)];
        let row = |i: usize| rows[i].extend(last[i]);
        Self::from_cols(row(0), row(1), row(2), row(3)).transpose()
    }

    /// Applies the matrix to a vector.
    pub fn mul_vec4(&self, v: Vec4) -> Vec4 {
        self.x_axis * v.x + self.y_axis * v.y + self.z_axis * v.z + self.w_axis * v.w
    }

    /// Where a point goes, for a matrix without perspective.
    pub fn transform_point3(&self, point: Vec3) -> Vec3 {
        self.mul_vec4(point.extend(1.0)).truncate()
    }

    /// Where a point goes on the screen: with the division by `w` that perspective needs.
    pub fn project_point3(&self, point: Vec3) -> Vec3 {
        let clip = self.mul_vec4(point.extend(1.0));
        clip.truncate() / clip.w
    }
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mul for Mat4 {
    type Output = Self;

    /// Applies `other` first, then `self`.
    fn mul(self, other: Self) -> Self {
        let [x, y, z, w] = other.to_cols();
        Self::from_cols(self.mul_vec4(x), self.mul_vec4(y), self.mul_vec4(z), self.mul_vec4(w))
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;

    fn mul(self, v: Vec4) -> Vec4 {
        self.mul_vec4(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Quat, Vec2};

    fn camera() -> Mat4 {
        Mat4::look_to_rh(Vec3::new(5.0, 2.0, 1.8), Vec3::new(1.0, 1.0, -0.2).normalize(), Vec3::Z)
    }

    #[test]
    fn a_camera_sees_what_lies_ahead_along_negative_z() {
        let forward = Vec3::new(1.0, 1.0, -0.2).normalize();
        let ahead = camera().transform_point3(Vec3::new(5.0, 2.0, 1.8) + forward * 7.0);
        assert!(ahead.distance(Vec3::new(0.0, 0.0, -7.0)) < 1e-5, "{ahead:?}");
        let above = camera().transform_point3(Vec3::new(5.0, 2.0, 2.8));
        assert!(above.y > 0.9, "up in the world is up in the picture: {above:?}");
    }

    #[test]
    fn depth_runs_from_one_at_the_near_plane_to_zero() {
        let fov = 60_f32.to_radians();
        let finite = Mat4::perspective_reversed(fov, 1.5, 0.1, 100.0);
        assert!((finite.project_point3(Vec3::new(0.0, 0.0, -0.1)).z - 1.0).abs() < 1e-6);
        assert!(finite.project_point3(Vec3::new(0.0, 0.0, -100.0)).z.abs() < 1e-6);
        let infinite = Mat4::perspective_infinite_reversed(fov, 1.5, 0.1);
        assert!((infinite.project_point3(Vec3::new(0.0, 0.0, -0.1)).z - 1.0).abs() < 1e-6);
        assert!(infinite.project_point3(Vec3::new(0.0, 0.0, -1e6)).z < 1e-6);
        let edge = finite.project_point3(Vec3::new(0.0, (fov * 0.5).tan() * 9.0, -9.0));
        assert!((edge.y - 1.0).abs() < 1e-5, "the angle of view ends at the edge of the picture: {edge:?}");
        let flat = Mat4::orthographic_reversed(Vec2::new(-2.0, 0.0), Vec2::new(2.0, 10.0), 1.0, 5.0);
        assert!(flat.transform_point3(Vec3::new(2.0, 10.0, -1.0)).distance(Vec3::ONE) < 1e-6);
        assert!(flat.transform_point3(Vec3::new(-2.0, 0.0, -5.0)).distance(Vec3::new(-1.0, -1.0, 0.0)) < 1e-6);
    }

    #[test]
    fn the_inverse_undoes_projection_and_view() {
        let m = Mat4::perspective_reversed(1.0, 1.7, 0.1, 500.0) * camera();
        let product = m.inverse() * m;
        for (got, want) in product.to_cols_array().into_iter().zip(Mat4::IDENTITY.to_cols_array()) {
            assert!((got - want).abs() < 2e-3, "{product:?}");
        }
    }

    #[test]
    fn a_product_applies_the_right_side_first() {
        let turn: Mat4 = Affine3::from_rotation_translation(Quat::from_rotation_z(0.5), Vec3::ZERO).into();
        let shift: Mat4 = Affine3::from_translation(Vec3::new(3.0, 0.0, 0.0)).into();
        let p = Vec3::new(1.0, 2.0, 3.0);
        assert!((turn * shift).transform_point3(p).distance(turn.transform_point3(shift.transform_point3(p))) < 1e-5);
        assert_eq!(turn.transpose().transpose(), turn);
    }
}
