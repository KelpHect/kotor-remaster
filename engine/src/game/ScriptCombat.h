#pragma once

#include <cstdint>

namespace ke {

struct ScriptApi;

bool canTriggerMine(ScriptApi api, std::uint32_t mine, std::uint32_t entrant);

} // namespace ke
