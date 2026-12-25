// Writes every member of its constants into a buffer, one after the other.
struct Inner { float a; float b; };
struct Constants {
    float2 size;
    float3 tint;
    float after_tint;
    Inner inner;
    uint after_struct;
    float4 rows[2];
    float4x4 transform;
    bool flag;
    uint output;
};
ConstantBuffer<Constants> constants : register(b2);

[numthreads(1, 1, 1)]
void main()
{
    RWByteAddressBuffer output = ResourceDescriptorHeap[constants.output];
    output.Store(0, constants.size);
    output.Store(8, constants.tint);
    output.Store(20, constants.after_tint);
    output.Store(24, constants.inner.a);
    output.Store(28, constants.inner.b);
    output.Store(32, float(constants.after_struct));
    output.Store(36, constants.rows[1]);
    // The matrix moves the point (1, 2, 3).
    output.Store(52, mul(constants.transform, float4(1, 2, 3, 1)).xyz);
    output.Store(64, constants.flag ? 1.0 : 0.0);
}
