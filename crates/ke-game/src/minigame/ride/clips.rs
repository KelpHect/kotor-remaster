//! What plays on a model of a race or a turret.
//!
//! Much of these games hangs on clips. A bullet leaves the gun at a mark of its clip, a wreck is gone when its last clip is
//! over, and the end of the track is the end of a round. So the list of clips works as in the original (K1 0x00485bd0,
//! 0x00486670).

use ke_formats::ResRef;
use ke_formats::model::Animation;
use ke_reflect::Reflect;

use super::rig::Rig;
use crate::animation::Play;
use crate::clock::Clock;

/// The seconds of a step.
pub(super) const STEP: f32 = 1.0 / Clock::STEPS_PER_SECOND as f32;

/// How a clip is to play. By itself it starts again at its end, in place of what plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct How {
    /// It plays once.
    pub once: bool,
    /// It has the model to itself at once.
    pub at_once: bool,
    /// It tells when a round is over.
    pub tells_rounds: bool,
    /// It plays on top of the others.
    pub on_top: bool,
    /// It goes on at the moment that the clip before it has reached.
    pub in_step: bool,
    /// It waits until the clip that plays once is over.
    pub queued: bool,
}

/// Something that happens in a clip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Cue {
    /// A round is over.
    Round,
    /// The clip has a mark with this name here.
    Mark(Box<str>),
}

/// The clips of a model.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameClips")]
pub struct Clips {
    /// What plays, the newest first: those on top, then the others.
    runs: Vec<Run>,
    /// What has ended and still shows, because nothing else has moved the same nodes since.
    ended: Vec<Ended>,
    /// The step in which they moved the model last.
    step: u64,
}

/// A clip that has ended.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameEnded")]
struct Ended {
    /// Its number in the [`Rig`].
    clip: u32,
    play: Play,
}

/// A clip that plays.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameRun")]
struct Run {
    /// Its number in the [`Rig`].
    clip: u32,
    name: ResRef,
    /// The moment it has reached, in seconds.
    time: f32,
    speed: f32,
    length: f32,
    /// The seconds in which it wins the model over, and how far it has come with that.
    blend: f32,
    weight: f32,
    once: bool,
    tells_rounds: bool,
    on_top: bool,
    queued: bool,
    /// It has let go of the model and is gone in the next step.
    is_over: bool,
    /// The step in which it began, and where it was then. The picture works out the rest.
    since: u64,
    from: f32,
    risen: f32,
}

/// New clips start just before their first moment, so that a mark at 0 counts.
const BEFORE: f32 = -1e-7;

impl Clips {
    /// No clips, in a step.
    pub(super) fn new(step: u64) -> Self {
        Self { step, ..Self::default() }
    }

    /// Plays a clip. Whether the model has it.
    pub(super) fn start(&mut self, rig: &Rig, clip: &str, speed: f32, how: How) -> bool {
        let run = match self.find(clip).map(|place| self.runs.remove(place)) {
            Some(run) => Some(run.changed(speed, how, self.step)),
            None => Run::new(rig, clip, speed, how, self.step),
        };
        let Some(run) = run else { return false };
        let is_before = |other: &&Run| other.on_top || other.queued && !how.queued;
        let place = if how.on_top { 0 } else { self.runs.iter().take_while(is_before).count() };
        self.runs.insert(place, run);
        if how.in_step && self.runs.len() > place + 1 {
            let time = self.runs[place + 1].time;
            let run = &mut self.runs[place];
            (run.time, run.from, run.since, run.risen) = (time, time, self.step, run.weight);
        } else if !how.on_top && !how.queued {
            while self.runs.len() > place + 1 {
                let run = self.runs.remove(place + 1);
                self.put_away(rig, run);
            }
        }
        true
    }

    /// Ends a clip.
    pub(super) fn stop(&mut self, rig: &Rig, clip: &str) {
        if let Some(place) = self.find(clip) {
            let run = self.runs.remove(place);
            self.put_away(rig, run);
        }
    }

    /// Ends all clips.
    pub(super) fn clear(&mut self, rig: &Rig) {
        for run in std::mem::take(&mut self.runs).into_iter().rev() {
            self.put_away(rig, run);
        }
    }

    /// Lets a step go by. What came in this step begins with the next one. `apply` gets every clip that moves the model with
    /// the moment that it has reached and the share by which it moves the nodes towards its own, in the order in which the
    /// original does that (K1 0x00483330).
    pub(super) fn advance(&mut self, rig: &Rig, now: u64, cues: &mut Vec<Cue>, mut apply: impl FnMut(u32, f32, f32)) {
        if now <= self.step {
            return;
        }
        if let Some(oldest) = self.runs.last_mut().filter(|run| run.queued) {
            oldest.begin(self.step);
        }
        let mut place = self.runs.len();
        while place > 0 {
            place -= 1;
            let run = &mut self.runs[place];
            if run.queued {
                continue;
            }
            let before = run.time;
            run.time += STEP * run.speed;
            if run.once {
                if run.is_over {
                    let run = self.runs.remove(place);
                    self.put_away(rig, run);
                    continue;
                }
                let end = run.time.clamp(0.0, run.length);
                if end != run.time {
                    run.time = end;
                    run.let_go();
                    let next = place.checked_sub(1).map(|next| &mut self.runs[next]);
                    if let Some(next) = next.filter(|next| next.queued) {
                        next.begin(self.step);
                    }
                }
            } else if run.go_round() && run.tells_rounds {
                cues.push(Cue::Round);
            }
            let run = &mut self.runs[place];
            let is_full = run.win_over();
            let is_alone = is_full && !run.on_top;
            if let Some(clip) = rig.clip(run.clip) {
                if !clip.events.is_empty() {
                    marks(clip, before, run.time, run.speed, cues);
                }
                if run.weight > 0.0 {
                    apply(run.clip, run.time, run.weight);
                }
            }
            if is_full {
                let clip = run.clip;
                self.ended.retain(|ended| !rig.covers(clip, ended.clip));
            }
            if is_alone {
                self.runs.truncate(place + 1);
            }
        }
        self.step = now;
    }

    /// Holds everything as it is for a step.
    pub(super) fn hold(&mut self, now: u64) {
        let steps = now.saturating_sub(self.step);
        self.runs.iter_mut().for_each(|run| run.since += steps);
        for Ended { play, .. } in &mut self.ended {
            play.since += steps;
            play.cut = play.cut.map(|cut| cut + steps);
        }
        self.step = now;
    }

    /// Whether a clip plays.
    pub(super) fn has(&self, clip: &str) -> bool {
        self.find(clip).is_some()
    }

    /// Whether they have come in this step and haven't moved anything yet.
    pub(super) fn are_new(&self, now: u64) -> bool {
        now <= self.step
    }

    /// The clip that moves the whole model, and the moment that it has reached: the newest that isn't on top of others, or
    /// else the last one that has ended.
    pub(super) fn main(&self) -> Option<(u32, f32)> {
        let run = self.runs.iter().find(|run| !run.queued && !run.on_top).map(|run| (run.clip, run.time));
        run.or_else(|| {
            let last = self.ended.iter().rfind(|ended| !ended.play.overlay)?;
            Some((last.clip, last.play.time(last.play.cut.unwrap_or(self.step))))
        })
    }

    /// What the picture shows, in the order in which it moves the model: the clips in place of each other, then those on
    /// top, each from old to new. The clocks of a race leave every digit that they have shown on top of the older ones, so
    /// what lies under another one is left out.
    pub(super) fn plays(&self, rig: &Rig) -> Vec<Play> {
        let mut plays: Vec<Play> = Vec::new();
        let mut on_top: Vec<u32> = Vec::new();
        for run in self.runs.iter().filter(|run| !run.queued) {
            if !on_top.iter().any(|other| rig.covers(*other, run.clip)) {
                plays.push(run.play(None));
            }
            if run.on_top && run.weight >= 1.0 {
                on_top.push(run.clip);
            }
        }
        plays.extend(self.ended.iter().rev().map(|ended| ended.play));
        plays.reverse();
        plays.sort_by_key(|play| play.overlay);
        plays
    }

    fn find(&self, clip: &str) -> Option<usize> {
        self.runs.iter().rposition(|run| run.name.as_str().eq_ignore_ascii_case(clip))
    }

    /// Keeps a clip that has ended for as long as something of it can be seen.
    fn put_away(&mut self, rig: &Rig, run: Run) {
        /// How many clips can move a model at once. Older ones than that can't be seen.
        const MOST: usize = 15;
        let has_moved = !run.queued && run.since < self.step;
        let is_covered = |other: &Run| !other.queued && other.weight >= 1.0 && rig.covers(other.clip, run.clip);
        if !has_moved || self.runs.iter().any(is_covered) {
            return;
        }
        self.ended.retain(|other| other.clip != run.clip);
        self.ended.push(Ended { clip: run.clip, play: run.play(Some(self.step)) });
        let most = MOST.saturating_sub(self.runs.len() + 1);
        self.ended.drain(..self.ended.len().saturating_sub(most));
    }
}

/// Tells of the marks after one moment up to another. A clip that has started again has two parts.
fn marks(clip: &Animation, before: f32, now: f32, speed: f32, cues: &mut Vec<Cue>) {
    let mut tell = |from: f32, to: f32| {
        let marks = clip.events.iter().filter(|mark| from < mark.time && mark.time <= to);
        cues.extend(marks.map(|mark| Cue::Mark(mark.name.clone())));
    };
    if before <= now {
        tell(before, now);
    } else if speed > 0.0 {
        tell(before, f32::INFINITY);
        tell(f32::NEG_INFINITY, now);
    }
}

impl Run {
    /// A clip that hasn't moved the model yet.
    fn new(rig: &Rig, clip: &str, speed: f32, how: How, step: u64) -> Option<Self> {
        let number = rig.find(clip)?;
        let clip = rig.clip(number)?;
        let time = if speed > 0.0 {
            BEFORE
        } else if speed < 0.0 {
            clip.length - BEFORE
        } else {
            0.0
        };
        let (blend, weight) = if how.at_once { (0.0, 1.0) } else { (clip.transition.max(0.0), 0.0) };
        Some(Self {
            clip: number,
            name: ResRef::new(&clip.name)?,
            time,
            speed,
            length: clip.length,
            blend,
            weight,
            once: how.once,
            tells_rounds: how.tells_rounds,
            on_top: how.on_top,
            queued: how.queued,
            is_over: false,
            since: step,
            from: time.clamp(0.0, clip.length),
            risen: weight,
        })
    }

    /// The same clip from where it is, but played another way.
    fn changed(self, speed: f32, how: How, step: u64) -> Self {
        let goes_on = !self.queued && !self.is_over && self.on_top == how.on_top;
        let mut run = Self {
            speed,
            once: how.once,
            tells_rounds: how.tells_rounds,
            on_top: how.on_top,
            queued: how.queued,
            is_over: false,
            ..self
        };
        if !goes_on {
            run.begin_at(step);
        } else if speed != self.speed {
            run.from = run.time - (step - run.since) as f32 * STEP * speed;
        }
        run
    }

    fn begin_at(&mut self, step: u64) {
        (self.since, self.from, self.risen) = (step, self.time.clamp(0.0, self.length), self.weight);
    }

    /// Lets it play after it has waited.
    fn begin(&mut self, step: u64) {
        self.queued = false;
        self.begin_at(step);
    }

    /// Starts again at the end. Whether it did.
    fn go_round(&mut self) -> bool {
        let end = if self.speed > 0.0 && self.time > self.length {
            -self.length
        } else if self.speed <= 0.0 && self.time < 0.0 {
            self.length
        } else {
            return false;
        };
        self.time = (self.time + end).clamp(0.0, self.length);
        true
    }

    /// Loses weight at its end, twice as fast as it won it. It wins half of that back in the same step.
    fn let_go(&mut self) {
        self.weight -= if self.blend > 0.0 { 2.0 * STEP / self.blend } else { 2.0 };
        if self.weight <= 0.0 {
            self.is_over = true;
            self.weight = if self.blend > 0.0 { 0.0 } else { 1.0 };
        }
    }

    /// Wins the model over a bit more. Whether it has come to its full weight with this step.
    fn win_over(&mut self) -> bool {
        if self.is_over || self.weight >= 1.0 {
            return false;
        }
        self.weight += if self.blend > 0.0 { STEP / self.blend } else { 1.0 };
        let is_full = self.weight >= 1.0;
        self.weight = self.weight.min(1.0);
        is_full
    }

    fn play(&self, cut: Option<u64>) -> Play {
        Play {
            clip: self.name,
            since: self.since,
            from: self.from,
            speed: self.speed,
            looping: !self.once,
            overlay: self.on_top,
            blend: self.blend,
            weight: self.risen,
            fade: None,
            cut,
            length: self.length,
            has_events: false,
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/common/figure.rs"]
mod figure;

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use ke_formats::model::Property;
    use ke_math::Vec3;

    use super::figure::Figure;
    use super::*;

    const ONCE: How =
        How { once: true, at_once: false, tells_rounds: false, on_top: false, in_step: false, queued: false };

    /// A model with its clips, and how far they have moved its first node after the root.
    struct Model {
        rig: Rig,
        clips: Clips,
        way: Vec3,
    }

    impl Model {
        fn new(figure: Figure) -> Self {
            Self { rig: Rig::new(vec![figure.model()]), clips: Clips::new(0), way: Vec3::ZERO }
        }

        /// A track that is 100 metres long and takes 2 seconds, with a mark in its middle.
        fn track() -> Self {
            let track = Figure::new("track").node("modelhook", Vec3::ZERO);
            let track = track.clip("track", 2.0, &[(1.0, "custom_Half")]).moving("modelhook", Vec3::Y * 100.0);
            Self::new(track.clip("rest", 0.5, &[]))
        }

        fn start(&mut self, clip: &str, speed: f32, how: How) -> bool {
            self.clips.start(&self.rig, clip, speed, how)
        }

        /// Lets some steps go by. What was told, with the step in which it was.
        fn run(&mut self, steps: RangeInclusive<u64>) -> Vec<(u64, Cue)> {
            let Self { rig, clips, way } = self;
            let mut told = Vec::new();
            for step in steps {
                let mut cues = Vec::new();
                clips.advance(rig, step, &mut cues, |clip, time, weight| {
                    let goal = rig.value(clip, 1, Property::POSITION, time);
                    *way = goal.map_or(*way, |goal| way.lerp(goal, weight));
                });
                told.extend(cues.into_iter().map(|cue| (step, cue)));
            }
            told
        }

        /// The clips that the picture shows.
        fn shown(&self) -> Vec<String> {
            self.clips.plays(&self.rig).iter().map(|play| play.clip.to_string()).collect()
        }

        /// The node is so many metres away from its place at rest, and the picture shows the same.
        fn is_at(&self, metres: f32) {
            assert!((self.way.y - metres).abs() < 0.01, "{} instead of {metres}", self.way.y);
            let plays = self.clips.plays(&self.rig);
            let mut places = plays.iter().filter_map(|play| {
                let clip = self.rig.find(play.clip.as_str())?;
                self.rig.value(clip, 1, Property::POSITION, play.time(play.cut.unwrap_or(self.clips.step)))
            });
            let shown: Vec3 = places.next_back().expect("something moves it");
            assert!((shown.y - metres).abs() < 0.01, "the picture has it at {} instead of {metres}", shown.y);
        }
    }

    #[test]
    fn a_clip_tells_its_marks_and_its_rounds() {
        let mut track = Model::track();
        assert!(track.start("TRACK", 1.0, How { tells_rounds: true, ..How::default() }));
        let mark = Cue::Mark("custom_Half".into());
        // A clip starts just before its first moment, so everything comes a step late.
        let expected = [(61, mark.clone()), (121, Cue::Round), (181, mark), (241, Cue::Round)];
        assert_eq!(track.run(1..=250), expected);
        assert!(!track.start("nothing", 1.0, How::default()));
    }

    #[test]
    fn what_has_ended_stays_until_something_else_moves_it() {
        let mut track = Model::track();
        track.start("track", 1.0, ONCE);
        track.run(1..=60);
        track.is_at(50.0);
        track.run(61..=200);
        assert!(!track.clips.has("track"));
        track.is_at(100.0);
        assert_eq!(track.shown(), ["track"]);
        // A clip that moves nothing changes nothing.
        track.start("rest", 1.0, How::default());
        track.run(201..=210);
        track.is_at(100.0);
        assert_eq!(track.shown(), ["track", "rest"]);
    }

    #[test]
    fn a_change_of_the_speed_leaves_the_place() {
        let mut track = Model::track();
        track.start("track", 1.0, ONCE);
        let mut expected = 0.0;
        for step in 1..=80_u64 {
            // The way that the scripts of a race take: a bit faster in every step.
            let speed = 1.0 + step as f32 * 0.01;
            track.start("track", speed, How { in_step: true, ..ONCE });
            track.run(step..=step);
            expected += speed * STEP * 50.0;
            track.is_at(expected);
        }
        track.start("track", 0.0, How { in_step: true, ..ONCE });
        track.run(81..=200);
        track.is_at(expected);
    }

    #[test]
    fn a_clip_pulls_a_node_to_its_place_bit_by_bit() {
        let arm = Figure::new("arm").node("hand", Vec3::ZERO).clip("up", 1.0, &[]).blending(0.5);
        let mut arm = Model::new(arm.holding("hand", Vec3::Y));
        arm.start("up", 1.0, How::default());
        let mut last = 0.0;
        for step in 1..=30 {
            arm.run(step..=step);
            assert!(arm.way.y > last || arm.way.y == 1.0, "step {step}: {} after {last}", arm.way.y);
            last = arm.way.y;
        }
        assert_eq!(last, 1.0);
        // It is there sooner than after the half of a second, because every step takes a share of what is left.
        let mut other = arm;
        other.start("up", 1.0, How { at_once: true, ..How::default() });
        other.run(31..=31);
        assert_eq!(other.way.y, 1.0);
    }

    #[test]
    fn a_clip_waits_for_the_one_that_plays_once() {
        let mut track = Model::track();
        track.start("track", 1.0, ONCE);
        track.start("rest", 1.0, How { queued: true, ..How::default() });
        track.run(1..=119);
        assert_eq!(track.shown(), ["track"]);
        track.run(120..=130);
        assert!(track.clips.has("rest") && !track.clips.has("track"));
    }

    /// The clocks of the races play a clip on top for every digit, and never take one away.
    #[test]
    fn what_lies_under_another_clip_is_not_shown() {
        let clock = Figure::new("clock").node("ones", Vec3::ZERO).node("tens", Vec3::ZERO).clip("ready", 1.0, &[]);
        let digit = |clock: Figure, digit: &&str| clock.clip(digit, 1.0, &[]).moving("ones", Vec3::X);
        let clock = ["one0", "one1", "one2"].iter().fold(clock, digit).clip("ten0", 1.0, &[]).moving("tens", Vec3::X);
        let mut clock = Model::new(clock);
        let on_top = How { on_top: true, ..How::default() };
        clock.start("ready", 1.0, How::default());
        for (step, clip) in (1..).zip(["ten0", "one0", "one1", "one2"]) {
            clock.start(clip, 1.0, on_top);
            clock.run(step..=step);
        }
        // A clip that moves nothing lies under every other one.
        assert_eq!(clock.shown(), ["ten0", "one2"]);
        // What lay under it comes back when it goes.
        clock.clips.stop(&clock.rig, "one2");
        clock.start("one0", 1.0, on_top);
        clock.run(5..=5);
        assert_eq!(clock.shown(), ["ten0", "one0"]);
    }

    #[test]
    fn a_pause_holds_a_clip() {
        let mut track = Model::track();
        track.start("track", 1.0, How::default());
        track.run(1..=30);
        (31..=500).for_each(|step| track.clips.hold(step));
        track.is_at(25.0);
        track.run(501..=530);
        track.is_at(50.0);
    }
}
