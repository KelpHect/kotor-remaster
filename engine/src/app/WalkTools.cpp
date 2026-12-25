#include "app/WalkTools.h"

#include "core/Log.h"
#include "game/Chargen.h"
#include "game/GameSession.h"
#include "game/MiniGame3D.h"
#include "game/ScriptHost.h"
#include "kotor/ResourceMisses.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iomanip>
#include <sstream>

namespace ke {

namespace {

constexpr std::size_t kNone = static_cast<std::size_t>(-1);

std::string lowerText(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

std::vector<std::string> splitWords(const std::string& line)
{
    std::vector<std::string> out;
    std::istringstream stream(line);
    for (std::string word; stream >> word;) {
        out.push_back(word);
    }
    return out;
}

std::string fixed(double value, int digits = 2)
{
    std::ostringstream stream;
    stream << std::fixed << std::setprecision(digits) << value;
    return stream.str();
}

float dist2D(kotor::Vec3 a, kotor::Vec3 b)
{
    return std::hypot(a.x - b.x, a.y - b.y);
}

const char* useOutcomeName(int outcome)
{
    switch (outcome) {
    case 0: return "invalid";
    case 1: return "out-of-range";
    case 2: return "refused";
    case 3: return "locked";
    case 4: return "opened";
    case 5: return "closed";
    case 6: return "transition";
    case 7: return "looted";
    case 8: return "used";
    default: return "none";
    }
}

const char* kindName(kotor::EntityKind kind)
{
    switch (kind) {
    case kotor::EntityKind::Door: return "door";
    case kotor::EntityKind::Placeable: return "placeable";
    case kotor::EntityKind::Creature: return "creature";
    case kotor::EntityKind::Waypoint: return "waypoint";
    case kotor::EntityKind::Trigger: return "trigger";
    case kotor::EntityKind::Encounter: return "encounter";
    case kotor::EntityKind::Sound: return "sound";
    case kotor::EntityKind::Store: return "store";
    default: return "unknown";
    }
}

// The keys a step line may carry as key=value; everything else stays positional.
bool isOptionKey(const std::string& key)
{
    return key == "timeout" || key == "stop" || key == "range" || key == "kinds" || key == "nth" || key == "kills" || key == "powers" || key == "heal" || key == "below"
        || key == "on" || key == "maxgear" || key == "targets" || key == "count";
}

bool isFlagWord(const std::string& word)
{
    return word == "walk" || word == "noskip" || word == "accept";
}

bool compare(double left, const std::string& op, double right)
{
    if (op == "=" || op == "==") return left == right;
    if (op == "!=") return left != right;
    if (op == "<") return left < right;
    if (op == ">") return left > right;
    if (op == "<=") return left <= right;
    if (op == ">=") return left >= right;
    return false;
}

} // namespace

WalkDriver::WalkDriver(bool godmode, double fixedDt)
    : godmode_(godmode)
    , fixedDt_(fixedDt)
{
}

std::string WalkDriver::where(GameSession& game) const
{
    const kotor::Vec3 at = game.controlledPosition();
    return concat("module=", game.module(), " pos=", fixed(static_cast<double>(at.x)), ",", fixed(static_cast<double>(at.y)), ",", fixed(static_cast<double>(at.z)));
}

double WalkDriver::option(const std::string& key, double fallback) const
{
    const auto it = opts_.find(key);
    return it == opts_.end() ? fallback : std::atof(it->second.c_str());
}

bool WalkDriver::flag(const std::string& key) const
{
    return std::find(words_.begin() + 1, words_.end(), key) != words_.end();
}

std::vector<std::string> WalkDriver::positional() const
{
    std::vector<std::string> out;
    for (std::size_t i = 1; i < words_.size(); ++i) {
        const std::size_t eq = words_[i].find('=');
        if ((eq != std::string::npos && isOptionKey(words_[i].substr(0, eq))) || isFlagWord(words_[i])) {
            continue;
        }
        out.push_back(words_[i]);
    }
    return out;
}

std::string WalkDriver::blockReason(GameSession& game) const
{
    if (game.dialogue().active) return "dialogue";
    if (game.moviePlaying()) return "movie";
    if (game.miniGameActive()) return "minigame";
    if (game.pazaakActive()) return "pazaak";
    if (game.partySelection().active) return "party-selection";
    if (game.activePanel() != UiPanel::None) return "panel";
    if (game.galaxyMapOpen()) return "galaxy-map";
    if (game.controlLocked()) return "control-locked";
    if (game.controlledDead()) return "dead";
    if (game.scriptPauseActive()) return "script-pause";
    if (game.controlledRunsScriptActions()) return "script-actions";
    if (game.creditsActive()) return "credits";
    return {};
}

// ---------------------------------------------------------------------------------------------- per frame

void WalkDriver::tick(GameSession& game)
{
    const auto now = std::chrono::steady_clock::now();
    double wallMs = 0.0;
    if (haveLastTick_) {
        wallMs = std::chrono::duration<double, std::milli>(now - lastTick_).count();
        frameMs_.push_back(static_cast<float>(wallMs));
    }
    lastTick_ = now;
    haveLastTick_ = true;
    sim_ += fixedDt_ > 0.0 ? fixedDt_ : std::min(wallMs / 1000.0, 0.25);

    if (game.module() != lastModule_) {
        if (!lastModule_.empty()) {
            // The frame that ran the load carries its wall time.
            loads_.emplace_back(game.module(), wallMs);
            logInfo(concat("WALK load step=", stepNo_, " from=", lastModule_, " module=", game.module(), " ms=", fixed(wallMs, 0)));
        }
        lastModule_ = game.module();
    }
    // The player's OK on the boxes that hold the world.
    if (game.pendingTutorialWindow() >= 0) {
        logInfo(concat("WALK note step=", stepNo_, " tutorial ", game.pendingTutorialWindow(), " dismissed"));
        game.dismissTutorialWindow();
    }
    if (game.statusSummaryOpen()) {
        game.dismissStatusSummary();
    }
    // ShowUpgradeScreen (Zhar's lightsaber on danm13) holds the world until the player leaves it by its Back button,
    // which closes the screen (GameScreens::closeScreen -> closeUpgradeScreen) and changes nothing on the item.
    if (game.upgradeScreenOpen()) {
        logInfo(concat("WALK note step=", stepNo_, " upgrade screen closed (Back)"));
        game.closeUpgradeScreen();
    }
    scanScripts(game);
    if (godmode_) {
        godmode(game);
    }
    if (stepPolicyOn_) {
        serviceDialogue(game, stepPolicy_);
    } else if (backgroundOn_) {
        serviceDialogue(game, background_);
    }
}

int WalkDriver::healParty(GameSession& game, int below, int limit)
{
    // The player's use of the medpacs in the inventory: each party member at or below `below` percent of its hit
    // points gets one medpac (ActivateItem through useItem, the spell the item names), until none is left or all
    // are above the mark. Nothing is healed for free.
    int used = 0;
    int rounds = 0;
    bool again = true;
    while (again && rounds++ < limit) {
        again = false;
        for (const std::uint32_t object : game.partyObjects()) {
            std::int32_t hp = 0;
            std::int32_t maxHp = 0;
            if (object == game.controlledObject()) {
                hp = game.controlledHp();
                maxHp = game.controlledMaxHp();
            } else {
                const std::size_t body = game.bodyOfObject(object);
                if (body == kNone || body >= game.scene().entities.size()) {
                    continue;
                }
                hp = game.scene().entities[body].hitPoints;
                maxHp = game.scene().entities[body].maxHitPoints;
            }
            if (maxHp <= 0 || hp <= 0 || hp * 100 > maxHp * below) {
                continue;
            }
            std::uint32_t pack = 0;
            for (std::size_t i = 0; i < game.inventory().size() && pack == 0; ++i) {
                const InventoryItem& item = game.inventory()[i];
                if (!item.equipped && item.resref.rfind("g_i_medeqpmnt", 0) == 0 && item.stack > 0) {
                    pack = game.inventoryObject(i);
                }
            }
            if (pack == 0) {
                continue;
            }
            // The medpac heals its user (005b6210 case 10, 004cdf50 event 8): to heal a companion the player takes
            // control of it, uses the medpac, and takes control back.
            const int previous = game.npcForObject(game.controlledObject());
            const int member = game.npcForObject(object);
            const bool switched = object != game.controlledObject();
            if (switched && !game.selectLeaderNpc(member)) {
                continue;
            }
            const bool healed = game.useItem(pack, game.controlledObject(), game.controlledObject());
            if (switched) {
                game.selectLeaderNpc(previous);
            }
            if (healed) {
                ++used;
                again = true;
                logInfo(concat("WALK heal object=", object, " hp=", hp, "/", maxHp, " controlled=", game.controlledObject()));
            }
        }
    }
    return used;
}

void WalkDriver::godmode(GameSession& game)
{
    // Only keeps the party from dying (route discovery): a member at 60 percent of its hit points or less is
    // healed to full through the same heal path a medpac uses, and each member carries the SetMinOneHP flag so a
    // single hit larger than its whole hit point pool (a critical at level 1 does 14 against 12) leaves it at 1
    // instead of dead. Damage and kills are the game's own.
    ScriptApi api{game};
    for (const std::uint32_t object : game.partyObjects()) {
        std::int32_t hp = 0;
        std::int32_t maxHp = 0;
        if (object == game.controlledObject()) {
            hp = game.controlledHp();
            maxHp = game.controlledMaxHp();
        } else {
            const std::size_t index = game.bodyOfObject(object);
            if (index == kNone || index >= game.scene().entities.size()) {
                continue;
            }
            hp = game.scene().entities[index].hitPoints;
            maxHp = game.scene().entities[index].maxHitPoints;
        }
        if (object == api.pc()) {
            api.actor(object).combat.min1Hp = true;
        } else if (const std::size_t body = game.bodyOfObject(object); body != kNone && body < game.scene().entities.size()) {
            game.scene().entities[body].min1Hp = true;
        }
        if (maxHp > 0 && hp > 0 && hp * 10 <= maxHp * 6) {
            healCreature(api, object, maxHp - hp);
        }
    }
}

void WalkDriver::scanScripts(GameSession& game)
{
    const std::vector<std::string>& log = game.scriptLog();
    const std::size_t count = log.size();
    if (count < scriptSeen_) {
        // The session trimmed its log: continue after the last line seen.
        scriptSeen_ = 0;
        for (std::size_t i = count; i-- > 0;) {
            if (log[i] == scriptLastLine_) {
                scriptSeen_ = i + 1;
                break;
            }
        }
    }
    for (std::size_t i = scriptSeen_; i < count; ++i) {
        const std::string& entry = log[i];
        std::string kind;
        std::string name;
        if (entry.rfind("missing script ", 0) == 0) {
            kind = "missing";
            name = entry.substr(15);
        } else if (entry.rfind("decode ", 0) == 0) {
            kind = "decode";
            name = entry.substr(7, entry.find(':') == std::string::npos ? std::string::npos : entry.find(':') - 7);
        } else if (entry.find(" refused") != std::string::npos) {
            kind = "refused";
            const std::vector<std::string> words = splitWords(entry);
            name = words.size() > 1 ? words[1] : entry;
        } else if (const std::size_t at = entry.find(" status="); at != std::string::npos
                   && (entry.rfind("script ", 0) == 0 || entry.rfind("functor ", 0) == 0)) {
            const std::size_t from = at + 8;
            const std::string status = entry.substr(from, entry.find(' ', from) == std::string::npos ? std::string::npos : entry.find(' ', from) - from);
            if (status == "returned" || status == "blocked") {
                continue;
            }
            kind = status;
            const std::vector<std::string> words = splitWords(entry);
            name = words.size() > 1 ? words[1] : entry;
        } else {
            continue;
        }
        const std::string key = kind + " " + name;
        ++scriptFailTotal_;
        const int times = ++scriptFailKinds_[key];
        if (times == 1) {
            scriptFailExample_[key] = concat("module=", game.module(), " step=", stepNo_, " ", entry);
            logInfo(concat("WALK script-fail step=", stepNo_, " module=", game.module(), " kind=", kind, " script=", name,
                           " line=", entry));
        }
    }
    scriptSeen_ = count;
    if (count > 0) {
        scriptLastLine_ = log[count - 1];
    }
}

// ---------------------------------------------------------------------------------------------- dialogue

bool WalkDriver::parsePolicy(const std::vector<std::string>& words, std::size_t from, Policy& out, std::string& error) const
{
    out = Policy{};
    std::vector<std::string> rest;
    for (std::size_t i = from; i < words.size(); ++i) {
        const std::size_t eq = words[i].find('=');
        if (words[i] == "noskip") {
            out.noSkip = true;
        } else if (eq != std::string::npos && isOptionKey(words[i].substr(0, eq))) {
            continue;
        } else {
            rest.push_back(words[i]);
        }
    }
    if (rest.empty() || rest[0] == "first") {
        out.kind = Policy::Kind::First;
        out.text = "first";
        return true;
    }
    const auto addHint = [&](const std::string& spec) {
        // <dlg>:<entry|*>=<option index>[,<dlg>:<entry>=<n>...]
        std::istringstream stream(spec);
        for (std::string part; std::getline(stream, part, ',');) {
            const std::size_t colon = part.find(':');
            const std::size_t eq = part.find('=');
            if (colon == std::string::npos || eq == std::string::npos || eq < colon) {
                error = "bad hint '" + part + "' (want <dlg>:<entry|*>=<option>)";
                return false;
            }
            out.hints[lowerText(part.substr(0, colon)) + ":" + part.substr(colon + 1, eq - colon - 1)] =
                std::atoi(part.c_str() + eq + 1);
        }
        return true;
    };
    if (rest[0] == "index") {
        out.kind = Policy::Kind::Index;
        for (std::size_t i = 1; i < rest.size(); ++i) {
            std::istringstream stream(rest[i]);
            for (std::string part; std::getline(stream, part, ',');) {
                out.indices.push_back(std::atoi(part.c_str()));
            }
        }
        out.text = "index";
        return true;
    }
    if (rest[0] == "hint") {
        out.kind = Policy::Kind::Hint;
        for (std::size_t i = 1; i < rest.size(); ++i) {
            if (!addHint(rest[i])) {
                return false;
            }
        }
        out.text = "hint";
        return true;
    }
    if (rest[0].rfind("hintfile=", 0) == 0) {
        out.kind = Policy::Kind::Hint;
        std::ifstream in(rest[0].substr(9));
        if (!in) {
            error = "cannot read " + rest[0].substr(9);
            return false;
        }
        // One hint per line: <dlg> <entry|*> <option>
        for (std::string line; std::getline(in, line);) {
            if (const std::size_t hash = line.find('#'); hash != std::string::npos) {
                line.erase(hash);
            }
            const std::vector<std::string> parts = splitWords(line);
            if (parts.size() == 3) {
                out.hints[lowerText(parts[0]) + ":" + parts[1]] = std::atoi(parts[2].c_str());
            }
        }
        out.text = "hintfile";
        return true;
    }
    error = "unknown dialogue policy '" + rest[0] + "' (first | index | hint | hintfile=)";
    return false;
}

void WalkDriver::serviceDialogue(GameSession& game, Policy& policy)
{
    const DialogueView& view = game.dialogue();
    if (!view.active) {
        seen_ = DialogueSeen{};
        dialogueStalled_ = false;
        visited_.clear();
        conversationNodes_ = 0;
        return;
    }
    const std::string resref = game.dialogueResref();
    const int optionCount = static_cast<int>(view.options.size());
    if (seen_.resref != resref || seen_.entry != view.entry || seen_.options != optionCount) {
        seen_ = DialogueSeen{resref, view.entry, optionCount, sim_, false};
        dialogueStalled_ = false;
    } else if (sim_ - seen_.since > 30.0) {
        dialogueStalled_ = true;
        if (!seen_.stalledLogged) {
            seen_.stalledLogged = true;
            logWarn(concat("WALK dialogue-stalled step=", stepNo_, " dlg=", resref, " entry=", view.entry,
                           " options=", optionCount, " paused=", game.dialoguePaused() ? 1 : 0));
            ScriptApi api{game};
            for (const auto id : api.sim().pausedObjects) {
                const auto& state = api.actor(id);
                const auto* actor = api.world().get(id);
                std::string pending;
                for (const auto& action : state.queue) {
                    if (pending.size() >= 96) break;
                    if (action.kind == ActorActionKind::StartConversation) {
                        pending += concat("start(", action.object, ",", action.text, "),");
                    } else if (action.kind == ActorActionKind::ResumeConversation) {
                        pending += "resume,";
                    } else {
                        pending += std::to_string(static_cast<int>(action.kind)) + ",";
                    }
                }
                logWarn(concat("WALK paused-object id=", id, " tag=", actor ? actor->tag : "?",
                               " alive=", api.isAlive(id), " commandable=", state.commandable,
                               " queue=", pending, " timers=", api.world().timers.size()));
            }
        }
    }
    if (game.dialoguePaused()) {
        return;
    }
    if (game.dialogueLineSpeaking()) {
        if (!policy.noSkip) {
            game.skipDialogueLine(); // a click on the line, as DialogueScreen sends it
        }
        return;
    }
    std::vector<std::size_t> sayable;
    for (std::size_t i = 0; i < view.options.size(); ++i) {
        if (view.options[i].reply != UINT32_MAX && view.options[i].text != "(Continue)") {
            sayable.push_back(i);
        }
    }
    std::size_t pick = 0;
    const char* via = "continue";
    if (++conversationNodes_ > 300 && !dialogueStalled_) {
        dialogueStalled_ = true; // a hub that never lets go: the step reports it
        logWarn(concat("WALK dialogue-loop step=", stepNo_, " dlg=", resref, " nodes=", conversationNodes_));
    }
    if (!sayable.empty()) {
        // First reply not said yet in this conversation, else the last one (a hub's way out is its last reply).
        pick = sayable.back();
        via = "last";
        for (const std::size_t option : sayable) {
            if (visited_.count(lowerText(resref) + ":" + std::to_string(view.options[option].reply)) == 0) {
                pick = option;
                via = "first";
                break;
            }
        }
        if (policy.kind == Policy::Kind::Index && policy.cursor < policy.indices.size()) {
            const int wanted = policy.indices[policy.cursor++];
            if (wanted >= 0 && static_cast<std::size_t>(wanted) < view.options.size()) {
                pick = static_cast<std::size_t>(wanted);
                via = "index";
            } else {
                via = "index-out-of-range";
            }
        } else if (policy.kind == Policy::Kind::Hint) {
            auto it = policy.hints.find(lowerText(resref) + ":" + std::to_string(view.entry));
            if (it == policy.hints.end()) {
                it = policy.hints.find(lowerText(resref) + ":*");
            }
            if (it != policy.hints.end() && it->second >= 0 && static_cast<std::size_t>(it->second) < view.options.size()) {
                pick = static_cast<std::size_t>(it->second);
                via = "hint";
            }
        }
    }
    const std::uint32_t reply = view.options[pick].reply;
    logInfo(concat("WALK dlg step=", stepNo_, " resref=", resref, " entry=", view.entry, " options=", optionCount,
                   " sayable=", sayable.size(), " pick=", pick, " reply=",
                   reply == UINT32_MAX ? std::string{"end"} : std::to_string(reply), " via=", via));
    ++dialogueNodes_;
    visited_.insert(lowerText(resref) + ":" + std::to_string(reply));
    game.chooseDialogueOption(pick);
}


// ---------------------------------------------------------------------------------------------- steps

int WalkDriver::step(GameSession& game, const std::string& line, bool first)
{
    if (first) {
        const int result = begin(game, line);
        if (result != 0) {
            return result;
        }
    }
    return poll(game);
}

int WalkDriver::done(GameSession& game, bool ok, const std::string& detail)
{
    if (ok) {
        ++passed_;
    } else {
        ++failed_;
        failedLine_ = line_;
    }
    std::string text = concat("WALK step ", stepNo_, ok ? " OK   " : " FAIL ", line_, " | t=", fixed(sim_ - stepStart_, 1), "s ",
                              where(game));
    if (!detail.empty()) {
        text += " " + detail;
    }
    if (ok) {
        logInfo(text);
    } else {
        logError(text);
    }
    stepPolicyOn_ = false;
    return ok ? 1 : -1;
}

int WalkDriver::begin(GameSession& game, const std::string& line)
{
    line_ = line;
    words_ = splitWords(line);
    opts_.clear();
    ++stepNo_;
    stepStart_ = sim_;
    phase_ = 0;
    retries_ = 0;
    takeoverSeen_ = false;
    lockedAt_ = -1.0;
    lastBlock_.clear();
    settledSince_ = -1.0;
    stepPolicyOn_ = false;
    verb_ = words_.empty() ? std::string{} : words_[0];
    for (std::size_t i = 1; i < words_.size(); ++i) {
        const std::size_t eq = words_[i].find('=');
        if (eq != std::string::npos && isOptionKey(words_[i].substr(0, eq))) {
            opts_[words_[i].substr(0, eq)] = words_[i].substr(eq + 1);
        }
    }
    if (verb_ == "goto") {
        timeout_ = option("timeout", 90.0);
        return beginGoto(game);
    }
    if (verb_ == "use" || verb_ == "talk") {
        timeout_ = option("timeout", 90.0);
        return beginUse(game, verb_ == "talk");
    }
    if (verb_ == "dialogue") {
        timeout_ = option("timeout", 120.0);
        return beginDialogue(game);
    }
    if (verb_ == "autodialogue") {
        std::string error;
        if (words_.size() > 1 && words_[1] == "off") {
            backgroundOn_ = false;
            return done(game, true, "policy=off");
        }
        if (!parsePolicy(words_, 1, background_, error)) {
            return done(game, false, "reason=" + error);
        }
        backgroundOn_ = true;
        return done(game, true, "policy=" + background_.text);
    }
    if (verb_ == "fight") {
        gotoModule_ = game.module();
        timeout_ = option("timeout", 180.0);
        calm_ = 0.0;
        lastAttack_ = -10.0;
        lastDoorClick_ = -10.0;
        doorClicks_ = 0;
        fightSeen_.clear();
        fightEver_.clear();
        fightTargets_.clear();
        const auto focus = opts_.find("targets");
        if (focus != opts_.end()) {
            std::istringstream tags(lowerText(focus->second));
            for (std::string tag; std::getline(tags, tag, ',');) {
                if (!tag.empty()) fightTargets_.insert(tag);
            }
            if (fightTargets_.empty()) return done(game, false, "reason=empty-targets");
        }
        fightKilled_ = 0;
        for (const auto& tag : carriedKills_) {
            if (fightTargets_.empty() || fightTargets_.count(tag)) ++fightKilled_;
        }
        carriedKills_.clear();
        return 0;
    }
    if (verb_ == "module") {
        timeout_ = option("timeout", 60.0);
        if (positional().empty()) {
            return done(game, false, "reason=usage: module <name>");
        }
        return 0;
    }
    if (verb_ == "expect") {
        timeout_ = option("timeout", 0.0); // with a timeout the expectation is waited for
        return doExpect(game);
    }
    if (verb_ == "idle") {
        const std::vector<std::string> args = positional();
        idleUntil_ = sim_ + (args.empty() ? 1.0 : std::atof(args[0].c_str()));
        return 0;
    }
    if (verb_ == "partyselect") {
        timeout_ = option("timeout", 30.0);
        return 0;
    }
    if (verb_ == "turret") {
        timeout_ = option("timeout", 180.0);
        turretPilot_ = TurretPilot{};
        turretShots_ = turretHits_ = 0;
        turretSeen_ = false;
        return 0;
    }
    if (verb_ == "race") {
        timeout_ = option("timeout", 900.0);
        raceSeen_ = false;
        raceFire_ = 0;
        raceTicks_ = 0;
        raceSpeed_ = 0.0f;
        raceModule_ = game.module();
        return 0;
    }
    if (verb_ == "galaxy") {
        // The galaxy map screen's planet pick: `galaxy <planetary.2da row>` once the map is up (OK when the pick was
        // accepted, FAIL: not-open, planet-unavailable); `galaxy list` prints the planets the map offers.
        timeout_ = option("timeout", 30.0);
        return 0;
    }
    if (verb_ == "note") {
        return done(game, true, "");
    }
    if (verb_ == "list") {
        return doList(game);
    }
    if (verb_ == "solo") {
        const auto args = positional();
        if (args.size() != 1 || (args[0] != "on" && args[0] != "off")) {
            return done(game, false, "reason=usage: solo on|off");
        }
        const bool before = game.soloMode();
        game.setSoloMode(args[0] == "on");
        return done(game, game.soloMode() == (args[0] == "on"),
                    concat("before=", before, " after=", game.soloMode()));
    }
    if (verb_ == "deposit") {
        const auto args = positional();
        if (args.size() != 1 || game.activePanel() != UiPanel::Loot) {
            return done(game, false, "reason=expected-one-item-and-open-container");
        }
        for (std::size_t i = 0; i < game.inventory().size(); ++i) {
            if (lowerText(game.inventory()[i].resref) == lowerText(args[0]) && game.canPlaceLootItem(i)) {
                return done(game, game.placeLootItem(i), "item=" + args[0]);
            }
        }
        return done(game, false, "reason=no-transferable-item item=" + args[0]);
    }
    if (verb_ == "closeloot") {
        if (game.activePanel() != UiPanel::Loot) {
            return done(game, false, "reason=no-container-open");
        }
        game.closeLoot();
        game.setUiPanel(UiPanel::None);
        return done(game, true, "");
    }
    if (verb_ == "loot") {
        timeout_ = option("timeout", 5.0);
        return 0;
    }
    if (verb_ == "equip" && !positional().empty() && positional()[0] != "all") {
        // The inventory screen's Equip on one item (it takes the place of what is worn in that slot).
        const std::string resref = positional()[0];
        const bool ok = game.equipItem(resref);
        logInfo(concat("WALK equip step=", stepNo_, " item=", resref, " ok=", ok ? 1 : 0));
        return done(game, ok, concat("item=", resref));
    }
    if (verb_ == "equip") {
        // The inventory screen's Equip on everything not worn.
        std::vector<std::string> gear;
        for (const InventoryItem& item : game.inventory()) {
            if (!item.equipped) {
                gear.push_back(item.resref);
            }
        }
        int worn = 0;
        for (const std::string& resref : gear) {
            const bool ok = game.equipItem(resref);
            worn += ok ? 1 : 0;
            logInfo(concat("WALK equip step=", stepNo_, " item=", resref, " ok=", ok ? 1 : 0));
        }
        return done(game, true, concat("worn=", worn, " of=", gear.size()));
    }
    if (verb_ == "give" && !positional().empty()) {
        // Authoring and captures only (not a retail action): `give <resref> [equip]` makes the item in the controlled
        // character's inventory as CreateItemOnObject does (ACT_31, GameSession::giveItem), then wears it if asked.
        const std::string resref = positional()[0];
        const std::uint32_t made = game.giveItem(resref, game.objectOfBody(game.playerEntity()), 1, script::kObjectInvalid);
        const bool wear = positional().size() > 1 && positional()[1] == "equip";
        const bool worn = made != script::kObjectInvalid && wear && game.equipItem(resref);
        logInfo(concat("WALK give step=", stepNo_, " item=", resref, " made=", made != script::kObjectInvalid ? 1 : 0,
                       " worn=", worn ? 1 : 0));
        return done(game, made != script::kObjectInvalid && (!wear || worn), concat("item=", resref));
    }
    if (verb_ == "jedi") {
        // Authoring and captures only: `jedi [guardian|consular|sentinel]` makes the player a Jedi as Dantooine's
        // k_pdan_makejedi does, through the script action AddMultiClass (ACT_389, retail 0052ddc0), which grants the
        // class's level-1 feats (lightsaber proficiency among them). OK when the class is held.
        const std::string which = positional().empty() ? std::string("guardian") : lowerText(positional()[0]);
        const std::int32_t classId = which == "guardian" ? 3 : which == "consular" ? 4 : which == "sentinel" ? 5 : -1;
        if (classId < 0) {
            return done(game, false, "reason=usage: jedi [guardian|consular|sentinel]");
        }
        const std::uint32_t pc = game.scriptWorld().pc;
        game.actionAsForTest(pc, 389, {{script::Value::makeInt(classId)}, {script::Value::makeObject(pc)}});
        const CharacterSheet& sheet = game.character();
        const bool held = sheet.classId == classId || sheet.secondClassId == classId;
        logInfo(concat("WALK jedi step=", stepNo_, " class=", classId, " held=", held ? 1 : 0, " saber_feat=",
                       sheet.hasFeat(43) ? 1 : 0, " feats=", sheet.feats.size()));
        return done(game, held, concat("class=", classId));
    }
    if (verb_ == "stance") {
        // Authoring and captures only: `stance draw` brings the controlled creature's weapons out with no enemy, as
        // entering combat does (retail SetCombatState 004f2610 -> CSWCItem::PowerItem 00647130: a lightsaber hums,
        // plays its power-up sound and its powerup clip); `stance sheathe` puts them away (004f2610 state 0).
        const std::string how = positional().empty() ? std::string() : lowerText(positional()[0]);
        if (how != "draw" && how != "sheathe") {
            return done(game, false, "reason=usage: stance draw|sheathe");
        }
        const bool ok = setWeaponsDrawn(ScriptApi{game}, game.controlledObject(), how == "draw");
        logInfo(concat("WALK stance step=", stepNo_, " ", how, " ok=", ok ? 1 : 0));
        return done(game, ok, how);
    }
    if (verb_ == "anim") {
        // Authoring and captures only: `anim <clip> [loop]` plays a model clip on the controlled creature (a lightsaber
        // swing, c2a1, for the blade captures). FAIL: no-body, or the model has no such clip.
        if (positional().empty()) {
            return done(game, false, "reason=usage: anim <clip> [loop]");
        }
        const std::string clip = lowerText(positional()[0]);
        const bool loop = positional().size() > 1u && lowerText(positional()[1]) == "loop";
        const std::size_t body = game.bodyOfObject(game.controlledObject());
        const bool ok = body != kNone && game.playAnimation(body, clip, loop);
        logInfo(concat("WALK anim step=", stepNo_, " clip=", clip, " loop=", loop ? 1 : 0, " ok=", ok ? 1 : 0));
        return done(game, ok, concat("clip=", clip));
    }
    if (verb_ == "save" && !positional().empty()) {
        // Authoring and captures only: `save <path>` writes the player state as --save/--load use it (GameSession::save).
        const bool ok = game.save(std::filesystem::path(positional()[0]));
        logInfo(concat("WALK save step=", stepNo_, " path=", positional()[0], " ok=", ok ? 1 : 0));
        return done(game, ok, concat("path=", positional()[0]));
    }
    if (verb_ == "levelup") {
        // The sheet's Level Up with Recommended on every step and Accept, or the Auto Level Up button (005af480:
        // experience alone never gives the player the level). OK when the XP has earned a level and it was taken;
        // `optional` passes with nothing waiting.
        const bool waiting = game.levelUpPending();
        const bool took = game.autoLevelUp();
        const bool optional = !positional().empty() && positional()[0] == "optional";
        logInfo(concat("WALK levelup step=", stepNo_, " waiting=", waiting ? 1 : 0, " level=", game.character().level,
                       " hp=", game.playerHp(), "/", game.playerMaxHp()));
        return done(game, took || optional || !waiting, concat("level=", game.character().level));
    }
    if (verb_ == "globals") {
        // Route authoring: the non-zero globals whose name contains the word(s) given (`globals unk`); changes nothing.
        std::string shown;
        for (const auto& [name, value] : game.scriptWorld().globals) {
            bool match = positional().empty();
            for (const std::string& word : positional()) {
                match = match || lowerText(name).find(lowerText(word)) != std::string::npos;
            }
            if (match && value.asInt() != 0) {
                shown += name + "=" + std::to_string(value.asInt()) + " ";
            }
        }
        logInfo(concat("WALK globals step=", stepNo_, " ", shown));
        return done(game, true, "");
    }
    if (verb_ == "sheet") {
        // The controlled character as the sheet and inventory screens show it: route authoring (what powers, feats and
        // items the player has); changes nothing.
        std::string powers;
        for (const std::int32_t power : game.character().powers) {
            powers += std::to_string(power) + ":" + game.rulesPowerName(power) + ",";
        }
        std::string feats;
        for (const std::int32_t feat : game.character().feats) {
            feats += std::to_string(feat) + ",";
        }
        std::string items;
        for (const InventoryItem& item : game.inventory()) {
            items += item.resref + "x" + std::to_string(item.stack) + (item.equipped ? "(worn)" : "") + ",";
        }
        logInfo(concat("WALK sheet step=", stepNo_, " class=", game.character().classId, " level=", game.character().level, " second=",
                       game.character().secondClassId, ":", game.character().secondClassLevel, " fp=", game.forcePoints(), "/",
                       game.character().maxFp, " alignment=", game.character().alignment, " powers=[", powers, "] feats=[", feats,
                       "] items=[", items, "]"));
        for (const std::uint32_t object : game.partyObjects()) {
            const std::size_t body = game.bodyOfObject(object);
            if (body != kNone && body < game.scene().entities.size()) {
                const kotor::Entity& member = game.scene().entities[body];
                std::string known;
                for (const std::int32_t power : member.stats.powers) {
                    known += std::to_string(power) + ",";
                }
                // The PC's hit points and Force live on the session (playerHp_, the character sheet), not on its body
                // entity (a 30/30 placeholder from spawnPlayerAvatar); report the real ones.
                const bool pc = body == game.playerEntity();
                logInfo(concat("WALK sheet member=", member.tag, " hp=", pc ? game.character().hp : member.hitPoints, "/",
                               pc ? game.character().maxHp : member.maxHitPoints, " fp=",
                               pc ? game.forcePoints() : member.stats.forcePoints, " powers=[", known, "]"));
            }
        }
        return done(game, true, "");
    }
    if (verb_ == "cast") {
        // A known Force power through the radial menu's path (GameSession::useForcePower -> the cast action 00514af0):
        // `cast <power id or name> [on=<tag>]` (the target defaults to the caster). FAIL: unknown-power, unknown-target,
        // refused (not known, or not enough Force points).
        const std::vector<std::string> args = positional();
        if (args.empty()) {
            return done(game, false, "reason=usage: cast <power> [on=<tag>]");
        }
        std::int32_t power = -1;
        if (std::isdigit(static_cast<unsigned char>(args[0][0]))) {
            power = std::atoi(args[0].c_str());
        } else {
            for (const std::int32_t known : game.character().powers) {
                std::string label = game.rulesPowerName(known);
                std::string wanted = args[0];
                for (char& c : label) { c = static_cast<char>(std::tolower(static_cast<unsigned char>(c))); }
                for (char& c : wanted) { c = static_cast<char>(std::tolower(static_cast<unsigned char>(c))); }
                if (label.find(wanted) != std::string::npos) {
                    power = known;
                }
            }
        }
        if (power < 0) {
            return done(game, false, "reason=unknown-power");
        }
        std::uint32_t target = 0;
        const auto on = opts_.find("on");
        if (on != opts_.end() && on->second != "self") {
            const std::size_t index = game.findEntity(on->second);
            if (index == kNone) {
                return done(game, false, "reason=unknown-target");
            }
            target = game.objectForEntityIndex(index);
        }
        const bool ok = game.useForcePower(power, target);
        logInfo(concat("WALK cast step=", stepNo_, " power=", power, " target=", target, " ok=", ok ? 1 : 0, " fp=", game.forcePoints()));
        return done(game, ok, ok ? concat("power=", power) : concat("reason=refused power=", power, " fp=", game.forcePoints()));
    }
    if (verb_ == "item") {
        // An inventory item used on a creature as the inventory screen's Use does (GameSession::useItem, the item's own
        // spell, retail 004f8c70): `item <resref> [on=<tag>]`, the target defaults to the controlled creature.
        const std::vector<std::string> args = positional();
        if (args.empty()) {
            return done(game, false, "reason=usage: item <resref> [on=<tag>]");
        }
        std::uint32_t pack = 0;
        for (std::size_t i = 0; i < game.inventory().size() && pack == 0; ++i) {
            const InventoryItem& item = game.inventory()[i];
            if (item.resref == args[0] && item.stack > 0) {
                pack = game.inventoryObject(i);
            }
        }
        if (pack == 0) {
            return done(game, false, "reason=no-item");
        }
        std::uint32_t target = game.controlledObject();
        const auto on = opts_.find("on");
        if (on != opts_.end() && on->second != "self") {
            const std::size_t index = game.findEntity(on->second);
            if (index == kNone) {
                return done(game, false, "reason=unknown-target");
            }
            target = game.objectForEntityIndex(index);
        }
        const bool ok = game.useItem(pack, game.controlledObject(), target);
        logInfo(concat("WALK item step=", stepNo_, " item=", args[0], " target=", target, " ok=", ok ? 1 : 0));
        return done(game, ok, ok ? concat("item=", args[0]) : "reason=refused");
    }
    if (verb_ == "heal") {
        const int used = healParty(game, static_cast<int>(option("below", 50.0)), 40);
        return done(game, true, concat("medpacs=", used));
    }
    if (verb_ == "leader") {
        // The party screen's / Tab key's choice of who is controlled: an NPC slot number or `player`.
        const std::vector<std::string> args = positional();
        if (args.empty()) {
            return done(game, false, "reason=usage: leader <player|0..8>");
        }
        const int npc = args[0] == "player" ? kNpcPlayer : std::atoi(args[0].c_str());
        const bool ok = game.selectLeaderNpc(npc);
        return done(game, ok, ok ? "" : concat("reason=refused npc=", npc, " control_locked=", game.controlLocked() ? 1 : 0));
    }
    if (verb_ == "opendoor") {
        // ActionOpenDoor as a script queues it on the controlled creature (what the retail recording issued): a
        // locked door runs its OnFailToOpen hook, an unlocked one opens. For doors the mouse cannot target.
        const std::vector<std::string> args = positional();
        const std::size_t index = args.empty() ? kNone : game.findEntity(args[0]);
        if (index == kNone) {
            return done(game, false, "reason=unknown-target");
        }
        if (!game.inReach(index, 3.0f)) {
            return done(game, false, "reason=out-of-reach tag=" + args[0]);
        }
        const UseOutcome outcome = game.openDoor(index);
        if (args.size() == 3 && args[1] == "locked") {
            if (index >= game.scene().entities.size()) {
                return done(game, false, "reason=door-gone");
            }
            const auto& door = game.scene().entities[index];
            const bool refused = outcome == UseOutcome::Locked && door.locked && !door.open
                && lowerText(door.keyName) == lowerText(args[2]);
            return done(game, refused, concat("tag=", args[0], " outcome=", useOutcomeName(static_cast<int>(outcome)),
                                              " key=", door.keyName));
        }
        const bool must = args.size() > 1 && args[1] == "must"; // `must`: only an opened door counts
        return done(game, outcome == UseOutcome::Opened || (outcome == UseOutcome::Locked && !must),
                    concat("tag=", args[0], " outcome=", outcome == UseOutcome::Opened ? "opened" : "locked-hook"));
    }
    if (verb_ == "unlock") {
        // The Security skill on a locked door in reach, as the HUD's unlock action does.
        const std::vector<std::string> args = positional();
        const std::size_t index = args.empty() ? kNone : game.findEntity(args[0]);
        if (index == kNone) {
            return done(game, false, "reason=unknown-target");
        }
        if (!game.inReach(index, 3.0f)) {
            return done(game, false, "reason=out-of-reach tag=" + args[0]);
        }
        // A failed Security roll is tried again, as a player clicks again (up to 25 tries; the key is tried first).
        bool ok = false;
        int tries = 0;
        while (!ok && tries < 25) {
            ok = game.unlockDoor(index);
            ++tries;
        }
        return done(game, ok, concat("tag=", args[0], " tries=", tries, " locked=", game.scene().entities[index].locked ? 1 : 0));
    }
    return done(game, false, "reason=unknown verb");
}

// The party fights on its own AI while a goto or an idle runs, so an enemy can fall before the next `fight` step
// begins; the fight step counts those falls (hostiles within 40 m of the leader) toward its kills.
void WalkDriver::scanFallen(GameSession& game)
{
    ScriptApi api{game};
    const std::uint32_t self = game.controlledObject();
    const kotor::Vec3 at = game.controlledPosition();
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        if (!entity.dead || entity.kind != kotor::EntityKind::Creature || entity.partyAvatar) {
            continue;
        }
        const std::string key = entity.tag + "#" + std::to_string(i);
        if (!deadSeen_.insert(key).second) {
            continue;
        }
        const std::uint32_t object = game.objectForEntityIndex(i);
        if (deadScanned_ && verb_ != "fight" && object != script::kObjectInvalid && isEnemy(api, self, object)
            && dist2D(at, entity.position) <= 40.0f) {
            carriedKills_.push_back(lowerText(entity.tag));
        }
    }
    deadScanned_ = true;
}

// The swoop race as a player runs it: only the public view is read, the only inputs are the steering axis and the
// gear shift (the fire key, one gear per press, MiniGame3D's OnFire path). The bot shifts up whenever the gear
// global is below maxgear=<n> (default 6), keeps to the boost pads (trigger followers) and steers round obstacles.
// OK when the minigame has ended (the shipped scripts' EndGame / module change); FAIL `no-race` when none starts.
int WalkDriver::pollRace(GameSession& game)
{
    if (!game.miniGameActive()) {
        if (raceSeen_) {
            const auto found = game.scriptWorld().globals.find("MIN_RACE_GEAR");
            return done(game, true, concat("ticks=", raceTicks_, " peak_speed=", fixed(raceSpeed_, 1), " gear=",
                                           found != game.scriptWorld().globals.end() ? found->second.asInt() : 0,
                                           " module_before=", raceModule_));
        }
        return sim_ - stepStart_ > timeout_ ? done(game, false, "reason=no-race") : 0;
    }
    raceSeen_ = true;
    ++raceTicks_;
    const MiniGameView view = game.miniGameView();
    raceSpeed_ = std::max(raceSpeed_, view.speed);
    const auto found = game.scriptWorld().globals.find("MIN_RACE_GEAR");
    const std::int64_t gear = found != game.scriptWorld().globals.end() ? found->second.asInt() : 0;
    const std::int64_t maxGear = static_cast<std::int64_t>(option("maxgear", 6.0));
    MiniGameInput input;
    if (gear >= 0 && gear < maxGear && --raceFire_ <= 0) {
        input.fire = true;
        raceFire_ = 8;
    }
    if (gear >= 1) {
        const float x = view.playerPosition.x;
        const float y = view.playerPosition.y;
        float wanted = x;
        float bestPad = 1e9f;
        for (const MiniGameFollowerView& pad : view.enemies) {
            const float ahead = pad.position.y - y;
            if (pad.trigger && ahead > 10.0f && ahead < bestPad) {
                bestPad = ahead;
                wanted = pad.position.x;
            }
        }
        float bestObstacle = 1e9f;
        for (const MiniGameObstacleView& obstacle : view.obstacles) {
            const float ahead = obstacle.position.y - y;
            if (ahead > 0.0f && ahead < 150.0f && ahead < bestObstacle && std::fabs(obstacle.position.x - wanted) < 8.0f) {
                bestObstacle = ahead;
                wanted = obstacle.position.x + (x >= obstacle.position.x ? 9.0f : -9.0f);
            }
        }
        input.axisX = std::clamp((wanted - x) * 0.25f, -1.0f, 1.0f);
    }
    game.miniGameSetInput(input);
    return sim_ - stepStart_ > timeout_ ? done(game, false, "reason=timeout") : 0;
}

int WalkDriver::pollTurret(GameSession& game)
{
    const auto stats = concat("shots=", turretShots_, " hits=", turretHits_);
    if (sim_ - stepStart_ > timeout_) {
        return done(game, false, concat(turretSeen_ ? "reason=timeout " : "reason=no-turret ", stats));
    }
    if (!game.miniGameActive()) {
        if (!turretSeen_) return 0;
        if (game.gameEnded() || !turretHits_) return done(game, false, "reason=turret-failed " + stats);
        return done(game, true, stats);
    }
    const MiniGameView view = game.miniGameView();
    if (view.type != 2) return done(game, false, "reason=wrong-minigame");
    turretSeen_ = true;
    turretShots_ = view.playerBulletsFired;
    turretHits_ = view.playerBulletHits;
    const float dt = fixedDt_ > 0.0 ? static_cast<float>(fixedDt_) : 1.0f / 60.0f;
    game.miniGameSetInput(turretPilot_.aim(view, *game.miniGame(), dt));
    return 0;
}

int WalkDriver::poll(GameSession& game)
{
    scanFallen(game);
    if (verb_ == "goto") return pollGoto(game);
    if (verb_ == "use" || verb_ == "talk") return pollUse(game);
    if (verb_ == "dialogue") return pollDialogue(game);
    if (verb_ == "fight") return pollFight(game);
    if (verb_ == "module") return pollModule(game);
    if (verb_ == "expect") return doExpect(game);
    if (verb_ == "idle") {
        return sim_ >= idleUntil_ ? done(game, true, "") : 0;
    }
    if (verb_ == "partyselect") return pollPartySelect(game);
    if (verb_ == "race") return pollRace(game);
    if (verb_ == "turret") return pollTurret(game);
    if (verb_ == "galaxy") {
        if (!game.galaxyMapOpen()) {
            return sim_ - stepStart_ > timeout_ ? done(game, false, "reason=map-not-open") : 0;
        }
        const std::vector<std::string> args = positional();
        if (args.empty() || args[0] == "list") {
            const GalaxyMapState& map = game.galaxyMap();
            std::string listed;
            for (std::size_t i = 0; i < kPlanetSlots; ++i) {
                if (map.available[i]) {
                    listed += concat(listed.empty() ? "" : ",", i, map.selectable[i] ? "" : "(not-selectable)");
                }
            }
            return done(game, true, concat("available=[", listed, "] highlighted=", map.highlighted));
        }
        const int planet = std::atoi(args[0].c_str());
        if (!game.selectPlanet(planet)) {
            return done(game, false, concat("reason=planet-unavailable planet=", planet));
        }
        return done(game, true, concat("planet=", planet));
    }
    if (verb_ == "loot") {
        if (game.activePanel() == UiPanel::Loot || !game.loot().empty()) {
            const std::size_t items = game.loot().size();
            std::string listed;
            for (const InventoryItem& item : game.loot()) {
                listed += concat(listed.empty() ? "" : ",", item.resref, "x", item.stack);
            }
            // `loot <resref>`: the container has to hold that item (the step fails otherwise).
            for (const std::string& wanted : positional()) {
                if (listed.find(wanted) == std::string::npos) {
                    game.closeLoot();
                    game.setUiPanel(UiPanel::None);
                    return done(game, false, concat("reason=missing-item want=", wanted, " items=", items, " [", listed, "]"));
                }
            }
            game.takeAllLoot(); // the container screen's Take All, then its Close
            game.closeLoot();
            game.setUiPanel(UiPanel::None);
            return done(game, true, concat("items=", items, " [", listed, "]"));
        }
        return sim_ - stepStart_ > timeout_ ? done(game, false, "reason=no-container-open") : 0;
    }
    return done(game, false, "reason=unknown verb");
}

// goto ---------------------------------------------------------------------------------------------

int WalkDriver::beginGoto(GameSession& game)
{
    const std::vector<std::string> args = positional();
    if (args.empty()) {
        return done(game, false, "reason=usage: goto <waypoint|tag|x,y>");
    }
    targetText_ = args[0];
    float x = 0.0f;
    float y = 0.0f;
    float z = 0.0f;
    float defaultStop = 0.5f;
    int numbers = 0;
    {
        // "x,y" or "x,y,z"; anything else is a tag.
        std::istringstream point(targetText_);
        char comma = 0;
        if (point >> x >> comma >> y && comma == ',') {
            numbers = 2;
            if (point >> comma >> z && comma == ',') {
                numbers = 3;
            }
        }
    }
    if (numbers >= 2) {
        targetX_ = x;
        targetY_ = y;
        targetZ_ = numbers >= 3 ? z : game.floorHeightAt(x, y);
    } else {
        // A tag: waypoints win over other objects of the same tag; among equals the nearest to the leader.
        const std::string wanted = lowerText(targetText_);
        const kotor::Vec3 from = game.controlledPosition();
        std::size_t best = kNone;
        for (int pass = 0; pass < 2 && best == kNone; ++pass) {
            float bestDistance = 1.0e9f;
            for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
                const kotor::Entity& entity = game.scene().entities[i];
                if (lowerText(entity.tag) != wanted || (pass == 0 && entity.kind != kotor::EntityKind::Waypoint)) {
                    continue;
                }
                const float distance = dist2D(from, entity.position);
                if (distance < bestDistance) {
                    bestDistance = distance;
                    best = i;
                }
            }
        }
        if (best == kNone) {
            return done(game, false, "reason=unknown-target tag=" + targetText_);
        }
        const kotor::Entity& entity = game.scene().entities[best];
        targetX_ = entity.position.x;
        targetY_ = entity.position.y;
        targetZ_ = entity.position.z;
        if (entity.kind == kotor::EntityKind::Trigger) {
            // The trigger object's position is not always inside its volume (Dantooine's to14dw is an off-centre
            // strip); the walker aims at the centroid of its biggest triangle, a point a player can stand on.
            for (const kotor::TriggerVolume& volume : game.scene().triggers) {
                if (volume.entity != best || volume.indices.size() < 3) {
                    continue;
                }
                float bestArea = -1.0f;
                for (std::size_t t = 0; t + 2 < volume.indices.size(); t += 3) {
                    const kotor::Vec3& a = volume.vertices[volume.indices[t]];
                    const kotor::Vec3& b = volume.vertices[volume.indices[t + 1]];
                    const kotor::Vec3& c = volume.vertices[volume.indices[t + 2]];
                    const float area = std::fabs((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y));
                    if (area > bestArea) {
                        bestArea = area;
                        targetX_ = (a.x + b.x + c.x) / 3.0f;
                        targetY_ = (a.y + b.y + c.y) / 3.0f;
                        targetZ_ = (a.z + b.z + c.z) / 3.0f;
                    }
                }
                break;
            }
        }
        switch (entity.kind) {
        case kotor::EntityKind::Waypoint: defaultStop = 0.4f; break;
        case kotor::EntityKind::Trigger: defaultStop = 0.3f; break;
        case kotor::EntityKind::Door:
            defaultStop = 1.8f;
            if (flag("through") && entity.open && !entity.linkedModule.empty()
                && (entity.linkedFlags == 1 || entity.linkedFlags == 2)) {
                // Aim beyond the crossing plane, on the opposite side from the player.
                const float nx = -std::sin(entity.bearing);
                const float ny = std::cos(entity.bearing);
                const float side = (from.x - targetX_) * nx + (from.y - targetY_) * ny;
                const float offset = side > 0.0f ? -2.0f : 2.0f;
                targetX_ += nx * offset;
                targetY_ += ny * offset;
                defaultStop = 0.1f;
            }
            break;
        default: defaultStop = 1.5f; break;
        }
        targetText_ += concat("(", kindName(entity.kind), ")");
    }
    stop_ = static_cast<float>(option("stop", static_cast<double>(defaultStop)));
    doorClicks_ = 0;
    gotoModule_ = game.module();
    return 0;
}

int WalkDriver::pollGoto(GameSession& game)
{
    // `through`: the walk goes through a linked door, and the step is done when the module changes under it.
    if (flag("through") && game.module() != gotoModule_) {
        return done(game, true, concat("left=", gotoModule_, " target=", targetText_));
    }
    if (game.partyAllDown() || game.gameOverMessage()) {
        return done(game, false, concat("reason=party-wiped target=", targetText_,
                                        " player_dead=", game.playerDead() ? 1 : 0));
    }
    if (sim_ - stepStart_ > timeout_) {
        const kotor::Vec3 at = game.controlledPosition();
        return done(game, false, concat("reason=timeout phase=", phase_ == 0 ? "waiting-for-control" : "moving", " block=",
                                        lastBlock_.empty() ? "-" : lastBlock_, " target=", targetText_, " at=", fixed(static_cast<double>(targetX_)),
                                        ",", fixed(static_cast<double>(targetY_)), " remaining=", fixed(static_cast<double>(dist2D(at, {targetX_, targetY_, 0.0f})))));
    }
    if (phase_ == 0) {
        lastBlock_ = blockReason(game);
        if (!lastBlock_.empty() || sim_ < retryWaitUntil_) {
            return 0;
        }
        const kotor::Vec3 target{targetX_, targetY_, targetZ_};
        if (!game.moveTo(target, stop_, !flag("walk"))) {
            std::size_t door = kNone;
            game.pathExists(game.controlledPosition(), target, &door);
            std::string blocker = "none";
            if (door != kNone && door < game.scene().entities.size()) {
                const kotor::Entity& entity = game.scene().entities[door];
                blocker = concat("door:", entity.tag, " open=", entity.open ? 1 : 0, " locked=", entity.locked ? 1 : 0);
            }
            return done(game, false, concat("reason=unreachable target=", targetText_, " at=", fixed(static_cast<double>(targetX_)), ",", fixed(static_cast<double>(targetY_)),
                                            " blocker=", blocker));
        }
        phase_ = 1;
        const kotor::Vec3 at = game.controlledPosition();
        lastProgressX_ = at.x;
        lastProgressY_ = at.y;
        lastProgressAt_ = sim_;
        return 0;
    }
    const kotor::Vec3 at = game.controlledPosition();
    if (phase_ == 2) {
        // The click on the door is walking to it; when it has opened (or not), the walk is issued again.
        if (game.usePending() || game.movePending()) {
            return 0;
        }
        const int outcome = game.takeLastUseOutcome();
        if (outcome == 3 || outcome == 2 || outcome == 1 || outcome == 0) {
            return done(game, false, concat("reason=door-", useOutcomeName(outcome), " target=", targetText_));
        }
        phase_ = 0;
        return 0;
    }
    if (game.movePending()) {
        if (game.controlledDisabled() || dist2D(at, {lastProgressX_, lastProgressY_, 0.0f}) > 0.3f) {
            lastProgressX_ = at.x;
            lastProgressY_ = at.y;
            lastProgressAt_ = sim_;
        } else if (sim_ - lastProgressAt_ > 6.0) {
            return done(game, false, concat("reason=stuck queue=", game.controlledQueueText(), " target=", targetText_, " remaining=",
                                            fixed(static_cast<double>(dist2D(at, {targetX_, targetY_, 0.0f})))));
        }
        return 0;
    }
    const float remaining = dist2D(at, {targetX_, targetY_, 0.0f});
    if (remaining <= std::max(stop_, 0.5f) + 0.6f) {
        return done(game, true, concat("target=", targetText_, " remaining=", fixed(static_cast<double>(remaining))));
    }
    if (game.moveOutcome() == GameSession::MoveOutcome::DoorBlocked) {
        const std::size_t door = game.moveBlockingDoor();
        // A closed door that is not locked: the player clicks it, then walks on.
        if (door != kNone && door < game.scene().entities.size() && !game.scene().entities[door].locked
            && !game.scene().entities[door].open && doorClicks_ < 8 && blockReason(game).empty()) {
            ++doorClicks_;
            game.takeLastUseOutcome();
            if (game.performDefaultAction(door)) {
                logInfo(concat("WALK note step=", stepNo_, " goto opens door=", game.scene().entities[door].tag));
                phase_ = 2;
                return 0;
            }
        }
        std::string blocker = "door";
        if (door != kNone && door < game.scene().entities.size()) {
            const kotor::Entity& entity = game.scene().entities[door];
            blocker = concat("door:", entity.tag, " open=", entity.open ? 1 : 0, " locked=", entity.locked ? 1 : 0,
                             " key=", entity.keyName.empty() ? "-" : entity.keyName);
        }
        return done(game, false, concat("reason=blocked target=", targetText_, " remaining=", fixed(static_cast<double>(remaining)), " blocker=", blocker));
    }
    if (game.moveOutcome() == GameSession::MoveOutcome::Unreachable && !(game.moveAborted() && retries_ < 6)) {
        // A walk aborted against a creature in its way (005d0840 "totally blocked", the bump limit): the way is still
        // open and the player clicks again once the creature has moved on. Only a goal without a way is unreachable.
        std::size_t unusedDoor = kNone;
        if (retries_ < 6 && game.pathExists(at, {targetX_, targetY_, targetZ_}, &unusedDoor)) {
            ++retries_;
            logInfo(concat("WALK note step=", stepNo_, " goto aborted against a creature remaining=", fixed(static_cast<double>(remaining)),
                           " retry=", retries_));
            phase_ = 0;
            retryWaitUntil_ = sim_ + 2.0;
            return 0;
        }
        return done(game, false, concat("reason=unreachable target=", targetText_, " remaining=", fixed(static_cast<double>(remaining))));
    }
    // The walk ended short without a verdict: a scene or script took the control (the player would click again).
    const std::string block = blockReason(game);
    if (retries_ < 6) {
        ++retries_;
        {
            const std::vector<std::string>& events = game.combatLog();
            for (std::size_t i = events.size() > 4 ? events.size() - 4 : 0; i < events.size(); ++i) {
                logInfo(concat("WALK note step=", stepNo_, " event ", events[i]));
            }
        }
        logInfo(concat("WALK note step=", stepNo_, " goto interrupted block=", block.empty() ? "-" : block, " remaining=",
                       fixed(static_cast<double>(remaining)), " retry=", retries_, " move=", static_cast<int>(game.moveOutcome()), " at=",
                       fixed(static_cast<double>(at.x)), ",", fixed(static_cast<double>(at.y))));
        phase_ = 0;
        retryWaitUntil_ = sim_ + 2.0; // the player clicks again a moment later, not in the same frame
        return 0;
    }
    return done(game, false, concat("reason=ended-short target=", targetText_, " remaining=", fixed(static_cast<double>(remaining)), " block=",
                                    block.empty() ? "-" : block));
}

// use / talk ---------------------------------------------------------------------------------------

int WalkDriver::beginUse(GameSession& game, bool talk)
{
    talk_ = talk;
    const std::vector<std::string> args = positional();
    if (args.empty()) {
        return done(game, false, "reason=usage: use|talk <tag>");
    }
    useTag_ = args[0];
    const std::string wanted = lowerText(useTag_);
    const kotor::Vec3 from = game.controlledPosition();
    useIndex_ = kNone;
    float bestDistance = 1.0e9f;
    // nth=<k>: the k-th nearest of several objects sharing the tag (the body bags a fight leaves are all
    // tagged BodyBag), counted from 0.
    const std::size_t nth = static_cast<std::size_t>(std::max(0.0, option("nth", 0.0)));
    std::vector<std::pair<float, std::size_t>> candidates;
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        if (lowerText(entity.tag) != wanted || entity.dead) {
            continue;
        }
        const bool mine = entity.kind == kotor::EntityKind::Trigger && entity.trapFlag
            && entity.trapDetected && !entity.trapDisarmed;
        const bool kindOk = talk ? entity.kind == kotor::EntityKind::Creature
                                 : (entity.kind == kotor::EntityKind::Door || entity.kind == kotor::EntityKind::Placeable
                                    || entity.kind == kotor::EntityKind::Store || mine);
        // The mouse selects only what can be used: a static prop that shares a tag with a container is not a target.
        const bool selectable = talk || mine || entity.kind == kotor::EntityKind::Door || entity.useable;
        const float distance = dist2D(from, entity.position) + (selectable ? 0.0f : 1.0e6f);
        if (kindOk && distance < bestDistance) {
            bestDistance = distance;
            useIndex_ = i;
        }
        if (kindOk) {
            candidates.emplace_back(distance, i);
        }
    }
    // `use BodyBag <resref>`: the bag the player opens is the one that holds the item (the bags a fight leaves are all
    // tagged BodyBag and the player opens them one by one until the item shows; which bag is which depends on where
    // each creature fell).
    const std::vector<std::string> useArgs = positional();
    if (!talk && useArgs.size() > 1) {
        const std::string held = lowerText(useArgs[1]);
        std::size_t holder = kNone;
        float holderGap = 1.0e9f;
        for (const auto& [distance, index] : candidates) {
            for (const std::string& item : game.scene().entities[index].lootItems) {
                if (lowerText(item) == held && distance < holderGap) {
                    holder = index;
                    holderGap = distance;
                }
            }
        }
        if (holder == kNone) {
            return done(game, false, "reason=no-container-holds item=" + useArgs[1]);
        }
        useIndex_ = holder;
        return 0;
    }
    if (nth > 0 && !candidates.empty()) {
        std::stable_sort(candidates.begin(), candidates.end(),
                         [](const auto& a, const auto& b) { return a.first < b.first; });
        useIndex_ = candidates[std::min(nth, candidates.size() - 1)].second;
    }
    if (useIndex_ == kNone) {
        return done(game, false, "reason=unknown-target tag=" + useTag_ + " (alive " + (talk ? "creature" : "door/placeable/store/detected mine") + ")");
    }
    return 0;
}

int WalkDriver::pollUse(GameSession& game)
{
    if (sim_ - stepStart_ > timeout_) {
        return done(game, false, concat("reason=timeout phase=", phase_ == 0 ? "waiting-for-control" : "using", " block=",
                                        lastBlock_.empty() ? "-" : lastBlock_, " tag=", useTag_));
    }
    if (useIndex_ >= game.scene().entities.size()) {
        // A linked door can replace the scene before this poll (lev40_hangar).
        // Only accept a completed transition from an issued use, never a
        // disappearing target on its own. The module step checks the destination.
        if (!talk_ && phase_ == 1
            && game.takeLastUseOutcome() == static_cast<int>(UseOutcome::Transition)) {
            return done(game, true, concat("tag=", useTag_, " outcome=transition"));
        }
        return done(game, false, "reason=target-gone tag=" + useTag_);
    }
    const kotor::Entity& entity = game.scene().entities[useIndex_];
    if (phase_ == 0) {
        lastBlock_ = blockReason(game);
        if (!lastBlock_.empty()) {
            return 0;
        }
        const bool attackWord = std::find(words_.begin(), words_.end(), "attack") != words_.end();
        if (talk_ && entity.hostile && !attackWord) {
            return done(game, false, "reason=hostile (the default action is an attack) tag=" + useTag_);
        }
        game.takeLastUseOutcome();
        if (!game.performDefaultAction(useIndex_)) {
            return done(game, false, concat("reason=not-usable tag=", useTag_, " kind=", kindName(entity.kind), " dead=", entity.dead ? 1 : 0,
                                            " useable=", entity.useable ? 1 : 0,
                                            " control_locked=", game.controlLocked() ? 1 : 0, " dialogue=", game.dialogue().active ? 1 : 0,
                                            " controlled_dead=", game.controlledDead() ? 1 : 0, " index=", useIndex_));
        }
        phase_ = 1;
        lastAttackClick_ = sim_;
        lastProgressAt_ = sim_;
        const kotor::Vec3 at = game.controlledPosition();
        lastProgressX_ = at.x;
        lastProgressY_ = at.y;
        return 0;
    }
    const kotor::Vec3 at = game.controlledPosition();
    // A proximity script can start the requested conversation before the
    // queued click resolves (the sewer cell door). Let the dialogue driver
    // take over only for this object's own authored conversation.
    if (!talk_ && game.dialogue().active && !entity.conversation.empty() && !entity.tag.empty()
        && lowerText(game.dialogue().npcTag) == lowerText(entity.tag)
        && lowerText(game.dialogueResref()) == lowerText(entity.conversation)) {
        return done(game, true, concat("tag=", useTag_, " outcome=dialogue dlg=", game.dialogueResref()));
    }
    if (!talk_ && !blockReason(game).empty()) {
        takeoverSeen_ = true; // a scene took the control mid-walk: the player would click the object again
    }
    // Both containers and the galaxy map pause the remaining approach while open.
    const bool opened = !talk_ && (game.activePanel() != UiPanel::None || game.galaxyMapOpen());
    if (!opened && (game.usePending() || game.movePending())) {
        if (dist2D(at, {lastProgressX_, lastProgressY_, 0.0f}) > 0.3f) {
            lastProgressX_ = at.x;
            lastProgressY_ = at.y;
            lastProgressAt_ = sim_;
        } else if (sim_ - lastProgressAt_ > 6.0) {
            return done(game, false, concat("reason=stuck tag=", useTag_, " distance=", fixed(static_cast<double>(dist2D(at, entity.position)))));
        }
        return 0;
    }
    if (!talk_ && entity.kind == kotor::EntityKind::Trigger) {
        return done(game, entity.trapDisarmed, concat("tag=", useTag_, " disarmed=", entity.trapDisarmed ? 1 : 0));
    }
    if (talk_) {
        if (game.dialogue().active) {
            return done(game, true, concat("tag=", useTag_, " dlg=", game.dialogueResref()));
        }
        // `talk <tag> attack`: a hostile creature's default action is an attack, and a creature that yields
        // (SurrenderToEnemies then ActionStartConversation in its damage hook) opens its conversation after a hit.
        // The click repeats every 3 s until the conversation is up.
        if (entity.hostile && std::find(words_.begin(), words_.end(), "attack") != words_.end() && !entity.dead) {
            if (sim_ - lastAttackClick_ > 3.0) {
                lastAttackClick_ = sim_;
                game.performDefaultAction(useIndex_);
            }
            return 0;
        }
    } else {
        const int outcome = game.takeLastUseOutcome();
        if (outcome == 4 || outcome == 5 || outcome == 6 || outcome == 7 || outcome == 8) {
            return done(game, true, concat("tag=", useTag_, " outcome=", useOutcomeName(outcome)));
        }
        if (outcome >= 0 && std::string(useOutcomeName(outcome)) == "locked" && lockedAt_ < 0.0) {
            // The door's OnFailToOpen hook may open it (k_ptar_alertsith, the Sith guard's lift): give it a moment.
            lockedAt_ = sim_;
        } else if (outcome >= 0) {
            return done(game, false, concat("reason=", useOutcomeName(outcome), " tag=", useTag_, " locked=", entity.locked ? 1 : 0,
                                            " key=", entity.keyName.empty() ? "-" : entity.keyName, " distance=",
                                            fixed(static_cast<double>(dist2D(at, entity.position)))));
        }
        if (lockedAt_ >= 0.0) {
            if (entity.kind == kotor::EntityKind::Door && entity.open) {
                return done(game, true, concat("tag=", useTag_, " outcome=opened-by-hook"));
            }
            if (sim_ - lockedAt_ < 3.0) {
                return 0;
            }
            return done(game, false, concat("reason=locked tag=", useTag_, " locked=", entity.locked ? 1 : 0, " key=",
                                            entity.keyName.empty() ? "-" : entity.keyName, " distance=",
                                            fixed(static_cast<double>(dist2D(at, entity.position)))));
        }
    }
    if (takeoverSeen_ && !blockReason(game).empty()) {
        return 0; // the scene still holds the control: wait it out (autodialogue answers it)
    }
    if (takeoverSeen_ && retries_ < 6) {
        ++retries_;
        takeoverSeen_ = false;
        logInfo(concat("WALK note step=", stepNo_, " use interrupted by a scene, clicking again retry=", retries_));
        phase_ = 0;
        return 0;
    }
    // Settled with nothing to show for it yet: a script reply (OnDialogue, OnUsed) gets two seconds.
    if (settledSince_ < 0.0) {
        settledSince_ = sim_;
    }
    if (sim_ - settledSince_ < 2.0) {
        return 0;
    }
    if (talk_) {
        // What the creature's OnDialogue hook did: the session's last script lines.
        const std::vector<std::string>& lines = game.scriptLog();
        for (std::size_t i = lines.size() > 40 ? lines.size() - 40 : 0; i < lines.size(); ++i) {
            logInfo(concat("WALK script-log ", lines[i]));
        }
        const std::vector<std::string>& combatLog = game.combatLog();
        for (std::size_t i = combatLog.size() > 16 ? combatLog.size() - 16 : 0; i < combatLog.size(); ++i) {
            logInfo(concat("WALK combat-log ", combatLog[i]));
        }
    }
    std::string blocker;
    if (game.moveOutcome() == GameSession::MoveOutcome::DoorBlocked && game.moveBlockingDoor() < game.scene().entities.size()) {
        blocker = " blocker=door:" + game.scene().entities[game.moveBlockingDoor()].tag;
    }
    return done(game, false, concat("reason=", talk_ ? "no-conversation" : "walk-ended-short", " tag=", useTag_, " distance=",
                                    fixed(static_cast<double>(dist2D(at, entity.position))), " move=", static_cast<int>(game.moveOutcome()), blocker));
}

// dialogue -----------------------------------------------------------------------------------------

int WalkDriver::beginDialogue(GameSession& game)
{
    std::string error;
    if (!parsePolicy(words_, 1, stepPolicy_, error)) {
        return done(game, false, "reason=" + error);
    }
    stepPolicyOn_ = true;
    sawDialogue_ = game.dialogue().active;
    dialogueNodes_ = 0;
    return 0;
}

int WalkDriver::pollDialogue(GameSession& game)
{
    stepPolicyOn_ = true;
    if (game.dialogue().active) {
        sawDialogue_ = true;
        if (dialogueStalled_) {
            return done(game, false, concat("reason=stalled dlg=", seen_.resref, " entry=", seen_.entry, " options=", seen_.options));
        }
    } else if (sawDialogue_) {
        return done(game, true, concat("nodes=", dialogueNodes_, " policy=", stepPolicy_.text));
    }
    if (sim_ - stepStart_ > timeout_ && !sawDialogue_ && std::find(words_.begin(), words_.end(), "optional") != words_.end()) {
        return done(game, true, "nodes=0 none-started (optional)");
    }
    if (sim_ - stepStart_ > timeout_) {
        return done(game, false, concat("reason=timeout ", sawDialogue_ ? "dialogue-never-ended" : "no-dialogue-started", " nodes=",
                                        dialogueNodes_));
    }
    return 0;
}

// fight --------------------------------------------------------------------------------------------

int WalkDriver::pollFight(GameSession& game)
{
    // A scripted boss can retreat, turn neutral and return repeatedly. With
    // "through", the encounter ends on travel after contact with an enemy.
    // Check the destination on the next step, before processing another tick.
    if (flag("through") && game.module() != gotoModule_) {
        return done(game, !fightEver_.empty(), concat("left=", gotoModule_, " met=", fightEver_.size()));
    }
    if (game.partyAllDown() || game.gameOverMessage()) {
        // The last combat log lines say what landed (player hp lines carry the hit sizes).
        const std::vector<std::string>& combatLog = game.combatLog();
        for (std::size_t i = combatLog.size() > 14 ? combatLog.size() - 14 : 0; i < combatLog.size(); ++i) {
            logInfo(concat("WALK combat-log ", combatLog[i]));
        }
        return done(game, false, concat("reason=party-wiped hp=", game.controlledHp(), "/", game.controlledMaxHp(), " player_dead=",
                                        game.playerDead() ? 1 : 0, " godmode=", godmode_ ? 1 : 0));
    }
    // A downed leader is not a loss in retail: 004b6da0 (the party-table loop) calls the all-dead handler 005edc40
    // only when every party member is down, and otherwise stands the downed members up once the rest are out of
    // combat; the player steers a member who still stands (passControlIfDown). Only a wiped party fails the step.
    if (game.controlledHp() <= 0 && !game.playerDead()) {
        return 0; // control is passing to a standing member this tick
    }
    const float range = static_cast<float>(option("range", 20.0));
    const kotor::Vec3 at = game.controlledPosition();
    ScriptApi api{game};
    std::size_t nearest = kNone;
    float nearestDistance = 1.0e9f;
    std::string alive;
    int count = 0;
    const std::uint32_t self = game.controlledObject();
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        if (entity.kind != kotor::EntityKind::Creature || entity.partyAvatar) {
            continue;
        }
        // Restrict the player's clicks only. Other enemies and party AI still act normally.
        if (!fightTargets_.empty() && !fightTargets_.count(lowerText(entity.tag))) {
            continue;
        }
        const std::uint32_t object = game.objectForEntityIndex(i);
        if (object == script::kObjectInvalid || !isEnemy(api, self, object)) {
            continue;
        }
        // The fight is the party's: range counts from the nearest member standing, so the PC going down (control
        // passes to a companion elsewhere) does not end the step while the party still fights.
        float distance = dist2D(at, entity.position);
        for (const std::uint32_t member : game.partyObjects()) {
            const std::size_t body = game.bodyOfObject(member);
            if (body != kNone && body < game.scene().entities.size() && !game.scene().entities[body].dead) {
                distance = std::min(distance, dist2D(game.scene().entities[body].position, entity.position));
            }
        }
        if (distance > range) {
            if (entity.dead && fightSeen_.erase(entity.tag + "#" + std::to_string(i)) > 0) {
                ++fightKilled_;
            }
            continue;
        }
        const std::string key = entity.tag + "#" + std::to_string(i);
        if (entity.dead) {
            if (fightSeen_.erase(key) > 0) {
                ++fightKilled_;
            }
            continue;
        }
        fightSeen_.insert(key);
        fightEver_.insert(key);
        ++count;
        if (alive.size() < 200) {
            alive += (alive.empty() ? "" : ",") + entity.tag + "@" + fixed(static_cast<double>(distance), 1) + "/hp" + std::to_string(entity.hitPoints);
        }
        if (distance < nearestDistance) {
            nearestDistance = distance;
            nearest = i;
        }
    }
    if (sim_ - stepStart_ > timeout_) {
        const std::vector<std::string>& combatLog = game.combatLog();
        for (std::size_t i = combatLog.size() > 14 ? combatLog.size() - 14 : 0; i < combatLog.size(); ++i) {
            logInfo(concat("WALK combat-log ", combatLog[i]));
        }
        return done(game, false, concat("reason=timeout hostiles=", count, " [", alive, "] killed=", fightKilled_, " player_hp=",
                                        game.controlledHp(), "/", game.controlledMaxHp(), " block=", blockReason(game),
                                        " queue=", game.controlledQueueSize()));
    }
    const std::string block = blockReason(game);
    if (option("heal", 0.0) > 0.0 && block.empty() && sim_ - lastHeal_ >= 1.5) {
        lastHeal_ = sim_;
        healParty(game, static_cast<int>(option("heal", 0.0)), 1);
    }
    // The attack walk met a closed door: the player clicks it open (as goto does), then the attack goes on.
    if (count > 0 && block.empty() && game.moveOutcome() == GameSession::MoveOutcome::DoorBlocked && sim_ - lastDoorClick_ >= 1.0) {
        const std::size_t door = game.moveBlockingDoor();
        if (door != kNone && door < game.scene().entities.size() && !game.scene().entities[door].locked
            && !game.scene().entities[door].open && doorClicks_ < 8) {
            ++doorClicks_;
            lastDoorClick_ = sim_;
            game.takeLastUseOutcome();
            if (game.performDefaultAction(door)) {
                logInfo(concat("WALK note step=", stepNo_, " fight opens door=", game.scene().entities[door].tag));
                return 0;
            }
        }
    }
    if (count == 0) {
        calm_ += fixedDt_ > 0.0 ? fixedDt_ : 0.016;
        if (!block.empty()) {
            calm_ = 0.0; // a conversation or scene is still playing: the encounter has not begun or ended
        }
        if (!flag("through") && block.empty() && sim_ - stepStart_ >= 1.0 && calm_ >= 1.5 && game.controlledQueueSize() == 0) {
            if (flag("log")) {
                const std::vector<std::string>& combatLog = game.combatLog();
                for (std::size_t i = 0; i < combatLog.size(); ++i) {
                    logInfo(concat("WALK combat-log ", combatLog[i]));
                }
            }
            // A fight that ended with nothing killed did not happen (nothing in range, or skipped): it fails unless
            // the line says `optional`; kills=<n> sets how many must fall (default 1).
            const int required = flag("optional") ? 0 : static_cast<int>(option("kills", 1.0));
            if (fightKilled_ < required) {
                return done(game, false, concat("reason=no-enemy killed=", fightKilled_, " required=", required, " hp=",
                                                game.controlledHp(), "/", game.controlledMaxHp()));
            }
            return done(game, true, concat("killed=", fightKilled_, " met=", fightEver_.size(), " hp=", game.controlledHp(), "/", game.controlledMaxHp()));
        }
        return 0;
    }
    calm_ = 0.0;
    if (!block.empty() && block != "dialogue") {
        return 0;
    }
    if (block.empty() && sim_ - lastAttack_ >= 0.75 && nearest != kNone
        && (game.controlledQueueSize() == 0 || game.combatTarget() == UINT32_MAX
            || game.combatTarget() >= game.scene().entities.size() || game.scene().entities[game.combatTarget()].dead)) {
        lastAttack_ = sim_;
        // `powers=a,b,c`: the player's Force powers (names or ids of known powers) are cast in turn on the nearest
        // hostile through the radial menu's path (useForcePower) while Force points last; the attack command goes
        // out when a power is refused.
        const auto powerList = opts_.find("powers");
        if (powerList != opts_.end() && sim_ - lastCast_ >= 1.0) {
            std::vector<std::string> names;
            std::string current;
            for (const char c : powerList->second + ",") {
                if (c == ',') {
                    if (!current.empty()) {
                        names.push_back(current);
                    }
                    current.clear();
                } else {
                    current += c;
                }
            }
            for (std::size_t tries = 0; tries < names.size(); ++tries) {
                const std::string& name = names[(powerCursor_ + tries) % names.size()];
                std::int32_t power = -1;
                if (std::isdigit(static_cast<unsigned char>(name[0]))) {
                    power = std::atoi(name.c_str());
                } else {
                    for (const std::int32_t known : game.character().powers) {
                        std::string label = game.rulesPowerName(known);
                        std::string wanted = name;
                        for (char& c : label) { c = static_cast<char>(std::tolower(static_cast<unsigned char>(c))); }
                        for (char& c : wanted) { c = static_cast<char>(std::tolower(static_cast<unsigned char>(c))); }
                        if (label.find(wanted) != std::string::npos) {
                            power = known;
                            break;
                        }
                    }
                }
                if (power >= 0 && game.useForcePower(power, game.objectForEntityIndex(nearest))) {
                    powerCursor_ = (powerCursor_ + tries + 1) % names.size();
                    lastCast_ = sim_;
                    logInfo(concat("WALK fight cast power=", power, " on=", game.scene().entities[nearest].tag, " fp=", game.forcePoints()));
                    return 0;
                }
            }
        }
        if (sim_ - lastCast_ < 2.5 && game.controlledQueueSize() > 0) {
            return 0; // the cast is still playing; a new attack command would cancel it
        }
        // The attack command names the chosen hostile (a click on it) and the controlled creature walks
        // to it; attackNearestHostile only looks 20 m out, so a hostile 20 to range metres away was
        // never attacked and the fight timed out with it standing there.
        game.attackEntity(nearest);
    }
    return 0;
}

// module -------------------------------------------------------------------------------------------

int WalkDriver::pollModule(GameSession& game)
{
    const std::string wanted = positional().front();
    if (lowerText(game.module()) == lowerText(wanted)) {
        return done(game, true, "");
    }
    if (sim_ - stepStart_ > timeout_) {
        return done(game, false, concat("reason=timeout wanted=", wanted, " block=", blockReason(game).empty() ? "-" : blockReason(game)));
    }
    return 0;
}

// expect -------------------------------------------------------------------------------------------

int WalkDriver::doExpect(GameSession& game)
{
    // `done` for an expectation: a false one keeps waiting while the step's timeout (timeout=<s>) has not run out.
    const auto verdict = [&](bool ok, const std::string& detail) {
        if (!ok && timeout_ > 0.0 && sim_ - stepStart_ < timeout_) {
            return 0;
        }
        return done(game, ok, detail);
    };
    const std::vector<std::string> args = positional();
    if (args.empty()) {
        return done(game, false, "reason=usage: expect module|dialogue|scriptfailures|localbool|global|journal|item|alive|dead|near|credits|party ...");
    }
    const std::string& what = args[0];
    if (what == "module" && args.size() >= 2) {
        const bool ok = lowerText(game.module()) == lowerText(args[1]);
        return verdict(ok, ok ? "" : "reason=module-is-" + game.module());
    }
    if (what == "dialogue" && args.size() == 2) {
        // An unrelated trigger can interrupt the walk to the requested NPC.
        if (!game.dialogue().active) {
            return verdict(false, "reason=no-active-dialogue");
        }
        const auto actual = game.dialogueResref();
        return verdict(lowerText(actual) == lowerText(args[1]), concat("dlg=", actual));
    }
    if (what == "scriptfailures" && args.size() == 3) {
        std::istringstream input(args[2]);
        int expected = 0;
        if (!(input >> expected) || !input.eof() || expected < 0) {
            return done(game, false, "reason=invalid-script-failure-count");
        }
        scanScripts(game);
        return verdict(compare(scriptFailTotal_, args[1], expected), concat("count=", scriptFailTotal_));
    }
    if (what == "localbool" && args.size() == 5) {
        std::istringstream input(args[2]);
        int index = 0;
        if (!(input >> index) || !input.eof() || index < 0 || index > 95 || args[3] != "="
            || (args[4] != "0" && args[4] != "1")) {
            return done(game, false, "reason=usage: expect localbool <tag> <index> = 0|1");
        }
        const auto& world = game.scriptWorld();
        const auto object = world.byTag(args[1]);
        if (object == script::kObjectInvalid) {
            return verdict(false, "reason=missing-object-" + args[1]);
        }
        // The script API returns the bit mask, so bit 40 reads as 256 when set.
        const bool actual = world.localBoolean(object, index) != 0;
        return verdict(actual == (args[4] == "1"), concat("value=", actual));
    }
    if (what == "global" && args.size() >= 4) {
        const std::int64_t value = game.scriptWorld().getGlobal(args[1]).asInt();
        const bool ok = compare(static_cast<double>(value), args[2], std::atof(args[3].c_str()));
        return verdict(ok, concat("value=", value));
    }
    if (what == "journal" && args.size() >= 4) {
        const std::int32_t value = game.journalState(args[1]);
        const bool ok = compare(value, args[2], std::atof(args[3].c_str()));
        return verdict(ok, concat("state=", value));
    }
    if (what == "disarmed" && args.size() == 2) {
        const auto wanted = lowerText(args[1]);
        const auto range = option("range", 4.0);
        int found = 0;
        int disarmed = 0;
        for (const auto& entity : game.scene().entities) {
            if (entity.kind == kotor::EntityKind::Trigger && entity.trapFlag && lowerText(entity.tag) == wanted
                && dist2D(game.controlledPosition(), entity.position) <= range) {
                ++found;
                if (entity.trapDisarmed && !entity.trapSprung) ++disarmed;
            }
        }
        return verdict(found == 1 && disarmed == 1, concat("found=", found, " disarmed=", disarmed));
    }
    if ((what == "alive" || what == "dead") && args.size() >= 2) {
        const std::string wanted = lowerText(args[1]);
        const double range = option("range", -1.0);
        const int required = static_cast<int>(option("count", -1.0));
        int found = 0;
        int dead = 0;
        for (const kotor::Entity& entity : game.scene().entities) {
            if (entity.kind == kotor::EntityKind::Creature && lowerText(entity.tag) == wanted
                && (range < 0.0 || dist2D(game.controlledPosition(), entity.position) <= range)) {
                ++found;
                dead += entity.dead ? 1 : 0;
            }
        }
        const bool ok = found > 0 && (required < 0 || found == required)
            && (what == "dead" ? dead == found : dead < found);
        return verdict(ok, concat("found=", found, " dead=", dead));
    }
    if (what == "kind" && args.size() == 3) {
        const auto tag = lowerText(args[1]);
        const auto kind = lowerText(args[2]);
        std::size_t count = 0;
        for (const auto& entity : game.scene().entities) {
            if (lowerText(entity.tag) != tag) continue;
            if (kind != kindName(entity.kind)) {
                return verdict(false, concat("tag=", tag, " actual=", kindName(entity.kind)));
            }
            ++count;
        }
        return verdict(count != 0, concat("tag=", tag, " count=", count));
    }
    if (what == "near" && args.size() >= 3) {
        const std::size_t index = game.findEntity(args[1]);
        if (index == kNone) {
            return done(game, false, "reason=unknown-target tag=" + args[1]);
        }
        const float distance = dist2D(game.controlledPosition(), game.scene().entities[index].position);
        return verdict(static_cast<double>(distance) <= std::atof(args[2].c_str()), concat("distance=", fixed(static_cast<double>(distance))));
    }
    if (what == "item" && args.size() >= 4) {
        // How many of an item the party carries or wears (the stacks of the inventory with that resref).
        std::int64_t count = 0;
        for (const InventoryItem& item : game.inventory()) {
            if (lowerText(item.resref) == lowerText(args[1])) {
                count += std::max(item.stack, 1);
            }
        }
        return verdict(compare(static_cast<double>(count), args[2], std::atof(args[3].c_str())), concat("count=", count));
    }
    if (what == "credits") {
        return verdict(game.creditsActive(), concat("active=", game.creditsActive(), " ended=", game.gameEnded()));
    }
    if (what == "party" && args.size() >= 2) {
        bool found = false;
        for (const CompanionState& companion : game.companions()) {
            found = found || lowerText(companion.tag) == lowerText(args[1]);
        }
        return verdict(found, "");
    }
    return done(game, false, "reason=unknown expectation '" + what + "'");
}

// list ---------------------------------------------------------------------------------------------

// Route authoring: what is around the leader (tags, kinds, positions; resrefs, never text).
int WalkDriver::doList(GameSession& game)
{
    const auto kindsIt = opts_.find("kinds");
    const std::string kinds = kindsIt == opts_.end() ? std::string{} : "," + lowerText(kindsIt->second) + ",";
    const float range = static_cast<float>(option("range", 1.0e6));
    const kotor::Vec3 from = game.controlledPosition();
    int printed = 0;
    for (std::size_t i = 0; i < game.scene().entities.size() && printed < 400; ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        const float distance = dist2D(from, entity.position);
        if (distance > range || (!kinds.empty() && kinds.find("," + std::string(kindName(entity.kind)) + ",") == std::string::npos)) {
            continue;
        }
        ++printed;
        std::string extra;
        if (!entity.conversation.empty()) extra += " conv=" + entity.conversation;
        if (!entity.linkedModule.empty()) extra += " link=" + entity.linkedModule + "/" + entity.linkedTo;
        if (entity.kind == kotor::EntityKind::Door || entity.kind == kotor::EntityKind::Placeable) {
            extra += concat(" open=", entity.open ? 1 : 0, " locked=", entity.locked ? 1 : 0);
            if (!entity.keyName.empty()) extra += " key=" + entity.keyName;
        }
        if (entity.kind == kotor::EntityKind::Creature) {
            extra += concat(" hostile=", entity.hostile ? 1 : 0, " dead=", entity.dead ? 1 : 0, " hp=", entity.hitPoints);
        }
        logInfo(concat("WALK entity #", i, " obj=", game.objectForEntityIndex(i), " tag=", entity.tag, " kind=", kindName(entity.kind), " pos=", fixed(static_cast<double>(entity.position.x)), ",",
                       fixed(static_cast<double>(entity.position.y)), ",", fixed(static_cast<double>(entity.position.z)), " dist=", fixed(static_cast<double>(distance), 1), extra));
    }
    return done(game, true, concat("entities=", printed));
}

// partyselect --------------------------------------------------------------------------------------

int WalkDriver::pollPartySelect(GameSession& game)
{
    if (game.partySelection().active) {
        // `partyselect <NPC tag> ...`: the player ticks exactly these companions (the others are unticked) before Accept.
        const std::vector<std::string> wanted = positional();
        if (!wanted.empty()) {
            std::vector<int> npcs;
            for (const std::string& tag : wanted) {
                const int npc = GameSession::npcIdForTag(tag);
                if (npc < 0) {
                    return done(game, false, concat("reason=unknown-companion tag=", tag));
                }
                npcs.push_back(npc);
            }
            const std::vector<int> now = game.partySelection().chosen;
            for (const int npc : now) {
                if (std::find(npcs.begin(), npcs.end(), npc) == npcs.end()) {
                    game.partySelectionToggle(npc);
                }
            }
            for (const int npc : npcs) {
                const std::vector<int>& chosenNow = game.partySelection().chosen;
                if (std::find(chosenNow.begin(), chosenNow.end(), npc) == chosenNow.end() && !game.partySelectionToggle(npc)) {
                    return done(game, false, concat("reason=cannot-tick npc=", npc));
                }
            }
        }
        // The screen's own Accept: the exit script runs as it does for the player.
        const std::size_t chosen = game.partySelection().chosen.size();
        const bool ok = game.acceptPartySelection();
        return done(game, ok, concat("chosen=", chosen));
    }
    if (sim_ - stepStart_ > timeout_) {
        return done(game, false, "reason=timeout no-party-selection");
    }
    return 0;
}

// ---------------------------------------------------------------------------------------------- report

int WalkDriver::finish(GameSession* game, bool scriptFinished, const std::string& exitReason)
{
    std::vector<float> sorted = frameMs_;
    std::sort(sorted.begin(), sorted.end());
    double total = 0.0;
    for (const float value : sorted) {
        total += static_cast<double>(value);
    }
    const auto at = [&](double fraction) {
        return sorted.empty() ? 0.0f : sorted[std::min(sorted.size() - 1, static_cast<std::size_t>(fraction * static_cast<double>(sorted.size())))];
    };
    int stalls = 0;
    double stallMs = 0.0;
    for (const float value : sorted) {
        if (value > 250.0f) {
            ++stalls;
            stallMs += static_cast<double>(value);
        }
    }
    logInfo(concat("WALK frames count=", sorted.size(), " avg_ms=", fixed(sorted.empty() ? 0.0 : total / static_cast<double>(sorted.size())),
                   " p50_ms=", fixed(static_cast<double>(at(0.5))), " p99_ms=", fixed(static_cast<double>(at(0.99))),
                   " max_ms=", fixed(sorted.empty() ? 0.0 : static_cast<double>(sorted.back())),
                   " stalls_over_250ms=", stalls, " stall_total_ms=", fixed(stallMs, 0)));
    for (const auto& [module, ms] : loads_) {
        logInfo(concat("WALK load-time module=", module, " ms=", fixed(ms, 0)));
    }
    // .txi files are optional companions of a texture: the engine asks for every one and most do not exist, so
    // they are counted apart and not listed.
    std::vector<kotor::ResourceMiss> misses;
    std::uint64_t missTotal = 0;
    std::uint64_t txiDistinct = 0;
    for (const kotor::ResourceMiss& miss : kotor::resourceMisses()) {
        if (miss.kind == "txi") {
            ++txiDistinct;
            continue;
        }
        misses.push_back(miss);
        missTotal += miss.count;
    }
    logInfo(concat("WALK resource-misses distinct=", misses.size(), " total=", missTotal, " optional_txi_distinct=", txiDistinct));
    for (std::size_t i = 0; i < misses.size() && i < 60; ++i) {
        logInfo(concat("WALK miss kind=", misses[i].kind, " resref=", misses[i].resref, " count=", misses[i].count));
    }
    logInfo(concat("WALK script-failures total=", scriptFailTotal_, " distinct=", scriptFailKinds_.size()));
    for (const auto& [key, count] : scriptFailKinds_) {
        logInfo(concat("WALK script-fail-count key=\"", key, "\" count=", count, " first: ", scriptFailExample_[key]));
    }
    const bool pass = failed_ == 0 && scriptFinished && stepNo_ > 0;
    logInfo(concat("WALK summary steps=", stepNo_, " ok=", passed_, " fail=", failed_, " finished=", scriptFinished ? 1 : 0,
                   " exit=\"", exitReason, "\" sim_s=", fixed(sim_, 1), " last_module=", game != nullptr ? game->module() : std::string{"-"}));
    if (!scriptFinished && failed_ == 0) {
        logError(concat("WALK step ", stepNo_, " FAIL ", line_, " | reason=run-ended-before-step-finished exit=\"", exitReason, "\""));
    }
    if (pass) {
        logInfo("WALK RESULT PASS");
    } else {
        logError(concat("WALK RESULT FAIL first_failed=\"", failedLine_.empty() ? line_ : failedLine_, "\""));
    }
    return pass ? 0 : 40;
}

// ---------------------------------------------------------------------------------------------- start state

bool walkStartNewGame(GameSession& game, int classSlot)
{
    Chargen chargen(game.rules());
    chargen.selectSlot(classSlot); // 2: male Soldier, the default of the class screen
    chargen.applyRecommended(Chargen::Step::Abilities);
    chargen.applyRecommended(Chargen::Step::Skills);
    chargen.applyRecommended(Chargen::Step::Feats);
    chargen.setName("Player");
    const CharacterSheet sheet = chargen.build();
    game.applyCharacter(sheet);
    game.setPlayerAppearance(static_cast<std::uint32_t>(std::max(0, chargen.appearanceId())), chargen.name());
    game.setThirdPerson(true);
    game.startNewGame("end_m01aa");
    logInfo(concat("WALK start new-game class=", chargen.classId(), " name=", chargen.name()));
    return true;
}

bool walkStartAtWaypoint(GameSession& game, const std::string& tag)
{
    const std::string wanted = lowerText(tag);
    for (const kotor::Entity& entity : game.scene().entities) {
        if (entity.kind == kotor::EntityKind::Waypoint && lowerText(entity.tag) == wanted) {
            const bool ok = game.walkPlaceLeader(entity.position, entity.bearing);
            logInfo(concat("WALK start waypoint=", tag, " ok=", ok ? 1 : 0, " pos=", fixed(static_cast<double>(entity.position.x)), ",", fixed(static_cast<double>(entity.position.y)),
                           ",", fixed(static_cast<double>(entity.position.z))));
            return ok;
        }
    }
    logError(concat("WALK start waypoint=", tag, " not found in ", game.module()));
    return false;
}

bool walkApplySeedFile(GameSession& game, const std::string& path)
{
    std::ifstream in(path);
    if (!in) {
        logError(concat("WALK seed cannot read ", path));
        return false;
    }
    bool ok = true;
    int lineNo = 0;
    for (std::string line; std::getline(in, line);) {
        ++lineNo;
        if (const std::size_t hash = line.find('#'); hash != std::string::npos) {
            line.erase(hash);
        }
        for (char& ch : line) {
            if (ch == '=') {
                ch = ' ';
            }
        }
        const std::vector<std::string> words = splitWords(line);
        if (words.empty()) {
            continue;
        }
        if (words[0] == "global" && words.size() >= 3) {
            game.scriptWorld().setGlobal(words[1], script::Value::makeInt(std::atoll(words[2].c_str())));
        } else if (words[0] == "journal" && words.size() >= 3) {
            ok = game.addJournalEntry(words[1], std::atoi(words[2].c_str())) && ok;
        } else if (words[0] == "party" && words.size() >= 2) {
            std::istringstream names(words[1]);
            for (std::string name; std::getline(names, name, ',');) {
                ok = game.addPartyMember(name) && ok;
            }
        } else if (words[0] == "gold" && words.size() >= 2) {
            game.setGoldForTest(std::atoi(words[1].c_str()));
        } else if (words[0] == "xp" && words.size() >= 2) {
            game.giveXp(std::atoi(words[1].c_str()));
        } else {
            logError(concat("WALK seed ", path, ":", lineNo, ": cannot read '", line, "'"));
            ok = false;
        }
    }
    logInfo(concat("WALK start seed=", path, " ok=", ok ? 1 : 0));
    return ok;
}

} // namespace ke
