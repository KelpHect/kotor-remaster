#pragma once

#include "render/RemasterSettings.h"

#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace ke {

enum class BackendKind { Auto, Vulkan, OpenGL, Null };

struct Options {
    BackendKind backend = BackendKind::Auto;
    bool headless = false;
    bool hidden = false;
    // --no-activate: a shown window that never takes focus (Vulkan presents nothing from a hidden one).
    bool noActivate = false;
    bool validate = false;
    bool vsync = true;
    int maxFps = -1;          // --max-fps N: -1 takes the engine's default, 0 is no cap
    int backgroundFps = 15;   // --background-fps N: minimized or unfocused; 0 keeps the foreground rate
    bool startMinimized = false; // --start-minimized
    // Remaster options (render/RemasterSettings.h). The application fills `remaster` from settings.ini and
    // then applies `remasterArgs` (--remaster*, in command-line order) before the backend starts.
    RemasterSettings remaster;
    std::vector<std::pair<std::string, std::string>> remasterArgs;
    // --remaster-reset-safe-mode: re-enables the GPU features that safe mode or the GPU watchdog turned off
    // (render/GpuSafety.h).
    bool remasterResetSafeMode = false;
    std::string soak;         // --soak idle|modules|ui: leak gate inside the main loop
    std::string soakModules;  // --soak-modules a,b,c: the varied set of the modules scenario
    std::string soakOut = "."; // --soak-out dir: samples and a scratch save
    int soakCycles = 0;       // --soak-cycles N: 0 takes the scenario's default
    bool allowFallback = true;
    bool selfTest = false;
    bool sceneStats = false;
    bool contentStats = false;
    bool walkTest = false;
    bool doorTest = false;
    bool dialogueTest = false;
    bool worldSimTest = false;
    bool combatTest = false;
    bool playthrough = false;
    bool landmarkTest = false;
    bool sceneAssert = false;
    bool scriptTest = false;
    bool rulesTest = false;
    bool systemsTest = false;
    bool merchantTest = false;
    bool encounterTest = false;
    bool encounterResetTest = false;
    bool partyTest = false;
    bool uiTest = false;
    bool lootTest = false;
    bool combatForceTest = false;
    bool animationTest = false;
    bool audioTest = false;
    bool mediaTest = false;
    bool guiTest = false;
    bool minigameTest = false;
    bool localizationTest = false;
    bool vfsTest = false;
    bool k2Test = false;
    bool factionTest = false;
    bool saveMatrixTest = false;
    bool dialogueCorpusTest = false;
    bool differentialTest = false;
    bool retailDifferentialTest = false;
    bool moduleTrace = false;
    bool modulePlaythroughTest = false;
    bool bugParityTest = false;
    bool chargen = false;
    bool chargenGui = false;
    // classsel's six portraits (retail 006dc3c0 draws them at random; 005f8d68 seeds from GetTickCount):
    // --chargen-portrait-seed N repeats a draw, --chargen-portrait-rows r1,..,r6 names the portraits.rows
    // rows of BTN_SEL1..6. Neither: a fresh random draw each New Game.
    std::uint32_t chargenPortraitSeed = 0;
    std::vector<std::int32_t> chargenPortraitRows;
    bool debugUi = false;        // developer panels over the shipped HUD
    bool frontEndTest = false;   // --front-end-test: menu/options/load/movies by real events
    std::string frontEndOut;     // directory for the gate's frames
    std::string frontEndScenario; // --front-end-scenario: another gate sequence ("store": shipped store + loading screen)
    bool chargenGuiTest = false;
    bool chargenPreviewTest = false; // pixel gate for the 3D chargen controls (needs a GPU backend)
    std::string chargenPreviewOut;   // optional directory for the captured frames (BMP)
    bool newGameFlowTest = false;    // main menu, New Game, chargen, first module (pointer events)
    bool chargenTest = false;
    bool campaignTest = false;
    bool avatarTest = false;
    bool thirdPerson = false;
    bool noMovies = false;
    bool hideHud = false; // capture only: the in-game HUD layer is not drawn (the input script's `hud on|off` toggles it)
    bool startupMovies = false; // retail BeginIntro: leclogo, biologo, legal before the first screen
    std::string playDialogue;   // start this DLG with the controlled creature as owner (captures)
    bool noAutoAdvance = false; // dialogue entries wait for a click instead of following their voice
    bool noAudio = false;     // no device: the mixer is pumped by the frame clock instead
    std::string audioCapture; // write every bus and the final mix to <prefix>_<bus>.wav (diagnostic)
    double fixedDt = 0.0;     // > 0: every frame advances the session by this many seconds
    std::string recordPath;   // --record: the whole run to this MP4 (app/Recorder.h)
    int recordFps = 0;        // --record-fps (30 when --record is given): fixed dt 1/fps, no audio device
    int recordSubsteps = 1;   // --record-substeps: renders per recorded frame (the game still steps once)
    bool cameraNoClip = false;
    std::string startMinigame;
    int playerAppearance = 92;
    std::string familyTest; // --family-test <name>: a Wave 2 family gate
    std::string actionCoverage; // --action-coverage <out.tsv>: handler status per action
    std::string actionCorpus;   // --action-corpus <dir>: scripts whose use is checked
    std::string questTrace;     // --quest-trace <outdir>: the quest tracer and its gate
    std::string questGraph;     // --quest-graph <outdir>: stage 1 only
    std::string questBaseline;  // --quest-trace-baseline <file>
    std::string questModules;   // --quest-trace-modules a,b
    std::string questBreak;     // --quest-trace-break <name>: the negative check
    std::string conversationFlow; // --conversation-flow <outdir>: the conversation walk and its gate
    std::string plotReplay;       // --plot-replay <outdir>: the main plot replay and its gate

    std::string playerName = "Player";
    std::string engineTrace;
    std::string saveFixture;
    std::string vfsFixtures;
    std::string factionScript;
    std::string saveFixtures;
    std::string guiScreen;
    std::string guiAction;
    std::string savesDir;     // folder the load/save screens list (default: user data)
    std::string settingsFile; // options file (default: user data)
    std::string minigameScript;
    std::string moviePlay;
    std::string movieShot;
    float movieTime = -1.0f;
    int language = -1;
    int facialDemo = -1;
    std::string audioScript;
    std::string videoEffectFixtures; // directory with video_effect_*.ncs
    std::string videoEffectSequence; // comma list of fixture stems, one per frame ("keep" = none)
    int videoEffectWarmup = 0;       // frames to render before the sequence starts
    std::string videoEffectShots;    // path prefix: BMP after every sequence frame
    std::string animationScript;
    std::string combatForceScript;
    std::string delayedTest;
    std::string panel;
    std::string addParty;
    bool demoDialogue = false;
    bool demoCombat = false;
    int width = 1280;
    int height = 720;
    bool sizeGiven = false;   // --width or --height was passed: a saved size does not override it
    bool fullscreen = false;  // --fullscreen: borderless at the desktop size
    int frames = 0;          // 0 = unlimited
    int shadowProbeFrame = 0; // --shadow-probe: count the stencil shadow pixels of this frame
    double seconds = 0.0;    // 0 = unlimited
    std::string title = "KotOR Remaster - Engine Scaffold";
    std::string install;
    // --override-dir (repeatable; KOTOR_OVERRIDE_DIRS entries come first): folders that act as extra Override
    // folders, outside the install. --override-max-size: largest texture side a pack texture keeps.
    std::vector<std::string> overrideDirs;
    int overrideMaxSize = 2048;
    std::string uiFont; // --ui-font: native TrueType/OpenType font for interface text (launcher remaster option)
    std::string module;
    std::string screenshot;
    // Gallery shots: entry | creature[:n] | placeable[:n] | door[:n] | x,y,z,lx,ly,lz[,fov].
    // Overrides the game camera and hides the UI and the module fade.
    std::string captureCamera;
    // Gallery shots: comma-separated door:n@frame (opens the nth door from the entry),
    // equip:n:model@frame (puts a weapon model in the nth creature's hand),
    // fullupload@frame (times a whole scene upload, for comparison with the sync).
    std::string captureAction;
    // --input-script: a timed walk (app/InputScript.h) and the folder its frames go to.
    std::string inputScript;
    std::string inputScriptOut;
    // Walk tooling (app/WalkTools.h). --new-game: the default character into end_m01aa through the front end's New
    // Game entry; --walk-godmode / --walk-continue: see the usage text; --start-wp / --seed-file: start-state
    // helpers for per-module probing only.
    bool newGame = false;
    int newGameSlot = 2;            // --new-game-slot: classsel button 0..5 (0 male Scoundrel, 1 Scout, 2 Soldier, 3..5 female)
    bool walkGodmode = false;
    bool walkContinue = false;
    std::string startWp;
    std::string seedFile;
    // --state-trace: the per-frame state trace compared against the original game's (game/StateTrace.h).
    std::string stateTrace;
    int stateTraceSamp = 3;
    std::string stateTraceLoad; // --state-trace-load: a save folder loaded as the front end's Load Game would
    // Gallery shots: "id[:n]" holds visualeffects.2da row id on the nth creature (default 0).
    std::string spawnVfx;
    bool minigameRenderCheck = false;
    bool textureWrapCheck = false;
    std::string savePath;
    bool loadSave = false;
    std::string originalSaveLoad;
    std::string originalSaveRoundtrip;
    std::string originalSaveCreate;
    std::string originalSaveOut;
    std::string profileInfo;
    // Script runtime verification (no game module needed).
    std::string vmCorpus;
    std::string vmOut;
    bool vmFunctional = false;
    bool vmSelfAware = false;
    bool vmDrain = false;
    bool vmJsonSummary = false;
    int vmLimit = 0;
    int vmBudget = 0x1FFFF; // Retail's instruction limit (005d2bd0).
    // rm-post test tools (the rm-post settings themselves live in `remaster`).
    bool gpuTimes = false;   // --gpu-times: Vulkan timestamps around each frame, summary at exit
    int perfLog = 0;         // --perf-log [frames]: per-pass GPU times of the remaster frame, a summary every n frames
    std::string textureDump; // --texture-dump DIR: write the module's scene textures and exit (tests)
    // --resize-at FRAME:WxH: the window takes this size at that frame (resize tests).
    int resizeFrame = 0;
    int resizeWidth = 0;
    int resizeHeight = 0;
};

enum class ParseAction { Run, Help, Version, Error };

struct ParseResult {
    ParseAction action = ParseAction::Run;
    Options options;
    std::string error;
};

ParseResult parseArguments(int argc, char** argv);
void printUsage();

const char* backendName(BackendKind kind);

} // namespace ke
