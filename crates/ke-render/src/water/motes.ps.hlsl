// A soft dot of light.
float4 main(float4 position : SV_Position, float2 corner : CORNER, float3 light : LIGHT) : SV_Target0
{
    const float round = saturate(1 - dot(corner, corner));
    return float4(light * round * round, 0);
}
