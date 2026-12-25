use std::path::Path;
use std::{fs, io};

/// Writes a picture as a PNG file: `rgba` are its pixels in rows from the top. Alpha is left out.
pub fn save(path: &Path, size: [u32; 2], rgba: &[u8]) -> io::Result<()> {
    let mut rows = Vec::with_capacity(rgba.len());
    for row in rgba.chunks(size[0] as usize * 4) {
        rows.push(0);
        rows.extend(row.as_chunks::<4>().0.iter().flat_map(|pixel| &pixel[..3]));
    }
    let mut head: Vec<u8> = size.iter().flat_map(|side| side.to_be_bytes()).collect();
    head.extend([8, 2, 0, 0, 0]);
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

/// Bytes in the zlib format without any compression.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let mut data = vec![0x78, 0x01];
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
