// Remaster ray tracing: what every ray-query shader shares (docs/remaster/raytracing.md).
// Include after defining RT_SET (the descriptor set index of the ray tracing set).
#extension GL_EXT_ray_query : require
#extension GL_EXT_buffer_reference : require
#extension GL_EXT_buffer_reference_uvec2 : require
#extension GL_EXT_nonuniform_qualifier : require

#include "rt_frame.glsl"

// Instance masks (VulkanRemaster.cpp kMask*).
const uint kMaskStatic = 1u;
const uint kMaskDynamic = 2u;
// Lane perf: small dynamic instances (VulkanRemaster.cpp kMaskSmall): dynamic to the shadow and reflection rays, left
// out of the AO and GI rays (kMaskGiAo).
const uint kMaskSmall = 4u;
const uint kMaskGiAo = kMaskStatic | kMaskDynamic;
const uint kMaskAll = 0xFFu;

// GeomRecord.flags (VulkanRemaster.cpp kGeom*).
const uint kGeomAlphaTest = 1u;
const uint kGeomLightmap = 2u;
const uint kGeomDynamic = 4u;
const uint kGeomUnlit = 8u;
const uint kGeomEnvMask = 16u;     // TextureBatch::envMask: texture alpha selects the environment map
const uint kGeomBlendAlpha = 32u;  // drawn SRC_ALPHA / ONE_MINUS_SRC_ALPHA (glass)
const uint kGeomTransmissive = 64u; // water / translucent pane, only while path tracing or caustics run (rm-pt)

const uint kNoTexture = 0xFFFFFFFFu;

// One per BLAS geometry (= one TextureBatch): where its triangles are and KotOR's material data for
// them, nothing invented (VulkanRemaster.cpp GeomRecord).
struct GeomRecord {
    uvec2 vertices;  // device address of the mesh's SceneVertex array
    uvec2 indices;   // device address of the mesh's uint32 indices
    uint firstIndex; // the batch's first index
    uint texture;    // index into textures[]
    uint lightmap;   // index into textures[], or kNoTexture
    uint flags;      // kGeom*
    float alphaRef;  // alpha test: a texel at or below this is a hole
    uint envmap;     // TXI envmaptexture / the model's environment map: index into textures[], or kNoTexture
    uint bumpmap;    // TXI bumpmaptexture: index into textures[], or kNoTexture
    float bumpSpecular; // the bump map's specular strength (TextureBatch::bumpSpecular)
    vec4 diffuse;    // rgb GL material diffuse (TextureBatch::materialDiffuse), w = transparency hint
    uint indexEnd;   // firstIndex + the batch's index count: no triangle reads past it
    uint vertexCount; // vertices in the mesh's buffer: no index reaches past it
    uint pad0;
    uint pad1;
};

layout(set = RT_SET, binding = 0) uniform accelerationStructureEXT tlas;
layout(set = RT_SET, binding = 2, std430) readonly buffer GeomRecords { GeomRecord records[]; };
layout(set = RT_SET, binding = 5) uniform sampler2D textures[];

#include "rt_lights.glsl"

// kotor::SceneVertex: position 3, normal 3, uv 2, uv1 2, selfIllum 3, alpha 1 = 14 floats.
layout(buffer_reference, std430, buffer_reference_align = 4) readonly buffer VertexData { float v[]; };
layout(buffer_reference, std430, buffer_reference_align = 4) readonly buffer IndexData { uint i[]; };
const uint kVertexFloats = 14u;

// A ray query visits at most this many candidate (alpha-tested) triangles; past it the ray keeps what
// it has committed. Bounds the work of one ray whatever the scene holds.
const uint kMaxCandidates = 64u;

// Ray query arguments must be finite, with 0 <= tmin <= tmax (VK_KHR_ray_query, RayTmin/RayTmax and
// RayOrigin/RayDirection rules); anything else is undefined behaviour, which a software rasteriser
// shrugs off and a hardware traversal may never finish. rtSafeRay rewrites a ray that breaks them
// into a zero-length one (no hit, nothing traversed), and keeps tmin above 0 so a ray never starts
// on the triangle it leaves from. The finite test reads the bits: no fast-math fold can drop it.
const float kRayTMin = 1e-3;
// KOTOR_RT_PHASE=trivial (rt_frame.glsl kFeatureTrivialRays): the least work a ray query can do. Uniform
// (a frame block bit), so the loops keep uniform bounds.
bool rtTrivialRays() { return (rtFrame.frame.x & kFeatureTrivialRays) != 0u; }
// KOTOR_RT_PHASE=noquery: a query is initialised and never proceeds, so its committed result is none.
bool rtQueryOn() { return (rtFrame.frame.x & kFeatureNoQuery) == 0u; }
// Opaque: no candidate is ever handed to the shader, so each loop runs one rayQueryProceedEXT.
uint rtRayFlags(uint flags) { return rtTrivialRays() ? (gl_RayFlagsOpaqueEXT | gl_RayFlagsTerminateOnFirstHitEXT) : flags; }
const float kRayTMax = 1e5;
bool rtFinite(float x) { return (floatBitsToUint(x) & 0x7F800000u) != 0x7F800000u; }
bool rtFinite(vec3 v) { return rtFinite(v.x) && rtFinite(v.y) && rtFinite(v.z); }
void rtSafeRay(inout vec3 origin, inout vec3 dir, inout float tmax)
{
    if (!rtFinite(origin) || !rtFinite(dir) || !rtFinite(tmax) || dot(dir, dir) < 1e-12
        || max(abs(origin.x), max(abs(origin.y), abs(origin.z))) > kRayTMax) {
        origin = vec3(0.0);
        dir = vec3(0.0, 0.0, 1.0);
        tmax = kRayTMin;
        return;
    }
    tmax = clamp(tmax, kRayTMin, kRayTMax);
    if (rtTrivialRays()) {
        tmax = 2.0 * kRayTMin;
    }
}

bool rtRecordValid(uint record) { return record < min(rtRecordCount(), uint(records.length())); }
bool rtTextureValid(uint tex) { return tex < rtTextureCount(); }
// rtRecord(record), or record 0 for an index past this frame's records (callers check rtRecordValid
// where record 0 would be wrong); rtTex: a texture index past the set's descriptors reads texture 0.
GeomRecord rtRecord(uint record) { return records[rtRecordValid(record) ? record : 0u]; }
uint rtTex(uint tex) { return rtTextureValid(tex) ? tex : 0u; }

// textures[tex] at `lod`; white when the index is not a written descriptor (kNoTexture, or past the set).
vec4 rtTexel(uint tex, vec2 uv, float lod)
{
    if (!rtTextureValid(tex)) {
        return vec4(1.0);
    }
    return textureLod(textures[nonuniformEXT(rtTex(tex))], uv, lod);
}

// The record's vertex and index buffers are there (a device address of 0 is no buffer).
bool rtRecordHasGeometry(GeomRecord r)
{
    return any(notEqual(r.vertices, uvec2(0u))) && any(notEqual(r.indices, uvec2(0u))) && r.vertexCount > 0u
        && r.indexEnd > r.firstIndex;
}
bool rtGeomValid(GeomRecord r) { return rtRecordHasGeometry(r); }

// The triangle's three vertex indices: none read past the batch's indices, none past the mesh's vertices.
uvec3 triangleIndices(GeomRecord r, uint primitive)
{
    if (!rtRecordHasGeometry(r) || primitive >= (r.indexEnd - r.firstIndex) / 3u) {
        return uvec3(0u);
    }
    IndexData indices = IndexData(r.indices);
    uint base = r.firstIndex + primitive * 3u;
    return min(uvec3(indices.i[base], indices.i[base + 1u], indices.i[base + 2u]), uvec3(r.vertexCount - 1u));
}

vec2 vertexUv(VertexData data, uint index, uint offset)
{
    uint at = index * kVertexFloats + offset;
    return vec2(data.v[at], data.v[at + 1u]);
}

vec3 vertexVec3(VertexData data, uint index, uint offset)
{
    uint at = index * kVertexFloats + offset;
    return vec3(data.v[at], data.v[at + 1u], data.v[at + 2u]);
}

// A candidate triangle on a non-opaque geometry: kept unless its texel is a hole.
// A record past the list, or one without buffers or texture, is taken as solid: nothing is read.
bool candidateSolid(uint record, uint primitive, vec2 bary)
{
    if (!rtRecordValid(record)) {
        return true;
    }
    GeomRecord r = rtRecord(record);
    if ((r.flags & kGeomTransmissive) != 0u) {
        return false; // the hybrid passes see through water and panes (the path tracer decides itself)
    }
    if ((r.flags & kGeomAlphaTest) == 0u || !rtRecordHasGeometry(r) || !rtTextureValid(r.texture)) {
        return true;
    }
    uvec3 tri = triangleIndices(r, primitive);
    VertexData data = VertexData(r.vertices);
    vec3 w = vec3(1.0 - bary.x - bary.y, bary.x, bary.y);
    vec2 uv = vertexUv(data, tri.x, 6u) * w.x + vertexUv(data, tri.y, 6u) * w.y + vertexUv(data, tri.z, 6u) * w.z;
    float alpha = textureLod(textures[nonuniformEXT(rtTex(r.texture))], uv, 0.0).a;
    return alpha > max(r.alphaRef, 0.0);
}

// 1 when nothing solid lies on [origin, origin + dir * tmax), else 0.
float traceVisibility(vec3 origin, vec3 dir, float tmax, uint mask)
{
    rayQueryEXT rq;
    rtSafeRay(origin, dir, tmax);
    rayQueryInitializeEXT(rq, tlas, rtRayFlags(gl_RayFlagsTerminateOnFirstHitEXT), mask, origin, kRayTMin, dir, tmax);
    uint visits = 0u;
    while (visits < kMaxCandidates && rtQueryOn() && rayQueryProceedEXT(rq)) {
        ++visits;
        if (rayQueryGetIntersectionTypeEXT(rq, false) == gl_RayQueryCandidateIntersectionTriangleEXT) {
            uint record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, false))
                + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, false));
            if (candidateSolid(record, uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, false)),
                               rayQueryGetIntersectionBarycentricsEXT(rq, false))) {
                rayQueryConfirmIntersectionEXT(rq);
            }
        }
    }
    return rayQueryGetIntersectionTypeEXT(rq, true) == gl_RayQueryCommittedIntersectionNoneEXT ? 1.0 : 0.0;
}

struct Surface {
    bool hit;
    float t;
    vec3 position;
    vec3 normal;   // world space, facing the ray
    vec2 uv;
    vec2 uv1;
    vec3 selfIllum;
    uint record;
};

// The nearest solid surface along the ray.
Surface traceClosest(vec3 origin, vec3 dir, float tmax, uint mask)
{
    rayQueryEXT rq;
    rtSafeRay(origin, dir, tmax);
    rayQueryInitializeEXT(rq, tlas, rtRayFlags(gl_RayFlagsNoneEXT), mask, origin, kRayTMin, dir, tmax);
    uint visits = 0u;
    while (visits < kMaxCandidates && rtQueryOn() && rayQueryProceedEXT(rq)) {
        ++visits;
        if (rayQueryGetIntersectionTypeEXT(rq, false) == gl_RayQueryCandidateIntersectionTriangleEXT) {
            uint record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, false))
                + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, false));
            if (candidateSolid(record, uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, false)),
                               rayQueryGetIntersectionBarycentricsEXT(rq, false))) {
                rayQueryConfirmIntersectionEXT(rq);
            }
        }
    }
    Surface s;
    s.hit = rayQueryGetIntersectionTypeEXT(rq, true) != gl_RayQueryCommittedIntersectionNoneEXT;
    s.t = tmax;
    s.position = origin + dir * tmax;
    s.normal = -dir;
    s.uv = vec2(0.0);
    s.uv1 = vec2(0.0);
    s.selfIllum = vec3(0.0);
    s.record = 0u;
    if (!s.hit) {
        return s;
    }
    s.t = rayQueryGetIntersectionTEXT(rq, true);
    s.record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, true))
        + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, true));
    uint primitive = uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, true));
    vec2 bary = rayQueryGetIntersectionBarycentricsEXT(rq, true);
    mat4x3 toWorld = rayQueryGetIntersectionObjectToWorldEXT(rq, true);
    if (!rtRecordValid(s.record) || !rtRecordHasGeometry(rtRecord(s.record))) {
        // Nothing to shade it with: a miss for the caller, which then reads no record.
        s.hit = false;
        s.t = tmax;
        s.record = 0u;
        return s;
    }
    GeomRecord r = rtRecord(s.record);
    uvec3 tri = triangleIndices(r, primitive);
    VertexData data = VertexData(r.vertices);
    vec3 w = vec3(1.0 - bary.x - bary.y, bary.x, bary.y);
    vec3 p0 = vertexVec3(data, tri.x, 0u);
    vec3 p1 = vertexVec3(data, tri.y, 0u);
    vec3 p2 = vertexVec3(data, tri.z, 0u);
    vec3 n = vertexVec3(data, tri.x, 3u) * w.x + vertexVec3(data, tri.y, 3u) * w.y + vertexVec3(data, tri.z, 3u) * w.z;
    vec3 geometric = cross(p1 - p0, p2 - p0);
    s.uv = vertexUv(data, tri.x, 6u) * w.x + vertexUv(data, tri.y, 6u) * w.y + vertexUv(data, tri.z, 6u) * w.z;
    s.uv1 = vertexUv(data, tri.x, 8u) * w.x + vertexUv(data, tri.y, 8u) * w.y + vertexUv(data, tri.z, 8u) * w.z;
    s.selfIllum = vertexVec3(data, tri.x, 10u) * w.x + vertexVec3(data, tri.y, 10u) * w.y + vertexVec3(data, tri.z, 10u) * w.z;
    mat3 rotation = mat3(toWorld[0], toWorld[1], toWorld[2]);
    s.normal = rotation * n;
    if (dot(s.normal, s.normal) < 1e-8) {
        s.normal = rotation * geometric;
    }
    s.normal = normalize(s.normal);
    vec3 facing = rotation * geometric;
    if (dot(facing, dir) > 0.0) {
        s.normal = -s.normal; // KotOR geometry is single-sided: light the side the ray sees
    }
    s.position = origin + dir * s.t;
    return s;
}

// The mip a hit's texture is read at: the ray's footprint (cone of one pixel) over the texel size,
// taking one texture repeat per world unit (engine choice; KotOR's tiling is close to that).
float hitLod(uint tex, float dist)
{
    if (!rtTextureValid(tex)) {
        return 0.0;
    }
    ivec2 size = textureSize(textures[nonuniformEXT(rtTex(tex))], 0);
    float footprint = max(dist * rtFrame.eye.w, 1e-4) * float(max(size.x, size.y));
    return clamp(log2(max(footprint, 1.0)), 0.0, 12.0);
}

// What a ray hit is made of, from the batch's KotOR material data (the path tracer reuses this).
struct HitMaterial {
    vec3 albedo;    // texel x GL material diffuse
    float alpha;    // texel alpha
    vec3 emission;  // vertex self-illumination x texel (screens, lamps); 0 elsewhere
    bool unlit;     // the texel is the whole colour (particles, decals drawn unlit)
    bool lightmapped;
    vec3 lightmap;  // the baked light where lightmapped
    float reflectivity; // how much of the environment the surface shows (envmap present: 1 - alpha, or alpha
                        // with envMask), 0 without an environment map
    uint envmap;
};

HitMaterial hitMaterial(Surface s, float lod)
{
    GeomRecord r = rtRecord(s.record);
    vec4 texel = rtTexel(r.texture, s.uv, lod);
    HitMaterial m;
    m.albedo = texel.rgb * r.diffuse.rgb;
    m.alpha = texel.a;
    m.unlit = (r.flags & kGeomUnlit) != 0u;
    m.lightmapped = (r.flags & kGeomLightmap) != 0u && rtTextureValid(r.lightmap);
    m.lightmap = m.lightmapped ? rtTexel(r.lightmap, s.uv1, max(lod - 1.0, 0.0)).rgb : vec3(0.0);
    m.emission = texel.rgb * s.selfIllum;
    m.envmap = r.envmap;
    m.reflectivity = r.envmap == kNoTexture ? 0.0 : ((r.flags & kGeomEnvMask) != 0u ? texel.a : 1.0 - texel.a);
    return m;
}

// Outgoing light of a surface a ray met, Classic-style: the lightmap where the batch has one,
// else the area ambient plus the frame's lights with GL attenuation (unshadowed: one bounce).
vec3 shadeSurface(Surface s, float dist)
{
    GeomRecord r = rtRecord(s.record);
    float lod = hitLod(r.texture, dist);
    vec4 texel = rtTexel(r.texture, s.uv, lod);
    vec3 light;
    if ((r.flags & kGeomUnlit) != 0u) {
        light = vec3(1.0);
    } else if ((r.flags & kGeomLightmap) != 0u && rtTextureValid(r.lightmap)) {
        light = rtTexel(r.lightmap, s.uv1, max(lod - 1.0, 0.0)).rgb;
    } else {
        light = rtFrame.ambient.rgb;
        int count = rtFrameLightCount();
        for (int i = 0; i < count; ++i) {
            vec3 toLight = rtFrame.lightPos[i].xyz - s.position;
            float attenuation = 1.0 / (1.0 + rtFrame.lightPos[i].w * dot(toLight, toLight));
            light += rtFrame.lightColour[i].rgb * attenuation * max(dot(s.normal, normalize(toLight)), 0.0);
        }
    }
    return texel.rgb * min(light + s.selfIllum, vec3(1.0));
}

vec3 applyFog(vec3 colour, float dist)
{
    if (rtFrame.fogColour.w > 0.5) {
        float fog = clamp((dist - rtFrame.fogRange.x) / max(rtFrame.fogRange.y - rtFrame.fogRange.x, 1.0), 0.0, 1.0);
        return mix(colour, rtFrame.fogColour.rgb, fog);
    }
    return colour;
}

// Ray origin pushed off the surface along its normal, more for farther points (float precision).
vec3 offsetOrigin(vec3 position, vec3 normal)
{
    float scale = max(length(position - rtFrame.eye.xyz) * 0.0015, 0.01);
    return position + normal * scale;
}
