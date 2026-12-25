// The one root signature of the program. ke-gpu/src/command.rs numbers its slots.
//
//   b0  push constants, 64 bytes, set per draw or dispatch
//   b1  frame constants
//   b2  pass constants
//
// Everything else is reached by index: ResourceDescriptorHeap[i] and SamplerDescriptorHeap[i].
#ifndef KE_ROOT_HLSLI
#define KE_ROOT_HLSLI

#define KE_ROOT                                                                                                        \
    "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED | DENY_VERTEX_SHADER_ROOT_ACCESS | "  \
    "DENY_HULL_SHADER_ROOT_ACCESS | DENY_DOMAIN_SHADER_ROOT_ACCESS | DENY_GEOMETRY_SHADER_ROOT_ACCESS),"               \
    "RootConstants(num32BitConstants = 16, b0),"                                                                       \
    "CBV(b1),"                                                                                                         \
    "CBV(b2)"

#endif
