use ke_frame::ProgramCommand;

use crate::{Adjust, Look, Row, Screen, Ui};

/// The size of the picture (K1 0x006e0710). The first row covers the whole display, which the original always does.
#[derive(Debug, Default)]
pub struct Resolution;

const LIST: &str = "LB_RESOLUTIONS";

impl Screen for Resolution {
    fn look(&self) -> Look {
        Look { layout: "optresolution", first: LIST, fleeting: &["BTN_OK", "BTN_CANCEL"], ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let sizes = &ui.program.window_sizes;
        let mut rows = vec![Row::new("Full screen")];
        rows.extend(sizes.iter().map(|[width, height]| Row::new(format!("{width} x {height}"))));
        let is_first = ui.is_first;
        let pressed = ui.list(LIST, &rows).is_some();
        let graphics = &ui.program.settings.graphics;
        if is_first {
            let window = sizes.iter().position(|size| *size == graphics.window).map_or(0, |row| row + 1);
            ui.choose(LIST, if graphics.full_screen { 0 } else { window });
        }
        if ui.pressed("BTN_OK") || pressed {
            let mut settings = ui.program.settings.clone();
            let window = ui.chosen(LIST).and_then(|row| sizes.get(row.checked_sub(1)?));
            settings.graphics.full_screen = window.is_none();
            settings.graphics.window = window.copied().unwrap_or(settings.graphics.window);
            if settings != ui.program.settings {
                ui.send(ProgramCommand::ChangeSettings(Box::new(settings)));
            }
            ui.close();
        } else if ui.goes_back("BTN_CANCEL") {
            ui.close();
        }
    }
}
