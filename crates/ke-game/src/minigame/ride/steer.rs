//! How the player steers: beside the track in a race, or the barrels of the turret.

use ke_math::Vec3;
use ke_reflect::Reflect;

use super::clips::STEP;

/// What moves the player, in metres or degrees and per second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameSteering")]
pub struct Steering {
    /// How fast it goes.
    pub velocity: Vec3,
    /// How far it has gone, without any limits.
    pub position: Vec3,
    /// What the player asked for in the last step, from -1 to 1 along each axis.
    pub asked: Vec3,
}

impl Steering {
    /// Goes on by a step (K1 0x00670a90, 0x00670fb0, K2 0x0083c620).
    ///
    /// What the player asks for pulls with the `acceleration`, and a drag holds against it, so that it never gets faster
    /// than `top`. The original works this out in four parts, as Runge and Kutta did, and takes the wish of the step before
    /// for the first part and the mean of both for the middle ones.
    #[must_use]
    pub(super) fn step(self, asked: Vec3, acceleration: f32, top: f32) -> Self {
        let pull = |velocity: Vec3, asked: Vec3| asked * acceleration - velocity * (acceleration / top);
        let between = (self.asked + asked) * 0.5;
        let first = (pull(self.velocity, self.asked), self.velocity);
        let part = |last: (Vec3, Vec3), share: f32, asked: Vec3| {
            let velocity = self.velocity + last.0 * (STEP * share);
            (pull(velocity, asked), velocity)
        };
        let second = part(first, 0.5, between);
        let third = part(second, 0.5, between);
        let fourth = part(third, 1.0, asked);
        let sum =
            |of: fn((Vec3, Vec3)) -> Vec3| (of(first) + (of(second) + of(third)) * 2.0 + of(fourth)) * (STEP / 6.0);
        Self { velocity: self.velocity + sum(|part| part.0), position: self.position + sum(|part| part.1), asked }
    }
}

/// How far a swoop leans into a curve. It shows in the clips `BankL_01` to `BankR_10`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameLean")]
pub struct Lean {
    /// The seconds that the player has steered to one side, 0.255 at most. Above 0 it is to the right.
    amount: f32,
    /// Whether it swings back.
    returns: bool,
    /// The step of the lean that shows, from -10 to 10.
    level: i32,
}

impl Lean {
    /// From these amounts on the next clip shows (K1 0x006710e0).
    const LEVELS: [f32; 10] = [0.021, 0.042, 0.071, 0.1, 0.135, 0.17, 0.2, 0.23, 0.24, 0.25];

    /// Goes on by a step. The clip that has to show, when it is another one (K1 0x006710e0, 0x0066ce60, K2 0x0083d650).
    pub(super) fn step(&mut self, asked: f32) -> Option<String> {
        // The side counts as it was before this step.
        let side = if self.amount >= 0.0 { 1.0 } else { -1.0 };
        let change = STEP * asked;
        if asked != 0.0 {
            self.returns = false;
            if self.amount * asked <= 0.0 {
                self.amount = change;
            } else if self.amount.abs() < 0.25 {
                let amount = self.amount + change;
                self.amount = if amount.abs() < 0.25 { amount } else { 0.255_f32.copysign(amount) };
            }
        } else if self.amount != 0.0 {
            if !self.returns {
                self.amount = side * Self::rounded(self.amount.abs());
                self.returns = true;
            }
            self.amount = if self.amount.abs() < STEP { 0.0 } else { self.amount - side * STEP };
        }
        let level = Self::LEVELS.partition_point(|from| *from <= self.amount.abs()) as i32 * side as i32;
        if level == self.level {
            return None;
        }
        self.level = level;
        Some(match level {
            0 => "Ready_01".to_owned(),
            1.. => format!("BankR_{level:02}"),
            _ => format!("BankL_{:02}", -level),
        })
    }

    /// When the player lets go just above some of the levels, the original puts it at the level first.
    fn rounded(amount: f32) -> f32 {
        match amount {
            0.23..0.235 => 0.235,
            0.17..0.175 => 0.175,
            0.1..0.105 => 0.105,
            0.042..0.047 => 0.042,
            _ => amount,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(steps: usize, asked: f32) -> Steering {
        (0..steps).fold(Steering::default(), |now, _| now.step(Vec3::X * asked, 300.0, 100.0))
    }

    #[test]
    fn the_player_comes_up_to_the_top_speed_and_no_faster() {
        let first = hold(1, 1.0).velocity.x;
        assert!((2.0..3.0).contains(&first), "half of the first step still has the wish before: {first}");
        let now = hold(120, 1.0);
        assert!((99.0..=100.0).contains(&now.velocity.x), "{now:?}");
        assert_eq!(hold(120, -1.0).position, -now.position);
        let (mut slows, mut last) = (now, now.velocity.x);
        for _ in 0..60 {
            slows = slows.step(Vec3::ZERO, 300.0, 100.0);
            assert!((0.0..last).contains(&slows.velocity.x));
            last = slows.velocity.x;
        }
        assert!(last < 6.0, "{last}");
    }

    /// The exact answer for a wish that begins with the first step: v = top (1 - e^(-a t / top)).
    #[test]
    fn the_steps_follow_the_exact_curve() {
        let mut now = Steering { asked: Vec3::X, ..Steering::default() };
        for step in 1..=60 {
            now = now.step(Vec3::X, 300.0, 100.0);
            let exact = 100.0 * (1.0 - (-3.0 * f64::from(step) / 60.0).exp());
            assert!((f64::from(now.velocity.x) - exact).abs() < 1e-3, "step {step}: {} {exact}", now.velocity.x);
        }
    }

    fn levels(lean: &mut Lean, steps: usize, asked: f32) -> Vec<String> {
        (0..steps).filter_map(|_| lean.step(asked)).collect()
    }

    #[test]
    fn a_swoop_leans_level_by_level_and_swings_back() {
        let mut lean = Lean::default();
        let right = levels(&mut lean, 30, 1.0);
        assert_eq!(right.first().map(String::as_str), Some("BankR_01"));
        assert_eq!(right.last().map(String::as_str), Some("BankR_10"));
        let back = levels(&mut lean, 30, 0.0);
        assert_eq!(back.last().map(String::as_str), Some("Ready_01"));
        assert!(back.iter().all(|clip| clip.starts_with("BankR") || clip == "Ready_01"), "{back:?}");
        assert_eq!(levels(&mut lean, 30, 0.0), [""; 0], "it stays upright");
        assert_eq!(levels(&mut lean, 2, -1.0), ["BankL_01"]);
    }
}
