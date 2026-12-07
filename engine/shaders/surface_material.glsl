// Remaster surface materials (docs/remaster/materials.md): one record per scene texture, built on the CPU
// by kotor/SurfaceMaterial.cpp from retail data (TXI, MDL, walkmesh surfacemat.2da) and the user's
// overrides. Indexed by the scene texture index (TextureBatch::texture = GeomRecord.texture = the
// bindless textures[] index). Struct mirror: kotor::GpuSurfaceMaterial (32 bytes, std430).
//
// Where shaders find the table:
//   raster (scene_rm.frag, and any shader on the remaster pipeline layout): set 4 binding 1, the
//     SurfaceMaterials buffer below; this draw's entry is pc.motion.w (the batch's texture index).
//   ray / path tracing (rt/*): GeomRecord's last eight bytes (pad0, pad1 in rt_common.glsl) hold the
//     buffer's device address (0 when the table is absent). With GL_EXT_buffer_reference and
//     GL_EXT_buffer_reference_uvec2 enabled, #define SURFACE_TABLE_REFERENCE before the include, then
//     SurfaceTable(uvec2(record.pad0, record.pad1)).surfaceRecords[record.texture] (check the address is not
//     0 and the index is below surfaceHeader.x; past it use record 0).

#ifndef SURFACE_MATERIAL_GLSL
#define SURFACE_MATERIAL_GLSL

// SurfaceMaterial.kind (kotor::SurfaceClass).
const uint kSurfUnknown = 0u;
const uint kSurfMetal = 1u;
const uint kSurfWater = 2u;
const uint kSurfGlass = 3u;
const uint kSurfPolished = 4u;
const uint kSurfStone = 5u;
const uint kSurfWood = 6u;
const uint kSurfFabric = 7u;
const uint kSurfSkin = 8u;
const uint kSurfFoliage = 9u;
const uint kSurfEmissive = 10u;
const uint kSurfSky = 11u;

// SurfaceMaterial.flags (kotor::kSurface*).
const uint kSurfEnvMasked = 1u;  // retail env map at weight 1 - texel alpha (0046ff70, combiner 0x13 of 0042e600)
const uint kSurfEnvOnly = 2u;    // retail env map alone at envWeight (wateralpha, 00470860)
const uint kSurfWaterProc = 4u;  // TXI proceduretype water
const uint kSurfAdditive = 8u;   // TXI blending additive
const uint kSurfBump = 16u;      // TXI bump map
const uint kSurfOverride = 32u;  // set by the user's override file
const uint kSurfSelfLit = 64u;   // MDL self-illumination at 0.5 or more (drawn full bright, not always a light)
// Emission also needs a saturated texel (screens: not their grey housing). A define: no constant in modules
// that never read it.
#define kSurfEmitChroma 128u

struct SurfaceMaterial {
    uint kind;        // kSurf*
    uint flags;       // kSurfEnv* ...
    float roughness;  // perceptual roughness 0..1
    float metalness;  // 0 dielectric, 1 metal (F0 = albedo)
    float f0;         // dielectric reflectance at normal incidence
    float envWeight;  // kSurfEnvOnly: the retail reflectance (wateralpha); else 0
    uint source;      // kotor::SurfaceSource (debug)
    uint pad;         // emission, half floats: x the emissive strength (0: none), y the luminance threshold
                      // (named pad as before, so modules that never read it stay byte-identical)
};

// The buffer: a header, then one record per scene texture. header.x records, header.y 1 = debug view.
#define SURFACE_TABLE_BODY \
    uvec4 surfaceHeader;   \
    SurfaceMaterial surfaceRecords[]

#ifdef SURFACE_TABLE_REFERENCE
layout(buffer_reference, std430, buffer_reference_align = 16) readonly buffer SurfaceTable { SURFACE_TABLE_BODY; };
#endif

// Remaster emission (docs/remaster/materials.md "Emission"), linear light: the texel's linear colour x strength
// where its luminance (display encoded, as stored) passes the threshold, a soft step 0.15 wide; with
// kSurfEmitChroma only saturated texels (a screen's face, not its housing). `texel` is the display-encoded rgb.
float surfaceEmissionMask(uint flags, vec2 strengthThreshold, vec3 texel)
{
    float luminance = dot(texel, vec3(0.2126, 0.7152, 0.0722));
    float mask = smoothstep(strengthThreshold.y, strengthThreshold.y + 0.15, luminance);
    if ((flags & kSurfEmitChroma) != 0u) {
        float high = max(texel.r, max(texel.g, texel.b));
        float low = min(texel.r, min(texel.g, texel.b));
        mask *= smoothstep(0.35, 0.6, (high - low) / max(high, 1e-3));
    }
    return mask;
}

vec3 surfaceEmission(SurfaceMaterial m, vec3 texel)
{
    vec2 st = unpackHalf2x16(m.pad);
    if (!(st.x > 0.0)) {
        return vec3(0.0);
    }
    return pow(max(texel, vec3(0.0)), vec3(2.2)) * (st.x * surfaceEmissionMask(m.flags, st, texel));
}

// The debug view's colour per class (kotor::surfaceDebugColour).
vec3 surfaceDebugColour(uint kind)
{
    const vec3 colours[12] = vec3[12](vec3(1.0, 0.0, 0.0), vec3(0.75, 0.75, 0.85), vec3(0.0, 0.35, 1.0),
                                      vec3(0.0, 1.0, 1.0), vec3(1.0, 0.0, 1.0), vec3(0.55, 0.4, 0.25),
                                      vec3(0.9, 0.5, 0.0), vec3(0.6, 0.0, 0.9), vec3(1.0, 0.75, 0.6),
                                      vec3(0.0, 0.8, 0.0), vec3(1.0, 1.0, 0.0), vec3(0.55, 0.8, 1.0));
    return colours[min(kind, 11u)];
}

#endif
