// The remaster radiance cache (docs/remaster/raytracing.md "Radiance cache"): a world-space hash grid
// of the light arriving at surfaces (irradiance / pi), cells growing with the distance to the eye and
// split by the dominant axis of the surface normal. The GI pass adds its rays into the cell of the
// pixel's surface (fixed point, atomics); rc_resolve.comp folds them into the running value each frame.
// Stands in for FSR Radiance Caching until AMD ships it for Vulkan (RadianceCache interface, C++).

#include "bounds.glsl"

const uint kCacheEntries = 1u << 18u;
const uint kCacheProbes = 8u;
const float kCacheFixed = 256.0;

layout(set = 2, binding = 0, std430) buffer CacheKeys { uint cacheKeys[]; };
layout(set = 2, binding = 1, std430) buffer CacheAccum { uvec4 cacheAccum[]; };
layout(set = 2, binding = 2, std430) buffer CacheValue { vec4 cacheValue[]; };

uint cacheHash(uint v)
{
    uint state = v * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

void cacheKey(vec3 position, vec3 normal, vec3 eye, out uint slot, out uint checksum)
{
    float d = length(position - eye);
    int level = clamp(int(floor(log2(max(d, 4.0) / 4.0))), 0, 9);
    float cell = 0.25 * exp2(float(level));
    ivec3 c = ivec3(floor(position / cell));
    vec3 a = abs(normal);
    uint axis = a.x > a.y && a.x > a.z ? 0u : (a.y > a.z ? 1u : 2u);
    float component = axis == 0u ? normal.x : (axis == 1u ? normal.y : normal.z);
    axis = axis * 2u + (component < 0.0 ? 1u : 0u);
    uint h = cacheHash(uint(c.x) + cacheHash(uint(c.y) + cacheHash(uint(c.z) + cacheHash(uint(level) * 6u + axis))));
    slot = h;
    checksum = cacheHash(h ^ 0x9E3779B9u) | 1u;
}

// The cached light at a surface, w = how many frames it holds (0: nothing yet).
vec4 cacheLookup(vec3 position, vec3 normal, vec3 eye)
{
    uint slot;
    uint checksum;
    cacheKey(position, normal, eye, slot, checksum);
    for (uint probe = 0u; probe < kCacheProbes; ++probe) {
        uint i = (slot + probe) & (kCacheEntries - 1u);
        uint key = AT(cacheKeys, i);
        if (key == checksum) {
            return AT(cacheValue, i);
        }
        if (key == 0u) {
            break;
        }
    }
    return vec4(0.0);
}

void cacheAdd(vec3 position, vec3 normal, vec3 eye, vec3 radiance)
{
    uint slot;
    uint checksum;
    cacheKey(position, normal, eye, slot, checksum);
    for (uint probe = 0u; probe < kCacheProbes; ++probe) {
        uint i = (slot + probe) & (kCacheEntries - 1u);
        uint previous = atomicCompSwap(AT(cacheKeys, i), 0u, checksum);
        if (previous == 0u || previous == checksum) {
            uvec3 fixedPoint = uvec3(clamp(radiance, vec3(0.0), vec3(64.0)) * kCacheFixed);
            atomicAdd(AT(cacheAccum, i).x, fixedPoint.x);
            atomicAdd(AT(cacheAccum, i).y, fixedPoint.y);
            atomicAdd(AT(cacheAccum, i).z, fixedPoint.z);
            atomicAdd(AT(cacheAccum, i).w, 1u);
            return;
        }
    }
}
