#pragma once

#include "app/Application.h"
#include "app/FramePacer.h"
#include "app/InputScript.h"
#include "app/Soak.h"
#include "app/WalkTools.h"

#include "audio/Output.h"
#include "audio/Reverb.h"
#include "audio/ReverbGate.h"
#include "core/Log.h"
#include "game/QuestGraph.h"
#include "game/Ambience.h"
#include "game/AnimationFamily.h"
#include "game/WorldFamily.h"
#include "game/TextureAudit.h"
#include "game/AudioSystem.h"
#include "game/BugParity.h"
#include "game/Chargen.h"
#include "game/ChargenGui.h"
#include "game/ChargenPreview.h"
#include "game/Factions.h"
#include "game/GameSession.h"
#include "game/GuiFrame.h"
#include "game/GuiPaint.h"
#include "game/GuiSystem.h"
#include "game/DialogueScreen.h"
#include "game/GameScreens.h"
#include "game/Hud.h"
#include "game/FrontEnd.h"
#include "game/FrontEndGate.h"
#include "game/MenuScene.h"
#include "game/Minigames.h"
#include "game/Pathfinding.h"
#include "game/StateTrace.h"
#include "kotor/BinkDecoder.h"
#include "kotor/Formats.h"
#include "kotor/GffWrite.h"
#include "kotor/ResourceMisses.h"
#include "kotor/Gui.h"
#include "kotor/SaveGame.h"
#include "kotor/TextureCache.h"
#include "render/Backend.h"
#include "render/Bmp.h"
#include "render/GpuSafety.h"
#include "script/Corpus.h"

#include "imgui.h"
#include "imgui_impl_sdl3.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <bit>
#include <cctype>
#include <chrono>
#include <array>
#include <cstdint>
#include <cstdlib>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <random>
#include <set>
#include <sstream>
#include <string>
#include <tuple>
#include <vector>

namespace ke {
namespace app_detail {

constexpr const char* kEngineVersion = "0.1.0";

struct RuntimeState {
    SDL_Window* window = nullptr;
    std::unique_ptr<IRenderBackend> backend;
    bool imguiReady = false;
    BackendKind activeBackend = BackendKind::Null;
    std::unique_ptr<kotor::Install> guiInstall;
    std::unique_ptr<GuiSystem> guiSystem;
    std::unique_ptr<GuiPainter> guiPainter;
    bool requestChargen = false;
    std::shared_ptr<kotor::TextureCache> textureCache; // remaster.hires_textures (null: Classic)
};

// Window-side companions of the chargen screens: portrait art uploaded as backend UI
// images, and the 3D model controls' rectangles (physical pixels) for the backend's
// preview pass. Also feeds the PC portrait shown in the HUD and character panel.
struct ChargenVisuals {
    IRenderBackend* backend = nullptr;
    PortraitImages* portraits = nullptr;
    ChargenPreview* preview = nullptr;
    MenuScene* menu = nullptr;                      // the main menu's 3D scene
    FrontEnd* frontEnd = nullptr;                   // menu, options, load/save, movies, credits
    GameScreens* gameScreens = nullptr;             // inventory, journal, character, store, container...
    bool menuStaged = false;                        // that scene is the backend's preview scene
    std::map<std::string, std::uint64_t> textures; // resref -> backend UI image id
    std::map<std::string, PreviewRect> rects;       // 3D control tag -> pixels, last frame
    std::uint32_t uploadedRevision = UINT32_MAX;
    std::string portraitResref;                     // last portrait drawn by the overlay

    std::uint64_t portraitTexture(const std::string& resref)
    {
        if (backend == nullptr || portraits == nullptr || resref.empty()) {
            return 0;
        }
        const auto found = textures.find(resref);
        if (found != textures.end()) {
            return found->second;
        }
        std::uint64_t id = 0;
        std::string error;
        const kotor::Image* image = portraits->image(resref);
        if (image == nullptr) {
            logWarn(concat("portrait art not found: ", resref));
        } else if (!backend->uploadUiImage(image->width, image->height, image->rgba.data(), id,
                                           error)) {
            logWarn(concat("portrait upload failed (", resref, "): ", error));
            id = 0;
        }
        textures[resref] = id;
        return id;
    }

    void syncPreviewScene()
    {
        if (backend == nullptr || preview == nullptr || uploadedRevision == preview->revision()) {
            return;
        }
        std::string error;
        if (!backend->setPreviewScene(&preview->scene(), error)) {
            logWarn(concat("preview scene upload failed: ", error));
        }
        uploadedRevision = preview->revision();
    }

    void release()
    {
        if (backend != nullptr) {
            for (auto& entry : textures) {
                if (entry.second != 0) {
                    backend->releaseUiImage(entry.second);
                }
            }
        }
        textures.clear();
    }
};

extern ChargenVisuals* gVisuals;
extern GuiPainter* gGuiPainter;
extern LoadScreenProbe* gLoadProbe; // the front-end gate's view of the loading screen
extern std::string gRemasterUpscalerLine;

void paintFloatingText(GameSession& game, ImDrawList* draw, float width, float height, float scale);
void paintTooltip(GuiSystem* tooltipGui, const std::string& text, ImDrawList* draw, float width, float height, float scale);
void paintBark(GuiSystem* barkGui, const std::string& text, ImDrawList* draw, float width, float height, float scale);
void pageKey(GameSession& game, GuiSystem* gui, GameScreens* screens, UiPanel panel);
void shuffleChargenPortraits(Chargen& chargen, const Options& options);
SDL_WindowFlags windowFlagsFor(BackendKind kind, const Options& options);
std::string buildLabel(BackendKind kind);
int runImGuiSelfTest();
void destroyRuntime(RuntimeState& state);
void drawDebugUi(const RuntimeState& state, std::uint64_t frames, double frameMs, double elapsedSeconds, const std::string& exitReason);
void drawMovieOverlay(const kotor::BinkVideoFrame& frame, std::uint64_t texture);
void drawFacialRigOverlay(const FacialRig& rig);
void presentLoadScreen(RuntimeState& state, GameSession& game, GuiSystem& gui, const std::string& next);
void drawMapFog(GameSession& game, ImDrawList* draw, float left, float top, float scale);
void drawGuiScreenOverlay(GuiSystem& gui, GameSession& game, bool& requestChargen, const std::function<bool(const std::string&)>& actionHandler = {}, ChargenVisuals* visuals = nullptr);
void drawChargenUi(Chargen& chargen, GameSession& game, bool& active);
void drawWorldStateOverlay(GameSession& game);
void drawGameUi(GameSession& game, float fps, const std::string& prompt, bool developerPanel);
std::size_t firstHostile(const GameSession& game);
bool hasEvent(const GameSession& game, const std::string& needle);
bool dismissDialogue(GameSession& game);
int runDialogueTest(GameSession& game);
int runCombatTest(GameSession& game);
int runPlaythrough(GameSession& game);
int runLandmarkTest(GameSession& game);
bool scriptLogHas(const GameSession& game, const std::string& needle);
int runScriptTest(GameSession& game);
int runRulesTest(GameSession& game);
int runSystemsTest(GameSession& game);
int runMerchantTest(GameSession& game);
int runEncounterTest(GameSession& game);
int runEncounterResetTest(GameSession& game);
int runPartyTest(GameSession& game);
int runLootTest(GameSession& game);
int runUiTest(GameSession& game);
int runVmCorpus(const Options& options);
std::string resolveInstallPath(const Options& options);
int runFactionTest(GameSession& game, const std::string& scriptPath);
int runSaveMatrixTest(GameSession& base, const std::string& fixtureDirectory);
int runDialogueCorpusTest(GameSession& game);
int runModulePlaythroughMatrix(const std::string& installPath);
int runChargenTest(GameSession& game);
int runCampaignTest(GameSession& base, const std::string& fixtureDirectory);
int runChargenGuiTest(GameSession& game);
int runAvatarTest(GameSession& game);
int runBugParityTest(GameSession& game);
int runRetailDifferentialTest(GameSession& game, const std::string& tracePath, const std::string& saveFixture, bool moduleTrace);
int runDifferentialTest(GameSession& game, const std::string& saveFixtures);
int runK2Test(GameSession& game);
int runVfsTest(GameSession& game, const std::string& fixtureDirectory);
int runLocalizationTest(GameSession& game);
int runGuiTest(GameSession& game);
int runMinigameTest(GameSession& game, const std::string& scriptPath);
int runMediaTest(GameSession& game);
int runAudioTest(GameSession& game, const std::string& scriptPath);
int runAnimationTest(GameSession& game, const std::string& scriptPath);
int runCombatForceTest(GameSession& game, const std::string& scriptPath);
int runFamilyTest(const std::string& name, GameSession& game);
int runWorldSimTest(GameSession& game);
int runDelayedTest(GameSession& game, const std::string& path);
int runOriginalSaveCreate(const Options& options);
int runOriginalSaveGate(const Options& options);
void runCaptureActions(GameSession& game, IRenderBackend& backend, const std::string& actions, std::uint64_t frame);
void drawRemasterOptionsPanel(RemasterSettings& settings, IRenderBackend& backend, bool& open);
void drawRemasterNotice(const std::string& text, int framesLeft);
void drawHdrCalibrationPanel(RemasterSettings& settings, IRenderBackend& backend, const std::filesystem::path& file);

} // namespace app_detail
using namespace app_detail;
} // namespace ke
