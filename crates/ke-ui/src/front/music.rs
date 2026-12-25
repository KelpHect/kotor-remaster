use ke_frame::ProgramCommand;

use crate::{Adjust, Look, Row, RowHeight, RowLook, Screen, Track, Ui, color};

/// The music of K2, as far as the player has come to the places where it is heard (K2 0x008fc8e0).
#[derive(Debug, Default)]
pub struct Music {
    /// What is heard: the row of a piece, and how many have been played before it.
    playing: Option<(usize, u32)>,
    played: u32,
    /// Whether it starts again at its end, instead of the next one.
    is_looping: bool,
}

const LIST: &str = "LB_MUSIC";
const LOOP: &str = "BTN_LOOP";
const VOLUME: &str = "SLI_VOLUME";

/// What the slider is called, by its place in the table of all texts.
const MUSIC_VOLUME: u32 = 42307;

/// The files and the titles of the pieces that the player knows (K2 0x008fd950). Those of the first group are always there.
fn pieces(ui: &mut Ui) -> Vec<(String, u32)> {
    let Some(table) = ui.table("musictable") else { return Vec::new() };
    let [name, title, planet] = ["filename", "strrefname", "unlockplanet"].map(|column| table.column(column));
    let known = ui.program.known_music | 1;
    let is_known = |row: &usize| {
        let planet = table.int(*row, planet).unwrap_or(0);
        (0..=10).contains(&planet) && known & 1 << planet != 0
    };
    let piece = |row| Some((table.text(row, name)?.to_owned(), table.int(row, title)? as u32));
    (0..table.rows()).filter(is_known).filter_map(piece).collect()
}

impl Music {
    fn play(&mut self, row: usize) {
        self.played += 1;
        self.playing = Some((row, self.played));
    }
}

impl Screen for Music {
    fn look(&self) -> Look {
        Look {
            layout: "titlemusic",
            first: LIST,
            fleeting: &["BTN_BACK", "BTN_PLAY", LOOP, "BTN_STOP", "BTN_NEXT"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let pieces = pieces(ui);
        let chosen = ui.chosen(LIST).unwrap_or(0);
        let row = |(row, (_, title)): (usize, &(String, u32))| {
            let is_chosen = row == chosen;
            let look = if is_chosen { RowLook::Marked } else { RowLook::Framed };
            let color = is_chosen.then_some(color::CHANGED);
            Row { color, height: RowHeight::Fixed(36), ..Row::new(&*ui.string(*title)).looking(look) }
        };
        let rows: Vec<Row> = pieces.iter().enumerate().map(row).collect();
        let is_pressed = ui.list(LIST, &rows).is_some();
        ui.text("LBL_TRACKNUM", format!("{}/{}", chosen + 1, pieces.len()));

        if ui.pressed(LOOP) {
            self.is_looping = !self.is_looping;
        }
        if is_pressed || ui.pressed("BTN_PLAY") {
            self.play(chosen);
        } else if ui.pressed("BTN_STOP") {
            self.playing = None;
        } else {
            let is_over = self.playing.is_some_and(|(_, number)| ui.program.ended_music == Some(number));
            if ui.pressed("BTN_NEXT") || is_over && !self.is_looping {
                let next = (chosen + 1) % pieces.len().max(1);
                ui.choose(LIST, next);
                self.play(next);
            }
        }
        if self.is_looping {
            ui.pulse_frame(LOOP);
        }
        let heard = self.playing.and_then(|(row, number)| Some((pieces.get(row)?, number)));
        let title = heard.map_or_else(|| "".into(), |((_, title), _)| ui.string(*title));
        ui.text("LBL_TRACKNAME", title);
        ui.track(Track {
            name: heard.map(|((name, _), _)| name.clone()),
            number: self.played,
            is_looping: self.is_looping,
        });

        let volume = ui.program.settings.sound.music;
        if let Some(volume) = ui.slider(VOLUME, i32::from(volume)) {
            let mut settings = ui.program.settings.clone();
            settings.sound.music = volume as u8;
            ui.send(ProgramCommand::ChangeSettings(Box::new(settings)));
        }
        let name = ui.string(MUSIC_VOLUME);
        ui.name(VOLUME, name);
        if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}
