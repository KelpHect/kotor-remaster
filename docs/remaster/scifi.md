# Remaster sci-fi energy surfaces (lane holo)

Lightsaber blades, holograms, force fields and computer screens drawn with modern shaders, staying with what
retail drew: the shipped textures, their TXI cycles and UV scrolls are the base of every effect. Remaster only and
opt-in per scene: a scene light file (`--remaster-scene-light`, [atmosphere.md](atmosphere.md)) with a `"scifi"`
block turns it on. Classic never reads the block, builds no pipeline for it and stays byte-identical; a remaster
scene without the block draws exactly as before (VulkanScene keeps no energy kinds, so drawBatch never takes the
route).

Code: `engine/src/kotor/SciFi.{h,cpp}` (settings, classifier), the `"scifi"` key in `kotor/SceneLight.cpp`,
`engine/src/render/VulkanSciFi.cpp` (pipelines, the draw route), `render/SaberLights.{h,cpp}` (the shared flicker,
the hologram lights), shaders `energy.vert`, `energy.frag` (`energy_overlay.frag` with `ENERGY_OVERLAY`),
`energy_common.glsl`.

## The block

```json
"scifi": {
    "sabers": {"core": 1, "glow": 1, "flicker": 1, "trail": 1},
    "holograms": {"intensity": 1, "scanlines": 1, "jitter": 1, "light": 1},
    "force_fields": {"intensity": 1, "edge": 1},
    "screens": {"grid": 1, "flicker": 1},
    "textures": {"lhr_map01": "hologram", "lts_screen": "none"}
}
```

Every key is optional; each sub-block may be `true` / `false` or an object (with `"enabled"`); knobs run 0..8.
`textures` names a texture's kind ahead of the rules (`saber`, `hologram`, `force_field`, `screen`, `none`).
`"enabled": false` at the top turns the whole block off.

## Which texture is which (retail evidence)

From the shipped TPC TXIs (`swpc_tex_tpa.erf`) and the models that use them (`models.bif`):

| kind | textures | TXI | models |
|---|---|---|---|
| saber | `w_lsabre{blue,red,gren,yelo,purp,gold,turq}01` | blending additive, decal 1 | `w_lghtsbr_00n`, `w_dblsbr_00n`, `w_shortsbr_00n` |
| hologram | `c_holovandar`, `c_holododonna`, `c_holorakata` (+ `e`, `h`) | blending additive, cycle 2x2 at 15 fps | the hologram creatures (the Ebon Hawk messages `m12aa_c05/c06`) |
| hologram | `plc_holoart{1,2,3}b`, `plc_rakathol1/2`, `plc_starmap14/15/_06` | blending additive | `plc_holoart1/2` (Taris), `plc_rakathol`, `plc_starmap` |
| force field | `door_field`, `door_static` | blending additive, cycle, decal 1 | `dor_lsi06` |
| force field | `lun_door_field`, `lun_door_static`, `dor_ukn01` | the same | the Unknown World's doors |
| force field | `plc_frcdist01` (water procedure), `plc_frcdist02` | blending additive | `plc_fccage` (force cages) |
| screen | lane/emissive's screen class (surface flag 128), or an opaque `*screen*`, `*scrn*`, `*monitor*`, `leh_scre*` texture | — | `lts_screen01`, `lda_screen01`, `plc_swscreen`, the Ebon Hawk's `leh_scre01-03` |

An additive batch of a model named `*holo*` is a hologram, of a `*ffield*` / `*fccage*` / `*forcefield*` model a
force field. A texture some batch draws opaque is never one of the additive kinds. danm13 (the Council chamber) and
the Ebon Hawk's rooms (`m12aa`) hold no hologram texture: the Council's hologram and the galaxy map are the creature
holograms of the cutscenes and the `galaxy` GUI model. `lhr_map01` and `leh_panel02` are additive and look like
projections but no shipped model uses them.

## What each draws

All on the remaster scene targets: the HDR colour (display encoded, unclamped: past 1 is light for the bloom),
motion (masked: the surface behind keeps its motion) and FSR's reactive mask (blend op MAX).

- **Saber blade** (`energy.frag saber()`): retail's blade texture is a radial glow, white on the centre line. Its
  lowest channel (whiteness) is the core: white-hot at 2.6 x `core`, a hint of the blade's colour at its edge. Its
  brightest channel is the profile: the colour falls off as an HDR glow. The core flickers with the
  blade's light (`saberFlicker`, same phase and depth), and the colour is the light's (`saberBladeColour`).
  - **Trail**: retail draws a moving blade as its sweep (Geometry.cpp, PartLightsaber 00471860): strips 12 ms back and
    12 ms ahead, each taking one row of the blade's texture coordinates, so shaded as the blade they are all white core
    (a white fan). At rest the sweep is the blade (core and glow, as retail). While the blade truly swings
    (`VulkanSciFi saberSweepMetres`: the tip's reach over the SaberTrail ring, the veil fading in from 6 to 20 cm) the
    retail sweep fades out and `drawSaberRibbons` draws the blade and its ribbon instead: the blade's line each frame
    (principal axis of the saber batches' vertices, hilt end toward the opaque batches, placed by the model rows its
    own draw used), kept for 0.12 s of scene time, drawn as a Catmull-Rom ribbon from a quarter up the blade to the
    tip, brightest toward the tip and fading fast with age (`energy.frag saberRibbon`, kind 5), plus a
    camera-facing blade strip with core and glow. `trail` scales the ribbon.
  - **Edges**: the glow reaches zero before the blade planes' edges, so the planes never show as a slab at night.
  - **Light**: the blade's points (`saberBladeLights`) light the RT passes and, with relight on, the relit scene too
    (`VulkanRelight::fillBlock`, ahead of the area lights: at night it is the key light around its bearer).
  - **FSR**: the blade and its smear write a high reactive value (up to 0.9), so Native AA takes them from the
    current frame and leaves no ghost.
- **Hologram** (`hologram()`): the shipped texture and its cycle with the red and blue channels split sideways
  (chromatic flicker), scanlines at about 90 per metre of world height drifting up (they fade where they would
  alias), a fresnel rim and a climbing interference band in the texture's tint, a flicker with short glitch bursts,
  and in `energy.vert` a sideways vertex jitter, stronger in the band and the bursts. Additive, a little past 1.
  **Light**: each hologram mesh is a point light (4 m reach) at the centre of its additive triangles, in the
  texture's colour, flickering with it (`hologramLights`, after the blades in VulkanRemaster's light lists).
- **Force field** (`forceField()`): the shipped cycle under two drifting noise layers, a hex lattice that brightens
  in waves, a fresnel rim and a glow along the field's edges (its mesh UV border, where it meets the frame).
- **Screen** (`energy_overlay.frag`): the screen draws as the scene draws it (lane/emissive's glow included), then
  the overlay draws the same batch again with `scene_rm.vert` (the same depth, LEQUAL) on a multiply pipeline
  (DST_COLOR / ZERO): an RGB-stripe pixel grid on the texture's texels that fades out as they shrink below a few
  pixels, a refresh band rolling down about once a second and a mild flicker, only on the lit face (saturated,
  bright texels: lane/emissive's chroma rule), not the housing.

## Open

- Force fields: no refraction yet (it needs a copy of the frame behind the field, as the ProgFX distortion pass
  takes; lane vfx's heat haze builds one) and the edge glow uses the field's UV border, not the scene depth.
