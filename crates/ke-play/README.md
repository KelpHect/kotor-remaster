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
| `troubles.rs` | what went wrong in scripts and files, each kind once |

## Play a route

```bat
cargo build -p ke-engine -p ke-tools
target\debug\ke --time-limit 600 play engine/tests/walk/opening.walk folder=C:\Games\swkotor
```

`engine/tests/walk/STEPS.md` describes the lines of a route. The answer tells the line that failed and why, what went
wrong in scripts, and which lines used a command of the developer's console. A quest that was finished with such help
proves less than one without.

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

## Teach the player something new

A new line gets a variant of `route::Step`, its words in `route::step`, and an arm in `Player::work`. The player only looks at
the world and gives commands that a screen gives, too. A command of the developer's console goes through `Player::help`, which
notes it.
