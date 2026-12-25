//! What flies from somebody to somebody else: bolts, grenades and lightsabers, for the eye and the ear only. When they hurt
//! somebody, `combat`, `power` and `effect` know without it.

use ke_formats::ResRef;
use ke_frame::{
    EffectLook, EffectTarget, Flight, FlightEnd, FlightStart, Leg, ObjectId, Place, Sound, SoundEvent, SoundGroup,
};
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::animation::{self, Animation};
use crate::clock::Time;
use crate::combat;
use crate::effect;
use crate::object::Object;
use crate::script::Ctx;
use crate::world::World;

/// Everything that is in the air.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Flights {
    all: Vec<Flying>,
    /// How many there have been.
    count: u32,
}

/// Something that is in the air.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Flying {
    /// What the picture shows of it.
    seen: Flight,
    /// When it is there.
    arrives: Time,
    end: End,
    parry: Option<(ObjectId, Time)>,
    takes_weapon: bool,
}

/// What happens when something arrives.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "FlightArrival")]
pub(crate) struct End {
    /// What is heard then.
    pub sound: Option<ResRef>,
    /// Whether it leaves a mark on the wall that it hits.
    pub leaves_mark: bool,
}

/// Something that starts to fly.
pub(crate) struct Throw {
    pub from: ObjectId,
    pub start: FlightStart,
    pub model: ResRef,
    pub clip: &'static str,
    pub flash: Option<ResRef>,
    pub legs: Vec<Leg>,
    pub end: End,
    /// Who stops it with a lightsaber at the end of the first part.
    pub parried_by: Option<ObjectId>,
    /// Whether it is the weapon in the right hand of whoever throws it.
    pub takes_weapon: bool,
}

/// So long before a bolt comes somebody lifts his lightsaber, in milliseconds (K1 0x006d7bc0).
const PARRY: u32 = 111;

impl Flights {
    /// What the renderer has to show.
    pub(crate) fn seen(&self) -> impl Iterator<Item = &Flight> {
        self.all.iter().map(|flying| &flying.seen)
    }

    /// Whether the weapon in somebody's right hand is in the air. Until it is back it isn't in his hand.
    pub(crate) fn has_weapon_of(&self, id: ObjectId) -> bool {
        self.all.iter().any(|flying| flying.takes_weapon && flying.seen.from == id)
    }

    /// Nothing flies on into another area.
    pub(crate) fn clear(&mut self) {
        self.all.clear();
    }
}

/// Lets something fly.
pub(crate) fn launch(world: &mut World, throw: Throw) {
    let Throw { from, start, model, clip, flash, legs, end, parried_by, takes_weapon } = throw;
    let now = world.clock.now();
    let millis: u32 = legs.iter().map(|leg| leg.millis).sum();
    let first = legs.first().map_or(0, |leg| leg.millis);
    let flights = &mut world.flights;
    flights.count = flights.count.wrapping_add(1);
    let clip = ResRef::new(clip).unwrap_or_default();
    let seen = Flight { id: flights.count, model, clip, from, start, flash, legs, since: world.clock.step() };
    let parry = parried_by.map(|who| (who, now + u64::from(first.saturating_sub(PARRY))));
    flights.all.push(Flying { seen, arrives: now + u64::from(millis), end, parry, takes_weapon });
}

/// Lets somebody lift his lightsaber when a bolt is near, and lets everything arrive that has flown long enough.
pub(crate) fn settle(ctx: &mut Ctx<'_>) {
    let now = ctx.world.clock.now();
    let is_near = |flying: &mut Flying| flying.parry.take_if(|(_, time)| *time <= now);
    let parries: Vec<ObjectId> = ctx.world.flights.all.iter_mut().filter_map(is_near).map(|(who, _)| who).collect();
    for who in parries {
        parry(ctx, who);
    }
    let there: Vec<Flying> = ctx.world.flights.all.extract_if(.., |flying| flying.arrives <= now).collect();
    // The row of `visualeffects.2da` for a bolt that hits a wall (K1 0x005b4e30).
    const MARK: u16 = 4032;
    for Flying { seen, end: End { sound, leaves_mark }, .. } in there {
        let Some(place) = seen.legs.last().map(|leg| end(ctx.world, leg.to)) else { continue };
        if let Some(name) = sound {
            play(ctx, name, SoundGroup::Projectile, place);
        }
        if leaves_mark {
            let place = Place { position: place, ..Place::default() };
            effect::flash(ctx.world, EffectLook::Row(MARK), EffectTarget::Place(place));
        }
    }
}

/// Somebody stops a bolt with his lightsaber, unless he does something else that he does only once (K1 0x006d7bc0).
fn parry(ctx: &mut Ctx<'_>, who: ObjectId) {
    if !combat::is_out(ctx.world, who) {
        let other = ctx.world.random.motions.below(2) != 0;
        let clip = if other { Animation::DEFLECT_OTHER } else { Animation::DEFLECT };
        animation::once(ctx.world, ctx.content, who, clip);
    }
}

/// Where a part of a way ends for the ear.
fn end(world: &World, to: FlightEnd) -> Vec3 {
    const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.25);
    match to {
        FlightEnd::Place(place) => place,
        FlightEnd::Body(id, _) => world.objects.get(id).map(Object::position).unwrap_or_default() + CHEST,
    }
}

/// Plays a sound at a place once.
pub(crate) fn play(ctx: &mut Ctx<'_>, name: ResRef, group: SoundGroup, place: Vec3) {
    const FULL: u8 = 127;
    let sound = Sound { name, group, place: Some(place), volume: FULL, reach: None, variance: None };
    ctx.output.sounds.push(SoundEvent::Play(sound));
}
