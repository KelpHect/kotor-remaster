//! Pictures as PNG files, for tools.

use std::path::Path;
use std::{fs, io};

/// Writes a picture. `rgb` has red, green and blue of every pixel, in rows from the top.
///
/// # Errors
///
/// Fails when the file can't be written.
pub fn write(path: &Path, size: [u32; 2], rgb: &[u8]) -> io::Result<()> {
    write_as(path, size, [8, 2], 3, rgb)
}

/// Writes a picture with one number of 16 bits for every pixel, in rows from the top.
///
/// # Errors
///
/// Fails when the file can't be written.
pub fn write_gray16(path: &Path, size: [u32; 2], values: &[u16]) -> io::Result<()> {
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_be_bytes()).collect();
    write_as(path, size, [16, 0], 2, &bytes)
}

fn write_as(path: &Path, size: [u32; 2], kind: [u8; 2], pixel: usize, bytes: &[u8]) -> io::Result<()> {
    let [width, height] = size;
    let mut rows = Vec::with_capacity(bytes.len() + height as usize);
    for row in bytes.chunks(width as usize * pixel) {
        // Each row says how it differs from the one before: not at all.
        rows.push(0);
        rows.extend(row);
    }
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &kind, &[0, 0, 0]].concat();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", head), (b"IDAT", stored(&rows)), (b"IEND", Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend(kind);
        file.extend(data);
        file.extend(crc(&file[start..]).to_be_bytes());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, file)
}

/// Bytes in the zlib format, without any compression.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(bytes.len() + bytes.len() / 0xFFFF * 5 + 16);
    data.extend([0x78, 0x01]);
    let mut blocks = bytes.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = bytes.iter().fold((1_u32, 0_u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65521;
        (a, (b + a) % 65521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    data
}

fn crc(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|byte| {
        (0..8).fold(byte as u32, |crc, _| crc >> 1 ^ if crc & 1 == 0 { 0 } else { 0xEDB8_8320 })
    });
    !bytes.iter().fold(!0_u32, |crc, byte| crc >> 8 ^ table[(crc as u8 ^ byte) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_the_check_numbers_that_every_reader_looks_at() {
        // The numbers that the PNG and zlib documents give for these bytes.
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
        assert_eq!(
            stored(b"Wikipedia")[2..],
            [&[1, 9, 0, 246, 255][..], b"Wikipedia", &0x11E6_0398_u32.to_be_bytes()].concat()
        );
    }
}
