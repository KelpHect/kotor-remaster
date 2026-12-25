// Adds the light of a triangle of the net to the ground.
float4 main(float4 position : SV_Position, nointerpolation float light : LIGHT) : SV_Target0
{
    return float4(light, 0, 0, 0);
}
