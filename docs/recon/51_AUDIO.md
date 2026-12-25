# Recon 51 - the sound of both games

K1 is `swkotor.exe` 1.0.3 (SHA-256 `0290889e...6e7`) with `Mss32.dll` 6.5h and `msssoft.m3d`; K2 is `swkotor2.exe` 1.0.2
(`6a522e71...fef`) with `Mss32.dll` 9.3u. Both use the same classes, so most rules are the same; where K2 differs, it says
so. The Rust engine follows this in `crates/ke-audio`, whose comments name the functions again. Section 12 lists where the
C++ engine differs.

## 1. Shipped files

| Folder | Files | Contents |
|---|---:|---|
| K1 `streamwaves` | 13,799 | MP3 32 kHz mono behind a RIFF of 58 bytes |
| K1 `streamsounds` | 970 | behind 470 bytes: PCM 16 bit, 22,050 Hz mono (948) or stereo (18), 44,100 Hz mono (4) |
| K1 `streammusic` | 119 | MP3 44.1 kHz stereo behind the same RIFF (68); behind 470 bytes: IMA ADPCM stereo 44.1 kHz (47), PCM (4) |
| K2 `streamvoice` | 17,098 | MP3 32 kHz mono behind the RIFF, one of them 22,050 Hz |
| K2 `streamsounds` | 830 | behind 470 bytes: PCM 16 bit, 22,050 Hz mono (779) or stereo (35), 44,100 Hz mono (16) |
| K2 `streammusic` | 160 | MP3 behind the RIFF: 44.1 kHz stereo (82), 22,050 Hz stereo (72), 32 kHz mono (5), 22,050 Hz mono (1) |

Sounds in BIF and module archives are plain WAV files.

How a stream is opened (K1 005dbd30, K2 0070caa0): a file that begins with `RIFF` and is longer than the RIFF says holds an
MP3 behind it, and the RIFF itself only pretends to be 8-bit PCM. Otherwise the real WAV begins at byte 470. ID3 tags may
come before the MP3 frames and a `TAG` after them.

Miles plays every frame of an MP3, also the first one, which holds the Xing or Info header and is silent, and it doesn't cut
off the samples that encoders add at the start. So a line is heard about 70 ms after it starts, and its length counts all
frames. K2 lines of variable bit rate are measured the same way.

## 2. Area audio

`GIT` root `AreaProperties` carries:

- `MusicDay`, `MusicNight`, `MusicBattle` - row ids in `ambientmusic.2da`;
- `AmbientSndDay`, `AmbientSndNight` - row ids in `ambientsound.2da`;
- `AmbientSndDayVol`, `AmbientSndNitVol` - 0..127;
- `MusicDelay` - milliseconds.

Tracks of both tables lie in `streammusic` (005dca30 is called with the flag for music for both), stingers in
`streamsounds`; K2 looks for stingers in `streammusic` first (00891aa0).

`EnvAudio` and `AmbientScale` come from the ARE `Rooms` list (loader 00509780); the `EnvAudio` of the GIT is not read.
005ee860 applies them when the room under the party changes. Scales other than 1 are rare in K1 and common in K2.

`GIT SoundList` stores `TemplateResRef` plus position. The UTS template (type 2035) supplies the rest; the loader 005c9040
doesn't read `Elevation` or `Priority`. No shipped UTS has a `FixedVariance`, whose default is 1.0 (005c8f30), and that
switches `PitchVariation` off (section 10). K2 areas have up to 90 looping objects, K1 areas up to 19.

## 3. Voices, streams and priority groups

There are three kinds of sounds, each with its own places:

| | K1 (005da8a0) | K2 (00797c31, 007051c0) |
|---|---:|---:|
| short samples with a position | 16 | 64 |
| short samples without one | 12 | 32 |
| streams | 12 | 32 |

Both numbers come from the ini, "Number 2D Voices" being the last two rows together. K1 ships 24 and 16; K2 ships none and
takes 64 for both.

Every sound belongs to a row of `PriorityGroups.2da` (005d7bd0, K2 00709140, which reads the columns ending in `_PC`).
Empty cells keep: priority 0, volume 127, most 255, gives way, distances 10 and 20, variance 0. The distances count only when
both cells are filled. `MaxVolumeDist` is where a sound begins to get softer, `MinVolumeDist` is where it ends. `FadeTime` is
read and never used: nothing fades in.

A sample (005db4d0) is not played when it is further away than its far distance. A one-shot is lost then; one that repeats
waits and starts from its beginning when the listener comes near (005d9590, once per frame, the newest first). When its
group is full:

- without `Interrupt` the new sound has to do without; one that repeats waits;
- with `Interrupt` the newest sample of the group gives way (005d7fe0), but only if an object owns it. One-shots are owned by
  nobody and play on beside the new one, so for them the limit has no effect.

When no place of its kind is free, it takes the first one with the largest priority number, if that number is larger than its
own (005d8eb0, 005d8ff0). Here a one-shot is cut off, too. A one-shot whose listener walks away plays on silently and no
longer counts for its group.

Streams (005dca30, 005d8470, K2 0070c0c0) differ: with `Interrupt` the newest stream of the group gives way in any case, and
that before it is looked whether anybody is near enough to hear the new one. If nobody is, both wait, the new one as the
newer. Which ten looping objects of a large area are heard depends on this. Over the limit only a stream that repeats gives
way, and a new one that finds no place is lost even if it repeats. Only streams that repeat wait for the listener.

Samples with two channels and a position are never played (005db4d0).

Pitch (005db3d0, samples only): half of the time the rate goes up by a random part of `variance * rate`, otherwise down by a
random part of half of that. A fixed variance counts only from 0.5 to 2.0 and replaces the random one (005db980). Streams
always keep their speed: neither game imports a call of Miles that would change it.

Placed one-shots whose name begins with `C_`, `P_` or `N_` are streamed from `streamsounds`, one at a time (005d7680).

## 4. Levels

Groups 8, 9, 16, 17 and 26 follow the voice setting, 1 and 2 the music setting, all others the effects setting (005d6a90).

- Samples (005db800, K2 0070fdc0): `trunc(group * volume * scale / 127) / 127 * setting`.
- Streams (005dc930, K2 0070dfe0): `group / 127 * setting * trunc(volume * scale) / 127`.

`scale` is the `AmbientScale` of the room, only for group 4 and for group 21 without a position. It goes to a new value in one
second (005d9590).

"2D3D Bias" (005db800): below 1 it is a factor for samples with a position; above 1 those without one get `2 - bias`. K1
ships 1.50, so everything without a position is half as loud. In K2 it stays 1.0 unless the ini has it (00704d70).

K2 only: while a conversation exists, streams of the groups 1, 2, 4 and 5 have a fifth of their level (00704d30).

A fade takes away `trunc(volume * share)` of the volume and then ends the stream (005d9590). While it lasts, the room's
`scale` isn't used, so in a room with a scale below 1 the background gets louder for a moment when it begins to fade. The
Rust engine leaves that out. Samples can't fade. Turning the
sound off and on takes 500 ms (005d6a10, 005d6a50).

The script action 765 sets the music setting to a value and the volume of group 2 to 127 times that value (00547ef0), so for
later tracks it counts twice.

## 5. Placement

The listener (005f5370) stands three quarters of the way from the camera to the followed creature's head and looks like the
camera. Nothing ever sets a velocity, so there is no Doppler effect.

Streams, both games (005dc560, K2 0070e2e0). With `d` the distance and `dot` the direction to the sound times the direction
of view, using only x and y of the normalised vectors:

- `(far - d) / (far - near)` beyond near; times `1 + dot / 8` when it is behind; times `1 - obstruction`;
- pan is `1 - |dot| / 2` on the right and `|dot| / 2` on the left, from 0.05 to 0.95;
- the ears get `(1 - pan)^0.3` and `pan^0.3` of it (Mss32 2112a940). The game hands over the power of 0.6 and Miles takes it
  back with 5/3. In the middle each ear has 0.81.

A stream at exactly 0, 0, 0 counts as one without a position.

Samples in K1 go through "Miles Fast 2D Positional Audio" (msssoft 22401060), the one row of `soundprovider.2da` that needs no
hardware for 3D sound. Windows has offered none to programs since Vista:

- `near / d` beyond near, nothing beyond far; times 0.75 when it is behind;
- the left ear gets the angle to the right axis divided by pi, the right ear the rest. In the middle each ear has 0.5.

Samples in K2 (Mss32 10015ec0): the same falloff, but shared between two speakers 45 degrees left and right of the direction
of view, and an imaginary third one behind. Each speaker has the closeness `a = pi - angle`; it gets `sqrt(a^3 / sum of a)`;
a sixth of what the third one gets goes to each of the others; both are divided by `sqrt(3)` and end at 1. Finally each ear
has `0.5^0.3` of that. The power 3 is the default for two speakers (10058a50).

## 6. Echo

Only samples and streams with a position are heard in the echo, barks excepted, and only in rooms whose `EnvAudio` is 1 to 22.
Row 0, row 23 (`NOREVERB`) and all numbers from 24 on - K1 areas have 40, 60, 68, 72 and 88 - set room type 0, which has none
(005d66d0). The share is "Environment Effects Level", 0.6, of the voice's volume.

K1 hands the published EAX 3 values of the room (table 0074c610) to EAX providers. Without such a card everybody heard the
reverb of Miles itself (Mss32 2112ad70, 2112b080): a delay, a low-pass filter of the second order, four comb filters of 29.7,
37.1, 41.1 and 43.7 ms, and two all-pass filters of 5 and 1.7 ms. Its values per room are in `echo/plain.rs`.

K2 reads `EnvAudio` and never sets a room type, so nothing echoes there.

## 7. What walls keep away

K1 0050ccf0 and K2 00521110 walk from the sound to the listener with the line of sight of the area. Each hit of a wall or a
placeable adds 0.4, each closed door 0.55, and the walk goes on 0.1 m behind the hit without the object that was hit. More
than 1 is 1. One-shots are measured when they start, others again every 175 ms or half a metre (005d88f0, 005d6ef0). For
samples it takes away the direct sound and leaves the echo. The triangle test (004ab9d0) counts front faces only.

Checked against a stream dump of danm13 in the original at the listener 187.985 74.339 14.412: 0.4, 0.8 and 0.8.

## 8. Pauses

The sound has a stack of modes (005d8560, K2 0070a620):

| Mode | When | Goes on |
|---:|---|---|
| 1 | sound switched off | everything, at volume 0 |
| 2 | game paused, question whether to quit | groups 1, 2, 4, 11 |
| 3 | movies, saving, music of loading screens | nothing |
| 4 | screens, galaxy map, level-up, party, stores, workbench, pazaak, loading screens | groups 1, 2, 11 |
| 5, 6 | the window loses and gets back the focus | nothing |

Streams stand still and go on from the same place. Samples don't: 005d82c0 stops them and remembers where, but the next frame
finds them not playing and takes them for finished (005d9590 asks a function that always answers "not paused"). So after a
pause short sounds are gone, and what repeats is started anew by its owner. The stream `evil_ending` ignores all modes until
the credits run (005dc3c0).

## 9. Music and background of an area (CSWCAmbientSound, K1 0068e1f0 to 0068ef80, K2 008902f0 to 008914f0)

All of this runs in real time, also while the game is paused, but not in mode 3.

- Entering an area starts the track (or the battle track) and the background at once and at full level (0068d4a0). Leaving it
  lets music fade for 800 ms and the background for 6 s (0068e1b0); sound objects end at once (00609410).
- A track plays once. When it ends by itself, the next one comes after `MusicDelay` (at least 1 ms), battle music after 1 s.
- Battle begins: the track fades for 800 ms, then the battle track starts.
- Battle ends: the battle track fades for 800 ms and at the same moment one of its stingers starts (0068db30 counts them up to
  the first empty cell and draws one). The area's music returns after `MusicDelay`, even if it was switched off before.
- Day and night: the old track fades, the other one follows after `MusicDelay`; the background fades for 6 s and then the
  other one starts at full level (0068d690). Only one of the two is ever heard, there is no crossfade.
- Changing the track that plays: it fades and the new one starts as soon as it is silent. Changing another one switches the
  music on.
- A track that can't be played is tried again after 10 s, a background isn't.

Menu music repeats and fades for 500 ms, music of loading screens repeats and ends at once, the `AmbientTrack` of a
conversation belongs to group 4, plays once and fades for 500 ms at its end (0062fb90).

## 10. Sound objects (CSWCSoundObject, K1 0066bbd0, K2 00801090)

They follow the clock of the game, which stands still during a pause.

- `Looping`: a stream of group 5 with and 4 without a position. It is started once and then belongs to the rules of section 3.
- Otherwise a list of samples of group 22 or 21, one after the other: first a pause, then a sound, its length, a pause, the
  next one. The clock runs whether anybody hears them or not. After the last one a `Continuous` list starts over, shuffled
  if it is `Random`; others are finished. A pause is `Interval`, more or less up to `IntervalVrtn`; the volume varies the same
  way by `VolumeVrtn`.
- One `Continuous` sound without a pause and without `RandomPosition` repeats without a seam. `RandomPosition` has no other
  effect.
- A file that doesn't exist is taken out of the list; the last one ends the object.
- `PitchVariation` never has an effect, because the fixed variance of 1.0 is applied after it (005db980).
- `SoundObjectFadeAndStop` ends the sound without a fade: it begins one and switches the object off, and the next frame ends
  the sound of every object that is off.

## 11. Sound sets, footsteps and fights

`soundset.2da` maps row id -> label/resref. Creature UTC `SoundSetFile` is that
row id (`65535` = none). The resref names an **SSF V1.1** resource (type 2060):

```text
0x00 char[8] "SSF V1.1"
0x08 u32     lead = 12
0x0C u32[]   StrRefs to EOF (0xFFFFFFFF = empty)
```

Shipped files are 172 bytes = 40 slots. A slot StrRef indexes `dialog.tlk`; the
TLK 40-byte entry carries a 16-byte sound resref at +4 (e.g.
`n_sithsoldr_atk1`). Slot ids: battle cries 0-5, select 6-8, attack grunts
9-11, pain 12-13, low health 14, dead 15, critical 16, target immune 17,
mines 18-19, stealth/search/unlock 20-24, party 25-26, poisoned 27.

The recordings are in `streamsounds`. The tables of K1 name 70 sounds that were never shipped, most of them voices of two
player characters, those of K2 nine.

Visual effect cessation sound: retail asks the row for "SoundCessation" (006a6590, 00690510); the shipped column is
"soundcessastion", so a cessation plays nothing.

Footsteps (CSWCCreature::PlayFootstep 0061a2d0, from the snd_Footstep clip event): the row is the appearance
`footsteptype` as is (blank is silent, rows 5..10 are real rows; stealth forces row 0). A filled `Rolling` cell (rows 8, 9)
means no step sound; a looped rolling sound plays instead (006105b0). The column is surfacemat.2da `Name` plus rand() % 3
(blank Name, as Swamp, is silent; NotDefined is dirt; Mud is puddles). PitchOffset replaces the group's variance, and one
below 0 means none (005dba40). Group: controlled creature 19, SizeCategory 1..3 group 20, else 18.

Creature voices (PlaySoundSetSound 00611470): enum = slot + 1; a dead creature only plays slot 15; the
controlled creature speaks in group 8, others 17 (SizeCategory < 4) or 16; one voice per creature.
Server rules: BroadcastVoiceChat (004f2520) reaches creatures within 30 m of the player's creature;
battle cry on entering combat 30 percent, slot rand % 5 (004f2610, 004ec8e0); attack grunt slots 9..11
(AddFireForgetAnimation 006183d0) and pain slots 12, 13 (HitEvent 00617eb0) always for the controlled
creature and one time in five for the others; death 15 (004e0ac0), critical hit 16 (005bb440),
poison 27 (004db320).

Rolling and floating droids (footstepsounds rows 8, 9): CSWCCreature 006105b0 starts the `Rolling` cell as a
looped sample in the footstep group, 00610840 follows the animation id (0x2712 + animations.2da row):
walk ids 0x2712, 0x2713, 0x276d, 0x2795 play at rate 1.0, run ids 0x2714, 0x276e at PitchOffset + 1.0, every
other animation stops it. There is no footstep timer for the player: steps come only from snd_Footstep.

Player sound set: SetSoundSet (0060b7c0) is called from the chargen class-select creatures (006dc9cf) with
the byte of the table at 007a2684 (soundset.2da row 85 for a male, 83 for a female) and from the creature
update message (00656217); stats +0x9d8 is otherwise only read from a GFF, so the player keeps that one.

Battle music (SetExcitedState 004f3580, UpdateExcitedStateTimer 004ed110, ExcitedDuration.2da rows 1 Damage
and 2 SpellCast, 10000 ms): a creature that enters combat gets the timer; if it is longer than the time left
and an enemy is within 30 m the area plays its battle track, and when the timer runs out the track stops.

Hit material (HitEvent 00617470): the appearancesndset armortype cell, else the armortype of the base item
worn in the body slot, else "leather". Critical hit: ResolveDamage 005bb440 sends enum 0x11 from the attacker
when the attack result is 2. Poison 0x1c (004db625), stealth 0x15 (00613930).

Not done: the SpellCast excited row (2), the exact re-arm events of the excited timer (the combat-state refresh
stands in), the dialogue-camera listener branch (0x1070 adds the creature's height).

## 12. Where the C++ engine differs

Found while comparing it with the executables for the Rust engine:

- the stinger starts with the battle instead of at its end, the battle track comes back after `MusicDelay` instead of 1 s,
  switches fade for 1 s instead of 0.8 s, and day and night are crossfaded;
- a full group cuts off its oldest one-shot, where the original lets all of them play;
- no "2D3D Bias": sounds without a position are twice as loud as in K1;
- samples with a position fall off with the square and get 0.85 in the middle, instead of near / distance and 0.5;
- the pan of streams leaves out the height of the sound;
- the room's scale changes by 1.0 a second instead of within a second;
- sound objects vary their pitch;
- short sounds go on after a pause;
- the `AmbientTrack` of a conversation repeats.

Its decoders and its reverb for EAX values give the same samples as the Rust engine: PCM and ADPCM bit for bit, MP3 and the
22 rooms with differences more than 128 dB below the sound. But it lets dr_mp3 leave out the header frame and the encoder's
delay, so its lines start about 70 ms before those of the original.
