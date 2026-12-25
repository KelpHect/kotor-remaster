use ke_formats::ResRef;
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup, SoundId, SoundMode};
use ke_ui::Hum;

/// What may be heard at the moment, and what a screen hums. It tells the speakers only what changes.
#[derive(Debug, Default)]
pub struct Hearing {
    mode: SoundMode,
    /// What the game wants, for when nothing covers it.
    wish: SoundMode,
    hum: Option<Hum>,
}

/// The number of the hum, which no object has.
const HUM: SoundId = SoundId { owner: ObjectId::INVALID, slot: u32::MAX };

impl Hearing {
    /// Takes in the sounds of a step of the game. What may be heard isn't for the game alone to say.
    pub fn take_in(&mut self, events: &[SoundEvent], sounds: &mut Vec<SoundEvent>) {
        for event in events {
            match event {
                SoundEvent::Mode(mode) => self.wish = *mode,
                other => sounds.push(other.clone()),
            }
        }
    }

    /// Lets everything be heard that the game wants. `covers` goes first, when there is a reason for it.
    pub fn set_mode(&mut self, covers: Option<SoundMode>, sounds: &mut Vec<SoundEvent>) {
        let mode = covers.unwrap_or(self.wish);
        if self.mode != mode {
            self.mode = mode;
            sounds.push(SoundEvent::Mode(mode));
        }
    }

    pub fn set_hum(&mut self, hum: Option<Hum>, sounds: &mut Vec<SoundEvent>) {
        if self.hum == hum {
            return;
        }
        if self.hum.is_some() {
            sounds.push(SoundEvent::Stop(HUM));
        }
        if let Some((name, volume)) = hum.and_then(|hum| Some((ResRef::new(hum.sound)?, hum.volume))) {
            let group = SoundGroup::Interface;
            let sound = Sound { name, group, place: None, volume, reach: None, variance: None };
            sounds.push(SoundEvent::Start(HUM, sound));
        }
        self.hum = hum;
    }

    /// The game is over, and what it wanted.
    pub fn forget_game(&mut self) {
        self.wish = SoundMode::default();
    }
}
