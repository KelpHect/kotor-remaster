use std::mem;

use ke_frame::{Gain, Notice};

use super::lessons;
use crate::{Extent, Look, Screen, Sound, Ui};

/// What the party got and lost: the signs beside the small map, and the box that sums it up (K1 0x0062eeb0).
#[derive(Debug, Default)]
pub(super) struct Gains {
    news: News,
    /// How long until the player is told, once nothing else has its attention.
    wait: Option<f32>,
    /// How long each of the signs still pulses.
    signs: [f32; SIGNS.len()],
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

/// How long a sign pulses (K1 0x0062b0b0), and how long the player hears nothing of it (0x00602eb0).
const PULSE: f32 = 4.0;
const WAIT: f32 = 0.25;

/// What the player hasn't been told yet.
#[derive(Clone, Debug, Default, PartialEq)]
struct News {
    has_entry: bool,
    credits: i32,
    /// Credits came and went.
    is_mixed: bool,
    experience: i32,
    stealth: i32,
    light: i32,
    dark: i32,
    has_received: bool,
    has_lost: bool,
    level_up: bool,
    /// Something for which there is a sound: a new entry, or a sign.
    rings: bool,
    quest_is_done: bool,
}

impl News {
    fn add(&mut self, gain: Gain) {
        match gain {
            Gain::Journal { is_done } => {
                self.has_entry = true;
                *if is_done { &mut self.quest_is_done } else { &mut self.rings } = true;
            }
            Gain::Credits(credits) => {
                self.is_mixed |= self.credits.signum() * credits.signum() < 0;
                self.credits += credits;
            }
            Gain::Experience(points) => self.experience += points,
            Gain::StealthExperience(points) => self.stealth += points,
            Gain::Alignment(steps) => *if steps > 0 { &mut self.light } else { &mut self.dark } += steps.abs(),
            Gain::ItemReceived => self.has_received = true,
            Gain::ItemLost => self.has_lost = true,
            Gain::LevelUp => self.level_up = true,
        }
    }

    /// Which signs it has. Of steps to both sides only the larger number counts (K1 0x00625c60).
    fn signs(&self) -> [bool; SIGNS.len()] {
        [
            self.has_entry,
            self.credits != 0 || self.is_mixed,
            self.experience != 0,
            self.stealth != 0,
            self.dark > self.light,
            self.light > self.dark,
            self.has_received,
            self.has_lost,
        ]
    }
}

impl Gains {
    /// `is_free` says whether nothing else has the player's attention.
    pub(super) fn show(&mut self, ui: &mut Ui, is_free: bool) {
        for notice in ui.notices {
            if let Notice::Gain(gain) = notice {
                self.news.add(*gain);
            }
        }
        // The first frame only starts to wait.
        let wait = self.wait.map_or(WAIT, |wait| wait - ui.seconds);
        self.wait = (is_free && self.news != News::default() && wait > 0.0).then_some(wait);
        if is_free && wait <= 0.0 {
            self.tell(ui);
        }
        for (left, (sign, meaning)) in self.signs.iter_mut().zip(SIGNS) {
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

    fn tell(&mut self, ui: &mut Ui) {
        let news = mem::take(&mut self.news);
        for (is_heard, sound) in
            [(news.level_up, Sound::LEVEL_UP), (news.rings, Sound::GAIN), (news.quest_is_done, Sound::QUEST_DONE)]
        {
            if is_heard {
                ui.play(sound);
            }
        }
        let signs = news.signs();
        for (number, _) in signs.iter().enumerate().filter(|(_, is_there)| **is_there) {
            for pair in SHARED.iter().filter(|pair| pair.contains(&number)) {
                pair.iter().for_each(|other| self.signs[*other] = 0.0);
            }
            self.signs[number] = PULSE;
            // The sign of an entry rang already.
            self.news.rings |= number != 0;
        }
        if signs.contains(&true) && ui.program.settings.feedback.status_summary {
            ui.open(Summary(news));
        }
    }
}

/// The box that sums up what the party got and lost (K1 0x006272a0, 0x00625c60).
#[derive(Debug)]
struct Summary(News);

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
        let News { credits, is_mixed, experience, stealth, light, dark, .. } = self.0;
        let mut credits_text = ui.phrase(if credits < 0 { 42627 } else { 42437 }, &[&credits.abs().to_string()]);
        if is_mixed {
            credits_text.insert_str(0, &ui.string(47933));
        }
        let experience_text = ui.phrase(42438, &[&experience.to_string()]);
        let stealth_text = ui.phrase(42439, &[&stealth.to_string()]);
        let net = ui.string(if light > dark { 47935 } else { 47934 });
        let rows = [
            ("LBL_JOURNAL", self.0.has_entry, None),
            ("LBL_CREDITS", credits != 0 || is_mixed, Some(credits_text)),
            ("LBL_XP", experience != 0, Some(experience_text)),
            ("LBL_STEALTH", stealth != 0, Some(stealth_text)),
            ("LBL_DARKSIDE", dark != 0, None),
            ("LBL_LIGHTSIDE", light != 0, None),
            ("LBL_NETSHIFT", light != 0 && dark != 0 && light != dark, Some(net.to_string())),
            ("LBL_RECEIVED", self.0.has_received, None),
            ("LBL_LOST", self.0.has_lost, None),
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
            if self.0.has_entry {
                ui.teach(lessons::ENTRY);
            }
        }
        if ui.goes_back(BUTTON) || ui.accepts() {
            ui.close();
        }
    }
}
