use std::collections::VecDeque;

use ke_formats::Game;
use ke_frame::{ObjectId, RisingText};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{
    Ability, Attack, AttackResult, AttackRoll, Certainty, CombatMove, Creature, Damage, DamageRoll, Deflection, FeatId,
    Hand, Hit, Immunity, PartyAid, Protection, Save, Sight, Slot, SneakView, SpecialStrikeKind, Strike, Wear,
    Weighting,
};
use ke_script::Effect;

use super::attack::{Assault, body, fighter, held, is_shooting};
use super::clips::{self, Fighter, Move, Reaction};
use super::harm::rise;
use super::mark::{self, Mark};
use super::round::ATTACK;
use super::voice::{self, Call};
use super::{Cause, Hurt, News, bolt, is_helpless, kill, log, state, state_mut};
use crate::ai::unseen;
use crate::animation::{self, Animation};
use crate::content::Content;
use crate::dialogue;
use crate::effect::{self, Kind};
use crate::event::{Event, Signal, What};
use crate::object::{Object, by_rules};
use crate::party::stealth;
use crate::random::Random;
use crate::script::Ctx;

/// How long a bolt flies for each metre, in milliseconds (K1 0x005b6db0).
pub(super) const FLIGHT: f32 = 23.809_525;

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
    pub(super) flight: u32,
    /// Where the bolt goes.
    pub(super) goal: Vec3,
    /// Whether it comes from the other hand.
    pub is_off_hand: bool,
    /// Whether the weapon in the left hand fires it for the eye, whichever attack it is.
    pub(super) fires_left: bool,
    /// The way of attacking.
    pub feat: Option<FeatId>,
    /// How it ends.
    pub result: Outcome,
    /// What was rolled. Some bolts are only for the eye.
    pub roll: Option<AttackRoll>,
    /// Whether it is a sneak attack.
    pub is_sneak: bool,
    /// Whether it stuns the target, if it is of a kind that can.
    pub stuns: Option<bool>,
    /// What it does.
    pub harm: DamageRoll,
    /// What else it does to the target.
    effects: Vec<Effect>,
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

/// Rolls an attack at its start, and lets both show it. Whoever attacks no longer hides (K1 0x005bba80).
pub(super) fn resolve(ctx: &mut Ctx<'_>, id: ObjectId, assault: &Assault, is_duel: bool) {
    stealth::end(ctx.world, id);
    dialogue::drop_out(ctx, id);
    unseen::attack(ctx.world, id, assault.target);
    let mut random = ctx.world.random.combat.clone();
    let rolled = Bout::new(ctx, id, *assault, is_duel).and_then(|bout| bout.roll(&mut random));
    ctx.world.random.combat = random;
    let Some(Rolled { mut swing, clip, variant, marks, wear, cost }) = rolled else { return };
    for (blow, mark) in marks {
        let effects = mark.effects(ctx.world, id, swing.target);
        swing.blows[blow].effects.extend(effects);
    }
    effect::wear(ctx, swing.target, &wear);
    if let Some(cost) = cost.and_then(|combat_move| mark::cost(ctx.world, id, &combat_move)) {
        effect::apply(ctx, id, cost);
    }
    let last = swing.blows.back().map(|blow| blow.result);
    let any_hit = swing.blows.iter().any(|blow| blow.result != Outcome::Miss);
    let criticals = swing.blows.iter().filter(|blow| blow.result == Outcome::Critical).count();
    let (target, is_shot) = (swing.target, swing.is_shot);
    let damage: i32 = swing.blows.iter().map(|blow| blow.harm.damage.total).sum();
    if !is_shot && ctx.world.objects.get(target).is_some_and(|target| damage >= target.all_hit_points()) {
        effect::count_kill(ctx.world, id);
    }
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
    let theirs = fighter(ctx.world, ctx.content, them);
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
    /// What the blows do besides damage, each with the number of its blow.
    marks: Vec<(usize, Mark)>,
    /// What the target's protection has lost.
    wear: Vec<Wear>,
    /// The way of attacking, when it costs the attacker something.
    cost: Option<CombatMove>,
}

/// How one attack was aimed and how it ended.
#[derive(Clone, Copy)]
struct Aim {
    hand: Hand,
    result: Outcome,
    /// What was rolled, if anything was.
    roll: Option<AttackRoll>,
    /// Whether it is the first one that counts. Only that can do what is special about the way of attacking.
    is_first: bool,
    /// Whether the weapon in the left hand fires it.
    fires_left: bool,
}

/// What changes from blow to blow while an attack is rolled.
struct Throw<'a> {
    random: &'a mut Random,
    /// What still protects the target. One effect protects from all blows together.
    protection: Protection,
    blows: VecDeque<Blow>,
    marks: Vec<(usize, Mark)>,
}

impl<'a> Bout<'a> {
    fn new(ctx: &'a Ctx<'a>, id: ObjectId, assault: Assault, is_duel: bool) -> Option<Self> {
        let me = ctx.world.objects.get(id)?;
        let them = ctx.world.objects.get(assault.target)?;
        // In K1 only somebody who holds something can do more than strike.
        let has_weapon =
            ctx.content.game() == Game::K2 || held(ctx.world, ctx.content, me, Slot::RightWeapon).is_some();
        let assault = Assault { feat: assault.feat.filter(|_| has_weapon), ..assault };
        let combat_move = assault.feat.and_then(|feat| ctx.content.rules()?.combat_move(feat));
        Some(Self { ctx, me, them, assault, combat_move, is_duel })
    }

    fn roll(&self, random: &mut Random) -> Option<Rolled> {
        let Ctx { world, content, .. } = self.ctx;
        let target = self.them.id();
        let is_shot = is_shooting(world, content, self.me);
        let mut roll = |me: &Creature<'_>, them: Option<&Creature<'_>>| {
            let protection = them.map(Creature::protection).unwrap_or_default();
            let mut throw = Throw { random: &mut *random, protection, blows: VecDeque::new(), marks: Vec::new() };
            let (clip, variant) = if is_shot {
                (self.shots(me, them, &mut throw), None)
            } else {
                let (clip, variant) = self.blows(me, them, &mut throw);
                (clip, Some(variant))
            };
            let Throw { protection, blows, marks, .. } = throw;
            let cost = self.combat_move.filter(|_| blows.iter().any(|blow| blow.roll.is_some()));
            Rolled {
                swing: Swing { target, is_shot, blows },
                clip,
                variant,
                marks,
                wear: protection.wear().to_vec(),
                cost,
            }
        };
        by_rules(world, content, self.me.id(), |me| {
            // The other one only counts with its own numbers when it is a creature.
            by_rules(world, content, target, |them| roll(me, Some(them))).unwrap_or_else(|| roll(me, None))
        })
    }

    /// The blows of an attack by hand. The clip is chosen anew for each, and the last choice is played (K1 0x005bb890).
    fn blows(&self, me: &Creature<'_>, them: Option<&Creature<'_>>, throw: &mut Throw<'_>) -> (Option<i32>, i32) {
        let (mine, theirs) = (self.fighter(self.me), self.fighter(self.them));
        let is_creature = self.them.creature().is_some();
        let game = self.ctx.content.game();
        let moves = Move {
            feat: self.assault.feat,
            is_duel: self.is_duel && (mine.matches(theirs) || !mine.is_person || !theirs.is_person),
            meets_beast: !mine.is_person || is_creature && !theirs.is_person,
        };
        let is_ours = self.ctx.world.party.contains(self.them.id());
        let mut variant = state(&self.ctx.world.objects, self.me.id()).map_or(0, |state| state.variant);
        let mut clip = None;
        let main = me.main_hand_attacks(self.combat_move.as_ref());
        for number in 0..main + me.off_hand_attacks() {
            let hand = if number < main { Hand::Main } else { Hand::Off };
            let is_at_mercy = them.is_some_and(|them| them.is_at_mercy(is_ours));
            let certainty = if is_at_mercy { Certainty::Kill } else { self.certainty() };
            let (result, roll) = self.roll_attack(me, them, hand, certainty, throw.random);
            variant = pick(moves, variant, throw.random);
            let own = moves.row(game, mine, variant, |sides| throw.random.draw() % sides);
            clip = self.assault.script.map(|script| script.clip).or(own);
            let at = clips::hit_time(self.ctx.content, clip, usize::from(number));
            let place = |_: &mut Random| (at, 0, self.them.position());
            self.finish(me, them, Aim { hand, result, roll, is_first: number == 0, fires_left: false }, throw, place);
        }
        (clip, variant)
    }

    /// The bolts of an attack from afar. A clip fires more of them than the attacker has attacks; chance decides which of
    /// them count (K1 0x005bb590).
    fn shots(&self, me: &Creature<'_>, them: Option<&Creature<'_>>, throw: &mut Throw<'_>) -> Option<i32> {
        let mine = self.fighter(self.me);
        let clip = self.assault.script.map(|script| script.clip).or_else(|| clips::shot_row(mine, self.assault.feat));
        let shots = clips::shots(self.ctx, self.me, clip);
        let main = me.main_hand_attacks(self.combat_move.as_ref());
        let mut left = main + me.off_hand_attacks();
        let mut made = 0;
        for (number, shot) in shots.iter().enumerate() {
            let remaining = (shots.len() - number) as i32;
            let counts = throw.random.draw() % remaining < i32::from(left);
            let hand = if made < main { Hand::Main } else { Hand::Off };
            let (mut result, roll) = if counts {
                left -= 1;
                self.roll_attack(me, them, hand, self.certainty(), throw.random)
            } else {
                (Outcome::Miss, None)
            };
            let is_first = counts && made == 0;
            made += u8::from(counts);
            // A bolt that would miss anyway is stopped by a lightsaber or a shield for the eye.
            if result == Outcome::Miss
                && let Some(them) = them
            {
                let can_deflect = them.can_deflect(me, me.strike(hand, false)) && self.can_parry();
                result = match () {
                    () if can_deflect => Outcome::Deflected,
                    () if self.is_shielded(them, shot.is_left) => Outcome::Shielded,
                    () => Outcome::Miss,
                };
            }
            let place = |random: &mut Random| {
                let goal = match result {
                    Outcome::Miss => stray(self.ctx.content, self.me, self.them, random),
                    _ => self.them.position(),
                };
                let distance = goal.distance(self.me.position());
                (shot.at, (distance * FLIGHT) as u32, goal)
            };
            self.finish(me, them, Aim { hand, result, roll, is_first, fires_left: shot.is_left }, throw, place);
        }
        clip
    }

    /// Effects can make sure that somebody hits.
    fn certainty(&self) -> Certainty {
        if self.me.effects.has(Kind::AssuredHit) { Certainty::Hit } else { Certainty::None }
    }

    /// Whether the target can stop a bolt. An effect can make sure of that, too (K1 0x005b8e50).
    fn deflection(&self) -> Deflection {
        if !self.can_parry() {
            return Deflection::Impossible;
        }
        let assured = self.them.effects.of(Kind::AssuredDeflection).last();
        assured.map_or(Deflection::Possible, |effect| Deflection::Certain { returned: effect::int(effect, 0) != 0 })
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
            deflection: self.deflection(),
            is_answered: self.is_answered(),
            aid: self.aid(),
        };
        let roll = me.roll_attack(&attack, them, &mut || random.draw() as u16);
        (roll.result.into(), Some(roll))
    }

    /// Everything about a blow after its result, in the original's order: what a special attack does to the target, the way
    /// of a bolt, the damage, and what the weapon does.
    fn finish(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        aim: Aim,
        throw: &mut Throw<'_>,
        place: impl FnOnce(&mut Random) -> (i32, u32, Vec3),
    ) {
        let Aim { hand, result, roll, is_first, fires_left } = aim;
        let number = throw.blows.len();
        let mut stuns = None;
        if let Some(them) = them.filter(|_| is_first && result.is_hit()) {
            let special;
            (special, stuns) = self.specials(me, them, me.strike(hand, false), result, throw.random);
            throw.marks.extend(special.into_iter().map(|mark| (number, mark)));
        }
        let (at, flight, goal) = place(throw.random);
        let is_sneak = roll.is_some() && them.is_some_and(|them| self.is_sneak(me, them));
        let is_felt = (result.is_hit() || result == Outcome::Returned) && !self.is_spared();
        let harm = if is_felt { self.harm(me, them, &aim, is_sneak, throw) } else { DamageRoll::default() };
        if let Some(them) = them.filter(|_| is_felt && roll.is_some()) {
            for on_hit in me.on_hits(me.strike(hand, false)) {
                let mut dice = || throw.random.draw() as u16;
                if them.roll_on_hit(on_hit, Some(me.as_opponent()), &mut dice).works {
                    throw.marks.push((number, Mark::OnHit(*on_hit)));
                }
            }
        }
        throw.blows.push_back(Blow {
            at,
            flight,
            goal,
            is_off_hand: hand == Hand::Off,
            fires_left,
            feat: self.assault.feat,
            result,
            roll,
            is_sneak,
            stuns,
            harm,
            effects: Vec::new(),
        });
    }

    fn harm(
        &self,
        me: &Creature<'_>,
        them: Option<&Creature<'_>>,
        aim: &Aim,
        is_sneak_attack: bool,
        throw: &mut Throw<'_>,
    ) -> DamageRoll {
        let strike = me.strike(aim.hand, false);
        let simple =
            |amount: i32| DamageRoll { damage: Damage::new(me.attack_types(strike), amount), ..DamageRoll::default() };
        if let Some(script) = self.assault.script {
            return simple(script.damage);
        }
        if them.is_none() && me.cuts_doors(strike) {
            return simple(self.them.hit_points);
        }
        let hit = Hit {
            strike,
            is_critical: aim.result == Outcome::Critical,
            is_sneak_attack,
            combat_move: self.combat_move,
            // The difficulty of the server, which weighs dice, never leaves its middle (K1 0x004b1b00).
            weighting: Weighting::None,
            opponent: them.map(Creature::as_opponent),
        };
        // A bolt that comes back meets the protection of the one who has fired it.
        if aim.result == Outcome::Returned {
            return me.roll_damage(&hit, &mut me.protection(), &mut || throw.random.draw() as u16);
        }
        me.roll_damage(&hit, &mut throw.protection, &mut || throw.random.draw() as u16)
    }

    /// Whether the attack can't hurt: the story protects the target, or a member of the party strikes while somebody talks
    /// (K1 0x005bb440).
    fn is_spared(&self) -> bool {
        let world = &self.ctx.world;
        self.them.plot
            || self.assault.script.is_none() && world.dialogue.is_active() && world.party.contains(self.me.id())
    }

    /// What a special attack does when it hits, and in K2 the feats of droids, Echani and assassins. The target can save
    /// itself with its fortitude. Also says whether it is stunned, if that could be (K1 0x005ba540, 0x005ba8e0, K2 0x006db4a0,
    /// 0x006df2a0, 0x006dea90).
    fn specials(
        &self,
        me: &Creature<'_>,
        them: &Creature<'_>,
        strike: Strike,
        result: Outcome,
        random: &mut Random,
    ) -> (Vec<Mark>, Option<bool>) {
        let opponent = Some(me.as_opponent());
        let resists = |difficulty: i32, random: &mut Random| {
            let save = them.roll_save(Save::Fortitude, difficulty, None, opponent, &mut || random.draw() as u16);
            save.result.is_safe()
        };
        let (mut marks, mut stuns) = (Vec::new(), None);
        let is_critical = result == Outcome::Critical;
        let feats = me.special_strikes(strike, if is_critical { AttackResult::Critical } else { AttackResult::Hit });
        for feat in &feats {
            match feat.kind {
                SpecialStrikeKind::Repulsor { dice } => {
                    marks.push(Mark::Shock(random.dice(dice.into(), 6)));
                    let is_slowed = !them.is_immune(Immunity::MovementSpeedDecrease, opponent)
                        && random.below(100) < feat.chance
                        && !resists(feat.difficulty, random);
                    marks.extend(is_slowed.then_some(Mark::Slow));
                }
                SpecialStrikeKind::Assassin { parts } => {
                    let is_burnt = random.below(100) < feat.chance && !resists(feat.difficulty, random);
                    marks.extend(is_burnt.then_some(Mark::Acid(5 - parts)));
                }
                SpecialStrikeKind::Echani => {}
            }
        }
        let combat_move = self.combat_move.unwrap_or(CombatMove::NONE);
        marks.extend(combat_move.drops_shields.then_some(Mark::BreakShields));
        let mut is_marked = false;
        if let Some(ability) = combat_move.stun {
            is_marked =
                !them.is_immune(Immunity::Stun, opponent) && !resists(me.level() + me.modifier(ability), random);
            marks.extend(is_marked.then_some(Mark::Stun));
            stuns = Some(is_marked);
        } else if let Some(ability) = combat_move.knockdown.filter(|_| is_critical) {
            let difficulty = me.level() + 2 * me.modifier(ability);
            is_marked = !them.is_immune(Immunity::Knockdown, opponent) && !resists(difficulty, random);
            marks.extend(is_marked.then_some(Mark::Knockdown));
        }
        for feat in feats.iter().filter(|feat| feat.kind == SpecialStrikeKind::Echani && !is_marked) {
            let falls = !them.is_immune(Immunity::Knockdown, opponent)
                && !resists(feat.difficulty, random)
                && random.below(100) < feat.chance;
            marks.extend(falls.then_some(Mark::Knockdown));
        }
        (marks, stuns)
    }

    fn fighter(&self, object: &Object) -> Fighter {
        fighter(self.ctx.world, self.ctx.content, object)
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

    /// Whether the target could stop a bolt with its lightsaber: it sees who fires, and has not thrown it (K1 0x005b78e0).
    fn can_parry(&self) -> bool {
        self.is_faced() && !self.ctx.world.flights.has_weapon_of(self.them.id())
    }

    /// Whether the target's energy shield stops this kind of bolt. Whoever knows how to use a lightsaber against them relies
    /// on that, even when he holds none (K1 0x005b78e0).
    fn is_shielded(&self, them: &Creature<'_>, is_left: bool) -> bool {
        let feats = [FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE];
        let relies_on_saber = feats.into_iter().any(|feat| them.has_feat(feat)) && !them.is_helpless;
        let has_shield = || self.them.effects.of(Kind::ForceShield).next().is_some_and(|it| effect::int(it, 0) != 0);
        let ammunition = || bolt::ammunition(self.ctx, self.me, is_left);
        !relies_on_saber && has_shield() && ammunition().is_some_and(|kind| bolt::is_stopped(self.ctx.content, kind))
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
}

/// Where a bolt goes that misses: beside the target, on one side or the other, and on until a wall stops it (K1
/// 0x005b4aa0).
pub(super) fn stray(content: &Content, me: &Object, them: &Object, random: &mut Random) -> Vec3 {
    /// How far beside the middle of something that is no creature.
    const THING: f32 = 0.400_020_03;
    /// The same for a creature, as a part of its size.
    const PART: f32 = 0.666_7;
    const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    const FAR: f32 = 1000.0;
    let (from, to) = (me.position(), them.position());
    let radius = body(content, them).radius;
    let beside = if them.creature().is_some() { radius * PART } else { THING };
    let side = if random.draw() % 2 == 0 { 1.0 } else { -1.0 };
    let across = (from - to).normalize_or_zero().cross(Vec3::Z) * side * beside;
    let square = from.distance_squared(to) * 0.015;
    let height = 1.5 - square * 0.666_666_7 + (random.draw() % 1000) as f32 * 0.001 * square * 0.75;
    let start = from + CHEST;
    let aim = to + across + Vec3::new(0.0, 0.0, height);
    let end = start + (aim - start).normalize_or_zero() * FAR;
    content.ground().and_then(|ground| ground.view_ends(start, end)).unwrap_or(end)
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
    log::tell_blow(ctx, id, target, is_shot, blow);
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
        what: What::Signal(Signal::Combat(News::Hurt(Hurt { damage: blow.harm.damage, cause: Cause::Blow }))),
    };
    match blow.result {
        Outcome::Returned => world.events.post(hurt(id, target, u64::from(blow.flight) * 2)),
        result if result.is_hit() => world.events.post(hurt(target, id, blow.flight.into())),
        // Bolts of the leader that miss are not told (K1 0x005b75d0).
        _ if !is_shot && world.party.leader() == id => rise(ctx, target, RisingText::Miss),
        _ => {}
    }
    if is_shot {
        bolt::fire(ctx, id, target, blow);
    }
    // What a blade does to a creature works at once, and before the damage. Everything else takes the way of the damage.
    let is_creature = ctx.world.objects.get(target).is_some_and(|target| target.creature().is_some());
    for effect in &blow.effects {
        if is_creature && !is_shot {
            effect::apply(ctx, target, effect.clone());
        } else {
            effect::apply_later(ctx.world, target, effect.clone(), blow.flight.into());
        }
    }
    if blow.result == Outcome::Certain && !is_shot {
        kill(ctx, target, id);
    }
}
