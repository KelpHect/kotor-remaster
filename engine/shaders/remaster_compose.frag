#version 450

// Remaster frame compose (docs/remaster/frame.md): the render-resolution scene colour to the output
// image when no temporal upscaler ran (or a frame input, for tests). Drawn with effect.vert.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 fragColor;

layout(set = 0, binding = 0) uniform sampler2D sceneColour; // the HDR scene target (or the upscaler's output)
layout(set = 0, binding = 1) uniform sampler2D motion;      // RG16F, UV units
layout(set = 0, binding = 2) uniform sampler2D reactive;    // R8
layout(set = 0, binding = 3) uniform sampler2D depth;       // the depth aspect

layout(push_constant) uniform Compose {
    vec4 source;  // xy: source size in texels, z: 1 = texel-exact copy (same size), 0 = bilinear
    vec4 view;    // x: 0 frame, 1 motion vectors, 2 reactive, 3 depth
} pc;

void main() {
    int view = int(pc.view.x + 0.5);
    if (view == 1) {
        vec2 mv = texture(motion, vUv).xy * pc.source.xy; // pixels
        // Signs only where the motion is real (> 1/20 pixel); below that it is float noise.
        bool moving = max(abs(mv.x), abs(mv.y)) > 0.05;
        fragColor = vec4(clamp(abs(mv) / 8.0, 0.0, 1.0),
                         moving ? (mv.x < 0.0 ? 0.5 : 0.0) + (mv.y < 0.0 ? 0.25 : 0.0) : 0.0, 1.0);
        return;
    }
    if (view == 2) {
        fragColor = vec4(vec3(texture(reactive, vUv).r), 1.0);
        return;
    }
    if (view == 3) {
        float d = texture(depth, vUv).r;
        fragColor = vec4(vec3(pow(1.0 - d, 0.25)), 1.0);
        return;
    }
    vec4 c = pc.source.z > 0.5 ? texelFetch(sceneColour, ivec2(gl_FragCoord.xy), 0) : texture(sceneColour, vUv);
    fragColor = vec4(clamp(c.rgb, 0.0, 1.0), 1.0);
}
