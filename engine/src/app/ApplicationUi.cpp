#include "app/ApplicationInternal.h"

namespace ke {
namespace app_detail {

ChargenVisuals* gVisuals = nullptr;
GuiPainter* gGuiPainter = nullptr;

// Retail 00688e10: fnt_d16x16 through 0040b360, which appends 'b' for the shipped Use Small Fonts=0 (GuiPainter::font
// does that; the retail XP float is 59 px wide at 1024x768, paired burst cb2_003499 - 'a' drew it 33 px), centred in a 200 wide box on the
// object's projected point, each older line one height up. Retail 00688ff0 counts the time left (+0x140) down and
// sets the label's alpha (+0x110) to time left / lifetime (+0x144): a straight fade over the whole life.
void paintFloatingText(GameSession& game, ImDrawList* draw, float width, float height, float scale)
{
    const GuiFont* font = gGuiPainter != nullptr ? gGuiPainter->font("fnt_d16x16") : nullptr;
    if (font == nullptr) {
        return;
    }
    const SceneCamera camera = game.camera();
    const auto dot = [](const kotor::Vec3& a, const kotor::Vec3& b) { return a.x * b.x + a.y * b.y + a.z * b.z; };
    const auto unit = [&](kotor::Vec3 v) {
        const float size = std::sqrt(dot(v, v));
        return size > 0.0f ? kotor::Vec3{v.x / size, v.y / size, v.z / size} : v;
    };
    const kotor::Vec3 forward = unit(camera.forward);
    const kotor::Vec3 right = unit({forward.y * camera.up.z - forward.z * camera.up.y, forward.z * camera.up.x - forward.x * camera.up.z,
                                    forward.x * camera.up.y - forward.y * camera.up.x});
    const kotor::Vec3 up{right.y * forward.z - right.z * forward.y, right.z * forward.x - right.x * forward.z,
                         right.x * forward.y - right.y * forward.x};
    const float focal = (height * 0.5f) / std::tan(camera.fovYDegrees * 0.5f * 3.14159265f / 180.0f);
    const float lineHeight = 16.0f * scale;
    for (const FloatingText& line : game.floatingTexts()) {
        kotor::Vec3 at;
        if (!game.floatingAnchor(line.object, at)) {
            continue;
        }
        const kotor::Vec3 d{at.x - camera.eye.x, at.y - camera.eye.y, at.z - camera.eye.z};
        const float depth = dot(d, forward);
        if (depth <= camera.nearClip) {
            continue;
        }
        const float x = width * 0.5f + dot(d, right) / depth * focal;
        const float y = height * 0.5f - dot(d, up) / depth * focal - static_cast<float>(line.line) * lineHeight;
        const float alpha = std::clamp((line.seconds - line.age) / line.seconds, 0.0f, 1.0f);
        const auto channel = [](float v) { return static_cast<unsigned>(std::clamp(v, 0.0f, 1.0f) * 255.0f + 0.5f); };
        const unsigned color = channel(line.color.x) | channel(line.color.y) << 8 | channel(line.color.z) << 16 | channel(alpha) << 24;
        // RETAIL-PROVEN (AddFloatyText 0062b080 builds 0068b7c0, whose vtable 00753ea8 takes CSWGuiBlackenedLabel::Draw
        // 006aeac0 at +0x38): the text is drawn in black four times with its extent moved (-1,+1), (+1,+1), (+1,-1),
        // (-1,-1) at the same alpha, then once in its own colour. Retail frame burst\cb2_003499_0295798 shows the
        // magenta "XP 300" with that 1 px black outline.
        const unsigned black = channel(alpha) << 24;
        // Retail positions the label by a whole-number extent (00688e10 converts the projected point with ftol), and
        // the string draw 0045a850 lays its quads out on whole pixels, so the glyphs are crisp. A fractional anchor
        // made ours bilinear-soft: snap the text block to whole pixels (the same centring, rounded).
        const float block = (font->height + font->spacingB) * scale;
        const float textW = font->textWidth(line.text) * scale;
        const float left = std::round(x - 0.5f * textW);
        const float top = std::round(y - lineHeight + 0.5f * (lineHeight - block));
        for (const std::pair<float, float>& shift : {std::pair{-1.0f, 1.0f}, std::pair{1.0f, 1.0f}, std::pair{1.0f, -1.0f},
                                                      std::pair{-1.0f, -1.0f}}) {
            const float dx = shift.first * scale;
            const float dy = shift.second * scale;
            gGuiPainter->drawText(draw, *font, line.text, left + dx, top + dy, left + textW + dx, top + block + dy, 1, black, scale,
                                  false);
        }
        gGuiPainter->drawText(draw, *font, line.text, left, top, left + textW, top + block, 1, color, scale, false);
    }
}

// The pointer's box is the "tooltip" label of tooltip<size>.gui (strings 0074ffd4.., loaded per resolution; the
// controls match, only the panel size differs): corner confirm5, edge confirm6, fill dialog3, DIMENSION 4,
// dialogfont16x16 in white, centred. Retail 00624af0 sizes it to the text plus 8 each way and puts it at the
// pointer plus 15, kept 2 inside the window. Worked in HUD design units (ENGINE CHOICE: scaled with the HUD,
// 1:1 at 1024x768).
void paintTooltip(GuiSystem* tooltipGui, const std::string& text, ImDrawList* draw, float width, float height, float scale)
{
    if (text.empty() || gGuiPainter == nullptr || tooltipGui == nullptr || scale <= 0.0f) {
        return;
    }
    kotor::GuiScreen* screen = tooltipGui->editableScreen();
    kotor::GuiControl* box = nullptr;
    if (screen != nullptr) {
        for (kotor::GuiControl& control : screen->controls) {
            if (control.tag == "tooltip") {
                box = &control;
            }
        }
    }
    const GuiFont* font = box != nullptr ? gGuiPainter->font(box->font) : nullptr;
    if (box == nullptr || font == nullptr) {
        return;
    }
    const float areaW = width / scale;
    const float areaH = height / scale;
    const int boxWidth = static_cast<int>(std::ceil(font->textWidth(text))) + 8;
    const int boxHeight = static_cast<int>(std::ceil(font->height)) + 8;
    const ImVec2 pointer = ImGui::GetIO().MousePos;
    int x = static_cast<int>(pointer.x / scale) + 15;
    int y = static_cast<int>(pointer.y / scale) + 15;
    if (static_cast<float>(x + boxWidth) >= areaW) {
        x = static_cast<int>(areaW) - boxWidth - 2;
    }
    if (static_cast<float>(y + boxHeight) >= areaH) {
        y = static_cast<int>(areaH) - boxHeight - 2;
    }
    box->extent.left = x;
    box->extent.top = y;
    box->extent.width = boxWidth;
    box->extent.height = boxHeight;
    tooltipGui->setText(box->tag, text);
    GuiView view = gGuiPainter->layout(*screen, width, height);
    view.scale = scale;
    view.offsetX = 0.0f;
    view.offsetY = 0.0f;
    view.panelLeft = 0.0f;
    view.panelTop = 0.0f;
    view.anchored = false;
    GuiPaintOptions options;
    options.view = view;
    options.opaqueBackdrop = false;
    options.windowBackdrop = false;
    options.skipPanelFill = true;
    options.timeSeconds = ImGui::GetTime();
    gGuiPainter->paint(*tooltipGui, draw, width, height, options);
}
// The bark bubble (barkbubble.gui). 006a9920 sizes the panel to its text: height = the label's text
// height + 10 (the label's border adds nothing); 006a9ce0 keeps the file's LEFT and TOP (48, 140) and
// stretches it to the screen less LEFT on each side; 006a9fd0 puts LBL_BARKTEXT 5 inside the panel.
// NOT TRACED: the TOP offset 006a9ce0 adds when 005ede70 is set (0062f8f0's byte).
void paintBark(GuiSystem* barkGui, const std::string& text, ImDrawList* draw, float width, float height, float scale)
{
    if (text.empty() || gGuiPainter == nullptr || barkGui == nullptr || scale <= 0.0f) {
        return;
    }
    kotor::GuiScreen* screen = barkGui->editableScreen();
    kotor::GuiControl* label = nullptr;
    if (screen != nullptr) {
        for (kotor::GuiControl& control : screen->controls) {
            if (control.tag == "LBL_BARKTEXT") {
                label = &control;
            }
        }
    }
    const GuiFont* font = label != nullptr ? gGuiPainter->font(label->font) : nullptr;
    if (label == nullptr || font == nullptr) {
        return;
    }
    static constexpr int kLeft = 48;
    static constexpr int kTop = 140;
    const int panelWidth = static_cast<int>(width / scale) - 2 * kLeft;
    const int labelWidth = panelWidth - 10;
    // The label's text height: its lines, wrapped at word breaks to the label's width.
    int lines = 1;
    std::string line;
    std::size_t at = 0;
    while (at < text.size()) {
        const std::size_t next = text.find(' ', at);
        const std::string word = text.substr(at, next == std::string::npos ? std::string::npos : next - at);
        const std::string tried = line.empty() ? word : line + " " + word;
        if (!line.empty() && font->textWidth(tried) > static_cast<float>(labelWidth)) {
            ++lines;
            line = word;
        } else {
            line = tried;
        }
        at = next == std::string::npos ? text.size() : next + 1;
    }
    const int panelHeight = lines * static_cast<int>(std::ceil(font->height)) + 10;
    screen->extent.left = kLeft;
    screen->extent.top = kTop;
    screen->extent.width = panelWidth;
    screen->extent.height = panelHeight;
    label->extent.left = 5;
    label->extent.top = 5;
    label->extent.width = labelWidth;
    label->extent.height = panelHeight - 10;
    barkGui->setText(label->tag, text);
    GuiView view = gGuiPainter->layout(*screen, width, height);
    view.scale = scale;
    view.offsetX = 0.0f;
    view.offsetY = 0.0f;
    view.panelLeft = static_cast<float>(kLeft);
    view.panelTop = static_cast<float>(kTop);
    view.anchored = false;
    GuiPaintOptions options;
    options.view = view;
    options.opaqueBackdrop = false;
    options.windowBackdrop = false;
    options.timeSeconds = ImGui::GetTime();
    gGuiPainter->paint(*barkGui, draw, width, height, options);
}

LoadScreenProbe* gLoadProbe = nullptr; // the front-end gate's view of the loading screen

namespace {

// Fills [low, high] with `color` except the rectangles in `holes` (where a 3D model
// control draws underneath the UI). Horizontal bands keep it to a few quads.
void fillExcluding(ImDrawList* draw, ImVec2 low, ImVec2 high, ImU32 color,
                   const std::vector<std::pair<ImVec2, ImVec2>>& holes)
{
    std::vector<float> ys = {low.y, high.y};
    for (const auto& hole : holes) {
        ys.push_back(std::clamp(hole.first.y, low.y, high.y));
        ys.push_back(std::clamp(hole.second.y, low.y, high.y));
    }
    std::sort(ys.begin(), ys.end());
    ys.erase(std::unique(ys.begin(), ys.end()), ys.end());
    for (std::size_t band = 0; band + 1 < ys.size(); ++band) {
        const float y0 = ys[band];
        const float y1 = ys[band + 1];
        std::vector<std::pair<float, float>> cuts;
        for (const auto& hole : holes) {
            if (hole.first.y < y1 && hole.second.y > y0) {
                cuts.emplace_back(std::clamp(hole.first.x, low.x, high.x),
                                  std::clamp(hole.second.x, low.x, high.x));
            }
        }
        std::sort(cuts.begin(), cuts.end());
        float x = low.x;
        for (const auto& cut : cuts) {
            if (cut.first > x) {
                draw->AddRectFilled(ImVec2(x, y0), ImVec2(cut.first, y1), color);
            }
            x = std::max(x, cut.second);
        }
        if (x < high.x) {
            draw->AddRectFilled(ImVec2(x, y0), ImVec2(high.x, y1), color);
        }
    }
}

// The PC portrait (portraits.2da art for the player's row and alignment) as a UI image;
// nothing is drawn when the sheet has no portrait row or the backend cannot show images.
void drawPcPortrait(GameSession& game, float size)
{
    if (gVisuals == nullptr) {
        return;
    }
    const CharacterSheet& sheet = game.character();
    if (sheet.portraitRow < 0) {
        return;
    }
    const PortraitInfo info = game.rules().portraitRow(sheet.portraitRow);
    const std::uint64_t texture = gVisuals->portraitTexture(
        game.rules().portraitResrefFor(info, sheet.alignment));
    if (texture != 0) {
        ImGui::Image(static_cast<ImTextureID>(texture), ImVec2(size, size));
    }
}

} // namespace

// keymap.2da rows 209..216 (retail 00621210 cases 0xd1..0xd8): the page's key opens it, switches to it
// from another page and closes it on its own page. Refused on other shipped screens (chargen, menus).
void pageKey(GameSession& game, GuiSystem* gui, GameScreens* screens, UiPanel panel)
{
    // The status summary holds the page keys until its OK (0062ef90 adds it with 0040bc70; paired
    // walk W19: retail's equip..map steps leave it up and open nothing).
    if (game.statusSummaryOpen()) {
        return;
    }
    if (gui != nullptr && gui->active() && !(screens != nullptr && screens->open())) {
        if (gui->screenName() != "optionsingame") {
            return;
        }
        gui->close();
    }
    game.toggleUiPanel(panel);
}

namespace {

bool isPreviewTag(const std::string& tag)
{
    return tag == "LBL_HEAD" || tag == "LBL_3D" || tag == "LBL_3DCHAR" || tag == "MODEL_LBL" || tag == "3D_PlanetDisplay"
        || tag == "3D_PlanetModel"
        || (tag.size() == 9 && tag.rfind("3D_MODEL", 0) == 0 && tag[8] >= '1' && tag[8] <= '6');
}

} // namespace

// classsel's six portraits for a real New Game: retail 006dc3c0 draws them with the CRT rand, which the client
// seeds from GetTickCount (005f8d68). The options repeat or name a draw (see Options::chargenPortraitSeed).
void shuffleChargenPortraits(Chargen& chargen, const Options& options)
{
    std::uint32_t seed = options.chargenPortraitSeed;
    if (seed == 0) {
        seed = std::random_device{}() | 1u;
    }
    chargen.shuffleSlotPortraits(seed, options.chargenPortraitRows);
}

SDL_WindowFlags windowFlagsFor(BackendKind kind, const Options& options)
{
    SDL_WindowFlags flags = SDL_WINDOW_RESIZABLE;
    switch (kind) {
    case BackendKind::Vulkan:
        flags |= SDL_WINDOW_VULKAN;
        break;
    case BackendKind::OpenGL:
        flags |= SDL_WINDOW_OPENGL;
        break;
    case BackendKind::Null:
    case BackendKind::Auto:
        break;
    }
    if (options.fullscreen && !options.hidden && !options.headless && kind != BackendKind::Null) {
        flags |= SDL_WINDOW_FULLSCREEN; // no mode set: borderless at the desktop size
    }
    if (options.hidden || options.headless || kind == BackendKind::Null) {
        flags |= SDL_WINDOW_HIDDEN;
    } else if (options.noActivate) {
        SDL_SetHint(SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN, "0");
        flags |= SDL_WINDOW_NOT_FOCUSABLE;
    } else if (options.startMinimized) {
        flags |= SDL_WINDOW_MINIMIZED;
    }
    return flags;
}

std::string buildLabel(BackendKind kind)
{
    switch (kind) {
    case BackendKind::Vulkan:
        return "Vulkan";
    case BackendKind::OpenGL:
        return "OpenGL";
    case BackendKind::Null:
        return "Null";
    case BackendKind::Auto:
        return "Auto";
    }
    return "Unknown";
}

int runImGuiSelfTest()
{
    IMGUI_CHECKVERSION();
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.IniFilename = nullptr;
    io.DisplaySize = ImVec2(1280.0f, 720.0f);
    io.DeltaTime = 1.0f / 60.0f;

    // No renderer backend exists in the self-test, so build the legacy font
    // atlas manually and assign a dummy texture id. This exercises the same
    // NewFrame/Render path used by the GPU backends.
    unsigned char* pixels = nullptr;
    int textureWidth = 0;
    int textureHeight = 0;
    io.Fonts->GetTexDataAsRGBA32(&pixels, &textureWidth, &textureHeight);
    if (pixels == nullptr || textureWidth <= 0 || textureHeight <= 0) {
        ke::logError("ImGui self-test FAILED: font atlas rasterization produced no pixels");
        ImGui::DestroyContext();
        return 7;
    }
    io.Fonts->SetTexID(static_cast<ImTextureID>(1));
    ke::logInfo(concat("ImGui self-test: atlas ", textureWidth, "x", textureHeight, ", ",
                       io.Fonts->Fonts.Size, " font(s), built=", io.Fonts->IsBuilt() ? 1 : 0));

    ImGui::NewFrame();
    ImGui::GetBackgroundDrawList()->AddRectFilled(ImVec2(10.0f, 10.0f), ImVec2(210.0f, 110.0f),
                                                  IM_COL32(40, 120, 200, 255));
    ImGui::SetNextWindowPos(ImVec2(20.0f, 20.0f));
    ImGui::SetNextWindowSize(ImVec2(360.0f, 120.0f));
    const bool windowVisible = ImGui::Begin("Headless ImGui self-test");
    ImGui::Text("Dear ImGui %s", IMGUI_VERSION);
    ImGui::TextUnformatted("Context, font atlas and draw-list generation are functional.");
    ImGui::End();
    ke::logInfo(concat("ImGui self-test: window visible=", windowVisible ? 1 : 0));
    ImGui::Render();

    const ImDrawData* drawData = ImGui::GetDrawData();
    if (drawData != nullptr) {
        ke::logInfo(concat("ImGui self-test: drawData valid=", drawData->Valid ? 1 : 0,
                           " cmdLists=", drawData->CmdListsCount,
                           " vtx=", drawData->TotalVtxCount,
                           " idx=", drawData->TotalIdxCount,
                           " display=", drawData->DisplaySize.x, "x", drawData->DisplaySize.y));
    }
    const bool ok = drawData != nullptr && drawData->Valid && drawData->CmdListsCount > 0
        && drawData->TotalVtxCount > 0;

    if (ok) {
        logInfo(concat("ImGui self-test PASSED (ImGui ", IMGUI_VERSION, ", ", textureWidth, "x",
                       textureHeight, " font atlas, ", drawData->CmdListsCount,
                       " draw list(s), ", drawData->TotalVtxCount, " vertices)"));
    } else {
        logError("ImGui self-test FAILED: no valid draw data was produced");
    }

    ImGui::DestroyContext();
    return ok ? 0 : 7;
}

void destroyRuntime(RuntimeState& state)
{
    gGuiPainter = nullptr;
    state.guiPainter.reset(); // releases its images while the backend is alive
    if (state.backend) {
        state.backend->shutdown();
        state.backend.reset();
    }
    if (ImGui::GetCurrentContext() != nullptr) {
        ImGui::DestroyContext();
    }
    if (state.window != nullptr) {
        SDL_DestroyWindow(state.window);
        state.window = nullptr;
    }
}

void drawDebugUi(const RuntimeState& state, std::uint64_t frames, double frameMs,
                 double elapsedSeconds, const std::string& exitReason)
{
    static bool showDemo = false;

    ImGui::SetNextWindowPos(ImVec2(16.0f, 16.0f), ImGuiCond_FirstUseEver);
    ImGui::SetNextWindowSize(ImVec2(560.0f, 0.0f), ImGuiCond_FirstUseEver);
    ImGui::Begin("KotOR Remaster - Engine Scaffold", nullptr,
                 ImGuiWindowFlags_AlwaysAutoResize);

    const BackendInfo& info = state.backend->info();
    ImGui::Text("Engine scaffold %s (Lane 08)", kEngineVersion);
    ImGui::Text("Backend: %s", info.name.c_str());
    ImGui::Text("API: %s", info.apiVersion.c_str());
    ImGui::Text("Device: %s", info.device.c_str());
    ImGui::Text("Swapchain: %s", info.swapchain.c_str());
    ImGui::Separator();
    ImGui::Text("Frame: %llu", static_cast<unsigned long long>(frames));
    ImGui::Text("CPU frame time: %.2f ms (%.1f FPS)", frameMs,
                frameMs > 0.0 ? 1000.0 / frameMs : 0.0);
    if (state.backend && !state.backend->remasterStatus().empty()) {
        ImGui::Text("%s", state.backend->remasterStatus().c_str());
    }
    ImGui::Text("Elapsed: %.2f s", elapsedSeconds);
    ImGui::Text("Exit: %s", exitReason.c_str());
    ImGui::Separator();
    ImGui::Text("Dear ImGui %s", IMGUI_VERSION);
    ImGui::Text("Vulkan 1.4 primary / OpenGL 4.5 fallback");
    ImGui::Checkbox("Show ImGui demo window", &showDemo);
    ImGui::Text("Close the window or press Esc to exit.");
    ImGui::End();

    if (showDemo) {
        ImGui::ShowDemoWindow(&showDemo);
    }
}

namespace {

void drawSystemsUi(GameSession& game)
{
    if (game.activePanel() == UiPanel::None) {
        return;
    }
    ImGui::SetNextWindowPos(ImVec2(520.0f, 16.0f), ImGuiCond_FirstUseEver);
    ImGui::SetNextWindowSize(ImVec2(520.0f, 520.0f), ImGuiCond_FirstUseEver);
    const std::string title = std::string("Systems - ") + uiPanelName(game.activePanel());
    ImGui::Begin(title.c_str(), nullptr, ImGuiWindowFlags_NoCollapse);

    const CharacterSheet& sheet = game.character();
    switch (game.activePanel()) {
    case UiPanel::Character: {
        drawPcPortrait(game, 96.0f);
        ImGui::Text("%s  %s %d  (%s)", sheet.name.c_str(),
                    game.rules().className(sheet.classId).c_str(), sheet.level,
                    sheet.gender == 1 ? "female" : "male");
        ImGui::Text("XP %d   HP %d/%d   FP %d/%d   Gold %d", sheet.xp, sheet.hp,
                    sheet.maxHp, sheet.fp, sheet.maxFp, game.gold());
        ImGui::Text("Alignment %d (0 dark .. 100 light)   Combat mode %s   Effects %zu",
                    sheet.alignment, combatModeName(game.combatMode()), sheet.effects.size());
        if (game.canStealth()) {
            bool stealth = game.stealthActive();
            if (ImGui::Checkbox("Stealth (Force Camouflage)", &stealth)) {
                if (stealth) {
                    game.enterStealth();
                } else {
                    game.leaveStealth();
                }
            }
        }
        ImGui::Separator();
        ImGui::Text("STR %d  DEX %d  CON %d", sheet.str, sheet.dex, sheet.con);
        ImGui::Text("INT %d  WIS %d  CHA %d", sheet.intel, sheet.wis, sheet.cha);
        ImGui::Text("AC %d  Attack +%d  Skill points %d  Feat points %d  Attribute points %d",
                    game.rules().armorClass(sheet), game.rules().attackBonus(sheet),
                    sheet.skillPoints, sheet.featPoints, sheet.attributePoints);
        if (sheet.attributePoints > 0) {
            static const char* attributes[] = {"STR", "DEX", "CON", "INT", "WIS", "CHA"};
            for (int i = 0; i < 6; ++i) {
                ImGui::SameLine();
                if (ImGui::SmallButton((std::string("+") + attributes[i]).c_str())) {
                    game.spendAttributePoint(i);
                }
            }
        }
        ImGui::Separator();
        ImGui::TextUnformatted("Skills");
        for (const auto& [name, rank] : sheet.skills) {
            ImGui::Text("%s: %d", name.c_str(), rank);
            if (sheet.skillPoints > 0) {
                ImGui::SameLine();
                if (ImGui::SmallButton((std::string("+##") + name).c_str())) {
                    game.spendSkillPoint(name);
                }
            }
        }
        if (!sheet.feats.empty()) {
            ImGui::TextUnformatted("Feats");
            for (const std::int32_t feat : sheet.feats) {
                ImGui::Text("#%d %s", feat, game.rules().featName(feat).c_str());
            }
        }
        static int featId = 3;
        ImGui::InputInt("Feat ID", &featId);
        ImGui::SameLine();
        if (ImGui::Button("Learn Feat")) {
            game.learnFeat(featId);
        }
        if (!sheet.powers.empty()) {
            ImGui::TextUnformatted("Force powers");
            const std::string targetTag = game.combatTargetName();
            for (const std::int32_t power : sheet.powers) {
                ImGui::Text("#%d %s", power, game.rules().powerName(power).c_str());
                ImGui::SameLine();
                if (ImGui::Button((std::string("Use##") + std::to_string(power)).c_str())) {
                    const std::uint32_t target = targetTag.empty()
                        ? 0 : game.objectForTag(targetTag);
                    game.useForcePower(power, target);
                }
            }
        }
        static int powerId = 6;
        ImGui::InputInt("Power ID", &powerId);
        ImGui::SameLine();
        if (ImGui::Button("Learn Power")) {
            game.learnPower(powerId);
        }
        break;
    }
    case UiPanel::Inventory:
        ImGui::Text("Gold: %d   Items: %zu", game.gold(), game.inventory().size());
        ImGui::Separator();
        for (std::size_t i = 0; i < game.inventory().size(); ++i) {
            const InventoryItem& item = game.inventory()[i];
            const std::string label = item.name.empty() ? item.resref : item.name;
            ImGui::Text("%s  cost=%d  x%d%s", label.c_str(), item.cost, item.stack,
                        item.equipped ? "  [equipped]" : "");
            ImGui::SameLine();
            if (ImGui::Button((std::string("Equip##") + std::to_string(i)).c_str())) {
                game.equipItem(item.resref);
            }
        }
        break;
    case UiPanel::Party: // the shipped party selection screen (GameScreens::update)
        break;
    case UiPanel::Journal:
        ImGui::Text("Journal entries: %zu", game.journal().size());
        ImGui::Separator();
        for (const auto& [plot, state] : game.journal()) {
            ImGui::Text("%s = %d", plot.c_str(), state);
        }
        break;
    case UiPanel::Merchant: // the shipped store screen (GameScreens::update)
        break;
    case UiPanel::Loot:
        ImGui::Text("Loot (%zu)", game.loot().size());
        ImGui::Separator();
        for (std::size_t i = 0; i < game.loot().size(); ++i) {
            const InventoryItem& item = game.loot()[i];
            ImGui::Text("%s  cost=%d  x%d", (item.name.empty() ? item.resref : item.name).c_str(),
                        item.cost, item.stack);
            ImGui::SameLine();
            if (ImGui::Button((std::string("Take##") + std::to_string(i)).c_str())) {
                game.takeLootItem(i);
            }
        }
        if (ImGui::Button("Take All")) {
            game.takeAllLoot();
        }
        break;
    case UiPanel::None:
        break;
    }
    ImGui::End();
}

} // namespace

// A movie owns the whole window: black everywhere, the picture scaled to fit and centred
// (letterboxed or pillarboxed by its own aspect). It goes on the foreground list so no
// panel or fade overlay can sit on top of it, and the bars never show the world behind.
void drawMovieOverlay(const kotor::BinkVideoFrame& frame, std::uint64_t texture)
{
    const ImGuiIO& io = ImGui::GetIO();
    ImDrawList* draw = ImGui::GetForegroundDrawList();
    draw->AddRectFilled(ImVec2(0.0f, 0.0f), io.DisplaySize, IM_COL32(0, 0, 0, 255));
    const kotor::MovieRect fit = kotor::fitMovie(frame.width, frame.height, io.DisplaySize.x,
                                                 io.DisplaySize.y);
    draw->AddImage(static_cast<ImTextureID>(texture), ImVec2(fit.x, fit.y),
                   ImVec2(fit.x + fit.w, fit.y + fit.h));
}

void drawFacialRigOverlay(const FacialRig& rig)
{
    ImGui::SetNextWindowPos(ImVec2(ImGui::GetIO().DisplaySize.x - 360.0f, 60.0f),
                            ImGuiCond_FirstUseEver);
    ImGui::SetNextWindowSize(ImVec2(340.0f, 80.0f), ImGuiCond_FirstUseEver);
    if (!ImGui::Begin("Lip sync rig")) {
        ImGui::End();
        return;
    }
    ImGui::Text("viseme %d: %s", rig.viseme(), rig.visemeName(rig.viseme()).c_str());
    ImGui::Text("talk clip at %.1f%% of its length", FacialRig::clipFraction(rig.viseme()) * 100.0f);
    ImGui::End();
}

// The loading screen (shipped loadscreen.gui): the image comes from loadscreens.2da row
// ARE LoadScreenID of the destination area, the hint from loadscreenhints.2da, the music
// is mus_loadscreen. The load blocks the frame loop, so two frames are presented before
// it starts. The bar shows only that loading began and is halfway: the load has no
// measurable progress. Which hint is picked is this engine's choice (not recovered).
void presentLoadScreen(RuntimeState& state, GameSession& game, GuiSystem& gui, const std::string& next)
{
    if (!state.imguiReady || state.backend == nullptr || gGuiPainter == nullptr || !state.guiInstall) {
        return;
    }
    std::int32_t screenId = 0;
    try {
        kotor::Install peek(game.installPath(), false);
        screenId = kotor::readLoadScreenId(peek, next);
    } catch (const std::exception&) {
        screenId = -1;
    }
    GuiPaintOptions options;
    options.opaqueBackdrop = true;
    options.backdropKind = "load"; // 0067a710: the load screen names "<W>x<H>load"
    std::string hint;
    if (auto data = state.guiInstall->find("loadscreens", 2017)) {
        const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "loadscreens");
        const int row = screenId >= 0 && static_cast<std::size_t>(screenId) < table.rowCount() ? screenId : 0;
        const int column = table.columnIndex("bmpresref");
        if (column >= 0) {
            options.panelFill = table.cell(static_cast<std::size_t>(row), static_cast<std::size_t>(column));
        }
    }
    if (auto data = state.guiInstall->find("loadscreenhints", 2017)) {
        const kotor::TwoDa table = kotor::TwoDa::parse(std::move(*data), "loadscreenhints");
        if (table.rowCount() > 0) {
            const std::size_t hash = std::hash<std::string>{}(next);
            const int column = table.columnIndex((hash & 1u) != 0 ? "storyhint" : "gameplayhint");
            if (column >= 0) {
                const std::string ref = table.cell((hash >> 1) % table.rowCount(), static_cast<std::size_t>(column));
                if (!ref.empty() && ref != "****") {
                    hint = game.localization().tlk().text(static_cast<std::uint32_t>(std::strtoul(ref.c_str(), nullptr, 10)));
                }
            }
        }
    }
    if (!gui.open("loadscreen")) {
        return;
    }
    gui.setText("LBL_HINT", hint);
    if (gLoadProbe != nullptr) {
        CapturedFrame warm;
        state.backend->captureFrame(warm); // GL arms its pre-swap read here
    }
    game.audio().playLoadScreenMusic();
    logInfo(concat("loading screen: module ", next, " LoadScreenID ", screenId, " image ", options.panelFill));
    for (int step = 0; step < 2; ++step) {
        gui.setValue("PB_PROGRESS", step == 0 ? 25.0f : 75.0f);
        state.backend->newFrame();
        ImGui_ImplSDL3_NewFrame();
        ImGui::NewFrame();
        const ImGuiIO& io = ImGui::GetIO();
        options.timeSeconds = ImGui::GetTime();
        gGuiPainter->paint(gui, ImGui::GetBackgroundDrawList(), io.DisplaySize.x, io.DisplaySize.y, options);
        ImGui::Render();
        std::string error;
        state.backend->renderFrame(error);
        if (gLoadProbe != nullptr && step == 1) {
            gLoadProbe->module = next;
            gLoadProbe->image = options.panelFill;
            gLoadProbe->hint = hint;
            gLoadProbe->stats = gGuiPainter->stats();
            state.backend->captureFrame(gLoadProbe->frame);
            ++gLoadProbe->shown;
        }
    }
    gui.close();
}

// The map panel's drawing: the area's lbl_map<area> art one texel per design pixel from the
// control's top left, clipped to the control (440 x 256 in the file, the 512 x 256 art loses its
// right edge; retail 00694d50 builds the map object at 512 x 256 inside the 440 x 256 view), with
// the leader's arrow (mm_barrow, 32 x 32 in 00693f60) turned to the facing at the leader's place.
// The world-to-texel mapping is Minimap::project (fitted, see Formats.h). The turn direction is retail's:
// 00578ed0's formula against the projection points art-up along the facing in all 91 mapped areas checked.
// All 117 shipped AREs have MapZoom 1, so one texel per design pixel is retail's zoom as well.
// Retail 00688100 (minimap) and 006943d0 (map screen): each unseen cell's corner gets "blackdot" (0068c100 at +0xc8c8,
// 00693f60 at +0x5c), centred, four cells wide (0073f404) and tall. Its soft alpha and blue cross make the retail grid.
void drawMapFog(GameSession& game, ImDrawList* draw, float left, float top, float scale)
{
    const MapFog* fog = game.mapFog();
    if (fog == nullptr) {
        return;
    }
    const float cellW = kotor::Scene::Minimap::kViewWidth / static_cast<float>(fog->cols) * scale;
    const float cellH = kotor::Scene::Minimap::kViewHeight / static_cast<float>(fog->rows) * scale;
    const GuiTexture* dot = gGuiPainter->texture("blackdot");
    if (dot == nullptr) {
        return;
    }
    for (int row = 0; row <= fog->rows; ++row) {
        for (int col = 0; col <= fog->cols; ++col) {
            if (fog->seen[static_cast<std::size_t>(row) * static_cast<std::size_t>(fog->cols + 1) + static_cast<std::size_t>(col)] == 0) {
                const ImVec2 low(left + static_cast<float>(col) * cellW - cellW * 2.0f, top + static_cast<float>(row) * cellH - cellH * 2.0f);
                draw->AddImage(static_cast<ImTextureID>(dot->id), low, ImVec2(low.x + cellW * 4.0f, low.y + cellH * 4.0f));
            }
        }
    }
}

namespace {

void drawAreaMap(GameSession& game, GameScreens* screens, float x0, float y0, float x1, float y1)
{
    const GuiTexture* art = gGuiPainter->texture("lbl_map" + game.scene().area);
    if (art == nullptr || art->width <= 0 || art->height <= 0) {
        return;
    }
    const float s = (x1 - x0) / kotor::Scene::Minimap::kViewWidth; // pixels per design pixel
    ImDrawList* draw = ImGui::GetBackgroundDrawList();
    draw->PushClipRect(ImVec2(x0, y0), ImVec2(x1, y1), true);
    draw->AddImage(static_cast<ImTextureID>(art->id), ImVec2(x0, y0),
                   ImVec2(x0 + static_cast<float>(art->width) * s, y0 + static_cast<float>(art->height) * s));
    drawMapFog(game, draw, x0, y0, s);
    float px0 = 0.0f;
    float py0 = 0.0f;
    float px1 = 0.0f;
    float py1 = 0.0f;
    // Retail 00692c70: whitetarget, 14x14 in (0, 0.66, 0.98) and clickable, the selected one 20x20 in
    // (0.98, 1, 0). The hit test 00693300 is that rectangle.
    if (const GuiTexture* target = gGuiPainter->texture("whitetarget"); target != nullptr && screens != nullptr) {
        const std::vector<std::size_t> pins = game.mapPins();
        for (std::size_t i = 0; i < pins.size(); ++i) {
            const kotor::Vec3 where = game.scene().entities[pins[i]].position;
            if (!game.scene().minimap.project(where.x, where.y, px0, py0)) {
                continue;
            }
            const bool picked = static_cast<int>(i) == screens->mapPinSelected();
            const float half = (picked ? 10.0f : 7.0f) * s;
            const ImVec2 low(x0 + px0 * s - half, y0 + py0 * s - half);
            const ImVec2 high(x0 + px0 * s + half, y0 + py0 * s + half);
            draw->AddImage(static_cast<ImTextureID>(target->id), low, high, ImVec2(0, 0), ImVec2(1, 1),
                           picked ? IM_COL32(250, 255, 0, 255) : IM_COL32(0, 168, 250, 255));
            if (!picked && ImGui::IsMouseClicked(ImGuiMouseButton_Left) && ImGui::IsMouseHoveringRect(low, high, false)) {
                screens->selectMapPin(static_cast<int>(i));
            }
        }
    }
    // Retail 00693f60: the party's others, lbl_mapcircle at 16x16. Tint inferred: its 007a23f0 is filled at run time.
    if (const GuiTexture* circle = gGuiPainter->texture("lbl_mapcircle")) {
        for (const std::uint32_t member : game.scriptWorld().party) {
            const std::size_t index = ScriptApi{game}.entityFor(member);
            if (index >= game.scene().entities.size()) {
                continue;
            }
            const kotor::Vec3 where = game.scene().entities[index].position;
            if (game.scene().minimap.project(where.x, where.y, px0, py0)) {
                const ImVec2 low(x0 + (px0 - 8.0f) * s, y0 + (py0 - 8.0f) * s);
                draw->AddImage(static_cast<ImTextureID>(circle->id), low, ImVec2(low.x + 16.0f * s, low.y + 16.0f * s),
                               ImVec2(0, 0), ImVec2(1, 1), IM_COL32(0, 255, 255, 255));
            }
        }
    }
    const kotor::Vec3 at = game.position();
    const float yaw = game.yaw();
    const GuiTexture* arrow = gGuiPainter->texture("mm_barrow");
    if (arrow != nullptr && game.scene().minimap.project(at.x, at.y, px0, py0)
        && game.scene().minimap.project(at.x + std::cos(yaw), at.y + std::sin(yaw), px1, py1)) {
        const float turn = std::atan2(py1 - py0, px1 - px0) + 1.5707963f;
        const float cx = x0 + px0 * s;
        const float cy = y0 + py0 * s;
        const float half = 16.0f * s;
        const float c = std::cos(turn);
        const float sn = std::sin(turn);
        const auto corner = [&](float lx, float ly) { return ImVec2(cx + lx * c - ly * sn, cy + lx * sn + ly * c); };
        draw->AddImageQuad(static_cast<ImTextureID>(arrow->id), corner(-half, -half), corner(half, -half),
                           corner(half, half), corner(-half, half), ImVec2(0, 0), ImVec2(1, 0), ImVec2(1, 1),
                           ImVec2(0, 1), IM_COL32_WHITE);
    }
    draw->PopClipRect();
}

} // namespace

void drawGuiScreenOverlay(GuiSystem& gui, GameSession& game, bool& requestChargen,
                          const std::function<bool(const std::string&)>& actionHandler /* = {} */,
                          ChargenVisuals* visuals /* = nullptr */)
{
    const kotor::GuiScreen* screen = gui.screen();
    if (screen == nullptr || gGuiPainter == nullptr) {
        return;
    }
    ImGuiIO& io = ImGui::GetIO();
    ImDrawList* draw = ImGui::GetBackgroundDrawList();
    if (visuals != nullptr && visuals->frontEnd != nullptr) {
        visuals->frontEnd->update(io.DeltaTime);
    }
    const GuiView view = gGuiPainter->layout(*screen, io.DisplaySize.x, io.DisplaySize.y);
    pumpGuiInput(gui, view);

    // 3D model controls (classsel 3D_MODELn, portcust LBL_HEAD) are drawn by the backend
    // underneath the UI: their rectangles stay open in the backdrop and the controls draw
    // nothing themselves.
    const bool previewScreen = visuals != nullptr && visuals->preview != nullptr;
    GuiPaintOptions options;
    options.timeSeconds = ImGui::GetTime();
    // An in-game screen is drawn over the world (a container is a popup over it).
    options.opaqueBackdrop = !(visuals != nullptr && visuals->gameScreens != nullptr && visuals->gameScreens->open());
    // The surround art each panel class names (0040a900 / its table at 0073ad80): the galaxy map
    // 00695180, the store 006c1c00 and both Pazaak screens 006808a0 / 00681a90 set their own.
    {
        const std::string& name = gui.screenName();
        if (name == "galaxymap") {
            options.backdropKind = "map";
        } else if (name == "store") {
            options.backdropKind = "store";
        } else if (name == "pazaakgame" || name == "pazaaksetup" || name == "pazaakwager" || name == "pazaak_notice"
                   || name == "pazaak_ask" || name == "pazaak_help") {
            // The Pazaak message boxes are modals over the table: its surround stays (req_pazaak_set_result).
            // A box is no whole-window panel, so the surround is asked for outright.
            options.backdropKind = "pazaak";
            options.opaqueBackdrop = true;
        }
    }
    if (previewScreen) {
        visuals->rects.clear();
    }
    // The main menu's model scene fills the whole window behind the panel.
    const bool menuScreen = visuals != nullptr && visuals->menu != nullptr && visuals->menu->ready()
        && visuals->backend != nullptr && visuals->backend->supportsPreview()
        && gui.screenName().rfind("mainmenu", 0) == 0;
    std::vector<PreviewView> menuViews;
    if (menuScreen) {
        if (!visuals->menuStaged) {
            std::string stageError;
            visuals->backend->setScene(nullptr);
            if (visuals->backend->setPreviewScene(&visuals->menu->scene(), stageError)) {
                visuals->menuStaged = true;
            } else {
                logWarn(concat("main menu scene upload failed: ", stageError));
            }
        }
        if (visuals->menuStaged) {
            options.skipPanelFill = true;
            // The model view is the panel's design rectangle (800x600): the art in the model
            // lines up with the GUI controls only at that aspect, the rest stays black.
            options.holes.push_back({std::round(view.pxX(0.0f)), std::round(view.pxY(0.0f)),
                                     std::round(view.pxX(view.baseWidth)), std::round(view.pxY(view.baseHeight))});
            if (visuals->menu->advance(io.DeltaTime)) {
                visuals->backend->refreshPreviewMeshes();
            }
        }
    } else if (visuals != nullptr && visuals->menuStaged) {
        visuals->menuStaged = false;
        visuals->uploadedRevision = UINT32_MAX; // the chargen stage uploads its own scene again
        visuals->backend->setPreviewViews({});
    }
    options.controlHook = [&](const kotor::GuiControl& control, float x0, float y0, float x1, float y1) {
        if (menuScreen && visuals->menuStaged && control.tag == "LBL_3DVIEW") {
            const ImVec2 fb = io.DisplayFramebufferScale;
            menuViews.push_back(visuals->menu->view(static_cast<int>(std::lround(x0 * fb.x)),
                                                    static_cast<int>(std::lround(y0 * fb.y)),
                                                    static_cast<int>(std::lround((x1 - x0) * fb.x)),
                                                    static_cast<int>(std::lround((y1 - y0) * fb.y))));
            return true;
        }
        const bool modelControl = previewScreen && isPreviewTag(control.tag)
            && visuals->preview->entityForTag(control.tag) >= 0;
        if (modelControl) {
            const ImVec2 fb = io.DisplayFramebufferScale;
            PreviewRect rect;
            rect.tag = control.tag;
            rect.x = static_cast<int>(std::lround(std::round(x0) * fb.x));
            rect.y = static_cast<int>(std::lround(std::round(y0) * fb.y));
            rect.width = static_cast<int>(std::lround(std::round(x1) * fb.x)) - rect.x;
            rect.height = static_cast<int>(std::lround(std::round(y1) * fb.y)) - rect.y;
            visuals->rects[control.tag] = rect;
            return true;
        }
        if (visuals != nullptr && visuals->gameScreens != nullptr && control.tag == "LBL_Map"
            && gui.screenName() == "map") {
            drawAreaMap(game, visuals->gameScreens, x0, y0, x1, y1);
            return true;
        }
        if (visuals != nullptr && control.tag == "LBL_PORTRAIT") {
            const std::uint64_t texture = visuals->portraitTexture(visuals->portraitResref);
            if (texture != 0) {
                ImGui::GetBackgroundDrawList()->AddImage(static_cast<ImTextureID>(texture),
                                                         ImVec2(x0, y0), ImVec2(x1, y1));
                return true;
            }
        }
        return false;
    };
    // The holes must be known before the backdrop: collect them with a dry pass.
    if (previewScreen) {
        const GuiView* at = &view;
        std::function<void(const kotor::GuiControl&)> collect = [&](const kotor::GuiControl& control) {
            if (isPreviewTag(control.tag) && visuals->preview->entityForTag(control.tag) >= 0) {
                // Whole pixels: the art around a hole is clipped to bands, and a scissor at a fractional
                // edge loses a row (the world shows through it), and the view below must end at the same row.
                options.holes.push_back({std::round(at->pxX(static_cast<float>(control.extent.left))),
                                         std::round(at->pxY(static_cast<float>(control.extent.top))),
                                         std::round(at->pxX(static_cast<float>(control.extent.left + control.extent.width))),
                                         std::round(at->pxY(static_cast<float>(control.extent.top + control.extent.height)))});
            }
            for (const kotor::GuiControl& child : control.children) {
                collect(child);
            }
        };
        for (const kotor::GuiControl& control : screen->controls) {
            collect(control);
        }
        // A popup over the sheet (the level-up's granted feats, req_levelup_granted) keeps the sheet's model
        // showing below it: the screens under the popup keep their model holes, in their own layout.
        for (std::size_t layer = 0; layer < gui.underlayCount(); ++layer) {
            if (const kotor::GuiScreen* below = gui.underlayScreen(layer)) {
                const GuiView belowView = gGuiPainter->layout(*below, io.DisplaySize.x, io.DisplaySize.y);
                at = &belowView;
                for (const kotor::GuiControl& control : below->controls) {
                    collect(control);
                }
                at = &view;
            }
        }
    }
    const std::size_t holeCount = options.holes.size();
    gGuiPainter->paint(gui, draw, io.DisplaySize.x, io.DisplaySize.y, options);
    (void)holeCount;
    if (menuScreen && visuals->menuStaged) {
        visuals->backend->setPreviewViews(menuViews);
    }
    if (previewScreen && visuals->backend != nullptr) {
        std::vector<PreviewRect> rectList;
        for (const auto& entry : visuals->rects) {
            rectList.push_back(entry.second);
        }
        visuals->backend->setPreviewViews(visuals->preview->views(rectList));
    }
    if (!gui.lastAction().empty()) {
        const std::string action = gui.lastAction();
        gui.clearActions();
        if (gui.screenName() == "optionsingame"
            && (GameScreens::tabPanel(action) != UiPanel::None || action == "BTN_OPT")) {
            // The pause menu's own page tabs: another page leaves it, its own does nothing.
            if (const UiPanel page = GameScreens::tabPanel(action); page != UiPanel::None) {
                gui.close();
                game.setUiPanel(page);
            }
        } else if (actionHandler && actionHandler(action)) {
            // The chargen flow consumed the control.
        } else if (visuals != nullptr && visuals->gameScreens != nullptr && visuals->gameScreens->action(action)) {
            // An in-game shipped screen consumed the control.
        } else if (visuals != nullptr && visuals->frontEnd != nullptr && visuals->frontEnd->action(action)) {
            // The shipped front-end screen consumed the control.
        } else if (!game.applyGuiAction(action)) {
            if (action == "BTN_NEWGAME") {
                gui.close();
                requestChargen = true;
            }
        }
    }
}

void drawChargenUi(Chargen& chargen, GameSession& game, bool& active)
{
    ImGui::SetNextWindowPos(ImVec2(40.0f, 40.0f), ImGuiCond_FirstUseEver);
    ImGui::SetNextWindowSize(ImVec2(620.0f, 500.0f), ImGuiCond_FirstUseEver);
    ImGui::Begin("Character Generation", nullptr, ImGuiWindowFlags_NoCollapse);
    ImGui::TextWrapped("Build a level-1 character. The same state machine is used by --chargen-test.");
    ImGui::Separator();
    const Rules& rules = game.rules();
    switch (chargen.step()) {
    case Chargen::Step::Class:
        ImGui::TextUnformatted("Choose a class");
        for (std::int32_t id = 0; id < chargen.classCount(); ++id) {
            if (ImGui::Selectable(rules.className(id).c_str(), chargen.classId() == id)) {
                chargen.selectClass(id);
            }
        }
        ImGui::Text("Class: %s", rules.className(chargen.classId()).c_str());
        break;
    case Chargen::Step::Abilities: {
        ImGui::Text("Points remaining: %d", chargen.pointsRemaining());
        static const char* labels[] = {"STR", "DEX", "CON", "INT", "WIS", "CHA"};
        for (int i = 0; i < 6; ++i) {
            ImGui::Text("%s %d", labels[i], chargen.attribute(i));
            ImGui::SameLine();
            if (ImGui::SmallButton((std::string(" -##a") + std::to_string(i)).c_str())) {
                chargen.adjustAttribute(i, -1);
            }
            ImGui::SameLine();
            if (ImGui::SmallButton((std::string(" +##a") + std::to_string(i)).c_str())) {
                chargen.adjustAttribute(i, 1);
            }
        }
        break;
    }
    case Chargen::Step::Skills: {
        ImGui::Text("Skill points remaining: %d", chargen.skillPointsRemaining());
        ImGui::BeginChild("skills", ImVec2(0.0f, 340.0f), true);
        for (std::int32_t i = 0; i < rules.skillCount(); ++i) {
            ImGui::Text("%-14s %d%s", rules.skillName(i).c_str(), chargen.skillRank(i),
                        rules.skillIsClassSkill(chargen.classId(), i) ? " *" : "");
            ImGui::SameLine();
            if (ImGui::SmallButton((std::string(" -##s") + std::to_string(i)).c_str())) {
                chargen.adjustSkill(i, -1);
            }
            ImGui::SameLine();
            if (ImGui::SmallButton((std::string(" +##s") + std::to_string(i)).c_str())) {
                chargen.adjustSkill(i, 1);
            }
        }
        ImGui::EndChild();
        break;
    }
    case Chargen::Step::Feats: {
        ImGui::Text("Feat points remaining: %d", chargen.featPointsRemaining());
        ImGui::BeginChild("feats", ImVec2(0.0f, 340.0f), true);
        for (const std::int32_t feat : chargen.availableFeats()) {
            const bool selected = chargen.featSelected(feat);
            if (ImGui::Selectable((std::to_string(feat) + " " + rules.featName(feat)).c_str(),
                                  selected)) {
                chargen.toggleFeat(feat);
            }
        }
        ImGui::EndChild();
        break;
    }
    case Chargen::Step::Portrait: {
        const PortraitInfo portrait = chargen.portrait();
        ImGui::Text("Portrait %d: %s", chargen.portraitIndex(), portrait.resref.c_str());
        ImGui::Text("Appearance row: %u", portrait.appearance);
        if (ImGui::Button("Previous")) {
            chargen.cyclePortrait(-1);
        }
        ImGui::SameLine();
        if (ImGui::Button("Next")) {
            chargen.cyclePortrait(1);
        }
        break;
    }
    case Chargen::Step::Name: {
        static char nameBuffer[32] = "Player";
        if (ImGui::InputText("Name", nameBuffer, sizeof(nameBuffer))) {
            chargen.setName(nameBuffer);
        }
        ImGui::Text("Name: %s", chargen.name().c_str());
        break;
    }
    case Chargen::Step::Done: {
        const CharacterSheet sheet = chargen.build();
        ImGui::Text("Class: %s", rules.className(sheet.classId).c_str());
        ImGui::Text("Name: %s", sheet.name.c_str());
        ImGui::Text("HP: %d  FP: %d", sheet.maxHp, sheet.maxFp);
        ImGui::Text("STR %d DEX %d CON %d INT %d WIS %d CHA %d",
                    sheet.str, sheet.dex, sheet.con, sheet.intel, sheet.wis, sheet.cha);
        if (ImGui::Button("Start Game")) {
            game.applyCharacter(sheet);
            game.setPlayerAppearance(static_cast<std::uint32_t>(std::max(0, chargen.appearanceId())),
                                     chargen.name());
            game.setThirdPerson(true);
            active = false;
        }
        break;
    }
    }
    ImGui::Separator();
    if (chargen.step() != Chargen::Step::Done) {
        if (ImGui::Button("Next")) {
            chargen.next();
        }
    }
    ImGui::SameLine();
    if (ImGui::Button("Back")) {
        chargen.back();
    }
    ImGui::SameLine();
    if (ImGui::Button("Cancel")) {
        active = false;
    }
    ImGui::End();
}

// Script-driven fade (SetGlobalFadeOut/In) over the whole screen, and the
// galaxy map panel ShowGalaxyMap opens. Picking a planet runs the map script.
void drawWorldStateOverlay(GameSession& game)
{
    const ImGuiIO& io = ImGui::GetIO();
    const FadeState& fade = game.fade();
    if (fade.opacity > 0.0f && io.DisplaySize.x > 0.0f && io.DisplaySize.y > 0.0f) {
        const auto channel = [](float value) {
            return static_cast<int>(std::clamp(value, 0.0f, 1.0f) * 255.0f);
        };
        ImGui::GetForegroundDrawList()->AddRectFilled(
            ImVec2(0.0f, 0.0f), io.DisplaySize,
            IM_COL32(channel(fade.color[0]), channel(fade.color[1]), channel(fade.color[2]),
                     channel(fade.opacity)));
    }
    if (!game.galaxyMapOpen()) {
        return;
    }
    ImGui::SetNextWindowPos(ImVec2(io.DisplaySize.x * 0.5f - 160.0f, 80.0f), ImGuiCond_Appearing);
    ImGui::Begin("Galaxy Map", nullptr, ImGuiWindowFlags_AlwaysAutoResize);
    const GalaxyMapState& map = game.galaxyMap();
    for (const auto& [planet, name] : game.galaxyPlanetNames()) {
        const auto slot = static_cast<std::size_t>(planet);
        if (!map.available[slot]) {
            continue;
        }
        const std::string label = name + (planet == map.highlighted ? "  (current)" : "");
        ImGui::BeginDisabled(!map.selectable[slot]);
        if (ImGui::Button(label.c_str(), ImVec2(300.0f, 0.0f))) {
            game.selectPlanet(planet);
        }
        ImGui::EndDisabled();
    }
    if (ImGui::Button("Close", ImVec2(300.0f, 0.0f))) {
        game.closeGalaxyMap();
    }
    ImGui::End();
}

// The active remaster upscaler for the performance overlays (set each frame from the backend).
std::string gRemasterUpscalerLine;

namespace {

void drawSlicePanel(GameSession& game, float fps, const std::string& prompt)
{
    ImGui::SetNextWindowPos(ImVec2(16.0f, 16.0f), ImGuiCond_FirstUseEver);
    ImGui::SetNextWindowSize(ImVec2(470.0f, 0.0f), ImGuiCond_FirstUseEver);
    ImGui::Begin("KotOR Remaster - Playable Slice", nullptr, ImGuiWindowFlags_AlwaysAutoResize);
    drawPcPortrait(game, 48.0f);
    ImGui::Text("Module: %s  Area: %s", game.module().c_str(), game.scene().area.c_str());
    const kotor::Vec3 steeredAt = game.controlledPosition();
    ImGui::Text("Position: %.2f %.2f %.2f  %s", steeredAt.x, steeredAt.y, steeredAt.z,
                game.grounded() ? "grounded" : "airborne");
    ImGui::Text("FPS: %.1f", fps);
    if (!gRemasterUpscalerLine.empty()) {
        ImGui::Text("Upscaler: %s", gRemasterUpscalerLine.c_str());
    }
    // The party strip: one button per creature the player may take control of
    // (Tab cycles the same list). The highlighted one is steered.
    for (const int npc : game.selectableLeaders()) {
        const bool steered = npc == game.partyTable().controlled;
        const std::string label = npc == kNpcPlayer
            ? std::string("PC")
            : game.partyTable().npcs[static_cast<std::size_t>(npc)].tag;
        if (steered) {
            ImGui::PushStyleColor(ImGuiCol_Button, ImVec4(0.20f, 0.45f, 0.75f, 1.0f));
        }
        if (ImGui::Button((label + "##leader" + std::to_string(npc)).c_str())) {
            game.selectLeaderNpc(npc);
        }
        if (steered) {
            ImGui::PopStyleColor();
        }
        ImGui::SameLine();
    }
    ImGui::NewLine();
    ImGui::Text("HP: %d / %d", game.controlledHp(), game.controlledMaxHp());
    ImGui::ProgressBar(static_cast<float>(game.controlledHp())
                           / static_cast<float>(std::max(1, game.controlledMaxHp())),
                       ImVec2(-1.0f, 0.0f));
    if (game.combatTarget() != UINT32_MAX) {
        ImGui::TextColored(ImVec4(1.0f, 0.55f, 0.35f, 1.0f), "Target: %s", game.combatTargetName().c_str());
    }
    if (!prompt.empty()) {
        ImGui::TextColored(ImVec4(1.0f, 0.85f, 0.35f, 1.0f), "%s", prompt.c_str());
    }
    ImGui::Separator();
    ImGui::TextUnformatted("WASD move, mouse look, Shift run, Space jump");
    ImGui::TextUnformatted("E interact, F attack, Tab next party member, P pazaak");
    ImGui::TextUnformatted("F5 save, F9 load, F1 mouse, Esc quit");
    ImGui::Text("Triangles: %zu  Collision facets: %zu  Entities: %zu",
                game.scene().indices.size() / 3, game.scene().collision.size(), game.scene().entities.size());
    if (!game.combatLog().empty()) {
        ImGui::Separator();
        ImGui::TextUnformatted("Recent events:");
        const std::size_t start = game.combatLog().size() > 6 ? game.combatLog().size() - 6 : 0;
        for (std::size_t i = start; i < game.combatLog().size(); ++i) {
            ImGui::TextWrapped("%s", game.combatLog()[i].c_str());
        }
    }
    ImGui::End();
}

} // namespace

void drawGameUi(GameSession& game, float fps, const std::string& prompt, bool developerPanel)
{
    // A minigame's HUD is its shipped models: no slice panel or walking crosshair over it.
    const bool miniGame = game.miniGameActive();
    if (!miniGame && developerPanel) {
        drawSlicePanel(game, fps, prompt);
    }

    if (game.dialogue().active && developerPanel) {
        ImGui::SetNextWindowPos(ImVec2(16.0f, 390.0f), ImGuiCond_FirstUseEver);
        ImGui::SetNextWindowSize(ImVec2(760.0f, 0.0f), ImGuiCond_FirstUseEver);
        ImGui::Begin("Dialogue", nullptr, ImGuiWindowFlags_AlwaysAutoResize);
        ImGui::TextColored(ImVec4(0.95f, 0.86f, 0.55f, 1.0f), "%s", game.dialogue().speaker.c_str());
        ImGui::TextWrapped("%s", game.dialogue().text.c_str());
        ImGui::Separator();
        int chosen = -1;
        for (std::size_t i = 0; i < game.dialogue().options.size(); ++i) {
            const std::string label = std::to_string(i + 1) + ". " + game.dialogue().options[i].text;
            if (ImGui::Button(label.c_str(), ImVec2(-1.0f, 0.0f))) {
                chosen = static_cast<int>(i);
            }
        }
        if (chosen >= 0) {
            game.chooseDialogueOption(static_cast<std::size_t>(chosen));
        }
        ImGui::End();
    }

    drawSystemsUi(game);

    const ImGuiIO& io = ImGui::GetIO();
    // The walking crosshair belongs to the developer view; the shipped HUD has none.
    if (!miniGame && developerPanel && io.DisplaySize.x > 0.0f && io.DisplaySize.y > 0.0f) {
        ImDrawList* draw = ImGui::GetBackgroundDrawList();
        const ImVec2 centre(io.DisplaySize.x * 0.5f, io.DisplaySize.y * 0.5f);
        draw->AddLine(ImVec2(centre.x - 6.0f, centre.y), ImVec2(centre.x + 6.0f, centre.y), IM_COL32(235, 235, 235, 160));
        draw->AddLine(ImVec2(centre.x, centre.y - 6.0f), ImVec2(centre.x, centre.y + 6.0f), IM_COL32(235, 235, 235, 160));
    }
}

// --capture-action: what a gallery shot does to the world on a chosen frame.
void runCaptureActions(GameSession& game, IRenderBackend& backend, const std::string& actions, std::uint64_t frame)
{
    std::size_t start = 0;
    while (start < actions.size()) {
        const std::size_t comma = actions.find(',', start);
        const std::string action = actions.substr(start, comma == std::string::npos ? std::string::npos : comma - start);
        start = comma == std::string::npos ? actions.size() : comma + 1u;
        const std::size_t at = action.find('@');
        if (at == std::string::npos || std::strtoull(action.c_str() + at + 1u, nullptr, 10) != frame) {
            continue;
        }
        kotor::Scene& scene = game.scene();
        const auto nthFromEntry = [&](kotor::EntityKind kind, std::size_t n) {
            std::vector<std::size_t> found;
            for (std::size_t i = 0; i < scene.entities.size(); ++i) {
                if (scene.entities[i].kind == kind && !scene.entities[i].dead) {
                    found.push_back(i);
                }
            }
            std::stable_sort(found.begin(), found.end(), [&](std::size_t a, std::size_t b) {
                return kotor::length(scene.entities[a].position - scene.entry)
                    < kotor::length(scene.entities[b].position - scene.entry);
            });
            return n < found.size() ? found[n] : static_cast<std::size_t>(-1);
        };
        if (action.rfind("place:", 0) == 0) {
            // place:<tag or pc>:x:y:z:facing, to stage actors where a paired retail frame has them.
            const std::size_t tagEnd = action.find(':', 6u);
            if (tagEnd != std::string::npos && tagEnd < at) {
                std::string numbers = action.substr(tagEnd + 1u, at - tagEnd - 1u);
                char* cursor = numbers.data();
                const float x = std::strtof(cursor, &cursor);
                const float y = std::strtof(cursor + 1, &cursor);
                const float z = std::strtof(cursor + 1, &cursor);
                const float facing = std::strtof(cursor + 1, &cursor);
                const std::string tag = action.substr(6u, tagEnd - 6u);
                const std::size_t named = tag == "pc" ? game.controlledEntity() : game.findEntity(tag);
                if (named < scene.entities.size()) {
                    scene.entities[named].position = {x, y, z};
                    scene.entities[named].bearing = facing;
                    logInfo(concat("capture action: ", action));
                }
            }
        } else if (action.rfind("door:", 0) == 0) {
            const std::size_t door = nthFromEntry(kotor::EntityKind::Door, std::strtoul(action.c_str() + 5, nullptr, 10));
            if (door != static_cast<std::size_t>(-1)) {
                scene.entities[door].locked = false;
                const auto outcome = game.openDoor(door);
                logInfo(concat("capture action: ", action, " ", scene.entities[door].tag, " outcome ",
                               static_cast<int>(outcome), " clip '", game.animationName(door), "'"));
            }
        } else if (action.rfind("equip:", 0) == 0) {
            const std::size_t split = action.find(':', 6u);
            if (split == std::string::npos || split > at) {
                continue;
            }
            const std::size_t creature = nthFromEntry(kotor::EntityKind::Creature, std::strtoul(action.c_str() + 6, nullptr, 10));
            if (creature != static_cast<std::size_t>(-1)) {
                kotor::Entity& entity = scene.entities[creature];
                entity.weaponModel = action.substr(split + 1u, at - split - 1u);
                entity.offhandModel.clear();
                kotor::rebuildEntityWeapons(scene, game.install(), creature);
                logInfo(concat("capture action: ", action, " on ", entity.tag, " attach '", entity.weaponAttach, "'"));
            }
        } else if (action.rfind("disguise:", 0) == 0) {
            // disguise:<appearance row>: a real EffectDisguise on the player, as k_ptar_sitharm applies it.
            ScriptApi api{game};
            EffectData disguise;
            disguise.type = 62;
            disguise.args.push_back(script::Value::makeInt(std::strtol(action.c_str() + 9, nullptr, 10)));
            const std::int64_t id = api.sim().engine.add(std::move(disguise));
            applyEffectRecord(api, 2, id, api.pc(), 0.0f, api.pc(), -1);
            logInfo(concat("capture action: ", action));
        } else if (action.rfind("equipitem:", 0) == 0) {
            // equipitem:<resref>: a real equip through the rules, so clips follow the item.
            const std::string item = action.substr(10u, at - 10u);
            game.giveItem(item, ScriptApi{game}.pc());
            const bool done = game.equipItem(item);
            logInfo(concat("capture action: ", action, done ? " ok" : " FAILED"));
        } else if (action.rfind("dumpai@", 0) == 0) {
            // What each creature is doing, to read a paired fight against the retail frames.
            ScriptApi api{game};
            logInfo(concat("ai camera yaw ", game.yaw(), " at frame ", frame, " timers ", game.scriptWorld().timers.size(),
                           " paused ", game.dialoguePaused(), " entry ", game.dialogue().entry, " camera ",
                           game.dialogue().cameraId, " options ", game.dialogue().options.size(), " age ", game.dialogueEntryAge(),
                           " auto ", game.dialogueAutoAdvance()));
            for (std::size_t i = 0; i < scene.entities.size(); ++i) {
                const kotor::Entity& e = scene.entities[i];
                if (e.kind != kotor::EntityKind::Creature || e.faction == 5) {
                    continue;
                }
                const std::uint32_t object = game.objectForEntityIndex(i);
                const ActorState& actor = api.actor(object);
                logInfo(concat("ai ", e.tag, " at ", e.position.x, ",", e.position.y, " bearing ", e.bearing,
                               " faction ", e.faction, " hp ", e.hitPoints, " dead ", e.dead,
                               " queue ", actor.queue.size(), " combat ", actor.combat.inCombat,
                               " clip '", game.animationName(i), "'"));
            }
        } else if (action.rfind("cam@", 0) == 0) {
            // The camera in force, to read a paired shot against retail's logged eye.
            const SceneCamera view = game.camera();
            logInfo(concat("cam ", frame, " eye ", view.eye.x, ",", view.eye.y, ",", view.eye.z, " fwd ",
                           view.forward.x, ",", view.forward.y, ",", view.forward.z));
        } else if (action.rfind("notutor@", 0) == 0) {
            // A retail save has seen its tutorial popups; a fresh run would stop at each.
            game.setTutorialWindowsEnabledForTest(false);
            logInfo(concat("capture action: ", action));
        } else if (action.rfind("store:", 0) == 0) {
            // store:<tag>@N opens that merchant, as retail's OpenStore on the same store (paired store shots).
            const bool done = game.openStoreByTag(action.substr(6u, at - 6u));
            logInfo(concat("capture action: ", action, done ? " ok" : " FAILED"));
        } else if (action.rfind("galaxy:", 0) == 0) {
            // galaxy:<planet>@N is ShowGalaxyMap(planet) (paired galaxy shots).
            game.showGalaxyMap(static_cast<std::int32_t>(std::strtol(action.c_str() + 7, nullptr, 10)));
            logInfo(concat("capture action: ", action));
        } else if (action.rfind("align:", 0) == 0) {
            // align:<0..100>@N sets the PC's alignment (paired character sheet shots).
            game.setAlignment(static_cast<std::int32_t>(std::strtol(action.c_str() + 6, nullptr, 10)));
            logInfo(concat("capture action: ", action));
        } else if (action.rfind("attack@", 0) == 0) {
            // attack@N, so a paired combat burst can start at a known frame.
            game.attackNearestHostile();
            logInfo(concat("capture action: ", action));
        } else if (runAnimationCaptureAction(game, action.substr(0, at))) {
            logInfo(concat("capture action: ", action));
        } else if (action.rfind("fullupload", 0) == 0) {
            const auto begin = std::chrono::steady_clock::now();
            backend.setScene(&scene);
            logInfo(concat("scene upload: ", std::chrono::duration<double, std::milli>(
                                                 std::chrono::steady_clock::now() - begin).count(), " ms"));
        }
    }
}

// The remaster options panel (F10, --remaster-options): the single "FSR upscaling" choice (FSR 4 ML preferred)
// with the active upscaler as live text beside it, the quality preset and sharpness. Changes apply at once.
void drawRemasterOptionsPanel(RemasterSettings& settings, IRenderBackend& backend, bool& open)
{
    const ImGuiIO& io = ImGui::GetIO();
    ImGui::SetNextWindowPos(ImVec2(io.DisplaySize.x - 24.0f, 24.0f), ImGuiCond_FirstUseEver, ImVec2(1.0f, 0.0f));
    if (!ImGui::Begin("Remaster options", &open, ImGuiWindowFlags_AlwaysAutoResize)) {
        ImGui::End();
        return;
    }
    bool changed = false;
    bool fsr = settings.upscaler == RemasterUpscaler::Fsr;
    if (ImGui::Checkbox("FSR upscaling", &fsr)) {
        settings.upscaler = fsr ? RemasterUpscaler::Fsr : RemasterUpscaler::Bilinear;
        changed = true;
    }
    ImGui::SameLine();
    const std::string active = backend.remasterUpscaler();
    ImGui::TextUnformatted(active.empty() ? "(remaster frame off)" : active.c_str());
    static const char* const kQualities[] = {"Native AA", "Quality", "Balanced", "Performance", "Ultra performance"};
    int quality = std::min(static_cast<int>(settings.quality), 4);
    if (settings.upscaler == RemasterUpscaler::Fsr && ImGui::Combo("Quality", &quality, kQualities, 5)) {
        settings.quality = static_cast<RemasterQuality>(quality);
        changed = true;
    }
    if (settings.upscaler == RemasterUpscaler::Fsr) {
        changed |= ImGui::SliderFloat("Sharpness", &settings.sharpness, 0.0f, 1.0f, "%.2f");
    }
    if (changed) {
        backend.setRemaster(settings);
    }
    ImGui::End();
}

// A one-time notice (an upscaler fallback engaged): bottom centre for eight seconds of frames.
void drawRemasterNotice(const std::string& text, int framesLeft)
{
    if (text.empty() || framesLeft <= 0) {
        return;
    }
    const ImGuiIO& io = ImGui::GetIO();
    ImGui::SetNextWindowPos(ImVec2(io.DisplaySize.x * 0.5f, io.DisplaySize.y - 48.0f), ImGuiCond_Always,
                            ImVec2(0.5f, 1.0f));
    ImGui::SetNextWindowBgAlpha(0.8f);
    ImGui::Begin("##remaster_notice", nullptr,
                 ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_AlwaysAutoResize | ImGuiWindowFlags_NoInputs
                     | ImGuiWindowFlags_NoSavedSettings | ImGuiWindowFlags_NoFocusOnAppearing | ImGuiWindowFlags_NoNav);
    // Long notices (safe mode names every feature it turned off) wrap inside the screen.
    ImGui::PushTextWrapPos(std::max(io.DisplaySize.x * 0.9f - 2.0f * ImGui::GetStyle().WindowPadding.x, 64.0f));
    ImGui::TextUnformatted(text.c_str());
    ImGui::PopTextWrapPos();
    ImGui::End();
}

// The HDR calibration panel (--remaster-hdr-calibrate): the output pass shows the calibration pattern
// (shaders/remaster_hdr.frag) while these sliders move its levels live; Save writes remaster.hdr_* to settings.ini.
void drawHdrCalibrationPanel(RemasterSettings& settings, IRenderBackend& backend, const std::filesystem::path& file)
{
    // Top right, clear of the black-floor steps the eye (and check_remaster_hdr.py) reads on the left.
    ImGui::SetNextWindowPos(ImVec2(ImGui::GetIO().DisplaySize.x - 24.0f, 24.0f), ImGuiCond_FirstUseEver,
                            ImVec2(1.0f, 0.0f));
    ImGui::Begin("HDR calibration", nullptr, ImGuiWindowFlags_AlwaysAutoResize);
    ImGui::TextUnformatted(backend.remasterStatus().c_str());
    ImGui::Separator();
    bool changed = false;
    ImGui::TextUnformatted("Peak: raise until the square inside the bright box disappears, then step back.");
    changed |= ImGui::SliderFloat("Peak nits (0 = reported)", &settings.hdrPeak, 0.0f, 4000.0f, "%.0f");
    ImGui::TextUnformatted("Paper white: UI, HUD and movies; the two middle patches should match.");
    changed |= ImGui::SliderFloat("Paper white nits", &settings.hdrPaperWhite, 80.0f, 500.0f, "%.0f");
    ImGui::TextUnformatted("Black floor: the first steps of the top band should just separate.");
    changed |= ImGui::SliderFloat("Black floor nits", &settings.hdrBlack, 0.0f, 1.0f, "%.3f");
    changed |= ImGui::Checkbox("Wide gamut (unmapped Rec.709 in Rec.2020)", &settings.hdrWideGamut);
    if (changed) {
        if (settings.hdrPeak > 0.0f && settings.hdrPeak < 200.0f) {
            settings.hdrPeak = 200.0f;
        }
        backend.setRemaster(settings);
    }
    if (ImGui::Button("Save")) {
        if (file.empty() || !writeRemasterHdrSettings(file, settings)) {
            logWarn("HDR calibration: settings not saved");
        } else {
            logInfo(concat("HDR calibration saved: ", file.string()));
        }
    }
    ImGui::SameLine();
    if (ImGui::Button("Close")) {
        settings.hdrCalibrate = false;
        backend.setRemaster(settings);
    }
    ImGui::End();
}


} // namespace app_detail
} // namespace ke
