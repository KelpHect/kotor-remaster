#pragma once

// What a SPIR-V module declares (OpCapability, OpExtension) against what a Vulkan device has enabled: the
// runtime half of the shader capability gate. scripts/shaders.py checks our own modules at build time; this
// checks modules we did not build (the FSR runtimes') before they reach the driver. A module that declares a
// capability or extension the device did not enable is invalid on that device
// (VUID-VkShaderModuleCreateInfo-pCode-08740 / -08742): the driver may do anything with it.
// No Vulkan calls here (unit-tested in kotor_tests).

#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <vector>

namespace ke {

struct SpirvDeclarations {
    bool valid = false; // a SPIR-V header and a well-formed instruction stream up to the first function
    std::vector<std::uint32_t> capabilities;
    std::vector<std::string> extensions;
};

// Reads the module's declarations (stops at the first OpFunction: capabilities and extensions come first).
SpirvDeclarations scanSpirv(const std::uint32_t* code, std::size_t bytes);

// What the device was created with. Features are named as their Vulkan struct members ("shaderInt8",
// "cooperativeMatrix", "cooperativeMatrixConversions", ...), each listed only when it was enabled.
struct DeviceShaderSupport {
    std::uint32_t apiVersion = 0;        // VK_MAKE_API_VERSION of the device as used (1.3 or later here)
    std::uint32_t subgroupOperations = 0; // VkPhysicalDeviceSubgroupProperties::supportedOperations
    std::set<std::string> extensions;    // enabled device extensions
    std::set<std::string> features;      // enabled features
    std::uint32_t vendorId = 0;          // VkPhysicalDeviceProperties::vendorID (0x1002 AMD)
};

// "" when every declaration is met; otherwise the first unmet one, readable ("capability
// CooperativeMatrixConversionsNV needs VK_NV_cooperative_matrix2 (cooperativeMatrixConversions)").
// A capability this table does not know is unmet (refused rather than assumed).
std::string unmetSpirvRequirement(const SpirvDeclarations& module, const DeviceShaderSupport& device);

const char* spirvCapabilityName(std::uint32_t capability);

} // namespace ke
