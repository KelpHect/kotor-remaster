use ke_frame::{DrawList, ProgramView};
use ke_math::Vec2;

use crate::fit::{Fit, Placement};
use crate::input::keys;
use crate::panel::{Direction, Event, Outcome, Panel};
use crate::screen::Change;
use crate::source::Library;
use crate::{Input, Look, Node, Output, Pulse, Screen, Source, Ui};

/// The open screens of a game, the topmost of which has the player's attention.
pub struct Interface {
    library: Library,
    layers: Vec<Layer>,
    pointer: Option<Vec2>,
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
}

/// The alpha test of the original (K1 0x0047b000).
const CUTOFF: f32 = 0.35;

impl Interface {
    /// An interface without any screen.
    pub fn new(source: impl Source + 'static) -> Self {
        Self {
            library: Library::new(Box::new(source)),
            layers: Vec::new(),
            pointer: None,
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

    fn push(&mut self, screen: Box<dyn Screen>) {
        let look = screen.look();
        let Some(mut panel) = Panel::load(&mut self.library, look.layout) else { return };
        let first = panel.find(look.first);
        panel.activate(first);
        self.layers.push(Layer { screen, look, panel });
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
            self.update(view, &Outcome::default(), false, &fit, &mut output);
        }
        // Each input meets the screens as the one before left them.
        for input in inputs {
            let (outcome, goes_back) = self.handle(*input, &fit);
            self.update(view, &outcome, goes_back, &fit, &mut output);
        }
        let point = self.point(&fit);
        if let Some(layer) = self.layers.last_mut() {
            layer.panel.tick(seconds, point);
        }
        self.update(view, &Outcome::default(), false, &fit, &mut output);
        (self.draw(&fit), output)
    }

    /// The topmost screen in words, on a display of `size` pixels.
    pub fn describe(&self, size: [u32; 2]) -> Vec<Node> {
        let mut nodes = Vec::new();
        if let Some(Layer { panel, .. }) = self.layers.last() {
            let (origin, scale) = Fit::new(size).place(panel.extent(), Placement::Center);
            for (index, control) in panel.controls.iter().enumerate().filter(|(_, control)| !control.wish.hidden) {
                control.describe(panel.active == Some(index), origin, scale, &mut nodes);
            }
        }
        nodes
    }

    /// Where the pointer is on the topmost panel, in its own units.
    fn point(&self, fit: &Fit) -> Option<[i32; 2]> {
        let (origin, scale) = fit.place(self.layers.last()?.panel.extent(), Placement::Center);
        let point = (self.pointer? - origin) / scale;
        Some([point.x.floor() as i32, point.y.floor() as i32])
    }

    fn handle(&mut self, input: Input, fit: &Fit) -> (Outcome, bool) {
        let mut outcome = Outcome::default();
        match input {
            Input::PointerMoved(place) => self.pointer = Some(place),
            Input::PointerLeft => self.pointer = None,
            Input::KeyDown { key: keys::LEFT_SHIFT | keys::RIGHT_SHIFT, .. } => self.shift = true,
            Input::KeyUp(keys::LEFT_SHIFT | keys::RIGHT_SHIFT) => self.shift = false,
            _ => {}
        }
        let point = self.point(fit);
        let Some(Layer { panel, .. }) = self.layers.last_mut() else { return (outcome, false) };
        match input {
            Input::PointerMoved(_) | Input::PointerLeft => panel.pointer_moved(point, &mut outcome),
            Input::ButtonDown => panel.button_down(point, &mut outcome),
            Input::ButtonUp => panel.button_up(point, &mut outcome),
            Input::Wheel(notches) => {
                self.wheel += notches;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                panel.wheel(whole as i32, point, &mut outcome);
            }
            Input::KeyDown { key: keys::ESCAPE, is_repeat: false } => return (outcome, true),
            Input::KeyDown { key: keys::ENTER | keys::PAD_ENTER, is_repeat: false } => panel.accept(&mut outcome),
            Input::KeyDown { key, .. } => match key {
                keys::UP => panel.go(Direction::Up, &mut outcome),
                keys::DOWN => panel.go(Direction::Down, &mut outcome),
                keys::LEFT => panel.go(Direction::Left, &mut outcome),
                keys::RIGHT => panel.go(Direction::Right, &mut outcome),
                keys::BACKSPACE => panel.type_letter(Event::Erased, &mut outcome),
                keys::TAB => panel.cycle(if self.shift { -1 } else { 1 }, &mut outcome),
                _ => {}
            },
            Input::Letter(letter) => panel.type_letter(Event::Typed(letter), &mut outcome),
            Input::KeyUp(_) => {}
        }
        (outcome, false)
    }

    /// Runs the screens that can be seen, and opens and closes screens as they ask for.
    fn update(&mut self, view: &ProgramView, outcome: &Outcome, goes_back: bool, fit: &Fit, output: &mut Output) {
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
                panel: &mut layer.panel,
                library: &mut self.library,
                outcome: if number == top { outcome } else { &nothing },
                goes_back: goes_back && number == top,
                changes: &mut changes,
                output,
                unknown: &mut self.unknown,
            };
            for tag in layer.look.unused {
                ui.hide(tag);
            }
            layer.screen.update(&mut ui);
        }
        self.is_new = false;
        if changes.is_empty() {
            return;
        }
        for change in changes {
            match change {
                Change::Open(screen) => self.push(screen),
                Change::Close => drop(self.layers.remove(top.min(self.layers.len() - 1))),
            }
        }
        // The new screens need their contents before the pointer can find anything on them.
        self.update(view, &nothing, false, fit, output);
        let point = self.point(fit);
        if let Some(layer) = self.layers.last_mut() {
            layer.panel.settle_pointer(point);
        }
    }

    /// The lowest screen that isn't covered by another.
    fn lowest_seen(&self) -> usize {
        self.layers.iter().rposition(|layer| layer.look.covers).unwrap_or(0)
    }

    fn draw(&mut self, fit: &Fit) -> DrawList {
        let mut list = DrawList { cutoff: if fit.scale == 1.0 { CUTOFF } else { 0.0 }, ..DrawList::default() };
        let pulse = Pulse::at(self.seconds);
        let lowest = self.lowest_seen();
        for layer in &mut self.layers[lowest..] {
            let (origin, scale) = fit.place(layer.panel.extent(), Placement::Center);
            layer.panel.draw(&mut list, origin, scale, &pulse);
        }
        list
    }
}
