use std::f32::consts::{PI, TAU};

use ke_jobs::Workers;
use ke_math::Vec3;

use crate::Maps;
use crate::globe::{Globe, angle};
use crate::moon::{Basin, Ground, Moon, Seas};
use crate::noise::{Noise, Random, mix, step};

/// What the ground is like at one place while a moon is made.
#[derive(Clone, Copy, Debug)]
struct Spot {
    /// In kilometres.
    height: f32,
    /// How much of it is lava, 0 to 1.
    sea: f32,
    /// How much fresh rock lies on it. No upper limit.
    fresh: f32,
}

#[derive(Clone, Copy, Debug)]
struct Crater {
    at: Vec3,
    /// In kilometres.
    radius: f32,
    /// How much later impacts have worn it down, 0 to 1.
    wear: f32,
    seed: u32,
}

/// A basin after its impact, and how high the lava will stand in it.
struct Bowl {
    at: Vec3,
    radius: f32,
    level: f32,
    seed: u32,
}

impl Moon {
    /// Makes the maps, `rows` high and twice as wide.
    pub fn build(&self, workers: &Workers, rows: usize) -> Maps {
        let mut work =
            Work { moon: self, workers, spots: Globe::new(rows * 2, Spot { height: 0.0, sea: 0.0, fresh: 0.0 }) };
        let noise = Noise(self.seed);
        let crust = self.crust;
        work.spots.change(workers, |p, spot| {
            spot.height = crust * (1.6 * noise.octaves(p * 1.7, 3, 0.55) + 0.35 * noise.octaves(p * 14.0, 5, 0.6));
        });
        let mut random = Random::new(self.seed.into());
        let (old, young) = work.shower(&mut random);
        // The giant impacts came while small ones still fell: some craters lie under their debris, more on top.
        let (oldest, old) = old.split_at(old.len() * 2 / 5);
        work.strike(oldest);
        if let Some(seas) = &self.seas {
            let bowls = work.basins(seas, &mut random);
            work.strike(old);
            work.flood(seas, &bowls);
        } else {
            work.strike(old);
        }
        work.strike(&young);
        work.rays(&young, &mut random);
        work.paint()
    }
}

struct Work<'a> {
    moon: &'a Moon,
    workers: &'a Workers,
    spots: Globe<Spot>,
}

impl Work<'_> {
    /// All craters from the oldest to the youngest, cut where the seas set.
    fn shower(&self, random: &mut Random) -> (Vec<Crater>, Vec<Crater>) {
        let craters = &self.moon.craters;
        let texel = PI * self.moon.radius / self.spots.height as f32;
        let smallest = (3.0 * texel).min(20.0);
        let count = craters.count as f32 * (20.0 / smallest).powf(1.9);
        let mut shower = |count: f32, wear: [f32; 2]| -> Vec<Crater> {
            let count = count as usize;
            (0..count)
                .map(|index| {
                    let age = 1.0 - index as f32 / count.max(1) as f32;
                    let mut diameter = smallest * (1.0 - random.unit()).powf(-1.0 / 1.9);
                    if diameter > craters.largest {
                        diameter = smallest * (1.0 - random.unit()).powf(-0.4).min(8.0);
                    }
                    let wear = (wear[0] + (wear[1] - wear[0]) * age + random.between(-0.2, 0.2)).clamp(0.0, 0.95);
                    // Small craters wear down faster than large ones.
                    let wear = wear.powf((diameter / 40.0).clamp(0.7, 1.5));
                    let seed = mix(random.unit().to_bits().into()) as u32;
                    Crater { at: random.direction(), radius: diameter / 2.0, wear, seed }
                })
                .collect()
        };
        let old = shower(count * (1.0 - craters.young), [0.25, 0.95]);
        let mut young = shower(count * craters.young, [0.0, 0.35]);
        // The ones with rays are the last to fall. A few of the right size exist in any shower.
        let bright = young.iter().enumerate().filter(|(_, c)| (12.0..60.0).contains(&c.radius)).map(|(i, _)| i);
        let bright: Vec<usize> = bright.take(craters.rays as usize).collect();
        let mut last: Vec<Crater> = bright.iter().rev().map(|index| young.remove(*index)).collect();
        for crater in &mut last {
            crater.wear = 0.0;
        }
        young.extend(last);
        (old, young)
    }

    fn strike(&mut self, craters: &[Crater]) {
        for crater in craters {
            self.dig(crater, crater.radius > 90.0);
        }
    }

    /// Digs one crater, or a basin with several rings, and returns how high its floor and its rim are.
    fn dig(&mut self, crater: &Crater, basin: bool) -> [f32; 2] {
        let diameter = crater.radius * 2.0;
        let reach = crater.radius / self.moon.radius;
        // Where gravity is weaker, bowls stay bowls up to a larger size.
        let bowls_to = (15.0 * 1737.0 / self.moon.radius).min(60.0);
        let (depth, rim) = if diameter < bowls_to {
            (0.19 * diameter, 0.036 * diameter)
        } else {
            let grown = diameter / bowls_to;
            (0.19 * bowls_to * grown.powf(0.32), 0.036 * bowls_to * grown.powf(0.42))
        };
        let (depth, rim) = (depth * (1.0 - 0.75 * crater.wear), rim * (1.0 - 0.85 * crater.wear));
        let [east, north] = frame(crater.at);
        let ground = (0..16)
            .map(|k| {
                let (sin, cos) = (k as f32 / 16.0 * TAU).sin_cos();
                let p = crater.at + (east * cos + north * sin) * (reach * 1.15);
                self.spots.nearest(p.normalize()).height
            })
            .sum::<f32>()
            / 16.0;
        let noise = Noise(crater.seed);
        let flat = if diameter < bowls_to { 0.0 } else { step(bowls_to, 8.0 * bowls_to, diameter) * 0.22 + 0.38 };
        let peak = if basin { 0.0 } else { step(1.3 * bowls_to, 2.5 * bowls_to, diameter) * (1.0 - crater.wear) };
        let grain = 1.0 / reach;
        let details = if reach * (self.spots.height as f32) < 25.0 { 1 } else { 3 };
        self.spots.around(self.workers, crater.at, (reach * 3.2).min(PI), |p, spot| {
            let around = (p - crater.at).normalize_or_zero();
            let bent = if basin {
                0.55 * noise.octaves(around * 1.3 + p * 1.6, 3, 0.45)
            } else {
                0.09 * noise.at(around * 1.7) + 0.05 * noise.at(around * 5.0)
            };
            // Later impacts broke down the rim of a basin here and there.
            let rim = if basin { rim * step(-0.45, 0.55, noise.octaves(around * 2.6, 3, 0.6)) } else { rim };
            let t = angle(p, crater.at) / reach * (1.0 + bent);
            let rough = noise.octaves(p * (grain * 2.5), details, 0.55);
            if t < 1.0 {
                let bowl = if flat > 0.0 {
                    let wall = ((t - flat) / (1.0 - flat)).clamp(0.0, 1.0);
                    // The wall has slid down in steps.
                    let steps = 0.075 * (1.0 - crater.wear) * (wall * TAU * 2.5 + 2.0 * rough).sin();
                    wall.powf(1.25) + steps * (wall * (1.0 - wall) * 4.0)
                } else {
                    t.powf(2.2)
                };
                let worn = step(0.0, 1.0, t);
                let mut z = -depth + (depth + rim) * (bowl + (worn - bowl) * crater.wear * 0.8);
                z += if basin { 0.45 } else { 0.05 } * depth * rough * (1.0 - t);
                let hills = (p - crater.at).length() / reach + 0.12 * noise.octaves(p * (grain * 5.0), 2, 0.6);
                z += peak * depth * 0.5 * (1.0 - hills / 0.22).max(0.0).powf(0.8);
                if basin {
                    z += 0.18 * depth * (-((t - 0.62) / 0.06).powi(2)).exp() * (0.6 + rough);
                }
                let new = ground + 0.1 * (spot.height - ground) + z;
                let edge = step(0.88, 1.0, t);
                spot.height = new + (spot.height + rim - new) * edge;
                spot.sea *= 0.7 + 0.3 * edge;
            } else {
                let far = 1.0 - step(1.4, 3.1, t);
                let mut debris = rim * t.powf(-3.0) * far * (1.0 + 1.3 * rough);
                if basin {
                    debris += 0.4 * rim * (-((t - 1.45) / 0.05).powi(2)).exp() * (0.6 + rough);
                }
                spot.height += debris;
            }
        });
        [ground - depth, ground + rim]
    }

    fn basins(&mut self, seas: &Seas, random: &mut Random) -> Vec<Bowl> {
        let mut basins = seas.basins.clone();
        basins.sort_by(|a, b| b.diameter.total_cmp(&a.diameter));
        let place = |basin: &Basin| {
            let [latitude, longitude] = basin.at.map(f32::to_radians);
            let (sin, cos) = latitude.sin_cos();
            Vec3::new(cos * longitude.cos(), cos * longitude.sin(), sin)
        };
        // Where many giants fell, the crust is thin and the ground between them low.
        let dents: Vec<(Vec3, f32)> = basins.iter().map(|b| (place(b), b.diameter * b.filled)).collect();
        let radius = self.moon.radius;
        self.spots.change(self.workers, |p, spot| {
            let dent = |(at, width): &(Vec3, f32)| (-(angle(p, *at) * radius / width.max(1.0)).powi(2)).exp();
            spot.height -= 1.6 * dents.iter().map(dent).sum::<f32>().min(1.5);
        });
        let mut bowls = Vec::with_capacity(basins.len());
        for basin in basins {
            let at = place(&basin);
            let seed = mix(random.unit().to_bits().into()) as u32;
            let radius = basin.diameter / 2.0;
            let [floor, rim] = self.dig(&Crater { at, radius, wear: 0.35, seed }, true);
            bowls.push(Bowl { at, radius, level: floor + (rim - floor) * basin.filled, seed });
        }
        bowls
    }

    fn flood(&mut self, seas: &Seas, bowls: &[Bowl]) {
        let radius = self.moon.radius;
        let noise = Noise(self.moon.seed ^ 0x5EA);
        let low = self.moon.crust * (seas.spread * 1.4 - 1.5);
        self.spots.change(self.workers, |p, spot| {
            let ridges = noise.crests(noise.bend(p, 3.0, 0.15, 2) * 5.0, 2, 0.5).powi(6);
            let mut near = 0.0_f32;
            let mut level = f32::NEG_INFINITY;
            for bowl in bowls {
                let t = angle(p, bowl.at) * radius / bowl.radius;
                if t < 3.0 {
                    let t = t * (1.0 + 0.8 * Noise(bowl.seed).octaves(p * 2.2, 4, 0.5));
                    near += 1.0 - step(0.6, 2.4, t);
                    level = level.max(bowl.level - 1.6 * (t - 0.9).max(0.0));
                }
            }
            // Between and around the basins some came up through cracks.
            if near > 0.4 {
                let heat = near.min(1.3) + 1.1 * noise.octaves(p * 3.1, 4, 0.5);
                level = level.max(low + 2.2 * (heat - 0.9).min(0.6));
            }
            let sea = step(-0.12, 0.15, level - spot.height);
            if sea > 0.0 {
                // Lava buries what is small and lets the rims of large craters look out.
                let plain = level + 0.12 * ridges;
                spot.height += (plain - spot.height) * sea;
                spot.sea = sea;
            }
        });
    }

    fn rays(&mut self, young: &[Crater], random: &mut Random) {
        let bright = young.len().saturating_sub(self.moon.craters.rays as usize);
        for (index, crater) in young.iter().enumerate() {
            let large = index >= bright;
            let freshness = if large { random.between(0.25, 1.0).powf(1.3) } else { random.unit().powi(5) * 0.9 };
            if freshness > 0.03 {
                self.splash(crater, freshness, large, random);
            }
        }
    }

    /// Throws fresh rock around a crater, for large ones in rays.
    fn splash(&mut self, crater: &Crater, freshness: f32, large: bool, random: &mut Random) {
        struct Ray {
            toward: f32,
            length: f32,
            width: f32,
            strength: f32,
        }
        let reach = crater.radius / self.moon.radius;
        let longest = if large { 7.0 + 15.0 * freshness * freshness } else { 5.0 };
        let count = if large { 9 + (random.unit() * 16.0) as usize } else { 0 };
        let rays: Vec<Ray> = (0..count)
            .map(|_| Ray {
                toward: random.between(-PI, PI),
                length: longest * random.between(0.25, 1.0),
                width: random.between(0.05, 0.3),
                strength: random.between(0.3, 1.0),
            })
            .collect();
        // Many hit at a slant and left one side without rays.
        let (blank, blank_width) = (random.between(-PI, PI), random.between(-0.2, 1.1));
        let [east, north] = frame(crater.at);
        let noise = Noise(crater.seed ^ 0xF1E5);
        self.spots.around(self.workers, crater.at, (reach * longest).min(PI * 0.9), |p, spot| {
            let t = angle(p, crater.at) / reach;
            let around = (p - crater.at).normalize_or_zero();
            let toward = around.dot(north).atan2(around.dot(east));
            let apart = |a: f32| (toward - a + PI).rem_euclid(TAU) - PI;
            let clumps = noise.octaves(p * (1.4 / reach), 4, 0.65);
            let spikes = 0.5 + 0.9 * noise.at(around * 6.0) + 0.5 * clumps;
            let side = step(blank_width - 0.25, blank_width + 0.25, apart(blank).abs());
            let fade = 1.0 - step(longest * 0.5, longest, t);
            let mut fresh = if t < 1.0 {
                0.55 + 0.4 * step(0.5, 0.95, t)
            } else {
                let apron = (-(t - 1.0) * 1.5).exp();
                apron + 0.5 * side * fade * (-(t - 1.0) * 0.45).exp() * spikes.max(0.0)
            };
            if t > 1.0 {
                for ray in &rays {
                    let off = apart(ray.toward + 0.10 * noise.at(p * (0.25 / reach)));
                    if off.abs() > 1.0 {
                        continue;
                    }
                    let wide = ray.width * (1.0 + 0.16 * t);
                    let across = (-(t * off / wide).powi(2)).exp();
                    let along = (1.0 - step(ray.length * 0.35, ray.length, t)) * step(0.9, 2.0, t);
                    fresh += side * across * along * ray.strength * (0.55 + 1.1 * clumps).max(0.0) / (1.0 + 0.05 * t);
                }
            }
            spot.fresh += fresh * freshness;
        });
    }

    fn paint(self) -> Maps {
        let Moon { seed, radius, highlands, craters, .. } = self.moon;
        let noise = Noise(seed ^ 0xC010);
        let rows = self.spots.height;
        let spots = &self.spots;
        let texel = PI / rows as f32;
        let two = |ground: &Ground, share: f32| {
            let [a, b] = [ground.color, ground.other].map(Vec3::from_array);
            a + (b - a) * share
        };
        let mut colors = Globe::new(rows, Vec3::ZERO);
        colors.change(self.workers, |p, color| {
            let spot = spots.nearest(p);
            let [east, north] = frame(p);
            let rise = |side: Vec3| {
                let [a, b] = [p + side * texel, p - side * texel].map(|p| spots.nearest(p.normalize()).height);
                (a - b) / (2.0 * texel * radius)
            };
            let slope = rise(east).hypot(rise(north));
            let fine = noise.octaves(p * 38.0, 5, 0.7);
            let wide = noise.octaves(noise.bend(p, 2.0, 0.4, 3) * 2.4, 6, 0.68);
            let blots = noise.octaves(p * 9.0 + Vec3::splat(3.0), 5, 0.75);
            let kind = step(-0.3, 0.35, wide + 0.25 * fine);
            let mut ground = two(highlands, kind) * (1.0 + 0.30 * fine + 0.45 * blots);
            if let Some(seas) = &self.moon.seas {
                // Every flow has its own colour and ends in lobes.
                let bent = noise.bend(p, 5.0, 0.16, 4);
                let flow = |scale: f32| {
                    let n = noise.octaves(bent * scale + Vec3::splat(scale), 2, 0.4);
                    step(-0.09, 0.05, n) + step(0.13, 0.3, n)
                };
                let share = (flow(3.1) * 0.55 + flow(6.7) * 0.45) / 2.0;
                // Impacts carry some dust of the highlands over the coasts.
                let lava = two(&seas.ground, share) * (1.0 + 0.2 * fine + 0.25 * blots);
                let lava = lava + (ground - lava) * (0.3 * step(0.1, 0.5, 0.25 + blots + 0.5 * wide));
                let mixed = (spot.sea + 0.5 * fine * (spot.sea * (1.0 - spot.sea) * 4.0)).clamp(0.0, 1.0);
                ground = ground + (lava - ground) * mixed;
            }
            // Dust slides off slopes and bares what is below.
            let bare = spot.fresh + 0.35 * step(0.15, 0.6, slope);
            let shown = 1.0 - (-0.95 * bare).exp();
            let fresh = Vec3::from_array(craters.fresh) * (1.0 + 0.25 * fine);
            *color = ground + (fresh - ground) * (shown * 0.85);
        });
        Maps::halved(rows, &colors.values, &self.spots.values.iter().map(|spot| spot.height).collect::<Vec<_>>())
    }
}

/// East and north at a place.
fn frame(at: Vec3) -> [Vec3; 2] {
    let east = if at.z.abs() > 0.9999 { Vec3::new(0.0, 1.0, 0.0) } else { Vec3::new(-at.y, at.x, 0.0).normalize() };
    [east, at.cross(east)]
}
