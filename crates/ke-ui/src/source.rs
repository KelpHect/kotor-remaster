use std::collections::HashMap;
use std::sync::Arc;

use ke_formats::{Game, TwoDa, gff};

use crate::{Font, Image};

/// Where the interface gets what it shows. The program answers from the asset system, tests from memory.
///
/// Names have no regard to case. Something that is missing is left out of the picture.
pub trait Source {
    /// The game whose files these are.
    fn game(&self) -> Game;
    /// The outermost struct of a `.gui` file.
    fn layout(&mut self, name: &str) -> Option<gff::Struct>;
    /// A picture. It may still be loading, but its size has to be known.
    fn image(&mut self, name: &str) -> Option<Image>;
    /// A font.
    fn font(&mut self, name: &str) -> Option<Font>;
    /// An entry of the table of all texts, in the player's language.
    fn text(&mut self, strref: u32) -> String;
    /// A `.2da` table.
    fn table(&mut self, name: &str) -> Option<TwoDa>;
}

/// Everything that has been asked of a [`Source`].
pub(crate) struct Library {
    pub game: Game,
    /// The player wants the small letters.
    has_small_letters: bool,
    source: Box<dyn Source>,
    images: HashMap<Box<str>, Option<Image>>,
    fonts: HashMap<Box<str>, Option<Arc<Font>>>,
    texts: HashMap<u32, Arc<str>>,
    tables: HashMap<Box<str>, Arc<TwoDa>>,
}

impl Library {
    pub(crate) fn new(source: Box<dyn Source>) -> Self {
        Self {
            game: source.game(),
            has_small_letters: false,
            source,
            images: HashMap::new(),
            fonts: HashMap::new(),
            texts: HashMap::new(),
            tables: HashMap::new(),
        }
    }

    pub(crate) fn table(&mut self, name: &str) -> Option<Arc<TwoDa>> {
        if !self.tables.contains_key(name) {
            let Some(table) = self.source.table(name) else {
                ke_log::error!("the interface has no table {name}");
                return None;
            };
            self.tables.insert(name.into(), table.into());
        }
        self.tables.get(name).cloned()
    }

    /// Uses the small letters from now on, or the large ones, and says whether that is new. Whoever has a font already keeps
    /// it.
    pub(crate) fn use_small_letters(&mut self, small: bool) -> bool {
        let is_new = self.has_small_letters != small;
        if is_new {
            self.has_small_letters = small;
            self.fonts.clear();
        }
        is_new
    }

    /// A layout by the name it has in K1. K2 has the same names with `_p` behind them, for which some had to be cut.
    pub(crate) fn layout(&mut self, name: &str) -> Option<gff::Struct> {
        if self.game == Game::K1 {
            return self.source.layout(name);
        }
        let short = match name {
            "areatransition" => "areatrans",
            "computercamera" => "computercam",
            // It is laid out at one size, unlike K1's, and stretched like all others (K2 0x00881970).
            "mainmenu" => "mainmenu8x6",
            "optgraphicsadv" => "optgraphicadv",
            "partyselection" => "partyselect",
            name => name,
        };
        self.source.layout(&format!("{short}_p")).or_else(|| self.source.layout(name))
    }

    pub(crate) fn image(&mut self, name: &str) -> Option<Image> {
        if name.is_empty() {
            return None;
        }
        if let Some(image) = self.images.get(name) {
            return *image;
        }
        let image = self.source.image(name);
        if image.is_none() {
            ke_log::warn!("the interface has no picture {name}");
        }
        self.images.insert(name.into(), image);
        image
    }

    /// The font a layout names.
    ///
    /// Every font but the console's exists in a small and a large version, with `a` and `b` after the name (K1
    /// 0x0040b360). The option for small letters chooses, and the games ship with the large ones (0x0061e4ec). Where a
    /// game has no such version, the font itself is used.
    pub(crate) fn font(&mut self, name: &str) -> Option<Arc<Font>> {
        if let Some(font) = self.fonts.get(name) {
            return font.clone();
        }
        let version = if self.has_small_letters { 'a' } else { 'b' };
        let sized = (!name.eq_ignore_ascii_case("fnt_console")).then(|| self.source.font(&format!("{name}{version}")));
        let font = sized.flatten().or_else(|| self.source.font(name)).map(Arc::new);
        if font.is_none() {
            ke_log::warn!("the interface has no font {name}");
        }
        self.fonts.insert(name.into(), font.clone());
        font
    }

    pub(crate) fn text(&mut self, strref: u32) -> Arc<str> {
        let (game, source) = (self.game, &mut self.source);
        let mut read = || {
            let text = source.text(strref);
            if game == Game::K2 { without_notes(&text) } else { text }.into()
        };
        self.texts.entry(strref).or_insert_with(&mut read).clone()
    }
}

/// A text of K2 without what its writers noted in braces for others. `{{` stands for `{` (K2 0x0071ebd0).
fn without_notes(text: &str) -> String {
    let mut parts = text.split('{');
    let mut rest = String::from(parts.next().unwrap_or_default());
    while let Some(part) = parts.next() {
        if part.is_empty()
            && let Some(behind) = parts.next()
        {
            rest.extend(["{", behind]);
        } else if let Some((_, behind)) = part.split_once('}') {
            rest.push_str(behind);
        }
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_of_the_writers_are_left_out() {
        for (text, seen) in [("a {b} c", "a  c"), ("{b}", ""), ("a {{b} c", "a {b} c"), ("a {b", "a "), ("a}", "a}")] {
            assert_eq!(without_notes(text), seen);
        }
    }
}
