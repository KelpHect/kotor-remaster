/// The surface of a world as pictures: north up, twice as wide as high, longitude 0 in the middle.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    /// How many rows each picture has.
    pub rows: usize,
    /// Red, green and blue: the share of light that the ground throws back, to the power of 1 / 2.2.
    pub color: Vec<[u8; 3]>,
    /// How high the ground lies, from the lowest place to the highest.
    pub height: Vec<u16>,
    /// The height in metres, against the mean radius, that 0 stands for.
    pub lowest: f32,
    /// The height in metres that 65535 stands for.
    pub highest: f32,
}

impl Maps {
    /// Makes one pixel of every four. Heights come in kilometres.
    pub(crate) fn halved(rows: usize, colors: &[ke_math::Vec3], heights: &[f32]) -> Self {
        let width = rows * 2;
        let fours = (0..rows / 2).flat_map(|row| {
            (0..rows).map(move |column| {
                let first = (row * width + column) * 2;
                [first, first + 1, first + width, first + width + 1]
            })
        });
        let small: Vec<f32> = fours.clone().map(|four| four.iter().map(|i| heights[*i]).sum::<f32>() * 250.0).collect();
        let (lowest, highest) = small.iter().fold((f32::MAX, f32::MIN), |(low, high), h| (low.min(*h), high.max(*h)));
        let scale = 65535.0 / (highest - lowest).max(1.0);
        Self {
            rows: rows / 2,
            color: fours
                .map(|four| {
                    let sum = four.iter().fold(ke_math::Vec3::ZERO, |sum, i| sum + colors[*i]);
                    (sum * 0.25).to_array().map(|c| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8)
                })
                .collect(),
            height: small.iter().map(|h| ((h - lowest) * scale).round() as u16).collect(),
            lowest,
            highest,
        }
    }
}
