#pragma once

#include <volk.h>

#include <cstdint>
#include <filesystem>
#include <mutex>
#include <string>
#include <vector>

namespace ke {

// AMD FSR frame generation through the FSR API (FidelityFX SDK 2.4.0, MIT; docs/remaster/frame.md "Frame
// generation"). amd_fidelityfx_loader_vk.dll and amd_fidelityfx_framegeneration_vk.dll are loaded at run time.
//
// The frame generation swapchain replaces the application's swapchain: from wrapSwapchain() on, the backend
// gets its images, acquires and presents through this class. Each frame the backend records prepare() (depth
// and motion vectors at the render size) and calls configure() before the present; the swapchain then
// generates one frame between each pair of rendered frames on its own queues and paces the presents.
// The HUD-less frame (the composed scene before the UI) lets it keep the UI out of the interpolation.
//
// FSR 4 frame generation is preferred; where it cannot run, the runtime's 3.1 generation is the fallback,
// never silent (label(), like the upscaler's).
class VulkanFrameGen {
public:
    struct Queue {
        VkQueue queue = VK_NULL_HANDLE;
        std::uint32_t family = 0;
    };
    struct Queues {
        Queue game;          // the backend's graphics queue (where it presents)
        Queue asyncCompute;  // compute-capable, not the game queue
        Queue present;       // present-capable, not the game queue
        Queue imageAcquire;  // any family, not the game queue
    };

    ~VulkanFrameGen();
    bool load(std::string& error);

    // Replaces `swapchain` (made from `createInfo`) by the frame generation swapchain. On failure `swapchain`
    // may already be gone (the runtime takes it): the caller recreates a plain one.
    bool wrapSwapchain(VkPhysicalDevice physicalDevice, VkDevice device, const VkSwapchainCreateInfoKHR& createInfo,
                       VkSwapchainKHR& swapchain, const Queues& queues, std::string& error);
    bool wrapped() const { return swapchainContext_ != nullptr; }
    // The swapchain functions while wrapped().
    VkResult getImages(VkDevice device, VkSwapchainKHR swapchain, std::uint32_t* count, VkImage* images) const;
    VkResult acquire(VkDevice device, VkSwapchainKHR swapchain, std::uint64_t timeout, VkSemaphore semaphore,
                     VkFence fence, std::uint32_t* index) const;
    VkResult present(VkQueue queue, const VkPresentInfoKHR* info) const;
    void setHdrMetadata(VkDevice device, VkSwapchainKHR swapchain, const VkHdrMetadataEXT& metadata) const;
    // Blocks until every present handed to the swapchain has been done (its own threads and queues); before
    // the application reads or destroys anything the swapchain may still use.
    void waitForPresents();
    // The generation context, the swapchain context and then the swapchain itself.
    void destroySwapchain(VkDevice device, VkSwapchainKHR swapchain);

    struct Output {
        VkFormat format = VK_FORMAT_UNDEFINED; // the swapchain's (and the HUD-less image's)
        VkExtent2D display{};
        VkExtent2D maxRender{};
        int hdrMode = 0; // 0 SDR (sRGB), 1 HDR10 (PQ), 2 scRGB
        float minNits = 0.0f;
        float maxNits = 1000.0f;
    };
    bool createContext(VkDevice device, VkPhysicalDevice physicalDevice, const Output& output, std::string& error);
    void destroyContext();
    bool ready() const { return context_ != nullptr; }
    // "FSR 4 frame generation" or "FSR 3.1.x frame generation (fallback: <reason>)"; empty without a context.
    std::string label() const;
    const std::string& fallbackReason() const { return fallbackReason_; }
    bool machineLearning() const { return context_ != nullptr && versionName_.rfind("4.", 0) == 0; }
    // The capability gate refused one of the runtime's shaders (render/VulkanGuards.h takeFsrShaderRefusal):
    // refuseMachineLearning keeps FSR 4 off for the session (the 3.1 fallback, with `reason` as its notice);
    // refuseAll keeps every FSR version off (a 3.1 shader refused too).
    void refuseMachineLearning(std::string reason) { refusedMl_ = std::move(reason); }
    void refuseAll(std::string reason) { refusedAll_ = std::move(reason); }

    const std::string& versionName() const { return versionName_; }

    struct Prepare {
        VkImage depth = VK_NULL_HANDLE; // SHADER_READ_ONLY_OPTIMAL, like the motion vectors
        VkImageCreateInfo depthInfo{};
        VkImage motion = VK_NULL_HANDLE;
        VkImageCreateInfo motionInfo{};
        VkExtent2D render{};
        float jitterX = 0.0f;
        float jitterY = 0.0f;
        float frameMs = 16.7f;
        bool reset = false;
        float nearClip = 0.1f;
        float farClip = 10000.0f;
        float fovYRadians = 1.0f;
        float position[3]{};
        float up[3]{0.0f, 0.0f, 1.0f};
        float right[3]{1.0f, 0.0f, 0.0f};
        float forward[3]{0.0f, 1.0f, 0.0f};
    };
    // Records the generation inputs of frame `frameId` (ids rise by one per frame).
    bool prepare(VkCommandBuffer commandBuffer, std::uint64_t frameId, const Prepare& in);
    // Before the present of frame `frameId`: `hudless` is that frame without the UI (SHADER_READ_ONLY_OPTIMAL).
    bool configure(VkSwapchainKHR swapchain, std::uint64_t frameId, VkImage hudless,
                   const VkImageCreateInfo& hudlessInfo, bool enabled);

    // Recording: the next `frames` presented images (rendered and generated, in present order) are copied out
    // and written to `folder` with their present-side timestamps (fg_frames.csv) when finishRecording() runs.
    bool startRecording(VkPhysicalDevice physicalDevice, VkDevice device, const std::filesystem::path& folder,
                        int frames, std::string& error);
    bool recording() const { return !slots_.empty(); }
    // After the device is idle: writes the frames and the CSV, logs the frame-time summary, frees the buffers.
    void finishRecording(VkDevice device);

    // The swapchain's present callback while recording (its present thread): params is an
    // ffxCallbackDescFrameGenerationPresent. Copies the frame to the output image and to the next slot.
    std::uint32_t onPresent(void* params);

private:
    struct Slot {
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        bool used = false;
        bool generated = false;
        std::uint64_t frameId = 0;
        double ms = 0.0;
    };
    void* module_ = nullptr;
    struct Functions;
    Functions* functions_ = nullptr;
    void* swapchainContext_ = nullptr;
    void* context_ = nullptr;
    struct Replacement;
    Replacement* replacement_ = nullptr;
    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    Output output_{};
    VkSwapchainKHR lastSwapchain_ = VK_NULL_HANDLE;
    std::string versionName_;
    std::string fallbackReason_;
    std::string refusedMl_;
    std::string refusedAll_;
    bool reportedError_ = false;

    std::mutex recordMutex_;
    std::vector<Slot> slots_;
    std::size_t nextSlot_ = 0;
    std::filesystem::path recordFolder_;
    std::uint64_t recordStart_ = 0;
};

} // namespace ke
