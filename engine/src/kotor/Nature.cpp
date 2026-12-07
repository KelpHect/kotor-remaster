#include "kotor/Nature.h"

#include <algorithm>
#include <cmath>

namespace ke::kotor {

namespace {

bool hasToken(const std::string& name, std::initializer_list<const char*> tokens)
{
    return std::any_of(tokens.begin(), tokens.end(),
                       [&](const char* token) { return name.find(token) != std::string::npos; });
}

// A small deterministic generator (the blades are the same on every run and every machine).
struct BladeRandom {
    std::uint32_t state = 1u;
    float unit()
    {
        state = state * 1664525u + 1013904223u;
        return static_cast<float>(state >> 8u) * (1.0f / 16777216.0f);
    }
};

// Blades the dense grass may hold in all (about 290 bytes each on the GPU): the density drops to fit.
constexpr std::size_t kMaxNatureBlades = 900000u;

} // namespace

const char* natureSwayName(NatureSway sway)
{
    switch (sway) {
    case NatureSway::None:
        return "none";
    case NatureSway::Rooted:
        return "rooted";
    case NatureSway::Hanging:
        return "hanging";
    case NatureSway::Grass:
        return "grass";
    }
    return "none";
}

NatureWind natureWind(const NatureSettings& settings, const Scene& scene)
{
    NatureWind wind;
    constexpr float kRadians = 3.14159265358979323846f / 180.0f;
    const float azimuth = settings.windAzimuth * kRadians;
    wind.direction = {std::sin(azimuth), std::cos(azimuth)};
    // Retail's WindPower sets the grass wind's length to 0, 1 or 2 (Material.cpp addGrass, 00605260).
    const float retail = length(scene.grassField.wind);
    wind.strength = settings.windStrength.value_or(0.35f + 0.35f * std::min(retail, 2.0f));
    return wind;
}

NatureTextureRule natureRuleOfName(const std::string& lowerName)
{
    NatureTextureRule rule;
    if (hasToken(lowerName, {"vine", "ivy", "hang", "liana", "creep", "moss"})) {
        rule.sway = NatureSway::Hanging;
    }
    if (hasToken(lowerName, {"palm", "frond"})) {
        rule.flex = 1.8f;
    }
    if (hasToken(lowerName, {"grass", "fern", "weed", "flower"})) {
        rule.flex = 1.4f;
    }
    return rule;
}

std::size_t buildNatureGrass(Scene& scene, const NatureSettings& settings)
{
    GrassField& field = scene.grassField;
    if (!settings.grass || field.bins.empty()) {
        return 0;
    }
    const auto isRetailGrass = [](const TextureBatch& batch) {
        return batch.maxDistance > 0.0f && !batch.natureGrass && batch.indexCount >= 6u;
    };
    std::size_t retailBlades = 0;
    for (const TextureBatch& batch : scene.batches) {
        if (isRetailGrass(batch)) {
            retailBlades += batch.indexCount / 6u;
        }
    }
    if (retailBlades == 0) {
        return 0;
    }
    float density = std::clamp(settings.grassDensity, 1.0f, 8.0f);
    density = std::min(density, static_cast<float>(kMaxNatureBlades) / static_cast<float>(retailBlades));
    density = std::max(density, 1.0f);
    // The blades keep their batch's lightmap and room; quads of four vertices from a multiple of four.
    while (scene.vertices.size() % 4u != 0u) {
        scene.vertices.push_back(SceneVertex{});
    }
    std::size_t built = 0;
    const std::size_t batchCount = scene.batches.size();
    for (std::size_t b = 0; b < batchCount; ++b) {
        if (!isRetailGrass(scene.batches[b])) {
            continue;
        }
        TextureBatch batch = scene.batches[b];
        const std::uint32_t firstIndex = batch.firstIndex;
        const std::uint32_t quads = batch.indexCount / 6u;
        // A retail bin is a 2.6 m cell (InitGrassBins 00456e00): the blades per square metre give the spacing,
        // and the new blades scatter within about one spacing of their retail blade.
        const float perSquareMetre = std::max(static_cast<float>(quads) / (2.6f * 2.6f), 0.25f);
        const float spread = std::clamp(0.8f / std::sqrt(perSquareMetre), 0.15f, 1.2f);
        batch.firstIndex = static_cast<std::uint32_t>(scene.indices.size());
        batch.blend = BlendMode::Opaque; // solid and alpha tested: writes depth and the motion FSR needs
        batch.alphaRef = 0.45f;
        batch.twoSided = true;
        batch.natureGrass = true;
        batch.maxDistance = std::clamp(settings.grassDistance, 10.0f, 200.0f) + 2.6f;
        batch.showsBehind = true;
        BladeRandom random;
        random.state = 0x9e3779b9u ^ static_cast<std::uint32_t>(b * 2654435761u);
        for (std::uint32_t q = 0; q < quads; ++q) {
            const std::uint32_t at = scene.indices[firstIndex + q * 6u];
            if (static_cast<std::size_t>(at) + 4u > scene.vertices.size()) {
                continue;
            }
            const SceneVertex source[4] = {scene.vertices[at], scene.vertices[at + 1u], scene.vertices[at + 2u],
                                           scene.vertices[at + 3u]};
            const Vec3 base = (source[0].position + source[1].position) * 0.5f;
            const Vec3 across = source[1].position - source[0].position;
            const float width = length(across);
            const float height = width; // retail's blade is Grass_QuadSize wide and high (addGrass)
            if (width <= 1e-4f) {
                continue;
            }
            const float retailTop = (source[3].position.z - source[0].position.z) / height;
            Vec3 ground = source[0].normal;
            if (ground.z < 0.3f) {
                ground = {0.0f, 0.0f, 1.0f};
            }
            int copies = static_cast<int>(density);
            if (random.unit() < density - static_cast<float>(copies)) {
                ++copies;
            }
            for (int k = 0; k < copies; ++k) {
                Vec3 at0 = base;
                Vec3 direction = across * (1.0f / width);
                float top = retailTop;
                if (k > 0) {
                    const float angle = random.unit() * 6.2831853f;
                    const float radius = spread * std::sqrt(random.unit());
                    const float dx = std::cos(angle) * radius;
                    const float dy = std::sin(angle) * radius;
                    // On the retail blade's ground plane.
                    at0 = {base.x + dx, base.y + dy, base.z - (ground.x * dx + ground.y * dy) / ground.z};
                    const float turn = random.unit() * 6.2831853f;
                    direction = {std::cos(turn), std::sin(turn), 0.0f};
                    top = 0.8f + 0.4f * random.unit();
                } else {
                    random.unit();
                }
                top *= std::clamp(settings.grassHeight, 0.25f, 4.0f);
                const float bladeRandom = random.unit();
                const float half = width * 0.5f;
                const float rise = height * top;
                const std::uint32_t first = static_cast<std::uint32_t>(scene.vertices.size());
                const auto push = [&](int corner, Vec3 position, float fraction) {
                    SceneVertex vertex = source[corner];
                    vertex.position = position;
                    vertex.normal = ground;
                    vertex.selfIllum = {fraction, bladeRandom, rise};
                    vertex.alpha = 1.0f;
                    scene.vertices.push_back(vertex);
                };
                push(0, at0 - direction * half, 0.0f);
                push(1, at0 + direction * half, 0.0f);
                push(2, at0 + direction * (half * top) + Vec3{0.0f, 0.0f, rise}, 1.0f);
                push(3, at0 - direction * (half * top) + Vec3{0.0f, 0.0f, rise}, 1.0f);
                for (const std::uint32_t index : {0u, 1u, 2u, 0u, 2u, 3u}) {
                    scene.indices.push_back(first + index);
                }
                ++built;
            }
        }
        batch.indexCount = static_cast<std::uint32_t>(scene.indices.size()) - batch.firstIndex;
        scene.batches[b].indexCount = 0; // the retail blades give way to the dense ones
        if (batch.indexCount > 0) {
            scene.batches.push_back(batch);
        }
    }
    // The GPU sways the blades now (nature_wind.glsl): retail's CPU sway (stepGrassWind) has nothing left to move.
    field.bins.clear();
    return built;
}

} // namespace ke::kotor
