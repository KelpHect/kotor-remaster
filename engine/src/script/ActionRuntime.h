#pragma once

#include "script/ActionTable.h"
#include "script/Vm.h"
#include "script/World.h"

#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <vector>

namespace ke::script {

// Optional bridge from script actions to live engine state. Returning a value
// means the host handled the action (including its return cells); returning
// nullopt lets the deterministic runtime handle or mediate it.
class ActionHost {
public:
    virtual ~ActionHost() = default;
    virtual std::optional<std::vector<Value>> action(
        std::uint16_t actionId, const std::vector<std::vector<Value>>& args, World& world, Vm& vm)
    {
        (void)actionId;
        (void)args;
        (void)world;
        (void)vm;
        return std::nullopt;
    }
    virtual std::string moduleName() const { return "end_m01aa"; }
};

struct RuntimeSummary {
    std::uint64_t calls = 0;
    std::size_t uniqueActions = 0;
    std::vector<std::string> specific;
    std::vector<std::string> generic;
    std::vector<std::string> defaulted;
    std::size_t timers = 0;
    std::size_t queuedActions = 0;
    std::map<std::string, double> world;
};

// Stateful action runtime for the 772 NWScript actions. The 344 ids used by
// the shipped corpus have functional handlers; every other id resolves to a
// typed default or a mediated effect. No original executable is involved.
// True when the environment variable KOTOR_AITRACE is set: the party AI traces (AICALL, PARTYAI, AIMASTER) print.
bool aiTraceEnabled();

class ActionRuntime : public ActionSink {
public:
    using Args = std::vector<std::vector<Value>>;

    explicit ActionRuntime(World* world = nullptr, ActionHost* host = nullptr);
    ~ActionRuntime() override;
    ActionRuntime(const ActionRuntime&) = delete;
    ActionRuntime& operator=(const ActionRuntime&) = delete;
    ActionRuntime(ActionRuntime&&) = delete;
    ActionRuntime& operator=(ActionRuntime&&) = delete;

    std::vector<Value> call(std::uint16_t actionId, const Args& args, Vm& vm) override;
    std::vector<Value> callInner(std::uint16_t actionId, const Args& args, Vm& vm);

    World& world() { return *world_; }
    const World& world() const { return *world_; }
    void setHost(ActionHost* host) { host_ = host; }
    void setKotOR2(bool enabled) { kotOR2_ = enabled; }
    const ActionSpec& specForAction(std::uint16_t id) const override;
    ActionHost* host() const { return host_; }
    void setTraceEvents(bool enabled) { traceEvents_ = enabled; }
    const std::vector<WorldEvent>& traceHistory() const { return traceHistory_; }
    void markLastTracePhase(const std::string& phase) {
        if (!traceHistory_.empty()) {
            traceHistory_.back().kind = phase;
        }
    }
    const std::set<std::uint16_t>& observedActions() const { return observedActions_; }
    void clearTrace() {
        traceHistory_.clear();
        observedActions_.clear();
    }

    RuntimeSummary summary() const;
    std::uint64_t timerCount() const { return timersScheduled_; }
    std::uint64_t actionQueueCount() const { return actionsQueued_; }

    // Used by the engine's script bridge for event arguments.
    void setContextObject(const std::string& name, std::uint32_t id) { context_[name] = id; }
    std::uint32_t contextObject(const std::string& name) const;
    void setContext(const std::map<std::string, std::uint32_t>& context) { context_ = context; }
    void setContext(std::map<std::string, std::uint32_t>&& context) { context_ = std::move(context); }
    // Installs a new context and hands back the one it replaces.
    std::map<std::string, std::uint32_t> swapContext(std::map<std::string, std::uint32_t> context)
    {
        context_.swap(context);
        return context;
    }
    const std::map<std::string, std::uint32_t>& contextSnapshot() const { return context_; }
    // Live engine scripts resolve object id 0 to OBJECT_SELF. The pinned VM
    // corpus keeps the original oracle behaviour unless this is enabled.
    void setSelfAware(bool enabled) { selfAware_ = enabled; }
    bool selfAware() const { return selfAware_; }
    void setContinuations(bool enabled) { continuations_ = enabled; }
    bool continuations() const { return continuations_; }
    std::int64_t registerFunctor(Functor functor) override;
    bool engineEquals(const Value& a, const Value& b) override
    {
        return engineEquals_ ? engineEquals_(a, b) : a.integer == b.integer;
    }
    void setEngineEquals(std::function<bool(const Value&, const Value&)> compare) { engineEquals_ = std::move(compare); }
    // The shipped catalogue of globals. Empty (the corpus runs): any name, at full width.
    void setGlobalCatalog(std::map<std::string, GlobalKind, NoCaseLess> catalog) { globalCatalog_ = std::move(catalog); }
    // Whether a global of this name and kind exists in the catalogue (00529030 and the
    // kind checks in 00529240, 00529680); anything else reads as empty and drops writes.
    bool globalDeclared(const std::string& name, GlobalKind kind) const;
    // A gate's own read-out global: not in the shipped catalog, full width, never shipped data.
    void declareGlobalForTest(const std::string& name) { testGlobals_[name] = GlobalKind::Number; }
    // What this runtime does for an action when the host declines it, for
    // --action-coverage. Runs the handler with no arguments: use a scratch instance.
    std::string fallbackKind(std::uint16_t actionId, Vm& vm);

private:
    std::function<bool(const Value&, const Value&)> engineEquals_;
    std::map<std::string, GlobalKind, NoCaseLess> globalCatalog_;
    std::map<std::string, GlobalKind, NoCaseLess> testGlobals_;
    Value cell(const Args& args, std::size_t index, ParamKind kind = ParamKind::Int) const;
    std::int64_t argInt(const Args& args, std::size_t index) const;
    double argFloat(const Args& args, std::size_t index) const;
    std::string argString(const Args& args, std::size_t index) const;
    std::uint32_t argObject(const Args& args, std::size_t index) const;
    std::vector<Value> argVector(const Args& args, std::size_t index) const;
    std::vector<Value> ret(std::uint16_t actionId) const;
    std::string localKey(const Args& args, std::size_t index) const;

    std::optional<std::vector<Value>> specific(const std::string& name, const Args& args, Vm& vm,
                                               std::uint16_t actionId);
    std::vector<Value> generic(const std::string& name, const Args& args, Vm& vm,
                               std::uint16_t actionId);
    std::vector<Value> swmg(const std::string& name, const Args& args, std::uint16_t actionId);
    std::map<std::string, Value> swmgStore_; // Cells of the host-less SWMG path.
    std::optional<std::vector<Value>> behaviors(const std::string& name, const Args& args,
                                                std::uint16_t actionId);
    std::vector<Value> behaviorField(const std::string& name, const Args& args,
                                     std::uint16_t actionId);
    std::optional<std::vector<Value>> behaviorFaction(const std::string& name, const Args& args);
    std::optional<std::vector<Value>> behaviorSpecial(const std::string& name, const Args& args,
                                                      std::uint16_t actionId);
    std::uint32_t firstObjectArg(const Args& args, std::uint16_t actionId) const;
    std::vector<Value> fieldValue(ValueType type, std::int64_t integer, double real,
                                  const std::string& text) const;

    // Specific handlers (ported one-for-one from the verified Python model).
    std::vector<Value> hGetTag(const Args&);
    std::vector<Value> hGetObjectByTag(const Args&);
    std::vector<Value> hGetWaypointByTag(const Args&);
    std::vector<Value> hGetArea(const Args&);
    std::vector<Value> hGetFirstPC(const Args&);
    std::vector<Value> hGetPartyMemberByIndex(const Args&);
    std::vector<Value> hGetIsObjectValid(const Args&);
    std::vector<Value> hGetNextObjectInArea(const Args&);
    std::vector<Value> hGetNextItemInInventory(const Args&);
    std::vector<Value> hGetItemInSlot(const Args&);
    std::vector<Value> hGetBaseItemType(const Args&);
    std::vector<Value> hGetGold(const Args&);
    std::vector<Value> hGetGlobalNumber(const Args&);
    std::vector<Value> hSetGlobalNumber(const Args&);
    std::vector<Value> hGetGlobalBoolean(const Args&);
    std::vector<Value> hSetGlobalBoolean(const Args&);
    std::vector<Value> hGetGlobalString(const Args&);
    std::vector<Value> hSetGlobalString(const Args&);
    std::vector<Value> hGetGlobalLocation(const Args&);
    std::vector<Value> hSetGlobalLocation(const Args&);
    std::vector<Value> hGetLocalNumber(const Args&);
    std::vector<Value> hSetLocalNumber(const Args&);
    std::vector<Value> hGetLocalBoolean(const Args&);
    std::vector<Value> hSetLocalBoolean(const Args&);
    std::vector<Value> hGetLocalString(const Args&);
    std::vector<Value> hSetLocalString(const Args&);
    std::vector<Value> hRandom(const Args&);
    std::vector<Value> hAbs(const Args&);
    std::vector<Value> hVectorNormalize(const Args&);
    std::vector<Value> hFabs(const Args&);
    std::vector<Value> hCos(const Args&);
    std::vector<Value> hSin(const Args&);
    std::vector<Value> hTan(const Args&);
    std::vector<Value> hAcos(const Args&);
    std::vector<Value> hAsin(const Args&);
    std::vector<Value> hAtan(const Args&);
    std::vector<Value> hLog(const Args&);
    std::vector<Value> hPow(const Args&);
    std::vector<Value> hSqrt(const Args&);
    std::vector<Value> hVectorMagnitude(const Args&);
    std::vector<Value> hTurnsToSeconds(const Args&);
    std::vector<Value> hAngleToVector(const Args&);
    std::vector<Value> hVectorToAngle(const Args&);
    std::vector<Value> hFeetToMeters(const Args&);
    std::vector<Value> hYardsToMeters(const Args&);
    std::vector<Value> hInsertString(const Args&);
    std::vector<Value> hStringToFloat(const Args&);
    std::vector<Value> hIntToHexString(const Args&);
    std::vector<Value> hTestStringAgainstPattern(const Args&);
    std::vector<Value> hRandomName(const Args&);
    std::vector<Value> hWriteTimestampedLogEntry(const Args&);
    std::vector<Value> hEffect(std::int64_t tag);
    std::vector<Value> hTalent(std::int64_t type, const Args& args);
    std::vector<Value> hDeleteJournalWorldAllEntries();
    std::vector<Value> hDeleteJournalWorldEntry(const Args&);
    std::vector<Value> hQueue(std::int64_t actionId, const Args& args);
    std::vector<Value> hCutsceneMove(const Args&);
    std::vector<Value> hTouchAttack(const Args&);
    std::vector<Value> hGetStringLength(const Args&);
    std::vector<Value> hGetStringLeft(const Args&);
    std::vector<Value> hGetStringRight(const Args&);
    std::vector<Value> hGetSubString(const Args&);
    std::vector<Value> hFindSubString(const Args&);
    std::vector<Value> hStringToInt(const Args&);
    std::vector<Value> hFloatToInt(const Args&);
    std::vector<Value> hIntToFloat(const Args&);
    std::vector<Value> hIntToString(const Args&);
    std::vector<Value> hFloatToString(const Args&);
    std::vector<Value> hVector(const Args&);
    std::vector<Value> hGetPosition(const Args&);
    std::vector<Value> hGetDistanceToObject(const Args&);
    std::vector<Value> hGetTime();
    std::vector<Value> hActionWait(const Args&, Vm&);
    std::vector<Value> hDelayCommand(const Args&);
    std::vector<Value> hAssignCommand(const Args&);
    std::vector<Value> hSetListenPattern(const Args&);

    World* ownedWorld_ = nullptr;
    World* world_ = nullptr;
    ActionHost* host_ = nullptr;
    bool traceEvents_ = false;
    std::vector<WorldEvent> traceHistory_;
    std::set<std::uint16_t> observedActions_;
    std::map<std::uint16_t, std::uint32_t> calls_;
    std::set<std::string> specific_;
    std::set<std::string> generic_;
    std::set<std::string> default_;
    std::uint64_t timersScheduled_ = 0;
    std::uint64_t actionsQueued_ = 0;
    std::map<std::string, std::uint32_t> context_;
    bool selfAware_ = false;
    bool kotOR2_ = false;
    bool continuations_ = false;
};

} // namespace ke::script
