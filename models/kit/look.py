"""A sheet of one model to judge it: four sides, a wireframe and its maps, with a person of 1.8 m as the measure.

blender --background --factory-startup -t 6 --python models/kit/look.py -- MODEL.glb OUT.png
"""
import math
import os
import sys

import bpy
import numpy as np

model, out = sys.argv[sys.argv.index("--") + 1 :][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
bpy.ops.import_scene.gltf(filepath=model)
things = [o for o in scene.objects if o.type == "MESH"]
corners = np.array([o.matrix_world @ __import__("mathutils").Vector(c) for o in things for c in o.bound_box])
low, high = corners.min(0), corners.max(0)
size, middle = high - low, (high + low) / 2


def plain(name, color):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    material.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (*color, 1)
    material.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 1
    return material


grey = plain("person", (0.25, 0.27, 0.3))
person = []
for z, half, tall in ((1.68, 0.11, 0.12), (1.22, 0.21, 0.36), (0.45, 0.14, 0.47)):
    bpy.ops.mesh.primitive_uv_sphere_add(location=(0, 0, z), scale=(half, half * 0.7, tall))
    person.append(bpy.context.object)
    person[-1].data.materials.append(grey)
bpy.ops.mesh.primitive_plane_add(size=600, location=(0, 0, 0))
bpy.context.object.data.materials.append(plain("ground", (0.12, 0.10, 0.065)))

sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
sun.data.energy, sun.data.angle, sun.data.color = 4.2, 0.01, (1, 0.93, 0.82)
sun.rotation_euler = (math.radians(50), 0, math.radians(35))
scene.collection.objects.link(sun)
scene.world = bpy.data.worlds.new("sky")
scene.world.use_nodes = True
scene.world.node_tree.nodes["Background"].inputs[0].default_value = (0.42, 0.55, 0.78, 1)
scene.world.node_tree.nodes["Background"].inputs[1].default_value = 0.65
camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
scene.collection.objects.link(camera)
scene.camera = camera
scene.render.engine = "CYCLES"
scene.cycles.device = "CPU"
scene.cycles.samples = 40
scene.cycles.use_denoising = False
scene.render.threads_mode = "FIXED"
scene.render.threads = 6
scene.view_settings.view_transform = "AgX"
SIDE = 640
scene.render.resolution_x = scene.render.resolution_y = SIDE
camera.data.lens = 50
reach = max(size[2], math.hypot(size[0], size[1]), 0.4)


def shoot(turn, up, near=1.0, at=None, beside=True):
    turn, up = math.radians(turn), math.radians(up)
    look = np.array(middle if at is None else at)
    way = np.array([math.sin(turn) * math.cos(up), math.cos(turn) * math.cos(up), math.sin(up)])
    camera.location = look + way * reach * 1.75 * near
    camera.location.z = max(camera.location.z, 0.25)
    aim = __import__("mathutils").Vector(look) - camera.location
    camera.rotation_euler = aim.to_track_quat("-Z", "Y").to_euler()
    right = np.array([-math.cos(turn), math.sin(turn), 0])
    for part in person:
        part.hide_render = not beside
        spot = middle + right * (math.hypot(size[0], size[1]) / 2 + 0.45)
        part.location.x, part.location.y = spot[0], spot[1]
    scene.render.filepath = out + ".part.png"
    bpy.ops.render.render(write_still=True)
    image = bpy.data.images.load(out + ".part.png")
    pixels = np.empty(SIDE * SIDE * 4, np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(SIDE, SIDE, 4)


def shown(image):
    pixels = np.empty(image.size[0] * image.size[1] * 4, np.float32)
    image.pixels.foreach_get(pixels)
    pixels = pixels.reshape(image.size[1], image.size[0], 4)
    rows = np.arange(SIDE) * image.size[1] // SIDE
    columns = np.arange(SIDE) * image.size[0] // SIDE
    pixels = pixels[rows][:, columns].copy()
    pixels[..., :3] = pixels[..., :3] * pixels[..., 3:] + 0.3 * (1 - pixels[..., 3:])
    pixels[..., 3] = 1
    return pixels


top = [shoot(20, 8), shoot(110, 8), shoot(200, 8), shoot(290, 25)]
close = middle + np.array([0, 0, 0.12 * size[2]])
below = [shoot(35, 5, 0.32, close, False)]
kept = [list(o.data.materials) for o in things]
line = bpy.data.materials.new("wire")
line.use_nodes = True
nodes, links = line.node_tree.nodes, line.node_tree.links
wire = nodes.new("ShaderNodeWireframe")
wire.use_pixel_size = True
wire.inputs[0].default_value = 0.6
turn = nodes.new("ShaderNodeMapRange")
turn.inputs[3].default_value, turn.inputs[4].default_value = 0.6, 0.02
links.new(wire.outputs[0], turn.inputs[0])
links.new(turn.outputs[0], nodes["Principled BSDF"].inputs["Base Color"])
for thing in things:
    for k in range(len(thing.data.materials)):
        thing.data.materials[k] = line
below.append(shoot(20, 8))
maps = [shown(i) for i in bpy.data.images if i.size[0] >= 64][:6]
rows = [top, (below + maps)[:4]] + ([(below + maps)[4:8]] if len(maps) > 2 else [])
blank = np.zeros((SIDE, SIDE, 4), np.float32) + (0, 0, 0, 1)
rows = [np.concatenate(row + [blank] * (4 - len(row)), 1) for row in rows]
sheet = np.concatenate(rows[::-1], 0).astype(np.float32)
image = bpy.data.images.new("sheet", sheet.shape[1], sheet.shape[0])
image.pixels.foreach_set(sheet.ravel())
image.filepath_raw = out
image.file_format = "PNG"
image.save()
os.remove(out + ".part.png")
print("TRIANGLES", sum(len(o.data.polygons) for o in things), "SIZE", size.round(2), "MAPS", len(maps))
