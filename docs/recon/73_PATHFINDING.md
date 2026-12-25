# Recon 73 - how a creature finds and walks its way

KOTOR 1, `swkotor.exe` 1.0.3 (image base 0x400000). Everything here was read out of the executable unless a line says
otherwise. The C++ engine does not follow it: the last section lists where. Distances are metres, angles are in plan view
(x, y), "2D" leaves the height out.

A walk has four parts:

1. An **action** asks for it: a script's move, the player's click, an attacker closing in ("The move action").
2. The **planner** turns start and goal into a line of points ("The plan").
3. The **step** moves the creature along that line on every update and tests what is in front of it ("The step").
4. Something in the way ends the walk or bends the line ("Bumps", "The way round a creature").

Everything rests on two questions: is the line from A to B clear ("The line test"), and can somebody stand at A
("Standing").

## The walkmesh files

Rooms (WOK), doors (DWK, one file for each of the three states) and placeables (PWK) share one format, `BWM V1.0`. The
loader is 00597120; 005807c0 calls it for a room, 005ce770 for a door.

| Offset | Content |
|---|---|
| 0x08 | type: 1 a room, 0 a door or placeable |
| 0x0C, 0x18 | the two use points, about the node |
| 0x24, 0x30 | the same two with the node's place added |
| 0x3C | the node's place in the model (the "node offset") |
| 0x48, 0x4C | vertex count and offset, 12 bytes each |
| 0x50, 0x54 | face count and offset, three vertex indices each |
| 0x58 | surface material of each face |
| 0x5C, 0x60 | face normals and plane distances |
| 0x64, 0x68 | box tree |
| 0x70, 0x74 | number of walkable faces, and their neighbours: three a face, an edge index (divide by 3 for the face), -1 none |
| 0x78, 0x7C | perimeter edges: an edge index and the room behind it, -1 for none |
| 0x80, 0x84 | perimeter loops |

- A room's vertices are in the area's space. A door's or placeable's are relative to its walkmesh **node**: world =
  position + rotation * (vertex + node offset) (00596aa0, the inverse 00596a00). The offset is not a formality: 145 of
  the 156 DWK and 98 of the 196 PWK files of the game have one. Leaving it out puts the fins of an open door in the
  middle of its doorway, and nobody gets through.
- The walkable faces come first. In all 1,202 WOK files the count at 0x70 equals the number of faces with a walkable
  material. In DWK and PWK files the count is 0: **every** face of a door or placeable is solid, whatever its material.
- A face stops a body when its index is not below the walkable count and its material is in the mask of the mesh. For
  rooms the mask holds the materials with `WalkCheck` 1 in `surfacemat.2da` (005821a0 fills it, mesh +0xe0); for doors
  and placeables it holds all (00406490 sets -1). Material 16 ("Obscuring", 15,869 faces in 53 areas) has no WalkCheck:
  it stops sight, not feet.

## Rooms and floor heights

- The room of a point (004bb600) is the first in the area's list with walkable floor under (x, y), looked for from 1,000
  m above to 1,000 m below. The height of the floor there is 004bc380, 0 where there is none.
- A line is followed from room to room. In a room it is cut where it crosses the walkable perimeter (00584220, 00583e30,
  00582630); that perimeter edge names the room behind it. A room with flag +0x38 has no mesh and counts as none.

## The swept body

005972b0 asks whether a body of radius r that goes from A to B meets one solid face, between two heights zLo and zHi.
Equal ends meet nothing. The body is a rectangle from A to B, r to each side, and a disc of radius r at B; there is no
disc at A.

1. A box around the rectangle, made r longer beyond B and 0.01 wider all round, must touch the face's box. The face
   needs a vertex at or under zHi and one at or over zLo.
2. A vertex is inside when its foot on the line lies between A and B and it is at most r off the line, or, beyond either
   end, when its **3D** distance to B is at most r. A vertex that is inside and between zLo and zHi blocks.
3. Every edge of the face whose two ends are not both inside is tested in plan against the two sides and against the
   rectangle's end at A (004ac340: touching ends count, parallel lines never meet), and against the circle of radius r +
   0.001 about B (004aab50). The rectangle's end at B is not tested. A hit blocks.
4. Last, A itself inside the face in plan blocks, but only a face that looks up: the test wants A on the left of each
   edge.

## The line test

004bcb70 (TestDirectLine) goes from room to room along the line, starting in the room under A, and in each room asks, in
this order, for the part of the line inside it:

| Result | Meaning |
|---|---|
| -1 | a solid face of the room is met, from 0.1 under the lowest to HEIGHT + 0.1 over the highest floor point of that part |
| -2 | a door or placeable is met, over the same span widened by 1,000 m both ways (00506650) |
| -3 | a creature is met (not asked when +0x210 is set; always the answer for a radius of 0 or less) |
| 0 | there is no floor under A, or the line leaves the floor |
| 1 | clear |

**Doors and placeables** (00506650) are taken in the order of the area's object list: doors first, then placeables, each
kind in the order of the GIT (0050dd80). A door counts with the walkmesh of its state (+0x2cc: 0 closed, 1 or 2 open to
one side or the other; 005890f0). An object with no walkmesh in its state blocks with its box. When the caller wants to
know which object it was, it is told the **last** of those that block. 0050ca10 asks for doors only.

**Creatures** (004bc590, 004bba40): the area keeps a list sorted by x; those within 6 m of the line's x span are looked
at. Left out are the walker itself (path data +0x2c), the object it walks to (+0x30), the one at +0x34, and the dead.
The rule that lets friends pass each other (004f62a0) is switched off (007a1b34 is 1 and nothing writes it). A creature
blocks when the line comes nearer to its position than both CREPERSPACE + 0.01, unless it stands so near the target
creature that the two spaces overlap; this exception does not hold when A itself is within that distance of it. That
last distance is measured with the other creature at height 0 and A at its own height, so it is only ever true on floors
near height 0. The first creature in x order that blocks is the one reported.

## Standing

004be5e0 (TestSafeLocationPoint): a line of three centimetres, from (x - 0.01, y - 0.01) to (x + 0.01, y + 0.01), must
be on the floor and clear of the room's faces and of doors and placeables between z - 0.1 and z + HEIGHT, and of every
living creature (no exception for the target's neighbours).

004be860 (ComputeSafeLocation) finds the nearest such place, given a point, a reach, and whether the place must be in
line with the point:

1. The point itself, put on the floor.
2. Rings: r = 1 m, then one PERSPACE more each time, while r < reach. For each: x from x - r to x + r inclusive in steps
   of PERSPACE, trying y - r and then y + r at each x; then the column at x - r, and then the one at x + r, from y - r +
   PERSPACE to y + r - PERSPACE. The first place that will do is taken, not the nearest.
3. With the line asked for, and only when the point is on the floor and not inside a door, a place on a row needs a line
   test to the point of 1 or -3, one on a column anything but 0; both also need a clear line with regard to doors.

## Path data

Every creature has one record (creature +0x340). 004ed6e0 fills the sizes from `appearance.2da`.

| Offset | Content |
|---|---|
| +0x00 | no partial way when no way is found |
| +0x04, +0x08 | PERSPACE (the radius against walls), CREPERSPACE (against creatures) |
| +0x0c | an attacker's own space for its target, +0x38 names that target |
| +0x14 | HEIGHT |
| +0x1c | leave out the smoothing (the legs to and from the waypoints) |
| +0x2c, +0x30, +0x34 | self, the object walked to, a creature to leave out |
| +0x3c | updates spent on this request; more than 100 is a failure |
| +0x5c, +0x68, +0x6c | goal, range, and the range in steps: the whole part of range / PERSPACE (005cec90) |
| +0x74 | start |
| +0x8c, +0x90, +0x9c | number of floats in the route, the route, the index of the next point |
| +0x194 | plan on the grid |
| +0x198 | a part of the way is enough |
| +0x19c | result of the first straight line test |
| +0x210 | leave out the creatures |
| +0x240 | end the walk in range ("The step") |
| +0x244 | side to try first on the next way round a creature |
| +0x248 | the target's last position |
| +0x254, +0x258 | the creature last bumped into, and where it stood |
| +0x264 | creature for the path-fail script |
| +0x268 | bumps on this walk |

## The plan

004c6f70 and 004c6e20 lead to 004c3260 (PlotPathInArea), once an update until it answers 2 (a way) or 3 (none); 1 means
it ran out of its share of the update. A port can run it to the end at once.

1. **Aim.** With a range over 0.001 and without +0x240, the point aimed at lies on the straight line, range - 0.001
   before the goal; for a start within the range it is the start itself.
2. **Straight.** Line test from start to aim. Clear: the route is those two points.
3. **A part is enough** (+0x198): bisection along that line, first half way, then a quarter up or down, halving while
   the step is over 0.005 (six tests). The last clear point ends the route. None clear: step 6.
4. A creature on AI level 0 (+0x78) fails here.
5. **Grid or waypoints.** With +0x194 the grid ("The grid"); else the waypoints if the area has any ("The waypoints"),
   else the grid. Both lead to the **goal itself**, not to the aim; the range only comes in as the grid's tolerance.
6. **No way.** Unless +0x00 is set, or the straight test met a wall of the room (-1), the route is the farthest clear
   point of the straight line from start to goal, found with the bisection of step 3. Otherwise the plan has failed.

Steps 4 and 5 may have moved start and goal to safe places; step 6 uses the moved ones.

### The grid

004c1a00, 004c0930 (visit a node) and 004bcee0 (its successors). Only for short ways: legs to and from the waypoints,
and attackers near their target.

- The step is PERSPACE, at least 0.1. The goal is node (0, 0), the start (0, n) with n = length / step rounded. Row
  axis: from the goal to the start.
- A depth-first search with a limit: n + 4 at first, 2 more each pass, while it is under n + 36. A pass ends after 64
  nodes.
- A node is the goal when it is (0, 0), or, after at least one step, when its distance from there is within the
  tolerance.
- It is given up when the steps left are fewer than |x| + |y| - tolerance, or when it has been visited before at a lower
  cost, or with at least as many steps left. Visited nodes live in a table with two slots a key (004bbc50, 004bbcc0,
  004bbd80): key = (17x + 23y + 6000) mod 256; a new entry goes to the second slot when the first holds another node
  that is as cheap or cheaper. The table is kept between passes.
- **Successors**: the eight neighbours to which the line test is clear, those with the smaller |x| + |y| first, of two
  alike the later one first (dy from -1 to 1 outside, dx from -1 to 1 inside). A straight step costs 1, a diagonal one
  2.
- With 4 steps left, or with more than 4 whenever the cost mod 6 is 4, the goal comes first: when the line to it is
  clear it is the only successor. With a tolerance over 1 the line goes to the point at 5/6 of the tolerance from the
  goal instead, and only from outside the tolerance. When it is not clear, the bisection of step 3 looks for the
  farthest clear node toward it (the point cut to whole nodes, the node itself left out), which is then the only
  successor. When there is none, the neighbours.
- The route's first point is the start itself, not node (0, n).

Smoothing (004c1670), in this order: pieces of 1 m (004c15f0, split only), split and skip, skip only, each with a limit
of 1.1; then the corners.

### The waypoints

The PTH file is a graph of points without heights (00508400). 004c2200:

1. **Safe ends.** A start nobody can stand on is moved to the safe place within 2 m, line asked for, and the creature is
   put there (004c22b8). A goal nobody can stand on is moved the same way (004c2347). So a walk to a spot inside a
   placeable, or to where somebody stands, ends one or two metres beside it, and has arrived.
2. **Nearest waypoints** (004bd770) of start and goal: the nearest in 2D whose line test from the end is 1 or -3. Looked
   for in a square of 10 m to each side that grows by 10 m, up to 50 times; each time only the new ring. The files are
   sorted by x (all 132 are), which the search relies on. No waypoint in sight: no way.
3. **Search** (004c0b30, 004bdb00, 004bbf20, 004bc010) from the first to the last waypoint: depth first with a limit on
   the length. With d the 3D distance from start to goal, the limit is d/4 + 10, plus d/4 for each pass, so d/2 + 10 on
   the first. A pass that has looked at 4,096 nodes ends the search without a way. A node is given up when what is left
   of the limit is under its 2D distance to the last waypoint, or when it was reached before at a lower cost, or with at
   least as much left. Its neighbours are tried nearest to the last waypoint first, of two alike the later one first.
   - An edge is left out when it crosses a placeable, or a door that is **Static** (+0x3c0), at any height; of several
     objects the last one decides. Any other door leaves it in, closed or locked: the walker finds out at the door.
   - An edge costs its 2D length. If a creature stands on it, it costs the way by the point beside that creature at its
     PERSPACE plus the walker's.
4. **The leg to the first waypoint**: the straight line if clear, else the grid, unsmoothed. If neither works the first
   waypoint is dropped and the next one tried, until one is left and fails. While first and last are different waypoints
   the creatures are left out (+0x210); the test is made again after each drop.
5. **The leg from the last waypoint** the same way, dropping from the end. Its line test runs from the goal to the
   waypoint and accepts 1 and -3; its grid runs from the waypoint to the goal.
6. The three parts are joined, and smoothed with a radius 0.001 larger (004c17a0, 004c13e0): split only with a limit of
   5; split and skip with 1.1; skip only with 1.1. Then the corners, with the true radius.

### Smoothing and corners

004c0180 (limit 1.1) and 004c04e0 (limit given) walk along the old line and write a new one:

- **Skip**: from the last point written, look at the last old point, then at half as many points ahead, and below five
  ahead at each nearer one; take the first with a clear line (1). None: take the next point as it is.
- **Split**: a leg of at least the limit is cut into pieces of 1 m counted from its far end. The next round starts from
  the first piece and may skip again; what is skipped to throws the other pieces away.

004bfe20 cuts corners, 004be3a0 one of them: at b between a and c, when the cosine between the two legs is under 0.9 and
neither leg is under 0.0001. With m the shorter leg, points at the same distance t * m from b on both legs are joined; t
= 0.5 first, then bisection while step * m is over 0.1, the widest clear one stays. A corner cut that way gives two new
corners, and each is cut once more against its neighbours.

## The step

An update runs 0051bb10 (0051d9c0 with the creature's +0x1f8 set), 00516630 and 00512fd0.

1. **Is it over?** With an object as target: when the 3D distance to its use point is at most its use range ("Use
   range"). With +0x240: when the use point is within the range, or the end of the route is (2D), and it is in sight
   from 1.5 m over the walker's feet to 1.5 m over the point with no solid thing on that line at eye height (0.01 up and
   down).
2. **Speed** (00512f10): the factor starts from 0.1 and grows by 1 a second up to 1. Within the last half second of the
   way it is the root of what is left divided by the way of half a second, less the update's length in seconds; never
   under 0.1. The step uses the mean of this and the last factor. What is left (005111c0) takes the walker's own height
   above 0 into the first leg, so in areas far from height 0 nobody slows down before a goal.
3. **Stride**: rate * factor * time along the route, over as many legs as it covers. When the floor rises or falls by
   0.001 or more, the stride is shortened so that its length along the slope is right.
4. Each leg the stride covers is tested before the creature is moved: first doors and placeables, from 0.1 under the
   lower to HEIGHT + 0.1 over the higher end, then creatures, **with the target creature counted**. The room's faces are
   not tested again.
5. Clear: the creature stands at the end of the stride, faces along the leg. At the last point the walk is over.

## Bumps

- **A closed door** (animation 10022): the creature gets the event OnBlocked (0x1f) with the door as its caller,
  GetBlockingDoor answers it, and the walk is over. `k_ai_master` opens the door from there; nothing in the walk does.
- A door on its way open or a placeable: the walk is over.
- The 6th bump of a walk ends it.
- The target creature: the walk has arrived.
- The creature last bumped into (+0x254), standing within 0.003 m (1e-5 squared, 00747504) of where it stood then: the
  walk is over. The memory is wiped only when the action queue runs empty.
- Any other creature: the way round.

A walk that is over is over for the queue, whether it arrived or not: 0057f4a0 drops a finished and a failed action
alike, and the next one begins.

### The way round a creature

005d0840:

1. The creature is remembered in +0x254 and +0x258. GetBlockingCreature (00546e00) answers it.
2. If it is hostile to the walker (its standing toward the walker is 10 or less), +0x264 names it, `k_def_pathfail01`
   runs on the walker, and a walker that takes orders (+0xe8) gives up. That script passes user event 1012 to
   `k_ai_master`, except for the party's leader.
3. A hexagon about the creature (005cf1f0): both CREPERSPACE + 0.2 is the radius of the circle inside it. The first
   corner lies from the creature's middle against the direction the walker faces, the others follow in steps of -60
   degrees, each on the floor.
4. The end of the route inside the hexagon (005cfc70): the walk has arrived.
5. Where the route meets the hexagon (005d0160), from its first leg on: a leg counts one crossing, the first edge in
   order that it crosses, and a leg that runs along an edge counts with its ends (within 0.001 squared). The last two
   are the way in and the way out. With a single one, the way in is the corner nearest to the point passed last
   (005cfae0). With none the walk is over, without the script.
6. Two ways round, from the way in to the way out over the corners between them, one each way (005cf7a0, 005cf650,
   005d0690; on the same edge just the two points). The first to try follows +0x244. Every leg gets the line test
   (005cf8d0, 005d0770): a way that is wholly clear is taken before one whose first obstacle is a creature, and that
   before none; of two alike the first. When the creature on the chosen way is hostile to the walker, the script of 2
   runs as well, but the way is taken. When both ways meet something else, +0x264 is emptied, the script runs and the
   walk is over.
7. The way round takes the place of the route between the two crossings (005cecc0). When both lie on one leg, that leg's
   far end is lost. The walk goes on from the crossing if it had gone past it.
8. +0x244 changes for the walker, and the blocker gets the other side if the two face the same way, else the same one:
   two creatures that meet head on both go to their right or both to their left.

## The move action

AIActionMoveToPoint 0051f4f0 runs on every update while a walk is at the head of the queue. Its parameters: point, area,
object, flags, range, time limit. Flags (004f8b60 appends, 004f8a50 puts in front): 1 run, 2 no partial way, 4 a time
limit is given, 8 a part is enough, 0x200 the use point is already the goal, 0x400 end in range (+0x240).

1. Near enough (3D distance under the range) but no line of sight (0050c330) from the feet to the goal: the range is 0,
   the walk goes all the way.
2. Past its time limit the creature is put on the goal (004edba0).
3. **The object is a creature**: when the goal is further from it than 2 m and than 0.4 of the walker's distance to it,
   the goal moves to the safe place within 20 m of it, line asked for, if that is nearer to it. In use range, with the
   extra that the range is above the use range: the walk is over. Both on every update.
4. **The object is a door or placeable**: goal and range become its use point and use range. A door that leads to
   another module (005890d0) does more once it is in use range: while it is closed the walker gets OnBlocked, and when
   it is open the door gets event 0x1e, the transition, and the walk is over.
5. **The object is a trigger**: in use range it gets event 0x1e and the walk is over. A mine takes no target: the goal
   becomes the place half a metre from its use point toward the walker.
6. A goal within 0.1: the creature is put on it if it can stand there, and the walk is over.
7. A new goal starts a new plan. An attacker (+0x50c) less than 5 m from the goal asks for the grid.
8. No way: a walk with a time limit puts the creature on the goal; any other is over.

### Who asks, and what happens when it falls short

- ActionMoveToLocation and ActionForceMoveToLocation (0053fe00): one walk with range 0. Nobody checks where it ended.
- ActionMoveToObject and ActionForceMoveToObject (0053fb00): the range is the larger of the script's and the use range.
  A check is queued behind the walk (005103b0): out of range, it waits 0.3 s, 0.1 s for the player's creature
  (004eb5a0), walks again and checks again, without end. 005101a0 and 00510670 are the checks of other moves; the last
  wants two PERSPACE.
- ActionOpenDoor (0057d490), ActionUnlockObject (0057d9d0), ActionLockObject (0057bec0), ActionInteractObject
  (0057e8c0), a mine (0050e400 flag, 0050e900 examine, 00518c40 recover, 00519570 disarm; the last two allow 0.25 more):
  in use range at once, else a walk to the use point is put in front and the action tried again. For a door the use
  point is a plain place, for the others the object is the target. The same functions answer the player's click.
- **ActionStartConversation never walks.** 0052d5b0 reads `bIgnoreStartRange` and then stores 1 over it (0052d69e).
- **The player's click on a person** (005254c0, action 0057a470): the conversation starts at once within use range + 1;
  else the player walks toward the point half way between the two, range use range + 1. Rule 3 above turns that into a
  walk up to the person whenever they are more than 4 m apart, and into none when they are nearer. When the walk is
  over, for whatever reason, the conversation starts if the two are within 10 m, else another walk begins.
- **An attacker** (005bbbf0): out of range (004fb0f0) or without sight, from 1.51 over its feet to 1.49 over the
  target's, it queues a walk, a check, a turn and the attack again. In melee the range is the desired range (004f1310)
  and +0x0c makes the use range 0.3 longer than that, so the walk ends 0.3 m outside the desired range; with a ranged
  weapon the range is the weapon's and +0x240 is set. A target out of sight, when the attacker has not moved since the
  last try, gets message 218 and another enemy, or none.

## Use range

004ee440 gives the point an object is used from and the distance that counts as there, 004f6000 asks for it: 2D distance
at most the use range + an extra + 0.1, and a line of sight from 1.5 over the feet to 1.5 over the point.

| Object | Point | Use range |
|---|---|---|
| creature | its position | both CREPERSPACE + 0.3; for an attacker's target +0x0c takes the place of the walker's |
| placeable | the nearer of the use points of its PWK (00584c20) | PERSPACE + 0.75; 0.1 with `PreciseUse` in `placeables.2da` when the point can be stood on; 5 more with +0x44c |
| door | see below (00589240), at floor height | PERSPACE + 0.75; 0.1 for a **locked** door with `preciseuse` in `genericdoors.2da` when the point can be stood on |
| area transition | its position | PERSPACE |
| mine | the point 1.5 m from its middle on the walker's side (0058c8a0, `ranges.2da` row 17) | PERSPACE + 0.5 |
| other trigger | the nearest point of its outline | PERSPACE + 0.5 |

A door's point: of the two of its state's DWK, the first if it is the nearer one (3D) and on the floor, else the second
if that is on the floor, else (0, 0, 0). For a door that is not closed the two of the closed state then count as well:
the first if it is nearer than what was found (than 31.6 m, a square of 1,000, if nothing was) and on the floor, else
the second likewise.

A placeable's use points are read from 0x0C and 0x18 of the file, a door's from 0x24 and 0x30. The latter have the node
offset in them already, and the world transform adds it again: a door's use points are off by its node offset. That is
what the game does.

## Doors that move

OpenDoor (00589c70) picks state 1 when the opener stands on the side the door faces, else 2, and does the same with
the door it is linked to. The walkmesh changes only at the event "door" in the clip, or when a clip has ended whose
name begins with "opening" or "closing" (00683f00): until then a door that opens still blocks, and one that closes
still lets through. Some doors of K1 have that event after 40 to 80 percent of the clip that opens them. A broken door
has no such clip, so it blocks as it did before, until it is gone two seconds later. If it leads somewhere it stays,
but its box is taken out of the area then (0058fec0). Then 00508180 looks at the creatures within 3 m of the door's
box (on the side of low x it starts at the door's x less the box's own low x and 3): one that can no longer stand
where it is goes to the safe place within 10 m, no line asked for, of the door's use point if the door closed, and of
the point one metre further from the door if it opened.

At load, creatures are put on a safe place within 20 m, line asked for, before the doors and placeables exist
(00504a70).

## Companions behind their leader

A companion that follows does not plan a way. The leader leaves a trail, and each companion walks along it, beside it
where there is room. The follow action (61, queued when somebody joins, 006364c0, and by ActionFollowLeader, 0052cbe0)
stays in the queue as long as the companion may follow (00511130), and each update runs 0051c360. The scripts give the
action back after a fight and leave it out in solo mode. Times are milliseconds and rates millimetres a second there, so
a stride is rate * time * 1e-6 metres.

The first companion is the member after the leader in the party's order, the second the one after that. A new leader
turns the order round until he comes first (00635480): with player, A and B, leader A makes it A, B, player.

### The trail

100 places in a ring (party +732), 40 bytes each: a point, and the direction the leader walked there, in degrees, 0 for +y
and counted against the clock. Two numbers go with it: the next place to write (+4004) and how many there are (+4008, 100
at most).

**The leader's step** puts points on it (00636a30, from every step the leader takes, pushes included):

1. The line test (with the leader's sizes) goes from the last place to the leader's new position. Clear, or only a
   companion in the way: the new position is remembered as the last one in sight.
2. Else the last one in sight is written as a place first (its direction is not), so that the trail goes round the corner,
   and the new position becomes the last one in sight.
3. The new position is written, with its direction, when it is 0.5 m or more from the last place, or when the line was
   not clear.
4. When a place was written and there are three or more: the trail is smoothed if the companion farthest back has its
   place 7 m or more from the leader, or if all companions are moving (0.1 m/s or more). Then each companion without the
   follow action has its place on the trail set to its goal.

**Smoothing** (00635af0) starts at the place of the companion nearest to the leader and runs to the newest one. It keeps
a point only where the line test from the last kept one no longer reaches further (companions do not block it), then
writes the way through the kept points anew, a point at least every metre, each with the direction it was reached in.
New goals follow.

**A goal on the trail** (006359c0, 006350f0): so many metres back from the newest place, measured along the trail, but
never behind the place where the companion already is. The distance is the follow range less 1 m for the first companion
and plus 1 m for the second. The range (00634a70) is `ranges.2da` row 14, 3 m, or row 15, 20 m, when the party is told to
hold back (party table +232). A place on the trail is a point and the number of the next entry in front of it. Besides
after smoothing the goals are found anew each frame while the companion farthest back has its place 7 m or more from the
leader and nobody talks (00637050).

So two companions stand until the second is 7 m behind. Then they come up to 2 m and 4 m, keep there while the leader
goes on and both of them move, and stop at their goals when he stops. A single companion follows more closely: the
"farthest" is then the missing second one (00634da0), whose place stays where the trail began, so from 7 m on every new
place gives new goals.

**Reset** (00637890, 00637630): a jump, a new module and a change of leader empty the trail. After a jump or a change of
leader it gets the safe places (reach 2 m, line asked for) 1.5 m and 3 m behind the leader, which are also the goals of
the two, and the leader's own. In a new module (00565b00) each companion is put on the safe place within 10 m of the
leader's position plus its offset. After a loaded game they keep the places they had.

### The record

One a member, 136 bytes, from party +36; the leader's is the first.

| Offset | Content |
|---|---|
| +4 | state, -1 at first. ClearAllActions (004ccd80) sets -1; when the follow action goes, the record is wiped (004fab0d) |
| +24, +36 | the companion's place on the trail: point and entry |
| +40, +52 | its goal |
| +56 | its offset from the trail, x to the right of the trail's direction, y ahead: (1.5, -0.7) for the first companion and (-1.5, 0.8) for the second (00636170). Two other formations are in the table, and nothing picks them |
| +68 | states run without a step |
| +72 | speed of the last update |
| +76 | direction it faces |
| +92 | where its body goes next; every other walk of the companion keeps it at its position |
| +108 | time on the trail itself |

When the leader turns back (00636840: the way of the nearest companion and the last direction of the trail point apart by
more than a right angle, tested each frame while the farthest is 7 m or more behind), the companions that are walking
take their goals as their places, go to state 4, and the formation is mirrored.

### An update

**Speed.** D is the straight distance from the place to the goal.

| Case | Rate |
|---|---|
| D is 4 m or more, or the body is 10 m or more from the goal | the leader's speed, at least the companion's own running rate |
| else, the leader moves (more than 0.1 m/s) | the leader's speed |
| else, D is under 0.03 | 0.6 of the running rate |
| else | the last speed, at least 0.9 of the walking rate |

The rate is multiplied by 0.9 for a D up to 1 m, by 1.2 up to 15 m, by 1.5 beyond.

**States.** They run one after the other until the stride is used up or one of them says so; after 50 without a step the
state goes back to -1. "Clear" is the line test with the companion's sizes, "nearly" with a radius 0.1 smaller. When the
line test meets a member of the party, the companion waits for the next update unless the table says otherwise.

| State | What it does | Next |
|---|---|---|
| -1 | the body goes nowhere | 5 |
| 5 waiting for a trail (005127d0) | nothing with fewer than five places. Then its place and goal are the point its own distance (+8: 1.5 m, 3 m) back on the trail | 4 when the line from the body to the place beside the trail is nearly clear, 2 when the one to the place itself is, else 0 |
| 0 find a way (0051ac10) | new goals, and its place is the goal. It walks there with the planner: to the goal plus the offset if one can stand there, else to the safe place within 3 m of the goal | 6 beside the trail, 7 on it |
| 1 beside the trail (00511290) | its place moves along the trail by the stride. The body goes to the place plus the offset, turned by the direction of the trail: between two entries the point between their two offset points in the same proportion | stays when the lines from the body to there and from there to the trail are clear (for the second a companion does not count), else 2 |
| 2 to the trail (00511860) | 0.7 of the stride straight to its place | 3 on arrival; 10 when a stranger is in the way; anything else in the way gives it OnBlocked |
| 3 on the trail (00511b60) | its place moves by the stride, the body with it. A stranger in the way: only to the next entry | 4 after 3 s, when the lines from its place to the place beside it and on through the places beside the next 5 m of the trail are all clear (beyond the goal the last of them goes straight on); 10 when a stranger still is in the way; OnBlocked as in 2 |
| 4 to its side (00512430) | 0.7 of the stride straight to its place plus the offset | 1 on arrival; not clear: 2 when the line to its place on the trail is, else 10 |
| 6, 7, 8, 9 waiting for the goal (00512a60, 00512b40, 00512c20, 00512d00) | nothing until the goal lies ahead of its place | 1, 3, 4, 2 |
| 10 jump ahead (00512de0) | its place and its body go to the next entry somebody can stand on | 2 |

- When the follow range changes, the states 1, 2, 3 and 4 become 6, 9, 7 and 8 (006369d0). On arrival in the states 2 and
  4 what is left of the stride is used by the next state: the way divided by 0.7 is taken off.
- **The walk of state 0** is a move action in front of the follow action, 30 s at most. Its rate (0051d9c0) is the running
  rate, or the leader's speed if that is higher and the goal has moved on, with the factors for D from above. Once the
  leader is 7 m from where he was when it began, it leads to the new goal on every update. When it ends more than 0.5 m
  from where it led at first, the state is 5 (00510ab0).

**The body** then goes **half** the way to +92 (half of the rest again on the next update), with the line test between;
when that is not clear it is put there at once if one can stand there. So a companion may be seen to jump a few metres
ahead. It enters and leaves triggers on the way.

**Facing.** It faces the way it went. When it stood still it looks at the leader, and turns to him when he is further to
the side than its head turns (`head_arc_h` of `appearance.2da`); right behind it he may stand. It turns by up to 4 * k
radians a second, k = 3 * (1 - cos of what is left), between 0.55 and 1 (00611850).

Its speed (+72) is then the way it went divided by the time, taken with the last value as a mean, 0 under 10 mm/s, and
never more than the rate of the table above. It picks the clip (00615e80): walking under 0.6 of the running rate, else
running, played at speed / the clip's own speed.

**Scripts** (00637050): `k_hen_enter5m` and `k_hen_exit5m` run on a companion that comes within 5 m of the leader or goes
further away, `k_hen_retreat` each second (row 16 of `ranges.2da`, the second column) while it is 25 m or more away (the
first), and `k_hen_leadchng` on a new leader (00635480). In K1 the first three do nothing.

## Numbers

| Address | Value | Used for |
|---|---|---|
| 0073d708 | 0.001 | range that counts as none, and the pull before the range |
| 00745824 | 0.00000001 | squared distance from start to goal under which the aim is the goal |
| 0073edf0 | 0.25 | the quarter in the waypoint search's limit |
| 007455c8 | 10 | the 10 m in the same limit |
| 0073f414 | 1.5 | eye height |
| 0073e798 | 0.1 | margins under the feet, over the head, and of the use range |
| 0073dfec | 0.01 | margin of the swept body's box |
| 007a2274 | 0.2 | margin of the hexagon |
| 0074c454 | 0.866025 | inner to outer radius of the hexagon |
| 00747504 | 0.00001 | "at this position already", squared |

## What a port can leave out

- The search's share of an update. The original spreads a plan over updates by the clock and, when a grid pass overruns,
  takes the nearest node so far: that result depends on the machine.
- A walk of two points and up to 2 m to somewhere behind the creature is walked backward (animation 10003).

## Measured

With a trial port of this note (C++, not kept): walks through whole modules with all doors open and nobody about,
`end_m01aa` 218.0 m of a way of 217.2 m in 40.9 s, at the speed of the tables 40.2 s; `tar_m03aa` 320.1 of 320.4 m in
59.7 s, 59.3 s by the tables. Every pair of waypoints tried gives a route: 410 and 74 of them, about 1 ms each. A
companion that followed the leader through both stayed within 2 m of his way all the time and came within 4 m of him 2.1 s
and 0.4 s after the time the tables give for the way, with one jump of 4.8 m in `tar_m03aa`.

## Where the C++ engine differs

It gets no more fixes. In the order of what it costs:

1. The node offset of door and placeable meshes is left out: the fins of open doors stand in their doorways. The walk
   through `end_m01aa` ends at the second door, after 94 m, and the test takes that for the original's behaviour.
2. The walkable count of a mesh is not read: faces of doors and placeables with a walkable material do not block.
3. "Obscuring" faces block bodies.
4. The swept rectangle is a radius too long, and faces that look down stop a body that starts inside them.
5. A goal nobody can stand on: the planner moves it as the original does, and the walk tests call the arrival beside it
   "stopped short". The walk is right, the tests' rule is not.
6. Ways round a creature are measured with PERSPACE instead of CREPERSPACE.
7. Doors and placeables are used from a fixed distance to their middle, and a scripted conversation walks up first.
8. Companions walk to slots by the leader instead of along his trail.
