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
        if (drawingMesh_ != nullptr) {
            // The ribbon places the blade's model-space line as this draw does (drawSaberRibbons).
            std::array<float, 12>& rows = saberModelRows_[uid];
            std::memcpy(rows.data(), push.modelRows, sizeof(push.modelRows));
        }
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

namespace ke {

namespace {

constexpr float kEnergySaberRibbon = 5.0f;      // energy_common.glsl ENERGY_SABER_RIBBON
constexpr float kRibbonSpan = 0.12f;          // seconds of the blade's path the ribbon keeps
constexpr float kRibbonInner = 0.25f;         // the ribbon starts this far up the blade (the hilt end barely moves)
constexpr float kBladeHalfWidth = 0.05f;      // the drawn blade's glow, metres either side of its line
constexpr int kRibbonSubdivisions = 4;        // Catmull-Rom steps between two samples, so the arc stays curved
constexpr std::uint32_t kRibbonSlots = 4u;    // frames in flight the host ring covers
constexpr std::uint32_t kRibbonSlotVertices = 16384u;

float smooth01(float edge0, float edge1, float x)
{
    const float t = std::clamp((x - edge0) / (edge1 - edge0), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}

kotor::Vec3 catmullRom(kotor::Vec3 p0, kotor::Vec3 p1, kotor::Vec3 p2, kotor::Vec3 p3, float t)
{
    const float t2 = t * t;
    const float t3 = t2 * t;
    return (p1 * 2.0f + (p2 - p0) * t + (p0 * 2.0f - p1 * 5.0f + p2 * 4.0f - p3) * t2 + (p1 * 3.0f - p0 - p2 * 3.0f + p3) * t3)
        * 0.5f;
}

// The blade's line as this frame draws it, in the mesh's space: the principal axis through the saber batches'
// vertices (retail's sweep runs 12 ms back and 12 ms ahead of the blade, so the cloud is centred on it), its ends the
// cloud's extent along that axis; the end nearer the hilt (the mesh's opaque batches) is the base.
bool bladeLine(const kotor::EntityMesh& mesh, const std::vector<kotor::EnergyKind>& kinds, kotor::Vec3& base,
               kotor::Vec3& tip)
{
    std::vector<kotor::Vec3> blade;
    kotor::Vec3 hilt{};
    std::size_t hiltCount = 0;
    for (const kotor::TextureBatch& batch : mesh.batches) {
        const bool saber = batch.texture < kinds.size() && kinds[batch.texture] == kotor::EnergyKind::Saber;
        const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                      mesh.indices.size());
        for (std::size_t i = batch.firstIndex; i < end; ++i) {
            const std::uint32_t index = mesh.indices[i];
            const std::size_t corner = (i - batch.firstIndex) % 3u;
            const std::size_t face = i - corner;
            if (index >= mesh.vertices.size()
                || (face + 2u < end && mesh.indices[face] == mesh.indices[face + 1u]
                    && mesh.indices[face] == mesh.indices[face + 2u])) {
                continue; // the blade's unused (degenerate) faces
            }
            const kotor::Vec3 p = mesh.vertices[index].position;
            if (!std::isfinite(p.x) || !std::isfinite(p.y) || !std::isfinite(p.z)) {
                continue;
            }
            if (saber) {
                blade.push_back(p);
            } else if (batch.blend == kotor::BlendMode::Opaque) {
                hilt = hilt + p;
                ++hiltCount;
            }
        }
    }
    if (blade.size() < 3u || hiltCount == 0u) {
        return false;
    }
    hilt = hilt * (1.0f / static_cast<float>(hiltCount));
    kotor::Vec3 centre{};
    for (const kotor::Vec3& p : blade) {
        centre = centre + p;
    }
    centre = centre * (1.0f / static_cast<float>(blade.size()));
    // The axis: from the centre toward the farthest point, refined by power iteration on the covariance.
    float c[3][3]{};
    for (const kotor::Vec3& p : blade) {
        const float d[3] = {p.x - centre.x, p.y - centre.y, p.z - centre.z};
        for (int i = 0; i < 3; ++i) {
            for (int j = 0; j < 3; ++j) {
                c[i][j] += d[i] * d[j];
            }
        }
    }
    kotor::Vec3 axis = centre - hilt;
    if (!(kotor::length(axis) > 1e-5f)) {
        axis = {0.0f, 0.0f, 1.0f};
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
    float low = 0.0f;
    float high = 0.0f;
    for (const kotor::Vec3& p : blade) {
        const float t = kotor::dot(p - centre, axis);
        low = std::min(low, t);
        high = std::max(high, t);
    }
    base = centre + axis * low;
    tip = centre + axis * high;
    if (kotor::length(tip - hilt) < kotor::length(base - hilt)) {
        std::swap(base, tip);
    }
    return true;
}

kotor::SceneVertex ribbonVertex(kotor::Vec3 at, float u, float v, float along, float weight)
{
    kotor::SceneVertex vertex;
    vertex.position = at;
    vertex.normal = {0.0f, 0.0f, 1.0f};
    vertex.uv = {u, v};
    vertex.uv1 = {along, 0.0f};
    vertex.selfIllum = {1.0f, 1.0f, 1.0f};
    vertex.alpha = weight;
    return vertex;
}

} // namespace

void VulkanScene::destroySaberRibbons()
{
    saberHistory_.clear();
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (ribbonMapped_ != nullptr) {
        vkUnmapMemory(device_, ribbonMemory_);
        ribbonMapped_ = nullptr;
    }
    if (ribbonBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, ribbonBuffer_, nullptr);
        ribbonBuffer_ = VK_NULL_HANDLE;
    }
    if (ribbonMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, ribbonMemory_, nullptr);
        ribbonMemory_ = VK_NULL_HANDLE;
    }
}

// The saber ribbon: for each lit blade, its world line (bladeLine, placed by the model rows its own draw used this
// frame) over the last kRibbonSpan seconds, drawn as one curved ribbon from a quarter up the blade to its tip,
// bright at the tip and fading along the arc (energy.frag saberRibbon). While the blade truly swings
// (saberSweepMetres) the blade itself is drawn here as a camera-facing strip with its core and glow, and retail's
// sweep fades out (energy.frag saber()), so a swing is a blade and a ribbon, never a fan.
void VulkanScene::drawSaberRibbons(VkCommandBuffer commandBuffer, PushConstants& push)
{
    const kotor::SceneLight* file = scene_ != nullptr ? scene_->sceneLight.get() : nullptr;
    if (file == nullptr || !file->scifi.enabled || !file->scifi.saber.on || energy_.additive == VK_NULL_HANDLE
        || textures_.empty()) {
        return;
    }
    const float clock = scene_->clock;
    const kotor::Vec3 eye{push.eye[0], push.eye[1], push.eye[2]};
    std::unordered_map<std::uint64_t, const kotor::EntityMesh*> withTrails;
    for (const kotor::EntityMesh& mesh : scene_->entityMeshes) {
        if (!mesh.saberTrails.empty()) {
            withTrails.emplace(mesh.uid, &mesh);
        }
    }
    struct Draw {
        std::uint32_t first = 0;
        std::uint32_t count = 0;
        kotor::Vec3 colour;
        float flicker = 1.0f;
    };
    std::vector<Draw> draws;
    std::vector<kotor::SceneVertex> vertices;
    std::vector<std::uint64_t> seen;
    for (const GpuMesh& gpu : meshes_) {
        const auto found = withTrails.find(gpu.uid);
        if (found == withTrails.end() || !gpu.visible) {
            continue;
        }
        kotor::Vec3 colour{-1.0f, 0.0f, 0.0f};
        for (const kotor::TextureBatch& batch : gpu.batches) {
            if (batch.texture < energyKinds_.size() && energyKinds_[batch.texture] == kotor::EnergyKind::Saber) {
                colour = energyColours_[batch.texture];
                break;
            }
        }
        if (colour.x < 0.0f) {
            continue;
        }
        const auto placed = saberModelRows_.find(gpu.uid);
        if (placed == saberModelRows_.end()) {
            continue; // not drawn this frame
        }
        const std::array<float, 12>& m = placed->second;
        const auto toWorld = [&](kotor::Vec3 p) {
            return kotor::Vec3{m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3], m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
                               m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11]};
        };
        const float swing = smooth01(0.06f, 0.2f, saberSweepMetres(*scene_, gpu.uid));
        const float flicker = saberFlicker(clock, saberPhase(gpu.uid), file->scifi.saber.flicker);
        {
            const std::uint64_t key = gpu.uid;
            kotor::Vec3 lineBase;
            kotor::Vec3 lineTip;
            const bool lit = bladeLine(*found->second, energyKinds_, lineBase, lineTip);
            seen.push_back(key);
            std::vector<SaberRibbonSample>& history = saberHistory_[key];
            const kotor::Vec3 bladeBase = toWorld(lineBase);
            const kotor::Vec3 bladeTip = toWorld(lineTip);
            const float length = kotor::length(bladeTip - bladeBase);
            if (!lit || !(length > 0.2f) || !std::isfinite(length)) {
                history.clear(); // the blade is out (off clip) or never posed
                continue;
            }
            if (!history.empty() && (clock < history.back().clock
                                     || kotor::length(bladeBase - history.back().base) > 1.5f)) {
                history.clear(); // a cut, a teleport or a clock reset: no ribbon across it
            }
            if (history.empty() || clock > history.back().clock + 1e-4f) {
                history.push_back({clock, bladeBase, bladeTip});
            } else {
                history.back().base = bladeBase;
                history.back().tip = bladeTip;
            }
            while (history.size() > 2u && history[1].clock < clock - kRibbonSpan) {
                history.erase(history.begin());
            }
            const std::uint32_t first = static_cast<std::uint32_t>(vertices.size());
            // The ribbon, newest row first: rows along the Catmull-Rom curve through the samples.
            if (history.size() >= 2u) {
                struct Row {
                    kotor::Vec3 inner;
                    kotor::Vec3 outer;
                    float age;
                };
                std::vector<Row> rows;
                const int n = static_cast<int>(history.size());
                const auto at = [&](int i) { return history[static_cast<std::size_t>(std::clamp(i, 0, n - 1))]; };
                for (int i = n - 1; i > 0; --i) {
                    const SaberRibbonSample s0 = at(i + 1);
                    const SaberRibbonSample s1 = at(i);
                    const SaberRibbonSample s2 = at(i - 1);
                    const SaberRibbonSample s3 = at(i - 2);
                    for (int k = 0; k < kRibbonSubdivisions; ++k) {
                        const float t = static_cast<float>(k) / static_cast<float>(kRibbonSubdivisions);
                        const kotor::Vec3 base = catmullRom(s0.base, s1.base, s2.base, s3.base, t);
                        const kotor::Vec3 tip = catmullRom(s0.tip, s1.tip, s2.tip, s3.tip, t);
                        const float when = s1.clock + (s2.clock - s1.clock) * t;
                        rows.push_back({base + (tip - base) * kRibbonInner, tip, (clock - when) / kRibbonSpan});
                    }
                }
                const SaberRibbonSample last = history.back();
                rows.push_back({last.base + (last.tip - last.base) * kRibbonInner, last.tip, 0.0f});
                std::reverse(rows.begin(), rows.end()); // newest first
                for (std::size_t r = 0; r + 1 < rows.size() && vertices.size() + 6u <= kRibbonSlotVertices; ++r) {
                    const Row& a = rows[r];
                    const Row& c = rows[r + 1];
                    if (a.age >= 1.0f) {
                        break;
                    }
                    const kotor::SceneVertex ai = ribbonVertex(a.inner, 0.0f, a.age, 0.0f, 1.0f);
                    const kotor::SceneVertex ao = ribbonVertex(a.outer, 1.0f, a.age, 0.0f, 1.0f);
                    const kotor::SceneVertex ci = ribbonVertex(c.inner, 0.0f, std::min(c.age, 1.0f), 0.0f, 1.0f);
                    const kotor::SceneVertex co = ribbonVertex(c.outer, 1.0f, std::min(c.age, 1.0f), 0.0f, 1.0f);
                    vertices.insert(vertices.end(), {ai, ao, co, ai, co, ci});
                }
            }
            // The blade itself while it swings: a strip facing the camera along its line.
            if (swing > 0.0f && vertices.size() + 6u <= kRibbonSlotVertices) {
                const kotor::Vec3 base = bladeBase;
                const kotor::Vec3 tip = bladeTip;
                const kotor::Vec3 mid = (base + tip) * 0.5f;
                kotor::Vec3 side = kotor::cross(tip - base, eye - mid);
                const float sideLength = kotor::length(side);
                if (sideLength > 1e-6f) {
                    side = side * (kBladeHalfWidth / sideLength);
                    const kotor::Vec3 axis = (tip - base) * (1.0f / length);
                    const kotor::Vec3 end = tip + axis * (kBladeHalfWidth * 0.5f);
                    const kotor::SceneVertex b0 = ribbonVertex(base - side, -1.0f, -1.0f, 0.0f, swing);
                    const kotor::SceneVertex b1 = ribbonVertex(base + side, 1.0f, -1.0f, 0.0f, swing);
                    const kotor::SceneVertex t0 = ribbonVertex(end - side, -1.0f, -1.0f, 1.0f, swing);
                    const kotor::SceneVertex t1 = ribbonVertex(end + side, 1.0f, -1.0f, 1.0f, swing);
                    vertices.insert(vertices.end(), {b0, b1, t1, b0, t1, t0});
                }
            }
            const std::uint32_t count = static_cast<std::uint32_t>(vertices.size()) - first;
            if (count > 0u) {
                draws.push_back({first, count, colour, flicker});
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
    if (ribbonBuffer_ == VK_NULL_HANDLE) {
        std::string error;
        const VkDeviceSize bytes = static_cast<VkDeviceSize>(kRibbonSlots) * kRibbonSlotVertices * sizeof(kotor::SceneVertex);
        if (!createBuffer(bytes, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, ribbonBuffer_,
                          ribbonMemory_, error)
            || vkMapMemory(device_, ribbonMemory_, 0, VK_WHOLE_SIZE, 0, &ribbonMapped_) != VK_SUCCESS) {
            logWarn(concat("remaster scifi: saber ribbon buffer failed: ", error));
            destroySaberRibbons();
            return;
        }
    }
    const VkDeviceSize sliceBytes = static_cast<VkDeviceSize>(kRibbonSlotVertices) * sizeof(kotor::SceneVertex);
    const VkDeviceSize sliceOffset = sliceBytes * (ribbonFrame_++ % kRibbonSlots);
    std::memcpy(static_cast<char*>(ribbonMapped_) + sliceOffset, vertices.data(), vertices.size() * sizeof(kotor::SceneVertex));

    const PushConstants saved = push;
    const float identity[12] = {1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f};
    std::memcpy(push.modelRows, identity, sizeof(identity));
    std::memcpy(push.viewProjection, identity, sizeof(identity));
    push.viewProjection[12] = 1.0f; // binding 1 read as a velocity, times 0 s: no motion of its own
    push.viewProjection[13] = 2.0f;
    push.viewProjection[14] = 0.0f;
    push.viewProjection[15] = 0.0f;
    push.uv[0] = 1.0f;
    push.uv[1] = 1.0f;
    push.uv[2] = 0.0f;
    push.uv[3] = 0.0f;
    const VkBuffer buffers[2] = {ribbonBuffer_, ribbonBuffer_};
    const VkDeviceSize offsets[2] = {sliceOffset, sliceOffset};
    const VkDeviceSize strides[2] = {sizeof(kotor::SceneVertex), 3u * sizeof(float)};
    vkCmdBindVertexBuffers2(commandBuffer, 0, 2, buffers, offsets, nullptr, strides);
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, energy_.additive);
    vkCmdSetCullMode(commandBuffer, VK_CULL_MODE_NONE);
    vkCmdSetDepthWriteEnable(commandBuffer, VK_FALSE);
    vkCmdSetDepthTestEnable(commandBuffer, VK_TRUE);
    const VkDescriptorSet white = textures_.back().descriptor;
    const VkDescriptorSet sets[4] = {white, white, white, white};
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activeLayout(), 0, 4, sets, 0, nullptr);
    const kotor::SciFiSettings& settings = file->scifi;
    for (const Draw& draw : draws) {
        float* e = push.lightPositions;
        e[0] = draw.colour.x;
        e[1] = draw.colour.y;
        e[2] = draw.colour.z;
        e[3] = kEnergySaberRibbon;
        e[4] = clock;
        e[5] = draw.flicker;
        e[6] = 0.0f;
        e[7] = settings.saber.trail;
        e[8] = 0.0f;
        e[9] = 1.0f;
        e[10] = settings.saber.core;
        e[11] = settings.saber.glow;
        vkCmdPushConstants(commandBuffer, activeLayout(), VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                           sizeof(push), &push);
        vkCmdDraw(commandBuffer, draw.count, 1, draw.first, 0);
    }
    push = saved;
}

} // namespace ke
