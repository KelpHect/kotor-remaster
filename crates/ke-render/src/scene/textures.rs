use std::collections::HashMap;
use std::sync::Arc;

use ke_assets::{Assets, Handle, State, Texture as Asset, TextureFormat};
use ke_formats::{ProcedureKind, Txi};
use ke_gpu::{Device, Filter, Outside, SamplerDesc, SamplerIndex, Sampling, Texture, ViewIndex};

use super::loader::Loader;
use crate::RenderError;
use crate::effects::{MOST_STEPS, MovingPicture};
use crate::rows::Table;
use crate::surfaces::{LookRow, SurfaceBook};

/// The textures that are on the graphics card.
#[derive(Debug)]
pub(crate) struct Textures {
    loaded: HashMap<Handle<Asset>, Loaded>,
    /// What the surfaces are made of that show them, for the Remaster. The first row is for surfaces without a texture.
    pub(crate) looks: Table<LookRow>,
    book: SurfaceBook,
    /// The step of the game up to which their pictures have moved.
    step: u64,
}

/// A texture on the graphics card.
#[derive(Debug)]
pub(crate) struct Loaded {
    /// What is known of it besides its pixels.
    pub(crate) asset: Arc<Asset>,
    /// Its place in the program's one list of what shaders see. Of an animation the first picture.
    pub(crate) view: ViewIndex,
    /// How its settings want it read.
    pub(crate) sampler: SamplerIndex,
    /// Its row in the table of looks.
    pub(crate) look: u32,
    pub(crate) alpha: Alpha,
    /// The pictures of an animation, or one.
    pictures: Vec<Texture>,
    /// For how many steps of the game each picture of an animation stays.
    steps: u64,
    /// For a picture that moves by itself.
    moving: Option<MovingPicture>,
}

impl Loaded {
    pub(crate) fn is_animated(&self) -> bool {
        self.pictures.len() > 1
    }

    /// What it shows in a step of the game.
    pub(crate) fn view_in(&self, step: u64) -> ViewIndex {
        let picture = &self.pictures[(step / self.steps) as usize % self.pictures.len()];
        picture.sampled_view().unwrap_or(ViewIndex::NONE)
    }
}

/// For how many steps a picture of an animation stays. The original adds up the time since the last picture until it is
/// longer than it should be, and then starts at 0 (K1 0x00460970).
fn steps_for_picture(pictures_per_second: f32) -> u64 {
    /// The longest that is counted: a minute.
    const LONGEST: u64 = 3600;
    let mut time = 0.0_f32;
    let is_over = |_: &u64| {
        time += 1.0 / f32::from(ke_anim::STEPS_PER_SECOND);
        f64::from(time) > 1.0 / f64::from(pictures_per_second)
    };
    (1..LONGEST).find(is_over).unwrap_or(LONGEST)
}

/// What the alpha of a texture looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alpha {
    /// Everywhere 1, or nearly.
    Full,
    /// 0 in some places and 1 in the others.
    Holes,
    /// Something between.
    Smooth,
}

impl Textures {
    pub(crate) fn new() -> Self {
        let book = SurfaceBook::shipped();
        let mut looks = Table::new("looks");
        looks.take([book.row_of("", &Txi::default())].into_iter());
        Self { loaded: HashMap::new(), looks, book, step: 0 }
    }

    pub(crate) fn get(&self, handle: Handle<Asset>) -> Option<&Loaded> {
        self.loaded.get(&handle)
    }

    /// Takes what surfaces are made of from another book.
    pub(crate) fn set_book(&mut self, book: SurfaceBook, assets: &Assets) {
        for (handle, texture) in &self.loaded {
            self.looks.set(texture.look, book.row_of(&assets.name(*handle), &texture.asset.settings));
        }
        self.book = book;
    }

    /// Lets the pictures that move by themselves go on to a step of the game.
    pub(crate) fn go_on(&mut self, step: u64, loader: &mut Loader) -> Result<(), RenderError> {
        let steps = step.saturating_sub(self.step).min(MOST_STEPS);
        self.step = step;
        for Loaded { asset, pictures, moving, .. } in self.loaded.values_mut() {
            let data = moving.as_mut().and_then(|moving| moving.step(steps, asset));
            if let (Some(data), [picture]) = (data, &pictures[..]) {
                loader.repaint(picture, asset, &data)?;
            }
        }
        Ok(())
    }

    /// Brings a texture up to date with its asset.
    ///
    /// One that is missing or broken isn't there: the original draws such a mesh as if it had no texture (K1 0x00420970).
    pub(crate) fn update(
        &mut self,
        handle: Handle<Asset>,
        assets: &Assets,
        device: &Device,
        loader: &mut Loader,
    ) -> Result<(), RenderError> {
        let State::Ready(asset) = assets.get(handle) else {
            if let Some(gone) = self.loaded.remove(&handle) {
                self.looks.give_back(gone.look, 1);
            }
            return Ok(());
        };
        // Without data it is the one that is here already.
        let Some(data) = assets.take_data(handle) else { return Ok(()) };
        let name = assets.name(handle);
        let pictures = loader.textures(&name, &asset, &data)?;
        let outside = asset.settings.clamp.map(|ends| if ends { Outside::Clamp } else { Outside::Repeat });
        let filter = if asset.settings.filter { Filter::Surface } else { Filter::Nearest };
        let sampler = device.sampler(SamplerDesc { filter, outside, sampling: Sampling::Value })?;
        let view = pictures.first().and_then(Texture::sampled_view).unwrap_or(ViewIndex::NONE);
        let steps = match asset.settings.procedure.as_ref().map(|procedure| procedure.kind) {
            Some(ProcedureKind::Cycle { fps }) => steps_for_picture(fps),
            _ => 1,
        };
        let row = self.book.row_of(&name, &asset.settings);
        let look = match self.loaded.get(&handle) {
            Some(before) => {
                self.looks.set(before.look, row);
                before.look
            }
            None => self.looks.take([row].into_iter()),
        };
        let alpha = Alpha::of(&asset, &data);
        let moving = MovingPicture::new(&name, &asset, &data);
        self.loaded.insert(handle, Loaded { asset, view, sampler, look, alpha, pictures, steps, moving });
        Ok(())
    }
}

impl Alpha {
    /// Looks at a part of the pixels of the largest level.
    fn of(asset: &Asset, data: &[u8]) -> Self {
        /// Every how many blocks or pixels one is looked at. Another number than a power of two, so that no column is left out.
        const STEP: usize = 7;
        let mut counts = Counts::default();
        let place = asset.place(0, 0);
        let row_bytes = (asset.width.div_ceil(asset.format.block_side()) * asset.format.block_bytes()) as usize;
        let rows = data[place].chunks(asset.levels[0].row_pitch as usize).map(|row| &row[..row_bytes.min(row.len())]);
        match asset.format {
            // The files of our own models say it themselves, so nobody asks for theirs.
            TextureFormat::Gray8 | TextureFormat::Bc1 | TextureFormat::Bc7 => return Self::Full,
            TextureFormat::Rgba8 => {
                rows.flat_map(|row| row.as_chunks::<4>().0).step_by(STEP).for_each(|pixel| counts.add(pixel[3]));
            }
            TextureFormat::Bc3 => {
                rows.flat_map(|row| row.as_chunks::<16>().0).step_by(STEP).for_each(|block| {
                    block_alpha(block).into_iter().for_each(|alpha| counts.add(alpha));
                });
            }
        }
        let share = |count: u32| count as f32 / counts.all.max(1) as f32;
        if share(counts.high) > 0.98 {
            Self::Full
        } else if share(counts.low) > 0.01 && share(counts.low + counts.high) > 0.8 {
            Self::Holes
        } else {
            Self::Smooth
        }
    }
}

#[derive(Default)]
struct Counts {
    all: u32,
    low: u32,
    high: u32,
}

impl Counts {
    fn add(&mut self, alpha: u8) {
        self.all += 1;
        self.low += u32::from(alpha < 32);
        self.high += u32::from(alpha > 223);
    }
}

/// The alpha of the 16 pixels of a BC3 block.
fn block_alpha(block: &[u8]) -> [u8; 16] {
    let [a, b] = [u32::from(block[0]), u32::from(block[1])];
    let mix = |weight: u32, of: u32| ((a * (of - weight) + b * weight) / of) as u8;
    let steps = if a > b {
        [a as u8, b as u8, mix(1, 7), mix(2, 7), mix(3, 7), mix(4, 7), mix(5, 7), mix(6, 7)]
    } else {
        [a as u8, b as u8, mix(1, 5), mix(2, 5), mix(3, 5), mix(4, 5), 0, 255]
    };
    let bits = block[2..8].iter().rev().fold(0_u64, |bits, byte| bits << 8 | u64::from(*byte));
    std::array::from_fn(|pixel| steps[(bits >> (3 * pixel) & 7) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_stays_longer_than_its_time() {
        // Four times a sixtieth, in single precision, is a little more than a fifteenth.
        assert_eq!([15.0, 25.0, 100.0].map(steps_for_picture), [4, 3, 1]);
        assert_eq!(steps_for_picture(0.0), 3600, "it doesn't move");
    }

    #[test]
    fn alpha_of_a_block_comes_from_its_two_ends() {
        // Pixel 0 takes the first end, pixel 1 the second, pixel 2 the step after the first, pixel 15 the last step.
        let bits: u64 = 1 << 3 | 2 << 6 | 7 << 45;
        let block = [&[255, 45][..], &bits.to_le_bytes()[..6]].concat();
        let alpha = block_alpha(&block);
        assert_eq!([alpha[0], alpha[1], alpha[2], alpha[15]], [255, 45, 225, 75]);
        let block = [&[10, 60][..], &(6 | 7_u64 << 3 | 2 << 6).to_le_bytes()[..6]].concat();
        assert_eq!(block_alpha(&block)[..4], [0, 255, 20, 10], "the other order has 0 and 255 at its end");
    }
}
