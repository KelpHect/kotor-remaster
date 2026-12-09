// Remaster S16-01: the external high-resolution texture cache (see TextureCache.h).

#include "kotor/TextureCache.h"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <cstdint>
#include <fstream>
#include <system_error>

namespace ke::kotor {

namespace {

std::string lower(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

int extensionRank(const std::string& extension)
{
    if (extension == ".tpc") {
        return 0;
    }
    if (extension == ".tga") {
        return 1;
    }
    if (extension == ".png") {
        return 2;
    }
    return -1;
}

std::vector<std::uint8_t> readAll(const std::filesystem::path& file)
{
    std::ifstream in(file, std::ios::binary);
    if (!in) {
        return {};
    }
    return std::vector<std::uint8_t>((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
}

bool insideFolder(const std::filesystem::path& candidate, const std::filesystem::path& folder)
{
    if (folder.empty()) {
        return false;
    }
    std::error_code ec;
    const std::filesystem::path a = std::filesystem::weakly_canonical(candidate, ec);
    const std::filesystem::path b = std::filesystem::weakly_canonical(folder, ec);
    if (ec) {
        return false;
    }
    const std::string as = lower(a.generic_string());
    std::string bs = lower(b.generic_string());
    while (!bs.empty() && bs.back() == '/') {
        bs.pop_back();
    }
    return as == bs || (as.size() > bs.size() && as.compare(0, bs.size(), bs) == 0 && as[bs.size()] == '/');
}

void flipRows(Image& image)
{
    const std::size_t row = static_cast<std::size_t>(image.width) * 4u;
    for (int y = 0; y < image.height / 2; ++y) {
        std::swap_ranges(image.rgba.begin() + static_cast<std::ptrdiff_t>(row * y),
                         image.rgba.begin() + static_cast<std::ptrdiff_t>(row * (y + 1)),
                         image.rgba.begin() + static_cast<std::ptrdiff_t>(row * (image.height - 1 - y)));
    }
}

// Mean absolute RGB difference of two equal-size images.
double meanDifference(const Image& a, const Image& b)
{
    if (a.rgba.size() != b.rgba.size() || a.rgba.empty()) {
        return 1e9;
    }
    std::uint64_t total = 0;
    for (std::size_t i = 0; i + 3 < a.rgba.size(); i += 4) {
        for (std::size_t c = 0; c < 3; ++c) {
            total += static_cast<std::uint64_t>(std::abs(static_cast<int>(a.rgba[i + c]) - static_cast<int>(b.rgba[i + c])));
        }
    }
    return static_cast<double>(total) / static_cast<double>(a.rgba.size() / 4u * 3u);
}

} // namespace

Image downsampleImage(const Image& image, int width, int height)
{
    Image out;
    if (width <= 0 || height <= 0 || image.width < width || image.height < height) {
        return out;
    }
    out.width = width;
    out.height = height;
    out.rgba.assign(static_cast<std::size_t>(width) * height * 4u, 0u);
    for (int y = 0; y < height; ++y) {
        const int y0 = static_cast<int>(static_cast<std::int64_t>(y) * image.height / height);
        const int y1 = std::max(y0 + 1, static_cast<int>(static_cast<std::int64_t>(y + 1) * image.height / height));
        for (int x = 0; x < width; ++x) {
            const int x0 = static_cast<int>(static_cast<std::int64_t>(x) * image.width / width);
            const int x1 = std::max(x0 + 1, static_cast<int>(static_cast<std::int64_t>(x + 1) * image.width / width));
            std::uint64_t sum[4] = {0, 0, 0, 0};
            for (int sy = y0; sy < y1; ++sy) {
                const std::uint8_t* row = &image.rgba[(static_cast<std::size_t>(sy) * image.width + x0) * 4u];
                for (int sx = x0; sx < x1; ++sx, row += 4) {
                    sum[0] += row[0];
                    sum[1] += row[1];
                    sum[2] += row[2];
                    sum[3] += row[3];
                }
            }
            const std::uint64_t count = static_cast<std::uint64_t>(x1 - x0) * static_cast<std::uint64_t>(y1 - y0);
            std::uint8_t* target = &out.rgba[(static_cast<std::size_t>(y) * width + x) * 4u];
            for (int c = 0; c < 4; ++c) {
                target[c] = static_cast<std::uint8_t>((sum[c] + count / 2u) / count);
            }
        }
    }
    return out;
}

std::shared_ptr<TextureCache> TextureCache::open(const std::filesystem::path& root,
                                                 const std::filesystem::path& installRoot, std::string& error)
{
    std::error_code ec;
    if (root.empty() || !std::filesystem::is_directory(root, ec)) {
        error = "texture cache folder not found: " + root.string();
        return nullptr;
    }
    if (insideFolder(root, installRoot)) {
        error = "texture cache folder lies inside the game install (read-only): " + root.string();
        return nullptr;
    }
    auto cache = std::make_shared<TextureCache>();
    cache->root_ = root;
    std::vector<std::filesystem::path> found;
    for (std::filesystem::recursive_directory_iterator it(root, std::filesystem::directory_options::skip_permission_denied, ec), end;
         !ec && it != end; it.increment(ec)) {
        if (it->is_regular_file(ec) && extensionRank(lower(it->path().extension().string())) >= 0) {
            found.push_back(it->path());
        }
    }
    // Sorted generic paths, then the extension rank: the same folder always resolves the same way.
    std::sort(found.begin(), found.end(), [](const std::filesystem::path& a, const std::filesystem::path& b) {
        const std::string sa = lower(a.parent_path().generic_string());
        const std::string sb = lower(b.parent_path().generic_string());
        if (sa != sb) {
            return sa < sb;
        }
        const std::string stemA = lower(a.stem().string());
        const std::string stemB = lower(b.stem().string());
        if (stemA != stemB) {
            return stemA < stemB;
        }
        return extensionRank(lower(a.extension().string())) < extensionRank(lower(b.extension().string()));
    });
    for (const std::filesystem::path& file : found) {
        cache->files_.emplace(lower(file.stem().string()), file); // emplace keeps the first
    }
    return cache;
}

void TextureCache::setDecoder(const std::string& extension, Decoder decoder)
{
    decoders_[lower(extension)] = std::move(decoder);
}

std::string TextureCache::refusal(const std::string& name) const
{
    const auto it = refusals_.find(lower(name));
    return it == refusals_.end() ? std::string{} : it->second;
}

void TextureCache::refuse(const std::string& name, const std::string& reason)
{
    if (refusals_.emplace(name, reason).second) {
        ++stats_.refused;
        if (logger_) {
            logger_("hires texture " + name + " refused: " + reason + " (the shipped texture is kept)");
        }
    }
}

// fileOrder: true when the rows are already in the order the shipped loader uses (v = 0 on the
// first stored row); PNG is a picture (top row first) whose orientation apply() matches.
bool TextureCache::decode(const std::filesystem::path& file, bool cube, Image& out, bool& fileOrder,
                          std::string& error) const
{
    const std::string extension = lower(file.extension().string());
    fileOrder = true;
    try {
        if (extension == ".tpc" || extension == ".tga") {
            const std::vector<std::uint8_t> data = readAll(file);
            if (data.empty()) {
                error = "unreadable file";
                return false;
            }
            if (extension == ".tpc") {
                out = cube ? decodeCubeLatLong(data, file.stem().string()) : Image{};
                if (out.rgba.empty()) {
                    out = decodeTpc(data, file.stem().string());
                }
            } else {
                out = decodeTga(data, file.stem().string());
                // As the shipped loader and retail's Override folder: a bottom-up TGA is addressed in
                // file order (Material.cpp loadTexture).
                if (data.size() > 17u && (data[17] & 0x20u) == 0u && out.width > 0 && out.height > 1) {
                    flipRows(out);
                }
            }
        } else {
            const auto it = decoders_.find(extension);
            if (it == decoders_.end()) {
                error = "no decoder for " + extension;
                return false;
            }
            if (!it->second(file, out, error)) {
                return false;
            }
            fileOrder = false;
        }
    } catch (const FormatError& failure) {
        error = failure.what();
        return false;
    }
    if (out.width <= 0 || out.height <= 0
        || out.rgba.size() != static_cast<std::size_t>(out.width) * static_cast<std::size_t>(out.height) * 4u) {
        error = "empty or malformed image";
        return false;
    }
    return true;
}

bool TextureCache::has(const std::string& name) const
{
    return files_.contains(lower(name));
}

static bool isGrey(const Image& image)
{
    bool grey = !image.rgba.empty();
    for (std::size_t i = 0; grey && i + 3 < image.rgba.size(); i += 4) {
        grey = image.rgba[i] == image.rgba[i + 1] && image.rgba[i] == image.rgba[i + 2];
    }
    return grey;
}

// Decodes and checks the replacement for `shipped` into `image`; false (refused) when unusable.
bool TextureCache::prepare(const Texture& shipped, Image& image)
{
    const std::string name = lower(shipped.name);
    if (shipped.txi.procedure == TxiInfo::Procedure::Arturo || shipped.txi.procedure == TxiInfo::Procedure::Water) {
        refuse(name, "animated procedure displaces the shipped texels every frame");
        return false;
    }
    const Image& original = shipped.image;
    if (original.width <= 0 || original.height <= 0) {
        refuse(name, "the shipped texture has no image");
        return false;
    }
    const std::filesystem::path& file = files_.at(name);
    bool fileOrder = true;
    std::string error;
    ++stats_.decoded;
    if (!decode(file, shipped.txi.cube, image, fileOrder, error)) {
        refuse(name, file.filename().string() + ": " + error);
        return false;
    }
    if (image.width > kMaxSide || image.height > kMaxSide) {
        refuse(name, "larger than " + std::to_string(kMaxSide) + " texels on a side");
        return false;
    }
    if (image.width < original.width || image.height < original.height) {
        refuse(name, "smaller than the shipped " + std::to_string(original.width) + "x" + std::to_string(original.height));
        return false;
    }
    if (static_cast<std::int64_t>(image.width) * original.height
        != static_cast<std::int64_t>(image.height) * original.width) {
        refuse(name, "aspect " + std::to_string(image.width) + "x" + std::to_string(image.height)
                         + " differs from the shipped " + std::to_string(original.width) + "x"
                         + std::to_string(original.height) + " (UVs, cycle cells and lightmap islands would move)");
        return false;
    }
    // Material.cpp turns a grey isbumpmap texture into normals once a batch binds it as a bump map
    // (retail 0041eef0 / 0041fec0); do the same to a grey replacement of a converted map.
    if (shipped.txi.isBumpMap && !isGrey(original) && isGrey(image)) {
        const bool cycles = shipped.txi.procedure == TxiInfo::Procedure::Cycle;
        const float ratio = static_cast<float>(image.width) / static_cast<float>(original.width);
        heightToNormal(image, shipped.txi.bumpScale * ratio, cycles ? shipped.txi.numX : 1,
                       cycles ? shipped.txi.numY : 1);
    }
    if (!fileOrder) {
        // A picture-order file: keep whichever orientation matches the shipped texels.
        Image small = downsampleImage(image, original.width, original.height);
        const double upright = meanDifference(small, original);
        flipRows(small);
        const double flipped = meanDifference(small, original);
        if (flipped < upright) {
            flipRows(image);
        }
    }
    bool opaque = true;
    for (std::size_t i = 3; i < image.rgba.size() && opaque; i += 4) {
        opaque = image.rgba[i] == 255u;
    }
    if (shipped.hasAlpha && opaque) {
        refuse(name, "the shipped texture has alpha and the replacement is opaque");
        return false;
    }
    if (!shipped.hasAlpha && !opaque) {
        for (std::size_t i = 3; i < image.rgba.size(); i += 4) {
            image.rgba[i] = 255u;
        }
    }
    return true;
}

bool TextureCache::replacement(const Texture& shipped, Texture& out)
{
    const std::string name = lower(shipped.name);
    if (!files_.contains(name) || refusals_.contains(name)) {
        return false;
    }
    auto it = std::find_if(resident_.begin(), resident_.end(), [&](const Entry& entry) { return entry.name == name; });
    if (it != resident_.end()) {
        resident_.splice(resident_.begin(), resident_, it);
    } else {
        Entry entry;
        entry.name = name;
        if (!prepare(shipped, entry.image)) {
            return false;
        }
        stats_.residentBytes += entry.image.rgba.size();
        resident_.push_front(std::move(entry));
        // Keep at least the entry just made, whatever the budget.
        while (resident_.size() > 1 && stats_.residentBytes > budget_) {
            stats_.residentBytes -= resident_.back().image.rgba.size();
            resident_.pop_back();
        }
    }
    out.name = shipped.name;
    out.txi = shipped.txi;
    out.hasAlpha = shipped.hasAlpha;
    out.clamp = shipped.clamp;
    out.revision = shipped.revision;
    out.image = resident_.front().image;
    ++stats_.replaced;
    return true;
}

} // namespace ke::kotor
