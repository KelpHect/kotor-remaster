#include "render/VulkanRemaster.h"
#include "render/GpuProfiler.h"
#include "kotor/ParticleVfx.h"
#include "render/VulkanMemoryBudget.h"
#include "render/VulkanPathTracer.h"
#include "render/VulkanRemasterShaders.h"
#include "render/ShaderInterface.h"

#include "core/Log.h"
#include "render/GpuFatal.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdlib>
#include <limits>
#include <tuple>
#include <unordered_set>
#include <utility>
#include <cstdio>
#include <cstring>

namespace ke {

namespace {

// Instance masks and geometry record flags: shaders/rt/rt_common.glsl.
constexpr std::uint32_t kMaskStatic = 1u;
constexpr std::uint32_t kMaskDynamic = 2u;
// Lane perf: a dynamic instance smaller than kSmallInstanceRadius (a hilt, a dropped item, a grenade): in the shadow
// and reflection rays like any dynamic one, left out of the AO and GI rays (rt_common.glsl kMaskGiAo), whose
// cosine-weighted, denoised result it cannot change visibly.
constexpr std::uint32_t kMaskSmall = 4u;
constexpr float kSmallInstanceRadius = 0.2f;
// What VulkanScene pads a moving mesh's view-culling box by (buildCullBoxes: jitter, then the vertex ring's lag).
constexpr float kMeshBoxPad = 0.3f;
// TLAS culling (VulkanRemaster::rtKeeps): the radius around the eye inside which every dynamic instance stays in the
// TLAS, and the margin of the view's side planes beyond it (metres).
constexpr float kRtKeepRadius = 24.0f;
constexpr float kRtViewMargin = 4.0f;
constexpr std::uint32_t kGeomAlphaTest = 1u;
constexpr std::uint32_t kGeomLightmap = 2u;
constexpr std::uint32_t kGeomDynamic = 4u;
constexpr std::uint32_t kGeomUnlit = 8u;
constexpr std::uint32_t kGeomEnvMask = 16u;
constexpr std::uint32_t kGeomBlendAlpha = 32u;
// Water and translucent panes (lane rm-pt, only while path tracing or caustics run): the hybrid passes'
// candidateSolid lets rays through them, the path tracer and the caustic photons decide per ray.
constexpr std::uint32_t kGeomTransmissive = 64u;

// shaders/rt/rt_frame.glsl
constexpr std::uint32_t kFeatureShadows = 1u;
// Full BLAS builds recorded in one frame, in triangles; one build is always let through, however large.
constexpr std::uint64_t kBlasBuildTrianglesPerFrame = 131072u;
// A frame whose builds reach this traces no ray (see traceHeld_).
constexpr std::uint64_t kBlasHoldTriangles = 32768u;
constexpr std::uint32_t kFeatureReflections = 2u;
constexpr std::uint32_t kFeatureAo = 4u;
constexpr float kRelitAoFloor = 0.35f; // lane worlds: RT AO's darkest in a relit frame (composite.frag)
constexpr std::uint32_t kFeatureGi = 8u;
constexpr std::uint32_t kFeatureShadowMap = 16u;
constexpr std::uint32_t kFeatureEmissive = 32u;
constexpr std::uint32_t kFeatureSoftShadows = 64u;
// KOTOR_RT_PHASE=trivial (rt_frame.glsl): every ray query opaque, first hit, one candidate, a tiny tmax.
constexpr std::uint32_t kFeatureTrivialRays = 128u;
// KOTOR_RT_PHASE=noquery: the ray tracing pipelines run, no ray query proceeds (no traversal).
constexpr std::uint32_t kFeatureNoQuery = 256u;
// KOTOR_RT_PHASE=norays: the scene pipeline runs, a shadow ray reserves nothing and starts no query.
constexpr std::uint32_t kFeatureNoRays = 512u;
// KOTOR_RT_PHASE=counter: a shadow ray reserves from the ray counter (the atomic), then starts no query.
constexpr std::uint32_t kFeatureCounterOnly = 1024u;

// KOTOR_RT_PHASE (diagnostic, read once): "build" builds the acceleration structures and traces no ray;
// "trivial" traces every ray as cheaply as a ray query allows; "noquery" runs the ray tracing pipelines
// with no traversal; "static" builds every BLAS once (no per-frame copies of animated meshes, no refits).
const std::string& rtPhase()
{
    static const std::string phase = gpuSafetyEnv("KOTOR_RT_PHASE");
    return phase;
}
constexpr int kMaxRtLights = 32;

// shaders/rt/rt_lights.glsl
constexpr std::uint32_t kLightShadow = 1u;
constexpr std::uint32_t kLightDynamic = 2u;
// A saber blade light's source sphere (rt_lights.glsl lightSamplePoint): about the blade's thickness.
constexpr float kSaberSourceRadius = 0.03f;
constexpr std::uint32_t kEmissiveAdditive = 1u;
constexpr std::uint32_t kEmissiveParticle = 2u;
constexpr std::uint32_t kEmissiveTwoSided = 4u;
constexpr std::uint32_t kEmissiveMasked = 8u;
constexpr std::uint32_t kEmissiveChroma = 16u;
constexpr std::size_t kMaxEmissive = 16384;
constexpr std::size_t kReservoirBytes = 48;

// The Classic scene push block (VulkanScene::PushConstants): the remaster scene pipelines share it.
constexpr std::uint32_t kScenePushBytes = 256;

// Timestamp markers.
enum Stamp : std::uint32_t {
    kStampBegin = 0,
    kStampAs,
    kStampShadowMap,
    kStampGBuffer,
    kStampRays,
    kStampDenoise,
    kStampScene,
    kStampEnd,
    kStampCount
};

struct GeomRecord {
    std::uint64_t vertices = 0;
    std::uint64_t indices = 0;
    std::uint32_t firstIndex = 0;
    std::uint32_t texture = 0;
    std::uint32_t lightmap = UINT32_MAX;
    std::uint32_t flags = 0;
    float alphaRef = -1.0f;
    std::uint32_t envmap = UINT32_MAX;
    std::uint32_t bumpmap = UINT32_MAX;
    float bumpSpecular = 0.0f;
    float diffuse[4]{1.0f, 1.0f, 1.0f, 0.0f};
    std::uint32_t indexEnd = 0;    // firstIndex + the part's index count (the shaders read no index past it)
    std::uint32_t vertexCount = 0; // the mesh's vertices (the shaders clamp every index to it)
    // rt_common.glsl pad0, pad1: the surface material table's device address (shaders/surface_material.glsl,
    // indexed by `texture`; 0 without one). Lane materials.
    std::uint64_t surfaces = 0;
};
static_assert(sizeof(GeomRecord) == 80, "GeomRecord must match shaders/rt/rt_common.glsl");

struct RtLight {
    float position[4]; // xyz, w = source sphere radius
    float colour[4];   // rgb colour x multiplier, w = quadratic attenuation
    std::uint32_t info[4]; // flags, first fixture triangle, fixture triangle count, multiplier (float bits)
};
static_assert(sizeof(RtLight) == 48, "RtLight must match shaders/rt/rt_lights.glsl");

struct RtEmissive {
    float p0[4]; // xyz, w = area
    float p1[4]; // xyz, w = texture (bits)
    float p2[4]; // xyz, w = flags (bits)
    float uv01[4];
    float uv2[4];
    float radiance[4];
};
static_assert(sizeof(RtEmissive) == 96, "RtEmissive must match shaders/rt/rt_lights.glsl");

struct FrameBlock {
    float viewProj[16];
    float invViewProj[16];
    float prevViewProj[16];
    float eye[4];
    float ambient[4];
    float fogColour[4];
    float fogRange[4];
    float tuning[4];
    std::uint32_t frame[4];
    float shadowLight[4];
    float shadowParams[4];
    float sky[4];
    float lightPos[kMaxRtLights][4];
    float lightColour[kMaxRtLights][4];
    std::uint32_t counts[4];
    float tuning2[4];
    std::uint32_t budget[4]; // ray counter address (lo, hi), scene pass rays this frame, AO rays per pixel
};
static_assert(sizeof(FrameBlock) == 3 * 64 + 9 * 16 + 2 * kMaxRtLights * 16 + 3 * 16,
              "FrameBlock must match rt_frame.glsl");

// The mirrors against the shaders' own reflection (ShaderInterface.h, generated by scripts/shaders.py).
namespace si = shader_interface;
static_assert(sizeof(GeomRecord) == si::kRtRtAoCompSet0Binding2ElementStride
              && sizeof(GeomRecord) == si::kRtRtShadowsCompSet0Binding2ElementStride
              && sizeof(GeomRecord) == si::kRtRtReflectionsCompSet0Binding2ElementStride);
static_assert(sizeof(RtLight) == si::kRtRtAoCompSet0Binding3ElementStride
              && sizeof(RtLight) == si::kRtRtShadowsCompSet0Binding3ElementStride);
static_assert(sizeof(RtEmissive) == si::kRtRtAoCompSet0Binding4ElementStride
              && sizeof(RtEmissive) == si::kRtRtShadowsCompSet0Binding4ElementStride);
static_assert(sizeof(FrameBlock) == si::kRtRtAoCompSet0Binding1BlockBytes
              && sizeof(FrameBlock) == si::kRtRtShadowsCompSet0Binding1BlockBytes
              && sizeof(FrameBlock) == si::kRtRtReflectionsCompSet0Binding1BlockBytes
              && sizeof(FrameBlock) == si::kRtSceneRtFragRmTracedSet5Binding1BlockBytes
              && sizeof(FrameBlock) == si::kRtSceneRtFragRmShadowMapSet5Binding1BlockBytes);
static_assert(sizeof(VulkanRemaster::GiLightBlock) == si::kRtRtGiCompSet3Binding0BlockBytes,
              "GiLightBlock must match rt_gi.comp GiLight");
// Compute passes: one 16-byte push range; composite 32; shadow map 128.
constexpr std::uint32_t kComputePushBytes = 16;
static_assert(si::kRtRtAoCompPushConstantBytes <= kComputePushBytes && si::kRtRtGiCompPushConstantBytes <= kComputePushBytes
              && si::kRtRtEmissiveCompPushConstantBytes <= kComputePushBytes
              && si::kRtDnTemporalCompPushConstantBytes <= kComputePushBytes
              && si::kRtDnAtrousCompPushConstantBytes <= kComputePushBytes
              && si::kRtRcResolveCompPushConstantBytes <= kComputePushBytes
              && si::kRtRtShadowsCompPushConstantBytes <= kComputePushBytes
              && si::kRtRtReflectionsCompPushConstantBytes <= kComputePushBytes);
static_assert(si::kRtCompositeFragPushConstantBytes <= 32 && si::kRtShadowmapVertPushConstantBytes <= 128
              && si::kRtShadowmapFragPushConstantBytes <= 128);

// Ray work per frame (one submission each; Windows resets a GPU whose submission runs past ~2 s). Engine
// choices sized for at most a few hundred ms on a GPU several times slower than an RX 9070 XT:
// - the traced shadow and reflection passes' rays, all pixels together (rt_shadows.comp and rt_reflections.comp
//   reserve them from a per-frame counter, rt_traced.glsl reserveRay);
constexpr std::uint32_t kSceneRayBudget = 1u << 26;
// - the AO pass's rays (rays per pixel are lowered at high resolutions to stay inside it).
constexpr std::uint64_t kAoRayBudget = 1ull << 25;

struct Mat4 {
    float m[16]{};
};

Mat4 perspective(float fovYDegrees, float aspect, float nearPlane, float farPlane)
{
    // Same as VulkanScene.cpp: GL-style view space, Vulkan 0..1 depth.
    const float f = 1.0f / std::tan(fovYDegrees * 3.14159265358979323846f / 360.0f);
    Mat4 out;
    out.m[0] = f / aspect;
    out.m[5] = f;
    out.m[10] = farPlane / (nearPlane - farPlane);
    out.m[11] = -1.0f;
    out.m[14] = (farPlane * nearPlane) / (nearPlane - farPlane);
    return out;
}

Mat4 lookAt(kotor::Vec3 eye, kotor::Vec3 forward, kotor::Vec3 up)
{
    const kotor::Vec3 f = kotor::normalize(forward);
    const kotor::Vec3 s = kotor::normalize(kotor::cross(f, up));
    const kotor::Vec3 u = kotor::cross(s, f);
    Mat4 out;
    out.m[0] = s.x; out.m[4] = s.y; out.m[8] = s.z; out.m[12] = -kotor::dot(s, eye);
    out.m[1] = u.x; out.m[5] = u.y; out.m[9] = u.z; out.m[13] = -kotor::dot(u, eye);
    out.m[2] = -f.x; out.m[6] = -f.y; out.m[10] = -f.z; out.m[14] = kotor::dot(f, eye);
    out.m[15] = 1.0f;
    return out;
}

Mat4 multiply(const Mat4& a, const Mat4& b)
{
    Mat4 out;
    for (int column = 0; column < 4; ++column) {
        for (int row = 0; row < 4; ++row) {
            float sum = 0.0f;
            for (int k = 0; k < 4; ++k) {
                sum += a.m[k * 4 + row] * b.m[column * 4 + k];
            }
            out.m[column * 4 + row] = sum;
        }
    }
    return out;
}

Mat4 inverse(const Mat4& in)
{
    const float* m = in.m;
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
    if (std::fabs(det) < 1e-20f) {
        return out;
    }
    for (int i = 0; i < 16; ++i) {
        out.m[i] = inv[i] / det;
    }
    return out;
}

std::uint64_t mixHash(std::uint64_t h, std::uint64_t v)
{
    h ^= v + 0x9E3779B97F4A7C15ull + (h << 6) + (h >> 2);
    return h;
}

bool hasExtension(const std::vector<VkExtensionProperties>& extensions, const char* name)
{
    return std::any_of(extensions.begin(), extensions.end(),
                       [name](const VkExtensionProperties& e) { return std::strcmp(e.extensionName, name) == 0; });
}

VkImageMemoryBarrier toGeneral(VkImage image, VkImageAspectFlags aspect, std::uint32_t layers)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    barrier.newLayout = VK_IMAGE_LAYOUT_GENERAL;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {aspect, 0, 1, 0, layers};
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
    return barrier;
}

} // namespace

// ---------------------------------------------------------------------------------------------
// Device capabilities and modes
// ---------------------------------------------------------------------------------------------

RemasterCaps queryRemasterCaps(VkPhysicalDevice device)
{
    RemasterCaps caps;
    std::uint32_t count = 0;
    vkEnumerateDeviceExtensionProperties(device, nullptr, &count, nullptr);
    std::vector<VkExtensionProperties> extensions(count);
    if (count > 0) {
        vkEnumerateDeviceExtensionProperties(device, nullptr, &count, extensions.data());
    }
    VkPhysicalDeviceRayQueryFeaturesKHR rayQuery{};
    rayQuery.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR;
    VkPhysicalDeviceAccelerationStructureFeaturesKHR accel{};
    accel.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_FEATURES_KHR;
    accel.pNext = &rayQuery;
    VkPhysicalDeviceVulkan12Features features12{};
    features12.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES;
    features12.pNext = &accel;
    VkPhysicalDeviceFeatures2 features{};
    features.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2;
    features.pNext = &features12;
    vkGetPhysicalDeviceFeatures2(device, &features);

    std::vector<std::string> missing;
    for (const char* name : {VK_KHR_ACCELERATION_STRUCTURE_EXTENSION_NAME, VK_KHR_RAY_QUERY_EXTENSION_NAME,
                             VK_KHR_DEFERRED_HOST_OPERATIONS_EXTENSION_NAME}) {
        if (!hasExtension(extensions, name)) {
            missing.emplace_back(name);
        }
    }
    if (accel.accelerationStructure != VK_TRUE) {
        missing.emplace_back("accelerationStructure");
    }
    if (rayQuery.rayQuery != VK_TRUE) {
        missing.emplace_back("rayQuery");
    }
    if (features12.bufferDeviceAddress != VK_TRUE) {
        missing.emplace_back("bufferDeviceAddress");
    }
    if (features12.runtimeDescriptorArray != VK_TRUE || features12.descriptorBindingPartiallyBound != VK_TRUE
        || features12.descriptorBindingVariableDescriptorCount != VK_TRUE
        || features12.shaderSampledImageArrayNonUniformIndexing != VK_TRUE) {
        missing.emplace_back("descriptor indexing");
    }
    caps.rayQuery = missing.empty();
    for (const std::string& name : missing) {
        caps.missing += (caps.missing.empty() ? "" : ", ") + name;
    }
    return caps;
}

void* RayTracingDeviceFeatures::chain(void* next)
{
    rayQuery = {};
    rayQuery.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR;
    rayQuery.pNext = next;
    accelerationStructure = {};
    accelerationStructure.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_FEATURES_KHR;
    accelerationStructure.pNext = &rayQuery;
    extensions = {VK_KHR_ACCELERATION_STRUCTURE_EXTENSION_NAME, VK_KHR_RAY_QUERY_EXTENSION_NAME,
                  VK_KHR_DEFERRED_HOST_OPERATIONS_EXTENSION_NAME};
    return &accelerationStructure;
}

void RayTracingDeviceFeatures::trim()
{
    accelerationStructure.accelerationStructure = VK_TRUE;
    accelerationStructure.accelerationStructureCaptureReplay = VK_FALSE;
    accelerationStructure.accelerationStructureIndirectBuild = VK_FALSE;
    accelerationStructure.accelerationStructureHostCommands = VK_FALSE;
    accelerationStructure.descriptorBindingAccelerationStructureUpdateAfterBind = VK_FALSE;
    rayQuery.rayQuery = VK_TRUE;
}

std::string RemasterModes::describe() const
{
    return concat("shadows=", rtShadows ? "rt" : (shadowMaps ? "shadowmap" : "off"), " ao=", rtAo ? "rt" : "off",
                  " reflections=", rtReflections ? "rt" : "off", " gi=", rtGi ? "rt" : "off",
                  " emissive=", rtEmissive ? "restir" : "off", softShadows ? " soft-shadows" : "",
                  " pt=", pathTracing ? (ptReference ? "reference" : "on") : "off", " caustics=", caustics ? "on" : "off",
                  " denoiser=", screenPasses() || pathTracing ? denoiser : std::string("none"));
}

RemasterModes resolveRemasterModes(const RayTracingSettings& settings, const RemasterCaps& caps, bool deviceHasRayQuery,
                                   std::vector<std::string>& log)
{
    RemasterModes modes;
    modes.stats = settings.stats;
    const bool rt = caps.rayQuery && deviceHasRayQuery && !settings.forceUnsupported;
    const std::string why = settings.forceUnsupported ? std::string("--rt-unsupported")
        : !caps.rayQuery ? concat("device lacks ", caps.missing)
                         : std::string("the device was created without ray queries");
    if (settings.shadows) {
        if (rt) {
            modes.rtShadows = true;
        } else {
            modes.shadowMaps = true;
            log.push_back(concat("remaster: ray-traced shadows unavailable (", why, "); falling back to shadow maps"));
        }
    }
    if (settings.shadowMaps && !modes.rtShadows) {
        modes.shadowMaps = true;
    }
    if (settings.reflections) {
        if (rt) {
            modes.rtReflections = true;
        } else {
            log.push_back(concat("remaster: ray-traced reflections unavailable (", why, "); Classic environment maps"));
        }
    }
    if (modes.shadowMaps && modes.rtReflections) {
        // The ray query scene shader has no shadow map input: one scene variant per session.
        modes.shadowMaps = false;
        log.push_back("remaster: shadow maps skipped while ray-traced reflections run (enable --rt-shadows)");
    }
    for (const auto& [asked, name, target] :
         {std::tuple<bool, const char*, bool*>{settings.ao, "ambient occlusion", &modes.rtAo},
          std::tuple<bool, const char*, bool*>{settings.gi, "GI", &modes.rtGi},
         std::tuple<bool, const char*, bool*>{settings.emissive, "emissive lighting", &modes.rtEmissive}}) {
        if (!asked) {
            continue;
        }
        if (!rt) {
            log.push_back(concat("remaster: ray-traced ", name, " unavailable (", why, "); Classic look"));
        } else {
            *target = true;
        }
    }
    if (settings.softShadows) {
        if (modes.rtShadows) {
            modes.softShadows = true;
        } else {
            log.push_back("remaster: soft shadows need ray-traced shadows (--rt-shadows with ray queries); hard edges");
        }
    }
    // Path tracing (lane rm-pt) replaces the raster lighting, so the hybrid features above would only be
    // overwritten: they are dropped while it runs. Caustics run with either.
    if (settings.pathTracing) {
        if (rt) {
            modes.pathTracing = true;
            modes.ptReference = settings.ptReference;
            if (modes.rtShadows || modes.rtReflections || modes.rtAo || modes.rtGi || modes.rtEmissive
                || modes.shadowMaps) {
                log.push_back("remaster: path tracing replaces the ray-traced shadows, reflections, AO, GI and emissive "
                              "light and "
                              "the shadow maps; those are off");
            }
            modes.rtShadows = modes.rtReflections = modes.rtAo = modes.rtGi = modes.rtEmissive = false;
            modes.shadowMaps = modes.softShadows = false;
        } else {
            log.push_back(concat("remaster: path tracing unavailable (", why, "); remaster frame with raster lighting"));
        }
    }
    if (settings.caustics) {
        if (rt) {
            modes.caustics = true;
        } else {
            log.push_back(concat("remaster: ray-traced caustics unavailable (", why, "); none"));
        }
    }
    if (modes.screenPasses() || modes.pathTracing) {
        if (settings.denoiser == "none") {
            modes.denoiser = "none";
        } else {
            if (settings.denoiser == "amd") {
                log.push_back("remaster: FSR Ray Regeneration and Radiance Caching are DX12-only in FSR SDK 2.4; "
                              "using the svgf denoiser and the engine's radiance cache");
            }
            modes.denoiser = "svgf";
        }
    }
    return modes;
}

// ---------------------------------------------------------------------------------------------
// Denoisers and the radiance cache
// ---------------------------------------------------------------------------------------------

namespace {

class PassThroughDenoiser final : public RemasterDenoiser {
public:
    const char* name() const override { return "none"; }
    bool create(VulkanRemaster&, std::string&) override { return true; }
    void resize(VulkanRemaster&) override {}
    void destroy(VulkanRemaster&) override {}
    void reset() override {}
    VkImageView denoise(VulkanRemaster&, VkCommandBuffer, std::uint32_t, RemasterSignal, VkImageView noisy) override
    {
        return noisy;
    }
};

// Temporal accumulation through world-position reprojection, then three a-trous passes
// (shaders/rt/dn_temporal.comp, dn_atrous.comp).
class SvgfDenoiser final : public RemasterDenoiser {
public:
    const char* name() const override { return "svgf"; }

    bool create(VulkanRemaster& owner, std::string& error) override
    {
        const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        layout_ = owner.createSetLayout({{sampled, 1}, {sampled, 1}, {sampled, 1}, {sampled, 1}, {sampled, 1},
                                         {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 1}},
                                        VK_SHADER_STAGE_COMPUTE_BIT);
        if (layout_ == VK_NULL_HANDLE) {
            error = "denoiser set layout failed";
            return false;
        }
        VkPushConstantRange push{VK_SHADER_STAGE_COMPUTE_BIT, 0, 16};
        const VkDescriptorSetLayout sets[2] = {owner.rtSetLayout(), layout_};
        VkPipelineLayoutCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
        info.setLayoutCount = 2;
        info.pSetLayouts = sets;
        info.pushConstantRangeCount = 1;
        info.pPushConstantRanges = &push;
        if (vkCreatePipelineLayout(owner.device(), &info, nullptr, &pipelineLayout_) != VK_SUCCESS) {
            error = "denoiser pipeline layout failed";
            return false;
        }
        if (!owner.createComputePipeline(kRmDenoiseTemporalCompSpv, sizeof(kRmDenoiseTemporalCompSpv), pipelineLayout_,
                                         temporal_, error)
            || !owner.createComputePipeline(kRmDenoiseAtrousCompSpv, sizeof(kRmDenoiseAtrousCompSpv), pipelineLayout_,
                                            atrous_, error)) {
            return false;
        }
        for (std::size_t index = 0; index < signals_.size(); ++index) {
            // Sets for the signals this denoiser serves: the path traced one or the others (see resize).
            if ((index == static_cast<std::size_t>(RemasterSignal::PathTraced)) != owner.modes().pathTracing) {
                continue;
            }
            for (VkDescriptorSet& set : signals_[index].sets) {
                set = owner.allocateSet(layout_);
                if (set == VK_NULL_HANDLE) {
                    error = "denoiser descriptor sets failed";
                    return false;
                }
            }
        }
        return true;
    }

    void resize(VulkanRemaster& owner) override
    {
        for (std::size_t index = 0; index < signals_.size(); ++index) {
            Signal& signal = signals_[index];
            for (auto* image : {&signal.history[0], &signal.history[1], &signal.temp[0], &signal.temp[1]}) {
                owner.destroyImage(*image);
                // The path traced signal's images exist only while the path tracer runs, the others as before.
                if ((index == static_cast<std::size_t>(RemasterSignal::PathTraced)) != owner.modes().pathTracing) {
                    continue;
                }
                std::string error;
                if (!owner.createImage(VK_FORMAT_R16G16B16A16_SFLOAT,
                                       VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
                                       *image, error)) {
                    logError(concat("remaster denoiser: ", error));
                }
            }
        }
        reset();
    }

    void destroy(VulkanRemaster& owner) override
    {
        for (auto& signal : signals_) {
            for (auto* image : {&signal.history[0], &signal.history[1], &signal.temp[0], &signal.temp[1]}) {
                owner.destroyImage(*image);
            }
        }
        const VkDevice device = owner.device();
        if (temporal_ != VK_NULL_HANDLE) {
            vkDestroyPipeline(device, temporal_, nullptr);
        }
        if (atrous_ != VK_NULL_HANDLE) {
            vkDestroyPipeline(device, atrous_, nullptr);
        }
        if (pipelineLayout_ != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device, pipelineLayout_, nullptr);
        }
        if (layout_ != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(device, layout_, nullptr);
        }
        temporal_ = atrous_ = VK_NULL_HANDLE;
        pipelineLayout_ = VK_NULL_HANDLE;
        layout_ = VK_NULL_HANDLE;
    }

    void reset() override
    {
        for (Signal& signal : signals_) {
            signal.reset = true;
        }
    }

    VkImageView denoise(VulkanRemaster& owner, VkCommandBuffer commandBuffer, std::uint32_t slot, RemasterSignal which,
                        VkImageView noisy) override
    {
        Signal& signal = signals_[static_cast<std::size_t>(which)];
        if (signal.history[0].view == VK_NULL_HANDLE || signal.temp[1].view == VK_NULL_HANDLE) {
            return noisy;
        }
        const std::uint32_t parity = static_cast<std::uint32_t>(owner.frameNumber() & 1u);
        const VulkanRemaster::Image& history = signal.history[parity];
        const VulkanRemaster::Image& previous = signal.history[parity ^ 1u];
        const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        const VkSampler sampler = owner.pointSampler();
        struct Push {
            std::uint32_t step;
            std::uint32_t channels;
            float maxHistory;
            std::uint32_t reset;
        } push{0u, which == RemasterSignal::Ao ? 1u : 3u,
               // The path tracer accumulates over time itself (motion vectors): the temporal pass only
               // copies, the a-trous passes filter.
               (which == RemasterSignal::Ao ? 24.0f : which == RemasterSignal::Gi ? 32.0f
                   : which == RemasterSignal::PathTraced ? 1.0f : 16.0f)
                   * (which == RemasterSignal::PathTraced ? 1.0f : static_cast<float>(owner.historyScale())),
               signal.reset ? 1u : 0u};
        const VkExtent2D extent = owner.extent();
        const std::uint32_t groupsX = (extent.width + 7u) / 8u;
        const std::uint32_t groupsY = (extent.height + 7u) / 8u;
        const VkDescriptorSet rtSet = owner.rtSet();
        const auto run = [&](VkPipeline pipeline, std::uint32_t setIndex, VkImageView input, VkImageView output) {
            const VkDescriptorSet set = signal.sets[slot * 4u + setIndex];
            owner.writeImage(set, 0, sampled, input, sampler);
            owner.writeImage(set, 1, sampled, previous.view, sampler);
            owner.writeImage(set, 2, sampled, owner.positionView(false), sampler);
            owner.writeImage(set, 3, sampled, owner.positionView(true), sampler);
            owner.writeImage(set, 4, sampled, owner.gbufferNormalView(), sampler);
            owner.writeImage(set, 5, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, output);
            vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
            const VkDescriptorSet sets[2] = {rtSet, set};
            vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pipelineLayout_, 0, 2, sets, 0, nullptr);
            vkCmdPushConstants(commandBuffer, pipelineLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), &push);
            vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
            owner.computeBarrier(commandBuffer);
        };
        run(temporal_, 0, noisy, history.view);
        VkImageView input = history.view;
        for (std::uint32_t i = 0; i < 3; ++i) {
            push.step = 1u << i;
            const VkImageView output = signal.temp[i & 1u].view;
            run(atrous_, 1u + i, input, output);
            input = output;
        }
        signal.reset = false;
        return input;
    }

private:
    struct Signal {
        VulkanRemaster::Image history[2];
        VulkanRemaster::Image temp[2];
        std::array<VkDescriptorSet, VulkanRemaster::kMaxSlots * 4> sets{};
        bool reset = true;
    };
    std::array<Signal, kRemasterSignals> signals_{};
    VkDescriptorSetLayout layout_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout_ = VK_NULL_HANDLE;
    VkPipeline temporal_ = VK_NULL_HANDLE;
    VkPipeline atrous_ = VK_NULL_HANDLE;
};

// shaders/rt/rt_cache.glsl: 2^18 cells of key, running sum and value.
class HashGridRadianceCache final : public RemasterRadianceCache {
public:
    static constexpr VkDeviceSize kEntries = 1u << 18u;

    const char* name() const override { return "hashgrid"; }

    bool create(VulkanRemaster& owner, std::string& error) override
    {
        const VkDeviceSize sizes[3] = {kEntries * 4u, kEntries * 16u, kEntries * 16u};
        for (int i = 0; i < 3; ++i) {
            if (!owner.createBuffer(sizes[i], VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                                    VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, buffers_[i], memory_[i], error)) {
                return false;
            }
            sizes_[i] = sizes[i];
        }
        layout_ = owner.createSetLayout({{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1},
                                         {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1},
                                         {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}},
                                        VK_SHADER_STAGE_COMPUTE_BIT);
        set_ = layout_ != VK_NULL_HANDLE ? owner.allocateSet(layout_) : VK_NULL_HANDLE;
        if (set_ == VK_NULL_HANDLE) {
            error = "radiance cache descriptor set failed";
            return false;
        }
        VkDescriptorBufferInfo infos[3];
        VkWriteDescriptorSet writes[3]{};
        for (std::uint32_t i = 0; i < 3; ++i) {
            infos[i] = {buffers_[i], 0, VK_WHOLE_SIZE};
            writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            writes[i].dstSet = set_;
            writes[i].dstBinding = i;
            writes[i].descriptorCount = 1;
            writes[i].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
            writes[i].pBufferInfo = &infos[i];
        }
        vkUpdateDescriptorSets(owner.device(), 3, writes, 0, nullptr);
        return true;
    }

    void destroy(VulkanRemaster& owner) override
    {
        for (int i = 0; i < 3; ++i) {
            if (buffers_[i] != VK_NULL_HANDLE) {
                vkDestroyBuffer(owner.device(), buffers_[i], nullptr);
            }
            if (memory_[i] != VK_NULL_HANDLE) {
                vkFreeMemory(owner.device(), memory_[i], nullptr);
            }
            buffers_[i] = VK_NULL_HANDLE;
            memory_[i] = VK_NULL_HANDLE;
        }
        if (layout_ != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(owner.device(), layout_, nullptr);
            layout_ = VK_NULL_HANDLE;
        }
    }

    void clear(VkCommandBuffer commandBuffer) override
    {
        for (int i = 0; i < 3; ++i) {
            vkCmdFillBuffer(commandBuffer, buffers_[i], 0, sizes_[i], 0u);
        }
        VkMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1,
                             &barrier, 0, nullptr, 0, nullptr);
    }

    VkDescriptorSetLayout setLayout() const override { return layout_; }
    VkDescriptorSet set() const override { return set_; }
    std::uint32_t entries() const override { return static_cast<std::uint32_t>(kEntries); }

private:
    VkBuffer buffers_[3] = {VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE};
    VkDeviceMemory memory_[3] = {VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE};
    VkDeviceSize sizes_[3] = {0, 0, 0};
    VkDescriptorSetLayout layout_ = VK_NULL_HANDLE;
    VkDescriptorSet set_ = VK_NULL_HANDLE;
};

} // namespace

std::unique_ptr<RemasterDenoiser> createRemasterDenoiser(const std::string& name)
{
    if (name == "svgf") {
        return std::make_unique<SvgfDenoiser>();
    }
    return std::make_unique<PassThroughDenoiser>();
}

// ---------------------------------------------------------------------------------------------
// VulkanRemaster: setup
// ---------------------------------------------------------------------------------------------

VulkanRemaster::VulkanRemaster() = default;

VulkanRemaster::~VulkanRemaster() { shutdown(); }

bool VulkanRemaster::createBuffer(VkDeviceSize size, VkBufferUsageFlags usage, VkMemoryPropertyFlags properties,
                                  VkBuffer& buffer, VkDeviceMemory& memory, std::string& error)
{
    VkBufferCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    info.size = std::max<VkDeviceSize>(size, 16);
    info.usage = usage;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &info, nullptr, &buffer) != VK_SUCCESS) {
        error = "vkCreateBuffer failed (remaster)";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetBufferMemoryRequirements(device_, buffer, &requirements);
    std::uint32_t type = UINT32_MAX;
    for (std::uint32_t i = 0; i < memoryProperties_.memoryTypeCount; ++i) {
        if ((requirements.memoryTypeBits & (1u << i)) != 0
            && (memoryProperties_.memoryTypes[i].propertyFlags & properties) == properties) {
            type = i;
            break;
        }
    }
    if (type == UINT32_MAX) {
        error = "no memory type for a remaster buffer";
        vkDestroyBuffer(device_, buffer, nullptr);
        buffer = VK_NULL_HANDLE;
        return false;
    }
    VkMemoryAllocateFlagsInfo flags{};
    flags.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO;
    flags.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT;
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.pNext = (usage & VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT) != 0 ? &flags : nullptr;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = type;
    if (vkAllocateMemory(device_, &allocate, nullptr, &memory) != VK_SUCCESS) {
        error = "vkAllocateMemory failed (remaster)";
        vkDestroyBuffer(device_, buffer, nullptr);
        buffer = VK_NULL_HANDLE;
        return false;
    }
    vkBindBufferMemory(device_, buffer, memory, 0);
    return true;
}

bool VulkanRemaster::createImage(VkFormat format, VkImageUsageFlags usage, VkImageAspectFlags aspect, Image& out,
                                 std::string& error)
{
    out.format = format;
    if (extent_.width == 0 || extent_.height == 0) {
        return true;
    }
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.extent = {extent_.width, extent_.height, 1};
    info.mipLevels = 1;
    info.arrayLayers = 1;
    info.format = format;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    info.usage = usage;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &info, nullptr, &out.image) != VK_SUCCESS) {
        error = "vkCreateImage failed (remaster)";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, out.image, &requirements);
    std::uint32_t type = UINT32_MAX;
    for (std::uint32_t i = 0; i < memoryProperties_.memoryTypeCount; ++i) {
        if ((requirements.memoryTypeBits & (1u << i)) != 0
            && (memoryProperties_.memoryTypes[i].propertyFlags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0) {
            type = i;
            break;
        }
    }
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = type;
    if (type == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &out.memory) != VK_SUCCESS) {
        error = "vkAllocateMemory failed (remaster image)";
        return false;
    }
    vkBindImageMemory(device_, out.image, out.memory, 0);
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = out.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_2D;
    view.format = format;
    view.subresourceRange = {aspect, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &view, nullptr, &out.view) != VK_SUCCESS) {
        error = "vkCreateImageView failed (remaster)";
        return false;
    }
    // Every remaster image lives in GENERAL (attachments, storage and sampling alike).
    VkCommandBufferAllocateInfo commandInfo{};
    commandInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    commandInfo.commandPool = commandPool_;
    commandInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    commandInfo.commandBufferCount = 1;
    VkCommandBuffer command = VK_NULL_HANDLE;
    if (vkAllocateCommandBuffers(device_, &commandInfo, &command) != VK_SUCCESS) {
        error = "vkAllocateCommandBuffers failed (remaster)";
        return false;
    }
    VkCommandBufferBeginInfo begin{};
    begin.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    vkBeginCommandBuffer(command, &begin);
    const VkImageMemoryBarrier barrier = toGeneral(out.image, aspect, 1);
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, nullptr,
                         0, nullptr, 1, &barrier);
    vkEndCommandBuffer(command);
    VkSubmitInfo submit{};
    submit.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
    submit.commandBufferCount = 1;
    submit.pCommandBuffers = &command;
    vkQueueSubmit(queue_, 1, &submit, VK_NULL_HANDLE);
    gpuQueueIdle(device_, queue_, "vkQueueWaitIdle (remaster createImage)");
    vkFreeCommandBuffers(device_, commandPool_, 1, &command);
    return true;
}

void VulkanRemaster::destroyImage(Image& image)
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (image.view != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, image.view, nullptr);
    }
    if (image.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, image.image, nullptr);
    }
    if (image.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, image.memory, nullptr);
    }
    const VkFormat format = image.format;
    image = Image{};
    image.format = format;
}

VkShaderModule VulkanRemaster::shaderModule(const std::uint32_t* code, std::size_t bytes)
{
    VkShaderModuleCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    info.codeSize = bytes;
    info.pCode = code;
    VkShaderModule module = VK_NULL_HANDLE;
    vkCreateShaderModule(device_, &info, nullptr, &module);
    return module;
}

bool VulkanRemaster::createComputePipeline(const std::uint32_t* code, std::size_t bytes, VkPipelineLayout layout,
                                           VkPipeline& out, std::string& error)
{
    const VkShaderModule module = shaderModule(code, bytes);
    if (module == VK_NULL_HANDLE) {
        error = "remaster compute shader module failed";
        return false;
    }
    VkComputePipelineCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
    info.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    info.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    info.stage.module = module;
    info.stage.pName = "main";
    info.layout = layout;
    const VkResult result = vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &out);
    vkDestroyShaderModule(device_, module, nullptr);
    if (result != VK_SUCCESS) {
        error = concat("remaster compute pipeline failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

VkDescriptorSetLayout VulkanRemaster::createSetLayout(
    const std::vector<std::pair<VkDescriptorType, std::uint32_t>>& bindings, VkShaderStageFlags stages)
{
    std::vector<VkDescriptorSetLayoutBinding> list(bindings.size());
    for (std::size_t i = 0; i < bindings.size(); ++i) {
        list[i].binding = static_cast<std::uint32_t>(i);
        list[i].descriptorType = bindings[i].first;
        list[i].descriptorCount = bindings[i].second;
        list[i].stageFlags = stages;
    }
    VkDescriptorSetLayoutCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    info.bindingCount = static_cast<std::uint32_t>(list.size());
    info.pBindings = list.data();
    VkDescriptorSetLayout layout = VK_NULL_HANDLE;
    vkCreateDescriptorSetLayout(device_, &info, nullptr, &layout);
    return layout;
}

VkDescriptorSet VulkanRemaster::allocateSet(VkDescriptorSetLayout layout)
{
    VkDescriptorSetAllocateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    info.descriptorPool = pool_;
    info.descriptorSetCount = 1;
    info.pSetLayouts = &layout;
    VkDescriptorSet set = VK_NULL_HANDLE;
    if (vkAllocateDescriptorSets(device_, &info, &set) != VK_SUCCESS) {
        return VK_NULL_HANDLE;
    }
    return set;
}

void VulkanRemaster::writeImage(VkDescriptorSet set, std::uint32_t binding, VkDescriptorType type, VkImageView view,
                                VkSampler sampler)
{
    if (set == VK_NULL_HANDLE || view == VK_NULL_HANDLE) {
        return;
    }
    VkDescriptorImageInfo image{};
    image.imageView = view;
    image.imageLayout = VK_IMAGE_LAYOUT_GENERAL;
    image.sampler = sampler;
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = set;
    write.dstBinding = binding;
    write.descriptorCount = 1;
    write.descriptorType = type;
    write.pImageInfo = &image;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
}

VkDescriptorSet VulkanRemaster::rtSet() const { return slotData_[slot_].rtSet; }

VkDescriptorSet VulkanRemaster::sceneSet() const
{
    return modes_.tracedScene() ? slotData_[slot_].tracedSceneSet : slotData_[slot_].smSet;
}

VkImageView VulkanRemaster::gbufferNormalView() const
{
    // While the path tracer runs, the denoiser filters its signal with its own G-buffer.
    if (pathTracer_ && modes_.pathTracing) {
        return pathTracer_->normalView();
    }
    return gNormal_.view;
}

VkImageView VulkanRemaster::positionView(bool previous) const
{
    if (pathTracer_ && modes_.pathTracing) {
        return pathTracer_->positionView(previous);
    }
    const std::size_t parity = static_cast<std::size_t>(frameNumber_ & 1u);
    return positions_[previous ? parity ^ 1u : parity].view;
}

void VulkanRemaster::computeBarrier(VkCommandBuffer commandBuffer) const
{
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, 0, 1, &barrier,
                         0, nullptr, 0, nullptr);
}

VkDeviceAddress VulkanRemaster::bufferAddress(VkBuffer buffer) const
{
    VkBufferDeviceAddressInfo info{};
    info.sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO;
    info.buffer = buffer;
    return vkGetBufferDeviceAddress(device_, &info);
}

bool VulkanRemaster::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkQueue queue,
                                VkCommandPool commandPool, const std::array<VkFormat, 3>& sceneFormats,
                                VkFormat depthFormat, const RemasterModes& modes, const RayTracingSettings& settings,
                                std::uint32_t framesInFlight, VkPipelineLayout remasterLayout,
                                const std::vector<char>& remasterVertexSpv, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    queue_ = queue;
    commandPool_ = commandPool;
    sceneFormats_ = sceneFormats;
    depthFormat_ = depthFormat;
    modes_ = modes;
    settings_ = settings;
    slots_ = std::min<std::uint32_t>(std::max<std::uint32_t>(framesInFlight, 1u), kMaxSlots);
    remasterLayout_ = remasterLayout;
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memoryProperties_);

    VkPhysicalDeviceAccelerationStructurePropertiesKHR accel{};
    accel.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_PROPERTIES_KHR;
    VkPhysicalDeviceVulkan12Properties properties12{};
    properties12.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_PROPERTIES;
    properties12.pNext = modes_.rayTracing() ? &accel : nullptr;
    VkPhysicalDeviceProperties2 properties{};
    properties.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
    properties.pNext = &properties12;
    vkGetPhysicalDeviceProperties2(physicalDevice_, &properties);
    timestampPeriod_ = properties.properties.limits.timestampPeriod;
    if (modes_.rayTracing()) {
        scratchAlignment_ = std::max<VkDeviceSize>(accel.minAccelerationStructureScratchOffsetAlignment, 1);
        textureCapacity_ = std::min<std::uint32_t>(
            {4096u, properties12.maxDescriptorSetUpdateAfterBindSampledImages,
             properties.properties.limits.maxDescriptorSetSampledImages > 64
                 ? properties.properties.limits.maxDescriptorSetSampledImages - 64
                 : 0u,
             properties.properties.limits.maxPerStageDescriptorSampledImages > 64
                 ? properties.properties.limits.maxPerStageDescriptorSampledImages - 64
                 : 0u});
        if (textureCapacity_ < 256) {
            error = concat("too few sampled images per set for ray tracing (", textureCapacity_, ")");
            return false;
        }
    }

    const std::uint32_t textureDescriptors = textureCapacity_ * slots_ + 512u;
    const VkDescriptorPoolSize sizes[] = {
        {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, textureDescriptors},
        {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 160}, // + the reflection denoiser's (8 per slot)
        {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 64},
        {VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 24},
        {VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 8},
    };
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 112;
    poolInfo.poolSizeCount = modes_.rayTracing() ? 5u : 4u;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "remaster descriptor pool failed";
        return false;
    }

    VkSamplerCreateInfo sampler{};
    sampler.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    sampler.magFilter = VK_FILTER_NEAREST;
    sampler.minFilter = VK_FILTER_NEAREST;
    sampler.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sampler.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sampler.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sampler.maxLod = 0.0f;
    if (vkCreateSampler(device_, &sampler, nullptr, &pointSampler_) != VK_SUCCESS) {
        error = "remaster sampler failed";
        return false;
    }
    sampler.magFilter = VK_FILTER_LINEAR;
    sampler.minFilter = VK_FILTER_LINEAR;
    if (vkCreateSampler(device_, &sampler, nullptr, &cubeSampler_) != VK_SUCCESS) {
        error = "remaster sampler failed";
        return false;
    }

    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        SlotResources& data = slotData_[slot];
        if (!createBuffer(sizeof(FrameBlock), VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, data.frameBuffer,
                          data.frameMemory, error)) {
            return false;
        }
        vkMapMemory(device_, data.frameMemory, 0, VK_WHOLE_SIZE, 0, &data.frameMapped);
        std::memset(data.frameMapped, 0, sizeof(FrameBlock));
        // The traced passes' ray counter (rt_traced.glsl reserveRay): zeroed at each frame's start.
        if (modes_.rtShadows || modes_.rtReflections) {
            if (!createBuffer(16, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
                                  | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                              VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, data.rayCounterBuffer, data.rayCounterMemory, error)) {
                return false;
            }
            data.rayCounterAddress = bufferAddress(data.rayCounterBuffer);
        }
    }

    if (!createSetLayouts(error)) {
        return false;
    }
    if (!remasterVertexSpv.empty()) {
        sceneVertex_ = shaderModule(reinterpret_cast<const std::uint32_t*>(remasterVertexSpv.data()),
                                    remasterVertexSpv.size());
    }
    if (modes_.shadowMaps && !createShadowMapResources(error)) {
        return false;
    }
    if (modes_.gbuffer() && !createScreenResources(error)) {
        return false;
    }
    if (modes_.midScene()) {
        includeTransmissive_ = true;
        pathTracer_ = std::make_unique<VulkanPathTracer>();
        if (!pathTracer_->create(*this, error)) {
            return false;
        }
    }
    if (modes_.rtGi) {
        VkQueryPoolCreateInfo query{};
        query.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        query.queryType = VK_QUERY_TYPE_TIMESTAMP;
        query.queryCount = 2u * kMaxSlots;
        if (vkCreateQueryPool(device_, &query, nullptr, &giQueryPool_) != VK_SUCCESS) {
            giQueryPool_ = VK_NULL_HANDLE;
        }
    }
    if (modes_.stats) {
        VkQueryPoolCreateInfo query{};
        query.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        query.queryType = VK_QUERY_TYPE_TIMESTAMP;
        query.queryCount = kStampCount * kMaxSlots;
        if (vkCreateQueryPool(device_, &query, nullptr, &queryPool_) != VK_SUCCESS) {
            queryPool_ = VK_NULL_HANDLE;
        }
    }
    ready_ = true;
    logInfo(concat("remaster: ", modes_.describe(), modes_.rayTracing() ? concat(" textures<=", textureCapacity_) : "",
                   modes_.stats ? " stats=on" : ""));
    return true;
}

bool VulkanRemaster::createSetLayouts(std::string& error)
{
    const VkShaderStageFlags stages = VK_SHADER_STAGE_FRAGMENT_BIT | VK_SHADER_STAGE_COMPUTE_BIT;
    if (modes_.rayTracing()) {
        // 0 TLAS, 1 frame block, 2 geometry records, 3 lights[], 4 emissive[], 5 textures[] (variable: last).
        VkDescriptorSetLayoutBinding bindings[6]{};
        bindings[0] = {0, VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 1, stages, nullptr};
        bindings[1] = {1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1, stages, nullptr};
        bindings[2] = {2, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, stages, nullptr};
        bindings[3] = {3, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, stages, nullptr};
        bindings[4] = {4, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, stages, nullptr};
        bindings[5] = {5, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, textureCapacity_, stages, nullptr};
        const VkDescriptorBindingFlags flags[6] = {0, 0, 0, 0, 0,
                                                   VK_DESCRIPTOR_BINDING_PARTIALLY_BOUND_BIT
                                                       | VK_DESCRIPTOR_BINDING_VARIABLE_DESCRIPTOR_COUNT_BIT};
        VkDescriptorSetLayoutBindingFlagsCreateInfo flagInfo{};
        flagInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_BINDING_FLAGS_CREATE_INFO;
        flagInfo.bindingCount = 6;
        flagInfo.pBindingFlags = flags;
        VkDescriptorSetLayoutCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        info.pNext = &flagInfo;
        info.bindingCount = 6;
        info.pBindings = bindings;
        if (vkCreateDescriptorSetLayout(device_, &info, nullptr, &rtSetLayout_) != VK_SUCCESS) {
            error = "ray tracing set layout failed";
            return false;
        }
        for (std::uint32_t slot = 0; slot < slots_; ++slot) {
            VkDescriptorSetVariableDescriptorCountAllocateInfo variable{};
            variable.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_VARIABLE_DESCRIPTOR_COUNT_ALLOCATE_INFO;
            variable.descriptorSetCount = 1;
            variable.pDescriptorCounts = &textureCapacity_;
            VkDescriptorSetAllocateInfo allocate{};
            allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
            allocate.pNext = &variable;
            allocate.descriptorPool = pool_;
            allocate.descriptorSetCount = 1;
            allocate.pSetLayouts = &rtSetLayout_;
            if (vkAllocateDescriptorSets(device_, &allocate, &slotData_[slot].rtSet) != VK_SUCCESS) {
                error = "ray tracing descriptor set failed";
                return false;
            }
        }
    }
    if (modes_.shadowMaps) {
        VkDescriptorSetLayoutBinding bindings[2]{};
        bindings[0] = {1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        bindings[1] = {4, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        VkDescriptorSetLayoutCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        info.bindingCount = 2;
        info.pBindings = bindings;
        if (vkCreateDescriptorSetLayout(device_, &info, nullptr, &smSetLayout_) != VK_SUCCESS) {
            error = "shadow map set layout failed";
            return false;
        }
        for (std::uint32_t slot = 0; slot < slots_; ++slot) {
            slotData_[slot].smSet = allocateSet(smSetLayout_);
            if (slotData_[slot].smSet == VK_NULL_HANDLE) {
                error = "shadow map descriptor set failed";
                return false;
            }
            VkDescriptorBufferInfo frame{slotData_[slot].frameBuffer, 0, sizeof(FrameBlock)};
            VkWriteDescriptorSet write{};
            write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            write.dstSet = slotData_[slot].smSet;
            write.dstBinding = 1;
            write.descriptorCount = 1;
            write.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
            write.pBufferInfo = &frame;
            vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        }
    }
    return true;
}

bool VulkanRemaster::createScreenResources(std::string& error)
{
    // The G-buffer serves both; the traced scene passes need nothing else of the screen passes.
    if (modes_.tracedScene() && !createTracedResources(error)) {
        return false;
    }
    if (!modes_.screenPasses()) {
        if (!createGBufferPipeline(error)) {
            return false;
        }
        screenLayoutsReady_ = true;
        return true;
    }
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    screenSetLayout_ = createSetLayout({{sampled, 1}, {sampled, 1}, {sampled, 1}, {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 1},
                                        {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 1}},
                                       VK_SHADER_STAGE_COMPUTE_BIT);
    compositeSetLayout_ = createSetLayout({{sampled, 1}, {sampled, 1}, {sampled, 1}, {sampled, 1}, {sampled, 1}},
                                          VK_SHADER_STAGE_FRAGMENT_BIT);
    if (screenSetLayout_ == VK_NULL_HANDLE || compositeSetLayout_ == VK_NULL_HANDLE) {
        error = "remaster screen set layouts failed";
        return false;
    }
    cache_ = std::make_unique<HashGridRadianceCache>();
    if (!cache_->create(*this, error)) {
        return false;
    }
    // The GI pass's set 3: the light its rays bounce (GiLightBlock), one host-visible block per frame slot.
    giLightSetLayout_ = createSetLayout({{VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1}}, VK_SHADER_STAGE_COMPUTE_BIT);
    if (giLightSetLayout_ == VK_NULL_HANDLE) {
        error = "remaster GI light set layout failed";
        return false;
    }
    VkPushConstantRange push{VK_SHADER_STAGE_COMPUTE_BIT, 0, 16};
    const VkDescriptorSetLayout sets[4] = {rtSetLayout_, screenSetLayout_, cache_->setLayout(), giLightSetLayout_};
    VkPipelineLayoutCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    info.setLayoutCount = 2;
    info.pSetLayouts = sets;
    info.pushConstantRangeCount = 1;
    info.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &info, nullptr, &screenLayout_) != VK_SUCCESS) {
        error = "remaster AO layout failed";
        return false;
    }
    info.setLayoutCount = 4;
    if (vkCreatePipelineLayout(device_, &info, nullptr, &giLayout_) != VK_SUCCESS) {
        error = "remaster GI layout failed";
        return false;
    }
    if ((modes_.rtAo && !createComputePipeline(kRmAoCompSpv, sizeof(kRmAoCompSpv), screenLayout_, aoPipeline_, error))
        || (modes_.rtGi && !createComputePipeline(kRmGiCompSpv, sizeof(kRmGiCompSpv), giLayout_, giPipeline_, error))
        || (modes_.rtGi
            && !createComputePipeline(kRmGiPoolCompSpv, sizeof(kRmGiPoolCompSpv), giLayout_, giPoolPipeline_, error))
        || (modes_.rtGi
            && !createComputePipeline(kRmCacheResolveCompSpv, sizeof(kRmCacheResolveCompSpv), giLayout_,
                                      cacheResolvePipeline_, error))) {
        return false;
    }
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        slotData_[slot].aoSet = allocateSet(screenSetLayout_);
        slotData_[slot].giSet = allocateSet(screenSetLayout_);
        SlotResources& data = slotData_[slot];
        data.giLightSet = allocateSet(giLightSetLayout_);
        if (data.giLightSet == VK_NULL_HANDLE
            || !createBuffer(sizeof(GiLightBlock), VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
                             VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                             data.giLightBuffer, data.giLightMemory, error)
            || vkMapMemory(device_, data.giLightMemory, 0, VK_WHOLE_SIZE, 0, &data.giLightMapped) != VK_SUCCESS) {
            if (error.empty()) {
                error = "remaster GI light block failed";
            }
            return false;
        }
        std::memset(data.giLightMapped, 0, sizeof(GiLightBlock));
        const VkDescriptorBufferInfo giLightInfo{data.giLightBuffer, 0, sizeof(GiLightBlock)};
        VkWriteDescriptorSet giLightWrite{};
        giLightWrite.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        giLightWrite.dstSet = data.giLightSet;
        giLightWrite.dstBinding = 0;
        giLightWrite.descriptorCount = 1;
        giLightWrite.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        giLightWrite.pBufferInfo = &giLightInfo;
        vkUpdateDescriptorSets(device_, 1, &giLightWrite, 0, nullptr);
        slotData_[slot].emissiveSet = allocateSet(screenSetLayout_);
        slotData_[slot].compositeSet = allocateSet(compositeSetLayout_);
        if (slotData_[slot].aoSet == VK_NULL_HANDLE || slotData_[slot].giSet == VK_NULL_HANDLE
            || slotData_[slot].emissiveSet == VK_NULL_HANDLE || slotData_[slot].compositeSet == VK_NULL_HANDLE) {
            error = "remaster screen descriptor sets failed";
            return false;
        }
    }

    if (modes_.rtEmissive && !createEmissiveResources(error)) {
        return false;
    }

    // G-buffer pipeline: rm-frame's remaster layout and vertex shader, two colour targets, its own depth.
    if (!createGBufferPipeline(error)) {
        return false;
    }

    if (!createCompositePipelines(error)) {
        return false;
    }

    if (modes_.denoiser == "svgf") {
        denoiser_ = std::make_unique<SvgfDenoiser>();
    } else {
        denoiser_ = std::make_unique<PassThroughDenoiser>();
    }
    if (!denoiser_->create(*this, error)) {
        return false;
    }
    screenLayoutsReady_ = true;
    return true;
}

// Composite inside the scene pass, after the solid surfaces: colour = colour x AO, then + GI, as two
// full-screen draws (multiply, add) on the HDR colour target; the motion and reactive targets are left alone.
// Emissive lighting (shaders/rt/rt_emissive.comp): the rt set, a screen set, and the reservoirs.
bool VulkanRemaster::createEmissiveResources(std::string& error)
{
    reservoirSetLayout_ = createSetLayout({{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1},
                                           {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1},
                                           {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1}},
                                          VK_SHADER_STAGE_COMPUTE_BIT);
    if (reservoirSetLayout_ == VK_NULL_HANDLE) {
        error = "remaster reservoir set layout failed";
        return false;
    }
    VkPushConstantRange push{VK_SHADER_STAGE_COMPUTE_BIT, 0, 16};
    const VkDescriptorSetLayout sets[3] = {rtSetLayout_, screenSetLayout_, reservoirSetLayout_};
    VkPipelineLayoutCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    info.setLayoutCount = 3;
    info.pSetLayouts = sets;
    info.pushConstantRangeCount = 1;
    info.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &info, nullptr, &emissiveLayout_) != VK_SUCCESS) {
        error = "remaster emissive layout failed";
        return false;
    }
    if (!createComputePipeline(kRmEmissiveCompSpv, sizeof(kRmEmissiveCompSpv), emissiveLayout_, emissivePipeline_,
                               error)) {
        return false;
    }
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        for (VkDescriptorSet& set : slotData_[slot].reservoirSets) {
            set = allocateSet(reservoirSetLayout_);
            if (set == VK_NULL_HANDLE) {
                error = "remaster reservoir descriptor sets failed";
                return false;
            }
        }
    }
    return true;
}

bool VulkanRemaster::createCompositePipelines(std::string& error)
{
    VkPushConstantRange compositePush{VK_SHADER_STAGE_FRAGMENT_BIT, 0, 32};
    VkPipelineLayoutCreateInfo compositeInfo{};
    compositeInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    compositeInfo.setLayoutCount = 1;
    compositeInfo.pSetLayouts = &compositeSetLayout_;
    compositeInfo.pushConstantRangeCount = 1;
    compositeInfo.pPushConstantRanges = &compositePush;
    if (vkCreatePipelineLayout(device_, &compositeInfo, nullptr, &compositeLayout_) != VK_SUCCESS) {
        error = "remaster composite layout failed";
        return false;
    }
    const VkShaderModule vertex = shaderModule(kRmCompositeVertSpv, sizeof(kRmCompositeVertSpv));
    const VkShaderModule fragment = shaderModule(kRmCompositeFragSpv, sizeof(kRmCompositeFragSpv));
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
    rendering.pColorAttachmentFormats = sceneFormats_.data();
    rendering.depthAttachmentFormat = depthFormat_;
    rendering.stencilAttachmentFormat = depthFormat_;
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
    attachments[0].srcColorBlendFactor = VK_BLEND_FACTOR_ZERO;
    attachments[0].dstColorBlendFactor = VK_BLEND_FACTOR_SRC_COLOR;
    VkResult result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &pipeline, nullptr, &compositeScale_);
    if (result == VK_SUCCESS) {
        attachments[0].srcColorBlendFactor = VK_BLEND_FACTOR_ONE;
        attachments[0].dstColorBlendFactor = VK_BLEND_FACTOR_ONE;
        result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &pipeline, nullptr, &compositeAdd_);
    }
    vkDestroyShaderModule(device_, vertex, nullptr);
    vkDestroyShaderModule(device_, fragment, nullptr);
    if (result != VK_SUCCESS) {
        error = concat("remaster composite pipelines failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

bool VulkanRemaster::createGBufferPipeline(std::string& error)
{
    const VkShaderModule vertex = sceneVertex_;
    // With the traced scene passes, the RM_TRACED build: two more targets (gShade_, gGeometry_).
    const bool traced = modes_.tracedScene();
    const VkShaderModule fragment = traced ? shaderModule(kRmGBufferTracedFragSpv, sizeof(kRmGBufferTracedFragSpv))
                                           : shaderModule(kRmGBufferFragSpv, sizeof(kRmGBufferFragSpv));
    if (vertex == VK_NULL_HANDLE || fragment == VK_NULL_HANDLE) {
        error = "G-buffer shader modules failed";
        return false;
    }
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1] = stages[0];
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    // rm-frame's remaster vertex layout (scene_rm.vert): binding 1 is the previous position (stride dynamic).
    const VkVertexInputBindingDescription bindings[2] = {{0, sizeof(kotor::SceneVertex), VK_VERTEX_INPUT_RATE_VERTEX},
                                                         {1, 3u * sizeof(float), VK_VERTEX_INPUT_RATE_VERTEX}};
    VkVertexInputAttributeDescription attributes[6]{};
    attributes[0] = {0, 0, VK_FORMAT_R32G32B32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, position))};
    attributes[1] = {1, 0, VK_FORMAT_R32G32B32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, normal))};
    attributes[2] = {2, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv))};
    attributes[3] = {3, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv1))};
    attributes[4] = {4, 0, VK_FORMAT_R32G32B32A32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, selfIllum))};
    attributes[5] = {5, 1, VK_FORMAT_R32G32B32_SFLOAT, 0};
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInput.vertexBindingDescriptionCount = 2;
    vertexInput.pVertexBindingDescriptions = bindings;
    vertexInput.vertexAttributeDescriptionCount = 6;
    vertexInput.pVertexAttributeDescriptions = attributes;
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
    raster.cullMode = VK_CULL_MODE_BACK_BIT;
    raster.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    depth.depthTestEnable = VK_TRUE;
    depth.depthWriteEnable = VK_TRUE;
    depth.depthCompareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
    const std::uint32_t colourCount = traced ? 4u : 2u;
    VkPipelineColorBlendAttachmentState attachments[4]{};
    for (auto& attachment : attachments) {
        attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT
            | VK_COLOR_COMPONENT_A_BIT;
    }
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = colourCount;
    blend.pAttachments = attachments;
    const VkDynamicState dynamicStates[6] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR,
                                             VK_DYNAMIC_STATE_CULL_MODE, VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE,
                                             VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE,
                                             VK_DYNAMIC_STATE_VERTEX_INPUT_BINDING_STRIDE};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 6;
    dynamic.pDynamicStates = dynamicStates;
    VkFormat colours[4] = {kGBufferFormats[0], kGBufferFormats[1], kGBufferFormats[2], kGBufferFormats[3]};
    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = colourCount;
    rendering.pColorAttachmentFormats = colours;
    rendering.depthAttachmentFormat = VK_FORMAT_D32_SFLOAT;
    VkGraphicsPipelineCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    info.pNext = &rendering;
    info.stageCount = 2;
    info.pStages = stages;
    info.pVertexInputState = &vertexInput;
    info.pInputAssemblyState = &inputAssembly;
    info.pViewportState = &viewport;
    info.pRasterizationState = &raster;
    info.pMultisampleState = &multisample;
    info.pDepthStencilState = &depth;
    info.pColorBlendState = &blend;
    info.pDynamicState = &dynamic;
    info.layout = remasterLayout_;
    VkResult result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &gbufferPipeline_);
    vkDestroyShaderModule(device_, fragment, nullptr);
    if (result == VK_SUCCESS && traced && modes_.rtReflections) {
        // The mirror layer (beginMirror): the RM_MIRROR build, the shade and geometry targets only.
        const VkShaderModule mirror = shaderModule(kRmGBufferMirrorFragSpv, sizeof(kRmGBufferMirrorFragSpv));
        if (mirror == VK_NULL_HANDLE) {
            error = "mirror layer shader module failed";
            return false;
        }
        stages[1].module = mirror;
        colours[0] = kGBufferFormats[2];
        colours[1] = kGBufferFormats[3];
        rendering.colorAttachmentCount = 2;
        blend.attachmentCount = 2;
        result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &mirrorPipeline_);
        vkDestroyShaderModule(device_, mirror, nullptr);
    }
    if (result != VK_SUCCESS) {
        error = concat("G-buffer pipeline failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

// The traced scene passes (docs/remaster/raytracing.md "Rays from compute"): rt_shadows.comp and
// rt_reflections.comp trace from the G-buffer; the scene variant (scene_rt.frag RM_TRACED) reads their targets.
bool VulkanRemaster::createTracedResources(std::string& error)
{
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const VkDescriptorType storage = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
    // Set 1 of the passes: 0 G-buffer depth, 1 shade normal, 2 geometry normal, 3 shadow target, 4 reflection
    // target, 5-7 the mirror layer's depth, shade and geometry, 8 the reflection denoiser's surface image.
    tracedSetLayout_ = createSetLayout({{sampled, 1}, {sampled, 1}, {sampled, 1}, {storage, 1}, {storage, 1},
                                        {sampled, 1}, {sampled, 1}, {sampled, 1}, {storage, 1}},
                                       VK_SHADER_STAGE_COMPUTE_BIT);
    // Set 5 of the scene variant: 1 frame block, 6 shadow target, 7 reflection target, 8 G-buffer depth, 9 the
    // mirror layer's depth.
    const VkShaderStageFlags fragment = VK_SHADER_STAGE_FRAGMENT_BIT;
    const VkDescriptorSetLayoutBinding bindings[5] = {{1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1, fragment, nullptr},
                                                      {6, sampled, 1, fragment, nullptr},
                                                      {7, sampled, 1, fragment, nullptr},
                                                      {8, sampled, 1, fragment, nullptr},
                                                      {9, sampled, 1, fragment, nullptr}};
    VkDescriptorSetLayoutCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    info.bindingCount = 5;
    info.pBindings = bindings;
    if (tracedSetLayout_ == VK_NULL_HANDLE
        || vkCreateDescriptorSetLayout(device_, &info, nullptr, &tracedSceneSetLayout_) != VK_SUCCESS) {
        error = "traced scene set layouts failed";
        return false;
    }
    VkPushConstantRange push{VK_SHADER_STAGE_COMPUTE_BIT, 0, kComputePushBytes};
    const VkDescriptorSetLayout sets[2] = {rtSetLayout_, tracedSetLayout_};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 2;
    layoutInfo.pSetLayouts = sets;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &tracedLayout_) != VK_SUCCESS) {
        error = "traced scene pass layout failed";
        return false;
    }
    if ((modes_.rtShadows
         && !createComputePipeline(kRmShadowsCompSpv, sizeof(kRmShadowsCompSpv), tracedLayout_, shadowsPipeline_, error))
        || (modes_.rtReflections
            && !createComputePipeline(kRmReflectionsCompSpv, sizeof(kRmReflectionsCompSpv), tracedLayout_,
                                      reflectionsPipeline_, error))) {
        return false;
    }
    if (modes_.rtReflections) {
        // The reflection denoiser (rt_refl_denoise.glsl): 0 input signal, 1 surface, 2 history, 3 last surface,
        // 4 G-buffer shade, 5 mirror layer shade, 6 output signal, 7 the reflection target.
        reflectionDenoiseSetLayout_ = createSetLayout({{sampled, 1}, {sampled, 1}, {sampled, 1}, {sampled, 1},
                                                       {sampled, 1}, {sampled, 1}, {storage, 1}, {storage, 1}},
                                                      VK_SHADER_STAGE_COMPUTE_BIT);
        const VkDescriptorSetLayout denoiseSets[2] = {rtSetLayout_, reflectionDenoiseSetLayout_};
        layoutInfo.pSetLayouts = denoiseSets;
        if (reflectionDenoiseSetLayout_ == VK_NULL_HANDLE
            || vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &reflectionDenoiseLayout_) != VK_SUCCESS) {
            error = "reflection denoiser layout failed";
            return false;
        }
        if (!createComputePipeline(kRmReflTemporalCompSpv, sizeof(kRmReflTemporalCompSpv), reflectionDenoiseLayout_,
                                   reflectionTemporalPipeline_, error)
            || !createComputePipeline(kRmReflAtrousCompSpv, sizeof(kRmReflAtrousCompSpv), reflectionDenoiseLayout_,
                                      reflectionAtrousPipeline_, error)) {
            return false;
        }
    }
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        SlotResources& data = slotData_[slot];
        data.tracedSet = allocateSet(tracedSetLayout_);
        data.tracedSceneSet = allocateSet(tracedSceneSetLayout_);
        if (data.tracedSet == VK_NULL_HANDLE || data.tracedSceneSet == VK_NULL_HANDLE) {
            error = "traced scene descriptor sets failed";
            return false;
        }
        if (reflectionDenoiseSetLayout_ != VK_NULL_HANDLE) {
            for (VkDescriptorSet& set : data.reflectionDenoiseSets) {
                set = allocateSet(reflectionDenoiseSetLayout_);
                if (set == VK_NULL_HANDLE) {
                    error = "reflection denoiser descriptor sets failed";
                    return false;
                }
            }
        }
        VkDescriptorBufferInfo frame{data.frameBuffer, 0, sizeof(FrameBlock)};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = data.tracedSceneSet;
        write.dstBinding = 1;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        write.pBufferInfo = &frame;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    }
    return true;
}

// The traced passes' images in both sets of every slot. Only from createScreenImages: on a resize, after the
// device went idle, so no frame in flight uses the sets.
void VulkanRemaster::writeTracedSets()
{
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const VkDescriptorType storage = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        const SlotResources& data = slotData_[slot];
        writeImage(data.tracedSet, 0, sampled, gDepth_.view, pointSampler_);
        writeImage(data.tracedSet, 1, sampled, gShade_.view, pointSampler_);
        writeImage(data.tracedSet, 2, sampled, gGeometry_.view, pointSampler_);
        writeImage(data.tracedSet, 3, storage, tracedShadow_[slot].view);
        writeImage(data.tracedSet, 4, storage, tracedReflection_[slot].view);
        writeImage(data.tracedSceneSet, 6, sampled, tracedShadow_[slot].view, pointSampler_);
        writeImage(data.tracedSceneSet, 7, sampled, tracedReflection_[slot].view, pointSampler_);
        writeImage(data.tracedSceneSet, 8, sampled, gDepth_.view, pointSampler_);
        // Without --rt-reflections no mirror layer: the G-buffer stands in, so every binding stays valid.
        const bool mirror = mDepth_.view != VK_NULL_HANDLE;
        writeImage(data.tracedSet, 5, sampled, mirror ? mDepth_.view : gDepth_.view, pointSampler_);
        writeImage(data.tracedSet, 6, sampled, mirror ? mShade_.view : gShade_.view, pointSampler_);
        writeImage(data.tracedSet, 7, sampled, mirror ? mGeometry_.view : gGeometry_.view, pointSampler_);
        writeImage(data.tracedSceneSet, 9, sampled, mirror ? mDepth_.view : gDepth_.view, pointSampler_);
        // The reflection denoiser's surface image: traceScene points it at this frame's each frame.
        if (reflectionSurface_[0].view != VK_NULL_HANDLE) {
            writeImage(data.tracedSet, 8, storage, reflectionSurface_[0].view);
        }
    }
}

bool VulkanRemaster::sceneTargetsReady() const
{
    const SlotResources& data = slotData_[slot_];
    return data.tracedSet != VK_NULL_HANDLE && tracedShadow_[slot_].view != VK_NULL_HANDLE
        && tracedReflection_[slot_].view != VK_NULL_HANDLE;
}

void VulkanRemaster::traceSceneRays(VkCommandBuffer commandBuffer)
{
    if (sceneTraced_ && !sceneRaysRecorded_) {
        sceneRaysRecorded_ = true;
        traceScene(commandBuffer);
    }
}

// After the G-buffer (endGBuffer's barrier made it readable): the shadow and reflection rays, into this frame
// in flight's targets, then a barrier so the scene pass's fragment shader reads them.
void VulkanRemaster::traceScene(VkCommandBuffer commandBuffer)
{
    SlotResources& data = slotData_[slot_];
    const std::uint32_t groupsX = (extent_.width + 7u) / 8u;
    const std::uint32_t groupsY = (extent_.height + 7u) / 8u;
    const VkDescriptorSet sets[2] = {data.rtSet, data.tracedSet};
    const std::uint32_t pad[4] = {};
    const bool denoise = reflectionsPipeline_ != VK_NULL_HANDLE && reflectionTemporalPipeline_ != VK_NULL_HANDLE
        && reflectionSurface_[0].view != VK_NULL_HANDLE;
    if (denoise) {
        // This frame's surface image (frame parity); the set is this slot's, not in flight.
        writeImage(data.tracedSet, 8, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
                   reflectionSurface_[static_cast<std::size_t>(frameNumber_ & 1u)].view);
    }
    for (const VkPipeline pipeline : {shadowsPipeline_, reflectionsPipeline_}) {
        if (pipeline == VK_NULL_HANDLE) {
            continue;
        }
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, tracedLayout_, 0, 2, sets, 0, nullptr);
        vkCmdPushConstants(commandBuffer, tracedLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(pad), pad);
        vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
        gpuProfiler().mark(commandBuffer, pipeline == shadowsPipeline_ ? "rt-shadows" : "rt-reflections");
    }
    if (denoise) {
        denoiseReflections(commandBuffer);
        gpuProfiler().mark(commandBuffer, "refl-denoise");
    }
    // Storage writes -> the scene pass's fragment reads (and the screen passes' compute, which follow).
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1, &barrier, 0,
                         nullptr, 0, nullptr);
}

// The reflection denoiser (rt_refl_denoise.glsl), after rt_reflections.comp: the temporal pass into this frame's
// history, two a-trous passes, the second into the reflection target the scene pass reads.
void VulkanRemaster::denoiseReflections(VkCommandBuffer commandBuffer)
{
    SlotResources& data = slotData_[slot_];
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const VkDescriptorType storage = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
    const std::size_t parity = static_cast<std::size_t>(frameNumber_ & 1u);
    const VkImageView surface = reflectionSurface_[parity].view;
    const VkImageView previousSurface = reflectionSurface_[parity ^ 1u].view;
    const VkImageView history = reflectionHistory_[parity].view;
    const VkImageView previousHistory = reflectionHistory_[parity ^ 1u].view;
    const VkImageView target = tracedReflection_[slot_].view;
    const VkImageView mirrorShade = mShade_.view != VK_NULL_HANDLE ? mShade_.view : gShade_.view;
    const std::uint32_t groupsX = (extent_.width + 7u) / 8u;
    const std::uint32_t groupsY = (extent_.height + 7u) / 8u;
    struct Push {
        std::uint32_t step;
        std::uint32_t final;
        std::uint32_t reset;
        std::uint32_t historyScale; // temporal pass: setHistoryScale (the a-trous passes ignore it)
    };
    const std::uint32_t reset = reflectionHistoryValid_ ? 0u : 1u;
    const auto run = [&](std::size_t pass, VkPipeline pipeline, VkImageView input, VkImageView output, Push push) {
        const VkDescriptorSet set = data.reflectionDenoiseSets[pass];
        writeImage(set, 0, sampled, input, pointSampler_);
        writeImage(set, 1, sampled, surface, pointSampler_);
        writeImage(set, 2, sampled, previousHistory, pointSampler_);
        writeImage(set, 3, sampled, previousSurface, pointSampler_);
        writeImage(set, 4, sampled, gShade_.view, pointSampler_);
        writeImage(set, 5, sampled, mirrorShade, pointSampler_);
        writeImage(set, 6, storage, output);
        writeImage(set, 7, storage, target);
        computeBarrier(commandBuffer);
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
        const VkDescriptorSet sets[2] = {data.rtSet, set};
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, reflectionDenoiseLayout_, 0, 2, sets, 0,
                                nullptr);
        vkCmdPushConstants(commandBuffer, reflectionDenoiseLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), &push);
        vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
    };
    // Temporal: the noisy target (read) into this frame's history. A-trous: history -> temp -> the target.
    run(0, reflectionTemporalPipeline_, target, history, Push{0u, 0u, reset, historyScale_});
    run(1, reflectionAtrousPipeline_, history, reflectionTemp_.view, Push{1u, 0u, reset, 0u});
    run(2, reflectionAtrousPipeline_, reflectionTemp_.view, reflectionTemp_.view, Push{2u, 1u, reset, 0u});
    reflectionHistoryValid_ = true;
}

bool VulkanRemaster::createShadowMapResources(std::string& error)
{
    // Cube of distances (R32F, 6 layers) and one depth buffer the faces share.
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.flags = VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.extent = {kShadowMapSize, kShadowMapSize, 1};
    info.mipLevels = 1;
    info.arrayLayers = 6;
    info.format = VK_FORMAT_R32_SFLOAT;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    if (vkCreateImage(device_, &info, nullptr, &shadowCube_.image) != VK_SUCCESS) {
        error = "shadow cube image failed";
        return false;
    }
    shadowCube_.format = VK_FORMAT_R32_SFLOAT;
    const auto bindMemory = [&](VkImage image, VkDeviceMemory& memory) {
        VkMemoryRequirements requirements{};
        vkGetImageMemoryRequirements(device_, image, &requirements);
        std::uint32_t type = UINT32_MAX;
        for (std::uint32_t i = 0; i < memoryProperties_.memoryTypeCount; ++i) {
            if ((requirements.memoryTypeBits & (1u << i)) != 0
                && (memoryProperties_.memoryTypes[i].propertyFlags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0) {
                type = i;
                break;
            }
        }
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = type;
        if (type == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &memory) != VK_SUCCESS) {
            return false;
        }
        vkBindImageMemory(device_, image, memory, 0);
        return true;
    };
    if (!bindMemory(shadowCube_.image, shadowCube_.memory)) {
        error = "shadow cube memory failed";
        return false;
    }
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = shadowCube_.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_CUBE;
    view.format = VK_FORMAT_R32_SFLOAT;
    view.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 6};
    if (vkCreateImageView(device_, &view, nullptr, &shadowCube_.view) != VK_SUCCESS) {
        error = "shadow cube view failed";
        return false;
    }
    for (std::uint32_t face = 0; face < 6; ++face) {
        view.viewType = VK_IMAGE_VIEW_TYPE_2D;
        view.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, face, 1};
        if (vkCreateImageView(device_, &view, nullptr, &shadowFaces_[face]) != VK_SUCCESS) {
            error = "shadow face view failed";
            return false;
        }
    }
    info.flags = 0;
    info.arrayLayers = 1;
    info.format = VK_FORMAT_D32_SFLOAT;
    info.usage = VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT;
    if (vkCreateImage(device_, &info, nullptr, &shadowDepth_.image) != VK_SUCCESS
        || !bindMemory(shadowDepth_.image, shadowDepth_.memory)) {
        error = "shadow depth failed";
        return false;
    }
    shadowDepth_.format = VK_FORMAT_D32_SFLOAT;
    view.image = shadowDepth_.image;
    view.format = VK_FORMAT_D32_SFLOAT;
    view.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &view, nullptr, &shadowDepth_.view) != VK_SUCCESS) {
        error = "shadow depth view failed";
        return false;
    }
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        // Nearest: scene_rt.frag filters its own four compare taps (R32F need not filter linearly).
        writeImage(slotData_[slot].smSet, 4, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, shadowCube_.view, pointSampler_);
    }

    VkPushConstantRange push{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, 128};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &shadowMapLayout_) != VK_SUCCESS) {
        error = "shadow map layout failed";
        return false;
    }
    const VkShaderModule vertex = shaderModule(kRmShadowMapVertSpv, sizeof(kRmShadowMapVertSpv));
    const VkShaderModule fragment = shaderModule(kRmShadowMapFragSpv, sizeof(kRmShadowMapFragSpv));
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1] = stages[0];
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    VkVertexInputBindingDescription binding{0, sizeof(kotor::SceneVertex), VK_VERTEX_INPUT_RATE_VERTEX};
    VkVertexInputAttributeDescription attribute{0, 0, VK_FORMAT_R32G32B32_SFLOAT,
                                                static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, position))};
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInput.vertexBindingDescriptionCount = 1;
    vertexInput.pVertexBindingDescriptions = &binding;
    vertexInput.vertexAttributeDescriptionCount = 1;
    vertexInput.pVertexAttributeDescriptions = &attribute;
    VkPipelineInputAssemblyStateCreateInfo inputAssembly{};
    inputAssembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    inputAssembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkViewport viewportRect{0.0f, 0.0f, static_cast<float>(kShadowMapSize), static_cast<float>(kShadowMapSize), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, {kShadowMapSize, kShadowMapSize}};
    VkPipelineViewportStateCreateInfo viewport{};
    viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewport.viewportCount = 1;
    viewport.pViewports = &viewportRect;
    viewport.scissorCount = 1;
    viewport.pScissors = &scissor;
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
    depth.depthTestEnable = VK_TRUE;
    depth.depthWriteEnable = VK_TRUE;
    depth.depthCompareOp = VK_COMPARE_OP_LESS;
    VkPipelineColorBlendAttachmentState attachment{};
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT;
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = 1;
    blend.pAttachments = &attachment;
    const VkFormat colour = VK_FORMAT_R32_SFLOAT;
    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachmentFormats = &colour;
    rendering.depthAttachmentFormat = VK_FORMAT_D32_SFLOAT;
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
    pipeline.layout = shadowMapLayout_;
    const VkResult result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &pipeline, nullptr, &shadowMapPipeline_);
    vkDestroyShaderModule(device_, vertex, nullptr);
    vkDestroyShaderModule(device_, fragment, nullptr);
    if (result != VK_SUCCESS) {
        error = concat("shadow map pipeline failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

bool VulkanRemaster::createScreenImages(std::string& error)
{
    destroyScreenImages();
    if (extent_.width == 0 || extent_.height == 0) {
        return true;
    }
    // Bytes per pixel: the G-buffer (8 + 4 + 4); with the screen passes three noisy signals (3 x 8), two
    // positions (2 x 16), the emissive reservoirs (2 x kReservoirBytes) and the denoiser's 4 RGBA16F images per
    // signal (3 x 32); with the traced scene passes the G-buffer's shade (8) and geometry (16) targets and, per
    // frame in flight, the shadow (8) and reflection (8) targets; with --rt-reflections the mirror layer (4 + 8 + 16)
    // and the reflection denoiser's surface and history images (2 x 16 each) and its intermediate (16).
    const VkDeviceSize pixels = static_cast<VkDeviceSize>(extent_.width) * extent_.height;
    const bool screen = modes_.screenPasses();
    const bool traced = modes_.tracedScene();
    const VkDeviceSize screenBytes = pixels
        * (16u + (screen ? 24u + 32u + (modes_.rtEmissive ? 2u * kReservoirBytes : 0u) + 96u : 0u)
           + (traced ? 24u + 16u * slots_ + (modes_.rtReflections ? 28u + 80u : 0u) : 0u));
    if (modes_.rtEmissive && !storageRangeAllows(physicalDevice_, pixels * kReservoirBytes, "emissive reservoirs")) {
        error = "the emissive reservoirs are larger than the device can bind";
        return false;
    }
    if (!vramAllows(physicalDevice_, screenBytes, "ray tracing screen targets")) {
        error = "the ray tracing screen targets do not fit the VRAM budget";
        return false;
    }
    const VkImageUsageFlags storage = VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    const VkImageUsageFlags attachment = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    if (!createImage(VK_FORMAT_R16G16B16A16_SFLOAT, attachment, VK_IMAGE_ASPECT_COLOR_BIT, gNormal_, error)
        || !createImage(VK_FORMAT_R8G8B8A8_UNORM, attachment, VK_IMAGE_ASPECT_COLOR_BIT, gAlbedo_, error)
        || !createImage(VK_FORMAT_D32_SFLOAT, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                        VK_IMAGE_ASPECT_DEPTH_BIT, gDepth_, error)) {
        return false;
    }
    if (screen
        && (!createImage(VK_FORMAT_R16G16B16A16_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, aoNoisy_, error)
            || !createImage(VK_FORMAT_R16G16B16A16_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, giNoisy_, error)
            || !createImage(VK_FORMAT_R16G16B16A16_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, emissiveNoisy_, error)
            || !createImage(VK_FORMAT_R32G32B32A32_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, positions_[0], error)
            || !createImage(VK_FORMAT_R32G32B32A32_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, positions_[1], error))) {
        return false;
    }
    if (traced) {
        if (!createImage(VK_FORMAT_R16G16B16A16_SFLOAT, attachment, VK_IMAGE_ASPECT_COLOR_BIT, gShade_, error)
            || !createImage(VK_FORMAT_R32G32B32A32_SFLOAT, attachment, VK_IMAGE_ASPECT_COLOR_BIT, gGeometry_, error)) {
            return false;
        }
        if (modes_.rtReflections
            && (!createImage(VK_FORMAT_D32_SFLOAT, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                             VK_IMAGE_ASPECT_DEPTH_BIT, mDepth_, error)
                || !createImage(VK_FORMAT_R16G16B16A16_SFLOAT, attachment, VK_IMAGE_ASPECT_COLOR_BIT, mShade_, error)
                || !createImage(VK_FORMAT_R32G32B32A32_SFLOAT, attachment, VK_IMAGE_ASPECT_COLOR_BIT, mGeometry_,
                                error))) {
            return false;
        }
        if (modes_.rtReflections) {
            for (Image* image : {&reflectionSurface_[0], &reflectionSurface_[1], &reflectionHistory_[0],
                                 &reflectionHistory_[1], &reflectionTemp_}) {
                if (!createImage(VK_FORMAT_R32G32B32A32_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT, *image, error)) {
                    return false;
                }
            }
            reflectionHistoryValid_ = false;
        }
        for (std::uint32_t slot = 0; slot < slots_; ++slot) {
            if (!createImage(VK_FORMAT_R16G16B16A16_UINT, storage, VK_IMAGE_ASPECT_COLOR_BIT, tracedShadow_[slot], error)
                || !createImage(VK_FORMAT_R16G16B16A16_SFLOAT, storage, VK_IMAGE_ASPECT_COLOR_BIT,
                                tracedReflection_[slot], error)) {
                return false;
            }
        }
        writeTracedSets();
    }
    if (modes_.rtEmissive) {
        const VkDeviceSize bytes = static_cast<VkDeviceSize>(extent_.width) * extent_.height * kReservoirBytes;
        for (std::size_t i = 0; i < 2; ++i) {
            if (!createBuffer(bytes, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                              reservoirBuffers_[i], reservoirMemory_[i], error)) {
                return false;
            }
        }
    }
    if (denoiser_ && screen) {
        denoiser_->resize(*this);
    }
    screenImagesReady_ = true;
    resetHistory_ = true;
    return true;
}

void VulkanRemaster::destroyScreenImages()
{
    for (Image* image : {&gNormal_, &gAlbedo_, &gDepth_, &aoNoisy_, &giNoisy_, &emissiveNoisy_, &positions_[0],
                         &positions_[1], &gShade_, &gGeometry_, &mDepth_, &mShade_, &mGeometry_, &reflectionSurface_[0],
                         &reflectionSurface_[1], &reflectionHistory_[0], &reflectionHistory_[1], &reflectionTemp_}) {
        destroyImage(*image);
    }
    for (std::uint32_t slot = 0; slot < kMaxSlots; ++slot) {
        destroyImage(tracedShadow_[slot]);
        destroyImage(tracedReflection_[slot]);
    }
    for (std::size_t i = 0; i < 2; ++i) {
        if (reservoirBuffers_[i] != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, reservoirBuffers_[i], nullptr);
            reservoirBuffers_[i] = VK_NULL_HANDLE;
        }
        if (reservoirMemory_[i] != VK_NULL_HANDLE) {
            vkFreeMemory(device_, reservoirMemory_[i], nullptr);
            reservoirMemory_[i] = VK_NULL_HANDLE;
        }
    }
    screenImagesReady_ = false;
}

void VulkanRemaster::resize(VkExtent2D extent)
{
    if (!ready_ || (extent.width == extent_.width && extent.height == extent_.height && screenImagesReady_)) {
        extent_ = extent;
        return;
    }
    extent_ = extent;
    if (modes_.gbuffer()) {
        // createScreenImages frees the old images and reservoir buffers: frames in flight may still use
        // them. Resizes are rare; wait for the device.
        gpuIdle(device_, "vkDeviceWaitIdle (remaster resize)");
        std::string error;
        if (!createScreenImages(error)) {
            logError(concat("remaster: screen images failed: ", error));
        } else {
            logInfo(concat("remaster: screen targets ", extent_.width, "x", extent_.height));
        }
    }
    if (pathTracer_) {
        pathTracer_->resize(extent_);
    }
}

// ---------------------------------------------------------------------------------------------
// Scene
// ---------------------------------------------------------------------------------------------

void VulkanRemaster::destroyBlas(Blas& blas)
{
    if (blas.handle != VK_NULL_HANDLE) {
        vkDestroyAccelerationStructureKHR(device_, blas.handle, nullptr);
    }
    if (blas.buffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, blas.buffer, nullptr);
    }
    if (blas.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, blas.memory, nullptr);
    }
    blas = Blas{};
}

void VulkanRemaster::retire(Blas& blas)
{
    if (blas.handle != VK_NULL_HANDLE || blas.buffer != VK_NULL_HANDLE) {
        graveyard_.emplace_back(frameNumber_, blas);
    }
    blas = Blas{};
}

void VulkanRemaster::retireEntry(BlasEntry& entry)
{
    for (Blas& copy : entry.copies) {
        retire(copy);
    }
    retire(entry.rtIndices);
}

void VulkanRemaster::destroyEntry(BlasEntry& entry)
{
    for (Blas& copy : entry.copies) {
        destroyBlas(copy);
    }
    destroyBlas(entry.rtIndices);
}

void VulkanRemaster::collectGarbage(bool all)
{
    std::size_t kept = 0;
    for (auto& [frame, blas] : graveyard_) {
        if (all || frameNumber_ >= frame + slots_ + 1u) {
            destroyBlas(blas);
        } else {
            graveyard_[kept++] = {frame, blas};
        }
    }
    graveyard_.resize(kept);
}

void VulkanRemaster::sceneChanged()
{
    emissiveLogged_ = false;
    if (!ready_) {
        return;
    }
    for (auto& [key, entry] : blas_) {
        destroyEntry(entry);
    }
    blas_.clear();
    collectGarbage(true);
    resetHistory_ = true;
    cacheCleared_ = false;
    paneTextures_.clear();
    sanitized_.clear();
    if (pathTracer_) {
        pathTracer_->sceneChanged();
    }
}

void VulkanRemaster::setWorkloadScale(float scale)
{
    workloadScale_ = std::clamp(scale, 1.0f / 256.0f, 1.0f);
    if (pathTracer_) {
        pathTracer_->setWorkloadScale(workloadScale_);
    }
}

SanitizeTally VulkanRemaster::takeSanitizeTally()
{
    SanitizeTally tally = sanitize_;
    sanitize_ = {};
    return tally;
}

// A translucent pane (glass, force fields): a blended texture whose alpha lies strictly between clear and
// solid over most of its texels. Foliage cards and grates are blended too, but their alpha is mostly 0 or
// 1 (a cutout): those keep rm-rt's alpha test. Engine choice (docs/remaster/pathtracing.md).
bool VulkanRemaster::translucentPane(std::uint32_t texture)
{
    const auto known = paneTextures_.find(texture);
    if (known != paneTextures_.end()) {
        return known->second;
    }
    bool pane = false;
    if (scene_ != nullptr && texture < scene_->textures.size()) {
        const kotor::Image& image = scene_->textures[texture].image;
        const std::size_t texels = static_cast<std::size_t>(std::max(image.width, 0)) * std::max(image.height, 0);
        if (texels > 0 && image.rgba.size() >= texels * 4u) {
            const std::size_t step = std::max<std::size_t>(1u, texels / 4096u);
            std::size_t partial = 0;
            std::size_t seen = 0;
            for (std::size_t i = 0; i < texels; i += step) {
                const std::uint8_t a = image.rgba[i * 4u + 3u];
                partial += (a > 10u && a < 245u) ? 1u : 0u;
                ++seen;
            }
            pane = seen > 0 && partial * 2u >= seen;
        }
    }
    paneTextures_.emplace(texture, pane);
    return pane;
}

void VulkanRemaster::setTextures(const std::vector<VkImageView>& views, const std::vector<VkSampler>& samplers)
{
    textureViews_ = views;
    textureSamplers_ = samplers;
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        slotData_[slot].texturesWritten = false;
        slotData_[slot].texturesInSet = 0;
    }
}

// ---------------------------------------------------------------------------------------------
// Frame
// ---------------------------------------------------------------------------------------------

void VulkanRemaster::stamp(VkCommandBuffer commandBuffer, std::uint32_t marker)
{
    if (queryPool_ == VK_NULL_HANDLE) {
        return;
    }
    vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queryPool_, slot_ * kStampCount + marker);
    stampMask_[slot_] |= 1u << marker;
}

void VulkanRemaster::readTimestamps(std::uint32_t slot)
{
    if (queryPool_ == VK_NULL_HANDLE || stampMask_[slot] != (1u << kStampCount) - 1u) {
        return;
    }
    std::uint64_t values[kStampCount]{};
    if (vkGetQueryPoolResults(device_, queryPool_, slot * kStampCount, kStampCount, sizeof(values), values,
                              sizeof(std::uint64_t), VK_QUERY_RESULT_64_BIT)
        != VK_SUCCESS) {
        return;
    }
    const double toMs = static_cast<double>(timestampPeriod_) / 1.0e6;
    for (std::uint32_t i = 1; i < kStampCount; ++i) {
        timeSums_[i] += static_cast<double>(values[i] - values[i - 1]) * toMs;
    }
    timeSums_[0] += static_cast<double>(values[kStampEnd] - values[kStampBegin]) * toMs;
    if (++timeFrames_ >= 60u) {
        const double n = static_cast<double>(timeFrames_);
        const auto ms = [&](std::uint32_t i) {
            char text[32];
            std::snprintf(text, sizeof(text), "%.3f", timeSums_[i] / n);
            return std::string(text);
        };
        logInfo(concat("remaster gpu ms (avg of ", timeFrames_, " frames, ", extent_.width, "x", extent_.height,
                       "): as ", ms(kStampAs), " shadowmap ", ms(kStampShadowMap), " gbuffer ", ms(kStampGBuffer),
                       " rays ", ms(kStampRays), " denoise ", ms(kStampDenoise), " scene ", ms(kStampScene),
                       " post+ui ", ms(kStampEnd), " frame ", ms(0), " | ray quality ", rayQuality_, " lights ", lightCount_, " emissive ", emissiveCount_, " instances ", lastInstanceCount_, " (small ", smallInstances_, ", culled ", rtCulled_, ") blas ",
                       blas_.size(), " (", blasBytes_ / (1024u * 1024u), " MiB) builds ", blasBuilds_, " refits ",
                       blasUpdates_));
        timeSums_ = {};
        timeFrames_ = 0;
        blasBuilds_ = 0;
        blasUpdates_ = 0;
    }
}

void VulkanRemaster::beginFrame(VkCommandBuffer commandBuffer, std::uint32_t slot)
{
    if (!ready_) {
        return;
    }
    slot_ = slot % slots_;
    ++frameNumber_;
    readTimestamps(slot_);
    if (giQueryPool_ != VK_NULL_HANDLE) {
        std::uint64_t gi[2]{};
        if (giStamped_[slot_]
            && vkGetQueryPoolResults(device_, giQueryPool_, slot_ * 2u, 2u, sizeof(gi), gi, sizeof(std::uint64_t),
                                     VK_QUERY_RESULT_64_BIT)
                == VK_SUCCESS) {
            lastGiMs_ = static_cast<double>(gi[1] - gi[0]) * static_cast<double>(timestampPeriod_) / 1.0e6;
        }
        vkCmdResetQueryPool(commandBuffer, giQueryPool_, slot_ * 2u, 2u);
        giStamped_[slot_] = false;
    }
    collectGarbage(false);
    if (queryPool_ != VK_NULL_HANDLE) {
        vkCmdResetQueryPool(commandBuffer, queryPool_, slot_ * kStampCount, kStampCount);
        stampMask_[slot_] = 0;
    }
    stamp(commandBuffer, kStampBegin);
    prepared_ = false;
    sceneTraced_ = false;
    sceneRaysRecorded_ = false;
    if (slotData_[slot_].rayCounterBuffer != VK_NULL_HANDLE) {
        // This slot's last frame was fenced before this one records; the barrier below orders the clear before
        // this frame's scene pass.
        vkCmdFillBuffer(commandBuffer, slotData_[slot_].rayCounterBuffer, 0, VK_WHOLE_SIZE, 0u);
    }
    if (modes_.active()) {
        // The last frame's remaster passes (G-buffer, history, cache, shadow map) finish before this
        // frame's start: they share one set of images.
        VkMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        barrier.srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1,
                             &barrier, 0, nullptr, 0, nullptr);
    }
}

bool VulkanRemaster::ensureBuffer(VkDeviceSize needed, VkBufferUsageFlags usage, VkBuffer& buffer,
                                  VkDeviceMemory& memory, void** mapped, VkDeviceSize& capacity, bool deviceLocal)
{
    if (buffer != VK_NULL_HANDLE && capacity >= needed) {
        return true;
    }
    // Only this slot's earlier frames used the buffer, and its fence has been waited on.
    if (buffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, buffer, nullptr);
        vkFreeMemory(device_, memory, nullptr);
        buffer = VK_NULL_HANDLE;
        memory = VK_NULL_HANDLE;
    }
    VkDeviceSize size = 64u * 1024u;
    while (size < needed) {
        size *= 2u;
    }
    std::string error;
    const VkMemoryPropertyFlags properties = deviceLocal
        ? VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT
        : VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
    if (!createBuffer(size, usage, properties, buffer, memory, error)) {
        logError(concat("remaster: ", error));
        capacity = 0;
        return false;
    }
    capacity = size;
    if (mapped != nullptr) {
        vkMapMemory(device_, memory, 0, VK_WHOLE_SIZE, 0, mapped);
    }
    return true;
}

// An instance transform whose 3x3 part scales any axis outside [1e-4, 1e4] (or collapses it) is not KotOR
// placement: refused like a non-finite one (the TLAS bounds and the BVH's precision depend on it).
bool VulkanRemaster::saneInstanceScale(const float* m)
{
    for (int column = 0; column < 3; ++column) {
        const double x = m[column * 4];
        const double y = m[column * 4 + 1];
        const double z = m[column * 4 + 2];
        const double length2 = x * x + y * y + z * z;
        if (!(length2 >= 1e-8 && length2 <= 1e8)) {
            return false;
        }
    }
    return true;
}

// Builds entry.rtIndices from entry.parts (ranges in the mesh's index list, sourceFirst/sourceCount): every
// triangle except those with a repeated index or (near-)zero area, and re-bases each part's range into it.
// A triangle is dropped when twice its area is at most kSliver x its longest edge squared (its height below
// a millionth of that edge: collinear within float precision) or at most kDegenerateRelative x the squared
// diagonal of the mesh's bounds (vanishing next to the mesh). Parts left with no triangle are dropped.
// Positions are the CPU copy's at the time the entry is described (an animated mesh: its pose then; a refit
// must keep the triangle count, so later poses are not re-filtered).
bool VulkanRemaster::filterRtTriangles(const RemasterInstance& instance, BlasEntry& entry)
{
    constexpr double kSliver = 1e-6;
    constexpr double kDegenerateRelative = 1e-12;
    const std::vector<std::uint32_t>& indices = *instance.indices;
    const std::vector<kotor::SceneVertex>& vertices = *instance.vertices;
    double lo[3] = {1e300, 1e300, 1e300};
    double hi[3] = {-1e300, -1e300, -1e300};
    for (const Part& part : entry.parts) {
        for (std::uint32_t i = 0; i < part.sourceCount; ++i) {
            const kotor::Vec3& p = vertices[indices[part.sourceFirst + i]].position;
            const double c[3] = {p.x, p.y, p.z};
            for (int a = 0; a < 3; ++a) {
                lo[a] = std::min(lo[a], c[a]);
                hi[a] = std::max(hi[a], c[a]);
            }
        }
    }
    ++rtFilterLog_.meshes;
    const double diagonal2 = (hi[0] - lo[0]) * (hi[0] - lo[0]) + (hi[1] - lo[1]) * (hi[1] - lo[1])
        + (hi[2] - lo[2]) * (hi[2] - lo[2]);
    static thread_local std::vector<std::uint32_t> kept;
    kept.clear();
    std::size_t out = 0;
    for (Part part : entry.parts) {
        const std::size_t first = kept.size();
        for (std::uint32_t i = 0; i + 2u < part.sourceCount; i += 3u) {
            const std::uint32_t a = indices[part.sourceFirst + i];
            const std::uint32_t b = indices[part.sourceFirst + i + 1u];
            const std::uint32_t c = indices[part.sourceFirst + i + 2u];
            ++sanitize_.rtTriangles;
            ++rtFilterLog_.triangles;
            if (a == b || b == c || a == c) {
                ++sanitize_.rtDroppedDuplicate;
                ++rtFilterLog_.duplicate;
                continue;
            }
            const kotor::Vec3& pa = vertices[a].position;
            const kotor::Vec3& pb = vertices[b].position;
            const kotor::Vec3& pc = vertices[c].position;
            const double e1[3] = {double(pb.x) - pa.x, double(pb.y) - pa.y, double(pb.z) - pa.z};
            const double e2[3] = {double(pc.x) - pa.x, double(pc.y) - pa.y, double(pc.z) - pa.z};
            const double e3[3] = {double(pc.x) - pb.x, double(pc.y) - pb.y, double(pc.z) - pb.z};
            const double cx = e1[1] * e2[2] - e1[2] * e2[1];
            const double cy = e1[2] * e2[0] - e1[0] * e2[2];
            const double cz = e1[0] * e2[1] - e1[1] * e2[0];
            const double area2 = std::sqrt(cx * cx + cy * cy + cz * cz); // twice the area
            const double edge2 = std::max({e1[0] * e1[0] + e1[1] * e1[1] + e1[2] * e1[2],
                                           e2[0] * e2[0] + e2[1] * e2[1] + e2[2] * e2[2],
                                           e3[0] * e3[0] + e3[1] * e3[1] + e3[2] * e3[2]});
            if (!(area2 > kSliver * edge2) || !(area2 > kDegenerateRelative * diagonal2)) {
                ++sanitize_.rtDroppedArea;
                ++rtFilterLog_.area;
                continue;
            }
            kept.push_back(a);
            kept.push_back(b);
            kept.push_back(c);
        }
        part.firstIndex = static_cast<std::uint32_t>(first);
        part.indexCount = static_cast<std::uint32_t>(kept.size() - first);
        if (part.indexCount > 0) {
            entry.parts[out++] = part;
        }
    }
    entry.parts.resize(out);
    retire(entry.rtIndices);
    if (kept.empty()) {
        return true;
    }
    const VkDeviceSize bytes = kept.size() * sizeof(std::uint32_t);
    std::string error;
    if (!createBuffer(bytes,
                      VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_BIT_KHR
                          | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
                      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                      entry.rtIndices.buffer, entry.rtIndices.memory, error)) {
        logError(concat("remaster RT index list: ", error));
        return false;
    }
    // Written once, before any command that reads it is recorded (a new buffer: nothing in flight reads it).
    void* mapped = nullptr;
    if (vkMapMemory(device_, entry.rtIndices.memory, 0, bytes, 0, &mapped) != VK_SUCCESS) {
        destroyBlas(entry.rtIndices);
        return false;
    }
    std::memcpy(mapped, kept.data(), static_cast<std::size_t>(bytes));
    vkUnmapMemory(device_, entry.rtIndices.memory);
    return true;
}

// What a TLAS instance may reference when the GPU traverses it: a BLAS that exists, is built (earlier, or by a
// build recorded this frame before the TLAS), is not retired, and has the address the driver gives for it now;
// a finite transform; a mask. nullptr when it may, else the reason. Checked on every driver: lavapipe keeps its
// acceleration structures in host memory and survives what a GPU traversal does not.
const char* VulkanRemaster::checkTlasInstance(const Placed& p, const std::unordered_set<const Blas*>& queued,
                                              const VkAccelerationStructureInstanceKHR& instance) const
{
    if (p.blas->handle == VK_NULL_HANDLE || p.blas->buffer == VK_NULL_HANDLE) {
        return "no BLAS";
    }
    if (!p.blas->built && queued.count(p.blas) == 0) {
        return "BLAS created but never built";
    }
    VkAccelerationStructureDeviceAddressInfoKHR address{};
    address.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_DEVICE_ADDRESS_INFO_KHR;
    address.accelerationStructure = p.blas->handle;
    const VkDeviceAddress now = vkGetAccelerationStructureDeviceAddressKHR(device_, &address);
    if (now == 0 || now != instance.accelerationStructureReference) {
        return "BLAS address is not the driver's";
    }
    if ((now & 255u) != 0) {
        return "BLAS address not 256-byte aligned";
    }
    for (const auto& [frame, dead] : graveyard_) {
        if (dead.handle == p.blas->handle || (dead.address != 0 && dead.address == now)) {
            return "BLAS retired";
        }
    }
    if (p.blas->storage < p.entry->storage) {
        return "BLAS storage smaller than its geometry";
    }
    for (int row = 0; row < 3; ++row) {
        for (int column = 0; column < 4; ++column) {
            if (!std::isfinite(instance.transform.matrix[row][column])) {
                return "transform not finite";
            }
        }
    }
    if (instance.mask == 0) {
        return "mask 0";
    }
    return nullptr;
}

bool VulkanRemaster::rtKeeps(const RemasterInstance& instance, const kotor::Vec3& eye, const CullFrustum& frustum) const
{
    if (!frustum.active() || !instance.dynamic || instance.key == kStaticKey || !instance.meshBox.valid()) {
        return true;
    }
    // The box in world space (rotation + translation of the model matrix, as CullFrustum::visible).
    const CullBox& box = instance.meshBox;
    const float* m = instance.model.data();
    const kotor::Vec3 c{(box.low.x + box.high.x) * 0.5f, (box.low.y + box.high.y) * 0.5f, (box.low.z + box.high.z) * 0.5f};
    const kotor::Vec3 e{(box.high.x - box.low.x) * 0.5f, (box.high.y - box.low.y) * 0.5f, (box.high.z - box.low.z) * 0.5f};
    const kotor::Vec3 wc{m[0] * c.x + m[4] * c.y + m[8] * c.z + m[12], m[1] * c.x + m[5] * c.y + m[9] * c.z + m[13],
                         m[2] * c.x + m[6] * c.y + m[10] * c.z + m[14]};
    const kotor::Vec3 we{std::abs(m[0]) * e.x + std::abs(m[4]) * e.y + std::abs(m[8]) * e.z,
                         std::abs(m[1]) * e.x + std::abs(m[5]) * e.y + std::abs(m[9]) * e.z,
                         std::abs(m[2]) * e.x + std::abs(m[6]) * e.y + std::abs(m[10]) * e.z};
    // Near the eye: kept whatever the direction, for the off-screen shadows (a lamp's or the sun's) and reflections
    // (behind the camera in a polished floor) of what stands around the viewer.
    const float dx = std::max(std::abs(wc.x - eye.x) - we.x, 0.0f);
    const float dy = std::max(std::abs(wc.y - eye.y) - we.y, 0.0f);
    const float dz = std::max(std::abs(wc.z - eye.z) - we.z, 0.0f);
    if (dx * dx + dy * dy + dz * dz <= kRtKeepRadius * kRtKeepRadius) {
        return true;
    }
    // Farther: kept when inside the view's side planes grown by kRtViewMargin plus three times its height (a low sun
    // casts a shadow about three heights long into the view from a tree or a building outside it).
    return frustum.visible(wc, we, kRtViewMargin + 3.0f * 2.0f * we.z);
}

void VulkanRemaster::buildAccelerationStructures(VkCommandBuffer commandBuffer,
                                                 const std::vector<RemasterInstance>& instances,
                                                 const kotor::Vec3& eye, const float* viewProjection)
{
    if (rtFilterLog_.meshes != 0) {
        logInfo(concat("remaster RT geometry", scene_ != nullptr ? concat(" on ", scene_->module) : std::string(),
                       ": ", rtFilterLog_.meshes, " meshes (re)described, ", rtFilterLog_.triangles,
                       " triangles, dropped from the BLAS inputs ", rtFilterLog_.duplicate + rtFilterLog_.area, " (",
                       rtFilterLog_.duplicate, " repeated index, ", rtFilterLog_.area, " zero or near-zero area)"));
        rtFilterLog_ = {};
    }
    SlotResources& data = slotData_[slot_];
    // Set again only once this frame's TLAS is recorded: an early return below (no memory) must not leave
    // the set pointing at a TLAS created this frame but never built, or at last frame's records.
    data.hasFrame = false;
    data.recordCount = 0;
    buildTriangles_ = 0;
    traceHeld_ = false;
    buildsDeferred_ = 0;
    const std::uint32_t textureCount = static_cast<std::uint32_t>(textureViews_.size());
    const std::uint32_t white = textureCount > 0 ? textureCount - 1u : 0u;

    struct Build {
        BlasEntry* entry;
        Blas* blas;
        bool update;
        std::uint64_t revision;
        VkDeviceSize scratchOffset;
        std::size_t geometryFirst;
    };
    // Kept between frames (cleared, capacity reused): no heap allocation per frame.
    static thread_local std::vector<Build> builds;
    static thread_local std::vector<VkAccelerationStructureGeometryKHR> geometries;
    static thread_local std::vector<VkAccelerationStructureBuildRangeInfoKHR> ranges;
    builds.clear();
    geometries.clear();
    ranges.clear();
    static thread_local std::vector<Placed> placed;
    placed.clear();
    placed.reserve(instances.size());
    std::unordered_set<const Blas*> queued;
    VkDeviceSize scratchTotal = 0;
    blasBytes_ = 0;
    // TLAS culling (setRtCulling): not with the path tracer, nor in KOTOR_RT_PHASE=static.
    const CullFrustum rtFrustum(rtCulling_ && !pathTracer_ && viewProjection != nullptr ? viewProjection : nullptr);
    rtCulled_ = 0;

    // `vertexBuffer`: this frame's vertices (an animated mesh's ring slot); the indices are the entry's
    // filtered list (no zero-area triangles), not the mesh's raster index buffer.
    const auto describeGeometry = [&](const BlasEntry& entry, VkBuffer vertexBuffer,
                                      std::vector<VkAccelerationStructureGeometryKHR>& out,
                                      std::vector<std::uint32_t>& counts) {
        const VkDeviceAddress vertices = bufferAddress(vertexBuffer);
        const VkDeviceAddress indices = bufferAddress(entry.rtIndices.buffer);
        for (const Part& part : entry.parts) {
            VkAccelerationStructureGeometryKHR geometry{};
            geometry.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_KHR;
            geometry.geometryType = VK_GEOMETRY_TYPE_TRIANGLES_KHR;
            geometry.flags = (part.flags & (kGeomAlphaTest | kGeomTransmissive)) != 0
                ? VK_GEOMETRY_NO_DUPLICATE_ANY_HIT_INVOCATION_BIT_KHR
                : VK_GEOMETRY_OPAQUE_BIT_KHR;
            auto& triangles = geometry.geometry.triangles;
            triangles.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_TRIANGLES_DATA_KHR;
            triangles.vertexFormat = VK_FORMAT_R32G32B32_SFLOAT;
            triangles.vertexData.deviceAddress = vertices;
            triangles.vertexStride = sizeof(kotor::SceneVertex);
            triangles.maxVertex = entry.vertexCount > 0 ? entry.vertexCount - 1u : 0u;
            triangles.indexType = VK_INDEX_TYPE_UINT32;
            triangles.indexData.deviceAddress = indices;
            out.push_back(geometry);
            counts.push_back(part.indexCount / 3u);
        }
    };

    // One BLAS entry per key and frame: two instances on one key would retire and rebuild the entry
    // between them, and the first one's queued build would then write its geometry into the second
    // one's (smaller) storage, and its records would point at the other mesh's buffers.
    static thread_local std::vector<std::uint64_t> keys; // sorted
    keys.clear();
    for (const RemasterInstance& instance : instances) {
        if (instance.batches == nullptr || instance.vertexBuffer == VK_NULL_HANDLE
            || instance.indexBuffer == VK_NULL_HANDLE || instance.vertexCount == 0 || instance.indexCount < 3u) {
            continue;
        }
        if (!rtKeeps(instance, eye, rtFrustum)) {
            // Out of this frame's TLAS, no refit: its BLAS stays (lastUsed) for 120 frames, so it comes back with a
            // refit, not a full build.
            ++rtCulled_;
            continue;
        }
        const auto at = std::lower_bound(keys.begin(), keys.end(), instance.key);
        const bool taken = at != keys.end() && *at == instance.key;
        if (!taken) {
            keys.insert(at, instance.key);
        }
        if (taken) {
            if (!duplicateKeyLogged_) {
                duplicateKeyLogged_ = true;
                logWarn(concat("remaster: two meshes share the ray tracing key ", instance.key,
                               "; the second is left out of the acceleration structure"));
            }
            continue;
        }
        // Which batches the rays see (docs/remaster/raytracing.md "What goes into a BLAS").
        static thread_local std::vector<Part> parts;
        parts.clear();
        std::uint64_t signature = mixHash(instance.vertexCount, instance.dynamic ? 1u : 0u);
        for (const kotor::TextureBatch& batch : *instance.batches) {
            // drawBatch draws nothing without a real texture (texture >= the trailing white): neither do rays.
            const bool water = batch.blend == kotor::BlendMode::Alpha && batch.envOnlyAlpha >= 0.0f;
            // A range past the index buffer would have the BLAS build read past it.
            if (batch.indexCount < 3u || batch.firstIndex > instance.indexCount
                || batch.indexCount > instance.indexCount - batch.firstIndex
                || batch.texture >= white || batch.blend == kotor::BlendMode::Additive
                || batch.maxDistance > 0.0f
                || batch.shell != 0u || batch.unlit || !batch.depthTest
                || (water && !includeTransmissive_)) {
                continue;
            }
            if (hiddenRooms_ != nullptr && batch.room >= 0 && static_cast<std::size_t>(batch.room) < hiddenRooms_->size()
                && (*hiddenRooms_)[static_cast<std::size_t>(batch.room)] != 0u) {
                continue; // a sky room the procedural sky replaces (setHiddenRooms)
            }
            if (waterHidden_ != nullptr && batch.texture < waterHidden_->size() && (*waterHidden_)[batch.texture] != 0u) {
                // Lane worlds: retail water and surf the water block replaces are not drawn, so rays do not see
                // them either (no reflection, shadow or AO from a surface that is not there).
                continue;
            }
            if (washTextures_ != nullptr && batch.texture < washTextures_->size() && (*washTextures_)[batch.texture] != 0u
                && !(water && includeTransmissive_)) {
                // Lane worlds: a translucent wash painted over the ground (unk_m41aa lun_sand02, 11 cm above the sand)
                // is not matter: no AO, GI or shadow ray stops on it (it darkened and outlined the whole shore).
                continue;
            }
            // Path tracing / caustics: water and translucent panes are transmissive (lane rm-pt).
            const bool transmissive = includeTransmissive_
                && (water
                    || (batch.blend == kotor::BlendMode::Alpha && batch.showsBehind && batch.alphaRef < 0.0f
                        && translucentPane(batch.texture)));
            Part part;
            part.firstIndex = batch.firstIndex;
            part.indexCount = batch.indexCount - batch.indexCount % 3u;
            part.sourceFirst = part.firstIndex;
            part.sourceCount = part.indexCount;
            part.texture = batch.texture;
            part.lightmap = batch.lightmap < white ? batch.lightmap : UINT32_MAX; // the last texture is white
            part.batch = static_cast<std::uint32_t>(&batch - instance.batches->data());
            const bool alphaTest = !transmissive && (batch.alphaRef >= 0.0f || batch.blend == kotor::BlendMode::Alpha);
            part.flags = (alphaTest ? kGeomAlphaTest : 0u) | (part.lightmap != UINT32_MAX ? kGeomLightmap : 0u)
                | (instance.dynamic ? kGeomDynamic : 0u) | (kotor::batchShadeMode(batch) > 0.5f ? kGeomUnlit : 0u)
                | (batch.envMask ? kGeomEnvMask : 0u) | (batch.blend == kotor::BlendMode::Alpha ? kGeomBlendAlpha : 0u)
                | (transmissive ? kGeomTransmissive : 0u);
            // The rays' alpha test (rt_common.glsl candidateSolid). A punch-through batch keeps its reference. A
            // blended one (retail's default state, leaf cards included) rasterises every texel above 0 but shows
            // what lies behind a mostly clear one, so to a ray it is solid from half alpha up: lace, not a
            // block. An environment-masked one keeps its own rule (its alpha selects the map, not cover).
            part.alphaRef = std::max(kotor::matterAlphaRef(batch), 0.0f);
            // KotOR's material data for hit shading (rt_common.glsl HitMaterial), nothing invented.
            part.envmap = batch.envmap < white && batch.envmap < textureCapacity_ ? batch.envmap : UINT32_MAX;
            part.bumpmap = batch.bumpmap < white && batch.bumpmap < textureCapacity_ ? batch.bumpmap : UINT32_MAX;
            part.bumpSpecular = batch.bumpSpecular;
            part.diffuse = {batch.materialDiffuse.x, batch.materialDiffuse.y, batch.materialDiffuse.z,
                            batch.transparencyHint};
            if (part.texture >= textureCapacity_) {
                // Past what the bindless array holds (logged in updateSlotSets): no alpha test, texture 0.
                part.texture = 0;
                part.flags &= ~kGeomAlphaTest;
                ++sanitize_.texturesClamped;
            }
            if (part.lightmap != UINT32_MAX && part.lightmap >= textureCapacity_) {
                part.lightmap = UINT32_MAX;
                part.flags &= ~kGeomLightmap;
            }
            parts.push_back(part);
            signature = mixHash(signature, (static_cast<std::uint64_t>(part.firstIndex) << 32) | part.indexCount);
            signature = mixHash(signature, (alphaTest ? 1u : 0u) | (transmissive ? 2u : 0u));
        }
        if (parts.empty()) {
            continue;
        }
        // A NaN/Inf, absurd or projective transform never reaches the TLAS (render/GpuSafety.h).
        if (!finiteTransform(instance.model.data()) || !saneInstanceScale(instance.model.data())) {
            ++sanitize_.instancesRejected;
            continue;
        }
        // The BLAS cache identity: an animated mesh's vertex buffer changes every frame (its ring slot).
        const VkBuffer identity = instance.vertexIdentity != VK_NULL_HANDLE ? instance.vertexIdentity
                                                                            : instance.vertexBuffer;
        // Entity meshes copied from one another keep their uid (EntityMesh copies): the vertex buffer
        // tells them apart, so two meshes never share one entry (lane rm-pt fix: shared entries queued
        // several builds into one acceleration structure, a device loss).
        std::uint64_t key = instance.key == kStaticKey
            ? kStaticKey
            : mixHash(instance.key, static_cast<std::uint64_t>(reinterpret_cast<std::uintptr_t>(identity)));
        // An entry another instance already described differently this frame keeps that description: this
        // one takes another key (otherwise the entry changes under a queued build, whose geometry then
        // no longer matches the size it was created with: a device loss on lev_m40aa).
        // KOTOR_RT_PHASE=static: an animated mesh's BLAS is built once, like the area's (one copy, no refit).
        const bool dynamic = instance.dynamic && rtPhase() != "static";
        bool keyFree = false;
        for (std::uint64_t salt = 1; salt <= 64u; ++salt) {
            const auto found = blas_.find(key);
            if (found == blas_.end() || found->second.lastUsed != frameNumber_
                || (found->second.vertexBuffer == identity && found->second.indexBuffer == instance.indexBuffer
                    && found->second.vertexCount == instance.vertexCount && found->second.signature == signature
                    && found->second.dynamic == dynamic)) {
                keyFree = true;
                break;
            }
            key = mixHash(key, salt);
        }
        if (!keyFree) {
            continue; // no entry left that this frame has not described differently: the rays skip this mesh
        }
        BlasEntry& entry = blas_[key];
        if (entry.vertexBuffer != identity || entry.indexBuffer != instance.indexBuffer
            || entry.vertexCount != instance.vertexCount || entry.signature != signature
            || entry.dynamic != dynamic) {
            retireEntry(entry);
            entry.vertexBuffer = identity;
            entry.indexBuffer = instance.indexBuffer;
            entry.vertexCount = instance.vertexCount;
            entry.signature = signature;
            entry.dynamic = dynamic;
            // Every triangle a part holds is checked on the CPU copy, once per (re)build of the entry (and again
            // for a dynamic mesh at each new revision, below): an index must name a vertex (the build's maxVertex,
            // and the records' vertex reads in the shaders), and no position may be NaN/Inf or absurdly far
            // (render/GpuSafety.h checkTriangles). A part with any such triangle stays out of the BLAS.
            entry.parts.clear();
            const bool cpuCopy = instance.indices != nullptr && instance.indices->size() == instance.indexCount
                && instance.vertices != nullptr && instance.vertices->size() == instance.vertexCount;
            GeometryCheck meshCheck;
            // KOTOR_GPU_DEBUG_NAN_GEOMETRY=<n> (the sanitising test): every n-th mesh is checked as if its first
            // triangle had a NaN vertex. Only the checked copy is poisoned; nothing poisoned is uploaded.
            static const std::uint32_t nanEvery = [] {
                const std::string text = gpuSafetyEnv("KOTOR_GPU_DEBUG_NAN_GEOMETRY");
                return text.empty() ? 0u : static_cast<std::uint32_t>(std::strtoul(text.c_str(), nullptr, 10));
            }();
            static std::uint32_t nanCounter = 0;
            std::vector<kotor::SceneVertex> poisoned;
            const float* positions = cpuCopy ? &(*instance.vertices)[0].position.x : nullptr;
            if (cpuCopy && nanEvery != 0 && !parts.empty() && ++nanCounter % nanEvery == 0) {
                poisoned = *instance.vertices;
                poisoned[(*instance.indices)[parts.front().firstIndex]].position.x
                    = std::numeric_limits<float>::quiet_NaN();
                positions = &poisoned[0].position.x;
            }
            for (const Part& part : parts) {
                bool accepted = cpuCopy;
                if (cpuCopy) {
                    const GeometryCheck check = checkTriangles(positions,
                                                               sizeof(kotor::SceneVertex), instance.vertexCount,
                                                               instance.indices->data(), part.firstIndex, part.indexCount);
                    meshCheck.add(check);
                    accepted = !check.rejected();
                }
                if (accepted) {
                    entry.parts.push_back(part);
                } else {
                    ++sanitize_.partsRejected;
                }
            }
            sanitize_.geometry.add(meshCheck);
            if (entry.parts.size() != parts.size() && !rangeLogged_) {
                rangeLogged_ = true;
                logWarn(concat("remaster: ", parts.size() - entry.parts.size(), " of ", parts.size(),
                               " batches of a mesh left out of ray tracing: ",
                               cpuCopy ? meshCheck.describe() : std::string("no CPU copy to check its indices")));
            }
            // The BLAS inputs leave out triangles with a repeated index or (near-)zero area: they can never be
            // hit, and a degenerate or sliver triangle is what a hardware BVH builder handles worst. Raster
            // drawing keeps the mesh's own index buffer; the BLAS and the hit shading read the filtered list.
            if (!entry.parts.empty() && !filterRtTriangles(instance, entry)) {
                entry.parts.clear(); // no memory for the list: the mesh stays out of the rays
            }
            if (entry.parts.empty()) {
                // The entry under its own key (instance.key is only the seed of `key`): left in place, the next
                // frame would find it matching and build a BLAS with no geometry.
                ++sanitize_.meshesRejected;
                retireEntry(entry);
                blas_.erase(key);
                continue;
            }
            sanitized_[key] = SanitizedMesh{instance.revision, instance.vertices->data(), false, {}};
            static thread_local std::vector<VkAccelerationStructureGeometryKHR> geometry;
            static thread_local std::vector<std::uint32_t> counts;
            geometry.clear();
            counts.clear();
            describeGeometry(entry, instance.vertexBuffer, geometry, counts);
            VkAccelerationStructureBuildGeometryInfoKHR info{};
            info.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_GEOMETRY_INFO_KHR;
            info.type = VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;
            info.flags = entry.dynamic ? (VK_BUILD_ACCELERATION_STRUCTURE_ALLOW_UPDATE_BIT_KHR
                                          | VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_BUILD_BIT_KHR)
                                       : VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_TRACE_BIT_KHR;
            info.mode = VK_BUILD_ACCELERATION_STRUCTURE_MODE_BUILD_KHR;
            info.geometryCount = static_cast<std::uint32_t>(geometry.size());
            info.pGeometries = geometry.data();
            VkAccelerationStructureBuildSizesInfoKHR sizes{};
            sizes.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR;
            vkGetAccelerationStructureBuildSizesKHR(device_, VK_ACCELERATION_STRUCTURE_BUILD_TYPE_DEVICE_KHR, &info,
                                                    counts.data(), &sizes);
            entry.storage = sizes.accelerationStructureSize;
            entry.buildScratch = sizes.buildScratchSize;
            entry.updateScratch = sizes.updateScratchSize;
        } else {
            // Textures may change without the geometry changing: take the new material data for the parts
            // the BLAS holds (same order; a part the index check dropped stays out).
            std::size_t next = 0;
            for (Part& held : entry.parts) {
                while (next < parts.size()
                       && (parts[next].sourceFirst != held.sourceFirst || parts[next].sourceCount != held.sourceCount)) {
                    ++next;
                }
                if (next < parts.size()) {
                    // The material only: the range stays the one in the filtered list.
                    const std::uint32_t first = held.firstIndex;
                    const std::uint32_t count = held.indexCount;
                    held = parts[next++];
                    held.firstIndex = first;
                    held.indexCount = count;
                }
            }
        }
        entry.lastUsed = frameNumber_;
        Blas& blas = entry.copies[entry.dynamic ? slot_ : 0u];
        bool build = !blas.built;
        bool update = false;
        if (!build && entry.dynamic && blas.revision != instance.revision) {
            update = blas.updates < 64u;
            build = !update; // a refit slowly loses quality: rebuild now and then
        }
        if ((build || update) && entry.dynamic) {
            // An animated mesh's vertices change with its revision: checked again before a build or refit reads
            // them (a skinning NaN must not reach the BLAS). Rejected: out of the TLAS this frame.
            SanitizedMesh& seen = sanitized_[key];
            const bool cpuCopy = instance.vertices != nullptr && instance.vertices->size() == instance.vertexCount
                && instance.indices != nullptr && instance.indices->size() == instance.indexCount;
            if (seen.revision != instance.revision || seen.vertices != (cpuCopy ? instance.vertices->data() : nullptr)) {
                seen.revision = instance.revision;
                seen.vertices = cpuCopy ? instance.vertices->data() : nullptr;
                seen.rejected = !cpuCopy;
                for (std::size_t p = 0; cpuCopy && p < entry.parts.size() && !seen.rejected; ++p) {
                    const GeometryCheck check = checkTriangles(&(*instance.vertices)[0].position.x,
                                                               sizeof(kotor::SceneVertex), instance.vertexCount,
                                                               instance.indices->data(), entry.parts[p].sourceFirst,
                                                               entry.parts[p].sourceCount);
                    if (check.rejected()) {
                        sanitize_.geometry.add(check);
                        seen.rejected = true;
                    }
                }
                if (seen.rejected) {
                    ++sanitize_.meshesRejected;
                }
            }
            if (seen.rejected) {
                continue;
            }
        }
        if (build) {
            std::uint64_t triangles = 0;
            for (const Part& part : entry.parts) {
                triangles += part.indexCount / 3u;
            }
            if (buildTriangles_ > 0 && buildTriangles_ + triangles > kBlasBuildTrianglesPerFrame) {
                ++buildsDeferred_; // built in a later frame; out of this frame's TLAS
                continue;
            }
            buildTriangles_ += triangles;
        }
        if (build || update) {
            // The sizes of exactly the geometry this build describes (lane rm-pt: a stale size let a
            // build overrun its acceleration structure, a device loss).
            std::vector<VkAccelerationStructureGeometryKHR> sized;
            std::vector<std::uint32_t> sizedCounts;
            describeGeometry(entry, instance.vertexBuffer, sized, sizedCounts);
            VkAccelerationStructureBuildGeometryInfoKHR sizeInfo{};
            sizeInfo.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_GEOMETRY_INFO_KHR;
            sizeInfo.type = VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;
            sizeInfo.flags = entry.dynamic ? (VK_BUILD_ACCELERATION_STRUCTURE_ALLOW_UPDATE_BIT_KHR
                                              | VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_BUILD_BIT_KHR)
                                           : VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_TRACE_BIT_KHR;
            sizeInfo.mode = VK_BUILD_ACCELERATION_STRUCTURE_MODE_BUILD_KHR;
            sizeInfo.geometryCount = static_cast<std::uint32_t>(sized.size());
            sizeInfo.pGeometries = sized.data();
            VkAccelerationStructureBuildSizesInfoKHR sizes{};
            sizes.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR;
            vkGetAccelerationStructureBuildSizesKHR(device_, VK_ACCELERATION_STRUCTURE_BUILD_TYPE_DEVICE_KHR, &sizeInfo,
                                                    sizedCounts.data(), &sizes);
            entry.storage = sizes.accelerationStructureSize;
            entry.buildScratch = sizes.buildScratchSize;
            entry.updateScratch = sizes.updateScratchSize;
        }
        if ((build || update) && blas.handle != VK_NULL_HANDLE && blas.storage < entry.storage) {
            static int logged = 0;
            if (logged++ < 8) {
                logWarn(concat("remaster BLAS: key ", key, " storage ", blas.storage, " < ", entry.storage, update ? " (refit)" : "",
                               " parts ", entry.parts.size(), " vertices ", entry.vertexCount));
            }
            retire(blas); // created for smaller geometry: a build into it would overrun it
            build = true;
            update = false;
        }
        if (build && blas.handle == VK_NULL_HANDLE) {
            std::string error;
            if (!createBuffer(entry.storage,
                              VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_STORAGE_BIT_KHR
                                  | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                              VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, blas.buffer, blas.memory, error)) {
                logError(concat("remaster BLAS: ", error));
                continue;
            }
            VkAccelerationStructureCreateInfoKHR create{};
            create.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_CREATE_INFO_KHR;
            create.buffer = blas.buffer;
            create.size = entry.storage;
            create.type = VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;
            if (vkCreateAccelerationStructureKHR(device_, &create, nullptr, &blas.handle) != VK_SUCCESS) {
                destroyBlas(blas);
                continue;
            }
            blas.storage = entry.storage;
            VkAccelerationStructureDeviceAddressInfoKHR address{};
            address.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_DEVICE_ADDRESS_INFO_KHR;
            address.accelerationStructure = blas.handle;
            blas.address = vkGetAccelerationStructureDeviceAddressKHR(device_, &address);
        }
        if ((build || update) && !queued.insert(&blas).second) {
            build = update = false; // the same geometry twice this frame: one build serves both
        }
        if (build || update) {
            const VkDeviceSize scratch = update ? entry.updateScratch : entry.buildScratch;
            builds.push_back({&entry, &blas, update, instance.revision, scratchTotal, geometries.size()});
            static thread_local std::vector<std::uint32_t> counts;
            counts.clear();
            describeGeometry(entry, instance.vertexBuffer, geometries, counts);
            for (std::size_t i = 0; i < entry.parts.size(); ++i) {
                VkAccelerationStructureBuildRangeInfoKHR range{};
                range.primitiveCount = counts[i];
                range.primitiveOffset = entry.parts[i].firstIndex * 4u;
                ranges.push_back(range);
            }
            scratchTotal += (scratch + scratchAlignment_ - 1u) / scratchAlignment_ * scratchAlignment_;
        }
        if (blas.handle != VK_NULL_HANDLE) {
            placed.push_back({&instance, &entry, &blas});
        }
    }
    for (const auto& [key, entry] : blas_) {
        blasBytes_ += entry.storage * (entry.dynamic ? slots_ : 1u);
    }
    // Meshes gone for a while (despawned creatures, unequipped items) let their BLAS go.
    for (auto it = blas_.begin(); it != blas_.end();) {
        if (it->second.lastUsed + 120u < frameNumber_) {
            retireEntry(it->second);
            sanitized_.erase(it->first);
            it = blas_.erase(it);
        } else {
            ++it;
        }
    }

    // TLAS sizes.
    const std::uint32_t instanceCount = static_cast<std::uint32_t>(placed.size());
    lastInstanceCount_ = instanceCount;
    smallInstances_ = 0;
    if (data.tlasCapacity < std::max(instanceCount, 1u)) {
        retire(data.tlas);
        data.tlasCapacity = std::max(64u, instanceCount * 2u);
    }
    VkAccelerationStructureGeometryKHR tlasGeometry{};
    tlasGeometry.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_KHR;
    tlasGeometry.geometryType = VK_GEOMETRY_TYPE_INSTANCES_KHR;
    tlasGeometry.geometry.instances.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_INSTANCES_DATA_KHR;
    VkAccelerationStructureBuildGeometryInfoKHR tlasInfo{};
    tlasInfo.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_GEOMETRY_INFO_KHR;
    tlasInfo.type = VK_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL_KHR;
    tlasInfo.flags = VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_TRACE_BIT_KHR;
    tlasInfo.mode = VK_BUILD_ACCELERATION_STRUCTURE_MODE_BUILD_KHR;
    tlasInfo.geometryCount = 1;
    tlasInfo.pGeometries = &tlasGeometry;
    VkAccelerationStructureBuildSizesInfoKHR tlasSizes{};
    tlasSizes.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR;
    vkGetAccelerationStructureBuildSizesKHR(device_, VK_ACCELERATION_STRUCTURE_BUILD_TYPE_DEVICE_KHR, &tlasInfo,
                                            &data.tlasCapacity, &tlasSizes);
    if (data.tlas.handle != VK_NULL_HANDLE && data.tlas.storage < tlasSizes.accelerationStructureSize) {
        static int logged = 0;
        if (logged++ < 4) {
            logWarn(concat("remaster TLAS: storage ", data.tlas.storage, " < ", tlasSizes.accelerationStructureSize,
                           " for ", data.tlasCapacity, " instances"));
        }
        retire(data.tlas);
    }
    if (data.tlas.handle == VK_NULL_HANDLE) {
        std::string error;
        if (!createBuffer(tlasSizes.accelerationStructureSize,
                          VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_STORAGE_BIT_KHR | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                          VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, data.tlas.buffer, data.tlas.memory, error)) {
            logError(concat("remaster TLAS: ", error));
            return;
        }
        VkAccelerationStructureCreateInfoKHR create{};
        create.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_CREATE_INFO_KHR;
        create.buffer = data.tlas.buffer;
        create.size = tlasSizes.accelerationStructureSize;
        create.type = VK_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL_KHR;
        if (vkCreateAccelerationStructureKHR(device_, &create, nullptr, &data.tlas.handle) != VK_SUCCESS) {
            destroyBlas(data.tlas);
            return;
        }
        data.tlas.storage = tlasSizes.accelerationStructureSize;
    }
    const VkDeviceSize tlasScratchOffset = scratchTotal;
    scratchTotal += (tlasSizes.buildScratchSize + scratchAlignment_ - 1u) / scratchAlignment_ * scratchAlignment_;
    scratchTotal += scratchAlignment_; // room to align the base address
    VkDeviceSize scratchCapacity = data.scratchCapacity;
    if (!ensureBuffer(scratchTotal, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                      data.scratchBuffer, data.scratchMemory, nullptr, scratchCapacity, true)) {
        return;
    }
    if (scratchCapacity != data.scratchCapacity || data.scratchAddress == 0) {
        data.scratchCapacity = scratchCapacity;
        data.scratchAddress = bufferAddress(data.scratchBuffer);
    }
    const VkDeviceAddress scratchBase = (data.scratchAddress + scratchAlignment_ - 1u) / scratchAlignment_ * scratchAlignment_;

    // Instances and geometry records.
    std::size_t recordCount = 0;
    for (const Placed& p : placed) {
        recordCount += p.entry->parts.size();
    }
    VkDeviceSize instanceBytes = static_cast<VkDeviceSize>(std::max(instanceCount, 1u))
        * sizeof(VkAccelerationStructureInstanceKHR);
    VkDeviceSize instanceCapacity = static_cast<VkDeviceSize>(data.instanceCapacity) * sizeof(VkAccelerationStructureInstanceKHR);
    if (!ensureBuffer(instanceBytes,
                      VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_BIT_KHR
                          | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                      data.instanceBuffer, data.instanceMemory, &data.instanceMapped, instanceCapacity, false)) {
        return;
    }
    data.instanceCapacity = static_cast<std::uint32_t>(instanceCapacity / sizeof(VkAccelerationStructureInstanceKHR));
    if (!ensureBuffer(std::max<VkDeviceSize>(recordCount, 1u) * sizeof(GeomRecord), VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
                      data.recordBuffer, data.recordMemory, &data.recordMapped, data.recordCapacity, false)) {
        return;
    }
    auto* out = static_cast<VkAccelerationStructureInstanceKHR*>(data.instanceMapped);
    auto* records = static_cast<GeomRecord*>(data.recordMapped);
    if (pathTracer_) {
        pathTracer_->beginMaterials(slot_, recordCount);
    }
    std::uint32_t recordBase = 0;
    for (std::uint32_t i = 0; i < instanceCount; ++i) {
        const Placed& p = placed[i];
        VkAccelerationStructureInstanceKHR instance{};
        for (int row = 0; row < 3; ++row) {
            for (int column = 0; column < 4; ++column) {
                instance.transform.matrix[row][column] = p.instance->model[static_cast<std::size_t>(column * 4 + row)];
            }
        }
        instance.instanceCustomIndex = recordBase & 0xFFFFFFu;
        instance.mask = p.instance->dynamic ? kMaskDynamic : kMaskStatic;
        if (p.instance->dynamic && p.instance->key != kStaticKey && p.instance->meshBox.valid()) {
            const CullBox& box = p.instance->meshBox;
            const kotor::Vec3 half{(box.high.x - box.low.x) * 0.5f - kMeshBoxPad, (box.high.y - box.low.y) * 0.5f - kMeshBoxPad,
                                   (box.high.z - box.low.z) * 0.5f - kMeshBoxPad};
            const float radius = std::sqrt(std::max(half.x, 0.0f) * std::max(half.x, 0.0f)
                                           + std::max(half.y, 0.0f) * std::max(half.y, 0.0f)
                                           + std::max(half.z, 0.0f) * std::max(half.z, 0.0f));
            if (radius < kSmallInstanceRadius) {
                instance.mask = kMaskSmall;
                ++smallInstances_;
            }
        }
        instance.instanceShaderBindingTableRecordOffset = 0;
        instance.flags = VK_GEOMETRY_INSTANCE_TRIANGLE_FACING_CULL_DISABLE_BIT_KHR;
        instance.accelerationStructureReference = p.blas->address;
        if (const char* bad = checkTlasInstance(p, queued, instance)) {
            // Out of the traversal: a reference of 0 is an inactive instance (VK_KHR_acceleration_structure).
            ++asRefused_;
            if (asRefusedLogged_ < 16) {
                ++asRefusedLogged_;
                logError(concat("remaster AS check: frame ", frameNumber_, " TLAS instance ", i, " (key ", p.instance->key,
                                p.entry->dynamic ? concat(", dynamic copy ", slot_) : std::string(", static"),
                                ") refused: ", bad));
            }
            instance.accelerationStructureReference = 0;
            instance.mask = 0;
        }
        ++asChecked_;
        out[i] = instance;
        // This frame's vertices (the slot the BLAS was built or refit from) and the filtered triangle list.
        const VkDeviceAddress vertices = bufferAddress(p.instance->vertexBuffer);
        const VkDeviceAddress indices = bufferAddress(p.entry->rtIndices.buffer);
        for (const Part& part : p.entry->parts) {
            GeomRecord record;
            record.vertices = vertices;
            record.indices = indices;
            record.firstIndex = part.firstIndex;
            record.texture = part.texture;
            record.lightmap = part.lightmap;
            record.flags = part.flags;
            record.alphaRef = part.alphaRef;
            record.envmap = part.envmap;
            record.bumpmap = part.bumpmap;
            record.bumpSpecular = part.bumpSpecular;
            std::memcpy(record.diffuse, part.diffuse.data(), sizeof(record.diffuse));
            record.indexEnd = part.firstIndex + part.indexCount;
            record.vertexCount = p.entry->vertexCount;
            record.surfaces = surfaceTable_;
            if (pathTracer_ && part.batch < p.instance->batches->size()) {
                pathTracer_->writeMaterial(recordBase, (*p.instance->batches)[part.batch], part.flags,
                                           p.instance->key == kStaticKey);
            }
            records[recordBase++] = record;
        }
    }

    // BLAS builds and refits, then the TLAS.
    static thread_local std::vector<VkAccelerationStructureBuildGeometryInfoKHR> infos;
    static thread_local std::vector<const VkAccelerationStructureBuildRangeInfoKHR*> rangePointers;
    infos.assign(builds.size(), VkAccelerationStructureBuildGeometryInfoKHR{});
    rangePointers.assign(builds.size(), nullptr);
    for (std::size_t i = 0; i < builds.size(); ++i) {
        const Build& b = builds[i];
        VkAccelerationStructureBuildGeometryInfoKHR& info = infos[i];
        info.sType = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_GEOMETRY_INFO_KHR;
        info.type = VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;
        info.flags = b.entry->dynamic ? (VK_BUILD_ACCELERATION_STRUCTURE_ALLOW_UPDATE_BIT_KHR
                                         | VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_BUILD_BIT_KHR)
                                      : VK_BUILD_ACCELERATION_STRUCTURE_PREFER_FAST_TRACE_BIT_KHR;
        info.mode = b.update ? VK_BUILD_ACCELERATION_STRUCTURE_MODE_UPDATE_KHR : VK_BUILD_ACCELERATION_STRUCTURE_MODE_BUILD_KHR;
        info.srcAccelerationStructure = b.update ? b.blas->handle : VK_NULL_HANDLE;
        info.dstAccelerationStructure = b.blas->handle;
        info.geometryCount = static_cast<std::uint32_t>(b.entry->parts.size());
        info.pGeometries = geometries.data() + b.geometryFirst;
        info.scratchData.deviceAddress = scratchBase + b.scratchOffset;
        rangePointers[i] = ranges.data() + b.geometryFirst;
        b.blas->built = true;
        b.blas->revision = b.revision;
        b.blas->updates = b.update ? b.blas->updates + 1u : 0u;
        if (b.update) {
            ++blasUpdates_;
        } else {
            ++blasBuilds_;
        }
    }
    const bool buildOnly = rtPhase() == "build";
    traceHeld_ = buildOnly || buildsDeferred_ > 0 || buildTriangles_ >= kBlasHoldTriangles;
    if ((!builds.empty() || buildsDeferred_ > 0) && (asStatsLogged_ < 6 || buildTriangles_ >= kBlasHoldTriangles)
        && asStatsLogged_ < 64) {
        ++asStatsLogged_;
        std::size_t fullBuilds = 0;
        VkDeviceSize largestStorage = 0;
        VkDeviceSize largestScratch = 0;
        std::uint64_t largestTriangles = 0;
        for (const Build& b : builds) {
            fullBuilds += b.update ? 0u : 1u;
            std::uint64_t triangles = 0;
            for (const Part& part : b.entry->parts) {
                triangles += part.indexCount / 3u;
            }
            largestTriangles = std::max(largestTriangles, triangles);
            largestStorage = std::max(largestStorage, b.entry->storage);
            largestScratch = std::max(largestScratch, b.update ? b.entry->updateScratch : b.entry->buildScratch);
        }
        logInfo(concat("remaster AS frame ", frameNumber_, scene_ != nullptr ? concat(" on ", scene_->module) : std::string(),
                       ": builds ", fullBuilds, " (", buildTriangles_, " triangles) refits ", builds.size() - fullBuilds,
                       " deferred ", buildsDeferred_, ", largest BLAS ", largestTriangles, " triangles ",
                       largestStorage / 1024u, " KiB storage ", largestScratch / 1024u, " KiB scratch, scratch total ",
                       scratchTotal / 1024u, " KiB, TLAS instances ", instanceCount, " (checked ", asChecked_, " so far, refused ",
                       asRefused_, "), BLAS cached ", blas_.size(),
                       traceHeld_ ? (buildOnly ? ", no rays (KOTOR_RT_PHASE=build)" : ", no rays this frame")
                                  : (rtPhase().empty() ? "" : concat(", KOTOR_RT_PHASE=", rtPhase()))));
    }
    if (!infos.empty()) {
        vkCmdBuildAccelerationStructuresKHR(commandBuffer, static_cast<std::uint32_t>(infos.size()), infos.data(),
                                            rangePointers.data());
        VkMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        barrier.srcAccessMask = VK_ACCESS_ACCELERATION_STRUCTURE_WRITE_BIT_KHR;
        barrier.dstAccessMask = VK_ACCESS_ACCELERATION_STRUCTURE_READ_BIT_KHR | VK_ACCESS_ACCELERATION_STRUCTURE_WRITE_BIT_KHR;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_ACCELERATION_STRUCTURE_BUILD_BIT_KHR,
                             VK_PIPELINE_STAGE_ACCELERATION_STRUCTURE_BUILD_BIT_KHR, 0, 1, &barrier, 0, nullptr, 0,
                             nullptr);
    }
    tlasGeometry.geometry.instances.data.deviceAddress = bufferAddress(data.instanceBuffer);
    tlasInfo.dstAccelerationStructure = data.tlas.handle;
    tlasInfo.scratchData.deviceAddress = scratchBase + tlasScratchOffset;
    VkAccelerationStructureBuildRangeInfoKHR tlasRange{};
    tlasRange.primitiveCount = instanceCount;
    const VkAccelerationStructureBuildRangeInfoKHR* tlasRangePointer = &tlasRange;
    vkCmdBuildAccelerationStructuresKHR(commandBuffer, 1, &tlasInfo, &tlasRangePointer);
    data.recordCount = recordBase;
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_ACCELERATION_STRUCTURE_WRITE_BIT_KHR;
    barrier.dstAccessMask = VK_ACCESS_ACCELERATION_STRUCTURE_READ_BIT_KHR;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_ACCELERATION_STRUCTURE_BUILD_BIT_KHR,
                         VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1, &barrier,
                         0, nullptr, 0, nullptr);
    data.hasFrame = true;
}

// lights[] and emissive[] (shaders/rt/rt_lights.glsl). Every glowing triangle is gathered from the
// meshes' CPU copies with KotOR's own material data:
//   - a batch whose vertices carry self-illumination (screens, lamp fixtures): texel x self-illumination;
//   - an additive batch (lightsaber blades, glows): texel x alpha x the vertex colour (white without one);
//   - an additive particle batch (force powers, sparks, fire): texel x alpha x the particle's colour.
// A self-illuminated triangle within 0.75 of an area light is that light's fixture: its triangles are
// the light's shape for soft shadows. The list is grouped by light, the free triangles last.
void VulkanRemaster::writeLights(const kotor::Scene& scene, const std::vector<RemasterInstance>& instances)
{
    SlotResources& data = slotData_[slot_];
    const std::size_t white = textureViews_.empty() ? 0u : textureViews_.size() - 1u;
    const float strength = std::max(settings_.emissiveStrength, 0.0f);

    struct Gathered {
        RtEmissive triangle{};
        kotor::Vec3 centre{};
        bool fixture = false; // self-illuminated (may belong to a light)
        float glow = 0.0f;    // the strongest self-illumination channel (diagnostics)
        std::uint32_t owner = UINT32_MAX;
    };
    static thread_local std::vector<Gathered> gathered;
    gathered.clear();
    // `facing`: the vertex normals' sum (world space). The shaders take a triangle's normal from its
    // winding, which KotOR does not keep consistent: the corners are swapped so the winding agrees with
    // the normals the geometry is lit with.
    const auto add = [&](const kotor::Vec3 (&corners3)[3], const kotor::Vec2 (&uvs3)[3], std::uint32_t texture,
                         std::uint32_t flags, kotor::Vec3 colour, bool fixture, kotor::Vec3 facing,
                         float threshold = 0.0f) {
        if (gathered.size() >= kMaxEmissive || colour.x + colour.y + colour.z <= 1e-3f) {
            return;
        }
        // NaN/Inf or absurd corners, UVs or radiance never reach emissive[] (render/GpuSafety.h): a NaN area or
        // radiance passes every comparison above and would poison the light CDF.
        if (!saneVec3(corners3[0].x, corners3[0].y, corners3[0].z) || !saneVec3(corners3[1].x, corners3[1].y, corners3[1].z)
            || !saneVec3(corners3[2].x, corners3[2].y, corners3[2].z) || !std::isfinite(colour.x)
            || !std::isfinite(colour.y) || !std::isfinite(colour.z) || colour.x < 0.0f || colour.y < 0.0f
            || colour.z < 0.0f || !std::isfinite(uvs3[0].x + uvs3[0].y + uvs3[1].x + uvs3[1].y + uvs3[2].x + uvs3[2].y)) {
            ++sanitize_.emissiveRejected;
            return;
        }
        kotor::Vec3 p[3] = {corners3[0], corners3[1], corners3[2]};
        kotor::Vec2 uv[3] = {uvs3[0], uvs3[1], uvs3[2]};
        const kotor::Vec3 e1 = p[1] - p[0];
        const kotor::Vec3 e2 = p[2] - p[0];
        const kotor::Vec3 n{e1.y * e2.z - e1.z * e2.y, e1.z * e2.x - e1.x * e2.z, e1.x * e2.y - e1.y * e2.x};
        const float area = 0.5f * kotor::length(n);
        if (area < 1e-6f) {
            return;
        }
        if (n.x * facing.x + n.y * facing.y + n.z * facing.z < 0.0f) {
            std::swap(p[1], p[2]);
            std::swap(uv[1], uv[2]);
        }
        Gathered g;
        RtEmissive& t = g.triangle;
        float* corners[3] = {t.p0, t.p1, t.p2};
        for (int i = 0; i < 3; ++i) {
            float* c = corners[i];
            c[0] = p[i].x;
            c[1] = p[i].y;
            c[2] = p[i].z;
        }
        t.p0[3] = area;
        std::memcpy(&t.p1[3], &texture, sizeof(float));
        std::memcpy(&t.p2[3], &flags, sizeof(float));
        t.uv01[0] = uv[0].x;
        t.uv01[1] = uv[0].y;
        t.uv01[2] = uv[1].x;
        t.uv01[3] = uv[1].y;
        t.uv2[0] = uv[2].x;
        t.uv2[1] = uv[2].y;
        t.radiance[0] = colour.x * strength;
        t.radiance[1] = colour.y * strength;
        t.radiance[2] = colour.z * strength;
        t.radiance[3] = threshold;
        g.centre = (p[0] + p[1] + p[2]) * (1.0f / 3.0f);
        g.fixture = fixture;
        g.glow = std::max({colour.x, colour.y, colour.z});
        gathered.push_back(g);
    };
    const auto transform = [](const std::array<float, 16>& m, kotor::Vec3 v) {
        return kotor::Vec3{m[0] * v.x + m[4] * v.y + m[8] * v.z + m[12], m[1] * v.x + m[5] * v.y + m[9] * v.z + m[13],
                           m[2] * v.x + m[6] * v.y + m[10] * v.z + m[14]};
    };

    std::size_t skyBatches = 0; // self-illuminated sky batches left out (logged with the breakdown)
    if (modes_.rtEmissive || modes_.softShadows || modes_.pathTracing) {
        for (const RemasterInstance& instance : instances) {
            if (instance.batches == nullptr || instance.vertices == nullptr || instance.indices == nullptr
                || !finiteTransform(instance.model.data())) {
                continue;
            }
            const std::vector<kotor::SceneVertex>& vertices = *instance.vertices;
            const std::vector<std::uint32_t>& indices = *instance.indices;
            // A lit saber blade (render/SaberLights.h) glows brighter than the white of other additive surfaces.
            const bool litBlade = instance.dynamic
                && std::any_of(saberLights_.begin(), saberLights_.end(),
                               [&](const SaberBladeLight& saber) { return saber.mesh == instance.key; });
            for (const kotor::TextureBatch& batch : *instance.batches) {
                if (batch.indexCount < 3u || batch.texture >= white || batch.texture >= textureCapacity_
                    || batch.shell != 0u || !batch.depthTest || batch.maxDistance > 0.0f) {
                    continue;
                }
                const bool additive = batch.blend == kotor::BlendMode::Additive;
                // The area's sky: a model whose header turns fog off (MDL header byte 83, retail's mesh draw at
                // 0x4739a7; Geometry.cpp affectedByFog_). Its full self-illumination is how retail draws the sky
                // unlit, not a light: the sky's light is GI's sky term. Room and placeable meshes keep fog on.
                if (!additive && batch.noFog) {
                    skyBatches += 1u;
                    continue;
                }
                // A remaster emitter (the surface table: a light, sign or screen, docs/remaster/materials.md): every
                // triangle glows with the table's strength through its texel mask, lightmapped or not (retail zeroes
                // a lightmapped mesh's self-illumination, which leaves the Endar Spire's tube panels out otherwise).
                // The rt_emissive pass reads the radiance display encoded (texel x radiance), the path tracer
                // linearises it: strength^(1/2.2) gives texel_linear x strength there. Never the sky.
                float emitStrength = 0.0f;
                float emitThreshold = 0.0f;
                std::uint32_t emitFlags = kEmissiveMasked;
                if (!additive && surfaceRecords_ != nullptr && batch.texture < surfaceRecords_->size()) {
                    const kotor::GpuSurfaceMaterial& surface = (*surfaceRecords_)[batch.texture];
                    if (surface.emission != 0u && surface.surface != static_cast<std::uint32_t>(kotor::SurfaceClass::Sky)) {
                        const std::array<float, 2> emission = kotor::unpackEmission(surface.emission);
                        emitStrength = std::isfinite(emission[0]) ? std::clamp(emission[0], 0.0f, 64.0f) : 0.0f;
                        emitThreshold = std::clamp(emission[1], 0.0f, 1.0f);
                        emitFlags |= (surface.flags & kotor::kSurfaceEmitChroma) != 0u ? kEmissiveChroma : 0u;
                    }
                }
                if (!additive && emitterOverrides_ != nullptr) {
                    if (const auto found = emitterOverrides_->find(&batch); found != emitterOverrides_->end()) {
                        const kotor::EmitterOverride& lamp = found->second;
                        emitStrength = std::isfinite(lamp.strength) ? std::clamp(lamp.strength, 0.0f, 64.0f) : 0.0f;
                        emitThreshold = std::clamp(lamp.threshold, 0.0f, 1.0f);
                        emitFlags = kEmissiveMasked | (lamp.chroma ? kEmissiveChroma : 0u);
                        if (emitStrength <= 0.0f) {
                            continue; // a lamp switched off: its geometry gives no light
                        }
                    }
                }
                const float emitScale = emitStrength > 0.0f ? std::pow(emitStrength, 1.0f / 2.2f) : 0.0f;
                const std::size_t end = std::min<std::size_t>(batch.firstIndex + batch.indexCount, indices.size());
                for (std::size_t i = batch.firstIndex; i + 2u < end; i += 3u) {
                    const std::uint32_t a = indices[i];
                    const std::uint32_t b = indices[i + 1u];
                    const std::uint32_t c = indices[i + 2u];
                    if (a >= vertices.size() || b >= vertices.size() || c >= vertices.size()) {
                        continue;
                    }
                    const kotor::SceneVertex* v[3] = {&vertices[a], &vertices[b], &vertices[c]};
                    kotor::Vec3 glow = (v[0]->selfIllum + v[1]->selfIllum + v[2]->selfIllum) * (1.0f / 3.0f);
                    const bool selfLit = std::max({glow.x, glow.y, glow.z}) >= std::max(settings_.emissiveThreshold, 0.01f);
                    if (emitStrength > 0.0f) {
                        const kotor::Vec3 p[3] = {transform(instance.model, v[0]->position),
                                                  transform(instance.model, v[1]->position),
                                                  transform(instance.model, v[2]->position)};
                        const kotor::Vec2 uv[3] = {v[0]->uv, v[1]->uv, v[2]->uv};
                        const kotor::Vec3 normalSum = v[0]->normal + v[1]->normal + v[2]->normal;
                        const std::array<float, 16>& m = instance.model;
                        const kotor::Vec3 facing{m[0] * normalSum.x + m[4] * normalSum.y + m[8] * normalSum.z,
                                                 m[1] * normalSum.x + m[5] * normalSum.y + m[9] * normalSum.z,
                                                 m[2] * normalSum.x + m[6] * normalSum.y + m[10] * normalSum.z};
                        add(p, uv, batch.texture, emitFlags, kotor::Vec3{emitScale, emitScale, emitScale}, true, facing,
                            emitThreshold);
                        continue;
                    }
                    if (!additive && !selfLit) {
                        continue;
                    }
                    if (additive && !selfLit) {
                        glow = litBlade ? kotor::Vec3{kSaberEmissiveGain, kSaberEmissiveGain, kSaberEmissiveGain}
                                        : kotor::Vec3{1.0f, 1.0f, 1.0f};
                    }
                    const kotor::Vec3 p[3] = {transform(instance.model, v[0]->position),
                                              transform(instance.model, v[1]->position),
                                              transform(instance.model, v[2]->position)};
                    const kotor::Vec2 uv[3] = {v[0]->uv, v[1]->uv, v[2]->uv};
                    const kotor::Vec3 normalSum = v[0]->normal + v[1]->normal + v[2]->normal;
                    const std::array<float, 16>& m = instance.model;
                    const kotor::Vec3 facing{m[0] * normalSum.x + m[4] * normalSum.y + m[8] * normalSum.z,
                                             m[1] * normalSum.x + m[5] * normalSum.y + m[9] * normalSum.z,
                                             m[2] * normalSum.x + m[6] * normalSum.y + m[10] * normalSum.z};
                    add(p, uv, batch.texture, additive ? (kEmissiveAdditive | kEmissiveTwoSided) : 0u, glow,
                        !additive && selfLit, facing);
                }
            }
        }
        // Particles are world space already (Particles.cpp ParticleMesh): additive ones glow.
        const kotor::ParticleMesh& particles = scene.particleMesh;
        for (const kotor::TextureBatch& batch : particles.batches) {
            if (batch.blend != kotor::BlendMode::Additive || batch.texture >= white || batch.texture >= textureCapacity_
                || (waterHidden_ != nullptr && batch.texture < waterHidden_->size() && (*waterHidden_)[batch.texture] != 0u)) {
                continue;
            }
            const std::size_t end = std::min<std::size_t>(batch.firstIndex + batch.indexCount, particles.vertices.size());
            for (std::size_t i = batch.firstIndex; i + 2u < end; i += 3u) {
                const kotor::SceneVertex* v[3] = {&particles.vertices[i], &particles.vertices[i + 1u],
                                                  &particles.vertices[i + 2u]};
                const float alpha = (v[0]->alpha + v[1]->alpha + v[2]->alpha) * (1.0f / 3.0f);
                const kotor::Vec3 colour = (v[0]->selfIllum + v[1]->selfIllum + v[2]->selfIllum) * (alpha / 3.0f);
                const kotor::Vec3 p[3] = {v[0]->position, v[1]->position, v[2]->position};
                const kotor::Vec2 uv[3] = {v[0]->uv, v[1]->uv, v[2]->uv};
                add(p, uv, batch.texture, kEmissiveAdditive | kEmissiveParticle | kEmissiveTwoSided, colour, false,
                    kotor::Vec3{});
            }
        }
    }

    // The area lights, and their fixtures.
    static thread_local std::vector<RtLight> lights;
    lights.clear();
    lightIndex_.assign(scene.lights.size(), UINT32_MAX);
    static thread_local std::vector<std::size_t> sceneOf;
    sceneOf.clear();
    for (std::size_t i = 0; i < scene.lights.size(); ++i) {
        const kotor::Scene::WorldLight& light = scene.lights[i];
        if (light.ambientOnly || light.radius <= 0.0f || light.multiplier <= 0.0f
            || (light.colour.x <= 0.0f && light.colour.y <= 0.0f && light.colour.z <= 0.0f)) {
            continue;
        }
        // A light with a NaN/Inf or absurd position, colour, multiplier or radius never reaches lights[].
        if (!saneVec3(light.position.x, light.position.y, light.position.z)
            || !saneVec3(light.colour.x, light.colour.y, light.colour.z) || !saneValue(light.multiplier)
            || !saneValue(light.radius)) {
            ++sanitize_.lightsRejected;
            continue;
        }
        lightIndex_[i] = static_cast<std::uint32_t>(lights.size());
        sceneOf.push_back(i);
        RtLight out{};
        const float radius = std::max(light.radius, 0.1f);
        out.position[0] = light.position.x;
        out.position[1] = light.position.y;
        out.position[2] = light.position.z;
        out.position[3] = settings_.lightRadius;
        out.colour[0] = light.colour.x * light.multiplier;
        out.colour[1] = light.colour.y * light.multiplier;
        out.colour[2] = light.colour.z * light.multiplier;
        out.colour[3] = 9.0f / (2.0f * radius * radius);
        out.info[0] = (light.shadow ? kLightShadow : 0u) | (light.fading || light.dynamicType != 0 ? kLightDynamic : 0u);
        // The multiplier alone (float bits): retail lights creatures and placeables with the colour without it
        // (object binder 004a3f70; Material.cpp sampleLights), which the path tracer follows.
        std::memcpy(&out.info[3], &light.multiplier, sizeof(float));
        lights.push_back(out);
    }
    std::size_t fixtures = 0;
    for (const Gathered& g : gathered) {
        fixtures += g.fixture ? 1u : 0u;
    }
    if (fixtures * lights.size() <= 4'000'000u) {
        for (Gathered& g : gathered) {
            if (!g.fixture) {
                continue;
            }
            float best = 0.75f * 0.75f;
            for (std::size_t l = 0; l < lights.size(); ++l) {
                const kotor::Vec3 d = g.centre - scene.lights[sceneOf[l]].position;
                const float d2 = d.x * d.x + d.y * d.y + d.z * d.z;
                if (d2 < best) {
                    best = d2;
                    g.owner = static_cast<std::uint32_t>(l);
                }
            }
        }
    }
    // Once per scene: where the glowing triangles come from (texture, kind), for tuning and the log.
    if (!emissiveLogged_ && !gathered.empty()) {
        emissiveLogged_ = true;
        std::unordered_map<std::uint32_t, std::size_t> perTexture;
        std::unordered_map<std::uint32_t, float> glowSum;
        std::size_t selfLit = 0;
        std::size_t additive = 0;
        std::size_t particle = 0;
        for (const Gathered& g : gathered) {
            std::uint32_t texture = 0;
            std::uint32_t flags = 0;
            std::memcpy(&texture, &g.triangle.p1[3], sizeof(texture));
            std::memcpy(&flags, &g.triangle.p2[3], sizeof(flags));
            particle += (flags & kEmissiveParticle) != 0 ? 1u : 0u;
            additive += (flags & kEmissiveParticle) == 0 && (flags & kEmissiveAdditive) != 0 ? 1u : 0u;
            selfLit += (flags & kEmissiveAdditive) == 0 ? 1u : 0u;
            ++perTexture[texture];
            glowSum[texture] += g.glow;
        }
        std::vector<std::pair<std::size_t, std::uint32_t>> top;
        for (const auto& [texture, count] : perTexture) {
            top.emplace_back(count, texture);
        }
        std::sort(top.rbegin(), top.rend());
        std::string names;
        for (std::size_t i = 0; i < std::min<std::size_t>(top.size(), 6u); ++i) {
            const std::uint32_t texture = top[i].second;
            names += concat(" ", texture < scene.textures.size() ? scene.textures[texture].name : std::string("?"), "=",
                            top[i].first, "@", glowSum[texture] / static_cast<float>(top[i].first));
        }
        logInfo(concat("remaster: emissive triangles ", gathered.size(), " (self-illuminated ", selfLit, ", additive ",
                       additive, ", particles ", particle, "; sky batches left out ", skyBatches, "); most from:",
                       names));
    }
    std::stable_sort(gathered.begin(), gathered.end(),
                     [](const Gathered& a, const Gathered& b) { return a.owner < b.owner; });
    for (std::size_t i = 0; i < gathered.size(); ++i) {
        const std::uint32_t owner = gathered[i].owner;
        if (owner == UINT32_MAX) {
            break;
        }
        if (lights[owner].info[2] == 0u) {
            lights[owner].info[1] = static_cast<std::uint32_t>(i);
        }
        ++lights[owner].info[2];
    }
    // The lit lightsaber blades (render/SaberLights.h), after the area's lights: points along each blade, casting,
    // moving. Their sphere is the blade's thickness. The blade's own triangles are additive, which the acceleration
    // structures leave out, so a blade never shadows its own light.
    const std::size_t areaLights = lights.size();
    for (const SaberBladeLight& saber : saberLights_) {
        if (!saneVec3(saber.position.x, saber.position.y, saber.position.z)
            || !saneVec3(saber.colour.x, saber.colour.y, saber.colour.z) || !saneValue(saber.radius)) {
            ++sanitize_.lightsRejected;
            continue;
        }
        RtLight out{};
        out.position[0] = saber.position.x;
        out.position[1] = saber.position.y;
        out.position[2] = saber.position.z;
        out.position[3] = kSaberSourceRadius;
        out.colour[0] = saber.colour.x;
        out.colour[1] = saber.colour.y;
        out.colour[2] = saber.colour.z;
        out.colour[3] = 9.0f / (2.0f * saber.radius * saber.radius);
        out.info[0] = kLightShadow | kLightDynamic;
        const float multiplier = 1.0f;
        std::memcpy(&out.info[3], &multiplier, sizeof(float));
        lights.push_back(out);
    }

    lightCount_ = static_cast<std::uint32_t>(lights.size());
    emissiveCount_ = modes_.rtEmissive || modes_.softShadows || modes_.pathTracing
        ? static_cast<std::uint32_t>(gathered.size()) : 0u;
    lightSummaries_.resize(lights.size());
    for (std::size_t l = 0; l < areaLights; ++l) {
        const kotor::Scene::WorldLight& light = scene.lights[sceneOf[l]];
        lightSummaries_[l] = {light.position, light.colour * light.multiplier, std::max(light.radius, 0.1f)};
    }
    for (std::size_t l = areaLights; l < lights.size(); ++l) {
        const RtLight& saber = lights[l];
        lightSummaries_[l] = {{saber.position[0], saber.position[1], saber.position[2]},
                              {saber.colour[0], saber.colour[1], saber.colour[2]},
                              std::sqrt(9.0f / (2.0f * saber.colour[3]))};
    }
    emissiveSummaries_.resize(emissiveCount_);
    for (std::size_t i = 0; i < emissiveCount_; ++i) {
        const RtEmissive& e = gathered[i].triangle;
        emissiveSummaries_[i] = {gathered[i].centre,
                                 e.p0[3] * std::max({e.radiance[0], e.radiance[1], e.radiance[2]})};
    }
    VkDeviceSize lightBytes = std::max<VkDeviceSize>(lights.size(), 1u) * sizeof(RtLight);
    VkDeviceSize emissiveBytes = std::max<VkDeviceSize>(gathered.size(), 1u) * sizeof(RtEmissive);
    if (!ensureBuffer(lightBytes, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, data.lightBuffer, data.lightMemory,
                      &data.lightMapped, data.lightCapacity, false)
        || !ensureBuffer(emissiveBytes, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, data.emissiveBuffer, data.emissiveMemory,
                         &data.emissiveMapped, data.emissiveCapacity, false)) {
        lightCount_ = 0;
        emissiveCount_ = 0;
        return;
    }
    if (!lights.empty()) {
        std::memcpy(data.lightMapped, lights.data(), lights.size() * sizeof(RtLight));
    }
    auto* out = static_cast<RtEmissive*>(data.emissiveMapped);
    for (std::size_t i = 0; i < gathered.size(); ++i) {
        out[i] = gathered[i].triangle;
    }
}

VulkanRemaster::RayCounts VulkanRemaster::rayCounts(int level) const
{
    // base, medium, high, ultra. Base is the ray tracing of before: one GI ray, one reflection ray, the AO setting.
    static constexpr std::array<int, 4> kGi{1, 2, 4, 8};
    static constexpr std::array<int, 4> kReflections{1, 2, 4, 8};
    static constexpr std::array<int, 4> kAo{0, 4, 6, 8};
    const auto q = static_cast<std::size_t>(std::clamp(level, 0, 3));
    return {kGi[q], kReflections[q], std::clamp(std::max(settings_.aoRays, kAo[q]), 1, 16)};
}

void VulkanRemaster::writeFrameBlock(const kotor::Scene& scene, const SceneCamera& camera, VkExtent2D extent,
                                     const float* viewProjection, const float* previousViewProjection)
{
    SlotResources& data = slotData_[slot_];
    FrameBlock block{};
    // rm-frame's matrices (SceneMotion): the jittered one the scene and the G-buffer draw with, and the
    // last frame's (the same after a cut), so reconstruction and reprojection match the rasterised depth.
    Mat4 viewProj;
    std::memcpy(viewProj.m, viewProjection, sizeof(viewProj.m));
    const Mat4 invViewProj = inverse(viewProj);
    std::memcpy(block.viewProj, viewProj.m, sizeof(block.viewProj));
    std::memcpy(block.invViewProj, invViewProj.m, sizeof(block.invViewProj));
    // After a cut rm-frame hands the current matrix as the previous one; the denoiser's reprojection wants the camera
    // the last frame's positions were drawn with.
    std::memcpy(block.prevViewProj, cutPending_ && hasLastViewProj_ ? lastViewProj_.data() : previousViewProjection,
                sizeof(block.prevViewProj));
    std::memcpy(lastViewProj_.data(), viewProjection, sizeof(float) * 16u);
    hasLastViewProj_ = true;
    const float pixelAngle = 2.0f * std::tan(camera.fovYDegrees * 3.14159265f / 360.0f)
        / static_cast<float>(std::max(extent.height, 1u));
    block.eye[0] = camera.eye.x;
    block.eye[1] = camera.eye.y;
    block.eye[2] = camera.eye.z;
    block.eye[3] = pixelAngle;
    block.ambient[0] = scene.ambient.x;
    block.ambient[1] = scene.ambient.y;
    block.ambient[2] = scene.ambient.z;
    block.fogColour[0] = scene.fogColor.x;
    block.fogColour[1] = scene.fogColor.y;
    block.fogColour[2] = scene.fogColor.z;
    block.fogColour[3] = scene.fogOn ? 1.0f : 0.0f;
    block.fogRange[0] = scene.fogNear;
    block.fogRange[1] = scene.fogFar;
    block.fogRange[2] = std::clamp(scene.fogOn ? scene.fogFar : 250.0f, 20.0f, 400.0f);
    block.tuning[0] = std::clamp(settings_.shadowStrength, 0.0f, 1.0f);
    block.tuning[1] = settings_.aoRadius;
    block.tuning[2] = settings_.giStrength;
    // The ray quality level (lane perf) only at the full workload: the canary's reduced levels keep the base rays.
    const RayCounts rays = rayCounts(workloadScale_ >= 1.0f ? rayQuality_ : 0);
    block.tuning[3] = static_cast<float>(rays.ao);
    block.shadowParams[2] = static_cast<float>(rays.gi);
    block.shadowParams[3] = static_cast<float>(rays.reflections);
    // Ray budgets (kSceneRayBudget, kAoRayBudget): the scene pass's counter, and the AO rays per pixel the
    // AO budget allows at this resolution (16 at most, 1 at least).
    const std::uint64_t pixels = std::max<std::uint64_t>(static_cast<std::uint64_t>(extent.width) * extent.height, 1u);
    block.budget[0] = static_cast<std::uint32_t>(data.rayCounterAddress & 0xFFFFFFFFull);
    block.budget[1] = static_cast<std::uint32_t>(data.rayCounterAddress >> 32u);
    // The canary (VulkanBackend, render/GpuSafety.h): the first frames of a scene run a fraction of the budgets.
    const double scale = std::clamp(static_cast<double>(workloadScale_), 1.0 / 256.0, 1.0);
    block.budget[2] = static_cast<std::uint32_t>(std::max(static_cast<double>(kSceneRayBudget) * scale, 4096.0));
    block.budget[3] = static_cast<std::uint32_t>(std::clamp<std::uint64_t>(
        static_cast<std::uint64_t>(static_cast<double>(kAoRayBudget) * scale) / pixels, 1u, 16u));
    block.frame[0] = (modes_.rtShadows ? kFeatureShadows : 0u) | (modes_.rtReflections ? kFeatureReflections : 0u)
        | (modes_.rtAo ? kFeatureAo : 0u) | (modes_.rtGi ? kFeatureGi : 0u) | (modes_.shadowMaps ? kFeatureShadowMap : 0u)
        | (modes_.rtEmissive ? kFeatureEmissive : 0u) | (modes_.softShadows ? kFeatureSoftShadows : 0u)
        | (rtPhase() == "trivial" ? kFeatureTrivialRays : 0u) | (rtPhase() == "noquery" ? kFeatureNoQuery : 0u)
        | (rtPhase() == "norays" ? kFeatureNoRays : 0u) | (rtPhase() == "counter" ? kFeatureCounterOnly : 0u);
    block.counts[0] = lightCount_;
    block.counts[1] = emissiveCount_;
    block.counts[2] = static_cast<std::uint32_t>(std::clamp(settings_.shadowRays, 1, 16));
    // What the shaders check their indices against (rt_frame.glsl): this slot's records, the textures
    // its set holds (0 before the first write: no texture is read).
    block.counts[3] = data.texturesWritten ? data.texturesInSet : 0u;
    block.tuning2[3] = static_cast<float>(data.hasFrame ? data.recordCount : 0u);
    block.tuning2[0] = settings_.emissiveStrength;
    block.tuning2[1] = settings_.lightRadius;
    block.tuning2[2] = resetHistory_ || cutPending_ ? 1.0f : 0.0f;
    block.frame[1] = static_cast<std::uint32_t>(frameNumber_);
    block.frame[2] = extent.width;
    block.frame[3] = extent.height;
    std::memcpy(block.shadowLight, shadowLight_.data(), sizeof(block.shadowLight));
    block.shadowParams[0] = shadowIntensity_;
    // The traced passes' pixel stride (rt_traced.glsl tracedStride): below the full workload they trace one pixel of
    // each 2 x 2 (1/4) or 4 x 4 (1/16) block and the others take a matching neighbour's result, so their rays stay
    // inside the scaled budget everywhere on screen instead of running out part way down it.
    block.shadowParams[1] = scale >= 1.0 ? 1.0f : scale >= 0.25 ? 2.0f : 4.0f;
    const kotor::Vec3 sky = scene.fogOn ? scene.fogColor : scene.ambient + scene.diffuse * 0.25f;
    block.sky[0] = sky.x;
    block.sky[1] = sky.y;
    block.sky[2] = sky.z;

    // The area lights nearest the eye (object binder colour and attenuation, Material.cpp sampleLights).
    static thread_local std::vector<std::pair<float, std::size_t>> order;
    order.clear();
    order.reserve(scene.lights.size());
    for (std::size_t i = 0; i < scene.lights.size(); ++i) {
        const kotor::Scene::WorldLight& light = scene.lights[i];
        if (light.ambientOnly || light.radius <= 0.0f || light.multiplier <= 0.0f
            || (light.colour.x <= 0.0f && light.colour.y <= 0.0f && light.colour.z <= 0.0f)) {
            continue;
        }
        order.emplace_back(kotor::length(light.position - camera.eye) - light.radius, i);
    }
    // The lit saber blades, after the area's lights (index scene.lights.size() + k). Never casters here: the raster
    // scene takes a caster's blocked share off the lightmap, which never held a blade's light.
    for (std::size_t k = 0; k < saberLights_.size(); ++k) {
        order.emplace_back(kotor::length(saberLights_[k].position - camera.eye) - saberLights_[k].radius,
                           scene.lights.size() + k);
    }
    std::sort(order.begin(), order.end());
    const std::size_t count = std::min<std::size_t>(order.size(), kMaxRtLights);
    for (std::size_t n = 0; n < count; ++n) {
        if (order[n].second >= scene.lights.size()) {
            const SaberBladeLight& saber = saberLights_[order[n].second - scene.lights.size()];
            block.lightPos[n][0] = saber.position.x;
            block.lightPos[n][1] = saber.position.y;
            block.lightPos[n][2] = saber.position.z;
            block.lightPos[n][3] = 9.0f / (2.0f * saber.radius * saber.radius);
            block.lightColour[n][0] = saber.colour.x;
            block.lightColour[n][1] = saber.colour.y;
            block.lightColour[n][2] = saber.colour.z;
            block.lightColour[n][3] = 0.0f;
            continue;
        }
        const kotor::Scene::WorldLight& light = scene.lights[order[n].second];
        const float radius = std::max(light.radius, 0.1f);
        block.lightPos[n][0] = light.position.x;
        block.lightPos[n][1] = light.position.y;
        block.lightPos[n][2] = light.position.z;
        block.lightPos[n][3] = 9.0f / (2.0f * radius * radius);
        // colour x multiplier, as the object binder's lights (Material.cpp, 004a4a3d)
        block.lightColour[n][0] = light.colour.x * light.multiplier;
        block.lightColour[n][1] = light.colour.y * light.multiplier;
        block.lightColour[n][2] = light.colour.z * light.multiplier;
        // Casters: 1 + their lights[] index (the soft shadows sample that light's source); 0 otherwise.
        const std::size_t sceneIndex = order[n].second;
        const std::uint32_t listed = sceneIndex < lightIndex_.size() ? lightIndex_[sceneIndex] : UINT32_MAX;
        block.lightColour[n][3] = !light.shadow ? 0.0f : listed != UINT32_MAX ? 1.0f + static_cast<float>(listed) : 1.0f;
    }
    block.ambient[3] = static_cast<float>(count);
    std::memcpy(data.frameMapped, &block, sizeof(block));
}

void VulkanRemaster::renderShadowMap(VkCommandBuffer commandBuffer, const kotor::Scene& scene,
                                     const std::vector<RemasterInstance>& instances, kotor::Vec3 focus)
{
    shadowLight_ = {0.0f, 0.0f, 0.0f, 0.0f};
    shadowIntensity_ = 0.0f;
    if (!shadowCubeInitialized_) {
        VkImageMemoryBarrier barrier = toGeneral(shadowCube_.image, VK_IMAGE_ASPECT_COLOR_BIT, 6);
        VkImageMemoryBarrier depth = toGeneral(shadowDepth_.image, VK_IMAGE_ASPECT_DEPTH_BIT, 1);
        const VkImageMemoryBarrier barriers[2] = {barrier, depth};
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0,
                             nullptr, 0, nullptr, 2, barriers);
        shadowCubeInitialized_ = true;
    }
    float intensity = 0.0f;
    const std::size_t index = kotor::pickShadowLight(scene, focus, intensity);
    if (index >= scene.lights.size() || intensity <= 0.0f) {
        return;
    }
    const kotor::Scene::WorldLight& light = scene.lights[index];
    // 00451a50: the light casts only while the focus is 1.75 below it (see buildShadowFrame).
    if (!(focus.z + 1.75f < light.position.z)) {
        return;
    }
    const kotor::Vec3 at{light.position.x, light.position.y, light.position.z + light.verticalDisplacement};
    const float reach = light.shadowRadius > 0.0f ? light.shadowRadius : light.radius;
    const float far = std::clamp(reach * 2.0f, 8.0f, 120.0f);
    shadowLight_ = {at.x, at.y, at.z, far};
    shadowIntensity_ = intensity;

    struct Push {
        float faceViewProj[16];
        float modelRows[12];
        float light[4];
    } push{};
    push.light[0] = at.x;
    push.light[1] = at.y;
    push.light[2] = at.z;
    push.light[3] = far;
    // GL cube face order and up vectors; the projection is not flipped, so row 0 of each face is the
    // GL face's t = 0 edge, as a samplerCube reads it.
    const kotor::Vec3 directions[6] = {{1, 0, 0}, {-1, 0, 0}, {0, 1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1}};
    const kotor::Vec3 ups[6] = {{0, -1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1}, {0, -1, 0}, {0, -1, 0}};
    const Mat4 projection = perspective(90.0f, 1.0f, 0.05f, far);
    for (std::uint32_t face = 0; face < 6; ++face) {
        const Mat4 viewProj = multiply(projection, lookAt(at, directions[face], ups[face]));
        std::memcpy(push.faceViewProj, viewProj.m, sizeof(push.faceViewProj));
        VkRenderingAttachmentInfo colour{};
        colour.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        colour.imageView = shadowFaces_[face];
        colour.imageLayout = VK_IMAGE_LAYOUT_GENERAL;
        colour.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        colour.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        colour.clearValue.color = {{1.0f, 0.0f, 0.0f, 0.0f}};
        VkRenderingAttachmentInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        depth.imageView = shadowDepth_.view;
        depth.imageLayout = VK_IMAGE_LAYOUT_GENERAL;
        depth.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        depth.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
        depth.clearValue.depthStencil = {1.0f, 0};
        VkRenderingInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        rendering.renderArea.extent = {kShadowMapSize, kShadowMapSize};
        rendering.layerCount = 1;
        rendering.colorAttachmentCount = 1;
        rendering.pColorAttachments = &colour;
        rendering.pDepthAttachment = &depth;
        vkCmdBeginRendering(commandBuffer, &rendering);
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, shadowMapPipeline_);
        for (const RemasterInstance& instance : instances) {
            if (!instance.dynamic || instance.batches == nullptr || instance.vertexBuffer == VK_NULL_HANDLE) {
                continue;
            }
            for (int row = 0; row < 3; ++row) {
                for (int column = 0; column < 4; ++column) {
                    push.modelRows[row * 4 + column] = instance.model[static_cast<std::size_t>(column * 4 + row)];
                }
            }
            vkCmdPushConstants(commandBuffer, shadowMapLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT,
                               0, sizeof(push), &push);
            const VkDeviceSize offset = 0;
            vkCmdBindVertexBuffers(commandBuffer, 0, 1, &instance.vertexBuffer, &offset);
            vkCmdBindIndexBuffer(commandBuffer, instance.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
            for (const kotor::TextureBatch& batch : *instance.batches) {
                if (batch.indexCount < 3u || batch.texture + 1u >= textureViews_.size()
                    || batch.blend == kotor::BlendMode::Additive || batch.shell != 0u
                    || batch.unlit || !batch.depthTest) {
                    continue;
                }
                vkCmdDrawIndexed(commandBuffer, batch.indexCount, 1, batch.firstIndex, 0, 0);
            }
        }
        vkCmdEndRendering(commandBuffer);
    }
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                         0, 1, &barrier, 0, nullptr, 0, nullptr);
}

void VulkanRemaster::updateSlotSets()
{
    SlotResources& data = slotData_[slot_];
    if (!modes_.rayTracing() || data.rtSet == VK_NULL_HANDLE || data.tlas.handle == VK_NULL_HANDLE || !data.hasFrame) {
        return;
    }
    VkWriteDescriptorSetAccelerationStructureKHR tlas{};
    tlas.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR;
    tlas.accelerationStructureCount = 1;
    tlas.pAccelerationStructures = &data.tlas.handle;
    VkDescriptorBufferInfo frame{data.frameBuffer, 0, sizeof(FrameBlock)};
    VkDescriptorBufferInfo records{data.recordBuffer, 0, VK_WHOLE_SIZE};
    VkDescriptorBufferInfo lights{data.lightBuffer, 0, VK_WHOLE_SIZE};
    VkDescriptorBufferInfo emissive{data.emissiveBuffer, 0, VK_WHOLE_SIZE};
    VkWriteDescriptorSet writes[5]{};
    writes[0].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    writes[0].pNext = &tlas;
    writes[0].dstSet = data.rtSet;
    writes[0].dstBinding = 0;
    writes[0].descriptorCount = 1;
    writes[0].descriptorType = VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR;
    writes[1].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    writes[1].dstSet = data.rtSet;
    writes[1].dstBinding = 1;
    writes[1].descriptorCount = 1;
    writes[1].descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
    writes[1].pBufferInfo = &frame;
    writes[2] = writes[1];
    writes[2].dstBinding = 2;
    writes[2].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    writes[2].pBufferInfo = &records;
    writes[3] = writes[2];
    writes[3].dstBinding = 3;
    writes[3].pBufferInfo = &lights;
    writes[4] = writes[2];
    writes[4].dstBinding = 4;
    writes[4].pBufferInfo = &emissive;
    const std::uint32_t writeCount =
        data.lightBuffer != VK_NULL_HANDLE && data.emissiveBuffer != VK_NULL_HANDLE ? 5u : 3u;
    vkUpdateDescriptorSets(device_, writeCount, writes, 0, nullptr);
    if (!data.texturesWritten && !textureViews_.empty()) {
        const std::size_t count = std::min<std::size_t>(textureViews_.size(), textureCapacity_);
        std::vector<VkDescriptorImageInfo> images(count);
        for (std::size_t i = 0; i < count; ++i) {
            images[i].imageView = textureViews_[i];
            images[i].sampler = textureSamplers_[i];
            images[i].imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        }
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = data.rtSet;
        write.dstBinding = 5;
        write.descriptorCount = static_cast<std::uint32_t>(count);
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = images.data();
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        data.texturesWritten = true;
        data.texturesInSet = static_cast<std::uint32_t>(count);
        if (textureViews_.size() > textureCapacity_) {
            logWarn(concat("remaster: ", textureViews_.size(), " scene textures, ray hits read the first ",
                           textureCapacity_));
        }
    }
}

void VulkanRemaster::prepare(VkCommandBuffer commandBuffer, const kotor::Scene& scene, const SceneCamera& camera,
                             VkExtent2D extent, const float* viewProjection, const float* previousViewProjection,
                             bool cut, const std::vector<RemasterInstance>& instances, kotor::Vec3 shadowFocus)
{
    if (cut) {
        // rm-frame's cut (teleport, camera shot change, a dialogue's next line): the reflections and the emissive
        // reservoirs start over (view-dependent), but AO, GI and the emissive light keep their history: their
        // temporal pass reprojects through the true last camera (writeFrameBlock) and keeps only the pixels whose
        // world position matches, so shot / reverse-shot dialogue cameras reuse what both saw (lane perf: the
        // blotchy 1-ray GI that followed every cut). A new scene or a resize still drops everything (resetHistory_).
        cutPending_ = true;
    }
    if (!ready_) {
        return;
    }
    scene_ = &scene;
    saberLights_ = saberBladeLights(scene);
    // Lane vfx (kotor/ParticleVfx.h): fire and spark emitters light the scene like the blades (lights[], the frame
    // lights), when the scene light file asks for "particles".
    for (const kotor::ParticleLight& fire : kotor::gatherParticleVfx(scene, camera.eye).lights) {
        SaberBladeLight light;
        light.position = fire.position;
        light.colour = fire.colour;
        light.radius = fire.radius;
        light.mesh = ~0ull - 1u; // no mesh: never a blade's instance key
        saberLights_.push_back(light);
    }
    // Lane holo: the holograms of a scene with a "scifi" block light it as the blades do (render/SaberLights.h).
    const std::vector<SaberBladeLight> holograms = hologramLights(scene);
    saberLights_.insert(saberLights_.end(), holograms.begin(), holograms.end());
    if (pathTracer_) {
        pathTracer_->setScene(scene);
        pathTracer_->setShadowFocus(shadowFocus);
    }
    if (modes_.rayTracing()) {
        writeLights(scene, instances); // before the descriptors: the buffers may grow
        // A texture index past what the set holds would read an unwritten descriptor.
        buildAccelerationStructures(commandBuffer, instances, camera.eye, viewProjection);
        updateSlotSets();
    }
    stamp(commandBuffer, kStampAs);
    gpuProfiler().mark(commandBuffer, "as-build");
    if (modes_.shadowMaps) {
        renderShadowMap(commandBuffer, scene, instances, shadowFocus);
    }
    stamp(commandBuffer, kStampShadowMap);
    gpuProfiler().mark(commandBuffer, "shadow-cube");
    writeFrameBlock(scene, camera, extent, viewProjection, previousViewProjection);
    preparedExtent_ = extent;
    // No rays without this frame's TLAS and at least one texture descriptor (texture 0 stands in for
    // every index the set does not hold).
    // traceHeld_: this frame's builds run alone in their submit; the rays start with the next frame.
    prepared_ = !modes_.rayTracing() || (slotData_[slot_].hasFrame && slotData_[slot_].texturesInSet > 0 && !traceHeld_);
    midScenePrepared_ = false;
    if (pathTracer_ && prepared_) {
        midScenePrepared_ = pathTracer_->prepare(commandBuffer, scene, camera, cut);
    }
    if (!modes_.gbuffer()) {
        stamp(commandBuffer, kStampGBuffer);
        stamp(commandBuffer, kStampRays);
        stamp(commandBuffer, kStampDenoise);
    }
}

void VulkanRemaster::beginGBuffer(VkCommandBuffer commandBuffer)
{
    // With the traced scene passes the RM_TRACED G-buffer writes two more targets (createGBufferPipeline).
    const VkImageView views[4] = {gNormal_.view, gAlbedo_.view, gShade_.view, gGeometry_.view};
    beginLayer(commandBuffer, views, modes_.tracedScene() ? 4u : 2u, gDepth_.view);
}

void VulkanRemaster::beginMirror(VkCommandBuffer commandBuffer)
{
    // mirrorPipeline_'s targets (gbuffer.frag RM_MIRROR): the shade and geometry normals.
    const VkImageView views[2] = {mShade_.view, mGeometry_.view};
    beginLayer(commandBuffer, views, 2u, mDepth_.view);
}

void VulkanRemaster::beginLayer(VkCommandBuffer commandBuffer, const VkImageView* views, std::uint32_t colourCount,
                                VkImageView depthView)
{
    VkRenderingAttachmentInfo colours[4]{};
    for (std::uint32_t i = 0; i < colourCount; ++i) {
        colours[i].sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        colours[i].imageView = views[i];
        colours[i].imageLayout = VK_IMAGE_LAYOUT_GENERAL;
        colours[i].loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        colours[i].storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        colours[i].clearValue.color = {{0.0f, 0.0f, 0.0f, 0.0f}};
    }
    VkRenderingAttachmentInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    depth.imageView = depthView;
    depth.imageLayout = VK_IMAGE_LAYOUT_GENERAL;
    depth.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    depth.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    depth.clearValue.depthStencil = {1.0f, 0};
    VkRenderingInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    rendering.renderArea.extent = extent_;
    rendering.layerCount = 1;
    rendering.colorAttachmentCount = colourCount;
    rendering.pColorAttachments = colours;
    rendering.pDepthAttachment = &depth;
    vkCmdBeginRendering(commandBuffer, &rendering);
    VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, extent_};
    vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
    vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
}

void VulkanRemaster::endGBuffer(VkCommandBuffer commandBuffer)
{
    vkCmdEndRendering(commandBuffer);
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer,
                         VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, 0, 1, &barrier,
                         0, nullptr, 0, nullptr);
}

bool VulkanRemaster::screenReady() const
{
    // The screen passes index their images and the reservoirs by the frame block's size: it must be
    // the size they were made for.
    return ready_ && prepared_ && modes_.gbuffer() && screenImagesReady_ && screenLayoutsReady_
        && extent_.width > 0 && extent_.height > 0 && preparedExtent_.width == extent_.width
        && preparedExtent_.height == extent_.height;
}

void VulkanRemaster::traceScreen(VkCommandBuffer commandBuffer)
{
    stamp(commandBuffer, kStampGBuffer);
    // The traced shadow and reflection passes record later, in the scene's watchdog segment (traceSceneRays).
    sceneTraced_ = modes_.tracedScene() && sceneTargetsReady();
    if (!modes_.screenPasses()) {
        stamp(commandBuffer, kStampRays);
        stamp(commandBuffer, kStampDenoise);
        return;
    }
    SlotResources& data = slotData_[slot_];
    const VkDescriptorType sampled = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    const std::uint32_t groupsX = (extent_.width + 7u) / 8u;
    const std::uint32_t groupsY = (extent_.height + 7u) / 8u;
    if (resetHistory_ && denoiser_) {
        denoiser_->reset();
    }
    resetHistory_ = false;
    cutPending_ = false;
    const auto screenSet = [&](VkDescriptorSet set, VkImageView signal) {
        writeImage(set, 0, sampled, gNormal_.view, pointSampler_);
        writeImage(set, 1, sampled, gAlbedo_.view, pointSampler_);
        writeImage(set, 2, sampled, gDepth_.view, pointSampler_);
        writeImage(set, 3, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, signal);
        writeImage(set, 4, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, positionView(false));
    };
    struct Push {
        std::uint32_t writePosition;
        std::uint32_t pad[3];
    } push{};
    if (modes_.rtAo) {
        screenSet(data.aoSet, aoNoisy_.view);
        push.writePosition = 1u;
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, aoPipeline_);
        const VkDescriptorSet sets[2] = {data.rtSet, data.aoSet};
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, screenLayout_, 0, 2, sets, 0, nullptr);
        vkCmdPushConstants(commandBuffer, screenLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), &push);
        vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
        gpuProfiler().mark(commandBuffer, "rt-ao");
    }
    if (modes_.rtGi) {
        if (!cacheCleared_) {
            cache_->clear(commandBuffer);
            cacheCleared_ = true;
        }
        screenSet(data.giSet, giNoisy_.view);
        // The cache holds light in the frame's units (linear when relit, the scene target's encoding otherwise): a
        // switch between the two starts it over.
        if (relitFrame() != cacheRelit_) {
            cache_->clear(commandBuffer);
            cacheRelit_ = relitFrame();
        }
        std::memcpy(data.giLightMapped, &giLight_, sizeof(GiLightBlock));
        push.writePosition = modes_.rtAo ? 0u : 1u;
        // Pooled (setGiPooling): the -DGI_POOL module, its own so the per-pixel one keeps its registers.
        const bool pooled = giPooling_ && giPoolPipeline_ != VK_NULL_HANDLE;
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, pooled ? giPoolPipeline_ : giPipeline_);
        const VkDescriptorSet sets[4] = {data.rtSet, data.giSet, cache_->set(), data.giLightSet};
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, giLayout_, 0, 4, sets, 0, nullptr);
        vkCmdPushConstants(commandBuffer, giLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), &push);
        if (giQueryPool_ != VK_NULL_HANDLE) {
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, giQueryPool_, slot_ * 2u);
        }
        // Pooled, one more group each way: the 2x2 blocks (and the groups) shift by a pixel a frame.
        vkCmdDispatch(commandBuffer, groupsX + (pooled ? 1u : 0u), groupsY + (pooled ? 1u : 0u), 1);
        if (giQueryPool_ != VK_NULL_HANDLE) {
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, giQueryPool_, slot_ * 2u + 1u);
            giStamped_[slot_] = true;
        }
        gpuProfiler().mark(commandBuffer, "rt-gi");
        computeBarrier(commandBuffer);
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, cacheResolvePipeline_);
        vkCmdDispatch(commandBuffer, (cache_->entries() + 63u) / 64u, 1, 1);
        gpuProfiler().mark(commandBuffer, "rt-gi-cache");
    }
    if (modes_.rtEmissive && emissivePipeline_ != VK_NULL_HANDLE && reservoirBuffers_[0] != VK_NULL_HANDLE) {
        // Pass 0 reads the last frame's reservoirs and writes this frame's; pass 1 reads this frame's.
        const std::size_t parity = static_cast<std::size_t>(frameNumber_ & 1u);
        const VkBuffer current = reservoirBuffers_[parity];
        const VkBuffer previous = reservoirBuffers_[parity ^ 1u];
        const auto reservoirSet = [&](VkDescriptorSet set, VkBuffer read, VkBuffer write) {
            VkDescriptorBufferInfo infos[2] = {{read, 0, VK_WHOLE_SIZE}, {write, 0, VK_WHOLE_SIZE}};
            VkWriteDescriptorSet writes[2]{};
            for (std::uint32_t i = 0; i < 2; ++i) {
                writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
                writes[i].dstSet = set;
                writes[i].dstBinding = i;
                writes[i].descriptorCount = 1;
                writes[i].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
                writes[i].pBufferInfo = &infos[i];
            }
            vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);
            writeImage(set, 2, sampled, positionView(true), pointSampler_);
        };
        reservoirSet(data.reservoirSets[0], previous, current);
        reservoirSet(data.reservoirSets[1], current, previous);
        screenSet(data.emissiveSet, emissiveNoisy_.view);
        computeBarrier(commandBuffer);
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, emissivePipeline_);
        for (std::uint32_t pass = 0; pass < 2; ++pass) {
            push.writePosition = pass == 0 && !modes_.rtAo && !modes_.rtGi ? 1u : 0u;
            push.pad[0] = pass;
            const VkDescriptorSet sets[3] = {data.rtSet, data.emissiveSet, data.reservoirSets[pass]};
            vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE, emissiveLayout_, 0, 3, sets, 0,
                                    nullptr);
            vkCmdPushConstants(commandBuffer, emissiveLayout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push), &push);
            vkCmdDispatch(commandBuffer, groupsX, groupsY, 1);
            computeBarrier(commandBuffer);
        }
        push.pad[0] = 0u;
        gpuProfiler().mark(commandBuffer, "rt-emissive");
    }
    computeBarrier(commandBuffer);
    stamp(commandBuffer, kStampRays);
    aoResult_ = modes_.rtAo ? denoiser_->denoise(*this, commandBuffer, slot_, RemasterSignal::Ao, aoNoisy_.view)
                            : aoNoisy_.view;
    giResult_ = modes_.rtGi ? denoiser_->denoise(*this, commandBuffer, slot_, RemasterSignal::Gi, giNoisy_.view)
                            : giNoisy_.view;
    emissiveResult_ = modes_.rtEmissive
        ? denoiser_->denoise(*this, commandBuffer, slot_, RemasterSignal::Emissive, emissiveNoisy_.view)
        : emissiveNoisy_.view;
    stamp(commandBuffer, kStampDenoise);
    gpuProfiler().mark(commandBuffer, "denoise");
    writeImage(data.compositeSet, 0, sampled, aoResult_, pointSampler_);
    writeImage(data.compositeSet, 1, sampled, giResult_, pointSampler_);
    writeImage(data.compositeSet, 2, sampled, gNormal_.view, pointSampler_);
    writeImage(data.compositeSet, 3, sampled, gAlbedo_.view, pointSampler_);
    writeImage(data.compositeSet, 4, sampled, emissiveResult_, pointSampler_);
    traced_ = true;
}

void VulkanRemaster::composite(VkCommandBuffer commandBuffer, VkExtent2D extent)
{
    if (!traced_ || compositeScale_ == VK_NULL_HANDLE || compositeAdd_ == VK_NULL_HANDLE
        || extent.width != extent_.width || extent.height != extent_.height) {
        return;
    }
    struct Push {
        float aoOn;
        float giOn;
        float giStrength;
        float mode;
        float emissiveOn;
        float giLightmapStrength;
        float aoFloor;
        float pad;
    } push{modes_.rtAo ? 1.0f : 0.0f,
           // A relit frame lays the GI on in scene_relight.frag (linear light), not here.
           modes_.rtGi && !relitFrame() ? 1.0f : 0.0f, settings_.giStrength, 0.0f, modes_.rtEmissive ? 1.0f : 0.0f,
           giLight_.mode[1],
           // Lane worlds: in a relit frame the AO multiplies the live sun too (relight has its own sky occlusion and
           // shadows), so a crease the rays see as closed went black in full sun (unk_m41aa's shoreline lip): it
           // darkens to at most kRelitAoFloor there.
           relitFrame() ? kRelitAoFloor : 0.0f, 0.0f};
    const VkDescriptorSet set = slotData_[slot_].compositeSet;
    for (const VkPipeline pipeline : {compositeScale_, compositeAdd_}) {
        if (pipeline == compositeScale_ && !modes_.rtAo) {
            continue;
        }
        if (pipeline == compositeAdd_ && push.giOn < 0.5f && !modes_.rtEmissive) {
            continue;
        }
        push.mode = pipeline == compositeScale_ ? 0.0f : 1.0f;
        vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, compositeLayout_, 0, 1, &set, 0,
                                nullptr);
        vkCmdPushConstants(commandBuffer, compositeLayout_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), &push);
        vkCmdDraw(commandBuffer, 3, 1, 0, 0);
    }
}

bool VulkanRemaster::midSceneReady() const
{
    return ready_ && prepared_ && midScenePrepared_ && pathTracer_ != nullptr && pathTracer_->ready();
}

void VulkanRemaster::traceMidScene(VkCommandBuffer commandBuffer, const RemasterSceneTargets& targets)
{
    if (!midSceneReady()) {
        return;
    }
    pathTracer_->trace(commandBuffer, targets);
}

void VulkanRemaster::compositeMidScene(VkCommandBuffer commandBuffer, VkExtent2D extent)
{
    if (!midSceneReady()) {
        return;
    }
    pathTracer_->composite(commandBuffer, extent);
}

void VulkanRemaster::endScene(VkCommandBuffer commandBuffer)
{
    if (!ready_) {
        return;
    }
    if (stampMask_[slot_] != (1u << kStampScene) - 1u) {
        // No scene was prepared this frame (menus): fill the markers so the frame still times.
        for (std::uint32_t marker = kStampAs; marker < kStampScene; ++marker) {
            if ((stampMask_[slot_] & (1u << marker)) == 0) {
                stamp(commandBuffer, marker);
            }
        }
    }
    stamp(commandBuffer, kStampScene);
}

void VulkanRemaster::endFrame(VkCommandBuffer commandBuffer)
{
    if (!ready_) {
        return;
    }
    stamp(commandBuffer, kStampEnd);
    cutPending_ = false;
    traced_ = false;
    sceneTraced_ = false;
    sceneRaysRecorded_ = false;
    midScenePrepared_ = false;
}

std::span<const std::uint32_t> VulkanRemaster::sceneFragmentSpv(bool nature) const
{
    // Ray-traced shadows and reflections: the build that reads the traced targets (no ray query in it); with lane
    // nature's grass and foliage terms when a scene light file may ask for them (VulkanScene::setNatureCapable).
    if (modes_.tracedScene()) {
        if (nature) {
            return {kRmSceneTracedNatureFragSpv, sizeof(kRmSceneTracedNatureFragSpv) / sizeof(std::uint32_t)};
        }
        return {kRmSceneTracedFragSpv, sizeof(kRmSceneTracedFragSpv) / sizeof(std::uint32_t)};
    }
    return {kRmSceneShadowMapFragSpv, sizeof(kRmSceneShadowMapFragSpv) / sizeof(std::uint32_t)};
}

void VulkanRemaster::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    gpuIdle(device_, "vkDeviceWaitIdle (remaster shutdown)");
    for (auto& [key, entry] : blas_) {
        destroyEntry(entry);
    }
    blas_.clear();
    collectGarbage(true);
    for (SlotResources& data : slotData_) {
        destroyBlas(data.tlas);
        using Owned = std::pair<VkBuffer*, VkDeviceMemory*>;
        const std::array<Owned, 8> owned = {Owned{&data.frameBuffer, &data.frameMemory},
                                            Owned{&data.giLightBuffer, &data.giLightMemory},
                                            Owned{&data.rayCounterBuffer, &data.rayCounterMemory},
                                            Owned{&data.recordBuffer, &data.recordMemory},
                                            Owned{&data.instanceBuffer, &data.instanceMemory},
                                            Owned{&data.scratchBuffer, &data.scratchMemory},
                                            Owned{&data.lightBuffer, &data.lightMemory},
                                            Owned{&data.emissiveBuffer, &data.emissiveMemory}};
        for (const auto& [buffer, memory] : owned) {
            if (*buffer != VK_NULL_HANDLE) {
                vkDestroyBuffer(device_, *buffer, nullptr);
            }
            if (*memory != VK_NULL_HANDLE) {
                vkFreeMemory(device_, *memory, nullptr);
            }
        }
        data = SlotResources{};
    }
    if (pathTracer_) {
        pathTracer_->destroy();
        pathTracer_.reset();
    }
    includeTransmissive_ = false;
    scene_ = nullptr;
    paneTextures_.clear();
    if (denoiser_) {
        denoiser_->destroy(*this);
        denoiser_.reset();
    }
    if (cache_) {
        cache_->destroy(*this);
        cache_.reset();
    }
    destroyScreenImages();
    destroyImage(shadowCube_);
    for (VkImageView& face : shadowFaces_) {
        if (face != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, face, nullptr);
            face = VK_NULL_HANDLE;
        }
    }
    destroyImage(shadowDepth_);
    for (VkPipeline* pipeline : {&gbufferPipeline_, &mirrorPipeline_, &aoPipeline_, &giPipeline_, &giPoolPipeline_,
                                 &cacheResolvePipeline_,
                                 &compositeScale_, &compositeAdd_, &emissivePipeline_,
                                 &shadowMapPipeline_, &shadowsPipeline_, &reflectionsPipeline_, &reflectionTemporalPipeline_,
                                 &reflectionAtrousPipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkPipelineLayout* layout :
         {&screenLayout_, &giLayout_, &compositeLayout_, &shadowMapLayout_, &emissiveLayout_, &tracedLayout_,
          &reflectionDenoiseLayout_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    for (VkDescriptorSetLayout* layout :
         {&rtSetLayout_, &smSetLayout_, &screenSetLayout_, &compositeSetLayout_, &reservoirSetLayout_,
          &tracedSetLayout_, &tracedSceneSetLayout_, &reflectionDenoiseSetLayout_,
          &giLightSetLayout_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    for (VkSampler* sampler : {&pointSampler_, &cubeSampler_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    if (sceneVertex_ != VK_NULL_HANDLE) {
        vkDestroyShaderModule(device_, sceneVertex_, nullptr);
        sceneVertex_ = VK_NULL_HANDLE;
    }
    if (queryPool_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, queryPool_, nullptr);
        queryPool_ = VK_NULL_HANDLE;
    }
    if (giQueryPool_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, giQueryPool_, nullptr);
        giQueryPool_ = VK_NULL_HANDLE;
    }
    giStamped_ = {};
    lastGiMs_ = -1.0;
    ready_ = false;
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
