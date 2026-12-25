# Recon 52 - GUI screens and control trees

Target install:
`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

## Inventory

`gui.bif` holds 84 GUI resources (type 2047); `patch.erf` holds 7, of which
`mipc212x10` and `tooltip12x10` are patch-only, giving **86 unique screens**
and **91 resource occurrences**. The shipped set parses to **2,383 controls**
across 8 control types (0 control, 2 panel, 4 image, 5 label, 6 button,
7 checkbox, 8 slider, 9 scrollbar, 10 progress, 11 listbox) including 81
nested listbox scrollbars; no unknown type occurs. The largest screen has
127 controls.

## Format

A `.gui` file is GFF V3.2 with magic `GUI `:

- root `CONTROLS` list, `CONTROLTYPE`, `TAG`, `EXTENT`, `ALPHA`, `COLOR`;
- each control struct repeats `CONTROLTYPE`, `TAG`, `ID`, `EXTENT`;
- optional `CONTROLS` child list (leaf controls may omit it);
- listboxes carry a `SCROLLBAR` struct (type 9) as a nested control;
- `BORDER` / `HILIGHT` structs with `FILL`, `EDGE`, `CORNER` resrefs;
- `TEXT` struct with `TEXT` and `FONT`;
- sliders/progress/scrollbars carry `MAXVALUE`/`CURVALUE`/`STARTFROMLEFT`;
- control extents are in 640x480 GUI space.

## Screen behaviour

Addresses are swkotor.exe 1.0.3.0. Labels say how each fact is known.

- Options help: table per screen from the constructors 006e69a0, 006e6710, 006e16e0, 006e0460 and siblings (retail code). Hover moves the focus; a control with no event 0 handler keeps the text.
- Feedback options: nine rows at 006e1300, help text per row, bit in the party's feedback word (retail code). Consumers: 0x1 subtitles (00631d80, 006a70a0), 0x2 hide-unequippable (006b9470), 0x8 minimap, 0x10 floating numbers (006027c0, 0068b7c0), 0x20 status summary pop-up against icons (00602eb0), 0x100 small font, whose only reader found centres two map buttons (00693650), 0x200 HUD, tooltips (00624af0).
- Tabs: `top.gui` merged into the eight in-game panels, `LBLH_x` lit for the page or hover (00627980, 00624c00, 00624c30, 00624cf0). Keys from keymap.2da rows 209..216 (00621210).
- Inventory: six lists through 006b2c90, names at 00756444, title and button at 006b2a80 (retail code). Worn items first with their mark (paired frame). New Items lists what giveItem added since the inventory last closed (clearing on close is inferred; retail keeps the bit in the save, the engine does not).
- Messages: opens on the dialog log (paired frame); title and button at 00624df0, 00624f70.
- Map: pins and notes 00692c70, 006929b0, 006927b0, 006927c0. Explored cells 00578c60, 005792d0, 004b4e80; unseen cells drawn with `blackdot` at four cells' size on both minimap (00688100) and map (006943d0); pins filtered by 00579210. Art tiled per 00687e40; party circles lbl_mapcircle (00693f60), tint inferred. Refusal is the OK box of 00692bc0. Retail saves the explored cells in the GIT `AreaMap` (005061d0, 00505da0).
- Galaxy map: 00694b40 first available and selectable row; models in 3D_PlanetDisplay and 3D_PlanetModel. `LB_MODULES` and `BTN_WARP` are bound only by the main menu (0067ace0). Live planet rows 12..16 name art that does not ship.
- HUD: `mipc` file per exact retail size (0068c4e2), 1:1 scale there. Other sizes are an engine choice: the compact file scaled by max(1, height/720). Panels scale in the engine; retail draws them unscaled inside a surround at larger sizes.
- Name entry: characters per 004184f0. Random name 006f9bf0 -> 007118c0 -> 00711390 from humanm/humanf/humanl, filtered by namefilter.2da.
- Feat screen: 006f3d60 builds Add Feat and Remove Feat; labels are bound. Rows of three icons per 006ce570, 006cda80, on level-up and the abilities feat tab (006abce0, 006ce0f0).
- Character sheet: the body stands in `charrec_light` (006b0e40, 006afda0, 006100f0). Clip `evil`, `good` or `align` + alignment/5 + 1 drives the emitters and the camera hook's height; stance evil, neutral or good on the body. Field of view 0x41b5ced9. MAINCG (006e8ef0, 006eb420) uses the same scene.
- Galaxy map: `galaxy.mdl` is emitters alone; planets zoom per camerahook in `zoomin`, then `rotate` (006933a0).

## While playing, in K1

Read from the executable for the Rust engine, whose code (`crates/ke-ui/src/play`) has the numbers.

- Order of drawing (0068b4a0): the small map, the controls of `mipc2`, the block of the target, the texts that rise, the signs for effects on the portraits.
- Small map (0068ab10): the picture of the area at its own size in a square window around the leader; what nobody has seen lies under `blackdot`, whose blue cross makes the grid; the arrow is the camera's direction against the clock from the north plus the turn of the map (004aa0f0).
- Two members of the party stand in the places 1 and 3. The mark for a fallen one is never shown: the program looks for `LBL_DISABLED1`, the layouts have `LBL_DISABLE1` (006898a0).
- Signs for effects (00685330): two stacks, the helpful one downwards from the top, the other upwards, ten units apart; from five on they begin at the edge and lie closer. At most nine on the leader and five on others.
- Slots (00689d80, 00688820, 006888e0): the program remembers an action for each slot, for those over the target one for each of four kinds of targets (0060fc00: doors and containers, mines, friends and things, enemies). Without it the first action is shown. Arrows and wheel go around the ends. An arrow pressed with the mouse can pause the game (option 0x8000). While Shift is down, the slot's key goes on to the next action (00621210), and a click forgets the queue first (0068ad20).
- An action that can't be done says why for five seconds, fading in the second half (0068ad60, 00689610).
- Block of the target (00686090): over the point of the target by 32 units and its own height, between the row of buttons and `TB_PAUSE`. Its point is 1.75 m over the place of a creature, 2 m for the tags `zaalbar` and `hk47` (0060ff30). It stays while the pointer is on it and for half a second after. The name is as tall as its text, and everything below moves with it (00685af0).
- Marks (0068a310): 64 units up to 5 m, down to 16 for creatures and 32 for things at 30 m. In a fight the mark comes in from 64 units more within half a second. Out of sight it is an arrow at the edge. Behind the camera the projection mirrors (0045d040), so the arrow is on the side where the target really is; the C++ engine has it on the other one.
- The pointer (006227e0, 006222f0): what it touches, or else the nearest thing within a tenth of the display's width and height (0063d780), not behind the camera and within 30 m. Over the target, or its name and bar (00684ed0), it shows what a click does (0061faa0).
- Pauses (005f3f10, 00602eb0): reasons in 006c00c0; "menu used" comes from the arrows, "target changed" only from the keys for targets in a fight, "action added" from nowhere. After the leader goes to open a door, the next automatic pause within five seconds comes one second later, and not in a fight. Somebody who falls pauses the game once in two seconds.
- Line of the fight (00687700, 00686ba0): most news stay; no way to the target, and fighting already, go after 2.5 seconds, and until then nothing else is said. While the key for explanations is down, the line says how they work (006856e0).
- Gains (0062eeb0, 0062ef90, 00625c60): gathered until the player has been free for a quarter of a second, then the box, or without it only the signs, which pulse for four seconds. Signs other than the journal's are heard a quarter of a second later (00686a20). K1's layout has no row for the sum of light and dark steps, but the program leaves room for it.
- Lessons (0062f4a0, 006aa670): up to three pages of `tutorial.2da` in `confirm` with an icon over the text. Names of keys come from `stringtokens.2da`, rows with the action code 25 (0041dd30, 00674b90).
- Conversations (006a8b40, 006a74b0, 006a7680): the picture between the bands is three sevenths of the display's width tall. The bands come in within half a second, and only then the first words. Words stand at the top of the lower band and make it taller when they need more than 100 units (006a7d30). When the player has to answer, they go to the upper band, which ends five units below them from then on (006a7ae0). The first reply is lit from the start (0041c040). Subtitles that are switched off hide words with a voice, but not above replies and not on computers (00631d80, 006a70a0).
- Computers (006a8eb0, 006a8400): the background is a row of `comptypes.2da`, the surround `comp0` or `comp1`. The static has 0.4 of its strength, and `computer_lp_04` hums at 30 of 127.
- Bubbles (006a9920, 006a9ce0): as wide as the layout beside the small map, otherwise as the display less 48 units at both sides. The way out (006c8050) lies below a bubble, and is dark until the whole party is there (00635350).
- Defeat (005f7200, 005f7330): everything goes but a box with one button; the picture turns black after twelve seconds within one, or at once with the button.
