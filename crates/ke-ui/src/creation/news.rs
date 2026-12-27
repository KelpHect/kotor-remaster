use crate::{Learned, Look, Row, RowLook, Screen, Ui};

/// A box that lists feats or Force powers that are new (K1 0x006ce7c0).
#[derive(Debug)]
pub(super) struct News {
    /// What it says about them, by its place in the table of all texts.
    message: u32,
    learned: Vec<Learned>,
}

/// That these feats came with the level, and in K2 that these powers did.
const FEATS_CAME: u32 = 42258;
const POWERS_CAME: u32 = 111635;

impl News {
    /// A box with this message.
    pub(super) fn new(message: u32, learned: Vec<Learned>) -> Self {
        Self { message, learned }
    }

    /// Feats or powers that came with a level. `None` when there are none.
    pub(super) fn granted(learned: Vec<Learned>) -> Option<Self> {
        let message = if let Learned::Power(_) = learned.first()? { POWERS_CAME } else { FEATS_CAME };
        Some(Self::new(message, learned))
    }
}

impl Screen for News {
    fn look(&self) -> Look {
        Look { layout: "skillinfo", first: "BTN_OK", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let message = ui.string(self.message);
        ui.text("LBL_MESSAGE", message);
        let row = |learned: &Learned, ui: &mut Ui| {
            let about = ui.about(*learned);
            Row::new(&*about.name).looking(RowLook::Skill(about.icon))
        };
        let rows: Vec<Row> = self.learned.iter().map(|learned| row(learned, ui)).collect();
        ui.list("LB_SKILLS", &rows);
        // The rows are only there to be read.
        ui.disable("LB_SKILLS");
        if ui.goes_back("BTN_OK") {
            ui.close();
        }
    }
}
