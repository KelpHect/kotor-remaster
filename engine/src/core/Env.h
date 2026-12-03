#pragma once

#include <cstdlib>
#include <optional>
#include <string>

namespace ke {

// Environment lookup that is safe on every platform (MSVC rejects getenv under /WX, glibc has no _dupenv_s).
inline std::optional<std::string> envValue(const char* name)
{
#if defined(_WIN32)
    char* value = nullptr;
    std::size_t length = 0;
    std::optional<std::string> result;
    if (_dupenv_s(&value, &length, name) == 0 && value != nullptr) {
        result = std::string(value);
    }
    std::free(value);
    return result;
#else
    if (const char* value = std::getenv(name); value != nullptr) {
        return std::string(value);
    }
    return std::nullopt;
#endif
}

} // namespace ke
