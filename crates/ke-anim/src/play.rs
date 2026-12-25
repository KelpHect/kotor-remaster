use ke_formats::Lip;
use ke_formats::model::{Animation, Event};

use crate::skeleton::{ClipId, Skeleton};

/// The steps of the game in a second. What plays is timed in them.
pub const STEPS_PER_SECOND: u16 = 60;

/// The most plays that move a model. More than a few at a time are rare, and the traces of older ones can't be seen.
pub(crate) const MOST_PLAYS: usize = 15;

/// A clip that plays on a model.
///
/// It moves only nodes and properties that it has keys for. The others stay as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// The clip.
    pub clip: ClipId,
    /// The step of the game in which it starts. The next one is the first in which it moves the model.
    pub since: u64,
    /// The moment of the clip it starts at, in seconds: its length when it plays backwards.
    pub from: f32,
    /// How fast it plays: 1 is as it was made, below 0 is backwards.
    pub speed: f32,
    /// Whether it starts again at its end. If not, the model then stays as it is until something else moves it.
    pub looping: bool,
    /// How many seconds it takes to win the model over from what moved it before. 0 is at once.
    pub blend: f32,
    /// How far it has come with that at its start, from 0 to 1. More than 0 when it goes on in another way.
    pub weight: f32,
    /// Which other clips it takes the place of.
    pub layer: Layer,
    /// From the step after this one it lets go of the model bit by bit, in as much time as it took to win it over.
    pub fade: Option<u64>,
    /// The last step in which it moves the model.
    pub cut: Option<u64>,
}

/// Which clips a clip takes the place of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    /// Of all others of this layer. Such clips move the whole body.
    Base,
    /// Of none. It plays on top of the base and of older overlays: talking, being hit.
    Overlay,
}

/// A spoken line. It moves the mouth by the keys of the clip `talk`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speech<'a> {
    /// The mouth shapes of the line.
    pub lip: &'a Lip,
    /// The step of the game in which the voice starts.
    pub since: u64,
}

impl Play {
    pub(crate) fn new(clip: ClipId, animation: &Animation, since: u64) -> Self {
        let blend = animation.transition;
        Self {
            clip,
            since,
            from: 0.0,
            speed: 1.0,
            looping: false,
            blend,
            weight: 0.0,
            layer: Layer::Base,
            fade: None,
            cut: None,
        }
    }
}

impl Skeleton {
    /// The moment of its clip a play has reached in a step of the game, in seconds.
    pub fn time(&self, play: &Play, step: u64) -> f32 {
        Course::new(play, self.clip(play.clip)).time(step.saturating_sub(play.since) as f64)
    }

    /// The first step in which a play has reached the end of its clip. A loop never does, unless it was told to stop.
    pub fn end(&self, play: &Play) -> Option<u64> {
        let course = Course::new(play, self.clip(play.clip));
        (course.falls != u64::MAX).then(|| play.since.saturating_add(course.falls))
    }

    /// What happens in a play during one step of the game, such as a foot touching the ground: the events after the time
    /// of the step before, up to that of this one (K1 0x004826b0, K2 0x004dd380).
    pub fn events(&self, play: &Play, step: u64) -> impl Iterator<Item = &Event> {
        let clip = self.clip(play.clip);
        let course = Course::new(play, clip);
        let steps = step.saturating_sub(play.since);
        let playing = steps > 0 && steps < course.over;
        let before = match (steps, play.speed < 0.0) {
            // The end where it starts belongs to the first step.
            (1, false) if play.from <= 0.0 => -1.0,
            (1, true) if play.from >= clip.length => f32::INFINITY,
            _ => course.time(steps.saturating_sub(1) as f64),
        };
        let now = course.time(steps as f64);
        // A loop that starts again has two parts: up to its end, and from its start.
        let parts = if (now < before) == (play.speed < 0.0) || now == before {
            [Some((before, now)), None]
        } else if play.speed < 0.0 {
            [Some((before, -1.0)), Some((f32::INFINITY, now))]
        } else {
            [Some((before, f32::INFINITY)), Some((-1.0, now))]
        };
        parts.into_iter().flatten().filter(move |_| playing).flat_map(move |(from, to)| {
            let count = clip.events.len();
            let in_order = move |place| if play.speed < 0.0 { count - 1 - place } else { place };
            (0..count).map(move |place| &clip.events[in_order(place)]).filter(move |event| {
                if from <= to { from < event.time && event.time <= to } else { to <= event.time && event.time < from }
            })
        })
    }
}

/// What rounding may add to a time, in seconds. It must not decide in which step a clip ends.
const ROUNDING: f64 = 1e-6;

/// How the time and the weight of a play change, by the steps since its start (K1 0x00486670, K2 0x004e1d40).
///
/// The weight is the share by which it moves the model towards its own pose in every step.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Course {
    pub(crate) since: u64,
    from: f64,
    /// Seconds of the clip that go by in a step.
    pace: f64,
    length: f64,
    /// For how many steps it starts again at its end.
    loops: f64,
    /// Its weight at the start, and the steps it takes from none to full.
    start: f32,
    rise: f32,
    /// The first step in which it loses weight.
    falls: u64,
    /// Its weight before that.
    top: f32,
    /// The steps it would take from full weight to none.
    fall: f32,
    /// The first step in which it does nothing any more.
    pub(crate) over: u64,
}

impl Course {
    pub(crate) fn new(play: &Play, clip: &Animation) -> Self {
        let fade = play.fade.map(|step| step.saturating_sub(play.since));
        let rise = play.blend.max(0.0) * f32::from(STEPS_PER_SECOND);
        let mut course = Self {
            since: play.since,
            from: play.from.into(),
            pace: f64::from(play.speed) / f64::from(STEPS_PER_SECOND),
            length: clip.length.max(0.0).into(),
            loops: if play.looping { fade.map_or(f64::INFINITY, |fade| fade as f64) } else { 0.0 },
            start: play.weight,
            rise,
            falls: u64::MAX,
            top: 1.0,
            fall: rise,
            over: u64::MAX,
        };
        let end = if play.looping { u64::MAX } else { course.end() };
        course.falls_from(fade.map_or(end, |fade| end.min(fade.saturating_add(1))));
        if let Some(cut) = play.cut {
            course.over = course.over.min(cut.saturating_sub(play.since).saturating_add(1));
        }
        course
    }

    /// A line has the mouth to itself while it lasts, and lets go of it in half a second.
    pub(crate) fn of_speech(speech: &Speech<'_>, talk: &Animation) -> Self {
        let play = Play::new(ClipId::default(), talk, speech.since);
        let mut course = Self { length: speech.lip.length.max(0.0).into(), ..Self::new(&play, talk) };
        course.fall = f32::from(STEPS_PER_SECOND) * 0.5;
        course.falls_from(course.end());
        course.rise = 0.0;
        course
    }

    /// The first step in which the time has passed the end of the clip.
    fn end(&self) -> u64 {
        let left = if self.pace < 0.0 { self.from } else { self.length - self.from };
        // A speed of 0 never gets there: the division gives infinity, which becomes the largest number.
        (((left + ROUNDING) / self.pace.abs()).floor() as u64).saturating_add(1)
    }

    /// In each step of its fall the original takes two parts of the weight away, ends when nothing is left, and else gives
    /// one back. So it could end when there are two parts left or one. At 60 frames a second its float sums come to one for
    /// the usual 0.25 and 0.5 seconds.
    fn falls_from(&mut self, step: u64) {
        self.falls = step;
        self.top = self.risen(step - 1);
        let steps = if self.fall > 0.0 { (self.top * self.fall - 1.999).ceil().max(0.0) as u64 } else { 1 };
        self.over = step.saturating_add(steps);
    }

    fn risen(&self, steps: u64) -> f32 {
        if self.rise > 0.0 { (self.start + steps as f32 / self.rise).min(1.0) } else { 1.0 }
    }

    /// The weight in a step of the game, 0 when it does nothing.
    pub(crate) fn weight(&self, step: u64) -> f32 {
        let steps = step.saturating_sub(self.since);
        if steps == 0 || steps >= self.over {
            0.0
        } else if steps < self.falls {
            self.risen(steps)
        } else if self.fall > 0.0 {
            self.top - (steps - self.falls + 1) as f32 / self.fall
        } else {
            1.0
        }
    }

    /// Whether it hasn't ended with this step.
    pub(crate) fn goes_on(&self, step: u64) -> bool {
        let steps = step.saturating_sub(self.since);
        steps < if self.fall > 0.0 { self.over } else { self.falls }
    }

    /// Whether nothing of what was before is left from this step to the next.
    pub(crate) fn holds(&self, step: u64) -> bool {
        // Without a blend it begins right after the step in which it starts.
        self.weight(step + 1) >= 1.0 && (self.weight(step) >= 1.0 || self.rise <= 0.0)
    }

    /// The last step up to this one in which nothing of what was before was left.
    pub(crate) fn last_full(&self, step: u64) -> Option<u64> {
        let last = step.min(self.since.saturating_add(self.falls.min(self.over) - 1));
        (last > self.since && self.weight(last) >= 1.0).then_some(last)
    }

    /// The last step before this one in which it does something.
    pub(crate) fn last_before(&self, step: u64) -> Option<u64> {
        let last = step.saturating_sub(1).min(self.since.saturating_add(self.over - 1));
        (last > self.since).then_some(last)
    }

    /// The moment of the clip in seconds after some steps, which need not be whole ones.
    pub(crate) fn time(&self, steps: f64) -> f32 {
        let looped = steps.min(self.loops);
        let mut time = self.from + looped * self.pace;
        if self.loops > 0.0 && self.length > 0.0 {
            let rounds = if time < 0.0 {
                ((time + ROUNDING) / self.length).floor()
            } else {
                ((time - ROUNDING) / self.length).ceil() - 1.0
            };
            // The first moments of the first round count as none.
            time -= if time < 0.0 { rounds.min(0.0) } else { rounds.max(0.0) } * self.length;
        }
        (time + (steps - looped) * self.pace).clamp(0.0, self.length) as f32
    }
}
