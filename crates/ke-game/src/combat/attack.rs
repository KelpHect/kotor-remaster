use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{BaseItem, Body, FeatId, PowerId, Slot};

use super::clips::Fighter;
use super::round::ATTACK;
use super::{
    Deed, DeedKind, Order, Purpose, Role, alert, blow, close_round, end_round, face, is_helpless, is_out, state,
    state_mut, voice,
};
use crate::animation::{self, Animation};
use crate::content::Content;
use crate::effect::{self, Kind, Lasting};
use crate::faction::{FRIEND, reputation};
use crate::item;
use crate::movement::{self, Gait, Walk};
use crate::object::{Object, Solid, by_rules};
use crate::script::Ctx;
use crate::task::{self, Progress, Task};
use crate::world::World;

/// The wish to attack somebody.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Assault {
    /// Whom.
    pub target: ObjectId,
    /// The way of attacking, if it is a special one.
    pub feat: Option<FeatId>,
    /// How it ends, when a script has decided that.
    pub script: Option<Scripted>,
}

/// An attack in which nothing is left to chance: `CutsceneAttack`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "ScriptedAttack")]
pub struct Scripted {
    /// The clip: a row of `animations.2da`.
    pub clip: i32,
    /// How it ends, with the number that scripts use.
    pub result: i32,
    /// The damage.
    pub damage: i32,
}

impl Assault {
    /// An ordinary attack.
    pub fn on(target: ObjectId) -> Self {
        Self { target, feat: None, script: None }
    }
}

/// Adds an attack to the list of a creature and lets it work on that (K1 0x004fde40).
pub fn order_attack(ctx: &mut Ctx<'_>, id: ObjectId, assault: Assault) {
    plan(ctx.world, id, assault);
    // The player's character drops what it is busy with when a fight begins.
    let is_calm = state(&ctx.world.objects, id).is_some_and(|state| !state.is_alert());
    let is_leader = ctx.world.party.leader() == id;
    if is_calm && is_leader {
        task::clear(ctx.world, id);
    }
    let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.creature().is_some()) else { return };
    begin_list(ctx.content.game(), object);
}

/// Adds a special attack to the list of a creature, in the best way of its kind that the creature knows. By itself that
/// doesn't let the creature work on its list (K1 0x004ecee0).
pub fn use_feat(ctx: &mut Ctx<'_>, id: ObjectId, feat: FeatId, target: ObjectId) {
    let is_attack = |feat: &FeatId| ctx.content.rules().is_some_and(|rules| rules.combat_move(*feat).is_some());
    if let Some(feat) = best_rank(ctx, id, feat).filter(is_attack) {
        plan(ctx.world, id, Assault { feat: Some(feat), ..Assault::on(target) });
    }
}

/// Puts an attack at the end of a creature's list, when there is room and something to attack (K1 0x004d38b0).
fn plan(world: &mut World, id: ObjectId, assault: Assault) {
    if is_gone(world, assault.target) {
        return;
    }
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    state.add(Task::Combat(Order::Attack(assault)));
    if !state.targets.chosen.is_valid() {
        state.targets.chosen = assault.target;
    }
}

fn is_gone(world: &World, id: ObjectId) -> bool {
    !world.objects.contains(id) || world.is_dead(id)
}

/// Lets a creature work on its list: after what it is busy with now, or before that in K2 (K1 0x004fde40, K2 0x00568540).
pub(super) fn begin_list(game: Game, object: &mut Object) {
    let fight = Task::Combat(Order::Fight);
    if object.tasks.waiting().any(|task| *task == fight) {
        return;
    }
    match game {
        Game::K1 => object.tasks.push(fight),
        Game::K2 => object.tasks.push_front(fight),
    }
}

/// How long it takes in a fight to put something on or take it off, in milliseconds (K1 0x004d3c30).
pub(super) const DRESSING: i32 = 1500;

/// Takes the next entry of the list when the round before is over (K1 0x005b6210).
pub(super) fn take_entry(ctx: &mut Ctx<'_>, id: ObjectId) -> Progress {
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return Progress::Over };
    if state.round.is_held() {
        return Progress::Going;
    }
    if state.round.has_acted() || state.list.is_empty() {
        return if state.round.is_running() { Progress::Going } else { Progress::Over };
    }
    let Some(task) = state.list.pop_front() else { return Progress::Over };
    let goes = match &task {
        Task::Combat(Order::Attack(assault)) => set_out(ctx, id, assault.target),
        Task::Item(item::Order::PutOn { .. } | item::Order::TakeOff { .. }) => {
            state.round.hold(id, DRESSING);
            true
        }
        _ => true,
    };
    if goes && let Some(object) = ctx.world.objects.get_mut(id) {
        // Scripts hear of the attack then, and no longer of the fight.
        object.tasks.interrupt_with(task);
    }
    Progress::Later
}

/// Whether a creature sets out to attack somebody now. If it does, everybody near hears of it (K1 0x004fde40).
fn set_out(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId) -> bool {
    let world = &mut *ctx.world;
    if !world.objects.get(id).is_some_and(|object| object.commandable) {
        return false;
    }
    // Nobody attacks a creature that he takes for a friend.
    let is_creature = state(&world.objects, target).is_some();
    if is_creature && reputation(&world.objects, &world.party, &world.factions, target, id) >= FRIEND {
        return false;
    }
    if world.party.leader() == target
        && let Some(state) = state_mut(&mut world.objects, target)
    {
        state.targets.attacker = id;
    }
    alert::announce(ctx, id, id);
    if ctx.world.party.contains(id) && ctx.world.random.combat.below(10) == 0 {
        voice::battle_cry(ctx, id);
    }
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        if !state.targets.chosen.is_valid() {
            state.targets.chosen = target;
        }
        state.stays = false;
    }
    true
}

/// How near a creature has to be for an attack, in metres between the middles of the two.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reach {
    /// Where the clips fit.
    best: f32,
    /// From where it can still attack.
    most: f32,
}

/// Attacks somebody, or first comes near enough for it (K1 0x005bbbf0).
pub(super) fn attack(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault) -> Progress {
    let target = assault.target;
    let can_attack =
        ctx.world.objects.get(id).and_then(Object::creature).is_some_and(|me| me.condition.faculties.can_attack());
    if is_out(ctx.world, id) || !can_attack || target == id {
        abandon(ctx.world, id);
        return Progress::Over;
    }
    if is_out(ctx.world, target) || !is_noticed(ctx.world, id, target) {
        return Progress::Over;
    }
    let (Some(me), Some(them)) = (ctx.world.objects.get(id), ctx.world.objects.get(target)) else {
        return Progress::Over;
    };
    let (from, to) = (me.position(), goal(ctx, me, them));
    let reach = reach(ctx.world, ctx.content, me, them);
    let is_shot = is_shooting(ctx.world, ctx.content, me);
    let is_clear = has_clear_view(ctx, me, to, target);
    let is_stuck = state(&ctx.world.objects, id).is_some_and(|state| state.blocked_at == Some(from));
    if !is_clear && is_stuck && ctx.world.party.leader() == id {
        look_elsewhere(ctx, id, assault);
        return Progress::Over;
    }
    // Strangers step back when they are too close for their clips. The party doesn't.
    let distance = (to - from).truncate().length_squared();
    let away = (from - to).truncate().normalize_or_zero() * reach.best;
    let step_back = (distance < reach.best * reach.best - 0.2 && !ctx.world.party.contains(id))
        .then_some(to + away.extend(0.0))
        .filter(|place| movement::can_stand(ctx.world, ctx.content, id, *place));
    let is_near = distance <= reach.most * reach.most && step_back.is_none();
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return Progress::Over };
    state.blocked_at = (!is_clear).then_some(from);
    state.closes_in = !(is_clear && is_near) && distance > 0.25;
    if is_clear && is_near {
        return if state.round.is_held() { Progress::Going } else { start(ctx, id, assault) };
    }
    if state.stays {
        abandon(ctx.world, id);
        return Progress::Over;
    }
    let is_held = state.round.is_held();
    if is_clear
        && distance >= JUMP * JUMP
        && let Some(jump) = jump(ctx, id, assault)
    {
        return if is_held { Progress::Going } else { jump_at(ctx, id, &jump) };
    }
    let Some(object) = ctx.world.objects.get_mut(id) else { return Progress::Over };
    object.tasks.push_front(Task::Combat(Order::Attack(*assault)));
    if let Some(place) = step_back {
        object.tasks.push_front(Task::Walk(Walk::to(place)));
    } else {
        object.tasks.push_front(Task::Combat(Order::Reach(target)));
        object.tasks.push_front(Task::FaceObject(target));
        object.tasks.push_front(Task::Walk(walk(target, to, &reach, is_shot)));
    }
    Progress::Over
}

/// How far away an enemy is at least at whom somebody jumps, in metres.
const JUMP: f32 = 10.0;

/// The attack that somebody with a lightsaber makes with a jump instead of going there. He has to have learned that, to
/// have chosen no other special way, and to have nothing between him and the other one (K1 0x005b7b30, K2 0x006e29b0).
fn jump(ctx: &Ctx<'_>, id: ObjectId, assault: &Assault) -> Option<Assault> {
    ctx.world.objects.get(assault.target)?.creature()?;
    let me = ctx.world.objects.get(id)?;
    let has_saber = held(ctx.world, ctx.content, me, Slot::RightWeapon).is_some_and(BaseItem::is_lightsaber);
    if assault.feat.is_some() || assault.script.is_some() || !has_saber {
        return None;
    }
    let feat = best_rank(ctx, id, FeatId::FORCE_JUMP)?;
    let is_free = movement::is_way_free(ctx.world, ctx.content, id, assault.target);
    is_free.then_some(Assault { feat: Some(feat), ..*assault })
}

/// Starts the attack at once, and jumps while it goes on.
fn jump_at(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault) -> Progress {
    let progress = start(ctx, id, assault);
    if progress == Progress::Over {
        let mut jump = effect::make(ctx.world, id, Kind::ForceJump, &[]);
        jump.objects[0] = assault.target;
        effect::apply(ctx, id, effect::lasting(jump, Lasting::Instant));
    }
    progress
}

/// Runs to a target until it is in reach. Whoever shoots only has to see it.
fn walk(target: ObjectId, to: Vec3, reach: &Reach, is_shot: bool) -> Walk {
    let walk = Walk::to(to).toward(target).at(Gait::Run);
    if is_shot { walk.within(reach.most).until_in_sight() } else { walk.within(reach.best) }
}

/// Goes on after a target that isn't in reach yet, for as long as that takes. A moment passes before each new try (K1
/// 0x005103b0).
pub(super) fn follow(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId) -> Progress {
    let (Some(me), Some(them)) = (ctx.world.objects.get(id), ctx.world.objects.get(target)) else {
        return Progress::Over;
    };
    let (to, reach) = (goal(ctx, me, them), reach(ctx.world, ctx.content, me, them));
    let is_near = (to - me.position()).truncate().length() <= reach.most + 0.1;
    if is_out(ctx.world, id) || is_near && has_clear_view(ctx, me, to, target) {
        return Progress::Over;
    }
    let walk = walk(target, to, &reach, is_shooting(ctx.world, ctx.content, me));
    let pause = if ctx.world.party.leader() == id { 100 } else { 300 };
    let Some(object) = ctx.world.objects.get_mut(id) else { return Progress::Over };
    for task in [Task::Combat(Order::Reach(target)), Task::Walk(walk), Task::Wait(pause)] {
        object.tasks.push_front(task);
    }
    Progress::Over
}

/// Starts the round of an attack, and the attack in it.
fn start(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault) -> Progress {
    let target = assault.target;
    let purpose = if assault.script.is_some() { Purpose::Scripted } else { Purpose::Attack };
    let duel = is_engaged(ctx.world, id, target).then(|| role(ctx.world, id, target));
    match duel {
        Some(Role::First) => {
            begin_round(ctx, id, target, duel, purpose);
            begin_round(ctx, target, id, Some(Role::Second), purpose);
        }
        // Who goes second waits for the other to begin.
        Some(Role::Second) => {}
        None => begin_round(ctx, id, target, None, purpose),
    }
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return Progress::Over };
    if !state.round.is_running() {
        return Progress::Going;
    }
    (state.targets.chosen, state.targets.attacked) = (target, target);
    state.round.hold(id, ATTACK);
    state.round.note_deed();
    if duel.is_some()
        && let Some(partner) = state_mut(&mut ctx.world.objects, target)
    {
        match duel {
            Some(Role::First) => partner.round.wait_for(id, ATTACK),
            _ => partner.round.hold(id, ATTACK),
        }
    }
    face(ctx.world, id, target);
    blow::resolve(ctx, id, assault, duel.is_some());
    Progress::Over
}

/// Starts the round of a creature (K1 0x004d5f70). Who goes second ends the round it was in, and hears of that.
fn begin_round(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, duel: Option<Role>, purpose: Purpose) {
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    if duel == Some(Role::Second) {
        // Its new place comes before the end of its old round. Whoever went first there would send the other one away.
        state.round.pair(target, Role::Second);
        if state.round.is_running() {
            end_round(ctx, id);
        } else {
            close_round(ctx.world, id);
        }
    }
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    state.round.begin(id, target, duel, purpose);
    state.swing = None;
    state.targets.opponent = if target == id { ObjectId::INVALID } else { target };
    state.deed.kind = Some(DeedKind::Attack);
    face(ctx.world, id, target);
}

/// Lets a creature do something else than attack in a round, such as casting a power on `target` or using an item. It is
/// busy for `millis` then, and so is the one it fights with. An `is_silent` deed ends without the script for that.
///
/// Gives back whether the round has room for it. A round that runs has, as long as nobody is busy and nothing was done in
/// it (K1 0x00514af0, 0x0050f170).
pub fn begin_deed(
    ctx: &mut Ctx<'_>,
    id: ObjectId,
    target: ObjectId,
    power: Option<PowerId>,
    millis: i32,
    is_silent: bool,
) -> bool {
    let Some(state) = state(&ctx.world.objects, id) else { return false };
    let purpose = Purpose::Deed { is_silent };
    let is_running = state.round.is_running();
    let partner = if is_running {
        if state.round.is_held() || state.round.has_acted() {
            return false;
        }
        state.round.duel().map(|duel| duel.partner)
    } else {
        let role = is_engaged(ctx.world, id, target).then(|| role(ctx.world, id, target));
        begin_round(ctx, id, target, role, purpose);
        let partner = role.filter(|_| target != id && !is_silent);
        if let Some(role) = partner {
            begin_round(ctx, target, id, Some(role.other()), purpose);
        }
        partner.map(|_| target)
    };
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.round.set_purpose(purpose);
        state.deed = Deed { kind: Some(DeedKind::Power), power, ..state.deed };
        state.round.hold(id, millis);
        state.round.shorten(millis);
    }
    if let Some(partner) = partner
        && let Some(state) = state_mut(&mut ctx.world.objects, partner)
    {
        state.round.hold(partner, millis);
        state.round.shorten(millis);
    }
    true
}

/// Lets a creature use an item in a round of its own, in which it is busy for `millis`. A round that runs goes on as it is,
/// and whoever it fights with doesn't wait for it (K1 0x0050f170).
pub(crate) fn begin_use(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, millis: i32, is_thrown: bool) {
    if state(&ctx.world.objects, id).is_none_or(|state| state.round.is_running()) {
        return;
    }
    let role = match is_thrown {
        true => Some(Role::First),
        false => is_engaged(ctx.world, id, target).then(|| role(ctx.world, id, target)),
    };
    let purpose = Purpose::Deed { is_silent: false };
    begin_round(ctx, id, target, role, purpose);
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.deed = Deed { kind: Some(DeedKind::Power), power: Some(PowerId(0)), ..state.deed };
        state.round.hold(id, millis);
        state.round.shorten(millis);
    }
}

/// Whether two take turns: the other one has nobody else to fight (K1 0x004d2c30).
///
/// The member that the player controls only does with somebody whom it attacks itself.
fn is_engaged(world: &World, id: ObjectId, target: ObjectId) -> bool {
    let Some(them) = state(&world.objects, target) else { return false };
    let targets = them.targets;
    let is_free = |other: ObjectId| !other.is_valid() || other == id;
    let is_ready = if world.party.leader() == target {
        let aims_here = targets.chosen == id || !targets.chosen.is_valid() && targets.chosen_for_power == id;
        aims_here && is_free(targets.chosen_for_power) && is_free(targets.next)
    } else {
        is_free(targets.chosen) || targets.chosen_for_power == id
    };
    is_ready && !is_helpless(world, target)
}

/// Whether a creature goes first or second when it takes turns with its target (K1 0x004d2d60). Members of the party always
/// go first.
fn role(world: &World, id: ObjectId, target: ObjectId) -> Role {
    let is_ours = state(&world.objects, target).is_some_and(|them| {
        let went_first = them.round.duel().is_some_and(|duel| duel.role == Role::First);
        !them.targets.chosen.is_valid() || them.targets.chosen == id && !went_first
    });
    if world.party.contains(id) || is_ours { Role::First } else { Role::Second }
}

/// Whether a creature knows where its target is (K1 0x005b48f0). The party always does, and things don't hide.
fn is_noticed(world: &World, id: ObjectId, target: ObjectId) -> bool {
    let is_thing = state(&world.objects, target).is_none();
    let senses = world.objects.get(id).and_then(Object::creature).map(|creature| &creature.routine.senses);
    let is_seen = senses.and_then(|senses| senses.of(target)).is_some_and(|noticed| noticed.seen);
    is_thing || world.party.contains(id) || is_seen
}

/// The player's character can't see its target, and going nearer didn't help: it takes another one, or gives up.
fn look_elsewhere(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault) {
    let reach = attention(ctx, id);
    let other = alert::nearest(ctx, id, id, reach).filter(|other| *other != assault.target);
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    state.blocked_at = None;
    state.targets.attacked = ObjectId::INVALID;
    let Some(other) = other else { return abandon(ctx.world, id) };
    retarget(ctx.world, id, other);
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.tasks.push_front(Task::Combat(Order::Attack(Assault { target: other, ..*assault })));
    }
}

/// Turns everything a creature means to attack to another target, which it has found by itself. It won't walk for that (K1
/// 0x005b4970).
fn retarget(world: &mut World, id: ObjectId, target: ObjectId) {
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    state.targets.chosen = target;
    state.stays = true;
    // Special attacks keep the target that the player chose for them.
    for task in &mut state.list {
        if let Task::Combat(Order::Attack(assault @ Assault { feat: None, .. })) = task {
            assault.target = target;
        }
    }
    face(world, id, target);
}

/// The player's character goes on by itself when a round is over: with the same enemy, or, when that has fallen, with the
/// next one near (K1 0x005b6980). Without a task to work on the list, as after an order to stop, nothing comes of it.
pub(super) fn go_on(ctx: &mut Ctx<'_>, id: ObjectId, was_deed: bool, fallen: Option<ObjectId>) {
    let Some(state) = state(&ctx.world.objects, id) else { return };
    let same = if was_deed { state.targets.chosen_for_power } else { state.targets.opponent };
    let has_plans = !state.list.is_empty();
    if fallen.is_none() && (same.is_valid() || has_plans) {
        if !has_plans && can_go_on(ctx, id, same, was_deed) {
            plan(ctx.world, id, Assault::on(same));
            forget_choice(ctx.world, id, same);
        }
        return;
    }
    if is_out(ctx.world, id) {
        return;
    }
    let reach = attention(ctx, id) + CLEAVE;
    let next =
        fallen.and_then(|fallen| alert::nearest(ctx, fallen, id, reach)).or_else(|| alert::nearest(ctx, id, id, reach));
    match next {
        Some(next) => {
            retarget(ctx.world, id, next);
            plan(ctx.world, id, Assault::on(next));
            forget_choice(ctx.world, id, next);
        }
        None => abandon(ctx.world, id),
    }
}

/// Whether the player's character attacks the same enemy again.
fn can_go_on(ctx: &Ctx<'_>, id: ObjectId, target: ObjectId, was_deed: bool) -> bool {
    let world = &*ctx.world;
    let (Some(me), Some(them)) = (world.objects.get(id), world.objects.get(target)) else { return false };
    if them.creature().is_none() {
        return !world.is_dead(target);
    }
    let reach = attention(ctx, id) + CLEAVE;
    let is_near = !was_deed || me.position().distance_squared(them.position()) <= reach * reach;
    is_near && alert::hates(world, target, id) && !is_out(world, id) && !is_out(world, target)
}

/// The player's choice of a target is spent when the creature turns to it.
fn forget_choice(world: &mut World, id: ObjectId, target: ObjectId) {
    if let Some(state) = state_mut(&mut world.objects, id).filter(|state| state.targets.next == target) {
        state.targets.next = ObjectId::INVALID;
    }
}

/// Lets go of the target and stands ready (K1 0x005b48b0).
fn abandon(world: &mut World, id: ObjectId) {
    face(world, id, ObjectId::INVALID);
}

/// How much farther than its weapon reaches a creature turns to the next enemy by itself, in metres (K1 0x004ffad0).
const CLEAVE: f32 = 2.0;

/// How far a creature looks for another target, in metres: as far as it strikes, or 20 m when it shoots.
fn attention(ctx: &Ctx<'_>, id: ObjectId) -> f32 {
    const SHOT: f32 = 20.0;
    let Some(me) = ctx.world.objects.get(id) else { return 0.0 };
    if is_shooting(ctx.world, ctx.content, me) { SHOT } else { reach(ctx.world, ctx.content, me, me).most }
}

/// How far a creature can be from another to attack it (K1 0x004fb0f0).
pub(crate) fn range(world: &World, content: &Content, me: &Object, them: &Object) -> f32 {
    reach(world, content, me, them).most
}

/// How far from another a creature stands to strike it, so that the clips fit.
pub(crate) fn striking_distance(world: &World, content: &Content, me: &Object, them: &Object) -> f32 {
    reach(world, content, me, them).best
}

/// How near a creature has to come to its target (K1 0x004f1310, 0x004fb0f0).
fn reach(world: &World, content: &Content, me: &Object, them: &Object) -> Reach {
    /// How far a blow reaches beyond the bodies.
    const BLOW: f32 = 1.6;
    /// The same in a duel, where the clips of both fit together.
    const DUEL: f32 = 0.7;
    /// How near the two come in K2, whatever their size (K2 0x005716a0).
    const DUEL_OF_K2: f32 = 1.4;
    /// How far from a door or a placeable somebody stands who strikes at it.
    const THING: f32 = 0.75;
    /// How much farther away an attack still starts.
    const SLACK: f32 = 0.5;
    /// The range of a weapon that shoots and has none in its table.
    const SHOT: f32 = 30.0;
    let (mine, theirs) = (body(content, me), body(content, them));
    let best = if them.creature().is_none() {
        mine.radius + THING
    } else if fighter(world, content, me).matches(fighter(world, content, them)) {
        match content.game() {
            Game::K1 => mine.space + theirs.space + DUEL,
            Game::K2 => DUEL_OF_K2,
        }
    } else {
        BLOW + mine.reach + theirs.reach
    };
    let most = match held(world, content, me, Slot::RightWeapon).filter(|weapon| weapon.is_ranged) {
        Some(weapon) if weapon.max_attack_range != 0.0 => weapon.max_attack_range,
        Some(_) => SHOT,
        None => best + SLACK,
    };
    Reach { best, most }
}

/// Whether nothing stands between two objects that would hide the one from the other.
pub(super) fn has_clear_view(ctx: &Ctx<'_>, from: &Object, to: Vec3, target: ObjectId) -> bool {
    /// How high the eyes are above the ground, for creatures of any size.
    const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    movement::sees(ctx.world, ctx.content, from.position() + EYES, to + EYES, [from.id(), target])
}

/// Where a creature aims its steps when it attacks an object: at the middle of a creature, and at the nearer place for
/// using a door or a placeable (K1 0x004ee440).
fn goal(ctx: &Ctx<'_>, me: &Object, them: &Object) -> Vec3 {
    let points = Solid::of(them, ctx.content).map(|solid| solid.use_points());
    let distance = |point: &Vec3| point.distance_squared(me.position());
    let nearer = points.into_iter().flatten().min_by(|a, b| distance(a).total_cmp(&distance(b)));
    nearer.unwrap_or_else(|| them.position())
}

/// The size of a creature. Things have that of the first appearance.
pub(super) fn body(content: &Content, object: &Object) -> Body {
    let appearance = object.creature().map_or(0, |creature| creature.appearance);
    content.bodies().body(appearance)
}

/// The kind of the weapon that a creature holds.
pub(super) fn held<'a>(world: &World, content: &'a Content, object: &Object, slot: Slot) -> Option<&'a BaseItem> {
    let weapon = object.creature()?.goods.worn.get(slot)?;
    content.rules()?.base_item(world.objects.get(weapon)?.item()?.base)
}

pub(super) fn is_shooting(world: &World, content: &Content, object: &Object) -> bool {
    held(world, content, object, Slot::RightWeapon).is_some_and(|weapon| weapon.is_ranged)
}

/// What decides the clips of a creature in a fight.
pub(super) fn fighter(world: &World, content: &Content, object: &Object) -> Fighter {
    /// The first clip that some beasts of K2 have for duels (K2 0x0076f300).
    const BEAST_DUEL: u16 = 282;
    let wield = |slot| held(world, content, object, slot).and_then(|weapon| weapon.wield);
    // Models of the kinds S and L have the few clips of beasts (K1 0x005b47c0).
    let kind = || {
        let table = content.table("appearance")?;
        table.text(usize::try_from(object.creature()?.appearance).ok()?, table.column("modeltype"))
    };
    let is_beast = kind().and_then(|kind| kind.chars().next()).is_some_and(|kind| "SLsl".contains(kind));
    let fighter = Fighter::new(!is_beast, wield(Slot::RightWeapon), wield(Slot::LeftWeapon));
    match object.creature().filter(|_| content.game() == Game::K2) {
        Some(_) if is_beast => {
            Fighter { beast_duels: animation::millis(content, object, Animation(BEAST_DUEL)) > 0, ..fighter }
        }
        Some(creature) if creature.sheet.feats.contains(&FeatId::COMPLEX_UNARMED_ANIMATIONS) => {
            fighter.echani(creature.sheet.level())
        }
        _ => fighter,
    }
}

/// The best rank of a way of attacking that a creature knows, counted from the one that is named, which it has to know (K1
/// 0x004ecee0).
pub(super) fn best_rank(ctx: &Ctx<'_>, id: ObjectId, feat: FeatId) -> Option<FeatId> {
    let rules = ctx.content.rules()?;
    by_rules(ctx.world, ctx.content, id, |it| {
        let next = |feat: &FeatId| rules.feat(*feat).and_then(|feat| feat.successor).filter(|next| it.has_feat(*next));
        it.has_feat(feat).then(|| std::iter::successors(Some(feat), next).last()).flatten()
    })?
}
