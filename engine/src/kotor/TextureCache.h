#pragma once

// Remaster S16-01: high-resolution replacements for shipped textures, read at runtime from a user
// folder outside the install. The Vulkan backend consults the cache when it uploads a scene texture
// (GL and the data layer stay Classic). A replacement only swaps the texels of a texture the game
// already ships; everything the material contract derives from the shipped texture stays the
// shipped one: the TXI (blending, envmap/bumpmap names, procedures, cycle grids, cube flag), the
// wrap flags and the alpha decision (Texture::hasAlpha). The folder is only ever read.

#include "kotor/Formats.h"

#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <list>
#include <map>
#include <memory>
#include <string>
#include <vector>

namespace ke::kotor {

class TextureCache {
public:
    // Decodes one image file (top-left origin, RGBA8) for an extension the data layer cannot read
    // itself (PNG goes through SDL in the engine). Returns false with a reason.
    using Decoder = std::function<bool(const std::filesystem::path& file, Image& out, std::string& error)>;
    using Logger = std::function<void(const std::string& line)>;

    // Largest accepted side. Above it the replacement is refused, deterministically on every device.
    static constexpr int kMaxSide = 8192;

    // Indexes `root` recursively once. Keys are the lower-case file stems (resrefs); among one stem's
    // files the first in sorted folder order wins, then the extension priority tpc > tga > png. Null
    // with `error` when the root is missing, is not a folder, or lies inside `installRoot` (the
    // install is read-only and is never a source of replacements).
    static std::shared_ptr<TextureCache> open(const std::filesystem::path& root,
                                              const std::filesystem::path& installRoot, std::string& error);

    void setDecoder(const std::string& extension, Decoder decoder);
    void setLogger(Logger logger) { logger_ = std::move(logger); }
    // Decoded replacements kept in memory between scene uploads (least recently used dropped first).
    void setMemoryBudget(std::size_t bytes) { budget_ = bytes; }

    // `shipped` is a scene texture as the loader made it (image, txi, clamp, hasAlpha). When the folder
    // holds a usable replacement for shipped.name, `out` receives a copy of `shipped` with the
    // replacement's texels and the call returns true. Refusals (logged once per name) return false:
    //  - an animated arturo/water procedure (it displaces the shipped texels on the CPU every frame),
    //  - an unreadable file, a size below the shipped one, another aspect ratio, a side above kMaxSide,
    //  - a shipped texture with alpha whose replacement is fully opaque (alpha cut-outs would be lost).
    // A shipped texture with no alpha keeps none: the replacement's alpha is forced to 255, so envmap
    // masks and blend decisions read what they read before. A bump map the loader turned from a grey
    // height map into normals (heightToNormal) gets the same conversion when its replacement is grey,
    // its bumpmapscaling multiplied by the size ratio (steps per texel shrink by that ratio).
    bool replacement(const Texture& shipped, Texture& out);

    std::size_t entries() const { return files_.size(); }
    bool has(const std::string& name) const;
    const std::filesystem::path& root() const { return root_; }

    struct Stats {
        std::size_t replaced = 0;   // uploads that took a replacement
        std::size_t refused = 0;    // names refused (once each)
        std::size_t decoded = 0;    // files decoded (cache misses)
        std::size_t residentBytes = 0;
    };
    const Stats& stats() const { return stats_; }

    // The refusal reason recorded for a name ("" when none).
    std::string refusal(const std::string& name) const;

private:
    struct Entry {
        std::string name;
        Image image;
    };
    bool decode(const std::filesystem::path& file, bool cube, Image& out, bool& fileOrder, std::string& error) const;
    bool prepare(const Texture& shipped, Image& image);
    void refuse(const std::string& name, const std::string& reason);

    std::filesystem::path root_;
    std::map<std::string, std::filesystem::path> files_;
    std::map<std::string, Decoder> decoders_;
    std::map<std::string, std::string> refusals_;
    std::list<Entry> resident_; // most recently used first
    std::size_t budget_ = std::size_t{1} << 30;
    Logger logger_;
    Stats stats_;
};

// Box-filters `image` down to `width` x `height` (no larger than the source).
Image downsampleImage(const Image& image, int width, int height);

} // namespace ke::kotor
