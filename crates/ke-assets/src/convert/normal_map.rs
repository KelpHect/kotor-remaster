//! Bump maps from pictures of heights, as the original makes them. The method is that of a well-known demo of 2000.
//!
//! The original computes with 53 bits and stores some numbers with 24 on the way. This does the same, so that the bytes are
//! the same.

/// A direction as red, green and blue, and in alpha how well the directions agree that were merged into it.
type Normal = [u8; 4];

/// Turns heights into directions: how much higher a pixel is than the one to the right and the one in the row after, times
/// `scale`. The picture goes on at its other side (K1 0x0041fec0, called by 0x004260a0).
///
/// `None` when the sides aren't powers of two; the original then shows no bump map. One more than a power of two is taken as a
/// picture whose last row or column repeats the first (K1 0x00420ea0). Returns the size with the directions.
pub(super) fn from_heights(heights: &[u8], size: [usize; 2], scale: f32) -> Option<([usize; 2], Vec<Normal>)> {
    let usable = |side: usize| [side, side.wrapping_sub(1)].into_iter().find(|side| side.is_power_of_two());
    let [width, height] = [usable(size[0])?, usable(size[1])?];
    let at = |x: usize, y: usize| f64::from(heights[y % size[1] * size[0] + x % size[0]]) * f64::from(1.0_f32 / 255.0);
    let scale = f64::from(scale);
    let normal = |x: usize, y: usize| {
        let here = at(x, y);
        let across = (here - at(x + 1, y)) * scale;
        let up = (here - at(x, y + 1)) * scale;
        let shrink = 1.0 / (up * up + across * across + 1.0).sqrt();
        let short = f64::from(shrink as f32);
        [byte(shrink * up), byte(-(short * across)), byte(short), 255]
    };
    let normals = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| normal(x, y));
    Some(([width, height], normals.collect()))
}

/// The next smaller level: four directions become one, each as strong as its alpha (K1 0x00420030).
///
/// The smallest levels are flat and the one before them half as steep, which keeps far surfaces from flickering. The original
/// mixes up width and height where a picture goes on at its other side; it shows only in pictures that aren't square.
pub(super) fn halve(normals: &[Normal], [width, height]: [usize; 2]) -> Vec<Normal> {
    const STEP: f64 = (1.0_f32 / 127.0) as f64;
    const FLAT: Normal = [128, 128, 255, 63];
    let (new_width, new_height) = ((width / 2).max(1), (height / 2).max(1));
    if new_width == 1 || new_height == 1 || (new_width, new_height) == (2, 2) {
        return vec![FLAT; new_width * new_height];
    }
    let merge = |x: usize, y: usize| {
        let (next_row, next_column) = ((y + 1) % width * width, (x + 1) % height);
        let four = [normals[y * width + x], normals[y * width + next_column]];
        let four = [four[0], four[1], normals[next_row + x], normals[next_row + next_column]];
        let strength = four.map(|normal| f64::from((f64::from(normal[3]) * f64::from(1.0_f32 / 255.0)) as f32));
        let part = |part: usize, i: usize| (f64::from(four[i][part]) * STEP - 1.0) * strength[i];
        let (mut across, up, out) = (
            part(0, 1) + part(0, 0) + part(0, 2) + part(0, 3),
            part(1, 0) + part(1, 1) + part(1, 2) + part(1, 3),
            part(2, 0) + part(2, 1) + part(2, 2) + part(2, 3),
        );
        let (mut up, mut out) = (up as f32, out as f32);
        if (new_width, new_height) == (4, 4) {
            across *= 0.5;
            up *= 0.5;
        }
        let square = f64::from(out) * f64::from(out) + f64::from(up) * f64::from(up) + across * across;
        let length = square.sqrt() as f32;
        if length == 0.0 {
            (across, up, out) = (0.0, 0.0, 1.0);
        } else {
            let shrink = 1.0 / f64::from(length);
            let short = f64::from(shrink as f32);
            across *= shrink;
            up = (short * f64::from(up)) as f32;
            out = (short * f64::from(out)) as f32;
        }
        let agreement = f64::from(length) * 0.25;
        let agreement = if agreement > 1.0 { 255 } else { (agreement * 255.0) as u8 };
        [byte(across), byte(up.into()), byte(out.into()), agreement]
    };
    let places = (0..height).step_by(2).flat_map(|y| (0..width).step_by(2).map(move |x| (x, y)));
    places.map(|(x, y)| merge(x, y)).collect()
}

/// A number from -1 to 1 as a byte. The fraction is cut off.
fn byte(part: f64) -> u8 {
    (part * 127.0 + 128.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_ground_points_up() {
        let (size, normals) = from_heights(&[90; 64], [8, 8], 5.0).expect("powers of two");
        assert_eq!((size, normals), ([8, 8], vec![[128, 128, 255, 255]; 64]));
        assert_eq!(halve(&[[128, 128, 255, 255]; 64], [8, 8]), [[128, 128, 254, 255]; 16], "254.99 is cut off");
    }

    /// The bytes were computed by hand from the instructions at K1 0x0041ff20 to 0x0041ffe4.
    #[test]
    fn slopes_lean_away_from_the_rise() {
        // One bright column: the pixel before it rises to the right, the bright one falls.
        let heights = [0, 255, 0, 0].repeat(4);
        let (_, normals) = from_heights(&heights, [4, 4], 1.0).expect("powers of two");
        // 1 / sqrt(2) = 0.7071: 127 times that is 89.8.
        assert_eq!(
            normals[..4],
            [[128, 217, 217, 255], [128, 38, 217, 255], [128, 128, 255, 255], [128, 128, 255, 255]]
        );
        // One bright row: red says how it falls into the next.
        let heights: Vec<u8> = [0, 255, 0, 0].into_iter().flat_map(|height| [height; 4]).collect();
        let (_, normals) = from_heights(&heights, [4, 4], 1.0).expect("powers of two");
        assert_eq!(
            [normals[0], normals[4], normals[8]],
            [[38, 128, 217, 255], [217, 128, 217, 255], [128, 128, 255, 255]]
        );
    }

    #[test]
    fn the_picture_goes_on_at_its_other_side() {
        let mut heights = [0; 16];
        heights[0] = 255;
        let (_, normals) = from_heights(&heights, [4, 4], 1.0).expect("powers of two");
        assert_eq!(normals[3], [128, 217, 217, 255], "the last column sees the first");
        assert_eq!(normals[12], [38, 128, 217, 255], "the last row sees the first");
    }

    #[test]
    fn sizes_are_powers_of_two_or_one_more() {
        assert!(from_heights(&[0; 24], [6, 4], 1.0).is_none());
        let (size, normals) = from_heights(&[0; 45], [9, 5], 1.0).expect("one more than 8 and 4");
        assert_eq!((size, normals.len()), ([8, 4], 32));
    }

    #[test]
    fn merged_directions_lose_strength_where_they_differ() {
        // Left and right halves of every block of four lean against each other.
        let lean = [[217, 128, 217, 255], [38, 128, 217, 255]].repeat(128);
        let merged = halve(&lean, [16, 16]);
        assert_eq!(merged.len(), 64);
        let [across, up, out, agreement] = merged[0];
        assert!((127..=129).contains(&across) && (127..=129).contains(&up) && out >= 254, "{:?}", merged[0]);
        assert!((178..=182).contains(&agreement), "the length of the mean is 0.71: {agreement}");
        // The levels of 4 by 4 and below are calmed.
        let steep = [[217, 128, 217, 255]; 64];
        let calmer = halve(&steep, [8, 8]);
        assert!(calmer[0][0] < 200 && calmer[0][2] > 217, "half as steep: {:?}", calmer[0]);
        assert_eq!(halve(&calmer, [4, 4]), [[128, 128, 255, 63]; 4], "flat");
        assert_eq!(halve(&[[217, 128, 217, 255]; 2], [2, 1]), [[128, 128, 255, 63]]);
    }

    #[test]
    fn long_pictures_have_levels_too() {
        for (width, height) in [(1, 8), (8, 1), (2, 16), (16, 2), (64, 1)] {
            let mut level = vec![[128, 128, 255, 255]; width * height];
            let mut size = [width, height];
            while size != [1, 1] {
                level = halve(&level, size);
                size = size.map(|side| (side / 2).max(1));
                assert_eq!(level.len(), size[0] * size[1], "{width} by {height}");
            }
        }
    }
}
