# The simulation

One call of `step` brings a `World` forward by 1/60 s. [ADR 0005](../../docs/adr/0005-game-architecture.md) has the
reasons for its shape. The order of everything within a step is the original's server loop (K1 `0x004babb0`,
`0x004b0b70`); `turn.rs` and `event.rs` hold it.

| Word | Means |
|---|---|
| action | a function that scripts call, such as `GetDistanceBetween`. `ke_script::Action` lists them |
| handler | the Rust function that does what an action asks for |
| task | an entry of an object's queue. Scripts call it an action too: `ActionWait` adds one |
| event | something that happens to an object at a set time: a delayed piece of a script, a signal, its end |
| signal | an event that an object hears of and answers with its own script |
| hook | an occasion for such a script, such as the heartbeat |
| turn | what an object does on its own in a step |

## Parts

`World` is the whole state. It only lists its parts; each is plain data in the module of its family. A function takes the
parts it needs, such as `&mut Objects` and `&Party`. Only code that runs scripts takes all of it, as `Ctx`. `Content` is
what the files of the game say: in memory before a step needs it, and never changed by one. `Output` is what a step tells
the rest of the program. `snapshot` and `view` copy out what the renderer and the screens need.

| Family | Files | What is there |
|---|---|---|
| order of a step | `step.rs`, `turn.rs`, `event.rs`, `task.rs`, `clock.rs` | all of it; new tasks and signals come with their families |
| scripts | `script/` | the host and the table of handlers |
| objects and world state | `object/`, `door.rs`, `placeable.rs`, `globals.rs`, `faction.rs`, `messages.rs`, `target.rs` | objects and their lists, variables, how doors and boxes stand, lock, block the way and are used, how objects go and what stays of them, sides and who belongs to them, what the player is told, what the leader can turn to and what the player can do with it |
| areas and modules | `area.rs`, `module.rs`, `trigger.rs`, `trap/`, `encounter.rs`, `ambience/`, `map.rs` | going from module to module, what is left behind there, who hears of whom, mines, creatures that come when the party does, music, sounds, time of day, fog and weather, the map and the notes on it |
| encounters and AI | `ai/` | heartbeats, who notices whom |
| party, companions, journal | `party/`, `journal.rs` | who can come along, who does, who leads or hides, what is kept of companions who are away, playing another character; alignment and the influence of K2; the galaxy map; the quests; the summary of gains and losses |
| movement, pathfinding | `movement/` | walls, floors and the view through them, path finding, walks, ways around others, the player's steering, jumps, getting away, strolling, companions on the leader's trail; clicks on the ground and the moves of cutscenes come next |
| items, inventory, stores | `item/` | who has which items, stacks, money, what is worn and what it does, containers and bags, shops, the choice of the best weapon, the workbench and the lab, using items, laying mines |
| what flies | `flight.rs` | bolts, grenades and lightsabers in the air, for the eye and the ear |
| combat | `combat/` | rounds and who takes turns with whom, attacks and their blows, calls for help and giving up, damage, healing, death and getting up again, the combat log; in K2 also the strikes of droids, Echani and assassins, pretended fights and what duels forbid; the Force jump of an attack |
| effects, Force powers | `effect/`, `power/` | how effects come, last and end; states such as sleep; poison, shields, what the renderer shows; casting a power: range, cost, time, what the target hears of it; what creatures choose by themselves; what comes back by itself, what the lightest and the darkest gain; the player's choice of powers on the display; leaps and thrown lightsabers. Not yet: areas of effect, dispelling |
| dialogue | `dialogue/`, `cinema.rs`, `lengths.rs` | who walks up to whom and calls him (`call.rs`), the lines and replies (`talk.rs`, `line.rs`), tokens in texts (`words.rs`), bubbles and listening (`speech.rs`), gestures and looks (`stage.rs`), the picture (`camera.rs`); fades, video effects, movies, credits and the end of the game (`cinema.rs`) |
| a campaign that begins in the middle of its story | `midway.rs` | what the parts before have left behind |
| saves | `save/`, `campaign.rs` | the folder with our saves and its list, reading and writing saves of the original, when the game saves itself |
| minigames | `minigame/` | Pazaak (`pazaak/`), swoop races and turrets (`ride/`): models on tracks, steering, guns, hits, and what the scripts of the areas make of it |
| experience, levels | `growth.rs` | who gets how much experience, what follows a level, levels that companions take by themselves |
| character creation, level-up by the player | `creation/`, `portrait.rs` | the choices for a new character and for a new level, as the pages for them show them |
| bodies | `animation/`, `appearance.rs` | which clips play on creatures, doors and placeables, one after the other; bodies by clothes, faces, masks, weapons and lit blades; feet that keep up with the ground, and turning |
| what others see | `output.rs`, `frame.rs`, `trace.rs` | models with their places and clips, party, first sounds, the record of a run |

## How to

**Change two objects.** Look at both, decide, then write. `object/mod.rs` has an example that compiles.

**Put an effect on something.** `effect::make` makes one from its kind and its numbers, `lasting` and `for_seconds` say how
long it lasts. `effect::apply` puts it on an object at once, `apply_later` after some milliseconds, and `remove` ends it by
its name. What a kind does when it comes and when it goes is a line in `begin` and `end` of `effect/mod.rs`; `numbers.rs`
says in which place each kind keeps which number. Whatever changes the abilities of a creature otherwise, such as an item,
does it inside `effect::moving_points`, so that its hit points move along.

**Let a power work.** `power::order` lets a creature cast one in its turn. `power::release` lets one go that costs nothing,
as items do; `power::approach` first brings the user near enough. The script of the power makes the effects.

**Ask the rules about a creature.** `object::by_rules(world, content, id, |creature| creature.skill(…))`. What it is by itself
is its `sheet`; the effects on it and what it wears join in that one function.

**Add a handler.** Write an ordinary function and register it in the same file. The parameters are the action's:

```rust
table.add(Action::GetDistanceBetween, get_distance_between);

fn get_distance_between(ctx: &mut Ctx<'_>, a: ObjectId, b: ObjectId) -> f32 { … }
```

A test compares every handler with the declaration of its action in both games. `table.k1` and `table.k2` take handlers
that differ. A parameter that only K2 has is an `Option`. A result of `Option` or `Result<_, Fault>` works too: `None` is
the original's empty answer, a fault ends the script. An object that is gone is no fault; the original gives a default.
Actions that only calculate are in `ke_script::calculate`.

**Add a field.** Put it into the struct of its family. It is saved, compared and shown by tools without further work. One
that can be computed from others is `#[reflect(rebuilt)]`, and `World::restore` computes it. An object's tag, type and
position can only be changed through `Objects`, because its lists depend on them.

**Add a family.** A module with its state, its rules and a `register` for its handlers; one line in `World` and one in
`register` of `lib.rs`.

**Add a task or a signal.** `Task` and `Signal` belong to everybody, so a family adds one variant to each and keeps its own
list inside: `Task::Combat(combat::Order)`, with one arm in `task::work` that calls `combat::work`. What only creatures of
a family need is one field of `Creature` in the same way: `combat: combat::State`. A rule with a place in a creature's turn
gets one line in `ai::take_turn`, which lists the order of the original.

**Move a creature.** `trigger::walk` ends a step that a creature walked, `trigger::jump` puts it somewhere else. Both tell the
triggers, encounters, doors and effects whose ground it left or came to. `Objects::set_position` tells nobody.
`area::enter` brings an object into the area; the area runs its script for `Arrival::New` only, which is not for creatures
that a script or the party brings in. Who walks up to a door or a trigger to go through, or clicks it, sends it
`Signal::Click`. An object on whose ground something happens has a `Region` in `Area::regions`.

**Let a body do something.** `animation::set` says what an object does from now on, or once: `Animation::WALK`,
`Animation::DODGE`. The number means the same for all bodies; the clip follows from the model, the weapon and the wounds.
`set_ready` is for whoever draws its weapons, `set_ambient` for who lies, sleeps or sways instead of standing about.
`millis` tells how long the clip takes, and `millis_to` when something happens in it. What plays between two loops, and how
one blends into the other, needs no help.

**Move items.** `item::hand_over` gives an item to a creature or into a container, wherever it is, and tells the module and the
containers of it as the original does; nothing else writes `Item::holder`. An item can join a stack and be gone afterwards,
so go on with what the function gives back. `item::find`, `item::belongings` and `item::purse` look at what somebody has:
members of the party have one inventory and one purse. Whoever makes an object from a template calls `Furnish::furnish` on
the template between `World::add` and `area::enter`. What somebody wears works through `by_rules`. `item::order_use` lets
somebody use an item in one of his next rounds.

**Let a creature walk.** `Task::Walk(Walk::to(place))` is the task; `at`, `within`, `toward` and others of `Walk` say how. A task
for which its creature has to be somewhere puts itself back with `Tasks::push_front`, then `Task::FaceObject` if it needs that,
then the walk in front of both, and gives back `Progress::Over`. `movement::way` tells the way without going it, or what
stands in it. `movement::safe_place` finds room for a body near a point. `Task::Move` holds what takes several walks or none:
going to an object until it is near, jumping, fleeing, strolling, following somebody.

**Keep the party together.** Companions with the task `Order::FollowLeader` walk along `World::trail`, which the leader leaves
behind him, and beside it where there is room. Their scripts give them the task. `movement::arrive` puts them around the
leader in a new area, `movement::put` puts somebody to a place where a body has room. Whoever moves a companion in another
way calls `movement::begin_anew`, so that it doesn't slide back.

**Let somebody fight.** `combat::order_attack` puts an attack into the list of a creature, which takes one entry in each
round of three seconds; `combat::enlist` does the same with any other task. Whoever casts a power or uses an item calls
`combat::begin_deed` when that begins: it takes the turn in the round and lets the other one wait. After something hostile
that is no attack, `combat::announce` lets everybody near take sides. All damage goes through `combat::damage`, all death
through `combat::kill`. `combat::stand_down` ends a fight for one creature.

**Let something fly.** `flight::launch` shows a model on its way from a body to another or to a place, in one part or more, and
plays a sound at its end. It changes nothing in the game: whoever launches it posts what it does for the same moment.

**Let a creature do something with a door or a box.** `object::handling::order(ctx, id, Deed::Open, thing)` adds the task; the
creature walks there by itself. `object::reach` says from where an object is used and whether somebody is there.
`door::open` and `door::close` move a door at once, for whoever has no hands. While it moves it is in the way as before:
`Door::leaf` is what blocks and what scripts hear, `Door::goal` what one sees in the end.

**Let somebody join, go or grow.** Companions are known by their numbers, the rows of `npc.2da`. `party.companions` says who can
come along; its `object` is another one in every module, and `stored` is what the companion is while it is away. Scripts and
the player's choice go through `party/roster.rs` and `party/choice.rs`, which also keep K2's puppets and influence right.
`growth::distribute` gives the party experience, `growth::take_level` gives a creature a finished sheet, and
`journal::advance` brings a quest on. `party::summary::note` lets the player hear of a gain or a loss once he is free.

**Offer the player something to do.** `target.rs` finds what the leader can turn to and keeps its target. `Near::actions` fills the
three slots for the target and `Near::usual` says what a click does; each asks the family that knows. The action itself is a
`PlayerAction` and its line in `act` of `step.rs`.

**Let an object go.** `area::destroy_later` lets an object disappear that is dead or broken. `object/remains.rs` knows who
stays all the same, what is left of it, and how long it is still to be seen in `World::ghosts`.

**Tell the player something.** `messages::tell` adds a line to the list in the menu, by the number of its text, if the
creature it concerns is the one that the player controls. `messages::remark` puts words in the place of an object's name for
five seconds. `messages::tell_test` does both for the test of a skill.

**Cause something.** Where the original posts an event without delay, use `Events::signal` or `Events::post`: it happens in
the same step, before the next object has its turn, and ends the round of the level. Where it runs a script directly, use
`Ctx::run_hook`. Scripts can tell the difference.

**Change what a place sounds like.** Its music and background are in `Area`, its sounds are objects. Whoever changes them
also tells the audio, as the functions in `ambience/sound.rs` do; `ambience::fight` is for the music of a fight. What isn't
a part of the place, such as a hit or a voice, only goes to `Output::sounds`. Whoever goes on with a world from the middle, as
after loading, sends `ambience::heard` first.

**Stop the time.** `Clock::set_paused` is what the player's pause, a screen and a script use. Objects have their turns all the
same, but nothing that takes time goes on.

**Add a command.** A variant of `ke_frame::Command` and its line in `step.rs`.

**Add a type of content.** Implement `Resource` for it and add its files to `Content::KINDS`. A view of a GFF file only needs
its name in the list `views!`. `Content::source` gives the template that something in an area names, or what stands there
itself.

**Write a test.** `tests/common` builds worlds and scripts in code: place objects, give them hooks, make steps, compare which
scripts ran and what they printed. `tests/places/travel.rs` makes a whole module. A test with the files of a game is marked
`#[ignore = "needs KOTOR_INSTALL"]`. Two of these print the actions without a handler, those that most scripts call first.

**Compare with the original.** `cargo run -p ke-game --example trace -- <install> <module> <steps> <file>` writes every
script, action and change of an object. `engine/scripts/compare_traces.py` compares two such files, and
`engine/tests/fixtures/retail_traces` has recordings of the original.

## Rules

- No clock, no threads, no `HashMap`, no order that depends on an address. Random numbers come from the stream of the
  family, sines and logarithms from `ke_math::real`.
- A rule from the original names the address where it was read. Without one it is an assumption, and the comment says so.
- State is plain data: no references, no closures, no shared cells.

## Known gaps

- The sound and the choice of visible rooms follow the leader, also in a conversation, where the original takes the place of
  the camera (K1 `0x005ee860`).

## Tests

The tests are seven programs by subject: `people`, `fights`, `places`, `talks`, `goods`, `saves`, and `games` for those that need
the player's files. A new test goes into a module of one of them, not into a file of its own in `tests/`: that would be one more
program that loads and links this whole crate after every change. One module runs with
`cargo test -p ke-game --test people party::`.
