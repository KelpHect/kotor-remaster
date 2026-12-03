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
const uint kMaskAll = 0xFFu;

// GeomRecord.flags (VulkanRemaster.cpp kGeom*).
const uint kGeomAlphaTest = 1u;
const uint kGeomLightmap = 2u;
const uint kGeomDynamic = 4u;
const uint kGeomUnlit = 8u;
const uint kGeomTransmissive = 16u; // water / translucent pane, only while path tracing or caustics run (rm-pt)

struct GeomRecord {
    uvec2 vertices;  // device address of the mesh's SceneVertex array
    uvec2 indices;   // device address of the mesh's uint32 indices
    uint firstIndex; // the batch's first index
    uint texture;    // index into textures[]
    uint lightmap;   // index into textures[], or 0xFFFFFFFF
    uint flags;
    float alphaRef;  // alpha test: a texel at or below this is a hole
    float pad0;
    float pad1;
    float pad2;
};

layout(set = RT_SET, binding = 0) uniform accelerationStructureEXT tlas;
layout(set = RT_SET, binding = 2, std430) readonly buffer GeomRecords { GeomRecord records[]; };
layout(set = RT_SET, binding = 3) uniform sampler2D textures[];

// kotor::SceneVertex: position 3, normal 3, uv 2, uv1 2, selfIllum 3, alpha 1 = 14 floats.
layout(buffer_reference, std430, buffer_reference_align = 4) readonly buffer VertexData { float v[]; };
layout(buffer_reference, std430, buffer_reference_align = 4) readonly buffer IndexData { uint i[]; };
const uint kVertexFloats = 14u;

uvec3 triangleIndices(GeomRecord r, uint primitive)
{
    IndexData indices = IndexData(r.indices);
    uint base = r.firstIndex + primitive * 3u;
    return uvec3(indices.i[base], indices.i[base + 1u], indices.i[base + 2u]);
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
bool candidateSolid(uint record, uint primitive, vec2 bary)
{
    GeomRecord r = records[record];
    if ((r.flags & kGeomTransmissive) != 0u) {
        return false; // the hybrid passes see through water and panes (the path tracer decides itself)
    }
    if ((r.flags & kGeomAlphaTest) == 0u) {
        return true;
    }
    uvec3 tri = triangleIndices(r, primitive);
    VertexData data = VertexData(r.vertices);
    vec3 w = vec3(1.0 - bary.x - bary.y, bary.x, bary.y);
    vec2 uv = vertexUv(data, tri.x, 6u) * w.x + vertexUv(data, tri.y, 6u) * w.y + vertexUv(data, tri.z, 6u) * w.z;
    float alpha = textureLod(textures[nonuniformEXT(r.texture)], uv, 0.0).a;
    return alpha > max(r.alphaRef, 0.0);
}

// 1 when nothing solid lies on [origin, origin + dir * tmax), else 0.
float traceVisibility(vec3 origin, vec3 dir, float tmax, uint mask)
{
    rayQueryEXT rq;
    rayQueryInitializeEXT(rq, tlas, gl_RayFlagsTerminateOnFirstHitEXT, mask, origin, 0.0, dir, tmax);
    while (rayQueryProceedEXT(rq)) {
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
    rayQueryInitializeEXT(rq, tlas, gl_RayFlagsNoneEXT, mask, origin, 0.0, dir, tmax);
    while (rayQueryProceedEXT(rq)) {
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
    GeomRecord r = records[s.record];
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
    ivec2 size = textureSize(textures[nonuniformEXT(tex)], 0);
    float footprint = max(dist * rtFrame.eye.w, 1e-4) * float(max(size.x, size.y));
    return clamp(log2(max(footprint, 1.0)), 0.0, 12.0);
}

// Outgoing light of a surface a ray met, Classic-style: the lightmap where the batch has one,
// else the area ambient plus the frame's lights with GL attenuation (unshadowed: one bounce).
vec3 shadeSurface(Surface s, float dist)
{
    GeomRecord r = records[s.record];
    float lod = hitLod(r.texture, dist);
    vec4 texel = textureLod(textures[nonuniformEXT(r.texture)], s.uv, lod);
    vec3 light;
    if ((r.flags & kGeomUnlit) != 0u) {
        light = vec3(1.0);
    } else if ((r.flags & kGeomLightmap) != 0u && r.lightmap != 0xFFFFFFFFu) {
        light = textureLod(textures[nonuniformEXT(r.lightmap)], s.uv1, max(lod - 1.0, 0.0)).rgb;
    } else {
        light = rtFrame.ambient.rgb;
        int count = int(rtFrame.ambient.w);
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
