use std::collections::VecDeque;

use ke_formats::{Game, ResRef};
use ke_reflect::Reflect;

use super::Animation;
use super::body::{Body, Kind};
use super::clips::Traits;
use super::plays::{Play, Plays};
use crate::clock::Time;

/// What an object does with its body: what the rules want of it, what it does now, and which clips its model plays for
/// that.
///
/// The original has the first on its server and the rest on its client. The client takes up what the server says at the end
/// of a step, and finds its own way there: from lying dead to standing it gets up first.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "AnimationState")]
pub struct State {
    /// What the rules want of it.
    wanted: Animation,
    /// How fast, where 1 is as the clip was made.
    speed: f32,
    /// Whether it hasn't taken that up yet.
    is_new: bool,
    /// Whether it has been in the picture before.
    is_there: bool,
    /// What it does now.
    now: Animation,
    /// What it does for as long as nothing else is asked for.
    base: Animation,
    /// What it still has to do once, one after the other.
    queue: VecDeque<Once>,
    /// When what it does once is over.
    until: Time,
    /// The clips.
    plays: Plays,
    /// The model whose clips it plays before those of its own, as an actor of a conversation.
    pub(super) stunt: Option<ResRef>,
}

/// Something an object does once.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
struct Once {
    animation: Animation,
    /// When it should start. It starts later when something else is still going on, and then hurries.
    due: Time,
    /// How long it should take, in milliseconds.
    millis: u32,
    speed: f32,
}

/// Now, for those who keep both the time and the step.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    pub time: Time,
    pub step: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            wanted: Animation::PAUSE,
            speed: 1.0,
            is_new: true,
            is_there: false,
            now: Animation::PAUSE,
            base: Animation::PAUSE,
            queue: VecDeque::new(),
            until: Time::default(),
            plays: Plays::default(),
            stunt: None,
        }
    }
}

impl State {
    /// The state of an object from a file, where a number says what the rules want of it.
    pub(crate) fn stored(wanted: i32) -> Self {
        let wanted = u16::try_from(wanted).map_or(Animation::PAUSE, Animation);
        Self { wanted, ..Self::default() }
    }

    /// Forgets what the object did, because it comes into the picture anew.
    pub(crate) fn begin_anew(&mut self) {
        *self = Self { wanted: self.wanted, speed: self.speed, ..Self::default() };
    }

    /// Whether it has been in the picture before.
    pub(super) fn is_there(&self) -> bool {
        self.is_there
    }

    /// What the rules want of it.
    pub fn wanted(&self) -> Animation {
        self.wanted
    }

    /// Whether it lies dead or is about to.
    pub(super) fn lies_dead(&self) -> bool {
        matches!(self.base, Animation::DEAD | Animation::DEAD_ON_FACE)
    }

    /// How fast the rules want it to do that.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// What it does now.
    pub fn now(&self) -> Animation {
        self.now
    }

    /// The clips that show on its model.
    pub fn plays(&self) -> &[Play] {
        self.plays.all()
    }

    /// The model whose clips it plays before those of its own.
    pub fn stunt(&self) -> Option<ResRef> {
        self.stunt
    }

    /// Lets what it does once be over, because the clock shows another time.
    pub(crate) fn hurry(&mut self) {
        self.queue.clear();
        self.until = Time::default();
    }

    /// Ends everything that it plays, and goes on with what it would do anyway.
    pub(super) fn start_over(&mut self, now: Moment, body: &Body<'_>) {
        let home = if matches!(body.kind, Kind::Creature(_)) { Animation::PAUSE } else { self.wanted };
        self.queue.clear();
        (self.base, self.now, self.until, self.plays) = (home, home, Time::default(), Plays::default());
        self.play(home, 1.0, now, body, Mode::Loop);
    }

    /// Notes what the rules want. The object takes it up at the end of the step. Something it does once and is already asked
    /// for isn't asked for again (K1 0x004f0d70).
    pub(super) fn want(&mut self, animation: Animation, speed: f32, body: &Body<'_>) {
        if self.wanted != animation || !body.traits(animation).once {
            self.is_new = true;
        }
        (self.wanted, self.speed) = (animation, speed);
    }

    /// Does something at once that a conversation asks for, whatever the rules want (K1 0x006313a0).
    pub(super) fn act(&mut self, animation: Animation, now: Moment, body: &Body<'_>) {
        // Somebody can speak in the step in which he comes.
        if !self.is_there {
            self.advance(now, body);
        }
        self.until = Time::default();
        self.queue.clear();
        if self.now != Animation::PAUSE && matches!(body.kind, Kind::Creature(_)) {
            if is_spoken(self.base) {
                self.end_on_top(self.base, now, body);
                (self.base, self.now) = (Animation::PAUSE, Animation::PAUSE);
            } else {
                self.turn_to(Animation::PAUSE, now, body);
            }
        }
        if body.traits(animation).once {
            self.once(animation, now, body);
        } else if animation != self.now {
            self.turn_to(animation, now, body);
        }
    }

    /// Whether anything happens with it in this step.
    pub(super) fn is_busy(&self, now: Moment) -> bool {
        let is_over = self.until < now.time && self.until != Time::default();
        self.is_new || is_over || !self.queue.is_empty() || self.plays.all().len() > 1
    }

    /// Takes up what the rules want (K1 0x0060c100), and goes on with what it does once (K1 0x0061a670).
    pub(super) fn advance(&mut self, now: Moment, body: &Body<'_>) {
        self.plays.forget(now.step);
        let was_there = std::mem::replace(&mut self.is_there, true);
        if !was_there && body.kind != Kind::Placeable && body.traits(self.wanted).looping {
            // Creatures and doors are there as they are, but placeables come from resting (K1 0x00655e40, 0x0064cf30,
            // 0x0064d500).
            (self.base, self.now) = (self.wanted, self.wanted);
        }
        if std::mem::take(&mut self.is_new) && self.wanted != self.now && !is_told_otherwise(self.wanted) {
            if body.traits(self.wanted).once {
                self.once(self.wanted, now, body);
            } else {
                self.turn_to(self.wanted, now, body);
            }
        }
        if self.plays.all().is_empty() {
            self.play(self.now, self.speed, now, body, Mode::Loop);
        }
        self.go_on(now, body);
    }

    /// Ends what is done once when its time is over, and starts the next.
    fn go_on(&mut self, now: Moment, body: &Body<'_>) {
        if body.traits(self.now).once && self.until < now.time {
            // Gestures of conversations run out by themselves.
            if body.traits(self.now).overlay {
                self.end_on_top(self.now, now, body);
            }
            self.until = Time::default();
            self.turn_to(self.base, now, body);
        }
        if !body.traits(self.now).looping {
            return;
        }
        let Some(next) = self.queue.front().copied().filter(|next| next.due <= now.time) else { return };
        self.queue.pop_front();
        // What comes late is played faster, so that it ends in time (K1 0x0063c610).
        let late = now.time.since(next.due);
        let millis = u64::from(next.millis).saturating_sub(late).max(50);
        let speed = next.millis as f32 * next.speed / millis as f32;
        self.now = next.animation;
        self.play(next.animation, speed, now, body, Mode::Once);
        self.until = now.time + millis;
    }

    /// Does something once on top of what it does.
    pub(super) fn on_top(&mut self, animation: Animation, now: Moment, body: &Body<'_>) {
        self.play(animation, 1.0, now, body, Mode::OnTop);
    }

    /// Does something once, as soon as nothing else is done once, for as long as its clip takes (K1 0x006183d0).
    pub(super) fn once(&mut self, animation: Animation, now: Moment, body: &Body<'_>) {
        let length = body.millis(animation);
        let millis = if self.speed == 0.0 { length } else { length / self.speed.abs() };
        self.once_for(animation, millis as u32, self.speed, now);
    }

    /// Does something once at a certain speed, for a certain time (K1 0x0063c760).
    pub(super) fn once_for(&mut self, animation: Animation, millis: u32, speed: f32, now: Moment) {
        self.queue.push_back(Once { animation, due: now.time, millis, speed });
    }

    /// Does something once and begins with it now, if nothing else is done once.
    pub(super) fn once_now(&mut self, animation: Animation, millis: u32, now: Moment, body: &Body<'_>) {
        self.once_for(animation, millis, 1.0, now);
        self.go_on(now, body);
    }

    /// Turns to another animation, with what belongs between it and the one before (K1 0x0063e930, K2 0x007ed9a0).
    pub(super) fn turn_to(&mut self, next: Animation, now: Moment, body: &Body<'_>) {
        if is_spoken(self.base) {
            self.end_on_top(self.base, now, body);
        }
        if body.traits(next).looping {
            if next != self.base {
                self.queue.clear();
                let [first, second] = between(self.base, self.now, next, body.kind, body.game());
                if first.is_some_and(is_final) {
                    self.until = Time::default();
                }
                match (first, second) {
                    (Some(first), Some(second)) => {
                        // The other has as much time as if it had started together with the first, twice (K1 0x006183d0).
                        let millis = body.millis(first) as u32;
                        self.once_for(first, millis, 1.0, now);
                        let pace = if millis == 0 { 0.0 } else { body.millis(second) / (2 * millis) as f32 };
                        self.once_for(second, 2 * millis, pace, now);
                    }
                    (Some(first), None) => self.once(first, now, body),
                    _ => {}
                }
                self.base = next;
            }
            let traits = body.traits(self.now);
            if !traits.looping && traits.stationary && self.until > now.time {
                // It does so when it has finished what it does now.
                return;
            }
        }
        self.play(next, self.speed, now, body, Mode::Loop);
        self.now = next;
    }

    /// Lets the model play the clip for an animation. A loop starts as far into its clip as the one before had come, so that
    /// feet stay in step.
    fn play(&mut self, animation: Animation, speed: f32, now: Moment, body: &Body<'_>, mode: Mode) {
        let Some((name, clip)) = body.clip(self.gait(animation)) else { return };
        // How fast the feet go follows from the ground.
        let is_walk = matches!(body.traits(animation), Traits { walking: true, .. } | Traits { running: true, .. });
        let speed = if speed == 0.0 || is_walk { 1.0 } else { speed };
        let overlay = mode == Mode::OnTop || body.is_on_top(animation);
        let from = match mode {
            _ if overlay => 0.0,
            Mode::Once if body.is_backwards(animation) => clip.length,
            Mode::Once | Mode::OnTop => 0.0,
            Mode::Loop => self.plays.phase(now.step) * clip.length,
        };
        self.plays.start(Play {
            clip: name,
            since: now.step,
            from,
            speed: match (overlay, body.is_backwards(animation)) {
                (false, true) => -speed.abs(),
                (true, true) => -1.0,
                (true, false) => 1.0,
                (false, false) => speed,
            },
            looping: if overlay { is_spoken(animation) } else { mode == Mode::Loop },
            overlay,
            blend: clip.transition,
            weight: 0.0,
            fade: None,
            cut: None,
            length: clip.length,
            has_events: !clip.events.is_empty(),
        });
    }

    /// What is shown for an animation. Whoever begins to run walks at first (K1 0x00611f50).
    fn gait(&self, animation: Animation) -> Animation {
        if animation == Animation::RUN && self.speed < 0.5 { Animation::WALK } else { animation }
    }

    /// Lets the feet keep up with the ground, which went by at so many metres per second. One round of the clip covers a
    /// stride: that of a walk or that of a run (K1 0x00611f50, 0x00615960).
    pub(super) fn keep_pace(&mut self, ground: f32, strides: [f32; 2], now: Moment, body: &Body<'_>) {
        let animation = self.gait(self.now);
        let traits = body.traits(animation);
        if !traits.walking && !traits.running {
            return;
        }
        let Some((name, clip)) = body.clip(animation) else { return };
        let is_slow = matches!(body.kind, Kind::Creature(stance) if stance.slow);
        let stride = strides[usize::from(traits.running && !is_slow)];
        let speed = if stride > 0.0 { ground * clip.length / stride } else { 0.0 };
        let last = self.plays.base(now.step).filter(|last| last.clip == name);
        // Rounding changes the ground a little in every step. Nobody sees that.
        if last.is_none_or(|last| (last.speed.abs() - speed).abs() > speed * 0.01) {
            let speed = if body.is_backwards(animation) { -speed } else { speed };
            self.plays.start(Play {
                clip: name,
                since: now.step,
                from: self.plays.phase(now.step) * clip.length,
                speed,
                looping: true,
                overlay: false,
                blend: clip.transition,
                weight: 0.0,
                fade: None,
                cut: None,
                length: clip.length,
                has_events: !clip.events.is_empty(),
            });
        }
    }

    /// Ends what is done once before its time (K1 0x0063cad0).
    pub(super) fn break_off(&mut self, now: Moment, body: &Body<'_>) {
        self.until = Time::default();
        self.queue.clear();
        self.turn_to(self.base, now, body);
    }

    /// Ends what plays on top: words and gestures bit by bit, all else at once (K1 0x0069e420).
    fn end_on_top(&mut self, animation: Animation, now: Moment, body: &Body<'_>) {
        let Some((name, _)) = body.clip(animation) else { return };
        if is_gesture(animation) {
            self.plays.fade_out(name, now.step);
        } else {
            self.plays.cut(name, now.step);
        }
    }
}

/// How a clip plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Again and again.
    Loop,
    Once,
    /// Once, and whatever else plays goes on under it.
    OnTop,
}

/// What the rules of a fight say in another way, with the blow it belongs to, so that the object doesn't take it up from here
/// (K1 0x0060c100).
fn is_told_otherwise(animation: Animation) -> bool {
    matches!(animation.0, 10009 | 10109 | 10011 | 10012 | 10014)
}

/// Talking and listening, which play on top of what the body does for as long as somebody speaks.
pub(super) fn is_spoken(animation: Animation) -> bool {
    matches!(animation.0, 10030 | 10038..=10042 | 10154 | 10155)
}

/// What fades out when it ends (K1 0x0069e420).
fn is_gesture(animation: Animation) -> bool {
    is_spoken(animation) || matches!(animation.0, 10029 | 10034 | 10070 | 10071 | 10136 | 10145)
}

/// Dying, which waits for nothing.
fn is_final(animation: Animation) -> bool {
    matches!(animation.0, 10221 | 10222 | 85 | 272)
}

/// What an object does once, or twice, on the way from one loop to another (K1 0x0063e930, K2 0x007ed9a0). `doing` is what it does now, which
/// can be something else than the loop it would go back to. Numbers below 1000 are rows of `animations.2da`.
fn between(from: Animation, doing: Animation, to: Animation, kind: Kind, game: Game) -> [Option<Animation>; 2] {
    let (from, to) = (from.0, to.0);
    let is_person = matches!(kind, Kind::Creature(stance) if stance.person);
    let mut first = match to {
        10129 | 10130 => Some(to),
        10032 | 10033 => Some(10237),
        _ => None,
    };
    if matches!(from, 10032 | 10033) {
        first = Some(10238);
    }
    // Doors.
    if to == 10022 {
        first = Some(if doing.0 == 10050 { 336 } else { 337 });
    }
    if from == 10022 {
        first = Some(if to == 10050 { 334 } else { 335 });
    }
    // Placeables. The loops that only scripts ask for have nothing before them.
    if !matches!(to, 10106..=10108 | 10110..=10116) {
        for (loops, on_the_way_there, on_the_way_back) in [(10075, 312, 313), (10074, 314, 315), (10073, 315, 314)] {
            if to == loops {
                first = Some(on_the_way_there);
            }
            if from == loops {
                first = Some(on_the_way_back);
            }
        }
    }
    if to == 10139 {
        first = Some(85);
    }
    if from == 10139 {
        first = Some(86);
    }
    if game == Game::K2 {
        // Meditating, sitting on something, and lying where one collapsed.
        first = match to {
            10418 => Some(456),
            10424..=10428 => Some(20),
            10501 => Some(559),
            _ => first,
        };
    }
    if to == 10072 {
        first = match kind {
            Kind::Placeable => Some(306),
            Kind::Door => Some(329),
            _ => first,
        };
    }
    first = match (from, to) {
        // It lies there already.
        (10402, _) => None,
        (_, 10006) => Some(10221),
        (_, 10008) => Some(10222),
        (10006, _) => Some(10223),
        (10008, _) => Some(10224),
        _ => first,
    };
    let mut second = None;
    if matches!(from, 10117 | 10400) {
        [first, second] = if is_person { [Some(85), Some(86)] } else { [Some(272), Some(273)] };
    }
    if to == 10156 {
        [first, second] = match (from == 10139, is_person) {
            (true, true) => [Some(374), None],
            (true, false) => [None, None],
            (false, true) => [Some(85), Some(374)],
            (false, false) => [Some(272), None],
        };
    }
    if from == 10156 {
        [first, second] = [Some(if is_person { 86 } else { 273 }), None];
    }
    let is_kneeling = |animation| matches!(animation, 10163 | 10164);
    if is_kneeling(to) {
        first = Some(383);
    } else if is_kneeling(from) {
        first = Some(if to == 10006 { 80 } else { 10271 });
    }
    [first, second].map(|animation| animation.map(Animation))
}

#[cfg(test)]
mod tests {
    use super::super::number::Stance;
    use super::*;

    /// The original's own functions (K1 0x0063e930, K2 0x007ed9a0) gave what these checksums stand for, run for every pair of
    /// loops that a kind of body has.
    #[test]
    fn every_way_from_one_loop_to_another_is_that_of_the_original() {
        const PEOPLE: [u16; 44] = [
            10000, 10001, 10006, 10008, 10017, 10018, 10019, 10023, 10030, 10032, 10033, 10038, 10039, 10040, 10041,
            10042, 10052, 10057, 10058, 10061, 10092, 10117, 10118, 10120, 10121, 10122, 10123, 10124, 10137, 10138,
            10139, 10148, 10149, 10150, 10151, 10152, 10154, 10155, 10156, 10160, 10163, 10164, 10400, 10402,
        ];
        const BEASTS: [u16; 32] = [
            10000, 10001, 10006, 10008, 10023, 10030, 10038, 10039, 10040, 10041, 10042, 10052, 10055, 10056, 10057,
            10058, 10074, 10092, 10117, 10118, 10124, 10137, 10138, 10148, 10149, 10150, 10152, 10154, 10155, 10156,
            10400, 10402,
        ];
        const PEOPLE_OF_K2: [u16; 58] = [
            10000, 10001, 10006, 10008, 10017, 10018, 10019, 10021, 10022, 10023, 10030, 10032, 10033, 10038, 10039,
            10040, 10041, 10042, 10052, 10057, 10058, 10061, 10092, 10117, 10118, 10120, 10121, 10122, 10123, 10124,
            10133, 10137, 10138, 10139, 10148, 10149, 10150, 10151, 10152, 10154, 10155, 10156, 10160, 10163, 10164,
            10400, 10402, 10406, 10410, 10418, 10419, 10424, 10425, 10426, 10427, 10428, 10501, 10510,
        ];
        const BEASTS_OF_K2: [u16; 34] = [
            10000, 10001, 10006, 10008, 10021, 10022, 10023, 10030, 10038, 10039, 10040, 10041, 10042, 10052, 10055,
            10056, 10057, 10058, 10074, 10092, 10117, 10118, 10124, 10137, 10138, 10148, 10149, 10150, 10152, 10154,
            10155, 10156, 10400, 10402,
        ];
        const DOORS: [u16; 6] = [10022, 10050, 10051, 10072, 10153, 10269];
        const PLACEABLES: [u16; 16] = [
            10000, 10072, 10073, 10074, 10075, 10076, 10106, 10107, 10108, 10110, 10111, 10112, 10113, 10114, 10115,
            10116,
        ];
        let person = Kind::Creature(Stance { person: true, ..Stance::default() });
        let beast = Kind::Creature(Stance::default());
        let ways: [(Game, Kind, &[u16], u64); 8] = [
            (Game::K1, person, &PEOPLE, 0x85f271ffb91e3113),
            (Game::K1, beast, &BEASTS, 0x4cb80c61f93373d1),
            (Game::K1, Kind::Door, &DOORS, 0x6676eecb1ed3557d),
            (Game::K1, Kind::Placeable, &PLACEABLES, 0xe8c0d323b7bab1b),
            (Game::K2, person, &PEOPLE_OF_K2, 0xf61f_4505_1824_df47),
            (Game::K2, beast, &BEASTS_OF_K2, 0xd0e935f840afe529),
            (Game::K2, Kind::Door, &DOORS, 0x6676eecb1ed3557d),
            (Game::K2, Kind::Placeable, &PLACEABLES, 0xe8c0d323b7bab1b),
        ];
        for (game, kind, loops, expected) in ways {
            let pairs = loops.iter().flat_map(|from| loops.iter().map(move |to| (*from, *to)));
            let mut sum = 0xcbf2_9ce4_8422_2325_u64;
            for (from, to) in pairs.filter(|(from, to)| from != to) {
                let steps = between(Animation(from), Animation(from), Animation(to), kind, game);
                for byte in steps.map(|step| step.map_or(0, |step| step.0).to_le_bytes()).concat() {
                    sum = (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                }
            }
            assert_eq!(sum, expected, "{game:?}, {kind:?}");
        }
    }
}
