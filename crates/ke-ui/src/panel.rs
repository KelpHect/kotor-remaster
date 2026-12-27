use std::collections::{BTreeSet, HashMap};
use std::mem;
use std::sync::Arc;

use ke_formats::Game;
use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::control::{Control, Kind, SliderPart};
use crate::fit::{Fit, made_for};
use crate::layout::Layout;
use crate::mark::Mark;
use crate::scroll_bar::ScrollPart;
use crate::source::Library;
use crate::{Border, Extent, Look, PadButton, Placement, Pulse, Sound};

/// A layout on the display, with everything the player can do to its controls.
#[derive(Debug)]
pub(crate) struct Panel {
    /// Where the layout has it.
    home: Extent,
    /// Where it lies now.
    extent: Extent,
    color: Option<Vec3>,
    alpha: f32,
    pub border: Border,
    /// Where the picture behind everything lies, when it doesn't cover the whole panel.
    picture: Option<Extent>,
    pub controls: Vec<Control>,
    /// What its screen draws besides them.
    pub marks: Vec<Mark>,
    tags: HashMap<Box<str>, usize>,
    /// The controls for which the screen says what an arrow key does that leads to no neighbour.
    pub with_own_ways: Vec<usize>,
    /// The control the keys act on.
    pub active: Option<usize>,
    /// The topmost control under the pointer.
    pub hovered: Option<usize>,
    /// Where the pointer was seen last.
    point: [i32; 2],
    /// The control that was lit last, until the screens have seen it.
    pub entered: Option<usize>,
    /// The control that the pointer has to be put on.
    pub pointer_target: Option<usize>,
    /// Where its screen wants it on the display in units, if not where it lies by itself.
    pub corner: Option<[i32; 2]>,
    /// The control that has the mouse while its button is down.
    held: Option<Held>,
    /// The control on which the right button went down, while it is down.
    right_held: Option<usize>,
    /// The button went down beside all controls.
    is_missed: bool,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    control: usize,
    part: HeldPart,
    /// Where the pointer was when the button went down.
    from: [i32; 2],
}

#[derive(Clone, Copy, Debug)]
enum HeldPart {
    /// Nothing more than the button.
    Button,
    /// The control itself, which follows the pointer and is at this point now.
    Loose([i32; 2]),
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
    /// Pressed it with the mouse for the second time in a double click.
    PressedTwice,
    /// Pressed it with the right mouse button.
    RightPressed,
    /// Took it with the mouse and let it go over another control, or over itself.
    Dropped(usize),
    /// Moved it to another value.
    Moved(i32),
    /// Pressed an arrow key in whose direction it has no neighbour that can be used.
    Beyond(Direction),
    /// Typed a letter into it.
    Typed(char),
    /// Took its last letter away.
    Erased,
    /// Turned the wheel over it by so many notches, where that doesn't scroll anything.
    Turned(i32),
}

/// What came of one input.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub events: Vec<(usize, Event)>,
    pub sounds: Vec<Sound>,
    /// The player wants to go back.
    pub goes_back: bool,
    /// The player agrees, or wants to go on.
    pub accepts: bool,
    /// The key that went down.
    pub key: Option<u8>,
    /// The key that went down, or that repeats because it is held.
    pub held_key: Option<u8>,
    /// The button of a controller that went down and has no meaning of its own.
    pub pad: Option<PadButton>,
    /// The player clicked beside all controls.
    pub is_missed: bool,
    /// The key or button is held and comes again.
    pub is_repeat: bool,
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

/// How far the pointer has to go before it takes a control along (K1 0x0067d060).
const LOOSE_WAY: i32 = 12;

impl Panel {
    /// Loads the layouts that a screen consists of.
    pub(crate) fn load(library: &mut Library, look: &Look, fit: &Fit) -> Option<Self> {
        let (display, stretch) = (fit.units(), fit.stretch(look.placement));
        let mut load = |name: &str| {
            let layout = if look.placement == Placement::Spread && name == look.layout {
                made_for(fit.game, display).find_map(|size| Layout::load(library, &format!("{name}{size}")))
            } else {
                Layout::load(library, name)
            };
            if layout.is_none() {
                ke_log::error!("the interface has no layout {name}");
            }
            let mut layout = layout?;
            if let Some(stretch) = &stretch {
                layout.stretch(stretch);
            }
            Some(layout)
        };
        let mut layout = load(look.layout)?;
        if look.placement == Placement::Spread && stretch.is_none() {
            layout.spread(display);
        }
        if look.placement == Placement::Picture && fit.game == Game::K2 && stretch.is_none() {
            layout.center(display);
        }
        let named = |(index, control): (usize, &Control)| (control.tag.clone(), index);
        let mut tags: HashMap<_, _> = layout.controls.iter().enumerate().map(named).collect();
        for part in look.parts {
            let first = layout.controls.len();
            layout.join(load(part)?);
            for (index, control) in layout.controls.iter().enumerate().skip(first) {
                tags.entry(control.tag.clone()).or_insert(index);
                tags.insert(format!("{part}/{}", control.tag).into(), index);
            }
        }
        Some(Self {
            home: layout.extent,
            extent: layout.extent,
            color: layout.color,
            alpha: layout.alpha,
            border: layout.border,
            picture: layout.picture,
            controls: layout.controls,
            marks: Vec::new(),
            tags,
            with_own_ways: Vec::new(),
            active: None,
            hovered: None,
            point: [0, 0],
            entered: None,
            pointer_target: None,
            corner: None,
            held: None,
            right_held: None,
            is_missed: false,
        })
    }

    /// Lays everything where another panel with the same controls has it, and leaves the rest as it is. Says whether they are
    /// the same.
    pub(crate) fn move_to(&mut self, other: &Self) -> bool {
        let is_same =
            self.controls.iter().map(|control| &control.tag).eq(other.controls.iter().map(|control| &control.tag));
        if is_same {
            (self.home, self.extent, self.picture) = (other.home, other.extent, other.picture);
            for (control, other) in self.controls.iter_mut().zip(&other.controls) {
                (control.home, control.window) = (other.home, other.window);
                match (&mut control.kind, &other.kind) {
                    (Kind::Face(face), Kind::Face(other) | Kind::Edit(other) | Kind::Stage(other, _))
                    | (Kind::Edit(face) | Kind::Stage(face, _), Kind::Face(other)) => {
                        face.text.use_font_of(&other.text);
                    }
                    (Kind::List(list), Kind::List(other)) => {
                        list.chain = other.chain;
                        if list.face.text.use_font_of(&other.face.text) {
                            list.measured = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        is_same
    }

    pub(crate) fn extent(&self) -> Extent {
        self.extent
    }

    /// Where the layout has it.
    pub(crate) fn home(&self) -> Extent {
        self.home
    }

    /// Forgets what the screen wanted in the frame before.
    pub(crate) fn reset(&mut self) {
        (self.extent, self.corner) = (self.home, None);
        self.marks.clear();
        self.controls.iter_mut().for_each(Control::reset);
    }

    /// Makes the panel larger or smaller.
    pub(crate) fn resize(&mut self, width: i32, height: i32) {
        (self.extent.width, self.extent.height) = (width, height);
    }

    /// Lights a control. The one that was lit before goes dark, unless this one is fleeting.
    ///
    /// The original can leave two lit when the pointer already lies on a control while a panel opens (K1 0x0040b870).
    fn light(&mut self, index: usize) {
        if self.controls[index].lit {
            return;
        }
        if !self.controls[index].is_fleeting {
            for control in self.controls.iter_mut().filter(|control| !control.is_fleeting) {
                control.lit = false;
            }
        }
        self.controls[index].lit = true;
        self.entered = Some(index);
    }

    /// Adds a control over all others.
    pub(crate) fn add(&mut self, control: Control) {
        self.tags.insert(control.tag.clone(), self.controls.len());
        self.controls.push(control);
    }

    pub(crate) fn find(&self, tag: &str) -> Option<usize> {
        self.tags.get(tag).copied()
    }

    fn by_id(&self, id: i32) -> Option<usize> {
        self.controls.iter().position(|control| control.id == id && id >= 0)
    }

    /// The topmost control at a point (K1 0x0040b690).
    fn control_at(&self, point: [i32; 2]) -> Option<usize> {
        let controls = self.controls.iter().enumerate();
        let hit = controls.filter(|(_, control)| !control.wish.hidden && control.extent().contains(point));
        hit.max_by_key(|(index, control)| (control.wish.level, *index)).map(|(index, _)| index)
    }

    /// Whether a click at a point would press something.
    pub(crate) fn has_button_at(&self, point: [i32; 2]) -> bool {
        self.control_at(point).is_some_and(|control| self.answering(control, point).is_some())
    }

    /// Whether the button of the mouse went down here and hasn't come up yet.
    pub(crate) fn has_mouse(&self) -> bool {
        self.held.is_some() || self.is_missed
    }

    /// The row of a list at a point.
    pub(crate) fn row_at(&self, control: usize, point: [i32; 2]) -> Option<usize> {
        self.controls[control].as_list()?.list.row_at(point)
    }

    /// Whether the pointer lights this control. A list is lit only through a row that can be pressed (K1 0x004189d0,
    /// 0x0041a6c0).
    fn takes_pointer(&self, index: usize, point: [i32; 2]) -> bool {
        let control = &self.controls[index];
        control.is_enabled()
            && match &control.kind {
                Kind::List(list) => list.is_pressable() && list.list.row_at(point).is_some(),
                _ => control.is_navigable(),
            }
    }

    /// The explanation of a control, or of the one it lies on (K1 0x00418a90).
    pub(crate) fn tooltip(&self, index: usize) -> Option<&Arc<str>> {
        let control = self.controls.get(index)?;
        control.wish.tooltip.as_ref().or_else(|| self.controls[self.by_id(control.parent)?].wish.tooltip.as_ref())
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

    /// Makes a control the one that the keys act on, and lights it (K1 0x0040a630). A fleeting one stays dark until the
    /// player comes to it with the pointer or with the keys.
    pub(crate) fn activate(&mut self, index: Option<usize>) {
        if self.active == index {
            return;
        }
        if let Some(old) = self.active
            && !(self.controls[old].is_fleeting && self.hovered == Some(old))
        {
            self.controls[old].lit = false;
        }
        self.active = index;
        if let Some(new) = index {
            if !self.controls[new].is_fleeting {
                self.light(new);
            }
            if let Some(list) = self.controls[new].as_list_mut() {
                // A list that gets the keys without a chosen row chooses the first one (K1 0x0041c3b0).
                if list.list.selected.is_none() {
                    list.list.select(Some(0));
                } else {
                    list.list.settle();
                }
            }
        }
    }

    /// Where the pointer is on a control, from its upper left corner, unless another one covers it.
    pub(crate) fn pointer_on(&self, index: usize) -> Option<[i32; 2]> {
        let Extent { left, top, .. } = self.controls[index].extent();
        (self.hovered == Some(index)).then(|| [self.point[0] - left, self.point[1] - top])
    }

    /// Whether the player holds the mouse button down on a control.
    pub(crate) fn is_held(&self, index: usize) -> bool {
        self.held.is_some_and(|held| held.control == index)
    }

    /// The same with the right mouse button.
    pub(crate) fn is_right_held(&self, index: usize) -> bool {
        self.right_held == Some(index)
    }

    /// Turns off a control that is lit only while the pointer is over it.
    fn leave(&mut self, index: usize) {
        if self.controls[index].is_fleeting {
            self.controls[index].lit = false;
        }
    }

    /// The pointer is at `point` now (K1 0x0040c1e0).
    ///
    /// Most controls stay lit when the pointer leaves them, until another one is lit. Fleeting ones don't, and they leave
    /// the control alone that the keys act on.
    pub(crate) fn pointer_moved(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        let Some(point) = point else {
            if let Some(left) = self.hovered.take() {
                self.leave(left);
            }
            return;
        };
        self.point = point;
        if let Some(held) = &mut self.held
            && self.controls[held.control].is_loose
            && !self.controls[held.control].wish.is_fast
        {
            let has_moved = (0..2).any(|axis| (point[axis] - held.from[axis]).abs() > LOOSE_WAY);
            if has_moved || matches!(held.part, HeldPart::Loose(_)) {
                held.part = HeldPart::Loose(point);
            }
        }
        if let Some(Held { control, part, .. }) = self.held {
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
        let hovered = self.control_at(point);
        let left = mem::replace(&mut self.hovered, hovered);
        if let Some(left) = left.filter(|_| left != hovered) {
            self.leave(left);
        }
        let Some(hovered) = hovered else { return };
        if let Some(target) = self.answering(hovered, point)
            && !matches!(self.controls[target].kind, Kind::Edit(_))
        {
            if !self.controls[target].lit {
                outcome.sounds.push(Sound::ENTER);
            }
            self.light(target);
            if !self.controls[target].is_fleeting {
                self.activate(Some(target));
            } else if let Some(below) = self.by_id(self.controls[target].parent)
                && let Some(below) = self.answering(below, point)
            {
                // The buttons that raise and lower a value lie on that of the value.
                self.activate(Some(below));
            }
        }
        let control = &mut self.controls[hovered];
        if let (true, Some(list)) = (control.is_enabled(), control.as_list_mut()) {
            // The row under the pointer is chosen without a click (K1 0x0041c400).
            let row = list.list.row_at(point);
            if row.is_some() && !list.list.needs_click {
                if row != list.list.selected {
                    list.list.select(row);
                    outcome.sounds.push(Sound::ENTER);
                }
                list.choose_column(point);
            }
        }
    }

    /// The panel came up or changed under a pointer that didn't move (K1 0x0040b870, 0x0040b300).
    pub(crate) fn settle_pointer(&mut self, point: Option<[i32; 2]>) {
        self.point = point.unwrap_or(self.point);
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
            // The keys still act on the control that goes dark.
            self.light(hovered);
        }
    }

    /// The left mouse button went down (K1 0x0040c570 and the controls' own handlers), for the second time in a double
    /// click.
    pub(crate) fn button_down(&mut self, point: Option<[i32; 2]>, is_double: bool, outcome: &mut Outcome) {
        self.settle_pointer(point);
        self.is_missed = self.hovered.is_none();
        let (Some(point), Some(hovered)) = (point, self.hovered) else { return };
        let answering = self.answering(hovered, point);
        let control = answering.unwrap_or(hovered);
        let track = self.controls[control].extent();
        let mut part = HeldPart::Button;
        match &mut self.controls[control].kind {
            Kind::Face(_) if is_double && answering.is_some() => outcome.events.push((control, Event::PressedTwice)),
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
                    if list.list.needs_click {
                        // The first click chooses the row and the second one presses it.
                        part = HeldPart::Button;
                        let was_chosen = list.list.selected == Some(row);
                        list.list.select(Some(row));
                        list.choose_column(point);
                        if !was_chosen {
                            outcome.sounds.push(Sound::ENTER);
                        } else if is_double {
                            self.press(control, outcome);
                        }
                    }
                }
            }
            Kind::Edit(_) => self.activate(Some(control)),
            _ => {}
        }
        self.held = Some(Held { control, part, from: point });
    }

    /// The right mouse button went down. The original waits until it comes up (K1 0x0041ac70).
    pub(crate) fn right_button_down(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        self.settle_pointer(point);
        let (Some(point), Some(hovered)) = (point, self.hovered) else { return };
        if let Some(control) = self.answering(hovered, point) {
            outcome.events.push((control, Event::RightPressed));
            self.right_held = Some(control);
        }
    }

    pub(crate) fn right_button_up(&mut self) {
        self.right_held = None;
    }

    /// The left mouse button came up (K1 0x0040a170, 0x0041abd0, 0x0041a700).
    pub(crate) fn button_up(&mut self, point: Option<[i32; 2]>, outcome: &mut Outcome) {
        let was_missed = mem::take(&mut self.is_missed);
        let held = self.held.take();
        let Some(point) = point else { return };
        let Some(Held { control, part, .. }) = held else {
            outcome.is_missed = was_missed && self.control_at(point).is_none();
            return;
        };
        let over = self.control_at(point).map(|hovered| self.answering(hovered, point).unwrap_or(hovered));
        if let (HeldPart::Loose(_), Some(over)) = (part, over) {
            outcome.events.push((control, Event::Dropped(over)));
        } else if over != Some(control) || !self.controls[control].is_enabled() {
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
        } else {
            outcome.events.push((hovered, Event::Turned(notches)));
        }
    }

    /// Scrolls the text that is too long for its box, wherever the player is.
    pub(crate) fn scroll_text(&mut self, lines: i32) {
        let mut lists =
            self.controls.iter_mut().filter(|control| !control.wish.hidden).filter_map(Control::as_list_mut);
        if let Some(list) = lists.find(|list| list.list.is_oversized()) {
            list.list.scroll(lines);
        }
    }

    /// Time passes: a held arrow of a scroll bar acts again and again.
    pub(crate) fn tick(&mut self, seconds: f32, point: Option<[i32; 2]>) {
        let Some(Held { control, part: HeldPart::ListBar { part, wait }, .. }) = &mut self.held else { return };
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
            return self.go_to(active, outcome);
        }
        let is_upright = self.controls[active].extent().is_upright();
        match (&mut self.controls[active].kind, direction) {
            (Kind::List(list), Direction::Up | Direction::Down) => {
                if list.list.go(if direction == Direction::Up { -1 } else { 1 }) {
                    list.keep_column();
                    return outcome.sounds.push(Sound::ENTER);
                }
                // The original stays in the list. Whoever has no mouse leaves it with another press, not by holding the key.
                if !outcome.is_repeat
                    && let Some(next) = self.neighbour(active, direction).or_else(|| self.nearest(active, direction))
                {
                    self.go_to(next, outcome);
                }
                return;
            }
            (Kind::List(list), direction) => {
                if list.go_aside(if direction == Direction::Left { -1 } else { 1 }) {
                    return outcome.sounds.push(Sound::ENTER);
                }
            }
            (Kind::Slider(_), Direction::Left) if !is_upright => return self.step_slider(active, -1, outcome),
            (Kind::Slider(_), Direction::Right) if !is_upright => return self.step_slider(active, 1, outcome),
            (Kind::Slider(_), Direction::Up) if is_upright => return self.step_slider(active, -1, outcome),
            (Kind::Slider(_), Direction::Down) if is_upright => return self.step_slider(active, 1, outcome),
            _ => {}
        }
        if self.linked(active, direction).is_none() {
            outcome.events.push((active, Event::Beyond(direction)));
        }
        if let Some(next) = self.neighbour(active, direction) {
            self.go_to(next, outcome);
        }
    }

    /// Where an arrow key leads. Many layouts name a control as its own neighbour, or go around from the last one to the first
    /// and pass others by, which the original leaves to the mouse. Here that counts only when nothing lies in that direction.
    fn neighbour(&self, from: usize, direction: Direction) -> Option<usize> {
        let linked = self.linked(from, direction);
        let has_own_ways = linked.is_none() && self.with_own_ways.contains(&from);
        let nearest = || self.nearest(from, direction).filter(|_| !has_own_ways);
        match linked {
            Some(next) if self.is_ahead(from, next, direction) => linked,
            _ => nearest().or(linked).filter(|next| *next != from),
        }
    }

    /// Whether the middle of a control lies in a direction from that of another.
    fn is_ahead(&self, from: usize, to: usize, direction: Direction) -> bool {
        let middle = |index: usize| {
            let Extent { left, top, width, height } = self.controls[index].extent();
            [2 * left + width, 2 * top + height]
        };
        let ([x, y], [other_x, other_y]) = (middle(from), middle(to));
        match direction {
            Direction::Up => other_y < y,
            Direction::Down => other_y > y,
            Direction::Left => other_x < x,
            Direction::Right => other_x > x,
        }
    }

    /// The neighbour that the layout names. Controls that can't be used are passed over in the same direction.
    fn linked(&self, from: usize, direction: Direction) -> Option<usize> {
        let mut next = from;
        for _ in 0..self.controls.len() {
            next = self.by_id(self.controls[next].links[direction as usize])?;
            if self.can_be_active(next) {
                return Some(next);
            }
        }
        None
    }

    /// The nearest control in a direction, where the layout names none: the original can only be played with a mouse there.
    fn nearest(&self, from: usize, direction: Direction) -> Option<usize> {
        let axis = usize::from(matches!(direction, Direction::Up | Direction::Down));
        // The first and the last point on both axes.
        let ends = |index: usize| {
            let Extent { left, top, width, height } = self.controls[index].extent();
            [[left, left + width], [top, top + height]]
        };
        let here = ends(from);
        let ways =
            (0..self.controls.len()).filter(|index| *index != from && self.can_be_active(*index)).filter_map(|index| {
                let there = ends(index);
                let gap = |axis: usize| (there[axis][0] - here[axis][1]).max(here[axis][0] - there[axis][1]);
                // Something that lies mostly beside this one isn't in this direction.
                let (along, aside) = (gap(axis), gap(1 - axis).max(0));
                (self.is_ahead(from, index, direction) && (along >= 0 || aside == 0))
                    .then_some((along.max(0) + 2 * aside, index))
            });
        ways.min().map(|(_, index)| index)
    }

    /// What a control says, when it can be used.
    pub(crate) fn label_of(&self, index: usize) -> Option<Arc<str>> {
        let control = &self.controls[index];
        let text = control.wish.text.as_ref().unwrap_or(&control.own_text);
        let text = if text.is_empty() { control.wish.name.as_ref()? } else { text };
        (self.can_be_active(index) && !text.is_empty()).then(|| text.clone())
    }

    fn can_be_active(&self, index: usize) -> bool {
        let control = &self.controls[index];
        control.is_navigable() && control.is_enabled() && !control.wish.hidden
    }

    /// The controls that are shown, from the top to the bottom.
    pub(crate) fn reading_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> =
            (0..self.controls.len()).filter(|index| !self.controls[*index].wish.hidden).collect();
        order.sort_by_key(|index| {
            let extent = self.controls[*index].extent();
            (extent.top, extent.left)
        });
        order
    }

    /// The control after (1) or before (-1) another in the order of reading, from the last on to the first.
    fn next_navigable(&self, from: Option<usize>, step: isize) -> Option<usize> {
        let mut order = self.reading_order();
        order.retain(|index| self.can_be_active(*index));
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
            self.go_to(next, outcome);
        }
    }

    /// The player comes to a control with the keys.
    fn go_to(&mut self, control: usize, outcome: &mut Outcome) {
        self.activate(Some(control));
        self.light(control);
        outcome.sounds.push(Sound::ENTER);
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
        let own_sound = self.controls[control].press_sound;
        match &self.controls[control].kind {
            Kind::List(list) => {
                if let Some(row) = list.list.selected {
                    let sound = if list.face.kind.is_toggle() { Sound::CHECK } else { Sound::CLICK };
                    if list.is_pressable() {
                        outcome.sounds.push(sound);
                    }
                    outcome.events.push((control, Event::Row(row)));
                }
            }
            Kind::Face(face) if self.controls[control].is_navigable() => {
                let usual = if face.kind.is_toggle() { Sound::CHECK } else { Sound::CLICK };
                outcome.sounds.push(own_sound.unwrap_or(usual));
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

    /// Draws everything (K1 0x0040b760).
    pub(crate) fn draw(&mut self, display: &mut Canvas, pulse: &Pulse) {
        let whole = Extent::new(0, 0, self.extent.width, self.extent.height);
        let mut canvas = display.within(whole, self.alpha);
        if let Some(color) = self.color {
            canvas.fill(color, 1.0);
        }
        self.border.draw(&mut canvas, self.picture.unwrap_or(whole), 1.0, pulse);
        if let (Some(place), Some(picture)) = (self.picture, &self.border.fill) {
            for way in [-place.width, place.width] {
                canvas.mirrored(picture, place.moved([way, 0]));
            }
        }
        let levels = self.controls.iter().map(|control| control.wish.level);
        let levels: BTreeSet<i32> = levels.chain(self.marks.iter().map(|mark| mark.spot.level)).collect();
        for level in levels {
            let controls = self.controls.iter_mut();
            for control in controls.filter(|control| !control.wish.hidden && control.wish.level == level) {
                control.settle();
                control.draw(&mut canvas.through(control.window).moved(control.wish.shift), pulse);
            }
            for mark in self.marks.iter_mut().filter(|mark| mark.spot.level == level) {
                mark.draw(&mut canvas, pulse);
            }
        }
        // What the player drags is seen a second time, with the pointer in its middle (K1 0x0067cf00).
        if let Some(Held { control, part: HeldPart::Loose([x, y]), .. }) = self.held {
            let (id, home) = (self.controls[control].id, self.controls[control].extent());
            let way = [x - home.width / 2 - home.left, y - home.height / 2 - home.top];
            let is_part = |(index, part): &(usize, &mut Control)| *index == control || id >= 0 && part.parent == id;
            let parts = self.controls.iter_mut().enumerate().filter(is_part).map(|(_, part)| part);
            for part in parts.filter(|part| !part.wish.hidden) {
                part.draw_copy(way, &mut canvas, pulse);
            }
        }
    }
}
