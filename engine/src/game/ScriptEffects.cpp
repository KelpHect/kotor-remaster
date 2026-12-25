// Effect*, ApplyEffect*, removal and iteration. An effect is an EffectData record;
// instant kinds act once on apply, the rest are held on the target's ActorState
// (AppliedEffect) and read by the calculators in ScriptCombat.cpp.
#include "game/ScriptHost.h"

#include "game/GameSession.h"
#include "core/Log.h"

#include <algorithm>
#include <cstdlib>
#include <cmath>
#include <map>
#include <optional>

namespace ke {

namespace {

using Cells = std::optional<std::vector<script::Value>>;

// nwscript EFFECT_TYPE_* values where one exists. Retail's GetEffectType (170)
// maps its internal kinds to these; constructors without a public constant use
// internal kinds above kLastPublicEffect and read back as EFFECT_TYPE_INVALIDEFFECT.
constexpr std::int32_t kLastPublicEffect = 78;

const std::map<std::uint16_t, std::int32_t>& constructorTypes()
{
    static const std::map<std::uint16_t, std::int32_t> types = {
        {51, 74},   // EffectAssuredHit
        {78, effect::kHeal},
        {79, effect::kDamage},
        {80, 38},   // EffectAbilityIncrease
        {81, 1},    // EffectDamageResistance
        {82, 14},   // EffectResurrection
        {115, 46},  // EffectACIncrease
        {117, 50},  // EffectSavingThrowIncrease
        {118, 40},  // EffectAttackIncrease
        {119, 7},   // EffectDamageReduction
        {120, 42},  // EffectDamageIncrease
        {130, 11},  // EffectEntangle
        {133, effect::kDeath},
        {134, effect::kKnockdown},
        {148, 27},  // EffectParalyze
        {149, 73},  // EffectSpellImmunity
        {153, 77},  // EffectForceJump
        {154, 30},  // EffectSleep
        {156, effect::kTemporaryForce},
        {157, 24},  // EffectConfused
        {158, 25},  // EffectFrightened
        {159, effect::kChoke},
        {161, 29},  // EffectStunned
        {164, 3},   // EffectRegenerate
        {165, 48},  // EffectMovementSpeedIncrease
        {171, 20},  // EffectAreaOfEffect
        {180, 75},  // EffectVisualEffect
        {207, 21},  // EffectBeam
        {212, 52},  // EffectForceResistanceIncrease
        {224, effect::kBodyFuel},
        {250, 31},  // EffectPoison
        {252, 78},  // EffectAssuredDeflection
        {269, effect::kForcePushTargeted},
        {270, 36},  // EffectHaste
        {273, 15},  // EffectImmunity
        {275, 44},  // EffectDamageImmunityIncrease
        {314, 9},   // EffectTemporaryHitpoints
        {351, 54},  // EffectSkillIncrease
        {372, effect::kDamageForce},
        {373, effect::kHealForce},
        {387, effect::kDyingHitPoints},
        {391, effect::kDroidStun},
        {392, effect::kForcePushed},
        {402, effect::kForceResisted},
        {420, effect::kForceFizzle},
        {446, 39},  // EffectAbilityDecrease
        {447, 41},  // EffectAttackDecrease
        {448, 43},  // EffectDamageDecrease
        {449, 45},  // EffectDamageImmunityDecrease
        {450, 47},  // EffectACDecrease
        {451, 49},  // EffectMovementSpeedDecrease
        {452, 51},  // EffectSavingThrowDecrease
        {453, 55},  // EffectSkillDecrease
        {454, 53},  // EffectForceResistanceDecrease
        {457, 56},  // EffectInvisibility
        {458, 72},  // EffectConcealment
        {459, effect::kForceShield},
        {460, 59},  // EffectDispelMagicAll
        {463, 62},  // EffectDisguise
        {465, 64},  // EffectTrueSeeing
        {466, 65},  // EffectSeeInvisible
        {467, 66},  // EffectTimeStop
        {469, effect::kDeflectionIncrease},
        {470, effect::kDeflectionDecrease},
        {471, effect::kHorrified},
        {472, 68},  // EffectSpellLevelAbsorption
        {473, 69},  // EffectDispelMagicBest
        {477, 71},  // EffectMissChance
        {485, effect::kModifyAttacks},
        {487, effect::kDamageShield},
        {675, effect::kForceDrain},
        {676, effect::kPsychicStatic},
        {702, 76},  // EffectLightsaberThrow
        {703, effect::kWhirlwind},
        {754, effect::kCutsceneHorrified},
        {755, effect::kCutsceneParalyze},
        {756, effect::kCutsceneStunned},
    };
    return types;
}

Cells makeEffect(ActionCall& call)
{
    EffectData data;
    const auto& types = constructorTypes();
    const auto it = types.find(call.id);
    data.type = it != types.end() ? it->second : 0;
    data.args.reserve(call.args.size());
    for (const std::vector<script::Value>& arg : call.args) {
        if (!arg.empty()) {
            data.args.push_back(arg.front());
        }
    }
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(data)));
}

std::int32_t argInt(const EffectData& data, std::size_t index, std::int32_t fallback = 0)
{
    return index < data.args.size() ? static_cast<std::int32_t>(data.args[index].asInt())
                                    : fallback;
}

// Held effects whose record matches, plus what it links to.
void removeEffectRecord(ScriptApi api, std::uint32_t target, std::int64_t id)
{
    std::erase_if(api.actor(target).effects,
                  [&](const AppliedEffect& held) { return held.effect == id; });
    if (const EffectData* data = api.sim().engine.get<EffectData>(id); data != nullptr) {
        const std::vector<std::int64_t> links = data->links;
        for (const std::int64_t link : links) {
            removeEffectRecord(api, target, link);
        }
    }
}

// Dispel: spell-made effects are the magical ones scripts can strip.
void dispelEffects(ScriptApi api, std::uint32_t target, bool best)
{
    std::vector<AppliedEffect>& held = api.actor(target).effects;
    for (auto it = held.begin(); it != held.end();) {
        if (it->spellId >= 0) {
            it = held.erase(it);
            if (best) {
                return;
            }
        } else {
            ++it;
        }
    }
}

void applyEffect(ScriptApi api, std::int32_t durationType, std::int64_t id, std::uint32_t target,
                 float duration, std::uint32_t creator, std::int32_t spellId);

// SetState value (retail 004e1c20 slot 0) of a held effect type; 0 for any other effect. The cutscene variants
// (754 to 756) set the same states with their checks skipped (slot 1).
std::int32_t stateValueOf(std::int32_t type)
{
    switch (type) {
    case 24: return 1;                           // Confused
    case 25: return 2;                           // Frightened
    case effect::kDroidStun: return 3;
    case 29: return 4;                           // Stunned
    case 27: return 5;                           // Paralyze
    case 30: return 6;                           // Sleep
    case effect::kChoke: return 7;
    case effect::kHorrified: return 8;
    case effect::kWhirlwind: return 10;
    case effect::kCutsceneHorrified: return 8;
    case effect::kCutsceneParalyze: return 5;
    case effect::kCutsceneStunned: return 4;
    default: return 0;
    }
}

bool holdsImmunityKind(ScriptApi api, std::uint32_t object, std::int32_t immunity)
{
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type != 15) {
            continue;
        }
        const EffectData* data = api.sim().engine.get<EffectData>(held.effect);
        if (data != nullptr && !data->args.empty() && data->args.front().asInt() == immunity) {
            return true;
        }
    }
    return false;
}

const kotor::TwoDa* forceShieldsTable(ScriptApi api)
{
    static std::optional<kotor::TwoDa> table;
    static bool tried = false;
    if (!tried) {
        tried = true;
        try {
            auto data = api.install().find("forceshields", 2017);
            if (data.has_value()) {
                table = kotor::TwoDa::parse(std::move(*data), "forceshields");
            }
        } catch (const kotor::FormatError&) {
            table.reset();
        }
    }
    return table.has_value() ? &*table : nullptr;
}

std::int32_t tableInt(const kotor::TwoDa& table, std::size_t row, const char* column)
{
    const int index = table.columnIndex(column);
    if (index < 0) {
        return 0;
    }
    const std::string text = table.cell(row, static_cast<std::size_t>(index));
    return text.empty() || text == "****" ? 0 : std::atoi(text.c_str());
}

// Effects retail derives from another one (Haste 004dba50 family, Entangle 004d9720): same duration, creator, spell.
void applyDerived(ScriptApi api, std::int32_t durationType, float duration, std::uint32_t target,
                  std::uint32_t creator, std::int32_t spellId, std::int32_t type,
                  const std::vector<std::int64_t>& values)
{
    EffectData derived;
    derived.type = type;
    for (const std::int64_t value : values) {
        derived.args.push_back(script::Value::makeInt(value));
    }
    const std::int64_t id = api.sim().engine.add(std::move(derived));
    applyEffect(api, durationType, id, target, duration, creator, spellId);
}

const kotor::TwoDa* poisonTable(ScriptApi api)
{
    static std::optional<kotor::TwoDa> table;
    static bool tried = false;
    if (!tried) {
        tried = true;
        try {
            auto data = api.install().find("poison", 2017);
            if (data.has_value()) {
                table = kotor::TwoDa::parse(std::move(*data), "poison");
            }
        } catch (const kotor::FormatError&) {
            table.reset();
        }
    }
    return table.has_value() ? &*table : nullptr;
}

std::int32_t tableInt(const kotor::TwoDa& table, std::size_t row, const char* column);

// Retail 004ee770 (called from OnApplyPoison 004db320 and the effect update 004d1730 case 35): one poison
// tick. HP damage as damage type 0x2000, Force point loss, and a temporary ability decrease of
// n * DAM_<ability> that lasts DURATION - PERIOD * (n - 1) seconds. n counts the ticks from 1.
void poisonTick(ScriptApi api, std::uint32_t target, std::int32_t row, std::int32_t n, std::uint32_t creator)
{
    const kotor::TwoDa* table = poisonTable(api);
    if (table == nullptr || row < 0 || static_cast<std::size_t>(row) >= table->rowCount()) {
        return;
    }
    const std::size_t index = static_cast<std::size_t>(row);
    const std::int32_t hp = tableInt(*table, index, "dam_hp");
    const std::int32_t fp = tableInt(*table, index, "dam_fp");
    const std::int32_t duration = tableInt(*table, index, "duration");
    const std::int32_t period = tableInt(*table, index, "period");
    if (hp > 0) {
        applyScriptDamage(api, target, hp, 0x2000, creator);
    }
    if (fp > 0 && api.isAlive(target)) {
        changeForcePoints(api, target, -fp);
    }
    const std::int32_t abilityTime = duration - period * (n - 1);
    static const char* const kColumns[6] = {"dam_str", "dam_dex", "dam_con", "dam_int", "dam_wis", "dam_chr"};
    for (std::int32_t ability = 0; ability < 6; ++ability) {
        const std::int32_t amount = tableInt(*table, index, kColumns[ability]);
        if (amount > 0 && abilityTime > 0 && api.isAlive(target)) {
            applyDerived(api, 1, static_cast<float>(abilityTime), target, creator, -1, 39, {ability, n * amount});
        }
    }
}

// Retail OnApplyForceShield (004df540): row nShield of forceshields.2da yields a visual effect (the
// Appearance_NN column that matches the wearer's appearance picks VisualEffect_NN, else VisualEffectDef)
// and a damage-resistance style effect (type 2) with slots DamageFlags, Resistance, Amount, VulnerFlags.
// It is held as the EffectDamageResistance record (flags, per-hit resistance, pool).
void applyForceShield(ScriptApi api, std::int32_t durationType, const EffectData& data, std::uint32_t target,
                      float duration, std::uint32_t creator, std::int32_t spellId)
{
    const kotor::TwoDa* table = forceShieldsTable(api);
    const std::int32_t row = argInt(data, 0);
    if (table == nullptr || row < 0 || static_cast<std::size_t>(row) >= table->rowCount()) {
        return;
    }
    const std::size_t index = static_cast<std::size_t>(row);
    EffectData resist;
    resist.type = 1;
    resist.subType = 16;
    resist.args.push_back(script::Value::makeInt(tableInt(*table, index, "damageflags")));
    resist.args.push_back(script::Value::makeInt(tableInt(*table, index, "resistance")));
    resist.args.push_back(script::Value::makeInt(tableInt(*table, index, "amount")));
    resist.args.push_back(script::Value::makeInt(tableInt(*table, index, "vulnerflags")));
    const std::int64_t resistId = api.sim().engine.add(std::move(resist));
    applyEffect(api, durationType, resistId, target, duration, creator, spellId);
    // The bubble: the creature's appearance selects the visual.
    if (api.isCreature(target)) {
        std::int32_t appearance = -1;
        if (target == api.pc()) {
            appearance = static_cast<std::int32_t>(api.session.playerAppearance());
        } else if (const std::size_t entity = api.entityFor(target); entity != static_cast<std::size_t>(-1)) {
            appearance = static_cast<std::int32_t>(api.scene().entities[entity].appearance);
        }
        std::int32_t vfx = tableInt(*table, index, "visualeffectdef");
        for (const char* suffix : {"01", "02", "03", "04"}) {
            const int column = table->columnIndex(std::string("appearance_") + suffix);
            if (column >= 0) {
                const std::string text = table->cell(index, static_cast<std::size_t>(column));
                if (!text.empty() && text != "****" && std::atoi(text.c_str()) == appearance) {
                    vfx = tableInt(*table, index, (std::string("visualeffect_") + suffix).c_str());
                    break;
                }
            }
        }
        if (vfx > 0) {
            EffectDirector::Spawn request;
            request.vfx = vfx;
            request.target = api.session.bodyOfObject(target);
            request.targetObject = target;
            request.temporary = durationType == 1;
            request.seconds = duration;
            request.permanent = durationType == 2;
            request.ownerEffect = (durationType == 1 || durationType == 2) ? resistId : 0;
            api.session.effects().spawn(request);
        }
    }
}

void applyEffect(ScriptApi api, std::int32_t durationType, std::int64_t id, std::uint32_t target,
                 float duration, std::uint32_t creator, std::int32_t spellId)
{
    const EffectData* found = api.sim().engine.get<EffectData>(id);
    if (found == nullptr || target == script::kObjectInvalid) {
        return;
    }
    // Copy: an effect script can add store records, and a damage path runs scripts.
    const EffectData data = *found;
    if (script::aiTraceEnabled() && isDisablingEffect(data.type)) {
        logInfo("FXAPPLY type " + std::to_string(data.type) + " durationType " + std::to_string(durationType)
                + " seconds " + std::to_string(duration) + " target " + std::to_string(target) + " creator "
                + std::to_string(creator) + " spell " + std::to_string(spellId) + " at " + std::to_string(api.session.elapsedSeconds()));
    }
    for (const std::int64_t link : data.links) {
        applyEffect(api, durationType, link, target, duration, creator, spellId);
    }
    const bool creature = api.isCreature(target);
    // Retail effect handlers return early on a dead target (004dfa40, 004e0ac0);
    // resurrection is the one that needs it.
    if (!api.isAlive(target) && data.type != 14) {
        return;
    }
    if (creature && stateValueOf(data.type) != 0) {
        // OnApplySetState 004e1c20: the target's immunity (and, for stun, paralysis and fear, the Force immunity
        // feats 99, 100 and 98) cancels the effect; the cutscene variants skip the checks.
        const std::int32_t state = stateValueOf(data.type);
        const bool cutscene = data.type >= effect::kCutsceneHorrified && data.type <= effect::kCutsceneStunned;
        if (!cutscene) {
            bool blocked = false;
            switch (state) {
            case 1: blocked = holdsImmunityKind(api, target, 16); break;
            case 2: blocked = holdsImmunityKind(api, target, 4); break;
            case 4:
                blocked = holdsImmunityKind(api, target, 12) || creatureKnowsFeat(api, target, 99)
                    || creatureKnowsFeat(api, target, 100);
                break;
            case 5:
                blocked = holdsImmunityKind(api, target, 6) || creatureKnowsFeat(api, target, 100);
                break;
            case 6: blocked = holdsImmunityKind(api, target, 13); break;
            case 8: blocked = creatureKnowsFeat(api, target, 98); break;
            default: break;
            }
            if (blocked) {
                return;
            }
        }
        // The state's companion effects (004da330): frightened and droid stun drop every save by 2, droid stun
        // and stun play their visual for as long as the state lasts.
        if (durationType == 1 || durationType == 2) {
            if (state == 2 || state == 3) {
                applyDerived(api, durationType, duration, target, creator, spellId, 51, {0, 2});
            }
            if (state == 3) {
                applyDerived(api, durationType, duration, target, creator, spellId, 75, {1007});
            } else if (state == 4) {
                applyDerived(api, durationType, duration, target, creator, spellId, 75, {2002});
            }
        }
    }
    std::int32_t poisonRow = -1;
    float poisonPeriod = 0.0f;
    if (data.type == 31 && creature) {
        // OnApplyPoison 004db320: a poison-immune target takes nothing; otherwise a Fortitude save against
        // poison.2da DC_SAVE (save type 12) stops it; a failed save holds the effect for DURATION seconds and
        // sends sound-set enum 0x1c (the first tick runs at once, below).
        const kotor::TwoDa* table = poisonTable(api);
        poisonRow = argInt(data, 0);
        if (holdsImmunityKind(api, target, 2)) {
            return;
        }
        if (table != nullptr && poisonRow >= 0 && static_cast<std::size_t>(poisonRow) < table->rowCount()) {
            const std::size_t row = static_cast<std::size_t>(poisonRow);
            if (rollSavingThrow(api, target, 1, tableInt(*table, row, "dc_save"), 12) != 0) {
                return;
            }
            duration = static_cast<float>(tableInt(*table, row, "duration"));
            poisonPeriod = static_cast<float>(tableInt(*table, row, "period"));
            durationType = 1;
        } else {
            poisonRow = -1;
        }
        const std::size_t poisoned = api.entityFor(target);
        if (poisoned != static_cast<std::size_t>(-1)) {
            api.session.effects().speak(poisoned, 27, EffectDirector::VoiceKind::Broadcast);
        }
    }
    if (data.type == 11 && creature) {
        // OnApplyEntangle 004d9720: an IMMUNITY_TYPE_ENTANGLE (10) creature takes nothing; otherwise it stops
        // acting and gets an attack decrease of 2 and a Dexterity decrease of 4 with the effect; its move
        // mask loses bit 2 (here movementSpeedFactor is 0 while the effect is held).
        if (holdsImmunityKind(api, target, 10)) {
            return;
        }
        if (durationType == 1 || durationType == 2) {
            applyDerived(api, durationType, duration, target, creator, spellId, 41, {2, 0});
            applyDerived(api, durationType, duration, target, creator, spellId, 39, {1, 4});
        }
    }
    if (data.type == 36 && creature && (durationType == 1 || durationType == 2)) {
        // Haste: OnApply 004db8f0 (state 41) adds a movement speed increase of 150 and a +4 dodge AC bonus.
        applyDerived(api, durationType, duration, target, creator, spellId, 48, {150});
        applyDerived(api, durationType, duration, target, creator, spellId, 46, {4, 0, 8199});
    }
    // EffectForcePushed 392 and EffectForcePushTargeted 269 build the same retail effect (type 60,
    // 0x5349f0 / 0x534ab0); OnApply 004e3800 pushes the target `5.0` m (float 3 is never set, 0 means 5) along
    // the line from the creator (or the location) through the target, with the facing turned to the origin,
    // clipped by a walkmesh trace unless the targeted effect's nIgnoreTestDirectLine is set, and the creature
    // then slides at 25 m/s (51c0d0). The debilitation is the SetState(9) the same handler applies.
    if ((data.type == effect::kForcePushed || data.type == effect::kForcePushTargeted) && creature) {
        const std::size_t pushed = api.entityFor(target);
        std::optional<kotor::Vec3> origin;
        if (data.type == effect::kForcePushTargeted && !data.args.empty()) {
            if (const LocationData* where = api.sim().engine.get<LocationData>(data.args[0].asInt())) {
                origin = where->position;
            }
        } else if (creator != script::kObjectInvalid && api.world().get(creator) != nullptr) {
            origin = api.position(creator);
        }
        if (origin.has_value() && (pushed != static_cast<std::size_t>(-1) || target == api.pc())) {
            const kotor::Vec3 at = api.position(target);
            kotor::Vec3 away{at.x - origin->x, at.y - origin->y, at.z - origin->z};
            const float length = std::sqrt(away.x * away.x + away.y * away.y + away.z * away.z);
            if (length > 1.0e-4f) {
                constexpr float kPushDistance = 5.0f;
                away = {away.x / length, away.y / length, away.z / length};
                ActorState& state = api.actor(target);
                state.push.active = true;
                state.push.dest = {at.x + away.x * kPushDistance, at.y + away.y * kPushDistance, at.z};
                const bool ignoreLine = data.type == effect::kForcePushTargeted && data.args.size() > 1
                    && data.args[1].asInt() != 0;
                if (!ignoreLine) {
                    state.push.dest = api.pushDestination(at, state.push.dest);
                }
                api.setPosition(target, at, std::atan2(-away.y, -away.x), false);
            }
        }
    }
    if (data.type == 75) { // EffectVisualEffect: the model and its sounds come from game/Effects.cpp
        EffectDirector::Spawn request;
        request.vfx = argInt(data, 0);
        request.target = api.session.bodyOfObject(target); // the PC is its avatar body
        request.targetObject = target;
        request.temporary = durationType == 1;
        request.seconds = duration;
        request.permanent = durationType == 2;
        request.ownerEffect = (durationType == 1 || durationType == 2) ? id : 0;
        api.session.effects().spawn(request);
    }
    if (data.type == 21) { // EffectBeam(nBeam, oEffector, nBodyPart, bMiss), retail ACT_207 00531260
        EffectDirector::Spawn request;
        request.vfx = argInt(data, 0);
        request.target = api.session.bodyOfObject(target); // the PC is its avatar body
        request.targetObject = target;
        request.temporary = durationType == 1;
        request.seconds = duration;
        request.permanent = durationType == 2;
        request.ownerEffect = (durationType == 1 || durationType == 2) ? id : 0;
        if (data.args.size() > 1) {
            request.beamSource = api.session.bodyOfObject(static_cast<std::uint32_t>(data.args[1].integer));
        }
        // BODY_NODE_* in nwscript.nss. A missing beam (bMiss) still ends on the target here.
        static constexpr const char* kNodes[] = {"handconjure", "impact", "headconjure", "lhand", "rhand"};
        const std::int32_t part = argInt(data, 2);
        request.beamNode = part >= 0 && part < 5 ? kNodes[part] : "rhand";
        api.session.effects().spawn(request);
    }
    switch (data.type) {
    case effect::kHeal:
        if (creature) {
            healCreature(api, target, argInt(data, 0));
        }
        return;
    case effect::kDamage: // retail 004dfa40
        applyScriptDamage(api, target, argInt(data, 0), argInt(data, 1, 8), creator);
        return;
    case effect::kDeath: // retail 004e0ac0
        if (creature) {
            killCreature(api, target, creator);
        }
        return;
    case 14:
        if (creature) {
            resurrectCreature(api, target);
        }
        return;
    case effect::kHealForce:
        if (creature) {
            changeForcePoints(api, target, argInt(data, 0));
        }
        return;
    case effect::kDamageForce:
    case effect::kForceDrain:
        if (creature) {
            changeForcePoints(api, target, -argInt(data, 0));
        }
        return;
    case effect::kForceShield: // retail 00532690 builds it, OnApplyForceShield 004df540 reads forceshields.2da
        if (creature) {
            applyForceShield(api, durationType, data, target, duration, creator, spellId);
        }
        return;
    case 49: // OnApplyMovementSpeedDecrease 004da990 stops at once on an IMMUNITY_TYPE_MOVEMENT_SPEED_DECREASE (24)
        if (holdsImmunityKind(api, target, 24)) {
            return;
        }
        break;
    case 59: // EffectDispelMagicAll
        dispelEffects(api, target, false);
        return;
    case 69: // EffectDispelMagicBest
        dispelEffects(api, target, true);
        return;
    default:
        break;
    }
    if (durationType != 1 && durationType != 2) {
        return; // An instant application of a held kind leaves nothing behind.
    }
    AppliedEffect held;
    held.effect = id;
    held.type = data.type;
    held.durationType = durationType;
    held.remaining = duration;
    held.creator = creator;
    held.spellId = spellId;
    if (data.type == 3 && data.args.size() > 1) { // EffectRegenerate(nAmount, fInterval)
        held.interval = static_cast<float>(data.args[1].asFloat());
    }
    if (data.type == effect::kTemporaryForce) { // retail 004dde40: the amount joins the temporary pool
        held.pool = argInt(data, 0);
    }
    if (poisonRow >= 0) {
        held.pool = 2; // the next tick number (the first runs below)
        held.interval = poisonPeriod;
    }
    if (data.type == 9) { // Temporary hit points absorb until spent. retail 004f3830
        held.pool = argInt(data, 0);
    }
    if (data.type == 1) { // EffectDamageResistance(nType, nAmount, nLimit)
        held.pool = argInt(data, 2);
    }
    if (data.type == 7) { // EffectDamageReduction(nAmount, nPower, nLimit)
        held.pool = argInt(data, 2);
    }
    if (creature && isDisablingEffect(data.type)) {
        // A disabled creature stops what it was doing. retail 004ccd80 from 00503e40.
        ActorCombat& combat = api.actor(target).combat;
        combat.roundActive = false;
    }
    api.actor(target).effects.push_back(held);
    if (poisonRow >= 0) {
        poisonTick(api, target, poisonRow, 1, creator);
    }
}

std::int32_t currentSpellId(ScriptApi api)
{
    const ScriptContext& context = api.context();
    const auto it = context.find("spellId");
    return it != context.end() ? static_cast<std::int32_t>(it->second) : -1;
}

// ACT_220 ApplyEffectToObject(nDurationType, eEffect, oTarget, fDuration)
Cells applyEffectToObject(ActionCall& call)
{
    const std::int64_t id = call.engineArg(1);
    if (call.api().sim().engine.get<EffectData>(id) == nullptr) {
        return std::nullopt; // A legacy runtime tag, not a store record.
    }
    applyEffect(call.api(), static_cast<std::int32_t>(call.intArg(0)), id, call.objectArg(2),
                static_cast<float>(call.floatArg(3)), call.self(), currentSpellId(call.api()));
    return ActionCall::none();
}

// ACT_216 ApplyEffectAtLocation. Only a visual effect does anything here; an area of effect
// would need a persistent object, which is a stated gap.
Cells applyEffectAtLocation(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(1));
    if (data == nullptr) {
        return std::nullopt;
    }
    if (data->type == 20) {
        call.api().log("ApplyEffectAtLocation: area of effect not simulated");
    }
    if (data->type == 75) { // EffectVisualEffect at a place: a fire-and-forget model
        if (const LocationData* location = call.api().sim().engine.get<LocationData>(call.engineArg(2))) {
            EffectDirector::Spawn request;
            request.vfx = argInt(*data, 0);
            request.place = location->position;
            request.placeBearing = location->facing * 0.0174532925f;
            const std::int32_t kind = static_cast<std::int32_t>(call.intArg(0));
            request.temporary = kind == 1;
            request.seconds = static_cast<float>(call.floatArg(3));
            request.permanent = kind == 2;
            call.api().session.effects().spawn(request);
        }
    }
    return ActionCall::none();
}

Cells getFirstEffect(ActionCall& call)
{
    ActorState& actor = call.api().actor(call.objectArg(0));
    actor.effectCursor = 0;
    return ActionCall::retEngine(actor.effects.empty() ? 0 : actor.effects.front().effect);
}

Cells getNextEffect(ActionCall& call)
{
    ActorState& actor = call.api().actor(call.objectArg(0));
    ++actor.effectCursor;
    return ActionCall::retEngine(actor.effectCursor < actor.effects.size()
                                     ? actor.effects[actor.effectCursor].effect
                                     : 0);
}

Cells removeEffect(ActionCall& call)
{
    const std::uint32_t target = call.objectArg(0);
    const std::int64_t id = call.engineArg(1);
    if (call.api().sim().engine.get<EffectData>(id) == nullptr) {
        return ActionCall::none();
    }
    ActorState& actor = call.api().actor(target);
    const auto first = std::find_if(actor.effects.begin(), actor.effects.end(),
                                    [&](const AppliedEffect& held) { return held.effect == id; });
    const std::size_t removedAt = static_cast<std::size_t>(first - actor.effects.begin());
    removeEffectRecord(call.api(), target, id);
    // The usual walk removes and carries on with GetNextEffect: step back so the
    // element that slid into this slot is not skipped.
    if (removedAt <= actor.effectCursor && actor.effectCursor > 0) {
        --actor.effectCursor;
    }
    return ActionCall::none();
}

Cells getIsEffectValid(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().engine.get<EffectData>(call.engineArg(0)) != nullptr
                                  ? 1
                                  : 0);
}

Cells getEffectType(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    return ActionCall::retInt(data != nullptr && data->type <= kLastPublicEffect ? data->type : 0);
}

const AppliedEffect* findHeld(ScriptApi api, std::int64_t id)
{
    for (const auto& [object, actor] : api.sim().actors) {
        for (const AppliedEffect& held : actor.effects) {
            if (held.effect == id) {
                return &held;
            }
        }
    }
    return nullptr;
}

Cells getEffectDurationType(ActionCall& call)
{
    const AppliedEffect* held = findHeld(call.api(), call.engineArg(0));
    return ActionCall::retInt(held != nullptr ? held->durationType : 0);
}

Cells getEffectCreator(ActionCall& call)
{
    const AppliedEffect* held = findHeld(call.api(), call.engineArg(0));
    return ActionCall::retObject(held != nullptr ? held->creator : script::kObjectInvalid);
}

Cells getEffectSpellId(ActionCall& call)
{
    const AppliedEffect* held = findHeld(call.api(), call.engineArg(0));
    return ActionCall::retInt(held != nullptr ? held->spellId : -1);
}

Cells getEffectSubType(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    return ActionCall::retInt(data != nullptr ? data->subType : 0);
}

// MagicalEffect, SupernaturalEffect, ExtraordinaryEffect: nss SUBTYPE_* values.
template <std::int32_t SubType>
Cells setSubType(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    if (data == nullptr) {
        return ActionCall::retEngine(call.engineArg(0));
    }
    EffectData copy = *data;
    copy.subType = SubType;
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(copy)));
}

// VersusTrapEffect: the condition is kept out of the resolver (stated gap); the effect stands.
Cells passEffect(ActionCall& call)
{
    return ActionCall::retEngine(call.engineArg(0));
}

// VersusAlignmentEffect(eEffect, nLawChaos, nGoodEvil) and VersusRacialTypeEffect(eEffect, nRacialType):
// 005ad0e0 compares the effect's slots [4] and [2] with the attacker's alignment group and race.
Cells versusAlignment(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    if (data == nullptr) {
        return ActionCall::retEngine(call.engineArg(0));
    }
    EffectData copy = *data;
    copy.versusAlignment = static_cast<std::int32_t>(call.intArg(2));
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(copy)));
}

Cells versusRacial(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    if (data == nullptr) {
        return ActionCall::retEngine(call.engineArg(0));
    }
    EffectData copy = *data;
    copy.versusRace = static_cast<std::int32_t>(call.intArg(1));
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(copy)));
}

// ACT_199 EffectLinkEffects(eChild, eParent)
Cells linkEffects(ActionCall& call)
{
    const EffectData* parent = call.api().sim().engine.get<EffectData>(call.engineArg(1));
    if (parent == nullptr) {
        return ActionCall::retEngine(0);
    }
    EffectData copy = *parent;
    copy.links.push_back(call.engineArg(0));
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(copy)));
}

// ACT_552 SetEffectIcon: a UI hint, kept as data.
Cells setEffectIcon(ActionCall& call)
{
    const EffectData* data = call.api().sim().engine.get<EffectData>(call.engineArg(0));
    if (data == nullptr) {
        return ActionCall::retEngine(0);
    }
    EffectData copy = *data;
    copy.icon = static_cast<std::int32_t>(call.intArg(1));
    return ActionCall::retEngine(call.api().sim().engine.add(std::move(copy)));
}

Cells clearAllEffects(ActionCall& call)
{
    ActorState& actor = call.api().actor(call.self());
    actor.effects.clear();
    actor.effectCursor = 0;
    return ActionCall::none();
}

// ACT_304 GetHasSpellEffect. A held effect, or the PC/entity Force stack.
Cells getHasSpellEffect(ActionCall& call)
{
    const std::int32_t spell = static_cast<std::int32_t>(call.intArg(0));
    const std::uint32_t object = call.objectArg(1);
    ScriptApi api = call.api();
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.spellId == spell) {
            return ActionCall::retInt(1);
        }
    }
    const std::size_t index = api.entityFor(object);
    if (index != static_cast<std::size_t>(-1)) {
        for (const kotor::ActiveEffect& active : api.scene().entities[index].effects) {
            if (active.spellId == spell && active.remaining > 0.0f) {
                return ActionCall::retInt(1);
            }
        }
        return ActionCall::retInt(0);
    }
    return object == api.pc() ? Cells{std::nullopt} : ActionCall::retInt(0);
}

} // namespace

void applyEffectRecord(ScriptApi api, std::int32_t durationType, std::int64_t id,
                       std::uint32_t target, float duration, std::uint32_t creator,
                       std::int32_t spellId)
{
    applyEffect(api, durationType, id, target, duration, creator, spellId);
}

// retail 005b4880 IsDebilitated reads creature +0x8ed, which only OnApplySetState (004e1c20) raises.
// The SetState constructors (005313f0, 00534810, 00534c20, 00534e90, 005351e0) are Confused 1,
// Frightened 2, DroidStun 3, Stunned 4, Paralyze 5, Sleep 6, Choke 7, Horrified 8, WhirlWind 10 and
// the cutscene stun/paralyze/horrified. Entangle (130) builds its own effect type (0x7466c4) and
// does not debilitate. Knockdown and Force push keep their engine handlers (not traced to +0x8ed).
bool isDisablingEffect(std::int32_t type)
{
    switch (type) {
    case effect::kWhirlwind:
    case 24: // Confused
    case 25: // Frightened
    case 27: // Paralyze
    case 29: // Stunned
    case 30: // Sleep
    case effect::kKnockdown:
    case effect::kChoke:
    case effect::kDroidStun:
    case effect::kForcePushed:
    case effect::kForcePushTargeted:
    case effect::kHorrified:
    case effect::kCutsceneHorrified:
    case effect::kCutsceneParalyze:
    case effect::kCutsceneStunned:
        return true;
    default:
        return false;
    }
}

std::int32_t effectTotal(ScriptApi api, std::uint32_t object, std::int32_t type, std::size_t arg)
{
    std::int32_t total = 0;
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type != type) {
            continue;
        }
        if (const EffectData* data = api.sim().engine.get<EffectData>(held.effect);
            data != nullptr && arg < data->args.size()) {
            total += static_cast<std::int32_t>(data->args[arg].asInt());
        }
    }
    return total;
}

std::int32_t heldCreatureState(ScriptApi api, std::uint32_t object)
{
    std::int32_t state = 0;
    for (const AppliedEffect& held : api.actor(object).effects) {
        state = std::max(state, stateValueOf(held.type));
    }
    return state;
}

std::int32_t temporaryForce(ScriptApi api, std::uint32_t object)
{
    std::int32_t total = 0;
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type == effect::kTemporaryForce) {
            total += std::max(0, held.pool);
        }
    }
    return total;
}

std::int32_t spendTemporaryForce(ScriptApi api, std::uint32_t object, std::int32_t amount)
{
    std::int32_t spent = 0;
    for (AppliedEffect& held : api.actor(object).effects) {
        if (held.type != effect::kTemporaryForce || amount <= spent) {
            continue;
        }
        const std::int32_t take = std::min(std::max(0, held.pool), amount - spent);
        held.pool -= take;
        spent += take;
    }
    return spent;
}

bool hasEffectOfType(ScriptApi api, std::uint32_t object, std::int32_t type)
{
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type == type) {
            return true;
        }
    }
    return false;
}

// 004da910 / 004da990, clamp 004ec3b0 (stored rate in [0.125, 1.5]).
float movementSpeedFactor(ScriptApi api, std::uint32_t object)
{
    if (hasEffectOfType(api, object, 11)) {
        return 0.0f; // Entangle clears the move bit of creature +0x9f0 (004d9720); 00510670 fails the move
    }
    // 004da330: stun, droid stun, paralysis, sleep, choke, horror and whirlwind all clear the move bit too.
    if (const std::int32_t state = heldCreatureState(api, object); state >= 3 && state != 9) {
        return 0.0f;
    }
    float rate = 1.0f;
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type != 48 && held.type != 49) {
            continue;
        }
        const EffectData* data = api.sim().engine.get<EffectData>(held.effect);
        if (data == nullptr || data->args.empty()) {
            continue;
        }
        std::int32_t percent = static_cast<std::int32_t>(data->args[0].asInt());
        float factor;
        if (held.type == 48) {
            if (percent < 100) {
                percent += 100;
            }
            factor = static_cast<float>(percent) * 0.01f;
        } else {
            factor = 1.0f - static_cast<float>(percent) * 0.01f;
        }
        rate = std::clamp(rate * factor, 0.125f, 1.5f);
    }
    return rate;
}

std::int32_t abilityEffectDelta(ScriptApi api, std::uint32_t object, std::int32_t ability)
{
    std::int32_t gain = 0;
    std::int32_t loss = 0;
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type != 38 && held.type != 39) {
            continue;
        }
        const EffectData* data = api.sim().engine.get<EffectData>(held.effect);
        if (data != nullptr && data->args.size() > 1 && data->args[0].asInt() == ability) {
            (held.type == 38 ? gain : loss) += static_cast<std::int32_t>(data->args[1].asInt());
        }
    }
    return std::min(gain, 20) - std::min(loss, 30);
}

// 005ad0e0: the effects of AC increase (type 46) and decrease (47). Slots are modifier type, value; an effect
// counts when its race filter is ALL or the attacker's race and its alignment filter is ALL or the attacker's
// group. Dodge and natural bonuses add; armor, shield and deflection each keep the largest increase and
// the largest decrease.
AcEffectBonus acEffectBonus(ScriptApi api, std::uint32_t object, std::int32_t attackerRace,
                            std::int32_t attackerAlignment)
{
    AcEffectBonus out;
    std::int32_t maxInc[5] = {0, 0, 0, 0, 0};
    std::int32_t maxDec[5] = {0, 0, 0, 0, 0};
    for (const AppliedEffect& held : api.actor(object).effects) {
        if (held.type != 46 && held.type != 47) {
            continue;
        }
        const EffectData* data = api.sim().engine.get<EffectData>(held.effect);
        if (data == nullptr || data->args.empty()) {
            continue;
        }
        if ((data->versusRace != 7 && data->versusRace != attackerRace)
            || (data->versusAlignment != 0 && data->versusAlignment != attackerAlignment)) {
            continue;
        }
        const std::int32_t value = static_cast<std::int32_t>(data->args[0].asInt());
        const std::int32_t kind = data->args.size() > 1 ? static_cast<std::int32_t>(data->args[1].asInt()) : 0;
        const bool increase = held.type == 46;
        switch (kind) {
        case 0:
            out.dodge += increase ? value : -value;
            break;
        case 1:
            out.natural += increase ? value : -value;
            break;
        case 2:
        case 3:
        case 4:
            (increase ? maxInc : maxDec)[kind] = std::max((increase ? maxInc : maxDec)[kind], value);
            break;
        default:
            out.dodge += increase ? value : -value;
            break;
        }
    }
    out.armor = maxInc[2] - maxDec[2];
    out.shield = maxInc[3] - maxDec[3];
    out.deflection = maxInc[4] - maxDec[4];
    return out;
}

namespace {

// statescripts.2da row for a held state: the scripts a confused (row 3) or frightened (row 2) creature runs.
std::string stateScriptName(ScriptApi api, std::int32_t row)
{
    static std::optional<kotor::TwoDa> table;
    static bool tried = false;
    if (!tried) {
        tried = true;
        try {
            auto data = api.install().find("statescripts", 2017);
            if (data.has_value()) {
                table = kotor::TwoDa::parse(std::move(*data), "statescripts");
            }
        } catch (const kotor::FormatError&) {
            table.reset();
        }
    }
    if (!table.has_value() || row < 0 || static_cast<std::size_t>(row) >= table->rowCount()) {
        return {};
    }
    const int column = table->columnIndex("scriptname");
    if (column < 0) {
        return {};
    }
    const std::string name = table->cell(static_cast<std::size_t>(row), static_cast<std::size_t>(column));
    return name == "****" ? std::string() : name;
}

// Retail 004f0d70 maps the creature's pause variant (set by 004f28d0 from the state) to a dialoganimations.2da id:
// stunned 10058, choked 10150, horrified 10124, asleep 10137. The other states' ids name no clip there.
std::string holdClipFor(ScriptApi api, std::int32_t state)
{
    std::int32_t animation = 0;
    switch (state) {
    case 4: animation = 10058; break;
    case 6: animation = 10137; break;
    case 7: animation = 10150; break;
    case 8: animation = 10124; break;
    default: return {};
    }
    return api.animationName(animation);
}

// 004f28d0 (pose) and 004eb6e0 (state script every 3000 to 4199 ms) for the creatures holding a state.
void tickCreatureStates(ScriptApi api, float dt, const std::vector<std::uint32_t>& objects)
{
    for (const std::uint32_t object : objects) {
        if (!api.isCreature(object)) {
            continue;
        }
        ActorState& actor = api.actor(object);
        const bool alive = api.isAlive(object);
        const std::int32_t state = alive ? heldCreatureState(api, object) : 0;
        const std::string clip = holdClipFor(api, state);
        if (clip != actor.holdClip) {
            const std::size_t entity = object == api.pc() ? api.session.playerEntity() : api.entityFor(object);
            if (entity != static_cast<std::size_t>(-1)) {
                if (!clip.empty()) {
                    api.playAnimation(entity, clip, true);
                } else if (alive) {
                    api.stopAnimation(entity);
                }
            }
            actor.holdClip = clip;
        }
        if ((state == 1 || state == 2) && object != api.pc() && !api.dialogueActive()) {
            actor.stateScriptTimer -= dt;
            if (actor.stateScriptTimer <= 0.0f) {
                actor.stateScriptTimer = static_cast<float>(api.world().rng.randint(3000, 4199)) / 1000.0f;
                const std::string script = stateScriptName(api, state == 1 ? 3 : 2);
                if (!script.empty()) {
                    api.runScript(script, object, ScriptContext{});
                }
            }
        } else {
            actor.stateScriptTimer = -1.0f;
        }
    }
}

// EffectDisguise 004e31d0 / 004dcac0: the PC's appearance type follows the held disguise.
void reconcileDisguise(ScriptApi api)
{
    std::optional<std::uint32_t> disguise;
    for (const AppliedEffect& held : api.actor(api.pc()).effects) {
        if (held.type != 62) {
            continue;
        }
        if (const EffectData* data = api.sim().engine.get<EffectData>(held.effect); data != nullptr) {
            disguise = static_cast<std::uint32_t>(argInt(*data, 0));
        }
    }
    api.session.setDisguise(disguise);
}

// EffectDisguise on party members (k_ptar_sitharm, k_ptat_sandper, k_pman_airlock02 and 03 loop over the party): the
// creature's body is rebuilt for the disguise appearance and for the real one when the effect ends.
void reconcileCreatureDisguise(ScriptApi api, const std::vector<std::uint32_t>& objects)
{
    for (const std::uint32_t object : objects) {
        if (object == api.pc()) {
            continue;
        }
        const std::size_t entity = api.entityFor(object);
        if (entity == static_cast<std::size_t>(-1) || entity >= api.scene().entities.size()) {
            continue;
        }
        ActorState& actor = api.actor(object);
        std::int64_t disguise = -1;
        for (const AppliedEffect& held : actor.effects) {
            if (held.type != 62) {
                continue;
            }
            if (const EffectData* data = api.sim().engine.get<EffectData>(held.effect); data != nullptr) {
                disguise = argInt(*data, 0);
            }
        }
        const std::int64_t shown = static_cast<std::int64_t>(api.scene().entities[entity].appearance);
        if (disguise >= 0) {
            if (actor.disguiseBase < 0) {
                actor.disguiseBase = shown;
            }
            if (shown != disguise) {
                kotor::changeCreatureAppearance(api.scene(), api.install(), entity, static_cast<std::uint32_t>(disguise));
            }
        } else if (actor.disguiseBase >= 0) {
            const std::int64_t base = actor.disguiseBase;
            actor.disguiseBase = -1;
            if (shown != base) {
                kotor::changeCreatureAppearance(api.scene(), api.install(), entity, static_cast<std::uint32_t>(base));
            }
        }
    }
}

} // namespace

void tickScriptEffects(ScriptApi api, float dt)
{
    // The line was clipped on application. Forced movement must not plan a detour or turn the actor.
    for (auto& [object, actor] : api.sim().actors) {
        if (!actor.push.active) {
            continue;
        }
        const kotor::Vec3 from = api.position(object);
        const kotor::Vec3 delta = actor.push.dest - from;
        const float distance = std::hypot(delta.x, delta.y);
        const float stride = 25.0f * std::max(dt, 0.0f);
        if (distance <= stride || distance < 1.0e-5f) {
            api.setPosition(object, actor.push.dest);
            actor.push.active = false;
        } else if (stride > 0.0f) {
            api.setPosition(object, from + delta * (stride / distance));
        }
    }
    std::vector<std::uint32_t> objects;
    for (const auto& [object, actor] : api.sim().actors) {
        if (!actor.effects.empty() || !actor.holdClip.empty() || actor.disguiseBase >= 0) {
            objects.push_back(object);
        }
    }
    struct PoisonTick {
        std::uint32_t object;
        std::int32_t row;
        std::int32_t n;
        std::uint32_t creator;
    };
    std::vector<PoisonTick> poisonTicks;
    for (const std::uint32_t object : objects) {
        std::vector<AppliedEffect>& held = api.actor(object).effects;
        std::int32_t heal = 0;
        for (AppliedEffect& one : held) {
            if (one.type == 31 && one.durationType == 1 && one.interval > 0.0f) {
                // 004d1730 case 35: every PERIOD seconds of the effect's DURATION, one more tick.
                one.interval -= dt;
                if (one.interval <= 0.0f && one.remaining - dt > 0.0f) {
                    if (const EffectData* data = api.sim().engine.get<EffectData>(one.effect)) {
                        const std::int32_t row = argInt(*data, 0);
                        poisonTicks.push_back({object, row, one.pool, one.creator});
                        ++one.pool;
                        if (const kotor::TwoDa* table = poisonTable(api); table != nullptr && row >= 0
                            && static_cast<std::size_t>(row) < table->rowCount()) {
                            one.interval += static_cast<float>(
                                std::max(1, tableInt(*table, static_cast<std::size_t>(row), "period")));
                        } else {
                            one.interval = 0.0f;
                        }
                    }
                }
            }
            if (one.type == 3 && one.interval > 0.0f) {
                const EffectData* data = api.sim().engine.get<EffectData>(one.effect);
                if (data != nullptr && data->args.size() > 1) {
                    one.interval -= dt;
                    if (one.interval <= 0.0f) {
                        one.interval += static_cast<float>(data->args[1].asFloat());
                        heal += static_cast<std::int32_t>(data->args[0].asInt());
                    }
                }
            }
            if (one.durationType == 1) {
                one.remaining -= dt;
            }
        }
        std::erase_if(held, [](const AppliedEffect& one) {
            return one.durationType == 1 && one.remaining <= 0.0f;
        });
        if (heal > 0 && api.isAlive(object)) {
            healCreature(api, object, heal);
        }
    }
    for (const PoisonTick& tick : poisonTicks) {
        if (api.isAlive(tick.object)) {
            poisonTick(api, tick.object, tick.row, tick.n, tick.creator);
        }
    }
    tickCreatureStates(api, dt, objects);
    reconcileDisguise(api);
    reconcileCreatureDisguise(api, objects);
}

// EffectAreaOfEffect (171, retail OnApply 004dade0, remove 004db010, location variant 0050c6b0 case 31) is not
// simulated: it builds a persistent area object from vfx_persistent.2da with enter, heartbeat and exit scripts, but
// no script shipped with the game, in the base install or any module, calls it (all 248373 scripts scanned) and
// vfx_persistent.2da holds three plot rows. The effect stays a stored record.

void registerEffectActions(HandlerTable& table)
{
    for (const auto& [id, type] : constructorTypes()) {
        table.add(id, makeEffect);
    }
    table.add(85, getFirstEffect);
    table.add(86, getNextEffect);
    table.add(87, removeEffect);
    table.add(88, getIsEffectValid);
    table.add(89, getEffectDurationType);
    table.add(90, getEffectSubType);
    table.add(91, getEffectCreator);
    table.add(112, setSubType<8>);
    table.add(113, setSubType<16>);
    table.add(114, setSubType<24>);
    table.add(170, getEffectType);
    table.add(199, linkEffects);
    table.add(216, applyEffectAtLocation);
    table.add(220, applyEffectToObject);
    table.add(304, getHasSpellEffect);
    table.add(305, getEffectSpellId);
    table.add(355, versusAlignment);
    table.add(356, versusRacial);
    table.add(357, passEffect);
    table.add(552, setEffectIcon);
    table.add(710, clearAllEffects);
}

} // namespace ke
