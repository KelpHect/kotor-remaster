#pragma once

#include "render/RemasterSettings.h"

#include <volk.h>

#include <cstdint>
#include <string>
#include <vector>

namespace ke {

// AMD FSR upscaling through the FSR API (FidelityFX SDK 2.4.0, MIT; docs/versions.md). The loader
// amd_fidelityfx_loader_vk.dll and the upscaler amd_fidelityfx_upscaler_vk.dll sit next to the exe and are
// loaded at run time: without them, or on a device no FSR version supports, create() fails and the remaster
// frame falls back to its bilinear compose. FSR 4 ML is preferred; where it cannot run, the runtime's FSR 3.1
// is the fallback, never silent: label() names the active upscaler and why ("FSR 3.1.6 (fallback: GPU
// doesn't support FSR 4 ML)"), shown in the remaster options, a one-time notice, the status and the log.
class VulkanFsr {
public:
    ~VulkanFsr();

    // Loads the runtime once; false (and why) when it is missing.
    bool load(std::string& error);
    // A context for these sizes. Recreated on a resize, an upscaler change or an output change.
    // `highDynamicRange`: the output is HDR10/scRGB, so the scene colour goes past 1.0 (highlights above paper
    // white that the HDR output pass rolls off to the display peak); FSR must not treat it as 0..1.
    bool create(VkDevice device, VkPhysicalDevice physicalDevice, VkExtent2D maxRender, VkExtent2D maxOutput,
                bool highDynamicRange, std::string& error);
    // True when the context runs FSR 4 ML (false: the 3.1 fallback).
    bool machineLearning() const { return versionName_.rfind("4.", 0) == 0; }
    // "FSR 4 (ML)" or "FSR 3.1.6 (fallback: <reason>)"; empty without a context.
    std::string label() const;
    // Why FSR 4 ML is not running (the fallback reason, or why no FSR at all after a failed create()).
    const std::string& fallbackReason() const { return fallbackReason_; }
    // The capability gate refused one of the runtime's shaders (render/VulkanGuards.h takeFsrShaderRefusal):
    // refuseMachineLearning keeps FSR 4 off for the session (the 3.1 fallback, with `reason` as its notice);
    // refuseAll keeps every FSR version off (a 3.1 shader refused too).
    void refuseMachineLearning(std::string reason) { refusedMl_ = std::move(reason); }
    void refuseAll(std::string reason) { refusedAll_ = std::move(reason); }
    void destroy();
    bool ready() const { return context_ != nullptr; }
    // The provider the runtime picked ("4.1.2", "3.1.6", ...).
    const std::string& versionName() const { return versionName_; }
    // Every provider the runtime offers on this device (names; driver-provided ones end in " *").
    const std::vector<std::string>& versions() const { return versions_; }

    struct Inputs {
        VkImage colour = VK_NULL_HANDLE;
        VkImageCreateInfo colourInfo{};
        VkImage depth = VK_NULL_HANDLE;
        VkImageCreateInfo depthInfo{};
        VkImage motion = VK_NULL_HANDLE;
        VkImageCreateInfo motionInfo{};
        VkImage reactive = VK_NULL_HANDLE;
        VkImageCreateInfo reactiveInfo{};
        // 1x1 R32_SFLOAT holding the exposure (1.0: the scene colour is already what is displayed). Required
        // unless FFX_UPSCALE_ENABLE_AUTO_EXPOSURE (super-resolution-ml.md, input resources).
        VkImage exposure = VK_NULL_HANDLE;
        VkImageCreateInfo exposureInfo{};
        VkImage output = VK_NULL_HANDLE;
        VkImageCreateInfo outputInfo{};
        VkExtent2D render{};
        VkExtent2D upscale{};
        float jitterX = 0.0f;
        float jitterY = 0.0f;
        float frameMs = 16.7f;
        bool reset = false;
        float sharpness = 0.0f;
        float nearClip = 0.1f;
        float farClip = 10000.0f;
        float fovYRadians = 1.0f;
    };
    // Records the upscale. Every input is in SHADER_READ_ONLY_OPTIMAL and stays there; so is the output.
    bool dispatch(VkCommandBuffer commandBuffer, const Inputs& inputs);

private:
    void* module_ = nullptr;
    struct Functions;
    Functions* functions_ = nullptr;
    void* context_ = nullptr;
    std::string versionName_;
    std::string fallbackReason_;
    std::vector<std::string> versions_;
    bool reportedError_ = false;
    bool highDynamicRange_ = false;
    std::string refusedMl_;
    std::string refusedAll_;
    // A device the runtime refused to create any upscale context on, and why. The runtime leaks the objects a
    // failed context creation made (a descriptor pool, a buffer, its memory and an image each time, seen on
    // lavapipe), so it is not asked again on that device (every resize would otherwise leak four more).
    VkDevice refusedDevice_ = VK_NULL_HANDLE;
    std::string refusedError_;
    std::string refusedReason_;
};

} // namespace ke
