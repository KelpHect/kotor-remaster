//! Making objects from templates, and from what an area file or a saved game says itself.

use std::f64::consts::FRAC_PI_2;

use ke_formats::objects::{
    CreatureScripts, DoorScripts, EncounterScripts, PlaceableScripts, TriggerScripts, Utc, Utd, Ute, Uti, Utm, Utp,
    Uts, Utt, Utw,
};
use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::ObjectId;
use ke_math::real::atan2;
use ke_rules::{Alignment, Equipment, PowerId, Sheet};

use super::{Balance, Creature, Hook, Hooks, Kind, Lock, Object, Remains, direction};
use crate::ai::{Routine, Senses};
use crate::ambience::Emitter;
use crate::animation::{self, Manner};
use crate::appearance::Face;
use crate::combat;
use crate::content::Content;
use crate::door::{Door, Leaf};
use crate::effect::Condition;
use crate::encounter::Encounter;
use crate::item::{Contents, Goods, Item, Store};
use crate::map::Waypoint;
use crate::module::Passage;
use crate::movement;
use crate::party::Membership;
use crate::placeable::{Placeable, Pose};
use crate::power;
use crate::random::Random;
use crate::trap::Watch;
use crate::trigger::Trigger;

/// The scripts of an object.
pub(crate) fn hooks(scripts: impl IntoIterator<Item = (Hook, ResRef)>) -> Hooks {
    let mut hooks = Hooks::default();
    for (hook, script) in scripts {
        hooks.set(hook, script);
    }
    hooks
}

/// A creature. The original leaves one out whose race or classes make no sense (K1 0x005afce0).
pub(crate) fn creature(from: &Utc, content: &Content, random: &mut Random) -> Option<Object> {
    let sheet = match content.rules().map(|rules| rules.read_sheet(from)) {
        Some(Ok(sheet)) => sheet,
        Some(Err(error)) => {
            ke_log::warn!("the creature {} can't be made: {error}", from.tag);
            return None;
        }
        // Without the tables of the rules, as in tests, it is nobody in particular.
        None => Sheet::default(),
    };
    let points = points(from, &sheet, content);
    let mut routine = Routine::new(random);
    routine.senses = senses(from, content);
    routine.senses.roll(random);
    let part = Creature {
        appearance: from.appearance.into(),
        own_appearance: from.state.own_appearance.map(i32::from),
        face: Face { head: from.duplicating_head, is_second: from.use_backup_head },
        portrait: from.portrait,
        last_name: from.last_name.clone(),
        gender: from.gender.into(),
        challenge_rating: from.challenge_rating,
        balance: Balance { set: from.k2.multiplier_set, player_level: from.k2.player_level_at_spawn },
        sound_set: from.sound_set,
        sheet,
        force_points: points.force,
        condition: Condition::default(),
        abilities: from.special_abilities.iter().map(power::Ability::read).collect(),
        encounter: ObjectId::INVALID,
        routine,
        combat: combat::State::default(),
        inside: Vec::new(),
        manner: Manner::stored(from.state.ambient_animation),
        goods: Goods { body_bag: from.body_bag, ..Goods::default() },
        movement: movement::State::read(from, content),
        membership: Membership {
            style: from.state.ai_state as u16,
            made_by_player: from.k2.created_by_player,
            own_alignment: Alignment::new(from.k2.base_alignment.map_or(from.good_evil.into(), i32::from)),
            puppet: from.k2.puppet.and_then(|puppet| u8::try_from(puppet).ok()),
            ..Membership::default()
        },
        watch: Watch::default(),
    };
    let mut object = Object::new(Kind::Creature(Box::new(part)), content.encode(&from.tag));
    let CreatureScripts {
        on_heartbeat,
        on_notice,
        on_spell_at,
        on_attacked,
        on_damaged,
        on_disturbed,
        on_end_round,
        on_dialogue,
        on_end_dialogue,
        on_spawn,
        on_rested,
        on_death,
        on_user_defined,
        on_blocked,
    } = from.scripts;
    object.hooks = hooks([
        (Hook::Heartbeat, on_heartbeat),
        (Hook::Notice, on_notice),
        (Hook::SpellCastAt, on_spell_at),
        (Hook::Attacked, on_attacked),
        (Hook::Damaged, on_damaged),
        (Hook::Disturbed, on_disturbed),
        (Hook::EndRound, on_end_round),
        (Hook::Dialogue, on_dialogue),
        (Hook::EndDialogue, on_end_dialogue),
        (Hook::Spawn, on_spawn),
        (Hook::Rested, on_rested),
        (Hook::Death, on_death),
        (Hook::UserDefined, on_user_defined),
        (Hook::Blocked, on_blocked),
    ]);
    object.name = from.first_name.clone();
    object.talker.conversation = from.conversation;
    object.talker.with_anybody = from.party_interact;
    object.faction = faction(from.faction, content);
    object.plot = from.plot;
    object.immortal = from.min_1_hp;
    object.remains = Remains {
        destroyable: from.state.is_destroyable,
        raiseable: from.state.is_raiseable,
        selectable: from.state.dead_selectable,
        ..Remains::default()
    };
    (object.hit_points, object.max_hit_points) = (points.hits, points.most_hits);
    object.animation = animation::State::stored(from.state.animation);
    object.powers.form = Some(PowerId(from.k2.form as u16)).filter(|form| form.0 != 0);
    Some(object)
}

/// The faction of a creature. In the place of one that doesn't exist it gets the first hostile one (K1 0x004f1c40).
fn faction(number: Option<u16>, content: &Content) -> i32 {
    const FIRST_HOSTILE: i32 = 1;
    let count = content.table("repute").map_or(0, TwoDa::rows);
    number.filter(|number| usize::from(*number) < count).map_or(FIRST_HOSTILE, i32::from)
}

/// The points with which a creature starts.
struct Points {
    hits: i32,
    most_hits: i32,
    force: i32,
}

fn points(from: &Utc, sheet: &Sheet, content: &Content) -> Points {
    let (hits, force) = (from.current_hit_points.into(), from.current_force_points.into());
    let Some(rules) = content.rules() else { return Points { hits, most_hits: from.hit_points.into(), force } };
    let equipment = &Equipment::default();
    let bare = ke_rules::Creature::new(rules, sheet, equipment, &[]);
    let (hits, force) = bare.starting_points(hits, force);
    Points { hits, most_hits: bare.max_hit_points(), force }
}

/// How far a creature sees and hears: a row of `ranges.2da`. The template names it, or leaves it to the appearance
/// (K1 0x005afce0).
fn senses(from: &Utc, content: &Content) -> Senses {
    /// The value in a template that stands for the one of the appearance.
    const BY_APPEARANCE: u8 = 11;
    let row = match from.perception_range {
        BY_APPEARANCE => content
            .table("appearance")
            .and_then(|table| table.int(from.appearance.into(), table.column("PERCEPTIONDIST"))),
        row => Some(row.into()),
    };
    let mut senses = row.and_then(|row| Senses::in_row(content, usize::try_from(row).ok()?)).unwrap_or_default();
    if content.game() == Game::K2 {
        senses.blind_spot = from.k2.blind_spot;
    }
    senses
}

/// An item.
pub(crate) fn item(from: &Uti, content: &Content) -> Object {
    let mut object = Object::new(Kind::Item(Box::new(Item::read(from))), content.encode(&from.tag));
    object.name = from.name.clone();
    object.plot = from.plot;
    object
}

/// A door.
pub(crate) fn door(from: &Utd, content: &Content) -> Object {
    let mut part = Door::standing(Leaf::from_file(from.open_state));
    part.appearance = from.generic_type.into();
    part.fixed = from.is_static;
    part.lock = Lock::new(&from.lock, from.not_blastable, content);
    part.passage = Passage::of_door(&from.link, content);
    let mut object = Object::new(Kind::Door(Box::new(part)), content.encode(&from.tag));
    let DoorScripts {
        on_closed,
        on_damaged,
        on_death,
        on_disarm,
        on_heartbeat,
        on_lock,
        on_melee_attacked,
        on_open,
        on_spell_cast_at,
        on_trap_triggered,
        on_unlock,
        on_user_defined,
        on_click,
        on_fail_to_open,
        on_dialogue,
    } = from.scripts;
    object.hooks = hooks([
        (Hook::Close, on_closed),
        (Hook::Damaged, on_damaged),
        (Hook::Death, on_death),
        (Hook::Disarm, on_disarm),
        (Hook::Heartbeat, on_heartbeat),
        (Hook::Lock, on_lock),
        (Hook::Attacked, on_melee_attacked),
        (Hook::Open, on_open),
        (Hook::SpellCastAt, on_spell_cast_at),
        (Hook::MineTriggered, on_trap_triggered),
        (Hook::Unlock, on_unlock),
        (Hook::UserDefined, on_user_defined),
        (Hook::Click, on_click),
        (Hook::FailToOpen, on_fail_to_open),
        (Hook::Dialogue, on_dialogue),
    ]);
    object.name = from.name.clone();
    object.talker.conversation = from.conversation;
    object.faction = from.faction as i32;
    object.plot = from.plot;
    object.immortal = from.min_1_hp;
    // It has at most as many hit points as when it is whole (K1 0x0058a1f0).
    let points = from.current_hit_points.min(from.hit_points);
    (object.hit_points, object.max_hit_points) = (points.into(), from.hit_points.into());
    object
}

/// A placeable. It can have more hit points than when it is whole (K1 0x00585670).
pub(crate) fn placeable(from: &Utp, content: &Content) -> Object {
    let hostile = content
        .table("placeables")
        .and_then(|table| table.int(usize::try_from(from.appearance).ok()?, table.column("Hostile")));
    let part = Placeable {
        appearance: from.appearance as i32,
        bearing: 0.0,
        usable: from.is_usable,
        hostile: hostile == Some(1),
        // One that is open says so in a saved game.
        pose: if from.is_open { Pose::Open } else { Pose::from_file(from.animation_state) },
        lock: Lock::new(&from.lock, from.not_blastable, content),
        lit: from.light_is_on.unwrap_or_default(),
        contents: Contents::read(from),
    };
    let mut object = Object::new(Kind::Placeable(Box::new(part)), content.encode(&from.tag));
    let PlaceableScripts {
        on_closed,
        on_damaged,
        on_death,
        on_disarm,
        on_heartbeat,
        on_inventory_disturbed,
        on_lock,
        on_melee_attacked,
        on_open,
        on_spell_cast_at,
        on_unlock,
        on_used,
        on_user_defined,
        on_dialogue,
        on_end_dialogue,
        on_trap_triggered,
        on_fail_to_open,
    } = from.scripts;
    object.hooks = hooks([
        (Hook::Close, on_closed),
        (Hook::Damaged, on_damaged),
        (Hook::Death, on_death),
        (Hook::Disarm, on_disarm),
        (Hook::Heartbeat, on_heartbeat),
        (Hook::Disturbed, on_inventory_disturbed),
        (Hook::Lock, on_lock),
        (Hook::Attacked, on_melee_attacked),
        (Hook::Open, on_open),
        (Hook::SpellCastAt, on_spell_cast_at),
        (Hook::Unlock, on_unlock),
        (Hook::Used, on_used),
        (Hook::UserDefined, on_user_defined),
        (Hook::Dialogue, on_dialogue),
        (Hook::EndDialogue, on_end_dialogue),
        (Hook::MineTriggered, on_trap_triggered),
        (Hook::FailToOpen, on_fail_to_open),
    ]);
    object.name = from.name.clone();
    object.talker.conversation = from.conversation;
    object.talker.with_anybody = from.party_interact;
    object.faction = from.faction as i32;
    object.plot = from.plot;
    object.immortal = from.min_1_hp;
    (object.hit_points, object.max_hit_points) = (from.current_hit_points.into(), from.hit_points.into());
    object
}

/// A trigger. Its ground comes from the area.
pub(crate) fn trigger(from: &Utt, content: &Content) -> Object {
    let mut object = Object::new(Kind::Trigger(Box::new(Trigger::read(from, content))), content.encode(&from.tag));
    object.name = from.name.clone();
    let TriggerScripts { on_heartbeat, on_enter, on_exit, on_user_defined, on_trap_triggered, on_disarm, on_click } =
        from.scripts;
    object.hooks = hooks([
        (Hook::Heartbeat, on_heartbeat),
        (Hook::Enter, on_enter),
        (Hook::Exit, on_exit),
        (Hook::UserDefined, on_user_defined),
        (Hook::MineTriggered, on_trap_triggered),
        (Hook::Disarm, on_disarm),
        (Hook::Click, on_click),
    ]);
    // Most mines leave it to their kind what happens to whoever sets them off.
    if object.hooks.get(Hook::MineTriggered).is_none()
        && let Some(script) = object.trap().and_then(|trap| trap.script(content))
    {
        object.hooks.set(Hook::MineTriggered, script);
    }
    object.faction = from.faction as i32;
    object
}

/// An encounter.
pub(crate) fn encounter(from: &Ute, content: &Content) -> Object {
    let part = Encounter::read(from, content);
    let mut object = Object::new(Kind::Encounter(Box::new(part)), content.encode(&from.tag));
    object.name = from.name.clone();
    let EncounterScripts { on_entered, on_exit, on_heartbeat, on_exhausted, on_user_defined } = from.scripts;
    object.hooks = hooks([
        (Hook::Enter, on_entered),
        (Hook::Exit, on_exit),
        (Hook::Heartbeat, on_heartbeat),
        (Hook::Exhausted, on_exhausted),
        (Hook::UserDefined, on_user_defined),
    ]);
    object.faction = from.faction as i32;
    object
}

/// A waypoint, at its place.
pub(crate) fn waypoint(from: &Utw, content: &Content) -> Object {
    let mut object =
        Object::new(Kind::Waypoint(Box::new(Waypoint::read(from))), content.encode(&from.tag)).at(from.position);
    object.name = from.name.clone();
    object.orientation = from.orientation;
    object
}

/// A sound.
pub(crate) fn sound(from: &Uts, content: &Content) -> Object {
    Object::new(Kind::Sound(Box::new(Emitter::read(from))), content.encode(&from.tag))
}

/// A shop.
pub(crate) fn store(from: &Utm, content: &Content) -> Object {
    let mut object = Object::new(Kind::Store(Box::new(Store::read(from))), content.encode(&from.tag));
    object.name = from.name.clone();
    object.hooks = hooks([(Hook::Open, from.on_open)]);
    object
}

/// Which way a door or placeable looks that stands at this angle. Without a turn it looks along +Y (K1 0x005896e0,
/// 0x005853c0).
pub(crate) fn bearing(angle: f32) -> ke_math::Vec3 {
    direction(f64::from(angle) + FRAC_PI_2)
}

/// The angle at which a placeable stands that looks this way (K1 0x004aa0f0).
pub(crate) fn angle(direction: ke_math::Vec3) -> f32 {
    atan2((-direction.x).into(), direction.y.into()) as f32
}
