use ke_frame::Gains;

use super::lessons;
use crate::{Extent, Look, Screen, Sound, Ui};

/// The signs beside the small map for what the party got and lost, and the box that sums it up. The game gathers it until
/// the player is free (K1 0x0062ef90).
#[derive(Debug, Default)]
pub(super) struct Signs {
    /// The number of the last summary. Nothing until the first frame.
    seen: Option<u32>,
    /// How long each of the signs still pulses.
    left: [f32; SIGNS.len()],
    /// How long until they are heard, too.
    silence: Option<f32>,
}

/// The signs, and what they mean, by the place in the table of all texts. Two pairs of them share their places.
const SIGNS: [(&str, u32); 8] = [
    ("LBL_JOURNAL", 42436),
    ("LBL_CASH", 42437),
    ("LBL_PLOTXP", 42438),
    ("LBL_STEALTHXP", 42439),
    ("LBL_DARKSHIFT", 42440),
    ("LBL_LIGHTSHIFT", 42441),
    ("LBL_ITEMRCVD", 42442),
    ("LBL_ITEMLOST", 42443),
];
const SHARED: [[usize; 2]; 2] = [[2, 3], [4, 5]];

/// How long a sign pulses (K1 0x0062b0b0), and how long it takes until it is heard (0x00602eb0).
const PULSE: f32 = 4.0;
const SILENCE: f32 = 0.25;

/// Which signs there are for this. Of steps to both sides only the larger number counts (K1 0x00625c60).
fn signs(gains: &Gains) -> [bool; SIGNS.len()] {
    [
        gains.journal,
        gains.credits != 0 || gains.credits_both_ways,
        gains.experience != 0,
        gains.stealth_experience != 0,
        gains.dark > gains.light,
        gains.light > gains.dark,
        gains.item_received,
        gains.item_lost,
    ]
}

impl Signs {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        let summary = &ui.game.summary;
        if self.seen.replace(summary.number).is_some_and(|seen| seen != summary.number) {
            self.tell(ui, &summary.gains);
        }
        if let Some(silence) = self.silence.filter(|_| ui.is_top) {
            self.silence = Some(silence - ui.seconds).filter(|silence| *silence > 0.0);
            if self.silence.is_none() {
                ui.play(Sound::GAIN);
            }
        }
        for (left, (sign, meaning)) in self.left.iter_mut().zip(SIGNS) {
            *left = (*left - ui.seconds).max(0.0);
            if *left > 0.0 {
                ui.pulse(sign);
                let meaning = ui.phrase(meaning, &[""]);
                ui.name(sign, meaning);
            } else {
                ui.hide(sign);
            }
        }
    }

    fn tell(&mut self, ui: &mut Ui, gains: &Gains) {
        for (is_heard, sound) in [
            (gains.level_up, Sound::LEVEL_UP),
            (gains.quest_changed, Sound::GAIN),
            (gains.quest_done, Sound::QUEST_DONE),
        ] {
            if is_heard {
                ui.play(sound);
            }
        }
        let signs = signs(gains);
        for (number, _) in signs.iter().enumerate().filter(|(_, is_there)| **is_there) {
            for pair in SHARED.iter().filter(|pair| pair.contains(&number)) {
                pair.iter().for_each(|other| self.left[*other] = 0.0);
            }
            self.left[number] = PULSE;
            // Quests have sounds of their own.
            if number != 0 {
                self.silence = Some(SILENCE);
            }
        }
        if signs.contains(&true) && ui.program.settings.feedback.status_summary {
            ui.open(Summary(gains.clone()));
        }
    }
}

/// The box that sums up what the party got and lost (K1 0x006272a0, 0x00625c60).
#[derive(Debug)]
struct Summary(Gains);

const BUTTON: &str = "BTN_OK";

/// Where the first row begins, how far it is from one to the next, and what the texts are higher than their pictures.
const FIRST: i32 = 10;
const STEP: i32 = 37;
const HIGHER: i32 = 1;
/// The texts are this wide at first, and grow by steps until they fit into one line.
const TEXT: i32 = 150;
const GROWTH: i32 = 20;
const WIDEST: i32 = 440;
/// How far the button is from the last row and the lower edge, and the texts from the right one.
const BELOW: i32 = 7;
const BOTTOM: i32 = 32;
const RIGHT: i32 = 10;

impl Screen for Summary {
    fn look(&self) -> Look {
        Look { layout: "statussummary", first: BUTTON, fleeting: &[BUTTON], stops_game: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let gains = &self.0;
        let (light, dark) = (gains.light, gains.dark);
        let text = if gains.credits < 0 { 42627 } else { 42437 };
        let mut credits = ui.phrase(text, &[&gains.credits.unsigned_abs().to_string()]);
        if gains.credits_both_ways {
            credits.insert_str(0, &ui.string(47933));
        }
        let experience = ui.phrase(42438, &[&gains.experience.to_string()]);
        let stealth = ui.phrase(42439, &[&gains.stealth_experience.to_string()]);
        let net = ui.string(if light > dark { 47935 } else { 47934 });
        let rows = [
            ("LBL_JOURNAL", gains.journal, None),
            ("LBL_CREDITS", gains.credits != 0 || gains.credits_both_ways, Some(credits)),
            ("LBL_XP", gains.experience != 0, Some(experience)),
            ("LBL_STEALTH", gains.stealth_experience != 0, Some(stealth)),
            ("LBL_DARKSIDE", dark != 0, None),
            ("LBL_LIGHTSIDE", light != 0, None),
            ("LBL_NETSHIFT", light != 0 && dark != 0 && light != dark, Some(net.to_string())),
            ("LBL_RECEIVED", gains.item_received, None),
            ("LBL_LOST", gains.item_lost, None),
        ];
        let (mut top, mut width) = (FIRST, TEXT);
        for (picture, is_there, text) in rows {
            // K1's layout lacks the row that says where all steps together lead. The original leaves room for it.
            if !ui.has(picture) {
                continue;
            }
            let label = format!("{picture}_DESC");
            if !is_there {
                ui.hide(picture);
                ui.hide(&label);
                continue;
            }
            let text = text.map_or_else(|| ui.own_text(&label), Into::into);
            while !ui.is_one_line(&label, &text, width) && width < WIDEST {
                width += GROWTH;
            }
            let [sign, line] = [picture, &label].map(|tag| ui.home(tag));
            ui.place(picture, Extent { top, ..sign });
            ui.place(&label, Extent { top: top - HIGHER, width, ..line });
            ui.text(&label, text);
            top += STEP;
        }
        let button = ui.home(BUTTON);
        let size = [ui.home("LBL_JOURNAL_DESC").left + width + RIGHT, top - BELOW + BOTTOM];
        ui.resize(size);
        ui.place(BUTTON, Extent { left: (size[0] - button.width) / 2, top: top - BELOW, ..button });
        if ui.is_first {
            ui.point_at(BUTTON);
            if gains.journal {
                ui.teach(lessons::ENTRY);
            }
        }
        if ui.goes_back(BUTTON) || ui.accepts() {
            ui.close();
        }
    }
}
