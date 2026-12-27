//! The loading screen: its picture, its advice and its music.

use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::LoadingView;

use crate::open_game::OpenGame;

/// Which advice comes next: rows of the tables with them, the first of which is 0. Saved games of K1 keep the first two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hints {
    playing: usize,
    story: usize,
    /// K2 has other stories for every planet. The first digit in the name of a module stands for it.
    planets: [usize; 10],
}

impl Hints {
    /// The next advice, by its place in the table of all texts. Who comes to a module for the first time hears something about
    /// playing, and later about the story (K1 0x005f4760, K2 0x0079fc40).
    pub fn next(&mut self, game: &OpenGame, module: ResRef, is_known: bool) -> Option<u32> {
        let hint = match (is_known, game.game()) {
            (false, _) => following(&table(game, "loadscreenhints")?, "gameplayhint", &mut self.playing, |_| true),
            (true, Game::K1) => following(&table(game, "loadscreenhints")?, "storyhint", &mut self.story, |_| true),
            (true, Game::K2) => {
                let planet = planet(module)?;
                let table = table(game, "loadstoryhints")?;
                let area = table.column("areanumber");
                let is_there = |row| table.int(row, area) == Some(planet as i32);
                following(&table, "storyhint", &mut self.planets[planet], is_there)
            }
        };
        u32::try_from(hint?).ok()
    }
}

/// The digit with which K2 begins the names of the modules of a planet.
pub fn planet(module: ResRef) -> Option<usize> {
    module.as_str().chars().next()?.to_digit(10).map(|digit| digit as usize)
}

/// The next cell of a column that has something in it, among the rows that count. After the last one it begins anew.
fn following(table: &TwoDa, column: &str, next: &mut usize, counts: impl Fn(usize) -> bool) -> Option<i32> {
    let column = table.column(column);
    // As the original does, it goes back to the first row only at a cell without a number.
    let rows = (*next..table.rows()).chain(0..table.rows());
    let found = rows.filter(|row| counts(*row)).find_map(|row| Some((row, table.int(row, column)?)));
    let (row, hint) = found?;
    *next = row + 1;
    Some(hint)
}

/// What the loading screen of a module shows (K1 0x005f3480).
pub fn view(game: &OpenGame, module: ResRef, hint: Option<u32>) -> LoadingView {
    let named = |name: &str| game.interface.pictures.find(ResRef::new(name)?).is_some().then(|| name.to_owned());
    let table = table(game, "loadscreens");
    let row = |label: &str| cell(table.as_ref()?, label, "bmpresref");
    let picture = row(module.as_str()).or_else(|| named(&format!("load_{module}"))).or_else(|| row("DEFAULT"));
    LoadingView { picture, hint, percent: 0 }
}

/// The music of the loading screen (K1 0x005f3650).
pub fn music(game: &OpenGame, module: ResRef) -> Option<ResRef> {
    let table = table(game, "loadscreens")?;
    let name = cell(&table, module.as_str(), "musicresref").or_else(|| cell(&table, "DEFAULT", "musicresref"))?;
    ResRef::new(&name)
}

fn table(game: &OpenGame, name: &str) -> Option<TwoDa> {
    TwoDa::read(game.interface.table(ResRef::new(name)?)?).ok()
}

fn cell(table: &TwoDa, label: &str, column: &str) -> Option<String> {
    let text = table.text(table.row(label)?, table.column(column))?;
    Some(text.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_goes_around_among_the_rows_that_count() {
        let table =
            TwoDa::read(b"2DA V2.0\n\nareanumber storyhint\n0 2 20\n1 3 30\n2 2 ****\n3 2 23\n").expect("a table");
        let area = table.column("areanumber");
        let mut next = 0;
        let mut hint =
            |area_number| following(&table, "storyhint", &mut next, |row| table.int(row, area) == Some(area_number));
        assert_eq!([hint(2), hint(2), hint(2)], [Some(20), Some(23), Some(20)]);
        assert_eq!(hint(5), None);
        let digit = |name| planet(ResRef::new(name).expect("short"));
        assert_eq!((digit("301nar"), digit("end_m01aa"), digit("")), (Some(3), None, None));
    }
}
