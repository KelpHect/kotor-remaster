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
        out.bloomKnee = std::clamp(value, 0.0f, 1.0f);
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
        if (key == "hires_textures") {
            std::string folder = line.substr(equals + 1);
            while (!folder.empty() && (folder.back() == '\r' || folder.back() == ' ')) {
                folder.pop_back();
            }
            out.hiresTextures = std::filesystem::path(folder);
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
    } else if (name == "--remaster-ao") {
        out.ao = true;
    } else if (name == "--remaster-bloom") {
        out.bloom = true;
    } else if (name == "--remaster-tonemap") {
        out.tonemap = true;
    } else if (name == "--remaster-hires-textures") {
        if (value.empty()) {
            return false;
        }
        out.hiresTextures = std::filesystem::path(value);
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
        post << "; msaa " << settings.msaa << ", anisotropy " << settings.anisotropy << ", ao "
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
        << (settings.frameGeneration ? "on" : "off") << ", present fps " << settings.presentFps << post.str();
    return out.str();
}

} // namespace ke
