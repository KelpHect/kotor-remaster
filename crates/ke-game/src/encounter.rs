//! Encounters: pieces of ground that bring in creatures when an enemy comes.

use std::f32::consts::FRAC_PI_2;

use ke_formats::area::SpawnPoint;
use ke_formats::objects::{Utc, Ute};
use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{Candidate, Crowd, EncounterRules, choose_any};
use ke_script::Action;

use crate::area::{self, Arrival};
use crate::clock::Time;
use crate::content::Content;
use crate::event::Signal;
use crate::faction::{ENEMY, reputation};
use crate::item::Furnish;
use crate::movement::{self, Line};
use crate::object::{Object, direction, template};
use crate::script::{Ctx, Table};
use crate::task;
use crate::turn::{self, First};
use crate::world::World;

/// What only encounters have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Encounter {
    /// Whether an enemy who comes in makes it start.
    pub active: bool,
    /// Whether it has started. It goes on until all its creatures are dead.
    pub started: bool,
    /// Whether only the party makes it start.
    pub party_only: bool,
    /// How many levels its creatures are above its enemies.
    pub difficulty: i32,
    /// How many seconds after the death of its last creature it becomes active again, if it ever does.
    pub reset_after: Option<i32>,
    /// How often it may do that. -1 is any number of times.
    pub most_resets: i32,
    /// How often it has done that.
    pub resets: i32,
    /// It fills up to so many creatures.
    pub least: i32,
    /// It never brings in more creatures than so many.
    pub most: i32,
    /// How many of its creatures live.
    pub alive: i32,
    /// Whom it can bring in, the strongest first.
    pub guests: Vec<Guest>,
    /// Where they appear.
    pub spots: Vec<Spot>,
    /// Who still has to appear, one in each step.
    pub waiting: Vec<ResRef>,
    /// K1: what it may spend on creatures. What it doesn't use counts for its next start.
    pub budget: f32,
    /// When its last creature died, as long as it waits to become active again.
    pub ended: Option<Time>,
    /// K2: which place is next.
    pub queue: Queue,
}

/// A kind of creature that an encounter can bring in.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Guest {
    /// Its template.
    pub template: ResRef,
    /// What decides whether it comes.
    pub candidate: Candidate,
}

/// A place where creatures appear.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Spot {
    /// Where.
    pub position: Vec3,
    /// Which way they look.
    pub orientation: Vec3,
}

/// K2: how the creatures are spread over the places (K2 0x00627fa0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "EncounterQueue")]
pub struct Queue {
    /// How many appear at each place.
    pub share: u16,
    /// The place in use.
    pub spot: u16,
    /// How many have appeared there.
    pub used: u16,
}

impl Encounter {
    /// What a template says (K1 0x00592430).
    pub(crate) fn read(from: &Ute, content: &Content) -> Self {
        const ONCE: i32 = 1;
        let mut guests: Vec<Guest> = from
            .creatures
            .iter()
            .map(|creature| Guest {
                template: creature.template,
                candidate: Candidate {
                    rating: creature.challenge_rating,
                    is_single: creature.is_single,
                    guaranteed: creature.guaranteed,
                },
            })
            .collect();
        guests.sort_by(|a, b| b.candidate.rating.total_cmp(&a.candidate.rating));
        let difficulty = |row| content.rules()?.encounters().difficulty(row);
        Self {
            active: from.is_active,
            party_only: from.player_only,
            difficulty: from.difficulty_index.map_or(Some(from.difficulty), difficulty).unwrap_or_default(),
            reset_after: (from.resets && from.spawn_option == ONCE).then_some(from.reset_time),
            most_resets: from.respawns,
            least: from.recommended_creatures,
            most: from.max_creatures,
            guests,
            ..Self::default()
        }
    }

    /// The next place in the order of K2, unless there is none.
    fn next_spot(&mut self) -> Option<Spot> {
        let (Queue { share, spot, used }, count) = (&mut self.queue, self.spots.len() as u16);
        if count > 0 && *share == 0 {
            *share = self.waiting.len() as u16 / count;
        }
        // With more places than creatures the share is 0. Then all of them appear at the second place.
        if *used == *share {
            (*used, *spot) = (0, if *spot + 1 < count { *spot + 1 } else { 0 });
        }
        *used += 1;
        self.spots.get(usize::from(*spot)).copied()
    }

    /// The place farthest from a point, as K1 chooses it (K1 0x00591ca0).
    fn farthest_spot(&self, from: Vec3) -> Option<Spot> {
        let distance = |spot: &&Spot| spot.position.distance_squared(from);
        self.spots.iter().rev().max_by(|a, b| distance(a).total_cmp(&distance(b))).copied()
    }
}

impl Spot {
    /// A place as the area has it. Its angle counts with the clock from +Y.
    pub(crate) fn read(from: &SpawnPoint) -> Self {
        let angle = f64::from(FRAC_PI_2) - f64::from(from.orientation);
        Self { position: from.position, orientation: direction(angle) }
    }
}

/// The turn of an encounter (K1 0x00593fb0).
pub(crate) fn take_turn(ctx: &mut Ctx<'_>, id: ObjectId) {
    bring_in(ctx, id);
    reset(ctx, id);
    if part(ctx.world, id).is_some_and(|part| part.active) {
        turn::beat(ctx, id, First::Skipped);
        task::work(ctx, id);
    }
}

/// Lets the next creature appear (K1 0x00591ca0, K2 0x00627fa0). One whose template is missing, or for which there is no
/// room, holds up all others.
fn bring_in(ctx: &mut Ctx<'_>, id: ObjectId) {
    /// How far from its place it may appear, in metres.
    const NEAR: f32 = 20.0;
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(object) = world.objects.get(id) else { return };
    let (own_position, entered) = (object.position(), object.last.entering);
    let entered = world.objects.get(entered).map(Object::position);
    let Some(part) = part_mut(world, id) else { return };
    let Some(name) = part.waiting.first().copied() else { return };
    let spot = match content.game() {
        Game::K1 => entered.and_then(|from| part.farthest_spot(from)),
        Game::K2 => part.next_spot().filter(|_| entered.is_some()),
    };
    let Some(from) = content.get::<Utc>(ResId::new(name, ResType::UTC)) else { return };
    let Some(mut creature) = template::creature(from, content, &mut world.random.turns) else { return };
    creature.template = name;
    if let Some(spot) = spot {
        creature.orientation = spot.orientation;
    }
    if let Some(creature) = creature.creature_mut() {
        creature.encounter = id;
    }
    let creature = world.add(creature);
    let place = spot.and_then(|spot| movement::safe_place(world, content, creature, spot.position, NEAR, Line::Any));
    // Then a place in line with the middle of the encounter will do. The original would like one that the player can't
    // see, but asks whether he sees the middle (K1 0x004bee30).
    let place = place.or_else(|| movement::safe_place(world, content, creature, own_position, NEAR, Line::Free));
    let Some(place) = place else {
        // It is made anew in the next step.
        world.objects.remove(creature);
        world.turns.remove(creature);
        return;
    };
    world.objects.set_position(creature, place);
    from.furnish(world, content, creature);
    area::enter(world, creature, Arrival::New);
    if let Some(part) = part_mut(world, id) {
        part.waiting.remove(0);
        part.alive += 1;
    }
}

/// Becomes active again some time after the last creature died.
fn reset(ctx: &mut Ctx<'_>, id: ObjectId) {
    let now = ctx.world.clock.now();
    let Some(part) = part_mut(ctx.world, id) else { return };
    let (Some(after), Some(ended)) = (part.reset_after, part.ended) else { return };
    let is_time = now.since(ended) >= u64::try_from(after).unwrap_or(0) * 1000;
    if is_time && (part.resets < part.most_resets || part.most_resets == -1) {
        part.resets += 1;
        part.ended = None;
        set_active(ctx, id, true);
        if let Some(part) = part_mut(ctx.world, id) {
            part.budget = 0.0;
        }
    }
}

/// Turns an encounter on or off. Enemies who are there already make it start at once (K1 0x00593c50).
fn set_active(ctx: &mut Ctx<'_>, id: ObjectId, active: bool) {
    let Some(part) = part_mut(ctx.world, id) else { return };
    part.active = active;
    if active {
        start(ctx, id, ObjectId::INVALID);
    }
}

/// Chooses the creatures of an encounter that is active, when there is an enemy in it. `entrant` has just come in and may
/// have gone right through (K1 0x00593be0, K2 0x00627cf0).
pub(crate) fn start(ctx: &mut Ctx<'_>, id: ObjectId, entrant: ObjectId) {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let is_ready = part(world, id).is_some_and(|part| part.active && !part.started);
    if !is_ready || !is_entered(world, id, entrant) {
        return;
    }
    let rules = content.rules().map(ke_rules::Rules::encounters);
    let enemies = rules.map_or(0.0, |rules| enemies(world, rules, id));
    let mut dice = world.random.places.clone();
    let Some(part) = part_mut(world, id) else { return };
    let candidates: Vec<Candidate> = part.guests.iter().map(|guest| guest.candidate).collect();
    let crowd = Crowd { least: part.least, most: part.most, alive: part.alive };
    let picks = match (content.game(), rules) {
        (Game::K1, Some(rules)) => {
            part.budget = (rules.budget(enemies, part.difficulty) + f64::from(part.budget)) as f32;
            if part.budget <= 0.0 {
                return;
            }
            rules.choose(&candidates, &mut part.budget, crowd, &mut || dice.draw() as u16)
        }
        (Game::K1, None) => return,
        (Game::K2, _) => choose_any(&candidates, crowd, &mut || dice.draw() as u16),
    };
    part.started = true;
    part.waiting.extend(picks.into_iter().map(|pick| part.guests[pick].template));
    if !part.spots.is_empty() {
        part.queue.share = (part.waiting.len() / part.spots.len()) as u16;
    }
    world.random.places = dice;
}

/// Whether an enemy is in it whom it minds (K1 0x00590da0).
fn is_entered(world: &World, id: ObjectId, entrant: ObjectId) -> bool {
    let (Some(region), Some(part)) = (world.area.region(id), part(world, id)) else { return false };
    let (west, east) = region
        .outline
        .iter()
        .fold((f32::MAX, f32::MIN), |(west, east), corner| (west.min(corner.x), east.max(corner.x)));
    enemies_of(world, id).any(|enemy| {
        let (enemy, position) = (enemy.id(), enemy.position());
        let is_in = enemy == entrant || region.contains(position);
        (west..=east).contains(&position.x) && is_in && (!part.party_only || world.party.contains(enemy))
    })
}

/// What all enemies around the creature that came in last are worth, itself included (K1 0x00591af0).
fn enemies(world: &World, rules: &EncounterRules, id: ObjectId) -> f32 {
    const NEAR: f32 = 30.0;
    let entered = world.objects.get(id).map(|object| object.last.entering).unwrap_or_default();
    let Some(entered) = world.objects.get(entered).filter(|object| object.creature().is_some()) else { return 0.0 };
    let is_near = |a: f32, b: f32| (a - NEAR..=a + NEAR).contains(&b);
    let (center, leader) = (entered.position(), world.party.leader());
    enemies_of(world, id)
        .filter(|enemy| is_near(center.x, enemy.position().x) && is_near(center.y, enemy.position().y))
        .fold(0.0, |sum, enemy| {
            let level = enemy.creature().map_or(0, |creature| creature.sheet.level());
            // Everybody whom the player doesn't control counts half.
            let level = if enemy.id() == leader { level } else { level / 2 };
            (rules.points(level.into()) + f64::from(sum)) as f32
        })
}

/// The living creatures of the area that an encounter takes for enemies, from west to east.
fn enemies_of(world: &World, id: ObjectId) -> impl Iterator<Item = &Object> {
    let creatures = world.objects.placed().iter().filter_map(|other| world.objects.get(*other));
    creatures.filter(move |other| {
        let reputation = || reputation(&world.objects, &world.party, &world.factions, other.id(), id);
        other.creature().is_some() && !world.is_dead(other.id()) && reputation() <= ENEMY
    })
}

/// One of the creatures that an encounter brought in is dead. With the last one it is over (K1 0x00594310).
pub(crate) fn lose(world: &mut World, creature: ObjectId) {
    let Some(from) = world.objects.get(creature).and_then(Object::creature).map(|creature| creature.encounter) else {
        return;
    };
    let now = world.clock.now();
    let Some(part) = part_mut(world, from).filter(|part| part.alive > 0) else { return };
    part.alive -= 1;
    if part.alive == 0 {
        (part.active, part.started) = (false, false);
        part.ended = part.reset_after.map(|_| now);
        world.events.signal(now, from, from, Signal::Exhausted);
    }
}

fn part(world: &World, id: ObjectId) -> Option<&Encounter> {
    world.objects.get(id)?.encounter()
}

fn part_mut(world: &mut World, id: ObjectId) -> Option<&mut Encounter> {
    world.objects.get_mut(id)?.encounter_mut()
}

pub(crate) fn register(table: &mut Table) {
    // About anything but an encounter, K1 gives back how many arguments the action has (K1 0x00537e30, K2 0x0067c610).
    let ask = |ctx: &Ctx<'_>, id: ObjectId, get: fn(&Encounter) -> i32| {
        let none = i32::from(ctx.content.game() == Game::K1);
        part(ctx.world, id).map_or(none, get)
    };
    table.add(Action::GetEncounterActive, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        ask(ctx, id, |encounter| encounter.active.into())
    });
    table.add(Action::SetEncounterActive, |ctx: &mut Ctx<'_>, active: bool, id: ObjectId| set_active(ctx, id, active));
    table.add(Action::GetEncounterSpawnsMax, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        ask(ctx, id, |encounter| encounter.most_resets)
    });
    table.add(Action::SetEncounterSpawnsMax, |ctx: &mut Ctx<'_>, most: i32, id: ObjectId| {
        if let Some(part) = part_mut(ctx.world, id) {
            part.most_resets = most;
        }
    });
    table.add(Action::GetEncounterSpawnsCurrent, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        ask(ctx, id, |encounter| encounter.resets)
    });
    table.add(Action::SetEncounterSpawnsCurrent, |ctx: &mut Ctx<'_>, resets: i32, id: ObjectId| {
        if let Some(part) = part_mut(ctx.world, id) {
            part.resets = resets;
        }
    });
    table.add(Action::GetEncounterDifficulty, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        ask(ctx, id, |encounter| encounter.difficulty)
    });
    // It takes a row of the table and gives back what the row says (K1 0x00590a60).
    table.add(Action::SetEncounterDifficulty, |ctx: &mut Ctx<'_>, row: i32, id: ObjectId| {
        let difficulty = ctx.content.rules().and_then(|rules| rules.encounters().difficulty(row));
        if let (Some(part), Some(difficulty)) = (part_mut(ctx.world, id), difficulty) {
            part.difficulty = difficulty;
        }
    });
}
