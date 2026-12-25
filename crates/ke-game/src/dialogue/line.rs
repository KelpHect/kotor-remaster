//! What the file of a conversation says about a line: its voice, and how long it stays.

use ke_formats::dlg::{Dlg, DlgNode};
use ke_formats::{Game, ResRef};
use ke_reflect::Reflect;
use ke_script::Text;

use super::words::reading_time;
use crate::content::Content;

/// What a line waits for before the next one comes: bits of `WaitFlags` (K1 0x004cd2d0).
pub(super) mod waits {
    /// A camera that a clip moves.
    pub const CAMERA: u32 = 1;
    /// The voice.
    pub const VOICE: u32 = 2;
    /// What the actors do.
    pub const ACTORS: u32 = 4;
    /// The colour that comes over the picture or leaves it.
    pub const FADE: u32 = 8;
    /// The time that the line names itself.
    pub const TIME: u32 = 0x10;
}

/// How long a line stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pace {
    /// What has to be over: bits of [`waits`].
    pub waits: u32,
    /// The least time in milliseconds.
    pub millis: u64,
}

/// Whether a line is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Voice {
    /// The file names no recording.
    None,
    /// It names one that isn't there.
    Missing,
    Recorded,
}

/// How long something stays that somebody says (K1 0x0059f5f0, 0x005a4010).
pub(super) fn pace_of_entry(file: &Dlg, line: &DlgNode, voice: Voice, words: &Text) -> Pace {
    let waits = waits_of(line, voice);
    let seconds = match (line.delay, voice) {
        (Some(seconds), _) => seconds,
        (None, Voice::Recorded) => file.entry_delay,
        // Only in cutscenes the next line follows at once.
        (None, _) if file.is_animated_cutscene || voice == Voice::None && waits != 0 => 0,
        (None, _) => reading_time(words),
    };
    // Outside of cutscenes every line is there for a hundredth of a second.
    let least = if file.is_animated_cutscene { 0 } else { 9 };
    Pace { waits, millis: least.max(u64::from(seconds) * 1000) }
}

/// How long it takes until the next line comes after a reply without words, which nobody chooses (K1 0x005a03c0). Its own
/// recording is never heard, but it can wait for that of the line before.
pub(super) fn pace_of_reply(file: &Dlg, reply: &DlgNode, voice: Voice) -> Pace {
    let waits = waits_of(reply, voice);
    let seconds = if waits & waits::VOICE == 0 { 0 } else { reply.delay.unwrap_or(file.entry_delay) };
    Pace { waits: if file.is_animated_cutscene { 0 } else { waits }, millis: u64::from(seconds) * 1000 }
}

fn waits_of(line: &DlgNode, voice: Voice) -> u32 {
    match (line.delay, voice, line.wait_flags) {
        (Some(_), _, flags) => flags | waits::TIME,
        (None, Voice::Missing | Voice::Recorded, 0) => waits::VOICE,
        (None, _, flags) => flags,
    }
}

/// The recording that a line names.
///
/// K1 takes the sound first and then the voice (K1 0x0059f5f0). K2 knows only the voice, and lets aliens without their own
/// say one of three recordings that fit their mood: `take` says which (K2 0x006c67e0, 0x006cc140).
pub(super) fn voice_of(content: &Content, file: &Dlg, line: &DlgNode, take: u8) -> Option<ResRef> {
    let own = |name: ResRef| (!name.is_empty()).then_some(name);
    if content.game() == Game::K1 {
        return own(line.sound).or_else(|| own(line.voice));
    }
    let race = match line.alien_voice {
        ..=0 if line.speaker.is_empty() => file.alien_voice,
        race => race,
    };
    let alien = || {
        let (moods, voices) = (content.table("emotion")?, content.table("alienvo")?);
        let mood = moods.text(usize::try_from(line.emotion).ok()?, moods.column("label"))?;
        let name = voices.text(usize::try_from(race).ok().filter(|race| *race > 0)?, voices.column(mood))?;
        ResRef::new(&format!("{name}{take}"))
    };
    alien().or_else(|| own(line.voice))
}

/// A walk through a table of 19 places, which gives a conversation its cameras and voices.
///
/// It looks like chance, but depends on nothing but the name of the conversation and how many lines were there before
/// (K1 0x0059f220, K2 0x006cf910).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "DialogueWalk")]
pub(super) struct Walk {
    at: u8,
    stride: u8,
    is_forward: bool,
}

impl Walk {
    /// How many places there are.
    pub const PLACES: usize = 19;

    pub fn new(game: Game, conversation: ResRef) -> Self {
        let power = |place: usize| match game {
            // The two compilers turn numbers that are too large into whole ones in different ways.
            Game::K1 => 10_u64.pow(place as u32) as u32,
            Game::K2 => 10_u32.checked_pow(place as u32).filter(|power| *power < 1 << 31).unwrap_or(1 << 31),
        };
        let letters = conversation.as_str().bytes().enumerate();
        let sum = letters.fold(0_u32, |sum, (place, letter)| {
            sum.wrapping_add(u32::from(letter).wrapping_mul(power(place).wrapping_add(1)))
        });
        Self { at: (sum % 19) as u8, stride: (sum % 5 + 1) as u8, is_forward: sum % 2 != 0 }
    }

    /// The next place. After the last one it goes on at the first, and the other way round, without counting on.
    pub fn next(&mut self) -> usize {
        let (at, last) = (self.at, Self::PLACES as u8 - 1);
        self.at = if self.is_forward {
            Some(at + self.stride).filter(|next| *next <= last).unwrap_or(0)
        } else {
            at.checked_sub(self.stride).unwrap_or(last)
        };
        at.into()
    }
}

/// Which recording of an alien comes next (K2 0x006cfc70).
pub(super) const TAKES: [u8; Walk::PLACES] = [1, 1, 2, 3, 1, 2, 1, 2, 2, 3, 3, 3, 1, 3, 2, 1, 3, 2, 2];
