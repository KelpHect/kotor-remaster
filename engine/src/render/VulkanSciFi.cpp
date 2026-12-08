// Lane holo: the remaster's sci-fi energy surfaces (docs/remaster/scifi.md). VulkanScene's part: the energy
// pipelines, which scene texture is which energy kind, and drawBatch's energy route. Remaster only: Classic never
// builds or binds any of this.
//
//   saber blade                   lane saber, every remaster scene: drawBatch skips retail's blade planes in the main
//                                 view and drawSaberBlades draws each lit blade as a volume instead (energy.vert +
//                                 energy.frag saberVolume on energy_.additive): an analytic glow around the blade's
//                                 line, its white-hot core, a hum shimmer and a trail from its last lines.
//   hologram, force field         a scene with a "scifi" block: drawn instead of the batch, on energy_.additive
//                                 (retail's SRC_ALPHA / ONE), with the push block's light slots carrying the energy
//                                 parameters (shaders/energy_common.glsl).
//   screen                        a scene with a "scifi" block: drawn as the scene draws it, then energy_.overlay
//                                 (scene_rm.vert, so the same depth, + energy_overlay.frag) scales it: pixel grid,
//                                 refresh band, flicker.

#include "render/VulkanScene.h"

#include "core/Log.h"
#include "kotor/SceneLight.h"
#include "render/SaberLights.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstring>
#include <string>
#include <unordered_map>
#include <vector>

namespace ke {

namespace {

float meshSeed(std::uint64_t uid)
{
    return static_cast<float>(uid % 61u) * 0.73f;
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
    // Lane saber: the blade textures, with or without a "scifi" block. Every shipped blade is w_lsabre<colour>01
    // (w_lghtsbr_00n, w_dblsbr_00n, w_shortsbr_00n); the block's texture rules may name more below.
    saberTextures_.assign(scene.textures.size(), 0u);
    std::size_t blades = 0;
    for (std::size_t i = 0; i < scene.textures.size(); ++i) {
        std::string name = scene.textures[i].name;
        std::transform(name.begin(), name.end(), name.begin(),
                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        if (name.starts_with("w_lsabre")) {
            saberTextures_[i] = 1u;
            ++blades;
        }
    }
    if (blades > 0u) {
        logInfo(concat("remaster saber: ", blades, " blade textures drawn as volumes"));
    }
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
        if (kinds[i] == kotor::EnergyKind::Saber && i < saberTextures_.size()) {
            saberTextures_[i] = 1u;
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
    // A blade is the volume pass's (drawSaberBlades); outside the main view it keeps retail's planes.
    if (kind == kotor::EnergyKind::None || kind == kotor::EnergyKind::Saber || !settings.enabled) {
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

namespace ke {

namespace {

// Lane saber: the volume blade (energy.frag saberVolume, energy_common.glsl ENERGY_SABER for the push layout).
constexpr float kBladeCore = 0.011f;     // the white-hot core's Gaussian radius (m): a blade about 2.5 cm across
constexpr float kBladeGlow = 0.030f;     // the coloured glow around it
constexpr float kBladeHalo = 0.075f;     // the wide, faint halo the bloom carries on
constexpr float kBladeMargin = 0.24f;    // the proxy box past the lines: past it the halo is below 1e-3
constexpr float kBladeTipTrim = 0.01f;   // the planes run a little past the core's end
constexpr float kTrailSpan = 0.05f;      // seconds of the blade's path the trail shows (three lines back): about a
                                         // film camera's shutter at 24 fps, three frames at 60
constexpr float kTrailMaxSweep = 0.44f;  // the trail's widest turn of the blade (rad, 25 degrees): a fast swing (or an
                                         // animation's loop snapping the pose) smears a short arc, not a fan
constexpr float kTrailMaxSmear = 0.35f;  // and the farthest its tip's smear reaches back (m)
constexpr std::uint32_t kBladeSlots = 4u; // frames in flight the host ring covers
constexpr std::uint32_t kBladeSlotVertices = 4096u;

// The lit blades as this frame draws them, in the mesh's space: base (emitter) and tip of each, at most two (a double
// blade). The blade batches' vertices (retail's sweep runs 12 ms back and 12 ms ahead of the blade, so their cloud is
// centred on it) lie along one axis (their principal axis); the hilt (the mesh's opaque batches) splits them into
// the blades on either side of it. A blade the off clip folds
// into the emitter has no length and is not returned, so ignition and retraction follow the item's own clips.
int bladeLines(const kotor::EntityMesh& mesh, const std::vector<kotor::Vec3>& positions,
               const std::vector<std::uint8_t>& saberTextures, std::array<kotor::Vec3, 4>& lines, kotor::Vec3& hiltCentre)
{
    static thread_local std::vector<kotor::Vec3> blade;
    blade.clear();
    kotor::Vec3 hilt{};
    std::size_t hiltCount = 0;
    for (const kotor::TextureBatch& batch : mesh.batches) {
        const bool saber = batch.texture < saberTextures.size() && saberTextures[batch.texture] != 0u;
        if (!saber && batch.blend != kotor::BlendMode::Opaque) {
            continue;
        }
        const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                      mesh.indices.size());
        for (std::size_t i = batch.firstIndex; i < end; ++i) {
            const std::uint32_t index = mesh.indices[i];
            const std::size_t corner = (i - batch.firstIndex) % 3u;
            const std::size_t face = i - corner;
            if (index >= positions.size()
                || (face + 2u < end && mesh.indices[face] == mesh.indices[face + 1u]
                    && mesh.indices[face] == mesh.indices[face + 2u])) {
                continue; // the blade's unused (degenerate) faces
            }
            const kotor::Vec3 p = positions[index];
            if (!std::isfinite(p.x) || !std::isfinite(p.y) || !std::isfinite(p.z)) {
                continue;
            }
            if (saber) {
                blade.push_back(p);
            } else {
                hilt = hilt + p;
                ++hiltCount;
            }
        }
    }
    if (blade.size() < 3u || hiltCount == 0u) {
        return 0;
    }
    hilt = hilt * (1.0f / static_cast<float>(hiltCount));
    hiltCentre = hilt;
    kotor::Vec3 centre{};
    for (const kotor::Vec3& p : blade) {
        centre = centre + p;
    }
    centre = centre * (1.0f / static_cast<float>(blade.size()));
    float c[3][3]{};
    for (const kotor::Vec3& p : blade) {
        const float d[3] = {p.x - centre.x, p.y - centre.y, p.z - centre.z};
        for (int i = 0; i < 3; ++i) {
            for (int j = 0; j < 3; ++j) {
                c[i][j] += d[i] * d[j];
            }
        }
    }
    // Power iteration from the hilt toward the blade; a double blade's centre sits on the hilt, so start from the
    // widest coordinate axis then.
    kotor::Vec3 axis = centre - hilt;
    // One blade's points (its sweep a fan around the emitter) sit off to one side of the hilt; a double blade's centre
    // sits on it. A fast swing's fan can be wider than long, so only a double blade is split along its axis.
    const bool single = kotor::length(axis) > 0.05f;
    if (!single) {
        axis = c[0][0] >= c[1][1] && c[0][0] >= c[2][2] ? kotor::Vec3{1.0f, 0.1f, 0.1f}
            : c[1][1] >= c[2][2]                       ? kotor::Vec3{0.1f, 1.0f, 0.1f}
                                                       : kotor::Vec3{0.1f, 0.1f, 1.0f};
    }
    for (int iteration = 0; iteration < 16; ++iteration) {
        const kotor::Vec3 next{c[0][0] * axis.x + c[0][1] * axis.y + c[0][2] * axis.z,
                               c[1][0] * axis.x + c[1][1] * axis.y + c[1][2] * axis.z,
                               c[2][0] * axis.x + c[2][1] * axis.y + c[2][2] * axis.z};
        const float len = kotor::length(next);
        if (!(len > 1e-12f)) {
            break;
        }
        axis = next * (1.0f / len);
    }
    if (!(kotor::length(axis) > 0.5f)) {
        return 0; // every vertex on the emitter: the blade is out
    }
    // Each side of the hilt along that axis is a blade (a double blade has two). A blade runs from its emitter, where
    // its points come nearest the hilt (every strip of retail's sweep starts there), toward its points' centroid: the
    // middle of the sweep, which runs as far behind the blade as ahead of it. The sweep is a fan around the emitter, so
    // its principal axis alone can miss the hilt by a hand's width in a fast swing.
    static thread_local std::vector<kotor::Vec3> side;
    int count = 0;
    for (int k = 0; k < (single ? 1 : 2); ++k) {
        side.clear();
        for (const kotor::Vec3& p : blade) {
            if (single || (kotor::dot(p - hilt, axis) >= 0.0f) == (k == 0)) {
                side.push_back(p);
            }
        }
        // A side with a few stray vertices (an emitter cap straddling the hilt's centre) is no blade.
        if (side.size() < 6u || side.size() * 8u < blade.size()) {
            continue;
        }
        float nearest = 1e9f;
        kotor::Vec3 sideCentre{};
        for (const kotor::Vec3& p : side) {
            nearest = std::min(nearest, kotor::length(p - hilt));
            sideCentre = sideCentre + p;
        }
        sideCentre = sideCentre * (1.0f / static_cast<float>(side.size()));
        kotor::Vec3 emitter{};
        std::size_t emitterCount = 0;
        for (const kotor::Vec3& p : side) {
            if (kotor::length(p - hilt) <= nearest + 0.03f) {
                emitter = emitter + p;
                ++emitterCount;
            }
        }
        emitter = emitter * (1.0f / static_cast<float>(std::max<std::size_t>(emitterCount, 1u)));
        kotor::Vec3 dir = sideCentre - emitter;
        if (!(kotor::length(dir) > 1e-3f)) {
            continue; // folded into the emitter: the blade is out
        }
        dir = kotor::normalize(dir);
        float reach = 0.0f;
        for (const kotor::Vec3& p : side) {
            reach = std::max(reach, kotor::dot(p - emitter, dir));
        }
        const float length = reach - kBladeTipTrim;
        if (!(length > 0.01f) || !std::isfinite(length)) {
            continue;
        }
        lines[static_cast<std::size_t>(count) * 2u] = emitter;
        lines[static_cast<std::size_t>(count) * 2u + 1u] = emitter + dir * length;
        ++count;
    }
    return count;
}

kotor::SceneVertex bladeVertex(kotor::Vec3 at)
{
    kotor::SceneVertex vertex;
    vertex.position = at;
    vertex.normal = {0.0f, 0.0f, 1.0f};
    vertex.selfIllum = {1.0f, 1.0f, 1.0f};
    vertex.alpha = 1.0f;
    return vertex;
}

} // namespace

bool VulkanScene::saberBlade(const kotor::TextureBatch& batch) const
{
    return batch.blend == kotor::BlendMode::Additive && batch.texture < saberTextures_.size()
        && saberTextures_[batch.texture] != 0u;
}

void VulkanScene::destroySaberBlades()
{
    saberHistory_.clear();
    saberModelRows_.clear();
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (bladeMapped_ != nullptr) {
        vkUnmapMemory(device_, bladeMemory_);
        bladeMapped_ = nullptr;
    }
    if (bladeBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, bladeBuffer_, nullptr);
        bladeBuffer_ = VK_NULL_HANDLE;
    }
    if (bladeMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, bladeMemory_, nullptr);
        bladeMemory_ = VK_NULL_HANDLE;
    }
}

VkDescriptorSet VulkanScene::saberDepthSet()
{
    if (depthSampleView_ == VK_NULL_HANDLE || descriptorSetLayout_ == VK_NULL_HANDLE) {
        return VK_NULL_HANDLE;
    }
    if (saberDepthPool_ == VK_NULL_HANDLE) {
        VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1};
        VkDescriptorPoolCreateInfo poolInfo{};
        poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
        poolInfo.maxSets = 1;
        poolInfo.poolSizeCount = 1;
        poolInfo.pPoolSizes = &size;
        if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &saberDepthPool_) != VK_SUCCESS) {
            saberDepthPool_ = VK_NULL_HANDLE;
            return VK_NULL_HANDLE;
        }
        VkDescriptorSetAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        allocate.descriptorPool = saberDepthPool_;
        allocate.descriptorSetCount = 1;
        allocate.pSetLayouts = &descriptorSetLayout_;
        if (vkAllocateDescriptorSets(device_, &allocate, &saberDepthSet_) != VK_SUCCESS) {
            saberDepthSet_ = VK_NULL_HANDLE;
            return VK_NULL_HANDLE;
        }
        saberDepthView_ = VK_NULL_HANDLE;
    }
    if (saberDepthView_ != depthSampleView_) {
        // The depth is remade on a resize, after the device has gone idle (resize clears saberDepthView_).
        VkDescriptorImageInfo image{sampler_, depthSampleView_, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = saberDepthSet_;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &image;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        saberDepthView_ = depthSampleView_;
    }
    return saberDepthSet_;
}

// The lit blades as volumes (lane saber). For each blade drawBatch skipped this frame: its world line (bladeLines,
// placed by the model rows its own draw used), its lines 1/3, 2/3 and 3/3 of kTrailSpan ago (resampled from the kept
// history, so the trail's length does not depend on the frame rate), and a box around all four, kBladeMargin wider.
// energy.frag saberVolume shades the box's faces facing the eye (depth tested, so walls and bodies in front hide
// it); from inside the box, its far faces without the depth test. The box test alone lets a blade a hand behind a body
// shine through it (the box's near face is in front of the body), so with the depth hook the scene depth is read-only
// around the draws and saberVolume stops each eye ray at the opaque surface (set 1, energy.frag sceneDepth). The blade's colour is its light's
// (saberBladeColour), its flicker the light's (saberFlicker: same phase, so the two breathe together).
void VulkanScene::drawSaberBlades(VkCommandBuffer commandBuffer, PushConstants& push)
{
    if (scene_ == nullptr || energy_.additive == VK_NULL_HANDLE || textures_.empty() || saberModelRows_.empty()) {
        saberHistory_.clear();
        saberModelRows_.clear();
        return;
    }
    const kotor::SceneLight* file = scene_->sceneLight.get();
    const bool knobs = file != nullptr && file->scifi.enabled;
    const float coreKnob = knobs ? file->scifi.saber.core : 1.0f;
    const float glowKnob = knobs ? file->scifi.saber.glow : 1.0f;
    const float flickerDepth = knobs ? file->scifi.saber.flicker : 1.0f;
    const float trailKnob = knobs ? file->scifi.saber.trail : 1.0f;
    const float clock = scene_->clock;
    const kotor::Vec3 eye{push.eye[0], push.eye[1], push.eye[2]};
    std::unordered_map<std::uint64_t, const kotor::EntityMesh*> byUid;
    for (const kotor::EntityMesh& mesh : scene_->entityMeshes) {
        if (saberModelRows_.count(mesh.uid) != 0u) {
            byUid.emplace(mesh.uid, &mesh);
        }
    }
    struct Draw {
        std::uint32_t first = 0;
        std::uint32_t count = 0;
        bool inside = false;
        kotor::Vec3 colour;
        float flicker = 1.0f;
        float phase = 0.0f;
        std::array<kotor::Vec3, 8> lines; // base, tip: now, then 1/3, 2/3, 3/3 of the span back
    };
    std::vector<Draw> draws;
    std::vector<kotor::SceneVertex> vertices;
    std::vector<std::uint64_t> seen;
    static float lastLog = -1e9f;
    for (const GpuMesh& gpu : meshes_) {
        const auto placed = saberModelRows_.find(gpu.uid);
        const auto found = byUid.find(gpu.uid);
        if (placed == saberModelRows_.end() || found == byUid.end()) {
            continue;
        }
        std::uint32_t texture = UINT32_MAX;
        for (const kotor::TextureBatch& batch : gpu.batches) {
            if (saberBlade(batch)) {
                texture = batch.texture;
                break;
            }
        }
        if (texture == UINT32_MAX || texture >= scene_->textures.size()) {
            continue;
        }
        const std::array<float, 12>& m = placed->second;
        const auto toWorld = [&](kotor::Vec3 p) {
            return kotor::Vec3{m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3], m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
                               m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11]};
        };
        // The positions this frame's draw uploaded (refreshEntityMeshes), so the blade sits on the hilt drawn.
        static thread_local std::vector<kotor::Vec3> posed;
        const kotor::EntityMesh& entityMesh = *found->second;
        if (gpu.currentPositions.size() == entityMesh.vertices.size()) {
            posed = gpu.currentPositions;
        } else {
            posed.resize(entityMesh.vertices.size());
            for (std::size_t v = 0; v < posed.size(); ++v) {
                posed[v] = entityMesh.vertices[v].position;
            }
        }
        std::array<kotor::Vec3, 4> local{};
        kotor::Vec3 hiltLocal{};
        const int blades = bladeLines(entityMesh, posed, saberTextures_, local, hiltLocal);
        const kotor::Vec3 colour = saberBladeColour(scene_->textures[texture]);
        const float phase = saberPhase(gpu.uid);
        const float flicker = saberFlicker(clock, phase, flickerDepth);
        for (int k = 0; k < 2; ++k) {
            const std::uint64_t key = gpu.uid * 4u + static_cast<std::uint64_t>(k);
            if (k >= blades) {
                saberHistory_.erase(key);
                continue;
            }
            seen.push_back(key);
            const kotor::Vec3 base = toWorld(local[static_cast<std::size_t>(k) * 2u]);
            const kotor::Vec3 tip = toWorld(local[static_cast<std::size_t>(k) * 2u + 1u]);
            std::vector<SaberSample>& history = saberHistory_[key];
            if (!history.empty() && (clock < history.back().clock || kotor::length(base - history.back().base) > 1.5f)) {
                history.clear(); // a cut, a teleport or a clock reset: no trail across it
            }
            if (history.empty() || clock > history.back().clock + 1e-4f) {
                history.push_back({clock, base, tip});
            } else {
                history.back().base = base;
                history.back().tip = tip;
            }
            while (history.size() > 2u && history[1].clock < clock - kTrailSpan) {
                history.erase(history.begin());
            }
            // The line `age` seconds back, between the kept samples; the oldest kept one past them.
            const auto at = [&](float age) {
                const float when = clock - age;
                for (std::size_t i = history.size() - 1u; i > 0u; --i) {
                    const SaberSample& older = history[i - 1u];
                    const SaberSample& newer = history[i];
                    if (older.clock <= when) {
                        const float span = newer.clock - older.clock;
                        const float t = span > 1e-6f ? std::clamp((when - older.clock) / span, 0.0f, 1.0f) : 1.0f;
                        return std::make_pair(older.base + (newer.base - older.base) * t,
                                              older.tip + (newer.tip - older.tip) * t);
                    }
                }
                return std::make_pair(history.front().base, history.front().tip);
            };
            Draw draw;
            draw.colour = colour;
            draw.flicker = flicker;
            draw.phase = phase;
            draw.lines[0] = base;
            draw.lines[1] = tip;
            // The span the trail shows: kTrailSpan, cut where the blade has turned kTrailMaxSweep or its tip moved
            // kTrailMaxSmear (between the steps where that is crossed), so it stays a short smear behind the blade.
            float span = kTrailSpan;
            {
                const float length0 = kotor::length(tip - base);
                const kotor::Vec3 now = length0 > 1e-5f ? (tip - base) * (1.0f / length0) : kotor::Vec3{0.0f, 0.0f, 1.0f};
                constexpr int kSteps = 16;
                float previous = 0.0f;
                for (int step = 1; step <= kSteps; ++step) {
                    const float age = kTrailSpan * static_cast<float>(step) / static_cast<float>(kSteps);
                    const auto [b, t] = at(age);
                    const float lengthThen = kotor::length(t - b);
                    const float turn = lengthThen > 1e-5f
                        ? std::acos(std::clamp(kotor::dot((t - b) * (1.0f / lengthThen), now), -1.0f, 1.0f))
                        : 0.0f;
                    const float reach = std::max(turn / kTrailMaxSweep, kotor::length(t - tip) / kTrailMaxSmear);
                    if (reach > 1.0f) {
                        const float f = reach > previous ? (1.0f - previous) / (reach - previous) : 0.0f;
                        span = kTrailSpan * (static_cast<float>(step - 1) + f) / static_cast<float>(kSteps);
                        break;
                    }
                    previous = reach;
                }
            }
            for (int j = 1; j <= 3; ++j) {
                const auto [b, t] = at(span * static_cast<float>(j) / 3.0f);
                draw.lines[static_cast<std::size_t>(j) * 2u] = b;
                draw.lines[static_cast<std::size_t>(j) * 2u + 1u] = t;
            }
            if (std::fabs(clock - lastLog) > 2.0f) {
                lastLog = clock; // the blade's line now and then (capture authoring: end-on cameras)
                logInfo(concat("remaster saber: blade base ", base.x, ",", base.y, ",", base.z, " tip ", tip.x, ",", tip.y,
                               ",", tip.z, " colour ", colour.x, ",", colour.y, ",", colour.z, " emitter to hilt ",
                               kotor::length(base - toWorld(hiltLocal))));
            }
            // The box: along the blade, across its sweep (the tips' largest move off its line), and the third way.
            const float length = kotor::length(tip - base);
            const kotor::Vec3 u = length > 1e-5f ? (tip - base) * (1.0f / length) : kotor::Vec3{0.0f, 0.0f, 1.0f};
            kotor::Vec3 v{};
            float widest = 0.0f;
            for (std::size_t j = 2; j < draw.lines.size(); ++j) {
                const kotor::Vec3 off = draw.lines[j] - draw.lines[j % 2u];
                const kotor::Vec3 across = off - u * kotor::dot(off, u);
                const float size = kotor::length(across);
                if (size > widest) {
                    widest = size;
                    v = across * (1.0f / size);
                }
            }
            if (widest < 1e-3f) {
                v = kotor::cross(u, kotor::Vec3{0.0f, 0.0f, 1.0f});
                if (kotor::length(v) < 0.1f) {
                    v = kotor::cross(u, kotor::Vec3{1.0f, 0.0f, 0.0f});
                }
                v = kotor::normalize(v);
            }
            const kotor::Vec3 w = kotor::normalize(kotor::cross(u, v));
            const kotor::Vec3 axes[3] = {u, v, w};
            float low[3] = {1e9f, 1e9f, 1e9f};
            float high[3] = {-1e9f, -1e9f, -1e9f};
            for (const kotor::Vec3& p : draw.lines) {
                for (int a = 0; a < 3; ++a) {
                    const float t = kotor::dot(p - base, axes[a]);
                    low[a] = std::min(low[a], t - kBladeMargin);
                    high[a] = std::max(high[a], t + kBladeMargin);
                }
            }
            const auto corner = [&](int i) {
                return base + u * ((i & 1) != 0 ? high[0] : low[0]) + v * ((i & 2) != 0 ? high[1] : low[1])
                    + w * ((i & 4) != 0 ? high[2] : low[2]);
            };
            // Inside the box (with the near plane's reach): its far faces, no depth test.
            bool inside = true;
            for (int a = 0; a < 3; ++a) {
                const float t = kotor::dot(eye - base, axes[a]);
                inside = inside && t > low[a] - 0.1f && t < high[a] + 0.1f;
            }
            draw.inside = inside;
            draw.first = static_cast<std::uint32_t>(vertices.size());
            // The six faces: corner bits (axis a fixed low or high), each split in two triangles; kept when it faces
            // the eye (outside) or faces away (inside).
            for (int a = 0; a < 3 && vertices.size() + 36u <= kBladeSlotVertices; ++a) {
                for (int side = 0; side < 2; ++side) {
                    const int fixed = side != 0 ? (1 << a) : 0;
                    const int b1 = 1 << ((a + 1) % 3);
                    const int b2 = 1 << ((a + 2) % 3);
                    const kotor::Vec3 outward = side != 0 ? axes[a] : axes[a] * -1.0f;
                    const kotor::Vec3 p0 = corner(fixed);
                    const bool facing = kotor::dot(eye - p0, outward) > 0.0f;
                    if (facing == inside) {
                        continue;
                    }
                    const kotor::Vec3 p1 = corner(fixed | b1);
                    const kotor::Vec3 p2 = corner(fixed | b1 | b2);
                    const kotor::Vec3 p3 = corner(fixed | b2);
                    vertices.insert(vertices.end(), {bladeVertex(p0), bladeVertex(p1), bladeVertex(p2), bladeVertex(p0),
                                                     bladeVertex(p2), bladeVertex(p3)});
                }
            }
            draw.count = static_cast<std::uint32_t>(vertices.size()) - draw.first;
            if (draw.count > 0u) {
                draws.push_back(draw);
            }
        }
    }
    // Blades gone from the scene drop their history.
    for (auto it = saberHistory_.begin(); it != saberHistory_.end();) {
        it = std::find(seen.begin(), seen.end(), it->first) == seen.end() ? saberHistory_.erase(it) : std::next(it);
    }
    saberModelRows_.clear(); // filled again by next frame's blade draws
    if (draws.empty()) {
        return;
    }
    if (bladeBuffer_ == VK_NULL_HANDLE) {
        std::string error;
        const VkDeviceSize bytes = static_cast<VkDeviceSize>(kBladeSlots) * kBladeSlotVertices * sizeof(kotor::SceneVertex);
        if (!createBuffer(bytes, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, bladeBuffer_,
                          bladeMemory_, error)
            || vkMapMemory(device_, bladeMemory_, 0, VK_WHOLE_SIZE, 0, &bladeMapped_) != VK_SUCCESS) {
            logWarn(concat("remaster saber: blade buffer failed: ", error));
            destroySaberBlades();
            return;
        }
    }
    const VkDeviceSize sliceBytes = static_cast<VkDeviceSize>(kBladeSlotVertices) * sizeof(kotor::SceneVertex);
    const VkDeviceSize sliceOffset = sliceBytes * (bladeFrame_++ % kBladeSlots);
    std::memcpy(static_cast<char*>(bladeMapped_) + sliceOffset, vertices.data(), vertices.size() * sizeof(kotor::SceneVertex));

    const PushConstants saved = push;
    // The depth read-only around the volumes (the hook ends and resumes rendering, so before any binding).
    const VkDescriptorSet depthSet = depthReadHook_ && !msaaActive_ ? saberDepthSet() : VK_NULL_HANDLE;
    if (depthSet != VK_NULL_HANDLE) {
        depthReadHook_(commandBuffer, true);
    }
    const VkBuffer buffers[2] = {bladeBuffer_, bladeBuffer_};
    const VkDeviceSize offsets[2] = {sliceOffset, sliceOffset};
    const VkDeviceSize strides[2] = {sizeof(kotor::SceneVertex), 3u * sizeof(float)};
    vkCmdBindVertexBuffers2(commandBuffer, 0, 2, buffers, offsets, nullptr, strides);
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, energy_.additive);
    vkCmdSetCullMode(commandBuffer, VK_CULL_MODE_NONE);
    vkCmdSetDepthWriteEnable(commandBuffer, VK_FALSE);
    const VkDescriptorSet white = textures_.back().descriptor;
    const VkDescriptorSet sets[4] = {white, depthSet != VK_NULL_HANDLE ? depthSet : white, white, white};
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activeLayout(), 0, 4, sets, 0, nullptr);
    for (const Draw& draw : draws) {
        // The push layout of ENERGY_SABER (energy_common.glsl): the four lines in the model rows, the previous model
        // rows, uv and params; the radii in their w.
        const auto put = [](float* to, kotor::Vec3 p, float w) {
            to[0] = p.x;
            to[1] = p.y;
            to[2] = p.z;
            to[3] = w;
        };
        put(push.modelRows + 0, draw.lines[0], kBladeCore);
        put(push.modelRows + 4, draw.lines[1], kBladeGlow);
        put(push.modelRows + 8, draw.lines[2], kBladeHalo);
        put(push.viewProjection + 0, draw.lines[3], kBladeMargin);
        put(push.viewProjection + 4, draw.lines[4], 0.0f);
        put(push.viewProjection + 8, draw.lines[5], 0.0f);
        put(push.uv, draw.lines[6], 0.0f);
        put(push.params, draw.lines[7], 0.0f);
        push.viewProjection[12] = 1.0f; // motion: no motion of its own (energy.vert keeps the box where it is)
        push.viewProjection[13] = 2.0f;
        push.viewProjection[14] = 0.0f;
        push.viewProjection[15] = 0.0f;
        float* e = push.lightPositions;
        e[0] = draw.colour.x;
        e[1] = draw.colour.y;
        e[2] = draw.colour.z;
        e[3] = static_cast<float>(kotor::EnergyKind::Saber);
        e[4] = clock;
        e[5] = draw.flicker;
        e[6] = draw.phase;
        e[7] = trailKnob;
        e[8] = depthSet != VK_NULL_HANDLE ? 1.0f : 0.0f; // set 1 holds the scene depth
        e[9] = 1.0f;
        e[10] = coreKnob;
        e[11] = glowKnob;
        vkCmdSetDepthTestEnable(commandBuffer, draw.inside ? VK_FALSE : VK_TRUE);
        vkCmdPushConstants(commandBuffer, activeLayout(), VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                           sizeof(push), &push);
        vkCmdDraw(commandBuffer, draw.count, 1, draw.first, 0);
    }
    if (depthSet != VK_NULL_HANDLE) {
        depthReadHook_(commandBuffer, false);
    }
    push = saved;
}

} // namespace ke
