//! What a creature can't do any more: states such as sleep and fear, knockdown, nets, haste and slowness.

use std::sync::Arc;

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{Change, FeatId, Immunity, SpeedFactor};
use ke_script::Effect;

use super::numbers::{ALL_DAMAGE, ALL_RACES, by_rules};
use super::{
    Arrival, Fate, Kind, Lasting, State, add, apply, change_number, for_seconds, int, is_immune, lasting, make,
    part_of, remove,
};
use crate::ai;
use crate::combat;
use crate::content::Content;
use crate::movement::{self, Stop};
use crate::object::{Creature, Hook, Object};
use crate::script::Ctx;
use crate::task;
use crate::world::World;

/// What effects have made of a creature. It follows from the list of its effects, but also from the order in which they came
/// and went, so it is kept.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Condition {
    /// The state that rules it: the strongest of all it is in.
    pub state: Option<State>,
    /// What it is able to do.
    pub faculties: Faculties,
    /// By how much it is faster or slower than usual.
    pub speed: SpeedFactor,
    /// Whether it can only walk.
    pub cannot_run: bool,
    /// Hit points on top of its own, which go first.
    pub lent_hit_points: i32,
    /// Force points on top of its own. Below 0 when it has used up lent ones and had to give them back.
    pub lent_force_points: i32,
    /// The part of a hit point that has come back by itself, until it is a whole one.
    pub due_hit_points: f32,
    /// The same of a Force point.
    pub due_force_points: f32,
    /// The effect that poisons it. There is one at a time.
    pub poison: Option<u64>,
    /// K2: how many enemies it has killed since its fury began, up to 6.
    pub fury: Option<u8>,
}

/// What a creature is able to do, as a set of bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Faculties(u16);

impl Faculties {
    /// Everything.
    pub const ALL: Self = Self(u16::MAX);
    /// Nothing at all, like the dead.
    pub const NONE: Self = Self(0);

    const LEGS: u16 = 0x02;
    const HANDS: u16 = 0x04;
    const VOICE: u16 = 0x08;
    const WEAPON: u16 = 0x80;

    /// Whether it can walk (K1 0x0051f4f0).
    pub fn can_move(self) -> bool {
        self.0 & Self::LEGS != 0
    }

    /// Whether it can attack (K1 0x005bbbf0).
    pub fn can_attack(self) -> bool {
        self.0 & Self::HANDS != 0 && self.0 & Self::WEAPON != 0
    }

    /// Whether it can use powers (K1 0x005aaa30).
    pub fn can_use_powers(self) -> bool {
        self.0 & Self::VOICE != 0
    }

    /// Those that an effect leaves. Its number has a 0 for each one that it takes away.
    fn without(self, effect: &Effect) -> Self {
        Self(self.0 & int(effect, 0) as u16)
    }
}

impl Default for Faculties {
    fn default() -> Self {
        Self::ALL
    }
}

/// Which faculties an effect takes away, as the number that it holds.
mod lost {
    /// The legs.
    pub const LEGS: i32 = -3;
    /// Legs, hands and voice.
    pub const LIMBS: i32 = -15;
    /// Those and the senses.
    pub const EVERYTHING_BUT_LIFE: i32 = -351;
    /// A bit that nothing in the original asks for.
    pub const NOTHING: i32 = -257;
}

fn creature_mut(world: &mut World, id: ObjectId) -> Option<&mut Creature> {
    world.objects.get_mut(id).and_then(Object::creature_mut)
}

/// Whether a creature can't act of its own will. A member of the party that lies on the ground can't either (K1 0x005b4880).
pub(crate) fn is_debilitated(world: &World, id: ObjectId) -> bool {
    let condition = world.objects.get(id).and_then(Object::creature).map(|creature| &creature.condition);
    condition.is_some_and(|condition| condition.state.is_some()) || combat::is_down(world, id)
}

/// Whoever does something hostile can be seen again, and nothing keeps his enemies from him (K1 0x004f5f70).
pub(crate) fn come_out(ctx: &mut Ctx<'_>, id: ObjectId) {
    let ends = |effect: &&Effect| match Kind::from_number(effect.kind) {
        Some(Kind::Invisibility) => int(effect, 0) == 1,
        Some(Kind::Sanctuary) => true,
        _ => false,
    };
    while let Some(name) = ctx.world.objects.get(id).and_then(|it| it.effects.iter().find(ends)).map(|effect| effect.id)
    {
        remove(ctx, id, name);
    }
}

/// Whether something poisons a creature.
pub(crate) fn is_poisoned(object: &Object) -> bool {
    object.creature().is_some_and(|creature| creature.condition.poison.is_some())
}

/// A creature gets into a state, unless something protects it (K1 0x004e1c20, K2 0x0059cba0).
///
/// The strongest state rules. The others wait until it is over.
pub(super) fn enter(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    let Some(creature) = ctx.world.objects.get(id).and_then(Object::creature) else { return Fate::Stays };
    let Some(state) = State::from_number(int(effect, 0)) else { return Fate::Stays };
    let ruling = creature.condition.state;
    if is_protected(ctx, id, state, effect) {
        return Fate::Gone;
    }
    add(ctx, id, part_of(effect, Kind::LostFaculties, &[lost::NOTHING]), arrival);
    if ruling >= Some(state) {
        return Fate::Stays;
    }
    if let Some(creature) = creature_mut(ctx.world, id) {
        creature.condition.state = Some(state);
    }
    dethrone(ctx, id);
    let ruling = Effect { spell: effect.spell, ..make(ctx.world, effect.creator, Kind::RulingState, &[state as i32]) };
    add(ctx, id, Effect { exposed: false, ..lasting(ruling, Lasting::Inborn) }, arrival);
    Fate::Stays
}

/// Whether a creature can't get into a state. States of cutscenes pass most of these questions over.
fn is_protected(ctx: &Ctx<'_>, id: ObjectId, state: State, effect: &Effect) -> bool {
    /// Feats that keep some states away.
    const HORROR: FeatId = FeatId(98);
    const STUN: FeatId = FeatId(99);
    const PARALYSIS: FeatId = FeatId(100);
    /// Only K2 has this one.
    const FEAR: FeatId = FeatId(200);
    let (world, content) = (&*ctx.world, ctx.content);
    let is_scripted = int(effect, 1) != 0;
    let is_k2 = content.game() == Game::K2;
    let is_immune = |danger| is_immune(world, content, id, danger, effect.creator);
    let has_feat = |feat| crate::object::by_rules(world, content, id, |it| it.has_feat(feat)).unwrap_or(false);
    if !is_scripted && is_link_immune(world, content, id, effect) {
        return true;
    }
    match state {
        State::Asleep => is_immune(Immunity::Sleep),
        State::Confused => is_immune(Immunity::Confusion),
        State::DroidConfused => is_immune(Immunity::DroidConfusion),
        State::Frightened => is_immune(Immunity::Fear) || is_k2 && has_feat(FEAR),
        _ if is_scripted => false,
        State::Paralysed => is_immune(Immunity::Paralysis) || has_feat(PARALYSIS),
        State::Stunned => is_immune(Immunity::Stun) || has_feat(STUN) || has_feat(PARALYSIS),
        State::Horrified => has_feat(HORROR) || is_k2 && has_feat(FEAR),
        State::MindTricked => is_immune(Immunity::MindAffecting),
        State::KnockedDown => is_immune(Immunity::Knockdown),
        _ => false,
    }
}

/// Whether a creature is immune to an effect or to a part of a link. `gameeffects.2da` says which immunities keep an effect
/// away, one column for each. Immunities against certain opponents don't count (K1 0x005a6a90, 0x005a5aa0, K2 0x006bc730).
pub(super) fn is_link_immune(world: &World, content: &Content, id: ObjectId, effect: &Effect) -> bool {
    let row = Kind::from_number(effect.kind).and_then(|kind| {
        Some(match kind {
            Kind::State => match State::from_number(int(effect, 0))? {
                State::Horrified => 13,
                State::Choked => 15,
                State::Paralysed => 18,
                State::Stunned => 19,
                State::DroidStunned => 21,
                State::Confused => 22,
                State::Asleep => 23,
                State::Frightened => 24,
                State::Scrambled => 25,
                State::MindTricked => 26,
                _ => return None,
            },
            Kind::Entangled => 1,
            Kind::Poison => 2,
            Kind::AbilityDecrease => 3,
            Kind::AttackDecrease => 4,
            Kind::DamageDecrease => 5,
            Kind::DamageImmunityDecrease => 6,
            Kind::DefenceDecrease => 7,
            Kind::SpeedDecrease => 8,
            Kind::SaveDecrease => 9,
            Kind::ForceResistanceDecrease => 10,
            Kind::SkillDecrease => 11,
            Kind::DeflectionDecrease => 12,
            Kind::ForcePointsLoss => 14,
            Kind::PsychicStatic => 16,
            Kind::LightsaberThrow => 17,
            Kind::Death => 20,
            _ => return None,
        })
    });
    let is_kept_away = row.zip(content.table("gameeffects")).is_some_and(|(row, table)| {
        // The first column has the names.
        let columns = table.columns().iter().skip(1).zip(0..);
        let mut dangers = columns.filter(|(name, _)| table.int(row, table.column(name)).is_some_and(|cell| cell != 0));
        dangers.any(|(_, number)| {
            Immunity::from_number(number).is_some_and(|danger| is_immune(world, content, id, danger, ObjectId::INVALID))
        })
    });
    is_kept_away || effect.links.iter().flatten().any(|part| is_link_immune(world, content, id, part))
}

/// Ends the state that rules.
fn dethrone(ctx: &mut Ctx<'_>, id: ObjectId) {
    let ruling = |ctx: &Ctx<'_>| Some(ctx.world.objects.get(id)?.effects.of(Kind::RulingState).next()?.id);
    if let Some(name) = ruling(ctx) {
        remove(ctx, id, name);
    }
}

/// A state is over. The strongest of the others takes its place (K1 0x004e22f0).
pub(super) fn leave(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) {
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    object.commandable = true;
    let Some(creature) = object.creature_mut() else { return };
    creature.condition.state = None;
    // Of two equally strong ones the first counts.
    let mut next: Option<(State, ObjectId)> = None;
    for other in others(ctx.world, id, effect).iter().filter(|other| other.kind == Kind::State as u16) {
        if let Some(state) =
            State::from_number(int(other, 0)).filter(|state| Some(*state) > next.map(|(state, _)| state))
        {
            next = Some((state, other.creator));
        }
    }
    dethrone(ctx, id);
    let Some((state, by)) = next else { return };
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.commandable = false;
        if let Some(creature) = object.creature_mut() {
            creature.condition.state = Some(state);
        }
    }
    let ruling = make(ctx.world, by, Kind::RulingState, &[state as i32]);
    add(ctx, id, Effect { exposed: false, ..lasting(ruling, Lasting::Permanent) }, Arrival::New);
}

/// The effects of an object without this one.
fn others(world: &World, id: ObjectId, effect: &Effect) -> Vec<Arc<Effect>> {
    let Some(object) = world.objects.get(id) else { return Vec::new() };
    let mut others = super::Effects::clone(&object.effects);
    others.take_out(effect);
    others.list
}

/// A state takes hold of a creature: it drops what it does and loses some of its faculties (K1 0x004da330, K2 0x0059de30).
pub(super) fn rule(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    let Some(state) = State::from_number(int(effect, 0)) else { return Fate::Stays };
    let Some(object) = ctx.world.objects.get_mut(id) else { return Fate::Gone };
    let Some(creature) = object.creature_mut() else { return Fate::Stays };
    creature.routine.think_soon();
    if state != State::Pushed {
        object.commandable = true;
        combat::clear_orders(ctx.world, id);
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.commandable = false;
        }
    }
    let weaker_saves = part_of(effect, Kind::SaveDecrease, &[2, 0, 0, ALL_RACES]);
    let picture = |row| part_of(effect, Kind::Visual, &[row]);
    let without = |faculties| part_of(effect, Kind::LostFaculties, &[faculties]);
    let parts = match state {
        State::Confused | State::DroidConfused => vec![],
        State::Frightened => vec![weaker_saves],
        State::DroidStunned => vec![picture(1007), weaker_saves, without(lost::LEGS)],
        State::Stunned | State::MindTricked | State::Scrambled => vec![without(lost::LEGS), picture(2002)],
        State::Paralysed => vec![without(lost::LIMBS)],
        State::Asleep => vec![without(lost::EVERYTHING_BUT_LIFE)],
        State::Choked | State::Horrified | State::Pushed | State::Whirled | State::KnockedDown | State::Crushed => {
            vec![without(lost::LEGS)]
        }
    };
    for part in parts {
        add(ctx, id, part, arrival);
    }
    Fate::Stays
}

/// A state lets go of a creature. It decides what to do next as at the end of a round, and looks around anew (K1 0x004da870,
/// K2 0x0059e860).
pub(super) fn stop_ruling(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) {
    let Some(state) = State::from_number(int(effect, 0)) else { return };
    // Whoever was frightened doesn't get this script.
    if state != State::Frightened {
        ctx.run_hook(id, Hook::EndRound);
    }
    look_again(ctx, id);
}

/// Everybody but the player's character forgets whom it noticed, and looks around as if it had just come.
pub(super) fn look_again(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.party.player == id {
        return;
    }
    if let Some(creature) = creature_mut(ctx.world, id) {
        creature.routine.senses.forget(|_| true);
        ai::look_around(ctx.world, ctx.content, id);
    }
}

/// Runs the script for the state of a creature after its heartbeat. Fear and confusion are nothing but these scripts (K1
/// 0x004eb6e0, K2 0x0056b8a0).
pub(crate) fn run_state_script(ctx: &mut Ctx<'_>, id: ObjectId) {
    let state = ctx.world.objects.get(id).and_then(Object::creature).and_then(|creature| creature.condition.state);
    let row = match state {
        Some(State::Confused) => 3,
        Some(State::Frightened) => 2,
        _ => return,
    };
    let table = ctx.content.table("statescripts");
    let script = table.and_then(|table| table.text(row, table.column("SCRIPTNAME"))).and_then(ResRef::new);
    if let Some(script) = script {
        ctx.run(script, id);
    }
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.commandable = false;
    }
}

/// Takes faculties away (K1 0x004da050).
pub(super) fn lose_faculties(world: &mut World, id: ObjectId, effect: &Effect) -> Fate {
    if let Some(creature) = creature_mut(world, id) {
        creature.condition.faculties = creature.condition.faculties.without(effect);
    }
    Fate::Stays
}

/// Gives back those that no other effect takes away. The dead get none back (K1 0x004e1a70).
pub(super) fn regain_faculties(world: &mut World, id: ObjectId, effect: &Effect) {
    let others = others(world, id, effect);
    let Some(creature) = creature_mut(world, id) else { return };
    if creature.condition.faculties != Faculties::NONE {
        let others = others.iter().filter(|other| other.kind == Kind::LostFaculties as u16);
        creature.condition.faculties = others.fold(Faculties::ALL, |left, other| left.without(other));
    }
}

/// A creature sticks to the ground (K1 0x004d9720).
pub(super) fn entangle(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    const DEXTERITY: i32 = 1;
    let Some(object) = ctx.world.objects.get(id) else { return Fate::Gone };
    if object.creature().is_none() {
        return Fate::Stays;
    }
    if object.plot || is_immune(ctx.world, ctx.content, id, Immunity::Entangle, effect.creator) {
        return Fate::Gone;
    }
    task::clear(ctx.world, id);
    add(ctx, id, part_of(effect, Kind::AttackDecrease, &[2, 0, ALL_RACES]), arrival);
    add(ctx, id, part_of(effect, Kind::AbilityDecrease, &[DEXTERITY, 4]), arrival);
    add(ctx, id, part_of(effect, Kind::LostFaculties, &[lost::LEGS]), arrival);
    Fate::Stays
}

/// In an effect that blinds: that it does so to a creature. The other number of the original, for darkness, is never used.
pub(super) const BLIND: i32 = 16;

/// Blinds a creature. Half of its attacks miss then, and all of them are at somebody whom it doesn't see (K2 0x005a5990).
pub(super) fn blind(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    /// A row of `visualeffects.2da`.
    const PICTURE: i32 = 5002;
    let Some(object) = ctx.world.objects.get(id).filter(|object| object.creature().is_some()) else {
        return Fate::Gone;
    };
    if int(effect, 0) != BLIND
        || object.plot
        || is_immune(ctx.world, ctx.content, id, Immunity::Blindness, effect.creator)
    {
        return Fate::Gone;
    }
    for (kind, number) in [(Kind::MissChance, 50), (Kind::Vision, 4), (Kind::Visual, PICTURE)] {
        add(ctx, id, part_of(effect, kind, &[number]), arrival);
    }
    Fate::Stays
}

/// A creature falls. In K2 somebody who lies there already doesn't fall again, and lying there is a state (K1 0x004d99b0, K2
/// 0x0059b8d0).
pub(super) fn knock_down(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    /// How much longer than the effect a creature lacks something that nobody asks for.
    const GETTING_UP: f32 = 1.5;
    let is_k2 = ctx.content.game() == Game::K2;
    let Some(object) = ctx.world.objects.get(id) else { return Fate::Gone };
    let Some(creature) = object.creature() else { return Fate::Stays };
    let lies = is_k2 && creature.condition.state == Some(State::KnockedDown);
    if object.plot || lies || is_immune(ctx.world, ctx.content, id, Immunity::Knockdown, effect.creator) {
        return Fate::Gone;
    }
    if combat::is_out(ctx.world, id) {
        return Fate::Stays;
    }
    let part = part_of(effect, Kind::LostFaculties, &[lost::NOTHING]);
    add(ctx, id, Effect { duration: effect.duration + GETTING_UP, ..part }, arrival);
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.commandable = false;
    }
    if is_k2 {
        let state = part_of(effect, Kind::State, &[State::KnockedDown as i32]);
        add(ctx, id, lasting(state, Lasting::Temporary), Arrival::New);
    }
    Fate::Stays
}

/// The Force throws a creature away from whoever uses it, or from a place (K1 0x004e3800, K2 0x005a7e70).
pub(super) fn push(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    /// How far, in metres, when the effect doesn't say it.
    const USUAL: f32 = 5.0;
    let maker = ctx.world.objects.get(effect.creator).map(Object::position);
    let Some(maker) = maker.filter(|_| arrival == Arrival::New && creature_mut(ctx.world, id).is_some()) else {
        return Fate::Stays;
    };
    let [x, y, z, distance] = effect.floats;
    let (is_from_place, ignores_walls) = (int(effect, 0) != 0, int(effect, 1) != 0);
    let center = if is_from_place { Vec3::new(x, y, z) } else { maker };
    let distance = if distance == 0.0 { USUAL } else { distance };
    let stop = if is_from_place && ignores_walls { Stop::Nothing } else { Stop::Anything };
    movement::push(ctx.world, ctx.content, id, center, distance, stop);
    let state = part_of(effect, Kind::State, &[State::Pushed as i32]);
    add(ctx, id, lasting(state, Lasting::Temporary), Arrival::New);
    Fate::Stays
}

/// Whoever was thrown needs some time to come to himself (K1 0x004de400).
pub(super) fn land(ctx: &mut Ctx<'_>, id: ObjectId) {
    const DAZE: f32 = 2.55;
    combat::face(ctx.world, id, ObjectId::INVALID);
    let lost = make(ctx.world, ObjectId::INVALID, Kind::LostFaculties, &[lost::EVERYTHING_BUT_LIFE]);
    apply(ctx, id, for_seconds(lost, DAZE));
}

/// It gets up again, if it lives (K1 0x004d9c50).
pub(super) fn get_up(ctx: &mut Ctx<'_>, id: ObjectId) {
    if combat::is_out(ctx.world, id) {
        return;
    }
    if let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.creature().is_some()) {
        object.commandable = true;
    }
}

/// Haste and slowness cancel each other, and more of one counts no more than one (K1 0x004e2a90).
pub(super) fn hurry(ctx: &mut Ctx<'_>, id: ObjectId, kind: Kind, effect: &Effect, arrival: Arrival) -> Fate {
    let Some(object) = ctx.world.objects.get(id) else { return Fate::Gone };
    if object.creature().is_none() {
        return Fate::Stays;
    }
    if kind == Kind::Slow && is_immune(ctx.world, ctx.content, id, Immunity::Slow, effect.creator) {
        return Fate::Gone;
    }
    let before = pace(object);
    let after = before + if kind == Kind::Haste { 1 } else { -1 };
    set_pace(ctx, id, before, after, effect.spell, arrival);
    Fate::Stays
}

/// One of them is over (K1 0x004e2d50).
pub(super) fn calm_down(ctx: &mut Ctx<'_>, id: ObjectId, kind: Kind) {
    let Some(object) = ctx.world.objects.get(id).filter(|object| object.creature().is_some()) else { return };
    let before = pace(object);
    let after = before - if kind == Kind::Haste { 1 } else { -1 };
    set_pace(ctx, id, before, after, -1, Arrival::New);
}

/// How much more haste than slowness there is.
fn pace(object: &Object) -> i32 {
    object.effects.of(Kind::Haste).count() as i32 - object.effects.of(Kind::Slow).count() as i32
}

fn set_pace(ctx: &mut Ctx<'_>, id: ObjectId, before: i32, after: i32, spell: i32, arrival: Arrival) {
    let (before, after) = (before.signum(), after.signum());
    if before == after {
        return;
    }
    let of_sign = |sign: i32| if sign > 0 { Kind::Hastened } else { Kind::Slowed };
    if before == 0 {
        let pace = Effect { spell, exposed: false, ..make(ctx.world, ObjectId::INVALID, of_sign(after), &[]) };
        add(ctx, id, lasting(pace, Lasting::Inborn), arrival);
        return;
    }
    let object = ctx.world.objects.get(id);
    if let Some(name) = object.and_then(|object| Some(object.effects.of(of_sign(before)).next()?.id)) {
        remove(ctx, id, name);
    }
}

/// What haste and slowness are made of (K1 0x004db8f0, 0x004dba50).
pub(super) fn change_pace(ctx: &mut Ctx<'_>, id: ObjectId, kind: Kind, effect: &Effect, arrival: Arrival) -> Fate {
    const DODGE: i32 = 0;
    const REFLEX: i32 = 2;
    if ctx.world.objects.get(id).is_none_or(|object| object.creature().is_none()) {
        return Fate::Stays;
    }
    let part = |kind, ints: &[i32]| part_of(effect, kind, ints);
    let defence = |amount| [DODGE, amount, ALL_RACES, 0, 0, ALL_DAMAGE];
    let parts = if kind == Kind::Hastened {
        vec![part(Kind::SpeedIncrease, &[150]), part(Kind::DefenceIncrease, &defence(4))]
    } else {
        vec![
            part(Kind::SpeedDecrease, &[50]),
            part(Kind::DefenceDecrease, &defence(2)),
            part(Kind::AttackDecrease, &[2, 0, ALL_RACES]),
            part(Kind::SaveDecrease, &[2, REFLEX, 0, ALL_RACES]),
            part(Kind::CannotRun, &[]),
        ]
    };
    for part in parts {
        add(ctx, id, part, arrival);
    }
    Fate::Stays
}

/// Makes a creature faster or slower (K1 0x004da910, 0x004da990).
pub(super) fn change_speed(ctx: &mut Ctx<'_>, id: ObjectId, kind: Kind, effect: &mut Effect) -> Fate {
    if ctx.world.objects.get(id).is_none_or(|object| object.creature().is_none()) {
        return Fate::Stays;
    }
    if change_number(ctx, id, kind, effect, Arrival::New) == Fate::Gone {
        return Fate::Gone;
    }
    // Up to 99 an increase is a percentage on top. From then on the effect says it as a share of the usual speed.
    if kind == Kind::SpeedIncrease && effect.ints[0] < 100 {
        effect.ints[0] += 100;
    }
    let change = if kind == Kind::SpeedIncrease { Change::Increase } else { Change::Decrease };
    if let Some(creature) = creature_mut(ctx.world, id) {
        creature.condition.speed = creature.condition.speed.with(change, int(effect, 0));
    }
    Fate::Stays
}

/// Counts the speed anew when one of these effects ends, without everything that has the same name (K1 0x004e2490).
pub(super) fn restore_speed(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) {
    let Some((object, rules)) = ctx.world.objects.get(id).zip(ctx.content.rules()) else { return };
    let rest = object.effects.iter().filter(|other| other.id != effect.id);
    let rest: Vec<_> = rest.filter_map(|other| by_rules(other, rules, false)).collect();
    if let Some(creature) = creature_mut(ctx.world, id) {
        creature.condition.speed = SpeedFactor::of_the_rest(&rest);
    }
}

/// K1 0x004dc530.
pub(super) fn keep_from_running(world: &mut World, id: ObjectId) -> Fate {
    let Some(object) = world.objects.get_mut(id) else { return Fate::Gone };
    let is_protected = object.plot;
    let Some(creature) = object.creature_mut() else { return Fate::Stays };
    if is_protected {
        return Fate::Gone;
    }
    creature.condition.cannot_run = true;
    Fate::Stays
}

/// K1 0x004e2fe0.
pub(super) fn let_run(world: &mut World, id: ObjectId, effect: &Effect) {
    let is_kept = others(world, id, effect).iter().any(|other| other.kind == Kind::CannotRun as u16);
    if let Some(creature) = creature_mut(world, id) {
        creature.condition.cannot_run = is_kept;
    }
}
