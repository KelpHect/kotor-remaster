use super::PixelFormat;

/// Turns pixels of any format into red, green, blue and alpha.
pub(super) fn decode(format: PixelFormat, bytes: &[u8], width: usize, height: usize) -> Vec<[u8; 4]> {
    match format {
        PixelFormat::Gray8 => bytes.iter().map(|gray| [*gray, *gray, *gray, 255]).collect(),
        PixelFormat::Rgba8 => bytes.as_chunks().0.to_vec(),
        PixelFormat::Bc1 => decode_blocks(bytes, 8, width, height, |block| color_block(block, true)),
        PixelFormat::Bc3 => decode_blocks(bytes, 16, width, height, |block| {
            let (alpha, color) = block.split_at(8);
            let mut pixels = color_block(color, false);
            for (pixel, alpha) in pixels.iter_mut().zip(alpha_block(alpha)) {
                pixel[3] = alpha;
            }
            pixels
        }),
    }
}

fn decode_blocks(
    bytes: &[u8],
    block_bytes: usize,
    width: usize,
    height: usize,
    decode: impl Fn(&[u8]) -> [[u8; 4]; 16],
) -> Vec<[u8; 4]> {
    let mut pixels = vec![[0; 4]; width * height];
    for (index, block) in bytes.chunks_exact(block_bytes).enumerate() {
        let (left, top) = (index % width.div_ceil(4) * 4, index / width.div_ceil(4) * 4);
        for (i, pixel) in decode(block).into_iter().enumerate() {
            let (x, y) = (left + i % 4, top + i / 4);
            if x < width && y < height {
                pixels[y * width + x] = pixel;
            }
        }
    }
    pixels
}

/// Two colours, and which mix of them each pixel has. With `three_colors` the order of the two can say that the third
/// mix is the middle and the fourth black.
fn color_block(block: &[u8], three_colors: bool) -> [[u8; 4]; 16] {
    let ends = [u16::from_le_bytes([block[0], block[1]]), u16::from_le_bytes([block[2], block[3]])];
    let [a, b] = ends.map(|color| {
        let widen = |value: u16, most: u32| ((u32::from(value) * 255 + most / 2) / most) as u8;
        [widen(color >> 11, 31), widen(color >> 5 & 0x3f, 63), widen(color & 0x1f, 31)]
    });
    let mix = |of_a: u16, of_b: u16| {
        std::array::from_fn(|i| ((u16::from(a[i]) * of_a + u16::from(b[i]) * of_b) / (of_a + of_b)) as u8)
    };
    let colors: [[u8; 3]; 4] =
        if three_colors && ends[0] <= ends[1] { [a, b, mix(1, 1), [0; 3]] } else { [a, b, mix(2, 1), mix(1, 2)] };
    let which = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|i| {
        let [r, g, b] = colors[(which >> (2 * i) & 3) as usize];
        [r, g, b, 255]
    })
}

/// Two alphas, and which mix of them each pixel has.
fn alpha_block(block: &[u8]) -> [u8; 16] {
    let [a, b] = [block[0], block[1]].map(u16::from);
    let mix = |of_a: u16, of_b: u16| ((a * of_a + b * of_b) / (of_a + of_b)) as u8;
    let alphas: [u8; 8] = std::array::from_fn(|i| match (i as u16, a > b) {
        (0, _) => block[0],
        (1, _) => block[1],
        (i, true) => mix(8 - i, i - 1),
        (i @ 2..=5, false) => mix(6 - i, i - 1),
        (6, false) => 0,
        (_, false) => 255,
    });
    let which = block[2..].iter().rev().fold(0_u64, |bits, byte| bits << 8 | u64::from(*byte));
    std::array::from_fn(|i| alphas[(which >> (3 * i) & 7) as usize])
}
