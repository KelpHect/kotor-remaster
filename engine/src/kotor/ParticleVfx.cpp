#include "kotor/ParticleVfx.h"

#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <string>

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
            || effect.type == AmbientEffect::Type::Motes;
        batch.blend = glowing ? BlendMode::Additive : BlendMode::Alpha;
        batch.noFog = glowing;
        batch.firstIndex = static_cast<std::uint32_t>(out.vertices.size());
        const float base = effect.baseHeight.value_or(ground);
        Vec3 wind{effect.wind.x, effect.wind.y, 0.0f};
        wind = length(wind) > 1e-4f ? normalize(wind) : Vec3{1.0f, 0.0f, 0.0f};
        const std::uint32_t salt = effectIndex * 7919u;
        switch (effect.type) {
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
                at.z = base + lo + std::fmod(h3 * band + 0.05f * std::sin(t * 0.4f + h1 * kTau) + band, band);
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
            const float width = effect.size > 0.0f ? effect.size : 0.09f;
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
                at.z = base + lo + (hi - lo) * lift + 0.08f * std::sin(t * 3.0f + h1 * 30.0f);
                // Gusts: each streak shows for part of a few-second cycle.
                const float gust = std::sin(t * (0.6f + 0.5f * h2) + h4 * kTau);
                const float show = std::clamp(gust * 1.6f - 0.2f, 0.0f, 1.0f);
                if (show <= 0.0f) {
                    continue;
                }
                const float len = (2.0f + 4.0f * h1) * (0.7f + 0.3f * effect.speed);
                const float fade = edgeFade(at, eye, radius) * show * (1.0f - 0.6f * lift);
                build.quad(at, width * (0.6f + 0.8f * h4), len, wind, colour, 0.45f * effect.opacity * fade, h2,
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
                at.z = base + lo + (hi - lo) * (0.5f + 0.5f * std::sin(t * 0.17f * s + h4 * kTau) * 0.8f + 0.2f * (h3 - 0.5f));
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
                foot.z = base;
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
                    build.quad(at, size, 0.0f, {}, colour, 0.16f * effect.opacity * fade * (1.0f - 0.7f * u),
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

} // namespace ke::kotor
