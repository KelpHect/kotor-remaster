#include "render/SpirvCapabilities.h"

#include <array>
#include <cstring>
#include <initializer_list>

namespace ke {
namespace {

constexpr std::uint32_t kMagic = 0x07230203u;
constexpr std::uint32_t kOpExtension = 10;
constexpr std::uint32_t kOpCapability = 17;
constexpr std::uint32_t kOpFunction = 54;

constexpr std::uint32_t version(std::uint32_t major, std::uint32_t minor)
{
    return (major << 22u) | (minor << 12u); // VK_MAKE_API_VERSION(0, major, minor, 0)
}

// One way to meet a requirement: a device extension (null: none needed) and the features it needs (all of
// them; an empty list: none), from this Vulkan version on.
struct Way {
    const char* extension = nullptr;
    std::initializer_list<const char*> features;
    std::uint32_t minVersion = version(1, 0);
};

struct CapabilityRule {
    std::uint32_t value;
    const char* name;
    std::uint32_t subgroupBit; // GroupNonUniform*: the supportedOperations bit (Vulkan 1.1), else 0
    std::initializer_list<Way> ways; // any one of them; empty: core, always available
};

// The SPIR-V environment appendix of the Vulkan specification (capabilities), for a Vulkan 1.3+ device.
const CapabilityRule kCapabilities[] = {
    {0, "Matrix", 0, {}},
    {1, "Shader", 0, {}},
    {2, "Geometry", 0, {{nullptr, {"geometryShader"}}}},
    {3, "Tessellation", 0, {{nullptr, {"tessellationShader"}}}},
    {9, "Float16", 0, {{nullptr, {"shaderFloat16"}}}},
    {10, "Float64", 0, {{nullptr, {"shaderFloat64"}}}},
    {11, "Int64", 0, {{nullptr, {"shaderInt64"}}}},
    {12, "Int64Atomics", 0,
     {{nullptr, {"shaderBufferInt64Atomics"}}, {nullptr, {"shaderSharedInt64Atomics"}},
      {"VK_EXT_shader_image_atomic_int64", {"shaderImageInt64Atomics"}}}},
    {22, "Int16", 0, {{nullptr, {"shaderInt16"}}}},
    {25, "ImageGatherExtended", 0, {{nullptr, {"shaderImageGatherExtended"}}}},
    {27, "StorageImageMultisample", 0, {{nullptr, {"shaderStorageImageMultisample"}}}},
    {28, "UniformBufferArrayDynamicIndexing", 0, {{nullptr, {"shaderUniformBufferArrayDynamicIndexing"}}}},
    {29, "SampledImageArrayDynamicIndexing", 0, {{nullptr, {"shaderSampledImageArrayDynamicIndexing"}}}},
    {30, "StorageBufferArrayDynamicIndexing", 0, {{nullptr, {"shaderStorageBufferArrayDynamicIndexing"}}}},
    {31, "StorageImageArrayDynamicIndexing", 0, {{nullptr, {"shaderStorageImageArrayDynamicIndexing"}}}},
    {32, "ClipDistance", 0, {{nullptr, {"shaderClipDistance"}}}},
    {33, "CullDistance", 0, {{nullptr, {"shaderCullDistance"}}}},
    {34, "ImageCubeArray", 0, {{nullptr, {"imageCubeArray"}}}},
    {35, "SampleRateShading", 0, {{nullptr, {"sampleRateShading"}}}},
    {39, "Int8", 0, {{nullptr, {"shaderInt8"}}}},
    {40, "InputAttachment", 0, {}},
    {41, "SparseResidency", 0, {{nullptr, {"shaderResourceResidency"}}}},
    {42, "MinLod", 0, {{nullptr, {"shaderResourceMinLod"}}}},
    {43, "Sampled1D", 0, {}},
    {44, "Image1D", 0, {}},
    {46, "SampledBuffer", 0, {}},
    {47, "ImageBuffer", 0, {}},
    {49, "StorageImageExtendedFormats", 0, {}},
    {50, "ImageQuery", 0, {}},
    {51, "DerivativeControl", 0, {}},
    {52, "InterpolationFunction", 0, {{nullptr, {"sampleRateShading"}}}},
    {55, "StorageImageReadWithoutFormat", 0, {{nullptr, {"shaderStorageImageReadWithoutFormat"}}}},
    {56, "StorageImageWriteWithoutFormat", 0, {{nullptr, {"shaderStorageImageWriteWithoutFormat"}}}},
    {57, "MultiViewport", 0, {{nullptr, {"multiViewport"}}}},
    {61, "GroupNonUniform", 0x1u, {}},
    {62, "GroupNonUniformVote", 0x2u, {}},
    {63, "GroupNonUniformArithmetic", 0x4u, {}},
    {64, "GroupNonUniformBallot", 0x8u, {}},
    {65, "GroupNonUniformShuffle", 0x10u, {}},
    {66, "GroupNonUniformShuffleRelative", 0x20u, {}},
    {67, "GroupNonUniformClustered", 0x40u, {}},
    {68, "GroupNonUniformQuad", 0x80u, {}},
    {69, "ShaderLayer", 0, {{nullptr, {"shaderOutputLayer"}}}},
    {70, "ShaderViewportIndex", 0, {{nullptr, {"shaderOutputViewportIndex"}}}},
    {4212, "Float8EXT", 0, {{"VK_EXT_shader_float8", {"shaderFloat8"}}}},
    {4213, "Float8CooperativeMatrixEXT", 0, {{"VK_EXT_shader_float8", {"shaderFloat8CooperativeMatrix"}}}},
    {4423, "SubgroupBallotKHR", 0, {{"VK_EXT_shader_subgroup_ballot", {}}}},
    {4427, "DrawParameters", 0, {{nullptr, {"shaderDrawParameters"}}}},
    {4431, "SubgroupVoteKHR", 0, {{"VK_EXT_shader_subgroup_vote", {}}}},
    {4433, "StorageBuffer16BitAccess", 0, {{nullptr, {"storageBuffer16BitAccess"}}}},
    {4434, "UniformAndStorageBuffer16BitAccess", 0, {{nullptr, {"uniformAndStorageBuffer16BitAccess"}}}},
    {4435, "StoragePushConstant16", 0, {{nullptr, {"storagePushConstant16"}}}},
    {4436, "StorageInputOutput16", 0, {{nullptr, {"storageInputOutput16"}}}},
    {4437, "DeviceGroup", 0, {}},
    {4439, "MultiView", 0, {{nullptr, {"multiview"}}}},
    {4441, "VariablePointersStorageBuffer", 0, {{nullptr, {"variablePointersStorageBuffer"}}}},
    {4442, "VariablePointers", 0, {{nullptr, {"variablePointers"}}}},
    {4448, "StorageBuffer8BitAccess", 0, {{nullptr, {"storageBuffer8BitAccess"}}}},
    {4449, "UniformAndStorageBuffer8BitAccess", 0, {{nullptr, {"uniformAndStorageBuffer8BitAccess"}}}},
    {4450, "StoragePushConstant8", 0, {{nullptr, {"storagePushConstant8"}}}},
    // Float controls: core in 1.2; what each mode needs per bit width is a device property, not a feature.
    {4464, "DenormPreserve", 0, {}},
    {4465, "DenormFlushToZero", 0, {}},
    {4466, "SignedZeroInfNanPreserve", 0, {}},
    {4467, "RoundingModeRTE", 0, {}},
    {4468, "RoundingModeRTZ", 0, {}},
    {4472, "RayQueryKHR", 0, {{"VK_KHR_ray_query", {"rayQuery"}}}},
    {4479, "RayTracingKHR", 0, {{"VK_KHR_ray_tracing_pipeline", {"rayTracingPipeline"}}}},
    {5016, "Int64ImageEXT", 0, {{"VK_EXT_shader_image_atomic_int64", {"shaderImageInt64Atomics"}}}},
    {5116, "BFloat16TypeKHR", 0, {{"VK_KHR_shader_bfloat16", {"shaderBFloat16Type"}}}},
    {5117, "BFloat16DotProductKHR", 0, {{"VK_KHR_shader_bfloat16", {"shaderBFloat16DotProduct"}}}},
    {5118, "BFloat16CooperativeMatrixKHR", 0, {{"VK_KHR_shader_bfloat16", {"shaderBFloat16CooperativeMatrix"}}}},
    {5254, "ShaderViewportIndexLayerEXT", 0, {{nullptr, {"shaderOutputViewportIndex", "shaderOutputLayer"}}}},
    {5284, "FragmentBarycentricKHR", 0, {{"VK_KHR_fragment_shader_barycentric", {"fragmentShaderBarycentric"}}}},
    {5288, "ComputeDerivativeGroupQuadsKHR", 0,
     {{"VK_KHR_compute_shader_derivatives", {"computeDerivativeGroupQuads"}}}},
    {5297, "GroupNonUniformPartitionedNV", 0, {{"VK_NV_shader_subgroup_partitioned", {}}}},
    {5301, "ShaderNonUniform", 0, {}},
    {5302, "RuntimeDescriptorArray", 0, {{nullptr, {"runtimeDescriptorArray"}}}},
    {5303, "InputAttachmentArrayDynamicIndexing", 0, {{nullptr, {"shaderInputAttachmentArrayDynamicIndexing"}}}},
    {5304, "UniformTexelBufferArrayDynamicIndexing", 0,
     {{nullptr, {"shaderUniformTexelBufferArrayDynamicIndexing"}}}},
    {5305, "StorageTexelBufferArrayDynamicIndexing", 0,
     {{nullptr, {"shaderStorageTexelBufferArrayDynamicIndexing"}}}},
    {5306, "UniformBufferArrayNonUniformIndexing", 0, {{nullptr, {"shaderUniformBufferArrayNonUniformIndexing"}}}},
    {5307, "SampledImageArrayNonUniformIndexing", 0, {{nullptr, {"shaderSampledImageArrayNonUniformIndexing"}}}},
    {5308, "StorageBufferArrayNonUniformIndexing", 0, {{nullptr, {"shaderStorageBufferArrayNonUniformIndexing"}}}},
    {5309, "StorageImageArrayNonUniformIndexing", 0, {{nullptr, {"shaderStorageImageArrayNonUniformIndexing"}}}},
    {5310, "InputAttachmentArrayNonUniformIndexing", 0,
     {{nullptr, {"shaderInputAttachmentArrayNonUniformIndexing"}}}},
    {5311, "UniformTexelBufferArrayNonUniformIndexing", 0,
     {{nullptr, {"shaderUniformTexelBufferArrayNonUniformIndexing"}}}},
    {5312, "StorageTexelBufferArrayNonUniformIndexing", 0,
     {{nullptr, {"shaderStorageTexelBufferArrayNonUniformIndexing"}}}},
    {5345, "VulkanMemoryModel", 0, {{nullptr, {"vulkanMemoryModel"}}}},
    {5346, "VulkanMemoryModelDeviceScope", 0, {{nullptr, {"vulkanMemoryModelDeviceScope"}}}},
    {5347, "PhysicalStorageBufferAddresses", 0, {{nullptr, {"bufferDeviceAddress"}}}},
    {5350, "ComputeDerivativeGroupLinearKHR", 0,
     {{"VK_KHR_compute_shader_derivatives", {"computeDerivativeGroupLinear"}}}},
    {5379, "DemoteToHelperInvocation", 0, {{nullptr, {"shaderDemoteToHelperInvocation"}}}},
    // VK_NV_cooperative_matrix2 (SPV_NV_cooperative_matrix2, SPV_NV_tensor_addressing).
    {5430, "CooperativeMatrixReductionsNV", 0, {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixReductions"}}}},
    {5431, "CooperativeMatrixConversionsNV", 0, {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixConversions"}}}},
    {5432, "CooperativeMatrixPerElementOperationsNV", 0,
     {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixPerElementOperations"}}}},
    {5433, "CooperativeMatrixTensorAddressingNV", 0,
     {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixTensorAddressing"}}}},
    {5434, "CooperativeMatrixBlockLoadsNV", 0, {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixBlockLoads"}}}},
    {5439, "TensorAddressingNV", 0, {{"VK_NV_cooperative_matrix2", {"cooperativeMatrixTensorAddressing"}}}},
    {6016, "DotProductInputAll", 0, {{nullptr, {"shaderIntegerDotProduct"}}}},
    {6017, "DotProductInput4x8Bit", 0, {{nullptr, {"shaderIntegerDotProduct"}}}},
    {6018, "DotProductInput4x8BitPacked", 0, {{nullptr, {"shaderIntegerDotProduct"}}}},
    {6019, "DotProduct", 0, {{nullptr, {"shaderIntegerDotProduct"}}}},
    {6022, "CooperativeMatrixKHR", 0, {{"VK_KHR_cooperative_matrix", {"cooperativeMatrix"}}}},
    {6033, "AtomicFloat32AddEXT", 0,
     {{"VK_EXT_shader_atomic_float", {"shaderBufferFloat32AtomicAdd"}},
      {"VK_EXT_shader_atomic_float", {"shaderSharedFloat32AtomicAdd"}},
      {"VK_EXT_shader_atomic_float", {"shaderImageFloat32AtomicAdd"}}}},
    {6095, "AtomicFloat16AddEXT", 0,
     {{"VK_EXT_shader_atomic_float2", {"shaderBufferFloat16AtomicAdd"}},
      {"VK_EXT_shader_atomic_float2", {"shaderSharedFloat16AtomicAdd"}}}},
};

struct ExtensionRule {
    const char* spirv;
    const char* device; // null: core in Vulkan 1.3 (nothing to enable)
    const char* alternative = nullptr;
};

// The SPIR-V environment appendix (extensions). Anything not listed is unmet.
const ExtensionRule kExtensions[] = {
    {"SPV_KHR_variable_pointers", nullptr},
    {"SPV_KHR_16bit_storage", nullptr},
    {"SPV_KHR_8bit_storage", nullptr},
    {"SPV_KHR_storage_buffer_storage_class", nullptr},
    {"SPV_KHR_shader_draw_parameters", nullptr},
    {"SPV_KHR_multiview", nullptr},
    {"SPV_KHR_device_group", nullptr},
    {"SPV_KHR_vulkan_memory_model", nullptr},
    {"SPV_KHR_physical_storage_buffer", nullptr},
    {"SPV_KHR_float_controls", nullptr},
    {"SPV_KHR_integer_dot_product", nullptr},
    {"SPV_KHR_terminate_invocation", nullptr},
    {"SPV_KHR_non_semantic_info", nullptr},
    {"SPV_KHR_no_integer_wrap_decoration", nullptr},
    {"SPV_EXT_descriptor_indexing", nullptr},
    {"SPV_EXT_demote_to_helper_invocation", nullptr},
    {"SPV_EXT_shader_viewport_index_layer", nullptr},
    {"SPV_GOOGLE_hlsl_functionality1", nullptr},
    {"SPV_GOOGLE_user_type", nullptr},
    {"SPV_GOOGLE_decorate_string", nullptr},
    {"SPV_KHR_shader_ballot", "VK_EXT_shader_subgroup_ballot"},
    {"SPV_KHR_subgroup_vote", "VK_EXT_shader_subgroup_vote"},
    {"SPV_KHR_cooperative_matrix", "VK_KHR_cooperative_matrix"},
    {"SPV_NV_cooperative_matrix2", "VK_NV_cooperative_matrix2"},
    {"SPV_NV_tensor_addressing", "VK_NV_cooperative_matrix2"},
    {"SPV_EXT_float8", "VK_EXT_shader_float8"},
    {"SPV_KHR_bfloat16", "VK_KHR_shader_bfloat16"},
    {"SPV_KHR_compute_shader_derivatives", "VK_KHR_compute_shader_derivatives"},
    {"SPV_NV_compute_shader_derivatives", "VK_NV_compute_shader_derivatives", "VK_KHR_compute_shader_derivatives"},
    {"SPV_EXT_shader_image_int64", "VK_EXT_shader_image_atomic_int64"},
    {"SPV_KHR_ray_query", "VK_KHR_ray_query"},
    {"SPV_KHR_ray_tracing", "VK_KHR_ray_tracing_pipeline"},
    {"SPV_EXT_shader_atomic_float_add", "VK_EXT_shader_atomic_float"},
    {"SPV_EXT_shader_atomic_float16_add", "VK_EXT_shader_atomic_float2"},
    {"SPV_NV_shader_subgroup_partitioned", "VK_NV_shader_subgroup_partitioned"},
    {"SPV_KHR_fragment_shader_barycentric", "VK_KHR_fragment_shader_barycentric"},
    {"SPV_KHR_relaxed_extended_instruction", "VK_KHR_shader_relaxed_extended_instruction"},
    {"SPV_KHR_maximal_reconvergence", "VK_KHR_shader_maximal_reconvergence"},
    {"SPV_KHR_quad_control", "VK_KHR_shader_quad_control"},
    {"SPV_KHR_subgroup_rotate", "VK_KHR_shader_subgroup_rotate"}, // core in 1.4; refused unless enabled
    {"SPV_KHR_expect_assume", "VK_KHR_shader_expect_assume"},
    {"SPV_AMD_shader_ballot", "VK_AMD_shader_ballot"},
    {"SPV_AMD_shader_trinary_minmax", "VK_AMD_shader_trinary_minmax"},
    {"SPV_AMD_shader_explicit_vertex_parameter", "VK_AMD_shader_explicit_vertex_parameter"},
    {"SPV_AMD_gcn_shader", "VK_AMD_gcn_shader"},
    {"SPV_AMD_gpu_shader_half_float", "VK_AMD_gpu_shader_half_float"},
    {"SPV_AMD_gpu_shader_int16", "VK_AMD_gpu_shader_int16"},
};

bool wayMet(const Way& way, const DeviceShaderSupport& device)
{
    if (device.apiVersion < way.minVersion) {
        return false;
    }
    if (way.extension != nullptr && device.extensions.count(way.extension) == 0) {
        return false;
    }
    for (const char* feature : way.features) {
        if (device.features.count(feature) == 0) {
            return false;
        }
    }
    return true;
}

std::string describeWays(std::initializer_list<Way> ways)
{
    std::string text;
    for (const Way& way : ways) {
        if (!text.empty()) {
            text += " or ";
        }
        text += way.extension != nullptr ? way.extension : "Vulkan";
        std::string features;
        for (const char* feature : way.features) {
            features += (features.empty() ? "" : ", ") + std::string(feature);
        }
        if (!features.empty()) {
            text += " (" + features + ")";
        }
    }
    return text;
}

} // namespace

SpirvDeclarations scanSpirv(const std::uint32_t* code, std::size_t bytes)
{
    SpirvDeclarations out;
    if (code == nullptr || bytes < 20 || bytes % 4 != 0 || code[0] != kMagic) {
        return out;
    }
    const std::size_t words = bytes / 4;
    std::size_t at = 5;
    while (at < words) {
        const std::uint32_t wordCount = code[at] >> 16u;
        const std::uint32_t opcode = code[at] & 0xFFFFu;
        if (wordCount == 0 || at + wordCount > words) {
            return out; // malformed: not valid
        }
        if (opcode == kOpFunction) {
            break;
        }
        if (opcode == kOpCapability && wordCount == 2) {
            out.capabilities.push_back(code[at + 1]);
        } else if (opcode == kOpExtension && wordCount >= 2) {
            const char* text = reinterpret_cast<const char*>(code + at + 1);
            const std::size_t limit = (wordCount - 1u) * 4u;
            out.extensions.emplace_back(text, strnlen(text, limit));
        }
        at += wordCount;
    }
    out.valid = true;
    return out;
}

const char* spirvCapabilityName(std::uint32_t capability)
{
    for (const CapabilityRule& rule : kCapabilities) {
        if (rule.value == capability) {
            return rule.name;
        }
    }
    return nullptr;
}

std::string unmetSpirvRequirement(const SpirvDeclarations& module, const DeviceShaderSupport& device)
{
    if (!module.valid) {
        return "not a well-formed SPIR-V module";
    }
    for (const std::uint32_t capability : module.capabilities) {
        const CapabilityRule* rule = nullptr;
        for (const CapabilityRule& candidate : kCapabilities) {
            if (candidate.value == capability) {
                rule = &candidate;
                break;
            }
        }
        if (rule == nullptr) {
            return "capability " + std::to_string(capability) + " is not in the gate's table (refused, not assumed)";
        }
        if (rule->subgroupBit != 0) {
            if (device.apiVersion < version(1, 1) || (device.subgroupOperations & rule->subgroupBit) == 0) {
                return std::string("capability ") + rule->name + " needs subgroup operation bit "
                    + std::to_string(rule->subgroupBit);
            }
            continue;
        }
        if (rule->ways.size() == 0) {
            continue;
        }
        bool met = false;
        for (const Way& way : rule->ways) {
            met = met || wayMet(way, device);
        }
        if (!met) {
            return std::string("capability ") + rule->name + " needs " + describeWays(rule->ways);
        }
    }
    for (const std::string& extension : module.extensions) {
        const ExtensionRule* rule = nullptr;
        for (const ExtensionRule& candidate : kExtensions) {
            if (extension == candidate.spirv) {
                rule = &candidate;
                break;
            }
        }
        if (rule == nullptr) {
            return "extension " + extension + " is not in the gate's table (refused, not assumed)";
        }
        if (rule->device == nullptr) {
            continue;
        }
        const bool met = device.extensions.count(rule->device) != 0
            || (rule->alternative != nullptr && device.extensions.count(rule->alternative) != 0);
        if (!met) {
            return "extension " + extension + " needs " + rule->device;
        }
    }
    return {};
}

} // namespace ke
