use super::{Arrangement, PixelFormat, Texture};
use crate::inflate::unzip;
use crate::{Reader, Result};

/// The longest side of a picture that is read.
const LONGEST: u32 = 8192;

impl Texture {
    /// Reads a PNG file with 8 bits for each part of a colour: gray or colours, with or without alpha. The remaster's own
    /// models have such pictures; the games have none.
    ///
    /// The first row, the highest one, lies at V = 0, as models of the glTF format expect it.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged, or is of another kind: with a palette, 16 bits or interlaced.
    pub fn read_png(bytes: &[u8]) -> Result<Self> {
        let mut file = Reader::new("PNG", bytes);
        if file.array()? != *b"\x89PNG\r\n\x1a\n" {
            return Err(Reader::new("PNG", bytes).error("the file doesn't start as a PNG file"));
        }
        let mut head = None;
        let (mut packed, mut start) = (Vec::new(), 0);
        loop {
            let length = u32::from_be_bytes(file.array()?) as usize;
            let kind = file.array::<4>()?;
            let place = file.offset();
            let mut data = Reader::part("PNG", file.bytes(length)?, place);
            // The check number.
            file.u32()?;
            match &kind {
                b"IHDR" => {
                    let [width, height] = [data.array()?, data.array()?].map(u32::from_be_bytes);
                    let how = data.array::<5>()?;
                    head = Some((width, height, how));
                }
                b"IDAT" => {
                    if packed.is_empty() {
                        start = place;
                    }
                    packed.extend_from_slice(data.bytes(length)?);
                }
                b"IEND" => break,
                [b'A'..=b'Z', ..] => {
                    let name = String::from_utf8_lossy(&kind);
                    return Err(data.error(format!("a part `{name}`, which this reader doesn't know")));
                }
                _ => {}
            }
        }
        let problem = Reader::new("PNG", bytes);
        let Some((width, height, how)) = head else { return Err(problem.error("the file doesn't say its size")) };
        if !(1..=LONGEST).contains(&width) || !(1..=LONGEST).contains(&height) {
            return Err(problem.error(format!("a picture of {width} by {height} pixels")));
        }
        let parts = match how {
            [8, 0, 0, 0, 0] => 1,
            [8, 4, 0, 0, 0] => 2,
            [8, 2, 0, 0, 0] => 3,
            [8, 6, 0, 0, 0] => 4,
            [bits, kind, _, _, interlaced] => {
                let what = format!("pixels of kind {kind} with {bits} bits and interlacing {interlaced}");
                return Err(problem.error(what));
            }
        };
        let row = width as usize * parts;
        let rows = unzip("PNG", &packed, start, (row + 1) * height as usize)?;
        let pixels = without_filters(&rows, row, parts).ok_or_else(|| problem.error("a row with an unknown filter"))?;
        let color = |pixel: &[u8]| match *pixel {
            [gray] => [gray, gray, gray, 255],
            [gray, alpha] => [gray, gray, gray, alpha],
            [red, green, blue] => [red, green, blue, 255],
            _ => [pixel[0], pixel[1], pixel[2], pixel[3]],
        };
        let data: Vec<u8> = pixels.chunks_exact(parts).flat_map(color).collect();
        Ok(Self {
            alpha_mean: super::read::alpha_mean(&data),
            format: PixelFormat::Rgba8,
            width,
            height,
            arrangement: Arrangement::Single,
            levels: 1,
            data,
            settings: None,
        })
    }
}

/// Every row starts with a number that says how its bytes differ from those to the left and above.
fn without_filters(rows: &[u8], row: usize, parts: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(rows.len());
    for line in rows.chunks_exact(row + 1) {
        let start = out.len();
        let (filter, line) = line.split_first()?;
        for (index, byte) in line.iter().enumerate() {
            let at = start + index;
            let left = if index >= parts { out[at - parts] } else { 0 };
            let above = if start > 0 { out[at - row] } else { 0 };
            let corner = if start > 0 && index >= parts { out[at - row - parts] } else { 0 };
            let guess = match filter {
                0 => 0,
                1 => left,
                2 => above,
                3 => left.midpoint(above),
                4 => nearest(left, above, corner),
                _ => return None,
            };
            out.push(byte.wrapping_add(guess));
        }
    }
    Some(out)
}

/// Whichever of the three is nearest to left + above - corner.
fn nearest(left: u8, above: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, above, corner].map(i16::from);
    let [to_left, to_above, to_corner] = [b - c, a - c, a + b - 2 * c].map(i16::abs);
    if to_left <= to_above && to_left <= to_corner {
        left
    } else if to_above <= to_corner {
        above
    } else {
        corner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gltf::made_up::png;

    #[test]
    fn the_first_row_is_the_highest() {
        let file = png(3, 2, |x, y| [x as u8, y as u8, 7, 200]);
        let picture = Texture::read_png(&file).expect("a whole file");
        assert_eq!((picture.width, picture.height, picture.format), (3, 2, PixelFormat::Rgba8));
        assert_eq!(&picture.data[..8], [0, 0, 7, 200, 1, 0, 7, 200]);
        assert_eq!(&picture.data[12..16], [0, 1, 7, 200]);
    }

    #[test]
    fn rows_differ_from_their_neighbours_in_five_ways() {
        // Every row has the pixels 10, 20, 40, each written with another filter.
        let rows = [[0, 10, 20, 40], [1, 10, 10, 20], [2, 0, 0, 0], [3, 5, 5, 10], [4, 0, 0, 0]];
        let pixels = without_filters(rows.as_flattened(), 3, 1).expect("all filters are known");
        assert_eq!(pixels, [10, 20, 40].repeat(5));
        assert_eq!(without_filters(&[5, 0, 0, 0], 3, 1), None);
        assert_eq!((nearest(9, 2, 3), nearest(2, 9, 3), nearest(5, 5, 5)), (9, 9, 5));
    }

    #[test]
    fn a_damaged_file_does_no_harm() {
        let file = png(5, 4, |x, _| [x as u8; 4]);
        for length in 0..file.len() - 4 {
            assert!(Texture::read_png(&file[..length]).is_err(), "cut off after {length} bytes");
        }
        for at in 0..file.len() {
            for byte in [0, 1, 0x7f, 0xff] {
                let mut damaged = file.clone();
                damaged[at] = byte;
                let _ = Texture::read_png(&damaged);
            }
        }
    }
}
