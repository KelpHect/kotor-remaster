// Draws numbers made from a source.
#include "test_mix.hlsli"

uint main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    return from_source(uint2(position.xy));
}
