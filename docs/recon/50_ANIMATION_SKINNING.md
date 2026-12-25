# Recon 50 - MDL animation and skinning

Target install:
`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

## 1. MDL animation layout

Offsets are relative to file byte 12 (the MDL data section). The model header
is 196 bytes:

- animation table offset at `+88`, count at `+92`;
- supermodel at `+136`, model scale at `+132`;
- name-offset table at `+184`.

Each animation entry points to a 136-byte `AnimationHeader`:

- geometry header 80 bytes; clip name at `+8`;
- duration `+80`, transition `+84`;
- animation root offset `+40`;
- events offset/count `+120`/`+124`.

Animation nodes use the same 80-byte node header as model nodes:
type `+0`, supernode `+2`, node id `+4`, parent `+12`, position `+16`,
orientation WXYZ `+28`, children `+44/+48`, controllers `+56/+60`,
controller data `+68/+72`.

## 2. Controllers

Each controller is 16 bytes:

| offset | field |
|---:|---|
| +0 | type u32, which is also the place of the value in the node's object in memory |
| +4 | i16: the place in the node's header of a value added to every key, 16 for the positions of clips, else -1 |
| +6 | row count u16 |
| +8 | key-array index u16 (float index) |
| +10 | data-array index u16 (float index) |
| +12 | column count u8 (bit 4 = Bezier) |

Arrays are located at `node.controllerData + index * 4`. Controller types:

- **8 position**: columns 3 linear, or 19 (`0x13`) = three vectors per key: the value, the step from it to the
  control point before it, and the step to the one after it (`00482d20`). In clips it is a step from the
  position at rest.
- **20 orientation**: columns 4 float WXYZ, or columns 2 = one packed u32 per
  row. Packed layout is 11/11/10 bits for x/y/z in `[-1,1]`, with
  `w = sqrt(1 - x^2 - y^2 - z^2)`; q and -q are equivalent. Where rounding made x, y and z longer than 1,
  they are brought back to 1 (`00483050`).
- **36 scale**: one number. It stretches what lies below the node, the positions of its children included, but
  not the node's own position (`0043e4a0`).

Key times are floats and clamp to the first/last key. Linear components use
lerp; orientation uses shortest-arc slerp (K1 `004a9e00`, K2 `00515390`). It doesn't turn at all when the
product of both rounds to 1, which leaves up to 0.0003 radians.

A clip's tree joins the model's from the root down: root to root, then every child to the child of its parent's
partner that has the same number (`u16` at `+2`); siblings with one number go by their order. Where a node
has no partner, the walk ends (K1 `00483d80`, K2 `004dfed0`). So a number alone doesn't bind a node: in 14
clips of K1 and 15 of K2 (doors, cutscene actors) numbers match that the hierarchy doesn't. Only the head root of
the model header (`+168`) and what is below it is changed; heads name their neck there.

A clip is searched by name, without regard to case, in the model and then in its supermodels. When none has it, the
clip `default` of the last one plays (K1 `004822a0`, K2 `004dcf50`). The positions of an inherited clip are
multiplied by the animation scales (`+132`) of all models from the playing one down to the one before the clip's
(K1 `00484ce0`, K2 `004e3230`). 161 models of K1 and 134 of K2 have another one than 1: male bodies on the female
skeleton have 1.06. An object can have the clips of a second model, which are searched first (`00440890`): that is
how cutscenes bring the clips of their actors.

## 3. Skinning

A skin mesh is node type `0x61` (mesh bit `0x20` plus skin bit `0x40`). After
the 80-byte node header and 332-byte K1 trimesh header, the 100-byte skin
header holds:

| offset | field |
|---:|---|
| +12 | MDX weights offset |
| +16 | MDX bone ids offset |
| +20/+24 | node-to-bone map offset/count |
| +28/+32 | qbone offset/count |
| +40/+44 | tbone offset/count |

`qbone` is a WXYZ quaternion and `tbone` a Vec3 per node; the MDX vertex has
four float weights and four float bone ids. The verified bind formula is:

```text
meshOrigin = bind world translation of the skinned mesh node
local      = R(qbone[bone]) * (p - meshOrigin) + tbone[bone]
world      = bindWorld[bone] * local
```

At the bind pose this reproduces the MDX position (max error < 1e-5 on
`n_bith` and `c_bantha`). During playback `bindWorld` is replaced by the
animated node transform.

## 4. Clips and blending

How the original plays and blends clips is in section 8. Sampled shipped pose clips are root-in-place and
use only controller types 8, 20, 36 and 132, so there is no IK controller data. `animations.2da` supplies the
id-to-name map and the `stationary` and `looping` flags. `PlayAnimation` and `ActionPlayAnimation` (ids 300 and 40)
play on `OBJECT_SELF`; retail `0x540550` maps `ANIMATION_LOOPING_PAUSE` (0) to row 6, `pause1`. A creature idles on
the first of `pause1`, `pause`, `cpause1`, `default` that it has.

## 5. Weapon attachment

An `Equip_ItemList` entry's struct type is its slot mask: 0x10 the right hand, 0x20 the left. The
UTI gives `BaseItem` and `ModelVariation`, and the model is `<itemclass>_<variation>` (retail
`005b30e0`); `defaultmodel` is only the variation 001. Retail `00610f40` and `0069a6b0` hang the
items on the `rhand` and `lhand` hooks, not the `Rhand_g` and `Lhand_g` bones, and scale them by
appearance `weaponscale`. The hook sits about 9 cm from the bone and turned about 84 degrees from
it: an item on the bone is off the grip and points the wrong way. Weapon meshes are separate
`EntityMesh` records with the creature as `attachModel`; each refresh takes the hook's pose from
the body's clip and its blend.

### Clips by what the hands hold

Retail `00613710` reduces the hands to a class: 8 empty; right hand alone by `weaponwield` 1 to 1,
2 to 2, 3 to 3, 4 to 5, 5 to 7, 6 to 9; with a left hand, left `weaponwield` 2 to 4 and 4 to 6,
otherwise 0. Retail `0069f650` then picks the row:

| Class | Holds | Ready | Walk, run with weapons out | Attack |
|---|---|---|---|---|
| 1 | baton | `g1r1` | `walk`, `run` | `g1a1`, `g1a2` |
| 2 | one melee | `g2r1` | `walkSS`, `runSS` | `c2a1`..`c2a5` |
| 3 | two-handed | `g3r1` | `walkST`, `runST` | `c3a1`..`c3a5` |
| 4 | two melee | `g4r1` | `walkDS`, `runds` | `c4a1`..`c4a5` |
| 5 | pistol | `g5r1` | `walk`, `run` | `b5a1` |
| 6 | two pistols | `g6r1` | `walk`, `run` | `b6a1` |
| 7 | rifle | `g7r1` | `walkRF`, `runRF` (always) | `b7a1` |
| 8 | nothing | `g8r1` | `walk`, `run` | `g8a1`, `g8a2` |
| 9 | repeater | `g7r1` | `walkRF`, `runRF` (always) | `b9a1` |

Models without these rows take the other model type's: `00614110` gives `b0a1` for ranged without
a feat (`b0a2`..`b0a4` by feat), `00613da0` gives `g0a1` plus the attack index for melee (table row
0x114 onward). `0069f650` gives `die` and `dead` (rows 0x50, 0x51), or `cdie` and `cdead` (0x112,
0x113). A war droid (`c_drdwar`) has only the second kind: `cdie` is its explosion and `cdead` the
wreck. Retail frames at `tar_m02aa` show the wrecks and a soldier's body still there about a minute
after they died, so a killed creature's body stays; how long it stays beyond that isn't measured.

A creature's bearing is the way it faces (`GetFacing`, the GIT orientation vector), and its model
faces +Y, so the model turns by the bearing less a quarter turn (`Entity::drawBearing`; checked against
retail frames at `tar_m02aa`). Doors and placeables turn by `Bearing` itself.

Attacks are `00613da0` (melee) and `00614110` (ranged, the row without a feat). `00647130` runs a
powered item's `powerup`, `powered`, `powerdown` and `off` clips as the weapons come out and go
away. Clips whose `animations.2da` `hideequippeditems` is 1 hide the items.

Inferred: "weapons out" is taken to be combat mode, from `006182a0` setting the flags as combat
mode changes. Standing ready while in combat, the fallback attack rows for creatures, and cycling
the attack index are this engine's reading. An item stays visible when the weapons are away.

## 6. Cutscene cameras

GIT `CameraList` entries store `CameraID`, `Position`, `Orientation` WXYZ,
`Pitch` (degrees), `Height` and `FieldOfView`. The verified formula is:

```text
eye     = Position + (0,0,Height)
forward = R(orientation) * (0,sin(Pitch),-cos(Pitch))
right   = R(orientation) * (1,0,0)
up      = right x forward
```

The loader reads the GFF floats as W X Y Z (X and Y are 0 in all 1,099 shipped cameras); reading
them X Y Z W rolls every camera about X and put the speaker in view for 8 of 1,744 resolvable
static-camera dialogue lines, against 1,443 (median 8.9 degrees off axis) with W first.

A camera-model `camerahook` (`CameraAngle` 4, clips `CUTnnnW`) is a modeller's camera: it looks along
local -Z with local +Y up, the same as the minigame camera hooks. Over the 236 shipped clips of the
24 `*_cam` models, -Z is level (|z| < 0.5) in 91% and +Y is within 26 degrees of world up in 90%;
local +Y as forward would be level in only 5%. Who the animated cutscenes frame is not checked
against actor positions: the staged characters are placed by script, not by the GIT.

DLG `CameraAngle` 1/2/3 uses `CamHeightOffset`/`TarHeightOffset` and the
verified speaker/target framing formulas. `camera()` prefers the animated
clip, then a preset, then a static `CameraID`, then first-person.

Retail `006bb7b0` (called from `006bd260`) computes the preset eyes from the CAMERAHOOK node of each
creature, with FOV 55 pushed at `0x6bd2fc`. Hooked live on `end_trask01`, the eyes for angles 1, 2 and
3 land within 6 mm of `presetCamera`. Lines carrying `CameraAngle` 0 are not one shot: paired frames
show the close-up, the over-the-shoulder and the two-shot on different lines, and the choice is made
before `006306e0` (it arrives through the queue at `this+0x124`). The choice is a fixed table at `+0xa8`
walked one row per line from a seed set at `0059f220` (rows 1,3,1,3,2,2,1,3,1,2,1,2,1,3,2,3,1,1,1);
`game/DialogueShots.h` follows it, checked on `end_trask01` and `tar02_postraid`. The follow camera comes from `camerastyle.2da`
by ARE `CameraStyle` (retail reads at `00508c50`): the eye is `distance` behind the creature and
`height` above its camerahook, looking `90 - pitch` degrees below level, measured on four styles. A static
camera's projection fovy is its GIT `FieldOfView`: read on retail at 50, 55 and 45 in `tar_m02aa`, and at
55 on cameras 5 and 9 of `end_m01aa`.
`CamVidEffect` is -1/0 only in the 1,135-DLG corpus (45,396 / 39, 0
non-default), so non-default effect semantics are evidence-based out of scope.

A textless DLG entry that pauses the conversation holds: `k_ptar_shoot` on the third entry of
`tar02_preraid` calls `ActionPauseConversation` and, 1.08 s later, `SetDialogPlaceableCamera(5)`, then
resumes after a delay. On retail the entries of that conversation land on cameras 1, 3, 4, 5, 6, 2, 8 at
0.8, 6.2, 15.8, 17.0, 21.3, 30.0 and 32.2 s, with the eyes equal to the engine's to 3 decimals. `GetObjectByTag`
lowers its tag (`005e6080`), and `k_ptar_sithtalk` starts the conversation on the trigger's target
placeable `trooper1_invis`.

Each line turns its speaker and listener toward each other (`006306e0`). Logged live on `tar02_preraid`:
creatures with `appearance.2da` `headtrack` 0 face the other exactly; the PC (`headtrack` 1) turns only as
needed to keep the other within `head_arc_h`, and its head follows the other's `camerahook` on `hturn_g`,
clamped to `head_arc_h` and `head_arc_v`, within 10 m, blend time 0.25 (`006146e0`, `00487190`, tick
`00481dc0`). `SetLockOrientationInDialog` skips the creature, `SetLockHeadFollowInDialog` makes it face
fully. Starting a death clip plays `appearance.2da` `DeathVFX` (`0063eeb2`), 4034 on the war droid.

That effect (`v_drdexpld_01`) throws solid pieces: emitters with a `chunk` model and no sprite. The engine draws each
particle as that model, tumbling, in the emitter's start colour. Inferred from frames of the retail fight; retail's
chunk path was not read.

## 7. Dangly, saber, light and emitter nodes

Dangly nodes (`type & 0x100`) carry a 28-byte header after the trimesh: constraint offset and count,
`displacement`, `tightness`, `period`, and an unused danglyverts pointer. Per-vertex constraints are floats in model
order.

Saber nodes (`type & 0x800`) carry a SaberHeader after the trimesh with vertex, UV and normal offsets. The 22 shipped
saber MDLs have stride 0 trimesh headers but valid 352-vertex, 24-face SaberHeader geometry, with no constraints or
springs.

Light nodes (`type & 0x02`) and emitter nodes (`type & 0x04`) animate these controller types:

- light: 76 colour, 88 radius, 96 shadow radius, 100 vertical displacement, 132 alpha, 140 multiplier;
- emitter: 80/84/216/220-228 alpha and percentage curves, 88 birth rate, 92 bounce, 96 combine time, 100 drag,
  104 fps, 108/112 frame bounds, 116 gravity, 120 life expectancy, 124 mass, 128/132 Bezier, 136 rotation,
  140 random velocity, 144/148/152/156/232/236 sizes, 160 spread, 164 threshold, 168 velocity, 172/176 xy size,
  180 blur length, 184-200 lightning, 240 random birth rate, 252 target size, 284 colour mid, 380/392 colour
  end and start.

Each controller keeps its native column count and is interpolated linearly, clamped to the first and last key.

## 8. The list of running clips

Both games work the same way (start: K1 `00485bd0`, K2 `004e3270`; every frame: K1 `00486670`, K2 `004e1d40`). An
object has a list of running clips and a pose. **Every frame each clip, the oldest first, moves the pose a part of the
way towards its own**: `value = value * (1 - weight) + clip * weight` for everything it has keys for, by slerp for
turns (K1 `00483330`, K2 `004dea20`). Nothing sets the pose back. So a value that no running clip moves stays as the
last one left it, and how far a blend has come depends on the frame rate: 0.067 s into a blend of 0.25 s, 47% of the old
pose is left at 60 frames per second and 64% at 30.

A run holds the clip, speed, flags, previous time, time, weight, blend time, scale of positions, and whether it is done:

| flag | meaning |
|---:|---|
| 1 | plays once |
| 2 | full weight at once, no blend |
| 4 | tells its owner about every round |
| 8 | overlay |
| 0x10 | takes over the time of the clip below it |
| 0x20 | waits until the one before it ends |
| 0x40 | may run twice |
| 0x80 | ends the clip now |
| 0x200 | follows a LIP track |
| 0x400 | fades the clip out; it no longer repeats |

- **Start.** A clip that already runs keeps its time and weight, gets the new speed and flags and goes to the top of its
  layer. A new one starts at weight 0 with the clip's `transition` as its blend time. A clip that isn't an overlay
  removes all others of its layer at once, so it blends against the pose they left. Overlays lie above it.
- **Time** grows by `frame time * speed`. A loop past its end goes back by one length. A single clip stops at its end.
- **Weight** grows by `frame time / blend time` up to 1. At its end, or when it fades out, a clip loses twice that per
  frame, is done when nothing is left, and else gains one part back. A done run leaves the list one frame later.
- **Events** fire when their time lies after the last frame's and up to this one's (K1 `004826b0`, K2 `004dd380`).
- Far from the camera, only the upper 12 or 8 levels of a creature's tree move (`00483d80`).
- K2 can hold a pose while time goes on (object `+0x1f8`). A scale key on a mesh of one of its lightsabers also makes
  the mesh visible (`004dea20`).

Who starts them: `0069e420` plays talking and similar rows of `animations.2da` as overlays (flag 8, or 0x400 to end
them) and `0069e8d0` the others as base clips; `006993b0` starts every clip on the body and the head. Animations that
take over the place in the world (rows 1200 to 1327, 1600 to 1727) start without a blend.

**Following a target** (K1 `00487190`, `00481dc0`, K2 `004dca80`, `004dbac0`). Heads follow whom they talk to by a clip
that the game makes on the fly, with one node, `hturn_g`, and two keys 0.25 s apart: the turn that the node has now and
the one it wants. It sets out anew in every frame, so each frame goes `frame time / 0.25` of the way. The wanted turn is a
yaw and a pitch: the node's forward direction turned level towards the target gives the yaw, the height of the target over
the node the pitch. Both stay within the limits of the creature and within 89 degrees. The clip lies on top of everything
else, spoken lines included. When the target stands farther away than 10 m, the turn stays and loses its weight in 0.25 s.

`ke-anim` gives the same poses from a list of what plays since which step, without keeping a pose. It counts in steps of
1/60 s. Checked by running the functions of both executables in an emulator, on their own files, with random starts,
overlays, fades and spoken lines: 21,286 poses of 600 models of K1 and 21,375 of K2. All but 36 agree within 2 mm per
metre and 0.002 radians. The 36 are 22 poses with a finger tip or a tongue up to 2.8 mm off (the turns that the original
leaves out), 7 of a door lock exactly half a turn from its goal, where rounding picks the direction, and 7 after a clip
that was started again in the very frame in which it had ended, which the original wakes up instead. A head that follows
a moving target for 145 frames is never more than 0.00004 off in either game.

### Where the C++ engine differs

It is not a reference for these: it ignores the animation scale; binds nodes by number alone; lets a scale move the
node itself and not its children; leaves packed turns longer than 1; knows no `default` clip; and blends two running
clips in world space instead of the pose against one. Its poses of single clips are the same otherwise: 34,731 of 35,060
compared poses of 566 models are equal within 0.2 mm, and the others are these cases.
