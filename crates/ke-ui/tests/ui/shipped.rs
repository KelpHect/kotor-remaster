//! The files of an installed game as a source, and what has to hold for all of its layouts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::rc::Rc;

use ke_formats::gff::{Gender, Gff, Struct};
use ke_formats::{Blending, CodePage, Install, ResId, ResRef, ResType, TalkTable, Txi};
use ke_frame::{Blend, ImageId, ProgramView};
use ke_ui::front::MainMenu;
use ke_ui::{Font, Image, Input, Interface, Look, Screen, Source, Ui};

use crate::painter::Picture;

/// An installed game. Copies share the pictures that were loaded.
#[derive(Clone)]
pub struct Shipped {
    install: Rc<Install>,
    texts: Rc<TalkTable>,
    pub pictures: Rc<RefCell<Vec<Picture>>>,
    /// Pictures and fonts that were asked for and don't exist.
    pub missing: Rc<RefCell<Vec<String>>>,
    images: Rc<RefCell<HashMap<String, Image>>>,
}

impl Shipped {
    pub fn k1() -> Self {
        Self::open("KOTOR_INSTALL")
    }

    pub fn k2() -> Self {
        Self::open("KOTOR2_INSTALL")
    }

    fn open(variable: &str) -> Self {
        let folder = env::var_os(variable).unwrap_or_else(|| panic!("{variable} names the folder of the game"));
        let install = Install::open(folder).expect("a whole install");
        let texts = install.talk_table().expect("a whole table of texts");
        Self {
            install: Rc::new(install),
            texts: Rc::new(texts),
            pictures: Rc::default(),
            missing: Rc::default(),
            images: Rc::default(),
        }
    }

    pub fn layouts(&self) -> Vec<ResRef> {
        self.install.resources().names(ResType::GUI)
    }

    fn texture(&self, name: &str) -> Option<(Picture, Txi)> {
        let resource = self.install.resources().find_texture(ResRef::new(name)?)?;
        let bytes = resource.read().expect("a readable texture");
        if resource.id().kind == ResType::TPC {
            return Some(decode(&bytes));
        }
        let settings = self.install.read(ResId::new(ResRef::new(name)?, ResType::TXI));
        Some((decode_tga(&bytes), settings.map(|bytes| Txi::read(&bytes)).unwrap_or_default()))
    }
}

impl Source for Shipped {
    fn layout(&mut self, name: &str) -> Option<Struct> {
        let bytes = self.install.read(ResId::new(ResRef::new(name)?, ResType::GUI)).ok()?;
        Some(Gff::read(&bytes).expect("a whole layout").root)
    }

    fn image(&mut self, name: &str) -> Option<Image> {
        if let Some(image) = self.images.borrow().get(name) {
            return Some(*image);
        }
        let Some((picture, settings)) = self.texture(name) else {
            self.missing.borrow_mut().push(name.into());
            return None;
        };
        let mut pictures = self.pictures.borrow_mut();
        let blend = if settings.blending == Blending::Additive { Blend::Add } else { Blend::Alpha };
        let image = Image { id: ImageId(pictures.len() as u32), size: picture.size, blend };
        pictures.push(picture);
        self.images.borrow_mut().insert(name.into(), image);
        Some(image)
    }

    fn font(&mut self, name: &str) -> Option<Font> {
        let (_, settings) = self.texture(name)?;
        Some(Font::new(self.image(name)?, settings.font?, CodePage::Western))
    }

    fn text(&mut self, strref: u32) -> String {
        self.texts.text(strref, Gender::Male).into_owned()
    }
}

/// Reads a TGA file without compression, whose rows go from the bottom to the top.
fn decode_tga(bytes: &[u8]) -> Picture {
    let side = |offset: usize| u32::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]));
    let [width, height] = [side(12), side(14)];
    let parts = usize::from(bytes[16] / 8);
    assert_eq!((bytes[2], bytes[17] & 0x20), (2, 0), "a kind of TGA the games don't use for the interface");
    let rows: Vec<&[u8]> = bytes[18 + usize::from(bytes[0])..].chunks(width as usize * parts).collect();
    let pixels = rows[..height as usize].iter().rev().flat_map(|row| row.chunks(parts));
    let pixels = pixels.map(|pixel| [pixel[2], pixel[1], pixel[0], pixel.get(3).copied().unwrap_or(255)]);
    Picture { size: [width, height], pixels: pixels.collect() }
}

/// Reads the largest picture of a TPC file. Its rows go from the bottom to the top.
fn decode(bytes: &[u8]) -> (Picture, Txi) {
    let number = |offset: usize| u32::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]));
    let is_packed = bytes[..4] != [0; 4];
    let (size, encoding, levels) = ([number(8), number(10)], bytes[12], bytes[13]);
    let data = &bytes[128..];
    let level_size = |level: u32| {
        let [width, height] = size.map(|side| (side >> level).max(1) as usize);
        match (is_packed, encoding) {
            (true, 2) => width.div_ceil(4) * height.div_ceil(4) * 8,
            (true, _) => width.div_ceil(4) * height.div_ceil(4) * 16,
            (false, 1) => width * height,
            (false, 2) => width * height * 3,
            (false, _) => width * height * 4,
        }
    };
    let mut picture = Picture::new(size, [0, 0, 0, 255]);
    let [width, height] = size;
    let mut put = |x: u32, y: u32, color: [u8; 4]| {
        if x < width && y < height {
            picture.pixels[((height - 1 - y) * width + x) as usize] = color;
        }
    };
    if is_packed {
        let block_size = if encoding == 2 { 8 } else { 16 };
        for (number, block) in data[..level_size(0)].chunks(block_size).enumerate() {
            let (left, top) = (number as u32 % width.div_ceil(4) * 4, number as u32 / width.div_ceil(4) * 4);
            let colors = unpack(block);
            for (pixel, color) in (0..16).zip(colors) {
                put(left + pixel % 4, top + pixel / 4, color);
            }
        }
    } else {
        let parts = level_size(0) / (width * height) as usize;
        for (number, pixel) in (0..).zip(data[..level_size(0)].chunks(parts)) {
            let color = match *pixel {
                [gray] => [gray, gray, gray, 255],
                [red, green, blue] => [red, green, blue, 255],
                [red, green, blue, alpha] => [red, green, blue, alpha],
                _ => unreachable!("one, three or four parts"),
            };
            put(number % width, number / width, color);
        }
    }
    let end: usize = (0..u32::from(levels.max(1))).map(level_size).sum();
    (picture, Txi::read(&data[end.min(data.len())..]))
}

/// The sixteen pixels of a block of DXT1 (8 bytes) or DXT5 (16 bytes).
fn unpack(block: &[u8]) -> [[u8; 4]; 16] {
    let (alphas, colors) = block.split_at(block.len() - 8);
    let color = |offset: usize| {
        let packed = u16::from_le_bytes([colors[offset], colors[offset + 1]]);
        [packed >> 11 << 3, packed >> 5 << 2 & 0xFF, packed << 3 & 0xFF].map(|part| (part | part >> 5) as u8)
    };
    let (first, second) = (color(0), color(2));
    let mix = |a: [u8; 3], b: [u8; 3]| [0, 1, 2].map(|i| ((2 * u16::from(a[i]) + u16::from(b[i])) / 3) as u8);
    let half = [0, 1, 2].map(|i| ((u16::from(first[i]) + u16::from(second[i])) / 2) as u8);
    let has_holes = alphas.is_empty() && colors[..2].iter().rev().le(colors[2..4].iter().rev());
    let palette =
        if has_holes { [first, second, half, [0; 3]] } else { [first, second, mix(first, second), mix(second, first)] };
    let picks = u32::from_le_bytes([colors[4], colors[5], colors[6], colors[7]]);
    let mut pixels = [[0; 4]; 16];
    for (number, pixel) in pixels.iter_mut().enumerate() {
        let pick = (picks >> (2 * number) & 3) as usize;
        let [red, green, blue] = palette[pick];
        *pixel = [red, green, blue, if has_holes && pick == 3 { 0 } else { 255 }];
    }
    if let [first, second, picks @ ..] = alphas {
        let picks = picks.iter().rev().fold(0_u64, |all, byte| all << 8 | u64::from(*byte));
        let (a, b) = (u32::from(*first), u32::from(*second));
        for (number, pixel) in pixels.iter_mut().enumerate() {
            let pick = (picks >> (3 * number) & 7) as u32;
            pixel[3] = match pick {
                0 => a,
                1 => b,
                _ if a > b => ((8 - pick) * a + (pick - 1) * b) / 7,
                6 => 0,
                7 => 255,
                _ => ((6 - pick) * a + (pick - 1) * b) / 5,
            } as u8;
        }
    }
    pixels
}

/// A screen that shows a layout as the file has it.
struct AsIs(&'static str);

impl Screen for AsIs {
    fn look(&self) -> Look {
        Look { layout: self.0, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

/// Opens layouts and returns the pictures that don't exist.
fn open_all(shipped: &Shipped, layouts: &[ResRef]) -> Vec<String> {
    let mut interface = Interface::new(shipped.clone());
    for layout in layouts {
        interface.open(AsIs(layout.as_str().to_owned().leak()));
        interface.frame(&ProgramView::default(), &[Input::PointerLeft], 0.0, [1024, 768]);
    }
    assert_eq!(interface.open_layouts().count(), layouts.len());
    let mut missing = shipped.missing.borrow().clone();
    missing.sort();
    missing.dedup();
    missing
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_layout_of_k1_opens() {
    let shipped = Shipped::k1();
    let layouts = shipped.layouts();
    assert_eq!(layouts.len(), 86);
    // Placeholders: the screens fill these controls with something else.
    let missing = [
        "georgem",
        "lbl_live02",
        "lbl_live03",
        "lbl_live04",
        "lbl_live05",
        "po_mhk47",
        "po_mzaalbar",
        "po_no",
        "screen",
    ];
    assert_eq!(open_all(&shipped, &layouts), missing);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_layout_of_k2_opens() {
    let shipped = Shipped::k2();
    let layouts = shipped.layouts();
    assert_eq!(layouts.len(), 159);
    // Many are leftovers of K1 and of the version for the console, whose pictures don't exist.
    open_all(&shipped, &layouts);
}

/// The screens of the front end find every control they ask for.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_front_end_of_k1_knows_its_layouts() {
    let mut interface = Interface::new(Shipped::k1());
    interface.open(MainMenu);
    interface.frame(&ProgramView::default(), &[Input::PointerLeft], 0.0, [1024, 768]);
    assert_eq!(interface.open_layouts().collect::<Vec<_>>(), ["mainmenu"]);
    assert_eq!(interface.unknown_tags(), &[] as &[String]);
}
