use ke_math::Vec3;

/// Mixes the bits of a number so that neighbours have nothing in common.
pub(crate) fn mix(mut x: u64) -> u64 {
    x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}

/// A stream of random numbers.
#[derive(Clone, Debug)]
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Self(mix(seed ^ 0x9E37_79B9_7F4A_7C15))
    }

    /// From 0 up to, but not including, 1.
    pub(crate) fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (mix(self.0) >> 40) as f32 / (1_u32 << 24) as f32
    }

    pub(crate) fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// A direction, all of them equally likely.
    pub(crate) fn direction(&mut self) -> Vec3 {
        let z = self.between(-1.0, 1.0);
        let (sin, cos) = self.between(0.0, std::f32::consts::TAU).sin_cos();
        let across = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(across * cos, across * sin, z)
    }
}

/// Gradient noise in space, about -1 to 1. It has no direction of its own and no seam on a sphere.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Noise(pub(crate) u32);

impl Noise {
    pub(crate) fn at(self, p: Vec3) -> f32 {
        let cell = [p.x.floor(), p.y.floor(), p.z.floor()];
        let f = [p.x - cell[0], p.y - cell[1], p.z - cell[2]];
        let ease = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
        let cell = cell.map(|c| c as i32);
        let corner = |dx: i32, dy: i32, dz: i32| {
            let hash = self.hash(cell[0] + dx, cell[1] + dy, cell[2] + dz);
            let (x, y, z) = (f[0] - dx as f32, f[1] - dy as f32, f[2] - dz as f32);
            // The twelve edges of a cube as gradients, four of them twice.
            let (u, v) = match hash & 15 {
                0..8 => (x, if hash & 4 == 0 { y } else { z }),
                12 | 14 => (y, x),
                _ => (y, z),
            };
            (if hash & 1 == 0 { u } else { -u }) + if hash & 2 == 0 { v } else { -v }
        };
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let plane = |dz| {
            mix(
                mix(corner(0, 0, dz), corner(1, 0, dz), ease[0]),
                mix(corner(0, 1, dz), corner(1, 1, dz), ease[0]),
                ease[1],
            )
        };
        mix(plane(0), plane(1), ease[2])
    }

    fn hash(self, x: i32, y: i32, z: i32) -> u32 {
        let mut h = self.0 ^ (x as u32).wrapping_mul(0x8DA6_B343);
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D) ^ (y as u32).wrapping_mul(0xD816_3841);
        h = (h ^ h >> 13).wrapping_mul(0x297A_2D39) ^ (z as u32).wrapping_mul(0xCB1A_B31F);
        h = (h ^ h >> 16).wrapping_mul(0x85EB_CA6B);
        h ^ h >> 14
    }

    /// Octaves of noise, each twice as fine as the one before and `keep` times as strong.
    pub(crate) fn octaves(self, p: Vec3, count: u32, keep: f32) -> f32 {
        let (mut sum, mut p, mut strength, mut total) = (0.0, p, 1.0, 0.0);
        for octave in 0..count {
            sum += strength * Self(self.0.wrapping_add(octave * 7919)).at(p);
            total += strength;
            strength *= keep;
            p = p * 2.03 + Vec3::new(17.3, -9.1, 4.7);
        }
        sum / total
    }

    /// Sharp crests, 0 to 1.
    pub(crate) fn crests(self, p: Vec3, count: u32, keep: f32) -> f32 {
        let (mut sum, mut p, mut strength, mut total) = (0.0, p, 1.0, 0.0);
        for octave in 0..count {
            let crest = 1.0 - Self(self.0.wrapping_add(octave * 7919)).at(p).abs();
            sum += strength * crest * crest;
            total += strength;
            strength *= keep;
            p = p * 2.03 + Vec3::new(17.3, -9.1, 4.7);
        }
        sum / total
    }

    /// Moves a point by noise, so that what is drawn there gets a bent outline.
    pub(crate) fn bend(self, p: Vec3, scale: f32, by: f32, octaves: u32) -> Vec3 {
        let part = |k: u32| Self(self.0 ^ mix(u64::from(k) + 1) as u32).octaves(p * scale, octaves, 0.5);
        p + Vec3::new(part(0), part(1), part(2)) * by
    }
}

pub(crate) fn step(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
