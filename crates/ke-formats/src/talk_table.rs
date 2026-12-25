use std::borrow::Cow;

use crate::gff::Gender;
use crate::{CodePage, Language, Reader, ResRef, Result};

/// The texts of a game in one language: `dialog.tlk`.
///
/// Languages that word a text differently for women have a second file, `dialogF.tlk`.
#[derive(Clone, Debug)]
pub struct TalkTable {
    language: Language,
    page: CodePage,
    common: Table,
    female: Option<Table>,
}

/// What a talk table has under one number.
#[derive(Clone, Debug, PartialEq)]
pub struct Line<'a> {
    /// The text, empty when there is only a sound.
    pub text: Cow<'a, str>,
    /// The recording of the text.
    pub sound: Option<ResRef>,
    /// The length of the recording in seconds, 0 when it isn't known.
    pub seconds: f32,
}

/// A whole file, whose entries and texts were checked once and are decoded when they are asked for.
#[derive(Clone, Debug)]
struct Table {
    bytes: Vec<u8>,
    count: usize,
    /// Where the texts start.
    text: usize,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    flags: u32,
    sound: ResRef,
    offset: u32,
    length: u32,
    seconds: f32,
}

impl Entry {
    /// Entries lie behind a header of 20 bytes.
    fn at(file: &Reader, number: usize) -> Result<Self> {
        let mut entry = file.at(20 + number * 40)?;
        let (flags, sound) = (entry.u32()?, entry.resref()?);
        // The games never use these two, and all files have zeros.
        let (_volume_variance, _pitch_variance) = (entry.u32()?, entry.u32()?);
        Ok(Self { flags, sound, offset: entry.u32()?, length: entry.u32()?, seconds: entry.f32()? })
    }

    const HAS_TEXT: u32 = 1;
    const HAS_SOUND: u32 = 2;
    const HAS_LENGTH: u32 = 4;
    /// The number is not in use.
    const UNUSED: u32 = 0x8000;
}

impl TalkTable {
    /// Reads a file.
    ///
    /// # Errors
    ///
    /// Fails when it isn't a talk table, or is damaged or cut off.
    pub fn read(bytes: Vec<u8>) -> Result<Self> {
        let (language, common) = Table::read(bytes)?;
        Ok(Self { language, page: language.code_page(), common, female: None })
    }

    /// Takes the words for women from a second file.
    pub fn with_female(self, female: Self) -> Self {
        Self { female: Some(female.common), ..self }
    }

    /// The language the file says it is in.
    pub fn language(&self) -> Language {
        self.language
    }

    /// The page its letters are stored in, and those of scripts and templates beside it.
    pub fn code_page(&self) -> CodePage {
        self.page
    }

    /// Reads the texts in another code page than the language's, for translations that kept the number of the language
    /// they replaced.
    pub fn set_code_page(&mut self, page: CodePage) {
        self.page = page;
    }

    /// How many numbers there are.
    pub fn len(&self) -> usize {
        self.common.count
    }

    /// Whether there is no number at all.
    pub fn is_empty(&self) -> bool {
        self.common.count == 0
    }

    /// The line `number`, worded for a man or a woman. `None` when the number isn't in use.
    ///
    /// A line that the second file doesn't have comes from the first (K1 0x0041e1a0).
    pub fn line(&self, number: u32, gender: Gender) -> Option<Line<'_>> {
        let female = self.female.as_ref().filter(|_| gender == Gender::Female);
        female.and_then(|table| table.line(number, self.page)).or_else(|| self.common.line(number, self.page))
    }

    /// The text of a line, empty when there is none.
    pub fn text(&self, number: u32, gender: Gender) -> Cow<'_, str> {
        self.line(number, gender).map(|line| line.text).unwrap_or_default()
    }
}

impl Table {
    fn read(bytes: Vec<u8>) -> Result<(Language, Self)> {
        let file = Reader::new("TLK", &bytes);
        let mut head = file.clone();
        if head.array()? != *b"TLK V3.0" {
            return Err(file.error("this is not a talk table of version 3.0"));
        }
        let (language, count, text) = (Language(head.u32()?), head.u32()? as usize, head.u32()? as usize);
        let text_size = file.at(text)?.remaining() as u64;
        for number in 0..count {
            let entry = Entry::at(&file, number)?;
            if entry.flags & Entry::HAS_TEXT != 0 && u64::from(entry.offset) + u64::from(entry.length) > text_size {
                let start = file.at(20 + number * 40)?;
                return Err(start.error(format!("text {number} goes past the end of the file")));
            }
        }
        Ok((language, Self { bytes, count, text }))
    }

    fn line(&self, number: u32, page: CodePage) -> Option<Line<'_>> {
        // The upper byte of a number says something else, and -1 is no text (K1 0x0041e1a0).
        let place = (number & 0x00ff_ffff) as usize;
        if number == u32::MAX || place >= self.count {
            return None;
        }
        let entry = Entry::at(&Reader::new("TLK", &self.bytes), place).ok()?;
        if entry.flags & Entry::UNUSED != 0 {
            return None;
        }
        let has = |flag| entry.flags & flag != 0;
        let text = if has(Entry::HAS_TEXT) {
            let bytes = &self.bytes[self.text + entry.offset as usize..][..entry.length as usize];
            match std::str::from_utf8(bytes) {
                Ok(text) if text.is_ascii() => text.into(),
                _ => page.decode(bytes).into(),
            }
        } else {
            Cow::default()
        };
        Some(Line {
            text,
            sound: Some(entry.sound).filter(|sound| has(Entry::HAS_SOUND) && !sound.is_empty()),
            seconds: if has(Entry::HAS_LENGTH) { entry.seconds } else { 0.0 },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A talk table with flags, text, sound and length of each entry.
    fn file(language: u32, entries: &[(u32, &[u8], &str, f32)]) -> Vec<u8> {
        let mut file = b"TLK V3.0".to_vec();
        for value in [language, entries.len() as u32, 20 + entries.len() as u32 * 40] {
            file.extend(value.to_le_bytes());
        }
        let mut text: Vec<u8> = Vec::new();
        for (flags, bytes, sound, seconds) in entries {
            file.extend(flags.to_le_bytes());
            file.extend(crate::StoredName::new(sound).expect("short").to_bytes());
            for value in [0, 0, text.len() as u32, bytes.len() as u32, seconds.to_bits()] {
                file.extend(value.to_le_bytes());
            }
            text.extend(*bytes);
        }
        file.extend(text);
        file
    }

    #[test]
    fn flags_say_what_a_line_has() {
        let file = file(
            0,
            &[
                (7, b"Hello.", "NM01AATRAS01000_", 1.5),
                (1, b"Text only", "ignored", 9.0),
                (6, b"ignored", "sound_only", 2.0),
                (7, b"No sound", "", 0.0),
                (0x8007, b"unused", "unused", 3.0),
            ],
        );
        let table = TalkTable::read(file).expect("valid");
        let line = |number| table.line(number, Gender::Male);
        let of = |text: &'static str, sound, seconds| Some(Line { text: text.into(), sound, seconds });
        assert_eq!(line(0), of("Hello.", ResRef::new("nm01aatras01000_"), 1.5));
        assert_eq!(line(1), of("Text only", None, 0.0));
        assert_eq!(line(2), of("", ResRef::new("sound_only"), 2.0));
        assert_eq!(line(3), of("No sound", None, 0.0));
        for number in [4, 5, u32::MAX] {
            assert_eq!(line(number), None, "{number}");
        }
        assert_eq!(table.text(0x0100_0000, Gender::Male), "Hello.", "the upper byte doesn't count");
        assert_eq!(table.text(77, Gender::Male), "");
        assert_eq!((table.len(), table.language()), (5, Language::ENGLISH));
    }

    #[test]
    fn women_get_their_own_words() {
        let common = file(1, &[(1, b"Tu es pr\xeat.", "", 0.0), (1, b"Merci.", "", 0.0), (1, b"Oui.", "", 0.0)]);
        let female = file(1, &[(1, b"Tu es pr\xeate.", "", 0.0), (0, b"", "", 0.0)]);
        let table = TalkTable::read(common).expect("valid").with_female(TalkTable::read(female).expect("valid"));
        let both = |number| (table.text(number, Gender::Male), table.text(number, Gender::Female));
        assert_eq!(both(0), ("Tu es prêt.".into(), "Tu es prête.".into()));
        assert_eq!(both(1), ("Merci.".into(), "".into()), "an entry without text is still an entry");
        assert_eq!(both(2), ("Oui.".into(), "Oui.".into()), "the second file is shorter");
    }

    #[test]
    fn letters_follow_the_language_unless_told_otherwise() {
        let text = |language| TalkTable::read(file(language, &[(1, b"\xc6\xe6\xb3", "", 0.0)])).expect("valid");
        assert_eq!(text(2).text(0, Gender::Male), "Ææ³");
        assert_eq!(text(5).text(0, Gender::Male), "Ććł");
        let mut russian = text(0);
        russian.set_code_page(CodePage::Cyrillic);
        assert_eq!(russian.text(0, Gender::Male), "Жжі");
    }

    #[test]
    fn refuses_cut_off_and_damaged_files() {
        let whole = file(0, &[(7, b"Hello.", "a", 1.0), (7, b"there", "b", 1.0)]);
        for length in 0..whole.len() {
            assert!(TalkTable::read(whole[..length].to_vec()).is_err(), "{length} of {}", whole.len());
        }
        for place in 0..100 {
            for value in [0x7f, 0xff] {
                let mut bytes = whole.clone();
                bytes[place] = value;
                if let Ok(table) = TalkTable::read(bytes) {
                    (0..3).for_each(|number| drop(table.line(number, Gender::Male)));
                }
            }
        }
        let error = TalkTable::read(b"TLK V4.0".to_vec()).expect_err("another version");
        assert_eq!(error.to_string(), "TLK, byte 0: this is not a talk table of version 3.0");
    }
}
