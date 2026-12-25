use ke_frame::{Command, ItemCommand, ItemView, ObjectId, VisitView};

use super::leaves;
use crate::{Adjust, Direction, ItemState, Look, PadButton, Row, Screen, Sound, Ui, item};

/// The inside of a container, or what somebody has left behind (K1 0x006b6dc0, K2 0x008b1ea0).
#[derive(Debug, Default)]
pub struct Container {
    /// Whose inside it is.
    object: ObjectId,
    /// Whether the player puts something in. At first he takes everything out.
    gives: bool,
}

const ITEMS: &str = "LB_ITEMS";

/// What the list is called while the player gives, and while he takes and there is something or nothing.
const GIVING: u32 = 392;
const TAKING: u32 = 393;
const EMPTY: u32 = 394;
/// K2: the same for a body.
const EMPTY_BODY: u32 = 119_906;

/// The words for taking and for giving on the buttons, and those before them on the button that leads to the other one.
const TAKE: u32 = 38542;
const GIVE: u32 = 38543;
const SWITCH: u32 = 47884;

impl Screen for Container {
    fn look(&self) -> Look {
        Look {
            layout: "container",
            first: "BTN_OK",
            fleeting: &["BTN_OK", "BTN_GIVEITEMS", "BTN_CANCEL"],
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.stay(ITEMS);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(VisitView::Container(container)) = ui.game.visit.as_deref() else { return ui.close() };
        let is_other = container.object != self.object;
        if is_other {
            *self = Self { object: container.object, gives: false };
        }
        if ui.is_first {
            // K1 0x006b51d0.
            ui.point_at("BTN_OK");
        }
        let has_switched = ui.pressed("BTN_GIVEITEMS") || ui.pad_pressed(PadButton::X);
        if ui.pad_pressed(PadButton::X) {
            ui.play(Sound::CLICK);
        }
        self.gives ^= has_switched;

        // K1 0x006b8130, 0x006b8410, K2 0x008b29e0, 0x008b2f70.
        let game = ui.game;
        let items: Vec<&ItemView> = if self.gives {
            game.menu.items.iter().filter(|item| !item.is_plot).collect()
        } else {
            container.items.iter().collect()
        };
        let [message, accept, other] = match (self.gives, items.is_empty()) {
            (true, _) => [GIVING, GIVE, TAKE],
            (false, false) => [TAKING, TAKE, GIVE],
            (false, true) if container.is_searched => [EMPTY_BODY, TAKE, GIVE],
            (false, true) => [EMPTY, TAKE, GIVE],
        };
        for (tag, text) in [("LBL_MESSAGE", message), ("BTN_OK", accept)] {
            let text = ui.string(text);
            ui.text(tag, text);
        }
        let other = format!("{} {}", ui.string(SWITCH), ui.string(other));
        ui.text("BTN_GIVEITEMS", other);

        let rows: Vec<Row> = items.iter().map(|item| item::row(ui, item, ItemState::Usual)).collect();
        if !self.gives {
            ui.disable(ITEMS);
        }
        let pressed = ui.list(ITEMS, &rows);
        if has_switched || is_other {
            ui.scroll_to(ITEMS, 0);
            if self.gives {
                ui.choose(ITEMS, 0);
            }
            ui.activate(if self.gives { ITEMS } else { "BTN_OK" });
        }
        let is_accepted = ui.pressed("BTN_OK");
        if self.gives {
            let given = if is_accepted { ui.chosen(ITEMS) } else { pressed };
            if let Some(item) = given.and_then(|row| items.get(row)) {
                // K1 0x006b7170.
                let count = if ui.is_shift_down { item.count as i32 } else { 1 };
                ui.command(Command::Item(ItemCommand::PutIn { item: item.object, count }));
            }
        } else if is_accepted {
            ui.command(Command::Item(ItemCommand::TakeAll));
        } else {
            let step = match ui.beyond("BTN_OK") {
                Some(Direction::Up) => -1,
                Some(Direction::Down) => 1,
                _ => 0,
            };
            let place = ui.scrolled(ITEMS) + step;
            ui.scroll_to(ITEMS, place);
        }
        if leaves(ui, Some("BTN_CANCEL")) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }
}
