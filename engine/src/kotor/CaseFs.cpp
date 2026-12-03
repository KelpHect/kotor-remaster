#include "kotor/CaseFs.h"

#if !defined(_WIN32)
#include <algorithm>
#include <cctype>
#include <map>
#include <mutex>
#include <string>
#include <vector>
#endif

namespace ke::kotor {

#if defined(_WIN32)

std::filesystem::path caseResolve(const std::filesystem::path& path)
{
    return path;
}

void caseResolveReset()
{
}

#else

namespace {

std::string foldName(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

struct DirListing {
    std::map<std::string, std::string> byFolded; // folded name -> real name (first one wins in sorted order)
};

std::mutex gMutex;
std::map<std::string, DirListing>& listings()
{
    static std::map<std::string, DirListing> value;
    return value;
}

const DirListing& listing(const std::filesystem::path& directory)
{
    const std::string key = directory.string();
    auto& cache = listings();
    if (const auto it = cache.find(key); it != cache.end()) {
        return it->second;
    }
    DirListing result;
    std::error_code error;
    std::vector<std::string> names;
    for (const auto& entry : std::filesystem::directory_iterator(directory, error)) {
        names.push_back(entry.path().filename().string());
    }
    std::sort(names.begin(), names.end());
    for (const std::string& name : names) {
        result.byFolded.emplace(foldName(name), name);
    }
    return cache.emplace(key, std::move(result)).first->second;
}

} // namespace

std::filesystem::path caseResolve(const std::filesystem::path& path)
{
    std::error_code error;
    if (path.empty() || std::filesystem::exists(path, error)) {
        return path;
    }
    std::lock_guard<std::mutex> lock(gMutex);
    std::filesystem::path out = path.root_path();
    const std::filesystem::path relative = path.relative_path();
    bool resolved = true;
    for (const std::filesystem::path& part : relative) {
        const std::string name = part.string();
        if (name.empty() || name == "." || name == "..") {
            out /= part;
            continue;
        }
        const std::filesystem::path direct = out / part;
        if (resolved && !std::filesystem::exists(direct, error)) {
            const std::filesystem::path directory = out.empty() ? std::filesystem::path(".") : out;
            const DirListing& names = listing(directory);
            if (const auto it = names.byFolded.find(foldName(name)); it != names.byFolded.end()) {
                out /= it->second;
                continue;
            }
            resolved = false;
        }
        out = direct;
    }
    return out;
}

void caseResolveReset()
{
    std::lock_guard<std::mutex> lock(gMutex);
    listings().clear();
}

#endif

} // namespace ke::kotor
