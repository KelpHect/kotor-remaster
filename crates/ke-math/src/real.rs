//! Sine, arc tangent, logarithm and their kin, with the same bits on every machine.
//!
//! Those of the standard library come from Windows, and their last bits can change with it. These use only what IEEE 754
//! defines to the last bit: add, subtract, multiply, divide and the square root. They are off by a few units in the last
//! place of 64 bits, so a result rounded to 32 bits is nearly always the closest one. Use them wherever a result reaches
//! the simulation.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The sine and the cosine of an angle in radians.
pub fn sin_cos(x: f64) -> (f64, f64) {
    // A quarter turn in three parts. The first two have 25 bits each, so taking away up to 2^28 of them is exact.
    const PARTS: [f64; 3] = [1.570_796_310_901_641_8, 1.589_325_471_229_585_7e-8, 6.123_233_995_736_766e-17];
    if x == 0.0 {
        return (x, 1.0);
    }
    if !x.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    // Beyond that, the remainder by a rounded turn is good enough: the angle itself is rounded to more than a millionth.
    let x = if x.abs() < 4e8 { x } else { x % TAU };
    let quarters = (x / FRAC_PI_2).round();
    let r = PARTS.iter().fold(x, |rest, part| rest - quarters * part);
    let (sin, cos) = (r * series(&SINE, r * r), series(&COSINE, r * r));
    match quarters.rem_euclid(4.0) {
        0.0 => (sin, cos),
        1.0 => (cos, -sin),
        2.0 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

/// The sine of an angle in radians.
pub fn sin(x: f64) -> f64 {
    sin_cos(x).0
}

/// The cosine of an angle in radians.
pub fn cos(x: f64) -> f64 {
    sin_cos(x).1
}

/// The tangent of an angle in radians.
pub fn tan(x: f64) -> f64 {
    let (sin, cos) = sin_cos(x);
    sin / cos
}

/// The angle in radians whose tangent is `x`, from -π/2 to π/2.
pub fn atan(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 {
        return x;
    }
    if x.abs() > 1.0 {
        return FRAC_PI_2.copysign(x) - atan(1.0 / x);
    }
    // Halving the angle three times brings the tangent below 0.1, where the series ends soon.
    let t = (0..3).fold(x, |t, _| t / (1.0 + (1.0 + t * t).sqrt()));
    8.0 * t * series(&ODD, -t * t)
}

/// The angle in radians from the X axis to the point (`x`, `y`), from -π to π.
pub fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    // Two infinite sides are as long as each other.
    let (y, x) = if x.is_infinite() && y.is_infinite() { (1f64.copysign(y), 1f64.copysign(x)) } else { (y, x) };
    if y.abs() > x.abs() {
        FRAC_PI_2.copysign(y) - atan(x / y)
    } else if x.is_sign_negative() {
        PI.copysign(y) + if y == 0.0 { 0.0 } else { atan(y / x) }
    } else if y == 0.0 {
        y
    } else {
        atan(y / x)
    }
}

/// The angle in radians whose sine is `x`, from -π/2 to π/2. Not a number outside of -1 to 1.
pub fn asin(x: f64) -> f64 {
    atan2(x, ((1.0 - x) * (1.0 + x)).sqrt())
}

/// The angle in radians whose cosine is `x`, from 0 to π. Not a number outside of -1 to 1.
pub fn acos(x: f64) -> f64 {
    atan2(((1.0 - x) * (1.0 + x)).sqrt(), x)
}

/// The natural logarithm. Minus infinity for 0 and not a number below.
pub fn ln(x: f64) -> f64 {
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_nan() || x < 0.0 || x.is_infinite() {
        return if x > 0.0 { x } else { f64::NAN };
    }
    // x = m * 2^e with m around 1. Numbers too small to have all their bits are scaled up first.
    let (x, scale) = if x < f64::MIN_POSITIVE { (x * TWO_54, 54.0) } else { (x, 0.0) };
    let bits = x.to_bits();
    let mut m = f64::from_bits(bits & !(0x7ff << 52) | 1023 << 52);
    let mut e = (bits >> 52) as f64 - 1023.0 - scale;
    if m > std::f64::consts::SQRT_2 {
        m /= 2.0;
        e += 1.0;
    }
    let s = (m - 1.0) / (m + 1.0);
    e * LN_2[0] + (e * LN_2[1] + 2.0 * s * series(&ODD, s * s))
}

/// `e` to the power of `x`.
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 710.0 {
        return f64::INFINITY;
    }
    if x < -746.0 {
        return 0.0;
    }
    let twos = (x / std::f64::consts::LN_2).round();
    let r = x - twos * LN_2[0] - twos * LN_2[1];
    // In two steps, because 2^twos alone can be out of range when the result isn't.
    let half = (twos / 2.0).trunc();
    let power = |n: f64| f64::from_bits(((1023.0 + n) as u64) << 52);
    series(&EXPONENTIAL, r) * power(half) * power(twos - half)
}

/// `x` to the power of `y`, with the special cases of C's `pow`: not a number for a fraction of a negative number.
pub fn pow(x: f64, y: f64) -> f64 {
    if y == 0.0 || x == 1.0 {
        return 1.0;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    // Large numbers are all even.
    let odd = y.fract() == 0.0 && (y / 2.0).fract() != 0.0;
    let size = if x.abs() == 1.0 {
        1.0
    } else if y.is_infinite() {
        if (x.abs() > 1.0) == (y > 0.0) { f64::INFINITY } else { 0.0 }
    } else {
        exp(y * ln(x.abs()))
    };
    if x.is_sign_positive() {
        size
    } else if odd {
        -size
    } else if y.is_finite() && y.fract() != 0.0 && x != 0.0 && x.is_finite() {
        f64::NAN
    } else {
        size
    }
}

/// `terms[0] + terms[1] * x + terms[2] * x² + ...`
fn series(terms: &[f64], x: f64) -> f64 {
    terms.iter().rev().fold(0.0, |sum, term| term + x * sum)
}

// Each list ends where the next term would be below 2^-58 of the sum.

/// 1, -1/3!, 1/5!, ...
const SINE: [f64; 9] = factorials(1, 2, -1.0);
/// 1, -1/2!, 1/4!, ...
const COSINE: [f64; 10] = factorials(0, 2, -1.0);
/// 1, 1/1!, 1/2!, ...
const EXPONENTIAL: [f64; 16] = factorials(0, 1, 1.0);

/// `1 / n!` for `n` from `first` on, each `step` further, times a sign that every term changes again.
const fn factorials<const N: usize>(first: usize, step: usize, sign: f64) -> [f64; N] {
    let mut terms = [1.0; N];
    let mut index = 1;
    while index < N {
        let n = first + step * index;
        let factor = if step == 2 { n * (n - 1) } else { n };
        terms[index] = sign * terms[index - 1] / factor as f64;
        index += 1;
    }
    terms
}

/// 1, 1/3, 1/5, ...
const ODD: [f64; 12] = {
    let mut terms = [0.0; 12];
    let mut index = 0;
    while index < 12 {
        terms[index] = 1.0 / (2 * index + 1) as f64;
        index += 1;
    }
    terms
};

/// ln 2 in two parts. The first has 32 bits, so a multiple of it is exact.
const LN_2: [f64; 2] = [0.693_147_180_369_123_8, 1.908_214_929_270_587_7e-10];
const TWO_54: f64 = 18_014_398_509_481_984.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers of every size, in steps that hit no pattern.
    fn numbers(from: f64, to: f64) -> impl Iterator<Item = f64> {
        (0..4_000).map(move |step| from + (to - from) * (f64::from(step) * 0.618_033_988_749_894_9).fract())
    }

    #[track_caller]
    fn close(ours: f64, theirs: f64, what: &str) {
        let error = (ours - theirs).abs();
        assert!(error <= 1e-14 * theirs.abs().max(0.01), "{what}: {ours} instead of {theirs}");
    }

    #[test]
    fn agree_with_the_standard_library() {
        for x in numbers(-1e6, 1e6).chain(numbers(-7.0, 7.0)) {
            close(sin(x), x.sin(), &format!("sin {x}"));
            close(cos(x), x.cos(), &format!("cos {x}"));
            close(atan(x), x.atan(), &format!("atan {x}"));
            close(atan2(x, 3.5), x.atan2(3.5), &format!("atan2 {x}, 3.5"));
            close(atan2(-0.7, x), (-0.7f64).atan2(x), &format!("atan2 -0.7, {x}"));
        }
        for x in numbers(-1.0, 1.0) {
            close(asin(x), x.asin(), &format!("asin {x}"));
            close(acos(x), x.acos(), &format!("acos {x}"));
            close(tan(x), x.tan(), &format!("tan {x}"));
        }
        for x in numbers(1e-9, 9.0).chain(numbers(1.0, 1e30)) {
            close(ln(x), x.ln(), &format!("ln {x}"));
            close(pow(x, 0.7), x.powf(0.7), &format!("{x} ^ 0.7"));
            close(pow(x, -1.3), x.powf(-1.3), &format!("{x} ^ -1.3"));
        }
        for x in numbers(-700.0, 700.0).chain(numbers(-1.0, 1.0)) {
            close(exp(x) / x.exp(), 1.0, &format!("exp {x}"));
        }
    }

    #[test]
    fn a_right_angle_has_the_cosine_of_its_rounding_error() {
        assert_eq!(cos(FRAC_PI_2), 6.123_233_995_736_766e-17);
        assert_eq!(sin(PI), 1.224_646_799_147_353_2e-16);
        assert_eq!((sin(0.0), cos(0.0)), (0.0, 1.0));
    }

    #[test]
    fn a_huge_angle_still_has_a_sine() {
        for x in [4e8, -7.3e11, 1e20, 5.9e36, f64::MAX, f64::MIN] {
            let (sin, cos) = sin_cos(x);
            assert!((sin * sin + cos * cos - 1.0).abs() < 1e-14, "{x}: {sin}, {cos}");
        }
        assert!((sin(1e9) - 1e9f64.sin()).abs() < 1e-7);
    }

    #[test]
    fn edges_are_those_of_c() {
        assert!(sin(-0.0).is_sign_negative() && tan(-0.0).is_sign_negative());
        for (y, x) in [(0.0, 1.0), (0.0, -1.0), (-0.0, -1.0), (-0.0, 1.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 0.0)] {
            assert_eq!(atan2(y, x), y.atan2(x), "atan2 {y}, {x}");
            assert_eq!(atan2(y, x).is_sign_negative(), y.atan2(x).is_sign_negative(), "atan2 {y}, {x}");
        }
        let infinite = f64::INFINITY;
        for (y, x) in [(infinite, infinite), (infinite, -infinite), (1.0, -infinite), (-infinite, 2.0)] {
            assert_eq!(atan2(y, x), y.atan2(x), "atan2 {y}, {x}");
        }
        assert!([sin(infinite), acos(1.5), ln(-1.0), pow(-8.0, 0.5), exp(f64::NAN)].iter().all(|x| x.is_nan()));
        assert_eq!([ln(0.0), ln(infinite), ln(1.0)], [-infinite, infinite, 0.0]);
        assert_eq!([exp(1000.0), exp(-1000.0), exp(0.0)], [infinite, 0.0, 1.0]);
        for (x, y) in
            [(0.0, 2.0), (0.0, -2.0), (-2.0, 3.0), (-2.0, 4.0), (-1.0, infinite), (0.5, infinite), (2.0, -infinite)]
        {
            close_or_same(pow(x, y), x.powf(y), &format!("{x} ^ {y}"));
        }
    }

    #[track_caller]
    fn close_or_same(ours: f64, theirs: f64, what: &str) {
        if ours != theirs {
            close(ours, theirs, what);
        }
    }

    #[test]
    fn the_bits_never_change() {
        // Computed once with these functions. Another value means that recorded sessions no longer replay.
        let bits = [sin(1.0), cos(100.0), tan(0.3), atan(2.0), acos(0.3), ln(10.0), exp(1.5), pow(3.0, 0.37)];
        let expected = [
            0x3fea_ed54_8f09_0cee,
            0x3feb_981d_bf66_5fe0,
            0x3fd3_cc2a_44e2_9997,
            0x3ff1_b6e1_92eb_be44,
            0x3ff4_41f5_ecbe_ef58,
            0x4002_6bb1_bbb5_5516,
            0x4011_ed3f_e64f_c541,
            0x3ff8_0647_67aa_de00,
        ];
        assert_eq!(bits.map(f64::to_bits), expected);
    }
}
