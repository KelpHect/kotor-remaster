//! The layouts of the interface (GUI): panels and the controls in them. Lengths are pixels of a screen of 640 by 480 or
//! 800 by 600, as the panel's own size says.
//!
//! K1 reads them from 0x00409dc0 and 0x0041b8e0 on, K2 from 0x0040e2c0 and 0x00418f20 on.

use ke_math::Vec3;

use crate::gff::Struct;
use crate::view::{field, field_or, inner, list, part, unless, view};
use crate::{CodePage, ResRef};

view! {
    /// A panel, which is itself a control.
    pub struct Gui {
        panel: Control = part(),
        /// The texture behind everything.
        background: ResRef = field("BACKGROUND"),
        /// How opaque the panel is.
        alpha: f32 = field_or("ALPHA", 1.0),
    }

    /// A control. Which of the fields it uses depends on its kind.
    pub struct Control {
        /// 2 a panel, 4 a label, 5 a label that lights up, 6 a button, 7 a check box, 8 a slider, 9 a scroll bar, 10 a progress
        /// bar, 11 a list.
        kind: i32 = field("CONTROLTYPE"),
        /// Its number, by which others name it.
        id: i32 = field_or("ID", -1),
        /// Its name, by which the program finds it.
        tag: String = field("TAG"),
        parent: Option<i32> = unless("Obj_ParentID", -1),
        extent: Extent = crate::view::inner_or_default("EXTENT"),
        color: Option<Vec3> = crate::view::optional("COLOR"),
        border: Option<Border> = inner("BORDER"),
        /// The border under the pointer, when it is selected, and when both.
        highlight: Option<Border> = inner("HILIGHT"),
        selected: Option<Border> = inner("SELECTED"),
        highlight_selected: Option<Border> = inner("HILIGHTSELECTED"),
        text: Option<Text> = inner("TEXT"),
        /// The controls that the arrow keys go to.
        moves: Option<Moves> = inner("MOVETO"),
        /// Lists, scroll bars, sliders and progress bars: the largest and the current value.
        max_value: i32 = field("MAXVALUE"),
        value: i32 = field("CURVALUE"),
        /// The filled part of a progress bar, and whether it grows from the left.
        progress: Option<Border> = inner("PROGRESS"),
        starts_from_left: bool = field_or("STARTFROMLEFT", true),
        /// A check box that is on.
        is_selected: bool = field("ISSELECTED"),
        /// The arrows and the handle of a scroll bar or slider, and how much of a list is visible.
        arrows: Option<Image> = inner("DIR"),
        thumb: Option<Image> = inner("THUMB"),
        visible_value: i32 = field("VISIBLEVALUE"),
        draw_mode: u8 = field("DRAWMODE"),
        /// A list: what a row looks like, its scroll bar and on which side that is, the space between rows, and whether the
        /// selection goes from the last row to the first.
        row: Option<Box<Control>> = boxed("PROTOITEM"),
        scroll_bar: Option<Box<Control>> = boxed("SCROLLBAR"),
        has_left_scroll_bar: bool = field_or("LEFTSCROLLBAR", true),
        padding: i32 = field("PADDING"),
        is_looping: bool = field("LOOPING"),
        /// The controls in it.
        controls: Vec<Control> = list("CONTROLS"),
    }

    /// The place of a control in its panel.
    pub struct Extent {
        left: i32 = field("LEFT"),
        top: i32 = field("TOP"),
        width: i32 = field("WIDTH"),
        height: i32 = field("HEIGHT"),
    }

    /// The frame of a control and what is in it.
    pub struct Border {
        /// The textures of its corners, its sides and its inside.
        corner: ResRef = field("CORNER"),
        edge: ResRef = field("EDGE"),
        fill: ResRef = field("FILL"),
        /// 0 not at all, 1 as often as it fits, 2 stretched, 3 as it is.
        fill_style: i32 = field("FILLSTYLE"),
        /// How thick it is.
        width: i32 = field("DIMENSION"),
        /// How far the inside reaches under the frame. K2 has another number for above and below.
        inner_offset: i32 = field("INNEROFFSET"),
        inner_offset_y: i32 = field("INNEROFFSETY"),
        color: Vec3 = field_or("COLOR", Vec3::ONE),
        /// It fades in and out.
        is_pulsing: bool = field("PULSING"),
    }

    /// The text of a control.
    pub struct Text {
        /// Its place in the table of all texts. `text` is shown when it has none.
        strref: Option<u32> = unless("STRREF", u32::MAX),
        text: String = field("TEXT"),
        font: ResRef = field("FONT"),
        /// Where it stands, as bits: 1 left, 2 in the middle, 4 right, 8 at the top, 16 in the middle, 32 at the bottom.
        alignment: i32 = field_or("ALIGNMENT", 9),
        color: Vec3 = field_or("COLOR", Vec3::ONE),
        /// It fades in and out.
        is_pulsing: bool = field("PULSING"),
    }

    /// A picture in a control.
    pub struct Image {
        image: ResRef = field("IMAGE"),
        draw_style: i32 = field("DRAWSTYLE"),
        flip_style: i32 = field("FLIPSTYLE"),
        /// As in [`Text::alignment`].
        alignment: i32 = field_or("ALIGNMENT", 18),
        /// Degrees.
        rotation: f32 = field("ROTATE"),
        /// K2.
        rotation_style: i32 = field("ROTATESTYLE"),
    }

    /// The controls that the arrow keys go to, by their numbers.
    pub struct Moves {
        left: i32 = field("LEFT"),
        right: i32 = field("RIGHT"),
        up: i32 = field("UP"),
        down: i32 = field("DOWN"),
    }
}

fn boxed(label: &str) -> impl Fn(&Struct, CodePage) -> Option<Box<Control>> {
    move |from, page| from.structure(label).map(|control| Box::new(Control::read(control, page)))
}
