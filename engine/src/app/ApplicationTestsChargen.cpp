#include "kotor/CaseFs.h"
#include "app/ApplicationInternal.h"

namespace ke {
namespace app_detail {

namespace {

std::string jsonEscape(const std::string& value)
{
    std::string out;
    out.reserve(value.size());
    for (const char raw : value) {
        const unsigned char ch = static_cast<unsigned char>(raw);
        switch (ch) {
        case '"': out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\n': out += "\\n"; break;
        case '\r': out += "\\r"; break;
        case '\t': out += "\\t"; break;
        default:
            if (ch < 0x20) {
                char buffer[7] = {};
                std::snprintf(buffer, sizeof(buffer), "\\u%04x", ch);
                out += buffer;
            } else {
                out += static_cast<char>(ch);
            }
            break;
        }
    }
    return out;
}

} // namespace

int runChargenTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("chargen: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    Chargen chargen(game.rules());
    check(chargen.classCount() == 3, "class_count");
    check(chargen.selectClass(1), "select_scout");
    check(chargen.classId() == 1, "class_id");
    check(chargen.pointsRemaining() == 30, "points_start");
    for (int i = 0; i < 2; ++i) {
        check(chargen.adjustAttribute(0, 1), "str_plus");
        check(chargen.adjustAttribute(1, 1), "dex_plus");
        check(chargen.adjustAttribute(2, 1), "con_plus");
    }
    check(chargen.adjustAttribute(3, 1), "int_plus");
    check(chargen.attribute(0) == 10 && chargen.attribute(1) == 10
              && chargen.attribute(2) == 10 && chargen.attribute(3) == 9,
          "attributes");
    check(chargen.pointsRemaining() == 23, "points_spent");

    // Recommended (the abilities, skills and feats steps): each base class's own row of the shipped
    // tables. The class rows of classes.2da are full spends of the 30 points, so the proof is that the
    // pool lands on 0; the skills and feats then use their pools within the caps.
    for (int classId = 0; classId < chargen.classCount(); ++classId) {
        Chargen recommended(game.rules());
        check(recommended.selectClass(classId), "recommended_select_class");
        const std::array<std::int32_t, 6> wanted = game.rules().recommendedAbilities(classId);
        check(recommended.applyRecommended(Chargen::Step::Abilities), "recommended_abilities_apply");
        bool same = true;
        for (int i = 0; i < 6; ++i) {
            same = same && recommended.attribute(i) == wanted[static_cast<std::size_t>(i)];
        }
        check(same && recommended.pointsRemaining() == 0, "recommended_abilities_spend_all_30_points");
        check(recommended.applyRecommended(Chargen::Step::Skills), "recommended_skills_apply");
        int ranks = 0;
        bool withinCaps = true;
        for (int i = 0; i < game.rules().skillCount(); ++i) {
            ranks += recommended.skillRank(i);
            withinCaps = withinCaps && recommended.skillRank(i) <= recommended.skillRankCap(i);
        }
        check(ranks > 0 && withinCaps && recommended.skillPointsRemaining() >= 0, "recommended_skills_spend_points");
        check(recommended.applyRecommended(Chargen::Step::Feats), "recommended_feats_apply");
        check(recommended.featPointsRemaining() >= 0 && recommended.featPointsRemaining() < 2, "recommended_feats_fill_the_pool");
    }
    check(!chargen.applyRecommended(Chargen::Step::Portrait), "recommended_only_where_the_screen_has_it");

    int awareness = -1;
    for (int i = 0; i < game.rules().skillCount(); ++i) {
        if (game.rules().skillName(i) == "Awareness") {
            awareness = i;
            break;
        }
    }
    check(awareness >= 0, "skill_awareness");
    for (int i = 0; i < 4 && awareness >= 0; ++i) {
        check(chargen.adjustSkill(awareness, 1), "skill_plus");
    }
    check(awareness >= 0 && chargen.skillRank(awareness) == 4, "skill_rank");
    check(chargen.skillPointsRemaining() >= 0, "skill_points");

    const std::vector<std::int32_t> feats = chargen.availableFeats();
    check(!feats.empty(), "feat_choices");
    std::int32_t chosenFeat = -1;
    if (!feats.empty()) {
        chosenFeat = feats.front();
        check(chargen.toggleFeat(chosenFeat), "feat_select");
        check(chargen.featSelected(chosenFeat), "feat_selected");
    }
    check(game.rules().portraitCount() > 0, "portrait_table");
    if (game.rules().portraitCount() > 0) {
        chargen.cyclePortrait(1);
        check(chargen.portraitIndex() == 1, "portrait_cycle");
    }
    chargen.setName("Revan");
    check(chargen.name() == "REVAN", "name_upper");

    const CharacterSheet sheet = chargen.build();
    check(sheet.classId == 1, "sheet_class");
    check(sheet.name == "REVAN", "sheet_name");
    check(sheet.str == 10 && sheet.dex == 10 && sheet.con == 10
              && sheet.intel == 9, "sheet_attributes");
    check(sheet.maxHp == game.rules().maxHitPoints(1, 1, 10), "sheet_hp");
    check(awareness >= 0
              && sheet.skills.at("Awareness") == 4, "sheet_skill");
    check(chosenFeat < 0 || sheet.feats.contains(chosenFeat), "sheet_feat");

    game.applyCharacter(sheet);
    check(game.character().name == "REVAN", "applied_name");
    check(game.character().classId == 1, "applied_class");
    game.setPlayerAppearance(static_cast<std::uint32_t>(std::max(0, chargen.appearanceId())),
                                     chargen.name());
    game.setThirdPerson(true);
    check(game.playerEntity() != static_cast<std::size_t>(-1), "player_entity");
    check(!game.scene().entityMeshes.empty(), "player_mesh");

    const std::filesystem::path temp = std::filesystem::temp_directory_path()
        / "kotor-s14-chargen";
    std::error_code error;
    std::filesystem::remove_all(temp, error);
    const std::filesystem::path savePath = temp / "player.txt";
    check(game.save(savePath), "save");
    GameSession restored(game.installPath(), game.module());
    check(restored.load(savePath), "load");
    check(restored.character().name == "REVAN", "loaded_name");
    check(restored.character().classId == 1, "loaded_class");
    check(restored.character().str == 10, "loaded_str");
    check(restored.character().skills.contains("Awareness")
              && restored.character().skills.at("Awareness") == 4, "loaded_skill");

    const std::int32_t oldLevel = game.character().level;
    game.giveXp(game.rules().xpForLevel(2) + 1);
    game.applyLevelUp(); // the level-up screen takes the level (005af480 only raises the XP)
    check(game.character().level == oldLevel + 1, "level_up");
    check(game.character().skillPoints > 0, "level_skill_points");
    check(game.character().featPoints > 0, "level_feat_points");
    const auto skillBefore = game.character().skills.find("Awareness");
    const std::int32_t rankBefore = skillBefore != game.character().skills.end()
        ? skillBefore->second : 0;
    check(game.spendSkillPoint("Awareness"), "spend_skill");
    check(game.character().skills.at("Awareness") == rankBefore + 1, "skill_spent");
    game.giveXp(game.rules().xpForLevel(4) + 1);
    game.applyLevelUp();
    check(game.character().level >= 4, "level_four");
    check(game.character().attributePoints > 0, "attribute_points");
    const std::int32_t strBefore = game.character().str;
    check(game.spendAttributePoint(0), "spend_attribute");
    check(game.character().str == strBefore + 1, "attribute_spent");

    {
        // Retail 006dc3c0 builds the chargen bodies with body variation 2 / texture 1 (the class clothes); the old
        // preview left classsel and portcust on the row's bare model. 006100f0: the sheet camera rides charrec_light's
        // camerahook; the retail sheet frames at alignment 10, 50 and 90 (cs_al10, cs_before, cs_al90) keep one framing.
        ChargenPreview preview(game.install(), game.rules());
        check(chargenBodyVariant() == kotor::BodyVariant{2, 1}, "chargen_body_clothes");
        preview.showClassSelection(game.rules(), chargen);
        check(preview.bodyVariant() == chargenBodyVariant() && preview.entityForTag("3D_MODEL1") >= 0, "classsel_dressed");
        const std::int32_t headAppearance = preview.appearanceForTag("3D_MODEL3");
        preview.showHead(headAppearance, 0);
        check(preview.bodyVariant() == chargenBodyVariant(), "portcust_dressed");
        preview.showSheet(headAppearance, chargenBodyVariant(), 50);
        const float neutral = preview.sheetCamera().eye.z;
        std::size_t smoke = 0;
        for (const kotor::EmitterInstance& emitter : preview.scene().emitters) {
            smoke += emitter.particles.size();
        }
        logInfo(concat("chargen: sheet smoke particles at open ", smoke));
        check(smoke > 50, "sheet_smoke_at_open"); // the hub and the sheet open on smoke, not a black box
        preview.showSheet(headAppearance, chargenBodyVariant(), 0);
        const float dark = preview.sheetCamera().eye.z;
        preview.showSheet(headAppearance, chargenBodyVariant(), 100);
        const float light = preview.sheetCamera().eye.z;
        logInfo(concat("chargen: sheet eye z dark ", dark, " neutral ", neutral, " light ", light));
        // 006100f0 attaches the camera to the hook the clip keys: evil 2.3 m above align11, good 0.77 m below it.
        check(dark > neutral + 2.0f && light < neutral - 0.7f, "sheet_camera_follows_keyed_hook");
        // 006100f0 / 0049f4f0: the camera rides the room hook (align11 keys it at -0.817) raised by the body's own
        // CAMERAHOOK height (006974d0; 1.5 to 1.7 m on the player bodies), not the old fixed 1.767.
        logInfo(concat("chargen: sheet raise ", preview.sheetRaise(), " eye z ", neutral));
        check(preview.sheetRaise() > 1.4f && preview.sheetRaise() < 1.75f && std::abs(neutral - (preview.sheetRaise() - 0.817f)) < 0.01f,
              "sheet_camera_raised_by_body_camerahook");
        preview.showSheet(headAppearance, chargenBodyVariant(), 50, "T3M4");
        check(preview.sheetHook() == "camerahookt", "sheet_hook_t3m4");
    }

    logInfo(ok ? "chargen: PASS" : "chargen: FAIL");
    return ok ? 0 : 73;
}

int runCampaignTest(GameSession& base, const std::string& fixtureDirectory)
{
    bool ok = true;
    const auto check = [&](bool condition, const std::string& label) {
        logInfo(concat("campaign: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    check(runPlaythrough(base) == 0, "endar_spire");

    const std::filesystem::path root(fixtureDirectory);
    std::vector<std::filesystem::path> folders;
    std::error_code error;
    if (std::filesystem::is_directory(root, error)) {
        for (const std::filesystem::directory_entry& entry :
             std::filesystem::directory_iterator(root, error)) {
            if (entry.is_directory()
                && std::filesystem::is_regular_file(entry.path() / "SAVEGAME.sav")) {
                folders.push_back(entry.path());
            }
        }
    }
    std::sort(folders.begin(), folders.end());
    check(folders.size() >= 4, "save_acts");
    std::size_t acts = 0;
    for (const std::filesystem::path& folder : folders) {
        const std::string name = folder.filename().string();
        try {
            const kotor::OriginalSave source = kotor::readOriginalSave(folder);
            GameSession game(base.installPath(), source.module);
            if (!game.loadOriginalSave(folder)) {
                check(false, "load_" + name);
                continue;
            }
            for (int frame = 0; frame < 600; ++frame) {
                game.update(1.0f / 60.0f, InputState{});
            }
            check(game.module() == source.module, "module_" + name);
            check(game.elapsedSeconds() > 9.0f, "clock_" + name);
            check(game.playerHp() > 0, "alive_" + name);
            check(!game.scene().entities.empty(), "entities_" + name);
            check(game.scene().warnings.empty(), "warnings_" + name);
            if (game.journalSize() > 0 || source.journal.empty()) {
                check(true, "journal_" + name);
            } else {
                check(false, "journal_" + name);
            }
            ++acts;
        } catch (const std::exception& exception) {
            check(false, "exception_" + name);
            logWarn(concat("campaign: ", name, ": ", exception.what()));
        }
    }
    check(acts >= 4, "acts_ran");

    for (const char* module : {"danm14aa", "kas_m22aa", "manm26aa", "korr_m33aa"}) {
        try {
            GameSession game(base.installPath(), module);
            for (int frame = 0; frame < 120; ++frame) {
                game.update(1.0f / 60.0f, InputState{});
            }
            check(!game.scene().entities.empty(), std::string("anchor_") + module);
        } catch (const std::exception& exception) {
            check(false, std::string("anchor_") + module);
            logWarn(concat("campaign: ", module, ": ", exception.what()));
        }
    }

    logInfo(ok ? "campaign: PASS" : "campaign: FAIL");
    return ok ? 0 : 74;
}

namespace {

// Tiny NCS builder for the chargen gate (same encoding the objects gate uses).
class ChargenNcs {
public:
    ChargenNcs& constObject(std::uint32_t value)
    {
        op(0x04, 0x06);
        be32(value);
        return *this;
    }
    ChargenNcs& constString(const std::string& value)
    {
        op(0x04, 0x05);
        code_.push_back(static_cast<std::uint8_t>(value.size() >> 8));
        code_.push_back(static_cast<std::uint8_t>(value.size() & 0xFF));
        code_.insert(code_.end(), value.begin(), value.end());
        return *this;
    }
    ChargenNcs& action(std::uint16_t id, std::uint8_t argc)
    {
        op(0x05, 0x00);
        code_.push_back(static_cast<std::uint8_t>(id >> 8));
        code_.push_back(static_cast<std::uint8_t>(id & 0xFF));
        code_.push_back(argc);
        return *this;
    }
    std::vector<std::uint8_t> bytes()
    {
        op(0x20, 0x00); // RETN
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

} // namespace

// GetGender(PC) (action 358) run through the script VM with the PC as self.
int chargenVmGender(GameSession& game)
{
    ChargenNcs script;
    // Object constant 0 is OBJECT_SELF (the PC here); the PC's own id is 1, which the VM
    // reads as OBJECT_INVALID in a compiled script.
    script.constObject(0).action(358, 1);
    script.constString("chargen_gender_out").action(581, 2); // SetGlobalNumber
    game.declareGlobalForTest("chargen_gender_out");
    game.scriptWorld().setGlobal("chargen_gender_out", script::Value::makeInt(-999));
    const bool ran = game.runScriptNcsForTest("chargen_gender", script.bytes(),
                                              game.scriptWorld().pc);
    if (!ran && !game.scriptLog().empty()) {
        logWarn(concat("chargen_gui: vm gender script: ", game.scriptLog().back()));
    }
    return static_cast<int>(game.scriptWorld()
                                .getGlobal("chargen_gender_out", script::ValueType::Int)
                                .asInt());
}

// Runs the shipped opening conversation (m01aa_c01) and returns the entries shown. The
// conversation branches on GetGender through the shipped k_pend_male / k_pend_female
// condition scripts (entries 6/5 for the small-body start, 11/10 for the medium one).
std::vector<std::uint32_t> chargenOpeningEntries(GameSession& game)
{
    std::vector<std::uint32_t> entries;
    ScriptApi api{game};
    if (!api.startConversation(game.scriptWorld().pc, "m01aa_c01")) {
        return entries;
    }
    for (int step = 0; step < 40 && game.dialogue().active; ++step) {
        if (entries.empty() || entries.back() != game.dialogue().entry) {
            entries.push_back(game.dialogue().entry);
        }
        if (!game.dialogue().options.empty()) {
            game.chooseDialogueOption(0);
        } else {
            game.update(0.5f, InputState{});
        }
    }
    return entries;
}

int runChargenGuiTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const std::string& label) {
        logInfo(concat("chargen_gui: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    kotor::Install install(game.installPath());
    install.bindModule(game.module());
    install.addPacks();
    GuiSystem gui(install);
    ChargenGuiState state(game.rules());
    PortraitImages portraits(game.install());
    check(gui.open("classsel") && gui.screenName() == "classsel", "classsel_open");
    // Real pointer events: move, press and release over the control centre, the way
    // the window loop feeds GuiSystem; the action then goes to the chargen flow.
    const auto click = [&](const std::string& tag) {
        const kotor::GuiScreen* screen = gui.screen();
        const kotor::GuiControl* hit = nullptr;
        std::function<void(const kotor::GuiControl&)> search = [&](const kotor::GuiControl& c) {
            if (hit == nullptr && c.tag == tag) {
                hit = &c;
            }
            for (const kotor::GuiControl& child : c.children) {
                search(child);
            }
        };
        if (screen != nullptr) {
            for (const kotor::GuiControl& control : screen->controls) {
                search(control);
            }
        }
        if (hit == nullptr) {
            return false;
        }
        const float x = static_cast<float>(hit->extent.left + hit->extent.width / 2);
        const float y = static_cast<float>(hit->extent.top + hit->extent.height / 2);
        gui.pointerMove(x, y);
        gui.pointerDown(x, y);
        const bool released = gui.pointerUp(x, y);
        if (!released || gui.lastAction().empty()) {
            return false;
        }
        const std::string action = gui.lastAction();
        gui.clearActions();
        return handleChargenGuiAction(action, state, gui, game);
    };
    const auto act = [&](const std::string& tag) {
        return handleChargenGuiAction(tag, state, gui, game);
    };

    // Paired frame cg_class: the focused slot names gender and class, LBL_DESC gives its line. Hovering
    // the third slot moves the focus. Fails on a binding that does not run at this step.
    {
        const auto& text = game.localization().tlk();
        bindChargenScreen(gui, state, game);
        check(gui.state("LBL_DESC").text == text.text(32109), "classsel_desc_first_slot");
        check(gui.state("LBL_CLASS").text.find(game.rules().className(Chargen::slotClass(0))) != std::string::npos,
              "classsel_class_first_slot");
        const kotor::GuiControl* third = gui.control("BTN_SEL3");
        check(third != nullptr, "classsel_third_slot_exists");
        if (third != nullptr) {
            gui.pointerMove(static_cast<float>(third->extent.left + third->extent.width / 2),
                            static_cast<float>(third->extent.top + third->extent.height / 2));
            bindChargenScreen(gui, state, game);
            check(state.classFocus == 2 && gui.state("LBL_DESC").text == text.text(32111), "classsel_hover_moves_focus");
            gui.pointerMove(-10.0f, -10.0f);
        }
    }
    // The six classsel buttons: class and gender per slot (retail 006dc3c0).
    {
        const int expectedClass[6] = {2, 1, 0, 0, 1, 2};
        const int expectedGender[6] = {0, 0, 0, 1, 1, 1};
        for (int slot = 0; slot < 6; ++slot) {
            check(click("BTN_SEL" + std::to_string(slot + 1)),
                  "slot_click_" + std::to_string(slot + 1));
            check(state.chargen.classId() == expectedClass[slot]
                      && state.chargen.gender() == expectedGender[slot],
                  "slot_class_gender_" + std::to_string(slot + 1));
            const std::vector<std::int32_t> rows =
                game.rules().pcPortraitRows(state.chargen.gender());
            check(!rows.empty() && game.rules().portraitRow(rows.front()).sex
                      == expectedGender[slot], "slot_portrait_sex_" + std::to_string(slot + 1));
            check(act("BTN_BACK") && state.step == 0 && gui.screenName() == "classsel",
                  "slot_back_" + std::to_string(slot + 1));
        }
    }

    check(click("BTN_SEL2"), "select_scout");
    check(state.chargen.classId() == 1 && state.chargen.gender() == 0, "class_id");
    // Retail 006eb420: the class opens MAINCG with Quick or Custom (QORCPNL laid in at 322,87), not the
    // portrait screen. Quick's help is up, the scores blank; the old flow fails here.
    check(state.step == kChargenHub && state.hubPanel == kHubChoice && gui.screenName() == "maincg_qorcpnl",
          "hub_after_class");
    bindChargenScreen(gui, state, game);
    check(gui.control("QUICK_CHAR_BTN") != nullptr && gui.control("QUICK_CHAR_BTN")->extent.left == 322 + 17
              && gui.control("MAIN_TITLE_LBL") != nullptr,
          "hub_composite_places_sub_panel");
    check(!gui.state("PORTRAIT_LBL").fill.empty() && gui.state("STR_AB_LBL").text.empty()
              && gui.state("LB_DESC").items.size() == 1
              && gui.state("LB_DESC").items[0].text == game.localization().tlk().text(241),
          "hub_choice_contents");
    // Quick: QUICKPNL's show applies the class template (006effd0) and MAINCG shows it (006eac30).
    check(act("QUICK_CHAR_BTN") && state.hubPanel == kHubQuick && gui.screenName() == "maincg_quickpnl",
          "hub_quick_opens");
    bindChargenScreen(gui, state, game);
    check(state.chargen.pointsRemaining() == 0 && gui.state("DEX_AB_LBL").text == std::to_string(state.chargen.attribute(1))
              && !gui.state("LBL_DEF").text.empty() && gui.state("LBL_1").marked && !gui.state("LBL_2").marked,
          "hub_quick_template_shown");
    check(act("BTN_STEPNAME2") && gui.screenName() == "maincg_quickpnl", "hub_quick_name_locked");
    check(act("BTN_BACK") && state.hubPanel == kHubChoice && state.chargen.pointsRemaining() == 30,
          "hub_quick_back_resets");
    check(act("CUST_CHAR_BTN") && state.hubPanel == kHubCustom && gui.screenName() == "maincg_custpnl"
              && state.customStep == 0,
          "hub_custom_opens");
    // CUSTPNL's LBL_NUMn carry their numbers in the file (TEXT "1".."6"); retail never sets them (006ef730).
    bindChargenScreen(gui, state, game);
    {
        const kotor::GuiControl* number = gui.control("LBL_NUM2");
        const GuiControlState shown = gui.state("LBL_NUM2");
        logInfo(concat("chargen_gui: LBL_NUM2 file text '", number != nullptr ? number->text : std::string("<none>"),
                       "' strref ", number != nullptr ? number->strref : 0u, " state text ", shown.hasText, " '",
                       shown.text, "' visible ", shown.visible));
        // The painter prefers a strref over TEXT: the file's 0xFFFFFFFF must survive loading (it read as 0x80000000).
        check(number != nullptr && shown.visible && number->strref == 0xFFFFFFFFu
                  && (shown.hasText ? shown.text : number->text) == "2",
              "hub_custom_numbers");
    }
    check(act("BTN_STEPNAME3") && gui.screenName() == "maincg_custpnl", "hub_custom_skills_locked");
    check(act("BTN_STEPNAME1") && state.step == 1 && gui.screenName() == "portcust", "portrait_screen");

    // Portrait control: the texture is the portraits.2da row's art, and cycling changes it.
    std::optional<kotor::TwoDa> portraitTable;
    if (auto data = install.find("portraits", 2017); data.has_value()) {
        portraitTable = kotor::TwoDa::parse(std::move(*data), "portraits");
    }
    check(portraitTable.has_value(), "portraits_table");
    const PortraitInfo first = state.chargen.portrait();
    check(first.row >= 0 && first.sex == 0, "portrait_row_male");
    std::string expectedResref;
    if (portraitTable.has_value() && first.row >= 0) {
        expectedResref = portraitTable->cell(portraitTable->rowLabel(
                                                 static_cast<std::size_t>(first.row)),
                                             "baseresref");
    }
    check(!expectedResref.empty() && first.resref == expectedResref, "portrait_matches_2da");
    const std::uint64_t firstDigest = portraits.digest(first.resref);
    const kotor::Image* firstImage = portraits.image(first.resref);
    check(firstImage != nullptr && firstImage->width >= 32 && firstImage->height >= 32
              && firstDigest != 0, "portrait_texture_decoded");
    check(act("BTN_ARRR"), "portrait_right");
    check(state.chargen.portraitIndex() == 1, "portrait_index");
    const PortraitInfo second = state.chargen.portrait();
    check(second.row != first.row && second.row >= 0, "portrait_row_changed");
    const std::uint64_t secondDigest = portraits.digest(second.resref);
    check(secondDigest != 0 && secondDigest != firstDigest, "portrait_art_changes");
    // The arrows cycle only this gender's rows, wrapping at the ends.
    const std::int32_t listSize = state.chargen.portraitListSize();
    check(listSize > 1 && listSize == static_cast<std::int32_t>(
                                          game.rules().pcPortraitRows(0).size()), "portrait_list");
    check(act("BTN_ARRL") && act("BTN_ARRL") && state.chargen.portraitIndex() == listSize - 1,
          "portrait_wraps");
    check(act("BTN_ARRR") && state.chargen.portraitIndex() == 0, "portrait_wraps_back");
    // Alignment art: the row's dark-side variants replace the base art below 41.
    if (!first.darkVariants[3].empty()) {
        const std::string dark = game.rules().portraitResrefFor(first, 5);
        check(dark == first.darkVariants[3] && portraits.digest(dark) != 0
                  && portraits.digest(dark) != firstDigest, "portrait_dark_variant");
        check(game.rules().portraitResrefFor(first, 50) == first.resref,
              "portrait_neutral_art");
    }
    // The body follows the portrait row and the class column (Scout = AppearanceNumber).
    check(state.chargen.appearanceId() == static_cast<std::int32_t>(first.appearance),
          "appearance_scout_column");
    check(game.rules().portraitAppearance(first.row, 0)
              == static_cast<std::int32_t>(first.appearanceLarge)
              && game.rules().portraitAppearance(first.row, 2)
                  == static_cast<std::int32_t>(first.appearanceSmall)
              && first.appearanceLarge != first.appearance
              && first.appearanceSmall != first.appearance, "appearance_class_columns");

    check(act("BTN_BACK") && state.step == kChargenHub && state.customStep == 0, "portrait_back_to_hub");
    check(act("BTN_BACK") && state.hubPanel == kHubChoice, "hub_back_to_choice");
    check(act("BTN_BACK") && state.step == 0 && gui.screenName() == "classsel", "back_to_class");
    check(click("BTN_SEL2") && act("CUST_CHAR_BTN") && act("BTN_STEPNAME1"), "reselect_scout");
    check(act("BTN_ACCEPT") && state.step == kChargenHub && state.customStep == 1, "portrait_accept");
    check(act("BTN_STEPNAME2"), "hub_attributes");
    check(state.step == 2 && gui.screenName() == "abchrgen", "abilities_screen");
    check(act("STR_PLUS_BTN") && act("STR_PLUS_BTN"), "strength_plus");
    check(state.chargen.attribute(0) == 10, "strength_value");
    // 006f70e0: the first row focused at open, its cost (1 below 14) and modifier ("-" for 0) shown, and the
    // label over the help keeps the file's "Description". Fails on the old screen, which hid both boxes.
    bindChargenScreen(gui, state, game);
    check(gui.state("COST_POINTS_LBL").visible && gui.state("COST_POINTS_LBL").text == "1"
              && gui.state("LBL_ABILITY_MOD").visible && gui.state("LBL_ABILITY_MOD").text == "-"
              && gui.state("SUB_TITLE_LBL").text == game.localization().tlk().text(209)
              && gui.state("DESC_LBL").text == game.localization().tlk().text(217)
              && !gui.state("LB_DESC").items.empty(),
          "abilities_cost_modifier_shown");
    check(act("BTN_ACCEPT") && state.customStep == 2 && state.statsShown, "abilities_accept");
    bindChargenScreen(gui, state, game);
    check(gui.state("STR_AB_LBL").text == "10", "hub_shows_scores");
    check(act("BTN_STEPNAME3"), "hub_skills");
    check(state.step == 3 && gui.screenName() == "skchrgen", "skills_screen");
    // 006f51d0 / 006f4bf0: the first skill focused at open with its class flag, cost and description.
    bindChargenScreen(gui, state, game);
    {
        const bool classSkill = game.rules().skillIsClassSkill(state.chargen.classId(), 0);
        check(gui.state("CLASSSKL_LBL").visible
                  && gui.state("CLASSSKL_LBL").text == game.localization().tlk().text(classSkill ? 38152 : 38153)
                  && gui.state("COST_POINTS_LBL").text == (classSkill ? "1" : "2")
                  && !gui.state("LB_DESC").items.empty(),
              "skills_first_row_described");
    }
    // Skill points: four times (base/2 + INT mod), at least 4 (INT 8 -> -1).
    const std::int32_t scoutPoints = state.chargen.skillPointsRemaining();
    check(scoutPoints == std::max(4, 4 * (game.rules().classSkillPointBase(1) / 2 - 1)),
          "scout_skill_points");
    for (int i = 0; i < 4; ++i) {
        check(act("AWA_PLUS_BTN"), "awareness_plus");
    }
    check(state.chargen.skillRank(3) == 4, "awareness_value");
    // Cross-class skills (Persuade for a Scout) cost 2 and stop at half the class cap.
    int persuade = -1;
    for (int i = 0; i < game.rules().skillCount(); ++i) {
        if (game.rules().skillName(i) == "Persuade") {
            persuade = i;
        }
    }
    check(persuade >= 0 && !game.rules().skillIsClassSkill(1, persuade), "persuade_cross_class");
    const std::int32_t beforeCross = state.chargen.skillPointsRemaining();
    check(act("PER_PLUS_BTN") && state.chargen.skillPointsRemaining() == beforeCross - 2,
          "cross_class_costs_two");
    check(act("PER_PLUS_BTN") && state.chargen.skillRank(persuade) == 2, "cross_class_rank_two");
    check(act("PER_PLUS_BTN") && state.chargen.skillRank(persuade) == 2, "cross_class_capped");
    check(act("BTN_ACCEPT") && state.customStep == 3, "skills_accept");
    check(act("BTN_STEPNAME4"), "hub_feats");
    // 006f3460: the feats screen opens under the box of the feats the class grants at this level (strref 0xa512).
    check(gui.screenName() == "skillinfo" && gui.state("LB_SKILLS").items.size() >= 3, "feats_granted_box");
    check(act("BTN_OK"), "feats_granted_box_ok");
    check(state.step == 4 && gui.screenName() == "ftchrgen", "feats_screen");
    act("BTN_SELECT");
    check(state.chargen.featPointsRemaining() == 0, "one_feat_spent");
    check(act("BTN_ACCEPT") && state.customStep == 4, "feats_accept");
    check(act("BTN_STEPNAME5"), "hub_name");
    check(state.step == 5 && gui.screenName() == "name", "name_screen");
    // Paired frame cg_name, retail 006f9bf0: a first and last name from the shipped tables, and the
    // button gives another. Fails on the old "Player" default and the old hidden button.
    {
        const std::string opened = state.nameBuffer;
        check(opened != "Player" && opened.find(' ') != std::string::npos && opened.size() <= 16, "name_generated_on_open");
        bindChargenScreen(gui, state, game);
        check(gui.state("BTN_RANDOM").visible && gui.state("BTN_RANDOM").text == game.localization().tlk().text(48579),
              "name_random_button_labelled");
        bool changed = false;
        for (int i = 0; i < 4 && !changed; ++i) {
            check(act("BTN_RANDOM"), "name_random_handled");
            changed = state.nameBuffer != opened && !state.nameBuffer.empty();
        }
        check(changed, "name_random_draws_another");
    }
    // The text box: Backspace clears the default, a blank name is refused with retail's text (42360),
    // typed characters fill it up to the limit and anything else is ignored.
    for (std::size_t i = 0; i < kChargenNameMax; ++i) {
        chargenNameBackspace(state);
    }
    check(state.nameBuffer.empty(), "name_cleared_by_backspace");
    check(act("END_BTN") && !state.finished && state.step == 5 && state.nameRefused, "blank_name_refused");
    bindChargenScreen(gui, state, game);
    check(gui.state("SUB_TITLE_LBL").text == game.localization().tlk().text(42360)
              && gui.state("SUB_TITLE_LBL").text == "You must specify a name.",
          "blank_name_message_shown");
    chargenNameInput(state, "Rev");
    chargenNameInput(state, "an 12!_/\
");
    // Retail 004184f0 refuses only control codes, '_', '/' and '\'.
    check(state.nameBuffer == "Revan 12!" && !state.nameRefused, "typed_name_filters_characters");
    chargenNameInput(state, "abcdefghijklmnopqrstuvwxyz");
    check(state.nameBuffer.size() == kChargenNameMax, "typed_name_is_capped");
    for (std::size_t i = 0; i < kChargenNameMax; ++i) {
        chargenNameBackspace(state);
    }
    chargenNameInput(state, "Revan  ");
    bindChargenScreen(gui, state, game);
    check(gui.state("NAME_BOX_EDIT").text.rfind("Revan", 0) == 0,
          "name_box_shows_the_typing");
    check(act("END_BTN") && state.step == kChargenHub && state.customStep == 5 && !state.finished, "name_end");
    bindChargenScreen(gui, state, game);
    check(gui.state("LBL_NAME").text == state.chargen.name() && !state.chargen.name().empty(), "hub_shows_name");
    // Cancel after the first step asks first (006ef6a0, strref 48541); No keeps everything.
    check(act("BTN_CANCEL") && gui.modalActive() && state.cancelConfirm, "hub_cancel_asks");
    check(act("BTN_CANCEL") && !gui.modalActive() && state.customStep == 5, "hub_cancel_no_keeps");
    check(act("BTN_STEPNAME6"), "hub_play");
    check(!state.active && state.finished, "flow_finished");
    check(game.character().name == "REVAN", "applied_name");
    check(game.character().classId == 1, "applied_class");
    check(game.character().str == 10, "applied_strength");
    check(game.playerEntity() != static_cast<std::size_t>(-1), "player_entity");
    check(game.character().gender == 0 && game.character().portraitRow == first.row,
          "applied_gender_portrait");
    check(game.playerAppearance() == first.appearance, "applied_appearance");
    const int maleVm = chargenVmGender(game);
    logInfo(concat("chargen_gui: male vm gender value=", maleVm));
    check(maleVm == 0, "male_get_gender_vm");

    // Recommended on the three steps, by pointer on the shipped screens (BTN_RECOMMENDED): the class's
    // own row of classes.2da (all 30 points), skills.2da <prefix>_reco and feat.2da <prefix>_recom.
    {
        ChargenGuiState recommended(game.rules());
        recommended.chargen.selectClass(2); // Scoundrel: a different spread than the Scout above
        recommended.step = 2;
        check(gui.open("abchrgen"), "recommended_abilities_screen");
        bindChargenScreen(gui, recommended, game);
        check(gui.state("BTN_RECOMMENDED").visible, "recommended_button_shown");
        const auto clickIn = [&](ChargenGuiState& target, const std::string& tag) {
            const kotor::GuiControl* hit = gui.control(tag);
            if (hit == nullptr) {
                return false;
            }
            const float x = static_cast<float>(hit->extent.left + hit->extent.width / 2);
            const float y = static_cast<float>(hit->extent.top + hit->extent.height / 2);
            gui.pointerMove(x, y);
            gui.pointerDown(x, y);
            const bool released = gui.pointerUp(x, y);
            const std::string action = gui.lastAction();
            gui.clearActions();
            return released && action == tag && handleChargenGuiAction(action, target, gui, game);
        };
        check(clickIn(recommended, "BTN_RECOMMENDED"), "recommended_abilities_click");
        const std::array<std::int32_t, 6> wanted = game.rules().recommendedAbilities(2);
        bool same = recommended.chargen.pointsRemaining() == 0;
        for (int i = 0; i < 6; ++i) {
            same = same && recommended.chargen.attribute(i) == wanted[static_cast<std::size_t>(i)];
        }
        check(same, "recommended_abilities_are_the_class_row");
        recommended.step = 3;
        check(gui.open("skchrgen"), "recommended_skills_screen");
        bindChargenScreen(gui, recommended, game);
        check(clickIn(recommended, "BTN_RECOMMENDED"), "recommended_skills_click");
        int ranks = 0;
        for (int i = 0; i < game.rules().skillCount(); ++i) {
            ranks += recommended.chargen.skillRank(i);
        }
        check(ranks > 0 && recommended.chargen.skillPointsRemaining() >= 0, "recommended_skills_spent");
        recommended.step = 4;
        check(gui.open("ftchrgen"), "recommended_feats_screen");
        bindChargenScreen(gui, recommended, game);
        check(clickIn(recommended, "BTN_RECOMMENDED"), "recommended_feats_click");
        check(recommended.chargen.featPointsRemaining() >= 0 && recommended.chargen.featPointsRemaining() < 2,
              "recommended_feats_taken");
    }

    // Derived statistics against classes.2da / the class tables, for every base class.
    {
        std::optional<kotor::TwoDa> classes;
        if (auto data = install.find("classes", 2017); data.has_value()) {
            classes = kotor::TwoDa::parse(std::move(*data), "classes");
        }
        check(classes.has_value(), "classes_table");
        for (int classId = 0; classId < 3 && classes.has_value(); ++classId) {
            Chargen chargen(game.rules());
            chargen.selectClass(classId);
            const CharacterSheet sheet = chargen.build();
            const std::string row = std::to_string(classId);
            const int hitDie = std::stoi(classes->cell(row, "hitdie"));
            const int conMod = (sheet.con - 10) / 2;
            check(sheet.maxHp == hitDie + conMod, "class_hp_" + row);
            check(sheet.maxFp == 0 && std::stoi(classes->cell(row, "forcedie")) == 0,
                  "class_fp_" + row);
            std::optional<kotor::TwoDa> saves;
            std::string tableName = classes->cell(row, "savingthrowtable");
            for (char& ch : tableName) {
                ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
            }
            if (auto data = install.find(tableName, 2017); data.has_value()) {
                saves = kotor::TwoDa::parse(std::move(*data), tableName);
            }
            check(saves.has_value()
                      && game.rules().savingThrow(sheet, 0) == std::stoi(saves->cell("0", "fortsave"))
                      && game.rules().savingThrow(sheet, 1) == std::stoi(saves->cell("0", "refsave"))
                      && game.rules().savingThrow(sheet, 2) == std::stoi(saves->cell("0", "willsave")),
                  "class_saves_" + row);
        }
        // Jedi: ForceDie per level plus the WIS and CHA modifiers; FeatGain columns by prefix.
        std::optional<kotor::TwoDa> featgain;
        if (auto data = install.find("featgain", 2017); data.has_value()) {
            featgain = kotor::TwoDa::parse(std::move(*data), "featgain");
        }
        check(featgain.has_value(), "featgain_table");
        const char* prefixes[6] = {"sol", "sct", "scd", "jgd", "jcn", "jsn"};
        for (int classId = 0; classId < 6 && classes.has_value() && featgain.has_value();
             ++classId) {
            const std::string row = std::to_string(classId);
            bool allLevels = true;
            for (int level = 1; level <= 20; ++level) {
                const std::string label = std::to_string(level - 1);
                const int expected =
                    std::stoi(featgain->cell(label, std::string(prefixes[classId]) + "_reg"))
                    + std::stoi(featgain->cell(label, std::string(prefixes[classId]) + "_bon"));
                allLevels = allLevels && game.rules().featsForLevel(classId, level) == expected;
            }
            check(allLevels, "feats_by_level_" + row);
            if (classId >= 3) {
                const CharacterSheet jedi = game.rules().createCharacter(classId, 1);
                const int die = std::stoi(classes->cell(row, "forcedie"));
                const int wisMod = (jedi.wis - 10) / 2;
                const int chaMod = (jedi.cha - 10) / 2;
                check(die > 0 && jedi.maxFp == std::max(1, die + wisMod + chaMod),
                      "jedi_fp_" + row);
                check(jedi.maxHp == std::stoi(classes->cell(row, "hitdie")) + (jedi.con - 10) / 2,
                      "jedi_hp_" + row);
            }
        }
        check(game.rules().classColumnPrefix(4) == "jcn" && game.rules().classColumnPrefix(5) == "jsn",
              "consular_sentinel_prefixes");
    }
    // Granted feats come from feat.2da (JEDI_DEFENSE etc. for a Guardian, none selectable).
    {
        const CharacterSheet guardian = game.rules().createCharacter(3, 1);
        check(guardian.feats.contains(43) && guardian.feats.contains(55), "guardian_granted_feats");
        const CharacterSheet soldier = game.rules().createCharacter(0, 1);
        check(soldier.feats.contains(4) && soldier.feats.contains(44)
                  && !soldier.feats.contains(55), "soldier_granted_feats");
    }

    // Engine save round trip keeps gender, portrait and body.
    {
        const std::filesystem::path temp =
            std::filesystem::temp_directory_path() / "kotor-chargen-gender";
        std::error_code ignored;
        std::filesystem::remove_all(temp, ignored);
        check(game.save(temp / "player.txt"), "gender_save");
        GameSession restored(game.installPath(), game.module());
        check(restored.load(temp / "player.txt"), "gender_load");
        check(restored.character().gender == 0 && restored.character().portraitRow == first.row
                  && restored.playerAppearance() == first.appearance,
              "gender_roundtrip_male");
    }

    // The female half: a fresh session, BTN_SEL5 (female Scout) through the same screens.
    GameSession womanGame(game.installPath(), game.module());
    {
        ChargenGuiState womanState(womanGame.rules());
        GuiSystem womanGui(install);
        womanGui.open("classsel");
        const auto womanAct = [&](const std::string& tag) {
            return handleChargenGuiAction(tag, womanState, womanGui, womanGame);
        };
        check(womanAct("BTN_SEL5"), "female_scout_select");
        check(womanState.chargen.classId() == 1 && womanState.chargen.gender() == 1,
              "female_scout_state");
        // Quick: Portrait, Name, Play (QUICKPNL).
        check(womanAct("QUICK_CHAR_BTN") && womanAct("BTN_STEPNAME1") && womanState.step == 1, "female_quick_portrait");
        const PortraitInfo woman = womanState.chargen.portrait();
        check(woman.row >= 0 && woman.sex == 1 && woman.row != first.row, "female_portrait_row");
        std::string womanResref;
        if (portraitTable.has_value() && woman.row >= 0) {
            womanResref = portraitTable->cell(portraitTable->rowLabel(
                                                  static_cast<std::size_t>(woman.row)),
                                              "baseresref");
        }
        check(!womanResref.empty() && woman.resref == womanResref, "female_portrait_matches_2da");
        check(portraits.digest(woman.resref) != 0
                  && portraits.digest(woman.resref) != firstDigest, "female_portrait_art");
        // Every female row stays female while cycling.
        bool allFemale = true;
        for (int i = 0; i < womanState.chargen.portraitListSize(); ++i) {
            allFemale = allFemale && womanState.chargen.portrait().sex == 1;
            womanAct("BTN_ARRR");
        }
        check(allFemale && womanState.chargen.portraitIndex() == 0, "female_cycle_stays_female");
        for (const char* step : {"BTN_ACCEPT", "BTN_STEPNAME2"}) {
            womanAct(step);
        }
        check(womanState.step == 5, "female_reaches_name");
        womanState.nameBuffer = "Bastila";
        check(womanAct("END_BTN") && womanState.quickStep == 2 && womanAct("BTN_STEPNAME3") && womanState.finished,
              "female_flow_finished");
        check(womanGame.character().gender == 1, "female_sheet_gender");
        check(chargenVmGender(womanGame) == 1, "female_get_gender_vm");
        const std::size_t avatar = womanGame.playerEntity();
        check(avatar != static_cast<std::size_t>(-1)
                  && womanGame.scene().entities[avatar].stats.gender == 1
                  && womanGame.scene().entities[avatar].appearance == woman.appearance
                  && womanGame.playerAppearance() == woman.appearance,
              "female_avatar_model");
        // Saves keep it: engine text save and the retail SAVEGAME layout.
        const std::filesystem::path temp =
            std::filesystem::temp_directory_path() / "kotor-chargen-gender-f";
        std::error_code ignored;
        std::filesystem::remove_all(temp, ignored);
        check(womanGame.save(temp / "player.txt"), "female_save");
        GameSession restored(game.installPath(), game.module());
        check(restored.load(temp / "player.txt") && restored.character().gender == 1
                  && restored.playerAppearance() == woman.appearance
                  && chargenVmGender(restored) == 1, "female_engine_roundtrip");
        const std::filesystem::path retail = temp / "slot";
        check(womanGame.saveOriginalSave(retail, "Chargen gender"), "female_original_save");
        kotor::OriginalSave readBack;
        try {
            readBack = kotor::readOriginalSave(retail, {});
        } catch (const std::exception& exception) {
            logWarn(concat("original save read failed: ", exception.what()));
        }
        check(readBack.gender == 1 && readBack.portraitId == woman.row
                  && readBack.appearance == static_cast<std::int32_t>(woman.appearance),
              "female_original_fields");
        GameSession retailLoaded(game.installPath(), game.module());
        check(retailLoaded.loadOriginalSave(retail) && retailLoaded.character().gender == 1
                  && chargenVmGender(retailLoaded) == 1, "female_original_roundtrip");

        // A shipped gender-conditional dialogue: the opening conversation takes the
        // male or the female branch (k_pend_male / k_pend_female).
        const std::vector<std::uint32_t> womanEntries = chargenOpeningEntries(womanGame);
        const std::vector<std::uint32_t> manEntries = chargenOpeningEntries(game);
        const auto has = [](const std::vector<std::uint32_t>& list, std::uint32_t entry) {
            return std::find(list.begin(), list.end(), entry) != list.end();
        };
        std::string visited;
        for (const std::uint32_t entry : manEntries) {
            visited += std::to_string(entry) + " ";
        }
        visited += "| ";
        for (const std::uint32_t entry : womanEntries) {
            visited += std::to_string(entry) + " ";
        }
        logInfo(concat("chargen_gui: opening conversation entries (male | female) ", visited));
        const bool manBranch = has(manEntries, 6) || has(manEntries, 11);
        const bool womanBranch = has(womanEntries, 5) || has(womanEntries, 10);
        check(manBranch && !has(manEntries, 5) && !has(manEntries, 10), "dialogue_male_branch");
        check(womanBranch && !has(womanEntries, 6) && !has(womanEntries, 11),
              "dialogue_female_branch");
    }

    logInfo(ok ? "chargen_gui: PASS" : "chargen_gui: FAIL");
    return ok ? 0 : 76;
}

int runAvatarTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const std::string& label) {
        logInfo(concat("avatar: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    game.setAnimationEnabled(true);
    game.setPlayerAppearance(92, "Revan");
    game.setThirdPerson(true);
    check(game.playerEntity() != static_cast<std::size_t>(-1), "player_entity");
    check(!game.scene().entityMeshes.empty(), "player_mesh");
    check(game.findEntity("PC") == game.playerEntity(), "player_tag");

    bool playerFinite = true;
    for (int frame = 0; frame < 60; ++frame) {
        InputState input;
        input.forward = true;
        input.run = true;
        dismissDialogue(game);
        game.update(1.0f / 60.0f, input);
    }
    dismissDialogue(game);
    game.update(1.0f / 60.0f, [] {
        InputState input;
        input.forward = true;
        input.run = true;
        return input;
    }());
    const std::string clip = game.animationName(game.playerEntity());
    check(clip == "run" || clip == "walk", "player_locomotion");
    check(game.animationTime(game.playerEntity()) > 0.0f, "player_clock");
    for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
        if (mesh.entity != game.playerEntity()) {
            continue;
        }
        for (const kotor::SceneVertex& vertex : mesh.vertices) {
            playerFinite = playerFinite && std::isfinite(vertex.position.x)
                && std::isfinite(vertex.position.y) && std::isfinite(vertex.position.z);
        }
    }
    check(playerFinite, "player_finite");

    GameSession companionGame(game.installPath(), "tar_m02af");
    check(companionGame.addPartyMember("Mission"), "companion_join");
    const std::size_t mission = companionGame.findEntity("Mission");
    check(mission != static_cast<std::size_t>(-1), "companion_entity");
    if (mission != static_cast<std::size_t>(-1)) {
        check(companionGame.scene().entities[mission].partyAvatar, "companion_avatar");
        bool hasMesh = false;
        for (const kotor::EntityMesh& mesh : companionGame.scene().entityMeshes) {
            if (mesh.entity == mission) {
                hasMesh = true;
                break;
            }
        }
        check(hasMesh, "companion_mesh");
        const kotor::Vec3 start = companionGame.scene().entities[mission].position;
        for (int frame = 0; frame < 120; ++frame) {
            InputState input;
            input.forward = true;
            companionGame.update(1.0f / 60.0f, input);
        }
        const kotor::Vec3 end = companionGame.scene().entities[mission].position;
        const float moved = std::sqrt((end.x - start.x) * (end.x - start.x)
                                      + (end.y - start.y) * (end.y - start.y));
        logInfo(concat("avatar: companion moved ", moved));
        check(moved > 0.01f, "companion_follow");
    }

    const std::filesystem::path savePath =
        std::filesystem::temp_directory_path() / "kotor-s14-avatar.save";
    check(companionGame.save(savePath), "companion_save");
    GameSession restored(companionGame.installPath(), companionGame.module());
    check(restored.load(savePath), "companion_load");
    check(restored.findEntity("Mission") != static_cast<std::size_t>(-1),
          "companion_restored");

    logInfo(ok ? "avatar: PASS" : "avatar: FAIL");
    return ok ? 0 : 75;
}

int runBugParityTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("bug parity: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::size_t trask = game.findEntity("end_trask");
    const std::string startModule = game.module();
    check(trask != static_cast<std::size_t>(-1), "trask");
    GameSession fixed(game.installPath(), startModule);
    fixed.setBugParityMode(false);
    if (trask != static_cast<std::size_t>(-1)) {
        check(game.startDialogue(trask), "classic_dialogue");
        game.toggleUiPanel(UiPanel::Character);
        check(game.activePanel() == UiPanel::Character, "classic_anywhere_menu");
        game.endDialogue();
        game.setUiPanel(UiPanel::None);

        check(fixed.startDialogue(trask), "fixed_dialogue");
        fixed.toggleUiPanel(UiPanel::Character);
        check(fixed.activePanel() == UiPanel::None, "fixed_anywhere_menu");
        fixed.endDialogue();
    }

    game.setPositionForTest({-999.0f, -999.0f, 0.0f});
    std::string from;
    std::string to;
    check(game.testTransition(from, to), "classic_displaced_load");
    fixed.setPositionForTest({-999.0f, -999.0f, 0.0f});
    std::string fixedFrom;
    std::string fixedTo;
    check(!fixed.testTransition(fixedFrom, fixedTo), "fixed_displaced_load");

    const kotor::Vec3 partyPosition{10.0f, 20.0f, 0.0f};
    const kotor::Vec3 destinationEntry{0.0f, 0.0f, 0.0f};
    check(BugParity::spawnWarp(true, partyPosition, destinationEntry).x == 10.0f,
          "classic_spawn_warp");
    check(BugParity::spawnWarp(false, partyPosition, destinationEntry).x == 0.0f,
          "fixed_spawn_warp");

    BugParityHotshotInput hotshotInput;
    hotshotInput.destinationSnapshot = true;
    hotshotInput.destinationLevel = 5;
    hotshotInput.destinationXp = 5000;
    BugParityHotshotState classicHotshot;
    classicHotshot.level = 10;
    classicHotshot.xp = 20000;
    classicHotshot.inventory = {"sword"};
    classicHotshot.quests = {{"q1", 1}};
    check(BugParity::hotshot(true, hotshotInput, classicHotshot), "classic_hotshot");
    check(classicHotshot.level == 5 && classicHotshot.xp == 5000,
          "classic_hotshot_revert");
    check(classicHotshot.inventory.size() == 1
              && classicHotshot.quests.at("q1") == 1,
          "classic_hotshot_persist");
    BugParityHotshotState fixedHotshot;
    fixedHotshot.level = 10;
    fixedHotshot.xp = 20000;
    check(!BugParity::hotshot(false, hotshotInput, fixedHotshot),
          "fixed_hotshot");
    check(fixedHotshot.level == 10 && fixedHotshot.xp == 20000,
          "fixed_hotshot_unchanged");

    BugParityLevel classicLevel{3, 6000};
    check(BugParity::fakeLevelUp(true, classicLevel), "classic_fake_level");
    check(classicLevel.level == 4 && classicLevel.xp == 6000,
          "classic_fake_level_state");
    BugParityLevel fixedLevel{3, 6000};
    check(!BugParity::fakeLevelUp(false, fixedLevel), "fixed_fake_level");
    check(fixedLevel.level == 3 && fixedLevel.xp == 6000,
          "fixed_fake_level_unchanged");

    BugParityItems classicItems;
    classicItems.equipped = {"blaster"};
    check(BugParity::airlockDupe(true, classicItems), "classic_dupe");
    check(classicItems.inventory.size() == 1
              && classicItems.inventory.front() == "blaster",
          "classic_dupe_state");
    BugParityItems fixedItems;
    fixedItems.equipped = {"blaster"};
    check(!BugParity::airlockDupe(false, fixedItems), "fixed_dupe");
    check(fixedItems.inventory.empty(), "fixed_dupe_unchanged");

    BugParityHotshotState routineHotshot;
    routineHotshot.level = 10;
    routineHotshot.xp = 20000;
    BugParityLevel routineLevel{3, 6000};
    BugParityItems routineItems;
    routineItems.equipped = {"blaster"};
    const BugParityRoutineResult classicRoutine = BugParity::routine(
        true, hotshotInput, routineHotshot, routineLevel, routineItems,
        partyPosition, destinationEntry);
    check(classicRoutine.completed, "classic_routine");
    BugParityHotshotState fixedRoutineHotshot;
    fixedRoutineHotshot.level = 10;
    fixedRoutineHotshot.xp = 20000;
    BugParityLevel fixedRoutineLevel{3, 6000};
    BugParityItems fixedRoutineItems;
    fixedRoutineItems.equipped = {"blaster"};
    const BugParityRoutineResult fixedRoutine = BugParity::routine(
        false, hotshotInput, fixedRoutineHotshot, fixedRoutineLevel,
        fixedRoutineItems, partyPosition, destinationEntry);
    check(!fixedRoutine.completed, "fixed_routine");
    check(fixedRoutineHotshot.level == 10 && fixedRoutineLevel.level == 3
              && fixedRoutineItems.inventory.empty(),
          "fixed_routine_unchanged");

    logInfo(ok ? "bug parity: PASS" : "bug parity: FAIL");
    return ok ? 0 : 72;
}

int runRetailDifferentialTest(GameSession& game, const std::string& tracePath,
                              const std::string& saveFixture, bool moduleTrace)
{
    int playCode = 0;
    std::string traceModule = game.module();
    if (moduleTrace) {
        traceModule = game.module();
        for (int frame = 0; frame < 3600; ++frame) {
            game.update(1.0f / 60.0f, InputState{});
        }
    } else if (saveFixture.empty()) {
        playCode = runPlaythrough(game);
    } else if (!game.loadOriginalSave(saveFixture)) {
        logError(concat("retail differential: cannot load save ", saveFixture));
        return 75;
    } else {
        traceModule = game.module();
        const std::string loadedModule = game.module();
        for (int frame = 0; frame < 3600; ++frame) {
            game.update(1.0f / 60.0f, InputState{});
        }
        logInfo(concat("retail differential: save=", saveFixture,
                       " module=", loadedModule, " simulated=60s"));
    }
    if (playCode != 0) {
        logError("retail differential: deterministic playthrough failed");
        return playCode;
    }
    // These AI actions sit behind branch-gated combat state that the
    // deterministic path does not reach. Probe the runtime directly so the
    // trace still records their execution (phase "probe").
    const std::array<std::uint16_t, 19> probeActions = {
        63u, 96u, 236u, 256u, 259u, 261u, 263u, 286u, 307u, 489u,
        490u, 495u, 522u, 723u, 724u, 725u, 726u, 734u, 735u};
    for (const std::uint16_t actionId : probeActions) {
        if (game.probeAction(actionId)) {
            logInfo(concat("retail differential: probe action=", actionId));
        }
    }
    if (tracePath.empty()) {
        logError("retail differential: --engine-trace path is required");
        return 73;
    }
    std::error_code error;
    const std::filesystem::path path(tracePath);
    if (path.has_parent_path()) {
        std::filesystem::create_directories(path.parent_path(), error);
    }
    std::ofstream out(path, std::ios::binary | std::ios::trunc);
    if (!out) {
        logError(concat("retail differential: cannot write ", path.string()));
        return 74;
    }
    int seq = 0;
    const auto emit = [&](const char* kind, const std::string& payload) {
        out << "{\"kind\":\"" << kind << "\",\"seq\":" << seq++
            << ",\"payload\":" << payload << "}\n";
    };
    emit("header", concat("{\"schema\":\"kotor.engine-semantic/1\",\"module\":\"",
                          jsonEscape(traceModule), "\",\"final_module\":\"",
                          jsonEscape(game.module()), "\",\"build\":\"",
                          jsonEscape(game.buildSha256()), "\"}"));
    for (const script::WorldEvent& event : game.actionTrace()) {
        emit("kotor.action", concat("{\"action\":", event.id, ",\"name\":\"",
                                    jsonEscape(event.name), "\",\"phase\":\"",
                                    jsonEscape(event.kind), "\",\"time\":",
                                    event.time, "}"));
    }
    for (const DialogueChoiceEvent& choice : game.dialogueChoiceTrace()) {
        emit("kotor.dialogue", concat("{\"module\":\"", jsonEscape(choice.module),
                                      "\",\"dialogue\":\"", jsonEscape(choice.resref),
                                      "\",\"entry\":", choice.entry,
                                      ",\"option\":", choice.option,
                                      ",\"text\":\"", jsonEscape(choice.text), "\"}"));
    }
    for (const ModuleTransitionEvent& transition : game.transitionTrace()) {
        emit("kotor.transition", concat("{\"from\":\"", jsonEscape(transition.from),
                                        "\",\"to\":\"", jsonEscape(transition.to),
                                        "\"}"));
    }
    out.close();
    if (!out) {
        logError(concat("retail differential: write failed for ", path.string()));
        return 74;
    }
    logInfo(concat("retail differential: trace=", path.string(),
                   " actions=", game.actionTrace().size(),
                   " dialogueChoices=", game.dialogueChoiceTrace().size(),
                   " transitions=", game.transitionTrace().size()));
    logInfo("retail differential: TRACE PASS");
    return 0;
}

int runDifferentialTest(GameSession& game, const std::string& saveFixtures)
{
    const int saveCode = runSaveMatrixTest(game, saveFixtures);
    const int dialogueCode = runDialogueCorpusTest(game);
    const int playthroughCode = runPlaythrough(game);
    const int moduleCode = runModulePlaythroughMatrix(game.installPath());
    const bool ok = saveCode == 0 && dialogueCode == 0 && playthroughCode == 0
        && moduleCode == 0;
    logInfo(concat("differential test: saveMatrix=", saveCode,
                   " dialogueCorpus=", dialogueCode,
                   " playthrough=", playthroughCode,
                   " moduleMatrix=", moduleCode));
    logInfo(ok ? "differential test: PASS" : "differential test: FAIL");
    return ok ? 0 : 70;
}

int runK2Test(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("k2 test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };

    constexpr const char* kKotor2Sha =
        "6a522e71631dcee93467bd2010f3b23d9145326e1e2e89305f13ab104dbbffef";
    const kotor::GameProfile profile = kotor::GameProfile::detect(game.installPath());
    check(profile.kind == kotor::GameKind::KotOR2, "profile_kind");
    check(profile.recognized, "profile_recognized");
    check(profile.buildSha256 == kKotor2Sha, "profile_sha256");
    check(profile.supportsWorldLoad(), "profile_world");
    check(!profile.supportsOriginalSaves(), "profile_saves_k1_only");

    kotor::Install install(game.installPath());
    install.bindModule("001EBO");
    install.addPacks();
    install.addLips();

    // More shipped K2 areas load through the same profile-gated path.
    struct K2Area {
        const char* module;
        const char* area;
        std::size_t rooms;
    };
    const K2Area areas[] = {
        {"007EBO", "003ebo", 16},
        {"002EBO", "002ebo", 2},
    };
    for (const K2Area& expected : areas) {
        try {
            const kotor::Scene area = kotor::loadModule(install, expected.module);
            check(area.area == expected.area, "extra_area");
            check(area.rooms.size() == expected.rooms, "extra_rooms");
            check(!area.vertices.empty() && !area.batches.empty(), "extra_geometry");
            logInfo(concat("k2 test: module=", expected.module, " area=", area.area,
                           " rooms=", area.rooms.size(),
                           " vertices=", area.vertices.size()));
        } catch (const kotor::FormatError& exception) {
            logWarn(concat("k2 test: module ", expected.module, " failed: ",
                           exception.what()));
            check(false, "extra_area");
        }
    }
    install.bindModule("001EBO");
    install.addPacks();
    install.addLips();

    // K2 room geometry: 340-byte trimesh header, MDX offset at +332.
    const auto roomMdl = install.find("001ebo2", kotor::resType(kotor::ResType::Mdl));
    const auto roomMdx = install.find("001ebo2", kotor::resType(kotor::ResType::Mdx));
    check(roomMdl.has_value() && roomMdx.has_value(), "room_model");
    if (roomMdl.has_value() && roomMdx.has_value()) {
        try {
            const kotor::Mdl room = kotor::Mdl::parse(*roomMdl, *roomMdx, "001ebo2.mdl");
            check(room.isKotOR2(), "mdl_k2_layout");
            const std::vector<kotor::MdlMeshTriangle> triangles = room.meshTriangles();
            check(!triangles.empty(), "room_triangles");
            bool finite = true;
            double maxAbs = 0.0;
            for (const kotor::MdlMeshTriangle& triangle : triangles) {
                for (const kotor::MdlMeshVertex& vertex : triangle.v) {
                    const double x = static_cast<double>(vertex.position.x);
                    const double y = static_cast<double>(vertex.position.y);
                    const double z = static_cast<double>(vertex.position.z);
                    if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(z)) {
                        finite = false;
                    }
                    maxAbs = std::max({maxAbs, std::fabs(x), std::fabs(y), std::fabs(z)});
                }
            }
            check(finite, "room_finite");
            check(maxAbs > 1.0 && maxAbs < 10'000.0, "room_bounds");
            logInfo(concat("k2 test: room triangles=", triangles.size(),
                           " maxAbs=", maxAbs));
        } catch (const kotor::FormatError& exception) {
            logWarn(concat("k2 test: room parse failed: ", exception.what()));
            check(false, "mdl_k2_layout");
        }
    }

    // K2 ships dialogs in <stem>_dlg.erf, separate from the area RIM.
    std::string source;
    const auto dialog = install.find("3cfd", 2029, &source);
    check(dialog.has_value(), "dlg_resource");
    check(source.find("001EBO_dlg.erf") != std::string::npos, "dlg_erf_layer");
    const auto introVoice = install.find("001intro002", 4);
    check(introVoice && !introVoice->empty(), "intro_stream_voice");
    const auto controlsVoice = install.find("001CONTROLS002", 4);
    check(controlsVoice && !controlsVoice->empty(), "controls_stream_voice");
    const auto intro = install.find("intro", 2029);
    check(intro.has_value(), "intro_dlg_resource");
    if (intro) {
        const auto dlg = kotor::Dlg::parse(kotor::Gff::parse(*intro, "intro.dlg"), nullptr, "intro");
        check(!dlg.starting.empty() && dlg.starting.front() == 3 && !dlg.startingActive.empty()
                  && dlg.startingActive.front() == "c_local_set" && !dlg.startingParams.empty()
                  && dlg.startingParams.front().negate && dlg.startingParams.front().first.integers[0] == 40
                  && dlg.startingParams.front().first.text == "tr_journal", "intro_start_parameters");
        check(dlg.entries.size() > 3 && dlg.entries[3].script == "a_video_effect"
                  && dlg.entries[3].scriptParams.integers[0] == 1 && dlg.entries[3].script2 == "a_local_set"
                  && dlg.entries[3].scriptParams2.integers[0] == 40
                  && dlg.entries[3].scriptParams2.text == "tr_journal", "intro_action_parameters");
    }

    // Scene built through GameSession.
    const kotor::Scene& scene = game.scene();
    check(game.module() == "001EBO", "module");
    check(scene.area == "001ebo", "area");
    check(scene.rooms.size() == 18, "rooms");
    // One more than before this wave: the shipped OnEnter script a_bet3m4 calls
    // CreateObject(creature, "c_medbaypc"), which never reached the scene.
    check(scene.entities.size() == 176, "entities");
    // Room loop meshes whose animloop only tints them (controllers 100 selfillumcolor / 132 alpha) are
    // dynamic too: a controller's type is the byte offset it writes in the part each frame (00483330 writes
    // *ctrl + part), PartTriMesh starts +0x64 at 0 and +0x84 at 1.0 (ctor 00445840), and the mesh draw reads
    // +0x64 as its self illumination (00473ba2) and +0x84 as its alpha (0046f460). Seven 001EBO rooms tint:
    // 33 meshes without that case, 40 with it; batches 246 -> 242 as those meshes leave the static rooms.
    check(scene.entityMeshes.size() == 40, "entity_meshes");
    check(scene.entities.back().tag == "MEDBAY_PC"
              && scene.entities.back().kind == kotor::EntityKind::Creature,
          "script_created_creature");
    check(scene.triggers.size() == 17, "triggers");
    check(scene.warnings.empty(), "warnings");
    check(scene.vertices.size() > 200'000, "vertices");
    check(scene.batches.size() == 242, "batches");
    check(!scene.scripts.empty(), "scripts");
    check(scene.area == "001ebo" && game.languageId() == 0, "language");

    logInfo(concat("k2 test: area=", scene.area, " rooms=", scene.rooms.size(),
                   " vertices=", scene.vertices.size(),
                   " entities=", scene.entities.size(),
                   " meshes=", scene.entityMeshes.size(),
                   " triggers=", scene.triggers.size(),
                   " warnings=", scene.warnings.size()));
    logInfo(ok ? "k2 test: PASS" : "k2 test: FAIL");
    return ok ? 0 : 66;
}

int runVfsTest(GameSession& game, const std::string& fixtureDirectory)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("vfs test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const auto readBytes = [](const std::filesystem::path& path) {
        std::ifstream file(path, std::ios::binary | std::ios::ate);
        std::vector<std::uint8_t> bytes;
        if (!file) {
            return bytes;
        }
        const std::streamoff size = file.tellg();
        if (size <= 0) {
            return bytes;
        }
        file.seekg(0, std::ios::beg);
        bytes.resize(static_cast<std::size_t>(size));
        if (!file.read(reinterpret_cast<char*>(bytes.data()), size)) {
            bytes.clear();
        }
        return bytes;
    };
    const auto writeBytes = [](const std::filesystem::path& path,
                               const std::vector<std::uint8_t>& bytes) {
        std::error_code error;
        if (path.has_parent_path()) {
            std::filesystem::create_directories(path.parent_path(), error);
        }
        std::ofstream file(path, std::ios::binary | std::ios::trunc);
        if (!file) {
            return false;
        }
        if (!bytes.empty()) {
            file.write(reinterpret_cast<const char*>(bytes.data()),
                       static_cast<std::streamsize>(bytes.size()));
        }
        return static_cast<bool>(file);
    };

    const std::filesystem::path temporary =
        std::filesystem::temp_directory_path() / "kotor-remaster-vfs-test";
    std::error_code error;
    std::filesystem::remove_all(temporary, error);
    std::filesystem::create_directories(temporary / "Override", error);

    kotor::Install install(game.installPath());
    install.bindModule("end_m01aa");
    install.addPacks();
    install.addLips();
    std::string source;
    const auto moduleUtd = install.find("end_door05", 2042, &source);
    check(moduleUtd.has_value() && source == "modules/end_m01aa_s.rim",
          "module_rim_layer");
    const auto appearance = install.find("appearance",
                                         kotor::resType(kotor::ResType::TwoDa), &source);
    check(appearance.has_value() && source.find("(KEY)") != std::string::npos,
          "bif_layer");
    check(install.find("abilities", 2047, &source).has_value()
              && source == "patch.erf",
          "patch_layer");
    kotor::Install rawInstall(game.installPath());
    check(rawInstall.find("gui_click", 4, &source).has_value()
              && source.find("(KEY)") != std::string::npos,
          "key_bif_layer");

    if (appearance.has_value()) {
        std::vector<std::uint8_t> overrideBytes = *appearance;
        overrideBytes.push_back(0u);
        check(writeBytes(temporary / "Override" / "appearance.2da", overrideBytes),
              "override_write");
        install.setOverlayRoot(temporary);
        const auto overridden = install.find(
            "appearance", kotor::resType(kotor::ResType::TwoDa), &source);
        check(overridden.has_value() && *overridden == overrideBytes
                  && source.find("(loose)") != std::string::npos,
              "loose_override");
        std::filesystem::remove(temporary / "Override" / "appearance.2da", error);
        install.setOverlayRoot(temporary);
        check(install.find("appearance", kotor::resType(kotor::ResType::TwoDa),
                           &source).has_value()
                  && source.find("(KEY)") != std::string::npos,
              "override_removed");
    }
    if (moduleUtd.has_value()) {
        std::vector<std::uint8_t> overrideBytes = *moduleUtd;
        overrideBytes.push_back(0u);
        check(writeBytes(temporary / "Override" / "end_door05.utd", overrideBytes),
              "module_override_write");
        install.setOverlayRoot(temporary);
        const auto overridden = install.find("end_door05", 2042, &source);
        check(overridden.has_value() && *overridden == overrideBytes
                  && source.find("(loose)") != std::string::npos,
              "override_beats_rim");
        std::filesystem::remove(temporary / "Override" / "end_door05.utd", error);
        install.setOverlayRoot(temporary);
    }

    const auto patchGui = install.find("abilities", 2047, &source);
    if (patchGui.has_value()) {
        std::vector<std::uint8_t> overrideBytes = *patchGui;
        overrideBytes.push_back(0u);
        check(writeBytes(temporary / "Override" / "abilities.gui", overrideBytes),
              "patch_override_write");
        install.setOverlayRoot(temporary);
        const auto overridden = install.find("abilities", 2047, &source);
        check(overridden.has_value() && *overridden == overrideBytes
                  && source.find("(loose)") != std::string::npos,
              "override_beats_patch");
        std::filesystem::remove(temporary / "Override" / "abilities.gui", error);
    }

    const std::filesystem::path sourceLip =
        ke::kotor::caseResolve(std::filesystem::path(game.installPath()) / "lips" / "localization.mod");
    std::error_code copyError;
    std::filesystem::create_directories(temporary / "modules", copyError);
    std::filesystem::copy_file(sourceLip, temporary / "modules" / "end_m01aa.mod",
                               std::filesystem::copy_options::overwrite_existing,
                               copyError);
    check(!copyError, "mod_fixture");
    install.setOverlayRoot(temporary);
    install.bindModule("end_m01aa");
    install.addPacks();
    install.addLips();
    const auto modLip = install.find("nglobebant00102_",
                                     kotor::resType(kotor::ResType::Lip), &source);
    check(modLip.has_value() && source == "modules/end_m01aa.mod", "mod_layer");
    std::filesystem::remove(temporary / "modules" / "end_m01aa.mod", error);
    install.setOverlayRoot(temporary);
    install.bindModule("end_m01aa");
    install.addPacks();
    install.addLips();
    const auto lipsLip = install.find("nglobebant00102_",
                                      kotor::resType(kotor::ResType::Lip), &source);
    check(lipsLip.has_value() && source.find("lips/") != std::string::npos,
          "lips_layer");

    if (!fixtureDirectory.empty()) {
        const auto baseBytes = readBytes(
            std::filesystem::path(fixtureDirectory) / "merge_base.2da");
        const auto patchBytes = readBytes(
            std::filesystem::path(fixtureDirectory) / "merge_patch.2da");
        check(!baseBytes.empty() && !patchBytes.empty(), "merge_fixtures");
        if (!baseBytes.empty() && !patchBytes.empty()) {
            try {
                const kotor::TwoDa base = kotor::TwoDa::parse(baseBytes, "merge_base.2da");
                const kotor::TwoDa patch = kotor::TwoDa::parse(patchBytes, "merge_patch.2da");
                const kotor::TwoDa merged = kotor::TwoDa::merge(base, patch, "merged.2da");
                check(merged.columnIndex("added") >= 0, "merge_column");
                check(merged.cell("0", "value") == "99"
                          && merged.cell("0", "added") == "P"
                          && merged.cell("0", "name") == "alpha",
                      "merge_overwrite");
                check(merged.cell("1", "value") == "20"
                          && merged.cell("1", "added").empty(),
                      "merge_untouched");
                check(merged.rowIndex("2") >= 0
                          && merged.cell("2", "value") == "30"
                          && merged.cell("2", "added") == "Q",
                      "merge_append");
            } catch (const kotor::FormatError& exception) {
                logWarn(concat("vfs test: merge parse failed: ", exception.what()));
                check(false, "merge_parse");
            }
        }
    } else {
        check(false, "merge_fixtures");
    }

    // Extra override folders (--override-dir): each acts as Override, the last one wins, and a folder beats
    // the module RIM, patch.erf, the texture packs and the BIFs; a loose TGA beats a TPC in an archive.
    {
        const std::filesystem::path packA = temporary / "packA";
        const std::filesystem::path packB = temporary / "packB" / "Override"; // given as the pack root below
        std::filesystem::create_directories(packA, error);
        std::filesystem::create_directories(packB, error);
        std::vector<std::uint8_t> bytesA = appearance.value_or(std::vector<std::uint8_t>{});
        std::vector<std::uint8_t> bytesB = bytesA;
        bytesA.push_back(1u);
        bytesB.push_back(2u);
        bytesB.push_back(2u);
        check(writeBytes(packA / "APPEARANCE.2DA", bytesA), "pack_write_a");
        check(writeBytes(packB / "appearance.2da", bytesB), "pack_write_b");
        check(writeBytes(packA / "end_door05.utd", bytesA), "pack_write_utd");
        kotor::Install packed(game.installPath());
        packed.bindModule("end_m01aa");
        packed.addPacks();
        packed.addOverrideDir(packA);
        int pack = -1;
        auto got = packed.find("appearance", kotor::resType(kotor::ResType::TwoDa), &source, &pack);
        check(got.has_value() && *got == bytesA && pack == 1 && source.find("(loose)") != std::string::npos,
              "pack_beats_bif_case_insensitive");
        got = packed.find("end_door05", 2042, &source, &pack);
        check(got.has_value() && *got == bytesA && pack == 1, "pack_beats_module_rim");
        packed.addOverrideDir(temporary / "packB");
        got = packed.find("appearance", kotor::resType(kotor::ResType::TwoDa), &source, &pack);
        check(got.has_value() && *got == bytesB && pack == 2, "later_pack_wins");
        check(packed.overrideDirFileCount(0) == 2 && packed.overrideDirFileCount(1) == 1, "pack_file_counts");
        // Same two folders in the other order: now packA is the later one.
        kotor::Install reversed(game.installPath());
        reversed.addOverrideDir(temporary / "packB");
        reversed.addOverrideDir(packA);
        got = reversed.find("appearance", kotor::resType(kotor::ResType::TwoDa), &source, &pack);
        check(got.has_value() && *got == bytesA && pack == 2, "pack_order_reversed");
        // Never touched: the usage report names what was read.
        const std::vector<std::string> usage = packed.packUsageReport();
        check(!usage.empty() && usage.front().find("2da=1") != std::string::npos, "pack_usage_report");
        const std::vector<std::string> shadow = packed.packShadowReport();
        check(shadow.size() == 2 && shadow.front().find("2da=1 [appearance]") != std::string::npos,
              "pack_shadow_report");

        // TGA against TPC: a pack TGA beats a TPC in patch.erf or a texture pack; with both loose, TPC wins.
        std::string tpcName;
        for (const std::string& name : packed.resourceNames(kotor::resType(kotor::ResType::Tpc))) {
            std::uint32_t kind = 0;
            if (packed.findTexture(name, &kind, &source).has_value() && kind == kotor::resType(kotor::ResType::Tpc)
                && source.find("(loose)") == std::string::npos && source.find("(KEY)") == std::string::npos) {
                tpcName = name;
                break;
            }
        }
        check(!tpcName.empty(), "archive_tpc_found");
        if (!tpcName.empty()) {
            const std::vector<std::uint8_t> tgaBytes = {1u, 2u, 3u};
            const std::vector<std::uint8_t> tpcBytes = {4u, 5u, 6u, 7u};
            check(writeBytes(packA / (tpcName + ".tga"), tgaBytes), "pack_write_tga");
            kotor::Install textured(game.installPath());
            textured.bindModule("end_m01aa");
            textured.addPacks();
            std::uint32_t kind = 0;
            check(textured.findTexture(tpcName, &kind, &source).has_value()
                      && kind == kotor::resType(kotor::ResType::Tpc),
                  "texture_baseline_tpc");
            textured.addOverrideDir(packA);
            got = textured.findTexture(tpcName, &kind, &source, &pack);
            check(got.has_value() && kind == kotor::resType(kotor::ResType::Tga) && *got == tgaBytes && pack == 1,
                  "pack_tga_beats_archive_tpc");
            check(writeBytes(packA / (tpcName + ".tpc"), tpcBytes), "pack_write_tpc");
            textured.addOverrideDir(packA); // reindex (same folder, later copy)
            got = textured.findTexture(tpcName, &kind, &source, &pack);
            check(got.has_value() && kind == kotor::resType(kotor::ResType::Tpc) && *got == tpcBytes,
                  "pack_tpc_beats_pack_tga");
        }
        // No folder, no change.
        kotor::Install plain(game.installPath());
        check(plain.overrideDirs().empty() && plain.packShadowReport().empty(), "no_pack_no_change");
    }

    install.setOverlayRoot(game.installPath());
    std::filesystem::remove_all(temporary, error);
    logInfo("vfs test: PASS");
    return ok ? 0 : 65;
}

int runLocalizationTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("localization test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const auto lower = [](std::string text) {
        for (char& ch : text) {
            ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
        }
        return text;
    };

    kotor::Localization localization(game.installPath());
    std::string error;
    check(localization.load(-1, error), "tlk_load");
    check(localization.languageId() == 0 && localization.languageName() == "English",
          "tlk_language");
    check(localization.entryCount() == 49265, "tlk_entries");
    check(localization.tlk().sound(38167) == "c_drdastro_bat1", "tlk_sound");

    // TSLPatcher-style TLK merge: overwrite, sound-only patch, append.
    const std::string base0 = localization.tlk().text(0);
    const kotor::Tlk patch = kotor::Tlk::fromEntries(
        0, {{"PATCHED", ""}, {"", "patch_snd"}, {"APPENDED", "append_snd"}},
        "patch.tlk");
    const kotor::Tlk merged = kotor::Tlk::merge(localization.tlk(), patch, "merged.tlk", 2);
    check(merged.size() == localization.entryCount() + 1, "tlk_merge_size");
    check(merged.text(0) == "PATCHED", "tlk_merge_overwrite");
    check(merged.text(1) == localization.tlk().text(1)
              && merged.sound(1) == "patch_snd",
          "tlk_merge_sound_only");
    check(merged.text(static_cast<std::uint32_t>(localization.entryCount())) == "APPENDED"
              && merged.sound(static_cast<std::uint32_t>(localization.entryCount()))
                  == "append_snd",
          "tlk_merge_append");
    check(localization.tlk().text(0) == base0, "tlk_merge_base_unchanged");

    // VFS integration: Override/replace.tlk and Override/append.tlk merge into
    // the base table, and a DLG StrRef resolves through the merged table.
    const std::filesystem::path tlkOverlay =
        std::filesystem::temp_directory_path() / "kotor-tlk-overlay";
    std::error_code tlkError;
    std::filesystem::remove_all(tlkOverlay, tlkError);
    std::filesystem::create_directories(tlkOverlay / "Override", tlkError);
    const auto writeBytes = [](const std::filesystem::path& path,
                               const std::vector<std::uint8_t>& data) {
        std::ofstream file(path, std::ios::binary | std::ios::trunc);
        file.write(reinterpret_cast<const char*>(data.data()),
                   static_cast<std::streamsize>(data.size()));
        return static_cast<bool>(file);
    };
    const kotor::Tlk replacePatch = kotor::Tlk::fromEntries(
        0, {{"REPLACED", ""}}, "replace.tlk");
    const kotor::Tlk appendPatch = kotor::Tlk::fromEntries(
        0, {{"APPENDED", "append_snd"}}, "append.tlk");
    check(writeBytes(tlkOverlay / "Override" / "replace.tlk",
                     replacePatch.toBytes()),
          "tlk_vfs_replace_write");
    check(writeBytes(tlkOverlay / "Override" / "append.tlk",
                     appendPatch.toBytes()),
          "tlk_vfs_append_write");
    kotor::Install tlkInstall(game.installPath());
    tlkInstall.setOverlayRoot(tlkOverlay);
    kotor::Localization tlkLocalization(game.installPath());
    check(tlkLocalization.load(tlkInstall, 0, error), "tlk_vfs_load");
    check(tlkLocalization.tlk().text(0) == "REPLACED", "tlk_vfs_replace");
    check(tlkLocalization.tlk().text(
              static_cast<std::uint32_t>(localization.entryCount())) == "APPENDED",
          "tlk_vfs_append");
    auto dlgEntry = std::make_shared<kotor::GffNode>(0);
    dlgEntry->addLocString("Text", static_cast<std::uint32_t>(localization.entryCount()), {});
    auto dlgRoot = std::make_shared<kotor::GffNode>(0);
    dlgRoot->addList("EntryList", {dlgEntry});
    const std::vector<std::uint8_t> dlgBytes = kotor::writeGff("DLG ", *dlgRoot);
    const kotor::Gff dlgGff = kotor::Gff::parse(dlgBytes, "overlay.dlg");
    const kotor::Dlg dlg = kotor::Dlg::parse(dlgGff, &tlkLocalization.tlk(),
                                             "overlay.dlg");
    check(dlg.entries.size() == 1 && dlg.entries.front().text == "APPENDED",
          "tlk_vfs_strref");
    std::filesystem::remove_all(tlkOverlay, tlkError);
    check(localization.load(0, error), "language_explicit");
    check(!localization.load(1, error), "language_missing");
    check(localization.languageId() == 0, "language_retained");
    check(kotor::languageId("English") == 0 && kotor::languageId("german") == 2,
          "language_names");
    check(kotor::languageId("99") == -1, "language_bad_id");

    const std::filesystem::path voice = localization.voiceFile("nm01aatras02000_");
    check(!voice.empty(), "localized_voice");
    check(lower(voice.filename().string()) == "nm01aatras02000_.wav",
          "voice_file");
    check(voice.parent_path().filename().string() == "tras02", "voice_speaker_path");
    check(voice.parent_path().parent_path().filename().string() == "m01aa",
          "voice_module_path");
    check(localization.voiceFile("does_not_exist").empty(), "voice_missing");
    check(localization.localizedLipArchives() == 118, "localized_lips");

    kotor::Install install(game.installPath());
    install.bindModule(game.module());
    install.addPacks();
    install.addLips();
    const auto lipData = install.find("nglobebant00102_",
                                      kotor::resType(kotor::ResType::Lip));
    check(lipData.has_value(), "localized_lip_resource");
    if (lipData.has_value()) {
        try {
            const kotor::LipSync lip = kotor::parseLip(*lipData, "nglobebant00102_.lip");
            check(lip.frames.size() > 0 && lip.duration > 0.0f, "localized_lip");
        } catch (const kotor::FormatError&) {
            check(false, "localized_lip");
        }
    }

    check(game.localization().loaded() && game.languageId() == 0,
          "session_language");
    audio::SoundData voiceData;
    std::string voiceError;
    check(game.audio().decodeProbe("nm01aatras02000_", voiceData, voiceError),
          "voice_decode");
    check(voiceData.sampleRate == 32000 && voiceData.channels == 1
              && voiceData.frameCount() > 0,
          "voice_pcm");
    logInfo(concat("localization test: voice rate=", voiceData.sampleRate,
                   " ch=", voiceData.channels,
                   " frames=", voiceData.frameCount(),
                   " error=", voiceError));
    logInfo(concat("localization test: language=", localization.languageName(),
                   " tlk=", localization.entryCount(),
                   " voice=", voice.filename().string(),
                   " localizedLips=", localization.localizedLipArchives()));
    logInfo(ok ? "localization test: PASS" : "localization test: FAIL");
    return ok ? 0 : 64;
}

int runGuiTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("gui test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    kotor::Install install(game.installPath());
    install.bindModule(game.module());
    install.addPacks();
    const std::vector<std::string> names = install.resourceNames(2047);
    std::size_t screens = 0;
    std::size_t controls = 0;
    std::size_t unknownTypes = 0;
    std::size_t deepTrees = 0;
    bool mainMenu = false;
    std::set<int> types;
    for (const std::string& name : names) {
        const auto data = install.find(name, 2047);
        if (!data.has_value()) {
            continue;
        }
        try {
            const kotor::GuiScreen screen = kotor::parseGui(*data, name + ".gui");
            ++screens;
            controls += screen.controlCount;
            deepTrees = std::max(deepTrees, static_cast<std::size_t>(screen.controlCount));
            std::function<void(const kotor::GuiControl&)> walk =
                [&](const kotor::GuiControl& control) {
                    types.insert(control.type);
                    if (control.type != 0 && control.type != 2 && control.type != 4
                        && control.type != 5 && control.type != 6 && control.type != 7
                        && control.type != 8 && control.type != 9 && control.type != 10
                        && control.type != 11) {
                        ++unknownTypes;
                    }
                    for (const kotor::GuiControl& child : control.children) {
                        walk(child);
                    }
                };
            for (const kotor::GuiControl& control : screen.controls) {
                walk(control);
            }
            if (name == "mainmenu") {
                mainMenu = screen.tag == "TGuiPanel" && screen.controlCount == 15;
            }
        } catch (const kotor::FormatError&) {
            ok = false;
        }
    }
    logInfo(concat("gui test: screens=", screens, " controls=", controls,
                   " types=", types.size(), " unknown=", unknownTypes,
                   " maxControls=", deepTrees));
    check(screens == 86, "screens");
    check(controls == 2383, "controls");
    check(types.size() == 8, "control_types");
    check(unknownTypes == 0, "unknown_control_types");
    check(mainMenu, "mainmenu");

    const auto findControl = [](const std::vector<kotor::GuiControl>& list,
                                const std::string& tag)
        -> const kotor::GuiControl* {
        std::function<const kotor::GuiControl*(const kotor::GuiControl&)> walk =
            [&](const kotor::GuiControl& control) -> const kotor::GuiControl* {
                if (control.tag == tag) {
                    return &control;
                }
                for (const kotor::GuiControl& child : control.children) {
                    if (const kotor::GuiControl* found = walk(child)) {
                        return found;
                    }
                }
                return nullptr;
            };
        for (const kotor::GuiControl& control : list) {
            if (const kotor::GuiControl* found = walk(control)) {
                return found;
            }
        }
        return nullptr;
    };
    const auto findType = [](const std::vector<kotor::GuiControl>& list, int type)
        -> const kotor::GuiControl* {
        std::function<const kotor::GuiControl*(const kotor::GuiControl&)> walk =
            [&](const kotor::GuiControl& control) -> const kotor::GuiControl* {
                if (control.type == type) {
                    return &control;
                }
                for (const kotor::GuiControl& child : control.children) {
                    if (const kotor::GuiControl* found = walk(child)) {
                        return found;
                    }
                }
                return nullptr;
            };
        for (const kotor::GuiControl& control : list) {
            if (const kotor::GuiControl* found = walk(control)) {
                return found;
            }
        }
        return nullptr;
    };

    GuiSystem gui(install);
    check(gui.open("mainmenu"), "gui_open");
    check(gui.screenName() == "mainmenu", "gui_screen");
    const kotor::GuiControl* newGame = findControl(gui.screen()->controls, "BTN_NEWGAME");
    check(newGame != nullptr, "button_found");
    if (newGame != nullptr) {
        const float cx = static_cast<float>(newGame->extent.left)
            + static_cast<float>(newGame->extent.width) * 0.5f;
        const float cy = static_cast<float>(newGame->extent.top)
            + static_cast<float>(newGame->extent.height) * 0.5f;
        check(gui.controlAt(cx, cy) == newGame->key, "hit_test");
        check(gui.pointerDown(cx, cy), "pointer_down");
        check(gui.state(newGame->key).pressed, "pointer_pressed");
        check(gui.pointerUp(cx, cy), "pointer_up");
        check(gui.lastAction() == "BTN_NEWGAME", "button_action");
        check(gui.actionLog().size() == 1, "action_log");
        check(!gui.state(newGame->key).pressed, "pointer_released");
        gui.clearActions();
        check(gui.setVisible(newGame->key, false), "control_hide");
        check(gui.controlAt(cx, cy) != newGame->key, "hidden_no_hit");
        check(gui.setVisible(newGame->key, true), "control_show");
    }
    check(gui.activate("BTN_EXIT"), "exit_activate");
    check(gui.quitRequested(), "quit_requested");
    gui.clearActions();
    check(gui.push("loadscreen"), "screen_push");
    check(gui.screenName() == "loadscreen" && gui.historyDepth() == 1,
          "screen_push_state");
    check(gui.pop() && gui.screenName() == "mainmenu" && gui.historyDepth() == 0,
          "screen_pop");

    check(gui.open("character"), "screen_slider");
    const kotor::GuiControl* slider = findControl(gui.screen()->controls, "SLD_ALIGN");
    check(slider != nullptr && slider->type == 8 && slider->maxValue == 100.0f,
          "slider_control");
    if (slider != nullptr) {
        check(gui.setValue(slider->key, 250.0f), "slider_set");
        check(gui.value(slider->key) == 100.0f, "slider_clamp_high");
        check(gui.setValue(slider->key, -5.0f), "slider_set_low");
        check(gui.value(slider->key) == 0.0f, "slider_clamp_low");
    }

    check(gui.open("loadscreen"), "screen_progress");
    const kotor::GuiControl* progress = findControl(gui.screen()->controls, "PB_PROGRESS");
    check(progress != nullptr && progress->type == 10 && progress->maxValue == 100.0f,
          "progress_control");
    if (progress != nullptr) {
        check(gui.setValue(progress->key, 42.0f) && gui.value(progress->key) == 42.0f,
              "progress_value");
    }

    check(gui.open("abchrgen"), "screen_listbox");
    const kotor::GuiControl* listBox = findControl(gui.screen()->controls, "LB_DESC");
    const kotor::GuiControl* scrollBar = findType(gui.screen()->controls, 9);
    check(listBox != nullptr && listBox->type == 11, "listbox_control");
    check(scrollBar != nullptr && scrollBar->maxValue > 0.0f, "scrollbar_control");
    if (listBox != nullptr) {
        check(gui.setListSelection(listBox->key, 3) && gui.listSelection(listBox->key) == 3,
              "list_selection");
    }
    if (scrollBar != nullptr) {
        check(gui.setValue(scrollBar->key, 33.0f)
                  && gui.value(scrollBar->key) == 33.0f,
              "scrollbar_value");
    }

    check(gui.open("mipc10x7"), "screen_checkbox");
    const kotor::GuiControl* checkbox = findControl(gui.screen()->controls, "TB_SOLO");
    check(checkbox != nullptr && checkbox->type == 7, "checkbox_control");
    if (checkbox != nullptr) {
        check(gui.activate(checkbox->key) && gui.state(checkbox->key).selected,
              "checkbox_on");
        check(gui.activate(checkbox->key) && !gui.state(checkbox->key).selected,
              "checkbox_off");
    }

    check(game.applyGuiAction("LBL_ICON1") && game.activePanel() == UiPanel::Character,
          "panel_character");
    check(game.applyGuiAction("LBL_ICON1") && game.activePanel() == UiPanel::None,
          "panel_toggle");
    check(game.applyGuiAction("LBL_ICON2")
              && game.activePanel() == UiPanel::Inventory,
          "panel_inventory");
    game.setUiPanel(UiPanel::None);
    return ok ? 0 : 62;
}


} // namespace app_detail
} // namespace ke
