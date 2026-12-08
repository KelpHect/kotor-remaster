#version 450
// Remaster particles (lane vfx, docs/remaster/vfx.md): retail's emitter sprites (kotor/Particles.cpp keeps their
// data, spawning and timing) drawn the modern way, by the scene pipelines with this fragment shader
// (VulkanScene::enableParticleVfx). Same inputs, push block and sets 0-4 as scene.frag's REMASTER build; set 5 is
// the scene depth (read-only) and the frame's light. Per sprite:
//   - soft: the alpha fades where the sprite meets the geometry behind it, and near the eye (no hard lines);
//   - lit smoke and dust: the sprite is shaded as a soft ball (its corner, Particles.cpp normal.xy) by the sun,
//     the sky, the ambient and the nearest lights, with a self-shadowing wrap and back light when the sun is
//     behind it; relative to retail's flat colour, so the art keeps its brightness and gains form;
//   - billowing: curl-noise motion of the texture inside its own flipbook cell (smoke churns, not spins);
//   - fire and sparks: emissive, an HDR gain on their hot cores so they reach the bloom.
// The motion and reactive targets are written exactly as scene.frag writeRemasterTargets (the reactive mask lives
// there; this is the same formula).

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal; // particles: xy the sprite corner (-1..1), z 1
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1; // particles: x the particle's seed (0..1), y its life (0..1)
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit;
layout(location = 6) in vec4 vClip;
layout(location = 7) in vec4 vPreviousClip;

layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec2 fragMotion;
layout(location = 2) out float fragReactive;

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
    vec4 previousModelRows[3];
    vec4 motion;            // x: binding 1 kind, y: reactive class (0 solid, 1 alpha blend, 2 additive), z: seconds
    vec4 ambient;           // rgb, w = fog far
    vec4 lightPositions[3]; // particles (VulkanScene::drawBatch): [0] kind, lit, emissive gain, billow;
                            // [1] soft distance, back light, unused, unused
    uint lightColours[4];
    vec4 fogColor;          // rgb, w = fog on
    vec4 eye;               // xyz, w = fog near
    vec4 uv;                // scale u v, offset u v
    vec4 params;            // alpha reference, lightmap, environment map, unlit
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler
} frame;

const int kVfxMaxLights = 8;
layout(set = 5, binding = 0) uniform sampler2D sceneDepth;
layout(set = 5, binding = 2) uniform sampler2DArrayShadow keyShadow; // partially bound: read only with shadowParams.x
layout(set = 5, binding = 1, std140) uniform VfxFrame {
    mat4 invViewProj;       // jittered clip -> world
    vec4 eyeTime;           // xyz eye, w scene seconds
    vec4 forward;           // xyz camera forward, w light count
    vec4 right;             // xyz camera right, w render width
    vec4 up;                // xyz camera up, w render height
    vec4 sunDirection;      // xyz toward the sun, w the sun's share (0 indoors)
    vec4 sunColour;         // rgb, w unused
    vec4 ambientColour;     // rgb ambient, w unused
    vec4 skyColour;         // rgb sky light from above, w unused
    vec4 lightPosition[kVfxMaxLights]; // xyz, w radius (m)
    vec4 lightColour[kVfxMaxLights];   // rgb, w unused
    mat4 shadowViewProj[3]; // the relight key light's cascades: world -> shadow clip (xy -1..1, depth 0..1)
    vec4 shadowSplit;       // view distance where each cascade ends; w: where the shadows end
    vec4 shadowParams;      // x: 1 when the cascades are bound this frame
} vfx;

const float kKindSmoke = 1.0;
const float kKindFire = 2.0;
const float kKindSpark = 3.0;

void writeRemasterTargets(vec4 colour)
{
    vec2 current = vClip.xy / vClip.w;
    vec2 previous = vPreviousClip.xy / max(vPreviousClip.w, 1e-6);
    fragMotion = vPreviousClip.w > 1e-6 ? (previous - current) * 0.5 : vec2(0.0);
    float strength = pc.motion.y > 1.5 ? max(colour.r, max(colour.g, colour.b)) * colour.a : colour.a;
    fragReactive = pc.motion.y > 0.5 ? clamp(strength * 0.9, 0.0, 0.9) : 0.0;
}

vec2 hash2(vec2 p)
{
    p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
    return fract(sin(p) * 43758.5453) * 2.0 - 1.0;
}
float noise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(dot(hash2(i), f), dot(hash2(i + vec2(1.0, 0.0)), f - vec2(1.0, 0.0)), u.x),
               mix(dot(hash2(i + vec2(0.0, 1.0)), f - vec2(0.0, 1.0)), dot(hash2(i + vec2(1.0, 1.0)), f - vec2(1.0, 1.0)), u.x),
               u.y);
}
// Curl of a two-octave noise field: divergence-free swirl.
vec2 curl(vec2 p)
{
    const float e = 0.07;
    float n1 = noise(p + vec2(0.0, e)) + 0.5 * noise(2.0 * (p + vec2(0.0, e)) + 13.1);
    float n2 = noise(p - vec2(0.0, e)) + 0.5 * noise(2.0 * (p - vec2(0.0, e)) + 13.1);
    float n3 = noise(p + vec2(e, 0.0)) + 0.5 * noise(2.0 * (p + vec2(e, 0.0)) + 13.1);
    float n4 = noise(p - vec2(e, 0.0)) + 0.5 * noise(2.0 * (p - vec2(e, 0.0)) + 13.1);
    return vec2(n1 - n2, n4 - n3) / (2.0 * e);
}

float viewDepth(vec3 world)
{
    return dot(world - vfx.eyeTime.xyz, vfx.forward.xyz);
}

// The key light reaching a point in the air: one tap of the relight cascades; `outside` without them, past the
// shadows' reach or off the cascade.
float keyLightAt(vec3 world, float outside)
{
    if (vfx.shadowParams.x < 0.5) {
        return outside;
    }
    float distanceToEye = length(world - vfx.eyeTime.xyz);
    if (distanceToEye >= vfx.shadowSplit.w) {
        return outside;
    }
    int cascade = distanceToEye < vfx.shadowSplit.x ? 0 : distanceToEye < vfx.shadowSplit.y ? 1
                                                                                            : 2;
    vec4 s = vfx.shadowViewProj[cascade] * vec4(world, 1.0);
    vec2 uv = s.xy * 0.5 + 0.5;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))) || s.z >= 1.0) {
        return outside;
    }
    return textureGrad(keyShadow, vec4(uv, float(cascade), s.z - 0.0005), vec2(0.0), vec2(0.0));
}

float luminance(vec3 c)
{
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

void main()
{
    float kind = pc.lightPositions[0].x;
    float litAmount = pc.lightPositions[0].y;
    float emissive = pc.lightPositions[0].z;
    float billow = pc.lightPositions[0].w;
    float soft = pc.lightPositions[1].x;
    float backlight = pc.lightPositions[1].y;
    vec2 corner = vNormal.xy;
    float seed = vTexCoord1.x;
    float life = vTexCoord1.y;
    vec2 baseUv = vTexCoord * pc.uv.xy + pc.uv.zw;

    // The texture's map from the sprite's corner space: uv = cellCentre + J corner (Particles.cpp's quads map one
    // cell, axis-aligned). From the screen derivatives, taken in uniform control flow.
    vec2 uvX = dFdx(baseUv);
    vec2 uvY = dFdy(baseUv);
    vec2 cX = dFdx(corner);
    vec2 cY = dFdy(corner);
    float det = cX.x * cY.y - cX.y * cY.x;
    vec2 uv = baseUv;
    if (billow > 0.0 && abs(det) > 1e-8 && dot(corner, corner) > 0.0) {
        // J = [uvX uvY] * inverse([cX cY])
        mat2 inverseC = mat2(cY.y, -cX.y, -cY.x, cX.x) / det;
        mat2 jacobian = mat2(uvX, uvY) * inverseC;
        float time = vfx.eyeTime.w;
        vec2 flow = curl(corner * 1.15 + vec2(seed * 37.0, seed * 11.0) + vec2(0.0, -time * 0.35 - life * 1.2));
        // Billow grows as the puff ages; strongest in the body, none at the rim (no cut edge).
        float rim = 1.0 - smoothstep(0.55, 1.0, length(corner));
        vec2 moved = corner + flow * 0.085 * billow * (0.45 + 0.55 * life) * rim;
        vec2 centre = baseUv - jacobian * corner;
        vec2 halfCell = abs(jacobian[0]) + abs(jacobian[1]);
        uv = clamp(centre + jacobian * moved, centre - halfCell, centre + halfCell);
    }
    vec4 texel = textureGrad(sceneTexture, uv, uvX * exp2(frame.frameParams.w), uvY * exp2(frame.frameParams.w));
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        discard;
        return;
    }
    vec3 colour = texel.rgb * vTint.rgb;
    float alpha = texel.a * vTint.a;
    if (kind > 11.5) {
        // Retail falling-water spray (kotor::kVfxRetailSpray, manm26ac lma_waves02): white mist instead of a grey
        // card. The texture's own breakup, lifted to a cool white, round (no square edge where it cuts the water or
        // the wall; the soft fade below does the rest) and a little thinner at the core of a dense curtain.
        float breakup = luminance(texel.rgb);
        float round = 1.0 - smoothstep(0.6, 1.0, length(corner));
        colour = vec3(0.86, 0.93, 1.0) * mix(0.75, 1.15, breakup) * max(luminance(vTint.rgb), 0.6);
        alpha = clamp(texel.a * vTint.a * (1.0 + 0.6 * breakup), 0.0, 1.0) * round;
    } else if (kind > 10.5) {
        // Retail fireflies (kas_m23aa bugs09 / bugs11, kotor::kVfxRetailFirefly): retail's white flare disc becomes
        // a warm yellow-green point: an HDR core about two pixels across that blooms, and a soft halo about 4-8 px
        // across, whatever the sprite's size (kotor::shapeRetailFireflies grows the quad to hold it). Each blinks on
        // its own (3-6 s, from the particle's seed), glowing about 60% of the time. Retail moves them; the soft
        // fade keeps them off the lens.
        float pixelsPerCorner = 1.0 / max(max(length(cX), length(cY)), 1e-4);
        float radiusPx = length(corner) * pixelsPerCorner;
        float core = exp(-radiusPx * radiusPx / 1.4);
        float halo = 0.45 * exp(-radiusPx * radiusPx / 9.0);
        float edge = 1.0 - smoothstep(0.8, 1.0, length(corner));
        float period = 3.0 + 3.0 * fract(seed * 7.13);
        float phase = fract(vfx.eyeTime.w / period + seed * 3.7);
        float blink = 0.08 + 0.92 * smoothstep(0.0, 0.08, phase) * (1.0 - smoothstep(0.54, 0.64, phase));
        // Far ones a little dimmer: a lamp seen from further, not a star field.
        float far = clamp(8.0 / max(length(vWorld - vfx.eyeTime.xyz), 1.0), 0.45, 1.0);
        // Firefly light (about 560 nm): a warm yellow-green core, the halo a touch warmer, both short of neon.
        float coreShare = core / max(core + halo, 1e-4);
        colour = mix(vec3(0.98, 0.92, 0.50), vec3(0.88, 1.0, 0.50), coreShare) * (1.0 + 5.0 * core);
        alpha = clamp(vTint.a * 1.6, 0.0, 1.0) * clamp(core + halo, 0.0, 1.0) * edge * blink * far;
    } else if (kind > 4.5) {
        // Ambient effects (kotor/ParticleVfx.cpp appendAmbientParticles): the white texel, shaped here from the quad's
        // own corner. 5 motes, 6 streaks, 7 embers, 8 fireflies, 9 dust devils, 10 spores.
        float r2 = dot(corner, corner);
        float shape = exp(-r2 * 4.0);
        if (kind > 5.5 && kind < 6.5) {
            shape = (1.0 - smoothstep(0.4, 1.0, abs(corner.x))) * exp(-corner.y * corner.y * 5.0)
                * (0.7 + 0.3 * noise(vec2(corner.x * 3.0 + seed * 40.0, seed * 13.0)));
        } else if (kind > 7.5 && kind < 8.5) {
            shape = exp(-r2 * 28.0) + 0.3 * exp(-r2 * 4.0);
        } else if (kind > 8.5 && kind < 9.5) {
            shape = max(1.0 - r2, 0.0) * max(1.0 - r2, 0.0) * (0.55 + 0.45 * noise(corner * 2.5 + seed * 31.0));
        } else if (kind > 9.5) {
            shape = exp(-r2 * 3.0) * max(1.0 - r2, 0.0);
        }
        alpha *= shape;
        if (kind > 9.5) {
            // Spores: dark unless the key light (sun or moon) reaches them through its shadow cascades: they catch
            // the light only inside the shafts, forward-scattered toward the eye. No cascades: nothing to show.
            vec3 light = vec3(0.0);
            if (vfx.sunDirection.w > 0.0 && vfx.shadowParams.x > 0.5) {
                vec3 view = normalize(vWorld - vfx.eyeTime.xyz);
                float g = 0.6;
                float phase = (1.0 - g * g)
                    / pow(max(1.0 + g * g - 2.0 * g * dot(view, normalize(vfx.sunDirection.xyz)), 1e-3), 1.5);
                light = vfx.sunColour.rgb * vfx.sunDirection.w * keyLightAt(vWorld, 0.0) * min(phase * 0.15, 1.5);
            }
            colour *= light;
        } else if (kind < 5.5 && vfx.sunDirection.w > 0.0) {
            // Motes catch the light toward the sun (forward scattering): they show in the shafts and against the light.
            vec3 view = normalize(vWorld - vfx.eyeTime.xyz);
            float g = 0.75;
            float phase = (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * dot(view, normalize(vfx.sunDirection.xyz)), 1e-3), 1.5);
            // Lane korr: in a building's shadow a mote has only the ambient (one tap of the relight cascades; lit as
            // before without them).
            float sunlit = keyLightAt(vWorld, 1.0);
            colour *= (vfx.ambientColour.rgb * 0.6 + vfx.sunColour.rgb * vfx.sunDirection.w * min(phase * 0.12, 3.0) * sunlit);
        } else if (kind < 5.5) {
            colour *= vfx.ambientColour.rgb + vfx.skyColour.rgb;
        } else if (kind < 6.5 || (kind > 8.5 && kind < 9.5)) {
            // Blowing sand and dust devils: sunlit grains, a little brighter than the ground they leave.
            // Lit like the ground they leave (the scene's sun, sky and ambient), so they keep its tint.
            vec3 sunLight = vfx.sunColour.rgb * vfx.sunDirection.w * max(normalize(vfx.sunDirection.xyz).z, 0.2);
            // Lane worlds: thin blown sand scatters forward, so against a low sun it glows (a dark streak over the
            // sunlit dunes read as a scratch on the frame, tat_m18aa).
            vec3 view = normalize(vWorld - vfx.eyeTime.xyz);
            float g = 0.6;
            float phase = (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * dot(view, normalize(vfx.sunDirection.xyz)), 1e-3), 1.5);
            sunLight += vfx.sunColour.rgb * vfx.sunDirection.w * min(phase * 0.1, 2.0);
            // Lane korr: blown dust crossing a tomb's shadow goes dark with the ground under it (one tap of the relight
            // cascades; lit as before without them), so a streak never glows in the shade.
            sunLight *= keyLightAt(vWorld, 1.0);
            colour *= sunLight + vfx.ambientColour.rgb + vfx.skyColour.rgb * 0.5;
        }
    }

    // Soft: fade where the sprite meets what is behind it, and as it reaches the eye.
    float fragDepth = viewDepth(vWorld);
    float fade = 1.0;
    if (soft > 0.0) {
        vec2 screen = gl_FragCoord.xy / vec2(vfx.right.w, vfx.up.w);
        float d = texelFetch(sceneDepth, ivec2(gl_FragCoord.xy), 0).r;
        if (d < 1.0) {
            vec4 behind = vfx.invViewProj * vec4(screen * 2.0 - 1.0, d, 1.0);
            float sceneDepthM = viewDepth(behind.xyz / behind.w);
            float gap = sceneDepthM - fragDepth;
            // Spray hugs the wall it falls down: a short fade, or the curtain vanishes into it.
            float reach = kind > 11.5 ? min(soft, 0.06) : soft;
            fade = smoothstep(0.0, 1.0, clamp(gap / reach, 0.0, 1.0));
        }
    }
    // Nothing right at the lens: a sprite within 1.5 m of the eye (a retail bug, a spore) would fill the screen as
    // a blurred blob; it fades out from 1.5 m to 0.75 m.
    fade *= smoothstep(0.75, 1.5, fragDepth);

    if (litAmount > 0.0) {
        // A soft ball facing the eye: its normal from the corner, bulging toward the camera.
        float r2 = min(dot(corner, corner), 1.0);
        vec3 normal = normalize(corner.x * vfx.right.xyz + corner.y * vfx.up.xyz
                                - vfx.forward.xyz * sqrt(max(1.0 - 0.75 * r2, 0.08)));
        vec3 toEye = normalize(vfx.eyeTime.xyz - vWorld);
        float density = clamp(alpha, 0.0, 1.0);
        // Self-shadowing: thick parts keep the wrap's dark side; thin wisps let the light through.
        float shadowing = mix(0.35, 1.0, 1.0 - density);
        vec3 light = vfx.ambientColour.rgb + vfx.skyColour.rgb * (0.5 + 0.5 * normal.z);
        vec3 reference = vfx.ambientColour.rgb + vfx.skyColour.rgb * 0.5;
        if (vfx.sunDirection.w > 0.0) {
            vec3 sunDir = normalize(vfx.sunDirection.xyz);
            float wrap = clamp((dot(normal, sunDir) + 0.6) / 1.6, 0.0, 1.0);
            float lit = mix(wrap * wrap, wrap, shadowing);
            // Back light: the sun behind the smoke, through its thin edges (forward-scattering phase).
            float cosTheta = dot(-toEye, sunDir);
            float g = 0.55;
            float phase = (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * cosTheta, 1e-3), 1.5) / (1.0 + g) / (1.0 + g);
            float through = phase * (1.0 - density) * (0.4 + 0.6 * r2) * backlight;
            vec3 sun = vfx.sunColour.rgb * vfx.sunDirection.w;
            light += sun * (lit + through);
            reference += sun * 0.5;
        }
        int count = clamp(int(vfx.forward.w), 0, kVfxMaxLights);
        for (int i = 0; i < kVfxMaxLights && i < count; ++i) {
            vec3 toLight = vfx.lightPosition[i].xyz - vWorld;
            float radius = max(vfx.lightPosition[i].w, 0.1);
            float d2 = dot(toLight, toLight);
            float ratio = d2 / (radius * radius);
            if (ratio >= 1.0) {
                continue;
            }
            float window = (1.0 - ratio) * (1.0 - ratio);
            float wrap = clamp((dot(normal, normalize(toLight)) + 0.6) / 1.6, 0.0, 1.0);
            light += vfx.lightColour[i].rgb * window * mix(wrap * wrap, wrap, shadowing);
            reference += vfx.lightColour[i].rgb * window * 0.25;
        }
        // Retail's flat colour is the reference: the form comes from the ratio, the place's light level from a
        // gentle share of the absolute.
        vec3 shaped = light / max(reference, vec3(0.04));
        vec3 average = vfx.ambientColour.rgb + vfx.skyColour.rgb * 0.5 + vfx.sunColour.rgb * vfx.sunDirection.w * 0.5;
        float level = clamp(luminance(reference) / max(luminance(average), 0.04), 0.6, 1.6);
        vec3 factor = clamp(shaped * sqrt(level), vec3(0.3), vec3(2.2));
        colour *= mix(vec3(1.0), factor, litAmount);
    }
    if (emissive > 1.0 && (kind == kKindFire || kind == kKindSpark || pc.motion.y > 1.5)) {
        // HDR: hot cores past white into the bloom; dim embers stay as they were.
        float hot = luminance(colour);
        float gain = kind == kKindFire || kind == kKindSpark ? emissive - 1.0 : (emissive - 1.0) * 0.5;
        colour *= 1.0 + gain * hot * hot * 1.5;
    }
    alpha *= fade;
    if (pc.fogColor.w > 0.5) {
        float fog = clamp((length(vWorld - pc.eye.xyz) - pc.eye.w) / max(pc.ambient.w - pc.eye.w, 1.0), 0.0, 1.0);
        colour = mix(colour, pc.fogColor.rgb, fog);
    }
    fragColor = vec4(colour, alpha);
    writeRemasterTargets(fragColor);
}
