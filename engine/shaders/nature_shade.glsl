// Remaster vegetation, lane nature (docs/remaster/nature.md): the foliage and grass light terms, for the scene
// fragment shaders built with NATURE (scene_relight_nature.frag, scene_rm_nature.frag, rt/scene_rt.frag
// RM_TRACED + NATURE). Each shader calls these at one small hook; without NATURE nothing here is compiled.
//
// Needs, from the including shader: vNature (location 8, from scene_nature.vert: x the nature class, 3 a grass
// blade; y the blade's height fraction), the frame block with NATURE_FRAME_FIELDS, pc.eye, sceneTexture; and
// for natureRelight the relight set (relight.glsl).

// A grass blade's alpha where its texture is magnified (a blade close to the eye): the mean of four bilinear taps
// on a rotated grid about 0.4 texel out, a wider and smoother filter, so the cutout follows rounded stems instead
// of the texel staircase of one bilinear tap. Farther (minified) blades and other surfaces keep their alpha.
float natureGrassAlpha(float alpha, vec2 uv)
{
    vec2 size = vec2(textureSize(sceneTexture, 0));
    vec2 footprint = fwidth(uv) * size; // texels per pixel (computed by every lane: derivatives stay defined)
    float magnified = 1.0 - smoothstep(0.4, 0.9, max(footprint.x, footprint.y));
    if (vNature.x < 2.5 || magnified <= 0.0) {
        return alpha;
    }
    vec2 t = 1.0 / size;
    const vec2 kTaps[4] = vec2[4](vec2(0.4, 0.15), vec2(-0.15, 0.4), vec2(-0.4, -0.15), vec2(0.15, -0.4));
    float soft = 0.0;
    for (int i = 0; i < 4; ++i) {
        soft += 0.25 * textureLod(sceneTexture, uv + kTaps[i] * t, 0.0).a;
    }
    return mix(alpha, soft, magnified);
}

// A grass blade's texel: the ground's colour toward the root (the texture's mean, a little greyer and darker: the
// earth between the stems) and a soft occlusion at the root. Other surfaces keep their texel. Display-referred.
vec3 natureGrassTexel(vec3 texel, vec2 uv)
{
    if (vNature.x < 2.5) {
        return texel;
    }
    float tip = clamp(vNature.y, 0.0, 1.0);
    vec3 mean = textureLod(sceneTexture, uv, 12.0).rgb;
    float grey = dot(mean, vec3(0.299, 0.587, 0.114));
    vec3 ground = mix(vec3(grey), mean, 0.8) * 0.85;
    float blend = frame.natureGrass.z > 0.0 ? 1.0 - smoothstep(0.0, frame.natureGrass.z, tip) : 0.0;
    vec3 colour = mix(texel, ground, blend * 0.5);
    if (frame.natureLight.z > 0.0) {
        // Flowers (grass.flowers, flower_hue): the texture's own pink-purple florets take the flowers' hue, and a
        // flowering blade's stems carry spikes of florets over their top third (lavender), mottled by the texel.
        float h = frame.natureLight.w * 6.0;
        vec3 hue = clamp(vec3(abs(h - 3.0) - 1.0, 2.0 - abs(h - 2.0), 2.0 - abs(h - 4.0)), 0.0, 1.0);
        vec3 flowerColour = mix(vec3(1.0), hue, 0.5) * 0.8;
        float luma = dot(colour, vec3(0.299, 0.587, 0.114));
        float floret = clamp((min(texel.r, texel.b) - texel.g) * 6.0, 0.0, 1.0);
        float spike = vNature.x > 3.5 ? smoothstep(0.62, 0.8, tip) : 0.0;
        float lit = clamp(luma / max(dot(mean, vec3(0.299, 0.587, 0.114)), 0.05), 0.5, 1.4);
        colour = mix(colour, flowerColour * lit, max(floret, spike));
    }
    return colour * mix(1.0 - frame.natureGrass.w, 1.0, smoothstep(0.0, 0.45, tip));
}

// How much of the key light passes through a leaf or blade toward the eye: some through any lit leaf seen from
// its dark side, most when looking toward the sun (forward scattering). Blades stand across the light: half.
float natureThrough(vec3 world, vec3 normal, vec3 toLight)
{
    vec3 toEye = normalize(pc.eye.xyz - world);
    float forward = pow(clamp(dot(-toEye, toLight), 0.0, 1.0), 4.0);
    float through = vNature.x > 2.5 ? 0.5 : clamp(-dot(normal, toLight), 0.0, 1.0);
    return frame.natureLight.x * (0.3 * through + forward * (0.4 + 0.6 * through));
}

// The Classic-style paths (scene_rm, the ray tracing scene): the sun through the foliage, display-referred, scaled
// by `visible` (the baked light's share: retail's lightmaps hold the sun's shadows).
vec3 natureTranslucency(vec3 world, vec3 normal, vec3 texel, float visible)
{
    if (vNature.x < 0.5 || frame.natureSun.w < 0.5 || frame.natureLight.x <= 0.0) {
        return vec3(0.0);
    }
    return texel * frame.natureSunColour.rgb * (natureThrough(world, normal, frame.natureSun.xyz) * visible);
}

#ifdef RELIGHT
// Grass and leaves are matte: a blade fully rough with no specular at all (relight.glsl gNatureSpecular: a ground
// normal seen at a grazing angle would shine), other foliage at least the material table's foliage roughness.
void natureRough(inout float roughness, inout float metalness)
{
    if (vNature.x > 2.5) {
        roughness = 1.0;
        metalness = 0.0;
        gNatureSpecular = 0.0;
        gRelightThin = 0.0; // a blade is shaded with the ground's normal, not as a two-sided card
    } else if (vNature.x > 0.5) {
        roughness = max(roughness, 0.9);
        metalness = 0.0;
    }
}

// The relight path (linear light): the key light through the foliage, with the shadow on the side it enters, and
// a soft sheen (a wide highlight and a little grazing fuzz) on the lit side of leaves.
vec3 natureRelight(vec3 world, vec3 normal, vec3 albedo, vec2 pixel)
{
    if (vNature.x < 0.5 || rl.keyDirection.w < 0.5) {
        return vec3(0.0);
    }
    vec3 l = rl.keyDirection.xyz;
    bool blade = vNature.x > 2.5;
    vec3 entry = blade ? normal : -normal;
    float shadow = relightShadowAt(world, entry, max(dot(entry, l), 0.0), pixel);
    vec3 radiance = albedo * rl.keyRadiance.rgb * (natureThrough(world, normal, l) * shadow);
    if (!blade && frame.natureLight.y > 0.0) { // leaves only: a blade has no sheen
        vec3 v = normalize(pc.eye.xyz - world);
        float nl = max(dot(normal, l), 0.0);
        float soft = pow(max(dot(normal, normalize(l + v)), 0.0), 12.0);
        float rim = pow(1.0 - max(dot(normal, v), 0.0), 3.0);
        radiance += rl.keyRadiance.rgb * (shadow * nl * frame.natureLight.y * (0.3 * soft + 0.15 * rim));
    }
    return radiance;
}
#endif
