#version 460
// Path tracing / caustics composite (VulkanPathTracer::composite), inside the resumed scene pass before the
// blended surfaces: blend ONE, ONE_MINUS_SRC_ALPHA on the HDR colour only. pt_output.comp wrote alpha 1
// where the path tracer replaces the raster colour, alpha 0 where it keeps (or, with caustics alone, adds to) it.

layout(set = 0, binding = 0) uniform sampler2D ptColour;

layout(location = 0) out vec4 outColour;

void main()
{
    outColour = texelFetch(ptColour, ivec2(gl_FragCoord.xy), 0);
}
