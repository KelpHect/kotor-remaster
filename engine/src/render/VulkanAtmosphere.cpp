// Remaster atmosphere: the scene light file's look and the volumetric haze (see VulkanAtmosphere.h).

#include "render/VulkanAtmosphere.h"
#include "render/GpuProfiler.h"
#include "kotor/ParticleVfx.h"
#include "render/ShaderInterface.h"
#include "render/VulkanAtmosShaders.h"
#include "render/VulkanPostFxShaders.h"
#include "render/VulkanScene.h"

#include "core/Log.h"
#include "kotor/SceneLight.h"
#include "kotor/AtmosSky.h"
#include "kotor/Relight.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstring>
#include <optional>
#include <string_view>

namespace ke {

namespace {

// Mirrors atmos_common.glsl AtmosFrame (std140: every member a vec4 or a mat4).
struct AtmosFrame {
    float invViewProj[16];
    float previousViewProj[16];
    float sunViewProj[16];
    float eye[4];
    float previousEye[4];
    float sunDirection[4];
    float sunRadiance[4];
    float ambientRadiance[4];
    float medium[4];
    float params[4];
    float extent[4];
    float shadow[4];
    float grade0[4];
    float grade1[4];
    float grade2[4];
    float grade3[4];
    float range[4];
    float skySun[4];
    float skyMoon[4];
    float skyMoonLight[4];
    float skySunDisc[4];
    float skyParams[4];
    float skyClouds[4];
    float skyDaylight[4];
    // Lane worlds (atmos_common.glsl).
    float worldTime[4];
    float sun2Direction[4];
    float sunDisc[4][4];
    float sunDiscColour[4][4];
    float keyLight[4];
    float skyAmbient[4];
    float dust0[4];
    float dust1[4];
    float dustColour[4];
    float shaft[4];
    float horizon0[4];
    float horizon1[4];
    float horizon2[4];
    float far0[4];
    float far1[4];
    float far2[4];
    float cloud0[4];
    float cloud1[4];
    float cloud2[4];
    float cloud3[4];
    float skyZenith[4];
    float moonDisc[4][4];
    float moonColour[4][4];
    float moonParams[4][4];
    float lightPosition[16][4];
    float lightColour[16][4];
    float lightSpot[16][4];
    float lightCone[16][4];
    float vfx[4];          // lane vfx: x particle volumes
    float volume[16][4];   // centre, radius (m)
    float volumeInfo[16][4]; // albedo, extinction per metre at the centre
    float hybrid0[4];        // lane worlds hybrid sky: toward the painted sun, cos of its mask radius (0 = none)
    float hybrid1[4];        // highlight lift, sin of the horizon blend, unused, 1 = hybrid
    // Lane headlights: the lamps' visible sources (atmos_composite.frag lampSources).
    float sourceViewProj[16];        // this frame's jittered world -> clip
    float sourcePosition[16][4];     // the lens centre, half width (m)
    float sourceAxis[16][4];         // the facing direction (0 = a disc facing the eye), half height (m)
    float sourceColour[16][4];       // lens radiance (linear, x level, before exposure), glare strength
    float sourceShape[16][4];        // cos facing outer, cos inner, side level, glare size (radians)
    float sourceStreak[16][4];       // strength, length (share of the screen width), unused
    float sourceInfo[4];             // count
    float dust2[4];          // ground dust gusts: strength, the fronts' travel (m), the wind's direction (xy)
    float cloud4[4];         // lane clouds: cirrus coverage, cirrus height (m), unused, the sun's scale on the sky
    float cloud5[4];         // erosion strength, sky light strength, unused
    float cloudMoon[4][4];   // the light of sky.moons[i] on the clouds (rgb)
};
static_assert(sizeof(AtmosFrame) == shader_interface::kAtmosMarchCompSet0Binding7BlockBytes);
static_assert(sizeof(AtmosFrame) == shader_interface::kAtmosCompositeFragSet0Binding7BlockBytes);
constexpr std::size_t kMaxLights = 16;
constexpr std::size_t kMaxSources = 16;
constexpr float kDegreesToRadians = 3.14159265358979323846f / 180.0f;

struct ShadowPush {
    float sunViewProj[16];
    float modelRows[12];
    float alpha[4];
};
static_assert(sizeof(ShadowPush) == shader_interface::kAtmosShadowVertPushConstantBytes);

// atmos_worlds.glsl AtmosMeasure: 16 uint sums, then 4 vec4 means.
constexpr VkDeviceSize kMeasureBytes = 16u * 4u + 4u * 16u;
constexpr float kDiscRadiance = 40.0f;     // a sun disc's radiance on the scene target, x the file's intensity
constexpr float kMoonNightRadiance = 0.25f; // lane worlds: a full moon's lit side at night (scene target), x "night"
constexpr float kCloudHistoryBlend = 0.15f; // weight of this frame's clouds once history is valid (history clamped)

constexpr std::uint32_t kSteps = 32;           // raymarch steps per half-resolution pixel
constexpr float kHistoryBlend = 0.08f;         // weight of this frame once history is valid
constexpr float kShadowDepthHalfRange = 250.0f; // metres on either side of the eye along the sun

struct Mat4 {
    float m[16]{};
};

Mat4 inverse(const float* m)
{
    float inv[16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    const float det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    Mat4 out;
    if (std::fabs(det) < 1e-30f) {
        return out;
    }
    for (int i = 0; i < 16; ++i) {
        out.m[i] = inv[i] / det;
    }
    return out;
}

// The colours of a scene light file and the ARE are display-referred like the scene target.
float toLinear(float c)
{
    return std::pow(std::max(c, 0.0f), 2.2f);
}
kotor::Vec3 toLinear(kotor::Vec3 c)
{
    return {toLinear(c.x), toLinear(c.y), toLinear(c.z)};
}

void set4(float* out, kotor::Vec3 v, float w)
{
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    out[3] = w;
}

void imageBarrier(VkCommandBuffer cmd, VkImage image, VkImageAspectFlags aspect, VkImageLayout from, VkImageLayout to,
                  VkPipelineStageFlags srcStage, VkAccessFlags srcAccess, VkPipelineStageFlags dstStage,
                  VkAccessFlags dstAccess)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = from;
    barrier.newLayout = to;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {aspect, 0, 1, 0, 1};
    barrier.srcAccessMask = srcAccess;
    barrier.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

void memoryBarrier(VkCommandBuffer cmd, VkPipelineStageFlags srcStage, VkAccessFlags srcAccess,
                   VkPipelineStageFlags dstStage, VkAccessFlags dstAccess)
{
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = srcAccess;
    barrier.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 1, &barrier, 0, nullptr, 0, nullptr);
}

constexpr VkPipelineStageFlags kCompute = VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
constexpr VkPipelineStageFlags kFragment = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
constexpr VkPipelineStageFlags kColourOut = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
constexpr VkAccessFlags kRead = VK_ACCESS_SHADER_READ_BIT;
constexpr VkAccessFlags kWrite = VK_ACCESS_SHADER_WRITE_BIT;

int debugViewFromEnvironment()
{
    const char* value = SDL_getenv("KOTOR_ATMOS_DEBUG");
    if (value == nullptr) {
        return 0;
    }
    const std::string_view view(value);
    return view == "scatter" ? 1 : view == "transmittance" ? 2 : view == "shadow" ? 3 : 0;
}

bool skyName(const std::string& name)
{
    return name.size() > 4u
        && std::equal(name.end() - 4, name.end(), "_sky", [](char a, char b) {
               return std::tolower(static_cast<unsigned char>(a)) == b;
           });
}


} // namespace

// This frame's values: the scene light file over the flag's defaults.
struct VulkanAtmosphere::Settings {
    bool volumetrics = false;
    kotor::SceneLight::Volumetrics haze;
    float exposure = 0.0f;
    kotor::SceneLight::Grade grade;
    const std::vector<kotor::SceneLight::Light>* lights = nullptr;
    bool relight = false;
    const kotor::SkyParams* sky = nullptr; // the file's procedural sky, when it asks for one
    const kotor::SkyParams* skyFile = nullptr;   // the file's sky block (suns, clouds) even with the procedural sky off
    const kotor::HorizonParams* horizon = nullptr; // lane worlds: the file's horizon block, when it is on

    Settings(const kotor::Scene* scene, bool flag, bool relightAllowed)
    {
        const kotor::SceneLight* file = scene != nullptr ? scene->sceneLight.get() : nullptr;
        volumetrics = flag;
        if (file != nullptr) {
            haze = file->volumetrics;
            if (haze.enabled) {
                volumetrics = *haze.enabled;
            }
            exposure = file->exposure;
            grade = file->grade;
            if (scene->relight != nullptr && scene->relight->timeOfDay && scene->relight->timeOfDay->night) {
                // Lane worlds: the time of day's night look, blended in as the night falls (cool, desaturated, darker).
                const kotor::TimeOfDaySettings::Night& n = *scene->relight->timeOfDay->night;
                const float t = std::clamp(scene->relight->sky.night, 0.0f, 1.0f);
                exposure += n.exposure * t;
                grade.saturation *= 1.0f + (n.saturation - 1.0f) * t;
                grade.temperature += n.temperature * t;
                grade.contrast *= 1.0f + (n.contrast - 1.0f) * t;
            }
            lights = &file->lights;
            relight = relightAllowed
                && std::any_of(file->lights.begin(), file->lights.end(), [](const auto& l) { return l.relight; });
            if (file->sky.enabled) {
                sky = &file->sky;
            }
            skyFile = &file->sky;
            if (file->horizon.enabled) {
                horizon = &file->horizon;
            }
        }
    }
    bool suns() const { return skyFile != nullptr && !skyFile->suns.empty(); }
    bool clouds() const { return skyFile != nullptr && skyFile->clouds.enabled && skyFile->clouds.coverage > 0.0f; }
    bool farTerrain() const { return horizon != nullptr && horizon->farTerrain.enabled; }
    bool measured() const { return horizon != nullptr || (volumetrics && haze.shaftLimit > 0.0f); }
    bool worlds() const { return suns() || clouds() || horizon != nullptr; }
    bool composite() const
    {
        return volumetrics || relight || exposure != 0.0f || !grade.neutral() || sky != nullptr || worlds();
    }
};

std::uint32_t VulkanAtmosphere::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) != 0 && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
            return i;
        }
    }
    return 0;
}

bool VulkanAtmosphere::createImage(Image& image, VkFormat format, VkExtent2D extent, VkImageUsageFlags usage,
                                   VkImageAspectFlags aspect, std::string& error)
{
    destroyImage(image);
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.extent = {extent.width, extent.height, 1};
    info.mipLevels = 1;
    info.arrayLayers = 1;
    info.format = format;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    info.usage = usage;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &info, nullptr, &image.image) != VK_SUCCESS) {
        error = "vkCreateImage(atmosphere) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, image.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (vkAllocateMemory(device_, &allocate, nullptr, &image.memory) != VK_SUCCESS) {
        error = "vkAllocateMemory(atmosphere) failed";
        return false;
    }
    vkBindImageMemory(device_, image.image, image.memory, 0);
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = image.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_2D;
    view.format = format;
    view.subresourceRange = {aspect, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &view, nullptr, &image.view) != VK_SUCCESS) {
        error = "vkCreateImageView(atmosphere) failed";
        return false;
    }
    return true;
}

bool VulkanAtmosphere::createVolume(Image& image, VkFormat format, std::uint32_t size, std::string& error)
{
    destroyImage(image);
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_3D;
    info.extent = {size, size, size};
    info.mipLevels = 1;
    info.arrayLayers = 1;
    info.format = format;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    info.usage = VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &info, nullptr, &image.image) != VK_SUCCESS) {
        error = "vkCreateImage(atmosphere cloud noise) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, image.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (vkAllocateMemory(device_, &allocate, nullptr, &image.memory) != VK_SUCCESS) {
        error = "vkAllocateMemory(atmosphere cloud noise) failed";
        return false;
    }
    vkBindImageMemory(device_, image.image, image.memory, 0);
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = image.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_3D;
    view.format = format;
    view.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &view, nullptr, &image.view) != VK_SUCCESS) {
        error = "vkCreateImageView(atmosphere cloud noise) failed";
        return false;
    }
    cloudNoiseReady_ = false;
    return true;
}

void VulkanAtmosphere::destroyImage(Image& image)
{
    if (image.view != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, image.view, nullptr);
    }
    if (image.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, image.image, nullptr);
    }
    if (image.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, image.memory, nullptr);
    }
    image = Image{};
}

bool VulkanAtmosphere::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat,
                                  VkDescriptorSetLayout textureSetLayout, bool volumetrics,
                                  std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    colourFormat_ = colourFormat;
    volumetricsFlag_ = volumetrics;
    slots_ = std::max(frameSlots, 1u);
    debugView_ = debugViewFromEnvironment();

    const VkFormatFeatureFlags storage = VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT;
    for (const VkFormat format : {kHazeFormat, kDistanceFormat}) {
        VkFormatProperties support{};
        vkGetPhysicalDeviceFormatProperties(physicalDevice_, format, &support);
        if ((support.optimalTilingFeatures & storage) != storage) {
            error = "the haze formats cannot be storage images";
            return false;
        }
    }
    VkFormatProperties depthSupport{};
    vkGetPhysicalDeviceFormatProperties(physicalDevice_, kShadowFormat, &depthSupport);
    const VkFormatFeatureFlags depthNeeded = VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT
        | VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT;
    if ((depthSupport.optimalTilingFeatures & depthNeeded) != depthNeeded) {
        error = "D32_SFLOAT cannot be a sampled depth attachment";
        return false;
    }
    const bool linearCompare =
        (depthSupport.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT) != 0;

    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(atmosphere) failed";
        return false;
    }
    {
        VkSamplerCreateInfo linearInfo = samplerInfo;
        linearInfo.magFilter = VK_FILTER_LINEAR;
        linearInfo.minFilter = VK_FILTER_LINEAR;
        linearInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        if (vkCreateSampler(device_, &linearInfo, nullptr, &linear_) != VK_SUCCESS) {
            error = "vkCreateSampler(atmosphere sky) failed";
            return false;
        }
        linearInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        if (vkCreateSampler(device_, &linearInfo, nullptr, &linearClamp_) != VK_SUCCESS) {
            error = "vkCreateSampler(atmosphere clouds) failed";
            return false;
        }
        // Lane clouds: the noise volumes wrap on every axis.
        linearInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        linearInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        linearInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        if (vkCreateSampler(device_, &linearInfo, nullptr, &linearRepeat_) != VK_SUCCESS) {
            error = "vkCreateSampler(atmosphere cloud noise) failed";
            return false;
        }
    }
    // Hardware 2x2 PCF where the device filters depth compares.
    samplerInfo.magFilter = linearCompare ? VK_FILTER_LINEAR : VK_FILTER_NEAREST;
    samplerInfo.minFilter = samplerInfo.magFilter;
    samplerInfo.compareEnable = VK_TRUE;
    samplerInfo.compareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &shadowSampler_) != VK_SUCCESS) {
        error = "vkCreateSampler(atmosphere shadow) failed";
        return false;
    }

    // One set for every pass: 0 depth, 1 sun shadow, 2 march, 3 history in, 4 history out (the haze the
    // composite reads), 5 distance, 6 scene copy, 7 frame block, 8 previous distance, 9 the sky-view table (written),
    // 10 the sky-view table (sampled). Lane worlds: 11 the measurements, 12 the far terrain, 13 the clouds
    // (written), 14 last frame's clouds, 15 this frame's clouds (sampled), 16 the cloud shadow map (written),
    // 17 the cloud shadow map (sampled), 18 the scene's own depth (the sky rooms drawn). Lane clouds: 19 the base
    // noise volume, 20 the detail noise volume (sampled), 21 and 22 the same (written, once).
    constexpr std::uint32_t kBindings = 23;
    const VkDescriptorType types[kBindings] = {
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,          VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,          VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,          VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,          VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,          VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE};
    VkDescriptorSetLayoutBinding bindings[kBindings]{};
    for (std::uint32_t i = 0; i < kBindings; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = types[i];
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_COMPUTE_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = kBindings;
    layoutInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(atmosphere) failed";
        return false;
    }
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pSetLayouts = &setLayout_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &computeLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(atmosphere) failed";
        return false;
    }
    VkPushConstantRange push{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(ShadowPush)};
    pipelineLayoutInfo.pSetLayouts = &textureSetLayout;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &shadowLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(atmosphere shadow) failed";
        return false;
    }
    if (!createPipelines(textureSetLayout, error)) {
        return false;
    }

    frameBuffers_.assign(slots_, VK_NULL_HANDLE);
    frameMemory_.assign(slots_, VK_NULL_HANDLE);
    frameMapped_.assign(slots_, nullptr);
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = sizeof(AtmosFrame);
        bufferInfo.usage = VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT;
        bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &frameBuffers_[slot]) != VK_SUCCESS) {
            error = "vkCreateBuffer(atmosphere frame) failed";
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, frameBuffers_[slot], &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                                                                                   | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        if (vkAllocateMemory(device_, &allocate, nullptr, &frameMemory_[slot]) != VK_SUCCESS
            || vkBindBufferMemory(device_, frameBuffers_[slot], frameMemory_[slot], 0) != VK_SUCCESS
            || vkMapMemory(device_, frameMemory_[slot], 0, VK_WHOLE_SIZE, 0, &frameMapped_[slot]) != VK_SUCCESS) {
            error = "atmosphere frame block memory failed";
            return false;
        }
    }

    {
        // Lane worlds: the measurements (device local; written and read only by the GPU).
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = kMeasureBytes;
        bufferInfo.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT;
        bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &measureBuffer_) != VK_SUCCESS) {
            error = "vkCreateBuffer(atmosphere measure) failed";
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, measureBuffer_, &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        if (vkAllocateMemory(device_, &allocate, nullptr, &measureMemory_) != VK_SUCCESS
            || vkBindBufferMemory(device_, measureBuffer_, measureMemory_, 0) != VK_SUCCESS) {
            error = "atmosphere measure memory failed";
            return false;
        }
    }

    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    timestampPeriod_ = properties.limits.timestampPeriod;
    if (properties.limits.timestampComputeAndGraphics == VK_TRUE) {
        VkQueryPoolCreateInfo queryInfo{};
        queryInfo.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        queryInfo.queryType = VK_QUERY_TYPE_TIMESTAMP;
        queryInfo.queryCount = 4u * slots_;
        if (vkCreateQueryPool(device_, &queryInfo, nullptr, &queries_) != VK_SUCCESS) {
            queries_ = VK_NULL_HANDLE;
        }
        queryWritten_.assign(slots_, false);
    }
    logInfo(concat("Remaster atmosphere: ready, volumetrics flag ", volumetricsFlag_ ? "on" : "off",
                   linearCompare ? "" : " (no filtered depth compare: 1-tap sun shadows)",
                   debugView_ != 0 ? concat(", debug view ", debugView_) : std::string()));
    return true;
}

bool VulkanAtmosphere::createPipelines(VkDescriptorSetLayout textureSetLayout, std::string& error)
{
    (void)textureSetLayout;
    const auto module = [&](const std::uint32_t* code, std::size_t bytes) {
        VkShaderModuleCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        info.codeSize = bytes;
        info.pCode = code;
        VkShaderModule made = VK_NULL_HANDLE;
        vkCreateShaderModule(device_, &info, nullptr, &made);
        return made;
    };
    const VkShaderModule march = module(kAtmosMarchCompSpv, sizeof(kAtmosMarchCompSpv));
    const VkShaderModule temporal = module(kAtmosTemporalCompSpv, sizeof(kAtmosTemporalCompSpv));
    const VkShaderModule composite = module(kAtmosCompositeFragSpv, sizeof(kAtmosCompositeFragSpv));
    const VkShaderModule fullscreen = module(kPostFullscreenVertSpv, sizeof(kPostFullscreenVertSpv));
    const VkShaderModule shadowVert = module(kAtmosShadowVertSpv, sizeof(kAtmosShadowVertSpv));
    const VkShaderModule shadowFrag = module(kAtmosShadowFragSpv, sizeof(kAtmosShadowFragSpv));
    const VkShaderModule skyview = module(kAtmosSkyviewCompSpv, sizeof(kAtmosSkyviewCompSpv));
    const VkShaderModule measure = module(kAtmosMeasureCompSpv, sizeof(kAtmosMeasureCompSpv));
    const VkShaderModule resolve = module(kAtmosResolveCompSpv, sizeof(kAtmosResolveCompSpv));
    const VkShaderModule far = module(kAtmosFarCompSpv, sizeof(kAtmosFarCompSpv));
    const VkShaderModule clouds = module(kAtmosCloudsCompSpv, sizeof(kAtmosCloudsCompSpv));
    const VkShaderModule cloudShadow = module(kAtmosCloudshadowCompSpv, sizeof(kAtmosCloudshadowCompSpv));
    const VkShaderModule cloudNoise = module(kAtmosCloudnoiseCompSpv, sizeof(kAtmosCloudnoiseCompSpv));
    const VkShaderModule all[13] = {march,   temporal, composite, fullscreen, shadowVert, shadowFrag, skyview,
                                    measure, resolve,  far,       clouds,     cloudShadow, cloudNoise};
    bool ok = std::all_of(std::begin(all), std::end(all), [](VkShaderModule m) { return m != VK_NULL_HANDLE; });

    if (ok) {
        VkComputePipelineCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
        info.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
        info.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
        info.stage.pName = "main";
        info.layout = computeLayout_;
        info.stage.module = march;
        ok = vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &marchPipeline_) == VK_SUCCESS;
        info.stage.module = temporal;
        ok = ok && vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &temporalPipeline_) == VK_SUCCESS;
        info.stage.module = skyview;
        ok = ok && vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &skyPipeline_) == VK_SUCCESS;
        const std::pair<VkShaderModule, VkPipeline*> worlds[6] = {{measure, &measurePipeline_},
                                                                  {resolve, &resolvePipeline_},
                                                                  {far, &farPipeline_},
                                                                  {clouds, &cloudsPipeline_},
                                                                  {cloudShadow, &cloudShadowPipeline_},
                                                                  {cloudNoise, &cloudNoisePipeline_}};
        for (const auto& [stage, pipeline] : worlds) {
            info.stage.module = stage;
            ok = ok && vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, pipeline) == VK_SUCCESS;
        }
    }

    // The shared fixed-function state of the two raster pipelines.
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].pName = "main";
    stages[1] = stages[0];
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    VkPipelineInputAssemblyStateCreateInfo assembly{};
    assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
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
    const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 2;
    dynamic.pDynamicStates = dynamicStates;

    if (ok) {
        // The composite: a full-screen triangle on the scene target, RGB only.
        stages[0].module = fullscreen;
        stages[1].module = composite;
        VkPipelineVertexInputStateCreateInfo vertexInput{};
        vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
        VkPipelineDepthStencilStateCreateInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
        VkPipelineColorBlendAttachmentState attachment{};
        attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT;
        VkPipelineColorBlendStateCreateInfo blend{};
        blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        blend.attachmentCount = 1;
        blend.pAttachments = &attachment;
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.colorAttachmentCount = 1;
        rendering.pColorAttachmentFormats = &colourFormat_;
        VkGraphicsPipelineCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
        info.pNext = &rendering;
        info.stageCount = 2;
        info.pStages = stages;
        info.pVertexInputState = &vertexInput;
        info.pInputAssemblyState = &assembly;
        info.pViewportState = &viewport;
        info.pRasterizationState = &raster;
        info.pMultisampleState = &multisample;
        info.pDepthStencilState = &depth;
        info.pColorBlendState = &blend;
        info.pDynamicState = &dynamic;
        info.layout = computeLayout_;
        ok = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &compositePipeline_) == VK_SUCCESS;
    }
    if (ok) {
        // The sun shadow map: depth only, both faces (open room shells and cards cast from either side), a slope
        // bias against acne on surfaces grazing the sun.
        stages[0].module = shadowVert;
        stages[1].module = shadowFrag;
        VkVertexInputBindingDescription binding{0, sizeof(kotor::SceneVertex), VK_VERTEX_INPUT_RATE_VERTEX};
        VkVertexInputAttributeDescription attributes[2]{};
        attributes[0] = {0, 0, VK_FORMAT_R32G32B32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, position))};
        attributes[1] = {1, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv))};
        VkPipelineVertexInputStateCreateInfo vertexInput{};
        vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
        vertexInput.vertexBindingDescriptionCount = 1;
        vertexInput.pVertexBindingDescriptions = &binding;
        vertexInput.vertexAttributeDescriptionCount = 2;
        vertexInput.pVertexAttributeDescriptions = attributes;
        VkPipelineRasterizationStateCreateInfo shadowRaster = raster;
        shadowRaster.depthBiasEnable = VK_TRUE;
        shadowRaster.depthBiasSlopeFactor = 1.5f;
        VkPipelineDepthStencilStateCreateInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
        depth.depthTestEnable = VK_TRUE;
        depth.depthWriteEnable = VK_TRUE;
        depth.depthCompareOp = VK_COMPARE_OP_LESS;
        VkPipelineColorBlendStateCreateInfo blend{};
        blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.depthAttachmentFormat = kShadowFormat;
        VkGraphicsPipelineCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
        info.pNext = &rendering;
        info.stageCount = 2;
        info.pStages = stages;
        info.pVertexInputState = &vertexInput;
        info.pInputAssemblyState = &assembly;
        info.pViewportState = &viewport;
        info.pRasterizationState = &shadowRaster;
        info.pMultisampleState = &multisample;
        info.pDepthStencilState = &depth;
        info.pColorBlendState = &blend;
        info.pDynamicState = &dynamic;
        info.layout = shadowLayout_;
        ok = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &shadowPipeline_) == VK_SUCCESS;
        if (ok) {
            shadowRaster.depthBiasEnable = VK_FALSE;
            shadowRaster.depthBiasSlopeFactor = 0.0f;
            ok = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &hazeDepthPipeline_) == VK_SUCCESS;
        }
    }
    for (VkShaderModule made : all) {
        if (made != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, made, nullptr);
        }
    }
    if (!ok) {
        error = "remaster atmosphere pipelines could not be created";
    }
    return ok;
}

// The caller has waited for the device.
bool VulkanAtmosphere::resize(VkExtent2D extent, std::string& error)
{
    if (!ready() || extent.width == 0 || extent.height == 0) {
        return true;
    }
    if (extent.width == extent_.width && extent.height == extent_.height && pool_ != VK_NULL_HANDLE) {
        return true;
    }
    extent_ = extent;
    half_ = {std::max((extent.width + 1u) / 2u, 1u), std::max((extent.height + 1u) / 2u, 1u)};
    const VkImageUsageFlags storage = VK_IMAGE_USAGE_STORAGE_BIT;
    if (!createImage(sunShadow_, kShadowFormat, {kShadowSize, kShadowSize},
                     VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_DEPTH_BIT,
                     error)
        || !createImage(hazeDepth_, kShadowFormat, extent,
                        VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_DEPTH_BIT,
                        error)
        || !createImage(march_, kHazeFormat, half_, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(history_[0], kHazeFormat, half_, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(history_[1], kHazeFormat, half_, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(distance_[0], kDistanceFormat, half_, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(distance_[1], kDistanceFormat, half_, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(sceneCopy_, colourFormat_, extent, VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                        VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(skyLut_, kHazeFormat, {kSkyLutWidth, kSkyLutHeight}, storage | VK_IMAGE_USAGE_SAMPLED_BIT,
                        VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(far_, kHazeFormat, extent, storage, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(clouds_[0], kHazeFormat, half_, storage | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(clouds_[1], kHazeFormat, half_, storage | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(cloudShadow_, kHazeFormat, {kCloudShadowSize, kCloudShadowSize}, storage | VK_IMAGE_USAGE_SAMPLED_BIT,
                        VK_IMAGE_ASPECT_COLOR_BIT, error)) {
        return false;
    }
    if (cloudNoise_[0].image == VK_NULL_HANDLE
        && (!createVolume(cloudNoise_[0], kCloudNoiseFormat, kCloudBaseSize, error)
            || !createVolume(cloudNoise_[1], kCloudNoiseFormat, kCloudDetailSize, error))) {
        return false;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    const std::uint32_t setCount = slots_ * 2u;
    const VkDescriptorPoolSize sizes[4] = {{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 10u * setCount},
                                           {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 11u * setCount},
                                           {VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, setCount},
                                           {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, setCount}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = setCount;
    poolInfo.poolSizeCount = 4;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool(atmosphere) failed";
        return false;
    }
    sets_.assign(setCount, VK_NULL_HANDLE);
    setDepthView_.assign(setCount, VK_NULL_HANDLE);
    setDrawnView_.assign(setCount, VK_NULL_HANDLE);
    for (VkDescriptorSet& set : sets_) {
        VkDescriptorSetAllocateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        info.descriptorPool = pool_;
        info.descriptorSetCount = 1;
        info.pSetLayouts = &setLayout_;
        if (vkAllocateDescriptorSets(device_, &info, &set) != VK_SUCCESS) {
            error = "vkAllocateDescriptorSets(atmosphere) failed";
            return false;
        }
    }
    writeSets();
    imagesInitialized_ = false;
    historyValid_ = false;
    cloudHistoryValid_ = false;
    queryWritten_.assign(slots_, false);
    logInfo(concat("Remaster atmosphere: targets ", extent.width, "x", extent.height, ", haze ", half_.width, "x",
                   half_.height, ", sun shadow map ", kShadowSize, "x", kShadowSize));
    return true;
}

void VulkanAtmosphere::writeSets()
{
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        for (std::uint32_t parity = 0; parity < 2; ++parity) {
            const VkDescriptorSet set = sets_[slot * 2u + parity];
            VkDescriptorImageInfo shadow{shadowSampler_, sunShadow_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
            VkDescriptorImageInfo march{VK_NULL_HANDLE, march_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo historyIn{VK_NULL_HANDLE, history_[1u - parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo historyOut{VK_NULL_HANDLE, history_[parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo distance{VK_NULL_HANDLE, distance_[parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo copy{nearest_, sceneCopy_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
            VkDescriptorBufferInfo frame{frameBuffers_[slot], 0, sizeof(AtmosFrame)};
            VkDescriptorImageInfo previous{VK_NULL_HANDLE, distance_[1u - parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo skyOut{VK_NULL_HANDLE, skyLut_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo skyIn{linear_, skyLut_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorBufferInfo measured{measureBuffer_, 0, kMeasureBytes};
            VkDescriptorImageInfo far{VK_NULL_HANDLE, far_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo cloudOut{VK_NULL_HANDLE, clouds_[parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo cloudHistory{linearClamp_, clouds_[1u - parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo cloudNow{linearClamp_, clouds_[parity].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo shadowOut{VK_NULL_HANDLE, cloudShadow_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo shadowIn{linearClamp_, cloudShadow_.view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo baseIn{linearRepeat_, cloudNoise_[0].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo detailIn{linearRepeat_, cloudNoise_[1].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo baseOut{VK_NULL_HANDLE, cloudNoise_[0].view, VK_IMAGE_LAYOUT_GENERAL};
            VkDescriptorImageInfo detailOut{VK_NULL_HANDLE, cloudNoise_[1].view, VK_IMAGE_LAYOUT_GENERAL};
            constexpr std::uint32_t kWrites = 21;
            VkWriteDescriptorSet writes[kWrites]{};
            const std::uint32_t bindings[kWrites] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 19, 20, 21, 22};
            const VkDescriptorImageInfo* images[kWrites] = {&shadow,    &march,    &historyIn,    &historyOut,   &distance,
                                                            &copy,      nullptr,   &previous,     &skyOut,       &skyIn,
                                                            nullptr,    &far,      &cloudOut,     &cloudHistory, &cloudNow,
                                                            &shadowOut, &shadowIn, &baseIn,       &detailIn,     &baseOut,
                                                            &detailOut};
            for (std::uint32_t i = 0; i < kWrites; ++i) {
                writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
                writes[i].dstSet = set;
                writes[i].dstBinding = bindings[i];
                writes[i].descriptorCount = 1;
                const std::uint32_t b = bindings[i];
                writes[i].descriptorType = b == 1 || b == 6 || b == 10 || b == 14 || b == 15 || b == 17 || b == 19 || b == 20
                    ? VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
                    : b == 7  ? VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER
                    : b == 11 ? VK_DESCRIPTOR_TYPE_STORAGE_BUFFER
                              : VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
                writes[i].pImageInfo = images[i];
                if (b == 7) {
                    writes[i].pBufferInfo = &frame;
                }
                if (b == 11) {
                    writes[i].pBufferInfo = &measured;
                }
            }
            vkUpdateDescriptorSets(device_, kWrites, writes, 0, nullptr);
        }
    }
}

void VulkanAtmosphere::findSkyRooms(const kotor::Scene& scene)
{
    if (skyRoomsFor_ == &scene && skyRoomsRevision_ == scene.meshRevision && skyRoomsModule_ == scene.module
        && skyRoomsFile_ == scene.sceneLight.get()) {
        return;
    }
    skyRoomsFor_ = &scene;
    skyRoomsFile_ = scene.sceneLight.get();
    skyRoomsRevision_ = scene.meshRevision;
    skyRoomsModule_ = scene.module;
    loggedWorlds_ = false;
    const std::size_t rooms = scene.rooms.size();
    skyRooms_.assign(rooms, 0u);
    std::vector<kotor::Vec3> lo(rooms, kotor::Vec3{1e30f, 1e30f, 1e30f});
    std::vector<kotor::Vec3> hi(rooms, kotor::Vec3{-1e30f, -1e30f, -1e30f});
    // Sky rooms come from the scene file's "sky": {"rooms": [...]}, else only *_sky names. Size is not a test
    // (danm14aa's m14aa_01g, 306 m, is the distant terrain with the Enclave), nor retail's fog-free header flag
    // (MDL byte 83, 0x4739a7): Tatooine's dunes and Korriban's valley floor are fog-free walkable terrain. The
    // fog-free rooms are logged as candidates for the file's list.
    std::vector<std::size_t> fogged(rooms, 0u), fogFree(rooms, 0u);
    for (const kotor::TextureBatch& batch : scene.batches) {
        if (batch.room < 0 || static_cast<std::size_t>(batch.room) >= rooms) {
            continue;
        }
        const std::size_t r = static_cast<std::size_t>(batch.room);
        if (batch.blend != kotor::BlendMode::Additive) {
            (batch.noFog ? fogFree : fogged)[r] += batch.indexCount;
        }
        const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                      scene.indices.size());
        for (std::size_t i = batch.firstIndex; i < end; ++i) {
            const std::uint32_t v = scene.indices[i];
            if (v >= scene.vertices.size()) {
                continue;
            }
            const kotor::Vec3 p = scene.vertices[v].position;
            lo[r] = {std::min(lo[r].x, p.x), std::min(lo[r].y, p.y), std::min(lo[r].z, p.z)};
            hi[r] = {std::max(hi[r].x, p.x), std::max(hi[r].y, p.y), std::max(hi[r].z, p.z)};
        }
    }
    std::string found;
    std::string candidates;
    const kotor::SceneLight* file = scene.sceneLight.get();
    const kotor::SkyParams* sky = file != nullptr ? &file->sky : nullptr;
    for (std::size_t r = 0; r < rooms; ++r) {
        const float extent = hi[r].x >= lo[r].x ? std::max(hi[r].x - lo[r].x, hi[r].y - lo[r].y) : 0.0f;
        const std::string& name = scene.rooms[r].room;
        const bool listed = sky != nullptr && sky->roomsSet
            && std::any_of(sky->rooms.begin(), sky->rooms.end(), [&](const std::string& want) {
                   return want.size() == name.size()
                       && std::equal(want.begin(), want.end(), name.begin(), [](char a, char b) {
                              return std::tolower(static_cast<unsigned char>(a)) == std::tolower(static_cast<unsigned char>(b));
                          });
               });
        if (sky != nullptr && sky->roomsSet ? listed : skyName(name)) {
            skyRooms_[r] = 1u;
            found += concat(found.empty() ? "" : ", ", name, " (", static_cast<int>(extent), " m)");
        } else if (fogFree[r] > 0u && fogged[r] == 0u) {
            candidates += concat(candidates.empty() ? "" : ", ", name, " (", static_cast<int>(extent), " m)");
        }
    }
    // Lane worlds: the backdrop's centre (the painted horizon's elevation is measured from it).
    kotor::Vec3 skyLo{1e30f, 1e30f, 1e30f};
    kotor::Vec3 skyHi{-1e30f, -1e30f, -1e30f};
    for (std::size_t r = 0; r < rooms; ++r) {
        if (skyRooms_[r] != 0u && hi[r].x >= lo[r].x) {
            skyLo = {std::min(skyLo.x, lo[r].x), std::min(skyLo.y, lo[r].y), std::min(skyLo.z, lo[r].z)};
            skyHi = {std::max(skyHi.x, hi[r].x), std::max(skyHi.y, hi[r].y), std::max(skyHi.z, hi[r].z)};
        }
    }
    skyCentreValid_ = skyHi.x >= skyLo.x;
    skyCentre_ = skyCentreValid_ ? kotor::Vec3{0.5f * (skyLo.x + skyHi.x), 0.5f * (skyLo.y + skyHi.y), skyLo.z}
                                 : scene.entry;
    if (skyCentreValid_) {
        logInfo(concat("Remaster atmosphere backdrop for ", scene.module, ": centre ", skyCentre_.x, ",", skyCentre_.y,
                       ", from z ", skyLo.z, " to ", skyHi.z, ", ", skyHi.x - skyLo.x, " x ", skyHi.y - skyLo.y, " m"));
    }
    enclosed_ = found.empty() && candidates.empty();
    logInfo(concat("Remaster atmosphere sky rooms for ", scene.module, ": ", found.empty() ? std::string("none") : found,
                   "; fog-free candidates (\"sky\": {\"rooms\": [...]}): ", candidates.empty() ? std::string("none") : candidates,
                   enclosed_ ? "; enclosed: the haze takes no ambient in-scatter" : ""));
}

bool VulkanAtmosphere::wanted(const kotor::Scene* scene) const
{
    return ready() && pool_ != VK_NULL_HANDLE && Settings(scene, volumetricsFlag_, true).composite();
}

bool VulkanAtmosphere::skyForRays(const kotor::Scene* scene) const
{
    return wanted(scene) && Settings(scene, volumetricsFlag_, true).sky != nullptr;
}

bool VulkanAtmosphere::replacesSky(const kotor::Scene* scene) const
{
    // Lane worlds: a horizon block that keeps the painted ground below "keep_below" needs the dome drawn.
    const Settings settings(scene, volumetricsFlag_, true);
    const bool keepsPainted = settings.horizon != nullptr && settings.horizon->keepBelow > -89.0f;
    // Lane worlds: the hybrid sky keeps the painted dome as its far layer.
    const bool hybrid = settings.skyFile != nullptr && settings.skyFile->hybrid;
    return wanted(scene) && settings.sky != nullptr && !keepsPainted && !hybrid;
}

void VulkanAtmosphere::readTimings(std::uint32_t slot)
{
    if (queries_ == VK_NULL_HANDLE || slot >= queryWritten_.size() || !queryWritten_[slot]) {
        return;
    }
    std::uint64_t stamps[4]{};
    if (vkGetQueryPoolResults(device_, queries_, slot * 4u, 4u, sizeof(stamps), stamps, sizeof(std::uint64_t),
                              VK_QUERY_RESULT_64_BIT)
        == VK_SUCCESS) {
        const double toMs = static_cast<double>(timestampPeriod_) * 1e-6;
        shadowTotal_ += static_cast<double>(stamps[1] - stamps[0]) * toMs;
        hazeTotal_ += static_cast<double>(stamps[2] - stamps[1]) * toMs;
        compositeTotal_ += static_cast<double>(stamps[3] - stamps[2]) * toMs;
        ++timed_;
        if (timed_ % 600u == 0u) {
            const double n = static_cast<double>(timed_);
            logInfo(concat("Remaster atmosphere GPU: sun shadow ", shadowTotal_ / n, " ms, haze ", hazeTotal_ / n,
                           " ms, composite ", compositeTotal_ / n, " ms (", timed_, " frames)"));
        }
    }
    queryWritten_[slot] = false;
}

void VulkanAtmosphere::renderDepth(VkCommandBuffer cmd, const VulkanScene& sceneRenderer, const float* viewProj,
                                   const Image& target, VkExtent2D extent, VkPipeline pipeline, bool cameraView,
                                   const kotor::Vec3* eye)
{
    VkRenderingAttachmentInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    depth.imageView = target.view;
    depth.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    depth.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    depth.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    depth.clearValue.depthStencil = {1.0f, 0};
    VkRenderingInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    rendering.renderArea.extent = extent;
    rendering.layerCount = 1;
    rendering.pDepthAttachment = &depth;
    vkCmdBeginRendering(cmd, &rendering);
    if (viewProj == nullptr) {
        vkCmdEndRendering(cmd);
        return;
    }
    const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent.width), static_cast<float>(extent.height), 0.0f, 1.0f};
    const VkRect2D scissor{{0, 0}, extent};
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    ShadowPush push{};
    std::memcpy(push.sunViewProj, viewProj, sizeof(push.sunViewProj));
    // Lane perf: only what lies inside the view's side planes (the sun map's depth range keeps the casters toward
    // the sun; the haze depth is the camera's own view).
    const CullFrustum frustum(sceneRenderer.viewCulling() ? viewProj : nullptr);
    // The camera's view also takes the VIS table's room culling, exactly what the scene pass draws (VulkanScene
    // recordMeshes): a room the scene pass leaves out never fogs the pixels in front of it either.
    const std::vector<std::uint8_t>* rooms = cameraView && sceneRenderer.viewCulling() ? sceneRenderer.visibleRooms() : nullptr;
    VkDescriptorSet bound = VK_NULL_HANDLE;
    // The sun shadow map leaves creatures out: a person's shadow volume in the haze is a thin column the
    // half-resolution march draws as a dark ghost over them (and their own shadow on the ground is relight's and
    // the RT shadows', not this map's). The haze depth from the eye keeps them: they take the haze of their depth.
    const bool shadowMap = pipeline == shadowPipeline_;
    for (const RemasterInstance& instance : sceneRenderer.collectShadowCasters()) {
        if (shadowMap && instance.creature) {
            continue;
        }
        if (instance.batches == nullptr || instance.vertexBuffer == VK_NULL_HANDLE || instance.indexBuffer == VK_NULL_HANDLE) {
            continue;
        }
        if (instance.batchBoxes == nullptr && !frustum.visible(instance.meshBox, instance.model.data())) {
            continue;
        }
        for (int row = 0; row < 3; ++row) {
            for (int column = 0; column < 4; ++column) {
                push.modelRows[row * 4 + column] = instance.model[static_cast<std::size_t>(column * 4 + row)];
            }
        }
        const VkDeviceSize offset = 0;
        vkCmdBindVertexBuffers(cmd, 0, 1, &instance.vertexBuffer, &offset);
        vkCmdBindIndexBuffer(cmd, instance.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
        for (const kotor::TextureBatch& batch : *instance.batches) {
            // Matter only: no glows, effects, flares, water, retail grass cards, or the sky dome. The lane nature
            // grass blades are solid cutouts the scene pass draws into its depth: the haze depth from the eye draws
            // the same prefix (at rest, without the wind), or a blade against the sky reads as sky in the composite
            // and takes the bare sky's colour (the dark ridge-grass silhouettes at night).
            const bool bladeCard = batch.natureGrass && cameraView && eye != nullptr;
            if (batch.indexCount < 3u || batch.blend == kotor::BlendMode::Additive || batch.shell != 0u || batch.unlit
                || !batch.depthTest || !batch.writeDepth || batch.envOnlyAlpha >= 0.0f || (batch.maxDistance > 0.0f && !bladeCard)
                // A sky room's flying creature (batch.referenceModel: danm14aa's brith) takes the haze of its own
                // depth, not the sky's; it casts no sun shadow (retail draws none from it).
                || (skyRoom(batch.room) && (shadowMap || !batch.referenceModel))
                || (instance.indexCount != 0u && batch.firstIndex + batch.indexCount > instance.indexCount)) {
                continue;
            }
            std::uint32_t indexCount = batch.indexCount;
            if (bladeCard) {
                if (kotor::length(batch.center - *eye) > batch.maxDistance) {
                    continue;
                }
                indexCount = sceneRenderer.natureGrassIndices(batch, *eye, viewProj);
                if (indexCount == 0u) {
                    continue;
                }
            }
            if (rooms != nullptr && batch.room >= 0
                && static_cast<std::size_t>(batch.room) < rooms->size() && (*rooms)[static_cast<std::size_t>(batch.room)] == 0u) {
                continue;
            }
            if (instance.batchBoxes != nullptr) {
                const std::size_t b = static_cast<std::size_t>(&batch - instance.batches->data());
                if (b < instance.batchBoxes->size() && !frustum.visible((*instance.batchBoxes)[b], instance.model.data())) {
                    continue;
                }
            }
            const VkDescriptorSet texture = sceneRenderer.textureDescriptor(batch.texture);
            if (texture == VK_NULL_HANDLE) {
                continue;
            }
            // The rays' alpha test (kotor::matterAlphaRef): cutouts at their reference, blended surfaces from half alpha
            // up (their own reference of 0 let a leaf card's or a pane's faint texels block the light and the haze).
            push.alpha[0] = kotor::matterAlphaRef(batch);
            vkCmdPushConstants(cmd, shadowLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                               sizeof(push), &push);
            if (texture != bound) {
                vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, shadowLayout_, 0, 1, &texture, 0, nullptr);
                bound = texture;
            }
            vkCmdDrawIndexed(cmd, indexCount, 1, batch.firstIndex, 0, 0);
        }
    }
    vkCmdEndRendering(cmd);
}

bool VulkanAtmosphere::record(VkCommandBuffer cmd, std::uint32_t slot, const Frame& frame,
                              const VulkanScene& sceneRenderer)
{
    if (!ready() || pool_ == VK_NULL_HANDLE || frame.scene == nullptr || frame.motion == nullptr
        || slot >= slots_ || frame.depthView == VK_NULL_HANDLE || frame.extent.width != extent_.width
        || frame.extent.height != extent_.height) {
        return false;
    }
    const Settings settings(frame.scene, volumetricsFlag_, frame.relightAllowed);
    if (!settings.composite()) {
        historyValid_ = false;
        return false;
    }
    const kotor::Scene& scene = *frame.scene;
    readTimings(slot);
    findSkyRooms(scene);
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdResetQueryPool(cmd, queries_, slot * 4u, 4u);
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, queries_, slot * 4u);
    }
    const std::uint32_t parity = parity_;
    const VkDescriptorSet set = sets_[slot * 2u + parity];
    if (setDepthView_[slot * 2u + parity] != hazeDepth_.view) {
        VkDescriptorImageInfo depth{nearest_, hazeDepth_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &depth;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        setDepthView_[slot * 2u + parity] = hazeDepth_.view;
    }
    if (setDrawnView_[slot * 2u + parity] != frame.depthView) {
        // Lane worlds: the scene's own depth, which has the sky rooms (the backdrop's shape).
        VkDescriptorImageInfo drawn{nearest_, frame.depthView, frame.depthLayout};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = 18;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &drawn;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        setDrawnView_[slot * 2u + parity] = frame.depthView;
    }
    if (!imagesInitialized_) {
        for (Image* image : {&march_, &history_[0], &history_[1], &distance_[0], &distance_[1], &skyLut_, &far_,
                             &clouds_[0], &clouds_[1], &cloudShadow_}) {
            imageBarrier(cmd, image->image, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL,
                         VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, 0, kCompute | kFragment, kRead | kWrite);
        }
        for (Image* image : {&sunShadow_, &hazeDepth_}) {
            imageBarrier(cmd, image->image, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
                         VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, 0,
                         kCompute | kFragment, kRead);
        }
        imagesInitialized_ = true;
        cloudHistoryValid_ = false;
    }
    if (!measureInitialized_) {
        vkCmdFillBuffer(cmd, measureBuffer_, 0, kMeasureBytes, 0u);
        measureInitialized_ = true;
    }

    // ---- this frame's block ----
    const kotor::SceneLight::Volumetrics& haze = settings.haze;
    AtmosFrame block{};
    const Mat4 inv = inverse(frame.motion->viewProjection);
    std::memcpy(block.invViewProj, inv.m, sizeof(block.invViewProj));
    std::memcpy(block.previousViewProj, frame.motion->previous, sizeof(block.previousViewProj));
    const kotor::Vec3 eye = frame.camera.eye;
    const bool cut = frame.motion->cut || !historyValid_;
    set4(block.eye, eye, haze.maxDistance);
    set4(block.previousEye, cut ? eye : previousEye_, cut ? 0.0f : kHistoryBlend);
    // The shared key light (kotor/Relight.h: the time of day's sun, or the moon by night; else the file's or
    // retail's sun) and its colour, which the time of day keeps in Scene::diffuse.
    const kotor::Vec3 sunDir = kotor::sunDirection(scene);
    float nightHaze = 1.0f;
    if (scene.relight != nullptr && scene.relight->timeOfDay && scene.relight->timeOfDay->night) {
        // Lane worlds: the night look's haze: a low moon in front of the camera must not lay a fog band on the view.
        nightHaze = 1.0f + (scene.relight->timeOfDay->night->haze - 1.0f) * std::clamp(scene.relight->sky.night, 0.0f, 1.0f);
    }
    const kotor::Vec3 sunColour = toLinear(scene.diffuse) * (haze.intensity * haze.sunShafts * nightHaze);
    const kotor::AtmosSky* sky = nullptr;
    if (settings.sky != nullptr) {
        // The sky for the shared sun and moon; recomputed only when they or the file move.
        const auto [sunAt, moonAt] = kotor::sharedSunAndMoon(scene);
        if (skyFor_ != settings.sky || kotor::length(sunAt - skySun_) > 1e-4f || kotor::length(moonAt - skyMoon_) > 1e-4f) {
            sky_ = kotor::computeAtmosSky(*settings.sky, sunAt, moonAt);
            if (scene.relight != nullptr && scene.relight->timeOfDay && scene.relight->timeOfDay->night) {
                // Lane worlds: the night look caps the sky's adaptation gain (2.5 lifts the night dome to a dusk blue
                // and the clouds to grey, and hides the stars).
                const float cap = scene.relight->timeOfDay->night->skyGain;
                if (sky_.skyAdaptation > cap) {
                    sky_.skyAdaptation += (cap - sky_.skyAdaptation) * std::clamp(sky_.night, 0.0f, 1.0f);
                }
            }
            skyFor_ = settings.sky;
            skySun_ = sunAt;
            skyMoon_ = moonAt;
        }
        sky = &sky_;
    }
    const bool sunOn = settings.volumetrics && sunDir.z > -0.05f && (sunColour.x + sunColour.y + sunColour.z) > 0.0f;
    // The sun shadow map: an orthographic box of half size max distance around the eye, its centre snapped to the
    // map's texels so the shafts do not crawl when the camera moves.
    const float halfSize = std::max(haze.maxDistance, 1.0f);
    const float range = kShadowDepthHalfRange;
    const kotor::Vec3 forward = sunDir * -1.0f;
    const kotor::Vec3 up = std::fabs(sunDir.z) > 0.99f ? kotor::Vec3{0.0f, 1.0f, 0.0f} : kotor::Vec3{0.0f, 0.0f, 1.0f};
    const kotor::Vec3 side = kotor::normalize(kotor::cross(forward, up));
    const kotor::Vec3 lightUp = kotor::cross(side, forward);
    const float texel = 2.0f * halfSize / static_cast<float>(kShadowSize);
    const float cx = std::floor(kotor::dot(side, eye) / texel) * texel;
    const float cy = std::floor(kotor::dot(lightUp, eye) / texel) * texel;
    const float cz = kotor::dot(sunDir, eye);
    float* m = block.sunViewProj; // column major: x = side / h, y = up / h, depth = (cz + R - sun . p) / 2R
    m[0] = side.x / halfSize;
    m[4] = side.y / halfSize;
    m[8] = side.z / halfSize;
    m[12] = -cx / halfSize;
    m[1] = lightUp.x / halfSize;
    m[5] = lightUp.y / halfSize;
    m[9] = lightUp.z / halfSize;
    m[13] = -cy / halfSize;
    m[2] = -sunDir.x / (2.0f * range);
    m[6] = -sunDir.y / (2.0f * range);
    m[10] = -sunDir.z / (2.0f * range);
    m[14] = (cz + range) / (2.0f * range);
    m[15] = 1.0f;
    set4(block.sunDirection, sunDir, sunOn ? 1.0f : 0.0f);
    set4(block.sunRadiance, sunOn ? sunColour : kotor::Vec3{}, std::clamp(haze.anisotropy, -0.95f, 0.95f));
    kotor::Vec3 ambient = toLinear(scene.ambient + scene.dynamicAmbient) * (haze.ambient * haze.intensity);
    float density = haze.density;
    if (sky != nullptr) {
        // In-scatter of the sky itself: its horizon colour; thicker at dawn and dusk.
        ambient = kotor::Vec3{sky->horizon.x * haze.colour.x, sky->horizon.y * haze.colour.y, sky->horizon.z * haze.colour.z}
            * (haze.ambient * haze.intensity);
        density *= sky->hazeDensityScale;
    } else if (enclosed_) {
        // An interior (no sky room, nothing fog-free): no sky lights the air. A flat ambient in-scatter would lay a
        // constant veil over every dark corner of the room; the haze scatters only its lights (and a sun, if any).
        ambient = kotor::Vec3{};
    }
    set4(block.ambientRadiance, ambient, density);
    set4(block.medium, haze.colour, haze.heightFalloff);
    const float baseHeight = haze.baseHeight.value_or(scene.entry.z);

    // The scene light file's lights: the nearest that reach the haze or relight the view. Lane worlds: a lamp at its
    // switched level (relight's time of day: off by day, on at dusk), and with a relight block the area's own lights in
    // the haze too (the ones relight lights surfaces with), so a lantern has its halo in the mist.
    struct Candidate {
        float reach;
        kotor::Vec3 position;
        kotor::Vec3 colour; // linear
        float radius;
        std::uint32_t flags;
        const kotor::SceneLight::Light* file;
    };
    std::vector<Candidate> candidates;
    const kotor::SceneRelight* relit = scene.relight != nullptr ? scene.relight.get() : nullptr;
    const float scatter = haze.lightScatter;
    if (settings.lights != nullptr) {
        for (std::size_t i = 0; i < settings.lights->size(); ++i) {
            const kotor::SceneLight::Light& light = (*settings.lights)[i];
            const bool inHaze = settings.volumetrics && light.volumetric && scatter > 0.0f;
            const bool relight = settings.relight && light.relight;
            const float reach = kotor::length(light.position - eye) - light.radius;
            const float level = relit != nullptr ? kotor::lampLevel(light, i, relit->sky) : 1.0f;
            // Lane headlights: a light with intensity 0 (a lamp that only makes its geometry glow) takes no slot.
            if ((inHaze || relight) && level > 1e-4f && light.intensity > 0.0f
                && reach < std::max(haze.maxDistance, 200.0f)) {
                const std::uint32_t flags = (inHaze ? 1u : 0u) | (relight ? 2u : 0u);
                // "haze" scales a haze-only light's beam (a relit light keeps its colour for the surfaces).
                const float beam = relight ? 1.0f : light.haze;
                candidates.push_back({reach, light.position, toLinear(light.colour) * (light.intensity * level * beam),
                                      light.radius, flags, &light});
            }
        }
    }
    if (relit != nullptr && settings.volumetrics && scatter > 0.0f && relit->settings.retailLights > 0.0f) {
        const std::size_t fileFirst = relit->firstFileLight;
        const std::size_t fileEnd = relit->firstFileLight + relit->fileLightCount;
        for (std::size_t i = 0; i < scene.lights.size(); ++i) {
            if (i >= fileFirst && i < fileEnd) {
                continue;
            }
            const kotor::Scene::WorldLight& light = scene.lights[i];
            if (light.ambientOnly || light.radius <= 0.0f || light.radius > relit->settings.retailLightRadius) {
                continue;
            }
            const kotor::Vec3 colour = toLinear(light.colour * light.multiplier) * relit->settings.retailLights;
            const float reach = kotor::length(light.position - eye) - light.radius;
            if (colour.x + colour.y + colour.z > 1e-4f && reach < std::max(haze.maxDistance, 200.0f)) {
                candidates.push_back({reach, light.position, colour, light.radius, 1u, nullptr});
            }
        }
    }
    std::sort(candidates.begin(), candidates.end(), [](const Candidate& a, const Candidate& b) { return a.reach < b.reach; });
    std::uint32_t lightCount = 0;
    std::uint32_t hazeLights = 0;
    std::uint32_t relitLights = 0;
    float brightest = 0.0f;
    for (const Candidate& c : candidates) {
        if (lightCount >= kMaxLights) {
            break;
        }
        hazeLights += c.flags & 1u;
        relitLights += (c.flags >> 1) & 1u;
        // The haze's share: light_scatter on the haze flag's lights (relight-only lights keep their colour).
        if ((c.flags & 1u) != 0u) {
            brightest = std::max(brightest, 0.2126f * c.colour.x + 0.7152f * c.colour.y + 0.0722f * c.colour.z);
        }
        set4(block.lightPosition[lightCount], c.position, c.radius);
        set4(block.lightColour[lightCount], c.colour, static_cast<float>(c.flags));
        const bool spot = c.file != nullptr && c.file->spot;
        set4(block.lightSpot[lightCount], spot ? c.file->direction : kotor::Vec3{0.0f, 0.0f, -1.0f}, spot ? 1.0f : 0.0f);
        if (spot) {
            constexpr float kRadians = 3.14159265358979323846f / 180.0f;
            const float outer = c.file->coneDegrees * kRadians;
            const float inner = outer * (1.0f - std::clamp(c.file->softness, 0.0f, 1.0f));
            block.lightCone[lightCount][0] = std::cos(inner);
            block.lightCone[lightCount][1] = std::cos(outer);
        }
        ++lightCount;
    }
    // Lane headlights: the lamps' sources (SceneLight::Light::Source), the nearest kMaxSources at their switched level.
    std::memcpy(block.sourceViewProj, frame.motion->viewProjection, sizeof(block.sourceViewProj));
    if (settings.lights != nullptr) {
        struct Lit {
            float distance;
            std::size_t index;
            float level;
        };
        std::vector<Lit> lit;
        for (std::size_t i = 0; i < settings.lights->size(); ++i) {
            const kotor::SceneLight::Light& light = (*settings.lights)[i];
            if (!light.source) {
                continue;
            }
            const float level = relit != nullptr ? kotor::lampLevel(light, i, relit->sky, scene.clock) : 1.0f;
            const float distance = kotor::length(light.position - eye);
            if (level > 1e-4f && distance < std::max(haze.maxDistance, 200.0f)) {
                lit.push_back({distance, i, level});
            }
        }
        std::sort(lit.begin(), lit.end(), [](const Lit& a, const Lit& b) { return a.distance < b.distance; });
        std::uint32_t sources = 0;
        for (const Lit& one : lit) {
            if (sources >= kMaxSources) {
                break;
            }
            const kotor::SceneLight::Light& light = (*settings.lights)[one.index];
            const kotor::SceneLight::Light::Source& src = *light.source;
            const kotor::Vec3 axis = light.spot ? light.direction : kotor::Vec3{};
            set4(block.sourcePosition[sources], light.position + axis * src.offset, 0.5f * src.width);
            set4(block.sourceAxis[sources], axis, 0.5f * src.height);
            set4(block.sourceColour[sources], toLinear(light.colour) * (src.luminance * one.level), src.glare);
            const float facing = (src.facing > 0.0f ? src.facing : light.coneDegrees + 25.0f) * kDegreesToRadians;
            const float inner = (light.spot ? light.coneDegrees * 0.5f : 0.0f) * kDegreesToRadians;
            block.sourceShape[sources][0] = std::cos(std::min(facing, 3.14159f));
            block.sourceShape[sources][1] = std::cos(std::min(inner, facing * 0.9f));
            block.sourceShape[sources][2] = std::clamp(src.side, 0.0f, 1.0f);
            block.sourceShape[sources][3] = src.glareSize * kDegreesToRadians;
            block.sourceStreak[sources][0] = src.streak;
            block.sourceStreak[sources][1] = src.streakLength;
            ++sources;
        }
        block.sourceInfo[0] = static_cast<float>(sources);
    }
    // Lane worlds: the lights' haze strength and the cap of their glow (linear, before the exposure).
    block.range[2] = scatter;
    block.range[3] = haze.lightGlowLimit * brightest;
    // Lane vfx (kotor/ParticleVfx.h): large smoke and steam emitters thicken the haze where they are, and fire
    // lights glow in it, when the scene light file asks for "particles".
    std::uint32_t volumes = 0;
    if (settings.volumetrics) {
        const kotor::ParticleVfxFrame particles = kotor::gatherParticleVfx(scene, eye);
        for (const kotor::ParticleVolume& volume : particles.volumes) {
            if (volumes >= 16u) {
                break;
            }
            set4(block.volume[volumes], volume.centre, volume.radius);
            set4(block.volumeInfo[volumes], volume.albedo, volume.density);
            ++volumes;
        }
        for (const kotor::ParticleLight& fire : particles.lights) {
            if (lightCount >= kMaxLights) {
                break;
            }
            set4(block.lightPosition[lightCount], fire.position, fire.radius * 1.5f);
            set4(block.lightColour[lightCount], toLinear(fire.colour) * 2.0f, 1.0f);
            set4(block.lightSpot[lightCount], {0.0f, 0.0f, -1.0f}, 0.0f);
            block.lightCone[lightCount][0] = 1.0f;
            block.lightCone[lightCount][1] = 0.0f;
            ++lightCount;
            ++hazeLights;
        }
    }
    block.vfx[0] = static_cast<float>(volumes);
    block.params[0] = baseHeight;
    block.params[1] = static_cast<float>(kSteps);
    block.params[2] = static_cast<float>(frameIndex_ % 4096u);
    block.params[3] = static_cast<float>(lightCount);
    block.extent[0] = static_cast<float>(extent_.width);
    block.extent[1] = static_cast<float>(extent_.height);
    block.extent[2] = static_cast<float>(half_.width);
    block.extent[3] = static_cast<float>(half_.height);
    block.shadow[0] = 1.0f / static_cast<float>(kShadowSize);
    block.shadow[1] = 0.15f / (2.0f * range); // 15 cm, in shadow depth units
    block.shadow[2] = settings.volumetrics ? 1.0f : 0.0f;
    block.shadow[3] = static_cast<float>(debugView_);
    // Grade: exposure, white balance from temperature and tint (luminance kept), contrast, saturation, LGG.
    const kotor::SceneLight::Grade& g = settings.grade;
    set4(block.grade0, g.lift, std::exp2(settings.exposure));
    set4(block.grade1, {1.0f / g.gamma.x, 1.0f / g.gamma.y, 1.0f / g.gamma.z}, g.saturation);
    set4(block.grade2, g.gain, g.contrast);
    kotor::Vec3 balance{1.0f + 0.25f * g.temperature, 1.0f - 0.2f * g.tint, 1.0f - 0.25f * g.temperature};
    const float balanceLuma = 0.2126f * balance.x + 0.7152f * balance.y + 0.0722f * balance.z;
    balance = balance * (1.0f / std::max(balanceLuma, 1e-3f));
    set4(block.grade3, balance, g.neutral() ? 0.0f : 1.0f);
    block.range[0] = haze.clearDistance;
    block.range[1] = std::clamp(haze.skyVeil, 0.0f, 1.0f);
    if (sky != nullptr) {
        const kotor::SkyParams& p = *settings.sky;
        set4(block.skySun, sky->sunDirection, p.turbidity);
        set4(block.skyMoon, sky->moonDirection, 0.5f);
        // The moon's light above the atmosphere, for the sky's own glow around it (dim: the eye adapts in game).
        const kotor::Vec3 moonTop = kotor::Vec3{0.62f, 0.72f, 1.0f} * (0.004f * p.moonBrightness);
        // Lane worlds: with "moon_key": "sky" the sky.moons discs are the moon; the procedural disc would sit on
        // top of one (a dark disc on the day sky), so only its glow is kept (brightness 0: the shader skips the disc).
        const bool discsAreTheMoon = scene.relight != nullptr && scene.relight->timeOfDay
            && scene.relight->timeOfDay->moonKeyDisc.has_value();
        set4(block.skyMoonLight, sky->moonElevation > -5.0f ? moonTop : kotor::Vec3{},
             discsAreTheMoon ? 0.0f : 0.35f * p.moonBrightness * (1.0f - 0.85f * (1.0f - sky->night)));
        set4(block.skySunDisc, sky->sunColour * (4.0f * p.brightness), 1.0f);
        block.skyParams[0] = sky->radianceScale;
        block.skyParams[1] = p.stars;
        block.skyParams[2] = sky->night;
        // Cloud drift and star twinkle run on the scene clock, not the wall clock: a fixed-step recording
        // (--record-fps, --record-substeps) takes the same sky whatever each frame costs to render.
        block.skyParams[3] = std::fmod(scene.clock, 100000.0f);
        constexpr float kRadians = 3.14159265358979323846f / 180.0f;
        block.skyClouds[0] = p.cloudCoverage;
        block.skyClouds[1] = p.cloudSpeed;
        block.skyClouds[2] = p.cloudDirection * kRadians;
        block.skyClouds[3] = sky->twilight;
        // x: lane worlds' moon_day_face (atmos_worlds.glsl worldsDayMoonFace); y, z unused.
        set4(block.skyDaylight, kotor::Vec3{std::clamp(p.moonDayFace, 0.0f, 1.0f), 1.0f, 1.0f}, sky->skyAdaptation);
    }
    // ---- lane worlds ----
    constexpr float kDegrees = 3.14159265358979323846f / 180.0f;
    const bool worldsCut = frame.motion->cut || !cloudHistoryValid_;
    const float clock = scene.clock;
    block.worldTime[0] = clock;
    block.worldTime[1] = frame.motion->cut ? 0.0f : 1.0f;
    const float groundZ = settings.horizon != nullptr && settings.horizon->farTerrain.height
        ? *settings.horizon->farTerrain.height
        : baseHeight;
    if (sky != nullptr) {
        // Irradiance of the sun on the sky's scale (the sky-view table is radiance x radianceScale x adaptation).
        set4(block.keyLight, sky->sunColour * (sky->radianceScale * sky->skyAdaptation), 0.0f);
        set4(block.skyAmbient, sky->horizon * (0.8f * sky->skyAdaptation), 1.0f);
    } else {
        set4(block.keyLight, toLinear(scene.diffuse) * 3.14159265f, 0.0f);
        set4(block.skyAmbient, toLinear(scene.ambient + scene.dynamicAmbient), 0.0f);
    }
    if (settings.suns()) {
        const std::vector<kotor::SunDisc>& discs = settings.skyFile->suns;
        const kotor::Vec3 key = kotor::normalize(kotor::sharedSunAndMoon(scene).first);
        const float keyAzimuth = std::atan2(key.x, key.y);
        const float keyElevation = std::asin(std::clamp(key.z, -1.0f, 1.0f));
        // The light through the air: the procedural sky's transmittance, else the hue of the scene's sun.
        kotor::Vec3 through = sky != nullptr ? sky->sunColour : toLinear(scene.diffuse);
        if (sky == nullptr) {
            const float peak = std::max({through.x, through.y, through.z, 1e-4f});
            through = through * (1.0f / peak);
        }
        const std::size_t count = std::min<std::size_t>(discs.size(), 4u);
        for (std::size_t i = 0; i < count; ++i) {
            const kotor::SunDisc& d = discs[i];
            const float azimuth = keyAzimuth + d.azimuthOffset * kDegrees;
            const float elevation = keyElevation + d.elevationOffset * kDegrees;
            const kotor::Vec3 at{std::sin(azimuth) * std::cos(elevation), std::cos(azimuth) * std::cos(elevation),
                                 std::sin(elevation)};
            const float risen = std::clamp((elevation / kDegrees + 1.0f) / 1.5f, 0.0f, 1.0f);
            const kotor::Vec3 colour = toLinear(d.colour);
            const kotor::Vec3 radiance{colour.x * through.x, colour.y * through.y, colour.z * through.z};
            set4(block.sunDisc[i], at, 0.5f * d.diameter * kDegrees);
            set4(block.sunDiscColour[i], radiance * (d.intensity * kDiscRadiance * risen), d.limbDarkening);
            if (i == 1) {
                set4(block.sun2Direction, at, d.light);
            }
        }
        block.keyLight[3] = static_cast<float>(count);
        if (sky != nullptr) {
            block.skySunDisc[0] = block.skySunDisc[1] = block.skySunDisc[2] = 0.0f;
        }
    }
    const kotor::SceneLight::Volumetrics::GroundDust& dust = haze.groundDust;
    if (settings.volumetrics && dust.enabled && dust.density > 0.0f) {
        const float a = dust.windDirection * kDegrees;
        block.dust0[0] = dust.density;
        block.dust0[1] = dust.height;
        block.dust0[2] = dust.scale;
        block.dust0[3] = dust.contrast;
        block.dust1[0] = std::sin(a) * dust.windSpeed * clock;
        block.dust1[1] = std::cos(a) * dust.windSpeed * clock;
        block.dust1[2] = dust.reach;
        block.dust1[3] = 1.0f;
        set4(block.dustColour, dust.colour, 0.0f);
        // Gust fronts sweep through the layer faster than the wisps drift (2.2 x the wind), along the same wind.
        block.dust2[0] = dust.gusts;
        block.dust2[1] = 2.2f * dust.windSpeed * clock;
        block.dust2[2] = std::sin(a);
        block.dust2[3] = std::cos(a);
    }
    if (settings.volumetrics && haze.shaftLimit > 0.0f) {
        block.shaft[0] = haze.shaftLimit;
    }
    block.shaft[1] = settings.volumetrics ? haze.shaftPhaseMax : 0.0f;
    block.shaft[2] = settings.volumetrics ? haze.forwardDistance : 0.0f;
    if (settings.horizon != nullptr) {
        const kotor::HorizonParams& h = *settings.horizon;
        block.horizon0[0] = h.match;
        block.horizon0[1] = h.saturation;
        block.horizon0[2] = std::sin(h.keepBelow * kDegrees);
        block.horizon0[3] = h.softness * kDegrees;
        set4(block.horizon1, kotor::Vec3{skyCentre_.x, skyCentre_.y, groundZ}, 1.0f);
        block.horizon2[3] = h.keepBelow > -89.0f ? 1.0f : 0.0f;
        block.horizon2[0] = h.measureFrom;
        block.horizon2[1] = h.visibility;
        if (settings.farTerrain()) {
            const kotor::HorizonParams::FarTerrain& t = h.farTerrain;
            block.far0[0] = groundZ;
            block.far0[1] = t.amplitude;
            block.far0[2] = t.wavelength;
            block.far0[3] = t.direction * kDegrees;
            block.far1[0] = t.ripples;
            block.far1[1] = t.start;
            block.far1[2] = t.fadeStart;
            block.far1[3] = t.fadeEnd;
            block.far2[0] = t.sink;
            block.far2[1] = 1.0f;
            block.worldTime[2] = 1.0f;
        }
    }
    block.horizon2[2] = groundZ;
    if (settings.clouds()) {
        const kotor::VolumetricClouds& c = settings.skyFile->clouds;
        const float a = c.direction * kDegrees;
        block.worldTime[3] = 1.0f;
        block.cloud0[0] = c.coverage;
        block.cloud0[1] = c.bottom;
        block.cloud0[2] = c.thickness;
        block.cloud0[3] = c.density;
        block.cloud1[0] = static_cast<float>(c.type);
        block.cloud1[1] = c.scale;
        block.cloud1[2] = std::sin(a) * c.speed * clock;
        block.cloud1[3] = std::cos(a) * c.speed * clock;
        set4(block.cloud2, c.colour, c.shadows);
        const float cloudTexel = 2.0f * kCloudShadowHalf / static_cast<float>(kCloudShadowSize);
        block.cloud3[0] = kCloudShadowHalf;
        block.cloud3[1] = std::floor(eye.x / cloudTexel) * cloudTexel;
        block.cloud3[2] = std::floor(eye.y / cloudTexel) * cloudTexel;
        block.cloud3[3] = c.seed;
        block.far2[2] = worldsCut ? 0.0f : kCloudHistoryBlend;
        block.far2[3] = a;
        block.skyClouds[0] = 0.0f; // the volumetric clouds replace the procedural sky's flat layer
        // Lane clouds: the cirrus sheet, the erosion and the sky's share, and the sun on the sky's scale (the
        // shader takes the atmosphere's transmittance at the cloud's own height; without the procedural sky the
        // key light as it is).
        block.cloud4[0] = c.cirrus;
        block.cloud4[1] = c.cirrusHeight;
        block.cloud4[3] = sky != nullptr ? sky->radianceScale * sky->skyAdaptation : 0.0f;
        block.cloud5[0] = c.erosion;
        block.cloud5[1] = c.skyLight;
    }
    block.skyZenith[0] = 1.0f;
    block.skyZenith[1] = 1.0f;
    block.skyZenith[2] = 1.0f;
    if (settings.sky != nullptr) {
        block.skyZenith[0] = settings.sky->zenithTint.x;
        block.skyZenith[1] = settings.sky->zenithTint.y;
        block.skyZenith[2] = settings.sky->zenithTint.z;
    }
    // Lane worlds: the planet's moons (atmosphere.md "Worlds", sky.moons).
    if (settings.skyFile != nullptr && !settings.skyFile->moons.empty()) {
        const std::vector<kotor::MoonDisc>& moons = settings.skyFile->moons;
        const std::size_t count = std::min<std::size_t>(moons.size(), 4u);
        for (std::size_t i = 0; i < count; ++i) {
            const kotor::MoonDisc& moon = moons[i];
            // With a time of day the disc turns with the sun, less its orbital drift (kotor::moonDirectionAt); without one
            // it stays at its azimuth and elevation.
            kotor::Vec3 at{};
            if (scene.relight != nullptr && scene.relight->timeOfDay) {
                at = kotor::moonDirectionAt(moon, scene.relight->sky.hours, *scene.relight->timeOfDay);
            } else {
                const float azimuth = moon.azimuth * kDegrees;
                const float elevation = moon.elevation * kDegrees;
                at = kotor::Vec3{std::sin(azimuth) * std::cos(elevation), std::cos(azimuth) * std::cos(elevation),
                                 std::sin(elevation)};
            }
            set4(block.moonDisc[i], at, 0.5f * moon.diameter * kDegrees);
            if (settings.clouds() && sky != nullptr && settings.sky != nullptr) {
                // Lane clouds: the moon's light on the clouds by night: its tint at luminance 1, x moon_brightness, its
                // "night" and moon_light, rising over its first 6 degrees above the horizon. The shader puts it on the
                // night sky's own brightness (atmos_clouds.comp kCloudMoonSky).
                const kotor::Vec3 tint = toLinear(moon.colour);
                const float tintLuma = std::max(0.2126f * tint.x + 0.7152f * tint.y + 0.0722f * tint.z, 1e-4f);
                const float elevation = std::asin(std::clamp(at.z, -1.0f, 1.0f)) / kDegrees;
                const float risen = std::clamp(elevation / 6.0f, 0.0f, 1.0f);
                const float level = settings.sky->moonBrightness * moon.night * settings.skyFile->clouds.moonLight
                    * std::clamp(sky->night, 0.0f, 1.0f) * risen * risen * (3.0f - 2.0f * risen);
                set4(block.cloudMoon[i], tint * (level / tintLuma), 0.0f);
            }
            set4(block.moonColour[i], toLinear(moon.colour) * (kMoonNightRadiance * moon.night), moon.day);
            block.moonParams[i][2] = moon.texture;
            block.moonParams[i][3] = moon.earthshine;
        }
        block.moonParams[0][0] = static_cast<float>(count);
        block.moonParams[0][1] = sky != nullptr ? sky->night : 0.0f;
    }
    // Lane worlds: the hybrid sky (sky.mode "hybrid"): the painted dome graded under our suns, moons and haze.
    if (settings.skyFile != nullptr && settings.skyFile->hybrid && settings.sky != nullptr) {
        const kotor::SkyParams& file = *settings.skyFile;
        if (file.paintedSunSet) {
            const float azimuth = file.paintedSunAzimuth * kDegrees;
            const float elevation = file.paintedSunElevation * kDegrees;
            const kotor::Vec3 at{std::sin(azimuth) * std::cos(elevation), std::cos(azimuth) * std::cos(elevation),
                                 std::sin(elevation)};
            set4(block.hybrid0, at, std::cos(file.paintedSunRadius * kDegrees));
        }
        block.hybrid1[0] = file.highlightLift;
        block.hybrid1[1] = std::sin(file.horizonBlend * kDegrees);
        block.hybrid1[3] = 1.0f;
    }
    if (settings.worlds() && !loggedWorlds_) {
        loggedWorlds_ = true;
        logInfo(concat("Remaster worlds for ", scene.module, ": ", settings.suns() ? settings.skyFile->suns.size() : 0u,
                       " sun disc(s), clouds ", settings.clouds() ? "on" : "off", ", horizon ",
                       settings.horizon != nullptr ? "on" : "off", ", far terrain ", settings.farTerrain() ? "on" : "off",
                       ", ground dust ", block.dust1[3] > 0.0f ? "on" : "off", ", shaft limit ", block.shaft[0],
                       ", ground z ", groundZ));
    }

    std::memcpy(frameMapped_[slot], &block, sizeof(block));

    if (loggedFor_ != scene.sceneLight.get() || loggedModule_ != scene.module || loggedVolumetrics_ != settings.volumetrics) {
        loggedFor_ = scene.sceneLight.get();
        loggedModule_ = scene.module;
        loggedVolumetrics_ = settings.volumetrics;
        logInfo(concat("Remaster atmosphere for ", scene.module, ": volumetrics ",
                       settings.volumetrics
                           ? concat("on (density ", haze.density, "/m, height falloff ", haze.heightFalloff,
                                    "/m from z ", baseHeight, ", g ", haze.anisotropy, ", intensity ", haze.intensity,
                                    ", sun shafts ", sunOn ? haze.sunShafts : 0.0f, ", ambient ", haze.ambient,
                                    ", max distance ", haze.maxDistance, " m, clear to ", haze.clearDistance,
                                    " m, sky veil ", haze.skyVeil, ", ", kSteps, " steps at ", half_.width, "x",
                                    half_.height, ")")
                           : std::string("off"),
                       sky != nullptr ? concat(", sky (sun elevation ", sky->sunElevation, ", moon ", sky->moonElevation, ")")
                                      : std::string(", no sky"),
                       ", exposure ", settings.exposure, " stops, grade ", g.neutral() ? "neutral" : "on", ", lights ",
                       lightCount, " (", hazeLights, " in the haze, ", relitLights, " relit)"));
    }

    // The scene pass wrote the depth; the layout change the caller made covered the fragment stage only.
    memoryBarrier(cmd, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | kFragment, VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                  kCompute | kFragment, kRead);
    // Last frame's passes read and wrote the haze images.
    memoryBarrier(cmd, kCompute | kFragment, kRead | kWrite, kCompute, kRead | kWrite);

    if (settings.volumetrics) {
        imageBarrier(cmd, sunShadow_.image, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                     VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, kCompute | kFragment, kRead,
                     VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                     VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        gpuProfiler().mark(cmd, "atmos-setup");
        renderDepth(cmd, sceneRenderer, sunOn ? block.sunViewProj : nullptr, sunShadow_,
                    {kShadowSize, kShadowSize}, shadowPipeline_);
        gpuProfiler().mark(cmd, "atmos-sun-shadow");
        imageBarrier(cmd, sunShadow_.image, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                     VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                     VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, kCompute | kFragment, kRead);
    }
    // The haze depth, with this frame's jittered projection like the scene's depth.
    imageBarrier(cmd, hazeDepth_.image, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                 VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, kCompute | kFragment, kRead,
                 VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                 VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
    renderDepth(cmd, sceneRenderer, frame.motion->viewProjection, hazeDepth_, extent_, hazeDepthPipeline_, true,
                &frame.camera.eye);
    if (frame.hazeDepthExtra) {
        memoryBarrier(cmd, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT, VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                      VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                      VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        VkRenderingAttachmentInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        depth.imageView = hazeDepth_.view;
        depth.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        depth.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
        depth.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        rendering.renderArea.extent = extent_;
        rendering.layerCount = 1;
        rendering.pDepthAttachment = &depth;
        vkCmdBeginRendering(cmd, &rendering);
        const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
        const VkRect2D scissor{{0, 0}, extent_};
        vkCmdSetViewport(cmd, 0, 1, &viewport);
        vkCmdSetScissor(cmd, 0, 1, &scissor);
        frame.hazeDepthExtra(cmd);
        vkCmdEndRendering(cmd);
    }
    gpuProfiler().mark(cmd, "atmos-haze-depth");
    imageBarrier(cmd, hazeDepth_.image, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                 VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                 VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, kCompute | kFragment, kRead);
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queries_, slot * 4u + 1u);
    }
    // ---- the composite: reads a copy of the scene, writes the scene ----
    imageBarrier(cmd, frame.colour, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                 VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, kColourOut, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                 VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT);
    imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
                 VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, kCompute | kFragment, 0, VK_PIPELINE_STAGE_TRANSFER_BIT,
                 VK_ACCESS_TRANSFER_WRITE_BIT);
    VkImageCopy region{};
    region.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.dstSubresource = region.srcSubresource;
    region.extent = {extent_.width, extent_.height, 1};
    vkCmdCopyImage(cmd, frame.colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, sceneCopy_.image,
                   VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                 VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
                 kCompute | kFragment, kRead);
    imageBarrier(cmd, frame.colour, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                 VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT,
                 kColourOut, VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT);
    if (sky != nullptr) {
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, computeLayout_, 0, 1, &set, 0, nullptr);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, skyPipeline_);
        vkCmdDispatch(cmd, (kSkyLutWidth + 7u) / 8u, (kSkyLutHeight + 7u) / 8u, 1);
        memoryBarrier(cmd, kCompute, kWrite, kCompute | kFragment, kRead);
    }
    // ---- lane worlds: the measurements, the cloud shadow map, the clouds and the far terrain ----
    const auto dispatch = [&](VkPipeline pipeline, std::uint32_t width, std::uint32_t height) {
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, computeLayout_, 0, 1, &set, 0, nullptr);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
        vkCmdDispatch(cmd, (width + 7u) / 8u, (height + 7u) / 8u, 1);
    };
    if (settings.measured()) {
        // Last frame's passes read the means; the resolve below writes them again.
        memoryBarrier(cmd, kCompute | kFragment, kRead | kWrite, VK_PIPELINE_STAGE_TRANSFER_BIT,
                      VK_ACCESS_TRANSFER_WRITE_BIT);
        vkCmdFillBuffer(cmd, measureBuffer_, 0, 16u * 4u, 0u);
        memoryBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, kCompute, kRead | kWrite);
        dispatch(measurePipeline_, (extent_.width + 3u) / 4u, (extent_.height + 3u) / 4u);
        memoryBarrier(cmd, kCompute, kWrite, kCompute, kRead | kWrite);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, resolvePipeline_);
        vkCmdDispatch(cmd, 1, 1, 1);
        memoryBarrier(cmd, kCompute, kWrite, kCompute | kFragment, kRead);
    }
    if (settings.clouds() && !cloudNoiseReady_) {
        // Lane clouds: the noise volumes, once (a few milliseconds on the first cloudy frame).
        for (Image* image : {&cloudNoise_[0], &cloudNoise_[1]}) {
            imageBarrier(cmd, image->image, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL,
                         VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, 0, kCompute, kWrite);
        }
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, computeLayout_, 0, 1, &set, 0, nullptr);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, cloudNoisePipeline_);
        vkCmdDispatch(cmd, kCloudBaseSize / 4u, kCloudBaseSize / 4u, kCloudBaseSize / 4u);
        memoryBarrier(cmd, kCompute, kWrite, kCompute | kFragment, kRead);
        cloudNoiseReady_ = true;
    }
    if (settings.clouds()) {
        dispatch(cloudShadowPipeline_, kCloudShadowSize, kCloudShadowSize);
        dispatch(cloudsPipeline_, half_.width, half_.height);
        gpuProfiler().mark(cmd, "atmos-clouds");
        memoryBarrier(cmd, kCompute, kWrite, kCompute | kFragment, kRead);
        cloudHistoryValid_ = true;
    } else {
        cloudHistoryValid_ = false;
    }
    if (settings.farTerrain()) {
        dispatch(farPipeline_, extent_.width, extent_.height);
        memoryBarrier(cmd, kCompute, kWrite, kCompute | kFragment, kRead);
    }
    if (settings.volumetrics) {
        const std::uint32_t groupsX = (half_.width + 7u) / 8u;
        const std::uint32_t groupsY = (half_.height + 7u) / 8u;
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, computeLayout_, 0, 1, &set, 0, nullptr);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, marchPipeline_);
        vkCmdDispatch(cmd, groupsX, groupsY, 1);
        memoryBarrier(cmd, kCompute, kWrite, kCompute, kRead);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, temporalPipeline_);
        vkCmdDispatch(cmd, groupsX, groupsY, 1);
        gpuProfiler().mark(cmd, "volumetrics");
        memoryBarrier(cmd, kCompute, kWrite, kFragment, kRead);
        historyValid_ = true;
        previousEye_ = eye;
    } else {
        historyValid_ = false;
    }
    parity_ = 1u - parity_;
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queries_, slot * 4u + 2u);
    }

    VkRenderingAttachmentInfo attachment{};
    attachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    attachment.imageView = frame.colourView;
    attachment.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    attachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
    attachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    VkRenderingInfo info{};
    info.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    info.renderArea.extent = extent_;
    info.layerCount = 1;
    info.colorAttachmentCount = 1;
    info.pColorAttachments = &attachment;
    vkCmdBeginRendering(cmd, &info);
    const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
    const VkRect2D scissor{{0, 0}, extent_};
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, compositePipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, computeLayout_, 0, 1, &set, 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queries_, slot * 4u + 3u);
        queryWritten_[slot] = true;
    }
    // Later passes (rm-post, the upscaler) read and write the colour.
    memoryBarrier(cmd, kColourOut, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, kColourOut | kFragment | kCompute
                      | VK_PIPELINE_STAGE_TRANSFER_BIT,
                  VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | kRead
                      | VK_ACCESS_TRANSFER_READ_BIT);
    ++frameIndex_;
    return true;
}

void VulkanAtmosphere::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (timed_ > 0) {
        const double n = static_cast<double>(timed_);
        logInfo(concat("Remaster atmosphere GPU: sun shadow ", shadowTotal_ / n, " ms, haze ", hazeTotal_ / n,
                       " ms, composite ", compositeTotal_ / n, " ms (", timed_, " frames)"));
    }
    destroyImage(sunShadow_);
    destroyImage(hazeDepth_);
    destroyImage(march_);
    for (Image& image : history_) {
        destroyImage(image);
    }
    for (Image& image : distance_) {
        destroyImage(image);
    }
    destroyImage(sceneCopy_);
    destroyImage(skyLut_);
    destroyImage(far_);
    for (Image& image : clouds_) {
        destroyImage(image);
    }
    destroyImage(cloudShadow_);
    for (Image& image : cloudNoise_) {
        destroyImage(image);
    }
    cloudNoiseReady_ = false;
    if (measureBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, measureBuffer_, nullptr);
        measureBuffer_ = VK_NULL_HANDLE;
    }
    if (measureMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, measureMemory_, nullptr);
        measureMemory_ = VK_NULL_HANDLE;
    }
    measureInitialized_ = false;
    cloudHistoryValid_ = false;
    for (std::size_t i = 0; i < frameBuffers_.size(); ++i) {
        if (frameBuffers_[i] != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, frameBuffers_[i], nullptr);
        }
        if (frameMemory_[i] != VK_NULL_HANDLE) {
            vkFreeMemory(device_, frameMemory_[i], nullptr);
        }
    }
    frameBuffers_.clear();
    frameMemory_.clear();
    frameMapped_.clear();
    if (queries_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, queries_, nullptr);
        queries_ = VK_NULL_HANDLE;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    for (VkPipeline* pipeline : {&marchPipeline_, &temporalPipeline_, &compositePipeline_, &shadowPipeline_,
                                  &hazeDepthPipeline_, &skyPipeline_, &measurePipeline_, &resolvePipeline_,
                                  &farPipeline_, &cloudsPipeline_, &cloudShadowPipeline_, &cloudNoisePipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkPipelineLayout* layout : {&computeLayout_, &shadowLayout_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        setLayout_ = VK_NULL_HANDLE;
    }
    for (VkSampler* sampler : {&nearest_, &shadowSampler_, &linear_, &linearClamp_, &linearRepeat_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    sets_.clear();
    setDepthView_.clear();
    setDrawnView_.clear();
    extent_ = {};
    imagesInitialized_ = false;
    historyValid_ = false;
    loggedFor_ = nullptr;
    loggedModule_.clear();
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
