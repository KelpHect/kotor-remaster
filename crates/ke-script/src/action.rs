use std::fmt;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;

use crate::Kind;

/// The value of an argument that a script leaves out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Constant {
    /// A whole number.
    Int(i32),
    /// A decimal number.
    Float(f32),
    /// A string.
    String(&'static str),
    /// An object: [`ObjectId::SELF`] or [`ObjectId::INVALID`].
    Object(ObjectId),
    /// Three decimal numbers.
    Vector(Vec3),
}

/// An argument of an action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    /// Its type.
    pub kind: Kind,
    /// Its value when a script leaves it out. An argument without one is always taken from the stack.
    pub default: Option<Constant>,
}

/// What an action takes and gives in one of the games.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signature {
    /// The action.
    pub action: Action,
    /// Its arguments.
    pub parameters: &'static [Parameter],
    /// The type of its result, if it has one.
    pub result: Option<Kind>,
}

/// The actions of a game. The place in the list is the number that compiled scripts use.
///
/// The names, types and fixed values are those that each game's `nwscript.nss` declares. They were compared with the
/// handlers in both executables, whose tables are filled at K1 0x0054c960 and K2 0x00665f50. A few handlers don't do
/// what is declared, and then the list says what they do. Of the arguments with a fixed value, many handlers take all
/// even when a script passes fewer. That makes no difference to any script of the games.
pub fn signatures(game: Game) -> &'static [Signature] {
    match game {
        Game::K1 => &K1,
        Game::K2 => &K2,
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}

const SELF: ObjectId = ObjectId::SELF;
const NONE: ObjectId = ObjectId::INVALID;
const ZERO: Vec3 = Vec3::ZERO;

/// Puts the actions in the order of their numbers. Doesn't compile when a number is missing or given twice.
const fn table<const N: usize>(parts: &[&[(usize, Signature)]]) -> [Signature; N] {
    let mut table = [parts[0][0].1; N];
    let mut filled = [false; N];
    let mut part = 0;
    while part < parts.len() {
        let mut entry = 0;
        while entry < parts[part].len() {
            let (number, signature) = parts[part][entry];
            assert!(!filled[number], "two actions have the same number");
            table[number] = signature;
            filled[number] = true;
            entry += 1;
        }
        part += 1;
    }
    let mut number = 0;
    while number < N {
        assert!(filled[number], "a number has no action");
        number += 1;
    }
    table
}

macro_rules! signature {
    ($name:ident [$($kind:ident $($default:expr)?),*] [$($more:ident $value:expr),*] $($result:ident)?) => {
        Signature {
            action: Action::$name,
            parameters: &[
                $(Parameter { kind: Kind::$kind, default: signature!(@default $kind $($default)?) },)*
                $(Parameter { kind: Kind::$more, default: signature!(@default $more $value) },)*
            ],
            result: signature!(@result $($result)?),
        }
    };
    (@default $kind:ident) => { None };
    (@default $kind:ident $default:expr) => { Some(Constant::$kind($default)) };
    (@result) => { None };
    (@result $result:ident) => { Some(Kind::$result) };
}

/// Each line describes an action: `number name(arguments) -> result`. In `both`, arguments after a semicolon exist only
/// in K2. In `moved`, the first number is K1's and the second K2's.
macro_rules! actions {
    (
        both { $(
            $both:literal $both_name:ident(
                $($both_kind:ident $(= $both_default:expr)?),* $(; $($more:ident = $more_default:expr),+)?
            ) $(-> $both_result:ident)?;
        )+ }
        moved { $(
            $old:literal $new:literal $moved_name:ident($($moved_kind:ident $(= $moved_default:expr)?),*)
            $(-> $moved_result:ident)?;
        )+ }
        k1 { $(
            $k1:literal $k1_name:ident($($k1_kind:ident $(= $k1_default:expr)?),*) $(-> $k1_result:ident)?;
        )+ }
        k2 { $(
            $k2:literal $k2_name:ident($($k2_kind:ident $(= $k2_default:expr)?),*) $(-> $k2_result:ident)?;
        )+ }
    ) => {
        /// What a script can ask of the game, by the name it has in the source of scripts.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        #[expect(missing_docs, non_camel_case_types, reason = "these are the names that scripts use")]
        pub enum Action {
            $($both_name,)+
            $($moved_name,)+
            $($k1_name,)+
            $($k2_name,)+
        }

        impl Action {
            /// The name in the source of scripts.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$both_name => stringify!($both_name),)+
                    $(Self::$moved_name => stringify!($moved_name),)+
                    $(Self::$k1_name => stringify!($k1_name),)+
                    $(Self::$k2_name => stringify!($k2_name),)+
                }
            }
        }

        static K1: [Signature; 772] = table(&[
            &[$(($both, signature!($both_name [$($both_kind $($both_default)?),*] [] $($both_result)?)),)+],
            &[$(($old, signature!($moved_name [$($moved_kind $($moved_default)?),*] [] $($moved_result)?)),)+],
            &[$(($k1, signature!($k1_name [$($k1_kind $($k1_default)?),*] [] $($k1_result)?)),)+],
        ]);

        static K2: [Signature; 877] = table(&[
            &[$(($both, signature!(
                $both_name [$($both_kind $($both_default)?),*] [$($($more $more_default),+)?] $($both_result)?
            )),)+],
            &[$(($new, signature!($moved_name [$($moved_kind $($moved_default)?),*] [] $($moved_result)?)),)+],
            &[$(($k2, signature!($k2_name [$($k2_kind $($k2_default)?),*] [] $($k2_result)?)),)+],
        ]);
    };
}

actions! {
    both {
        0 Random(Int) -> Int;
        1 PrintString(String);
        2 PrintFloat(Float, Int = 18, Int = 9);
        3 FloatToString(Float, Int = 18, Int = 9) -> String;
        4 PrintInteger(Int);
        5 PrintObject(Object);
        6 AssignCommand(Object, Command);
        7 DelayCommand(Float, Command);
        8 ExecuteScript(String, Object, Int = -1);
        9 ClearAllActions();
        10 SetFacing(Float);
        11 SwitchPlayerCharacter(Int) -> Int;
        12 SetTime(Int, Int, Int, Int);
        13 SetPartyLeader(Int) -> Int;
        14 SetAreaUnescapable(Int);
        15 GetAreaUnescapable() -> Int;
        16 GetTimeHour() -> Int;
        17 GetTimeMinute() -> Int;
        18 GetTimeSecond() -> Int;
        19 GetTimeMillisecond() -> Int;
        20 ActionRandomWalk();
        21 ActionMoveToLocation(Location, Int = 0);
        22 ActionMoveToObject(Object, Int = 0, Float = 1.0);
        23 ActionMoveAwayFromObject(Object, Int = 0, Float = 40.0);
        24 GetArea(Object) -> Object;
        25 GetEnteringObject() -> Object;
        26 GetExitingObject() -> Object;
        27 GetPosition(Object) -> Vector;
        28 GetFacing(Object) -> Float;
        29 GetItemPossessor(Object) -> Object;
        30 GetItemPossessedBy(Object, String) -> Object;
        31 CreateItemOnObject(String, Object = SELF, Int = 1; Int = 0) -> Object;
        32 ActionEquipItem(Object, Int, Int = 0);
        33 ActionUnequipItem(Object, Int = 0);
        34 ActionPickUpItem(Object);
        35 ActionPutDownItem(Object);
        36 GetLastAttacker(Object = SELF) -> Object;
        37 ActionAttack(Object, Int = 0);
        38 GetNearestCreature(Int, Int, Object = SELF, Int = 1, Int = -1, Int = -1, Int = -1, Int = -1) -> Object;
        39 ActionSpeakString(String, Int = 0);
        40 ActionPlayAnimation(Int, Float = 1.0, Float = 0.0);
        41 GetDistanceToObject(Object) -> Float;
        42 GetIsObjectValid(Object) -> Int;
        43 ActionOpenDoor(Object);
        44 ActionCloseDoor(Object);
        45 SetCameraFacing(Float);
        46 PlaySound(String);
        47 GetSpellTargetObject() -> Object;
        48 ActionCastSpellAtObject(Int, Object, Int = 0, Int = 0, Int = 0, Int = 0, Int = 0);
        49 GetCurrentHitPoints(Object = SELF) -> Int;
        50 GetMaxHitPoints(Object = SELF) -> Int;
        51 EffectAssuredHit() -> Effect;
        52 GetLastItemEquipped() -> Object;
        53 GetSubScreenID() -> Int;
        54 CancelCombat(Object);
        55 GetCurrentForcePoints(Object = SELF) -> Int;
        56 GetMaxForcePoints(Object = SELF) -> Int;
        57 PauseGame(Int);
        58 SetPlayerRestrictMode(Int);
        59 GetStringLength(String) -> Int;
        60 GetStringUpperCase(String) -> String;
        61 GetStringLowerCase(String) -> String;
        62 GetStringRight(String, Int) -> String;
        63 GetStringLeft(String, Int) -> String;
        64 InsertString(String, String, Int) -> String;
        65 GetSubString(String, Int, Int) -> String;
        66 FindSubString(String, String) -> Int;
        67 fabs(Float) -> Float;
        68 cos(Float) -> Float;
        69 sin(Float) -> Float;
        70 tan(Float) -> Float;
        71 acos(Float) -> Float;
        72 asin(Float) -> Float;
        73 atan(Float) -> Float;
        74 log(Float) -> Float;
        75 pow(Float, Float) -> Float;
        76 sqrt(Float) -> Float;
        77 abs(Int) -> Int;
        78 EffectHeal(Int) -> Effect;
        79 EffectDamage(Int, Int = 8, Int = 0) -> Effect;
        80 EffectAbilityIncrease(Int, Int) -> Effect;
        81 EffectDamageResistance(Int, Int, Int = 0) -> Effect;
        82 EffectResurrection(; Int = 0) -> Effect;
        83 GetPlayerRestrictMode(Object = SELF) -> Int;
        84 GetCasterLevel(Object) -> Int;
        85 GetFirstEffect(Object) -> Effect;
        86 GetNextEffect(Object) -> Effect;
        87 RemoveEffect(Object, Effect);
        88 GetIsEffectValid(Effect) -> Int;
        89 GetEffectDurationType(Effect) -> Int;
        90 GetEffectSubType(Effect) -> Int;
        91 GetEffectCreator(Effect) -> Object;
        92 IntToString(Int) -> String;
        93 GetFirstObjectInArea(Object = NONE, Int = 1) -> Object;
        94 GetNextObjectInArea(Object = NONE, Int = 1) -> Object;
        95 d2(Int = 1) -> Int;
        96 d3(Int = 1) -> Int;
        97 d4(Int = 1) -> Int;
        98 d6(Int = 1) -> Int;
        99 d8(Int = 1) -> Int;
        100 d10(Int = 1) -> Int;
        101 d12(Int = 1) -> Int;
        102 d20(Int = 1) -> Int;
        103 d100(Int = 1) -> Int;
        104 VectorMagnitude(Vector) -> Float;
        105 GetMetaMagicFeat() -> Int;
        106 GetObjectType(Object) -> Int;
        107 GetRacialType(Object) -> Int;
        108 FortitudeSave(Object, Int, Int = 0, Object = SELF) -> Int;
        109 ReflexSave(Object, Int, Int = 0, Object = SELF) -> Int;
        110 WillSave(Object, Int, Int = 0, Object = SELF) -> Int;
        111 GetSpellSaveDC() -> Int;
        112 MagicalEffect(Effect) -> Effect;
        113 SupernaturalEffect(Effect) -> Effect;
        114 ExtraordinaryEffect(Effect) -> Effect;
        115 EffectACIncrease(Int, Int = 0, Int = 8199) -> Effect;
        116 GetAC(Object, Int = 0) -> Int;
        117 EffectSavingThrowIncrease(Int, Int, Int = 0) -> Effect;
        118 EffectAttackIncrease(Int, Int = 0) -> Effect;
        119 EffectDamageReduction(Int, Int, Int = 0) -> Effect;
        120 EffectDamageIncrease(Int, Int = 8) -> Effect;
        121 RoundsToSeconds(Int) -> Float;
        122 HoursToSeconds(Int) -> Float;
        123 TurnsToSeconds(Int) -> Float;
        124 SoundObjectSetFixedVariance(Object, Float);
        125 GetGoodEvilValue(Object) -> Int;
        126 GetPartyMemberCount() -> Int;
        127 GetAlignmentGoodEvil(Object) -> Int;
        128 GetFirstObjectInShape(Int, Float, Location, Int = 0, Int = 1, Vector = ZERO) -> Object;
        129 GetNextObjectInShape(Int, Float, Location, Int = 0, Int = 1, Vector = ZERO) -> Object;
        130 EffectEntangle() -> Effect;
        131 SignalEvent(Object, Event);
        132 EventUserDefined(Int) -> Event;
        133 EffectDeath(Int = 0, Int = 1; Int = 0) -> Effect;
        134 EffectKnockdown() -> Effect;
        135 ActionGiveItem(Object, Object);
        136 ActionTakeItem(Object, Object);
        137 VectorNormalize(Vector) -> Vector;
        138 GetItemStackSize(Object) -> Int;
        139 GetAbilityScore(Object, Int) -> Int;
        140 GetIsDead(Object) -> Int;
        141 PrintVector(Vector, Int);
        142 Vector(Float = 0.0, Float = 0.0, Float = 0.0) -> Vector;
        143 SetFacingPoint(Vector);
        144 AngleToVector(Float) -> Vector;
        145 VectorToAngle(Vector) -> Float;
        146 TouchAttackMelee(Object, Int = 1) -> Int;
        147 TouchAttackRanged(Object, Int = 1) -> Int;
        148 EffectParalyze() -> Effect;
        149 EffectSpellImmunity(Int = -1) -> Effect;
        150 SetItemStackSize(Object, Int);
        151 GetDistanceBetween(Object, Object) -> Float;
        152 SetReturnStrref(Int, Int = 0, Int = 0);
        153 EffectForceJump(Object, Int = 0) -> Effect;
        154 EffectSleep() -> Effect;
        155 GetItemInSlot(Int, Object = SELF) -> Object;
        156 EffectTemporaryForcePoints(Int) -> Effect;
        157 EffectConfused() -> Effect;
        158 EffectFrightened() -> Effect;
        159 EffectChoke() -> Effect;
        160 SetGlobalString(String, String);
        161 EffectStunned() -> Effect;
        162 SetCommandable(Int, Object = SELF);
        163 GetCommandable(Object = SELF) -> Int;
        164 EffectRegenerate(Int, Float) -> Effect;
        165 EffectMovementSpeedIncrease(Int) -> Effect;
        166 GetHitDice(Object) -> Int;
        167 ActionForceFollowObject(Object, Float = 0.0);
        168 GetTag(Object) -> String;
        169 ResistForce(Object, Object) -> Int;
        170 GetEffectType(Effect) -> Int;
        171 EffectAreaOfEffect(Int, String = "", String = "", String = "") -> Effect;
        172 GetFactionEqual(Object, Object = SELF) -> Int;
        173 ChangeFaction(Object, Object);
        174 GetIsListening(Object) -> Int;
        175 SetListening(Object, Int);
        176 SetListenPattern(Object, String, Int = 0);
        177 TestStringAgainstPattern(String, String) -> Int;
        178 GetMatchedSubstring(Int) -> String;
        179 GetMatchedSubstringsCount() -> Int;
        180 EffectVisualEffect(Int, Int = 0) -> Effect;
        181 GetFactionWeakestMember(Object = SELF, Int = 1) -> Object;
        182 GetFactionStrongestMember(Object = SELF, Int = 1) -> Object;
        183 GetFactionMostDamagedMember(Object = SELF, Int = 1) -> Object;
        184 GetFactionLeastDamagedMember(Object = SELF, Int = 1) -> Object;
        185 GetFactionGold(Object) -> Int;
        186 GetFactionAverageReputation(Object, Object) -> Int;
        187 GetFactionAverageGoodEvilAlignment(Object) -> Int;
        188 SoundObjectGetFixedVariance(Object) -> Float;
        189 GetFactionAverageLevel(Object) -> Int;
        190 GetFactionAverageXP(Object) -> Int;
        191 GetFactionMostFrequentClass(Object) -> Int;
        192 GetFactionWorstAC(Object = SELF, Int = 1) -> Object;
        193 GetFactionBestAC(Object = SELF, Int = 1) -> Object;
        194 GetGlobalString(String) -> String;
        195 GetListenPatternNumber() -> Int;
        196 ActionJumpToObject(Object, Int = 1);
        197 GetWaypointByTag(String) -> Object;
        198 GetTransitionTarget(Object) -> Object;
        199 EffectLinkEffects(Effect, Effect) -> Effect;
        200 GetObjectByTag(String, Int = 0) -> Object;
        201 AdjustAlignment(Object, Int, Int; Int = 0);
        202 ActionWait(Float);
        203 SetAreaTransitionBMP(Int, String = "");
        204 ActionStartConversation(
            Object, String = "", Int = 0, Int = 0, Int = 0, String = "", String = "", String = "", String = "",
            String = "", String = "", Int = 0; Int = -1, Int = -1, Int = 0
        );
        205 ActionPauseConversation();
        206 ActionResumeConversation();
        207 EffectBeam(Int, Object, Int, Int = 0) -> Effect;
        208 GetReputation(Object, Object) -> Int;
        209 AdjustReputation(Object, Object, Int);
        210 GetModuleFileName() -> String;
        211 GetGoingToBeAttackedBy(Object) -> Object;
        212 EffectForceResistanceIncrease(Int) -> Effect;
        213 GetLocation(Object) -> Location;
        214 ActionJumpToLocation(Location);
        215 Location(Vector, Float) -> Location;
        216 ApplyEffectAtLocation(Int, Effect, Location, Float = 0.0);
        217 GetIsPC(Object) -> Int;
        218 FeetToMeters(Float) -> Float;
        219 YardsToMeters(Float) -> Float;
        220 ApplyEffectToObject(Int, Effect, Object, Float = 0.0);
        221 SpeakString(String, Int = 0);
        222 GetSpellTargetLocation() -> Location;
        223 GetPositionFromLocation(Location) -> Vector;
        224 EffectBodyFuel() -> Effect;
        225 GetFacingFromLocation(Location) -> Float;
        226 GetNearestCreatureToLocation(
            Int, Int, Location, Int = 1, Int = -1, Int = -1, Int = -1, Int = -1
        ) -> Object;
        227 GetNearestObject(Int = 32767, Object = SELF, Int = 1) -> Object;
        228 GetNearestObjectToLocation(Int, Location, Int = 1) -> Object;
        229 GetNearestObjectByTag(String, Object = SELF, Int = 1) -> Object;
        230 IntToFloat(Int) -> Float;
        231 FloatToInt(Float) -> Int;
        232 StringToInt(String) -> Int;
        233 StringToFloat(String) -> Float;
        // Declared with one more `Int = 0`, which stays on the stack (K1 0x0052ee50).
        234 ActionCastSpellAtLocation(Int, Location, Int = 0, Int = 0, Int = 0);
        235 GetIsEnemy(Object, Object = SELF) -> Int;
        236 GetIsFriend(Object, Object = SELF) -> Int;
        237 GetIsNeutral(Object, Object = SELF) -> Int;
        238 GetPCSpeaker() -> Object;
        239 GetStringByStrRef(Int) -> String;
        240 ActionSpeakStringByStrRef(Int, Int = 0);
        241 DestroyObject(Object, Float = 0.0, Int = 0, Float = 0.0; Int = 0);
        242 GetModule() -> Object;
        243 CreateObject(Int, String, Location, Int = 0) -> Object;
        244 EventSpellCastAt(Object, Int, Int = 1) -> Event;
        245 GetLastSpellCaster() -> Object;
        246 GetLastSpell() -> Int;
        247 GetUserDefinedEventNumber() -> Int;
        248 GetSpellId() -> Int;
        249 RandomName() -> String;
        250 EffectPoison(Int) -> Effect;
        251 GetLoadFromSaveGame() -> Int;
        252 EffectAssuredDeflection(Int = 0) -> Effect;
        253 GetName(Object) -> String;
        254 GetLastSpeaker() -> Object;
        255 BeginConversation(String = "", Object = NONE) -> Int;
        256 GetLastPerceived() -> Object;
        257 GetLastPerceptionHeard() -> Int;
        258 GetLastPerceptionInaudible() -> Int;
        259 GetLastPerceptionSeen() -> Int;
        260 GetLastClosedBy() -> Object;
        261 GetLastPerceptionVanished() -> Int;
        262 GetFirstInPersistentObject(Object = SELF, Int = 1, Int = 0) -> Object;
        263 GetNextInPersistentObject(Object = SELF, Int = 1, Int = 0) -> Object;
        264 GetAreaOfEffectCreator(Object = SELF) -> Object;
        265 ShowLevelUpGUI() -> Int;
        266 SetItemNonEquippable(Object, Int);
        267 GetButtonMashCheck() -> Int;
        268 SetButtonMashCheck(Int);
        269 EffectForcePushTargeted(Location, Int = 0) -> Effect;
        270 EffectHaste() -> Effect;
        271 GiveItem(Object, Object);
        272 ObjectToString(Object) -> String;
        273 EffectImmunity(Int) -> Effect;
        274 GetIsImmune(Object, Int, Object = NONE) -> Int;
        275 EffectDamageImmunityIncrease(Int, Int) -> Effect;
        276 GetEncounterActive(Object = SELF) -> Int;
        277 SetEncounterActive(Int, Object = SELF);
        278 GetEncounterSpawnsMax(Object = SELF) -> Int;
        279 SetEncounterSpawnsMax(Int, Object = SELF);
        280 GetEncounterSpawnsCurrent(Object = SELF) -> Int;
        281 SetEncounterSpawnsCurrent(Int, Object = SELF);
        282 GetModuleItemAcquired() -> Object;
        283 GetModuleItemAcquiredFrom() -> Object;
        284 SetCustomToken(Int, String);
        285 GetHasFeat(Int, Object = SELF) -> Int;
        286 GetHasSkill(Int, Object = SELF) -> Int;
        287 ActionUseFeat(Int, Object);
        288 ActionUseSkill(Int, Object, Int = 0, Object = NONE);
        289 GetObjectSeen(Object, Object = SELF) -> Int;
        290 GetObjectHeard(Object, Object = SELF) -> Int;
        291 GetLastPlayerDied() -> Object;
        292 GetModuleItemLost() -> Object;
        293 GetModuleItemLostBy() -> Object;
        294 ActionDoCommand(Command);
        295 EventConversation() -> Event;
        296 SetEncounterDifficulty(Int, Object = SELF);
        297 GetEncounterDifficulty(Object = SELF) -> Int;
        298 GetDistanceBetweenLocations(Location, Location) -> Float;
        299 GetReflexAdjustedDamage(Int, Object, Int, Int = 0, Object = SELF) -> Int;
        300 PlayAnimation(Int, Float = 1.0, Float = 0.0);
        301 TalentSpell(Int) -> Talent;
        302 TalentFeat(Int) -> Talent;
        303 TalentSkill(Int) -> Talent;
        304 GetHasSpellEffect(Int, Object = SELF) -> Int;
        305 GetEffectSpellId(Effect) -> Int;
        306 GetCreatureHasTalent(Talent, Object = SELF) -> Int;
        307 GetCreatureTalentRandom(Int, Object = SELF, Int = 0) -> Talent;
        308 GetCreatureTalentBest(Int, Int, Object = SELF, Int = 0, Int = -1, Int = -1) -> Talent;
        309 ActionUseTalentOnObject(Talent, Object);
        310 ActionUseTalentAtLocation(Talent, Location);
        311 GetGoldPieceValue(Object) -> Int;
        312 GetIsPlayableRacialType(Object) -> Int;
        313 JumpToLocation(Location);
        314 EffectTemporaryHitpoints(Int) -> Effect;
        315 GetSkillRank(Int, Object = SELF) -> Int;
        316 GetAttackTarget(Object = SELF) -> Object;
        317 GetLastAttackType(Object = SELF) -> Int;
        318 GetLastAttackMode(Object = SELF) -> Int;
        319 GetDistanceBetween2D(Object, Object) -> Float;
        320 GetIsInCombat(Object = SELF; Int = 0) -> Int;
        // Declared as `(Object = SELF) -> Int`, but the handler, also that of 327 and 403, is empty (K1 0x00409eb0).
        321 GetLastAssociateCommand();
        322 GiveGoldToCreature(Object, Int);
        323 SetIsDestroyable(Int, Int = 1, Int = 0);
        324 SetLocked(Object, Int);
        325 GetLocked(Object) -> Int;
        326 GetClickingObject() -> Object;
        // Declared with an `Object = SELF`.
        327 SetAssociateListenPatterns();
        328 GetLastWeaponUsed(Object) -> Object;
        329 ActionInteractObject(Object);
        330 GetLastUsedBy() -> Object;
        331 GetAbilityModifier(Int, Object = SELF) -> Int;
        332 GetIdentified(Object) -> Int;
        333 SetIdentified(Object, Int);
        334 GetDistanceBetweenLocations2D(Location, Location) -> Float;
        335 GetDistanceToObject2D(Object) -> Float;
        336 GetBlockingDoor() -> Object;
        337 GetIsDoorActionPossible(Object, Int) -> Int;
        338 DoDoorAction(Object, Int);
        339 GetFirstItemInInventory(Object = SELF) -> Object;
        340 GetNextItemInInventory(Object = SELF) -> Object;
        341 GetClassByPosition(Int, Object = SELF) -> Int;
        342 GetLevelByPosition(Int, Object = SELF) -> Int;
        343 GetLevelByClass(Int, Object = SELF) -> Int;
        344 GetDamageDealtByType(Int) -> Int;
        345 GetTotalDamageDealt() -> Int;
        346 GetLastDamager() -> Object;
        347 GetLastDisarmed() -> Object;
        348 GetLastDisturbed() -> Object;
        349 GetLastLocked() -> Object;
        350 GetLastUnlocked() -> Object;
        351 EffectSkillIncrease(Int, Int) -> Effect;
        352 GetInventoryDisturbType() -> Int;
        353 GetInventoryDisturbItem() -> Object;
        354 ShowUpgradeScreen(Object = NONE; Object = NONE, Int = 0, Int = 0, String = "");
        355 VersusAlignmentEffect(Effect, Int = 0, Int = 0) -> Effect;
        356 VersusRacialTypeEffect(Effect, Int) -> Effect;
        357 VersusTrapEffect(Effect) -> Effect;
        358 GetGender(Object) -> Int;
        359 GetIsTalentValid(Talent) -> Int;
        360 ActionMoveAwayFromLocation(Location, Int = 0, Float = 40.0);
        361 GetAttemptedAttackTarget() -> Object;
        362 GetTypeFromTalent(Talent) -> Int;
        363 GetIdFromTalent(Talent) -> Int;
        364 PlayPazaak(Int, String, Int, Int = 0, Object = NONE);
        365 GetLastPazaakResult() -> Int;
        366 DisplayFeedBackText(Object, Int);
        367 AddJournalQuestEntry(String, Int, Int = 0);
        368 RemoveJournalQuestEntry(String);
        369 GetJournalEntry(String) -> Int;
        370 PlayRumblePattern(Int) -> Int;
        371 StopRumblePattern(Int) -> Int;
        372 EffectDamageForcePoints(Int) -> Effect;
        373 EffectHealForcePoints(Int) -> Effect;
        374 SendMessageToPC(Object, String);
        375 GetAttemptedSpellTarget() -> Object;
        376 GetLastOpenedBy() -> Object;
        377 GetHasSpell(Int, Object = SELF) -> Int;
        378 OpenStore(Object, Object, Int = 0, Int = 0);
        379 ActionSurrenderToEnemies();
        380 GetFirstFactionMember(Object, Int = 1) -> Object;
        381 GetNextFactionMember(Object, Int = 1) -> Object;
        382 ActionForceMoveToLocation(Location, Int = 0, Float = 30.0);
        383 ActionForceMoveToObject(Object, Int = 0, Float = 1.0, Float = 30.0);
        384 GetJournalQuestExperience(String) -> Int;
        385 JumpToObject(Object, Int = 1);
        386 SetMapPinEnabled(Object, Int);
        387 EffectHitPointChangeWhenDying(Float) -> Effect;
        388 PopUpGUIPanel(Object, Int);
        389 AddMultiClass(Int, Object);
        390 GetIsLinkImmune(Object, Effect) -> Int;
        391 EffectDroidStun() -> Effect;
        392 EffectForcePushed() -> Effect;
        393 GiveXPToCreature(Object, Int);
        394 SetXP(Object, Int);
        395 GetXP(Object) -> Int;
        396 IntToHexString(Int) -> String;
        397 GetBaseItemType(Object) -> Int;
        398 GetItemHasItemProperty(Object, Int) -> Int;
        399 ActionEquipMostDamagingMelee(Object = NONE, Int = 0);
        400 ActionEquipMostDamagingRanged(Object = NONE);
        401 GetItemACValue(Object) -> Int;
        402 EffectForceResisted(Object) -> Effect;
        // Declared with two objects.
        403 ExploreAreaForPlayer();
        404 ActionEquipMostEffectiveArmor();
        405 GetIsDay() -> Int;
        406 GetIsNight() -> Int;
        407 GetIsDawn() -> Int;
        408 GetIsDusk() -> Int;
        409 GetIsEncounterCreature(Object = SELF) -> Int;
        410 GetLastPlayerDying() -> Object;
        411 GetStartingLocation() -> Location;
        412 ChangeToStandardFaction(Object, Int);
        413 SoundObjectPlay(Object);
        414 SoundObjectStop(Object);
        415 SoundObjectSetVolume(Object, Int);
        416 SoundObjectSetPosition(Object, Vector);
        417 SpeakOneLinerConversation(String = "", Object = NONE);
        418 GetGold(Object = SELF) -> Int;
        419 GetLastRespawnButtonPresser() -> Object;
        420 EffectForceFizzle() -> Effect;
        421 SetLightsaberPowered(Object, Int, Int = 1, Int = 0);
        422 GetIsWeaponEffective(Object = NONE, Int = 0) -> Int;
        423 GetLastSpellHarmful() -> Int;
        424 EventActivateItem(Object, Location, Object = NONE) -> Event;
        425 MusicBackgroundPlay(Object);
        426 MusicBackgroundStop(Object);
        427 MusicBackgroundSetDelay(Object, Int);
        428 MusicBackgroundChangeDay(Object, Int; Int = 0);
        429 MusicBackgroundChangeNight(Object, Int; Int = 0);
        430 MusicBattlePlay(Object);
        431 MusicBattleStop(Object);
        432 MusicBattleChange(Object, Int);
        433 AmbientSoundPlay(Object);
        434 AmbientSoundStop(Object);
        435 AmbientSoundChangeDay(Object, Int);
        436 AmbientSoundChangeNight(Object, Int);
        437 GetLastKiller() -> Object;
        438 GetSpellCastItem() -> Object;
        439 GetItemActivated() -> Object;
        440 GetItemActivator() -> Object;
        441 GetItemActivatedTargetLocation() -> Location;
        442 GetItemActivatedTarget() -> Object;
        443 GetIsOpen(Object) -> Int;
        444 TakeGoldFromCreature(Int, Object, Int = 0);
        445 GetIsInConversation(Object) -> Int;
        446 EffectAbilityDecrease(Int, Int) -> Effect;
        447 EffectAttackDecrease(Int, Int = 0) -> Effect;
        448 EffectDamageDecrease(Int, Int = 8) -> Effect;
        449 EffectDamageImmunityDecrease(Int, Int) -> Effect;
        450 EffectACDecrease(Int, Int = 0, Int = 8199) -> Effect;
        451 EffectMovementSpeedDecrease(Int) -> Effect;
        452 EffectSavingThrowDecrease(Int, Int, Int = 0) -> Effect;
        453 EffectSkillDecrease(Int, Int) -> Effect;
        454 EffectForceResistanceDecrease(Int) -> Effect;
        455 GetPlotFlag(Object = SELF) -> Int;
        456 SetPlotFlag(Object, Int);
        457 EffectInvisibility(Int) -> Effect;
        458 EffectConcealment(Int) -> Effect;
        459 EffectForceShield(Int) -> Effect;
        460 EffectDispelMagicAll(Int) -> Effect;
        461 SetDialogPlaceableCamera(Int);
        462 GetSoloMode() -> Int;
        463 EffectDisguise(Int) -> Effect;
        464 GetMaxStealthXP() -> Int;
        465 EffectTrueSeeing() -> Effect;
        466 EffectSeeInvisible() -> Effect;
        467 EffectTimeStop() -> Effect;
        468 SetMaxStealthXP(Int);
        469 EffectBlasterDeflectionIncrease(Int) -> Effect;
        470 EffectBlasterDeflectionDecrease(Int) -> Effect;
        471 EffectHorrified() -> Effect;
        472 EffectSpellLevelAbsorption(Int, Int = 0, Int = 0) -> Effect;
        473 EffectDispelMagicBest(Int) -> Effect;
        474 GetCurrentStealthXP() -> Int;
        475 GetNumStackedItems(Object) -> Int;
        476 SurrenderToEnemies();
        477 EffectMissChance(Int) -> Effect;
        478 SetCurrentStealthXP(Int);
        479 GetCreatureSize(Object) -> Int;
        480 AwardStealthXP(Object);
        481 GetStealthXPEnabled() -> Int;
        482 SetStealthXPEnabled(Int);
        483 ActionUnlockObject(Object);
        484 ActionLockObject(Object);
        485 EffectModifyAttacks(Int) -> Effect;
        486 GetLastTrapDetected(Object = SELF) -> Object;
        487 EffectDamageShield(Int, Int, Int) -> Effect;
        488 GetNearestTrapToObject(Object = SELF, Int = 1) -> Object;
        489 GetAttemptedMovementTarget() -> Object;
        490 GetBlockingCreature(Object = SELF) -> Object;
        491 GetFortitudeSavingThrow(Object) -> Int;
        492 GetWillSavingThrow(Object) -> Int;
        493 GetReflexSavingThrow(Object) -> Int;
        494 GetChallengeRating(Object) -> Float;
        495 GetFoundEnemyCreature(Object = SELF) -> Object;
        496 GetMovementRate(Object) -> Int;
        497 GetSubRace(Object) -> Int;
        498 GetStealthXPDecrement() -> Int;
        499 SetStealthXPDecrement(Int);
        500 DuplicateHeadAppearance(Object, Object);
        501 ActionCastFakeSpellAtObject(Int, Object, Int = 0);
        502 ActionCastFakeSpellAtLocation(Int, Location, Int = 0);
        503 CutsceneAttack(Object, Int, Int, Int);
        504 SetCameraMode(Object, Int);
        505 SetLockOrientationInDialog(Object, Int);
        506 SetLockHeadFollowInDialog(Object, Int);
        507 CutsceneMove(Object, Vector, Int);
        508 EnableVideoEffect(Int);
        509 StartNewModule(
            String, String = "", String = "", String = "", String = "", String = "", String = "", String = ""
        );
        510 DisableVideoEffect();
        511 GetWeaponRanged(Object) -> Int;
        512 DoSinglePlayerAutoSave();
        513 GetGameDifficulty() -> Int;
        514 GetUserActionsPending() -> Int;
        515 RevealMap(Vector = ZERO, Int = -1);
        516 SetTutorialWindowsEnabled(Int);
        517 ShowTutorialWindow(Int);
        // Declared without the string. K1 takes it when it is passed (0x005473e0), K2 always (0x00698980).
        518 StartCreditSequence(Int, String = "");
        519 IsCreditSequenceInProgress() -> Int;
        520 SWMG_SetLateralAccelerationPerSecond(Float);
        521 SWMG_GetLateralAccelerationPerSecond() -> Float;
        522 GetCurrentAction(Object = SELF) -> Int;
        523 GetDifficultyModifier() -> Float;
        524 GetAppearanceType(Object) -> Int;
        525 FloatingTextStrRefOnCreature(Int, Object, Int = 1);
        526 FloatingTextStringOnCreature(String, Object, Int = 1);
        527 GetTrapDisarmable(Object) -> Int;
        528 GetTrapDetectable(Object) -> Int;
        529 GetTrapDetectedBy(Object, Object) -> Int;
        530 GetTrapFlagged(Object) -> Int;
        531 GetTrapBaseType(Object) -> Int;
        532 GetTrapOneShot(Object) -> Int;
        533 GetTrapCreator(Object) -> Object;
        534 GetTrapKeyTag(Object) -> String;
        535 GetTrapDisarmDC(Object) -> Int;
        536 GetTrapDetectDC(Object) -> Int;
        537 GetLockKeyRequired(Object) -> Int;
        // Declared to give a number.
        538 GetLockKeyTag(Object) -> String;
        539 GetLockLockable(Object) -> Int;
        540 GetLockUnlockDC(Object) -> Int;
        541 GetLockLockDC(Object) -> Int;
        542 GetPCLevellingUp() -> Object;
        543 GetHasFeatEffect(Int, Object = SELF) -> Int;
        544 SetPlaceableIllumination(Object = SELF, Int = 1);
        545 GetPlaceableIllumination(Object = SELF) -> Int;
        546 GetIsPlaceableObjectActionPossible(Object, Int) -> Int;
        547 DoPlaceableObjectAction(Object, Int);
        548 GetFirstPC() -> Object;
        549 GetNextPC() -> Object;
        550 SetTrapDetectedBy(Object, Object) -> Int;
        551 GetIsTrapped(Object) -> Int;
        552 SetEffectIcon(Effect, Int) -> Effect;
        553 FaceObjectAwayFromObject(Object, Object);
        554 PopUpDeathGUIPanel(Object, Int = 1, Int = 1, Int = 0, String = "");
        555 SetTrapDisabled(Object);
        556 GetLastHostileActor(Object = SELF) -> Object;
        557 ExportAllCharacters();
        558 MusicBackgroundGetDayTrack(Object) -> Int;
        559 MusicBackgroundGetNightTrack(Object) -> Int;
        560 WriteTimestampedLogEntry(String);
        561 GetModuleName() -> String;
        562 GetFactionLeader(Object) -> Object;
        563 SWMG_SetSpeedBlurEffect(Int, Float = 0.75);
        564 EndGame(Int = 1);
        565 GetRunScriptVar() -> Int;
        566 GetCreatureMovmentType(Object) -> Int;
        567 AmbientSoundSetDayVolume(Object, Int);
        568 AmbientSoundSetNightVolume(Object, Int);
        569 MusicBackgroundGetBattleTrack(Object) -> Int;
        570 GetHasInventory(Object) -> Int;
        571 GetStrRefSoundDuration(Int) -> Float;
        572 AddToParty(Object, Object);
        573 RemoveFromParty(Object);
        574 AddPartyMember(Int, Object) -> Int;
        575 RemovePartyMember(Int) -> Int;
        576 IsObjectPartyMember(Object) -> Int;
        577 GetPartyMemberByIndex(Int) -> Object;
        578 GetGlobalBoolean(String) -> Int;
        579 SetGlobalBoolean(String, Int);
        580 GetGlobalNumber(String) -> Int;
        581 SetGlobalNumber(String, Int);
        582 AurPostString(String, Int, Int, Float);
        583 SWMG_GetLastEvent() -> String;
        584 SWMG_GetLastEventModelName() -> String;
        585 SWMG_GetObjectByName(String) -> Object;
        586 SWMG_PlayAnimation(Object, String, Int = 1, Int = 0, Int = 0);
        587 SWMG_GetLastBulletHitDamage() -> Int;
        588 SWMG_GetLastBulletHitTarget() -> Int;
        589 SWMG_GetLastBulletHitShooter() -> Object;
        // Declared as `(Object, Int, Int = 0) -> Int`. The third argument stays on the stack, where scripts take it for
        // the result (K1 0x005cb990).
        590 SWMG_AdjustFollowerHitPoints(Object, Int);
        591 SWMG_OnBulletHit();
        592 SWMG_OnObstacleHit();
        593 SWMG_GetLastFollowerHit() -> Object;
        594 SWMG_GetLastObstacleHit() -> Object;
        595 SWMG_GetLastBulletFiredDamage() -> Int;
        596 SWMG_GetLastBulletFiredTarget() -> Int;
        597 SWMG_GetObjectName(Object = SELF) -> String;
        598 SWMG_OnDeath();
        599 SWMG_IsFollower(Object = SELF) -> Int;
        600 SWMG_IsPlayer(Object = SELF) -> Int;
        601 SWMG_IsEnemy(Object = SELF) -> Int;
        602 SWMG_IsTrigger(Object = SELF) -> Int;
        603 SWMG_IsObstacle(Object = SELF) -> Int;
        604 SWMG_SetFollowerHitPoints(Object, Int);
        605 SWMG_OnDamage();
        606 SWMG_GetLastHPChange() -> Int;
        607 SWMG_RemoveAnimation(Object, String);
        608 SWMG_GetCameraNearClip() -> Float;
        609 SWMG_GetCameraFarClip() -> Float;
        610 SWMG_SetCameraClip(Float, Float);
        611 SWMG_GetPlayer() -> Object;
        612 SWMG_GetEnemyCount() -> Int;
        613 SWMG_GetEnemy(Int) -> Object;
        614 SWMG_GetObstacleCount() -> Int;
        615 SWMG_GetObstacle(Int) -> Object;
        616 SWMG_GetHitPoints(Object) -> Int;
        617 SWMG_GetMaxHitPoints(Object) -> Int;
        618 SWMG_SetMaxHitPoints(Object, Int);
        619 SWMG_GetSphereRadius(Object) -> Float;
        620 SWMG_SetSphereRadius(Object, Float);
        621 SWMG_GetNumLoops(Object) -> Int;
        622 SWMG_SetNumLoops(Object, Int);
        623 SWMG_GetPosition(Object) -> Vector;
        624 SWMG_GetGunBankCount(Object) -> Int;
        625 SWMG_GetGunBankBulletModel(Object, Int) -> String;
        626 SWMG_GetGunBankGunModel(Object, Int) -> String;
        627 SWMG_GetGunBankDamage(Object, Int) -> Int;
        628 SWMG_GetGunBankTimeBetweenShots(Object, Int) -> Float;
        629 SWMG_GetGunBankLifespan(Object, Int) -> Float;
        630 SWMG_GetGunBankSpeed(Object, Int) -> Float;
        631 SWMG_GetGunBankTarget(Object, Int) -> Int;
        632 SWMG_SetGunBankBulletModel(Object, Int, String);
        633 SWMG_SetGunBankGunModel(Object, Int, String);
        634 SWMG_SetGunBankDamage(Object, Int, Int);
        635 SWMG_SetGunBankTimeBetweenShots(Object, Int, Float);
        636 SWMG_SetGunBankLifespan(Object, Int, Float);
        637 SWMG_SetGunBankSpeed(Object, Int, Float);
        638 SWMG_SetGunBankTarget(Object, Int, Int);
        639 SWMG_GetLastBulletHitPart() -> String;
        640 SWMG_IsGunBankTargetting(Object, Int) -> Int;
        641 SWMG_GetPlayerOffset() -> Vector;
        // Declared without an argument.
        642 SWMG_GetPlayerInvincibility(Object) -> Float;
        643 SWMG_GetPlayerSpeed() -> Float;
        644 SWMG_GetPlayerMinSpeed() -> Float;
        645 SWMG_GetPlayerAccelerationPerSecond() -> Float;
        646 SWMG_GetPlayerTunnelPos() -> Vector;
        647 SWMG_SetPlayerOffset(Vector);
        // Declared without the object, so a call ends the script (K1 0x005cc3c0). Three scripts of K2 make one.
        648 SWMG_SetPlayerInvincibility(Object, Float);
        649 SWMG_SetPlayerSpeed(Float);
        650 SWMG_SetPlayerMinSpeed(Float);
        651 SWMG_SetPlayerAccelerationPerSecond(Float);
        652 SWMG_SetPlayerTunnelPos(Vector);
        653 SWMG_GetPlayerTunnelNeg() -> Vector;
        654 SWMG_SetPlayerTunnelNeg(Vector);
        655 SWMG_GetPlayerOrigin() -> Vector;
        656 SWMG_SetPlayerOrigin(Vector);
        657 SWMG_GetGunBankHorizontalSpread(Object, Int) -> Float;
        658 SWMG_GetGunBankVerticalSpread(Object, Int) -> Float;
        659 SWMG_GetGunBankSensingRadius(Object, Int) -> Float;
        660 SWMG_GetGunBankInaccuracy(Object, Int) -> Float;
        661 SWMG_SetGunBankHorizontalSpread(Object, Int, Float);
        662 SWMG_SetGunBankVerticalSpread(Object, Int, Float);
        663 SWMG_SetGunBankSensingRadius(Object, Int, Float);
        664 SWMG_SetGunBankInaccuracy(Object, Int, Float);
        665 SWMG_GetIsInvulnerable(Object) -> Int;
        666 SWMG_StartInvulnerability(Object);
        667 SWMG_GetPlayerMaxSpeed() -> Float;
        668 SWMG_SetPlayerMaxSpeed(Float);
        669 AddJournalWorldEntry(Int, String, String = "World Entry");
        670 AddJournalWorldEntryStrref(Int, Int);
        671 BarkString(Object, Int; Int = -1, Int = -1);
        672 DeleteJournalWorldAllEntries();
        673 DeleteJournalWorldEntry(Int);
        674 DeleteJournalWorldEntryStrref(Int);
        675 EffectForceDrain(Int) -> Effect;
        676 EffectPsychicStatic() -> Effect;
        677 PlayVisualAreaEffect(Int, Location);
        678 SetJournalQuestEntryPicture(String, Object, Int, Int = 1, Int = 0);
        679 GetLocalBoolean(Object, Int) -> Int;
        680 SetLocalBoolean(Object, Int, Int);
        681 GetLocalNumber(Object, Int) -> Int;
        682 SetLocalNumber(Object, Int, Int);
        683 SWMG_GetSoundFrequency(Object, Int) -> Int;
        684 SWMG_SetSoundFrequency(Object, Int, Int);
        685 SWMG_GetSoundFrequencyIsRandom(Object, Int) -> Int;
        686 SWMG_SetSoundFrequencyIsRandom(Object, Int, Int);
        687 SWMG_GetSoundVolume(Object, Int) -> Int;
        688 SWMG_SetSoundVolume(Object, Int, Int);
        689 SoundObjectGetPitchVariance(Object) -> Float;
        690 SoundObjectSetPitchVariance(Object, Float);
        691 SoundObjectGetVolume(Object) -> Int;
        692 GetGlobalLocation(String) -> Location;
        693 SetGlobalLocation(String, Location);
        694 AddAvailableNPCByObject(Int, Object) -> Int;
        695 RemoveAvailableNPC(Int) -> Int;
        696 IsAvailableCreature(Int) -> Int;
        697 AddAvailableNPCByTemplate(Int, String) -> Int;
        698 SpawnAvailableNPC(Int, Location) -> Object;
        699 IsNPCPartyMember(Int) -> Int;
        700 ActionBarkString(Int);
        701 GetIsConversationActive() -> Int;
        702 EffectLightsaberThrow(Object, Object = NONE, Object = NONE, Int = 0) -> Effect;
        703 EffectWhirlWind() -> Effect;
        704 GetPartyAIStyle() -> Int;
        705 GetNPCAIStyle(Object) -> Int;
        706 SetPartyAIStyle(Int);
        707 SetNPCAIStyle(Object, Int);
        708 SetNPCSelectability(Int, Int);
        709 GetNPCSelectability(Int) -> Int;
        710 ClearAllEffects();
        // The handler mistakes its own success for a failure, so a call ends the script (K1 0x0053f010).
        711 GetLastConversation() -> String;
        712 ShowPartySelectionGUI(String = "", Int = -1, Int = -1; Int = 0);
        713 GetStandardFaction(Object) -> Int;
        714 GivePlotXP(String, Int);
        715 GetMinOneHP(Object) -> Int;
        716 SetMinOneHP(Object, Int);
        717 SWMG_GetPlayerTunnelInfinite() -> Vector;
        718 SWMG_SetPlayerTunnelInfinite(Vector);
        719 SetGlobalFadeIn(Float = 0.0, Float = 0.0, Float = 0.0, Float = 0.0, Float = 0.0);
        720 SetGlobalFadeOut(Float = 0.0, Float = 0.0, Float = 0.0, Float = 0.0, Float = 0.0);
        721 GetLastHostileTarget(Object = SELF) -> Object;
        722 GetLastAttackAction(Object = SELF) -> Int;
        723 GetLastForcePowerUsed(Object = SELF) -> Int;
        724 GetLastCombatFeatUsed(Object = SELF) -> Int;
        725 GetLastAttackResult(Object = SELF) -> Int;
        726 GetWasForcePowerSuccessful(Object = SELF) -> Int;
        727 GetFirstAttacker(Object = SELF) -> Object;
        728 GetNextAttacker(Object = SELF) -> Object;
        729 SetFormation(Object, Object, Int, Int);
        730 ActionFollowLeader();
        // Declared as `(Int, Object = SELF)`, so a call ends the script (K1 0x00543740).
        731 SetForcePowerUnsuccessful(Object, Object);
        732 GetIsDebilitated(Object = SELF) -> Int;
        733 PlayMovie(String; Int = 0);
        734 SaveNPCState(Int);
        735 GetCategoryFromTalent(Talent) -> Int;
        736 SurrenderByFaction(Int, Int);
        737 ChangeFactionByFaction(Int, Int);
        738 PlayRoomAnimation(String, Int);
        739 ShowGalaxyMap(Int);
        740 SetPlanetSelectable(Int, Int);
        741 GetPlanetSelectable(Int) -> Int;
        742 SetPlanetAvailable(Int, Int);
        743 GetPlanetAvailable(Int) -> Int;
        744 GetSelectedPlanet() -> Int;
        745 SoundObjectFadeAndStop(Object, Float);
        746 SetAreaFogColor(Object, Float, Float, Float);
        747 ChangeItemCost(String, Float);
        748 GetIsLiveContentAvailable(Int) -> Int;
        749 ResetDialogState();
        750 SetGoodEvilValue(Object, Int);
        751 GetIsPoisoned(Object) -> Int;
        752 GetSpellTarget(Object = SELF) -> Object;
        753 SetSoloMode(Int);
        754 EffectCutSceneHorrified() -> Effect;
        755 EffectCutSceneParalyze() -> Effect;
        756 EffectCutSceneStunned() -> Effect;
        757 CancelPostDialogCharacterSwitch();
        758 SetMaxHitPoints(Object, Int);
        759 NoClicksFor(Float);
        760 HoldWorldFadeInForDialog();
        761 ShipBuild() -> Int;
        762 SurrenderRetainBuffs();
        763 SuppressStatusSummaryEntry(Int = 1);
        764 GetCheatCode(Int) -> Int;
        765 SetMusicVolume(Float = 1.0);
        766 CreateItemOnFloor(String, Location, Int = 0) -> Object;
        767 SetAvailableNPCId(Int, Object);
    }
    moved {
        768 805 IsMoviePlaying() -> Int;
        769 806 QueueMovie(String, Int = 1);
        770 807 PlayMovieQueue(Int = 1);
    }
    k1 {
        771 YavinHackCloseDoor(Object);
    }
    k2 {
        768 GetScriptParameter(Int) -> Int;
        769 SetFadeUntilScript();
        770 EffectForceBody(Int) -> Effect;
        // Declared without an argument, like 772, 774 and 775 (K2 0x0067de50).
        771 GetItemComponent(Object) -> Int;
        772 GetItemComponentPieceValue(Object) -> Int;
        773 ShowChemicalUpgradeScreen(Object);
        774 GetChemicals(Object) -> Int;
        775 GetChemicalPieceValue(Object) -> Int;
        776 GetSpellForcePointCost() -> Int;
        777 EffectFury() -> Effect;
        778 EffectBlind() -> Effect;
        779 EffectFPRegenModifier(Int) -> Effect;
        780 EffectVPRegenModifier(Int) -> Effect;
        781 EffectCrush() -> Effect;
        782 SWMG_GetSwoopUpgrade(Int) -> Int;
        783 GetFeatAcquired(Int, Object = SELF) -> Int;
        784 GetSpellAcquired(Int, Object = SELF) -> Int;
        785 ShowSwoopUpgradeScreen();
        786 GrantFeat(Int, Object);
        787 GrantSpell(Int, Object);
        788 SpawnMine(Int, Location, Int, Int, Object);
        789 SWMG_GetTrackPosition(Object) -> Vector;
        // Declared to give a vector (K2 0x006f8b60).
        790 SWMG_SetFollowerPosition(Vector);
        791 SetFakeCombatState(Object, Int);
        792 SWMG_DestroyMiniGameObject(Object);
        793 GetOwnerDemolitionsSkill(Object) -> Int;
        794 SetOrientOnClick(Object = SELF, Int = 1);
        795 GetInfluence(Int) -> Int;
        796 SetInfluence(Int, Int);
        797 ModifyInfluence(Int, Int);
        798 GetRacialSubType(Object) -> Int;
        799 IncrementGlobalNumber(String, Int);
        800 DecrementGlobalNumber(String, Int);
        801 SetBonusForcePoints(Object, Int);
        802 AddBonusForcePoints(Object, Int);
        // Declared to give nothing.
        803 GetBonusForcePoints(Object) -> Int;
        804 SWMG_SetJumpSpeed(Float);
        808 YavinHackDoorClose(Object);
        809 EffectDroidConfused() -> Effect;
        810 IsStealthed(Object) -> Int;
        811 IsMeditating(Object) -> Int;
        812 IsInTotalDefense(Object) -> Int;
        813 SetHealTarget(Object, Object);
        814 GetHealTarget(Object) -> Object;
        815 GetRandomDestination(Object, Int) -> Vector;
        816 IsFormActive(Object, Int) -> Int;
        817 GetSpellFormMask(Int) -> Int;
        818 GetSpellBaseForcePointCost(Int) -> Int;
        819 SetKeepStealthInDialog(Int);
        820 HasLineOfSight(Vector, Vector, Object = NONE, Object = NONE) -> Int;
        // Declared to give a number (K2 0x0069aec0).
        821 ShowDemoScreen(String, Int, Int, Int, Int);
        822 ForceHeartbeat(Object);
        823 EffectForceSight() -> Effect;
        824 IsRunning(Object) -> Int;
        825 SWMG_PlayerApplyForce(Vector);
        826 SetForfeitConditions(Int);
        827 GetLastForfeitViolation() -> Int;
        828 ModifyReflexSavingThrowBase(Object, Int);
        829 ModifyFortitudeSavingThrowBase(Object, Int);
        830 ModifyWillSavingThrowBase(Object, Int);
        831 GetScriptStringParameter() -> String;
        832 GetObjectPersonalSpace(Object) -> Float;
        833 AdjustCreatureAttributes(Object, Int, Int);
        834 SetCreatureAILevel(Object, Int);
        835 ResetCreatureAILevel(Object);
        836 AddAvailablePUPByTemplate(Int, String) -> Int;
        837 AddAvailablePUPByObject(Int, Object) -> Int;
        838 AssignPUP(Int, Int) -> Int;
        839 SpawnAvailablePUP(Int, Location) -> Object;
        840 AddPartyPuppet(Int, Object) -> Int;
        841 GetPUPOwner(Object = SELF) -> Object;
        842 GetIsPuppet(Object = SELF) -> Int;
        843 ActionFollowOwner(Float = 2.5);
        844 GetIsPartyLeader(Object = SELF) -> Int;
        845 GetPartyLeader() -> Object;
        846 RemoveNPCFromPartyToBase(Int) -> Int;
        847 CreatureFlourishWeapon(Object);
        848 EffectMindTrick() -> Effect;
        849 EffectFactionModifier(Int) -> Effect;
        850 ChangeObjectAppearance(Object, Int);
        851 GetIsXBox() -> Int;
        852 EffectDroidScramble() -> Effect;
        853 ActionSwitchWeapons();
        854 PlayOverlayAnimation(Object, Int);
        855 UnlockAllSongs();
        856 DisableMap(Int = 0);
        857 DetonateMine(Object);
        858 DisableHealthRegen(Int = 0);
        859 SetCurrentForm(Object, Int);
        860 SetDisableTransit(Int = 0);
        861 SetInputClass(Int);
        862 SetForceAlwaysUpdate(Object, Int);
        863 EnableRain(Int);
        864 DisplayMessageBox(Int, String = "");
        865 DisplayDatapad(Object);
        866 RemoveHeartbeat(Object);
        867 RemoveEffectByID(Object, Int);
        868 RemoveEffectByExactMatch(Object, Effect);
        869 AdjustCreatureSkills(Object, Int, Int);
        870 GetSkillRankBase(Int, Object = SELF) -> Int;
        871 EnableRendering(Object, Int);
        872 GetCombatActionsPending(Object) -> Int;
        873 SaveNPCByObject(Int, Object);
        874 SavePUPByObject(Int, Object);
        875 GetIsPlayerMadeCharacter(Object) -> Int;
        876 RebuildPartyTable();
    }
}
