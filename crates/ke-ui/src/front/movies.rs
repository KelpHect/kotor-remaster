use ke_frame::ProgramCommand;

use crate::front::Credits;
use crate::{Adjust, Both, Look, Row, RowHeight, RowLook, Screen, Track, Ui, color};

/// The movies the player has seen, to be seen again (K1 0x006dd910, K2 0x008fb7a0).
#[derive(Debug, Default)]
pub struct Movies;

/// The first row of K1, which shows the credits. In K2 they are a movie.
const CREDITS: u32 = 47918;

/// The names of the movies on the list with their titles, in its order (K1 0x006dd100, K2 0x008fbef0).
fn movies(ui: &mut Ui) -> Vec<(String, String)> {
    let Some(table) = ui.table("movies") else { return Vec::new() };
    let mut movies = Vec::new();
    for name in &ui.program.movies {
        let row = table.row(name);
        let cell = |column| row.and_then(|row| table.int(row, table.column(column)));
        if cell("alwaysshow") != Some(1) && !ui.program.seen_movies.contains(name) {
            continue;
        }
        let title = cell("strrefname").filter(|title| *title != 0);
        let title = title.map_or_else(|| name.clone(), |title| ui.string(title as u32).to_string());
        movies.push((cell("order").unwrap_or(0), name.clone(), title));
    }
    movies.sort_by_key(|(order, ..)| *order);
    movies.into_iter().map(|(_, name, title)| (name, title)).collect()
}

impl Screen for Movies {
    fn look(&self) -> Look {
        Look {
            layout: "titlemovie",
            first: "LB_MOVIES",
            fleeting: &["BTN_BACK"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        if layout.of_game(Both(false, true)) {
            layout.pulse_filling("LB_MOVIES");
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        // The music of the main menu ends when the page opens (K1 0x0067b250, K2 0x00882930).
        ui.track(Track::default());
        let movies = movies(ui);
        // The layout of K2 still has the color of K1.
        let color = ui.of_game(Both(None, Some(color::PLAIN)));
        let row = |title: &str| Row { color, height: RowHeight::Fixed(56), ..Row::new(title).looking(RowLook::Framed) };
        let mut rows: Vec<Row> = movies.iter().map(|(_, title)| row(title)).collect();
        let first = ui.of_game(Both(1, 0));
        if first == 1 {
            rows.insert(0, row(&ui.string(CREDITS)));
        }
        match ui.list("LB_MOVIES", &rows) {
            Some(row) if row < first => ui.open(Credits::default()),
            Some(row) => ui.send(ProgramCommand::PlayMovie { name: movies[row - first].0.clone() }),
            None => {}
        }
        if ui.has("LBL_UNLOCKED_VALUE") {
            let all = ui.table("movies").map_or(0, |table| table.rows());
            ui.text("LBL_UNLOCKED_VALUE", format!("{} / {all}", movies.len()));
        }
        if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}
