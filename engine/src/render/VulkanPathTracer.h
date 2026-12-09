#pragma once

#include "kotor/Formats.h"
#include "render/RemasterSettings.h"
#include "render/SceneView.h"
#include "render/VulkanRemaster.h"

#include <volk.h>

#include <array>
#include <cstdint>
#include <memory>
#include <string>
#include <vector>
#include <utility>

namespace ke {

// Remaster path tracing and ray-traced caustics on Vulkan (lane rm-pt, docs/remaster/pathtracing.md).
//
// Owned by VulkanRemaster (rm-rt) and built on its acceleration structures, geometry records, bindless
// textures, frame block and denoiser interface. Runs between the scene pass's solid and blended surfaces
// (VulkanScene::draw ends the pass through the backend's hook, VulkanRemaster::traceMidScene records
// these passes, the pass resumes and compositeMidScene writes the result onto the HDR colour):
//
//   primary    the G-buffer from the rasterised depth (a ray per pixel confirms the surface), ReSTIR DI
//              candidates and temporal reuse through the motion vectors
//   di         ReSTIR DI spatial reuse, the direct light with one shadow ray
//   indirect   the paths (bounces, next-event estimation, Russian roulette), ReSTIR GI candidates and
//              temporal reuse, the mirror lobe of environment-mapped surfaces
//   gi         ReSTIR GI spatial reuse (reconnection), the indirect light
//   accumulate temporal accumulation through the motion vectors (the reference mode: a running mean)
//   denoise    RemasterDenoiser (rm-rt's svgf a-trous; FSR Ray Regeneration once AMD ships it for Vulkan)
//   photons    caustics: photons from the lights through and off water and panes, splatted on screen
//   caustic    the splats filtered in space and time
//   output     emission + albedo x (direct + indirect + caustics) + mirror, display-encoded
//
// With caustics alone (the hybrid modes or raster lighting), only the G-buffer, the caustic passes and an
// additive output run.
class VulkanPathTracer {
public:
    VulkanPathTracer();
    ~VulkanPathTracer();
    VulkanPathTracer(const VulkanPathTracer&) = delete;
    VulkanPathTracer& operator=(const VulkanPathTracer&) = delete;

    bool create(VulkanRemaster& owner, std::string& error);
    void destroy();
    bool ready() const { return ready_ && imagesReady_; }

    void resize(VkExtent2D extent);
    void sceneChanged();
    // The canary's workload (1 = full; VulkanRemaster::setWorkloadScale): below 1 the frame runs 1 sample, fewer
    // bounces and fewer photons.
    void setWorkloadScale(float scale) { workloadScale_ = scale; }
    // Start of VulkanRemaster::prepare: the frame's scene (clock).
    void setScene(const kotor::Scene& scene);
    // The scene focus (the player; retail scene +0xa8) the creature shadow's light is picked from.
    void setShadowFocus(kotor::Vec3 focus) { shadowFocus_ = focus; }

    // Geometry record materials, written while VulkanRemaster fills its records (same index).
    void beginMaterials(std::uint32_t slot, std::size_t records);
    void writeMaterial(std::uint32_t record, const kotor::TextureBatch& batch, std::uint32_t geomFlags, bool staticMesh);

    // After the acceleration structures and the frame block: lights, the light CDF, caustic targets, the
    // parameter block. False when nothing can run this frame.
    bool prepare(VkCommandBuffer commandBuffer, const kotor::Scene& scene, const SceneCamera& camera, bool cut);
    void trace(VkCommandBuffer commandBuffer, const RemasterSceneTargets& targets);
    void composite(VkCommandBuffer commandBuffer, VkExtent2D extent);

    VkImageView positionView(bool previous) const;
    VkImageView normalView() const;

private:
    using Image = VulkanRemaster::Image;
    struct Buffer {
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        void* mapped = nullptr;
        VkDeviceSize size = 0;
    };
    struct Slot {
        Buffer params;
        Buffer materials;
        Buffer lightCdf;
        Buffer targets;
        Buffer targetBatches;
        Buffer causticLights;
        std::uint64_t targetGeneration = ~0ull;
        VkDescriptorSet set = VK_NULL_HANDLE;       // the passes before the denoiser
        VkDescriptorSet outputSet = VK_NULL_HANDLE; // after it (binding 22: the denoised light)
        VkDescriptorSet compositeSet = VK_NULL_HANDLE;
        std::uint32_t stampMask = 0;
    };
    // The static mesh's water and pane triangles (pt_photons.comp Target).
    struct Target {
        float p0[4];
        float p1[4];
        float p2[4];
        float uv01[4];
        float uv2[4];
    };
    struct TargetBatch {
        std::uint32_t firstIndex = 0;
        std::uint32_t indexCount = 0;
        std::uint32_t texture = 0;
        std::uint32_t kind = 0;
        std::uint32_t bumpmap = UINT32_MAX;
        float alpha = 1.0f;
        kotor::BatchUv uv;
        const kotor::TextureBatch* source = nullptr; // this frame's batch (the animated UV)
    };

    bool createPipelines(std::string& error);
    bool createCompositePipeline(std::string& error);
    void destroyImages();
    bool createImages(std::string& error);
    bool createDeviceBuffer(Buffer& out, VkDeviceSize size, std::string& error);
    bool ensureHostBuffer(Buffer& buffer, VkDeviceSize size, VkBufferUsageFlags usage);
    void destroyBuffer(Buffer& buffer);
    void buildTargets(const kotor::Scene& scene);
    void writeSet(VkDescriptorSet set, const RemasterSceneTargets& targets, VkImageView denoised);
    void dispatch(VkCommandBuffer commandBuffer, VkPipeline pipeline, VkDescriptorSet set, std::uint32_t groupsX,
                  std::uint32_t groupsY);
    void stamp(VkCommandBuffer commandBuffer, std::uint32_t marker);
    void readTimestamps();
    std::uint32_t parity() const;

    VulkanRemaster* owner_ = nullptr;
    VkDevice device_ = VK_NULL_HANDLE;
    RayTracingSettings settings_;
    bool pathTracing_ = false;
    bool reference_ = false;
    bool caustics_ = false;
    bool debug_ = false;               // KOTOR_PT_DEBUG
    bool ready_ = false;
    bool imagesReady_ = false;
    VkExtent2D extent_{};
    std::uint32_t slot_ = 0;
    bool reset_ = true;                // the next frame drops every history
    bool frameReset_ = true;           // this frame's
    std::uint32_t referenceFrames_ = 0;
    kotor::Vec3 lastEye_{};
    kotor::Vec3 lastForward_{};
    bool traced_ = false;              // trace() ran this frame: the composite draws

    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout compositeSetLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout layout_ = VK_NULL_HANDLE;
    VkPipelineLayout compositeLayout_ = VK_NULL_HANDLE;
    VkPipeline primary_ = VK_NULL_HANDLE;
    VkPipeline di_ = VK_NULL_HANDLE;
    VkPipeline indirect_ = VK_NULL_HANDLE;
    VkPipeline gi_ = VK_NULL_HANDLE;
    VkPipeline accumulate_ = VK_NULL_HANDLE;
    VkPipeline photons_ = VK_NULL_HANDLE;
    VkPipeline caustic_ = VK_NULL_HANDLE;
    VkPipeline output_ = VK_NULL_HANDLE;
    VkPipeline compositePipeline_ = VK_NULL_HANDLE;
    std::unique_ptr<RemasterDenoiser> denoiser_;

    std::array<Slot, VulkanRemaster::kMaxSlots> slots_{};

    // Screen images (GENERAL layout, VulkanRemaster::createImage).
    std::array<Image, 2> position_{};
    std::array<Image, 2> normal_{};
    Image albedo_;
    Image emission_;
    Image directLight_;
    Image indirectLight_;
    Image specular_;
    std::array<Image, 2> accumDiffuse_{};
    std::array<Image, 2> accumSpecular_{};
    std::array<Image, 2> causticImage_{};
    Image colour_;
    Image colourCopy_;
    Buffer diReservoirs_;   // [final | temporal] x W x H x 16 bytes
    Buffer giReservoirs_;   // [final | temporal] x W x H x 32 bytes
    Buffer causticAccum_;   // W x H x 3 uint (fixed point)

    // Scene lists.
    const kotor::Scene* scene_ = nullptr;
    float clock_ = 0.0f;
    std::uint64_t targetGeneration_ = 0;
    std::vector<TargetBatch> frameTargets_;              // this frame's static transmissive batches
    std::vector<TargetBatch> targetBatches_;             // the ones targets_ was built from
    std::vector<Target> targets_;
    float targetArea_ = 0.0f;
    kotor::Vec3 targetMin_{};
    kotor::Vec3 targetMax_{};
    std::uint32_t lightCount_ = 0;   // the sun + rm-rt's lights[]
    std::uint32_t emitterCount_ = 0; // rm-rt's emissive[] triangles in the light CDF
    std::uint32_t causticLightCount_ = 0;
    std::uint32_t photonCount_ = 0;
    std::size_t materialCapacity_ = 0;
    std::uint64_t materialsFrame_ = ~0ull; // the frame beginMaterials last ran in
    std::vector<float> weights_;           // the light CDF's weights (reused every frame)
    std::vector<std::pair<float, std::uint32_t>> causticCandidates_; // the caustic light choice (reused every frame)
    bool budgetLogged_ = false;
    kotor::Vec3 shadowFocus_{};
    float workloadScale_ = 1.0f;

    // Timestamps (--rt-stats).
    VkQueryPool queryPool_ = VK_NULL_HANDLE;
    std::array<double, 8> timeSums_{};
    std::uint32_t timeFrames_ = 0;
};

} // namespace ke
