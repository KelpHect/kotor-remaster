//! What goes on in a saved game: effects on objects, what they are about to do, scripts that wait, fights and events.
//!
//! What the numbers of effects, actions, attacks and events stand for is a matter of the game's rules.

use ke_math::Vec3;

use crate::CodePage;
use crate::gff::Struct;
use crate::objects::NO_OBJECT;
use crate::variables::{Location, Variables};
use crate::view::{Field, field, field_or, fields, flag, inner_or_default, list, list_of, part, vec3, view};

view! {
    /// What a saved game says about every object of an area but the sounds. K1 reads it at 0x004d1cf0, K2 at 0x0053fc70.
    pub struct ObjectState {
        /// Scripts can give it orders.
        commandable: bool = field_or("Commandable", true),
        variables: Variables = part(),
        effects: Vec<Effect> = list("EffectList"),
        /// What it is about to do, the next first.
        actions: Vec<Action> = list("ActionList"),
    }

    /// An effect (K1 0x005043a0, K2 0x005e5510).
    pub struct Effect {
        id: u64 = field("Id"),
        kind: u16 = field("Type"),
        /// The lowest three bits: 0 it happens at once, 1 it lasts for a time, 2 for ever. The original leaves out those with 3,
        /// which come from worn items, and all with `skip_on_load`: it makes them anew (K1 0x004d1be0).
        subtype: u16 = field("SubType"),
        skip_on_load: bool = field("SkipOnLoad"),
        /// Seconds.
        duration: f32 = field("Duration"),
        /// When it ends: the day, and the time of day in milliseconds.
        end: [u32; 2] = fields(["ExpireDay", "ExpireTime"]),
        creator: u32 = field("CreatorId"),
        /// A row of `spells.2da`.
        spell: u32 = field("SpellId"),
        is_exposed: bool = flag::<i32>("IsExposed"),
        ints: Vec<i32> = list_of("IntList", "Value"),
        floats: Vec<f32> = list_of("FloatList", "Value"),
        strings: Vec<String> = list_of("StringList", "Value"),
        objects: Vec<u32> = list_of("ObjectList", "Value"),
    }

    /// Something an object is about to do (K1 0x004cecb0, K2 0x0053fd50).
    pub struct Action {
        id: u32 = field("ActionId"),
        /// Actions with the same number belong together.
        group: u16 = field("GroupActionId"),
        parameters: Vec<Parameter> = parameters,
    }

    /// A script that goes on later (K1 0x005d26f0, K2 0x00703530).
    pub struct WaitingScript {
        name: String = field("Name"),
        /// The compiled script, without the header of its file.
        code: Vec<u8> = |from: &Struct, _| {
            let length = usize::try_from(from.i32("CodeSize").unwrap_or(0)).unwrap_or(0);
            let code = from.binary("Code").unwrap_or_default();
            code.get(..length).unwrap_or(code).to_vec()
        },
        /// Where it goes on in `code`, and a second place that the original keeps beside it.
        position: i32 = field("InstructionPtr"),
        second_position: i32 = field("SecondaryPtr"),
        /// The original runs no script where this isn't 0 (K1 0x005d4ad0).
        crc: u32 = field("CRC"),
        stack_size: i32 = field("StackSize"),
        stack: ScriptStack = inner_or_default("Stack"),
    }

    /// The stack of a script (K1 0x005d1ef0, K2 0x006fef80).
    pub struct ScriptStack {
        /// The cell from which the script counts its global variables.
        base: i32 = field("BasePointer"),
        cells: Vec<Cell> = cells,
    }

    /// An event as scripts see it (K1 0x004d79b0, K2 0x005e2090).
    pub struct ScriptEvent {
        kind: u16 = field("EventType"),
        ints: Vec<i32> = list_of("IntList", "Parameter"),
        floats: Vec<f32> = list_of("FloatList", "Parameter"),
        strings: Vec<String> = list_of("StringList", "Parameter"),
        objects: Vec<u32> = list_of("ObjectList", "Parameter"),
    }

    /// Something a creature can do, as scripts see it (K1 0x004caaf0, K2 0x0053e580).
    pub struct Talent {
        id: i32 = field("ID"),
        /// 0 a power, 1 a feat, 2 a skill.
        kind: i32 = field("Type"),
        class: u8 = field("MultiClass"),
        item: u32 = field("Item"),
        item_property: i32 = field("ItemPropertyIndex"),
        caster_level: u8 = field("CasterLevel"),
        meta_type: u8 = field("MetaType"),
    }

    /// Something that happens at a set time (K1 0x004b0290, K2 0x005205f0).
    pub struct Event {
        /// The day, and the time of day in milliseconds.
        due: [u32; 2] = fields(["Day", "Time"]),
        /// To whom it happens, and who has caused it.
        object: u32 = field("ObjectId"),
        caller: u32 = field("CallerId"),
        kind: u32 = field("EventId"),
        data: EventData = event_data,
    }

    /// A power that is about to hit (K1 0x004ee2e0, K2 0x00585b00).
    pub struct SpellImpact {
        /// A row of `spells.2da`.
        spell: i32 = field("SpellId"),
        caster: u32 = field("CasterId"),
        target: u32 = field("TargetId"),
        area: u32 = field("AreaId"),
        item: u32 = field("ItemId"),
        script: String = field("Script"),
        target_position: Vec3 = vec3(["TargetPosX", "TargetPosY", "TargetPosZ"]),
        /// K2: the Force points it costs.
        force_cost: i32 = field("FinalForceCost"),
    }

    /// What a creature is about to leave behind (K1 0x004af1c0, K2 0x00520fc0).
    pub struct BodyBag {
        /// A row of `bodybag.2da`.
        kind: u32 = field("BodyBagId"),
        position: Vec3 = vec3(["PositionX", "PositionY", "PositionZ"]),
    }

    /// A line for the log that is still to come (K1 0x004d6b10, K2 0x005e2900).
    pub struct Message {
        kind: u8 = field("Type"),
        ints: Vec<i32> = list_of("IntList", "IntegerValue"),
        floats: Vec<f32> = list_of("FloatList", "FloatValue"),
        objects: Vec<u32> = list_of("ObjectIDList", "ObjectValue"),
        strings: Vec<String> = list_of("StringList", "StringValue"),
    }

    /// The round of a fight in which a creature is (K1 0x004d5120, K2 0x00592840).
    pub struct CombatRound {
        has_started: bool = field("RoundStarted"),
        spell_cast: bool = field("SpellCastRound"),
        deflects_arrow: bool = field("DeflectArrow"),
        weapon_sucks: bool = field("WeaponSucks"),
        dodge_target: u32 = field_or("DodgeTarget", NO_OBJECT),
        new_target: u32 = field_or("NewAttackTarget", NO_OBJECT),
        is_paused: bool = field("RoundPaused"),
        paused_by: u32 = field_or("RoundPausedBy", NO_OBJECT),
        pause_timer: i32 = field("PauseTimer"),
        is_paused_for_ever: bool = field("InfinitePause"),
        is_engaged: bool = flag::<i32>("Engaged"),
        is_master: bool = flag::<i32>("Master"),
        master: u32 = field_or("MasterID", NO_OBJECT),
        timer: i32 = field("Timer"),
        length: i32 = field("RoundLength"),
        overlap: i32 = field("OverlapAmount"),
        bleed_timer: i32 = field("BleedTimer"),
        current_attack: u8 = field("CurrentAttack"),
        attack_id: u16 = field("AttackID"),
        attack_group: u8 = field_or("AttackGroup", 255),
        parry_index: i32 = field("ParryIndex"),
        parry_actions: u8 = field("ParryActions"),
        attacks_of_opportunity: i32 = field_or("NumAOOs", 1),
        cleaves: i32 = field_or("NumCleaves", 1),
        on_hand_attacks: i32 = field("OnHandAttacks"),
        off_hand_attacks: i32 = field("OffHandAttacks"),
        off_hand_taken: i32 = field("OffHandTaken"),
        extra_taken: i32 = field("ExtraTaken"),
        additional_attacks: i32 = field("AdditAttacks"),
        effect_attacks: i32 = field("EffectAttacks"),
        attacks: Vec<Attack> = list("AttackList"),
        special_attacks: Vec<u16> = list_of("SpecAttackList", "SpecialAttack"),
        special_attack_ids: Vec<u16> = list_of("SpecAttackIdList", "SpecialAttackId"),
        actions: Vec<CombatAction> = list("SchedActionList"),
    }

    /// An attack and what comes of it (K1 0x004d2450, K2 0x0058d5e0).
    pub struct Attack {
        group: u8 = field("AttackGroup"),
        kind: u16 = field("AttackType"),
        mode: u8 = field("AttackMode"),
        weapon_kind: u8 = field("WeaponAttackType"),
        animation_length: u16 = field("AnimationLength"),
        result: u8 = field("AttackResult"),
        missed_by: u32 = field("MissedBy"),
        concealment: u8 = field("Concealment"),
        /// Who reacts to it, when and how.
        reaction_object: u32 = field("ReactObject"),
        reaction_delay: u16 = field("ReaxnDelay"),
        reaction_animation: u16 = field("ReaxnAnimation"),
        reaction_length: u16 = field("ReaxnAnimLength"),
        is_ranged: bool = flag::<i32>("RangedAttack"),
        is_sneak: bool = flag::<i32>("SneakAttack"),
        target_position: Vec3 = vec3(["RangedTargetX", "RangedTargetY", "RangedTargetZ"]),
        ammunition: u32 = field("AmmoItem"),
        /// By the kinds of damage.
        damage: Vec<i16> = list_of("DamageList", "DamageValue"),
        is_killing_blow: bool = field("KillingBlow"),
        is_coup_de_grace: bool = field("CoupDeGrace"),
        is_critical_threat: bool = field("CriticalThreat"),
        is_deflected: bool = field("AttackDeflected"),
        /// How the numbers came about, for the log.
        attack_text: String = field("AttackDebugText"),
        damage_text: String = field("DamageDebugText"),
    }

    /// What a creature does in a round besides its attacks (K1 0x004d1e90, K2 0x0058ca50).
    pub struct CombatAction {
        kind: u8 = field("ActionType"),
        timer: i32 = field("ActionTimer"),
        animation: u16 = field("Animation"),
        animation_time: i32 = field("AnimationTime"),
        attacks: i32 = field("NumAttacks"),
        target: u32 = field("Target"),
        can_change_target: bool = field("Retargettable"),
        slot: u32 = field("InventorySlot"),
        target_repository: u32 = field("TargetRepository"),
    }

    /// A text that a creature listens for (K1 0x004d0480, K2 0x005409f0).
    pub struct ListenPattern {
        id: i32 = field("ExpressionId"),
        text: String = field("ExpressionString"),
    }

    /// How a companion follows the one in front (K1 0x004eb020, K2 0x00561d80).
    pub struct FollowInfo {
        object: u32 = field_or("FollowObject", NO_OBJECT),
        location: Vec3 = field_or("FollowLocation", Vec3::ZERO),
        last_leader_position: Vec3 = field_or("LastLeaderPos", Vec3::ZERO),
        last_position: Vec3 = field_or("LastFollowerPos", Vec3::ZERO),
        max_speed: f32 = field("MaxSpeed"),
        sticks_to_place: bool = field("StickToPos"),
        result: u32 = field_or("Result", 2),
        time_elapsed: u32 = field("TimeElapsed"),
        is_near: bool = field_or("InSafetyRange", true),
    }
}

/// What an action works with.
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// Nothing: it only keeps the places of the others.
    Nothing,
    /// A whole number.
    Int(i32),
    /// A number.
    Float(f32),
    /// An object.
    Object(u32),
    /// A text.
    String(String),
    /// A script that then goes on.
    Script(Box<WaitingScript>),
}

/// The action says how many parameters count. Both games misspell the label.
fn parameters(from: &Struct, page: CodePage) -> Vec<Parameter> {
    let parameter = |from: &Struct| match from.u32("Type") {
        Some(1) => Parameter::Int(value(from, page)),
        Some(2) => Parameter::Float(value(from, page)),
        Some(3) => Parameter::Object(value(from, page)),
        Some(4) => Parameter::String(value(from, page)),
        Some(5) => Parameter::Script(Box::new(inner_or_default("Value")(from, page))),
        _ => Parameter::Nothing,
    };
    from.list("Paramaters").iter().take(from.u16("NumParams").unwrap_or(0).into()).map(parameter).collect()
}

fn value<T: Field + Default>(from: &Struct, page: CodePage) -> T {
    field("Value")(from, page)
}

/// A value on the stack of a script.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    /// A cell of a type that the games don't have.
    Nothing,
    /// A whole number.
    Int(i32),
    /// A number.
    Float(f32),
    /// A text.
    String(String),
    /// An object.
    Object(u32),
    /// An effect.
    Effect(Box<Effect>),
    /// An event.
    Event(Box<ScriptEvent>),
    /// A place.
    Location(Location),
    /// Something a creature can do.
    Talent(Talent),
}

/// The list may be longer than the stack is high. The types from 16 on are those of the games (K1 0x0052c360, K2 0x00669370).
fn cells(from: &Struct, page: CodePage) -> Vec<Cell> {
    let height = usize::try_from(from.i32("StackPointer").unwrap_or(0)).unwrap_or(0);
    let cell = |from: &Struct| match from.i8("Type") {
        Some(3) => Cell::Int(value(from, page)),
        Some(4) => Cell::Float(value(from, page)),
        Some(5) => Cell::String(value(from, page)),
        Some(6) => Cell::Object(value(from, page)),
        Some(16) => Cell::Effect(Box::new(inner_or_default("GameDefinedStrct")(from, page))),
        Some(17) => Cell::Event(Box::new(inner_or_default("GameDefinedStrct")(from, page))),
        Some(18) => Cell::Location(inner_or_default("GameDefinedStrct")(from, page)),
        Some(19) => Cell::Talent(inner_or_default("GameDefinedStrct")(from, page)),
        _ => Cell::Nothing,
    };
    from.list("Stack").iter().take(height).map(cell).collect()
}

/// What comes with an event.
#[derive(Clone, Debug, PartialEq)]
pub enum EventData {
    /// Nothing more.
    Nothing,
    /// A number.
    Int(i32),
    /// An object.
    Object(u32),
    /// The script that goes on.
    Script(Box<WaitingScript>),
    /// The effect that begins or ends.
    Effect(Box<Effect>),
    /// The power that hits.
    Spell(Box<SpellImpact>),
    /// What scripts are told.
    Signal(Box<ScriptEvent>),
    /// The attack that hits.
    Attack(Box<Attack>),
    /// What stays behind.
    BodyBag(BodyBag),
    /// What the log says.
    Message(Box<Message>),
}

fn event_data(from: &Struct, page: CodePage) -> EventData {
    const DATA: &str = "EventData";
    let data = from.structure(DATA);
    match from.u32("EventId") {
        Some(1) => EventData::Script(Box::new(inner_or_default(DATA)(from, page))),
        Some(4) => EventData::Int(data.and_then(|data| data.u8("Value")).unwrap_or(0).into()),
        Some(5 | 14) => EventData::Effect(Box::new(inner_or_default(DATA)(from, page))),
        Some(8) => EventData::Spell(Box::new(inner_or_default(DATA)(from, page))),
        Some(9 | 27) => EventData::Int(data.and_then(|data| data.i32("Value")).unwrap_or(0)),
        Some(10 | 24 | 26) => EventData::Signal(Box::new(inner_or_default(DATA)(from, page))),
        Some(15 | 21) => EventData::Attack(Box::new(inner_or_default(DATA)(from, page))),
        Some(17) => EventData::BodyBag(inner_or_default(DATA)(from, page)),
        Some(20) => EventData::Object(data.and_then(|data| data.u32("Value")).unwrap_or(0)),
        Some(22) => EventData::Message(Box::new(inner_or_default(DATA)(from, page))),
        _ => EventData::Nothing,
    }
}

/// The original takes no event with the number 18 out of a file.
pub(crate) fn events(from: &Struct, page: CodePage) -> Vec<Event> {
    let events = from.list("EventQueue").iter().map(|event| Event::read(event, page));
    events.filter(|event| event.kind != 18).collect()
}
