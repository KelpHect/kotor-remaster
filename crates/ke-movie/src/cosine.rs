use std::f64::consts::PI;

/// The inverse cosine transform `y[k] = sum of x[j] cos(pi j (k + 1/2) / n)` for a fixed power of two `n`.
///
/// It goes through a Fourier transform of `n / 2` complex numbers. Real and imaginary parts are kept apart, so that the
/// compiler can work on several at once.
#[derive(Debug)]
pub(crate) struct CosineTransform {
    /// `exp(-i pi k / 2n) / 2` for `k` up to `n / 2`.
    turns: Vec<[f32; 2]>,
    /// `exp(-2 pi i k / n)` for `k` below `n / 2`.
    roots: Vec<[f32; 2]>,
    /// The numbers of the Fourier transform, before and after each round.
    numbers: [Complex; 2],
}

#[derive(Clone, Debug)]
struct Complex {
    re: Vec<f32>,
    im: Vec<f32>,
}

impl CosineTransform {
    /// Prepares for `size` values, a power of two from 4 on.
    pub(crate) fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 4, "a transform of {size} values isn't supported");
        let half = size / 2;
        let turn = |k: usize, steps: usize, length: f64| {
            let (sin, cos) = (-2.0 * PI * k as f64 / steps as f64).sin_cos();
            [(cos * length) as f32, (sin * length) as f32]
        };
        let numbers = Complex { re: vec![0.0; half], im: vec![0.0; half] };
        Self {
            turns: (0..=half).map(|k| turn(k, 4 * size, 0.5)).collect(),
            roots: (0..half).map(|k| turn(k, size, 1.0)).collect(),
            numbers: [numbers.clone(), numbers],
        }
    }

    /// Transforms `values` and hands each result, times `scale`, to `output` with its place.
    pub(crate) fn run(&mut self, values: &[f32], scale: f32, mut output: impl FnMut(usize, f32)) {
        let size = 2 * self.roots.len();
        let half = size / 2;
        assert_eq!(values.len(), size, "the transform was made for another number of values");
        // The results in the order y[0], y[2], y[4], ..., y[5], y[3], y[1] are the real part of the Fourier transform of
        // x[k] exp(-i pi k / 2n). Only the part of that with mirrored halves, h, gives real numbers:
        let h = |k: usize| {
            let mirrored = if k == 0 { 0.0 } else { values[size - k] };
            product([values[k], mirrored], self.turns[k])
        };
        // Two real transforms, of the even and the odd places, fit into one of complex numbers.
        let [numbers, spare] = &mut self.numbers;
        for k in 0..half {
            let (near, far) = (h(k), h(half - k));
            let sum = [near[0] + far[0], near[1] - far[1]];
            let turned = product([near[0] - far[0], near[1] + far[1]], self.roots[k]);
            // Place 0 has only half of its value in h.
            numbers.re[k] = sum[0] - turned[1];
            numbers.im[k] = sum[1] + turned[0];
        }
        let first = values[0] * 0.5;
        numbers.re[0] += first;
        numbers.im[0] += first;

        fourier(numbers, spare, &self.roots);
        let numbers = &self.numbers[0];
        for (k, (even, odd)) in numbers.re.iter().zip(&numbers.im).enumerate() {
            // Place 2k and 2k + 1 of the order above.
            for (place, value) in [(2 * k, even), (2 * k + 1, odd)] {
                let place = if place < half { 2 * place } else { 2 * (size - place) - 1 };
                output(place, value * scale);
            }
        }
    }
}

#[inline(always)]
fn product(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}

/// The Fourier transform of `numbers` (Stockham's, which needs `spare` memory and puts the results in order by itself).
/// `roots` has those of twice as many numbers.
fn fourier(numbers: &mut Complex, spare: &mut Complex, roots: &[[f32; 2]]) {
    let count = numbers.re.len();
    let mut width = 1;
    while width < count {
        let Complex { re, im } = &*numbers;
        let ((re_a, re_b), (im_a, im_b)) = (re.split_at(count / 2), im.split_at(count / 2));
        let sources = re_a.chunks_exact(width).zip(re_b.chunks_exact(width));
        let sources = sources.zip(im_a.chunks_exact(width).zip(im_b.chunks_exact(width)));
        let targets = spare.re.chunks_exact_mut(2 * width).zip(spare.im.chunks_exact_mut(2 * width));
        for (i, (((re_a, re_b), (im_a, im_b)), (re, im))) in sources.zip(targets).enumerate() {
            let root = roots[2 * i * width];
            let ((re_sum, re_difference), (im_sum, im_difference)) = (re.split_at_mut(width), im.split_at_mut(width));
            for k in 0..width {
                (re_sum[k], im_sum[k]) = (re_a[k] + re_b[k], im_a[k] + im_b[k]);
                [re_difference[k], im_difference[k]] = product([re_a[k] - re_b[k], im_a[k] - im_b[k]], root);
            }
        }
        std::mem::swap(numbers, spare);
        width *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_definition() {
        for size in [4, 8, 512, 1024, 2048] {
            // Numbers without a pattern, from a multiplicative generator.
            let mut seed = 1_u32;
            let values: Vec<f32> = (0..size)
                .map(|_| {
                    seed = seed.wrapping_mul(48271) % 0x7fff_ffff;
                    seed as f32 / 0x7fff_ffff as f32 - 0.5
                })
                .collect();
            let mut results = vec![f32::NAN; size];
            CosineTransform::new(size).run(&values, 2.0, |place, value| results[place] = value);
            let largest = results.iter().fold(0.0, |largest: f32, value| largest.max(value.abs()));
            for (k, result) in results.iter().enumerate() {
                let turn = PI * (k as f64 + 0.5) / size as f64;
                let exact: f64 = values.iter().enumerate().map(|(j, x)| f64::from(*x) * (turn * j as f64).cos()).sum();
                let error = (f64::from(*result) - 2.0 * exact).abs();
                assert!(error < 1e-6 * f64::from(largest), "{size} values, place {k}: {result} is off by {error}");
            }
        }
    }
}
