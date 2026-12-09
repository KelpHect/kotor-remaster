#pragma once

#include "kotor/AtmosSky.h"
#include "kotor/Formats.h"
#include "render/SceneView.h"

#include <volk.h>

#include <array>
#include <cstdint>
#include <functional>
#include <string>
#include <vector>

namespace ke {

struct SceneMotion;
class VulkanScene;

// Remaster atmosphere (lane atmos, Vulkan only, docs/remaster/atmosphere.md): what a scene light file asks of
// the frame (exposure, a colour grade, screen-space relight of its surface lights) and the volumetric haze
// (--remaster-volumetrics, or the file's "volumetrics"), on the HDR scene target before the tone map and the
// upscaler. Records nothing when neither is asked, so the remaster frame stays as it was.
//
// The haze: a sun shadow map (2048^2, orthographic around the eye, the area's rooms and objects with alpha
// cutouts), a half-resolution raymarch from the eye to the surface with per-pixel, per-frame jitter
// (atmos_march.comp: exponential height haze, Henyey-Greenstein phase, sun through the shadow map, ambient,
// the file's point and spot lights), a temporal pass (depth-aware 3x3 mean, reprojected and clamped history,
// atmos_temporal.comp), and a full-resolution composite with a depth-aware upsample (atmos_composite.frag).
// All of it is compute or plain raster: no ray queries.
class VulkanAtmosphere {
public:
    // The camera and targets of this frame.
    struct Frame {
        const kotor::Scene* scene = nullptr;
        SceneCamera camera;
        const SceneMotion* motion = nullptr;
        VkExtent2D extent{};
        VkImage colour = VK_NULL_HANDLE;   // COLOR_ATTACHMENT_OPTIMAL on entry and exit
        VkImageView colourView = VK_NULL_HANDLE;
        VkImageView depthView = VK_NULL_HANDLE; // depth aspect, readable in depthLayout for the whole call
        VkImageLayout depthLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
        bool relightAllowed = true;        // off while the path tracer lights the extra lights itself
        // Lane water: draws the water surface into the haze depth (inside its rendering scope, D32), so the open
        // sea is matter to the haze and not sky.
        std::function<void(VkCommandBuffer)> hazeDepthExtra;
    };

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat,
                    VkDescriptorSetLayout textureSetLayout, bool volumetrics, std::uint32_t frameSlots,
                    std::string& error);
    bool resize(VkExtent2D extent, std::string& error);
    void shutdown();
    bool ready() const { return compositePipeline_ != VK_NULL_HANDLE; }

    // Whether record() has anything to do for this scene.
    bool wanted(const kotor::Scene* scene) const;
    // Outside a rendering scope. Returns false when nothing was recorded.
    bool record(VkCommandBuffer cmd, std::uint32_t slot, const Frame& frame, const VulkanScene& sceneRenderer);
    // A camera cut, a new scene or a resize: no history next frame.
    void resetHistory() { historyValid_ = false; }
    // The procedural sky's sky-view table (GENERAL, last frame's), its sampler and its scale to the scene target, for
    // lane water's reflections; null while no sky ran.
    VkImageView skyTableView() const { return skyFor_ != nullptr && imagesInitialized_ ? skyLut_.view : VK_NULL_HANDLE; }
    VkSampler skyTableSampler() const { return linear_; }
    float skyTableScale() const { return sky_.skyAdaptation; }
    // The file's procedural sky replaces the area's sky rooms (docs/remaster/atmosphere.md "Sky"). The scene pass
    // then leaves the sky rooms out and clears the HDR target to 0, so its alpha is the cover of what was drawn over
    // the sky (glows, smoke, leaf fringes) and the composite lays the sky under it instead of over it.
    bool replacesSky(const kotor::Scene* scene) const;
    // Lane worlds: the procedural sky is on, so the rays leave the sky rooms out (even when the dome is drawn).
    bool skyForRays(const kotor::Scene* scene) const;
    // This scene's sky rooms (1 = sky), indexed by kotor::TextureBatch::room.
    const std::vector<std::uint8_t>& skyRoomsOf(const kotor::Scene& scene)
    {
        findSkyRooms(scene);
        return skyRooms_;
    }

private:
    struct Image {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
    };
    struct Settings; // this frame's values, from the scene light file and the flag

    bool createImage(Image& image, VkFormat format, VkExtent2D extent, VkImageUsageFlags usage,
                     VkImageAspectFlags aspect, std::string& error);
    void destroyImage(Image& image);
    // Lane clouds: a size^3 volume, storage and sampled.
    bool createVolume(Image& image, VkFormat format, std::uint32_t size, std::string& error);
    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;
    bool createPipelines(VkDescriptorSetLayout textureSetLayout, std::string& error);
    void writeSets();
    // Depth only, the area's matter with alpha cutouts: the sun shadow map, or the haze depth from the eye.
    // `cameraView`: the haze depth, which also leaves out the rooms the area's VIS table hides from the camera's room
    // (as the scene pass does; lane perf), and draws the lane nature grass blades the scene pass draws from `eye`.
    void renderDepth(VkCommandBuffer cmd, const VulkanScene& sceneRenderer, const float* viewProj,
                     const Image& target, VkExtent2D extent, VkPipeline pipeline, bool cameraView = false,
                     const kotor::Vec3* eye = nullptr);
    void readTimings(std::uint32_t slot);
    // The area's sky rooms: an LYT name ending in _sky (Taris), or a room far wider than any place one can walk
    // (danm13's m13aa_01f dome). Cached per scene; logged once.
    void findSkyRooms(const kotor::Scene& scene);
    bool skyRoom(std::int32_t room) const
    {
        return room >= 0 && static_cast<std::size_t>(room) < skyRooms_.size() && skyRooms_[static_cast<std::size_t>(room)] != 0u;
    }

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkFormat colourFormat_ = VK_FORMAT_UNDEFINED;
    bool volumetricsFlag_ = false;
    std::uint32_t slots_ = 0;
    VkExtent2D extent_{};
    VkExtent2D half_{};

    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout computeLayout_ = VK_NULL_HANDLE; // also the composite's (same set, no push constants)
    VkPipelineLayout shadowLayout_ = VK_NULL_HANDLE;
    VkPipeline marchPipeline_ = VK_NULL_HANDLE;
    VkPipeline temporalPipeline_ = VK_NULL_HANDLE;
    VkPipeline compositePipeline_ = VK_NULL_HANDLE;
    VkPipeline shadowPipeline_ = VK_NULL_HANDLE;
    VkPipeline hazeDepthPipeline_ = VK_NULL_HANDLE; // the shadow pipeline without the slope bias
    VkPipeline skyPipeline_ = VK_NULL_HANDLE;       // the sky-view table (atmos_skyview.comp)
    // Lane worlds (docs/remaster/atmosphere.md "Worlds").
    VkPipeline measurePipeline_ = VK_NULL_HANDLE;     // atmos_measure.comp: the colour-match and level sums
    VkPipeline resolvePipeline_ = VK_NULL_HANDLE;     // atmos_resolve.comp: the sums into smoothed means
    VkPipeline farPipeline_ = VK_NULL_HANDLE;         // atmos_far.comp: the procedural far terrain
    VkPipeline cloudsPipeline_ = VK_NULL_HANDLE;      // atmos_clouds.comp: the volumetric clouds
    VkPipeline cloudShadowPipeline_ = VK_NULL_HANDLE; // atmos_cloudshadow.comp: the cloud shadow map
    VkPipeline cloudNoisePipeline_ = VK_NULL_HANDLE;  // atmos_cloudnoise.comp: the cloud noise volumes (once)
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkSampler shadowSampler_ = VK_NULL_HANDLE;
    VkSampler linear_ = VK_NULL_HANDLE; // the sky-view table: wraps in azimuth
    VkSampler linearClamp_ = VK_NULL_HANDLE; // the clouds and the cloud shadow map
    VkSampler linearRepeat_ = VK_NULL_HANDLE; // lane clouds: the noise volumes (wrap on every axis)
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    // [slot * 2 + parity]: parity p writes history_[p] / distance_[p] and reads the other.
    std::vector<VkDescriptorSet> sets_;
    std::vector<VkBuffer> frameBuffers_;
    std::vector<VkDeviceMemory> frameMemory_;
    std::vector<void*> frameMapped_;
    std::vector<VkImageView> setDepthView_; // the depth view each set was written with
    std::vector<VkImageView> setDrawnView_; // the scene's own depth view (binding 18) each set was written with
    Image sunShadow_;
    // The haze's own depth from the eye at render resolution: like the scene's, but foliage cards and other blended
    // surfaces count only where their texture is solid, so the haze behind a canopy's gaps is the wall's.
    Image hazeDepth_;
    Image march_;
    std::array<Image, 2> history_{};
    std::array<Image, 2> distance_{};
    Image sceneCopy_;
    std::vector<std::uint8_t> skyRooms_;
    bool enclosed_ = false; // no sky room, no fog-free room: an interior (the haze takes no ambient in-scatter)
    const kotor::Scene* skyRoomsFor_ = nullptr;
    const void* skyRoomsFile_ = nullptr; // the scene file the sky rooms were taken from
    std::uint32_t skyRoomsRevision_ = 0;
    std::string skyRoomsModule_;
    kotor::AtmosSky sky_;               // this frame's sky (cached while the sun and moon stand still)
    const kotor::SkyParams* skyFor_ = nullptr;
    kotor::Vec3 skySun_{};
    kotor::Vec3 skyMoon_{};
    Image skyLut_; // the procedural sky's radiance per direction (kSkyLutWidth x kSkyLutHeight)
    // Lane worlds.
    Image far_;                       // the far terrain at render resolution: colour, coverage
    std::array<Image, 2> clouds_{};   // the clouds at half the render resolution, ping-pong with the parity
    Image cloudShadow_;               // kCloudShadowSize^2 around the eye
    // Lane clouds: the noise volumes (atmos_cloudnoise.comp, built once): 0 base kCloudBaseSize^3, 1 detail.
    std::array<Image, 2> cloudNoise_{};
    bool cloudNoiseReady_ = false;
    VkBuffer measureBuffer_ = VK_NULL_HANDLE; // atmos_worlds.glsl AtmosMeasure
    VkDeviceMemory measureMemory_ = VK_NULL_HANDLE;
    bool measureInitialized_ = false;
    bool cloudHistoryValid_ = false;
    kotor::Vec3 skyCentre_{};         // the sky rooms' centre (x, y; z their lowest point)
    bool skyCentreValid_ = false;
    bool loggedWorlds_ = false;
    bool imagesInitialized_ = false;
    bool historyValid_ = false;
    kotor::Vec3 previousEye_{};
    std::uint32_t parity_ = 0;
    std::uint64_t frameIndex_ = 0;
    const kotor::SceneLight* loggedFor_ = nullptr;
    std::string loggedModule_;
    bool loggedVolumetrics_ = false;
    int debugView_ = 0;

    VkQueryPool queries_ = VK_NULL_HANDLE;
    float timestampPeriod_ = 0.0f;
    std::vector<bool> queryWritten_;
    double shadowTotal_ = 0.0;
    double hazeTotal_ = 0.0;
    double compositeTotal_ = 0.0;
    std::uint64_t timed_ = 0;

    static constexpr std::uint32_t kShadowSize = 2048;
    static constexpr std::uint32_t kSkyLutWidth = 256;
    static constexpr std::uint32_t kSkyLutHeight = 128;
    static constexpr std::uint32_t kCloudShadowSize = 256;
    static constexpr std::uint32_t kCloudBaseSize = 128;
    static constexpr std::uint32_t kCloudDetailSize = 32;
    static constexpr VkFormat kCloudNoiseFormat = VK_FORMAT_R8G8B8A8_UNORM;
    static constexpr float kCloudShadowHalf = 6000.0f; // metres
    static constexpr VkFormat kShadowFormat = VK_FORMAT_D32_SFLOAT;
    static constexpr VkFormat kHazeFormat = VK_FORMAT_R16G16B16A16_SFLOAT;
    static constexpr VkFormat kDistanceFormat = VK_FORMAT_R32_SFLOAT;
};

} // namespace ke
