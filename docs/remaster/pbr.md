# Remaster material maps (lane pbr)

KotOR's textures are diffuse only, with their lighting painted in. The Remaster can add a normal map, a height map
(parallax occlusion), a roughness map and AO / cavity per texture, generated offline from the shipped textures.
Classic never reads them.

## Generating

`tools/pbr/pbr_gen.py` (numpy, scipy, Pillow) reads the textures through the repo's read-only install readers
(`tools/viewer`, `tools/resources`), never writes to the install or the repo, and writes to a cache folder
(default `C:\dev-overflow\kotor-lanes\pbr-cache`):

| file | contents |
|---|---|
| `<resref>_n.png` | tangent-space normal, `(x, y, z) * 0.5 + 0.5`; +x along +u, +y along +v (down the texel rows), z out |
| `<resref>_h.png` | height (255 high), high-frequency detail only |
| `<resref>_r.png` | perceptual roughness: the class base x a detail modulation, never below the base |
| `<resref>_ao.png` | R ambient occlusion, G cavity |
| `index.txt` | `resref class normal_strength parallax_metres source` |

`tools/pbr/gen_blog.ps1` runs it for the blog modules. Inputs: the modules' room models (`--modules`), engine logs
made with `--remaster-debug-materials` (`--materials-log`: the textures every object draws and their classes; a
polished or metal class that only a TXI environment map gave yields to a walkmesh class of 50 % or more, as with
kas_m23aa's walkway planks lka_wall01), extra
resrefs (`--textures`). `--override-dir` takes a texture pack folder: a higher-resolution copy of a texture is the
source the maps are made from, and a pack's own `<resref>_n` / `_normal`, `_height` / `_disp`, `_rough`, `_ao` maps
replace the derived ones (pack normals are read as OpenGL convention, +y up). A TXI `bumpmaptexture` (retail's grey
height map) leads the height. `--preview <dir>` writes contact strips (texture, relit from two sides, height,
normal, AO x cavity, roughness).

How a map is made:
1. De-light: log luminance minus its low frequencies (a Gaussian of 1/12 of the texture): a painted shadow is a
   large smooth darkening and goes; local contrast is equalised up to the texture's own typical amplitude (detail
   in a painted shadow counts as in the light, a clean panel is not blown up).
2. Height: the detail between the profile's finest blur and ~1/24 of the texture, on an absolute scale (busy rock
   fills the range, a clean wall stays nearly flat).
3. Normal: Sobel of the lightly smoothed height x the class strength (per 256 texels, so resolution independent).
4. AO from how far a texel lies below its neighbourhood at three scales; cavity from the finest.
5. Roughness: the class base, rougher in cavities and on busy detail.

Profiles (from the engine's class and the name): rock, stone and bark strong (parallax 4 / 2.5 cm); dirt, sand and
floors subtle (0.6 cm); walls light (1 cm), metal moderate (0.5 cm); polished, fabric and skin subtle and without
parallax. Skipped: grass ground (the nature lane's grass covers it), UI, sky, glows / lights, water, glass, light
and environment maps, decals (shade, blast, outline), alpha cards (leaves, fences). Character textures never get
parallax. Roughness maps only make a surface rougher than the engine's table (max), never glossier.

## Engine

`--remaster-pbr-dir <dir>` (settings `remaster.pbr_dir`), or the scene light file:

```json
"pbr": { "enabled": true, "dir": "C:/dev-overflow/kotor-lanes/pbr-cache", "normal": 1.0, "parallax": 1.0, "ao": 1.0 }
```

`dir` replaces the flag's folder, `enabled: false` turns the maps off for the scene, the scales multiply the normal's
tilt, the parallax depth and the AO. VulkanScene::loadPbrMaps packs each texture's maps into two RGBA8 images
(normal + height; roughness, AO, cavity, parallax depth) bound as sets 6 and 7 of the relit pass
(`engine/shaders/scene.frag` compiled with `RELIGHT`). A texture without maps binds a flat pair that changes nothing.
Entities (creatures, doors, placeables) bind a view of the second image whose parallax reads 0.

Shading (shaders/scene.frag RELIGHT, relight.glsl):
- The tangent frame comes from the screen derivatives of the world position and the uv (no vertex tangents), with
  the metres per uv unit, so parallax depth is in metres whatever the texture's tiling.
- Normal: bent by the map, faded at grazing views, toward 40 % from 25 to 60 m, and where the texture is magnified
  (texels larger than a pixel turn into soft blobs); a face turned away from the key light never catches it
  through the map's bumps. Its mip shortening widens the GGX lobe (Toksvig), so distant detail does not sparkle
  under FSR. The shadow lookup keeps the surface's own normal. The maps sample without the upscaler's LOD bias.
- Roughness: `max(table, map)`: nothing gets glossier than before.
- AO: relative to the texture's mean AO (its last mip), so crevices darken and the average light stays: it
  multiplies the sky / ground hemisphere and the ray-traced GI, and the GI feeds on the lit result, so an absolute
  AO compounded over the bounces (kas_m23aa 36 % darker from a mean of 0.9). Cavity multiplies the specular lobes.
- Parallax occlusion mapping (8-24 steps by view angle, linear refinement), faded out between 6 and 18 m and with
  its shift limited at grazing angles (no swimming), plus a 6-tap self-shadow toward the key light. Not
  tessellation: the walkmesh and the feet stay where they are, and the rays see the same geometry.

Ray tracing: the G-buffer and mirror layer (rt/gbuffer.frag, VulkanScene::gbufferPipelineLayout) and the ray tracing
scene pipelines (rt/scene_rt.frag: the batches the relit pass does not draw) bind the same sets 6 and 7. Their
roughness is a floor on the material record's: gbuffer.frag stores it above the traced flags in the shade target
(x 16, 63 steps), rt_reflections.comp takes it for the reflection's lobe and weight, scene_rt.frag for the weight it
lays the traced reflection on with. The normal map stays out of the rays and of scene_rt.frag.
