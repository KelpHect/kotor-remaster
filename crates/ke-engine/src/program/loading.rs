//! The loading screen: its picture, its advice and its music.

use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::LoadingView;

use crate::open_game::OpenGame;

/// Which advice comes next: a row of `loadscreenhints.2da` for each of its two columns (K1 0x005f4760).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hints {
    playing: usize,
    story: usize,
}

impl Hints {
    /// The next advice, by its place in the table of all texts. Who comes to a module for the first time hears something about
    /// playing, and later about the story.
    pub fn next(&mut self, game: &OpenGame, is_known: bool) -> Option<u32> {
        let table = table(game, "loadscreenhints")?;
        let (column, row) = match (is_known, game.game()) {
            (true, Game::K1) => ("storyhint", &mut self.story),
            // K2 has no others.
            _ => ("gameplayhint", &mut self.playing),
        };
        let column = table.column(column);
        let hint = table.int(*row, column).or_else(|| {
            *row = 0;
            table.int(0, column)
        });
        *row += 1;
        u32::try_from(hint?).ok()
    }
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
