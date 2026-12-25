use ke_math::{Vec2, Vec3};

/// A piece of a picture between four points in the world. Its front is where the corners go against the clock.
pub type Quad = [Corner; 4];

/// A corner of a [`Quad`], as the shader reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Corner {
    /// Where it is.
    pub position: Vec3,
    /// Red, green, blue and alpha. They multiply those of the texture.
    pub color: [u8; 4],
    /// The place on the texture. V goes up, as in the files.
    pub uv: Vec2,
}

/// A colour from 0 to 1 with the opacity as its fourth part. Sprites round to the next of 256 steps, streaks and strips cut
/// off what is over one.
pub(crate) fn color(color: Vec3, alpha: f32, rounding: fn(f32) -> f32) -> [u8; 4] {
    color.extend(alpha).to_array().map(|part| rounding(part * 255.0) as u8)
}

/// The left, lower, right and upper border of a picture in a texture with some of them beside and below each other.
pub(crate) fn picture_borders(number: i32, grid: [u32; 2]) -> [f32; 4] {
    let [columns, rows] = grid.map(|count| count.clamp(1, 1 << 16) as i32);
    let (column, row) = ((number % columns) as f32, (number / columns) as f32);
    let (width, height) = (1.0 / columns as f32, 1.0 / rows as f32);
    [column * width, 1.0 - (row + 1.0) * height, (column + 1.0) * width, 1.0 - row * height]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_counted_from_the_upper_left() {
        assert_eq!(picture_borders(0, [4, 2]), [0.0, 0.5, 0.25, 1.0]);
        assert_eq!(picture_borders(6, [4, 2]), [0.5, 0.0, 0.75, 0.5]);
        assert_eq!(picture_borders(3, [0, 0]), [0.0, -3.0, 1.0, -2.0], "past the end the texture repeats");
    }

    #[test]
    fn a_corner_is_24_bytes_and_colours_round_as_asked() {
        assert_eq!(size_of::<Quad>(), 96);
        let gray = Vec3::new(0.5, 1.0, 2.0);
        assert_eq!(color(gray, 0.999, f32::round_ties_even), [128, 255, 255, 255]);
        assert_eq!(color(gray, 0.999, f32::trunc), [127, 255, 255, 254]);
    }
}
