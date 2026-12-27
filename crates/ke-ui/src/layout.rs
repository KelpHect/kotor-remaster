//! Reads layouts: what a `.gui` file says becomes the controls of a panel.
//!
//! A field that is missing has the value the original uses then (K1 0x0040a680, 0x004153e0, 0x00416050, 0x0041b8e0 and
//! the loaders of the controls).

use std::sync::Arc;

use ke_formats::gff::Struct;
use ke_formats::{CodePage, ResRef};
use ke_math::Vec3;

use crate::control::{Control, Kind, List, Progress, Slider, Wish};
use crate::face::{Face, FaceKind};
use crate::fit::{Stretch, spread};
use crate::list::ListBox;
use crate::scroll_bar::ScrollBar;
use crate::source::Library;
use crate::text::{Alignment, Text};
use crate::{Border, Extent, FillStyle, Image, color};

/// What a layout holds besides its controls.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub extent: Extent,
    /// Behind everything. None when nothing is painted.
    pub color: Option<Vec3>,
    pub alpha: f32,
    pub border: Border,
    /// Where the picture behind everything lies, when it doesn't cover the whole panel.
    pub picture: Option<Extent>,
    /// In the order of their numbers, in which they are drawn.
    pub controls: Vec<Control>,
}

impl Layout {
    pub(crate) fn load(library: &mut Library, name: &str) -> Option<Self> {
        let root = library.layout(name)?;
        let mut loader = Loader { library };
        let mut controls: Vec<Control> = Vec::new();
        for structure in root.list("CONTROLS") {
            let control = loader.control(structure);
            // A number that is used twice belongs to the later control (K1 0x0040b930).
            controls.retain(|other| control.id < 0 || other.id != control.id);
            controls.push(control);
        }
        controls.sort_by_key(|control| if control.id < 0 { i32::MAX } else { control.id });
        Some(Self {
            extent: extent(&root),
            color: background(&root, Vec3::splat(-1.0)),
            alpha: root.f32("ALPHA").unwrap_or(1.0),
            border: loader.border(&root, "BORDER"),
            picture: None,
            controls,
        })
    }
}

/// How wide a row with abilities is in K2, in the size of its layouts (K2 0x00899cb0).
const CHAIN: i32 = 262;

impl Layout {
    /// Lays another layout over this one, at the place it gives for itself. Its numbers go on after those of this one.
    pub(crate) fn join(&mut self, part: Self) {
        let first = self.controls.iter().map(|control| control.id + 1).max().unwrap_or(0).max(0);
        let renumber = |id: i32| if id < 0 { id } else { id + first };
        let way = [part.extent.left - self.extent.left, part.extent.top - self.extent.top];
        self.controls.extend(part.controls.into_iter().map(|control| Control {
            id: renumber(control.id),
            parent: renumber(control.parent),
            links: control.links.map(renumber),
            home: control.home.moved(way),
            window: Some(Extent { left: way[0], top: way[1], ..part.extent }),
            ..control
        }));
    }

    /// Stretches it to a display that it isn't made for.
    pub(crate) fn stretch(&mut self, stretch: &Stretch) {
        let mut homes: Vec<Extent> = self.controls.iter().map(|control| control.home).collect();
        stretch.place_all(&mut homes);
        for (control, home) in self.controls.iter_mut().zip(homes) {
            control.home = home;
            if let Some(list) = control.as_list_mut() {
                list.chain = Some(stretch.place(Extent::new(0, 0, CHAIN, 0)).width);
            }
        }
        self.extent = stretch.place(self.extent);
    }

    /// Puts it into the middle of a display of so many units, all of which it covers from then on.
    pub(crate) fn center(&mut self, [width, height]: [i32; 2]) {
        let way = [(width - self.extent.width) / 2, (height - self.extent.height) / 2];
        for control in &mut self.controls {
            control.home = control.home.moved(way);
        }
        self.picture = Some(Extent { left: way[0], top: way[1], ..self.extent });
        self.extent = Extent::new(0, 0, width, height);
    }

    /// Makes it as large as a display of so many units.
    pub(crate) fn spread(&mut self, [width, height]: [i32; 2]) {
        for control in &mut self.controls {
            let home = &mut control.home;
            (home.left, home.width) = spread(home.left, home.width, self.extent.width, width);
            (home.top, home.height) = spread(home.top, home.height, self.extent.height, height);
        }
        self.extent = Extent::new(0, 0, width, height);
    }
}

fn extent(structure: &Struct) -> Extent {
    let Some(extent) = structure.structure("EXTENT") else { return Extent::default() };
    let number = |label| extent.i32(label).unwrap_or(0);
    Extent::new(number("LEFT"), number("TOP"), number("WIDTH"), number("HEIGHT"))
}

/// The color behind a panel or a list. All parts at -1 mean none (K1 0x004592f0).
fn background(structure: &Struct, missing: Vec3) -> Option<Vec3> {
    Some(structure.vec3("COLOR").unwrap_or(missing)).filter(|color| *color != Vec3::splat(-1.0))
}

struct Loader<'a> {
    library: &'a mut Library,
}

impl Loader<'_> {
    fn image(&mut self, structure: &Struct, label: &str) -> Option<Image> {
        let name: ResRef = structure.resref(label)?;
        self.library.image(name.as_str())
    }

    fn border(&mut self, parent: &Struct, label: &str) -> Border {
        let Some(border) = parent.structure(label) else { return Border { color: color::WHITE, ..Border::default() } };
        let number = |label| border.i32(label).unwrap_or(0);
        let pulsing = border.u8("PULSING").unwrap_or(0);
        let (sideways, down) = (number("INNEROFFSET"), number("INNEROFFSETY"));
        Border {
            corner: self.image(border, "CORNER"),
            edge: self.image(border, "EDGE"),
            fill: self.image(border, "FILL"),
            fill_style: match number("FILLSTYLE") & 3 {
                0 => FillStyle::Tiled,
                1 => FillStyle::Centered,
                _ => FillStyle::Stretched,
            },
            dimension: number("DIMENSION"),
            // The second one is new in K2, whose layouts have 0 where both are the same (K2 0x00415080, 0x00414d80).
            inner_offset: [sideways, if down == 0 { sideways } else { down }],
            color: border.vec3("COLOR").unwrap_or(Vec3::ONE).into(),
            angle: 0.0,
            frame_pulses: pulsing & 1 != 0,
            fill_pulses: pulsing & 2 != 0,
        }
    }

    /// The look of the text of a control, and the text itself.
    fn text(&mut self, parent: &Struct) -> (Text, Arc<str>) {
        let Some(text) = parent.structure("TEXT") else { return (Text::default(), "".into()) };
        let font = text.resref("FONT").map_or("dialogfont16x16".into(), |font| font.as_str().to_owned());
        let look = Text::new(
            self.library.font(&font),
            text.vec3("COLOR").unwrap_or(Vec3::ONE).into(),
            Alignment::from_bits(text.i32("ALIGNMENT").unwrap_or(9)),
            text.u8("PULSING").unwrap_or(0) & 1 != 0,
        );
        let content = match text.u32("STRREF").filter(|strref| *strref != u32::MAX) {
            Some(strref) => self.library.text(strref),
            // Texts in the layouts themselves are English in every version of the games.
            None => CodePage::Western.decode(text.string("TEXT").unwrap_or_default()).into(),
        };
        (look, content)
    }

    fn face(&mut self, structure: &Struct, kind: FaceKind) -> (Face, Arc<str>) {
        let (text, content) = self.text(structure);
        let face = Face {
            kind,
            plain: self.border(structure, "BORDER"),
            lit: self.border(structure, "HILIGHT"),
            on: self.border(structure, "SELECTED"),
            lit_on: self.border(structure, "HILIGHTSELECTED"),
            glows: false,
            stays_bright: false,
            text,
            is_outlined: false,
        };
        (face, content)
    }

    fn control(&mut self, structure: &Struct) -> Control {
        let links = structure.structure("MOVETO");
        let link = |label| links.and_then(|links| links.i32(label)).unwrap_or(0);
        let number = |label| structure.i32(label).unwrap_or(0);
        let mut own_text = "".into();
        let mut is_on = false;
        let kind = match number("CONTROLTYPE") {
            8 => Kind::Slider(Box::new(Slider {
                plain: self.border(structure, "BORDER"),
                lit: self.border(structure, "HILIGHT"),
                thumb: structure.structure("THUMB").and_then(|thumb| self.image(thumb, "IMAGE")),
                max: number("MAXVALUE"),
                value: number("CURVALUE"),
                given: None,
            })),
            10 => Kind::Progress(Box::new(Progress {
                border: self.border(structure, "BORDER"),
                bar: self.border(structure, "PROGRESS"),
                max: number("MAXVALUE"),
                value: number("CURVALUE"),
                from_left: structure.u8("STARTFROMLEFT").unwrap_or(1) != 0,
            })),
            11 => Kind::List(Box::new(self.list(structure))),
            kind => {
                let (face, text) = self.face(structure, face_kind(kind));
                own_text = text;
                is_on = structure.u8("ISSELECTED").unwrap_or(0) & 1 != 0;
                Kind::Face(Box::new(face))
            }
        };
        let tag = CodePage::Western.decode(structure.string("TAG").unwrap_or_default());
        let home = extent(structure);
        Control {
            tag: tag.into(),
            id: structure.i32("ID").unwrap_or(-1),
            links: [link("UP"), link("DOWN"), link("LEFT"), link("RIGHT")],
            parent: structure.i32("Obj_ParentID").unwrap_or(-1),
            home,
            window: None,
            shape: [home.width, home.height],
            own_text,
            kind,
            own_on: is_on,
            is_fleeting: false,
            is_loose: false,
            press_sound: None,
            lit: false,
            wish: Wish { on: is_on, ..Wish::default() },
        }
    }

    fn list(&mut self, structure: &Struct) -> List {
        let border = self.border(structure, "BORDER");
        let bar = structure.structure("SCROLLBAR").map_or_else(ScrollBar::default, |bar| {
            let picture = |label| bar.structure(label);
            ScrollBar {
                extent: extent(bar),
                border: self.border(bar, "BORDER"),
                thumb: picture("THUMB").and_then(|thumb| self.image(thumb, "IMAGE")),
                arrow: picture("DIR").and_then(|arrow| self.image(arrow, "IMAGE")),
                only_arrows: bar.u8("DRAWMODE").unwrap_or(0) & 1 != 0,
                ..ScrollBar::default()
            }
        });
        let mut list = ListBox::new(border, background(structure, Vec3::ZERO), bar);
        list.bar_on_left = structure.u8("LEFTSCROLLBAR").unwrap_or(1) != 0;
        list.padding = structure.i32("PADDING").unwrap_or(0) & 0xFF;
        list.looping = structure.u8("LOOPING").unwrap_or(0) & 1 != 0;
        list.place(extent(structure));
        let row = structure.structure("PROTOITEM").cloned().unwrap_or_default();
        let (face, _) = self.face(&row, face_kind(row.i32("CONTROLTYPE").unwrap_or(0)));
        List {
            list,
            face,
            row_extent: extent(&row),
            content: Vec::new(),
            states: Vec::new(),
            column: 0,
            chain: None,
            measured: None,
        }
    }
}

/// What a layout calls a control of this type.
fn face_kind(number: i32) -> FaceKind {
    match number {
        5 => FaceKind::LabelHilight,
        6 => FaceKind::Button,
        7 => FaceKind::Toggle,
        _ => FaceKind::Label,
    }
}
