use std::collections::VecDeque;

use ke_frame::MovieView;

/// The movies that are still to be seen, one after the other.
#[derive(Debug, Default)]
pub struct Playlist {
    waiting: VecDeque<String>,
    now: Option<MovieView>,
    /// How many movies have begun so far.
    begun: u32,
}

impl Playlist {
    /// Adds a movie behind the others.
    pub fn add(&mut self, name: &str) {
        self.waiting.push_back(name.to_ascii_lowercase());
        self.go_on();
    }

    /// The movie that is on.
    pub fn now(&self) -> Option<&MovieView> {
        self.now.as_ref()
    }

    /// Goes on with the next movie, if the one with this number is still on.
    pub fn end(&mut self, number: u32) {
        if self.now.as_ref().is_some_and(|movie| movie.number == number) {
            self.now = None;
            self.go_on();
        }
    }

    fn go_on(&mut self) {
        if self.now.is_none()
            && let Some(name) = self.waiting.pop_front()
        {
            self.begun += 1;
            self.now = Some(MovieView { name, number: self.begun });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movies_follow_each_other_and_a_late_end_changes_nothing() {
        let mut playlist = Playlist::default();
        ["LecLogo", "biologo", "biologo"].into_iter().for_each(|name| playlist.add(name));
        let now = |playlist: &Playlist| playlist.now().map(|movie| (movie.name.clone(), movie.number));
        assert_eq!(now(&playlist), Some(("leclogo".into(), 1)));
        playlist.end(1);
        // The player clicked twice before the next picture.
        playlist.end(1);
        assert_eq!(now(&playlist), Some(("biologo".into(), 2)));
        playlist.end(2);
        assert_eq!(now(&playlist), Some(("biologo".into(), 3)), "the same movie again is another one");
        playlist.end(3);
        assert_eq!(now(&playlist), None);
    }
}
