# Moons and planets

What we know about the bodies in the skies of both games, and what we chose. Each is a file in `content/worlds`
([ADR 0008](../adr/0008-own-models.md)). Researched on 27 December 2026 by web search; most pages of Wookieepedia refuse to be read by
programs, so facts come from excerpts and from other wikis. "Silent" means that no source we found says anything.

| Body | What the sources say | What we chose |
|---|---|---|
| Dantooine, larger moon | light purple; the larger usually stands lower ([sky lore](dantooine-sky-lore.md)) | `dantooine_large`: radius 1900 km, connected seas of dark lava, bright rays; a light violet cast of the rock |
| Dantooine, lesser moon | greenish | `dantooine_small`: 1050 km, old and full of craters, two small seas; the green of rock with olivine |
| Unknown World (Lehon) | two moons; one so near that it is seen by day and covers a good part of the sky ([Lehon](https://star-wars-roleplaying.fandom.com/wiki/Lehon)) | to do |
| Tatooine | three: Ghomrassen, Guermessa, Chenini; their looks: silent | to do |
| Korriban | seven, without names in the sources ([Horuset system](https://starwars.fandom.com/wiki/Horuset_system)) | to do |
| Kashyyyk | three, one of them orange ([Kashyyyk](https://starwars.fandom.com/wiki/Kashyyyk)) | to do |
| Taris | four, one strange one called "Rogue Moon" ([Taris](https://starwars.fandom.com/wiki/Taris/Legends)) | to do |
| Onderon | Dxun, with jungle and air, very near; Dagri, Evas and Suthre, not habitable ([Onderon](https://starwars.fandom.com/wiki/Onderon/Legends)) | to do |
| Manaan | none; all water ([Manaan](https://starwars.fandom.com/wiki/Manaan/Legends)) | no moon; the planet: to do |
| Nar Shaddaa | a city all over, its lights seen from space; always the same side toward Nal Hutta ([Nar Shaddaa](https://starwars.fandom.com/wiki/Nar_Shaddaa/Legends)) | to do |
| Telos IV | burnt by bombs, cut into restoration zones with shield walls; the northern ice cap untouched ([Restoration Zone](https://starwars.fandom.com/wiki/Restoration_Zone)) | to do |
| Sun of the Star Forge | Abo; its kind: silent ([Abo](https://starwars.fandom.com/wiki/Abo)) | to do |

## How a moon is made

`ke-worlds` lets its history happen: a rough crust, two fifths of the old craters, the giant basins, the other old
craters, lava in the low places, the young craters, and the rays of the freshest. Each impact digs into what is there,
so rims overlap in the order of their ages. There are about four times as many craters of half the size. Large ones have
terraces, flat floors and central peaks; small ones are bowls. Colours are the real share of light: highlands 0.11 to
0.17, lava 0.05 to 0.09, fresh rock 0.3.

`python tools/models/moon_look.py FOLDER NAME OUT.png` draws four phases of a body from its maps.
