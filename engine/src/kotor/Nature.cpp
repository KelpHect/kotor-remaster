#include "kotor/Nature.h"

#include <algorithm>
#include <cmath>
#include <iterator>
#include <vector>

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

// A smooth value noise over the ground (0..1, about `cell` metres per feature): it breaks the regular rhythm of the
// blades around retail's (their height and how many stay), the same on every run and machine.
float groundHash(int x, int y)
{
    std::uint32_t h = static_cast<std::uint32_t>(x) * 374761393u + static_cast<std::uint32_t>(y) * 668265263u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return static_cast<float>((h ^ (h >> 16u)) & 0xffffffu) * (1.0f / 16777216.0f);
}

float groundNoise(float x, float y, float cell)
{
    const float fx = x / cell;
    const float fy = y / cell;
    const int ix = static_cast<int>(std::floor(fx));
    const int iy = static_cast<int>(std::floor(fy));
    float tx = fx - static_cast<float>(ix);
    float ty = fy - static_cast<float>(iy);
    tx = tx * tx * (3.0f - 2.0f * tx);
    ty = ty * ty * (3.0f - 2.0f * ty);
    const float a = groundHash(ix, iy) + (groundHash(ix + 1, iy) - groundHash(ix, iy)) * tx;
    const float b = groundHash(ix, iy + 1) + (groundHash(ix + 1, iy + 1) - groundHash(ix, iy + 1)) * tx;
    return a + (b - a) * ty;
}

// Two octaves: patches of about 7 m with 2.5 m detail.
float meadowNoise(float x, float y)
{
    return 0.65f * groundNoise(x, y, 7.0f) + 0.35f * groundNoise(x + 31.7f, y - 17.3f, 2.5f);
}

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

float natureGrassTurn(float random)
{
    const float scaled = random * 61.0f;
    return (scaled - std::floor(scaled)) * 6.2831853f;
}

float natureGrassShare(float distance, float nearDistance)
{
    return distance > nearDistance ? nearDistance / distance : 1.0f;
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
    // The ground cover takes what the cap leaves.
    float cover = std::clamp(settings.grassCover, 0.0f, 6.0f);
    cover = std::min(cover, std::max(static_cast<float>(kMaxNatureBlades) / static_cast<float>(retailBlades) - density, 0.0f));
    const float coverHeight = std::clamp(settings.grassCoverHeight, 0.1f, 1.0f);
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
        const float spread = std::clamp(1.2f / std::sqrt(perSquareMetre), 0.15f, 1.5f);
        batch.firstIndex = static_cast<std::uint32_t>(scene.indices.size());
        batch.blend = BlendMode::Opaque; // solid and alpha tested: writes depth and the motion FSR needs
        batch.alphaRef = 0.3f; // low: a thin blade magnified stays one stem, not a string of beads
        batch.natureGrass = true;
        batch.maxDistance = std::clamp(settings.grassDistance, 10.0f, 400.0f) + 2.6f;
        batch.showsBehind = true;
        batch.twoSided = false; // each blade is drawn both ways round instead (Nature.h)
        BladeRandom random;
        random.state = 0x9e3779b9u ^ static_cast<std::uint32_t>(b * 2654435761u);
        struct Blade {
            float random = 0.0f;
            SceneVertex corners[4];
        };
        std::vector<Blade> blades;
        blades.reserve(static_cast<std::size_t>(static_cast<float>(quads) * (density + cover + 2.0f)));
        for (std::uint32_t q = 0; q < quads; ++q) {
            const std::uint32_t at = scene.indices[firstIndex + q * 6u];
            if (static_cast<std::size_t>(at) + 4u > scene.vertices.size()) {
                continue;
            }
            const SceneVertex source[4] = {scene.vertices[at], scene.vertices[at + 1u], scene.vertices[at + 2u],
                                           scene.vertices[at + 3u]};
            const Vec3 base = (source[0].position + source[1].position) * 0.5f;
            const float width = length(source[1].position - source[0].position);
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
            int covers = static_cast<int>(cover);
            if (random.unit() < cover - static_cast<float>(covers)) {
                ++covers;
            }
            for (int k = 0; k < copies + covers; ++k) {
                const bool isCover = k >= copies;
                Vec3 at0 = base;
                float top = retailTop;
                if (k > 0) {
                    const float angle = random.unit() * 6.2831853f;
                    // The cover spreads evenly a little wider (it fills the ground between the tufts).
                    const float reach = isCover ? std::min(spread * 1.8f, 2.2f) : spread;
                    const float radius = reach * std::sqrt(random.unit());
                    const float dx = std::cos(angle) * radius;
                    const float dy = std::sin(angle) * radius;
                    // On the retail blade's ground plane.
                    at0 = {base.x + dx, base.y + dy, base.z - (ground.x * dx + ground.y * dy) / ground.z};
                    top = 0.8f + 0.4f * random.unit();
                } else {
                    random.unit();
                }
                const float patch = meadowNoise(at0.x, at0.y);
                if (isCover) {
                    top *= coverHeight * (0.75f + 0.5f * patch);
                } else {
                    // Tall tufts in patches: taller where the noise is high, and the extra ones thin out where it is
                    // low (the cover holds the ground there), so no regular clump rhythm shows.
                    top *= 0.65f + 0.7f * patch;
                    if (k > 1 && random.unit() > 0.35f + 0.9f * patch) {
                        continue;
                    }
                }
                top *= std::clamp(settings.grassHeight, 0.25f, 4.0f);
                Blade blade;
                blade.random = random.unit();
                // The yaw follows from the random (nature_wind.glsl natureGrassShape widens the blade along it).
                const float turn = natureGrassTurn(blade.random);
                const Vec3 direction{std::cos(turn), std::sin(turn), 0.0f};
                const float half = width * (isCover ? 0.8f : 0.5f);
                const float rise = height * top;
                const auto corner = [&](int c, Vec3 position, float fraction, float side) {
                    SceneVertex vertex = source[c];
                    vertex.position = position;
                    vertex.normal = {ground.x, ground.y, side * half};
                    vertex.selfIllum = {fraction, blade.random, rise};
                    vertex.alpha = 1.0f;
                    blade.corners[c] = vertex;
                };
                corner(0, at0 - direction * half, 0.0f, -1.0f);
                corner(1, at0 + direction * half, 0.0f, 1.0f);
                corner(2, at0 + direction * (half * top) + Vec3{0.0f, 0.0f, rise}, 1.0f, 1.0f);
                corner(3, at0 - direction * (half * top) + Vec3{0.0f, 0.0f, rise}, 1.0f, -1.0f);
                blades.push_back(blade);
            }
        }
        std::stable_sort(blades.begin(), blades.end(),
                         [](const Blade& a, const Blade& c) { return a.random < c.random; });
        // The bin's bounds from its blades (a retail bin's faces may reach far past its 2.6 m cell), plus the
        // distance LOD's widening (3.5 x a half width), for the CPU's view culling (VulkanScene::natureGrassIndices).
        if (!blades.empty()) {
            Vec3 low = blades.front().corners[0].position;
            Vec3 high = low;
            float widest = 0.0f;
            for (const Blade& blade : blades) {
                for (const SceneVertex& v : blade.corners) {
                    low = {std::min(low.x, v.position.x), std::min(low.y, v.position.y), std::min(low.z, v.position.z)};
                    high = {std::max(high.x, v.position.x), std::max(high.y, v.position.y), std::max(high.z, v.position.z)};
                    widest = std::max(widest, std::fabs(v.normal.z));
                }
            }
            batch.center = (low + high) * 0.5f;
            batch.natureRadius = length(high - low) * 0.5f + 3.5f * widest;
        }
        for (const Blade& blade : blades) {
            const std::uint32_t first = static_cast<std::uint32_t>(scene.vertices.size());
            scene.vertices.insert(scene.vertices.end(), std::begin(blade.corners), std::end(blade.corners));
            for (const std::uint32_t index : {0u, 1u, 2u, 0u, 2u, 3u, 0u, 2u, 1u, 0u, 3u, 2u}) {
                scene.indices.push_back(first + index);
            }
            ++built;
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
