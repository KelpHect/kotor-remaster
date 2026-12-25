use ke_formats::gff::Gender;
use ke_frame::{CandidateView, CreationCommand, FigureView, ProgramCommand, Stage, StageCamera, StageModel};

use super::idle::{Idle, STANDING};
use super::main_page::MainPage;
use crate::{Extent, Frame, Look, Screen, Ui, color, figure};

/// The six figures from which a new character is made (K1 0x006dc3c0). It stays open below the other pages.
#[derive(Debug, Default)]
pub struct ClassSelection {
    places: [Place; 6],
    /// The figure that was lit last.
    lit: usize,
}

/// The place of one figure.
#[derive(Debug, Default)]
struct Place {
    /// How much larger it is on each side than when it isn't lit.
    growth: i32,
    /// How long until it is as large as it has to be.
    wait: Option<f32>,
    idle: Option<(FigureView, Idle)>,
}

/// What a class is called on this page and what is said about it, by its row in `classes.2da` (K1 0x006dba70, 0x007a2684;
/// K2 0x008fa7d0, 0x00984b90).
const CLASSES: [(u32, u32); 6] = [(134, 32111), (133, 32110), (135, 32109), (353, 48033), (354, 48031), (355, 48032)];

/// The words before it.
const MALE: u32 = 646;
const FEMALE: u32 = 647;

/// How much a figure grows on each side, and how long that takes (K1 0x006dc030).
const GROWTH: i32 = 10;
const GROWTH_SECONDS: f32 = 0.25;

impl Place {
    /// Lets it grow when it is lit, and shrink otherwise. The time goes on when it has to turn back.
    fn advance(&mut self, is_lit: bool, seconds: f32) {
        let goal = if is_lit { GROWTH } else { 0 };
        if self.growth == goal {
            self.wait = None;
            return;
        }
        let Some(wait) = self.wait else {
            self.wait = Some(GROWTH_SECONDS);
            return;
        };
        let wait = wait - seconds;
        let done = ((GROWTH_SECONDS - wait) / GROWTH_SECONDS * GROWTH as f32) as i32;
        (self.growth, self.wait) = match done {
            GROWTH.. => (goal, None),
            _ => (if is_lit { done } else { GROWTH - done }, Some(wait)),
        };
    }

    /// The figure on its stage.
    fn stage(&mut self, candidate: &CandidateView, seconds: f32) -> Stage {
        let figure = &candidate.figure;
        let (_, idle) = match self.idle.take() {
            Some(known) if known.0 == *figure => self.idle.insert(known),
            _ => self.idle.insert((figure.clone(), Idle::new(&STANDING, figure))),
        };
        idle.advance(seconds);
        let room = StageModel { model: "cgbody_light".into(), ..StageModel::default() };
        let camera =
            StageCamera { node: "camerahook".into(), field_of_view: figure::FIELD_OF_VIEW, ..StageCamera::default() };
        Stage { models: vec![room, figure::body(figure, idle.clips(), 0.0)], camera }
    }
}

/// `extent` with so much more on each side.
fn larger(extent: Extent, by: i32) -> Extent {
    Extent::new(extent.left - by, extent.top - by, extent.width + 2 * by, extent.height + 2 * by)
}

impl Screen for ClassSelection {
    fn look(&self) -> Look {
        Look {
            layout: "classsel",
            first: "BTN_SEL1",
            fleeting: &["BTN_BACK"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_first {
            self.places[0].growth = GROWTH;
        }
        // There is nobody yet while the game reads its files, and nobody any more when it begins.
        let game = ui.game;
        let candidates = game.creation.as_ref().map_or(&[][..], |creation| &creation.candidates);
        if ui.draft().is_some() {
            ui.open(MainPage::default());
        }
        for (position, place) in self.places.iter_mut().enumerate() {
            let [button, picture] = ["BTN_SEL", "3D_MODEL"].map(|tag| format!("{tag}{}", position + 1));
            if ui.entered() == Some(&button) {
                self.lit = position;
            }
            place.advance(self.lit == position, ui.seconds);
            for tag in [&button, &picture] {
                // The first figure is lit when the page opens, and in the layout it is large already.
                let home = larger(ui.home(tag), if position == 0 { -GROWTH } else { 0 });
                ui.place(tag, larger(home, place.growth));
            }
            ui.frame(&button, Frame { plain: color::PLAIN, strength: 1.0, lit: color::LIT });
            let Some(candidate) = candidates.get(position) else { continue };
            ui.stage(&picture, place.stage(candidate, ui.seconds));
            let gender = ui.string(if candidate.gender == Gender::Female { FEMALE } else { MALE });
            let (class, description) = CLASSES[usize::from(candidate.class).min(CLASSES.len() - 1)];
            let name = format!("{gender} {}", ui.string(class));
            ui.name(&button, name.as_str());
            if self.lit == position {
                ui.text("LBL_CLASS", name);
                let description = ui.string(description);
                ui.text("LBL_DESC", description);
            }
            if ui.pressed(&button) {
                ui.create(CreationCommand::TakeCandidate(position as u8));
            }
        }
        if candidates.is_empty() {
            ui.text("LBL_CLASS", "");
        }
        if ui.cancels("BTN_BACK") {
            ui.send(ProgramCommand::ToMainMenu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lit_figure_grows_in_a_quarter_of_a_second() {
        let mut place = Place::default();
        let grown = |place: &mut Place, is_lit: bool, frames: usize| -> Vec<i32> {
            (0..frames)
                .map(|_| {
                    place.advance(is_lit, 0.0625);
                    place.growth
                })
                .collect()
        };
        assert_eq!(grown(&mut place, true, 6), [0, 2, 5, 7, 10, 10]);
        assert_eq!(grown(&mut place, false, 3), [10, 8, 5]);
        assert_eq!(grown(&mut place, true, 2), [7, 10], "the time goes on");
    }
}
