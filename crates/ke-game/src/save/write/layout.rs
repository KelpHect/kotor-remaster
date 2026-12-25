//! What the structs in a save of the original look like: which fields they have, in which order, and of which type.
//!
//! The original writes every struct with a function of its own, field by field. The orders here are those of these
//! functions, compared with a hundred saves that K1 wrote. K2 has the same functions with more fields in between.

use ke_formats::Game;
use ke_formats::gff::{Label, LocString, Struct, Value};
use ke_math::Vec3;

/// The type of a field, and the value it has when nobody says anything else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Byte(u8),
    Char(i8),
    Word(u16),
    Short(i16),
    Dword(u32),
    Int(i32),
    Dword64(u64),
    Float(f32),
    /// Text for the program.
    Text,
    /// The name of a resource.
    Name,
    /// Text for the player.
    Words,
    Bytes,
    List,
    Vector,
    /// A rotation, which starts with w.
    Rotation,
    /// A struct with this number.
    Struct(u32),
}

impl Kind {
    pub(super) fn value(self) -> Value {
        match self {
            Self::Byte(value) => Value::U8(value),
            Self::Char(value) => Value::I8(value),
            Self::Word(value) => Value::U16(value),
            Self::Short(value) => Value::I16(value),
            Self::Dword(value) => Value::U32(value),
            Self::Int(value) => Value::I32(value),
            Self::Dword64(value) => Value::U64(value),
            Self::Float(value) => Value::F32(value),
            Self::Text => Value::String(Vec::new()),
            Self::Name => Value::ResRef(Vec::new()),
            Self::Words => Value::LocString(LocString::default()),
            Self::Bytes => Value::Binary(Vec::new()),
            Self::List => Value::List(Vec::new()),
            Self::Vector => Value::Vec3(Vec3::ZERO),
            Self::Rotation => Value::Quat([1.0, 0.0, 0.0, 0.0]),
            Self::Struct(id) => Value::Struct(Struct::new(id)),
        }
    }

    /// A number as this type stores it, cut off as in the original. `None` for a type without whole numbers.
    pub(super) fn number(self, number: i64) -> Option<Value> {
        Some(match self {
            Self::Byte(_) => Value::U8(number as u8),
            Self::Char(_) => Value::I8(number as i8),
            Self::Word(_) => Value::U16(number as u16),
            Self::Short(_) => Value::I16(number as i16),
            Self::Dword(_) => Value::U32(number as u32),
            Self::Int(_) => Value::I32(number as i32),
            Self::Dword64(_) => Value::U64(number as u64),
            _ => return None,
        })
    }
}

/// When a field is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Presence {
    Always,
    /// When there is something to say.
    Maybe,
    /// Always, but only in K2.
    K2,
}

/// A field of a struct.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    label: &'static str,
    pub(super) kind: Kind,
    pub(super) presence: Presence,
}

impl Entry {
    /// The label as files have it, which is cut off after 16 letters.
    pub(super) fn label(&self) -> Label {
        Label::new(self.label)
    }

    pub(super) fn is_in(&self, game: Game) -> bool {
        self.presence != Presence::K2 || game == Game::K2
    }
}

/// Fields that always stand together, in their order.
pub(super) type Layout = &'static [Entry];

/// A field is its label and its type, with its value in a new object where that isn't 0. `maybe` marks one that is only there
/// when it says something, `k2` one that K1 doesn't have.
macro_rules! layouts {
    ($($(#[$doc:meta])* $name:ident { $($($mark:ident)? $label:literal $kind:ident $(= $default:expr)?,)+ })+) => {
        $(
            $(#[$doc])*
            pub(super) const $name: Layout = &[$(Entry {
                label: $label,
                kind: layouts!(@kind $kind $($default)?),
                presence: layouts!(@presence $($mark)?),
            }),+];
        )+
    };
    (@presence) => { Presence::Always };
    (@presence maybe) => { Presence::Maybe };
    (@presence k2) => { Presence::K2 };
    (@kind Text) => { Kind::Text };
    (@kind Name) => { Kind::Name };
    (@kind Words) => { Kind::Words };
    (@kind Bytes) => { Kind::Bytes };
    (@kind List) => { Kind::List };
    (@kind Vector) => { Kind::Vector };
    (@kind Rotation) => { Kind::Rotation };
    (@kind Float) => { Kind::Float(0.0) };
    (@kind $kind:ident) => { Kind::$kind(0) };
    (@kind $kind:ident $default:expr) => { Kind::$kind($default) };
}

/// No object, in the numbers of a save.
const NOBODY: u32 = 0x7f00_0000;

layouts! {
    /// What stands before the creature that is the player (K1 0x004c7870).
    PLAYER {
        "Mod_CommntyName" Text, "Mod_IsPrimaryPlr" Byte = 1, "Mod_FirstName" Words, "Mod_LastName" Words,
        "ObjectId" Dword = NOBODY,
    }

    /// What stands before every object of an area.
    NUMBER { "ObjectId" Dword = NOBODY, }

    /// What stands before the item of a shop (K1 0x005c6cd0).
    FOR_SALE { "ObjectId" Dword = NOBODY, "Infinite" Byte, }

    /// A creature (K1 0x005b1b90, 0x005aec90 and 0x00500610, K2 0x006b3d10, 0x006b4ea0 and 0x00574500). K2 writes three of the
    /// fields twice.
    CREATURE {
        "FirstName" Words, "LastName" Words, "Description" Words, "IsPC" Byte, "Tag" Text, "Conversation" Name,
        "Interruptable" Byte = 1, "Age" Int, "Gender" Byte, "Race" Byte = 6, "Subrace" Text, "SubraceIndex" Byte,
        "StartingPackage" Byte, "Deity" Text, "MClassLevUpIn" Byte, "willbonus" Short, "fortbonus" Short,
        "refbonus" Short, "Gold" Dword, k2 "ItemComponent" Dword, k2 "Chemicals" Dword, "RefSaveThrow" Char,
        "WillSaveThrow" Char, "FortSaveThrow" Char, "ArmorClass" Short = 10, "Str" Byte, "Dex" Byte, "Int" Byte,
        "Wis" Byte, "Con" Byte, "Cha" Byte, "NaturalAC" Byte, "SoundSetFile" Word = 0xffff, "Plot" Byte,
        "Disarmable" Byte = 1, "Min1HP" Byte, "PartyInteract" Byte, "NotReorienting" Byte, k2 "Hologram" Byte,
        k2 "IgnoreCrePath" Byte, k2 "MultiplierSet" Byte = 3, k2 "PCLevelAtSpawn" Byte, k2 "WillNotRender" Byte,
        k2 "Confused" Byte, "BodyBag" Byte, "HitPoints" Short = 1, "CurrentHitPoints" Short = 1,
        "MaxHitPoints" Short = 1, "PregameCurrent" Short = 1, "ForcePoints" Short, "CurrentForce" Short,
        k2 "BonusForcePoints" Int, k2 "AssignedPup" Int = -1, k2 "PlayerCreated" Int, "MaxForcePoints" Short,
        "Experience" Dword, "MovementRate" Byte, maybe "Portrait" Name, maybe "PortraitId" Word, "GoodEvil" Byte = 50,
        k2 "BaseCNPCAlignment" Char = -1, k2 "FuryDamageBonus" Char = -1, k2 "CurrentForm" Dword, "Color_Skin" Byte,
        "Color_Hair" Byte, "Color_Tattoo1" Byte, "Color_Tattoo2" Byte, "Phenotype" Int, "Appearance_Type" Word,
        "Appearance_Head" Byte = 1, "DuplicatingHead" Byte = 255, "UseBackupHead" Byte, "Tail" Byte, "Wings" Byte,
        "FactionID" Word, k2 "BlindSpot" Float = 120.0, "ChallengeRating" Float, "AIState" Int, "ClassList" List,
        maybe "LvlStatList" List, "SkillPoints" Word, "SkillList" List, maybe "FeatList" List,
        maybe "SpecAbilityList" List, "CombatInfo" Struct = 0xcaaa, "DetectMode" Byte = 1, "StealthMode" Byte,
        "CreatureSize" Int = 3, "IsDestroyable" Byte = 1, "IsRaiseable" Byte = 1, "DeadSelectable" Byte = 1,
        "ScriptHeartbeat" Name, "ScriptOnNotice" Name, "ScriptSpellAt" Name, "ScriptAttacked" Name,
        "ScriptDamaged" Name, "ScriptDisturbed" Name, "ScriptEndRound" Name, "ScriptDialogue" Name, "ScriptSpawn" Name,
        "ScriptRested" Name, "ScriptDeath" Name, "ScriptUserDefine" Name, "ScriptOnBlocked" Name,
        "ScriptEndDialogue" Name, "Equip_ItemList" List, "ItemList" List, "PerceptionList" List,
        "CombatRoundData" Struct = 0xcada, "AreaId" Dword = NOBODY, "AmbientAnimState" Byte, "Animation" Int = 10000,
        "CreatnScrptFird" Byte, "PM_IsDisguised" Byte, maybe "PM_Appearance" Word, "Listening" Byte,
        maybe "ExpressionList" List, k2 "ForceAlwaysUpdate" Byte, "XPosition" Float, "YPosition" Float,
        "ZPosition" Float, "XOrientation" Float, "YOrientation" Float, "ZOrientation" Float, "JoiningXP" Int,
        k2 "BonusForcePoints" Int, k2 "AssignedPup" Int = -1, k2 "PlayerCreated" Int, maybe "FollowInfo" Struct,
    }

    /// An item (K1 0x0055ccd0, K2 0x00602dd0).
    ITEM {
        "BaseItem" Int, "Tag" Text, "Identified" Byte = 1, "Description" Words, "DescIdentified" Words,
        "LocalizedName" Words, "StackSize" Word = 1, "Stolen" Byte, "Upgrades" Dword, k2 "UpgradeLevel" Byte,
        k2 "UpgradeSlot0" Int = -1, k2 "UpgradeSlot1" Int = -1, k2 "UpgradeSlot2" Int = -1, k2 "UpgradeSlot3" Int = -1,
        k2 "UpgradeSlot4" Int = -1, k2 "UpgradeSlot5" Int = -1, "Dropable" Byte, "Pickpocketable" Byte,
        "ModelVariation" Byte = 1, maybe "BodyVariation" Byte, maybe "TextureVar" Byte = 1, "Charges" Byte,
        "MaxCharges" Byte, "Cost" Dword, "AddCost" Dword, "Plot" Byte, maybe "ItemList" List, "PropertiesList" List,
        "XPosition" Float, "YPosition" Float, "ZPosition" Float, "XOrientation" Float = 1.0, "YOrientation" Float,
        "ZOrientation" Float, "NonEquippable" Byte, "NewItem" Byte, "DELETING" Byte,
    }

    /// Something an item does (K1 0x00555790, K2 0x00603390).
    PROPERTY {
        "PropertyName" Word, "Subtype" Word, "CostTable" Byte, "CostValue" Word, "Param1" Byte = 255,
        "Param1Value" Byte, "ChanceAppear" Byte = 100, "UsesPerDay" Byte = 255, "Useable" Byte = 1,
        "UpgradeType" Byte = 255, k2 "PropUpgrade" Word = 255,
    }

    /// A door (K1 0x00588ad0, K2 0x0061bfe0).
    DOOR {
        "Appearance" Dword, "GenericType" Byte, "OpenState" Byte, "AutoRemoveKey" Byte, "Bearing" Float, "X" Float,
        "Y" Float, "Z" Float, "Faction" Dword, "Fort" Byte, "Will" Byte, "Ref" Byte, "HP" Short = 1,
        "CurrentHP" Short = 1, "Plot" Byte, k2 "NotBlastable" Byte, "Min1HP" Byte, "KeyName" Text, "KeyRequired" Byte,
        "OpenLockDC" Byte, k2 "OpenLockDiff" Byte, k2 "OpenLockDiffMod" Char, "CloseLockDC" Byte, "SecretDoorDC" Byte,
        "Tag" Text, "Conversation" Name, maybe "Portrait" Name, maybe "PortraitId" Word, "Hardness" Byte,
        "OnClosed" Name, "OnDamaged" Name, "OnDeath" Name, "OnDisarm" Name, "OnHeartbeat" Name, "OnLock" Name,
        "OnMeleeAttacked" Name, "OnOpen" Name, "OnSpellCastAt" Name, "OnTrapTriggered" Name, "OnUnlock" Name,
        "OnUserDefined" Name, "OnClick" Name, "OnFailToOpen" Name, "OnDialog" Name, "TrapType" Byte = 255,
        "TrapDisarmable" Byte = 1, "TrapDetectable" Byte = 1, "DisarmDC" Byte, "TrapDetectDC" Byte,
        k2 "OwnerDemolitionsSkill" Int, "TrapFlag" Byte, "TrapOneShot" Byte = 1, "Locked" Byte, "Lockable" Byte,
        "LinkedToFlags" Byte, "LinkedTo" Text, "LinkedToModule" Name, "LoadScreenID" Word, k2 "UseTweakColor" Byte,
        k2 "TweakColor" Dword, k2 "PCLevelAtSpawn" Byte, "LocName" Words, "Description" Words, "Static" Byte,
        "TransitionDestination" Words,
    }

    /// A placeable (K1 0x00586a70, K2 0x005f18c0).
    PLACEABLE {
        "Tag" Text, "LocName" Words, "AutoRemoveKey" Byte, "Faction" Dword, "Plot" Byte, k2 "NotBlastable" Byte,
        "Min1HP" Byte, "OpenLockDC" Byte, k2 "OpenLockDiff" Byte, k2 "OpenLockDiffMod" Char, "KeyName" Text,
        "TrapDisarmable" Byte, "TrapDetectable" Byte, "DisarmDC" Byte, "TrapDetectDC" Byte, "TrapFlag" Byte,
        "TrapOneShot" Byte, "TrapType" Byte = 255, k2 "OwnerDemolitionsSkill" Int, "Useable" Byte, "Static" Byte,
        "GroundPile" Byte, "Appearance" Dword, k2 "UseTweakColor" Byte, k2 "TweakColor" Dword, "HP" Short,
        "CurrentHP" Short, "Hardness" Byte, "Fort" Byte, "Will" Byte, "Ref" Byte, "Lockable" Byte, "Locked" Byte,
        "HasInventory" Byte, "KeyRequired" Byte, "CloseLockDC" Byte, "Open" Byte, "PartyInteract" Byte,
        maybe "Portrait" Name, maybe "PortraitId" Word, "Conversation" Name, "BodyBag" Byte, "DieWhenEmpty" Byte,
        "LightState" Byte, "Description" Words, "OnClosed" Name, "OnDamaged" Name, "OnDeath" Name, "OnDisarm" Name,
        "OnHeartbeat" Name, "OnInvDisturbed" Name, "OnLock" Name, "OnMeleeAttacked" Name, "OnOpen" Name,
        "OnSpellCastAt" Name, "OnUnlock" Name, "OnUsed" Name, "OnUserDefined" Name, "OnDialog" Name,
        "OnEndDialogue" Name, "OnTrapTriggered" Name, k2 "OnFailToOpen" Name, "Animation" Int = 10000,
        maybe "ItemList" List, "Bearing" Float, "X" Float, "Y" Float, "Z" Float, "IsBodyBag" Byte,
        "IsBodyBagVisible" Byte, "IsCorpse" Byte, k2 "PCLevelAtSpawn" Byte,
    }

    /// A trigger (K1 0x0058e660, K2 0x00621ba0).
    TRIGGER {
        "ScriptHeartbeat" Name, "ScriptOnEnter" Name, "ScriptOnExit" Name, "ScriptUserDefine" Name,
        "OnTrapTriggered" Name, "OnDisarm" Name, "OnClick" Name, "TrapType" Byte = 255, "TrapOneShot" Byte = 1,
        "CreatorId" Dword = NOBODY, "LinkedTo" Text, "LinkedToFlags" Byte, "LinkedToModule" Name,
        "AutoRemoveKey" Byte, "Tag" Text, "LocalizedName" Words, "Faction" Dword, "Cursor" Byte, "KeyName" Text,
        "TrapDisarmable" Byte, "TrapDetectable" Byte, k2 "OwnerDemolitionsSkill" Int, maybe "Portrait" Name,
        maybe "PortraitId" Word, "Type" Int, "HighlightHeight" Float = 0.1, "XPosition" Float, "YPosition" Float,
        "ZPosition" Float, "XOrientation" Float, "YOrientation" Float, "ZOrientation" Float, "Geometry" List,
        "LoadScreenID" Word, "TransitionDestination" Words, "SetByPlayerParty" Byte,
    }

    /// An encounter (K1 0x00591350, K2 0x006272c0).
    ENCOUNTER {
        "Active" Byte = 1, "Reset" Byte, "ResetTime" Int = 60, "Respawns" Int, "SpawnOption" Int, "MaxCreatures" Int = 8,
        "RecCreatures" Int = 2, "PlayerOnly" Byte, "Faction" Dword = 1, "DifficultyIndex" Int = -1, "Difficulty" Int,
        "XPosition" Float, "YPosition" Float, "ZPosition" Float, "LocalizedName" Words, "Tag" Text, "OnEntered" Name,
        "OnExit" Name, "OnHeartbeat" Name, "OnExhausted" Name, "OnUserDefined" Name, maybe "Geometry" List,
        maybe "CreatureList" List, maybe "SpawnPointList" List, "NumberSpawned" Int, "HeartbeatDay" Dword,
        "HeartbeatTime" Dword, "LastSpawnDay" Dword, "LastSpawnTime" Dword, "Started" Byte = 1, "Exhausted" Byte,
        "CurrentSpawns" Int, "SpawnPoolActive" Float, "LastEntered" Dword = NOBODY, "LastLeft" Dword = NOBODY,
        "CustomScriptId" Int, "AreaListMaxSize" Int, "AreaPoints" Float, maybe "AreaListSize" Int, maybe "AreaList" List,
        maybe "SpawnList" List,
    }

    /// A shop (K1 0x005c6cd0, K2 0x0062b5f0).
    STORE {
        "Tag" Text, "LocName" Words, "MarkDown" Int, "MarkUp" Int, "OnOpenStore" Name, "BuySellFlag" Byte = 3,
        "ItemList" List, "XPosition" Float, "YPosition" Float, "ZPosition" Float, "XOrientation" Float,
        "YOrientation" Float = 1.0, "ZOrientation" Float,
    }

    /// A waypoint (K1 0x005c8230, K2 0x00629040).
    WAYPOINT {
        "Tag" Text, "LocalizedName" Words, "XPosition" Float, "YPosition" Float, "ZPosition" Float,
        "XOrientation" Float, "YOrientation" Float, "ZOrientation" Float, "HasMapNote" Byte,
        maybe "MapNoteEnabled" Byte, maybe "MapNote" Words,
    }

    /// A sound (K1 0x005c86d0, K2 0x00629eb0).
    SOUND {
        "Tag" Text, "Active" Byte = 1, "Positional" Byte = 1, "Looping" Byte, "Volume" Byte = 127, "VolumeVrtn" Byte,
        "Times" Byte = 3, "PitchVariation" Float, "Hours" Dword, "GeneratedType" Dword, "Interval" Dword,
        "IntervalVrtn" Dword, "MinDistance" Float = 10.0, "MaxDistance" Float = 20.0, "Continuous" Byte, "Random" Byte,
        "FixedVariance" Float = 1.0, "RandomPosition" Byte, "RandomRangeX" Float, "RandomRangeY" Float,
        "XPosition" Float, "YPosition" Float, "ZPosition" Float, "Sounds" List,
    }

    /// An effect on a piece of ground (K1 0x00594d80, K2 0x0062dec0). A circle has a radius, a rectangle the other two.
    AREA_OF_EFFECT {
        "Tag" Text, "AreaEffectId" Int, "SpellId" Dword = u32::MAX, "Shape" Byte, "MetaMagicType" Byte,
        "SpellSaveDC" Int, "SpellLevel" Int, maybe "Length" Float, maybe "Width" Float, maybe "Radius" Float,
        "CreatorId" Dword = NOBODY, "LinkedToObject" Dword = NOBODY, "LastEntered" Dword = NOBODY,
        "LastLeft" Dword = NOBODY, "Duration" Dword, "DurationType" Byte, "LastHrtbtDay" Dword, "LastHrtbtTime" Dword,
        "OnHeartbeat" Text, "OnUserDefined" Text, "OnObjEnter" Text, "OnObjExit" Text, "PositionX" Float,
        "PositionY" Float, "PositionZ" Float, "OrientationX" Float, "OrientationY" Float = 1.0, "OrientationZ" Float,
    }

    /// What stands behind every object of an area (K1 0x004cec50, K2 0x0053fce0).
    STATE {
        maybe "EffectList" List, "VarTable" List, "SWVarTable" Struct, "ActionList" List, "Commandable" Byte = 1,
    }

    /// The objects of an area (K1 0x0050ba00, K2 0x00529dd0).
    AREA {
        "VarTable" List, "SWVarTable" Struct, "CurrentWeather" Byte = 255, "WeatherStarted" Byte, "TransPending" Byte,
        "TransPendNextID" Byte, "TransPendCurrID" Byte, "Creature List" List, "List" List, "Door List" List,
        "TriggerList" List, "Encounter List" List, "WaypointList" List, "SoundList" List, "Placeable List" List,
        "StoreList" List, "AreaEffectList" List, "AreaProperties" Struct = 100, maybe "AreaMap" Struct = 101,
        "CameraList" List,
    }

    /// The settings of an area that can change (K1 0x005c96e0 and 0x00506090, K2 0x005e9010 and 0x0052b0d0).
    AREA_PROPERTIES {
        "MusicDelay" Int, "MusicDay" Int, "MusicNight" Int, "MusicBattle" Int, "AmbientSndDay" Int,
        "AmbientSndNight" Int, "AmbientSndDayVol" Int, "AmbientSndNitVol" Int, "Unescapable" Byte,
        k2 "DisableTransit" Byte, "RestrictMode" Byte, "StealthXPMax" Dword, "StealthXPCurrent" Dword,
        "StealthXPLoss" Dword, "StealthXPEnabled" Byte, "TransPending" Byte, "TransPendNextID" Byte,
        "TransPendCurrID" Byte, "SunFogColor" Dword,
    }

    /// Which parts of the map the party has seen (K1 0x005061d0).
    AREA_MAP { "AreaMapResX" Int, "AreaMapResY" Int, "AreaMapDataSize" Dword, "AreaMapData" Bytes, }

    /// A camera that dialogues use (K1 0x005062a0).
    CAMERA {
        "CameraID" Int = -1, "Position" Vector, "Orientation" Rotation, "Pitch" Float, "Height" Float,
        "FieldOfView" Float = 55.0, "MicRange" Float,
    }

    /// The module (K1 0x004c7050 and 0x004c7870, K2 0x0055bd10 and 0x0055d080).
    MODULE {
        "Mod_ID" Bytes, "Mod_Creator_ID" Int, "Mod_Version" Dword, "Mod_Name" Words, "Mod_Description" Words,
        "Mod_IsSaveGame" Byte = 1, "Mod_IsNWMFile" Byte, maybe "Mod_NWMResName" Text, "Mod_Hak" Text,
        "Mod_Effect_NxtId" Dword64, "Mod_NextCharId0" Dword = 0x7fff_ffff, "Mod_NextCharId1" Dword = 0x7fff_ffff,
        "Mod_NextObjId0" Dword, "Mod_NextObjId1" Dword, "Mod_Tag" Text, "Mod_Entry_Area" Name, "Mod_Entry_X" Float,
        "Mod_Entry_Y" Float, "Mod_Entry_Z" Float, "Mod_Entry_Dir_X" Float = 1.0, "Mod_Entry_Dir_Y" Float,
        "Mod_MinPerHour" Byte, "Mod_DawnHour" Byte, "Mod_DuskHour" Byte, "Mod_StartYear" Dword,
        "Mod_StartMonth" Byte = 1, "Mod_StartDay" Byte = 1, "Mod_StartHour" Byte, "Mod_Transition" Dword,
        "Mod_StartMinute" Word, "Mod_StartSecond" Word, "Mod_StartMiliSec" Word, "Mod_PauseDay" Dword,
        "Mod_PauseTime" Dword, "Mod_XPScale" Byte = 10, "Creature List" List, "Mod_Expan_List" List,
        "Mod_CutSceneList" List, "Mod_OnHeartbeat" Name, "Mod_OnUsrDefined" Name, "Mod_OnClientEntr" Name,
        "Mod_OnClientLeav" Name, "Mod_OnActvtItem" Name, "Mod_OnAcquirItem" Name, "Mod_OnUnAqreItem" Name,
        "Mod_OnModLoad" Name, "Mod_OnModStart" Name, "Mod_OnPlrDeath" Name, "Mod_OnPlrDying" Name,
        "Mod_OnSpawnBtnDn" Name, "Mod_OnPlrRest" Name, "Mod_OnPlrLvlUp" Name, "Mod_Area_list" List, "Mod_Tokens" List,
        "VarTable" List, "SWVarTable" Struct, "EventQueue" List, "Mod_PlayerList" List,
    }

    /// What belongs to the whole party (K1 0x005648c0 and 0x00563d90, K2 0x005fb1a0 and 0x005f7b80).
    PARTY {
        k2 "PT_PCNAME" Text, "PT_GOLD" Dword, k2 "PT_ITEM_COMPONENT" Dword, k2 "PT_ITEM_CHEMICAL" Dword,
        k2 "PT_SWOOP1" Dword, k2 "PT_SWOOP2" Dword, k2 "PT_SWOOP3" Dword, "PT_XP_POOL" Int, "PT_PLAYEDSECONDS" Dword,
        "PT_CONTROLLED_NPC" Int = -1, "PT_SOLOMODE" Byte, "PT_CHEAT_USED" Byte, "PT_NUM_MEMBERS" Byte,
        "PT_MEMBERS" List, k2 "PT_NUM_PUPPETS" Byte, k2 "PT_PUPPETS" List, k2 "PT_AVAIL_PUPS" List,
        "PT_AVAIL_NPCS" List, k2 "PT_INFLUENCE" List, "PT_AISTATE" Int, "PT_FOLLOWSTATE" Int, "GlxyMap" Struct,
        "PT_PAZAAKCARDS" List, "PT_PAZSIDELIST" List, "PT_TUT_WND_SHOWN" Bytes, "PT_LAST_GUI_PNL" Int,
        "PT_FB_MSG_LIST" List, "PT_DLG_MSG_LIST" List, k2 "PT_COM_MSG_LIST" List, "PT_COST_MULT_LIST" List,
        maybe "JNL_SortOrder" Int, maybe "JNL_Entries" List,
    }

    /// The variables of the campaign (K1 0x005299b0, K2 0x00655010).
    GLOBALS {
        "CatBoolean" List, "CatNumber" List, "CatLocation" List, "CatString" List, "ValBoolean" Bytes,
        "ValNumber" Bytes, "ValLocation" Bytes, "ValString" List,
    }

    /// What the list of saves shows (K1 0x004b3110 and 0x004b8300, K2 0x00534600 and 0x0053af20). An automatic save has no
    /// name, but the picture of a loading screen and what it takes to arrive in the next module.
    INFORMATION {
        "AREANAME" Text, "LASTMODULE" Text, "TIMEPLAYED" Dword, "CHEATUSED" Byte, maybe "SAVEGAMENAME" Text,
        maybe "PCAUTOSAVE" Byte = 1, maybe "SCREENSHOT" Text, k2 "TIMESTAMP" Dword64, k2 "PCNAME" Text,
        k2 "SAVENUMBER" Dword, "GAMEPLAYHINT" Byte, maybe "STORYHINT" Byte, k2 "STORYHINT0" Byte, k2 "STORYHINT1" Byte,
        k2 "STORYHINT2" Byte, k2 "STORYHINT3" Byte, k2 "STORYHINT4" Byte, k2 "STORYHINT5" Byte, k2 "STORYHINT6" Byte,
        k2 "STORYHINT7" Byte, k2 "STORYHINT8" Byte, k2 "STORYHINT9" Byte, maybe "LIVE1" Text, maybe "LIVE2" Text,
        maybe "LIVE3" Text, maybe "LIVE4" Text, maybe "LIVE5" Text, maybe "LIVE6" Text, maybe "LIVECONTENT" Byte,
        maybe "AUTOSAVEPARAMS" Struct, maybe "PORTRAIT0" Name, maybe "PORTRAIT1" Name, maybe "PORTRAIT2" Name,
    }
}
