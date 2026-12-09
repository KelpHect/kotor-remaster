#pragma once

#include "kotor/Formats.h"
#include "kotor/ParticleVfx.h"
#include "kotor/SciFi.h"
#include "kotor/SurfaceMaterial.h"
#include "kotor/TextureCache.h"
#include "kotor/Water.h"
#include "render/Backend.h"
#include "render/SceneView.h"
#include "render/VulkanRemaster.h"

#include <volk.h>

#include <array>
#include <filesystem>
#include <cstdint>
#include <functional>
#include <span>
#include <memory>
#include <string>
#include <unordered_map>
#include <vector>

namespace ke {

// Per-frame camera inputs of the remaster scene pass (render/VulkanFrame.h builds them). Column-major,
// Vulkan clip space with the scene's flipped Y, as recordMeshes builds its own matrix.
struct SceneMotion {
    float viewProjection[16]{};   // jittered: what the rasteriser uses
    float unjittered[16]{};       // this frame without the jitter (motion vectors)
    float previous[16]{};         // the last frame without its jitter (= unjittered after a cut)
    float jitterClip[2]{};        // the jitter in clip units
    float mipBias = 0.0f;         // texture LOD bias for the temporal upscaler (scene.frag, base texture only)
    bool cut = false;             // camera jump or new scene: no object history either
};

// Vulkan scene pass. The backend owns the device/swapchain; this class owns
// the scene pipeline, buffers, texture images and the depth attachment.
class VulkanScene {
public:
    // Remaster S16-03 (Vulkan only). Set before initialize(); Classic is msaa 1, anisotropy 1. The
    // fallback flags behave as a device without the feature (tests of the deterministic fallback).
    struct Quality {
        int msaa = 1;
        int anisotropy = 1;
        bool msaaFallback = false;
        bool anisotropyFallback = false;
    };
    void setQuality(const Quality& quality) { quality_ = quality; }
    int msaaSamples() const { return static_cast<int>(msaaSamples_); }
    float anisotropy() const { return anisotropy_; }
    float worldLodBias() const { return lodBias_; }
    // Remaster world-texture sampling: anisotropy (1 = off; the device's limit at most, and only when the device
    // enabled samplerAnisotropy) and a mip LOD bias (0 = none; the upscaler's, remasterMipLodBias). Remakes the
    // world samplers and rewrites the texture descriptors; the device must be idle. Lightmaps, the white stand-in,
    // UI and post-process keep the Classic samplers. (1, 0) is Classic: the world samplers are gone.
    void setWorldSampling(int anisotropy, float lodBias);
    // The world pass draws multisampled: the backend renders into msaaColorView/msaaDepthView and
    // resolves into the swapchain image and depthView.
    bool msaaReady() const { return msaaSamples_ != VK_SAMPLE_COUNT_1_BIT && msaaColor_.view != VK_NULL_HANDLE
        && msaaDepth_.view != VK_NULL_HANDLE && msaa_.opaque != VK_NULL_HANDLE; }
    VkImageView msaaColorView() const { return msaaColor_.view; }
    VkImageView msaaDepthView() const { return msaaDepth_.view; }
    // Remaster S16-01: high-resolution replacements taken at texture upload (null: Classic).
    void setTextureCache(std::shared_ptr<kotor::TextureCache> cache) { textureCache_ = std::move(cache); }

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkCommandPool commandPool,
                    VkQueue queue, VkFormat colorFormat, std::string& error);
    bool upload(const kotor::Scene& scene, std::string& error);
    // Uploads only the textures and entity meshes it has not seen and drops those that are gone.
    // The caller has waited for the device: a dropped mesh may have been in flight.
    bool syncMeshes(const kotor::Scene& scene, std::string& error);
    void refreshEntityMeshes(const kotor::Scene& scene);
    // Ray tracing: an animated mesh's vertices live in one buffer per frame in flight, so the CPU never writes
    // vertices a frame still in flight draws, builds a BLAS from or traces against. refreshEntityMeshes keeps
    // only the newest copy; the backend calls releaseFrameSlot(s) once frame slot s's fence has signalled and
    // uploadDynamicVertices(s, n) while recording slot s, which writes that copy into slot s of each ring and
    // binds it for the frame (raster draw, BLAS build / refit, hit shading).
    void releaseFrameSlot(std::uint32_t frameSlot);
    void uploadDynamicVertices(std::uint32_t frameSlot, std::uint32_t frameSlots);
    // Re-uploads vertices [first, first + count) of the area mesh (the grass wind moves them).
    void refreshSceneVertices(const kotor::Scene& scene, std::size_t first, std::size_t count);
    // What shows where no geometry is: the fog colour when the area has fog, as on GL.
    bool hasScene() const { return scene_ != nullptr; }
    kotor::Vec3 clearColour() const { return fogOn_ ? fogColor_ : kotor::Vec3{}; }
    void resize(VkExtent2D extent, std::string& error);
    void prepareDepth(VkCommandBuffer commandBuffer);
    // Outside the render pass: copies animated textures that changed. `frameSlot` is the index of
    // the frame in flight this command buffer belongs to, below `frameSlots`.
    void updateProceduralTextures(VkCommandBuffer commandBuffer, std::uint32_t frameSlot, std::uint32_t frameSlots);
    void draw(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent);
    // ProgFX 1800: these entities leave the normal draw; drawDistortion draws them again, inside an
    // active pass with the scene's depth, each pixel the frame copy (`frameCopy`, read-only layout)
    // moved by the ring texture at `phase` (see scene.frag).
    void setDistortion(const std::vector<std::uint32_t>& entities, float phase)
    {
        distortEntities_ = entities;
        distortPhase_ = phase;
    }
    bool distortionVisible() const;
    void drawDistortion(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent,
                        VkImageView frameCopy);
    void shutdown();

    // ---- remaster frame (docs/remaster/frame.md) ------------------------------------------------
    // Builds the remaster pipelines once: the scene drawn into three colour targets (HDR colour,
    // motion vectors, reactive mask) plus depth. False (with error) when the device cannot; the
    // Classic pipelines are never touched.
    bool enableRemaster(VkFormat colour, VkFormat motion, VkFormat reactive, std::string& error);
    bool remasterReady() const { return remaster_.opaque != VK_NULL_HANDLE; }
    // Non-null: the following draw / drawDistortion record the remaster pass for frame slot `slot`
    // (below kRemasterSlots). nullptr returns to the Classic pipelines.
    void setRemasterPass(const SceneMotion* motion, std::uint32_t slot);
    static constexpr std::uint32_t kRemasterSlots = 4;
    // The frame block's floats (scene.vert "Frame"): 52, and 28 more for lane nature (natureCapable_).
    std::uint32_t frameFloats() const { return natureCapable_ ? 80u : 52u; }
    // Lane nature: the alpha cutout of foliage that sways (drawn solid instead of blended).
    static constexpr float kNatureCutout = 0.4f;
    // The scene's view-projection for a camera (Vulkan clip space, Y flipped as recordMeshes draws).
    static void viewProjectionFor(const SceneCamera& camera, float aspect, float out[16]);
    // The depth image is also sampled (FSR, debug views): SAMPLED usage and a depth-aspect view.
    // Takes effect at the next resize.
    void setDepthSampled(bool sampled) { depthSampled_ = sampled; }
    VkImage depthImage() const { return depthImage_; }
    const VkImageCreateInfo& depthImageInfo() const { return depthImageInfo_; }
    VkImageView depthSampleView() const { return depthSampleView_; }
    VkExtent2D extent() const { return extent_; }

    // ---- remaster ray tracing (docs/remaster/raytracing.md) --------------------------------------------
    // The backend's ray tracing renderer, or nullptr. Set before upload(); runs only in the remaster pass.
    // Null turns the passes off at once (the GPU watchdog may do it mid-session): nothing prepared stays in use.
    void setRayTracing(VulkanRemaster* rayTracing)
    {
        rt_ = rayTracing;
        if (rayTracing == nullptr) {
            rtPrepared_ = false;
        }
    }
    // Path tracing / caustics (lane rm-pt): called between the solid and the blended surfaces when the
    // remaster passes run mid-scene. The hook ends the rendering, records the passes and resumes it.
    void setMidSceneHook(std::function<void(VkCommandBuffer)> hook) { midSceneHook_ = std::move(hook); }
    // Lane water (render/VulkanWater.h): the scene's water layout (hidden textures, bodies, masks) while a scene light
    // file's "water" block runs (remaster only; null otherwise), and its draws: `scene` between the blended and the
    // additive surfaces (outside rendering on return as on entry; true = the traced reflection ran this frame),
    // `layer` inside the G-buffer (false) and the mirror layer (true).
    const kotor::WaterLayout* waterLayout() const { return waterOn_ ? &waterLayout_ : nullptr; }
    std::uint32_t waterRevision() const { return waterRevision_; }
    float waterMaterialF0() const;
    void setWaterHooks(std::function<void(VkCommandBuffer, bool)> scene, std::function<void(VkCommandBuffer, bool)> layer)
    {
        waterSceneHook_ = std::move(scene);
        waterLayerHook_ = std::move(layer);
    }
    // Builds the scene pipelines with the ray tracing fragment shader (sets 0-4 as the remaster
    // pipelines, set 5 the ray tracing set). After enableRemaster.
    bool enableRayTracing(VkFormat colour, VkFormat motion, VkFormat reactive, std::string& error);
    // Between setRemasterPass and the scene pass, outside any rendering: acceleration structures, the
    // shadow map, then the G-buffer prepass and the ray passes when AO or GI run.
    void prepareRayTracing(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent);
    VkDescriptorSetLayout textureSetLayout() const { return descriptorSetLayout_; }
    // ---- remaster relight mode (lane relight, render/VulkanRelight.h) ----------------------------------------------
    // Builds the scene pipelines with scene_relight.frag: sets 0-4 as the remaster pipelines, set 5 `relightSet`
    // (VulkanRelight::setLayout). After enableRemaster.
    bool enableRelight(VkFormat colour, VkFormat motion, VkFormat reactive, VkDescriptorSetLayout relightSet,
                       std::string& error);
    // Between setRemasterPass and the scene pass: the relit pass draws with `set` as set 5 (VK_NULL_HANDLE: the
    // remaster pipelines as before). The ray tracing scene pipelines win when both run.
    void setRelightPass(VkDescriptorSet set) { relightSet_ = set; }
    // ---- remaster particles (lane vfx, render/VulkanParticleVfx.h, docs/remaster/vfx.md) -------------------------
    // Builds the scene pipelines with vfx_particle.frag: sets 0-4 as the remaster pipelines, set 5 `particleSet`
    // (VulkanParticleVfx::setLayout). After enableRemaster.
    bool enableParticleVfx(VkFormat colour, VkFormat motion, VkFormat reactive, VkDescriptorSetLayout particleSet,
                           std::string& error);
    // Between setRemasterPass and the scene pass: retail's sprite emitters draw with `set` as set 5 and `settings`;
    // `hook(cmd, true)` before them (the backend makes the depth read-only), `hook(cmd, false)` after. VK_NULL_HANDLE:
    // the particles draw as before.
    void setParticleVfxPass(VkDescriptorSet set, const kotor::ParticleVfxSettings* settings,
                            std::function<void(VkCommandBuffer, bool)> hook)
    {
        particleSet_ = set;
        particleSettings_ = settings;
        particleHook_ = std::move(hook);
    }
    // Between setRemasterPass and the scene pass (lane saber): `hook(cmd, true)` makes the scene depth read-only inside
    // the scene pass (the backend ends and resumes rendering), `hook(cmd, false)` makes it writable again. The saber
    // volumes read the depth through it, so a blade behind a body stays behind it. Empty: they draw without it.
    void setDepthReadHook(std::function<void(VkCommandBuffer, bool)> hook) { depthReadHook_ = std::move(hook); }
    // Remaster: rooms the scene pass leaves out (VulkanAtmosphere's sky rooms while its procedural sky replaces
    // them), indexed by kotor::TextureBatch::room; nullptr draws every room.
    void setHiddenRooms(const std::vector<std::uint8_t>* rooms) { hiddenRooms_ = rooms; }
    // Remaster atmosphere (VulkanAtmosphere): the meshes the sun shadow map draws (what the acceleration
    // structures would hold, without needing the ray tracing buffers), and a texture's set-0 descriptor set.
    std::vector<RemasterInstance> collectShadowCasters() const { return collectInstances(false); }
    VkDescriptorSet textureDescriptor(std::uint32_t index) const
    {
        return index < textures_.size() ? textures_[index].descriptor : VK_NULL_HANDLE;
    }
    // Lane worlds: retail water and surf the water block replaces (not drawn, so they cast no shadow either), and a
    // translucent wash lying over the ground (kotor::translucentWashTextures: paint, not matter).
    bool castsNoShadow(std::uint32_t texture) const
    {
        return waterHides(texture) || (texture < washTextures_.size() && washTextures_[texture] != 0u);
    }
    VkPipelineLayout remasterPipelineLayout() const { return remasterLayout_; }
    // The ray tracing G-buffer's layout: the remaster sets 0-4 and the material maps on sets 6 and 7 (lane pbr).
    VkPipelineLayout gbufferPipelineLayout() const { return gbufferLayout_; }
    VkDescriptorSetLayout frameSetLayout() const { return frameSetLayout_; }
    static std::vector<char> shaderSpv(const char* file);

    // ---- remaster surface materials (lane materials, docs/remaster/materials.md) ------------------------
    // Before enableRemaster: the user's override file (empty: none) and the class-colour debug view. The table
    // (one kotor::GpuSurfaceMaterial per scene texture) is set 4 binding 1 of the remaster pipelines and, by
    // device address, GeomRecord's last eight bytes for the ray tracing shaders.
    void setSurfaceMaterials(std::filesystem::path overrides, bool debugView)
    {
        surfaceOverridesPath_ = std::move(overrides);
        surfaceDebug_ = debugView;
    }
    VkDeviceAddress surfaceTableAddress() const { return surfaceAddress_; }

    // ---- remaster material maps (lane pbr, docs/remaster/pbr.md) ----------------------------------------
    // Before upload: the folder of generated maps (tools/pbr/pbr_gen.py; empty: none, unless the scene light file's
    // "pbr" block names one). The relit pass binds each texture's maps as sets 6 (normal + height) and 7
    // (roughness, AO, cavity, parallax depth); textures without maps bind flat ones that change nothing.
    void setPbrDir(std::filesystem::path dir) { pbrDir_ = std::move(dir); }

    // ---- remaster vegetation (lane nature, docs/remaster/nature.md) -------------------------------------
    // Before enableRemaster: true when a scene light file may ask for "nature". The remaster scene pipelines then
    // take scene_nature.vert (wind on foliage, the dense grass) and the frame block grows by the nature fields; a
    // module without the block draws exactly as before (every draw's nature key is 0).
    void setNatureCapable(bool capable) { natureCapable_ = capable; }
    // Lane perf: view culling of the remaster's raster views (render/Culling.h). Never in the Classic frame.
    void setViewCulling(bool on) { viewCulling_ = on; }
    bool viewCulling() const { return viewCulling_; }
    // The area's VIS room flags for this frame's camera (Scene::visibleRooms), or null when nothing is culled by room.
    const std::vector<std::uint8_t>* visibleRooms() const
    {
        return scene_ != nullptr && !scene_->visibleRooms.empty() ? &scene_->visibleRooms : nullptr;
    }
    const char* sceneVertexFile() const { return natureCapable_ ? "scene_nature.vert.spv" : "scene_rm.vert.spv"; }

    bool uploadMovieFrame(int width, int height, const std::uint8_t* rgba,
                          std::string& error);
    void destroyMovieFrame();
    VkImageView movieFrameView() const { return movieFrame_.view; }
    VkSampler sampler() const { return sampler_; }

    VkImageView depthView() const { return depthView_; }
    // Depth with an 8-bit stencil, for the stencil shadows (D32_S8 where the device has it).
    VkFormat depthFormat() const { return depthFormat_; }
    // Stencil shadows (Scene::RenderShadows 00451a50): the options' gate and the scene focus.
    void setShadows(bool enabled, kotor::Vec3 focus)
    {
        shadowsOn_ = enabled;
        shadowFocus_ = focus;
    }
    // IRenderBackend::requestShadowProbe: the next frame copies its stencil (recordShadowProbe, after
    // the last pass) and finishShadowProbe counts it once that frame has completed.
    void requestShadowProbe() { shadowProbeRequested_ = true; shadowProbeReady_ = false; }
    bool recordShadowProbe(VkCommandBuffer commandBuffer);
    void finishShadowProbe();
    bool shadowProbe(std::size_t& covered, std::size_t& total) const
    {
        covered = shadowProbeCovered_;
        total = shadowProbeTotal_;
        return shadowProbeReady_;
    }
    bool ready() const { return pipeline_ != VK_NULL_HANDLE; }

    // 3D GUI preview support. A preview instance is initialize()d for its pipelines
    // and descriptors but never resize()d: it draws into the swapchain's depth.
    // Preview scenes may have no static geometry.
    void setPreviewMode(bool enabled) { previewMode_ = enabled; }
    // Frees the uploaded scene (meshes, textures); the caller waits for the device.
    void clearScene();
    // Inside an active dynamic-rendering pass (colour + depth attachment): clears the
    // view rectangle (top-left origin, clamped to the window) in colour and depth,
    // draws the view's entities, then restores the full-window viewport and scissor.
    void drawView(VkCommandBuffer commandBuffer, const PreviewView& view, VkExtent2D windowExtent);

    // Independent RGBA8 images for ImGui; the caller registers the view with ImGui.
    struct UiImage {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
    };
    bool createUiImage(int width, int height, const std::uint8_t* rgba, UiImage& out,
                       std::string& error);
    void destroyUiImage(UiImage& image);

    // Remaster emitters this frame (docs/remaster/relight.md "Lamps"): the material table's emitters and the scene
    // file lamps' own geometry, whose glow follows the lamp as it switches with the time of day. Once a frame, before
    // the relight block (relightEmitters) and the ray tracer (emitter overrides) read it.
    void updateLampGlow();
    static constexpr std::size_t kRelightEmitters = 128; // relight.glsl kRelightEmitters
    // Relit draws: per emitter slot (1-based in motion.w), strength now, luminance threshold, chroma (1/0), 0.
    const std::vector<std::array<float, 4>>& relightEmitters() const { return relightEmitters_; }
    // A nature grass batch's index count this frame (also the haze depth's): 0 outside the view, else its distance LOD's prefix.
    std::uint32_t natureGrassIndices(const kotor::TextureBatch& batch, kotor::Vec3 eye, const float* viewProjection) const;

private:
    struct GpuTexture {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
        VkDescriptorSet descriptor = VK_NULL_HANDLE;
        VkSampler sampler = VK_NULL_HANDLE; // the wrap sampler addTexture chose (ray hit shading)
        std::uint8_t wrap = 3;              // kotor::Texture::clamp bits
        bool lightmap = false;              // only ever a lightmap: Classic sampler, no anisotropy or bias
    };

    struct GpuMesh {
        VkBuffer vertexBuffer = VK_NULL_HANDLE;
        VkDeviceMemory vertexMemory = VK_NULL_HANDLE;
        VkDeviceSize vertexBytes = 0;
        VkBuffer indexBuffer = VK_NULL_HANDLE;
        VkDeviceMemory indexMemory = VK_NULL_HANDLE;
        std::vector<kotor::TextureBatch> batches;
        std::uint32_t entity = UINT32_MAX;
        bool visible = true;
        bool fx = false; // an effect model: the distortion pass never takes it
        std::uint64_t uid = 0;
        std::size_t indexCount = 0;
        std::uint64_t revision = 0; // bumped when refreshEntityMeshes moves the vertices (BLAS refits)
        std::uint64_t positionHash = 0; // the positions revision was last bumped for (ray tracing only)
        bool rtBuffers = false; // the buffers carry the device address / AS input usage (uploadMesh with ray tracing)
        // The vertex ring (ray tracing, animated meshes): vertexRing[0] is the buffer uploadMesh made (vertexMemory,
        // the BLAS cache identity); vertexBuffer is this frame's slot. ringWrite[s]: the latestWrite slot s holds.
        bool vertexRingOn = false;
        std::array<VkBuffer, 4> vertexRing{};
        std::array<VkDeviceMemory, 4> vertexRingMemory{};
        std::array<std::uint64_t, 4> ringWrite{};
        std::vector<kotor::SceneVertex> latestVertices;
        std::uint64_t latestWrite = 0;
        // Remaster motion history (only kept while the remaster pass runs). A mesh whose vertices the
        // CPU re-poses (skinned, animated nodes, danglymesh) keeps the positions it was last drawn with;
        // the others read their own position as the previous one.
        bool animated = false;
        std::vector<kotor::Vec3> currentPositions;
        std::vector<kotor::Vec3> drawnPositions;
        VkBuffer previousBuffer = VK_NULL_HANDLE; // kRemasterSlots slices of vec3 per vertex
        VkDeviceMemory previousMemory = VK_NULL_HANDLE;
        void* previousMapped = nullptr;
        std::array<float, 16> drawnModel{};
        bool hasDrawnModel = false;
        std::uint64_t motionFrame = 0;     // the remaster frame the fields below belong to
        VkDeviceSize previousOffset = 0;
        std::array<float, 12> previousModelRows{};
        // Lane nature (natureKey), only while natureCapable_: each batch's lowest and highest z in model space, the
        // share of its area facing up (normal z above 0.8) and its horizontal extent (m).
        std::vector<std::array<float, 4>> batchBounds;
        // View culling (lane perf, render/Culling.h), model space, padded for what the vertex shader may still move
        // (wind sway). cullBoxes: one per batch, only for the area's rooms (meshes_[0]); a batch whose vertices
        // refreshSceneVertices rewrites gets an invalid box (never culled). meshBox: the whole mesh, rebuilt
        // whenever its vertices are rewritten (creatures, doors, placeables).
        std::vector<CullBox> cullBoxes;
        std::vector<std::array<std::uint32_t, 2>> batchVertexRange; // lowest and highest vertex index (meshes_[0])
        CullBox meshBox;
    };

    bool addTexture(const kotor::Texture& source, bool lightmap, GpuTexture& texture, std::string& error);
    // The sampler a texture's descriptor holds: the world sampler for its wrap when one exists, else Classic's.
    VkSampler textureSampler(const GpuTexture& texture) const;
    void destroyWorldSamplers();

    // Matches shaders/scene.vert and scene.frag.
    struct PushConstants {
        float modelRows[12]{};
        float viewProjection[16]{};
        float ambient[4]{};           // rgb, w = fog far
        float lightPositions[12]{};   // xyz, w = quadratic attenuation (< 0: a direction)
        std::uint32_t lightColours[4]{}; // RGB8 of colour / 4; the last: bump cells x, y, cell x, y (0 = none)
        float fogColor[4]{};
        float eye[4]{};
        float uv[4]{};
        float params[4]{};
    };

    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;
    bool createBuffer(VkDeviceSize size, VkBufferUsageFlags usage, VkMemoryPropertyFlags properties,
                      VkBuffer& buffer, VkDeviceMemory& memory, std::string& error);
    bool createDepth(std::string& error);
    bool createPipeline(VkSampleCountFlagBits samples, VkPipeline& opaquePipeline, VkPipeline& alphaPipeline,
                        VkPipeline& additivePipeline, std::string& error);
    void applyQuality(const VkPhysicalDeviceProperties& properties);
    void destroyMsaaPipelines();
    bool createMsaaTargets(std::string& error);
    void destroyMsaaTargets();
    bool createTexture(const kotor::Texture& texture, GpuTexture& gpu, std::string& error);
    GpuMesh uploadMesh(const std::vector<kotor::SceneVertex>& vertices,
                       const std::vector<std::uint32_t>& indices,
                       const std::vector<kotor::TextureBatch>& batches, std::uint32_t entity,
                       std::string& error);
    void destroyMesh(GpuMesh& mesh);
    // Binds a mesh's vertices: binding 0 as Classic; in the remaster pass also binding 1 (the vertex as the
    // last frame drew it) and the motion fields of `push`.
    void bindMeshVertices(VkCommandBuffer commandBuffer, GpuMesh& mesh, PushConstants& push, const float* model);
    // The remaster motion history of a mesh for this frame (bindMeshVertices's first part): also run for a mesh the
    // view culls, so it comes back on screen with the right last-frame pose (no smear in FSR).
    void settleMotion(GpuMesh& mesh, const float* model);
    // The view-culling boxes of a mesh (uploadMesh) and their padding for the wind sway.
    void buildCullBoxes(GpuMesh& mesh, const std::vector<kotor::SceneVertex>& vertices,
                        const std::vector<std::uint32_t>& indices) const;
    void padCullBox(CullBox& box) const;
    void prepareMeshMotion(GpuMesh& mesh, const float* model);
    void drawBatch(VkCommandBuffer commandBuffer, const kotor::TextureBatch& batch, PushConstants& push,
                   const kotor::SampledLight& light, bool indexed);
    std::size_t recordMeshes(VkCommandBuffer commandBuffer, const SceneCamera& camera, float aspect,
                             const PreviewView* view);
    void destroyTextures();
    void destroyDepth();
    bool createShadowPipelines(VkSampleCountFlagBits samples, VkPipeline& volumePipeline, VkPipeline& fanPipeline,
                               std::string& error);
    // The scene pipelines (opaque, alpha, additive) for a set of colour targets; Classic passes its one
    // swapchain format, the remaster pass its three targets.
    bool createScenePipelines(const char* vertexFile, const char* fragmentFile, const VkFormat* formats,
                              std::uint32_t formatCount, bool remaster, VkPipelineLayout layout,
                              VkSampleCountFlagBits samples, VkPipeline& opaque, VkPipeline& alpha, VkPipeline& additive,
                              std::string& error, std::span<const std::uint32_t> fragmentSpv = {},
                              VkPipeline* modulate = nullptr);
    bool createShadowVariants(const VkFormat* formats, std::uint32_t formatCount, VkSampleCountFlagBits samples,
                              VkPipeline& volume, VkPipeline& fan, std::string& error);
    void destroyRemaster();
    bool createSurfaceTable(std::string& error);
    void writeSurfaceTable(const kotor::Scene& scene);
    void drawShadows(VkCommandBuffer commandBuffer, const SceneCamera& camera, const float* viewProjection);

    // Matches shaders/shadow.vert and shadow.frag.
    struct ShadowPush {
        float viewProjection[16]{};
        float fog[4]{};
        float eye[4]{};
        float range[4]{};
    };
    VkFormat depthFormat_ = VK_FORMAT_D32_SFLOAT;
    bool shadowsOn_ = false;
    kotor::Vec3 shadowFocus_;
    VkPipelineLayout shadowLayout_ = VK_NULL_HANDLE;
    VkPipeline shadowVolumePipeline_ = VK_NULL_HANDLE;
    VkPipeline shadowFanPipeline_ = VK_NULL_HANDLE;
    VkBuffer shadowBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory shadowMemory_ = VK_NULL_HANDLE;
    void* shadowMapped_ = nullptr;
    std::uint64_t shadowFrame_ = 0;
    bool shadowProbeRequested_ = false;
    bool shadowProbeRecorded_ = false;
    bool shadowProbeReady_ = false;
    std::size_t shadowProbeCovered_ = 0;
    std::size_t shadowProbeTotal_ = 0;
    VkBuffer shadowProbeBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory shadowProbeMemory_ = VK_NULL_HANDLE;
    VkDeviceSize shadowProbeBytes_ = 0;

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkCommandPool commandPool_ = VK_NULL_HANDLE;
    VkQueue queue_ = VK_NULL_HANDLE;
    VkPipeline pipeline_ = VK_NULL_HANDLE;
    VkPipeline alphaPipeline_ = VK_NULL_HANDLE;
    VkPipeline additivePipeline_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout descriptorSetLayout_ = VK_NULL_HANDLE;
    VkDescriptorPool descriptorPool_ = VK_NULL_HANDLE;
    std::size_t textureCapacity_ = 0;
    VkSampler sampler_ = VK_NULL_HANDLE; // clamp on both axes: movies and UI images
    // Scene textures repeat per axis unless their TXI clamps it; index = Texture::clamp (bit 0
    // clamps U, bit 1 clamps V). Entry 3 is sampler_ itself and is not destroyed twice.
    VkSampler wrapSamplers_[3] = {VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE};
    std::vector<GpuMesh> meshes_;
    const kotor::Scene* scene_ = nullptr;
    std::vector<GpuTexture> textures_;
    struct ProceduralStaging {
        std::size_t texture = 0;
        std::uint32_t revision = 0;
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        void* mapped = nullptr;
        VkDeviceSize slotBytes = 0;
    };
    std::vector<ProceduralStaging> proceduralStaging_;
    GpuTexture movieFrame_;
    VkImage depthImage_ = VK_NULL_HANDLE;
    VkImageCreateInfo depthImageInfo_{}; // what createDepth asked for (the FSR resource description)
    VkDeviceMemory depthMemory_ = VK_NULL_HANDLE;
    VkImageView depthView_ = VK_NULL_HANDLE;
    VkExtent2D extent_{};
    VkFormat colorFormat_ = VK_FORMAT_B8G8R8A8_SRGB;
    kotor::Vec3 ambient_{0.35f, 0.35f, 0.38f};
    kotor::Vec3 diffuse_{0.85f, 0.82f, 0.75f};
    kotor::Vec3 fogColor_{0.06f, 0.07f, 0.10f};
    float fogNear_ = 40.0f;
    float fogFar_ = 160.0f;
    bool fogOn_ = false;
    bool previewMode_ = false;
    VkBuffer particleBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory particleMemory_ = VK_NULL_HANDLE;
    void* particleMapped_ = nullptr;
    std::uint64_t particleFrame_ = 0;
    std::vector<std::uint32_t> distortEntities_;
    float distortPhase_ = 0.0f;
    VkDescriptorPool distortPool_ = VK_NULL_HANDLE;
    VkDescriptorSet distortSet_ = VK_NULL_HANDLE;
    VkImageView distortView_ = VK_NULL_HANDLE;
    bool distorted(const GpuMesh& mesh) const;

    // Remaster MSAA state (S16-03); all of it stays empty in Classic.
    struct MsaaPipelines {
        VkPipeline opaque = VK_NULL_HANDLE;
        VkPipeline alpha = VK_NULL_HANDLE;
        VkPipeline additive = VK_NULL_HANDLE;
        VkPipeline shadowVolume = VK_NULL_HANDLE;
        VkPipeline shadowFan = VK_NULL_HANDLE;
    };
    struct MsaaTarget {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
    };
    Quality quality_;
    VkSampleCountFlagBits msaaSamples_ = VK_SAMPLE_COUNT_1_BIT;
    float anisotropy_ = 1.0f;
    float maxAnisotropy_ = 1.0f; // device limit for the world samplers (1: samplerAnisotropy not enabled)
    float lodBias_ = 0.0f;
    MsaaPipelines msaa_;
    MsaaTarget msaaColor_;
    MsaaTarget msaaDepth_;
    bool msaaActive_ = false; // inside draw() while the multisampled pass is open
    // Remaster world samplers per wrap (anisotropy and/or LOD bias); null in Classic.
    VkSampler worldSamplers_[4] = {VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE};
    std::shared_ptr<kotor::TextureCache> textureCache_;
    // Lane pbr: per scene texture, its material maps (loadPbrMaps); index past the end or no maps: the flat pair.
    struct PbrMaps {
        GpuTexture normalHeight;            // rgb normal (128 = 0), a height
        GpuTexture surface;                 // r roughness (0: the table's), g AO, b cavity, a parallax depth / 0.1 m
        VkImageView entityView = VK_NULL_HANDLE; // `surface` with its parallax read as 0 (entities: no parallax)
        VkDescriptorSet entityDescriptor = VK_NULL_HANDLE;
        bool present = false;
    };
    void loadPbrMaps(const kotor::Scene& scene);
    void destroyPbrMaps();
    bool createPbrTexture(const std::string& name, kotor::Image image, std::uint8_t wrap, GpuTexture& texture,
                          VkImageView* entityView, VkDescriptorSet* entityDescriptor);
    std::filesystem::path pbrDir_;
    std::vector<PbrMaps> pbr_;
    PbrMaps pbrFlat_;
    VkDescriptorPool pbrPool_ = VK_NULL_HANDLE;
    VkSampler pbrSamplers_[4] = {VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE};
    // High-resolution replacements on the GPU for this scene (mips included), at most kHiresVramCap.
    static constexpr VkDeviceSize kHiresVramCap = VkDeviceSize{2048} * 1024u * 1024u;
    VkDeviceSize hiresBytes_ = 0;
    bool hiresCapLogged_ = false;
    // Remaster frame state (enableRemaster / setRemasterPass).
    struct RemasterPipelines {
        VkPipeline opaque = VK_NULL_HANDLE;
        VkPipeline alpha = VK_NULL_HANDLE;
        VkPipeline additive = VK_NULL_HANDLE;
        VkPipeline shadowVolume = VK_NULL_HANDLE;
        VkPipeline shadowFan = VK_NULL_HANDLE;
    } remaster_;
    VkDescriptorSetLayout frameSetLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout remasterLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout gbufferLayout_ = VK_NULL_HANDLE; // remasterLayout_ + an unused set 5 + the pbr sets 6 and 7
    VkDescriptorPool framePool_ = VK_NULL_HANDLE;
    VkDescriptorSet frameSet_ = VK_NULL_HANDLE;
    VkBuffer frameBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory frameMemory_ = VK_NULL_HANDLE;
    void* frameMapped_ = nullptr;
    VkDeviceSize frameStride_ = 256;
    const SceneMotion* motion_ = nullptr;  // set while a remaster pass records
    // Surface materials: a host-visible table of kSurfaceCapacity records after a 16-byte header (records,
    // debug view); written only where the device is idle (upload, syncMeshes, enableRemaster).
    static constexpr std::uint32_t kSurfaceCapacity = 16384;
    std::filesystem::path surfaceOverridesPath_;
    bool surfaceDebug_ = false;
    bool surfaceOverridesRead_ = false;
    kotor::SurfaceOverrides surfaceOverrides_;
    VkBuffer surfaceBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory surfaceMemory_ = VK_NULL_HANDLE;
    void* surfaceMapped_ = nullptr;
    std::vector<kotor::GpuSurfaceMaterial> surfaceRecords_; // a CPU copy of the table (relightMaterial reads it)
    // updateLampGlow: each glowing batch's relight emitter slot (1-based), the slots, and the batches whose glow
    // this frame is not their texture's record (the ray tracer's emissive list follows them).
    std::unordered_map<const kotor::TextureBatch*, std::uint32_t> lampSlot_;
    std::vector<std::array<float, 4>> relightEmitters_;
    std::unordered_map<const kotor::TextureBatch*, kotor::EmitterOverride> emitterOverrides_;
    bool lampGlowFullLogged_ = false;
    VkDeviceAddress surfaceAddress_ = 0;
    std::uint32_t motionSlot_ = 0;
    // Vertex ring slots handed to a frame that has not been waited for yet (uploadDynamicVertices sets,
    // releaseFrameSlot clears): a write into a busy slot would race the GPU, so it is refused and logged.
    std::array<bool, 4> vertexSlotBusy_{};
    bool vertexSlotLogged_ = false;
    bool vertexRingLogged_ = false;
    std::uint64_t motionFrame_ = 0;        // counts remaster passes
    float motionSeconds_ = 0.0f;           // scene clock since the last remaster pass
    float lastMotionClock_ = -1.0f;
    VkBuffer particleVelocityBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory particleVelocityMemory_ = VK_NULL_HANDLE;
    void* particleVelocityMapped_ = nullptr;
    bool depthSampled_ = false;
    VkImageView depthSampleView_ = VK_NULL_HANDLE;
    // Classic or remaster: what drawBatch, drawShadows and drawDistortion bind.
    VkPipelineLayout activeLayout() const { return motion_ != nullptr ? remasterLayout_ : pipelineLayout_; }

    // Remaster ray tracing (setRayTracing / enableRayTracing / prepareRayTracing).
    // recordMeshes in parts: All is the normal single pass. With the screen passes (AO, GI, emissive)
    // the pass splits around the composite: Opaque, Blended (the sorted blended surfaces that are not
    // additive), the composite, then BlendedAdditive (the additive ones and the particles). The sorted
    // order puts every additive surface last, so the split draws in the single pass's order. GBuffer
    // records every surface that writes depth and is not additive (what the composite lands on).
    // GBuffer and Mirror: the remaster's G-buffer and mirror layer (VulkanRemaster::beginGBuffer, beginMirror).
    enum class Phase { All, Opaque, Blended, BlendedAdditive, GBuffer, Mirror };
    struct PendingBlend {
        GpuMesh* mesh;
        const kotor::TextureBatch* batch;
        std::array<float, 16> model;
        kotor::SampledLight light;
        float distance;
    };
    // Lane water: what the water hides, from the scene light file (updateWaterLayout at upload and sync).
    void updateWaterLayout(const kotor::Scene& scene);
    void filterWaterBatches(std::vector<kotor::TextureBatch>& batches) const;
    bool waterHides(std::uint32_t texture) const
    {
        return waterOn_ && texture < waterLayout_.hiddenTextures.size() && waterLayout_.hiddenTextures[texture] != 0u;
    }
    kotor::WaterLayout waterLayout_;
    std::vector<std::uint8_t> washTextures_; // kotor::translucentWashTextures (updateWaterLayout)
    bool waterOn_ = false;
    std::uint32_t waterRevision_ = 0;
    std::function<void(VkCommandBuffer, bool)> waterSceneHook_;
    std::function<void(VkCommandBuffer, bool)> waterLayerHook_;
    std::vector<RemasterInstance> collectRayTracingInstances() const { return collectInstances(true); }
    std::vector<RemasterInstance> collectInstances(bool rayBuffers) const;
    void syncRayTracingTextures();
    void destroyRayTracing();
    VulkanRemaster* rt_ = nullptr;
    std::function<void(VkCommandBuffer)> midSceneHook_;
    Phase phase_ = Phase::All;
    std::vector<PendingBlend> blended_;
    // Remaster relight mode (enableRelight / setRelightPass).
    void destroyRelight();
    float relightMaterial(const kotor::TextureBatch& batch) const;
    bool relightSand(std::uint32_t texture) const;
    bool relightDecal(std::uint32_t texture) const;
    mutable std::vector<std::uint8_t> decalTextures_; // per scene texture: 1 = a painted decal (relightDecal)
    mutable const void* decalFor_ = nullptr;
    // Lane worlds: the emitter slot that marks a relight "sand" texture (scene.frag kRelightSandSlot; above the 128 lamps).
    static constexpr std::uint32_t kRelightSandSlot = 255u;
    mutable std::vector<std::uint8_t> sandTextures_; // per scene texture: 1 = relight sand (relightSand)
    mutable const void* sandFor_ = nullptr;
    // Lane nature: the draw's nature key (shaders/nature_wind.glsl), 0 for a still surface.
    std::uint32_t natureKey(const GpuMesh& mesh, const kotor::TextureBatch& batch) const;
    void writeNatureTextures(const kotor::Scene& scene);
    bool natureCapable_ = false;
    bool viewCulling_ = true;
    // Per scene texture: the sway class (bits 0-1), the flex level (bits 2-3), 16 when the file named it.
    std::vector<std::uint8_t> natureTextures_;
    std::uint32_t natureKey_ = 0; // drawBatch's first instance
    std::uint32_t natureIndices_ = 0; // drawBatch's index count for a nature grass batch (its distance LOD), 0: all
    RemasterPipelines relightPipelines_;          // opaque, alpha, additive with scene_relight.frag
    VkPipelineLayout relightLayout_ = VK_NULL_HANDLE; // remasterLayout_ + set 5 (the relight set)
    VkDescriptorSet relightSet_ = VK_NULL_HANDLE;
    // Remaster particles (enableParticleVfx / setParticleVfxPass).
    void destroyParticleVfx();
    RemasterPipelines particlePipelines_;          // opaque, alpha, additive with vfx_particle.frag
    VkPipelineLayout particleLayout_ = VK_NULL_HANDLE; // remasterLayout_ + set 5 (the particle set)
    VkDescriptorSet particleSet_ = VK_NULL_HANDLE;
    const kotor::ParticleVfxSettings* particleSettings_ = nullptr;
    std::function<void(VkCommandBuffer, bool)> particleHook_;
    bool particleVfxDraw_ = false;                 // drawBatch: this batch is a sprite on the particle pipelines
    const std::vector<std::uint8_t>* hiddenRooms_ = nullptr;
    RemasterPipelines rtPipelines_;               // opaque, alpha, additive with the ray tracing fragment shader
    VkPipelineLayout rtLayout_ = VK_NULL_HANDLE;  // remasterLayout_ + set 5
    bool rtPrepared_ = false;                     // prepareRayTracing ran this frame

    // Lane holo (render/VulkanSciFi.cpp, docs/remaster/scifi.md): the sci-fi energy surfaces of a scene whose light
    // file has a "scifi" block. Remaster only: Classic never builds, binds or reads any of it, and a remaster scene
    // without the block draws as before.
    struct EnergyPipelines {
        VkPipeline additive = VK_NULL_HANDLE; // energy.vert + energy.frag: blades and their smear, holograms, fields
        VkPipeline overlay = VK_NULL_HANDLE;  // scene_rm.vert + energy_overlay.frag, multiply: the screen overlay
    } energy_;
    bool createEnergyPipelines(const VkFormat* formats, std::uint32_t formatCount, std::string& error);
    void destroyEnergyPipelines();
    // Per scene texture: its energy kind and colour (writeSurfaceTable, after the surface table).
    void classifyEnergy(const kotor::Scene& scene);
    // drawBatch's energy route: true when it drew the batch itself (blades, holograms, force fields). `pushed`
    // false: before the batch's own draw; true: after it (the screen overlay).
    bool drawEnergyBatch(VkCommandBuffer commandBuffer, const kotor::TextureBatch& batch, PushConstants& push,
                         bool indexed, bool pushed);
    std::vector<kotor::EnergyKind> energyKinds_;
    std::vector<kotor::Vec3> energyColours_;
    bool energyLogged_ = false;
    // Lane saber (VulkanSciFi.cpp drawSaberBlades, docs/remaster/scifi.md "Saber blade"): in the remaster every lit
    // lightsaber blade is drawn as a volume (energy.frag saberVolume: an analytic glow around the blade's line,
    // white-hot core, film flicker, a motion trail from its recent lines) instead of retail's textured planes. Per
    // scene texture: 1 when it is a blade texture (w_lsabre*, or the "scifi" block's saber kind). drawBatch keeps a
    // blade batch's model rows (saberModelRows_) and skips its planes; drawSaberBlades draws the volumes after the
    // blended batches. Each blade's world line is kept for the last ~0.1 s of scene time (saberHistory_, keyed by mesh
    // uid and blade) for the trail.
    std::vector<std::uint8_t> saberTextures_;
    struct SaberSample {
        float clock = 0.0f;
        kotor::Vec3 base;
        kotor::Vec3 tip;
    };
    std::unordered_map<std::uint64_t, std::vector<SaberSample>> saberHistory_;
    std::unordered_map<std::uint64_t, std::array<float, 12>> saberModelRows_; // this frame's model rows per blade mesh
    VkBuffer bladeBuffer_ = VK_NULL_HANDLE;
    VkDeviceMemory bladeMemory_ = VK_NULL_HANDLE;
    void* bladeMapped_ = nullptr;
    std::uint64_t bladeFrame_ = 0;
    bool mainView_ = false; // recordMeshes draws the main remaster view (not a GUI preview)
    bool saberBlade(const kotor::TextureBatch& batch) const;
    bool relitGlass(const kotor::TextureBatch& batch) const; // VulkanScene.cpp: a relit windscreen (relightGlass)
    void drawSaberBlades(VkCommandBuffer commandBuffer, PushConstants& push);
    // The scene depth as a set-1 texture for saberVolume (texelFetch at the pixel): its eye ray stops at the opaque
    // surface. Rewritten when the depth view changes (resize).
    VkDescriptorSet saberDepthSet();
    std::function<void(VkCommandBuffer, bool)> depthReadHook_;
    VkDescriptorPool saberDepthPool_ = VK_NULL_HANDLE;
    VkDescriptorSet saberDepthSet_ = VK_NULL_HANDLE;
    VkImageView saberDepthView_ = VK_NULL_HANDLE;
    void destroySaberBlades();
    const GpuMesh* drawingMesh_ = nullptr; // the mesh drawBatch draws from (recordMeshes), null for particles
};

} // namespace ke
