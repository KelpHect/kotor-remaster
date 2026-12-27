// Darkness where something throws a shadow, when each pixel has several samples.
#include "classic/shadow.hlsli"

float4 main(Corner corner) : SV_Target
{
    Texture2DMS<float> counts = ResourceDescriptorHeap[push.counts];
    uint2 size;
    uint samples;
    counts.GetDimensions(size.x, size.y, samples);
    uint dark = 0;
    for (uint number = 0; number < samples; ++number) {
        dark += counts.Load(uint2(corner.position.xy), number) < 0.5 ? 0 : 1;
    }
    return darken(corner, float(dark) / samples);
}
