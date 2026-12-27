"""What the sources of our models share: noise, meshes from arrays, baking and the glTF file.

Runs inside Blender 5.3 without a window (see docs/adr/0008-own-models.md). Everything is in metres, Z up, front to +Y.
"""
import math
import os
import sys
import time

import bpy
import numpy as np


def arguments():
    """The folder that results go to."""
    return sys.argv[sys.argv.index("--") + 1]


def start(seed):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.seed = seed
    scene.render.threads_mode = "FIXED"
    scene.render.threads = 6
    return np.random.default_rng(seed)


# --- noise -----------------------------------------------------------------------------------------------------------


def _hash(x, y, z, seed):
    h = (x * 0x8DA6B343 ^ y * 0xD8163841 ^ z * 0xCB1AB31F ^ seed * 0x9E3779B1) & 0xFFFFFFFF
    h = (h ^ h >> 15) * 0x2C1B3C6D & 0xFFFFFFFF
    h = (h ^ h >> 12) * 0x297A2D39 & 0xFFFFFFFF
    return h ^ h >> 15


def noise(p, seed=0):
    """Gradient noise, about -1 to 1, for points in rows."""
    p = np.asarray(p, float)
    cell = np.floor(p).astype(np.int64)
    f = p - cell
    ease = f * f * f * (f * (f * 6 - 15) + 10)
    total = 0
    for corner in np.ndindex(2, 2, 2):
        h = _hash(*(cell[..., k] + corner[k] for k in range(3)), seed)
        d = [f[..., k] - corner[k] for k in range(3)]
        g = h % 12
        u = np.where(g < 8, d[0], d[1])
        v = np.where(g < 4, d[1], np.where(g < 8, d[2], d[2]))
        dot = np.where(h & 16, u, -u) + np.where(h & 32, v, -v)
        weight = 1
        for k in range(3):
            weight = weight * (ease[..., k] if corner[k] else 1 - ease[..., k])
        total = total + weight * dot
    return total


def octaves(p, count, seed=0, keep=0.5):
    p, total, strength, sum_ = np.asarray(p, float), 0, 1.0, 0
    for k in range(count):
        sum_ = sum_ + strength * noise(p, seed + 101 * k)
        total += strength
        strength *= keep
        p = p * 2.03 + (17.3, -9.1, 4.7)
    return sum_ / total


def step(low, high, x):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


# --- meshes ----------------------------------------------------------------------------------------------------------


def mesh(name, points, faces, uv=None):
    data = bpy.data.meshes.new(name)
    data.from_pydata([tuple(p) for p in np.asarray(points, float).tolist()], [], [tuple(f) for f in faces])
    if uv is not None:
        layer = data.uv_layers.new(name="UVMap")
        layer.data.foreach_set("uv", np.asarray(uv, np.float32).ravel())
    data.validate()
    data.update()
    thing = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(thing)
    return thing


def points(thing):
    out = np.empty(len(thing.data.vertices) * 3, np.float32)
    thing.data.vertices.foreach_get("co", out)
    return out.reshape(-1, 3).astype(float)


def normals(thing):
    out = np.empty(len(thing.data.vertices) * 3, np.float32)
    thing.data.vertices.foreach_get("normal", out)
    return out.reshape(-1, 3).astype(float)


def move(thing, places):
    thing.data.vertices.foreach_set("co", np.asarray(places, np.float32).ravel())
    thing.data.update()


def only(thing):
    bpy.ops.object.select_all(action="DESELECT")
    thing.select_set(True)
    bpy.context.view_layer.objects.active = thing


def modify(thing, kind, **settings):
    only(thing)
    modifier = thing.modifiers.new(kind.lower(), kind)
    for key, value in settings.items():
        setattr(modifier, key, value)
    bpy.ops.object.modifier_apply(modifier=modifier.name)


def remesh(thing, size):
    modify(thing, "REMESH", mode="VOXEL", voxel_size=size)


def thin_out(thing, triangles):
    modify(thing, "TRIANGULATE")
    have = len(thing.data.polygons)
    if have > triangles:
        modify(thing, "DECIMATE", ratio=triangles / have)


def join(things, name):
    bpy.ops.object.select_all(action="DESELECT")
    for thing in things:
        thing.select_set(True)
    bpy.context.view_layer.objects.active = things[0]
    bpy.ops.object.join()
    things[0].name = things[0].data.name = name
    return things[0]


def unwrap(thing, angle=62, margin=0.003):
    only(thing)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(angle), island_margin=margin, area_weight=0.6)
    bpy.ops.object.mode_set(mode="OBJECT")


def smooth(thing, angle=40):
    only(thing)
    bpy.ops.object.shade_smooth_by_angle(angle=math.radians(angle))


def tube(path, radii, sides, wobble=None):
    """A round shape along a path. `wobble(places, angles)` moves its points. Returns points, faces, and corner UVs."""
    path, radii = np.asarray(path, float), np.asarray(radii, float)
    along = np.gradient(path, axis=0)
    along /= np.linalg.norm(along, axis=1, keepdims=True)
    side = np.cross(along[0], (0, 0, 1) if abs(along[0][2]) < 0.9 else (1, 0, 0))
    turns = np.arange(sides + 1) / sides * 2 * math.pi
    rings = []
    for p, a, r in zip(path, along, radii):
        side = side - a * side.dot(a)
        side /= np.linalg.norm(side)
        other = np.cross(a, side)
        rings.append(p + r * (np.cos(turns)[:, None] * side + np.sin(turns)[:, None] * other))
    rings = np.array(rings)
    n, m = len(path), sides
    places = rings[:, :m].reshape(-1, 3)
    faces, uv = [], []
    length = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))])
    round_ = 2 * math.pi * max(radii.max(), 1e-6)
    for i in range(n - 1):
        for j in range(m):
            faces.append((i * m + j, i * m + (j + 1) % m, (i + 1) * m + (j + 1) % m, (i + 1) * m + j))
            u0, u1, v0, v1 = j / m, (j + 1) / m, length[i] / round_, length[i + 1] / round_
            uv += [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]
    return places, faces, uv


# --- materials by nodes ----------------------------------------------------------------------------------------------


class Paint:
    """Builds a material of nodes in few words. Values are sockets or numbers; colours are linear."""

    def __init__(self, name):
        self.material = bpy.data.materials.new(name)
        self.material.use_nodes = True
        self.tree = self.material.node_tree
        self.tree.nodes.clear()
        self.out = self.tree.nodes.new("ShaderNodeOutputMaterial")
        self.surface = self.tree.nodes.new("ShaderNodeBsdfPrincipled")
        self.tree.links.new(self.surface.outputs[0], self.out.inputs[0])
        self.place = self.node("ShaderNodeTexCoord").outputs["Object"]
        self.geometry = self.node("ShaderNodeNewGeometry")

    def node(self, kind, **settings):
        node = self.tree.nodes.new(kind)
        for key, value in settings.items():
            setattr(node, key, value)
        return node

    def put(self, socket, value):
        if isinstance(value, bpy.types.NodeSocket):
            self.tree.links.new(value, socket)
        elif isinstance(value, (tuple, list)) and socket.type == "RGBA":
            socket.default_value = (*value[:3], 1)
        else:
            socket.default_value = value

    def math(self, kind, a, b=0.0, c=0.0):
        node = self.node("ShaderNodeMath", operation=kind)
        for socket, value in zip(node.inputs, (a, b, c)):
            self.put(socket, value)
        return node.outputs[0]

    def add(self, a, b):
        return self.math("ADD", a, b)

    def times(self, a, b):
        return self.math("MULTIPLY", a, b)

    def stretch(self, by, where=None):
        node = self.node("ShaderNodeVectorMath", operation="MULTIPLY")
        self.put(node.inputs[0], where or self.place)
        node.inputs[1].default_value = by
        return node.outputs[0]

    def bend(self, scale, by, where=None):
        """The place, moved about by noise."""
        where = where or self.place
        wild = self.node("ShaderNodeTexNoise")
        self.put(wild.inputs["Vector"], where)
        wild.inputs["Scale"].default_value = scale
        wild.inputs["Detail"].default_value = 4
        node = self.node("ShaderNodeVectorMath", operation="MULTIPLY_ADD")
        self.put(node.inputs[0], wild.outputs["Color"])
        node.inputs[1].default_value = (by, by, by)
        self.put(node.inputs[2], where)
        return node.outputs[0]

    def noise(self, scale, detail=6, rough=0.55, where=None):
        node = self.node("ShaderNodeTexNoise")
        self.put(node.inputs["Vector"], where or self.place)
        node.inputs["Scale"].default_value = scale
        node.inputs["Detail"].default_value = detail
        node.inputs["Roughness"].default_value = rough
        return node.outputs[0]

    def cells(self, scale, feature="F1", where=None, output="Distance", chance=1.0):
        node = self.node("ShaderNodeTexVoronoi", feature=feature)
        self.put(node.inputs["Vector"], where or self.place)
        node.inputs["Scale"].default_value = scale
        node.inputs["Randomness"].default_value = chance
        return node.outputs[output]

    def ramp(self, low, high, x, to=(0.0, 1.0)):
        node = self.node("ShaderNodeMapRange", interpolation_type="SMOOTHSTEP")
        for socket, value in zip(node.inputs, (x, low, high, *to)):
            self.put(socket, value)
        return node.outputs[0]

    def mix(self, share, a, b):
        node = self.node("ShaderNodeMix", data_type="RGBA")
        self.put(node.inputs[0], share)
        self.put(node.inputs[6], a)
        self.put(node.inputs[7], b)
        return node.outputs[2]

    def shade(self, color, by):
        node = self.node("ShaderNodeVectorMath", operation="SCALE")
        self.put(node.inputs[0], color)
        self.put(node.inputs["Scale"], by)
        return node.outputs[0]

    def part(self, vector, axis):
        node = self.node("ShaderNodeSeparateXYZ")
        self.put(node.inputs[0], vector)
        return node.outputs[axis]

    def up(self):
        """1 where the surface looks up, -1 where it looks down."""
        return self.part(self.geometry.outputs["Normal"], 2)

    def height(self):
        return self.part(self.place, 2)

    def bump(self, height, metres):
        node = self.node("ShaderNodeBump")
        node.inputs["Strength"].default_value = 1.0
        node.inputs["Distance"].default_value = metres
        self.put(node.inputs["Height"], height)
        self.put(self.surface.inputs["Normal"], node.outputs[0])

    def look(self, color, roughness=0.9, metal=0.0):
        self.put(self.surface.inputs["Base Color"], color)
        self.put(self.surface.inputs["Roughness"], roughness)
        self.put(self.surface.inputs["Metallic"], metal)
        self.color, self.metal = color, metal


# --- baking and the file ---------------------------------------------------------------------------------------------


def bake(thing, paint, name, kind, size, shade=1.0, samples=48):
    """Turns a material of nodes into pictures and gives the thing a plain material with them."""
    scene = bpy.context.scene
    only(thing)
    thing.data.materials.clear()
    thing.data.materials.append(paint.material)
    target = paint.node("ShaderNodeTexImage")
    paint.tree.nodes.active = target

    def shot(what, colors, count, **more):
        image = bpy.data.images.new(f"{name}_{what}", size, size, float_buffer=False)
        image.colorspace_settings.name = colors
        target.image = image
        scene.cycles.samples = count
        scene.render.bake.margin = max(size // 128, 4)
        began = time.time()
        bpy.ops.object.bake(type=what, **more)
        print(f"BAKED {name} {what} {time.time() - began:.0f} s", flush=True)
        return image

    def values(image):
        out = np.empty(size * size * 4, np.float32)
        image.pixels.foreach_get(out)
        return out.reshape(size, size, 4)

    # Colour goes out as light, so that metal keeps its colour and nothing is lit.
    glow = paint.node("ShaderNodeEmission")
    paint.put(glow.inputs[0], paint.color)
    paint.tree.links.new(glow.outputs[0], paint.out.inputs[0])
    color = shot("EMIT", "sRGB", 3)
    paint.put(glow.inputs[0], paint.metal if isinstance(paint.metal, bpy.types.NodeSocket) else (paint.metal,) * 3)
    metal = values(shot("EMIT", "Non-Color", 1))[..., 0]
    rough = paint.surface.inputs["Roughness"]
    rough = rough.links[0].from_socket if rough.links else (rough.default_value,) * 3
    paint.put(glow.inputs[0], rough)
    rough = values(shot("EMIT", "Non-Color", 1))[..., 0]
    paint.tree.links.new(paint.surface.outputs[0], paint.out.inputs[0])
    normal = shot("NORMAL", "Non-Color", 3)
    # Only the shape counts here; with all its nodes the material would be worked out again for every ray.
    bare = paint.node("ShaderNodeBsdfDiffuse")
    paint.tree.links.new(bare.outputs[0], paint.out.inputs[0])
    hollow = values(shot("AO", "Non-Color", samples))[..., 0]

    packed = np.ones((size, size, 4), np.float32)
    packed[..., 0], packed[..., 1], packed[..., 2] = 1 - (1 - hollow) * shade, rough, metal
    surface = bpy.data.images.new(f"{name}_surface", size, size)
    surface.colorspace_settings.name = "Non-Color"
    surface.pixels.foreach_set(packed.ravel())
    plain = textured(name, kind, color, normal, surface)
    thing.data.materials.clear()
    thing.data.materials.append(plain)
    return plain


def textured(name, kind, color, normal=None, surface=None, cut=False):
    """A material as glTF knows it."""
    plain = bpy.data.materials.new(name)
    plain["kind"] = kind
    plain.use_nodes = True
    nodes, links = plain.node_tree.nodes, plain.node_tree.links
    look = nodes["Principled BSDF"]

    def picture(image):
        node = nodes.new("ShaderNodeTexImage")
        node.image = image
        image.pack()
        return node

    base = picture(color)
    links.new(base.outputs[0], look.inputs["Base Color"])
    if cut:
        node = nodes.new("ShaderNodeMath")
        node.operation = "GREATER_THAN"
        node.inputs[1].default_value = 0.5
        links.new(base.outputs[1], node.inputs[0])
        links.new(node.outputs[0], look.inputs["Alpha"])
    plain.use_backface_culling = not cut
    if normal:
        turn = nodes.new("ShaderNodeNormalMap")
        links.new(picture(normal).outputs[0], turn.inputs["Color"])
        links.new(turn.outputs[0], look.inputs["Normal"])
    if surface:
        parts = nodes.new("ShaderNodeSeparateColor")
        links.new(picture(surface).outputs[0], parts.inputs[0])
        links.new(parts.outputs[1], look.inputs["Roughness"])
        links.new(parts.outputs[2], look.inputs["Metallic"])
        # The exporter looks for the shaded corners in a group of this name.
        group = bpy.data.node_groups.get("glTF Material Output")
        if group is None:
            group = bpy.data.node_groups.new("glTF Material Output", "ShaderNodeTree")
            group.interface.new_socket("Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
        node = nodes.new("ShaderNodeGroup")
        node.node_tree = group
        links.new(parts.outputs[0], node.inputs[0])
    else:
        look.inputs["Roughness"].default_value = 0.8
    return plain


def save(name, things):
    """Writes one model. Everything else in the scene stays out of it."""
    folder = arguments()
    os.makedirs(folder, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    for thing in things:
        thing.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=os.path.join(folder, name + ".glb"),
        export_format="GLB",
        use_selection=True,
        export_apply=True,
        export_extras=True,
        export_image_format="AUTO",
        export_animations=False,
    )
    triangles = sum(len(p.vertices) - 2 for t in things for p in t.data.polygons)
    print(f"MODEL {name} {triangles} triangles")
