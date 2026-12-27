# ADR 0008 — Our own models and worlds

Status: accepted (2026-12-27). Builds on [ADR 0006](0006-content-tools-and-remastered-world.md) (content in layers, geometry
with continuous detail) and [ADR 0007](0007-dependencies.md) (our own code).

## Context

The remaster replaces moons, trees, stones, walls and machines of 2003 by ones of our own. They have to be made by
people and agents, change often, and stay ours: the repository is public and holds nothing of the games, of mods or of
others' libraries.

## Decision

1. **The source is text in this repository, the result is not.** Results are large and can always be made again.

   | What | Source | Made by |
   |---|---|---|
   | moons and planets | `content/worlds/<name>.json` | `ke-worlds`, our own generator |
   | everything else | `models/<place>/<name>.py`, shared parts in `models/kit` | Blender |
   | the shape of what is built: walls, lamps, machines | `models/<place>/<name>.sculta`, taken up by the script beside it | Sculta |

2. **One command builds what has changed:** `cargo xtask models [WORD]`. It writes to `KE_MODELS`, or `.cache/models`. Beside
   every result lies the hash of all files that it was made from, so nothing is made twice.
3. **The same source gives the same result.** Every random number comes from a seed in the source. Blender runs on the
   processor, without the user's settings.
4. **Worlds are made by code in the engine's own language** and not in Blender: a crater has to know the ground it falls
   on, and the order of a moon's history is what makes it look real. The generator needs no graphics card and no other
   program, so the engine may also run it when the game is installed. Then nothing has to be shipped.
5. **A model is one glTF 2.0 binary file** with its pictures inside, as `ke-assets` reads it: metres; Z up and the front
   toward +Y in Blender; the origin where the thing touches the ground or the wall; names of materials and an extra
   `kind` that is one of `SurfaceKind`. We deliver the finest level. The converter makes the coarser ones and the
   meshlets.
6. **A world is a set of maps:** colour (the share of light that the ground throws back), height in 16 bits, and a small
   file with the radius and the range of heights. Light and shadow are never painted in.
7. **Without results the engine shows its stand-in** or the original's model. A release ships them.
8. **Programs.** Blender (GPL) and Sculta (GPL) are tools like a compiler. What they make is ours; none of their code
   enters the repository. Nothing is downloaded: no textures, models or skies of others, free ones neither.
9. **A second road, for things of the original that deserve to be kept and made better,** is planned and not built yet
   (TODO.md, R4): its loose pieces become one closed mesh, get new UVs, carry the old texture over and have it painted
   anew. Such a thing has a folder `models/reworked/<name>` with the steps as text: what goes in by its resource name, the
   parameters of every step, and what comes back by its hash. What goes in and what comes back stems from the original's
   art, so it never lies in the repository but beside the other results, under `KE_MODELS/reworked/<name>`. A step that
   needs a service outside this machine is never run by the build; its result is kept and checked by its hash.
10. **Every piece is looked at** beside the original's model before it is used: lit, as a wireframe, each map, with a
   person as the measure.

## Consequences

- Whoever changes models needs Blender and Sculta; whoever builds the engine doesn't.
- A new version of Blender or of the generator changes results. The versions in use are named in `xtask/src/models.rs` and `models/kit`.
