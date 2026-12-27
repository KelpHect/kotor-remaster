# Water

Every sea, channel, pool, stream, puddle, fountain and waterfall of both games, as the Remaster draws it. Classic keeps the
flat sheets of the original. [water-areas.md](water-areas.md) lists all of them.

The code is `crates/ke-render/src/water`, with its shaders beside it. It replaces the water of the C++ engine, which only the
two areas had that somebody had described in a scene file.

## Where the water of an area comes from

1. **The game.** `survey.rs` finds every mesh that shows water and joins them to bodies and falls.
2. **Our file.** `content/water/<area>.json` holds what the search has found, with names, liquids, wind and light that fit the
   place. An area without a file, such as one of a mod, is searched when somebody enters it.
3. **The ground.** `ground.rs` makes a map for every body from the meshes of the area: how deep the water is, how far the
   shore is, where it flows and what stirs it. The water ends where the ground rises above it, and it never gets into a room
   where people walk with dry feet. Where the area has no ground, the floor goes on falling by `shore.slope`.
   Where one mesh of the original shows basins at several heights, as the fountains of Telos do, each has a body of its own.
4. **What the original shows there** is left out: its water, and what is `painted` in place of water, such as sea floors that lie
   above it, surf, and shadows on the sea.

## How it moves

Everything is a function of the clock, so the same second of a replay shows the same water.

- **Waves** come from the spectrum of a wind sea (JONSWAP, with the losses of shallow water) and a swell, computed on the
  graphics card. A sea has four squares of 631, 131, 27 and 5.3 m, everything else two of 32 and 5.3 m. Their sizes have no
  common measure and each is turned another way, so nothing repeats where one could see it. Waves get lower where the water
  gets shallow, and `exposure` says how much of them reaches a sheltered body.
- **Surf** breaks on beaches, runs up, and leaves foam and wet sand behind.
- **Streams** carry their ripples along, faster in the middle and around what stands in them.
- **Rings** run out from the steps of creatures and from rain, and water boils where a fall lands.

## How it looks

- A mesh shader makes the surface from patches that lie on a fixed grid and get larger with the distance, up to the horizon. It
  writes depth and motion vectors.
- What lies below is seen bent and through the colour of its depth: `absorption` and `scattering` of the liquid. No colour
  is painted on.
- Calm water within 60 m has a true mirror image. Everything else mirrors what the picture shows, then the light probes,
  then the sky. Hills far beyond the water are found in the picture by their direction.
- Fog lies over water as over everything else, but not over a sea that the original draws with its sky.
- The sun or the moon glitters where the mirror image shows the sky and not a beam in front of it. In rooms the lamps
  glitter.
- Foam lies on crests that break, in the surf, along edges and where falls land.
- Two nets that the waves bend draw the caustics, sharp in shallow water and soft in deep water. They fall on the ground,
  and in the open from below on walls and beams.
- Sand and stone are darker and glossier up to where the waves reach. Beside other water only the rim is wet: a hand's
  width at a still pond, up to 60 cm where something falls in. The floor around a raised basin and below it stays dry.
- Under water, colour and light fade with the way and the depth, shafts of light come down, and motes drift by. That is the
  sea floor of Manaan (m28ab, m28ad), and every body that somebody walks into.
- Falls run down the original's sheets with threads that get faster on their way.

## The files

`describe` of the tools gives all fields with units and limits; they are the types in `content.rs`. Those one changes most:

| Field | What it does |
|---|---|
| `wind.speed`, `wind.fetch` | the height and length of the waves. A long fetch makes long waves |
| `swell` | long waves from far away, for seas only |
| `bodies[n].exposure` | how much of the waves reaches it: 1 on the open sea, 0.03 in a still basin |
| `bodies[n].liquid` | a name in `content/water/liquids.json` |
| `bodies[n].room_light` | the light from all around in a room. Without it the body lies under the open sky |
| `bodies[n].shore` | the height of the surf, how far it runs up, how high the ground is wet |
| `liquids[name].absorption`, `.scattering` | how much of red, green and blue a metre swallows and throws around |

## Tools

- `water` lists the bodies and falls of the open area, with place and size.
- `change_water` gives a part a new value in the file, and the next picture shows it:
  `ke --running change_water bodies[1].exposure 0.5`. The answer says what was there before.
- `window_picture` writes what the window shows to a file.
- `cargo run -p ke-render --example find_water -- <game>` lists the water of a whole game, and with `write=yes` writes the file of
  every area that has none.
- `cargo run -p ke-render --example picture -- --look remaster --module manm26ac --camera ... --out ...` takes pictures without
  the program.

The program draws the Remaster when it is started with `--remaster`.

## How long it takes

On an RX 9070 XT at 2560x1440, everything counted that is there for the water, with its copies and its mirror image:

| Where | All | Surfaces alone |
| --- | --- | --- |
| The open sea of the Unknown World (m41aa), which fills most of the picture | 1.38 ms | 1.20 ms |
| The stream on Dantooine (m14ab) | 0.60 ms | 0.39 ms |
| Ahto with its channels and its mirror image (m26ac) | 0.58 ms | 0.16 ms |
| The pool in m16aa, with its mirror image | 0.44 ms | 0.03 ms |

The budget is 1.5 ms. An area without water costs nothing.

## Not there yet

- The sun throws no shadows into the water, and the mirror image has no falls.
- `mist` of a fall is in the files, but nothing rises there yet.
- The wind over the water is that of the file, not that of the effects.
- The water of an area is prepared on the thread that draws, when the area opens.
