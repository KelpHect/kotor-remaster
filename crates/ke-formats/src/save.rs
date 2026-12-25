//! The files of a saved game that aren't modules.

use ke_math::Vec3;

use crate::gff::Struct;
use crate::objects::{HeldItem, Utc, list_of_items};
use crate::state::ObjectState;
use crate::view::{Field, field, field_or, fields, flag, inner, list, list_of, optional, part, vec3, view};
use crate::{CodePage, ResRef};

view! {
    /// `savenfo.res`: what the list of saved games shows. K1 reads it at 0x006c8e50, K2 at 0x00855f30.
    pub struct SaveInfo {
        /// The name the player gave it.
        name: String = field("SAVEGAMENAME"),
        area_name: String = field("AREANAME"),
        /// The module to load.
        last_module: String = field("LASTMODULE"),
        /// Seconds.
        time_played: u32 = field("TIMEPLAYED"),
        /// Bit 0: the player used a cheat. Bit 1, only in K2: the game had the files of mods (K2 0x00855f30).
        cheats: u8 = field("CHEATUSED"),
        /// Which hint for playing and which for the story comes next on the load screen.
        gameplay_hint: u8 = field("GAMEPLAYHINT"),
        story_hint: u8 = field("STORYHINT"),
        /// K2 has ten of the second.
        story_hints: [u8; 10] = fields([
            "STORYHINT0", "STORYHINT1", "STORYHINT2", "STORYHINT3", "STORYHINT4", "STORYHINT5", "STORYHINT6", "STORYHINT7",
            "STORYHINT8", "STORYHINT9",
        ]),
        portraits: [ResRef; 3] = fields(["PORTRAIT0", "PORTRAIT1", "PORTRAIT2"]),
        screenshot: String = field("SCREENSHOT"),
        /// Which downloaded modules it needs, as bits, and their names.
        live_content: u8 = field("LIVECONTENT"),
        live_modules: [String; 6] = fields(["LIVE1", "LIVE2", "LIVE3", "LIVE4", "LIVE5", "LIVE6"]),
        is_reboot_autosave: bool = field("REBOOTAUTOSAVE"),
        is_autosave: bool = field("PCAUTOSAVE"),
        autosave: Option<AutosaveInfo> = inner("AUTOSAVEPARAMS"),
        /// K2: when it was written, in the time of Windows.
        timestamp: Option<u64> = optional("TIMESTAMP"),
        k2_player_name: String = field("PCNAME"),
        k2_number: u32 = field("SAVENUMBER"),
    }

    /// Where an autosave goes on (K1 0x006c9de0, K2 0x00853550).
    pub struct AutosaveInfo {
        load_music: String = field("LOADMUSIC"),
        start_waypoint: String = field("STARTWAYPOINT"),
        movies: [String; 6] = fields(["MOVIE1", "MOVIE2", "MOVIE3", "MOVIE4", "MOVIE5", "MOVIE6"]),
        time_year: u32 = field("TIME_YEAR"),
        /// Month, day and hour.
        time_date: [u8; 3] = fields(["TIME_MONTH", "TIME_DAY", "TIME_HOUR"]),
        /// Minute, second and millisecond.
        time: [u16; 3] = fields(["TIME_MINUTE", "TIME_SECOND", "TIME_MILLISECOND"]),
        /// Day and time of day.
        time_paused: [u32; 2] = fields(["TIME_PAUSEDAY", "TIME_PAUSETIME"]),
        summary: Option<StatusSummary> = inner("STATUSSUMMARY"),
    }

    /// What the message about gains and losses still has to say (K1 0x006c8490, K2 0x005fd040).
    pub struct StatusSummary {
        is_displaying: bool = field("DISPLAYSPENDING"),
        item_received: bool = field("ITEMRECEIVED"),
        item_lost: bool = field("ITEMLOST"),
        journal: bool = field("JOURNAL"),
        light_shift: u8 = field("LIGHTSHIFT"),
        dark_shift: u8 = field("DARKSHIFT"),
        credits: i32 = field("CREDITS"),
        credits_net: bool = field("CREDITSNET"),
        experience: i32 = field("XP"),
        stealth_experience: i32 = field("STEALTHXP"),
        sound_pending: bool = field("SOUNDPENDING"),
        level_up_sound: bool = field("LEVELUPSOUND"),
        new_quest_sound: bool = field("NEWQUESTSOUND"),
        quest_done_sound: bool = field("COMPLETESOUND"),
        suppressed: i32 = field("SUPPRESSED"),
        /// K2.
        dark_sound: bool = field("DARKALIGNSOUND"),
        light_sound: bool = field("LIGHTALIGNSOUND"),
        influence_gained: i32 = field("INFGAIN"),
        influence_lost: i32 = field("INFLOST"),
        force_points_gained: i32 = field("MAXFPGAIN"),
        force_points_lost: i32 = field("MAXFPLOST"),
    }

    /// `PARTYTABLE.res`: the party and what belongs to the whole of it. K1 reads it at 0x00565d20, K2 at 0x005fbf60.
    pub struct PartyTable {
        /// The companions who are with the player.
        members: Vec<PartyMember> = party_members,
        /// Whom the player steers: a companion, or -1 for the player's own character.
        controlled: i32 = field_or("PT_CONTROLLED_NPC", -1),
        /// The player goes alone, and the others wait.
        solo_mode: bool = field("PT_SOLOMODE"),
        /// All companions by their numbers.
        companions: Vec<Companion> = list("PT_AVAIL_NPCS"),
        gold: u32 = field("PT_GOLD"),
        /// Experience that nobody has yet.
        experience_pool: i32 = field("PT_XP_POOL"),
        /// Seconds. Files of an older version have minutes.
        time_played: u32 = |from: &Struct, _| {
            from.u32("PT_PLAYEDSECONDS").unwrap_or_else(|| from.u32("PT_PLAYEDMINUTES").unwrap_or(0).wrapping_mul(60))
        },
        cheat_used: bool = field("PT_CHEAT_USED"),
        /// How the companions fight, and whether they follow.
        ai_state: i32 = field("PT_AISTATE"),
        follow_state: i32 = field("PT_FOLLOWSTATE"),
        galaxy_map: Option<GalaxyMap> = inner("GlxyMap"),
        /// How many of each pazaak card the player has. K1 writes a byte too many behind them.
        pazaak_cards: Vec<i32> = |from: &Struct, _| {
            from.list("PT_PAZAAKCARDS").iter().map_while(|card| card.i32("PT_PAZAAKCOUNT")).collect()
        },
        /// The cards in the side deck, or -1.
        pazaak_side_deck: Vec<i32> = list_of("PT_PAZSIDELIST", "PT_PAZSIDECARD"),
        /// One bit per explanation that was shown.
        tutorials_shown: Vec<u8> = |from: &Struct, _| from.binary("PT_TUT_WND_SHOWN").unwrap_or_default().to_vec(),
        last_panel: Option<i32> = optional("PT_LAST_GUI_PNL"),
        feedback: Vec<FeedbackMessage> = list("PT_FB_MSG_LIST"),
        dialogue: Vec<DialogueMessage> = list("PT_DLG_MSG_LIST"),
        /// The factors for the prices of each item type.
        cost_multipliers: Vec<f32> = |from: &Struct, _| {
            let factors = from.list("PT_COST_MULT_LIST").iter();
            factors.map(|factor| factor.f32("PT_COST_MULT_VALUE").unwrap_or(1.0)).collect()
        },
        /// How far each quest has come.
        quests: Vec<QuestProgress> = list("JNL_Entries"),
        journal_order: Option<i32> = optional("JNL_SortOrder"),
        k2: PartyK2 = part(),
    }

    /// What only K2 keeps about the party.
    pub struct PartyK2 {
        player_name: String = field("PT_PCNAME"),
        components: u32 = field("PT_ITEM_COMPONENT"),
        chemicals: u32 = field("PT_ITEM_CHEMICAL"),
        /// What is built into the player's swoop bike: rows of `swoopupgrade.2da`.
        swoop_upgrades: [u32; 3] = fields(["PT_SWOOP1", "PT_SWOOP2", "PT_SWOOP3"]),
        /// Droids and beasts that belong to a companion: those who are with the player, and all.
        puppets: Vec<i32> = puppets,
        available_puppets: Vec<Puppet> = list("PT_AVAIL_PUPS"),
        /// The player's influence on each companion, from 0 to 100, or -1 without any.
        influence: Vec<i32> = |from: &Struct, _| {
            from.list("PT_INFLUENCE").iter().map(|npc| npc.i32("PT_NPC_INFLUENCE").unwrap_or(-1)).collect()
        },
        combat_messages: Vec<CombatMessage> = list("PT_COM_MSG_LIST"),
        /// The rules of a duel, and which of them was broken.
        forfeit_conditions: i32 = field("FORFEITCONDS"),
        forfeit_violation: i32 = field("FORFEITVIOL"),
        settings: PartySettings = |from: &Struct, page| {
            let last = from.list("PT_COST_MULT_LIST").last();
            last.map_or_else(|| PartySettings::read(&Struct::default(), page), |last| PartySettings::read(last, page))
        },
    }

    /// What K2 writes into the last factor for prices instead of the file itself (0x005fb1a0).
    pub struct PartySettings {
        map_disabled: bool = flag::<i32>("PT_DISABLEMAP"),
        regeneration_disabled: bool = flag::<i32>("PT_DISABLEREGEN"),
        summary: StatusSummary = part(),
    }

    /// A companion who is with the player.
    pub struct PartyMember {
        /// The number of the companion.
        id: i32 = field_or("PT_MEMBER_ID", -1),
        is_leader: bool = field("PT_IS_LEADER"),
    }

    /// Whether the player has a companion, and may choose them.
    pub struct Companion {
        is_available: bool = field("PT_NPC_AVAIL"),
        is_selectable: bool = field("PT_NPC_SELECT"),
    }

    /// The same for a droid or beast of a companion in K2.
    pub struct Puppet {
        is_available: bool = field("PT_PUP_AVAIL"),
        is_selectable: bool = field("PT_PUP_SELECT"),
    }

    /// The galaxy map.
    pub struct GalaxyMap {
        planet_count: u32 = field("GlxyMapNumPnts"),
        /// One bit per planet that can be chosen.
        planets: u32 = field("GlxyMapPlntMsk"),
        /// Where the Ebon Hawk is, or -1.
        selected: i32 = field_or("GlxyMapSelPnt", -1),
    }

    /// A line of the log.
    pub struct FeedbackMessage {
        message: String = field("PT_FB_MSG_MSG"),
        kind: u32 = field_or("PT_FB_MSG_TYPE", 0x1000_0000),
        color: u8 = field("PT_FB_MSG_COLOR"),
    }

    /// A line of the log of fights in K2.
    pub struct CombatMessage {
        message: String = field("PT_COM_MSG_MSG"),
        kind: u32 = field_or("PT_COM_MSG_TYPE", 0x1000_0000),
        color: u8 = field("PT_COM_MSG_COOR"),
    }

    /// Something that was said.
    pub struct DialogueMessage {
        speaker: String = field("PT_DLG_MSG_SPKR"),
        message: String = field("PT_DLG_MSG_MSG"),
    }

    /// How far a quest has come (K1 0x00563430).
    pub struct QuestProgress {
        /// The tag of the quest.
        quest: String = field("JNL_PlotID"),
        state: i32 = field("JNL_State"),
        /// Day and time of day, in milliseconds.
        date: u32 = field("JNL_Date"),
        time: u32 = field("JNL_Time"),
    }

    /// `AVAILNPC0.utc` and so on: a companion as the player has left them. K1 reads it at 0x005026d0, K2 at 0x00572a70.
    pub struct SavedCompanion {
        creature: Utc = part(),
        state: ObjectState = part(),
        /// The player's experience when the companion joined.
        joining_experience: i32 = field("JoiningXP"),
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = vec3(["XOrientation", "YOrientation", "ZOrientation"]),
    }

    /// `INVENTORY.res`: the items of the party.
    pub struct Inventory {
        items: Vec<HeldItem> = list_of_items("ItemList", "InventoryRes"),
    }
}

/// The file says how many of the list count.
fn party_members(from: &Struct, page: CodePage) -> Vec<PartyMember> {
    let count = from.u8("PT_NUM_MEMBERS").unwrap_or(0);
    from.list("PT_MEMBERS").iter().take(count.into()).map(|member| PartyMember::read(member, page)).collect()
}

fn puppets(from: &Struct, _: CodePage) -> Vec<i32> {
    let count = from.u8("PT_NUM_PUPPETS").unwrap_or(0);
    from.list("PT_PUPPETS").iter().take(count.into()).map(|puppet| puppet.i32("PT_PUPPET_ID").unwrap_or(-1)).collect()
}

/// `GLOBALVARS.res`: the variables that belong to the whole game, by the names in `globalcat.2da`. K1 reads them at
/// 0x0052a280, K2 at 0x00655b00.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalVars {
    /// Yes or no.
    pub booleans: Vec<(String, bool)>,
    /// Numbers from 0 to 255.
    pub numbers: Vec<(String, u8)>,
    /// Places: a position and an orientation.
    pub locations: Vec<(String, [Vec3; 2])>,
    /// Texts.
    pub strings: Vec<(String, String)>,
}

impl GlobalVars {
    /// Reads the variables from the outermost struct of the file. A name without a value has the value nothing.
    pub fn read(from: &Struct, page: CodePage) -> Self {
        let names = |label| list_of::<String>(label, "Name")(from, page).into_iter();
        let booleans = from.binary("ValBoolean").unwrap_or_default();
        let numbers = from.binary("ValNumber").unwrap_or_default();
        let (locations, _) = from.binary("ValLocation").unwrap_or_default().as_chunks::<24>();
        let boolean = |index: usize| booleans.get(index / 8).is_some_and(|byte| byte << (index % 8) & 0x80 != 0);
        let location = |index: usize| {
            let numbers = locations.get(index).map_or([0.0; 6], |bytes| {
                let (numbers, _) = bytes.as_chunks();
                std::array::from_fn(|index| f32::from_le_bytes(numbers[index]))
            });
            let [x, y, z, facing_x, facing_y, facing_z] = numbers;
            [Vec3::new(x, y, z), Vec3::new(facing_x, facing_y, facing_z)]
        };
        let string =
            |index: usize| from.list("ValString").get(index).and_then(|value| String::get(value, "String", page));
        Self {
            booleans: names("CatBoolean").enumerate().map(|(index, name)| (name, boolean(index))).collect(),
            numbers: names("CatNumber")
                .enumerate()
                .map(|(index, name)| (name, numbers.get(index).copied().unwrap_or(0)))
                .collect(),
            locations: names("CatLocation").enumerate().map(|(index, name)| (name, location(index))).collect(),
            strings: names("CatString")
                .enumerate()
                .map(|(index, name)| (name, string(index).unwrap_or_default()))
                .collect(),
        }
    }
}
