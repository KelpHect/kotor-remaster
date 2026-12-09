#include "render/VulkanPathTracer.h"
#include "render/VulkanRemasterShaders.h"
#include "render/ShaderInterface.h"
#include "render/VulkanMemoryBudget.h"

#include "core/Log.h"
#include "render/GpuFatal.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>

namespace ke {

namespace {

// shaders/rt/rt_common.glsl geometry record flags (VulkanRemaster.cpp kGeom*: 16 is kGeomEnvMask).
constexpr std::uint32_t kGeomLightmap = 2u;
constexpr std::uint32_t kGeomUnlit = 8u;
constexpr std::uint32_t kGeomTransmissive = 64u;

// shaders/rt/pt_common.glsl PtMaterial.kind and PtParams.flags.x.
constexpr std::uint32_t kMatEnvMap = 1u;
constexpr std::uint32_t kMatEnvAdd = 2u;
constexpr std::uint32_t kMatTransmissive = 4u;
constexpr std::uint32_t kMatWater = 8u;
constexpr std::uint32_t kMatUnlit = 32u;
constexpr std::uint32_t kFlagPathTracing = 1u;
constexpr std::uint32_t kFlagReference = 2u;
constexpr std::uint32_t kFlagCaustics = 4u;
constexpr std::uint32_t kFlagRestir = 8u;
constexpr std::uint32_t kFlagReset = 16u;
constexpr std::uint32_t kFlagSun = 32u;
constexpr std::uint32_t kFlagDebug = 64u;
constexpr std::uint32_t kNone = 0xFFFFFFFFu;

// Caps (engine choices, docs/remaster/pathtracing.md). The shaders clamp to the same numbers
// (pt_common.glsl kMaxBounces, kMaxSamples, kMaxPhotons).
constexpr int kMaxBounces = 8;
constexpr int kMaxSamples = 4;
constexpr int kMinPhotonsLog2 = 14;
constexpr int kMaxPhotonsLog2 = 20;
// Rays per frame at most, every pass together: keeps one frame's submission far under the Windows GPU
// watchdog (2 s), a few hundred ms even on a GPU several times slower than an RX 9070 XT. Per pixel the
// passes trace at most kFixedRaysPerPixel (primary: the surface and its light's shadow ray; di: one
// shadow ray; gi: one reconnection ray) plus, for each path (the samples and the mirror path), two rays per
// vertex (the hit and its next-event shadow ray) over bounces + 3 vertices; each photon at most 4 rays (its
// light's visibility and 3 crossings). Fewer samples first, then fewer bounces; when even 1 / 1 does not fit
// (more than ~6.5 M pixels: 4K native) path tracing is off for that render size, logged, and the frame keeps
// its raster lighting. The reference mode is the same frame repeated, each its own submission and fence, so
// it accumulates in bounded chunks.
constexpr std::uint64_t kMaxFrameRays = 1ull << 27;
constexpr std::uint64_t kFixedRaysPerPixel = 4;
constexpr std::uint64_t kRaysPerPhoton = 4;
constexpr std::size_t kMaxTargets = 262144;
constexpr std::size_t kMaxCausticLights = 64;
// The photons' fixed point (pt_photons.comp splat, pt_caustic.comp accumAt).
constexpr float kCausticFixedPoint = 1024.0f;
// Real-time accumulation: frames of history at most (pt_accumulate.comp).
constexpr float kMaxHistory = 16.0f;
constexpr float kReferenceHistory = 65536.0f;

// Retail's sun (Material.cpp sampleLights, 00608edd): the gidy_sun model's position.
constexpr float kSunX = 4000.0f;
constexpr float kSunY = 4500.0f;
constexpr float kSunZ = 7000.0f;

enum PtStamp : std::uint32_t {
    kPtBegin = 0,
    kPtPrimary,
    kPtDi,
    kPtIndirect,
    kPtGi,
    kPtDenoise,
    kPtCaustics,
    kPtOutput,
    kPtStampCount
};

struct PtParams {
    float sunDir[4];
    float sunColour[4];
    float sky[4];
    std::uint32_t counts[4];
    std::uint32_t flags[4];
    float tuning[4];
    float caustic[4];
    float shadowLight[4]; // the retail shadow slot's light (xyz), w its darkening at the centre (0: none)
    float shadowDisk[4];  // the retail shadow fan: xyz its centre, w its radius
};
static_assert(sizeof(PtParams) == 144, "PtParams must match shaders/rt/pt_common.glsl");

struct PtMaterial {
    std::uint32_t kind = 0;
    std::uint32_t envmap = kNone;
    std::uint32_t bumpmap = kNone;
    float alpha = 1.0f;
    float uv[4] = {1.0f, 1.0f, 0.0f, 0.0f};
    float tint[4] = {1.0f, 1.0f, 1.0f, 1.0f};
};
static_assert(sizeof(PtMaterial) == 48, "PtMaterial must match shaders/rt/pt_common.glsl");


struct GpuTargetBatch {
    float uv[4];
    std::uint32_t info[4];
};
static_assert(sizeof(GpuTargetBatch) == 32, "TargetBatch must match shaders/rt/pt_photons.comp");
// The same mirrors against the shaders' reflection (ShaderInterface.h, scripts/shaders.py).
static_assert(sizeof(PtParams) == shader_interface::kRtPtPrimaryCompSet1Binding0BlockBytes);
static_assert(sizeof(PtMaterial) == shader_interface::kRtPtPrimaryCompSet1Binding1ElementStride);
static_assert(sizeof(GpuTargetBatch) == shader_interface::kRtPtPhotonsCompSet1Binding29ElementStride);
static_assert(shader_interface::kRtPtPrimaryCompPushConstantBytes <= 16 && shader_interface::kRtPtDiCompPushConstantBytes <= 16
              && shader_interface::kRtPtIndirectCompPushConstantBytes <= 16
              && shader_interface::kRtPtGiCompPushConstantBytes <= 16
              && shader_interface::kRtPtAccumulateCompPushConstantBytes <= 16
              && shader_interface::kRtPtPhotonsCompPushConstantBytes <= 16
              && shader_interface::kRtPtCausticCompPushConstantBytes <= 16
              && shader_interface::kRtPtOutputCompPushConstantBytes <= 16);

float toLinear(float c) { return std::pow(std::max(c, 0.0f), 2.2f); }
kotor::Vec3 toLinear(kotor::Vec3 c) { return {toLinear(c.x), toLinear(c.y), toLinear(c.z)}; }
float luminance(kotor::Vec3 c) { return 0.2126f * c.x + 0.7152f * c.y + 0.0722f * c.z; }

void copy3(float* out, kotor::Vec3 v, float w)
{
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    out[3] = w;
}

std::uint32_t floatBits(float value)
{
    std::uint32_t bits = 0;
    std::memcpy(&bits, &value, sizeof(bits));
    return bits;
}

float bitsFloat(std::uint32_t bits)
{
    float value = 0.0f;
    std::memcpy(&value, &bits, sizeof(value));
    return value;
}

// The rays see this static batch (VulkanRemaster's BLAS filter, solid and lit).
bool solidLitBatch(const kotor::TextureBatch& batch)
{
    return batch.indexCount >= 3u && batch.blend != kotor::BlendMode::Additive && batch.maxDistance <= 0.0f
        && batch.shell == 0u && !batch.unlit && batch.depthTest && batch.envOnlyAlpha < 0.0f
        && batch.lightmap == kotor::kNoTexture && kotor::batchShadeMode(batch) <= 0.5f;
}

} // namespace

VulkanPathTracer::VulkanPathTracer() = default;

VulkanPathTracer::~VulkanPathTracer() { destroy(); }

std::uint32_t VulkanPathTracer::parity() const
{
    return owner_ != nullptr ? static_cast<std::uint32_t>(owner_->frameNumber() & 1u) : 0u;
}

// ---------------------------------------------------------------------------------------------
// Setup
// ---------------------------------------------------------------------------------------------

bool VulkanPathTracer::create(VulkanRemaster& owner, std::string& error)
{
    owner_ = &owner;
    device_ = owner.device();
    settings_ = owner.settings();
    pathTracing_ = owner.modes().pathTracing;
    reference_ = owner.modes().ptReference;
    caustics_ = owner.modes().caustics;

    const VkDescriptorType ubo = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
    const VkDescriptorType ssbo = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const VkDescriptorType storage = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
    // shaders/rt/pt_common.glsl, pt_screen.glsl and pt_photons.comp: set 1.
    const std::vector<std::pair<VkDescriptorType, std::uint32_t>> bindings = {
        {ubo, 1},     // 0 params
        {ssbo, 1},    // 1 materials
        {ssbo, 1},    // 2 unused (the lights are rm-rt's lights[] and emissive[], set 0 bindings 3 and 4)
        {ssbo, 1},    // 3 unused
        {ssbo, 1},    // 4 light CDF
        {ssbo, 1},    // 5 DI reservoirs
        {ssbo, 1},    // 6 GI reservoirs
        {sampled, 1}, // 7 scene depth
        {sampled, 1}, // 8 motion
        {storage, 1}, // 9 position
        {storage, 1}, // 10 normal
        {sampled, 1}, // 11 previous position
        {sampled, 1}, // 12 previous normal
        {storage, 1}, // 13 albedo
        {storage, 1}, // 14 emission
        {storage, 1}, // 15 direct
        {storage, 1}, // 16 indirect
        {storage, 1}, // 17 specular
        {storage, 1}, // 18 accumulated diffuse
        {sampled, 1}, // 19 previous accumulated diffuse
        {storage, 1}, // 20 accumulated specular
        {sampled, 1}, // 21 previous accumulated specular
        {sampled, 1}, // 22 denoised diffuse
        {storage, 1}, // 23 colour
        {ssbo, 1},    // 24 caustic accumulation
        {storage, 1}, // 25 caustic
        {sampled, 1}, // 26 previous caustic
        {sampled, 1}, // 27 colour copy
        {ssbo, 1},    // 28 caustic targets
        {ssbo, 1},    // 29 caustic target batches
        {ssbo, 1},    // 30 caustic lights
    };
    setLayout_ = owner.createSetLayout(bindings, VK_SHADER_STAGE_COMPUTE_BIT);
    compositeSetLayout_ = owner.createSetLayout({{sampled, 1}}, VK_SHADER_STAGE_FRAGMENT_BIT);
    if (setLayout_ == VK_NULL_HANDLE || compositeSetLayout_ == VK_NULL_HANDLE) {
        error = "path tracing set layouts failed";
        return false;
    }
    const std::uint32_t sets = VulkanRemaster::kMaxSlots * 2u;
    const VkDescriptorPoolSize sizes[] = {
        {ubo, sets},
        {ssbo, sets * 10u},
        {sampled, sets * 9u + VulkanRemaster::kMaxSlots},
        {storage, sets * 11u},
    };
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = sets + VulkanRemaster::kMaxSlots;
    poolInfo.poolSizeCount = 4;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "path tracing descriptor pool failed";
        return false;
    }
    const auto allocate = [&](VkDescriptorSetLayout layout) {
        VkDescriptorSetAllocateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        info.descriptorPool = pool_;
        info.descriptorSetCount = 1;
        info.pSetLayouts = &layout;
        VkDescriptorSet set = VK_NULL_HANDLE;
        return vkAllocateDescriptorSets(device_, &info, &set) == VK_SUCCESS ? set : VK_NULL_HANDLE;
    };
    for (Slot& slot : slots_) {
        slot.set = allocate(setLayout_);
        slot.outputSet = allocate(setLayout_);
        slot.compositeSet = allocate(compositeSetLayout_);
        if (slot.set == VK_NULL_HANDLE || slot.outputSet == VK_NULL_HANDLE || slot.compositeSet == VK_NULL_HANDLE) {
            error = "path tracing descriptor sets failed";
            return false;
        }
        const VkBufferUsageFlags storageUsage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
        if (!ensureHostBuffer(slot.params, sizeof(PtParams), VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT)
            || !ensureHostBuffer(slot.materials, 64u * sizeof(PtMaterial), storageUsage)
            || !ensureHostBuffer(slot.lightCdf, 256u * sizeof(float), storageUsage)
            || !ensureHostBuffer(slot.targets, 64u * sizeof(Target), storageUsage)
            || !ensureHostBuffer(slot.targetBatches, 16u * sizeof(GpuTargetBatch), storageUsage)
            || !ensureHostBuffer(slot.causticLights, kMaxCausticLights * 16u, storageUsage)) {
            error = "path tracing buffers failed";
            return false;
        }
    }
    if (!createPipelines(error) || !createCompositePipeline(error)) {
        return false;
    }
    if (pathTracing_) {
        denoiser_ = createRemasterDenoiser(reference_ ? std::string("none") : owner.modes().denoiser);
        if (!denoiser_->create(owner, error)) {
            return false;
        }
    }
    if (owner.modes().stats) {
        VkQueryPoolCreateInfo query{};
        query.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        query.queryType = VK_QUERY_TYPE_TIMESTAMP;
        query.queryCount = kPtStampCount * VulkanRemaster::kMaxSlots;
        if (vkCreateQueryPool(device_, &query, nullptr, &queryPool_) != VK_SUCCESS) {
            queryPool_ = VK_NULL_HANDLE;
        }
    }
    // KOTOR_PT_DEBUG=1: the output shows the confirmed surfaces' normals, magenta where the raster stays.
#ifdef _WIN32
    char* debug = nullptr;
    std::size_t length = 0;
    if (_dupenv_s(&debug, &length, "KOTOR_PT_DEBUG") == 0 && debug != nullptr) {
        debug_ = debug[0] == '1';
        std::free(debug);
    }
#else
    const char* debug = std::getenv("KOTOR_PT_DEBUG");
    debug_ = debug != nullptr && debug[0] == '1';
#endif
    ready_ = true;
    logInfo(concat("remaster path tracer: ", pathTracing_ ? (reference_ ? "reference" : "real time") : "off",
                   " caustics=", caustics_ ? "on" : "off", pathTracing_ ? concat(" bounces=", std::clamp(settings_.ptBounces, 1, kMaxBounces),
                   " spp=", std::clamp(settings_.ptSamples, 1, kMaxSamples), " restir=", settings_.ptRestir ? "on" : "off",
                   " sun=", settings_.ptSun ? "on" : "off", " denoiser=", denoiser_ ? denoiser_->name() : "none") : std::string(),
                   caustics_ ? concat(" photons=2^", std::clamp(settings_.causticPhotons, kMinPhotonsLog2, kMaxPhotonsLog2))
                             : std::string()));
    return true;
}

bool VulkanPathTracer::createPipelines(std::string& error)
{
    VkPushConstantRange push{VK_SHADER_STAGE_COMPUTE_BIT, 0, 16};
    const VkDescriptorSetLayout sets[2] = {owner_->rtSetLayout(), setLayout_};
    VkPipelineLayoutCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    info.setLayoutCount = 2;
    info.pSetLayouts = sets;
    info.pushConstantRangeCount = 1;
    info.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &info, nullptr, &layout_) != VK_SUCCESS) {
        error = "path tracing pipeline layout failed";
        return false;
    }
    if (!owner_->createComputePipeline(kPtPrimaryCompSpv, sizeof(kPtPrimaryCompSpv), layout_, primary_, error)
        || !owner_->createComputePipeline(kPtOutputCompSpv, sizeof(kPtOutputCompSpv), layout_, output_, error)) {
        return false;
    }
    if (pathTracing_
        && (!owner_->createComputePipeline(kPtDiCompSpv, sizeof(kPtDiCompSpv), layout_, di_, error)
            || !owner_->createComputePipeline(kPtIndirectCompSpv, sizeof(kPtIndirectCompSpv), layout_, indirect_, error)
            || !owner_->createComputePipeline(kPtGiCompSpv, sizeof(kPtGiCompSpv), layout_, gi_, error)
            || !owner_->createComputePipeline(kPtAccumulateCompSpv, sizeof(kPtAccumulateCompSpv), layout_, accumulate_,
                                              error))) {
        return false;
    }
    if (caustics_
        && (!owner_->createComputePipeline(kPtPhotonsCompSpv, sizeof(kPtPhotonsCompSpv), layout_, photons_, error)
            || !owner_->createComputePipeline(kPtCausticCompSpv, sizeof(kPtCausticCompSpv), layout_, caustic_, error))) {
        return false;
    }
    return true;
}

// Inside the resumed scene pass: blend ONE, ONE_MINUS_SRC_ALPHA onto the HDR colour (pt_composite.frag);
// the motion and reactive targets are left alone.
bool VulkanPathTracer::createCompositePipeline(std::string& error)
{
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 1;
    layoutInfo.pSetLayouts = &compositeSetLayout_;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &compositeLayout_) != VK_SUCCESS) {
        error = "path tracing composite layout failed";
        return false;
    }
    const VkShaderModule vertex = owner_->shaderModule(kRmCompositeVertSpv, sizeof(kRmCompositeVertSpv));
    const VkShaderModule fragment = owner_->shaderModule(kPtCompositeFragSpv, sizeof(kPtCompositeFragSpv));
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1] = stages[0];
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    VkPipelineInputAssemblyStateCreateInfo inputAssembly{};
    inputAssembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    inputAssembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo viewport{};
    viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewport.viewportCount = 1;
    viewport.scissorCount = 1;
    VkPipelineRasterizationStateCreateInfo raster{};
    raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_NONE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    std::array<VkPipelineColorBlendAttachmentState, 3> attachments{};
    attachments[0].colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT;
    attachments[0].blendEnable = VK_TRUE;
    attachments[0].srcColorBlendFactor = VK_BLEND_FACTOR_ONE;
    attachments[0].dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    attachments[0].colorBlendOp = VK_BLEND_OP_ADD;
    attachments[0].srcAlphaBlendFactor = VK_BLEND_FACTOR_ZERO;
    attachments[0].dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
    attachments[0].alphaBlendOp = VK_BLEND_OP_ADD;
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = 3;
    blend.pAttachments = attachments.data();
    const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 2;
    dynamic.pDynamicStates = dynamicStates;
    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = 3;
    rendering.pColorAttachmentFormats = owner_->sceneFormats().data();
    rendering.depthAttachmentFormat = owner_->depthFormat();
    rendering.stencilAttachmentFormat = owner_->depthFormat();
    VkGraphicsPipelineCreateInfo pipeline{};
    pipeline.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    pipeline.pNext = &rendering;
    pipeline.stageCount = 2;
    pipeline.pStages = stages;
    pipeline.pVertexInputState = &vertexInput;
    pipeline.pInputAssemblyState = &inputAssembly;
    pipeline.pViewportState = &viewport;
    pipeline.pRasterizationState = &raster;
    pipeline.pMultisampleState = &multisample;
    pipeline.pDepthStencilState = &depth;
    pipeline.pColorBlendState = &blend;
    pipeline.pDynamicState = &dynamic;
    pipeline.layout = compositeLayout_;
    const VkResult result =
        vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &pipeline, nullptr, &compositePipeline_);
    vkDestroyShaderModule(device_, vertex, nullptr);
    vkDestroyShaderModule(device_, fragment, nullptr);
    if (result != VK_SUCCESS) {
        error = concat("path tracing composite pipeline failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

bool VulkanPathTracer::createDeviceBuffer(Buffer& out, VkDeviceSize size, std::string& error)
{
    destroyBuffer(out);
    out.size = std::max<VkDeviceSize>(size, 16u);
    if (!owner_->createBuffer(out.size, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                              VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, out.buffer, out.memory, error)) {
        out = Buffer{};
        return false;
    }
    return true;
}

bool VulkanPathTracer::ensureHostBuffer(Buffer& buffer, VkDeviceSize size, VkBufferUsageFlags usage)
{
    size = std::max<VkDeviceSize>(size, 16u);
    if (buffer.buffer != VK_NULL_HANDLE && buffer.size >= size) {
        return true;
    }
    // Only this slot's earlier frames used the buffer, and their fence has been waited on.
    destroyBuffer(buffer);
    VkDeviceSize capacity = 4096u;
    while (capacity < size) {
        capacity *= 2u;
    }
    std::string error;
    if (!owner_->createBuffer(capacity, usage,
                              VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, buffer.buffer,
                              buffer.memory, error)) {
        logError(concat("remaster path tracer: ", error));
        buffer = Buffer{};
        return false;
    }
    buffer.size = capacity;
    vkMapMemory(device_, buffer.memory, 0, VK_WHOLE_SIZE, 0, &buffer.mapped);
    return true;
}

void VulkanPathTracer::destroyBuffer(Buffer& buffer)
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (buffer.buffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, buffer.buffer, nullptr);
    }
    if (buffer.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, buffer.memory, nullptr);
    }
    buffer = Buffer{};
}

void VulkanPathTracer::destroyImages()
{
    if (owner_ == nullptr) {
        return;
    }
    for (Image* image : {&position_[0], &position_[1], &normal_[0], &normal_[1], &albedo_, &emission_, &directLight_,
                         &indirectLight_, &specular_, &accumDiffuse_[0], &accumDiffuse_[1], &accumSpecular_[0],
                         &accumSpecular_[1], &causticImage_[0], &causticImage_[1], &colour_, &colourCopy_}) {
        owner_->destroyImage(*image);
    }
    destroyBuffer(diReservoirs_);
    destroyBuffer(giReservoirs_);
    destroyBuffer(causticAccum_);
    imagesReady_ = false;
}

bool VulkanPathTracer::createImages(std::string& error)
{
    const VkImageUsageFlags usage = VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    const VkImageAspectFlags colour = VK_IMAGE_ASPECT_COLOR_BIT;
    const VkFormat wide = VK_FORMAT_R32G32B32A32_SFLOAT;
    const VkFormat half = VK_FORMAT_R16G16B16A16_SFLOAT;
    for (std::size_t i = 0; i < 2; ++i) {
        if (!owner_->createImage(wide, usage, colour, position_[i], error)
            || !owner_->createImage(wide, usage, colour, normal_[i], error)
            || !owner_->createImage(half, usage, colour, accumDiffuse_[i], error)
            || !owner_->createImage(half, usage, colour, accumSpecular_[i], error)
            || !owner_->createImage(half, usage, colour, causticImage_[i], error)) {
            return false;
        }
    }
    for (Image* image : {&albedo_, &emission_, &directLight_, &indirectLight_, &specular_, &colour_}) {
        if (!owner_->createImage(half, usage, colour, *image, error)) {
            return false;
        }
    }
    if (!owner_->createImage(owner_->sceneFormats()[0], VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                             colour, colourCopy_, error)) {
        return false;
    }
    const VkDeviceSize pixels = static_cast<VkDeviceSize>(extent_.width) * extent_.height;
    // The reservoirs exist only while the path tracer runs; caustics alone get placeholders.
    if (!createDeviceBuffer(diReservoirs_, pathTracing_ ? pixels * 2u * 16u : 16u, error)
        || !createDeviceBuffer(giReservoirs_, pathTracing_ ? pixels * 2u * 32u : 16u, error)
        || !createDeviceBuffer(causticAccum_, caustics_ ? pixels * 3u * 4u : 16u, error)) {
        return false;
    }
    return true;
}

void VulkanPathTracer::resize(VkExtent2D extent)
{
    if (!ready_) {
        return;
    }
    if (imagesReady_ && extent.width == extent_.width && extent.height == extent_.height) {
        return;
    }
    if (imagesReady_) {
        gpuIdle(device_, "vkDeviceWaitIdle (path tracer resize)"); // frames in flight still read and write these images and buffers
    }
    destroyImages();
    extent_ = extent;
    budgetLogged_ = false;
    if (extent_.width == 0 || extent_.height == 0) {
        return;
    }
    const VkDeviceSize pixels = static_cast<VkDeviceSize>(extent_.width) * extent_.height;
    // Not even 1 bounce / 1 path fits the frame's ray budget at this size (prepare would refuse every frame):
    // no images either.
    const std::uint64_t photons = caustics_ ? 1ull << std::clamp(settings_.causticPhotons, kMinPhotonsLog2, kMaxPhotonsLog2) : 0u;
    const std::uint64_t leastRays = pixels * (kFixedRaysPerPixel + (pathTracing_ ? 2u * 2u * 4u : 0u)) + photons * kRaysPerPhoton;
    if (leastRays > kMaxFrameRays) {
        logWarn(concat("remaster path tracer: off at ", extent_.width, "x", extent_.height, " (at least ", leastRays,
                       " rays a frame; the budget is ", kMaxFrameRays,
                       "): lower the render scale or use an FSR quality mode"));
        return;
    }
    // Bytes per pixel: position and normal x2 (RGBA32F), 12 RGBA16F images (accumulation x2 x2, caustics x2,
    // albedo, emission, direct, indirect, specular, colour), the colour copy; the ReSTIR reservoirs (DI 2 x 16,
    // GI 2 x 32) and the denoiser's 4 RGBA16F images while path tracing; the caustic accumulator.
    const VkDeviceSize bytes = pixels * (4u * 16u + 12u * 8u + 8u + (pathTracing_ ? 2u * 16u + 2u * 32u + 4u * 8u : 0u)
                                         + (caustics_ ? 12u : 0u));
    // The largest storage buffer (the GI reservoirs, 64 bytes a pixel) is bound whole.
    if ((pathTracing_ && !storageRangeAllows(owner_->physicalDevice(), pixels * 2u * 32u, "path tracer GI reservoirs"))
        || (caustics_ && !storageRangeAllows(owner_->physicalDevice(), pixels * 3u * 4u, "caustic accumulator"))) {
        logWarn(concat("remaster path tracer: off at ", extent_.width, "x", extent_.height,
                       " (a screen buffer is larger than the device can bind): lower the render scale"));
        return;
    }
    if (!vramAllows(owner_->physicalDevice(), bytes, "path tracer screen targets")) {
        logWarn(concat("remaster path tracer: off at ", extent_.width, "x", extent_.height,
                       " (its screen targets do not fit the VRAM budget)"));
        return;
    }
    std::string error;
    if (!createImages(error)) {
        logError(concat("remaster path tracer: screen images failed: ", error));
        destroyImages();
        return;
    }
    if (denoiser_) {
        denoiser_->resize(*owner_);
    }
    imagesReady_ = true;
    reset_ = true;
    logInfo(concat("remaster path tracer: screen targets ", extent_.width, "x", extent_.height, " (",
                   bytes / (1024u * 1024u), " MiB)"));
}

void VulkanPathTracer::destroy()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    gpuIdle(device_, "vkDeviceWaitIdle (path tracer destroy)");
    if (denoiser_) {
        denoiser_->destroy(*owner_);
        denoiser_.reset();
    }
    destroyImages();
    for (Slot& slot : slots_) {
        for (Buffer* buffer : {&slot.params, &slot.materials, &slot.lightCdf, &slot.targets,
                               &slot.targetBatches, &slot.causticLights}) {
            destroyBuffer(*buffer);
        }
        slot = Slot{};
    }
    for (VkPipeline* pipeline : {&primary_, &di_, &indirect_, &gi_, &accumulate_, &photons_, &caustic_, &output_,
                                 &compositePipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkPipelineLayout* layout : {&layout_, &compositeLayout_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    for (VkDescriptorSetLayout* layout : {&setLayout_, &compositeSetLayout_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    if (queryPool_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, queryPool_, nullptr);
        queryPool_ = VK_NULL_HANDLE;
    }
    ready_ = false;
    device_ = VK_NULL_HANDLE;
    owner_ = nullptr;
}

VkImageView VulkanPathTracer::positionView(bool previous) const
{
    const std::uint32_t p = parity();
    return position_[previous ? p ^ 1u : p].view;
}

VkImageView VulkanPathTracer::normalView() const { return normal_[parity()].view; }

// ---------------------------------------------------------------------------------------------
// Scene
// ---------------------------------------------------------------------------------------------

void VulkanPathTracer::sceneChanged()
{
    scene_ = nullptr;
    targetBatches_.clear();
    targets_.clear();
    targetArea_ = 0.0f;
    reset_ = true;
    if (denoiser_) {
        denoiser_->reset();
    }
}

void VulkanPathTracer::setScene(const kotor::Scene& scene)
{
    clock_ = scene.clock;
    scene_ = &scene;
}

void VulkanPathTracer::beginMaterials(std::uint32_t slot, std::size_t records)
{
    slot_ = slot % VulkanRemaster::kMaxSlots;
    materialsFrame_ = owner_->frameNumber();
    frameTargets_.clear();
    Slot& data = slots_[slot_];
    materialCapacity_ = 0;
    if (!ensureHostBuffer(data.materials, std::max<std::size_t>(records, 1u) * sizeof(PtMaterial),
                          VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) {
        return;
    }
    materialCapacity_ = records;
    auto* materials = static_cast<PtMaterial*>(data.materials.mapped);
    std::fill(materials, materials + records, PtMaterial{});
}

void VulkanPathTracer::writeMaterial(std::uint32_t record, const kotor::TextureBatch& batch, std::uint32_t geomFlags,
                                     bool staticMesh)
{
    if (record >= materialCapacity_) {
        return;
    }
    // Texture indices past what the bindless array holds (or the trailing white) are no map.
    const std::uint32_t textures = owner_->textureCount();
    const auto valid = [&](std::uint32_t texture) { return texture != kotor::kNoTexture && texture + 1u < textures; };
    PtMaterial m;
    const kotor::BatchUv uv = kotor::batchUvAt(batch, clock_);
    m.uv[0] = uv.scaleU;
    m.uv[1] = uv.scaleV;
    m.uv[2] = uv.offsetU;
    m.uv[3] = uv.offsetV;
    const bool water = batch.blend == kotor::BlendMode::Alpha && batch.envOnlyAlpha >= 0.0f;
    if ((geomFlags & kGeomTransmissive) != 0u) {
        m.kind |= kMatTransmissive | (water ? kMatWater : 0u);
        m.alpha = water ? batch.envOnlyAlpha : 1.0f;
    }
    if (valid(batch.envmap)) {
        m.envmap = batch.envmap;
        if (!water) {
            m.kind |= kMatEnvMap;
            // scene.frag: the lightmap / bump route adds the reflection to the lit texel, the vertex-lit
            // route mixes them by the texel's alpha.
            if (valid(batch.lightmap) || valid(batch.bumpmap)) {
                m.kind |= kMatEnvAdd;
            }
        }
    }
    if (valid(batch.bumpmap)) {
        m.bumpmap = batch.bumpmap;
    }
    if ((geomFlags & kGeomUnlit) != 0u) {
        m.kind |= kMatUnlit;
    }
    // The GL material diffuse scales the vertex-lit path only (retail 00473b55); lightmaps ignore it.
    if ((geomFlags & kGeomLightmap) == 0u) {
        m.tint[0] = std::clamp(batch.materialDiffuse.x, 0.0f, 1.0f);
        m.tint[1] = std::clamp(batch.materialDiffuse.y, 0.0f, 1.0f);
        m.tint[2] = std::clamp(batch.materialDiffuse.z, 0.0f, 1.0f);
    }
    static_cast<PtMaterial*>(slots_[slot_].materials.mapped)[record] = m;

    if (staticMesh && caustics_ && (geomFlags & kGeomTransmissive) != 0u) {
        TargetBatch target;
        target.firstIndex = batch.firstIndex;
        target.indexCount = batch.indexCount - batch.indexCount % 3u;
        target.texture = valid(batch.texture) ? batch.texture : 0u; // read through the bindless array
        target.kind = m.kind;
        target.bumpmap = m.bumpmap;
        target.alpha = m.alpha;
        target.uv = uv;
        target.source = &batch;
        frameTargets_.push_back(target);
    }
}

// The caustic targets: the static mesh's water and pane triangles, picked by area.
void VulkanPathTracer::buildTargets(const kotor::Scene& scene)
{
    ++targetGeneration_;
    targetBatches_ = frameTargets_;
    targets_.clear();
    targetArea_ = 0.0f;
    targetMin_ = {1e30f, 1e30f, 1e30f};
    targetMax_ = {-1e30f, -1e30f, -1e30f};
    for (std::size_t index = 0; index < targetBatches_.size(); ++index) {
        const TargetBatch& batch = targetBatches_[index];
        // 64-bit sum: a corrupt batch whose 32-bit firstIndex + indexCount wraps must not pass the check
        // (MSVC /analyze C26451; the reads below would then index past scene.indices).
        if (std::uint64_t{batch.firstIndex} + batch.indexCount > scene.indices.size()) {
            continue;
        }
        for (std::uint32_t i = 0; i + 2u < batch.indexCount && targets_.size() < kMaxTargets; i += 3u) {
            const std::uint32_t a = scene.indices[batch.firstIndex + i];
            const std::uint32_t b = scene.indices[batch.firstIndex + i + 1u];
            const std::uint32_t c = scene.indices[batch.firstIndex + i + 2u];
            if (a >= scene.vertices.size() || b >= scene.vertices.size() || c >= scene.vertices.size()) {
                continue;
            }
            const kotor::SceneVertex& va = scene.vertices[a];
            const kotor::SceneVertex& vb = scene.vertices[b];
            const kotor::SceneVertex& vc = scene.vertices[c];
            const float area = 0.5f * kotor::length(kotor::cross(vb.position - va.position, vc.position - va.position));
            if (area < 1e-6f) {
                continue;
            }
            targetArea_ += area;
            Target t{};
            copy3(t.p0, va.position, area);
            copy3(t.p1, vb.position, targetArea_);
            copy3(t.p2, vc.position, bitsFloat(static_cast<std::uint32_t>(index)));
            t.uv01[0] = va.uv.x;
            t.uv01[1] = va.uv.y;
            t.uv01[2] = vb.uv.x;
            t.uv01[3] = vb.uv.y;
            t.uv2[0] = vc.uv.x;
            t.uv2[1] = vc.uv.y;
            targets_.push_back(t);
            for (const kotor::Vec3& p : {va.position, vb.position, vc.position}) {
                targetMin_ = {std::min(targetMin_.x, p.x), std::min(targetMin_.y, p.y), std::min(targetMin_.z, p.z)};
                targetMax_ = {std::max(targetMax_.x, p.x), std::max(targetMax_.y, p.y), std::max(targetMax_.z, p.z)};
            }
        }
    }
    // The CDF over the area, normalised.
    if (targetArea_ > 0.0f) {
        for (Target& t : targets_) {
            t.p1[3] /= targetArea_;
        }
        targets_.back().p1[3] = 1.0f;
    }
    logInfo(concat("remaster caustics: ", targets_.size(), " water / pane triangles in ", targetBatches_.size(),
                   " batches, ", static_cast<int>(targetArea_), " square units"));
}

// ---------------------------------------------------------------------------------------------
// Frame
// ---------------------------------------------------------------------------------------------

void VulkanPathTracer::stamp(VkCommandBuffer commandBuffer, std::uint32_t marker)
{
    if (queryPool_ == VK_NULL_HANDLE) {
        return;
    }
    vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queryPool_,
                        slot_ * kPtStampCount + marker);
    slots_[slot_].stampMask |= 1u << marker;
}

void VulkanPathTracer::readTimestamps()
{
    Slot& data = slots_[slot_];
    if (queryPool_ == VK_NULL_HANDLE || data.stampMask != (1u << kPtStampCount) - 1u) {
        return;
    }
    std::uint64_t values[kPtStampCount]{};
    if (vkGetQueryPoolResults(device_, queryPool_, slot_ * kPtStampCount, kPtStampCount, sizeof(values), values,
                              sizeof(std::uint64_t), VK_QUERY_RESULT_64_BIT)
        != VK_SUCCESS) {
        return;
    }
    const double toMs = static_cast<double>(owner_->timestampPeriod()) / 1.0e6;
    for (std::uint32_t i = 1; i < kPtStampCount; ++i) {
        timeSums_[i] += static_cast<double>(values[i] - values[i - 1]) * toMs;
    }
    timeSums_[0] += static_cast<double>(values[kPtOutput] - values[kPtBegin]) * toMs;
    if (++timeFrames_ >= 60u) {
        const double n = static_cast<double>(timeFrames_);
        const auto ms = [&](std::uint32_t i) {
            char text[32];
            std::snprintf(text, sizeof(text), "%.3f", timeSums_[i] / n);
            return std::string(text);
        };
        logInfo(concat("remaster pt gpu ms (avg of ", timeFrames_, " frames, ", extent_.width, "x", extent_.height,
                       "): primary ", ms(kPtPrimary), " di ", ms(kPtDi), " indirect ", ms(kPtIndirect), " gi ",
                       ms(kPtGi), " accumulate+denoise ", ms(kPtDenoise), " caustics ", ms(kPtCaustics), " output ",
                       ms(kPtOutput), " total ", ms(0), " | lights ", lightCount_, " emitters ", emitterCount_,
                       " caustic targets ", targets_.size(), " caustic lights ", causticLightCount_));
        timeSums_ = {};
        timeFrames_ = 0;
    }
}

bool VulkanPathTracer::prepare(VkCommandBuffer commandBuffer, const kotor::Scene& scene, const SceneCamera& camera,
                               bool cut)
{
    traced_ = false;
    // The materials (and this frame's slot) come from this frame's acceleration structure build; without
    // it the slot may still be a frame in flight's, whose descriptor sets must not be rewritten.
    if (!ready() || materialCapacity_ == 0 || materialsFrame_ != owner_->frameNumber()
        || slot_ != owner_->slot() % VulkanRemaster::kMaxSlots) {
        return false;
    }
    readTimestamps();
    if (queryPool_ != VK_NULL_HANDLE) {
        vkCmdResetQueryPool(commandBuffer, queryPool_, slot_ * kPtStampCount, kPtStampCount);
        slots_[slot_].stampMask = 0;
    }
    if (scene_ != &scene) {
        setScene(scene);
    }
    Slot& data = slots_[slot_];

    // History: a cut, a new scene or new targets drop it; the reference mode also restarts whenever the
    // view moves.
    const bool moved = kotor::length(camera.eye - lastEye_) > 1e-4f || kotor::length(camera.forward - lastForward_) > 1e-5f;
    lastEye_ = camera.eye;
    lastForward_ = camera.forward;
    frameReset_ = reset_ || cut || (reference_ && moved);
    reset_ = false;
    referenceFrames_ = frameReset_ ? 1u : referenceFrames_ + 1u;
    if (frameReset_ && denoiser_) {
        denoiser_->reset();
    }

    // Caustic targets: rebuilt when this frame's static transmissive batches differ from the built ones.
    if (caustics_) {
        bool same = frameTargets_.size() == targetBatches_.size();
        for (std::size_t i = 0; same && i < frameTargets_.size(); ++i) {
            same = frameTargets_[i].firstIndex == targetBatches_[i].firstIndex
                && frameTargets_[i].indexCount == targetBatches_[i].indexCount;
        }
        if (!same) {
            buildTargets(scene);
        }
        for (std::size_t i = 0; i < targetBatches_.size() && i < frameTargets_.size(); ++i) {
            targetBatches_[i].uv = frameTargets_[i].uv; // this frame's animation
        }
    }

    // ---- lights: [0] the sun, [1 + i] rm-rt's lights[i], then rm-rt's emissive[] triangles ----
    const auto& rtLights = owner_->lightSummaries();
    const auto& rtEmissive = owner_->emissiveSummaries();
    // What rm-rt uploaded this frame (its buffers may have failed to grow: then fewer than the summaries).
    const std::size_t rtLightCount = std::min<std::size_t>(rtLights.size(), owner_->lightCount());
    lightCount_ = static_cast<std::uint32_t>(1u + rtLightCount);
    emitterCount_ = pathTracing_ ? static_cast<std::uint32_t>(std::min<std::size_t>(rtEmissive.size(), owner_->emissiveCount()))
                                 : 0u;
    const std::uint32_t total = lightCount_ + emitterCount_;
    if (!ensureHostBuffer(data.lightCdf, total * sizeof(float), VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) {
        return false;
    }
    const bool sunOn = settings_.ptSun;
    const kotor::Vec3 sunDir = kotor::normalize(kotor::Vec3{kSunX, kSunY, kSunZ});
    const kotor::Vec3 sunColour = sunOn ? toLinear(scene.diffuse) : kotor::Vec3{};
    auto* cdf = static_cast<float*>(data.lightCdf.mapped);
    std::vector<float>& weights = weights_; // kept between frames: no allocation once it has grown
    weights.assign(total, 0.0f);
    // The sun weighs as much as a bright lamp at arm's length: inside, its rays mostly end on a roof.
    weights[0] = luminance(sunColour) * 0.5f;
    const float reach = 400.0f;
    for (std::size_t i = 0; i < rtLightCount; ++i) {
        const VulkanRemaster::LightSummary& light = rtLights[i];
        const float radius = light.radius;
        const float k = 9.0f / (2.0f * radius * radius);
        // Weight: its colour where the eye is (or at its radius, whichever is nearer), so lamps by
        // the camera get most samples. ReSTIR's reuse spreads what each pixel finds.
        const float distance = std::max(kotor::length(light.position - camera.eye) - radius * 0.5f, 0.0f);
        if (distance < reach + radius) {
            const float attenuation = std::pow(1.0f / (1.0f + k * distance * distance), 2.2f);
            weights[1 + i] = luminance(toLinear(light.colour)) * std::max(attenuation, 0.002f);
        }
    }
    for (std::uint32_t i = 0; i < emitterCount_; ++i) {
        const float d = kotor::length(rtEmissive[i].centre - camera.eye);
        // Its area x radiance (before the texel) over the distance to the eye.
        weights[lightCount_ + i] = d < reach ? std::max(rtEmissive[i].power, 0.0f) * 0.5f / (3.14159265f * std::max(d * d, 1.0f)) : 0.0f;
    }
    double sum = 0.0;
    for (float w : weights) {
        sum += w;
    }
    double running = 0.0;
    for (std::uint32_t i = 0; i < total; ++i) {
        running += weights[i];
        cdf[i] = sum > 0.0 ? static_cast<float>(running / sum) : static_cast<float>(i + 1u) / static_cast<float>(total);
    }
    cdf[total - 1u] = 1.0f;

    // ---- caustic lights: the sun and the lamps whose reach meets the targets ----
    causticLightCount_ = 0;
    photonCount_ = 0;
    if (caustics_ && !targets_.empty()) {
        if (data.targetGeneration != targetGeneration_) {
            if (!ensureHostBuffer(data.targets, targets_.size() * sizeof(Target), VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) {
                return false;
            }
            std::memcpy(data.targets.mapped, targets_.data(), targets_.size() * sizeof(Target));
            data.targetGeneration = targetGeneration_;
        }
        if (!ensureHostBuffer(data.targetBatches, targetBatches_.size() * sizeof(GpuTargetBatch),
                              VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) {
            return false;
        }
        auto* batches = static_cast<GpuTargetBatch*>(data.targetBatches.mapped);
        for (std::size_t i = 0; i < targetBatches_.size(); ++i) {
            const TargetBatch& b = targetBatches_[i];
            GpuTargetBatch g{};
            g.uv[0] = b.uv.scaleU;
            g.uv[1] = b.uv.scaleV;
            g.uv[2] = b.uv.offsetU;
            g.uv[3] = b.uv.offsetV;
            g.info[0] = b.texture;
            g.info[1] = b.kind;
            g.info[2] = b.bumpmap;
            g.info[3] = floatBits(b.alpha);
            batches[i] = g;
        }
        std::vector<std::pair<float, std::uint32_t>>& candidates = causticCandidates_; // no per-frame allocation
        candidates.clear();
        const kotor::Vec3 centre = (targetMin_ + targetMax_) * 0.5f;
        const float halfDiagonal = kotor::length(targetMax_ - targetMin_) * 0.5f;
        if (sunOn && luminance(sunColour) > 0.0f) {
            candidates.emplace_back(luminance(sunColour), 0u);
        }
        for (std::size_t i = 0; i < rtLightCount; ++i) {
            const VulkanRemaster::LightSummary& light = rtLights[i];
            const float radius = light.radius;
            const float gap = std::max(kotor::length(light.position - centre) - halfDiagonal, 0.0f);
            if (gap > radius) {
                continue;
            }
            const float k = 9.0f / (2.0f * radius * radius);
            const float attenuation = std::pow(1.0f / (1.0f + k * gap * gap), 2.2f);
            candidates.emplace_back(luminance(toLinear(light.colour)) * attenuation, static_cast<std::uint32_t>(1u + i));
        }
        std::sort(candidates.begin(), candidates.end(), std::greater<>());
        if (candidates.size() > kMaxCausticLights) {
            candidates.resize(kMaxCausticLights);
        }
        double causticSum = 0.0;
        for (const auto& candidate : candidates) {
            causticSum += candidate.first;
        }
        if (causticSum > 0.0) {
            auto* out = static_cast<float*>(data.causticLights.mapped);
            double run = 0.0;
            for (std::size_t i = 0; i < candidates.size(); ++i) {
                run += candidates[i].first;
                out[i * 4u] = bitsFloat(candidates[i].second);
                out[i * 4u + 1u] = static_cast<float>(run / causticSum);
                out[i * 4u + 2u] = 0.0f;
                out[i * 4u + 3u] = 0.0f;
            }
            out[(candidates.size() - 1u) * 4u + 1u] = 1.0f;
            causticLightCount_ = static_cast<std::uint32_t>(candidates.size());
            photonCount_ = 1u << std::clamp(settings_.causticPhotons, kMinPhotonsLog2, kMaxPhotonsLog2);
        }
    }

    // ---- parameters ----
    PtParams params{};
    copy3(params.sunDir, sunDir, sunOn ? 1.0f : 0.0f);
    copy3(params.sunColour, sunColour, 0.0f);
    // The sky: the ambient every lit thing gets in Classic, the sun's ambient-only light (ARE SunAmbient) plus
    // GL_LIGHT_MODEL_AMBIENT (ARE DynAmbientColor, retail 00451674; Material.cpp sampleLights). An area like
    // unk_m41aa has a black sun and lights its creatures with DynAmbient alone. A surface open to the whole sky
    // gets exactly that ambient (D = L for a uniform sky); an occluded one gets less.
    const kotor::Vec3 ambient = scene.ambient + scene.dynamicAmbient;
    const kotor::Vec3 skyColour{std::min(ambient.x, 1.0f), std::min(ambient.y, 1.0f), std::min(ambient.z, 1.0f)};
    copy3(params.sky, toLinear(skyColour), owner_->emissiveThreshold());
    if (pathTracing_) {
        // What light the path tracer gathers (docs/remaster/pathtracing.md "Lighting reconstruction"), in display
        // terms. Logged when it changes (one path tracer per process).
        static std::string logged;
        const auto rgb = [](kotor::Vec3 c) { return concat(c.x, " ", c.y, " ", c.z); };
        std::string lights = concat("sun ", sunOn ? rgb(scene.diffuse) : std::string("off"),
                                    " (ARE sun/moon diffuse), sky ", rgb(skyColour),
                                    " (ARE sun ambient + DynAmbientColor), lamps ", rtLightCount, ", emitters ",
                                    emitterCount_);
        if (lights != logged) {
            logInfo(concat("remaster path tracer light: ", lights,
                           "; lightmapped surfaces are lit by their lightmap, the rest is path traced"));
            logged = std::move(lights);
        }
    }
    params.counts[0] = lightCount_;
    params.counts[1] = emitterCount_;
    params.counts[2] = causticLightCount_ > 0 ? static_cast<std::uint32_t>(targets_.size()) : 0u;
    params.counts[3] = causticLightCount_;
    params.flags[0] = (pathTracing_ ? kFlagPathTracing : 0u) | (reference_ ? kFlagReference : 0u)
        | (caustics_ && photonCount_ > 0 ? kFlagCaustics : 0u) | (settings_.ptRestir ? kFlagRestir : 0u)
        | (frameReset_ ? kFlagReset : 0u) | (sunOn ? kFlagSun : 0u) | (debug_ ? kFlagDebug : 0u);
    // Bounces and samples: the caps, then the per-frame ray budget (fewer samples first, then bounces).
    int bounces = std::clamp(settings_.ptBounces, 1, kMaxBounces);
    int samples = std::clamp(settings_.ptSamples, 1, kMaxSamples);
    // The canary (VulkanBackend, render/GpuSafety.h): a scene's first frames run one sample, fewer bounces and
    // fewer photons, and the full work only once those frames proved fast enough.
    if (workloadScale_ < 1.0f) {
        samples = 1;
        bounces = workloadScale_ < 0.25f ? 1 : std::min(bounces, 2);
        if (photonCount_ > (1u << kMinPhotonsLog2)) {
            const auto reduced = static_cast<std::uint32_t>(static_cast<float>(photonCount_) * workloadScale_);
            photonCount_ = std::max(reduced, 1u << kMinPhotonsLog2);
        }
    }
    const std::uint64_t pixels = static_cast<std::uint64_t>(extent_.width) * extent_.height;
    const auto rays = [&] {
        const std::uint64_t paths = pathTracing_ ? static_cast<std::uint64_t>(samples + 1) * 2u
                * static_cast<std::uint64_t>(bounces + 3) : 0u;
        return pixels * (kFixedRaysPerPixel + paths) + static_cast<std::uint64_t>(photonCount_) * kRaysPerPhoton;
    };
    while (samples > 1 && rays() > kMaxFrameRays) {
        --samples;
    }
    while (bounces > 1 && rays() > kMaxFrameRays) {
        --bounces;
    }
    if (rays() > kMaxFrameRays) {
        if (!budgetLogged_) {
            budgetLogged_ = true;
            logWarn(concat("remaster path tracer: off at ", extent_.width, "x", extent_.height, " (", rays(),
                           " rays a frame even at 1 bounce / 1 path; the budget is ", kMaxFrameRays,
                           "): lower the render scale or use an FSR quality mode"));
        }
        return false;
    }
    if (pathTracing_ && workloadScale_ >= 1.0f && (bounces != settings_.ptBounces || samples != settings_.ptSamples)
        && !budgetLogged_) {
        budgetLogged_ = true;
        logInfo(concat("remaster path tracer: ", extent_.width, "x", extent_.height, " runs bounces=", bounces, " spp=",
                       samples, " (asked ", settings_.ptBounces, " / ", settings_.ptSamples, "; caps ", kMaxBounces, " / ",
                       kMaxSamples, " and ", kMaxFrameRays, " rays per frame)"));
    }
    params.flags[1] = static_cast<std::uint32_t>(bounces);
    params.flags[2] = static_cast<std::uint32_t>(samples);
    params.flags[3] = static_cast<std::uint32_t>(owner_->frameNumber());
    params.tuning[0] = std::clamp(settings_.ptExposure, 0.05f, 8.0f);
    params.tuning[1] = std::clamp(settings_.causticStrength, 0.0f, 4.0f);
    params.tuning[2] = reference_ ? kReferenceHistory : kMaxHistory;
    params.tuning[3] = static_cast<float>(photonCount_);
    params.caustic[0] = targetArea_;
    params.caustic[1] = kCausticFixedPoint;
    params.caustic[2] = static_cast<float>(referenceFrames_);
    if (pathTracing_) {
        // Retail's creature shadow (the stencil shadow the path tracer replaces): the shadow slot's light
        // (pickShadowLight, 00451a50), cast only while the focus is 1.75 below it, darkening by intensity x 0.5 at
        // the fan's centre (under the light, at the focus height) down to 0 at its ring (Scene.cpp
        // buildShadowFrame). Lightmapped surfaces hold no light the creatures could block, so pt_primary applies
        // this darkening where a dynamic mesh lies between them and that light.
        float intensity = 0.0f;
        const std::size_t index = kotor::pickShadowLight(scene, shadowFocus_, intensity);
        if (index < scene.lights.size() && intensity > 0.0f
            && shadowFocus_.z + 1.75f < scene.lights[index].position.z) {
            const kotor::Scene::WorldLight& light = scene.lights[index];
            const float lightReach = light.shadowRadius > 0.0f ? light.shadowRadius : light.radius;
            // 00450730: a fan of radius 50 around the focus, or, for a reach up to 50, the circle the reach cuts
            // at the focus height under the light.
            kotor::Vec3 centre = shadowFocus_;
            float radius = 50.0f;
            if (!(lightReach > 50.0f)) {
                const float height = std::fabs(light.position.z - shadowFocus_.z);
                radius = std::sqrt(std::max(lightReach * lightReach - height * height, 0.0f));
                centre = {light.position.x, light.position.y, shadowFocus_.z};
            }
            params.shadowLight[0] = light.position.x;
            params.shadowLight[1] = light.position.y;
            params.shadowLight[2] = light.position.z + light.verticalDisplacement;
            params.shadowLight[3] = std::floor(intensity * 0.5f * 255.0f) / 255.0f;
            params.shadowDisk[0] = centre.x;
            params.shadowDisk[1] = centre.y;
            params.shadowDisk[2] = centre.z;
            params.shadowDisk[3] = radius;
        }
    }
    std::memcpy(data.params.mapped, &params, sizeof(params));
    return true;
}

void VulkanPathTracer::writeSet(VkDescriptorSet set, const RemasterSceneTargets& targets, VkImageView denoised)
{
    const Slot& data = slots_[slot_];
    const std::uint32_t p = parity();
    const VkSampler sampler = owner_->pointSampler();
    std::array<VkDescriptorBufferInfo, 31> buffers{};
    std::array<VkDescriptorImageInfo, 31> images{};
    std::array<VkWriteDescriptorSet, 31> writes{};
    std::uint32_t writeCount = 0;
    const auto buffer = [&](std::uint32_t binding, VkDescriptorType type, const Buffer& b) {
        buffers[binding] = {b.buffer, 0, VK_WHOLE_SIZE};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = binding;
        write.descriptorCount = 1;
        write.descriptorType = type;
        write.pBufferInfo = &buffers[binding];
        writes[writeCount++] = write;
    };
    const auto image = [&](std::uint32_t binding, VkDescriptorType type, VkImageView view, VkImageLayout layout) {
        images[binding] = {type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER ? sampler : VK_NULL_HANDLE, view, layout};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = binding;
        write.descriptorCount = 1;
        write.descriptorType = type;
        write.pImageInfo = &images[binding];
        writes[writeCount++] = write;
    };
    const VkDescriptorType ssbo = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const VkDescriptorType storage = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
    const VkImageLayout general = VK_IMAGE_LAYOUT_GENERAL;
    buffer(0, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, data.params);
    buffer(1, ssbo, data.materials);
    buffer(2, ssbo, data.lightCdf);
    buffer(3, ssbo, data.lightCdf);
    buffer(4, ssbo, data.lightCdf);
    buffer(5, ssbo, diReservoirs_);
    buffer(6, ssbo, giReservoirs_);
    image(7, sampled, targets.depthView, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL);
    image(8, sampled, targets.motionView, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    image(9, storage, position_[p].view, general);
    image(10, storage, normal_[p].view, general);
    image(11, sampled, position_[p ^ 1u].view, general);
    image(12, sampled, normal_[p ^ 1u].view, general);
    image(13, storage, albedo_.view, general);
    image(14, storage, emission_.view, general);
    image(15, storage, directLight_.view, general);
    image(16, storage, indirectLight_.view, general);
    image(17, storage, specular_.view, general);
    image(18, storage, accumDiffuse_[p].view, general);
    image(19, sampled, accumDiffuse_[p ^ 1u].view, general);
    image(20, storage, accumSpecular_[p].view, general);
    image(21, sampled, accumSpecular_[p ^ 1u].view, general);
    image(22, sampled, denoised, general);
    image(23, storage, colour_.view, general);
    buffer(24, ssbo, causticAccum_);
    image(25, storage, causticImage_[p].view, general);
    image(26, sampled, causticImage_[p ^ 1u].view, general);
    image(27, sampled, colourCopy_.view, general);
    buffer(28, ssbo, data.targets);
    buffer(29, ssbo, data.targetBatches);
    buffer(30, ssbo, data.causticLights);
    vkUpdateDescriptorSets(device_, writeCount, writes.data(), 0, nullptr);
}

void VulkanPathTracer::dispatch(VkCommandBuffer commandBuffer, VkPipeline pipeline, VkDescriptorSet set,
                                std::uint32_t groupsX, std::uint32_t groupsY)
{
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    const VkDescriptorSet sets[2] = {owner_->rtSet(), set};
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, layout_, 0, 2, sets, 0, nullptr);
    const std::uint32_t push[4] = {0u, parity(), 0u, 0u};
    vkCmdPushConstants(commandBuffer, layout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), push);
    vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
    owner_->computeBarrier(commandBuffer);
}

void VulkanPathTracer::trace(VkCommandBuffer commandBuffer, const RemasterSceneTargets& targets)
{
    if (!ready() || targets.extent.width != extent_.width || targets.extent.height != extent_.height
        || targets.depthView == VK_NULL_HANDLE || targets.motionView == VK_NULL_HANDLE) {
        return;
    }
    Slot& data = slots_[slot_];
    stamp(commandBuffer, kPtBegin);

    // The scene targets: depth and motion to read-only layouts; with caustics alone the colour is copied
    // (the additive output reads it).
    const bool hybrid = !pathTracing_;
    std::array<VkImageMemoryBarrier, 3> barriers{};
    for (VkImageMemoryBarrier& barrier : barriers) {
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    }
    barriers[0].image = targets.depth;
    barriers[0].subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    barriers[0].oldLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barriers[0].newLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
    barriers[0].srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barriers[0].dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barriers[1].image = targets.motion;
    barriers[1].subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    barriers[1].oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[1].newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    barriers[1].srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    barriers[1].dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barriers[2].image = targets.colour;
    barriers[2].subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    barriers[2].oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[2].newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barriers[2].srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    barriers[2].dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer,
                         VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
                             | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 0,
                         nullptr, hybrid ? 3u : 2u, barriers.data());
    if (hybrid) {
        VkImageCopy region{};
        region.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        region.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        region.extent = {extent_.width, extent_.height, 1};
        vkCmdCopyImage(commandBuffer, targets.colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, colourCopy_.image,
                       VK_IMAGE_LAYOUT_GENERAL, 1, &region);
    }
    if (caustics_ && photonCount_ > 0) {
        vkCmdFillBuffer(commandBuffer, causticAccum_.buffer, 0, VK_WHOLE_SIZE, 0u);
    }
    {
        VkMemoryBarrier transfer{};
        transfer.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        transfer.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        transfer.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1,
                             &transfer, 0, nullptr, 0, nullptr);
    }

    const std::uint32_t p = parity();
    writeSet(data.set, targets, accumDiffuse_[p].view);
    const std::uint32_t groupsX = (extent_.width + 7u) / 8u;
    const std::uint32_t groupsY = (extent_.height + 7u) / 8u;
    dispatch(commandBuffer, primary_, data.set, groupsX, groupsY);
    stamp(commandBuffer, kPtPrimary);
    VkImageView denoised = accumDiffuse_[p].view;
    if (pathTracing_) {
        dispatch(commandBuffer, di_, data.set, groupsX, groupsY);
        stamp(commandBuffer, kPtDi);
        dispatch(commandBuffer, indirect_, data.set, groupsX, groupsY);
        stamp(commandBuffer, kPtIndirect);
        dispatch(commandBuffer, gi_, data.set, groupsX, groupsY);
        stamp(commandBuffer, kPtGi);
        dispatch(commandBuffer, accumulate_, data.set, groupsX, groupsY);
        if (denoiser_) {
            denoised = denoiser_->denoise(*owner_, commandBuffer, owner_->slot(), RemasterSignal::PathTraced,
                                          accumDiffuse_[p].view);
        }
        stamp(commandBuffer, kPtDenoise);
    } else {
        stamp(commandBuffer, kPtDi);
        stamp(commandBuffer, kPtIndirect);
        stamp(commandBuffer, kPtGi);
        stamp(commandBuffer, kPtDenoise);
    }
    // The passes after the denoiser read its output through their own set (a bound set is not rewritten).
    writeSet(data.outputSet, targets, denoised);
    if (caustics_ && photonCount_ > 0) {
        dispatch(commandBuffer, photons_, data.outputSet, (photonCount_ + 63u) / 64u, 1u);
        dispatch(commandBuffer, caustic_, data.outputSet, groupsX, groupsY);
    }
    stamp(commandBuffer, kPtCaustics);
    dispatch(commandBuffer, output_, data.outputSet, groupsX, groupsY);
    stamp(commandBuffer, kPtOutput);

    // Back to the attachment layouts; the composite samples the output.
    barriers[0].oldLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
    barriers[0].newLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barriers[0].srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barriers[0].dstAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barriers[1].oldLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    barriers[1].newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[1].srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barriers[1].dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    barriers[2].oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barriers[2].newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[2].srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    barriers[2].dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT
                             | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                         0, 0, nullptr, 0, nullptr, hybrid ? 3u : 2u, barriers.data());

    VkDescriptorImageInfo colourInfo{owner_->pointSampler(), colour_.view, VK_IMAGE_LAYOUT_GENERAL};
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = data.compositeSet;
    write.dstBinding = 0;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &colourInfo;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    traced_ = true;
}

void VulkanPathTracer::composite(VkCommandBuffer commandBuffer, VkExtent2D extent)
{
    if (!traced_ || extent.width != extent_.width || extent.height != extent_.height) {
        return;
    }
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, compositePipeline_);
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, compositeLayout_, 0, 1,
                            &slots_[slot_].compositeSet, 0, nullptr);
    vkCmdDraw(commandBuffer, 3, 1, 0, 0);
    traced_ = false;
}

} // namespace ke
