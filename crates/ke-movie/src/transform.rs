/// Turns the coefficients of a block into its samples: an inverse cosine transform in whole numbers (0x3001f4d0).
///
/// The coefficients are in rows, and carry the scale factors of the transform already. Samples are cut to 8 bits and not
/// limited to them, like in the original.
pub(crate) fn transform(coefficients: &[i32; 64]) -> [u8; 64] {
    let (rows, _) = coefficients.as_chunks::<8>();
    let mut lines = [[0; 8]; 8];
    lines.copy_from_slice(rows);
    let columns = pass(&transpose(&pass(&lines)));
    let mut samples = [0; 64];
    for (row, samples) in samples.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        for (sample, column) in samples.iter_mut().zip(&columns) {
            *sample = ((column[row] as u16).wrapping_add(127) >> 8) as u8;
        }
    }
    samples
}

fn transpose(lines: &[[i32; 8]; 8]) -> [[i32; 8]; 8] {
    std::array::from_fn(|row| std::array::from_fn(|column| lines[column][row]))
}

/// The transform in one direction, for 8 sets of values side by side: value `k` of set `i` is `input[k][i]`.
#[inline(always)]
fn pass(input: &[[i32; 8]; 8]) -> [[i32; 8]; 8] {
    /// Multiplies with a constant in units of 1/2048.
    #[inline(always)]
    fn times(value: i32, factor: i32) -> i32 {
        value.wrapping_mul(factor) >> 11
    }
    const SQRT_2: i32 = 2896;
    let mut output = [[0; 8]; 8];
    for i in 0..8 {
        // Sums wrap like the original's, which only matters for damaged files.
        let [plus, minus] = [i32::wrapping_add, i32::wrapping_sub];

        let (sum_04, difference_04) = (plus(input[0][i], input[4][i]), minus(input[0][i], input[4][i]));
        let sum_26 = plus(input[2][i], input[6][i]);
        let turned_26 = minus(times(minus(input[2][i], input[6][i]), SQRT_2), sum_26);
        let even = [
            plus(sum_04, sum_26),
            plus(difference_04, turned_26),
            minus(difference_04, turned_26),
            minus(sum_04, sum_26),
        ];

        let (sum_35, difference_53) = (plus(input[5][i], input[3][i]), minus(input[5][i], input[3][i]));
        let (sum_17, difference_17) = (plus(input[1][i], input[7][i]), minus(input[1][i], input[7][i]));
        let both = times(plus(difference_17, difference_53), 3784);
        let odd_0 = plus(sum_17, sum_35);
        let odd_1 = minus(plus(both, times(difference_53, -5352)), odd_0);
        let odd_2 = minus(times(minus(sum_17, sum_35), SQRT_2), odd_1);
        let odd_3 = minus(plus(odd_2, times(difference_17, 2217)), both);
        // The fourth difference has the opposite sign of the others.
        let odd = [odd_0, odd_1, odd_2, odd_3.wrapping_neg()];

        for (k, (even, odd)) in even.into_iter().zip(odd).enumerate() {
            output[k][i] = plus(even, odd);
            output[7 - k][i] = minus(even, odd);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    /// Every one of the 64 patterns that a block is made of, against the definition of the transform.
    #[test]
    fn single_coefficients_give_their_cosines() {
        let wave = |k: usize, at: usize| (PI * k as f64 * (2 * at + 1) as f64 / 16.0).cos();
        // The part of the scale factors that belongs to the transform.
        let factor = |k: usize| if k == 0 { 1.0 } else { 2_f64.sqrt() * (PI * k as f64 / 16.0).cos() };
        let part = |k: usize| if k == 0 { 1.0 } else { 2_f64.sqrt() };
        for (down, right) in (0..64).map(|place| (place / 8, place % 8)) {
            for size in [-700.0, -60.0, 200.0, 900.0] {
                let mut coefficients = [0; 64];
                coefficients[0] = 128 * 256;
                coefficients[8 * down + right] += (size * 32.0 * factor(down) * factor(right)).round() as i32;
                let samples = transform(&coefficients);
                for (y, x) in (0..64).map(|place| (place / 8, place % 8)) {
                    let exact = 128.0 + size / 8.0 * part(down) * part(right) * wave(down, y) * wave(right, x);
                    let sample = f64::from(samples[8 * y + x]);
                    let error = (sample - exact).rem_euclid(256.0);
                    let error = error.min(256.0 - error);
                    assert!(error < 1.6, "{size} at {down}, {right}: {sample} at {y}, {x} instead of {exact}");
                }
            }
        }
    }

    #[test]
    fn samples_round_like_the_original_and_wrap() {
        for (mean, sample) in [(0, 0), (128, 0), (129, 1), (-128, 255), (-129, 255), (256 * 255, 255), (256 * 256, 0)] {
            let mut coefficients = [0; 64];
            coefficients[0] = mean;
            assert_eq!(transform(&coefficients), [sample; 64], "a block of {mean} / 256");
        }
    }
}
