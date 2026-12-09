#include "render/SaberLights.h"

#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>
#include <string>
#include <unordered_map>

namespace ke {

namespace {

kotor::Vec3 brightestOne(kotor::Vec3 colour)
{
    const float top = std::max({colour.x, colour.y, colour.z});
    return top > 1e-4f ? colour * (1.0f / top) : kotor::Vec3{1.0f, 1.0f, 1.0f};
}

// The shipped blade textures are w_lsabre<colour>01 (w_lghtsbr_00n, w_dblsbr_00n, w_shortsbr_00n models).
kotor::Vec3 colourByName(std::string name)
{
    std::transform(name.begin(), name.end(), name.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    struct Named {
        const char* key;
        kotor::Vec3 colour;
    };
    static const Named table[] = {
        {"blue", {0.25f, 0.55f, 1.0f}}, {"red", {1.0f, 0.15f, 0.1f}},  {"gren", {0.3f, 1.0f, 0.25f}},
        {"yelo", {1.0f, 0.9f, 0.25f}},  {"purp", {0.75f, 0.3f, 1.0f}}, {"gold", {1.0f, 0.7f, 0.2f}},
        {"turq", {0.2f, 1.0f, 0.85f}},  {"orng", {1.0f, 0.5f, 0.1f}},  {"silv", {0.85f, 0.9f, 1.0f}},
    };
    for (const Named& named : table) {
        if (name.find(named.key) != std::string::npos) {
            return named.colour;
        }
    }
    return {0.6f, 0.8f, 1.0f};
}

// The principal axis of the points (power iteration on the covariance), from their centroid.
kotor::Vec3 principalAxis(const std::vector<kotor::Vec3>& points, kotor::Vec3 centre)
{
    float c[3][3]{};
    for (const kotor::Vec3& p : points) {
        const float d[3] = {p.x - centre.x, p.y - centre.y, p.z - centre.z};
        for (int i = 0; i < 3; ++i) {
            for (int j = 0; j < 3; ++j) {
                c[i][j] += d[i] * d[j];
            }
        }
    }
    // Start from the widest single axis, so a blade along a coordinate axis converges at once.
    kotor::Vec3 v = c[0][0] >= c[1][1] && c[0][0] >= c[2][2] ? kotor::Vec3{1.0f, 0.1f, 0.1f}
        : c[1][1] >= c[2][2]                                 ? kotor::Vec3{0.1f, 1.0f, 0.1f}
                                                             : kotor::Vec3{0.1f, 0.1f, 1.0f};
    for (int iteration = 0; iteration < 16; ++iteration) {
        const kotor::Vec3 next{c[0][0] * v.x + c[0][1] * v.y + c[0][2] * v.z,
                               c[1][0] * v.x + c[1][1] * v.y + c[1][2] * v.z,
                               c[2][0] * v.x + c[2][1] * v.y + c[2][2] * v.z};
        const float len = kotor::length(next);
        if (!(len > 1e-12f)) {
            break;
        }
        v = next * (1.0f / len);
    }
    return kotor::normalize(v);
}

// The power clip's share of a lit blade (00647130: powerup -> powered -> powerdown -> off).
float powerShare(const kotor::EntityMesh& mesh)
{
    const kotor::Mdl& model = *mesh.model;
    if (model.animationIndex("powered") < 0 || model.animationIndex("off") < 0) {
        return 0.0f;
    }
    const auto progress = [&] {
        const float duration = model.animationDuration(mesh.animation);
        return duration > 1e-4f ? std::clamp(mesh.animationTime / duration, 0.0f, 1.0f) : 1.0f;
    };
    if (mesh.animation == "powered") {
        return 1.0f;
    }
    if (mesh.animation == "powerup") {
        return progress();
    }
    if (mesh.animation == "powerdown") {
        return 1.0f - progress();
    }
    return 0.0f;
}

} // namespace

kotor::Vec3 saberBladeColour(const kotor::Texture& texture)
{
    static thread_local std::unordered_map<std::string, kotor::Vec3> cache;
    if (const auto found = cache.find(texture.name); found != cache.end()) {
        return found->second;
    }
    const kotor::Image& image = texture.image;
    double sum[3] = {0.0, 0.0, 0.0};
    double weight = 0.0;
    const std::size_t texels = static_cast<std::size_t>(std::max(image.width, 0)) * static_cast<std::size_t>(std::max(image.height, 0));
    if (image.rgba.size() >= texels * 4u) {
        for (std::size_t i = 0; i < texels; ++i) {
            const float r = image.rgba[i * 4u] / 255.0f;
            const float g = image.rgba[i * 4u + 1u] / 255.0f;
            const float b = image.rgba[i * 4u + 2u] / 255.0f;
            const float a = texture.hasAlpha ? image.rgba[i * 4u + 3u] / 255.0f : 1.0f;
            const float saturation = std::max({r, g, b}) - std::min({r, g, b});
            const double w = static_cast<double>(a) * saturation;
            sum[0] += r * w;
            sum[1] += g * w;
            sum[2] += b * w;
            weight += w;
        }
    }
    kotor::Vec3 colour = colourByName(texture.name);
    if (weight > 1e-3 * static_cast<double>(std::max<std::size_t>(texels, 1u))) {
        const kotor::Vec3 mean{static_cast<float>(sum[0] / weight), static_cast<float>(sum[1] / weight),
                               static_cast<float>(sum[2] / weight)};
        const float spread = std::max({mean.x, mean.y, mean.z}) - std::min({mean.x, mean.y, mean.z});
        if (spread > 0.1f) {
            colour = mean;
        }
    }
    colour = brightestOne(colour);
    cache.emplace(texture.name, colour);
    return colour;
}

void saberPointsAlong(const std::vector<kotor::Vec3>& positions, kotor::Vec3 colour, float scale, float clock,
                      float phase, std::vector<SaberBladeLight>& out, float flickerDepth)
{
    if (positions.size() < 3u || !(scale > 0.0f)) {
        return;
    }
    kotor::Vec3 centre{};
    for (const kotor::Vec3& p : positions) {
        centre = centre + p;
    }
    centre = centre * (1.0f / static_cast<float>(positions.size()));
    const kotor::Vec3 axis = principalAxis(positions, centre);
    float low = 0.0f;
    float high = 0.0f;
    for (const kotor::Vec3& p : positions) {
        const float t = kotor::dot(p - centre, axis);
        low = std::min(low, t);
        high = std::max(high, t);
    }
    const float length = high - low;
    if (!(length > 0.1f) || !std::isfinite(length)) {
        return; // the blade is out (the off clip folds it into the emitter)
    }
    const int points = std::clamp(static_cast<int>(std::lround(length / 0.3f)) + 1, 2, kSaberLightMaxPoints);
    const float flicker = saberFlicker(clock, phase, flickerDepth);
    const kotor::Vec3 each = colour * (kSaberLightStrength * scale * flicker / static_cast<float>(points));
    for (int i = 0; i < points; ++i) {
        SaberBladeLight light;
        light.position = centre + axis * (low + (static_cast<float>(i) + 0.5f) / static_cast<float>(points) * length);
        light.colour = each;
        light.radius = kSaberLightRadius;
        out.push_back(light);
    }
}

float saberFlicker(float clock, float phase, float depth)
{
    // A gentle flicker: two incommensurate waves, a few percent each.
    return 1.0f + depth * (0.05f * std::sin(clock * 23.0f + phase) + 0.03f * std::sin(clock * 37.7f + phase * 1.7f));
}

float saberPhase(std::uint64_t meshUid)
{
    return static_cast<float>(meshUid % 997u) * 0.37f;
}

float hologramFlicker(float clock, float seed)
{
    // energy.frag hologram(), without the glitch bursts (too short for a light to show).
    return 0.93f + 0.05f * std::sin(clock * 47.0f + seed) + 0.03f * std::sin(clock * 113.0f + seed * 3.0f);
}

std::vector<SaberBladeLight> hologramLights(const kotor::Scene& scene)
{
    std::vector<SaberBladeLight> out;
    const kotor::SceneLight* file = scene.sceneLight.get();
    if (file == nullptr || !file->scifi.enabled || !file->scifi.hologram.on || !(file->scifi.hologram.light > 0.0f)) {
        return out;
    }
    // The kinds, kept while the scene's textures and meshes stay the same.
    static thread_local const kotor::Scene* cachedScene = nullptr;
    static thread_local std::size_t cachedTextures = 0;
    static thread_local std::size_t cachedMeshes = 0;
    static thread_local std::vector<kotor::EnergyKind> kinds;
    if (cachedScene != &scene || cachedTextures != scene.textures.size() || cachedMeshes != scene.entityMeshes.size()) {
        kinds = kotor::classifySceneEnergy(scene, file->scifi, {});
        cachedScene = &scene;
        cachedTextures = scene.textures.size();
        cachedMeshes = scene.entityMeshes.size();
    }
    const float strength = 0.9f * file->scifi.hologram.light * file->scifi.hologram.intensity;
    for (const kotor::EntityMesh& mesh : scene.entityMeshes) {
        if (!mesh.model || !mesh.visible || mesh.attachHidden || mesh.entity >= scene.entities.size()) {
            continue;
        }
        const kotor::Entity& entity = scene.entities[mesh.entity];
        if (entity.dead && !entity.corpse()) {
            continue;
        }
        kotor::Vec3 sum{};
        std::size_t count = 0;
        std::uint32_t texture = UINT32_MAX;
        for (const kotor::TextureBatch& batch : mesh.batches) {
            if (batch.blend != kotor::BlendMode::Additive || batch.texture >= kinds.size()
                || kinds[batch.texture] != kotor::EnergyKind::Hologram) {
                continue;
            }
            texture = texture == UINT32_MAX ? batch.texture : texture;
            const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                          mesh.indices.size());
            for (std::size_t i = batch.firstIndex; i < end; ++i) {
                const std::uint32_t index = mesh.indices[i];
                if (index < mesh.vertices.size()) {
                    sum = sum + mesh.vertices[index].position;
                    ++count;
                }
            }
        }
        if (texture == UINT32_MAX || count == 0u) {
            continue;
        }
        const kotor::Vec3 p = sum * (1.0f / static_cast<float>(count));
        if (!std::isfinite(p.x) || !std::isfinite(p.y) || !std::isfinite(p.z)) {
            continue;
        }
        const float c = std::cos(entity.drawBearing());
        const float s = std::sin(entity.drawBearing());
        SaberBladeLight light;
        light.position = {entity.position.x + c * p.x - s * p.y, entity.position.y + s * p.x + c * p.y,
                          entity.position.z + p.z};
        const float flicker = hologramFlicker(scene.clock, static_cast<float>(mesh.uid % 61u) * 0.73f);
        light.colour = saberBladeColour(scene.textures[texture]) * (strength * flicker);
        light.radius = kHologramLightRadius;
        light.mesh = 0; // not a blade: the RT emissive pass keeps the hologram's own glow (VulkanRemaster litBlade)
        out.push_back(light);
    }
    return out;
}

std::vector<SaberBladeLight> saberBladeLights(const kotor::Scene& scene)
{
    std::vector<SaberBladeLight> out;
    static thread_local std::vector<kotor::Vec3> blade;
    // A scene's "scifi" block (lane holo) sets the flicker depth its blades' cores use: the light follows it.
    const kotor::SceneLight* file = scene.sceneLight.get();
    const float flickerDepth = file != nullptr && file->scifi.enabled && file->scifi.saber.on ? file->scifi.saber.flicker : 1.0f;
    for (const kotor::EntityMesh& mesh : scene.entityMeshes) {
        if (!mesh.attachModel || !mesh.model || !mesh.visible || mesh.attachHidden
            || mesh.entity >= scene.entities.size()) {
            continue;
        }
        const kotor::Entity& entity = scene.entities[mesh.entity];
        if (entity.dead && !entity.corpse()) {
            continue;
        }
        const float scale = powerShare(mesh);
        if (scale <= 0.0f) {
            continue;
        }
        // The blade: the item's additive batches (the hilt is opaque), placed as collectRayTracingInstances does.
        const float c = std::cos(entity.drawBearing());
        const float s = std::sin(entity.drawBearing());
        blade.clear();
        std::uint32_t texture = UINT32_MAX;
        for (const kotor::TextureBatch& batch : mesh.batches) {
            if (batch.blend != kotor::BlendMode::Additive) {
                continue;
            }
            if (texture == UINT32_MAX) {
                texture = batch.texture;
            }
            const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                          mesh.indices.size());
            for (std::size_t i = batch.firstIndex; i < end; ++i) {
                const std::uint32_t index = mesh.indices[i];
                if (index >= mesh.vertices.size()) {
                    continue;
                }
                const kotor::Vec3 p = mesh.vertices[index].position;
                if (!std::isfinite(p.x) || !std::isfinite(p.y) || !std::isfinite(p.z)) {
                    continue;
                }
                blade.push_back({entity.position.x + c * p.x - s * p.y, entity.position.y + s * p.x + c * p.y,
                                 entity.position.z + p.z});
            }
        }
        if (texture == UINT32_MAX) {
            continue;
        }
        const kotor::Vec3 colour = texture < scene.textures.size() ? saberBladeColour(scene.textures[texture])
                                                                   : kotor::Vec3{0.6f, 0.8f, 1.0f};
        const float phase = saberPhase(mesh.uid);
        const std::size_t first = out.size();
        saberPointsAlong(blade, colour, scale, scene.clock, phase, out, flickerDepth);
        for (std::size_t i = first; i < out.size(); ++i) {
            out[i].mesh = mesh.uid;
        }
    }
    return out;
}

} // namespace ke
