use ke_formats::texture::{self, PixelFormat};
use ke_formats::{FormatError, Txi};

use super::{normal_map, packed};
use crate::{Arrangement, Level, Texture, TextureFormat};

/// Turns a picture and its settings into a texture and its data.
///
/// Compressed pictures keep their bytes. The others get what the original has the driver make when it loads them (K1
/// 0x00424980): smaller levels, each pixel the mean of four; and for heights the directions of a bump map with its own
/// smaller levels.
///
/// # Errors
///
/// Fails for heights whose sides aren't powers of two. The original shows no bump map then.
pub(crate) fn convert(picture: texture::Texture, settings: Txi) -> Result<(Texture, Vec<u8>), FormatError> {
    let is_height_map = settings.is_bump_map && picture.format == PixelFormat::Gray8;
    let is_packed = matches!(picture.format, PixelFormat::Bc1 | PixelFormat::Bc3);
    let pictures: Vec<Picture> = if is_packed || picture.arrangement != texture::Arrangement::Single {
        (0..picture.arrangement.count()).map(|image| Picture::of(&picture, image)).collect()
    } else {
        cut_out_frames(Picture::of(&picture, 0), &settings)
    };
    let finish = |picture: Picture| picture.finish(is_height_map, &settings);
    let pictures: Vec<Picture> = pictures.into_iter().map(finish).collect::<Result<_, FormatError>>()?;
    let first = &pictures[0];
    let (format, [width, height]) = (first.format, first.size.map(|side| side as u32));
    let (levels, layer_bytes) = Texture::lay_out(format, width, height, first.levels.len() as u32);
    let mut data = Vec::with_capacity(layer_bytes as usize * pictures.len());
    for (layer, picture) in pictures.iter().enumerate() {
        picture.lay_down(&levels, layer * layer_bytes as usize, &mut data);
    }
    data.resize(layer_bytes as usize * pictures.len(), 0);
    let texture = Texture {
        format,
        width,
        height,
        arrangement: match (picture.arrangement, pictures.len()) {
            (texture::Arrangement::Cube, _) => Arrangement::Cube,
            (_, 1) => Arrangement::Single,
            (_, count) => Arrangement::Frames { count: count as u32 },
        },
        levels,
        layer_bytes,
        alpha_mean: settings.alpha_mean.unwrap_or(picture.alpha_mean),
        settings,
    };
    Ok((texture, data))
}

/// Turns a picture in one of our own models into a texture. All of them are packed alike, whatever they mean.
///
/// # Errors
///
/// Fails when a side isn't a multiple of 4, which the graphics card needs.
pub(crate) fn convert_ours(picture: &texture::Texture) -> Result<(Texture, Vec<u8>), FormatError> {
    let (width, height) = (picture.width, picture.height);
    if !width.is_multiple_of(4) || !height.is_multiple_of(4) {
        let problem = format!("{width} by {height} pixels; both have to be multiples of 4").into();
        return Err(FormatError { format: "texture", offset: 0, problem });
    }
    let mut pixels = picture.data.clone();
    let mut packed =
        Picture { format: TextureFormat::Bc7, size: [width as usize, height as usize], levels: Vec::new() };
    let mut size = packed.size;
    loop {
        packed.levels.push(packed::pack(&pixels, size[0], size[1]));
        if size == [1, 1] {
            break;
        }
        pixels = halve_seen(&pixels, size);
        size = size.map(|side| (side / 2).max(1));
    }
    let (levels, layer_bytes) = Texture::lay_out(packed.format, width, height, packed.levels.len() as u32);
    let mut data = Vec::with_capacity(layer_bytes as usize);
    packed.lay_down(&levels, 0, &mut data);
    data.resize(layer_bytes as usize, 0);
    let texture = Texture {
        format: packed.format,
        width,
        height,
        arrangement: Arrangement::Single,
        levels,
        layer_bytes,
        alpha_mean: picture.alpha_mean,
        settings: Txi::default(),
    };
    Ok((texture, data))
}

/// Like [`halve`], but the colour of a pixel counts as much as it is seen. So leaves don't get the colour of what is painted
/// between them.
fn halve_seen(pixels: &[u8], [width, height]: [usize; 2]) -> Vec<u8> {
    let pixels = pixels.as_chunks::<4>().0;
    let at = |x: usize, y: usize| pixels[y.min(height - 1) * width + x.min(width - 1)].map(u32::from);
    let mut smaller = Vec::with_capacity((width / 2).max(1) * (height / 2).max(1) * 4);
    for y in (0..height.max(2) - 1).step_by(2) {
        for x in (0..width.max(2) - 1).step_by(2) {
            let four = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
            let seen: u32 = four.iter().map(|pixel| pixel[3]).sum();
            // Where nothing is seen, all count alike.
            let weight = |pixel: &[u32; 4]| if seen == 0 { 1 } else { pixel[3] };
            let all = if seen == 0 { 4 } else { seen };
            let part = |part: usize| (four.iter().map(|it| it[part] * weight(it)).sum::<u32>() + all / 2) / all;
            smaller.extend([part(0) as u8, part(1) as u8, part(2) as u8, ((seen + 2) / 4) as u8]);
        }
    }
    smaller
}

impl Texture {
    /// The [data](crate::Assets::take_data) of this texture with another picture, for one that the program paints.
    ///
    /// `pixels` are the rows of the first level without gaps, in the texture's format. A bump map takes heights instead, one
    /// byte each. Nothing comes back when the number of bytes is wrong, or for a texture with several layers or a packed
    /// format.
    pub fn repaint(&self, pixels: Vec<u8>) -> Option<Vec<u8>> {
        let is_height_map = self.settings.is_bump_map;
        let format = if is_height_map { TextureFormat::Gray8 } else { self.format };
        let size = [self.width, self.height].map(|side| side as usize);
        let fits = pixels.len() == size[0] * size[1] * format.block_bytes() as usize;
        if !fits || format.block_side() > 1 || self.arrangement != Arrangement::Single {
            return None;
        }
        let picture = Picture { format, size, levels: vec![pixels] }.finish(is_height_map, &self.settings).ok()?;
        let mut data = Vec::with_capacity(self.layer_bytes as usize);
        picture.lay_down(&self.levels, 0, &mut data);
        data.resize(self.layer_bytes as usize, 0);
        Some(data)
    }
}

/// One picture with its levels, each without gaps between the rows.
struct Picture {
    format: TextureFormat,
    size: [usize; 2],
    levels: Vec<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    First,
    All,
}

impl Picture {
    fn of(file: &texture::Texture, image: u32) -> Self {
        Self {
            format: match file.format {
                PixelFormat::Gray8 => TextureFormat::Gray8,
                PixelFormat::Rgba8 => TextureFormat::Rgba8,
                PixelFormat::Bc1 => TextureFormat::Bc1,
                PixelFormat::Bc3 => TextureFormat::Bc3,
            },
            size: [file.width as usize, file.height as usize],
            levels: (0..file.levels).map(|level| file.level(image, level).to_vec()).collect(),
        }
    }

    /// Turns heights into directions, and gives it the levels that the settings want.
    fn finish(self, is_height_map: bool, settings: &Txi) -> Result<Self, FormatError> {
        let picture = if is_height_map { self.with_directions(settings.bump_scale)? } else { self };
        Ok(picture.with_levels(if settings.mipmap { Wanted::All } else { Wanted::First }))
    }

    /// Appends the levels to the data of a texture whose layers and levels lie at these places.
    fn lay_down(&self, places: &[Level], layer: usize, data: &mut Vec<u8>) {
        for (level, place) in self.levels.iter().zip(places) {
            data.resize(layer + place.offset as usize, 0);
            for row in level.chunks_exact(level.len() / place.rows as usize) {
                let start = data.len();
                data.extend_from_slice(row);
                data.resize(start + place.row_pitch as usize, 0);
            }
        }
    }

    /// Replaces heights by directions, and makes the smaller levels of those.
    fn with_directions(self, scale: f32) -> Result<Self, FormatError> {
        let [width, height] = self.size;
        let (mut size, normals) = normal_map::from_heights(&self.levels[0], self.size, scale).ok_or_else(|| {
            let problem = format!("heights in {width} by {height} pixels; both have to be powers of two").into();
            FormatError { format: "texture", offset: 0, problem }
        })?;
        let mut picture = Self { format: TextureFormat::Rgba8, size, levels: vec![normals.as_flattened().to_vec()] };
        let mut level = normals;
        while size != [1, 1] {
            level = normal_map::halve(&level, size);
            size = size.map(|side| (side / 2).max(1));
            picture.levels.push(level.as_flattened().to_vec());
        }
        Ok(picture)
    }

    /// Makes the levels that are missing, or leaves out those that the settings don't want.
    ///
    /// Compressed pictures stay as they are. In both games they have all levels or need only one.
    fn with_levels(mut self, wanted: Wanted) -> Self {
        if wanted == Wanted::First {
            self.levels.truncate(1);
            return self;
        }
        if self.format.block_side() > 1 {
            return self;
        }
        let bytes = self.format.block_bytes() as usize;
        loop {
            let level = self.levels.len();
            let [width, height] = self.size.map(|side| (side >> (level - 1)).max(1));
            if width == 1 && height == 1 {
                return self;
            }
            let smaller = halve(&self.levels[level - 1], width, height, bytes);
            self.levels.push(smaller);
        }
    }
}

/// Every pixel becomes the rounded mean of four, or of two where a side is a single pixel.
fn halve(pixels: &[u8], width: usize, height: usize, bytes: usize) -> Vec<u8> {
    if bytes == 1 { halve_pixels::<1>(pixels, width, height) } else { halve_pixels::<4>(pixels, width, height) }
}

fn halve_pixels<const BYTES: usize>(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let pixels = pixels.as_chunks::<BYTES>().0;
    let mut smaller = Vec::with_capacity((width / 2).max(1) * (height / 2).max(1) * BYTES);
    for y in 0..(height / 2).max(1) {
        let [upper, lower] = [2 * y, 2 * y + 1].map(|y| &pixels[y.min(height - 1) * width..][..width]);
        let mean = |four: [&[u8; BYTES]; 4]| -> [u8; BYTES] {
            std::array::from_fn(|part| ((four.iter().map(|pixel| u16::from(pixel[part])).sum::<u16>() + 2) / 4) as u8)
        };
        if let ([upper], [lower]) = (upper, lower) {
            smaller.extend_from_slice(&mean([upper, upper, lower, lower]));
        }
        for ([a, b], [c, d]) in upper.as_chunks().0.iter().zip(lower.as_chunks().0) {
            smaller.extend_from_slice(&mean([a, b, c, d]));
        }
    }
    smaller
}

/// Cuts the pictures of an animation out of the sheet they lie on (K1 0x0045f000), row after row.
fn cut_out_frames(sheet: Picture, settings: &Txi) -> Vec<Picture> {
    let [columns, rows] = settings.frames.map(|count| usize::try_from(count).unwrap_or(0));
    let [width, height] = sheet.size;
    if columns == 0 || rows == 0 || columns * rows == 1 || columns > width || rows > height {
        return vec![sheet];
    }
    let (size, bytes) = ([width / columns, height / rows], sheet.format.block_bytes() as usize);
    let frame = |index: usize| {
        let (left, top) = (index % columns * size[0], index / columns * size[1]);
        let row = |y: usize| &sheet.levels[0][((top + y) * width + left) * bytes..][..size[0] * bytes];
        Picture { format: sheet.format, size, levels: vec![(0..size[1]).flat_map(row).copied().collect()] }
    };
    (0..columns * rows).map(frame).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(format: PixelFormat, width: u32, height: u32, levels: u32, data: Vec<u8>) -> texture::Texture {
        let arrangement = texture::Arrangement::Single;
        texture::Texture { format, width, height, arrangement, levels, data, alpha_mean: 0.5, settings: None }
    }

    fn converted(picture: texture::Texture, settings: &str) -> (Texture, Vec<u8>) {
        convert(picture, Txi::read(settings.as_bytes())).expect("a usable picture")
    }

    /// The pixels or blocks of a level without the gaps between its rows.
    fn level(texture: &Texture, data: &[u8], layer: u32, level: usize) -> Vec<u8> {
        let side = texture.format.block_side();
        let row = texture.level_size(level)[0].div_ceil(side) * texture.format.block_bytes();
        let rows = data[texture.place(layer, level)].chunks_exact(texture.levels[level].row_pitch as usize);
        rows.flat_map(|bytes| &bytes[..row as usize]).copied().collect()
    }

    #[test]
    fn packed_pictures_keep_their_blocks() {
        let blocks: Vec<u8> = (0..7 * 8).collect();
        let (texture, data) = converted(picture(PixelFormat::Bc1, 8, 8, 4, blocks.clone()), "");
        assert_eq!((texture.format, texture.levels.len(), data.len()), (TextureFormat::Bc1, 4, texture.data_bytes()));
        let levels: Vec<u8> = (0..4).flat_map(|i| level(&texture, &data, 0, i)).collect();
        assert_eq!(levels, blocks);
        let (first, data) = converted(picture(PixelFormat::Bc1, 8, 8, 4, blocks.clone()), "mipmap 0");
        assert_eq!((first.levels.len(), level(&first, &data, 0, 0)), (1, blocks[..32].to_vec()));
    }

    #[test]
    fn smaller_levels_are_means_of_four_pixels() {
        let gray = vec![10, 20, 0, 0, 30, 41, 0, 0, 1, 1, 100, 100, 1, 2, 100, 100];
        let (texture, data) = converted(picture(PixelFormat::Gray8, 4, 4, 1, gray), "");
        assert_eq!(texture.levels.len(), 3);
        assert_eq!(level(&texture, &data, 0, 1), [25, 0, 1, 100], "25.25 and 1.25 are rounded");
        assert_eq!(level(&texture, &data, 0, 2), [32]);
        let colors = [[8, 0, 0, 255], [0, 8, 0, 255], [0, 0, 8, 0], [0, 0, 0, 0]].concat();
        let (texture, data) = converted(picture(PixelFormat::Rgba8, 4, 1, 1, colors), "");
        assert_eq!(level(&texture, &data, 0, 1), [4, 4, 0, 255, 0, 0, 4, 0], "one row has no second to mix with");
        let (texture, _) = converted(picture(PixelFormat::Rgba8, 5, 3, 1, vec![0; 60]), "");
        assert_eq!((0..3).map(|i| texture.level_size(i)).collect::<Vec<_>>(), [[5, 3], [2, 1], [1, 1]]);
    }

    #[test]
    fn pictures_of_our_models_are_packed_with_all_levels() {
        let leaf = [[90, 160, 40, 255], [0, 0, 0, 0]].concat().repeat(16 * 4);
        let (texture, data) = convert_ours(&picture(PixelFormat::Rgba8, 16, 8, 1, leaf.clone())).expect("whole blocks");
        assert_eq!((texture.format, texture.levels.len(), data.len()), (TextureFormat::Bc7, 5, texture.data_bytes()));
        let half = halve_seen(&leaf, [16, 8]);
        assert_eq!((half.len(), &half[..4]), (8 * 4 * 4, &[90, 160, 40, 128][..]), "what isn't seen has no colour");
        assert_eq!(halve_seen(&[10, 20, 30, 255, 20, 30, 40, 255], [2, 1]), [15, 25, 35, 255]);
        assert!(convert_ours(&picture(PixelFormat::Rgba8, 6, 4, 1, vec![0; 96])).is_err());
    }

    #[test]
    fn heights_become_directions() {
        let (texture, data) = converted(picture(PixelFormat::Gray8, 4, 4, 1, vec![7; 16]), "isbumpmap 1");
        assert_eq!((texture.format, texture.levels.len()), (TextureFormat::Rgba8, 3));
        assert_eq!(level(&texture, &data, 0, 0), [128, 128, 255, 255].repeat(16));
        assert_eq!(level(&texture, &data, 0, 2), [128, 128, 255, 63]);
        let ready = [[1, 2, 3, 4]; 21].concat();
        let (texture, data) = converted(picture(PixelFormat::Rgba8, 4, 4, 3, ready), "isbumpmap 1");
        assert_eq!(level(&texture, &data, 0, 2), [1, 2, 3, 4], "directions are taken as they are");
        let error = convert(picture(PixelFormat::Gray8, 6, 4, 1, vec![0; 24]), Txi::read(b"isbumpmap 1"));
        assert!(error.is_err_and(|error| error.to_string().contains("6 by 4")));
    }

    #[test]
    fn a_painted_picture_goes_the_way_of_one_from_a_file() {
        let first: Vec<u8> = (0..64).collect();
        let second: Vec<u8> = (100..164).collect();
        for (format, settings) in [(PixelFormat::Rgba8, ""), (PixelFormat::Rgba8, "mipmap 0"), (PixelFormat::Gray8, "")]
        {
            let width = 16 / if format == PixelFormat::Rgba8 { 4 } else { 1 };
            let (texture, data) = converted(picture(format, width, 4, 1, first.clone()), settings);
            assert_eq!(texture.repaint(first.clone()), Some(data));
            let (_, other) = converted(picture(format, width, 4, 1, second.clone()), settings);
            assert_eq!(texture.repaint(second.clone()), Some(other), "{format:?} {settings}");
            assert_eq!(texture.repaint(vec![0; 63]), None);
        }
        let (bumps, _) = converted(picture(PixelFormat::Gray8, 4, 4, 1, vec![0; 16]), "isbumpmap 1\nbumpmapscaling 3");
        let heights: Vec<u8> = (0..16).map(|at| at * 9).collect();
        let (_, others) =
            converted(picture(PixelFormat::Gray8, 4, 4, 1, heights.clone()), "isbumpmap 1\nbumpmapscaling 3");
        assert_eq!(bumps.repaint(heights), Some(others));
        let (packed, _) = converted(picture(PixelFormat::Bc1, 4, 4, 1, vec![0; 8]), "");
        assert_eq!(packed.repaint(vec![0; 8]), None);
    }

    #[test]
    fn frames_are_cut_out_of_their_sheet() {
        // Two rows of two pictures, each of 2 by 1 pixels.
        let sheet = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let settings = "proceduretype cycle\nnumx 2\nnumy 2\nfps 5\nmipmap 0";
        let (texture, data) = converted(picture(PixelFormat::Gray8, 4, 2, 1, sheet), settings);
        assert_eq!((texture.arrangement, texture.width, texture.height), (Arrangement::Frames { count: 4 }, 2, 1));
        let frames: Vec<Vec<u8>> = (0..4).map(|layer| level(&texture, &data, layer, 0)).collect();
        assert_eq!(frames, [[1, 2], [3, 4], [5, 6], [7, 8]]);
        let (whole, _) = converted(picture(PixelFormat::Gray8, 4, 2, 1, vec![0; 8]), "numx 0\nnumy 9");
        assert_eq!(whole.arrangement, Arrangement::Single, "an impossible sheet is one picture");
        let mut film = picture(PixelFormat::Bc1, 4, 4, 1, (0..16).collect());
        film.arrangement = texture::Arrangement::Frames { columns: 1, rows: 2 };
        let (texture, data) = converted(film, "numx 1\nnumy 2");
        assert_eq!(level(&texture, &data, 1, 0), (8..16).collect::<Vec<u8>>(), "packed frames lie one after the other");
    }

    #[test]
    fn a_cube_has_six_layers() {
        let mut cube = picture(PixelFormat::Rgba8, 1, 1, 1, (0..24).collect());
        cube.arrangement = texture::Arrangement::Cube;
        let (texture, data) = converted(cube, "cube 1");
        assert_eq!((texture.arrangement, data.len()), (Arrangement::Cube, 6 * 512));
        assert_eq!(level(&texture, &data, 5, 0), [20, 21, 22, 23]);
    }
}
