use ke_formats::Game;
use ke_formats::gff::{Struct, Value};
use ke_frame::ProgramCommand;
use ke_ui::{Look, Screen, Source, Ui};

/// Asks which of the two installed games to play. Neither has such a screen, so it borrows the buttons of the main menu.
#[derive(Debug, Default)]
pub struct Choice;

pub const LAYOUT: &str = "choice";

/// The buttons, the games they start, and what these are called.
const BUTTONS: [(&str, Game, &str); 2] =
    [("BTN_K1", Game::K1, "Knights of the Old Republic"), ("BTN_K2", Game::K2, "The Sith Lords")];

/// The button of the main menu that they look like.
const PATTERN: &str = "BTN_NEWGAME";

impl Screen for Choice {
    fn look(&self) -> Look {
        Look { layout: LAYOUT, first: BUTTONS[0].0, backdrop: Some("back"), ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        for (tag, game, _) in BUTTONS {
            if ui.pressed(tag) {
                ui.send(ProgramCommand::ChooseGame(game));
            }
        }
        if ui.wants_back() {
            ui.send(ProgramCommand::Quit);
        }
    }
}

/// A page of 640 by 480 with the buttons below each other in its middle.
pub fn layout(source: &mut impl Source) -> Option<Struct> {
    let menu = source.layout("mainmenu")?;
    let pattern = menu.list("CONTROLS").iter().find(|control| control.string("TAG") == Some(PATTERN.as_bytes()))?;
    let number = |value: usize| Value::I32(value as i32);
    let button = |(row, (tag, _, title)): (usize, (&str, Game, &str))| {
        let mut button = pattern.clone();
        button.set("TAG", Value::String(tag.into()));
        button.set("ID", number(row));
        button.set("EXTENT", place([170, 200 + 50 * row as i32, 300, 36]));
        if let Some(Value::Struct(text)) = button.get_mut("TEXT") {
            text.set("TEXT", Value::String(title.into()));
            text.set("STRREF", Value::U32(u32::MAX));
        }
        if let Some(Value::Struct(links)) = button.get_mut("MOVETO") {
            links.set("UP", number(BUTTONS.len() - 1 - row));
            links.set("DOWN", number(BUTTONS.len() - 1 - row));
        }
        button
    };
    let mut root = Struct::new(u32::MAX);
    root.set("EXTENT", place([0, 0, 640, 480]));
    root.set("CONTROLS", Value::List(BUTTONS.into_iter().enumerate().map(button).collect()));
    Some(root)
}

fn place([left, top, width, height]: [i32; 4]) -> Value {
    let mut place = Struct::new(0);
    for (label, value) in [("LEFT", left), ("TOP", top), ("WIDTH", width), ("HEIGHT", height)] {
        place.set(label, Value::I32(value));
    }
    Value::Struct(place)
}
