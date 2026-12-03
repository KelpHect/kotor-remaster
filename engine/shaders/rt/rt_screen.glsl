// Screen-space ray passes (rt_ao.comp, rt_gi.comp): the G-buffer, position reconstruction and
// sampling helpers. Set 1 holds the pass's images.

layout(set = 1, binding = 0) uniform sampler2D gNormal; // gbuffer.frag outNormal
layout(set = 1, binding = 1) uniform sampler2D gAlbedo; // gbuffer.frag outAlbedo
layout(set = 1, binding = 2) uniform sampler2D gDepth;  // the prepass depth
layout(set = 1, binding = 3, rgba16f) uniform writeonly image2D outSignal;
layout(set = 1, binding = 4, rgba32f) uniform writeonly image2D outPosition;

layout(push_constant) uniform ScreenPush {
    uint writePosition; // 1: this pass also writes the world positions the denoiser reprojects with
    uint pad0;
    uint pad1;
    uint pad2;
} sp;

bool loadSurface(ivec2 pixel, out vec3 position, out vec3 normal, out float kind)
{
    float depth = texelFetch(gDepth, pixel, 0).r;
    vec4 n = texelFetch(gNormal, pixel, 0);
    kind = n.w;
    normal = n.xyz;
    position = vec3(0.0);
    if (depth >= 1.0 || n.w <= 0.0) {
        return false;
    }
    vec2 ndc = (vec2(pixel) + 0.5) / vec2(rtFrame.frame.zw) * 2.0 - 1.0;
    vec4 world = rtFrame.invViewProj * vec4(ndc, depth, 1.0);
    position = world.xyz / world.w;
    normal = normalize(normal);
    return true;
}

uint pcgHash(uint v)
{
    uint state = v * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// Two numbers in [0, 1) for this pixel, frame and sample: R2 low-discrepancy over the frames,
// scrambled per pixel.
vec2 sample2(ivec2 pixel, uint index)
{
    uint seed = pcgHash(uint(pixel.x) * 1973u + uint(pixel.y) * 9277u);
    vec2 jitter = vec2(seed & 0xFFFFu, seed >> 16u) / 65536.0;
    float n = float(rtFrame.frame.y * 4u + index);
    return fract(jitter + n * vec2(0.7548776662, 0.5698402910));
}

vec3 cosineDirection(vec3 normal, vec2 u)
{
    float r = sqrt(u.x);
    float phi = 6.2831853 * u.y;
    vec3 tangent = normalize(cross(normal, abs(normal.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    vec3 bitangent = cross(normal, tangent);
    return normalize(tangent * (r * cos(phi)) + bitangent * (r * sin(phi)) + normal * sqrt(max(1.0 - u.x, 0.0)));
}
