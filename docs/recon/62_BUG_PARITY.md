# Recon 62 - documented KotOR 1 glitches

`engine/src/game/BugParity.h` models each one as a classic (retail) and a fixed behaviour.

| Glitch | Classic behaviour | Fixed behaviour |
|---|---|---|
| Anywhere Menu Glitch | Character panel opens during dialogue | Panel is refused |
| Displaced Load Zone | Door transition works from any distance | Requires 2 m proximity |
| Spawn Warps | Party keeps pre-transition coordinates | Party spawns at the destination entry |
| Hotshot | Destination snapshot restores the main character's level and XP; inventory and quests persist | Warp refused |
| Fake Level Up | Level advances, XP unchanged | Level-up refused |
| Item duping (Manaan airlock) | Equipped items are copied into the inventory on the airlock cycle | No copy |
| The Routine | A chain of menu glitch, hotshot, spawn warp, fake level and duping completes | Chain refuses |

Only the menu and load-zone behaviours are wired into `GameSession` (`toggleUiPanel`, `testTransition`); the others
are pure helpers that nothing in play calls. They are state-transition models, not replays of the routes.

## Sources

- KotOR 1 No Major Glitches route:
  `https://www.speedrun.com/kotor1/guide/d8i6l` (archived:
  `https://web.archive.org/web/20210729145021/https:/www.speedrun.com/kotor1/guide/d8i6l`).
- KotOR 2 Hotshot guide: `https://www.speedrun.com/kotor2/guides/y4rma`.
- SWKOTOR Wiki glitches page: `https://swkotorwiki.fandom.com/wiki/KOTOR:Glitches`.
- GameFAQs Fake Level Up thread:
  `https://gamefaqs.gamespot.com/boards/516675-star-wars-knights-of-the-old-republic/54586547`.
- GameFAQs level-up glitch thread:
  `https://gamefaqs.gamespot.com/boards/332266-star-wars-knights-of-the-old-republic/79772616`.
- CheatCC KotOR glitches page (airlock duplication):
  `https://www.cheatcc.com/articles/star-wars-knights-of-the-old-republic-cheats-secrets-for-ios-pc-nintendo-switch-and-xbox/`.
