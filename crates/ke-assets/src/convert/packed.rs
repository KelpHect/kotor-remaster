use ke_math::Vec4;

/// How far each number of 4 bits is on the way from the first colour of a block to the second, in 64ths.
const WAYS: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// Packs a picture of red, green, blue and alpha into blocks of 4 by 4 pixels in 16 bytes, as Direct3D reads BC7. Where a side
/// isn't a multiple of 4, the last row or column is repeated.
///
/// Of the eight ways to write a block it uses the one with two colours and 14 steps between them (mode 6), which is the best
/// single one for surfaces.
pub(super) fn pack(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let pixels = pixels.as_chunks::<4>().0;
    let mut packed = Vec::with_capacity(width.div_ceil(4) * height.div_ceil(4) * 16);
    for y in (0..height).step_by(4) {
        for x in (0..width).step_by(4) {
            let block = std::array::from_fn(|at| {
                pixels[(y + at / 4).min(height - 1) * width + (x + at % 4).min(width - 1)].map(f32::from)
            });
            packed.extend(pack_block(&block.map(Vec4::from_array)).to_le_bytes());
        }
    }
    packed
}

/// Two colours, each part with 7 bits and one more that all parts of a colour share.
#[derive(Clone, Copy)]
struct Ends([[u32; 4]; 2]);

impl Ends {
    fn nearest(ends: [Vec4; 2]) -> Self {
        Self(ends.map(|end| {
            let with = |last: u32| {
                let part = |part: f32| (((part - last as f32) / 2.0).round().clamp(0.0, 127.0) as u32) << 1 | last;
                end.to_array().map(part)
            };
            let miss = |color: &[u32; 4]| color.map(|part| part as f32).into_iter().zip(end.to_array());
            let miss = |color: &[u32; 4]| miss(color).map(|(a, b)| (a - b) * (a - b)).sum::<f32>();
            let [even, odd] = [with(0), with(1)];
            if miss(&even) <= miss(&odd) { even } else { odd }
        }))
    }

    fn color(&self, step: usize) -> Vec4 {
        let part = |at: usize| ((64 - WAYS[step]) * self.0[0][at] + WAYS[step] * self.0[1][at] + 32) >> 6;
        Vec4::from_array(std::array::from_fn(|at| part(at) as f32))
    }

    /// The step nearest to each pixel, and how far off they all are.
    fn steps(&self, block: &[Vec4; 16]) -> ([usize; 16], f32) {
        let colors: [Vec4; 16] = std::array::from_fn(|step| self.color(step));
        let mut all = 0.0;
        let steps = block.map(|pixel| {
            let misses = colors.iter().map(|color| (*color - pixel).length_squared()).enumerate();
            let (step, miss) = misses.min_by(|a, b| a.1.total_cmp(&b.1)).expect("there are 16");
            all += miss;
            step
        });
        (steps, all)
    }
}

fn pack_block(block: &[Vec4; 16]) -> u128 {
    let mean = block.iter().copied().sum::<Vec4>() * (1.0 / 16.0);
    let axis = main_axis(block, mean);
    let along = block.map(|pixel| (pixel - mean).dot(axis));
    let [low, high] = [along.into_iter().fold(0.0, f32::min), along.into_iter().fold(0.0, f32::max)];
    let mut ends = Ends::nearest([mean + axis * low, mean + axis * high]);
    let (mut steps, mut miss) = ends.steps(block);
    for _ in 0..2 {
        let Some(better) = fitted(block, &steps).map(Ends::nearest) else { break };
        let (new_steps, new_miss) = better.steps(block);
        if new_miss >= miss {
            break;
        }
        (ends, steps, miss) = (better, new_steps, new_miss);
    }
    // The highest bit of the first pixel's number isn't stored: it has to be 0.
    if steps[0] >= 8 {
        ends.0.swap(0, 1);
        steps = steps.map(|step| 15 - step);
    }
    let (mut bits, mut place) = (1_u128 << 6, 7);
    let mut add = |value: u32, count: u32| {
        bits |= u128::from(value) << place;
        place += count;
    };
    for part in 0..4 {
        ends.0.iter().for_each(|end| add(end[part] >> 1, 7));
    }
    ends.0.iter().for_each(|end| add(end[0] & 1, 1));
    steps.iter().enumerate().for_each(|(pixel, step)| add(*step as u32, if pixel == 0 { 3 } else { 4 }));
    bits
}

/// The direction in which the pixels differ most.
fn main_axis(block: &[Vec4; 16], mean: Vec4) -> Vec4 {
    let away = block.map(|pixel| pixel - mean);
    let far = away.into_iter().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).expect("there are 16");
    let mut axis = far;
    for _ in 0..6 {
        let Some(unit) = axis.try_normalize() else { return Vec4::ZERO };
        axis = away.into_iter().map(|pixel| pixel * pixel.dot(unit)).sum();
    }
    axis.normalize_or_zero()
}

/// The two colours that fit best when each pixel is at its step between them.
fn fitted(block: &[Vec4; 16], steps: &[usize; 16]) -> Option<[Vec4; 2]> {
    let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
    let (mut a_sum, mut b_sum) = (Vec4::ZERO, Vec4::ZERO);
    for (pixel, step) in block.iter().zip(steps) {
        let b = WAYS[*step] as f32 / 64.0;
        let a = 1.0 - b;
        (aa, ab, bb) = (aa + a * a, ab + a * b, bb + b * b);
        (a_sum, b_sum) = (a_sum + *pixel * a, b_sum + *pixel * b);
    }
    let whole = aa * bb - ab * ab;
    let fit =
        (whole.abs() > 1e-4).then(|| [a_sum * bb - b_sum * ab, b_sum * aa - a_sum * ab].map(|end| end * (1.0 / whole)));
    fit.map(|ends| ends.map(|end| end.clamp(Vec4::ZERO, Vec4::splat(255.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a graphics card makes of a block, written from the description of the format and not from the code above.
    fn unpack(block: &[u8]) -> [[u8; 4]; 16] {
        let bits = u128::from_le_bytes(block.try_into().expect("16 bytes"));
        assert_eq!(bits & 0x7f, 0x40, "mode 6");
        let take = |at: u32, count: u32| (bits >> at & ((1 << count) - 1)) as u32;
        let end = |which: u32| -> [u32; 4] {
            std::array::from_fn(|part| take(7 + 14 * part as u32 + 7 * which, 7) << 1 | take(63 + which, 1))
        };
        let (first, second) = (end(0), end(1));
        std::array::from_fn(|pixel| {
            let step = if pixel == 0 { take(65, 3) } else { take(64 + 4 * pixel as u32, 4) };
            let way = WAYS[step as usize];
            std::array::from_fn(|part| (((64 - way) * first[part] + way * second[part] + 32) >> 6) as u8)
        })
    }

    fn worst(pixels: &[[u8; 4]; 16]) -> u8 {
        let packed = pack(pixels.as_flattened(), 4, 4);
        let back = unpack(&packed);
        let parts = back.as_flattened().iter().zip(pixels.as_flattened());
        parts.map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
    }

    #[test]
    fn plain_blocks_and_smooth_ones_stay_as_they_are() {
        for color in [[0, 0, 0, 0], [255; 4], [200, 100, 50, 255], [1, 2, 3, 4]] {
            assert!(worst(&[color; 16]) <= 1, "{color:?}");
        }
        let ramp = std::array::from_fn(|at| [10 + 9 * at as u8, 200 - 5 * at as u8, 80, 255]);
        assert!(worst(&ramp) <= 3, "{}", worst(&ramp));
        let mut backwards = ramp;
        backwards.reverse();
        assert!(worst(&backwards) <= 3, "the first pixel may be at either end");
        let edge = std::array::from_fn(|at| if at % 4 < 2 { [30, 90, 20, 255] } else { [30, 90, 20, 0] });
        assert!(worst(&edge) <= 1, "a hole has a sharp edge");
    }

    #[test]
    fn small_and_uneven_pictures_have_whole_blocks() {
        assert_eq!(pack(&[7; 4], 1, 1).len(), 16);
        let packed = pack(&[[9, 9, 9, 255]; 30].concat(), 6, 5);
        assert_eq!(packed.len(), 4 * 16);
        assert!(packed.chunks(16).all(|block| unpack(block).iter().all(|pixel| pixel[0].abs_diff(9) <= 1)));
    }
}
