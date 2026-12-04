// Path tracing screen passes: the set 1 images and buffers (VulkanPathTracer.cpp createLayouts) and the
// ReSTIR reservoirs. Include after pt_common.glsl.

layout(set = 1, binding = 5, std430) buffer DiReservoirs { uvec4 diRes[]; };   // [final | temporal] x W x H
layout(set = 1, binding = 6, std430) buffer GiReservoirs { uvec4 giRes[]; };   // [final | temporal] x W x H x 2
layout(set = 1, binding = 7) uniform sampler2D sceneDepth;
layout(set = 1, binding = 8) uniform sampler2D sceneMotion;
layout(set = 1, binding = 9, rgba32f) uniform image2D gPosition;     // xyz world, w: view distance (0: not traced)
layout(set = 1, binding = 10, rgba32f) uniform image2D gNormal;      // xyz, w: the geometry record (bits)
layout(set = 1, binding = 11) uniform sampler2D prevPosition;
layout(set = 1, binding = 12) uniform sampler2D prevNormal;
layout(set = 1, binding = 13, rgba16f) uniform image2D gAlbedo;      // rgb diffuse albedo, a: mirror weight
layout(set = 1, binding = 14, rgba16f) uniform image2D gEmission;
layout(set = 1, binding = 15, rgba16f) uniform image2D outDirect;
layout(set = 1, binding = 16, rgba16f) uniform image2D outIndirect;
layout(set = 1, binding = 17, rgba16f) uniform image2D outSpecular;
layout(set = 1, binding = 18, rgba16f) uniform image2D outAccumDiffuse;
layout(set = 1, binding = 19) uniform sampler2D prevAccumDiffuse;
layout(set = 1, binding = 20, rgba16f) uniform image2D outAccumSpecular;
layout(set = 1, binding = 21) uniform sampler2D prevAccumSpecular;
layout(set = 1, binding = 22) uniform sampler2D denoisedDiffuse;
layout(set = 1, binding = 23, rgba16f) uniform image2D outColour;
layout(set = 1, binding = 24, std430) buffer CausticAccum { uint causticAccum[]; };
layout(set = 1, binding = 25, rgba16f) uniform image2D outCaustic;
layout(set = 1, binding = 26) uniform sampler2D prevCaustic;
layout(set = 1, binding = 27) uniform sampler2D colourCopy;

// The frame block's size, never past the path tracer's own images: the reservoir and caustic buffers
// are sized from those (VulkanPathTracer::createImages), so no pixel index reaches past them.
ivec2 screenSize() { return min(ivec2(rtFrame.frame.zw), imageSize(gPosition)); }
uint pixelIndex(ivec2 p) { return uint(p.y) * uint(screenSize().x) + uint(p.x); }
uint pixelCount()
{
    ivec2 s = screenSize();
    return uint(s.x) * uint(s.y);
}

bool loadPrimary(ivec2 pixel, out vec3 position, out vec3 normal, out uint record)
{
    vec4 p = imageLoad(gPosition, pixel);
    vec4 n = imageLoad(gNormal, pixel);
    position = p.xyz;
    normal = n.xyz;
    record = floatBitsToUint(n.w);
    return p.w > 0.0;
}

// The last frame's pixel for this one (motion vectors), or -1 when that surface was not there.
ivec2 reprojected(ivec2 pixel, vec3 position, vec3 normal)
{
    ivec2 size = screenSize();
    vec2 uv = (vec2(pixel) + 0.5) / vec2(size);
    vec2 motion = texelFetch(sceneMotion, pixel, 0).xy;
    vec2 previous = previousUv(uv, motion);
    ivec2 q = ivec2(floor(previous * vec2(size)));
    if (any(lessThan(q, ivec2(0))) || any(greaterThanEqual(q, size)) || ptHas(kFlagReset)) {
        return ivec2(-1);
    }
    vec4 oldPosition = texelFetch(prevPosition, q, 0);
    vec4 oldNormal = texelFetch(prevNormal, q, 0);
    if (oldPosition.w <= 0.0) {
        return ivec2(-1);
    }
    float distance = length(position - rtFrame.eye.xyz);
    // A moving object's surface moved with it: compare in the plane the surface lies in.
    float plane = abs(dot(oldPosition.xyz - position, normal));
    if (plane > 0.02 + 0.01 * distance || dot(oldNormal.xyz, normal) < 0.9) {
        return ivec2(-1);
    }
    return q;
}

// ---- ReSTIR DI reservoirs (16 bytes: light, sample uv, W, M) ----------------------------------------

struct DiReservoir {
    uint light;
    vec2 u;
    float wSum;
    float M;
    float W;
    float target;  // p-hat of the chosen sample at this pixel
};

DiReservoir diEmpty()
{
    DiReservoir r;
    r.light = kNone;
    r.u = vec2(0.0);
    r.wSum = 0.0;
    r.M = 0.0;
    r.W = 0.0;
    r.target = 0.0;
    return r;
}

bool diUpdate(inout DiReservoir r, uint light, vec2 u, float target, float weight, float count)
{
    r.wSum += weight;
    r.M += count;
    if (weight > 0.0 && rnd() * r.wSum < weight) {
        r.light = light;
        r.u = u;
        r.target = target;
        return true;
    }
    return false;
}

void diFinish(inout DiReservoir r)
{
    r.W = r.target > 0.0 && r.M > 0.0 ? r.wSum / (r.M * r.target) : 0.0;
}

uvec4 diPack(DiReservoir r) { return uvec4(r.light, packUnorm2x16(r.u), floatBitsToUint(r.W), floatBitsToUint(r.M)); }

DiReservoir diUnpack(uvec4 v)
{
    DiReservoir r = diEmpty();
    r.light = v.x;
    r.u = unpackUnorm2x16(v.y);
    r.W = uintBitsToFloat(v.z);
    r.M = uintBitsToFloat(v.w);
    return r;
}

// ---- ReSTIR GI reservoirs (32 bytes: sample point, its normal, its radiance, W, M) ------------------

struct GiReservoir {
    vec3 position;  // x_s
    vec3 normal;    // n_s
    vec3 radiance;  // L_o(x_s -> the pixel that found it)
    float wSum;
    float M;
    float W;
    float target;
};

GiReservoir giEmpty()
{
    GiReservoir r;
    r.position = vec3(0.0);
    r.normal = vec3(0.0, 0.0, 1.0);
    r.radiance = vec3(0.0);
    r.wSum = 0.0;
    r.M = 0.0;
    r.W = 0.0;
    r.target = 0.0;
    return r;
}

void giStore(uint index, GiReservoir r)
{
    AT(giRes, index * 2u) = uvec4(floatBitsToUint(r.position), packNormal(r.normal));
    AT(giRes, index * 2u + 1u) = uvec4(packHalf2x16(r.radiance.rg), packHalf2x16(vec2(r.radiance.b, r.M)),
                                       floatBitsToUint(r.W), 0u);
}

GiReservoir giLoad(uint index)
{
    uvec4 a = AT(giRes, index * 2u);
    uvec4 b = AT(giRes, index * 2u + 1u);
    GiReservoir r = giEmpty();
    r.position = uintBitsToFloat(a.xyz);
    r.normal = unpackNormal(a.w);
    vec2 rg = unpackHalf2x16(b.x);
    vec2 bm = unpackHalf2x16(b.y);
    r.radiance = vec3(rg, bm.x);
    r.M = bm.y;
    r.W = uintBitsToFloat(b.z);
    return r;
}

bool giUpdate(inout GiReservoir r, GiReservoir s, float target, float weight, float count)
{
    r.wSum += weight;
    r.M += count;
    if (weight > 0.0 && rnd() * r.wSum < weight) {
        r.position = s.position;
        r.normal = s.normal;
        r.radiance = s.radiance;
        r.target = target;
        return true;
    }
    return false;
}

void giFinish(inout GiReservoir r)
{
    r.W = r.target > 0.0 && r.M > 0.0 ? r.wSum / (r.M * r.target) : 0.0;
}

// The GI target at a pixel: the sample's light as the diffuse lobe there sees it.
float giTarget(GiReservoir s, vec3 position, vec3 normal)
{
    vec3 to = s.position - position;
    float d = length(to);
    if (d < 1e-4) {
        return 0.0;
    }
    return lum(s.radiance) * max(dot(normal, to / d), 0.0) / kPi;
}
