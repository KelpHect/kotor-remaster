use ke_formats::gff::LocString;
use ke_formats::objects::Portrait;
use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{ClassLevels, Equipment, Form, PowerId, Rules, Scaling, Sheet};
use ke_script::Action;

use super::Object;
use crate::ai::Routine;
use crate::ambience;
use crate::animation::Manner;
use crate::appearance::Face;
use crate::combat;
use crate::content::Content;
use crate::effect::{self, Condition};
use crate::globals::Global;
use crate::item::{Goods, wear};
use crate::movement;
use crate::party::Membership;
use crate::power;
use crate::script::{Ctx, Table};
use crate::trap::Watch;
use crate::world::World;

/// What only creatures have.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Creature {
    /// The row in `appearance.2da`.
    pub appearance: i32,
    /// That row when it isn't in a disguise. Only somebody in a disguise has one.
    pub own_appearance: Option<i32>,
    /// Its head, when it isn't the usual one.
    pub face: Face,
    /// The picture of its face on the screens.
    pub portrait: Portrait,
    /// What the player reads behind its first name.
    pub last_name: LocString,
    /// 0 male, 1 female, 2 both, 3 other, 4 none.
    pub gender: i32,
    /// How hard it is to beat.
    pub challenge_rating: f32,
    /// K2: how it grows with the player.
    pub balance: Balance,
    /// The voice with which it calls out: a row of `soundset.2da`.
    pub sound_set: Option<u16>,
    /// What it is by itself: race, classes, abilities, skills, feats, powers, alignment and experience.
    pub sheet: Sheet,
    /// Its Force points now.
    pub force_points: i32,
    /// What effects have made of it.
    pub condition: Condition,
    /// What it can do like a power, without having learned it.
    pub abilities: Vec<power::Ability>,
    /// The encounter that brought it in.
    pub encounter: ObjectId,
    /// When it thinks and looks around, and whom it notices.
    pub routine: Routine,
    /// Its round, its attacks and whom it fights.
    pub combat: combat::State,
    /// The triggers, encounters, doors and effects that know that it is on their ground.
    pub inside: Vec<ObjectId>,
    /// How it holds itself.
    pub manner: Manner,
    /// What it wears and carries, and its money.
    pub goods: Goods,
    /// How it moves.
    pub movement: movement::State,
    /// What it has to do with the party.
    pub membership: Membership,
    /// When it looked for mines.
    pub watch: Watch,
}

/// How a creature of K2 grows with the player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Balance {
    /// The row of `autobalance.2da`. Row 0 changes nothing.
    pub set: u8,
    /// The player's level when the creature came to life, or 0 before that.
    pub player_level: u8,
}

impl Default for Creature {
    fn default() -> Self {
        Self {
            appearance: 0,
            own_appearance: None,
            face: Face::default(),
            portrait: Portrait::Texture(ResRef::default()),
            last_name: LocString::default(),
            gender: 0,
            challenge_rating: 0.0,
            balance: Balance::default(),
            sound_set: None,
            sheet: Sheet::default(),
            force_points: 0,
            condition: Condition::default(),
            abilities: Vec::new(),
            encounter: ObjectId::INVALID,
            routine: Routine::default(),
            combat: combat::State::default(),
            inside: Vec::new(),
            manner: Manner::default(),
            goods: Goods::default(),
            movement: movement::State::default(),
            membership: Membership::default(),
            watch: Watch::default(),
        }
    }
}

impl Creature {
    /// Whether texts about it use the words for a woman.
    pub fn is_female(&self) -> bool {
        self.gender == 1
    }

    /// Its Force points with those that effects lend it (K1 0x005396f0).
    pub fn all_force_points(&self) -> i32 {
        self.force_points + self.condition.lent_force_points
    }
}

/// Asks the rules about a creature as it is now: `by_rules(world, content, id, |it| it.max_hit_points())`. There is no
/// answer about anything else, nor when a table of the rules is missing.
pub fn by_rules<T>(
    world: &World,
    content: &Content,
    id: ObjectId,
    ask: impl FnOnce(&ke_rules::Creature<'_>) -> T,
) -> Option<T> {
    by_rules_wearing(world, content, id, &wear::equipment(world, content.rules()?, id), ask)
}

/// Like [`by_rules`], but about the creature as it would be if it wore something else.
pub fn by_rules_wearing<T>(
    world: &World,
    content: &Content,
    id: ObjectId,
    equipment: &Equipment,
    ask: impl FnOnce(&ke_rules::Creature<'_>) -> T,
) -> Option<T> {
    let object = world.objects.get(id)?;
    let (rules, creature) = (content.rules()?, object.creature()?);
    // `effect::wear` counts on this order.
    let mut effects = wear::effects(rules, equipment);
    effects.extend(object.effects.for_rules(&world.objects, rules));
    let creature = ke_rules::Creature {
        size: content.bodies().body(creature.appearance).size,
        scaling: scaling(world, rules, id, creature.balance),
        is_in_party: world.party.contains(id),
        is_helpless: effect::is_debilitated(world, id),
        is_blind: object.effects.has(effect::Kind::Blindness),
        hit_points: Some(object.all_hit_points()),
        form: object.powers.form.and_then(Form::from_power),
        fury: creature.condition.fury.map_or(0, i32::from),
        room_force: ambience::force_at(world, content, object.position()),
        ..ke_rules::Creature::new(rules, &creature.sheet, equipment, &effects)
    };
    Some(ask(&creature))
}

/// Whoever hasn't come to life yet grows with the player's level of now, and nobody of the party does (K2 0x006a4e00).
fn scaling(world: &World, rules: &Rules, id: ObjectId, balance: Balance) -> Scaling {
    if world.party.contains(id) {
        return Scaling::NONE;
    }
    let level = if balance.player_level == 0 { player_level(world) } else { balance.player_level };
    rules.scaling(balance.set, level)
}

/// The player's level as the scripts of K2 keep it.
pub(crate) fn player_level(world: &World) -> u8 {
    match world.globals.get("G_PC_LEVEL") {
        Some(Global::Number(level)) => *level as u8,
        _ => 0,
    }
}

/// Lets a creature of K2 grow with the player just before its script for coming to life. Only its hit points change for
/// good; the rules add everything else whenever they are asked (0x0058bce0).
pub(crate) fn grow(world: &mut World, content: &Content, id: ObjectId) {
    let level = player_level(world);
    let Some(rules) = content.rules().filter(|_| content.game() == Game::K2 && !world.party.contains(id)) else {
        return;
    };
    let creature = world.objects.get_mut(id).and_then(Object::creature_mut);
    let Some(creature) = creature.filter(|creature| creature.balance.set != 0) else { return };
    creature.balance.player_level = level;
    let scaling = rules.scaling(creature.balance.set, level);
    scaling.strengthen(&mut creature.sheet);
    creature.challenge_rating = scaling.challenge.map_or(creature.challenge_rating, |rating| rating as f32);
    let most = by_rules(world, content, id, |it| it.max_hit_points());
    if let (Some(object), Some(most)) = (world.objects.get_mut(id), most) {
        (object.hit_points, object.max_hit_points) = (most, most);
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetRacialType, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0, |creature| i32::from(creature.sheet.race.0))
    });
    // For anything but a creature the original gives back the number of the object it was asked about (K1 0x00546d90).
    table.add(Action::GetSubRace, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(id.raw() as i32, |creature| creature.sheet.subrace.into())
    });
    table.add(Action::GetGender, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(-1, |creature| creature.gender));
    table.add(Action::GetAppearanceType, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0, |creature| creature.appearance)
    });
    table.add(Action::GetCreatureSize, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0, |creature| ctx.content.bodies().body(creature.appearance).size.into())
    });
    table.add(Action::GetChallengeRating, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0.0, |creature| creature.challenge_rating)
    });
    table.add(Action::GetHitDice, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0, |creature| i32::from(creature.sheet.level()))
    });
    table.add(Action::GetClassByPosition, get_class_by_position);
    table.add(Action::GetLevelByPosition, get_level_by_position);
    table.add(Action::GetLevelByClass, get_level_by_class);
    table.add(Action::GetHasSpell, get_has_spell);
    table.add(Action::GetIsEncounterCreature, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).is_some_and(|creature| creature.encounter.is_valid())
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Creature> {
    ctx.world.objects.get(id).and_then(Object::creature)
}

/// Counts from 1. A creature without that many classes gives 255, anything else 0 (K1 0x00536ce0).
fn get_class_by_position(ctx: &mut Ctx<'_>, position: i32, id: ObjectId) -> i32 {
    of(ctx, id).map_or(0, |creature| at(creature, position).map_or(255, |class| i32::from(class.class.0)))
}

fn get_level_by_position(ctx: &mut Ctx<'_>, position: i32, id: ObjectId) -> i32 {
    of(ctx, id).and_then(|creature| at(creature, position)).map_or(0, |class| class.level.into())
}

fn at(creature: &Creature, position: i32) -> Option<&ClassLevels> {
    creature.sheet.classes.get(usize::try_from(position).ok()?.checked_sub(1)?)
}

/// Looks at the first two classes only.
fn get_level_by_class(ctx: &mut Ctx<'_>, class: i32, id: ObjectId) -> i32 {
    let classes = of(ctx, id).map_or(&[][..], |creature| &creature.sheet.classes);
    let found = classes.iter().take(2).rfind(|entry| i32::from(entry.class.0) == class);
    found.map_or(0, |entry| entry.level.into())
}

/// Whether the creature knows the power and has the Force points for it now (K1 0x00539440, 0x005a6e70).
fn get_has_spell(ctx: &mut Ctx<'_>, power: i32, id: ObjectId) -> bool {
    let (Some(creature), Some(rules)) = (of(ctx, id), ctx.content.rules()) else { return false };
    let Some(power) = u16::try_from(power).ok().map(PowerId).filter(|power| creature.sheet.knows(*power)) else {
        return false;
    };
    let hit_points = ctx.world.objects.get(id).map_or(0, Object::all_hit_points);
    let price = |power| by_rules(ctx.world, ctx.content, id, |it| it.price(power));
    // Here the body needs one point more than it does for casting (K2 0x006bd9c0).
    rules.power(power).and_then(price).is_some_and(|price| {
        price.force_points <= creature.all_force_points()
            && (price.hit_points == 0 || hit_points - price.hit_points > 1)
    })
}
