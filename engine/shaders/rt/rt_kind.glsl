// The G-buffer's surface kind (gbuffer.frag outNormal.w): 1 lightmapped, 0.5 dynamically lit, 0.25 unlit or
// glowing (no AO, GI or emissive light), 0 no surface. kKindNoAo added to a lit kind: a card the rays do not see
// (grass), which takes GI and emissive light but no AO.
const float kKindNoAo = 0.125;
bool kindTakesAo(float kind) { return kind >= 0.3 && abs(fract(kind * 4.0) - 0.5) > 0.25; }
