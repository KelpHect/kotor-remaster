mod births;
mod draw;
mod look;
mod motion;
mod picture;
mod values;

use ke_formats::model::{self, EmitterFlags, EmitterUpdate, ParticleShape};
use ke_math::{Quat, Vec3};

use super::bolt::Bolt;
use super::random::{Random, whole};
use super::{Gust, Placement, STEP, Surroundings};

pub use draw::{EmitterShow, Piece};
pub(super) use motion::{beside, bezier};
pub(super) use picture::Picture;
pub use values::{EmitterValues, Lightning, Phases};

/// A source of particles or bolts, and those that are alive.
///
/// The rules are those of the original (K1 0x00494da0 and what it calls, K2 0x004ec080), and both games have the same ones.
#[derive(Clone, Debug)]
pub struct Emitter {
    node: Box<model::Emitter>,
    random: Random,
    /// From old to new.
    particles: Vec<Particle>,
    /// Seconds since something was born last.
    clock: f32,
    /// Where the emitter was in this step. None before the first.
    place: Option<Placement>,
    /// Where it was in the step before.
    previous: Placement,
    /// Where that was which particles move along with.
    carrier: Placement,
    /// The part of the way that wasn't long enough for another particle.
    way_left: Vec3,
    /// Whether the step before had a burst.
    has_burst: bool,
    has_target: bool,
    /// How many particles there have been.
    born: u32,
    bolt: Option<Box<Bolt>>,
}

/// What an emitter has to know about a step.
#[derive(Clone, Copy, Debug)]
pub struct EmitterInput<'a> {
    /// Its numbers.
    pub values: &'a EmitterValues,
    /// Where its node stands. Particles leave along the Z axis.
    pub place: Placement,
    /// Where the model stands that it is a part of.
    pub owner: Placement,
    /// How the node is turned in the space of its parent. Bolts leave by this.
    pub local_turn: Quat,
    /// How large that model is drawn.
    pub scale: f32,
    /// Where particles fly to, or a bolt ends: the reference node below the emitter, or a node of the creature that a beam
    /// was aimed at.
    pub target: Option<Placement>,
    /// Whether the clip of the model reached an event `detonate`.
    pub detonates: bool,
}

/// A particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    /// How it is after the last step.
    pub now: ParticleState,
    /// How it was after the step before.
    pub before: ParticleState,
    /// How far it moves in a second.
    pub velocity: Vec3,
    /// What it took over from the emitter's own movement. It fades.
    push: Vec3,
    /// Which of all that the emitter has made it is.
    number: u32,
    /// How it was turned when it was born, or lies on the ground.
    turn: Quat,
    /// Where it was sent, where it flies to a target, or where the ground looks it lies on.
    facing: Vec3,
    picture: Picture,
    stage: Stage,
    /// Whether it has come to rest on the ground.
    pub rests: bool,
}

/// What can be seen of a particle at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParticleState {
    /// Where it is.
    pub position: Vec3,
    /// The end of its streak, for those that are drawn as one.
    pub tail: Vec3,
    /// How many seconds it has lived.
    pub age: f32,
    /// How far it has spun, in radians.
    pub angle: f32,
    /// Which picture of the texture it shows, row by row from the top.
    pub picture: i32,
}

/// Which of the last two steps a particle was there in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Only in the last one.
    New,
    /// In both.
    Alive,
    /// Only in the one before.
    Gone,
}

/// More than any emitter of the games has at once. It protects against numbers of a broken file, and against a source that
/// leaves particles along its way and jumps across the map.
const MOST_PARTICLES: usize = 4096;

impl Emitter {
    /// The emitter of a node. Emitters with different seeds look different.
    pub fn new(node: &model::Emitter, seed: u32) -> Self {
        Self {
            node: Box::new(node.clone()),
            random: Random::new(seed),
            particles: Vec::new(),
            clock: 0.0,
            place: None,
            previous: Placement::ORIGIN,
            carrier: Placement::ORIGIN,
            way_left: Vec3::ZERO,
            has_burst: false,
            has_target: false,
            born: 0,
            bolt: (node.update == EmitterUpdate::Lightning).then(Box::default),
        }
    }

    /// Lets particles that are more than `reach` from a place, along the X or the Y axis, come back on the other side
    /// (K2 0x004ece70).
    pub(crate) fn keep_around(&mut self, middle: Vec3, reach: f32) {
        for Particle { now, before, .. } in &mut self.particles {
            let way = now.position - middle;
            let back = |way: f32| -((way + reach) / (2.0 * reach)).floor() * 2.0 * reach;
            let back = Vec3::new(back(way.x), back(way.y), 0.0);
            for state in [now, before] {
                state.position += back;
                state.tail += back;
            }
        }
    }

    /// The node's part of the file.
    pub fn node(&self) -> &model::Emitter {
        &self.node
    }

    /// The particles that are there after the last step, from old to new.
    pub fn particles(&self) -> impl Iterator<Item = &Particle> {
        self.particles.iter().filter(|particle| particle.stage != Stage::Gone)
    }

    /// Whether nothing of it can be seen: particles that fly to a target aren't drawn without one (K1 0x0049b680).
    fn is_idle(&self) -> bool {
        self.has(EmitterFlags::POINT_TO_POINT) && !self.has_target
    }

    /// Leaves everything as it is for a step.
    pub(super) fn wait(&mut self) {
        self.particles.retain_mut(|particle| {
            particle.settle();
            particle.stage != Stage::Gone
        });
        if let Some(place) = self.place {
            self.previous = place;
        }
    }

    /// How far from the emitter anything of it can be (K1 0x0048e1b0). `wind` is how strong that blows at most.
    pub(super) fn reach(&self, values: &EmitterValues, wind: f32, place: Vec3, target: Option<&Placement>) -> f32 {
        if let Some(target) = target {
            return target.position.distance(place);
        }
        let fall = values.life * (values.mass * motion::FALL).abs() * 0.5;
        let way = (values.velocity + values.random_velocity + wind + fall) * values.life;
        let Phases { start, middle, end } = values.size;
        let [width, height] = [0, 1].map(|side| start[side].max(end[side]).max(middle[side]) * 0.5);
        let height = if height > 0.0 { height } else { width };
        (width.hypot(height) + values.area[0].hypot(values.area[1]) * 0.01 + way) * 1.15
    }

    /// Lets a step go by. A burst may push the air around it.
    pub fn step(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) -> Option<Gust> {
        self.particles.retain_mut(|particle| {
            particle.settle();
            particle.stage != Stage::Gone
        });
        self.arrive(input);
        let mut gust = None;
        match self.node.update {
            EmitterUpdate::Fountain => {
                self.grow_older(input.values);
                self.spin(input.values);
                self.travel(input, around);
                if self.node.spawn_along_path {
                    self.leave_along_way(input, around);
                } else {
                    self.flow(input, around);
                }
            }
            EmitterUpdate::Explosion => {
                self.grow_older(input.values);
                self.spin(input.values);
                self.travel(input, around);
                gust = self.burst(input, around);
            }
            EmitterUpdate::Single => self.stay(input, around),
            EmitterUpdate::Lightning => {
                if let Some(bolt) = &mut self.bolt {
                    bolt.step(&self.node, input, &mut self.random);
                }
            }
        }
        if !self.is_idle() {
            for particle in self.particles.iter_mut().filter(|particle| particle.stage != Stage::Gone) {
                particle.picture.turn(&mut particle.now.age, input.values, self.node.flags, &mut self.random);
                particle.now.picture = particle.picture.number;
            }
        }
        gust
    }

    fn has(&self, flag: EmitterFlags) -> bool {
        self.node.flags.contains(flag)
    }

    /// Notes where the emitter has moved to (K1 0x00494da0).
    fn arrive(&mut self, input: &EmitterInput<'_>) {
        self.has_target = input.target.is_some();
        let last = match self.place {
            Some(last) => last,
            None => {
                self.carrier = if self.has(EmitterFlags::INHERIT_PART) { input.place } else { input.owner };
                input.place
            }
        };
        let carried = if self.has(EmitterFlags::INHERIT_LOCAL) {
            input.owner.position - self.carrier.position
        } else {
            Vec3::ZERO
        };
        self.previous = Placement { position: last.position + carried, turn: last.turn };
        self.place = Some(input.place);
    }

    /// A particle is one step older, or gone when it has reached its age before (K1 0x00494b30).
    fn grow_older(&mut self, values: &EmitterValues) {
        for particle in &mut self.particles {
            if values.life < 0.0 || particle.now.age < values.life {
                particle.now.age += STEP;
            } else {
                particle.stage = Stage::Gone;
            }
        }
    }

    /// Spins particles and lets the ends of streaks follow (K1 0x00496e40, 0x00497640 and 0x004979c0).
    fn spin(&mut self, values: &EmitterValues) {
        use std::f32::consts::TAU;
        let streaks = self.node.shape == ParticleShape::MotionBlur;
        let share = if values.blur_length > STEP { STEP / values.blur_length } else { 1.0 };
        for now in self.particles.iter_mut().map(|particle| &mut particle.now) {
            if streaks {
                now.tail = now.tail * (1.0 - share) + now.position * share;
            }
            now.angle += STEP * values.rotation;
            if now.angle > TAU {
                now.angle -= TAU;
            } else if now.angle < -TAU {
                now.angle += TAU;
            }
        }
    }

    /// Particles all the time (K1 0x00496e40).
    ///
    /// The clock starts again from 0 at every birth and forgets what it was over, and a random rate often gives less than one
    /// particle. So there are fewer than the rate says.
    fn flow(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) {
        let rate = input.values.birth_rate;
        if rate < 1.0 {
            return;
        }
        self.clock += STEP;
        if self.clock < 1.0 / rate {
            return;
        }
        let spread = input.values.random_birth_rate.round_ties_even() as i32;
        let rate = if spread > 0 {
            let more = self.random.is_odd();
            let change = self.random.below(spread) as f32;
            if more { rate + change } else { (rate - change).max(0.0) }
        } else {
            rate
        };
        let births = whole(rate, self.clock) % (rate as i32).saturating_add(1);
        self.clock = 0.0;
        for _ in 0..births.min(MOST_PARTICLES as i32) {
            let particle = self.birth(input, input.scale, around);
            self.add(particle);
        }
    }

    /// Particles along the way of the emitter: here the rate counts for a metre (K1 0x00496e40).
    fn leave_along_way(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) {
        let rate = input.values.birth_rate;
        if rate < 1.0 {
            return;
        }
        let start = self.previous.position - self.way_left;
        let way = input.place.position - self.previous.position + self.way_left;
        let (length, direction) = (way.length(), way.normalize_or_zero());
        let births = whole(length, rate).min(MOST_PARTICLES as i32);
        let gap = 1.0 / rate;
        for birth in 1..=births {
            let mut particle = self.birth(input, input.scale, around);
            if input.values.area == [0.0; 2] {
                particle.now.position = if self.particles().next().is_none() {
                    input.place.position - direction * length
                } else {
                    start + direction * (birth as f32 * gap)
                };
            }
            self.add(particle);
        }
        self.way_left = way - direction * (births as f32 * gap);
    }

    /// All particles at once when a clip says so (K1 0x00497640).
    fn burst(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) -> Option<Gust> {
        let count = input.values.birth_rate as i32;
        let starts = input.detonates && !self.has_burst && count != 0;
        self.has_burst = input.detonates;
        if !starts {
            return None;
        }
        for _ in 0..count.min(MOST_PARTICLES as i32) {
            let particle = self.birth(input, input.scale, around);
            self.add(particle);
        }
        (self.node.blast_radius != 0.0).then_some(Gust {
            position: input.place.position,
            radius: self.node.blast_radius,
            seconds: self.node.blast_length,
            strength: 1.0,
        })
    }

    /// One particle that stays, also when its life is over. Only without a birth rate there is none (K1 0x004979c0).
    fn stay(&mut self, input: &EmitterInput<'_>, around: &Surroundings<'_>) {
        if input.values.birth_rate as i32 == 0 {
            self.particles.iter_mut().for_each(|particle| particle.stage = Stage::Gone);
            return;
        }
        let Some(particle) = self.particles.first_mut() else {
            // The size of the model doesn't count for the place of this one.
            let particle = self.birth(input, 1.0, around);
            return self.add(particle);
        };
        particle.now.age += STEP;
        if self.node.looping && input.values.life > 0.0 && particle.now.age > input.values.life {
            particle.now.age = 0.0;
        }
        self.spin(input.values);
        self.travel(input, around);
    }

    fn add(&mut self, particle: Particle) {
        if self.particles.len() < MOST_PARTICLES {
            self.particles.push(particle);
        }
    }
}

impl Particle {
    /// Makes the last step the one before.
    fn settle(&mut self) {
        self.before = self.now;
        if self.stage == Stage::New {
            self.stage = Stage::Alive;
        }
    }
}

#[cfg(test)]
pub(in crate::effects) mod tests;
