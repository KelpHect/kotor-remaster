# Dantooine: the plan of the remaster

The goal: every area of Dantooine is made again as it would be made today, down to pots, roots and insects, and stays
the place that players know. This file is the plan by which the lanes build it. It covers the eight areas of KOTOR I
(`danm13`, `danm14aa` to `danm14ae`, `danm15`, `danm16`); KOTOR II has a short chapter at the end.

## Rules for everything that is added

- Classic doesn't change by a single pixel, and neither look changes what happens in the game: walkmeshes, positions,
  triggers, scripts, fights and saves stay as they are. Nothing new may look solid where one can walk, look like a way
  where there is none, or hide a door, a person or something to pick up.
- The composition, landmarks and mood stay. Within that there is no limit: where making a thing anew gives more than
  refining the model of 2003, it is made anew (rooms, buildings, land, plants, machines).
- Lore comes first, in this order: SWTOR, KOTOR's own art, the texts of Legends. What is our own choice says so.
- Clear air: no fog for mood, no blinding shafts. Night is dark, not a blue day. Nothing glossy that isn't polished.
  Nothing that looks like a filter.
- The gate, for each area: first the list of what looks worse than Classic, region by region at full size; while it has
  an entry, the area isn't done. Then somebody who sees both without labels picks ours at first glance, and it stands
  beside the pictures of our blog post.

## 1. What is there

Read from the installed game: every room model, placeable, door, creature, lamp, emitter, sound and walkmesh, with the
distance of every piece of a mesh from the ground that one can walk on. The raw lists and pictures stay outside the
repository.

### The areas in numbers

Triangles and texel density leave out the sky domes and the far land. "Pixels/m" is how many pixels of its texture a
metre of surface within 12 m of the player gets; a surface of today has 500 to 1000.

| Module | Place | Walkable ground, m² | Room triangles | Pixels/m | Things | Doors | People and beasts | Lamps in models | Sounds |
|---|---|---|---|---|---|---|---|---|---|
| danm13 | Enclave | 6,700 (84 % stone) | 65,500 | 180 | 8 | 18 | 29 | 156 | 11 |
| danm14aa | courtyard before the Enclave | 25,300 (90 % grass) | 38,800 | 100 | 15 | 6 | 22 | 13 | 6 |
| danm14ab | Matale grounds | 104,900 (98 % grass) | 56,100 | 85 | 3 | 2 | 15 | 16 | 11 |
| danm14ac | grove | 15,900 (99 % grass) | 51,500 | 135 | 6 | 0 | 23 | 6 | 4 |
| danm14ad | Sandral grounds | 22,400 (93 % grass) | 39,800 | 100 | 8 | 4 | 15 | 7 | 6 |
| danm14ae | crystal cave | 990 (earth) | 20,500 | 110 | 27 | 0 | 10 | 13 | 3 |
| danm15 | ancient ruin | 2,640 (stone) | 46,700 | 145 | 32 | 7 | 5 | 3 | 9 |
| danm16 | Sandral estate | 1,950 (stone) | 44,200 | 185 | 14 | 22 | 17 | 144 | 8 |

A modern game spends on one tree what a whole area has here.

Light is painted into the lightmaps (half to all of the near surfaces have one) and into several textures: the earth
banks and the bark are painted with their own shade from above, which fights light of our own (lane relief).

## 2. Models to make, the most frequent first

Each has one of the four roads of TODO.md (R4): **relief** (the original's mesh with better surface maps), **rework**
(the original's mesh made into one better mesh, new UVs, its texture painted anew on that base), **new** (made by us
from nothing) or **keep**. Kept as they are: walkmeshes and the invisible helpers of scripts, datapads and bags too
small to be looked at, and the screens with their pictures of writing.

Sizes are bounding boxes in metres (height first where it matters), counted within 12 m of walkable ground. A new
model keeps the place, the height, the width at eye level and the outline of what it replaces, so that nothing that one
could walk past or hide behind changes. Each model wants levels of detail and a distant stand-in: the same things stand
on every horizon.

| # | Model | Road | Where and how often | Size | What makes it recognisable | Make |
|---|---|---|---|---|---|---|
| 1 | Blba tree (textures `lda_bark04`, `lda_leaf02`, nodes `bendytree*`) | new | 80 near trunks: 14ab 24, 14ac 22, 14ad 13, 13 10, 14aa 9, 16 2; 2,800 leaf cards of 16 triangles | 5.3 to 6.8 high, crown 6.4 to 10 wide, trunk 2 to 3 at the belly | a swollen, bottle-shaped trunk with flaring root buttresses; tawny bark in upright ridges; a few thick, nearly level limbs; a flat, open crown of small olive-yellow leaves in flat fans; thorns (lore) | 4 full trees, 1 old giant, 1 young, 1 dead or broken; bark, leaf and thorn set |
| 2 | Standing stone (`lda_rock06`, tall) | new | 171: 14ac 55, 14aa 38, 14ab 31, 14ad 29, 13 19 | 2.8 to 6.7 high, 2 to 5.6 wide | a leaning blade of rock with a rounded or slanted top, pale grey-green, thick with yellow-green lichen and moss | 6 stones that can be turned and leant, each with a foot of rubble and grass |
| 3 | Boulder (`lda_rock06`, low) | new | 82 of 0.8 to 2 high and 38 smaller | 1.7 to 7 wide | a flat, rounded, half-sunk stone with the same lichen | 8 stones from fist to car size |
| 4 | Earth bank (`lda_rock04`) | relief | the wall of every outdoor area: 55 near runs, the largest thing on screen after the grass | 5 to 13 high (to 24), runs of 30 to 150 long | a lip of turf that hangs over, upright water-carved flutes of pale earth, a dark foot; a curved "frozen wave" outline | displace and dress the original's own mesh (lane relief or a generator), and make kits for it: overhanging turf, hanging roots, fallen clods, stones at the foot |
| 5 | Meadow grass (`lda_grass2`, the area's grass) | new | all 164,000 m² of walkable grass | 0.3 to 0.9 high | thin straw-gold and rust blades with single lilac florets on tall stems | 6 tufts, 2 flower tufts, a short ground cover, seed heads |
| 6 | Shrubs and tufts (`lda_bush03`, `lda_leaf04`, `lda_ivy01`, `lda_ivy02`) | new | grove, estate planters, hanging greenery on the Enclave and estate walls | 0.5 to 1.5; ivy curtains 1.4 to 5 | low round tufts; long thin hanging strands of small leaves | 3 shrubs, 2 planter plants, 4 pieces of hanging ivy, roots |
| 7 | Door frames (`dor_lda01` to `03`) | rework | 50 doors | 2.3 x 2.9, 5 x 2.9 and 7.3 x 3 | `01`: orange slats with a diagonal brace and grey bands; `02`: the round-topped red-orange estate door with an oval; `03`: a broad wall of dark upright slats | frame, leaf, threshold, hinge or rail and panel of each, the leaf moving as the original's |
| 8 | Courtyard walls and coping (`lda_flr01`, `lda_wall01`, `lda_stone02`) | rework | all approaches and terraces of 13, 14aa, 14ab, 14ad | 0.5 to 1.5 high | rose-terracotta dressed stone with broad sloped copings and shallow niches; turf beds inside | a kit: straight, inner and outer corner, end, step, drain mouth, loose and chipped blocks |
| 9 | Concrete and wood wall kit (`lda_unwal07`, `lda_wall02`, `lda_wall03`, `lda_trim01` to `03`) | relief | Enclave and estate insides, the Enclave's outer drum | panels 2 to 3 wide, rooms 3 to 5 high | grey cast panels with rows of bolt holes; upright warm wood slats between grey frames; dark ribbed bands | panels, pilasters, cornices, skirtings, vents, cable runs |
| 10 | Lamps | rework | 160 light strips (`lda_lite01`), 48 post lights (`lza_lit01`), the estate's paddle lamps | strips 0.8 x 0.2; paddle lamps about 1.5 high | cool white bars in dark housings; two white half-discs back to back on an upright rod | one fitting of each with real glass and a glow |
| 11 | Ruin kit (`lrk_*`, `plc_rneoblsk`, `plc_rnepillr`) | rework | danm15; also the stones of the grove | obelisk 4.2 x 1.8 x 0.5; pillar 3.8 x 1.7 x 1.7 | dark violet-grey masonry; friezes of small repeated reliefs; round stepped balconies; pairs of round-headed fins beside doors | balcony, fin pair, door leaf, obelisk, pillar, frieze strips, broken flagstones |
| 12 | Broken ring of stones (grove, nodes `Box*`) | new | 14ac | slabs 1 to 3 | dark grey cut slabs, tilted flagstones, two squared pylons on sloped bases | weathered and broken blocks with moss in the joints (today they are flat boxes, the worst thing in the area) |
| 13 | Crystals and cave stone (`lda_crystal*`, `plc_knrthegg`, `lko_cliff01`) | new | danm14ae; 21 eggs | crystals 1.2 to 3.3 high; eggs 0.8 | clusters of long six-sided points in blue, green, red, yellow and purple; green leathery eggs; wet brown-grey rock | 5 crystal clusters with facets and inner light, egg with a torn one, stalagmites, stalactites, columns, rubble |
| 14 | Vehicles | rework | 5 landspeeders, 4 swoop bikes, a wreck | speeders 8.5 x 3 to 6.6 x 1.4; bikes 6 x 3 | blue, red and weathered orange hulls, twin prongs at the nose, open cockpit | rebuild from the original's outline: panels, vents, engines, lamps (lane sky lights them) |
| 15 | Small things | rework | footlockers 14, rubble 13, war flags 16 (ruin), benches 4, crates, bags, consoles | footlocker 1.2 x 0.6 x 0.4; rubble 1.4 x 1 x 0.5; flag 2.2 high | the shapes of the original, so that what can be opened still reads as openable | one new model each |
| 16 | Matale roof | rework | 14ab | towers about 8 across; masts 5 to 6 high | two round rose-stone towers with bundles of long grey masts and cylinders over a low roof with a band of lit windows | towers, masts, roof edge, window band, turf roof |

Creatures (kath hounds 1.6 high and 2.7 long, kinrath, droids, people) are skinned and animated and are not part of this
list.

Where a row says new, the original still decides place, height, width and outline.

### The trial of the rework

The bench of the courtyard before the Enclave (`plc_bench`, texture `plc_chair1`, one mesh of 56 triangles, 1.4 x 0.5
x 1 m). Every player passes its four places on the way to the Enclave, sees it from a step away, it never moves, has
one texture and no writing, and it stands 31 times in six modules of the game. Proof: beside Classic from two metres,
in both looks, its outline from the front and the side unchanged. The footlocker (`plc_footlker`, one texture, 200 in
41 modules) is the thing to take second: it is seen far more, but its lid moves, which tries the step with bones.
