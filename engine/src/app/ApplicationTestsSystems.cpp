#include "kotor/CaseFs.h"
#include "app/ApplicationInternal.h"

namespace ke {
namespace app_detail {

int runMinigameTest(GameSession& game, const std::string& scriptPath)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("minigame test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };

    // Pazaak (Minigames.h): the retail model. Each check names the routine it follows and fails on the
    // engine's earlier rules (a nine-card win, the opponent opening a set, its own AI, a wager from 1).
    const auto mainCard = [](int value) { return PazaakCard{17 + value, 0}; }; // kinds 18..27 are 1..10
    const auto autoplay = [](PazaakGame& match) {
        std::string transcript;
        for (int step = 0; step < 40000 && match.phase() != PazaakGame::Phase::MatchOver; ++step) {
            if (match.sequenceState() == 10) {
                match.acknowledgeSet();
            } else if (match.awaitingPlayer()) {
                if (match.playerTotal() < 17) {
                    match.playerEndTurn();
                } else {
                    match.playerStand();
                }
            }
            match.tick(0.1f);
            transcript += std::to_string(match.sequenceState()) + "|" + std::to_string(match.playerTotal()) + "|"
                + std::to_string(match.opponentTotal()) + "|" + std::to_string(match.playerSets()) + "|"
                + std::to_string(match.opponentSets()) + "|" + std::to_string(match.deckRemaining()) + ";";
        }
        return transcript;
    };
    const auto playPazaak = [&](std::uint32_t seed) {
        PazaakGame match;
        match.reset(seed);
        const std::string transcript = autoplay(match);
        return std::make_tuple(transcript, match.phase(), match.playerSets(), match.opponentSets());
    };
    const auto pazaakA = playPazaak(0x13572468u);
    const auto pazaakB = playPazaak(0x13572468u);
    const auto pazaakC = playPazaak(0x24681357u);
    check(std::get<0>(pazaakA) == std::get<0>(pazaakB), "pazaak_deterministic");
    check(std::get<0>(pazaakA) != std::get<0>(pazaakC), "pazaak_seed_varies");
    check(std::get<1>(pazaakA) == PazaakGame::Phase::MatchOver, "pazaak_match_over");
    // HandleEndDialog 0067e9a0: three sets end the match.
    check(std::get<2>(pazaakA) == 3 || std::get<3>(pazaakA) == 3, "pazaak_three_sets");

    // ChooseSidedeck 006e4580: four of the ten side cards each; the main deck is 40 (ShuffleDeck 006e4730).
    PazaakGame pazaak;
    const std::vector<PazaakCard> opponentTen{{0, 0}, {1, 0}, {2, 0}, {3, 0}, {6, 0},
                                              {7, 0}, {8, 0}, {12, 0}, {13, 0}, {14, 0}};
    pazaak.reset(7u, PazaakGame::defaultSide(), opponentTen);
    bool dealtFromTen = pazaak.opponent().handCount() == 4;
    for (const PazaakCard& card : pazaak.opponent().hand) {
        dealtFromTen = dealtFromTen
            && std::any_of(opponentTen.begin(), opponentTen.end(), [&](const PazaakCard& c) { return c.kind == card.kind; });
    }
    check(dealtFromTen && pazaak.player().handCount() == 4, "pazaak_four_of_ten_dealt");
    // DoGameSequence 00680030 states 0..2: the player draws first, after the 0.4 s start-turn wait.
    pazaak.tick(0.0f);
    check(pazaak.turnMark() == 1 && pazaak.player().tableCount() == 0 && pazaak.timer() > 0.39f,
          "pazaak_start_turn_waits");
    pazaak.tick(0.5f);
    pazaak.tick(0.0f);
    check(pazaak.player().tableCount() == 1 && pazaak.opponent().tableCount() == 0 && pazaak.deckRemaining() == 39
              && pazaak.awaitingPlayer(),
          "pazaak_player_draws_first");
    check(!pazaak.playerPlayHand(9), "pazaak_hand_bounds");
    const int beforePlay = pazaak.playerTotal();
    const int handValue = pazaak.player().hand[0].value();
    check(pazaak.playerPlayHand(0) && pazaak.playerTotal() == beforePlay + handValue
              && pazaak.player().handCount() == 3 && !pazaak.player().hand[0].present() && pazaak.handCardPlayed(),
          "pazaak_hand_card_plays");
    check(!pazaak.playerPlayHand(1), "pazaak_one_hand_card_per_turn"); // HandlePlayHandCard 0067ede0: state 3 only
    check(pazaak.playerEndTurn() && !pazaak.awaitingPlayer(), "pazaak_turn_order");
    check(!pazaak.playerEndTurn(), "pazaak_end_turn_wrong_phase");

    // SetCard 0067cd30 / GetTotal 006e4360: a +/- card flips to its minus side; a plain card does not.
    PazaakGame flipper;
    flipper.reset(11u, {{14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}, {14, 0}},
                  opponentTen);
    check(flipper.player().hand[0].flip() && flipper.player().hand[0].value() == 3 && flipper.playerFlipHand(0)
              && flipper.player().hand[0].value() == -3,
          "pazaak_flip_card_flips");
    PazaakGame plain;
    plain.reset(11u, {{0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}, {0, 0}}, opponentTen);
    check(!plain.playerFlipHand(0) && plain.player().hand[0].value() == 1, "pazaak_plain_card_does_not_flip");

    // AddGameCard 006e45f0: exactly 20 stands the side at once.
    {
        PazaakGame twenty;
        twenty.reset(3u);
        PazaakGame::Side me;
        me.table[0] = mainCard(10);
        me.table[1] = mainCard(5);
        me.hand[0] = {4, 0}; // +5
        PazaakGame::Side them;
        them.table[0] = mainCard(4);
        twenty.setForTest(me, them, 3);
        check(twenty.playerPlayHand(0) && twenty.playerTotal() == 20 && twenty.player().standing
                  && !twenty.awaitingPlayer(),
              "pazaak_twenty_stands");
    }
    // AddGameCard 006e45f0 + DetermineWinner 006e48a0: the ninth card stands the side; it wins nothing by
    // itself and the opponent still plays its turn.
    {
        PazaakGame nine;
        nine.reset(5u);
        PazaakGame::Side me;
        for (std::size_t i = 0; i < 8; ++i) {
            me.table[i] = mainCard(1);
        }
        me.hand[0] = {0, 0}; // +1
        PazaakGame::Side them;
        them.table[0] = mainCard(2);
        nine.setForTest(me, them, 3);
        check(nine.playerPlayHand(0), "pazaak_nine_played");
        nine.tick(0.5f);
        nine.tick(0.0f);
        check(nine.player().standing && nine.player().tableCount() == 9 && nine.playerSets() == 0
                  && nine.phase() == PazaakGame::Phase::OpponentTurn && nine.sequenceState() == 7,
              "pazaak_nine_cards_do_not_win");
    }
    // DoGameSequence state 3 / DetermineWinner: a draw over 20 is not a loss until the turn ends; a hand
    // card can bring it back.
    {
        PazaakGame bust;
        bust.reset(9u);
        PazaakGame::Side me;
        me.table[0] = mainCard(10);
        me.table[1] = mainCard(10);
        me.table[2] = mainCard(5);
        me.hand[0] = {11, 0}; // -6
        PazaakGame::Side them;
        them.table[0] = mainCard(3);
        bust.setForTest(me, them, 3);
        bust.tick(0.0f);
        check(bust.awaitingPlayer() && bust.opponentSets() == 0, "pazaak_bust_waits_for_the_player");
        check(bust.playerPlayHand(0) && bust.playerTotal() == 19 && bust.playerEndTurn(), "pazaak_bust_recovered");
        bust.tick(0.5f);
        bust.tick(0.0f);
        check(bust.opponentSets() == 0 && !bust.player().standing && bust.phase() == PazaakGame::Phase::OpponentTurn,
              "pazaak_bust_recovered_plays_on");
    }
    // PlayAITurn 006e4c60 / FindPotentialSidecardTotal 006e4910: at 16 with +2 and -5 the opponent keeps
    // the +2 (18 needs the lowest reach over 13) and ends its turn; at 16 with only +1 it stands.
    {
        PazaakGame ai;
        ai.reset(13u);
        PazaakGame::Side me;
        me.table[0] = mainCard(10);
        PazaakGame::Side them;
        them.table[0] = mainCard(10);
        them.table[1] = mainCard(6);
        them.hand[0] = {1, 0};  // +2
        them.hand[1] = {10, 0}; // -5
        ai.setForTest(me, them, 7);
        check(ai.playAITurn(1) == 4 && ai.opponent().handCount() == 2 && ai.opponentTotal() == 16
                  && !ai.opponent().standing,
              "pazaak_ai_keeps_its_card");
        them.hand = {};
        them.hand[0] = {0, 0}; // +1
        ai.setForTest(me, them, 7);
        check(ai.playAITurn(1) == 3 && ai.opponent().standing && ai.opponent().handCount() == 1, "pazaak_ai_stands_at_16");
        // The player stood on 19: the opponent at 17 does not stand short of it.
        me.table[1] = mainCard(9);
        me.standing = true;
        them.table[1] = mainCard(7);
        them.hand = {};
        ai.setForTest(me, them, 7);
        check(ai.playAITurn(1) == 4 && !ai.opponent().standing, "pazaak_ai_chases_a_standing_player");
        // A +/- card that reaches 20 is played on the side that does.
        them.table[1] = mainCard(7);
        them.hand = {};
        them.hand[2] = {14, 0}; // +/-3
        me.standing = false;
        ai.setForTest(me, them, 7);
        check(ai.playAITurn(1) == 2 && ai.opponentTotal() == 20 && ai.opponent().standing, "pazaak_ai_plays_to_twenty");
    }
    // DoGameSequence state 11 (StartNewGame 0067e770): after any set the player opens the next.
    {
        PazaakGame sets;
        sets.reset(0x51u);
        bool playerOpened = true;
        int setsSeen = 0;
        for (int step = 0; step < 40000 && sets.phase() != PazaakGame::Phase::MatchOver; ++step) {
            if (sets.sequenceState() == 10) {
                sets.acknowledgeSet();
                for (int wait = 0; wait < 100 && sets.phase() != PazaakGame::Phase::MatchOver
                                   && sets.sequenceState() != 3;
                     ++wait) {
                    sets.tick(0.1f);
                }
                if (sets.phase() != PazaakGame::Phase::MatchOver) {
                    ++setsSeen;
                    playerOpened = playerOpened && sets.player().tableCount() == 1 && sets.opponent().tableCount() == 0;
                }
                continue;
            }
            if (sets.awaitingPlayer()) {
                // Stand early so the opponent often takes sets.
                if (sets.playerTotal() < 14) {
                    sets.playerEndTurn();
                } else {
                    sets.playerStand();
                }
            }
            sets.tick(0.1f);
        }
        check(setsSeen >= 2 && playerOpened, "pazaak_player_opens_every_set");
    }
    // W178: PlayPazaak's bShowTutorial. CSWGuiTutorial ShowHelp 0067dfc0, ShowMultipleHelp 0067e0b0,
    // HandleInputEvent 0067d260, HandleTutorialClose 0067ea10, DoGameSequence 00680030, StartNewGame
    // 0067e770, HandleContinue 0067ec20, HandleStand 0067ed00, HandlePlayHandCard 0067ede0, HandleEndDialog
    // 0067e9a0.
    {
        PazaakGame quiet;
        quiet.reset(0x77u);
        check(!quiet.helpOpen() && !quiet.help().enabled(), "pazaak_no_help_without_the_tutorial");
        PazaakGame tut;
        tut.reset(0x77u, PazaakGame::defaultSide(), PazaakGame::defaultSide(), true);
        const PazaakHelp& help = tut.help();
        check(help.open() && help.message() == 0x96e7 && help.pageCount() == 2 && !help.twoButtons()
                  && help.okText() == PazaakHelp::kContinue && help.cancelText() == PazaakHelp::kBack,
              "pazaak_tutorial_rules_pages_at_start");
        tut.tick(0.1f);
        check(tut.sequenceState() == 0, "pazaak_tutorial_table_waits_for_help");
        tut.helpForward();
        check(help.open() && help.message() == 0x96e8 && help.twoButtons(), "pazaak_tutorial_continue_pages_on");
        tut.helpBack();
        check(help.open() && help.message() == 0x96e7 && !help.twoButtons(), "pazaak_tutorial_back_pages_back");
        tut.helpForward();
        tut.helpForward();
        check(!help.open(), "pazaak_tutorial_last_page_closes");
        for (int i = 0; i < 20 && !help.open(); ++i) {
            tut.tick(0.1f);
        }
        check(help.open() && help.message() == 0x96e9 && help.anchor() == PazaakHelp::Anchor::RightOfPlayerCard
                  && tut.player().tableCount() == 1,
              "pazaak_tutorial_first_draw_help");
        tut.helpForward();
        check(help.open() && help.message() == 0x96ea && help.pageCount() == 5
                  && help.anchor() == PazaakHelp::Anchor::AbovePlayerHand,
              "pazaak_tutorial_hand_pages_follow");
        for (int i = 0; i < 5; ++i) {
            tut.helpForward();
        }
        check(help.open() && help.message() == 0x96ed && help.pageCount() == 3
                  && help.anchor() == PazaakHelp::Anchor::AboveEndTurn,
              "pazaak_tutorial_turn_pages_follow");
        for (int i = 0; i < 3; ++i) {
            tut.helpForward();
        }
        check(!help.open() && tut.awaitingPlayer(), "pazaak_tutorial_player_turn_after_help");
        // End Turn at 16 or more asks first; Cancel leaves the turn alone, OK ends it.
        PazaakGame::Side me = tut.player();
        PazaakGame::Side them = tut.opponent();
        me.table = {};
        me.table[0] = {18 + 9, 0}; // 10
        me.table[1] = {18 + 6, 0}; // 7
        tut.setForTest(me, them, 3);
        tut.playerEndTurn();
        check(help.open() && help.message() == 0x96f1 && help.twoButtons() && help.okText() == 0x7e4c,
              "pazaak_tutorial_end_turn_asks_at_16");
        tut.helpBack();
        check(!help.open() && tut.sequenceState() == 3, "pazaak_tutorial_end_turn_cancelled");
        tut.playerEndTurn();
        tut.helpForward();
        check(tut.sequenceState() == 5, "pazaak_tutorial_end_turn_confirmed");
        // Stand at 13 or under asks; OK stands.
        me.table = {};
        me.table[0] = {18 + 4, 0}; // 5
        tut.setForTest(me, them, 3);
        tut.playerStand();
        check(help.open() && help.message() == 0x96f0 && help.okText() == 0x7e4d, "pazaak_tutorial_stand_asks_at_13");
        tut.helpForward();
        check(tut.player().standing && tut.sequenceState() == 5, "pazaak_tutorial_stand_confirmed");
        // A hand card at 12 or under asks; OK plays it with no wait.
        me.standing = false;
        me.hand = {};
        me.hand[1] = {1, 0}; // +2
        tut.setForTest(me, them, 3);
        tut.playerPlayHand(1);
        check(help.open() && help.message() == 0x96f2 && help.okText() == 0x7e4a
                  && tut.player().tableCount() == 1,
              "pazaak_tutorial_hand_card_asks_at_12");
        tut.helpForward();
        check(tut.player().tableCount() == 2 && tut.playerTotal() == 7 && tut.sequenceState() == 4
                  && tut.timer() < 0.0f,
              "pazaak_tutorial_hand_card_confirmed");
        // A bust at the end of the turn: 0x96f7, every time.
        me.table = {};
        me.table[0] = {18 + 9, 0};
        me.table[1] = {18 + 9, 0};
        me.table[2] = {18 + 1, 0}; // 22
        tut.setForTest(me, them, 5);
        tut.tick(0.1f);
        check(help.open() && help.message() == 0x96f7, "pazaak_tutorial_bust_help");
        tut.helpForward();
        for (int i = 0; i < 40 && tut.sequenceState() != 10; ++i) {
            tut.tick(0.1f);
        }
        // Between sets: 0x96f8 with End Tutorial, which ends the match.
        check(tut.sequenceState() == 10 && tut.acknowledgeSet() && help.open() && help.message() == 0x96f8
                  && help.twoButtons() && help.cancelText() == PazaakHelp::kEndTutorial
                  && help.okText() == PazaakHelp::kContinue,
              "pazaak_tutorial_set_end_offers_end_tutorial");
        tut.helpBack();
        check(!help.open() && tut.endDue(), "pazaak_tutorial_end_tutorial_ends_the_match");
        // Placement: right of the card, centred on it; above a control.
        const std::array<int, 2> right = PazaakHelp::placeNear(PazaakHelp::Anchor::RightOfPlayerCard, 100, 50, 40, 60, 290, 100);
        const std::array<int, 2> above = PazaakHelp::placeNear(PazaakHelp::Anchor::AboveEndTurn, 300, 400, 80, 20, 290, 127);
        check(right[0] == 140 && right[1] == 30 && above[0] == 300 && above[1] == 273, "pazaak_tutorial_placement");
        // The side deck panel: 0x96e3..0x96e5 when PlayPazaak asks for the tutorial.
        game.setGoldForTest(0);
        check(game.startPazaak(2, "", 0, true, 0) && game.pazaakSetupHelp().open()
                  && game.pazaakSetupHelp().message() == 0x96e3 && game.pazaakSetupHelp().pageCount() == 3,
              "pazaak_tutorial_side_deck_pages");
        game.quitPazaak();
        check(game.startPazaak(2, "", 0, false, 0) && !game.pazaakSetupHelp().open(), "pazaak_side_deck_no_help");
        game.quitPazaak();
    }

    // CItemRepository::AddItem 0055d330 / AddPazaakCard 004efb40 and PARTYTABLE ClearTable 00563200: a new
    // party owns two each of +1..+5, and a card item becomes a count, not an inventory item.
    check(game.pazaakCardsOwned(0) == 2 && game.pazaakCardsOwned(4) == 2 && game.pazaakCardsOwned(5) == 0,
          "pazaak_new_party_cards");
    const auto ncs = [](const std::vector<std::uint8_t>& code) {
        std::vector<std::uint8_t> out{'N', 'C', 'S', ' ', 'V', '1', '.', '0', 0x42};
        const std::uint32_t size = static_cast<std::uint32_t>(13 + code.size() + 2);
        for (const int shift : {24, 16, 8, 0}) {
            out.push_back(static_cast<std::uint8_t>(size >> shift));
        }
        out.insert(out.end(), code.begin(), code.end());
        out.push_back(0x20); // RETN
        out.push_back(0x00);
        return out;
    };
    const auto constInt = [](std::vector<std::uint8_t>& code, std::int32_t value, std::uint8_t type = 0x03) {
        code.push_back(0x04);
        code.push_back(type);
        for (const int shift : {24, 16, 8, 0}) {
            code.push_back(static_cast<std::uint8_t>(static_cast<std::uint32_t>(value) >> shift));
        }
    };
    const auto constString = [](std::vector<std::uint8_t>& code, const std::string& value) {
        code.push_back(0x04);
        code.push_back(0x05);
        code.push_back(static_cast<std::uint8_t>(value.size() >> 8));
        code.push_back(static_cast<std::uint8_t>(value.size() & 0xFF));
        code.insert(code.end(), value.begin(), value.end());
    };
    const auto action = [](std::vector<std::uint8_t>& code, std::uint16_t id, std::uint8_t argc) {
        code.push_back(0x05);
        code.push_back(0x00);
        code.push_back(static_cast<std::uint8_t>(id >> 8));
        code.push_back(static_cast<std::uint8_t>(id & 0xFF));
        code.push_back(argc);
    };
    {
        // SetGlobalNumber("MG_MADE", GetIsObjectValid(CreateItemOnObject("g_i_pazcard_003", GetFirstPC(), 1)))
        std::vector<std::uint8_t> code;
        constInt(code, 1);
        action(code, 548, 0);
        constString(code, "g_i_pazcard_003");
        action(code, 31, 3);
        action(code, 42, 1);
        constString(code, "MG_MADE");
        action(code, 581, 2);
        game.declareGlobalForTest("MG_MADE");
        const int before = game.pazaakCardsOwned(2);
        check(game.runScriptNcsForTest("mg_give_card", ncs(code), game.objectForEntityIndex(0)), "pazaak_card_script_ran");
        const auto& inventory = game.character().inventory;
        const bool cardItem = std::any_of(inventory.begin(), inventory.end(), [](const InventoryItem& item) {
            return item.baseItem == 86 || item.resref.rfind("g_i_pazcard", 0) == 0;
        });
        const bool sideboard = std::any_of(inventory.begin(), inventory.end(),
                                           [](const InventoryItem& item) { return item.baseItem == 87; });
        check(game.pazaakCardsOwned(2) == before + 1 && !cardItem && sideboard, "pazaak_card_item_becomes_a_count");
    }

    // EndPazaakGame 005f3950: the end script runs on every exit with OBJECT_SELF invalid (RunScript(script,
    // 0x7f000000)). The fixture end script records GetIsObjectValid(OBJECT_SELF) and that it ran.
    {
        std::vector<std::uint8_t> code;
        constInt(code, 0, 0x06); // OBJECT_SELF
        action(code, 42, 1);
        constString(code, "MG_SELF");
        action(code, 581, 2);
        constInt(code, 1);
        constString(code, "MG_RAN");
        action(code, 581, 2);
        game.declareGlobalForTest("MG_SELF");
        game.declareGlobalForTest("MG_RAN");
        game.addScriptForTest("mg_pazend", ncs(code));
    }
    const auto resetEndScript = [&]() {
        std::vector<std::uint8_t> code;
        constInt(code, 7);
        constString(code, "MG_SELF");
        action(code, 581, 2);
        constInt(code, 0);
        constString(code, "MG_RAN");
        action(code, 581, 2);
        game.runScriptNcsForTest("mg_pazend_reset", ncs(code), game.objectForEntityIndex(0));
    };
    const auto endScriptRanWithoutSelf = [&]() {
        return game.scriptWorld().getGlobal("MG_RAN").integer == 1 && game.scriptWorld().getGlobal("MG_SELF").integer == 0;
    };
    const std::uint32_t opponentObject = game.objectForEntityIndex(0);
    const auto chooseTen = [&]() {
        for (int kind = 0; kind < 18 && game.pazaakChosen().size() < GameSession::kPazaakDeckSize; ++kind) {
            while (game.pazaakChoose(kind)) {
            }
        }
    };

    // Script bridge: the compiled fixture calls PlayPazaak(1, "", 0, FALSE, OBJECT_SELF). With no wager
    // the start panel 00681a90 opens the side deck screen; the table follows a full ten.
    if (!scriptPath.empty()) {
        std::ifstream scriptFile(scriptPath, std::ios::binary | std::ios::ate);
        std::vector<std::uint8_t> scriptBytes;
        if (scriptFile) {
            const std::streamoff size = scriptFile.tellg();
            scriptFile.seekg(0, std::ios::beg);
            scriptBytes.resize(static_cast<std::size_t>(size));
            if (!scriptBytes.empty()) {
                scriptFile.read(reinterpret_cast<char*>(scriptBytes.data()), size);
            }
        }
        check(!scriptBytes.empty(), "pazaak_script_loaded");
        check(game.runScriptNcsForTest("minigame_script_test", scriptBytes,
                                       game.objectForEntityIndex(0)),
              "pazaak_script_ran");
        check(game.pazaakActive() && game.pazaakStage() == GameSession::PazaakStage::Setup, "pazaak_script_start");
        check(!game.pazaakPlay(), "pazaak_play_needs_ten"); // ShowDisabledButtons 0067e400
        chooseTen();
        check(game.pazaakPlay() && game.pazaakStage() == GameSession::PazaakStage::Game, "pazaak_script_table");
        if (game.pazaak() != nullptr) {
            autoplay(*game.pazaak());
            check(game.pazaak()->phase() == PazaakGame::Phase::MatchOver, "pazaak_script_match_over");
            const bool playerWon = game.pazaak()->playerWonMatch();
            game.resolvePazaakIfOver();
            check(!game.pazaakActive(), "pazaak_script_resolved");
            check(game.lastPazaakResult() == (playerWon ? 1 : 0), "pazaak_script_result");
        }
    }

    // StartPazaakGame 005f3810 / the wager popup 0067f000, 0067e150: the wager is cut to the gold held, the
    // popup opens at the maximum and moves by one, down to 1.
    game.setGoldForTest(100);
    check(game.startPazaak(2, "", 25, false, 0), "pazaak_session_start");
    check(game.pazaakStage() == GameSession::PazaakStage::Wager && game.pazaakMaxWager() == 25
              && game.pazaakWager() == 25 && game.pazaakWagerStep() == 1,
          "pazaak_wager_starts_at_the_maximum");
    check(!game.startPazaak(3, "", 10, false, 0), "pazaak_one_game_at_a_time");
    game.setPazaakWager(1000);
    check(game.pazaakWager() == 25, "pazaak_wager_clamped_to_the_maximum");
    game.setPazaakWager(0);
    check(game.pazaakWager() == 1, "pazaak_wager_minimum_one");
    game.setPazaakWager(20);
    game.confirmPazaakWager();
    check(game.pazaakStage() == GameSession::PazaakStage::Setup, "pazaak_wager_confirmed");
    // OnPanelAdded 0067f750: the ten kept in PARTYTABLE are chosen again.
    check(game.pazaakChosen().size() == GameSession::kPazaakDeckSize, "pazaak_side_list_kept");
    chooseTen();
    check(game.pazaakPlay(), "pazaak_setup_plays");
    check(game.pazaakStage() == GameSession::PazaakStage::Game && game.pazaak() != nullptr, "pazaak_table_stage");
    if (game.pazaak() != nullptr) {
        autoplay(*game.pazaak());
        const bool playerWon = game.pazaak()->playerWonMatch();
        game.resolvePazaakIfOver();
        check(game.lastPazaakResult() == (playerWon ? 1 : 0), "pazaak_session_result");
        check(game.gold() == 100 + (playerWon ? 20 : -20), "pazaak_wager");
    }
    game.setGoldForTest(10);
    game.startPazaak(2, "", 25, false, 0);
    check(game.pazaakMaxWager() == 10 && game.pazaakWager() == 10, "pazaak_wager_cut_to_gold");
    // 0067d3d0: leaving before the table loses nothing and still runs the end script, without OBJECT_SELF.
    game.stopPazaak();
    resetEndScript();
    game.setGoldForTest(100);
    game.startPazaak(2, "mg_pazend", 25, false, opponentObject);
    game.quitPazaak();
    check(!game.pazaakActive() && game.gold() == 100 && game.lastPazaakResult() == 0 && endScriptRanWithoutSelf(),
          "pazaak_quit_runs_the_end_script");
    // 0067db50: Escape at the table forfeits the wager; the end script runs the same way.
    resetEndScript();
    game.startPazaak(2, "mg_pazend", 25, false, opponentObject);
    game.confirmPazaakWager();
    chooseTen();
    game.pazaakPlay();
    game.forfeitPazaak();
    check(!game.pazaakActive() && game.gold() == 75 && game.lastPazaakResult() == 0 && endScriptRanWithoutSelf(),
          "pazaak_forfeit_loses_the_wager");
    // A won match also runs it without OBJECT_SELF and reports 1.
    resetEndScript();
    game.startPazaak(2, "mg_pazend", 0, false, opponentObject);
    chooseTen();
    game.pazaakPlay();
    game.endPazaakGame(true, 0);
    check(game.lastPazaakResult() == 1 && endScriptRanWithoutSelf(), "pazaak_win_result");

    // PARTYTABLE Save 005648c0 / Load 00565d20: the counts and the side list go through an original save.
    {
        const std::filesystem::path saveFolder = std::filesystem::temp_directory_path() / "kotor-pazaak-test-save";
        std::error_code error;
        std::filesystem::remove_all(saveFolder, error);
        const bool saved = game.saveOriginalSave(saveFolder, "Pazaak Test");
        bool same = false;
        if (saved) {
            try {
                const kotor::OriginalSave written = kotor::readOriginalSave(saveFolder);
                same = written.pazaakCards == game.partyTable().pazaakCards
                    && written.pazaakSideList == game.partyTable().pazaakSideList
                    && written.pazaakSideList[0] >= 0 && written.pazaakCards[2] == game.pazaakCardsOwned(2);
            } catch (const std::exception&) {
            }
        }
        check(saved && same, "pazaak_lists_saved");
        std::filesystem::remove_all(saveFolder, error);
    }

    // CTlkTable::ParseTokens 0041dd30: the swoop help (tutorial.2da) names its keys by token.
    {
        const std::string left = game.substituteTokens("<MGActionLeft>");
        logInfo(concat("minigame test: <MGActionLeft> -> ", left));
        check(!left.empty() && left.find('<') == std::string::npos, "swoop_help_tokens_resolve");
    }

    // The swoop and turret assertions that lived here encoded an invented 3 x 3000 m
    // track and invented targets. Those are gone; kotor_family_minigame3d plays the shipped
    // modules. What holds here: an ordinary module has no minigame, and SWMG getters there
    // return defaults rather than constants from a fake game.
    check(!game.miniGameActive(), "no_minigame_in_normal_module");
    script::Vm bridgeVm({});
    const auto enemyCount = game.action(612, {}, game.scriptWorld(), bridgeVm);
    check(!enemyCount.has_value() || enemyCount->empty() || enemyCount->front().asInt() == 0,
          "no_enemies_outside_minigame");

    logInfo(concat("minigame test: pazaak sets=", std::get<2>(pazaakA), "-",
                   std::get<3>(pazaakA), " turns=", std::get<0>(pazaakA).size()));
    logInfo(ok ? "minigame test: PASS" : "minigame test: FAIL");
    return ok ? 0 : 63;
}

int runMediaTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("media test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::filesystem::path root = std::filesystem::path(game.installPath());
    std::size_t bikCount = 0;
    std::size_t bikFrames = 0;
    bool bikHeaders = true;
    std::error_code error;
    const std::filesystem::path movies = root / "movies";
    if (std::filesystem::is_directory(movies, error)) {
        for (const std::filesystem::directory_entry& entry :
             std::filesystem::directory_iterator(movies, error)) {
            if (error || !entry.is_regular_file()
                || entry.path().extension() != ".bik") {
                continue;
            }
            const std::uint64_t size = entry.file_size(error);
            if (error || size < 0x3c) {
                bikHeaders = false;
                continue;
            }
            std::ifstream file(entry.path(), std::ios::binary);
            std::vector<std::uint8_t> head(0x3c);
            if (!file.read(reinterpret_cast<char*>(head.data()), 0x3c)) {
                bikHeaders = false;
                continue;
            }
            const std::uint32_t frames = kotor::readU32(head.data(), head.size(), 8,
                                                         "BIK frames");
            const std::size_t table = 0x38u + (static_cast<std::size_t>(frames) + 1u) * 4u;
            std::vector<std::uint8_t> bytes(std::min<std::size_t>(
                static_cast<std::size_t>(size), table));
            file.clear();
            file.seekg(0, std::ios::beg);
            if (!file.read(reinterpret_cast<char*>(bytes.data()),
                           static_cast<std::streamsize>(bytes.size()))) {
                bikHeaders = false;
                continue;
            }
            try {
                const kotor::BikMovie movie = kotor::parseBik(
                    bytes, entry.path().filename().string(), size);
                bikHeaders = bikHeaders && movie.version == 'i'
                    && movie.width == 640
                    && (movie.height == 272 || movie.height == 360
                        || movie.height == 480);
                ++bikCount;
                bikFrames += movie.frames;
            } catch (const kotor::FormatError&) {
                bikHeaders = false;
            }
        }
    }
    check(bikCount == 61, "bik_movies");
    check(bikHeaders, "bik_headers");
    check(bikFrames > 10000, "bik_frames");

    // Native Bink pixel decode against the recorded FFmpeg RGBA oracle.
    constexpr const char* kOracleSha =
        "301f27f0e6022367e847de4861de2be72c25c1ffd0ccfdadbd920673f9bf1430";
    check(kotor::BinkPlayer::available(), "bink_decoder");
    kotor::BinkPlayer bink;
    std::string binkError;
    const std::filesystem::path firstMovie = movies / "01a.bik";
    check(bink.open(firstMovie.string(), binkError), "bink_open");
    kotor::BinkVideoFrame decodedFrame;
    check(bink.decodeFrame(0, decodedFrame, binkError), "bink_frame0_decode");
    check(decodedFrame.width == 640 && decodedFrame.height == 272
              && decodedFrame.rgba.size() == 640u * 272u * 4u,
          "bink_frame0_size");
    const std::string frameHash = kotor::sha256Bytes(
        decodedFrame.rgba.data(), decodedFrame.rgba.size());
    logInfo(concat("media test: 01a frame0 sha256=", frameHash));
    logInfo(concat("media test: 01a fps=", bink.framesPerSecond(),
                   " frames=", bink.frameCount()));
    check(frameHash == kOracleSha, "bink_frame0_sha256");
    kotor::BinkVideoFrame decodedFrame1;
    check(bink.decodeFrame(1, decodedFrame1, binkError), "bink_frame1_decode");
    check(decodedFrame1.width == 640 && decodedFrame1.height == 272,
          "bink_frame1_size");
    kotor::BinkVideoFrame replayedFrame;
    check(bink.decodeFrame(0, replayedFrame, binkError), "bink_rewind");
    check(kotor::sha256Bytes(replayedFrame.rgba.data(), replayedFrame.rgba.size())
              == kOracleSha,
          "bink_frame0_reproducible");
    check(bink.hasAudio(), "bink_audio");
    const kotor::BinkAudioTrack& binkAudio = bink.audio();
    check(binkAudio.sampleRate == 44100 && binkAudio.channels == 2,
          "bink_audio_format");
    check(binkAudio.frameCount() > 0, "bink_audio_frames");
    check(std::fabs(binkAudio.durationSeconds()
                    - static_cast<double>(bink.frameCount()) / bink.framesPerSecond())
              < 0.5,
          "bink_audio_duration");
    constexpr const char* kAudioOracleSha =
        "8a6f3225ace005d76c131a31479ecfc48bb548a3ed6fcfb0f297cc50d9c96622";
    const std::size_t audioHashBytes = 44100u * 2u * 4u;
    if (binkAudio.samples.size() * sizeof(float) >= audioHashBytes) {
        const std::string audioHash = kotor::sha256Bytes(
            reinterpret_cast<const std::uint8_t*>(binkAudio.samples.data()),
            audioHashBytes);
        logInfo(concat("media test: 01a audio rate=", binkAudio.sampleRate,
                       " ch=", binkAudio.channels,
                       " frames=", binkAudio.frameCount(),
                       " duration=", binkAudio.durationSeconds(),
                       " sha256=", audioHash));
        check(audioHash == kAudioOracleSha, "bink_audio_sha256");
    } else {
        check(false, "bink_audio_sha256");
    }
    bink.close();

    std::size_t lipMods = 0;
    std::size_t lipCount = 0;
    bool lipValid = true;
    bool lipSample = false;
    kotor::LipSync sampleLip;
    const std::filesystem::path lips = root / "lips";
    if (std::filesystem::is_directory(lips, error)) {
        for (const std::filesystem::directory_entry& entry :
             std::filesystem::directory_iterator(lips, error)) {
            if (error || !entry.is_regular_file()
                || entry.path().extension() != ".mod") {
                continue;
            }
            ++lipMods;
            try {
                const kotor::Archive archive = kotor::Archive::open(entry.path());
                for (const kotor::ArchiveEntry& resource : archive.entries()) {
                    if (resource.type != 3004) {
                        continue;
                    }
                    try {
                        const kotor::LipSync lip = kotor::parseLip(
                            archive.read(resource), entry.path().filename().string()
                                + "/" + resource.resref);
                        ++lipCount;
                        if (!lip.frames.empty()) {
                            if (sampleLip.frames.empty()) {
                                sampleLip = lip;
                            }
                            const std::uint8_t first = lip.visemeAt(0.0f);
                            const std::uint8_t last = lip.visemeAt(lip.duration);
                            const std::uint8_t middle = lip.visemeAt(lip.duration * 0.5f);
                            lipSample = lipSample
                                || (first == lip.frames.front().viseme
                                    && last == lip.frames.back().viseme
                                    && middle <= 15);
                        }
                    } catch (const kotor::FormatError&) {
                        lipValid = false;
                    }
                }
            } catch (const kotor::FormatError&) {
                lipValid = false;
            }
        }
    }
    check(lipMods == 123, "lip_mods");
    check(lipCount == 18206, "lip_resources");
    check(lipValid, "lip_timelines");
    check(lipSample, "lip_viseme_sample");
    check(!sampleLip.frames.empty(), "lip_playback_data");
    kotor::Install headInstall(game.installPath());
    std::size_t visemeRows = 0;
    std::vector<std::string> visemeAnimations;
    if (const auto data = headInstall.find("visemes", kotor::resType(kotor::ResType::TwoDa));
        data.has_value()) {
        try {
            const kotor::TwoDa table = kotor::TwoDa::parse(*data, "visemes");
            visemeRows = table.rowCount();
            for (std::size_t row = 0; row < table.rowCount(); ++row) {
                std::string name = table.cell(table.rowLabel(row), "animname");
                if (name.empty()) {
                    // visemes.2da shifts animname into the first column.
                    name = table.cell(row, 0);
                }
                if (!name.empty()) {
                    visemeAnimations.push_back(name);
                }
            }
        } catch (const kotor::FormatError&) {
        }
    }
    check(visemeRows == 16, "viseme_table");
    std::size_t headRows = 0;
    std::size_t headModels = 0;
    std::size_t headsWithVisemeClips = 0;
    if (const auto data = headInstall.find("heads", kotor::resType(kotor::ResType::TwoDa));
        data.has_value()) {
        try {
            const kotor::TwoDa heads = kotor::TwoDa::parse(*data, "heads");
            headRows = heads.rowCount();
            for (std::size_t row = 0; row < heads.rowCount(); ++row) {
                const std::string resref = heads.cell(std::to_string(row), "head");
                if (resref.empty()) {
                    continue;
                }
                const auto mdl = headInstall.find(resref, kotor::resType(kotor::ResType::Mdl));
                const auto mdx = headInstall.find(resref, kotor::resType(kotor::ResType::Mdx));
                if (!mdl.has_value() || !mdx.has_value()) {
                    continue;
                }
                try {
                    const kotor::Mdl model = kotor::Mdl::parse(*mdl, *mdx, resref + ".mdl");
                    ++headModels;
                    for (const std::string& animation : visemeAnimations) {
                        if (model.animationIndex(animation) >= 0) {
                            ++headsWithVisemeClips;
                            break;
                        }
                    }
                } catch (const kotor::FormatError&) {
                }
            }
        } catch (const kotor::FormatError&) {
        }
    }
    check(headRows >= 100, "head_rows");
    check(headModels >= 100, "head_models");
    check(headsWithVisemeClips == 0, "viseme_head_clips");
    logInfo(concat("media test: visemes=", visemeRows, " heads=", headRows,
                   " models=", headModels, " visemeClips=", headsWithVisemeClips));

    // Lip sync: visemes.2da names the shapes, the talk clip on the head's chain poses them.
    const FacialRig& rig = game.facialRig();
    check(rig.loaded(), "facial_rig");
    check(rig.visemeCount() == 16, "facial_visemes");
    check(rig.visemeName(0) == "Silence" && rig.visemeName(13) == "Roar",
          "facial_names");
    const auto headMdl = headInstall.find("p_CarthH", kotor::resType(kotor::ResType::Mdl));
    const auto headMdx = headInstall.find("p_CarthH", kotor::resType(kotor::ResType::Mdx));
    check(headMdl.has_value() && headMdx.has_value(), "facial_head_model");
    if (headMdl.has_value() && headMdx.has_value()) {
        try {
            const kotor::Mdl head = kotor::Mdl::parse(*headMdl, *headMdx, "p_CarthH.mdl");
            check(head.hasNode("f_jaw_g") && head.hasNode("f_lmc_g"),
                  "facial_head_bones");
            const std::vector<kotor::MdlMeshTriangle> bind =
                head.posedTriangles({}, 0.0f);
            // A head parsed alone has no chain, so these two only pin that an absent clip and an
            // absent track leave the bind pose alone; kotor_family_animation poses the real chain.
            kotor::MdlFacePose roarFace;
            roarFace.fractionA = roarFace.fractionB = FacialRig::clipFraction(13);
            roarFace.weight = 1.0f;
            kotor::MdlPoseRequest roarRequest;
            roarRequest.face = &roarFace;
            kotor::MdlPoseRequest silentRequest;
            const std::vector<kotor::MdlMeshTriangle> roar = head.posedTrianglesFor(roarRequest);
            const std::vector<kotor::MdlMeshTriangle> silence = head.posedTrianglesFor(silentRequest);
            double roarDelta = 0.0;
            double silenceDelta = 0.0;
            if (bind.size() == roar.size() && bind.size() == silence.size()) {
                for (std::size_t i = 0; i < bind.size(); ++i) {
                    for (int v = 0; v < 3; ++v) {
                        const kotor::Vec3 a = bind[i].v[v].position;
                        const kotor::Vec3 b = roar[i].v[v].position;
                        const kotor::Vec3 c = silence[i].v[v].position;
                        roarDelta = std::max(roarDelta, static_cast<double>(
                            std::fabs(a.x - b.x) + std::fabs(a.y - b.y)
                            + std::fabs(a.z - b.z)));
                        silenceDelta = std::max(silenceDelta, static_cast<double>(
                            std::fabs(a.x - c.x) + std::fabs(a.y - c.y)
                            + std::fabs(a.z - c.z)));
                    }
                }
            }
            check(roarDelta == 0.0, "facial_no_clip_bind");
            check(silenceDelta == 0.0, "facial_silence_bind");
            logInfo(concat("media test: facial jawDelta=", roarDelta,
                           " silenceDelta=", silenceDelta));
        } catch (const kotor::FormatError&) {
            check(false, "facial_head_bones");
        }
    }

    if (!sampleLip.frames.empty()) {
        game.setLipSyncForTest(sampleLip);
        check(game.lipSyncActive(), "lip_playback_active");
        check(game.lipViseme() == sampleLip.visemeAt(0.0f), "lip_playback_start");
        game.update(0.05f, InputState{});
        check(game.lipTime() > 0.0f, "lip_playback_clock");
        check(game.facialRig().viseme()
                  == static_cast<int>(game.lipViseme()),
              "facial_lip_drive");
        game.clearLipSyncForTest();
    }

    check(game.playMovie("01a"), "movie_play");
    check(game.moviePlaying() && game.movieName() == "01a", "movie_state");
    check(game.movieDuration() > 0.0f, "movie_duration");
    check(game.movieAudioVoice() != 0, "movie_audio_voice");
    check(game.audio().mixer().activeVoices(audio::Bus::Movie) == 1,
          "movie_audio_active");
    check(std::fabs(game.audio().mixer().voiceCursor(game.movieAudioVoice()))
              <= 0.001,
          "movie_audio_start");
    const kotor::BinkVideoFrame* playbackFrame = game.movieFrame();
    check(playbackFrame != nullptr && playbackFrame->width == 640
              && playbackFrame->height == 272,
          "movie_frame0_decode");
    check(playbackFrame != nullptr
              && kotor::sha256Bytes(playbackFrame->rgba.data(),
                                    playbackFrame->rgba.size()) == kOracleSha,
          "movie_frame0_sha256");
    for (int step = 0; step < 20; ++step) {
        game.update(0.05f, InputState{});
    }
    check(game.movieTime() > 0.0f, "movie_clock");
    logInfo(concat("media test: movie clock index=", game.movieFrameIndex(),
                   " time=", game.movieTime()));
    check(game.movieFrameIndex() >= 29 && game.movieFrameIndex() <= 31,
          "movie_frame_clock");
    check(std::fabs(game.audio().mixer().voiceCursor(game.movieAudioVoice())
                    - static_cast<double>(game.movieTime())) <= 0.002,
          "movie_audio_clock");
    check(game.seekMovie(5.0f), "movie_audio_seek");
    check(std::fabs(game.audio().mixer().voiceCursor(game.movieAudioVoice())
                    - static_cast<double>(5.0f)) <= 0.002,
          "movie_audio_seek_cursor");
    std::vector<float> movieMix(4800 * 2);
    {
        audio::Mixer& mixer = game.audio().mixer();
        const float music = mixer.busVolume(audio::Bus::Music);
        const float ambient = mixer.busVolume(audio::Bus::Ambient);
        const float effects = mixer.busVolume(audio::Bus::Effects);
        const float voice = mixer.busVolume(audio::Bus::Voice);
        mixer.setBusVolume(audio::Bus::Music, 0.0f);
        mixer.setBusVolume(audio::Bus::Ambient, 0.0f);
        mixer.setBusVolume(audio::Bus::Effects, 0.0f);
        mixer.setBusVolume(audio::Bus::Voice, 0.0f);
        mixer.mix(movieMix.data(), 4800);
        check(mixer.lastRms() > 0.0001f, "movie_audio_rms");
        mixer.setBusVolume(audio::Bus::Music, music);
        mixer.setBusVolume(audio::Bus::Ambient, ambient);
        mixer.setBusVolume(audio::Bus::Effects, effects);
        mixer.setBusVolume(audio::Bus::Voice, voice);
    }
    check(game.queueMovie("01c", false) && game.playMovieQueue(), "movie_queue");
    check(game.movieName() == "01c", "movie_queue_play");
    check(game.movieFrame() != nullptr && game.movieFrameIndex() == 0,
          "movie_queue_frame");
    check(game.movieAudioVoice() != 0, "movie_audio_queue");
    game.stopMovie();
    check(game.audio().mixer().activeVoices(audio::Bus::Movie) == 0,
          "movie_audio_stop");

    const std::size_t facialNpc = game.findEntity("end_trask");
    if (facialNpc != static_cast<std::size_t>(-1)) {
        check(game.startDialogue(facialNpc), "facial_scene_dialogue");
        kotor::LipSync sceneLip;
        sceneLip.name = "scene_facial";
        sceneLip.duration = 2.0f;
        sceneLip.frames.push_back({0.0f, 13});
        sceneLip.frames.push_back({2.0f, 13});
        game.setLipSyncForTest(std::move(sceneLip));
        game.update(0.05f, InputState{});
        check(game.entityHasFacialPose(facialNpc), "facial_scene_pose");
        game.clearLipSyncForTest();
        game.endDialogue();
    }

    logInfo(ok ? "media test: PASS" : "media test: FAIL");
    return ok ? 0 : 61;
}

int runAudioTest(GameSession& game, const std::string& scriptPath)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("audio test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    AudioSystem& audio = game.audio();
    logInfo(concat("audio test: music=", audio.areaAudio().musicDay,
                   " ambient=", audio.areaAudio().ambientDay,
                   " eax=", audio.areaAudio().eaxPreset,
                   " emitters=", audio.soundEmitterCount()));
    check(audio.areaAudio().musicDay == "mus_theme_sith", "area_music");
    check(audio.areaAudio().ambientDay == "al_en_starforge", "area_ambient");
    check(audio.areaAudio().eaxPreset == "HALLWAY", "area_eax");
    check(audio.soundEmitterCount() == 45, "sound_emitters");
    check(audio.playMusic(game.scene().areaAudio.musicDayId), "music_play");
    check(audio.playAmbient(game.scene().areaAudio.ambientDayId), "ambient_play");

    std::string decodeError;
    audio::SoundData mp3;
    const bool mp3Ok = audio.decodeProbe("as_el_alert", mp3, decodeError);
    if (!mp3Ok) {
        logWarn(concat("audio test: MP3 decode failed: ", decodeError));
    }
    check(mp3Ok && mp3.sampleRate > 0 && mp3.channels > 0 && mp3.frameCount() > 0,
          "mp3_decode");
    audio::SoundData wav;
    decodeError.clear();
    const bool wavOk = audio.decodeProbe("gui_click", wav, decodeError);
    if (!wavOk) {
        logWarn(concat("audio test: WAV decode failed: ", decodeError));
    }
    check(wavOk && wav.sampleRate == 22050 && wav.channels == 1 && wav.frameCount() > 0,
          "wav_decode");
    audio::SoundData resampled = mp3;
    check(audio::resample(resampled, 48000, 2) && resampled.sampleRate == 48000
              && resampled.channels == 2,
          "resample_48k_stereo");

    bool soundObjectFound = false;
    for (const kotor::SoundEmitter& emitter : game.scene().soundEmitters) {
        if (emitter.sounds.empty()) {
            continue;
        }
        soundObjectFound = true;
        check(audio.playSoundObject(emitter.entity), "sound_object_play");
        check(audio.setSoundObjectVolume(emitter.entity, 0.5f), "sound_object_volume");
        check(audio.setSoundObjectPosition(emitter.entity, emitter.position),
              "sound_object_position");
        check(audio.stopSoundObject(emitter.entity), "sound_object_stop");
        break;
    }
    check(soundObjectFound, "sound_object_template");

    kotor::Install ssfInstall(game.installPath());
    ssfInstall.bindModule(game.module());
    ssfInstall.addPacks();
    std::size_t creatureEntity = static_cast<std::size_t>(-1);
    std::string creatureSoundSet;
    std::size_t ssfSlots = 0;
    std::size_t ssfFilled = 0;
    for (std::size_t index = 0; index < game.scene().entities.size(); ++index) {
        const std::string& soundSet = game.scene().entities[index].soundSet;
        if (soundSet.empty()) {
            continue;
        }
        const auto ssfData = ssfInstall.find(soundSet, 2060);
        if (!ssfData.has_value()) {
            continue;
        }
        try {
            const kotor::Ssf ssf = kotor::Ssf::parse(*ssfData, soundSet + ".ssf");
            if (ssf.filledSlots() > 0) {
                creatureEntity = index;
                creatureSoundSet = soundSet;
                ssfSlots = ssf.slotCount();
                ssfFilled = ssf.filledSlots();
                break;
            }
        } catch (const kotor::FormatError&) {
        }
    }
    check(creatureEntity != static_cast<std::size_t>(-1) && !creatureSoundSet.empty(),
          "creature_soundset");
    check(ssfSlots >= 28, "ssf_slots");
    check(ssfFilled > 0, "ssf_filled");
    bool soundSetMapping = false;
    bool footstepTypeMapping = false;
    for (const kotor::Entity& entity : game.scene().entities) {
        if (entity.tag == "end_bridgerep1") {
            soundSetMapping = entity.soundSet == "n_repsold";
        }
        if (entity.kind == kotor::EntityKind::Creature && entity.footstepType > 0) {
            footstepTypeMapping = true;
        }
    }
    check(soundSetMapping, "soundset_2da_mapping");
    check(footstepTypeMapping, "appearance_footstep_mapping");
    int barkCount = 0;
    if (creatureEntity != static_cast<std::size_t>(-1)) {
        for (const int slot : {0, 6, 9, 12, 15}) {
            if (audio.playCreatureSound(static_cast<std::uint32_t>(creatureEntity), slot)) {
                ++barkCount;
            }
        }
    }
    check(barkCount >= 3, "creature_barks");

    // Retail 0061a2d0 skips a step further than MaxVolumeDist + 2 from the listener: step on the listener.
    const kotor::Vec3 stepAt = audio.listenerPosition();
    check(audio.playFootstep(0, 4, stepAt), "footstep_stone");
    check(audio.playFootstep(1, 10, stepAt), "footstep_metal");
    check(audio.playFootstep(2, 5, stepAt), "footstep_wood");
    check(audio.mixer().activeVoices(audio::Bus::Effects) > 0, "footstep_voices");

    // AUDIO: PriorityGroups.2da (005d7bd0) and the retail footstep rules (0061a2d0). Each check fails on
    // the old model (a soundgain.2da level, footstep rows clamped to 0..3, a mute for movies).
    {
        const auto level = [&](int group) { return audio.groupLevel(group); };
        check(std::fabs(level(AudioSystem::kGroupMusic) - 64.0f / 127.0f) < 1e-5f, "group_music_level_64_of_127");
        check(std::fabs(level(AudioSystem::kGroupGui) - 1.0f) < 1e-5f, "group_gui_level_127_of_127");
        check(audio.priorityGroup(AudioSystem::kGroupStinger).maxPlaying == 1
                  && audio.priorityGroup(AudioSystem::kGroupBark).maxPlaying == 2
                  && audio.priorityGroup(AudioSystem::kGroupGui).maxPlaying == 2,
              "group_concurrency_caps");
        check(AudioSystem::groupBus(AudioSystem::kGroupNonPlayerChat) == audio::Bus::Voice
                  && AudioSystem::groupBus(AudioSystem::kGroupMusic) == audio::Bus::Music
                  && AudioSystem::groupBus(AudioSystem::kGroupSpell) == audio::Bus::Effects,
              "group_bus_is_the_volume_category");

        AudioSystem::FootstepRequest step;
        step.position = stepAt;
        step.surface = 4; // Stone
        std::string picked;
        step.footstepType = 5; // Stomp: its own footstepsounds row, not row 3
        const bool stomp = audio.playCreatureFootstep(step, &picked) > 0;
        check(stomp && !picked.empty(), "footstep_type_5_is_a_real_row");
        step.footstepType = -1; // blank footsteptype: no sound
        check(audio.playCreatureFootstep(step, &picked) == 0, "footstep_blank_type_is_silent");
        step.footstepType = 4; // Shuffle: an empty row
        check(audio.playCreatureFootstep(step, &picked) == 0, "footstep_empty_row_is_silent");
        step.footstepType = 8; // Rolling_Droid: Rolling cell filled, no step sounds
        check(audio.playCreatureFootstep(step, &picked) == 0, "footstep_rolling_row_is_silent");
        step.footstepType = 0;
        step.surface = 12; // Swamp: blank surfacemat Name
        check(audio.playCreatureFootstep(step, &picked) == 0, "footstep_surface_12_swamp_is_silent");
        step.surface = 13; // Mud: puddles
        check(audio.playCreatureFootstep(step, &picked) > 0 && !picked.empty(), "footstep_surface_13_mud_is_puddles");
        step.position = stepAt + kotor::Vec3{500.0f, 0.0f, 0.0f};
        check(audio.playCreatureFootstep(step, &picked) == 0, "footstep_beyond_hearing_range_is_skipped");

        audio.setMovieMode(true);
        check(audio.mixer().busPaused(audio::Bus::Music) && audio.mixer().busPaused(audio::Bus::Voice)
                  && audio.mixer().busVolume(audio::Bus::Music) > 0.0f,
              "movie_pauses_the_world_buses_without_muting");
        audio.setMovieMode(false);
        check(!audio.mixer().busPaused(audio::Bus::Music), "movie_end_resumes_the_world_buses");

        // Retail battle music rule (004f3580 / 004ed110): an excited creature starts it only with an enemy
        // within 30 m and ExcitedDuration (10 s) later it stops. The old rule followed the combat flag.
        AreaAmbience& ambience = audio.ambience();
        ambience.setBattle(false);
        ambience.exciteTick(990001u, true, 8.0f, false, 0.016f);
        check(!ambience.battle(), "excited_without_an_enemy_in_30_m_starts_no_battle_music");
        ambience.exciteTick(990002u, true, 8.0f, true, 0.016f);
        check(ambience.battle(), "excited_with_an_enemy_in_30_m_starts_battle_music");
        check(audio.excitedDurationMs(1) == 10000 && audio.excitedDurationMs(2) == 10000, "excitedduration_2da_rows");
        for (int i = 0; i < 90; ++i) {
            ambience.exciteTick(990002u, false, 8.0f, true, 0.1f);
        }
        check(ambience.battle(), "battle_music_holds_before_the_excited_timer_runs_out");
        for (int i = 0; i < 20; ++i) {
            ambience.exciteTick(990002u, false, 8.0f, true, 0.1f);
        }
        check(!ambience.battle(), "battle_music_stops_when_the_excited_timer_runs_out");
        ambience.setBattle(false);

        // 005f5370: the listener sits 0.75 of the way from the camera to the followed creature.
        const SceneCamera eye = game.camera();
        const kotor::Vec3 target = game.controlledPosition();
        game.update(1.0f / 60.0f, InputState{});
        const kotor::Vec3 heard = audio.listenerPosition();
        const auto between = [](kotor::Vec3 a, kotor::Vec3 b) {
            return std::sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y) + (a.z - b.z) * (a.z - b.z));
        };
        const float cameraToTarget = between(eye.eye, target);
        check(cameraToTarget < 0.1f || std::fabs(between(heard, target) - 0.25f * cameraToTarget) < 0.15f,
              "listener_is_three_quarters_of_the_way_to_the_followed_creature");
    }

    check(audio.mixer().activeVoices(audio::Bus::Music) > 0, "music_voice");
    check(audio.mixer().activeVoices(audio::Bus::Ambient) > 0, "ambient_voice");
    std::vector<float> mixed(4800 * 2);
    audio.mixer().mix(mixed.data(), 4800);
    check(audio.mixer().lastRms() > 0.0001f, "area_mix");

    auto tone = std::make_shared<audio::SoundData>();
    tone->name = "synthetic_tone";
    tone->sampleRate = 48000;
    tone->channels = 2;
    tone->samples.resize(4800 * 2);
    for (int i = 0; i < 4800; ++i) {
        const float value = std::sin(6.2831853f * 440.0f * static_cast<float>(i) / 48000.0f)
            * 0.35f;
        tone->samples[static_cast<std::size_t>(i) * 2] = value;
        tone->samples[static_cast<std::size_t>(i) * 2 + 1] = value;
    }
    audio::Mixer mixer;
    mixer.setBusVolume(audio::Bus::Effects, 1.0f);
    mixer.setReverb("NOREVERB");
    const int toneVoice = mixer.play(tone, audio::Bus::Effects, 1.0f, true);
    check(toneVoice > 0, "mixer_voice");
    std::vector<float> toneMix(4800 * 2);
    mixer.mix(toneMix.data(), 4800);
    check(mixer.lastRms() > 0.1f, "mixer_rms");
    mixer.setListener({0.0f, 0.0f, 0.0f}, 0.0f);
    mixer.setReverb("CAVE");
    const int rightVoice = mixer.play(tone, audio::Bus::Effects, 1.0f, true, true,
                                      {0.0f, -4.0f, 0.0f}, 1.0f, 10.0f);
    check(mixer.voiceGain(rightVoice) < 1.0f, "distance_attenuation");
    check(mixer.voicePan(rightVoice) > 0.5f, "stereo_pan");
    mixer.mix(toneMix.data(), 4800);
    check(mixer.lastRms() > 0.0001f, "eax_reverb");
    mixer.stopAll();
    mixer.mix(toneMix.data(), 4800);
    // The reverb tail of the positional voice keeps ringing after the voice stops
    // (retail's provider reverb does the same); with the reverb off the mixer is silent.
    check(mixer.activeVoices() == 0 && mixer.lastRms() > 0.0f, "reverb_tail_after_stop");
    mixer.setReverbEnvironment(-1, false);
    mixer.mix(toneMix.data(), 4800);
    check(mixer.activeVoices() == 0 && mixer.lastRms() == 0.0f, "stop_all");

    std::vector<float> loopMix(960 * 2);
    auto shortTone = std::make_shared<audio::SoundData>(*tone);
    shortTone->samples.resize(100 * 2);
    const int loopVoice = mixer.play(shortTone, audio::Bus::Effects, 1.0f, true);
    mixer.mix(loopMix.data(), 960);
    check(loopVoice > 0 && mixer.activeVoices() == 1, "loop_wrap");
    mixer.stopAll();

    // Per-room EAX environments: ARE Rooms/EnvAudio, matched to LYT rooms by name,
    // applied with a crossfade when the listener's room changes. The soundeax.2da
    // labels must agree with the engine's EAX preset table row for row.
    {
        bool labelsAgree = audio.eaxLabel(0) == "GENERIC";
        for (int row = 0; row < ke::audio::kEaxEnvironmentCount; ++row) {
            labelsAgree = labelsAgree && audio.eaxLabel(row) == ke::audio::eaxEnvironment(row).label;
        }
        check(labelsAgree, "soundeax_rows_match_presets");
        const auto lowerName = [](std::string text) {
            for (char& ch : text) {
                ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
            }
            return text;
        };
        const std::vector<kotor::AreaRoomAudio>& rooms = audio.areaAudio().rooms;
        check(!rooms.empty(), "are_rooms_loaded");
        std::size_t matched = 0;
        for (const kotor::AreaRoomAudio& room : rooms) {
            for (const kotor::LytRoom& lyt : game.scene().rooms) {
                if (lowerName(room.room) == lowerName(lyt.room)) {
                    ++matched;
                    break;
                }
            }
        }
        check(matched == rooms.size(), "are_rooms_match_lyt");
        const kotor::AreaRoomAudio* roomA = rooms.empty() ? nullptr : &rooms.front();
        const kotor::AreaRoomAudio* roomB = nullptr;
        for (const kotor::AreaRoomAudio& room : rooms) {
            if (roomA != nullptr && room.envAudio != roomA->envAudio) {
                roomB = &room;
                break;
            }
        }
        check(roomA != nullptr && roomB != nullptr, "are_rooms_distinct_environments");
        if (roomA != nullptr && roomB != nullptr) {
            std::vector<float> roomMix(4800 * 2);
            audio.setListenerRoom(roomA->room);
            audio.mixer().mix(roomMix.data(), 4800);
            audio.mixer().mix(roomMix.data(), 4800);
            check(audio.mixer().reverbEnvironment() == roomA->envAudio, "room_a_environment");
            audio.setListenerRoom(roomB->room);
            audio.mixer().mix(roomMix.data(), 480);
            check(audio.mixer().reverbFading(), "room_change_crossfades");
            audio.mixer().mix(roomMix.data(), 4800);
            audio.mixer().mix(roomMix.data(), 4800);
            check(!audio.mixer().reverbFading()
                      && audio.mixer().reverbEnvironment() == roomB->envAudio,
                  "room_b_environment");
        }
        const ke::audio::ReverbGateResult reverbGate = ke::audio::runReverbGate();
        for (const std::string& line : reverbGate.lines) {
            logInfo(concat("reverb gate: ", line));
        }
        check(reverbGate.passed, "reverb_gate");
    }

    if (!scriptPath.empty()) {
        std::ifstream scriptFile(scriptPath, std::ios::binary | std::ios::ate);
        std::vector<std::uint8_t> scriptBytes;
        if (scriptFile) {
            const std::streamoff size = scriptFile.tellg();
            scriptFile.seekg(0, std::ios::beg);
            scriptBytes.resize(static_cast<std::size_t>(size));
            if (!scriptBytes.empty()) {
                scriptFile.read(reinterpret_cast<char*>(scriptBytes.data()), size);
            }
        }
        check(!scriptBytes.empty(), "audio_script_loaded");
        check(game.runScriptNcsForTest("audio_script_test", scriptBytes,
                                       game.objectForEntityIndex(0)),
              "audio_script_ran");
        bool played = false;
        for (const std::string& line : game.combatLog()) {
            if (line.find("sound as_el_alert") != std::string::npos) {
                played = true;
            }
        }
        check(played, "audio_script_play_sound");
        check(game.scene().areaAudio.musicDayId == 3, "audio_script_music");
        check(game.scene().areaAudio.ambientDayId == 32, "audio_script_ambient");
        // AmbientSoundSetDayVolume takes the 0..127 byte the area stores (retail
        // 005d5b50 clamps to 0x7f), so 40 is 40/127 of the ambient loop level, which plays in
        // priority group 4 (Volume 95 of 127, 0068ea10).
        check(std::fabs(audio.ambience().ambientLevel()
                        - 95.0f / 127.0f * 40.0f / 127.0f) < 0.005f,
              "audio_script_ambient_volume");
    }

    logInfo(ok ? "audio test: PASS" : "audio test: FAIL");
    return ok ? 0 : 60;
}

int runAnimationTest(GameSession& game, const std::string& scriptPath)
{
    game.setAnimationEnabled(true);
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("animation test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    if (!game.rules().loaded()) {
        logError("animation test: rules tables are not loaded");
        return 50;
    }
    kotor::Install install(game.installPath());
    install.bindModule(game.module());
    install.addPacks();
    const auto loadModel = [&](const std::string& name) -> std::optional<kotor::Mdl> {
        auto mdl = install.find(name, 2002);
        auto mdx = install.find(name, 3008);
        if (!mdl.has_value() || !mdx.has_value()) {
            return std::nullopt;
        }
        try {
            return kotor::Mdl::parse(std::move(*mdl), std::move(*mdx), name + ".mdl");
        } catch (const kotor::FormatError& exception) {
            logError(concat("animation test: ", name, " parse failed: ", exception.what()));
            return std::nullopt;
        }
    };

    const std::optional<kotor::Mdl> bith = loadModel("n_bith");
    check(bith.has_value(), "bith_loaded");
    if (!bith.has_value()) {
        return 51;
    }
    check(bith->animations().size() >= 10, "bith_clip_count");
    check(bith->supermodel() == "S_Male02", "bith_supermodel");
    const std::optional<kotor::Mdl> supermodel = loadModel("S_Male02");
    check(supermodel.has_value(), "bith_supermodel_loaded");
    if (supermodel.has_value()) {
        kotor::Mdl merged = *bith;
        merged.mergeAnimations(*supermodel);
        check(merged.animations().size() >= bith->animations().size(), "supermodel_merge");
    }
    check(std::fabs(bith->animationDuration("pause1") - 3.0f) < 0.01f, "bith_pause1_duration");
    check(std::fabs(bith->animationDuration("walk") - 1.0f) < 0.01f, "bith_walk_duration");
    check(bith->skinnedNodeCount() >= 4, "bith_skin_nodes");
    check(!bith->hasNonPoseControllers(), "no_ik_controllers");
    check(bith->skinBindError() < 0.001f, "bith_skin_bind");

    const std::vector<kotor::MdlMeshTriangle> bind = bith->meshTriangles();
    const std::vector<kotor::MdlMeshTriangle> walk = bith->posedTriangles("walk", 0.5f);
    check(!bind.empty() && bind.size() == walk.size(), "bith_mesh_stable");
    std::size_t moved = 0;
    bool finite = true;
    for (std::size_t i = 0; i < bind.size(); ++i) {
        for (int v = 0; v < 3; ++v) {
            const kotor::Vec3 a = bind[i].v[v].position;
            const kotor::Vec3 b = walk[i].v[v].position;
            finite = finite && std::isfinite(b.x) && std::isfinite(b.y) && std::isfinite(b.z);
            const float dx = a.x - b.x;
            const float dy = a.y - b.y;
            const float dz = a.z - b.z;
            if (std::sqrt(dx * dx + dy * dy + dz * dz) > 0.001f) {
                ++moved;
            }
        }
    }
    check(finite, "bith_pose_finite");
    check(moved > 0, "bith_pose_moves");
    const std::vector<kotor::MdlMeshTriangle> blended =
        bith->blendedTriangles("pause1", 0.0f, "walk", 0.5f, 0.5f);
    check(blended.size() == walk.size(), "blend_mesh");
    bool blendFinite = !blended.empty();
    for (const kotor::MdlMeshTriangle& triangle : blended) {
        for (const kotor::MdlMeshVertex& vertex : triangle.v) {
            blendFinite = blendFinite && std::isfinite(vertex.position.x)
                && std::isfinite(vertex.position.y) && std::isfinite(vertex.position.z);
        }
    }
    check(blendFinite, "blend_finite");
    const kotor::Vec3 rootA = bith->rootMotion("walk", 0.0f);
    const kotor::Vec3 rootB = bith->rootMotion("walk", 0.5f);
    check(std::fabs(rootA.x - rootB.x) < 0.0001f && std::fabs(rootA.y - rootB.y) < 0.0001f
              && std::fabs(rootA.z - rootB.z) < 0.0001f,
          "root_motion_in_place");

    const std::optional<kotor::Mdl> player = loadModel("PFBAM");
    check(player.has_value(), "player_loaded");
    if (player.has_value()) {
        kotor::Mdl mergedPlayer = *player;
        if (const std::optional<kotor::Mdl> female = loadModel("S_Female03");
            female.has_value()) {
            mergedPlayer.mergeAnimations(*female);
        }
        check(mergedPlayer.skinnedNodeCount() > 0, "player_skin_nodes");
        check(mergedPlayer.skinBindError() < 0.001f, "player_skin_bind");
        const std::vector<kotor::MdlMeshTriangle> playerBind = mergedPlayer.meshTriangles();
        const std::vector<kotor::MdlMeshTriangle> playerRun =
            mergedPlayer.posedTriangles("run", 0.3f);
        check(!playerBind.empty() && playerBind.size() == playerRun.size(), "player_mesh_stable");
        float bindLowZ = 1.0e9f;
        float bindHighZ = -1.0e9f;
        float maxMove = 0.0f;
        bool playerFinite = !playerRun.empty();
        for (std::size_t i = 0; i < playerBind.size() && i < playerRun.size(); ++i) {
            for (int v = 0; v < 3; ++v) {
                const kotor::Vec3 a = playerBind[i].v[v].position;
                const kotor::Vec3 b = playerRun[i].v[v].position;
                bindLowZ = std::min(bindLowZ, a.z);
                bindHighZ = std::max(bindHighZ, a.z);
                playerFinite = playerFinite && std::isfinite(b.x) && std::isfinite(b.y)
                    && std::isfinite(b.z);
                maxMove = std::max(maxMove, std::sqrt((a.x - b.x) * (a.x - b.x)
                                                      + (a.y - b.y) * (a.y - b.y)
                                                      + (a.z - b.z) * (a.z - b.z)));
            }
        }
        check(playerFinite, "player_pose_finite");
        check(bindLowZ > -0.15f && bindHighZ < 1.8f, "player_bind_bounds");
        check(maxMove > 0.01f && maxMove < 1.5f, "player_pose_motion");
    }

    const std::optional<kotor::Mdl> bantha = loadModel("c_bantha");
    check(bantha.has_value(), "bantha_loaded");
    if (bantha.has_value()) {
        check(bantha->skinnedNodeCount() >= 3, "bantha_skin_nodes");
        check(bantha->skinBindError() < 0.01f, "bantha_skin_bind");
        const std::vector<kotor::MdlMeshTriangle> posed =
            bantha->posedTriangles("cwalk", 0.5f);
        bool banthaFinite = !posed.empty();
        for (const kotor::MdlMeshTriangle& triangle : posed) {
            for (const kotor::MdlMeshVertex& vertex : triangle.v) {
                banthaFinite = banthaFinite && std::isfinite(vertex.position.x)
                    && std::isfinite(vertex.position.y) && std::isfinite(vertex.position.z);
            }
        }
        check(banthaFinite, "bantha_pose_finite");
    }

    const std::optional<kotor::Mdl> danglyModel = loadModel("c_rakghoul");
    check(danglyModel.has_value(), "dangly_loaded");
    if (danglyModel.has_value()) {
        check(danglyModel->danglyNodeCount() > 0, "dangly_nodes");
        // PartDanglyMesh 00484290: still, the parts hang at rest; a body moving 0.1 m a frame leaves them behind
        // (they move in the model's frame, within displacement x (1 - c / 255)); a jump past 5 m puts them back.
        const kotor::MdlPoseRequest plain;
        const std::vector<kotor::MdlMeshTriangle> restDangly = danglyModel->posedTrianglesFor(plain);
        kotor::DanglyState danglyState;
        kotor::DanglyFeed feed;
        feed.state = &danglyState;
        feed.dt = 0.03f;
        // Turned: 00484290 takes a part whose orientation has no turn (quaternion x, y, z all 0) as unrecorded and
        // re-anchors it each frame, so a body facing exactly 0 would feel no move.
        feed.bearing = 0.5f;
        kotor::MdlPoseRequest swinging;
        swinging.dangly = &feed;
        const auto movedFromRest = [&](const std::vector<kotor::MdlMeshTriangle>& posed, bool& allFinite) {
            std::size_t movedCount = 0;
            for (std::size_t i = 0; i < restDangly.size() && i < posed.size(); ++i) {
                for (int v = 0; v < 3; ++v) {
                    const kotor::Vec3 a = restDangly[i].v[v].position;
                    const kotor::Vec3 b = posed[i].v[v].position;
                    allFinite = allFinite && std::isfinite(b.x) && std::isfinite(b.y)
                                && std::isfinite(b.z);
                    if (std::fabs(a.x - b.x) > 0.0001f || std::fabs(a.y - b.y) > 0.0001f
                        || std::fabs(a.z - b.z) > 0.0001f) {
                        ++movedCount;
                    }
                }
            }
            return movedCount;
        };
        bool danglyFinite = true;
        feed.step = true;
        const std::vector<kotor::MdlMeshTriangle> stillDangly = danglyModel->posedTrianglesFor(swinging);
        check(!restDangly.empty() && stillDangly.size() == restDangly.size(), "dangly_mesh");
        check(movedFromRest(stillDangly, danglyFinite) == 0, "dangly_still_at_rest");
        std::size_t danglyMoved = 0;
        for (int frame = 0; frame < 6; ++frame) {
            feed.origin.x += 0.1f;
            feed.step = true;
            danglyMoved = movedFromRest(danglyModel->posedTrianglesFor(swinging), danglyFinite);
        }
        logInfo(concat("animation test: dangly vertices moved=", danglyMoved));
        check(danglyFinite, "dangly_finite");
        check(danglyMoved > 0, "dangly_lags_a_move");
        feed.origin.x += 10.0f;
        feed.step = true;
        check(movedFromRest(danglyModel->posedTrianglesFor(swinging), danglyFinite) == 0, "dangly_resets_past_5m");
    }

    const std::optional<kotor::Mdl> saberModel = loadModel("w_lghtsbr_001");
    check(saberModel.has_value(), "saber_loaded");
    if (saberModel.has_value()) {
        check(!saberModel->meshTriangles().empty(), "saber_static_geometry");
        check(saberModel->danglyNodeCount() == 0, "saber_no_dangly");
        check(saberModel->skinnedNodeCount() == 0, "saber_no_skin");
    }

    const std::optional<kotor::Mdl> fxModel = loadModel("fx_flame01");
    check(fxModel.has_value(), "fx_loaded");
    if (fxModel.has_value()) {
        check(fxModel->hasNonPoseControllers(), "fx_controllers_present");
        check(fxModel->hasControllerType(76) && fxModel->hasControllerType(80)
                  && fxModel->hasControllerType(84) && fxModel->hasControllerType(88)
                  && fxModel->hasControllerType(380) && fxModel->hasControllerType(392),
              "fx_controller_types");
        check(fxModel->skinnedNodeCount() == 0, "fx_no_skin");
        check(fxModel->hasFxNodes(), "fx_nodes");
        const std::set<std::int32_t> fxTypes = fxModel->fxControllerTypes();
        check(fxTypes.size() >= 30, "fx_controller_catalog");
        check(fxTypes.contains(80) && fxTypes.contains(84) && fxTypes.contains(132)
                  && fxTypes.contains(144) && fxTypes.contains(380)
                  && fxTypes.contains(392),
              "fx_controller_families");

        const auto parameterModel = [&](const kotor::Mdl& model, float time) {
            std::vector<kotor::FxNodeParameters> nodes;
            for (std::size_t ordinal = 0; ordinal < model.fxNodeCount(); ++ordinal) {
                nodes.push_back(model.fxNodeParameters(ordinal, {}, time));
            }
            return nodes;
        };
        const auto hasParameter = [](const std::vector<kotor::FxNodeParameters>& nodes,
                                     std::int32_t type) {
            for (const kotor::FxNodeParameters& node : nodes) {
                if (node.has(type)) {
                    return true;
                }
            }
            return false;
        };
        const std::vector<kotor::FxNodeParameters> fxParams0 = parameterModel(*fxModel, 0.0f);
        const std::vector<kotor::FxNodeParameters> fxParams1 = parameterModel(*fxModel, 1.0f);
        check(fxParams0.size() >= 3, "fx_param_nodes");
        check(fxParams0.size() == fxParams1.size(), "fx_param_node_stable");
        std::set<std::int32_t> modelledTypes;
        std::size_t parameterCount = 0;
        bool parameterFinite = true;
        bool parameterDeterministic = true;
        for (std::size_t n = 0; n < fxParams0.size() && n < fxParams1.size(); ++n) {
            const kotor::FxNodeParameters& a = fxParams0[n];
            const kotor::FxNodeParameters& b = fxParams1[n];
            parameterDeterministic = parameterDeterministic
                && a.nodeId == b.nodeId && a.parameters.size() == b.parameters.size();
            for (std::size_t p = 0; p < a.parameters.size(); ++p) {
                const kotor::FxParameter& pa = a.parameters[p];
                const kotor::FxParameter& pb = b.parameters[p];
                modelledTypes.insert(pa.type);
                ++parameterCount;
                parameterDeterministic = parameterDeterministic && pa.type == pb.type
                    && pa.values.size() == pb.values.size();
                for (float value : pa.values) {
                    parameterFinite = parameterFinite && std::isfinite(value);
                }
                if (p < b.parameters.size()) {
                    for (std::size_t c = 0; c < pa.values.size()
                         && c < pb.values.size(); ++c) {
                        parameterDeterministic = parameterDeterministic
                            && std::fabs(pa.values[c] - pb.values[c]) < 0.0001f;
                    }
                }
            }
        }
        check(parameterFinite, "fx_param_finite");
        check(parameterDeterministic, "fx_param_deterministic");
        check(modelledTypes == fxTypes, "fx_param_all_types");
        check(parameterCount >= 30, "fx_param_count");
        check(hasParameter(fxParams0, 80), "fx_param_80");
        check(hasParameter(fxParams0, 84), "fx_param_84");
        check(hasParameter(fxParams0, 132), "fx_param_132");
        check(hasParameter(fxParams0, 144), "fx_param_144");
        check(hasParameter(fxParams0, 380), "fx_param_380");
        check(hasParameter(fxParams0, 392), "fx_param_392");
        std::size_t remainingFamilies = 0;
        for (const std::int32_t family : fxTypes) {
            if (hasParameter(fxParams0, family)) {
                ++remainingFamilies;
            } else {
                logWarn(concat("animation test: missing FX parameter family ",
                               family));
            }
        }
        check(remainingFamilies == fxTypes.size(), "fx_param_remaining_families");
        bool parameterAlpha = false;
        for (const kotor::FxNodeParameters& node : fxParams0) {
            const kotor::FxParameter* start = node.find(84);
            const kotor::FxParameter* end = node.find(80);
            if (start != nullptr && end != nullptr && start->scalar(0, 0.0f) > 0.0f
                && end->scalar(0, 1.0f) <= start->scalar(0, 0.0f)) {
                parameterAlpha = true;
            }
        }
        check(parameterAlpha, "fx_param_alpha_curve");
    }
    std::size_t sceneAdditive = 0;
    std::size_t sceneAlpha = 0;
    std::size_t sceneOpaque = 0;
    for (const kotor::TextureBatch& batch : game.scene().batches) {
        if (batch.blend == kotor::BlendMode::Additive) {
            ++sceneAdditive;
        } else if (batch.blend == kotor::BlendMode::Alpha) {
            ++sceneAlpha;
        } else {
            ++sceneOpaque;
        }
    }
    logInfo(concat("animation test: blend batches room additive=", sceneAdditive,
                   " alpha=", sceneAlpha, " opaque=", sceneOpaque,
                   " emitters=", game.scene().emitters.size()));
    check(sceneAdditive > 0, "scene_additive_batches");
    check(sceneOpaque > 0, "scene_opaque_batches");
    check(!game.scene().emitters.empty(), "scene_model_emitters");
    const std::optional<kotor::Mdl> roomFx = loadModel("m01aa_01a");
    check(roomFx.has_value(), "room_light_loaded");
    if (roomFx.has_value()) {
        check(roomFx->hasFxNodes(), "room_light_nodes");
        const std::set<std::int32_t> roomTypes = roomFx->fxControllerTypes();
        check(roomTypes.contains(76) && roomTypes.contains(88) && roomTypes.contains(140),
              "room_light_controllers");
        check(roomFx->fxNodeCount() >= 13, "room_light_param_nodes");
        bool roomParameterFinite = true;
        bool roomParameterStable = true;
        std::size_t roomParameterTypes = 0;
        for (std::size_t ordinal = 0; ordinal < roomFx->fxNodeCount(); ++ordinal) {
            const kotor::FxNodeParameters a = roomFx->fxNodeParameters(ordinal, {}, 0.0f);
            const kotor::FxNodeParameters b = roomFx->fxNodeParameters(ordinal, {}, 1.0f);
            roomParameterStable = roomParameterStable
                && a.parameters.size() == b.parameters.size();
            for (const kotor::FxParameter& parameter : a.parameters) {
                ++roomParameterTypes;
                for (float value : parameter.values) {
                    roomParameterFinite = roomParameterFinite && std::isfinite(value);
                }
            }
            for (std::size_t p = 0; p < a.parameters.size() && p < b.parameters.size(); ++p) {
                for (std::size_t c = 0; c < a.parameters[p].values.size()
                     && c < b.parameters[p].values.size(); ++c) {
                    roomParameterStable = roomParameterStable
                        && std::fabs(a.parameters[p].values[c]
                                     - b.parameters[p].values[c]) < 0.0001f;
                }
            }
        }
        check(roomParameterFinite, "room_light_param_finite");
        check(roomParameterStable, "room_light_param_stable");
        check(roomParameterTypes >= 39, "room_light_param_types");
    }

    check(game.rules().animationName(6) == "pause1", "animation_2da_name");
    check(game.rules().animationLooping(6), "animation_2da_loop");

    std::size_t entityIndex = static_cast<std::size_t>(-1);
    std::string defaultAnimation;
    for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
        if (!mesh.animation.empty()) {
            entityIndex = mesh.entity;
            defaultAnimation = mesh.animation;
            break;
        }
    }
    check(entityIndex != static_cast<std::size_t>(-1), "default_animation");
    check(!defaultAnimation.empty(), "default_animation_name");
    std::size_t playbackIndex = entityIndex;
    std::string playbackClip = defaultAnimation;
    for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
        if (mesh.model && mesh.model->animationDuration("pause1") > 0.0f) {
            playbackIndex = mesh.entity;
            playbackClip = "pause1";
            break;
        }
    }
    if (playbackClip == defaultAnimation) {
        for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
            if (mesh.model && mesh.model->animationDuration("walk") > 0.0f) {
                playbackIndex = mesh.entity;
                playbackClip = "walk";
                break;
            }
        }
    }
    if (playbackIndex != static_cast<std::size_t>(-1)) {
        const kotor::EntityMesh* mesh = nullptr;
        for (const kotor::EntityMesh& candidate : game.scene().entityMeshes) {
            if (candidate.entity == playbackIndex) {
                mesh = &candidate;
                break;
            }
        }
        std::vector<kotor::Vec3> beforeVertices;
        if (mesh != nullptr) {
            beforeVertices.reserve(mesh->vertices.size());
            for (const kotor::SceneVertex& vertex : mesh->vertices) {
                beforeVertices.push_back(vertex.position);
            }
            logInfo(concat("animation test: model ", mesh->model ? mesh->model->name() : "(none)",
                           " clip ", playbackClip, " vertices ", mesh->vertices.size(),
                           " animations ", mesh->model ? mesh->model->animations().size() : 0));
        }
        const std::uint32_t revision = game.animationRevision();
        check(game.playAnimation(playbackIndex, playbackClip, true), "play_animation");
        InputState idle;
        for (int i = 0; i < 12; ++i) {
            game.update(0.08f, idle);
        }
        check(game.animationTime(playbackIndex) > 0.0f, "playback_time");
        check(game.animationRevision() > revision, "playback_revision");
        std::size_t movedVertices = 0;
        if (mesh != nullptr && mesh->vertices.size() == beforeVertices.size()) {
            for (std::size_t i = 0; i < mesh->vertices.size(); ++i) {
                const kotor::Vec3 after = mesh->vertices[i].position;
                const kotor::Vec3 old = beforeVertices[i];
                if (std::fabs(after.x - old.x) > 0.0001f
                    || std::fabs(after.y - old.y) > 0.0001f
                    || std::fabs(after.z - old.z) > 0.0001f) {
                    ++movedVertices;
                }
            }
        }
        check(movedVertices > 0, "playback_vertices");
        check(game.animationName(playbackIndex) == playbackClip, "playback_name");
        if (mesh != nullptr && mesh->model) {
            for (const kotor::MdlAnimationInfo& info : mesh->model->animations()) {
                if (info.name == playbackClip || info.transition <= 0.0f) {
                    continue;
                }
                check(game.playAnimation(playbackIndex, info.name, true), "blend_start");
                check(mesh->blendRemaining > 0.0f, "blend_active");
                InputState blendIdle;
                game.update(0.05f, blendIdle);
                check(mesh->blendRemaining < info.transition, "blend_progress");
                for (int i = 0; i < 20; ++i) {
                    game.update(0.08f, blendIdle);
                }
                check(mesh->blendRemaining == 0.0f, "blend_finish");
                break;
            }
        }
    }

    const kotor::EntityMesh* weaponMesh = nullptr;
    std::size_t weaponEntity = static_cast<std::size_t>(-1);
    for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
        if (mesh.attachModel) {
            weaponMesh = &mesh;
            weaponEntity = mesh.entity;
            break;
        }
    }
    check(weaponMesh != nullptr, "weapon_attachment");
    if (weaponMesh != nullptr) {
        check(weaponMesh->attachNode == "rhand" || weaponMesh->attachNode == "lhand",
              "weapon_hand_hook");
        check(weaponMesh->model != nullptr && weaponMesh->attachModel != nullptr,
              "weapon_models");
        bool weaponFinite = !weaponMesh->vertices.empty();
        for (const kotor::SceneVertex& vertex : weaponMesh->vertices) {
            weaponFinite = weaponFinite && std::isfinite(vertex.position.x)
                && std::isfinite(vertex.position.y) && std::isfinite(vertex.position.z);
        }
        check(weaponFinite, "weapon_vertices");
        if (weaponMesh->attachModel) {
            const std::optional<kotor::Mdl::Pose> hand = weaponMesh->attachModel->nodePose(
                weaponMesh->attachNode, weaponMesh->attachAnimation, weaponMesh->attachTime);
            if (hand.has_value() && !weaponMesh->vertices.empty()) {
                kotor::Vec3 centre{};
                for (const kotor::SceneVertex& vertex : weaponMesh->vertices) {
                    centre.x += vertex.position.x;
                    centre.y += vertex.position.y;
                    centre.z += vertex.position.z;
                }
                const float count = static_cast<float>(weaponMesh->vertices.size());
                centre = {centre.x / count, centre.y / count, centre.z / count};
                const float dx = centre.x - hand->translation.x;
                const float dy = centre.y - hand->translation.y;
                const float dz = centre.z - hand->translation.z;
                check(std::sqrt(dx * dx + dy * dy + dz * dz) < 2.0f, "weapon_at_hand");
            }
        }
        std::vector<kotor::Vec3> weaponBefore;
        weaponBefore.reserve(weaponMesh->vertices.size());
        for (const kotor::SceneVertex& vertex : weaponMesh->vertices) {
            weaponBefore.push_back(vertex.position);
        }
        const kotor::EntityMesh* parent = nullptr;
        for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
            if (mesh.entity == weaponEntity && !mesh.attachModel) {
                parent = &mesh;
                break;
            }
        }
        check(parent != nullptr, "weapon_parent");
        if (parent != nullptr && parent->model) {
            const std::string clip = parent->model->animationDuration("pause1") > 0.0f
                ? "pause1" : parent->animation;
            if (!clip.empty()) {
                game.playAnimation(weaponEntity, clip, true);
                InputState idle;
                for (int i = 0; i < 10; ++i) {
                    game.update(0.08f, idle);
                }
                std::size_t weaponMoved = 0;
                if (weaponBefore.size() == weaponMesh->vertices.size()) {
                    for (std::size_t i = 0; i < weaponBefore.size(); ++i) {
                        const kotor::Vec3 after = weaponMesh->vertices[i].position;
                        if (std::fabs(after.x - weaponBefore[i].x) > 0.0001f
                            || std::fabs(after.y - weaponBefore[i].y) > 0.0001f
                            || std::fabs(after.z - weaponBefore[i].z) > 0.0001f) {
                            ++weaponMoved;
                        }
                    }
                }
                check(weaponMoved > 0, "weapon_follows_animation");
            }
        }
    }

    // The follow camera is camerastyle.2da plus the creature's camerahook. Retail measured on
    // Endar Spire and Taris: 3.2 behind, 2.1297 above pmbal's feet, 7 degrees below level, fovy 55.
    {
        const kotor::Scene::CameraStyle& style = game.scene().cameraStyle;
        check(style.viewAngle > 0.0f && style.distance > 0.0f, "camera_style_loaded");
        const SceneCamera follow = game.camera();
        if (const std::size_t led = game.controlledEntity(); led < game.scene().entities.size()
            && !game.scene().entityMeshes.empty()) {
            const kotor::Vec3 at = game.scene().entities[led].position;
            logInfo(concat("animation: follow camera eye height ", follow.eye.z - at.z, " fov ",
                           follow.fovYDegrees, " style ", style.distance, " ", style.pitch, " ", style.height));
            check(std::fabs(follow.fovYDegrees - style.viewAngle) < 0.001f, "camera_follow_fov_from_style");
            check(std::fabs(-std::asin(follow.forward.z) * 180.0f / 3.14159265f - (90.0f - style.pitch)) < 0.01f,
                  "camera_follow_pitch_from_style");
            check(follow.eye.z - at.z > style.height + 1.0f, "camera_follow_above_camerahook");
        }
        // SetCameraFollow 0063f9d0 adds appearance.2da CameraHeightOffset to the hook (00697580): T3-M4's row 2
        // reads 0.5 and Zaalbar's row 9 -0.26; a blank cell adds nothing. Any creature of the module will do.
        std::size_t creature = game.scene().entities.size();
        for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
            if (game.scene().entities[i].kind == kotor::EntityKind::Creature) {
                creature = i;
                break;
            }
        }
        check(creature < game.scene().entities.size(), "camera_follow_creature_found");
        if (creature < game.scene().entities.size()) {
            kotor::Entity& body = game.scene().entities[creature];
            const std::uint32_t saved = body.appearance;
            body.appearance = 2;
            const float t3 = game.cameraFollowHeight(creature);
            body.appearance = 9;
            const float zaalbar = game.cameraFollowHeight(creature);
            body.appearance = 0;
            const float blank = game.cameraFollowHeight(creature);
            body.appearance = saved;
            logInfo(concat("animation: camera follow height t3 ", t3, " zaalbar ", zaalbar, " blank ", blank));
            check(std::fabs(t3 - blank - 0.5f) < 0.001f && std::fabs(zaalbar - blank + 0.26f) < 0.001f,
                  "camera_follow_adds_camera_height_offset");
        }
    }

    check(!game.scene().cameras.empty(), "camera_catalog");
    if (!game.scene().cameras.empty()) {
        const std::uint32_t cameraId = game.scene().cameras.front().id;
        const SceneCamera cinematic = game.cinematicCamera(static_cast<std::int32_t>(cameraId));
        check(cinematic.fovYDegrees > 0.0f
                  && std::isfinite(cinematic.eye.x) && std::isfinite(cinematic.eye.y)
                  && std::isfinite(cinematic.eye.z) && std::isfinite(cinematic.forward.x)
                  && std::isfinite(cinematic.forward.y) && std::isfinite(cinematic.forward.z),
              "camera_math");
        const kotor::CameraDef& definition = game.scene().cameras.front();
        check(definition.fov <= 0.0f || std::fabs(cinematic.fovYDegrees - definition.fov) < 0.01f,
              "camera_static_fov_measured");
        check(std::fabs(cinematic.eye.z - (definition.position.z + definition.height)) < 0.001f,
              "camera_height");
        check(std::fabs(kotor::length(cinematic.forward) - 1.0f) < 0.01f, "camera_forward");
        // A shipped conversation may already be up with its own camera.
        dismissDialogue(game);
        game.setDialogueCameraForTest(static_cast<std::int32_t>(cameraId));
        const SceneCamera applied = game.camera();
        check(std::fabs(applied.eye.x - cinematic.eye.x) < 0.001f
                  && std::fabs(applied.eye.y - cinematic.eye.y) < 0.001f
                  && std::fabs(applied.eye.z - cinematic.eye.z) < 0.001f,
              "dialogue_camera_apply");
        game.endDialogue();
    }
    const auto cameraDlgData = install.find("m01aa_c01", 2029);
    check(cameraDlgData.has_value(), "camera_dialogue");
    if (cameraDlgData.has_value()) {
        try {
            kotor::Gff dlgGff = kotor::Gff::parse(*cameraDlgData, "m01aa_c01.dlg");
            const kotor::Dlg dlg = kotor::Dlg::parse(dlgGff, nullptr, "m01aa_c01.dlg");
            check(dlg.cameraModel == "m01aa_c01_cam", "camera_model");
            std::int32_t animatedValue = -1;
            for (const kotor::DlgEntry& entry : dlg.entries) {
                if (entry.cameraAngle == 4 && entry.cameraAnimation >= 1200) {
                    animatedValue = entry.cameraAnimation;
                    break;
                }
            }
            check(animatedValue >= 0, "camera_animation_field");
            check(game.setDialogueCameraAnimationForTest(dlg.cameraModel, "CUT001W"),
                  "camera_clip_load");
            const SceneCamera frame0 = game.camera();
            check(std::isfinite(frame0.eye.x) && std::isfinite(frame0.eye.y)
                      && std::isfinite(frame0.eye.z)
                      && std::fabs(kotor::length(frame0.forward) - 1.0f) < 0.01f,
                  "camera_clip_pose");
            InputState idle;
            game.update(1.0f, idle);
            const SceneCamera frame1 = game.camera();
            const float dx = frame1.eye.x - frame0.eye.x;
            const float dy = frame1.eye.y - frame0.eye.y;
            const float dz = frame1.eye.z - frame0.eye.z;
            check(std::sqrt(dx * dx + dy * dy + dz * dz) > 0.001f, "camera_clip_advance");
            game.endDialogue();
            for (int angle = 1; angle <= 3; ++angle) {
                const SceneCamera preset = game.presetCamera(
                    angle, 0.35f, 0.1f, {0.0f, 0.0f, 0.0f}, {0.0f, 3.0f, 0.0f});
                check(std::isfinite(preset.eye.x) && std::isfinite(preset.eye.y)
                          && std::isfinite(preset.eye.z)
                          && std::fabs(kotor::length(preset.forward) - 1.0f) < 0.01f,
                      angle == 1 ? "camera_preset_1"
                          : angle == 2 ? "camera_preset_2" : "camera_preset_3");
            }
            // Angle 2, over the other's shoulder. Numbers logged at
            // retail 006bb7b0 with Trask framed and the PC behind: eye 14.834, 20.540, 0.263. Fails
            // on the old preset (no angle 0, side 1 for angle 1 and -30 degrees only for angle 2).
            {
                const kotor::Vec3 trask{16.4923f, 20.2739f, 0.3589f};
                const kotor::Vec3 pc{15.4447f, 20.1241f, 0.3122f};
                const SceneCamera shot = game.presetCamera(2, 0.0f, 0.0f, trask, pc, 2);
                check(std::fabs(shot.eye.x - 14.834f) < 0.002f && std::fabs(shot.eye.y - 20.540f) < 0.002f
                          && std::fabs(shot.eye.z - 0.2632f) < 0.002f && std::fabs(shot.fovYDegrees - 55.0f) < 0.001f,
                      "camera_preset_0_over_the_shoulder");
                const SceneCamera back = game.presetCamera(2, 0.0f, 0.0f, pc, trask, 1);
                check(std::fabs(back.eye.x - 16.9613f) < 0.002f && std::fabs(back.eye.y - 20.8441f) < 0.002f,
                      "camera_swapped_pair_keeps_its_side");
                // Close-ups, measured: Trask framed, side 2, and the PC framed, side 1.
                const SceneCamera closeNpc = game.presetCamera(1, 0.0f, 0.0f, trask, pc, 2);
                const SceneCamera closePc = game.presetCamera(1, 0.0f, 0.0f, pc, trask, 1);
                check(std::fabs(closeNpc.eye.x - 15.832f) < 0.006f && std::fabs(closeNpc.eye.y - 20.437f) < 0.006f
                          && std::fabs(closePc.eye.x - 16.036f) < 0.006f && std::fabs(closePc.eye.y - 20.465f) < 0.006f
                          && std::fabs(closePc.eye.z - 0.272f) < 0.002f,
                      "camera_preset_1_close_up");
                // Two-shot, logged at 006bb7b0: eye 16.193, 18.628.
                const SceneCamera two = game.presetCamera(3, 0.0f, 0.0f, trask, pc, 1);
                check(std::fabs(two.eye.x - 16.1933f) < 0.002f && std::fabs(two.eye.y - 18.6276f) < 0.002f,
                      "camera_preset_3_two_shot");
            }
            bool camVidDefaults = true;
            for (const kotor::DlgEntry& entry : dlg.entries) {
                camVidDefaults = camVidDefaults && entry.camVidEffect <= 0;
            }
            for (const kotor::DlgReply& reply : dlg.replies) {
                camVidDefaults = camVidDefaults && reply.camVidEffect <= 0;
            }
            check(camVidDefaults, "camvid_defaults");
        } catch (const kotor::FormatError&) {
            check(false, "camera_dialogue");
        }
    }
    const auto dlgData = install.find("end_trask01", 2029);
    if (dlgData.has_value()) {
        try {
            kotor::Gff dlgGff = kotor::Gff::parse(*dlgData, "end_trask01.dlg");
            const kotor::Dlg dlg = kotor::Dlg::parse(dlgGff, nullptr, "end_trask01.dlg");
            bool cameraSeen = false;
            for (const kotor::DlgEntry& entry : dlg.entries) {
                cameraSeen = cameraSeen || entry.cameraId >= 0;
            }
            for (const kotor::DlgReply& reply : dlg.replies) {
                cameraSeen = cameraSeen || reply.cameraId >= 0;
            }
            check(cameraSeen, "dlg_camera_field");
        } catch (const kotor::FormatError&) {
            check(false, "dlg_camera_field");
        }
    }

    int camVidDlgs = 0;
    bool camVidNonDefault = false;
    std::map<std::int32_t, int> camVidValues;
    const std::filesystem::path modulesPath = ke::kotor::caseResolve(std::filesystem::path(game.installPath()) / "modules");
    std::error_code directoryError;
    for (const std::filesystem::directory_entry& item :
         std::filesystem::directory_iterator(modulesPath, directoryError)) {
        if (!item.is_regular_file() || item.path().extension() != ".rim") {
            continue;
        }
        try {
            const kotor::Archive archive = kotor::Archive::open(item.path());
            for (const kotor::ArchiveEntry& entry : archive.entries()) {
                if (entry.type != 2029) {
                    continue;
                }
                try {
                    kotor::Gff dlgGff = kotor::Gff::parse(archive.read(entry), entry.resref + ".dlg");
                    const kotor::Dlg dlg = kotor::Dlg::parse(dlgGff, nullptr, entry.resref);
                    ++camVidDlgs;
                    for (const kotor::DlgEntry& dialogueEntry : dlg.entries) {
                        ++camVidValues[dialogueEntry.camVidEffect];
                        camVidNonDefault = camVidNonDefault || dialogueEntry.camVidEffect > 0;
                    }
                    for (const kotor::DlgReply& reply : dlg.replies) {
                        ++camVidValues[reply.camVidEffect];
                        camVidNonDefault = camVidNonDefault || reply.camVidEffect > 0;
                    }
                } catch (const kotor::FormatError&) {
                }
            }
        } catch (const kotor::FormatError&) {
        }
    }
    check(camVidDlgs > 0, "camvid_corpus_dlgs");
    check(!camVidNonDefault, "camvid_corpus_defaults");
    logInfo(concat("animation test: camvid_corpus dlgs=", camVidDlgs,
                   " nonDefault=", camVidNonDefault ? 1 : 0,
                   " values=", camVidValues[-1], "/", camVidValues[0]));

    if (!scriptPath.empty()) {
        std::ifstream scriptFile(scriptPath, std::ios::binary | std::ios::ate);
        std::vector<std::uint8_t> scriptBytes;
        if (scriptFile) {
            const std::streamoff size = scriptFile.tellg();
            scriptFile.seekg(0, std::ios::beg);
            scriptBytes.resize(static_cast<std::size_t>(size));
            if (!scriptBytes.empty()) {
                scriptFile.read(reinterpret_cast<char*>(scriptBytes.data()), size);
            }
        }
        check(!scriptBytes.empty(), "animation_script_loaded");
        std::size_t scriptedEntity = static_cast<std::size_t>(-1);
        for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
            if (mesh.model && mesh.model->animationDuration("pause1") > 0.0f) {
                scriptedEntity = mesh.entity;
                break;
            }
        }
        check(scriptedEntity != static_cast<std::size_t>(-1), "animation_script_target");
        if (scriptedEntity != static_cast<std::size_t>(-1)) {
            game.stopAnimation(scriptedEntity);
            check(game.runScriptNcsForTest("anim_script_test", scriptBytes,
                                           game.objectForEntityIndex(scriptedEntity)),
                  "animation_script_ran");
            check(game.animationName(scriptedEntity) == "pause1", "animation_script_play");
        }
    }

    logInfo(ok ? "animation test: PASS" : "animation test: FAIL");
    return ok ? 0 : 52;
}

int runCombatForceTest(GameSession& game, const std::string& scriptPath)
{
    if (!game.rules().loaded()) {
        logError("combat/force test: rules tables are not loaded");
        return 40;
    }
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("combat force test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };

    CharacterSheet sheet = game.rules().createCharacter(3, 5);
    sheet.maxHp = game.rules().maxHitPoints(3, 5, sheet.con);
    sheet.hp = 20;
    sheet.fp = 400;
    sheet.maxFp = 400;
    sheet.alignment = 50;
    sheet.featPoints = 10;
    sheet.feats.insert(28); // POWER_ATTACK
    sheet.feats.insert(11); // FLURRY
    sheet.feats.insert(29); // POWER_BLAST
    sheet.feats.insert(36); // WEAPON_FOCUS_LIGHTSABER
    sheet.feats.insert(50); // WEAPON_SPEC_LIGHTSABER
    sheet.powers.insert(28); // FORCE_POWER_HEAL
    sheet.powers.insert(35); // FORCE_POWER_LIGHTNING
    sheet.powers.insert(17); // FORCE_POWER_FORCE_ARMOR
    sheet.powers.insert(46); // FORCE_POWER_STUN
    sheet.powers.insert(20); // FORCE_POWER_FORCE_IMMUNITY
    sheet.powers.insert(19); // FORCE_POWER_FORCE_BREACH
    sheet.powers.insert(48); // FORCE_POWER_SUPRESS_FORCE
    sheet.powers.insert(24); // FORCE_POWER_FORCE_SHIELD
    sheet.feats.insert(101); // FORCE_JUMP
    sheet.feats.insert(102); // FORCE_JUMP_ADVANCED
    sheet.feats.insert(103); // FORCE_JUMP_MASTERY
    sheet.feats.insert(97); // FORCE_CAMOFLAGE
    sheet.feats.insert(55); // JEDI_DEFENSE
    sheet.feats.insert(1); // ADVANCED_JEDI_DEFENSE
    sheet.feats.insert(24); // MASTER_JEDI_DEFENSE
    InventoryItem saber = game.rules().makeItem("saber", 8);
    saber.equipped = true;
    sheet.inventory.push_back(saber);
    game.setCharacterForTest(sheet);

    check(game.maxForcePoints() == 400, "jedi_force_points");
    int forcePowerCount = 0;
    for (std::int32_t id = 0; id < 200; ++id) {
        if (game.rules().forcePower(id).has_value()) {
            ++forcePowerCount;
        }
    }
    check(forcePowerCount == 44, "force_catalog_44");
    check(game.rules().featCount() == 125, "feat_catalog_125");
    int rangedEntities = 0;
    for (const kotor::Entity& entity : game.scene().entities) {
        if (entity.ranged) {
            ++rangedEntities;
        }
    }
    check(rangedEntities > 0, "ranged_entities_detected");
    CharacterSheet passive = sheet;
    passive.feats = {7}; // CAUTIOUS
    check(game.rules().skillBonus(passive, "Demolitions") == 1, "caution_1");
    passive.feats.insert(117); // IMPROVED_CAUTION
    check(game.rules().skillBonus(passive, "Stealth") == 2, "caution_2");
    passive.feats.insert(118); // MASTER_CAUTION
    check(game.rules().skillBonus(passive, "Demolitions") == 3, "caution_3");
    passive.feats.insert(10); // EMPATHY
    check(game.rules().skillBonus(passive, "Persuade") == 1, "empathy_1");
    passive.feats.insert(12); // GEAR_HEAD
    check(game.rules().skillBonus(passive, "Repair") == 1, "gear_head_1");
    const std::int32_t baseFort = game.rules().savingThrow(3, 5, 0);
    passive.feats.insert(13); // CONDITIONING
    check(game.rules().savingThrow(passive, 0) == baseFort + 1, "conditioning_1");
    passive.feats.insert(21); // IMPROVED_CONDITIONING
    check(game.rules().savingThrow(passive, 0) == baseFort + 2, "conditioning_2");
    passive.feats.insert(22); // MASTER_CONDITIONING
    check(game.rules().savingThrow(passive, 0) == baseFort + 3, "conditioning_3");
    passive.feats.insert(60); // SNEAK_ATTACK_1D6
    check(game.rules().sneakAttackDice(passive) == 1, "sneak_1");
    passive.feats.insert(61); // SNEAK_ATTACK_2D6
    check(game.rules().sneakAttackDice(passive) == 2, "sneak_2");
    passive.feats.insert(123); // IMPROVED_TOUGHNESS
    check(game.rules().damageReduction(passive) == 2, "damage_reduction_2");
    const std::int32_t baseAc = game.rules().armorClass(passive);
    // retail 004ed1d0 has no feat term for these: Scoundrel's Luck and Jedi Sense are the class
    // columns of acbonus.2da (scd, jdg, jdc, jds), so the feats alone leave Defense as it is.
    for (const std::int32_t feat : {104, 105, 106, 107, 108, 109}) {
        passive.feats.insert(feat);
    }
    check(game.rules().armorClass(passive) == baseAc, "luck_and_sense_feats_add_nothing_004ed1d0");
    const std::int32_t baseDc = game.rules().forcePowerSaveDC(passive);
    passive.feats.insert(88); // FORCE_FOCUS
    check(game.rules().forcePowerSaveDC(passive) == baseDc + 1, "force_focus_1");
    passive.feats.insert(89); // FORCE_FOCUS_ADVANCED
    check(game.rules().forcePowerSaveDC(passive) == baseDc + 2, "force_focus_2");
    passive.feats.insert(90); // FORCE_FOCUS_MASTERY
    check(game.rules().forcePowerSaveDC(passive) == baseDc + 4, "force_focus_4");
    {
        // Retail 004ef6e0: levels + WIS mod + CHA mod + 5 + focus (old: 10 + level/2 + WIS + focus).
        CharacterSheet dcSheet = passive;
        dcSheet.level = 1;
        dcSheet.secondClassId = -1;
        dcSheet.wis = 14;
        dcSheet.cha = 12;
        check(game.rules().forcePowerSaveDC(dcSheet) == 1 + 2 + 1 + 5 + 4, "force_save_dc_retail_004ef6e0");
        dcSheet.level = 10;
        check(game.rules().forcePowerSaveDC(dcSheet) == 10 + 2 + 1 + 5 + 4, "force_save_dc_retail_level10");
    }
    passive.feats.insert(95); // WOOKIE_ENDURANCE
    check(game.rules().damageReduction(passive) == 2, "wookiee_endurance_dr");
    check(game.rules().toughnessBonus(passive) >= 2 * passive.level, "wookiee_endurance_hp");
    CharacterSheet noProf;
    check(!game.rules().canEquip(noProf, game.rules().makeItem("sword", 2)),
          "weapon_proficiency_required");
    check(game.rules().canEquip(sheet, game.rules().makeItem("robe", 35)),
          "jedi_robe_proficiency");
    check(!game.rules().canEquip(sheet, game.rules().makeItem("heavy", 43)),
          "heavy_armor_proficiency_required");
    check(game.rules().canEquip(game.rules().createCharacter(0, 1),
                                game.rules().makeItem("heavy", 43)),
          "soldier_heavy_armor");
    const std::size_t hostile = firstHostile(game);
    check(hostile != static_cast<std::size_t>(-1), "hostile_found");
    if (hostile == static_cast<std::size_t>(-1)) {
        return 41;
    }
    kotor::Entity& target = game.scene().entities[hostile];
    target.hitPoints = 200;
    target.maxHitPoints = 200;
    target.fortSave = -100;
    target.willSave = -100;
    target.refSave = -100;
    target.dead = false;
    target.position = game.position();
    target.position.x += 1.0f;
    const std::uint32_t targetObject = game.objectForEntityIndex(hostile);

    // Force powers run through the cast action and the shipped impact script, as in
    // retail 00514af0 AIActionCastSpell: impact (and the Force point spend) at spells.2da
    // conjtime, the action ends at conjtime + casttime. The old engine path spent the
    // points, applied invented effects and shifted alignment +-2 on the spot.
    const auto runFor = [&](float seconds) {
        InputState idle;
        for (float t = 0.0f; t < seconds; t += 0.02f) {
            game.update(0.02f, idle);
        }
    };
    ScriptApi castApi{game};
    const auto casting = [&]() {
        const ActorState& pcState = castApi.actor(castApi.pc());
        return std::any_of(pcState.queue.begin(), pcState.queue.end(), [](const ActorAction& queued) {
            return queued.kind == ActorActionKind::CastSpell;
        });
    };
    castApi.clearQueue(castApi.pc());
    const std::int32_t fpBefore = game.forcePoints();
    const std::int32_t hpBefore = target.hitPoints;
    const Rules::SpellTimes lightningTimes = game.rules().spellTimes(35);
    check(lightningTimes.conjure == 170 && lightningTimes.cast == 1330, "lightning_spell_times");
    check(game.useForcePower(35, targetObject), "lightning_used");
    check(game.forcePoints() == fpBefore, "lightning_not_instant");
    runFor(0.1f);
    check(game.forcePoints() == fpBefore && target.hitPoints == hpBefore, "lightning_conjuring");
    runFor(0.2f);
    check(game.forcePoints() == fpBefore - 20, "lightning_cost_at_conjtime");
    check(target.hitPoints < hpBefore, "lightning_impact_script_damage");
    check(game.alignment() == 50, "cast_keeps_alignment");
    check(casting(), "cast_action_runs_casttime");
    runFor(1.3f);
    check(!casting(), "cast_action_ends_conj_plus_cast");

    // retail 0059b8a0: forceadjust.2da row goodEvil/10, GoodCost for 'G', EvilCost for 'E',
    // party members only, truncated. Lightning (E, 20), Stun (G, 20), Push (-, 10?).
    check(game.rules().adjustedForceCost(35, 0, true) == 10, "force_cost_dark_evil_power");
    check(game.rules().adjustedForceCost(35, 100, true) == 35, "force_cost_light_evil_power");
    check(game.rules().adjustedForceCost(46, 100, true) == 10, "force_cost_light_good_power");
    check(game.rules().adjustedForceCost(46, 0, true) == 35, "force_cost_dark_good_power");
    check(game.rules().adjustedForceCost(35, 0, false) == 20, "force_cost_npc_flat");
    check(game.rules().adjustedForceCost(35, 55, true) == 20, "force_cost_neutral");

    game.character().hp = 5;
    const std::int32_t hpBeforeHeal = game.character().hp;
    check(game.useForcePower(28, 0), "heal_used");
    runFor(2.0f);
    check(game.character().hp > hpBeforeHeal, "heal_impact_script");
    check(game.alignment() == 50, "heal_keeps_alignment");

    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        if (i != hostile && game.scene().entities[i].hostile) {
            game.scene().entities[i].position.x += 1000.0f;
        }
    }
    target.position = game.position();
    target.position.x += 12.0f;
    game.attackNearestHostile();
    check(game.forceJumpBonus() == 4, "force_jump_bonus");
    const float jumpDx = game.position().x - target.position.x;
    const float jumpDy = game.position().y - target.position.y;
    check(std::sqrt(jumpDx * jumpDx + jumpDy * jumpDy) < 3.0f, "force_jump_closed");
    check(game.rules().jediDefenseBonus(sheet) == 6, "jedi_defense_6");
    check(game.rules().jediDeflects(sheet, 10, 5), "jedi_deflect_yes");
    check(!game.rules().jediDeflects(sheet, 20, 5), "jedi_deflect_no");
    check(game.canStealth(), "force_camouflage_stealth");
    check(game.enterStealth(), "stealth_enter");
    check(game.stealthActive(), "stealth_active");
    InputState stealthInput;
    game.update(0.1f, stealthInput);
    check(game.combatTargetName().empty(), "stealth_no_combat_target");
    game.attackNearestHostile();
    check(!game.stealthActive(), "stealth_broken_by_attack");

    target.ranged = true;
    target.attackBonus = 10;
    target.damageMin = 0;
    target.damageMax = 0;
    bool deflected = false;
    for (int attempt = 0; attempt < 200 && !deflected; ++attempt) {
        game.attackPlayerForTest(hostile);
        deflected = hasEvent(game, "player deflects " + target.tag);
    }
    check(deflected, "jedi_deflect_integration");

    const std::int32_t hpBeforeFeat = game.character().maxHp;
    check(game.useFeat(28, targetObject), "power_attack_used");
    check(game.combatMode() == CombatMode::PowerAttack, "power_attack_mode");
    check(game.useFeat(29, targetObject), "power_blast_used");
    check(game.combatMode() == CombatMode::PowerAttack, "power_blast_mode");
    check(game.useFeat(11, targetObject), "flurry_used");
    check(game.combatMode() == CombatMode::Flurry, "flurry_mode");
    check(game.learnFeat(84), "toughness_learned");
    check(game.character().maxHp > hpBeforeFeat, "toughness_hp");

    if (!scriptPath.empty()) {
        std::ifstream scriptFile(scriptPath, std::ios::binary | std::ios::ate);
        std::vector<std::uint8_t> scriptBytes;
        if (scriptFile) {
            const std::streamoff size = scriptFile.tellg();
            scriptFile.seekg(0, std::ios::beg);
            scriptBytes.resize(static_cast<std::size_t>(size));
            if (!scriptBytes.empty()) {
                scriptFile.read(reinterpret_cast<char*>(scriptBytes.data()), size);
            }
        }
        const std::int32_t fpBeforeScript = game.forcePoints();
        check(!scriptBytes.empty(), "force_script_loaded");
        check(game.runScriptNcsForTest("force_script_test", scriptBytes,
                                       game.scriptWorld().pc), "force_script_ran");
        const auto scriptLocal = [&](const char* name) {
            return game.scriptWorld().localNumber(game.scriptWorld().pc, std::strtol(name, nullptr, 10));
        };
        // A local number is one byte (retail 00543130): a value outside -128..127 is not stored,
        // and what is stored reads back unsigned.
        const auto asLocalByte = [](std::int32_t value) {
            return value < -128 || value > 127 ? 0 : (value & 0xFF);
        };
        check(scriptLocal("0") == 77, "script_alignment_read");
        check(scriptLocal("1") == 1, "script_has_feat");
        check(scriptLocal("2") == 1, "script_has_spell");
        check(scriptLocal("3") == asLocalByte(fpBeforeScript), "script_force_points");
        check(scriptLocal("4") == asLocalByte(game.maxForcePoints()), "script_max_force_points");
        // TalentSpell is TALENT_TYPE_FORCE, 0. retail 00544c70
        check(scriptLocal("5") == 0, "script_talent_type");
        check(scriptLocal("6") == 35, "script_talent_id");
        check(game.combatMode() == CombatMode::PowerAttack, "script_action_feat");
        // The feat queued an attack round on the current combat target ahead of the casts;
        // drop it so the queued casts run inside the window this check gives them.
        std::erase_if(ScriptApi{game}.actor(game.scriptWorld().pc).queue, [](const ActorAction& action) {
            return action.kind == ActorActionKind::Attack;
        });
        runFor(4.0f);
        check(ScriptApi{game}.actor(game.scriptWorld().pc).combat.lastForcePower == 17,
              "script_action_spell");
        // Casting shifts no alignment in retail (ModifyAlignment 005ae610 callers).
        check(game.alignment() == 77, "script_alignment_action");
    }

    {
        // The save round trip of a Force effect on the sheet (the effect itself now comes
        // from the impact script; this only exercises persistence).
        kotor::ActiveEffect armor;
        armor.spellId = 17;
        armor.label = game.rules().powerName(17);
        armor.remaining = 30.0f;
        armor.armorBonus = 5;
        armor.force = true;
        armor.dispellable = true;
        game.character().effects.push_back(armor);
    }
    check(game.hasEffect("FORCE_ARMOR"), "persist_effect_added");
    check(game.hasEffect("FORCE_ARMOR"), "persist_effect_live");
    game.setAlignment(20);
    game.adjustAlignment(5);
    check(game.alignment() == 25, "alignment_adjust");

    const std::filesystem::path temp = std::filesystem::temp_directory_path()
        / "kotor-s11-combat-force";
    std::error_code error;
    std::filesystem::remove_all(temp, error);
    const std::filesystem::path engineSave = temp / "player.txt";
    check(game.save(engineSave), "engine_save");
    GameSession restored(game.installPath(), game.module());
    check(restored.load(engineSave), "engine_load");
    check(restored.alignment() == 25, "alignment_engine_roundtrip");
    check(restored.forcePoints() == game.forcePoints(), "force_engine_roundtrip");
    check(restored.hasEffect("FORCE_ARMOR"), "effect_engine_roundtrip");
    check(restored.forceArmorBonus() > 0, "effect_bonus_engine_roundtrip");

    const std::filesystem::path originalSlot = temp / "000012 - ENGINE";
    auto& pcCombat = ScriptApi{game}.actor(game.scriptWorld().pc).combat;
    pcCombat.min1Hp = true;
    pcCombat.plot = false;
    check(game.saveOriginalSave(originalSlot, "S11 COMBAT"), "original_save");
    const kotor::OriginalSave written = kotor::readOriginalSave(originalSlot);
    check(written.min1Hp && !written.plot, "pc_flags_original_roundtrip");
    check(written.alignment == 25, "alignment_original_roundtrip");
    check(written.forcePoints == game.forcePoints(), "force_original_roundtrip");
    check(!written.effects.empty(), "effect_original_roundtrip");
    check(std::find(written.powers.begin(), written.powers.end(), 35) != written.powers.end(),
          "powers_original_roundtrip");
    check(std::find(written.feats.begin(), written.feats.end(), 28) != written.feats.end(),
          "feats_original_roundtrip");
    GameSession reloaded(game.installPath(), game.module());
    check(reloaded.loadOriginalSave(originalSlot), "original_load");
    check(reloaded.alignment() == 25, "alignment_original_load");
    check(reloaded.character().powers.contains(35), "powers_original_load");
    check(reloaded.character().feats.contains(28), "feats_original_load");
    check(reloaded.hasEffect("FORCE_ARMOR"), "effect_original_load");
    check(reloaded.forceArmorBonus() > 0, "effect_bonus_original_load");
    auto& loadedCombat = ScriptApi{reloaded}.actor(reloaded.scriptWorld().pc).combat;
    check(loadedCombat.min1Hp && !loadedCombat.plot, "pc_flags_original_load");
    loadedCombat.min1Hp = false;
    loadedCombat.plot = true;
    const std::filesystem::path secondSlot = temp / "000013 - ENGINE";
    check(reloaded.saveOriginalSave(secondSlot, "S11 COMBAT FLAGS"), "original_resave");
    const kotor::OriginalSave resaved = kotor::readOriginalSave(secondSlot);
    check(!resaved.min1Hp && resaved.plot, "pc_flags_original_resave");

    logInfo(ok ? "combat force test: PASS" : "combat force test: FAIL");
    return ok ? 0 : 42;
}

// Assembles small NCS fixtures for the world-simulation gate, so the assertions
// run real bytecode through the real VM against shipped data.
class NcsFixture {
public:
    NcsFixture& constInt(std::int32_t value)
    {
        op(0x04, 0x03);
        be32(static_cast<std::uint32_t>(value));
        return *this;
    }
    NcsFixture& constFloat(float value)
    {
        std::uint32_t bits = 0;
        std::memcpy(&bits, &value, sizeof(bits));
        op(0x04, 0x04);
        be32(bits);
        return *this;
    }
    NcsFixture& constString(const std::string& value)
    {
        op(0x04, 0x05);
        code_.push_back(static_cast<std::uint8_t>(value.size() >> 8));
        code_.push_back(static_cast<std::uint8_t>(value.size() & 0xFF));
        code_.insert(code_.end(), value.begin(), value.end());
        return *this;
    }
    NcsFixture& constObject(std::uint32_t value) // 0 is OBJECT_SELF, as compiled.
    {
        op(0x04, 0x06);
        be32(value);
        return *this;
    }
    NcsFixture& action(std::uint16_t id, std::uint8_t argc)
    {
        op(0x05, 0x00);
        code_.push_back(static_cast<std::uint8_t>(id >> 8));
        code_.push_back(static_cast<std::uint8_t>(id & 0xFF));
        code_.push_back(argc);
        return *this;
    }
    NcsFixture& copyTop() // CPTOPSP -4, 4: duplicate the top cell.
    {
        op(0x03, 0x01);
        be32(static_cast<std::uint32_t>(-4));
        code_.push_back(0x00);
        code_.push_back(0x04);
        return *this;
    }
    NcsFixture& returns()
    {
        op(0x20, 0x00);
        return *this;
    }
    NcsFixture& location(kotor::Vec3 at, float facing)
    {
        constFloat(facing).constFloat(at.x).constFloat(at.y).constFloat(at.z);
        return action(215, 2);
    }
    // SetLocalBoolean(OBJECT_SELF, index, TRUE): a flag the checks read back (0..95, World::localBoolean).
    NcsFixture& setFlag(std::int32_t index)
    {
        constInt(1).constInt(index).constObject(0);
        return action(680, 3);
    }
    // A compiled action argument: STORESTATE, a JMP over the body, the body.
    template <typename Body>
    NcsFixture& closure(Body body)
    {
        op(0x2C, 0x10);
        be32(0);
        be32(0);
        const std::size_t jump = code_.size();
        op(0x1D, 0x00);
        be32(0);
        body(*this);
        returns();
        const std::uint32_t distance = static_cast<std::uint32_t>(code_.size() - jump);
        code_[jump + 2] = static_cast<std::uint8_t>(distance >> 24);
        code_[jump + 3] = static_cast<std::uint8_t>(distance >> 16);
        code_[jump + 4] = static_cast<std::uint8_t>(distance >> 8);
        code_[jump + 5] = static_cast<std::uint8_t>(distance);
        return *this;
    }
    std::vector<std::uint8_t> bytes()
    {
        returns();
        const std::string magic = "NCS V1.0";
        std::vector<std::uint8_t> out(magic.begin(), magic.end());
        out.push_back(0x42);
        const std::uint32_t size = static_cast<std::uint32_t>(13 + code_.size());
        for (const int shift : {24, 16, 8, 0}) {
            out.push_back(static_cast<std::uint8_t>(size >> shift));
        }
        out.insert(out.end(), code_.begin(), code_.end());
        return out;
    }

private:
    void op(std::uint8_t code, std::uint8_t qualifier)
    {
        code_.push_back(code);
        code_.push_back(qualifier);
    }
    void be32(std::uint32_t value)
    {
        for (const int shift : {24, 16, 8, 0}) {
            code_.push_back(static_cast<std::uint8_t>(value >> shift));
        }
    }
    std::vector<std::uint8_t> code_;
};

// --family-test <name>: one Wave 2 family gate per name. Each family adds one line.
int runFamilyTest(const std::string& name, GameSession& game)
{
    if (name == "combat") {
        return runCombatFamilyTest(game);
    }
    if (name == "minigame3d") {
        return runMiniGame3DFamilyTest(game);
    }
    if (name == "worldstate") {
        return runWorldStateFamilyTest(game);
    }
    if (name == "items") {
        return runItemsFamilyTest(game);
    }
    if (name == "pathfinding") {
        return runPathfindingFamilyTest(game);
    }
    if (name == "party") {
        return runPartyFamilyTest(game);
    }
    if (name == "objects") {
        return runObjectsFamilyTest(game);
    }
    if (name == "companion") {
        return runCompanionFamilyTest(game);
    }
    if (name == "endgame") {
        return runEndgameFamilyTest(game);
    }
    if (name == "actions") {
        return runRemainingActionsFamilyTest(game);
    }
    if (name == "ui") {
        return runUiFamilyTest(game);
    }
    if (name == "cinema") {
        return runCinemaFamilyTest(game);
    }
    if (name == "audioquality") {
        return runAudioQualityFamilyTest(game);
    }
    if (name == "sfx") {
        return runEffectsFamilyTest(game);
    }
    if (name == "ambience") {
        return runAmbienceFamilyTest(game);
    }
    if (name == "animation") {
        return runAnimationFamilyTest(game);
    }
    if (name == "world3d") {
        return runWorldFamilyTest(game);
    }
    if (name == "worldposes") {
        return runWorldPoseSurvey(game);
    }
    if (name == "worldtextures") {
        return runWorldTextureAudit(game);
    }
    if (name == "textureaudit") {
        return runTextureAudit(game);
    }
    if (name == "materials") {
        return runMaterialFamilyTest(game);
    }
    logError(concat("unknown family test: ", name));
    return 2;
}

int runWorldSimTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("world sim: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const auto tick = [&](float seconds) {
        for (float t = 0.0f; t < seconds; t += 1.0f / 30.0f) {
            game.update(1.0f / 30.0f, InputState{});
        }
    };
    // Flags are SetLocalBoolean bits (0..95); numbers are SetLocalNumber bytes (0..7, -128..127),
    // kept apart as retail's CSWVarTable keeps them (World::localBoolean).
    const auto local = [&](std::uint32_t object, int index) {
        return game.scriptWorld().localBoolean(object, index) != 0 ? 1 : 0;
    };
    const auto number = [&](std::uint32_t object, int index) {
        return game.scriptWorld().localNumber(object, index);
    };
    const auto logged = [&](const char* text) { return scriptLogHas(game, text); };
    const auto flat = [](kotor::Vec3 a, kotor::Vec3 b) {
        return std::hypot(a.x - b.x, a.y - b.y);
    };
    const std::uint32_t pc = game.scriptWorld().pc;
    const std::string startModule = game.module();
    script::Vm dummy({});

    // Exercise the same argument order that the shipped alignment scripts use.
    {
        using script::Value;
        const auto original = game.alignment();
        const auto subject = Value::makeObject(pc);
        const auto set = [&](int value) {
            game.action(750, {{subject}, {Value::makeInt(value)}}, game.scriptWorld(), dummy);
        };
        const auto shift = [&](int direction, int points) {
            game.action(201, {{subject}, {Value::makeInt(direction)}, {Value::makeInt(points)}},
                        game.scriptWorld(), dummy);
        };
        const auto side = [&]() {
            const auto result = game.action(127, {{subject}}, game.scriptWorld(), dummy);
            return result && !result->empty() ? result->front().asInt() : -1;
        };
        set(52);
        shift(3, 12);
        check(game.alignment() == 40 && side() == 3, "alignment_dark_shift");
        shift(2, 1);
        check(side() == 1, "alignment_neutral_low");
        shift(1, 25);
        check(game.alignment() == 50, "alignment_neutral_from_dark");
        shift(2, 9);
        check(side() == 1, "alignment_neutral_high");
        shift(2, 1);
        check(game.alignment() == 60 && side() == 2, "alignment_light_shift");
        shift(1, 25);
        check(game.alignment() == 50, "alignment_neutral_from_light");
        shift(3, 80);
        check(game.alignment() == 0, "alignment_floor");
        shift(2, 120);
        check(game.alignment() == 100, "alignment_cap");
        set(original);
    }

    // ---- EngineStore: the proving family, called the way the VM calls it.
    {
        std::vector<std::vector<script::Value>> args = {
            {script::Value::makeFloat(3.0), script::Value::makeFloat(4.0),
             script::Value::makeFloat(5.0)},
            {script::Value::makeFloat(90.0)}};
        const auto created = game.action(215, args, game.scriptWorld(), dummy);
        check(created.has_value() && created->size() == 1
                  && created->front().type == script::ValueType::Engine
                  && created->front().integer != 0,
              "location_is_engine_value");
        // A failed create is already reported above; read back through an invalid location instead of an empty optional.
        const script::Value location = created.has_value() && !created->empty() ? created->front()
                                                                                : script::Value::makeEngine(0);
        const std::vector<std::vector<script::Value>> read = {{location}};
        const auto position = game.action(223, read, game.scriptWorld(), dummy);
        check(position.has_value() && position->size() == 3 && (*position)[0].asFloat() == 3.0
                  && (*position)[2].asFloat() == 5.0,
              "location_position_read_back");
        const auto facing = game.action(225, read, game.scriptWorld(), dummy);
        check(facing.has_value() && !facing->empty() && facing->front().asFloat() == 90.0, "location_facing_read_back");
        const std::vector<std::vector<script::Value>> invalid = {{script::Value::makeEngine(0)}};
        const auto none = game.action(223, invalid, game.scriptWorld(), dummy);
        check(none.has_value() && !none->empty() && (*none)[0].asFloat() == 0.0, "invalid_location_reads_zero");
    }

    // ---- Parser: gameplay flags on shipped templates.
    {
        std::size_t keyDoors = 0;
        std::size_t lockDc = 0;
        std::size_t plot = 0;
        for (const kotor::Entity& entity : game.scene().entities) {
            keyDoors += entity.kind == kotor::EntityKind::Door && entity.keyRequired ? 1u : 0u;
            lockDc += entity.openLockDC > 0 ? 1u : 0u;
            plot += entity.plot ? 1u : 0u;
        }
        logInfo(concat("world sim: key_doors=", keyDoors, " lock_dc=", lockDc, " plot=", plot));
        check(keyDoors > 0, "utd_key_required_parsed");
        check(lockDc > 0, "open_lock_dc_parsed");
        check(plot > 0, "plot_flag_parsed");
    }

    // ---- Dialogue: a shipped starting link reads a global. k_pend_trask00 passes
    // while End_TraskTalk is 0; setting it must select a different branch.
    const std::size_t trask = game.findEntity("end_trask");
    check(trask != static_cast<std::size_t>(-1), "fixture_trask");
    if (trask == static_cast<std::size_t>(-1)) {
        return 40;
    }
    const auto startEntry = [&]() {
        game.clearTraces();
        const std::size_t before = game.scriptLog().size();
        game.startDialogue(trask);
        std::string entry;
        for (std::size_t i = before; i < game.scriptLog().size(); ++i) {
            if (game.scriptLog()[i].rfind("dialogue start end_trask01", 0) == 0) {
                entry = game.scriptLog()[i];
            }
        }
        game.clearDialogueForTest();
        return entry;
    };
    game.scriptWorld().setGlobal("End_TraskTalk", script::Value::makeInt(0));
    const std::string branchBefore = startEntry();
    game.scriptWorld().setGlobal("End_TraskTalk", script::Value::makeInt(1));
    const std::string branchAfter = startEntry();
    logInfo(concat("world sim: ", branchBefore, " then ", branchAfter));
    check(!branchBefore.empty() && !branchAfter.empty() && branchBefore != branchAfter,
          "start_link_follows_global");
    game.scriptWorld().setGlobal("End_TraskTalk", script::Value::makeInt(0));

    // ---- Dialogue state machine, with fixture conditions on a built DLG.
    game.declareGlobalForTest("WSIM");
    game.declareGlobalForTest("WSIM_LEFT");
    game.declareGlobalForTest("WSIM_EXIT");
    game.addScriptForTest("wsim_cond", NcsFixture().constString("WSIM").action(580, 1).bytes());
    game.addScriptForTest("wsim_entry", NcsFixture().setFlag(21).bytes());
    game.addScriptForTest("wsim_end", NcsFixture().setFlag(22).bytes());
    game.addScriptForTest("wsim_abort", NcsFixture().setFlag(23).bytes());
    {
        kotor::Dlg dlg;
        kotor::DlgEntry first;
        first.text = "first";
        first.script = "wsim_entry";
        first.replies = {0, 1};
        first.repliesActive = {"wsim_cond", ""};
        kotor::DlgEntry gated;
        gated.text = "gated";
        kotor::DlgEntry open;
        open.text = "open";
        dlg.entries = {first, gated, open};
        kotor::DlgReply both;
        both.text = "both";
        both.entries = {1, 2};
        both.entriesActive = {"wsim_cond", ""};
        kotor::DlgReply leave;
        leave.text = "leave";
        dlg.replies = {both, leave};
        dlg.endConversation = "wsim_end";
        dlg.endConversationAbort = "wsim_abort";

        game.scriptWorld().setGlobal("WSIM", script::Value::makeInt(0));
        game.setDialogueForTest(dlg, "wsim", "fixture");
        check(game.dialogue().options.size() == 1 && game.dialogue().options[0].text == "leave",
              "reply_link_filtered_when_false");
        check(local(pc, 21) == 1, "entry_script_ran");
        game.chooseDialogueOption(0);
        check(!game.dialogue().active && local(pc, 22) == 1 && local(pc, 23) == 0,
              "reply_without_links_ends_normally");

        game.scriptWorld().setGlobal("WSIM", script::Value::makeInt(1));
        game.scriptWorld().setLocalBoolean(pc, 21, false);
        game.setDialogueForTest(dlg, "wsim", "fixture");
        check(game.dialogue().options.size() == 2, "reply_link_shown_when_true");
        check(local(pc, 21) == 1, "entry_script_runs_each_time_reached");
        game.chooseDialogueOption(0);
        check(game.dialogue().active && game.dialogue().text == "gated",
              "first_truthy_entry_link_wins");
        game.endDialogue();
        check(!game.dialogue().active && local(pc, 23) == 1, "abort_runs_end_converabort");

        game.scriptWorld().setGlobal("WSIM", script::Value::makeInt(1));
        game.setDialogueForTest(dlg, "wsim", "fixture");
        game.scriptWorld().setGlobal("WSIM", script::Value::makeInt(0));
        game.chooseDialogueOption(0);
        check(game.dialogue().active && game.dialogue().text == "open",
              "false_entry_link_skipped");
        game.clearDialogueForTest();
    }

    // ---- Journal and plot XP from a dialogue node, on the shipped global.jrl and
    // plot.2da. The category and row are ones shipped end_m01aa nodes use.
    {
        constexpr const char* kQuest = "end_attack";
        check(!game.journalEntryText(kQuest, 10).empty()
                  || !game.journalEntryText(kQuest, 1).empty(),
              "global_jrl_loaded");
        const std::int32_t plotAward = game.plotXpForIndex(47, 0.1f);
        logInfo(concat("world sim: plot row 47 at 0.1 = ", plotAward));
        check(plotAward > 0, "plot_2da_loaded");
        kotor::Dlg dlg;
        kotor::DlgEntry node;
        node.text = "node";
        node.quest = kQuest;
        node.hasQuestEntry = true;
        node.questEntry = 20;
        node.plotIndex = 47;
        node.plotXpPercentage = 0.1f;
        dlg.entries = {node};
        const std::int32_t xpBefore = game.character().xp;
        check(game.journalState(kQuest) == 0, "journal_starts_empty");
        game.setDialogueForTest(dlg, "wsim_q", "fixture");
        check(game.journalState(kQuest) == 20, "dialogue_node_sets_journal");
        check(game.character().xp >= xpBefore + plotAward, "dialogue_node_awards_xp");
        game.clearDialogueForTest();
        check(!game.addJournalQuest(kQuest, 10, false) && game.journalState(kQuest) == 20,
              "journal_cannot_go_back_without_override");
        check(game.addJournalQuest(kQuest, 10, true) && game.journalState(kQuest) == 10,
              "journal_override_goes_back");
        const std::int32_t xpGiven = game.character().xp;
        game.givePlotXp("no_such_plot_row", 100);
        check(game.character().xp == xpGiven, "unknown_plot_label_awards_nothing");
    }

    // ---- Action queues: walking blocks what is queued behind it.
    const std::uint32_t npc = game.objectForEntityIndex(trask);
    {
        // The conversations above ran shipped node scripts that queue on Trask, and
        // the module's opening has a timer that starts him talking a few seconds
        // in. Give the assertions below a known empty queue and a quiet clock.
        game.scriptWorld().timers.clear();
        const auto reset = NcsFixture()
                               .constObject(0)
                               .constInt(1)
                               .action(162, 2) // SetCommandable(TRUE, OBJECT_SELF)
                               .action(9, 0)   // ClearAllActions
                               .bytes();
        game.runScriptNcsForTest("wsim_reset", reset, npc);
        check(game.actorQueueSize(npc) == 0, "clear_all_actions_empties_shipped_queue");
        kotor::Vec3 target;
        check(game.findClearView(game.scene().entities[trask].position, 2.5f, target),
              "fixture_walk_target");
        const kotor::Vec3 start = game.actorPosition(npc);
        const auto bytes = NcsFixture()
                               .constInt(0)
                               .location(target, 0.0f)
                               .action(21, 2) // ActionMoveToLocation
                               .closure([](NcsFixture& body) { body.setFlag(7); })
                               .action(294, 1) // ActionDoCommand
                               .constInt(99)
                               .constInt(0)
                               .constObject(0)
                               .action(682, 3) // SetLocalNumber 0: runs now, before anything queued.
                               .bytes();
        check(game.runScriptNcsForTest("wsim_queue", bytes, npc), "queue_script_ran");
        check(game.actorQueueSize(npc) == 2, "move_and_docommand_queued");
        check(local(npc, 7) == 0 && number(npc, 0) == 99, "script_continues_past_queued_actions");
        game.update(1.0f / 30.0f, InputState{});
        check(local(npc, 7) == 0, "docommand_waits_for_move");
        float travelled = 0.0f;
        float atCommand = -1.0f;
        for (int step = 0; step < 900 && atCommand < 0.0f; ++step) {
            game.update(1.0f / 30.0f, InputState{});
            travelled = std::max(travelled, flat(game.actorPosition(npc), start));
            if (local(npc, 7) == 1) {
                atCommand = flat(game.actorPosition(npc), target);
            }
        }
        logInfo(concat("world sim: travelled=", travelled, " at_command=", atCommand));
        check(travelled > 0.5f, "actor_walked");
        check(atCommand >= 0.0f && atCommand < 0.5f, "docommand_ran_after_arrival");
        check(game.actorQueueSize(npc) == 0, "queue_drained");

        // ActionForceMoveToObject(waypoint, 0, 2.5, 30) is how ambient walkers (k_pdan_path_9 and the other WP_<tag>_nn
        // spawn scripts) step along their route, and the script moves on only when GetDistanceToObject2D <= 2.5. A walk
        // that stopped 0.02 short of its planned end left the walker outside the range (2.5168), the script re-issued the
        // same move for ever and the NPC never reached its next waypoint: every ambient NPC stood or paced in place.
        {
            int tried = 0;
            int inside = 0;
            for (const kotor::Entity& wp : game.scene().entities) {
                if (wp.kind != kotor::EntityKind::Waypoint || tried >= 4) {
                    continue;
                }
                const kotor::Vec3 from = game.actorPosition(npc);
                const float away = flat(from, wp.position);
                if (away < 6.0f || away > 40.0f || !game.pathExists(from, wp.position, nullptr)) {
                    continue;
                }
                std::size_t wpIndex = static_cast<std::size_t>(&wp - game.scene().entities.data());
                const std::uint32_t wpObject = game.objectForEntityIndex(wpIndex);
                const auto force = NcsFixture()
                                       .constFloat(30.0f)
                                       .constFloat(2.5f)
                                       .constInt(0)
                                       .constObject(wpObject)
                                       .action(383, 4) // ActionForceMoveToObject
                                       .bytes();
                game.runScriptNcsForTest("wsim_force_walk", force, npc);
                for (int step = 0; step < 1800 && game.actorQueueSize(npc) > 0; ++step) {
                    game.update(1.0f / 30.0f, InputState{});
                }
                const float left = flat(game.actorPosition(npc), wp.position);
                logInfo(concat("world sim: force walk to ", wp.tag, " from ", away, " m ends ", left, " m away"));
                ++tried;
                inside += game.actorQueueSize(npc) == 0 && left <= 2.5f ? 1 : 0;
            }
            check(tried > 0, "force_walk_fixture_waypoints");
            check(inside == tried, "force_walk_ends_inside_its_range");
        }

        // ActionWait blocks the queue, not the script.
        const auto wait = NcsFixture()
                              .constFloat(1.0f)
                              .action(202, 1)
                              .closure([](NcsFixture& body) { body.setFlag(9); })
                              .action(294, 1)
                              .bytes();
        game.runScriptNcsForTest("wsim_wait", wait, npc);
        tick(0.5f);
        check(local(npc, 9) == 0, "wait_blocks_queue");
        tick(0.8f);
        check(local(npc, 9) == 1, "queue_resumes_after_wait");

        // Not commandable: retail drops the queued action (0057cb10).
        const auto locked = NcsFixture()
                                .constObject(0)
                                .constInt(0)
                                .action(162, 2)
                                .closure([](NcsFixture& body) { body.setFlag(10); })
                                .action(294, 1)
                                .constObject(0)
                                .constInt(1)
                                .action(162, 2)
                                .bytes();
        game.runScriptNcsForTest("wsim_locked", locked, npc);
        tick(0.2f);
        check(local(npc, 10) == 0 && game.actorQueueSize(npc) == 0, "not_commandable_drops");

        // ClearAllActions empties a commandable queue, closures included.
        const auto cleared = NcsFixture()
                                 .constFloat(5.0f)
                                 .action(202, 1)
                                 .closure([](NcsFixture& body) { body.setFlag(11); })
                                 .action(294, 1)
                                 .action(9, 0)
                                 .bytes();
        game.runScriptNcsForTest("wsim_cleared", cleared, npc);
        check(game.actorQueueSize(npc) == 0, "clear_all_actions");

        // AssignCommand runs later, on the target, with OBJECT_SELF = target. An
        // engine value captured by the closure arrives intact: the actor jumps to
        // the location the outer script built.
        const kotor::Vec3 home = start;
        const auto assign = NcsFixture()
                                .location(home, 180.0f)
                                .closure([](NcsFixture& body) {
                                    body.setFlag(12).copyTop().action(214, 1);
                                })
                                .constObject(npc)
                                .action(6, 2)
                                .bytes();
        game.runScriptNcsForTest("wsim_assign", assign, pc);
        check(local(npc, 12) == 0 && local(pc, 12) == 0, "assign_is_deferred");
        tick(0.2f);
        check(local(npc, 12) == 1 && local(pc, 12) == 0, "assign_runs_as_target");
        check(flat(game.actorPosition(npc), home) < 0.2f, "engine_value_survives_closure");
        check(flat(game.actorPosition(npc), target) > 0.5f, "jump_moved_actor");
    }

    // ---- Events and ExecuteScript.
    {
        kotor::Entity& entity = game.scene().entities[trask];
        entity.scripts["ScriptUserDefine"] = "wsim_ud";
        game.addScriptForTest("wsim_ud", NcsFixture()
                                             .action(247, 0) // GetUserDefinedEventNumber
                                             .constInt(1)
                                             .constObject(0)
                                             .action(682, 3)
                                             .bytes());
        const auto signal = NcsFixture()
                                .constInt(101) // a number local holds -128..127
                                .action(132, 1) // EventUserDefined
                                .constObject(npc)
                                .action(131, 2) // SignalEvent
                                .bytes();
        game.runScriptNcsForTest("wsim_signal", signal, pc);
        check(number(npc, 1) == 0, "signal_is_deferred");
        tick(0.1f);
        check(number(npc, 1) == 101, "signal_reaches_user_defined_as_target");
        check(logged("hook ScriptUserDefine end_trask -> wsim_ud"), "user_defined_hook_logged");

        game.scene().scripts["Mod_OnUsrDefined"] = "wsim_mod";
        game.addScriptForTest("wsim_mod", NcsFixture().setFlag(14).bytes());
        const auto signalModule = NcsFixture()
                                      .constInt(1)
                                      .action(132, 1)
                                      .action(242, 0) // GetModule
                                      .action(131, 2)
                                      .bytes();
        game.runScriptNcsForTest("wsim_signal_mod", signalModule, pc);
        tick(0.1f);
        check(local(game.moduleObject(), 14) == 1, "module_user_defined_runs_on_module");

        // ExecuteScript runs now, on the target, carries its var, and returning
        // leaves the outer script's OBJECT_SELF alone.
        game.addScriptForTest("wsim_inner", NcsFixture()
                                                .action(565, 0) // GetRunScriptVar
                                                .constInt(2)
                                                .constObject(0)
                                                .action(682, 3)
                                                .bytes());
        const auto outer = NcsFixture()
                               .constInt(77)
                               .action(548, 0) // GetFirstPC: 1 as a constant is OBJECT_INVALID.
                               .constString("wsim_inner")
                               .action(8, 3)
                               .setFlag(16)
                               .bytes();
        game.runScriptNcsForTest("wsim_outer", outer, npc);
        check(number(pc, 2) == 77 && number(npc, 2) == 0, "execute_script_on_target_with_var");
        check(local(npc, 16) == 1 && local(pc, 16) == 0, "nested_run_keeps_outer_self");
        check(game.runScriptVar() == 77, "run_script_var_is_not_restored");
    }

    // ---- Local variables as retail's CSWVarTable keeps them (vm_answers Q8): a boolean and a number of
    // the same index are apart; SetLocalNumber drops a value outside -128..127 and reads -1 back as 255;
    // GetLocalBoolean gives the raw bit (index 5 reads 32). Fails on the old single-key store.
    {
        const auto vars = NcsFixture()
                              .constInt(-1).constInt(5).constObject(0).action(682, 3)  // SetLocalNumber(self, 5, -1)
                              .constInt(1).constInt(5).constObject(0).action(680, 3)   // SetLocalBoolean(self, 5, TRUE)
                              .constInt(200).constInt(6).constObject(0).action(682, 3) // SetLocalNumber(self, 6, 200)
                              .constInt(5).constObject(0).action(679, 2)               // GetLocalBoolean(self, 5)
                              .constInt(7).constObject(0).action(682, 3)               // SetLocalNumber(self, 7, that)
                              .bytes();
        const std::int32_t number6Before = number(npc, 6);
        check(game.runScriptNcsForTest("wsim_vars", vars, npc), "local_vars_script_ran");
        logInfo(concat("world sim: number5=", number(npc, 5), " flag5=", game.scriptWorld().localBoolean(npc, 5),
                       " number6=", number(npc, 6), " number7=", number(npc, 7)));
        check(number(npc, 5) == 255 && local(npc, 5) == 1, "proof_local_boolean_and_number_are_apart");
        check(number(npc, 6) == number6Before, "proof_local_number_drops_values_past_a_byte");
        check(number(npc, 7) == 32, "proof_local_boolean_reads_the_raw_bit");
    }

    // ---- Kill, leave, return.
    const std::size_t hostile = firstHostile(game);
    check(hostile != static_cast<std::size_t>(-1), "fixture_hostile");
    if (hostile == static_cast<std::size_t>(-1)) {
        return 41;
    }
    const std::uint32_t hostileObject = game.objectForEntityIndex(hostile);
    const std::string hostileTemplate = game.scene().entities[hostile].templateResref;
    const std::uint32_t areaBefore = game.areaObject();
    const std::uint32_t trigger = static_cast<std::uint32_t>(game.scene().triggers.size());
    {
        game.scene().entities[hostile].scripts["ScriptDeath"] = "wsim_death";
        game.addScriptForTest("wsim_death", NcsFixture().setFlag(17).bytes());
        const std::int32_t xpBefore = game.character().xp;
        game.damageEntity(hostile, 100000, pc);
        check(game.scene().entities[hostile].dead, "kill_marks_dead");
        const std::int32_t xpAfter = game.character().xp;
        check(xpAfter > xpBefore, "kill_awards_xp");
        game.onCreatureKilled(hostile, pc);
        check(game.character().xp == xpAfter, "second_kill_is_ignored");
        game.flushScriptEvents();
        check(local(hostileObject, 17) == 1, "death_hook_ran_once_as_victim");
    }
    // Object locals, a pending timer, looted items and a created creature all have
    // to come back. The timer is longer than the time spent away.
    game.scriptWorld().setLocalNumber(npc, 3, 42);
    const auto delayed = NcsFixture()
                             .closure([](NcsFixture& body) { body.setFlag(19); })
                             .constFloat(3.0f)
                             .action(7, 2) // DelayCommand
                             .bytes();
    game.runScriptNcsForTest("wsim_delay", delayed, npc);
    const std::size_t entitiesBefore = game.scene().entities.size();
    const auto create = NcsFixture()
                            .constInt(0)
                            .location(game.scene().entities[trask].position, 0.0f)
                            .constString(hostileTemplate)
                            .constInt(1)
                            .action(243, 4) // CreateObject(OBJECT_TYPE_CREATURE, ...)
                            .bytes();
    game.runScriptNcsForTest("wsim_create", create, pc);
    check(game.scene().entities.size() == entitiesBefore + 1, "create_object_spawned");
    const std::uint32_t createdObject = game.objectForEntityIndex(entitiesBefore);
    game.scriptWorld().setLocalNumber(createdObject, 4, 5);

    const std::size_t locker = game.findEntity("end_locker01");
    std::size_t lootBefore = 0;
    if (locker != static_cast<std::size_t>(-1)) {
        game.scene().entities[locker].scripts["OnInvDisturbed"] = "wsim_disturb";
        game.addScriptForTest("wsim_disturb", NcsFixture()
                                                  .action(352, 0) // GetInventoryDisturbType
                                                  .constInt(5)
                                                  .constObject(0)
                                                  .action(682, 3)
                                                  .bytes());
        lootBefore = game.scene().entities[locker].lootItems.size();
        if (lootBefore > 0 && game.openLoot(locker)) {
            game.takeLootItem(0);
            game.flushScriptEvents();
            check(number(game.objectForEntityIndex(locker), 5) == 1, "loot_fires_disturbed");
        }
    }

    game.scene().scripts["Mod_OnClientLeav"] = "wsim_leave";
    game.scene().scripts["OnExit"] = "wsim_exit";
    game.addScriptForTest("wsim_leave", NcsFixture()
                                            .constInt(1)
                                            .constString("WSIM_LEFT")
                                            .action(581, 2)
                                            .bytes());
    game.addScriptForTest("wsim_exit", NcsFixture()
                                           .constInt(1)
                                           .constString("WSIM_EXIT")
                                           .action(581, 2)
                                           .bytes());
    std::string from;
    std::string nextModule;
    check(game.testTransition(from, nextModule) && nextModule != startModule, "left_module");
    logInfo(concat("world sim: ", from, " -> ", nextModule));
    const auto globalValue = [&](const char* name) {
        return game.scriptWorld().getGlobal(name, script::ValueType::Int).asInt();
    };
    check(globalValue("WSIM_LEFT") == 1 && globalValue("WSIM_EXIT") == 1,
          "leave_hooks_ran_before_the_swap");
    check(game.moduleSnapshot(startModule) != nullptr, "snapshot_captured");
    check(local(pc, 21) == 1, "pc_locals_travel_with_the_player");
    tick(0.5f);

    // ---- Arrive at the StartNewModule waypoint.
    std::string waypoint;
    kotor::Vec3 waypointAt;
    for (const kotor::Entity& entity : game.scene().entities) {
        if (entity.kind == kotor::EntityKind::Waypoint && !entity.tag.empty()) {
            waypoint = entity.tag;
            waypointAt = entity.position;
            break;
        }
    }
    check(!waypoint.empty(), "fixture_waypoint");
    const auto travel = [&](const std::string& module, const std::string& wp) {
        NcsFixture script;
        for (int i = 0; i < 6; ++i) {
            script.constString("");
        }
        script.constString(wp).constString(module).action(509, 8);
        game.runScriptNcsForTest("wsim_travel", script.bytes(), pc);
        game.update(1.0f / 30.0f, InputState{});
    };

    travel(startModule, "");
    check(game.module() == startModule, "returned_to_module");
    check(game.scene().entities[hostile].dead, "dead_creature_stays_dead");
    check(game.objectForEntityIndex(hostile) == hostileObject, "object_id_stable_across_return");
    check(game.areaObject() == areaBefore, "area_object_stable_across_return");
    check(game.objectForEntityIndex(trask) == npc, "npc_id_stable_across_return");
    check(number(npc, 3) == 42, "object_local_survives_return");
    check(flat(game.actorPosition(npc), game.scene().entities[trask].position) < 0.01f,
          "actor_position_is_entity_position");
    check(local(hostileObject, 17) == 1, "dead_creature_local_survives");
    check(game.scene().triggers.size() == trigger, "trigger_count_stable");
    bool createdBack = false;
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        if (game.objectForEntityIndex(i) == createdObject) {
            createdBack = true;
            check(number(createdObject, 4) == 5, "created_object_local_survives");
        }
    }
    check(createdBack, "created_object_survives_return");
    if (locker != static_cast<std::size_t>(-1) && lootBefore > 0) {
        check(game.scene().entities[locker].lootItems.size() == lootBefore - 1,
              "looted_item_stays_taken");
    }
    check(local(npc, 19) == 0, "timer_did_not_fire_while_away");
    tick(3.5f);
    check(local(npc, 19) == 1, "pending_timer_fires_after_return");

    travel(nextModule, waypoint);
    check(game.module() == nextModule, "start_new_module_loaded");
    logInfo(concat("world sim: arrived ", game.position().x, ",", game.position().y,
                   " waypoint ", waypoint, " ", waypointAt.x, ",", waypointAt.y));
    check(flat(game.position(), waypointAt) < 0.5f, "start_new_module_uses_waypoint");
    travel(startModule, "");

    // ---- Through a save file. World state round-trips, including a timer.
    {
        const auto timer = NcsFixture()
                               .closure([](NcsFixture& body) { body.setFlag(26); })
                               .constFloat(2.0f)
                               .action(7, 2)
                               .bytes();
        game.addScriptForTest("wsim_save_timer", timer);
        game.runScript("wsim_save_timer", npc);
        check(!game.scriptWorld().timers.empty(), "timer_pending_at_save");
        // A queued ActionDoCommand waits behind ActionWait. Unlike DelayCommand
        // it has no timer in the world, so test both owners independently.
        const auto queue = NcsFixture()
                               .constFloat(1.5f).action(202, 1)
                               .closure([](NcsFixture& body) { body.setFlag(27); }).action(294, 1)
                               .constFloat(1.0f).action(202, 1)
                               .closure([](NcsFixture& body) { body.setFlag(28); }).action(294, 1)
                               .bytes();
        game.addScriptForTest("wsim_save_queue", queue);
        for (const auto owner : {pc, npc}) {
            ScriptApi{game}.clearQueue(owner);
            game.scriptWorld().setLocalBoolean(owner, 27, false);
            game.scriptWorld().setLocalBoolean(owner, 28, false);
            game.runScript("wsim_save_queue", owner);
            check(ScriptApi{game}.actor(owner).queue.size() == 4, "queue_pending_at_save");
        }
        tick(0.5f);
        const double worldTime = game.scriptWorld().time;
        const std::filesystem::path path =
            std::filesystem::temp_directory_path() / "kotor_engine_world_sim.save";
        const auto savedDice = game.character().hitDice;
        const auto savedMaximum = game.playerMaxHp();
        const auto savedHealth = game.playerHp();
        check(game.save(path), "saved");
        // A missing closure makes the replacement unusable. The old checkpoint
        // must still restore both original queues from disk.
        ActorAction invalidCommand;
        invalidCommand.kind = ActorActionKind::DoCommand;
        ScriptApi{game}.actor(pc).queue.push_back(invalidCommand);
        check(!game.save(path), "refuses_unbound_command");
        ScriptApi{game}.clearQueue(pc);
        ScriptApi{game}.clearQueue(npc);
        // Change the world so a load has something to undo.
        game.scriptWorld().setLocalNumber(npc, 3, 1);
        game.scriptWorld().setLocalBoolean(pc, 21, false);
        game.character().hitDice = {1, 1, 1};
        game.character().maxHp = 3;
        check(game.load(path), "loaded");
        check(game.character().hitDice == savedDice && game.playerMaxHp() == savedMaximum
                  && game.character().maxHp == savedMaximum && game.character().hp == savedHealth,
              "checkpoint_restores_player_hp_and_hit_dice");
        check(game.module() == startModule, "save_module");
        check(game.scene().entities[hostile].dead, "save_keeps_dead");
        check(game.objectForEntityIndex(hostile) == hostileObject, "save_keeps_object_id");
        check(number(npc, 3) == 42, "save_keeps_object_local");
        check(local(pc, 21) == 1, "save_keeps_pc_local");
        check(std::fabs(game.scriptWorld().time - worldTime) < 0.01, "save_keeps_world_time");
        check(game.moduleSnapshot(nextModule) != nullptr, "save_keeps_other_module");
        check(local(npc, 26) == 0, "saved_timer_has_not_fired");
        for (const auto owner : {pc, npc}) {
            const auto& pending = ScriptApi{game}.actor(owner).queue;
            check(pending.size() == 4 && pending.front().kind == ActorActionKind::Wait
                      && std::fabs(pending.front().remaining - 1.0f) < 0.1f, "saved_queue_retains_wait");
        }
        tick(0.5f);
        check(!local(pc, 27) && !local(npc, 27), "saved_commands_still_waiting");
        tick(0.75f);
        check(local(pc, 27) && local(npc, 27) && !local(pc, 28) && !local(npc, 28),
              "saved_commands_run_in_order");
        tick(1.25f);
        check(local(pc, 28) && local(npc, 28), "saved_commands_finish");
        check(local(npc, 26) == 1, "saved_timer_fires_after_load");
        std::filesystem::remove(path);

        // Older saves still load.
        const std::filesystem::path oldPath =
            std::filesystem::temp_directory_path() / "kotor_engine_world_sim_old.save";
        {
            std::ofstream old(oldPath, std::ios::binary | std::ios::trunc);
            old << "schema=kotor.engine.player/3\nmodule=" << startModule << "\nhp=10\n";
        }
        check(game.load(oldPath), "old_schema_loads");
        check(game.moduleSnapshot(nextModule) == nullptr, "old_schema_has_no_snapshots");
        std::filesystem::remove(oldPath);
    }

    if (!ok) {
        const std::vector<std::string>& lines = game.scriptLog();
        for (std::size_t i = lines.size() > 80 ? lines.size() - 80 : 0; i < lines.size(); ++i) {
            logInfo(concat("world sim: log ", lines[i]));
        }
    }
    logInfo(ok ? "world sim: PASS" : "world sim: FAIL");
    return ok ? 0 : 42;
}

int runDelayedTest(GameSession& game, const std::string& path)
{
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    if (!file) {
        logError(concat("delayed test: cannot open ", path));
        return 30;
    }
    const std::streamoff size = file.tellg();
    file.seekg(0, std::ios::beg);
    std::vector<std::uint8_t> bytes(static_cast<std::size_t>(size));
    if (!bytes.empty() && !file.read(reinterpret_cast<char*>(bytes.data()), size)) {
        logError("delayed test: short read");
        return 31;
    }
    const std::uint32_t self = game.scriptWorld().pc;
    bool ok = game.runScriptNcsForTest("delay_test", bytes, self);
    const auto local = [&](const char* name) {
        return game.scriptWorld().getLocal(self, name, script::ValueType::Int).asInt();
    };
    // ACT_202 queues and returns (00545800): the statements after ActionWait run
    // immediately, and only the action queue waits.
    ok = ok && local("0") == 1 && local("1") == 0 && local("2") == 0
        && local("5") == 1 && local("6") == 2;
    logInfo(concat("delayed test: immediate local0=", local("0"),
                   " local1=", local("1"), " local2=", local("2"),
                   " local5=", local("5"), " local6=", local("6")));
    InputState idle;
    for (int i = 0; i < 12; ++i) {
        game.update(0.08f, idle);
    }
    const std::uint32_t carth = game.objectForTag("Carth");
    const auto carthLocal = [&](const char* name) {
        return carth == script::kObjectInvalid
            ? -1
            : static_cast<int>(game.scriptWorld().getLocal(
                  carth, name, script::ValueType::Int).asInt());
    };
    ok = ok && local("1") == 0 && local("2") == 7 && carthLocal("3") == 9
        && local("4") == 0;
    logInfo(concat("delayed test: after_1s local1=", local("1"),
                   " local2=", local("2"), " carth3=", carthLocal("3"),
                   " local4=", local("4")));
    for (int i = 0; i < 20; ++i) {
        game.update(0.08f, idle);
    }
    ok = ok && local("1") == 42 && local("4") == 99 && local("6") == 2;
    logInfo(concat("delayed test: after_2.5s local1=", local("1"),
                   " local4=", local("4"), " local6=", local("6"),
                   " timers=", game.scriptWorld().timers.size(),
                   " queued=", game.scriptWorld().actionQueue.size()));

    // Real shipped script: k_pend_time01 schedules a 10 s user-defined event.
    game.runScript("k_pend_time01", self);
    logInfo(concat("delayed test: shipped timers_after_script=",
                   game.scriptWorld().timers.size(),
                   " functors_after_script=", game.scriptWorld().functors.size()));
    for (int i = 0; i < 140; ++i) {
        game.update(0.08f, idle);
    }
    bool shippedFunctor = false;
    bool shippedRan = false;
    for (const std::string& line : game.scriptLog()) {
        if (line.find("k_pend_time01") != std::string::npos) {
            shippedRan = true;
            logInfo(concat("delayed test: shipped log ", line));
        }
        if (line.find("functor ") != std::string::npos) {
            logInfo(concat("delayed test: functor log ", line));
        }
        if (line.find("functor DelayCommand status=returned") != std::string::npos) {
            shippedFunctor = true;
        }
    }
    ok = ok && shippedRan && shippedFunctor;
    logInfo(concat("delayed test: shipped_k_pend_time01 ran=", shippedRan ? 1 : 0,
                   " functor=", shippedFunctor ? 1 : 0,
                   " -> ", ok ? "PASS" : "FAIL"));
    return ok ? 0 : 32;
}

int runOriginalSaveCreate(const Options& options)
{
    const std::string installPath = resolveInstallPath(options);
    const std::string module = options.module.empty() ? "end_m01aa" : options.module;
    const std::filesystem::path out = options.originalSaveCreate;
    try {
        GameSession game(installPath, module);
        game.character().name = "S9 Create";
        game.character().inventory.clear();
        game.addInventoryItem("g_w_vbroshort01", 1, 1, 100);
        game.addJournalEntry("s9_create_plot", 1);
        game.giveXp(1000);
        std::error_code error;
        std::filesystem::remove_all(out, error);
        if (!game.saveOriginalSave(out, "S9 CREATE")) {
            logError("original save create: write FAIL");
            return 20;
        }
        const ke::kotor::OriginalSave written = ke::kotor::readOriginalSave(out);
        bool ok = written.module == module
            && written.inventory.size() == 1
            && written.journal.count("s9_create_plot") == 1
            && written.pcName == "S9 Create";
        GameSession reloaded(installPath, module);
        const bool reloadedOk = reloaded.loadOriginalSave(out);
        ok = ok && reloadedOk
            && reloaded.inventory().size() == 1
            && reloaded.journalState("s9_create_plot") == 1;
        const ke::kotor::OriginalSaveCheck check = ke::kotor::checkOriginalSave(out);
        ok = ok && check.ok;
        logInfo(concat("original save create: path=", out.string(),
                       " module=", written.module,
                       " inventory=", written.inventory.size(),
                       " journal=", written.journal.size(),
                       " reload=", reloadedOk ? 1 : 0,
                       " -> ", ok ? "PASS" : "FAIL"));
        for (const std::string& message : check.errors) {
            logInfo(concat("  original save create check: ", message));
        }
        return ok ? 0 : 21;
    } catch (const std::exception& exception) {
        logError(concat("original save create failed: ", exception.what()));
        return 22;
    }
}

int runOriginalSaveGate(const Options& options)
{
    const std::string sourceFolder = !options.originalSaveLoad.empty()
        ? options.originalSaveLoad
        : options.originalSaveRoundtrip;
    const std::string installPath = resolveInstallPath(options);
    try {
        const ke::kotor::OriginalSave source = ke::kotor::readOriginalSave(sourceFolder);
        logInfo(concat("original save source: module=", source.module, " area=", source.area,
                       " pc=", source.pcName, " gold=", source.gold,
                       " inventory=", source.inventory.size(),
                       " journal=", source.journal.size(),
                       " globals=", source.globals.size(),
                       " objects=", source.objects.size()));
        GameSession game(installPath, source.module);
        if (!game.loadOriginalSave(sourceFolder)) {
            logError("original save load: FAIL");
            return 10;
        }
        std::size_t runtimeGlobals = 0;
        std::size_t locationGlobals = 0;
        for (const ke::kotor::SavedGlobal& value : source.globals) {
            if (value.type == ke::kotor::SavedGlobal::Type::Location) {
                ++locationGlobals;
            } else {
                ++runtimeGlobals;
            }
        }
        bool ok = game.module() == source.module;
        ok = ok && game.gold() == source.gold;
        ok = ok && game.inventory().size() == source.inventory.size();
        ok = ok && game.journal().size() == source.journal.size();
        ok = ok && game.scriptWorld().globals.size() == runtimeGlobals;
        ok = ok && game.companions().size() == source.partyTags.size();
        const float dx = game.position().x - source.position.x;
        const float dy = game.position().y - source.position.y;
        const float dz = game.position().z - source.position.z;
        ok = ok && (dx * dx + dy * dy + dz * dz) < 1.0f;
        logInfo(concat("original save load: module=", game.module(),
                       " gold=", game.gold(),
                       " inventory=", game.inventory().size(),
                       " journal=", game.journal().size(),
                       " globals=", game.scriptWorld().globals.size(),
                       " locations=", locationGlobals,
                       " companions=", game.companions().size(),
                       " position=", game.position().x, ",", game.position().y, ",",
                       game.position().z, " -> ", ok ? "PASS" : "FAIL"));
        if (!ok) {
            return 11;
        }
        if (options.originalSaveRoundtrip.empty()) {
            if (!options.savePath.empty()) {
                // Exercise the engine checkpoint format independently of the retail writer.
                // A reordered GIT can otherwise corrupt entity indices on a later revisit.
                if (!game.save(options.savePath) || !game.load(options.savePath)) {
                    logError("original save checkpoint: save or reload failed");
                    return 12;
                }
                const auto* snapshot = game.moduleSnapshot(source.module);
                if (game.module() != source.module || snapshot == nullptr || !snapshot->baseGit
                    || *snapshot->baseGit != source.gitBytes) {
                    logError("original save checkpoint: lost module object list");
                    return 12;
                }
                logInfo("original save checkpoint: module object list preserved");
            }
            return 0;
        }

        // Values the writer must carry exactly: a negative global number (retail keeps a signed
        // byte, 00529680 / 00529240), an item's NewItem bit (0055ccd0 / 0055fcd0) and the area's
        // explored map words (GIT "AreaMap", 005061d0 / 00505da0).
        std::string negativeGlobal;
        for (const ke::kotor::SavedGlobal& value : source.globals) {
            if (value.type == ke::kotor::SavedGlobal::Type::Number) {
                negativeGlobal = value.name;
                break;
            }
        }
        if (!negativeGlobal.empty()) {
            game.scriptWorld().globals[negativeGlobal] = script::Value::makeInt(-5);
        }
        std::size_t newItemIndex = game.inventory().size();
        for (std::size_t i = 0; i < game.inventory().size(); ++i) {
            if (game.inventory()[i].object != 0 && !game.inventory()[i].equipped) {
                game.clearNewItems();
                game.markNewItem(game.inventory()[i].object);
                newItemIndex = i;
                break;
            }
        }

        std::filesystem::path out = options.originalSaveOut;
        if (out.empty()) {
            out = std::filesystem::temp_directory_path() / "kotor-engine-s9-save";
        }
        std::error_code error;
        std::filesystem::remove_all(out, error);
        if (!game.saveOriginalSave(out, source.saveName)) {
            logError("original save write: FAIL");
            return 12;
        }
        const ke::kotor::OriginalSaveCheck check = ke::kotor::checkOriginalSave(out);
        logInfo(concat("original save write: path=", out.string(),
                       " errors=", check.errors.size(), " warnings=", check.warnings.size(),
                       " -> ", check.ok ? "PASS" : "FAIL"));
        for (const std::string& message : check.errors) {
            logInfo(concat("  original save check: ", message));
        }
        if (!check.ok) {
            return 13;
        }
        const ke::kotor::OriginalSave written = ke::kotor::readOriginalSave(out);
        bool roundtrip = written.module == source.module
            && written.area == source.area
            && written.areaName == source.areaName
            && written.timePlayed >= source.timePlayed
            && written.gold == source.gold
            && written.inventory.size() == source.inventory.size()
            && written.journal.size() == source.journal.size()
            && written.globals.size() == source.globals.size()
            && written.partyTags.size() == source.partyTags.size()
            && written.pcName == source.pcName;
        const float wx = written.position.x - source.position.x;
        const float wy = written.position.y - source.position.y;
        const float wz = written.position.z - source.position.z;
        roundtrip = roundtrip && (wx * wx + wy * wy + wz * wz) < 1.0f;

        GameSession reloaded(installPath, source.module);
        const bool reloadedOk = reloaded.loadOriginalSave(out);
        roundtrip = roundtrip && reloadedOk
            && reloaded.gold() == source.gold
            && reloaded.inventory().size() == source.inventory.size()
            && reloaded.journal().size() == source.journal.size()
            && reloaded.companions().size() == source.partyTags.size();
        bool negativeKept = negativeGlobal.empty();
        for (const ke::kotor::SavedGlobal& value : written.globals) {
            if (value.type == ke::kotor::SavedGlobal::Type::Number && value.name == negativeGlobal) {
                negativeKept = value.number == -5;
            }
        }
        if (!negativeGlobal.empty()) {
            const auto found = reloaded.scriptWorld().globals.find(negativeGlobal);
            negativeKept = negativeKept && found != reloaded.scriptWorld().globals.end() && found->second.integer == -5;
        }
        std::size_t newItemsWritten = 0;
        for (const ke::kotor::SavedInventoryItem& item : written.inventory) {
            newItemsWritten += item.newItem ? 1u : 0u;
        }
        const bool newItemKept = newItemIndex == game.inventory().size()
            || (newItemsWritten == 1 && newItemIndex < written.inventory.size() && written.inventory[newItemIndex].newItem
                && newItemIndex < reloaded.inventory().size()
                && reloaded.isNewItem(reloaded.inventory()[newItemIndex].object));
        // Every explored bit of the save survives (the session may explore more around the player
        // after the load, as retail does, so the written map can only gain bits).
        bool areaMapKept = !source.areaMap.present;
        if (source.areaMap.present && written.areaMap.present && written.areaMap.resX == source.areaMap.resX
            && written.areaMap.resY == source.areaMap.resY
            && written.areaMap.words.size() == source.areaMap.words.size()) {
            areaMapKept = true;
            for (std::size_t i = 0; i < source.areaMap.words.size(); ++i) {
                areaMapKept = areaMapKept && (written.areaMap.words[i] & source.areaMap.words[i]) == source.areaMap.words[i];
            }
        }
        // GLOBALVARS keeps retail's field sizes (005299b0): booleans count/8 + 1, a fixed 0x960 location blob.
        const bool globalLayoutKept = written.globalBooleanBytes == source.globalBooleanBytes
            && written.globalNumberBytes == source.globalNumberBytes
            && written.globalLocationBytes == source.globalLocationBytes && written.globalLocationBytes == 0x960u;
        // Retail 00555790 writes each item's PropertiesList, ChanceAppear included (100 in every shipped UTI).
        std::size_t sourceProperties = 0;
        std::size_t writtenProperties = 0;
        bool chanceAppearKept = true;
        for (const ke::kotor::SavedInventoryItem& item : source.inventory) {
            sourceProperties += item.properties.size();
        }
        for (const ke::kotor::SavedInventoryItem& item : written.inventory) {
            writtenProperties += item.properties.size();
            for (const ke::kotor::ItemTemplate::Property& property : item.properties) {
                chanceAppearKept = chanceAppearKept && property.chanceAppear == 100;
            }
        }
        const bool propertiesKept = chanceAppearKept && (sourceProperties == 0 || writtenProperties > 0);
        logInfo(concat("original save roundtrip item properties: source=", sourceProperties,
                       " written=", writtenProperties, " chance_appear_100=", chanceAppearKept ? 1 : 0,
                       " kept=", propertiesKept ? 1 : 0));
        // PT_TUT_WND_SHOWN: the tutorial windows the save has shown survive the load and the write
        // (00564eaa / 005661df), so a window retail already showed is not shown again.
        const bool tutorialsKept = written.tutorialShown == source.tutorialShown;
        int tutorialBits = 0;
        for (const std::uint8_t byte : source.tutorialShown) {
            tutorialBits += std::popcount(static_cast<unsigned>(byte));
        }
        logInfo(concat("original save roundtrip tutorials shown: source_bits=", tutorialBits, " kept=", tutorialsKept ? 1 : 0));
        roundtrip = roundtrip && negativeKept && newItemKept && areaMapKept && globalLayoutKept && propertiesKept
            && tutorialsKept;
        logInfo(concat("original save roundtrip globals layout: source=", source.globalBooleanBytes, "/",
                       source.globalNumberBytes, "/", source.globalLocationBytes, " written=", written.globalBooleanBytes,
                       "/", written.globalNumberBytes, "/", written.globalLocationBytes, " kept=",
                       globalLayoutKept ? 1 : 0));
        logInfo(concat("original save roundtrip values: negative_global=", negativeGlobal, " kept=", negativeKept ? 1 : 0,
                       " new_items_written=", newItemsWritten, " new_item_kept=", newItemKept ? 1 : 0,
                       " area_map source=", source.areaMap.present ? 1 : 0, " written=", written.areaMap.present ? 1 : 0,
                       " source_res=", source.areaMap.resX, "x", source.areaMap.resY, " source_words=",
                       source.areaMap.words.size(), " written_res=", written.areaMap.resX, "x", written.areaMap.resY,
                       " words=", written.areaMap.words.size(), " kept=", areaMapKept ? 1 : 0));
        logInfo(concat("original save roundtrip: module=", written.module,
                       " gold=", written.gold,
                       " inventory=", written.inventory.size(),
                       " journal=", written.journal.size(),
                       " globals=", written.globals.size(),
                       " companions=", reloaded.companions().size(),
                       " reload=", reloadedOk ? 1 : 0,
                       " -> ", roundtrip ? "PASS" : "FAIL"));
        return roundtrip ? 0 : 14;
    } catch (const std::exception& exception) {
        logError(concat("original save gate failed: ", exception.what()));
        return 15;
    }
}


} // namespace app_detail
} // namespace ke
