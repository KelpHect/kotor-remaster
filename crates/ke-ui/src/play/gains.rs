use ke_formats::Game;
use ke_frame::Gains;

use super::lessons;
use crate::{Both, Extent, Look, Screen, Sound, Ui};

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
        !gains.received.is_empty(),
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

/// The box that sums up what the party got and lost (K1 0x006272a0, 0x00625c60, K2 0x0075dd10).
#[derive(Debug)]
struct Summary(Gains);

const BUTTON: &str = "BTN_OK";

/// How the box is measured.
#[derive(Clone, Copy)]
struct Measures {
    /// Where the first row begins.
    first: i32,
    /// How wide the texts are at first. They grow by steps until they fit into one line.
    text: i32,
    growth: i32,
    /// How far the button is over the end of the last row, how far the lower edge is from its upper one, and the right edge from
    /// the texts.
    over: i32,
    bottom: i32,
    right: i32,
}

const MEASURES: Both<Measures> = Both(
    Measures { first: 10, text: 150, growth: 20, over: 7, bottom: 39, right: 10 },
    Measures { first: 18, text: 225, growth: 5, over: 0, bottom: 42, right: 30 },
);
/// How large a picture is, how far it is from one row to the next, and what the texts are higher than their pictures.
const SIGN: i32 = 32;
const STEP: i32 = 37;
const HIGHER: i32 = 1;
const WIDEST: i32 = 440;
/// How wide the texts are at least when K2 names items.
const NAMES: i32 = 450;

/// Texts by their places in the table of all texts.
mod texts {
    pub const CREDITS: u32 = 42437;
    pub const CREDITS_LOST: u32 = 42627;
    pub const BOTH_WAYS: u32 = 47933;
    pub const EXPERIENCE: u32 = 42438;
    pub const STEALTH: u32 = 42439;
    pub const TO_THE_DARK: u32 = 47934;
    pub const TO_THE_LIGHT: u32 = 47935;
    /// Only in K2.
    pub const RECEIVED: u32 = 42442;
    pub const INFLUENCE_GAINED: u32 = 48607;
    pub const INFLUENCE_LOST: u32 = 48608;
    /// The names of the companions, by their numbers.
    pub const COMPANIONS: [u32; 12] =
        [48391, 102_045, 49456, 48392, 102_046, 27766, 102_048, 102_049, 22095, 48384, 102_047, 48393];
}

/// The names of these companions of K2 in a text, if there are any.
fn influence(ui: &mut Ui, text: u32, companions: &[u8]) -> Option<String> {
    let names = companions.iter().filter_map(|number| texts::COMPANIONS.get(usize::from(*number)));
    let names: Vec<_> = names.map(|name| ui.string(*name)).collect();
    (!names.is_empty()).then(|| ui.phrase(text, &[&names.join(", ")]))
}

/// What the rows say, by the tags of their pictures. Nothing for a row that has nothing to say, and nothing inside when the
/// layout has the text.
fn rows(ui: &mut Ui, gains: &Gains) -> Vec<(&'static str, Option<Option<String>>)> {
    let (light, dark) = (gains.light, gains.dark);
    let is_there = |is_there: bool| is_there.then_some(None);
    let text = if gains.credits < 0 { texts::CREDITS_LOST } else { texts::CREDITS };
    let mut credits = ui.phrase(text, &[&gains.credits.unsigned_abs().to_string()]);
    if gains.credits_both_ways {
        credits.insert_str(0, &ui.string(texts::BOTH_WAYS));
    }
    let experience = ui.phrase(texts::EXPERIENCE, &[&gains.experience.to_string()]);
    let stealth = ui.phrase(texts::STEALTH, &[&gains.stealth_experience.to_string()]);
    let net = ui.string(if light > dark { texts::TO_THE_LIGHT } else { texts::TO_THE_DARK });
    let names: Vec<_> = gains.received.iter().map(|name| ui.words(name)).collect();
    let received = match ui.game() {
        Game::K1 => None,
        Game::K2 => Some(ui.phrase(texts::RECEIVED, &[&names.join("\n")])),
    };
    let mut rows = vec![
        ("LBL_JOURNAL", is_there(gains.journal)),
        ("LBL_CREDITS", (gains.credits != 0 || gains.credits_both_ways).then_some(Some(credits))),
        ("LBL_XP", (gains.experience != 0).then_some(Some(experience))),
        ("LBL_STEALTH", (gains.stealth_experience != 0).then_some(Some(stealth))),
        ("LBL_DARKSIDE", is_there(dark != 0)),
        ("LBL_LIGHTSIDE", is_there(light != 0)),
        ("LBL_NETSHIFT", (light != 0 && dark != 0 && light != dark).then(|| Some(net.to_string()))),
        (RECEIVED, (!gains.received.is_empty()).then_some(received)),
        ("LBL_LOST", is_there(gains.item_lost)),
    ];
    if ui.game() == Game::K2 {
        rows.extend([
            ("LBL_INFLUENCE_RECV", influence(ui, texts::INFLUENCE_GAINED, &gains.influence_gained).map(Some)),
            ("LBL_INFLUENCE_LOST", influence(ui, texts::INFLUENCE_LOST, &gains.influence_lost).map(Some)),
            ("LBL_MAX_FP_GAINED", is_there(gains.more_force)),
            ("LBL_MAX_FP_LOST", is_there(gains.less_force)),
        ]);
    }
    rows
}

/// The row that says which items came in. K2 names them in lines of their own.
const RECEIVED: &str = "LBL_RECEIVED";

impl Screen for Summary {
    fn look(&self) -> Look {
        Look { layout: "statussummary", first: BUTTON, fleeting: &[BUTTON], stops_game: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let gains = &self.0;
        let measures = ui.of_game(MEASURES);
        let (mut top, mut width) = (measures.first, measures.text);
        for (picture, says) in rows(ui, gains) {
            // K1's layout lacks the row that says where all steps together lead. The original leaves room for it.
            if !ui.has(picture) {
                continue;
            }
            let label = format!("{picture}_DESC");
            let Some(text) = says else {
                ui.hide(picture);
                ui.hide(&label);
                continue;
            };
            let text = text.map_or_else(|| ui.own_text(&label), Into::into);
            let has_names = picture == RECEIVED && ui.game() == Game::K2;
            if has_names {
                width = width.max(NAMES);
            }
            while !has_names && !ui.is_one_line(&label, &text, width) && width < WIDEST {
                width += measures.growth;
            }
            let [sign, line] = [picture, &label].map(|tag| ui.home(tag));
            let place = Extent { top: top - HIGHER, width, ..line };
            // K2 stretches their places with everything else, but not the pictures.
            ui.place(picture, Extent { top, width: SIGN, height: SIGN, ..sign });
            ui.place(&label, place);
            let height = if has_names { ui.text_height(&label, &text) } else { 0 };
            if has_names {
                ui.place(&label, Extent { height, ..place });
            }
            ui.text(&label, text);
            top += STEP.max(height);
        }
        let button = ui.home(BUTTON);
        let button = Extent { top: top - measures.over, ..button };
        let size = [ui.home("LBL_JOURNAL_DESC").left + width + measures.right, button.top + measures.bottom];
        ui.resize(size);
        ui.place(BUTTON, Extent { left: (size[0] - button.width) / 2, ..button });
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
