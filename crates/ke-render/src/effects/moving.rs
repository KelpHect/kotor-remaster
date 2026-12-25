//! Textures whose picture moves by itself: water, waterfalls, haze and beams of light.
//!
//! Waves run over a small grid. A texture with colours shows its own picture with the pixels pushed about by the waves
//! over them, and a bump map has the waves for its heights.

mod arturo;
mod water;

use std::f32::consts::{PI, TAU};

use ke_assets::{Texture, TextureFormat};
use ke_formats::{Procedure, ProcedureKind};
use ke_math::real;

use super::random::Random;
use arturo::Arturo;
use water::Water;

/// The picture of a texture that waves run through.
#[derive(Debug)]
pub(crate) struct MovingPicture {
    waves: Waves,
    random: Random,
    size: [usize; 2],
    /// Nothing for a bump map.
    pixels: Option<Pixels>,
}

#[derive(Debug)]
enum Waves {
    Arturo(Arturo),
    Water(Water),
}

/// The pixels of a texture's own picture, and what the waves do with them.
#[derive(Debug)]
struct Pixels {
    own: Vec<[u8; 4]>,
    /// For each of the 256 heights of the waves, how far to the right and down the pixel is taken from that shows there.
    pushes: Vec<[usize; 2]>,
}

impl MovingPicture {
    /// The picture of a texture with this data. `None` if it stays as it is.
    pub(crate) fn new(name: &str, texture: &Texture, data: &[u8]) -> Option<Self> {
        let procedure = texture.settings.procedure.as_ref()?;
        let size = [texture.width as usize, texture.height as usize];
        // The original cuts places off with a mask.
        if !size.iter().all(|side| side.is_power_of_two()) {
            return None;
        }
        let seed = name.bytes().fold(0_u32, |seed, byte| seed.wrapping_mul(31).wrapping_add(byte.into()));
        let mut random = Random::new(seed);
        let waves = match procedure.kind {
            ProcedureKind::Arturo { width, height } => {
                Waves::Arturo(Arturo::new(grid([width, height])?, procedure.speed, &mut random))
            }
            ProcedureKind::Water { width, height } => Waves::Water(Water::new(grid([width, height])?, procedure.speed)),
            _ => return None,
        };
        let pixels = if texture.settings.is_bump_map { None } else { Some(Pixels::new(texture, data, procedure)?) };
        Some(Self { waves, random, size, pixels })
    }

    /// Lets steps of the game go by. Returns the data of the texture after them, if it shows another picture then.
    pub(crate) fn step(&mut self, steps: u64, texture: &Texture) -> Option<Vec<u8>> {
        let mut is_new = false;
        for _ in 0..steps {
            is_new |= match &mut self.waves {
                Waves::Arturo(waves) => waves.step(&mut self.random),
                Waves::Water(waves) => waves.step(&mut self.random),
            };
        }
        if !is_new {
            return None;
        }
        let heights = match &self.waves {
            Waves::Arturo(waves) => waves.heights(self.size),
            Waves::Water(waves) => waves.heights(self.size),
        };
        texture.repaint(match &self.pixels {
            Some(pixels) => pixels.pushed(&heights, self.size),
            None => heights,
        })
    }
}

impl Pixels {
    /// Every texture with colours in both games is pushed about in a circle. The original has other ways (`distort 0` and
    /// `distortangle 0`) that none uses.
    fn new(texture: &Texture, data: &[u8], procedure: &Procedure) -> Option<Self> {
        if texture.format != TextureFormat::Rgba8 {
            return None;
        }
        let (width, height) = (texture.width as usize, texture.height as usize);
        let rows = data.get(texture.place(0, 0))?.chunks_exact(texture.levels[0].row_pitch as usize);
        let own = rows.flat_map(|row| &row.as_chunks().0[..width]).copied().collect();
        Some(Self { own, pushes: pushes(procedure.distortion, [width, height]) })
    }

    /// The picture with each pixel from where the wave over it says (K1 0x00460d70).
    fn pushed(&self, heights: &[u8], [width, height]: [usize; 2]) -> Vec<u8> {
        let mut picture = Vec::with_capacity(heights.len() * 4);
        for (y, row) in heights.chunks_exact(width).enumerate() {
            for (x, wave) in row.iter().enumerate() {
                let [right, down] = self.pushes[usize::from(*wave)];
                let from = ((y + down) & (height - 1)) * width + ((x + right) & (width - 1));
                picture.extend_from_slice(&self.own[from]);
            }
        }
        picture
    }
}

/// How far each height of the waves pushes a pixel to the right and down, on a picture that goes on at its other side. A
/// whole turn has 256 heights.
fn pushes(distance: f32, size: [usize; 2]) -> Vec<[usize; 2]> {
    let push = |height: u8| {
        let angle = f32::from(height) * (TAU / 256.0);
        let way = [coarse_cos(angle - PI / 2.0), coarse_cos(angle)];
        let way = way.map(|way| (way * distance - 0.5).round_ties_even() as i64);
        [0, 1].map(|axis| way[axis].rem_euclid(size[axis] as i64) as usize)
    };
    (0..=u8::MAX).map(push).collect()
}

/// The sides of a grid. Nothing for one that only a broken file has.
fn grid(sides: [i32; 2]) -> Option<[usize; 2]> {
    const LARGEST: i32 = 256;
    sides.iter().all(|side| (1..=LARGEST).contains(side)).then(|| sides.map(|side| side as usize))
}

/// The cosine from a table for every 32nd part of a turn (K1 0x004aadf0). The original reads its sine from the same places.
fn coarse_cos(angle: f32) -> f32 {
    let place = (angle * (16.0 / PI)).round_ties_even() as i32 & 31;
    if place & 15 == 8 { 0.0 } else { real::cos(f64::from(place) * std::f64::consts::PI / 16.0) as f32 }
}

/// Spreads the numbers of a grid over a picture, smoothly and across its borders (K1 0x004608a0).
fn spread(cells: &[f32], grid: [usize; 2], size: [usize; 2], byte: fn(f32) -> u8) -> Vec<u8> {
    let neighbours = |axis: usize| {
        let step = grid[axis] as f32 / size[axis] as f32;
        (0..size[axis]).map(move |pixel| {
            let at = pixel as f32 * step;
            let cell = at as usize;
            (cell, (cell + 1) % grid[axis], at - cell as f32)
        })
    };
    let columns: Vec<(usize, usize, f32)> = neighbours(0).collect();
    let mut row = vec![0.0; grid[0]];
    let mut picture = Vec::with_capacity(size[0] * size[1]);
    for (upper, lower, share) in neighbours(1) {
        let line = |at: usize| &cells[at * grid[0]..][..grid[0]];
        for ((cell, upper), lower) in row.iter_mut().zip(line(upper)).zip(line(lower)) {
            *cell = upper + (lower - upper) * share;
        }
        picture.extend(columns.iter().map(|&(left, right, share)| byte(row[left] + (row[right] - row[left]) * share)));
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_pushes_pixels_in_a_circle() {
        // As in the C++ tests `distort_height_0_moves_rows` and `distort_height_64_moves_columns`.
        let pushes = pushes(2.0, [8, 8]);
        assert_eq!([pushes[0], pushes[64], pushes[128], pushes[192]], [[0, 2], [2, 0], [0, 6], [6, 0]]);
        let own: Vec<[u8; 4]> = (0..64).map(|at| [at; 4]).collect();
        let pixels = Pixels { own, pushes };
        let first = |height: u8| pixels.pushed(&[height; 64], [8, 8])[0];
        assert_eq!([first(0), first(64), first(128), first(192)], [2 * 8, 2, 6 * 8, 6]);
        let last = pixels.pushed(&[0; 64], [8, 8]);
        assert_eq!(last[63 * 4], 8 + 7, "the picture goes on at its other side");
        // The half that is taken away makes even weak waves push by a pixel to the left and up.
        let weak = super::pushes(0.2, [128; 2]);
        assert_eq!([weak[0], weak[64], weak[128], weak[192]], [[0, 0], [0, 0], [0, 127], [127, 0]]);
    }

    #[test]
    fn angles_are_read_from_a_table() {
        assert_eq!([0.0, PI / 2.0, PI, 1.5 * PI].map(coarse_cos), [1.0, 0.0, -1.0, 0.0]);
        assert_eq!(coarse_cos(0.09), 1.0, "up to a 64th of a turn");
        assert_eq!([coarse_cos(0.11), coarse_cos(-0.11), coarse_cos(TAU + 0.11)], [0.980_785_25; 3]);
    }

    #[test]
    fn a_grid_is_spread_over_the_picture_and_its_borders() {
        let cells = [0.0, 40.0, 80.0, 120.0];
        let picture = spread(&cells, [2, 2], [4, 4], |height| height as u8);
        assert_eq!(picture, [0, 20, 40, 20, 40, 60, 80, 60, 80, 100, 120, 100, 40, 60, 80, 60]);
        assert_eq!(spread(&cells, [2, 2], [2, 2], |height| height as u8), [0, 40, 80, 120]);
    }

    #[test]
    fn broken_files_have_no_waves() {
        assert_eq!(
            [grid([31, 14]), grid([0, 4]), grid([4, -1]), grid([1 << 20, 4])],
            [Some([31, 14]), None, None, None]
        );
    }
}
