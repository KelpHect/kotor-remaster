#include "render/RemasterSettings.h"

#include <algorithm>
#include <cstdlib>
#include <fstream>
#include <sstream>
#include <string_view>

namespace ke {

bool applyRemasterKey(const std::string& key, float value, RemasterSettings& out)
{
    const bool on = value != 0.0f;
    if (key == "enabled") {
        out.enabled = on;
    } else if (key == "upscaler") {
        const int index = static_cast<int>(value);
        out.upscaler = index == 1 ? RemasterUpscaler::Fsr : index == 2 ? RemasterUpscaler::Fsr3 : RemasterUpscaler::Bilinear;
    } else if (key == "quality") {
        out.quality = static_cast<RemasterQuality>(std::clamp(static_cast<int>(value), 0, 5));
    } else if (key == "render_scale") {
        // Percent in the file (settings.ini keeps numbers), a fraction on the command line.
        out.renderScale = std::clamp(value > 1.0f ? value / 100.0f : value, 0.25f, 1.0f);
    } else if (key == "sharpness") {
        out.sharpness = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 1.0f);
    } else if (key == "jitter") {
        out.jitter = on;
    } else if (key == "motion_vectors") {
        out.motionVectors = on;
    } else if (key == "frame_generation") {
        out.frameGeneration = on;
    } else if (key == "present_fps") {
        out.presentFps = std::clamp(static_cast<int>(value), 0, 1000);
    } else if (key == "cinematic_pillarbox") {
        out.cinematicPillarbox = on;
    } else if (key == "rt_shadows") {
        out.rayTracing.shadows = on;
    } else if (key == "rt_ao") {
        out.rayTracing.ao = on;
    } else if (key == "rt_reflections") {
        out.rayTracing.reflections = on;
    } else if (key == "rt_gi") {
        out.rayTracing.gi = on;
    } else if (key == "shadow_maps") {
        out.rayTracing.shadowMaps = on;
    } else if (key == "rt_denoiser") {
        static constexpr const char* names[] = {"auto", "svgf", "none", "amd"};
        out.rayTracing.denoiser = names[std::clamp(static_cast<int>(value), 0, 3)];
    } else if (key == "rt_ao_rays") {
        out.rayTracing.aoRays = std::clamp(static_cast<int>(value), 1, 16);
    } else if (key == "rt_gi_strength") {
        out.rayTracing.giStrength = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 2.0f);
    } else if (key == "rt_soft_shadows") {
        out.rayTracing.softShadows = on;
    } else if (key == "rt_shadow_rays") {
        out.rayTracing.shadowRays = std::clamp(static_cast<int>(value), 1, 16);
    } else if (key == "rt_light_radius") {
        out.rayTracing.lightRadius = std::clamp(value / 100.0f, 0.0f, 2.0f);
    } else if (key == "rt_emissive") {
        out.rayTracing.emissive = on;
    } else if (key == "rt_emissive_threshold") {
        out.rayTracing.emissiveThreshold = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 1.0f);
    } else if (key == "rt_emissive_strength") {
        out.rayTracing.emissiveStrength = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 8.0f);
    } else if (key == "rt_shadow_strength") {
        out.rayTracing.shadowStrength = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 1.0f);
    } else if (key == "pt") {
        out.rayTracing.pathTracing = on;
    } else if (key == "pt_reference") {
        out.rayTracing.ptReference = on;
    } else if (key == "rt_caustics") {
        out.rayTracing.caustics = on;
    } else if (key == "pt_bounces") {
        out.rayTracing.ptBounces = std::clamp(static_cast<int>(value), 1, 16);
    } else if (key == "pt_spp") {
        out.rayTracing.ptSamples = std::clamp(static_cast<int>(value), 1, 16);
    } else if (key == "pt_restir") {
        out.rayTracing.ptRestir = on;
    } else if (key == "pt_sun") {
        out.rayTracing.ptSun = on;
    } else if (key == "pt_exposure") {
        out.rayTracing.ptExposure = std::clamp(value > 8.0f ? value / 100.0f : value, 0.05f, 8.0f);
    } else if (key == "rt_caustic_strength") {
        out.rayTracing.causticStrength = std::clamp(value > 4.0f ? value / 100.0f : value, 0.0f, 4.0f);
    } else if (key == "rt_caustic_photons") {
        out.rayTracing.causticPhotons = std::clamp(static_cast<int>(value), 14, 20);
    } else {
        return false;
    }
    return true;
}

bool readRemasterSettings(const std::filesystem::path& path, RemasterSettings& out)
{
    std::ifstream file(path);
    if (!file) {
        return false;
    }
    bool any = false;
    std::string line;
    constexpr std::string_view prefix = "remaster.";
    while (std::getline(file, line)) {
        const std::size_t equals = line.find('=');
        if (equals == std::string::npos || line.compare(0, prefix.size(), prefix) != 0) {
            continue;
        }
        const std::string key = line.substr(prefix.size(), equals - prefix.size());
        const float value = std::strtof(line.c_str() + equals + 1, nullptr);
        any = applyRemasterKey(key, value, out) || any;
    }
    return any;
}

bool applyRemasterArg(const std::string& name, const std::string& value, RemasterSettings& out)
{
    const auto number = [&](float& result) {
        char* end = nullptr;
        result = std::strtof(value.c_str(), &end);
        return !value.empty() && end != nullptr && *end == '\0';
    };
    float n = 0.0f;
    if (name == "--remaster") {
        out.enabled = true;
    } else if (name == "--remaster-no-jitter") {
        out.jitter = false;
    } else if (name == "--remaster-no-mv") {
        out.motionVectors = false;
    } else if (name == "--remaster-framegen") {
        out.frameGeneration = true;
    } else if (name == "--remaster-pillarbox") {
        out.cinematicPillarbox = true;
    } else if (name == "--rt-shadows") {
        out.rayTracing.shadows = true;
    } else if (name == "--rt-ao") {
        out.rayTracing.ao = true;
    } else if (name == "--rt-reflections") {
        out.rayTracing.reflections = true;
    } else if (name == "--rt-gi") {
        out.rayTracing.gi = true;
    } else if (name == "--shadow-maps") {
        out.rayTracing.shadowMaps = true;
    } else if (name == "--rt-soft-shadows") {
        out.rayTracing.softShadows = true;
    } else if (name == "--rt-emissive") {
        out.rayTracing.emissive = true;
    } else if (name == "--rt-unsupported") {
        out.rayTracing.forceUnsupported = true;
    } else if (name == "--rt-stats") {
        out.rayTracing.stats = true;
    } else if (name == "--pt") {
        out.rayTracing.pathTracing = true;
    } else if (name == "--pt-reference") {
        out.rayTracing.pathTracing = true;
        out.rayTracing.ptReference = true;
    } else if (name == "--rt-caustics") {
        out.rayTracing.caustics = true;
    } else if (name == "--pt-no-restir") {
        out.rayTracing.ptRestir = false;
    } else if (name == "--pt-no-sun") {
        out.rayTracing.ptSun = false;
    } else if (name == "--pt-bounces") {
        return number(n) && n >= 1.0f && applyRemasterKey("pt_bounces", n, out);
    } else if (name == "--pt-spp") {
        return number(n) && n >= 1.0f && applyRemasterKey("pt_spp", n, out);
    } else if (name == "--pt-exposure") {
        return number(n) && n > 0.0f && applyRemasterKey("pt_exposure", n, out);
    } else if (name == "--rt-caustic-strength") {
        return number(n) && n >= 0.0f && applyRemasterKey("rt_caustic_strength", n, out);
    } else if (name == "--rt-denoiser") {
        if (value != "auto" && value != "svgf" && value != "none" && value != "amd") {
            return false;
        }
        out.rayTracing.denoiser = value;
    } else if (name == "--rt-ao-rays") {
        return number(n) && n >= 1.0f && applyRemasterKey("rt_ao_rays", n, out);
    } else if (name == "--rt-shadow-rays") {
        return number(n) && n >= 1.0f && applyRemasterKey("rt_shadow_rays", n, out);
    } else if (name == "--remaster-upscaler") {
        return parseRemasterUpscaler(value, out.upscaler);
    } else if (name == "--remaster-quality") {
        return parseRemasterQuality(value, out.quality);
    } else if (name == "--remaster-debug-view") {
        return parseRemasterDebugView(value, out.debugView);
    } else if (name == "--remaster-scale") {
        return number(n) && applyRemasterKey("render_scale", n, out);
    } else if (name == "--remaster-sharpness") {
        return number(n) && applyRemasterKey("sharpness", n, out);
    } else if (name == "--remaster-fps") {
        return number(n) && applyRemasterKey("present_fps", n, out);
    } else {
        return false;
    }
    return true;
}

bool parseRemasterUpscaler(const std::string& text, RemasterUpscaler& out)
{
    if (text == "bilinear" || text == "none" || text == "off") {
        out = RemasterUpscaler::Bilinear;
    } else if (text == "fsr" || text == "fsr4" || text == "auto") {
        out = RemasterUpscaler::Fsr;
    } else if (text == "fsr3") {
        out = RemasterUpscaler::Fsr3;
    } else {
        return false;
    }
    return true;
}

bool parseRemasterQuality(const std::string& text, RemasterQuality& out)
{
    static constexpr const char* names[] = {"native", "quality", "balanced", "performance", "ultra", "custom"};
    for (int i = 0; i < 6; ++i) {
        if (text == names[i]) {
            out = static_cast<RemasterQuality>(i);
            return true;
        }
    }
    return false;
}

bool parseRemasterDebugView(const std::string& text, RemasterDebugView& out)
{
    if (text == "none") {
        out = RemasterDebugView::None;
    } else if (text == "mv" || text == "motion") {
        out = RemasterDebugView::MotionVectors;
    } else if (text == "reactive") {
        out = RemasterDebugView::Reactive;
    } else if (text == "depth") {
        out = RemasterDebugView::Depth;
    } else {
        return false;
    }
    return true;
}

const char* remasterUpscalerName(RemasterUpscaler upscaler)
{
    switch (upscaler) {
    case RemasterUpscaler::Fsr: return "fsr";
    case RemasterUpscaler::Fsr3: return "fsr3";
    case RemasterUpscaler::Bilinear: break;
    }
    return "bilinear";
}

const char* remasterQualityName(RemasterQuality quality)
{
    switch (quality) {
    case RemasterQuality::NativeAA: return "native";
    case RemasterQuality::Quality: return "quality";
    case RemasterQuality::Balanced: return "balanced";
    case RemasterQuality::Performance: return "performance";
    case RemasterQuality::UltraPerformance: return "ultra";
    case RemasterQuality::Custom: break;
    }
    return "custom";
}

float remasterUpscaleRatio(const RemasterSettings& settings)
{
    // FSR API scaling modes (super-resolution-ml.md "Scaling modes"); Bilinear always uses renderScale.
    if (settings.upscaler == RemasterUpscaler::Bilinear || settings.quality == RemasterQuality::Custom) {
        return 1.0f / std::clamp(settings.renderScale, 0.25f, 1.0f);
    }
    switch (settings.quality) {
    case RemasterQuality::NativeAA: return 1.0f;
    case RemasterQuality::Quality: return 1.5f;
    case RemasterQuality::Balanced: return 1.7f;
    case RemasterQuality::Performance: return 2.0f;
    case RemasterQuality::UltraPerformance: return 3.0f;
    case RemasterQuality::Custom: break;
    }
    return 1.0f;
}

std::string describeRemaster(const RemasterSettings& settings)
{
    if (!settings.enabled) {
        return "off (Classic)";
    }
    std::ostringstream out;
    out << "on, upscaler " << remasterUpscalerName(settings.upscaler) << " " << remasterQualityName(settings.quality)
        << " ratio " << remasterUpscaleRatio(settings) << ", sharpness " << settings.sharpness
        << ", jitter " << (settings.jitter ? "on" : "off") << ", motion vectors "
        << (settings.motionVectors ? "on" : "off") << ", frame generation "
        << (settings.frameGeneration ? "on" : "off") << ", present fps " << settings.presentFps;
    const RayTracingSettings& rt = settings.rayTracing;
    if (rt.anyAsked()) {
        out << ", ray tracing asked:" << (rt.shadows ? " shadows" : "") << (rt.ao ? " ao" : "")
            << (rt.reflections ? " reflections" : "") << (rt.gi ? " gi" : "") << (rt.shadowMaps ? " shadow-maps" : "")
            << (rt.softShadows ? " soft-shadows" : "") << (rt.emissive ? " emissive" : "")
            << (rt.pathTracing ? (rt.ptReference ? " pt-reference" : " pt") : "") << (rt.caustics ? " caustics" : "");
    }
    return out.str();
}

} // namespace ke
