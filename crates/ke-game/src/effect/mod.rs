//! What works on creatures and things: how an effect comes, lasts and ends.
//!
//! An effect is a [`ke_script::Effect`], the record that the original keeps in memory and in its saves. Scripts make one, a
//! power or a blow puts it on somebody, and it stays in [`Object::effects`](crate::object::Object::effects) until its time is
//! over or something takes it away. What a kind of effect does when it comes and when it goes is one function each in
//! [`begin`] and [`end`]. Numbers that effects change are not kept anywhere: `object::by_rules` hands the effects to the
//! rules, and those add them up.
//!
//! | File | What is there |
//! |---|---|
//! | `kind.rs` | the kinds of effects and the states of creatures, with the original's numbers |
//! | `leap.rs` | leaping to somebody |
//! | `make.rs` | the script actions that make effects |
//! | `handlers.rs` | the script actions that apply effects, look at them and take them away |
//! | `change.rs` | another body, another faction, and fury |
//! | `numbers.rs` | what effects change, in the words of the rules |
//! | `state.rs` | stunned, asleep, frightened: what a creature can't do then |
//! | `points.rs` | hit points and Force points that come, go or are lent |
//! | `harm.rs` | damage, death, coming back to life, and what they do to other effects |
//! | `mastery.rs` | what comes with being as light or as dark as one can be |
//! | `poison.rs` | poison |
//! | `sight.rs` | what the renderer has to show, and the mark beside a portrait |
//! | `throw.rs` | the thrown lightsaber |

mod change;
mod handlers;
mod harm;
mod kind;
mod leap;
mod make;
mod mastery;
mod numbers;
mod points;
mod poison;
mod sight;
mod state;
mod throw;

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{Immunity, Rules};
use ke_script::Effect;

pub use kind::{Kind, State};
pub use points::moving_points;
pub use sight::Sight;
pub use state::{Condition, Faculties};

pub(crate) use change::count_kill;
pub(crate) use harm::{end_at_death, plain_damage, wear};
pub(crate) use mastery::settle;
pub(crate) use numbers::{ALL_DAMAGE, ALL_RACES};
pub(crate) use points::{absorb, come_along, recover};
pub(crate) use sight::{blur, fade, flash, icons, keep_showing, mark, sound, stop_showing};
pub(crate) use state::{come_out, is_debilitated, is_poisoned, run_state_script};

use crate::combat;
use crate::content::Content;
use crate::event::{Event, What};
use crate::object::{Object, Objects, by_rules};
use crate::script::{Ctx, Table};
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    make::register(table);
    handlers::register(table);
}

/// The effects on an object, ordered by the numbers of their kinds. Of one kind the oldest comes first. Scripts see this
/// order, and some rules depend on it (K1 0x004d14f0).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Effects {
    list: Vec<Arc<Effect>>,
    /// Where `GetNextEffect` goes on. All scripts share it.
    cursor: u16,
}

/// What effects need beside the objects.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "EffectField")]
pub struct Field {
    /// How many effects there have been. The number names the last one, so no two have the same name.
    names: u64,
    /// What is to be seen of effects.
    sights: Vec<Sight>,
    /// How many of those there have been.
    sight_numbers: u32,
    /// Those that can be heard now.
    #[reflect(rebuilt)]
    hums: Vec<sight::Hum>,
    /// Where `GetNextObjectInShape` goes on among the objects of the area. All scripts share it.
    pub(crate) shape_cursor: u32,
    /// K2: whether hit points don't come back by themselves: `DisableHealthRegen`.
    pub(crate) is_healing_off: bool,
}

/// How long an effect lasts, in the lowest bits of its subtype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum Lasting {
    /// It does something and is gone.
    Instant = 0,
    /// Until its time is over.
    Temporary = 1,
    /// Until something takes it away.
    Permanent = 2,
    /// As long as an item is worn.
    Worn = 3,
    /// As long as the creature lives.
    Inborn = 4,
}

const LASTING: u16 = 0x07;
/// The bits that say where an effect comes from, and the value for the Force. The original also has the supernatural and
/// the extraordinary, which only differ in that nothing dispels them.
const NATURE: u16 = 0x18;
const MAGICAL: u16 = 0x08;

/// Whether an effect is new or comes back from a save of the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// It is new. Its time starts now, and the target can be immune to it.
    New,
    /// It was there when the game was saved.
    Restored,
}

/// What becomes of an effect that has come to an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Stays,
    /// It has done what it does, or the object has refused it.
    Gone,
}

/// What an event does to the effects of an object.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "EffectChange")]
pub enum Change {
    /// An effect comes.
    Apply(Arc<Effect>),
    /// All effects with this name end.
    Remove(u64),
}

impl Effects {
    /// All of them, also those that scripts don't see.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Effect> {
        self.list.iter().map(|effect| &**effect)
    }

    /// Those of one kind.
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Effect> {
        self.iter().filter(move |effect| effect.kind == kind as u16)
    }

    /// Whether there is one of this kind.
    pub fn has(&self, kind: Kind) -> bool {
        self.of(kind).next().is_some()
    }

    /// The effects that change numbers, for the rules.
    pub(crate) fn for_rules(&self, objects: &Objects, rules: &Rules) -> Vec<ke_rules::Effect> {
        let is_item = |id| objects.get(id).is_some_and(|object| object.item().is_some());
        self.iter().filter_map(|effect| numbers::by_rules(effect, rules, is_item(effect.creator))).collect()
    }

    /// The places of those effects in the whole list.
    fn places_for_rules(&self, rules: &Rules) -> impl Iterator<Item = usize> {
        (0..).zip(self.iter()).filter(|(_, effect)| numbers::by_rules(effect, rules, false).is_some()).map(|(at, _)| at)
    }

    fn insert(&mut self, effect: Effect) {
        let place = self.list.partition_point(|other| other.kind <= effect.kind);
        self.list.insert(place, Arc::new(effect));
    }

    /// Takes one out. Effects that are alike in everything but whether scripts see them count as the same.
    fn take_out(&mut self, gone: &Effect) {
        let is_it = |effect: &Effect| effect.id == gone.id && effect.kind == gone.kind && effect.ints == gone.ints;
        if let Some(place) = self.list.iter().position(|effect| is_it(effect)) {
            self.list.remove(place);
        }
    }

    /// The effect at a place of the list, to change it.
    fn at_mut(&mut self, place: usize) -> Option<&mut Effect> {
        self.list.get_mut(place).map(Arc::make_mut)
    }
}

impl Field {
    /// A name that no effect had before.
    pub(crate) fn name(&mut self) -> u64 {
        self.names += 1;
        self.names
    }

    /// The name that the next effect gets.
    pub(crate) fn next_name(&self) -> u64 {
        self.names + 1
    }

    /// Gives new effects this name or later ones. Effects from a save have the names before it.
    pub(crate) fn begin_with(&mut self, name: u64) {
        self.names = self.names.max(name.saturating_sub(1));
    }
}

/// One of the whole numbers of an effect. Those that aren't there are 0.
pub(crate) fn int(effect: &Effect, place: usize) -> i32 {
    effect.ints.get(place).copied().unwrap_or(0)
}

fn lasts(effect: &Effect, lasting: Lasting) -> bool {
    effect.subtype & LASTING == lasting as u16
}

/// The same effect, but lasting in this way.
pub(crate) fn lasting(mut effect: Effect, lasting: Lasting) -> Effect {
    effect.subtype = effect.subtype & !LASTING | lasting as u16;
    effect
}

/// The same effect for some seconds.
pub(crate) fn for_seconds(effect: Effect, seconds: f32) -> Effect {
    Effect { duration: seconds, ..lasting(effect, Lasting::Temporary) }
}

/// A new effect by `maker` that does something once. Its numbers are `ints`, the others 0. It belongs to the power whose
/// script the maker is running (K1 0x00503a00).
pub(crate) fn make(world: &mut World, maker: ObjectId, kind: Kind, ints: &[i32]) -> Effect {
    let mut effect = Effect::new(world.effects.name(), kind as u16);
    let power = world.objects.get(maker).and_then(|maker| maker.powers.running);
    (effect.creator, effect.spell) = (maker, power.map_or(-1, |power| i32::from(power.0)));
    set_ints(&mut effect, ints);
    effect
}

/// An effect that belongs to another one: it has its name, lasts as long and comes from the same power and creature, but
/// scripts don't see it (K1 0x00503f70).
fn part_of(whole: &Effect, kind: Kind, ints: &[i32]) -> Effect {
    let mut part = Effect {
        id: whole.id,
        kind: kind as u16,
        subtype: whole.subtype,
        duration: whole.duration,
        expire_day: whole.expire_day,
        expire_time: whole.expire_time,
        creator: whole.creator,
        spell: whole.spell,
        ..Effect::default()
    };
    set_ints(&mut part, ints);
    part
}

fn set_ints(effect: &mut Effect, ints: &[i32]) {
    if effect.ints.len() < ints.len() {
        effect.ints.resize(ints.len(), 0);
    }
    effect.ints[..ints.len()].copy_from_slice(ints);
}

/// Puts an effect on an object, or lets it do at once what it does (K1 0x0052e570, 0x004d14f0).
///
/// A link of which nothing stays but icons and pictures ends at once.
pub(crate) fn apply(ctx: &mut Ctx<'_>, target: ObjectId, effect: Effect) {
    let (name, is_link) = (effect.id, effect.kind == Kind::Link as u16);
    add(ctx, target, effect, Arrival::New);
    // The original also counts two of its pictures as something that stays.
    let stays = |effect: &Effect| match Kind::from_number(effect.kind) {
        Some(Kind::Icon) => false,
        Some(Kind::Visual) => matches!(int(effect, 0), 5000 | 5001),
        _ => true,
    };
    let object = ctx.world.objects.get(target);
    if is_link && !object.is_some_and(|object| object.effects.iter().any(|effect| effect.id == name && stays(effect))) {
        remove(ctx, target, name);
    }
}

/// Puts an effect from a save of the original on an object. Its time goes on, and nobody is immune to it any more. What
/// something else brings back is left out: items those that they have on whoever wears them, and other effects their parts
/// (K1 0x004d1be0).
pub(crate) fn restore(ctx: &mut Ctx<'_>, target: ObjectId, effect: Effect) {
    if !effect.skip_on_load && !lasts(&effect, Lasting::Worn) {
        add(ctx, target, effect, Arrival::Restored);
    }
}

/// Lets an effect come to an object a little later, but before the next object has its turn.
pub(crate) fn apply_later(world: &mut World, target: ObjectId, effect: Effect, millis: u64) {
    let (due, caller) = (world.clock.now() + millis, effect.creator);
    world.events.post(Event { due, caller, target, what: What::Effect(Change::Apply(Arc::new(effect))) });
}

/// Ends all effects with this name in the same way. The original does so for everything that scripts take away.
pub(crate) fn remove_later(world: &mut World, caller: ObjectId, target: ObjectId, name: u64) {
    let due = world.clock.now();
    world.events.post(Event { due, caller, target, what: What::Effect(Change::Remove(name)) });
}

/// Does what an event says (K1 0x004fece0).
pub(crate) fn carry_out(ctx: &mut Ctx<'_>, target: ObjectId, change: Change) {
    match change {
        Change::Apply(effect) => apply(ctx, target, Arc::unwrap_or_clone(effect)),
        Change::Remove(name) => remove(ctx, target, name),
    }
}

/// Puts an effect on an object. Those that it consists of come first, each in its own right.
fn add(ctx: &mut Ctx<'_>, target: ObjectId, mut effect: Effect, arrival: Arrival) {
    let Some(kind) = Kind::from_number(effect.kind) else { return };
    if !ctx.world.objects.contains(target) {
        return;
    }
    // What another effect brings with it comes back with that one.
    effect.skip_on_load = !effect.exposed;
    if begin(ctx, target, kind, &mut effect, arrival) == Fate::Gone {
        return;
    }
    if lasts(&effect, Lasting::Temporary) && arrival == Arrival::New {
        let end = ctx.world.clock.now() + (f64::from(effect.duration) * 1000.0) as u64;
        [effect.expire_day, effect.expire_time] = ctx.world.clock.day_and_time(end);
    }
    let by = effect.creator;
    let insert = |ctx: &mut Ctx<'_>| {
        if let Some(object) = ctx.world.objects.get_mut(target) {
            object.effects.insert(effect);
        }
    };
    if matches!(kind, Kind::AbilityIncrease | Kind::AbilityDecrease) {
        points::moving_points_by(ctx, target, by, insert);
    } else {
        insert(ctx);
    }
}

/// What an effect does when it comes, and whether it stays.
fn begin(ctx: &mut Ctx<'_>, target: ObjectId, kind: Kind, effect: &mut Effect, arrival: Arrival) -> Fate {
    match kind {
        Kind::Link => link(ctx, target, effect, arrival),
        Kind::State => state::enter(ctx, target, effect, arrival),
        Kind::RulingState => state::rule(ctx, target, effect, arrival),
        Kind::Disguise => change::disguise(ctx, target, effect, arrival),
        Kind::FactionChange => change::convert(ctx, target, effect, arrival),
        Kind::Fury => change::enrage(ctx.world, target),
        Kind::Blindness => state::blind(ctx, target, effect, arrival),
        Kind::LostFaculties => state::lose_faculties(ctx.world, target, effect),
        Kind::Entangled => state::entangle(ctx, target, effect, arrival),
        Kind::Knockdown => state::knock_down(ctx, target, effect, arrival),
        Kind::ForcePush => state::push(ctx, target, effect, arrival),
        Kind::Haste | Kind::Slow => state::hurry(ctx, target, kind, effect, arrival),
        Kind::Hastened | Kind::Slowed => state::change_pace(ctx, target, kind, effect, arrival),
        Kind::SpeedIncrease | Kind::SpeedDecrease => state::change_speed(ctx, target, kind, effect),
        Kind::CannotRun => state::keep_from_running(ctx.world, target),
        Kind::Damage => harm::hurt(ctx, target, effect),
        Kind::ShieldBreaker => harm::break_shields(ctx, target),
        Kind::AssassinAcid => harm::burn(ctx, target, effect),
        Kind::Death => harm::die(ctx, target, effect),
        Kind::Resurrection => harm::revive(ctx, target, effect),
        Kind::Regenerate => points::start_regeneration(ctx.world, effect),
        Kind::Heal => points::heal(ctx, target, effect),
        Kind::LentHitPoints => points::lend_hit_points(ctx.world, target, effect),
        Kind::LentForcePoints => points::lend_force_points(ctx.world, target, effect),
        Kind::ForceDrain | Kind::ForcePointsLoss => points::lose_force_points(ctx.world, target, effect),
        Kind::ForcePointsGain => points::gain_force_points(ctx, target, effect),
        Kind::Poison => poison::enter(ctx, target, effect, arrival),
        Kind::PureLight | Kind::PureDark => mastery::enter(ctx, target, effect, arrival),
        Kind::Visual => sight::show(ctx, target, effect),
        Kind::LightsaberThrow => throw::throw(ctx, target, effect),
        Kind::ForceJump => leap::prepare(ctx, target, effect),
        Kind::Landing => leap::leap(ctx, target, effect),
        Kind::Beam => sight::show_beam(ctx, target, effect, arrival),
        Kind::Icon => sight::show_icon(ctx, target, effect),
        Kind::ForceShield => sight::raise_shield(ctx, target, effect),
        Kind::ForceResisted => sight::show_resisted(ctx, target, effect),
        Kind::ForceFizzle => sight::show_fizzle(ctx, target),
        // One at a time: another one is refused (K1 0x004d83a0, 0x004d8420).
        Kind::AssuredHit | Kind::AssuredDeflection => {
            let object = ctx.world.objects.get(target).filter(|object| object.creature().is_some());
            if object.is_some_and(|object| !object.effects.has(kind)) { Fate::Stays } else { Fate::Gone }
        }
        // A chance outside of 1 to 100 percent is none (K1 0x004dcfc0).
        Kind::MissChance | Kind::Concealment if !(1..=100).contains(&int(effect, 0)) => Fate::Gone,
        Kind::AbilityIncrease
        | Kind::AbilityDecrease
        | Kind::AttackIncrease
        | Kind::AttackDecrease
        | Kind::DamageIncrease
        | Kind::DamageDecrease
        | Kind::DefenceIncrease
        | Kind::DefenceDecrease
        | Kind::SaveIncrease
        | Kind::SaveDecrease
        | Kind::SkillIncrease
        | Kind::SkillDecrease
        | Kind::DamageImmunityIncrease
        | Kind::DamageImmunityDecrease
        | Kind::ForceResistanceIncrease
        | Kind::ForceResistanceDecrease => change_number(ctx, target, kind, effect, arrival),
        _ => Fate::Stays,
    }
}

/// What ends with an effect. It is still in the list then.
fn end(ctx: &mut Ctx<'_>, target: ObjectId, kind: Kind, effect: &Effect) {
    match kind {
        Kind::State => state::leave(ctx, target, effect),
        Kind::RulingState => state::stop_ruling(ctx, target, effect),
        Kind::Disguise => change::undisguise(ctx, target),
        Kind::FactionChange => change::revert(ctx, target, effect),
        Kind::Fury => change::soothe(ctx.world, target, effect),
        Kind::LostFaculties => state::regain_faculties(ctx.world, target, effect),
        Kind::Entangled => state::look_again(ctx, target),
        Kind::Knockdown => state::get_up(ctx, target),
        Kind::ForcePush => state::land(ctx, target),
        Kind::Haste | Kind::Slow => state::calm_down(ctx, target, kind),
        Kind::SpeedIncrease | Kind::SpeedDecrease => state::restore_speed(ctx, target, effect),
        Kind::CannotRun => state::let_run(ctx.world, target, effect),
        Kind::LentHitPoints => points::take_back_hit_points(ctx, target, effect),
        Kind::LentForcePoints => points::take_back_force_points(ctx.world, target, effect),
        Kind::Poison => poison::leave(ctx.world, target, effect),
        Kind::Visual => sight::hide(ctx.world, target, effect),
        _ => {}
    }
}

/// A link dissolves into its two parts. They take over its name, its time and whom it is from (K1 0x004db8a0, 0x00504240).
fn link(ctx: &mut Ctx<'_>, target: ObjectId, link: &Effect, arrival: Arrival) -> Fate {
    for part in link.links.iter().flatten() {
        let nature = if link.subtype & NATURE == 0 { part.subtype } else { link.subtype };
        let part = Effect {
            id: link.id,
            subtype: link.subtype & LASTING | nature & NATURE,
            duration: link.duration,
            expire_day: link.expire_day,
            expire_time: link.expire_time,
            creator: link.creator,
            spell: link.spell,
            ..Effect::clone(part)
        };
        add(ctx, target, part, arrival);
    }
    Fate::Gone
}

/// An effect that changes a number stays unless it changes nothing or the target is protected.
fn change_number(ctx: &Ctx<'_>, target: ObjectId, kind: Kind, effect: &Effect, arrival: Arrival) -> Fate {
    let world = &*ctx.world;
    let Some(object) = world.objects.get(target) else { return Fate::Gone };
    if object.creature().is_none() {
        // Things have neither abilities nor skills. Everything else stays with them and does nothing.
        let is_foreign =
            matches!(kind, Kind::AbilityIncrease | Kind::AbilityDecrease | Kind::SkillIncrease | Kind::SkillDecrease);
        return if is_foreign { Fate::Gone } else { Fate::Stays };
    }
    // The dead don't change (K1 0x004d84d0, 0x004d8590).
    let is_ability = matches!(kind, Kind::AbilityIncrease | Kind::AbilityDecrease);
    if is_ability && arrival == Arrival::New && combat::is_out(world, target) {
        return Fate::Gone;
    }
    let rule = ctx.content.rules().and_then(|rules| numbers::by_rules(effect, rules, false));
    let is_refused = rule.is_some_and(|rule| {
        rule.kind.is_refused(object.plot, |danger| is_immune(world, ctx.content, target, danger, effect.creator))
    });
    if is_refused { Fate::Gone } else { Fate::Stays }
}

/// Whether something keeps an effect of `by` from a creature (K1 0x005a6960).
pub(crate) fn is_immune(world: &World, content: &Content, id: ObjectId, danger: Immunity, by: ObjectId) -> bool {
    let opponent = by_rules(world, content, by, |it| it.as_opponent());
    by_rules(world, content, id, |creature| creature.is_immune(danger, opponent)).unwrap_or(false)
}

/// The effect at a place of an object's list.
fn at(world: &World, id: ObjectId, place: usize) -> Option<Arc<Effect>> {
    world.objects.get(id)?.effects.list.get(place).cloned()
}

/// Ends all effects with this name: those of a link, and everything that they brought with them (K1 0x004d06c0).
pub(crate) fn remove(ctx: &mut Ctx<'_>, id: ObjectId, name: u64) {
    let mut place = 0;
    while let Some(effect) = at(ctx.world, id, place) {
        if effect.id == name {
            remove_one(ctx, id, &effect);
        } else {
            place += 1;
        }
    }
}

/// Ends one effect and leaves the others with the same name (K1 0x004d05c0).
fn remove_one(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) {
    let kind = Kind::from_number(effect.kind);
    if let Some(kind) = kind {
        end(ctx, id, kind, effect);
    }
    let take_out = |ctx: &mut Ctx<'_>| {
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.effects.take_out(effect);
        }
    };
    if matches!(kind, Some(Kind::AbilityIncrease | Kind::AbilityDecrease)) {
        points::moving_points_by(ctx, id, effect.creator, take_out);
    } else {
        take_out(ctx);
    }
}

/// Ends everything that isn't worn or inborn, the last one first. The creature takes orders again (K1 0x004d0940).
pub(crate) fn clear(ctx: &mut Ctx<'_>, id: ObjectId) {
    let stays = |effect: &Effect| {
        lasts(effect, Lasting::Worn) || lasts(effect, Lasting::Inborn) || effect.kind == Kind::RulingState as u16
    };
    let Some(count) = ctx.world.objects.get(id).map(|object| object.effects.list.len()) else { return };
    if count == 0 {
        return;
    }
    let mut place = count;
    while place > 0 {
        place -= 1;
        let Some(effect) = at(ctx.world, id, place) else { continue };
        if !stays(&effect) {
            remove_one(ctx, id, &effect);
            place = ctx.world.objects.get(id).map_or(0, |object| object.effects.list.len());
        }
    }
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.commandable = true;
    }
}

/// Lets time pass for the effects of an object: points come back, poison works, and what is over ends (K1 0x004d1730).
///
/// Whenever something changed, the original starts again with the first effect.
pub(crate) fn update(ctx: &mut Ctx<'_>, id: ObjectId) {
    let calendar = ctx.world.clock.day_and_time(ctx.world.clock.now());
    let is_over =
        |effect: &Effect| lasts(effect, Lasting::Temporary) && calendar > [effect.expire_day, effect.expire_time];
    let works = |effect: &Effect| [Kind::Regenerate, Kind::Poison].iter().any(|kind| *kind as u16 == effect.kind);
    let mut first = 0;
    while let Some(object) = ctx.world.objects.get(id) {
        let mut rest = object.effects.list.iter().enumerate().skip(first);
        let Some((place, effect)) = rest.find(|(_, effect)| works(effect) || is_over(effect)) else { return };
        let effect = Arc::clone(effect);
        let has_changed = match Kind::from_number(effect.kind) {
            Some(Kind::Regenerate) => points::regenerate(ctx, id, place, &effect),
            Some(Kind::Poison) => {
                poison::work(ctx, id, place, &effect);
                false
            }
            _ => false,
        };
        first = if is_over(&effect) {
            remove(ctx, id, effect.id);
            0
        } else if has_changed {
            0
        } else {
            place + 1
        };
    }
}

/// How many effects one object can have.
const MOST: usize = 1000;
/// How many of those that last for a time go when there are more, and how many of those that stay.
const TOO_MANY: usize = 21;

/// Takes some effects away from an object that has too many of them (K1 0x0057f4a0, 0x004d0870). There are scripts that
/// give somebody the same effect again and again.
pub(crate) fn thin_out(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.objects.get(id).is_none_or(|object| object.effects.list.len() <= MOST) {
        return;
    }
    for lasting in [Lasting::Temporary, Lasting::Permanent] {
        let (mut place, mut gone) = (0, 0);
        while let Some(effect) = at(ctx.world, id, place).filter(|_| gone < TOO_MANY) {
            place += 1;
            if lasts(&effect, lasting) {
                remove(ctx, id, effect.id);
                // The original goes on with the second effect of the list.
                place = 1;
                gone += 1;
            }
        }
    }
}

/// An object's effects, to change them.
fn effects_mut(world: &mut World, id: ObjectId) -> Option<&mut Effects> {
    world.objects.get_mut(id).map(|object: &mut Object| &mut object.effects)
}
