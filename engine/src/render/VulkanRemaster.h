#pragma once

#include "kotor/Formats.h"
#include "kotor/SurfaceMaterial.h"
#include "render/Culling.h"
#include "render/GpuSafety.h"
#include "render/RemasterSettings.h"
#include "render/SaberLights.h"
#include "render/SceneView.h"

#include <volk.h>

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <span>
#include <string>
#include <unordered_set>
#include <unordered_map>
#include <vector>

namespace ke {

// Remaster ray tracing and its raster fallback on Vulkan (docs/remaster/raytracing.md).
// Runs inside rm-frame's remaster frame (docs/remaster/frame.md) and only when a remaster.rt_* /
// shadow_maps setting asks for it: the Classic path never creates this object, so its output stays
// bit-identical.

// What the device offers.
struct RemasterCaps {
    bool rayQuery = false;       // VK_KHR_acceleration_structure + VK_KHR_ray_query + the 1.2 features they need
    std::string missing;         // why ray queries cannot run, for the log
};
RemasterCaps queryRemasterCaps(VkPhysicalDevice device);

// Extensions and feature structs the device needs for ray queries, on top of the remaster device's
// queried Vulkan 1.2 features (bufferDeviceAddress, descriptor indexing). `chain` links the two
// structs in front of `next` and returns the head; `tail` is the last pNext.
struct RayTracingDeviceFeatures {
    VkPhysicalDeviceAccelerationStructureFeaturesKHR accelerationStructure{};
    VkPhysicalDeviceRayQueryFeaturesKHR rayQuery{};
    std::vector<const char*> extensions;
    void* chain(void* next);
    void** tail() { return &rayQuery.pNext; }
    // After vkGetPhysicalDeviceFeatures2 filled them: keep only what the passes use.
    void trim();
};

// What runs this session once the settings meet the device.
struct RemasterModes {
    bool rtShadows = false;
    bool shadowMaps = false;
    bool rtReflections = false;
    bool rtAo = false;
    bool rtGi = false;
    bool rtEmissive = false;  // glowing surfaces light the scene (ReSTIR DI over emissive[])
    bool softShadows = false; // ray-traced shadows sample each light's source (with rtShadows)
    bool stats = false;
    std::string denoiser = "none"; // the denoiser in use: svgf or none
    // Lane rm-pt (docs/remaster/pathtracing.md): the path tracer replaces the hybrid features above;
    // caustics run with either.
    bool pathTracing = false;
    bool ptReference = false;
    bool caustics = false;

    bool rayTracing() const { return rtShadows || rtReflections || rtAo || rtGi || rtEmissive || pathTracing || caustics; }
    bool screenPasses() const { return rtAo || rtGi || rtEmissive; }
    // Ray-traced shadows or reflections: traced from compute after the G-buffer (rt_shadows.comp,
    // rt_reflections.comp); the scene shader only reads their targets (no ray query in any fragment shader).
    bool tracedScene() const { return rtShadows || rtReflections; }
    // The G-buffer prepass runs: for the screen passes or the traced scene passes.
    bool gbuffer() const { return screenPasses() || tracedScene(); }
    // Path tracing or caustics: passes between the scene's solid and blended surfaces (VulkanPathTracer).
    bool midScene() const { return pathTracing || caustics; }
    // The scene pipelines are swapped for shaders/rt/scene_rt.frag.
    bool sceneVariant() const { return rtShadows || rtReflections || shadowMaps; }
    bool replacesStencilShadows() const { return rtShadows || shadowMaps || pathTracing; }
    bool active() const { return rayTracing() || shadowMaps; }
    std::string describe() const;
};
// Applies the fallbacks: no ray queries turns --rt-shadows into shadow maps and drops the rest (Classic
// look); `log` gets one line per fallback.
RemasterModes resolveRemasterModes(const RayTracingSettings& settings, const RemasterCaps& caps, bool deviceHasRayQuery,
                                   std::vector<std::string>& log);

// One mesh the acceleration structure holds this frame.
struct RemasterInstance {
    std::uint64_t key = 0;        // stable id (the mesh uid; kStaticKey for the area's rooms)
    VkBuffer vertexBuffer = VK_NULL_HANDLE; // this frame's vertices (an animated mesh's slot of its vertex ring)
    // The mesh's identity for the BLAS cache: its first vertex buffer, the same every frame (vertexBuffer is the
    // frame-in-flight slot of an animated mesh's ring, VulkanScene uploadDynamicVertices). Null: vertexBuffer.
    VkBuffer vertexIdentity = VK_NULL_HANDLE;
    VkBuffer indexBuffer = VK_NULL_HANDLE;
    std::uint32_t vertexCount = 0;
    std::uint32_t indexCount = 0; // uint32 indices the index buffer holds (batch ranges are checked against it)
    std::uint64_t revision = 0;   // changes when the vertices were rewritten (animation)
    const std::vector<kotor::TextureBatch>* batches = nullptr;
    // The CPU copy of the mesh (model space): the emissive triangles are gathered from it.
    const std::vector<kotor::SceneVertex>* vertices = nullptr;
    const std::vector<std::uint32_t>* indices = nullptr;
    std::array<float, 16> model{}; // column major
    bool dynamic = false;          // a creature, door or placeable (instance mask kMaskDynamic)
    bool creature = false;         // lane worlds: a creature (the haze's sun shadow map leaves them out)
    // View culling (render/Culling.h), model space: one box per batch (the area's rooms; an invalid box is never
    // culled), or the whole mesh's box (moving meshes, whose batches move with their vertices).
    const std::vector<CullBox>* batchBoxes = nullptr;
    CullBox meshBox;
};

// Remaster screen signals a denoiser cleans: AO (r), GI (rgb), the emissive light (rgb) and the path
// tracer's diffuse light (rgb, demodulated by the albedo, already accumulated with the motion vectors).
enum class RemasterSignal : std::uint32_t { Ao = 0, Gi = 1, Emissive = 2, PathTraced = 3 };
constexpr std::size_t kRemasterSignals = 4;

class VulkanRemaster;
class VulkanPathTracer;

// Denoises one noisy screen signal. SvgfDenoiser is ours (temporal + a-trous). FSR Ray Regeneration
// plugs in here once AMD ships it for Vulkan (DX12-only in FSR SDK 2.4); "none" passes the signal on.
class RemasterDenoiser {
public:
    virtual ~RemasterDenoiser() = default;
    virtual const char* name() const = 0;
    virtual bool create(VulkanRemaster& owner, std::string& error) = 0;
    virtual void resize(VulkanRemaster& owner) = 0;
    virtual void destroy(VulkanRemaster& owner) = 0;
    virtual void reset() = 0;
    // Records the passes; returns the view the composite reads.
    virtual VkImageView denoise(VulkanRemaster& owner, VkCommandBuffer commandBuffer, std::uint32_t slot,
                                RemasterSignal signal, VkImageView noisy) = 0;
};
// "svgf" or "none" (the names RemasterModes::denoiser holds).
std::unique_ptr<RemasterDenoiser> createRemasterDenoiser(const std::string& name);

// The remaster scene pass's targets, for the passes that run between its solid and blended surfaces.
struct RemasterSceneTargets {
    VkImage colour = VK_NULL_HANDLE;   // HDR colour (COLOR_ATTACHMENT_OPTIMAL, TRANSFER_SRC usage)
    VkImage motion = VK_NULL_HANDLE;   // motion vectors (COLOR_ATTACHMENT_OPTIMAL, SAMPLED usage)
    VkImageView motionView = VK_NULL_HANDLE;
    VkImage depth = VK_NULL_HANDLE;    // depth/stencil (DEPTH_STENCIL_ATTACHMENT_OPTIMAL, SAMPLED usage)
    VkImageView depthView = VK_NULL_HANDLE; // depth aspect only
    VkExtent2D extent{};
};

// The world-space light cache the GI pass reads and writes (shaders/rt/rt_cache.glsl). Ours is a
// hash grid; FSR Radiance Caching takes its place once AMD ships it for Vulkan.
class RemasterRadianceCache {
public:
    virtual ~RemasterRadianceCache() = default;
    virtual const char* name() const = 0;
    virtual bool create(VulkanRemaster& owner, std::string& error) = 0;
    virtual void destroy(VulkanRemaster& owner) = 0;
    virtual void clear(VkCommandBuffer commandBuffer) = 0;
    virtual VkDescriptorSetLayout setLayout() const = 0;
    virtual VkDescriptorSet set() const = 0;
    virtual std::uint32_t entries() const = 0;
};

class VulkanRemaster {
public:
    static constexpr std::uint64_t kStaticKey = ~0ull;
    static constexpr std::uint32_t kMaxSlots = 2;

    VulkanRemaster();
    ~VulkanRemaster();
    VulkanRemaster(const VulkanRemaster&) = delete;
    VulkanRemaster& operator=(const VulkanRemaster&) = delete;

    // `sceneFormats`: the remaster scene pass's three colour targets (VulkanFrame: HDR colour, motion,
    // reactive) and its depth/stencil format. `remasterLayout`: VulkanScene's remaster pipeline layout
    // (four texture sets + the frame block; VulkanScene::gbufferPipelineLayout adds the material maps on sets 6 and
    // 7, which gbuffer.frag reads); `remasterVertexSpv`: scene_rm.vert.spv. The G-buffer
    // prepass uses both, so it draws exactly the scene pass's (jittered) geometry.
    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkQueue queue, VkCommandPool commandPool,
                    const std::array<VkFormat, 3>& sceneFormats, VkFormat depthFormat, const RemasterModes& modes,
                    const RayTracingSettings& settings, std::uint32_t framesInFlight,
                    VkPipelineLayout remasterLayout, const std::vector<char>& remasterVertexSpv, std::string& error);
    void shutdown();
    bool ready() const { return ready_; }
    // The canary's workload (1 = full): the ray budgets of the scene pass and AO, and the path tracer's samples,
    // bounces and photons, are scaled down while a scene's first frames prove the GPU's speed.
    void setWorkloadScale(float scale);
    // Ray quality level 0..3 (lane perf; RayTracingSettings::quality): GI rays, rough-reflection rays and AO rays per
    // pixel (kRayQuality in VulkanRemaster.cpp). Applies at the full workload only.
    void setRayQuality(int level) { rayQuality_ = std::clamp(level, 0, 3); }
    // TLAS culling (lane perf; RemasterSettings::culling): a creature, door or placeable that is neither near the eye
    // (kRtKeepRadius) nor inside the view's side planes (with a margin) stays out of this frame's TLAS, and its BLAS is
    // not refit. Never with the path tracer (its bounces see the whole area).
    void setRtCulling(bool on) { rtCulling_ = on; }
    // Renders per frame of the picture (--record-substeps n while recording, else 1): the temporal histories (AO, GI,
    // emissive, rough reflections) hold n times as many renders, so they span the same picture frames as at one
    // render per frame and the n renders lower their noise instead of only refreshing it.
    void setHistoryScale(std::uint32_t renders) { historyScale_ = std::clamp(renders, 1u, 64u); }
    std::uint32_t historyScale() const { return historyScale_; }
    int rayQuality() const { return rayQuality_; }
    // GI ray pooling (lane perf; RayTracingSettings::giPool, rt_gi.comp -DGI_POOL): from 4 GI rays a pixel up,
    // each pixel traces a quarter and shares its 2x2 block's. lastGiMs: the GI pass of the last frame read back (its
    // own two timestamps, always on with GI), -1 before the first.
    void setGiPooling(bool on) { giPooling_ = on; }
    bool giPooling() const { return giPooling_; }
    double lastGiMs() const { return lastGiMs_; }
    // The rays per pixel a level gives: GI, rough reflections, AO (with the settings' AO rays as the floor).
    struct RayCounts {
        int gi = 1;
        int reflections = 1;
        int ao = 2;
    };
    RayCounts rayCounts(int level) const;
    float workloadScale() const { return workloadScale_; }
    // What the geometry and light sanitising refused since the last call (logged per module by the backend).
    SanitizeTally takeSanitizeTally();
    const RemasterModes& modes() const { return modes_; }

    // ---- scene ---------------------------------------------------------------------------------
    // A new scene: every BLAS and the radiance cache go. The caller waited for the device.
    void sceneChanged();
    // The surface material table's device address (VulkanScene::surfaceTableAddress), written into every
    // GeomRecord (lane materials, shaders/surface_material.glsl). 0: none.
    void setSurfaceTable(VkDeviceAddress address) { surfaceTable_ = address; }
    // The table's CPU copy (VulkanScene::surfaceRecords_): its emitters (lights, signs, screens) join emissive[].
    void setSurfaceRecords(const std::vector<kotor::GpuSurfaceMaterial>* records) { surfaceRecords_ = records; }
    // Batches whose glow this frame is not their texture's record (lamps switched by the time of day).
    void setEmitterOverrides(const std::unordered_map<const kotor::TextureBatch*, kotor::EmitterOverride>* overrides)
    {
        emitterOverrides_ = overrides;
    }

    // The light the GI rays bounce (rt_gi.comp GiLight, std140; docs/remaster/raytracing.md "AO and GI"). Relit frame
    // (lane relight): the relight frame block's key light, sky and lights, so the bounce is of the live light. Retail
    // frame: only mode[1], the scene file's gi_strength for lightmapped receivers. Set before prepare each frame.
    static constexpr std::size_t kGiLights = 32;
    struct GiLightBlock {
        float key[4];         // xyz toward the key light, w 1 = it lights
        float keyRadiance[4]; // rgb, w the key light's angular radius (tan)
        float sky[4];         // rgb from above, w relight's lightmap_ao
        float ground[4];      // rgb from below, w unused
        float mode[4];        // x 1 relit, y gi_strength (retail, lightmapped), z light count, w emissive-class radiance
        float lightPosition[kGiLights][4]; // xyz, w radius
        float lightColour[kGiLights][4];   // rgb linear, w 0 point, 2 + cos(inner cone) spot
        float lightSpot[kGiLights][4];     // xyz direction, w cos(outer cone)
    };
    void setGiLight(const GiLightBlock& block) { giLight_ = block; }
    // Lane worlds: rooms (Scene::rooms, nonzero = hidden) the rays do not see: the sky rooms the procedural sky
    // replaces, so reflections and GI miss to that sky instead of the old dome's painted clouds. Null: none.
    void setHiddenRooms(const std::vector<std::uint8_t>* rooms) { hiddenRooms_ = rooms; }
    bool relitFrame() const { return giLight_.mode[0] > 0.5f; }
    // After traceScreen: this frame's denoised GI (irradiance / pi) and the G-buffer depth it was traced from, or
    // VK_NULL_HANDLE when GI did not run this frame. Both stay in GENERAL.
    VkImageView giResultView() const { return traced_ && modes_.rtGi ? giResult_ : VK_NULL_HANDLE; }
    VkImageView gbufferDepthView() const { return gDepth_.view; }
    // The scene's textures (index = Scene::textures index) for hit shading and alpha tests.
    void setTextures(const std::vector<VkImageView>& views, const std::vector<VkSampler>& samplers);
    void resize(VkExtent2D extent);

    // ---- frame -----------------------------------------------------------------------------------
    // Start of the frame's command buffer (slot = the frame in flight): timestamps and the barrier
    // that orders this frame's remaster work after the last one's.
    void beginFrame(VkCommandBuffer commandBuffer, std::uint32_t slot);
    // Outside any rendering: BLAS / TLAS builds, the frame block, the shadow map.
    // `viewProjection` / `previousViewProjection`: rm-frame's jittered matrix of this frame (what the
    // scene and G-buffer draw with) and the last frame's (SceneMotion).
    void prepare(VkCommandBuffer commandBuffer, const kotor::Scene& scene, const SceneCamera& camera, VkExtent2D extent,
                 const float* viewProjection, const float* previousViewProjection, bool cut,
                 const std::vector<RemasterInstance>& instances, kotor::Vec3 shadowFocus);
    // G-buffer prepass for the traced shadows / reflections and AO / GI: begins rendering on the G-buffer (the
    // scene records its solid batches with gbufferPipeline()), then endGBuffer, then traceScreen runs the ray
    // and denoise passes.
    void beginGBuffer(VkCommandBuffer commandBuffer);
    void endGBuffer(VkCommandBuffer commandBuffer);
    // With --rt-reflections, after the G-buffer: the mirror layer, the nearest environment-mapped surface at
    // every pixel (the scene records only those batches, with mirrorPipeline()), closed by endGBuffer too. The
    // G-buffer keeps one surface per pixel; a mirror floor seen through a blended surface still gets its ray.
    bool mirrorReady() const { return mirrorPipeline_ != VK_NULL_HANDLE && mDepth_.view != VK_NULL_HANDLE; }
    // rt_reflections.comp's target of this frame slot (GENERAL; rgb the mirror ray's hit, a = 1 where it hit).
    VkImageView reflectionView() const { return tracedReflection_[slot_].view; }
    // Lane water: the textures it hides (retail's surf particles cast no emissive light then); null: none.
    void setWaterHidden(const std::vector<std::uint8_t>* hidden) { waterHidden_ = hidden; }
    // Lane worlds: translucent washes over the ground (kotor::translucentWashTextures) stop no ray; null: none.
    void setWashTextures(const std::vector<std::uint8_t>* wash) { washTextures_ = wash; }
    // The G-buffer's targets with the traced scene passes (gbuffer.frag RM_TRACED): normal, albedo, shade, geometry;
    // the mirror layer uses the last two. Lane water draws into both (render/VulkanWater.h).
    static constexpr std::array<VkFormat, 4> kGBufferFormats = {VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R8G8B8A8_UNORM,
                                                                VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R32G32B32A32_SFLOAT};
    void beginMirror(VkCommandBuffer commandBuffer);
    void traceScreen(VkCommandBuffer commandBuffer);
    // The G-buffer and ray passes can run this frame (prepared, targets sized).
    bool screenReady() const;
    bool traced() const { return traced_; }
    // The scene variant may draw this frame: prepared, and with --rt-shadows / --rt-reflections their targets
    // were traced this frame (traceScreen). Otherwise the scene draws with the remaster pipelines.
    bool sceneInputsReady() const { return prepared_ && (!modes_.tracedScene() || sceneTraced_); }
    // The traced shadow and reflection passes (rt_shadows.comp, rt_reflections.comp) on this frame's G-buffer:
    // after traceScreen, outside rendering, before the scene pass; the backend records them in the scene's
    // watchdog segment, where the scene's fragments traced these rays before. Once a frame.
    void traceSceneRays(VkCommandBuffer commandBuffer);
    // prepare() ran this frame and its descriptors are valid (the scene pipelines may bind sceneSet()).
    bool prepared() const { return prepared_; }
    // Inside the scene pass, after the solid surfaces: AO and GI onto the colour.
    void composite(VkCommandBuffer commandBuffer, VkExtent2D extent);
    // Path tracing / caustics (lane rm-pt, VulkanPathTracer): prepared this frame and ready to run.
    bool midSceneReady() const;
    // Outside rendering, after the scene's solid surfaces: the path tracing / caustic passes read the
    // depth and motion targets (left in their attachment layouts again afterwards).
    void traceMidScene(VkCommandBuffer commandBuffer, const RemasterSceneTargets& targets);
    // Inside the resumed scene pass, before the blended surfaces: the result onto the HDR colour.
    void compositeMidScene(VkCommandBuffer commandBuffer, VkExtent2D extent);
    // After the scene pass (timestamps).
    void endScene(VkCommandBuffer commandBuffer);
    void endFrame(VkCommandBuffer commandBuffer);

    // ---- scene pipelines (VulkanScene builds the scene variants with these) ----------------------
    VkPipeline gbufferPipeline() const { return gbufferPipeline_; }
    VkPipeline mirrorPipeline() const { return mirrorPipeline_; }
    // The fragment shader of the scene variant (shaders/rt/scene_rt.frag) and its set 5.
    std::span<const std::uint32_t> sceneFragmentSpv(bool nature = false) const;
    VkDescriptorSetLayout sceneSetLayout() const
    {
        return modes_.tracedScene() ? tracedSceneSetLayout_ : smSetLayout_;
    }
    VkDescriptorSet sceneSet() const;
    std::uint32_t slot() const { return slot_; }

    // ---- shared helpers (denoiser / cache implementations) ------------------------------------------
    struct Image {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
        VkFormat format = VK_FORMAT_UNDEFINED;
    };
    VkDevice device() const { return device_; }
    VkExtent2D extent() const { return extent_; }
    std::uint64_t frameNumber() const { return frameNumber_; }
    bool createImage(VkFormat format, VkImageUsageFlags usage, VkImageAspectFlags aspect, Image& out, std::string& error);
    void destroyImage(Image& image);
    bool createBuffer(VkDeviceSize size, VkBufferUsageFlags usage, VkMemoryPropertyFlags properties, VkBuffer& buffer,
                      VkDeviceMemory& memory, std::string& error);
    VkShaderModule shaderModule(const std::uint32_t* code, std::size_t bytes);
    bool createComputePipeline(const std::uint32_t* code, std::size_t bytes, VkPipelineLayout layout, VkPipeline& out,
                               std::string& error);
    VkDescriptorSetLayout createSetLayout(const std::vector<std::pair<VkDescriptorType, std::uint32_t>>& bindings,
                                          VkShaderStageFlags stages);
    VkDescriptorSet allocateSet(VkDescriptorSetLayout layout);
    void writeImage(VkDescriptorSet set, std::uint32_t binding, VkDescriptorType type, VkImageView view,
                    VkSampler sampler = VK_NULL_HANDLE);
    VkDescriptorSetLayout rtSetLayout() const { return rtSetLayout_; }
    VkDescriptorSet rtSet() const;
    VkDescriptorSetLayout screenSetLayout() const { return screenSetLayout_; }
    VkSampler pointSampler() const { return pointSampler_; }
    VkImageView gbufferNormalView() const;
    VkImageView positionView(bool previous) const;
    void computeBarrier(VkCommandBuffer commandBuffer) const;
    std::uint32_t slotCount() const { return slots_; }
    std::uint32_t textureCapacity() const { return textureCapacity_; }
    VkPhysicalDevice physicalDevice() const { return physicalDevice_; }
    const RayTracingSettings& settings() const { return settings_; }
    float timestampPeriod() const { return timestampPeriod_; }
    const std::array<VkFormat, 3>& sceneFormats() const { return sceneFormats_; }
    VkFormat depthFormat() const { return depthFormat_; }
    // Scene textures the bindless array holds, the trailing white one included.
    // What rm-rt's lights[] and emissive[] hold this frame, in their order (the path tracer's light CDF
    // weighs them on the CPU; the shaders read the lists themselves, rt_lights.glsl).
    struct LightSummary {
        kotor::Vec3 position;
        kotor::Vec3 colour; // colour x multiplier (display terms)
        float radius = 0.0f;
    };
    struct EmissiveSummary {
        kotor::Vec3 centre;
        float power = 0.0f; // area x the strongest radiance channel (before the texel)
    };
    const std::vector<LightSummary>& lightSummaries() const { return lightSummaries_; }
    const std::vector<EmissiveSummary>& emissiveSummaries() const { return emissiveSummaries_; }
    std::uint32_t emissiveCount() const { return emissiveCount_; }
    std::uint32_t lightCount() const { return lightCount_; } // lights[] entries uploaded this frame
    float emissiveThreshold() const { return std::max(settings_.emissiveThreshold, 0.01f); }
    std::uint32_t textureCount() const
    {
        return static_cast<std::uint32_t>(std::min<std::size_t>(textureViews_.size(), textureCapacity_));
    }

private:
    // Rendering on a G-buffer layer: up to four colour targets and a depth target, cleared.
    void beginLayer(VkCommandBuffer commandBuffer, const VkImageView* views, std::uint32_t colourCount,
                    VkImageView depthView);
    struct Blas {
        VkAccelerationStructureKHR handle = VK_NULL_HANDLE;
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkDeviceAddress address = 0;
        VkDeviceSize storage = 0;      // the size it was created with
        std::uint64_t revision = ~0ull;
        std::uint32_t updates = 0;
        bool built = false;
    };
    struct Part {
        std::uint32_t firstIndex = 0;  // in the entry's filtered RT index list (BlasEntry::rtIndices)
        std::uint32_t indexCount = 0;
        std::uint32_t sourceFirst = 0; // the batch's range in the mesh's own index buffer (raster drawing)
        std::uint32_t sourceCount = 0;
        std::uint32_t texture = 0;
        std::uint32_t lightmap = UINT32_MAX;
        std::uint32_t flags = 0;
        float alphaRef = -1.0f;
        std::uint32_t envmap = UINT32_MAX;
        std::uint32_t bumpmap = UINT32_MAX;
        float bumpSpecular = 0.0f;
        std::array<float, 4> diffuse{1.0f, 1.0f, 1.0f, 0.0f};
        std::uint32_t batch = UINT32_MAX; // index into the instance's batches (the path tracer's material)
    };
    struct BlasEntry {
        VkBuffer vertexBuffer = VK_NULL_HANDLE;
        VkBuffer indexBuffer = VK_NULL_HANDLE;
        std::uint32_t vertexCount = 0;
        std::uint64_t signature = 0;   // of the parts asked for (before the index check below)
        bool dynamic = false;
        std::vector<Part> parts;       // what the BLAS holds: the asked parts whose indices are all in range
        // The triangles the BLAS and the hit shading read: the parts' triangles without the zero-area and
        // near-degenerate ones (host-visible, written once when the entry is (re)described). The mesh's own
        // index buffer stays as it is for raster drawing.
        Blas rtIndices{};
        std::array<Blas, kMaxSlots> copies{};
        VkDeviceSize buildScratch = 0;
        VkDeviceSize updateScratch = 0;
        VkDeviceSize storage = 0;
        std::uint64_t lastUsed = 0;
    };
    struct SlotResources {
        VkBuffer frameBuffer = VK_NULL_HANDLE;
        VkDeviceMemory frameMemory = VK_NULL_HANDLE;
        void* frameMapped = nullptr;
        VkBuffer rayCounterBuffer = VK_NULL_HANDLE; // the scene pass's ray counter (kSceneRayBudget)
        VkDeviceMemory rayCounterMemory = VK_NULL_HANDLE;
        VkDeviceAddress rayCounterAddress = 0;
        VkBuffer recordBuffer = VK_NULL_HANDLE;
        VkDeviceMemory recordMemory = VK_NULL_HANDLE;
        void* recordMapped = nullptr;
        VkDeviceSize recordCapacity = 0;
        VkBuffer instanceBuffer = VK_NULL_HANDLE;
        VkDeviceMemory instanceMemory = VK_NULL_HANDLE;
        void* instanceMapped = nullptr;
        std::uint32_t instanceCapacity = 0;
        Blas tlas;
        std::uint32_t tlasCapacity = 0;
        VkBuffer scratchBuffer = VK_NULL_HANDLE;
        VkDeviceMemory scratchMemory = VK_NULL_HANDLE;
        VkDeviceSize scratchCapacity = 0;
        VkDeviceAddress scratchAddress = 0;
        VkDescriptorSet rtSet = VK_NULL_HANDLE;     // ray tracing set (TLAS, frame, records, textures)
        VkDescriptorSet smSet = VK_NULL_HANDLE;     // shadow map variant set (frame, cube)
        VkDescriptorSet aoSet = VK_NULL_HANDLE;     // screen set of the AO pass
        VkDescriptorSet giSet = VK_NULL_HANDLE;     // screen set of the GI pass
        VkDescriptorSet giLightSet = VK_NULL_HANDLE; // set 3 of the GI pass: the GiLight block
        VkBuffer giLightBuffer = VK_NULL_HANDLE;
        VkDeviceMemory giLightMemory = VK_NULL_HANDLE;
        void* giLightMapped = nullptr;
        VkDescriptorSet emissiveSet = VK_NULL_HANDLE; // screen set of the emissive pass
        std::array<VkDescriptorSet, 2> reservoirSets{}; // emissive pass 0 and 1 (set 2)
        VkDescriptorSet compositeSet = VK_NULL_HANDLE;
        // Traced scene passes: their compute set (set 1) and the scene variant's set 5, and their targets
        // (one per frame in flight: the scene pass of this slot's frame reads them).
        VkDescriptorSet tracedSet = VK_NULL_HANDLE;
        VkDescriptorSet tracedSceneSet = VK_NULL_HANDLE;
        // The reflection denoiser's set (1) per pass: temporal, a-trous 1, a-trous 2 (rt_refl_denoise.glsl).
        std::array<VkDescriptorSet, 3> reflectionDenoiseSets{};
        // lights[] and emissive[] (shaders/rt/rt_lights.glsl), host visible, rewritten every frame.
        VkBuffer lightBuffer = VK_NULL_HANDLE;
        VkDeviceMemory lightMemory = VK_NULL_HANDLE;
        void* lightMapped = nullptr;
        VkDeviceSize lightCapacity = 0;
        VkBuffer emissiveBuffer = VK_NULL_HANDLE;
        VkDeviceMemory emissiveMemory = VK_NULL_HANDLE;
        void* emissiveMapped = nullptr;
        VkDeviceSize emissiveCapacity = 0;
        bool texturesWritten = false;
        std::uint32_t texturesInSet = 0; // textures[] descriptors written (the shaders check indices against it)
        std::uint32_t recordCount = 0;   // records[] entries this slot's TLAS refers to
        bool hasFrame = false;           // this frame's TLAS was built and the set points at it
    };

    bool createSetLayouts(std::string& error);
    bool createGBufferPipeline(std::string& error);
    bool createCompositePipelines(std::string& error);
    bool createScreenResources(std::string& error);
    bool createShadowMapResources(std::string& error);
    bool createTracedResources(std::string& error);
    void writeTracedSets();
    void traceScene(VkCommandBuffer commandBuffer);
    void denoiseReflections(VkCommandBuffer commandBuffer);
    bool sceneTargetsReady() const;
    void destroyScreenImages();
    bool createScreenImages(std::string& error);
    void destroyBlas(Blas& blas);
    void retire(Blas& blas);
    bool filterRtTriangles(const RemasterInstance& instance, BlasEntry& entry);
    static bool saneInstanceScale(const float* model16);
    void retireEntry(BlasEntry& entry);  // its BLAS copies and its RT index list, after the frames in flight
    void destroyEntry(BlasEntry& entry); // the same now (the device is idle)
    void collectGarbage(bool all);
    bool ensureBuffer(VkDeviceSize needed, VkBufferUsageFlags usage, VkBuffer& buffer, VkDeviceMemory& memory,
                      void** mapped, VkDeviceSize& capacity, bool deviceLocal);
    VkDeviceAddress bufferAddress(VkBuffer buffer) const;
    // A mesh's place in this frame's TLAS.
    struct Placed {
        const RemasterInstance* instance;
        BlasEntry* entry;
        Blas* blas;
    };
    const char* checkTlasInstance(const Placed& p, const std::unordered_set<const Blas*>& queued,
                                  const VkAccelerationStructureInstanceKHR& instance) const;
    void buildAccelerationStructures(VkCommandBuffer commandBuffer, const std::vector<RemasterInstance>& instances,
                                     const kotor::Vec3& eye, const float* viewProjection);
    // TLAS culling: whether a dynamic instance stays in this frame's TLAS (setRtCulling).
    bool rtKeeps(const RemasterInstance& instance, const kotor::Vec3& eye, const CullFrustum& frustum) const;
    void writeFrameBlock(const kotor::Scene& scene, const SceneCamera& camera, VkExtent2D extent,
                         const float* viewProjection, const float* previousViewProjection);
    // lights[] and emissive[] for this frame (rt_lights.glsl); fills lightIndex_ (scene light -> lights[]).
    void writeLights(const kotor::Scene& scene, const std::vector<RemasterInstance>& instances);
    bool createEmissiveResources(std::string& error);
    void renderShadowMap(VkCommandBuffer commandBuffer, const kotor::Scene& scene,
                         const std::vector<RemasterInstance>& instances, kotor::Vec3 focus);
    void updateSlotSets();
    void stamp(VkCommandBuffer commandBuffer, std::uint32_t marker);
    void readTimestamps(std::uint32_t slot);

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkQueue queue_ = VK_NULL_HANDLE;
    VkCommandPool commandPool_ = VK_NULL_HANDLE;
    std::array<VkFormat, 3> sceneFormats_{};
    VkFormat depthFormat_ = VK_FORMAT_UNDEFINED;
    RemasterModes modes_;
    RayTracingSettings settings_;
    std::uint32_t slots_ = 2;
    std::uint32_t slot_ = 0;
    std::uint64_t frameNumber_ = 0;
    // Ray tracing triangle filter (filterRtTriangles) since the last log line: logged at the next frame's build.
    struct RtFilterLog {
        std::uint32_t meshes = 0;
        std::uint32_t triangles = 0;
        std::uint32_t duplicate = 0;
        std::uint32_t area = 0;
    } rtFilterLog_;
    bool ready_ = false;
    bool prepared_ = false; // prepare() ran this frame
    bool traced_ = false;   // traceScreen() ran the screen passes (AO, GI, emissive) this frame
    bool sceneTraced_ = false;       // traceScreen() readied the traced shadow / reflection passes this frame
    bool sceneRaysRecorded_ = false; // traceSceneRays() recorded them
    bool resetHistory_ = true;
    bool cutPending_ = false;           // a camera cut this frame (prepare): see there
    std::array<float, 16> lastViewProj_{}; // the last frame's jittered view-projection (writeFrameBlock)
    bool hasLastViewProj_ = false;
    VkShaderModule sceneVertex_ = VK_NULL_HANDLE; // scene_rm.vert (G-buffer prepass)
    VkExtent2D extent_{};
    VkPhysicalDeviceMemoryProperties memoryProperties_{};
    VkDeviceSize scratchAlignment_ = 256;

    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    VkPipelineLayout remasterLayout_ = VK_NULL_HANDLE;        // VulkanScene's remaster layout (not owned)
    VkDescriptorSetLayout rtSetLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout smSetLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout screenSetLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout compositeSetLayout_ = VK_NULL_HANDLE;
    VkPipeline gbufferPipeline_ = VK_NULL_HANDLE;
    VkPipeline mirrorPipeline_ = VK_NULL_HANDLE; // the RM_TRACED G-buffer shader on the mirror layer's targets
    VkPipelineLayout screenLayout_ = VK_NULL_HANDLE;   // AO (rt set, screen set)
    VkPipelineLayout giLayout_ = VK_NULL_HANDLE;       // GI (rt set, screen set, cache set)
    VkDescriptorSetLayout giLightSetLayout_ = VK_NULL_HANDLE; // the GI pass's set 3 (GiLight)
    GiLightBlock giLight_{};
    VkPipeline aoPipeline_ = VK_NULL_HANDLE;
    VkPipeline giPipeline_ = VK_NULL_HANDLE;
    VkPipeline giPoolPipeline_ = VK_NULL_HANDLE; // rt_gi.comp -DGI_POOL (setGiPooling)
    VkPipeline cacheResolvePipeline_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout reservoirSetLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout emissiveLayout_ = VK_NULL_HANDLE; // rt set, screen set, reservoir set
    VkPipeline emissivePipeline_ = VK_NULL_HANDLE;
    VkPipelineLayout compositeLayout_ = VK_NULL_HANDLE;
    VkPipeline compositeScale_ = VK_NULL_HANDLE; // destination x AO (blend ZERO, SRC_COLOR)
    VkPipeline compositeAdd_ = VK_NULL_HANDLE;   // + GI (blend ONE, ONE)
    // Traced scene passes (rt_shadows.comp, rt_reflections.comp): set 0 the rt set, set 1 tracedSetLayout_
    // (G-buffer depth, shade and geometry normals, the shadow and reflection targets).
    VkDescriptorSetLayout tracedSetLayout_ = VK_NULL_HANDLE;
    // The scene variant's set 5 (scene_rt.frag RM_TRACED): frame block, shadow and reflection targets, G-buffer depth.
    VkDescriptorSetLayout tracedSceneSetLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout tracedLayout_ = VK_NULL_HANDLE;
    VkPipeline shadowsPipeline_ = VK_NULL_HANDLE;
    VkPipeline reflectionsPipeline_ = VK_NULL_HANDLE;
    // The reflection denoiser (rt_refl_temporal.comp, rt_refl_atrous.comp): set 0 the rt set, set 1 its images.
    VkDescriptorSetLayout reflectionDenoiseSetLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout reflectionDenoiseLayout_ = VK_NULL_HANDLE;
    VkPipeline reflectionTemporalPipeline_ = VK_NULL_HANDLE;
    VkPipeline reflectionAtrousPipeline_ = VK_NULL_HANDLE;
    VkSampler pointSampler_ = VK_NULL_HANDLE;
    VkSampler cubeSampler_ = VK_NULL_HANDLE;
    std::uint32_t textureCapacity_ = 0;
    VkDeviceAddress surfaceTable_ = 0;
    const std::vector<kotor::GpuSurfaceMaterial>* surfaceRecords_ = nullptr;
    const std::unordered_map<const kotor::TextureBatch*, kotor::EmitterOverride>* emitterOverrides_ = nullptr;
    std::vector<VkImageView> textureViews_;
    std::vector<VkSampler> textureSamplers_;

    std::array<SlotResources, kMaxSlots> slotData_{};
    std::unordered_map<std::uint64_t, BlasEntry> blas_;
    std::vector<std::pair<std::uint64_t, Blas>> graveyard_;
    VkDeviceSize blasBytes_ = 0;
    std::uint32_t blasBuilds_ = 0;
    std::uint32_t blasUpdates_ = 0;
    std::uint32_t lastInstanceCount_ = 0;
    // One submission must never hold a long GPU job (a TDR on AMD, lane rm-audit 4 Dec): BLAS builds past
    // kBlasBuildTrianglesPerFrame wait for the next frames (their meshes stay out of the TLAS until then),
    // and a frame that builds much traces no ray: the builds and the first rays land in different submits.
    std::uint64_t buildTriangles_ = 0;   // full BLAS builds recorded this frame, in triangles
    std::uint32_t buildsDeferred_ = 0;   // full builds left for a later frame
    bool traceHeld_ = false;             // this frame builds, the next one traces
    std::uint32_t asStatsLogged_ = 0;
    std::uint64_t asChecked_ = 0; // TLAS instances checked (checkTlasInstance)
    std::uint64_t asRefused_ = 0;
    std::uint32_t asRefusedLogged_ = 0;

    // Screen passes.
    Image gNormal_;
    Image gAlbedo_;
    Image gDepth_;
    Image gShade_;    // RM_TRACED G-buffer: the scene shader's shading normal, w = 8 + flags (RGBA16F)
    Image gGeometry_; // RM_TRACED G-buffer: the geometric normal facing the eye (RGBA16F)
    Image mDepth_;    // the mirror layer (--rt-reflections): the nearest environment-mapped surface (D32)
    Image mShade_;    //   its gShade_ (RGBA16F)
    Image mGeometry_; //   its gGeometry_ (RGBA16F)
    std::array<Image, kMaxSlots> tracedShadow_{};     // rt_shadows.comp: 4 bits per casting light (RGBA16UI)
    const std::vector<std::uint8_t>* waterHidden_ = nullptr;
    const std::vector<std::uint8_t>* washTextures_ = nullptr;
    std::array<Image, kMaxSlots> tracedReflection_{}; // the denoised reflection the scene pass reads (RGBA16F)
    // The reflection denoiser (--rt-reflections, RGBA32F): the traced surface per pixel and the accumulated signal,
    // this frame's and the last (frame parity), and the a-trous passes' intermediate.
    std::array<Image, 2> reflectionSurface_{};
    std::array<Image, 2> reflectionHistory_{};
    Image reflectionTemp_;
    bool reflectionHistoryValid_ = false;
    Image aoNoisy_;
    Image giNoisy_;
    Image emissiveNoisy_;
    // ReSTIR reservoirs, one per pixel (48 bytes), this frame's and the last (frame parity).
    std::array<VkBuffer, 2> reservoirBuffers_{};
    std::array<VkDeviceMemory, 2> reservoirMemory_{};
    VkImageView emissiveResult_ = VK_NULL_HANDLE;
    std::vector<std::uint32_t> lightIndex_; // scene light -> lights[] index, or UINT32_MAX
    VkExtent2D preparedExtent_{}; // the extent the frame block describes (screen passes need extent_)
    bool duplicateKeyLogged_ = false;
    bool rangeLogged_ = false;
    std::uint32_t lightCount_ = 0;
    std::uint32_t emissiveCount_ = 0;
    std::vector<LightSummary> lightSummaries_;
    // This frame's lit lightsaber blades (render/SaberLights.h); lights[] lists them after the area's lights.
    std::vector<SaberBladeLight> saberLights_;
    std::vector<EmissiveSummary> emissiveSummaries_;
    bool emissiveLogged_ = false;   // the per-scene emissive breakdown was logged
    std::array<Image, 2> positions_{};
    bool screenImagesReady_ = false;
    bool screenLayoutsReady_ = false;
    VkImageView aoResult_ = VK_NULL_HANDLE;
    VkImageView giResult_ = VK_NULL_HANDLE;
    std::unique_ptr<RemasterDenoiser> denoiser_;
    std::unique_ptr<RemasterRadianceCache> cache_;
    bool cacheCleared_ = false;
    bool cacheRelit_ = false; // the cache holds a relit frame's light (linear), not a retail one's

    // Shadow map (raster fallback).
    Image shadowCube_;          // R32F, 6 layers, cube compatible
    std::array<VkImageView, 6> shadowFaces_{};
    Image shadowDepth_;
    VkPipelineLayout shadowMapLayout_ = VK_NULL_HANDLE;
    VkPipeline shadowMapPipeline_ = VK_NULL_HANDLE;
    bool shadowCubeInitialized_ = false;
    std::array<float, 4> shadowLight_{}; // xyz, w = far (0: none this frame)
    float shadowIntensity_ = 0.0f;
    static constexpr std::uint32_t kShadowMapSize = 1024;

    // Path tracing and caustics (lane rm-pt): water and translucent panes join the acceleration
    // structure as transmissive geometry (kGeomTransmissive) only while these run.
    std::unique_ptr<VulkanPathTracer> pathTracer_;
    bool includeTransmissive_ = false;
    const std::vector<std::uint8_t>* hiddenRooms_ = nullptr;
    const kotor::Scene* scene_ = nullptr; // the scene of the frame being prepared
    std::unordered_map<std::uint32_t, bool> paneTextures_; // texture -> translucent over most of its area
    bool translucentPane(std::uint32_t texture);
    bool midScenePrepared_ = false;

    float workloadScale_ = 1.0f;
    int rayQuality_ = 0;
    std::uint32_t smallInstances_ = 0; // this frame's instances under the small mask (kMaskSmall)
    bool rtCulling_ = true;
    std::uint32_t historyScale_ = 1; // setHistoryScale
    std::uint32_t rtCulled_ = 0;       // this frame's dynamic instances TLAS culling left out
    SanitizeTally sanitize_;
    // Sanitising results per BLAS entry key and vertex revision (a dynamic mesh is checked again when it moves).
    struct SanitizedMesh {
        std::uint64_t revision = ~0ull;
        const void* vertices = nullptr;
        bool rejected = false;
        std::vector<std::uint8_t> partRejected;
    };
    std::unordered_map<std::uint64_t, SanitizedMesh> sanitized_;

    // Timestamps.
    VkQueryPool queryPool_ = VK_NULL_HANDLE;
    float timestampPeriod_ = 1.0f;
    std::array<std::uint32_t, kMaxSlots> stampMask_{};
    std::array<double, 8> timeSums_{};
    std::uint32_t timeFrames_ = 0;
    // The GI pass's timestamps (two a slot) and the pooling switch.
    VkQueryPool giQueryPool_ = VK_NULL_HANDLE;
    std::array<bool, kMaxSlots> giStamped_{};
    double lastGiMs_ = -1.0;
    bool giPooling_ = false;
};

} // namespace ke
