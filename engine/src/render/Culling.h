#pragma once

// View culling for the remaster's raster views (lane perf): the main view and its G-buffer and mirror layers, the
// haze depth, and the shadow views (relight cascades, the atmosphere's sun map).
//
// Only the four side planes of a view-projection are tested, never its near or far plane: a perspective view's
// side planes meet at the eye, so they alone already reject everything behind it, and a shadow view keeps every
// caster between it and the light (its depth range or depth clamp decides those, not the cull). A box is dropped
// only when it lies wholly outside one plane, with a margin for the sub-pixel jitter, so nothing that could put a
// fragment on screen (or into a shadow map) is ever culled.

#include "kotor/Formats.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>

namespace ke {

// An axis-aligned box in its mesh's model space.
struct CullBox {
    kotor::Vec3 low{std::numeric_limits<float>::max(), std::numeric_limits<float>::max(),
                    std::numeric_limits<float>::max()};
    kotor::Vec3 high{std::numeric_limits<float>::lowest(), std::numeric_limits<float>::lowest(),
                     std::numeric_limits<float>::lowest()};
    bool valid() const { return low.x <= high.x && low.y <= high.y && low.z <= high.z; }
    void add(const kotor::Vec3& p)
    {
        low = {std::min(low.x, p.x), std::min(low.y, p.y), std::min(low.z, p.z)};
        high = {std::max(high.x, p.x), std::max(high.y, p.y), std::max(high.z, p.z)};
    }
    void grow(float by)
    {
        low = {low.x - by, low.y - by, low.z - by};
        high = {high.x + by, high.y + by, high.z + by};
    }
};

class CullFrustum {
public:
    CullFrustum() = default;
    // `viewProjection`: column major, clip x and y in [-w, w] (Vulkan or GL depth alike: depth is not tested).
    explicit CullFrustum(const float* viewProjection)
    {
        if (viewProjection == nullptr) {
            return;
        }
        const auto row = [&](int r) {
            return std::array<float, 4>{viewProjection[r], viewProjection[4 + r], viewProjection[8 + r],
                                        viewProjection[12 + r]};
        };
        const std::array<float, 4> x = row(0);
        const std::array<float, 4> y = row(1);
        const std::array<float, 4> w = row(3);
        for (int i = 0; i < 4; ++i) {
            planes_[0][i] = w[i] + x[i];
            planes_[1][i] = w[i] - x[i];
            planes_[2][i] = w[i] + y[i];
            planes_[3][i] = w[i] - y[i];
        }
        for (auto& plane : planes_) {
            const float length = std::sqrt(plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]);
            if (!(length > 0.0f) || !std::isfinite(length)) {
                return; // a degenerate matrix culls nothing
            }
            for (float& value : plane) {
                value /= length;
            }
        }
        active_ = true;
    }
    bool active() const { return active_; }

    // A world-space box (centre, half extent): false only when it is wholly outside a side plane by more than
    // `margin` metres.
    bool visible(const kotor::Vec3& centre, const kotor::Vec3& extent, float margin = 0.0f) const
    {
        if (!active_) {
            return true;
        }
        for (const auto& p : planes_) {
            const float distance = p[0] * centre.x + p[1] * centre.y + p[2] * centre.z + p[3];
            const float radius = std::abs(p[0]) * extent.x + std::abs(p[1]) * extent.y + std::abs(p[2]) * extent.z;
            if (distance + radius < -margin) {
                return false;
            }
        }
        return true;
    }

    // A model-space box under a column-major model matrix (rotation + translation, any scale).
    bool visible(const CullBox& box, const float* model, float margin = 0.0f) const
    {
        if (!active_ || !box.valid()) {
            return true;
        }
        const kotor::Vec3 c{(box.low.x + box.high.x) * 0.5f, (box.low.y + box.high.y) * 0.5f,
                            (box.low.z + box.high.z) * 0.5f};
        const kotor::Vec3 e{(box.high.x - box.low.x) * 0.5f, (box.high.y - box.low.y) * 0.5f,
                            (box.high.z - box.low.z) * 0.5f};
        if (model == nullptr) {
            return visible(c, e, margin);
        }
        const float* m = model;
        const kotor::Vec3 wc{m[0] * c.x + m[4] * c.y + m[8] * c.z + m[12], m[1] * c.x + m[5] * c.y + m[9] * c.z + m[13],
                             m[2] * c.x + m[6] * c.y + m[10] * c.z + m[14]};
        const kotor::Vec3 we{std::abs(m[0]) * e.x + std::abs(m[4]) * e.y + std::abs(m[8]) * e.z,
                             std::abs(m[1]) * e.x + std::abs(m[5]) * e.y + std::abs(m[9]) * e.z,
                             std::abs(m[2]) * e.x + std::abs(m[6]) * e.y + std::abs(m[10]) * e.z};
        return visible(wc, we, margin);
    }

private:
    std::array<std::array<float, 4>, 4> planes_{};
    bool active_ = false;
};

} // namespace ke
