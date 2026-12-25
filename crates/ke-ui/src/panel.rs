use std::collections::HashMap;

use ke_frame::DrawList;
use ke_math::{Vec2, Vec3};

use crate::canvas::Canvas;
use crate::control::{Control, Kind, SliderPart};
use crate::face::FaceKind;
use crate::layout::Layout;
use crate::scroll_bar::ScrollPart;
use crate::source::Library;
use crate::{Border, Extent, Pulse, Sound};

/// A layout on the display, with everything the player can do to its controls.
#[derive(Debug)]
pub(crate) struct Panel {
    extent: Extent,
    color: Option<Vec3>,
    alpha: f32,
    border: Border,
    pub controls: Vec<Control>,
    tags: HashMap<Box<str>, usize>,
    /// The control the keys act on.
    pub active: Option<usize>,
    /// The topmost control under the pointer.
    pub hovered: Option<usize>,
    /// The control that has the mouse while its button is down.
    held: Option<Held>,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    control: usize,
    part: HeldPart,
}

#[derive(Clone, Copy, Debug)]
enum HeldPart {
    /// Nothing more than the button.
    Button,
    SliderThumb,
    /// The thumb of a list's bar: where it was taken, and where the list stood.
    ListThumb {
        from: i32,
        first: i32,
    },
    /// Another part of a list's bar, and how long until it acts again.
    ListBar {
        part: ScrollPart,
        wait: f32,
    },
    Row(usize),
}

/// What the player did to a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// Pressed it with the mouse, or accepted it with a key.
    Pressed,
    /// Pressed or accepted a row of it.
    Row(usize),
    /// Moved it to another value.
    Moved(i32),
    /// Typed a letter into it.
    Typed(char),
    /// Took its last letter away.
    Erased,
}

/// What came of one input.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub events: Vec<(usize, Event)>,
    pub sounds: Vec<Sound>,
}

/// A step from one control to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Seconds until a held arrow of a scroll bar acts again, the first time and then (K1 0x0041c4a0, 0x0041a3e0).
const FIRST_WAIT: f32 = 0.5;
const NEXT_WAIT: f32 = 0.1;

impl Panel {
    pub(crate) fn load(library: &mut Library, name: &str) -> Option<Self> {
        let layout = Layout::load(library, name)?;
        let tags = layout.controls.iter().enumerate().map(|(index, control)| (control.tag.clone(), index)).collect();
        Some(Self {
            extent: layout.extent,
            color: layout.color,
            alpha: layout.alpha,
            border: layout.border,
            controls: layout.controls,
            tags,
            active: None,
            hovered: None,
            held: None,
        })
    }

    pub(crate) fn extent(&self) -> Extent {
        self.extent
    }

    pub(crate) fn find(&self, tag: &str) -> Option<usize> {
        self.tags.get(tag).copied()
    }

    fn by_id(&self, id: i32) -> Option<usize> {
        self.controls.iter().position(|control| control.id == id && id >= 0)
    }

    /// The topmost control at a point (K1 0x0040b690).
    fn control_at(&self, point: [i32; 2]) -> Option<usize> {
        self.controls.iter().rposition(|control| !control.wish.hidden && control.extent().contains(point))
    }

    /// Whether the pointer lights this control. A list is lit only through a row that can be pressed (K1 0x004189d0,
    /// 0x0041a6c0).
    fn takes_pointer(&self, index: usize, point: [i32; 2]) -> bool {
        let control = &self.controls[index];
        control.is_enabled()
            && match &control.kind {
                Kind::List(list) => {
                    matches!(list.face.kind, FaceKind::Button | FaceKind::Toggle) && list.list.row_at(point).is_some()
                }
                _ => control.is_navigable(),
            }
    }

    /// The control that answers when the pointer is over this one: itself, or the one it lies on.
    fn answering(&self, index: usize, point: [i32; 2]) -> Option<usize> {
        let mut index = index;
        // No layout has controls that lie on each other in a circle, but a broken one could.
        for _ in 0..self.controls.len() {
            if self.takes_pointer(index, point) {
                return Some(index);
            }
            index = self.by_id(self.controls[index].parent)?;
        }
        None
    }

    /// Makes a control the one that the keys act on, and lights it (K1 0x0040a630).
    pub(crate) fn activate(&mut self, index: Option<usize>) {
        if self.active == index {
            return;
        }
        if let Some(old) = self.active {
            self.controls[old].lit = false;
        }
        self.active = index;
        if let Some(new) = index {
            let control = &mut self.controls[new];
            control.lit = true;
            if let Some(list) = control.as_list_mut() {
                // A list that gets the keys without a chosen row chooses the first one (K1 0x0041c3b0).
                if list.list.selected.is_none() {
                    list.list.select(Some(0));
                }
            }
        }
    }

    /// The pointer is at `point` now (K1 0x0040c1e0).
    ///
    /// A control stays lit when the pointer leaves it for a place where nothing can be pressed.
    pub(crate) fn pointer_moved(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        let Some(point) = point else {
            self.hovered = None;
            return;
        };
        if let Some(Held { control, part }) = self.held {
            let track = self.controls[control].extent();
            match (part, &mut self.controls[control].kind) {
                (HeldPart::SliderThumb, Kind::Slider(slider)) => {
                    let value = slider.value_at(track, point);
                    if value != slider.value {
                        slider.value = value;
                        outcome.events.push((control, Event::Moved(value)));
                    }
                    return;
                }
                (HeldPart::ListThumb { from, first }, Kind::List(list)) => {
                    list.list.drag(first, point[1] - from);
                    return;
                }
                (_, Kind::Slider(_) | Kind::List(_)) => return,
                _ => {}
            }
        }
        self.hovered = self.control_at(point);
        let Some(hovered) = self.hovered else { return };
        if let Some(target) = self.answering(hovered, point)
            && !matches!(self.controls[target].kind, Kind::Edit(_))
        {
            if !self.controls[target].lit {
                outcome.sounds.push(Sound::ENTER);
            }
            self.activate(Some(target));
            self.controls[target].lit = true;
        }
        let control = &mut self.controls[hovered];
        if let (true, Some(list)) = (control.is_enabled(), control.as_list_mut()) {
            // The row under the pointer is chosen without a click (K1 0x0041c400).
            let row = list.list.row_at(point);
            if row.is_some() && row != list.list.selected {
                list.list.select(row);
                outcome.sounds.push(Sound::ENTER);
            }
        }
    }

    /// The panel came up or changed under a pointer that didn't move (K1 0x0040b870, 0x0040b300).
    pub(crate) fn settle_pointer(&mut self, point: Option<[i32; 2]>) {
        let hovered = point.and_then(|point| self.control_at(point));
        if hovered == self.hovered {
            return;
        }
        if let Some(left) = self.hovered {
            self.controls[left].lit = false;
        }
        self.hovered = hovered;
        let (Some(point), Some(hovered)) = (point, hovered) else { return };
        if self.takes_pointer(hovered, point) {
            if let (Kind::Face(_), Some(active)) = (&self.controls[hovered].kind, self.active) {
                self.controls[active].lit = false;
            }
            self.controls[hovered].lit = true;
        }
    }

    /// The left mouse button went down (K1 0x0040c570 and the controls' own handlers).
    pub(crate) fn button_down(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        self.settle_pointer(point);
        let (Some(point), Some(hovered)) = (point, self.hovered) else { return };
        let control = self.answering(hovered, point).unwrap_or(hovered);
        let track = self.controls[control].extent();
        let mut part = HeldPart::Button;
        match &mut self.controls[control].kind {
            Kind::Slider(slider) => {
                let step = match slider.part_at(track, point) {
                    Some(SliderPart::Thumb) => {
                        part = HeldPart::SliderThumb;
                        0
                    }
                    Some(SliderPart::Before) => -1,
                    Some(SliderPart::After) => 1,
                    None => 0,
                };
                self.step_slider(control, step, outcome);
            }
            Kind::List(list) => {
                if let Some(pressed) = list.list.bar.part_at(point) {
                    list.list.click_bar(pressed);
                    part = match pressed {
                        ScrollPart::Thumb => HeldPart::ListThumb { from: point[1], first: list.list.first() },
                        part => HeldPart::ListBar { part, wait: FIRST_WAIT },
                    };
                } else if let Some(row) = list.list.row_at(point) {
                    part = HeldPart::Row(row);
                }
            }
            Kind::Edit(_) => self.activate(Some(control)),
            _ => {}
        }
        self.held = Some(Held { control, part });
    }

    /// The left mouse button came up (K1 0x0040a170, 0x0041abd0, 0x0041a700).
    pub(crate) fn button_up(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        let Some(Held { control, part }) = self.held.take() else { return };
        let Some(point) = point else { return };
        let over = self.control_at(point).map(|hovered| self.answering(hovered, point).unwrap_or(hovered));
        if over != Some(control) || !self.controls[control].is_enabled() {
            return;
        }
        match (part, &self.controls[control].kind) {
            (HeldPart::Row(row), Kind::List(list)) if list.list.row_at(point) == Some(row) => {
                self.press(control, outcome);
            }
            (HeldPart::Button, Kind::Face(_)) => self.press(control, outcome),
            _ => {}
        }
    }

    /// The wheel turned by so many notches; away from the player is positive (K1 0x0040c650).
    pub(crate) fn wheel(&mut self, notches: i32, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        let Some(hovered) = point.and_then(|point| self.control_at(point)) else { return };
        if let Some(list) = self.controls[hovered].as_list_mut() {
            list.list.scroll(-notches);
            self.pointer_moved(point, outcome);
        }
    }

    /// Time passes: a held arrow of a scroll bar acts again and again.
    pub(crate) fn tick(&mut self, seconds: f32, point: Option<[i32; 2]>) {
        let Some(Held { control, part: HeldPart::ListBar { part, wait } }) = &mut self.held else { return };
        let Some(list) = self.controls[*control].as_list_mut() else { return };
        if point.and_then(|point| list.list.bar.part_at(point)) != Some(*part) {
            return;
        }
        *wait -= seconds;
        while *wait < 0.0 {
            *wait += NEXT_WAIT;
            list.list.click_bar(*part);
        }
    }

    /// An arrow key (K1 0x0041a9d0, 0x0041adf0, 0x0041ce20).
    pub(crate) fn go(&mut self, direction: Direction, outcome: &mut Outcome) {
        let Some(active) = self.active.or_else(|| self.next_navigable(None, 1)) else { return };
        if self.active.is_none() {
            self.activate(Some(active));
            outcome.sounds.push(Sound::ENTER);
            return;
        }
        let is_upright = self.controls[active].extent().is_upright();
        match (&mut self.controls[active].kind, direction) {
            (Kind::List(list), Direction::Up | Direction::Down) => {
                if list.list.go(if direction == Direction::Up { -1 } else { 1 }) {
                    outcome.sounds.push(Sound::ENTER);
                }
                return;
            }
            (Kind::Slider(_), Direction::Left) if !is_upright => return self.step_slider(active, -1, outcome),
            (Kind::Slider(_), Direction::Right) if !is_upright => return self.step_slider(active, 1, outcome),
            (Kind::Slider(_), Direction::Up) if is_upright => return self.step_slider(active, -1, outcome),
            (Kind::Slider(_), Direction::Down) if is_upright => return self.step_slider(active, 1, outcome),
            _ => {}
        }
        // Controls that can't be used are passed over in the same direction.
        let mut next = active;
        for _ in 0..self.controls.len() {
            let Some(neighbour) = self.by_id(self.controls[next].links[direction as usize]) else { return };
            next = neighbour;
            if self.can_be_active(next) {
                if next != active {
                    self.activate(Some(next));
                    outcome.sounds.push(Sound::ENTER);
                }
                return;
            }
        }
    }

    fn can_be_active(&self, index: usize) -> bool {
        let control = &self.controls[index];
        control.is_navigable() && control.is_enabled() && !control.wish.hidden
    }

    /// The control after (1) or before (-1) another in the order of reading, from the last on to the first.
    fn next_navigable(&self, from: Option<usize>, step: isize) -> Option<usize> {
        let mut order: Vec<usize> = (0..self.controls.len()).filter(|index| self.can_be_active(*index)).collect();
        order.sort_by_key(|index| {
            let extent = self.controls[*index].extent();
            (extent.top, extent.left)
        });
        let place = from.and_then(|from| order.iter().position(|index| *index == from));
        let next = match place {
            Some(place) => (place as isize + step).rem_euclid(order.len() as isize) as usize,
            None => 0,
        };
        order.get(next).copied()
    }

    /// The Tab key: the original doesn't have it, and not every control of its layouts can be reached with the arrows.
    pub(crate) fn cycle(&mut self, step: isize, outcome: &mut Outcome) {
        if let Some(next) = self.next_navigable(self.active, step) {
            self.activate(Some(next));
            outcome.sounds.push(Sound::ENTER);
        }
    }

    /// Hands a letter to the control that takes them.
    pub(crate) fn type_letter(&self, event: Event, outcome: &mut Outcome) {
        if let Some(active) = self.active.filter(|active| matches!(self.controls[*active].kind, Kind::Edit(_))) {
            outcome.events.push((active, event));
        }
    }

    /// Presses the control that the keys act on.
    pub(crate) fn accept(&mut self, outcome: &mut Outcome) {
        if let Some(active) = self.active.filter(|active| self.can_be_active(*active)) {
            self.press(active, outcome);
        }
    }

    fn press(&mut self, control: usize, outcome: &mut Outcome) {
        match &self.controls[control].kind {
            Kind::List(list) => {
                if let Some(row) = list.list.selected {
                    let sound = if list.face.kind == FaceKind::Toggle { Sound::CHECK } else { Sound::CLICK };
                    if matches!(list.face.kind, FaceKind::Button | FaceKind::Toggle) {
                        outcome.sounds.push(sound);
                    }
                    outcome.events.push((control, Event::Row(row)));
                }
            }
            Kind::Face(face) if self.controls[control].is_navigable() => {
                outcome.sounds.push(if face.kind == FaceKind::Toggle { Sound::CHECK } else { Sound::CLICK });
                outcome.events.push((control, Event::Pressed));
            }
            _ => outcome.events.push((control, Event::Pressed)),
        }
    }

    fn step_slider(&mut self, control: usize, step: i32, outcome: &mut Outcome) {
        let Kind::Slider(slider) = &mut self.controls[control].kind else { return };
        let value = (slider.value + step).clamp(0, slider.max.max(0));
        if value != slider.value {
            slider.value = value;
            outcome.sounds.push(Sound::ENTER);
            outcome.events.push((control, Event::Moved(value)));
        }
    }

    /// Draws everything with its upper left corner at `origin` on the display (K1 0x0040b760).
    pub(crate) fn draw(&mut self, list: &mut DrawList, origin: Vec2, scale: f32, pulse: &Pulse) {
        let size = [self.extent.width, self.extent.height];
        let mut display = Canvas::new(list, size, origin, scale);
        let whole = Extent::new(0, 0, size[0], size[1]);
        let mut canvas = display.within(whole, self.alpha);
        if let Some(color) = self.color {
            canvas.fill(color, 1.0);
        }
        self.border.draw(&mut canvas, whole, 1.0, pulse);
        for control in self.controls.iter_mut().filter(|control| !control.wish.hidden) {
            control.settle();
            control.draw(&mut canvas, pulse);
        }
    }
}
