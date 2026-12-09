#include "kotor/ParticleVfx.h"

#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstddef>
#include <string>
#include <vector>

namespace ke::kotor {

namespace {

// Emitter controller ids (kotor/Particles.cpp).
constexpr std::int32_t kSizeStart = 144;
constexpr std::int32_t kColorStart = 392;
constexpr std::int32_t kColorMid = 284;

std::string lower(std::string_view text)
{
    std::string out(text);
    for (char& c : out) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return out;
}

bool hasAny(const std::string& name, std::initializer_list<std::string_view> words)
{
    for (const std::string_view word : words) {
        if (name.find(word) != std::string::npos) {
            return true;
        }
    }
    return false;
}

float hash01(std::uint32_t x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return static_cast<float>(x & 0xffffffu) / 16777216.0f;
}

// A soft flicker in 0.75..1.15: two incommensurate sines and a hashed step every 70 ms.
float flicker(float clock, float phase)
{
    const float slow = std::sin(clock * 7.3f + phase * 6.2831853f) * 0.08f;
    const float fast = std::sin(clock * 17.9f + phase * 11.0f) * 0.05f;
    const auto step = static_cast<std::uint32_t>(clock * 14.0f) + static_cast<std::uint32_t>(phase * 1000.0f);
    const float jitter = (hash01(step) - 0.5f) * 0.12f;
    return std::clamp(0.95f + slow + fast + jitter, 0.75f, 1.15f);
}

} // namespace

BlendMode emitterBlend(const std::string& blend)
{
    const std::string name = lower(blend);
    if (name == "normal") {
        return BlendMode::Alpha;
    }
    if (name == "punchthrough" || name == "punch-through") {
        return BlendMode::Opaque;
    }
    return BlendMode::Additive;
}

ParticleLook particleLook(std::string_view textureName, BlendMode blend)
{
    const std::string name = lower(textureName);
    ParticleLook look;
    const bool smoky = hasAny(name, {"smok", "steam", "dust", "mist", "cloud", "fog", "vapo", "haze", "sand", "dirt",
                                     "debris", "ash", "gas"});
    const bool fiery = hasAny(name, {"fire", "flam", "burn", "ember", "torch", "blaze", "plasma", "expl", "lava",
                                     "inferno", "heat"});
    const bool sparky = hasAny(name, {"spark", "spk"});
    if (blend == BlendMode::Additive) {
        if (sparky) {
            look.kind = ParticleKind::Spark;
        } else if (fiery) {
            look.kind = ParticleKind::Fire;
        } else if (smoky) {
            // Additive steam and dust (bright vapour): billowing, not lit (it is light).
            look.kind = ParticleKind::Smoke;
            look.billow = true;
            return look;
        } else {
            look.kind = ParticleKind::Glow;
        }
        look.emissive = true;
        look.billow = look.kind == ParticleKind::Fire;
        return look;
    }
    // Alpha blended (and punch-through) sprites: matter, lit by the scene.
    if (fiery && !smoky) {
        // A blended flame card: emissive, as an additive one.
        look.kind = ParticleKind::Fire;
        look.emissive = true;
        look.billow = true;
        return look;
    }
    if (sparky) {
        look.kind = ParticleKind::Spark;
        look.emissive = true;
        return look;
    }
    look.kind = smoky ? ParticleKind::Smoke : ParticleKind::Other;
    look.lit = blend == BlendMode::Alpha;
    look.billow = smoky;
    return look;
}

std::vector<ParticleEmitterSummary> summariseEmitters(const Scene& scene)
{
    std::vector<ParticleEmitterSummary> out;
    for (const EmitterInstance& emitter : scene.emitters) {
        if (emitter.particles.empty() || emitter.chunk || emitter.hidden) {
            continue;
        }
        const std::string update = lower(emitter.header.update);
        if (update == "lightning") {
            continue;
        }
        const std::string_view texture = emitter.texture < scene.textures.size()
            ? std::string_view(scene.textures[emitter.texture].name) : std::string_view(emitter.header.texture);
        const ParticleLook look = particleLook(texture.empty() ? std::string_view(emitter.header.texture) : texture,
                                               emitterBlend(emitter.header.blend));
        ParticleEmitterSummary summary;
        summary.kind = look.kind;
        summary.count = emitter.particles.size();
        Vec3 sum;
        for (const Particle& particle : emitter.particles) {
            sum = sum + particle.position;
        }
        summary.centre = sum * (1.0f / static_cast<float>(summary.count));
        float spread = 0.0f;
        for (const Particle& particle : emitter.particles) {
            spread = std::max(spread, length(particle.position - summary.centre));
        }
        summary.size = std::max(emitter.params.scalar(kSizeStart, 1.0f), 0.0f);
        summary.extent = spread + summary.size * 0.5f;
        const Vec3 start = emitter.params.colour(kColorStart, {1.0f, 1.0f, 1.0f});
        const Vec3 mid = emitter.params.colour(kColorMid, start);
        summary.colour = (start + mid) * 0.5f;
        out.push_back(summary);
    }
    return out;
}

const HeatHazeSettings* sceneHeatHaze(const Scene& scene)
{
    if (scene.sceneLight == nullptr || !scene.sceneLight->heatHaze || !scene.sceneLight->heatHaze->enabled) {
        return nullptr;
    }
    return &*scene.sceneLight->heatHaze;
}

bool isRetailFireflyEmitter(const EmitterInstance& emitter)
{
    const std::string name = lower(emitter.node);
    return name.rfind("bug", 0) == 0 || name.find("firefl") != std::string::npos;
}

bool isWaterSprayTexture(std::string_view textureName)
{
    const std::string name = lower(textureName);
    for (const char* part : {"waves", "spray", "splash", "waterfall", "foam"}) {
        if (name.find(part) != std::string::npos) {
            return true;
        }
    }
    return false;
}

const ParticleVfxSettings* particleVfxForDraw(const Scene& scene)
{
    if (const ParticleVfxSettings* file = sceneParticleVfx(scene)) {
        return file;
    }
    const bool restyled = std::any_of(scene.emitters.begin(), scene.emitters.end(), [&](const EmitterInstance& emitter) {
        return isRetailFireflyEmitter(emitter)
            || (emitter.texture < scene.textures.size() && isWaterSprayTexture(scene.textures[emitter.texture].name));
    });
    if (!restyled) {
        return nullptr;
    }
    static const ParticleVfxSettings defaults = [] {
        ParticleVfxSettings s;
        s.firefliesOnly = true;
        return s;
    }();
    return &defaults;
}

float fireflyDensity(const Scene& scene)
{
    if (scene.sceneLight == nullptr || !scene.sceneLight->particles) {
        return 1.0f;
    }
    return scene.sceneLight->particles->fireflyDensity;
}

float mothsPerLamp(const Scene& scene)
{
    if (scene.sceneLight == nullptr || !scene.sceneLight->particles) {
        return 0.0f;
    }
    return scene.sceneLight->particles->moths;
}

const ParticleVfxSettings* sceneParticleVfx(const Scene& scene)
{
    if (scene.sceneLight == nullptr || !scene.sceneLight->particles || !scene.sceneLight->particles->enabled) {
        return nullptr;
    }
    return &*scene.sceneLight->particles;
}

ParticleVfxFrame gatherParticleVfx(const Scene& scene, Vec3 eye)
{
    ParticleVfxFrame frame;
    const ParticleVfxSettings* vfx = sceneParticleVfx(scene);
    const HeatHazeSettings* haze = sceneHeatHaze(scene);
    if (vfx == nullptr && (haze == nullptr || haze->sources.empty())) {
        return frame;
    }
    if (haze != nullptr) {
        frame.heat = haze->sources;
    }
    if (vfx != nullptr) {
        std::uint32_t index = 0;
        for (const ParticleEmitterSummary& emitter : summariseEmitters(scene)) {
            const float phase = hash01(index++ * 2654435761u + 17u);
            const bool hot = emitter.kind == ParticleKind::Fire || emitter.kind == ParticleKind::Spark;
            if (hot && vfx->lights && vfx->lightIntensity > 0.0f) {
                // Sparks light only while there are enough of them to read as a shower.
                if (emitter.kind == ParticleKind::Fire || emitter.count >= 6u) {
                    const float peak = std::max({emitter.colour.x, emitter.colour.y, emitter.colour.z, 1e-3f});
                    // The flame's hue at full brightness, warmed a little toward the core's orange.
                    Vec3 hue = emitter.colour * (1.0f / peak);
                    hue = Vec3{1.0f, std::min(hue.y, 0.85f), std::min(hue.z, 0.6f)} * 0.25f + hue * 0.75f;
                    const float body = std::clamp(0.35f + 0.08f * static_cast<float>(emitter.count), 0.35f, 1.0f);
                    const float spark = emitter.kind == ParticleKind::Spark ? 0.5f : 1.0f;
                    ParticleLight light;
                    light.position = emitter.centre + Vec3{0.0f, 0.0f, emitter.extent * 0.25f};
                    light.colour = hue * (vfx->lightIntensity * body * spark * flicker(scene.clock, phase));
                    light.radius = std::max(vfx->lightRadius * (emitter.kind == ParticleKind::Spark ? 0.6f : 1.0f)
                                                * std::clamp(0.6f + emitter.extent * 0.4f, 0.6f, 2.0f),
                                            0.5f);
                    frame.lights.push_back(light);
                }
            }
            if (emitter.kind == ParticleKind::Fire && haze != nullptr && haze->fires) {
                HeatSource source;
                source.position = emitter.centre;
                source.radius = std::clamp(emitter.extent * 1.2f, 0.4f, 6.0f);
                source.height = std::clamp(emitter.extent * 3.0f, 1.0f, 8.0f);
                source.strength = 1.0f;
                frame.heat.push_back(source);
            }
            if (emitter.kind == ParticleKind::Smoke && vfx->volumetric > 0.0f
                && (emitter.extent >= 0.8f || emitter.size >= 1.0f)) {
                ParticleVolume volume;
                volume.centre = emitter.centre;
                volume.radius = std::clamp(emitter.extent * 0.7f, 0.5f, 25.0f);
                // A loose cloud: denser with more particles, thinner the larger it is.
                const float fill = std::clamp(static_cast<float>(emitter.count) / 24.0f, 0.15f, 1.0f);
                volume.density = vfx->volumetric * 0.05f * fill / std::max(1.0f, volume.radius * 0.5f);
                const float peak = std::max({emitter.colour.x, emitter.colour.y, emitter.colour.z, 1e-3f});
                volume.albedo = emitter.colour * (1.0f / peak);
                frame.volumes.push_back(volume);
            }
        }
    }
    const auto nearestFirst = [&eye](auto& list, std::size_t cap) {
        std::stable_sort(list.begin(), list.end(), [&eye](const auto& a, const auto& b) {
            return length(a.position - eye) < length(b.position - eye);
        });
        if (list.size() > cap) {
            list.resize(cap);
        }
    };
    nearestFirst(frame.lights, kMaxParticleLights);
    nearestFirst(frame.heat, kMaxHeatSources);
    std::stable_sort(frame.volumes.begin(), frame.volumes.end(), [&eye](const auto& a, const auto& b) {
        return length(a.centre - eye) < length(b.centre - eye);
    });
    if (frame.volumes.size() > kMaxParticleVolumes) {
        frame.volumes.resize(kMaxParticleVolumes);
    }
    return frame;
}

namespace {

constexpr float kTau = 6.2831853f;

float hashf(std::uint32_t a, std::uint32_t b)
{
    return hash01(a * 0x9e3779b1u + b * 0x85ebca77u + 0x27d4eb2fu);
}

// Wraps a world position into the box of half size `radius` around the eye (horizontal), so a field of particles
// anchored in the world always fills the space around the camera.
float wrapAround(float value, float centre, float radius)
{
    const float span = 2.0f * radius;
    float offset = std::fmod(value - centre + radius, span);
    if (offset < 0.0f) {
        offset += span;
    }
    return centre + offset - radius;
}

struct AmbientBuilder {
    ParticleMesh& out;
    Vec3 eye;
    Vec3 right;
    Vec3 up;
    Vec3 forward;
    TextureBatch batch;
    // A camera-facing quad (or one stretched along `along`, world), corners -1..1 in normal.xy.
    void quad(Vec3 centre, float width, float length, Vec3 along, Vec3 colour, float alpha, float seed, float life,
              Vec3 velocity)
    {
        Vec3 axisX = right;
        Vec3 axisY = up;
        if (length > 0.0f) {
            const Vec3 toEye = normalize(eye - centre);
            const Vec3 across = cross(toEye, along);
            if (dot(across, across) > 1e-6f) {
                axisX = normalize(along);
                axisY = normalize(across);
            }
        }
        const Vec3 hx = axisX * (length > 0.0f ? length * 0.5f : width * 0.5f);
        const Vec3 hy = axisY * (width * 0.5f);
        const Vec3 corners[4] = {centre - hx - hy, centre + hx - hy, centre + hx + hy, centre - hx + hy};
        const Vec2 local[4] = {{-1.0f, -1.0f}, {1.0f, -1.0f}, {1.0f, 1.0f}, {-1.0f, 1.0f}};
        for (const int index : {0, 1, 2, 0, 2, 3}) {
            SceneVertex vertex;
            vertex.position = corners[index];
            vertex.normal = {local[index].x, local[index].y, 1.0f};
            vertex.uv = {0.5f, 0.5f};
            vertex.uv1 = {seed, life};
            vertex.selfIllum = colour;
            vertex.alpha = alpha;
            out.vertices.push_back(vertex);
        }
        out.velocities.resize(out.vertices.size(), velocity);
    }
};


// The walkable floor's height on a coarse grid (built once per loaded scene): ambient effects follow the terrain
// (dunes, canyon floors) instead of one plane.
struct FloorGrid {
    const void* key = nullptr;
    std::size_t facets = 0;
    float minX = 0.0f;
    float minY = 0.0f;
    float cell = 1.0f;
    int width = 0;
    int height = 0;
    static constexpr int kLayers = 4; // floors stacked over one cell (bridges, ledges, roofs)
    std::vector<std::array<float, kLayers>> z;

    void build(const Scene& scene)
    {
        key = scene.collision.data();
        facets = scene.collision.size();
        z.clear();
        width = height = 0;
        float maxX = -1e30f, maxY = -1e30f;
        minX = minY = 1e30f;
        for (const CollisionFacet& facet : scene.collision) {
            if (!facet.walkable) {
                continue;
            }
            for (const std::uint32_t index : {facet.a, facet.b, facet.c}) {
                const Vec3& v = scene.collisionVertices[index];
                minX = std::min(minX, v.x);
                minY = std::min(minY, v.y);
                maxX = std::max(maxX, v.x);
                maxY = std::max(maxY, v.y);
            }
        }
        if (maxX < minX) {
            return;
        }
        cell = std::max(1.0f, std::max(maxX - minX, maxY - minY) / 1024.0f);
        width = static_cast<int>((maxX - minX) / cell) + 1;
        height = static_cast<int>((maxY - minY) / cell) + 1;
        std::array<float, kLayers> empty{};
        empty.fill(-1e30f);
        z.assign(static_cast<std::size_t>(width) * static_cast<std::size_t>(height), empty);
        for (const CollisionFacet& facet : scene.collision) {
            if (!facet.walkable) {
                continue;
            }
            const Vec3& a = scene.collisionVertices[facet.a];
            const Vec3& b = scene.collisionVertices[facet.b];
            const Vec3& c = scene.collisionVertices[facet.c];
            const float den = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            if (std::fabs(den) < 1e-8f) {
                continue;
            }
            const int x0 = std::max(static_cast<int>((std::min({a.x, b.x, c.x}) - minX) / cell) - 1, 0);
            const int x1 = std::min(static_cast<int>((std::max({a.x, b.x, c.x}) - minX) / cell) + 1, width - 1);
            const int y0 = std::max(static_cast<int>((std::min({a.y, b.y, c.y}) - minY) / cell) - 1, 0);
            const int y1 = std::min(static_cast<int>((std::max({a.y, b.y, c.y}) - minY) / cell) + 1, height - 1);
            for (int gy = y0; gy <= y1; ++gy) {
                for (int gx = x0; gx <= x1; ++gx) {
                    const float x = minX + (static_cast<float>(gx) + 0.5f) * cell;
                    const float y = minY + (static_cast<float>(gy) + 0.5f) * cell;
                    const float u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / den;
                    const float v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / den;
                    const float w = 1.0f - u - v;
                    if (u < -1e-3f || v < -1e-3f || w < -1e-3f) {
                        continue;
                    }
                    auto& layers = z[static_cast<std::size_t>(gy) * static_cast<std::size_t>(width)
                                     + static_cast<std::size_t>(gx)];
                    const float level = u * a.z + v * b.z + w * c.z;
                    // Keep distinct floors; when full, the lowest gives way.
                    bool merged = false;
                    for (float& layer : layers) {
                        if (std::fabs(layer - level) < 0.5f) {
                            layer = std::max(layer, level);
                            merged = true;
                            break;
                        }
                    }
                    if (!merged) {
                        const auto lowest = std::min_element(layers.begin(), layers.end());
                        if (*lowest < level) {
                            *lowest = level;
                        }
                    }
                }
            }
        }
    }

    // The highest floor under (x, y) not above `below`, or `fallback` off the walkmesh.
    float at(float x, float y, float below, float fallback) const
    {
        if (width == 0) {
            return fallback;
        }
        const int gx = static_cast<int>(std::floor((x - minX) / cell));
        const int gy = static_cast<int>(std::floor((y - minY) / cell));
        if (gx < 0 || gy < 0 || gx >= width || gy >= height) {
            return fallback;
        }
        float best = -1e30f;
        for (const float layer : z[static_cast<std::size_t>(gy) * static_cast<std::size_t>(width) + static_cast<std::size_t>(gx)]) {
            if (layer <= below && layer > best) {
                best = layer;
            }
        }
        return best > -1e29f ? best : fallback;
    }
};

const FloorGrid& floorGrid(const Scene& scene)
{
    static FloorGrid grid;
    if (grid.key != scene.collision.data() || grid.facets != scene.collision.size()) {
        grid.build(scene);
    }
    return grid;
}

} // namespace

void stretchSparks(Scene& scene, Vec3 eye)
{
    const ParticleVfxSettings* vfx = sceneParticleVfx(scene);
    ParticleMesh& mesh = scene.particleMesh;
    if (vfx == nullptr || vfx->sparkBlur <= 0.0f || mesh.velocities.size() != mesh.vertices.size()) {
        return;
    }
    constexpr float kHalfDiagonal = 0.70710678f;
    for (const TextureBatch& batch : mesh.batches) {
        if (batch.vfxKind != 0u || batch.writeDepth || batch.texture >= scene.textures.size()
            || particleLook(scene.textures[batch.texture].name, batch.blend).kind != ParticleKind::Spark) {
            continue;
        }
        const std::size_t end = std::min<std::size_t>(std::size_t{batch.firstIndex} + batch.indexCount,
                                                       mesh.vertices.size());
        // Sprites are six vertices, corners {0, 1, 2, 0, 2, 3} (Particles.cpp buildParticleMesh).
        for (std::size_t q = batch.firstIndex; q + 6 <= end; q += 6) {
            SceneVertex* v = &mesh.vertices[q];
            const Vec3 corners[4] = {v[0].position, v[1].position, v[2].position, v[5].position};
            const Vec3 centre = (corners[0] + corners[1] + corners[2] + corners[3]) * 0.25f;
            const Vec3 toward = centre - eye;
            const float distance = length(toward);
            if (distance < 1e-3f) {
                continue;
            }
            const Vec3 viewDir = toward * (1.0f / distance);
            const Vec3 velocity = mesh.velocities[q];
            // The motion across the view (what a shutter smears); motion toward the eye leaves a dot.
            const Vec3 across = velocity - viewDir * dot(velocity, viewDir);
            const float speed = length(across);
            if (speed < 1e-4f) {
                continue;
            }
            const Vec3 along = across * (1.0f / speed);
            const Vec3 side = normalize(cross(viewDir, along));
            // Retail's sparks are mostly "Motion_Blur" quads, already laid along the particle's direction at a fixed
            // length; the rest face the camera. An aligned quad keeps its texture's orientation (corners by where they
            // sit), a camera-facing one turns its "up" along the motion (corners by normal.xy).
            const Vec3 edgeA = normalize(corners[1] - corners[0]);
            const Vec3 edgeB = normalize(corners[3] - corners[0]);
            const Vec3 heading = normalize(velocity);
            const bool aligned = std::fabs(dot(edgeA, heading)) > 0.98f || std::fabs(dot(edgeB, heading)) > 0.98f;
            float halfLength = 0.0f;
            float halfWidth = 0.0f;
            for (const Vec3& corner : corners) {
                halfLength = std::max(halfLength, std::fabs(dot(corner - centre, along)));
                halfWidth = std::max(halfWidth, std::fabs(dot(corner - centre, side)));
            }
            if (!aligned) {
                float radius = 0.0f;
                for (const Vec3& corner : corners) {
                    radius = std::max(radius, length(corner - centre));
                }
                halfLength = halfWidth = radius * kHalfDiagonal;
            }
            if (halfWidth < 1e-5f) {
                continue;
            }
            // The path of the last shutter, beyond what the quad already covers (an aligned quad's own length stands
            // for part of it).
            const float streak = std::min(speed * vfx->sparkBlur, 24.0f * halfWidth);
            const float extra = aligned ? streak - 2.0f * halfLength : streak;
            if (extra < 0.25f * halfWidth) {
                continue;
            }
            // Head at the particle, tail back along the path; the same light spread over a longer streak (square
            // root: a hot core stays bright, as on film).
            const float keep = std::max(std::sqrt(2.0f * halfLength / (2.0f * halfLength + extra)), 0.35f);
            for (int i = 0; i < 6; ++i) {
                SceneVertex& vertex = v[i];
                const Vec3 offset = vertex.position - centre;
                const float sx = (aligned ? dot(offset, side) : vertex.normal.x) >= 0.0f ? 1.0f : -1.0f;
                const float sy = (aligned ? dot(offset, along) : vertex.normal.y) >= 0.0f ? 1.0f : -1.0f;
                vertex.position = centre + side * (sx * halfWidth)
                    + along * (sy > 0.0f ? halfLength : -(halfLength + extra));
                vertex.normal = {sx, sy, 1.0f};
                vertex.alpha *= keep;
            }
        }
    }
}

namespace {

// Edge fade of a wrapped field: nothing pops in at the box's border.
float edgeFade(Vec3 at, Vec3 eye, float radius)
{
    const float dx = std::fabs(at.x - eye.x) / radius;
    const float dy = std::fabs(at.y - eye.y) / radius;
    return 1.0f - std::clamp((std::max(dx, dy) - 0.75f) / 0.25f, 0.0f, 1.0f);
}

} // namespace

void appendAmbientParticles(Scene& scene, Vec3 eye, Vec3 forward, Vec3 up)
{
    const ParticleVfxSettings* vfx = sceneParticleVfx(scene);
    if (vfx == nullptr || vfx->ambient.empty()) {
        return;
    }
    const auto white = scene.textureIndex.find("__untextured");
    const std::uint32_t texture = white != scene.textureIndex.end() ? white->second : 0u;
    ParticleMesh& out = scene.particleMesh;
    out.velocities.resize(out.vertices.size());
    const Vec3 viewForward = normalize(forward);
    const Vec3 viewRight = normalize(cross(viewForward, up));
    const Vec3 viewUp = cross(viewRight, viewForward);
    const float t = scene.clock;
    const float night = scene.relight != nullptr ? scene.relight->sky.night : 0.0f;
    float ground = scene.entry.z;
    if (const HeatHazeSettings* haze = sceneHeatHaze(scene); haze != nullptr && haze->baseHeight) {
        ground = *haze->baseHeight;
    } else if (scene.sceneLight != nullptr && scene.sceneLight->volumetrics.baseHeight) {
        ground = *scene.sceneLight->volumetrics.baseHeight;
    }
    std::vector<ParticleEmitterSummary> fires;
    std::uint32_t effectIndex = 0;
    for (const AmbientEffect& effect : vfx->ambient) {
        ++effectIndex;
        AmbientBuilder build{out, eye, viewRight, viewUp, viewForward, {}};
        TextureBatch& batch = build.batch;
        batch.texture = texture;
        batch.unlit = true;
        batch.writeDepth = false;
        batch.twoSided = true;
        batch.vfxKind = static_cast<std::uint8_t>(5u + static_cast<unsigned>(effect.type));
        const bool glowing = effect.type == AmbientEffect::Type::Embers || effect.type == AmbientEffect::Type::Fireflies
            || effect.type == AmbientEffect::Type::Motes || effect.type == AmbientEffect::Type::Spores;
        batch.blend = glowing ? BlendMode::Additive : BlendMode::Alpha;
        batch.noFog = glowing;
        batch.firstIndex = static_cast<std::uint32_t>(out.vertices.size());
        const float base = effect.baseHeight.value_or(ground);
        const FloorGrid& floor = floorGrid(scene);
        // Off the walkmesh (and with a fixed "base_height") the plane; else the floor under the point.
        const auto floorAt = [&](float x, float y) {
            // The floor level the viewer is on: nothing above the eye (roofs, ledges over the camera).
            return effect.baseHeight ? base : floor.at(x, y, eye.z + 0.5f, base);
        };
        Vec3 wind{effect.wind.x, effect.wind.y, 0.0f};
        wind = length(wind) > 1e-4f ? normalize(wind) : Vec3{1.0f, 0.0f, 0.0f};
        const std::uint32_t salt = effectIndex * 7919u;
        switch (effect.type) {
        case AmbientEffect::Type::Spores: {
            // Few, soft, slow: each wanders on its own lazy loop and sinks / rises a little; the shader lights it
            // only where the key light (through the shadow cascades) or a lamp reaches it.
            const float radius = effect.radius > 0.0f ? effect.radius : 14.0f;
            const float lo = effect.heightMax > 0.0f ? effect.heightMin : 0.3f;
            const float hi = effect.heightMax > 0.0f ? effect.heightMax : 7.0f;
            const int count = static_cast<int>(std::min(effect.density * 160.0f, 2000.0f));
            const float size = effect.size > 0.0f ? effect.size : 0.012f;
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{1.0f, 0.97f, 0.9f};
            const Vec3 drift = wind * (0.05f * effect.speed);
            for (int i = 0; i < count; ++i) {
                const auto k = static_cast<std::uint32_t>(i);
                const float h1 = hashf(k, salt + 1u), h2 = hashf(k, salt + 2u), h3 = hashf(k, salt + 3u),
                            h4 = hashf(k, salt + 4u);
                const float loop = 0.4f * effect.speed;
                const float rate = 0.05f + 0.07f * h4;
                Vec3 at{h1 * 1000.0f + drift.x * t + loop * std::sin(t * rate * kTau + h2 * kTau),
                        h2 * 1000.0f + drift.y * t + loop * std::cos(t * rate * 0.83f * kTau + h3 * kTau), 0.0f};
                at.x = wrapAround(at.x, eye.x, radius);
                at.y = wrapAround(at.y, eye.y, radius);
                const float band = std::max(hi - lo, 0.1f);
                at.z = floorAt(at.x, at.y) + lo
                    + std::fmod(h3 * band + 0.25f * std::sin(t * rate * 1.7f + h1 * kTau) - 0.02f * effect.speed * t
                                    + 64.0f * band,
                                band);
                // Nothing within 1.5 m of the eye (a close speck becomes a blurred blob), full from 3 m; and never
                // more than about 3 pixels across at 1080p (about 1 mrad per pixel), so a near one stays a mote.
                const float distance = length(at - eye);
                const float fade = edgeFade(at, eye, radius) * std::clamp((distance - 1.5f) / 1.5f, 0.0f, 1.0f);
                if (fade <= 0.0f) {
                    continue;
                }
                const float width = std::min(size * (0.7f + 0.6f * h2), distance * 0.003f);
                build.quad(at, width, 0.0f, {}, colour, 0.35f * effect.opacity * fade, h1, 0.5f, drift);
            }
            break;
        }
        case AmbientEffect::Type::Motes: {
            // Specks drifting slowly in a box around the eye; the shader makes them sparkle toward the sun.
            const float radius = effect.radius > 0.0f ? effect.radius : 6.0f;
            const float lo = effect.heightMax > 0.0f ? effect.heightMin : 0.0f;
            const float hi = effect.heightMax > 0.0f ? effect.heightMax : 5.0f;
            const int count = static_cast<int>(std::min(effect.density * 220.0f, 3000.0f));
            const float size = effect.size > 0.0f ? effect.size : 0.018f;
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{1.0f, 0.95f, 0.85f};
            const Vec3 drift = wind * (0.12f * effect.speed);
            for (int i = 0; i < count; ++i) {
                const auto k = static_cast<std::uint32_t>(i);
                const float h1 = hashf(k, salt + 1u), h2 = hashf(k, salt + 2u), h3 = hashf(k, salt + 3u);
                const float wobble = 0.15f * effect.speed;
                Vec3 at{h1 * 1000.0f + drift.x * t + wobble * std::sin(t * 0.31f + h2 * kTau),
                        h2 * 1000.0f + drift.y * t + wobble * std::sin(t * 0.27f + h3 * kTau),
                        0.0f};
                at.x = wrapAround(at.x, eye.x, radius);
                at.y = wrapAround(at.y, eye.y, radius);
                const float band = std::max(hi - lo, 0.1f);
                at.z = floorAt(at.x, at.y) + lo + std::fmod(h3 * band + 0.05f * std::sin(t * 0.4f + h1 * kTau) + band, band);
                const float fade = edgeFade(at, eye, radius) * (0.55f + 0.45f * std::sin(t * 1.3f + h1 * 40.0f));
                build.quad(at, size * (0.6f + 0.8f * h2), 0.0f, {}, colour, 0.8f * effect.opacity * fade, h1, 0.5f,
                           drift);
            }
            break;
        }
        case AmbientEffect::Type::Streaks: {
            // Blowing sand: thin streaks racing low over the ground with the wind, in gusts.
            const float radius = effect.radius > 0.0f ? effect.radius : 35.0f;
            const float lo = effect.heightMax > 0.0f ? effect.heightMin : 0.05f;
            const float hi = effect.heightMax > 0.0f ? effect.heightMax : 1.1f;
            const int count = static_cast<int>(std::min(effect.density * 260.0f, 3000.0f));
            const float width = effect.size > 0.0f ? effect.size : 0.2f;
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{1.0f, 0.88f, 0.68f};
            const float speed = 7.0f * effect.speed;
            for (int i = 0; i < count; ++i) {
                const auto k = static_cast<std::uint32_t>(i);
                const float h1 = hashf(k, salt + 1u), h2 = hashf(k, salt + 2u), h3 = hashf(k, salt + 3u);
                const float h4 = hashf(k, salt + 4u);
                const float run = speed * (0.7f + 0.6f * h4);
                const Vec3 side{-wind.y, wind.x, 0.0f};
                const float along = h1 * 1000.0f + run * t;
                const float across = h2 * 1000.0f + 0.4f * std::sin(t * 0.7f + h3 * kTau);
                Vec3 at = wind * along + side * across;
                at.x = wrapAround(at.x, eye.x, radius);
                at.y = wrapAround(at.y, eye.y, radius);
                const float lift = std::pow(h3, 2.0f);
                at.z = floorAt(at.x, at.y) + lo + (hi - lo) * lift + 0.08f * std::sin(t * 3.0f + h1 * 30.0f);
                // Gusts: each streak shows for part of a few-second cycle.
                const float gust = std::sin(t * (0.6f + 0.5f * h2) + h4 * kTau);
                const float show = std::clamp(gust * 1.6f - 0.2f, 0.0f, 1.0f);
                if (show <= 0.0f) {
                    continue;
                }
                const float len = (2.0f + 4.0f * h1) * (0.7f + 0.3f * effect.speed);
                const float fade = edgeFade(at, eye, radius) * show * (1.0f - 0.6f * lift);
                build.quad(at, width * (0.6f + 0.8f * h4), len, wind, colour, 0.6f * effect.opacity * fade, h2,
                           0.5f, wind * run);
            }
            break;
        }
        case AmbientEffect::Type::Embers: {
            // Embers rising from each fire emitter, cooling as they climb.
            if (fires.empty()) {
                for (const ParticleEmitterSummary& emitter : summariseEmitters(scene)) {
                    if (emitter.kind == ParticleKind::Fire) {
                        fires.push_back(emitter);
                    }
                }
            }
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{1.0f, 0.5f, 0.15f};
            const float size = effect.size > 0.0f ? effect.size : 0.035f;
            const int perFire = static_cast<int>(std::min(effect.density * 10.0f, 80.0f));
            std::uint32_t fireIndex = 0;
            for (const ParticleEmitterSummary& fire : fires) {
                ++fireIndex;
                if (length(fire.centre - eye) > 60.0f) {
                    continue;
                }
                for (int i = 0; i < perFire; ++i) {
                    const auto k = static_cast<std::uint32_t>(i) + fireIndex * 131u;
                    const float lifeSpan = 1.8f + 1.4f * hashf(k, salt + 9u);
                    const float phase = t / lifeSpan + hashf(k, salt + 1u);
                    const auto cycle = static_cast<std::uint32_t>(std::floor(phase));
                    const float age = phase - std::floor(phase);
                    const float a1 = hashf(k + cycle * 977u, salt + 2u), a2 = hashf(k + cycle * 977u, salt + 3u);
                    const float a3 = hashf(k + cycle * 977u, salt + 4u);
                    const float spread = std::max(fire.extent * 0.5f, 0.15f);
                    const float rise = (1.6f + 1.8f * a3) * effect.speed;
                    const float sway = 0.35f * age;
                    Vec3 at = fire.centre + Vec3{(a1 - 0.5f) * spread, (a2 - 0.5f) * spread, 0.0f};
                    at.x += sway * std::sin(t * 2.3f + a1 * kTau);
                    at.y += sway * std::sin(t * 1.9f + a2 * kTau);
                    at.z += rise * age;
                    const float glow = std::pow(1.0f - age, 1.5f) * std::clamp(age * 12.0f, 0.0f, 1.0f)
                        * (0.75f + 0.25f * std::sin(t * 23.0f + a3 * 50.0f));
                    build.quad(at, size * (0.6f + 0.8f * a3), 0.0f, {}, colour * (0.6f + 0.6f * a2),
                               effect.opacity * glow, a1, age, {0.0f, 0.0f, rise / lifeSpan});
                }
            }
            break;
        }
        case AmbientEffect::Type::Fireflies: {
            // Glowing insects wandering near the ground, each pulsing on its own rhythm; they come out at night.
            const float fadeIn = effect.night < 0.0f ? 1.0f
                                                     : std::clamp((night - (effect.night - 0.25f)) / 0.25f, 0.0f, 1.0f);
            if (fadeIn <= 0.0f) {
                break;
            }
            const float radius = effect.radius > 0.0f ? effect.radius : 15.0f;
            const float lo = effect.heightMax > 0.0f ? effect.heightMin : 0.2f;
            const float hi = effect.heightMax > 0.0f ? effect.heightMax : 1.8f;
            const int count = static_cast<int>(std::min(effect.density * 60.0f, 1500.0f));
            const float size = effect.size > 0.0f ? effect.size : 0.06f;
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{0.75f, 1.0f, 0.35f};
            for (int i = 0; i < count; ++i) {
                const auto k = static_cast<std::uint32_t>(i);
                const float h1 = hashf(k, salt + 1u), h2 = hashf(k, salt + 2u), h3 = hashf(k, salt + 3u);
                const float h4 = hashf(k, salt + 4u);
                const float s = 0.5f * effect.speed;
                // Wandering flight: a sum of slow incommensurate swings (smooth, never repeating soon).
                Vec3 at{h1 * 1000.0f + 1.1f * std::sin(t * 0.23f * s + h2 * kTau) + 0.5f * std::sin(t * 0.61f * s + h3 * 9.0f),
                        h2 * 1000.0f + 1.1f * std::sin(t * 0.19f * s + h3 * kTau) + 0.5f * std::sin(t * 0.53f * s + h4 * 9.0f),
                        0.0f};
                at.x = wrapAround(at.x, eye.x, radius);
                at.y = wrapAround(at.y, eye.y, radius);
                at.z = floorAt(at.x, at.y) + lo + (hi - lo) * (0.5f + 0.5f * std::sin(t * 0.17f * s + h4 * kTau) * 0.8f + 0.2f * (h3 - 0.5f));
                const float period = 2.0f + 3.0f * h3;
                const float pulse = std::pow(std::max(std::sin(kTau * (t / period + h4)), 0.0f), 3.0f);
                const float glow = (0.08f + 0.92f * pulse) * fadeIn * edgeFade(at, eye, radius);
                if (glow <= 0.01f) {
                    continue;
                }
                build.quad(at, size, 0.0f, {}, colour, effect.opacity * glow, h1, pulse, {});
            }
            break;
        }
        case AmbientEffect::Type::Devils: {
            // Dust devils: a few whirling columns drifting with the wind, each living about 14 s.
            const float radius = effect.radius > 0.0f ? effect.radius : 60.0f;
            const float tall = effect.heightMax > 0.0f ? effect.heightMax : 7.0f;
            const int devils = std::max(static_cast<int>(effect.density * 2.0f + 0.5f), 1);
            const Vec3 colour = effect.colourSet ? effect.colour : Vec3{0.84f, 0.72f, 0.54f};
            for (int d = 0; d < devils; ++d) {
                const auto k = static_cast<std::uint32_t>(d);
                const float lifeSpan = 14.0f;
                const float phase = t / lifeSpan + hashf(k, salt + 1u);
                const auto cycle = static_cast<std::uint32_t>(std::floor(phase));
                const float age = phase - std::floor(phase);
                const float b1 = hashf(k + cycle * 613u, salt + 2u), b2 = hashf(k + cycle * 613u, salt + 3u);
                Vec3 foot = wind * (1.5f * effect.speed * age * lifeSpan) + Vec3{b1 * 1000.0f, b2 * 1000.0f, 0.0f};
                foot.x = wrapAround(foot.x, eye.x, radius);
                foot.y = wrapAround(foot.y, eye.y, radius);
                foot.z = floorAt(foot.x, foot.y);
                const float life = std::sin(age * 3.14159265f);
                const float fade = life * edgeFade(foot, eye, radius);
                if (fade <= 0.02f || length(foot - eye) < 6.0f) {
                    continue;
                }
                const int puffs = static_cast<int>(std::min(40.0f * std::max(effect.density, 0.5f), 120.0f));
                for (int i = 0; i < puffs; ++i) {
                    const auto p = static_cast<std::uint32_t>(i);
                    const float u = (static_cast<float>(i) + 0.5f) / static_cast<float>(puffs);
                    const float h = tall * std::pow(u, 1.3f);
                    const float spin = t * (3.2f * effect.speed) + u * 9.0f + hashf(p, salt + 5u) * kTau;
                    const float r = 0.25f + 0.9f * h / tall;
                    const Vec3 at = foot + Vec3{r * std::cos(spin), r * std::sin(spin), h};
                    const float size = (effect.size > 0.0f ? effect.size : 0.8f) * (0.6f + 1.4f * u);
                    build.quad(at, size, 0.0f, {}, colour, 0.35f * effect.opacity * fade * (1.0f - 0.7f * u),
                               hashf(p, salt + 6u), u, wind * 1.5f);
                }
            }
            break;
        }
        }
        batch.indexCount = static_cast<std::uint32_t>(out.vertices.size()) - batch.firstIndex;
        if (batch.indexCount != 0) {
            out.batches.push_back(batch);
        }
    }
    out.velocities.resize(out.vertices.size());
}

namespace {

// A smooth wander: a sum of slow sines of unrelated rates per axis (no orbit, no repeat soon), and its velocity.
struct WanderTerm {
    float amplitude;
    float rate; // radians per second
};
void addWander(const WanderTerm* terms, int count, float t, float speed, std::uint32_t key, std::uint32_t salt,
               float& at, float& velocity)
{
    for (int i = 0; i < count; ++i) {
        const float w = terms[i].rate * speed;
        const float phase = kTau * hashf(key, salt + static_cast<std::uint32_t>(i));
        at += terms[i].amplitude * std::sin(w * t + phase);
        velocity += terms[i].amplitude * w * std::cos(w * t + phase);
    }
}

// A firefly's flash (0..1): once every `period` seconds a glow-up over the first 35% of `flash` seconds and a slower
// fade over the rest, dark between; about one cycle in five stays dark (it drifts on unlit).
float fireflyFlash(float t, float period, float flash, float offset, std::uint32_t key)
{
    const float phase = t / period + offset;
    const float cycle = std::floor(phase);
    const auto cycleKey = static_cast<std::uint32_t>(static_cast<std::int64_t>(cycle) & 0x7fffffff);
    if (hashf(key ^ 0x5bd1e995u, cycleKey) < 0.2f) {
        return 0.0f;
    }
    const float x = (phase - cycle) * period / flash;
    if (x >= 1.0f) {
        return 0.0f;
    }
    const auto smooth = [](float e0, float e1, float v) {
        const float u = std::clamp((v - e0) / (e1 - e0), 0.0f, 1.0f);
        return u * u * (3.0f - 2.0f * u);
    };
    return smooth(0.0f, 0.35f, x) * (1.0f - smooth(0.35f, 1.0f, x));
}

} // namespace

void shapeRetailFireflies(Scene& scene, Vec3 eye, Vec3 forward, Vec3 up, float fovYDegrees, float minPixels)
{
    ParticleMesh& mesh = scene.particleMesh;
    mesh.velocities.resize(mesh.vertices.size());
    // Metres per pixel at one metre, on a 1080-line frame.
    const float pixel = 2.0f * std::tan(std::clamp(fovYDegrees, 10.0f, 150.0f) * 0.5f * 0.01745329f) / 1080.0f;
    const float density = std::clamp(fireflyDensity(scene), 0.0f, 4.0f);
    const Vec3 viewForward = normalize(forward);
    const Vec3 viewRight = normalize(cross(viewForward, up));
    const Vec3 viewUp = cross(viewRight, viewForward);
    const auto white = scene.textureIndex.find("__untextured");
    const std::uint32_t texture = white != scene.textureIndex.end() ? white->second : 0u;
    const float t = scene.clock;

    // Retail's own bug sprites are not drawn: their batches keep their place and draw nothing.
    TextureBatch templateBatch;
    bool any = false;
    for (TextureBatch& batch : mesh.batches) {
        if (batch.vfxKind == kVfxRetailFirefly) {
            if (!any) {
                templateBatch = batch;
                any = true;
            }
            batch.indexCount = 0;
        }
    }
    const bool hasBugs = std::any_of(scene.emitters.begin(), scene.emitters.end(),
                                     [](const EmitterInstance& e) { return isRetailFireflyEmitter(e); });
    if (hasBugs) {
        templateBatch.vfxKind = kVfxRetailFirefly;
        templateBatch.texture = texture;
        templateBatch.unlit = true;
        templateBatch.writeDepth = false;
        templateBatch.twoSided = true;
        templateBatch.blend = BlendMode::Additive;
        templateBatch.noFog = true;
        AmbientBuilder build{mesh, eye, viewRight, viewUp, viewForward, templateBatch};
        build.batch.firstIndex = static_cast<std::uint32_t>(mesh.vertices.size());
        constexpr WanderTerm kX[] = {{0.9f, 0.21f}, {0.45f, 0.53f}, {0.18f, 1.3f}};
        constexpr WanderTerm kY[] = {{0.9f, 0.17f}, {0.45f, 0.61f}, {0.18f, 1.1f}};
        constexpr WanderTerm kZ[] = {{0.35f, 0.13f}, {0.12f, 0.9f}};
        std::uint32_t emitterIndex = 0;
        for (const EmitterInstance& emitter : scene.emitters) {
            ++emitterIndex;
            // previousPosition: where stepParticles placed the emitter this frame, in the world (worldPosition is
            // in its owner's space).
            if (!isRetailFireflyEmitter(emitter) || emitter.hidden || !emitter.previousValid) {
                continue;
            }
            const Vec3 anchor = emitter.previousPosition;
            if (length(anchor - eye) > 70.0f) {
                continue;
            }
            // Retail keeps birthrate x lifeExp alive (kas_m23aa: 2 x 3); its flares reach velocity x lifeExp out.
            const float birth = std::max(emitter.params.scalar(88, 2.0f), 0.0f);
            const float life = std::max(emitter.params.scalar(120, 3.0f), 0.0f);
            const float velocity = std::max(emitter.params.scalar(168, 2.0f), 0.0f);
            const float wanted = std::clamp(birth * life, 2.0f, 24.0f) * density;
            const float reach = std::clamp(0.5f * velocity * life, 1.5f, 4.0f);
            const int count = static_cast<int>(wanted)
                + (hashf(emitterIndex, 911u) < wanted - std::floor(wanted) ? 1 : 0);
            for (int i = 0; i < count; ++i) {
                const std::uint32_t key = emitterIndex * 977u + static_cast<std::uint32_t>(i) * 131u;
                // Home: within `reach` of the emitter, mostly sideways and a little below (they keep low).
                const float angle = kTau * hashf(key, 1u);
                const float r = reach * std::sqrt(hashf(key, 2u));
                const Vec3 home = anchor
                    + Vec3{std::cos(angle) * r, std::sin(angle) * r, (hashf(key, 3u) - 0.6f) * 1.6f};
                const float speed = 0.6f + 0.5f * hashf(key, 4u);
                Vec3 at = home;
                Vec3 v{};
                addWander(kX, 3, t, speed, key, 10u, at.x, v.x);
                addWander(kY, 3, t, speed, key, 20u, at.y, v.y);
                addWander(kZ, 2, t, speed, key, 30u, at.z, v.z);
                const float period = 2.5f + 3.5f * hashf(key, 5u);
                const float flash = std::min(0.5f + 1.5f * hashf(key, 6u), period * 0.6f);
                const float glow = fireflyFlash(t, period, flash, hashf(key, 7u), key);
                if (glow < 0.01f) {
                    continue;
                }
                const float distance = length(at - eye);
                const float width = std::max(0.03f, distance * pixel * minPixels);
                build.quad(at, width, 0.0f, {}, {1.0f, 1.0f, 1.0f}, glow, hashf(key, 8u), glow, v);
            }
        }
        build.batch.indexCount = static_cast<std::uint32_t>(mesh.vertices.size()) - build.batch.firstIndex;
        if (build.batch.indexCount != 0) {
            mesh.batches.push_back(build.batch);
        }
    }

    // Moths around the file's lit lamps: small, pale, lit by the lamp, flitting fast and erratically close to it.
    // They need the "particles" block on (their sprites draw on the particle pipelines only then).
    const float moths = std::clamp(mothsPerLamp(scene), 0.0f, 8.0f);
    if (moths <= 0.0f || sceneParticleVfx(scene) == nullptr || scene.sceneLight == nullptr) {
        mesh.velocities.resize(mesh.vertices.size());
        return;
    }
    TextureBatch mothBatch;
    mothBatch.texture = texture;
    mothBatch.unlit = true;
    mothBatch.writeDepth = false;
    mothBatch.twoSided = true;
    mothBatch.blend = BlendMode::Additive;
    mothBatch.noFog = true;
    mothBatch.vfxKind = static_cast<std::uint8_t>(5u + static_cast<unsigned>(AmbientEffect::Type::Embers));
    AmbientBuilder build{mesh, eye, viewRight, viewUp, viewForward, mothBatch};
    build.batch.firstIndex = static_cast<std::uint32_t>(mesh.vertices.size());
    constexpr WanderTerm kMX[] = {{0.28f, 1.7f}, {0.14f, 3.3f}, {0.06f, 7.1f}};
    constexpr WanderTerm kMY[] = {{0.28f, 1.5f}, {0.14f, 3.7f}, {0.06f, 6.3f}};
    constexpr WanderTerm kMZ[] = {{0.16f, 1.1f}, {0.08f, 4.3f}, {0.04f, 8.9f}};
    const auto& lamps = scene.sceneLight->lights;
    for (std::size_t l = 0; l < lamps.size(); ++l) {
        const SceneLight::Light& lamp = lamps[l];
        if (!lampSwitches(lamp) || length(lamp.position - eye) > 35.0f) {
            continue;
        }
        const float level = scene.relight != nullptr ? lampLevel(lamp, l, scene.relight->sky, t) : 1.0f;
        if (level < 0.2f) {
            continue;
        }
        const auto lampKey = static_cast<std::uint32_t>(l) + 1u;
        const int count = static_cast<int>(moths) + (hashf(lampKey, 71u) < moths - std::floor(moths) ? 1 : 0);
        const Vec3 tint = lamp.colour * 0.6f + Vec3{0.4f, 0.4f, 0.4f};
        for (int i = 0; i < count; ++i) {
            const std::uint32_t key = lampKey * 7331u + static_cast<std::uint32_t>(i) * 59u;
            const float angle = kTau * hashf(key, 1u);
            const float r = 0.2f + 0.25f * hashf(key, 2u);
            const Vec3 home = lamp.position + Vec3{std::cos(angle) * r, std::sin(angle) * r, 0.1f + 0.3f * hashf(key, 3u)};
            const float speed = 0.8f + 0.4f * hashf(key, 4u);
            Vec3 at = home;
            Vec3 v{};
            addWander(kMX, 3, t, speed, key, 10u, at.x, v.x);
            addWander(kMY, 3, t, speed, key, 20u, at.y, v.y);
            addWander(kMZ, 3, t, speed, key, 30u, at.z, v.z);
            const float distance = length(at - eye);
            // Lit by the lamp: brighter close to the bulb; a wing-beat shimmer as it turns.
            const float near = std::clamp(1.0f - length(at - lamp.position) / 0.9f, 0.15f, 1.0f);
            const float shimmer = 0.7f + 0.3f * std::sin(t * (31.0f + 9.0f * hashf(key, 5u)) + kTau * hashf(key, 6u));
            // HDR-bright and at least 6 px across: a 2-pixel speck moving a metre a second is lost to the temporal
            // upscaler's history.
            const float alpha = std::min(level * near * shimmer, 1.0f);
            const float width = std::max(0.025f, distance * pixel * 6.0f);
            build.quad(at, width, 0.0f, {}, tint * 3.0f, alpha, hashf(key, 7u), 0.5f, v);
        }
    }
    build.batch.indexCount = static_cast<std::uint32_t>(mesh.vertices.size()) - build.batch.firstIndex;
    if (build.batch.indexCount != 0) {
        mesh.batches.push_back(build.batch);
    }
    mesh.velocities.resize(mesh.vertices.size());
}

} // namespace ke::kotor
