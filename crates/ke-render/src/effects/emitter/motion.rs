use ke_formats::model::EmitterFlags;
use ke_math::Vec3;
use ke_math::real::pow;

use super::{Emitter, EmitterInput, EmitterValues, Particle, Stage};
use crate::effects::place::{turn_from_z, unit};
use crate::effects::random::whole;
use crate::effects::{Hit, Placement, STEP, Surroundings};

/// How quickly things fall, in metres per second and second. The mass of an emitter multiplies it.
pub(super) const FALL: f32 = 9.81;

/// Below the square of this speed a particle that bounces comes to rest.
const SLOW: f32 = 0.5;

impl Emitter {
    /// Moves the particles (K1 0x00494d40).
    pub(super) fn travel(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) {
        if !self.has(EmitterFlags::POINT_TO_POINT) {
            self.move_freely(input, around);
        } else if let Some(target) = &input.target {
            let aim = target.position + self.beside_target(input.values.target_size);
            if self.has(EmitterFlags::POINT_TO_POINT_CURVE) {
                self.move_along_curve(input, around, target, aim);
            } else {
                self.move_by_pull(input, around, aim);
            }
        }
    }

    /// Straight on, with wind and gravity (K1 0x00492450).
    fn move_freely(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) {
        /// With as many particles as this, the wind of one also moves the five after it.
        const MANY: usize = 50;

        let values = input.values;
        let carriers = self.carriers(input);
        let [blown, bounces, moves, follows, follows_part] = [
            EmitterFlags::AFFECTED_BY_WIND,
            EmitterFlags::BOUNCE,
            EmitterFlags::INHERIT,
            EmitterFlags::INHERIT_LOCAL,
            EmitterFlags::INHERIT_PART,
        ]
        .map(|flag| self.has(flag));
        let chunk_size = if self.node.chunk.is_some() { values.size.start[0] } else { 0.0 };
        let many = self.particles().count() >= MANY;
        let mut wind = Vec3::ZERO;
        for (index, particle) in living(&mut self.particles).enumerate() {
            if particle.rests {
                continue;
            }
            let from = particle.now.position;
            let mut start = from;
            if moves {
                start = carriers.emitter.carry(&carriers.emitter_before, start);
                particle.velocity = carriers.emitter.turn_since(&carriers.emitter_before) * particle.velocity;
            } else if follows {
                let moved = carriers.owner.position - carriers.before.position;
                start += moved;
                particle.now.tail += moved;
            }
            if follows_part {
                let moved = carriers.emitter.position - carriers.before.position;
                start += moved;
                particle.now.tail += moved;
            }
            particle.now.position = start + particle.velocity * STEP + particle.take_push();
            if blown {
                if !many || index % 6 == 0 {
                    wind = around.wind.during(start, STEP);
                }
                particle.now.position += wind;
            }
            particle.velocity.z -= STEP * values.mass * FALL;
            if bounces && let Some(hit) = around.surfaces.first_hit(from, particle.now.position) {
                particle.bounce(&hit, values.bounce, chunk_size);
            }
        }
        if follows {
            self.carrier = input.owner;
        } else if follows_part {
            self.carrier = input.place;
        }
    }

    /// Pulled towards the target. A particle that comes near enough dies (K1 0x00493ae0).
    fn move_by_pull(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>, aim: Vec3) {
        let values = input.values;
        let carriers = self.carriers(input);
        let near = values.threshold * values.threshold;
        let kept = pow(values.drag.into(), STEP.into()) as f32;
        let flags = self.node.flags;
        let is_chunk = self.node.chunk.is_some();
        for particle in living(&mut self.particles) {
            let from = particle.now.position;
            let start = carriers.start(particle, flags);
            let mut next = start + particle.velocity * STEP;
            if flags.contains(EmitterFlags::AFFECTED_BY_WIND) {
                next += around.wind.during(start, STEP);
            }
            let way = aim - start;
            if way.length_squared() <= near {
                particle.now.age = values.life;
                // The others wait for the next step, and what they follow isn't noted either.
                return;
            }
            let pull = unit(way) * (values.pull * STEP);
            particle.velocity = particle.velocity * kept + pull;
            next += pull * STEP;
            if let Some(direction) = (next - start).try_normalize() {
                particle.facing = direction;
            }
            if nearest_on_way(start, next, aim).distance_squared(aim) <= near {
                particle.now.age = values.life;
            }
            particle.now.position = next + particle.take_push();
            particle.velocity.z -= STEP * values.mass * FALL;
            particle.bounce_on_way(from, values, flags, is_chunk, around);
        }
        if self.has(EmitterFlags::INHERIT_LOCAL) {
            self.carrier = input.owner;
        } else if self.has(EmitterFlags::INHERIT_PART) {
            self.carrier = Placement { position: input.place.position, turn: input.owner.turn };
        }
    }

    /// Along a curve that leaves the emitter by its Z axis and reaches the target along that one's Z axis. At first a
    /// particle flies freely; the older it gets, the closer it keeps to the curve (K1 0x00492ea0).
    fn move_along_curve(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>, target: &Placement, aim: Vec3) {
        let values = input.values;
        let carriers = self.carriers(input);
        let start_of_curve = input.place.position;
        let leaves = start_of_curve + input.place.z_axis() * values.curve[0];
        let arrives = aim + target.z_axis() * values.curve[1];
        let flags = self.node.flags;
        let is_chunk = self.node.chunk.is_some();
        for particle in living(&mut self.particles) {
            let from = particle.now.position;
            let mut start = from;
            if flags.contains(EmitterFlags::INHERIT) {
                start = carriers.start(particle, EmitterFlags::INHERIT);
            }
            let mut free = start + particle.velocity * STEP;
            if flags.contains(EmitterFlags::AFFECTED_BY_WIND) {
                free += around.wind.during(start, STEP);
            }
            let share = (particle.now.age / values.life).min(1.0);
            let on_curve = bezier(start_of_curve, leaves, arrives, aim, share);
            let closeness = pow((share * share * share).into(), values.combine_time.into()) as f32;
            particle.now.position = on_curve * closeness + free * (1.0 - closeness) + particle.take_push();
            particle.velocity.z -= STEP * values.mass * FALL;
            particle.bounce_on_way(from, values, flags, is_chunk, around);
        }
    }

    /// How far a particle aims beside the target, along each axis.
    fn beside_target(&mut self, size: f32) -> Vec3 {
        if size == 0.0 {
            return Vec3::ZERO;
        }
        beside(size, &mut self.random)
    }

    fn carriers(&self, input: &EmitterInput<'_>) -> Carriers {
        Carriers { emitter: input.place, emitter_before: self.previous, owner: input.owner, before: self.carrier }
    }
}

/// What a particle can move along with.
struct Carriers {
    emitter: Placement,
    emitter_before: Placement,
    owner: Placement,
    /// Where the owner, or the emitter for `INHERIT_PART`, was in the step before.
    before: Placement,
}

impl Carriers {
    /// Where a particle starts from that also turns with what it follows.
    fn start(&self, particle: &mut Particle, flags: EmitterFlags) -> Vec3 {
        let mut start = particle.now.position;
        if flags.contains(EmitterFlags::INHERIT) {
            start = self.emitter.carry(&self.emitter_before, start);
            particle.velocity = self.emitter.turn_since(&self.emitter_before) * particle.velocity;
        } else if flags.contains(EmitterFlags::INHERIT_LOCAL) {
            start = self.owner.carry(&self.before, start);
            particle.now.tail += self.owner.position - self.before.position;
            particle.velocity = self.owner.turn_since(&self.before) * particle.velocity;
        }
        if flags.contains(EmitterFlags::INHERIT_PART) {
            let turned = self.owner.turn_since(&self.before);
            start = turned * (start - self.before.position) + self.emitter.position;
            let tail = particle.now.tail + (self.emitter.position - self.before.position);
            particle.now.tail = turned * (tail - self.owner.position) + self.owner.position;
            particle.velocity = turned * particle.velocity;
        }
        start
    }
}

impl Particle {
    /// How far the speed it was born with takes it in this step. That speed fades within about a second.
    fn take_push(&mut self) -> Vec3 {
        let way = self.push * STEP;
        self.push *= 1.0 - STEP;
        way
    }

    /// Bounces a particle that flies to a target. A model is as large as the emitter's first size, and the original looks
    /// for the ground that many times the step ahead.
    fn bounce_on_way(
        &mut self,
        from: Vec3,
        values: &EmitterValues,
        flags: EmitterFlags,
        is_chunk: bool,
        around: &Surroundings<'_>,
    ) {
        if !flags.contains(EmitterFlags::BOUNCE) {
            return;
        }
        let size = if is_chunk { values.size.start[0] } else { 0.0 };
        let ahead = self.now.position + (self.now.position - from) * size;
        if let Some(hit) = around.surfaces.first_hit(from, ahead) {
            self.now.position = hit.position + hit.normal * 0.005;
            self.velocity = mirrored(self.velocity, hit.normal) * values.bounce;
            if self.velocity.length_squared() < SLOW {
                self.lie_down(hit.normal);
            }
            self.now.position += hit.normal * size;
        }
    }

    /// Bounces a particle that flies freely, or lets it come to rest.
    ///
    /// The original also takes away up to half of the vertical speed when a picture took longer than a thirtieth of a second.
    fn bounce(&mut self, hit: &Hit, bounce: f32, chunk_size: f32) {
        self.now.position = hit.position;
        if bounce == 0.0 {
            self.velocity = Vec3::ZERO;
        } else {
            self.velocity = mirrored(self.velocity, hit.normal) * 0.75;
            self.velocity.z *= bounce;
        }
        if self.velocity.length_squared() < SLOW {
            self.lie_down(hit.normal);
            self.now.position += hit.normal * chunk_size;
        }
    }

    fn lie_down(&mut self, normal: Vec3) {
        self.rests = true;
        self.turn = turn_from_z(normal);
        self.facing = normal;
        self.now.position += normal * 0.02;
    }
}

fn living(particles: &mut [Particle]) -> impl Iterator<Item = &mut Particle> {
    particles.iter_mut().filter(|particle| particle.stage != Stage::Gone)
}

fn mirrored(velocity: Vec3, normal: Vec3) -> Vec3 {
    velocity - normal * (2.0 * velocity.dot(normal))
}

/// A random way of up to half of `size` along each axis.
pub(in crate::effects) fn beside(size: f32, random: &mut crate::effects::random::Random) -> Vec3 {
    let steps = whole(size, 50.0).max(1);
    let mut along = || {
        let number = random.draw();
        let step = number % steps;
        (if number & 1 == 0 { -step } else { step }) as f32 * 0.01
    };
    Vec3::new(along(), along(), along())
}

/// The point of a way that is nearest to another point (K1 0x004ab360).
fn nearest_on_way(from: Vec3, to: Vec3, point: Vec3) -> Vec3 {
    let way = to - from;
    let length_squared = way.length_squared();
    if length_squared <= 0.0 {
        return from;
    }
    from + way * ((point - from).dot(way) / length_squared).clamp(0.0, 1.0)
}

/// A point of a cubic curve through its first and last control point.
pub(in crate::effects) fn bezier(a: Vec3, b: Vec3, c: Vec3, d: Vec3, share: f32) -> Vec3 {
    let rest = 1.0 - share;
    a * (rest * rest * rest)
        + b * (3.0 * rest * rest * share)
        + c * (3.0 * rest * share * share)
        + d * (share * share * share)
}
