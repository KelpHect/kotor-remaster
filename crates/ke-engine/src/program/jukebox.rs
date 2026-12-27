use ke_formats::ResRef;
use ke_frame::{MusicChange, SoundEvent};
use ke_jobs::Requests;
use ke_ui::Track;

use crate::pace::Pace;

/// The music of the screens: that of the main menu, or what a screen plays in its place.
///
/// The end of a piece isn't heard but counted, so it comes on a computer without speakers, too.
#[derive(Debug, Default)]
pub struct Jukebox {
    /// The music of the main menu, while that is open.
    menu: Option<ResRef>,
    track: Option<Track>,
    /// How long the piece is, in milliseconds. It is read in the background.
    length: Option<Requests<Option<u32>>>,
    /// The same in steps, once it is known.
    steps: Option<u32>,
    /// For how many steps it has been heard.
    heard: u32,
}

impl Jukebox {
    /// The main menu opens or closes.
    pub fn set_menu(&mut self, music: Option<ResRef>, sounds: &mut Vec<SoundEvent>) {
        self.menu = music;
        if self.track.is_none() {
            sounds.push(SoundEvent::Music(MusicChange::Menu(music)));
        }
    }

    /// Goes on for a step with what a screen wants to be heard now. Gives the number of a piece that has just come to its end.
    /// `measure` reads how long one is.
    pub fn play(
        &mut self,
        track: Option<Track>,
        measure: impl FnOnce(ResRef) -> Requests<Option<u32>>,
        pace: Pace,
        sounds: &mut Vec<SoundEvent>,
    ) -> Option<u32> {
        let piece = |track: &Option<Track>| track.as_ref().map(|track| (track.name.clone(), track.number));
        let is_other = piece(&self.track) != piece(&track);
        self.track = track;
        if is_other {
            let name = self.track.as_ref().and_then(|track| ResRef::new(track.name.as_ref()?));
            // The same piece begins anew, which the speakers wouldn't do for its name alone.
            sounds.push(SoundEvent::Music(MusicChange::Menu(None)));
            if let Some(music) = if self.track.is_some() { name } else { self.menu } {
                sounds.push(SoundEvent::Music(MusicChange::Menu(Some(music))));
            }
            (self.length, self.steps, self.heard) = (name.map(measure), None, 0);
            return None;
        }
        self.heard += 1;
        if let Some(length) = self.length.as_mut().and_then(|length| pace.collect(length)) {
            // One that can't be read is over at once.
            (self.steps, self.length) = (Some(length.unwrap_or(0) * 60 / 1000), None);
        }
        if self.heard < self.steps? {
            return None;
        }
        self.heard = 0;
        let track = self.track.as_ref().filter(|track| !track.is_looping)?;
        self.steps = None;
        sounds.push(SoundEvent::Music(MusicChange::Menu(None)));
        Some(track.number)
    }
}

#[cfg(test)]
mod tests {
    use ke_jobs::Background;

    use super::*;

    #[test]
    fn a_piece_takes_the_place_of_the_menus_music_until_it_ends_or_the_screen_closes() {
        let workers = Background::new(1).expect("a thread");
        // Every piece takes six steps.
        let measure = |_| {
            let mut length = workers.requests();
            length.ask(|| Some(100));
            length
        };
        let name = |name: &str| ResRef::new(name).expect("short");
        let menu = |music| SoundEvent::Music(MusicChange::Menu(music));
        let track = |number, is_looping| Some(Track { name: Some("piece".into()), number, is_looping });
        let mut jukebox = Jukebox::default();
        let mut sounds = Vec::new();
        jukebox.set_menu(Some(name("theme")), &mut sounds);
        assert_eq!(jukebox.play(None, measure, Pace::Stepped, &mut sounds), None);
        assert_eq!(std::mem::take(&mut sounds), [menu(Some(name("theme")))]);

        let mut steps = |jukebox: &mut Jukebox, track: Option<Track>, count: u32| -> (Vec<u32>, Vec<SoundEvent>) {
            let ended = (0..count).filter_map(|_| jukebox.play(track.clone(), measure, Pace::Stepped, &mut sounds));
            (ended.collect(), std::mem::take(&mut sounds))
        };
        let begins = vec![menu(None), menu(Some(name("piece")))];
        assert_eq!(steps(&mut jukebox, track(1, false), 6), (vec![], begins.clone()));
        assert_eq!(steps(&mut jukebox, track(1, false), 20), (vec![1], vec![menu(None)]));
        // The same once more. Now the player wants to hear it again and again, and then not any more.
        assert_eq!(steps(&mut jukebox, track(2, false), 4), (vec![], begins));
        assert_eq!(steps(&mut jukebox, track(2, true), 20), (vec![], vec![]));
        assert_eq!(steps(&mut jukebox, track(2, false), 6), (vec![2], vec![menu(None)]));
        let silence = Some(Track::default());
        assert_eq!(steps(&mut jukebox, silence, 9), (vec![], vec![menu(None)]));
        assert_eq!(steps(&mut jukebox, None, 1), (vec![], vec![menu(None), menu(Some(name("theme")))]));
    }
}
