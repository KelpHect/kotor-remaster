//! Making objects from the structures of templates and areas.

use std::f64::consts::FRAC_PI_2;

use ke_formats::gff::Struct;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::{Alignment, ClassId, PowerId};

use super::{ClassLevel, Creature, Door, Hook, Hooks, Item, Kind, Object, ObjectType, Placeable, direction};
use crate::ai::{Routine, Senses};
use crate::content::Content;
use crate::random::Random;

/// The fields that name scripts, in all files that do. No label means different occasions in different files.
const HOOKS: [(&str, Hook); 54] = [
    // Creatures (K1 0x004ebf20). Triggers use some of the names, too (K1 0x0058da80).
    ("ScriptHeartbeat", Hook::Heartbeat),
    ("ScriptOnNotice", Hook::Notice),
    ("ScriptSpellAt", Hook::SpellCastAt),
    ("ScriptAttacked", Hook::Attacked),
    ("ScriptDamaged", Hook::Damaged),
    ("ScriptDisturbed", Hook::Disturbed),
    ("ScriptEndRound", Hook::EndRound),
    ("ScriptDialogue", Hook::Dialogue),
    ("ScriptSpawn", Hook::Spawn),
    ("ScriptRested", Hook::Rested),
    ("ScriptDeath", Hook::Death),
    ("ScriptUserDefine", Hook::UserDefined),
    ("ScriptOnBlocked", Hook::Blocked),
    ("ScriptEndDialogue", Hook::EndDialogue),
    ("ScriptOnEnter", Hook::Enter),
    ("ScriptOnExit", Hook::Exit),
    // Doors and placeables (K1 0x0058a1f0, 0x00585670), areas (K1 0x00508c50), encounters (K1 0x00590820) and
    // merchants (K1 0x005c7180).
    ("OnHeartbeat", Hook::Heartbeat),
    ("OnClosed", Hook::Close),
    ("OnDamaged", Hook::Damaged),
    ("OnDeath", Hook::Death),
    ("OnDisarm", Hook::Disarm),
    ("OnInvDisturbed", Hook::Disturbed),
    ("OnLock", Hook::Lock),
    ("OnMeleeAttacked", Hook::Attacked),
    ("OnOpen", Hook::Open),
    ("OnSpellCastAt", Hook::SpellCastAt),
    ("OnUnlock", Hook::Unlock),
    ("OnUsed", Hook::Used),
    ("OnUserDefined", Hook::UserDefined),
    ("OnDialog", Hook::Dialogue),
    ("OnEndDialogue", Hook::EndDialogue),
    ("OnTrapTriggered", Hook::MineTriggered),
    ("OnClick", Hook::Click),
    ("OnFailToOpen", Hook::FailToOpen),
    ("OnEnter", Hook::Enter),
    ("OnEntered", Hook::Enter),
    ("OnExit", Hook::Exit),
    ("OnExhausted", Hook::Exhausted),
    ("OnOpenStore", Hook::Open),
    // Modules (K1 0x004c9050).
    ("Mod_OnHeartbeat", Hook::Heartbeat),
    ("Mod_OnUsrDefined", Hook::UserDefined),
    ("Mod_OnClientEntr", Hook::PlayerEnter),
    ("Mod_OnClientLeav", Hook::PlayerLeave),
    ("Mod_OnActvtItem", Hook::ActivateItem),
    ("Mod_OnAcquirItem", Hook::AcquireItem),
    ("Mod_OnUnAqreItem", Hook::LoseItem),
    ("Mod_OnModLoad", Hook::ModuleLoad),
    ("Mod_OnModStart", Hook::ModuleStart),
    ("Mod_OnPlrDeath", Hook::PlayerDeath),
    ("Mod_OnPlrDying", Hook::PlayerDying),
    ("Mod_OnPlrLvlUp", Hook::PlayerLevelUp),
    ("Mod_OnPlrRest", Hook::PlayerRest),
    ("Mod_OnSpawnBtnDn", Hook::SpawnButton),
    ("Mod_OnEquipItem", Hook::EquipItem),
];

/// The scripts that a structure names.
pub(crate) fn hooks(from: &Struct) -> Hooks {
    let mut hooks = Hooks::default();
    for (label, hook) in HOOKS {
        if let Some(script) = from.resref(label) {
            hooks.set(hook, script);
        }
    }
    hooks
}

/// An object of this type with everything that its template says. Its place comes from the area.
pub(crate) fn read(kind: ObjectType, from: &Struct, content: &Content, random: &mut Random) -> Object {
    let row = |label: &str| from.u32(label).map_or(0, |row| row as i32);
    let is_set = |label: &str| from.u8(label).is_some_and(|value| value != 0);
    let part = match kind {
        ObjectType::Module => Kind::Module,
        ObjectType::Area => Kind::Area,
        ObjectType::Creature => Kind::Creature(Box::new(creature(from, content, random))),
        ObjectType::Item => {
            Kind::Item(Box::new(Item { base: from.i32("BaseItem").unwrap_or_default(), ..Item::default() }))
        }
        ObjectType::Trigger => Kind::Trigger(Box::default()),
        ObjectType::Door => {
            let appearance = i32::from(from.u8("GenericType").unwrap_or_default());
            Kind::Door(Box::new(Door { appearance, fixed: is_set("Static") }))
        }
        ObjectType::Placeable => {
            let appearance = row("Appearance");
            let hostile = content
                .table("placeables")
                .and_then(|table| table.int(usize::try_from(appearance).ok()?, table.column("Hostile")));
            Kind::Placeable(Box::new(Placeable { appearance, fixed: is_set("Static"), hostile: hostile == Some(1) }))
        }
        ObjectType::AreaOfEffect => Kind::AreaOfEffect,
        ObjectType::Waypoint => Kind::Waypoint,
        ObjectType::Store => Kind::Store,
        ObjectType::Encounter => Kind::Encounter,
        ObjectType::Sound => Kind::Sound,
    };
    let mut object = Object::new(part, ke_script::Text::new(from.string("Tag").unwrap_or_default()));
    object.hooks = hooks(from);
    // Creatures name their faction in `FactionID`, everything else in `Faction`.
    let faction = from.u16("FactionID").map(i32::from);
    object.faction = faction.or_else(|| from.u32("Faction").map(|faction| faction as i32)).unwrap_or_default();
    object.immortal = is_set("Min1HP");
    // Creatures say how many hit points they have in `CurrentHitPoints`, things in `CurrentHP`.
    if let Some(points) = from.i16("CurrentHitPoints").or_else(|| from.i16("CurrentHP")) {
        let whole = from.i16("MaxHitPoints").or_else(|| from.i16("HP")).unwrap_or(points);
        // A door has at most as many as when it is whole (K1 0x0058a1f0), a placeable can have more (0x00585670).
        let points = if kind == ObjectType::Door { points.min(whole) } else { points };
        (object.hit_points, object.max_hit_points) = (points.into(), whole.into());
    }
    object
}

fn creature(from: &Struct, content: &Content, random: &mut Random) -> Creature {
    let appearance = i32::from(from.u16("Appearance_Type").unwrap_or_default());
    let mut routine = Routine::new(random);
    routine.senses = senses(from, appearance, content);
    let byte = |label: &str| i32::from(from.u8(label).unwrap_or_default());
    let classes = from.list("ClassList").iter().filter_map(|entry| {
        let class = ClassId(u8::try_from(entry.i32("Class")?).ok()?);
        Some(ClassLevel { class, level: u8::try_from(entry.i16("ClassLevel")?).ok()? })
    });
    let powers = from.list("ClassList").iter().flat_map(|entry| entry.list("KnownList0"));
    Creature {
        appearance,
        race: byte("Race"),
        subrace: byte("SubraceIndex"),
        gender: byte("Gender"),
        classes: classes.collect(),
        powers: powers.filter_map(|power| power.u16("Spell").map(PowerId)).collect(),
        force_points: from.i16("CurrentForce").unwrap_or_default().into(),
        alignment: Alignment::new(from.u8("GoodEvil").unwrap_or(50).into()),
        encounter: ObjectId::INVALID,
        routine,
    }
}

/// How far a creature sees and hears: a row of `ranges.2da`. The template names it, or leaves it to the appearance
/// (K1 0x005afce0).
fn senses(from: &Struct, appearance: i32, content: &Content) -> Senses {
    /// The value in a template that stands for the one of the appearance.
    const BY_APPEARANCE: u8 = 11;
    let row = match from.u8("PerceptionRange").unwrap_or(BY_APPEARANCE) {
        BY_APPEARANCE => content
            .table("appearance")
            .and_then(|table| table.int(usize::try_from(appearance).ok()?, table.column("PERCEPTIONDIST"))),
        row => Some(row.into()),
    };
    let range = |column: &str| {
        let ranges = content.table("ranges")?;
        ranges.float(usize::try_from(row?).ok()?, ranges.column(column))
    };
    let (sight, hearing) = (range("PrimaryRange").unwrap_or_default(), range("SecondaryRange").unwrap_or_default());
    Senses::new(sight, hearing)
}

/// Where the area puts an object (K1 0x00504a70, 0x0050a0e0): a place, and a direction as a vector or as an angle.
pub(crate) fn place(object: Object, from: &Struct) -> Object {
    let number = |label: &str| from.f32(label);
    let position = |x: &str, y: &str, z: &str| {
        Some(Vec3::new(number(x)?, number(y).unwrap_or_default(), number(z).unwrap_or_default()))
    };
    let at = position("XPosition", "YPosition", "ZPosition").or_else(|| position("X", "Y", "Z"));
    let mut object = object.at(at.unwrap_or(Vec3::ZERO));
    if let Some(bearing) = number("Bearing") {
        // A door or placeable without a turn looks along +Y.
        object.orientation = direction(f64::from(bearing) + FRAC_PI_2);
    } else if let Some(x) = number("XOrientation") {
        object.orientation = Vec3::new(x, number("YOrientation").unwrap_or_default(), 0.0);
    }
    object
}
