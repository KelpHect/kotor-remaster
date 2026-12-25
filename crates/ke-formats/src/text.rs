//! The letters of the games' languages.
//!
//! The games store text in the Windows code page of the language and say nowhere which page that is. The executable tells
//! languages apart only for Polish, where it sets another locale, and from number 1000 on, where it opens an input method
//! for Asian letters (K1 0x005f8550).

use std::fmt;

/// A language, by the number that talk tables and saved names store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Language(pub u32);

impl Language {
    /// English, the language of texts that don't name one.
    pub const ENGLISH: Self = Self(0);
    /// French.
    pub const FRENCH: Self = Self(1);
    /// German.
    pub const GERMAN: Self = Self(2);
    /// Italian.
    pub const ITALIAN: Self = Self(3);
    /// Spanish.
    pub const SPANISH: Self = Self(4);
    /// Polish.
    pub const POLISH: Self = Self(5);

    /// The page its letters are stored in.
    ///
    /// A translation made by players often keeps the number of the language it replaced, so the page of a Russian text
    /// has to come from somewhere else.
    pub fn code_page(self) -> CodePage {
        if self == Self::POLISH { CodePage::CentralEuropean } else { CodePage::Western }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ENGLISH => f.pad("English"),
            Self::FRENCH => f.pad("French"),
            Self::GERMAN => f.pad("German"),
            Self::ITALIAN => f.pad("Italian"),
            Self::SPANISH => f.pad("Spanish"),
            Self::POLISH => f.pad("Polish"),
            Self(number) => write!(f, "language {number}"),
        }
    }
}

/// Which letters the bytes from 128 on stand for. The first 128 are ASCII in every page.
///
/// Every byte has a letter of its own, so decoding never fails and encoding the result gives the same bytes. That also
/// holds for the Asian pages with two bytes per letter, which have no table here: such text is read byte by byte, shows
/// wrong letters and is written back unharmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodePage {
    /// Windows-1252: English, French, German, Italian, Spanish and other western languages.
    Western,
    /// Windows-1250: Polish, and players' translations into Czech or Hungarian.
    CentralEuropean,
    /// Windows-1251: players' translations into Russian.
    Cyrillic,
}

impl CodePage {
    /// The text that `bytes` stand for.
    pub fn decode(self, bytes: &[u8]) -> String {
        let letters = self.letters();
        let letter = |byte: &u8| if byte.is_ascii() { char::from(*byte) } else { letters[usize::from(byte - 128)] };
        bytes.iter().map(letter).collect()
    }

    /// The bytes that stand for `text`.
    ///
    /// # Errors
    ///
    /// Returns the first letter that the page doesn't have.
    pub fn encode(self, text: &str) -> Result<Vec<u8>, char> {
        let byte = |letter: char| match u8::try_from(letter) {
            Ok(byte) if byte.is_ascii() => Ok(byte),
            _ => self
                .letters()
                .iter()
                .zip(128..=255)
                .find(|(known, _)| **known == letter)
                .map_or(Err(letter), |(_, byte)| Ok(byte)),
        };
        text.chars().map(byte).collect()
    }

    fn letters(self) -> &'static [char; 128] {
        match self {
            Self::Western => &WESTERN,
            Self::CentralEuropean => &CENTRAL_EUROPEAN,
            Self::Cyrillic => &CYRILLIC,
        }
    }
}

// Bytes without a letter in a page stand for the control character of the same number, as Windows does it.

#[rustfmt::skip]
const WESTERN: [char; 128] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡',
    'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—',
    '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    '\u{a0}', '¡', '¢', '£', '¤', '¥', '¦', '§',
    '¨', '©', 'ª', '«', '¬', '\u{ad}', '®', '¯',
    '°', '±', '²', '³', '´', 'µ', '¶', '·',
    '¸', '¹', 'º', '»', '¼', '½', '¾', '¿',
    'À', 'Á', 'Â', 'Ã', 'Ä', 'Å', 'Æ', 'Ç',
    'È', 'É', 'Ê', 'Ë', 'Ì', 'Í', 'Î', 'Ï',
    'Ð', 'Ñ', 'Ò', 'Ó', 'Ô', 'Õ', 'Ö', '×',
    'Ø', 'Ù', 'Ú', 'Û', 'Ü', 'Ý', 'Þ', 'ß',
    'à', 'á', 'â', 'ã', 'ä', 'å', 'æ', 'ç',
    'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï',
    'ð', 'ñ', 'ò', 'ó', 'ô', 'õ', 'ö', '÷',
    'ø', 'ù', 'ú', 'û', 'ü', 'ý', 'þ', 'ÿ',
];

#[rustfmt::skip]
const CENTRAL_EUROPEAN: [char; 128] = [
    '€', '\u{81}', '‚', '\u{83}', '„', '…', '†', '‡',
    '\u{88}', '‰', 'Š', '‹', 'Ś', 'Ť', 'Ž', 'Ź',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—',
    '\u{98}', '™', 'š', '›', 'ś', 'ť', 'ž', 'ź',
    '\u{a0}', 'ˇ', '˘', 'Ł', '¤', 'Ą', '¦', '§',
    '¨', '©', 'Ş', '«', '¬', '\u{ad}', '®', 'Ż',
    '°', '±', '˛', 'ł', '´', 'µ', '¶', '·',
    '¸', 'ą', 'ş', '»', 'Ľ', '˝', 'ľ', 'ż',
    'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç',
    'Č', 'É', 'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď',
    'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×',
    'Ř', 'Ů', 'Ú', 'Ű', 'Ü', 'Ý', 'Ţ', 'ß',
    'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç',
    'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď',
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷',
    'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
];

#[rustfmt::skip]
const CYRILLIC: [char; 128] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡',
    '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ',
    'ђ', '‘', '’', '“', '”', '•', '–', '—',
    '\u{98}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ',
    '\u{a0}', 'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§',
    'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї',
    '°', '±', 'І', 'і', 'ґ', 'µ', '¶', '·',
    'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З',
    'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П',
    'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч',
    'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я',
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з',
    'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п',
    'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч',
    'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
];

#[cfg(test)]
mod tests {
    use super::*;

    const PAGES: [CodePage; 3] = [CodePage::Western, CodePage::CentralEuropean, CodePage::Cyrillic];

    #[test]
    fn letters_depend_on_the_language() {
        assert_eq!(Language::FRENCH.code_page().decode(b"H\xe9l\xe8ne \x85 \x9cuvre"), "Hélène … œuvre");
        assert_eq!(Language::POLISH.code_page().decode(b"\xaf\xf3\xb3w, \x9cwiat\xb3o"), "Żółw, światło");
        assert_eq!(CodePage::Cyrillic.decode(b"\xd0\xe5\xe2\xe0\xed"), "Реван");
    }

    #[test]
    fn every_byte_survives_a_round_trip() {
        let all: Vec<u8> = (0..=255).collect();
        for page in PAGES {
            assert_eq!(page.encode(&page.decode(&all)), Ok(all.clone()), "{page:?}");
        }
    }

    #[test]
    fn names_the_letter_a_page_lacks() {
        assert_eq!(CodePage::Western.encode("Rewan żyje"), Err('ż'));
        assert_eq!(CodePage::CentralEuropean.encode("Rewan żyje"), Ok(b"Rewan \xbfyje".to_vec()));
    }

    #[test]
    fn languages_have_names() {
        assert_eq!(Language(2).to_string(), "German");
        assert_eq!(Language(130).to_string(), "language 130");
    }
}
