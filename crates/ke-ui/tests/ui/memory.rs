//! Layouts, pictures and a font made in code.

use std::collections::HashMap;

use ke_formats::gff::{Struct, Value};
use ke_formats::{CodePage, Font as Metrics, Game, TwoDa};
use ke_frame::{Blend, DrawList, Filter, ImageId, InterfaceView, ProgramView};
use ke_math::{Vec2, Vec3};
use ke_ui::{Font, Image, Input, Interface, Output, Source, View};

/// A source that knows what a test puts into it, and a font whose letters are all 10 wide and 16 tall.
#[derive(Default)]
pub struct Memory {
    /// Whether these are the files of K2.
    pub is_k2: bool,
    pub layouts: HashMap<String, Struct>,
    pub images: HashMap<String, [u32; 2]>,
    pub texts: HashMap<u32, String>,
    /// The text of tables, from their columns on.
    pub tables: HashMap<&'static str, &'static str>,
    /// There are also small letters, which are half as wide and tall.
    pub has_small_letters: bool,
}

impl Memory {
    pub fn with_layout(name: &str, size: [i32; 2], controls: Vec<Struct>) -> Self {
        let mut this = Self::default();
        this.add_layout(name, size, controls);
        this
    }

    pub fn add_layout(&mut self, name: &str, size: [i32; 2], controls: Vec<Struct>) {
        let mut root = Struct::new(u32::MAX);
        root.set("EXTENT", extent([0, 0, size[0], size[1]]));
        root.set("CONTROLS", Value::List(controls));
        self.layouts.insert(name.into(), root);
    }
}

impl Memory {
    /// The number of a picture: 0 is that of the letters, and the others are in the order of their names.
    pub fn id(&self, name: &str) -> ImageId {
        ImageId(1 + self.images.keys().filter(|other| other.as_str() < name).count() as u32)
    }

    /// Moves a layout away from the corner of the page.
    pub fn place_layout(&mut self, name: &str, [left, top]: [i32; 2]) {
        let layout = self.layouts.get_mut(name).expect("a layout that was added");
        let place = layout.structure("EXTENT").expect("a place");
        let side = |label| place.i32(label).unwrap_or(0);
        let moved = extent([left, top, side("WIDTH"), side("HEIGHT")]);
        layout.set("EXTENT", moved);
    }
}

impl Source for Memory {
    fn game(&self) -> Game {
        if self.is_k2 { Game::K2 } else { Game::K1 }
    }

    fn layout(&mut self, name: &str) -> Option<Struct> {
        self.layouts.get(name).cloned()
    }

    fn image(&mut self, name: &str) -> Option<Image> {
        let size = *self.images.get(name)?;
        Some(Image { id: self.id(name), size, blend: Blend::Alpha, filter: Filter::Linear })
    }

    fn font(&mut self, name: &str) -> Option<Font> {
        let small = || {
            let metrics = metrics();
            Metrics { height: metrics.height / 2.0, texture_width: metrics.texture_width / 2.0, ..metrics }
        };
        match name {
            "font" => Some(Font::new(letters_image(), metrics(), CodePage::Western)),
            "fonta" if self.has_small_letters => Some(Font::new(letters_image(), small(), CodePage::Western)),
            _ => None,
        }
    }

    fn text(&mut self, strref: u32) -> String {
        self.texts.get(&strref).cloned().unwrap_or_default()
    }

    fn table(&mut self, name: &str) -> Option<TwoDa> {
        let text = self.tables.get(name)?;
        Some(TwoDa::read(format!("2DA V2.0\n\n{text}").as_bytes()).expect("a table written by the test"))
    }
}

/// One frame of an interface that has nothing to show but its layouts.
pub fn frame(interface: &mut Interface, inputs: &[Input], seconds: f32, size: [u32; 2]) -> (DrawList, Output) {
    interface.frame(View::new(&ProgramView::default(), &InterfaceView::default()), inputs, seconds, size)
}

fn letters_image() -> Image {
    Image { id: ImageId(0), size: [256, 256], blend: Blend::Alpha, filter: Filter::Linear }
}

/// Sixteen rows of sixteen letters.
pub fn metrics() -> Metrics {
    let cell = |code: usize| Vec2::new((code % 16) as f32 / 16.0, 1.0 - (code / 16) as f32 / 16.0);
    let size = Vec2::new(10.0 / 256.0, -16.0 / 256.0);
    Metrics {
        height: 0.16,
        texture_width: 2.56,
        upper_left: (0..256).map(cell).collect(),
        lower_right: (0..256).map(|code| cell(code) + size).collect(),
        ..Metrics::default()
    }
}

pub fn extent([left, top, width, height]: [i32; 4]) -> Value {
    let mut extent = Struct::new(0);
    for (label, value) in [("LEFT", left), ("TOP", top), ("WIDTH", width), ("HEIGHT", height)] {
        extent.set(label, Value::I32(value));
    }
    Value::Struct(extent)
}

/// A control of a type, with its number, its tag and its place.
pub fn control(kind: i32, id: i32, tag: &str, place: [i32; 4]) -> Struct {
    let mut control = Struct::new(0);
    control.set("CONTROLTYPE", Value::I32(kind));
    control.set("ID", Value::I32(id));
    control.set("TAG", Value::String(tag.into()));
    control.set("EXTENT", extent(place));
    let mut links = Struct::new(0);
    for label in ["UP", "DOWN", "LEFT", "RIGHT"] {
        links.set(label, Value::I32(-1));
    }
    control.set("MOVETO", Value::Struct(links));
    control
}

/// Sets a field of a struct inside a control, and makes the struct when it isn't there.
pub fn with(mut control: Struct, part: &str, label: &str, value: Value) -> Struct {
    if control.structure(part).is_none() {
        control.set(part, Value::Struct(Struct::new(0)));
    }
    if let Some(Value::Struct(inner)) = control.get_mut(part) {
        inner.set(label, value);
    }
    control
}

/// Gives a control a text in the font `font`, in the middle of it and white.
pub fn with_text(control: Struct, text: &str) -> Struct {
    let control = with(control, "TEXT", "TEXT", Value::String(text.into()));
    let control = with(control, "TEXT", "FONT", Value::ResRef(b"font".into()));
    let control = with(control, "TEXT", "ALIGNMENT", Value::I32(18));
    with(control, "TEXT", "COLOR", Value::Vec3(Vec3::ONE))
}

/// Links a control to its neighbours above, below, to the left and to the right.
pub fn linked(mut control: Struct, links: [i32; 4]) -> Struct {
    for (label, id) in ["UP", "DOWN", "LEFT", "RIGHT"].into_iter().zip(links) {
        control = with(control, "MOVETO", label, Value::I32(id));
    }
    control
}

/// A list of rows of a type that are 20 tall, with a bar 10 wide on the right side.
pub fn list(id: i32, tag: &str, place: [i32; 4], row_kind: i32) -> Struct {
    let mut list = control(11, id, tag, place);
    list.set("LEFTSCROLLBAR", Value::U8(0));
    list.set("COLOR", Value::Vec3(Vec3::splat(-1.0)));
    let row = with_text(control(row_kind, -1, "PROTOITEM", [place[0], place[1], place[2] - 10, 20]), "");
    list.set("PROTOITEM", Value::Struct(row));
    let bar = [place[0] + place[2] - 10, place[1], 10, place[3]];
    let bar = with(control(9, -1, "SCROLLBAR", bar), "DIR", "IMAGE", Value::ResRef(b"arrow".into()));
    list.set("SCROLLBAR", Value::Struct(bar));
    list
}
