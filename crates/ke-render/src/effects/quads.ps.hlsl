// The colour of a quad in Classic, and fog.
#include "effects/quads.hlsli"
#include "scene/view.hlsli"

float4 main(Vertex vertex) : SV_Target
{
    float4 color = color_of(vertex);
    if ((push.flags & HAS_FOG) != 0) {
        const float distance = dot(vertex.world - view.eye, view.forward);
        color.rgb = lerp(color.rgb, view.fog_color, saturate((distance - view.fog_near) * view.fog_density));
    }
    return mixed(color);
}
