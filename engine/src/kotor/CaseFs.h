#pragma once

#include <filesystem>
#include <string>

namespace ke::kotor {

// The retail install is case-insensitive (Windows). Linux file systems are not, and a copied or Steam-on-Linux
// install can spell "Override", "TexturePacks" or "StreamMusic" differently from the engine's code. caseResolve
// returns the path as it exists on disk, matching each component without regard to case when the exact spelling
// is missing; when nothing matches it returns the input, so callers still report a normal "not found".
// On Windows it is the identity. Results come from a per-directory name cache (install trees are read-only).
std::filesystem::path caseResolve(const std::filesystem::path& path);

// Forget cached directory listings (tests that create files after a first lookup).
void caseResolveReset();

} // namespace ke::kotor
