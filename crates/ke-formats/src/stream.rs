use crate::{Game, ResRef};

/// Sounds that the games stream from loose files, each kind from a folder of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    /// Background music.
    Music,
    /// Spoken lines.
    Voice,
    /// Long effects and background noise.
    Effect,
}

impl Stream {
    /// The folder under which all sounds of the kind lie.
    pub(crate) fn top_folder(self, game: Game) -> &'static str {
        match (self, game) {
            (Self::Music, _) => "streammusic",
            (Self::Effect, _) => "streamsounds",
            (Self::Voice, Game::K1) => "streamwaves",
            (Self::Voice, Game::K2) => "streamvoice",
        }
    }

    /// The folder that holds the sound `name` (K1 0x005dca30, K2 0x0070c0c0).
    pub(crate) fn folder(self, game: Game, name: ResRef) -> String {
        let (top, name) = (self.top_folder(game), name.as_str());
        match (self, game) {
            (Self::Music | Self::Effect, _) => top.into(),
            (Self::Voice, Game::K1) => match name.as_bytes() {
                // nm01aatras02000_ lies in m01aa/tras02.
                [b'n', second, ..] if name.len() == 16 && *second != b'_' => {
                    format!("{top}/{}/{}", &name[1..6], &name[6..12])
                }
                _ => top.into(),
            },
            (Self::Voice, Game::K2) => match name.split_at_checked(3) {
                // 001intro002 lies in 001/intro.
                Some((place, rest)) if rest.len() >= 3 && is_place(place) => {
                    format!("{top}/{place}/{}", &rest[..rest.len() - 3])
                }
                _ => top.into(),
            },
        }
    }
}

/// Whether a voice of K2 begins with the number of an area or one of the two other groups.
fn is_place(start: &str) -> bool {
    let digits = start.bytes().take_while(u8::is_ascii_digit).count();
    matches!(start, "gbl" | "avo" | "000") || start[..digits].bytes().any(|digit| digit != b'0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_lie_in_folders_by_place_and_speaker() {
        let folder = |game, name| Stream::Voice.folder(game, ResRef::new(name).expect("short"));
        assert_eq!(folder(Game::K1, "NM01AATRAS02000_"), "streamwaves/m01aa/tras02");
        assert_eq!(folder(Game::K1, "n_womana_atk1"), "streamwaves");
        assert_eq!(folder(Game::K1, "n_sixteen_letter"), "streamwaves");
        assert_eq!(folder(Game::K1, "p_bastila_atk1"), "streamwaves");
        assert_eq!(folder(Game::K2, "001intro002"), "streamvoice/001/intro");
        assert_eq!(folder(Game::K2, "gblkreia017"), "streamvoice/gbl/kreia");
        assert_eq!(folder(Game::K2, "000handmaiden001"), "streamvoice/000/handmaiden");
        assert_eq!(folder(Game::K2, "00xabc001"), "streamvoice", "not a number above zero");
        assert_eq!(folder(Game::K2, "p_kreia_atk1"), "streamvoice");
        assert_eq!(folder(Game::K2, "101"), "streamvoice");
    }
}
