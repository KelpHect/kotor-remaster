//! The files of an installed game as a source, and what has to hold for all of its layouts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::rc::Rc;

use ke_formats::gff::{Gender, Gff, Struct};
use ke_formats::texture::Texture;
use ke_formats::{Blending, CodePage, Game, Install, ResId, ResRef, ResType, TalkTable, TwoDa, Txi};
use ke_frame::{Blend, DrawItem, Filter, ImageId};
use ke_ui::{Font, Image, Input, Interface, Look, Placement, Screen, Source, Ui};

use crate::memory::frame;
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
    /// Makes every text longer by this part of it, as a translation may.
    longer: f32,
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
            longer: 0.0,
        }
    }

    /// The same game with texts that are longer by this part of them.
    pub fn with_longer_texts(self, longer: f32) -> Self {
        Self { longer, ..self }
    }

    pub fn layouts(&self) -> Vec<ResRef> {
        self.install.resources().names(ResType::GUI)
    }

    fn texture(&self, name: &str) -> Option<(Picture, Txi)> {
        let resource = self.install.resources().find_texture(ResRef::new(name)?)?;
        let bytes = resource.read().expect("a readable texture");
        let texture = Texture::read(resource.id().kind, &bytes).expect("a whole texture");
        // The first row of a texture is the lowest one of the picture.
        let rows = texture.decode(0, 0);
        let pixels = rows.chunks(texture.width as usize).rev().flatten().copied().collect();
        let picture = Picture { size: [texture.width, texture.height], pixels };
        let settings = texture.settings.or_else(|| {
            let bytes = self.install.read(ResId::new(ResRef::new(name)?, ResType::TXI)).ok()?;
            Some(Txi::read(&bytes))
        });
        Some((picture, settings.unwrap_or_default()))
    }
}

impl Source for Shipped {
    fn game(&self) -> Game {
        self.install.game()
    }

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
        let filter = if settings.filter { Filter::Linear } else { Filter::Nearest };
        let image = Image { id: ImageId(pictures.len() as u32), size: picture.size, blend, filter };
        pictures.push(picture);
        self.images.borrow_mut().insert(name.into(), image);
        Some(image)
    }

    fn font(&mut self, name: &str) -> Option<Font> {
        let (_, settings) = self.texture(name)?;
        Some(Font::new(self.image(name)?, settings.font?, CodePage::Western))
    }

    fn text(&mut self, strref: u32) -> String {
        let text = self.texts.text(strref, Gender::Male).into_owned();
        let more = (text.chars().count() as f32 * self.longer) as usize;
        let more: String = text.chars().filter(|letter| letter.is_alphabetic()).take(more).collect();
        if more.is_empty() { text } else { format!("{text} {more}") }
    }

    fn table(&mut self, name: &str) -> Option<TwoDa> {
        let bytes = self.install.read(ResId::new(ResRef::new(name)?, ResType::TWO_DA)).ok()?;
        Some(TwoDa::read(&bytes).expect("a whole table"))
    }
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
        frame(&mut interface, &[Input::PointerLeft], 0.0, [1024, 768]);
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

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_texts_of_the_layouts_keep_their_size() {
    let shipped = Shipped::k1();
    let mut smaller = Vec::new();
    for layout in shipped.layouts() {
        let mut interface = Interface::new(shipped.clone());
        interface.open(AsIs(layout.as_str().to_owned().leak()));
        let (list, _) = frame(&mut interface, &[], 0.0, [1600, 1200]);
        let pictures = shipped.pictures.borrow();
        let is_small = |item: &DrawItem| {
            let DrawItem::Quad(quad) = item else { return false };
            let (place, part) = (quad.corners[2] - quad.corners[0], quad.uv[2] - quad.uv[0]);
            let is_letter = quad.uv.iter().any(|corner| corner.x.fract() != 0.0);
            is_letter && quad.image.is_some_and(|id| place.y < 0.95 * part.y * pictures[id.0 as usize].size[1] as f32)
        };
        if list.items.iter().any(is_small) {
            smaller.push(layout);
        }
    }
    // The heads-up display has long names in its labels only until it fills them.
    smaller.retain(|layout| !layout.as_str().starts_with("mi") && layout.as_str() != "maininterface");
    assert_eq!(smaller, []);
}

/// The heads-up display.
struct Hud;

impl Screen for Hud {
    fn look(&self) -> Look {
        Look { layout: "mipc2", placement: Placement::Spread, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

/// Every layout for a size of the display comes out of the one for another size, within the few pixels by which they were
/// placed by hand.
fn hud_sizes_agree(shipped: &Shipped, sizes: [[u32; 2]; 2]) {
    /// Knows the layout for one size only.
    struct Only(Shipped, &'static str);

    impl Source for Only {
        fn game(&self) -> Game {
            self.0.game()
        }

        fn layout(&mut self, name: &str) -> Option<Struct> {
            self.0.layout(name).filter(|_| name.contains(self.1))
        }

        fn image(&mut self, name: &str) -> Option<Image> {
            self.0.image(name)
        }

        fn font(&mut self, name: &str) -> Option<Font> {
            self.0.font(name)
        }

        fn text(&mut self, strref: u32) -> String {
            self.0.text(strref)
        }

        fn table(&mut self, _: &str) -> Option<TwoDa> {
            None
        }
    }

    let name = |size: [u32; 2]| if size[1] == 1200 { "16x12" } else { "10x7" };
    let nodes = |from: [u32; 2]| {
        let mut interface = Interface::new(Only(shipped.clone(), name(from)));
        interface.open(Hud);
        frame(&mut interface, &[], 0.0, sizes[1]);
        let mut nodes = interface.describe();
        nodes.sort_by(|a, b| a.tag.cmp(&b.tag));
        nodes
    };
    let (made, own) = (nodes(sizes[0]), nodes(sizes[1]));
    assert_eq!(made.len(), own.len());
    assert!(own.len() > 40);
    for (made, own) in made.iter().zip(&own) {
        let far = (made.place.min - own.place.min).abs().max((made.place.max - own.place.max).abs());
        assert!(far.x <= 6.0 && far.y <= 6.0, "{} at {:?} instead of {:?}", own.tag, made.place, own.place);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_heads_up_display_of_k1_can_be_spread() {
    hud_sizes_agree(&Shipped::k1(), [[1024, 768], [1600, 1200]]);
}

/// K2 has only one, which it stretches (K2 0x00747210).
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_heads_up_display_of_k2_is_stretched() {
    let places = |size| {
        let mut interface = Interface::new(Shipped::k2());
        interface.open(Hud);
        frame(&mut interface, &[], 0.0, size);
        interface.describe().into_iter().map(|node| (node.tag, node.place)).collect::<Vec<_>>()
    };
    let (small, large) = (places([800, 600]), places([1600, 1200]));
    assert!(small.iter().any(|(tag, _)| tag == "BTN_ACTION5"));
    for ((tag, small), (_, large)) in small.iter().zip(&large) {
        assert_eq!((large.min, large.max), (small.min * 2.0, small.max * 2.0), "{tag}");
    }
}
