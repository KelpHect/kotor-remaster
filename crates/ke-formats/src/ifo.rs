//! Modules (IFO): where one starts, when, and its scripts. In a saved game also the player and the clock.
//!
//! K1 reads them at 0x004c9050, K2 at 0x005582f0.

use ke_math::{Vec2, Vec3};

use crate::ResRef;
use crate::gff::{LocString, Struct};
use crate::objects::{NO_OBJECT, Utc};
use crate::state::{Event, ObjectState, events};
use crate::variables::Variables;
use crate::view::{field, field_or, fields, list, numbered, part, vec3, view};

view! {
    /// A module.
    pub struct Ifo {
        tag: String = field("Mod_Tag"),
        name: LocString = field("Mod_Name"),
        description: LocString = field("Mod_Description"),
        /// The movie that is shown first.
        start_movie: ResRef = field("Mod_StartMovie"),
        /// Its areas. The games have one per module.
        areas: Vec<ModuleArea> = list("Mod_Area_list"),
        entry_area: ResRef = field("Mod_Entry_Area"),
        entry_position: Vec3 = vec3(["Mod_Entry_X", "Mod_Entry_Y", "Mod_Entry_Z"]),
        /// The direction the player looks in.
        entry_direction: Vec2 = |from: &Struct, _| match from.f32("Mod_Entry_Dir_Y") {
            Some(y) => Vec2::new(from.f32("Mod_Entry_Dir_X").unwrap_or(0.0), y),
            None => Vec2::X,
        },
        /// How many minutes an hour of the game takes.
        minutes_per_hour: u8 = field("Mod_MinPerHour"),
        dawn_hour: u8 = field("Mod_DawnHour"),
        dusk_hour: u8 = field("Mod_DuskHour"),
        start: ModuleTime = part(),
        scripts: ModuleScripts = part(),
        /// Whether it is from a saved game. Then the fields below count.
        is_save: bool = field("Mod_IsSaveGame"),
        players: Vec<Player> = list("Mod_PlayerList"),
        /// Texts that scripts have set for `<CUSTOM0>` and so on.
        tokens: Vec<Token> = list("Mod_Tokens"),
        /// Creatures that are in no area.
        limbo: Vec<LimboCreature> = numbered("Creature List", 4),
        /// What is due, the next first.
        events: Vec<Event> = events,
        /// The day and the time of day, in milliseconds, at which the game was paused.
        pause: [u32; 2] = fields(["Mod_PauseDay", "Mod_PauseTime"]),
        transition: u32 = field("Mod_Transition"),
        /// The next numbers of characters, objects and effects.
        next_characters: [u32; 2] = fields(["Mod_NextCharId0", "Mod_NextCharId1"]),
        next_objects: [u32; 2] = fields(["Mod_NextObjId0", "Mod_NextObjId1"]),
        next_effect: u64 = field("Mod_Effect_NxtId"),
        variables: Variables = part(),
    }

    /// An area of a module.
    pub struct ModuleArea {
        name: ResRef = field("Area_Name"),
        object: u32 = field_or("ObjectId", NO_OBJECT),
    }

    /// The date and time in the game.
    pub struct ModuleTime {
        year: u32 = field_or("Mod_StartYear", 1340),
        month: u8 = field_or("Mod_StartMonth", 6),
        day: u8 = field_or("Mod_StartDay", 1),
        hour: u8 = field_or("Mod_StartHour", 23),
        minute: u16 = field("Mod_StartMinute"),
        second: u16 = field("Mod_StartSecond"),
        millisecond: u16 = field("Mod_StartMiliSec"),
    }

    /// The scripts of a module.
    pub struct ModuleScripts {
        on_heartbeat: ResRef = field("Mod_OnHeartbeat"),
        on_user_defined: ResRef = field("Mod_OnUsrDefined"),
        on_client_enter: ResRef = field("Mod_OnClientEntr"),
        on_client_leave: ResRef = field("Mod_OnClientLeav"),
        on_activate_item: ResRef = field("Mod_OnActvtItem"),
        on_acquire_item: ResRef = field("Mod_OnAcquirItem"),
        on_lose_item: ResRef = field("Mod_OnUnAqreItem"),
        on_equip_item: ResRef = field("Mod_OnEquipItem"),
        on_load: ResRef = field("Mod_OnModLoad"),
        on_start: ResRef = field("Mod_OnModStart"),
        on_player_death: ResRef = field("Mod_OnPlrDeath"),
        on_player_dying: ResRef = field("Mod_OnPlrDying"),
        on_player_respawn: ResRef = field("Mod_OnSpawnBtnDn"),
        on_player_rest: ResRef = field("Mod_OnPlrRest"),
        on_player_level_up: ResRef = field("Mod_OnPlrLvlUp"),
    }

    /// The player's character in a saved module (K1 0x00561e30).
    pub struct Player {
        object: u32 = field_or("ObjectId", NO_OBJECT),
        community_name: String = field("Mod_CommntyName"),
        first_name: LocString = field("Mod_FirstName"),
        last_name: LocString = field("Mod_LastName"),
        is_primary: bool = field("Mod_IsPrimaryPlr"),
        creature: Utc = part(),
        state: ObjectState = part(),
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = vec3(["XOrientation", "YOrientation", "ZOrientation"]),
    }

    /// A text that a script has set.
    pub struct Token {
        number: u32 = field("Mod_TokensNumber"),
        value: String = field("Mod_TokensValue"),
    }

    /// A creature that is in no area.
    pub struct LimboCreature {
        object: u32 = field_or("ObjectId", NO_OBJECT),
        creature: Utc = part(),
        state: ObjectState = part(),
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = vec3(["XOrientation", "YOrientation", "ZOrientation"]),
    }
}
