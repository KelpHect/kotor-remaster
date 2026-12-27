// The GPU scene as shaders see it. The structs have the same members as those in src/scene/*.rs.
#ifndef KE_SCENE_HLSLI
#define KE_SCENE_HLSLI

#include "scene/kinds.hlsli"

static const uint NONE = 0xffffffff;

// What every pass of a frame finds: where the tables are. `FrameConstants` in scene.rs.
struct Frame {
    uint parts;
    uint meshes;
    uint materials;
    uint lights;
    float seconds;
    uint looks;
    // The vertices that don't stay with their node: `MovedVertex` in vertex.hlsli, of this frame and the last one.
    uint moved;
    uint moved_before;
};
ConstantBuffer<Frame> frame : register(b1);

// Triangles with one material somewhere in the world. `PartRow` in figure.rs.
struct Part {
    // From the space of the mesh to the world, as three rows, now and in the last frame.
    float4 world[3];
    float4 world_before[3];
    // The light it gives off, and how solid it is.
    float3 glow;
    float alpha;
    // What its colour under lamps is multiplied with.
    float3 tint;
    uint flags;
    uint mesh;
    uint material;
    uint lights;
    // Its first vertex among those that were moved, or NONE.
    uint moved;
    // Around all of it in the world: middle and radius.
    float4 sphere;
};

// The fog of the area doesn't cover it.
static const uint PART_NO_FOG = 1;
// It takes all the ambient light, whatever its material says.
static const uint PART_PLAIN = 2;
// Its moved vertices of the last frame are still there.
static const uint PART_HAS_PAST = 4;
// It is a shield: its surface lies a little outside of where the model has it.
static const uint PART_SHELL = 8;

// The triangles. `MeshRow` in models.rs; ke-assets describes the data.
struct Mesh {
    uint geometry;
    // Where the parts lie in there, in bytes, or NONE.
    uint positions;
    uint surfaces;
    uint lightmap;
    uint tangents;
    // Which bones pull at a vertex, and how much. Of cloth, how hard its spring holds it.
    uint pulls;
    uint meshlets;
    uint triangles;
    // Around the vertices at rest: middle and radius.
    float4 sphere;
};

struct Meshlet {
    float4 sphere;
    uint cone;
    uint first_vertex;
    uint first_triangle;
    uint counts;

    uint vertex_count() { return counts & 0xff; }
    uint triangle_count() { return counts >> 8 & 0xff; }
};

// How a surface looks. `MaterialRow` in materials.rs.
struct Material {
    uint texture;
    uint texture_sampler;
    uint lightmap;
    uint lightmap_sampler;
    uint environment;
    uint environment_sampler;
    uint bump;
    uint bump_sampler;
    float3 diffuse;
    float alpha_limit;
    float3 ambient;
    uint flags;
    float2 scroll;
    // The colour of the highlights of a bump map.
    float3 specular;
    // How much of the background water hides. Water shows nothing but what it reflects; 1 is for everything else.
    float water;
    uint look;
};

// Shines at its full colour, whatever the light.
static const uint MATERIAL_DECAL = 1;
// Is added to what is behind it.
static const uint MATERIAL_ADDS = 2;
// Hides what is behind it, whatever its alpha.
static const uint MATERIAL_SOLID = 4;
// Both sides are drawn.
static const uint MATERIAL_TWO_SIDED = 8;
// Its environment is a picture of a ball in which everything is reflected, not a cube.
static const uint MATERIAL_BALL = 16;
// It has holes where the alpha of its texture is low. For the Remaster.
static const uint MATERIAL_HOLES = 1 << 17;
// Its texture moves over it or changes. For the Remaster.
static const uint MATERIAL_CHANGES = 1 << 18;

// What a surface is made of, for the Remaster. `LookRow` in surfaces.rs.
struct Look {
    float roughness;
    // The same of the parts that mirror something in the original.
    float shiny_roughness;
    float metalness;
    float shiny_metalness;
    // The share of light that it mirrors from the front, unless it is metal.
    float mirrored;
    // The light that it gives off where its texture is brighter than `glow_from`.
    float glow;
    float glow_from;
    uint kind;
};

// Flags above the number.
static const uint LOOK_KIND = 0xff;
static const uint LOOK_GLOWS_IN_COLOR = 1 << 8;

// The lamps that shine on one object. `LightsRow` in lamps.rs.
struct Lamp {
    float3 position;
    // It fades with this times the square of the distance.
    float quadratic;
    float3 color;
    uint flags;
};
// It shines on all sides of a surface alike.
static const uint LAMP_AMBIENT = 1;
// It came into the area and is near, such as the blade of a lightsaber. The Remaster lets it shine on everything.
static const uint LAMP_CAME = 2;

struct Lights {
    float3 ambient;
    uint count;
    Lamp lamps[3];
};

template<typename T>
T load_row(uint table, uint row)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[table];
    return rows.Load<T>(row * sizeof(T));
}

// The row of the solid parts of rooms, which no lamp shines on: `Stock::ROOM_LIGHTS` in scene.rs.
static const uint ROOM_LIGHTS = 0;

Part load_part(uint row) { return load_row<Part>(frame.parts, row); }
Mesh load_mesh(uint row) { return load_row<Mesh>(frame.meshes, row); }
Material load_material(uint row) { return load_row<Material>(frame.materials, row); }
Lights load_lights(uint row) { return load_row<Lights>(frame.lights, row); }
Look load_look(uint row) { return load_row<Look>(frame.looks, row); }

float3 transform_point(float4 rows[3], float3 at)
{
    const float4 v = float4(at, 1);
    return float3(dot(rows[0], v), dot(rows[1], v), dot(rows[2], v));
}

float3 transform_direction(float4 rows[3], float3 way)
{
    return float3(dot(rows[0].xyz, way), dot(rows[1].xyz, way), dot(rows[2].xyz, way));
}

// How much the space grows, at most.
float scale_of(float4 rows[3])
{
    const float3 x = float3(rows[0].x, rows[1].x, rows[2].x);
    const float3 y = float3(rows[0].y, rows[1].y, rows[2].y);
    const float3 z = float3(rows[0].z, rows[1].z, rows[2].z);
    return sqrt(max(dot(x, x), max(dot(y, y), dot(z, z))));
}

// Stands for a direction without a length. Some in the games' files have none.
static const uint NO_DIRECTION = 0x80008000;

// A direction in 32 bits: an octahedron folded onto a square.
float3 unpack_direction(uint bits)
{
    if (bits == NO_DIRECTION) {
        return 0;
    }
    const float2 square = float2(int(bits << 16) >> 16, int(bits) >> 16) / 32767.0;
    float3 way = float3(square, 1 - abs(square.x) - abs(square.y));
    const float fold = max(-way.z, 0);
    way.xy -= select(way.xy >= 0, fold, -fold);
    return normalize(way);
}

// It needs no certain length.
uint direction_bits(float3 way)
{
    const float size = abs(way.x) + abs(way.y) + abs(way.z);
    if (!(size > 0)) {
        return NO_DIRECTION;
    }
    way /= size;
    const float2 square = way.z >= 0 ? way.xy : (1 - abs(way.yx)) * select(way.xy >= 0, 1.0, -1.0);
    const int2 steps = int2(round(square * 32767));
    return (uint(steps.x) & 0xffff) | (uint(steps.y) << 16);
}

#endif
