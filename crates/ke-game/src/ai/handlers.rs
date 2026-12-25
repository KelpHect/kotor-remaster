//! Script actions about what creatures notice and listen for.

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_script::{Action, Location, Text};

use super::Noticed;
use crate::faction::{self, ENEMY, FRIEND};
use crate::object::{Object, Origin};
use crate::script::{Ctx, Table};
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    super::unseen::register(table);
    table.add(Action::SetCreatureAILevel, super::set_level);
    table.add(Action::ResetCreatureAILevel, super::reset_level);
    table.add(Action::SetListening, |ctx: &mut Ctx<'_>, object: ObjectId, open: bool| {
        if let Some(object) = ctx.world.objects.get_mut(object) {
            object.ears.open = open;
        }
    });
    table.add(Action::GetIsListening, |ctx: &mut Ctx<'_>, object: ObjectId| {
        ctx.world.objects.get(object).is_some_and(|object| object.ears.open)
    });
    table.add(Action::SetListenPattern, |ctx: &mut Ctx<'_>, object: ObjectId, pattern: Text, number: i32| {
        if let Some(object) = ctx.world.objects.get_mut(object) {
            object.ears.listen_for(pattern, number);
        }
    });
    table.add(Action::GetObjectSeen, |ctx: &mut Ctx<'_>, target: ObjectId, source: ObjectId| {
        noticed(ctx.world, source, target).is_some_and(|noticed| noticed.seen)
    });
    table.add(Action::GetObjectHeard, |ctx: &mut Ctx<'_>, target: ObjectId, source: ObjectId| {
        noticed(ctx.world, source, target).is_some_and(|noticed| noticed.heard)
    });
    table.add(Action::GetNearestCreature, get_nearest_creature);
    table.add(Action::GetNearestCreatureToLocation, get_nearest_creature_to_location);
    table.k2(Action::ForceHeartbeat, super::force_heartbeat);
}

fn noticed(world: &World, observer: ObjectId, creature: ObjectId) -> Option<Noticed> {
    world.objects.get(observer)?.creature()?.routine.senses.of(creature)
}

/// What a creature has to be for `GetNearestCreature` (K1 0x0054b550).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Condition {
    /// Of this race.
    Race(i32),
    /// The player's character, or not.
    Player(bool),
    /// With this class among its first three.
    Class(i32),
    /// On this side, as whom the search is for sees it.
    Friend,
    Enemy,
    Neutral,
    /// Noticed by whom the search is for, with yes, no or either for seeing and hearing.
    Noticed {
        seen: Option<bool>,
        heard: Option<bool>,
    },
    /// Any.
    Any,
    /// None.
    Never,
}

impl Condition {
    /// The conditions behind up to three pairs of numbers. A pair with -1 is left out.
    ///
    /// The original reads some of them in ways that nobody meant, and scripts live with it: whether a race stands for all
    /// races is decided by the first pair's value, whatever that pair is about. And being alive, which means nothing
    /// because the dead are never found, makes the search find nobody when it is the first condition.
    fn list(pairs: [(i32, i32); 3]) -> Vec<Self> {
        /// The number for all races. The one behind it stands for none.
        const ALL_RACES: i32 = 7;
        let first = pairs[0].1;
        let given = pairs.into_iter().filter(|(kind, value)| *kind != -1 && *value != -1);
        let conditions = given.enumerate().map(|(place, (kind, value))| match (kind, value) {
            (0, _) if first == ALL_RACES => Self::Any,
            (0, _) if first == ALL_RACES + 1 => Self::Never,
            (0, race) => Self::Race(race),
            (1, 0 | 1) => Self::Player(value == 1),
            (2, class) => Self::Class(class),
            (3, 0) => Self::Friend,
            (3, 1) => Self::Enemy,
            (3, 2) => Self::Neutral,
            (4, _) if place > 0 => Self::Any,
            (7, 0) => Self::Noticed { seen: Some(true), heard: Some(true) },
            (7, 1) => Self::Noticed { seen: Some(false), heard: Some(false) },
            (7, 2) => Self::Noticed { seen: Some(true), heard: Some(false) },
            (7, 3) => Self::Noticed { seen: Some(false), heard: Some(true) },
            (7, 4) => Self::Noticed { seen: None, heard: Some(false) },
            (7, 5) => Self::Noticed { seen: None, heard: Some(true) },
            (7, 6) => Self::Noticed { seen: Some(false), heard: None },
            (7, 7) => Self::Noticed { seen: Some(true), heard: None },
            _ => Self::Never,
        });
        let conditions: Vec<Self> = conditions.collect();
        if conditions.is_empty() { vec![Self::Never] } else { conditions }
    }

    fn holds(self, world: &World, creature: &Object, target: ObjectId) -> bool {
        let Some(part) = creature.creature() else { return false };
        let opinion = || faction::reputation(&world.objects, &world.party, &world.factions, creature.id(), target);
        match self {
            Self::Race(race) => i32::from(part.sheet.race.0) == race,
            Self::Player(player) => (world.party.player == creature.id()) == player,
            Self::Class(class) => part.sheet.classes.iter().any(|entry| i32::from(entry.class.0) == class),
            Self::Friend => opinion() >= FRIEND,
            Self::Enemy => opinion() <= ENEMY,
            Self::Neutral => (ENEMY + 1..FRIEND).contains(&opinion()),
            Self::Noticed { seen, heard } => {
                let now = noticed(world, target, creature.id());
                let fits = |wanted: Option<bool>, is: bool| wanted.is_none_or(|wanted| wanted == is);
                fits(seen, now.is_some_and(|now| now.seen)) && fits(heard, now.is_some_and(|now| now.heard))
            }
            Self::Any => true,
            Self::Never => false,
        }
    }
}

/// The nearest creature that lives and fulfils up to three conditions.
#[expect(clippy::too_many_arguments, reason = "the action has that many")]
fn get_nearest_creature(
    ctx: &mut Ctx<'_>,
    kind: i32,
    value: i32,
    target: ObjectId,
    nth: i32,
    second_kind: i32,
    second_value: i32,
    third_kind: i32,
    third_value: i32,
) -> ObjectId {
    let conditions = Condition::list([(kind, value), (second_kind, second_value), (third_kind, third_value)]);
    nearest(ctx, &conditions, Origin::Object(target), target, nth)
}

/// The same from a place. Conditions about what somebody thinks or notices ask nobody then.
#[expect(clippy::too_many_arguments, reason = "the action has that many")]
fn get_nearest_creature_to_location(
    ctx: &mut Ctx<'_>,
    kind: i32,
    value: i32,
    place: Arc<Location>,
    nth: i32,
    second_kind: i32,
    second_value: i32,
    third_kind: i32,
    third_value: i32,
) -> ObjectId {
    let conditions = Condition::list([(kind, value), (second_kind, second_value), (third_kind, third_value)]);
    nearest(ctx, &conditions, Origin::Point(place.position), ObjectId::INVALID, nth)
}

fn nearest(ctx: &Ctx<'_>, conditions: &[Condition], from: Origin, target: ObjectId, nth: i32) -> ObjectId {
    let world = &*ctx.world;
    let fits = |creature: &Object| {
        creature.creature().is_some()
            && conditions.iter().all(|condition| condition.holds(world, creature, target))
            && creature.hit_points > 0
    };
    world.objects.nearest(from, nth, fits).unwrap_or_default()
}
