//! How the original places sounds between the ears. Listener and sounds are in the space of the game: metres, Z up.

use std::f32::consts::{FRAC_1_SQRT_2, PI};

use ke_frame::{Listener, Reach};
use ke_math::Vec3;

use crate::mixer::Level;

/// What is heard of a short sound of full level in K1, as "Miles Fast 2D Positional Audio" does it (`msssoft.m3d` 0x22401060).
///
/// `hidden` is how much of it walls keep away, from 0 to 1.
pub(crate) fn between_ears(listener: &Listener, place: Vec3, reach: Reach, hidden: f32) -> Level {
    let (direction, distance) = towards(listener, place);
    let mut volume = falloff(distance, reach);
    // 0 is right, 1 is left.
    let side = angle(listener.forward.cross(listener.up), direction) / PI;
    if listener.forward.dot(direction) < 0.0 {
        volume *= 0.75;
    }
    let ears = [side * volume, (1.0 - side) * volume];
    // Walls don't keep away what the room echoes.
    Level { ears: ears.map(|ear| ear * (1.0 - hidden)), room: loudness(ears), toward: None }
}

/// What is heard of a short sound of full level in K2, as Miles 9 does it (`Mss32.dll` 0x10015ec0).
///
/// It imagines a speaker on each side in front of the listener, and one behind because nothing else would be there. Each
/// one gets the more, the smaller the angle to the sound is. What the last one gets goes to the others.
pub(crate) fn between_speakers(listener: &Listener, place: Vec3, reach: Reach, hidden: f32) -> Level {
    let (direction, distance) = towards(listener, place);
    let volume = falloff(distance, reach);
    let (ahead, right) = (listener.forward, listener.forward.cross(listener.up));
    // This one is only heard where no direction is left.
    let mut ears = [FRAC_1_SQRT_2; 2];
    if distance > 1e-4 {
        let closeness = [ahead - right, ahead + right, -ahead].map(|speaker| PI - angle(speaker, direction));
        let sum: f32 = closeness.iter().sum();
        let [left, right, behind] = closeness.map(|closeness| (closeness.powi(3) / sum).sqrt());
        ears = [left, right].map(|ear| ((ear + behind / 6.0) / 3.0_f32.sqrt()).min(1.0));
    }
    // A sound in the middle of its own two channels has this much in each (0x10019280).
    let middle = 0.5_f32.powf(0.3);
    Level { ears: ears.map(|ear| ear * middle * volume * (1.0 - hidden)), room: volume, toward: None }
}

/// Where a place lies, and how far away it is.
fn towards(listener: &Listener, place: Vec3) -> (Vec3, f32) {
    let away = place - listener.place;
    (away.normalize_or_zero(), away.length())
}

/// The angle between two directions, where the second one has the length 1 or is none.
fn angle(a: Vec3, b: Vec3) -> f32 {
    a.normalize_or_zero().dot(b).clamp(-1.0, 1.0).acos()
}

/// How loud Miles leaves a sound at this distance. Each doubling takes half of it.
fn falloff(distance: f32, reach: Reach) -> f32 {
    let near = reach.near.max(1e-4);
    match distance {
        _ if distance > reach.far => 0.0,
        _ if distance > near + 1e-4 => near / distance,
        _ => 1.0,
    }
}

/// What is heard of a streamed sound of full level, as the games do it themselves (K1 0x005dc560, K2 0x0070e2e0).
pub(crate) fn stream(listener: &Listener, place: Vec3, reach: Reach, hidden: f32) -> Level {
    // The games take these for sounds without a place.
    if place == Vec3::ZERO || reach.far <= 0.0 || reach.near >= reach.far {
        return Level { ears: [1.0; 2], ..Level::SILENT };
    }
    let (direction, distance) = towards(listener, place);
    let mut volume = if distance > reach.near { (reach.far - distance) / (reach.far - reach.near) } else { 1.0 };
    let forward = listener.forward.normalize_or_zero();
    let ahead = direction.x * forward.x + direction.y * forward.y;
    let is_right = match (forward.y > 0.0, direction.y > 0.0, direction.y >= 0.0) {
        (true, true, _) => forward.x < direction.x,
        (true, false, _) => forward.x > -direction.x,
        (false, _, true) => forward.x < -direction.x,
        (false, _, false) => forward.x > direction.x,
    };
    let half = ahead.abs() / 2.0;
    let pan = if is_right { 1.0 - half } else { half }.clamp(0.05, 0.95);
    if ahead < 0.0 {
        volume *= 1.0 + ahead / 8.0;
    }
    let volume = (volume * (1.0 - hidden)).clamp(0.0, 1.0);
    // Miles makes both ears this loud for a place between them (`Mss32.dll` 0x2112a940).
    Level { ears: [volume * (1.0 - pan).powf(0.3), volume * pan.powf(0.3)], room: volume, toward: None }
}

/// The same sound for headphones: as strong as both ears together had it, and with its direction for the model of the head.
pub(crate) fn for_headphones(level: Level, listener: &Listener, place: Vec3) -> Level {
    let (direction, distance) = towards(listener, place);
    let [left, right] = level.ears;
    let axes = [listener.forward.cross(listener.up), listener.up, listener.forward];
    let toward =
        if distance > 1e-4 { axes.map(|axis| axis.normalize_or_zero().dot(direction)) } else { [0.0, 0.0, 1.0] };
    Level { ears: [((left * left + right * right) / 2.0).sqrt(); 2], toward: Some(toward), ..level }
}

/// The volume from which the law above gives these two ears (`Mss32.dll` 0x2112a800).
fn loudness(ears: [f32; 2]) -> f32 {
    ears.map(|ear| ear.powf(1.0 / 0.3)).into_iter().sum::<f32>().powf(0.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REACH: Reach = Reach { near: 5.0, far: 20.0 };

    /// Looks north.
    fn listener() -> Listener {
        Listener { place: Vec3::new(10.0, 10.0, 1.0), forward: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) }
    }

    fn at(x: f32, y: f32) -> Vec3 {
        listener().place + Vec3::new(x, y, 0.0)
    }

    fn close(level: Level, ears: [f32; 2]) {
        for (ear, expected) in level.ears.into_iter().zip(ears) {
            assert!((ear - expected).abs() < 1e-5, "{level:?} instead of {ears:?}");
        }
    }

    #[test]
    fn short_sounds_are_shared_between_the_ears_by_their_angle() {
        let heard = |x, y| between_ears(&listener(), at(x, y), REACH, 0.0);
        close(heard(0.0, 3.0), [0.5, 0.5]);
        close(heard(3.0, 0.0), [0.0, 1.0]);
        close(heard(-3.0, 0.0), [1.0, 0.0]);
        close(heard(3.0, 3.0), [0.25, 0.75]);
        close(heard(0.0, -3.0), [0.375, 0.375]);
        close(heard(0.0, 0.0), [0.5, 0.5]);
    }

    #[test]
    fn short_sounds_lose_half_with_each_doubling_of_the_distance() {
        let heard = |y| between_ears(&listener(), at(0.0, y), REACH, 0.0);
        close(heard(5.0), [0.5, 0.5]);
        close(heard(10.0), [0.25, 0.25]);
        close(heard(20.0), [0.125, 0.125]);
        assert_eq!(heard(20.01), Level::SILENT);
    }

    #[test]
    fn walls_keep_away_the_sound_but_not_its_echo() {
        let open = between_ears(&listener(), at(3.0, 0.0), REACH, 0.0);
        let hidden = between_ears(&listener(), at(3.0, 0.0), REACH, 0.4);
        close(hidden, [0.0, 0.6]);
        assert!((hidden.room - 1.0).abs() < 1e-5 && hidden.room == open.room);
        let ahead = between_ears(&listener(), at(0.0, 3.0), REACH, 0.0);
        assert!((ahead.room - 0.5 / 0.5_f32.powf(0.3)).abs() < 1e-5);
    }

    #[test]
    fn the_second_game_never_leaves_an_ear_either() {
        let heard = |x, y| between_speakers(&listener(), at(x, y), REACH, 0.0);
        let middle = 0.5_f32.powf(0.3);
        // Ahead each speaker is 45 degrees away and the one behind as far as possible: of 3/4, 3/4 and 0 of half a circle
        // the power of 3 and the sum give the square root of 27/96 times pi, over that of 3.
        let ahead = (27.0 / 96.0 * PI * PI / 3.0).sqrt();
        close(heard(0.0, 3.0), [ahead * middle; 2]);
        // On the right it is 1/4, 3/4 and 1/2, which is too much for the right ear.
        let [near, behind] = [1.0 / 96.0, 8.0 / 96.0].map(|part: f32| (part * PI * PI).sqrt());
        close(heard(3.0, 0.0), [(near + behind / 6.0) / 3.0_f32.sqrt() * middle, middle]);
        let [left, right] = [heard(-3.0, 0.0), heard(3.0, 0.0)].map(|level| level.ears);
        close(heard(-3.0, 0.0), [right[1], right[0]]);
        assert!(left[0] > left[1]);
        let back = (near + (64.0 / 96.0 * PI * PI).sqrt() / 6.0) / 3.0_f32.sqrt();
        close(heard(0.0, -3.0), [back * middle; 2]);
        close(heard(0.0, 10.0), [ahead * middle / 2.0; 2]);
        close(heard(0.0, 0.0), [FRAC_1_SQRT_2 * middle; 2]);
        assert_eq!(heard(0.0, 21.0), Level::SILENT);
        close(between_speakers(&listener(), at(0.0, 3.0), REACH, 0.5), [ahead * middle / 2.0; 2]);
    }

    #[test]
    fn streams_fade_in_a_straight_line_and_never_leave_an_ear() {
        let heard = |x, y, hidden| stream(&listener(), at(x, y), REACH, hidden);
        let ears = |pan: f32| [(1.0 - pan).powf(0.3), pan.powf(0.3)];
        close(heard(3.0, 0.0, 0.0), ears(0.95));
        close(heard(-3.0, 0.0, 0.0), ears(0.05));
        // Straight ahead and straight behind there is no side: both ears are the same.
        close(heard(0.0, 3.0, 0.0), ears(0.5));
        close(heard(0.0, -3.0, 0.0), ears(0.5).map(|ear| ear * 0.875));
        let half = FRAC_1_SQRT_2 / 2.0;
        close(heard(2.0, 2.0, 0.0), ears(1.0 - half));
        close(heard(-2.0, 2.0, 0.0), ears(half));
        close(heard(2.0, -2.0, 0.0), ears(1.0 - half).map(|ear| ear * (1.0 - half / 4.0)));
        close(heard(12.5, 0.0, 0.0), ears(0.95).map(|ear| ear / 2.0));
        close(heard(3.0, 0.0, 0.25), ears(0.95).map(|ear| ear * 0.75));
        assert_eq!(heard(25.0, 0.0, 0.0).ears, [0.0; 2]);
        assert!((heard(0.0, 12.5, 0.0).room - 0.5).abs() < 1e-5);
    }

    #[test]
    fn the_side_of_a_stream_is_right_wherever_the_listener_looks() {
        for turn in 0..16 {
            let angle = turn as f32 * std::f32::consts::TAU / 16.0 + 0.1;
            let forward = Vec3::new(angle.cos(), angle.sin(), 0.0);
            let right = forward.cross(Vec3::new(0.0, 0.0, 1.0));
            let listener = Listener { forward, ..listener() };
            for ahead in [-1.0, 1.0] {
                let level = stream(&listener, listener.place + (right + forward * ahead) * 2.0, REACH, 0.0);
                assert!(level.ears[1] > level.ears[0], "turned by {angle}");
                let level = stream(&listener, listener.place + (forward * ahead - right) * 2.0, REACH, 0.0);
                assert!(level.ears[0] > level.ears[1], "turned by {angle}");
            }
        }
    }

    #[test]
    fn headphones_get_the_strength_of_both_ears_and_a_direction() {
        let place = at(3.0, 3.0);
        let level = between_ears(&listener(), place, REACH, 0.2);
        let headphones = for_headphones(level, &listener(), place);
        let power = |level: Level| level.ears.map(|ear| ear * ear).iter().sum::<f32>();
        assert!((power(headphones) - power(level)).abs() < 1e-6 && headphones.room == level.room);
        let [right, up, ahead] = headphones.toward.expect("a direction");
        assert!((right - FRAC_1_SQRT_2).abs() < 1e-6 && (ahead - FRAC_1_SQRT_2).abs() < 1e-6 && up == 0.0);
        assert_eq!(for_headphones(level, &listener(), listener().place).toward, Some([0.0, 0.0, 1.0]));
    }

    #[test]
    fn streams_without_a_real_place_are_heard_in_full() {
        assert_eq!(stream(&listener(), Vec3::ZERO, REACH, 0.0).ears, [1.0; 2]);
        assert_eq!(stream(&listener(), at(3.0, 0.0), Reach { near: 5.0, far: 5.0 }, 0.0).ears, [1.0; 2]);
    }
}
