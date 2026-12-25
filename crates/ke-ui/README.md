# ke-ui

The screens of both games: layout, focus, scaling. A screen gets a view of the values it shows and returns commands, sounds
and a drawing list. The crate knows neither the game nor the graphics card nor the disk.

- `Interface` holds the open screens and runs them once a frame, also while the game is paused.
- `Screen` is what one screen has to say for itself. It works with a `Ui`.
- `Source` is where layouts, fonts, pictures, tables and texts come from. The program answers from the asset system.
- `front` has the screens outside of a running game. They are examples for everything below.
- `play` has what is there while the player walks around, fights and talks. `Playing` is the one screen that the program
  opens for a running game. It opens everything else: boxes, conversations, the end, and also the menu and the places.
- `menu` has the pages behind the row of buttons at the top of a running game. `bar` lights the button of a page, opens the
  others and answers the keys for them; `people` knows whose page it is.
- `places` has what the player visits while the world stands still: containers, shops, the workbench, the galaxy map and the
  table where Pazaak is played. `places::follow` opens the screen for the place that the view names. These screens never close
  by themselves: they ask the game with a command, and are gone as soon as the view says so.
- `creation` has the pages on which a new character is made and somebody gets a new level. The program opens
  `ClassSelection` for a new game; `follow_levels` opens the main page for a level. The game holds what the player has chosen
  (`ke_game::creation`): the pages show it, ask for every change, and close when the game is at another step.
- `item` and `figure` say what things and characters look like, for every screen that shows some.

Controls look and behave as in the original, whose rules are in the code with their addresses. At the original's sizes the
picture is the original's; for all others `Placement` and the scale in `fit.rs` decide, once for all screens. Letters are
sharp at every size, and a translation that is too long for its box gets smaller letters.

## Add a screen

Write what is different from the layout, and nothing else. Before every run all controls are as the layout has them, so
there is nothing to undo.

```rust
impl Screen for Movies {
    fn look(&self) -> Look {
        Look {
            layout: "titlemovie",
            first: "LB_MOVIES",
            fleeting: &["BTN_BACK"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let movies = movies(ui);
        let rows: Vec<Row> = movies.iter().map(|movie| Row::new(&*movie.title)).collect();
        if let Some(row) = ui.list("LB_MOVIES", &rows) {
            ui.send(ProgramCommand::PlayMovie { name: movies[row].name.clone() });
        }
        if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}
```

That is `front/movies.rs`, but for its first row and the look of the rows.

1. Read the constructor of the panel in the executable (`re_lookup.py find CSWGui`). It names the controls the program
   touches. What it doesn't touch comes from the layout and needs no code.
2. Fill in `Look`. `first` is the control that is lit at the start. Buttons whose flag 4 the constructor clears go into
   `fleeting`: they are lit only while the pointer is over them. Controls it hides or never binds go into `unused`. A page
   that covers everything has `backdrop: Some("back")`; without one the screens below stay in sight.
3. In `update`, put values in and take presses out. `ui.program` and `ui.game` are the views; add what is missing there to
   `ke-frame`, as plain values in the game's own terms. `ui.command` goes to the game, `ui.send` to the program.
4. The state of the screen itself, such as which tab is open, belongs in its struct. Nothing the game knows does.
5. Changes that the original makes to its layout once go into `adjust`.

| To | use |
|---|---|
| show something else | `text`, `color`, `picture`, `frame`, `alpha`, `place`, `hide`, `disable`, `progress`, `background` |
| draw the eye to a control | `light`, `pulse` |
| show a 3D picture | `stage` in the place of a label |
| know what was pressed | `pressed`, `goes_back`, `toggle`, `check`, `choice`, `slider`, `edit`, `list`, `key`, `pad_pressed` |
| know more of the mouse | `pressed_twice`, `right_pressed`, `is_held`, `is_right_held`, `turned` for the wheel over a control that isn't a list; `dropped` for buttons that `Adjust::loosen` lets the player drag |
| change where the arrow keys lead | `Adjust::connect`, or `connect_all` for the nearest neighbours; `beyond` says that a key leads nowhere |
| work with a list | `list` fills it and says which row was pressed; `chosen`, `choose`, `scroll_to`, `Adjust::choose_by_click`, `uneven`, `stay`; `hovered_row` for a `tooltip` about a single row |
| show things, skills or abilities in it | `RowLook::Item`, `Skill`, `Chain`; `column` says which ability of a row is chosen |
| know what was just lit | `entered`, for explanations that follow the pointer and the keys |
| use texts and tables | `string`, `phrase` (with values in the places `<CUSTOM0>` and so on), `table` |
| name a key | `with_key` behind the name of a button; `with_keys` for texts that have `<Pause>` in them |
| ask or tell the player | `ask` and later `answer`, `tell`; `ask_meanwhile` and `tell_meanwhile` when the game has to wait |
| explain something once | `teach` with its row in `tutorial.2da` |
| go to other screens | `open`, `close`, `close_with`; `open_once` when the game says again and again that something is open |
| lay a bar or a part over the page | `Look::parts`: `parts: &["top"]` joins `top.gui`; all tags work as if they were in one layout |
| cover the display | `Placement::Spread` for layouts that exist per size (`layout: "mipc2"`) |
| show without taking the input | `Look::is_passive`, for what somebody calls out, and `put` to move the whole panel |
| leave the player with the screen below | `Look::is_beside` and `open_beside`, for a box with a button in the corner |
| give the keys a meaning of their own | `Look::takes_keys`, `action` (by its row in `keymap.2da`), `repeats`, `holds` |
| let the game wait | `Look::stops_game`; `is_paused` is only true when the player paused it |
| draw what has no control | `draw`, `write` and `fill` with a `Spot`; `raise` lays a control on top of them |
| lay something over the world | `sight` says where things are, `see` where that is on the display; `snap` and `shift` keep pictures and controls on whole pixels there |
| hear what happened | `notices`: each comes once |

Don't write numbers of pixels: the layout has them. Don't write texts: the table of all texts has them, in every language.
A control without a text needs `ui.name`, so that players who can't see it know what it is; sliders and choices have theirs
already.

## Say what differs in K2

Most screens are the same in both games. They are written for K1, and say in one place what K2 has instead:

| Different is | write |
|---|---|
| the number of a text | `Both(48219, 31387)`, K1's first, wherever a text is asked for. A plain number holds for both games, as most below 42600 do |
| a color | one of `color`, which are pairs, or a `Both` of your own |
| any other value | `ui.of_game(Both(a, b))` |
| a control | nothing in `Look::unused`, which may name those of one game only; otherwise ask `ui.has` |
| the whole screen | `in_k2` returns the other one. Whoever opens the screen doesn't notice |

`Source::game` says which game it is. Layouts have K1's names in both; the library knows those of K2.

K1 puts its pages into the middle of the display and draws art around them. K2 stretches them until they cover it: the places
of the controls, not letters and frames. On displays that are wider than its own, pictures keep their shape: small controls do
so by themselves, for others there is `keep_shape`.

## Add a control

A control is a `Kind` in `control.rs`: its state, where it is drawn, what the pointer hits. Then

- `layout.rs` reads it,
- `panel.rs` gives it the pointer and the keys, and an `Event` when something happened to it,
- `describe.rs` says what it is for screen readers,
- `screen.rs` gives screens one method for it that shows a value and returns what the player did.

Usually none of it is needed. Rows of a list that look different are a `RowLook`, and a label that shows something else is
filled by its screen.

## Add a test

| Where | for | needs a game |
|---|---|---|
| `tests/ui/controls.rs`, `mouse.rs`, `lists.rs`, `rows.rs`, `texts.rs`, `placement.rs`, `tooltips.rs`, `games.rs` | the core, on layouts made in code | no |
| `tests/ui/front.rs`, `menu.rs` with the made-up party of `party.rs`, `places.rs`, `pazaak.rs` | what the player does in a screen and what comes of it | yes |
| `tests/ui/pictures.rs` | pictures for a person to look at | yes |

`Player` in `player.rs` sees screens and uses their controls by name:

```rust
let mut player = Player::k1(MainMenu::default(), [1024, 768]);
player.press("BTN_OPTIONS");
assert_eq!(player.screen(), "optionsmain");
```

Add every new screen to a list such as `every_screen` in `front.rs` or `every_page` in `menu.rs`. Three checks of `Player`
go through them: all controls and pictures exist, everything that can be used has a name, and everything lies on the
display at every size.

```sh
KOTOR_INSTALL=... KOTOR2_INSTALL=... cargo nextest run -p ke-ui --run-ignored all
KE_UI_PICTURES=<folder outside of the repository> KOTOR_INSTALL=... cargo nextest run -p ke-ui --run-ignored all pictures
```

`painter.rs` paints a drawing list as the graphics card would, but for 3D pictures, which are a plain area. Look at every
picture you change.

## What the program does

- It implements `Source`. `Font::new` gets the picture and the metrics of a font (`Txi::font`); `Image::filter` and `blend`
  come from the settings of the texture.
- It hands over what the player did as `Input`. Keys are DirectInput scan codes, as in `ke-platform`.
- It draws the list as `ke_frame::draw` describes it. `Filter::Sharp` is a shader of its own.
- It hands over what happened in the game since the last frame, `View::notices`, and implements `Sight` for what the display
  shows of the world.
- It moves the pointer when `Output::pointer` says so: the original puts it on a button of every question. The picture of
  the pointer is `Output::cursor`.
- It plays `Output::hum` as long as it is there, and `Output::sounds`, which are rows of `guisounds.2da`, and the music of the main menu, `mus_theme_cult` in K1
  (0x005f9af0).
- It keeps the settings. `KeySetting` holds only the keys that differ from `keymap.2da`.

## The remaining screens

Parts that can be done side by side. Each gets a module beside `front`, its own test file, and its own struct as one field
of `InterfaceView`, so that they don't meet in the same lines. Sizes are guesses from the number of layouts and of
functions in the executable; the front end is 1.

| Part | Module | Layouts of K1 | Needs from the game | Size |
|---|---|---|---|---|
| What is different in K2 | `k2` | `component`, `chemical`, `swoopup`, `datapad`, `gameover`, `titlemusic`, and its own main menu, options, sheets and level-up | the same, and influence | 2 |

The part for K2 follows the K1 screens as they are done; until then K1's screen with K2's layout is the first picture to
compare.

Left out: `debug` is the list of the cheats that make items and go to modules, which our console does. Nothing in the
executable names `mipc8x6` and its other sizes, `mi8x6`, `maininterface`, `optkeyentry`, `startscreen`, `splashscreen` and
`ntscpat`; they are left over from the console.
