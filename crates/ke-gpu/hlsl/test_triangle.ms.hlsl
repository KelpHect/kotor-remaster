// One triangle that covers the lower left half of the screen, at a depth given by the pass constants.
struct Pass { float depth; };
ConstantBuffer<Pass> pass : register(b2);

struct Vertex { float4 position : SV_Position; float2 uv : UV; };

[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void main(out vertices Vertex vertices[3], out indices uint3 triangles[1])
{
    SetMeshOutputCounts(3, 1);
    const float2 corners[3] = { float2(-1, 1), float2(-1, -1), float2(1, -1) };
    for (uint i = 0; i < 3; ++i) {
        vertices[i].position = float4(corners[i], pass.depth, 1);
        vertices[i].uv = corners[i] * float2(0.5, -0.5) + 0.5;
    }
    triangles[0] = uint3(0, 1, 2);
}
