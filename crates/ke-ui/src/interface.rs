use std::mem;

use ke_frame::{DrawList, ProgramView};
use ke_math::Vec2;

use crate::backdrop::draw_backdrop;
use crate::canvas::Canvas;
use crate::fit::Fit;
use crate::keys;
use crate::panel::{Direction, Event, Outcome, Panel};
use crate::screen::Change;
use crate::source::Library;
use crate::{Adjust, Answer, Input, Look, Node, Output, Pulse, Screen, Source, Ui};

/// The open screens of a game, the topmost of which has the player's attention.
pub struct Interface {
    library: Library,
    layers: Vec<Layer>,
    pointer: Option<Vec2>,
    /// When and where the button went down last, until that was part of a double click.
    last_click: Option<(f64, Vec2)>,
    /// How long it has been running, for everything that pulses.
    seconds: f64,
    shift: bool,
    /// Parts of a notch that the wheel has turned.
    wheel: f32,
    /// A screen was opened that has never been filled.
    is_new: bool,
    unknown: Vec<String>,
}

struct Layer {
    screen: Box<dyn Screen>,
    look: Look,
    panel: Panel,
    /// What the screen above has answered.
    answer: Option<Answer>,
    /// Where the pointer was before the screen moved it.
    old_pointer: Option<Vec2>,
    /// Whether the screen has never been filled.
    is_first: bool,
}

impl Layer {
    /// The pixel of the display where the panel's upper left corner lies, and how many pixels its unit is.
    fn place(&self, fit: &Fit) -> (Vec2, f32) {
        let extent = self.panel.extent();
        if self.look.fills_display { fit.fill(extent) } else { fit.center(extent) }
    }
}

/// Two clicks within this time and way are one double click. The numbers are the usual ones of Windows; those of the
/// original aren't known.
const DOUBLE_CLICK_SECONDS: f64 = 0.5;
const DOUBLE_CLICK_WAY: f32 = 4.0;

impl Interface {
    /// An interface without any screen.
    pub fn new(source: impl Source + 'static) -> Self {
        Self {
            library: Library::new(Box::new(source)),
            layers: Vec::new(),
            pointer: None,
            last_click: None,
            seconds: 0.0,
            shift: false,
            wheel: 0.0,
            is_new: false,
            unknown: Vec::new(),
        }
    }

    /// Opens a screen on top of the others. A screen whose layout is missing doesn't open.
    pub fn open(&mut self, screen: impl Screen + 'static) {
        self.push(Box::new(screen));
    }

    /// Closes all screens.
    pub fn close_all(&mut self) {
        self.layers.clear();
    }

    fn push(&mut self, screen: Box<dyn Screen>) {
        let look = screen.look();
        let Some(mut panel) = Panel::load(&mut self.library, look.layout) else { return };
        for tag in look.fleeting {
            if let Some(control) = panel.find(tag) {
                panel.controls[control].is_fleeting = true;
            }
        }
        screen.adjust(&mut Adjust { panel: &mut panel, library: &mut self.library });
        panel.activate(panel.find(look.first));
        self.layers.push(Layer { screen, look, panel, answer: None, old_pointer: None, is_first: true });
        self.is_new = true;
    }

    /// Whether any screen is open.
    pub fn is_open(&self) -> bool {
        !self.layers.is_empty()
    }

    /// The layouts of the open screens, the lowest first.
    pub fn open_layouts(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().map(|layer| layer.look.layout)
    }

    /// Tags that screens have asked for and their layouts don't have.
    pub fn unknown_tags(&self) -> &[String] {
        &self.unknown
    }

    /// Shows the screens for one frame: hands them what the player did since the last one, and draws them on a display of
    /// `size` pixels.
    pub fn frame(&mut self, view: &ProgramView, inputs: &[Input], seconds: f32, size: [u32; 2]) -> (DrawList, Output) {
        let fit = Fit::new(size);
        let mut output = Output::default();
        self.seconds += f64::from(seconds);
        if self.is_new {
            self.update(view, &Outcome::default(), 0.0, &fit, &mut output);
        }
        // Each input meets the screens as the one before left them.
        for input in inputs {
            let outcome = self.handle(*input, &fit);
            self.update(view, &outcome, 0.0, &fit, &mut output);
        }
        let point = self.point(&fit);
        if let Some(layer) = self.layers.last_mut() {
            layer.panel.tick(seconds, point);
        }
        self.update(view, &Outcome::default(), seconds, &fit, &mut output);
        (self.draw(&fit), output)
    }

    /// The topmost screen in words, from the top to the bottom, on a display of `size` pixels.
    pub fn describe(&self, size: [u32; 2]) -> Vec<Node> {
        let mut nodes = Vec::new();
        if let Some(layer) = self.layers.last() {
            let (origin, scale) = layer.place(&Fit::new(size));
            let panel = &layer.panel;
            for index in panel.reading_order() {
                panel.controls[index].describe(panel.active == Some(index), origin, scale, &mut nodes);
            }
        }
        nodes
    }

    /// Where the pointer is on the topmost panel, in its own units.
    fn point(&self, fit: &Fit) -> Option<[i32; 2]> {
        let (origin, scale) = self.layers.last()?.place(fit);
        let point = (self.pointer? - origin) / scale;
        Some([point.x.floor() as i32, point.y.floor() as i32])
    }

    /// Whether the button that goes down now does so for the second time.
    fn is_double_click(&mut self) -> bool {
        let Some(place) = self.pointer else { return false };
        let is_double = self.last_click.take().is_some_and(|(seconds, last)| {
            self.seconds - seconds <= DOUBLE_CLICK_SECONDS && (place - last).length() <= DOUBLE_CLICK_WAY
        });
        if !is_double {
            self.last_click = Some((self.seconds, place));
        }
        is_double
    }

    fn handle(&mut self, input: Input, fit: &Fit) -> Outcome {
        let mut outcome = Outcome::default();
        match input {
            Input::PointerMoved(place) => self.pointer = Some(place),
            Input::PointerLeft => self.pointer = None,
            Input::KeyDown { key: keys::LEFT_SHIFT | keys::RIGHT_SHIFT, .. } => self.shift = true,
            Input::KeyUp(keys::LEFT_SHIFT | keys::RIGHT_SHIFT) => self.shift = false,
            _ => {}
        }
        let is_double = input == Input::ButtonDown && self.is_double_click();
        let point = self.point(fit);
        let Some(Layer { panel, .. }) = self.layers.last_mut() else { return outcome };
        match input {
            Input::PointerMoved(_) | Input::PointerLeft => panel.pointer_moved(point, &mut outcome),
            Input::ButtonDown => panel.button_down(point, is_double, &mut outcome),
            Input::ButtonUp => panel.button_up(point, &mut outcome),
            Input::Wheel(notches) => {
                self.wheel += notches;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                panel.wheel(whole as i32, point, &mut outcome);
            }
            Input::KeyDown { key, is_repeat } => {
                outcome.key = (!is_repeat).then_some(key);
                match key {
                    keys::ESCAPE => outcome.goes_back = !is_repeat,
                    keys::ENTER | keys::PAD_ENTER if !is_repeat => panel.accept(&mut outcome),
                    keys::UP => panel.go(Direction::Up, &mut outcome),
                    keys::DOWN => panel.go(Direction::Down, &mut outcome),
                    keys::LEFT => panel.go(Direction::Left, &mut outcome),
                    keys::RIGHT => panel.go(Direction::Right, &mut outcome),
                    keys::BACKSPACE => panel.type_letter(Event::Erased, &mut outcome),
                    keys::TAB => panel.cycle(if self.shift { -1 } else { 1 }, &mut outcome),
                    _ => {}
                }
            }
            Input::Letter(letter) => panel.type_letter(Event::Typed(letter), &mut outcome),
            Input::KeyUp(_) => {}
        }
        outcome
    }

    /// Runs the screens that can be seen, and opens and closes screens as they ask for.
    fn update(&mut self, view: &ProgramView, outcome: &Outcome, seconds: f32, fit: &Fit, output: &mut Output) {
        self.is_new = false;
        output.sounds.extend(&outcome.sounds);
        let nothing = Outcome::default();
        let mut changes = Vec::new();
        let top = self.layers.len().saturating_sub(1);
        let lowest = self.lowest_seen();
        for (number, layer) in self.layers.iter_mut().enumerate().skip(lowest) {
            for control in &mut layer.panel.controls {
                control.reset();
            }
            let mut ui = Ui {
                view,
                seconds,
                is_first: mem::take(&mut layer.is_first),
                panel: &mut layer.panel,
                library: &mut self.library,
                outcome: if number == top { outcome } else { &nothing },
                answer: layer.answer.take(),
                changes: &mut changes,
                output,
                unknown: &mut self.unknown,
            };
            for tag in layer.look.unused {
                ui.hide(tag);
            }
            layer.screen.update(&mut ui);
            layer.panel.entered = None;
            if let Some(target) = layer.panel.pointer_target.take() {
                let (origin, scale) = layer.place(fit);
                let place = layer.panel.controls[target].extent();
                let middle = Vec2::new((place.left + place.width / 2) as f32, (place.top + place.height / 2) as f32);
                layer.old_pointer = self.pointer.replace(origin + middle * scale);
                output.pointer = self.pointer;
            }
        }
        if changes.is_empty() {
            return;
        }
        for change in changes {
            match change {
                Change::Open(screen) => self.push(screen),
                Change::Close(answer) => {
                    let closed = self.layers.pop();
                    if let Some(place) = closed.and_then(|closed| closed.old_pointer) {
                        self.pointer = Some(place);
                        output.pointer = Some(place);
                    }
                    if let Some(below) = self.layers.last_mut() {
                        below.answer = answer;
                    }
                }
            }
        }
        // The new screens need their contents before the pointer can find anything on them.
        self.update(view, &nothing, 0.0, fit, output);
        let point = self.point(fit);
        if let Some(layer) = self.layers.last_mut() {
            layer.panel.settle_pointer(point);
        }
    }

    /// The lowest screen that isn't covered by another.
    fn lowest_seen(&self) -> usize {
        self.layers.iter().rposition(|layer| layer.look.backdrop.is_some()).unwrap_or(0)
    }

    fn draw(&mut self, fit: &Fit) -> DrawList {
        let mut list = DrawList::default();
        let pulse = Pulse::at(self.seconds);
        let lowest = self.lowest_seen();
        if let Some(kind) = self.layers.get(lowest).and_then(|layer| layer.look.backdrop) {
            draw_backdrop(&mut list, &mut self.library, fit, kind);
        }
        for layer in self.layers.iter_mut().skip(lowest) {
            let (origin, scale) = layer.place(fit);
            layer.panel.draw(&mut Canvas::new(&mut list, fit.size, origin, scale), &pulse);
        }
        list
    }
}
