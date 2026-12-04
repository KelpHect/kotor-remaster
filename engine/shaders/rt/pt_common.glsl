// Remaster path tracing and caustics (lane rm-pt, docs/remaster/pathtracing.md): what every pass shares.
// Set 0 is rm-rt's ray tracing set (TLAS, frame block, geometry records, bindless textures), set 1 the
// path tracer's (VulkanPathTracer.cpp createLayouts: the binding numbers below).

#define RT_SET 0
#include "rt_common.glsl"
#define SURFACE_TABLE_REFERENCE
#include "surface_material.glsl"

// The remaster emission record of a geometry record's texture (GeomRecord pad0, pad1: the surface table's
// address, docs/remaster/materials.md), or a record with no emission.
SurfaceMaterial ptSurface(GeomRecord r)
{
    SurfaceMaterial none = SurfaceMaterial(0u, 0u, 1.0, 0.0, 0.04, 0.0, 0u, 0u);
    if (r.pad0 == 0u && r.pad1 == 0u) {
        return none;
    }
    SurfaceTable table = SurfaceTable(uvec2(r.pad0, r.pad1));
    return r.texture < table.surfaceHeader.x ? table.surfaceRecords[r.texture] : none;
}

// rm-rt's writeLights puts every triangle of a remaster emitter into emissive[] (next-event estimation).
bool ptSurfaceEmits(GeomRecord r)
{
    return unpackHalf2x16(ptSurface(r).pad).x > 0.0;
}

// PtMaterial.kind (VulkanPathTracer.cpp kMat*).
const uint kMatEnvMap = 1u;       // environment-mapped: a mirror lobe of weight 1 - texel alpha
const uint kMatEnvAdd = 2u;       // the mirror lobe adds to the texel (lightmap / bump route) instead of mixing
const uint kMatTransmissive = 4u; // water or a translucent pane
const uint kMatWater = 8u;
const uint kMatUnlit = 32u;       // shows its texel (sky domes, unlit parts): emits it, reflects nothing

// PtParams.flags.x
const uint kFlagPathTracing = 1u;
const uint kFlagReference = 2u;
const uint kFlagCaustics = 4u;
const uint kFlagRestir = 8u;
const uint kFlagReset = 16u;
const uint kFlagSun = 32u;
const uint kFlagDebug = 64u;     // KOTOR_PT_DEBUG: pt_output shows what each pixel took (pathtracing.md)

const float kPi = 3.14159265358979;
const uint kNone = 0xFFFFFFFFu;

struct PtMaterial {
    uint kind;
    uint envmap;   // texture index or kNone
    uint bumpmap;  // texture index or kNone
    float alpha;   // water: the Classic envOnlyAlpha (its reflectance); 1 otherwise
    vec4 uv;       // the batch's animated UV transform at this frame (scale u v, offset u v)
    vec4 tint;     // rgb: the GL material diffuse of the lit path
};

layout(set = 1, binding = 0, std140) uniform PtParams {
    vec4 sunDir;    // xyz towards the sun; w 1 when the sun is a light
    vec4 sunColour; // rgb linear
    vec4 sky;       // rgb linear: what a ray that leaves the area sees; w rm-rt's emissive threshold
    uvec4 counts;   // x 1 + rm-rt's lights[], y rm-rt's emissive[] in use, z caustic targets, w caustic lights
    uvec4 flags;    // x kFlag*, y bounces, z samples per pixel, w frame
    vec4 tuning;    // x exposure, y caustic strength, z max history (frames), w photons this frame
    vec4 caustic;   // x total target area, y fixed-point scale, z reference frames, w light weight total
    vec4 shadowLight; // retail's creature shadow light: xyz, w its darkening at the fan's centre (0: none)
    vec4 shadowDisk;  // the fan: xyz its centre, w its radius (the darkening falls to 0 there)
} pt;

layout(set = 1, binding = 1, std430) readonly buffer PtMaterials { PtMaterial materials[]; };
layout(set = 1, binding = 4, std430) readonly buffer PtLightCdf { float lightCdf[]; };

// Hard caps, whatever the parameter block says (VulkanPathTracer.cpp holds the same numbers; the C++
// side also keeps pixels x samples x bounces under a per-frame budget, docs/remaster/pathtracing.md).
const int kMaxBounces = 8;
const int kMaxSamples = 4;
const uint kMaxPhotons = 1u << 20;
// Candidate (non-opaque) triangles one ray query looks at, at most: past it the ray keeps what it has.
const uint kPtMaxCandidates = 64u;

// materials[] is written for this frame's records only (rt_frame.glsl rtRecordCount): an index past them,
// or past the buffer, reads material 0.
PtMaterial ptMaterial(uint record)
{
    return materials[record < min(rtRecordCount(), uint(materials.length())) ? record : 0u];
}

layout(push_constant) uniform PtPush {
    uint pass;
    uint parity;   // which of the ping-pong images is this frame's
    uint pad0;
    uint pad1;
} pp;

bool ptHas(uint flag) { return (pt.flags.x & flag) != 0u; }

// ---- random numbers ----------------------------------------------------------------------------

uint ptRng;

uint ptHash(uint v)
{
    uint state = v * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

void rngInit(uvec2 pixel, uint salt)
{
    ptRng = ptHash(pixel.x * 0x8da6b343u ^ ptHash(pixel.y * 0xd8163841u ^ ptHash(pt.flags.w * 0xcb1ab31fu + salt)));
}

float rnd()
{
    ptRng = ptRng * 747796405u + 2891336453u;
    uint word = ((ptRng >> ((ptRng >> 28u) + 4u)) ^ ptRng) * 277803737u;
    word = (word >> 22u) ^ word;
    return float(word >> 8u) * (1.0 / 16777216.0);
}

// ---- colour --------------------------------------------------------------------------------------

// KotOR's textures and light colours are display-encoded; the path tracer adds light in linear terms.
vec3 toLinear(vec3 c) { return pow(max(c, vec3(0.0)), vec3(2.2)); }
vec3 toDisplay(vec3 c) { return pow(max(c, vec3(0.0)), vec3(1.0 / 2.2)); }
float lum(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
float maxOf(vec3 c) { return max(c.r, max(c.g, c.b)); }

// ---- directions ----------------------------------------------------------------------------------

void basis(vec3 n, out vec3 t, out vec3 b)
{
    t = normalize(cross(n, abs(n.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    b = cross(n, t);
}

vec3 cosineSample(vec3 n, vec2 u)
{
    vec3 t;
    vec3 b;
    basis(n, t, b);
    float r = sqrt(u.x);
    float phi = 2.0 * kPi * u.y;
    return normalize(t * (r * cos(phi)) + b * (r * sin(phi)) + n * sqrt(max(1.0 - u.x, 0.0)));
}

uint packNormal(vec3 n)
{
    vec2 p = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    if (n.z < 0.0) {
        p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    }
    return packSnorm2x16(p);
}

vec3 unpackNormal(uint v)
{
    vec2 p = unpackSnorm2x16(v);
    vec3 n = vec3(p, 1.0 - abs(p.x) - abs(p.y));
    float t = max(-n.z, 0.0);
    n.x += n.x >= 0.0 ? -t : t;
    n.y += n.y >= 0.0 ? -t : t;
    return normalize(n);
}

// ---- tracing -----------------------------------------------------------------------------------

const uint kRayPrimary = 0u; // transmissive surfaces are skipped (the raster draws them over the result)
const uint kRayPath = 1u;    // transmissive surfaces are hits (the path decides what passes)

bool ptCandidate(uint record, uint primitive, vec2 bary, uint mode)
{
    if (rtRecordValid(record) && (rtRecord(record).flags & kGeomTransmissive) != 0u) {
        return mode == kRayPath;
    }
    return candidateSolid(record, primitive, bary); // a record past this frame's: solid, read nothing
}

// Texture coordinates per world unit of the last hit's triangle (ptSurfaceAt), for its mip (ptLod): the base
// texture's set (uv) and the lightmap's (uv1). rt_common's hitLod assumes one repeat per world unit, which on
// KotOR's tiled ground and rock (several units per repeat) reads mips 2-4 too small: blurred textures, and
// lightmaps blurred across their chart edges (dark seams).
float ptUvDensity = 1.0;
float ptUv1Density = 1.0;

// The mip of texture `tex` read with `density` texture coordinates per world unit at a hit `dist` along the
// ray cone (one render pixel wide at the eye).
float ptLod(uint tex, float dist, float density)
{
    if (!rtTextureValid(tex)) {
        return 0.0;
    }
    ivec2 size = textureSize(textures[nonuniformEXT(rtTex(tex))], 0);
    float footprint = max(dist * rtFrame.eye.w, 1e-6) * density * float(max(size.x, size.y));
    return clamp(log2(max(footprint, 1e-6)), 0.0, 12.0);
}

// rt_common's Surface for a committed hit.
Surface ptSurfaceAt(vec3 origin, vec3 dir, float t, uint record, uint primitive, vec2 bary, mat4x3 toWorld)
{
    Surface s;
    s.hit = true;
    s.t = t;
    s.record = record;
    GeomRecord r = rtRecord(record);
    s.position = origin + dir * t;
    s.normal = -dir;
    s.uv = vec2(0.0);
    s.uv1 = vec2(0.0);
    s.selfIllum = vec3(0.0);
    if (!rtRecordValid(record) || !rtGeomValid(r)) {
        return s;
    }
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
    {
        float worldArea = length(geometric);
        vec2 a = vertexUv(data, tri.x, 6u);
        vec2 b = vertexUv(data, tri.y, 6u) - a;
        vec2 c = vertexUv(data, tri.z, 6u) - a;
        ptUvDensity = worldArea > 1e-10 ? sqrt(abs(b.x * c.y - b.y * c.x) / worldArea) : 1.0;
        a = vertexUv(data, tri.x, 8u);
        b = vertexUv(data, tri.y, 8u) - a;
        c = vertexUv(data, tri.z, 8u) - a;
        ptUv1Density = worldArea > 1e-10 ? sqrt(abs(b.x * c.y - b.y * c.x) / worldArea) : 1.0;
    }
    mat3 rotation = mat3(toWorld[0], toWorld[1], toWorld[2]);
    s.normal = rotation * n;
    if (dot(s.normal, s.normal) < 1e-8) {
        s.normal = rotation * geometric;
    }
    s.normal = normalize(s.normal);
    vec3 facing = rotation * geometric;
    if (dot(facing, dir) > 0.0) {
        s.normal = -s.normal; // single-sided geometry: shade the side the ray sees
    }
    if (dot(s.normal, dir) > 0.0) {
        // A smoothed normal can face away at grazing hits: keep it on the ray's side.
        s.normal = normalize(s.normal - dir * (dot(s.normal, dir) + 0.01));
    }
    s.position = origin + dir * t;
    return s;
}

Surface ptTrace(vec3 origin, vec3 dir, float tmax, uint mode)
{
    rayQueryEXT rq;
    rtSafeRay(origin, dir, tmax);
    rayQueryInitializeEXT(rq, tlas, rtRayFlags(gl_RayFlagsNoneEXT), kMaskAll, origin, kRayTMin, dir, tmax);
    uint visits = 0u;
    while (visits < kPtMaxCandidates && rtQueryOn() && rayQueryProceedEXT(rq)) {
        ++visits;
        if (rayQueryGetIntersectionTypeEXT(rq, false) == gl_RayQueryCandidateIntersectionTriangleEXT) {
            uint record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, false))
                + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, false));
            if (ptCandidate(record, uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, false)),
                            rayQueryGetIntersectionBarycentricsEXT(rq, false), mode)) {
                rayQueryConfirmIntersectionEXT(rq);
            }
        }
    }
    bool none = rayQueryGetIntersectionTypeEXT(rq, true) == gl_RayQueryCommittedIntersectionNoneEXT;
    uint hitRecord = none ? 0u : uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, true)) + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, true));
    // A hit on a record past this frame's list is a miss: nothing of it is read (rt_common traceClosest).
    if (none || !rtRecordValid(hitRecord)) {
        Surface miss;
        miss.hit = false;
        miss.t = tmax;
        miss.position = origin + dir * tmax;
        miss.normal = -dir;
        miss.uv = vec2(0.0);
        miss.uv1 = vec2(0.0);
        miss.selfIllum = vec3(0.0);
        miss.record = 0u;
        return miss;
    }
    return ptSurfaceAt(origin, dir, rayQueryGetIntersectionTEXT(rq, true), hitRecord,
                       uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, true)),
                       rayQueryGetIntersectionBarycentricsEXT(rq, true), rayQueryGetIntersectionObjectToWorldEXT(rq, true));
}

// How much of a transmissive surface's light passes straight through at this point: 1 - its alpha
// (water: the Classic envOnlyAlpha, its reflectance; a pane: the texel's alpha, its coverage).
float transmissiveAlpha(uint record, uint primitive, vec2 bary)
{
    PtMaterial m = ptMaterial(record);
    if ((m.kind & kMatWater) != 0u) {
        return clamp(m.alpha, 0.0, 1.0);
    }
    GeomRecord r = rtRecord(record);
    if (!rtRecordValid(record) || !rtGeomValid(r)) {
        return 1.0;
    }
    uvec3 tri = triangleIndices(r, primitive);
    VertexData data = VertexData(r.vertices);
    vec3 w = vec3(1.0 - bary.x - bary.y, bary.x, bary.y);
    vec2 uv = vertexUv(data, tri.x, 6u) * w.x + vertexUv(data, tri.y, 6u) * w.y + vertexUv(data, tri.z, 6u) * w.z;
    return clamp(textureLod(textures[nonuniformEXT(rtTex(r.texture))], uv * m.uv.xy + m.uv.zw, 0.0).a, 0.0, 1.0);
}

// The share of light that gets from origin along dir to tmax: 0 behind solid geometry. Transmissive
// surfaces pass 1 - alpha, except while the caustics carry the light that crosses them.
float ptVisibility(vec3 origin, vec3 dir, float tmax)
{
    float transmit = 1.0;
    bool blockTransmissive = ptHas(kFlagCaustics);
    rayQueryEXT rq;
    rtSafeRay(origin, dir, tmax);
    rayQueryInitializeEXT(rq, tlas, rtRayFlags(gl_RayFlagsTerminateOnFirstHitEXT), kMaskAll, origin, kRayTMin, dir, tmax);
    uint visits = 0u;
    while (visits < kPtMaxCandidates && rtQueryOn() && rayQueryProceedEXT(rq)) {
        ++visits;
        if (rayQueryGetIntersectionTypeEXT(rq, false) == gl_RayQueryCandidateIntersectionTriangleEXT) {
            uint record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, false))
                + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, false));
            uint primitive = uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, false));
            vec2 bary = rayQueryGetIntersectionBarycentricsEXT(rq, false);
            if (rtRecordValid(record) && (rtRecord(record).flags & kGeomTransmissive) != 0u) {
                if (blockTransmissive) {
                    rayQueryConfirmIntersectionEXT(rq);
                } else {
                    transmit *= 1.0 - transmissiveAlpha(record, primitive, bary);
                }
            } else if (candidateSolid(record, primitive, bary)) {
                rayQueryConfirmIntersectionEXT(rq);
            }
        }
    }
    return rayQueryGetIntersectionTypeEXT(rq, true) == gl_RayQueryCommittedIntersectionNoneEXT ? transmit : 0.0;
}

// The sun's and the lamps' shadow ray. Retail's sun is a point light far outside the area (gidy_sun at 4000, 4500, 7000), so
// whatever lies between is in front of it, except unlit geometry: the sky dome (and other unlit shells) that
// encloses an outdoor area would otherwise put the whole area in its shadow. The closest hit decides: unlit,
// the sun shines through it; anything else, the point is in shadow. Transmissive surfaces as ptVisibility.
float ptSunVisibility(vec3 origin, vec3 dir, float tmax)
{
    float transmit = 1.0;
    bool blockTransmissive = ptHas(kFlagCaustics);
    rayQueryEXT rq;
    rtSafeRay(origin, dir, tmax);
    rayQueryInitializeEXT(rq, tlas, rtRayFlags(gl_RayFlagsNoneEXT), kMaskAll, origin, kRayTMin, dir, tmax);
    uint visits = 0u;
    while (visits < kPtMaxCandidates && rtQueryOn() && rayQueryProceedEXT(rq)) {
        ++visits;
        if (rayQueryGetIntersectionTypeEXT(rq, false) == gl_RayQueryCandidateIntersectionTriangleEXT) {
            uint record = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, false))
                + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, false));
            uint primitive = uint(rayQueryGetIntersectionPrimitiveIndexEXT(rq, false));
            vec2 bary = rayQueryGetIntersectionBarycentricsEXT(rq, false);
            if (rtRecordValid(record) && (rtRecord(record).flags & kGeomTransmissive) != 0u) {
                if (blockTransmissive) {
                    rayQueryConfirmIntersectionEXT(rq);
                } else {
                    transmit *= 1.0 - transmissiveAlpha(record, primitive, bary);
                }
            } else if (candidateSolid(record, primitive, bary)) {
                rayQueryConfirmIntersectionEXT(rq);
            }
        }
    }
    if (rayQueryGetIntersectionTypeEXT(rq, true) == gl_RayQueryCommittedIntersectionNoneEXT) {
        return transmit;
    }
    uint hit = uint(rayQueryGetIntersectionInstanceCustomIndexEXT(rq, true)) + uint(rayQueryGetIntersectionGeometryIndexEXT(rq, true));
    if (rtRecordValid(hit) && ((rtRecord(hit).flags & kGeomUnlit) != 0u || (ptMaterial(hit).kind & kMatUnlit) != 0u)) {
        return transmit;
    }
    return 0.0;
}

// Retail's creature shadow on a lightmapped surface (VulkanPathTracer::prepare): the factor its light keeps.
// A lightmap holds static light only, so what a creature or other moving mesh blocks is taken off the way
// retail's stencil shadow does: black at the fan's alpha (intensity x 0.5 at the centre, 0 at the ring),
// where the nearest thing towards the shadow light is a dynamic mesh.
vec3 ptCreatureShadow(vec3 position, vec3 normal)
{
    if (pt.shadowLight.w <= 0.0) {
        return vec3(1.0);
    }
    float fan = 1.0 - length(position.xy - pt.shadowDisk.xy) / max(pt.shadowDisk.w, 1e-3);
    float alpha = pt.shadowLight.w * clamp(fan, 0.0, 1.0);
    if (alpha <= 0.0) {
        return vec3(1.0);
    }
    vec3 to = pt.shadowLight.xyz - position;
    float dist = length(to);
    if (dist < 1e-3) {
        return vec3(1.0);
    }
    Surface s = ptTrace(offsetOrigin(position, normal), to / dist, dist, kRayPrimary);
    if (!s.hit || (rtRecord(s.record).flags & kGeomDynamic) == 0u) {
        return vec3(1.0);
    }
    return toLinear(vec3(1.0 - alpha)); // the display colour x (1 - alpha), in linear terms
}

vec3 ptOffset(vec3 position, vec3 normal)
{
    return offsetOrigin(position, normal);
}

// ---- materials -----------------------------------------------------------------------------------

struct Shade {
    vec3 albedo;   // diffuse reflectance (linear), already weighted by the Classic diffuse share
    vec3 emission; // linear radiance the surface emits
    float mirror;  // weight of the mirror lobe (environment-mapped surfaces)
    uint kind;
    uint envmap;
    bool unlit;    // shows its texel (sky domes, unlit parts)
    bool baked;    // lightmapped: `light` is the light that reaches it (the lightmap), nothing is sampled
    vec3 light;    // linear; the Classic texel x lightmap is albedo x light
};

Shade ptShade(Surface s, float coneDistance)
{
    GeomRecord r = rtRecord(s.record);
    PtMaterial m = ptMaterial(s.record);
    vec2 uv = s.uv * m.uv.xy + m.uv.zw;
    float density = ptUvDensity * max(abs(m.uv.x), abs(m.uv.y));
    vec4 texel = textureLod(textures[nonuniformEXT(rtTex(r.texture))], uv, ptLod(r.texture, coneDistance, density));
    vec3 base = toLinear(texel.rgb);
    Shade o;
    o.kind = m.kind;
    o.envmap = m.envmap;
    o.mirror = 0.0;
    o.emission = vec3(0.0);
    o.albedo = base * m.tint.rgb;
    o.baked = false;
    o.light = vec3(0.0);
    o.unlit = (m.kind & kMatUnlit) != 0u || (r.flags & kGeomUnlit) != 0u;
    if (o.unlit) {
        o.emission = base;
        o.albedo = vec3(0.0);
        return o;
    }
    // Self illumination (MDL selfillumcolor; zero on lightmapped meshes, as retail 00473af6): the
    // Classic texel x (light + self illumination) makes it light the surface emits.
    o.emission = base * toLinear(min(s.selfIllum, vec3(1.0)));
    // Remaster emission (lights, signs, screens; surface_material.glsl), HDR.
    o.emission += surfaceEmission(ptSurface(r), texel.rgb);
    // The lightmap is the area's light, baked: its sun, its lamps (many not in the module at all) and their
    // bounces, the light the Classic scene.frag multiplies the texel by (capped at 1). The lights in the
    // light list would count it again, so a lightmapped surface takes the lightmap as the light that reaches
    // it (direct and indirect) and samples nothing; everything else (creatures, placeables, vertex-lit room
    // parts) is path traced, and its paths see the lightmapped world lit by its lightmap.
    if ((r.flags & kGeomLightmap) != 0u && rtTextureValid(r.lightmap)) {
        o.baked = true;
        o.light = toLinear(min(rtTexel(r.lightmap, s.uv1, ptLod(r.lightmap, coneDistance, ptUv1Density)).rgb, vec3(1.0)));
    }
    if ((m.kind & kMatEnvMap) != 0u) {
        o.mirror = 1.0 - texel.a;
        if ((m.kind & kMatEnvAdd) == 0u) {
            o.albedo *= texel.a; // scene.frag: mix(env, colour, texel alpha)
        }
    }
    return o;
}

// The environment map a mirror ray that leaves the area sees (scene.frag's latitude-longitude lookup).
vec3 envRadiance(uint envmap, vec3 dir)
{
    if (envmap == kNone) {
        return pt.sky.rgb;
    }
    vec2 ll = vec2(atan(dir.y, dir.x) / (2.0 * kPi) + 0.5, acos(clamp(dir.z, -1.0, 1.0)) / kPi);
    return toLinear(textureLod(textures[nonuniformEXT(rtTex(envmap))], ll, 0.0).rgb);
}

// ---- lights ----------------------------------------------------------------------------------------
// Light is measured in the Classic shader's own terms: a surface lit by D shows albedo x D, so a point
// light gives D = colour x attenuation x cos, the sun colour x cos, and an emitter (1/pi) Le cos cos' A / d^2.

// [0] the sun, [1, 1 + lights) rm-rt's lights[], then rm-rt's emissive[]: each part never past its buffer.
uint ptLightCount() { return min(pt.counts.x, rtLightCount() + 1u); }
uint ptEmitterCount() { return min(pt.counts.y, rtEmissiveCount()); }
uint lightTotal() { return min(ptLightCount() + ptEmitterCount(), uint(lightCdf.length())); }

uint pickLight(float u, out float pdf)
{
    uint count = lightTotal();
    pdf = 0.0;
    if (count == 0u) {
        return kNone;
    }
    uint lo = 0u;
    uint hi = count - 1u;
    for (uint step = 0u; step < 32u && lo < hi; ++step) { // binary search: 32 halvings cover a uint
        uint mid = (lo + hi) >> 1u;
        if (AT(lightCdf, mid) < u) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    pdf = AT(lightCdf, lo) - (lo > 0u ? AT(lightCdf, lo - 1u) : 0.0);
    return lo;
}

float lightPdf(uint id)
{
    if (id >= lightTotal()) {
        return 0.0;
    }
    return AT(lightCdf, id) - (id > 0u ? AT(lightCdf, id - 1u) : 0.0);
}

// Unshadowed light D of sample (id, u) at a surface point; dir / dist: where the shadow ray goes.
vec3 lightSample(uint id, vec2 u, vec3 p, vec3 n, out vec3 dir, out float dist)
{
    dir = n;
    dist = 0.0;
    if (id >= lightTotal()) {
        return vec3(0.0);
    }
    if (id == 0u) {
        dir = pt.sunDir.xyz;
        dist = rtFrame.fogRange.z * 4.0;
        return pt.sunColour.rgb * max(dot(n, dir), 0.0);
    }
    if (id < ptLightCount()) {
        // rm-rt's area light: a point on its source (fixture triangles or sphere), rt_lights.glsl.
        RtLight l = AT(lights, id - 1u);
        vec3 to = lightSamplePoint(l, p, u) - p;
        float d2 = max(dot(to, to), 1e-6);
        dist = sqrt(d2);
        dir = to / dist;
        // Retail's quadratic attenuation (004a2a00), matched to the Classic look in display terms, and a
        // window that takes the light to zero at its radius (engine choice; k = 9 / (2 r^2)).
        float k = max(l.colour.w, 1e-8);
        float attenuation = pow(1.0 / (1.0 + k * d2), 2.2);
        float x = dist / max(sqrt(4.5 / k), 0.1);
        float window = clamp(1.0 - x * x * x * x, 0.0, 1.0);
        // The colour without its multiplier: what lamps light is vertex-lit (creatures, placeables, room parts
        // without a lightmap; lightmapped surfaces take no lamp samples), and retail's object binder 004a3f70
        // gives those the colour alone (Material.cpp sampleLights).
        float multiplier = uintBitsToFloat(l.info.w);
        vec3 colour = multiplier > 0.0 ? l.colour.rgb / multiplier : l.colour.rgb;
        return toLinear(colour) * attenuation * window * window * max(dot(n, dir), 0.0);
    }
    RtEmissive e = AT(emissive, id - ptLightCount());
    vec2 bary;
    vec3 y = emissivePoint(e, u, bary);
    vec3 to = y - p;
    float d2 = max(dot(to, to), 1e-6);
    dist = sqrt(d2);
    dir = to / dist;
    float cosLight = dot(emissiveNormal(e), -dir);
    float cosSurface = max(dot(n, dir), 0.0);
    vec3 radiance = toLinear(emissiveRadiance(e, bary, cosLight));
    if (cosSurface <= 0.0 || maxOf(radiance) <= 0.0) {
        return vec3(0.0);
    }
    return radiance * abs(cosLight) * cosSurface * e.p0.w / (kPi * d2);
}

// Beyond this, nothing shadows a sun-like lamp (world units; engine choice, about an area's scale).
const float kSunLampShadowReach = 100.0;

// The shadow ray of a light sample: emitters and lamps do not shadow themselves.
// - Emitter triangles lie in the area: any hit shadows them.
// - Lamps: rm-rt's rule (the last 10 % of the ray, at least 0.25 and at most 1 unit, is the lamp's housing).
// - A sun-like lamp, radius above 1000 (retail's own threshold for such lights, 0073d6fc in the shadow fan
//   0044ff50): unk_m41aa's light at (-398, 464, 510), radius 5000, is the only light retail binds to the
//   player. It stands outside the area, so the sky dome and the backdrop scenery around the area lie between;
//   neither shadows anything in retail, nor in the area's lightmaps (the sand under it is lit). Its shadow ray
//   stops at kSunLampShadowReach and passes unlit shells, like the sun's.
// - The sun: ptSunVisibility.
float lightVisibility(uint id, vec3 p, vec3 n, vec3 dir, float dist)
{
    vec3 origin = ptOffset(p, n);
    float tmax = dist;
    bool sunLike = id == 0u;
    if (id >= ptLightCount()) {
        tmax = dist * 0.995 - 0.01;
    } else if (id != 0u) {
        tmax = dist - clamp(dist * 0.1, 0.25, 1.0);
        RtLight l = AT(lights, id - 1u);
        if (l.colour.w < 9.0 / (2.0 * 1000.0 * 1000.0)) { // k = 9 / (2 r^2): r above 1000
            sunLike = true;
            tmax = min(tmax, kSunLampShadowReach);
        }
    }
    if (tmax <= 0.0) {
        return 1.0;
    }
    return sunLike ? ptSunVisibility(origin, dir, tmax) : ptVisibility(origin, dir, tmax);
}

// One next-event estimate (no reuse): a light picked by its weight, its D over the pick probability.
vec3 nextEvent(vec3 p, vec3 n)
{
    float pdf;
    uint id = pickLight(rnd(), pdf);
    if (id == kNone || pdf <= 0.0) {
        return vec3(0.0);
    }
    vec3 dir;
    float dist;
    vec3 d = lightSample(id, vec2(rnd(), rnd()), p, n, dir, dist);
    if (maxOf(d) <= 0.0) {
        return vec3(0.0);
    }
    return d * lightVisibility(id, p, n, dir, dist) / pdf;
}

// ---- paths -----------------------------------------------------------------------------------------

// Radiance arriving at origin from dir along a path of up to `bounces` more vertices. The first
// vertex's position / normal are returned for ReSTIR GI. `neeEmittersCount`: emitters in the light list
// add their emission at the first vertex (false where the direct pass has sampled them already).
// `missEnv`: the environment map a miss of the first segment sees (kNone: the sky).
vec3 tracePath(vec3 origin, vec3 dir, float coneDistance, int bounces, bool neeEmittersCount, uint missEnv,
               out vec3 firstPosition, out vec3 firstNormal, out bool firstHit)
{
    vec3 radiance = vec3(0.0);
    vec3 throughput = vec3(1.0);
    firstHit = false;
    firstPosition = origin + dir * rtFrame.fogRange.z;
    firstNormal = -dir;
    bool specular = neeEmittersCount;
    uint env = missEnv;
    float maxT = rtFrame.fogRange.z;
    bounces = clamp(bounces, 0, kMaxBounces);
    // Hard cap: bounces + 2 vertices (transmissive crossings count too), Russian roulette ends most sooner.
    for (int depth = 0; depth <= kMaxBounces + 2 && depth <= bounces + 2; ++depth) {
        Surface s = ptTrace(origin, dir, maxT, kRayPath);
        if (!s.hit) {
            radiance += throughput * (env != kNone ? envRadiance(env, dir) : pt.sky.rgb);
            break;
        }
        coneDistance += s.t;
        if (!firstHit) {
            firstHit = true;
            firstPosition = s.position;
            firstNormal = s.normal;
        }
        PtMaterial m = ptMaterial(s.record);
        if ((m.kind & kMatTransmissive) != 0u) {
            // Water and panes: reflect alpha, pass 1 - alpha straight on (no lens; caustics handle focus).
            float a = ((m.kind & kMatWater) != 0u) ? clamp(m.alpha, 0.0, 1.0) : 0.0;
            if ((m.kind & kMatWater) == 0u) {
                GeomRecord r = rtRecord(s.record);
                a = textureLod(textures[nonuniformEXT(rtTex(r.texture))], s.uv * m.uv.xy + m.uv.zw, 0.0).a;
            }
            if (rnd() < a) {
                dir = reflect(dir, s.normal);
                origin = ptOffset(s.position, s.normal);
                env = m.envmap;
                specular = true;
            } else {
                origin = s.position + dir * 0.01;
            }
            continue;
        }
        Shade sh = ptShade(s, coneDistance);
        // rm-rt's emissive[] holds the triangles glowing past its threshold: next-event estimation counts
        // them, a path that meets one by chance adds nothing (unless it came off a mirror).
        bool inLightList = ptEmitterCount() > 0u && (maxOf(s.selfIllum) >= pt.sky.w || ptSurfaceEmits(rtRecord(s.record)));
        if (!inLightList || specular) {
            // A diffuse path that meets an unlit shell (the sky dome around an outdoor area) has left the area:
            // it sees at least the sky (the Classic ambient), not only the dome's dim texel. A mirror ray sees
            // the dome as it is.
            radiance += throughput * (sh.unlit && !specular ? max(sh.emission, pt.sky.rgb) : sh.emission);
        }
        if (sh.baked) {
            // The lightmap is the light leaving it towards the path (a diffuse radiance cache, counted like
            // emission, at any depth: the bright sand a creature stands on lights it from below): no light
            // sampling and no diffuse bounce from here; a mirror lobe still goes on.
            radiance += throughput * sh.albedo * sh.light;
            if (depth >= bounces || sh.mirror <= 1e-4) {
                break;
            }
            dir = reflect(dir, s.normal);
            throughput *= sh.mirror;
            env = sh.envmap;
            specular = true;
            origin = ptOffset(s.position, s.normal);
            continue;
        }
        if (depth >= bounces) {
            break;
        }
        float diffuseWeight = maxOf(sh.albedo);
        float mirrorWeight = sh.mirror;
        if (diffuseWeight + mirrorWeight <= 1e-4) {
            break;
        }
        if (diffuseWeight > 0.0) {
            radiance += throughput * sh.albedo * nextEvent(s.position, s.normal);
        }
        float pMirror = mirrorWeight / (diffuseWeight + mirrorWeight);
        if (rnd() < pMirror) {
            dir = reflect(dir, s.normal);
            throughput *= sh.mirror / pMirror;
            env = sh.envmap;
            specular = true;
        } else {
            dir = cosineSample(s.normal, vec2(rnd(), rnd()));
            throughput *= sh.albedo / (1.0 - pMirror);
            env = kNone;
            specular = false;
        }
        origin = ptOffset(s.position, s.normal);
        if (depth >= 1) {
            float q = clamp(maxOf(throughput), 0.05, 0.95);
            if (rnd() > q) {
                break;
            }
            throughput /= q;
        }
    }
    return radiance;
}

// ---- screen ----------------------------------------------------------------------------------------

// The last frame's pixel of this one through rm-frame's motion vectors (previous - current, UV units).
vec2 previousUv(vec2 uv, vec2 motion) { return uv + motion; }
