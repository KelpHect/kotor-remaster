// Doors, locks, traps, plot flags, factions, map, tokens, UI and cinematic state.
// Evidence is cited by retail address where the local exports have pseudocode;
// where they do not (most of this family), the rule follows nwscript.nss and is
// called out as such. docs/recon/63_WORLD_SIM.md is the contract.
#include "game/ScriptHost.h"

#include "core/Log.h"
#include "game/AudioSystem.h"
#include "game/EncounterPlanner.h"
#include "game/GameSession.h"
#include "game/Pathfinding.h"
#include "script/ActionRuntime.h"
#include "script/ActionTable.h"
#include "script/Ncs.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <map>
#include <set>

namespace ke {

namespace {

constexpr float kDegrees = 180.0f / 3.14159265358979f;
constexpr std::size_t kNone = static_cast<std::size_t>(-1);
// Engine safety values, not retail rules: nothing a script does may hold the
// player forever.
constexpr float kRestrictWatchdogSeconds = 120.0f;
constexpr float kFadeHoldWatchdogSeconds = 120.0f;
// SpeakString reach by TALKVOLUME (CSWSMessage::SendServerToPlayerChatMessage 00571960 calling 004cd760): TALK and
// SILENT_SHOUT 1000 m (data 00747444/00747458), WHISPER 3 m (00747448), SHOUT 250 m (00747440), SILENT_TALK 35 m
// (00747454). The party volume takes the TALK branch.
constexpr float kSilentTalkSeenRadius = 100.0f; // 00741838: unseen listeners beyond this squared range skip a silent talk

using Cells = std::optional<std::vector<script::Value>>;

std::string lowerText(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

// Listen patterns: `*` matches any run, `?` one character, case-insensitive.
bool globMatch(const std::string& pattern, const std::string& text)
{
    const std::string p = lowerText(pattern);
    const std::string t = lowerText(text);
    std::size_t pi = 0;
    std::size_t ti = 0;
    std::size_t star = std::string::npos;
    std::size_t mark = 0;
    while (ti < t.size()) {
        if (pi < p.size() && (p[pi] == '?' || p[pi] == t[ti])) {
            ++pi;
            ++ti;
        } else if (pi < p.size() && p[pi] == '*') {
            star = pi++;
            mark = ti;
        } else if (star != std::string::npos) {
            pi = star + 1;
            ti = ++mark;
        } else {
            return false;
        }
    }
    while (pi < p.size() && p[pi] == '*') {
        ++pi;
    }
    return pi == p.size();
}

float distance2(kotor::Vec3 a, kotor::Vec3 b)
{
    return std::hypot(a.x - b.x, a.y - b.y);
}

} // namespace

// ---- GameSession: keys, skills, doors --------------------------------------

bool GameSession::playerHasKey(const std::string& keyTag)
{
    if (keyTag.empty()) {
        return false;
    }
    const std::string wanted = lowerText(keyTag);
    for (const InventoryItem& item : character_.inventory) {
        if (lowerText(item.resref) == wanted) {
            return true;
        }
        auto cached = itemTemplates_.find(item.resref);
        if (cached == itemTemplates_.end()) {
            if (auto templ = kotor::loadItemTemplate(install_, item.resref); templ.has_value()) {
                cached = itemTemplates_.emplace(item.resref, *templ).first;
            }
        }
        if (cached != itemTemplates_.end() && lowerText(cached->second.tag) == wanted) {
            return true;
        }
    }
    return false;
}

std::int32_t GameSession::skillRank(const char* skill) const
{
    // The controlled creature does the work (end_trask01 tells the player to put Trask in the lead to slice a door),
    // through the one GetSkillRank (005aa570): ranks, key ability with its effects, skill effects, armor penalty, feats.
    static constexpr const char* kSkillOrder[] = {"computeruse", "demolitions", "stealth", "awareness",
                                                  "persuade", "repair", "security", "treatinjury"};
    const std::string wanted = lowerText(skill);
    for (std::size_t i = 0; i < std::size(kSkillOrder); ++i) {
        if (wanted == kSkillOrder[i]) {
            const std::int32_t rank = creatureSkillRank(ScriptApi{const_cast<GameSession&>(*this)},
                                                        controlledObject(), static_cast<std::int32_t>(i));
            return rank; // retail returns -1 for a non-creature and a negative total as is
        }
    }
    return 0;
}

// Roll plus rank against the DC. An untrained skill (rank 0) cannot be used: skills.2da
// marks Security and Demolitions untrained=0 (CSWSCreature::UseSkill 004fbe40 gates on
// CSWSCreatureStats::GetCanUseSkill). The lock check is CSWSObject::AIActionUnlockObject
// 0057d9d0: the roll is a flat 20 while the unlocker's combat state (creature +0x4e0, set
// by CSWSCreature::SetCombatState 004f2610) is 0, else rand() % 20 + 1; the lock opens when
// max(DC, 1) <= Security rank (GetSkillRank 005aa570, skill 6) + roll. `fixedRoll` >= 0
// replaces the random roll.
bool GameSession::skillCheck(const char* skill, std::int32_t dc, const char* what, std::int32_t fixedRoll,
                             std::int32_t bonus)
{
    const std::int32_t rank = skillRank(skill);
    if (rank <= 0) {
        // skills.2da `untrained`: Awareness may be tried with no ranks, Security may not.
        bool allowed = false;
        if (auto data = install_.find("skills", 2017); data.has_value()) {
            try {
                const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "skills.2da");
                for (std::size_t row = 0; row < table.rowCount(); ++row) {
                    if (lowerText(table.cell(row, static_cast<std::size_t>(table.columnIndex("label"))))
                        == lowerText(skill)) {
                        allowed = table.cell(row, static_cast<std::size_t>(table.columnIndex("untrained")))
                            == "1";
                        break;
                    }
                }
            } catch (const kotor::FormatError&) {
            }
        }
        if (!allowed) {
            logEvent(std::string(what) + ": " + skill + " untrained");
            return false;
        }
    }
    const std::int32_t roll = fixedRoll >= 0 ? fixedRoll : 1 + static_cast<std::int32_t>(random() % 20u);
    const bool ok = roll + rank + bonus >= std::max(dc, 1);
    logEvent(std::string(what) + ": " + skill + " d20=" + std::to_string(roll) + "+"
             + std::to_string(rank) + (bonus != 0 ? "+kit" + std::to_string(bonus) : std::string()) + (ok ? " >= " : " < ") + std::to_string(dc));
    return ok;
}

bool GameSession::keyUnlock(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    const std::string keyName = scene_.entities[index].keyName;
    if (!playerHasKey(keyName)) {
        return false;
    }
    const bool consume = scene_.entities[index].autoRemoveKey;
    scene_.entities[index].locked = false;
    logEvent("unlock " + scene_.entities[index].tag + " with key " + keyName);
    if (consume) {
        const std::string wanted = lowerText(keyName);
        for (const InventoryItem& item : character_.inventory) {
            auto cached = itemTemplates_.find(item.resref);
            const bool byTag = cached != itemTemplates_.end()
                && lowerText(cached->second.tag) == wanted;
            if (lowerText(item.resref) == wanted || byTag) {
                removeInventoryItem(item.resref, 1);
                break;
            }
        }
    }
    ScriptContext extra{{"lastUnlocked", controlledObject()}};
    runHook("OnUnlock", index, controlledObject(), &extra);
    return true;
}

bool GameSession::unlockDoor(std::size_t index, std::uint32_t actor, std::uint32_t kit)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    const kotor::EntityKind kind = scene_.entities[index].kind;
    if (kind != kotor::EntityKind::Door && kind != kotor::EntityKind::Placeable) {
        return false;
    }
    if (!scene_.entities[index].locked) {
        return true;
    }
    if (keyUnlock(index)) {
        return true;
    }
    // KeyRequired means the lock cannot be picked, only keyed or scripted.
    if (scene_.entities[index].keyRequired) {
        logEvent("unlock " + scene_.entities[index].tag + ": needs its key");
        return false;
    }
    // AIActionUnlockObject 0057d9d0: a flat 20 out of combat, d20 in combat.
    const std::uint32_t unlocker = actor == 0 ? controlledObject() : actor;
    const auto unlockerState = sim_->actors.find(unlocker);
    const bool unlockerInCombat = unlockerState != sim_->actors.end() && unlockerState->second.combat.inCombat;
    // 0057d9d0: the kit (if any) adds its first property's cost value to the rank, and is spent hit or miss.
    const std::int32_t kitBonus = kit != 0 ? securityKitBonus(kit) : 0;
    const bool picked = skillCheck("security", scene_.entities[index].openLockDC, "unlock", unlockerInCombat ? -1 : 20,
                                   kitBonus);
    if (kit != 0) {
        spendSecurityKit(kit);
    }
    if (!picked) {
        return false;
    }
    scene_.entities[index].locked = false;
    ScriptContext extra{{"lastUnlocked", actor == 0 ? controlledObject() : actor}};
    runHook("OnUnlock", index, controlledObject(), &extra);
    return true;
}

bool GameSession::lockDoor(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    if ((entity.kind != kotor::EntityKind::Door && entity.kind != kotor::EntityKind::Placeable)
        || !entity.lockable || entity.locked) {
        return false;
    }
    entity.locked = true;
    ScriptContext extra{{"lastLocked", controlledObject()}};
    runHook("OnLock", index, controlledObject(), &extra);
    return true;
}

bool GameSession::closeDoor(std::size_t index)
{
    if (index >= scene_.entities.size() || scene_.entities[index].kind != kotor::EntityKind::Door
        || !scene_.entities[index].open) {
        return false;
    }
    scene_.entities[index].open = false;
    scene_.entities[index].openState = 0; // door state setter 00589600 with 0 (close handler 0058c47f)
    playAnimation(index, "closing1", false);
    effects_->objectSound(index, ObjectSound::Closed);
    runHook("OnClosed", index, controlledObject());
    return true;
}

UseOutcome GameSession::openDoor(std::size_t index, std::uint32_t actor)
{
    if (index >= scene_.entities.size() || scene_.entities[index].kind != kotor::EntityKind::Door) {
        return UseOutcome::Invalid;
    }
    const std::uint32_t who = actor == 0 ? controlledObject() : actor;
    if (scene_.entities[index].locked && !keyUnlock(index)) {
        logEvent("door " + scene_.entities[index].tag + ": locked");
        effects_->objectSound(index, ObjectSound::Locked);
        runHook("OnFailToOpen", index, who);
        return UseOutcome::Locked;
    }
    if (index < scene_.entities.size() && scene_.entities[index].trapFlag
        && !scene_.entities[index].trapDisarmed) {
        springTrap(index, who);
    }
    if (index < scene_.entities.size() && !scene_.entities[index].open) {
        scene_.entities[index].open = true;
        // Retail CSWSDoor::OpenDoor 00589c70: the open state is 1 when the opener stands on the side the door
        // faces (dot of opener minus door with the door's facing, the rotated +Y axis, above 0.0), else 2; the
        // clip is opening<state> (CSWCAnimBaseDoor 006e59c0 names it from the animation 2DA).
        {
            const kotor::Entity& door = scene_.entities[index];
            const kotor::Vec3 at = ScriptApi{*this}.position(who);
            const float side = (at.x - door.position.x) * -std::sin(door.bearing)
                + (at.y - door.position.y) * std::cos(door.bearing);
            const int state = who != objectForEntity(index) && side > 0.0f ? 1 : 2;
            scene_.entities[index].openState = state;
            if (!playAnimation(index, "opening" + std::to_string(state), false)) {
                playAnimation(index, "opening1", false);
            }
        }
        effects_->objectSound(index, ObjectSound::Opened);
        runHook("OnOpen", index, who);
    }
    return UseOutcome::Opened;
}

bool GameSession::bashDoor(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    // Plot objects cannot be hurt; only a locked, intact door needs bashing.
    if (entity.kind != kotor::EntityKind::Door || entity.plot || !entity.locked
        || entity.hitPoints <= 0) {
        return false;
    }
    std::int32_t dice = 1;
    std::int32_t die = 4;
    std::int32_t bonus = 0;
    if (rules_.loaded()) {
        rules_.weaponDamage(character_, dice, die, bonus);
    }
    std::int32_t damage = bonus;
    for (std::int32_t i = 0; i < dice; ++i) {
        damage += 1 + static_cast<std::int32_t>(random() % static_cast<std::uint32_t>(std::max(1, die)));
    }
    damage = std::max(0, damage - entity.hardness);
    entity.hitPoints = std::max(0, entity.hitPoints - damage);
    logEvent("bash " + entity.tag + " for " + std::to_string(damage) + " ("
             + std::to_string(entity.hitPoints) + " left)");
    ScriptContext hit{{"lastDamager", controlledObject()}};
    runHook("OnDamaged", index, controlledObject(), &hit);
    if (index < scene_.entities.size() && scene_.entities[index].hitPoints <= 0) {
        scene_.entities[index].locked = false;
        scene_.entities[index].open = true;
        playAnimation(index, "opening1", false);
        effects_->objectSound(index, ObjectSound::Destroyed);
        ScriptContext killed{{"lastKiller", controlledObject()}};
        runHook("OnDeath", index, controlledObject(), &killed);
    }
    return true;
}

// ---- GameSession: traps -----------------------------------------------------

void GameSession::springTrap(std::size_t index, std::uint32_t victim)
{
    if (index >= scene_.entities.size()) {
        return;
    }
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || entity.trapDisarmed || (entity.trapSprung && entity.trapOneShot)) {
        return;
    }
    entity.trapSprung = true;
    entity.trapDetected = true;
    const std::string tag = entity.tag;
    const std::int32_t trapType = entity.trapType;
    const bool oneShot = entity.trapOneShot;
    logEvent("trap " + tag + " sprung");
    const auto own = entity.scripts.find("OnTrapTriggered");
    if (own != entity.scripts.end() && !own->second.empty()) {
        runHook("OnTrapTriggered", index, victim);
    } else if (auto data = install_.find("traps", 2017); data.has_value()) {
        // No script on the object: the trap kind's default script from traps.2da.
        try {
            const kotor::TwoDa traps = kotor::TwoDa::parse(std::move(*data), "traps.2da");
            const std::string row = std::to_string(trapType);
            if (traps.rowIndex(row) >= 0) {
                const std::string script = traps.cell(row, "trapscript");
                if (!script.empty() && script != "****") {
                    ScriptContext context{{"entering", victim}, {"caller", victim},
                                          {"trigger", objectForEntity(index)}};
                    runScriptWith(script, objectForEntity(index), context);
                }
            }
        } catch (const kotor::FormatError&) {
        }
    }
    if (oneShot && index < scene_.entities.size()) {
        scene_.entities[index].trapDisarmed = true;
    }
}

bool GameSession::detectTrap(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || !entity.trapDetectable || entity.trapDisarmed) {
        return false;
    }
    if (entity.trapDetected) {
        return true;
    }
    if (!skillCheck("awareness", entity.trapDetectDC, "detect trap")) {
        return false;
    }
    entity.trapDetected = true;
    scriptWorld_.attrs["last_trap_detected"] = static_cast<std::int64_t>(objectForEntity(index));
    return true;
}

void GameSession::updateMineChecks(float dt)
{
    ScriptApi api{*this};
    GameSession& session = *this;
    // retail 004fa390 CSWSCreature::UpdateMineCheck, per creature: a creature standing still
    // checks every 100 ms out to 20 m (400 sq) with Awareness + d10 + 10; one on the move
    // every 3000 ms within 3 m (9 sq) with Awareness + d10. The distance is to the nearest
    // point of the trap polygon; a mine of the creature's own faction is skipped (retail also
    // skips reputation >= 90; party traps are hostile-faction here). The controlled creature,
    // the PC and the companions run it; a companion's rank is its UTC rank only.
    {
        std::vector<std::uint32_t> searchers{session.controlledObject()};
        if (searchers.front() != api.pc()) {
            searchers.push_back(api.pc());
        }
        for (const CompanionState& companion : session.companions()) {
            const std::size_t index = session.findEntity(companion.tag);
            if (index != static_cast<std::size_t>(-1)) {
                const std::uint32_t object = api.objectFor(index);
                if (std::find(searchers.begin(), searchers.end(), object) == searchers.end()) {
                    searchers.push_back(object);
                }
            }
        }
        for (const std::uint32_t searcher : searchers) {
            if (!api.isAlive(searcher)) {
                continue;
            }
            ActorState& state = api.actor(searcher);
            const kotor::Vec3 at = api.position(searcher);
            const bool still = state.mineCheckPositionKnown
                && std::hypot(at.x - state.mineCheckPosition.x, at.y - state.mineCheckPosition.y) < 0.01f;
            state.mineCheckPosition = at;
            state.mineCheckPositionKnown = true;
            state.mineCheckTimer += dt;
            const float interval = still ? 0.1f : 3.0f;
            if (state.mineCheckTimer < interval) {
                continue;
            }
            state.mineCheckTimer = 0.0f;
            const float rangeSq = still ? 400.0f : 9.0f;
            for (std::size_t i = 0; i < api.scene().entities.size(); ++i) {
                const kotor::Entity& entity = api.scene().entities[i];
                if (!entity.trapFlag || !entity.trapDetectable || entity.trapDetected || entity.trapDisarmed) {
                    continue;
                }
                if (const std::size_t own = api.entityFor(searcher);
                    own < api.scene().entities.size() && entity.faction == api.scene().entities[own].faction) {
                    continue; // own faction's mine
                }
                float best = std::numeric_limits<float>::max();
                for (const kotor::TriggerVolume& volume : api.scene().triggers) {
                    if (volume.entity != i) {
                        continue;
                    }
                    const std::size_t n = volume.vertices.size();
                    for (std::size_t v = 0; v < n; ++v) {
                        const kotor::Vec3 p0 = volume.vertices[v];
                        const kotor::Vec3 p1 = volume.vertices[(v + 1) % n];
                        const float ex = p1.x - p0.x;
                        const float ey = p1.y - p0.y;
                        const float len = ex * ex + ey * ey;
                        float t = len > 0.0f ? ((at.x - p0.x) * ex + (at.y - p0.y) * ey) / len : 0.0f;
                        t = std::clamp(t, 0.0f, 1.0f);
                        const float qx = p0.x + ex * t - at.x;
                        const float qy = p0.y + ey * t - at.y;
                        best = std::min(best, qx * qx + qy * qy);
                    }
                }
                if (best == std::numeric_limits<float>::max()) {
                    best = distance2(at, entity.position);
                }
                if (best >= rangeSq) {
                    continue;
                }
                const std::int32_t roll = 1 + static_cast<std::int32_t>(session.random() % 10u) + (still ? 10 : 0);
                std::int32_t awareness = 0;
                if (searcher == session.controlledObject()) {
                    awareness = session.skillRank("awareness");
                } else if (searcher == api.pc()) {
                    for (const auto& [name, value] : session.character().skills) {
                        if (lowerText(name) == "awareness") {
                            awareness = value;
                        }
                    }
                } else if (const std::size_t own = api.entityFor(searcher);
                           own < api.scene().entities.size() && api.scene().entities[own].stats.skills.size() > 3) {
                    awareness = api.scene().entities[own].stats.skills[3]; // SKILL_AWARENESS
                }
                if (entity.trapDetectDC <= awareness + roll) {
                    if (!entity.trapDetected) {
                        scene_.entities[i].trapDetected = true;
                        scriptWorld_.attrs["last_trap_detected"] = static_cast<std::int64_t>(objectForEntity(i));
                    }
                }
            }
        }
    }
}

bool GameSession::useMineAction(std::size_t entityIndex, bool recover)
{
    if (recover) {
        return false;
    }
    return disarmTrap(entityIndex);
}

bool GameSession::disarmTrap(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || !entity.trapDisarmable || !entity.trapDetected || entity.trapDisarmed) {
        return false;
    }
    // retail 00519570 AIActionDisarmMine: Demolitions (skill 1) rank + a roll that is a flat 20
    // out of combat and d20 in combat, against the disarm DC (1 when unset). A DC over 35
    // cannot be disarmed; failing by more than 10 springs the mine, a smaller miss does nothing.
    // Untrained use is allowed (no untrained check there).
    const std::uint32_t disarmer = controlledObject();
    const bool fighting = ScriptApi{*this}.actor(disarmer).combat.inCombat;
    const std::int32_t roll = fighting ? 1 + static_cast<std::int32_t>(random() % 20u) : 20;
    const std::int32_t rank = skillRank("demolitions");
    const std::int32_t dc = entity.trapDisarmDC > 0 ? entity.trapDisarmDC : 1;
    const bool ok = dc <= 35 && roll + rank >= dc;
    logEvent("disarm trap: demolitions " + std::to_string(roll) + "+" + std::to_string(rank)
             + (ok ? " >= " : " < ") + std::to_string(dc));
    if (!ok) {
        if (roll + rank < dc - 10) {
            springTrap(index, disarmer);
        }
        return false;
    }
    entity.trapDisarmed = true;
    ScriptContext extra{{"lastDisarmed", controlledObject()}};
    runHook("OnDisarm", index, controlledObject(), &extra);
    return true;
}

// The roll the mine actions share (0050e400, 00518c40, 0050e900): Demolitions rank (005aa570 skill 1) +
// d20, a flat 20 while the creature is not in combat (creature +0x138).
std::int32_t GameSession::mineRoll(std::int32_t rank)
{
    const bool fighting = ScriptApi{*this}.actor(controlledObject()).combat.inCombat;
    return rank + (fighting ? 1 + static_cast<std::int32_t>(random() % 20u) : 20);
}

bool GameSession::flagTrap(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || !entity.trapDetected || entity.trapDisarmed) {
        return false;
    }
    const std::int32_t total = mineRoll(skillRank("demolitions"));
    const std::int32_t dc = std::max(1, entity.trapDisarmDC - 5); // 0050e400: the DC less 5, at least 1
    const bool ok = total >= dc;
    logEvent(std::string("flag trap: ") + std::to_string(total) + (ok ? " >= " : " < ") + std::to_string(dc));
    if (ok) {
        entity.trapFlagged = true;
    }
    return ok;
}

bool GameSession::examineTrap(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    const kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || !entity.trapDetected || entity.trapDisarmed) {
        return false;
    }
    const std::int32_t total = mineRoll(skillRank("demolitions"));
    const std::int32_t dc = std::max(1, entity.trapDisarmDC - 7); // 0050e900: the DC less 7, at least 1
    const bool ok = total >= dc;
    logEvent(std::string("examine trap: ") + std::to_string(total) + (ok ? " >= " : " < ") + std::to_string(dc));
    return ok;
}

bool GameSession::recoverTrap(std::size_t index)
{
    if (index >= scene_.entities.size()) {
        return false;
    }
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.trapFlag || !entity.trapDisarmable || !entity.trapDetected || entity.trapDisarmed) {
        return false;
    }
    // 00518c40 (type 26): the disarm roll against the DC plus 10 (at least 1, no 35 limit). Success takes the
    // mine out of the area and gives the traps.2da "resref" item of its trap type to the creature; missing by
    // more than 5 springs it.
    const std::int32_t total = mineRoll(skillRank("demolitions"));
    const std::int32_t dc = std::max(1, entity.trapDisarmDC + 10);
    const bool ok = total >= dc;
    logEvent(std::string("recover trap: ") + std::to_string(total) + (ok ? " >= " : " < ") + std::to_string(dc));
    if (!ok) {
        if (total < dc - 5) {
            springTrap(index, controlledObject());
        }
        return false;
    }
    if (auto data = install_.find("traps", 2017); data.has_value()) {
        try {
            const kotor::TwoDa traps = kotor::TwoDa::parse(std::move(*data), "traps.2da");
            const std::string row = std::to_string(entity.trapType);
            if (traps.rowIndex(row) >= 0) {
                const std::string item = traps.cell(row, "resref");
                if (!item.empty() && item != "****") {
                    giveItem(item, controlledObject(), 1, script::kObjectInvalid);
                }
            }
        } catch (const kotor::FormatError&) {
        }
    }
    entity.trapDisarmed = true;
    ScriptContext extra{{"lastDisarmed", controlledObject()}};
    runHook("OnDisarm", index, controlledObject(), &extra);
    return true;
}

// ---- GameSession: click handling -------------------------------------------

UseOutcome GameSession::useObject(std::size_t index)
{
    return useObjectImpl(index, true);
}

UseOutcome GameSession::useObjectImpl(std::size_t index, bool checkReach)
{
    if (index >= scene_.entities.size()) {
        return UseOutcome::Invalid;
    }
    const kotor::EntityKind kind = scene_.entities[index].kind;
    if (kind != kotor::EntityKind::Door && kind != kotor::EntityKind::Placeable
        && kind != kotor::EntityKind::Store) {
        return UseOutcome::Invalid;
    }
    if (checkReach && (controlLocked() || controlledDead() || dialogueView_.active)) {
        return UseOutcome::Refused;
    }
    if (checkReach && !inReach(index, kind == kotor::EntityKind::Placeable ? 2.5f : 3.0f)) {
        return UseOutcome::OutOfRange;
    }
    const std::uint32_t pc = controlledObject();
    if (kind == kotor::EntityKind::Store) {
        if (!openStore(index)) {
            return UseOutcome::Invalid;
        }
        setUiPanel(UiPanel::Merchant);
        return UseOutcome::Used;
    }
    runHook("OnClick", index, pc);
    if (index >= scene_.entities.size()) {
        return UseOutcome::Used;
    }
    if (kind == kotor::EntityKind::Door) {
        // Copy before any hook runs: a script may add entities and move the vector.
        const std::string linkedModule = scene_.entities[index].linkedModule;
        const std::string linkedTo = scene_.entities[index].linkedTo;
        if (linkedModule.empty()) {
            if (scene_.entities[index].open) {
                closeDoor(index);
                return UseOutcome::Closed;
            }
            return openDoor(index);
        }
        // A transition door is crossed by clicking it, while unlocked or standing open. Open passing
        // the lock is inferred from k_ptar_alertsith, which opens a locked door and unlocks nothing; the
        // retail click path was not traced.
        if (scene_.entities[index].locked && !scene_.entities[index].open && !keyUnlock(index)) {
            logEvent("door " + scene_.entities[index].tag + ": locked, no transition");
            runHook("OnFailToOpen", index, pc);
            return UseOutcome::Locked;
        }
        // Area +0x2ac stops no door: retail reads it only in 005367b0 (GetAreaUnescapable) and two
        // GUI panels, 0062dd20 and 00693650.
        // A prior failed click can leave OnFailToOpen dialogue queued
        // (dan14ad_door02). Only new OnOpen requests own this click.
        const auto doorObject = objectForEntity(index);
        const bool hasDoorDialogue = !scene_.entities[index].conversation.empty();
        const auto queuedConversations = [&]() {
            const auto& queue = ScriptApi{*this}.actor(doorObject).queue;
            return std::count_if(queue.begin(), queue.end(), [](const ActorAction& action) {
                return action.kind == ActorActionKind::StartConversation;
            });
        };
        const auto beforeOpen = hasDoorDialogue ? queuedConversations() : 0;
        runHook("OnOpen", index, pc);
        // A party picker with an exit script owns this transition. In the
        // hideout k_ptar_extapt opens the picker and its module-local
        // k_ptar_exitapt calls StartNewModule after selection.
        if (partySelection().active && !partySelection().exitScript.empty()) {
            return UseOutcome::Used;
        }
        // On the first visit k_ptar_extapt queues the door's conversation
        // instead. Its reply opens the picker. A module load here would
        // discard both the action queue and the local dialogue resource.
        if (hasDoorDialogue && queuedConversations() > beforeOpen) {
            return UseOutcome::Used;
        }
        return loadModule(linkedModule, nullptr, linkedTo) ? UseOutcome::Transition
                                                           : UseOutcome::Refused;
    }
    // Placeable.
    kotor::Entity& entity = scene_.entities[index];
    if (!entity.useable || entity.dead) {
        return UseOutcome::Invalid;
    }
    if (entity.locked && !keyUnlock(index)) {
        logEvent("use " + entity.tag + ": locked");
        effects_->objectSound(index, ObjectSound::Locked);
        runHook("OnFailToOpen", index, pc);
        return UseOutcome::Locked;
    }
    if (index < scene_.entities.size() && scene_.entities[index].trapFlag
        && !scene_.entities[index].trapDisarmed) {
        springTrap(index, pc);
    }
    logEvent("use " + scene_.entities[index].tag);
    effects_->objectSound(index, ObjectSound::Used);
    runHook("OnUsed", index, pc);
    if (index >= scene_.entities.size()) {
        return UseOutcome::Used;
    }
    // Only a placeable with an inventory is a container.
    if (scene_.entities[index].hasInventory && openLoot(index)) {
        return UseOutcome::Looted;
    }
    if (!scene_.entities[index].conversation.empty() && !dialogueView_.active) {
        startDialogue(index);
    }
    return UseOutcome::Used;
}

// ---- GameSession: control, tokens, factions, galaxy map ---------------------

bool GameSession::controlLocked() const
{
    return sim_->noClicksRemaining > 0.0f || sim_->restrictMode;
}

bool GameSession::controlledRunsScriptActions() const
{
    const auto found = sim_->actors.find(controlledObject());
    if (found == sim_->actors.end()) {
        return false;
    }
    for (const ActorAction& action : found->second.queue) {
        if (!action.userIssued) {
            return true;
        }
    }
    return false;
}

void GameSession::releaseControl()
{
    sim_->noClicksRemaining = 0.0f;
    sim_->restrictMode = false;
    sim_->restrictHeld = 0.0f;
    sim_->fade = FadeState{};
}

#if defined(_WIN32)
extern "C" __declspec(dllimport) int __stdcall GetKeyNameTextW(long lParam, wchar_t* lpString, int cchSize);
#endif

namespace {

#if defined(_WIN32)
// Retail key id (keymap.2da language0, swkotor.ini [Keymapping]) to DirectInput scancode, as the
// key table builder 005e1880 stores them (param_1[id + 0x59] = DIK, read back by 005e0230).
constexpr std::array<std::pair<int, int>, 104> kKeyIdToDik{{
    {6, 0x1C}, {7, 0xCB}, {8, 0xCD}, {9, 0xC8}, {10, 0xD0}, {11, 0x4F}, {12, 0x50}, {13, 0x51}, {14, 0x4B},
    {15, 0x4C}, {16, 0x4D}, {17, 0x47}, {18, 0x48}, {19, 0x49}, {20, 0x52}, {21, 0x53}, {22, 0x4A}, {23, 0x4E},
    {24, 0x2A}, {25, 0x36}, {26, 0x38}, {27, 0xB8}, {28, 0x1D}, {29, 0x9D}, {30, 0x0F}, {31, 0x01}, {32, 0xC7},
    {33, 0xCF}, {34, 0xC9}, {35, 0xD1}, {36, 0xD2}, {37, 0xD3}, {38, 0xB7}, {39, 0x3B}, {40, 0x3C}, {41, 0x3D},
    {42, 0x3E}, {43, 0x3F}, {44, 0x40}, {45, 0x41}, {46, 0x42}, {47, 0x43}, {48, 0x44}, {49, 0x57}, {50, 0x58},
    {51, 0x1E}, {52, 0x30}, {53, 0x2E}, {54, 0x20}, {55, 0x12}, {56, 0x21}, {57, 0x22}, {58, 0x23}, {59, 0x17},
    {60, 0x24}, {61, 0x25}, {62, 0x26}, {63, 0x32}, {64, 0x31}, {65, 0x18}, {66, 0x19}, {67, 0x10}, {68, 0x13},
    {69, 0x1F}, {70, 0x14}, {71, 0x16}, {72, 0x2F}, {73, 0x11}, {74, 0x2D}, {75, 0x15}, {76, 0x2C}, {77, 0x02},
    {78, 0x03}, {79, 0x04}, {80, 0x05}, {81, 0x06}, {82, 0x07}, {83, 0x08}, {84, 0x09}, {85, 0x0A}, {86, 0x0B},
    {87, 0x39}, {88, 0x9C}, {89, 0x3A}, {90, 0xC5}, {91, 0x64}, {92, 0x65}, {93, 0x66}, {94, 0x0C}, {95, 0x0D},
    {96, 0x0E}, {97, 0x1A}, {98, 0x1B}, {99, 0x27}, {100, 0x28}, {101, 0x29}, {102, 0x2B}, {103, 0x33},
    {104, 0x34}, {105, 0x35}, {106, 0x37}, {107, 0xB3}, {108, 0xB5}, {110, 0x00},
}};
#endif

// Retail names a key with DirectInput's own object name (005e3d10 calls the keyboard device's
// GetObjectInfo), which is the system's key name for the scancode. Off Windows the shipped
// keymap.2da "character" text stands in.
std::string keyDisplayName(int keyId, const std::string& fallback)
{
#if defined(_WIN32)
    for (const auto& [id, dik] : kKeyIdToDik) {
        if (id != keyId || dik == 0) {
            continue;
        }
        const long lParam = (static_cast<long>(dik & 0x7F) << 16) | ((dik & 0x80) != 0 ? (1L << 24) : 0L);
        wchar_t name[80] = {};
        const int length = GetKeyNameTextW(lParam, name, 80);
        if (length > 0) {
            std::string out;
            for (int i = 0; i < length; ++i) {
                out.push_back(name[i] < 0x100 ? static_cast<char>(name[i]) : '?'); // Latin-1 into the 1252 fonts
            }
            return out;
        }
    }
#else
    (void)keyId;
#endif
    return fallback;
}

} // namespace

// Retail CTlkTable::ParseTokens (0041dd30): "<<" is a literal '<'; "<CUSTOMn>" is the module's
// SetCustomToken text; any other <Name> is looked up by exact, case-sensitive name in
// stringtokens.2da (loaded by 0041e5a0) and resolved by CSWTlkTable's token callback
// (00674b90) against the token object, which the dialogue sets to the player's creature
// (0062e100). An unknown or unclosed token prints "<UNRECOGNIZED TOKEN>".
std::string GameSession::substituteTokens(std::string text) const
{
    if (!stringTokensLoaded_) {
        stringTokensLoaded_ = true;
        auto& install = const_cast<kotor::Install&>(install_);
        if (auto data = install.find("stringtokens", kotor::resType(kotor::ResType::TwoDa)); data.has_value()) {
            stringTokens_ = kotor::TwoDa::parse(std::move(*data), "stringtokens.2da");
        }
        if (auto data = install.find("keymap", kotor::resType(kotor::ResType::TwoDa)); data.has_value()) {
            keymapTable_ = kotor::TwoDa::parse(std::move(*data), "keymap.2da");
        }
        if (auto data = install.find("classes", kotor::resType(kotor::ResType::TwoDa)); data.has_value()) {
            classesTable_ = kotor::TwoDa::parse(std::move(*data), "classes.2da");
        }
    }
    const auto tlkText = [&](std::int64_t strref, int gender) -> std::string {
        if (!tlk_.has_value() || strref < 0) {
            return {};
        }
        return tlk_->text(static_cast<std::uint32_t>(strref), gender);
    };
    const auto number = [](const std::string& cell) -> std::int64_t {
        return cell.empty() || cell == "****" ? -1 : std::strtoll(cell.c_str(), nullptr, 10);
    };
    const int gender = std::clamp(character_.gender, 0, 1);
    const auto resolve = [&](const std::string& name, std::string& out) -> bool {
        if (!stringTokens_.has_value()) {
            return false;
        }
        const kotor::TwoDa& table = *stringTokens_;
        const int tokenColumn = table.columnIndex("token");
        if (tokenColumn < 0) {
            return false;
        }
        for (std::size_t row = 0; row < table.rowCount(); ++row) {
            if (table.cell(row, static_cast<std::size_t>(tokenColumn)) != name) {
                continue;
            }
            const auto field = [&](const char* column) {
                const int index = table.columnIndex(column);
                return index < 0 ? std::int64_t{-1} : number(table.cell(row, static_cast<std::size_t>(index)));
            };
            const std::int64_t action = field("actioncode");
            const std::int64_t fallback = field("default");
            const std::array<std::int64_t, 4> strrefs{field("strref1"), field("strref2"), field("strref3"),
                                                       field("strref4")};
            switch (action) {
            case 0:
                out = tlkText(strrefs[0], gender);
                return true;
            case 1:
                out = tlkText(strrefs[static_cast<std::size_t>(gender)], gender);
                return true;
            case 2: // first and last name, a space between when both are set (00647ce0)
            case 3:
                out = character_.name;
                return true;
            case 4: // K1's player creature has no last name
                out.clear();
                return true;
            case 8:
            case 9: { // CSWClass::GetNameText / lower name (005be0e0, 005be180): classes.2da name, lower
                out.clear();
                if (classesTable_.has_value() && character_.classId >= 0
                    && character_.classId < static_cast<std::int32_t>(classesTable_->rowCount())) {
                    const int column = classesTable_->columnIndex(action == 8 ? "name" : "lower");
                    if (column >= 0) {
                        out = tlkText(number(classesTable_->cell(static_cast<std::size_t>(character_.classId),
                                                                 static_cast<std::size_t>(column))),
                                      gender);
                    }
                }
                return true;
            }
            case 10:
                out = std::to_string(character_.level);
                return true;
            case 0x18: // controller glyph: the default value printed with "%c" (0073e2f0)
                out = std::string(1, static_cast<char>(fallback));
                return true;
            case 0x19: {
                // A keymap event: the name of its bound key. Events 200..279 are keymap.2da row
                // event - 200; the paired axis events from 280 name their row by the token name.
                out = tlkText(0, gender);
                if (!keymapTable_.has_value()) {
                    return true;
                }
                const kotor::TwoDa& keys = *keymapTable_;
                const int nameColumn = keys.columnIndex("name");
                const int idColumn = keys.columnIndex("language0");
                const int charColumn = keys.columnIndex("character");
                std::size_t keyRow = keys.rowCount();
                if (fallback >= 200 && fallback < 280) {
                    keyRow = static_cast<std::size_t>(fallback - 200);
                } else if (nameColumn >= 0) {
                    for (std::size_t r = 0; r < keys.rowCount(); ++r) {
                        if (keys.cell(r, static_cast<std::size_t>(nameColumn)) == name) {
                            keyRow = r;
                            break;
                        }
                    }
                }
                if (keyRow < keys.rowCount() && idColumn >= 0) {
                    const std::int64_t keyId = number(keys.cell(keyRow, static_cast<std::size_t>(idColumn)));
                    if (keyId > 0) {
                        out = keyDisplayName(static_cast<int>(keyId),
                                             charColumn >= 0 ? keys.cell(keyRow, static_cast<std::size_t>(charColumn))
                                                             : std::string{});
                    }
                }
                return true;
            }
            case 0x1a: { // mouse buttons, strrefs 0xbd62..0xbd65 (00674b90; swapped when left-handed)
                static constexpr std::array<std::uint32_t, 4> kMouse{0xbd63, 0xbd62, 0xbd65, 0xbd64};
                out = fallback >= 0 && fallback < 4 ? tlkText(kMouse[static_cast<std::size_t>(fallback)], gender)
                                                     : tlkText(0, gender);
                return true;
            }
            default:
                // Cases 0x13..0x16 print nothing in retail. ENGINE CHOICE: race, subrace, alignment,
                // game time and player name (00674b90 cases 5-7, 0xb-0x12, 0x17) are not built and
                // print nothing; the shipped K1 text was not found to use them.
                out.clear();
                return true;
            }
        }
        return false;
    };

    std::string result;
    std::size_t at = 0;
    while (at < text.size()) {
        const char c = text[at];
        if (c != '<') {
            result.push_back(c);
            ++at;
            continue;
        }
        if (at + 1 < text.size() && text[at + 1] == '<') {
            result.push_back('<');
            at += 2;
            continue;
        }
        const std::size_t close = text.find('>', at + 1);
        std::string value = "<UNRECOGNIZED TOKEN>";
        if (close == std::string::npos) {
            result += value;
            break;
        }
        const std::string name = text.substr(at + 1, close - at - 1);
        if (name.size() >= 7 && name.compare(0, 6, "CUSTOM") == 0
            && std::all_of(name.begin() + 6, name.end(), [](unsigned char d) { return std::isdigit(d) != 0; })) {
            const auto it = sim_->customTokens.find(std::atoi(name.c_str() + 6));
            if (it != sim_->customTokens.end()) {
                value = it->second;
            }
        } else if (!name.empty()) {
            std::string resolved;
            if (resolve(name, resolved)) {
                value = std::move(resolved);
            }
        }
        result += value;
        at = close + 1;
    }
    return result;
}

bool GameSession::setObjectFaction(std::uint32_t object, int faction)
{
    if (faction < 0) {
        return false;
    }
    ScriptApi api{*this};
    const std::size_t index = api.entityFor(object);
    if (index == kNone || scene_.entities[index].kind != kotor::EntityKind::Creature) {
        return false;
    }
    scene_.entities[index].faction = static_cast<std::uint32_t>(faction);
    // A scripted change replaces the hostile override a spawn may carry.
    scene_.entities[index].hostileOverride = false;
    if (script::GameObject* entry = scriptWorld_.get(object); entry != nullptr) {
        entry->attrs["faction"] = static_cast<std::int64_t>(faction);
    }
    refreshHostility();
    logEvent("faction " + scene_.entities[index].tag + " -> " + std::to_string(faction)
             + (scene_.entities[index].hostile ? " (hostile)" : ""));
    return true;
}

bool GameSession::selectPlanet(std::int32_t planet)
{
    GalaxyMapState& map = sim_->galaxy;
    if (!map.open || planet < 0 || static_cast<std::size_t>(planet) >= kPlanetSlots
        || !map.available[static_cast<std::size_t>(planet)]
        || !map.selectable[static_cast<std::size_t>(planet)]) {
        return false;
    }
    map.selected = planet;
    map.open = false;
    logEvent("galaxy map: selected planet " + std::to_string(planet));
    // The engine names this script itself (k_sup_galaxymap is a literal in the
    // binary at 0075497c, referenced from 00695980); planetary.2da has no script column.
    runScriptWith("k_sup_galaxymap", scriptWorld_.pc, ScriptContext{});
    return true;
}

std::vector<std::pair<std::int32_t, std::string>> GameSession::galaxyPlanetNames()
{
    std::vector<std::pair<std::int32_t, std::string>> out;
    auto data = install_.find("planetary", 2017);
    if (!data.has_value()) {
        return out;
    }
    try {
        const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "planetary.2da");
        for (std::size_t row = 0; row < table.rowCount() && row < kPlanetSlots; ++row) {
            std::string name = table.cell(row, static_cast<std::size_t>(table.columnIndex("label")));
            const std::string strref = table.cell(row, static_cast<std::size_t>(table.columnIndex("name")));
            if (tlk_.has_value() && !strref.empty() && strref != "****") {
                const std::string resolved = tlk_->text(static_cast<std::uint32_t>(std::atoi(strref.c_str())));
                if (!resolved.empty()) {
                    name = resolved;
                }
            }
            out.emplace_back(static_cast<std::int32_t>(row), std::move(name));
        }
    } catch (const kotor::FormatError&) {
    }
    return out;
}

bool GameSession::mapPinEnabled(const std::string& tag) const
{
    return sim_->mapPinsEnabled.contains(lowerText(tag));
}

bool GameSession::mapRevealed(kotor::Vec3 point) const
{
    for (const MapRevealRecord& record : sim_->mapReveals) {
        if (record.module != module_) {
            continue;
        }
        if (record.radius < 0 || distance2(record.point, point) <= static_cast<float>(record.radius)) {
            return true;
        }
    }
    return false;
}

// ---- GameSession: encounters ------------------------------------------------

namespace {

// Per-object stats come from the creature's UTC, not from constants.
void applyCreatureTemplate(script::GameObject& object, kotor::Install& install,
                           const std::string& resref, const kotor::Entity& entity)
{
    object.attrs["fortitude"] = static_cast<std::int64_t>(entity.fortSave);
    object.attrs["will"] = static_cast<std::int64_t>(entity.willSave);
    object.attrs["reflex"] = static_cast<std::int64_t>(entity.refSave);
    auto data = install.find(resref, 2027);
    if (!data.has_value()) {
        return;
    }
    try {
        kotor::Gff utc = kotor::Gff::parse(std::move(*data), resref + ".utc");
        const std::uint32_t root = utc.rootIndex();
        if (const kotor::GffField* f = utc.field(root, "ChallengeRating"); f != nullptr) {
            object.attrs["challenge_rating"] = static_cast<std::int64_t>(utc.number(*f));
        }
        if (const kotor::GffField* f = utc.field(root, "GoodEvil"); f != nullptr) {
            object.attrs["good_evil"] = static_cast<std::int64_t>(utc.integer(*f));
        }
        std::int64_t level = 0;
        std::int64_t firstClass = -1;
        if (const kotor::GffField* list = utc.field(root, "ClassList"); list != nullptr) {
            for (const std::uint32_t item : utc.list(*list)) {
                if (const kotor::GffField* f = utc.field(item, "ClassLevel"); f != nullptr) {
                    level += utc.integer(*f);
                } else if (const kotor::GffField* g = utc.field(item, "Level"); g != nullptr) {
                    level += utc.integer(*g);
                }
                if (firstClass < 0) {
                    if (const kotor::GffField* f = utc.field(item, "Class"); f != nullptr) {
                        firstClass = utc.integer(*f);
                    }
                }
            }
        }
        if (level > 0) {
            object.attrs["level"] = level;
        }
        if (firstClass >= 0) {
            object.attrs["class_id"] = firstClass;
        }
    } catch (const kotor::FormatError&) {
    }
}

bool allDead(const kotor::Scene& scene, const EncounterState& state)
{
    for (const std::size_t entity : state.entities) {
        if (entity < scene.entities.size() && !scene.entities[entity].dead) {
            return false;
        }
    }
    return true;
}

} // namespace

namespace {

bool pointInEncounter(const kotor::EncounterVolume& volume, kotor::Vec3 point)
{
    // Even-odd test on the XY polygon.
    bool inside = false;
    const std::vector<kotor::Vec3>& v = volume.vertices;
    for (std::size_t i = 0, j = v.size() - 1; i < v.size(); j = i++) {
        if ((v[i].y > point.y) != (v[j].y > point.y)
            && point.x < (v[j].x - v[i].x) * (point.y - v[i].y) / (v[j].y - v[i].y) + v[i].x) {
            inside = !inside;
        }
    }
    return inside;
}

// UTC total class levels (CSWSCreatureStats::GetLevel), for creatures that are not party members.
std::int32_t utcTotalLevel(kotor::Install& install, const std::string& resref)
{
    auto data = install.find(resref, 2027);
    if (!data.has_value()) {
        return 1;
    }
    try {
        kotor::Gff utc = kotor::Gff::parse(std::move(*data), resref + ".utc");
        std::int32_t level = 0;
        if (const kotor::GffField* list = utc.field(utc.rootIndex(), "ClassList"); list != nullptr) {
            for (const std::uint32_t item : utc.list(*list)) {
                if (const kotor::GffField* f = utc.field(item, "ClassLevel"); f != nullptr) {
                    level += utc.integer(*f);
                } else if (const kotor::GffField* g = utc.field(item, "Level"); g != nullptr) {
                    level += utc.integer(*g);
                }
            }
        }
        return std::max(level, 1);
    } catch (const kotor::FormatError&) {
        return 1;
    }
}

} // namespace

// Encounter creature selection. Retail never spawns "RecCreatures of the list": CSWSEncounter works
// out the party's challenge from who stands within 30 m of the entrant (TallyEnemyRadiusPoints,
// 00591af0: every creature hostile to the encounter's faction, 1.5^level, a creature that is not in
// the party counts at half its level), turns it into an encounter level (CalculateSpawnPool, 005931d0)
// and a point budget, and picks list creatures to spend it (BuildSpawnList, 005935d0; see
// EncounterPlanner.cpp). The picks become the spawn list (SpawnIfAppropriate 00593be0 sets Started);
// AIUpdate 00593fb0 then spawns one of them per update (spawnNextEncounterCreature). Returns the
// number of creatures picked.
std::int32_t GameSession::spawnEncounterWave(std::size_t encounterIndex)
{
    if (encounterIndex >= scene_.encounters.size() || encounterIndex >= encounterStates_.size()) {
        return 0;
    }
    const kotor::EncounterVolume volume = scene_.encounters[encounterIndex];
    const kotor::EncounterTemplate& encounter = volume.templateData;
    EncounterState& state = encounterStates_[encounterIndex];
    if (!encounter.active || encounter.creatures.empty()) {
        return 0;
    }

    // The entrant: the controlled character, or a party member inside the volume when it is not.
    kotor::Vec3 entrant = controlledPosition();
    std::size_t entrantEntity = kNone;
    if (!pointInEncounter(volume, entrant)) {
        for (std::size_t e = 0; e < scene_.entities.size(); ++e) {
            const kotor::Entity& entity = scene_.entities[e];
            if (entity.partyAvatar && !entity.dead && pointInEncounter(volume, entity.position)) {
                entrant = entity.position;
                entrantEntity = e;
                break;
            }
        }
    }

    const auto lowerCopy = [](std::string text) {
        std::transform(text.begin(), text.end(), text.begin(),
                       [](unsigned char ch) { return static_cast<char>(std::tolower(ch)); });
        return text;
    };
    std::array<float, 4> fractionalMin{0.40f, 0.30f, 0.20f, 0.15f};
    int difficulty = 0;
    {
        const auto number = [](const std::string& cell, double fallback) {
            return cell.empty() || cell == "****" ? fallback : std::strtod(cell.c_str(), nullptr);
        };
        if (auto data = install_.find("fractionalcr", kotor::resType(kotor::ResType::TwoDa)); data.has_value()) {
            const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "fractionalcr.2da");
            const int column = table.columnIndex("min");
            for (std::size_t row = 0; row < 4 && row < table.rowCount() && column >= 0; ++row) {
                fractionalMin[row] = static_cast<float>(
                    number(table.cell(row, static_cast<std::size_t>(column)), static_cast<double>(fractionalMin[row])));
            }
        }
        // ReadEncounterFromGff 00592430: with encdifficulty.2da loaded the level offset is its VALUE
        // at DifficultyIndex; a row that does not exist leaves it 0.
        if (auto data = install_.find("encdifficulty", kotor::resType(kotor::ResType::TwoDa)); data.has_value()) {
            const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "encdifficulty.2da");
            const int column = table.columnIndex("value");
            if (column >= 0 && encounter.difficultyIndex >= 0
                && static_cast<std::size_t>(encounter.difficultyIndex) < table.rowCount()) {
                difficulty = static_cast<int>(number(
                    table.cell(static_cast<std::size_t>(encounter.difficultyIndex),
                               static_cast<std::size_t>(column)), 0.0));
            }
        } else {
            difficulty = encounter.difficulty;
        }
    }

    // TallyEnemyRadiusPoints 00591af0: a box of +-30 m (_DAT_007455dc) around the entrant.
    const auto inBox = [&](kotor::Vec3 p) {
        return p.x >= entrant.x - 30.0f && p.x <= entrant.x + 30.0f && p.y >= entrant.y - 30.0f
            && p.y <= entrant.y + 30.0f;
    };
    const auto hostileToEncounter = [&](std::uint32_t faction) {
        return factions_.hostile(encounter.faction, static_cast<int>(faction));
    };
    float pool = 0.0f;
    if (hostileToEncounter(0) && inBox(position_)) { // the player character, full level
        pool += encounterLevelPoints(character_.level + 1, fractionalMin);
    }
    for (const kotor::Entity& entity : scene_.entities) {
        if (entity.kind != kotor::EntityKind::Creature || entity.dead || !inBox(entity.position)
            || !hostileToEncounter(entity.faction)) {
            continue;
        }
        std::int32_t level = 1;
        if (entity.partyAvatar) {
            for (const CompanionState& companion : companions_) {
                if (lowerCopy(companion.tag) == lowerCopy(entity.tag)) {
                    level = companion.sheet.level;
                    break;
                }
            }
        } else {
            level = utcTotalLevel(install_, entity.templateResref) / 2; // not in the party: half
        }
        pool += encounterLevelPoints(level + 1, fractionalMin); // points(level) = 1.5^level
    }
    if (pool == 0.0f) {
        return 0; // 005931d0 leaves the budget empty and SpawnIfAppropriate spawns nothing
    }
    const int level = encounterLevel(pool, difficulty);

    EncounterPlanner planner;
    planner.fractionalMin = fractionalMin;
    planner.recCreatures = encounter.recCreatures;
    planner.maxCreatures = encounter.maxCreatures;
    for (const std::size_t entity : state.entities) {
        if (entity < scene_.entities.size() && !scene_.entities[entity].dead) {
            ++planner.alive;
        }
    }
    planner.pool = encounterLevelPoints(level, fractionalMin);
    if (!(planner.pool > 0.0f)) {
        return 0;
    }
    for (const kotor::EncounterCreature& creature : encounter.creatures) {
        EncounterListEntry entry;
        entry.resref = creature.resref;
        entry.cr = creature.challengeRating;
        entry.singleSpawn = creature.singleSpawn;
        planner.list.push_back(std::move(entry));
    }
    planner.rand = [this]() { return static_cast<int>(random() & 0x7fffu); };
    planner.prepare();
    const std::vector<EncounterPick> picks = planner.build();
    logEvent("encounter " + encounter.resref + " level " + std::to_string(level) + " pool "
             + std::to_string(planner.pool) + " picks " + std::to_string(picks.size()));
    state.entrant = entrantEntity;
    for (const EncounterPick& pickEntry : picks) {
        state.pending.push_back(pickEntry.resref);
    }
    state.resetTimer = 0.0f;
    return static_cast<std::int32_t>(picks.size());
}

// SpawnCreatureFromSpawnList 00591ca0, once per encounter AI update while the spawn list is not empty: its first
// creature appears at the spawn point farthest from the entrant (LastEntered +0x2e0, where it stands now) at the
// nearest safe spot within 20 m of it (ComputeSafeLocation 004be860: the point itself, then square rings from
// 1 m growing by a body width). With no safe spot there, or no spawn points, ComputeNonVisibleLocation 004bee30
// looks within 40 m (0x42200000) of the encounter object's own position (+0x90); here a ring search without its
// line-of-sight test. A creature with no place stays first on the list and is tried again on the next update: the
// list's head is removed (006857a0) only after a creature is placed.
bool GameSession::spawnNextEncounterCreature(std::size_t encounterIndex)
{
    if (encounterIndex >= scene_.encounters.size() || encounterIndex >= encounterStates_.size()) {
        return false;
    }
    const kotor::EncounterVolume volume = scene_.encounters[encounterIndex];
    const kotor::EncounterTemplate& encounter = volume.templateData;
    EncounterState& state = encounterStates_[encounterIndex];
    if (state.pending.empty()) {
        return false;
    }
    const std::string resref = state.pending.front();
    const kotor::Vec3 entrant = state.entrant < scene_.entities.size() ? scene_.entities[state.entrant].position
                                                                        : controlledPosition();

    // The spawn point farthest from the entrant (00591ca0).
    const kotor::Vec3 centre = volume.entity < scene_.entities.size() ? scene_.entities[volume.entity].position
                             : volume.vertices.empty()                ? entrant
                                                                      : volume.vertices.front();
    kotor::Vec3 origin = centre;
    float bearing = 0.0f;
    if (!volume.spawnPoints.empty()) {
        float best = 0.0f;
        std::size_t chosen = 0;
        for (std::size_t i = 0; i < volume.spawnPoints.size(); ++i) {
            const kotor::Vec3& p = volume.spawnPoints[i].position;
            const float distance = (p.x - entrant.x) * (p.x - entrant.x) + (p.y - entrant.y) * (p.y - entrant.y)
                + (p.z - entrant.z) * (p.z - entrant.z);
            if (best * best < distance) {
                best = std::sqrt(distance);
                chosen = i;
            }
        }
        origin = volume.spawnPoints[chosen].position;
        bearing = volume.spawnPoints[chosen].bearing;
    }
    constexpr float kBody = 0.35f;
    nav::NavMesh* mesh = navMesh();
    const auto safeAt = [&](kotor::Vec3& p) {
        if (mesh != nullptr && !mesh->empty()) {
            const int tri = mesh->locate(p);
            if (tri < 0) {
                return false;
            }
            p.z = mesh->height(tri, p.x, p.y);
        }
        const auto clear = [&](kotor::Vec3 other) {
            return std::hypot(other.x - p.x, other.y - p.y) >= 2.0f * kBody;
        };
        if (!clear(position_)) {
            return false;
        }
        for (const kotor::Entity& entity : scene_.entities) {
            if (entity.kind == kotor::EntityKind::Creature && !entity.dead && !clear(entity.position)) {
                return false;
            }
        }
        return true;
    };
    // ComputeSafeLocation 004be860: the point itself, then rings of half-width r = 1 m, growing by a
    // body width, up to 20 m. Each ring walks its top and bottom rows, then its side columns.
    const auto safeLocation = [&](kotor::Vec3 point, kotor::Vec3& out) {
        kotor::Vec3 candidate = point;
        if (safeAt(candidate)) {
            out = candidate;
            return true;
        }
        for (float r = 1.0f; r < 20.0f; r += kBody) {
            for (float x = point.x - r; x <= point.x + r; x += kBody) {
                for (const float y : {point.y - r, point.y + r}) {
                    candidate = {x, y, point.z};
                    if (safeAt(candidate)) {
                        out = candidate;
                        return true;
                    }
                }
            }
            for (float y = point.y - r + kBody; y <= point.y + r - kBody; y += kBody) {
                for (const float x : {point.x - r, point.x + r}) {
                    candidate = {x, y, point.z};
                    if (safeAt(candidate)) {
                        out = candidate;
                        return true;
                    }
                }
            }
        }
        return false;
    };

    ScriptApi api{*this};
    std::int32_t spawnedCount = 0;
    {
        kotor::Vec3 position = origin;
        if (!safeLocation(origin, position)) {
            // 004bee30: a safe spot within 40 m of the encounter.
            bool found = false;
            for (float r = 1.0f; r < 40.0f && !found; r += kBody) {
                for (float angle = 0.0f; angle < 6.2831853f && !found; angle += kBody / r) {
                    kotor::Vec3 candidate{centre.x + r * std::cos(angle), centre.y + r * std::sin(angle), centre.z};
                    if (safeAt(candidate)) {
                        position = candidate;
                        found = true;
                    }
                }
            }
            if (!found) {
                return false;
            }
        }
        const std::uint32_t object = spawnScriptCreature(resref, position, bearing);
        const std::size_t entityIndex = api.entityFor(object);
        if (entityIndex == kNone) {
            return false;
        }
        // 006857a0(0): placed, so off the list (the spawn's scripts may have reset the encounter meanwhile).
        if (!state.pending.empty() && state.pending.front() == resref) {
            state.pending.erase(state.pending.begin());
        }
        if (encounter.faction > 0) {
            scene_.entities[entityIndex].faction = static_cast<std::uint32_t>(encounter.faction);
        }
        scene_.entities[entityIndex].hostileOverride = false;
        if (script::GameObject* entry = scriptWorld_.get(object); entry != nullptr) {
            entry->attrs["faction"] = static_cast<std::int64_t>(scene_.entities[entityIndex].faction);
            entry->attrs["encounter_creature"] = static_cast<std::int64_t>(1);
            applyCreatureTemplate(*entry, install_, resref, scene_.entities[entityIndex]);
        }
        state.entities.push_back(entityIndex);
        ++spawnedCount;
    }
    // 00591ca0 counts NumberSpawned (+0x264) per creature.
    state.spawnedCount += spawnedCount;
    state.spawned = state.spawnedCount > 0;
    refreshHostility();
    return true;
}

// Encounters spawn when the player (or, for !PlayerOnly, a party member) walks
// into the volume, not at module load. When the last spawned creature dies the
// encounter goes inactive and its spawned flag clears (CSWSEncounter 00594310:
// +0x238 and +0x278 to 0); only a SpawnOption 1 encounter with Reset set wakes
// again, ResetTime seconds later and while fewer than Respawns waves have come
// (-1 without limit; 00593fb0), and then spawns once someone is inside the volume.
void GameSession::updateEncounterVolumes(float dt)
{
    for (std::size_t i = 0; i < encounterStates_.size() && i < scene_.encounters.size(); ++i) {
        EncounterState& state = encounterStates_[i];
        const kotor::EncounterVolume& volume = scene_.encounters[i];
        if (volume.vertices.size() < 3) {
            continue;
        }
        bool inside = pointInEncounter(volume, controlledPosition());
        if (!inside && !volume.templateData.playerOnly) {
            for (const kotor::Entity& entity : scene_.entities) {
                if (entity.partyAvatar && !entity.dead && pointInEncounter(volume, entity.position)) {
                    inside = true;
                    break;
                }
            }
        }
        const bool entered = inside && !state.inside;
        state.inside = inside;
        const kotor::EncounterTemplate& data = scene_.encounters[i].templateData;
        const auto enter = [&]() {
            // SpawnIfAppropriate 00593be0 asks only Active (+0x238) and Started (+0x278); Exhausted is not read.
            if (!data.active) {
                return;
            }
            if (state.triggered) {
                return;
            }
            const std::size_t entityIndex = volume.entity;
            const std::string resref = data.resref;
            const std::int32_t spawned = spawnEncounterWave(i);
            if (spawned > 0) {
                state.triggered = true;
                logEvent("encounter " + resref + " picked " + std::to_string(spawned));
                runHook("OnEntered", entityIndex, controlledObject());
            }
        };
        if (entered) {
            enter();
        }
        if (state.triggered && state.pending.empty() && allDead(scene_, state)) {
            scene_.encounters[i].templateData.active = false;
            state.triggered = false;
            state.wiped = true;
            state.resetTimer = 0.0f;
        }
        if (!state.wiped || data.spawnOption != 1 || !data.reset || state.respawnsRemaining == 0) {
            continue;
        }
        state.resetTimer += dt;
        if (state.resetTimer < state.resetTime) {
            continue;
        }
        state.resetTimer = 0.0f;
        if (state.respawnsRemaining > 0) {
            --state.respawnsRemaining;
        }
        state.wiped = false;
        scene_.encounters[i].templateData.active = true;
        if (state.inside) {
            enter();
        }
    }
}

// ---- action handlers --------------------------------------------------------

namespace {

int factionOf(const ScriptApi& api, std::uint32_t object)
{
    if (object == api.pc()) {
        return 0;
    }
    const std::size_t index = api.entityFor(object);
    if (index != kNone) {
        // Party members stand in the player's faction (same rule as the combat code, ScriptCombat factionOf).
        if (api.scene().entities[index].partyAvatar) {
            return 0;
        }
        return static_cast<int>(api.scene().entities[index].faction);
    }
    return api.session.factionOfObject(object);
}

kotor::Entity* entityOf(ActionCall& call, std::size_t arg, std::size_t* indexOut = nullptr)
{
    ScriptApi api = call.api();
    const std::size_t index = api.entityFor(call.objectArg(arg));
    if (indexOut != nullptr) {
        *indexOut = index;
    }
    return index == kNone ? nullptr : &api.scene().entities[index];
}

// ---- listening and speech
Cells setListening(ActionCall& call)
{
    WorldSim& sim = call.api().sim();
    const std::uint32_t object = call.objectArg(0);
    if (call.intArg(1) != 0) {
        sim.listening.insert(object);
    } else {
        sim.listening.erase(object);
    }
    return ActionCall::none();
}

Cells getIsListening(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().listening.contains(call.objectArg(0)) ? 1 : 0);
}

Cells setListenPattern(ActionCall& call)
{
    auto& patterns = call.api().sim().listenPatterns[call.objectArg(0)];
    const std::string pattern = call.stringArg(1);
    const std::int32_t number = static_cast<std::int32_t>(call.intArg(2));
    for (auto& existing : patterns) {
        if (existing.second == number) {
            existing.first = pattern;
            return ActionCall::none();
        }
    }
    patterns.emplace_back(pattern, number);
    return ActionCall::none();
}

void speak(ActionCall& call, const std::string& text, std::int64_t volume)
{
    ScriptApi api = call.api();
    WorldSim& sim = api.sim();
    const std::uint32_t speaker = call.self();
    api.log("speak " + std::to_string(speaker) + ": " + text);
    // TALKVOLUME_TALK 0, WHISPER 1, SHOUT 2, SILENT_TALK 3, SILENT_SHOUT 4, PARTY 5.
    const float reach = volume == 1 ? 3.0f : volume == 2 ? 250.0f : volume == 3 ? 35.0f : 1000.0f;
    const bool silentTalk = volume == 3;
    const std::vector<std::uint32_t> listeners(sim.listening.begin(), sim.listening.end());
    for (const std::uint32_t listener : listeners) {
        if (listener == speaker || !api.isAlive(listener)) {
            continue;
        }
        const kotor::Vec3 from = api.position(speaker);
        const kotor::Vec3 to = api.position(listener);
        const float squared = (from.x - to.x) * (from.x - to.x) + (from.y - to.y) * (from.y - to.y)
            + (from.z - to.z) * (from.z - to.z);
        if (squared >= reach * reach) {
            continue;
        }
        if (api.isCreature(listener) && api.isCreature(speaker)) {
            // 004cd760: a creature listener must have heard the speaker (its perception record, flag 2); a silent talk
            // also needs the speaker seen or within 100 squared metres.
            const auto record = api.actor(listener).perceived.find(speaker);
            const std::uint8_t flags = record != api.actor(listener).perceived.end() ? record->second : 0;
            if ((flags & 2) == 0 || (silentTalk && (flags & 1) == 0 && squared >= kSilentTalkSeenRadius)) {
                continue;
            }
        }
        const auto found = sim.listenPatterns.find(listener);
        if (found == sim.listenPatterns.end()) {
            continue;
        }
        for (const auto& [pattern, number] : found->second) {
            if (globMatch(pattern, text)) {
                api.raiseHook(listener, "Dialogue",
                              {{"lastSpeaker", speaker},
                               {"listenPattern", static_cast<std::uint32_t>(number)}});
                break;
            }
        }
    }
}

Cells speakString(ActionCall& call)
{
    speak(call, call.stringArg(0), call.intArg(1));
    return ActionCall::none();
}

// ---- factions
Cells changeToStandardFaction(ActionCall& call)
{
    call.session.setObjectFaction(call.objectArg(0), static_cast<int>(call.intArg(1)));
    return ActionCall::none();
}

Cells changeFaction(ActionCall& call)
{
    ScriptApi api = call.api();
    call.session.setObjectFaction(call.objectArg(0), factionOf(api, call.objectArg(1)));
    return ActionCall::none();
}

Cells changeFactionByFaction(ActionCall& call)
{
    ScriptApi api = call.api();
    const auto from = static_cast<std::uint32_t>(call.intArg(0));
    const int to = static_cast<int>(call.intArg(1));
    for (std::size_t i = 0; i < api.scene().entities.size(); ++i) {
        const kotor::Entity& entity = api.scene().entities[i];
        if (entity.kind == kotor::EntityKind::Creature && entity.faction == from) {
            call.session.setObjectFaction(api.objectFor(i), to);
        }
    }
    return ActionCall::none();
}

Cells getFactionEqual(ActionCall& call)
{
    ScriptApi api = call.api();
    return ActionCall::retInt(factionOf(api, call.objectArg(0)) == factionOf(api, call.objectArg(1)));
}

Cells getStandardFaction(ActionCall& call)
{
    return ActionCall::retInt(factionOf(call.api(), call.objectArg(0)));
}

// GetIsEnemy(target, source=self): the source's standing toward the target.
// Enemy is the engine's hostile standing (< 50, used by combat); friend is 90 and up.
int standing(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::uint32_t target = call.objectArg(0);
    const std::uint32_t source = call.hasArg(1) ? call.objectArg(1) : call.self();
    const int from = factionOf(api, source);
    const int to = factionOf(api, target);
    if (from == to) {
        return 100; // retail 0057cb80: the same faction stands at 100 (the combat code's reputation() does the same).
    }
    return call.session.factions().reputation(from, to);
}

Cells getIsEnemy(ActionCall& call)
{
    return ActionCall::retInt(FactionSystem::hostileStanding(standing(call)) ? 1 : 0);
}

Cells getIsFriend(ActionCall& call)
{
    return ActionCall::retInt(standing(call) >= 90 ? 1 : 0);
}

Cells getIsNeutral(ActionCall& call)
{
    const int value = standing(call);
    return ActionCall::retInt(!FactionSystem::hostileStanding(value) && value < 90 ? 1 : 0);
}

// ---- locks, doors, plot
Cells setLocked(ActionCall& call)
{
    // retail 00543240: stores the flag on the door (+0x2c4) or placeable (+0x260), nothing else.
    if (kotor::Entity* entity = entityOf(call, 0); entity != nullptr
        && (entity->kind == kotor::EntityKind::Door || entity->kind == kotor::EntityKind::Placeable)) {
        entity->locked = call.intArg(1) != 0;
    }
    return ActionCall::none();
}

Cells getLocked(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->locked ? 1 : 0);
}

Cells getIsOpen(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->open ? 1 : 0);
}

Cells lockKeyRequired(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->keyRequired ? 1 : 0);
}

Cells lockLockable(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->lockable ? 1 : 0);
}

Cells lockUnlockDc(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr ? entity->openLockDC : 0);
}

Cells lockLockDc(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr ? entity->closeLockDC : 0);
}

Cells getPlotFlag(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->plot ? 1 : 0);
}

Cells setPlotFlag(ActionCall& call)
{
    if (kotor::Entity* entity = entityOf(call, 0); entity != nullptr) {
        entity->plot = call.intArg(1) != 0;
    }
    return ActionCall::none();
}

// DOOR_ACTION_OPEN 0, UNLOCK 1, BASH 2.
Cells doDoorAction(ActionCall& call)
{
    std::size_t index = kNone;
    if (entityOf(call, 0, &index) == nullptr) {
        return ActionCall::none();
    }
    const std::uint32_t actor = call.self();
    switch (call.intArg(1)) {
    case 0: call.session.openDoor(index, actor); break;
    case 1: call.session.unlockDoor(index, actor); break;
    case 2: call.session.bashDoor(index); break;
    default: break;
    }
    return ActionCall::none();
}

Cells getIsDoorActionPossible(ActionCall& call)
{
    std::size_t index = kNone;
    const kotor::Entity* entity = entityOf(call, 0, &index);
    if (entity == nullptr || entity->kind != kotor::EntityKind::Door) {
        return ActionCall::retInt(0);
    }
    switch (call.intArg(1)) {
    case 0: return ActionCall::retInt(!entity->locked || call.session.playerHasKey(entity->keyName));
    case 1: return ActionCall::retInt(entity->locked && (!entity->keyRequired
                                                          || call.session.playerHasKey(entity->keyName)));
    case 2: return ActionCall::retInt(entity->locked && !entity->plot && entity->hitPoints > 0);
    default: return ActionCall::retInt(0);
    }
}

Cells actionInteractObject(ActionCall& call)
{
    std::size_t index = kNone;
    if (entityOf(call, 0, &index) != nullptr) {
        call.session.useObjectImpl(index, false);
    }
    return ActionCall::none();
}

Cells getTransitionTarget(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    if (entity == nullptr || entity->linkedTo.empty()) {
        return ActionCall::retObject(script::kObjectInvalid);
    }
    return ActionCall::retObject(call.session.objectForTag(entity->linkedTo));
}

// ---- traps
Cells isTrapped(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && entity->trapFlag && !entity->trapDisarmed ? 1 : 0);
}

template <bool kotor::Entity::*Flag>
Cells entityFlag(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr && (entity->*Flag) ? 1 : 0);
}

template <std::int32_t kotor::Entity::*Field>
Cells entityInt(ActionCall& call)
{
    const kotor::Entity* entity = entityOf(call, 0);
    return ActionCall::retInt(entity != nullptr ? entity->*Field : 0);
}

Cells setTrapDetectedBy(ActionCall& call)
{
    kotor::Entity* entity = entityOf(call, 0);
    if (entity == nullptr || !entity->trapFlag) {
        return ActionCall::retInt(0);
    }
    entity->trapDetected = true;
    return ActionCall::retInt(1);
}

Cells setTrapDisabled(ActionCall& call)
{
    if (kotor::Entity* entity = entityOf(call, 0); entity != nullptr) {
        entity->trapDisarmed = true;
    }
    return ActionCall::none();
}

Cells nearestTrap(ActionCall& call)
{
    ScriptApi api = call.api();
    const kotor::Vec3 from = api.position(call.objectArg(0));
    const bool detectedOnly = call.intArg(1, 1) != 0;
    float best = 1.0e9f;
    std::size_t found = kNone;
    for (std::size_t i = 0; i < api.scene().entities.size(); ++i) {
        const kotor::Entity& entity = api.scene().entities[i];
        if (!entity.trapFlag || entity.trapDisarmed || (detectedOnly && !entity.trapDetected)) {
            continue;
        }
        const float distance = distance2(from, entity.position);
        if (distance < best) {
            best = distance;
            found = i;
        }
    }
    return ActionCall::retObject(found == kNone ? script::kObjectInvalid : api.objectFor(found));
}

// ---- encounters
std::size_t encounterOf(ActionCall& call, std::size_t arg)
{
    ScriptApi api = call.api();
    const std::size_t entity = api.entityFor(call.objectArg(arg));
    if (entity == kNone) {
        return kNone;
    }
    for (std::size_t i = 0; i < api.scene().encounters.size(); ++i) {
        if (api.scene().encounters[i].entity == entity) {
            return i;
        }
    }
    return kNone;
}

Cells getEncounterActive(ActionCall& call)
{
    const std::size_t i = encounterOf(call, 0);
    return ActionCall::retInt(i != kNone && call.api().scene().encounters[i].templateData.active);
}

Cells setEncounterActive(ActionCall& call)
{
    if (const std::size_t i = encounterOf(call, 1); i != kNone) {
        call.api().scene().encounters[i].templateData.active = call.intArg(0) != 0;
    }
    return ActionCall::none();
}

Cells getEncounterSpawnsMax(ActionCall& call)
{
    const std::size_t i = encounterOf(call, 0);
    return ActionCall::retInt(i != kNone ? call.api().scene().encounters[i].templateData.maxCreatures : 0);
}

Cells setEncounterSpawnsMax(ActionCall& call)
{
    if (const std::size_t i = encounterOf(call, 1); i != kNone) {
        call.api().scene().encounters[i].templateData.maxCreatures = static_cast<std::int32_t>(call.intArg(0));
    }
    return ActionCall::none();
}

Cells getEncounterSpawnsCurrent(ActionCall& call)
{
    const std::size_t i = encounterOf(call, 0);
    if (i == kNone || i >= call.session.encounters().size()) {
        return ActionCall::retInt(0);
    }
    return ActionCall::retInt(call.session.encounters()[i].spawnedCount);
}

Cells getEncounterDifficulty(ActionCall& call)
{
    const std::size_t i = encounterOf(call, 0);
    return ActionCall::retInt(i != kNone ? call.api().scene().encounters[i].templateData.difficulty : 0);
}

Cells setEncounterDifficulty(ActionCall& call)
{
    if (const std::size_t i = encounterOf(call, 1); i != kNone) {
        call.api().scene().encounters[i].templateData.difficulty = static_cast<std::int32_t>(call.intArg(0));
    }
    return ActionCall::none();
}

Cells getIsEncounterCreature(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::size_t entity = api.entityFor(call.objectArg(0));
    for (const EncounterState& state : call.session.encounters()) {
        if (std::find(state.entities.begin(), state.entities.end(), entity) != state.entities.end()) {
            return ActionCall::retInt(1);
        }
    }
    return ActionCall::retInt(0);
}

// ---- cinematic and UI state
FadeState startFade(ActionCall& call, FadeState::Mode mode)
{
    FadeState fade;
    fade.mode = mode;
    fade.wait = static_cast<float>(std::max(0.0, call.floatArg(0)));
    fade.length = static_cast<float>(std::max(0.0, call.floatArg(1)));
    fade.color = {static_cast<float>(call.floatArg(2)), static_cast<float>(call.floatArg(3)),
                  static_cast<float>(call.floatArg(4))};
    // Out starts clear; In starts from the solid colour.
    fade.opacity = mode == FadeState::Mode::In ? 1.0f : 0.0f;
    return fade;
}

Cells fadeOut(ActionCall& call)
{
    call.api().sim().fade = startFade(call, FadeState::Mode::Out);
    return ActionCall::none();
}

Cells fadeIn(ActionCall& call)
{
    call.api().sim().fade = startFade(call, FadeState::Mode::In);
    return ActionCall::none();
}

Cells noClicksFor(ActionCall& call)
{
    call.api().sim().noClicksRemaining =
        std::max(call.api().sim().noClicksRemaining, static_cast<float>(call.floatArg(0)));
    return ActionCall::none();
}

Cells setPlayerRestrictMode(ActionCall& call)
{
    WorldSim& sim = call.api().sim();
    sim.restrictMode = call.intArg(0) != 0;
    sim.restrictHeld = 0.0f;
    return ActionCall::none();
}

Cells getPlayerRestrictMode(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().restrictMode ? 1 : 0);
}

Cells setCustomToken(ActionCall& call)
{
    call.api().sim().customTokens[static_cast<std::int32_t>(call.intArg(0))] = call.stringArg(1);
    return ActionCall::none();
}

Cells setAreaUnescapable(ActionCall& call)
{
    call.api().sim().areaUnescapable = call.intArg(0) != 0;
    return ActionCall::none();
}

Cells getAreaUnescapable(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().areaUnescapable ? 1 : 0);
}

Cells setCameraMode(ActionCall& call)
{
    call.api().sim().cameraMode = static_cast<std::int32_t>(call.intArg(1));
    return ActionCall::none();
}

// Anticlockwise degrees from east, the player's yaw convention.
Cells setCameraFacing(ActionCall& call)
{
    ScriptApi api = call.api();
    api.sim().cameraFacing = static_cast<float>(call.floatArg(0));
    api.sim().cameraFacingSet = true;
    api.setPosition(api.pc(), api.position(api.pc()), api.sim().cameraFacing / kDegrees);
    return ActionCall::none();
}

Cells setLockOrientationInDialog(ActionCall& call)
{
    WorldSim& sim = call.api().sim();
    if (call.intArg(1) != 0) {
        sim.lockOrientation.insert(call.objectArg(0));
    } else {
        sim.lockOrientation.erase(call.objectArg(0));
    }
    return ActionCall::none();
}

Cells setFacing(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::uint32_t self = call.self();
    api.setPosition(self, api.position(self), static_cast<float>(call.floatArg(0)) / kDegrees);
    return ActionCall::none();
}

Cells setFacingPoint(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::uint32_t self = call.self();
    const kotor::Vec3 from = api.position(self);
    const kotor::Vec3 to = call.vectorArg(0);
    api.setPosition(self, from, std::atan2(to.y - from.y, to.x - from.x));
    return ActionCall::none();
}

Cells faceObjectAwayFrom(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::uint32_t self = call.objectArg(0);
    const kotor::Vec3 from = api.position(self);
    const kotor::Vec3 away = api.position(call.objectArg(1));
    api.setPosition(self, from, std::atan2(from.y - away.y, from.x - away.x));
    return ActionCall::none();
}

// ---- map
Cells revealMap(ActionCall& call)
{
    ScriptApi api = call.api();
    MapRevealRecord record;
    record.module = call.session.module();
    record.point = call.vectorArg(0);
    record.radius = static_cast<std::int32_t>(call.intArg(1, -1));
    call.session.markMapAt(record.point, record.radius); // ACT_515
    api.sim().mapReveals.push_back(std::move(record));
    return ActionCall::none();
}

Cells setMapPinEnabled(ActionCall& call)
{
    ScriptApi api = call.api();
    const script::GameObject* pin = call.world.get(call.objectArg(0));
    std::string tag = pin != nullptr ? pin->tag : std::string{};
    if (tag.empty()) {
        if (const kotor::Entity* entity = entityOf(call, 0); entity != nullptr) {
            tag = entity->tag;
        }
    }
    if (!tag.empty()) {
        if (call.intArg(1) != 0) {
            api.sim().mapPinsEnabled.insert(lowerText(tag));
        } else {
            api.sim().mapPinsEnabled.erase(lowerText(tag));
        }
    }
    return ActionCall::none();
}

// ---- galaxy map
bool validPlanet(std::int64_t planet)
{
    return planet >= 0 && static_cast<std::size_t>(planet) < kPlanetSlots;
}

Cells showGalaxyMap(ActionCall& call)
{
    GalaxyMapState& map = call.api().sim().galaxy;
    map.open = true;
    map.highlighted = static_cast<std::int32_t>(call.intArg(0));
    return ActionCall::none();
}

Cells setPlanetSelectable(ActionCall& call)
{
    if (validPlanet(call.intArg(0))) {
        call.api().sim().galaxy.selectable[static_cast<std::size_t>(call.intArg(0))] = call.intArg(1) != 0;
    }
    return ActionCall::none();
}

Cells getPlanetSelectable(ActionCall& call)
{
    return ActionCall::retInt(validPlanet(call.intArg(0))
        && call.api().sim().galaxy.selectable[static_cast<std::size_t>(call.intArg(0))]);
}

Cells setPlanetAvailable(ActionCall& call)
{
    if (validPlanet(call.intArg(0))) {
        call.api().sim().galaxy.available[static_cast<std::size_t>(call.intArg(0))] = call.intArg(1) != 0;
    }
    return ActionCall::none();
}

Cells getPlanetAvailable(ActionCall& call)
{
    return ActionCall::retInt(validPlanet(call.intArg(0))
        && call.api().sim().galaxy.available[static_cast<std::size_t>(call.intArg(0))]);
}

Cells getSelectedPlanet(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().galaxy.selected);
}

// ---- the ending ------------------------------------------------------------

constexpr float kEndGamePanelSeconds = 5.0f;   // retail 00535570
constexpr float kCreditFadeSeconds = 1.0f;     // retail 0068f790
constexpr float kCreditHoldSeconds = 3.0f;
constexpr float kCreditGapSeconds = 2.0f;
// Inferred, not proved: retail scrolls the last page one line per 305.0 / line count
// seconds (0068f6f0, DAT_007a2670), which puts the whole scroll near this figure.
constexpr float kCreditScrollSeconds = 305.0f;

// ACT_564 EndGame(nShowEndGameGui = TRUE) 00535570.
Cells endGame(ActionCall& call)
{
    GameEndingState& ending = call.api().sim().ending;
    const bool show = call.intArg(0, 1) != 0;
    ending.pending = true;
    ending.showGui = show;
    ending.timer = show ? kEndGamePanelSeconds : 0.0f;
    return ActionCall::none();
}

// ACT_518 StartCreditSequence(bTransparentBackground) 005473e0 -> 005f4c60: makes the
// panel from credits.2da unless one is already up.
Cells startCreditSequence(ActionCall& call)
{
    ScriptApi api = call.api();
    GameEndingState& ending = api.sim().ending;
    if (ending.credits) {
        return ActionCall::none();
    }
    ending.creditPages.clear();
    if (auto data = api.install().find("credits", 2017); data.has_value()) {
        const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "credits.2da");
        for (std::size_t row = 0; row < table.rowCount(); ++row) {
            const std::string text = table.cell(std::to_string(row), "name");
            ending.creditPages.push_back(text.empty() || text == "****" ? -1 : std::atoi(text.c_str()));
        }
    }
    ending.credits = !ending.creditPages.empty();
    ending.creditsTransparent = call.intArg(0) != 0;
    ending.creditPage = 0;
    ending.creditFadeIn = true;
    ending.creditClock = 0.0f;
    ending.creditOpacity = 0.0f;
    ending.creditScrollLeft = kCreditScrollSeconds;
    return ActionCall::none();
}

// ACT_519 IsCreditSequenceInProgress 005473b0 -> 005ee1e0.
Cells isCreditSequenceInProgress(ActionCall& call)
{
    return ActionCall::retInt(call.api().sim().ending.credits ? 1 : 0);
}

// ---- cinematic and UI requests ----------------------------------------------

// ACT_461 SetDialogPlaceableCamera 00546a80: only while a conversation runs.
Cells setDialogPlaceableCamera(ActionCall& call)
{
    const std::int32_t camera = static_cast<std::int32_t>(call.intArg(0));
    if (call.api().session.setDialoguePlaceableCamera(camera)) {
        call.api().sim().presentation.dialogPlaceableCamera = camera;
    }
    return ActionCall::none();
}

// ACT_738 PlayRoomAnimation 00540dd0: ignored unless the room is in the layout. Retail then
// plays the room model's clip "scriptloop0%d" (below 10) or "scriptloop%d" through CSWCRoom::
// PlayAnimation 00646180 (speed 1.0, flags 8). end_m01aa's m12aa_01q carries scriptloop01..10, one
// per skybox. kotor::setRoomClip restarts that clip at time 0, looping, on the room's script
// geometry (kotor/Geometry.cpp markRoomScriptMeshes); GameSession advances it each frame.
Cells playRoomAnimation(ActionCall& call)
{
    ScriptApi api = call.api();
    const std::string room = lowerText(call.stringArg(0));
    for (const kotor::LytRoom& known : api.scene().rooms) {
        if (lowerText(known.room) == room) {
            const std::int32_t animation = static_cast<std::int32_t>(call.intArg(1));
            api.sim().presentation.roomAnimations[room] = animation;
            const std::string clip = (animation < 10 ? "scriptloop0" : "scriptloop") + std::to_string(animation);
            kotor::setRoomClip(api.scene(), known.room, clip);
            break;
        }
    }
    return ActionCall::none();
}

// ACT_430 MusicBattlePlay 005400c0: the area's battle track.
Cells musicBattlePlay(ActionCall& call)
{
    GameSession& session = call.api().session;
    call.api().sim().presentation.battleMusic = true;
    if (AudioSystem* audio = session.audioOrNull()) {
        audio->playMusic(call.api().scene().areaAudio.musicBattleId);
    }
    return ActionCall::none();
}

// ACT_431 MusicBattleStop 005400c0, shared body: back to the area's own track.
Cells musicBattleStop(ActionCall& call)
{
    GameSession& session = call.api().session;
    call.api().sim().presentation.battleMusic = false;
    if (AudioSystem* audio = session.audioOrNull()) {
        audio->playMusic(call.api().scene().areaAudio.musicDayId);
    }
    return ActionCall::none();
}

// ACT_765 SetMusicVolume 00547ef0.
Cells setMusicVolume(ActionCall& call)
{
    const float volume = static_cast<float>(call.floatArg(0, 1.0));
    call.api().sim().presentation.musicVolume = volume;
    if (AudioSystem* audio = call.api().session.audioOrNull()) {
        audio->mixer().setBusVolume(audio::Bus::Music, volume);
    }
    return ActionCall::none();
}

// ACT_760 HoldWorldFadeInForDialog 00547e30: dialog field +0xb98.
Cells holdWorldFadeInForDialog(ActionCall& call)
{
    call.api().sim().presentation.holdFadeInForDialog = true;
    return ActionCall::none();
}

// ACT_749 ResetDialogState 00547bc0 -> 0062ec60(0): clears the dialog-active flag and the
// fade hold. It does not end a running conversation here: shipped callers use it to
// recover, and the retail teardown of the conversation object was not traced.
Cells resetDialogState(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.holdFadeInForDialog = false;
    call.api().setDialoguePaused(false);
    return ActionCall::none();
}

// ACT_757 CancelPostDialogCharacterSwitch 00547d20 sets dialog +0xba4 invalid. This
// engine has no switch queued for after a conversation, so nothing can be pending; the
// call is recorded for the bot and the log only.
Cells cancelPostDialogCharacterSwitch(ActionCall& call)
{
    call.api().log("post-dialog character switch cancelled");
    return ActionCall::none();
}

// ACT_152 SetReturnStrref 005434c0: the Return button on the area transition menu.
Cells setReturnStrref(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.returnOption = call.intArg(0) != 0;
    shown.returnStrref = static_cast<std::int32_t>(call.intArg(1));
    shown.returnQueryStrref = static_cast<std::int32_t>(call.intArg(2));
    return ActionCall::none();
}

// ACT_354 ShowUpgradeScreen 00543990.
Cells showUpgradeScreen(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.upgradeItem = call.objectArgOrInvalid(0);
    shown.upgradeScreen = true;
    return ActionCall::none();
}

// ACT_265 ShowLevelUpGUI 00543870: reports whether the player can level.
Cells showLevelUpGui(ActionCall& call)
{
    ScriptApi api = call.api();
    const bool can = api.session.canLevelUp();
    api.sim().presentation.levelUpScreen = can;
    return ActionCall::retInt(can ? 1 : 0);
}

// ACT_517 ShowTutorialWindow 00547340: window 0 is tutorial.2da row 9, 1 is row 40, 2 is row 42,
// and any other number does nothing. 005f4120 then queues it unless it was shown before or tutorials
// are off (0062f420).
Cells showTutorialWindow(ActionCall& call)
{
    const std::int32_t window = static_cast<std::int32_t>(call.intArg(0));
    static constexpr std::int32_t rows[3] = {9, 40, 42};
    if (window >= 0 && window < 3) {
        call.api().session.showTutorial(rows[window]);
    }
    return ActionCall::none();
}

// ACT_57 PauseGame 00546590. Held as a request: the frontend stops the world until the
// player acknowledges it, so a test or bot driving update() directly keeps its clock.
Cells pauseGame(ActionCall& call)
{
    call.api().sim().presentation.scriptPaused = call.intArg(0) != 0;
    return ActionCall::none();
}

// ACT_268 SetButtonMashCheck 00546a40.
Cells setButtonMashCheck(ActionCall& call)
{
    call.api().sim().presentation.buttonMashCheck = static_cast<std::int32_t>(call.intArg(0));
    return ActionCall::none();
}

// ACT_53 GetSubScreenID 005464d0: SUBSCREEN_ID_* for the open panel. k_pend_screenchg,
// its only caller, is referenced by no module data.
Cells getSubScreenId(ActionCall& call)
{
    switch (call.api().session.activePanel()) {
    case UiPanel::Inventory:
        return ActionCall::retInt(2);
    case UiPanel::Character:
        return ActionCall::retInt(3);
    case UiPanel::Journal:
        return ActionCall::retInt(6);
    default:
        return ActionCall::retInt(0);
    }
}

// ACT_512 DoSinglePlayerAutoSave 00530660. Counted; the frontend owns the save slots.
Cells doSinglePlayerAutoSave(ActionCall& call)
{
    ++call.api().sim().presentation.autosaves;
    call.api().log("autosave requested");
    return ActionCall::none();
}

// ACT_677 PlayVisualAreaEffect 00541280: recorded for the renderer.
Cells playVisualAreaEffect(ActionCall& call)
{
    ScriptApi api = call.api();
    kotor::Vec3 at = api.position(api.self());
    if (const LocationData* location = api.sim().engine.get<LocationData>(call.engineArg(1))) {
        at = location->position;
    }
    api.sim().presentation.areaVisuals.push_back({static_cast<std::int32_t>(call.intArg(0)), at});
    EffectDirector::Spawn request; // drawn by game/Effects.cpp
    request.vfx = static_cast<std::int32_t>(call.intArg(0));
    request.place = at;
    api.session.effects().spawn(request);
    return ActionCall::none();
}

// ACT_671 BarkString(oCreature, strRef). The string is the point: k_ai_master shows the
// low-health warning with it and an invalid speaker. Not a voice-set sound.
Cells barkString(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.lastBarkSpeaker = call.objectArgOrInvalid(0);
    shown.lastBarkStrref = static_cast<std::int32_t>(call.intArg(1));
    ++shown.barkSerial;
    call.api().log("bark strref " + std::to_string(shown.lastBarkStrref));
    return ActionCall::none();
}

// ---- sound objects ----------------------------------------------------------

constexpr std::size_t kNoEntity = static_cast<std::size_t>(-1);

std::size_t soundEntity(ActionCall& call, std::size_t arg)
{
    return call.api().entityFor(call.objectArgOrInvalid(arg));
}

// ACT_745 SoundObjectFadeAndStop 00543e60.
Cells soundObjectFadeAndStop(ActionCall& call)
{
    const std::size_t entity = soundEntity(call, 0);
    if (entity == kNoEntity) {
        return ActionCall::none();
    }
    const float length = std::max(0.0f, static_cast<float>(call.floatArg(1)));
    PresentationState::SoundFade fade;
    fade.entity = static_cast<std::uint32_t>(entity);
    fade.length = length;
    fade.left = length;
    call.api().sim().presentation.soundFades.push_back(fade);
    return ActionCall::none();
}

// ACT_124 SoundObjectSetFixedVariance 00543c30. Held: the mixer has no per-source
// variance, so a read-back through 689 is all it changes.
Cells soundObjectSetFixedVariance(ActionCall& call)
{
    const std::size_t entity = soundEntity(call, 0);
    if (entity != kNoEntity) {
        call.api().sim().presentation.soundFixedVariance[static_cast<std::uint32_t>(entity)]
            = static_cast<float>(call.floatArg(1));
    }
    return ActionCall::none();
}

// ACT_689 SoundObjectGetPitchVariance 00543b10.
Cells soundObjectGetPitchVariance(ActionCall& call)
{
    const PresentationState& shown = call.api().sim().presentation;
    const std::size_t entity = soundEntity(call, 0);
    const auto found = shown.soundFixedVariance.find(static_cast<std::uint32_t>(entity));
    return ActionCall::retFloat(found != shown.soundFixedVariance.end() ? static_cast<double>(found->second) : 0.0);
}

// ACT_771 YavinHackCloseDoor(oDoor) 00548310.
Cells yavinHackCloseDoor(ActionCall& call)
{
    const std::size_t entity = soundEntity(call, 0);
    if (entity != kNoEntity) {
        call.api().session.closeDoor(entity);
    }
    return ActionCall::none();
}

// ACT_370 is a documented no-op: rumble needs a pad motor this build does not drive.
Cells rumbleNoOp(ActionCall&)
{
    return ActionCall::retInt(0);
}

} // namespace

// ---- session accessors for the ending ---------------------------------------

bool GameSession::gameEnded() const { return sim_->ending.ended; }
bool GameSession::gameOverPanelVisible() const { return sim_->ending.gameOverPanel; }
bool GameSession::creditsActive() const { return sim_->ending.credits; }
float GameSession::creditsOpacity() const { return sim_->ending.creditOpacity; }
bool GameSession::creditsOnLastPage() const
{
    const GameEndingState& ending = sim_->ending;
    return ending.credits && ending.creditPage + 1 >= ending.creditPages.size();
}
float GameSession::creditsScrollProgress() const
{
    return creditsOnLastPage() ? std::clamp(1.0f - sim_->ending.creditScrollLeft / kCreditScrollSeconds, 0.0f, 1.0f)
                               : 0.0f;
}
void GameSession::acknowledgeGameEnd() { sim_->ending.ended = false; }
bool GameSession::creditsTransparent() const { return sim_->ending.creditsTransparent; }

std::int32_t GameSession::creditsPageStrref() const
{
    const GameEndingState& ending = sim_->ending;
    return ending.credits && ending.creditPage < ending.creditPages.size()
        ? ending.creditPages[ending.creditPage] : -1;
}

// Retail's skip input was not traced. This closes the panel, which is what 0068f0e0 does.
void GameSession::skipCredits()
{
    sim_->ending.credits = false;
}

std::int32_t GameSession::pendingTutorialWindow() const { return sim_->presentation.tutorialPending; }

void GameSession::showTutorial(std::int32_t row)
{
    PresentationState& shown = sim_->presentation;
    // retail 0062f420: rows below 0x2b, once each, and only while tutorials are on.
    if (row < 0 || row >= 0x2b || !shown.tutorialWindowsEnabled) {
        return;
    }
    if (shown.tutorialsShown.insert(row).second) {
        shown.tutorialPending = row;
        logEvent("tutorial " + std::to_string(row));
    }
}

bool GameSession::partyWiped() const
{
    if (!controlledDead() || !playerDead_) {
        return false;
    }
    for (const CompanionState& companion : companions_) {
        const std::size_t index = const_cast<GameSession*>(this)->findEntity(companion.tag);
        if (index != static_cast<std::size_t>(-1) && !scene_.entities[index].dead
            && scene_.entities[index].hitPoints > 0) {
            return false;
        }
    }
    return true;
}

// retail 004b6da0 TempDeathUpdate calls RunDeathSequence (005f7200) as soon as every party member
// is down: panels hidden, a modal warning box (the message box here), the death camera, a global
// fade to black after 12 s over 1 s; 005f7330 then sets EndGame's pending flag (+0x1a8), which
// 00602eb0 turns into the return to the start screen. OK ends it at once, as EndGame does.
// The death camera is startDeathCamera / tickDeathCamera; the game-speed ramp is below.
void GameSession::updatePartyWipe(float dt)
{
    if (sim_->ending.pending) {
        return;
    }
    if (gameOverShown_) {
        // UpdateDeathSequence 005f7330, each frame of the sequence: the real milliseconds since the last frame
        // (005e9260 / 1000, x 0.001 at 0073d708) add to +0x2cc. The first frame sets the scale +0x2d0 to
        // ln(t x 0.25) x -1.25 (0073edf0, 0074ea18); the game speed (005f2f60, all world and client timers) is then
        // -ln(t x 0.25) / scale + 0.2 up to t = 4 s (0073f404) and 0.2 after: 1.0 on the first frame, easing to
        // a fifth by 4 s. +0x2cc is zeroed only when the app is built (005fbfe0), so a later death in the same
        // session starts past 4 s and goes straight to 0.2; this session keeps it the same way.
        deathRampSeconds_ += dt;
        const float t = deathRampSeconds_;
        if (deathRampFirst_) {
            deathRampFirst_ = false;
            deathRampScale_ = std::log(t * 0.25f) * -1.25f;
        }
        deathGameSpeed_ = 0.2f;
        if (t <= 4.0f && deathRampScale_ != 0.0f) {
            deathGameSpeed_ = -std::log(t * 0.25f) / deathRampScale_ + 0.2f;
        }
        if (!std::isfinite(deathGameSpeed_) || deathGameSpeed_ <= 0.0f) {
            deathGameSpeed_ = 0.2f;
        }
        tickDeathCamera(dt * deathGameSpeed_);
        // retail 005f7330 UpdateDeathSequence: the 12 s global fade (StartGlobalFade delay
        // 12.0, length 1.0 in 005f7200) ends the game by itself. The fade runs on the GUI clock
        // (004adc70 at 006244e0), not the slowed world timers, so the 13 s are real seconds.
        partyWipeTimer_ += dt;
        if (partyWipeTimer_ >= kDeathSequenceSeconds) {
            acknowledgeGameOver();
        }
        return;
    }
    if (!partyWiped()) {
        partyWipeTimer_ = 0.0f;
        return;
    }
    if (partyWipeTimer_ < 0.0f) {
        return; // This wipe already ended the game (00602eb0 tears the world down).
    }
    partyWipeTimer_ += dt;
    if (partyWipeTimer_ >= kPartyWipeSeconds) {
        gameOverShown_ = true;
        partyWipeTimer_ = 0.0f;
        // RunDeathSequence 005f7200: +0x2c0 (sequence on) and +0x2c4 (first frame) set, the death camera made.
        deathRampFirst_ = true;
        deathGameSpeed_ = 1.0f;
        startDeathCamera();
        logEvent("game over");
    }
}

// RunDeathSequence 005f7200 puts a CSWCameraDeath (ctor 0063bbd0) on the scene's camera, aimed at the player
// creature (+0x2d4). The ctor sets the turn rate +0x1c 30, the pitch angle +0x20 90, the distance +0x24 3.0, the
// yaw blend +0x28 0.5, the pitch blend +0x2c 0.01, the distance blend +0x30 0.5, the lift +0x34 0.75 easing to
// +0x38 0 by +0x3c 0.01. SetTarget 0063a770 starts the yaw target at the heading from the camera to the creature
// (004aa0f0: atan2(-x, y)). The camera keeps the position and orientation the view had.
void GameSession::startDeathCamera()
{
    DeathCamera& death = deathCamera_;
    death = DeathCamera{};
    // The player creature; a session whose party leader has no scene entity follows the controlled position.
    const std::size_t target = controlledEntity();
    const kotor::Vec3 body = target < scene_.entities.size() ? scene_.entities[target].position : controlledPosition();
    const SceneCamera view = camera();
    death.eye = view.eye;
    death.fov = view.fovYDegrees > 0.0f ? view.fovYDegrees : 55.0f;
    // The quaternion's yaw and pitch as 004a9f40 / 004aa020 read them, from the camera's up axis (its Y column):
    // yaw atan2(-up.x, up.y), pitch atan2(up.z, |up.xy|), so pitch 0 looks straight down and 90 is level.
    death.yaw = std::atan2(-view.up.x, view.up.y) * kDegrees;
    death.pitch = std::atan2(view.up.z, std::hypot(view.up.x, view.up.y)) * kDegrees;
    const kotor::Vec3 to = body - view.eye;
    death.yawTarget = (std::fabs(to.x) < 1.0e-6f && std::fabs(to.y) < 1.0e-6f) ? 0.0f
                                                                               : std::atan2(-to.x, to.y) * kDegrees;
    death.lift = 0.75f;
    death.target = target;
    death.active = true;
}

// CSWCameraDeath::Update 0063a810, once per frame with the frame time (slowed by the sequence's game speed):
// - the lift eases toward 0 by 1% a frame; the yaw target turns 30 degrees a second, kept in [0, 360);
// - the camera's yaw is raised by whole turns until a turn more would pass the target, then moves half way to it;
//   its pitch (raised by turns below the target 90 - 90 = 0) moves 1% of the way to straight down;
// - the distance is the camera's distance to the creature moved half way to 3.0;
// - the look point is the creature's position lifted by the lift, the eye that distance behind it along the new
//   orientation's +Z (0043e250: the back axis, the quaternion being yaw about Z times pitch about X, 004acac0);
// - a scene cast (Scene vtable +0x38, CHitInfo(0, 0xbfffffff, 0) ignoring the creature) from the look point to
//   0.25 past the eye: on a hit the eye is the crossing plus 0.25 x the face normal (CHitInfo +0x40).
void GameSession::tickDeathCamera(float dt)
{
    DeathCamera& death = deathCamera_;
    if (!death.active) {
        return;
    }
    constexpr float kRadians = 3.14159265358979f / 180.0f;
    death.lift += (0.0f - death.lift) * 0.01f;
    float yawTarget = dt * 30.0f + death.yawTarget;
    if (yawTarget < 0.0f) {
        yawTarget += 360.0f;
    } else if (yawTarget >= 360.0f) {
        yawTarget -= 360.0f;
    }
    death.yawTarget = yawTarget;
    float yaw = death.yaw;
    for (float next = yaw + 360.0f; next < yawTarget; next += 360.0f) {
        yaw = next;
    }
    float pitchTarget = 90.0f - 90.0f;
    if (pitchTarget < 0.0f) {
        pitchTarget += 360.0f;
    }
    float pitch = death.pitch;
    while (pitch < pitchTarget) {
        pitch += 360.0f;
    }
    const float newYaw = (yawTarget - yaw) * 0.5f + yaw;
    const float newPitch = (pitchTarget - pitch) * 0.01f + pitch;
    const kotor::Vec3 feet = death.target < scene_.entities.size() ? scene_.entities[death.target].position
                                                                   : controlledPosition();
    const float distanceNow = kotor::length(feet - death.eye);
    const float distance = (3.0f - distanceNow) * 0.5f + distanceNow;
    const kotor::Vec3 look{feet.x, feet.y, feet.z + death.lift};
    const float sy = std::sin(newYaw * kRadians);
    const float cy = std::cos(newYaw * kRadians);
    const float sp = std::sin(newPitch * kRadians);
    const float cp = std::cos(newPitch * kRadians);
    const kotor::Vec3 back{sp * sy, -sp * cy, cp};
    kotor::Vec3 eye = look + back * distance;
    const kotor::Vec3 away = kotor::normalize(eye - look);
    kotor::Vec3 hit{};
    kotor::Vec3 normal{};
    if (kotor::sceneHitCheck(scene_, look, eye + away * 0.25f, static_cast<std::uint32_t>(death.target), hit, nullptr,
                             &normal) != 0) {
        eye = hit + normal * 0.25f;
    }
    death.eye = eye;
    death.yaw = newYaw;
    death.pitch = newPitch;
}

void GameSession::acknowledgeGameOver()
{
    if (!gameOverShown_) {
        return;
    }
    gameOverShown_ = false;
    // 005f7330 at the end: game speed back to 1.0, +0x2c0 cleared and +0x2c4 set again.
    deathGameSpeed_ = 1.0f;
    deathRampFirst_ = true;
    partyWipeTimer_ = -1.0f; // latched until the party is alive again
    GameEndingState& ending = sim_->ending;
    ending.pending = true;
    ending.showGui = false;
    ending.timer = 0.0f;
}

void GameSession::setTutorialWindowsEnabledForTest(bool enabled)
{
    PresentationState& shown = sim_->presentation;
    shown.tutorialWindowsEnabled = enabled;
    shown.tutorialPending = -1;
    if (enabled) {
        shown.tutorialsShown.clear();
    }
}

void GameSession::killPartyForTest()
{
    playerHp_ = 0;
    character_.hp = 0;
    playerDead_ = true;
    for (const CompanionState& companion : companions_) {
        const std::size_t index = findEntity(companion.tag);
        if (index != static_cast<std::size_t>(-1)) {
            scene_.entities[index].hitPoints = 0;
            scene_.entities[index].dead = true;
        }
    }
}
void GameSession::dismissTutorialWindow() { sim_->presentation.tutorialPending = -1; }
bool GameSession::scriptPauseActive() const { return sim_->presentation.scriptPaused; }
void GameSession::clearScriptPause() { sim_->presentation.scriptPaused = false; }

bool GameSession::setDialoguePlaceableCamera(std::int32_t cameraId)
{
    if (!dialogueView_.active) {
        return false;
    }
    dialogueView_.cameraId = cameraId;
    return true;
}

void GameSession::addPlayerClass(std::int32_t classId)
{
    if (character_.classId == classId || character_.secondClassId >= 0) {
        return;
    }
    character_.secondClassId = classId;
    character_.secondClassLevel = 1;
    // Retail 0052ddc0 adds the class at level 0 (005a5d10) and gives the party the experience to the next level
    // (005653a0); the level-up the player then takes in the new class grants its level-1 feats (feat.2da
    // <class>_list 3, <class>_granted 1: the Jedi classes' lightsaber proficiency, Jedi Defense, Force
    // Sensitive...). The class here starts at level 1 at once, so it gets those feats at once.
    std::size_t granted = 0;
    for (const std::int32_t feat : rules_.grantedFeats(classId, 1)) {
        granted += character_.feats.insert(feat).second ? 1u : 0u;
    }
    if (granted > 0) {
        syncPlayerToScriptWorld();
    }
    logEvent("second class " + std::to_string(classId) + " feats " + std::to_string(granted));
}

std::optional<std::vector<script::Value>> GameSession::actionAsForTest(
    std::uint32_t self, std::uint16_t id, const std::vector<std::vector<script::Value>>& args)
{
    if (runtime_ == nullptr) {
        return std::nullopt;
    }
    const auto saved = runtime_->contextSnapshot();
    runtime_->setContextObject("self", self);
    script::Vm vm({});
    auto result = runtime_->call(id, args, vm);
    runtime_->setContext(saved);
    return result;
}

// retail 00602eb0: tear the world down and return to the main menu.
void GameSession::finishGameEnding()
{
    GameEndingState& ending = sim_->ending;
    ending.pending = false;
    ending.gameOverPanel = false;
    ending.credits = false;
    ending.ended = true;
    if (dialogueView_.active) {
        endDialogue();
    }
    if (audio_) {
        audio_->stopMusic();
        audio_->stopAmbient();
    }
    logEvent("game ended");
}

void tickEnding(ScriptApi api, float dt)
{
    GameEndingState& ending = api.sim().ending;
    if (ending.credits) {
        // retail 0068f790 and 0068f630. A movie stops this tick altogether, as retail's
        // blocking movie loop does, so the first page starts after movie 55.
        const std::size_t count = ending.creditPages.size();
        if (ending.creditPage + 1 >= count) {
            ending.creditOpacity = 1.0f;
            ending.creditScrollLeft -= dt;
            if (ending.creditScrollLeft <= 0.0f) {
                ending.credits = false;
            }
        } else {
            ending.creditClock += dt;
            const float clock = ending.creditClock;
            if (clock < kCreditFadeSeconds) {
                ending.creditOpacity = ending.creditFadeIn ? clock : kCreditFadeSeconds - clock;
            } else if (ending.creditFadeIn) {
                ending.creditOpacity = 1.0f;
                if (clock >= kCreditHoldSeconds) {
                    ending.creditFadeIn = false;
                    ending.creditClock = std::fmod(clock, kCreditHoldSeconds);
                }
            } else {
                ending.creditOpacity = 0.0f;
                if (clock >= kCreditGapSeconds) {
                    ending.creditFadeIn = true;
                    ending.creditClock = std::fmod(clock, kCreditGapSeconds);
                    ++ending.creditPage;
                }
            }
        }
    }

    PresentationState& shown = api.sim().presentation;
    AudioSystem* audio = api.session.audioOrNull();
    std::erase_if(shown.soundFades, [&](PresentationState::SoundFade& fade) {
        fade.left -= dt;
        const float gain = fade.length > 0.0f ? std::max(0.0f, fade.left / fade.length) : 0.0f;
        if (audio != nullptr) {
            audio->setSoundObjectVolume(fade.entity, gain * fade.start);
            if (fade.left <= 0.0f) {
                audio->stopSoundObject(fade.entity);
            }
        }
        return fade.left <= 0.0f;
    });

    if (!ending.pending || ending.ended) {
        return;
    }
    if (ending.timer <= 0.0f) {
        api.session.finishGameEnding();
    } else if (ending.showGui && !ending.gameOverPanel) {
        ending.gameOverPanel = true;
    } else {
        ending.timer -= dt;
    }
}

namespace {

} // namespace

void registerWorldStateActions(HandlerTable& table)
{
    table.add(53, getSubScreenId);
    table.add(57, pauseGame);
    table.add(124, soundObjectSetFixedVariance);
    table.add(152, setReturnStrref);
    table.add(265, showLevelUpGui);
    table.add(268, setButtonMashCheck);
    table.add(354, showUpgradeScreen);
    table.add(370, rumbleNoOp);
    table.add(430, musicBattlePlay);
    table.add(431, musicBattleStop);
    table.add(461, setDialogPlaceableCamera);
    table.add(512, doSinglePlayerAutoSave);
    table.add(517, showTutorialWindow);
    table.add(518, startCreditSequence);
    table.add(519, isCreditSequenceInProgress);
    table.add(564, endGame);
    table.add(671, barkString);
    table.add(677, playVisualAreaEffect);
    table.add(689, soundObjectGetPitchVariance);
    table.add(738, playRoomAnimation);
    table.add(745, soundObjectFadeAndStop);
    table.add(749, resetDialogState);
    table.add(757, cancelPostDialogCharacterSwitch);
    table.add(760, holdWorldFadeInForDialog);
    table.add(765, setMusicVolume);
    table.add(771, yavinHackCloseDoor);
    table.add(10, setFacing);
    table.add(14, setAreaUnescapable);
    table.add(15, getAreaUnescapable);
    table.add(45, setCameraFacing);
    table.add(58, setPlayerRestrictMode);
    table.add(83, getPlayerRestrictMode);
    table.add(143, setFacingPoint);
    table.add(172, getFactionEqual);
    table.add(173, changeFaction);
    table.add(174, getIsListening);
    table.add(175, setListening);
    table.add(176, setListenPattern);
    table.add(198, getTransitionTarget);
    table.add(221, speakString);
    table.add(235, getIsEnemy);
    table.add(236, getIsFriend);
    table.add(237, getIsNeutral);
    table.add(276, getEncounterActive);
    table.add(277, setEncounterActive);
    table.add(278, getEncounterSpawnsMax);
    table.add(279, setEncounterSpawnsMax);
    table.add(280, getEncounterSpawnsCurrent);
    table.add(284, setCustomToken);
    table.add(296, setEncounterDifficulty);
    table.add(297, getEncounterDifficulty);
    table.add(324, setLocked);
    table.add(325, getLocked);
    table.add(329, actionInteractObject);
    table.add(337, getIsDoorActionPossible);
    table.add(338, doDoorAction);
    table.add(386, setMapPinEnabled);
    table.add(409, getIsEncounterCreature);
    table.add(412, changeToStandardFaction);
    table.add(443, getIsOpen);
    table.add(455, getPlotFlag);
    table.add(456, setPlotFlag);
    table.add(488, nearestTrap);
    table.add(504, setCameraMode);
    table.add(505, setLockOrientationInDialog);
    table.add(515, revealMap);
    table.add(527, entityFlag<&kotor::Entity::trapDisarmable>);
    table.add(528, entityFlag<&kotor::Entity::trapDetectable>);
    table.add(530, entityFlag<&kotor::Entity::trapFlag>);
    table.add(532, entityFlag<&kotor::Entity::trapOneShot>);
    table.add(535, entityInt<&kotor::Entity::trapDisarmDC>);
    table.add(536, entityInt<&kotor::Entity::trapDetectDC>);
    table.add(537, lockKeyRequired);
    table.add(539, lockLockable);
    table.add(540, lockUnlockDc);
    table.add(541, lockLockDc);
    table.add(550, setTrapDetectedBy);
    table.add(551, isTrapped);
    table.add(553, faceObjectAwayFrom);
    table.add(555, setTrapDisabled);
    table.add(719, fadeIn);
    table.add(720, fadeOut);
    table.add(737, changeFactionByFaction);
    table.add(713, getStandardFaction);
    table.add(739, showGalaxyMap);
    table.add(740, setPlanetSelectable);
    table.add(741, getPlanetSelectable);
    table.add(742, setPlanetAvailable);
    table.add(743, getPlanetAvailable);
    table.add(744, getSelectedPlanet);
    table.add(759, noClicksFor);
}

// ---- per-tick ---------------------------------------------------------------

// The global fade. Retail draws it from the in-game GUI's fade panel (CSWGuiFade::Draw 00624570), which takes
// its step from the client's own clock every frame and stops only while the fade-override panel is up
// (0062fad0), so a game pause (the autopause popup) does not freeze it: BLEND's paired retail frames under
// the Enemy Sighted popup are fully bright.
void advanceFade(ScriptApi api, float dt)
{
    FadeState& fade = api.sim().fade;
    if (fade.active()) {
        fade.elapsed += dt;
        const float into = fade.elapsed - fade.wait;
        const float progress = into <= 0.0f ? 0.0f
            : (fade.length > 0.0f ? std::min(1.0f, into / fade.length) : 1.0f);
        if (fade.mode == FadeState::Mode::Out) {
            fade.opacity = progress;
            // A black screen no script ever lifts is cleared rather than kept forever.
            if (into > fade.length + kFadeHoldWatchdogSeconds) {
                api.log("fade: held solid too long, cleared");
                fade = FadeState{};
            }
        } else {
            fade.opacity = 1.0f - progress;
            if (progress >= 1.0f) {
                fade = FadeState{};
            }
        }
    }
}

void tickWorldState(ScriptApi api, float dt)
{
    WorldSim& sim = api.sim();
    GameSession& session = api.session;

    advanceFade(api, dt);

    sim.noClicksRemaining = std::max(0.0f, sim.noClicksRemaining - dt);

    if (sim.restrictMode) {
        // Time spent in a conversation or movie is the script's own doing; time
        // spent with nothing driving the cutscene is a stuck script.
        const bool driven = api.dialogueActive() || session.moviePlaying()
            || !api.actor(api.pc()).queue.empty();
        sim.restrictHeld = driven ? 0.0f : sim.restrictHeld + dt;
        if (sim.restrictHeld >= kRestrictWatchdogSeconds) {
            api.log("restrict mode: released by watchdog");
            sim.restrictMode = false;
            sim.restrictHeld = 0.0f;
        }
    }

    tickEnding(api, dt);

    session.updateMineChecks(dt);
}


// ---- family gate: --family-test worldstate ---------------------------------
//
// Every assertion is a before/after state check on shipped modules, driven
// through the script VM (GameSession::action) or the public interaction API.
namespace {

using Args = std::vector<std::vector<script::Value>>;

std::int64_t callAction(GameSession& game, std::uint16_t id, Args args)
{
    script::Vm vm({});
    const auto result = game.action(id, args, game.scriptWorld(), vm);
    return result.has_value() && !result->empty() ? result->front().asInt() : -9999;
}

std::vector<script::Value> obj(std::uint32_t id) { return {script::Value::makeObject(id)}; }
std::vector<script::Value> num(std::int64_t v) { return {script::Value::makeInt(v)}; }
std::vector<script::Value> real(double v) { return {script::Value::makeFloat(v)}; }
std::vector<script::Value> text(std::string v) { return {script::Value::makeString(std::move(v))}; }

bool logHas(const GameSession& game, const std::string& needle)
{
    for (const std::string& line : game.scriptLog()) {
        if (line.find(needle) != std::string::npos) {
            return true;
        }
    }
    return false;
}

void tickFor(GameSession& game, float seconds)
{
    for (float t = 0.0f; t < seconds; t += 0.05f) {
        game.update(0.05f, InputState{});
    }
}

// The opening cutscene of a module chains conversations; let it play out (ending
// each one) until the session has been quiet for a few seconds.
void settleIntro(GameSession& game)
{
    float quiet = 0.0f;
    for (int step = 0; step < 400 && quiet < 4.0f; ++step) {
        if (game.dialogue().active) {
            game.endDialogue();
            quiet = 0.0f;
        }
        tickFor(game, 0.25f);
        quiet += game.dialogue().active ? -quiet : 0.25f;
    }
    game.endDialogue();
    game.releaseControl();
}

kotor::Vec3 triggerCentre(GameSession& game, std::size_t entity)
{
    kotor::Vec3 sum{};
    std::size_t count = 0;
    for (const kotor::TriggerVolume& volume : game.scene().triggers) {
        if (volume.entity == entity) {
            for (const kotor::Vec3& vertex : volume.vertices) {
                sum = sum + vertex;
                ++count;
            }
        }
    }
    return count > 0 ? sum * (1.0f / static_cast<float>(count)) : kotor::Vec3{};
}

kotor::Vec3 encounterCentre(const kotor::EncounterVolume& volume)
{
    kotor::Vec3 sum{};
    for (const kotor::Vec3& vertex : volume.vertices) {
        sum = sum + vertex;
    }
    return volume.vertices.empty() ? kotor::Vec3{}
                                   : sum * (1.0f / static_cast<float>(volume.vertices.size()));
}

} // namespace

int runWorldStateFamilyTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("worldstate: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::string installPath = game.installPath();
    constexpr std::size_t kMissing = static_cast<std::size_t>(-1);

    // ---- the opening conversation, played the way a player would (module end_m01aa) ----
    // Every line is advanced with option 0 and the conversation is never aborted;
    // after it ends on its own it must not start again.
    {
        GameSession intro(installPath, "end_m01aa");
        int starts = 0;
        bool wasActive = false;
        float clock = 0.0f;
        float lastAdvance = 0.0f;
        float stageDoneAt = -1.0f;
        int nagsAfterStage = 0;
        for (int step = 0; step < 3600; ++step) { // 180 s of play
            intro.update(0.05f, InputState{});
            clock += 0.05f;
            const bool active = intro.dialogue().active;
            if (active && !wasActive) {
                ++starts;
                const auto& log = intro.scriptLog();
                std::string recent;
                for (std::size_t i = log.size() > 3 ? log.size() - 3 : 0; i < log.size(); ++i) {
                    recent += " [" + log[i] + "]";
                }
                if (stageDoneAt >= 0.0f && recent.find("end_trask01 entry=51") != std::string::npos) {
                    ++nagsAfterStage;
                }
                logInfo(concat("worldstate: intro conversation #", starts, " t=", clock, " owner=",
                               intro.dialogue().npcTag, " lines before:", recent));
            }
            if (!active && wasActive) {
                logInfo(concat("worldstate: intro conversation ended on its own at t=", clock));
            }
            wasActive = active;
            if (active && clock - lastAdvance >= 0.4f) {
                lastAdvance = clock;
                intro.chooseDialogueOption(0);
            }
            // The tutorial stage Trask nags about ends when the player opens the
            // footlocker (the module's chest script advances END_TRASK_DLG).
            if (stageDoneAt < 0.0f && clock >= 30.0f && !active) {
                const std::size_t locker = intro.findEntity("end_locker01");
                if (locker != kMissing) {
                    intro.setPositionForTest(intro.scene().entities[locker].position);
                    intro.useObject(locker);
                    intro.takeAllLoot(); // taking from the footlocker fires its OnInvDisturbed
                    stageDoneAt = clock;
                    logInfo(concat("worldstate: intro locker used at t=", clock));
                    wasActive = intro.dialogue().active;
                }
            }
        }
        logInfo(concat("worldstate: intro starts=", starts, " stage_done=", stageDoneAt >= 0.0f ? 1 : 0,
                       " nags_after_stage=", nagsAfterStage, " still_active=", wasActive ? 1 : 0));
        check(starts >= 1 && stageDoneAt >= 0.0f && !wasActive && nagsAfterStage == 0,
              "intro_nag_stage_advances_with_progress");
    }

    // ---- fades and control lock (module end_m01aa) ----
    {
        settleIntro(game); // the module's own cutscene and entry fade-in finish
        check(!game.fade().active() && game.fade().opacity == 0.0f, "fade_clear_at_start");
        callAction(game, 720, {real(0.5), real(1.0), real(0.0), real(0.0), real(0.0)});
        check(game.fade().mode == FadeState::Mode::Out, "fade_out_set");
        tickFor(game, 0.3f);
        check(game.fade().opacity == 0.0f, "fade_out_waits");
        tickFor(game, 0.7f);
        const float mid = game.fade().opacity;
        check(mid > 0.1f && mid < 0.9f, "fade_out_mid");
        tickFor(game, 1.0f);
        check(game.fade().opacity == 1.0f, "fade_out_solid");
        callAction(game, 719, {real(0.0), real(0.5), real(0.0), real(0.0), real(0.0)});
        check(game.fade().mode == FadeState::Mode::In && game.fade().opacity > 0.9f, "fade_in_set");
        tickFor(game, 0.8f);
        check(!game.fade().active() && game.fade().opacity == 0.0f, "fade_in_clears");
        callAction(game, 720, {real(0.0), real(0.0), real(1.0), real(0.0), real(0.0)});
        tickFor(game, 0.1f);
        check(game.fade().opacity == 1.0f && game.fade().color[0] == 1.0f, "fade_out_colour");
        game.releaseControl();
        check(!game.fade().active(), "release_clears_fade");

        // The fade runs on real time: a fade-in owed after a dialogue is not frozen by a pause (the Enemy
        // Sighted autopause), so the paused frame is bright, as retail's (CSWGuiFade::Draw 00624570).
        callAction(game, 719, {real(0.0), real(1.0), real(0.0), real(0.0), real(0.0)});
        check(game.fade().mode == FadeState::Mode::In && game.fade().opacity > 0.9f, "paused_fade_in_set");
        for (int i = 0; i < 6; ++i) {
            game.tickWhilePaused(0.2f); // 1.2 s of paused frames
        }
        check(!game.fade().active() && game.fade().opacity == 0.0f, "paused_fade_in_completes");

        // A module without a running cutscene or tutorial nag: a conversation
        // legitimately counts as the cutscene driving restrict mode.
        GameSession quiet(installPath, "korr_m35aa");
        settleIntro(quiet);
        check(!quiet.controlLocked(), "control_free");
        callAction(quiet, 759, {real(0.5)});
        const bool lockedNow = quiet.controlLocked();
        const bool clicked = quiet.interact();
        logInfo(concat("worldstate: lockedNow=", lockedNow ? 1 : 0, " clicked=", clicked ? 1 : 0));
        check(lockedNow && !clicked, "no_clicks_locks");
        tickFor(quiet, 0.7f);
        check(!quiet.controlLocked(), "no_clicks_expires");
        callAction(quiet, 58, {num(1)});
        check(callAction(quiet, 83, {obj(quiet.scriptWorld().pc)}) == 1 && quiet.controlLocked(),
              "restrict_mode_set");
        tickFor(quiet, 125.0f);
        logInfo(concat("worldstate: after watchdog wait: locked=", quiet.controlLocked() ? 1 : 0,
                       " dialogue=", quiet.dialogue().active ? 1 : 0,
                       " movie=", quiet.moviePlaying() ? 1 : 0, " pcQueue=",
                       ScriptApi{quiet}.actor(ScriptApi{quiet}.pc()).queue.size(), " firstKind=",
                       ScriptApi{quiet}.actor(ScriptApi{quiet}.pc()).queue.empty()
                           ? -1
                           : static_cast<int>(ScriptApi{quiet}.actor(ScriptApi{quiet}.pc()).queue.front().kind)));
        check(!quiet.controlLocked(), "restrict_watchdog_releases");
        callAction(quiet, 58, {num(1)});
        quiet.releaseControl();
        check(!quiet.controlLocked(), "release_control");
    }

    // ---- factions: a friendly creature becomes an enemy and fights ----
    {
        const std::size_t trask = game.findEntity("end_bridgerep1");
        check(trask != kMissing, "fixture_creature_present");
        if (trask != kMissing) {
            const std::uint32_t pc = game.scriptWorld().pc;
            const std::uint32_t creature = game.objectForEntityIndex(trask);
            check(callAction(game, 235, {obj(pc), obj(creature)}) == 0, "not_enemy_before");
            check(!game.scene().entities[trask].hostile, "not_hostile_before");
            callAction(game, 412, {obj(creature), num(1)}); // STANDARD_FACTION_HOSTILE_1
            check(callAction(game, 713, {obj(creature)}) == 1, "standard_faction_set");
            check(callAction(game, 235, {obj(pc), obj(creature)}) == 1, "is_enemy_after");
            check(game.scene().entities[trask].hostile, "hostile_after");
            const kotor::Vec3 near = game.scene().entities[trask].position;
            game.setPositionForTest({near.x + 1.2f, near.y, near.z});
            const std::int32_t hpBefore = game.playerHp();
            bool fought = false;
            for (int step = 0; step < 240 && !fought; ++step) { // up to 12 s
                tickFor(game, 0.05f);
                fought = game.playerHp() < hpBefore || game.playerDead()
                    || callAction(game, 320, {obj(creature)}) == 1; // GetIsInCombat
            }
            logInfo(concat("worldstate: fight hp ", hpBefore, " -> ", game.playerHp(),
                           " dialogue=", game.dialogue().active ? 1 : 0,
                           " locked=", game.controlLocked() ? 1 : 0));
            check(fought, "converted_creature_fights");
            callAction(game, 412, {obj(creature), num(2)}); // STANDARD_FACTION_FRIENDLY_1
            check(callAction(game, 235, {obj(pc), obj(creature)}) == 0
                      && !game.scene().entities[trask].hostile,
                  "friendly_again");
        }
    }

    // ---- locked door, skill and OnFailToOpen (end_m01aa) ----
    {
        const std::size_t door = game.findEntity("end_door02");
        check(door != kMissing && game.scene().entities[door].locked
                  && !game.scene().entities[door].keyRequired,
              "pickable_door_data");
        if (door != kMissing) {
            game.setPositionForTest(game.scene().entities[door].position);
            check(callAction(game, 325, {obj(game.objectForEntityIndex(door))}) == 1, "get_locked");
            check(game.openDoor(door) == UseOutcome::Locked, "locked_door_refuses");
            check(game.scene().entities[door].locked && !game.scene().entities[door].open,
                  "locked_door_stays_shut");
            check(logHas(game, "OnFailToOpen end_door02"), "fail_to_open_ran");
            check(!game.unlockDoor(door), "untrained_security_fails");
            game.character().skills["Security"] = 6;
            check(game.unlockDoor(door), "security_unlocks");
            check(!game.scene().entities[door].locked, "unlocked_by_skill");
            check(game.openDoor(door) == UseOutcome::Opened && game.scene().entities[door].open,
                  "opens_after_unlock");
            callAction(game, 324, {obj(game.objectForEntityIndex(door)), num(1)});
            check(game.scene().entities[door].locked, "set_locked");
        }
        const std::size_t keyed = game.findEntity("end_door05");
        if (keyed != kMissing && game.scene().entities[keyed].keyRequired) {
            game.character().skills["Security"] = 50;
            check(!game.unlockDoor(keyed), "key_required_cannot_be_picked");
        }
    }

    // ---- galaxy map round trip ----
    {
        check(callAction(game, 743, {num(3)}) == 0 && callAction(game, 741, {num(3)}) == 0,
              "planet_off_at_start");
        callAction(game, 742, {num(3), num(1)});
        callAction(game, 740, {num(3), num(1)});
        check(callAction(game, 743, {num(3)}) == 1 && callAction(game, 741, {num(3)}) == 1,
              "planet_available_selectable");
        check(!game.selectPlanet(3), "select_needs_open_map");
        callAction(game, 739, {num(3)});
        check(game.galaxyMapOpen() && game.galaxyMap().highlighted == 3, "map_open");
        check(!game.selectPlanet(5), "unavailable_planet_refused");
        check(callAction(game, 744, {}) == -1, "no_selection_yet");
        check(game.selectPlanet(3), "select_planet");
        check(callAction(game, 744, {}) == 3, "get_selected_planet");
        check(!game.galaxyMapOpen(), "map_closed_after_select");
        check(!game.galaxyPlanetNames().empty(), "planetary_2da_names");
    }

    // ---- map data ----
    {
        callAction(game, 515, {{script::Value::makeFloat(1.0), script::Value::makeFloat(2.0),
                                script::Value::makeFloat(0.0)},
                               num(5)});
        check(game.mapRevealed({1.0f, 2.0f, 0.0f}) && !game.mapRevealed({60.0f, 60.0f, 0.0f}),
              "reveal_map_radius");
    }

    // ---- locked transition door (module danm14ad) ----
    {
        GameSession other(installPath, "danm14ad");
        const std::size_t door = other.findEntity("dan14ad_door02");
        check(door != kMissing, "transition_door_present");
        if (door != kMissing) {
            const kotor::Entity& entity = other.scene().entities[door];
            check(entity.locked && entity.keyRequired && !entity.linkedModule.empty()
                      && !entity.keyName.empty(),
                  "transition_door_data");
            const std::string key = entity.keyName;
            other.setPositionForTest(entity.position);
            check(other.useObject(door) == UseOutcome::Locked, "locked_transition_refused");
            check(other.module() == "danm14ad", "locked_door_does_not_transition");
            other.character().skills["Security"] = 50;
            check(!other.unlockDoor(door), "skill_cannot_replace_key");
            check(other.addInventoryItem(key, 0, 1), "key_added");
            check(other.useObject(door) == UseOutcome::Transition, "key_opens_transition");
            check(other.module() != "danm14ad", "module_changed_after_key");
        }
    }

    // ---- key door (module korr_m35aa) ----
    {
        GameSession other(installPath, "korr_m35aa");
        const std::size_t door = other.findEntity("k35_door_uthar");
        check(door != kMissing, "key_door_present");
        if (door != kMissing) {
            other.setPositionForTest(other.scene().entities[door].position);
            const std::string key = other.scene().entities[door].keyName;
            check(!key.empty() && other.scene().entities[door].locked, "key_door_data");
            check(other.openDoor(door) == UseOutcome::Locked, "no_key_no_open");
            check(other.addInventoryItem(key, 0, 1), "key_item_added");
            check(other.openDoor(door) == UseOutcome::Opened && other.scene().entities[door].open
                      && !other.scene().entities[door].locked,
                  "key_opens_door");
        }
    }

    // ---- skill door, bash and traps (module korr_m37aa) ----
    {
        GameSession other(installPath, "korr_m37aa");
        std::size_t first = kMissing;
        std::size_t second = kMissing;
        for (std::size_t i = 0; i < other.scene().entities.size(); ++i) {
            if (other.scene().entities[i].tag == "k37_doorlocked") {
                (first == kMissing ? first : second) = i;
            }
        }
        check(first != kMissing, "skill_door_present");
        if (first != kMissing) {
            const kotor::Entity& entity = other.scene().entities[first];
            check(entity.locked && !entity.keyRequired && entity.openLockDC >= 26, "skill_door_data");
            other.setPositionForTest(entity.position);
            other.character().skills["Security"] = 2;
            bool everOpened = false;
            for (int attempt = 0; attempt < 40; ++attempt) {
                everOpened = everOpened || other.unlockDoor(first);
            }
            check(!everOpened, "low_security_never_beats_dc");
            other.character().skills["Security"] = 40;
            check(other.unlockDoor(first) && !other.scene().entities[first].locked,
                  "high_security_beats_dc");
        }
        if (second != kMissing) {
            kotor::Entity& entity = other.scene().entities[second];
            other.setPositionForTest(entity.position);
            check(entity.locked && !entity.plot, "bash_door_data");
            // The shipped door has Hardness 5 against a 1d4 hit; a fixture removes
            // the hardness and most hit points so the bash path itself is exercised.
            entity.hardness = 0;
            entity.hitPoints = 1;
            check(other.bashDoor(second) && other.scene().entities[second].hitPoints == 0
                      && !other.scene().entities[second].locked && other.scene().entities[second].open,
                  "bash_opens_door");
        }
        // Trap triggers: one that can be found and disarmed, and one that springs.
        std::size_t trapA = kMissing;
        std::size_t trapB = kMissing;
        for (std::size_t i = 0; i < other.scene().entities.size(); ++i) {
            const kotor::Entity& candidate = other.scene().entities[i];
            if (candidate.kind != kotor::EntityKind::Trigger || !candidate.trapFlag) {
                continue;
            }
            if (trapA == kMissing && candidate.trapDetectable && candidate.trapDisarmable) {
                trapA = i;
            } else if (trapB == kMissing) {
                trapB = i;
            }
        }
        check(trapA != kMissing && trapB != kMissing, "traps_present");
        if (trapA != kMissing && trapB != kMissing) {
            const kotor::Entity& a = other.scene().entities[trapA];
            check(a.trapDetectDC > 0 && a.trapDisarmDC > 0, "trap_data");
            check(!other.disarmTrap(trapA), "cannot_disarm_undetected");
            // retail 004fa390: a creature standing still searches every 100 ms out to 20 m with
            // Awareness + d10 + 10, so a trap 15 m off is found without walking onto it.
            other.character().skills["Awareness"] = 40;
            {
                kotor::Vec3 off = triggerCentre(other, trapA);
                off.x += 15.0f;
                other.setPositionForTest(off);
                tickFor(other, 0.5f);
                check(other.scene().entities[trapA].trapDetected, "standing_still_finds_trap_15m_004fa390");
                other.scene().entities[trapA].trapDetected = false;
            }
            other.character().skills["Awareness"] = 40;
            check(other.detectTrap(trapA) && other.scene().entities[trapA].trapDetected,
                  "trap_detected");
            // retail 00519570 disarms with Demolitions, not Security.
            other.character().skills["Security"] = 40;
            other.character().skills["Demolitions"] = 0;
            // A miss within 10 leaves the trap armed (DC 21..30 with a take-20 and no ranks).
            const bool securityOnly = a.trapDisarmDC > 20 && a.trapDisarmDC <= 30
                && other.disarmTrap(trapA);
            logInfo(concat("worldstate: trap disarm DC ", a.trapDisarmDC));
            check(!securityOnly, "security_does_not_disarm_00519570");
            other.character().skills["Demolitions"] = 40;
            check(other.disarmTrap(trapA) && other.scene().entities[trapA].trapDisarmed,
                  "trap_disarmed_demolitions_00519570");
            other.setPositionForTest(triggerCentre(other, trapA));
            tickFor(other, 0.3f);
            check(!other.scene().entities[trapA].trapSprung, "disarmed_trap_stays_quiet");
            const auto originalFaction = other.scene().entities[trapB].faction;
            other.scene().entities[trapB].faction = 0;
            other.setPositionForTest(triggerCentre(other, trapB));
            tickFor(other, 0.3f);
            check(!other.scene().entities[trapB].trapSprung, "allied_mine_stays_armed_0058d4a0");
            other.setPositionForTest(triggerCentre(other, trapA));
            tickFor(other, 0.3f);
            other.scene().entities[trapB].faction = originalFaction;
            other.setPositionForTest(triggerCentre(other, trapB));
            tickFor(other, 0.3f);
            check(other.scene().entities[trapB].trapSprung, "armed_trap_springs");
        }
    }

    // ---- encounter budget rules, hand-worked from the decompile (005919e0, 005931d0, 005935d0) ----
    {
        const std::array<float, 4> fraction{0.40f, 0.30f, 0.20f, 0.15f};
        const auto approx = [](double a, double b) { return std::fabs(a - b) <= 1e-4 * std::max(1.0, std::fabs(b)); };
        check(approx(static_cast<double>(encounterPoints(3.0f, fraction)), 3.375), "cr_points_table");
        check(approx(static_cast<double>(encounterPoints(3.9f, fraction)), 3.375), "cr_points_truncates");
        check(approx(static_cast<double>(encounterPoints(0.0f, fraction)), 1.0), "cr_points_zero");
        check(approx(static_cast<double>(encounterPoints(0.5f, fraction)), 1.0) && approx(static_cast<double>(encounterPoints(0.35f, fraction)), 1.0 / 1.5)
                  && approx(static_cast<double>(encounterPoints(0.25f, fraction)), 1.0 / 2.25) && approx(static_cast<double>(encounterPoints(0.17f, fraction)), 1.0 / 3.375)
                  && approx(static_cast<double>(encounterPoints(0.05f, fraction)), 1.0 / 5.0625),
              "cr_points_fractions");
        check(approx(static_cast<double>(encounterPoints(60.0f, fraction)), std::pow(1.5, 60.0))
                  && approx(static_cast<double>(encounterPoints(-2.0f, fraction)), 1.0 / 2.25),
              "cr_points_outside_table");
        check(encounterLevel(1.5f, 2) == 1, "encounter_level_one_hero_normal");
        check(encounterLevel(100.0f, 0) == 8, "encounter_level_pool_100");
        check(encounterLevel(4.5f, 0) == 0, "encounter_level_truncates");

        const auto make = [&](std::initializer_list<std::pair<const char*, float>> entries, std::int32_t rec,
                              std::int32_t max, float pool) {
            EncounterPlanner planner;
            for (const auto& entry : entries) {
                EncounterListEntry item;
                item.resref = entry.first;
                item.cr = entry.second;
                planner.list.push_back(item);
            }
            planner.recCreatures = rec;
            planner.maxCreatures = max;
            planner.pool = pool;
            planner.rand = [] { return 0; };
            planner.prepare();
            return planner;
        };
        const auto names = [](const std::vector<EncounterPick>& picks) {
            std::string out;
            for (const EncounterPick& pick : picks) {
                out += pick.resref + ",";
            }
            return out;
        };
        // Budget 11.39 = points of level 7: the CR 5 pick (7.59) leaves 3.80, CR 3 (3.375) fits within the
        // 10% tolerance and leaves 0.42, CR 1 (1.5) fits the tolerance again.
        EncounterPlanner rich = make({{"a", 1.0f}, {"b", 3.0f}, {"c", 5.0f}}, 3, 5, static_cast<float>(std::pow(1.5, 6.0)));
        check(names(rich.build()) == "c,b,a,", "encounter_budget_takes_strongest_first");
        // Budget 1.5: only the CR 1 creature fits; PadOutCreatureCount fills RecCreatures from the weakest CR.
        EncounterPlanner poor = make({{"a", 1.0f}, {"b", 3.0f}, {"c", 5.0f}}, 3, 5, 1.5f);
        check(names(poor.build()) == "a,a,a,", "encounter_pad_out_uses_weakest");
        // A pick worth more than the cheapest creature is split when RecCreatures is not reached: budget 7.6
        // takes the CR 5 (7.59) alone, then it is dropped and replaced by CR 3 (3.375) twice, CR 1 for the rest.
        EncounterPlanner split = make({{"a", 1.0f}, {"b", 3.0f}, {"c", 5.0f}}, 3, 5, 7.6f);
        const std::string splitNames = names(split.build());
        check(splitNames == "b,b,a,", "encounter_split_strong_pick");
        // MaxCreatures limits the first pass: alive creatures count against it.
        EncounterPlanner capped = make({{"a", 1.0f}}, 2, 2, 100.0f);
        capped.alive = 1;
        check(names(capped.build()) == "a,", "encounter_alive_counts_against_max");
    }

    // ---- encounters spawn on entry (module tar_m03ab) ----
    {
        GameSession other(installPath, "tar_m03ab");
        std::int32_t atLoad = 0;
        for (const EncounterState& state : other.encounters()) {
            atLoad += state.spawnedCount;
        }
        check(!other.encounters().empty() && atLoad == 0, "no_spawn_at_load");
        other.setPositionForTest({-900.0f, -900.0f, 0.0f}); // well outside every volume
        tickFor(other, 1.0f);
        std::int32_t afterIdle = 0;
        for (const EncounterState& state : other.encounters()) {
            afterIdle += state.spawnedCount;
        }
        check(afterIdle == 0 || other.encounters().empty(), "no_spawn_while_player_outside");
        std::size_t volume = kMissing;
        for (std::size_t i = 0; i < other.scene().encounters.size(); ++i) {
            const kotor::EncounterTemplate& data = other.scene().encounters[i].templateData;
            if (data.active && data.recCreatures > 0 && !data.creatures.empty()
                && !other.scene().encounters[i].spawnPoints.empty()) {
                volume = i;
                break;
            }
        }
        check(volume != kMissing, "encounter_volume_found");
        if (volume != kMissing) {
            const kotor::EncounterTemplate data = other.scene().encounters[volume].templateData;
            const kotor::EncounterVolume volumeData = other.scene().encounters[volume];
            const kotor::Vec3 entrantAt = encounterCentre(volumeData);
            other.setPositionForTest(entrantAt);
            tickFor(other, 0.3f);
            const EncounterState& state = other.encounters()[volume];
            // 005935d0: the picks are the budget's (initial pass, at most MaxCreatures) topped up to
            // RecCreatures by PadOutCreatureCount (00590b10), unless single-spawn entries run out.
            bool anySingle = false;
            for (const kotor::EncounterCreature& creature : data.creatures) {
                anySingle = anySingle || creature.singleSpawn;
            }
            logInfo(concat("worldstate: encounter ", data.resref, " spawned=", state.spawnedCount,
                           " rec=", data.recCreatures, " max=", data.maxCreatures));
            check(state.spawnedCount >= 1, "retail_spawn_count");
            check(anySingle || state.spawnedCount >= data.recCreatures, "retail_spawn_count_reaches_rec");
            check(data.maxCreatures <= 0 || state.spawnedCount <= std::max(data.maxCreatures, data.recCreatures),
                  "retail_spawn_count_within_max");
            // 00591ca0: the spawn point farthest from the entrant; each creature at a safe spot within
            // 20 m of it (004be860).
            float farthest = -1.0f;
            kotor::Vec3 farthestPoint = entrantAt;
            for (const kotor::EncounterSpawnPoint& point : volumeData.spawnPoints) {
                const float d = std::hypot(point.position.x - entrantAt.x, point.position.y - entrantAt.y);
                if (d > farthest) {
                    farthest = d;
                    farthestPoint = point.position;
                }
            }
            bool nearFarthest = !state.entities.empty() && !volumeData.spawnPoints.empty();
            for (const std::size_t entity : state.entities) {
                const kotor::Vec3 at = other.scene().entities[entity].position;
                nearFarthest = nearFarthest && std::hypot(at.x - farthestPoint.x, at.y - farthestPoint.y) <= 20.5f;
            }
            check(nearFarthest || volumeData.spawnPoints.empty(), "spawned_at_farthest_spawn_point");
            bool fromUtc = !state.entities.empty();
            for (const std::size_t entity : state.entities) {
                const kotor::Entity& creature = other.scene().entities[entity];
                fromUtc = fromUtc && creature.hitPoints > 0 && creature.maxHitPoints > 0
                    && !creature.templateResref.empty();
                check(creature.faction == static_cast<std::uint32_t>(data.faction), "encounter_faction");
            }
            check(fromUtc, "creatures_from_utc");
            const std::int32_t once = other.encounters()[volume].spawnedCount;
            tickFor(other, 0.5f);
            check(other.encounters()[volume].spawnedCount == once, "no_respawn_while_inside");
        }
    }

    // ---- custom tokens in a real dialogue (module lev_m40aa) ----
    {
        GameSession other(installPath, "lev_m40aa");
        // The shipped conversation is bound to the first creature that has none of
        // its own; the dialogue file, its token and its text are all real data.
        std::size_t speaker = kMissing;
        for (std::size_t i = 0; i < other.scene().entities.size(); ++i) {
            const kotor::Entity& candidate = other.scene().entities[i];
            if (candidate.kind == kotor::EntityKind::Creature && candidate.conversation.empty()) {
                speaker = i;
                break;
            }
        }
        check(speaker != kMissing, "token_dialogue_present");
        if (speaker != kMissing) {
            other.scene().entities[speaker].conversation = "lev40_brigcompn";
            callAction(other, 284, {num(31), text("7")});
            check(other.substituteTokens("(<CUSTOM31> spike(s))") == "(7 spike(s))", "token_substituted");
            // Named tokens from stringtokens.2da (0041dd30 / 00674b90): the player's name, a
            // gendered pair, the literal "<<", and unknown names.
            other.character().name = "Revan";
            other.character().gender = 0;
            check(other.substituteTokens("I'm <FullName>.") == "I'm Revan.", "token_fullname");
            check(other.substituteTokens("<FirstName>") == "Revan", "token_firstname");
            check(other.substituteTokens("<<x") == "<x", "token_escaped_angle");
            check(other.substituteTokens("<NoSuchToken>") == "<UNRECOGNIZED TOKEN>", "token_unrecognized");
            const std::string male = other.substituteTokens("<sir/madam>");
            other.character().gender = 1;
            const std::string female = other.substituteTokens("<sir/madam>");
            check(!male.empty() && !female.empty() && male != female && male.find('<') == std::string::npos,
                  "token_gendered_pair");
            check(other.substituteTokens("<Pause>").find('<') == std::string::npos
                      && !other.substituteTokens("<Pause>").empty(),
                  "token_key_name");
            logInfo(concat("token check: sir/madam ", male, " / ", female, ", Pause key ", other.substituteTokens("<Pause>"),
                           ", ActionDown ", other.substituteTokens("<ActionDown>"), ", class ",
                           other.substituteTokens("<Class>")));
            other.character().gender = 0;
            other.character().skills["Computer Use"] = 30;
            check(other.addInventoryItem("g_i_progspike01", 0, 12), "spikes_added");
            check(other.startDialogue(speaker), "dialogue_started");
            bool replaced = false;
            bool leftover = false;
            for (int step = 0; step < 12 && other.dialogue().active; ++step) {
                std::string all = other.dialogue().text;
                for (const DialogueOption& option : other.dialogue().options) {
                    all += " | " + option.text;
                }
                logInfo(concat("worldstate: dialogue step ", step, ": ", all));
                const std::size_t unit = all.find("spike(s)");
                replaced = replaced
                    || (unit != std::string::npos && unit >= 2
                        && std::isdigit(static_cast<unsigned char>(all[unit - 2])) != 0);
                leftover = leftover || all.find("<CUSTOM") != std::string::npos;
                if (other.dialogue().options.empty()) {
                    break;
                }
                if (replaced) {
                    break;
                }
                std::size_t pick = 0;
                for (std::size_t i = 0; i < other.dialogue().options.size(); ++i) {
                    if (other.dialogue().options[i].text.find("Slice") != std::string::npos) {
                        pick = i;
                        break;
                    }
                }
                other.chooseDialogueOption(pick);
            }
            check(replaced, "token_in_dialogue_line");
            check(!leftover, "no_raw_tokens_in_dialogue");
        }
    }

    logInfo(ok ? "worldstate: PASS" : "worldstate: FAIL");
    return ok ? 0 : 10;
}

// ---- the ending gate: --family-test endgame ---------------------------------
//
// Runs the shipped ending scripts through the VM in their own modules. sta_m45ad and
// sta_m45aa lead to STUNT_55a (dark) and STUNT_57 (light). Their areas' heartbeat script
// k_endgame calls EndGame(0) once the credits are over and CREDITPLAY is set.

int runEndgameFamilyTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("endgame: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::string installPath = game.installPath();
    const auto globalBool = [](GameSession& session, const char* name) {
        const auto value = session.actionAsForTest(session.scriptWorld().pc, 578, {text(name)});
        return value.has_value() && !value->empty() ? value->front().asInt() : -9999;
    };
    const auto runShipped = [](GameSession& session, const char* script) {
        const std::uint32_t pc = session.scriptWorld().pc;
        ScriptApi{session}.runScript(script, pc, ScriptContext{});
        return logHas(session, std::string("script ") + script + " status=returned");
    };
    // These scripts are run directly below: the module's opening conversation is closed
    // first so it cannot stand in front of them.
    const auto settle = [](GameSession& session) { session.endDialogue(); };

    // ---- the light ending, played through its conversation (STUNT_57) ----
    {
        GameSession light(installPath, "STUNT_57");
        check(!light.creditsActive() && !light.gameEnded(), "light_starts_clean");
        check(callAction(light, 519, {}) == 0, "light_vm_no_credits_before");
        tickFor(light, 7.0f);
        check(!light.gameEnded(), "light_heartbeat_waits_for_creditplay");
        // The conversation the module opens ends in k_creditsplay.
        for (float t = 0.0f; t < 240.0f && !light.creditsActive(); t += 0.05f) {
            if (light.dialogue().active) {
                light.chooseDialogueOption(0);
            }
            light.update(0.05f, InputState{});
        }
        const bool throughDialogue = light.creditsActive();
        logInfo(concat("endgame: light conversation reached the credits=", throughDialogue ? 1 : 0));
        if (!throughDialogue) {
            settle(light);
            check(runShipped(light, "k_creditsplay"), "light_script_ran");
        }
        check(light.creditsActive(), "light_credits_active");
        check(callAction(light, 519, {}) == 1, "light_vm_credits_in_progress");
        check(globalBool(light, "CREDITPLAY") == 1, "light_creditplay_set");
        const std::int32_t firstPage = light.creditsPageStrref();
        check(firstPage > 0, "light_first_page_is_a_shipped_strref");
        tickFor(light, 2.0f);
        check(light.creditsOpacity() > 0.9f, "light_page_held_opaque");
        tickFor(light, 2.5f);
        check(light.creditsOpacity() < 0.9f, "light_page_fading");
        tickFor(light, 1.5f);
        check(light.creditsPageStrref() != firstPage, "light_next_page_after_five_seconds");
        tickFor(light, 7.0f);
        check(!light.gameEnded(), "light_heartbeat_waits_for_credits");
        // Run the credits out on their own clock: the area heartbeat then ends the game.
        for (float t = 0.0f; t < 420.0f && light.creditsActive(); t += 0.05f) {
            light.update(0.05f, InputState{});
        }
        check(!light.creditsActive(), "light_credits_ran_out");
        check(callAction(light, 519, {}) == 0, "light_vm_credits_over");
        tickFor(light, 7.0f);
        check(logHas(light, "script k_endgame"), "light_area_heartbeat_ran_k_endgame");
        check(light.gameEnded(), "light_game_ended");
        check(!light.gameOverPanelVisible(), "light_no_game_over_panel");
        const float clockAtEnd = light.elapsedSeconds();
        tickFor(light, 2.0f);
        check(light.elapsedSeconds() == clockAtEnd, "light_world_stopped");
    }

    // ---- the dark ending: movie first, credits after (STUNT_55a) ----
    {
        GameSession dark(installPath, "STUNT_55a");
        settle(dark);
        check(runShipped(dark, "k_stunt_end"), "dark_script_ran");
        check(!dark.creditsActive(), "dark_credits_wait_for_delay");
        check(dark.fade().mode == FadeState::Mode::Out, "dark_faded_out");
        check(dark.moviePlaying() || logHas(dark, "movie"), "dark_movie_55_queued");
        for (float t = 0.0f; t < 600.0f && !dark.creditsActive(); t += 0.05f) {
            if (dark.moviePlaying()) {
                dark.stopMovie();
            }
            dark.update(0.05f, InputState{});
        }
        check(dark.creditsActive(), "dark_credits_start");
        check(globalBool(dark, "CREDITPLAY") == 1, "dark_creditplay_set");
        tickFor(dark, 7.0f);
        check(!dark.gameEnded(), "dark_not_ended_during_credits");
        dark.skipCredits();
        tickFor(dark, 7.0f);
        check(dark.gameEnded(), "dark_game_ended_by_heartbeat");
    }

    // ---- a death ending: EndGame(1) shows the panel for five seconds (korr_m39aa) ----
    {
        GameSession panel(installPath, "korr_m39aa");
        settle(panel);
        check(runShipped(panel, "k_pkor_endgame"), "panel_script_ran");
        tickFor(panel, 0.1f);
        check(panel.gameOverPanelVisible() && !panel.gameEnded(), "panel_visible_world_alive");
        tickFor(panel, 3.0f);
        check(panel.gameOverPanelVisible() && !panel.gameEnded(), "panel_still_up_at_three_seconds");
        tickFor(panel, 2.5f);
        check(panel.gameEnded() && !panel.gameOverPanelVisible(), "panel_then_ended");
    }

    // ---- the party wipe's death sequence: the orbit camera and the game-speed ramp (005f7200, 005f7330, 0063a810) ----
    {
        settle(game);
        game.update(0.05f, InputState{});
        game.killPartyForTest();
        game.update(0.05f, InputState{}); // the first update with everyone down starts the sequence
        check(game.gameOverMessage() && game.deathCameraActive(), "death_sequence_starts_the_death_camera");
        game.update(0.05f, InputState{}); // the sequence's first frame
        const float first = game.deathGameSpeed();
        game.update(0.05f, InputState{});
        const float second = game.deathGameSpeed();
        // t = 0.05 then 0.1: scale ln(0.0125) x -1.25 = 5.477; speed 1.0, then -ln(0.025) / 5.477 + 0.2 = 0.8735.
        logInfo(concat("endgame: death speed ", first, " ", second));
        check(std::fabs(first - 1.0f) < 0.001f && std::fabs(second - 0.8735f) < 0.002f,
              "death_game_speed_eases_from_one");
        const std::size_t led = game.controlledEntity();
        const kotor::Vec3 feet = led < game.scene().entities.size() ? game.scene().entities[led].position
                                                                    : game.controlledPosition();
        const SceneCamera before = game.camera();
        tickFor(game, 5.0f);
        check(std::fabs(game.deathGameSpeed() - 0.2f) < 0.001f, "death_game_speed_a_fifth_after_four_seconds");
        const SceneCamera after = game.camera();
        // Distance halves its gap to 3.0 each frame (less where a wall pulls it in); the pitch eases toward straight down.
        const float distance = kotor::length(after.eye - feet);
        logInfo(concat("endgame: death camera distance ", distance, " forward z ", before.forward.z, " -> ",
                       after.forward.z));
        // The gap closes on the body's distance while the eye hangs off the lifted look point, so it settles near
        // 3 + 2 x lift (the lift still easing from 0.75), not at 3.
        check(distance <= 4.0f && after.forward.z < before.forward.z, "death_camera_orbits_down_toward_the_body");
    }

    logInfo(ok ? "endgame family: PASS" : "endgame family: FAIL");
    return ok ? 0 : 20;
}

// ---- the last actions: --family-test actions --------------------------------

int runRemainingActionsFamilyTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("actions: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    settleIntro(game);
    ScriptApi api{game};
    const std::uint32_t pc = game.scriptWorld().pc;
    const std::size_t traskEntity = game.findEntity("end_trask");
    if (traskEntity == static_cast<std::size_t>(-1)) {
        logError("actions: end_trask missing");
        return 21;
    }
    const std::uint32_t trask = game.objectForEntityIndex(traskEntity);
    // Runs one action with `self` as the caller, through the VM's own action path.
    const auto as = [&](std::uint32_t self, std::uint16_t id, Args args) {
        return game.actionAsForTest(self, id, args);
    };
    const auto traskAt = [&] { return api.position(trask); };
    const auto gapTo = [&](kotor::Vec3 point) {
        const kotor::Vec3 at = traskAt();
        return std::hypot(at.x - point.x, at.y - point.y);
    };

    // Floor items are in the area's object list; held items are not. retail 00555720.
    {
        const auto countFloor = [&](std::uint32_t wanted) {
            int found = 0;
            const std::uint32_t area = static_cast<std::uint32_t>(callAction(game, 24, {obj(pc)}));
            for (std::int64_t id = callAction(game, 93, {obj(area), num(32767)});
                 id != script::kObjectInvalid && id > 0;
                 id = callAction(game, 94, {obj(area), num(32767)})) {
                found += static_cast<std::uint32_t>(id) == wanted ? 1 : 0;
            }
            return found;
        };
        const std::int64_t location = callAction(game, 213, {obj(pc)});
        const std::vector<script::Value> where{script::Value::makeEngine(location)};
        script::Vm vm({});
        const auto created = game.action(766, {text("g_w_blstrpstl001"), where, num(0)}, game.scriptWorld(), vm);
        const std::uint32_t item = created.has_value() && !created->empty()
            ? static_cast<std::uint32_t>(created->front().asInt()) : script::kObjectInvalid;
        check(item != script::kObjectInvalid, "floor_item_created");
        check(countFloor(item) == 1, "floor_item_in_area_list");
        const auto held = game.action(31, {text("g_w_blstrpstl001"), obj(pc), num(1)}, game.scriptWorld(), vm);
        const std::uint32_t carried = held.has_value() && !held->empty()
            ? static_cast<std::uint32_t>(held->front().asInt()) : script::kObjectInvalid;
        check(carried != script::kObjectInvalid && countFloor(carried) == 0, "held_item_not_in_area_list");
    }

    // ActionMoveAwayFromObject (23): opens the distance to at least the asked range.
    {
        const kotor::Vec3 me = api.position(pc);
        as(trask, 23, {obj(pc), num(0), real(static_cast<double>(gapTo(me)) + 3.0)});
        tickFor(game, 8.0f);
        check(gapTo(me) > 2.0f, "move_away_gained_distance");
    }

    // ActionMoveAwayFromLocation (360): the same, from a point.
    {
        const kotor::Vec3 me = api.position(pc);
        const std::int64_t spot = callAction(game, 213, {obj(pc)});
        const float before = gapTo(me);
        const std::vector<script::Value> from{script::Value::makeEngine(spot)};
        as(trask, 360, {from, num(0), real(static_cast<double>(before) + 3.0)});
        tickFor(game, 8.0f);
        check(gapTo(me) > before + 1.0f, "move_away_from_location_gained_distance");
    }

    // A planted mine: detect, flag (0050e400), examine (0050e900), recover into the inventory (00518c40).
    {
        const std::size_t mine = api.entityFor(trask);
        check(mine != static_cast<std::size_t>(-1), "mine_host_found");
        if (mine != static_cast<std::size_t>(-1)) {
            kotor::Entity& host = api.scene().entities[mine];
            const kotor::Entity saved = host;
            host.trapFlag = true;
            host.trapDetectable = true;
            host.trapDisarmable = true;
            host.trapDetected = false;
            host.trapDisarmed = false;
            host.trapFlagged = false;
            host.trapDetectDC = 1;
            host.trapDisarmDC = 1;
            host.trapType = 1;
            const auto stacks = [&]() {
                std::int32_t total = 0;
                for (const InventoryItem& item : game.inventory()) {
                    total += item.stack;
                }
                return total;
            };
            check(!game.flagTrap(mine) && !game.recoverTrap(mine), "undetected_mine_cannot_be_worked");
            check(game.detectTrap(mine) && host.trapDetected, "mine_detected");
            check(game.examineTrap(mine), "mine_examined");
            check(game.flagTrap(mine) && host.trapFlagged, "mine_flagged_0050e400");
            const std::int32_t before = stacks();
            check(game.recoverTrap(mine) && host.trapDisarmed, "mine_recovered_00518c40");
            check(stacks() == before + 1, "recovered_mine_enters_the_inventory");
            host = saved;
        }
    }

    // ActionForceFollowObject (167): closes it again and keeps the queue until cleared.
    {
        as(trask, 9, {});
        as(trask, 167, {obj(pc), real(1.5)});
        tickFor(game, 8.0f);
        check(gapTo(api.position(pc)) < 4.0f, "force_follow_closed_gap");
        check(callAction(game, 522, {obj(trask)}) == 35, "force_follow_reports_action_follow");
        as(trask, 9, {});
        check(api.actor(trask).queue.empty(), "clear_ends_follow");
    }

    // ActionFollowLeader (730): follows whoever leads, without naming them.
    {
        as(trask, 730, {});
        check(!api.actor(trask).queue.empty()
                  && api.actor(trask).queue.front().kind == ActorActionKind::FollowObject,
              "follow_leader_queued");
        // 0057a2b0 maps internal action 0x3d (ActionFollowLeader) to ACTION_FOLLOWLEADER 38; 0x37 stays 35.
        check(callAction(game, 522, {obj(trask)}) == 38, "follow_leader_reports_action_followleader_0057a2b0");
        as(trask, 9, {});
    }

    // ActionRandomWalk (20): moves and runs until cleared.
    {
        const kotor::Vec3 before = traskAt();
        as(trask, 20, {});
        // 00515ac0: each leg waits 3 s first. Old rule: the first leg set off at once.
        tickFor(game, 2.5f);
        check(gapTo(before) < 0.05f, "random_walk_waits_3s_first_00515ac0");
        tickFor(game, 5.5f);
        check(gapTo(before) > 0.05f, "random_walk_moved");
        check(!api.actor(trask).queue.empty(), "random_walk_still_running");
        as(trask, 9, {});
    }

    // ActionBarkString (700) waits its turn; BarkString (671) does not.
    {
        as(trask, 700, {num(10242)});
        check(api.sim().presentation.lastBarkStrref != 10242 || !api.actor(trask).queue.empty(), "bark_queued");
        tickFor(game, 0.2f);
        check(api.sim().presentation.lastBarkStrref == 10242, "bark_shown");
        check(api.sim().presentation.lastBarkSpeaker == trask, "bark_speaker");
    }

    // ActionEquipMostDamagingMelee/Ranged (399, 400): the blaster above is the player's.
    {
        as(pc, 400, {num(script::kObjectInvalid)});
        tickFor(game, 0.2f);
        const std::uint32_t right = static_cast<std::uint32_t>(callAction(game, 155, {num(4), obj(pc)}));
        check(right != script::kObjectInvalid && right != 0, "equip_most_damaging_ranged");
    }

    // CutsceneAttack (503): no roll; a hit result deals exactly the damage.
    {
        const std::int64_t before = callAction(game, 49, {obj(trask)}); // GetCurrentHitPoints
        as(pc, 503, {obj(trask), num(0), num(1), num(3)});
        tickFor(game, 1.5f);
        check(callAction(game, 49, {obj(trask)}) < before, "cutscene_attack_hit_damaged");
        const std::int64_t after = callAction(game, 49, {obj(trask)});
        as(pc, 503, {obj(trask), num(0), num(4), num(3)}); // ATTACK_RESULT_MISS
        tickFor(game, 1.5f);
        check(callAction(game, 49, {obj(trask)}) == after, "cutscene_attack_miss_harmless");
    }

    // Immunity and poison queries read the effect list.
    {
        check(callAction(game, 751, {obj(trask)}) == 0, "not_poisoned");
        check(callAction(game, 274, {obj(trask), num(2)}) == 0, "not_immune_to_poison");
    }

    // Presentation and movement memory.
    {
        as(trask, 323, {num(0), num(0), num(1)});
        check(!api.actor(trask).destroyable && api.actor(trask).selectableWhenDead, "set_is_destroyable");
        callAction(game, 421, {obj(pc), num(1), num(0)});
        check(api.actor(pc).saberOverride && !api.actor(pc).saberPowered, "lightsaber_powered");
        callAction(game, 152, {num(1), num(100), num(200)});
        check(api.sim().presentation.returnOption && api.sim().presentation.returnStrref == 100,
              "return_strref");
        callAction(game, 517, {num(3)});
        check(game.pendingTutorialWindow() == -1, "tutorial_window_3_does_nothing"); // retail 00547340
        callAction(game, 517, {num(1)});
        check(game.pendingTutorialWindow() == 40, "tutorial_window_1_is_row_40");
        game.dismissTutorialWindow();
        callAction(game, 517, {num(1)});
        check(game.pendingTutorialWindow() == -1, "tutorial_only_once");
        callAction(game, 517, {num(0)});
        check(game.pendingTutorialWindow() == 9, "tutorial_window_0_is_row_9");
        game.dismissTutorialWindow();
        callAction(game, 430, {});
        check(api.sim().presentation.battleMusic, "battle_music_on");
        callAction(game, 431, {});
        check(!api.sim().presentation.battleMusic, "battle_music_off");
        const std::string room = game.scene().rooms.empty() ? std::string{} : game.scene().rooms.front().room;
        callAction(game, 738, {text(room), num(1)});
        check(!room.empty() && !api.sim().presentation.roomAnimations.empty(), "room_animation_known_room");
        const std::size_t rooms = api.sim().presentation.roomAnimations.size();
        callAction(game, 738, {text("no_such_room"), num(1)});
        check(api.sim().presentation.roomAnimations.size() == rooms, "room_animation_unknown_ignored");
        const std::size_t visuals = api.sim().presentation.areaVisuals.size();
        callAction(game, 677, {num(1), {script::Value::makeEngine(callAction(game, 213, {obj(pc)}))}});
        check(api.sim().presentation.areaVisuals.size() == visuals + 1, "area_visual");
        {
            const auto userEvent = [&](std::int32_t number) {
                return script::Value::makeEngine(callAction(game, 132, {num(number)}));
            };
            check(game.engineValuesEqual(userEvent(1), userEvent(1)) && !game.engineValuesEqual(userEvent(1), userEvent(2)),
                  "events_compare_by_content");
        }
        callAction(game, 57, {num(1)});
        check(game.scriptPauseActive(), "pause_requested");
        game.clearScriptPause();
        check(callAction(game, 121, {num(2)}) == 6, "rounds_to_seconds");
    }

    // A closed door: YavinHackCloseDoor (771) closes an open one.
    {
        const std::size_t door = game.findEntity("end_door16");
        if (door != static_cast<std::size_t>(-1)) {
            game.scene().entities[door].open = true;
            callAction(game, 771, {obj(game.objectForEntityIndex(door))});
            check(!game.scene().entities[door].open, "yavin_hack_closes_door");
        }
    }

    logInfo(ok ? "actions family: PASS" : "actions family: FAIL");
    return ok ? 0 : 21;
}

// ---- --action-coverage ------------------------------------------------------

namespace {

// Actions shipped scripts name that have no effect here on purpose. Each needs its reason.
const std::map<std::uint16_t, const char*>& documentedNoOps()
{
    static const std::map<std::uint16_t, const char*> list = {};
    return list;
}

} // namespace

int runActionCoverage(GameSession& game, const std::string& corpusDir, const std::string& outPath)
{
    std::map<std::uint16_t, std::pair<int, std::string>> uses;
    int files = 0;
    if (!corpusDir.empty()) {
        for (const auto& entry : std::filesystem::directory_iterator(corpusDir)) {
            if (entry.path().extension() != ".ncs") {
                continue;
            }
            std::ifstream in(entry.path(), std::ios::binary);
            const std::vector<std::uint8_t> bytes((std::istreambuf_iterator<char>(in)),
                                                  std::istreambuf_iterator<char>());
            std::set<std::uint16_t> seen;
            try {
                for (const script::Instruction& instruction : script::decodeNcs(bytes)) {
                    if (instruction.op == script::Op::ACTION) {
                        seen.insert(instruction.actionId);
                    }
                }
            } catch (const std::exception&) {
                continue;
            }
            ++files;
            for (const std::uint16_t id : seen) {
                auto& use = uses[id];
                ++use.first;
                if (use.second.empty()) {
                    use.second = entry.path().stem().string();
                }
            }
        }
    }

    script::World scratchWorld;
    script::ActionRuntime scratch(&scratchWorld, nullptr);
    script::Vm scratchVm({});
    const HandlerTable& table = ScriptApi{game}.sim().handlers;
    std::ofstream out(outPath);
    out << "id\tname\tstatus\tscripts\texample\n";
    int unhandled = 0;
    int used = 0;
    constexpr int kActionCount = 772;
    for (int raw = 0; raw < kActionCount; ++raw) {
        const std::uint16_t id = static_cast<std::uint16_t>(raw);
        std::string status;
        if (table.get(id)) {
            status = "table";
        } else {
            // The legacy switch has no table to read, so it is asked. A scratch world,
            // and every action declared handled by answering at all.
            bool answered = false;
            try {
                script::Vm vm({});
                answered = game.action(id, {}, scratchWorld, vm).has_value();
            } catch (const std::exception&) {
                answered = true;
            }
            status = answered ? "switch" : scratch.fallbackKind(id, scratchVm);
        }
        const auto use = uses.find(id);
        const int count = use != uses.end() ? use->second.first : 0;
        used += count > 0 ? 1 : 0;
        const bool bad = status == "default" || status == "queue-only" || status == "swmg-cell";
        const bool allowed = documentedNoOps().contains(id);
        out << raw << '\t' << script::actionSpec(id).name << '\t' << status
            << (bad && allowed ? "(documented no-op)" : "") << '\t' << count << '\t'
            << (use != uses.end() ? use->second.second : "") << '\n';
        if (count > 0 && bad && !allowed) {
            ++unhandled;
            logError(concat("action coverage: ", raw, " ", script::actionSpec(id).name, " is ", status,
                            " and used by ", count, " scripts, e.g. ", use->second.second));
        }
    }
    logInfo(concat("action coverage: files=", files, " used_actions=", used, " unhandled=", unhandled));
    return unhandled == 0 ? 0 : 22;
}

} // namespace ke
