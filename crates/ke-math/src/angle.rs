//! Sine, cosine and the arctangent from plain arithmetic.
//!
//! Those of the standard library call the system's, which takes another way on processors with fused multiplication and
//! then ends in other bits. A game that is played back on another machine needs the same ones.

use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, FRAC_PI_6, PI};

/// The sine and the cosine of an angle in radians.
///
/// Computed in 64 bits: rounded to 32, a result is as good as exact. Angles of more than a million turns lose digits.
pub fn sin_cos(angle: f64) -> (f64, f64) {
    // π/2 in two parts. The first has so few digits that its product with a number of quarters is exact.
    const HIGH: f64 = f64::from_bits(0x3ff9_21fb_5440_0000);
    const LOW: f64 = FRAC_PI_2 - HIGH + 6.123_233_995_736_766e-17;
    // How many quarters of a turn it is, and what is left, from -π/4 to π/4.
    let quarters = (angle * FRAC_2_PI + 0.5_f64.copysign(angle)) as i64;
    let rest = angle - quarters as f64 * HIGH - quarters as f64 * LOW;
    let square = rest * rest;
    let sin = rest * SIN.iter().fold(1.0, |sum, factor| 1.0 - sum * square * factor);
    let cos = COS.iter().fold(1.0, |sum, factor| 1.0 - sum * square * factor);
    match quarters & 3 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

/// The angle of the direction (`x`, `y`) in radians, against the clock from +X, from -π to π. That of no direction is 0.
pub fn atan2(y: f64, x: f64) -> f64 {
    let (across, along) = (y.abs(), x.abs());
    let to_axis = match (across < along, across == 0.0) {
        (true, _) => atan(across / along),
        (false, false) => FRAC_PI_2 - atan(along / across),
        (false, true) => 0.0,
    };
    let angle = if x < 0.0 { PI - to_axis } else { to_axis };
    angle.copysign(y)
}

/// The angle whose cosine this is, in radians, from 0 to π.
pub fn acos(cosine: f64) -> f64 {
    atan2(((1.0 - cosine) * (1.0 + cosine)).max(0.0).sqrt(), cosine)
}

/// The arctangent of a number from 0 to 1.
fn atan(tangent: f64) -> f64 {
    const SQRT_3: f64 = 1.732_050_807_568_877_2;
    // Close to 0 the series needs few terms. What is above the tangent of π/12 is measured from π/6.
    let (from, rest) = if tangent > 2.0 - SQRT_3 {
        (FRAC_PI_6, (tangent * SQRT_3 - 1.0) / (tangent + SQRT_3))
    } else {
        (0.0, tangent)
    };
    from + rest * ATAN.iter().fold(0.0, |sum, factor| factor - sum * rest * rest)
}

/// The factors of the power series, the last first: 1/(16·17), 1/(14·15) and so on.
const SIN: [f64; 8] = products(17);

/// 1/(17·18), 1/(15·16) and so on.
const COS: [f64; 9] = products(18);

/// 1/29, 1/27 and so on.
const ATAN: [f64; 15] = {
    let mut factors = [0.0; 15];
    let mut i = 0;
    while i < 15 {
        factors[i] = 1.0 / (29 - 2 * i) as f64;
        i += 1;
    }
    factors
};

const fn products<const N: usize>(last: usize) -> [f64; N] {
    let mut factors = [0.0; N];
    let mut i = 0;
    while i < N {
        let n = last - 2 * i;
        factors[i] = 1.0 / (n * (n - 1)) as f64;
        i += 1;
    }
    factors
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Angles from -100 to 100.
    fn angles() -> impl Iterator<Item = f64> {
        (-20_000..=20_000).map(|i| f64::from(i) / 200.0)
    }

    #[test]
    fn agrees_with_the_system() {
        for angle in angles() {
            let (sin, cos) = sin_cos(angle);
            assert!((sin - angle.sin()).abs() < 1e-15 && (cos - angle.cos()).abs() < 1e-15, "{angle}: {sin} {cos}");
            assert_eq!([sin as f32, cos as f32], [angle.sin() as f32, angle.cos() as f32], "{angle}");
            let (y, x) = (angle.sin() * 3.0, angle.cos() * 3.0);
            assert!((atan2(y, x) - y.atan2(x)).abs() < 1e-15, "{angle}");
            assert!((acos(cos) - angle.cos().acos()).abs() < 1e-7, "{angle}");
        }
        for i in -1000..=1000 {
            let cosine = f64::from(i) / 1000.0;
            assert!((acos(cosine) - cosine.acos()).abs() < 1e-15, "{cosine}");
        }
    }

    #[test]
    fn knows_the_axes() {
        assert_eq!(
            [atan2(0.0, 1.0), atan2(1.0, 0.0), atan2(0.0, -1.0), atan2(-1.0, 0.0)],
            [0.0, FRAC_PI_2, PI, -FRAC_PI_2]
        );
        assert_eq!([atan2(0.0, 0.0), acos(1.0), acos(-1.0), acos(1.5)], [0.0, 0.0, PI, 0.0]);
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
        assert!(sin_cos(f64::NAN).0.is_nan() && atan2(f64::NAN, 1.0).is_nan());
    }

    /// The sum of the bits of many results. Another machine that gets another sum computes differently.
    #[test]
    fn gives_the_same_bits_everywhere() {
        let sum = angles().fold(0_u64, |sum, angle| {
            let (sin, cos) = sin_cos(angle);
            sum.rotate_left(1) ^ sin.to_bits() ^ cos.to_bits() ^ atan2(sin, angle).to_bits()
        });
        assert_eq!(sum, 0x5535_94db_be52_db8e);
    }
}
