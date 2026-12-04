#pragma once

#include "app/ApplicationInternal.h"

namespace ke {
namespace app_detail {
namespace {

// --texture-wrap-check: renders one shipped room triangle whose UVs run far past 1 with a
// probe texture (R = U texel, G = V texel, B constant) under each wrap setting and measures
// the presented frame. Where a coordinate leaves [0,1] a clamped axis pins its channel to the
// edge texel (0 or 255); a repeating axis keeps cycling through the whole ramp. The saturated
// share of the covered pixels is compared with the share the triangle's own UVs predict.
class TextureWrapGate {
public:
    bool finished() const { return phase_ == Phase::Done; }
    int exitCode() const { return ok_ ? 0 : 67; }

    void step(IRenderBackend& backend, GameSession& game)
    {
        if (phase_ == Phase::Done) {
            return;
        }
        ++frames_;
        backend_ = backend.info().name;
        CapturedFrame frame;
        const bool captured = backend.captureFrame(frame);
        if (frames_ > 3000) {
            fail("gate_timeout");
            return;
        }
        // The module opens from a black fade and a fade tints every pixel the probe draws.
        if (game.fade().opacity > 0.0f) {
            settle_ = 0;
            return;
        }
        if (phase_ == Phase::Select) {
            if (frames_ < 3) {
                return; // let the first frames present so the readback is armed
            }
            if (!build(game.scene())) {
                fail("no_tiled_triangle");
                return;
            }
            apply(backend, flagsOrder_[0]);
            return;
        }
        if (++settle_ < 5) {
            return;
        }
        if (!captured || frame.rgba.empty()) {
            fail("capture");
            return;
        }
        if (variant_ < flagsOrder_.size()) {
            measure(frame, flagsOrder_[variant_]);
        } else if (variant_ < flagsOrder_.size() + kBumpVariants) {
            measureBump(frame);
        } else if (variant_ < flagsOrder_.size() + kBumpVariants + kProceduralVariants) {
            measureProcedural(frame);
        } else {
            measureSpecular(frame);
        }
        ++variant_;
        if (variant_ >= flagsOrder_.size() + kBumpVariants + kProceduralVariants + kSpecularVariants) {
            finish(backend);
            return;
        }
        if (variant_ < flagsOrder_.size()) {
            apply(backend, flagsOrder_[variant_]);
        } else if (variant_ < flagsOrder_.size() + kBumpVariants) {
            applyBump(backend, variant_ - flagsOrder_.size());
        } else if (variant_ < flagsOrder_.size() + kBumpVariants + kProceduralVariants) {
            applyProcedural(backend, variant_ - flagsOrder_.size() - kBumpVariants);
        } else {
            applySpecular(backend, variant_ - flagsOrder_.size() - kBumpVariants - kProceduralVariants);
        }
    }

private:
    enum class Phase { Select, Measure, Done };

    void fail(const char* what)
    {
        logError(concat("texture wrap check: ", what, " FAIL"));
        ok_ = false;
        phase_ = Phase::Done;
    }

    void verdict(bool pass, const std::string& what)
    {
        logInfo(concat("texture wrap check: ", what, pass ? " PASS" : " FAIL"));
        ok_ = ok_ && pass;
    }

    // The room triangle that tiles its texture the most, among textures that repeat.
    bool build(const kotor::Scene& source)
    {
        std::size_t triangles = 0;
        std::size_t tiled = 0;
        float bestScore = 0.0f;
        float bestArea = 0.0f;
        std::array<std::size_t, 3> best{};
        std::uint32_t bestTexture = 0;
        for (const kotor::TextureBatch& batch : source.batches) {
            if (batch.texture >= source.textures.size()) {
                continue;
            }
            const bool repeats = source.textures[batch.texture].clamp == 0;
            for (std::uint32_t at = batch.firstIndex; at + 2 < batch.firstIndex + batch.indexCount;
                 at += 3) {
                const std::array<std::size_t, 3> v{source.indices[at], source.indices[at + 1],
                                                   source.indices[at + 2]};
                float uLow = 1e9f;
                float uHigh = -1e9f;
                float vLow = 1e9f;
                float vHigh = -1e9f;
                for (const std::size_t index : v) {
                    uLow = std::min(uLow, source.vertices[index].uv.x);
                    uHigh = std::max(uHigh, source.vertices[index].uv.x);
                    vLow = std::min(vLow, source.vertices[index].uv.y);
                    vHigh = std::max(vHigh, source.vertices[index].uv.y);
                }
                ++triangles;
                const float score = std::min(uHigh - uLow, vHigh - vLow);
                const float area = 0.5f * kotor::length(kotor::cross(
                    source.vertices[v[1]].position - source.vertices[v[0]].position,
                    source.vertices[v[2]].position - source.vertices[v[0]].position));
                tiled += (uHigh - uLow > 1.0f || vHigh - vLow > 1.0f) ? 1u : 0u;
                const float longest = std::max({
                    kotor::length(source.vertices[v[1]].position - source.vertices[v[0]].position),
                    kotor::length(source.vertices[v[2]].position - source.vertices[v[1]].position),
                    kotor::length(source.vertices[v[0]].position - source.vertices[v[2]].position)});
                // Compact (not a sliver), repeating, and not so extreme that float UVs lose
                // their fraction.
                if (repeats && area >= 1.0f && area >= 0.15f * longest * longest && score < 200.0f
                    && (score > bestScore || (score == bestScore && area > bestArea))) {
                    bestScore = score;
                    bestArea = area;
                    best = v;
                    bestTexture = batch.texture;
                }
            }
        }
        logInfo(concat("texture wrap check: module=", source.module, " room triangles=", triangles,
                       " with a UV span above 1=", tiled, " chosen texture=",
                       source.textures[bestTexture].name, " min UV span=", bestScore,
                       " area=", bestArea));
        if (bestScore < 2.0f) {
            return false;
        }
        probe_ = kotor::Scene{};
        probe_.module = source.module;
        probe_.ambient = {1.0f, 1.0f, 1.0f};
        probe_.dynamicAmbient = {1.0f, 1.0f, 1.0f}; // object light starts from it (retail 00451674)
        probe_.diffuse = {0.0f, 0.0f, 0.0f};
        probe_.fogColor = {0.0f, 0.0f, 0.0f};
        probe_.fogNear = 1.0e6f;
        probe_.fogFar = 2.0e6f;
        kotor::Texture texture;
        texture.name = "wrap_probe";
        texture.image.width = 16;
        texture.image.height = 16;
        texture.image.rgba.resize(16u * 16u * 4u);
        for (int y = 0; y < 16; ++y) {
            for (int x = 0; x < 16; ++x) {
                const std::size_t o = static_cast<std::size_t>(y * 16 + x) * 4u;
                texture.image.rgba[o] = static_cast<std::uint8_t>(x * 17);
                texture.image.rgba[o + 1] = static_cast<std::uint8_t>(y * 17);
                texture.image.rgba[o + 2] = kProbeBlue;
                texture.image.rgba[o + 3] = 255;
            }
        }
        probe_.textures.push_back(std::move(texture));
        for (int i = 0; i < 3; ++i) {
            probe_.vertices.push_back(source.vertices[best[static_cast<std::size_t>(i)]]);
            probe_.indices.push_back(static_cast<std::uint32_t>(i));
        }
        kotor::TextureBatch batch;
        batch.texture = 0;
        batch.firstIndex = 0;
        batch.indexCount = 3;
        probe_.batches.push_back(batch);
        // Face the triangle head on so its UVs map affinely to the screen.
        const kotor::Vec3 a = probe_.vertices[0].position;
        const kotor::Vec3 b = probe_.vertices[1].position;
        const kotor::Vec3 c = probe_.vertices[2].position;
        const kotor::Vec3 centre = (a + b + c) * (1.0f / 3.0f);
        const kotor::Vec3 normal = kotor::normalize(kotor::cross(b - a, c - a));
        const float edge = std::max({kotor::length(b - a), kotor::length(c - b), kotor::length(a - c)});
        camera_.eye = centre + normal * (edge * 1.6f);
        camera_.forward = normal * -1.0f;
        kotor::Vec3 up = kotor::Vec3{0.0f, 0.0f, 1.0f} - normal * normal.z;
        if (kotor::length(up) < 0.1f) {
            up = kotor::Vec3{1.0f, 0.0f, 0.0f} - normal * normal.x;
        }
        camera_.up = kotor::normalize(up);
        camera_.fovYDegrees = 60.0f;
        camera_.nearClip = 0.05f;
        camera_.farClip = 500.0f;
        // Expected clamped shares, by sampling the triangle's own UV area.
        const float lowEdge = 0.5f / 16.0f;
        const float highEdge = 15.5f / 16.0f;
        constexpr int kSteps = 96;
        std::size_t samples = 0;
        std::size_t uPinned = 0;
        std::size_t vPinned = 0;
        for (int i = 0; i < kSteps; ++i) {
            for (int j = 0; i + j < kSteps; ++j) {
                const float s = (static_cast<float>(i) + 0.33f) / kSteps;
                const float t = (static_cast<float>(j) + 0.33f) / kSteps;
                const float u = probe_.vertices[0].uv.x * (1.0f - s - t)
                    + probe_.vertices[1].uv.x * s + probe_.vertices[2].uv.x * t;
                const float v = probe_.vertices[0].uv.y * (1.0f - s - t)
                    + probe_.vertices[1].uv.y * s + probe_.vertices[2].uv.y * t;
                ++samples;
                uPinned += (u <= lowEdge || u >= highEdge) ? 1u : 0u;
                vPinned += (v <= lowEdge || v >= highEdge) ? 1u : 0u;
            }
        }
        expectedU_ = static_cast<float>(uPinned) / static_cast<float>(samples);
        expectedV_ = static_cast<float>(vPinned) / static_cast<float>(samples);
        logInfo(concat("texture wrap check: UV area outside the texel centres: u=", expectedU_,
                       " v=", expectedV_));
        phase_ = Phase::Measure;
        return true;
    }

    void apply(IRenderBackend& backend, std::uint8_t flags)
    {
        probe_.textures[0].clamp = flags;
        backend.setScene(&probe_);
        backend.setCamera(camera_);
        settle_ = 0;
    }

    void measure(const CapturedFrame& frame, std::uint8_t flags)
    {
        // The probe's blue is constant and the camera centres the triangle, so the most
        // common blue around the middle of the frame marks the covered pixels, whatever the
        // backend does to the colour encoding.
        const std::size_t pixels = frame.rgba.size() / 4u;
        std::array<std::size_t, 256> blues{};
        for (int dy = -4; dy <= 4; ++dy) {
            for (int dx = -4; dx <= 4; ++dx) {
                const int x = std::clamp(frame.width / 2 + dx, 0, frame.width - 1);
                const int y = std::clamp(frame.height / 2 + dy, 0, frame.height - 1);
                ++blues[frame.rgba[(static_cast<std::size_t>(y) * static_cast<std::size_t>(frame.width)
                                   + static_cast<std::size_t>(x)) * 4u + 2u]];
            }
        }
        std::size_t modeBlue = 0;
        for (std::size_t b = 0; b < 256; ++b) {
            modeBlue = blues[b] > blues[modeBlue] ? b : modeBlue;
        }
        std::size_t covered = 0;
        std::size_t uPinned = 0;
        std::size_t vPinned = 0;
        for (std::size_t i = 0; i < pixels; ++i) {
            const std::uint8_t* p = &frame.rgba[i * 4u];
            if (p[2] != modeBlue) {
                continue;
            }
            ++covered;
            uPinned += (p[0] <= 3 || p[0] >= 252) ? 1u : 0u;
            vPinned += (p[1] <= 3 || p[1] >= 252) ? 1u : 0u;
        }
        const float u = covered > 0 ? static_cast<float>(uPinned) / static_cast<float>(covered) : 0.0f;
        const float v = covered > 0 ? static_cast<float>(vPinned) / static_cast<float>(covered) : 0.0f;
        const bool clampU = (flags & 1u) != 0u;
        const bool clampV = (flags & 2u) != 0u;
        // A repeating axis pins only where a sample lands on an end texel, a clamped axis
        // pins wherever the coordinate leaves the texel centres.
        const bool uOk = clampU ? std::fabs(u - expectedU_) <= 0.08f : u <= 0.06f;
        const bool vOk = clampV ? std::fabs(v - expectedV_) <= 0.08f : v <= 0.06f;
        logInfo(concat("texture wrap check: backend=", backend_, " clamp=", static_cast<int>(flags),
                       " covered=", covered, " u_pinned=", u, " v_pinned=", v));
        // Some of the frame, but not all of it: a frame the probe did not draw into would pass
        // the repeat bounds by being empty.
        verdict(covered >= 2000 && covered * 100 >= pixels && covered * 100 <= pixels * 60,
                concat("clamp=", static_cast<int>(flags), " covered_pixels"));
        verdict(uOk, concat("clamp=", static_cast<int>(flags), " u_axis ",
                            clampU ? "clamped" : "repeats"));
        verdict(vOk, concat("clamp=", static_cast<int>(flags), " v_axis ",
                            clampV ? "clamped" : "repeats"));
        if (flags == 0) {
            // The streak this gate exists for: with the old clamp-everywhere sampler the
            // pinned share would sit at the expected value, far above the repeat result.
            verdict(expectedU_ >= 0.4f || expectedV_ >= 0.4f, "tiling_would_pin_a_clamped_sampler");
        }
    }

    // A known wavy surface: map-only reflection of a striped environment (83025c), with a flat
    // normal map, then with a two-cell ripple atlas at each of its cells.
    void applyBump(IRenderBackend& backend, std::size_t which)
    {
        if (which == 0) {
            kotor::Texture stripes;
            stripes.name = "bump_probe_env";
            stripes.image.width = 128;
            stripes.image.height = 64;
            stripes.image.rgba.resize(128u * 64u * 4u);
            for (int y = 0; y < 64; ++y) {
                for (int x = 0; x < 128; ++x) {
                    const std::uint8_t v = ((x / 8) & 1) != 0 ? 240 : 20;
                    std::uint8_t* out = &stripes.image.rgba[static_cast<std::size_t>(y * 128 + x) * 4u];
                    out[0] = out[1] = out[2] = v;
                    out[3] = 255;
                }
            }
            kotor::Texture flat;
            flat.name = "bump_probe_flat";
            flat.image.width = 2;
            flat.image.height = 2;
            flat.image.rgba.assign(16u, 255u);
            for (std::size_t i = 0; i < 16u; i += 4u) {
                flat.image.rgba[i] = 128u;
                flat.image.rgba[i + 1u] = 128u;
            }
            kotor::Texture ripple;
            ripple.name = "bump_probe_ripple";
            ripple.image.width = 64;
            ripple.image.height = 32;
            ripple.image.rgba.resize(64u * 32u * 4u);
            for (int y = 0; y < 32; ++y) {
                for (int x = 0; x < 64; ++x) {
                    const float phase = static_cast<float>(x % 32) / 32.0f * 6.2831853f + (x >= 32 ? 3.14159265f : 0.0f);
                    const kotor::Vec3 n = kotor::normalize(kotor::Vec3{0.5f * std::sin(phase), 0.0f, 1.0f});
                    std::uint8_t* out = &ripple.image.rgba[static_cast<std::size_t>(y * 64 + x) * 4u];
                    out[0] = static_cast<std::uint8_t>((n.x * 0.5f + 0.5f) * 255.0f);
                    out[1] = 128u;
                    out[2] = static_cast<std::uint8_t>((n.z * 0.5f + 0.5f) * 255.0f);
                    out[3] = 255u;
                }
            }
            probe_.textures.resize(1u);
            probe_.textures[0].clamp = 0;
            probe_.textures.push_back(std::move(stripes));
            probe_.textures.push_back(std::move(flat));
            probe_.textures.push_back(std::move(ripple));
        }
        kotor::TextureBatch& batch = probe_.batches[0];
        batch.envmap = 1u;
        batch.envMask = true;
        batch.envOnlyAlpha = 1.0f;
        batch.blend = kotor::BlendMode::Alpha;
        batch.bumpmap = which == 0 ? 2u : 3u;
        batch.bumpCycleX = which == 0 ? 1 : 2;
        batch.bumpCycleY = 1;
        batch.bumpCycleFps = which == 0 ? 0.0f : 1.0f;
        probe_.clock = which == 2 ? 1.5f : 0.5f;
        backend.setScene(&probe_);
        backend.setCamera(camera_);
        settle_ = 0;
    }

    void measureBump(const CapturedFrame& frame)
    {
        std::vector<std::uint8_t> grey(static_cast<std::size_t>(frame.width)
                                       * static_cast<std::size_t>(frame.height));
        for (std::size_t i = 0; i < grey.size(); ++i) {
            grey[i] = frame.rgba[i * 4u];
        }
        const std::size_t which = variant_ - flagsOrder_.size();
        std::size_t differing = 0;
        const std::vector<std::uint8_t>& against = which == 2 ? rippleGrey_ : flatGrey_;
        for (std::size_t i = 0; i < grey.size() && i < against.size(); ++i) {
            differing += std::abs(static_cast<int>(grey[i]) - static_cast<int>(against[i])) > 30 ? 1u : 0u;
        }
        if (which == 0) {
            flatGrey_ = std::move(grey);
        } else if (which == 1) {
            logInfo(concat("texture wrap check: ripple differs from the flat map on ", differing, " pixels"));
            verdict(differing > 1000u, "bump_ripple_moves_the_reflection");
            rippleGrey_ = std::move(grey);
        } else {
            logInfo(concat("texture wrap check: bump cells differ on ", differing, " pixels"));
            verdict(differing > 200u, "bump_cycle_cell_changes_the_frame");
        }
    }

    // An animated texture on the probe triangle. The second frame has no setScene before it: only
    // the backend's per-frame upload can show the new image.
    void applyProcedural(IRenderBackend& backend, std::size_t which)
    {
        if (which == 0) {
            kotor::Texture stripes;
            stripes.name = "procedural_probe";
            stripes.txi = kotor::parseTxi("proceduretype arturo\ndistort 1\narturowidth 16\narturoheight 16\n"
                                          "distortionamplitude 2\nspeed 6\n");
            stripes.image.width = 64;
            stripes.image.height = 64;
            stripes.image.rgba.resize(64u * 64u * 4u);
            for (int y = 0; y < 64; ++y) {
                for (int x = 0; x < 64; ++x) {
                    const std::uint8_t v = (((x / 2) ^ (y / 2)) & 1) != 0 ? 240 : 20;
                    std::uint8_t* out = &stripes.image.rgba[static_cast<std::size_t>(y * 64 + x) * 4u];
                    out[0] = out[1] = out[2] = v;
                    out[3] = 255;
                }
            }
            probe_.textures.resize(1u);
            probe_.textures[0] = std::move(stripes);
            kotor::TextureBatch& batch = probe_.batches[0];
            batch.envmap = kotor::kNoTexture;
            batch.envMask = false;
            batch.envOnlyAlpha = -1.0f;
            batch.bumpmap = kotor::kNoTexture;
            batch.bumpCycleX = 1;
            batch.bumpCycleY = 1;
            batch.bumpCycleFps = 0.0f;
            batch.blend = kotor::BlendMode::Opaque;
            kotor::updateProceduralTextures(probe_, 0.0f);
            backend.setScene(&probe_);
            backend.setCamera(camera_);
        } else {
            for (int frame = 0; frame < 30; ++frame) {
                kotor::updateProceduralTextures(probe_, 1.0f / 60.0f);
            }
        }
        settle_ = 0;
    }

    // Program 830250 on a flat map under one light at the camera: the same frame without and with
    // the specular term, with texture alpha 0 so that its mask lets it all through.
    void applySpecular(IRenderBackend& backend, std::size_t which)
    {
        if (which == 0) {
            kotor::Texture dark;
            dark.name = "specular_probe";
            dark.image.width = 2;
            dark.image.height = 2;
            dark.image.rgba.assign(16u, 0u);
            kotor::Texture flat;
            flat.name = "specular_probe_flat";
            flat.image.width = 2;
            flat.image.height = 2;
            flat.image.rgba.assign(16u, 255u);
            for (std::size_t i = 0; i < 16u; i += 4u) {
                flat.image.rgba[i] = 128u;
                flat.image.rgba[i + 1u] = 128u;
            }
            // The texture list stays: the backend's per-frame uploads run on the scene it holds.
            probe_.procedurals.clear();
            probe_.textures.resize(1u);
            probe_.textures[0] = std::move(dark);
            probe_.textures.push_back(std::move(flat));
            kotor::TextureBatch& batch = probe_.batches[0];
            batch.lightmap = kotor::kNoTexture;
            batch.bumpmap = 1u;
            batch.bakedLight = true;
            batch.baked = {};
            batch.baked.lights[0].position = camera_.eye;
            batch.baked.lights[0].colour = {1.0f, 1.0f, 1.0f};
            batch.baked.lights[0].quadratic = 0.0f;
        }
        probe_.batches[0].bumpSpecular = which == 0 ? 0.0f : 1.0f;
        backend.setScene(&probe_);
        backend.setCamera(camera_);
        settle_ = 0;
    }

    void measureSpecular(const CapturedFrame& frame)
    {
        std::vector<std::uint8_t> grey(static_cast<std::size_t>(frame.width)
                                       * static_cast<std::size_t>(frame.height));
        for (std::size_t i = 0; i < grey.size(); ++i) {
            grey[i] = frame.rgba[i * 4u];
        }
        const std::size_t which = variant_ - flagsOrder_.size() - kBumpVariants - kProceduralVariants;
        if (which == 0) {
            proceduralGrey_ = std::move(grey);
            return;
        }
        std::size_t differing = 0;
        for (std::size_t i = 0; i < grey.size() && i < proceduralGrey_.size(); ++i) {
            differing += static_cast<int>(grey[i]) - static_cast<int>(proceduralGrey_[i]) > 30 ? 1u : 0u;
        }
        logInfo(concat("texture wrap check: specular brightens ", differing, " pixels"));
        verdict(differing > 200u, "bump_specular_reaches_the_frame");
    }

    void measureProcedural(const CapturedFrame& frame)
    {
        std::vector<std::uint8_t> grey(static_cast<std::size_t>(frame.width)
                                       * static_cast<std::size_t>(frame.height));
        for (std::size_t i = 0; i < grey.size(); ++i) {
            grey[i] = frame.rgba[i * 4u];
        }
        const std::size_t which = variant_ - flagsOrder_.size() - kBumpVariants;
        if (which == 0) {
            proceduralGrey_ = std::move(grey);
            return;
        }
        std::size_t differing = 0;
        for (std::size_t i = 0; i < grey.size() && i < proceduralGrey_.size(); ++i) {
            differing += std::abs(static_cast<int>(grey[i]) - static_cast<int>(proceduralGrey_[i])) > 30 ? 1u : 0u;
        }
        logInfo(concat("texture wrap check: animated texture differs on ", differing, " pixels"));
        verdict(differing > 200u, "animated_texture_reaches_the_frame");
    }

    void finish(IRenderBackend& backend)
    {
        backend.setScene(nullptr);
        logInfo(concat("texture wrap check: ", ok_ ? "PASS" : "FAIL"));
        phase_ = Phase::Done;
    }

    static constexpr std::uint8_t kProbeBlue = 200;
    static constexpr std::size_t kBumpVariants = 3;
    static constexpr std::size_t kProceduralVariants = 2;
    static constexpr std::size_t kSpecularVariants = 2;
    std::vector<std::uint8_t> proceduralGrey_;
    std::vector<std::uint8_t> flatGrey_;
    std::vector<std::uint8_t> rippleGrey_;
    Phase phase_ = Phase::Select;
    bool ok_ = true;
    int frames_ = 0;
    int settle_ = 0;
    std::size_t variant_ = 0;
    // Both axes repeat, both clamp (the old behaviour), U only, V only.
    std::array<std::uint8_t, 4> flagsOrder_{0, 3, 1, 2};
    kotor::Scene probe_;
    SceneCamera camera_;
    float expectedU_ = 0.0f;
    float expectedV_ = 0.0f;
    std::string backend_;
};

// --chargen-preview-test: drives the shipped classsel and portcust screens with pointer
// events through GuiSystem and asserts on the presented frame that each 3D model control
// holds drawn pixels, that they differ between classes and between portraits.
class ChargenPreviewGate {
public:
    // fromMenu: start on the main menu, click New Game and run the whole shipped flow
    // (classsel to the name screen) with pointer events, then expect the first module.
    ChargenPreviewGate(std::string outDir, bool fromMenu)
        : outDir_(std::move(outDir)), fromMenu_(fromMenu)
    {
        if (fromMenu_) {
            phase_ = Phase::MenuWait;
        }
    }

    bool finished() const { return phase_ == Phase::Done; }
    int exitCode() const { return ok_ ? 0 : 77; }

    void step(IRenderBackend& backend, GuiSystem& gui, ChargenGuiState* flowPointer,
              ChargenVisuals& visuals, GameSession& game)
    {
        if (phase_ == Phase::Done) {
            return;
        }
        if (phase_ == Phase::MenuWait || phase_ == Phase::MenuClick || phase_ == Phase::MenuOpen) {
            stepMenu(gui, flowPointer);
            return;
        }
        const bool afterPreviews = phase_ == Phase::AcceptChain || phase_ == Phase::ChainSettle
            || phase_ == Phase::ModuleWait;
        if (flowPointer == nullptr || (visuals.preview == nullptr && !afterPreviews)) {
            check(false, "preview_available");
            phase_ = Phase::Done;
            return;
        }
        ChargenGuiState& flow = *flowPointer;
        ++frames_;
        if (frames_ == 1) {
            // GL arms its pre-swap read on the first request; later captures return the
            // cached presented frame.
            CapturedFrame warm;
            backend.captureFrame(warm);
        }
        if (frames_ > 600) {
            check(false, "gate_timeout");
            phase_ = Phase::Done;
            return;
        }
        switch (phase_) {
        case Phase::ClassWait:
            if (frames_ >= 8) {
                classScreen(backend, visuals);
                // BTN_SEL1 = male Scoundrel (006dc3c0): the class of the retail walk, so the captured frames pair by class.
                click(gui, "BTN_SEL1");
                phase_ = Phase::ClassClick;
            }
            break;
        case Phase::ClassClick:
            if (clickStep(gui)) {
                phase_ = Phase::HubChoiceWait;
                frames_ = 0;
            }
            break;
        case Phase::HubChoiceWait:
            // Retail 006eb420: the class pick opens MAINCG with Quick or Custom, the portrait, the model
            // in its smoke, the scores blank and Quick's help (241) in LB_DESC. Fails on the old flow,
            // which went from the class straight to the portrait screen.
            if (gui.screenName() == "maincg_qorcpnl" && frames_ >= 12) {
                CapturedFrame shot;
                capture(backend, shot, "maincg_choice");
                const auto& tlk = game.localization().tlk();
                check(!gui.state("PORTRAIT_LBL").fill.empty(), "hub_portrait");
                check(gui.state("LBL_CLASS").text == game.rules().className(flow.chargen.classId()), "hub_class_name");
                check(gui.state("LB_DESC").items.size() == 1 && gui.state("LB_DESC").items[0].text == tlk.text(241),
                      "hub_quick_help");
                check(gui.state("STR_AB_LBL").text.empty() && !gui.state("OLD_LBL").visible, "hub_scores_blank");
                const auto model = visuals.rects.find("MODEL_LBL");
                check(model != visuals.rects.end() && !shot.rgba.empty() && drawnShare(shot, model->second) > 0.5,
                      "hub_model_drawn");
                click(gui, "CUST_CHAR_BTN");
                phase_ = Phase::HubChoiceClick;
            } else if (frames_ >= 200) {
                check(false, "hub_opens_after_class");
                phase_ = Phase::Done;
            }
            break;
        case Phase::HubChoiceClick:
            if (clickStep(gui)) {
                phase_ = Phase::HubCustomWait;
                frames_ = 0;
            }
            break;
        case Phase::HubCustomWait:
            if (gui.screenName() == "maincg_custpnl" && frames_ >= 8) {
                CapturedFrame shot;
                capture(backend, shot, "maincg_custom");
                check(flow.customStep == 0 && gui.state("LBL_1").marked && !gui.state("LBL_2").marked,
                      "hub_custom_first_step_lit");
                click(gui, "BTN_STEPNAME1");
                phase_ = Phase::HubCustomClick;
            } else if (frames_ >= 200) {
                check(false, "hub_custom_opens");
                phase_ = Phase::Done;
            }
            break;
        case Phase::HubCustomClick:
            if (clickStep(gui)) {
                phase_ = Phase::PortraitWait;
                frames_ = 0;
            }
            break;
        case Phase::PortraitWait:
            if (gui.screenName() == "portcust" && frames_ >= 8) {
                first_ = portraitScreen(backend, visuals, "portrait_a");
                firstIndex_ = flow.chargen.portraitIndex();
                click(gui, "BTN_ARRR");
                phase_ = Phase::PortraitClick;
            }
            break;
        case Phase::PortraitClick:
            if (clickStep(gui)) {
                phase_ = Phase::CycleWait;
                frames_ = 0;
            }
            break;
        case Phase::CycleWait:
            if (frames_ >= 8) {
                check(flow.chargen.portraitIndex() == firstIndex_ + 1, "cycled_portrait_index");
                const CapturedFrame second = portraitScreen(backend, visuals, "portrait_b");
                check(differs(first_, second, visuals.rects["LBL_HEAD"], 0.01), "head_changes");
                if (fromMenu_) {
                    chainIndex_ = 0;
                    phase_ = Phase::AcceptChain;
                    startChainClick(gui);
                } else {
                    phase_ = Phase::Done;
                }
            }
            break;
        case Phase::AcceptChain:
            if (clickStep(gui)) {
                phase_ = Phase::ChainSettle;
                frames_ = 0;
            }
            break;
        case Phase::ChainSettle:
            if (frames_ >= 4) {
                const ChainStep& done = kChain[chainIndex_];
                check(std::string(done.expectScreen).empty()
                          || gui.screenName() == done.expectScreen,
                      "chain_" + std::to_string(chainIndex_) + "_" + done.tag + "_screen");
                const std::string shown = done.expectScreen;
                if (shown == "abchrgen" || shown == "skchrgen" || shown == "ftchrgen") {
                    // The screen carries the build's numbers (the file's labels are empty).
                    const GuiControlState points = gui.state(shown == "ftchrgen" ? "STD_REMAINING_SELECTIONS_LBL"
                                                                                  : "REMAINING_SELECTIONS_LBL");
                    check(points.hasText && !points.text.empty() && !gui.state("MAIN_TITLE_LBL").text.empty(),
                          shown + "_shows_points");
                    CapturedFrame shot;
                    capture(backend, shot, shown.c_str());
                }
                if (shown == "skillinfo") {
                    CapturedFrame shot;
                    capture(backend, shot, "feats_granted");
                }
                if (shown == "maincg_custpnl") {
                    // Back on MAINCG: the step after the one accepted is lit, and from the attributes on the
                    // scores, vitality, defence and saves are shown (006ef500 -> 006eac30).
                    const int lit = flow.customStep;
                    check(gui.state("LBL_" + std::to_string(lit + 1)).marked
                              && !gui.state("LBL_" + std::to_string(lit == 0 ? 2 : lit)).marked,
                          "hub_step_" + std::to_string(lit + 1) + "_lit");
                    if (lit >= 2) {
                        check(!gui.state("STR_AB_LBL").text.empty() && !gui.state("LBL_VIT").text.empty()
                                  && !gui.state("NEW_REFL_LBL").text.empty(),
                              "hub_scores_after_attributes");
                    }
                    if (lit == 5) {
                        check(gui.state("LBL_NAME").text == flow.chargen.name(), "hub_shows_name");
                    }
                    CapturedFrame shot;
                    capture(backend, shot, ("maincg_custom_step" + std::to_string(lit + 1)).c_str());
                }
                if (shown == "name") {
                    // The shipped name screen: its box shows the default, and real key and text events
                    // (SDL, as the keyboard sends them) replace it.
                    if (!nameTyped_) {
                        CapturedFrame shot;
                        capture(backend, shot, "name");
                        check(gui.state("NAME_BOX_EDIT").text.size() > 3
                                  && gui.state("NAME_BOX_EDIT").text.rfind("Player", 0) != 0
                                  && !gui.state("MAIN_TITLE_LBL").text.empty(),
                              "name_box_shows_a_generated_name");
                        for (int i = 0; i < 18; ++i) {
                            SDL_Event key{};
                            key.type = SDL_EVENT_KEY_DOWN;
                            key.key.key = SDLK_BACKSPACE;
                            key.key.scancode = SDL_SCANCODE_BACKSPACE;
                            SDL_PushEvent(&key);
                        }
                        static const char typed[] = "Ney";
                        SDL_Event text{};
                        text.type = SDL_EVENT_TEXT_INPUT;
                        text.text.text = typed;
                        SDL_PushEvent(&text);
                        nameTyped_ = true;
                        frames_ = 0;
                        break;
                    }
                    const std::string boxText = gui.state("NAME_BOX_EDIT").text;
                    check(boxText.rfind("Ney", 0) == 0 && boxText.size() <= 4, "name_box_shows_the_typed_name");
                }
                ++chainIndex_;
                if (chainIndex_ >= kChain.size()) {
                    phase_ = Phase::ModuleWait;
                    frames_ = 0;
                } else {
                    phase_ = Phase::AcceptChain;
                    startChainClick(gui);
                }
            }
            break;
        case Phase::ModuleWait:
            if (lowerCase(game.module()) == "end_m01aa") {
                check(flow.finished && !flow.active, "flow_finished");
                check(game.character().classId == 2 && game.character().gender == 0,
                      "character_applied");
                check(game.character().name == "NEY", "name_applied");
                check(game.playerEntity() != static_cast<std::size_t>(-1), "avatar_in_module");
                check(!game.scene().entities.empty(), "first_module_scene");
                phase_ = Phase::Done;
            } else if (frames_ >= 300) {
                check(false, "first_module_entered");
                phase_ = Phase::Done;
            }
            break;
        case Phase::MenuWait:
        case Phase::MenuClick:
        case Phase::MenuOpen:
        case Phase::Done:
            break;
        }
    }

private:
    enum class Phase {
        MenuWait, MenuClick, MenuOpen,
        ClassWait, ClassClick, HubChoiceWait, HubChoiceClick, HubCustomWait, HubCustomClick,
        PortraitWait, PortraitClick, CycleWait,
        AcceptChain, ChainSettle, ModuleWait, Done
    };

    struct ChainStep {
        const char* tag;
        const char* expectScreen; // screen shown after the click ("" = not checked)
    };
    // Custom (CUSTPNL): each step screen's Accept goes back to MAINCG with the next step lit, and the
    // next numbered button opens it; Play (step 6) starts the game.
    // The feats screen opens under the granted-feats box (006f3460); its OK uncovers the screen.
    static constexpr std::array<ChainStep, 12> kChain{{
        {"BTN_ACCEPT", "maincg_custpnl"}, {"BTN_STEPNAME2", "abchrgen"}, {"BTN_ACCEPT", "maincg_custpnl"},
        {"BTN_STEPNAME3", "skchrgen"}, {"BTN_ACCEPT", "maincg_custpnl"}, {"BTN_STEPNAME4", "skillinfo"},
        {"BTN_OK", "ftchrgen"},
        {"BTN_SELECT", ""}, {"BTN_ACCEPT", "maincg_custpnl"}, {"BTN_STEPNAME5", "name"},
        {"END_BTN", "maincg_custpnl"}, {"BTN_STEPNAME6", ""}}};

    static std::string lowerCase(std::string value)
    {
        std::transform(value.begin(), value.end(), value.begin(),
                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        return value;
    }

    void startChainClick(GuiSystem& gui) { click(gui, kChain[chainIndex_].tag); }

    // Main menu: wait, click BTN_NEWGAME, then let the flow open classsel.
    void stepMenu(GuiSystem& gui, ChargenGuiState* flow)
    {
        ++frames_;
        if (frames_ > 600) {
            check(false, "menu_timeout");
            phase_ = Phase::Done;
            return;
        }
        switch (phase_) {
        case Phase::MenuWait:
            if (frames_ >= 8) {
                check(gui.screenName() == "mainmenu", "menu_screen");
                click(gui, "BTN_NEWGAME");
                phase_ = Phase::MenuClick;
            }
            break;
        case Phase::MenuClick:
            if (clickStep(gui)) {
                phase_ = Phase::MenuOpen;
                frames_ = 0;
            }
            break;
        default:
            if (frames_ >= 3 && gui.screenName() == "classsel" && flow != nullptr
                && flow->active) {
                check(true, "new_game_opens_classsel");
                phase_ = Phase::ClassWait;
                frames_ = 0;
            }
            break;
        }
    }

    void check(bool condition, const std::string& label)
    {
        logInfo(concat("chargen_preview: ", label, "=", condition ? 1 : 0));
        ok_ = ok_ && condition;
    }

    static bool near(std::uint8_t a, std::uint8_t b, int tolerance)
    {
        return std::abs(static_cast<int>(a) - static_cast<int>(b)) <= tolerance;
    }

    // Share of the rectangle's pixels that differ from the view clear colour.
    static double drawnShare(const CapturedFrame& frame, const PreviewRect& rect)
    {
        const std::uint8_t clear[3] = {5, 5, 10}; // PreviewView::background in bytes
        long long total = 0;
        long long drawn = 0;
        for (int y = std::max(rect.y + 2, 0); y < std::min(rect.y + rect.height - 2, frame.height);
             ++y) {
            for (int x = std::max(rect.x + 2, 0);
                 x < std::min(rect.x + rect.width - 2, frame.width); ++x) {
                const std::uint8_t* pixel =
                    &frame.rgba[(static_cast<std::size_t>(y) * static_cast<std::size_t>(frame.width)
                                 + static_cast<std::size_t>(x)) * 4];
                ++total;
                if (!near(pixel[0], clear[0], 10) || !near(pixel[1], clear[1], 10)
                    || !near(pixel[2], clear[2], 10)) {
                    ++drawn;
                }
            }
        }
        return total > 0 ? static_cast<double>(drawn) / static_cast<double>(total) : 0.0;
    }

    // Share of pixels inside `rect` that differ noticeably between two frames.
    static double differenceShare(const CapturedFrame& a, const CapturedFrame& b,
                                  const PreviewRect& rect)
    {
        if (a.width != b.width || a.height != b.height) {
            return 1.0;
        }
        long long total = 0;
        long long changed = 0;
        for (int y = std::max(rect.y + 2, 0); y < std::min(rect.y + rect.height - 2, a.height);
             ++y) {
            for (int x = std::max(rect.x + 2, 0); x < std::min(rect.x + rect.width - 2, a.width);
                 ++x) {
                const std::size_t at = (static_cast<std::size_t>(y) * static_cast<std::size_t>(a.width)
                                    + static_cast<std::size_t>(x)) * 4;
                ++total;
                if (!near(a.rgba[at], b.rgba[at], 24) || !near(a.rgba[at + 1], b.rgba[at + 1], 24)
                    || !near(a.rgba[at + 2], b.rgba[at + 2], 24)) {
                    ++changed;
                }
            }
        }
        return total > 0 ? static_cast<double>(changed) / static_cast<double>(total) : 0.0;
    }

    static bool differs(const CapturedFrame& a, const CapturedFrame& b, const PreviewRect& rect,
                        double share)
    {
        return differenceShare(a, b, rect) > share;
    }

    // Compares the same rectangle of two frames cropped from one capture: the
    // second rectangle is moved onto the first so two controls can be compared.
    static double crossDifference(const CapturedFrame& frame, const PreviewRect& left,
                                  const PreviewRect& right)
    {
        const int width = std::min(left.width, right.width) - 4;
        const int height = std::min(left.height, right.height) - 4;
        long long changed = 0;
        long long total = 0;
        for (int y = 0; y < height; ++y) {
            for (int x = 0; x < width; ++x) {
                const int ax = left.x + 2 + x;
                const int ay = left.y + 2 + y;
                const int bx = right.x + 2 + x;
                const int by = right.y + 2 + y;
                if (ax >= frame.width || ay >= frame.height || bx >= frame.width
                    || by >= frame.height) {
                    continue;
                }
                const std::size_t a = (static_cast<std::size_t>(ay) * static_cast<std::size_t>(frame.width)
                                    + static_cast<std::size_t>(ax)) * 4;
                const std::size_t b = (static_cast<std::size_t>(by) * static_cast<std::size_t>(frame.width)
                                    + static_cast<std::size_t>(bx)) * 4;
                ++total;
                if (!near(frame.rgba[a], frame.rgba[b], 24)
                    || !near(frame.rgba[a + 1], frame.rgba[b + 1], 24)
                    || !near(frame.rgba[a + 2], frame.rgba[b + 2], 24)) {
                    ++changed;
                }
            }
        }
        return total > 0 ? static_cast<double>(changed) / static_cast<double>(total) : 0.0;
    }

    bool capture(IRenderBackend& backend, CapturedFrame& frame, const char* name)
    {
        if (!backend.captureFrame(frame) || frame.rgba.empty()) {
            check(false, std::string("capture_") + name);
            return false;
        }
        if (!outDir_.empty()) {
            std::error_code ignored;
            std::filesystem::create_directories(outDir_, ignored);
            writeBmpTopDown(std::filesystem::path(outDir_) / (std::string(name) + ".bmp"),
                            frame.width, frame.height, frame.rgba);
        }
        return true;
    }

    void classScreen(IRenderBackend& backend, ChargenVisuals& visuals)
    {
        CapturedFrame frame;
        if (!capture(backend, frame, "classsel")) {
            return;
        }
        for (int slot = 1; slot <= 6; ++slot) {
            const std::string tag = "3D_MODEL" + std::to_string(slot);
            const auto found = visuals.rects.find(tag);
            check(found != visuals.rects.end(), tag + "_rect");
            if (found == visuals.rects.end()) {
                continue;
            }
            const double share = drawnShare(frame, found->second);
            logInfo(concat("chargen_preview: ", tag, " drawn share ", share));
            check(share > 0.03, tag + "_drawn");
        }
        // BTN_SEL2 = male Scout and BTN_SEL3 = male Soldier have equal rectangles;
        // BTN_SEL3 and BTN_SEL4 = female Soldier differ by gender only.
        if (visuals.rects.count("3D_MODEL2") && visuals.rects.count("3D_MODEL3")
            && visuals.rects.count("3D_MODEL4")) {
            const double classes = crossDifference(frame, visuals.rects["3D_MODEL2"],
                                                   visuals.rects["3D_MODEL3"]);
            const double genders = crossDifference(frame, visuals.rects["3D_MODEL3"],
                                                   visuals.rects["3D_MODEL4"]);
            logInfo(concat("chargen_preview: scout vs soldier ", classes, " male vs female ",
                           genders));
            check(classes > 0.02, "classes_differ");
            check(genders > 0.02, "genders_differ");
        }
    }

    CapturedFrame portraitScreen(IRenderBackend& backend, ChargenVisuals& visuals,
                                 const char* name)
    {
        CapturedFrame frame;
        if (!capture(backend, frame, name)) {
            return frame;
        }
        const auto head = visuals.rects.find("LBL_HEAD");
        check(head != visuals.rects.end(), std::string(name) + "_head_rect");
        if (head != visuals.rects.end()) {
            const double share = drawnShare(frame, head->second);
            logInfo(concat("chargen_preview: ", name, " head drawn share ", share));
            check(share > 0.02, std::string(name) + "_head_drawn");
        }
        return frame;
    }

    void click(GuiSystem& gui, const std::string& tag)
    {
        clickTag_ = tag;
        clickState_ = 0;
        const kotor::GuiControl* control = findControl(gui.screen(), tag);
        if (control == nullptr) {
            check(false, "click_target_" + tag);
            clickState_ = 3;
            return;
        }
        clickX_ = static_cast<float>(control->extent.left + control->extent.width / 2);
        clickY_ = static_cast<float>(control->extent.top + control->extent.height / 2);
    }

    // pointer move, down, up on consecutive frames; true once the release was sent.
    bool clickStep(GuiSystem& gui)
    {
        switch (clickState_) {
        case 0:
            gui.pointerMove(clickX_, clickY_);
            break;
        case 1:
            gui.pointerDown(clickX_, clickY_);
            break;
        case 2:
            check(gui.pointerUp(clickX_, clickY_), "click_" + clickTag_);
            break;
        default:
            return true;
        }
        return ++clickState_ > 2;
    }

    static const kotor::GuiControl* findControl(const kotor::GuiScreen* screen,
                                                const std::string& tag)
    {
        if (screen == nullptr) {
            return nullptr;
        }
        std::function<const kotor::GuiControl*(const kotor::GuiControl&)> search =
            [&](const kotor::GuiControl& control) -> const kotor::GuiControl* {
            if (control.tag == tag) {
                return &control;
            }
            for (const kotor::GuiControl& child : control.children) {
                if (const kotor::GuiControl* hit = search(child)) {
                    return hit;
                }
            }
            return nullptr;
        };
        for (const kotor::GuiControl& control : screen->controls) {
            if (const kotor::GuiControl* hit = search(control)) {
                return hit;
            }
        }
        return nullptr;
    }

    std::string outDir_;
    bool fromMenu_ = false;
    bool nameTyped_ = false; // the name screen has been typed into with real SDL events
    std::size_t chainIndex_ = 0;
    Phase phase_ = Phase::ClassWait;
    int frames_ = 0;
    bool ok_ = true;
    std::string clickTag_;
    int clickState_ = 3;
    float clickX_ = 0.0f;
    float clickY_ = 0.0f;
    CapturedFrame first_;
    int firstIndex_ = 0;
};

} // namespace
} // namespace app_detail
} // namespace ke
