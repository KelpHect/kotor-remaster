# Recon 71 - KotOR 2 rules and systems

What K2 (`swkotor2.exe`, Steam, SHA-256 `6a522e71...ffef`) does differently from K1. Addresses are K2's unless K1 is
named; `re_lookup.py --game k2 fn <address>` shows the function, `twin` the K1 one. Offsets are bytes in K2's
objects and differ from K1's. "Read" facts come from the code or a table; what is only concluded says so.

Two things hold everywhere:

- K2 is K1's code with additions. A function that isn't named here was not seen to differ, not proven equal.
- The game code was compiled without optimisation, so its functions follow the source closely and are about 1.8 times
  as long as K1's. Floating point still goes through the x87 registers.

## Combat

### To hit: 0x006a93a0 (K1 0x005a7ea0)

d20 + the sum of these against the target's defence. The debug log strings name most terms.

| Term | K2 | K1 |
|---|---|---|
| Base attack | table, plus the level scaling of enemies (below) | table |
| Main hand with something in the off hand | -6; +2 for a light off-hand weapon or a double blade; feats 9: +2, 85: +4; then feat 159: +1, 160 or 161: +2 | the same without 159 to 161 |
| Off hand | -10; feats 3: +4, 9: +6, 85: +8; then 161: +1 | the same without 161 |
| One weapon in one hand, off hand empty (dueling 113, 114, 115) | +1, +2, +3; also when both hands are empty | not for empty hands |
| Shooting at a target within 5 m | +1 for feat 139 and +1 for 140, else nothing | +10 for everybody |
| Melee against someone who holds a ranged weapon | +6, less 2 for each of the feats 139 and 140 (whose feats: the call takes the target in the source's order, concluded) | +10 |
| Another party member attacks the same target (190, 191, 192) | +2, +4, +6 | - |
| Ability | dexterity for ranged or finesse, else strength. Finesse needs dexterity above strength and feat 193 (lightsabers) or 194 (weapon wield 1 to 3), 0x006b8da0 | dexterity bonus lost when debilitated |
| Weapon focus | +1; lightsaber +1, +2, +3 more with 156, 157, 158 | +1 |
| Ranged, targeting feats 126 to 135 | +1 to +10 | - |
| The target is in the party, and a member has power 146 or 149 with alignment at most 40 | -1 or -2 (Crush Opposition) | - |
| The attacker is in the party, and a member has power 169 or 172 with alignment at least 60 | +1 or +2 (Inspire Followers) | - |
| Lightsaber form | see below | - |
| Effects | as K1 | |
| A companion, with the player's own character in the party | the player character's charisma modifier | - |

The off-hand attack and the extra attacks count in the round record at +0xae8 and +0xaec.

### Defence: 0x006a5110 (K1 0x005ad0e0)

10 + class bonus + natural + armor + shield + dodge (at most 10) + dexterity + effects, as in K1, plus:

- level scaling of enemies (below), column `armormult`;
- total defense stance (0x006daac0): +4, or +6 with at least 4 levels of scoundrel, sentinel, watchman or assassin
  (classes 2, 5, 13, 16);
- the lightsaber form, for some forms only against the creature's current target (+0x550 or +0x548);
- Battle Precognition (power 179): the wisdom modifier, when it is positive and the body armor has no armor value;
- -4 when debilitated or meditating.

### Lightsaber and Force forms

One form is active at a time (creature +0x1110, saved as `CurrentForm`, a row of `spells.2da`). Lightsaber forms only
work with a lightsaber in the right hand (0x005763e0). "Target" is the creature that is being fought, "others" is
everybody else.

| Form | To hit | Defence | Deflecting shots | Other |
|---|---|---|---|---|
| 258 Shii-Cho | +1 | others +3 | | |
| 259 Makashi | +3 against a lightsaber | | -5 | +3 damage |
| 260 Soresu | | target +2 | +4 | threat range one smaller |
| 261 Ataru | | target +3, others -2 | -4 | threat range one larger |
| 262 Shien | +2 | target -5 | +2 | critical multiplier +1 |
| 263 Niman | +1 | +1 | +1 | regenerates Force points in a fight at 30 % of the peaceful rate |
| 264 Juyo | | target -2, others -4 | | one more attack a round, +4 to confirm a critical |
| 265 Force Focus | | | | Force point regeneration rate +0.5 |
| 266 Force Potency | | | | powers cost 20 % more |
| 267 Force Affinity | | | | regenerates in a fight at 60 % of the peaceful rate |
| 268 Force Mastery | | | | powers cost 20 % more |

The code is at 0x006a93a0, 0x006a5110, 0x006e1c60 (deflecting), 0x006abf70 (damage), 0x006afcd0 (multiplier),
0x006e0b10 (threat, confirming), 0x005905f0 (attacks), 0x0056a800 (regeneration) and 0x006c4120 (cost). What the Force
forms do to the powers themselves (damage, range, difficulty) is in the script `k_sp1_generic`, which asks
IsFormActive.

### The roll: 0x006e0b10

1 misses and 20 hits, as in K1. A die inside the threat range rolls a second d20; when that hits too, the attack is
critical. Immunity against criticals (type 31) makes it a normal hit. Threat range and form are applied to the
threat number, which stays between 1 and 20.

### Deflecting: 0x006e1c60 (K1 0x005b8e50)

d20 + base attack bonus + item bonuses + effects 92 less 93, plus feats 1 (+3) or 24 (+6), against the attacker's
total. K2 adds: Force Redirection (power 163) +3; Deflect (feat 168) half the weapon master level, rounded up; the
form; and the attacker's Precise Shot (feats 240 to 244): -2, -4, -6, -8, -10. Reaching the attacker's total deflects
the shot, reaching it by 6 or more sends it back. 0x006e24b0 decides what can be deflected at all: Force Repulsion
(162) and Force Redirection (163) allow it without a lightsaber.

### Damage: 0x006adec0 and 0x006abf70 (K1 0x005a9050, 0x005a8be0)

- Strength: a positive modifier counts half in the off hand and one and a half times for a single or double blade
  with an empty left hand. K1 always adds it once.
- Power Attack gives +3, Improved Power Attack +7. K1: +5 and +10.
- Feats 153 to 155 (any weapon) and 172 to 174 (melee): +2, +4, +6; the better one counts.
- Precise Shot (240 to 244), ranged: +1, +2, +4, +6, +8.
- Unarmed: Echani Strike (209 to 211) 1 to 3 d4 and Unarmed Specialist (212 to 219) 1 to 8 d4, both.
- Force Fury adds the bonus in the stats (+0x120, saved as `FuryDamageBonus`, -1 for none).
- On a critical hit the weapon's dice are rolled as often as the multiplier says, and the damage bonus, strength and
  specialization count that often too. Sneak attack, massive critical dice and the bonuses of effects count once.
- Enemies with level scaling multiply the dice, see below.
- Damage below 1 becomes 1 before the target's resistances.

Extra effects of a hit: feats 221, 222, 223 roll 1 to 3 d6 (0x006df2a0); feats 228 to 230 have a chance of 20 % on a
critical shot (0x006db4a0).

### Taking damage: 0x00541fd0 (K1 0x004d0e40)

Damage meets immunity first (0x00542e00, K1 0x004cf160), then this function, and that of the weapon itself damage
reduction last (0x00541430, K1 0x004d09e0). The order is the same in K1.

After the damage resistance of effects: Ignore Pain (150 to 152) or Inner Strength (169 to 171) take 5, 10 or 15 %;
Improved Toughness (123) takes 10 %, at least 2; Wookiee Toughness takes 2 (feat 95), 5 and 5 % of the rest (224) or 8
and 10 % of the rest (225). K1 has the flat values only: feat 123 takes 2, feat 95 takes 2.

### Attacks in a round

1, plus at most 2 from effects, plus 1 for Flurry or Rapid Shot (feats 11, 53, 91 and 26, 30, 92), plus 1 for Juyo
(0x005905f0). The round lasts 3000 ms (0x0058e730), as in K1.

## Enemies that follow the player's level

Creature templates have `MultiplierSet`, a row of `autobalance.2da` (creature +0x250), and the engine notes the
player's level when the creature is made (`PCLevelAtSpawn`, +0x251; the global number `G_PC_LEVEL` before that). It
never applies to party members (+0x11ac) or player characters. L is the noted level, at least 1:

| Value | Added or multiplied | Code |
|---|---|---|
| Level, for spells and such | + int(L x levelmult) - 1 | 0x006a4e00 |
| Base attack | + int(L x tohitmult) | 0x006a6f80 |
| Defence | + int(L x armormult) | 0x006a5110, 0x0057e530 |
| Saves | + int(L x savemult) | 0x006b73a0, 0x006b75c0, 0x006b77e0 |
| Weapon dice | x (int((L - 1) x damagemult) + 1) | 0x006adec0, 0x006a9100 |
| Base vitality, when the creature is made | x (int((max(L - 1, 1) - 1) x vpmult) + 1) | 0x0058bce0 |
| Challenge rating for experience | L + crmod, at least 0 | 0x00575b20 |

Doors and placeables note the level too (`PCLevelAtSpawn`, 0x00617980, 0x005f4c00).

## Feats and powers that the code itself tests

Most feats and powers work through scripts and effects. These are the ones that the executable asks for by number;
K1's own ones (3, 9, 12, 13, 55, 60 to 69, 84, 85, 88 to 90, 93, 95, 98 to 103, 113 to 124) are left out unless they
changed.

| Feat | Effect | Code |
|---|---|---|
| 13, 21, 22 Conditioning | +1, +2, +3 to all base saves. K1 only knows 13 | 0x006b73a0 and the next two |
| 88, 89, 90 Force Focus | +2, +3, +4 to the save difficulty of powers (K1: +1, +2, +4) | 0x0058a1c0 |
| 125 Evasion | no damage at all after a successful reflex save in GetReflexAdjustedDamage | 0x00687a00 |
| 126 to 135 Targeting | see combat | 0x006a93a0 |
| 139, 140 Close Combat | see combat | 0x006a93a0 |
| 143 Regenerate Force Points | +0.25 to the Force point rate | 0x0056a800 |
| 149 Dark Side Corruption, 167 Light Side Enlightenment | companions follow the player's alignment more strongly, see influence | 0x0056ae40 |
| 168 Deflect | see combat | 0x006e1c60 |
| 193, 194 Finesse | see combat | 0x006b8da0 |
| 195 Mobility | +0.1 to the movement factor, which stays between 0.125 and 1.5 | 0x00576610 |
| 196 Regenerate Vitality Points | +0.5 to the vitality rate | 0x0056a230 |
| 197 Stealth Run | stealth doesn't slow the creature down, running animation in stealth | four movement functions |
| 199 Survival | bonus to saves by vitality left: under 50 % +1, 40 % +2, 30 % +3, 20 % +4, 10 % +5; an attack bonus in 0x00582010 | 0x006e4630 |
| 200 Mandalorian Courage | immune to fear, as with feat 98 | effect "set state" |
| 201 Personal Cloaking Shield, powers 156 to 158 Force Camouflage | stealth without the skill or a belt; Camouflage also gives rank 1, +4, +8 | 0x006b7a00, 0x006b7bb0 |
| 202 Mentor | the party gets 3 % more experience, from level 7 of the mentor 5 %, from 13 on 7 %, rounded up | 0x005fe0c0 |
| 203 Implant Switching | the implant buttons of the main interface | 0x0074da40 |
| 206 War Veteran | +25 vitality. For anyone but the player's own character it is 25 **for each level** | 0x0057e8c0 |
| 207 | the unarmed fighting style of the Echani; never offered as a choice | 0x006be150 |
| 238 Mine Immunity; 239 Point Guard | mines don't go off for the creature; for anybody while the party leader has 239 | 0x00622750 |

Two more for all creatures: a Shield Breaker feat exists in the table (220) and works in 0x006df2a0, and the save
difficulty of Force Scream (powers 159 to 161) is 5 higher.

## Force points, vitality and their regeneration

Maximum vitality (0x0057e8c0) and Force points (0x0057eca0) are K1's sums. New: Wookiee Toughness gives 2, 3 or 4 a
level (95, 224, 225); bonus Force points of scripts (+0x11f4) are added; effect 109 gives 50 more to consulars, Jedi
masters and Sith lords (classes 4, 12, 15); droids have none.

Powers cost (0x006c4120; K1 0x0059b8a0) the base times `forceadjust.2da` by side and alignment as in K1, but the
charisma modifier (stats +0xf8) takes 5 % off a surcharge for each point (never below the base), the Force rating of
the room changes the cost by rating / 20 (cheaper above neutral, dearer below), and the forms 266 and 268 multiply by
1.2. The minimum is 1.

Both come back by themselves in the step of the creature. K1's table gives a percentage of the maximum for each second:
vitality 0 always, Force points 0 in a fight and 1 in peace, never less than 0.0001 a second (0x004fe210). K2 has new
rules, with the values in `regeneration.2da`. Vitality (0x0056a230):

    rate = base + constitution modifier x ConModBonus + skill bonus + 0.5 with feat 196
    points a second = rate / TimePerHP            TimePerHP 6, base 1 in peace and 0 in a fight, ConModBonus 0.3

Every effect of type 113 doubles the rate, whatever its percentage says. The skill bonus should be rank x 0.1 (repair
for droids, treat injury for others), but the code asks for the row "SkillRankBons" while the table has
"skillrankbonus", so it is 0. DisableHealthRegen stops all of it. A stance from SetFakeCombatState counts as peace.

Force points (0x0056a800):

    rate = base + wisdom modifier x WisModBonus + 0.25 with feat 143 + percentage / 100 of every effect 112
           + 0.5 with form 265, then plus or minus the Force rating of the room in percent
    points a second = maximum x rate / FPRegenTime     FPRegenTime 90, base 1 in peace and 0.1 in a fight, WisModBonus 0

With Niman (and a lightsaber) the base in a fight is 0.3, with Force Affinity 0.6. The rating of the room
(`Rooms/ForceRating` in the ARE, -100 to 50) helps light characters and hurts dark ones by its sign; it is also added
to or taken from their saves (0x006e4630). Neutral characters don't feel it.

## Skills

Eight skills as in K1, with the same feats. GetSkillRank (0x006b7bb0) stops at 127. Security goes by intelligence, not
wisdom (`skills.2da`). While a creature works at a console, the console's own bonus is added to computer use
(placeable +0x494).

## Level and experience

- The level limit is 50 (server info +0x94, 0x007eb5c0; K1: 20), and `exptable.2da` goes on in the same rule
  (500 x level x (level - 1)).
- Companions get 80 % of the experience (`npc.2da`, as in K1). One who was away gets the rest when he is made in an
  area (0x005fd480: the party's total is kept at +0x16c of the party table).
- Skill points a level: the class's `skillpointbase` + intelligence modifier, at least 1, and four times that at level 1
  (0x00846200). K1 halves: 4 x (base / 2 + modifier) at level 1, then (base + modifier) / 2. The bases in the table were
  about halved for it (soldier 1, scout 3, scoundrel 4, guardian 1, consular 2, sentinel 3).
- Feats 183 to 189 make awareness, computer use, demolitions, repair, security, stealth and treat injury a class skill
  (0x00844ff0). A class skill costs 1 point and may reach level + 3, another one 2 points and half of that, as in K1.
- All classes use the attack table `CLS_ATK_1`, so everybody's base attack is the level. K1 has the slower `CLS_ATK_2`
  for scout, scoundrel, consular, sentinel and expert droid.
- Feats and powers a level come from `featgain.2da` and `classpowergain.2da` by class level, now up to 50 (0x006bdf80,
  0x006babd0). A power needs a level in the column of its class in `spells.2da`, which each prestige class has.
- Experience goes to a second class with K1's penalty: 20 % less for each class two or more levels behind, except the
  highest one (0x006b7060). Prestige classes fall under it.
- The first time the player's own character may level up outside of a dialogue, the script `k_level_dlg` runs once
  (0x006b6bd0, global number `000_Level_Dlg_Fired`).
- Companions get their own feats at fixed levels: `feat.2da` has a column for handmaiden, baodur, hanharr, hk47, g0t0,
  atton and kreia with the level (255: this companion may never take the feat). 0x006bedf0 gives them when a companion
  levels up by itself, 0x008470a0 in the level-up screen, 0x006be150 forbids.
- `feat.2da` also has `jcn_pc_granted`, `jgd_pc_granted` and `jsn_pc_granted`: what only the player's own Jedi gets.

### Prestige classes

Classes 11 to 16 are ordinary rows of `classes.2da`. The engine has no rule for who may take one: the dialogue with
Kreia calls AddMultiClass, and from then on the second class takes the levels. A creature has at most 2 classes; a
third one replaces the second (0x006bdcd0).

## Influence

One number for each of the 12 roster slots in the party table (+0x11c, 32 bits; saved as `PT_INFLUENCE` with a list of
`PT_NPC_INFLUENCE`). -1 means "not set"; the first use puts in `BaseInfluence` of `influence.2da` (50 everywhere).
Get is 0x005fa9c0, set 0x005fa9f0, the script side 0x00687230.

Influence moves the companion's alignment (0x0056ae40). It runs after a script changed influence, when the player's
alignment changes, after a level-up, and when a companion becomes available, is made in an area or joins. All companions
follow, except Kreia, who always keeps her own.

    I  = influence + 3 x charisma modifier of the player's own character, clamped to 0..100
    i  = (I - 50) x f / 50                 f = 1, more for a prestige class (below)
    p  = (G_PC_Align_Val - 50) / 50        the player's alignment as a global number
    k  = i x p
    A  = own + (100 - own) x k             k > 0
         own x (1 + k)                     otherwise
    alignment = A cut to a whole number, clamped to 0..100

"own" is the companion's starting alignment (stats +0x18c, saved as `BaseCNPCAlignment`). So high influence pulls a
companion to the player's side and low influence pushes away from it. f is 1 + 0.2 x s for a dark player (alignment at
most 40) with feat 149 and the class Sith Lord, or a light one (at least 60) with feat 167 and the class Jedi Master;
s is 1 for class levels 1 to 6, 2 from 7, 3 from 11, 4 from 15, 5 from 19.

A script that shifts the player's alignment (AdjustAlignment, 0x006ad400) writes `G_PC_Align_Val` and then runs this
for the companions, unless its last argument forbids it.

## Party

- 12 roster slots (K1: 9), three party members including the player, and 3 puppet slots
  (Bao-Dur's remote is one). A puppet belongs to a member (creature +0x11f8 slot, saved as `AssignedPup`), comes and
  goes with it and has the faction 23.
- The player's own character can be away. "Player made" is a flag of the creature (+0x1200, saved as `PlayerCreated`);
  rules that K1 ties to the player character ask for it.
- The party table (server +0x1f0b4) in memory: number of members +0x00 and of puppets +0x04; roster numbers of the
  members +0x08 and of the puppets +0x10; object ids of the roster +0x1c; available +0x4c and selectable +0x7c;
  galaxy map +0x88 to +0x108; leader +0x114; the controlled companion +0x118 (-1 for the player's own character);
  influence +0x11c; puppet ids +0x14c, available +0x158, selectable +0x164; experience +0x16c, credits +0x170,
  components +0x174, chemicals +0x178, swoop upgrades +0x17c (3); played seconds +0x1a8; Pazaak cards +0x1b4 (23) and
  side deck +0x210 (10); solo mode +0x238; cheat used +0x23c; last forfeit violation +0x24c and conditions +0x250; map
  locked +0x258; no regeneration +0x25c.
- Roster order in the code: atton, baodur, mand, g0t0, handmaiden, hk47, kreia, mira, t3m4, visasmarr, hanharr,
  disciple. `influence.2da` has another order and is searched by tag.

## Weapon sets and equipment

20 equipment slots: 18 and 19 (bits 0x40000 and 0x80000) are the right and left hand of the second set. The number of
slots is a constant in the loops (0x00681050 and others). ActionSwitchWeapons and the button in the interface queue AI
action 71 (0x005df920). It takes no time: it clears the queues of the creature and of its round, takes all four weapons
off, puts them on crosswise, and orders the attack on the target of the round again.

## Dialogue

The file format keeps K1's fields. The new ones, all optional:

| Where | Field | Meaning |
|---|---|---|
| Entry, reply | `Script` + `ActionParam1` to `5`, `ActionParamStrA` | first script with five numbers and a string |
| | `Script2` + `ActionParam1b` to `5b`, `ActionParamStrB` | second script; both run, in this order |
| | `NodeUnskippable` | the player can't skip this line (0x00545520) |
| | `AlienRaceNode`, `Emotion`, `FacialAnim` | voice and face, see below |
| | `PostProcNode`, `RecordVO`, `RecordNoVOOverri`, `NodeID`, `Changed`, `VOTextChanged` | for the authoring tool; the engine doesn't read them |
| Link | `Active` + `Param1` to `5`, `ParamStrA`, `Not` | first condition |
| | `Active2` + `Param1b` to `5b`, `ParamStrB`, `Not2` | second condition |
| | `Logic` | 0: both must hold, else one is enough |
| Dialogue | `AlienRaceOwner` | race for all lines without their own |

- Before a script runs, the engine copies its five numbers and its string into the script machine (0x006fd840, numbers
  at +0x00, string at +0x14). GetScriptParameter and GetScriptStringParameter read them there. Nothing clears them, so
  a script that is started in another way still sees the last ones.
- Conditions (0x006c8110 for the first line, 0x006ce710 for the lines after a reply, 0x006cd5b0 for replies): `Not`
  turns the first answer round, `Not2` the second. **Both scripts always run**, also when the first has decided. A link
  without scripts holds; with one script that one decides, whatever `Logic` says.
- A line whose speaker isn't there is passed over, as in K1.
- Voice: a line without `VO_ResRef` whose node or dialogue names a race takes its sound from `alienvo.2da`: the row is
  the race, the column the label of `Emotion` in `emotion.2da` (0x006c67e0). `FacialAnim` is a row of `facialanim.2da`.
- Voice files lie in `streamvoice/<first 3 characters>/<the rest without the last 3>/<name>` when the first three are
  `gbl`, `avo`, `000` or a number above 0, else in `streamvoice/<name>` (0x006cc140, 0x0070c0c0). K1 has a rule of the
  same shape under `streamwaves`.
- The time a line stands is K1's (0x006c9770, K1 0x0059ff50): the voice, else the string's own time, else 0.1125 s for
  each character when that time is under 0.15 s; never less than `Delay` seconds.
- If a script of a line made an object that hasn't reached the client yet, the line waits up to 1500 ms (0x006c9c00).
- Camera: 0x007c41f0 (K1 0x006306e0) works as in K1. Speaker and listener turn to each other, the body only as far as
  the head can't; angle 1 moves back by `CU_PB_Range` of the running animation (K2: 0.25 more for appearance 565); angle
  5 keeps the shot; angle 6 is the camera `CameraID` of the area.
- A node's video effect of -1 now means "none" in every shot, as -2 does, so an effect ends with its line, unless a
  script holds it (EnableVideoEffect, interface +0x1028). In K1 only a fixed camera can have an effect, and without a
  number of its own it leaves the last one on.
- The dialogue `carth` has shots of its own in the code: other distances for appearances 289, 290 and 363, and a moved
  fixed camera. They only apply without mod folders (0x00545760 sets the flag 0x00a7fd1c).

How often the shipped dialogues (1147 files) use them: 887 entries and 570 replies have a second script, 8,183 links
give a first number, 1,960 links have a second condition, 161 links use `Logic` 1, 670 links use `Not` and 346 `Not2`,
897 lines can't be skipped, 318 entries have a `FacialAnim`.

## Saves

A save has K1's files (see [47](47_ORIGINAL_SAVES.md)): `SAVES:%06d - name` with `savenfo`, `partytable`, `globalvars`,
the screenshot and `savegame.sav`, an ERF of type `MOD V1.0` with everything from `GAMEINPROGRESS`. All of it is GFF
V3.2 as before; K2 adds fields and removes one. There is no version number for it. Read from the writers and, where
named, the readers; no save of K2 was at hand to check against.

Order of the writer 0x00534600 (K1 0x004b3110): the current module (0x00530660), `partytable` (0x005fd440), `globalvars`
(0x00656640), `pifo` with the player's own character (0x0055d7f0, only when the flag 0x00a7d88c is set), `savenfo`, then
the ERF. The automatic save for the player's character (0x0053af20) writes the same `savenfo`.

**savenfo**: `TIMESTAMP` (DWORD64, local time as a Windows file time), `PCNAME` (string), `SAVENUMBER` (DWORD) and
`STORYHINT0` to `STORYHINT9` (BYTE each) in place of K1's `STORYHINT`. `CHEATUSED` has a second bit: folders with mods
were active (0x00407380).

**partytable** (written 0x005fb1a0, read 0x005fbf60). All other fields are K1's.

| Field | Type | Content |
|---|---|---|
| `PT_PCNAME` | string | name of the player's own character |
| `PT_ITEM_COMPONENT`, `PT_ITEM_CHEMICAL` | DWORD | components and chemicals |
| `PT_SWOOP1` to `PT_SWOOP3` | DWORD | swoop upgrade in each slot, a row of `swoopupgrade.2da` |
| `PT_NUM_PUPPETS`, `PT_PUPPETS` with `PT_PUPPET_ID` | BYTE, list of INT | puppets in the party |
| `PT_AVAIL_PUPS` with `PT_PUP_AVAIL`, `PT_PUP_SELECT` | list of 3, BYTE | |
| `PT_AVAIL_NPCS` | list of 12 | K1: 9 |
| `PT_INFLUENCE` with `PT_NPC_INFLUENCE` | list of 12, INT | -1 when it was never set |
| `PT_PAZAAKCARDS` with `PT_PAZAAKCOUNT` | list of 23 INT and one BYTE | K1: 18 and one. The last is `PT_CHEAT_USED` again |
| `PT_TUT_WND_SHOWN` | VOID, 33 bytes | K1: 6 bytes |
| `PT_COM_MSG_LIST` with `PT_COM_MSG_MSG`, `_TYPE`, `_COOR` | string, DWORD, BYTE | the fight messages, a second list beside `PT_FB_MSG_LIST` |
| `FORFEITVIOL`, `FORFEITCONDS` | INT | **in the tenth element of `PT_PAZSIDELIST`** |
| `PT_DISABLEMAP`, `PT_DISABLEREGEN` | INT | **in the last element of `PT_COST_MULT_LIST`** |
| the pending status summary: K1's fields and `DARKALIGNSOUND`, `LIGHTALIGNSOUND` (BYTE), `INFGAIN`, `INFLOST`, `MAXFPGAIN`, `MAXFPLOST` (INT) | | also there |

The fields in bold are no mistake of these notes: the writer still holds the struct of the last list element and puts
them into it, and the reader does the same. A reader that looks for them at the top level finds nothing.

**Creatures** (in `GIT`, `AVAILNPC%d` for 12 companions, `AVAILPUP%d` for 3 puppets, `pifo`):

| Field | Type | |
|---|---|---|
| `ItemComponent`, `Chemicals` | DWORD | beside `Gold` |
| `PlayerCreated`, `AssignedPup`, `BonusForcePoints` | INT | written twice, by 0x006b3d10 and by 0x00574500, into the same struct |
| `ForceAlwaysUpdate` | BYTE | |
| `BaseCNPCAlignment` | CHAR | the companion's own alignment, see influence |
| `FuryDamageBonus` | CHAR | -1 for none |
| `CurrentForm` | DWORD | row of `spells.2da` |
| `MultiplierSet`, `PCLevelAtSpawn` | BYTE | level scaling |
| `Hologram`, `WillNotRender`, `IgnoreCrePath`, `Confused` | BYTE | |
| `BlindSpot` | FLOAT | degrees, see stealth |

`FollowInfo` is written as in K1 (0x005751b0).

**Other objects**

| Object | New fields |
|---|---|
| Item (0x00602dd0) | `UpgradeLevel` BYTE, `UpgradeSlot0` to `UpgradeSlot5` INT (-1 for empty); each property `PropUpgrade` WORD |
| Door (0x0061bfe0), placeable (0x005f18c0) | `NotBlastable` BYTE, `OpenLockDiff` BYTE, `OpenLockDiffMod` CHAR, `OwnerDemolitionsSkill` INT, `UseTweakColor` BYTE, `TweakColor` DWORD, `PCLevelAtSpawn` BYTE; placeable also `OnFailToOpen` ResRef |
| Trigger (0x00621ba0) | `OwnerDemolitionsSkill` INT |
| Encounter (0x006272c0) | `GuaranteedCount` INT in a creature entry |
| Area properties (0x0052b0d0) | `DisableTransit` BYTE |
| Running power (0x005859f0) | `FinalForceCost` INT |

## Items and their upgrades

An item has six upgrade slots (+0x2f4, saved as `UpgradeSlotN`). A slot holds the row of `upgrade.2da`, or -1. The table
gives the part's template and its kind (`upgradetypes.2da`):

| Item (type in `baseitems`) | Slots | Kinds |
|---|---|---|
| Lightsaber (39 to 41) | 0 and 2 power crystals, 1 colour, 3 to 5 lens, emitter, cell | 0, colour from `upcrystals.2da`, 1 to 3 |
| Ranged (3 to 5) | 0 to 2 | 4 to 6 |
| Melee (0 to 2) | 0 to 2 | 7 to 9 |
| Armor (31 to 38) | 0 and 1 | 10 and 11 |

- Only an item with `UpgradeLevel` above 0 can be upgraded (0x006076d0). A part of a higher `UpgradeLevel` than the item
  is listed but can't be used, except in lightsabers, where the level isn't asked for (0x008ceb00).
- Putting a part in copies the part's properties to the item and marks each with `PropUpgrade` = slot + 1 (0x00615d60);
  taking it out removes the properties with that mark (0x00615e90). K1 switched properties on that the item already had
  (`Upgrades` bits and `UpgradeType`); K2 still reads and saves those two.
- A new colour crystal replaces the whole item by the template that `upcrystals.2da` names for the length of the blade,
  and copies the other slots over (0x008cdb00).

## Making and breaking items

ShowUpgradeScreen opens a choice between upgrading and making items (0x007cd7e0). Workbench: panel `component_p`
(0x008d1020), currency components, skill Repair. Lab station: `chemical_p` (0x008d6b90), chemicals, skill Treat Injury.

| | Workbench | Lab station |
|---|---|---|
| Table | `itemcreate.2da`, or the one that the script names (`itemcreatemira`, `tutitemcreate`) | `chemicalcreate.2da` |
| Unit price of an item | price / 20, at least 1 (0x008d6b40) | price / 2, at least 1 (0x008db5e0) |
| Making costs | the unit price | the unit price |
| Breaking gives | unit price x min(rank / 20, 1), at least 1 (0x008d6090) | the same |

- A row can be made when the rank in `base_skill` reaches the row's `skill` (`skillLevel` in the lab's table); other
  rows have another colour and refuse (0x008d3900, 0x008d8c50). `group` sorts the rows into filters, five at the
  workbench and four in the lab. I found no reader for the columns `level` and `align`.
- The rank for making is that of the server's player creature, the rank for breaking that of the character whom the
  script gave to the screen.
- An item with a part in one of its slots can't be broken down (0x008d4680), and the workbench doesn't list items that
  the lab's table has (0x008d2ff0).
- The screen asks for a confirmation when more than 50 x level units would be spent, or gained (at most 250 for the
  latter).
- The script action GetChemicalPieceValue divides by 20, the lab by 2, so the two don't agree.

## Stealth and perception

Numbers and timers are K1's: every 20 s a creature that hides draws 11 to 20 for it, and every creature 1 to 20 for
spotting when it searches, else 1 to 10 (0x00576dc0).

Spotting (0x00578850, K1 0x004f1fd0) is awareness (half of it when not searching) + number - stealth - number of the
one who hides. The terms below come on top, and a result above 0 sees:

| Term | K2 | K1 |
|---|---|---|
| The player hides behind an observer who isn't a player | -10 inside `BlindSpot` degrees (template field, default 120) | -5 inside 90 degrees |
| The observer runs (+0x11bc) | -5, also for hearing and for finding mines | - |
| The observer fights | -10 | -10 |
| The one who hides stands still, the observer stands still | -5, +5 | the same |
| Distance d beyond 6 m | **+** (d / 3 - 2) | - (d / 3 - 2) |

The sign of the last one really is turned round in K2 (read in the machine code at 0x0057900f): inside the range of
sight, far observers spot better than near ones.

- Who may hide (0x0077fe50): the skill can be used, the area doesn't forbid it (+0x2e4), and there is a stealth item (as
  in K1), or feat 201, or one of the powers 156 to 158.
- A puppet follows its owner into stealth and out of it (0x0076d9e0).
- Stealth of the party ends as in K1 (0x005fef20): in an area of restricted mode, when solo mode ends, and when a
  dialogue loads; for the last one SetKeepStealthInDialog can forbid it.

## Swoop racing and the turret

The minigame object is K1's, with the same movement, sideways steps and tunnel. What is different:

- The mouse steers swoops, and the keys only while it rests (0x007ac470). `UseInertia` does nothing (0x00837960).
- Followers meet when their balls touch at the ends of a step or cross on the way (0x008369f0). Mines push the swoop straight
  away, and it is invulnerable for twice the time of its file.
- An obstacle with a script of its own keeps the player's from running (0x008354c0). One that is hit by a bullet hears of it
  twice and is gone (0x0083a5b0).
- A race counts as won against the rivals' times in the scripts of the module after it: 41.27, 44.73, 50.03 and 58.01 seconds on
  Telos (`k_207tel_enter`), 43.04, 47.11, 51.64 and 55.01 on Onderon (`k_503_enter`). A player made of code
  needs 43.9 and 44.4 seconds with a swoop as it comes, and 30 on Telos with the best parts.

- Upgrades: at the start the game takes the row in each of the three slots of the party table and looks up its `level`
  in `swoopupgrade.2da` (0x00839260). What a level changes is up to the scripts (SWMG_GetSwoopUpgrade).
- Three more script events: `OnAccelerate` (number 10) and `OnBrake` (11) run on the player's input for speed and brake
  (0x007b12c0, where the turret game fires instead); `OnHitWorld` (12) is loaded, but I found nothing that runs it.
- Jump: SWMG_SetJumpSpeed sets the upward speed (+0x118); each step adds it to the height and takes 45.8 a second from
  it (0x00837960).
- Shots in the turret game hit walls and creatures of the area in the module `107PER` only; a creature gets event 11
  with a number from the shot, its damage I conclude (0x0083a5b0). Elsewhere they only hit enemies and obstacles, as in
  K1.
- The swoop upgrade screen is `swoopup_p` (0x008db630); it finds the parts in the party's items by tag. A part that is taken out
  again goes back to the party, but the swoop stays as good as with it, because only rows that aren't 0 are taken over
  (0x008ddf20, 0x008df5b0). The shipped game never opens it: the only script that does, `k_ptar_swoopup`, is run by no
  dialogue, placeable, creature or area, the twelve parts of `swoopupgrade.2da` have no templates, and most pictures of
  the panel are missing.

## Pazaak

Game 0x0088aac0 and rules 0x008fe6f0 to 0x008ffec0 (K1 0x006e4360 on). Up to 9 cards, limit 20, first with three sets
wins, main deck of four times 1 to 10: as in K1. New:

- **Nine cards** on the table win the set when the total isn't over 20 (0x008fef20). K1 only stops the player there.
- **Tie**: the side that played the tiebreaker card wins, otherwise a draw.
- Side cards have 23 kinds instead of 18:

| Kind | In `pazaakdecks.2da` | Card |
|---|---|---|
| 0 to 5, 6 to 11, 12 to 17 | `+n`, `-n`, `*n` | plus, minus, either, as in K1 |
| 18 | `TT` | tiebreaker, plus or minus 1 |
| 19 | `$$` | double: worth as much as the card before it |
| 20, 21 | `F1`, `F2` | turns the sign of all 2 and 4, or 3 and 6, on the player's own side |
| 22 | `VV` | 1 or 2, plus or minus |

- The opponent plays by K1's numbers (stands at 18 or more, asks what its hand could still give, 0x008ff080), also
  stands with nine cards of its own once the other side stands, and knows how to use the new cards (0x008ff430).
- Rows 10 to 14 of `pazaakdecks.2da` are, by their names, the decks of K2's opponents; a row below 0 picks one at
  random (0x008ffaf0).

## Screens and options

Panels whose layout files K1's program doesn't name:

| Panel | Layout | Code |
|---|---|---|
| Choice between upgrading and making | `upgradesel_p` | 0x008c6650 |
| Items that can be upgraded | `upgradeitems_p` | 0x008c80f0 |
| Workbench, lab station, swoop | `component_p`, `chemical_p`, `swoopup_p` | 0x008d1020, 0x008d6b90, 0x008db630 |
| End of the game after a death | `gameover_p` | 0x00760210 |
| Music of the title menu | `titlemusic_p`, `musictable.2da` | 0x008fc8e0 |
| Demo picture (ShowDemoScreen) | `demo_p` | 0x00880150 |

The type information also names a legal screen, a box for a lost controller and a speed button.

- After a death K2 shows `gameover_p` at once (0x0079c0e0). K1 first slows the game down to a fifth over 4 s.
- The effects Force Fury (111) and Force Sight (114) on the leader switch a full-screen effect on (0x007e6ce0), but not
  in a dialogue.
- New keys in `swkotor2.ini` (0x007b88b0): `Reverse Ingame YAxis`, `ForceSpeed`, `Anti Aliasing`, `Anisotropy`, and, by
  their names for the figure on the title screen, `CurSithLord`, `GameCompleted`, `PCGender`, `AppearanceType`,
  `BodyVariation`, `TextureVariation`.
- The title screen shows one of the models `mainmenu01` to `mainmenu05`, chosen by `CurSithLord` 0 to 4 (0x00880740;
  that this key feeds the option byte +0x14 is concluded).

## Modules and areas

What is mounted in which order is in [58](58_KOTOR2.md): new are the dialogues in `<module>_dlg.erf` and the folders
of mods. The loader is K1's otherwise: the archives are added by a thread of their own (0x00715c00, K1 0x004094a0) while
the main thread draws the load screen and sleeps 10 ms at a time (0x0055fa90). The steps of a load are the same calls in
the same order (0x005582f0, 0x0055a460, 0x0055a650).

New in the files (readers 0x00523870, 0x007a2fb0): `DisableTransit` (takes the travel buttons off the map),
`Grass_Emissive`, for each room `ForceRating` and `DisableWeather`, and three layers of dirt with colour, size, formula
and function each (`DirtyARGBOne` and so on). Doors and placeables in the GIT can have `UseTweakColor` with
`TweakColor`.

## Numbers that changed

| | K1 | K2 |
|---|---|---|
| Level limit | 20 | 50 |
| Companions, puppets | 9, 0 | 12, 3 |
| Equipment slots | 18 | 20 |
| Kinds of Pazaak cards | 18 | 23 |
| Attack bonus for shooting from close by | +10 | none without feats |
| Vitality back in peace | nothing worth counting | (1 + 0.3 x constitution modifier) / 6 a second |
| Force points back in peace, in a fight | 1 % of the maximum a second, nothing | 1.1 %, 0.11 % |
| Wait before the credits or the menu after EndGame | 5 s | 60 s |

The round (3 s), the heartbeats, the limits of the queues and the step of the server didn't change, see
[72](72_K2_MAIN_LOOP.md).

## Not looked at

The level-up screens in detail, the animation tables, sound and movies, and the drawing code. Differences there are
likely.
