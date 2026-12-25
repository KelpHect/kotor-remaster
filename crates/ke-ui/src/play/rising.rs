use ke_frame::{Notice, ObjectId, RisingText};
use ke_math::Vec2;

use crate::{Alignment, Color, Spot, Ui, color};

/// The texts that rise from heads (K1 0x006027c0, 0x0068b7c0).
#[derive(Debug, Default)]
pub(super) struct Rising(Vec<Text>);

#[derive(Debug)]
struct Text {
    object: ObjectId,
    words: String,
    color: Color,
    /// How long it is there altogether, and how long still.
    whole: f32,
    left: f32,
    /// How many texts of the same creature came after it.
    pushed: u8,
    /// Its upper left corner, in units of the display.
    corner: Vec2,
    /// Where the creature was on the display in the frame before.
    anchor: Option<Vec2>,
}

const FONT: &str = "fnt_d16x16";
const WIDTH: f32 = 200.0;
/// How far a new text is above the point on which the reticle lies.
const ABOVE: f32 = 32.0;
/// How many texts a creature can have.
const MOST: u8 = 5;

/// The words, the color and how long a text stays (K2 0x0079de60).
fn look(ui: &mut Ui, text: RisingText) -> (String, Color, f32) {
    match text {
        RisingText::Harm(points) => (points.to_string(), color::REFUSED, 1.5),
        RisingText::Healing(points) => (points.to_string(), color::HEALING, 1.5),
        RisingText::Miss => (ui.string(1373).to_string(), color::WHITE, 1.5),
        RisingText::Experience(points) => (format!("{} {points}", ui.string(38551)), color::EXPERIENCE, 3.0),
        RisingText::Level(level) => (format!("{} {level}", ui.string(32154)), color::WARNING, 3.0),
        RisingText::SneakAttack => (ui.string(1391).to_string(), color::WHITE, 1.5),
        RisingText::Spotted => (ui.string(42403).to_string(), color::WHITE, 1.5),
    }
}

impl Rising {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        for text in &mut self.0 {
            text.left -= ui.seconds;
        }
        self.0.retain(|text| text.left > 0.0);
        if ui.program.settings.feedback.floating_numbers {
            for notice in ui.notices {
                if let Notice::Rising { object, text } = notice {
                    self.add(ui, *object, *text);
                }
            }
        }
        let height = ui.line_height(FONT) as f32;
        for text in &mut self.0 {
            // It keeps its way from the creature as that moves over the display (K1 0x00688ff0).
            let Some(seen) = ui.sight.place(text.object).and_then(|place| ui.see(place)) else { continue };
            let before = text.anchor.replace(seen.place).unwrap_or(seen.place);
            text.corner = text.corner + seen.place - before;
            if seen.is_behind {
                continue;
            }
            let alpha = text.left / text.whole;
            let spot = Spot {
                color: text.color,
                alpha,
                level: super::ABOVE,
                ..Spot::new(text.corner, Vec2::new(WIDTH, height))
            };
            ui.write(FONT, &text.words, Alignment::CENTER, Spot { min: ui.snap(spot.min), ..spot });
        }
    }

    /// Adds a text, and moves the others of the same creature up (K1 0x00688e10).
    fn add(&mut self, ui: &mut Ui, object: ObjectId, text: RisingText) {
        let Some(head) = super::target::head(ui, object).and_then(|head| ui.see(head)) else { return };
        let (words, color, whole) = look(ui, text);
        let height = ui.line_height(FONT) as f32;
        for other in self.0.iter_mut().filter(|other| other.object == object) {
            other.pushed += 1;
            other.corner.y -= height;
        }
        self.0.retain(|text| text.pushed < MOST);
        let corner = head.place - Vec2::new(WIDTH / 2.0, ABOVE + height);
        self.0.push(Text { object, words, color, whole, left: whole, pushed: 0, corner, anchor: None });
    }
}
