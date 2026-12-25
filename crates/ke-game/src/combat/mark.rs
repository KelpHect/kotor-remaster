//! What weapons and special attacks do to those they hit, besides damage.

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_rules::{CombatMove, DamageTypes, OnHit, OnHitKind};
use ke_script::Effect;

use crate::effect::{self, ALL_DAMAGE, ALL_RACES, Kind, State};
use crate::object::Object;
use crate::world::World;

/// How long a round is for effects, in seconds.
const ROUND: f32 = 6.0;

/// Something that a blow does to whom it hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// A special attack stuns him.
    Stun,
    /// K2: a special attack throws him to the ground.
    Knockdown,
    /// K2: a special attack takes his energy shields away.
    BreakShields,
    /// K2: a droid gives him a shock.
    Shock(i32),
    /// K2: he moves at half his speed for a while.
    Slow,
    /// K2: an assassin takes a part of his hit points, by the rank of the feat.
    Acid(i32),
    /// The weapon does something to him.
    OnHit(OnHit),
}

impl Mark {
    /// The effects that make it so (K1 0x005ba8e0, 0x005b9670 and those behind it).
    pub fn effects(self, world: &mut World, maker: ObjectId, target: ObjectId) -> Vec<Effect> {
        const STUNNED: f32 = 6.0;
        /// The picture of a shield that breaks (K2 0x006df2a0).
        const BROKEN_SHIELD: i32 = 8001;
        /// Weakness lasts as long, whatever the item says.
        const WEAKENED: f32 = 30.0;
        let on_hit = match self {
            Self::Stun => {
                let stun = effect::make(world, maker, Kind::State, &[State::Stunned as i32]);
                return vec![effect::for_seconds(stun, STUNNED)];
            }
            Self::Knockdown => return vec![thrown_down(world, maker)],
            Self::BreakShields => {
                let kinds = [(Kind::Visual, BROKEN_SHIELD), (Kind::ShieldBreaker, 0)];
                return kinds.map(|(kind, number)| effect::make(world, maker, kind, &[number])).to_vec();
            }
            Self::Shock(amount) => return vec![effect::plain_damage(world, maker, DamageTypes::ELECTRICAL, amount)],
            Self::Slow => {
                return vec![effect::for_seconds(effect::make(world, maker, Kind::SpeedDecrease, &[50]), ROUND)];
            }
            Self::Acid(rank) => return vec![effect::make(world, maker, Kind::AssassinAcid, &[rank])],
            Self::OnHit(on_hit) => on_hit,
        };
        let seconds = on_hit.rounds as f32 * ROUND;
        let parameter = i32::from(on_hit.parameter);
        let mut state = |state: State, pictures: &[i32], icon: i32| {
            let pictures = pictures.iter().map(|picture| (Kind::Visual, *picture));
            let parts: Vec<_> = [(Kind::State, state as i32)].into_iter().chain(pictures).collect();
            joined(world, maker, &parts, icon, seconds)
        };
        match on_hit.kind {
            OnHitKind::Sleep => {
                let sleep = state(State::Asleep, &[7, 207], 27);
                vec![effect::make(world, maker, Kind::Visual, &[94]), sleep]
            }
            OnHitKind::Stun => vec![state(State::Stunned, &[208, 207], 29)],
            OnHitKind::Paralysis => vec![state(State::Paralysed, &[232, 82, 207], 15)],
            OnHitKind::Confusion => vec![state(State::Confused, &[208, 207], 17)],
            OnHitKind::Fear => vec![state(State::Frightened, &[218, 207], 6)],
            OnHitKind::Slow => {
                let slow = joined(world, maker, &[(Kind::Slow, 0), (Kind::Visual, 207)], 28, seconds);
                vec![effect::make(world, maker, Kind::Visual, &[95]), slow]
            }
            OnHitKind::AbilityDamage => {
                let picture = effect::make(world, maker, Kind::Visual, &[91]);
                let weakness = effect::make(world, maker, Kind::AbilityDecrease, &[parameter, 1]);
                let icon = effect::make(world, maker, Kind::Icon, &[28]);
                let weakness = link(world, maker, weakness, icon);
                vec![effect::for_seconds(picture, WEAKENED), effect::for_seconds(weakness, WEAKENED)]
            }
            OnHitKind::Poison => {
                let poison = effect::make(world, maker, Kind::Poison, &[parameter]);
                let icon = effect::make(world, maker, Kind::Icon, &[23]);
                let poison = link(world, maker, poison, icon);
                vec![effect::lasting(poison, effect::Lasting::Permanent)]
            }
            OnHitKind::SlayRace => {
                let target = world.objects.get(target).and_then(Object::creature);
                if !target.is_some_and(|target| i32::from(target.sheet.race.0) == parameter) {
                    return Vec::new();
                }
                let picture = effect::make(world, maker, Kind::Visual, &[50]);
                vec![picture, effect::make(world, maker, Kind::Death, &[0, 1])]
            }
            OnHitKind::Death => vec![effect::make(world, maker, Kind::Death, &[0, 1])],
            OnHitKind::SlayAlignment => Vec::new(),
            OnHitKind::Knockdown => vec![thrown_down(world, maker)],
        }
    }
}

/// The push that brings somebody down. How long he lies there is a matter of the clips (K2 0x006df2a0, 0x006e6730).
fn thrown_down(world: &mut World, maker: ObjectId) -> Effect {
    effect::for_seconds(effect::make(world, maker, Kind::ForcePush, &[]), 0.1)
}

/// Several effects in one, with an icon beside the portrait, for some seconds.
fn joined(world: &mut World, maker: ObjectId, parts: &[(Kind, i32)], icon: i32, seconds: f32) -> Effect {
    let mut whole: Option<Effect> = None;
    for (kind, number) in parts.iter().copied().chain([(Kind::Icon, icon)]) {
        let part = effect::make(world, maker, kind, &[number]);
        whole = Some(match whole {
            Some(whole) => link(world, maker, whole, part),
            None => part,
        });
    }
    effect::for_seconds(whole.unwrap_or_default(), seconds)
}

fn link(world: &mut World, maker: ObjectId, first: Effect, second: Effect) -> Effect {
    Effect { links: [Some(Arc::new(first)), Some(Arc::new(second))], ..effect::make(world, maker, Kind::Link, &[]) }
}

/// What a special attack costs the attacker: a part of his defence for three seconds (K1 0x005ba540, 0x005ba8e0).
pub(super) fn cost(world: &mut World, maker: ObjectId, combat_move: &CombatMove) -> Option<Effect> {
    let amount = combat_move.defence_penalty;
    let numbers = [0, amount, ALL_RACES, 0, 0, ALL_DAMAGE];
    (amount != 0).then(|| effect::for_seconds(effect::make(world, maker, Kind::DefenceDecrease, &numbers), 3.0))
}
