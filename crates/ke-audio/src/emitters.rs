use ke_formats::{ResRef, Stream};
use ke_frame::{ObjectId, SoundGroup, SoundObject, SoundObjectChange, SoundTimes, TimeOfDay};

use crate::library::SoundFile;
use crate::playing::{Key, Life, Pitch, Request, millis};
use crate::stage::{Stage, sample, stream};

/// The sound objects of an area (K1 0x0066bbd0, K2 0x00801090).
///
/// They follow the clock of the game, so they stand still when it is paused, and go through their sounds whether somebody
/// hears them or not.
#[derive(Debug, Default)]
pub(crate) struct Emitters(Vec<Emitter>);

#[derive(Debug)]
struct Emitter {
    object: SoundObject,
    key: Option<Key>,
    /// Which of its sounds was the last one. `None` before the first.
    current: Option<usize>,
    /// How long the last sound and then the pause after it still last, measured from `since`.
    sound: u64,
    pause: u64,
    since: u64,
}

impl Emitters {
    /// The objects of an area at this time of the game's clock.
    pub fn new(objects: Vec<SoundObject>, clock: u64, stage: &mut Stage) -> Self {
        Self(objects.into_iter().map(|object| Emitter::new(object, clock, stage)).collect())
    }

    pub fn update(&mut self, clock: u64, time: TimeOfDay, stage: &mut Stage) {
        for emitter in &mut self.0 {
            emitter.update(clock, time, stage);
        }
    }

    pub fn end(self, stage: &mut Stage) {
        for mut emitter in self.0 {
            stage.stop(&mut emitter.key);
        }
    }

    pub fn change(&mut self, id: ObjectId, change: SoundObjectChange, clock: u64, stage: &mut Stage) {
        let Some(emitter) = self.0.iter_mut().find(|emitter| emitter.object.id == id) else { return };
        let object = &mut emitter.object;
        match change {
            // Nothing happens to one that plays already (K1 0x0066b050).
            SoundObjectChange::Play if object.active => {}
            SoundObjectChange::Play => {
                object.active = true;
                (emitter.current, emitter.sound, emitter.pause, emitter.since) = (None, 0, 0, clock);
            }
            SoundObjectChange::Stop => object.active = false,
            SoundObjectChange::Volume(volume) => {
                object.volume = volume;
                if let Some(key) = emitter.key {
                    stage.playing.set_volume(key, volume);
                }
            }
            SoundObjectChange::Place(place) => {
                object.place = place;
                if let Some(key) = emitter.key {
                    stage.playing.set_place(key, place);
                }
            }
            SoundObjectChange::PitchVariation(variation) => object.pitch_variation = variation,
            SoundObjectChange::FixedVariance(variance) => {
                object.fixed_variance = variance;
                if let Some(key) = emitter.key
                    && IS_FIXED.contains(&variance)
                {
                    stage.playing.set_pitch(key, variance);
                }
            }
        }
    }
}

/// The original takes other values for no value (K1 0x005db980).
const IS_FIXED: std::ops::RangeInclusive<f32> = 0.5..=2.0;

impl Emitter {
    fn new(object: SoundObject, clock: u64, stage: &mut Stage) -> Self {
        let mut this = Self { object, key: None, current: None, sound: 0, pause: 0, since: clock };
        this.pause = this.next_pause(stage);
        this
    }

    /// Whether it is one sound that never ends.
    fn repeats(&self) -> bool {
        let object = &self.object;
        let is_seamless = object.sounds.len() == 1 && object.interval_ms == 0 && !object.random_place;
        object.looping || (object.continuous && is_seamless)
    }

    fn update(&mut self, clock: u64, time: TimeOfDay, stage: &mut Stage) {
        if !self.object.active || !is_time(self.object.times, time) {
            stage.stop(&mut self.key);
            self.current = None;
            return;
        }
        if self.repeats() {
            if self.current.is_none() {
                self.current = Some(0);
                self.key = self.object.sounds.first().and_then(|name| stage.play(self.request(*name, Life::Repeating)));
                self.object.active = self.key.is_some();
            }
            return;
        }
        let mut passed = clock - self.since;
        self.since = clock;
        for left in [&mut self.sound, &mut self.pause] {
            if passed < *left {
                *left -= passed;
                return;
            }
            // What is left of the time doesn't count for the pause.
            if *left > 0 {
                (*left, passed) = (0, 0);
            }
        }
        self.play_next(stage);
    }

    fn play_next(&mut self, stage: &mut Stage) {
        let Some(name) = self.next(stage) else {
            self.object.active = false;
            return;
        };
        let request = self.request(name, Life::Held);
        match stage.length(request.file) {
            Some(length) => {
                let object = &self.object;
                let volume = vary(object.volume.into(), object.volume_variation.into(), stage).min(127) as u8;
                let pitch = if IS_FIXED.contains(&object.fixed_variance) {
                    Pitch::Fixed(object.fixed_variance)
                } else {
                    Pitch::Random(object.pitch_variation.clamp(0.0, 1.0))
                };
                stage.stop(&mut self.key);
                self.key = stage.play(Request { volume, pitch: Some(pitch), ..request });
                self.sound = length;
            }
            // One that is missing isn't asked for again.
            None if self.object.sounds.len() <= 1 => {
                self.object.active = false;
                return;
            }
            None => {
                let current = self.current.unwrap_or(0);
                self.object.sounds.remove(current);
                self.current = Some(current.saturating_sub(1));
            }
        }
        if self.object.continuous || self.current.is_some_and(|current| current + 1 < self.object.sounds.len()) {
            self.pause = self.next_pause(stage);
        }
    }

    /// The sound that comes next, if there is one (K1 0x0066bad0).
    fn next(&mut self, stage: &mut Stage) -> Option<ResRef> {
        let next = match self.current {
            None => 0,
            Some(current) if current + 1 < self.object.sounds.len() => current + 1,
            Some(_) if self.object.continuous => {
                if self.object.random {
                    shuffle(&mut self.object.sounds, stage);
                }
                0
            }
            Some(_) => return None,
        };
        self.current = Some(next);
        self.object.sounds.get(next).copied()
    }

    fn next_pause(&self, stage: &mut Stage) -> u64 {
        let interval = self.object.interval_ms;
        if interval == 0 { 0 } else { millis(vary(interval, self.object.interval_variation_ms, stage)) }
    }

    fn request(&self, name: ResRef, life: Life) -> Request {
        let object = &self.object;
        let place = object.positional.then_some(object.place);
        let request = match (object.looping, object.positional) {
            (true, true) => stream(Stream::Effect, name, SoundGroup::PlacedLoop, life, place),
            (true, false) => stream(Stream::Effect, name, SoundGroup::AreaLoop, life, place),
            (false, true) => sample(name, SoundGroup::PlacedOnce, life, place),
            (false, false) => sample(name, SoundGroup::Once, life, place),
        };
        let file = SoundFile { name, ..request.file };
        Request { file, volume: object.volume, reach: Some(object.reach), pitch: Some(Pitch::Fixed(1.0)), ..request }
    }
}

/// A value by chance, up to `variation` below `value` and almost as much over it, but not below 0.
fn vary(value: u32, variation: u32, stage: &mut Stage) -> u32 {
    if variation == 0 {
        return value;
    }
    (value + stage.random.wide() % (2 * variation)).saturating_sub(variation)
}

/// K1 0x0066b980.
fn shuffle(sounds: &mut Vec<ResRef>, stage: &mut Stage) {
    let mut left = std::mem::take(sounds);
    while !left.is_empty() {
        sounds.push(left.remove(stage.random.below(left.len() as u32) as usize));
    }
}

/// K1 0x0066ae90.
fn is_time(times: SoundTimes, now: TimeOfDay) -> bool {
    match times {
        SoundTimes::Always => true,
        SoundTimes::Day => !now.night,
        SoundTimes::Night => now.night,
        SoundTimes::Hours(hours) => hours >> now.hour.min(31) & 1 != 0,
    }
}
