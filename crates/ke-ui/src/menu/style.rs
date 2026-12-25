use ke_frame::{Command, ObjectId, PartyCommand, PersonView};

use crate::{Adjust, Look, Row, Screen, Ui};

/// How somebody fights when nobody tells him what to do (K1 0x006ea000).
#[derive(Debug)]
pub struct Style {
    creature: ObjectId,
    /// By `AISTATE` in `aiscripts.2da`.
    style: u16,
}

const LIST: &str = "LST_AIState";

impl Style {
    /// For somebody of the party.
    pub fn new(person: &PersonView) -> Self {
        Self { creature: person.object, style: person.style }
    }
}

impl Screen for Style {
    fn look(&self) -> Look {
        Look {
            layout: "scriptselect",
            first: LIST,
            fleeting: &["BTN_Back", "BTN_Accept"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(table) = ui.table("aiscripts") else { return ui.close() };
        let [name, text, style] = ["name_strref", "description_strref", "aistate"].map(|column| table.column(column));
        let number = |row, column| table.int(row, column).unwrap_or(-1) as u32;
        let is_now = |row: &usize| number(*row, style) == u32::from(self.style);
        let rows: Vec<Row> =
            (0..table.rows()).map(|row| Row { on: is_now(&row), ..Row::new(&*ui.string(number(row, name))) }).collect();
        let is_pressed = ui.list(LIST, &rows).is_some();
        if ui.is_first {
            ui.choose(LIST, (0..table.rows()).find(is_now).unwrap_or(0));
        }
        let chosen = ui.chosen(LIST).unwrap_or(0);
        let text = ui.string(number(chosen, text));
        ui.description("LB_DESC", &*text);
        if is_pressed || ui.pressed("BTN_Accept") {
            let style = number(chosen, style) as u16;
            ui.command(Command::Party(PartyCommand::SetStyle { creature: self.creature, style }));
            ui.close();
        } else if ui.goes_back("BTN_Back") {
            ui.close();
        }
    }
}
