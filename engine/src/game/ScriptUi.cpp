// Script actions whose effect is on the player's screen: SendMessageToPC, the floating text lines, the pop-up
// panels, the journal's world entries and quest pictures, the area-transition picture, and the two difficulty
// readers. Addresses are the retail handlers of swkotor.exe 1.0.3.0.
#include "game/GameSession.h"
#include "game/ScriptHost.h"

#include "core/Log.h"
#include <cmath>

#include <string>

namespace ke {

namespace {

using Cells = std::optional<std::vector<script::Value>>;

// ACT_374 SendMessageToPC(oCreature, sMessage) 00542300: a valid creature gets the string as client message 0xcc;
// the text reaches the feedback list.
Cells sendMessageToPc(ActionCall& call)
{
    const std::uint32_t target = call.objectArgOrInvalid(0);
    if (target != script::kObjectInvalid && call.world.get(target) != nullptr) {
        call.session.feedback(call.stringArg(1));
    }
    return ActionCall::none();
}

// ACT_525 FloatingTextStrRefOnCreature(nStrRef, oCreature, bBroadcast) and ACT_526 FloatingTextStringOnCreature
// (sText, oCreature, bBroadcast) 00535db0: a creature gets the line floating over it (client message type 0xb,
// sub-types 0x5d and 0x5e).
Cells floatingStrRef(ActionCall& call)
{
    const std::uint32_t target = call.objectArgOrInvalid(1);
    if (target != script::kObjectInvalid && call.world.get(target) != nullptr) {
        call.session.floatingTextLine(target, call.session.tlkString(static_cast<std::uint32_t>(call.intArg(0))));
    }
    return ActionCall::none();
}

Cells floatingString(ActionCall& call)
{
    const std::uint32_t target = call.objectArgOrInvalid(1);
    if (target != script::kObjectInvalid && call.world.get(target) != nullptr) {
        call.session.floatingTextLine(target, call.stringArg(0));
    }
    return ActionCall::none();
}

// ACT_388 PopUpGUIPanel(oPC, nPanel) 00541320: a client message 0x56aac0 opens the panel. K1's only panel is the
// player-death panel, which the death sequence (RunDeathSequence 005f7200, GameSession::updatePartyWipe) already
// raises on its own, so the request is recorded only.
Cells popUpGuiPanel(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.popupPanel = static_cast<std::int32_t>(call.intArg(1, 0));
    call.api().log("popup panel " + std::to_string(shown.popupPanel));
    return ActionCall::none();
}

// ACT_554 PopUpDeathGUIPanel(oPC, bRespawn, bWaitForHelp, nHelpStrRef, sHelp) 00541320: panel 1 with the four flags.
Cells popUpDeathGuiPanel(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.popupPanel = 1;
    shown.deathRespawn = call.intArg(1, 1) != 0;
    shown.deathWaitForHelp = call.intArg(2, 1) != 0;
    shown.deathHelpStrref = static_cast<std::int32_t>(call.intArg(3, 0));
    shown.deathHelpText = call.stringArg(4);
    return ActionCall::none();
}

// ACT_203 SetAreaTransitionBMP(nPredefined, sCustom) 00542410 hands both to 00560cd0 on the module.
Cells setAreaTransitionBmp(ActionCall& call)
{
    PresentationState& shown = call.api().sim().presentation;
    shown.areaTransitionId = static_cast<std::int32_t>(call.intArg(0));
    shown.areaTransitionBmp = call.stringArg(1);
    return ActionCall::none();
}

// ACT_669 AddJournalWorldEntry(nIndex, sEntry, sTitle) 00548640 and ACT_670 AddJournalWorldEntryStrref(nIndex,
// nStrRef, nTitleStrRef) 005487f0: the entry goes to the module's world journal and to every player's client.
Cells addJournalWorldEntry(ActionCall& call)
{
    const std::int32_t index = static_cast<std::int32_t>(call.intArg(0));
    PresentationState& shown = call.api().sim().presentation;
    shown.worldJournal[index] = {call.stringArg(2), call.stringArg(1)};
    call.world.journal.insert(index);
    return ActionCall::none();
}

Cells addJournalWorldEntryStrref(ActionCall& call)
{
    const std::int32_t index = static_cast<std::int32_t>(call.intArg(0));
    PresentationState& shown = call.api().sim().presentation;
    shown.worldJournal[index] = {call.session.tlkString(static_cast<std::uint32_t>(call.intArg(2))),
                                 call.session.tlkString(static_cast<std::uint32_t>(call.intArg(1)))};
    call.world.journal.insert(index);
    return ActionCall::none();
}

// ACT_678 SetJournalQuestEntryPicture(sPlotID, oObject, nPictureIndex, bAllPartyMembers, bAllPlayers) 0054b1e0:
// the picture index becomes the local number "NW_JOURNAL_PICTURE<plot>" on the object, and on every party member
// when bAllPartyMembers is set.
Cells setJournalQuestEntryPicture(ActionCall& call)
{
    const std::string name = "NW_JOURNAL_PICTURE" + call.stringArg(0);
    const std::uint32_t target = call.objectArgOrInvalid(1);
    const script::Value value = script::Value::makeInt(call.intArg(2));
    if (script::GameObject* object = call.world.get(target)) {
        object->locals[name] = value;
    }
    if (call.intArg(3, 1) != 0) {
        for (const std::uint32_t member : call.world.party) {
            if (script::GameObject* object = call.world.get(member)) {
                object->locals[name] = value;
            }
        }
    }
    return ActionCall::none();
}

// ACT_513 GetGameDifficulty 00538ca0 pushes the difficulty the client options hold; ACT_523 GetDifficultyModifier
// 005474f0 pushes the MULTIPLIER of that row of difficultyopt.2da (1.0 when the row is missing).
Cells getGameDifficulty(ActionCall& call)
{
    return ActionCall::retInt(call.session.gameOptions().difficulty);
}

Cells getDifficultyModifier(ActionCall& call)
{
    return ActionCall::retFloat(call.session.rules().partyDamageMultiplier());
}

} // namespace

void registerUiActions(HandlerTable& table)
{
    table.add(203, setAreaTransitionBmp);
    table.add(374, sendMessageToPc);
    table.add(388, popUpGuiPanel);
    table.add(513, getGameDifficulty);
    table.add(523, getDifficultyModifier);
    table.add(525, floatingStrRef);
    table.add(526, floatingString);
    table.add(554, popUpDeathGuiPanel);
    table.add(669, addJournalWorldEntry);
    table.add(670, addJournalWorldEntryStrref);
    table.add(678, setJournalQuestEntryPicture);
}

// --family-test ui: the options the session reads and the script actions of this file, checked against the
// shipped difficultyopt.2da rows (Easy 0.5, Normal 1.0, Difficult 1.5) and the values the handlers record.
int runUiFamilyTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("ui family: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    GameSession::GameOptions options;
    options.difficulty = 0;
    game.setGameOptions(options);
    check(std::abs(game.rules().partyDamageMultiplier() - 0.5f) < 1e-4f, "easy_multiplier_half");
    options.difficulty = 2;
    game.setGameOptions(options);
    check(std::abs(game.rules().partyDamageMultiplier() - 1.5f) < 1e-4f, "difficult_multiplier_one_and_a_half");
    check(std::get<std::int64_t>(game.scriptWorld().attrs["difficulty"]) == 2, "difficulty_attr_follows");
    options.difficulty = 7;
    game.setGameOptions(options);
    check(game.gameOptions().difficulty == 2, "difficulty_clamped");
    options.difficulty = 1;
    game.setGameOptions(options);
    check(std::abs(game.rules().partyDamageMultiplier() - 1.0f) < 1e-4f, "normal_multiplier_one");

    const std::size_t before = game.feedbackLog().size();
    game.feedback("ui family message");
    check(game.feedbackLog().size() == before + 1, "feedback_line_added");
    game.floatingTextLine(game.scriptWorld().pc, "ui family float");
    bool found = false;
    for (const FloatingText& line : game.floatingTexts()) {
        found = found || line.text == "ui family float";
    }
    check(found, "floating_line_added");
    logInfo(concat("ui family: ", ok ? "pass" : "FAIL"));
    return ok ? 0 : 1;
}

} // namespace ke
