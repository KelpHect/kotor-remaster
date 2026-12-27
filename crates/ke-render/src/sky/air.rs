use ke_math::Vec3;
use ke_reflect::Reflect;

/// The air of a planet: what it does with light on its way.
///
/// Three things are in it. Gas scatters short waves more than long ones and makes a sky blue. Dust and droplets scatter
/// mostly forwards, which makes the glow around a sun. A layer high up, ozone on Earth, only takes light away and keeps the
/// zenith blue at dusk. All shares are for a kilometre at the ground; heights are in kilometres.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(default)]
pub struct Air {
    /// From the middle of the planet to the ground.
    #[reflect(unit = "km", range = 500.0..=100_000.0)]
    pub radius: f32,
    /// The light that the gas scatters, for red, green and blue.
    pub gas: Vec3,
    /// How far up there is only 1 / e of the gas.
    #[reflect(unit = "km", range = 0.5..=50.0)]
    pub gas_height: f32,
    /// The light that dust and droplets scatter.
    pub dust: Vec3,
    /// The light that they swallow.
    pub dust_dark: Vec3,
    /// How far up there is only 1 / e of them.
    #[reflect(unit = "km", range = 0.05..=30.0)]
    pub dust_height: f32,
    /// How much they scatter forwards: 0 is to all sides, 1 straight on.
    #[reflect(range = 0.0..=0.95)]
    pub forwards: f32,
    /// The share of their light that hardly leaves its way. It is the bright ring close around a sun, stronger the larger the
    /// grains are.
    #[reflect(range = 0.0..=0.9)]
    pub ring: f32,
    /// How narrow that ring is.
    #[reflect(range = 0.8..=0.999)]
    pub ring_forwards: f32,
    /// The light that the layer high up swallows where it is densest.
    pub ozone: Vec3,
    /// The height of that layer.
    #[reflect(unit = "km", range = 5.0..=80.0)]
    pub ozone_height: f32,
    /// The colour of the land all around, which lights the air from below.
    pub ground: Vec3,
}

/// That of Earth on a clear day.
impl Default for Air {
    fn default() -> Self {
        Self {
            radius: 6371.0,
            gas: Vec3::new(0.0058, 0.01356, 0.0331),
            gas_height: 8.0,
            dust: Vec3::splat(0.004),
            dust_dark: Vec3::splat(0.0004),
            dust_height: 1.2,
            forwards: 0.76,
            ring: 0.3,
            ring_forwards: 0.97,
            ozone: Vec3::new(0.00065, 0.00188, 0.000085),
            ozone_height: 25.0,
            ground: Vec3::splat(0.2),
        }
    }
}

/// How dense everything is at a height, as a share of what [`Air`] says.
#[derive(Clone, Copy, Debug)]
struct Dense {
    gas: f32,
    dust: f32,
    ozone: f32,
}

/// Tables of what the air of a planet does, for the processor and for the shaders (Hillaire 2020). `air.hlsli` reads them
/// with the same formulas.
#[derive(Clone, Debug)]
pub(crate) struct AirTables {
    pub(crate) air: Air,
    /// For a height and a direction, the share of light that comes through from outside.
    through: Vec<Vec3>,
    /// For a height and a sun, the light that was scattered more than once, for a sun of strength 1.
    again: Vec<Vec3>,
}

impl Air {
    /// Where the air ends. What is above it doesn't show.
    pub(crate) fn top(&self) -> f32 {
        self.radius + (self.gas_height.max(self.dust_height) * 12.0).max(self.ozone_height + 20.0)
    }

    fn dense(&self, height: f32) -> Dense {
        Dense {
            gas: (-height / self.gas_height).exp(),
            dust: (-height / self.dust_height).exp(),
            ozone: (1.0 - (height - self.ozone_height).abs() / 15.0).max(0.0),
        }
    }

    /// The share of light that is lost on a kilometre.
    fn lost(&self, dense: Dense) -> Vec3 {
        self.gas * dense.gas + (self.dust + self.dust_dark) * dense.dust + self.ozone * dense.ozone
    }

    /// The distance from a point at this radius to the end of the air, or to the ground when the way meets it.
    fn way_out(&self, radius: f32, up: f32) -> (f32, bool) {
        let to = |sphere: f32| radius * radius * (up * up - 1.0) + sphere * sphere;
        let ground = to(self.radius);
        if up < 0.0 && ground >= 0.0 {
            return ((-radius * up - ground.sqrt()).max(0.0), true);
        }
        ((-radius * up + to(self.top()).max(0.0).sqrt()).max(0.0), false)
    }
}

impl AirTables {
    /// Columns are directions and rows are heights.
    pub(crate) const SIZE: [usize; 2] = [256, 64];
    const AGAIN: [usize; 2] = [32, 32];
    /// The height of the eye. The areas are small beside the air, and all of them count as lying at the ground.
    pub(crate) const EYE: f32 = 0.005;

    pub(crate) fn new(air: Air) -> Self {
        let mut tables = Self { air, through: Vec::new(), again: Vec::new() };
        let [columns, rows] = Self::SIZE;
        tables.through = (0..columns * rows)
            .map(|index| {
                let place =
                    [(index % columns) as f32 / (columns - 1) as f32, (index / columns) as f32 / (rows - 1) as f32];
                let (radius, up) = tables.direction_at(place);
                tables.march_through(radius, up)
            })
            .collect();
        let [columns, rows] = Self::AGAIN;
        tables.again = (0..columns * rows)
            .map(|index| {
                let sun = (index % columns) as f32 / (columns - 1) as f32 * 2.0 - 1.0;
                let height = (index / columns) as f32 / (rows - 1) as f32;
                tables.scattered_again(air.radius + 0.001 + height * (air.top() - air.radius - 0.002), sun)
            })
            .collect();
        tables
    }

    /// Both tables as layers of one picture.
    pub(crate) fn picture(&self) -> Vec<[f32; 4]> {
        let [columns, rows] = Self::SIZE;
        let again = (0..columns * rows).map(|index| {
            let sun = (index % columns) as f32 / (columns - 1) as f32 * 2.0 - 1.0;
            self.again(sun, (index / columns) as f32 / (rows - 1) as f32)
        });
        self.through.iter().copied().chain(again).map(|light| [light.x, light.y, light.z, 0.0]).collect()
    }

    /// The radius and direction that a place of the table stands for (Bruneton 2008): there are more places where the way
    /// grazes the ground.
    fn direction_at(&self, [x, y]: [f32; 2]) -> (f32, f32) {
        let (ground, top) = (self.air.radius, self.air.top());
        let most = (top * top - ground * ground).sqrt();
        let rho = most * y;
        let radius = (rho * rho + ground * ground).sqrt();
        let (near, far) = (top - radius, rho + most);
        let distance = near + x * (far - near);
        let up = if distance == 0.0 {
            1.0
        } else {
            (most * most - rho * rho - distance * distance) / (2.0 * radius * distance)
        };
        (radius, up.clamp(-1.0, 1.0))
    }

    /// The share of light that comes through on the way out, which doesn't meet the ground.
    fn march_through(&self, radius: f32, up: f32) -> Vec3 {
        const STEPS: usize = 48;
        let top = self.air.top();
        let far = (-radius * up + (radius * radius * (up * up - 1.0) + top * top).max(0.0).sqrt()).max(0.0);
        let mut lost = Vec3::ZERO;
        let mut before = 0.0;
        for step in 1..=STEPS {
            // Short steps where the air is dense.
            let share = step as f32 / STEPS as f32;
            let now = far * share * share;
            let at = (before + now) * 0.5;
            let height = (radius * radius + at * at + 2.0 * radius * at * up).sqrt() - self.air.radius;
            lost += self.air.lost(self.air.dense(height.max(0.0))) * (now - before);
            before = now;
        }
        negative_exp(lost)
    }

    /// The share of light that comes through from outside to a point at this radius, from a direction. The ground is not in
    /// the way here.
    pub(crate) fn through(&self, radius: f32, up: f32) -> Vec3 {
        let (ground, top) = (self.air.radius, self.air.top());
        let most = (top * top - ground * ground).sqrt();
        let rho = (radius * radius - ground * ground).max(0.0).sqrt();
        let distance = (-radius * up + (radius * radius * (up * up - 1.0) + top * top).max(0.0).sqrt()).max(0.0);
        let (near, far) = (top - radius, rho + most);
        sample(&self.through, Self::SIZE, [(distance - near) / (far - near), rho / most])
    }

    /// The light that was scattered more than once. `height` is a share of the air's.
    fn again(&self, sun: f32, height: f32) -> Vec3 {
        sample(&self.again, Self::AGAIN, [sun * 0.5 + 0.5, height])
    }

    /// The light of a sun that reaches a point, when its disc counts as a point.
    fn arriving(&self, radius: f32, sun: f32) -> Vec3 {
        if self.air.way_out(radius, sun).1 { Vec3::ZERO } else { self.through(radius, sun) }
    }

    /// The light that is scattered at least twice at a point, for a sun that scatters 1 / (4 pi) into every direction.
    fn scattered_again(&self, radius: f32, sun: f32) -> Vec3 {
        const DIRECTIONS: usize = 64;
        const STEPS: usize = 20;
        let sun_side = (1.0 - sun * sun).max(0.0).sqrt();
        let (mut second, mut back) = (Vec3::ZERO, Vec3::ZERO);
        for direction in 0..DIRECTIONS {
            let up = 1.0 - (2.0 * direction as f32 + 1.0) / DIRECTIONS as f32;
            let side = (1.0 - up * up).max(0.0).sqrt() * (direction as f32 * 2.399_963).cos();
            let (far, ends_at_ground) = self.air.way_out(radius, up);
            let (mut left, mut light, mut scattered) = (Vec3::ONE, Vec3::ZERO, Vec3::ZERO);
            let length = far / STEPS as f32;
            for step in 0..STEPS {
                let at = (step as f32 + 0.5) * length;
                let here = (radius * radius + at * at + 2.0 * radius * at * up).sqrt();
                let dense = self.air.dense((here - self.air.radius).max(0.0));
                let scatters = self.air.gas * dense.gas + self.air.dust * dense.dust;
                let lost = self.air.lost(dense);
                let passed = negative_exp(lost * length);
                let share = part(scatters, |channel| {
                    let lost = lost.to_array()[channel].max(1e-9);
                    scatters.to_array()[channel] * (1.0 - passed.to_array()[channel]) / lost
                }) * left;
                let sun_here = (radius * sun + at * (up * sun + side * sun_side)) / here;
                light += share * self.arriving(here, sun_here.clamp(-1.0, 1.0)) / (4.0 * std::f32::consts::PI);
                scattered += share;
                left *= passed;
            }
            if ends_at_ground {
                let ground = (radius * sun + far * (up * sun + side * sun_side)) / self.air.radius;
                let arriving = self.arriving(self.air.radius + 0.001, ground.clamp(-1.0, 1.0));
                light += left * arriving * self.air.ground * ground.max(0.0) / std::f32::consts::PI;
            }
            second += light / DIRECTIONS as f32;
            back += scattered / DIRECTIONS as f32;
        }
        part(second, |channel| second.to_array()[channel] / (1.0 - back.to_array()[channel].min(0.98)))
    }

    /// The light that comes from a direction of the sky, for a sun whose light on a white matte surface that faces it is 1
    /// above the air. Suns themselves aren't in it.
    pub(crate) fn sky(&self, way: Vec3, sun: Vec3) -> Vec3 {
        const STEPS: usize = 20;
        let radius = self.air.radius + Self::EYE;
        let (far, ends_at_ground) = self.air.way_out(radius, way.z);
        let facing = way.dot(sun);
        let (gas_phase, dust_phase) =
            (3.0 / 16.0 * (1.0 + facing * facing), std::f32::consts::PI * self.dust_phase(facing));
        let (mut left, mut light, mut before) = (Vec3::ONE, Vec3::ZERO, 0.0);
        for step in 1..=STEPS {
            let share = step as f32 / STEPS as f32;
            let now = far * share * share;
            let (at, length) = ((before + now) * 0.5, now - before);
            before = now;
            let here = (radius * radius + at * at + 2.0 * radius * at * way.z).sqrt();
            let height = (here - self.air.radius).max(0.0);
            let dense = self.air.dense(height);
            let lost = self.air.lost(dense);
            let passed = negative_exp(lost * length);
            let sun_here = ((radius * sun.z + at * facing) / here).clamp(-1.0, 1.0);
            let (gas, dust) = (self.air.gas * dense.gas, self.air.dust * dense.dust);
            let once = (gas * gas_phase + dust * dust_phase) * self.arriving(here, sun_here);
            let share_of_air = height / (self.air.top() - self.air.radius);
            let source = once + (gas + dust) * self.again(sun_here, share_of_air) * std::f32::consts::PI;
            light += part(source, |channel| {
                let lost = lost.to_array()[channel].max(1e-9);
                source.to_array()[channel] * (1.0 - passed.to_array()[channel]) / lost
            }) * left;
            left *= passed;
        }
        if ends_at_ground {
            light += left * self.arriving(radius, sun.z) * self.air.ground * sun.z.max(0.0);
        }
        light
    }

    /// The share of the light of dust that leaves it in a direction, for each part of the sphere: `dust_phase` in
    /// `air.hlsli`.
    fn dust_phase(&self, facing: f32) -> f32 {
        let lobe = |g: f32| {
            (1.0 - g * g) / (4.0 * std::f32::consts::PI * (1.0 + g * g - 2.0 * g * facing).max(1e-6).powf(1.5))
        };
        lobe(self.air.forwards) * (1.0 - self.air.ring) + lobe(self.air.ring_forwards) * self.air.ring
    }
}

fn negative_exp(lost: Vec3) -> Vec3 {
    Vec3::from_array(lost.to_array().map(|lost| (-lost).exp()))
}

/// Another vector whose parts come from their numbers.
fn part(_: Vec3, of: impl Fn(usize) -> f32) -> Vec3 {
    Vec3::new(of(0), of(1), of(2))
}

/// A smooth value from a table, whose first and last places lie on 0 and 1.
fn sample(table: &[Vec3], [columns, rows]: [usize; 2], [x, y]: [f32; 2]) -> Vec3 {
    let place = |share: f32, count: usize| {
        let at = share.clamp(0.0, 1.0) * (count - 1) as f32;
        let first = (at as usize).min(count - 2);
        (first, at - first as f32)
    };
    let ((x, right), (y, below)) = (place(x, columns), place(y, rows));
    let row = |y: usize| table[y * columns + x].lerp(table[y * columns + x + 1], right);
    row(y).lerp(row(y + 1), below)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(height: f32, side: f32) -> Vec3 {
        let (up, along) = height.to_radians().sin_cos();
        let (sine, cosine) = side.to_radians().sin_cos();
        Vec3::new(along * cosine, along * sine, up)
    }

    fn bright(light: Vec3) -> f32 {
        light.dot(Vec3::new(0.2126, 0.7152, 0.0722))
    }

    #[test]
    fn the_sun_gets_weaker_and_redder_towards_the_horizon() {
        let tables = AirTables::new(Air::default());
        let at = |height: f32| tables.through(Air::default().radius + AirTables::EYE, height.to_radians().sin());
        // Straight up, Earth's air lets about 0.9 of the green light through on a clear day.
        assert!((0.8..0.92).contains(&at(90.0).y), "{:?}", at(90.0));
        let red = |light: Vec3| light.x / light.z;
        let heights = [90.0, 40.0, 15.0, 5.0, 1.0];
        for pair in heights.windows(2) {
            let (high, low) = (at(pair[0]), at(pair[1]));
            assert!(bright(low) < bright(high) && red(low) > red(high), "{pair:?}: {high:?} {low:?}");
        }
        assert!(red(at(1.0)) > 20.0, "{:?}", at(1.0));
    }

    #[test]
    fn a_clear_sky_is_blue_and_much_darker_than_a_wall_in_the_sun() {
        let tables = AirTables::new(Air::default());
        let sun = way(45.0, 0.0);
        let zenith = tables.sky(Vec3::Z, sun);
        assert!(zenith.z > 2.0 * zenith.x, "{zenith:?}");
        assert!((0.025..0.1).contains(&bright(zenith)), "{zenith:?}");
        let beside = |apart: f32| bright(tables.sky(way(45.0 + apart, 0.0), sun));
        assert!(beside(1.0) > 2.0 * beside(10.0) && beside(10.0) > beside(40.0), "it is brighter around the sun");
        // After sunset the light stays in the west.
        let gone = way(-4.0, 0.0);
        let (west, east) = (tables.sky(way(3.0, 0.0), gone), tables.sky(way(3.0, 180.0), gone));
        assert!(bright(west) > 4.0 * bright(east) && west.x > west.z, "{west:?} {east:?}");
    }
}
