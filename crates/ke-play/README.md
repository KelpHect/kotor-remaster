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
| `original.rs` | recordings of the original: does each script call the same actions? |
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

## Record and repeat

An engine that stays open keeps the game between calls:

```bat
start /b target\debug\ke-engine --serve --tools
target\debug\ke --running play engine/tests/walk/opening.walk folder=C:\Games\swkotor
target\debug\ke --running record opening.rec
target\debug\ke --running replay opening.rec
target\debug\ke --running replay opening.rec reload_every=600
```

`record` writes everything since the game was opened. `replay` plays it again and compares after every step. When the world
is another one, it names the first such step, and the parts that are different at the next step of which the recording has
the whole world (every 30 seconds of the game, and at the end). With `reload_every` the game is saved and loaded on the way,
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
target\release\ke compare_original C:\Games\swkotor engine/tests/fixtures/retail_traces/live-modules/danm13-semantic.jsonl
```

The answer lists the scripts that go another way than in the recording, with the last actions that are the same and the
next one on both sides. What the action before the difference has answered is the first thing to look at. The recordings
don't tell the state of the game that they began with, such as companions in the party, so not every difference is a fault:
the executable decides. `check` does the same with all recordings.

## Teach the player something new

A new line gets a variant of `route::Step`, its words in `route/words.rs`, and an arm in `Player::work`. The player only looks at
the world and gives commands that a screen gives, too. A command of the developer's console goes through `Hands::help`, which
notes it. What a person does whatever he is about, such as ending a movie, belongs into `player/habits.rs`.
