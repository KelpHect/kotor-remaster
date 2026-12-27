//! Fights: rounds of three seconds, attacks and what they do, and who fights whom.
//!
//! | File | What is there |
//! |---|---|
//! | `round.rs` | the time of a round, and the turns of two who fight each other |
//! | `attack.rs` | from the wish to attack to its start: the list, sight, distance, who goes first |
//! | `blow.rs` | what is rolled for an attack, and what happens when a blow lands |
//! | `bolt.rs` | what is seen and heard of a shot |
//! | `clips.rs` | which clips the two play, and when their blows land |
//! | `mark.rs` | what weapons and special attacks do to those they hit, besides damage |
//! | `harm.rs` | losing hit points and getting them back, death, lying on the ground and getting up |
//! | `alert.rs` | who counts as fighting, calling friends, giving up |
//! | `screen.rs` | what the player sees of a fight, and what he can do to an enemy |
//! | `log.rs` | the lines that say how an attack went |
//! | `forfeit.rs` | what duels of K2 forbid |
//!
//! The numbers come from `ke-rules`. Everybody who causes damage, heals, kills or brings back to life goes through
//! `harm.rs`, and everybody who does something in a round, such as casting a power, through [`begin_deed`].

mod alert;
mod attack;
mod blow;
mod bolt;
mod clips;
mod forfeit;
pub(crate) mod handlers;
mod harm;
mod log;
mod mark;
mod round;
mod screen;
mod voice;

use std::collections::VecDeque;

use ke_formats::Game;
use ke_frame::{Notice, ObjectId};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{FeatId, PowerId};

pub use alert::{Alert, hates, stand_down};
pub(crate) use alert::{alarm, announce};
pub use attack::{Assault, Scripted, begin_deed, order_attack, use_feat};
pub(crate) use attack::{begin_use, range, striking_distance};
pub use blow::{Blow, Outcome, Swing};
pub use forfeit::{Forbidden, Terms};
pub(crate) use forfeit::{check, put_on};
pub use harm::{Cause, Harm, Hurt, Recovery, blame, damage, heal, is_down, is_out, kill, resurrect};
pub(crate) use harm::{is_watched, recover};
pub use round::{Duel, Purpose, Role, Round};
pub(crate) use screen::fight;
pub use screen::offers;
pub(crate) use voice::{Call, call};

use crate::animation::{self, Ambient};
use crate::clock::Time;
use crate::effect;
use crate::object::{Hook, Object, Objects};
use crate::party::stealth;
use crate::script::Ctx;
use crate::task::{self, Progress, Task};
use crate::world::World;

/// How many entries the list of a creature holds. One more is forgotten (K1 0x004d3660).
const LIST_LENGTH: usize = 4;

/// What a creature keeps of its fights.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "CombatState")]
pub struct State {
    /// Why it counts as fighting, while it does.
    pub alert: Option<Alert>,
    /// The round that runs, and what holds it up.
    pub round: Round,
    /// The attack whose blows haven't all landed.
    pub swing: Option<Swing>,
    /// What it does next, one entry in each round. The player sees and fills this list.
    list: VecDeque<Task>,
    /// Whom it has to do with.
    pub targets: Targets,
    /// What it does in this round.
    pub deed: Deed,
    /// What it did in the round before. Scripts ask for it when a round is over.
    pub last_deed: Deed,
    /// The weapon of its last blow.
    pub weapon: ObjectId,
    /// Whom it keeps its face to while it fights.
    pub faces: ObjectId,
    /// Whether it stays where it is, because it found its target by itself.
    stays: bool,
    /// Whether it is on the way to its target.
    closes_in: bool,
    /// Where it stood when it couldn't see its target.
    blocked_at: Option<Vec3>,
    /// Which of the clips for an attack it played last, so that the next one is another.
    variant: i32,
    /// How much longer the music of the fight plays for it, in milliseconds.
    excited: i32,
    /// Whether it gets up from the ground in its next turn, because it lives again.
    rises: bool,
    /// When it had its last turn.
    seen: Option<Time>,
    /// The attackers that a script goes through one by one.
    attackers: VecDeque<ObjectId>,
    /// K2: whom it means to heal. Only scripts set and ask for it.
    heals: ObjectId,
}

/// Whom a creature deals with in a fight. When a round ends, nobody dead stays in here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatTargets")]
pub struct Targets {
    /// Whom it has attacked in this round.
    pub attacked: ObjectId,
    /// Whom it means to attack.
    pub chosen: ObjectId,
    /// Whom the player wants it to attack after that.
    pub next: ObjectId,
    /// Whom it means to use a power or an item on.
    pub chosen_for_power: ObjectId,
    /// On whom it uses a power or an item.
    pub powered: ObjectId,
    /// Who means to attack it. Only the member that the player controls knows.
    pub attacker: ObjectId,
    /// With whom its last round was. The player's character goes on with that one by itself.
    pub opponent: ObjectId,
}

/// What a creature does in a round, as scripts ask for it afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatDeed")]
pub struct Deed {
    /// Attack or power.
    pub kind: Option<DeedKind>,
    /// Whom it attacked.
    pub target: ObjectId,
    /// The way of attacking.
    pub feat: Option<FeatId>,
    /// The power.
    pub power: Option<PowerId>,
}

/// The kinds of deeds, with the numbers that scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatDeedKind")]
pub enum DeedKind {
    /// An attack.
    Attack = 3,
    /// A power, or the use of an item.
    Power = 4,
}

/// What fights keep for the whole game, beside what each creature keeps.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatField")]
pub struct Field {
    /// How hard fights are: the row in `difficultyopt.2da`. It only changes how much damage the party takes.
    pub difficulty: u8,
    /// The player can't steer the leader away from what it does in a fight.
    #[reflect(default)]
    pub is_leader_bound: bool,
    /// When members of the party get up who lie on the ground.
    pub recovery: Recovery,
    /// Whether the whole party lies on the ground, which ends the game.
    pub is_lost: bool,
    /// The member of the party that fell last.
    pub fallen: ObjectId,
    /// K2: what the duel forbids that the party fights.
    pub terms: Terms,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            difficulty: 1,
            is_leader_bound: false,
            recovery: Recovery::default(),
            is_lost: false,
            fallen: ObjectId::INVALID,
            terms: Terms::default(),
        }
    }
}

/// What a creature does one after the other in a fight.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatOrder")]
pub enum Order {
    /// Take the entries of its list, one in each round.
    Fight,
    /// Attack somebody.
    Attack(Assault),
    /// Get near enough to somebody to attack him.
    Reach(ObjectId),
    /// Give up.
    Surrender,
}

impl Order {
    /// The number that scripts know it by.
    pub(crate) fn action(&self) -> Option<i32> {
        match self {
            Self::Fight => Some(39),
            Self::Attack(_) => Some(3),
            Self::Reach(_) | Self::Surrender => None,
        }
    }
}

/// What an object hears of in a fight.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatNews")]
pub enum News {
    /// Somebody attacks it, whether that hurts or not.
    Attacked {
        /// With which weapon.
        weapon: ObjectId,
        /// The way of attacking, if it is a special one.
        feat: Option<FeatId>,
    },
    /// It is hurt. Bolts and mines take a while to get there.
    Hurt(Hurt),
    /// A door or a placeable has lost hit points. Creatures run their script at once instead.
    Damaged,
    /// A door or a placeable is broken.
    Broken,
    /// The module hears that a member of the party has fallen.
    MemberFell(ObjectId),
}

impl State {
    /// What it does next, the first entry first.
    pub fn list(&self) -> impl ExactSizeIterator<Item = &Task> {
        self.list.iter()
    }

    /// Puts something at the end of the list, unless that is full.
    fn add(&mut self, task: Task) {
        if self.list.len() < LIST_LENGTH {
            self.list.push_back(task);
        }
    }

    /// Whether the creature fights, or stands by while others do.
    pub fn is_alert(&self) -> bool {
        self.alert.is_some()
    }
}

/// The part of a creature for its fights.
pub(crate) fn state(objects: &Objects, id: ObjectId) -> Option<&State> {
    objects.get(id).and_then(Object::creature).map(|creature| &creature.combat)
}

/// The same, to change it.
pub(crate) fn state_mut(objects: &mut Objects, id: ObjectId) -> Option<&mut State> {
    objects.get_mut(id).and_then(Object::creature_mut).map(|creature| &mut creature.combat)
}

/// Puts something at the end of a creature's list, unless that is full, and lets the creature work on the list.
pub fn enlist(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let Some(creature) = object.creature_mut() else { return };
    creature.combat.add(task);
    attack::begin_list(ctx.content.game(), object);
}

/// Lets a creature put something on or take it off in a fight, before everything else that it is to do. An order that it
/// takes the place of is forgotten; otherwise the round gets shorter by the time that it takes (K1 0x004d3c30, 0x004f0310).
pub(crate) fn enlist_first(world: &mut World, id: ObjectId, is_old: impl Fn(&Task) -> bool, task: Task) {
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    match state.list.iter_mut().find(|task| is_old(task)) {
        Some(old) => *old = task,
        None => {
            state.round.shorten(attack::DRESSING);
            state.list.push_front(task);
        }
    }
}

/// Takes back the blows of a creature that haven't landed (K1 0x004d37e0). Everybody who takes all tasks from it does so.
pub fn forget_attacks(world: &mut World, id: ObjectId) {
    if let Some(state) = state_mut(&mut world.objects, id) {
        state.swing = None;
    }
}

/// Lets a creature forget everything that it was to do, in a fight and otherwise, and gives back with whom it fights (K1
/// 0x004ccd80, 0x004d3770).
pub(crate) fn clear_orders(world: &mut World, id: ObjectId) -> Option<ObjectId> {
    task::clear(world, id);
    let state = &mut world.objects.get_mut(id)?.creature_mut()?.combat;
    state.list.clear();
    Some(state.targets.opponent).filter(|opponent| state.alert.is_some() && opponent.is_valid())
}

/// A creature without tasks has no targets either (K1 0x0057f4a0).
pub(crate) fn forget_targets(world: &mut World, id: ObjectId) {
    if let Some(state) = state_mut(&mut world.objects, id) {
        let none = ObjectId::INVALID;
        let targets = &mut state.targets;
        (targets.attacked, targets.chosen, targets.chosen_for_power, targets.powered) = (none, none, none, none);
    }
}

/// Turns a creature to somebody and keeps it that way, or lets go of whom it faces (K1 0x004f34a0).
///
/// For the rules it only looks there once it lets go: until then its orientation is the one from before.
pub(crate) fn face(world: &mut World, id: ObjectId, target: ObjectId) {
    if is_out(world, id) {
        return;
    }
    let Some(before) = state(&world.objects, id).map(|state| state.faces) else { return };
    let place = world.objects.get(before).filter(|_| before != id).map(Object::position);
    let Some(object) = world.objects.get_mut(id) else { return };
    if !target.is_valid()
        && let Some(place) = place
    {
        let towards = place - object.position();
        object.orientation = Vec3::new(towards.x, towards.y, 0.0).normalize_or_zero();
    }
    if let Some(creature) = object.creature_mut() {
        creature.combat.faces = target;
    }
}

/// Whether a creature can't act or defend itself. A member of the party that lies on the ground can't either (K1
/// 0x005b4880).
pub fn is_helpless(world: &World, id: ObjectId) -> bool {
    effect::is_debilitated(world, id)
}

/// Notes that a creature has done something in its round. It does nothing else until the next one.
pub(crate) fn count_deed(world: &mut World, id: ObjectId) {
    if let Some(state) = state_mut(&mut world.objects, id) {
        state.round.note_deed();
    }
}

/// The player orders an attack. Whom he names while the character attacks somebody else comes next. In K2 the others of the
/// party who don't mean to attack anybody yet do the same, unless they wait (K1 0x005254c0, K2 0x0065be70).
pub(crate) fn command_attack(ctx: &mut Ctx<'_>, target: ObjectId, feat: Option<FeatId>) {
    let id = ctx.world.party.leader();
    let is_k2 = ctx.content.game() == Game::K2;
    if is_k2 && is_out_of_reach(ctx.world, target) {
        return;
    }
    let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    if !creature.manner.is_ready() {
        creature.combat.list.clear();
    }
    let feat = feat.and_then(|feat| attack::best_rank(ctx, id, feat));
    order_attack(ctx, id, Assault { feat, ..Assault::on(target) });
    if is_k2 && !ctx.world.party.solo && state(&ctx.world.objects, target).is_some() {
        for member in ctx.world.party.members().to_vec() {
            let is_free = |state: &&State| !state.targets.chosen.is_valid();
            if member == id || state(&ctx.world.objects, member).filter(is_free).is_none() {
                continue;
            }
            order_attack(ctx, member, Assault::on(target));
            if let Some(state) = state_mut(&mut ctx.world.objects, member) {
                state.targets.next = target;
            }
        }
    }
    if let Some(state) = state_mut(&mut ctx.world.objects, id).filter(|state| state.targets.chosen != target) {
        state.targets.next = target;
    }
}

/// Whether the player can't attack the last enemy of the Ravager now, as the scripts there say with a switch
/// (K2 0x0065be70).
fn is_out_of_reach(world: &World, target: ObjectId) -> bool {
    const SWITCH: i32 = 52;
    let is_he = |object: &&Object| object.tag().as_bytes().eq_ignore_ascii_case(b"darthnihilus");
    world.objects.get(target).filter(is_he).is_some_and(|object| object.locals.switch(SWITCH) != 0)
}

/// The player takes back what his character was to do last. When nothing is left of that, the character stops whatever
/// it does (K1 0x006880c0).
pub(crate) fn take_back(world: &mut World) {
    let id = world.party.leader();
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    if state.list.pop_back().is_none() {
        halt(world);
    }
}

/// The player's character stops whatever it does, forgets what it was to do and puts its weapons away (K1 0x006887d0).
pub(crate) fn disengage(ctx: &mut Ctx<'_>) {
    let id = ctx.world.party.leader();
    halt(ctx.world);
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.list.clear();
    }
    animation::set_ready(ctx.world, ctx.content, id, false);
}

fn halt(world: &mut World) {
    task::clear(world, world.party.leader());
}

/// Works on an order (K1 0x005b6210, 0x005bbbf0, 0x0051b420).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, order: &Order) -> Progress {
    match order {
        Order::Fight => attack::take_entry(ctx, id),
        Order::Attack(assault) => attack::attack(ctx, id, assault),
        Order::Reach(target) => attack::follow(ctx, id, *target),
        Order::Surrender => {
            alert::surrender(ctx, id);
            Progress::Over
        }
    }
}

/// An object hears of something in a fight.
pub(crate) fn hear(ctx: &mut Ctx<'_>, from: ObjectId, id: ObjectId, news: News) {
    match news {
        News::Attacked { weapon, feat } => {
            if let Some(state) = state_mut(&mut ctx.world.objects, from) {
                state.weapon = weapon;
            }
            alert::be_attacked(ctx, from, id, feat);
        }
        News::Hurt(hurt) => damage(ctx, id, from, &hurt),
        News::Damaged => {
            ctx.run_hook(id, Hook::Damaged);
        }
        News::Broken => {
            ctx.run_hook(id, Hook::Death);
        }
        News::MemberFell(member) => {
            ctx.world.combat.fallen = member;
            ctx.run_hook(id, Hook::PlayerDeath);
        }
    }
}

/// Lets time pass for the round of a creature, and gives back how much has passed since its last turn, in milliseconds.
///
/// This comes in its turn after it has thought, before its effects and its tasks (K1 0x004faf20).
pub(crate) fn tick(ctx: &mut Ctx<'_>, id: ObjectId) -> i32 {
    let now = ctx.world.clock.now();
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return 0 };
    let elapsed = state.seen.replace(now).map_or(0, |seen| now.since(seen)) as i32;
    let is_held = state.round.is_held();
    if std::mem::take(&mut state.rises) {
        animation::set_ambient(ctx.world, ctx.content, id, Ambient::None);
    }
    if is_held {
        wait(ctx, id, elapsed);
    } else {
        run_round(ctx, id, elapsed);
    }
    alert::soothe(ctx, id, elapsed);
    elapsed
}

/// Lets time pass for a creature that is busy or waits for the other one.
fn wait(ctx: &mut Ctx<'_>, id: ObjectId, elapsed: i32) {
    let Some(state) = state(&ctx.world.objects, id) else { return };
    let left = state.round.busy_for().map(|left| left - elapsed);
    let (with, duel, opponent) = (state.round.with(), state.round.duel(), state.targets.opponent);
    if left.is_none_or(|left| left > 0) {
        // The round ends when the one it is with is gone.
        if !ctx.world.objects.contains(with) {
            return end_round(ctx, id);
        }
        let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
        state.round.wear_hold(elapsed);
        if let Some(left) = left {
            blow::land_due(ctx, id, round::ATTACK - left);
        }
        return;
    }
    // Everything that hasn't landed does so now, and the time that is left over belongs to the rest of the round.
    blow::land_all(ctx, id);
    let over = left.map_or(0, |left| -left);
    resume(ctx, id, over);
    if let Some(Duel { partner, role: Role::First }) = duel {
        resume(ctx, partner, over);
    }
    if ctx.world.objects.contains(opponent) && is_out(ctx.world, opponent) {
        end_round(ctx, id);
    }
}

/// Lets a creature go on after somebody was busy (K1 0x004f1250).
fn resume(ctx: &mut Ctx<'_>, id: ObjectId, over: i32) {
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.round.release();
        run_round(ctx, id, over);
    }
}

fn run_round(ctx: &mut Ctx<'_>, id: ObjectId, millis: i32) {
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    if state.round.run(millis) == round::Outcome::Over {
        end_round(ctx, id);
    }
}

/// What comes near the end of a creature's turn: nobody hides who is attacked, and who hasn't been in a fight for eight
/// seconds is out of it (K1 0x004fe210).
pub(crate) fn calm_down(ctx: &mut Ctx<'_>, id: ObjectId, elapsed: i32) {
    let alert = state(&ctx.world.objects, id).and_then(|state| state.alert);
    if alert.is_some_and(|alert| alert.is_involved) {
        stealth::end(ctx.world, id);
    }
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    let Some(alert) = &mut state.alert else { return };
    if alert.is_fake {
        // It doesn't end by itself.
    } else if alert.left > 0 {
        alert.left -= elapsed;
    } else {
        stand_down(ctx, id);
    }
}

/// Ends the round of a creature, which then decides what to do next (K1 0x004d4620).
///
/// The member that the player controls goes on with its attack by itself. All others run their script.
pub(crate) fn end_round(ctx: &mut Ctx<'_>, id: ObjectId) {
    let (purpose, fallen) = close_round(ctx.world, id);
    if purpose != Some(Purpose::Scripted) {
        if ctx.world.party.leader() == id {
            let leader = ctx.world.objects.get(id).and_then(Object::creature);
            if leader.is_some_and(|leader| leader.manner.is_ready()) {
                ctx.output.notices.push(Notice::Alert(ke_frame::Alert::RoundOver));
            }
            attack::go_on(ctx, id, matches!(purpose, Some(Purpose::Deed { .. })), fallen);
        } else if purpose != Some(Purpose::Deed { is_silent: true }) && !is_out(ctx.world, id) {
            // When the script asks what was done last, it hears about the round before this one.
            ctx.run_hook(id, Hook::EndRound);
        }
    }
    note_deed(ctx.world, id, purpose);
}

/// Ends the round of a creature without its hearing of that. Gives back what the round was for, and whom the creature was
/// after when its opponent has fallen.
fn close_round(world: &mut World, id: ObjectId) -> (Option<Purpose>, Option<ObjectId>) {
    let Some(state) = state_mut(&mut world.objects, id) else { return (None, None) };
    let purpose = state.round.end();
    state.swing = None;
    let (targets, duel) = (state.targets, state.round.duel());
    if let Some(Duel { partner, role: Role::First }) = duel
        && let Some(partner) = state_mut(&mut world.objects, partner)
    {
        partner.round.part();
    }
    let is_creature = world.objects.get(targets.opponent).is_some_and(|opponent| opponent.creature().is_some());
    let was_deed = matches!(purpose, Some(Purpose::Deed { .. }));
    let fallen = (is_creature && is_out(world, targets.opponent)).then_some(if was_deed {
        targets.chosen_for_power
    } else {
        targets.chosen
    });
    let kept = |target: ObjectId| {
        if world.objects.contains(target) && !world.is_dead(target) { target } else { ObjectId::INVALID }
    };
    let targets = Targets {
        attacked: kept(targets.attacked),
        chosen: kept(targets.chosen),
        next: targets.next,
        chosen_for_power: kept(targets.chosen_for_power),
        powered: kept(targets.powered),
        attacker: kept(targets.attacker),
        opponent: if fallen.is_some() { ObjectId::INVALID } else { kept(targets.opponent) },
    };
    if let Some(state) = state_mut(&mut world.objects, id) {
        state.targets = targets;
    }
    (purpose, fallen)
}

/// Notes what the round that is over was about.
fn note_deed(world: &mut World, id: ObjectId, purpose: Option<Purpose>) {
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    let before = state.last_deed;
    state.last_deed = Deed {
        kind: state.deed.kind,
        target: state.targets.attacked,
        feat: state.deed.feat.or(before.feat),
        power: if matches!(purpose, Some(Purpose::Deed { .. })) { state.deed.power } else { before.power },
    };
}
