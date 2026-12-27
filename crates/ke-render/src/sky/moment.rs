use ke_math::{Vec2, Vec3};

use super::air::AirTables;
use super::content::{AreaSky, Planet};
use super::course::Course;
use crate::AreaLight;

/// The sky over an area, with all that doesn't change with the time.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub(crate) sky: AreaSky,
    pub(crate) planet: Planet,
    pub(crate) air: Option<AirTables>,
    course: Course,
    /// The light of a yellow star at 45 degrees through this air, as bright as 1. It counts as white, as for a camera that is
    /// set to daylight.
    white: Vec3,
    /// The hour that the original shows, and the light on level ground then.
    shown: f32,
    shown_light: Vec3,
}

/// Something that lights the air: a sun or a moon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Source {
    /// The way to it, of length 1. It looks a little higher than it stands, because air bends light.
    pub(crate) way: Vec3,
    /// Half its width, in radians.
    pub(crate) radius: f32,
    /// Its light above the air on a white wall that faces it.
    pub(crate) light: Vec3,
}

/// Something that lights the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Luminary {
    /// The way to it, of length 1.
    pub way: Vec3,
    /// What a white matte surface that faces it gives back of its light. Nothing when it has set.
    pub light: Vec3,
    /// Half its width, in radians: how soft the edges of shadows are.
    pub radius: f32,
}

/// The light of a sky on the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkyLight {
    /// The two brightest suns or moons, without those that have set.
    pub suns: [Luminary; 2],
    /// What a white matte surface that faces up gets from everywhere but the discs of the suns.
    pub above: Vec3,
    /// The light from every direction, in the first nine spherical harmonics: `harmonics` in `probes.hlsli`.
    pub around: [Vec3; 9],
}

/// The sky at a time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moment {
    pub(crate) hour: f32,
    /// The suns, then the moons. Those that aren't there have no light.
    pub(crate) sources: [Source; Self::SOURCES],
    pub(crate) light: SkyLight,
    /// The light of the two suns that arrives at the ground.
    pub(crate) arriving: [Vec3; 2],
    /// By how much everything in the sky is brighter than it really is, because an eye gets used to the dark.
    pub(crate) gain: f32,
    pub(crate) pole: Vec3,
}

impl Place {
    /// `light` says where the sun stood when the lightmaps were made.
    pub(crate) fn new(sky: AreaSky, planet: Planet, light: &AreaLight) -> Self {
        let sun = sky.sun.map(|sun| (sun.direction, sun.height));
        let (direction, height) = sun.or(light.sun.map(|sun| (sun.direction, sun.height))).unwrap_or((0.0, 45.0));
        let (course, shown) = Course::through(planet.latitude, planet.season, direction, height, sky.is_morning);
        let air = planet.air.map(AirTables::new);
        let white = air.as_ref().map_or(Vec3::ONE, |air| {
            let through = air.through(air.air.radius + AirTables::EYE, std::f32::consts::FRAC_1_SQRT_2);
            through / brightness(through)
        });
        let mut place = Self { air, sky, planet, course, white, shown, shown_light: Vec3::ONE };
        place.shown_light = place.moment(shown).light.on_level_ground().max(Vec3::splat(1e-4));
        place
    }

    /// The hour that it is in the area when nothing else decides it.
    pub(crate) fn hour(&self) -> f32 {
        self.sky.hour.unwrap_or(self.shown)
    }

    /// How bright and of which colour the light on level ground is, compared with the time that the original shows.
    pub(crate) fn land_light(&self, moment: &Moment) -> Vec3 {
        let (now, then) = (moment.light.on_level_ground(), self.shown_light);
        Vec3::new(now.x / then.x, now.y / then.y, now.z / then.z)
    }

    /// The sky at an hour.
    pub(crate) fn moment(&self, hour: f32) -> Moment {
        let suns = self.planet.suns.iter().map(|star| {
            let way = self.lift(self.course.way(hour, Vec2::new(star.ahead, star.aside)));
            Source { way, radius: looks(star.width, way), light: color_of(star.temperature) * star.light }
        });
        let sun = self.course.way(hour, Vec2::ZERO);
        let moons = self.planet.moons.iter().map(|moon| {
            let way = self.course.way(hour, Vec2::new(moon.ahead, moon.aside));
            // The share of its face that is lit, and rock throws back most of the light when the sun is behind the eye.
            let lit = (0.5 - 0.5 * way.dot(sun)).powf(1.8);
            let way = self.lift(way);
            Source { way, radius: looks(moon.width, way), light: moon.color * (moon.light * lit) }
        });
        let none = Source { way: Vec3::Z, radius: 0.004, light: Vec3::ZERO };
        let mut sources = [none; Self::SOURCES];
        sources.iter_mut().zip(suns.take(2)).for_each(|(place, sun)| *place = sun);
        sources[2..].iter_mut().zip(moons.take(2)).for_each(|(place, moon)| *place = moon);

        for source in &mut sources {
            let Vec3 { x, y, z } = source.light;
            source.light = Vec3::new(x / self.white.x, y / self.white.y, z / self.white.z);
        }

        let mut light = self.light(&sources);
        let gain = gain(brightness(light.on_level_ground()) + 1.3 * self.beside(&sources));
        for sun in &mut light.suns {
            sun.light *= gain;
        }
        light.above *= gain;
        light.around = light.around.map(|part| part * gain);
        for source in &mut sources {
            source.light *= gain;
        }
        let arriving = [self.arriving(&sources[0]), self.arriving(&sources[1])];
        Moment { hour, sources, light, arriving, gain, pole: self.course.pole() }
    }

    const SOURCES: usize = Moment::SOURCES;

    /// How bright the sky is beside the suns and moons. When they are low, an eye that looks that way gets used to the sky
    /// rather than to the ground.
    fn beside(&self, sources: &[Source; Self::SOURCES]) -> f32 {
        let Some(air) = &self.air else { return 0.0 };
        let lights = sources.iter().map(|source| {
            let level = Vec2::from_angle(source.way.truncate().to_angle() + 10.0_f32.to_radians());
            let (up, along) = source.way.z.asin().max(8.0_f32.to_radians()).sin_cos();
            let light = air.sky((level * along).extend(up), source.way);
            let high = ((source.way.z.asin().to_degrees() + 8.0) / 7.0).clamp(0.0, 1.0);
            brightness(light * source.light) * high * high
        });
        // In deep twilight only a thin band still shines, and the ground would get darker as the band gets brighter.
        lights.sum::<f32>() * self.planet.sky
    }

    /// The light on the ground.
    fn light(&self, sources: &[Source; Self::SOURCES]) -> SkyLight {
        let mut suns =
            sources.map(|source| Luminary { way: source.way, light: self.arriving(&source), radius: source.radius });
        suns.sort_by(|a, b| brightness(b.light).total_cmp(&brightness(a.light)));
        let mut around = [Vec3::ZERO; 9];
        if let Some(air) = &self.air {
            // What is a thousand times weaker than another light shows nowhere.
            let strength = |source: &Source| {
                let high = source.way.z.asin().to_degrees();
                brightness(source.light) * 10.0_f32.powf((high * 0.35).clamp(-8.0, 0.0))
            };
            let most = sources.iter().map(strength).fold(0.0, f32::max);
            for source in sources.iter().filter(|source| strength(source) > most * 1e-3) {
                const DIRECTIONS: usize = 96;
                for index in 0..DIRECTIONS {
                    let up = 1.0 - (2.0 * index as f32 + 1.0) / DIRECTIONS as f32;
                    let way = (Vec2::from_angle(index as f32 * 2.399_963) * (1.0 - up * up).sqrt()).extend(up);
                    let light = air.sky(way, source.way);
                    let light = light * source.light;
                    let part = self.planet.sky * 4.0 * std::f32::consts::PI / DIRECTIONS as f32;
                    for (sum, basis) in around.iter_mut().zip(harmonics(way)) {
                        *sum += light * (basis * part);
                    }
                }
            }
        }
        let [first, second, ..] = suns;
        SkyLight { suns: [first, second], above: facing_up(&around), around }
    }

    /// The light of a source that arrives at the ground.
    fn arriving(&self, source: &Source) -> Vec3 {
        let height = source.way.z.asin();
        // The share of the disc that is above the horizon.
        let over = (height / source.radius).clamp(-1.0, 1.0);
        let share = 0.5 + (over * (1.0 - over * over).sqrt() + over.asin()) / std::f32::consts::PI;
        if share <= 0.0 {
            return Vec3::ZERO;
        }
        let Some(air) = &self.air else { return source.light * share };
        // The middle of what can be seen of it.
        let middle = height.max((height + source.radius) * 0.5);
        let through = air.through(air.air.radius + AirTables::EYE, middle.sin());
        source.light * through * share
    }

    /// Where something is seen that stands in this direction (Saemundsson 1986).
    fn lift(&self, way: Vec3) -> Vec3 {
        let height = way.z.clamp(-1.0, 1.0).asin();
        let degrees = height.to_degrees();
        let lift =
            self.bends() * (1.02 / 60.0) / (degrees + 10.3 / (degrees + 5.11).max(0.5)).to_radians().tan().max(0.02);
        // What is far below the horizon is seen by nobody.
        let lift = lift * ((degrees + 3.0) / 2.0).clamp(0.0, 1.0);
        let (up, level) = (height + lift.to_radians()).sin_cos();
        (way.truncate().normalize_or_zero() * level).extend(up).normalize()
    }

    /// How much the air bends light, compared with Earth's.
    pub(crate) fn bends(&self) -> f32 {
        self.air.as_ref().map_or(0.0, |air| (air.air.gas.y / 0.01356).min(2.0))
    }
}

impl SkyLight {
    /// What a white matte surface that faces up gives back of all light.
    fn on_level_ground(&self) -> Vec3 {
        self.above + self.suns.iter().map(|sun| sun.light * sun.way.z.max(0.0)).sum::<Vec3>()
    }
}

impl Moment {
    /// Two suns and two moons.
    pub(crate) const SOURCES: usize = 4;
}

/// Half the width of something in the sky, in radians. To everybody it looks larger near the horizon, though a lens shows no
/// such thing.
fn looks(width: f32, way: Vec3) -> f32 {
    let high = (way.z.asin().to_degrees() / 25.0).clamp(0.0, 1.0);
    let low = 1.0 - high * high * (3.0 - 2.0 * high);
    (width * 0.5).to_radians() * (1.0 + 0.5 * low)
}

/// How bright a colour of light looks.
fn brightness(light: Vec3) -> f32 {
    light.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// By how much an eye makes up for darkness. From day to a night with a moon the light falls to less than a hundred
/// thousandth. A picture shows about a twentieth.
fn gain(level: f32) -> f32 {
    /// A bright day. More light than that looks like more.
    const DAY: f32 = 0.7;
    /// The light of the stars alone.
    const STARS: f32 = 3e-8;
    ((level + STARS) / DAY).min(1.0).powf(-0.72)
}

/// The colour of the light of a star, next to that of one with 5800 K, as bright as white (Planck).
fn color_of(temperature: f32) -> Vec3 {
    let light = |micrometres: f32| {
        let at = |temperature: f32| ((14_388.0 / (micrometres * temperature)).exp() - 1.0).recip();
        at(temperature) / at(5800.0)
    };
    let color = Vec3::new(light(0.61), light(0.55), light(0.465));
    color / brightness(color)
}

/// The first nine spherical harmonics, in the order of `probes.hlsli`.
fn harmonics(way: Vec3) -> [f32; 9] {
    let Vec3 { x, y, z } = way;
    [
        0.282_095,
        0.488_603 * y,
        0.488_603 * z,
        0.488_603 * x,
        1.092_548 * x * y,
        1.092_548 * y * z,
        0.315_392 * (3.0 * z * z - 1.0),
        1.092_548 * x * z,
        0.546_274 * (x * x - y * y),
    ]
}

/// What a white matte surface that faces up gives back.
fn facing_up(around: &[Vec3; 9]) -> Vec3 {
    let basis = harmonics(Vec3::Z);
    (around[0] * basis[0] + around[2] * (basis[2] * 2.0 / 3.0) + around[6] * (basis[6] * 0.25)).max(Vec3::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::air::Air;
    use crate::sky::content::{Moon, Star};

    fn place() -> Place {
        let planet = Planet {
            suns: vec![Star::default()],
            moons: vec![Moon::default()],
            air: Some(Air::default()),
            latitude: 35.0,
            season: 10.0,
            ..Planet::default()
        };
        Place::new(AreaSky::default(), planet, &AreaLight::default())
    }

    fn ground(moment: &Moment) -> f32 {
        brightness(moment.light.on_level_ground())
    }

    #[test]
    fn a_day_goes_by_without_a_jump() {
        let place = place();
        // Each step is three minutes.
        let moments: Vec<Moment> = (0..480).map(|step| place.moment(step as f32 * 0.05)).collect();
        for pair in moments.windows(2) {
            let [before, after] = [ground(&pair[0]), ground(&pair[1])];
            assert!((after - before).abs() < 0.35 * before + 1e-4, "{before} became {after} at {}", pair[1].hour);
        }
        let at = |hour: usize| ground(&moments[hour * 20]);
        assert!(at(12) > 0.6 && at(0) < 0.06 && at(0) > 0.005, "{} at noon, {} at midnight", at(12), at(0));
    }

    #[test]
    fn a_sun_that_has_set_gives_no_light_and_the_moon_takes_over() {
        let place = place();
        let night = place.moment(0.0);
        assert!(night.light.suns[0].way.z > 0.5, "the full moon stands high at midnight: {:?}", night.light.suns[0]);
        assert_eq!(night.light.suns[1].light, Vec3::ZERO);
        let day = place.moment(12.0);
        assert_eq!(day.light.suns[0].radius, (0.265_f32).to_radians());
    }

    #[test]
    fn cooler_stars_are_redder() {
        assert!((color_of(5800.0) - Vec3::ONE).abs().max_element() < 1e-3);
        let (red, orange) = (color_of(3300.0), color_of(4800.0));
        assert!(red.x / red.z > orange.x / orange.z && orange.x > orange.z, "{red:?} {orange:?}");
    }
}
