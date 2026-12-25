//! When frames start, and how evenly they reach the display.

use std::collections::VecDeque;
use std::fmt;
use std::thread;
use std::time::{Duration, Instant};

use ke_gpu::Shown;

/// Starts frames at even intervals.
#[derive(Debug, Default)]
pub struct Pacer {
    last: Option<Instant>,
}

impl Pacer {
    /// Waits until `interval` after the start of the last frame.
    pub fn wait(&mut self, interval: Duration) {
        // Windows may wake a thread half a millisecond late, so it stays awake at the end.
        const AWAKE: Duration = Duration::from_micros(500);
        let start = self.next_start(Instant::now(), interval);
        thread::sleep(start.saturating_duration_since(Instant::now() + AWAKE));
        while Instant::now() < start {
            std::hint::spin_loop();
        }
    }

    fn next_start(&mut self, now: Instant, interval: Duration) -> Instant {
        let due = self.last.map_or(now, |last| last + interval);
        // A frame that is a little late keeps to the beat. After a longer delay the beat starts anew, because frames that
        // hurry to catch up are uneven too.
        let start = if now < due + interval / 8 { due } else { now };
        self.last = Some(start);
        start
    }
}

/// Follows frames from the moment their input is read to the display.
#[derive(Debug, Default)]
pub struct Timeline {
    /// Frames on their way, with the moment their input was read.
    under_way: VecDeque<(u32, Instant)>,
    last_sent: u32,
    /// The last frame before a pause. It stays on the display until the pause is over.
    before_pause: u32,
    /// The newest frame on the display, and when it appeared.
    last_frame: Option<(u32, Instant)>,
    last_refresh: Option<(u32, Instant)>,
    /// The last measured time between two refreshes.
    period: Option<Duration>,
    frames: Spread,
    refreshes: Spread,
    delays: Spread,
    /// When the last frame began.
    began: Option<Instant>,
    /// The times from one beginning to the next, for displays that say nothing.
    starts: Spread,
    /// How long the processor and the graphics card worked on each frame.
    work: Spread,
    drawing: Spread,
}

impl Timeline {
    /// Notes a frame that was handed to the display.
    pub fn sent(&mut self, frame: u32, input_read: Instant) {
        self.under_way.push_back((frame, input_read));
        self.last_sent = frame;
    }

    /// Notes how long the processor has worked on a frame that began then, and the graphics card on the last one that it has
    /// finished.
    pub fn worked(&mut self, began: Instant, work: Duration, drawing: Duration) {
        if let Some(last) = self.began.replace(began) {
            self.starts.add(began.saturating_duration_since(last));
        }
        self.work.add(work);
        self.drawing.add(drawing);
    }

    /// Notes what the display has shown.
    pub fn saw(&mut self, shown: Shown) {
        let Shown { frame, first_refresh, refresh, time } = shown;
        if let Some((before, then)) = self.last_refresh.replace((refresh, time))
            && refresh > before
        {
            let period = time.saturating_duration_since(then) / (refresh - before);
            self.refreshes.add(period);
            self.period = Some(period);
        }
        if frame <= self.before_pause || self.last_frame.is_some_and(|(last, _)| last >= frame) {
            return;
        }
        // Windows tells the time of the newest refresh, and the frame may have been there for longer.
        let ago = match (refresh.saturating_sub(first_refresh), self.period) {
            (0, _) => Duration::ZERO,
            (refreshes, Some(period)) => period * refreshes,
            (_, None) => return,
        };
        let appeared = time.checked_sub(ago).unwrap_or(time);
        if let Some((last, then)) = self.last_frame.replace((frame, appeared)) {
            let each = appeared.saturating_duration_since(then) / (frame - last);
            for _ in last..frame {
                self.frames.add(each);
            }
        }
        while let Some((sent, input_read)) = self.under_way.pop_front_if(|(sent, _)| *sent <= frame) {
            if sent == frame {
                self.delays.add(appeared.saturating_duration_since(input_read));
            }
        }
    }

    /// Leaves out the time until the next frame, in which nothing was drawn on purpose.
    pub fn pause(&mut self) {
        self.under_way.clear();
        self.last_frame = None;
        self.last_refresh = None;
        self.began = None;
        self.before_pause = self.last_sent;
    }
}

/// One line for the log.
impl fmt::Display for Timeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |time: Duration| time.as_secs_f64() * 1e3;
        let spread = |times: &Spread| {
            let [mean, most, longest] = [times.mean(), times.within(0.99), times.longest].map(ms);
            format!("{mean:.2} ms (99 % within {most:.2}, longest {longest:.2})")
        };
        if self.frames.count > 0 {
            write!(f, "a frame every {}", spread(&self.frames))?;
            write!(f, ", a refresh every {:.2} ms", ms(self.refreshes.mean()))?;
            write!(f, ", {:.1} ms from input to display", ms(self.delays.mean()))?;
        } else if self.starts.count > 0 {
            write!(f, "a frame begun every {}, and the display says nothing", spread(&self.starts))?;
        } else {
            write!(f, "nothing could be measured")?;
        }
        if self.work.count > 0 {
            write!(f, ", the processor at work for {}", spread(&self.work))?;
            write!(f, ", the graphics card for {}", spread(&self.drawing))?;
        }
        Ok(())
    }
}

/// How times spread. Holds counts, not the times, so a long session takes no more memory than a short one.
#[derive(Debug)]
struct Spread {
    /// How many times fell into each step. The last one also takes all that are longer.
    steps: Vec<u32>,
    count: u32,
    sum: Duration,
    longest: Duration,
}

impl Spread {
    const STEP: Duration = Duration::from_micros(20);

    fn add(&mut self, time: Duration) {
        let step = (time.as_nanos() / Self::STEP.as_nanos()) as usize;
        let last = self.steps.len() - 1;
        self.steps[step.min(last)] += 1;
        self.count += 1;
        self.sum += time;
        self.longest = self.longest.max(time);
    }

    fn mean(&self) -> Duration {
        self.sum / self.count.max(1)
    }

    /// The time that this share of all times doesn't exceed.
    fn within(&self, share: f64) -> Duration {
        let wanted = (f64::from(self.count) * share).ceil() as u32;
        let mut seen = 0;
        let step = self.steps.iter().position(|count| {
            seen += count;
            seen >= wanted
        });
        // The end of the step, but no more than what was really there.
        step.map_or(self.longest, |step| (Self::STEP * (step as u32 + 1)).min(self.longest))
    }
}

impl Default for Spread {
    fn default() -> Self {
        Self { steps: vec![0; 5000], count: 0, sum: Duration::ZERO, longest: Duration::ZERO }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn frames_start_on_the_beat() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        assert_eq!(pacer.next_start(start, 10 * MS), start, "the first one at once");
        assert_eq!(pacer.next_start(start + 3 * MS, 10 * MS), start + 10 * MS);
        assert_eq!(pacer.next_start(start + 21 * MS, 10 * MS), start + 20 * MS, "a little late: the beat stays");
        assert_eq!(pacer.next_start(start + 22 * MS, 10 * MS), start + 30 * MS);
        assert_eq!(pacer.next_start(start + 75 * MS, 10 * MS), start + 75 * MS, "very late: a new beat");
        assert_eq!(pacer.next_start(start + 76 * MS, 10 * MS), start + 85 * MS, "and no hurry after it");
    }

    #[test]
    fn a_wait_ends_at_the_right_time() {
        let mut pacer = Pacer::default();
        pacer.wait(5 * MS);
        let start = Instant::now();
        for _ in 0..10 {
            pacer.wait(5 * MS);
        }
        assert!(start.elapsed() >= 49 * MS, "{:?}", start.elapsed());
    }

    /// What Windows would say about a display with this many microseconds between refreshes.
    fn shown(start: Instant, period: u32, frame: u32, first_refresh: u32, refresh: u32) -> Shown {
        let time = start + Duration::from_micros(u64::from(period) * u64::from(refresh));
        Shown { frame, first_refresh, refresh, time }
    }

    #[test]
    fn a_missed_refresh_shows_as_a_long_frame() {
        let (mut timeline, start) = (Timeline::default(), Instant::now());
        for frame in 1..=200 {
            // Frame 100 comes one refresh late, and so do all after it.
            let refresh = frame + u32::from(frame >= 100);
            timeline.sent(frame, start + Duration::from_micros(5000 * u64::from(refresh)) - 8 * MS);
            timeline.saw(shown(start, 5000, frame, refresh, refresh));
        }
        assert_eq!(
            timeline.to_string(),
            "a frame every 5.03 ms (99 % within 5.02, longest 10.00), a refresh every 5.00 ms, 8.0 ms from input to display"
        );
    }

    #[test]
    fn a_frame_counts_from_the_refresh_that_showed_it_first() {
        let (mut timeline, start) = (Timeline::default(), Instant::now());
        // Asked late: each time the frame has been there for two refreshes already.
        for frame in 1..=10 {
            timeline.saw(shown(start, 5000, frame, frame * 4, frame * 4 + 2));
        }
        assert_eq!(timeline.frames.mean(), 20 * MS);
        assert_eq!(timeline.refreshes.mean(), 5 * MS);
    }

    #[test]
    fn a_pause_is_no_long_frame() {
        let (mut timeline, start) = (Timeline::default(), Instant::now());
        for frame in 1..=10 {
            timeline.sent(frame, start);
            timeline.saw(shown(start, 5000, frame, frame, frame));
        }
        timeline.pause();
        // The old frame is still there when the first new one is on its way.
        timeline.sent(11, start);
        timeline.saw(shown(start, 5000, 10, 10, 1010));
        for frame in 11..=20 {
            timeline.sent(frame, start);
            timeline.saw(shown(start, 5000, frame, frame + 1000, frame + 1000));
        }
        assert_eq!((timeline.frames.count, timeline.frames.longest), (18, 5 * MS));
    }

    #[test]
    fn without_a_word_from_the_display_the_beginnings_of_frames_count() {
        let (mut timeline, start) = (Timeline::default(), Instant::now());
        assert_eq!(timeline.to_string(), "nothing could be measured");
        for frame in 0..10 {
            timeline.worked(start + frame * 4 * MS, MS, 2 * MS);
        }
        timeline.pause();
        timeline.worked(start + 1000 * MS, MS, 2 * MS);
        assert_eq!(
            timeline.to_string(),
            "a frame begun every 4.00 ms (99 % within 4.00, longest 4.00), and the display says nothing, the processor at work \
             for 1.00 ms (99 % within 1.00, longest 1.00), the graphics card for 2.00 ms (99 % within 2.00, longest 2.00)"
        );
    }
}
