# The games without hands

This crate plays the games the way a person does, only without hands and eyes: it gives inputs and commands to
`ke_game::step` and looks at the world. Everything in it can be reached with `ke`, the program for tools.

| File | What is there |
|---|---|
| `files.rs` | the files of an install, module by module; a step that leads into the next module |
| `session.rs` | the commands of an open game: `open`, `advance`, `play`, `record`, `replay` |
| `recording.rs` | what came from outside, and a number for the world after every step |
| `route/` | route files, read and checked as a whole |
| `player/` | the player who follows a route |
| `start.rs`, `routes.json` | where each route of the repository begins |
| `visit.rs` | a visit of every module: what goes wrong there, how long steps take, whether memory grows |
| `original/` | recordings of the original: does each script call the same actions? |
| `results.rs` | the page that says how far the games can be played |
| `troubles.rs` | what went wrong in scripts and files, each kind once |

## Play a route

```bat
cargo build -p ke-engine -p ke-tools
target\debug\ke --time-limit 600 play engine/tests/walk/opening.walk folder=C:\Games\swkotor
```

`engine/tests/walk/STEPS.md` describes the lines of a route. The answer tells the line that failed and why, what went
wrong in scripts, and which lines used a command of the developer's console. A quest that was finished with such help
proves less than one without.

`routes.json` says where a route begins: in the first module of a new game, or in a save. The saves were made with the
original and belong to whoever made them, so they aren't in the repository: `saves=` names their folder. `from=` lets a route
begin somewhere else, in the module or the folder of the save that it names.

A route can also begin where another one ended (`"After"`). There are no saves of the second game, so its story is told that
way from the first module on. A route that passes leaves its game in the folder that `ends=` names, as `<route>.world`, and
the next one goes on from there:

```bat
target\debug\ke --time-limit 600 play first.walk folder=C:\Games\swkotor2 from=001ebo ends=C:\Temp\ends
target\debug\ke --time-limit 600 play second.walk folder=C:\Games\swkotor2 from=first ends=C:\Temp\ends
```

A later part of the story doesn't have to wait until all parts before it can be played. A route can begin in the middle
(`"Midway"`), with a file in `midway/` that says what those parts have left behind: levels, companions, items, quests, global
variables, and for each of them the script that it was read from. Once the parts before it can be played, only its beginning in
`routes.json` changes. `from=` takes the name of such a file, too.

`check` needs `ends=` for such routes, too, and plays them in the order of the list. The files belong to the program that wrote
them: when the world has got another shape since, the first route has to be played again. They hold texts of the game, so they
don't belong into the repository.

A `goto` goes back for a companion who stays behind and can't get past somebody. The report says so (`fetched mission`),
because it is worth a look whether the original leaves the companion there, too. The dice of a route come from the save it
begins with. Play it with `seed=2`, `seed=3` and so on, which gives it others, before you trust it: a line that only holds with
one of them is too narrow.

## Record and repeat

An engine that stays open keeps the game between calls:

```bat
start /b target\debug\ke-engine --serve --tools
target\debug\ke --running play engine/tests/walk/opening.walk folder=C:\Games\swkotor
target\debug\ke --running record opening.rec
target\debug\ke --running replay opening.rec
target\debug\ke --running replay opening.rec reload_every=600
```

`record` writes everything since the game was opened. `replay` plays it again and compares once in every second of the game.
When the world is another one, it names the first such step, the last one before it that was the same, and the parts that are
different at the next step of which the recording has the whole world (every 30 seconds of the game, and at the end). With
`check_every=1` for `open` or `play` it finds the very step, but playing takes some ten times as long. A game that somebody
plays in the window is only compared at its end. With `reload_every` the game is saved and loaded on the way,
which must change nothing. A recording belongs to the files of the game and to the program: it holds names and texts of the
game, so it doesn't belong into the repository.

## See how far the games can be played

```bat
cargo build --release -p ke-engine -p ke-tools
target\release\ke --time-limit 3600 check page=results.md k1=C:\Games\swkotor k2=C:\Games\swkotor2 saves=saves
```

`check` plays all routes of `routes.json`, visits every module of both games, and writes a page with the routes that reach
their end, the first line that fails in the others, the modules, and everything that went wrong, with what is in most places
first. `visit` looks at single modules and answers in JSON.

In a visit the player arrives and walks to every point of the area's paths, always to the nearest one that is left. On the way
it opens doors, and gives the first reply that is new in every conversation. A module
is visited three times with the same inputs, the last time with saving and loading on the way. That has to lead to the same world each
time. The shortest time of each step is the one that counts, because other programs disturb every visit at another moment. "The first time" is the longest step of the first
visit, which also decodes files that nothing needed before. Times only mean something in a release build.

## Compare with the original

```bat
target\release\ke compare_original C:\Games\swkotor engine/tests/fixtures/retail_traces/live-modules/danm13-semantic.jsonl saves=saves
```

The recordings hold every run of a script that a program saw in the original: which actions it called, in which places of
its code, with which arguments, and what they answered. Ours begins with the same save, goes through the same modules for as
long, and a recorded run counts as the same when one of ours has called the same actions. The answer lists the ways that the
others went, with the last calls before on both sides: look for the first one with another argument or answer. A run that got
another random number before counts apart. For everything else the executable decides.

The saves (`hideout`, `lower_city`, `temple_beach`) were made with the original and aren't in the repository. Without one, ours
begins a new campaign, the answer says so, and more runs differ. The environment can name their folder, too: `KOTOR_SAVES`. The save of `live-endar_spire` is lost for good.

`check` does the same with all recordings. A test counts the runs that are open, and fails when there are more than before:

```bat
set KOTOR_SAVES=C:\saves
cargo gc nextest run -p ke-play --run-ignored all no_more_scripts
```

## Teach the player something new

A new line gets a variant of `route::Step`, its words in `route/words.rs`, and an arm in `Player::work`. The player only looks at
the world and gives commands that a screen gives, too. A command of the developer's console goes through `Hands::help`, which
notes it. What a person does whatever he is about, such as ending a movie, belongs into `player/habits.rs`.
