// Lane holo: the remaster's sci-fi energy surfaces (docs/remaster/scifi.md). VulkanScene's part: the energy
// pipelines, which scene texture is which energy kind, and drawBatch's energy route. Remaster only, and only for a
// scene whose light file has a "scifi" block: Classic never builds or binds any of this, and a remaster scene
// without the block keeps energyKinds_ empty, so drawBatch never takes the route.
//
//   saber, hologram, force field  drawn instead of the batch, on energy_.additive (energy.vert + energy.frag; retail's
//                                 SRC_ALPHA / ONE), with the push block's light slots carrying the energy parameters
//                                 (shaders/energy_common.glsl). A swinging blade is retail's own sweep (Geometry.cpp
//                                 PartLightsaber): energy.frag finds it by its degenerate UV mapping
//                                 and, when the blade truly swings (saberSweepMetres), draws it as a coloured trail.
//   screen                        drawn as the scene draws it, then energy_.overlay (scene_rm.vert, so the same
//                                 depth, + energy_overlay.frag) scales it: pixel grid, refresh band, flicker.

#include "render/VulkanScene.h"

#include "core/Log.h"
#include "kotor/SceneLight.h"
#include "render/SaberLights.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstring>

namespace ke {

namespace {

float meshSeed(std::uint64_t uid)
{
    return static_cast<float>(uid % 61u) * 0.73f;
}

// How far the blade sweeps this frame, in metres at the tip (0 = still): retail draws a blade as its sweep from the
// trail ring's samples (kotor::SaberTrail, PartLightsaber 00471860), 12 ms back and as far ahead. The node's move plus
// its turn over the ring (turn angle x a blade's reach, about a metre), both passes. A blade swaying at idle sweeps a
// few centimetres, a swing tens of centimetres.
float saberSweepMetres(const kotor::Scene& scene, std::uint64_t uid)
{
    constexpr float kBladeReach = 1.0f;
    float sweep = 0.0f;
    for (const kotor::EntityMesh& mesh : scene.entityMeshes) {
        if (mesh.uid != uid) {
            continue;
        }
        for (const kotor::SaberTrail& trail : mesh.saberTrails) {
            if (trail.count < 2) {
                continue;
            }
            const std::size_t ring = 20u; // Geometry.cpp kTrailRing (00740a4c)
            const std::size_t newest = (static_cast<std::size_t>(trail.head) + ring - 1u) % ring;
            const std::size_t oldest = static_cast<std::size_t>(trail.tail) % ring;
            const auto& a = trail.rotation[newest];
            const auto& b = trail.rotation[oldest];
            const float dot = std::min(1.0f, std::fabs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]));
            const float turn = 2.0f * std::acos(dot);
            const float move = kotor::length(trail.position[newest] - trail.position[oldest]);
            const float metres = 2.0f * (move + turn * kBladeReach);
            if (std::isfinite(metres)) {
                sweep = std::max(sweep, metres);
            }
        }
        break;
    }
    return sweep;
}

} // namespace

bool VulkanScene::createEnergyPipelines(const VkFormat* formats, std::uint32_t formatCount, std::string& error)
{
    destroyEnergyPipelines();
    const auto drop = [&](VkPipeline& pipeline) {
        if (pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, pipeline, nullptr);
            pipeline = VK_NULL_HANDLE;
        }
    };
    VkPipeline opaque = VK_NULL_HANDLE;
    VkPipeline alpha = VK_NULL_HANDLE;
    VkPipeline additive = VK_NULL_HANDLE;
    const bool energyBuilt = createScenePipelines("energy.vert.spv", "energy.frag.spv", formats, formatCount, true,
                                                  remasterLayout_, VK_SAMPLE_COUNT_1_BIT, opaque, alpha, additive, error);
    drop(opaque);
    drop(alpha);
    if (!energyBuilt || additive == VK_NULL_HANDLE) {
        drop(additive);
        error = error.empty() ? "energy additive pipeline failed" : error;
        return false;
    }
    energy_.additive = additive;
    VkPipeline modulate = VK_NULL_HANDLE;
    additive = VK_NULL_HANDLE;
    const bool overlayBuilt = createScenePipelines("scene_rm.vert.spv", "energy_overlay.frag.spv", formats, formatCount,
                                                   true, remasterLayout_, VK_SAMPLE_COUNT_1_BIT, opaque, alpha, additive,
                                                   error, {}, &modulate);
    drop(opaque);
    drop(alpha);
    drop(additive);
    if (!overlayBuilt || modulate == VK_NULL_HANDLE) {
        drop(modulate);
        destroyEnergyPipelines();
        error = error.empty() ? "energy overlay pipeline failed" : error;
        return false;
    }
    energy_.overlay = modulate;
    logInfo("Vulkan remaster sci-fi energy pipelines ready");
    if (scene_ != nullptr) {
        classifyEnergy(*scene_);
    }
    return true;
}

void VulkanScene::destroyEnergyPipelines()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (VkPipeline* pipeline : {&energy_.additive, &energy_.overlay}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    energyKinds_.clear();
    energyColours_.clear();
}

void VulkanScene::classifyEnergy(const kotor::Scene& scene)
{
    energyKinds_.clear();
    energyColours_.clear();
    const kotor::SceneLight* file = scene.sceneLight.get();
    if (file == nullptr || !file->scifi.enabled || energy_.additive == VK_NULL_HANDLE || energy_.overlay == VK_NULL_HANDLE) {
        return;
    }
    std::vector<std::uint32_t> flags(surfaceRecords_.size());
    for (std::size_t i = 0; i < surfaceRecords_.size(); ++i) {
        flags[i] = surfaceRecords_[i].flags;
    }
    std::vector<kotor::EnergyKind> kinds = kotor::classifySceneEnergy(scene, file->scifi, flags);
    std::array<std::size_t, 5> perKind{};
    std::string names;
    std::vector<kotor::Vec3> colours(kinds.size(), kotor::Vec3{1.0f, 1.0f, 1.0f});
    for (std::size_t i = 0; i < kinds.size(); ++i) {
        const std::size_t k = static_cast<std::size_t>(kinds[i]);
        if (k == 0u || k >= perKind.size()) {
            continue;
        }
        ++perKind[k];
        // The colour of the texture's coloured texels (the blade's rim, a hologram's or field's tint), as the
        // blade's light takes it, so the blade and its light match.
        colours[i] = saberBladeColour(scene.textures[i]);
        if (!energyLogged_) {
            names += concat(" ", scene.textures[i].name, "=", kotor::energyKindName(kinds[i]));
        }
    }
    if (perKind[1] + perKind[2] + perKind[3] + perKind[4] == 0u) {
        return;
    }
    logInfo(concat("remaster scifi: saber ", perKind[1], " hologram ", perKind[2], " force_field ", perKind[3],
                   " screen ", perKind[4], " textures", names.empty() ? "" : ":", names));
    energyLogged_ = !names.empty() || energyLogged_;
    energyKinds_ = std::move(kinds);
    energyColours_ = std::move(colours);
}

bool VulkanScene::drawEnergyBatch(VkCommandBuffer commandBuffer, const kotor::TextureBatch& batch, PushConstants& push,
                                  bool indexed, bool pushed)
{
    if (batch.texture >= energyKinds_.size() || scene_ == nullptr || scene_->sceneLight == nullptr
        || batch.texture + 1u >= textures_.size() || batch.indexCount == 0) {
        return false;
    }
    const kotor::EnergyKind kind = energyKinds_[batch.texture];
    const kotor::SciFiSettings& settings = scene_->sceneLight->scifi;
    if (kind == kotor::EnergyKind::None || !settings.enabled) {
        return false;
    }
    const bool screen = kind == kotor::EnergyKind::Screen;
    if (!pushed && (screen || batch.blend != kotor::BlendMode::Additive || energy_.additive == VK_NULL_HANDLE)) {
        return false;
    }
    if (pushed && (!screen || batch.blend == kotor::BlendMode::Additive || energy_.overlay == VK_NULL_HANDLE)) {
        return false;
    }
    const float clock = scene_->clock;
    const std::uint64_t uid = drawingMesh_ != nullptr ? drawingMesh_->uid : batch.texture;
    float saved[12];
    std::memcpy(saved, push.lightPositions, sizeof(saved));
    float* e = push.lightPositions;
    const kotor::Vec3 colour = energyColours_[batch.texture];
    e[0] = colour.x;
    e[1] = colour.y;
    e[2] = colour.z;
    e[3] = static_cast<float>(kind);
    e[4] = clock;
    e[5] = 1.0f;
    e[6] = meshSeed(uid);
    e[7] = 0.0f;
    e[8] = 1.0f;
    e[9] = 1.0f;
    switch (kind) {
    case kotor::EnergyKind::Saber:
        // The blade's light flickers with the same phase and depth (render/SaberLights saberBladeLights).
        e[5] = saberFlicker(clock, saberPhase(uid), settings.saber.flicker);
        e[6] = saberPhase(uid);
        e[7] = settings.saber.trail;
        // Only a real swing becomes a trail: a blade swaying at idle is all sweep too, and must keep its core
        // (energy.frag saber()).
        e[8] = drawingMesh_ != nullptr ? saberSweepMetres(*scene_, uid) : 0.0f;
        e[10] = settings.saber.core;
        e[11] = settings.saber.glow;
        break;
    case kotor::EnergyKind::Hologram:
        e[9] = settings.hologram.intensity;
        e[10] = settings.hologram.jitter;
        e[11] = settings.hologram.scanlines;
        break;
    case kotor::EnergyKind::ForceField:
        e[9] = settings.forceField.intensity;
        e[10] = settings.forceField.edge;
        e[11] = 0.0f;
        break;
    default:
        e[10] = settings.screen.grid;
        e[11] = settings.screen.flicker;
        break;
    }
    const VkShaderStageFlags stages = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    vkCmdPushConstants(commandBuffer, activeLayout(), stages, 0, sizeof(push), &push);
    const auto draw = [&](std::uint32_t instances) {
        if (indexed) {
            vkCmdDrawIndexed(commandBuffer, batch.indexCount, instances, batch.firstIndex, 0, 0);
        } else {
            vkCmdDraw(commandBuffer, batch.indexCount, instances, batch.firstIndex, 0);
        }
    };
    if (screen) {
        // Over the batch just drawn: its sets are bound, its depth is in the buffer (LEQUAL passes it again).
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, energy_.overlay);
        vkCmdSetDepthWriteEnable(commandBuffer, VK_FALSE);
        vkCmdSetDepthTestEnable(commandBuffer, VK_TRUE);
        draw(1u);
        std::memcpy(push.lightPositions, saved, sizeof(saved));
        return true;
    }
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, energy_.additive);
    vkCmdSetCullMode(commandBuffer, batch.twoSided ? VK_CULL_MODE_NONE : VK_CULL_MODE_BACK_BIT);
    vkCmdSetDepthWriteEnable(commandBuffer, VK_FALSE);
    vkCmdSetDepthTestEnable(commandBuffer, batch.depthTest ? VK_TRUE : VK_FALSE);
    const VkDescriptorSet white = textures_.back().descriptor;
    const VkDescriptorSet sets[4] = {textures_[batch.texture].descriptor, white, white, white};
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activeLayout(), 0, 4, sets, 0, nullptr);
    draw(1u);
    std::memcpy(push.lightPositions, saved, sizeof(saved));
    return true;
}

} // namespace ke
