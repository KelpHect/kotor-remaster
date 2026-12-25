use ke_formats::ResRef;
use ke_reflect::Reflect;

use super::STEPS_PER_SECOND;

/// A clip that plays on the model of an object.
///
/// It says all there is to say: from it alone anybody can work out which moment of the clip is shown in any step, and how
/// far the clip has come in winning the model over from the one before.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Play {
    /// The name of the clip in the model or the models it builds on.
    pub clip: ResRef,
    /// The step in which it started. With the clip and the layer this tells it from all others of the same object.
    pub since: u64,
    /// The moment of the clip in that step, in seconds. It lies outside of the clip when the speed has changed since.
    pub from: f32,
    /// How fast it plays: 1 is as made, below 0 is backwards.
    pub speed: f32,
    /// Whether it starts again at its end.
    pub looping: bool,
    /// Whether it plays on top of the others, or else in their place.
    pub overlay: bool,
    /// How many seconds it takes to win the model over. 0 is at once.
    pub blend: f32,
    /// How far it had come with that when it started, from 0 to 1.
    pub weight: f32,
    /// From the step after this one it lets go of the model bit by bit.
    pub fade: Option<u64>,
    /// The last step in which it moves the model.
    pub cut: Option<u64>,
    /// The length of the clip in seconds.
    pub length: f32,
    /// Whether anything happens in the clip, such as a foot that touches the ground.
    pub has_events: bool,
}

/// What rounding may add to a time, in seconds. It must not decide in which step a clip ends.
const ROUNDING: f64 = 1e-6;

impl Play {
    /// The moment of the clip in a step, in seconds.
    pub fn time(&self, step: u64) -> f32 {
        let steps = step.saturating_sub(self.since) as f64;
        let time = f64::from(self.from) + steps * f64::from(self.speed) / STEPS_PER_SECOND;
        let length = f64::from(self.length);
        if self.looping && length > 0.0 {
            // The end belongs to the round before, so that a clip that starts there isn't at its start.
            let rounds = ((time - ROUNDING) / length).ceil() - 1.0;
            (time - rounds.max(if time < 0.0 { f64::NEG_INFINITY } else { 0.0 }) * length) as f32
        } else {
            time.clamp(0.0, length) as f32
        }
    }

    /// How much of the model it has won over in a step, from 0 to 1, as long as it doesn't let go.
    fn weight(&self, step: u64) -> f32 {
        let steps = step.saturating_sub(self.since) as f32;
        if self.blend > 0.0 { (self.weight + steps / self.rise()).min(1.0) } else { 1.0 }
    }

    /// The steps from no weight to all of it.
    fn rise(&self) -> f32 {
        self.blend * STEPS_PER_SECOND as f32
    }

    /// The first step in which it no longer moves the model. A clip that ends lets go of it at the pace at which it won it
    /// (K1 0x00486670).
    fn over(&self) -> u64 {
        let left = if self.speed < 0.0 { self.from } else { self.length - self.from };
        let pace = f64::from(self.speed.abs()) / STEPS_PER_SECOND;
        let end = if self.looping || pace == 0.0 {
            u64::MAX
        } else {
            self.since.saturating_add(((f64::from(left) + ROUNDING) / pace).floor().max(0.0) as u64 + 1)
        };
        let falls = end.min(self.fade.map_or(u64::MAX, |step| step + 1));
        let fall = (self.weight(falls.saturating_sub(1)) * self.rise() - 2.001).ceil().max(1.0);
        let over = falls.saturating_add(fall as u64);
        over.min(self.cut.map_or(u64::MAX, |step| step + 1))
    }

    /// Whether it passes a moment of the clip in this step: after the time of the step before, up to that of this one
    /// (K1 0x004826b0, K2 0x004dd380).
    pub fn passes(&self, moment: f32, step: u64) -> bool {
        if step <= self.since || !self.is_running(step) {
            return false;
        }
        let is_first = step == self.since + 1;
        let is_backwards = self.speed < 0.0;
        // The end where it starts belongs to the first step.
        let before = match is_backwards {
            false if is_first && self.from <= 0.0 => -1.0,
            true if is_first && self.from >= self.length => f32::INFINITY,
            _ => self.time(step - 1),
        };
        let now = self.time(step);
        if is_backwards {
            let is_new_round = now > before;
            if is_new_round { moment < before || moment >= now } else { now <= moment && moment < before }
        } else {
            let is_new_round = now < before;
            if is_new_round { moment > before || moment <= now } else { before < moment && moment <= now }
        }
    }

    fn is_running(&self, step: u64) -> bool {
        step < self.over()
    }

    /// Goes on from the same moment at another speed.
    fn change(&mut self, now: u64, speed: f32, looping: bool) {
        let steps = now.saturating_sub(self.since) as f64;
        self.from = (f64::from(self.time(now)) - steps * f64::from(speed) / STEPS_PER_SECOND) as f32;
        (self.speed, self.looping) = (speed, looping);
    }
}

/// What plays on a model, in the order in which it moves it: first what moves the whole body, then what plays on top, each
/// from old to new. What ended stays as long as something of it can still be seen.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Plays(Vec<Play>);

impl Plays {
    /// All of them.
    pub fn all(&self) -> &[Play] {
        &self.0
    }

    /// Starts a clip in the step `play.since` (K1 0x00485bd0, K2 0x004e3270).
    ///
    /// One that already plays goes on from where it is, in the new way. One for the whole body takes the place of the last.
    pub fn start(&mut self, play: Play) {
        let (now, mut play) = (play.since, play);
        if let Some(place) = self.find(play.clip, now) {
            let is_newest = |other: &Play| other.overlay != play.overlay || !other.is_running(now);
            let on_top = self.0[place + 1..].iter().all(is_newest);
            let old = &mut self.0[place];
            if old.overlay == play.overlay && old.fade.is_none() && on_top {
                if (old.speed, old.looping) != (play.speed, play.looping) {
                    old.change(now, play.speed, play.looping);
                }
                return;
            }
            play = Play { from: old.time(now), blend: old.blend, weight: old.weight(now), ..play };
            old.cut = Some(now);
        }
        if !play.overlay {
            let base = self.0.iter_mut().filter(|old| !old.overlay && old.cut.is_none());
            base.for_each(|old| old.cut = Some(now));
        }
        // Without anything before it there is nothing to blend with.
        if self.0.is_empty() {
            play.blend = 0.0;
        }
        let place = self.0.partition_point(|old| old.overlay <= play.overlay);
        self.0.insert(place, play);
    }

    /// Lets a clip go bit by bit.
    pub fn fade_out(&mut self, clip: ResRef, now: u64) {
        if let Some(place) = self.find(clip, now) {
            self.0[place].fade.get_or_insert(now);
        }
    }

    /// Ends a clip at once.
    pub fn cut(&mut self, clip: ResRef, now: u64) {
        if let Some(place) = self.find(clip, now) {
            self.0[place].cut = Some(now);
        }
    }

    /// What moves the whole body.
    pub fn base(&self, now: u64) -> Option<&Play> {
        self.0.iter().rfind(|play| !play.overlay && play.is_running(now))
    }

    /// How far the clip has come that moves the whole body, from 0 to 1.
    pub fn phase(&self, now: u64) -> f32 {
        self.base(now).map_or(0.0, |play| if play.length > 0.0 { play.time(now) / play.length } else { 0.0 })
    }

    fn find(&self, clip: ResRef, now: u64) -> Option<usize> {
        self.0.iter().position(|play| play.clip == clip && play.is_running(now))
    }

    /// Forgets what ended before a later clip moved the whole body alone.
    pub fn forget(&mut self, now: u64) {
        if self.0.len() < 2 {
            return;
        }
        let alone = |play: &Play| !play.overlay && play.is_running(now) && play.since < now && play.weight(now) >= 1.0;
        if self.0.iter().any(alone) {
            self.0.retain(|play| play.is_running(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(name: &str, since: u64) -> Play {
        Play {
            clip: ResRef::new(name).expect("short"),
            since,
            from: 0.0,
            speed: 1.0,
            looping: true,
            overlay: false,
            blend: 0.25,
            weight: 0.0,
            fade: None,
            cut: None,
            length: 2.0,
            has_events: false,
        }
    }

    fn names(plays: &Plays) -> Vec<(&str, u64)> {
        plays.all().iter().map(|play| (play.clip.as_str(), play.since)).collect()
    }

    #[test]
    fn a_loop_goes_round_and_a_single_clip_stays_at_its_end() {
        let walk = play("walk", 100);
        assert_eq!([100, 130, 220, 221, 250].map(|step| walk.time(step)), [0.0, 0.5, 2.0, 1.0 / 60.0, 0.5]);
        let back = Play { speed: -1.0, from: 2.0, ..walk };
        assert_eq!([100, 190, 250].map(|step| back.time(step)), [2.0, 0.5, 1.5]);
        let once = Play { looping: false, ..walk };
        assert_eq!([130, 500].map(|step| once.time(step)), [0.5, 2.0]);
        // The first step past the end is 221. Then it takes 13 steps to let go.
        assert_eq!((once.over(), walk.over()), (234, u64::MAX));
        assert_eq!(Play { blend: 0.0, ..once }.over(), 222);
    }

    #[test]
    fn a_new_clip_takes_the_place_of_the_last() {
        let mut plays = Plays::default();
        plays.start(play("pause", 0));
        plays.start(play("walk", 100));
        assert_eq!((plays.all()[0].cut, plays.all()[0].blend), (Some(100), 0.0), "nothing was there before the first");
        plays.forget(110);
        assert_eq!(names(&plays), [("pause", 0), ("walk", 100)], "the last one still shows");
        plays.forget(115);
        assert_eq!(names(&plays), [("walk", 100)]);
    }

    #[test]
    fn what_plays_on_top_leaves_the_body_alone() {
        let mut plays = Plays::default();
        plays.start(play("pause", 0));
        plays.start(Play { overlay: true, ..play("talk", 50) });
        plays.start(play("walk", 100));
        assert_eq!(names(&plays), [("pause", 0), ("walk", 100), ("talk", 50)]);
        plays.fade_out(ResRef::new("TALK").expect("short"), 200);
        plays.forget(202);
        assert_eq!(names(&plays), [("walk", 100), ("talk", 50)], "it lets go bit by bit");
        plays.forget(250);
        assert_eq!(names(&plays), [("walk", 100)]);
        plays.start(Play { overlay: true, ..play("talk", 300) });
        plays.cut(ResRef::new("talk").expect("short"), 310);
        plays.forget(311);
        assert_eq!(names(&plays), [("walk", 100)]);
    }

    #[test]
    fn a_clip_that_plays_goes_on_at_another_speed() {
        let mut plays = Plays::default();
        let walk = play("walk", 0);
        plays.start(walk);
        plays.start(Play { since: 150, ..walk });
        assert_eq!(plays.all(), [Play { blend: 0.0, ..walk }], "nothing has changed");
        plays.start(Play { since: 150, speed: 2.0, ..walk });
        let faster = plays.all()[0];
        assert_eq!((names(&plays), faster.time(150), faster.time(165)), (vec![("walk", 0)], 0.5, 1.0));
    }

    #[test]
    fn a_clip_can_move_between_the_layers() {
        let mut plays = Plays::default();
        plays.start(play("pause", 0));
        plays.start(Play { overlay: true, ..play("listen", 60) });
        plays.start(play("listen", 66));
        let [.., pause, body, top] = plays.all() else { panic!("three plays") };
        assert_eq!((pause.cut, top.cut, body.overlay), (Some(66), Some(66), false));
        assert_eq!((body.from, body.weight), (0.1, 0.4));
    }
}
