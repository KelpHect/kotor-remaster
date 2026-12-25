// A rectangle at some depth.
struct Push { float2 from; float2 to; float depth; };
ConstantBuffer<Push> push : register(b0);

struct Vertex { float4 position : SV_Position; };

[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void main(out vertices Vertex vertices[4], out indices uint3 triangles[2])
{
    SetMeshOutputCounts(4, 2);
    for (uint i = 0; i < 4; ++i) {
        vertices[i].position = float4(lerp(push.from, push.to, float2(i & 1, i >> 1)), push.depth, 1);
    }
    triangles[0] = uint3(0, 1, 2);
    triangles[1] = uint3(2, 1, 3);
}
