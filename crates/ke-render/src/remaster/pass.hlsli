// What the passes of the Remaster frame find in b2 when they need nothing else: `PassConstants` in remaster.rs.
#ifndef KE_PASS_HLSLI
#define KE_PASS_HLSLI

#include "remaster/light.hlsli"

struct PassConstants {
    View view;
    Light light;
};
ConstantBuffer<PassConstants> pass : register(b2);

#endif
