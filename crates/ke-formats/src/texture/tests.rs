use super::{Arrangement, PixelFormat, Texture};
use crate::damage::damage;
use crate::{Blending, ProcedureKind, ResRef, ResType, Txi};

/// A TPC file: the size of the compressed first level, width, height, kind of pixels, levels, then all the rest.
fn tpc(compressed: u32, width: u16, height: u16, encoding: u8, levels: u8, rest: &[&[u8]]) -> Vec<u8> {
    let mut file = vec![0; 128];
    file[..4].copy_from_slice(&compressed.to_le_bytes());
    file[4..8].copy_from_slice(&0.25_f32.to_le_bytes());
    file[8..10].copy_from_slice(&width.to_le_bytes());
    file[10..12].copy_from_slice(&height.to_le_bytes());
    file[12] = encoding;
    file[13] = levels;
    file.extend(rest.concat());
    file
}

fn read_tpc(file: &[u8]) -> Texture {
    Texture::read(ResType::TPC, file).expect("a whole texture")
}

/// A block of 8 bytes whose pixels all have this colour, in 5, 6 and 5 bits.
fn plain(color: u16) -> [u8; 8] {
    let [low, high] = color.to_le_bytes();
    [low, high, 0, 0, 0, 0, 0, 0]
}

const RED: u16 = 0xf800;
const GREEN: u16 = 0x07e0;
const BLUE: u16 = 0x001f;

#[test]
fn keeps_rows_in_the_order_of_the_file() {
    let gray = read_tpc(&tpc(0, 2, 2, 1, 1, &[&[1, 2, 3, 4], b"isbumpmap 1\r\n"]));
    assert_eq!((gray.format, gray.width, gray.height, gray.alpha_mean), (PixelFormat::Gray8, 2, 2, 0.25));
    assert_eq!((gray.level(0, 0), gray.decode(0, 0)[2]), (&[1, 2, 3, 4][..], [3, 3, 3, 255]));
    assert!(gray.settings.expect("a TPC file has its settings in it").is_bump_map);
    let rgb = read_tpc(&tpc(0, 1, 2, 2, 1, &[&[1, 2, 3, 4, 5, 6]]));
    assert_eq!((rgb.format, rgb.level(0, 0)), (PixelFormat::Rgba8, &[1, 2, 3, 255, 4, 5, 6, 255][..]));
    let rgba = read_tpc(&tpc(0, 2, 1, 4, 2, &[&[1, 2, 3, 4, 5, 6, 7, 8], &[9, 9, 9, 9]]));
    assert_eq!((rgba.level(0, 0), rgba.level(0, 1)), (&[1, 2, 3, 4, 5, 6, 7, 8][..], &[9; 4][..]));
}

#[test]
fn keeps_blocks_packed_and_unpacks_them_for_tools() {
    // Red and green, all four mixes in the first row. The first colour is the larger number.
    let mixes = [0x00, 0xf8, 0xe0, 0x07, 0b1110_0100, 0, 0, 0];
    let texture = read_tpc(&tpc(8 * 4, 8, 8, 2, 2, &[&mixes, &plain(BLUE), &plain(RED), &plain(GREEN), &plain(BLUE)]));
    assert_eq!((texture.format, texture.levels, texture.data.len()), (PixelFormat::Bc1, 2, 40));
    let pixels = texture.decode(0, 0);
    let row = [[255, 0, 0, 255], [0, 255, 0, 255], [170, 85, 0, 255], [85, 170, 0, 255], [0, 0, 255, 255]];
    assert_eq!(pixels[..5], row);
    assert_eq!((pixels[32], pixels[36]), ([255, 0, 0, 255], [0, 255, 0, 255]), "the second row of blocks");
    assert_eq!(texture.decode(0, 1), [[0, 0, 255, 255]; 16]);
    // With the smaller number first, the third mix is the middle and the fourth is black, but not transparent.
    let swapped = read_tpc(&tpc(16, 4, 4, 2, 1, &[&[0xe0, 0x07, 0x00, 0xf8, 0b1110_0100, 0, 0, 0]]));
    assert_eq!(swapped.decode(0, 0)[2..4], [[127, 127, 0, 255], [0, 0, 0, 255]]);
}

#[test]
fn mixes_alpha_in_both_ways() {
    // Every pixel of a row takes the next mix.
    let which = [0b1000_1000, 0b1100_0110, 0b1111_1010, 0, 0, 0];
    let alpha = |a: u8, b: u8| [&[a, b][..], &which, &plain(RED)].concat();
    let first_eight =
        |file: Vec<u8>| -> Vec<u8> { read_tpc(&file).decode(0, 0)[..8].iter().map(|pixel| pixel[3]).collect() };
    assert_eq!(first_eight(tpc(16, 4, 4, 4, 1, &[&alpha(210, 0)])), [210, 0, 180, 150, 120, 90, 60, 30]);
    assert_eq!(first_eight(tpc(16, 4, 4, 4, 1, &[&alpha(0, 100)])), [0, 100, 20, 40, 60, 80, 0, 255]);
}

#[test]
fn unpacks_textures_that_do_not_fill_their_blocks() {
    let file = tpc(16, 2, 2, 2, 2, &[&plain(GREEN), &plain(BLUE)]);
    let texture = read_tpc(&file);
    assert_eq!((texture.format, texture.levels), (PixelFormat::Rgba8, 2), "Direct3D has no blocks of 2 by 2 pixels");
    assert_eq!(texture.decode(0, 0), [[0, 255, 0, 255]; 4]);
    assert_eq!(texture.decode(0, 1), [[0, 0, 255, 255]]);
}

#[test]
fn splits_a_cube_into_its_sides() {
    let side = |color| [[0; 8], plain(color)].concat();
    let sides: Vec<Vec<u8>> = (0..6).map(|i| side(i + 1)).collect();
    let small = [0; 32];
    let parts: Vec<&[u8]> = sides.iter().flat_map(|side| [&side[..], &small[..]]).collect();
    let cube = read_tpc(&tpc(16, 4, 24, 4, 3, &[&parts.concat(), b"cube 1\r\n"]));
    assert_eq!((cube.arrangement, cube.width, cube.height, cube.levels), (Arrangement::Cube, 4, 4, 3));
    assert_eq!((0..6).map(|i| cube.level(i, 0)[8]).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6], "in the order of the file");
    assert!(cube.settings.is_some_and(|settings| settings.cube));
}

#[test]
fn splits_an_animation_into_its_pictures() {
    // Two pictures of 8 by 4 pixels. Each has four levels: two blocks, then one three times.
    let picture = |color| [plain(color), plain(color), plain(0), plain(0), plain(0)].concat();
    let text = b"proceduretype cycle\r\nnumx 1\r\nnumy 2\r\nfps 15\r\n";
    let file = tpc(80, 8, 8, 2, 1, &[&picture(RED), &picture(BLUE), text]);
    let texture = read_tpc(&file);
    assert_eq!(texture.arrangement, Arrangement::Frames { columns: 1, rows: 2 });
    assert_eq!((texture.width, texture.height, texture.levels), (8, 4, 4));
    assert_eq!((texture.decode(0, 0)[0], texture.decode(1, 0)[31]), ([255, 0, 0, 255], [0, 0, 255, 255]));
    let procedure = texture.settings.and_then(|settings| settings.procedure).expect("the pictures change");
    assert_eq!(procedure.kind, ProcedureKind::Cycle { fps: 15.0 });
}

/// In both games this takes the shine from grenades and stun batons.
#[test]
fn loses_the_first_setting_of_a_long_texture_with_all_levels() {
    let text = b"envmaptexture CM_Baremetal\r\nblending additive\r\n";
    let blocks = [plain(RED); 5].concat();
    let settings = |file: &[u8]| -> Txi { read_tpc(file).settings.expect("a TPC file has its settings in it") };
    let environment = ResRef::new("cm_baremetal");
    let long = settings(&tpc(16, 4, 8, 2, 4, &[&blocks, text]));
    assert_eq!((long.environment, long.blending), (None, Blending::Additive));
    let without_the_last_level = settings(&tpc(16, 4, 8, 2, 3, &[&blocks[..32], text]));
    assert_eq!(without_the_last_level.environment, environment);
    let square = settings(&tpc(32, 8, 8, 2, 4, &[&[plain(RED); 7].concat(), text]));
    assert_eq!(square.environment, environment);
}

fn tga(kind: u8, width: u8, height: u8, bits: u8, pixels: &[u8]) -> Vec<u8> {
    let header = [2, 0, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, width, 0, height, 0, bits, 0x28];
    [&header[..], b"id", pixels].concat()
}

#[test]
fn reads_tga_files_with_the_first_row_at_the_bottom() {
    let read = |file: &[u8]| Texture::read(ResType::TGA, file).expect("a whole texture");
    let colors = read(&tga(2, 1, 2, 24, &[3, 2, 1, 6, 5, 4]));
    assert_eq!((colors.data, colors.alpha_mean), (vec![1, 2, 3, 255, 4, 5, 6, 255], 1.0));
    let alpha = read(&tga(2, 2, 1, 32, &[3, 2, 1, 255, 6, 5, 4, 0]));
    assert_eq!((alpha.data, alpha.alpha_mean), (vec![1, 2, 3, 255, 4, 5, 6, 0], 0.5));
    let gray = read(&tga(3, 2, 1, 8, &[7, 8]));
    assert_eq!((gray.format, gray.data), (PixelFormat::Gray8, vec![7, 8]));
    // A run of three pixels, then two single ones.
    let runs = read(&tga(10, 5, 1, 24, &[0x82, 3, 2, 1, 0x01, 6, 5, 4, 9, 8, 7]));
    assert_eq!(runs.data, [[1, 2, 3, 255], [1, 2, 3, 255], [1, 2, 3, 255], [4, 5, 6, 255], [7, 8, 9, 255]].concat());
    assert!(Texture::read(ResType::TGA, &tga(1, 1, 1, 8, &[0])).is_err(), "palettes aren't read");
}

#[test]
fn reads_as_many_levels_of_a_dds_file_as_there_are() {
    let mut file = Vec::new();
    for number in [8_u32, 4, 3, 16, 0.5_f32.to_bits()] {
        file.extend(number.to_le_bytes());
    }
    file.extend([plain(RED), plain(RED), plain(GREEN)].concat());
    let texture = Texture::read(ResType::DDS, &file).expect("a whole texture");
    assert_eq!((texture.format, texture.width, texture.height, texture.levels), (PixelFormat::Bc1, 8, 4, 2));
    assert_eq!((texture.alpha_mean, texture.decode(0, 1)[7]), (0.5, [0, 255, 0, 255]));
}

#[test]
fn refuses_sizes_that_do_not_fit() {
    for (file, problem) in [
        (tpc(0, 0, 4, 1, 1, &[]), "0 by 4 pixels"),
        (tpc(0, 4, 4, 1, 4, &[&[0; 64]]), "4 levels"),
        (tpc(0, 4, 4, 1, 0, &[&[0; 64]]), "0 levels"),
        (tpc(0, 4, 4, 7, 1, &[&[0; 64]]), "kind 7"),
        (tpc(16, 8, 8, 2, 1, &[&[0; 64]]), "16 bytes for 8 by 8"),
        (tpc(64, 8, 8, 2, 1, &[&[0; 64], b"numx 0"]), "0 by 1 pictures"),
        (tpc(0, 4, 4, 1, 1, &[&[0; 15]]), "16 bytes expected, 15 left"),
    ] {
        let error = Texture::read(ResType::TPC, &file).expect_err("the sizes contradict each other").to_string();
        assert!(error.contains(problem), "{error}");
    }
}

/// Reads a texture and unpacks all of it. Says how large it is.
fn read_whole(kind: ResType, bytes: &[u8]) -> Option<usize> {
    let texture = Texture::read(kind, bytes).ok()?;
    let mut size = 0;
    for image in 0..texture.arrangement.count() {
        for level in 0..texture.levels {
            size += texture.level(image, level).len();
            assert_eq!(texture.decode(image, level).len(), texture.level_size(level).iter().product::<u32>() as usize);
        }
    }
    assert_eq!(size, texture.data.len(), "the levels fill the data");
    Some(size)
}

#[test]
fn survives_damage() {
    let animation = tpc(48, 8, 4, 2, 1, &[&[7; 48], b"proceduretype cycle\r\nnumx 2\r\nnumy 1\r\nfps 5\r\n"]);
    damage(&animation, |bytes| read_whole(ResType::TPC, bytes));
    damage(&tpc(16, 4, 24, 4, 3, &[&[9; 6 * 48], b"cube 1\r\n"]), |bytes| read_whole(ResType::TPC, bytes));
    damage(&tpc(0, 4, 2, 1, 2, &[&[1; 10]]), |bytes| read_whole(ResType::TPC, bytes));
    let runs = [0x86, 1, 2, 3, 0x02, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    damage(&tga(10, 5, 2, 24, &runs), |bytes| read_whole(ResType::TGA, bytes));
    let dds = [&[8, 0, 0, 0, 4, 0, 0, 0, 3, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 63][..], &[5; 40]].concat();
    damage(&dds, |bytes| read_whole(ResType::DDS, bytes));
}
