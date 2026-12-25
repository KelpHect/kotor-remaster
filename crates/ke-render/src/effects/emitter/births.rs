use ke_formats::model::EmitterFlags;
use ke_math::{Quat, Vec3};

use super::{Emitter, EmitterInput, Particle, ParticleState, Picture, Stage};
use crate::effects::place::{y_axis, z_axis};
use crate::effects::random::whole;
use crate::effects::{STEPS_PER_SECOND, Surroundings};

impl Emitter {
    /// A new particle (K1 0x004921d0). `scale` is the size of the model as far as it counts for the place.
    pub(super) fn birth(&mut self, input: &EmitterInput<'_>, scale: f32, around: &Surroundings<'_>) -> Particle {
        let values = input.values;
        let mut faster = 0;
        if f64::from(values.random_velocity) > 0.01 {
            faster = self.random.below(whole(values.random_velocity, 100.0));
            faster = self.random.signed(faster);
        }
        let position = self.birthplace(input, scale);
        let push = if self.has(EmitterFlags::INHERIT_VELOCITY) { self.own_speed(input, position) } else { Vec3::ZERO };
        let turn = if values.spread == 0.0 { input.place.turn } else { self.direction(input, position - around.eye) };
        let facing = z_axis(turn);
        let picture = Picture::first(values, self.node.flags, &mut self.random);
        let now = ParticleState { position, tail: position, picture: picture.number, ..ParticleState::default() };
        self.born = self.born.wrapping_add(1);
        Particle {
            now,
            before: now,
            velocity: facing * (faster as f32 * 0.01 + values.velocity),
            push,
            number: self.born,
            turn,
            facing,
            picture,
            stage: Stage::New,
            rests: false,
        }
    }

    /// Somewhere in the area around the emitter, more often near its middle (K1 0x0048d870).
    fn birthplace(&mut self, input: &EmitterInput<'_>, scale: f32) -> Vec3 {
        let sides = input.values.area.map(|side| (f64::from(scale) * f64::from(side) * 100.0) as i32);
        if sides == [0; 2] {
            return input.place.position;
        }
        let away =
            sides.map(|side| if side > 0 { self.random.draw() * self.random.draw() % (side / 2).max(1) } else { 0 });
        let [x, y] = away.map(|away| self.random.signed(away) as f32 * 0.0001);
        input.place.position + input.place.x_axis() * x + y_axis(input.place.turn) * y
    }

    /// How a particle at `position` moves along with the emitter, by how that moved and swung (K1 0x0048d9e0).
    fn own_speed(&self, input: &EmitterInput<'_>, position: Vec3) -> Vec3 {
        let moved = input.place.position - self.previous.position;
        let swung = input.place.z_axis() - self.previous.z_axis();
        (moved + swung * input.place.position.distance(position)) * f32::from(STEPS_PER_SECOND)
    }

    /// Turns away from the emitter's Z axis by up to half the spread (K1 0x0048de60). `view` goes from the camera to the
    /// particle.
    fn direction(&mut self, input: &EmitterInput<'_>, view: Vec3) -> Quat {
        let place = &input.place;
        let steps = 1_i32.saturating_sub(whole(input.values.spread * 0.5, -100.0)).saturating_abs();
        let steep = Quat::from_axis_angle(place.x_axis(), self.random.below(steps) as f32 * 0.01);
        let around = Quat::from_axis_angle(place.z_axis(), self.random.below(628) as f32 * 0.01);
        away_from_view(around * (steep * place.turn), view, self.node.dead_space)
    }
}

/// Keeps the Y axis of a particle from standing across the view by less than `angle` radians: then it is turned until it
/// nearly points at the camera or away from it.
///
/// The original goes on turning until the angle is kept. With those that emitters with a spread have, 0.21 at most, once is
/// enough. Many others have 10 or 12, which it never has to turn for.
fn away_from_view(turn: Quat, view: Vec3, angle: f32) -> Quat {
    use std::f32::consts::FRAC_PI_2;
    let (Some(view), true) = (view.try_normalize(), angle != 0.0) else { return turn };
    let up = y_axis(turn);
    let cosine = view.dot(up);
    if cosine.abs() >= angle.sin() {
        return turn;
    }
    let by = if cosine >= 0.0 { cosine - FRAC_PI_2 + angle } else { angle + FRAC_PI_2 - cosine };
    view.cross(up).try_normalize().map_or(turn, |axis| Quat::from_axis_angle(axis, by) * turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_particle_across_the_view_turns_to_it() {
        let upright = Quat::IDENTITY;
        let turned = away_from_view(upright, Vec3::new(5.0, 0.3, 0.0), 0.209_44);
        let across = |turn| Vec3::new(5.0, 0.3, 0.0).normalize().dot(y_axis(turn)).abs();
        assert!(across(upright) < 0.06 && across(turned) > 0.97, "{} and {}", across(upright), across(turned));
        // Those that don't stand across the view stay, and so do all when the angle is 12 radians.
        assert_eq!(away_from_view(upright, Vec3::new(1.0, 2.0, 0.0), 0.209_44), upright);
        assert_eq!(away_from_view(upright, Vec3::X, 12.0), upright);
        assert_eq!(away_from_view(upright, Vec3::X, 0.0), upright);
        assert_eq!(away_from_view(upright, Vec3::ZERO, 0.2), upright, "the camera is at the particle");
    }
}
