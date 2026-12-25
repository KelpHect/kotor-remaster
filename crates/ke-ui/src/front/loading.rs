use crate::{Both, Extent, Look, Placement, Screen, Ui};

/// What is seen while a module is loaded (K1 0x0067a710, K2 0x008850b0). It is there as long as the program loads something.
#[derive(Debug, Default)]
pub struct Loading;

const BAR: &str = "PB_PROGRESS";

/// The name of the bar, by its place in the table of all texts.
const LOADING: u32 = 42493;

impl Screen for Loading {
    fn look(&self) -> Look {
        Look { layout: "loadscreen", backdrop: Some("load"), placement: Placement::Picture, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(loading) = &ui.program.loading else {
            ui.close();
            return;
        };
        if let Some(picture) = &loading.picture {
            ui.background(picture);
        }
        let hint = loading.hint.map_or_else(|| "".into(), |hint| ui.string(hint));
        ui.text("LBL_HINT", hint);
        // That of K2 goes from one side of the display to the other.
        let (home, [width, _]) = (ui.home(BAR), ui.size());
        ui.place(BAR, ui.of_game(Both(home, Extent { left: 0, width, ..home })));
        ui.progress(BAR, i32::from(loading.percent), 100);
        let name = ui.string(LOADING);
        ui.name(BAR, name);
    }
}
