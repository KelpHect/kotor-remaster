//! The objects of an area as their templates describe them, and as they are written into saved games.
//!
//! K1's readers are at 0x005afce0 and 0x00500350 (creatures), 0x0055fcd0 (items), 0x0058a1f0 (doors), 0x00585670
//! (placeables), 0x0058da80 (triggers), 0x00592430 (encounters), 0x005c9040 (sounds), 0x005c7180 (shops) and 0x005c7f30
//! (waypoints). K2's are at 0x006afed0, 0x00574180, 0x00601740, 0x0061a210, 0x005ef570, 0x00620250, 0x00625360, 0x006295d0,
//! 0x0062af70 and 0x00628c40. Fields marked with K2 are read by the second game only.

use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::gff::{LocString, Struct};
use crate::state::{CombatRound, FollowInfo, ListenPattern};
use crate::view::{
    View, direction, field, field_or, fields, flag, inner, list, list_of, optional, part, unless, vec3, view,
};
use crate::{CodePage, ResRef};

/// The object that is no object, for scripts and in saved games.
pub const NO_OBJECT: u32 = 0x7f00_0000;

/// Where an object comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source<T> {
    /// From the template with this name.
    Template(ResRef),
    /// From here: saved games contain objects as a whole.
    Here(Box<T>),
}

/// The template in a field, or the object itself when there is no such field.
pub(crate) fn source<T: View>(label: &str) -> impl Fn(&Struct, CodePage) -> Source<T> {
    move |from, page| match from.resref(label) {
        Some(template) => Source::Template(template),
        None => Source::Here(Box::new(T::view(from, page))),
    }
}

/// The picture of an object in the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Portrait {
    /// A row of `portraits.2da`.
    Row(u16),
    /// A texture.
    Texture(ResRef),
}

fn portrait(from: &Struct, _: CodePage) -> Portrait {
    match from.u16("PortraitId") {
        Some(row) if row < 0xfffe => Portrait::Row(row),
        _ => Portrait::Texture(from.resref("Portrait").unwrap_or_default()),
    }
}

/// Files of an older version say `Plot` for what is `Invulnerable` in others.
fn plot(from: &Struct, _: CodePage) -> bool {
    from.u8("Invulnerable").or_else(|| from.u8("Plot")).unwrap_or(0) != 0
}

view! {
    /// A creature (UTC). The player (BIC, `pifo.ifo`) and the companions (`AVAILNPC`) of a saved game are creatures too.
    pub struct Utc {
        /// Its name for scripts.
        tag: String = field("Tag"),
        first_name: LocString = field("FirstName"),
        last_name: LocString = field("LastName"),
        description: LocString = field("Description"),
        /// Whether this is the player.
        is_player: bool = field_or("IsPC", true),
        conversation: ResRef = field("Conversation"),
        /// Its conversation can be interrupted.
        interruptable: bool = field_or("Interruptable", true),
        portrait: Portrait = portrait,
        age: i32 = field("Age"),
        /// 0 male, 1 female, 2 both, 3 other, 4 none.
        gender: u8 = |from: &Struct, _| from.u8("Gender").unwrap_or(0).min(4),
        /// A row of `racialtypes.2da`.
        race: u8 = field_or("Race", 6),
        /// A row of `subrace.2da`.
        subrace: u8 = field("SubraceIndex"),
        starting_package: u8 = field("StartingPackage"),
        /// Strength, dexterity, constitution, intelligence, wisdom and charisma, without any bonus.
        abilities: [u8; 6] = fields(["Str", "Dex", "Con", "Int", "Wis", "Cha"]),
        classes: Vec<CreatureClass> = creature_classes,
        /// What the player chose at each level.
        levels: Vec<CreatureLevel> = list("LvlStatList"),
        experience: u32 = field("Experience"),
        gold: u32 = field("Gold"),
        /// Hit points before the bonuses of constitution and feats.
        hit_points: i16 = field_or("HitPoints", 1),
        current_hit_points: i16 = |from: &Struct, _| from.i16("CurrentHitPoints").or(from.i16("HitPoints")).unwrap_or(1),
        force_points: i16 = field("ForcePoints"),
        current_force_points: i16 = |from: &Struct, _| from.i16("CurrentForce").or(from.i16("ForcePoints")).unwrap_or(0),
        natural_armor: u8 = field("NaturalAC"),
        fortitude_bonus: i16 = field("fortbonus"),
        reflex_bonus: i16 = field("refbonus"),
        will_bonus: i16 = field("willbonus"),
        challenge_rating: f32 = field("ChallengeRating"),
        /// Unspent points.
        skill_points: u16 = field("SkillPoints"),
        /// The ranks by the rows of `skills.2da`.
        skills: Vec<u8> = list_of("SkillList", "Rank"),
        /// Rows of `feat.2da`.
        feats: Vec<u16> = list_of("FeatList", "Feat"),
        special_abilities: Vec<SpecialAbility> = list("SpecAbilityList"),
        /// From 0, the dark side, to 100.
        good_evil: u8 = |from: &Struct, _| from.u8("GoodEvil").unwrap_or(0).min(100),
        /// A row of `repute.2da` or a faction of the module. Without one it is hostile to nobody.
        faction: Option<u16> = unless("FactionID", u16::MAX),
        /// A row of `appearance.2da`.
        appearance: u16 = field("Appearance_Type"),
        phenotype: i32 = field("Phenotype"),
        /// Which of the heads.
        head: u8 = |from: &Struct, _| from.u8("Appearance_Head").unwrap_or(0).max(1),
        /// The row of `heads.2da` with which a script has replaced its own head (K1 0x00546f90).
        duplicating_head: Option<u8> = unless("DuplicatingHead", 0xff),
        /// It takes the head in the column `BACKUPHEAD` of `appearance.2da` instead of `NORMALHEAD`.
        use_backup_head: bool = field("UseBackupHead"),
        /// Rows in the colour tables of skin, hair and two tattoos.
        colors: [u8; 4] = fields(["Color_Skin", "Color_Hair", "Color_Tattoo1", "Color_Tattoo2"]),
        /// A row of `soundset.2da`.
        sound_set: Option<u16> = unless("SoundSetFile", u16::MAX),
        /// A row of `bodybag.2da`.
        body_bag: u8 = field("BodyBag"),
        /// A row of `ranges.2da`, or 11 for the one that its appearance names.
        perception_range: u8 = field_or("PerceptionRange", 11),
        /// A row of `creaturespeed.2da`.
        walk_rate: i32 = |from: &Struct, _| from.u8("MovementRate").map(i32::from).or(from.i32("WalkRate")).unwrap_or(0),
        /// It can't be hurt.
        plot: bool = plot,
        /// It can't lose its last hit point.
        min_1_hp: bool = field("Min1HP"),
        /// It doesn't turn to who speaks to it.
        not_reorienting: bool = field("NotReorienting"),
        party_interact: bool = field("PartyInteract"),
        /// It can lose its weapon.
        disarmable: bool = field_or("Disarmable", true),
        scripts: CreatureScripts = part(),
        /// What it wears, by slot.
        equipment: Vec<HeldItem> = list_of_items("Equip_ItemList", "EquippedRes"),
        inventory: Vec<HeldItem> = list_of_items("ItemList", "InventoryRes"),
        state: CreatureState = part(),
        k2: CreatureK2 = part(),
    }

    /// The scripts of a creature.
    pub struct CreatureScripts {
        on_heartbeat: ResRef = field("ScriptHeartbeat"),
        on_notice: ResRef = field("ScriptOnNotice"),
        on_spell_at: ResRef = field("ScriptSpellAt"),
        on_attacked: ResRef = field("ScriptAttacked"),
        on_damaged: ResRef = field("ScriptDamaged"),
        on_disturbed: ResRef = field("ScriptDisturbed"),
        on_end_round: ResRef = field("ScriptEndRound"),
        on_dialogue: ResRef = field("ScriptDialogue"),
        on_end_dialogue: ResRef = field("ScriptEndDialogue"),
        on_spawn: ResRef = field("ScriptSpawn"),
        on_rested: ResRef = field("ScriptRested"),
        on_death: ResRef = field("ScriptDeath"),
        on_user_defined: ResRef = field("ScriptUserDefine"),
        on_blocked: ResRef = field("ScriptOnBlocked"),
    }

    /// What a template leaves at its default and only saved games contain.
    pub struct CreatureState {
        /// The area it is in.
        area: u32 = field("AreaId"),
        detect_mode: bool = field("DetectMode"),
        stealth_mode: bool = field("StealthMode"),
        size: i32 = field_or("CreatureSize", 3),
        /// Bits.
        ai_state: i32 = field("AIState"),
        is_destroyable: bool = field_or("IsDestroyable", true),
        is_raiseable: bool = field_or("IsRaiseable", true),
        dead_selectable: bool = field_or("DeadSelectable", true),
        ambient_animation: u8 = field("AmbientAnimState"),
        animation: i32 = field_or("Animation", 10000),
        /// Its script `on_spawn` has run.
        spawned: bool = field("CreatnScrptFird"),
        /// Its own row of `appearance.2da`, when the other one is that of a disguise.
        own_appearance: Option<u16> = |from: &Struct, _| {
            (from.u8("PM_IsDisguised").unwrap_or(0) != 0).then(|| from.u16("PM_Appearance").unwrap_or(0))
        },
        /// It listens for these texts.
        listening: bool = field("Listening"),
        listen_patterns: Vec<ListenPattern> = list("ExpressionList"),
        /// Whom it has seen or heard.
        perceived: Vec<Perceived> = list("PerceptionList"),
        combat_round: Option<CombatRound> = inner("CombatRoundData"),
        follow: Option<FollowInfo> = inner("FollowInfo"),
    }

    /// What only K2 reads of a creature.
    pub struct CreatureK2 {
        /// Components and chemicals it carries.
        components: u32 = field("ItemComponent"),
        chemicals: u32 = field("Chemicals"),
        is_hologram: bool = field("Hologram"),
        /// It walks through other creatures.
        ignores_creatures: bool = field("IgnoreCrePath"),
        /// How it grows with the player's level: a row of `autobalance.2da`.
        multiplier_set: u8 = field_or("MultiplierSet", 3),
        player_level_at_spawn: u8 = field("PCLevelAtSpawn"),
        is_invisible: bool = field("WillNotRender"),
        is_confused: bool = field("Confused"),
        /// The angle behind it in which it notices nobody.
        blind_spot: f32 = field_or("BlindSpot", 120.0),
        /// The alignment it had before the player's influence.
        base_alignment: Option<i8> = unless("BaseCNPCAlignment", -1),
        fury_damage_bonus: Option<i8> = unless("FuryDamageBonus", -1),
        /// The lightsaber or Force form it uses.
        form: u32 = field("CurrentForm"),
        bonus_force_points: i32 = field("BonusForcePoints"),
        /// The number of the droid or beast that belongs to this companion.
        puppet: Option<i32> = unless("AssignedPup", -1),
        created_by_player: bool = flag::<i32>("PlayerCreated"),
        always_update: bool = field("ForceAlwaysUpdate"),
    }

    /// The levels of a creature in one class.
    pub struct CreatureClass {
        /// A row of `classes.2da`.
        class: i32 = field_or("Class", -1),
        level: i16 = field("ClassLevel"),
        /// Known Force powers: rows of `spells.2da`.
        powers: Vec<u16> = powers("KnownList0"),
    }

    /// What a level brought.
    pub struct CreatureLevel {
        class: u8 = field("LvlStatClass"),
        hit_die: u8 = field("LvlStatHitDie"),
        force_die: u8 = field("LvlStatForce"),
        /// The ability that was raised, or 255.
        ability: u8 = field("LvlStatAbility"),
        /// Points that weren't spent.
        skill_points: u16 = field("SkillPoints"),
        skills: Vec<u8> = list_of("SkillList", "Rank"),
        feats: Vec<u16> = list_of("FeatList", "Feat"),
        powers: Vec<u16> = powers("KnownList0"),
        removed_powers: Vec<u16> = powers("KnownRemoveList0"),
    }

    /// Something a creature can do like casting a power.
    pub struct SpecialAbility {
        /// A row of `spells.2da`.
        spell: u16 = field("Spell"),
        flags: u8 = field("SpellFlags"),
        caster_level: u8 = field("SpellCasterLevel"),
    }

    /// Another creature that this one has noticed (K1 0x0053c780).
    pub struct Perceived {
        object: u32 = field("ObjectId"),
        is_seen: bool = |from: &Struct, _| from.u8("PerceptionData").unwrap_or(0) & 1 != 0,
        is_heard: bool = |from: &Struct, _| from.u8("PerceptionData").unwrap_or(0) & 2 != 0,
    }
}

/// A struct without a number counts as 65535 in the original, which is no power.
fn powers(label: &str) -> impl Fn(&Struct, CodePage) -> Vec<u16> {
    move |from, _| from.list(label).iter().filter_map(|power| power.u16("Spell")).collect()
}

/// The original reads two classes at most, and leaves out one without a number.
fn creature_classes(from: &Struct, page: CodePage) -> Vec<CreatureClass> {
    let classes = from.list("ClassList").iter().take(2).map(|class| CreatureClass::read(class, page));
    classes.filter(|class| class.class >= 0).collect()
}

/// An item in the hands or the inventory of something.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldItem {
    /// The slot it is worn in, as a bit: 1 head, 2 body, 8 hands, 16 right weapon, 32 left weapon and so on. 0 or its place
    /// in an inventory.
    pub slot: u32,
    /// Its object, in a saved game.
    pub object: u32,
    /// The item.
    pub item: Source<Uti>,
    /// It stays with the body. An item from a template that doesn't say so doesn't.
    pub droppable: bool,
}

pub(crate) fn list_of_items(list: &str, template: &str) -> impl Fn(&Struct, CodePage) -> Vec<HeldItem> {
    move |from, page| {
        let item = |item: &Struct| HeldItem {
            slot: item.id,
            object: item.u32("ObjectId").unwrap_or(NO_OBJECT),
            item: source(template)(item, page),
            droppable: item.u8("Dropable").unwrap_or(0) != 0,
        };
        from.list(list).iter().map(item).collect()
    }
}

view! {
    /// An item (UTI).
    pub struct Uti {
        tag: String = field("Tag"),
        name: LocString = field("LocalizedName"),
        description: LocString = field("Description"),
        /// The description once the item is identified.
        identified_description: LocString = field("DescIdentified"),
        /// A row of `baseitems.2da`.
        base_item: i32 = field_or("BaseItem", 30),
        is_identified: bool = field_or("Identified", true),
        stack_size: u16 = field_or("StackSize", 1),
        charges: u8 = field_or("Charges", 50),
        max_charges: u8 = |from: &Struct, _| from.u8("MaxCharges").or(from.u8("Charges")).unwrap_or(50),
        /// Added to the price.
        additional_cost: u32 = field("AddCost"),
        plot: bool = field("Plot"),
        is_stolen: bool = field("Stolen"),
        is_droppable: bool = field("Dropable"),
        is_pickpocketable: bool = field("Pickpocketable"),
        is_not_equippable: bool = field("NonEquippable"),
        /// It is marked as new in the inventory.
        is_new: bool = field("NewItem"),
        /// It is about to disappear.
        is_deleting: bool = field("DELETING"),
        /// Which of the models or icons of its base item.
        model_variation: u8 = |from: &Struct, _| {
            from.u8("ModelVariation").unwrap_or_else(|| from.u8("ModelPart1").unwrap_or(0).max(1))
        },
        /// Which of the textures of armor.
        texture_variation: u8 = field_or("TextureVar", 1),
        properties: Vec<ItemProperty> = list("PropertiesList"),
        /// K1: the upgrades that are built in, as bits.
        upgrades: u32 = field("Upgrades"),
        /// K2.
        upgrade_level: u8 = field("UpgradeLevel"),
        /// K2: what is in each slot: a row of `upgrade.2da`.
        upgrade_slots: [Option<i32>; 6] = |from: &Struct, _| {
            let labels = ["UpgradeSlot0", "UpgradeSlot1", "UpgradeSlot2", "UpgradeSlot3", "UpgradeSlot4", "UpgradeSlot5"];
            labels.map(|label| from.i32(label).filter(|upgrade| *upgrade != -1))
        },
        /// What is in a container.
        contents: Vec<HeldItem> = list_of_items("ItemList", "InventoryRes"),
    }

    /// Something an item does.
    pub struct ItemProperty {
        /// A row of `itempropdef.2da`.
        property: u16 = field("PropertyName"),
        subtype: u16 = field("Subtype"),
        /// A row of `iprp_costtable.2da`, which names the table of the value.
        cost_table: u8 = field("CostTable"),
        cost_value: u16 = field("CostValue"),
        /// A row of `iprp_paramtable.2da`, which names the table of the parameter.
        parameter_table: u8 = field("Param1"),
        parameter_value: u8 = field("Param1Value"),
        chance_to_appear: u8 = field("ChanceAppear"),
        is_usable: bool = field_or("Useable", true),
        /// 255 for no limit.
        uses_per_day: u8 = field_or("UsesPerDay", 255),
        /// K1: the upgrade that it belongs to: a row of `upgrade.2da`.
        upgrade: Option<u8> = unless("UpgradeType", 255),
        /// K2: the same, for more than 255 upgrades.
        k2_upgrade: Option<u16> = unless("PropUpgrade", 255),
    }

    /// A door (UTD).
    pub struct Utd {
        tag: String = field("Tag"),
        name: LocString = field("LocName"),
        description: LocString = field("Description"),
        conversation: ResRef = field("Conversation"),
        portrait: Portrait = portrait,
        faction: u32 = field("Faction"),
        /// A row of `doortypes.2da`, when `generic_type` is 0.
        appearance: u32 = field("Appearance"),
        /// A row of `genericdoors.2da`.
        generic_type: u8 = field("GenericType"),
        /// 0 closed, 1 or 2 open to one side or the other, 3 destroyed.
        open_state: u8 = field("OpenState"),
        hit_points: i16 = field_or("HP", 1),
        current_hit_points: i16 = |from: &Struct, _| from.i16("CurrentHP").or(from.i16("HP")).unwrap_or(1),
        hardness: u8 = field("Hardness"),
        /// The saving throws: fortitude, reflex and will.
        saves: [u8; 3] = fields(["Fort", "Ref", "Will"]),
        /// It can't be hurt. That is also true of one that is static.
        plot: bool = |from: &Struct, page| plot(from, page) || from.u8("Static").unwrap_or(0) != 0,
        /// It is part of the scenery and can't be used.
        is_static: bool = field("Static"),
        min_1_hp: bool = field("Min1HP"),
        /// K2: explosions don't open it.
        not_blastable: bool = field("NotBlastable"),
        lock: Lock = part(),
        trap: Trap = trap(Trap { is_disarmable: true, is_detectable: true, is_one_shot: true, ..Trap::NONE }),
        link: Link = part(),
        /// A row of `loadscreens.2da`, for a door to another module.
        load_screen: u16 = field("LoadScreenID"),
        /// How hard it is to find.
        secret_dc: u8 = field("SecretDoorDC"),
        scripts: DoorScripts = part(),
        /// K2: a colour for its model.
        tweak_color: Option<u32> = tweak_color,
        /// K2: the player's level when it was made.
        player_level_at_spawn: u8 = field("PCLevelAtSpawn"),
    }

    /// The scripts of a door.
    pub struct DoorScripts {
        on_closed: ResRef = field("OnClosed"),
        on_damaged: ResRef = field("OnDamaged"),
        on_death: ResRef = field("OnDeath"),
        on_disarm: ResRef = field("OnDisarm"),
        on_heartbeat: ResRef = field("OnHeartbeat"),
        on_lock: ResRef = field("OnLock"),
        on_melee_attacked: ResRef = field("OnMeleeAttacked"),
        on_open: ResRef = field("OnOpen"),
        on_spell_cast_at: ResRef = field("OnSpellCastAt"),
        on_trap_triggered: ResRef = field("OnTrapTriggered"),
        on_unlock: ResRef = field("OnUnlock"),
        on_user_defined: ResRef = field("OnUserDefined"),
        on_click: ResRef = field("OnClick"),
        on_fail_to_open: ResRef = field("OnFailToOpen"),
        on_dialogue: ResRef = field("OnDialog"),
    }

    /// The lock of a door or placeable.
    pub struct Lock {
        is_locked: bool = field("Locked"),
        /// It can be locked again.
        is_lockable: bool = field("Lockable"),
        /// Nothing but the key opens it.
        key_required: bool = field("KeyRequired"),
        /// The key disappears when it was used.
        auto_remove_key: bool = field("AutoRemoveKey"),
        /// The tag of the key.
        key: String = field("KeyName"),
        open_dc: u8 = field("OpenLockDC"),
        close_dc: u8 = field("CloseLockDC"),
        /// K2: how hard it is in five steps, and a correction to that.
        difficulty: u8 = field("OpenLockDiff"),
        difficulty_modifier: i8 = field("OpenLockDiffMod"),
    }

    /// Where a door or trigger leads.
    pub struct Link {
        /// The tag of the door or waypoint on the other side.
        target: String = field("LinkedTo"),
        /// What the target is: 0 nothing, 1 a door, 2 a waypoint.
        kind: u8 = field("LinkedToFlags"),
        /// The module, when it is another one.
        module: ResRef = field("LinkedToModule"),
        /// The name of the place beyond.
        destination: LocString = field("TransitionDestination"),
    }

    /// A placeable (UTP): furniture, containers, computers and the like.
    pub struct Utp {
        tag: String = field("Tag"),
        name: LocString = field("LocName"),
        description: LocString = field("Description"),
        conversation: ResRef = field("Conversation"),
        portrait: Portrait = portrait,
        faction: u32 = field("Faction"),
        /// A row of `placeables.2da`.
        appearance: u32 = field("Appearance"),
        /// The state it is in: closed, open, on, off and so on.
        animation_state: u8 = field("AnimationState"),
        /// The animation it plays, in a saved game.
        animation: Option<i32> = optional("Animation"),
        is_open: bool = field("Open"),
        hit_points: i16 = field("HP"),
        current_hit_points: i16 = field("CurrentHP"),
        hardness: u8 = field("Hardness"),
        /// The saving throws: fortitude, reflex and will.
        saves: [u8; 3] = fields(["Fort", "Ref", "Will"]),
        /// It can't be hurt. The original protects a static one, too, but only one that has its number from a saved game.
        /// A new one is never static (K1 0x00585670, 0x005877e0).
        plot: bool = plot,
        /// It is part of the scenery and can't be used.
        is_static: bool = is_static,
        is_usable: bool = field("Useable"),
        min_1_hp: bool = field("Min1HP"),
        /// K2: explosions don't open it.
        not_blastable: bool = field("NotBlastable"),
        party_interact: bool = field("PartyInteract"),
        lock: Lock = part(),
        trap: Trap = trap(Trap::NONE),
        has_inventory: bool = field("HasInventory"),
        inventory: Vec<HeldItem> = list_of_items("ItemList", "InventoryRes"),
        /// It disappears when nothing is left in it.
        dies_when_empty: bool = field("DieWhenEmpty"),
        /// A row of `bodybag.2da`.
        body_bag: u8 = field("BodyBag"),
        /// It holds what a dead creature had.
        is_body_bag: bool = field("IsBodyBag"),
        is_corpse: bool = field("IsCorpse"),
        light_is_on: Option<bool> = optional("LightState"),
        scripts: PlaceableScripts = part(),
        /// K2: a colour for its model.
        tweak_color: Option<u32> = tweak_color,
        /// K2: the player's level when it was made.
        player_level_at_spawn: u8 = field("PCLevelAtSpawn"),
    }

    /// The scripts of a placeable.
    pub struct PlaceableScripts {
        on_closed: ResRef = field("OnClosed"),
        on_damaged: ResRef = field("OnDamaged"),
        on_death: ResRef = field("OnDeath"),
        on_disarm: ResRef = field("OnDisarm"),
        on_heartbeat: ResRef = field("OnHeartbeat"),
        on_inventory_disturbed: ResRef = field("OnInvDisturbed"),
        on_lock: ResRef = field("OnLock"),
        on_melee_attacked: ResRef = field("OnMeleeAttacked"),
        on_open: ResRef = field("OnOpen"),
        on_spell_cast_at: ResRef = field("OnSpellCastAt"),
        on_unlock: ResRef = field("OnUnlock"),
        on_used: ResRef = field("OnUsed"),
        on_user_defined: ResRef = field("OnUserDefined"),
        on_dialogue: ResRef = field("OnDialog"),
        on_end_dialogue: ResRef = field("OnEndDialogue"),
        on_trap_triggered: ResRef = field("OnTrapTriggered"),
        /// K2.
        on_fail_to_open: ResRef = field("OnFailToOpen"),
    }

    /// A shop (UTM).
    pub struct Utm {
        tag: String = field("Tag"),
        name: LocString = field("LocName"),
        /// What it pays for an item, in hundredths of the price.
        mark_down: i32 = field("MarkDown"),
        /// What it takes for an item, in hundredths of the price.
        mark_up: i32 = field("MarkUp"),
        /// Bits: 1 the player can buy, 2 the player can sell.
        trades: u8 = field_or("BuySellFlag", 3),
        on_open: ResRef = field("OnOpenStore"),
        items: Vec<StoreItem> = list("ItemList"),
    }

    /// An item in a shop.
    pub struct StoreItem {
        /// Its object, in a saved game.
        object: u32 = field_or("ObjectId", NO_OBJECT),
        item: Source<Uti> = source("InventoryRes"),
        /// The shop never runs out of it.
        is_infinite: bool = field("Infinite"),
    }

    /// An encounter (UTE): an area that creates creatures when somebody enters it.
    pub struct Ute {
        tag: String = field("Tag"),
        name: LocString = field("LocalizedName"),
        is_active: bool = field_or("Active", true),
        /// A row of `encdifficulty.2da`. Files of an older version have the number in `difficulty` alone.
        difficulty_index: Option<i32> = unless("DifficultyIndex", -1),
        difficulty: i32 = field("Difficulty"),
        faction: u32 = field_or("Faction", 1),
        /// How many creatures it creates: at least so many if it can, and never more than.
        recommended_creatures: i32 = field_or("RecCreatures", 2),
        max_creatures: i32 = field_or("MaxCreatures", 8),
        player_only: bool = field("PlayerOnly"),
        /// It starts again after `reset_time` seconds, `respawns` times.
        resets: bool = field("Reset"),
        reset_time: i32 = field_or("ResetTime", 60),
        respawns: i32 = field("Respawns"),
        /// 0 all the time, 1 once.
        spawn_option: i32 = field("SpawnOption"),
        creatures: Vec<EncounterCreature> = list("CreatureList"),
        scripts: EncounterScripts = part(),
        state: EncounterState = part(),
    }

    /// A creature that an encounter can create.
    pub struct EncounterCreature {
        template: ResRef = field("ResRef"),
        challenge_rating: f32 = field("CR"),
        /// It is created once at most.
        is_single: bool = field("SingleSpawn"),
        /// K2: so many are always created.
        guaranteed: i32 = field("GuaranteedCount"),
    }

    /// The scripts of an encounter.
    pub struct EncounterScripts {
        on_entered: ResRef = field("OnEntered"),
        on_exit: ResRef = field("OnExit"),
        on_heartbeat: ResRef = field("OnHeartbeat"),
        on_exhausted: ResRef = field("OnExhausted"),
        on_user_defined: ResRef = field("OnUserDefined"),
    }

    /// What a template leaves at its default and only saved games contain.
    pub struct EncounterState {
        has_started: bool = field("Started"),
        is_exhausted: bool = field("Exhausted"),
        spawned: i32 = field("NumberSpawned"),
        current_spawns: i32 = field("CurrentSpawns"),
        /// Day and time of day, in milliseconds.
        heartbeat: [u32; 2] = fields(["HeartbeatDay", "HeartbeatTime"]),
        last_spawn: [u32; 2] = fields(["LastSpawnDay", "LastSpawnTime"]),
        last_entered: u32 = field_or("LastEntered", NO_OBJECT),
        last_left: u32 = field_or("LastLeft", NO_OBJECT),
        custom_script_id: i32 = field("CustomScriptId"),
        area_points: f32 = field("AreaPoints"),
        spawn_pool: f32 = field("SpawnPoolActive"),
        /// Who is in it.
        objects_inside: Vec<u32> = list_of("AreaList", "AreaObject"),
        /// The creatures it still has to create.
        waiting: Vec<WaitingSpawn> = list("SpawnList"),
    }

    /// A creature that an encounter is about to create.
    pub struct WaitingSpawn {
        template: ResRef = field("SpawnResRef"),
        challenge_rating: f32 = field("SpawnCR"),
    }

    /// A trigger (UTT): an area that notices who enters it.
    pub struct Utt {
        tag: String = field("Tag"),
        name: LocString = field("LocalizedName"),
        /// 0 for scripts alone, 1 leads to another place, 2 is a trap.
        kind: i32 = field("Type"),
        faction: u32 = field("Faction"),
        /// The mouse cursor over it.
        cursor: u8 = field("Cursor"),
        portrait: Portrait = portrait,
        highlight_height: f32 = field_or("HighlightHeight", 0.1),
        /// The tag of the key that opens it, and whether that disappears then.
        key: String = field("KeyName"),
        auto_remove_key: bool = field("AutoRemoveKey"),
        trap: Trap = trap(Trap { is_one_shot: true, ..Trap::NONE }),
        link: Link = part(),
        /// A row of `loadscreens.2da`.
        load_screen: u16 = field("LoadScreenID"),
        scripts: TriggerScripts = part(),
        /// Who laid the mine, in a saved game.
        creator: u32 = field_or("CreatorId", NO_OBJECT),
        set_by_party: bool = field("SetByPlayerParty"),
    }

    /// The scripts of a trigger.
    pub struct TriggerScripts {
        on_heartbeat: ResRef = field("ScriptHeartbeat"),
        on_enter: ResRef = field("ScriptOnEnter"),
        on_exit: ResRef = field("ScriptOnExit"),
        on_user_defined: ResRef = field("ScriptUserDefine"),
        on_trap_triggered: ResRef = field("OnTrapTriggered"),
        on_disarm: ResRef = field("OnDisarm"),
        on_click: ResRef = field("OnClick"),
    }

    /// A sound in an area (UTS).
    pub struct Uts {
        tag: String = field("Tag"),
        /// The sounds it plays: one after the other, or in random order.
        sounds: Vec<ResRef> = list_of("Sounds", "Sound"),
        is_random: bool = field("Random"),
        is_active: bool = field_or("Active", true),
        /// It starts again when it has played all of them.
        is_continuous: bool = field("Continuous"),
        is_looping: bool = field("Looping"),
        /// It comes from its place, instead of from everywhere.
        is_positional: bool = field_or("Positional", true),
        /// From 0 to 127.
        volume: u8 = field_or("Volume", 127),
        volume_variation: u8 = field("VolumeVrtn"),
        pitch_variation: f32 = field("PitchVariation"),
        /// A factor for the pitch, from 0.5 to 2.
        fixed_variance: f32 = field_or("FixedVariance", 1.0),
        /// Pause between two sounds, in milliseconds, and how much it varies.
        interval: u32 = field("Interval"),
        interval_variation: u32 = field("IntervalVrtn"),
        /// Full volume up to the first distance, silence from the second on.
        min_distance: f32 = field_or("MinDistance", 10.0),
        max_distance: f32 = field_or("MaxDistance", 20.0),
        /// It is played somewhere in a rectangle around its place.
        random_position: bool = field("RandomPosition"),
        random_range: [f32; 2] = fields(["RandomRangeX", "RandomRangeY"]),
        /// When it plays: 0 by `hours`, 1 by day, 2 by night, 3 always.
        times: u8 = field_or("Times", 3),
        /// One bit per hour.
        hours: u32 = field("Hours"),
        generated_type: u32 = field("GeneratedType"),
    }

    /// A waypoint (UTW): a named place, which may have a note on the map.
    pub struct Utw {
        tag: String = field("Tag"),
        name: LocString = field("LocalizedName"),
        has_map_note: bool = field("HasMapNote"),
        map_note_enabled: bool = field("MapNoteEnabled"),
        map_note: LocString = field("MapNote"),
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = direction(["XOrientation", "YOrientation", "ZOrientation"], Vec3::X),
    }
}

/// The trap on a door or placeable, or that a trigger is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trap {
    /// Whether there is one. A trigger is one by its kind.
    pub is_trapped: bool,
    /// A row of `traps.2da`.
    pub kind: Option<u8>,
    /// It can be made harmless.
    pub is_disarmable: bool,
    /// It can be noticed.
    pub is_detectable: bool,
    /// It works once.
    pub is_one_shot: bool,
    /// How hard it is to make harmless and to notice.
    pub disarm_dc: u8,
    pub detect_dc: u8,
    /// K2: the skill of who laid it.
    pub owner_skill: i32,
}

impl Trap {
    const NONE: Self = Self {
        is_trapped: false,
        kind: None,
        is_disarmable: false,
        is_detectable: false,
        is_one_shot: false,
        disarm_dc: 0,
        detect_dc: 0,
        owner_skill: 0,
    };
}

/// The defaults differ between doors, placeables and triggers.
fn trap(default: Trap) -> impl Fn(&Struct, CodePage) -> Trap {
    move |from, _| {
        let flag = |label, default| from.u8(label).map_or(default, |flag| flag != 0);
        Trap {
            is_trapped: flag("TrapFlag", default.is_trapped),
            kind: from.u8("TrapType").filter(|kind| *kind != 255),
            is_disarmable: flag("TrapDisarmable", default.is_disarmable),
            is_detectable: flag("TrapDetectable", default.is_detectable),
            is_one_shot: flag("TrapOneShot", default.is_one_shot),
            disarm_dc: from.u8("DisarmDC").unwrap_or(0),
            detect_dc: from.u8("TrapDetectDC").unwrap_or(0),
            owner_skill: from.i32("OwnerDemolitionsSkill").unwrap_or(0),
        }
    }
}

/// A placeable whose template doesn't say it is static when it can't be used.
fn is_static(from: &Struct, _: CodePage) -> bool {
    from.u8("Static").map_or_else(|| from.u8("Useable").unwrap_or(0) != 1, |flag| flag != 0)
}

pub(crate) fn tweak_color(from: &Struct, _: CodePage) -> Option<u32> {
    (from.u8("UseTweakColor").unwrap_or(0) != 0).then(|| from.u32("TweakColor").unwrap_or(0))
}
