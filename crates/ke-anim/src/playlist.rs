use crate::play::{Course, Layer, MOST_PLAYS, Play};
use crate::skeleton::{ClipId, Skeleton};

/// What plays on a model, kept by the rules of the original (K1 0x00485bd0, K2 0x004e3270).
///
/// It also holds what has ended, for as long as the pose still shows something of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    /// The base, then the overlays, each from old to new.
    plays: Vec<Play>,
}

impl Playlist {
    /// What plays, in the order in which it moves the model.
    pub fn plays(&self) -> &[Play] {
        &self.plays
    }

    /// Starts a clip in the step `play.since`. In the base layer it takes the place of the one before.
    ///
    /// A clip that already plays goes on from where it is, in the new way and on top of its layer.
    pub fn start(&mut self, skeleton: &Skeleton, play: Play) {
        let now = play.since;
        let mut play = play;
        if let Some(place) = self.find(skeleton, play.clip, now) {
            let mut above = self.plays[place + 1..].iter().filter(|above| above.layer == play.layer);
            let on_top = !above.any(|above| Self::goes_on(skeleton, above, now));
            let old = &mut self.plays[place];
            let same = Play { since: old.since, from: old.from, blend: old.blend, weight: old.weight, ..play };
            if on_top && *old == same {
                return;
            }
            let weight =
                if now == old.since { old.weight } else { Course::new(old, skeleton.clip(old.clip)).weight(now) };
            play = Play { from: skeleton.time(old, now), blend: old.blend, weight, ..play };
            old.cut = Some(now);
        }
        if play.layer == Layer::Base {
            let base = self.plays.iter_mut().filter(|old| old.layer == Layer::Base);
            base.for_each(|old| old.cut = Some(old.cut.unwrap_or(now)));
        }
        let place = self.plays.partition_point(|old| old.layer <= play.layer);
        self.plays.insert(place, play);
        self.forget(skeleton, now);
    }

    /// Lets a clip that plays go bit by bit, from the step after `now` on.
    pub fn fade_out(&mut self, skeleton: &Skeleton, clip: ClipId, now: u64) {
        if let Some(place) = self.find(skeleton, clip, now) {
            self.plays[place].fade.get_or_insert(now);
        }
    }

    /// Ends a clip that plays with the step `now`. What only it moved stays as it is.
    pub fn cut(&mut self, skeleton: &Skeleton, clip: ClipId, now: u64) {
        if let Some(place) = self.find(skeleton, clip, now) {
            self.plays[place].cut = Some(now);
        }
    }

    /// The place of a clip that hasn't ended with this step.
    fn find(&self, skeleton: &Skeleton, clip: ClipId, now: u64) -> Option<usize> {
        self.plays.iter().position(|play| play.clip == clip && Self::goes_on(skeleton, play, now))
    }

    fn goes_on(skeleton: &Skeleton, play: &Play, now: u64) -> bool {
        play.cut.is_none() && Course::new(play, skeleton.clip(play.clip)).goes_on(now)
    }

    /// Drops the plays that have ended and of which a later one has covered every trace.
    fn forget(&mut self, skeleton: &Skeleton, now: u64) {
        let courses: Vec<(ClipId, Course)> =
            self.plays.iter().map(|play| (play.clip, Course::new(play, skeleton.clip(play.clip)))).collect();
        let full: Vec<(ClipId, u64)> =
            courses.iter().filter_map(|(clip, course)| Some((*clip, course.last_full(now)?))).collect();
        let mut courses = courses.into_iter();
        self.plays.retain(|_| {
            let Some((clip, course)) = courses.next() else { return true };
            if course.weight(now + 1) > 0.0 {
                return true;
            }
            let Some(last) = course.last_before(now + 1) else { return false };
            !full.iter().any(|(later, step)| *step > last && skeleton.covers(*later, clip))
        });
        while self.plays.len() > MOST_PLAYS {
            let ended = |play: &Play| Course::new(play, skeleton.clip(play.clip)).weight(now + 1) == 0.0;
            let oldest =
                (0..self.plays.len()).min_by_key(|place| (!ended(&self.plays[*place]), self.plays[*place].since));
            self.plays.remove(oldest.unwrap_or(0));
        }
    }
}
