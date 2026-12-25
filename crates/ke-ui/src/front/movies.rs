use ke_frame::ProgramCommand;

use crate::front::Credits;
use crate::{Look, Row, RowHeight, RowLook, Screen, Ui};

/// The movies the player has seen, to be seen again (K1 0x006dd910).
#[derive(Debug, Default)]
pub struct Movies;

/// The first row, which shows the credits.
const CREDITS: u32 = 47918;

/// The names of the movies on the list with their titles, in its order (K1 0x006dd100).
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

    fn update(&mut self, ui: &mut Ui) {
        let movies = movies(ui);
        let row = |title: &str| Row { height: RowHeight::Fixed(56), ..Row::new(title).looking(RowLook::Framed) };
        let mut rows = vec![row(&ui.string(CREDITS))];
        rows.extend(movies.iter().map(|(_, title)| row(title)));
        match ui.list("LB_MOVIES", &rows) {
            Some(0) => ui.open(Credits::default()),
            Some(movie) => ui.send(ProgramCommand::PlayMovie { name: movies[movie - 1].0.clone() }),
            None => {}
        }
        if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}
