//! Mines: who notices them, what happens to whoever comes too near, and how they are laid and taken away.
//!
//! A mine is a trigger of its own kind. The files have room for traps on doors and placeables, too, but no door or placeable
//! of either game has one. In K2 somebody can put a mine on a locked one, which goes off a moment later and breaks the lock.

mod charge;
mod handlers;
mod notice;
mod work;

use ke_formats::objects::Utt;
use ke_formats::{Game, ResRef};
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{FeatId, Immunity, TrapKind};
use ke_script::Text;

pub use charge::Charge;
pub(crate) use charge::{burst, put_on, strength};
pub(crate) use handlers::register;
pub(crate) use notice::{look_out, show};
pub use work::{Order, can_disable, can_recover, lay};
pub(crate) use work::{command, has_room, use_skill, work};

use crate::animation::{self, Animation};
use crate::area;
use crate::clock::Time;
use crate::content::Content;
use crate::effect;
use crate::faction::{ENEMY, reputation};
use crate::item;
use crate::messages::tell;
use crate::object::{Hook, Object, by_rules};
use crate::script::Ctx;
use crate::trigger::{Around, Region};
use crate::world::World;

/// What only mines have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Trap {
    /// The row of `traps.2da`.
    pub kind: Option<u8>,
    /// Whether anybody can notice it.
    pub is_detectable: bool,
    /// Whether anybody can make it harmless or take it along.
    pub is_disarmable: bool,
    /// Whether nothing stays of it when it goes off.
    pub is_one_shot: bool,
    /// How hard it is to notice, before the difficulty of the game counts.
    pub detect_dc: i32,
    /// How hard it is to make harmless.
    pub disarm_dc: i32,
    /// Whether it is marked, so that everybody sees it.
    pub is_flagged: bool,
    /// Who has noticed it.
    pub noticed_by: Vec<ObjectId>,
    /// The creature that laid it.
    pub creator: ObjectId,
    /// Whether that one was in the party. There can be only so many of these in an area.
    pub is_of_party: bool,
    /// K2: how well that one knew mines.
    pub creator_skill: i32,
    /// The tag of an item that makes it harmless for whoever has it.
    pub key: Text,
    /// Whether that item is used up.
    pub uses_up_key: bool,
    /// K2: the locked door or box that somebody has put it on.
    pub hangs_on: ObjectId,
    /// What is still to be seen of it when it goes.
    pub farewell: Farewell,
}

/// How a mine goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Farewell {
    /// It is gone at once.
    #[default]
    Nothing,
    /// It bursts, since somebody came too near.
    Burst,
    /// Somebody takes it away.
    Removal,
}

/// When a creature looked for mines last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Watch {
    looked: Time,
}

impl Object {
    /// The mine that it is.
    pub fn trap(&self) -> Option<&Trap> {
        self.trigger()?.trap.as_deref()
    }
}

impl Trap {
    /// What a template says, when it is one of a mine (K1 0x0058da80).
    pub(crate) fn read(from: &Utt, content: &Content) -> Option<Self> {
        const MINE: i32 = 2;
        let kind = from.trap.kind.and_then(|kind| kind_of(content, kind));
        (from.kind == MINE).then(|| Self {
            kind: from.trap.kind,
            is_detectable: from.trap.is_detectable,
            is_disarmable: from.trap.is_disarmable,
            is_one_shot: from.trap.is_one_shot,
            detect_dc: kind.map_or(0, |kind| kind.detect_modifier),
            disarm_dc: kind.map_or(0, |kind| kind.disarm_modifier),
            creator: ObjectId::new(from.creator),
            is_of_party: from.set_by_party,
            creator_skill: from.trap.owner_skill,
            key: content.encode(&from.key),
            uses_up_key: from.auto_remove_key,
            ..Self::default()
        })
    }

    /// Whether a creature has noticed it.
    pub fn is_noticed_by(&self, creature: ObjectId) -> bool {
        self.noticed_by.contains(&creature)
    }

    /// The script for all mines of its kind.
    pub(crate) fn script(&self, content: &Content) -> Option<ResRef> {
        kind_of(content, self.kind?)?.script
    }

    fn notice(&mut self, creature: ObjectId) {
        if !self.is_noticed_by(creature) {
            self.noticed_by.push(creature);
        }
    }

    /// How hard it is to notice in this game.
    fn detect_dc(&self, world: &World, content: &Content) -> i32 {
        content.rules().map_or(self.detect_dc, |rules| rules.traps().difficulty(self.detect_dc, game_level(world)))
    }

    /// How hard it is to make harmless in this game.
    fn disarm_dc(&self, world: &World, content: &Content) -> i32 {
        content.rules().map_or(self.disarm_dc, |rules| rules.traps().difficulty(self.disarm_dc, game_level(world)))
    }
}

fn game_level(world: &World) -> u8 {
    world.combat.difficulty
}

fn kind_of(content: &Content, kind: u8) -> Option<&TrapKind> {
    content.rules()?.traps().kind(kind)
}

/// The mine that an object is.
pub fn of(world: &World, id: ObjectId) -> Option<&Trap> {
    world.objects.get(id)?.trap()
}

fn trap_mut(world: &mut World, id: ObjectId) -> Option<&mut Trap> {
    world.objects.get_mut(id)?.trigger_mut()?.trap.as_deref_mut()
}

/// Changes the number of the creature that laid a mine, after a game was loaded.
pub(crate) fn renumber(world: &mut World, id: ObjectId, find: impl FnOnce(ObjectId) -> ObjectId) {
    if let Some(trap) = trap_mut(world, id).filter(|trap| trap.creator.is_valid()) {
        trap.creator = find(trap.creator);
    }
}

/// What a mine looks like (K1 0x0064f4b0).
pub(crate) fn model(trap: &Trap, content: &Content) -> Option<ResRef> {
    let kind = trap.kind.and_then(|kind| kind_of(content, kind));
    kind.and_then(|kind| kind.model).or_else(|| ResRef::new("v_mnfrag"))
}

/// The ground of a trigger. A mine also notices whoever comes near without stepping on it (K1 0x0058ce40).
pub(crate) fn region(object: &Object, content: &Content, outline: Vec<Vec3>) -> Region {
    let around = || Some(Around { center: object.position(), radius: content.rules()?.traps().radius() });
    Region { around: object.trap().and_then(|_| around()), ..Region::new(object.id(), outline) }
}

/// Whether a mine goes off for a creature. The creature that laid it knows its enemies, and without one the mine itself does
/// (K1 0x0058d4a0, K2 0x00622750).
fn threatens(world: &World, content: &Content, id: ObjectId, victim: ObjectId) -> bool {
    const MINE_IMMUNITY: FeatId = FeatId(238);
    const POINT_GUARD: FeatId = FeatId(239);
    let Some((mine, trap)) = world.objects.get(id).and_then(|mine| Some((mine, mine.trap()?))) else { return false };
    let is_creature = |id: ObjectId| world.objects.get(id).is_some_and(|object| object.creature().is_some());
    let judge = if is_creature(trap.creator) { trap.creator } else { id };
    let is_enemy = reputation(&world.objects, &world.party, &world.factions, victim, judge) <= ENEMY;
    let is_of_its_side = world.objects.get(victim).is_some_and(|victim| victim.faction == mine.faction);
    let has = |who: ObjectId, feat: FeatId| {
        by_rules(world, content, who, |creature| creature.has_feat(feat)).unwrap_or(false)
    };
    let is_careful = content.game() == Game::K2
        && (has(victim, MINE_IMMUNITY) || world.party.contains(victim) && has(world.party.leader(), POINT_GUARD));
    is_creature(victim)
        && is_enemy
        && !is_of_its_side
        && !is_careful
        && !effect::is_immune(world, content, victim, Immunity::Trap, ObjectId::INVALID)
}

/// Somebody comes too near to a mine: it goes off, unless he has the key to it (K1 0x0058d570, K2 0x00622930).
pub(crate) fn enter(ctx: &mut Ctx<'_>, id: ObjectId, creature: ObjectId) {
    let is_threat = threatens(ctx.world, ctx.content, id, creature);
    // Even if nothing happens, it bursts when a script takes it away later.
    let Some(trap) = trap_mut(ctx.world, id) else { return };
    trap.farewell = Farewell::Burst;
    if !is_threat {
        return;
    }
    let (key, uses_up_key) = (trap.key.clone(), trap.uses_up_key);
    let key = Some(key).filter(|key| !key.is_empty()).and_then(|key| item::find(ctx.world, creature, key.as_bytes()));
    if let Some(key) = key {
        if uses_up_key {
            item::use_up(ctx.world, key);
        }
        disarm(ctx, id, creature);
        area::destroy_later(ctx.world, id, 0);
        return;
    }
    go_off(ctx, id, creature);
}

/// The text that says that a mine goes off.
const GOES_OFF: u32 = 1461;

/// A mine goes off because of somebody.
pub(crate) fn go_off(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId) {
    let Some(trap) = trap_mut(ctx.world, id) else { return };
    trap.farewell = Farewell::Burst;
    let is_one_shot = trap.is_one_shot;
    if let Some(mine) = ctx.world.objects.get_mut(id) {
        mine.last.entering = by;
    }
    tell(ctx.world, ctx.content, by, GOES_OFF, &[]);
    ctx.run_hook(id, Hook::MineTriggered);
    ctx.run_hook(id, Hook::Enter);
    if is_one_shot {
        area::destroy_later(ctx.world, id, 0);
    }
}

/// Lets a mine hear that somebody has made it harmless.
pub(crate) fn disarm(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId) {
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.last.disarmer = by;
    }
    ctx.run_hook(id, Hook::Disarm);
}

/// A mine is taken out of the world. Gives back until when it is still to be seen: it bursts, or somebody folds it up
/// (K1 0x0064f960).
pub(crate) fn part(ctx: &mut Ctx<'_>, id: ObjectId) -> Option<Time> {
    /// The original lets it go a little later than its clip is over.
    const REST: u64 = 500;
    let object = ctx.world.objects.get(id)?;
    let trap = object.trap()?;
    let animation = match trap.farewell {
        Farewell::Nothing => return None,
        Farewell::Burst => Animation::MINE_BURSTS,
        Farewell::Removal => Animation::MINE_FOLDS,
    };
    if trap.farewell == Farewell::Burst
        && let Some(name) = trap.kind.and_then(|kind| kind_of(ctx.content, kind)?.explosion)
    {
        ctx.output.sounds.push(SoundEvent::Play(Sound {
            name,
            group: SoundGroup::PlacedOnce,
            place: Some(object.position()),
            volume: 127,
            reach: None,
            variance: None,
        }));
    }
    let length = animation::millis(ctx.content, object, animation);
    animation::set(ctx.world, ctx.content, id, animation, 1.0);
    Some(ctx.world.clock.now() + u64::from(length) + REST)
}
