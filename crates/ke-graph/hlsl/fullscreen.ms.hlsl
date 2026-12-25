// One triangle that covers the whole target. Its uv run from 0 at the top left to 1 at the bottom right.
struct Vertex { float4 position : SV_Position; float2 uv : UV; };

[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void main(out vertices Vertex vertices[3], out indices uint3 triangles[1])
{
    SetMeshOutputCounts(3, 1);
    for (uint i = 0; i < 3; ++i) {
        const float2 uv = float2(i & 1, i >> 1) * 2;
        vertices[i].position = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
        vertices[i].uv = uv;
    }
    triangles[0] = uint3(0, 2, 1);
}
