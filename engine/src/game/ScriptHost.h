#pragma once

// World-simulation layer behind GameSession::action. docs/recon/63_WORLD_SIM.md
// is the contract: a 772-entry handler table consulted before the legacy switch,
// one register function per action family, engine values behind EngineStore,
// per-object action queues, a deferred event queue and per-module snapshots.

#include "game/Rules.h"
#include "kotor/Formats.h"
#include "script/ActionRuntime.h"
#include "script/World.h"

#include <array>
#include <cstdint>
#include <deque>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <variant>
#include <vector>

namespace ke {

class GameSession;
struct WorldSim;
class MiniGameWorld;
struct ScriptApi;

using ScriptArgs = script::ActionRuntime::Args;
// Named event/context objects a script reads back (GetLastAttacker and friends).
using ScriptContext = std::map<std::string, std::uint32_t>;

constexpr std::size_t kScriptActionCount = 772;

// ---- engine values ---------------------------------------------------------

// Effect kinds with no public EFFECT_TYPE_* constant; they read back as 0.
namespace effect {
constexpr std::int32_t kHeal = 200;
constexpr std::int32_t kDamage = 201;
constexpr std::int32_t kDeath = 202;
constexpr std::int32_t kKnockdown = 203;
constexpr std::int32_t kHealForce = 204;
constexpr std::int32_t kDamageForce = 205;
constexpr std::int32_t kTemporaryForce = 206;
constexpr std::int32_t kChoke = 207;
constexpr std::int32_t kDroidStun = 208;
constexpr std::int32_t kForcePushed = 209;
constexpr std::int32_t kForcePushTargeted = 210;
constexpr std::int32_t kHorrified = 211;
constexpr std::int32_t kForceShield = 212;
constexpr std::int32_t kBodyFuel = 213;
constexpr std::int32_t kForceResisted = 214;
constexpr std::int32_t kForceFizzle = 215;
constexpr std::int32_t kForceDrain = 216;
constexpr std::int32_t kPsychicStatic = 217;
constexpr std::int32_t kWhirlwind = 218;
constexpr std::int32_t kDeflectionIncrease = 219;
constexpr std::int32_t kDeflectionDecrease = 220;
constexpr std::int32_t kModifyAttacks = 221;
constexpr std::int32_t kDamageShield = 222;
constexpr std::int32_t kDyingHitPoints = 223;
constexpr std::int32_t kCutsceneHorrified = 224;
constexpr std::int32_t kCutsceneParalyze = 225;
constexpr std::int32_t kCutsceneStunned = 226;
constexpr std::int32_t kItemForceRegen = 227; // item property 54: force points every interval (Rules::kItemForceRegen)
} // namespace effect

struct LocationData {
    kotor::Vec3 position;
    float facing = 0.0f; // Degrees, as nwscript exposes it.
    std::uint32_t area = script::kObjectInvalid;
};

struct EffectData {
    std::int32_t type = 0;
    std::vector<script::Value> args;
    std::string label;
    std::vector<std::int64_t> links; // EffectLinkEffects: applied and removed together.
    std::int32_t subType = 8;        // SUBTYPE_MAGICAL by default; retail effect ctor.
    std::int32_t icon = 0;           // SetEffectIcon
    // VersusRacialTypeEffect / VersusAlignmentEffect (retail slots [2] and [4] read by 005ad0e0):
    // RACIAL_TYPE_ALL (7) and ALIGNMENT_ALL (0) mean no filter.
    std::int32_t versusRace = 7;
    std::int32_t versusAlignment = 0;
};

// A constructed event. `hook` is the logical hook name raiseHook resolves.
struct EventData {
    std::string hook;
    ScriptContext context;
    bool moduleEvent = false;
};

struct TalentData {
    std::int32_t type = 0;
    std::int32_t id = 0;
    // The item whose ActivateItem property offers the power (retail 005abd00 stores the spell, the item id and
    // the property index); 0 for a known power or feat.
    std::uint32_t item = 0;
};

using EngineRecord = std::variant<LocationData, EffectData, EventData, TalentData>;

// Backing store for Value::makeEngine ids; 0 is the invalid value. Ids start
// above the range legacy ActionRuntime effect tags and small talents use, so an
// old value can never read as a store record. Records are not collected: they
// live for the session, which is a known limit until the effects wave.
class EngineStore {
public:
    std::int64_t add(EngineRecord record);
    template <typename T>
    const T* get(std::int64_t id) const
    {
        const auto it = records_.find(id);
        return it == records_.end() ? nullptr : std::get_if<T>(&it->second);
    }
    const std::map<std::int64_t, EngineRecord>& records() const { return records_; }
    void restore(std::int64_t id, EngineRecord record);
    void clear();

private:
    std::map<std::int64_t, EngineRecord> records_;
    std::int64_t next_ = 0x10000;
};

// ---- actors ----------------------------------------------------------------

enum class ActorActionKind {
    DoCommand,
    Wait,
    MoveToObject,
    MoveToPoint,
    JumpToObject,
    JumpToPoint,
    OpenDoor,
    CloseDoor,
    LockObject,
    UnlockObject,
    StartConversation,
    PauseConversation,
    ResumeConversation,
    PlayAnimation,
    Attack,
    CastSpell,
    RandomWalk,
    FollowObject,
    MoveAwayFromObject,
    MoveAwayFromLocation,
    BarkString,
    EquipMostDamaging,
    CutsceneAttack,
    UseSkill,
};

struct ActorAction {
    ActorActionKind kind = ActorActionKind::Wait;
    std::uint32_t object = script::kObjectInvalid;
    kotor::Vec3 point;
    kotor::Vec3 centre;       // RandomWalk: where 0052d440 queued it (+0x90 then).
    std::optional<float> facingDegrees;
    bool run = false;
    bool force = false;       // ActionForceMove*: jump when the timeout expires.
    bool ignoreRange = false; // ActionStartConversation.
    bool started = false;
    bool userIssued = false;
    float range = 1.0f;
    float timeout = 30.0f;
    float remaining = 0.0f;
    float speed = 1.0f;       // PlayAnimation: fSpeed.
    float stuck = 0.0f;
    std::int64_t functor = -1;
    std::string text;
    std::int32_t animation = 0;
    std::int32_t spell = -1;   // CastSpell: spells.2da row. Attack: combat feat, or -1.
    bool fake = false;         // ActionCastFakeSpell*: no cost, no impact script.
    bool impacted = false;     // CastSpell: the impact ran (retail creature +0x1cc, 0x73*4).
    std::int64_t location = 0; // CastSpell at a location: the LocationData record.
    std::int32_t result = 0;   // CutsceneAttack: ATTACK_RESULT_*. EquipMostDamaging: 1 ranged.
    std::int32_t amount = 0;   // CutsceneAttack: damage. UseSkill: sub-skill.
    std::uint32_t kit = 0;     // UseSkill: oItemUsed (the Security kit, 0057d9d0).
};

// One effect on a creature, as ApplyEffectToObject left it. `effect` keeps the
// store record so GetFirstEffect hands scripts the id they applied.
struct AppliedEffect {
    std::int64_t effect = 0;
    std::int32_t type = 0;
    std::int32_t durationType = 0; // DURATION_TYPE_TEMPORARY 1, PERMANENT 2.
    float remaining = 0.0f;
    float interval = 0.0f;         // Regenerate: seconds until the next tick.
    std::int32_t pool = 0;         // Temporary HP left, or a resistance's damage limit.
    std::uint32_t creator = script::kObjectInvalid;
    std::int32_t spellId = -1;
    bool itemProperty = false; // made from an equipped item's property (GameSession::syncItemEffects), not applied by a script
};

// Per-creature combat fields retail keeps on the creature (offsets in ScriptCombat.cpp).
struct ActorCombat {
    bool inCombat = false;
    float combatTimer = 0.0f;
    bool roundActive = false;
    float roundTimer = 0.0f;
    std::vector<float> attackTimes;
    std::size_t nextAttack = 0;
    bool swingStarted = false; // the round's swing began at round start (005bb890)
    std::uint32_t roundTarget = script::kObjectInvalid;
    std::int32_t roundFeat = -1;
    std::uint32_t attemptedTarget = script::kObjectInvalid;  // +0x504
    std::uint32_t attackTarget = script::kObjectInvalid;     // +0x50c
    std::uint32_t attackedBy = script::kObjectInvalid;       // +0x520
    std::uint32_t attemptedSpell = script::kObjectInvalid;   // +0x524
    std::uint32_t lastHostileTarget = script::kObjectInvalid; // +0x53c
    std::uint32_t lastHostileActor = script::kObjectInvalid;
    std::uint32_t lastSpellTarget = script::kObjectInvalid;
    std::int32_t pendingAction = -1;     // +0x540
    std::int32_t lastAttackAction = -1;  // +0x544
    std::int32_t lastAttackResult = 0;
    std::int32_t lastCombatFeat = -1;
    std::int32_t lastForcePower = -1;
    bool forcePowerSuccess = true;
    std::int32_t lastDamage = 0;
    std::map<std::int32_t, std::int32_t> lastDamageByType;
    std::int32_t npcAiStyle = 0;
    bool plot = false;   // PC only; creatures use Entity::plot.
    bool min1Hp = false; // PC only; creatures use Entity::min1Hp.
    std::int32_t forcePoints = -1; // Live FP of a non-PC; -1 until first read.
};

struct ActorState {
    std::deque<ActorAction> queue;
    // A Force push in flight (retail OnApply of effect type 60, 004e3800, then the slide of 0051c0d0 at 25 m/s
    // to `dest`).
    struct Push {
        bool active = false;
        kotor::Vec3 dest;
    } push;
    bool commandable = true; // Retail keeps this at object +0xe8.
    ScriptContext last;      // GetLast* survive between events, as object fields.
    bool seenPc = false;
    ActorCombat combat;
    std::vector<AppliedEffect> effects;
    std::size_t effectCursor = 0;              // GetFirstEffect / GetNextEffect
    std::map<std::uint32_t, std::uint8_t> perceived; // bit 0 seen, bit 1 heard. retail 00517a20
    // Position at the last perception pass, for the stationary terms of 004f1fd0.
    kotor::Vec3 perceivePosition;
    bool perceivePositionKnown = false;
    bool stationary = true;
    // retail 004eb6e0: this creature's own visible-list pass (UpdateVisibleList) is due when this
    // reaches 0; the first update runs one at once.
    float perceptionDue = 0.0f;
    bool perceptionStarted = false;
    // A creature read from a save: its first pass looks at the party only (UpdateVisibleList mode 1, 0051b050), the full
    // pass (mode 2) follows one interval later. 004eb6e0 block 2 runs the party pass at once because its stamp is 0.
    bool firstPassPartyOnly = false;
    // retail 004fa390 UpdateMineCheck cadence (100 ms still, 3000 ms moving).
    kotor::Vec3 mineCheckPosition;
    bool mineCheckPositionKnown = false;
    float mineCheckTimer = 0.0f;
    // Movement memory scripts read back. retail creature +0x33c, +0x508.
    std::uint32_t blockingDoor = script::kObjectInvalid;
    std::uint32_t blockingCreature = script::kObjectInvalid;
    std::uint32_t attemptedMoveTarget = script::kObjectInvalid;
    bool blockedRaised = false; // One OnBlocked per episode of being stopped.
    // SetIsDestroyable
    bool destroyable = true;
    float destroyDue = -1.0f; // Seconds to the death destroy event (004e0e2e); -1 none.
    float bodyFadeDue = -1.0f; // Seconds until a destroyed body leaves the screen (FadeDelayOnDeath, 004ff263); -1 kept.
    bool raiseable = true;
    bool selectableWhenDead = false;
    // Retail 4f28d0 / 4da330: the state pose a held disabling effect plays (looped), and the cadence of the
    // state script (statescripts.2da) a confused or frightened creature runs (4eb6e0).
    std::string holdClip;
    float stateScriptTimer = -1.0f;
    // EffectDisguise on a creature other than the PC: the appearance row it wore before (-1 when none).
    std::int64_t disguiseBase = -1;
    // SetLightsaberPowered
    bool saberOverride = false;
    bool saberPowered = true;
};

// Aborted: retail 00516630 ended the walk (six bumps, the same creature at the same spot, totally blocked); the
// action is over without arriving.
enum class ActorStep { Arrived, Moving, Blocked, Aborted };

// ---- events ----------------------------------------------------------------

struct ScriptEvent {
    std::uint32_t target = script::kObjectInvalid;
    std::string hook;
    ScriptContext context;
};

// ---- journal ---------------------------------------------------------------

struct JournalEntryRecord {
    bool end = false;
    std::uint32_t textStrref = UINT32_MAX;
    float xpPercentage = 0.0f;
};

struct JournalCategory {
    std::string tag;
    std::int32_t plotIndex = -1;
    std::int32_t xp = 0;
    std::uint32_t nameStrref = UINT32_MAX; // the quest's title in the journal screen
    std::map<std::int32_t, JournalEntryRecord> entries;
};

// ---- module persistence ----------------------------------------------------

struct EntitySnapshot {
    std::size_t index = 0;
    std::uint32_t object = 0;
    bool spawned = false; // Past the base GIT list: recreate from `templateResref`.
    std::string templateResref;
    std::string tag;
    bool dead = false;
    bool open = false;
    bool locked = false;
    bool hostile = false;
    bool hostileOverride = false;
    bool useable = false;
    kotor::Vec3 position;
    float bearing = 0.0f;
    std::int32_t hitPoints = 1;
    std::int32_t maxHitPoints = 1;
    std::uint32_t faction = 0;
    std::string conversation;
    std::vector<std::string> lootItems;
    struct TrapState {
        bool detected;
        bool disarmed;
        bool sprung;
        bool flagged;
    };
    std::optional<TrapState> trap;
};

struct TimerSnapshot {
    double remaining = 0.0;
    std::uint32_t target = 0;
    std::string source;
    std::int64_t functorId = -1;
    std::shared_ptr<script::Functor> functor;
};

struct ModuleSnapshot {
    // Entity indices refer to the exact GIT used on entry. A retail save can
    // reorder, remove and add instances relative to the installed module.
    std::shared_ptr<const std::vector<std::uint8_t>> baseGit;
    bool areaUnescapable = false; // Belongs to the area: retail 005424e0 writes area +0x2ac.
    std::vector<EntitySnapshot> entities;
    std::map<std::uint32_t, script::GameObject> objects;
    std::vector<MerchantState> merchants;
    std::vector<EncounterState> encounters;
    std::vector<bool> triggerInside;
    std::vector<TimerSnapshot> timers;
    std::map<std::int64_t, std::shared_ptr<script::Functor>> functors;
    std::map<std::uint32_t, ActorState> actors;
    std::uint32_t areaObject = script::kObjectInvalid;
    std::uint32_t moduleObject = script::kObjectInvalid;
};

// World state read back from a save file, applied once the save's module loads.
struct LoadedWorldState {
    std::map<std::string, ModuleSnapshot> snapshots;
    std::map<std::uint32_t, script::GameObject> carried;
    std::map<std::string, std::array<float, 6>> locationGlobals;
    std::vector<std::pair<std::int64_t, EngineRecord>> engine;
    double worldTime = 0.0;
    double clockBaseMs = -1.0; // < 0: the save predates the saved clock.
    float elapsed = 0.0f;
    std::int32_t runScriptVar = -1;
    std::uint32_t nextObject = 1;
    std::int64_t nextFunctor = 1;
};

// One key=value save line. Returns false when the key is not world state.
bool parseWorldStateLine(const std::string& key, const std::string& value, LoadedWorldState& out);

// ---- the action table ------------------------------------------------------

struct ActionCall;
using ActionHandler = std::optional<std::vector<script::Value>> (*)(ActionCall&);

class HandlerTable {
public:
    void add(std::uint16_t id, ActionHandler handler)
    {
        if (id < handlers_.size()) {
            handlers_[id] = handler;
        }
    }
    ActionHandler get(std::uint16_t id) const
    {
        return id < handlers_.size() ? handlers_[id] : nullptr;
    }

private:
    std::array<ActionHandler, kScriptActionCount> handlers_{};
};

// One register function per family file. Each file is the only one its owner
// edits, so adding a handler is a one-line add() in that file.
void registerObjectActions(HandlerTable& table);
void registerEffectActions(HandlerTable& table);
void registerActorActions(HandlerTable& table);
void registerItemActions(HandlerTable& table);
void registerPartyActions(HandlerTable& table);
void registerCombatActions(HandlerTable& table);
void registerWorldStateActions(HandlerTable& table);
void registerEventActions(HandlerTable& table);
// ACT_508/510 video effects; only fills slots no other family has claimed.
void registerVideoEffectActions(HandlerTable& table);
void registerMiniGameActions(HandlerTable& table);
// Script actions with an on-screen effect (ScriptUi.cpp).
void registerUiActions(HandlerTable& table);
// Everything a handler sees: typed argument access, return helpers and the
// session. A handler returns std::nullopt to fall through to the legacy switch
// and then to ActionRuntime.
struct ActionCall {
    GameSession& session;
    script::World& world;
    script::Vm& vm;
    const ScriptArgs& args;
    std::uint16_t id;

    ScriptApi api() const;

    std::uint32_t self() const;
    std::int64_t intArg(std::size_t index, std::int64_t fallback = 0) const;
    double floatArg(std::size_t index, double fallback = 0.0) const;
    std::string stringArg(std::size_t index) const;
    // Missing or OBJECT_SELF (0) resolves to the running script's self.
    std::uint32_t objectArg(std::size_t index) const;
    // As objectArg, but a missing argument is OBJECT_INVALID.
    std::uint32_t objectArgOrInvalid(std::size_t index) const;
    kotor::Vec3 vectorArg(std::size_t index) const;
    std::int64_t engineArg(std::size_t index) const; // 0 when absent.
    std::int64_t functorArg(std::size_t index) const; // -1 when absent.
    bool hasArg(std::size_t index) const;

    static std::vector<script::Value> none() { return {}; }
    static std::vector<script::Value> retInt(std::int64_t value)
    {
        return {script::Value::makeInt(value)};
    }
    static std::vector<script::Value> retFloat(double value)
    {
        return {script::Value::makeFloat(value)};
    }
    static std::vector<script::Value> retString(std::string value)
    {
        return {script::Value::makeString(std::move(value))};
    }
    static std::vector<script::Value> retObject(std::uint32_t value)
    {
        return {script::Value::makeObject(value)};
    }
    static std::vector<script::Value> retEngine(std::int64_t value)
    {
        return {script::Value::makeEngine(value)};
    }
    static std::vector<script::Value> retVector(kotor::Vec3 value)
    {
        return {script::Value::makeFloat(static_cast<double>(value.x)),
                script::Value::makeFloat(static_cast<double>(value.y)),
                script::Value::makeFloat(static_cast<double>(value.z))};
    }
};

// The only door from family files into GameSession's private state.
struct ScriptApi {
    GameSession& session;

    WorldSim& sim() const;
    script::World& world() const;
    kotor::Scene& scene() const;
    std::uint32_t pc() const;
    std::uint32_t contextObject(const std::string& name) const;
    std::uint32_t self() const { return contextObject("self"); }
    const ScriptContext& context() const;

    // Object <-> entity. entityFor returns size_t(-1) for objects without one
    // (the PC, areas, the module, items).
    std::size_t entityFor(std::uint32_t object) const;
    std::uint32_t objectFor(std::size_t entity) const;
    bool isCreature(std::uint32_t object) const; // The PC or a creature entity.
    bool isAlive(std::uint32_t object) const;

    // Position of any object; the PC's lives in GameSession::position_ and these
    // hide the difference. Facing here is radians (entity bearing).
    kotor::Vec3 position(std::uint32_t object) const;
    float facing(std::uint32_t object) const;
    void setPosition(std::uint32_t object, kotor::Vec3 position) const;
    kotor::Vec3 pushDestination(kotor::Vec3 from, kotor::Vec3 target) const;
    void setPosition(std::uint32_t object, kotor::Vec3 position, float facing,
                     bool turnCamera = true) const;

    // Per-object action queue.
    ActorState& actor(std::uint32_t object) const;
    // Appends to the object's queue; drops the action (returning false) when the
    // object is not commandable, as retail does (0057cb10).
    bool enqueue(std::uint32_t object, ActorAction action) const;
    bool enqueueFront(std::uint32_t object, ActorAction action) const;
    void clearQueue(std::uint32_t object) const;
    // One walkmesh step. All scripted movement goes through this one call.
    ActorStep step(std::uint32_t object, kotor::Vec3 target, float speed, float dt,
                   float stopDistance) const;
    float moveSpeed(std::uint32_t object, bool run) const;
    // How close `self` must get to `target`: retail 004ee440 floors fRange by
    // personal space and, for creatures, both bodies.
    float approachRange(std::uint32_t self, std::uint32_t target, float range) const;
    bool hasLineOfSight(std::uint32_t a, std::uint32_t b, bool doors = false, float fromLift = 1.2f,
                        float toLift = 1.2f) const;

    // Events: raiseHook defers to the next event pass and dispatches with the
    // right OBJECT_SELF and context. Logical names are resolved per object kind
    // (UserDefined, Damaged, Attacked, EndRound, Notice, Disturbed, SpellAt,
    // Dialogue, Death); a literal label such as Mod_OnAcquirItem also works.
    void raiseHook(std::uint32_t target, std::string hook, ScriptContext context = {}) const;
    // Runs the hook now. Returns false when the object has no such script.
    bool dispatchHook(std::uint32_t target, const std::string& hook,
                      const ScriptContext& context) const;

    std::optional<script::Value> runScript(const std::string& resref, std::uint32_t self,
                                           const ScriptContext& context) const;
    bool runFunctor(std::int64_t functor, std::uint32_t self) const;
    void dropFunctor(std::int64_t functor) const;

    bool startConversation(std::uint32_t owner, const std::string& resref) const;
    bool dialogueActive() const;
    // The conversation owner and the player side: the creatures retail marks as in a conversation (+0xa88), which
    // the perception passes of 004eb6e0 and 0051b050 skip.
    bool inConversation(std::uint32_t object) const;
    void setDialoguePaused(bool paused) const;
    void setObjectPaused(std::uint32_t object, bool paused) const;

    bool playAnimation(std::size_t entity, const std::string& name, bool loop) const;
    void stopAnimation(std::size_t entity) const;
    std::string animationName(std::int32_t animation) const;
    bool animationLooping(std::int32_t animation) const;
    bool animationFireAndForget(std::int32_t animation) const;
    // Length in seconds of the model's clip, 0 when the object has no model or no such clip.
    float animationSeconds(std::size_t entity, const std::string& name) const;

    // Spawns a creature template as a live, script-visible object.
    std::uint32_t spawnCreature(const std::string& resref, kotor::Vec3 position,
                                float facing) const;
    bool playerStealthed() const;
    std::array<float, 6>* globalLocation(const std::string& name) const;
    void setGlobalLocation(const std::string& name, const std::array<float, 6>& value) const;
    void log(std::string line) const;
    // The mounted install (2DA tables, module IFO).
    kotor::Install& install() const;
};

// ---- world state (ScriptWorldState.cpp) ------------------------------------

// SetGlobalFadeOut / SetGlobalFadeIn: the renderer reads opacity() each frame.
struct FadeState {
    enum class Mode { None, Out, In };
    Mode mode = Mode::None;
    float wait = 0.0f;
    float length = 0.0f;
    float elapsed = 0.0f;
    std::array<float, 3> color{0.0f, 0.0f, 0.0f};
    float opacity = 0.0f; // 0 clear .. 1 solid
    bool active() const { return mode != Mode::None; }
};

// RevealMap: a disc of the area map made visible. radius < 0 reveals the whole map.
struct MapRevealRecord {
    std::string module;
    kotor::Vec3 point;
    std::int32_t radius = -1;
};

// Galaxy map state (planetary.2da rows). Selection is set by the UI or the bot.
constexpr std::size_t kPlanetSlots = 32;
struct GalaxyMapState {
    std::array<bool, kPlanetSlots> available{};
    std::array<bool, kPlanetSlots> selectable{};
    std::int32_t selected = -1;    // GetSelectedPlanet
    std::int32_t highlighted = -1; // ShowGalaxyMap(nPlanet)
    bool open = false;
};

// What a click on a door, placeable or trigger did.
enum class UseOutcome {
    Invalid,    // not a usable object
    OutOfRange, // no walkable path within reach
    Refused,    // plot-protected, destroyed, or the player is not in control
    Locked,     // locked and not opened: OnFailToOpen ran
    Opened,
    Closed,
    Transition, // a module change was started
    Looted,
    Used,
};

// Per-tick drivers, called from GameSession::update.
void tickWorldState(ScriptApi api, float dt);
void advanceFade(ScriptApi api, float dt); // the global fade, which runs on real time (also while paused)
// The world-state family gate, behind --family-test worldstate.
int runWorldStateFamilyTest(GameSession& game);
// The items and stores family gate, behind --family-test items.
int runItemsFamilyTest(GameSession& game);
// The object-queries family gate, behind --family-test objects.
int runObjectsFamilyTest(GameSession& game);
// Shipped minigame modules (MiniGame3D.cpp, ScriptMiniGame.cpp).
void createMiniGame(ScriptApi api);
void startMiniGame(ScriptApi api);
void tickMiniGame(ScriptApi api, float dt);
// The minigame gate, behind --family-test minigame3d.
int runMiniGame3DFamilyTest(GameSession& game);
void tickActors(ScriptApi api, float dt);
void tickEvents(ScriptApi api);
void tickHeartbeats(ScriptApi api, float dt);
// A save-game load: every creature starts its heartbeat and perception clocks now instead of acting at once.
void primeLoadedCreatureClocks(ScriptApi api);
void tickPerception(ScriptApi api, float dt);

// ---- combat and effects (ScriptCombat.cpp, ScriptEffects.cpp) ---------------

// ActorActionKind::Attack and CastSpell, run from the actor's queue. Both return
// what runFrontAction returns: true when another action may run this tick.
bool runAttackAction(ScriptApi api, std::uint32_t self, float dt);
bool runCastAction(ScriptApi api, std::uint32_t self, float dt);
void tickCombat(ScriptApi api, float dt);
void tickScriptEffects(ScriptApi api, float dt);
// The one damage path. Plot, Min1HP, temporary HP and resistances apply here; it
// raises Damaged and routes a kill through onCreatureKilled or the PC death path.
void applyScriptDamage(ScriptApi api, std::uint32_t target, std::int32_t amount,
                       std::int32_t damageType, std::uint32_t attacker);
// Retail reputation bands (0057cb80): enemy <= 10, friend >= 90.
int reputationBetween(ScriptApi api, std::uint32_t source, std::uint32_t target);
bool isEnemy(ScriptApi api, std::uint32_t source, std::uint32_t target);
bool creatureHasPerceived(ScriptApi api, std::uint32_t observer, std::uint32_t target,
                          std::uint8_t bits);
bool isDebilitated(ScriptApi api, std::uint32_t object);
bool isDisablingEffect(std::int32_t type);
bool runCutsceneAttackAction(ScriptApi api, std::uint32_t self, float dt);
// Sum of class levels (ScriptObjects.cpp).
std::int32_t creatureTotalLevel(ScriptApi api, std::uint32_t object);
// retail 005aa570 GetSkillRank (ScriptObjects.cpp): -1 for a non-creature; ranks, key ability, skill effects, feats.
std::int32_t creatureSkillRank(ScriptApi api, std::uint32_t target, std::int32_t skill);
// ActionEquipMostDamagingMelee / Ranged (ScriptItems.cpp).
bool equipMostDamaging(GameSession& session, std::uint32_t creature, bool ranged, bool offHand);
void healCreature(ScriptApi api, std::uint32_t object, std::int32_t amount);
void killCreature(ScriptApi api, std::uint32_t object, std::uint32_t killer);
void resurrectCreature(ScriptApi api, std::uint32_t object);
// A creature that dies leaves combat at once, paused or not (the combat tick does it only when it runs).
void leaveCombatOnDeath(ScriptApi api, std::uint32_t object);
// Weapons out or away with no fight (authoring and captures): the combat state retail's 004f2610 sets, held until
// sheathed. Drawing powers a held lightsaber (hum, power-up sound, powerup clip); sheathing is 004f2610 state 0.
bool setWeaponsDrawn(ScriptApi api, std::uint32_t object, bool drawn);
// retail 004b6da0: downed party members stand up 5 s after no hostile perceives the party.
void tickTempDeathRecovery(ScriptApi api, float dt);
void changeForcePoints(ScriptApi api, std::uint32_t object, std::int32_t delta);
// Sum of arg 0 of every held effect of `type` (arg `arg` for two-argument ones).
std::int32_t effectTotal(ScriptApi api, std::uint32_t object, std::int32_t type,
                         std::size_t arg = 0);
bool hasEffectOfType(ScriptApi api, std::uint32_t object, std::int32_t type);
// Retail 004da910 / 004da990 (OnApplyMovementSpeedIncrease / Decrease) multiply the creature's movement rate
// (+0xa08) by pct/100 (an increase below 100 counts as pct+100) or by 1 - pct/100, each step clamped to
// [0.125, 1.5] by 004ec3b0. The product over the held speed effects, in apply order.
float movementSpeedFactor(ScriptApi api, std::uint32_t object);
// 004f3fe0 case 4: EffectAbilityIncrease sums cap at 20, EffectAbilityDecrease sums cap at 30.
std::int32_t abilityEffectDelta(ScriptApi api, std::uint32_t object, std::int32_t ability);
// Race (RACIAL_TYPE_*) and base ability score of a creature (ScriptObjects.cpp).
std::int32_t creatureRace(ScriptApi api, std::uint32_t object);
std::int32_t creatureBaseAbility(ScriptApi api, std::uint32_t object, std::int32_t ability);
// 005ad0e0: the effect part of armor class, by modifier type. attackerAlignment is 1 neutral, 2 light, 3 dark.
struct AcEffectBonus {
    std::int32_t dodge = 0;
    std::int32_t natural = 0;
    std::int32_t armor = 0;
    std::int32_t shield = 0;
    std::int32_t deflection = 0;
    std::int32_t total() const { return dodge + natural + armor + shield + deflection; }
};
AcEffectBonus acEffectBonus(ScriptApi api, std::uint32_t object, std::int32_t attackerRace,
                            std::int32_t attackerAlignment);
// Retail 004dde40 / 004dde80 (EffectTemporaryForcePoints, type 91) add to and take from a second Force point
// pool (stats +0x126) that counts in the current total and is spent first (005a55c0).
// Retail +0x8ed (005b4880 IsDebilitated reads it): the highest SetState value among the held disabling
// effects (004e1c20), 0 when none. 1 confused, 2 frightened, 3 droid stun, 4 stunned, 5 paralyzed, 6 asleep,
// 7 choked, 8 horrified, 10 whirlwind.
std::int32_t heldCreatureState(ScriptApi api, std::uint32_t object);
// Does the creature (PC sheet or UTC feat list) know feat.2da row `feat`?
bool creatureKnowsFeat(ScriptApi api, std::uint32_t object, std::int32_t feat);
std::int32_t temporaryForce(ScriptApi api, std::uint32_t object);
std::int32_t spendTemporaryForce(ScriptApi api, std::uint32_t object, std::int32_t amount);
// A saving throw as CombatOps rolls it (ScriptCombat.cpp): nonzero on a pass or an immunity return.
std::int32_t rollSavingThrow(ScriptApi api, std::uint32_t object, std::int32_t which, std::int32_t dc,
                             std::int32_t saveType);
// ApplyEffectToObject's core (ScriptEffects.cpp): durationType 1 temporary, 2 permanent.
void applyEffectRecord(ScriptApi api, std::int32_t durationType, std::int64_t id,
                       std::uint32_t target, float duration, std::uint32_t creator,
                       std::int32_t spellId);
// The combat family gate, behind --family-test combat.
int runCombatFamilyTest(GameSession& game);

// ---- ending and presentation (ScriptWorldState.cpp) -------------------------

// EndGame and the credits panel. retail client fields: +0x1a8 pending, +0x374
// timer, +0x1ac show GUI; +0x4b8 credits active (00535570, 00602eb0, 005f4c60).
struct GameEndingState {
    bool pending = false;
    float timer = 0.0f;
    bool showGui = false;
    bool gameOverPanel = false;
    bool ended = false; // The world is torn down; the UI returns to the main menu.
    bool credits = false;
    bool creditsTransparent = false;
    std::vector<std::int32_t> creditPages; // credits.2da strrefs.
    std::size_t creditPage = 0;
    bool creditFadeIn = true; // retail panel +0x5e8
    float creditClock = 0.0f; // retail panel +0x5d8
    float creditOpacity = 0.0f;
    float creditScrollLeft = 0.0f;
};

// UI and cinematic requests scripts make, read by the UI layer and the bot.
struct PresentationState {
    std::int32_t dialogPlaceableCamera = -1;
    bool battleMusic = false;
    std::map<std::string, std::int32_t> roomAnimations; // lower-case room name
    bool returnOption = false; // SetReturnStrref
    std::int32_t returnStrref = 0;
    std::int32_t returnQueryStrref = 0;
    bool tutorialWindowsEnabled = true;
    std::set<std::int32_t> tutorialsShown;
    std::int32_t tutorialPending = -1;
    bool holdFadeInForDialog = false;
    std::int32_t lastBarkStrref = -1;
    std::uint32_t lastBarkSpeaker = script::kObjectInvalid;
    std::uint32_t barkSerial = 0; // one more for every bark, so the bark bubble (Hud) sees a repeat
    bool scriptPaused = false;
    std::int32_t buttonMashCheck = 0;
    float musicVolume = 1.0f;
    std::uint32_t upgradeItem = script::kObjectInvalid;
    bool upgradeScreen = false;
    bool levelUpScreen = false;
    std::int32_t autosaves = 0;
    // PopUpGUIPanel / PopUpDeathGUIPanel (00541320), SetAreaTransitionBMP (00542410), AddJournalWorldEntry (00548640).
    std::int32_t popupPanel = -1;
    bool deathRespawn = true;
    bool deathWaitForHelp = true;
    std::int32_t deathHelpStrref = 0;
    std::string deathHelpText;
    std::int32_t areaTransitionId = 0;
    std::string areaTransitionBmp;
    std::map<std::int32_t, std::pair<std::string, std::string>> worldJournal; // index -> title, text
    struct AreaVisual { std::int32_t effect = 0; kotor::Vec3 position; };
    std::vector<AreaVisual> areaVisuals;
    struct SoundFade { std::uint32_t entity = 0; float start = 1.0f; float length = 0.0f; float left = 0.0f; };
    std::vector<SoundFade> soundFades;
    std::map<std::uint32_t, float> soundFixedVariance;
};

// retail 00602eb0 tear-down plus the credits panel timing. Ticked by tickWorldState.
void tickEnding(ScriptApi api, float dt);
// The ending gate, behind --family-test endgame.
int runEndgameFamilyTest(GameSession& game);
// The gate for the last shipped-script actions, behind --family-test actions.
int runRemainingActionsFamilyTest(GameSession& game);
// The UI-facing options and script actions (ScriptUi.cpp): --family-test ui.
int runUiFamilyTest(GameSession& game);
// Movies, the queue and skip rules, the held world and cutscenes: --family-test cinema.
int runCinemaFamilyTest(GameSession& game);
// Decoders against FFmpeg, mixer output against the source, final-mix noise measures
// (AudioQualityFamily.cpp, --family-test audioquality).
int runAudioQualityFamilyTest(GameSession& game);
// Gameplay sound and visual effects at the mixer and the scene: --family-test sfx.
int runEffectsFamilyTest(GameSession& game);
// --action-coverage: per-action handler status. Returns 0 when every action a shipped
// script uses has a handler or a documented no-op.
int runActionCoverage(GameSession& game, const std::string& corpusDir, const std::string& outPath);

// ---- session state ---------------------------------------------------------

struct WorldSim {
    WorldSim();

    HandlerTable handlers;
    EngineStore engine;
    std::map<std::uint32_t, ActorState> actors;
    std::deque<ScriptEvent> events;
    // Retail's global DAT_00832828: set by ExecuteScript, never restored (00535b70).
    std::int32_t runScriptVar = -1;

    // Set while the current module's area has a MiniGame struct.
    std::shared_ptr<MiniGameWorld> miniGame;
    std::uint32_t miniGameSeed = 1;

    // Combat family. TalentSpell and friends hand out one record per talent.
    std::map<std::pair<std::int32_t, std::int32_t>, std::int64_t> talents;
    std::int32_t partyAiStyle = 0; // Set/GetPartyAIStyle
    std::int32_t stealthXpCurrent = 0;
    std::int32_t stealthXpMax = 0;
    std::int32_t stealthXpDecrement = 0;
    bool stealthXpEnabled = false;
    std::int32_t combatRoundCounter = 0;

    bool journalLoaded = false;
    std::map<std::string, JournalCategory> journal; // Keyed by lower-case tag.
    bool plotLoaded = false;
    std::optional<kotor::TwoDa> plot;

    std::map<std::string, ModuleSnapshot> snapshots;
    std::map<std::uint32_t, script::GameObject> carried;
    std::uint32_t areaObject = script::kObjectInvalid;
    std::uint32_t moduleObject = script::kObjectInvalid;
    std::size_t baseEntityCount = 0;
    std::shared_ptr<const std::vector<std::uint8_t>> baseGit;
    std::vector<double> heartbeatDue;

    int scriptDepth = 0;
    // The retail VM frame count and shared counters of the current outermost run.
    int retailRuns = 0;
    script::VmCounters vmCounters;
    bool executeNested = false; // The next script run is an ExecuteScript inside this one.
    float perceptionTimer = 0.0f;
    // retail 004b6da0 TempDeathUpdate: +0x100d0 scan clock, +0x100d4 unseen clock.
    float tempDeathScan = 0.0f;
    float tempDeathClock = 0.0f;
    std::string pendingLinkedTo;
    std::vector<std::string> pendingMovies;
    bool dialoguePaused = false; // the dialog owner's pause flag (obj+0x50), derived from pausedObjects
    std::set<std::uint32_t> pausedObjects; // objects whose pause flag is set (0052d330 writes the script's OBJECT_SELF)
    std::uint32_t dialoguePauseOwner = 0; // the actor whose queue ran the ActionPauseConversation
    bool noStartLink = false;
    bool restoringSave = false;

    std::map<std::string, script::ProgramPtr> decoded;
    std::map<std::string, std::vector<std::uint8_t>> injectedScripts;

    GameEndingState ending;
    PresentationState presentation;

    // World-state family. Cutscene and UI state lives here, not in the renderer.
    FadeState fade;
    std::map<std::int32_t, std::string> customTokens; // SetCustomToken
    GalaxyMapState galaxy;
    std::set<std::string> mapPinsEnabled;              // lower-case waypoint tags
    std::vector<MapRevealRecord> mapReveals;
    float noClicksRemaining = 0.0f;                    // NoClicksFor
    bool restrictMode = false;                         // SetPlayerRestrictMode
    float restrictHeld = 0.0f;                         // seconds restrictMode has been on
    bool areaUnescapable = false;                      // SetAreaUnescapable
    std::int32_t cameraMode = 0;                       // SetCameraMode
    std::set<std::uint32_t> listening;                 // SetListening
    std::map<std::uint32_t, std::vector<std::pair<std::string, std::int32_t>>> listenPatterns;
    std::set<std::uint32_t> lockOrientation;           // SetLockOrientationInDialog
    float cameraFacing = 0.0f;                         // SetCameraFacing, degrees
    bool cameraFacingSet = false;
    float trapScanTimer = 0.0f;                        // passive trap detection cadence

    // Game clock (ScriptObjects.cpp). Time of day is `clockBaseMs` plus the world
    // time in milliseconds, modulo a day of 24 * clockMinPerHour * 60000 ms: retail's
    // clock counts real minutes per game hour (Mod_MinPerHour).
    bool clockReady = false;
    double clockBaseMs = 0.0;
    std::int32_t clockMinPerHour = 2;
    std::int32_t clockDawnHour = 0;
    std::int32_t clockDuskHour = 0;
    std::string clockModule; // The module whose IFO supplied the dawn and dusk hours.
};

} // namespace ke
