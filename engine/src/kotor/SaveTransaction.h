#pragma once

#include <array>
#include <filesystem>
#include <stdexcept>

namespace ke::kotor::saveSlot {

inline constexpr std::array files{"SAVEGAME.sav", "PARTYTABLE.res", "GLOBALVARS.res", "savenfo.res", "Screen.tga"};

// A slot has one writer. Only these five files participate. Other files (including
// user notes and mod data) stay in place. All renames stay on the same filesystem.
namespace fs = std::filesystem;

inline void discard(const fs::path& stage)
{
    if (!fs::exists(stage)) {
        return;
    }
    if (!fs::is_directory(stage) || fs::is_symlink(stage)
        || !fs::is_directory(stage / "slot-v1") || fs::is_symlink(stage / "slot-v1")) {
        if (fs::is_directory(stage) && !fs::is_symlink(stage) && fs::is_empty(stage)) {
            fs::remove(stage);
            return;
        }
        throw std::runtime_error("invalid save staging directory");
    }
    for (const char* sub : {"next", "previous"}) {
        const auto dir = stage / sub;
        if (fs::is_symlink(dir)) {
            throw std::runtime_error("invalid save staging path");
        }
        for (const char* name : files) {
            fs::remove(dir / name);
        }
        fs::remove(dir);
    }
    fs::remove(stage / "slot-v1");
    fs::remove(stage);
}

// While pending exists, always roll back. Returning a promoted file to next
// before restoring its predecessor makes recovery itself restartable.
inline void recover(const fs::path& folder)
{
    const auto pending = folder / ".kotor-save-pending";
    if (!fs::exists(pending)) {
        return;
    }
    const auto next = pending / "next";
    const auto previous = pending / "previous";
    if (fs::is_symlink(pending) || fs::is_symlink(next) || fs::is_symlink(previous)
        || !fs::is_directory(next) || !fs::is_directory(previous)
        || !fs::is_directory(pending / "slot-v1") || fs::is_symlink(pending / "slot-v1")) {
        throw std::runtime_error("invalid pending save");
    }
    for (const char* name : files) {
        if (!fs::exists(next / name)) {
            fs::rename(folder / name, next / name);
        }
        if (fs::exists(previous / name)) {
            fs::rename(previous / name, folder / name);
        }
    }
    const auto stage = folder / ".kotor-save-stage";
    fs::rename(pending, stage);
    discard(stage);
}

template <typename WriteAndValidate>
void replace(const fs::path& folder, WriteAndValidate writeAndValidate)
{
    const auto stage = folder / ".kotor-save-stage";
    const auto pending = folder / ".kotor-save-pending";
    recover(folder);
    discard(stage);
    fs::create_directories(stage / "slot-v1");
    fs::create_directory(stage / "next");
    fs::create_directory(stage / "previous");
    writeAndValidate(stage / "next");
    for (const char* name : files) {
        if (!fs::is_regular_file(stage / "next" / name)
            || (fs::exists(folder / name) && !fs::is_regular_file(folder / name))) {
            throw std::runtime_error("invalid save slot file");
        }
    }
    fs::rename(stage, pending);
    try {
        for (const char* name : files) {
            if (fs::exists(folder / name)) {
                fs::rename(folder / name, pending / "previous" / name);
            }
            fs::rename(pending / "next" / name, folder / name);
        }
        fs::rename(pending, stage); // commit point
    } catch (...) {
        recover(folder);
        throw;
    }
    try {
        discard(stage);
    } catch (const fs::filesystem_error&) {
        // Already committed. Retry cleanup before the next write.
    }
}

} // namespace ke::kotor::saveSlot
