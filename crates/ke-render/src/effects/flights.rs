//! What flies through the world: bolts, grenades and lightsabers (K1 0x006501b0, 0x006d7bc0).

use std::collections::BTreeMap;

use ke_formats::ResRef;
use ke_frame::{Flight, FlightEnd, FlightStart, Leg, ObjectId, Snapshot};
use ke_math::{Affine3, Quat, Vec3};

use super::STEPS_PER_SECOND;
use super::sights::motion;
use crate::Shot;
use crate::scene::{Extra, Extras, Hook, Scene, Seat};

/// The ways of everything that flies, by their numbers.
#[derive(Debug, Default)]
pub(super) struct Flights {
    all: BTreeMap<u32, Way>,
}

/// Where something has started, and where the parts of its way ended that are behind it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Way {
    corners: Vec<Vec3>,
    /// How long the present part takes together with what the one before has left over, in seconds.
    begun: f32,
}

/// The numbers of the models of a flight, behind those of a visual effect.
const BODY: u8 = 100;
const FLASH: u8 = 101;

impl Flights {
    /// Adds the models of what flies in a frame. The scene is still that of the last one.
    pub(super) fn show(&mut self, scene: &Scene, shot: &Shot<'_>, extras: &mut Extras) {
        let (before, after) = (shot.before, shot.after);
        // What has arrived in the last step still flies up to its end.
        let ended = before.flights.iter().filter(|flight| after.flights.iter().all(|other| other.id != flight.id));
        let flights: Vec<&Flight> = after.flights.iter().chain(ended).collect();
        self.all.retain(|id, _| flights.iter().any(|flight| flight.id == *id));
        let fraction = if before.step == after.step { 0.0 } else { shot.fraction };
        for flight in flights {
            let ends = |end| place_of(scene, after, end);
            let way = self
                .all
                .entry(flight.id)
                .or_insert_with(|| Way { corners: vec![start_of(scene, after, flight)], begun: 0.0 });
            let seconds =
                |step: u64, more: f32| (step.saturating_sub(flight.since) as f32 + more) / f32::from(STEPS_PER_SECOND);
            // The parts that are over by the end of the frame's step stay as they are now.
            way.go_on(&flight.legs, seconds(after.step, 0.0), ends);
            let place = |seconds: f32| way.at(&flight.legs, seconds, ends);
            let places = [
                place(seconds(before.step, fraction)),
                place(seconds(before.step, 0.0)),
                place(seconds(after.step, 0.0)),
            ];
            let play = |clip, looping| motion(clip, flight.since, looping, 0.0);
            extras.models.push(Extra {
                id: (flight.id, BODY),
                model: flight.model,
                seat: Seat::Flies(places),
                motions: vec![play(flight.clip, true)],
                aim: None,
            });
            if let (Some(model), FlightStart::Weapon { is_left }) = (flight.flash, flight.start) {
                let seat = Seat::On { object: flight.from, hook: Hook::muzzle(is_left), turn: None };
                let motions = vec![play(ResRef::new("impact").unwrap_or_default(), false)];
                extras.models.push(Extra { id: (flight.id, FLASH), model, seat, motions, aim: None });
            }
        }
    }
}

impl Way {
    /// Notes the ends of the parts that are over so many seconds after the start.
    fn go_on(&mut self, legs: &[Leg], seconds: f32, end: impl Fn(FlightEnd) -> Vec3) {
        while let Some((leg, next)) = legs.get(self.corners.len() - 1).zip(legs.get(self.corners.len())) {
            let (from, to) = (self.corners[self.corners.len() - 1], end(leg.to));
            let length = from.distance(to);
            // It stops a little before its end, and what is left of its time belongs to the next.
            let share = if length > leg.stops_before { 1.0 - leg.stops_before / length } else { 0.0 };
            let over = self.begun + leg.millis as f32 / 1000.0 * share;
            if seconds < over || next.millis == 0 {
                return;
            }
            self.begun = over;
            self.corners.push(from.lerp(to, share));
        }
    }

    /// Where it is so many seconds after its start, with its nose ahead.
    fn at(&self, legs: &[Leg], seconds: f32, end: impl Fn(FlightEnd) -> Vec3) -> Affine3 {
        let part = self.corners.len() - 1;
        let from = self.corners[part];
        let Some(leg) = legs.get(part) else { return Affine3::from_translation(from) };
        // The whole way takes as long as all its parts together, wherever the first ones have stopped.
        let whole: f32 = legs[..=part].iter().map(|leg| leg.millis as f32 / 1000.0).sum();
        let (length, passed) = ((whole - self.begun).max(1e-3), (seconds - self.begun).max(0.0));
        let passed = passed.min(length);
        let way = end(leg.to) - from;
        let speed = leg.push.unwrap_or(way / length);
        let acceleration = (way - speed * length) * 2.0 / (length * length);
        let place = from + speed * passed + acceleration * (passed * passed / 2.0);
        Affine3::from_rotation_translation(ahead(speed + acceleration * passed), place)
    }
}

/// The turn of a model that flies this way: its nose along +Y, and never on its side.
fn ahead(way: Vec3) -> Quat {
    let level = way.truncate().length();
    if way.length_squared() <= 1e-6 {
        return Quat::IDENTITY;
    }
    let yaw = if level > 1e-4 { (-way.x).atan2(way.y) } else { 0.0 };
    Quat::from_rotation_z(yaw) * Quat::from_rotation_x(way.z.atan2(level))
}

fn feet(snapshot: &Snapshot, object: ObjectId) -> Vec3 {
    let found = snapshot.instances.iter().find(|instance| instance.object == object);
    found.map(|instance| instance.place.position).unwrap_or_default()
}

fn start_of(scene: &Scene, snapshot: &Snapshot, flight: &Flight) -> Vec3 {
    let feet = feet(snapshot, flight.from);
    match flight.start {
        FlightStart::Weapon { is_left } => {
            scene.muzzle(flight.from, is_left).unwrap_or(feet + Vec3::new(0.0, 0.0, 1.5))
        }
        FlightStart::Node(name) => scene.node(flight.from, name.as_str()).unwrap_or(feet),
    }
}

fn place_of(scene: &Scene, snapshot: &Snapshot, end: FlightEnd) -> Vec3 {
    match end {
        FlightEnd::Place(place) => place,
        FlightEnd::Body(object, name) => {
            scene.body_part(object, name.as_str()).unwrap_or_else(|| feet(snapshot, object) + Vec3::new(0.0, 0.0, 1.25))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(to: Vec3, millis: u32) -> Leg {
        Leg { to: FlightEnd::Place(to), millis, push: None, stops_before: 0.0 }
    }

    fn end(end: FlightEnd) -> Vec3 {
        match end {
            FlightEnd::Place(place) => place,
            FlightEnd::Body(..) => Vec3::ZERO,
        }
    }

    /// Where it is after so many seconds, one after the other.
    fn places(legs: &[Leg], times: &[f32]) -> Vec<Affine3> {
        let mut way = Way { corners: vec![Vec3::ZERO], begun: 0.0 };
        let mut place = |seconds: &f32| {
            way.go_on(legs, *seconds, end);
            way.at(legs, *seconds, end)
        };
        times.iter().map(&mut place).collect()
    }

    fn near(place: Affine3, x: f32, y: f32, z: f32) -> bool {
        place.translation.distance(Vec3::new(x, y, z)) < 1e-3
    }

    #[test]
    fn a_bolt_flies_straight_with_its_nose_ahead_and_stays_at_its_end() {
        let there = places(&[leg(Vec3::new(4.0, 0.0, 0.0), 500)], &[0.0, 0.25, 0.5, 9.0]);
        assert!(near(there[0], 0.0, 0.0, 0.0) && near(there[1], 2.0, 0.0, 0.0));
        assert!(near(there[2], 4.0, 0.0, 0.0) && near(there[3], 4.0, 0.0, 0.0));
        assert!((there[1].matrix3 * Vec3::Y).distance(Vec3::X) < 1e-5);
    }

    #[test]
    fn a_bolt_that_is_stopped_early_gives_its_time_to_the_next_part() {
        let first = Leg { stops_before: 1.0, ..leg(Vec3::new(4.0, 0.0, 0.0), 400) };
        let legs = [first, leg(Vec3::new(3.0, 5.0, 0.0), 400)];
        let there = places(&legs, &[0.2, 0.3, 0.55, 0.8]);
        assert!(near(there[0], 2.0, 0.0, 0.0) && near(there[1], 3.0, 0.0, 0.0), "{there:?}");
        assert!(near(there[2], 3.0, 2.5, 0.0) && near(there[3], 3.0, 5.0, 0.0), "{there:?}");
    }

    #[test]
    fn what_starts_in_another_direction_still_arrives_in_time() {
        let push = Some(Vec3::new(0.0, 3.0, 3.0));
        let there = places(&[Leg { push, ..leg(Vec3::new(6.0, 0.0, 0.0), 1000) }], &[0.0, 0.5, 1.0]);
        assert!((there[0].matrix3 * Vec3::Y).x.abs() < 1e-5, "it leaves to the side");
        assert!(there[1].translation.y > 0.5 && there[1].translation.x < 3.0);
        assert!(near(there[2], 6.0, 0.0, 0.0));
    }
}
