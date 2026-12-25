use std::collections::VecDeque;

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{
    Ability, Attack, AttackResult, AttackRoll, Certainty, CombatMove, Creature, Damage, Deflection, FeatId, Hand, Hit,
    Immunity, PartyAid, Save, Sight, Slot, SneakView, Weighting,
};

use super::attack::{Assault, fighter, is_shooting};
use super::clips::{self, Move, Reaction};
use super::round::ATTACK;
use super::voice::{self, Call};
use super::{Cause, Hurt, News, is_helpless, kill, state, state_mut};
use crate::animation::{self, Animation};
use crate::event::{Event, Signal, What};
use crate::object::{Object, by_rules};
use crate::random::Random;
use crate::script::Ctx;

/// How long a bolt flies for each metre, in milliseconds (K1 0x005b6db0).
const FLIGHT: f32 = 23.809_525;

/// An attack in the first half of a round. Everything about it is rolled when it starts; its blows land one after the
/// other.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatSwing")]
pub struct Swing {
    /// Whom it is against.
    pub target: ObjectId,
    /// Whether it is made with a weapon that shoots.
    pub is_shot: bool,
    /// The blows that haven't landed.
    blows: VecDeque<Blow>,
}

/// A blow or a bolt.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatBlow")]
pub struct Blow {
    /// When it lands or leaves the weapon, in milliseconds after the attack began.
    at: i32,
    /// How long it flies then.
    flight: u32,
    /// Where the bolt goes.
    goal: Vec3,
    /// Whether it comes from the other hand.
    pub is_off_hand: bool,
    /// The way of attacking.
    pub feat: Option<FeatId>,
    /// How it ends.
    pub result: Outcome,
    /// What was rolled. Some bolts are only for the eye.
    pub roll: Option<AttackRoll>,
    /// Whether it is a sneak attack.
    pub is_sneak: bool,
    /// What it does.
    pub damage: Damage,
    /// Whether it stuns.
    pub stuns: bool,
}

/// How a blow ends, with the numbers that scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "BlowOutcome")]
pub enum Outcome {
    /// It hits.
    Hit = 1,
    /// It hits badly.
    Critical = 2,
    /// The target can't do anything against it.
    Certain = 3,
    /// It misses.
    Miss = 4,
    /// A lightsaber stops the bolt.
    Deflected = 8,
    /// A lightsaber sends the bolt back.
    Returned = 9,
    /// A shield stops the bolt.
    Shielded = 10,
}

impl Outcome {
    /// The outcome with this number. Scripts can name others, which are misses.
    fn from_number(number: i32) -> Self {
        let all = [Self::Hit, Self::Critical, Self::Certain, Self::Deflected, Self::Returned, Self::Shielded];
        all.into_iter().find(|outcome| *outcome as i32 == number).unwrap_or(Self::Miss)
    }

    /// Whether the target takes damage.
    pub fn is_hit(self) -> bool {
        matches!(self, Self::Hit | Self::Critical | Self::Certain)
    }

    fn reaction(self) -> Reaction {
        match self {
            Self::Hit | Self::Critical | Self::Certain => Reaction::Damage,
            Self::Miss => Reaction::Dodge,
            Self::Deflected | Self::Returned | Self::Shielded => Reaction::Parry,
        }
    }
}

impl From<AttackResult> for Outcome {
    fn from(result: AttackResult) -> Self {
        match result {
            AttackResult::Miss => Self::Miss,
            AttackResult::Hit => Self::Hit,
            AttackResult::Critical => Self::Critical,
            AttackResult::Kill => Self::Certain,
            AttackResult::Deflected => Self::Deflected,
            AttackResult::Returned => Self::Returned,
        }
    }
}

/// Two in a fight, and everything about their places that the rolls ask for.
struct Bout<'a> {
    ctx: &'a Ctx<'a>,
    me: &'a Object,
    them: &'a Object,
    assault: Assault,
    combat_move: Option<CombatMove>,
    is_duel: bool,
}

/// Rolls an attack at its start, and lets both show it (K1 0x005bba80).
pub(super) fn resolve(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault, is_duel: bool) {
    let mut random = ctx.world.random.combat.clone();
    let rolled = Bout::new(ctx, id, *assault, is_duel).and_then(|bout| bout.roll(&mut random));
    ctx.world.random.combat = random;
    let Some(Rolled { swing, clip, variant }) = rolled else { return };
    let last = swing.blows.back().map(|blow| blow.result);
    let any_hit = swing.blows.iter().any(|blow| blow.result != Outcome::Miss);
    let criticals = swing.blows.iter().filter(|blow| blow.result == Outcome::Critical).count();
    let (target, is_shot) = (swing.target, swing.is_shot);
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    if !is_shot {
        state.deed.feat = swing.blows.back().and_then(|blow| blow.feat);
    }
    state.swing = Some(swing);
    state.variant = variant.unwrap_or(state.variant);
    state.round.shorten(ATTACK);
    show(ctx, id, clip, Animation::ATTACK);
    for _ in 0..criticals {
        voice::call(ctx, id, Call::CriticalHit);
    }
    let reaction = last.map(Outcome::reaction).filter(|_| !is_shot || !any_hit);
    if is_duel || is_shot && reaction.is_some() {
        react(ctx, id, target, clip, reaction);
    }
}

/// Plays a row of `animations.2da` on a creature, or without one what stands for it.
fn show(ctx: &mut Ctx<'_>, id: ObjectId, row: Option<i32>, otherwise: Animation) {
    let animation = row.and_then(|row| u16::try_from(row).ok()).map_or(otherwise, Animation);
    animation::set(ctx.world, ctx.content, id, animation, 1.0);
}

/// The one who is attacked answers with a clip that fits, when it has time for that. This is a part of its own round (K1
/// 0x005b7470, 0x005b6c40).
fn react(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, clip: Option<i32>, reaction: Option<Reaction>) {
    if is_helpless(ctx.world, target) {
        return;
    }
    let Some(them) = ctx.world.objects.get(target) else { return };
    let theirs = fighter(ctx, them);
    let Some(state) = state_mut(&mut ctx.world.objects, target).filter(|state| state.round.has_room(id, ATTACK)) else {
        return;
    };
    state.round.shorten(ATTACK);
    let Some(reaction) = reaction else { return };
    let row = clip.and_then(|clip| clips::reaction_row(ctx.content, clip, reaction, theirs));
    let otherwise = match reaction {
        Reaction::Damage => Animation::DAMAGE,
        Reaction::Dodge => Animation::DODGE,
        Reaction::Parry => Animation::PARRY,
    };
    show(ctx, target, row, otherwise);
}

/// An attack that has been rolled, and how it looks.
struct Rolled {
    swing: Swing,
    /// A row of `animations.2da`.
    clip: Option<i32>,
    /// Which one it was among several that fit.
    variant: Option<i32>,
}

impl<'a> Bout<'a> {
    fn new(ctx: &'a Ctx<'a>, id: ObjectId, assault: Assault, is_duel: bool) -> Option<Self> {
        let me = ctx.world.objects.get(id)?;
        let them = ctx.world.objects.get(assault.target)?;
        // Only somebody who holds something can do more than strike.
        let has_weapon = super::attack::held(ctx, me, Slot::RightWeapon).is_some();
        let assault = Assault { feat: assault.feat.filter(|_| has_weapon), ..assault };
        let combat_move = assault.feat.and_then(|feat| ctx.content.rules()?.combat_move(feat));
        Some(Self { ctx, me, them, assault, combat_move, is_duel })
    }

    fn roll(&self, random: &mut Random) -> Option<Rolled> {
        let Ctx { world, content, .. } = self.ctx;
        let target = self.them.id();
        let mut roll = |me: &Creature<'_>, them: Option<&Creature<'_>>| {
            if is_shooting(self.ctx, self.me) {
                let (clip, blows) = self.shots(me, them, random);
                Rolled { swing: Swing { target, is_shot: true, blows }, clip, variant: None }
            } else {
                let (clip, variant, blows) = self.blows(me, them, random);
                Rolled { swing: Swing { target, is_shot: false, blows }, clip, variant: Some(variant) }
            }
        };
        by_rules(world, content, self.me.id(), |me| {
            // The other one only counts with its own numbers when it is a creature.
            by_rules(world, content, target, |them| roll(me, Some(them))).unwrap_or_else(|| roll(me, None))
        })
    }

    /// The blows of an attack by hand. The clip is chosen anew for each, and the last choice is played (K1 0x005bb890).
    fn blows(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        random: &mut Random,
    ) -> (Option<i32>, i32, VecDeque<Blow>) {
        let (mine, theirs) = (fighter(self.ctx, self.me), fighter(self.ctx, self.them));
        let is_creature = self.them.creature().is_some();
        let moves = Move {
            feat: self.assault.feat,
            is_duel: self.is_duel && (mine.fences && theirs.fences || !mine.is_person || !theirs.is_person),
            meets_beast: !mine.is_person || is_creature && !theirs.is_person,
        };
        let mut variant = state(&self.ctx.world.objects, self.me.id()).map_or(0, |state| state.variant);
        let mut clip = None;
        let main = me.main_hand_attacks(self.combat_move.as_ref());
        let blows = (0..main + me.off_hand_attacks()).map(|number| {
            let hand = if number < main { Hand::Main } else { Hand::Off };
            let certainty = match them {
                Some(them) if them.is_at_mercy(self.ctx.world.party.contains(self.them.id())) => Certainty::Kill,
                _ => Certainty::None,
            };
            let (result, roll) = self.roll_attack(me, them, hand, certainty, random);
            variant = pick(moves, variant, random);
            clip = self.assault.script.map(|script| script.clip).or_else(|| moves.row(mine, variant));
            let at = clips::hit_time(self.ctx.content, clip, usize::from(number));
            self.finish(me, them, hand, result, roll, number == 0, random, |_| (at, 0, self.them.position()))
        });
        let blows = blows.collect();
        (clip, variant, blows)
    }

    /// The bolts of an attack from afar. A clip fires more of them than the attacker has attacks; chance decides which of
    /// them count (K1 0x005bb590).
    fn shots(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        random: &mut Random,
    ) -> (Option<i32>, VecDeque<Blow>) {
        let mine = fighter(self.ctx, self.me);
        let clip = self.assault.script.map(|script| script.clip).or_else(|| clips::shot_row(mine, self.assault.feat));
        let shots = clips::shots(self.ctx, self.me, clip);
        let main = me.main_hand_attacks(self.combat_move.as_ref());
        let mut left = main + me.off_hand_attacks();
        let mut made = 0;
        let mut blows = VecDeque::with_capacity(shots.len());
        for (number, shot) in shots.iter().enumerate() {
            let remaining = (shots.len() - number) as i32;
            let counts = random.draw() % remaining < i32::from(left);
            let hand = if made < main { Hand::Main } else { Hand::Off };
            let (mut result, roll) = if counts {
                left -= 1;
                self.roll_attack(me, them, hand, Certainty::None, random)
            } else {
                (Outcome::Miss, None)
            };
            let is_first = counts && made == 0;
            made += u8::from(counts);
            // A bolt that would miss anyway is stopped by a lightsaber for the eye.
            if result == Outcome::Miss
                && self.is_faced()
                && them.is_some_and(|them| them.can_deflect(me, me.strike(hand, false)))
            {
                result = Outcome::Deflected;
            }
            let place = |random: &mut Random| {
                let goal = if result == Outcome::Miss { self.stray(random) } else { self.them.position() };
                let distance = goal.distance(self.me.position());
                (shot.at, (distance * FLIGHT) as u32, goal)
            };
            blows.push_back(self.finish(me, them, hand, result, roll, is_first, random, place));
        }
        (clip, blows)
    }

    /// Rolls one attack. A script can have decided how it ends, but the die is thrown all the same.
    fn roll_attack(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        hand: Hand,
        certainty: Certainty,
        random: &mut Random,
    ) -> (Outcome, Option<AttackRoll>) {
        if let Some(script) = self.assault.script {
            random.dice(1, 20);
            return (Outcome::from_number(script.result), None);
        }
        let attack = Attack {
            strike: me.strike(hand, false),
            combat_move: self.combat_move,
            distance: self.distance(),
            sight: if self.is_seen() { Sight::Seen } else { Sight::Unnoticed },
            certainty,
            deflection: if self.is_faced() { Deflection::Possible } else { Deflection::Impossible },
            is_answered: self.is_answered(),
            aid: self.aid(),
        };
        let roll = me.roll_attack(&attack, them, &mut || random.draw() as u16);
        (roll.result.into(), Some(roll))
    }

    /// Everything about a blow after its result: the stun, the way of a bolt and the damage, in the original's order.
    #[expect(clippy::too_many_arguments, reason = "the parts of a blow, all needed at once")]
    fn finish(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        hand: Hand,
        result: Outcome,
        roll: Option<AttackRoll>,
        is_first: bool,
        random: &mut Random,
        place: impl FnOnce(&mut Random) -> (i32, u32, Vec3),
    ) -> Blow {
        let stuns = is_first && result.is_hit() && self.stuns(me, them, random);
        let (at, flight, goal) = place(random);
        let is_sneak = roll.is_some() && them.is_some_and(|them| self.is_sneak(me, them));
        let damage = if result.is_hit() || result == Outcome::Returned {
            self.damage(me, them, hand, result, is_sneak, random)
        } else {
            Damage::default()
        };
        Blow {
            at,
            flight,
            goal,
            is_off_hand: hand == Hand::Off,
            feat: self.assault.feat,
            result,
            roll,
            is_sneak,
            damage,
            stuns,
        }
    }

    fn damage(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        hand: Hand,
        result: Outcome,
        is_sneak_attack: bool,
        random: &mut Random,
    ) -> Damage {
        let strike = me.strike(hand, false);
        if self.them.plot {
            return Damage::default();
        }
        if let Some(script) = self.assault.script {
            return Damage::new(me.attack_types(strike), script.damage);
        }
        let hit = Hit {
            strike,
            is_critical: result == Outcome::Critical,
            is_sneak_attack,
            combat_move: self.combat_move,
            // The difficulty of the server, which weighs dice, never leaves its middle (K1 0x004b1b00).
            weighting: Weighting::None,
            opponent: them.map(Creature::as_opponent),
        };
        let mut protection = them.map(Creature::protection).unwrap_or_default();
        me.roll_damage(&hit, &mut protection, &mut || random.draw() as u16)
    }

    /// Whether a special attack stuns its target, which can save itself with its fortitude (K1 0x005ba540, 0x005ba8e0).
    fn stuns(&self, me: &Creature<'_>, them: Option<&Creature<'_>>, random: &mut Random) -> bool {
        let Some((ability, them)) = self.combat_move.and_then(|combat_move| combat_move.stun).zip(them) else {
            return false;
        };
        let opponent = Some(me.as_opponent());
        if them.is_immune(Immunity::Stun, opponent) {
            return false;
        }
        let difficulty = i32::from(me.sheet.level()) + me.modifier(ability);
        let mut dice = || random.draw() as u16;
        !them.roll_save(Save::Fortitude, difficulty, None, opponent, &mut dice).result.is_safe()
    }

    fn distance(&self) -> f32 {
        self.me.position().distance(self.them.position())
    }

    /// Whether the target sees who attacks it.
    fn is_seen(&self) -> bool {
        let senses = self.them.creature().map(|creature| &creature.routine.senses);
        senses.and_then(|senses| senses.of(self.me.id())).is_some_and(|noticed| noticed.seen)
    }

    fn is_sneak(&self, me: &Creature<'_>, them: &Creature<'_>) -> bool {
        let towards = (self.me.position() - self.them.position()).normalize_or_zero();
        let facing = towards.dot(self.them.orientation.normalize_or_zero());
        me.is_sneak_attack(them, &SneakView { distance: self.distance(), is_seen: self.is_seen(), facing })
    }

    /// Whether the target looks where the bolts come from (K1 0x005b78e0).
    fn is_faced(&self) -> bool {
        self.them.orientation.dot(self.me.orientation) <= 0.0
    }

    /// Whether the target fights the attacker, too (K2 0x006a5110).
    fn is_answered(&self) -> bool {
        let targets = self.them.creature().map(|creature| creature.combat.targets);
        targets.is_some_and(|targets| targets.chosen == self.me.id() || targets.attacked == self.me.id())
    }

    /// What the members of the party do for each other. Only the rules of K2 look at it (K2 0x006a93a0).
    fn aid(&self) -> PartyAid {
        let Ctx { world, content, .. } = self.ctx;
        let (me, them) = (self.me.id(), self.them.id());
        let party = &world.party;
        let shares_target = party.members().iter().any(|member| {
            *member != me && state(&world.objects, *member).is_some_and(|state| state.targets.chosen == them)
        });
        // The player's character does this only for itself, companions do it for everybody.
        let largest = |of: ObjectId, what: fn(&Creature<'_>) -> i32| {
            let helpers = party.members().iter().filter(|member| **member == of || **member != party.player);
            let each = helpers.filter_map(|member| by_rules(world, content, *member, what));
            if party.contains(of) { each.max().unwrap_or(0) } else { 0 }
        };
        let is_companion = party.contains(me) && me != party.player;
        let charisma = by_rules(world, content, party.player, |player| player.modifier(Ability::Charisma));
        PartyAid {
            shares_target,
            charisma: charisma.filter(|_| is_companion).unwrap_or(0),
            inspiration: largest(me, |it| it.inspiration()),
            dread: largest(them, |it| it.dread()),
        }
    }

    /// Where a bolt goes that misses: beside the target, on one side or the other, and on until a wall stops it (K1
    /// 0x005b4aa0).
    fn stray(&self, random: &mut Random) -> Vec3 {
        /// How far beside the middle of something that is no creature.
        const THING: f32 = 0.400_020_03;
        /// The same for a creature, as a part of its size.
        const PART: f32 = 0.666_7;
        const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.5);
        const FAR: f32 = 1000.0;
        let (from, to) = (self.me.position(), self.them.position());
        let radius = super::attack::body(self.ctx, self.them).radius;
        let beside = if self.them.creature().is_some() { radius * PART } else { THING };
        let side = if random.draw() % 2 == 0 { 1.0 } else { -1.0 };
        let across = (from - to).normalize_or_zero().cross(Vec3::Z) * side * beside;
        let square = from.distance_squared(to) * 0.015;
        let height = 1.5 - square * 0.666_666_7 + (random.draw() % 1000) as f32 * 0.001 * square * 0.75;
        let start = from + CHEST;
        let aim = to + across + Vec3::new(0.0, 0.0, height);
        let end = start + (aim - start).normalize_or_zero() * FAR;
        self.ctx.content.ground().and_then(|ground| ground.view_ends(start, end)).unwrap_or(end)
    }
}

/// Chooses one of the clips. In a duel it is never the same twice in a row (K1 0x0060d0e0).
fn pick(moves: Move, last: i32, random: &mut Random) -> i32 {
    let variants = moves.variants();
    loop {
        let variant = random.draw() % variants;
        if variants == 2 || variant != last {
            return variant;
        }
    }
}

/// Lets the next blow land if its time has come. Each turn has room for one (K1 0x004faf20).
pub(super) fn land_due(ctx: &mut Ctx<'_>, id: ObjectId, passed: i32) {
    let Some(swing) = state_mut(&mut ctx.world.objects, id).and_then(|state| state.swing.as_mut()) else { return };
    if let Some(blow) = swing.blows.pop_front_if(|blow| blow.at < passed) {
        let (target, is_shot) = (swing.target, swing.is_shot);
        land(ctx, id, target, is_shot, &blow);
    }
}

/// Lets all blows land that are left.
pub(super) fn land_all(ctx: &mut Ctx<'_>, id: ObjectId) {
    while let Some(swing) = state_mut(&mut ctx.world.objects, id).and_then(|state| state.swing.as_mut()) {
        let Some(blow) = swing.blows.pop_front() else { return };
        let (target, is_shot) = (swing.target, swing.is_shot);
        land(ctx, id, target, is_shot, &blow);
    }
}

/// A blow lands, or a bolt leaves the weapon (K1 0x005b8050, 0x005b75d0, 0x005b6f30).
fn land(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, is_shot: bool, blow: &Blow) {
    let world = &mut *ctx.world;
    let now = world.clock.now();
    if blow.roll.is_some() || !is_shot {
        let hand = if blow.is_off_hand { Slot::LeftWeapon } else { Slot::RightWeapon };
        let me = world.objects.get(id).and_then(Object::creature);
        let weapon = me.and_then(|me| me.goods.worn.get(hand).or_else(|| me.goods.worn.get(Slot::RightWeapon)));
        let news = News::Attacked { weapon: weapon.unwrap_or_default(), feat: blow.feat };
        world.events.signal(now, id, target, Signal::Combat(news));
    }
    let hurt = |target: ObjectId, caller: ObjectId, delay: u64| Event {
        due: now + delay,
        caller,
        target,
        what: What::Signal(Signal::Combat(News::Hurt(Hurt { damage: blow.damage, cause: Cause::Blow }))),
    };
    match blow.result {
        Outcome::Returned => world.events.post(hurt(id, target, u64::from(blow.flight) * 2)),
        result if result.is_hit() => world.events.post(hurt(target, id, blow.flight.into())),
        _ => {}
    }
    if blow.result == Outcome::Certain && !is_shot {
        kill(ctx, target, id);
    }
}
