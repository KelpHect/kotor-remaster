use ke_math::Vec3;

use crate::Meshlet;

/// A direction in 32 bits: the octahedron |x| + |y| + |z| = 1 seen from above, with its lower half folded over the edges.
pub(super) fn direction(v: Vec3) -> u32 {
    let sum = v.x.abs() + v.y.abs() + v.z.abs();
    if !(sum.is_normal()) {
        return Meshlet::NO_DIRECTION;
    }
    let (mut x, mut y) = (v.x / sum, v.y / sum);
    if v.z < 0.0 {
        (x, y) = ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y));
    }
    let pack = |part: f32| u32::from(((part * 32_767.0).round() as i16).cast_unsigned());
    pack(x) | pack(y) << 16
}

/// Four weights in 16 bits each. When they add up to 1, the packed ones do too, so that a skin at rest stays where it is.
pub(super) fn weights(weights: [f32; 4]) -> [u16; 4] {
    let mut packed = weights.map(|weight| (weight * 65_535.0).round() as u16);
    if (weights.iter().sum::<f32>() - 1.0).abs() < 1e-5 {
        let sum: i32 = packed.iter().map(|weight| i32::from(*weight)).sum();
        let largest = (1..4).fold(0, |best, i| if packed[i] > packed[best] { i } else { best });
        packed[largest] = (i32::from(packed[largest]) + 65_535 - sum) as u16;
    }
    packed
}

/// The bytes of a model that go to the graphics card.
#[derive(Default)]
pub(super) struct Data(pub(super) Vec<u8>);

impl Data {
    /// Starts a part and says where.
    pub(super) fn part(&mut self) -> u32 {
        self.0.resize(self.0.len().next_multiple_of(16), 0);
        u32::try_from(self.0.len()).expect("a model whose vertices have numbers of 16 bits is smaller than 4 GiB")
    }

    pub(super) fn words<const N: usize>(&mut self, words: [u32; N]) {
        for word in words {
            self.0.extend(word.to_le_bytes());
        }
    }

    pub(super) fn floats<const N: usize>(&mut self, floats: [f32; N]) {
        self.words(floats.map(f32::to_bits));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a shader does to read a direction.
    fn unpack(packed: u32) -> Vec3 {
        let part = |bits: u32| f32::from((bits as u16).cast_signed()) / 32_767.0;
        let (x, y) = (part(packed), part(packed >> 16));
        let z = 1.0 - x.abs() - y.abs();
        let fold = (-z).max(0.0);
        Vec3::new(x - fold.copysign(x), y - fold.copysign(y), z).normalize()
    }

    #[test]
    fn directions_come_back() {
        for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
            assert_eq!(unpack(direction(axis)), axis, "walls and floors stay exact");
        }
        let mut worst = 0.0_f32;
        for i in 0..10_000 {
            // Points spread evenly over the sphere.
            let z = 1.0 - (2 * i + 1) as f32 / 10_000.0;
            let angle = i as f32 * 2.399_963;
            let v = Vec3::new(angle.cos(), angle.sin(), 0.0) * (1.0 - z * z).sqrt() + Vec3::Z * z;
            worst = worst.max(unpack(direction(v)).distance(v));
        }
        assert!(worst < 7e-5, "{worst}");
        assert_eq!(direction(Vec3::ZERO), Meshlet::NO_DIRECTION);
        assert_eq!(direction(Vec3::splat(f32::NAN)), Meshlet::NO_DIRECTION);
        assert_ne!(
            direction(Vec3::new(-1.0, -1.0, -1e-9)),
            Meshlet::NO_DIRECTION,
            "no real direction is taken for none"
        );
    }

    #[test]
    fn weights_keep_their_sum() {
        let third = 1.0 / 3.0;
        for (exact, sum) in [([third, third, third, 0.0], 65_535), ([0.1, 0.2, 0.3, 0.4], 65_535), ([0.0; 4], 0)] {
            let packed = weights(exact);
            assert_eq!(packed.iter().map(|weight| u32::from(*weight)).sum::<u32>(), sum);
            for (packed, exact) in packed.into_iter().zip(exact) {
                assert!((f32::from(packed) / 65_535.0 - exact).abs() < 4e-5);
            }
        }
        assert_eq!(weights([1.0, 0.0, 0.0, 0.0]), [65_535, 0, 0, 0]);
        assert_eq!(weights([0.5, 0.0, 0.0, 0.0]), [32_768, 0, 0, 0], "a sum of its own is kept");
    }
}
