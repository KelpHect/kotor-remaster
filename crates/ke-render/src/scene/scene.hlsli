// The GPU scene as shaders see it. The structs have the same members as those in src/scene/*.rs.
#ifndef KE_SCENE_HLSLI
#define KE_SCENE_HLSLI

static const uint NONE = 0xffffffff;

// What every pass of a frame finds: where the tables are. `FrameConstants` in scene.rs.
struct Frame {
    uint parts;
    uint meshes;
    uint materials;
    uint lights;
    float seconds;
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
};

// The fog of the area doesn't cover it.
static const uint PART_NO_FOG = 1;
// It takes all the ambient light, whatever its material says.
static const uint PART_PLAIN = 2;

// The triangles. `MeshRow` in models.rs; ke-assets describes the data.
struct Mesh {
    uint geometry;
    // Where the parts lie in there, in bytes, or NONE.
    uint positions;
    uint surfaces;
    uint lightmap;
    uint tangents;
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

// The lamps that shine on one object. `LightsRow` in lamps.rs.
struct Lamp {
    float3 position;
    // It fades with this times the square of the distance.
    float quadratic;
    float3 color;
    // Whether it shines on all sides of a surface alike.
    float is_ambient;
};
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

Part load_part(uint row) { return load_row<Part>(frame.parts, row); }
Mesh load_mesh(uint row) { return load_row<Mesh>(frame.meshes, row); }
Material load_material(uint row) { return load_row<Material>(frame.materials, row); }
Lights load_lights(uint row) { return load_row<Lights>(frame.lights, row); }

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

// A direction in 32 bits: an octahedron folded onto a square. Some have no length in the games' files.
float3 unpack_direction(uint bits)
{
    if (bits == 0x80008000) {
        return 0;
    }
    const float2 square = float2(int(bits << 16) >> 16, int(bits) >> 16) / 32767.0;
    float3 way = float3(square, 1 - abs(square.x) - abs(square.y));
    const float fold = max(-way.z, 0);
    way.xy -= select(way.xy >= 0, fold, -fold);
    return normalize(way);
}

#endif
