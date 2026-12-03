# Build and test image for the Linux port (headless null backend, plus compile checks of the Vulkan/GL
# desktop build). Everything the build needs lives here; nothing is installed on the host.
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl git ninja-build cmake pkg-config ccache python3 python3-numpy python3-pil \
        gcc-14 g++-14 clang-18 lld-18 \
        libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxi-dev libxfixes-dev libxss-dev \
        libxtst-dev libxkbcommon-dev libwayland-dev wayland-protocols libdecor-0-dev \
        libasound2-dev libpulse-dev libpipewire-0.3-dev libudev-dev libdbus-1-dev libdrm-dev \
        libgbm-dev libegl-dev libgl-dev libgles-dev libvulkan-dev \
        libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
    && rm -rf /var/lib/apt/lists/* \
    && update-alternatives --install /usr/bin/gcc gcc /usr/bin/gcc-14 100 \
    && update-alternatives --install /usr/bin/g++ g++ /usr/bin/g++-14 100
# Software rendering so the GL and Vulkan tests run without a GPU: Xvfb for the window system, Mesa llvmpipe for
# OpenGL and lavapipe for Vulkan.
RUN apt-get update && apt-get install -y --no-install-recommends xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri \
        libglx-mesa0 libegl-mesa0 vulkan-tools mesa-utils-bin \
    && rm -rf /var/lib/apt/lists/*
# uid 1000 ("ubuntu") already exists in the base image; builds run as it, never as root.
USER ubuntu
WORKDIR /work
