// Remaster ray tracing: the light sources every ray tracing pass shares (docs/remaster/raytracing.md
// "Interfaces"). Included by rt_common.glsl. Two lists, both world space and rebuilt per frame by
// VulkanRemaster::writeLights:
//   lights[]   the area's lights (MDL light nodes: colour x multiplier, GL attenuation, shadow flag),
//              each with its source shape: the emissive triangles of its fixture, or a sphere;
//   emissive[] glowing triangles: self-illuminated batches (screens, lamps), additive batches
//              (lightsaber blades, glows) and additive particles (force powers, sparks).
// The path tracer (lane rm-pt) samples the same lists.

// RtLight.info.x
const uint kLightShadow = 1u;   // MdlLight::shadow: the module author marked it as a caster
const uint kLightDynamic = 2u;  // a light that moves or fades (an object's, or a room's scripted light)

struct RtLight {
    vec4 position; // xyz, w = the source's radius when it has no fixture triangles (sphere)
    vec4 colour;   // rgb colour x multiplier, w = GL quadratic attenuation (constant 1)
    uvec4 info;    // x flags, y first fixture triangle in emissive[], z fixture triangle count, w multiplier (float bits)
};

// RtEmissive.flags (p2.w as bits)
const uint kEmissiveAdditive = 1u; // drawn ONE / SRC_ALPHA: the texel's alpha scales the light
const uint kEmissiveParticle = 2u;
const uint kEmissiveTwoSided = 4u;
const uint kEmissiveMasked = 8u;  // a remaster emitter (surface table): only texels past radiance.w's luminance glow
const uint kEmissiveChroma = 16u; // ... and only saturated ones (screens; surface_material.glsl kSurfEmitChroma)

struct RtEmissive {
    vec4 p0;       // xyz, w = area
    vec4 p1;       // xyz, w = texture index (bits)
    vec4 p2;       // xyz, w = flags (bits)
    vec4 uv01;     // uv of p0, uv of p1
    vec4 uv2;      // uv of p2, unused
    vec4 radiance; // rgb: what scales the texel (self-illumination or vertex colour x strength), w = the
                   // luminance threshold of a kEmissiveMasked emitter
};

layout(set = RT_SET, binding = 3, std430) readonly buffer RtLights { RtLight lights[]; };
layout(set = RT_SET, binding = 4, std430) readonly buffer RtEmissives { RtEmissive emissive[]; };

// The counts the frame block gives, never past what the buffers hold.
uint rtLightCount() { return min(rtFrame.counts.x, uint(lights.length())); }
uint rtEmissiveCount() { return min(rtFrame.counts.y, uint(emissive.length())); }

// ---- random numbers ------------------------------------------------------------------------------
uint rtHash(uint x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

// A sequence per pixel and frame: seed with rtSeed, then draw with rtRandom.
uint rtSeed(uvec2 pixel, uint salt)
{
    return rtHash(pixel.x * 1973u + pixel.y * 9277u + rtFrame.frame.y * 26699u + salt * 104729u);
}

float rtRandom(inout uint state)
{
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return float((word >> 22u) ^ word) * (1.0 / 4294967296.0);
}

// ---- emissive triangles --------------------------------------------------------------------------
vec3 emissiveNormal(RtEmissive e)
{
    vec3 n = cross(e.p1.xyz - e.p0.xyz, e.p2.xyz - e.p0.xyz);
    float len = length(n);
    return len > 1e-12 ? n / len : vec3(0.0, 0.0, 1.0);
}

// A uniform point on the triangle; bary receives its weights for p1 and p2.
vec3 emissivePoint(RtEmissive e, vec2 u, out vec2 bary)
{
    float s = sqrt(u.x);
    bary = vec2(s * (1.0 - u.y), s * u.y);
    return e.p0.xyz * (1.0 - bary.x - bary.y) + e.p1.xyz * bary.x + e.p2.xyz * bary.y;
}

// The light leaving the triangle at `bary`, towards a side with cosine `cosine` (KotOR material data:
// the texel x the batch's self-illumination or the particle's colour; additive texels by their alpha).
vec3 emissiveRadiance(RtEmissive e, vec2 bary, float cosine)
{
    uint flags = floatBitsToUint(e.p2.w);
    if (cosine <= 0.0 && (flags & kEmissiveTwoSided) == 0u) {
        return vec3(0.0);
    }
    vec2 uv = e.uv01.xy * (1.0 - bary.x - bary.y) + e.uv01.zw * bary.x + e.uv2.xy * bary.y;
    uint tex = floatBitsToUint(e.p1.w);
    // A coarse mip: the light a glowing surface gives is its average over a few texels.
    vec4 texel = tex < rtTextureCount() ? textureLod(textures[nonuniformEXT(tex)], uv, 2.0) : vec4(1.0);
    vec3 colour = texel.rgb * e.radiance.rgb;
    if ((flags & kEmissiveAdditive) != 0u) {
        colour *= texel.a;
    }
    if ((flags & kEmissiveMasked) != 0u) {
        // The same mask as the raster emission (surface_material.glsl surfaceEmissionMask).
        float luminance = dot(texel.rgb, vec3(0.2126, 0.7152, 0.0722));
        float mask = smoothstep(e.radiance.w, e.radiance.w + 0.15, luminance);
        if ((flags & kEmissiveChroma) != 0u) {
            float high = max(texel.r, max(texel.g, texel.b));
            float low = min(texel.r, min(texel.g, texel.b));
            mask *= smoothstep(0.35, 0.6, (high - low) / max(high, 1e-3));
        }
        colour *= mask;
    }
    return colour;
}

// ---- area lights ---------------------------------------------------------------------------------
// A point on the light's source as seen from `receiver`: on its fixture's glowing triangles where it
// has them (the real shape), else on the disc of its sphere facing the receiver.
vec3 lightSamplePoint(RtLight l, vec3 receiver, vec2 u)
{
    // Its fixture's triangles, when they lie inside emissive[] (else the sphere).
    uint emissiveCount = rtEmissiveCount();
    if (l.info.z > 0u && l.info.y < emissiveCount && l.info.z <= emissiveCount - l.info.y) {
        uint pick = min(uint(u.x * float(l.info.z)), l.info.z - 1u);
        float rescaled = fract(u.x * float(l.info.z));
        vec2 bary;
        return emissivePoint(AT(emissive, l.info.y + pick), vec2(rescaled, u.y), bary);
    }
    float radius = l.position.w;
    if (radius <= 0.0) {
        return l.position.xyz;
    }
    vec3 axis = normalize(receiver - l.position.xyz);
    vec3 side = normalize(cross(axis, abs(axis.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    vec3 up = cross(axis, side);
    float r = radius * sqrt(u.x);
    float angle = 6.2831853 * u.y;
    return l.position.xyz + (side * cos(angle) + up * sin(angle)) * r;
}

// Unshadowed light from an area light at a point with normal n (GL attenuation, Lambert cosine).
vec3 lightIrradiance(RtLight l, vec3 position, vec3 n)
{
    vec3 toLight = l.position.xyz - position;
    float attenuation = 1.0 / (1.0 + l.colour.w * dot(toLight, toLight));
    return l.colour.rgb * attenuation * max(dot(n, normalize(toLight)), 0.0);
}
