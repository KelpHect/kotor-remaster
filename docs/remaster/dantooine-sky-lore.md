# Dantooine sky lore

Basis for the moon motion, moon colours and day length of Dantooine (danm14aa). Researched 8 Dec 2026.

Tags: **Canon** = the Wookieepedia "Dantooine" and "Dina" pages. **Legends** = the `/Legends` pages and older Legends-only sources. **Own** = our choice where no source gives a value.

**Overruled on 27 Dec 2026:** the user decided after the pictures of SWTOR that both moons have the same pale grey, without a tint of their own. What colour they show comes from the air, the hour and the clouds. The canon page says "the larger of which shone a light purple luminescence, while the lesser of the two gave a greenish radiance"; that no longer counts. The new engine follows this in `content/sky/planets/dantooine.json`; "What the engine uses" below is about the C++ engine.

Limits: the Wookieepedia pages returned HTTP 402 to our fetch tool. Their facts below come from search snippets and the archivum.wiki mirror, so the quoted wording is not checked against the live pages.

## Facts

| Item | Value | Tag | Source |
|---|---|---|---|
| Moons | Two | Canon, Legends | starwars.fandom.com/wiki/Dantooine (infobox, via starwars.archivum.wiki/article/dantooine); starwars.fandom.com/wiki/Dantooine/Legends |
| Relative size | The lesser is about 0.55 times as wide as the larger, measured in one picture that shows both by day | SWTOR | the look of the Dantooine stronghold; the canon page only says "the larger" and "the lesser" |
| Look by day | Only the lit crescent is seen, pale and washed out; the night side has the colour of the sky | SWTOR | as above |
| Look at night | A nearly white crescent, the night side dark slate, a little brighter than the sky; the violet belongs to the sky and to thin cloud | SWTOR | its loading screen of Dantooine |
| Surface | Fine mottling, small craters, slightly darker veins; no large dark seas | SWTOR | as above |
| Colour | Larger: light purple. Lesser: greenish | Canon; also in Legends | starwars.fandom.com/wiki/Dantooine; jedipedia.net/wiki/Dantooine (KotOR II footnote, Legends) |
| Visibility | Both visible together on especially clear days; the larger usually lower | Legends (KotOR II footnote) | jedipedia.net/wiki/Dantooine |
| Moon names, diameters, orbital periods, phases | Not given by any source checked | none | none |
| Star | Dina, the only sun; Dantooine is its fourth planet | Canon, Legends | starwars.fandom.com/wiki/Dina; starwars.fandom.com/wiki/Dina/Legends |
| Star colour or class | Not given. A fan RPG site says yellow; not used | none | swrpggm.com/dantooine (unsourced) |
| Second star | None. "Dantooine's Second Star" is a nickname for an iron planetoid | Legends | swglegends.com/wiki/index.php?title=Dantooine_system |
| Day | 25 standard hours | Canon (infobox), Legends | starwars.archivum.wiki/article/dantooine; tanatrandomarchives.blogspot.com/2007/09/dantooine.html; swse.miraheze.org/wiki/Dantooine |
| Year | 378 local days | Canon (infobox), Legends | same as the day |
| KotOR 1 in-game text | `dialog.tlk` has no line about Dantooine's moons or sky ("two moons", "moons of Dantooine" absent; checked 8 Dec) | game data | `swkotor/dialog.tlk` |
| KotOR 1 strategy guide | "Two moons float in the skies above ..." | secondary, not in-game | gamebanshee.com/starwarskotor/worlds/dantooine.php |

## What the engine uses

| Setting | Value | Tag | Reason |
|---|---|---|---|
| Sun rate | 15 degrees a game hour; the 24 game hours are one Dantooine day | Own | The game day stands in for the 25-hour day, so the sun's rate is unchanged. |
| `time_of_day.day_hours` | 25 | Canon, Legends | Day length; it sets the moons' drift. |
| Sun colour | The existing air-mass model | Own | Lore silent on the star's colour. |
| Larger moon | Disc 6.3 degrees; purple tint [0.85, 0.76, 0.97]; elevation 13 | Canon (purple, larger); tint strength and elevation Own | Hue and size order from lore. The larger usually lower (Legends), so 13 sits under the lesser's 16. |
| Lesser moon | Disc 6.0 degrees; green tint [0.78, 0.95, 0.80]; elevation 16 | Canon (green, lesser); tint strength and elevation Own | As above. |
| Orbital periods | Larger 18.0 days; lesser 27.3 days | Own | Lore silent on periods. The larger is taken as the nearer, so it orbits faster: at night its rate is 14.13 degrees a game hour, the lesser's 14.43; the day balances the drift, so each day ends where it began. |
| `at_hours` | 22.5 | Own | The phase at which the moons stand where the 22:30 night shots have them. |
| Moon names | None | none | No source names them. |

## Consequences and open points

- At 35 degrees north on day 200 the lesser moon sets about 00:12 and rises about 08:31; the larger sets about 00:31 and rises about 06:19. Neither is up at 01:00.
- The 378-day year is recorded but not modelled. The sun's seasonal declination keeps the engine's 365-day year, because changing it would move every scene's seasons.
- The moonlight colour (`time_of_day.moon_colour`) is unchanged. Only the moon discs take the lore colours.
