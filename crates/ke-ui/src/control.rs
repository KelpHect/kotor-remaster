use std::sync::Arc;

use ke_frame::Stage;
use ke_math::Vec2;

use crate::canvas::{Canvas, Turn};
use crate::color::{self, Color};
use crate::face::{Face, FaceKind, FaceState, Frame};
use crate::list::ListBox;
use crate::row::{Row, RowLight, RowLook, RowState};
use crate::source::Library;
use crate::{Border, Extent, Image, Pulse, Sound};

/// A control of a layout: what the file says about it, what the player did to it, and what its screen wants of it.
#[derive(Clone, Debug)]
pub(crate) struct Control {
    pub tag: Box<str>,
    /// Its number in the layout: controls are drawn in this order and name their neighbours by it.
    pub id: i32,
    /// The neighbours above, below, to the left and to the right, by number.
    pub links: [i32; 4],
    /// The control it lies on, by number. A label passes the pointer on to the button it decorates.
    pub parent: i32,
    /// Where the layout puts it.
    pub home: Extent,
    /// The part of the panel in which it is seen, when it comes from a layout that lies over another one.
    pub window: Option<Extent>,
    /// How large it is in the file, before the layout was stretched to the display.
    pub shape: [i32; 2],
    /// Its text in the layout.
    pub own_text: Arc<str>,
    pub kind: Kind,
    /// Whether the layout has it on.
    pub own_on: bool,
    /// Lit only while the pointer is over it.
    pub is_fleeting: bool,
    /// Follows the pointer when the player takes it.
    pub is_loose: bool,
    /// What is heard when it is pressed, if not what is heard for all others.
    pub press_sound: Option<Sound>,
    /// Under the pointer, or chosen with the keys.
    pub lit: bool,
    pub wish: Wish,
}

/// What a control is.
#[derive(Clone, Debug)]
pub(crate) enum Kind {
    /// A label, a button or a toggle.
    Face(Box<Face>),
    Slider(Box<Slider>),
    Progress(Box<Progress>),
    List(Box<List>),
    /// A text the player types, in the place of a label.
    Edit(Box<Face>),
    /// A 3D picture in the place of a label.
    Stage(Box<Face>, Box<Stage>),
}

/// How a screen wants a control in the current frame. Before every frame it is as in the layout again, so nothing a screen
/// has set once can be forgotten.
#[derive(Clone, Debug, Default)]
pub(crate) struct Wish {
    pub hidden: bool,
    pub disabled: bool,
    /// Whether the player can't take it with the mouse, though it is loose.
    pub is_fast: bool,
    /// For toggles.
    pub on: bool,
    pub place: Option<Extent>,
    /// How much further it is drawn than its place, for what follows something in the world.
    pub shift: Vec2,
    /// A higher one lies on top of all lower ones.
    pub level: i32,
    pub text: Option<Arc<str>>,
    pub color: Option<Color>,
    /// Whether its text looks as if it were a button that is lit.
    pub is_marked: bool,
    pub fill: Option<Option<Image>>,
    pub frame: Option<Frame>,
    /// Instead of the color of the frame while it isn't lit.
    pub tint: Option<Color>,
    pub alpha: Option<f32>,
    /// Shown as lit, whatever the player does.
    pub lit: bool,
    /// Whether what it is filled with brightens and dims.
    pub pulses: bool,
    /// The same for its frame.
    pub frame_pulses: bool,
    /// What it is called when it has no text of its own.
    pub name: Option<Arc<str>>,
    /// What is said about it when the pointer rests on it.
    pub tooltip: Option<Arc<str>>,
}

/// A thumb the player moves along a track.
#[derive(Clone, Debug)]
pub(crate) struct Slider {
    pub plain: Border,
    pub lit: Border,
    pub thumb: Option<Image>,
    pub max: i32,
    pub value: i32,
    /// The value its screen gave it last. What the player does stays until the screen has another one.
    pub given: Option<i32>,
}

/// A bar that shows how full something is.
#[derive(Clone, Debug)]
pub(crate) struct Progress {
    pub border: Border,
    pub bar: Border,
    pub max: i32,
    pub value: i32,
    pub from_left: bool,
}

/// A box of rows.
#[derive(Clone, Debug)]
pub(crate) struct List {
    pub list: ListBox,
    /// What every row looks like, and how large it is.
    pub face: Face,
    pub row_extent: Extent,
    pub content: Vec<Row>,
    pub states: Vec<RowState>,
    /// Which ability is chosen, in a list of chains.
    pub column: usize,
    /// How wide a chain is, when it isn't as wide as the list.
    pub chain: Option<i32>,
    /// How wide the rows were when they were measured.
    pub measured: Option<i32>,
}

/// A part of a slider under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SliderPart {
    Thumb,
    Before,
    After,
}

impl Slider {
    /// Where the thumb is (K1 0x00418f20). It is as thick as the track.
    fn thumb(&self, track: Extent) -> Extent {
        let Some(image) = &self.thumb else { return track };
        let way = |room: i32| if self.max > 0 { self.value * room / self.max } else { 0 };
        if track.is_upright() {
            let height = image.height().min(track.height);
            Extent { top: track.top + way(track.height - height), height, ..track }
        } else {
            let width = image.width().min(track.width);
            Extent { left: track.left + way(track.width - width), width, ..track }
        }
    }

    /// K1 0x00419060.
    pub(crate) fn part_at(&self, track: Extent, point: [i32; 2]) -> Option<SliderPart> {
        let (thumb, inside) = (self.thumb(track), self.plain.inner(track));
        let is_before = if track.is_upright() { point[1] < thumb.top } else { point[0] < thumb.left };
        if thumb.contains(point) {
            Some(SliderPart::Thumb)
        } else if inside.contains(point) {
            Some(if is_before { SliderPart::Before } else { SliderPart::After })
        } else {
            None
        }
    }

    /// The value for a thumb that is dragged to a point (K1 0x00419250).
    pub(crate) fn value_at(&self, track: Extent, [x, y]: [i32; 2]) -> i32 {
        let (along, length) =
            if track.is_upright() { (y - track.top, track.height) } else { (x - track.left, track.width) };
        if length > 0 { (along.clamp(0, length) * self.max) / length } else { 0 }
    }
}

impl List {
    /// Shows other rows. The place the list is scrolled to stays only while the rows are the same.
    pub(crate) fn show(&mut self, rows: &[Row], library: &mut Library) {
        // The rows are measured as wide as the layout makes them, not as wide as the box will (K1 0x006ddc80), but for those
        // of different heights (0x00626b10).
        let mut place = self.row_extent;
        if self.list.is_uneven {
            place.width = self.list.inside().width - 2 * self.list.padding;
        }
        if self.content == rows && self.measured == Some(place.width) {
            return;
        }
        self.measured = Some(place.width);
        rows.clone_into(&mut self.content);
        self.states = self.content.iter().map(|row| row.state(&self.face, library)).collect();
        let heights =
            self.content.iter().zip(&mut self.states).map(|(row, state)| row.height(state, &self.face, place));
        let line_height = self.face.text.font.as_ref().map_or(0, |font| font.line_height());
        self.list.set_rows(heights, line_height);
    }
}

impl List {
    /// Whether its rows can be pressed. The layout calls the replies of a conversation labels, but they are buttons.
    pub(crate) fn is_pressable(&self) -> bool {
        let is_button = matches!(self.face.kind, FaceKind::Button | FaceKind::Toggle | FaceKind::Check);
        is_button || self.content.first().is_some_and(|row| row.look == RowLook::Reply)
    }

    /// How many abilities the chosen row has.
    fn columns(&self) -> usize {
        let row = self.list.selected.and_then(|row| self.content.get(row));
        row.map_or(0, |row| row.abilities(Extent::default()).count())
    }

    /// Where a row is, seen from the inside of the box.
    fn row_place(&self, row: usize) -> Extent {
        let place = self.list.rows()[row];
        match (self.chain, &self.content[row].look) {
            (Some(width), RowLook::Chain(_)) => Extent { width, ..place },
            _ => place,
        }
    }

    /// Goes to the ability before (-1) or after (1) in the same row. Says whether there is one (K1 0x006cdd80).
    pub(crate) fn go_aside(&mut self, step: isize) -> bool {
        let column = self.column.checked_add_signed(step).filter(|column| *column < self.columns());
        self.column = column.unwrap_or(self.column);
        column.is_some()
    }

    /// Chooses the ability at a point of the panel, or the first one of the row when the point lies beside them (K1
    /// 0x006cd1c0).
    pub(crate) fn choose_column(&mut self, [x, y]: [i32; 2]) {
        let inside = self.list.inside();
        let point = [x - inside.left, y - inside.top];
        let row = self.list.row_at([x, y]).map(|row| (&self.content[row], self.row_place(row)));
        self.column =
            row.and_then(|(row, place)| row.abilities(place).position(|(_, place)| place.contains(point))).unwrap_or(0);
    }

    /// Stays in a row that has fewer abilities than the one before.
    pub(crate) fn keep_column(&mut self) {
        self.column = self.column.min(self.columns().saturating_sub(1));
    }
}

impl Control {
    /// Where it is now.
    pub(crate) fn extent(&self) -> Extent {
        self.wish.place.unwrap_or(self.home)
    }

    /// Whether the keys can reach it (the original's navigable controls).
    pub(crate) fn is_navigable(&self) -> bool {
        match &self.kind {
            Kind::Face(face) => matches!(face.kind, FaceKind::Button | FaceKind::Toggle | FaceKind::Check),
            Kind::Slider(_) | Kind::List(_) | Kind::Edit(_) => true,
            Kind::Progress(_) | Kind::Stage(..) => false,
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !self.wish.disabled
    }

    pub(crate) fn as_list(&self) -> Option<&List> {
        if let Kind::List(list) = &self.kind { Some(list) } else { None }
    }

    pub(crate) fn as_list_mut(&mut self) -> Option<&mut List> {
        if let Kind::List(list) = &mut self.kind { Some(list) } else { None }
    }

    /// Forgets what the screen wanted in the frame before.
    pub(crate) fn reset(&mut self) {
        self.wish = Wish { on: self.own_on, ..Wish::default() };
    }

    /// Puts a list's parts into place, and the text into its control.
    pub(crate) fn settle(&mut self) {
        let place = self.extent();
        match &mut self.kind {
            Kind::Face(face) | Kind::Edit(face) => {
                face.text.set(self.wish.text.as_ref().unwrap_or(&self.own_text));
            }
            Kind::List(list) => list.list.place(place),
            _ => {}
        }
    }

    /// Draws a second one, so far from it and not lit.
    pub(crate) fn draw_copy(&mut self, way: [i32; 2], canvas: &mut Canvas, pulse: &Pulse) {
        let (place, lit) = (self.wish.place, std::mem::take(&mut self.lit));
        self.wish.place = Some(self.extent().moved(way));
        self.draw(canvas, pulse);
        (self.wish.place, self.lit) = (place, lit);
    }

    pub(crate) fn draw(&mut self, canvas: &mut Canvas, pulse: &Pulse) {
        let place = self.extent();
        let alpha = self.wish.alpha.unwrap_or(1.0);
        let state = FaceState {
            lit: self.lit || self.wish.lit,
            on: self.wish.on,
            disabled: self.wish.disabled,
            pulses: self.wish.pulses,
            frame_pulses: self.wish.frame_pulses,
            color: self.wish.color,
            is_marked: self.wish.is_marked,
            fill: self.wish.fill,
            frame: self.wish.frame,
            tint: self.wish.tint,
            alpha,
        };
        match &mut self.kind {
            Kind::Face(face) | Kind::Edit(face) => {
                let mut text = std::mem::take(&mut face.text);
                face.draw(&mut text, &state, canvas, place, pulse);
                face.text = text;
            }
            // K1 0x00417e60.
            Kind::Slider(slider) => {
                let border = if self.lit { &slider.lit } else { &slider.plain };
                border.draw(canvas, place, alpha, pulse);
                if let Some(thumb) = &slider.thumb {
                    // K1 0x006dfaa0.
                    let alpha = if self.lit { pulse.lit } else { alpha };
                    canvas.image(thumb, slider.thumb(place), Turn::default(), color::WHITE, alpha);
                }
            }
            // K1 0x00417f60, 0x00419300.
            Kind::Progress(progress) => {
                progress.border.draw(canvas, place, alpha, pulse);
                let inside = progress.border.inner(place);
                // A bar without a scale is full.
                let part = |length: i32| {
                    if progress.max <= 0 {
                        return length;
                    }
                    let part = f64::from(progress.value.clamp(0, progress.max)) / f64::from(progress.max);
                    (part * f64::from(length)) as i32
                };
                let mut bar = inside;
                if place.is_upright() {
                    bar.height = part(inside.height);
                    bar.top += if progress.from_left { 0 } else { inside.height - bar.height };
                } else {
                    bar.width = part(inside.width);
                    bar.left += if progress.from_left { 0 } else { inside.width - bar.width };
                }
                let look = &progress.bar;
                let fill = self.wish.fill.unwrap_or(look.fill);
                let color = self.wish.color.unwrap_or(look.color);
                Border { fill, color, ..look.clone() }.draw(canvas, bar, alpha, pulse);
            }
            Kind::List(list) => {
                list.list.draw(canvas, pulse);
                let mut inside = canvas.within(list.list.inside(), alpha);
                for row in list.list.seen() {
                    let chosen = (list.list.selected == Some(row)).then_some(list.column);
                    let light = RowLight { chosen, is_usable: !self.wish.disabled };
                    let place = list.row_place(row);
                    list.content[row].draw(&mut list.states[row], &list.face, light, &mut inside, place, pulse);
                }
            }
            Kind::Stage(face, stage) => {
                face.plain.draw(canvas, place, alpha, pulse);
                canvas.stage(stage, place);
            }
        }
    }
}
