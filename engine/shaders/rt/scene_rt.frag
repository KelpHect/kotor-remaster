#version 460
#extension GL_GOOGLE_include_directive : require

// Ray tracing variant of shaders/scene.frag in the remaster frame (docs/remaster/raytracing.md).
// The rm-frame REMASTER outputs (motion, reactive) are kept. Built twice:
//   RM_RAY_QUERY  - traced shadows and reflections (VK_KHR_ray_query),
//   RM_SHADOW_MAP - the raster fallback: the shadow slot's light through a cube shadow map.
// Everything the Classic shader does is kept; a light a ray finds blocked is taken back out of the
// Classic light, so a fully lit pixel matches the Classic one.
// Set 4 is rm-frame's frame block (scene.vert); the ray tracing set is 5.

#define REMASTER 1
#define RT_SET 5
#ifdef RM_RAY_QUERY
#include "rt_common.glsl"
#else
#include "rt_frame.glsl"
layout(set = RT_SET, binding = 4) uniform samplerCube shadowCube;
#endif

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1;
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit; // scene.vert: lit per vertex, as retail's fixed-function GL
#ifdef REMASTER
layout(location = 6) in vec4 vClip;
layout(location = 7) in vec4 vPreviousClip;
#endif

layout(location = 0) out vec4 fragColor;
#ifdef REMASTER
// Remaster frame targets (docs/remaster/frame.md): the motion to the last frame in UV units (previous - current),
// and FSR's reactive value. Blended pipelines mask the motion target and take the reactive one with MAX.
layout(location = 1) out vec2 fragMotion;
layout(location = 2) out float fragReactive;
#endif

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
#ifdef REMASTER
    vec4 previousModelRows[3];
    vec4 motion;            // x: binding 1 kind, y: reactive class (0 solid, 1 alpha blend, 2 additive), z: seconds
#else
    mat4 viewProjection;
#endif
    vec4 ambient;           // rgb, w = fog far
    vec4 lightPositions[3]; // xyz, w = quadratic attenuation (< 0: a direction)
    uint lightColours[4];   // RGB8 of colour / 4; the last: bump cells x, y, cell x, y (5 bits each; 0 = none), specular (8 bits)
    vec4 fogColor;          // rgb, w = fog on
    vec4 eye;               // xyz, w = fog near
    vec4 uv;                // scale u v, offset u v
    vec4 params;            // alpha reference, lightmap, environment map (2 + a: map only, at alpha a),
                            // unlit (2: also output alpha 1, 3: force shell)
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 1, binding = 0) uniform sampler2D lightmapTexture;
layout(set = 2, binding = 0) uniform sampler2D envTexture;
layout(set = 3, binding = 0) uniform sampler2D bumpTexture;
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler (log2(render / output) - 1; 0 without)
} frame;

const float kRingBytes[32] = float[32](135.0, 135.0, 134.0, 133.0, 132.0, 131.0, 130.0, 128.0, 127.0, 126.0,
                                       124.0, 123.0, 122.0, 121.0, 120.0, 119.0, 119.0, 119.0, 120.0, 121.0, 122.0, 123.0, 124.0, 126.0, 127.0,
                                       128.0, 130.0, 131.0, 132.0, 133.0, 134.0, 135.0);
float ringTexel(ivec2 p, float phase)
{
    vec2 f = vec2(p + 1) / 32.0 - 0.5;
    float a = 25.0 * phase + 60.0 * sqrt(f.x * f.x + f.y * f.y);
    return kRingBytes[int(roundEven(a * 5.09295797)) & 31] / 255.0;
}
float ringSample(vec2 st, float phase)
{
    vec2 p = st * 32.0 - 0.5;
    vec2 f = p - floor(p);
    ivec2 a = clamp(ivec2(floor(p)), ivec2(0), ivec2(31));
    ivec2 b = clamp(ivec2(floor(p)) + 1, ivec2(0), ivec2(31));
    float near = mix(ringTexel(a, phase), ringTexel(ivec2(b.x, a.y), phase), f.x);
    float far = mix(ringTexel(ivec2(a.x, b.y), phase), ringTexel(b, phase), f.x);
    return mix(near, far, f.y);
}

#ifdef REMASTER
void writeRemasterTargets(vec4 colour)
{
    // Vulkan NDC and UV both run top-down here (the projection's Y is flipped), so UV = NDC / 2.
    vec2 current = vClip.xy / vClip.w;
    vec2 previous = vPreviousClip.xy / max(vPreviousClip.w, 1e-6);
    fragMotion = vPreviousClip.w > 1e-6 ? (previous - current) * 0.5 : vec2(0.0);
    float strength = pc.motion.y > 1.5 ? max(colour.r, max(colour.g, colour.b)) * colour.a : colour.a;
    fragReactive = pc.motion.y > 0.5 ? clamp(strength * 0.9, 0.0, 0.9) : 0.0;
}
#endif

// The geometric normal of the pixel's triangle, facing the eye: shadow rays leave along it so a
// smooth-shaded low-poly mesh does not shadow itself at the terminator.
vec3 geometricNormal()
{
    vec3 n = normalize(cross(dFdx(vWorld), dFdy(vWorld)));
    if (dot(n, pc.eye.xyz - vWorld) < 0.0) {
        n = -n;
    }
    return n;
}

bool shadowsOn() { return (rtFrame.frame.x & (kFeatureShadows | kFeatureShadowMap)) != 0u; }

// How much of a light at `lightPos` reaches this pixel. `dynamicOnly`: only creatures, doors and
// placeables block it (a lightmap already holds the static shadows).
// The triangle's own normal (main sets it in uniform control flow: derivatives) and the ray offset.
vec3 gGeoNormal = vec3(0.0, 0.0, 1.0);
float gRayOffset = 0.02;

#ifdef RM_RAY_QUERY
// The shadow rays one fragment may trace, all lights together (soft shadows ask for up to 16 per
// light, and a lightmapped surface can see 32 casters). Past it a light counts as visible.
const int kShadowRayBudget = 64;
int gRaysLeft = kShadowRayBudget;

// The whole scene pass's rays are bounded too, whatever the overdraw: fragments reserve rays from this
// frame's counter (rtFrame.budget.xy, zeroed at the frame's start) in chunks of kRayChunk, and a reservation
// that starts at or past the frame's budget (rtFrame.budget.z) gets none. So the pass traces at most
// budget.z + kRayChunk rays, which bounds its GPU time far under the Windows watchdog at any resolution.
layout(buffer_reference, std430, buffer_reference_align = 4) buffer RayCounter { uint used; };
const int kRayChunk = 8;
int gRaysReserved = 0;

bool reserveRay()
{
    if (gRaysReserved > 0) {
        --gRaysReserved;
        return true;
    }
    if (rtFrame.budget.x == 0u && rtFrame.budget.y == 0u) {
        return false; // no counter this frame: no rays
    }
    uint before = atomicAdd(RayCounter(rtFrame.budget.xy).used, uint(kRayChunk));
    if (before >= rtFrame.budget.z) {
        return false;
    }
    gRaysReserved = kRayChunk - 1;
    return true;
}

// One shadow ray from this pixel to `target`.
float rayToLight(vec3 target, uint mask)
{
    // A helper invocation (a quad's fill-in lane) traces nothing: its result is never written, its
    // atomics have no effect (reserveRay would read an undefined count), and it must not sit in a ray
    // query loop beside the real lanes. The geometric normal (derivatives) is taken before any of this.
    if (gl_HelperInvocation || gRaysLeft <= 0 || (rtFrame.frame.x & kFeatureNoRays) != 0u || !reserveRay()
        || (rtFrame.frame.x & kFeatureCounterOnly) != 0u) {
        return 1.0;
    }
    --gRaysLeft;
    vec3 toLight = target - vWorld;
    float reach = length(toLight);
    // Area lights often sit inside their fixture (lamp housings, wall sconces): the last stretch of
    // the ray is not traced, or every surface would be shadowed by the lamp's own mesh.
    float margin = clamp(reach * 0.1, 0.25, 1.0);
    if (reach <= margin) {
        return 1.0;
    }
    vec3 dir = toLight / reach;
    // Leave from the side of the triangle that faces the light: a surface lit only through its
    // smoothed normal (the terminator) must not shadow itself with its own triangle.
    vec3 side = dot(gGeoNormal, dir) >= 0.0 ? gGeoNormal : -gGeoNormal;
    vec3 start = vWorld + side * gRayOffset;
    return traceVisibility(start, dir, reach - margin, mask);
}
#endif

// `lightIndex`: the light's entry in lights[] (soft shadows sample its source), or -1.
float lightVisibility(vec3 lightPos, vec3 origin, bool dynamicOnly, int lightIndex)
{
#ifdef RM_RAY_QUERY
    if ((rtFrame.frame.x & kFeatureShadows) == 0u) {
        return 1.0;
    }
    uint mask = dynamicOnly ? kMaskDynamic : kMaskAll;
    if ((rtFrame.frame.x & kFeatureSoftShadows) == 0u || lightIndex < 0 || uint(lightIndex) >= rtLightCount()) {
        return rayToLight(lightPos, mask);
    }
    // Soft shadows: points on the light's source (its fixture's glowing triangles, or its sphere),
    // a new set every frame; the temporal upscaler or the eye averages them.
    if (uint(lightIndex) >= rtLightCount()) {
        return rayToLight(lightPos, mask); // not in this frame's lights[]: a hard shadow
    }
    RtLight l = AT(lights, lightIndex);
    uint rays = clamp(rtFrame.counts.z, 1u, 16u);
    uint seed = rtSeed(uvec2(gl_FragCoord.xy), uint(lightIndex));
    float lit = 0.0;
    for (uint i = 0u; i < rays; ++i) {
        lit += rayToLight(lightSamplePoint(l, vWorld, vec2(rtRandom(seed), rtRandom(seed))), mask);
    }
    return lit / float(rays);
#else
    if ((rtFrame.frame.x & kFeatureShadowMap) == 0u || rtFrame.shadowLight.w <= 0.0
        || distance(lightPos, rtFrame.shadowLight.xyz) > 0.01) {
        return 1.0;
    }
    vec3 fromLight = origin - rtFrame.shadowLight.xyz;
    float reach = length(fromLight);
    if (reach >= rtFrame.shadowLight.w) {
        return 1.0;
    }
    // 4 taps around the direction: a softer edge than one compare (texel ~ 0.1 degree).
    vec3 dir = fromLight / reach;
    vec3 side = normalize(cross(dir, abs(dir.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    vec3 up = cross(dir, side);
    float spread = 0.0025;
    float lit = 0.0;
    float bias = 0.03 + reach * 0.004;
    for (int i = 0; i < 4; ++i) {
        vec2 o = vec2((i & 1) == 0 ? -1.0 : 1.0, (i & 2) == 0 ? -1.0 : 1.0) * spread;
        float stored = texture(shadowCube, dir + side * o.x + up * o.y).r * rtFrame.shadowLight.w;
        lit += reach - bias <= stored ? 0.25 : 0.0;
    }
    return mix(1.0, lit, clamp(rtFrame.shadowParams.x, 0.0, 1.0));
#endif
}

// The frame light (rtFrame.lightPos) at this position that casts, as its lights[] index; -1 when
// there is none. lightColour.w holds 1 + the index for casters, 0 otherwise.
int castingLight(vec3 position)
{
    int count = rtFrameLightCount();
    for (int j = 0; j < count; ++j) {
        if (rtFrame.lightColour[j].w > 0.5 && distance(rtFrame.lightPos[j].xyz, position) < 0.01) {
            return int(rtFrame.lightColour[j].w + 0.5) - 1; // lightVisibility checks it against lights[]
        }
    }
    return -1;
}

vec3 lightShare(int i, vec3 normal, out vec3 toLight)
{
    toLight = pc.lightPositions[i].xyz;
    float attenuation = 1.0;
    if (pc.lightPositions[i].w >= 0.0) {
        toLight -= vWorld;
        attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(toLight, toLight));
        toLight = normalize(toLight);
    }
    return unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * max(dot(normal, toLight), 0.0);
}

// The object's three lights that the pixel does not see: subtracted from the Classic light.
// An object light casts only if the area's light it came from has the shadow flag (MdlLight::shadow,
// the module author's choice). Fill lights are often placed inside rock or under the floor: tracing
// them would darken every creature in the area.
bool objectLightCasts(int i)
{
    return pc.lightPositions[i].w >= 0.0 && castingLight(pc.lightPositions[i].xyz) >= 0;
}

vec3 blockedObjectLight(vec3 normal, vec3 origin)
{
    vec3 blocked = vec3(0.0);
    if (!shadowsOn()) {
        return blocked;
    }
    for (int i = 0; i < 3; ++i) {
        if (pc.lightColours[i] == 0u || !objectLightCasts(i)) {
            continue;
        }
        vec3 toLight;
        vec3 share = lightShare(i, normal, toLight);
        if (max(share.r, max(share.g, share.b)) < 0.004) {
            continue;
        }
        vec3 lightPos = pc.lightPositions[i].w >= 0.0 ? pc.lightPositions[i].xyz : origin + pc.lightPositions[i].xyz * 1000.0;
        blocked += share * (1.0 - lightVisibility(lightPos, origin, false, castingLight(pc.lightPositions[i].xyz)));
    }
    return blocked;
}

// A lightmapped surface: the area's shadow-casting lights that a creature or object blocks.
vec3 blockedAreaLight(vec3 normal, vec3 origin)
{
    vec3 blocked = vec3(0.0);
    if (!shadowsOn()) {
        return blocked;
    }
    int count = rtFrameLightCount();
    for (int i = 0; i < count; ++i) {
        if (rtFrame.lightColour[i].w < 0.5) {
            continue;
        }
        vec3 toLight = rtFrame.lightPos[i].xyz - vWorld;
        float attenuation = 1.0 / (1.0 + rtFrame.lightPos[i].w * dot(toLight, toLight));
        vec3 share = rtFrame.lightColour[i].rgb * attenuation * max(dot(normal, normalize(toLight)), 0.0);
        if (max(share.r, max(share.g, share.b)) < 0.01) {
            continue;
        }
        blocked += share * (1.0 - lightVisibility(rtFrame.lightPos[i].xyz, origin, true, int(rtFrame.lightColour[i].w + 0.5) - 1));
    }
    return blocked * rtFrame.tuning.x;
}

void main()
{
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        discard;
        return; // OpKill (SPIR-V 1.5, scripts/shaders.py KILL); ends a demoted fragment should it run at 1.6
    }
    if (pc.params.w > 3.5) {
        vec2 uv = gl_FragCoord.xy * pc.lightPositions[0].xy;
        float n = ringSample(uv, pc.lightPositions[0].z) * 2.0 - 1.0;
        fragColor = vec4(texture(envTexture, vec2(uv.x + 0.1 * n, uv.y - 0.1 * n)).rgb, 1.0);
#ifdef REMASTER
        writeRemasterTargets(fragColor);
#endif
        return;
    }
    vec3 normal = normalize(vNormal);
    if (!gl_FrontFacing) {
        normal = -normal;
    }
    gGeoNormal = geometricNormal();
    gRayOffset = max(length(vWorld - pc.eye.xyz) * 0.002, 0.02);
    vec3 origin = vWorld + gGeoNormal * gRayOffset;
    if (pc.lightColours[3] != 0u) {
        vec2 cells = vec2(float(pc.lightColours[3] & 31u), float((pc.lightColours[3] >> 5u) & 31u));
        vec2 cell = vec2(float((pc.lightColours[3] >> 10u) & 31u), float((pc.lightColours[3] >> 15u) & 31u));
        vec3 mapNormal = textureGrad(bumpTexture, (fract(vTexCoord) + cell) / cells, dFdx(vTexCoord) / cells, dFdy(vTexCoord) / cells).rgb * 2.0 - 1.0;
        vec3 dp1 = dFdx(vWorld);
        vec3 dp2 = dFdy(vWorld);
        vec2 d1 = dFdx(vTexCoord);
        vec2 d2 = dFdy(vTexCoord);
        float det = d1.x * d2.y - d2.x * d1.y;
        if (det != 0.0) {
            float s = det < 0.0 ? -1.0 : 1.0;
            vec3 t = (dp1 * d2.y - dp2 * d1.y) * s;
            vec3 b = (dp2 * d1.x - dp1 * d2.x) * s;
            t -= normal * dot(normal, t);
            b -= normal * dot(normal, b);
            if (dot(t, t) > 0.0 && dot(b, b) > 0.0) {
                normal = normalize(normalize(t) * mapNormal.x + normalize(b) * mapNormal.y + normal * mapNormal.z);
            }
        }
    }
    vec3 color;
    vec3 litTerm = vec3(1.0);
    float alpha = texel.a * vTint.a;
    if (pc.params.w > 2.5) {
        color = texel.rgb;
        alpha = texel.a;
    } else if (pc.params.w > 0.5) {
        litTerm = vTint.rgb;
        color = texel.rgb * vTint.rgb;
    } else if (pc.params.y < 0.5 && pc.lightColours[3] == 0u) {
        // Classic lights these per vertex; the share a ray finds blocked comes off per pixel.
        litTerm = max(vLit - blockedObjectLight(normal, origin), vec3(0.0));
        color = texel.rgb * litTerm;
    } else {
        vec3 light;
        vec3 specular = vec3(0.0);
        if (pc.params.y > 0.5) {
            light = texture(lightmapTexture, vTexCoord1).rgb;
            light = max(light - blockedAreaLight(normal, origin), light * (1.0 - rtFrame.tuning.x));
        } else {
            light = pc.ambient.rgb;
            float bumpSpecular = float((pc.lightColours[3] >> 20u) & 255u) / 255.0;
            for (int i = 0; i < 3; ++i) {
                vec3 toLight;
                vec3 share = lightShare(i, normal, toLight);
                float visible = 1.0;
                if (shadowsOn() && pc.lightColours[i] != 0u && max(share.r, max(share.g, share.b)) >= 0.004
                    && objectLightCasts(i)) {
                    vec3 lightPos = pc.lightPositions[i].w >= 0.0 ? pc.lightPositions[i].xyz : origin + pc.lightPositions[i].xyz * 1000.0;
                    visible = lightVisibility(lightPos, origin, false, castingLight(pc.lightPositions[i].xyz));
                }
                light += share * visible;
                if (bumpSpecular > 0.0) {
                    float attenuation = 1.0;
                    if (pc.lightPositions[i].w >= 0.0) {
                        vec3 d = pc.lightPositions[i].xyz - vWorld;
                        attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(d, d));
                    }
                    float nh = max(dot(normal, normalize(toLight + normalize(pc.eye.xyz - vWorld))), 0.0);
                    specular += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * bumpSpecular * pow(nh, 8.0) * visible;
                }
            }
        }
        litTerm = min(light + vTint.rgb, vec3(1.0));
        color = texel.rgb * litTerm + specular * (1.0 - texel.a);
    }
    if (pc.params.z > 0.5) {
        vec3 r = reflect(normalize(vWorld - pc.eye.xyz), normal);
        vec2 ll = vec2(atan(r.y, r.x) / 6.2831853 + 0.5, acos(clamp(r.z, -1.0, 1.0)) / 3.14159265);
        vec3 env = texture(envTexture, ll).rgb;
#ifdef RM_RAY_QUERY
        if ((rtFrame.frame.x & kFeatureReflections) != 0u) {
            // The mirror ray replaces the environment map where it meets the area; past the
            // longest traced ray the map stays.
            vec3 from = vWorld + geometricNormal() * max(length(vWorld - pc.eye.xyz) * 0.002, 0.02);
            Surface s;
            s.hit = false;
            if (!gl_HelperInvocation && reserveRay()) {
                s = traceClosest(from, r, rtFrame.fogRange.z, kMaskAll);
            }
            if (s.hit) {
                float travelled = length(vWorld - pc.eye.xyz) + s.t;
                env = applyFog(shadeSurface(s, travelled), s.t);
            }
        }
#endif
        if (pc.params.z > 1.5) {
            color = env;
            alpha = vTint.a * (pc.params.z - 2.0);
        } else {
            color = pc.params.y > 0.5 || pc.lightColours[3] != 0u ? color + env * (1.0 - texel.a) : mix(env * (pc.params.z > 1.1 ? vec3(1.0) : litTerm), color, texel.a);
            alpha = vTint.a;
        }
    }
    if (pc.params.w > 1.5 && pc.params.w < 2.5) {
        alpha = 1.0;
    }
    if (pc.fogColor.w > 0.5) {
        float fog = clamp((length(vWorld - pc.eye.xyz) - pc.eye.w) / max(pc.ambient.w - pc.eye.w, 1.0), 0.0, 1.0);
        color = mix(color, pc.fogColor.rgb, fog);
    }
    fragColor = vec4(color, alpha);
#ifdef REMASTER
    writeRemasterTargets(fragColor);
#endif
}
