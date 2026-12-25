use ke_math::{Affine3, Mat3, Quat, Vec3};

/// Where a node stands in the world and how it is turned. The size of the model above it is not part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Where.
    pub position: Vec3,
    /// How it is turned.
    pub turn: Quat,
}

impl Placement {
    /// At the origin, not turned.
    pub const ORIGIN: Self = Self { position: Vec3::ZERO, turn: Quat::IDENTITY };

    /// Where its X axis points.
    pub(crate) fn x_axis(&self) -> Vec3 {
        x_axis(self.turn)
    }

    /// Where its Z axis points: particles leave that way.
    pub(crate) fn z_axis(&self) -> Vec3 {
        z_axis(self.turn)
    }

    /// Where a point goes that this place carried since it was at `before`.
    pub(crate) fn carry(&self, before: &Self, point: Vec3) -> Vec3 {
        self.turn_since(before) * (point - before.position) + self.position
    }

    /// How it was turned since it was at `before`.
    pub(crate) fn turn_since(&self, before: &Self) -> Quat {
        self.turn * before.turn.inverse()
    }
}

impl Default for Placement {
    fn default() -> Self {
        Self::ORIGIN
    }
}

impl From<Affine3> for Placement {
    /// Leaves out how the place stretches things. One without a size isn't turned.
    fn from(place: Affine3) -> Self {
        let [x, y, z] = place.matrix3.to_cols().map(Vec3::try_normalize);
        let turn = match (x, y, z) {
            (Some(x), Some(y), Some(z)) => Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize(),
            _ => Quat::IDENTITY,
        };
        Self { position: place.translation, turn }
    }
}

/// The sine and the cosine of an angle that things spin by. Most don't spin at all.
pub(crate) fn sin_cos(angle: f32) -> (f32, f32) {
    if angle == 0.0 {
        return (0.0, 1.0);
    }
    let (sine, cosine) = ke_math::real::sin_cos(angle.into());
    (sine as f32, cosine as f32)
}

/// The first column of a rotation.
pub(crate) fn x_axis(q: Quat) -> Vec3 {
    Vec3::new(1.0 - 2.0 * (q.y * q.y + q.z * q.z), 2.0 * (q.x * q.y + q.w * q.z), 2.0 * (q.x * q.z - q.w * q.y))
}

/// The second column.
pub(crate) fn y_axis(q: Quat) -> Vec3 {
    Vec3::new(2.0 * (q.x * q.y - q.w * q.z), 1.0 - 2.0 * (q.x * q.x + q.z * q.z), 2.0 * (q.y * q.z + q.w * q.x))
}

/// The third column.
pub(crate) fn z_axis(q: Quat) -> Vec3 {
    Vec3::new(2.0 * (q.x * q.z + q.w * q.y), 2.0 * (q.y * q.z - q.w * q.x), 1.0 - 2.0 * (q.x * q.x + q.y * q.y))
}

/// The shortest turn that takes the Z axis to a direction of length 1 (K1 0x004ab630).
pub(crate) fn turn_from_z(direction: Vec3) -> Quat {
    turn_between(Vec3::Z, direction)
}

/// The shortest turn that takes one direction of length 1 to another. Half a turn is one about X (K1 0x004ab630).
pub(crate) fn turn_between(from: Vec3, to: Vec3) -> Quat {
    let cosine = from.dot(to);
    if cosine <= -1.0 {
        return Quat::from_xyzw(1.0, 0.0, 0.0, 0.0);
    }
    let twice = (2.0 + 2.0 * cosine).sqrt();
    let v = from.cross(to) / twice;
    Quat::from_xyzw(v.x, v.y, v.z, twice * 0.5)
}

/// The direction of a vector, or X for one without a length (K1 0x004ab130).
pub(crate) fn unit(v: Vec3) -> Vec3 {
    v.try_normalize().unwrap_or(Vec3::X)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_are_the_columns_of_the_matrix() {
        let turn = Quat::from_axis_angle(Vec3::new(0.3, -1.0, 0.6).normalize(), 2.1);
        for (ours, column) in
            [x_axis(turn), y_axis(turn), z_axis(turn)].into_iter().zip(Mat3::from_quat(turn).to_cols())
        {
            assert!(ours.distance(column) < 1e-6, "{ours:?} is not {column:?}");
        }
    }

    #[test]
    fn a_place_carries_points_with_it() {
        let before = Placement { position: Vec3::new(1.0, 0.0, 0.0), turn: Quat::IDENTITY };
        let after = Placement { position: Vec3::new(5.0, 0.0, 2.0), turn: Quat::from_rotation_z(1.570_796_4) };
        assert!(after.carry(&before, Vec3::new(2.0, 0.0, 0.0)).distance(Vec3::new(5.0, 1.0, 2.0)) < 1e-6);
    }

    #[test]
    fn a_matrix_loses_its_size() {
        let turn = Quat::from_rotation_x(0.8);
        let matrix = Affine3::from_scale_rotation_translation(Vec3::splat(3.0), turn, Vec3::Y);
        let placement = Placement::from(matrix);
        assert!(placement.turn.dot(turn).abs() > 0.999_999 && placement.position == Vec3::Y);
        let flat = Affine3::from_scale_rotation_translation(Vec3::ZERO, turn, Vec3::X);
        assert_eq!(Placement::from(flat), Placement { position: Vec3::X, turn: Quat::IDENTITY });
    }
}
