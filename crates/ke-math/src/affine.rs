use std::ops::Mul;

use crate::{Mat3, Mat4, Quat, Vec3};

/// Turns, stretches and moves: the place of a bone, object or camera.
///
/// It holds the three rows of a [`Mat4`] that matter, so it is smaller and quicker to combine.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Affine3 {
    /// What happens first.
    pub matrix3: Mat3,
    /// How far everything moves after that.
    pub translation: Vec3,
}

impl Affine3 {
    /// Changes nothing.
    pub const IDENTITY: Self = Self { matrix3: Mat3::IDENTITY, translation: Vec3::ZERO };

    /// Only moves.
    pub const fn from_translation(translation: Vec3) -> Self {
        Self { matrix3: Mat3::IDENTITY, translation }
    }

    /// Turns, then moves.
    pub fn from_rotation_translation(rotation: Quat, translation: Vec3) -> Self {
        Self { matrix3: Mat3::from_quat(rotation), translation }
    }

    /// Stretches, then turns, then moves.
    pub fn from_scale_rotation_translation(scale: Vec3, rotation: Quat, translation: Vec3) -> Self {
        let r = Mat3::from_quat(rotation);
        Self { matrix3: Mat3::from_cols(r.x_axis * scale.x, r.y_axis * scale.y, r.z_axis * scale.z), translation }
    }

    /// The change that undoes this one.
    pub fn inverse(&self) -> Self {
        let matrix3 = self.matrix3.inverse();
        Self { matrix3, translation: -(matrix3 * self.translation) }
    }

    /// Where a point goes.
    pub fn transform_point3(&self, point: Vec3) -> Vec3 {
        self.matrix3 * point + self.translation
    }

    /// Where a direction goes: moving doesn't change it.
    pub fn transform_vector3(&self, vector: Vec3) -> Vec3 {
        self.matrix3 * vector
    }

    /// The rows as shaders read them: three times the row of the matrix with the movement behind it.
    pub fn to_rows(&self) -> [[f32; 4]; 3] {
        let r = self.matrix3.transpose();
        let t = self.translation;
        [r.x_axis.extend(t.x).to_array(), r.y_axis.extend(t.y).to_array(), r.z_axis.extend(t.z).to_array()]
    }
}

impl Default for Affine3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mul for Affine3 {
    type Output = Self;

    /// Applies `other` first, then `self`.
    fn mul(self, other: Self) -> Self {
        Self { matrix3: self.matrix3 * other.matrix3, translation: self.transform_point3(other.translation) }
    }
}

impl From<Affine3> for Mat4 {
    fn from(a: Affine3) -> Self {
        let [x, y, z] = a.matrix3.to_cols();
        Self::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), a.translation.extend(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Affine3 {
        Affine3::from_scale_rotation_translation(
            Vec3::new(2.0, 2.0, 0.5),
            Quat::from_axis_angle(Vec3::new(0.2, 1.0, -0.4).normalize(), 2.2),
            Vec3::new(10.0, -4.0, 1.5),
        )
    }

    #[test]
    fn stretches_then_turns_then_moves() {
        let a = Affine3::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(0.0, 0.0, 5.0),
        );
        assert!(a.transform_point3(Vec3::X).distance(Vec3::new(0.0, 2.0, 5.0)) < 1e-6);
        assert!(a.transform_vector3(Vec3::X).distance(Vec3::new(0.0, 2.0, 0.0)) < 1e-6);
    }

    #[test]
    fn combines_and_undoes_like_the_full_matrix() {
        let (a, b) = (place(), Affine3::from_rotation_translation(Quat::from_rotation_x(0.3), Vec3::ONE));
        let p = Vec3::new(-3.0, 7.0, 0.25);
        assert!((a * b).transform_point3(p).distance(a.transform_point3(b.transform_point3(p))) < 1e-4);
        assert!(a.inverse().transform_point3(a.transform_point3(p)).distance(p) < 1e-4);
        assert!(Mat4::from(a).transform_point3(p).distance(a.transform_point3(p)) < 1e-5);
    }

    #[test]
    fn rows_give_the_point_by_scalar_products() {
        let (a, p) = (place(), Vec3::new(1.0, 2.0, 3.0));
        let by_rows = a.to_rows().map(|[x, y, z, w]| x * p.x + y * p.y + z * p.z + w);
        assert!(Vec3::from_array(by_rows).distance(a.transform_point3(p)) < 1e-5);
    }
}
