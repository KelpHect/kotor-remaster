// Remaster vegetation, lane nature (docs/remaster/nature.md): the foliage and grass light terms, for the scene
// fragment shaders built with NATURE (scene_relight_nature.frag, scene_rm_nature.frag, rt/scene_rt.frag
// RM_TRACED + NATURE). Each shader calls these at one small hook; without NATURE nothing here is compiled.
//
// Needs, from the including shader: vNature (location 8, from scene_nature.vert: x the nature class, 3 a grass
// blade; y the blade's height fraction), the frame block with NATURE_FRAME_FIELDS, pc.eye, sceneTexture; and
// for natureRelight the relight set (relight.glsl).

// A grass blade's texel: the ground's colour toward the root (the texture's mean, darker and greyer: the earth
// between the stems) and occlusion at the root. Other surfaces keep their texel. Display-referred.
vec3 natureGrassTexel(vec3 texel, vec2 uv)
{
    if (vNature.x < 2.5) {
        return texel;
    }
    float tip = clamp(vNature.y, 0.0, 1.0);
    vec3 mean = textureLod(sceneTexture, uv, 12.0).rgb;
    float grey = dot(mean, vec3(0.299, 0.587, 0.114));
    vec3 ground = mix(vec3(grey), mean, 0.6) * 0.6;
    float blend = frame.natureGrass.z > 0.0 ? 1.0 - smoothstep(0.0, frame.natureGrass.z, tip) : 0.0;
    vec3 colour = mix(texel, ground, blend * 0.7);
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
    if (!blade && frame.natureLight.y > 0.0) {
        vec3 v = normalize(pc.eye.xyz - world);
        float nl = max(dot(normal, l), 0.0);
        float soft = pow(max(dot(normal, normalize(l + v)), 0.0), 12.0);
        float rim = pow(1.0 - max(dot(normal, v), 0.0), 3.0);
        radiance += rl.keyRadiance.rgb * (shadow * nl * frame.natureLight.y * (0.3 * soft + 0.15 * rim));
    }
    return radiance;
}
#endif
