#version 460
// Remaster atmosphere, pass 3 of 3 (render/VulkanAtmosphere.h): on the full-resolution HDR scene target, before
// the tone map and the upscaler. In linear light: exposure, the haze (a depth-aware upsample of the half
// resolution result: scene x transmittance + scattered light), the screen-space relight of the scene light
// file's surface lights, then the grade (white balance, contrast, saturation, lift / gamma / gain). Reads a copy
// of the scene, writes the scene target; alpha is untouched.
#include "atmos_common.glsl"
#include "atmos_sky.glsl"
#include "atmos_worlds.glsl"

layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D sceneDepth;
layout(set = 0, binding = 1) uniform sampler2DShadow sunShadow;
layout(set = 0, binding = 4, rgba16f) uniform readonly image2D haze;
layout(set = 0, binding = 5, r32f) uniform readonly image2D halfDistance;
layout(set = 0, binding = 6) uniform sampler2D sceneCopy;
layout(set = 0, binding = 10) uniform sampler2D skyView;
layout(set = 0, binding = 12, rgba16f) uniform readonly image2D farTerrain;
layout(set = 0, binding = 15) uniform sampler2D clouds;
layout(set = 0, binding = 17) uniform sampler2D cloudShadow;
layout(set = 0, binding = 18) uniform sampler2D drawnDepth;

const vec3 kLuma = vec3(0.2126, 0.7152, 0.0722);

vec4 upsampledHaze(vec2 uv, float distanceHere)
{
    vec2 at = uv * atmos.extent.zw - 0.5;
    ivec2 origin = ivec2(floor(at));
    vec2 f = at - vec2(origin);
    ivec2 halfSize = ivec2(atmos.extent.zw);
    vec4 sum = vec4(0.0);
    float total = 0.0;
    vec4 closest = vec4(0.0, 0.0, 0.0, 1.0);
    float closestGap = 1e30;
    for (int i = 0; i < 4; ++i) {
        ivec2 o = ivec2(i & 1, i >> 1);
        ivec2 q = clamp(origin + o, ivec2(0), halfSize - 1);
        float d = imageLoad(halfDistance, q).r;
        vec4 v = imageLoad(haze, q);
        float gap = abs(d - distanceHere);
        float bilinear = (o.x == 1 ? f.x : 1.0 - f.x) * (o.y == 1 ? f.y : 1.0 - f.y);
        // Depth-aware: a tap on another surface (a character's edge against the far wall) counts for nothing.
        float w = bilinear * exp(-gap / (0.03 * distanceHere + 0.05));
        sum += v * w;
        total += w;
        if (gap < closestGap) {
            closestGap = gap;
            closest = v;
        }
    }
    return total > 1e-4 ? sum / total : closest;
}

float skyHash(vec3 p)
{
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.x + p.y) * p.z);
}

float skyValueNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = skyHash(vec3(i, 7.0));
    float b = skyHash(vec3(i + vec2(1.0, 0.0), 7.0));
    float c = skyHash(vec3(i + vec2(0.0, 1.0), 7.0));
    float d = skyHash(vec3(i + vec2(1.0, 1.0), 7.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

const int kSkyCloudOctaves = 5;
const float kSkyStarCells = 260.0;
const float kSkySunRadius = 0.0093;  // radians: 0.53 degrees across
const float kSkyMoonRadius = 0.0175; // drawn larger than life (2 degrees across) so it reads on screen

// The procedural sky toward `dir`: the sky-view table, the sun and moon discs, stars and clouds. Linear, on the
// scene target's scale.
vec3 proceduralSky(vec3 dir)
{
    vec3 lutDir = normalize(vec3(dir.xy, max(dir.z, 0.0)));
    vec3 colour = textureLod(skyView, skyUvAt(lutDir), 0.0).rgb;
    float aboveHorizon = smoothstep(-0.02, 0.03, dir.z);
    float night = atmos.skyParams.z;

    // Stars: one in a few hundred cells of a direction grid, twinkling, faded by the sky's own light.
    if (night > 0.0 && atmos.skyParams.y > 0.0) {
        vec3 cell = floor(dir * kSkyStarCells);
        float h = skyHash(cell);
        if (h > 0.996) {
            vec3 centre = (cell + 0.5 + (vec3(skyHash(cell + 1.7), skyHash(cell + 3.1), skyHash(cell + 5.3)) - 0.5) * 0.6);
            float d = length(dir * kSkyStarCells - centre);
            float twinkle = 0.75 + 0.25 * sin(atmos.skyParams.w * (2.0 + 6.0 * h) + h * 400.0);
            float magnitude = pow((h - 0.996) / 0.004, 3.0);
            vec3 tint = mix(vec3(0.75, 0.85, 1.0), vec3(1.0, 0.9, 0.75), skyHash(cell + 9.1));
            colour += tint * (smoothstep(0.55, 0.0, d) * magnitude * twinkle * 1.5 * night * atmos.skyParams.y)
                * smoothstep(0.0, 0.25, dir.z);
        }
    }

    // The moon: a lit sphere, its phase from the sun's real direction, with darker seas. Lane worlds: brightness 0
    // (skyMoonLight.w, "moon_key": "sky") means the sky.moons discs are the moon: no procedural disc at all.
    vec3 moonDir = atmos.skyMoon.xyz;
    float cosMoon = dot(dir, moonDir);
    if (atmos.skyMoonLight.w > 0.0 && cosMoon > cos(kSkyMoonRadius * 1.2)) {
        vec3 side = normalize(cross(moonDir, abs(moonDir.z) > 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(0.0, 0.0, 1.0)));
        vec3 upAxis = cross(side, moonDir);
        vec2 q = vec2(dot(dir, side), dot(dir, upAxis)) / kSkyMoonRadius;
        float r2 = dot(q, q);
        if (r2 < 1.0) {
            vec3 n = normalize(q.x * side + q.y * upAxis - sqrt(1.0 - r2) * moonDir);
            float sunLit = max(dot(n, atmos.skySun.xyz), 0.0);
            float seas = 0.7 + 0.3 * skyValueNoise(q * 3.0 + 11.0) * skyValueNoise(q * 7.0 + 3.0);
            float edge = smoothstep(1.0, 0.92, r2);
            vec3 moon = vec3(0.95, 0.95, 1.0) * seas * (sunLit + 0.02) * atmos.skyMoonLight.w;
            colour = mix(colour, colour * 0.3 + moon, edge * aboveHorizon);
        }
    }

    // Clouds: a drifting noise layer on a plane above the area, lit by the sky and the sun.
    float coverage = atmos.skyClouds.x;
    if (coverage > 0.0 && dir.z > 0.0) {
        vec2 p = dir.xy / (dir.z + 0.12) * 0.9;
        vec2 drift = vec2(sin(atmos.skyClouds.z), cos(atmos.skyClouds.z)) * atmos.skyClouds.y * atmos.skyParams.w;
        p += drift;
        float n = 0.0;
        float amplitude = 0.5;
        for (int i = 0; i < kSkyCloudOctaves; ++i) {
            n += skyValueNoise(p) * amplitude;
            p = p * 2.03 + vec2(1.7, 9.2);
            amplitude *= 0.5;
        }
        float threshold = mix(0.72, 0.30, coverage);
        float density = smoothstep(threshold, threshold + 0.18, n) * smoothstep(0.0, 0.15, dir.z);
        vec3 sunTint = atmos.skySunDisc.rgb / 4.0;
        float sunUp = max(atmos.skySun.z + 0.05, 0.0);
        vec3 lit = dot(colour, vec3(0.2126, 0.7152, 0.0722)) * vec3(1.3) + sunTint * (0.35 * sunUp + 0.25 * atmos.skyClouds.w)
            + vec3(0.02, 0.025, 0.04) * night;
        colour = mix(colour, lit, density * 0.85);
    }

    // The sun disc and its rim, dimmed through the atmosphere (the colour has the transmittance).
    float cosSun = dot(dir, atmos.skySun.xyz);
    float disc = smoothstep(cos(kSkySunRadius), cos(kSkySunRadius * 0.8), cosSun);
    // The scene's own sun discs (lane worlds) replace this one.
    colour += atmos.skySunDisc.rgb * disc * aboveHorizon * (atmos.keyLight.w > 0.5 ? 0.0 : 1.0);
    return colour;
}

float cloudShadowAt(vec3 world)
{
    if (atmos.worldTime.w < 0.5 || atmos.cloud2.w <= 0.0) {
        return 1.0;
    }
    vec2 uv = (world.xy - atmos.cloud3.yz) / (2.0 * atmos.cloud3.x) + 0.5;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) {
        return 1.0;
    }
    return mix(1.0, textureLod(cloudShadow, uv, 0.0).r, atmos.cloud2.w);
}

float sunShadowAt(vec3 world)
{
    if (atmos.sunDirection.w < 0.5) {
        return 1.0;
    }
    vec4 clip = atmos.sunViewProj * vec4(world, 1.0);
    vec2 suv = clip.xy * 0.5 + 0.5;
    if (any(lessThan(suv, vec2(0.0))) || any(greaterThan(suv, vec2(1.0))) || clip.z <= 0.0 || clip.z >= 1.0) {
        return 1.0;
    }
    return texture(sunShadow, vec3(suv, clip.z - atmos.shadow.y));
}

// The horizon's sky colour toward `dir` (before the exposure): the procedural sky's, else the painted sky
// measured just above the backdrop's horizon, else the sky light.
vec3 horizonSky(vec3 dir)
{
    if (atmos.skyAmbient.w > 0.5) {
        vec3 flat_ = normalize(vec3(dir.xy, 0.0) + vec3(0.0, 0.0, 0.015));
        return textureLod(skyView, skyUvAt(flat_), 0.0).rgb * atmos.skyDaylight.w;
    }
    return measure.means[3].w > 0.5 ? measure.means[3].rgb : atmos.skyAmbient.rgb;
}

vec3 surfaceNormal(vec2 uv, vec3 world)
{
    vec2 texel = 1.0 / atmos.extent.xy;
    float dx0 = texture(sceneDepth, uv - vec2(texel.x, 0.0)).r;
    float dx1 = texture(sceneDepth, uv + vec2(texel.x, 0.0)).r;
    float dy0 = texture(sceneDepth, uv - vec2(0.0, texel.y)).r;
    float dy1 = texture(sceneDepth, uv + vec2(0.0, texel.y)).r;
    vec3 px0 = atmosWorldAt(uv - vec2(texel.x, 0.0), dx0);
    vec3 px1 = atmosWorldAt(uv + vec2(texel.x, 0.0), dx1);
    vec3 py0 = atmosWorldAt(uv - vec2(0.0, texel.y), dy0);
    vec3 py1 = atmosWorldAt(uv + vec2(0.0, texel.y), dy1);
    // The smaller step on each axis, so an edge does not tilt the normal.
    vec3 ddx = abs(dx1 - texture(sceneDepth, uv).r) < abs(texture(sceneDepth, uv).r - dx0) ? px1 - world : world - px0;
    vec3 ddy = abs(dy1 - texture(sceneDepth, uv).r) < abs(texture(sceneDepth, uv).r - dy0) ? py1 - world : world - py0;
    vec3 n = normalize(cross(ddx, ddy));
    return dot(n, atmos.eye.xyz - world) < 0.0 ? -n : n;
}

// Lane worlds, the hybrid sky (sky.mode "hybrid"): the painted dome (retail's, or a texture pack's) as the far layer.
// Graded by the time of day (dimmed and warmed toward dusk), its highlights lifted into HDR, its own sun masked out
// (ours stays the only sun), our aerial blue just above the horizon, and the procedural night sky above the horizon at
// night. `ours` is the procedural sky in the same direction.
// The painted sky just outside the painted sun's mask at the same elevation, left and right of it (a sky's gradient is
// mostly vertical): the mask is filled from its rim with no disc of another sky. `fallback` where neither side is a
// painted sky pixel on screen.
vec3 hybridRimAt(vec3 rim, out bool ok)
{
    ok = false;
    vec4 clip = atmos.previousViewProj * vec4(atmos.eye.xyz + rim * 1000.0, 1.0);
    if (clip.w <= 0.0) {
        return vec3(0.0);
    }
    vec2 uv = clip.xy / clip.w * 0.5 + 0.5;
    if (any(lessThan(uv, vec2(0.002))) || any(greaterThan(uv, vec2(0.998))) || textureLod(drawnDepth, uv, 0.0).r >= 1.0
        || textureLod(sceneDepth, uv, 0.0).r < 1.0) {
        return vec3(0.0); // off screen, or something stands in front of the rim
    }
    ok = true;
    return pow(max(textureLod(sceneCopy, uv, 0.0).rgb, vec3(0.0)), vec3(kSceneGamma));
}

vec3 hybridRim(vec3 dir, vec3 fallback)
{
    vec3 centre = atmos.hybrid0.xyz;
    float cosRim = cos(acos(clamp(atmos.hybrid0.w, -1.0, 1.0)) * 1.08);
    float sinE = clamp(dir.z, -1.0, 1.0);
    float cosE = sqrt(max(1.0 - sinE * sinE, 0.0));
    float cosC = sqrt(max(1.0 - centre.z * centre.z, 0.0));
    if (cosE * cosC < 1e-4) {
        return fallback;
    }
    // The azimuth either side of the centre where the circle of this elevation leaves the mask.
    float cosD = clamp((cosRim - sinE * centre.z) / (cosE * cosC), -1.0, 1.0);
    float delta = acos(cosD);
    float azC = atan(centre.x, centre.y);
    vec3 sum = vec3(0.0);
    float n = 0.0;
    for (int side = -1; side <= 1; side += 2) {
        float az = azC + float(side) * delta;
        bool ok;
        vec3 c = hybridRimAt(vec3(sin(az) * cosE, cos(az) * cosE, sinE), ok);
        if (ok) {
            sum += c;
            n += 1.0;
        }
    }
    return n > 0.0 ? sum / n : fallback;
}

vec3 hybridSky(vec3 dir, vec3 painted, vec3 ours)
{
    float sunZ = atmos.skySun.z;
    float day = smoothstep(-0.05, 0.35, sunZ);
    vec3 dusk = mix(vec3(1.0, 0.72, 0.52), vec3(1.0), smoothstep(0.02, 0.3, sunZ));
    float mask = 0.0;
    if (atmos.hybrid0.w > 0.0) {
        float inner = cos(acos(atmos.hybrid0.w) * 0.6);
        mask = smoothstep(atmos.hybrid0.w, inner, dot(dir, atmos.hybrid0.xyz));
        if (mask > 0.0) {
            // Without a painted rim in view: ours, at the painted sky's brightness here.
            float paintedLum = dot(painted, vec3(0.2126, 0.7152, 0.0722));
            float oursLum = max(dot(ours, vec3(0.2126, 0.7152, 0.0722)), 1e-4);
            painted = mix(painted, hybridRim(dir, ours * min(paintedLum / oursLum, 1.0)), mask);
        }
    }
    vec3 graded = painted * (mix(0.06, 1.0, day) * dusk);
    float lum = dot(painted, vec3(0.2126, 0.7152, 0.0722));
    graded *= 1.0 + atmos.hybrid1.x * smoothstep(0.55, 1.0, lum) * (1.0 - mask);
    if (atmos.hybrid1.y > 0.0) {
        // Only above the horizon: the painted ground (distant mesas, the sea) stays.
        float band = smoothstep(0.0, 0.2 * atmos.hybrid1.y, dir.z) * (1.0 - smoothstep(0.0, atmos.hybrid1.y, dir.z));
        graded = mix(graded, ours, band);
    }
    return mix(graded, ours, atmos.skyParams.z * smoothstep(-0.02, 0.03, dir.z));
}

// Lane headlights: how much of source `c` (at `distance` from the eye) the scene leaves in view, from five depth taps
// around its pixel `suv` (a soft edge as it passes behind a hull or a stone). Off screen counts as seen.
float sourceVisibility(vec2 suv, float sourceDistance)
{
    vec2 texel = 1.0 / atmos.extent.xy;
    const vec2 taps[5] = vec2[5](vec2(0.0), vec2(1.5, 0.0), vec2(-1.5, 0.0), vec2(0.0, 1.5), vec2(0.0, -1.5));
    float seen = 0.0;
    for (int k = 0; k < 5; ++k) {
        vec2 tuv = suv + taps[k] * texel;
        if (any(lessThan(tuv, vec2(0.0))) || any(greaterThan(tuv, vec2(1.0)))) {
            seen += 0.2;
            continue;
        }
        float d = textureLod(sceneDepth, tuv, 0.0).r;
        float sceneDistance = d >= 1.0 ? kAtmosSkyDistance : length(atmosWorldAt(tuv, d) - atmos.eye.xyz);
        seen += sceneDistance > sourceDistance - 0.06 ? 0.2 : 0.0;
    }
    return seen;
}

// Lane headlights (SceneLight::Light::Source, docs/remaster/relight.md "Lamp sources"): what the lamps' own sources add
// to this pixel, in the scene's linear light before the exposure. Each source is a lens (a rounded rectangle on the
// plane facing its beam, or a disc facing the eye), a glare around it and an optional horizontal streak; a spot's
// glare and streak are full looking down the beam and fade to its side level past the facing angle. The lens is
// depth-tested against the scene (it sits a little proud of its housing), the glare and streak by its visibility.
vec3 lampSources(vec2 uv, vec3 dir, float distanceHere)
{
    int count = clamp(int(atmos.sourceInfo.x), 0, kAtmosMaxSources);
    if (count == 0) {
        return vec3(0.0);
    }
    vec3 eye = atmos.eye.xyz;
    // The angle one pixel spans here (anti-aliases the lens edge at any distance).
    vec3 nextDir = normalize(atmosWorldAt(uv + vec2(1.0 / atmos.extent.x, 0.0), 0.5) - eye);
    float pixelAngle = max(length(nextDir - dir), 1e-6);
    float aspect = atmos.extent.x / atmos.extent.y;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < count; ++i) {
        vec3 c = atmos.sourcePosition[i].xyz;
        vec3 axis = atmos.sourceAxis[i].xyz;
        vec3 toEye = eye - c;
        float sourceDistance = length(toEye);
        if (sourceDistance < 0.05) {
            continue;
        }
        vec3 v = toEye / sourceDistance;
        bool spot = dot(axis, axis) > 0.5;
        float onAxis = spot ? smoothstep(atmos.sourceShape[i].x, atmos.sourceShape[i].y, dot(v, axis)) : 1.0;
        float side = atmos.sourceShape[i].z;
        vec3 radiance = atmos.sourceColour[i].rgb;

        // The lens: the view ray against its plane, in front of whatever the scene drew here.
        vec3 n = spot ? axis : v;
        float facingRay = dot(dir, n);
        if (facingRay < -1e-3) {
            float t = dot(c - eye, n) / facingRay;
            if (t > 0.0 && t < distanceHere + 0.02) {
                vec3 h = eye + dir * t - c;
                vec3 right = normalize(cross(n, abs(n.z) > 0.95 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 0.0, 1.0)));
                vec3 up = cross(right, n);
                float halfW = max(atmos.sourcePosition[i].w, 1e-3);
                float halfH = max(atmos.sourceAxis[i].w, 1e-3);
                vec2 q = vec2(dot(h, right) / halfW, dot(h, up) / halfH);
                // A superellipse (a rounded rectangle), its edge one pixel soft whatever the distance.
                vec2 q2 = q * q;
                float e = sqrt(sqrt(q2.x * q2.x + q2.y * q2.y));
                float soft = clamp(t * pixelAngle / (min(halfW, halfH) * max(-facingRay, 0.2)), 0.02, 2.0);
                float lens = 1.0 - smoothstep(1.0 - soft, 1.0 + soft, e);
                // Hotter at the centre; a lens seen from the side shows its side level.
                float hot = mix(1.0, 0.45, clamp(e * e, 0.0, 1.0));
                sum += radiance * (lens * hot * mix(side, 1.0, onAxis));
            }
        }

        // The glare and the streak, only near the source on screen (both need its visibility).
        vec4 clip = atmos.sourceViewProj * vec4(c, 1.0);
        if (clip.w <= 0.05) {
            continue;
        }
        vec2 suv = clip.xy / clip.w * 0.5 + 0.5;
        float angle = acos(clamp(dot(dir, -v), -1.0, 1.0));
        float size = max(atmos.sourceShape[i].w, 1e-4);
        vec2 offset = (uv - suv) * vec2(aspect, 1.0);
        float rowPixels = abs(uv.y - suv.y) * atmos.extent.y;
        float streakStrength = atmos.sourceStreak[i].x;
        bool nearGlare = angle < size * 12.0;
        bool nearStreak = streakStrength > 0.0 && rowPixels < 12.0 && abs(offset.x) < atmos.sourceStreak[i].y * aspect;
        if (!nearGlare && !nearStreak) {
            continue;
        }
        if (any(lessThan(suv, vec2(-0.2))) || any(greaterThan(suv, vec2(1.2)))) {
            continue;
        }
        float seen = sourceVisibility(clamp(suv, vec2(0.0), vec2(1.0)), sourceDistance);
        // The glare: a tight core and a wide soft halo, much weaker off the beam (a headlight seen from the side
        // barely flares).
        float beam = onAxis * onAxis;
        float glareLevel = atmos.sourceColour[i].w * seen * mix(side * side, 1.0, beam);
        if (nearGlare && glareLevel > 0.0) {
            float x = angle / size;
            // The halo eases to nothing before the cut-off (no disc edge in a dark sky).
            float halo = 0.06 / ((1.0 + 0.1 * x * x) * (1.0 + 0.1 * x * x)) * (1.0 - smoothstep(6.0, 12.0, x));
            float glare = 0.35 * exp(-0.69 * x * x) + halo;
            sum += radiance * (glare * glareLevel);
        }
        if (nearStreak) {
            // A thin anamorphic line, a little cooler than the lamp, tapering to nothing at its length.
            float along = clamp(abs(offset.x) / max(atmos.sourceStreak[i].y * aspect, 1e-3), 0.0, 1.0);
            float across = exp(-rowPixels * rowPixels / 1.2) + 0.25 * exp(-rowPixels * rowPixels / 12.0);
            float taper = (1.0 - along) * (1.0 - along) * (1.0 - along);
            float lum = dot(radiance, kLuma);
            vec3 tint = mix(radiance, lum * vec3(0.55, 0.75, 1.0), 0.5);
            sum += tint * (0.03 * streakStrength * across * taper * seen * beam);
        }
    }
    return sum;
}

void main()
{
    vec4 copied = textureLod(sceneCopy, vUv, 0.0);
    vec3 stored = max(copied.rgb, vec3(0.0));
    float depth = textureLod(sceneDepth, vUv, 0.0).r;
    bool sky = depth >= 1.0;
    vec3 world = atmosWorldAt(vUv, sky ? 0.999999 : depth);
    float distanceHere = sky ? kAtmosSkyDistance : length(world - atmos.eye.xyz);
    int debugView = int(atmos.shadow.w);
    float moonOpen = 0.0; // lane worlds: how much of this sky pixel the day moon's face may show through (clouds, far terrain)
    bool worldsSky = atmos.keyLight.w > 0.5 || atmos.worldTime.w > 0.5 || atmos.far2.y > 0.5 || atmos.horizon1.w > 0.5
        || atmos.moonParams[0].x > 0.5;
    if (sky && (atmos.skySunDisc.w > 0.5 || worldsSky)) {
        // The sky behind, in the scene's linear light before the exposure.
        vec3 dir = normalize(world - atmos.eye.xyz);
        float drawn = textureLod(drawnDepth, vUv, 0.0).r;
        // The painted dome is drawn when the procedural sky does not replace it (VulkanAtmosphere::replacesSky:
        // retail's sky, or a horizon block that keeps the painted ground).
        bool dome = drawn < 1.0;
        vec3 painted = pow(stored, vec3(kSceneGamma));
        // Lane worlds: the painted backdrop's ground in the light of the walkable terrain.
        float ground = 0.0;
        if (atmos.horizon1.w > 0.5 && dome) {
            vec3 domePoint = atmosWorldAt(vUv, drawn);
            ground = atmos.horizon2.w > 0.5 ? worldsPaintedGround(domePoint) * worldsGroundLike(painted) : 0.0;
            painted = mix(painted, worldsMatchBackdrop(painted, horizonSky(dir)), ground);
        }
        vec3 back = painted;
        if (atmos.hybrid1.w > 0.5 && dome) {
            vec3 zenith = mix(vec3(1.0), atmos.skyZenith.rgb, sqrt(clamp(dir.z, 0.0, 1.0)));
            back = mix(hybridSky(dir, painted, proceduralSky(dir) * (zenith * atmos.skyDaylight.w)), painted, ground);
        } else if (atmos.skySunDisc.w > 0.5) {
            // The scene light file's sky replaces the area's sky dome; with a horizon block, the painted ground below
            // "keep_below" stays.
            // Lane worlds: the zenith tint, from none at the horizon to all of it straight up.
            vec3 zenith = mix(vec3(1.0), atmos.skyZenith.rgb, sqrt(clamp(dir.z, 0.0, 1.0)));
            back = mix(proceduralSky(dir) * (zenith * atmos.skyDaylight.w), painted, ground);
        }
        float openSky = (1.0 - ground) * smoothstep(-0.02, 0.01, dir.z);
        moonOpen = openSky * (dome ? 1.0 : 1.0 - clamp(copied.a, 0.0, 1.0)); // under what the scene drew over the sky
        // Lane worlds: the moons behind the sun's glare and the clouds.
        back += worldsMoons(dir, back) * openSky;
        if (atmos.keyLight.w > 0.5) {
            back += worldsSunDiscs(dir, 1.0) * openSky;
        }
        if (atmos.worldTime.w > 0.5) {
            vec4 cloud = textureLod(clouds, vUv, 0.0);
            back = mix(back, back * cloud.a + cloud.rgb, openSky);
            moonOpen *= mix(1.0, clamp(cloud.a, 0.0, 1.0), openSky);
        }
        if (atmos.far2.y > 0.5) {
            vec4 far = imageLoad(farTerrain, ivec2(gl_FragCoord.xy));
            back = mix(back, far.rgb, far.a);
            moonOpen *= 1.0 - clamp(far.a, 0.0, 1.0);
        }
        vec3 backStored = pow(max(back, vec3(0.0)), vec3(1.0 / kSceneGamma));
        if (dome) {
            stored = backStored;
        } else {
            // The scene pass left the sky rooms out and started at 0, so the target holds only what was drawn over
            // the sky (glows, smoke, sparks, leaf fringes), blended in the stored (gamma) space, and its alpha is
            // their cover: the sky goes under them, as the dome did.
            stored += (1.0 - clamp(copied.a, 0.0, 1.0)) * backStored;
        }
    } else if (!sky && atmos.skySunDisc.w > 0.5 && atmos.horizon1.w < 0.5 && atmos.hybrid1.w < 0.5
               && clamp(copied.a, 0.0, 1.0) < 1.0) {
        // Lane alpha (lane/blog), with the worlds sky: where the haze depth holds matter but the pixel is only partly
        // covered (a leaf card's edge texel over the sky; opaque batches write cover 1), the procedural sky goes under
        // the rest, or a dark outline rings every leaf against the sky. Only when the dome is not kept (no horizon
        // block), so the scene pass started at 0 there.
        vec3 dir = normalize(world - atmos.eye.xyz);
        vec3 zenith = mix(vec3(1.0), atmos.skyZenith.rgb, sqrt(clamp(dir.z, 0.0, 1.0)));
        vec3 back = proceduralSky(dir) * (zenith * atmos.skyDaylight.w);
        back += worldsMoons(dir, back) * smoothstep(-0.02, 0.01, dir.z);
        if (atmos.keyLight.w > 0.5) {
            back += worldsSunDiscs(dir, 1.0) * smoothstep(-0.02, 0.01, dir.z);
        }
        if (atmos.worldTime.w > 0.5) {
            // Lane clouds: the clouds behind a leaf's edge too, or the canopy is ringed with clear sky.
            vec4 cloud = textureLod(clouds, vUv, 0.0);
            back = mix(back, back * cloud.a + cloud.rgb, smoothstep(-0.02, 0.01, dir.z));
        }
        stored += (1.0 - clamp(copied.a, 0.0, 1.0)) * pow(max(back, vec3(0.0)), vec3(1.0 / kSceneGamma));
    }
    vec3 linear = pow(stored, vec3(kSceneGamma)) * atmos.grade0.w;
    if (!sky && atmos.worldTime.w > 0.5 && atmos.cloud2.w > 0.0) {
        // Lane worlds: cloud shadows on the sunlit ground (the haze's sun shadow map says what the sun reaches).
        vec3 n = surfaceNormal(vUv, world);
        float facing = smoothstep(0.0, 0.25, dot(n, atmos.sunDirection.xyz));
        float shade = cloudShadowAt(world);
        linear *= mix(1.0, shade, facing * sunShadowAt(world));
    }

    int lightCount = clamp(int(atmos.params.w), 0, kAtmosMaxLights);
    if (!sky && lightCount > 0) {
        // Screen-space relight for lights flagged so: lightmapped rooms take no dynamic light in Classic. The
        // surface's own colour stands in for its albedo (its chroma at a fixed reflectance).
        vec3 n = surfaceNormal(vUv, world);
        float peak = max(max(linear.r, linear.g), max(linear.b, 1e-3));
        vec3 albedo = clamp(linear / peak, 0.0, 1.0) * 0.6;
        for (int i = 0; i < kAtmosMaxLights && i < lightCount; ++i) {
            if ((int(atmos.lightColour[i].w) & 2) == 0) {
                continue;
            }
            vec3 toLight = atmos.lightPosition[i].xyz - world;
            float r = atmos.lightPosition[i].w;
            if (dot(toLight, toLight) >= r * r) {
                continue;
            }
            float lambert = max(dot(n, normalize(toLight)), 0.0);
            linear += albedo * atmosLightAt(i, toLight) * lambert;
        }
    }

    if (atmos.shadow.z > 0.5) {
        vec4 h = upsampledHaze(vUv, distanceHere);
        if (debugView == 1) {
            linear = h.rgb;
        } else if (debugView == 2) {
            linear = vec3(h.a);
        } else {
            vec3 scatter = h.rgb;
            if (atmos.shaft.x > 0.0) {
                // Lane worlds: exposure-aware, and soft-limited to a multiple of the scene's measured level.
                scatter *= atmos.grade0.w;
                float lum = dot(scatter, kLuma);
                float level = measure.means[2].w > 0.5 ? dot(measure.means[2].rgb, kLuma) : 0.18;
                float limit = atmos.shaft.x * max(level, 0.02) * atmos.grade0.w;
                if (lum > 1e-5) {
                    scatter *= limit * (1.0 - exp(-lum / limit)) / lum;
                }
            }
            linear = linear * h.a + scatter;
        }
    }
    if (debugView == 0) {
        // Lane headlights: the lamps' lenses, glare and streaks, over the haze (the beam already in it starts at them).
        linear += lampSources(vUv, normalize(world - atmos.eye.xyz), distanceHere) * atmos.grade0.w;
    }
    if (moonOpen > 0.0 && atmos.skyDaylight.x > 0.0 && debugView == 0) {
        // Lane worlds: the moons' full face by day, over the haze's glare (worldsDayMoonFace).
        linear = worldsDayMoonFace(normalize(world - atmos.eye.xyz), linear, moonOpen);
    }
    if (debugView == 3) {
        // The sun shadow map at the surface: white lit, black shadowed, red outside its coverage.
        vec4 clip = atmos.sunViewProj * vec4(world, 1.0);
        vec2 suv = clip.xy * 0.5 + 0.5;
        bool inside = all(greaterThanEqual(suv, vec2(0.0))) && all(lessThanEqual(suv, vec2(1.0))) && clip.z > 0.0
            && clip.z < 1.0;
        linear = inside ? vec3(texture(sunShadow, vec3(suv, clip.z - atmos.shadow.y))) : vec3(1.0, 0.0, 0.0);
    }

    if (atmos.grade3.w > 0.5) {
        linear *= atmos.grade3.rgb;
        float luma = dot(linear, kLuma);
        // Contrast around mid grey, in log space.
        if (atmos.grade2.w != 1.0 && luma > 0.0) {
            float graded = 0.18 * pow(luma / 0.18, atmos.grade2.w);
            linear *= graded / luma;
            luma = graded;
        }
        linear = max(mix(vec3(luma), linear, atmos.grade1.w), vec3(0.0));
        // Gain scales and gamma bends the middle, in linear light.
        linear = pow(max(linear * atmos.grade2.rgb, vec3(0.0)), atmos.grade1.rgb);
    }
    vec3 encoded = pow(max(linear, vec3(0.0)), vec3(1.0 / kSceneGamma));
    if (atmos.grade3.w > 0.5) {
        // Lift raises the blacks on the display-referred value (as a grading tool's lift does): lift 0.01 puts black at
        // 1 % of the display range. In linear light the 2.2 encoding would have raised it to 12 %.
        encoded += atmos.grade0.rgb * (1.0 - min(encoded, vec3(1.0)));
    }
    outColour = vec4(encoded, 1.0);
}
