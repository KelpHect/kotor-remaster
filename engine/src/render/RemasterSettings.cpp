#include "render/RemasterSettings.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <sstream>
#include <string_view>
#include <vector>

namespace ke {

namespace {

std::string concatHdr(const char* key, float value)
{
    std::ostringstream out;
    out << key << value;
    return out.str();
}

} // namespace

bool applyRemasterKey(const std::string& key, float value, RemasterSettings& out)
{
    // NaN passes every std::clamp below unchanged (and NaN or infinity cast to int is undefined): a value
    // that is not a finite number ("nan", "inf", 1e999 in settings.ini or on the command line) is refused,
    // so every setting keeps a value inside its range.
    if (!std::isfinite(value)) {
        return false;
    }
    const bool on = value != 0.0f;
    if (key == "enabled") {
        out.enabled = on;
    } else if (key == "upscaler") {
        const int index = static_cast<int>(value);
        out.upscaler = index == 0 ? RemasterUpscaler::Bilinear : RemasterUpscaler::Fsr; // 2: fsr3 in older files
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
    } else if (key == "volumetrics") {
        out.volumetrics = on;
    } else if (key == "culling") {
        out.culling = on;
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
    } else if (key == "rt_quality") {
        out.rayTracing.quality = std::clamp(static_cast<int>(value), -1, 3);
    } else if (key == "rt_budget_ms") {
        out.rayTracing.budgetMs = std::clamp(value, 4.0f, 100.0f);
    } else if (key == "rt_gi_pool") {
        out.rayTracing.giPool = std::clamp(static_cast<int>(value), -1, 1);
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
        out.rayTracing.ptBounces = std::clamp(static_cast<int>(value), 1, 8); // the shader's kMaxBounces
    } else if (key == "pt_spp") {
        out.rayTracing.ptSamples = std::clamp(static_cast<int>(value), 1, 4); // the shader's kMaxSamples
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
    } else if (key == "hdr") {
        const int index = static_cast<int>(value);
        out.hdr = index == 1 ? RemasterHdr::Hdr10 : index == 2 ? RemasterHdr::ScRgb : RemasterHdr::Off;
    } else if (key == "hdr_paper_white") {
        out.hdrPaperWhite = std::clamp(value, 80.0f, 500.0f);
    } else if (key == "hdr_peak") {
        out.hdrPeak = value <= 0.0f ? 0.0f : std::clamp(value, 200.0f, 10000.0f);
    } else if (key == "hdr_black") {
        out.hdrBlack = std::clamp(value, 0.0f, 1.0f);
    } else if (key == "hdr_wide_gamut") {
        out.hdrWideGamut = on;
    } else if (key == "msaa") {
        out.msaa = std::clamp(static_cast<int>(value), 1, 64);
    } else if (key == "anisotropy") {
        out.anisotropy = std::clamp(static_cast<int>(value), 1, 64);
    } else if (key == "ao") {
        out.ao = on;
    } else if (key == "ao_radius") {
        out.aoRadius = std::clamp(value, 0.05f, 10.0f);
    } else if (key == "ao_strength") {
        out.aoStrength = std::clamp(value, 0.0f, 2.0f);
    } else if (key == "bloom") {
        out.bloom = on;
    } else if (key == "bloom_intensity") {
        out.bloomIntensity = std::clamp(value > 1.0f ? value / 100.0f : value, 0.0f, 1.0f);
    } else if (key == "tonemap") {
        out.tonemap = on;
    } else if (key == "bloom_knee") {
        out.bloomKnee = std::clamp(value, 0.0f, 4.0f);
    } else if (key == "debug_materials") {
        out.debugMaterials = on;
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
        if (key == "hires_textures" || key == "scene_light" || key == "scene_light_dir"
            || key == "materials" || key == "pbr_dir") {
            std::string folder = line.substr(equals + 1);
            while (!folder.empty() && (folder.back() == '\r' || folder.back() == ' ')) {
                folder.pop_back();
            }
            (key == "materials"        ? out.materials
             : key == "pbr_dir"        ? out.pbrDir
             : key == "hires_textures" ? out.hiresTextures
             : key == "scene_light"    ? out.sceneLight
                                       : out.sceneLightDir) =
                std::filesystem::path(folder);
            any = true;
            continue;
        }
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
    } else if (name == "--rt-full-workload") {
        out.rayTracing.fullWorkload = true;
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
    } else if (name == "--rt-quality") {
        const int level = value == "auto" ? -1 : value == "base" ? 0 : value == "medium" ? 1 : value == "high" ? 2
            : value == "ultra" ? 3 : -2;
        if (level < -1) {
            return false;
        }
        out.rayTracing.quality = level;
    } else if (name == "--rt-gi-pool") {
        const int pool = value == "auto" ? -1 : value == "off" ? 0 : value == "on" ? 1 : -2;
        if (pool < -1) {
            return false;
        }
        out.rayTracing.giPool = pool;
    } else if (name == "--rt-budget-ms") {
        return number(n) && n >= 4.0f && n <= 100.0f && applyRemasterKey("rt_budget_ms", n, out);
    } else if (name == "--rt-ao-rays") {
        return number(n) && n >= 1.0f && applyRemasterKey("rt_ao_rays", n, out);
    } else if (name == "--rt-shadow-rays") {
        return number(n) && n >= 1.0f && applyRemasterKey("rt_shadow_rays", n, out);
    } else if (name == "--remaster-hdr-calibrate") {
        out.hdrCalibrate = true;
    } else if (name == "--remaster-options") {
        out.optionsPanel = true;
    } else if (name == "--remaster-hdr-wide-gamut") {
        out.hdrWideGamut = true;
    } else if (name == "--remaster-hdr") {
        return parseRemasterHdr(value, out.hdr);
    } else if (name == "--remaster-hdr-peak") {
        return number(n) && applyRemasterKey("hdr_peak", n, out);
    } else if (name == "--remaster-hdr-paper-white") {
        return number(n) && applyRemasterKey("hdr_paper_white", n, out);
    } else if (name == "--remaster-hdr-black") {
        return number(n) && applyRemasterKey("hdr_black", n, out);
    } else if (name == "--remaster-ao") {
        out.ao = true;
    } else if (name == "--remaster-bloom") {
        out.bloom = true;
    } else if (name == "--remaster-tonemap") {
        out.tonemap = true;
    } else if (name == "--remaster-fg-record") {
        if (value.empty()) {
            return false;
        }
        out.fgRecord = std::filesystem::path(value);
    } else if (name == "--remaster-fg-record-frames") {
        if (!number(n) || n < 2.0f || n > 600.0f) {
            return false;
        }
        out.fgRecordFrames = static_cast<int>(n);
    } else if (name == "--remaster-pbr-dir") {
        if (value.empty()) {
            return false;
        }
        out.pbrDir = std::filesystem::path(value);
    } else if (name == "--remaster-hires-textures") {
        if (value.empty()) {
            return false;
        }
        out.hiresTextures = std::filesystem::path(value);
    } else if (name == "--remaster-scene-light" || name == "--remaster-scene-light-dir") {
        if (value.empty()) {
            return false;
        }
        (name == "--remaster-scene-light" ? out.sceneLight : out.sceneLightDir) = std::filesystem::path(value);
    } else if (name == "--remaster-volumetrics") {
        out.volumetrics = true;
    } else if (name == "--remaster-no-culling") {
        out.culling = false;
    } else if (name == "--remaster-materials") {
        if (value.empty()) {
            return false;
        }
        out.materials = std::filesystem::path(value);
    } else if (name == "--remaster-debug-materials") {
        out.debugMaterials = true;
    } else if (name == "--remaster-post-fallback") {
        out.postFallback = value;
    } else if (name == "--remaster-msaa" || name == "--remaster-anisotropy") {
        if (!number(n) || n < 1.0f || n > 64.0f) {
            return false;
        }
        return applyRemasterKey(name == "--remaster-msaa" ? "msaa" : "anisotropy", n, out);
    } else if (name == "--remaster-ao-radius" || name == "--remaster-ao-strength"
               || name == "--remaster-bloom-intensity" || name == "--remaster-bloom-knee") {
        return number(n) && applyRemasterKey(name.substr(11) == "ao-radius" ? "ao_radius"
                                                 : name.substr(11) == "ao-strength" ? "ao_strength"
                                                 : name.substr(11) == "bloom-intensity" ? "bloom_intensity"
                                                                                        : "bloom_knee",
                                             n, out);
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
    } else if (text == "fsr" || text == "fsr4") {
        out = RemasterUpscaler::Fsr;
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

bool parseRemasterHdr(const std::string& text, RemasterHdr& out)
{
    if (text == "off" || text == "sdr") {
        out = RemasterHdr::Off;
    } else if (text == "hdr10" || text == "pq" || text == "on") {
        out = RemasterHdr::Hdr10;
    } else if (text == "scrgb") {
        out = RemasterHdr::ScRgb;
    } else {
        return false;
    }
    return true;
}

const char* remasterHdrName(RemasterHdr hdr)
{
    switch (hdr) {
    case RemasterHdr::Hdr10: return "hdr10";
    case RemasterHdr::ScRgb: return "scrgb";
    case RemasterHdr::Off: break;
    }
    return "off";
}

bool writeRemasterHdrSettings(const std::filesystem::path& path, const RemasterSettings& settings)
{
    std::vector<std::string> lines;
    {
        std::ifstream file(path);
        std::string line;
        while (std::getline(file, line)) {
            if (line.rfind("remaster.hdr_", 0) != 0) {
                lines.push_back(line);
            }
        }
    }
    lines.push_back(concatHdr("remaster.hdr_paper_white=", settings.hdrPaperWhite));
    lines.push_back(concatHdr("remaster.hdr_peak=", settings.hdrPeak));
    lines.push_back(concatHdr("remaster.hdr_black=", settings.hdrBlack));
    lines.push_back(concatHdr("remaster.hdr_wide_gamut=", settings.hdrWideGamut ? 1.0f : 0.0f));
    std::ofstream out(path, std::ios::trunc);
    if (!out) {
        return false;
    }
    for (const std::string& line : lines) {
        out << line << "\n";
    }
    return static_cast<bool>(out);
}

const char* remasterUpscalerName(RemasterUpscaler upscaler)
{
    switch (upscaler) {
    case RemasterUpscaler::Fsr: return "fsr";
    case RemasterUpscaler::Bilinear: break;
    }
    return "off";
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

float remasterMipLodBias(std::uint32_t renderWidth, std::uint32_t displayWidth)
{
    if (renderWidth == 0 || displayWidth == 0 || renderWidth >= displayWidth) {
        return 0.0f;
    }
    return std::log2(static_cast<float>(renderWidth) / static_cast<float>(displayWidth)) - 1.0f;
}

bool RemasterSettings::postFalls(const std::string& feature) const
{
    std::size_t start = 0;
    while (start <= postFallback.size()) {
        std::size_t end = postFallback.find(',', start);
        if (end == std::string::npos) {
            end = postFallback.size();
        }
        if (postFallback.compare(start, end - start, feature) == 0) {
            return true;
        }
        start = end + 1;
    }
    return false;
}

std::string describeRemaster(const RemasterSettings& settings)
{
    std::ostringstream post;
    if (settings.postAny()) {
        post << "; msaa " << settings.msaa << ", anisotropy " << settings.anisotropyLevel() << ", ao "
             << (settings.ao ? "on" : "off") << ", bloom " << (settings.bloom ? "on" : "off") << ", tonemap " << (settings.tonemap ? "on" : "off")
             << ", hires textures "
             << (settings.hiresTextures.empty() ? "off" : settings.hiresTextures.string());
    }
    if (!settings.enabled) {
        return "off (Classic frame)" + post.str();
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
    if (settings.hdr != RemasterHdr::Off) {
        out << ", hdr " << remasterHdrName(settings.hdr) << " paper white " << settings.hdrPaperWhite << " peak "
            << settings.hdrPeak << " black " << settings.hdrBlack << (settings.hdrWideGamut ? " wide gamut" : "");
    }
    if (settings.atmosphereAsked()) {
        out << ", volumetrics " << (settings.volumetrics ? "on" : "off") << ", scene light "
            << (settings.sceneLight.empty() ? "none" : settings.sceneLight.string()) << ", scene light dir "
            << (settings.sceneLightDir.empty() ? "none" : settings.sceneLightDir.string());
    }
    out << post.str();
    return out.str();
}

} // namespace ke
