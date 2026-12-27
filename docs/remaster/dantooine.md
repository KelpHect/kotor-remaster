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

### Textures, lamps, sounds and effects

- **Textures.** Most are 512 x 512, the foliage 128 x 128, the water 64 x 64. Nearest and most seen: the meadow ground
  (`lda_grass07`, about 19 pixels a metre), the earth banks (`lda_rock04`, 81), the leaf cards (`lda_leaf02`, 54), the
  paving (`lda_flr01`, 150), the ruin's stone (`lrk_*`, 120 to 135), the bark (`lda_bark04`, 60). A surface 2 m from the
  eye fills about 500 pixels a metre at 1440p, so every one of these is three to twenty-five times too coarse.
- **Light painted in.** Banks and bark have their shade painted from top to bottom; a light from the engine adds a
  second one. It has to come out (relief lane).
- **Lamps.** The lights in the models are nearly all indoors (about 155 in danm13, 145 in danm16, a handful outside).
  Outdoors the sun is all there is.
- **Sounds.** Each outdoor area has bird or animal calls, wind, a stream or fall and a speeder's idle; the Enclave has
  steam, room tone and droid chatter; the cave calls of kinrath and water; the ruin old computers, voices and rumbles.
  Nothing for insects, grass, leaves or footsteps on wet ground beyond the walkmesh's surface kinds.
- **Effects.** Flying creatures already circle in the sky of 13 and 14aa to 14ad (emitter `lun_birds`); mist at the
  Enclave's vents; dust in the cave and the ruin; drifting motes and falling leaves in the Sandral estate.

## 3. What it looks like today

Seen on 27 December 2026: 88 viewpoints in both looks (arrivals, doors, conversations, sounds, landmarks, four
directions in the open areas). The Remaster differs little from Classic, so what the plan gains comes from content.

**Worse than Classic, to be closed first** (the gate):

1. danm14ae, crystals: the glow is far too bright; green and blue turn into mottled yellow-white shapes and lose their
   facets.
2. danm14ae, the underground pool: a flat grey sheet where Classic is black.
3. danm13, dark rooms: the ceiling grates and the gaps between wall slats glint where Classic stays dark.
4. danm14ab, the masts on the Matale towers mirror more than before.

**Weak in both looks**, which new content has to mend:

- The earth banks are the biggest thing in every open view and look like a frozen wave: one streaked texture, a smooth
  outline, a sharp turf lip, no foot.
- Leaf cards read as brush strokes; from below, a tree is a flat net.
- Grass is evenly orange-brown with single florets; the ground under it is a tiled noise.
- The far land is one flat textured plane with visible edges.
- The stone ring in the grove is plain dark slabs and reads as a missing texture.
- The overhang of the courtyard's plaza is pure black underneath; the cave is so dark that the kinrath can hardly be
  seen.
- Landmarks that players stop for and that are built from a few dozen faces: the Matale towers, the Enclave's fins and
  saucer roof, the fin avenue to the ruin, the obelisks, the crystals.

## 4. What Dantooine is

Order of authority: SWTOR's picture of it, then KOTOR's own art, then the texts of Legends. Facts below are
paraphrased; a source in brackets, its address at the end of the chapter. "search only" means seen in a search summary
and not on the page itself.

| Subject | What the sources say | Where they disagree or are silent |
|---|---|---|
| Land | Rolling hills and wide fields, thinly settled (SJ). Grass plains with rivers, deep cuts and gentle hills; mountains and larger forests mostly near the coasts (JP). Rocks break out of the plain in striking groups that shelter small animals (JP). Far mountains around the SWTOR stronghold (SF). | No text gives soil colour or kind of rock. KOTOR's art: warm tan and brown. |
| Grass and flowers | Knee-high yellow-green grass that turns strongly lavender in the spring rains (JP). Lavender savannas (GB). Lichen and moss cover much ground (JP); a painkilling root, vincha (JP). | Lavender only on some continents (SW, search only); purple fields all year (SWG). KOTOR's own grass is orange-brown, KOTOR II's yellow-tan. No native flower is named anywhere. The plan keeps KOTOR's grass and reads the lavender as flowers in it, as our blog scene did. |
| Blba tree | Hardy, centuries old, hard to uproot; families marry under old ones (TC). The planet's one sizeable native plant, few leaves, mostly alone by boulders (JP). Short, thorny, dense wood (SW, search only). | Forests of blba between estates (GB). No height, leaf shape or leaf colour: KOTOR's art decides. |
| Crops and farms | Kibla greens and yot beans, lately also fast crops from off world (SJ); triticale, pasture, moisture farming (JP); cane syrup (SB). Farm pieces of the SWTOR set: melon and tall fruit crops, plowed soil, plow, harvester, cargo carrier, silo, stone wall, fence, collapsed well (SD); vaporator, corral, herder's hut (SFC). | No text describes a regional building style. |
| Animals | Kath hound, a pack hunter, usually tame, unusually fierce in KOTOR's days (game, SB). Iriaz, a grazer of about 1.5 m, gazelle build, green hide, two head and two shoulder horns (JP). Brith, a flying ray of 3 to 4 m, black back, white belly, eats flying insects (JP). Kinrath in damp caves (JP). Also fabool (a balloon-like flyer), thune, bol, piket, quenker, huurton, voritor, snakes that come out at dawn and dusk (JP, SWG). Mace flies and mantis-like insects (JP). | Cannoks and bomas are not Dantooine's. No fireflies or night birds are named. |
| Weather and sky | Mild, mostly dry; spring rains turn the steppe to mud (JP). Day of 25 hours, star Dina (RPG). Two moons: the larger lower and faintly violet, the smaller greenish (JP). | See docs/remaster/dantooine-sky-lore.md. |
| Jedi Enclave | Founded about 4000 years before the game, for the quiet and the crystal caves (SJ). By water; a round main building with long arms that is seen far across the plains; a welcoming east court; a round inner court with a great blba among raised ponds; a round council hall with a deep orange ceiling and light shafts with planting; a quieter western garden; vaults and archive below (JPx). Local stone and great fin-like stones around it (SW, search only). | KOTOR's own building agrees with almost all of it. |
| Ruins | The Rakata ruled here and left monuments (SJ); the ruin of KOTOR lies east of the Enclave and was thought to be a burial mound (game). | |
| Crystal cave | Winding passages with mixed crystals deep inside and a kinrath nest among them (JPx); the kinrath come for the crystals' light and warmth (game). | |
| Five years later | Bombed from orbit; the Enclave a crater with parts below intact; the Matale estate rebuilt as Khoonda by a landing port; salvagers, mercenaries, a thin militia, kath and kinrath unchecked (game); ruin overgrown in SWTOR's day (SJ). | The alien plants and crash site of SWTOR 7.8 came with a ship and are not native (WR). |

Nothing was found from the artists of KOTOR, and the printed reference books were not reached.

Sources: JP <https://www.jedipedia.net/wiki/Dantooine>; JPx: the pages Jedi-Enklave_(Dantooine), Kristallhöhle_(Dantooine),
Kinrath, Brith, Iriaz of the same wiki; SJ: <https://swtor.jedipedia.net/en/cdx/> (dantooine, dantooine-agriculture,
jedi-enclave-ruins, infinite-empire-dantooine, dantooine-enclave-restoration); TC
<https://torcommunity.com/database/codex/5swealE/blba+tree/>; SB <https://swtorista.com/codex/?type=beast>; SF
<https://swtorista.com/decorations/dantooine-farm-stronghold/>; SD
<https://swtorista.com/decorations/category/decorations/collections-decorations/dantooine/>; SFC
<https://swtorista.com/decorations/category/decorations/collections-decorations/farm/>; WR
<https://www.swtor.com/info/news/wreckage-on-dantooine-coming-with-game-update-7-8/>; GB
<https://www.gamebanshee.com/starwarskotor/worlds/dantooine.php>; SW <https://starwars.fandom.com/wiki/Dantooine>; SWG
<https://swg.fandom.com/wiki/Dantooine>; RPG <https://swrpggm.com/dantooine/>.

## 5. The areas

Places are x, y in metres in the area's own frame (north is +y). Road as in section 2; lights, effects and sounds are
**new** or **keep**. Every entry ends with what one sees when it is right, always beside Classic from the same eye.
Shared things (trees, stones, boulders, banks, grass, shrubs, doors, lamps) come from section 2 and are only placed
here. A new solid thing stands only where the walkmesh already keeps the player out.

### danm14aa, the Enclave courtyard

**Idea.** The front garden of the Order: warm paving and clipped water running from the door into a wild meadow with
old trees and standing stones. It is the player's first Dantooine and has to say wide, quiet and old at one look.

**Great views.** From the meadow south of the plaza (near 174,75, looking north-west): the Enclave's saucer and fins
between two blba, the larger moon above. From the ruin's door (341,80, looking north): the avenue of stone fins.

**From the sky lane:** a low warm sun from the side that grazes banks and stones, both moons over the Enclave, clouds
whose shadows cross the meadow, distant hills in place of the flat plane, and a night on which the stones stand against
the sky.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Earth banks around the whole area, broken into layers with stony foot, overhanging turf, roots, fallen clods | all edges | 5 to 13 m high | the largest thing in every view | model, surface | new on the original's outline | no straight streaks; a foot and a lip; nothing sticks into the walkmesh |
| Land beyond the banks: rolling ground with field lines, single trees, far hills | outside the area | to the horizon | the plane and its edge go | model | new | no edge or void from any walkable point, also from the plaza |
| Enclave building: stone courses, window bands, panel joints, drains, roof plates, the fins as great worked stones | west, round 100,140 | about 70 m across | the planet's landmark | model, surface | rework | outline unchanged from the meadow; joints readable from 10 m |
| Meadow: blade grass in clumps of several heights, worn patches along the paths, lavender florets in drifts, seed heads | 25,300 m2 | grass to knee, at most 0.5 m | most of the floor | plant | new | waves run through it in wind; no carpet edge at paving; bags and bodies stay visible |
| Nine blba on the near ground and those on the banks | (109,222) (71,212) (135,192) (96,125) (112,159) (187,68) (207,168) (81,79) (130,59) | 5.3 to 6.8 m | the planet's tree | plant | new | each differs; roots enter the ground; crown shape as before |
| Standing stones: weathered columns with lichen, moss at the foot, grass tufts, fallen chips | groups at (162,155) (246,109) (264,112) (155,179) (306,90) (146,137) (263,95) (172,67) | 2.8 to 6.7 m | landmarks, cover in fights | model, surface | new, same outline | same silhouette; lichen on the weather side |
| Plaza and paths: cut stone with chamfers, worn joints, sand in them, grass at the edge; the low walls and copings with their rose stone, caps and drain holes | paving south and east of the Enclave | 2,200 m2 | where conversations happen | surface, model | relief (paving), rework (copings) | joints cast shade; no tile repeats in one view |
| Under the overhang: a lit soffit with beams and two lamps | south edge of the plaza | about 20 m | today a black slab | model, light | new | structure readable by day, pools of light by night |
| Water: the channel with stone lining, clear shallow water over pebbles, the fountain's jet | channel x 132 to 158, y 0 to 222 | 0.2 m deep | the blog's promise, sound already there | effect, surface | relief (bed), new (water, water lane) | bed visible, sound and water meet |
| Ruin avenue: the fins as broken Rakata stone, carved faces half worn, rubble at the feet | east, 300 to 350, 60 to 110 | 3 to 8 m | says that something older lies here | model, surface | rework | reads as the same stone as inside danm15 |
| Rock outcrops with small animals' hollows | by the banks, off the walkmesh | 1 to 3 m | lore's rocks of the plain | model | new | none on walkable ground |
| Two parked landspeeders: panels, seats, intakes, dust, a settling light under them | (170,150) (157,128) | 4.4 x 2.3 m | seen at arm's length, players know them | model, surface | rework | shape and colours as before |
| Benches | (110,79) (133,101) (112,146) (112,132) | 1.4 x 0.5 x 1 m | the trial of section 2 | model | rework | as section 2 |
| Rubble heaps | (238..261, 96..112) | to 1 m | one mesh repeated | model | new | three variants, same footprint |
| Doors to the Enclave (four) and to the ruin | (98,173) (109,184) (109,94) (98,104) (344,74) | 2.3 to 5 m wide | every player stands before them | model, surface | rework | frame, seams, a threshold with wear, one lamp each |
| Life at the small scale: insects over the flowers, leaves dropping under the trees, dust where speeders idle | meadow, trees | | see section 6 | effect | new | seen near, gone at 20 m |
| Lamps at doors, bench lights, path lights low at the paving's edge | plaza and doors | | night has to be walkable | light | new | dark night with warm pools; the way is clear |
| Sounds: grass in wind, leaves, insects by day and by night, water at the channel | where the thing is | | what is seen is heard | sound | keep, plus new | the old calls still heard |

### danm13, the Jedi Enclave

**Idea.** A house of quiet study built around living trees: pale stone and warm wood, daylight falling in through
planted wells, lamps that are few and soft. Outside is always present: sky above the courts, wind at the doors, green
against stone.

**Great views.** The council chamber from its entry (107,45, looking south): the ring floor, the orange ceiling discs,
the trees behind the seats. The round inner court with its two trees (from 95,89). The landing court with the ship
under open sky.

**From the sky lane:** the sky above the open courts and the landing pad, sun that reaches the planters and draws a
slow line across the floor, moonlight at night.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Wall kit: stone drums with courses and joints, plinths, cornices, wood slats as real slats with a shadow gap, vents, cable covers | all rooms, 6,700 m2 floor | walls 4 to 8 m | the frame of every view | model, surface | new (kit on the original's planes) | no flat painted wall within 5 m; rooms keep their size and doors |
| Floors: large stone tiles, inlaid rings in round rooms, wear at doorways, a faint damp sheen near planting only | all rooms | | a fifth of the screen | surface | relief | nothing mirrors; tiles do not repeat visibly |
| Council chamber: the painted tree pictures become planted alcoves under light shafts, the seats real, the ceiling rings with coves | about (107,31) | hall about 30 m | the game's most remembered room, and what lore describes | model, plant, light | new | masters sit where they sat; trees behind, not in front |
| The great trees of the inner courts in raised stone ponds with water, moss, fallen leaves | court at (81,93) and the western one | 6 m and more | the Enclave's heart | plant, effect | new (tree), rework (planter) | planter's footprint unchanged, water only inside it |
| Landing court: paving with markings without writing, fuel lines, a low parapet with view over the plains | round (193,81) | about 60 x 40 m | arrival and departure | model, surface | relief, plus new beyond the parapet | the ship and the ramp untouched |
| Ceilings: beams, grilles that stay dull, light wells with sky | all rooms | | seen in every conversation shot | model | new | no glint (see WORSE 3) |
| Hanging ivy and creepers where courts are open | drum walls of the courts | 1 to 4 m long | life on stone | plant | new | sways; never across a door |
| Door frames and leaves: 18 doors, jambs, sills, a small status lamp, seals | every door | 2.3 to 5 m | the most seen made things | model | rework | opening and closing as before |
| Furniture: footlockers, chairs, the repair table, the training computer | (55,62..77) (56,40) (80,41) (79,50) | 0.4 to 1.5 m | handled from near | model | rework | shape and screen as before; usable things still stand out |
| Garden beds with herbs and small flowers, seed trays, watering droid's rail | western court, off the walkmesh | beds 0.5 m high | the Enclave's gardens of lore | plant, model | new | no bed where one walks |
| Small things of study: datapads on benches, scrolls in wall niches, meditation mats, pots, a training remote on its stand | niches and ledges | 0.1 to 0.6 m | people live here | model | new | nothing looks like something to pick up: in niches, behind rails |
| Lamps: strip lights of the benches and planters, wall lamps, soft ceiling coves | about 155 lights | | today flat | light | keep places, new fixtures | dark corners stay dark, faces are lit in conversations |
| Dust in the light shafts, moths at the lamps at night, steam at the vents as now | shafts, lamps, (200,66..85) | | stillness with movement | effect | new, keep | seen only close |
| Sounds: water in the ponds, leaves, far voices of training, wind at the outer doors | | | | sound | keep, plus new | never over dialogue |

### danm14ab, the Matale grounds

**Idea.** Working land of a rich family: open meadow, a deep-cut stream, and on the rise the house with its two rose
towers. It should look wealthy, tended near the house and wild at the banks.

**Great views.** The house from the meadow before it (from 373,133, looking south-west): towers, masts, the band of
lit windows, the sun behind. From the bridge along the stream.

**From the sky lane:** evening sun behind the towers, long shadows over the meadow, the larger moon low, clouds that
move, far farmland and hills.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Banks, meadow, trees, stones, land beyond | all 104,900 m2; trunks from x 100 to 550 | as section 2 | the largest area | model, plant | new | as courtyard |
| Far fields outside the banks: plowed strips, tall crops, a harvester droid at work, a silo, vaporators, stone walls, fences | beyond the banks, seen over them | silo 8 m, vaporator 3 m | the Matales farm; today nothing shows it | model, plant | new | out of reach; no light or shine that draws the player |
| Matale towers: rose stone in courses, window bands with depth, masts with stays and small red lamps | about (340,100) | towers about 8 m across | the landmark of the area | model | new on the outline | silhouette as today, windows lit at night |
| House front, doors, terraces, planters and copings | (333,99) (350,116) | | where the players talk and fight | model, surface | rework | planters hold trimmed plants; the walkmesh untouched |
| Gardens in the raised beds: clipped hedges, flowering shrubs, a small water basin with a sound | planters off the walkmesh | to 1 m | wealth | plant, effect, sound | new | doors stay clear to see |
| Stream: stony bed, wet edge, reeds, clear water, foam under the fall | x 224 to 290 | across the area | today dark and flat | effect, surface, plant | relief, new | depth readable; bridge unchanged |
| Bridge and its rails | over the stream | | crossed every visit | model, surface | rework | outline unchanged |
| Landspeeder, swoop, pack at the Duros' camp; a cold fire, crates | (193,156) (199,158) (194,159) | | the raiders' camp; war's leftovers | model | rework, new (fire) | the pack still reads as something to open |
| Scorch marks, a broken fence, a burned field corner near the camp | by (195,160) | decals | the raids the story tells of | surface | new | flat, not solid |
| Matale droid and war droids | (322,105) | | characters | | keep | |
| Lamps: at the doors, tower masts, path posts beside the paving | house | | night | light | new | warm windows, dark fields |
| Sounds: farm machine far off, stream, fall, roof wind | | | | sound | keep, plus new | far and quiet |

### danm14ac, the grove

**Idea.** The oldest, quietest place of the planet outdoors: blba trees and tall lichened stones round a stream that
falls from the bank. Something is wrong at its far end, where the fallen ruin stands and the kath are restless.

**Great views.** The stream with its row of stones up to the waterfall (from high at 330,395, looking north-east). The
ring of broken stones when one enters it (about 441,382).

**From the sky lane:** flat grey-gold light under high cloud, mist only on the water, brith against a bright west.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Ring of broken stones: today plain dark slabs; remade as the fallen Rakata shrine, carved, cracked, half sunk, moss and dead grass, a darker stain in the soil | about (441,382), 37 pieces, and the ruins about (373,344) | to 4.4 m | the worst thing in the area and the place of Juhani's fight | model, surface | new on the same footprints | stone reads at once; the fight's ground is as clear as before |
| Great blba: the densest planting of trees, some ancient ones with swollen trunks and hollows | 22 near trunks; (381,435) (332,344) (448,384) (269,387) and others | to 8 m, crown to 10 m | "grove" | plant | new | under the crowns it is shaded, the path visible |
| Standing stones by the stream and in the ring, leaning, with offerings' remains worn to nothing | groups at (374,403) (292,381) (351,448) (326,411) (403,445) | 2.8 to 6.7 m | the grove's rhythm | model | new | same outline |
| Waterfall: layered sheets, spray, wet dark rock, a pool edge with ferns | (351,450), 57 to 69 high | 12 m | the eye's goal | effect, surface | new (water lane) | moves, sounds, no blinding white |
| Stream and bed, stepping stones outside the walkmesh, roots into the water | x 299 to 361 | | | surface, plant | relief, new | clear water over stones |
| Undergrowth: ferns, shade flowers, mushrooms on fallen wood; fallen leaves under crowns | under the trees | to 0.4 m | a grove's floor differs from the meadow | plant | new | bodies and packs stay visible |
| Raiders' camp with speeder; the two dead Mandalorians' gear; kath lairs as trampled grass and bones | (349,360) (439,377) | | the story told by the ground | model, surface | rework, new | nothing looks lootable that is not |
| Motes and falling leaves in the crowns, birds that fly up far off | grove | | | effect, animal | new | near only |
| Sounds: fewer birds, wind in leaves, water | | | the quiet is the mood | sound | keep, plus new | |

### danm14ad, the Sandral grounds

**Idea.** The other family's land, closed and watchful: a stream and bridge before a walled, lamp-lit estate with a
ship on its roof. Its meadow is rougher and more trampled than the Matales'.

**Great views.** From the meadow east of the stream looking west over the bridge to the estate and its ship (about
420,150). The gap between the banks at the north gate that opens to the plain.

**From the sky lane:** late dusk, the estate's lamps against it, both moons.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Banks, meadow, trees, stones, land beyond | 22,400 m2 | as section 2 | | model, plant | new | |
| Estate front and roof: walls in courses, barred windows, security posts, the parked ship made in full | x 310 to 355, y 100 to 160 | front about 40 m, ship about 20 m | landmark and goal | model | rework (front), new (ship) | outline as today; doors at (337,139) and (354,122) easy to find |
| Courtyard planters with trees and basins | before the doors | | ties to the inside | plant, model | rework | |
| Bridge, stream, fall | x 391 to 410 | | | surface, effect | relief, new | |
| Wrecked swoop camp: bent frames, oil with a dull sheen, crates, tarp on poles outside the walkmesh | (471..481, 106..113) | | the camp of the raiders | model | rework (bikes), new (tarp) | the footlocker, case and bag still read as openable |
| Fences and a watch mast along the banks' tops | above the banks | 2 to 10 m | a family at odds with its neighbours | model | new | unreachable |
| Lamps at doors and on posts; windows | estate | | | light | new | the brightest warm point of the planet at night |
| Sounds: stream, fall, vents, a far generator | | | | sound | keep, plus new | |

### danm14ae, the crystal cave

**Idea.** A wet black cave that the crystals light: each cluster a small room of its own colour, the kinrath's eggs and
silk between them. Dark between, never unreadable.

**Great views.** The first cluster seen from the passage (from 107,185); the pool with the blue crystals mirrored.

**From the sky lane:** only the daylight at the mouth.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Fix the two WORSE entries first: crystal glow and pool | | | the gate | light, surface | | nothing worse than Classic |
| Cave walls and floor: layered wet rock, flowstone, columns, stalactites above head height; today a ruin floor texture and a rock wall texture | 990 m2 of ground | 3 to 8 m high | the whole view | model, surface | new on the original's walls | no flat plane; no new obstacle below 2.5 m over the walkmesh |
| Crystal clusters: true faceted crystals, clear with light inside, small ones along the cracks | six usable clusters in five colours, and small ones | 0.2 to 2 m | why one comes | model, light | new | facets and hue seen; the usable ones stand out as today |
| Pool: clear black water with a true mirror of the crystals, pale pebbles at the rim, drips with rings | x 100 to 122, y 168 to 181 | 296 m2, 1.9 m deep | | effect | new (water lane) | the mirror shows the crystals |
| Kinrath eggs as leathery shells with a faint inner glow, silk on walls and between columns, shed husks | 21 eggs at (106..126, 180..200) | 0.8 m | their nest | model | rework (eggs), new (silk) | breakable eggs behave as today |
| Roots from the plain hanging through cracks, pale cave moss, fungus with a weak light | ceiling and damp corners | | the surface above | plant | new | above the walkmesh |
| Small life: cave insects on the walls, a few winged things at the mouth | walls | 0.05 m | | animal | new | seen only close |
| Fill light: a low cold bounce so that rock forms and kinrath are just seen | all | | today unreadable | light | new | a kinrath at 8 m is seen |
| Sounds: drips where drops fall, water, kinrath, deep air | | | | sound | keep, plus new | |

### danm15, the ancient ruin

**Idea.** A Rakata hall that has stood sealed for thousands of years: exact stone, deep carving, a power that still
hums. Dust and silence until the machine at the far end wakes.

**Great views.** The long hall from the entry (147,92, looking north). The star map opening.

**From the sky lane:** nothing; light comes from the ruin's own sources and the open door.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Stone kit: blocks with tight joints and broken corners, carved friezes with real depth, the stepped balconies and corbels | 2,640 m2 floor | halls 6 to 12 m | 47,000 triangles of flat carving today | model, surface | new on the original's forms | carving casts shade; rooms unchanged |
| Floor: large worn slabs, dust drifts at the walls, footprints of the first visitors | all | | | surface | relief | matte |
| Star map and its stand | (148,191) | | the planet's turning point | model, effect | rework | shape and opening as today |
| Obelisks, pillars, computers, the flags of the corpse's kit | 32 things | 0.5 to 4.2 m | | model | rework | usable ones still read as such |
| The fins by the doors and seven doors | | | | model | rework | |
| Droids: the old overseer and the guardians | (147,135) and the sides | | | | keep, relief | |
| Cracks with roots and one thread of daylight, fallen blocks outside the walkmesh | ceiling, corners | | age | model, plant | new | the blocks do not look passable or blocking |
| Light: faint violet from seams in the stone, the map's blue, the player's side dim | | | today an even grey-violet | light | new | depth: three planes of brightness |
| Sounds: hum, far stone, voices as now; dust falls | | | | sound, effect | keep | |

### danm16, the Sandral estate

**Idea.** A rich farming family's house, lived in and on edge: red wood, round doors, paddle lamps, a tended court with
two trees, and behind the doors the rooms of a father, a daughter and their prisoner.

**Great views.** The court with its two trees from the entry (45,31, looking north).

**From the sky lane:** sky through the opening above the court; night outside the windows.

| What | Where | Size | Why | Work | Road | Right when |
|---|---|---|---|---|---|---|
| Wall kit: wood slats and panels with depth, stone base, round-topped door frames | 1,950 m2, halls of 3 to 4 m | | every view | model, surface | new on the original's planes | warm, matte; no glossy wood |
| Court: the two trees in stone beds, basins, fallen leaves, moths | (40,40) (50,40) | 5 m | the heart of the house | plant, model, effect | new, rework | |
| Floors and rugs with our own patterns | all | | homes have rugs | model, surface | new, relief | rugs flat |
| Doors (22) | all | 2.3 to 5 m | | model | rework | opening as today; locked ones read as before |
| Furniture: footlockers, large lockers, beds, desk, computer panel, power conductors | 14 things and in-room meshes | | handled from near | model | rework | |
| A lived-in house: plates and jars on shelves, boots by a door, farm tools in a rack, plant pots, a child's drawing replaced by a toy skimmer | walls and corners off the walkmesh | 0.1 to 1 m | who lives here | model | new | nothing looks like loot |
| War droids and their wreck | | | | | keep, relief | |
| Lamps: the paddle lamps as fixtures, soft pools, dark between | 144 lights | | today flat and even | light | new fixtures | faces lit, corners dim |
| Sounds: court birds, clock-like machines, voices behind doors | | | | sound | keep, plus new | |

## 6. What was never there: the life of the place

Ordered by what a player gains. None of it has collision, can be clicked, is known to scripts or saves, or stands where
it hides a person, a door or a thing: it is drawn only (`content/scenes`, scatters and things with `passable`).

| # | Life | What it adds | Why it cannot disturb the game |
|---|---|---|---|
| 1 | **Wind** through grass, leaves, ivy, cloth and water, in gusts that cross the meadow | the plain becomes alive in every outdoor view | drawing only; nothing moves that has collision |
| 2 | **Sky life:** brith as true flying rays where the game already flies its birds, flocks that rise far off, a few small birds hopping on copings and banks that fly up | scale and distance; lore's animals | above head height or out of reach; no names, no health bars |
| 3 | **Flowers** in drifts, lavender first, with a few other small colours by water; one season, the end of the spring rains, with fresh and seeding plants side by side | the planet's colour | low, passable, kept a metre from anything usable |
| 4 | **Insects:** motes over flowers by day, mace flies over water, moths at lamps at night, mantis-like ones on stones | life at arm's length | a few pixels; fade with distance |
| 5 | **Farms at work** beyond the banks: crops moving, a harvester droid on a far field, vaporators with blinking lamps, smoke from a far homestead | the planet is lived on, as the story's quarrels need | outside every walkmesh; no dialogue |
| 6 | **Grazers far off:** iriaz on the distant plain, small thune trains near the far farms | lore's animals keep their distance | beyond the banks, never near enough to seem a fight. The areas hold walks for iriaz in 14aa and 14ab (waypoints); whether a script puts animals on them was not checked. If the game does, only their models are replaced |
| 7 | **Running water:** wet banks, foam, reeds, small shadows of fish (our invention; no source names fish) | streams worth stopping at | water stays where the original has it |
| 8 | **Lights of evening:** lit windows with shadows of furniture, path lamps, a lamp on the harvester, the Enclave's soft coves | night has places | light only; night stays dark between |
| 9 | **Gardens** of the Enclave and the estates: beds, herbs, pots, a watering droid on its rail behind a parapet | the Jedi tend what they live in | off the walkmesh |
| 10 | **Day and night** as the sky lane offers it: the same places under morning, noon, dusk and two moons | a reason to come back | the game has no time of day of its own here; scripts never read ours |
| 11 | **What the war left:** scorch marks, a broken fence, an abandoned cart, the raiders' cold fires; the Republic's wars are far, the raiders are near | the story in the ground | flat or outside reach |
| 12 | **Weather:** a passing shower with wet paving and drips, rare | variety | drawing only; never during a fight, when it could hide someone |

## 7. The seams between the areas

How the game joins them (all without a loading screen once the streaming of ADR 0006, decision 5, exists):

| From | To | Gate (x, y) | Arrival in the other | Width | Arrival minus gate |
|---|---|---|---|---|---|
| 14aa | 14ab, west | 169,69 | 151,164 | 7 m | -18, +95, +4 |
| 14aa | 14ab, east | 287,54 | 501,131 | 9 m | +214, +77, +4 |
| 14ab | 14ac, west | 139,98 | 285,431 | 8 m | +146, +332, +50 |
| 14ab | 14ac, east | 513,45 | 408,435 | 15 m | -105, +390, +56 |
| 14ac | 14ad, west | 278,384 | 357,203 | 6 m | +79, -181, -3 |
| 14ac | 14ad, east | 371,348 | 528,150 | 7 m | +157, -198, -6 |
| 14ad | 14ae | 563,117 | 15,153 | 4 m | -548, +36, -47 |

Each has its way back; 14ab to the grove's west side runs a script of its own (`temp_transition2`), which must run at
the crossing as today. The doors: danm13 `dan13_door03` to the courtyard (locked until the story opens it) and the
Ebon Hawk's ramp by a trigger; courtyard `man14aa_door03` to the Enclave and `man14aa_door04` (locked) with the trigger
`dan14_tombtrig` to the ruin; Sandral grounds `dan14ad_door01` and `door02` to the estate, and back by
`dan16_door03` and `door04`; the ruin back by `man15_door02`.

- **The outdoor areas have no common map.** The two gates between a pair of areas give offsets that differ by 80 to
  260 m, so one placing cannot join both. No turn is needed: one walks south out of one and south into the next.
- **What to build.** (a) The far view of a neighbour is placed by one gate (the one on the main road) and drawn simply.
  (b) The stretch between the banks at each gate is made identical on both sides, about 20 m of passage with a bend, so
  that at the trigger the party and camera move by that gate's own offset without a visible step. (c) The
  neighbour's room models, textures and scatter are loaded when the player is within some 60 m of a gate; the exit
  and entry scripts run once at the crossing; the other area's creatures wait at their posts, drawn but not thinking.
- **The interiors do not fit their outsides.** The Enclave is some 200 x 130 m inside and turned a quarter against the
  courtyard; the building outside is about 70 m. The same holds in part for the estate and the ruin. They stay places
  of their own behind the door: seen through an open door, the other side is drawn from its own place (a view through a
  portal), never fitted into the shell.
- **What one should see of the neighbours:** from the courtyard the Matale towers to the south; from the Matale grounds
  the Enclave's fins; from there the crowns and stones of the grove; from the grove the Sandral ship and lamps; in the
  Sandral east bank the cave's mouth with a weak coloured light; from inside the Enclave's door the meadow.

## 8. The order of work

Sizes: S one or two models or textures, M a kit of up to about ten, L more. Models go to `content/models`, what is
placed and hidden to `content/scenes` (one file per area, named like its layout), light to `content/light`: two lanes
do not meet in one file.

**First, the gate** (lane remaster): the four WORSE entries of section 3.

**What it needs of the engine** (lanes scene, remaster). `ke-scene` already describes things, lamps, scatters and
covers in `content/scenes`; drawing them with many copies and levels of detail, wind, small moving life and views
through doors is what the content waits for.

**Then what every area needs**, each piece alone:

| Piece | Size | Lane | Waits for |
|---|---|---|---|
| Blba trees, three ages | M | models | |
| Standing stones and boulders | M | models | |
| Earth banks as a kit along an outline, with roots and foot | L | models, relief | covering room meshes |
| Meadow grass, flowers, seed heads | M | models, scene | scatters, wind |
| Shrubs, ivy, ferns, fallen leaves | M | models | |
| Paving, stone and wood surfaces; painted shade out of bank and bark | M | relief | |
| Land beyond the banks, far hills | M | sky, models | |
| Water: stream, fall, pool, fountain | M | water | |
| Doors and lamps | M | models | |
| The bench, then the footlocker (the rework trial) | S | models | |

**Then area by area**, in the order players see them and spend time there:

1. danm14aa (L): banks and meadow placed, then the Enclave's outside, then plaza, ruin avenue, speeders.
2. danm13 (L): wall and floor kit, council chamber, courts, furniture.
3. danm14ab (M): house and towers, stream, far fields, camp.
4. danm14ac (M): the broken ring first, trees, waterfall.
5. danm14ad (M): estate front and ship, camp.
6. danm16 (M): wall kit (shares the doors), court.
7. danm14ae (M): cave walls, crystals.
8. danm15 (M): stone kit and star map (shares the avenue's stone with 14aa).
9. Life (section 6, in its order) and the seams (section 7), which need the streaming.

Every piece ends with the same proof: both looks from the area's viewpoints beside Classic, nothing worse anywhere, and
a walk with the walkmesh drawn that shows nothing solid in the way and no way where there is none.

## 9. Dantooine of KOTOR II

Five years on, after the bombing. Its areas and what they share with the above:

| Module | Place | Walkable m2 | Same as | What changed | Reuse |
|---|---|---|---|---|---|
| 601dan, 603dan | Khoonda plains (one shape, two states) | 31,200 | the grounds of 14 | darker olive grass, slate-violet sky, salvagers | banks, grass, stones, trees, far land, with a duller season |
| 602dan | Khoonda, the house | 2,400 | the Matale house | plain stone and metal, an office of a young town | doors, lamps, furniture |
| 604dan | crystal cave | 3,600 | 14ae | a larger cave of its own shape, more water | rock kit, crystals, eggs |
| 605dan | Enclave courtyard | 22,700 | 14aa | a crater's edge: rubble, camp fires, dung heaps, wrecked swoops, kinrath | everything of 14aa as ruin: broken copings, fallen fins, burned trees, regrowth |
| 610dan | Enclave sublevel | 13,900 | under 13 | vaults, laigreks, bodies | stone kit of the Enclave, broken |
| 650dan | rebuilt Enclave | 3,100 | 13 | green again | the Enclave's kit and gardens, young trees |

The textures of the plains are KOTOR's own, repainted (`dan_grass07`, `dan_rock04`, `dan_rock06`, `dan_bark04`,
`dan_leaf02`), so the models made for the first game fit with new surfaces. Its own to make: the ruin of the Enclave,
the camp clutter, the sublevel. Its stock has been read; viewpoints beyond the arrivals are still to be taken.

## How to take the stock again

The numbers come from throwaway programs that read every module's layout, models, textures, walkmeshes and object files
and write one line per thing; the pictures from ke-render's `picture` example over lists of viewpoints.
