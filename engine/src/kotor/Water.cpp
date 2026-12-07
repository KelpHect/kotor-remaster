// Remaster water, the data half (see Water.h).

#include "kotor/Water.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <unordered_map>

namespace ke::kotor {

bool waterNameMatches(std::string_view name, std::string_view pattern)
{
    const bool prefix = !pattern.empty() && pattern.back() == '*';
    if (prefix) {
        pattern.remove_suffix(1);
    }
    if (name.size() < pattern.size() || (!prefix && name.size() != pattern.size())) {
        return false;
    }
    for (std::size_t i = 0; i < pattern.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(name[i])) != std::tolower(static_cast<unsigned char>(pattern[i]))) {
            return false;
        }
    }
    return true;
}

std::vector<float> standingShare(const Scene& scene)
{
    std::vector<float> flat(scene.textures.size(), 0.0f);
    std::vector<float> steep(scene.textures.size(), 0.0f);
    const auto add = [&](const TextureBatch& batch, const std::vector<SceneVertex>& vertices,
                         const std::vector<std::uint32_t>& indices) {
        if (batch.texture >= flat.size()) {
            return;
        }
        for (std::uint32_t i = 0; i + 2 < batch.indexCount; i += 3) {
            const std::size_t at = static_cast<std::size_t>(batch.firstIndex) + i;
            if (at + 2 >= indices.size()) {
                break;
            }
            const std::uint32_t i0 = indices[at];
            const std::uint32_t i1 = indices[at + 1];
            const std::uint32_t i2 = indices[at + 2];
            if (i0 >= vertices.size() || i1 >= vertices.size() || i2 >= vertices.size()) {
                continue;
            }
            const Vec3 n = cross(vertices[i1].position - vertices[i0].position,
                                 vertices[i2].position - vertices[i0].position);
            const float len = length(n);
            if (len < 1e-8f) {
                continue;
            }
            // Steeper than 45 degrees stands.
            (std::fabs(n.z) / len < 0.7071f ? steep : flat)[batch.texture] += 0.5f * len;
        }
    };
    for (const TextureBatch& batch : scene.batches) {
        add(batch, scene.vertices, scene.indices);
    }
    for (const EntityMesh& mesh : scene.entityMeshes) {
        for (const TextureBatch& batch : mesh.batches) {
            add(batch, mesh.vertices, mesh.indices);
        }
    }
    std::vector<float> share(scene.textures.size(), 0.0f);
    for (std::size_t i = 0; i < share.size(); ++i) {
        const float total = flat[i] + steep[i];
        share[i] = total > 0.0f ? steep[i] / total : 0.0f;
    }
    return share;
}

std::vector<std::uint8_t> translucentWashTextures(const Scene& scene)
{
    // 0 = not seen yet, 1 = a wash so far, 2 = something else.
    std::vector<std::uint8_t> state(scene.textures.size(), 0u);
    const auto visit = [&](const TextureBatch& batch) {
        if (batch.texture >= state.size()) {
            return;
        }
        const bool wash = batch.blend == BlendMode::Alpha && batch.showsBehind && batch.alphaRef < 0.5f && !batch.envMask
            && batch.depthTest;
        std::uint8_t& s = state[batch.texture];
        s = wash && s != 2u ? 1u : 2u;
    };
    for (const TextureBatch& batch : scene.batches) {
        visit(batch);
    }
    // Only room geometry: a layer on a placeable or creature is never a ground wash.
    for (const EntityMesh& mesh : scene.entityMeshes) {
        for (const TextureBatch& batch : mesh.batches) {
            if (batch.texture < state.size()) {
                state[batch.texture] = 2u;
            }
        }
    }
    const std::vector<float> standing = standingShare(scene);
    std::vector<std::uint8_t> wash(scene.textures.size(), 0u);
    bool any = false;
    for (std::size_t i = 0; i < wash.size(); ++i) {
        wash[i] = state[i] == 1u && standing[i] <= 0.2f ? 1u : 0u;
        any = any || wash[i] != 0u;
    }
    if (!any) {
        return wash;
    }
    // It must lie on the ground: most of its vertices within 60 cm above another flat room surface (a translucent
    // awning or shade cloth high over the street still casts its shadow). The other flat triangles go in a 2 m grid.
    const auto vertexAt = [&](std::uint32_t index, Vec3& out) {
        if (index >= scene.indices.size() || scene.indices[index] >= scene.vertices.size()) {
            return false;
        }
        out = scene.vertices[scene.indices[index]].position;
        return true;
    };
    constexpr float kCell = 2.0f;
    std::unordered_map<std::uint64_t, std::vector<std::uint32_t>> grid; // cell -> first index of a triangle
    const auto key = [](int x, int y) {
        return (static_cast<std::uint64_t>(static_cast<std::uint32_t>(x)) << 32) | static_cast<std::uint32_t>(y);
    };
    for (const TextureBatch& batch : scene.batches) {
        if (batch.texture < wash.size() && wash[batch.texture] != 0u) {
            continue;
        }
        for (std::uint32_t i = 0; i + 2 < batch.indexCount; i += 3) {
            Vec3 p0;
            Vec3 p1;
            Vec3 p2;
            const std::uint32_t at = batch.firstIndex + i;
            if (!vertexAt(at, p0) || !vertexAt(at + 1, p1) || !vertexAt(at + 2, p2)) {
                continue;
            }
            const Vec3 n = cross(p1 - p0, p2 - p0);
            const float len = length(n);
            if (len < 1e-8f || std::fabs(n.z) / len < 0.7071f) {
                continue;
            }
            const int x0 = static_cast<int>(std::floor(std::min({p0.x, p1.x, p2.x}) / kCell));
            const int x1 = static_cast<int>(std::floor(std::max({p0.x, p1.x, p2.x}) / kCell));
            const int y0 = static_cast<int>(std::floor(std::min({p0.y, p1.y, p2.y}) / kCell));
            const int y1 = static_cast<int>(std::floor(std::max({p0.y, p1.y, p2.y}) / kCell));
            if (static_cast<long long>(x1 - x0 + 1) * (y1 - y0 + 1) > 4096) {
                continue; // a sea or sky plane, not the ground under a wash
            }
            for (int x = x0; x <= x1; ++x) {
                for (int y = y0; y <= y1; ++y) {
                    grid[key(x, y)].push_back(at);
                }
            }
        }
    }
    std::vector<std::uint32_t> near(wash.size(), 0u);
    std::vector<std::uint32_t> seen(wash.size(), 0u);
    for (const TextureBatch& batch : scene.batches) {
        if (batch.texture >= wash.size() || wash[batch.texture] == 0u) {
            continue;
        }
        const std::uint32_t step = std::max<std::uint32_t>(1u, batch.indexCount / 512u);
        for (std::uint32_t i = 0; i < batch.indexCount; i += step) {
            Vec3 v;
            if (!vertexAt(batch.firstIndex + i, v)) {
                continue;
            }
            ++seen[batch.texture];
            const auto cell = grid.find(key(static_cast<int>(std::floor(v.x / kCell)), static_cast<int>(std::floor(v.y / kCell))));
            if (cell == grid.end()) {
                continue;
            }
            float best = 1e9f;
            for (const std::uint32_t at : cell->second) {
                Vec3 a0;
                Vec3 a1;
                Vec3 a2;
                vertexAt(at, a0);
                vertexAt(at + 1, a1);
                vertexAt(at + 2, a2);
                const float d = (a1.y - a2.y) * (a0.x - a2.x) + (a2.x - a1.x) * (a0.y - a2.y);
                if (std::fabs(d) < 1e-9f) {
                    continue;
                }
                const float l0 = ((a1.y - a2.y) * (v.x - a2.x) + (a2.x - a1.x) * (v.y - a2.y)) / d;
                const float l1 = ((a2.y - a0.y) * (v.x - a2.x) + (a0.x - a2.x) * (v.y - a2.y)) / d;
                const float l2 = 1.0f - l0 - l1;
                if (l0 < -1e-3f || l1 < -1e-3f || l2 < -1e-3f) {
                    continue;
                }
                const float above = v.z - (l0 * a0.z + l1 * a1.z + l2 * a2.z);
                if (std::fabs(above) < std::fabs(best)) {
                    best = above;
                }
            }
            if (best > -0.05f && best < 0.6f) {
                ++near[batch.texture];
            }
        }
    }
    for (std::size_t i = 0; i < wash.size(); ++i) {
        wash[i] = wash[i] != 0u && seen[i] > 0u && near[i] * 2u >= seen[i] ? 1u : 0u;
    }
    return wash;
}

std::vector<std::uint8_t> hiddenWaterTextures(const Scene& scene, const WaterSettings& water,
                                              const std::vector<SurfaceMaterial>& materials)
{
    std::vector<std::uint8_t> hidden(scene.textures.size(), 0u);
    if (!water.enabled) {
        return hidden;
    }
    // The surface replaces lying water only: a Water-class texture whose triangles mostly stand (falls, fountain
    // sheets, manm26ac's lma_waterfall spines) stays drawn, as retail's.
    const std::vector<float> standing = standingShare(scene);
    for (std::size_t i = 0; i < scene.textures.size(); ++i) {
        const bool waterClass = water.hideWaterClass && i < materials.size()
            && materials[i].surface == SurfaceClass::Water && standing[i] <= 0.5f;
        const bool named = std::any_of(water.hide.begin(), water.hide.end(), [&](const std::string& pattern) {
            return waterNameMatches(scene.textures[i].name, pattern);
        });
        const bool kept = std::any_of(water.keep.begin(), water.keep.end(), [&](const std::string& pattern) {
            return waterNameMatches(scene.textures[i].name, pattern);
        });
        hidden[i] = (waterClass || named) && !kept ? 1u : 0u;
    }
    return hidden;
}

namespace {

struct Flat {
    Vec3 a, b, c;
    float z = 0.0f;
    float area = 0.0f;
};

float edge(float ax, float ay, float bx, float by, float px, float py)
{
    return (bx - ax) * (py - ay) - (by - ay) * (px - ax);
}

} // namespace

WaterLayout buildWaterLayout(const Scene& scene, const WaterSettings& water,
                             const std::vector<SurfaceMaterial>& materials)
{
    WaterLayout layout;
    layout.hiddenTextures = hiddenWaterTextures(scene, water, materials);
    for (std::size_t i = 0; i < layout.hiddenTextures.size(); ++i) {
        if (layout.hiddenTextures[i] == 0u) {
            continue;
        }
        layout.hiddenNames.push_back(scene.textures[i].name);
        if (layout.materialTexture == UINT32_MAX && i < materials.size() && materials[i].surface == SurfaceClass::Water) {
            layout.materialTexture = static_cast<std::uint32_t>(i);
        }
    }
    if (!water.enabled) {
        return layout;
    }
    for (const WaterSettings::Body& body : water.bodies) {
        if (layout.bodies.size() >= kMaxWaterBodies) {
            break;
        }
        WaterBody b;
        b.height = body.height;
        b.minX = body.minX;
        b.minY = body.minY;
        b.maxX = body.maxX;
        b.maxY = body.maxY;
        b.infinite = body.infinite;
        b.waves = body.waves >= 0.0f ? body.waves : 1.0f;
        layout.bodies.push_back(b);
    }
    if (!water.autoBodies) {
        return layout;
    }

    // The hidden Water-class room triangles that lie flat (not waterfalls), grouped by height.
    std::vector<Flat> flats;
    for (const TextureBatch& batch : scene.batches) {
        if (batch.texture >= layout.hiddenTextures.size() || layout.hiddenTextures[batch.texture] == 0u
            || batch.texture >= materials.size() || materials[batch.texture].surface != SurfaceClass::Water) {
            continue;
        }
        for (std::uint32_t i = 0; i + 2 < batch.indexCount; i += 3) {
            const std::size_t at = static_cast<std::size_t>(batch.firstIndex) + i;
            if (at + 2 >= scene.indices.size()) {
                break;
            }
            const std::uint32_t i0 = scene.indices[at];
            const std::uint32_t i1 = scene.indices[at + 1];
            const std::uint32_t i2 = scene.indices[at + 2];
            if (i0 >= scene.vertices.size() || i1 >= scene.vertices.size() || i2 >= scene.vertices.size()) {
                continue;
            }
            Flat f{scene.vertices[i0].position, scene.vertices[i1].position, scene.vertices[i2].position};
            const Vec3 n = cross(f.b - f.a, f.c - f.a);
            const float len = length(n);
            if (len < 1e-6f || std::fabs(n.z) / len < 0.95f) {
                continue;
            }
            f.area = 0.5f * len;
            f.z = (f.a.z + f.b.z + f.c.z) / 3.0f;
            flats.push_back(f);
        }
    }
    struct Group {
        float zSum = 0.0f;
        float area = 0.0f;
        float minX = 1e30f, minY = 1e30f, maxX = -1e30f, maxY = -1e30f;
        std::vector<std::size_t> members;
        float z() const { return area > 0.0f ? zSum / area : 0.0f; }
    };
    std::vector<Group> groups;
    for (std::size_t i = 0; i < flats.size(); ++i) {
        const Flat& f = flats[i];
        Group* into = nullptr;
        for (Group& g : groups) {
            if (std::fabs(g.z() - f.z) < 0.75f) {
                into = &g;
                break;
            }
        }
        if (into == nullptr) {
            groups.emplace_back();
            into = &groups.back();
        }
        into->zSum += f.z * f.area;
        into->area += f.area;
        for (const Vec3& p : {f.a, f.b, f.c}) {
            into->minX = std::min(into->minX, p.x);
            into->minY = std::min(into->minY, p.y);
            into->maxX = std::max(into->maxX, p.x);
            into->maxY = std::max(into->maxY, p.y);
        }
        into->members.push_back(i);
    }
    std::sort(groups.begin(), groups.end(), [](const Group& a, const Group& b) { return a.area > b.area; });
    const float margin = std::max(water.margin, 0.0f);
    constexpr std::size_t kCells = kWaterMaskSize;
    for (const Group& g : groups) {
        if (layout.bodies.size() >= kMaxWaterBodies || g.area < 1.0f) {
            break;
        }
        WaterBody b;
        b.height = g.z();
        b.minX = g.minX - margin;
        b.minY = g.minY - margin;
        b.maxX = g.maxX + margin;
        b.maxY = g.maxY + margin;
        b.area = g.area;
        b.waves = water.calmArea > 0.0f ? std::clamp(g.area / water.calmArea, 0.05f, 1.0f) : 1.0f;
        // Top-down mask: the triangles rasterised at the cell centres, then grown by the margin.
        const float cellX = (b.maxX - b.minX) / static_cast<float>(kCells);
        const float cellY = (b.maxY - b.minY) / static_cast<float>(kCells);
        std::vector<std::uint8_t> mask(kCells * kCells, 0u);
        for (const std::size_t index : g.members) {
            const Flat& f = flats[index];
            const float lx = std::min({f.a.x, f.b.x, f.c.x});
            const float hx = std::max({f.a.x, f.b.x, f.c.x});
            const float ly = std::min({f.a.y, f.b.y, f.c.y});
            const float hy = std::max({f.a.y, f.b.y, f.c.y});
            const int x0 = std::clamp(static_cast<int>(std::floor((lx - b.minX) / cellX)), 0, static_cast<int>(kCells) - 1);
            const int x1 = std::clamp(static_cast<int>(std::ceil((hx - b.minX) / cellX)), 0, static_cast<int>(kCells) - 1);
            const int y0 = std::clamp(static_cast<int>(std::floor((ly - b.minY) / cellY)), 0, static_cast<int>(kCells) - 1);
            const int y1 = std::clamp(static_cast<int>(std::ceil((hy - b.minY) / cellY)), 0, static_cast<int>(kCells) - 1);
            const float w = edge(f.a.x, f.a.y, f.b.x, f.b.y, f.c.x, f.c.y);
            for (int y = y0; y <= y1; ++y) {
                for (int x = x0; x <= x1; ++x) {
                    const float px = b.minX + (static_cast<float>(x) + 0.5f) * cellX;
                    const float py = b.minY + (static_cast<float>(y) + 0.5f) * cellY;
                    const float e0 = edge(f.a.x, f.a.y, f.b.x, f.b.y, px, py);
                    const float e1 = edge(f.b.x, f.b.y, f.c.x, f.c.y, px, py);
                    const float e2 = edge(f.c.x, f.c.y, f.a.x, f.a.y, px, py);
                    const bool inside = w > 0.0f ? (e0 >= 0.0f && e1 >= 0.0f && e2 >= 0.0f)
                                                 : (e0 <= 0.0f && e1 <= 0.0f && e2 <= 0.0f);
                    if (inside) {
                        mask[static_cast<std::size_t>(y) * kCells + static_cast<std::size_t>(x)] = 255u;
                    }
                }
            }
            // A triangle smaller than a cell still marks the cell under its centre.
            const float cx = (f.a.x + f.b.x + f.c.x) / 3.0f;
            const float cy = (f.a.y + f.b.y + f.c.y) / 3.0f;
            const int mx = std::clamp(static_cast<int>((cx - b.minX) / cellX), 0, static_cast<int>(kCells) - 1);
            const int my = std::clamp(static_cast<int>((cy - b.minY) / cellY), 0, static_cast<int>(kCells) - 1);
            mask[static_cast<std::size_t>(my) * kCells + static_cast<std::size_t>(mx)] = 255u;
        }
        // Grow by the margin (a square kernel, separable).
        const int grow = static_cast<int>(std::ceil(margin / std::max(std::min(cellX, cellY), 1e-3f)));
        if (grow > 0) {
            std::vector<std::uint8_t> pass(mask.size(), 0u);
            for (std::size_t y = 0; y < kCells; ++y) {
                for (std::size_t x = 0; x < kCells; ++x) {
                    std::uint8_t v = 0u;
                    const int lo = std::max(static_cast<int>(x) - grow, 0);
                    const int hi = std::min(static_cast<int>(x) + grow, static_cast<int>(kCells) - 1);
                    for (int i = lo; i <= hi && v == 0u; ++i) {
                        v = mask[y * kCells + static_cast<std::size_t>(i)];
                    }
                    pass[y * kCells + x] = v;
                }
            }
            for (std::size_t y = 0; y < kCells; ++y) {
                for (std::size_t x = 0; x < kCells; ++x) {
                    std::uint8_t v = 0u;
                    const int lo = std::max(static_cast<int>(y) - grow, 0);
                    const int hi = std::min(static_cast<int>(y) + grow, static_cast<int>(kCells) - 1);
                    for (int i = lo; i <= hi && v == 0u; ++i) {
                        v = pass[static_cast<std::size_t>(i) * kCells + x];
                    }
                    mask[y * kCells + x] = v;
                }
            }
        }
        b.mask = static_cast<int>(layout.masks.size() / (kCells * kCells));
        layout.masks.insert(layout.masks.end(), mask.begin(), mask.end());
        layout.bodies.push_back(b);
    }
    return layout;
}

} // namespace ke::kotor
