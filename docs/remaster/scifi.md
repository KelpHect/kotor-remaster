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

- **Saber blade** (lane saber: `VulkanScene::drawSaberBlades`, `energy.frag saberVolume`, kind 1): retail's blade
  planes (textures `w_lsabre*`, and any scifi Saber kind) are not drawn in Remaster; they were a radial dot whose dark
  rim showed as a flat slab. The blade is a volume instead. Each frame the blade's line is read from the mesh's
  uploaded pose (`bladeLines`: the blade batches' vertices, retail's sweep around the blade; it runs from the emitter,
  where they come nearest the hilt's opaque batches, toward their centroid; only a double blade, whose centroid sits
  on the hilt, is split in two along its principal axis). A box around the blade (and its trail lines), 24 cm wider,
  is drawn additively, depth-tested; every pixel integrates along its eye ray, in closed form (erf), three Gaussian
  tubes around the segment with a round tip: a white-hot core (1.1 cm), the coloured glow (3 cm, a deeper shade of
  `saberBladeColour`) and a halo (7.5 cm) that reaches zero before the box. So it is the same round blade from the
  side, at a slant and end-on (a white disc in a coloured ring). Length, colour and ignite/retract follow the mesh
  (the powerup and powerdown clips scale it); the brightness flickers with `saberFlicker`; the glow's width hums
  along the blade a few percent. The block's `core` and `glow` knobs scale the two.
  - **Occlusion**: the box's depth test alone let a blade a hand behind a body shine through it (the box's near face
    lies in front of the body). The backend's depth hook (`setDepthReadHook`, the soft particles' switch) makes the
    scene depth read-only around the volumes; `saberVolume` reads it at the pixel (set 1, `sceneDepth`), turns it into
    a distance along the eye ray and stops every integral there (core, glow, halo, the tip's ball and the trail). The
    body hides the core; the halo fades only where the surface cuts through it. Without the hook the volume draws as
    before.
  - **Trail**: the blade's line is kept for `kTrailSpan` (0.05 s of scene time, a film shutter); the span shown stops
    where the blade has turned `kTrailMaxSweep` (25 degrees) or its tip moved `kTrailMaxSmear` (35 cm), so a fast
    swing, or a clip's loop snapping the pose, smears a short arc and never a fan across the sky. The lines 1/3, 2/3
    and 3/3 of that span back bound the swept surface; `saberVolume` meets the eye ray with it (three strips, each in
    four quads of two triangles) and reads the age and the place along the blade there. The veil fades in just
    behind the blade, out toward the oldest line (`(1 - age)^2`), the hilt and the last 12% of the tip, so no edge
    of the swept area shows; it is the strongest hit, not a sum, so the triangles' shared edges leave no seams at a
    grazing view, and it stops at the scene depth like the blade. At most a third of the blade's colour (never
    brighter than its glow), plus a touch of white right behind the blade. A still blade has none. `trail` scales
    it. (The first version summed 18 Gaussian lines over the whole span: a fast swing drew a hard-edged wedge.)
  - **Light**: the blade's points (`saberBladeLights`) light the RT passes and, with relight on, the relit scene too
    (`VulkanRelight::fillBlock`, ahead of the area lights: at night it is the key light around its bearer).
  - **FSR**: the blade writes a high reactive value (up to 0.9), the trail a lower one, so Native AA takes them from
    the current frame and leaves no ghost.
  - **Not covered**: GUI previews and reflection views keep retail's planes (the volume is drawn in the main view only).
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
