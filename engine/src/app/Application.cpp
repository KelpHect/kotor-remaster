#include "app/ApplicationInternal.h"
#include "app/ApplicationGates.h"
#include "kotor/CaseFs.h"
#include "kotor/SceneLight.h"
#include "kotor/ParticleVfx.h"
#include "kotor/SurfaceMaterial.h"
#include "app/Cinema.h"
#include "app/DisplayGamma.h"
#include "app/Recorder.h"
#include "render/GpuProfiler.h"

namespace ke {

int runApplication(const Options& options)
{
    if (!options.profileInfo.empty()) {
        const ke::kotor::GameProfile profile =
            ke::kotor::GameProfile::detect(options.profileInfo);
        logInfo(concat("game profile: kind=", ke::kotor::gameKindName(profile.kind),
                       " name=", profile.name,
                       " executable=", profile.executable,
                       " sha256=", profile.buildSha256,
                       " recognized=", profile.recognized ? 1 : 0,
                       " world=", profile.supportsWorldLoad() ? 1 : 0,
                       " original_saves=", profile.supportsOriginalSaves() ? 1 : 0));
        return profile.recognized ? 0 : 1;
    }
    if (!options.originalSaveCreate.empty()) {
        return runOriginalSaveCreate(options);
    }
    if (!options.originalSaveLoad.empty() || !options.originalSaveRoundtrip.empty()) {
        return runOriginalSaveGate(options);
    }
    if (!options.vmCorpus.empty()) {
        return runVmCorpus(options);
    }
    if (options.selfTest) {
        return runImGuiSelfTest();
    }
    if (!options.uiFont.empty()) {
        // The launcher's native-font option. Interface text is still drawn with the original bitmap font; the
        // native glyph path is not wired into GuiPainter yet, so say so rather than pretend.
        logWarn(concat("--ui-font ", options.uiFont, ": native interface font rendering is not implemented yet; "
                       "using the classic font"));
    }

    // Extra Override folders (community packs outside the install, read-only): KOTOR_OVERRIDE_DIRS entries
    // first, then every --override-dir; a later folder beats an earlier one.
    std::vector<std::filesystem::path> packDirs;
    {
        std::vector<std::string> requested;
        std::string envDirs;
#if defined(_WIN32)
        {
            char* value = nullptr;
            std::size_t length = 0;
            if (_dupenv_s(&value, &length, "KOTOR_OVERRIDE_DIRS") == 0 && value != nullptr) {
                envDirs = value;
                std::free(value);
            }
        }
#else
        if (const char* value = std::getenv("KOTOR_OVERRIDE_DIRS"); value != nullptr) {
            envDirs = value;
        }
#endif
        {
            std::string rest = envDirs;
            while (!rest.empty()) {
                const std::size_t cut = rest.find(';');
                if (cut != 0) {
                    requested.push_back(rest.substr(0, cut));
                }
                rest = cut == std::string::npos ? std::string{} : rest.substr(cut + 1);
            }
        }
        requested.insert(requested.end(), options.overrideDirs.begin(), options.overrideDirs.end());
        // Remaster only: Classic stays identical to retail, so without --remaster the folders are ignored.
        const bool remasterRun = std::any_of(options.remasterArgs.begin(), options.remasterArgs.end(),
                                             [](const auto& arg) { return arg.first == "--remaster"; });
        if (!remasterRun && !requested.empty()) {
            logInfo("override-dir: ignored without --remaster (Classic stays retail)");
            requested.clear();
        }
        for (const std::string& dir : requested) {
            std::error_code packError;
            if (std::filesystem::is_directory(kotor::caseResolve(dir), packError)) {
                packDirs.push_back(kotor::caseResolve(dir));
            } else {
                logWarn(concat("override-dir: ", dir, " is not a folder (ignored)"));
            }
        }
        kotor::Install::setDefaultOverrideDirs(packDirs);
        kotor::Install::setPackTextureMaxSize(options.overrideMaxSize);
    }

    std::optional<GameSession> game;
    std::unique_ptr<StateTrace> stateTrace; // --state-trace; declared after `game` so it detaches first
    std::string traceHudLayout;             // the HUD layout drawn this frame (empty: none)
    std::unique_ptr<Chargen> chargen;
    std::unique_ptr<ChargenGuiState> chargenGui;
    bool chargenActive = options.chargen;
    std::unique_ptr<audio::Output> audioOutput;
    // --start-minigame needs no --module: swoop is the first race the story reaches.
    std::string startModule = options.module;
    if (startModule.empty() && options.newGame) {
        startModule = "end_m01aa"; // the first module of a new game (walk tooling)
    }
    if (startModule.empty() && options.startMinigame == "swoop") {
        startModule = "tar_m03mg";
    } else if (startModule.empty() && options.startMinigame == "turret") {
        startModule = "M12ab";
    }
    if (!startModule.empty()) {
        std::string installPath = options.install;
        if (installPath.empty()) {
#if defined(_WIN32)
            char* value = nullptr;
            std::size_t length = 0;
            if (_dupenv_s(&value, &length, "KOTOR_INSTALL") == 0 && value != nullptr) {
                installPath = value;
                std::free(value);
            }
#else
            if (const char* value = std::getenv("KOTOR_INSTALL"); value != nullptr) {
                installPath = value;
            }
#endif
            if (installPath.empty()) {
                installPath = "E:/SteamLibrary/steamapps/common/swkotor";
            }
        }
        try {
            game.emplace(installPath, startModule, options.language,
                         options.retailDifferentialTest || !options.engineTrace.empty());
            for (std::size_t packIndex = 0; packIndex < game->install().overrideDirs().size(); ++packIndex) {
                logInfo(concat("override-dir: ", game->install().overrideDirs()[packIndex].string(), " (",
                               game->install().overrideDirFileCount(packIndex), " files)"));
            }
            for (const std::string& line : game->install().packShadowReport()) {
                logInfo(line);
            }
            logInfo(concat("Language: ", game->localization().languageName(),
                           " (", game->languageId(), ") tlk entries=",
                           game->localization().entryCount()));
            if (chargenActive) {
                chargen = std::make_unique<Chargen>(game->rules());
            }
            game->setAnimationEnabled(!options.headless && options.backend != BackendKind::Null);
            // Retail plays movies in a blocking loop: a window holds the world while one plays.
            // Headless and null runs (the gates) keep ticking it.
            game->setMovieHoldsWorld(!options.headless && options.backend != BackendKind::Null);
            if (options.thirdPerson) {
                game->setPlayerAppearance(
                    static_cast<std::uint32_t>(std::max(0, options.playerAppearance)),
                    options.playerName);
                game->setThirdPerson(true);
                game->setCameraNoClip(options.cameraNoClip);
            }
            if (options.newGame) {
                walkStartNewGame(*game, options.newGameSlot);
            }
            if (!options.seedFile.empty()) {
                walkApplySeedFile(*game, options.seedFile);
            }
            if (!options.startWp.empty()) {
                walkStartAtWaypoint(*game, options.startWp);
            }
            if (options.noMovies) {
                game->stopMovie();
            }
            if (options.startMinigame == "pazaak") {
                game->startPazaak(0, "", 0, false, 0);
            } else if (options.startMinigame == "swoop" && game->module() != "tar_m03mg") {
                game->enterMiniGameModule("tar_m03mg");
            } else if (options.startMinigame == "turret" && game->module() != "M12ab") {
                game->enterMiniGameModule("M12ab");
            }
            const ke::kotor::Scene& loaded = game->scene();
            const auto countKind = [&](ke::kotor::EntityKind kind) {
                return std::count_if(loaded.entities.begin(), loaded.entities.end(),
                                     [kind](const ke::kotor::Entity& entity) { return entity.kind == kind; });
            };
            logInfo(concat("KotOR module ", loaded.module, " area ", loaded.area, " from ", loaded.installPath));
            logInfo(concat("  build sha256: ", game->buildSha256()));
            logInfo(concat("  rooms: ", loaded.rooms.size(), " vertices: ", loaded.vertices.size(),
                           " indices: ", loaded.indices.size(), " batches: ", loaded.batches.size()));
            logInfo(concat("  textures: ", loaded.textures.size(), " collision vertices: ",
                           loaded.collisionVertices.size(), " facets: ", loaded.collision.size()));
            logInfo(concat("  entities: ", loaded.entities.size(), " (door ", countKind(ke::kotor::EntityKind::Door),
                           ", placeable ", countKind(ke::kotor::EntityKind::Placeable),
                           ", creature ", countKind(ke::kotor::EntityKind::Creature),
                           ", waypoint ", countKind(ke::kotor::EntityKind::Waypoint),
                           ", store ", countKind(ke::kotor::EntityKind::Store),
                           ", encounter ", countKind(ke::kotor::EntityKind::Encounter), ")"));
            logInfo(concat("  encounter volumes: ", loaded.encounters.size()));
            logInfo(concat("  entry: ", loaded.entry.x, ", ", loaded.entry.y, ", ", loaded.entry.z));
            {
                // A model with no drawable mesh (every slot NULL, or Render off) has nothing to show. The
                // helper placeables (PLC_Invis and kin) are meshless by design, and waypoints, triggers,
                // sounds and encounters have no model at all (Entity::model holds their template name), so
                // the list is a debug line, printed with KOTOR_LOG_DEBUG=1.
                std::map<std::string, int> withoutMesh;
                std::set<std::uint32_t> meshOwners;
                for (const kotor::EntityMesh& mesh : loaded.entityMeshes) {
                    meshOwners.insert(mesh.entity);
                }
                for (std::size_t i = 0; i < loaded.entities.size(); ++i) {
                    const kotor::Entity& entity = loaded.entities[i];
                    const bool modelled = entity.kind == kotor::EntityKind::Door || entity.kind == kotor::EntityKind::Placeable
                        || entity.kind == kotor::EntityKind::Creature;
                    if (modelled && !entity.model.empty() && meshOwners.count(static_cast<std::uint32_t>(i)) == 0u) {
                        ++withoutMesh[entity.model];
                    }
                }
                for (const auto& [model, count] : withoutMesh) {
                    logDebug(concat("  model without a mesh: ", model, " x", count));
                }
            }
            logInfo(concat("  entity meshes: ", loaded.entityMeshes.size(), " triggers: ",
                           loaded.triggers.size(), " warnings: ", loaded.warnings.size()));
            if (options.thirdPerson) {
                for (const ke::kotor::EntityMesh& mesh : loaded.entityMeshes) {
                    if (mesh.entity != game->playerEntity() || mesh.vertices.empty()) {
                        continue;
                    }
                    ke::kotor::Vec3 low = mesh.vertices.front().position;
                    ke::kotor::Vec3 high = low;
                    for (const ke::kotor::SceneVertex& vertex : mesh.vertices) {
                        low.x = std::min(low.x, vertex.position.x);
                        low.y = std::min(low.y, vertex.position.y);
                        low.z = std::min(low.z, vertex.position.z);
                        high.x = std::max(high.x, vertex.position.x);
                        high.y = std::max(high.y, vertex.position.y);
                        high.z = std::max(high.z, vertex.position.z);
                    }
                    logInfo(concat("  player mesh verts=", mesh.vertices.size(),
                                   " local=", low.x, ",", low.y, ",", low.z,
                                   " .. ", high.x, ",", high.y, ",", high.z));
                }
                if (game->playerEntity() < loaded.entities.size()) {
                    const ke::kotor::Entity& player = loaded.entities[game->playerEntity()];
                    const SceneCamera camera = game->camera();
                    logInfo(concat("  player entity pos=", player.position.x, ",",
                                   player.position.y, ",", player.position.z,
                                   " camera=", camera.eye.x, ",", camera.eye.y, ",",
                                   camera.eye.z, " forward=", camera.forward.x, ",",
                                   camera.forward.y, ",", camera.forward.z));
                    for (const ke::kotor::Entity& entity : loaded.entities) {
                        const float dx = entity.position.x - camera.eye.x;
                        const float dy = entity.position.y - camera.eye.y;
                        const float dz = entity.position.z - camera.eye.z;
                        if (dx * dx + dy * dy + dz * dz < 6.25f) {
                            logInfo(concat("  near camera: ", entity.tag, " kind=",
                                           static_cast<int>(entity.kind), " at ",
                                           entity.position.x, ",", entity.position.y, ",",
                                           entity.position.z));
                        }
                    }
                }
            }
            std::size_t hookCount = 0;
            std::size_t entitiesWithHooks = 0;
            for (const ke::kotor::Entity& entity : loaded.entities) {
                if (!entity.scripts.empty()) {
                    ++entitiesWithHooks;
                    hookCount += entity.scripts.size();
                }
            }
            logInfo(concat("  script hooks: ", hookCount, " on ", entitiesWithHooks,
                           " entities; scene hooks: ", loaded.scripts.size(),
                           "; script runs: ", game->scriptLog().size()));
            if (options.contentStats) {
                const auto jsonText = [](const std::string& value) {
                    std::string out = "\"";
                    for (const char ch : value) {
                        if (ch == '"' || ch == '\\') {
                            out += '\\';
                        }
                        out += ch;
                    }
                    out += '"';
                    return out;
                };
                std::ostringstream json;
                json << "{\"module\":" << jsonText(loaded.module)
                     << ",\"area\":" << jsonText(loaded.area)
                     << ",\"area_tag\":" << jsonText(loaded.areaTag)
                     << ",\"rooms\":" << loaded.rooms.size()
                     << ",\"vertices\":" << loaded.vertices.size()
                     << ",\"indices\":" << loaded.indices.size()
                     << ",\"batches\":" << loaded.batches.size()
                     << ",\"textures\":" << loaded.textures.size()
                     << ",\"collision_vertices\":" << loaded.collisionVertices.size()
                     << ",\"collision_facets\":" << loaded.collision.size()
                     << ",\"entities\":" << loaded.entities.size()
                     << ",\"doors\":" << countKind(ke::kotor::EntityKind::Door)
                     << ",\"placeables\":" << countKind(ke::kotor::EntityKind::Placeable)
                     << ",\"creatures\":" << countKind(ke::kotor::EntityKind::Creature)
                     << ",\"waypoints\":" << countKind(ke::kotor::EntityKind::Waypoint)
                     << ",\"stores\":" << countKind(ke::kotor::EntityKind::Store)
                     << ",\"encounter_entities\":" << countKind(ke::kotor::EntityKind::Encounter)
                     << ",\"sound_entities\":" << countKind(ke::kotor::EntityKind::Sound)
                     << ",\"entity_meshes\":" << loaded.entityMeshes.size()
                     << ",\"triggers\":" << loaded.triggers.size()
                     << ",\"encounter_volumes\":" << loaded.encounters.size()
                     << ",\"cameras\":" << loaded.cameras.size()
                     << ",\"sounds\":" << loaded.soundEmitters.size()
                     << ",\"script_hooks\":" << hookCount
                     << ",\"scripted_entities\":" << entitiesWithHooks
                     << ",\"scene_scripts\":" << loaded.scripts.size()
                     << ",\"script_runs\":" << game->scriptLog().size()
                     << ",\"warnings\":" << loaded.warnings.size() << "}";
                logInfo(concat("content-stats: ", json.str()));
                for (const auto& [hook, resref] : loaded.scripts) {
                    logInfo(concat("  scene script ", hook, " -> ", resref));
                }
                for (const std::string& line : game->scriptLog()) {
                    logInfo(concat("  script run ", line));
                }
                return 0;
            }
            if (!options.panel.empty()) {
                UiPanel panel = UiPanel::None;
                if (options.panel == "character") panel = UiPanel::Character;
                else if (options.panel == "inventory") panel = UiPanel::Inventory;
                else if (options.panel == "party") panel = UiPanel::Party;
                else if (options.panel == "journal") panel = UiPanel::Journal;
                else if (options.panel == "merchant") panel = UiPanel::Merchant;
                game->setUiPanel(panel);
                if (panel == UiPanel::Merchant && !game->merchants().empty()) {
                    std::size_t preferred = 0;
                    for (std::size_t i = 0; i < game->merchants().size(); ++i) {
                        if (game->merchants()[i].resref == "keblastore") {
                            preferred = i;
                            break;
                        }
                    }
                    game->openStore(game->merchants()[preferred].entity);
                }
                if (!options.addParty.empty()) {
                    game->addPartyMember(options.addParty);
                }
            }
            for (std::size_t i = 0; i < loaded.entityMeshes.size() && i < 3; ++i) {
                const ke::kotor::EntityMesh& mesh = loaded.entityMeshes[i];
                if (mesh.vertices.empty() || mesh.entity >= loaded.entities.size()) {
                    continue;
                }
                ke::kotor::Vec3 low = mesh.vertices.front().position;
                ke::kotor::Vec3 high = low;
                for (const ke::kotor::SceneVertex& vertex : mesh.vertices) {
                    low.x = std::min(low.x, vertex.position.x);
                    low.y = std::min(low.y, vertex.position.y);
                    low.z = std::min(low.z, vertex.position.z);
                    high.x = std::max(high.x, vertex.position.x);
                    high.y = std::max(high.y, vertex.position.y);
                    high.z = std::max(high.z, vertex.position.z);
                }
                logInfo(concat("  entity mesh ", i, " ", loaded.entities[mesh.entity].tag,
                               " verts=", mesh.vertices.size(), " local=", low.x, ",", low.y, ",", low.z,
                               " .. ", high.x, ",", high.y, ",", high.z));
            }
            for (const ke::kotor::EntityMesh& mesh : loaded.entityMeshes) {
                if (mesh.entity >= loaded.entities.size()
                    || loaded.entities[mesh.entity].kind != ke::kotor::EntityKind::Creature
                    || mesh.vertices.empty()) {
                    continue;
                }
                ke::kotor::Vec3 low = mesh.vertices.front().position;
                ke::kotor::Vec3 high = low;
                for (const ke::kotor::SceneVertex& vertex : mesh.vertices) {
                    low.x = std::min(low.x, vertex.position.x);
                    low.y = std::min(low.y, vertex.position.y);
                    low.z = std::min(low.z, vertex.position.z);
                    high.x = std::max(high.x, vertex.position.x);
                    high.y = std::max(high.y, vertex.position.y);
                    high.z = std::max(high.z, vertex.position.z);
                }
                logInfo(concat("  creature mesh ", loaded.entities[mesh.entity].tag,
                               " verts=", mesh.vertices.size(), " local=", low.x, ",", low.y, ",", low.z,
                               " .. ", high.x, ",", high.y, ",", high.z));
                break;
            }
            for (std::size_t i = 0; i < loaded.warnings.size() && i < 8; ++i) {
                logWarn(concat("  model warning: ", loaded.warnings[i]));
            }
            if (!loaded.vertices.empty()) {
                kotor::Vec3 low = loaded.vertices.front().position;
                kotor::Vec3 high = low;
                for (const kotor::SceneVertex& vertex : loaded.vertices) {
                    low.x = std::min(low.x, vertex.position.x);
                    low.y = std::min(low.y, vertex.position.y);
                    low.z = std::min(low.z, vertex.position.z);
                    high.x = std::max(high.x, vertex.position.x);
                    high.y = std::max(high.y, vertex.position.y);
                    high.z = std::max(high.z, vertex.position.z);
                }
                logInfo(concat("  bounds: ", low.x, ", ", low.y, ", ", low.z, " .. ",
                               high.x, ", ", high.y, ", ", high.z));
            }
            if (options.sceneAssert) {
                // Counts of the shipped module. Batches are per room and material, textures include
                // the lightmaps, and an emitter is a particle source instead of an entity mesh.
                const bool ok = loaded.rooms.size() == 15
                    // 948 vertices left the static rooms for 3 room loop meshes (animloop2 of
                    // M01aa_07a and animloop2 and 3 of M01aa_07b, retail 00607610): 232140 in all.
                    && loaded.vertices.size() == 231192
                    && loaded.indices.size() == 231192
                    && loaded.batches.size() == 351
                    // Hand items now use their UTI's ModelVariation (retail 005b30e0), which adds
                    // w_BlstrRfl_002 and the red blade w_lsabrered01 of w_Lghtsbr_002: 167, Carth's head included.
                    // The Dark Jedi's and Bandon's heads, dropped by the old head_g skip, add n_sithappren02_h and n_darthband01_h: 169.
                    // The chunk emitter on plc_footlker loads its piece plc_chunkybit02, whose map fx_ExpParts is the last one: 170.
                    // Body-part rows draw their rebuilt map on every body node (00697610 -> 006984a3
                    // -> 0063c0a0, texnames_summary.tsv), so the other maps those models name
                    // (N_CommM04 on N_RepSold, and the like) are no longer loaded: 162.
                    // Held items keep their own maps (texnames_summary.tsv: C_DrdWar's w_RptnBlstr_001), which
                    // the body rule had replaced on body-part owners: w_BlstrCrbn_001, w_BlstrRfl_001,
                    // w_DsrptRfl_001, w_Vbroswrd_001 (appearance 355), w_BlstrPstl_001 (378), w_Lghtsbr_001,
                    // w_lsabreblue01 (30) and w_lsabrered01 (41) come back: 170.
                    && loaded.textures.size() == 170
                    && loaded.collisionVertices.size() == 850
                    && loaded.collision.size() == 1365
                    && loaded.entities.size() == 218
                    && loaded.entityMeshes.size() == 131
                    && loaded.cameras.size() == 40
                    && loaded.triggers.size() == 13
                    && loaded.warnings.empty();
                logInfo(concat("scene assert: rooms=", loaded.rooms.size(),
                               " vertices=", loaded.vertices.size(),
                               " batches=", loaded.batches.size(),
                               " textures=", loaded.textures.size(),
                               " collision=", loaded.collision.size(),
                               " entities=", loaded.entities.size(),
                               " meshes=", loaded.entityMeshes.size(),
                               " emitter_entities=", [&loaded] {
                                   std::set<std::uint32_t> owners;
                                   for (const kotor::EmitterInstance& emitter : loaded.emitters) {
                                       if (emitter.entity != UINT32_MAX) {
                                           owners.insert(emitter.entity);
                                       }
                                   }
                                   return owners.size();
                               }(),
                               " cameras=", loaded.cameras.size(),
                               " triggers=", loaded.triggers.size(),
                               " warnings=", loaded.warnings.size(),
                               " ok=", ok ? 1 : 0));
                // Texture wrap (retail 00424980, 00424dd0): a texture repeats on an axis
                // unless its TXI `clamp` says otherwise. The shipped rooms tile their art
                // (UV spans up to 9.5 here), so every room triangle with a UV span above 1
                // must sit on a repeating texture, and the TXI-clamped art must stay clamped.
                std::size_t tiledRepeat = 0;
                std::size_t tiledClamped = 0;
                for (const ke::kotor::TextureBatch& batch : loaded.batches) {
                    if (batch.texture >= loaded.textures.size()) {
                        continue;
                    }
                    for (std::uint32_t at = batch.firstIndex; at + 2 < batch.firstIndex + batch.indexCount;
                         at += 3) {
                        float uLow = 1e9f;
                        float uHigh = -1e9f;
                        float vLow = 1e9f;
                        float vHigh = -1e9f;
                        for (std::uint32_t k = 0; k < 3; ++k) {
                            const ke::kotor::Vec2 uv = loaded.vertices[loaded.indices[at + k]].uv;
                            uLow = std::min(uLow, uv.x);
                            uHigh = std::max(uHigh, uv.x);
                            vLow = std::min(vLow, uv.y);
                            vHigh = std::max(vHigh, uv.y);
                        }
                        if (uHigh - uLow > 1.0f || vHigh - vLow > 1.0f) {
                            (loaded.textures[batch.texture].clamp == 0 ? tiledRepeat : tiledClamped) += 1;
                        }
                    }
                }
                std::size_t txiClamped = 0;
                bool fxClamped = true;
                for (const ke::kotor::Texture& texture : loaded.textures) {
                    if (texture.name.rfind("__fx_", 0) == 0) {
                        fxClamped = fxClamped && texture.clamp == 3;
                    } else {
                        txiClamped += texture.clamp != 0 ? 1u : 0u;
                    }
                }
                const auto wrapOf = [&](const std::string& name) {
                    std::uint32_t type = 0;
                    const auto data = game->install().findTexture(name, &type);
                    if (!data.has_value()) {
                        return -1;
                    }
                    const auto txi = game->install().find(name, 2022);
                    return static_cast<int>(ke::kotor::textureClampFlags(
                        *data, type, txi.has_value() ? &*txi : nullptr));
                };
                const int tiledArt = wrapOf("lhr_wall01"); // tiles up to 9.5 in m01aa_01a
                const int headArt = wrapOf("pmha01");     // TXI `clamp 3`
                const bool wrapOk = tiledRepeat >= 1000 && tiledClamped == 0 && fxClamped
                    && tiledArt == 0 && headArt == 3;
                logInfo(concat("scene assert: texture wrap tiled_triangles_repeating=", tiledRepeat,
                               " tiled_triangles_clamped=", tiledClamped,
                               " txi_clamped_textures=", txiClamped, " lhr_wall01=", tiledArt,
                               " pmha01=", headArt, " ok=", wrapOk ? 1 : 0));
                // Every creature whose appearance row names a head and whose body has the hook wears
                // one (retail 00698219, 0069b0fa). The party templates go through the other spawn path.
                kotor::Install headInstall(game->installPath());
                const std::shared_ptr<const kotor::TwoDa> looks = headInstall.table("appearance");
                for (const char* member : {"p_bastilla", "p_cand", "p_carth", "p_jolee", "p_juhani", "p_mission"}) {
                    kotor::spawnCreature(game->scene(), headInstall, member, {0.0f, 0.0f, 0.0f}, 0.0f);
                }
                std::size_t withHead = 0;
                std::size_t headless = 0;
                for (const kotor::EntityMesh& mesh : game->scene().entityMeshes) {
                    if (mesh.entity >= game->scene().entities.size()) {
                        continue;
                    }
                    const kotor::Entity& owner = game->scene().entities[mesh.entity];
                    if (owner.kind != kotor::EntityKind::Creature || mesh.attachModel || !mesh.model
                        || !mesh.model->hasNode("headhook") || looks == nullptr) {
                        continue;
                    }
                    const std::string row = std::to_string(owner.appearance);
                    const auto named = [&](const char* column) {
                        const std::string cell = looks->rowIndex(row) >= 0 ? looks->cell(row, column) : std::string{};
                        return !cell.empty() && cell != "****";
                    };
                    if (!named("normalhead") && !named("backuphead")) {
                        continue;
                    }
                    if (mesh.headModel) {
                        ++withHead;
                    } else {
                        ++headless;
                        logError(concat("scene assert: no head on ", owner.tag, " model ", owner.model));
                    }
                }
                const bool headsOk = headless == 0 && withHead >= 6;
                logInfo(concat("scene assert: creatures_with_head=", withHead, " headless=", headless,
                               " ok=", headsOk ? 1 : 0));
                return ok && wrapOk && headsOk ? 0 : 9;
            }
            if (options.dialogueTest) {
                return runDialogueTest(*game);
            }
            if (options.worldSimTest) {
                return runWorldSimTest(*game);
            }
            if (options.familyTest == "videoeffect") {
                return runVideoEffectFamilyTest(*game, options.videoEffectFixtures);
            }
            if (!options.actionCoverage.empty()) {
                return runActionCoverage(*game, options.actionCorpus, options.actionCoverage);
            }
            if (!options.conversationFlow.empty() || !options.plotReplay.empty()) {
                quest::FlowOptions flow;
                flow.outDir = options.conversationFlow.empty() ? options.plotReplay : options.conversationFlow;
                flow.baseline = options.questBaseline;
                flow.modules = options.questModules;
                flow.breakName = options.questBreak;
                return options.conversationFlow.empty() ? quest::runPlotReplay(*game, flow)
                                                        : quest::runConversationFlow(*game, flow);
            }
            if (!options.questTrace.empty() || !options.questGraph.empty()) {
                quest::QuestTraceOptions trace;
                trace.outDir = options.questTrace.empty() ? options.questGraph : options.questTrace;
                trace.graphOnly = options.questTrace.empty();
                trace.baseline = options.questBaseline;
                trace.modules = options.questModules;
                trace.breakName = options.questBreak;
                return quest::runQuestTrace(*game, trace);
            }
            if (!options.familyTest.empty()) {
                return runFamilyTest(options.familyTest, *game);
            }
            if (options.scriptTest) {
                return runScriptTest(*game);
            }
            if (options.rulesTest) {
                return runRulesTest(*game);
            }
            if (options.systemsTest) {
                return runSystemsTest(*game);
            }
            if (options.merchantTest) {
                return runMerchantTest(*game);
            }
            if (options.encounterTest) {
                return runEncounterTest(*game);
            }
            if (options.encounterResetTest) {
                return runEncounterResetTest(*game);
            }
            if (options.partyTest) {
                return runPartyTest(*game);
            }
            if (options.uiTest) {
                return runUiTest(*game);
            }
            if (options.lootTest) {
                return runLootTest(*game);
            }
            if (options.combatForceTest) {
                return runCombatForceTest(*game, options.combatForceScript);
            }
            if (options.animationTest) {
                return runAnimationTest(*game, options.animationScript);
            }
            if (options.audioTest) {
                return runAudioTest(*game, options.audioScript);
            }
            if (options.mediaTest) {
                return runMediaTest(*game);
            }
            if (options.guiTest) {
                return runGuiTest(*game);
            }
            if (options.minigameTest) {
                return runMinigameTest(*game, options.minigameScript);
            }
            if (options.localizationTest) {
                return runLocalizationTest(*game);
            }
            if (options.vfsTest) {
                return runVfsTest(*game, options.vfsFixtures);
            }
            if (options.k2Test) {
                return runK2Test(*game);
            }
            if (options.factionTest) {
                return runFactionTest(*game, options.factionScript);
            }
            if (options.saveMatrixTest) {
                return runSaveMatrixTest(*game, options.saveFixtures);
            }
            if (options.dialogueCorpusTest) {
                return runDialogueCorpusTest(*game);
            }
            if (options.differentialTest) {
                return runDifferentialTest(*game, options.saveFixtures);
            }
            if (options.retailDifferentialTest) {
                return runRetailDifferentialTest(*game, options.engineTrace,
                                                 options.saveFixture,
                                                 options.moduleTrace);
            }
            if (options.modulePlaythroughTest) {
                return runModulePlaythroughMatrix(game->installPath());
            }
            if (options.bugParityTest) {
                return runBugParityTest(*game);
            }
            if (options.chargenTest) {
                return runChargenTest(*game);
            }
            if (options.campaignTest) {
                return runCampaignTest(*game, options.saveFixtures);
            }
            if (options.avatarTest) {
                return runAvatarTest(*game);
            }
            if (options.chargenGuiTest) {
                return runChargenGuiTest(*game);
            }
            if (!options.delayedTest.empty()) {
                return runDelayedTest(*game, options.delayedTest);
            }
            if (options.combatTest) {
                return runCombatTest(*game);
            }
            if (options.playthrough) {
                return runPlaythrough(*game);
            }
            if (options.landmarkTest) {
                return runLandmarkTest(*game);
            }
            if (options.sceneStats) {
                return 0;
            }
            if (!options.textureDump.empty()) {
                // Remaster texture cache tests: every scene texture as the loader made it (rows in the
                // order the GPU addresses them) as a top-down TGA, and list.tsv. Test output only.
                const std::filesystem::path dir = options.textureDump;
                std::error_code made;
                std::filesystem::create_directories(dir, made);
                std::ofstream list(dir / "list.tsv");
                for (const kotor::Texture& texture : game->scene().textures) {
                    const kotor::Image& image = texture.image;
                    list << texture.name << '\t' << image.width << '\t' << image.height << '\t'
                         << (texture.hasAlpha ? 1 : 0) << '\t' << static_cast<int>(texture.txi.procedure) << '\t'
                         << (texture.txi.cube ? 1 : 0) << "\n";
                    if (image.width <= 0 || image.height <= 0 || image.width > 65535 || image.height > 65535) {
                        continue;
                    }
                    std::vector<std::uint8_t> bytes(18u, 0u);
                    bytes[2] = 2;
                    bytes[12] = static_cast<std::uint8_t>(image.width & 0xff);
                    bytes[13] = static_cast<std::uint8_t>(image.width >> 8);
                    bytes[14] = static_cast<std::uint8_t>(image.height & 0xff);
                    bytes[15] = static_cast<std::uint8_t>(image.height >> 8);
                    bytes[16] = 32;
                    bytes[17] = 0x28; // 8 alpha bits, rows top first
                    bytes.reserve(bytes.size() + image.rgba.size());
                    for (std::size_t i = 0; i + 3 < image.rgba.size(); i += 4) {
                        bytes.insert(bytes.end(), {image.rgba[i + 2], image.rgba[i + 1], image.rgba[i], image.rgba[i + 3]});
                    }
                    std::ofstream(dir / (texture.name + ".tga"), std::ios::binary)
                        .write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
                }
                // The remaster surface classes (docs/remaster/materials.md) with the evidence they came from.
                std::vector<kotor::SurfaceEvidence> evidence;
                const std::vector<kotor::SurfaceMaterial> surfaces = kotor::classifySceneSurfaces(game->scene(), nullptr, &evidence);
                std::ofstream materials(dir / "materials.tsv");
                materials << "index\tname\tclass\tsource\tselfillum_vertex\tselfillum_mdl\tlightmapped\troom\temissive_strength\temissive_threshold\tevidence\troughness\tmetalness\treflects_env\n";
                for (std::size_t i = 0; i < surfaces.size() && i < evidence.size(); ++i) {
                    const kotor::SurfaceMaterial& m = surfaces[i];
                    const kotor::SurfaceEvidence& e = evidence[i];
                    materials << i << '\t' << game->scene().textures[i].name << '\t' << kotor::surfaceClassName(m.surface) << '\t'
                              << kotor::surfaceSourceName(m.source) << '\t' << e.selfIllum << '\t' << e.authoredSelfIllum
                              << '\t' << (e.lightmapped ? 1 : 0) << '\t' << (e.roomGeometry ? 1 : 0) << '\t'
                              << m.emissiveStrength << '\t' << m.emissiveThreshold << '\t' << m.evidence << '\t' << m.roughness
                              << '\t' << m.metalness << '\t' << (m.reflectsEnv ? 1 : 0) << "\n";
                }
                logInfo(concat("Texture dump: ", game->scene().textures.size(), " textures to ", dir.string()));
                return 0;
            }
            if (options.walkTest) {
                InputState input;
                input.forward = true;
                for (int i = 0; i < 240; ++i) {
                    input.mouseDx = (i < 120) ? 0.8f : -0.8f;
                    game->update(1.0f / 60.0f, input);
                    if (i % 60 == 0) {
                        const kotor::Vec3 p = game->position();
                        logInfo(concat("  walk ", i, ": ", p.x, ", ", p.y, ", ", p.z,
                                       " ground=", game->grounded() ? 1 : 0));
                    }
                }
                const kotor::Vec3 p = game->position();
                logInfo(concat("  walk result: ", p.x, ", ", p.y, ", ", p.z,
                               " floor=", game->floorHeightAt(p.x, p.y)));
                if (!options.savePath.empty()) {
                    if (!game->save(options.savePath)) {
                        logError(concat("Could not save player state to ", options.savePath));
                        return 10;
                    }
                    GameSession restored(installPath, startModule);
                    if (!restored.load(options.savePath)) {
                        logError(concat("Could not load player state from ", options.savePath));
                        return 11;
                    }
                    const kotor::Vec3 q = restored.position();
                    const bool same = std::abs(q.x - p.x) < 0.001f && std::abs(q.y - p.y) < 0.001f
                        && std::abs(q.z - p.z) < 0.001f && restored.module() == game->module();
                    logInfo(concat("  save/load: ", options.savePath, " restored ",
                                   q.x, ", ", q.y, ", ", q.z, " same=", same ? 1 : 0));
                    if (!same) {
                        return 12;
                    }
                }
                return 0;
            }
            if (options.doorTest) {
                std::string from;
                std::string to;
                const bool ok = game->testTransition(from, to);
                logInfo(concat("  door test: ", from, " -> ", to, " ok=", ok ? 1 : 0));
                return ok ? 0 : 9;
            }
            if (!options.playDialogue.empty()) {
                if (!ScriptApi{*game}.startConversation(game->controlledObject(), options.playDialogue)) {
                    logWarn(concat("play dialogue did not start: ", options.playDialogue));
                }
            } else if (options.demoDialogue) {
                const std::size_t index = game->findEntity("end_trask");
                if (index != static_cast<std::size_t>(-1)) {
                    const kotor::Entity& entity = game->scene().entities[index];
                    kotor::Vec3 view;
                    if (game->findClearView(entity.position, 3.5f, view)) {
                        game->setPositionForTest(view);
                    } else {
                        game->setPositionForTest(game->scene().entry);
                    }
                    game->faceTowards(entity.position);
                    if (!game->startDialogue(index)) {
                        logWarn("demo dialogue did not start");
                    }
                } else {
                    logWarn("demo dialogue: end_trask missing");
                }
            } else if (options.demoCombat) {
                const std::size_t index = firstHostile(*game);
                if (index != static_cast<std::size_t>(-1)) {
                    const kotor::Entity& entity = game->scene().entities[index];
                    kotor::Vec3 view;
                    if (game->findClearView(entity.position, 4.0f, view)) {
                        game->setPositionForTest(view);
                    } else {
                        game->setPositionForTest({entity.position.x, entity.position.y - 3.0f,
                                                  entity.position.z});
                    }
                    game->faceTowards(entity.position);
                    game->attackNearestHostile();
                    for (int i = 0; i < 2; ++i) {
                        game->update(1.0f / 60.0f, InputState{});
                    }
                } else {
                    logWarn("demo combat: no hostile target");
                }
            }
        } catch (const std::exception& error) {
            logError(concat("KotOR module load failed: ", error.what()));
            return 8;
        }
    } else if (options.sceneStats) {
        logError("--scene-stats requires --module <stem>");
        return 2;
    }

    logInfo(concat("kotor_engine ", kEngineVersion, " starting (SDL ", SDL_MAJOR_VERSION, ".",
                   SDL_MINOR_VERSION, ".", SDL_MICRO_VERSION, ")"));

    if (options.headless) {
        SDL_SetHint(SDL_HINT_VIDEO_DRIVER, "dummy");
        logInfo("Headless mode requested: forcing the SDL dummy video driver");
    }

    if (!SDL_Init(SDL_INIT_VIDEO | SDL_INIT_EVENTS)) {
        logError(concat("SDL_Init failed: ", SDL_GetError()));
        return 3;
    }

    const char* videoDriver = SDL_GetCurrentVideoDriver();
    logInfo(concat("SDL video driver: ", videoDriver != nullptr ? videoDriver : "<unknown>"));

    RuntimeState state;

    if (game && !options.headless && !options.noAudio) {
        audioOutput = std::make_unique<audio::Output>(game->audio().mixer());
        if (audioOutput->valid()) {
            logInfo(concat("Audio device: ", audioOutput->device()));
        } else {
            logWarn("Audio device unavailable; continuing silent");
            audioOutput.reset();
        }
    }
    if (game && !options.audioCapture.empty()) {
        if (game->audio().mixer().startCapture(options.audioCapture)) {
            logInfo(concat("Audio capture: ", options.audioCapture, "_<bus>.wav"));
        } else {
            logWarn(concat("Audio capture could not open ", options.audioCapture));
        }
    }
    // The shipped GUI (loading screen, menus, panels) is available in every windowed run;
    // --gui-screen and --chargen-gui additionally open one screen at start.
    const bool guiRequested = !options.guiScreen.empty() || options.chargenGui;
    if (game && (guiRequested || !options.headless)) {
        if (guiRequested) {
            game->stopMovie();
        }
        try {
            state.guiInstall = std::make_unique<kotor::Install>(game->installPath());
            state.guiInstall->bindModule(game->module());
            state.guiInstall->addPacks();
            state.guiSystem = std::make_unique<GuiSystem>(*state.guiInstall);
            const std::string screen = options.chargenGui ? "classsel" : options.guiScreen;
            if (options.chargenGui) {
                chargenGui = std::make_unique<ChargenGuiState>(game->rules());
                shuffleChargenPortraits(chargenGui->chargen, options);
            }
            if (!guiRequested) {
                // nothing to open yet
            } else if (state.guiSystem->open(screen)) {
                logInfo(concat("GUI screen loaded: ", state.guiSystem->screenName(),
                               " controls=", state.guiSystem->screen()->controlCount));
                if (!options.guiAction.empty()
                    && !state.guiSystem->activate(options.guiAction)) {
                    logWarn(concat("GUI action not found: ", options.guiAction));
                }
            } else {
                logWarn(concat("GUI screen not found: ", screen));
            }
        } catch (const kotor::FormatError& error) {
            logWarn(concat("GUI screen parse failed: ", error.what()));
        }
    }
    if (game && !options.moviePlay.empty()) {
        if (game->playMovie(options.moviePlay)) {
            if (options.movieTime >= 0.0f) {
                game->seekMovie(options.movieTime);
            }
            logInfo(concat("Movie playing: ", game->movieName(),
                           " duration=", game->movieDuration(),
                           " frame=", game->movieFrameIndex(),
                           " decoder=", kotor::BinkPlayer::available() ? "ffmpeg" : "none"));
        } else {
            logWarn(concat("Movie failed to start: ", options.moviePlay));
        }
    }
    if (game) {
        game->setDialogueAutoAdvance(!options.noAutoAdvance);
    }
    if (game && options.startupMovies && !options.noMovies) {
        if (game->playStartupMovies()) {
            logInfo(concat("Startup movies: ", game->movieName(), " first, ",
                           game->queuedMovies(), " queued"));
        } else {
            logWarn("Startup movies could not start (leclogo/biologo/legal)");
        }
    }
    if (game && options.facialDemo >= 0) {
        game->stopMovie();
        kotor::LipSync lip;
        lip.name = "facial_demo";
        lip.duration = 2.0f;
        lip.frames.push_back({0.0f, static_cast<std::uint8_t>(options.facialDemo)});
        lip.frames.push_back({2.0f, static_cast<std::uint8_t>(options.facialDemo)});
        game->setLipSyncForTest(std::move(lip));
        logInfo(concat("Facial demo viseme: ", options.facialDemo,
                       " name=", game->facialRig().visemeName(options.facialDemo)));
    }

    // Remaster options (render/RemasterSettings.h): settings.ini's remaster.* keys, then --remaster*. Read
    // before the backend starts because the Vulkan device is created for them. All off: Classic.
    Options backendOptions = options;
    std::filesystem::path remasterFile;
    std::string gpuSafetyNotice;
    {
        if (!options.settingsFile.empty()) {
            remasterFile = options.settingsFile;
        } else if (char* pref = SDL_GetPrefPath("kotor-remaster", "engine")) {
            remasterFile = std::filesystem::path(pref) / "settings.ini";
            SDL_free(pref);
        }
        if (!remasterFile.empty()) {
            readRemasterSettings(remasterFile, backendOptions.remaster);
        }
        for (const auto& [name, value] : options.remasterArgs) {
            applyRemasterArg(name, value, backendOptions.remaster);
        }
        // GPU safety (render/GpuSafety.h): the crash marker and the quarantine live beside the settings file (the
        // user's settings directory, never the game folder). A marker left by a run that never finished starts
        // this run in safe mode (Classic); quarantined features stay off until --remaster-reset-safe-mode.
        if (!remasterFile.empty()) {
            std::error_code ignored;
            const std::filesystem::path absolute = std::filesystem::absolute(remasterFile, ignored);
            gpuSentinel().setDirectory(absolute.has_parent_path() ? absolute.parent_path() : absolute);
            const GpuSafetyStartup safety = gpuSentinel().startup(backendOptions.remaster, options.remasterResetSafeMode);
            gpuSafetyNotice = safety.notice;
        }
        if (backendOptions.remaster.enabled || backendOptions.remaster.postAny()) {
            logInfo(concat("Remaster: ", describeRemaster(backendOptions.remaster)));
        }
    }
    const RemasterSettings& remaster = backendOptions.remaster;
    // What the HDR calibration and remaster options panels edit, live.
    RemasterSettings remasterLive = backendOptions.remaster;
    bool remasterOptionsOpen = remasterLive.optionsPanel;
    std::string remasterNotice = gpuSafetyNotice;
    int remasterNoticeFrames = gpuSafetyNotice.empty() ? 0 : 1200; // the safe mode notice: 20 s at 60 fps

    std::vector<BackendKind> candidates;
    if (options.backend == BackendKind::Auto) {
        if (options.headless) {
            candidates = {BackendKind::Null};
        } else {
            candidates = {BackendKind::Vulkan};
            if (options.allowFallback) {
                candidates.push_back(BackendKind::OpenGL);
            }
        }
    } else {
        candidates = {options.backend};
    }

    std::string error;
    for (const BackendKind kind : candidates) {
        logInfo(concat("Trying backend: ", buildLabel(kind)));
        if (kind == BackendKind::OpenGL) {
            std::string attributeError;
            if (!setGlWindowAttributes(attributeError)) {
                logWarn(concat("SDL_GL_SetAttribute failed: ", attributeError));
                continue;
            }
        }
        state.window = SDL_CreateWindow(options.title.c_str(), options.width, options.height,
                                        windowFlagsFor(kind, options));
        if (state.window == nullptr) {
            logWarn(concat(buildLabel(kind), " window creation failed: ", SDL_GetError()));
            continue;
        }

        state.backend = createBackend(kind, error);
        if (!state.backend) {
            logWarn(concat(buildLabel(kind), " backend unavailable: ", error));
            SDL_DestroyWindow(state.window);
            state.window = nullptr;
            continue;
        }

        error.clear();
        if (!state.backend->initialize(state.window, backendOptions, error)) {
            logWarn(concat(buildLabel(kind), " initialization failed: ", error));
            state.backend->shutdown();
            state.backend.reset();
            SDL_DestroyWindow(state.window);
            state.window = nullptr;
            continue;
        }

        state.activeBackend = kind;
        break;
    }

    if (!state.backend || state.window == nullptr) {
        logError(concat("No usable render backend for the requested selection (",
                        backendName(options.backend), "). See the messages above."));
        audioOutput.reset();
        SDL_Quit();
        return 5;
    }

    logInfo(concat("Backend ready: ", state.backend->info().name));
    logInfo(concat("  API:       ", state.backend->info().apiVersion));
    logInfo(concat("  Device:    ", state.backend->info().device));
    logInfo(concat("  Swapchain: ", state.backend->info().swapchain));
    if (!remaster.hiresTextures.empty()) {
        // Remaster S16-01 (Vulkan only): the backend takes replacements at upload; GL keeps Classic.
        if (state.activeBackend != BackendKind::Vulkan) {
            logWarn("hires textures: Vulkan only; this backend keeps the shipped textures");
        } else {
            std::string cacheError;
            auto cache = kotor::TextureCache::open(remaster.hiresTextures,
                                                   game ? std::filesystem::path(game->installPath())
                                                        : std::filesystem::path(options.install),
                                                   cacheError);
            if (!cache) {
                logWarn(concat("hires textures off: ", cacheError));
            } else {
                cache->setDecoder(".png", [](const std::filesystem::path& file, kotor::Image& out, std::string& why) {
                    SDL_Surface* loaded = SDL_LoadPNG(file.string().c_str());
                    if (loaded == nullptr) {
                        why = SDL_GetError();
                        return false;
                    }
                    SDL_Surface* rgba = SDL_ConvertSurface(loaded, SDL_PIXELFORMAT_RGBA32);
                    SDL_DestroySurface(loaded);
                    if (rgba == nullptr) {
                        why = SDL_GetError();
                        return false;
                    }
                    out.width = rgba->w;
                    out.height = rgba->h;
                    out.rgba.resize(static_cast<std::size_t>(rgba->w) * static_cast<std::size_t>(rgba->h) * 4u);
                    for (int y = 0; y < rgba->h; ++y) {
                        std::memcpy(out.rgba.data() + static_cast<std::size_t>(y) * rgba->w * 4u,
                                    static_cast<const std::uint8_t*>(rgba->pixels) + static_cast<std::size_t>(y) * rgba->pitch,
                                    static_cast<std::size_t>(rgba->w) * 4u);
                    }
                    SDL_DestroySurface(rgba);
                    return true;
                });
                cache->setLogger([](const std::string& line) { logWarn(line); });
                logInfo(concat("hires textures: ", cache->entries(), " files under ", remaster.hiresTextures.string()));
                state.textureCache = cache;
                state.backend->setTextureCache(std::move(cache));
            }
        }
    }

    IMGUI_CHECKVERSION();
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.IniFilename = nullptr; // deterministic, no stray imgui.ini in test runs
    io.ConfigFlags |= ImGuiConfigFlags_NavEnableKeyboard;
    ImGui::StyleColorsDark();

    if (state.backend->supportsImGui()) {
        if (!state.backend->initializeImGui(state.window, error)) {
            logError(concat("ImGui backend initialization failed: ", error));
            destroyRuntime(state);
            audioOutput.reset();
            SDL_Quit();
            return 5;
        }
        state.imguiReady = true;
        logInfo(concat("ImGui ", IMGUI_VERSION, " renderer initialized"));
    } else {
        logInfo("ImGui disabled for the null backend (use a GPU backend for the overlay)");
    }

    const std::string savePath = options.savePath.empty() ? "engine-save.txt" : options.savePath;
    if (game && options.loadSave) {
        if (game->load(savePath)) {
            logInfo(concat("Loaded player state from ", savePath));
        } else {
            logWarn(concat("Could not load player state from ", savePath));
        }
    }
    // Remaster per-scene lighting (kotor/SceneLight.h): only while the remaster frame runs, so Classic, GL and a
    // remaster frame that fell back never see a file. Applied to the scene loaded now and to every later module.
    if (game && (!remaster.sceneLight.empty() || !remaster.sceneLightDir.empty())) {
        if (state.backend->remasterStatus().empty()) {
            logWarn("Remaster scene light: not applied, the remaster frame is not running");
        } else {
            const std::filesystem::path file = remaster.sceneLight;
            const std::filesystem::path dir = remaster.sceneLightDir;
            const auto apply = [file, dir](kotor::Scene& scene) {
                const std::filesystem::path path = kotor::resolveSceneLight(file, dir, scene.module);
                if (path.empty()) {
                    logInfo(concat("Remaster scene light: none for module ", scene.module));
                    return;
                }
                auto light = std::make_shared<kotor::SceneLight>();
                std::string lightError;
                if (!kotor::loadSceneLight(path, *light, lightError)) {
                    logWarn(concat("Remaster scene light ", path.string(), " refused: ", lightError));
                    return;
                }
                if (!light->appliesTo(scene.module)) {
                    logWarn(concat("Remaster scene light ", path.string(), " is for module ", light->module,
                                   ", not ", scene.module, ": not applied"));
                    return;
                }
                const std::vector<std::string> lines = kotor::applySceneLight(light, scene);
                logInfo(concat("Remaster scene light ", path.string(), " applied to ", scene.module, " (",
                               lines.size(), " changes)"));
                for (const std::string& line : lines) {
                    logInfo(concat("  scene light: ", line));
                }
            };
            apply(game->scene());
            game->setSceneHook(apply);
        }
    }
    if (game) {
        state.backend->setScene(&game->scene());
        state.backend->setCamera(game->camera());
        // ENGINE CHOICE (pointer in play): the cursor is free, as in retail, so the top menu bar
        // and every HUD control answer it without a key press. Camera look is taken while the right
        // mouse button is held (the cursor hides and the motion turns the camera, then the cursor
        // is free again on release); F1 locks look on for good and releases it again.
        SDL_SetWindowRelativeMouseMode(state.window, false);
    }
    // Portrait art for the HUD, character panel and chargen, and the chargen 3D stage.
    ChargenVisuals visuals;
    std::unique_ptr<PortraitImages> portraitImages;
    std::unique_ptr<ChargenPreview> chargenPreview;
    std::unique_ptr<ChargenPreviewGate> previewGate;
    std::unique_ptr<MenuScene> menuScene;
    std::unique_ptr<UserSettings> userSettings;
    std::unique_ptr<FrontEnd> frontEnd;
    std::unique_ptr<GuiSystem> hudGui;
    bool hudHidden = options.hideHud; // capture only: --hide-hud, toggled by the script's `hud on|off`
    std::unique_ptr<GuiSystem> pauseGui; // pause.gui, CSWGuiInGamePause (006c03b0)
    std::unique_ptr<GuiSystem> tooltipGui; // tooltip<size>.gui, the pointer's box (00624af0)
    std::unique_ptr<GuiSystem> barkGui;    // barkbubble.gui, BarkString's box (006a9770)
    int pauseReason = 4;                 // CGuiInGame::SetPaused reason; 4 is the pause key (00621210)
    std::unique_ptr<GameScreens> gameScreens;
    std::unique_ptr<GuiSystem> dialogueGui;
    std::unique_ptr<GuiSystem> computerGui; // the terminal screen of a Computer conversation
    std::unique_ptr<GuiSystem> computerCameraGui; // its live camera feed (computercamera.gui, 006a95f0)
    LoadScreenProbe loadScreenProbe;
    std::unique_ptr<DialogueScreen> dialogueScreen;
    std::unique_ptr<Hud> hud;
    std::unique_ptr<GuiSystem> loadScreenGui; // its own screen stack: the hook runs inside update()
    std::unique_ptr<FrontEndGate> frontEndGate;
    std::filesystem::path settingsPath;
    // Window size and fullscreen from the options screen or F11: (width, height, fullscreen).
    // 0 keeps the size, -1 keeps the fullscreen state.
    std::function<void(int, int, int)> applyDisplay;
    std::string hudTooltipShown;
    GuiPainter::Stats hudStats; // what the HUD's own paint drew (the menu bar paints after it)
    GuiView hudViewUsed;
    GuiView hudPickView; // the layout the pointer is tested against (the HUD moves its controls)
    std::function<std::string(float, float)> hudPickAt; // the HUD button under a window pixel (empty: none)
    std::unique_ptr<TextureWrapGate> wrapGate;
    int gateExit = options.textureWrapCheck && !game ? 67 : 0;
    if (options.textureWrapCheck && game) {
        wrapGate = std::make_unique<TextureWrapGate>();
    }
    bool chargenStage = false;
    bool gamePreviewShown = false; // an in-game 3D frame holds the backend's preview scene
    // New Game from the main menu runs the shipped chargen and then enters the first module.
    bool newGameFlow = false;
    // The 3D stage behind classsel/portcust: only the models, as in retail, no module.
    const auto setUpChargenStage = [&]() {
        if (!state.backend->supportsPreview()) {
            logWarn("chargen: this backend cannot draw 3D previews; model controls stay empty");
            return;
        }
        if (!chargenPreview) {
            chargenPreview = std::make_unique<ChargenPreview>(game->install(), game->rules());
        }
        if (!chargenPreview->ready()) {
            logWarn(concat("chargen: preview unavailable: ", chargenPreview->error()));
            chargenPreview.reset();
            return;
        }
        visuals.preview = chargenPreview.get();
        state.backend->setScene(nullptr);
        chargenStage = true;
    };
    // The player's options (autopause, feedback bits such as subtitles) feed the simulation, so they are read for every
    // backend, not only when the GUI is up: a null run and a windowed run of the same walk must play the same game.
    if (game) {
        std::filesystem::path userDir;
        if (char* pref = SDL_GetPrefPath("kotor-remaster", "engine")) {
            userDir = pref;
            SDL_free(pref);
        }
        settingsPath = options.settingsFile.empty() ? userDir / "settings.ini"
                                                    : std::filesystem::path(options.settingsFile);
        userSettings = std::make_unique<UserSettings>();
        if (!userSettings->load(settingsPath)) {
            // First run: start from the volumes the install's swkotor.ini carries.
            const AudioSystem::UserVolumes& ini = game->audio().userVolumes();
            userSettings->set("sound.music", ini.music * 100.0f);
            userSettings->set("sound.voice", ini.voice * 100.0f);
            userSettings->set("sound.effects", ini.effects * 100.0f);
            userSettings->set("sound.movie", ini.movie * 100.0f);
            userSettings->dirty = false;
        }
    }
    if (game && state.imguiReady) {
        portraitImages = std::make_unique<PortraitImages>(game->install());
        visuals.backend = state.backend.get();
        visuals.portraits = portraitImages.get();
        gVisuals = &visuals;
        if (state.guiSystem && state.guiInstall) {
            GameSession* session = &*game;
            state.guiPainter = std::make_unique<GuiPainter>(
                *state.guiInstall, state.backend.get(),
                [session](std::uint32_t strref) { return session->localization().tlk().text(strref); });
            gGuiPainter = state.guiPainter.get();
            {
                std::filesystem::path userDir;
                if (char* pref = SDL_GetPrefPath("kotor-remaster", "engine")) {
                    userDir = pref;
                    SDL_free(pref);
                }
                const std::filesystem::path savesRoot = options.savesDir.empty()
                    ? userDir / "saves" : std::filesystem::path(options.savesDir);
                frontEnd = std::make_unique<FrontEnd>(*state.guiSystem, *game, *state.guiPainter,
                                                      *userSettings, savesRoot);
                frontEnd->applyAudio();
                applyDisplay = [&](int width, int height, int fullscreen) {
                    SDL_Window* window = state.window;
                    if (window == nullptr || !frontEnd) {
                        return;
                    }
                    if (fullscreen == 1) {
                        SDL_SetWindowFullscreen(window, true);
                    } else {
                        if (fullscreen == 0) {
                            SDL_SetWindowFullscreen(window, false);
                        }
                        if (width > 0 && height > 0) {
                            SDL_SetWindowSize(window, width, height);
                            SDL_SetWindowPosition(window, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
                        }
                    }
                    SDL_SyncWindow(window);
                    int w = 0;
                    int h = 0;
                    SDL_GetWindowSizeInPixels(window, &w, &h);
                    SDL_Rect desktop{};
                    SDL_GetDisplayBounds(SDL_GetDisplayForWindow(window), &desktop);
                    const bool full = (SDL_GetWindowFlags(window) & SDL_WINDOW_FULLSCREEN) != 0;
                    frontEnd->setDisplay(w, h, full, desktop.w, desktop.h);
                    logInfo(concat("Display: ", w, "x", h, full ? " fullscreen" : " windowed", " (desktop ",
                                   desktop.w, "x", desktop.h, ")"));
                };
                applyDisplay(0, 0, -1);
                if (!options.sizeGiven && !options.hidden && !options.headless) {
                    // The size the player last chose, unless the command line named one.
                    if (options.fullscreen || userSettings->get("graphics.fullscreen") != 0.0f) {
                        applyDisplay(0, 0, 1);
                    } else if (userSettings->get("graphics.width") >= 640.0f
                               && userSettings->get("graphics.height") >= 480.0f) {
                        applyDisplay(static_cast<int>(userSettings->get("graphics.width")),
                                     static_cast<int>(userSettings->get("graphics.height")), 0);
                    }
                }
                visuals.frontEnd = frontEnd.get();
                gameScreens = std::make_unique<GameScreens>(*state.guiSystem, *game, *state.guiPainter);
                visuals.gameScreens = gameScreens.get();
                loadScreenGui = std::make_unique<GuiSystem>(*state.guiInstall);
                hudGui = std::make_unique<GuiSystem>(*state.guiInstall);
                pauseGui = std::make_unique<GuiSystem>(*state.guiInstall);
                if (!pauseGui->open("pause")) {
                    pauseGui.reset();
                }
                tooltipGui = std::make_unique<GuiSystem>(*state.guiInstall);
                if (!tooltipGui->open("tooltip8x6")) {
                    tooltipGui.reset();
                }
                barkGui = std::make_unique<GuiSystem>(*state.guiInstall);
                if (!barkGui->open("barkbubble")) {
                    barkGui.reset();
                }
                {
                    int windowW = 0;
                    int windowH = 0;
                    SDL_GetWindowSizeInPixels(state.window, &windowW, &windowH);
                    float designW = 0.0f;
                    float designH = 0.0f;
                    const std::string layout = Hud::layoutFor(static_cast<float>(windowW), static_cast<float>(windowH), designW, designH);
                    if (hudGui->open(layout)) {
                        hud = std::make_unique<Hud>(*hudGui, *game, gameScreens.get());
                    } else {
                        logWarn(concat("the HUD screen ", layout, " is missing"));
                    }
                }
                // The HUD's controls move with the window edges, so the pointer is tested against
                // where the painter put them (window pixels), not against the file's rectangles.
                hudPickAt = [&hudGui, &hudPickView](float px, float py) -> std::string {
                    const kotor::GuiScreen* screen = hudGui->screen();
                    if (screen == nullptr) {
                        return {};
                    }
                    for (auto it = screen->controls.rbegin(); it != screen->controls.rend(); ++it) {
                        if (it->type != 6 && it->type != 7) {
                            continue;
                        }
                        const GuiControlState controlState = hudGui->state(it->key);
                        if (!controlState.visible) {
                            continue;
                        }
                        if (guiControlPixels(hudPickView, *it, controlState.offsetX, controlState.offsetY).contains(px, py)) {
                            return it->key;
                        }
                    }
                    return {};
                };
                hudGui->setPicker(hudPickAt);
                dialogueGui = std::make_unique<GuiSystem>(*state.guiInstall);
                if (dialogueGui->open("dialog")) {
                    computerGui = std::make_unique<GuiSystem>(*state.guiInstall);
                    if (!computerGui->open("computer")) {
                        logWarn("the terminal screen computer is missing");
                        computerGui.reset();
                    }
                    if (computerGui) {
                        computerCameraGui = std::make_unique<GuiSystem>(*state.guiInstall);
                        if (!computerCameraGui->open("computercamera")) {
                            logWarn("the terminal camera screen computercamera is missing");
                            computerCameraGui.reset();
                        }
                    }
                    dialogueScreen = std::make_unique<DialogueScreen>(*dialogueGui, *game, state.guiPainter.get(),
                                                                      computerGui.get(), computerCameraGui.get());
                } else {
                    logWarn("the conversation screen dialog is missing");
                }
                game->setModuleLoadHook([&](const std::string& next) {
                    presentLoadScreen(state, *game, *loadScreenGui, next);
                    if (stateTrace && loadScreenGui->screen() != nullptr) {
                        const kotor::GuiScreen& shown = *loadScreenGui->screen();
                        stateTrace->onLoadScreen(shown.name, shown.extent.left, shown.extent.top, shown.extent.width,
                                                 shown.extent.height);
                    }
                });
                if (options.frontEndTest) {
                    frontEndGate = std::make_unique<FrontEndGate>(options.frontEndOut, savesRoot, state.window,
                                                                  options.frontEndScenario);
                    gLoadProbe = &loadScreenProbe;
                }
            }
            if (state.backend->supportsPreview() && state.guiSystem->screenName().rfind("mainmenu", 0) == 0) {
                menuScene = std::make_unique<MenuScene>(*state.guiInstall);
                if (menuScene->ready()) {
                    visuals.menu = menuScene.get();
                } else {
                    logWarn(concat("main menu 3D scene unavailable: ", menuScene->error()));
                }
            }
        }
        if (chargenGui) {
            setUpChargenStage();
            if (options.chargenPreviewTest) {
                previewGate = std::make_unique<ChargenPreviewGate>(options.chargenPreviewOut,
                                                                   false);
            }
        }
        if (options.newGameFlowTest) {
            previewGate = std::make_unique<ChargenPreviewGate>(options.chargenPreviewOut, true);
        }
    }

    std::uint64_t frames = 0;
    bool shadowProbeAsked = false;
    int shadowProbeFrame = options.shadowProbeFrame; // --shadow-probe, 0 once reported
    // Verification only: --video-effect-sequence runs one compiled fixture per
    // frame (row0|row1|row2|off) so the GPU gate can drive the real script path.
    std::vector<std::string> videoEffectSequence;
    for (std::size_t start = 0; !options.videoEffectSequence.empty()
         && start <= options.videoEffectSequence.size();) {
        const std::size_t comma = options.videoEffectSequence.find(',', start);
        const std::size_t end = comma == std::string::npos ? options.videoEffectSequence.size() : comma;
        videoEffectSequence.push_back(options.videoEffectSequence.substr(start, end - start));
        start = end + 1;
    }
    bool loggedUiGeometry = false;
    std::uint32_t lastAnimationRevision = UINT32_MAX;
    bool vfxSpawned = false;
    std::uint64_t movieTexture = 0;
    double noDeviceMixFrames = 0.0;
    std::vector<float> noDeviceScratch;
    int uploadedMovieFrame = -1;
    std::string uploadedMovieName;
    bool movieShotSaved = false;
    bool movieUploadWarned = false;
    bool running = true;
    bool mouseRelative = false; // F1: look stays captured; the right button captures it while held
    bool lookHeld = false;
    // Options: "Mouse Look" (CB_INVERTCAM, bit 1 of the options word at +8: "Mouse movement always controls the camera
    // and the cursor is not visible. Holding down CTRL or Right-Click will make the mouse cursor appear."), Mouse
    // Sensitivity (+0x50, SLI_MOUSESEN) and Reverse Mouse Buttons (+0x54, CB_REVBUTTONS).
    bool mouseLookOption = false;
    bool mouseReverseButtons = false;
    float mouseSensitivity = 1.0f;
    bool userPause = false; // Space / the pause toggle: the world waits, the HUD stays live
    bool dialogueEnterConsumed = false; // Enter cancelled a live feed this frame: the terminal behind it must not also take it
    bool pauseMenuOpen = false; // optionsingame is up: the world update waits
    bool uiPausePrev = false;
    float mouseDx = 0.0f;
    bool miniGameFireHeld = false;
    bool miniGameFrozen = false;
    int renderCheckExit = options.minigameRenderCheck && !game ? 66 : 0;
    bool renderCheckMeasured = false; // an exit before the measurement is never a pass
    CapturedFrame renderCheckFull;
    std::string renderedModule = game ? game->module() : std::string{};
    std::uint64_t moduleArrivalTicks = 0;
    int moduleArrivalLogs = 10; // the first module is logged by its loader
    std::size_t renderedMeshKey = game ? game->scene().entityMeshes.size() + game->scene().meshRevision : 0u;
    float mouseDy = 0.0f;
    std::string exitReason = "loop exited";
    double smoothedFrameMs = 0.0;
    const std::uint64_t startTicks = SDL_GetTicksNS();
    std::uint64_t previousTicks = startTicks;

    std::unique_ptr<SoakGate> soak;
    if (!options.soak.empty() && game) {
        SoakGate::Settings soakSettings;
        soakSettings.scenario = options.soak;
        soakSettings.module = game->module();
        soakSettings.out = options.soakOut;
        soakSettings.cycles = options.soakCycles;
        for (std::size_t start = 0; start < options.soakModules.size();) {
            const std::size_t comma = options.soakModules.find(',', start);
            const std::size_t end = comma == std::string::npos ? options.soakModules.size() : comma;
            soakSettings.modules.push_back(options.soakModules.substr(start, end - start));
            start = end + 1;
        }
        soak = std::make_unique<SoakGate>(std::move(soakSettings));
    }
    // A run with its own budget or clock is not paced unless --max-fps says so: see pacedFps.
    const bool offlineRun = options.frames > 0 || options.fixedDt > 0.0 || soak || wrapGate || frontEndGate
        || previewGate || options.minigameRenderCheck;
    const bool windowShown = !options.hidden && !options.headless && state.activeBackend != BackendKind::Null;
    std::uint64_t paceDeadline = 0;
    std::uint64_t paceWaits = 0;
    std::uint64_t paceLateTotal = 0;
    std::uint64_t paceLateWorst = 0;

    // keymap.2da's icpcgui column is 0 for the world's keys: they do nothing while a screen, a conversation, a movie
    // or a minigame has the input.
    const auto worldKeys = [&]() {
        return game && !game->moviePlaying() && !game->dialogue().active && !game->miniGameActive() && !game->pazaakActive()
            && !(state.guiSystem && state.guiSystem->active()) && !(gameScreens && gameScreens->open());
    };

    std::uint64_t feedbackTicks = SDL_GetTicks();
    // --input-script: the lockstep walk's steps go into SDL's queue before this frame polls it; its
    // frames are taken after the frame is drawn (below).
    InputScript inputScript;
    std::vector<std::string> inputScriptShots;
    std::uint64_t inputScriptStart = 0;
    // With --fixed-dt the script's clock is the logical one (frames x dt), not the wall clock: a windowed GPU run paced
    // by vsync and a null run spinning free must see each `wait` cover the same simulated frames.
    double inputScriptLogicalMs = 0.0;
    // Walk steps (app/WalkTools.h): the script plays the game and the run reports each step.
    WalkDriver walkDriver(options.walkGodmode, options.fixedDt);
    bool walkActive = false;
    // Capture tooling (app/Cinema.h, app/Recorder.h): the scripted cinematic camera, its depth of field and the
    // recorder. Nothing here runs unless a script line or --record asks for it.
    cinema::Director director;
    DepthOfField appliedDof;
    bool cameraHereAsked = false;
    SceneCamera lastShownCamera; // `camera here` logs the view on screen
    float lastShownDistance = 5.0f;
    bool cameraShown = false;
    FrameRecorder recorder;
    std::uint64_t recordAudioFrames = 0; // video frames whose audio has been mixed
    std::uint64_t recordVideoFrames = 0; // frames handed to the recorder
    const auto drainRecorded = [&](bool flush) {
        std::vector<CapturedFrame> recorded;
        state.backend->takeRecordedFrames(recorded, flush);
        for (CapturedFrame& frame : recorded) {
            recorder.push(std::move(frame));
            ++recordVideoFrames;
        }
    };
    const auto stopRecording = [&]() {
        if (!recorder.recording()) {
            return;
        }
        drainRecorded(true);
        state.backend->setFrameRecording(false);
        state.backend->setRendersPerFrame(1);
        if (game) {
            game->audio().mixer().stopCapture();
        }
        std::string message;
        const bool ok = recorder.finish(message);
        message = concat(message, "; frames mixed ", recordAudioFrames, ", frames read back ", recordVideoFrames);
        if (ok) {
            logInfo(message);
        } else {
            logError(message);
        }
    };
    const auto startRecording = [&](const std::string& path) {
        if (options.recordFps <= 0) {
            logError("record: needs --record-fps or --record (the run must step exactly 1/fps per frame)");
            return;
        }
        stopRecording();
        if (!state.backend->setFrameRecording(true)) {
            logError("record: this backend cannot record (Vulkan with SDR output only; HDR10 recording is not done)");
            return;
        }
        std::string error;
        if (!recorder.start(path, options.recordFps, error)) {
            logError(concat("record: ", error));
            state.backend->setFrameRecording(false);
            return;
        }
        if (game) {
            // The device would pull the mix on its own clock: the frame clock drives it while recording.
            audioOutput.reset();
            if (!game->audio().mixer().startCapture(recorder.audioPrefix())) {
                logWarn(concat("record: cannot write the audio capture ", recorder.audioPrefix()));
            }
        }
        state.backend->setRendersPerFrame(options.recordSubsteps);
        recordAudioFrames = 0;
        recordVideoFrames = 0;
        logInfo(concat("record: start ", path, " at ", options.recordFps, " fps, ", options.recordSubsteps,
                       " render(s) per recorded frame"));
    };
    // `perf start` / `perf stop <label>`: the wall-clock frame times (and, with --perf-log, the per-pass GPU times)
    // of a stretch of the script, for timing a camera path without the load and the walk to it.
    bool perfWindow = false;
    std::vector<double> perfFrameMs;
    int perfSkip = 0; // frames left out after a script shot (its readback and file write)
    const auto runCinemaLine = [&](const std::string& line) {
        std::istringstream words(line);
        std::string op;
        std::string arg;
        words >> op >> arg;
        if (op == "perf") {
            if (arg == "start") {
                perfWindow = true;
                perfFrameMs.clear();
                gpuProfiler().startWindow();
            } else if (arg == "stop") {
                std::string label;
                words >> label;
                perfWindow = false;
                logInfo(concat("perf frame ms '", label, "': ", frameTimeStats(perfFrameMs)));
                gpuProfiler().stopWindow(label);
            } else {
                logError(concat("cinema: perf start | perf stop <label>: '", line, "'"));
            }
            return;
        }
        if (op == "record") {
            std::string file;
            words >> file;
            if (arg == "start" && !file.empty()) {
                startRecording(file);
            } else if (arg == "stop") {
                stopRecording();
            } else {
                logError(concat("cinema: record start <file.mp4> | record stop: '", line, "'"));
            }
            return;
        }
        if (op == "camera" && arg == "here") {
            cameraHereAsked = true;
            return;
        }
        std::string message;
        if (!director.command(line, message)) {
            logError(concat("cinema: ", message));
        } else if (!message.empty()) {
            logInfo(concat("cinema: ", message));
        }
    };
    if (!options.stateTrace.empty() && game) {
        stateTrace = std::make_unique<StateTrace>();
        std::string traceError;
        if (stateTrace->open(options.stateTrace, options.stateTraceSamp, traceError)) {
            // A menu launch stands on a backdrop module that retail has no counterpart for.
            const bool menuBackdrop = state.guiSystem && state.guiSystem->active()
                && state.guiSystem->screenName().rfind("mainmenu", 0) == 0;
            stateTrace->attach(*game, menuBackdrop);
            logInfo(concat("state trace: ", options.stateTrace, " (every ", options.stateTraceSamp, " frames)"));
        } else {
            logError(concat("state trace: ", traceError));
            stateTrace.reset();
        }
    }
    if (!options.inputScript.empty()) {
        if (!inputScript.load(options.inputScript, options.inputScriptOut)) {
            logError(concat("input script: ", inputScript.error()));
            running = false;
        } else {
            logInfo(concat("input script: ", inputScript.steps().size(), " steps from ", options.inputScript));
            walkActive = inputScript.hasWalkSteps();
            inputScript.setAbortOnFail(!options.walkContinue);
            if (walkActive) {
                kotor::setResourceMissRecording(true);
            }
        }
    }
    if (!options.stateTraceLoad.empty() && game) {
        // --state-trace-load: the front end's Load Game outcome, without the menu.
        if (game->loadOriginalSave(options.stateTraceLoad, true)) {
            game->setThirdPerson(true);
            if (state.guiSystem) {
                state.guiSystem->close();
            }
            state.backend->setScene(&game->scene());
            state.backend->setCamera(game->camera());
        } else {
            logWarn(concat("load failed: ", options.stateTraceLoad));
        }
    }
    if (!options.recordPath.empty()) {
        startRecording(options.recordPath); // the whole run
    }
    while (running) {
        if (inputScript.active()) {
            if (inputScriptStart == 0) {
                inputScriptStart = SDL_GetTicks();
                // Arms the pre-swap read: a hidden window's front buffer is black.
                CapturedFrame warm;
                state.backend->captureFrame(warm);
            }
            // `waitfor` conditions: the walk waits on the game's state instead of a fixed time, so a
            // slower or faster load keeps ours in step with retail's frames.
            const auto walkCondition = [&](const std::string& condition) -> bool {
                std::istringstream words(condition);
                std::string what;
                std::string arg;
                words >> what >> arg;
                const bool guiUp = state.guiSystem && state.guiSystem->active();
                const bool talking = game && game->dialogue().active;
                if (what == "nogui") {
                    return game && !guiUp;
                }
                if (what == "gui") {
                    return guiUp && state.guiSystem->screenName() == arg;
                }
                if (what == "panel") {
                    return gameScreens && gameScreens->open() && gameScreens->screen() == arg;
                }
                if (what == "nopanel") {
                    return !(gameScreens && gameScreens->open());
                }
                if (what == "dialogue") {
                    return talking;
                }
                if (what == "nodialogue") {
                    return game && !talking;
                }
                if (what == "nofade") {
                    // A capture taken during the module's fade-in is darkened as a whole: wait it out.
                    return game && game->fade().opacity <= 0.0f;
                }
                // The reply list is up as DialogueScreen::update decides: a reply to say, and the entry no
                // longer being spoken (006a86a0).
                const auto repliesUp = [&]() {
                    bool sayable = false;
                    for (const DialogueOption& option : game->dialogue().options) {
                        sayable = sayable || (option.reply != UINT32_MAX && option.text != "(Continue)");
                    }
                    return sayable && !game->dialogueLineSpeaking();
                };
                if (what == "entry") { // the entry's line is on screen
                    return talking && std::to_string(game->dialogue().entry) == arg && game->dialogueLineShown()
                        && !repliesUp();
                }
                if (what == "replies") { // `replies` or `replies <entry>`: the list is shown
                    return talking && repliesUp() && (arg.empty() || std::to_string(game->dialogue().entry) == arg);
                }
                if (what == "replylist") {
                    // The reply list is up (the line is over and a reply can be said), as DialogueScreen shows it.
                    if (!talking || game->dialogueLineSpeaking()) {
                        return false;
                    }
                    for (const DialogueOption& option : game->dialogue().options) {
                        if (option.reply != UINT32_MAX && option.text != "(Continue)") {
                            return true;
                        }
                    }
                    return false;
                }
                if (what == "paused") {
                    return game && userPause;
                }
                if (what == "status") {
                    return game && game->statusSummaryOpen();
                }
                if (what == "nostatus") {
                    return game && !game->statusSummaryOpen();
                }
                return false;
            };
            if (walkActive && game) {
                walkDriver.tick(*game);
            }
            const InputScript::WalkHook walkHook = [&](const std::string& line, bool first) -> int {
                return game ? walkDriver.step(*game, line, first) : -1;
            };
            inputScriptShots = inputScript.advance(options.fixedDt > 0.0 ? static_cast<std::uint64_t>(inputScriptLogicalMs + 0.5)
                                                                     : SDL_GetTicks() - inputScriptStart,
                                                 state.window, walkCondition, walkHook);
            if (!inputScriptShots.empty()) {
                perfSkip = 2;
            }
            if (const int hudStep = inputScript.takeHud(); hudStep >= 0) {
                hudHidden = hudStep == 1;
            }
            // Lane relight: `time` / `timelapse` steps move the scene's time of day (kotor/Relight.h).
            if (const std::optional<float> hours = inputScript.timeOfDay(
                    options.fixedDt > 0.0 ? static_cast<std::uint64_t>(inputScriptLogicalMs + 0.5) : SDL_GetTicks() - inputScriptStart)) {
                if (!game || !kotor::setTimeOfDay(game->scene(), *hours)) {
                    static bool warned = false;
                    if (!warned) {
                        warned = true;
                        logWarn("input script: time of day needs a scene light file with a time_of_day block (remaster)");
                    }
                }
            }
            if (const InputScript::WaitResult waited = inputScript.takeWaitResult(); waited.fresh) {
                logInfo(concat("input script: waitfor ", waited.condition, waited.timedOut ? " TIMED OUT after " : " met after ",
                               waited.waitedMs, " ms"));
            }
            // The retail walk's override scripts (warps, spawns, removing Trask), run as retail's driver
            // runs them: no caller object (rs.py passes OBJECT_INVALID).
            for (const std::string& path : inputScript.takeScripts()) {
                std::ifstream ncs(path, std::ios::binary);
                const std::vector<std::uint8_t> bytes((std::istreambuf_iterator<char>(ncs)), std::istreambuf_iterator<char>());
                const bool ran = game && !bytes.empty() && game->runScriptNcsForTest(path, bytes, 0);
                logInfo(concat("input script: ran ", path, ran ? "" : " (FAILED)"));
            }
            for (const std::string& line : inputScript.takeCinema()) {
                runCinemaLine(line);
            }
        }
        if (userSettings) {
            mouseLookOption = userSettings->get("gameplay.invertcamera") != 0.0f;
            mouseReverseButtons = userSettings->get("mouse.reversebuttons") != 0.0f;
            // ENGINE CHOICE: retail's raw device scale was not recovered, so the slider (0..100, 50 by default)
            // scales the pointer's own units linearly about its centre.
            mouseSensitivity = std::max(userSettings->get("mouse.sensitivity"), 5.0f) / 50.0f;
        }
        SDL_Event event;
        while (SDL_PollEvent(&event)) {
            if (mouseReverseButtons
                && (event.type == SDL_EVENT_MOUSE_BUTTON_DOWN || event.type == SDL_EVENT_MOUSE_BUTTON_UP)) {
                if (event.button.button == SDL_BUTTON_LEFT) {
                    event.button.button = SDL_BUTTON_RIGHT;
                } else if (event.button.button == SDL_BUTTON_RIGHT) {
                    event.button.button = SDL_BUTTON_LEFT;
                }
            }
            if (state.imguiReady) {
                ImGui_ImplSDL3_ProcessEvent(&event);
            }
            if (event.type == SDL_EVENT_QUIT
                || event.type == SDL_EVENT_WINDOW_CLOSE_REQUESTED) {
                running = false;
                exitReason = "window closed";
            } else if (event.type == SDL_EVENT_MOUSE_MOTION && game && (mouseRelative || lookHeld) && !uiPausePrev) {
                mouseDx += event.motion.xrel * mouseSensitivity;
                mouseDy += event.motion.yrel * mouseSensitivity;
            } else if (event.type == SDL_EVENT_MOUSE_BUTTON_DOWN && event.button.button == SDL_BUTTON_RIGHT && game
                       && !mouseLookOption && !uiPausePrev && !(state.guiSystem && state.guiSystem->active())
                       && !(state.imguiReady && ImGui::GetIO().WantCaptureMouse)) {
                lookHeld = true;
                SDL_SetWindowRelativeMouseMode(state.window, true);
            } else if (event.type == SDL_EVENT_MOUSE_BUTTON_UP && event.button.button == SDL_BUTTON_RIGHT && lookHeld) {
                lookHeld = false;
                SDL_SetWindowRelativeMouseMode(state.window, mouseRelative && !uiPausePrev);
            } else if (frontEnd && frontEnd->nameEditing()
                       && (event.type == SDL_EVENT_TEXT_INPUT
                           || (event.type == SDL_EVENT_KEY_DOWN
                               && (event.key.key == SDLK_BACKSPACE || event.key.key == SDLK_RETURN
                                   || event.key.key == SDLK_KP_ENTER || event.key.key == SDLK_ESCAPE)))) {
                // The save-name panel's edit box (savename.gui EDITBOX): typed characters, Backspace, Enter for OK
                // and Escape for Cancel.
                if (event.type == SDL_EVENT_TEXT_INPUT) {
                    frontEnd->nameInput(event.text.text);
                } else if (event.key.key == SDLK_BACKSPACE) {
                    frontEnd->nameBackspace();
                } else if (event.key.key == SDLK_ESCAPE) {
                    frontEnd->nameCancel();
                } else {
                    frontEnd->nameConfirm();
                }
            } else if (chargenGui && chargenNameEditing(*chargenGui)
                       && (event.type == SDL_EVENT_TEXT_INPUT
                           || (event.type == SDL_EVENT_KEY_DOWN
                               && (event.key.key == SDLK_BACKSPACE || event.key.key == SDLK_RETURN
                                   || event.key.key == SDLK_KP_ENTER)))) {
                // The name screen's text box: typed characters, Backspace, and Enter for Finish.
                if (event.type == SDL_EVENT_TEXT_INPUT) {
                    chargenNameInput(*chargenGui, event.text.text);
                } else if (event.key.key == SDLK_BACKSPACE) {
                    chargenNameBackspace(*chargenGui);
                } else if (state.guiSystem && game) {
                    handleChargenGuiAction("END_BTN", *chargenGui, *state.guiSystem, *game);
                }
            } else if (event.type == SDL_EVENT_KEY_UP && event.key.key == SDLK_T && hud) {
                hud->setInstantToolTips(false); // ToolTips released: 005f4be0(0), 00685710 puts the combat line back
            } else if (event.type == SDL_EVENT_KEY_DOWN && event.key.key == SDLK_F10 && remasterLive.enabled) {
                remasterOptionsOpen = !remasterOptionsOpen; // the remaster options panel
            } else if (event.type == SDL_EVENT_KEY_DOWN
                       && (!state.imguiReady || !ImGui::GetIO().WantCaptureKeyboard)) {
                if (event.key.key == SDLK_ESCAPE) {
                    if (game && game->moviePlaying()) {
                        // Escape cancels a skippable movie (nwscript 769); a movie queued as
                        // not skippable plays on, and neither case closes the program.
                        const std::string skipped = game->movieName();
                        if (game->skipMovie()) {
                            logInfo(concat("Movie skipped: ", skipped));
                        }
                    } else if (state.guiSystem && state.guiSystem->active()) {
                        // A shipped screen: Escape is its Back button, not the exit key.
                        if (gameScreens && gameScreens->back()) {
                            // An in-game screen closed with its panel.
                        } else if (!guiBack(*state.guiSystem) && state.guiSystem->screenName() == "optionsingame") {
                            state.guiSystem->close(); // the pause menu resumes the game
                        }
                    } else if (game && game->dialogue().active) {
                        game->endDialogue();
                        logInfo("Dialogue closed");
                    } else if (frontEnd && state.guiSystem && state.imguiReady && game && !game->miniGameActive()
                               && !game->pazaakActive() && state.guiSystem->open("optionsingame")) {
                        // The in-game options menu pauses the world and frees the mouse. The
                        // game frame from just before it opened is what a save made from it
                        // stores as Screen.tga (retail captures the world, not the menu).
                        {
                            CapturedFrame saved;
                            if (state.backend->captureLatest(saved) && !saved.rgba.empty()) {
                                game->setSaveScreenshot(kotor::encodeSaveScreenshot(saved.rgba.data(), saved.width, saved.height));
                            }
                        }
                        pauseMenuOpen = true;
                        SDL_SetWindowRelativeMouseMode(state.window, false);
                    } else {
                        running = false;
                        exitReason = "escape pressed";
                    }
                } else if (game && worldKeys() && event.key.key == SDLK_Q && !event.key.repeat) {
                    game->cycleCombatTarget(-1); // keymap.2da row 204 SelectPrev
                } else if (game && worldKeys() && event.key.key == SDLK_E && !event.key.repeat) {
                    game->cycleCombatTarget(1); // keymap.2da row 205 SelectNext
                } else if (game && worldKeys() && event.key.key == SDLK_G && !event.key.repeat) {
                    // keymap.2da row 264 STEALTH.
                    if (game->stealthActive()) {
                        game->leaveStealth();
                    } else {
                        game->enterStealth();
                    }
                } else if (game && worldKeys() && hud && event.key.key == SDLK_T && !event.key.repeat) {
                    hud->setInstantToolTips(true); // keymap.2da row 225 ToolTips, retail 00621210 case 0xe1
                } else if (game && worldKeys() && event.key.key == SDLK_V && !event.key.repeat) {
                    game->setSoloMode(!game->soloMode()); // keymap.2da row 207, strref 48035 Solo Mode
                } else if (game && worldKeys() && event.key.key == SDLK_Y && !event.key.repeat) {
                    if (hud) {
                        hud->activate("BTN_CLEARONE"); // keymap.2da row 245 ClearOneAction
                    }
                } else if (game && worldKeys() && hud && !event.key.repeat && event.key.key >= SDLK_1 && event.key.key <= SDLK_7) {
                    // keymap.2da rows 226-238 by their character column. Retail's slots (0068b9d0): 1 to 3 the target's
                    // actions, then 4 power (row 32), 5 medical (34), 6 other item (38), 7 mine (36). The middle and
                    // right target slots are not filled yet.
                    static const char* const kSlotKeys[] = {"BTN_TARGET0", "BTN_TARGET1", "BTN_TARGET2", "BTN_ACTION0", "BTN_ACTION1", "BTN_ACTION2", "BTN_ACTION3"};
                    hud->activate(kSlotKeys[event.key.key - SDLK_1]);
                } else if (game && worldKeys() && event.key.key == SDLK_R && !event.key.repeat) {
                    // keymap.2da row 239 DefaultAction: what the cursor's target offers, which here is the nearest
                    // thing to use, else the nearest enemy to fight.
                    const std::string before = game->module();
                    if (game->activateSelected()) {
                        logInfo("Default action on the selected object");
                    } else if (game->interact()) {
                        if (game->module() != before) {
                            state.backend->setScene(&game->scene());
                            state.backend->setCamera(game->camera());
                            logInfo(concat("Transition to ", game->module(), " / ", game->scene().area));
                        } else if (game->dialogue().active) {
                            logInfo(concat("Dialogue: ", game->dialogue().speaker));
                        } else {
                            logInfo("Interaction");
                        }
                    } else {
                        game->attackNearestHostile();
                    }
                } else if (game && event.key.key == SDLK_TAB) {
                    // keymap.2da ChangeChar: the next party member takes the controls.
                    if (game->cycleLeader()) {
                        logInfo(concat("Controlling ", game->partyLeaderTag()));
                    }
                } else if (game && worldKeys() && event.key.key == SDLK_SPACE && !event.key.repeat) {
                    userPause = !userPause; // retail's pause key; the HUD's TB_PAUSE shows it
                    pauseReason = 4;
                } else if (game && worldKeys() && event.key.key == SDLK_F && !event.key.repeat) {
                    game->cancelCombat(); // keymap.2da row 240 CancleCombat
                } else if (game && game->dialogue().active && dialogueScreen && !event.key.repeat
                           && (event.key.key == SDLK_RETURN || event.key.key == SDLK_KP_ENTER)
                           && dialogueScreen->cancelFeed()) {
                    // computercamera's "Press 'Enter' to Cancel Live Feed" (006a7230 inputs 0x27 / 0x2d).
                    dialogueEnterConsumed = true;
                } else if (game && game->dialogue().active
                           && event.key.key >= SDLK_1 && event.key.key <= SDLK_9) {
                    // 006a7230: a number picks a reply only from the list on screen (keys 0xfe.. below
                    // the reply count); while the line is spoken there is none.
                    if (!dialogueScreen || dialogueScreen->repliesShown()) {
                        game->chooseDialogueOption(static_cast<std::size_t>(event.key.key - SDLK_1));
                    }
                } else if (game && worldKeys() && event.key.key == SDLK_F4) { // keymap.2da row 218 Quicksave
                    logInfo(game->save(savePath) ? concat("Saved player state to ", savePath)
                                                 : concat("Could not save to ", savePath));
                } else if (game && worldKeys() && event.key.key == SDLK_F5) { // keymap.2da row 263 QUICKLOAD
                    if (game->load(savePath)) {
                        state.backend->setScene(&game->scene());
                        state.backend->setCamera(game->camera());
                        logInfo(concat("Loaded player state from ", savePath));
                    } else {
                        logWarn(concat("Could not load player state from ", savePath));
                    }
                } else if (event.key.key == SDLK_F11 && applyDisplay && state.window != nullptr) {
                    // ENGINE CHOICE: borderless fullscreen toggle (retail had none).
                    const bool full = (SDL_GetWindowFlags(state.window) & SDL_WINDOW_FULLSCREEN) != 0;
                    applyDisplay(0, 0, full ? 0 : 1);
                    if (userSettings) {
                        userSettings->set("graphics.fullscreen", full ? 0.0f : 1.0f);
                    }
                } else if (game && event.key.key == SDLK_F1) {
                    mouseRelative = !mouseRelative;
                    SDL_SetWindowRelativeMouseMode(state.window, mouseRelative);
                    logInfo(mouseRelative ? "Mouse captured" : "Mouse released");
                } else if (game && !event.key.repeat && event.key.key == SDLK_U) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Equipment);
                } else if (game && !event.key.repeat && event.key.key == SDLK_I) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Inventory);
                } else if (game && !event.key.repeat && event.key.key == SDLK_P) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Character);
                } else if (game && !event.key.repeat && event.key.key == SDLK_K) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Abilities);
                } else if (game && !event.key.repeat && event.key.key == SDLK_J) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Messages);
                } else if (game && !event.key.repeat && event.key.key == SDLK_L) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Journal);
                } else if (game && !event.key.repeat && event.key.key == SDLK_M) {
                    pageKey(*game, state.guiSystem.get(), gameScreens.get(), UiPanel::Map);
                } else if (game && !event.key.repeat && event.key.key == SDLK_O && gameScreens) {
                    if (gameScreens->open()) {
                        gameScreens->requestOptions();
                    } else if (state.guiSystem && state.guiSystem->screenName() == "optionsingame"
                               && state.guiSystem->active()) {
                        state.guiSystem->close();
                    } else if (state.guiSystem && !state.guiSystem->active()) {
                        gameScreens->requestOptions();
                    }
                }
            }
        }

        if (game) {
            if (userSettings) {
                std::uint32_t feedback = 0;
                for (const FeedbackRow& row : FrontEnd::feedbackTable()) {
                    feedback |= userSettings->get(row.key) != 0.0f ? row.bit : 0u;
                }
                game->setFeedbackOptions(feedback);
                {
                    // CClientOptions: difficulty byte +4, Auto Level Up NPCs and AutoSave bits of +8 (writer 0061b780).
                    GameSession::GameOptions gameOptions;
                    gameOptions.difficulty = static_cast<std::int32_t>(userSettings->get("gameplay.difficulty"));
                    gameOptions.autoLevelUp = userSettings->get("gameplay.autolevelup") != 0.0f;
                    gameOptions.autosave = userSettings->get("gameplay.autosave") != 0.0f;
                    game->setGameOptions(gameOptions);
                }
                if (game->takeAutosaveRequest() && !offlineRun && frontEnd) {
                    // 000001 is the autosave slot ("%06d - %s" with AUTOSAVE, 0 is the quick save).
                    const std::filesystem::path folder = frontEnd->saveRoot() / "000001 - AUTOSAVE";
                    if (game->saveOriginalSave(folder, "AUTOSAVE")) {
                        game->noteAutosaveWritten();
                        logInfo(concat("autosave written: ", folder.string()));
                    } else {
                        logWarn(concat("autosave failed: ", folder.string()));
                    }
                }
                // Autopause (004e0ac0 reason 9 with option bit 0x4000, the Party Killed box; 005fa5a0
                // reason 1 with bit 0x1000, Enemy Sighted).
                if (const int reason = game->takeAutoPauseRequest(); reason != 0) {
                    // ENGINE CHOICE: a walk (--input-script with walk steps) plays as a player who presses on through
                    // every autopause, so no backend stops on one.
                    // Option bits of the +0x14 word (writer 0061b780, panel 006e7280): End Of Combat Round 0x800, Enemy
                    // Sighted 0x1000, Mine Sighted 0x2000, Party Killed 0x4000, Action Menu 0x8000, New Target Selected
                    // 0x10000 (CB_TRIGGERS). Reason 0xb is raised under 0x2000 (005fa5a0), 8 under 0x10000 (006218c4).
                    const bool wanted = !walkActive && ((reason == 9 && userSettings->get("autopause.partykilled") != 0.0f)
                        || (reason == 11 && !offlineRun && userSettings->get("autopause.minesighted") != 0.0f)
                        || (reason == 8 && userSettings->get("autopause.triggers") != 0.0f)
                        || (reason == 1 && userSettings->get("autopause.enemysighted") != 0.0f
                            // ENGINE CHOICE: scripted runs (gate, soak, fixed frames) would stop at every
                            // enemy; they pause for it only when a check asks for it.
                            // A state-trace load compares against a retail recording made with the option on (retail
                            // paused itself at the first enemy sighted), so it keeps the pause.
                            && (!offlineRun || game->enemySightedPauseForTest() || !options.stateTraceLoad.empty())));
                    if (wanted && !userPause) {
                        userPause = true;
                        pauseReason = reason;
                    }
                }
            }
            if (offlineRun) {
                game->holdStatusSummaryForTest(!(frontEndGate && frontEndGate->statusSummaryLive()));
            }
            // Retail's clock here is the frame's own (DAT_0078e574), running through a pause.
            const std::uint64_t feedbackNow = SDL_GetTicks();
            game->stepFeedback(options.fixedDt > 0.0 ? static_cast<float>(options.fixedDt)
                                                     : static_cast<float>(feedbackNow - feedbackTicks) * 0.001f,
                               !worldKeys());
            feedbackTicks = feedbackNow;
        }

        if (!running) {
            break;
        }

        if (mouseLookOption && game && !uiPausePrev && !userPause && state.window != nullptr && !offlineRun) {
            // Mouse look is the default state; Ctrl or the right button releases the cursor.
            const bool released = (SDL_GetModState() & SDL_KMOD_CTRL) != 0
                || (SDL_GetMouseState(nullptr, nullptr) & SDL_BUTTON_RMASK) != 0;
            if (mouseRelative == released) {
                mouseRelative = !released;
                SDL_SetWindowRelativeMouseMode(state.window, mouseRelative);
            }
        }

        const std::uint64_t now = SDL_GetTicksNS();
        gpuProfiler().cpuFrameStart();
        const double wallDeltaMs = static_cast<double>(now - previousTicks) / 1'000'000.0;
        const double deltaMs = options.fixedDt > 0.0
            ? options.fixedDt * 1000.0
            : static_cast<double>(now - previousTicks) / 1'000'000.0;
        previousTicks = now;
        if (perfWindow && perfSkip > 0) {
            --perfSkip;
        } else if (perfWindow) {
            perfFrameMs.push_back(wallDeltaMs); // the real frame time, also under --fixed-dt
        }
        if (inputScriptStart != 0) {
            inputScriptLogicalMs += deltaMs;
        }
        if (game && !audioOutput) {
            // No audio device (--no-audio or --headless): advance the mixer on the
            // frame clock so voices retire and the bus meters keep moving.
            noDeviceMixFrames += deltaMs * 48.0;
            int whole = static_cast<int>(noDeviceMixFrames);
            noDeviceMixFrames -= whole;
            if (recorder.recording()) {
                // Recording: frame n of the video carries samples [n rate / fps, (n + 1) rate / fps), in integers, so
                // the audio never drifts from the picture however long the shot.
                const std::uint64_t rate = static_cast<std::uint64_t>(game->audio().mixer().sampleRate());
                const std::uint64_t fps = static_cast<std::uint64_t>(options.recordFps);
                whole = static_cast<int>((recordAudioFrames + 1u) * rate / fps - recordAudioFrames * rate / fps);
                ++recordAudioFrames;
                noDeviceMixFrames = 0.0;
            }
            for (int left = whole; left > 0;) {
                const int chunk = std::min(left, 2048);
                noDeviceScratch.assign(static_cast<std::size_t>(chunk) * 2, 0.0f);
                game->audio().mixer().mix(noDeviceScratch.data(), chunk);
                left -= chunk;
            }
        }
        smoothedFrameMs = (smoothedFrameMs <= 0.0) ? deltaMs : (smoothedFrameMs * 0.9 + deltaMs * 0.1);
        const double elapsedSeconds = static_cast<double>(now - startTicks) / 1'000'000'000.0;

        const bool shippedChargen = chargenGui && chargenGui->active;
        if (game) {
            InputState input;
            if (!chargenActive && !shippedChargen) {
                // --input-script holds keys the same way a hand would (InputScript::keyboardState).
                const bool* keys = inputScript.active() ? inputScript.keyboardState() : SDL_GetKeyboardState(nullptr);
                input.forward = keys[SDL_SCANCODE_W] != 0;
                input.back = keys[SDL_SCANCODE_S] != 0;
                // keymap.2da: Z and C step sideways (rows 281a, 281b), A and D turn the camera (284a, 284b). The
                // turn's speed is an ENGINE CHOICE, spoken in the mouse's units.
                input.left = keys[SDL_SCANCODE_Z] != 0;
                input.right = keys[SDL_SCANCODE_C] != 0;
                const float keyTurn = static_cast<float>(keys[SDL_SCANCODE_D] != 0) - static_cast<float>(keys[SDL_SCANCODE_A] != 0);
                mouseDx += keyTurn * static_cast<float>(deltaMs) * 0.5f;
                // Retail runs by default; Shift holds the controller in its walk mode (half speed, 00679b7b).
                input.run = keys[SDL_SCANCODE_LSHIFT] == 0 && keys[SDL_SCANCODE_RSHIFT] == 0;
                input.jump = false; // Space is the pause key (retail has no jump key)
                input.mouseDx = mouseDx;
                input.mouseDy = mouseDy;
                if (options.noMovies && game->moviePlaying()) {
                    game->stopMovie();
                }
                // PauseGame holds the world until the player acknowledges it with the
                // pause key; no pause panel is drawn yet.
                if (game->scriptPauseActive() && input.jump) {
                    game->clearScriptPause();
                }
                if (const MiniGameWorld* world = game->miniGame()) {
                    // Keys follow the retail layout's meaning (006227e0). Mouse sensitivity
                    // is this window's choice: retail's raw device scale was not recovered.
                    const float seconds = std::max(static_cast<float>(deltaMs / 1000.0), 0.001f);
                    const bool leftKey = keys[SDL_SCANCODE_A] != 0 || keys[SDL_SCANCODE_LEFT] != 0;
                    const bool rightKey = keys[SDL_SCANCODE_D] != 0 || keys[SDL_SCANCODE_RIGHT] != 0;
                    const bool upKey = keys[SDL_SCANCODE_W] != 0 || keys[SDL_SCANCODE_UP] != 0;
                    const bool downKey = keys[SDL_SCANCODE_S] != 0 || keys[SDL_SCANCODE_DOWN] != 0;
                    const bool fireKey = keys[SDL_SCANCODE_SPACE] != 0
                        || (SDL_GetMouseState(nullptr, nullptr) & SDL_BUTTON_LMASK) != 0;
                    MiniGameInput miniInput;
                    miniInput.axisX = (rightKey ? 1.0f : 0.0f) - (leftKey ? 1.0f : 0.0f);
                    if (world->data.type == 1) {
                        miniInput.fire = fireKey && !miniGameFireHeld; // One gear per press.
                    } else {
                        constexpr float kDegreesPerPixel = 0.1f;
                        const float toAxis = world->movementPerSec > 0.0f
                            ? kDegreesPerPixel / (seconds * world->movementPerSec)
                            : 0.0f;
                        miniInput.axisY = (downKey ? 1.0f : 0.0f) - (upKey ? 1.0f : 0.0f);
                        miniInput.mouseX = mouseDx * toAxis;
                        miniInput.mouseY = mouseDy * toAxis;
                        miniInput.fire = fireKey; // The bank's Rate_Of_Fire paces a held trigger.
                    }
                    miniGameFireHeld = fireKey;
                    if (userSettings && userSettings->get("gameplay.reversecamera") != 0.0f) {
                        // "Reverse Minigame YAxis" (CB_REVERSE, bit 3 of the options word at +8).
                        miniInput.axisY = -miniInput.axisY;
                        miniInput.mouseY = -miniInput.mouseY;
                    }
                    if (!walkActive) {
                        game->miniGameSetInput(miniInput); // a walk's race step steers through the same call
                    }
                }
                if (pauseMenuOpen && !(state.guiSystem && state.guiSystem->active())) {
                    pauseMenuOpen = false;
                }
                // A walk asks the game's state, so a run with no screens to draw pauses on the same frames.
                const bool uiPause = pauseMenuOpen
                    || (walkActive ? game->screenHoldsWorld() : gameScreens && gameScreens->open());
                // A shipped screen over the world pauses it; a conversation keeps the world
                // running but, like a screen, frees the mouse for the panel.
                const bool mouseFreed = uiPause || (dialogueScreen && game->dialogue().active);
                if (mouseFreed != uiPausePrev) {
                    SDL_SetWindowRelativeMouseMode(state.window, mouseFreed ? false : (mouseRelative || lookHeld));
                    uiPausePrev = mouseFreed;
                }
                gpuProfiler().cpuMark("input-script");
                if (!miniGameFrozen && !game->scriptPauseActive() && !uiPause && !userPause) {
                    game->update(static_cast<float>(deltaMs / 1000.0), input);
                    gpuProfiler().cpuMark("game-update");
                } else {
                    // retail 004babb0 calls TempDeathUpdate (004b6da0) every frame, paused or not.
                    game->tickWhilePaused(static_cast<float>(deltaMs / 1000.0));
                }
                // retail 00602eb0 returns to the main menu. Interactive runs do; the gates that
                // play the ending to its end still stop here.
                if (game->gameEnded()) {
                    if (frontEnd && state.guiSystem && state.imguiReady && !options.headless && options.frames == 0
                        && options.seconds <= 0.0) {
                        logInfo("game ended: back to the main menu");
                        game->acknowledgeGameEnd();
                        pauseMenuOpen = false;
                        if (!menuScene) {
                            menuScene = std::make_unique<MenuScene>(*state.guiInstall);
                            if (menuScene->ready()) {
                                visuals.menu = menuScene.get();
                            }
                        }
                        state.guiSystem->open("mainmenu");
                    } else {
                        logInfo("game ended: leaving the session");
                        running = false;
                    }
                }
            }
            mouseDx = 0.0f;
            mouseDy = 0.0f;
            if (!options.movieShot.empty() && !movieShotSaved
                && game->movieFrame() != nullptr) {
                const kotor::BinkVideoFrame* frame = game->movieFrame();
                if (writeBmpTopDown(options.movieShot, frame->width, frame->height,
                                    frame->rgba)) {
                    movieShotSaved = true;
                    logInfo(concat("Movie frame saved: ", options.movieShot,
                                   " frame=", game->movieFrameIndex()));
                }
            }
            if (game->module() != renderedModule) {
                // A script's StartNewModule lands here, not through a key press.
                renderedModule = game->module();
                userPause = false; // retail 005f8290 clears the pause states with the module
                state.backend->setScene(&game->scene());
                renderedMeshKey = game->scene().entityMeshes.size() + game->scene().meshRevision;
                moduleArrivalTicks = SDL_GetTicksNS();
                moduleArrivalLogs = 0;
            }
            // What the frame loop is doing after a module change, every 2 s for 20 s: the screen
            // state that can hold a frame black (fade, movie, a GUI screen, minigame, conversation).
            if (moduleArrivalLogs < 10
                && SDL_GetTicksNS() - moduleArrivalTicks >= static_cast<std::uint64_t>(moduleArrivalLogs)
                       * std::uint64_t{2000000000}) {
                ++moduleArrivalLogs;
                const SceneCamera arrivalCamera = game->camera();
                const kotor::Vec3 arrivalAt = game->controlledPosition();
                logInfo(concat("module arrival ", game->module(), " t=", (moduleArrivalLogs - 1) * 2, "s fade=",
                               static_cast<int>(game->fade().mode), "/", game->fade().opacity, " movie=",
                               game->moviePlaying() ? 1 : 0, " gui=",
                               state.guiSystem && state.guiSystem->active() ? state.guiSystem->screenName() : std::string{"-"},
                               " minigame=", game->miniGameActive() ? 1 : 0, " pazaak=", game->pazaakActive() ? 1 : 0,
                               " dialogue=", game->dialogue().active ? 1 : 0, " eye=", arrivalCamera.eye.x, ",",
                               arrivalCamera.eye.y, ",", arrivalCamera.eye.z, " forward=", arrivalCamera.forward.x, ",",
                               arrivalCamera.forward.y, ",", arrivalCamera.forward.z, " pc=", arrivalAt.x, ",", arrivalAt.y,
                               ",", arrivalAt.z, " rooms=", game->scene().rooms.size(), " meshes=",
                               game->scene().entityMeshes.size()));
            }
            if (!miniGameFrozen) {
                game->bakeMiniGame();
            }
            if (!options.spawnVfx.empty() && !vfxSpawned) {
                // --spawn-vfx id[:n]: a held visual effect on the nth creature (gallery shots).
                vfxSpawned = true;
                const std::size_t colon = options.spawnVfx.find(':');
                const int wanted = colon == std::string::npos ? 0 : std::atoi(options.spawnVfx.c_str() + colon + 1);
                // The same order --capture-camera creature:n uses: alive, nearest the entry first.
                const kotor::Scene& vfxScene = game->scene();
                std::vector<std::size_t> creatures;
                for (std::size_t i = 0; i < vfxScene.entities.size(); ++i) {
                    if (vfxScene.entities[i].kind == kotor::EntityKind::Creature && !vfxScene.entities[i].dead) {
                        creatures.push_back(i);
                    }
                }
                std::stable_sort(creatures.begin(), creatures.end(), [&](std::size_t a, std::size_t b) {
                    return kotor::length(vfxScene.entities[a].position - vfxScene.entry)
                        < kotor::length(vfxScene.entities[b].position - vfxScene.entry);
                });
                if (wanted >= 0 && static_cast<std::size_t>(wanted) < creatures.size()) {
                    EffectDirector::Spawn request;
                    request.vfx = std::atoi(options.spawnVfx.c_str());
                    request.target = creatures[static_cast<std::size_t>(wanted)];
                    request.targetObject = game->objectForEntityIndex(request.target);
                    request.permanent = true;
                    // id:n:s: a beam (--spawn-vfx) coming from the sth creature.
                    if (const std::size_t beam = options.spawnVfx.find(':', colon == std::string::npos ? colon : colon + 1);
                        beam != std::string::npos) {
                        const int source = std::atoi(options.spawnVfx.c_str() + beam + 1);
                        if (source >= 0 && static_cast<std::size_t>(source) < creatures.size()) {
                            request.beamSource = creatures[static_cast<std::size_t>(source)];
                        }
                    }
                    game->effects().spawn(request);
                }
            }
            {
                // Spawned creatures and changed weapons brought geometry the GPU has not seen.
                runCaptureActions(*game, *state.backend, options.captureAction, frames);
                const std::size_t meshKey = game->scene().entityMeshes.size() + game->scene().meshRevision;
                if (meshKey != renderedMeshKey && !chargenStage) {
                    renderedMeshKey = meshKey;
                    const auto syncStart = std::chrono::steady_clock::now();
                    state.backend->syncSceneMeshes(&game->scene());
                    logInfo(concat("scene sync: ", std::chrono::duration<double, std::milli>(
                                                       std::chrono::steady_clock::now() - syncStart).count(), " ms"));
                    lastAnimationRevision = game->animationRevision() - 1u;
                }
            }
            if (!wrapGate || wrapGate->finished()) {
                SceneCamera frameCamera = game->camera();
                if (inputScript.active() && inputScript.camera().on) {
                    // The walk's recorded retail camera (walk.tsv cam_eye/cam_fwd/cam_up/cam_fovy).
                    const InputScript::Camera& c = inputScript.camera();
                    frameCamera.eye = {c.eye[0], c.eye[1], c.eye[2]};
                    frameCamera.forward = {c.forward[0], c.forward[1], c.forward[2]};
                    frameCamera.up = {c.up[0], c.up[1], c.up[2]};
                    frameCamera.fovYDegrees = c.fovy;
                }
                {
                    // Capture tooling: the cinematic camera (app/Cinema.h) on the game clock, its depth of field.
                    const auto resolve = [&](const std::string& who, cinema::V3& at) {
                        if (who == "player") {
                            const kotor::Vec3 p = game->controlledPosition();
                            at = {p.x, p.y, p.z};
                            return true;
                        }
                        const auto lower = [](std::string text) {
                            std::transform(text.begin(), text.end(), text.begin(),
                                           [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                            return text;
                        };
                        const std::string wanted = lower(who);
                        for (const kotor::Entity& entity : game->scene().entities) {
                            if (lower(entity.tag) == wanted) {
                                at = {entity.position.x, entity.position.y, entity.position.z};
                                return true;
                            }
                        }
                        return false;
                    };
                    const auto toVec = [](cinema::V3 v) { return kotor::Vec3{v.x, v.y, v.z}; };
                    cinema::Pose pose;
                    bool posed = false;
                    if (director.active()
                        && director.evaluate(static_cast<float>(deltaMs / 1000.0), frameCamera.fovYDegrees, resolve, pose)) {
                        posed = true;
                        const kotor::Vec3 forward = kotor::normalize(toVec(pose.target) - toVec(pose.eye));
                        kotor::Vec3 right = kotor::cross(forward, kotor::Vec3{0.0f, 0.0f, 1.0f});
                        right = kotor::length(right) > 1e-4f ? kotor::normalize(right) : kotor::Vec3{1.0f, 0.0f, 0.0f};
                        const kotor::Vec3 up = kotor::cross(right, forward);
                        const float roll = pose.roll * 3.14159265f / 180.0f;
                        frameCamera.eye = toVec(pose.eye);
                        frameCamera.forward = forward;
                        frameCamera.up = up * std::cos(roll) + right * std::sin(roll);
                        frameCamera.fovYDegrees = pose.fovy;
                    }
                    // What `dof track` and `camera here` look at: the shot's target, else the player's chest.
                    kotor::Vec3 lookAt = posed ? toVec(pose.target)
                                               : game->controlledPosition() + kotor::Vec3{0.0f, 0.0f, 1.4f};
                    const float lookDistance = std::max(kotor::dot(lookAt - frameCamera.eye, frameCamera.forward), 0.5f);
                    const cinema::Director::Dof& wanted = director.dof();
                    DepthOfField dof;
                    dof.on = wanted.on;
                    dof.focusDistance = wanted.track ? lookDistance : wanted.focus;
                    dof.fNumber = wanted.fNumber;
                    if (dof.on != appliedDof.on || dof.focusDistance != appliedDof.focusDistance
                        || dof.fNumber != appliedDof.fNumber) {
                        state.backend->setDepthOfField(dof);
                        appliedDof = dof;
                    }
                    if (cameraHereAsked) {
                        // The view on screen when the line came due: last frame's camera (a shot started on the same
                        // line would otherwise be logged instead).
                        cameraHereAsked = false;
                        const SceneCamera& shown = cameraShown ? lastShownCamera : frameCamera;
                        const float distance = cameraShown ? lastShownDistance : lookDistance;
                        lookAt = shown.eye + shown.forward * distance;
                        char text[256];
                        std::snprintf(text, sizeof(text), "key 0.0  %.3f %.3f %.3f  %.3f %.3f %.3f  %.1f", shown.eye.x,
                                      shown.eye.y, shown.eye.z, lookAt.x, lookAt.y, lookAt.z, shown.fovYDegrees);
                        logInfo(concat("camera here: ", text));
                    }
                    lastShownCamera = frameCamera;
                    lastShownDistance = lookDistance;
                    cameraShown = true;
                }
                if (!options.captureCamera.empty()) {
                    kotor::Vec3 target;
                    float fov = frameCamera.fovYDegrees;
                    if (kotor::captureCameraPose(game->scene(), options.captureCamera, frameCamera.eye, target, fov)) {
                        const kotor::Vec3 toTarget = target - frameCamera.eye;
                        const float toTargetLength = std::max(kotor::length(toTarget), 0.001f);
                        frameCamera.forward = {toTarget.x / toTargetLength, toTarget.y / toTargetLength,
                                               toTarget.z / toTargetLength};
                        frameCamera.up = {0.0f, 0.0f, 1.0f};
                        frameCamera.fovYDegrees = fov;
                        static bool loggedCaptureView = false;
                        if (!loggedCaptureView) {
                            loggedCaptureView = true;
                            const kotor::Scene& shown = game->scene();
                            // What the middle of the view looks at, nearest first (either winding).
                            {
                                const kotor::Vec3 ray = kotor::normalize(target - frameCamera.eye);
                                struct Hit {
                                    float distance;
                                    const kotor::TextureBatch* batch;
                                    std::uint32_t vertex;
                                    float u;
                                    float v;
                                };
                                std::vector<Hit> hits;
                                for (const kotor::TextureBatch& batch : shown.batches) {
                                    for (std::uint32_t i = 0; i + 2u < batch.indexCount; i += 3u) {
                                        const kotor::Vec3 v0 = shown.vertices[shown.indices[batch.firstIndex + i]].position;
                                        const kotor::Vec3 e1 = shown.vertices[shown.indices[batch.firstIndex + i + 1u]].position - v0;
                                        const kotor::Vec3 e2 = shown.vertices[shown.indices[batch.firstIndex + i + 2u]].position - v0;
                                        const kotor::Vec3 cp = kotor::cross(ray, e2);
                                        const float det = kotor::dot(e1, cp);
                                        if (std::abs(det) < 1e-7f) {
                                            continue;
                                        }
                                        const kotor::Vec3 t0 = frameCamera.eye - v0;
                                        const float u = kotor::dot(t0, cp) / det;
                                        const kotor::Vec3 q = kotor::cross(t0, e1);
                                        const float v = kotor::dot(ray, q) / det;
                                        const float d = kotor::dot(e2, q) / det;
                                        if (u >= 0.0f && v >= 0.0f && u + v <= 1.0f && d > 0.0f) {
                                            hits.push_back({det > 0.0f ? d : -d, &batch, batch.firstIndex + i, u, v});
                                        }
                                    }
                                }
                                std::sort(hits.begin(), hits.end(), [](const Hit& a, const Hit& b) {
                                    return std::abs(a.distance) < std::abs(b.distance);
                                });
                                for (std::size_t i = 0; i < hits.size() && i < 4u; ++i) {
                                    const kotor::TextureBatch& batch = *hits[i].batch;
                                    const kotor::SceneVertex& a = shown.vertices[shown.indices[hits[i].vertex]];
                                    const kotor::SceneVertex& b = shown.vertices[shown.indices[hits[i].vertex + 1u]];
                                    const kotor::SceneVertex& c = shown.vertices[shown.indices[hits[i].vertex + 2u]];
                                    const float w = 1.0f - hits[i].u - hits[i].v;
                                    const float lu = a.uv1.x * w + b.uv1.x * hits[i].u + c.uv1.x * hits[i].v;
                                    const float lv = a.uv1.y * w + b.uv1.y * hits[i].u + c.uv1.y * hits[i].v;
                                    int texel = -1;
                                    if (batch.lightmap < shown.textures.size()) {
                                        const kotor::Image& image = shown.textures[batch.lightmap].image;
                                        const int px = std::clamp(static_cast<int>((lu - std::floor(lu)) * static_cast<float>(image.width)), 0, image.width - 1);
                                        const int py = std::clamp(static_cast<int>((lv - std::floor(lv)) * static_cast<float>(image.height)), 0, image.height - 1);
                                        texel = image.rgba[static_cast<std::size_t>(py * image.width + px) * 4u];
                                    }
                                    logInfo(concat("capture hit uv: lightmap uv ", lu, ",", lv, " texel red ", texel,
                                                   " corners ", a.uv1.x, ",", a.uv1.y, " ", b.uv1.x, ",", b.uv1.y));
                                    {
                                        // Why this pixel looks as it does: texels, self illumination, environment.
                                        const auto rgbaAt = [&](std::uint32_t index, float x, float y) {
                                            std::string out = "none";
                                            if (index < shown.textures.size() && !shown.textures[index].image.rgba.empty()) {
                                                const kotor::Image& image = shown.textures[index].image;
                                                const int px = std::clamp(static_cast<int>((x - std::floor(x)) * static_cast<float>(image.width)), 0, image.width - 1);
                                                const int py = std::clamp(static_cast<int>((y - std::floor(y)) * static_cast<float>(image.height)), 0, image.height - 1);
                                                const std::size_t at = static_cast<std::size_t>(py * image.width + px) * 4u;
                                                out = concat(int(image.rgba[at]), ",", int(image.rgba[at + 1]), ",", int(image.rgba[at + 2]), ",", int(image.rgba[at + 3]));
                                            }
                                            return out;
                                        };
                                        const float du = a.uv.x * w + b.uv.x * hits[i].u + c.uv.x * hits[i].v;
                                        const float dv = a.uv.y * w + b.uv.y * hits[i].u + c.uv.y * hits[i].v;
                                        logInfo(concat("capture hit material: diffuse rgba ", rgbaAt(batch.texture, du, dv),
                                                       " lightmap rgba ", rgbaAt(batch.lightmap, lu, lv),
                                                       " selfillum ", a.selfIllum.x, ",", a.selfIllum.y, ",", a.selfIllum.z,
                                                       " env ", batch.envmap < shown.textures.size() ? shown.textures[batch.envmap].name : std::string{"none"},
                                                       " envMask ", batch.envMask ? 1 : 0, " bump rgba ", rgbaAt(batch.bumpmap, du, dv), " normal ", a.normal.x, ",", a.normal.y, ",", a.normal.z));
                                    }
                                    logInfo(concat("capture hit: ", hits[i].distance, " ", shown.textures[batch.texture].name,
                                                   " lightmap ", batch.lightmap < shown.textures.size() ? shown.textures[batch.lightmap].name : std::string{},
                                                   " room ", batch.room, " baked ", batch.bakedLight ? 1 : 0, " ambient ", batch.baked.ambient.x,
                                                   " unlit ", batch.unlit ? 1 : 0, " blend ", static_cast<int>(batch.blend)));
                                }
                            }
                            for (const kotor::TextureBatch& batch : shown.batches) {
                                if (batch.blend != kotor::BlendMode::Opaque || batch.alphaRef >= 0.0f || batch.envMask) {
                                    if (kotor::length(batch.center - target) < 25.0f) {
                                        logInfo(concat("capture batch: ", shown.textures[batch.texture].name, " blend ",
                                                       static_cast<int>(batch.blend), " ref ", batch.alphaRef, " env ",
                                                       batch.envMask ? shown.textures[batch.envmap].name : std::string{},
                                                       " room ", batch.room, " hint ", batch.transparencyHint,
                                                       " tris ", batch.indexCount / 3u));
                                    }
                                }
                            }
                            for (const kotor::EntityMesh& mesh : shown.entityMeshes) {
                                const bool standIn = mesh.entity < shown.entities.size() && mesh.visible
                                    && kotor::length(shown.entities[mesh.entity].position) < 0.01f;
                                if (mesh.entity >= shown.entities.size()
                                    || (!standIn && kotor::length(shown.entities[mesh.entity].position - target) > 9.0f)) {
                                    continue;
                                }
                                std::string textures;
                                for (const kotor::TextureBatch& batch : mesh.batches) {
                                    textures += ' ' + shown.textures[batch.texture].name;
                                }
                                const kotor::Vec3 litAt = shown.entities[mesh.entity].position + shown.entities[mesh.entity].lightOffset;
                                const kotor::SampledLight lit = kotor::sampleSceneLight(shown, litAt);
                                logInfo(concat("capture light: ambient ", lit.ambient.x, ",", lit.ambient.y, ",", lit.ambient.z,
                                               " lights ", lit.lights[0].colour.x, " ", lit.lights[1].colour.x, " ", lit.lights[2].colour.x));
                                for (const kotor::SampledLight::Light& one : lit.lights) {
                                    logInfo(concat("capture light slot: at ", one.position.x, ",", one.position.y, ",", one.position.z,
                                                   " colour ", one.colour.x, ",", one.colour.y, ",", one.colour.z, " quadratic ", one.quadratic));
                                }
                                logInfo(concat("capture view: ", shown.entities[mesh.entity].tag, " at ", shown.entities[mesh.entity].position.x, ",", shown.entities[mesh.entity].position.y, ",", shown.entities[mesh.entity].position.z, " clip '", mesh.animation, "' t ", mesh.animationTime, " visible ", mesh.visible ? 1 : 0, " center ", mesh.center.x, ",", mesh.center.y, ",", mesh.center.z, " ",
                                               mesh.model ? mesh.model->name() : std::string{}, ":", textures));
                            }
                        }
                    }
                }
                kotor::Scene& worldScene = game->scene();
                state.backend->setCamera(frameCamera);
                kotor::updateVisibleRooms(worldScene, frameCamera.eye);
                if (options.captureCamera.rfind("novis:", 0) == 0) {
                    worldScene.visibleRooms.clear(); // Inspecting what the VIS table hides.
                }
                kotor::stepParticles(worldScene, std::min(static_cast<float>(deltaMs / 1000.0), 0.08f), frameCamera.eye);
                kotor::buildParticleMesh(worldScene, frameCamera.eye, frameCamera.forward, frameCamera.up);
                // Remaster only (a scene light file's "particles"): sparks drawn as motion streaks.
                kotor::stretchSparks(worldScene, frameCamera.eye);
                // Remaster only: retail's bugs become a swarm of slow, blinking fireflies around their emitters
                // (firefly_density), and the file's moths flit around its lit lamps.
                if (!state.backend->remasterStatus().empty()) {
                    kotor::shapeRetailFireflies(worldScene, frameCamera.eye, frameCamera.forward, frameCamera.up,
                                                frameCamera.fovYDegrees);
                    // Once a run, the first frame with any: how many fireflies and moths are drawn.
                    static bool insectsLogged = false;
                    if (!insectsLogged) {
                        std::size_t fireflies = 0;
                        std::size_t moths = 0;
                        for (const kotor::TextureBatch& batch : worldScene.particleMesh.batches) {
                            fireflies += batch.vfxKind == kotor::kVfxRetailFirefly ? batch.indexCount / 6u : 0u;
                            moths += batch.vfxKind == 7u ? batch.indexCount / 6u : 0u;
                        }
                        if (fireflies + moths > 0u) {
                            insectsLogged = true;
                            logInfo(concat("remaster insects: ", fireflies, " fireflies lit, ", moths,
                                           " moths/embers drawn"));
                        }
                    }
                }
                // Remaster only (a scene light file lamp's "flicker"): this moment's flame level for the haze and binder.
                kotor::updateLampFlicker(worldScene);
                // Remaster only (a scene light file's "particles" "ambient"): motes, blowing sand, embers, fireflies.
                kotor::appendAmbientParticles(worldScene, frameCamera.eye, frameCamera.forward, frameCamera.up);
                // Grass wind, once a drawn frame (retail 004a6d30 -> 004a68b0); the blades move in place.
                const auto grassMoved = kotor::stepGrassWind(worldScene, static_cast<float>(deltaMs / 1000.0), frameCamera.eye);
                if (grassMoved.second > grassMoved.first) {
                    state.backend->refreshSceneVertices(worldScene, grassMoved.first, grassMoved.second - grassMoved.first);
                }
            }
            if (game->animationRevision() != lastAnimationRevision) {
                lastAnimationRevision = game->animationRevision();
                gpuProfiler().cpuMark("scene-misc");
                state.backend->refreshEntityMeshes(game->scene());
                gpuProfiler().cpuMark("refresh-meshes");
            }
        }

        if (state.imguiReady) {
            state.backend->newFrame();
            ImGui_ImplSDL3_NewFrame();
            if (frontEndGate) {
                // The gate's pointer, not the real cursor the backend reads while focused.
                float gateX = 0.0f;
                float gateY = 0.0f;
                if (frontEndGate->pointer(gateX, gateY)) {
                    ImGui::GetIO().AddMousePosEvent(gateX, gateY);
                }
            }
            ImGui::NewFrame();
            if (visuals.menuStaged && game && state.guiSystem && !state.guiSystem->active()) {
                // The front end closed (resume, a script): the world takes the backend back
                // from the main menu's model scene.
                std::string stageError;
                state.backend->setPreviewViews({});
                state.backend->setPreviewScene(nullptr, stageError);
                visuals.menuStaged = false;
                visuals.uploadedRevision = UINT32_MAX;
                state.backend->setScene(&game->scene());
                state.backend->setCamera(game->camera());
            }
            if (gameScreens && game && !game->moviePlaying()) {
                gameScreens->update();
                if (gameScreens->takeOptionsRequest()) {
                    SDL_Event escape{};
                    escape.type = SDL_EVENT_KEY_DOWN;
                    escape.key.key = SDLK_ESCAPE;
                    escape.key.down = true;
                    SDL_PushEvent(&escape); // the pause menu, as the key opens it
                }
            }
            // In-game 3D frames: the party selection's LBL_3D and the character sheet's LBL_3DCHAR
            // show the member's body through the backend's preview pass, over the world.
            if (gameScreens && game && !chargenStage && state.backend->supportsPreview()) {
                const std::string openScreen = gameScreens->open() ? gameScreens->screen() : std::string{};
                int appearance = -1;
                kotor::BodyVariant body;
                // The level-up hub's MODEL_LBL is the same charrec scene (006e8ef0 -> 006100f0).
                if (openScreen == "character" || openScreen == "maincg_leveluppnl") {
                    appearance = static_cast<int>(game->playerAppearance());
                    body = game->wornBodyVariant();
                }
                const bool galaxyShown = openScreen == "galaxymap";
                if (appearance >= 0 || galaxyShown) {
                    if (!chargenPreview) {
                        chargenPreview = std::make_unique<ChargenPreview>(game->install(), game->rules());
                        if (!chargenPreview->ready()) {
                            logWarn(concat("in-game 3D frames unavailable: ", chargenPreview->error()));
                        }
                    }
                    if (chargenPreview && chargenPreview->ready()) {
                        visuals.preview = chargenPreview.get();
                        if (galaxyShown) {
                            chargenPreview->showGalaxy(gameScreens->previewPlanetModel());
                        } else {
                            chargenPreview->showSheet(appearance, body, game->character().alignment);
                        }
                        visuals.syncPreviewScene();
                        if (chargenPreview->advance(static_cast<float>(deltaMs / 1000.0))) {
                            state.backend->refreshPreviewMeshes();
                        }
                        gamePreviewShown = true;
                    }
                } else if (gamePreviewShown) {
                    std::string stageError;
                    state.backend->setPreviewViews({});
                    state.backend->setPreviewScene(nullptr, stageError);
                    visuals.preview = nullptr;
                    visuals.uploadedRevision = UINT32_MAX;
                    gamePreviewShown = false;
                }
            }
            const bool movieMode = game && game->moviePlaying();
            const bool guiMode = state.guiSystem && state.guiSystem->active();
            // Retail 0062ef90 adds the status summary as one more panel over the in-game HUD (0040bc70):
            // the minimap, menu bar, portraits and action bar stay drawn under it (paired walk 0132/0134).
            const bool summaryOverHud = guiMode && game && game->statusSummaryOpen()
                && state.guiSystem->screenName() == "statussummary_fit";
            const bool minigameMode = game && game->pazaakActive();
            if (chargenActive && chargen && game) {
                drawChargenUi(*chargen, *game, chargenActive);
            } else if (!shippedChargen) {
                if (!movieMode && !guiMode && !minigameMode && !(game && game->miniGameActive())
                    && (options.debugUi || !hud)) {
                    drawDebugUi(state, frames, smoothedFrameMs, elapsedSeconds, exitReason);
                }
                if (game) {
                    if (!movieMode && (!guiMode || summaryOverHud) && !minigameMode) {
                        drawGameUi(*game, smoothedFrameMs > 0.0 ? static_cast<float>(1000.0 / smoothedFrameMs) : 0.0f,
                                   game->interactionPrompt(), options.debugUi || !hud);
                        if (hud && hudGui && gGuiPainter != nullptr && !game->miniGameActive()
                            && !game->dialogue().active && options.captureCamera.empty() && !hudHidden) {
                            // The shipped HUD over the world: no backdrop, the world is behind it.
                            const ImGuiIO& hudIo = ImGui::GetIO();
                            // ENGINE CHOICE: the HUD is not scaled to fit like a menu. The 800x600
                            // file is drawn at a scale of window height / 720 (at least 1), and each
                            // control keeps its distance from the window edge it is nearest to (party
                            // and portraits at the bottom left, action bar at the bottom right,
                            // minimap at the top left and menu bar at the top right).
                            float designW = 0.0f;
                            float designH = 0.0f;
                            const std::string wantedLayout = Hud::layoutFor(hudIo.DisplaySize.x, hudIo.DisplaySize.y, designW, designH);
                            traceHudLayout = wantedLayout;
                            if (hudGui->screenName() != wantedLayout) {
                                hudGui->open(wantedLayout);
                            }
                            if (tooltipGui) {
                                // 006277c0: the tooltip file follows the window size.
                                const std::string wantedTip = Hud::tooltipFile(static_cast<int>(hudIo.DisplaySize.x),
                                                                               static_cast<int>(hudIo.DisplaySize.y));
                                if (!wantedTip.empty() && tooltipGui->screenName() != wantedTip) {
                                    tooltipGui->open(wantedTip);
                                }
                            }
                            hud->setView(hudIo.DisplaySize.x, hudIo.DisplaySize.y,
                                         Hud::layoutScale(hudIo.DisplaySize.x, hudIo.DisplaySize.y), true);
                            hud->update(ImGui::GetTime(), userPause);
                            GuiPaintOptions hudOptions;
                            hudOptions.opaqueBackdrop = false;
                            hudOptions.timeSeconds = ImGui::GetTime();
                            const float hudScale = Hud::layoutScale(hudIo.DisplaySize.x, hudIo.DisplaySize.y);
                            GuiView hudLayout;
                            hudLayout.scale = hudScale;
                            hudLayout.baseWidth = designW;
                            hudLayout.baseHeight = designH;
                            hudLayout.windowWidth = hudIo.DisplaySize.x;
                            hudLayout.windowHeight = hudIo.DisplaySize.y;
                            hudLayout.anchored = true;
                            hudOptions.view = hudLayout;
                            hudPickView = hudLayout;
                            // The pointer drives the HUD while it is free (look not captured).
                            if (!mouseRelative && !lookHeld && !summaryOverHud) {
                                // A press that lands on no HUD button is a click on the world (00620350).
                                if (worldKeys() && hudPickAt && ImGui::IsMousePosValid()
                                    && ImGui::IsMouseClicked(ImGuiMouseButton_Left)
                                    && hudPickAt(hudIo.MousePos.x, hudIo.MousePos.y).empty()
                                    && hudIo.DisplaySize.x > 0.0f && hudIo.DisplaySize.y > 0.0f) {
                                    game->clickWorld(hudIo.MousePos.x / hudIo.DisplaySize.x * 2.0f - 1.0f,
                                                     1.0f - hudIo.MousePos.y / hudIo.DisplaySize.y * 2.0f,
                                                     hudIo.DisplaySize.x / hudIo.DisplaySize.y);
                                }
                                pumpGuiPointer(*hudGui);
                                const std::string hudAction = hudGui->lastAction();
                                if (!hudAction.empty()) {
                                    hudGui->clearActions();
                                    switch (hud->activate(hudAction)) {
                                    case Hud::Request::Pause: {
                                        SDL_Event escape{};
                                        escape.type = SDL_EVENT_KEY_DOWN;
                                        escape.key.key = SDLK_ESCAPE;
                                        escape.key.down = true;
                                        SDL_PushEvent(&escape); // the pause menu, as the key opens it
                                        break;
                                    }
                                    case Hud::Request::TogglePause: userPause = !userPause; pauseReason = 4; break;
                                    case Hud::Request::Map: game->toggleUiPanel(UiPanel::Map); break;
                                    case Hud::Request::None: break;
                                    }
                                }
                            }
                            // The portraits are drawn after the screen: the frame (LBL_BACKn) is
                            // listed after the portrait control and would cover it.
                            struct HudPortrait {
                                std::uint64_t texture;
                                ImVec2 low;
                                ImVec2 high;
                            };
                            std::vector<HudPortrait> hudPortraits;
                            std::vector<HudPortrait> hudBadges; // drawn over the portraits
                            // The minimap: LBL_MAPVIEW is the window, LBL_MAP (512x512 in the
                            // file) the area's lbl_map<area> texture behind it: one texel per design
                            // pixel, centred on the leader and clipped to the window, as 0068ab10 does
                            // it (z = 1 / MapZoom, and MapZoom is 1 in all 117 shipped AREs).
                            // Retail tiles the 512x256 art and draws the fog of war.
                            // LBL_MAPVIEW comes after LBL_MAP in the shipped file, so its window is
                            // taken from where the painter will put it, not from the paint order.
                            std::array<float, 4> mapWindow = {0.0f, 0.0f, 0.0f, 0.0f};
                            if (const kotor::GuiControl* mapView = hudGui->control("LBL_MAPVIEW")) {
                                const GuiPixelRect box = guiControlPixels(hudLayout, *mapView);
                                mapWindow = {box.x0, box.y0, box.x1, box.y1};
                            }
                            hudOptions.controlHook = [&](const kotor::GuiControl& control, float x0, float y0,
                                                         float x1, float y1) {
                                if (control.tag == "LBL_ARROW") {
                                    // The leader's mark turns with the way the leader faces: the
                                    // arrow art points up, turned to the facing in map space.
                                    const GuiTexture* art = gGuiPainter->texture(control.border.fill);
                                    float u0 = 0.0f;
                                    float v0 = 0.0f;
                                    float u1 = 0.0f;
                                    float v1 = 0.0f;
                                    const kotor::Vec3 at = game->position();
                                    // Retail 00578ed0 turns the arrow by the camera's forward (the object
                                    // whose +0x28 also projects to the screen, 00688e10), not the leader's.
                                    // A walk's recorded camera (the `camera` step) is the one the arrow follows.
                                    kotor::Vec3 forward = game->camera().forward;
                                    if (inputScript.active() && inputScript.camera().on) {
                                        forward = kotor::Vec3{inputScript.camera().forward[0], inputScript.camera().forward[1],
                                                              inputScript.camera().forward[2]};
                                    }
                                    const float yaw = std::atan2(forward.y, forward.x);
                                    if (art != nullptr
                                        && game->scene().minimap.project(at.x, at.y, u0, v0)
                                        && game->scene().minimap.project(at.x + std::cos(yaw), at.y + std::sin(yaw), u1, v1)) {
                                        const float turn = std::atan2(v1 - v0, u1 - u0) + 1.5707963f; // texel space
                                        // The HUD constructor overrides the file: 32x32 at (44,44) in the
                                        // 120x120 LBL_MAPVIEW, its centre.
                                        const float cx = mapWindow[2] > mapWindow[0] ? 0.5f * (mapWindow[0] + mapWindow[2]) : 0.5f * (x0 + x1);
                                        const float cy = mapWindow[3] > mapWindow[1] ? 0.5f * (mapWindow[1] + mapWindow[3]) : 0.5f * (y0 + y1);
                                        const float hx = 0.5f * (x1 - x0);
                                        const float hy = 0.5f * (y1 - y0);
                                        const float c = std::cos(turn);
                                        const float sn = std::sin(turn);
                                        const auto corner = [&](float lx, float ly) {
                                            return ImVec2(cx + lx * c - ly * sn, cy + lx * sn + ly * c);
                                        };
                                        ImGui::GetBackgroundDrawList()->AddImageQuad(
                                            static_cast<ImTextureID>(art->id), corner(-hx, -hy), corner(hx, -hy),
                                            corner(hx, hy), corner(-hx, hy), ImVec2(0, 0), ImVec2(1, 0), ImVec2(1, 1),
                                            ImVec2(0, 1), IM_COL32_WHITE);
                                        return true;
                                    }
                                    return false;
                                }
                                if (control.tag == "LBL_MAP") {
                                    float u = 0.0f;
                                    float v = 0.0f;
                                    const kotor::Vec3 at = game->position();
                                    const GuiTexture* art = gGuiPainter->texture("lbl_map" + game->scene().area);
                                    if (art != nullptr && mapWindow[2] > mapWindow[0]
                                        && game->scene().minimap.project(at.x, at.y, u, v)) {
                                        ImDrawList* draw = ImGui::GetBackgroundDrawList();
                                        const float texel = hudScale;
                                        const float cx = 0.5f * (mapWindow[0] + mapWindow[2]);
                                        const float cy = 0.5f * (mapWindow[1] + mapWindow[3]);
                                        // (u, v) are texels of the map art (design pixels): the leader's texel sits
                                        // at the window's centre.
                                        const float left = cx - u * texel;
                                        const float top = cy - v * texel;
                                        draw->PushClipRect(ImVec2(mapWindow[0], mapWindow[1]),
                                                           ImVec2(mapWindow[2], mapWindow[3]), true);
                                        // ENGINE CHOICE: black under the art, so the window past the
                                        // texture's edge is not the world seen through; the shipped
                                        // lbl_map textures are black where nothing is drawn.
                                        draw->AddRectFilled(ImVec2(mapWindow[0], mapWindow[1]),
                                                            ImVec2(mapWindow[2], mapWindow[3]), IM_COL32(0, 0, 0, 255));
                                        // Retail 00687e40 clears the control's clamp bits (+0x5e8c): the art repeats past its edge.
                                        const float artW = static_cast<float>(art->width) * texel;
                                        const float artH = static_cast<float>(art->height) * texel;
                                        for (int tileY = -1; tileY <= 1; ++tileY) {
                                            for (int tileX = -1; tileX <= 1; ++tileX) {
                                                const ImVec2 low(left + static_cast<float>(tileX) * artW, top + static_cast<float>(tileY) * artH);
                                                draw->AddImage(static_cast<ImTextureID>(art->id), low, ImVec2(low.x + artW, low.y + artH));
                                            }
                                        }
                                        drawMapFog(*game, draw, left, top, texel);
                                        draw->PopClipRect();
                                    }
                                    return true; // the 512x512 control itself is never stretched
                                }
                                if (control.tag.rfind("LBL_LEVELUP", 0) == 0) {
                                    // The level-up mark goes over the portrait it belongs to.
                                    if (const GuiTexture* art = gGuiPainter->texture(control.border.fill)) {
                                        hudBadges.push_back({art->id, ImVec2(x0, y0), ImVec2(x1, y1)});
                                    }
                                    return true;
                                }
                                const std::string portrait = hud->portraitFor(control.tag);
                                if (portrait.empty()) {
                                    return false;
                                }
                                const std::uint64_t texture = visuals.portraitTexture(portrait);
                                if (texture != 0) {
                                    hudPortraits.push_back({texture, ImVec2(x0, y0), ImVec2(x1, y1)});
                                }
                                return true;
                            };
                            // The target reticle (0068a310's code-built control +0x5a2c, turned by +0x5aa4).
                            // NOT TRACED: its draw order against mipc2*.gui; it goes under the HUD here.
                            // ENGINE CHOICE: its retail pixel sizes are scaled with the HUD (1:1 at 1024x768).
                            if (const Hud::Reticle& reticle = hud->reticle(); reticle.visible) {
                                if (const GuiTexture* art = gGuiPainter->texture(reticle.art)) {
                                    ImDrawList* draw = ImGui::GetBackgroundDrawList();
                                    const float half = 0.5f * reticle.size * hudScale;
                                    const float cx = (reticle.x + 0.5f * reticle.size) * hudScale;
                                    const float cy = (reticle.y + 0.5f * reticle.size) * hudScale;
                                    const float turn = reticle.angleDegrees * 3.14159265f / 180.0f;
                                    const float c = std::cos(turn);
                                    const float s = std::sin(turn);
                                    const auto corner = [&](float ux, float uy) {
                                        return ImVec2(cx + ux * c - uy * s, cy + ux * s + uy * c);
                                    };
                                    gGuiPainter->beginArt(draw, *art);
                                    draw->AddImageQuad(static_cast<ImTextureID>(art->id), corner(-half, -half), corner(half, -half),
                                                       corner(half, half), corner(-half, half));
                                    gGuiPainter->endArt(draw, *art);
                                }
                            }
                            gGuiPainter->paint(*hudGui, ImGui::GetBackgroundDrawList(), hudIo.DisplaySize.x,
                                               hudIo.DisplaySize.y, hudOptions);
                            hudStats = gGuiPainter->stats();
                            hudViewUsed = gGuiPainter->view();
                            paintFloatingText(*game, ImGui::GetBackgroundDrawList(), hudIo.DisplaySize.x, hudIo.DisplaySize.y, hudScale);
                            for (const HudPortrait& portrait : hudPortraits) {
                                ImGui::GetBackgroundDrawList()->AddImage(static_cast<ImTextureID>(portrait.texture),
                                                                         portrait.low, portrait.high);
                            }
                            for (const HudPortrait& badge : hudBadges) {
                                ImGui::GetBackgroundDrawList()->AddImage(static_cast<ImTextureID>(badge.texture),
                                                                         badge.low, badge.high);
                            }
                            // The pause panel (CGuiInGame::SetPaused 0062def0 adds pause.gui for reasons 1, 4, 5,
                            // 7-11). CSWGuiInGamePause::SetPauseReason (006c00c0) picks the line: 1 48212 enemy
                            // sighted, 5 42432 end of round, 7 42482 menu used, 8 42481 target changed, 9 42397
                            // party member down, 10 48423 action queued, 11 49118 mine sighted, else 1508 PAUSED;
                            // LBL_PRESS (48384) shows except for 1 and 11. CGuiInGame::SetupPauseGuiExtent
                            // (0062b100 -> 00688db0) puts the panel 3 px from the right edge, 3 px under the
                            // menu bar (or 3 px from the top with the quick menu hidden).
                            if (userPause && pauseGui && pauseGui->screen() != nullptr) {
                                std::uint32_t reasonStrref = 1508;
                                switch (pauseReason) {
                                case 1: reasonStrref = 48212; break;
                                case 5: reasonStrref = 42432; break;
                                case 7: reasonStrref = 42482; break;
                                case 8: reasonStrref = 42481; break;
                                case 9: reasonStrref = 42397; break;
                                case 10: reasonStrref = 48423; break;
                                case 11: reasonStrref = 49118; break;
                                default: break;
                                }
                                pauseGui->setText("LBL_PAUSEREASON",
                                                  game->substituteTokens(game->localization().tlk().text(reasonStrref)));
                                const bool pressShown = pauseReason != 1 && pauseReason != 11;
                                pauseGui->setVisible("LBL_PRESS", pressShown);
                                // 006c00c0 sizes the panel to its text: the reason label as tall as its
                                // wrapped text, LBL_PRESS 2 below it as tall as its own, the panel 5 below
                                // the last one, BTN_UNPAUSE over the panel (the file's 2 px inset kept).
                                if (kotor::GuiScreen* pausePanel = pauseGui->editableScreen();
                                    pausePanel != nullptr && gGuiPainter != nullptr) {
                                    const GuiFont* pauseFont = gGuiPainter->font("fnt_d16x16");
                                    kotor::GuiControl* reasonLabel = nullptr;
                                    kotor::GuiControl* pressLabel = nullptr;
                                    kotor::GuiControl* unpause = nullptr;
                                    for (kotor::GuiControl& control : pausePanel->controls) {
                                        reasonLabel = control.tag == "LBL_PAUSEREASON" ? &control : reasonLabel;
                                        pressLabel = control.tag == "LBL_PRESS" ? &control : pressLabel;
                                        unpause = control.tag == "BTN_UNPAUSE" ? &control : unpause;
                                    }
                                    const auto textHeight = [&](const std::string& text, int width) {
                                        // Greedy word wrap at the label's width; each \n starts a line.
                                        int lines = 0;
                                        std::size_t start = 0;
                                        while (start <= text.size()) {
                                            const std::size_t end = std::min(text.find('\n', start), text.size());
                                            std::string line;
                                            int count = 1;
                                            std::size_t word = start;
                                            while (word < end) {
                                                std::size_t next = text.find(' ', word);
                                                next = next == std::string::npos || next > end ? end : next;
                                                const std::string piece = text.substr(word, next - word);
                                                const std::string tried = line.empty() ? piece : line + " " + piece;
                                                if (!line.empty() && pauseFont->textWidth(tried) > static_cast<float>(width)) {
                                                    ++count;
                                                    line = piece;
                                                } else {
                                                    line = tried;
                                                }
                                                word = next + 1;
                                            }
                                            lines += count;
                                            start = end + 1;
                                        }
                                        return static_cast<int>(std::ceil(static_cast<float>(lines) * pauseFont->height));
                                    };
                                    if (pauseFont != nullptr && reasonLabel != nullptr && pressLabel != nullptr) {
                                        reasonLabel->extent.height = textHeight(pauseGui->state("LBL_PAUSEREASON").text,
                                                                                reasonLabel->extent.width);
                                        int bottom = reasonLabel->extent.top + reasonLabel->extent.height;
                                        if (pressShown) {
                                            pressLabel->extent.top = bottom + 2;
                                            pressLabel->extent.height = textHeight(
                                                game->localization().tlk().text(48384), pressLabel->extent.width);
                                            bottom = pressLabel->extent.top + pressLabel->extent.height;
                                        }
                                        pausePanel->extent.height = bottom + 5;
                                        if (unpause != nullptr) {
                                            unpause->extent.height = pausePanel->extent.height - 2 * unpause->extent.top;
                                        }
                                    }
                                }
                                GuiView pauseView = gGuiPainter->layout(*pauseGui->screen(), hudIo.DisplaySize.x,
                                                                        hudIo.DisplaySize.y);
                                const float panelW = static_cast<float>(pauseGui->screen()->extent.width);
                                float top = 3.0f * hudScale;
                                if ((game->feedbackOptions() & 0x200u) == 0u) {
                                    if (const kotor::GuiControl* menuBar = hudGui->control("LBL_MENUBG")) {
                                        top = guiControlPixels(hudLayout, *menuBar).y1 + 2.0f * hudScale;
                                    }
                                }
                                pauseView.scale = hudScale;
                                pauseView.offsetX = hudIo.DisplaySize.x - (panelW + 3.0f) * hudScale - pauseView.panelLeft * hudScale;
                                pauseView.offsetY = top - pauseView.panelTop * hudScale;
                                if (!mouseRelative && !lookHeld) {
                                    pumpGuiInput(*pauseGui, pauseView);
                                }
                                GuiPaintOptions pauseOptions;
                                pauseOptions.view = pauseView;
                                pauseOptions.opaqueBackdrop = false;
                                pauseOptions.timeSeconds = ImGui::GetTime();
                                gGuiPainter->paint(*pauseGui, ImGui::GetBackgroundDrawList(), hudIo.DisplaySize.x,
                                                   hudIo.DisplaySize.y, pauseOptions);
                                if (pauseGui->lastAction() == "BTN_UNPAUSE") { // 006c0350 OnUnpause
                                    userPause = false;
                                }
                                pauseGui->clearActions();
                            }
                            // The pointer's box goes over every HUD panel, the pause panel included.
                            // NOT TRACED: retail's draw order for 00624af0 against pause.gui; a tooltip under
                            // a panel's text is unreadable, so it is drawn last.
                            if (!mouseRelative && !lookHeld) {
                                hudTooltipShown = hud->tooltip();
                                paintTooltip(tooltipGui.get(), hudTooltipShown, ImGui::GetBackgroundDrawList(), hudIo.DisplaySize.x, hudIo.DisplaySize.y, hudScale);
                            }
                            // What E would act on. Retail's HUD has no such line (the in-game panel 00686ba0 and
                            // its controls carry no prompt text), so it is drawn for the developer view only.
                            const std::string interact = options.debugUi ? game->interactionPrompt() : std::string{};
                            if (!interact.empty()) {
                                if (const GuiFont* promptFont = gGuiPainter->font("fnt_d16x16")) {
                                    gGuiPainter->drawText(ImGui::GetBackgroundDrawList(), *promptFont, interact,
                                                          hudIo.DisplaySize.x * 0.5f - 200.0f * hudScale,
                                                          hudIo.DisplaySize.y - 190.0f * hudScale,
                                                          hudIo.DisplaySize.x * 0.5f + 200.0f * hudScale,
                                                          hudIo.DisplaySize.y - 160.0f * hudScale, 18,
                                                          IM_COL32(255, 220, 90, 255), hudScale, true);
                                }
                            }
                        }
                        // BarkString's box, over the HUD and over the 3D minigames (the turret's
                        // "Incoming fighters!"). NOT TRACED: its draw order against the dialog screen.
                        if (hud && barkGui && gGuiPainter != nullptr && options.captureCamera.empty() && !hudHidden) {
                            const ImGuiIO& barkIo = ImGui::GetIO();
                            hud->updateBark(ImGui::GetTime());
                            if (hud->bark().visible) {
                                paintBark(barkGui.get(), hud->bark().text, ImGui::GetBackgroundDrawList(), barkIo.DisplaySize.x,
                                          barkIo.DisplaySize.y, Hud::layoutScale(barkIo.DisplaySize.x, barkIo.DisplaySize.y));
                            }
                        }
                        if (dialogueScreen && dialogueGui && gGuiPainter != nullptr && game->dialogue().active
                            && !options.debugUi && options.captureCamera.empty()) {
                            // The conversation: the shipped dialog.gui between two letterbox bars.
                            dialogueScreen->update();
                            // A Computer conversation is the terminal screen, drawn whole over the world;
                            // any other is dialog.gui between two letterbox bars.
                            GuiSystem& panelGui = dialogueScreen->activeGui();
                            const bool terminal = dialogueScreen->computerShown();
                            const ImGuiIO& dialogueIo = ImGui::GetIO();
                            // The live feed (computercamera.gui) takes the window's size (006a95f0).
                            const bool liveFeed = dialogueScreen->cameraFeedShown();
                            if (liveFeed) {
                                dialogueScreen->fitFeed(static_cast<int>(dialogueIo.DisplaySize.x),
                                                        static_cast<int>(dialogueIo.DisplaySize.y));
                            }
                            GuiView dialogueView = gGuiPainter->layout(*panelGui.screen(),
                                                                       dialogueIo.DisplaySize.x,
                                                                       dialogueIo.DisplaySize.y);
                            // RETAIL-PROVEN (006a8b40, 006a78c0): the world shows in a band
                            // trunc(W*3/7) high, centred; the reply panel sits under it at x 48
                            // (00409ee0). Paired frame dlg_static: band 165..603 at 1024x768.
                            const float band = std::trunc(dialogueIo.DisplaySize.x * 3.0f / 7.0f);
                            const float barTop = std::floor((dialogueIo.DisplaySize.y - band) * 0.5f);
                            const float barBottom = std::floor((dialogueIo.DisplaySize.y + band) * 0.5f);
                            if (!terminal && dialogueView.scale == 1.0f) {
                                dialogueScreen->fitWidth(static_cast<int>(dialogueIo.DisplaySize.x));
                                dialogueView.offsetX = 48.0f - dialogueView.panelLeft;
                                dialogueView.offsetY = barBottom - dialogueView.panelTop;
                            }
                            if (!dialogueEnterConsumed) {
                                pumpGuiInput(panelGui, dialogueView);
                            }
                            dialogueEnterConsumed = false;
                            ImDrawList* dialogueDraw = ImGui::GetBackgroundDrawList();
                            const ImU32 black = IM_COL32(0, 0, 0, 255);
                            if (!terminal && dialogueView.scale == 1.0f) {
                                dialogueDraw->AddRectFilled(ImVec2(0.0f, 0.0f),
                                                            ImVec2(dialogueIo.DisplaySize.x, barTop), black);
                                dialogueDraw->AddRectFilled(ImVec2(0.0f, barBottom), dialogueIo.DisplaySize, black);
                            } else if (!terminal) {
                                dialogueDraw->AddRectFilled(ImVec2(0.0f, 0.0f),
                                                            ImVec2(dialogueIo.DisplaySize.x,
                                                                   dialogueView.offsetY
                                                                       + DialogueScreen::kBarHeight * dialogueView.scale),
                                                            black);
                                dialogueDraw->AddRectFilled(ImVec2(0.0f, dialogueView.offsetY
                                                                             + (dialogueView.baseHeight
                                                                                - DialogueScreen::kBarHeight)
                                                                                 * dialogueView.scale),
                                                            dialogueIo.DisplaySize, black);
                            }
                            GuiPaintOptions dialogueOptions;
                            if (!terminal) {
                                dialogueOptions.view = dialogueView;
                            } else if (!liveFeed) {
                                // 006a6e20: "<W>x<H>comp" plus the conversation's computer type
                                // (006a8400 via 00628670). Only type 0 is read here: the DLG's
                                // ComputerType field is not loaded, so an ancient terminal gets comp0.
                                dialogueOptions.backdropKind = "comp0";
                            }
                            dialogueOptions.opaqueBackdrop = false;
                            // The live feed is the world through the placeable's camera: no surround.
                            dialogueOptions.windowBackdrop = !liveFeed;
                            dialogueOptions.timeSeconds = ImGui::GetTime();
                            gGuiPainter->paint(panelGui, dialogueDraw, dialogueIo.DisplaySize.x,
                                               dialogueIo.DisplaySize.y, dialogueOptions);
                            if (!terminal && dialogueView.scale == 1.0f) {
                                dialogueScreen->paintTop(dialogueDraw, dialogueIo.DisplaySize.x, barTop);
                            }
                            // A click is the same skip as Enter: CSWGuiDialog::HandleInputEvent 006a7230 calls
                            // SkipPastDialog for the Enter keys (0x27, 0x2d) and for input 0x1f9 alike while the line
                            // plays; retail ccSc_timeline.json shows the feed gone 134 ms after the click mark.
                            if (liveFeed && ImGui::IsMouseClicked(ImGuiMouseButton_Left)) {
                                dialogueScreen->cancelFeed();
                            }
                            if (!panelGui.lastAction().empty()) {
                                const std::string dialogueAction = panelGui.lastAction();
                                panelGui.clearActions();
                                dialogueScreen->action(dialogueAction);
                            }
                        }
                        // The rig panel is a debugging view, not part of a conversation.
                        if (options.facialDemo >= 0 || (options.debugUi && game->lipSyncActive())) {
                            drawFacialRigOverlay(game->facialRig());
                        }
                    }
                }
            }
            if (game) {
                if (game->moviePlaying() && game->movieFrame() != nullptr) {
                    if (game->movieFrameIndex() != uploadedMovieFrame
                        || game->movieName() != uploadedMovieName) {
                        std::string movieError;
                        const kotor::BinkVideoFrame* frame = game->movieFrame();
                        if (state.backend->uploadMovieFrame(
                                frame->width, frame->height, frame->rgba.data(),
                                movieTexture, movieError)) {
                            uploadedMovieFrame = game->movieFrameIndex();
                            uploadedMovieName = game->movieName();
                        } else if (!movieUploadWarned) {
                            logWarn(concat("Movie overlay unavailable: ", movieError));
                            movieUploadWarned = true;
                        }
                    }
                    if (movieTexture != 0) {
                        drawMovieOverlay(*game->movieFrame(), movieTexture);
                    }
                }
            }
            if (game && !shippedChargen && !guiMode && !game->moviePlaying()) {
                // A movie owns the screen: the world's fade (m01aa starts from solid black)
                // must not be painted over it.
                // The module's own fade (m01aa starts from black) is not part of chargen,
                // which has no module behind it.
                drawWorldStateOverlay(*game);
            }
            if (game && gGuiPainter != nullptr && game->creditsActive() && !game->moviePlaying()
                && options.captureCamera.empty()) {
                // The credit sequence (credits.2da pages): one page at a time fading in and out
                // over the world, the last scrolling up. The text sits where credits.gui puts
                // its list (140,40, 358x400).
                const ImGuiIO& creditsIo = ImGui::GetIO();
                ImDrawList* creditsDraw = ImGui::GetForegroundDrawList();
                if (!game->creditsTransparent()) {
                    creditsDraw->AddRectFilled(ImVec2(0.0f, 0.0f), creditsIo.DisplaySize, IM_COL32(0, 0, 0, 255));
                }
                const float scale = std::min(creditsIo.DisplaySize.x / 640.0f, creditsIo.DisplaySize.y / 480.0f);
                const float offsetX = 0.5f * (creditsIo.DisplaySize.x - 640.0f * scale);
                const float offsetY = 0.5f * (creditsIo.DisplaySize.y - 480.0f * scale);
                const std::int32_t strref = game->creditsPageStrref();
                const GuiFont* creditsFont = gGuiPainter->font("fnt_d16x16");
                if (strref >= 0 && creditsFont != nullptr) {
                    const std::string page = game->localization().tlk().text(static_cast<std::uint32_t>(strref));
                    const unsigned alpha = static_cast<unsigned>(std::clamp(game->creditsOpacity(), 0.0f, 1.0f) * 255.0f);
                    float top = 40.0f;
                    float bottom = 440.0f;
                    if (game->creditsOnLastPage()) {
                        // The page rises from the bottom edge to past the top.
                        const float rise = game->creditsScrollProgress();
                        const float lines = std::max(1.0f, creditsFont->height * 40.0f);
                        top = 440.0f - rise * (400.0f + lines);
                        bottom = top + lines;
                    }
                    gGuiPainter->drawText(creditsDraw, *creditsFont, page, offsetX + 140.0f * scale,
                                          offsetY + top * scale, offsetX + 498.0f * scale,
                                          offsetY + bottom * scale, game->creditsOnLastPage() ? 9 : 18,
                                          IM_COL32(255, 255, 255, alpha == 0 ? 0 : alpha), scale, true);
                }
            }
            if (chargenStage && chargenGui && !chargenGui->active) {
                // The flow handed the character to the session: leave the stage.
                std::string stageError;
                state.backend->setPreviewViews({});
                state.backend->setPreviewScene(nullptr, stageError);
                visuals.preview = nullptr;
                state.backend->setScene(&game->scene());
                state.backend->setCamera(game->camera());
                chargenStage = false;
            }
            if (newGameFlow && chargenGui && !chargenGui->active) {
                newGameFlow = false;
                if (chargenGui->finished) {
                    // Retail enters end_m01aa straight after the name screen; no movie is
                    // played between chargen and the module (nothing in 0067ace0 or the
                    // chargen handlers queues one).
                    // A new game: the menu's backdrop module is not carried into it.
                    game->startNewGame("end_m01aa");
                } else if (state.guiSystem) {
                    // BTN_BACK on classsel returns to the main menu.
                    state.guiSystem->open("mainmenu");
                }
            }
            if (chargenStage && chargenGui && chargenGui->active && visuals.preview != nullptr) {
                const Chargen& chargenState = chargenGui->chargen;
                if (chargenGui->step == 0) {
                    visuals.preview->showClassSelection(game->rules(), chargenState);
                } else if (chargenGui->step == 1) {
                    visuals.preview->showHead(chargenState.appearanceId(), chargenState.gender());
                } else if (chargenGui->step == kChargenHub) {
                    // MAINCG's MODEL_LBL: the body in charrec_light (006eb420 -> 006100f0), as the sheet.
                    visuals.preview->showSheet(chargenState.appearanceId(), chargenBodyVariant(), chargenState.build().alignment);
                }
                visuals.syncPreviewScene();
                if (visuals.preview->advance(static_cast<float>(deltaMs / 1000.0))) {
                    state.backend->refreshPreviewMeshes();
                }
                visuals.portraitResref = game->rules().portraitResrefFor(
                    chargenState.portrait(), chargenState.build().alignment);
            }
            if (!movieMode && guiMode && game) {
                std::function<bool(const std::string&)> handler;
                if (chargenGui) {
                    bindChargenScreen(*state.guiSystem, *chargenGui, *game);
                    handler = [&](const std::string& action) {
                        return handleChargenGuiAction(action, *chargenGui,
                                                      *state.guiSystem, *game);
                    };
                }
                drawGuiScreenOverlay(*state.guiSystem, *game, state.requestChargen, handler,
                                     &visuals);
                if (chargenGui && state.window != nullptr) {
                    // The name screen is typed into: text input stays on while it is up.
                    const bool typing = chargenNameEditing(*chargenGui);
                    if (typing != SDL_TextInputActive(state.window)) {
                        if (typing) {
                            SDL_StartTextInput(state.window);
                        } else {
                            SDL_StopTextInput(state.window);
                        }
                    }
                }
            }
            if (frontEnd && state.window != nullptr && !(chargenGui && chargenNameEditing(*chargenGui))) {
                const bool typing = frontEnd->nameEditing();
                if (typing != SDL_TextInputActive(state.window)) {
                    if (typing) {
                        SDL_StartTextInput(state.window);
                    } else {
                        SDL_StopTextInput(state.window);
                    }
                }
            }
            if (frontEnd && game && state.guiSystem) {
                FrontEndOutcome outcome = frontEnd->takeOutcome();
                if (outcome.newGame) {
                    state.guiSystem->close();
                    state.requestChargen = true;
                }
                if (outcome.quit) {
                    exitReason = "GUI exit";
                    running = false;
                }
                if (!outcome.playMovie.empty() && game->playMovie(outcome.playMovie)) {
                    userSettings->seenMovies.insert(outcome.playMovie);
                    userSettings->dirty = true;
                }
                if (!outcome.loadFolder.empty()) {
                    if (game->loadOriginalSave(outcome.loadFolder, true)) {
                        // A loaded game is played as the PC: the avatar and its follow camera, as
                        // after chargen. A session started without --third-person (the walk's
                        // --module runs, the main menu) otherwise kept the free camera and no PC
                        // model (WALK_DIFFS W29/W38).
                        game->setThirdPerson(true);
                        state.guiSystem->close();
                        state.backend->setPreviewViews({});
                        std::string stageError;
                        state.backend->setPreviewScene(nullptr, stageError);
                        visuals.menuStaged = false;
                        state.backend->setScene(&game->scene());
                        state.backend->setCamera(game->camera());
                    } else {
                        logWarn(concat("load failed: ", outcome.loadFolder.string()));
                    }
                }
                if (outcome.resumeGame) {
                    state.guiSystem->close();
                }
                if ((outcome.displayWidth > 0 || outcome.fullscreen >= 0) && applyDisplay) {
                    applyDisplay(outcome.displayWidth, outcome.displayHeight, outcome.fullscreen);
                }
                if (!outcome.saveFolder.empty()) {
                    if (game->saveOriginalSave(outcome.saveFolder, outcome.saveName)) {
                        state.guiSystem->pop();
                    } else {
                        logWarn(concat("save failed: ", outcome.saveFolder.string()));
                    }
                }
                if (userSettings && userSettings->dirty) {
                    if (userSettings->save(settingsPath)) {
                        userSettings->dirty = false;
                    } else {
                        logWarn(concat("Could not save settings to ", settingsPath.string()));
                    }
                }
            }
            if (state.requestChargen && game) {
                // BTN_NEWGAME: the shipped classsel flow, by real GuiSystem events.
                state.requestChargen = false;
                if (state.guiSystem && !(chargenGui && chargenGui->active)) {
                    chargenGui = std::make_unique<ChargenGuiState>(game->rules());
                    shuffleChargenPortraits(chargenGui->chargen, options);
                    newGameFlow = true;
                    setUpChargenStage();
                    state.guiSystem->open("classsel");
                }
            }
            if (!movieMode && state.guiSystem && state.guiSystem->quitRequested()) {
                exitReason = "GUI exit";
                running = false;
            }
            if (frontEndGate && !frontEndGate->artProbe().empty() && state.guiPainter) {
                // The gate's art probe: a bright grey field over everything, then each texture as
                // the painter draws it, where FrontEndGate::probeCell says.
                const ImGuiIO& probeIo = ImGui::GetIO();
                ImDrawList* probeDraw = ImGui::GetForegroundDrawList();
                probeDraw->AddRectFilled(ImVec2(0.0f, 0.0f), probeIo.DisplaySize,
                                         IM_COL32(FrontEndGate::kProbeField, FrontEndGate::kProbeField,
                                                  FrontEndGate::kProbeField, 255));
                const std::vector<std::string>& probe = frontEndGate->artProbe();
                for (std::size_t i = 0; i < probe.size(); ++i) {
                    const GuiTexture* art = state.guiPainter->texture(probe[i]);
                    if (art == nullptr) {
                        continue;
                    }
                    float cx = 0.0f;
                    float cy = 0.0f;
                    FrontEndGate::probeCell(i, probeIo.DisplaySize.x, cx, cy);
                    const float fit = std::min(1.0f, FrontEndGate::kProbeBox
                                                         / static_cast<float>(std::max(art->width, art->height)));
                    state.guiPainter->drawProbe(probeDraw, probe[i], cx, cy, cx + static_cast<float>(art->width) * fit,
                                                cy + static_cast<float>(art->height) * fit);
                }
            }
            if (remasterLive.enabled && remasterLive.hdrCalibrate && state.backend) {
                drawHdrCalibrationPanel(remasterLive, *state.backend, remasterFile);
            }
            if (state.backend) {
                gRemasterUpscalerLine = state.backend->remasterUpscaler();
                if (std::string notice = state.backend->takeRemasterNotice(); !notice.empty()) {
                    remasterNotice = notice;
                    remasterNoticeFrames = 480;
                    logInfo(concat(hudHidden ? "Remaster notice (not drawn, HUD hidden): " : "Remaster notice shown: ",
                                   notice));
                }
                if (remasterLive.enabled && remasterOptionsOpen) {
                    drawRemasterOptionsPanel(remasterLive, *state.backend, remasterOptionsOpen);
                }
            }
            // --hide-hud captures show the frame alone: the engine's notices are logged, not drawn.
            if (!hudHidden) {
                drawRemasterNotice(remasterNotice, remasterNoticeFrames);
            }
            if (remasterNoticeFrames > 0) {
                --remasterNoticeFrames;
            }
            ImGui::Render();
            if (!options.captureCamera.empty() && ImGui::GetDrawData() != nullptr) {
                // Captures drop the developer panels. The remaster's own windows (options, HDR calibration, the
                // upscaler notice) stay: they are what a remaster capture shows.
                ImDrawData* captured = ImGui::GetDrawData();
                ImVector<ImDrawList*> kept;
                for (ImDrawList* list : captured->CmdLists) {
                    const char* owner = list->_OwnerName != nullptr ? list->_OwnerName : "";
                    if (std::strcmp(owner, "Remaster options") == 0 || std::strcmp(owner, "HDR calibration") == 0
                        || std::strcmp(owner, "##remaster_notice") == 0) {
                        kept.push_back(list);
                    }
                }
                if (kept.empty()) {
                    captured->Clear();
                } else {
                    captured->CmdLists = kept;
                    captured->CmdListsCount = kept.Size;
                    captured->TotalVtxCount = 0;
                    captured->TotalIdxCount = 0;
                    for (const ImDrawList* list : kept) {
                        captured->TotalVtxCount += list->VtxBuffer.Size;
                        captured->TotalIdxCount += list->IdxBuffer.Size;
                    }
                }
            }

            const ImDrawData* drawData = ImGui::GetDrawData();
            if (!loggedUiGeometry && drawData != nullptr && drawData->TotalVtxCount > 0) {
                logInfo(concat("ImGui draw data at frame ", frames, ": ",
                               drawData->CmdListsCount, " list(s), ", drawData->TotalVtxCount,
                               " vertices"));
                loggedUiGeometry = true;
            }
        }

        const std::uint64_t warmup = static_cast<std::uint64_t>(options.videoEffectWarmup);
        const bool inEffectSequence = frames >= warmup && frames - warmup < videoEffectSequence.size();
        const std::size_t sequenceIndex = inEffectSequence ? frames - warmup : 0;
        if (game && inEffectSequence && !options.videoEffectFixtures.empty()
            && videoEffectSequence[sequenceIndex] != "keep") {
            const std::filesystem::path fixture = std::filesystem::path(options.videoEffectFixtures)
                / ("video_effect_" + videoEffectSequence[sequenceIndex] + ".ncs");
            std::ifstream fixtureFile(fixture, std::ios::binary | std::ios::ate);
            if (fixtureFile) {
                std::vector<std::uint8_t> bytes(static_cast<std::size_t>(fixtureFile.tellg()));
                fixtureFile.seekg(0);
                fixtureFile.read(reinterpret_cast<char*>(bytes.data()),
                                 static_cast<std::streamsize>(bytes.size()));
                game->runScriptNcsForTest("video_effect_sequence", bytes, game->scriptWorld().pc);
                logInfo(concat("video effect: frame ", frames, " ran ", fixture.filename().string(),
                               " -> row ", game->videoEffect().row, " active ",
                               game->videoEffect().active() ? 1 : 0));
            } else {
                logWarn(concat("video effect fixture missing: ", fixture.string()));
            }
        }
        if (game) {
            VideoEffectState effect = game->videoEffect();
            // Options CB_FRAMEBUFF (0078d98c, set by 0061d750) gates every frame-buffer effect.
            effect.frameBuffer = !userSettings || userSettings->get("graphics.framebuffer") != 0.0f;
            // The same gate returns from FrameBufferModifications 00437520 before the video effect's
            // passes (00432ad0 under 007a6882 and under 007a6883; 00435bd0 on the other route): no effect with it off.
            if (!effect.frameBuffer) {
                effect.saturation = false;
                effect.scanNoise = false;
            }
            // One blur flag and ratio (007a6880, 0078d43c), set by ProgFX 1601 or by ACT_563 in a minigame.
            if (const MiniGameWorld* world = game->miniGame()) {
                effect.speedBlur = world->speedBlur;
                effect.speedBlurRatio = world->speedBlurRatio;
            } else {
                effect.speedBlur = game->effects().speedBlurOn();
                effect.speedBlurRatio = game->effects().speedBlurRatio();
            }
            effect.distortEntities = game->effects().distortionEntities();
            effect.distortPhase = game->effects().distortionPhase();
            // Options CB_SHADOWS: CClientOptions::SetShadows 0061d6b0 sets 0078e3a8, the gate on
            // Scene::RenderShadows in Scene::Render (00451750). The scene focus (scene +0xa8) is set by the
            // client's frame update 00602eb0 through Scene::SetSceneFocus 00458ba0 to the party leader's
            // position (party slot 0, +0x24); not ported: 5 m ahead of the camera (0062ed30) in its +0xb4 mode.
            effect.shadows = !userSettings || userSettings->get("graphics.shadows") != 0.0f;
            const kotor::Vec3 focus = game->controlledPosition();
            effect.shadowFocus = {focus.x, focus.y, focus.z};
            state.backend->setVideoEffect(effect);
        }
        if (userSettings) {
            kotor::setGrassEnabled(userSettings->get("graphics.grass") != 0.0f);
        }
        if (state.backend && userSettings) {
            // CB_VSYNC (swkotor.ini V-Sync); --no-vsync still wins.
            state.backend->setVsync(options.vsync && userSettings->get("graphics.vsync") != 0.0f);
            if (!offlineRun && !options.headless && !options.hidden) {
                applyDisplayGamma(state.window, userSettings->get("graphics.gamma"));
            }
        }
        error.clear();
        gpuProfiler().cpuMark("frame-misc");
        FrameStatus status = FrameStatus::Ok;
        if (recorder.recording() && options.recordSubsteps > 1) {
            // --record-substeps: the game stepped once (above), exactly as without the flag; the renderer draws that
            // state n - 1 more times first, unrecorded. Each render traces new rays and a new jitter phase at a camera
            // that has not moved, so the denoiser's history and FSR take n samples per recorded frame.
            state.backend->holdFrameRecording(true);
            for (int substep = 1; substep < options.recordSubsteps && status != FrameStatus::Fatal; ++substep) {
                status = state.backend->renderFrame(error);
            }
            state.backend->holdFrameRecording(false);
        }
        if (status != FrameStatus::Fatal) {
            status = state.backend->renderFrame(error);
        }
        gpuProfiler().cpuMark("render-other");
        if (recorder.recording() && status != FrameStatus::Fatal) {
            drainRecorded(false); // frames whose fence has signalled; never waits on the GPU
        }
        if (status == FrameStatus::Fatal) {
            logError(concat("Frame failed: ", error));
            if (state.backend) {
                state.backend->releaseMovieFrame(movieTexture);
            }
            destroyRuntime(state);
            audioOutput.reset();
            SDL_Quit();
            return 6;
        }
        if (shadowProbeFrame > 0 && state.backend) {
            // --shadow-probe: the stencil after the shadow volumes of one frame (00451a50).
            std::size_t covered = 0;
            std::size_t total = 0;
            if (shadowProbeAsked && state.backend->shadowProbe(covered, total)) {
                logInfo(concat("shadow probe: frame ", frames, " covered ", covered, " of ", total, " pixels"));
                shadowProbeAsked = false;
                shadowProbeFrame = 0;
            } else if (!shadowProbeAsked && frames + 1u >= static_cast<std::uint64_t>(shadowProbeFrame)) {
                state.backend->requestShadowProbe();
                shadowProbeAsked = true;
            }
        }
        if (inEffectSequence && !options.videoEffectShots.empty()) {
            const std::string shot = options.videoEffectShots + "-" + std::to_string(sequenceIndex) + ".bmp";
            if (!state.backend->screenshot(shot)) {
                logWarn(concat("video effect shot failed: ", shot));
            }
        }
        if (options.minigameRenderCheck && game && options.frames > 3) {
            // The same frozen view with and without the minigame's own meshes: what
            // differs is the shipped scene content, so an empty pass cannot satisfy this.
            const std::uint64_t limit = static_cast<std::uint64_t>(options.frames);
            if (frames + 3 == limit) {
                if (!game->miniGameActive() || !state.backend->captureFrame(renderCheckFull)) {
                    logError("minigame render check: no minigame or no capture");
                    renderCheckExit = 66;
                }
                miniGameFrozen = true;
                game->setMiniGameMeshesHidden(true);
            } else if (frames + 1 == limit && renderCheckExit == 0) {
                CapturedFrame hidden;
                renderCheckExit = 66;
                if (state.backend->captureFrame(hidden) && hidden.rgba.size() == renderCheckFull.rgba.size()
                    && !hidden.rgba.empty()) {
                    std::size_t different = 0;
                    std::set<std::uint32_t> colours;
                    for (std::size_t i = 0; i + 3 < hidden.rgba.size(); i += 4) {
                        const int delta = std::abs(hidden.rgba[i] - renderCheckFull.rgba[i])
                            + std::abs(hidden.rgba[i + 1] - renderCheckFull.rgba[i + 1])
                            + std::abs(hidden.rgba[i + 2] - renderCheckFull.rgba[i + 2]);
                        different += delta > 24 ? 1u : 0u;
                        colours.insert(static_cast<std::uint32_t>(renderCheckFull.rgba[i])
                                       | (static_cast<std::uint32_t>(renderCheckFull.rgba[i + 1]) << 8u)
                                       | (static_cast<std::uint32_t>(renderCheckFull.rgba[i + 2]) << 16u));
                    }
                    const std::size_t pixels = hidden.rgba.size() / 4;
                    const bool pass = different * 200 >= pixels && colours.size() >= 64;
                    logInfo(concat("minigame render check: module=", game->module(), " backend=",
                                   state.backend->info().name, " pixels=", pixels, " scene_pixels=",
                                   different, " colours=", colours.size(), pass ? " PASS" : " FAIL"));
                    renderCheckExit = pass ? 0 : 66;
                    renderCheckMeasured = true;
                } else {
                    logError("minigame render check: second capture failed");
                }
            }
        }
        if (wrapGate && game && !wrapGate->finished()) {
            wrapGate->step(*state.backend, *game);
            if (wrapGate->finished()) {
                gateExit = wrapGate->exitCode();
                exitReason = "texture wrap check finished";
                running = false;
            }
        }
        if (frontEndGate && frontEnd && state.guiSystem && game) {
            FrontEndGate::Context context;
            context.backend = state.backend.get();
            context.gui = state.guiSystem.get();
            context.front = frontEnd.get();
            context.screens = gameScreens.get();
            context.dialogueGui = dialogueScreen ? &dialogueScreen->activeGui() : dialogueGui.get();
            context.loadProbe = &loadScreenProbe;
            context.hudGui = hudGui.get();
            context.hudStats = &hudStats;
            context.hudTooltip = hudTooltipShown;
            context.hudReticle = hud && hud->reticle().visible ? hud->reticle().art : std::string{};
            context.hudBark = hud && hud->bark().visible ? hud->bark().text : std::string{};
            context.hudView = &hudViewUsed;
            context.painter = state.guiPainter.get();
            context.settings = userSettings.get();
            context.game = &*game;
            context.menuStaged = visuals.menuStaged;
            frontEndGate->step(context);
            if (frontEndGate->finished()) {
                gateExit = frontEndGate->exitCode();
                exitReason = "front end gate finished";
                running = false;
            }
        }
        if (previewGate && state.guiSystem && game) {
            previewGate->step(*state.backend, *state.guiSystem, chargenGui.get(), visuals, *game);
            if (previewGate->finished()) {
                gateExit = previewGate->exitCode();
                logInfo(gateExit == 0 ? "chargen_preview: PASS" : "chargen_preview: FAIL");
                exitReason = "chargen preview gate finished";
                running = false;
            }
        }
        if (stateTrace) {
            // The frame is drawn: sample it, then take the anchor frames that fell due (BMP).
            StateTraceFrame traceFrame;
            traceFrame.game = game ? &*game : nullptr;
            traceFrame.menuGui = state.guiSystem.get();
            traceFrame.dialogueGui = dialogueScreen ? &dialogueScreen->activeGui() : dialogueGui.get();
            traceFrame.hudGui = hudGui.get();
            traceFrame.hudLayout = traceHudLayout;
            traceFrame.userPause = userPause;
            traceFrame.pauseReason = pauseReason;
            traceFrame.pauseGui = userPause && pauseGui && pauseGui->screen() != nullptr ? pauseGui.get() : nullptr;
            traceFrame.uiPause = pauseMenuOpen
                || (walkActive && game ? game->screenHoldsWorld() : gameScreens && gameScreens->open());
            if (state.window != nullptr) {
                SDL_GetWindowSizeInPixels(state.window, &traceFrame.windowWidth, &traceFrame.windowHeight);
            }
            stateTrace->step(traceFrame);
            traceHudLayout.clear();
            for (const std::filesystem::path& file : stateTrace->takeShots()) {
                CapturedFrame traceShot;
                if (!state.backend->captureFrame(traceShot) || traceShot.rgba.empty()
                    || !writeBmpTopDown(file, traceShot.width, traceShot.height, traceShot.rgba)) {
                    static bool warned = false;
                    if (!warned) {
                        warned = true;
                        logWarn(concat("state trace: screenshot failed (no capture on this backend?): ", file.generic_string()));
                    }
                }
            }
        }
        for (const std::string& shot : inputScriptShots) {
            // Verification tooling: the conversation state each frame shows, so paired walks can
            // match retail frames by line rather than by clock.
            if (game) {
                logInfo(concat("input script: shot ", shot, " t ", game->elapsedSeconds(), " dlg ",
                               game->dialogue().active ? 1 : 0, " entry ",
                               game->dialogue().entry, " replies ",
                               dialogueScreen && dialogueScreen->repliesShown() ? 1 : 0, " pc ", game->position().x, ",",
                               game->position().y, " fog ", game->mapFog() != nullptr ? game->mapFog()->seenCount() : 0));
            }
            CapturedFrame frame;
            if (!state.backend->captureFrame(frame) || frame.rgba.empty()
                || !writeBmpTopDown(shot, frame.width, frame.height, frame.rgba)) {
                logWarn(concat("input script: screenshot failed: ", shot));
            }
            if (stateTrace) {
                const std::filesystem::path shotFile(shot);
                const std::string stem = shotFile.stem().string();
                const auto endsWith = [&](const char* tail) {
                    const std::string t(tail);
                    return stem.size() > t.size() && stem.compare(stem.size() - t.size(), t.size(), t) == 0;
                };
                if (endsWith("_settle") || endsWith("_walk")) {
                    stateTrace->noteShot(endsWith("_walk") ? "walk" : "settle_vis", shotFile.filename().string());
                }
            }
        }
        inputScriptShots.clear();
        if (inputScript.active() && inputScript.finished()) {
            logInfo("input script: finished");
            exitReason = "input script finished";
            running = false;
        }
        // resize:<w>x<h>@N in --capture-action: resize the window before frame N (swapchain/target resize tests).
        for (std::size_t start = options.captureAction.find("resize:"); start != std::string::npos;
             start = options.captureAction.find("resize:", start + 7u)) {
            const std::size_t at = options.captureAction.find('@', start);
            if (at != std::string::npos
                && std::strtoull(options.captureAction.c_str() + at + 1u, nullptr, 10) == frames + 1) {
                char* end = nullptr;
                const long width = std::strtol(options.captureAction.c_str() + start + 7u, &end, 10);
                const long height = end != nullptr && *end == 'x' ? std::strtol(end + 1, nullptr, 10) : 0;
                if (width > 0 && height > 0 && state.window != nullptr) {
                    SDL_SetWindowSize(state.window, static_cast<int>(width), static_cast<int>(height));
                    SDL_SyncWindow(state.window);
                    logInfo(concat("Capture resize: ", width, "x", height));
                }
            }
        }
        // shot:<path>@N in --capture-action: a burst of frames from one run, for paired timing.
        for (std::size_t start = options.captureAction.find("shot:"); start != std::string::npos;
             start = options.captureAction.find("shot:", start + 5u)) {
            const std::size_t at = options.captureAction.find('@', start);
            if (at != std::string::npos
                && std::strtoull(options.captureAction.c_str() + at + 1u, nullptr, 10) == frames + 1) {
                state.backend->screenshot(options.captureAction.substr(start + 5u, at - start - 5u));
            }
        }
        if (!options.screenshot.empty() && options.frames > 0
            && frames + 1 >= static_cast<std::uint64_t>(options.frames)) {
            if (state.backend->screenshot(options.screenshot)) {
                logInfo(concat("Screenshot: ", options.screenshot));
            } else {
                logWarn(concat("Screenshot failed: ", options.screenshot));
            }
        }

        ++frames;
        if (options.resizeFrame > 0 && frames == static_cast<std::uint64_t>(options.resizeFrame)) {
            SDL_SetWindowSize(state.window, options.resizeWidth, options.resizeHeight);
            logInfo(concat("Resize: ", options.resizeWidth, "x", options.resizeHeight, " at frame ", frames));
        }

        if (options.frames > 0 && frames >= static_cast<std::uint64_t>(options.frames)) {
            exitReason = concat("frame limit reached (", options.frames, ")");
            running = false;
        } else if (options.seconds > 0.0 && elapsedSeconds >= options.seconds) {
            exitReason = concat("time limit reached (", options.seconds, " s)");
            running = false;
        }

        if (soak && game) {
            soak->step(*game, state.guiSystem.get());
            if (soak->takeSceneRebuilt()) {
                state.backend->setScene(&game->scene());
                state.backend->setCamera(game->camera());
                renderedMeshKey = game->scene().entityMeshes.size() + game->scene().meshRevision;
            }
            if (soak->finished()) {
                gateExit = soak->exitCode();
                exitReason = "soak finished";
                running = false;
            }
        }

        if (running) {
            const SDL_WindowFlags windowFlags = windowShown ? SDL_GetWindowFlags(state.window) : SDL_WindowFlags{0};
            const bool background = windowShown
                && ((windowFlags & (SDL_WINDOW_MINIMIZED | SDL_WINDOW_OCCLUDED)) != 0
                    || (windowFlags & SDL_WINDOW_INPUT_FOCUS) == 0);
            // HFR (S16-02, remaster.present_fps): only the presentation cap moves; see docs/remaster/frame.md.
            const int maxFps = options.maxFps < 0 && remaster.enabled && remaster.presentFps > 0 ? remaster.presentFps
                                                                                               : options.maxFps;
            const double fps = pacedFps(maxFps, options.backgroundFps, offlineRun, background);
            if (fps > 0.0) {
                const std::uint64_t paceNow = SDL_GetTicksNS();
                paceDeadline = nextFrameDeadline(paceDeadline, paceNow,
                                                 static_cast<std::uint64_t>(1'000'000'000.0 / fps));
                if (paceDeadline > paceNow) {
                    SDL_DelayNS(paceDeadline - paceNow);
                    const std::uint64_t woke = SDL_GetTicksNS();
                    const std::uint64_t late = woke > paceDeadline ? woke - paceDeadline : 0u;
                    ++paceWaits;
                    paceLateTotal += late;
                    paceLateWorst = std::max(paceLateWorst, late);
                }
            } else if (state.activeBackend == BackendKind::Null && !soak) {
                SDL_Delay(1); // avoid a 100% CPU spin in the headless logical loop
            }
        }
    }

    stopRecording();
    const double totalSeconds = static_cast<double>(SDL_GetTicksNS() - startTicks) / 1'000'000'000.0;
    const double averageMs = frames > 0 ? (totalSeconds * 1000.0) / static_cast<double>(frames) : 0.0;

    logInfo(concat("Exit: ", exitReason));
    if (game) {
        for (const std::string& line : game->install().packUsageReport()) {
            logInfo(line);
        }
        if (!packDirs.empty()) {
            // The credit list: every resource the run read from an extra override folder, once.
            const std::filesystem::path logDir = !options.inputScriptOut.empty()
                ? std::filesystem::path(options.inputScriptOut)
                : (!options.screenshot.empty() ? std::filesystem::path(options.screenshot).parent_path()
                                               : std::filesystem::path("."));
            std::error_code logError;
            std::filesystem::create_directories(logDir, logError);
            std::ofstream creditLog(logDir / "override-resources.txt", std::ios::trunc);
            if (creditLog) {
                for (const auto& dir : packDirs) {
                    creditLog << "# override-dir " << dir.string() << "\n";
                }
                creditLog << "# type\tresref\tfile\n";
                for (const std::string& line : game->install().packUsageFileLines()) {
                    creditLog << line << "\n";
                }
            }
            logInfo(concat("override-dir textures: ", game->scene().packTextureBytes / (1024u * 1024u),
                           " MiB with mips in module ", game->module(), " (", game->scene().packTexturesShrunk,
                           " downsampled, max side ", options.overrideMaxSize, ")"));
        }
    }
    if (state.textureCache) {
        const auto& cacheStats = state.textureCache->stats();
        logInfo(concat("hires textures: replaced ", cacheStats.replaced, " refused ", cacheStats.refused,
                       " decoded ", cacheStats.decoded, " resident ", cacheStats.residentBytes / (1024u * 1024u), " MiB"));
    }
    logInfo(concat("Frames: ", frames, " in ", totalSeconds, " s (avg ", averageMs, " ms/frame)"));
    if (walkActive) {
        const int walkExit = walkDriver.finish(game ? &*game : nullptr, inputScript.finished(), exitReason);
        if (walkExit != 0 && gateExit == 0) {
            gateExit = walkExit;
        }
    }
    if (paceWaits > 0) {
        logInfo(concat("Frame pacing: ", paceWaits, " waits, late by ",
                       static_cast<double>(paceLateTotal) / static_cast<double>(paceWaits) / 1000.0,
                       " us on average, worst ", static_cast<double>(paceLateWorst) / 1000.0, " us"));
    }
    logInfo(concat("Backend summary: ", state.backend->info().name, " | ",
                   state.backend->info().apiVersion, " | ", state.backend->info().swapchain));

    if (state.backend) {
        state.backend->releaseMovieFrame(movieTexture);
        visuals.release();
    }
    gVisuals = nullptr;
    destroyRuntime(state);
    audioOutput.reset();
    if (game) {
        game->audio().mixer().stopCapture();
    }
    SDL_Quit();
    if (options.minigameRenderCheck && !renderCheckMeasured && renderCheckExit == 0) {
        logError("minigame render check: the run ended before the frames were measured");
        renderCheckExit = 66;
    }
    return gateExit != 0 ? gateExit : renderCheckExit;
}


} // namespace ke
